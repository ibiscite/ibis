use crate::clipboard::{self, GIVE_BACK_AFTER, Marked, Saver};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use ibis_core::contract::{ClipboardContent, PICKER_DRAFT_RETENTION_SECONDS};
use ibis_core::destination::{AppId, AppPaste, CopyReason, Decision, PastePermission, System, lookup};
use ibis_native::paste::{self, Captured, CopiedReason, CopyAttempt, Delivered, LastTarget, capture, macos};
use ibis_native::site::{self, Front};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSEvent, NSPasteboard, NSWindow, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGPreflightPostEventAccess, CGRequestPostEventAccess,
};
use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSNotificationName};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_picker_draft_retention_seconds() -> u64 {
    PICKER_DRAFT_RETENTION_SECONDS
}

/// The diagnostics report when no engine answers, rendered from the shell's
/// facts as JSON in the same lines as an engine's report. Its length, or 0
/// when the facts do not read or the report does not fit.
// SAFETY: This symbol is unique. The caller keeps `facts` readable and `out`
// writable for `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_diagnostics_unreachable(facts: IbisUtf8, out: *mut u8, capacity: usize) -> usize {
    if out.is_null() {
        return 0;
    }
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(facts)) = (unsafe { facts.borrow() }) else {
        return 0;
    };
    let Some(text) = ibis_core::contract::diagnostics::render_unreachable_json(facts) else {
        return 0;
    };
    if text.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and valid for `capacity` bytes, checked above
    // to hold all of `text`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    text.len()
}

/// The interface language for the system's preferred languages, best first,
/// as a JSON array of tags: the engine's own negotiation (decision 0080), so
/// words shown before the engine starts agree with it. Its tag's length,
/// copied into `out`, or 0 when the list does not read or does not fit.
// SAFETY: This symbol is unique. The caller keeps `preferred` readable and
// `out` writable for `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_language(preferred: IbisUtf8, out: *mut u8, capacity: usize) -> usize {
    if out.is_null() {
        return 0;
    }
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(preferred)) = (unsafe { preferred.borrow() }) else {
        return 0;
    };
    let Ok(tags) = serde_json::from_str::<Vec<String>>(preferred) else {
        return 0;
    };
    let tag = ibis_core::contract::Language::negotiate(tags.iter().map(String::as_str)).tag();
    if tag.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and valid for `capacity` bytes, checked above
    // to hold all of `tag`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(tag.as_ptr(), out, tag.len()) };
    tag.len()
}

/// The pseudo-language this app shows in place of its words, from
/// `IBIS_PSEUDO_LANGUAGE`, as the engine reads it (decision 0080).
fn pseudo() -> Option<ibis_core::pseudo::Pseudo> {
    static CHOSEN: std::sync::OnceLock<Option<ibis_core::pseudo::Pseudo>> = std::sync::OnceLock::new();
    // Review builds only: a release never reads it.
    if !cfg!(debug_assertions) {
        return None;
    }
    *CHOSEN.get_or_init(|| {
        std::env::var(ibis_core::pseudo::VARIABLE)
            .ok()
            .and_then(|tag| ibis_core::pseudo::Pseudo::from_tag(&tag))
    })
}

/// Whether a pseudo-language is on, so the shell rewrites its own words.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_pseudo_on() -> bool {
    pseudo().is_some()
}

/// Whether the pseudo-language that is on runs right to left (`ar-XB`), so
/// the shell mirrors as it would for Arabic.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_pseudo_right_to_left() -> bool {
    pseudo().is_some_and(|pseudo| pseudo.direction() == ibis_core::contract::Direction::RightToLeft)
}

/// A shell word in the pseudo-language that is on, with its placeholders
/// kept. Its length, copied into `out`, or 0 when none is on, the text does
/// not read or the result does not fit.
// SAFETY: This symbol is unique. The caller keeps `text` readable and `out`
// writable for `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_pseudo(text: IbisUtf8, out: *mut u8, capacity: usize) -> usize {
    let Some(pseudo) = pseudo() else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(text)) = (unsafe { text.borrow() }) else {
        return 0;
    };
    let text = pseudo.apply(text);
    if text.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and valid for `capacity` bytes, checked above
    // to hold all of `text`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    text.len()
}

/// Whether Ibis's windows are followed for its own copies.
static WATCHING: AtomicBool = AtomicBool::new(false);

static TARGET: LazyLock<LastTarget> = LazyLock::new(|| LastTarget::new(write_token));
fn write_token() -> Result<u32, String> {
    NEXT.with(|sequence| sequence.get().checked_add(1).map(|next| sequence.replace(next)))
        .ok_or_else(|| "Clipboard write identifiers exhausted.".into())
}

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(1) };
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<(u32, isize, CopyAttempt)>> = const { RefCell::new(None) };
    /// The short selection taken at the last capture, handed to the search once.
    static SELECTED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The pasted citation, until its paste settles.
    static MARKED: RefCell<Option<Marked>> = const { RefCell::new(None) };
    /// Reads the clipboard a paste replaces, one read at a time.
    static SAVER: Saver = Saver::new();
    /// The Ibis window that is key, by address, while one is.
    static KEY_WINDOW: Cell<Option<usize>> = const { Cell::new(None) };
}

#[derive(Clone)]
struct OpeningPolicy {
    app: AppId,
    identity: Option<String>,
    enabled: bool,
    preference: Option<AppPaste>,
}

type PeerOpen = extern "C" fn(*mut std::ffi::c_void) -> bool;

#[derive(Clone, Default)]
struct Host {
    opening: Option<OpeningPolicy>,
    peer: Option<(usize, PeerOpen)>,
}
impl macos::Host for Host {
    fn run_on_main(&self, work: impl FnOnce() + Send + 'static) -> bool {
        DispatchQueue::main().exec_async(work);
        true
    }

    fn last_target(&self) -> &LastTarget {
        &TARGET
    }

    fn picker_hidden(&self) -> bool {
        MainThreadMarker::new().is_some()
            && WINDOW.with_borrow(|window| window.as_ref().is_some_and(|window| !window.isVisible()))
    }

    fn open_paste_guide(&self) {}

    fn paste_key(&self) -> Option<u16> {
        command_key(0x09, b'v')
    }

    fn delivery_active(&self) -> bool {
        self.peer
            .is_none_or(|(context, peer_open)| peer_open(std::ptr::with_exposed_provenance_mut(context)))
    }

    fn paste_choice(&self, id: &AppId, identity: Option<&str>) -> Option<(Option<AppPaste>, bool)> {
        let policy = self.opening.as_ref()?;
        (policy.app == *id && policy.identity.as_deref() == identity).then_some((policy.preference, policy.enabled))
    }
}

// SAFETY: The exported symbol takes only a process id.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_opening_focus(expected_pid: i32) -> u32 {
    if MainThreadMarker::new().is_none() {
        return 0;
    }
    macos::opening_focus(expected_pid).unwrap_or(0)
}

// SAFETY: The caller owns the writable output buffer for this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_capture_identity(expected_pid: i32, out: *mut u8, capacity: usize) -> usize {
    if MainThreadMarker::new().is_none() || out.is_null() {
        return 0;
    }
    let Some(identity) = macos::active_app_identity(expected_pid) else {
        return 0;
    };
    if identity.len() > capacity {
        return 0;
    }
    // SAFETY: The caller owns a buffer large enough for the checked length.
    unsafe { std::ptr::copy_nonoverlapping(identity.as_ptr(), out, identity.len()) };
    identity.len()
}

fn command_key(preferred: u16, letter: u8) -> Option<u16> {
    let _main = MainThreadMarker::new()?;
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    let matches = |key| {
        let Some(event) = CGEvent::new_keyboard_event(source.as_deref(), key, true) else {
            return false;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        NSEvent::eventWithCGEvent(&event)
            .and_then(|event| event.characters())
            .is_some_and(|text| text.to_string().eq_ignore_ascii_case(&char::from(letter).to_string()))
    };
    std::iter::once(preferred).chain(0..=0x32).find(|&key| matches(key))
}

// SAFETY: The ibis_native_* symbols are reserved for this C interface.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_command_key(preferred: u16, lower_ascii: u8) -> i32 {
    command_key(preferred, lower_ascii).map_or(-1, i32::from)
}

// SAFETY: The exported symbol has a unique name. The caller holds the UTF-8
// input buffers live through this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_capture(
    window_number: isize,
    expected_pid: i32,
    opening: u32,
    app_id: IbisUtf8,
    identity: IbisUtf8,
    choice: u32,
) -> IbisUtf8 {
    let empty = IbisUtf8 {
        data: std::ptr::null(),
        len: 0,
    };
    let Some(main) = MainThreadMarker::new() else {
        return empty;
    };
    let app = NSApplication::sharedApplication(main);
    WINDOW.set(app.windowWithWindowNumber(window_number));
    cancel();
    let own = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    // SAFETY: The buffers are borrowed for this call only.
    let host = Host {
        opening: match (unsafe { app_id.borrow() }, unsafe { identity.borrow() }, choice) {
            (Ok(Some(id)), Ok(identity), 1..=4) => Some(OpeningPolicy {
                app: AppId {
                    system: System::Macos,
                    id: id.into(),
                },
                identity: identity.map(str::to_owned),
                enabled: choice != 1,
                preference: match choice {
                    3 => Some(AppPaste::CopyOnly),
                    4 => Some(AppPaste::Paste),
                    _ => None,
                },
            }),
            _ => None,
        },
        ..Host::default()
    };
    let (front, ()) = site::read(own, || {
        let mut front = macos::frontmost_for(&host, Some((expected_pid, opening)));
        SELECTED.set(
            front
                .as_mut()
                .and_then(|front| front.search.take())
                .map(capture::SelectedText::into_search),
        );
        let mut captured =
            capture::captured(System::Macos, front, own).unwrap_or_else(|| Captured::unknown(System::Macos));
        captured.paste = captured
            .target
            .app
            .as_ref()
            .and_then(|app| macos::Host::paste_choice(&host, app, captured.app_identity.as_deref()))
            .ok_or(CopyReason::PasteUnavailable)
            .and_then(|(choice, enabled)| if enabled { Ok(choice) } else { Err(CopyReason::PasteOff) });
        TARGET.begin_presentation(Some(captured));
        ((), TARGET.captured_window())
    });
    let Some(Front::App {
        app,
        pid,
        site: Some(site),
    }) = front
    else {
        return empty;
    };
    if pid != expected_pid
        || !TARGET
            .with_captured(|captured| {
                captured.is_some_and(|target| target.pid == Some(pid) && target.target.app.as_ref() == Some(&app))
            })
            .unwrap_or(false)
    {
        return empty;
    }
    // Only a canonical table name leaves this call. Its bytes are static.
    lookup(&site).map_or(empty, |entry| IbisUtf8 {
        data: entry.id.as_ptr(),
        len: entry.id.len(),
    })
}

/// Main thread, once after a capture: copies the short selection the person
/// had in the app in front into `out` and forgets it. Returns its length in
/// bytes, or 0 when there was none or it does not fit.
// SAFETY: This symbol is unique. The caller passes a writable buffer of
// `capacity` bytes that it owns for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_take_selection(out: *mut u8, capacity: usize) -> usize {
    if MainThreadMarker::new().is_none() || out.is_null() {
        return 0;
    }
    let Some(text) = SELECTED.take() else { return 0 };
    if text.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and valid for `capacity` bytes, checked above
    // to hold all of `text`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    text.len()
}

fn cancel() {
    PENDING.set(None);
    SELECTED.set(None);
    let _ = TARGET.change_destination(true, |_| Ok(()));
}

// SAFETY: This unique symbol only acts on native process-local state.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_cancel() {
    if MainThreadMarker::new().is_some() {
        cancel();
    }
}

// SAFETY: This unique symbol returns a value token, never a native pointer.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_begin() -> u32 {
    if MainThreadMarker::new().is_none() {
        return 0;
    }
    let Ok(request) = write_token() else { return 0 };
    let board = NSPasteboard::generalPasteboard();
    let attempt = TARGET.begin_copy(|| 0, &[], |captured| captured.paste);
    PENDING.set(Some((request, board.changeCount(), attempt)));
    request
}

#[repr(C)]
struct IbisUtf8 {
    data: *const u8,
    len: usize,
}

impl IbisUtf8 {
    // The value is borrowed only for the call made by withUtf8 in Swift.
    unsafe fn borrow(&self) -> Result<Option<&str>, ()> {
        if self.data.is_null() {
            return if self.len == 0 { Ok(None) } else { Err(()) };
        }
        if self.len > 16 * 1024 * 1024 {
            return Err(());
        }
        // SAFETY: The caller supplies a single live readable allocation
        // for this range of bytes and retains it through the call.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::str::from_utf8(bytes).map(Some).map_err(|_| ())
    }
}

// SAFETY: This symbol is unique. The caller keeps each non-null buffer
// immutable and readable for its specified length for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_write(
    request: u32,
    text: IbisUtf8,
    html: IbisUtf8,
    rtf: IbisUtf8,
    paste: bool,
    give_back: bool,
) -> u32 {
    if MainThreadMarker::new().is_none() {
        return 0;
    }
    let pending = PENDING.with_borrow_mut(|pending| {
        if pending.as_ref().is_some_and(|(current, _, _)| *current == request) {
            pending.take()
        } else {
            None
        }
    });
    let Some((_, mark, attempt)) = pending else { return 0 };
    let board = NSPasteboard::generalPasteboard();
    if board.changeCount() != mark {
        return 0;
    }
    // SAFETY: Each passed buffer outlives this call under the C ABI contract.
    let (Ok(Some(text)), Ok(html), Ok(rtf)) = (unsafe { text.borrow() }, unsafe { html.borrow() }, unsafe {
        rtf.borrow()
    }) else {
        return 0;
    };
    let content = ClipboardContent { text, html, rtf };
    // Nothing is read where macOS would ask the person first.
    let give_back = paste && give_back && clipboard::readable_without_asking(&board);
    let (receipt, marked) = SAVER.with(|saver| {
        clipboard::write_citation(&board, saver, MARKED.take(), content, paste, give_back, |publish| {
            TARGET
                .write_copy(paste.then_some(attempt), || {
                    Ok(publish()?.and_then(|count| i64::try_from(count).ok()))
                })
                .unwrap_or(0)
        })
    });
    MARKED.set(marked);
    receipt
}

/// Once at launch: follows Ibis's windows becoming and leaving key, so a
/// paste never gives back what Ibis's text fields copied ([`Saver`]). AppKit
/// posts window notifications on the main thread, which pastes, so the
/// observers keep that thread's state whichever thread installs them.
// SAFETY: This unique symbol only installs process-local observers.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_watch_own_copies() {
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let center = NSNotificationCenter::defaultCenter();
    let follow = |name: &NSNotificationName, became: bool| {
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: The center passes a live notification for this call.
            let window = unsafe { notification.as_ref() }
                .object()
                .map(|window| Retained::as_ptr(&window).addr());
            // Whichever order two windows trading key status are reported in.
            let key = KEY_WINDOW.with(|key| {
                if became {
                    key.set(window);
                } else if key.get() == window {
                    key.set(None);
                }
                key.get().is_some()
            });
            let count = NSPasteboard::generalPasteboard().changeCount();
            SAVER.with(|saver| saver.key_changed(count, key));
        });
        // SAFETY: No object filter or operation queue, so the block runs on
        // the posting thread and touches only that thread's state. The center
        // retains the copied block and observer for this process's lifetime.
        let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
        std::mem::forget(observer);
    };
    // SAFETY: AppKit's constant notification names, alive for the process.
    let (became, resigned) = unsafe { (NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification) };
    follow(became, true);
    follow(resigned, false);
}

/// Main thread: Ibis's own plain-text copy, such as Copy Diagnostics,
/// recorded so no paste gives it back. Returns whether the clipboard holds it.
// SAFETY: This symbol is unique. The caller keeps `text` readable for its
// specified length for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_copy_text(text: IbisUtf8) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    // SAFETY: The buffer outlives this call under the C ABI contract.
    let Ok(Some(text)) = (unsafe { text.borrow() }) else {
        return false;
    };
    SAVER.with(|saver| clipboard::copy_text(&NSPasteboard::generalPasteboard(), saver, text))
}

/// Main thread: the paste of `receipt` settled. A landed paste that owes the
/// clipboard back waits for the destination to read the citation first.
fn settled(receipt: u32, pasted: bool) {
    let owes = MARKED.with_borrow(|marked| marked.as_ref().is_some_and(|marked| marked.gives_back(receipt)));
    if pasted && owes {
        // Never early: without a timer the citation simply stays.
        if let Ok(when) = DispatchTime::try_from(GIVE_BACK_AFTER) {
            let _ = DispatchQueue::main().after(when, move || settle_clipboard(receipt, true));
        } else {
            MARKED.set(None);
        }
        return;
    }
    settle_clipboard(receipt, pasted);
}

fn settle_clipboard(receipt: u32, pasted: bool) {
    let board = NSPasteboard::generalPasteboard();
    let Some((written, count)) =
        SAVER.with(|saver| MARKED.with_borrow_mut(|marked| clipboard::settle(&board, saver, marked, receipt, pasted)))
    else {
        return;
    };
    // A picker that began over the citation now begins over what replaced it.
    PENDING.with_borrow_mut(|pending| {
        if let Some((_, mark, _)) = pending
            && *mark == written
        {
            *mark = count;
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
enum IbisDelivery {
    Pasted = 0,
    Copied = 1,
    PasteOff = 2,
    NoTarget = 3,
    CopyOnly = 4,
    TargetChanged = 5,
    SecureField = 6,
    SecureInput = 7,
    PasteUnavailable = 8,
    NoPermission = 9,
    AccessibilityRequired = 10,
    SelectionNotShown = 11,
    ClipboardChanged = 12,
    PasteExpired = 17,
    CitationNotSelected = 18,
}

impl From<CopyReason> for IbisDelivery {
    fn from(reason: CopyReason) -> Self {
        match reason {
            CopyReason::PasteOff => Self::PasteOff,
            CopyReason::NoTarget => Self::NoTarget,
            CopyReason::CopyOnly
            | CopyReason::Terminal
            | CopyReason::RemoteDesktop
            | CopyReason::VirtualMachine
            | CopyReason::NonstandardShortcut => Self::CopyOnly,
            CopyReason::TargetChanged => Self::TargetChanged,
            CopyReason::SecureField => Self::SecureField,
            CopyReason::SecureInput => Self::SecureInput,
            CopyReason::NoPermission => Self::NoPermission,
            CopyReason::AccessibilityRequired => Self::AccessibilityRequired,
            CopyReason::SelectionNotShown => Self::SelectionNotShown,
            CopyReason::CitationNotSelected => Self::CitationNotSelected,
            CopyReason::ClipboardChanged => Self::ClipboardChanged,
            CopyReason::PasteExpired => Self::PasteExpired,
            CopyReason::UnsupportedSystem
            | CopyReason::ElevatedApp
            | CopyReason::PriorPaste
            | CopyReason::PasteUnavailable => Self::PasteUnavailable,
        }
    }
}

// SAFETY: The caller keeps the callback and context live for this call. A
// queued native post is completed or cancelled before it returns, so it
// cannot use this context afterwards.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_paste(
    token: u32,
    context: *mut std::ffi::c_void,
    peer_open: Option<PeerOpen>,
) -> IbisDelivery {
    let delivery = paste_receipt(token, context, peer_open);
    if token != 0 {
        let pasted = delivery == IbisDelivery::Pasted;
        if MainThreadMarker::new().is_some() {
            settled(token, pasted);
        } else {
            DispatchQueue::main().exec_async(move || settled(token, pasted));
        }
    }
    delivery
}

fn paste_receipt(token: u32, context: *mut std::ffi::c_void, peer_open: Option<PeerOpen>) -> IbisDelivery {
    if token == 0 || MainThreadMarker::new().is_some() {
        return IbisDelivery::Copied;
    }
    let Some(peer_open) = peer_open else {
        return IbisDelivery::Copied;
    };
    let host = Host {
        peer: Some((context.expose_provenance(), peer_open)),
        ..Host::default()
    };
    match paste::deliver_copy(
        &host,
        || macos::Host::delivery_active(&host).then_some(true),
        Some(token),
    ) {
        Delivered::Pasted { .. } => IbisDelivery::Pasted,
        Delivered::Copied {
            reason: CopiedReason::Decided(reason),
        } => reason.into(),
        Delivered::Copied {
            reason: CopiedReason::Delivery(_),
        } => IbisDelivery::PasteUnavailable,
    }
}

// SAFETY: This unique symbol performs a passive grant check on the main thread.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_paste_granted() -> bool {
    MainThreadMarker::new().is_some() && macos::accessibility_granted() && CGPreflightPostEventAccess()
}

// SAFETY: This unique symbol queries macOS state without reading keyboard input.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_secure_input_enabled() -> bool {
    macos::secure_input_enabled()
}

fn paste_decision(
    captured: Option<&Captured>,
    expected_pid: i32,
    mut permission: PastePermission,
    preserving_selection: bool,
    secure_input: bool,
) -> IbisDelivery {
    if !permission.enabled {
        return IbisDelivery::PasteOff;
    }
    let Some(captured) = captured else {
        return IbisDelivery::NoTarget;
    };
    if expected_pid <= 0 || captured.pid.is_none() {
        return IbisDelivery::NoTarget;
    }
    if captured.pid != Some(expected_pid) {
        return IbisDelivery::TargetChanged;
    }
    permission.app = captured.paste.ok().flatten();
    match paste::delivery_decision(captured, permission) {
        Decision::Paste | Decision::Copy(CopyReason::NoPermission | CopyReason::AccessibilityRequired)
            if secure_input =>
        {
            IbisDelivery::SecureInput
        }
        Decision::Paste if preserving_selection => IbisDelivery::SelectionNotShown,
        Decision::Paste => IbisDelivery::Pasted,
        Decision::Copy(reason) => reason.into(),
    }
}

// SAFETY: This unique symbol reads the current capture and passive grants.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_paste_decision(expected_pid: i32, enabled: bool, preserving_selection: bool) -> IbisDelivery {
    let permission = PastePermission {
        enabled,
        granted: enabled && ibis_native_paste_granted(),
        app: None,
    };
    let secure_input = macos::secure_input_enabled();
    TARGET
        .with_captured(|captured| {
            paste_decision(captured, expected_pid, permission, preserving_selection, secure_input)
        })
        .unwrap_or(IbisDelivery::PasteUnavailable)
}

// SAFETY: This unique symbol can only request the app's own paste grants.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_request_paste_access() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    if !CGPreflightPostEventAccess() {
        CGRequestPostEventAccess();
    }
    if !macos::accessibility_granted() {
        macos::request_accessibility();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_native::paste::macos::Host as _;
    use objc2::runtime::NSObject;

    #[test]
    fn window_notifications_mark_copies_made_while_ibis_is_key() {
        ibis_native_watch_own_copies();
        let center = NSNotificationCenter::defaultCenter();
        let post = |name: &NSNotificationName, window: &NSObject| {
            // SAFETY: An invented object stands for the window; observers read only its address.
            unsafe { center.postNotificationName_object(name, Some(window)) };
        };
        // SAFETY: AppKit's constant notification names, alive for the process.
        let (became, resigned) = unsafe { (NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification) };
        // A copy would move the clipboard to the next count; nothing is copied here.
        let copied = || NSPasteboard::generalPasteboard().changeCount() + 1;
        let owns = || SAVER.with(|saver| saver.ibis_owns(copied()));
        let (first, second) = (NSObject::new(), NSObject::new());
        assert!(!owns());
        post(became, &first);
        assert!(owns(), "a copy while an Ibis window is key is Ibis's");
        post(became, &second);
        post(resigned, &first);
        assert!(owns(), "the second window is still key");
        post(resigned, &second);
        assert!(!owns(), "a copy made after Ibis left key is the person's");
    }

    #[test]
    fn only_the_clipboard_module_writes_the_clipboard() {
        for (file, source) in [
            ("bridge.rs", include_str!("bridge.rs")),
            ("toggle.rs", include_str!("toggle.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ] {
            for write in [
                "clearContents",
                "setString_forType",
                "setData_forType",
                "writeObjects",
                "declareTypes",
                "setPropertyList",
            ] {
                let call = format!("{write}(");
                assert!(
                    !source.contains(&format!(".{call}")),
                    "{file} writes the clipboard directly with {write}; use clipboard::publish_own"
                );
            }
        }
    }

    #[test]
    fn native_opening_policy_is_bound_to_the_captured_app_and_location() {
        let app = AppId {
            system: System::Macos,
            id: "org.example.InventedEditor".into(),
        };
        let identity = "a".repeat(64);
        let policy = Host {
            opening: Some(OpeningPolicy {
                app: app.clone(),
                identity: Some(identity.clone()),
                enabled: true,
                preference: Some(AppPaste::Paste),
            }),
            ..Host::default()
        };
        assert_eq!(
            policy.paste_choice(&app, Some(&identity)),
            Some((Some(AppPaste::Paste), true))
        );
        assert_eq!(policy.paste_choice(&app, Some(&"b".repeat(64))), None);
        assert_eq!(policy.paste_choice(&app, None), None);
        let other = AppId {
            system: System::Macos,
            id: "org.example.OtherEditor".into(),
        };
        assert_eq!(policy.paste_choice(&other, Some(&identity)), None);
    }

    #[test]
    fn a_capture_explains_copy_before_a_keyboard_event_is_requested() {
        let mut capture = Captured::unknown(System::Macos);
        capture.pid = Some(42);
        capture.target.app = Some(AppId {
            system: System::Macos,
            id: "com.apple.TextEdit".into(),
        });
        capture.focus_failure = Some(CopyReason::AccessibilityRequired);
        let permission = PastePermission {
            enabled: true,
            granted: false,
            app: None,
        };
        assert_eq!(
            paste_decision(Some(&capture), 42, permission, false, false),
            IbisDelivery::AccessibilityRequired
        );
        assert_eq!(
            paste_decision(Some(&capture), 42, permission, false, true),
            IbisDelivery::SecureInput
        );
        assert_eq!(
            paste_decision(Some(&capture), 43, permission, false, false),
            IbisDelivery::TargetChanged
        );

        let granted = PastePermission {
            granted: true,
            ..permission
        };
        capture.focus_failure = Some(CopyReason::SecureField);
        assert_eq!(
            paste_decision(Some(&capture), 42, granted, false, false),
            IbisDelivery::SecureField
        );
        capture.window = Some(1);
        capture.focus_failure = None;
        assert_eq!(
            paste_decision(Some(&capture), 42, granted, true, false),
            IbisDelivery::SelectionNotShown
        );
        assert_eq!(
            paste_decision(Some(&capture), 42, granted, false, false),
            IbisDelivery::Pasted
        );

        capture.paste = Ok(Some(AppPaste::CopyOnly));
        assert_eq!(
            paste_decision(Some(&capture), 42, granted, false, false),
            IbisDelivery::CopyOnly
        );
        capture.paste = Err(CopyReason::PasteOff);
        assert_eq!(
            paste_decision(Some(&capture), 42, granted, false, false),
            IbisDelivery::PasteOff
        );
        capture.paste = Ok(None);

        for id in ["com.apple.Terminal", "com.superlogical.Rex"] {
            if let Some(app) = &mut capture.target.app {
                app.id = id.into();
            }
            assert_eq!(
                paste_decision(Some(&capture), 42, granted, false, false),
                IbisDelivery::CopyOnly
            );
        }
    }
}

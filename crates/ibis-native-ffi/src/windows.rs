//! In-process Win32 effects for the WinUI picker: which app was in front, the
//! citation's clipboard write and the Ctrl+V that pastes it there. The proofs
//! are `ibis_native::paste::windows`, as the desktop app used them; the engine
//! decides whether a delivery may paste, and this library only performs it.
//!
//! Every call comes from the picker's UI thread except `ibis_native_paste`,
//! which waits for the target app and runs on a worker. Each capture has a
//! generation; the engine's answer and a delivery count only for the capture
//! they name, so a summon that retargets the picker mid-turn cannot lend the
//! new app an answer meant for the old one.

use ibis_core::contract::ClipboardContent;
use ibis_core::destination::{AppPaste, CopyReason, System, lookup};
use ibis_native::paste::windows::{self, GiveBack, Host};
use ibis_native::paste::{Captured, CopiedReason, CopyAttempt, Delivered, LastTarget, capture};
use ibis_native::site::{self, CapturedWindow, Front};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::task::Poll;

pub use crate::text::IbisUtf8;
use crate::text::give;

static TARGET: LazyLock<LastTarget> = LazyLock::new(LastTarget::default);
static SITE: Mutex<Option<&'static str>> = Mutex::new(None);
/// Picker presentations: one more when it shows, one more when it hides, so a
/// ticket pastes only after the presentation it was copied in has ended.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The picker window, by HWND, which owns Ibis's clipboard writes.
static PICKER: AtomicUsize = AtomicUsize::new(0);
/// The generation of the latest capture.
static CAPTURED: AtomicU64 = AtomicU64::new(0);
/// The engine's paste choice and the capture it answered, read again before the paste.
static CHOICE: Mutex<(u64, Result<Option<AppPaste>, CopyReason>)> = Mutex::new((0, Err(CopyReason::PasteUnavailable)));
/// The delivery begun before the engine's grant: its request token and, when
/// it was begun for the capture still in front of the picker, its attempt.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
/// Only the matching press can use this clipboard mark.
static PRESSED: Mutex<Option<(u64, windows::ClipboardMark)>> = Mutex::new(None);
/// What the person had copied before a paste, until it is theirs again.
static BACK: GiveBack = GiveBack::new();

struct Pending {
    request: u32,
    reader: windows::ReaderWait,
    /// The clipboard mark at Return. A write leaves a newer one alone.
    pressed: windows::ClipboardMark,
    attempt: Option<CopyAttempt>,
}

fn choice_for(generation: u64) -> Result<Option<AppPaste>, CopyReason> {
    match CHOICE.lock().as_deref() {
        Ok((answered, choice)) if *answered == generation => *choice,
        _ => Err(CopyReason::PasteUnavailable),
    }
}

/// Whether the picker still authorizes the operation. Called synchronously on
/// the UI thread for writes and on the paste worker for key injection.
pub type IbisPeerOpen = extern "C" fn(context: usize) -> bool;

#[derive(Default)]
struct Picker {
    peer: Option<(IbisPeerOpen, usize)>,
}

impl Host for Picker {
    fn picker_hwnd(&self) -> Option<usize> {
        Some(PICKER.load(Ordering::Acquire)).filter(|hwnd| *hwnd != 0)
    }

    fn last_target(&self) -> &LastTarget {
        &TARGET
    }

    fn app_choice(&self, _captured: &ibis_native::paste::Captured) -> Result<Option<AppPaste>, CopyReason> {
        choice_for(CAPTURED.load(Ordering::Acquire))
    }

    fn generation(&self) -> u64 {
        GENERATION.load(Ordering::Acquire)
    }

    fn delivery_active(&self) -> bool {
        self.peer.is_some_and(|(open, context)| open(context))
    }
}

/// Before the picker shows: remember the app in front and its window. Writes
/// `{"generation","app","identity","name","site","window"}` as JSON into `out` and returns its
/// length, or 0 when it does not fit; `app` is absent when nothing pasteable
/// was in front and `site` is optional. Ibis itself in front keeps the
/// earlier capture under the new generation.
///
/// # Safety
///
/// out is null or writable for capacity bytes for the call.
// SAFETY: This symbol is unique. The caller owns `out` for `capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ibis_native_capture(picker: usize, out: *mut u8, capacity: usize) -> usize {
    PICKER.store(picker, Ordering::Release);
    let own = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    CAPTURED.store(generation, Ordering::Release);
    if let Ok(mut choice) = CHOICE.lock() {
        *choice = (generation, Err(CopyReason::PasteUnavailable));
    }
    if let Ok(mut pending) = PENDING.lock() {
        *pending = None;
    }
    let mut selected = None;
    let mut retained_window = None;
    let mut pdf = None;
    let (front, replaced) = site::read(own, || {
        let (mut front, window) = windows::capture();
        if let (Some(front), Some(window)) = (&front, &window)
            && !front.elevated
        {
            pdf = windows::pdf_name(front, window);
        }
        selected = front
            .as_mut()
            .and_then(|front| front.search.take())
            .map(capture::SelectedText::into_search);
        let captured = capture::captured(System::Windows, front, own);
        let replaced = captured.is_some();
        TARGET.publish_capture(captured, window, generation, || GENERATION.load(Ordering::Acquire));
        retained_window = TARGET.captured_window();
        (replaced, retained_window)
    });
    let mut identifier = None;
    let described = TARGET
        .with_captured(|captured| {
            let site = SITE.lock().ok().and_then(|mut site| {
                if replaced && GENERATION.load(Ordering::Acquire) == generation {
                    (*site, identifier) = captured
                        .map(|target| browser_context(front, target))
                        .unwrap_or_default();
                }
                *site
            });
            describe_capture(generation, captured, site)
        })
        .unwrap_or_else(|| describe_capture(generation, None, None));
    let mut described = described;
    if replaced && described["refusal"].is_null() {
        described["browser"] = identifier.into();
        described["pdf"] = pdf.into();
    }
    if let Some(CapturedWindow::Windows(window)) = retained_window {
        described["window"] = window.into();
    }
    // One short line selected in the app in front seeds the search; it is not kept.
    if let Some(selected) = selected {
        described["selection"] = selected.into();
    }
    // SAFETY: The caller's buffer contract is passed on.
    unsafe { give(&described.to_string(), out, capacity) }
}

fn browser_context(front: Option<Front>, captured: &Captured) -> (Option<&'static str>, Option<String>) {
    if let Some(Front::App {
        app,
        pid,
        site,
        identifier,
    }) = front
        && captured.pid == Some(pid)
        && captured.target.app.as_ref() == Some(&app)
        && !captured.target.elevated
        && !captured.target.secure_field
    {
        return (site.as_ref().and_then(lookup).map(|entry| entry.id), identifier);
    }
    (None, None)
}

fn describe_capture(generation: u64, captured: Option<&Captured>, site: Option<&str>) -> serde_json::Value {
    let mut described = serde_json::json!({ "generation": generation });
    if let Some(captured) = captured
        && let Some(app) = &captured.target.app
    {
        described["app"] = app.id.clone().into();
        described["identity"] = captured.app_identity.clone().into();
        described["name"] = captured.name.clone().into();
        described["refusal"] = if captured.target.elevated {
            serde_json::json!(CopyReason::ElevatedApp)
        } else if captured.target.secure_field {
            serde_json::json!(CopyReason::SecureField)
        } else {
            serde_json::Value::Null
        };
        if let Some(site) = site {
            described["site"] = site.into();
        }
    }
    described
}

/// The engine's answer to `picker/capture-policy` for the capture of
/// `generation`: 0 unknown, 1 paste off, 2 the usual choice, 3 copy only,
/// 4 paste. An answer for an earlier capture is dropped.
// SAFETY: This unique symbol only changes process-local state.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_capture_choice(generation: u64, choice: u32) {
    let value = match choice {
        1 => Err(CopyReason::PasteOff),
        2 => Ok(None),
        3 => Ok(Some(AppPaste::CopyOnly)),
        4 => Ok(Some(AppPaste::Paste)),
        _ => Err(CopyReason::PasteUnavailable),
    };
    if let Ok(mut current) = CHOICE.lock()
        && current.0 == generation
        && CAPTURED.load(Ordering::Acquire) == generation
    {
        current.1 = value;
    }
}

/// The person pressed Return, or a button that delivers. What they copy from
/// here on is theirs: the citation, however late, never replaces it.
// SAFETY: This unique symbol records the owner and reads clipboard metadata.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_pressed(picker: usize, press: u64) {
    // Editor and tray copies can precede the first foreground capture.
    PICKER.store(picker, Ordering::Release);
    if let Ok(mut pressed) = PRESSED.lock() {
        *pressed = Some((press, windows::ClipboardMark::pressed()));
    }
}

/// Before asking the engine for the citation: freeze the target, its policy
/// and the time for the capture of `generation`, which the picker opened for.
/// The paste deadline counts from here. Returns the request token that
/// `ibis_native_write` takes, or 0. A capture other than the latest only copies.
// SAFETY: This unique symbol returns a value token, never a native pointer.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_begin(generation: u64, press: u64) -> u32 {
    let Ok(request) = ibis_native::paste::next_token() else {
        return 0;
    };
    let current = CAPTURED.load(Ordering::Acquire) == generation && GENERATION.load(Ordering::Acquire) == generation;
    let attempt = current.then(|| TARGET.begin_copy(|| GENERATION.load(Ordering::Acquire), |_| choice_for(generation)));
    match PENDING.lock() {
        Ok(mut pending) => {
            let Ok(mut mark) = PRESSED.lock() else { return 0 };
            let Some((_, pressed)) = mark.take_if(|(id, _)| *id == press) else {
                return 0;
            };
            *pending = Some(Pending {
                request,
                reader: windows::ReaderWait::default(),
                pressed,
                attempt,
            });
            request
        }
        Err(_) => 0,
    }
}

/// Write a citation the engine granted for `request`, from `ibis_native_begin`.
/// A granted paste with an attempt writes a transient citation and can leave
/// a ticket for `ibis_native_paste`. Every write retires any earlier ticket.
/// With `give_back`, what the clipboard held comes back after the paste.
/// Returns the write's receipt, or 0 on failure. Only a busy open leaves
/// the request unspent and returns u32::MAX (never issued by next_token).
///
/// # Safety
///
/// Each non-null buffer is readable for its length for the call. The callback
/// stays live for the call and must not reenter clipboard code.
// SAFETY: This symbol is unique. The caller keeps each buffer readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ibis_native_write(
    request: u32,
    text: IbisUtf8,
    html: IbisUtf8,
    rtf: IbisUtf8,
    paste: bool,
    give_back: bool,
    authorized: Option<IbisPeerOpen>,
) -> u32 {
    let Ok(mut pending) = PENDING.lock() else { return 0 };
    let Some(current) = pending.as_mut().filter(|p| p.request == request) else {
        return 0;
    };
    let owner = PICKER.load(Ordering::Acquire);
    if owner == 0 {
        *pending = None;
        return 0;
    }
    // SAFETY: Each buffer outlives this call under the C ABI contract.
    let (Ok(Some(text)), Ok(html), Ok(rtf)) = (unsafe { text.borrow() }, unsafe { html.borrow() }, unsafe {
        rtf.borrow()
    }) else {
        *pending = None;
        return 0;
    };
    let writing = match current.reader.poll(|| BACK.try_open(owner)) {
        Poll::Pending => return u32::MAX,
        Poll::Ready(None) => {
            *pending = None;
            return 0;
        }
        Poll::Ready(Some(writing)) => writing,
    };
    let Some(Pending { pressed, attempt, .. }) = pending.take() else {
        return 0;
    };
    drop(pending);
    let content = ClipboardContent { text, html, rtf };
    let attempt = attempt.filter(|_| paste);
    let transient = attempt.is_some();
    let (mut saved, mut written) = (None, None);
    let receipt = TARGET
        .write_counted(attempt, || {
            (written, saved) = writing.write(content, transient, pressed, give_back, || {
                authorized.is_some_and(|check| check(0))
            })?;
            Ok(written.as_ref().and_then(windows::ClipboardMark::ticket))
        })
        .unwrap_or(0);
    if receipt != 0
        && let Some(written) = written
    {
        BACK.wrote(receipt, written, saved);
    }
    receipt
}

// SAFETY: This unique symbol only checks the clipboard mark for this receipt.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_copy_current(receipt: u32) -> bool {
    BACK.current(receipt)
}

/// The opening shortcut came while the picker is open: 1 when it stands behind
/// another app and must open anew for the window in front.
// SAFETY: This unique symbol only reads which window is in front.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_press_takes_target() -> u8 {
    u8::from(windows::press_takes_target())
}

/// As the picker hides for a paste, while it still has the keyboard: give it
/// to the captured window.
// SAFETY: This unique symbol only acts on process-local state and the window
// captured by this process.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_return_focus() {
    windows::return_focus(&Picker::default());
}

/// The picker has hidden: the presentation it copied in has ended.
// SAFETY: This unique symbol only changes process-local state.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_hidden() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

/// What became of a delivery, for the picker to word.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IbisDelivery {
    Pasted = 0,
    Copied = 1,
    PasteOff = 2,
    NoTarget = 3,
    CopyOnly = 4,
    TargetChanged = 5,
    SecureField = 6,
    PasteUnavailable = 8,
    ClipboardChanged = 12,
    ElevatedApp = 13,
    /// Pasted, but Ctrl, V or both that Ibis pressed are still down. The
    /// words name the keys and never ask for a second paste.
    PastedCtrlHeld = 14,
    PastedVHeld = 15,
    PastedCtrlAndVHeld = 16,
    PasteExpired = 17,
    PartialInput = 19,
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
            CopyReason::SecureField | CopyReason::SecureInput => Self::SecureField,
            CopyReason::ClipboardChanged => Self::ClipboardChanged,
            CopyReason::ElevatedApp => Self::ElevatedApp,
            CopyReason::PasteExpired => Self::PasteExpired,
            CopyReason::NoPermission
            | CopyReason::AccessibilityRequired
            | CopyReason::SelectionNotShown
            | CopyReason::CitationNotSelected
            | CopyReason::UnsupportedSystem
            | CopyReason::PriorPaste
            | CopyReason::PasteUnavailable => Self::PasteUnavailable,
        }
    }
}

/// After `ibis_native_hidden`: wait for the captured window to have the
/// keyboard and press Ctrl+V once, only if every proof still holds and
/// `peer_open` says the engine still holds the grant, both when delivery
/// decides and as the keys go out. Waits for the app, so call it off the UI
/// thread. A receipt of 0 only releases keys.
// SAFETY: This unique symbol takes a value token, and a callback with its
// context that the caller keeps valid for the call.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_paste(receipt: u32, peer_open: Option<IbisPeerOpen>, context: usize) -> IbisDelivery {
    let ticket = (receipt != 0).then(|| TARGET.take_ticket(Some(receipt))).flatten();
    let picker = Picker {
        peer: peer_open.map(|open| (open, context)),
    };
    match windows::deliver_copy(&picker, || picker.delivery_active().then_some(true), ticket) {
        Delivered::Pasted { .. } => {
            BACK.landed(receipt, PICKER.load(Ordering::Acquire));
            match windows::keys_pending() {
                (false, false) => IbisDelivery::Pasted,
                (true, false) => IbisDelivery::PastedCtrlHeld,
                (false, true) => IbisDelivery::PastedVHeld,
                (true, true) => IbisDelivery::PastedCtrlAndVHeld,
            }
        }
        Delivered::Copied {
            reason: CopiedReason::Decided(reason),
        } => reason.into(),
        Delivered::Copied {
            reason: CopiedReason::Delivery(_),
        } => IbisDelivery::PartialInput,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::destination::AppId;
    use ibis_native::site::{CapturedWindow, Source};
    use std::time::Instant;

    struct Fake(&'static str);

    impl Source for Fake {
        fn front(&self) -> Option<(i32, AppId)> {
            Some((
                42,
                AppId {
                    system: System::Windows,
                    id: self.0.into(),
                },
            ))
        }

        fn allowed(&self) -> bool {
            true
        }

        fn address(&self, window: CapturedWindow, pid: i32, _: Instant) -> Option<String> {
            assert_eq!(self.0, "msedge.exe");
            assert_eq!(window, CapturedWindow::Windows(1));
            assert_eq!(pid, 42);
            Some("https://www.overleaf.com/project/invented?token=invented".into())
        }
    }

    #[test]
    fn only_a_captured_browser_gives_a_site() {
        for (id, expected) in [("msedge.exe", Some("overleaf.com")), ("invented.exe", None)] {
            let source = Fake(id);
            let (front, mut captured) = site::read_with(&source, 7, || {
                let (pid, app) = source.front().unwrap();
                let mut captured = Captured::unknown(System::Windows);
                captured.pid = Some(pid);
                captured.target.app = Some(app);
                (captured, Some(CapturedWindow::Windows(1)))
            });
            let (site, _) = browser_context(front.clone(), &captured);
            let described = describe_capture(1, Some(&captured), site);
            assert_eq!(described["app"], id);
            assert_eq!(described.get("site").and_then(serde_json::Value::as_str), expected);
            captured.pid = Some(43);
            assert_eq!(browser_context(front, &captured), (None, None));
        }
    }

    fn none() -> IbisUtf8 {
        IbisUtf8 {
            data: std::ptr::null(),
            len: 0,
        }
    }

    fn text(text: &'static str) -> IbisUtf8 {
        IbisUtf8 {
            data: text.as_ptr(),
            len: text.len(),
        }
    }

    // One test owns the process-wide capture state, so cases cannot interleave.
    #[test]
    fn answers_and_deliveries_count_only_for_their_capture() {
        let mut out = [0u8; 1024];
        let length = unsafe { ibis_native_capture(0, out.as_mut_ptr(), out.len()) };
        let described: serde_json::Value = serde_json::from_slice(&out[..length]).unwrap();
        let first = described["generation"].as_u64().unwrap();
        assert_eq!(first, CAPTURED.load(Ordering::Acquire));

        for (wire, expected) in [
            (0, Err(CopyReason::PasteUnavailable)),
            (1, Err(CopyReason::PasteOff)),
            (2, Ok(None)),
            (3, Ok(Some(AppPaste::CopyOnly))),
            (4, Ok(Some(AppPaste::Paste))),
            (9, Err(CopyReason::PasteUnavailable)),
        ] {
            ibis_native_capture_choice(first, wire);
            assert_eq!(choice_for(first), expected, "choice {wire}");
        }

        // A summon in between: the late answer for the first capture is dropped.
        ibis_native_capture_choice(first, 4);
        let length = unsafe { ibis_native_capture(0, out.as_mut_ptr(), out.len()) };
        let second: serde_json::Value = serde_json::from_slice(&out[..length]).unwrap();
        let second = second["generation"].as_u64().unwrap();
        assert_ne!(second, first);
        ibis_native_capture_choice(first, 4);
        assert_eq!(choice_for(second), Err(CopyReason::PasteUnavailable));
        assert_eq!(choice_for(first), Err(CopyReason::PasteUnavailable));

        // A delivery begun for the first capture keeps no attempt.
        ibis_native_pressed(0, 41);
        let request = ibis_native_begin(first, 41);
        assert_ne!(request, 0);
        assert!(
            PENDING
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|pending| pending.attempt.is_none())
        );
        // A late Return cannot borrow the next copy's clipboard mark.
        ibis_native_pressed(0, 43);
        assert_eq!(ibis_native_begin(second, 41), 0);
        let request = ibis_native_begin(second, 43);
        assert_ne!(request, 0);
        assert_eq!(ibis_native_begin(second, 43), 0);
        assert!(
            PENDING
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|pending| pending.attempt.is_some())
        );

        // Without a picker window nothing is written, and the request is spent.
        PICKER.store(0, Ordering::Release);
        assert_eq!(
            unsafe { ibis_native_write(request, text("(Vale, 2024)"), none(), none(), true, true, None) },
            0
        );
        assert!(PENDING.lock().unwrap().is_none());
        // A request that was never begun writes nothing.
        assert_eq!(
            unsafe {
                ibis_native_write(
                    request.wrapping_add(7),
                    text("(Vale, 2024)"),
                    none(),
                    none(),
                    true,
                    true,
                    None,
                )
            },
            0
        );
    }
}

//! The Windows calls behind a paste (#1133), through the safe winsafe and
//! uiautomation bindings only.

use std::cell::Cell;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use winsafe::{self as w, co};

use super::capture::{Front, SelectedText, Selection};
use super::keys::{PasteEvent, PasteKeys};
use super::queries::{PasswordQueries, QueryWorker, display_name};
#[cfg(debug_assertions)]
use super::tickets::diagnosis;
use super::tickets::{Field, Focus, TicketDesk, deliver_ticket};
use super::{Captured, Delivered, DeliveryTicket, LastTarget};
use ibis_core::destination::{AppPaste, CopyReason};

mod give_back;
mod input;

pub use super::windows_clipboard::render::clipboard_message;
#[cfg(test)]
use super::windows_clipboard::sequence;
pub use super::windows_clipboard::{ClipboardMark, ReaderWait};
pub use give_back::GiveBack;

static NAME_WORKER: LazyLock<QueryWorker> = LazyLock::new(QueryWorker::default);
static PASSWORD_QUERIES: LazyLock<PasswordQueries> = LazyLock::new(PasswordQueries::default);
static SELECTION_QUERIES: LazyLock<PasswordQueries> = LazyLock::new(PasswordQueries::default);
static KEYS: Mutex<PasteKeys> = Mutex::new(PasteKeys {
    control: false,
    v: false,
});

/// UI Automation waits on the app in front, which may be busy. A field that
/// does not answer in time has not proved that it is safe to paste.
const ASK_LIMIT: Duration = Duration::from_millis(250);
/// Within `ASK_LIMIT`, so the capture still returns the field it has.
const DESCRIBE_LIMIT: Duration = Duration::from_millis(180);

/// winsafe handles are Send but neither Clone nor Sync. Share an immutable
/// HWND by borrowing it under a lock; no raw copying or unsafe is needed.
#[derive(Clone)]
pub struct Window {
    handle: Arc<Mutex<w::HWND>>,
    pub(super) focus: Focus,
    /// When its process began: Windows can give both numbers to another one.
    started: Option<(u32, u32)>,
}

/// When the process behind `window` began.
fn started(window: &w::HWND) -> Option<(u32, u32)> {
    let (_, pid) = window.GetWindowThreadProcessId();
    let process = w::HPROCESS::OpenProcess(co::PROCESS::QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let (began, ..) = process.GetProcessTimes().ok()?;
    Some((began.dwHighDateTime, began.dwLowDateTime))
}

fn same_process(expected: Option<(u32, u32)>, current: Option<(u32, u32)>) -> bool {
    expected.is_some() && expected == current
}

#[test]
fn a_reused_window_and_pid_still_require_the_original_process_start() {
    assert!(same_process(Some((1, 2)), Some((1, 2))));
    assert!(!same_process(Some((1, 2)), Some((1, 3))));
    assert!(!same_process(None, None));
}

/// Read the foreground queue in one snapshot, without messaging the app.
/// The caret rectangle is layout geometry, not a position in a document.
fn focused_control(window: usize) -> Option<std::num::NonZeroUsize> {
    let info = w::GetGUIThreadInfo(0).ok()?;
    if info.hwndActive.ptr() as usize != window {
        return None;
    }
    std::num::NonZeroUsize::new(info.hwndFocus.ptr() as usize)
}

/// The app in front, before the picker shows; its window is kept unless it is
/// Ibis itself, so showing the picker again keeps the earlier one.
pub fn capture() -> (Option<Front>, Option<Window>) {
    let Some(handle) = w::HWND::GetForegroundWindow() else {
        return (None, None);
    };
    // Freeze focus before the name and selection queries can wait.
    let window = handle.ptr() as usize;
    let mut focus = Focus {
        active: window,
        control: focused_control(window),
        selection: None,
        runtime: None,
    };
    let began = started(&handle);
    let mut front = front(&handle, true);
    if let Some(front) = front
        .as_mut()
        .filter(|front| u32::try_from(front.pid).ok() != Some(std::process::id()))
    {
        front.search = selection_and_focus(front.pid, &mut focus);
    }
    let target = Window {
        started: began,
        handle: Arc::new(Mutex::new(handle)),
        focus,
    };
    (front, Some(target))
}

/// `capture::press_takes_target` for the window in front now.
pub fn press_takes_target() -> bool {
    let own = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    super::capture::press_takes_target(foreground_pid(), own, false)
}

/// The app behind `window`, by executable file name and process; never the
/// window's title. Only a digest of its already-read full path is kept. Its name and rights are read
/// only for a capture, not for each check while the paste waits.
fn front(window: &w::HWND, capture: bool) -> Option<Front> {
    let (_, pid) = window.GetWindowThreadProcessId();
    let process = w::HPROCESS::OpenProcess(co::PROCESS::QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let path = process.QueryFullProcessImageName(co::PROCESS_NAME::WIN32).ok()?;
    let id = path.rsplit(['\\', '/']).next().map(str::to_owned);
    let app_identity = id
        .as_deref()
        .and_then(|id| super::capture::app_identity(super::System::Windows, id, &path));
    let name = if capture {
        let executable = id.clone().unwrap_or_default();
        // Version resources can live on an unavailable share. Only the
        // worker touches that file; the picker waits at most 50 ms.
        Some(display_name(&NAME_WORKER, executable, move || described(&path)))
    } else {
        None
    };
    Some(Front {
        id,
        app_identity,
        pid: i32::try_from(pid).ok()?,
        name,
        elevated: capture && above_ibis(&process),
        ..Front::default()
    })
}

fn runtime_id(field: &uiautomation::UIElement) -> Option<Vec<i32>> {
    field.get_runtime_id().ok().filter(|id| (1..=128).contains(&id.len()))
}

/// Keep the focused element's ID even for an empty selection or a control
/// without a text pattern. Use the existing bounded worker for both reads.
fn selection_and_focus(pid: i32, focus: &mut Focus) -> Option<SelectedText> {
    let position = Arc::new(std::sync::OnceLock::new());
    let worker = position.clone();
    let (runtime, search) = SELECTION_QUERIES.selection(pid, ASK_LIMIT, move |observed| {
        if foreground_pid() != Some(pid) {
            return None;
        }
        let field = settled_field(pid, &uiautomation::UIAutomation::new().ok()?)?;
        if foreground_pid() != Some(pid) || field.get_process_id().ok()? != u32::try_from(pid).ok()? {
            return None;
        }
        if let Some(runtime) = runtime_id(&field) {
            let _ = observed.set(runtime);
        }
        if field.is_password().unwrap_or(true) {
            return None;
        }
        let range = selection(&field)?;
        let limit = i32::try_from(super::capture::SHORT_SELECTION + 1).ok()?;
        let search = range.get_text(limit).ok().and_then(|text| Selection::of_text(&text).1);
        if let Some(offsets) = offsets(range) {
            let _ = worker.set(offsets);
        }
        search
    });
    focus.runtime = runtime;
    focus.selection = position.get().copied();
    search
}

/// The field with the keyboard. Chrome and the apps built on it (VS Code, Obsidian)
/// name only their page until the first question makes them describe what is in it.
/// The paste would then find another field than the one captured and only copy, so
/// the first capture of each such process waits a moment for the real one.
fn settled_field(pid: i32, automation: &uiautomation::UIAutomation) -> Option<uiautomation::UIElement> {
    static ASKED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let field = automation.get_focused_element().ok()?;
    if field.get_framework_id().ok().as_deref() != Some("Chrome") || !first_time(&mut *ASKED.lock().ok()?, pid) {
        return Some(field);
    }
    let began = std::time::Instant::now();
    Some(settled(
        field,
        |field| selection(field).is_some(),
        || {
            if began.elapsed() >= DESCRIBE_LIMIT {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
            automation.get_focused_element().ok()
        },
    ))
}

/// A process number used again only costs its first citation the paste.
fn first_time(asked: &mut Vec<i32>, pid: i32) -> bool {
    let first = !asked.contains(&pid);
    if first {
        asked.push(pid);
    }
    first
}

/// The first field that names its selection, or the last one there was when `next` gives up.
fn settled<T>(mut field: T, names_selection: impl Fn(&T) -> bool, mut next: impl FnMut() -> Option<T>) -> T {
    while !names_selection(&field) {
        let Some(later) = next() else { break };
        field = later;
    }
    field
}

fn selection(field: &uiautomation::UIElement) -> Option<uiautomation::patterns::UITextRange> {
    let pattern = field.get_pattern::<uiautomation::patterns::UITextPattern>().ok()?;
    let [range] = pattern.get_selection().ok()?.try_into().ok()?;
    Some(range)
}

/// Move only the detached UIA range, never the user's caret. Count from the
/// start without asking for the surrounding document text or relying on layout.
fn offsets(range: uiautomation::patterns::UITextRange) -> Option<(i32, i32)> {
    use uiautomation::types::{
        TextPatternRangeEndpoint::{End, Start},
        TextUnit,
    };
    let count = |end| {
        range
            .move_endpoint_by_unit(end, TextUnit::Character, -i32::MAX)
            .ok()?
            .checked_neg()
    };
    Some((count(Start)?, count(End)?))
}

/// The app's own name from its version resource, such as "Microsoft Word".
fn described(path: &str) -> Option<String> {
    let info = w::HVERSIONINFO::GetFileVersionInfo(path).ok()?;
    let language = *info.langs_and_cps().ok()?.first()?;
    let name = info.str_val(language, "FileDescription").ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The process runs at a higher integrity level than Ibis, so Windows would
/// silently drop keystrokes sent to it. A level Ibis cannot read counts as higher.
fn above_ibis(process: &w::HPROCESS) -> bool {
    match (integrity(process), integrity(&w::HPROCESS::GetCurrentProcess())) {
        (Some(target), Some(own)) => target > own,
        _ => true,
    }
}

/// The mandatory label's level, such as 0x2000 for medium and 0x3000 for high.
fn integrity(process: &w::HPROCESS) -> Option<u32> {
    let token = process.OpenProcessToken(co::TOKEN::QUERY).ok()?;
    let info = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::IntegrityLevel)
        .ok()?;
    let w::TokenInfo::IntegrityLevel(label) = info else {
        return None;
    };
    label.Label.Sid()?.SubAuthority().last().map(co::RID::raw)
}

/// Keys the person may still hold from the picker. `SendInput` would add them
/// to Ctrl+V, and Ctrl+Alt+V types a character on some layouts.
const HELD: [co::VK; 5] = [co::VK::SHIFT, co::VK::CONTROL, co::VK::MENU, co::VK::LWIN, co::VK::RWIN];

fn keys_held() -> bool {
    input::return_held() || HELD.into_iter().any(w::GetAsyncKeyState)
}

/// The app behind `window` could open the clipboard now. A reader reacting to
/// the copy, such as clipboard history, may hold it open; an app given Ctrl+V
/// then cannot open it and drops the paste without a sign, so the paste waits
/// as it waits for held keys. The probe opens it for that window, never for
/// no window: such an open succeeds over another open without a window and,
/// closing, ends it. Opening and closing changes no content or sequence number.
fn clipboard_free(window: &w::HWND) -> bool {
    clipboard_win::Clipboard::new_for(window.ptr()).is_ok()
}

fn foreground_pid() -> Option<i32> {
    let window = w::HWND::GetForegroundWindow()?;
    i32::try_from(window.GetWindowThreadProcessId().1).ok()
}

/// Check the identity of the same element we ask about password entry.
fn focused_field(pid: i32, check_runtime: bool) -> Option<Field> {
    let native_pid = u32::try_from(pid).ok()?;
    // A thread of its own: UI Automation needs COM set up on the thread that
    // calls it, and a hung app must not hold the paste.
    // uiautomation 0.25.1 exposes neither CUIAutomation8 nor connection or
    // transaction timeout setters. Keep the caller deadline and PID permits.
    PASSWORD_QUERIES
        .run(pid, ASK_LIMIT, move || {
            if foreground_pid() != Some(pid) {
                return None;
            }
            let field = uiautomation::UIAutomation::new().ok()?.get_focused_element().ok()?;
            if field.get_process_id().ok()? != native_pid {
                return None;
            }
            let password = field.is_password().ok()?;
            Some(Field {
                password,
                selection: if check_runtime && !password {
                    selection(&field).and_then(offsets)
                } else {
                    None
                },
                runtime: if check_runtime && !password {
                    runtime_id(&field)
                } else {
                    None
                },
            })
        })
        .flatten()
}

/// Ctrl+V to whatever has the keyboard, in one call, so no other input lands
/// between the four events.
fn send_paste(ready: impl Fn() -> bool) -> bool {
    let Ok(mut keys) = KEYS.lock() else {
        return false;
    };
    keys.paste(send_inputs, std::thread::sleep, ready)
}

/// Ctrl and V, each still down from a paste that could not release it; the
/// next delivery releases them first.
pub fn keys_pending() -> (bool, bool) {
    KEYS.lock().map_or((true, true), |keys| (keys.control, keys.v))
}

fn send_inputs(events: &[PasteEvent]) -> u32 {
    let inputs: Vec<_> = events
        .iter()
        .map(|event| match event {
            PasteEvent::ControlDown => press(co::VK::CONTROL, false),
            PasteEvent::VDown => press(co::VK::CHAR_V, false),
            PasteEvent::VUp => press(co::VK::CHAR_V, true),
            PasteEvent::ControlUp => press(co::VK::CONTROL, true),
        })
        .collect();
    w::SendInput(&inputs).unwrap_or(0)
}

/// The picker and policy state supplied by the desktop shell.
pub trait Host {
    fn picker_hwnd(&self) -> Option<usize>;
    fn last_target(&self) -> &LastTarget;
    fn app_choice(&self, captured: &Captured) -> Result<Option<AppPaste>, CopyReason>;
    fn generation(&self) -> u64;
    /// The engine still holds this delivery's grant, read as the keys go out:
    /// a grant released early, such as by an engine that quit, pastes nothing.
    fn delivery_active(&self) -> bool;
}

/// Paste using the ticket taken by the host at delivery entry.
/// While the picker still has the keyboard, as it hides for a paste: give it
/// to the captured window. Done later, from the background, it could take the
/// keyboard from an app the person turned to.
pub fn return_focus(host: &impl Host) {
    input::watch();
    let Some(picker) = host.picker_hwnd().and_then(picker_window) else {
        return;
    };
    if w::HWND::GetForegroundWindow().as_ref() != Some(&picker) {
        return;
    }
    let window = host.last_target().target_window();
    if let Some(window) = window.as_ref().and_then(|window| window.handle.lock().ok())
        && window.IsWindow()
        && window.IsWindowVisible()
        && !window.IsIconic()
    {
        window.SetForegroundWindow();
    }
}

pub fn deliver_copy(host: &impl Host, setting: impl Fn() -> Option<bool>, ticket: Option<DeliveryTicket>) -> Delivered {
    // Resolve the HWND before taking any destination, key or window lock.
    let desk = Win {
        host,
        picker: host.picker_hwnd().and_then(picker_window),
        held_back: Cell::new(false),
    };
    // Missing/stale receipts must not strand keys from an earlier copy.
    if !desk.release_keys() {
        return Delivered::KeyReleaseFailed;
    }
    let Some(ticket) = ticket else {
        return Delivered::Copied(CopyReason::PasteUnavailable);
    };
    let result = deliver_ticket(&desk, &ticket, setting);
    #[cfg(debug_assertions)]
    if result == Delivered::Copied(CopyReason::TargetChanged) {
        record_refusal();
    }
    result
}

// Only after delivery, outside the input locks. The matches check clears
// this file alongside NativePaste's .result before each Return.
#[cfg(debug_assertions)]
fn record_refusal() {
    use std::io::Write;
    let Some(root) = std::env::var_os("IBIS_TEST_ROOT") else {
        return;
    };
    let gate = std::path::PathBuf::from(root).join("home").join("matches-handoff");
    if ibis_os::paths::test_profile()
        && gate.is_absolute()
        && std::env::var_os("IBIS_CHECK_HANDOFF").as_deref() == Some(gate.as_os_str())
        && let Ok(mut file) = std::fs::File::create_new(gate.with_extension("guard"))
    {
        let (stage, guard) = diagnosis::last();
        let _ = write!(file, "{stage} {guard}");
    }
}

struct Win<'a, H> {
    host: &'a H,
    picker: Option<w::HWND>,
    held_back: Cell<bool>,
}

impl<H> Win<'_, H> {
    /// Keys and clipboard are free now, or the paste waits for them.
    fn free(&self, window: &w::HWND) -> Result<(), &'static str> {
        let free = if keys_held() {
            Err("keys")
        } else if !clipboard_free(window) {
            Err("clipboard-busy")
        } else {
            Ok(())
        };
        self.held_back.set(free.is_err());
        free
    }
}

fn picker_window(known: usize) -> Option<w::HWND> {
    let mut picker = None;
    // Obtain a winsafe handle from its safe native enumeration API. Compare
    // only the already-known HWND, without reading titles or wrapping raw pointers.
    let _ = w::EnumWindows(|window| {
        if window.ptr() as usize == known && window.GetWindowThreadProcessId().1 == std::process::id() {
            picker = Some(window);
            false
        } else {
            true
        }
    });
    picker
}

impl<H: Host> TicketDesk for Win<'_, H> {
    type Window = Window;

    fn app_choice(
        &self,
        captured: &super::Captured,
    ) -> Result<Option<ibis_core::destination::AppPaste>, ibis_core::destination::CopyReason> {
        self.host.app_choice(captured)
    }

    fn generation(&self) -> u64 {
        self.host.generation()
    }

    fn picker_hidden(&self) -> bool {
        // This guard runs under LastTarget and KEYS immediately before input.
        self.picker.as_ref().is_some_and(|picker| {
            picker.IsWindow() && picker.GetWindowThreadProcessId().1 == std::process::id() && !picker.IsWindowVisible()
        })
    }

    fn restore(&self, window: &Window, pid: i32) -> bool {
        let captured = window.started;
        let Ok(window) = window.handle.lock() else {
            return false;
        };
        if !same_process(captured, started(&window))
            || !window.IsWindow()
            || !window.IsWindowVisible()
            || window.IsIconic()
            || i32::try_from(window.GetWindowThreadProcessId().1).ok() != Some(pid)
        {
            return false;
        }
        // The picker handed the app the keyboard as it hid (`return_focus`).
        // From here the paste only waits for it: forcing it back could take
        // the keyboard from an app the person turned to meanwhile.
        true
    }

    fn window_in_front(&self, window: &Window) -> bool {
        w::HWND::GetForegroundWindow().is_some_and(|front| {
            front.ptr() as usize == window.focus.active
                && same_process(window.started, started(&front))
                && front.IsWindow()
                && front.IsWindowVisible()
                && !front.IsIconic()
        })
    }

    fn check_clipboard(&self, ticket: i64) -> Result<(), CopyReason> {
        let mark = ClipboardMark::from_ticket(ticket);
        // Another reader can take the citation's data before the paste. It is still the citation.
        let taken = super::windows_clipboard::render::proof();
        let mark = taken
            .as_ref()
            .and_then(|taken| mark.rendered(taken.get()?))
            .unwrap_or(mark);
        match mark.current() {
            Some(true) => Ok(()),
            Some(false) => Err(CopyReason::ClipboardChanged),
            None => Err(CopyReason::PasteUnavailable),
        }
    }

    fn post_if(&self, pid: i32, ready: impl Fn() -> bool, last: impl Fn() -> bool) -> bool {
        // Policy saves use this same lock: key-downs cannot follow a saved refusal.
        self.host.last_target().post_if_ready(|| {
            send_paste(|| {
                if foreground_pid() != Some(pid) || !ready() {
                    return false;
                }
                // A clipboard manager can come in while the checks above wait.
                if !w::HWND::GetForegroundWindow().is_some_and(|window| self.free(&window).is_ok()) || !last() {
                    return false;
                }
                super::windows_clipboard::render::expect(pid);
                // Escape and the opening shortcut revoke the shell grant even
                // during the last clipboard and foreground checks.
                self.host.delivery_active()
            })
        })
    }
    fn release_keys(&self) -> bool {
        let Ok(mut keys) = KEYS.lock() else {
            return false;
        };
        keys.release(send_inputs, std::thread::sleep)
    }

    fn keys_unreleased(&self) -> bool {
        KEYS.lock().map_or(true, |keys| keys.pending())
    }

    /// `None` also while another window, even of the same app, is in front,
    /// while a key from the picker is still held and while another process
    /// has the clipboard open, so the paste waits for the keyboard and the
    /// clipboard to be free as it waits for the window.
    fn frontmost(&self) -> Option<Front> {
        let Some(window) = w::HWND::GetForegroundWindow() else {
            #[cfg(debug_assertions)]
            diagnosis::guard("foreground");
            return None;
        };
        if let Err(_guard) = self.free(&window) {
            #[cfg(debug_assertions)]
            diagnosis::guard(_guard);
            return None;
        }
        let app = front(&window, false);
        #[cfg(debug_assertions)]
        if app.is_none() {
            diagnosis::guard("process");
        }
        app
    }

    fn held_back(&self) -> bool {
        self.held_back.get()
    }

    fn person_acted(&self) -> bool {
        input::person_acted()
    }

    fn focused_field(&self, pid: i32, check_runtime: bool) -> Option<Field> {
        focused_field(pid, check_runtime)
    }

    fn captured_focus(window: &Window) -> &Focus {
        &window.focus
    }

    fn focused_control(&self, window: usize) -> Option<std::num::NonZeroUsize> {
        focused_control(window)
    }

    fn wait(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// One key going down or up.
fn press(key: co::VK, up: bool) -> w::HwKbMouse {
    w::HwKbMouse::Kb(w::KEYBDINPUT {
        wVk: key,
        wScan: u16::try_from(w::MapVirtualKey(u32::from(key.raw()), co::MAPVK::VK_TO_VSC)).unwrap_or(0),
        dwFlags: if up {
            co::KEYEVENTF::KEYUP
        } else {
            co::KEYEVENTF::NoValue
        },
        ..Default::default()
    })
}

#[cfg(test)]
#[allow(unsafe_code, clippy::panic)]
#[path = "windows_bstr_test.rs"]
mod exact_bstr;

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::paste::notepad_test::{
        Candidate, CandidateKind, CapturedEditor, EditorIdentity, EditorKind, Failure, Query, QueryStep, Reading,
        Session, Stage, activate, legacy_value, qualify_paste, read_document, select_document, wait_for,
    };
    use std::process::Command;

    /// VS Code gave its page at first and its editor 30 ms later, so the first paste only copied.
    #[test]
    fn the_first_capture_waits_for_the_field_and_later_ones_do_not() {
        let mut asked = Vec::new();
        assert!(first_time(&mut asked, 7) && !first_time(&mut asked, 7) && first_time(&mut asked, 8));
        let mut answers = ["page", "editor", "other"].into_iter();
        assert_eq!(settled("page", |field| *field != "page", || answers.next()), "editor");
        assert_eq!(answers.next(), Some("other"));
        assert_eq!(settled("page", |field| *field != "page", || None), "page");
    }

    fn uia<T>(result: uiautomation::errors::Result<T>, stage: Stage) -> Result<T, Failure> {
        result.map_err(|error| Failure {
            code: Some(error.code()),
            ..Failure::new(stage)
        })
    }

    fn win<T>(result: Result<T, co::ERROR>, stage: Stage) -> Result<T, Failure> {
        result.map_err(|error| Failure {
            code: Some(error.raw() as i32),
            ..Failure::new(stage)
        })
    }

    fn identity(field: &uiautomation::UIElement) -> Result<EditorIdentity, Failure> {
        let process = uia(field.get_process_id(), Stage::Identity)?;
        let runtime = uia(field.get_runtime_id(), Stage::Identity)?;
        EditorIdentity::new(process, runtime).ok_or(Failure::new(Stage::Identity))
    }

    #[derive(Clone)]
    struct ClassicWindow {
        root: EditorIdentity,
        root_window: isize,
        editor_window: isize,
    }

    #[derive(Clone)]
    struct NativeEditor {
        captured: CapturedEditor,
        classic: Option<ClassicWindow>,
    }

    fn native_handle(field: &uiautomation::UIElement) -> Result<isize, Failure> {
        let handle = uia(field.get_native_window_handle(), Stage::Identity)?;
        if handle.is_invalid() {
            return Err(Failure::new(Stage::Identity));
        }
        let handle: &windows::Win32::Foundation::HANDLE = handle.as_ref();
        Ok(handle.0 as isize)
    }

    /// Reacquire native handles safely from the owned foreground window, never
    /// reconstruct a handle from the captured integer. Only fixed errors leave.
    fn validate_classic(
        automation: &uiautomation::UIAutomation,
        field: &uiautomation::UIElement,
        binding: &ClassicWindow,
        owner: &EditorIdentity,
    ) -> Result<(), Failure> {
        use uiautomation::types::ControlType;
        if identity(field)? != *owner
            || native_handle(field)? != binding.editor_window
            || uia(field.get_classname(), Stage::Editor)? != "Edit"
            || uia(field.get_control_type(), Stage::Editor)? != ControlType::Edit
            || uia(field.is_offscreen(), Stage::Editor)?
            || !uia(field.is_enabled(), Stage::Editor)?
        {
            return Err(Failure::new(Stage::Identity));
        }
        if uia(field.is_password(), Stage::Password)? {
            return Err(Failure::new(Stage::Password));
        }
        let walker = uia(automation.create_tree_walker(), Stage::Editor)?;
        let parent = uia(walker.get_parent(field), Stage::Identity)?;
        if identity(&parent)? != binding.root || native_handle(&parent)? != binding.root_window {
            return Err(Failure::new(Stage::Identity));
        }
        let root = w::HWND::GetForegroundWindow().ok_or(Failure::new(Stage::Foreground))?;
        if root.ptr() as isize != binding.root_window
            || root.GetWindowThreadProcessId().1 != owner.process
            || !root.IsWindow()
        {
            return Err(Failure::new(Stage::Identity));
        }
        let mut result = Err(Failure::new(Stage::Identity));
        root.EnumChildWindows(|child| {
            if child.ptr() as isize == binding.editor_window {
                result = (|| {
                    if !child.IsWindow()
                        || !child.IsWindowVisible()
                        || !child.IsWindowEnabled()
                        || child.GetWindowThreadProcessId().1 != owner.process
                        || win(child.GetParent(), Stage::Identity)?.ptr() != root.ptr()
                        || !win(child.GetClassName(), Stage::Editor)?.eq_ignore_ascii_case("Edit")
                    {
                        return Err(Failure::new(Stage::Identity));
                    }
                    let mut info = w::WINDOWINFO::default();
                    win(child.GetWindowInfo(&mut info), Stage::Password)?;
                    if info.dwStyle.raw() & co::ES::PASSWORD.raw() != 0 {
                        return Err(Failure::new(Stage::Password));
                    }
                    Ok(())
                })();
            }
            true
        });
        result
    }

    fn strict_legacy_property(value: uiautomation::variants::Variant) -> Result<String, Failure> {
        super::exact_bstr::owned_text(value.as_ref())
    }

    fn strict_legacy_capability(value: uiautomation::variants::Variant) -> Result<Option<bool>, Failure> {
        use uiautomation::variants::Value;
        if value.get_type() != windows::Win32::System::Variant::VT_BOOL {
            return Ok(None);
        }
        Ok(match uia(value.get_value(), Stage::Pattern)? {
            Value::BOOL(available) => Some(available),
            _ => None,
        })
    }

    fn classic_text(field: &uiautomation::UIElement) -> Result<String, Failure> {
        use uiautomation::{patterns::UILegacyIAccessiblePattern, types::UIProperty};
        let available = strict_legacy_capability(uia(
            field.get_property_value(UIProperty::IsLegacyIAccessiblePatternAvailable),
            Stage::Pattern,
        )?)?;
        (|| {
            if available != Some(true) {
                return Err(Failure::new(Stage::Pattern));
            }
            let pattern = uia(field.get_pattern::<UILegacyIAccessiblePattern>(), Stage::Pattern)?;
            let text_role =
                uia(pattern.get_role(), Stage::Editor)? == windows::Win32::UI::Accessibility::ROLE_SYSTEM_TEXT;
            let protected = uia(pattern.get_state(), Stage::Password)?
                & windows::Win32::UI::WindowsAndMessaging::STATE_SYSTEM_PROTECTED
                != 0;
            legacy_value(
                available,
                text_role,
                protected,
                || {
                    strict_legacy_property(uia(
                        field.get_property_value(UIProperty::LegacyIAccessibleValue),
                        Stage::Read,
                    )?)
                },
                // A successful real getter corroborates the raw property;
                // unsupported-property defaults can never establish emptiness.
                || uia(pattern.get_value(), Stage::Read),
            )
        })()
        .map_err(|failure| failure.with_legacy(available))
    }

    /// A packaged Notepad can hand off to an existing process. Match its class
    /// or executable, then the synthetic document, never the launcher's PID.
    fn notepad_window(document: &str) -> Option<w::HWND> {
        let mut found = None;
        w::EnumWindows(|window| {
            if found.is_none()
                && window.IsWindowVisible()
                && (window
                    .GetClassName()
                    .is_ok_and(|class| class.eq_ignore_ascii_case("Notepad"))
                    || front(&window, false)
                        .and_then(|front| front.id)
                        .is_some_and(|id| id.eq_ignore_ascii_case("notepad.exe")))
                && window.GetWindowText().is_ok_and(|title| title.contains(document))
            {
                found = Some(window);
            }
            // Stopping enumeration early makes winsafe return GetLastError,
            // which need not describe a failure. Finish the enumeration instead.
            true
        })
        .unwrap_or_else(|error| {
            panic!(
                "{:?}",
                Failure {
                    code: Some(error.raw() as i32),
                    ..Failure::new(Stage::Window)
                }
            )
        });
        found
    }

    /// The caller deadline also bounds a busy Notepad UI Automation provider.
    fn focused_text(worker: &Query, diagnostics: &QueryWorker, editor: &NativeEditor) -> Result<Reading, Failure> {
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        let query_editor = editor.clone();
        let result = worker.run(
            deadline.saturating_duration_since(std::time::Instant::now()),
            move |step| {
                step(QueryStep::Automation);
                let automation = uia(uiautomation::UIAutomation::new(), Stage::Automation)?;
                step(QueryStep::FocusedElement);
                let field = uia(automation.get_focused_element(), Stage::Focus)?;
                let query_owner = &query_editor.captured.identity;
                step(QueryStep::Identity);
                let current = identity(&field)?;
                if current != *query_owner {
                    return Err(Failure {
                        focused: Some(false),
                        ..Failure::new(Stage::Identity)
                    });
                }
                step(QueryStep::Password);
                if uia(field.is_password(), Stage::Password)? {
                    return Err(Failure {
                        focused: Some(true),
                        ..Failure::new(Stage::Password)
                    });
                }
                // Reject another field before reading any of its text. Keep
                // COM objects on this query thread; only values leave it.
                if let Some(binding) = &query_editor.classic {
                    step(QueryStep::ValidateClassic);
                    validate_classic(&automation, &field, binding, query_owner)?;
                }
                step(QueryStep::ReadDocument);
                let text = read_document(
                    query_editor.captured.kind,
                    || {
                        let pattern = uia(
                            field.get_pattern::<uiautomation::patterns::UITextPattern>(),
                            Stage::Pattern,
                        )?;
                        let range = uia(pattern.get_document_range(), Stage::Range)?;
                        uia(range.get_text(-1), Stage::Read)
                    },
                    || classic_text(&field),
                )?;
                step(QueryStep::FocusedElement);
                let after = uia(automation.get_focused_element(), Stage::Focus)?;
                step(QueryStep::Identity);
                if identity(&after)? != *query_owner {
                    return Err(Failure {
                        focused: Some(false),
                        ..Failure::new(Stage::Identity)
                    });
                }
                if let Some(binding) = &query_editor.classic {
                    step(QueryStep::ValidateClassic);
                    validate_classic(&automation, &after, binding, query_owner)?;
                }
                Ok(Reading { editor: current, text })
            },
        );
        let failure = match result {
            Ok(reading) => return Ok(reading),
            Err(failure) if failure.stage == Stage::Pattern => failure,
            Err(failure) => return Err(failure),
        };
        // Optional probes share the original query deadline. Retain the
        // primary pattern error even if the diagnostic worker is busy or hangs.
        // Its retained permit cannot block the next primary qualification read.
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let owner = editor.captured.identity.clone();
        let capabilities = (!remaining.is_zero())
            .then(|| {
                diagnostics.run(remaining, move || {
                    use uiautomation::{types::UIProperty, variants::Value};
                    let automation = uiautomation::UIAutomation::new().ok()?;
                    let field = automation.get_focused_element().ok()?;
                    if identity(&field).ok()? != owner || field.is_password().ok()? {
                        return None;
                    }
                    let pattern = field
                        .get_property_value(UIProperty::IsTextPatternAvailable)
                        .ok()
                        .and_then(|value| value.get_value().ok())
                        .and_then(|value| match value {
                            Value::BOOL(available) => Some(available),
                            _ => None,
                        });
                    let handle = field.get_native_window_handle().ok().map(|handle| !handle.is_invalid());
                    let after = automation.get_focused_element().ok()?;
                    (identity(&after).ok()? == owner).then_some((pattern, handle))
                })
            })
            .flatten()
            .flatten();
        Err(failure.with_capabilities(capabilities))
    }

    fn tap(key: co::VK) {
        let sent = w::SendInput(&[press(key, false), press(key, true)]);
        if sent != Ok(2) {
            let _ = w::SendInput(&[press(key, true)]);
            panic!(
                "{:?}",
                Failure {
                    code: sent.err().map(|error| error.raw() as i32),
                    ..Failure::new(Stage::Input)
                }
            );
        }
    }

    /// Recover the editor explicitly: ALT can arrive after asynchronous
    /// activation and select Notepad's menu instead of its document.
    fn focus_document(worker: &Query, hwnd: isize, pid: u32) -> Result<NativeEditor, Failure> {
        worker.run(Duration::from_secs(1), move |step| {
            use uiautomation::types::{TreeScope, UIProperty};
            step(QueryStep::Automation);
            let automation = uia(uiautomation::UIAutomation::new(), Stage::Automation)?;
            step(QueryStep::ElementFromHandle);
            let root = uia(automation.element_from_handle(hwnd.into()), Stage::Window)?;
            step(QueryStep::EditorCondition);
            let walker = uia(automation.create_tree_walker(), Stage::Editor)?;
            let modern = uia(
                automation.create_property_condition(UIProperty::ClassName, "RichEditD2DPT".into(), None),
                Stage::Editor,
            )?;
            let classic = uia(
                automation.create_property_condition(UIProperty::ClassName, "Edit".into(), None),
                Stage::Editor,
            )?;
            let supported = uia(automation.create_or_condition(modern, classic), Stage::Editor)?;
            // UIMatcher::find_all walks the entire raw tree on this client,
            // with several cross-process calls per node. Its timeout(0)
            // disables retries, not that walk. Filter at the provider in a
            // single scoped FindAll; keep every eligible document so the
            // selector still rejects ambiguity. Never search the desktop.
            step(QueryStep::FindEditors);
            let fields = uia(root.find_all(TreeScope::Descendants, &supported), Stage::Editor)?;
            step(QueryStep::ClassifyEditors);
            let fields = fields.into_iter().try_fold(Vec::new(), |mut fields, field| {
                if uia(field.get_process_id(), Stage::Editor)? == pid
                    && !uia(field.is_offscreen(), Stage::Editor)?
                    && uia(field.is_enabled(), Stage::Editor)?
                {
                    fields.push(field);
                }
                Ok::<_, Failure>(fields)
            })?;
            if fields.len() > 128 {
                return Err(Failure::new(Stage::Editor));
            }
            let candidates = fields
                .iter()
                .map(|field| {
                    use uiautomation::types::ControlType;
                    let kind = match uia(field.get_classname(), Stage::Editor)?.as_str() {
                        "RichEditD2DPT" if uia(field.get_control_type(), Stage::Editor)? == ControlType::Document => {
                            CandidateKind::ModernDocument
                        }
                        "Edit"
                            if uia(field.get_control_type(), Stage::Editor)? == ControlType::Edit
                                && uia(
                                    automation.compare_elements(&uia(walker.get_parent(field), Stage::Editor)?, &root),
                                    Stage::Editor,
                                )? =>
                        {
                            CandidateKind::ClassicRootEdit
                        }
                        _ => CandidateKind::Other,
                    };
                    let editor = if matches!(kind, CandidateKind::Other) {
                        None
                    } else {
                        Some(identity(field)?)
                    };
                    Ok(Candidate {
                        kind: Some(kind),
                        editor,
                    })
                })
                .collect::<Result<Vec<_>, Failure>>()?;
            let owner = select_document(&candidates)?;
            let selected = candidates
                .iter()
                .position(|candidate| candidate.editor.as_ref() == Some(&owner.identity))
                .ok_or(Failure::new(Stage::Editor))?;
            let editor = &fields[selected];
            if owner.identity.process != pid {
                return Err(Failure::new(Stage::Identity));
            }
            let classic = if owner.kind == EditorKind::ClassicRootEdit {
                let root_identity = identity(&root)?;
                if root_identity.process != pid {
                    return Err(Failure::new(Stage::Identity));
                }
                Some(ClassicWindow {
                    root: root_identity,
                    root_window: hwnd,
                    editor_window: native_handle(editor)?,
                })
            } else {
                None
            };
            step(QueryStep::SetFocus);
            uia(editor.set_focus(), Stage::Focus)?;
            step(QueryStep::FocusedElement);
            let focused = uia(automation.get_focused_element(), Stage::Focus)?;
            step(QueryStep::CompareFocus);
            if !uia(automation.compare_elements(editor, &focused), Stage::Focus)?
                || identity(&focused)? != owner.identity
            {
                return Err(Failure {
                    focused: Some(false),
                    ..Failure::new(Stage::Focus)
                });
            }
            if let Some(binding) = &classic {
                step(QueryStep::ValidateClassic);
                validate_classic(&automation, &focused, binding, &owner.identity)?;
            }
            Ok(NativeEditor {
                captured: owner,
                classic,
            })
        })
    }

    /// Neither a launcher nor a handed-off process proves exclusive ownership:
    /// both can contain restored documents. Keep handles, never force-kill.
    struct Notepad {
        session: Session<w::guard::CloseHandleGuard<w::HPROCESS>>,
        window: Option<w::HWND>,
    }

    impl Drop for Notepad {
        fn drop(&mut self) {
            eprintln!("Leaving Notepad open: its process may contain unrelated restored or shared documents.");
        }
    }

    #[test]
    fn ibis_reads_its_own_integrity_level_and_is_not_above_itself() {
        let own = w::HPROCESS::GetCurrentProcess();
        assert!(integrity(&own).is_some_and(|level| level >= 0x2000));
        assert!(!above_ibis(&own));
    }

    /// The whole Windows path on a real desktop: capture the app in front, see
    /// it is no password field, send one Ctrl+V and read the text it received.
    #[test]
    #[ignore = "drives Notepad on a desktop session; run it by hand on Windows with --ignored"]
    fn one_ctrl_v_pastes_the_clipboard_into_the_app_in_front() {
        let text = "[@synthetic2026]";
        let started = std::time::Instant::now();
        let seq_before_copy = sequence();
        // The clipboard crate Ibis copies with, so no shell needs to be on PATH.
        clipboard_win::set_clipboard_string(text).unwrap_or_else(|error| {
            panic!(
                "{:?}",
                Failure {
                    code: Some(error.raw_code()),
                    ..Failure::new(Stage::Input)
                }
            )
        });
        let seq_copied = sequence();
        // Open a new empty file so restored tabs cannot satisfy the readback.
        // Close our file handle before Notepad opens it on Windows.
        let file = tempfile::Builder::new()
            .prefix("ibis-notepad-")
            .suffix(".txt")
            .tempfile()
            .unwrap_or_else(|error| {
                panic!(
                    "{:?}",
                    Failure {
                        code: error.raw_os_error(),
                        ..Failure::new(Stage::Document)
                    }
                )
            })
            .into_temp_path();
        let document = file
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| panic!("{:?}", Failure::new(Stage::Document)));
        let mut notepad = Notepad {
            session: Session {
                launcher: Command::new("notepad.exe").arg(&file).spawn().unwrap_or_else(|error| {
                    panic!(
                        "{:?}",
                        Failure {
                            code: error.raw_os_error(),
                            ..Failure::new(Stage::Window)
                        }
                    )
                }),
                process: None,
            },
            window: None,
        };
        notepad.window = wait_for(Duration::from_secs(20), || notepad_window(document));
        let window = notepad
            .window
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", Failure::new(Stage::Window)));
        let front = front(window, true).unwrap_or_else(|| panic!("{:?}", Failure::new(Stage::Window)));
        assert!(!front.elevated, "{:?}", Failure::new(Stage::Window));
        let pid = window.GetWindowThreadProcessId().1;
        notepad.session.process = Some(
            win(
                w::HPROCESS::OpenProcess(
                    co::PROCESS::QUERY_LIMITED_INFORMATION | co::PROCESS::SYNCHRONIZE,
                    false,
                    pid,
                ),
                Stage::Window,
            )
            .unwrap_or_else(|failure| panic!("{failure:?}")),
        );
        let process = notepad
            .session
            .process
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", Failure::new(Stage::Window)));
        win(window.ShowWindowAsync(co::SW::RESTORE), Stage::Window).unwrap_or_else(|failure| panic!("{failure:?}"));
        let owned = || {
            let current_pid = window.GetWindowThreadProcessId().1;
            if current_pid == 0 {
                return Err(Failure::new(Stage::Window));
            }
            if win(process.WaitForSingleObject(Some(0)), Stage::Window)? != co::WAIT::TIMEOUT || current_pid != pid {
                return Err(Failure {
                    owned: Some(false),
                    ..Failure::new(Stage::Window)
                });
            }
            if !window.IsWindow() || !window.IsWindowVisible() || !window.IsWindowEnabled() || window.IsIconic() {
                return Err(Failure {
                    owned: Some(true),
                    ..Failure::new(Stage::Window)
                });
            }
            if !win(window.GetWindowText(), Stage::Document)?.contains(document) {
                return Err(Failure {
                    owned: Some(false),
                    ..Failure::new(Stage::Document)
                });
            }
            let foreground = w::HWND::GetForegroundWindow();
            if foreground.as_ref() != Some(window) {
                return Err(Failure {
                    owned: Some(true),
                    focused: foreground.as_ref().map(|_| false),
                    ..Failure::new(Stage::Foreground)
                });
            }
            Ok(())
        };
        let in_front = || owned().is_ok();
        let worker = Query::default();
        let diagnostics = QueryWorker::default();
        let hwnd = window.ptr() as isize;
        let mut editor = None;
        if !activate(
            Duration::from_secs(5),
            || {
                // SetForegroundWindow can return before the target's input
                // queue activates it. Wait before considering the ALT fallback.
                window.SetForegroundWindow();
            },
            in_front,
            || tap(co::VK::MENU),
            |used_alt| {
                owned().unwrap_or_else(|failure| panic!("{failure:?}"));
                if used_alt {
                    // Cancel menu mode even if ALT reached the newly activated
                    // window. Then focus the actual editor, not a search box.
                    tap(co::VK::ESCAPE);
                }
                let mut last = Failure::new(Stage::Focus);
                editor = Some(
                    wait_for(Duration::from_secs(5), || {
                        let result = owned()
                            .and_then(|()| {
                                focus_document(&worker, hwnd, pid).map_err(|failure| Failure {
                                    owned: Some(true),
                                    ..failure
                                })
                            })
                            .and_then(|identity| {
                                owned()?;
                                Ok(identity)
                            });
                        match result {
                            Ok(identity) => Some(identity),
                            Err(failure) => {
                                last = failure;
                                None
                            }
                        }
                    })
                    .unwrap_or_else(|| {
                        // Failure-only facts, never titles, paths, HWNDs or text.
                        eprintln!(
                            "DIAG readiness visible={} enabled={} iconic={} foreground_matches={} window_pid_matches={} launcher_pid_matches_window={}",
                            window.IsWindowVisible(),
                            window.IsWindowEnabled(),
                            window.IsIconic(),
                            w::HWND::GetForegroundWindow().as_ref() == Some(window),
                            window.GetWindowThreadProcessId().1 == pid,
                            notepad.session.launcher.id() == pid,
                        );
                        panic!("{last:?}")
                    }),
                );
            },
        ) {
            // A timeout alone is not grounds for skipping. Verify a live,
            // usable target and an explicit OS denial of our foreground right.
            assert!(
                win(process.WaitForSingleObject(Some(0)), Stage::Window)
                    .unwrap_or_else(|failure| panic!("{failure:?}"))
                    == co::WAIT::TIMEOUT,
                "{:?}",
                Failure::new(Stage::Window)
            );
            assert!(
                window.GetWindowThreadProcessId().1 == pid,
                "{:?}",
                Failure::new(Stage::Window)
            );
            assert!(
                window.IsWindow() && window.IsWindowVisible() && window.IsWindowEnabled(),
                "{:?}",
                Failure::new(Stage::Window)
            );
            let permission = w::AllowSetForegroundWindow(Some(w::GetCurrentProcessId()));
            if permission == Err(co::ERROR::ACCESS_DENIED) {
                eprintln!(
                    "UNAVAILABLE: Windows explicitly denied foreground permission after activation attempts: {:?}",
                    Failure {
                        code: Some(co::ERROR::ACCESS_DENIED.raw() as i32),
                        focused: Some(false),
                        ..Failure::new(Stage::Foreground)
                    }
                );
                return;
            }
            panic!(
                "{:?}",
                Failure {
                    code: permission.err().map(|error| error.raw() as i32),
                    ..Failure::new(Stage::Foreground)
                }
            );
        }
        let editor = editor.unwrap_or_else(|| panic!("{:?}", Failure::new(Stage::Identity)));
        let seq_before_qualify = sequence();
        let last_len = std::cell::Cell::new(None);
        let sent_at = std::cell::Cell::new(None);
        let seq_at_send = std::cell::Cell::new(None);
        let result = qualify_paste(
            &editor.captured,
            text,
            Duration::from_secs(5),
            |_| {
                owned()?;
                let reading = focused_text(&worker, &diagnostics, &editor).map_err(|failure| Failure {
                    owned: Some(true),
                    ..failure
                });
                owned()?;
                if let Ok(reading) = &reading {
                    last_len.set(Some(reading.text.encode_utf16().count()));
                }
                reading
            },
            || {
                let mut last = Failure::new(Stage::Password);
                wait_for(Duration::from_secs(5), || {
                    if let Err(failure) = owned() {
                        last = failure;
                        return None;
                    }
                    // Wait as delivery does: a clipboard reader reacting to the
                    // copy, such as clipboard history, would make Notepad drop it.
                    (focused_field(front.pid, false).is_some_and(|field| !field.password) && clipboard_free(window))
                        .then_some(())
                })
                .ok_or(last)
            },
            |ready| {
                let sent = send_paste(|| ready() && in_front() && !keys_held() && foreground_pid() == Some(front.pid));
                sent_at.set(Some(started.elapsed()));
                seq_at_send.set(sequence());
                sent
            },
        );
        if let Err(failure) = result {
            // Failure-only: lengths, counters and timings, never document text.
            let seq_at_failure = sequence();
            let clipboard_matches = clipboard_win::get_clipboard_string().map(|value| value == text);
            std::thread::sleep(Duration::from_secs(3));
            let late = focused_text(&worker, &diagnostics, &editor).map(|reading| reading.text.encode_utf16().count());
            eprintln!(
                "DIAG last_len={:?} late_len={:?} expected_len={} seq_before_copy={seq_before_copy:?} seq_copied={seq_copied:?} seq_before_qualify={seq_before_qualify:?} seq_at_send={:?} seq_at_failure={seq_at_failure:?} clipboard_matches={:?} sent_at={:?} failed_at={:?}",
                last_len.get(),
                late.ok(),
                text.len(),
                seq_at_send.get(),
                clipboard_matches.ok(),
                sent_at.get(),
                started.elapsed(),
            );
            panic!("{failure:?}");
        }
    }
}

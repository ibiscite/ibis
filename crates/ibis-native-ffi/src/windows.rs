//! In-process Win32 effects for the WinUI picker: which app was in front, the
//! citation's clipboard write and the Ctrl+V that pastes it there. The proofs
//! are `ibis_native::paste::windows`, as the desktop app used them; the engine
//! decides whether a delivery may paste, and this library only performs it.
//!
//! Every call comes from the picker's UI thread except `ibis_native_paste`,
//! which waits for the target app and runs on a worker.

use ibis_core::contract::ClipboardContent;
use ibis_core::destination::{AppPaste, CopyReason, System};
use ibis_native::paste::windows::{self, Host};
use ibis_native::paste::{CopiedReason, Delivered, LastTarget, capture};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

/// Every clipboard write of the process gets the next token; tokens never wrap.
static NEXT: Mutex<u32> = Mutex::new(1);
static TARGET: LazyLock<LastTarget> = LazyLock::new(|| LastTarget::new(write_token));
/// Picker presentations: one more when it shows, one more when it hides, so a
/// ticket pastes only after the presentation it was copied in has ended.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The picker window, by HWND, which owns Ibis's clipboard writes.
static PICKER: AtomicUsize = AtomicUsize::new(0);
/// The engine's paste choice for the latest capture, read again before the paste.
static CHOICE: Mutex<Result<Option<AppPaste>, CopyReason>> = Mutex::new(Err(CopyReason::PasteUnavailable));

fn write_token() -> Result<u32, String> {
    let exhausted = || "Clipboard write identifiers exhausted.".to_owned();
    let mut next = NEXT.lock().map_err(|_| exhausted())?;
    let token = *next;
    *next = token.checked_add(1).ok_or_else(exhausted)?;
    Ok(token)
}

fn choice() -> Result<Option<AppPaste>, CopyReason> {
    CHOICE
        .lock()
        .map_or(Err(CopyReason::PasteUnavailable), |choice| *choice)
}

struct Picker;

impl Host for Picker {
    fn picker_hwnd(&self) -> Option<usize> {
        Some(PICKER.load(Ordering::Acquire)).filter(|hwnd| *hwnd != 0)
    }

    fn last_target(&self) -> &LastTarget {
        &TARGET
    }

    fn app_choice(&self, _captured: &ibis_native::paste::Captured) -> Result<Option<AppPaste>, CopyReason> {
        choice()
    }

    fn generation(&self) -> u64 {
        GENERATION.load(Ordering::Acquire)
    }

    fn warn_key_release(&self) {}
}

#[repr(C)]
pub struct IbisUtf8 {
    data: *const u8,
    len: usize,
}

impl IbisUtf8 {
    /// The caller keeps the bytes readable for the call.
    unsafe fn borrow(&self) -> Result<Option<&str>, ()> {
        if self.data.is_null() {
            return if self.len == 0 { Ok(None) } else { Err(()) };
        }
        if self.len > 16 * 1024 * 1024 {
            return Err(());
        }
        // SAFETY: The caller supplies one live readable allocation of `len`
        // bytes and keeps it through the call.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::str::from_utf8(bytes).map(Some).map_err(|_| ())
    }
}

/// Copy `text` into the caller's buffer; its length, or 0 when it does not fit.
unsafe fn give(text: &str, out: *mut u8, capacity: usize) -> usize {
    if out.is_null() || text.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and writable for `capacity` bytes, checked
    // above to hold all of `text`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    text.len()
}

/// Before the picker shows: remember the app in front and its window. Writes
/// `{"app","identity","name"}` as JSON into `out` and returns its length, or 0
/// when nothing pasteable was in front. Ibis itself in front keeps the earlier
/// capture, as showing the picker again should.
///
/// # Safety
///
/// out is null or writable for capacity bytes for the call.
// SAFETY: This symbol is unique. The caller owns `out` for `capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ibis_native_capture(picker: usize, out: *mut u8, capacity: usize) -> usize {
    PICKER.store(picker, Ordering::Release);
    if let Ok(mut choice) = CHOICE.lock() {
        *choice = Err(CopyReason::PasteUnavailable);
    }
    let own = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    let (front, window) = windows::capture();
    TARGET.publish_capture(
        capture::captured(System::Windows, front, own),
        window,
        generation,
        || GENERATION.load(Ordering::Acquire),
    );
    let described = TARGET
        .with_captured(|captured| {
            let captured = captured?;
            let app = captured.target.app.as_ref()?;
            Some(serde_json::json!({
                "app": app.id,
                "identity": captured.app_identity,
                "name": captured.name,
            }))
        })
        .flatten();
    // SAFETY: The caller's buffer contract is passed on.
    described.map_or(0, |value| unsafe { give(&value.to_string(), out, capacity) })
}

/// The engine's answer to `picker/capture-policy` for the capture just taken:
/// 0 unknown, 1 paste off, 2 the usual choice, 3 copy only, 4 paste.
// SAFETY: This unique symbol only changes process-local state.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_capture_choice(choice: u32) {
    let value = match choice {
        1 => Err(CopyReason::PasteOff),
        2 => Ok(None),
        3 => Ok(Some(AppPaste::CopyOnly)),
        4 => Ok(Some(AppPaste::Paste)),
        _ => Err(CopyReason::PasteUnavailable),
    };
    if let Ok(mut current) = CHOICE.lock() {
        *current = value;
    }
}

/// Write a citation the engine granted. With `paste`, the write keeps a
/// ticket for `ibis_native_paste`; either way it retires any earlier ticket.
/// Returns the write's receipt, or 0 when the clipboard could not be written.
///
/// # Safety
///
/// Each non-null buffer is readable for its length for the call.
// SAFETY: This symbol is unique. The caller keeps each buffer readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ibis_native_write(text: IbisUtf8, html: IbisUtf8, rtf: IbisUtf8, paste: bool) -> u32 {
    let owner = PICKER.load(Ordering::Acquire);
    if owner == 0 {
        return 0;
    }
    // SAFETY: Each buffer outlives this call under the C ABI contract.
    let (Ok(Some(text)), Ok(html), Ok(rtf)) = (unsafe { text.borrow() }, unsafe { html.borrow() }, unsafe {
        rtf.borrow()
    }) else {
        return 0;
    };
    let content = ClipboardContent { text, html, rtf };
    let attempt = paste.then(|| TARGET.begin_copy(|| GENERATION.load(Ordering::Acquire), &[], |_| choice()));
    TARGET
        .write_copy(attempt, || Ok(windows::write(owner, content)?.map(i64::from)))
        .unwrap_or(0)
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
}

impl From<CopyReason> for IbisDelivery {
    fn from(reason: CopyReason) -> Self {
        match reason {
            CopyReason::PasteOff => Self::PasteOff,
            CopyReason::NoTarget => Self::NoTarget,
            CopyReason::UnknownApp
            | CopyReason::CopyOnly
            | CopyReason::Terminal
            | CopyReason::RemoteDesktop
            | CopyReason::VirtualMachine
            | CopyReason::NonstandardShortcut => Self::CopyOnly,
            CopyReason::TargetChanged => Self::TargetChanged,
            CopyReason::SecureField | CopyReason::SecureInput => Self::SecureField,
            CopyReason::ClipboardChanged => Self::ClipboardChanged,
            CopyReason::ElevatedApp => Self::ElevatedApp,
            CopyReason::NoPermission
            | CopyReason::AccessibilityRequired
            | CopyReason::SelectionNotShown
            | CopyReason::CitationNotSelected
            | CopyReason::UnsupportedSystem
            | CopyReason::PasteExpired
            | CopyReason::PasteUnavailable => Self::PasteUnavailable,
        }
    }
}

/// After `ibis_native_hidden`: give the captured window the keyboard back and
/// press Ctrl+V once, only if every proof still holds. Waits for the app, so
/// call it off the UI thread. A receipt of 0 only releases keys.
// SAFETY: This unique symbol takes a value token only.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_paste(receipt: u32) -> IbisDelivery {
    let ticket = (receipt != 0).then(|| TARGET.take_ticket(Some(receipt))).flatten();
    match windows::deliver_copy(&Picker, || Some(true), ticket) {
        Delivered::Pasted { .. } => IbisDelivery::Pasted,
        Delivered::Copied {
            reason: CopiedReason::Decided(reason),
        } => reason.into(),
        Delivered::Copied {
            reason: CopiedReason::Delivery(_),
        } => IbisDelivery::PasteUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_follow_the_engine_answer() {
        for (wire, expected) in [
            (0, Err(CopyReason::PasteUnavailable)),
            (1, Err(CopyReason::PasteOff)),
            (2, Ok(None)),
            (3, Ok(Some(AppPaste::CopyOnly))),
            (4, Ok(Some(AppPaste::Paste))),
            (9, Err(CopyReason::PasteUnavailable)),
        ] {
            ibis_native_capture_choice(wire);
            assert_eq!(choice(), expected, "choice {wire}");
        }
    }

    #[test]
    fn a_write_without_a_picker_window_is_refused() {
        PICKER.store(0, Ordering::Release);
        let text = "(Vale, 2024)";
        let none = IbisUtf8 {
            data: std::ptr::null(),
            len: 0,
        };
        let written = unsafe {
            ibis_native_write(
                IbisUtf8 {
                    data: text.as_ptr(),
                    len: text.len(),
                },
                IbisUtf8 { ..none },
                IbisUtf8 { ..none },
                true,
            )
        };
        assert_eq!(written, 0);
    }

    #[test]
    fn a_missing_receipt_only_copies() {
        assert_ne!(ibis_native_paste(0), IbisDelivery::Pasted);
    }
}

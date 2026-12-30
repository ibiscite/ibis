//! Delayed rendering lets the clipboard owner hear an actual request for
//! citation data. A responsive window or an elapsed timer proves no read.
use super::ClipboardMark;
use clipboard_win::{Clipboard, raw};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

static OWNER: AtomicUsize = AtomicUsize::new(0);
static OFFER: Mutex<Option<Offer>> = Mutex::new(None);

#[derive(Default)]
struct Offer {
    formats: Vec<(u32, Vec<u8>)>,
    reader: Option<i32>,
    proof: Proof,
}

/// The one request that took the citation's data. Windows then holds it, and
/// no later reader is heard: remote desktop or a clipboard manager can be first.
pub(crate) struct Taken {
    pub before: ClipboardMark,
    pub after: ClipboardMark,
    /// The app the citation was pasted into asked for it.
    pub by_destination: bool,
}

pub(crate) type Proof = Arc<OnceLock<Taken>>;

#[link(name = "user32")]
#[allow(unsafe_code)]
unsafe extern "system" {
    fn SetClipboardData(format: u32, memory: usize) -> usize;
}

pub(super) fn defer(owner: usize, formats: &[u32]) {
    if owner == 0 || owner != OWNER.load(Ordering::Acquire) {
        return;
    }
    // The clipboard is still open. Only retain bytes just written by Ibis,
    // including the exact HTML header and Unicode terminator.
    let mut offer = Offer::default();
    for &kind in formats {
        let mut bytes = Vec::new();
        if raw::get_vec(kind, &mut bytes).is_err() {
            return;
        }
        offer.formats.push((kind, bytes));
    }
    let Ok(mut slot) = OFFER.lock() else { return };
    *slot = Some(offer);
    for &kind in formats {
        // SAFETY: NULL announces delayed rendering by our own window. No
        // pointer is passed. On refusal the eager representation remains.
        #[allow(unsafe_code)]
        unsafe {
            SetClipboardData(kind, 0);
        }
    }
}

pub(crate) fn proof() -> Option<Proof> {
    OFFER.lock().ok()?.as_ref().map(|offer| offer.proof.clone())
}

pub(crate) fn expect(pid: i32) {
    if let Ok(mut slot) = OFFER.lock()
        && let Some(offer) = slot.as_mut()
    {
        offer.reader = Some(pid);
    }
}

impl Offer {
    /// Whether everything is handed over, and if so whether the destination asked for it.
    fn render(&mut self, requested: u32, reader: i32, mut set: impl FnMut(u32, &[u8]) -> bool) -> Option<bool> {
        if self.formats.is_empty() || requested != 0 && !self.formats.iter().any(|(kind, _)| *kind == requested) {
            return None;
        }
        // Finish every representation together so a later rollback never
        // depends on calling the window again under the restore lock.
        self.formats.retain(|(kind, data)| !set(*kind, data));
        self.formats
            .is_empty()
            .then_some(requested != 0 && reader > 0 && self.reader == Some(reader))
    }
}

/// The picker forwards the three clipboard owner messages. On shutdown,
/// materialize everything before the subclass goes away.
pub fn clipboard_message(owner: usize, message: u32, format: u32, reader: i32) {
    if message == 0 {
        OWNER.store(owner, Ordering::Release);
        return;
    }
    if OWNER.load(Ordering::Acquire) != owner {
        return;
    }
    if message == 0x307 {
        if let Ok(mut slot) = OFFER.lock() {
            *slot = None;
        }
        return;
    }
    let all = message == 0x306;
    let handle = owner as clipboard_win::types::HWND;
    let _open = if all {
        let Ok(open) = Clipboard::new_for(handle) else { return };
        Some(open)
    } else if message == 0x305 && format != 0 {
        None // WM_RENDERFORMAT arrives with the reader holding the clipboard.
    } else {
        return;
    };
    if !clipboard_win::get_owner().is_some_and(|window| window.as_ptr() == handle) {
        return;
    }
    if let Ok(mut slot) = OFFER.lock()
        && let Some(offer) = slot.as_mut()
        && let before = ClipboardMark::pressed()
        && let Some(by_destination) = offer.render(if all { 0 } else { format }, reader, |kind, bytes| {
            raw::set_without_clear(kind, bytes).is_ok()
        })
    {
        let after = ClipboardMark::pressed();
        let _ = offer.proof.set(Taken {
            before,
            after,
            by_destination,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_destination_request_proves_a_read_even_after_a_long_wait() {
        let offer = || Offer {
            formats: vec![(13, vec![1]), (42, vec![2])],
            reader: Some(7),
            ..Default::default()
        };
        let mut first = offer();
        assert_eq!(first.render(123, 7, |_, _| true), None);
        assert_eq!(offer().render(13, 8, |_, _| true), Some(false)); // clipboard manager
        assert_eq!(offer().render(0, 7, |_, _| true), Some(false)); // shutdown
        assert_eq!(offer().render(13, 7, |kind, _| kind == 13), None);
        assert_eq!(first.render(13, 7, |_, _| true), Some(true));
        assert_eq!(first.render(13, 7, |_, _| true), None);
    }
}

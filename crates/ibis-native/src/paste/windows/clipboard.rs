//! Windows clipboard writes and proof of the completed sequence.

#[cfg(target_os = "windows")]
#[path = "render.rs"]
pub(crate) mod render;

use ibis_core::contract::ClipboardContent;
use std::task::Poll;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
const FAILED: &str = "The clipboard could not be written.";

#[cfg(target_os = "windows")]
pub fn sequence() -> Option<u32> {
    clipboard_win::seq_num().map(std::num::NonZeroU32::get)
}

/// One eagerly published format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flavor<'a> {
    Bytes(&'static str, &'a [u8]),
    Html(&'a str),
    Text(&'a str),
}

/// Windows interprets these registered formats as history and sync opt-outs.
/// The monitor marker accepts any data; the other two require a DWORD zero.
/// https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats#cloud-clipboard-and-clipboard-history-formats
const TRANSIENT_FORMATS: [Flavor<'static>; 3] = [
    Flavor::Bytes("ExcludeClipboardContentFromMonitorProcessing", &[0]),
    Flavor::Bytes("CanIncludeInClipboardHistory", &0_u32.to_le_bytes()),
    Flavor::Bytes("CanUploadToCloudClipboard", &0_u32.to_le_bytes()),
];

/// Write the exclusions before the citation, then richer formats before
/// text because recipients can choose the first supported format.
fn flavors<'a>(content: ClipboardContent<'a>, transient: bool) -> Vec<Flavor<'a>> {
    let mut flavors = Vec::with_capacity(3 + if transient { TRANSIENT_FORMATS.len() } else { 0 });
    if transient {
        flavors.extend(TRANSIENT_FORMATS);
    }
    flavors.extend(content.html.map(Flavor::Html));
    flavors.extend(content.rtf.map(|rtf| Flavor::Bytes("Rich Text Format", rtf.as_bytes())));
    flavors.push(Flavor::Text(content.text));
    flavors
}

/// One budget per open, including when the picker yields to Windows between
/// attempts. Only an unopened clipboard can be retried.
#[derive(Default)]
pub struct ReaderWait(Option<Instant>);

impl ReaderWait {
    pub fn poll<T>(&mut self, open: impl FnOnce() -> Option<T>) -> Poll<Option<T>> {
        let deadline = *self.0.get_or_insert_with(|| Instant::now() + Duration::from_secs(1));
        if Instant::now() >= deadline {
            return Poll::Ready(None);
        }
        match open() {
            Some(opened) => Poll::Ready(Some(opened)),
            None => Poll::Pending,
        }
    }

    fn wait<T>(mut self, mut open: impl FnMut() -> Option<T>) -> Option<T> {
        loop {
            if let Poll::Ready(result) = self.poll(&mut open) {
                return result;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

pub(super) fn wait_for_reader<T>(open: impl FnMut() -> Option<T>) -> Option<T> {
    ReaderWait::default().wait(open)
}

/// History can open immediately after any close. Keep the shorter limit
/// for proving the write, which has already replaced the clipboard.
#[cfg(target_os = "windows")]
fn wait_for_proof<T>(open: impl FnMut() -> Option<T>) -> Option<T> {
    ReaderWait(Some(Instant::now() + Duration::from_millis(500))).wait(open)
}

/// The final mark of a write no other app changed, or `None`. The
/// caller holds the owner's lock, so no other Ibis copy can take the same
/// HWND's ownership between closing the write and proving its sequence.
/// Without a mark for a paste ticket, an unchanged transient write
/// is published again under the same lock, for the person to paste. `pressed` is the
/// mark at Return: a clipboard changed since is left alone. `replacing`
/// saves any previous copy and checks the press with the clipboard still open.
#[cfg(target_os = "windows")]
pub(super) fn write(
    owner: usize,
    open: clipboard_win::Clipboard,
    content: ClipboardContent<'_>,
    transient: bool,
    pressed: ClipboardMark,
    replacing: impl FnOnce() -> bool,
) -> Result<Option<ClipboardMark>, String> {
    let owner = owner as clipboard_win::types::HWND;
    // No other app can write while it is open.
    if !pressed.same(&ClipboardMark::capture()) || !replacing() {
        return Err(FAILED.to_string());
    }
    let formats = publish(content, transient)?;
    if transient {
        render::defer(owner as usize, &formats[TRANSIENT_FORMATS.len()..]);
    }
    // CloseClipboard can advance the sequence again when Windows adds
    // synthesized text formats.
    let written = ClipboardMark {
        count: formats.len(),
        formats,
        sequence: sequence(),
    };
    drop(open);
    let completed = windows_sequence(owner, &written);
    if transient && completed.is_none() {
        leave_to_person(owner, content, &written)?;
    }
    Ok(completed)
}

/// Ibis can't paste, but the person can. Nobody chose Copy, so the citation
/// stays out of clipboard history and the cloud, like the paste it stands for.
#[cfg(target_os = "windows")]
fn leave_to_person(
    owner: clipboard_win::types::HWND,
    content: ClipboardContent<'_>,
    written: &ClipboardMark,
) -> Result<(), String> {
    // Keep the clipboard open between the proof and the new publication.
    if let Some(_open) = wait_for_proof(|| clipboard_win::Clipboard::new_for(owner).ok())
        && written.sequence_while_open(owner).is_some()
    {
        publish(content, true)?;
    }
    Ok(())
}

/// Whether the open clipboard's app asked other programs to keep no copy, as
/// password managers and private browser windows do.
#[cfg(target_os = "windows")]
pub(super) fn private() -> bool {
    use clipboard_win::raw;
    let there = |name| raw::register_format(name).is_some_and(|format| raw::is_format_avail(format.get()));
    let refused = |name| {
        there(name)
            && raw::register_format(name).is_some_and(|format| {
                let mut value = Vec::new();
                raw::get_vec(format.get(), &mut value).is_err() || value.iter().take(4).all(|byte| *byte == 0)
            })
    };
    there("ExcludeClipboardContentFromMonitorProcessing")
        || there("Clipboard Viewer Ignore")
        || refused("CanIncludeInClipboardHistory")
        || refused("CanUploadToCloudClipboard")
}

/// Put what was copied before a citation back over it, while the clipboard
/// still holds the write counted `written`. Clipboard history has it already.
/// Returns the marks on either side of our own replacement, if they can be
/// proved. When it fails with the citation still there, the error has its
/// mark for another try; without one the clipboard is someone else's.
#[cfg(target_os = "windows")]
pub(super) fn put(
    owner: usize,
    open: clipboard_win::Clipboard,
    written: &ClipboardMark,
    saved: &[(u32, Vec<u8>)],
) -> Result<Option<(ClipboardMark, ClipboardMark)>, Option<ClipboardMark>> {
    use clipboard_win::raw;
    let owner = owner as clipboard_win::types::HWND;
    let before = ClipboardMark::capture();
    if !written.same(&before) {
        return Err(None);
    }
    let unchanged = || Err(Some(before.clone()));
    // Keep the eager citation (including the exclusions) for rollback.
    // Only read our verified formats, never a foreign delayed representation.
    let mut citation = Vec::new();
    for &kind in written.formats.iter().filter(|kind| !matches!(kind, 1 | 7 | 16)) {
        let mut data = Vec::new();
        if raw::get_vec(kind, &mut data).is_err() {
            return unchanged();
        }
        citation.push((kind, data));
    }
    let Some((whole, formats)) = restore(
        &citation,
        saved,
        || raw::empty().is_ok(),
        |kind, bytes| raw::set_without_clear(kind, bytes).is_ok(),
    ) else {
        return unchanged();
    };
    let put = ClipboardMark {
        count: formats.len(),
        formats,
        sequence: sequence(),
    };
    drop(open);
    let there = windows_sequence(owner, &put);
    if whole {
        Ok(there.map(|back| (before, back)))
    } else {
        Err(there)
    }
}

/// Keep the exclusions on both publications. If a format fails, discard the
/// partial publication and put the complete citation back before closing.
/// Retry a failed rollback from its original bytes, never from a partial copy.
#[cfg(any(target_os = "windows", test))]
fn restore(
    citation: &[(u32, Vec<u8>)],
    saved: &[(u32, Vec<u8>)],
    mut empty: impl FnMut() -> bool,
    mut set: impl FnMut(u32, &[u8]) -> bool,
) -> Option<(bool, Vec<u32>)> {
    let (marks, payload) = citation.split_at_checked(TRANSIENT_FORMATS.len())?;
    let mut formats = Vec::new();
    for attempt in 0..3 {
        if !empty() {
            if attempt == 0 {
                return None;
            }
            continue;
        }
        formats.clear();
        let restoring = attempt == 0;
        let wanted = if restoring { saved } else { payload };
        if marks.iter().chain(wanted).all(|(kind, bytes)| {
            if !set(*kind, bytes) {
                return false;
            }
            formats.push(*kind);
            true
        }) {
            return Some((restoring, formats));
        }
    }
    Some((false, formats))
}

#[test]
fn a_partial_restore_and_a_failed_rollback_never_become_the_saved_copy() {
    use std::cell::RefCell;
    let citation: Vec<_> = (1..=5).map(|kind| (kind, vec![1])).collect();
    let saved = [(4, vec![2]), (5, vec![3])];
    for fail in 1..=5 {
        let board = RefCell::new(Vec::new());
        let mut writes = 0;
        let result = restore(
            &citation,
            &saved,
            || {
                board.borrow_mut().clear();
                true
            },
            |kind, bytes| {
                writes += 1;
                if writes == fail || writes == fail + 4 {
                    return false;
                }
                board.borrow_mut().push((kind, bytes.to_vec()));
                true
            },
        );
        assert_eq!(result, Some((false, vec![1, 2, 3, 4, 5])));
        assert_eq!(*board.borrow(), citation);
    }
}

/// Publish while the clipboard is open for the owner.
#[cfg(target_os = "windows")]
fn publish(content: ClipboardContent<'_>, transient: bool) -> Result<Vec<u32>, String> {
    use clipboard_win::{
        formats::{CF_UNICODETEXT, Html},
        options::NoClear,
        raw,
    };
    raw::empty().map_err(|_| FAILED.to_string())?;
    let flavors = flavors(content, transient);
    let mut formats = Vec::with_capacity(flavors.len());
    for flavor in flavors {
        let (format, written) = match flavor {
            Flavor::Text(text) => (CF_UNICODETEXT, raw::set_string_with(text, NoClear)),
            Flavor::Html(value) => {
                let html = Html::new().ok_or_else(|| FAILED.to_string())?;
                (html.code(), raw::set_html(html.code(), value))
            }
            Flavor::Bytes(name, data) => {
                let format = raw::register_format(name).ok_or_else(|| FAILED.to_string())?.get();
                (format, raw::set_without_clear(format, data))
            }
        };
        written.map_err(|_| FAILED.to_string())?;
        formats.push(format);
    }
    Ok(formats)
}

#[cfg(target_os = "windows")]
fn windows_sequence(owner: clipboard_win::types::HWND, written: &ClipboardMark) -> Option<ClipboardMark> {
    // Reopening without emptying leaves ownership intact and prevents a
    // foreign write during this proof. If another app wins the close/reopen
    // race, the write has no receipt. Never read data
    // (including a potentially blocked foreign delayed-rendering format).
    let _open = wait_for_proof(|| clipboard_win::Clipboard::new_for(owner).ok())?;
    written.sequence_while_open(owner)
}

#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardMark {
    count: usize,
    sequence: Option<u32>,
    formats: Vec<u32>,
}

#[cfg(any(target_os = "windows", test))]
impl ClipboardMark {
    /// At Return the clipboard may be busy. Remember the length of the
    /// publication-order prefix without opening it. Never retry a torn read
    /// against a newer copy, or treat it as an absent Return.
    #[cfg(target_os = "windows")]
    pub fn pressed() -> Self {
        let before = sequence();
        // An empty clipboard counts zero, which the crate judges by the last error, whoever left it.
        winsafe::SetLastError(winsafe::co::ERROR::SUCCESS);
        let count = clipboard_win::count_formats();
        Self::sample(before, count, sequence())
    }

    fn sample(before: Option<u32>, count: Option<usize>, after: Option<u32>) -> Self {
        // Windows counts from zero until the first copy after a start. The crate reports that zero as nothing.
        let unused = count == Some(0) && before.is_none() && after.is_none();
        Self {
            sequence: if unused {
                Some(0)
            } else {
                before.filter(|_| before == after && count.is_some())
            },
            count: count.unwrap_or_default(),
            formats: Vec::new(),
        }
    }

    #[cfg(target_os = "windows")]
    fn sequence_while_open(&self, owner: clipboard_win::types::HWND) -> Option<Self> {
        let owns = clipboard_win::get_owner().is_some_and(|current| current.as_ptr() == owner);
        let current = Self::capture();
        self.owned_sequence(owns, &current)?;
        Some(current)
    }

    #[cfg(target_os = "windows")]
    pub(super) fn rendered(&self, taken: &render::Taken) -> Option<Self> {
        let render::Taken { before, after, .. } = taken;
        // WM_RENDERFORMAT runs on the owner thread. The reader, not the
        // owner, has OpenClipboard, so only count and sequence are available.
        let same = self.sequence.is_some() && self.sequence == before.sequence && self.count == before.count;
        (same && after.sequence.is_some()).then(|| Self {
            sequence: after.sequence,
            count: after.count,
            ..self.clone()
        })
    }

    #[cfg(target_os = "windows")]
    pub(super) fn capture() -> Self {
        let mut mark = Self::pressed();
        mark.formats = clipboard_win::EnumFormats::new().collect();
        if mark.formats.len() != mark.count {
            mark.sequence = None;
        }
        mark.sequence = mark.sequence.filter(|&before| before == sequence().unwrap_or_default());
        mark
    }

    /// The shared delivery ticket has one i64 for native evidence. Both
    /// Win32 values fit (CountClipboardFormats returns a signed int).
    #[cfg(target_os = "windows")]
    pub fn ticket(&self) -> Option<i64> {
        Some((i64::try_from(self.count).ok()? << 32) | i64::from(self.sequence?))
    }

    #[cfg(target_os = "windows")]
    pub(super) fn from_ticket(ticket: i64) -> Self {
        Self {
            sequence: Some(ticket as u32),
            count: (ticket >> 32) as usize,
            formats: Vec::new(),
        }
    }

    /// Never wait under the injection lock. The usual case needs no open.
    #[cfg(target_os = "windows")]
    pub(super) fn current(&self) -> Option<bool> {
        let now = Self::pressed();
        now.sequence?;
        if self.same(&now) {
            return Some(true);
        }
        let window = winsafe::HWND::GetForegroundWindow()?;
        let _open = clipboard_win::Clipboard::new_for(window.ptr()).ok()?;
        Some(self.same(&Self::capture()))
    }

    fn owned_sequence(&self, owns: bool, current: &Self) -> Option<u32> {
        if owns && self.same(current) {
            current.sequence
        } else {
            None
        }
    }

    pub(super) fn same(&self, current: &Self) -> bool {
        // A closed clipboard proves only an exact match. Any advance
        // requires enumeration under an open clipboard.
        if current.formats.is_empty() {
            return self.sequence.is_some() && current.sequence == self.sequence && current.count == self.count;
        }
        self.completed_sequence(current.sequence, &current.formats).is_some()
    }

    fn completed_sequence(&self, sequence: Option<u32>, formats: &[u32]) -> Option<u32> {
        let (original, added) = formats.split_at_checked(self.count)?;
        // EmptyClipboard and replacing a format each advance the sequence
        // without extending the prefix. Neither can pay for a new format.
        let now = sequence?;
        if (now == 0 && !(self.sequence == Some(0) && formats.is_empty()))
            || now.wrapping_sub(self.sequence?) as usize != added.len()
            || (!self.formats.is_empty() && original != self.formats)
        {
            return None;
        }
        let text = original.iter().any(|f| matches!(f, 1 | 7 | 13));
        let picture = original.iter().any(|f| matches!(f, 2 | 8 | 17));
        added
            .iter()
            .all(|f| match f {
                1 | 7 | 13 | 16 => text,
                2 | 8 | 17 => picture,
                _ => false,
            })
            .then_some(now)
    }
}

/// Held by each test that writes to the clipboard, as there is only one.
#[cfg(all(test, target_os = "windows"))]
pub static ONE_CLIPBOARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_accepts_only_late_forms_of_the_original_copy() {
        let pressed = ClipboardMark::sample(Some(40), Some(1), Some(40));
        let same = |sequence, formats: &[u32]| {
            pressed.same(&ClipboardMark {
                sequence: Some(sequence),
                count: formats.len(),
                formats: formats.to_vec(),
            })
        };
        assert!(same(43, &[13, 16, 1, 7]));
        assert!(same(42, &[8, 2, 17]));
        assert!(!same(42, &[13])); // Empty and copy the same text.
        assert!(!same(43, &[13, 1])); // Empty and copy one more format.
        assert!(!same(41, &[13, 49_152])); // Append without emptying.
        assert!(!same(41, &[13, 2]));
        assert!(!same(41, &[8, 7]));
        assert!(!same(41, &[13])); // Overwrite without emptying.
        let wrapped = ClipboardMark::sample(Some(u32::MAX), Some(1), Some(u32::MAX));
        assert_eq!(wrapped.completed_sequence(Some(1), &[8, 2, 17]), Some(1));
        assert_eq!(wrapped.completed_sequence(Some(1), &[13]), None);
    }

    #[test]
    fn a_torn_or_unavailable_return_mark_never_authorizes_a_write() {
        let now = ClipboardMark::sample(Some(41), Some(1), Some(41));
        assert!(now.same(&now));
        assert!(!ClipboardMark::sample(Some(40), Some(1), Some(41)).same(&now));
        assert!(!ClipboardMark::sample(Some(41), None, Some(41)).same(&now));
        assert!(!ClipboardMark::sample(None, Some(1), None).same(&now));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn an_empty_clipboard_nothing_was_copied_to_keeps_its_mark() {
        // clipboard-win reports a zero sequence as None.
        let empty = ClipboardMark::sample(None, Some(0), None);
        assert_eq!(empty.ticket(), Some(0));
        let ticket = ClipboardMark::from_ticket(empty.ticket().unwrap());
        assert!(ticket.same(&empty));
        assert_eq!(ticket.completed_sequence(Some(0), &[]), Some(0));
        assert!(!ticket.same(&ClipboardMark::sample(Some(1), Some(0), Some(1))));
        assert!(!ticket.same(&ClipboardMark {
            count: 1,
            sequence: Some(1),
            formats: vec![13],
        }));
        assert!(!ticket.same(&ClipboardMark::sample(None, None, None)));
        assert!(!ticket.same(&ClipboardMark::sample(None, Some(0), Some(1))));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn delivery_ticket_keeps_the_sequence_and_format_count() {
        let mark = ClipboardMark::sample(Some(u32::MAX), Some(6), Some(u32::MAX));
        let ticket = ClipboardMark::from_ticket(mark.ticket().unwrap());
        assert!(ticket.same(&mark));
        assert_eq!(
            ticket.completed_sequence(Some(1), &[50, 51, 52, 53, 54, 13, 1, 7]),
            Some(1)
        );
        assert_eq!(
            ticket.completed_sequence(Some(1), &[50, 51, 52, 53, 54, 13, 1, 55]),
            None
        );
    }

    #[test]
    fn a_reader_can_hold_the_clipboard_past_half_a_second_but_not_indefinitely() {
        let start = std::time::Instant::now();
        let open = || (start.elapsed().as_millis() >= 650).then_some(());
        assert_eq!(wait_for_reader(open), Some(()));
        assert_eq!(wait_for_reader(|| None::<()>), None);
    }

    #[test]
    fn windows_clipboard_republish_requires_ownership_and_an_unchanged_write() {
        let written = ClipboardMark {
            count: 4,
            sequence: Some(24),
            formats: vec![49_152, 49_153, 49_154, 13],
        };
        let mut current = ClipboardMark {
            count: 5,
            sequence: Some(25),
            formats: vec![49_152, 49_153, 49_154, 13, 1],
        };
        assert_eq!(written.owned_sequence(true, &current), Some(25));
        assert_eq!(written.owned_sequence(false, &current), None);
        current.sequence = Some(26);
        assert_eq!(written.owned_sequence(true, &current), None);
        current.sequence = None;
        assert_eq!(written.owned_sequence(true, &current), None);
    }

    #[test]
    fn paste_writes_three_exclusions_before_the_same_formats_as_copy() {
        let rich = ClipboardContent {
            text: "Ŝynthetic 山田",
            html: Some("<i>Ŝynthetic 山田</i>"),
            rtf: Some("{\\rtf1 {\\i Synthetic}}"),
        };
        let html = Flavor::Html("<i>Ŝynthetic 山田</i>");
        let rtf = Flavor::Bytes("Rich Text Format", b"{\\rtf1 {\\i Synthetic}}");
        let text = Flavor::Text("Ŝynthetic 山田");
        let copy = flavors(rich, false);
        assert_eq!(copy, [html, rtf, text]);
        let paste = flavors(rich, true);
        assert_eq!(
            paste,
            [
                Flavor::Bytes("ExcludeClipboardContentFromMonitorProcessing", &[0]),
                Flavor::Bytes("CanIncludeInClipboardHistory", &[0, 0, 0, 0]),
                Flavor::Bytes("CanUploadToCloudClipboard", &[0, 0, 0, 0]),
                html,
                rtf,
                text,
            ]
        );
        let plain = ClipboardContent {
            text: rich.text,
            html: None,
            rtf: None,
        };
        assert_eq!(flavors(plain, false), [text]);
        let plain_paste = flavors(plain, true);
        assert_eq!(plain_paste.len(), 4);
        assert_eq!(&plain_paste[..3], &paste[..3]);
        assert_eq!(plain_paste[3], text);

        // Windows enumerates formats in publication order. Rich Edit pastes
        // the first one it supports, even if richer formats follow it.
        for (supported, expected) in [
            (vec![html, rtf, text], html),
            (vec![rtf, text], rtf),
            (vec![html, text], html),
            (vec![text], text),
        ] {
            assert_eq!(paste.iter().find(|flavor| supported.contains(flavor)), Some(&expected));
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_citation_left_after_a_failed_paste_stays_out_of_history_and_the_cloud() -> Result<(), String> {
        use clipboard_win::{Clipboard, formats::CF_UNICODETEXT, raw};
        if std::env::var_os("CI").is_none() && std::env::var_os("IBIS_TEST_CLIPBOARD").is_none() {
            return Ok(());
        }
        let _alone = ONE_CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let owner = winsafe::HWND::GetDesktopWindow();
        let content = ClipboardContent {
            text: "(Invented, 2031)",
            html: None,
            rtf: None,
        };
        let open = wait_for_reader(|| Clipboard::new_for(owner.ptr()).ok()).ok_or(FAILED)?;
        let formats = publish(content, true)?;
        let written = ClipboardMark {
            count: formats.len(),
            formats,
            sequence: sequence(),
        };
        drop(open);
        let before = sequence();
        leave_to_person(owner.ptr(), content, &written)?;
        assert_ne!(sequence(), before, "it was published again");
        let _open = Clipboard::new_attempts(20).map_err(|_| "open clipboard")?;
        assert!(private());
        assert!(raw::is_format_avail(CF_UNICODETEXT));
        Ok(())
    }

    // Exercises the native Windows clipboard with invented data in CI.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_clipboard_preserves_format_selection_and_unicode_payloads() -> Result<(), String> {
        use clipboard_win::{
            Clipboard,
            formats::{CF_TEXT, CF_UNICODETEXT},
            raw,
        };
        if std::env::var_os("CI").is_none() && std::env::var_os("IBIS_TEST_CLIPBOARD").is_none() {
            return Ok(());
        }
        let _alone = ONE_CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // A stable native HWND for this clipboard-only test; no UI is shown.
        let owner = winsafe::HWND::GetDesktopWindow();
        let text = "Ŝynthetic 山田";
        let html = "<i>Ŝynthetic 山田</i>";
        let rtf = "{\\rtf1\\ansi\\uc1 {\\i \\u348?ynthetic \\u23665?\\u30000?}}";
        let pressed = ClipboardMark::pressed();
        let sequence = write(
            owner.ptr() as usize,
            wait_for_reader(|| Clipboard::new_for(owner.ptr()).ok()).ok_or(FAILED)?,
            ClipboardContent {
                text,
                html: Some(html),
                rtf: Some(rtf),
            },
            true,
            pressed,
            || true,
        )?;
        let sequence = sequence.ok_or("clipboard sequence")?;
        // The receipt must match the completed write, including any sequence
        // increments from synthesized formats on close. Do not assume a fixed
        // increment per copy or a fixed count of synthesized formats.
        assert!(sequence.current().unwrap());
        let html_format = raw::register_format("HTML Format").ok_or("HTML format")?.get();
        let rtf_format = raw::register_format("Rich Text Format").ok_or("RTF format")?.get();
        let exclude = raw::register_format("ExcludeClipboardContentFromMonitorProcessing")
            .ok_or("monitor exclusion format")?
            .get();
        let history = raw::register_format("CanIncludeInClipboardHistory")
            .ok_or("history format")?
            .get();
        let cloud = raw::register_format("CanUploadToCloudClipboard")
            .ok_or("cloud format")?
            .get();
        {
            let _open = Clipboard::new_attempts(20).map_err(|_| "open clipboard")?;
            let published: Vec<_> = raw::EnumFormats::new().collect();
            assert!(published.starts_with(&[exclude, history, cloud, html_format, rtf_format, CF_UNICODETEXT]));
            for (format, expected) in [(exclude, &[0][..]), (history, &[0; 4]), (cloud, &[0; 4])] {
                let mut bytes = [0xff; 4];
                let len = raw::get(format, &mut bytes[..expected.len()]).map_err(|_| "clipboard exclusion bytes")?;
                assert_eq!(len, expected.len());
                assert_eq!(&bytes[..len], expected);
            }
            // Check the real publication order, including synthesized formats.
            for (supported, expected) in [
                (vec![html_format, rtf_format, CF_UNICODETEXT], html_format),
                (vec![rtf_format, CF_UNICODETEXT], rtf_format),
                (vec![CF_UNICODETEXT], CF_UNICODETEXT),
            ] {
                assert_eq!(
                    published.iter().find(|format| supported.contains(format)),
                    Some(&expected)
                );
            }
            let mut bytes = vec![];
            raw::get_vec(html_format, &mut bytes).map_err(|_| "HTML bytes")?;
            let header = std::str::from_utf8(&bytes).map_err(|_| "HTML UTF-8")?;
            let offset = |name: &str| -> Result<usize, String> {
                header
                    .lines()
                    .find_map(|line| line.strip_prefix(name))
                    .ok_or_else(|| format!("missing {name}"))?
                    .parse()
                    .map_err(|_| format!("invalid {name}"))
            };
            let (start, end) = (offset("StartFragment:")?, offset("EndFragment:")?);
            assert_eq!(bytes.get(start..end), Some(html.as_bytes()));
            assert!(offset("StartHTML:")? <= start && end <= offset("EndHTML:")?);
            assert!(offset("EndHTML:")? <= bytes.len());
            bytes.clear();
            raw::get_vec(rtf_format, &mut bytes).map_err(|_| "RTF bytes")?;
            assert!(bytes.starts_with(rtf.as_bytes()));
            bytes.clear();
            raw::get_string(&mut bytes).map_err(|_| "Unicode text")?;
            assert_eq!(bytes, text.as_bytes());
        }
        assert!(sequence.current().unwrap());
        // Other apps may overwrite data without EmptyClipboard, keeping our
        // owner HWND. Neither Unicode nor synthesized ANSI replacements may
        // become an automatic-paste baseline.
        let foreign_unicode: Vec<_> = "Foreign citation"
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        for (format, bytes) in [
            (CF_UNICODETEXT, foreign_unicode.as_slice()),
            (CF_TEXT, b"Foreign citation\0".as_slice()),
        ] {
            let written = {
                let _open = Clipboard::new_attempts(20).map_err(|_| "snapshot clipboard")?;
                ClipboardMark::capture()
            };
            {
                let _open = Clipboard::new_attempts(20).map_err(|_| "overwrite clipboard")?;
                raw::set_without_clear(format, bytes).map_err(|_| "foreign overwrite")?;
            }
            assert_eq!(
                clipboard_win::get_owner().map(std::ptr::NonNull::as_ptr),
                Some(owner.ptr())
            );
            assert_eq!(windows_sequence(owner.ptr(), &written), None);
        }
        // A later key-only copy must remove stale rich formats and exclusions.
        let pressed = ClipboardMark::pressed();
        let next_sequence = write(
            owner.ptr() as usize,
            wait_for_reader(|| Clipboard::new_for(owner.ptr()).ok()).ok_or(FAILED)?,
            ClipboardContent {
                text: "[@Synthetic2026]",
                html: None,
                rtf: None,
            },
            false,
            pressed,
            || true,
        )?;
        let next_sequence = next_sequence.ok_or("next clipboard sequence")?;
        assert_ne!(next_sequence, sequence);
        assert!(next_sequence.current().unwrap());
        let open = Clipboard::new_attempts(20).map_err(|_| "reopen clipboard")?;
        for format in [exclude, history, cloud, html_format, rtf_format] {
            assert!(!raw::is_format_avail(format));
        }
        let mut bytes = vec![];
        raw::get_string(&mut bytes).map_err(|_| "plain text")?;
        assert_eq!(bytes, b"[@Synthetic2026]");
        let written = ClipboardMark::capture();
        // Simulate another app winning the close/reopen race. Its sequence
        // must never become this copy's delivery baseline, even if its text
        // happens to match; an unavailable/NULL owner is not proof either.
        raw::empty().map_err(|_| "replace clipboard")?;
        raw::set_string("[@Synthetic2026]").map_err(|_| "foreign text")?;
        drop(open);
        assert_eq!(windows_sequence(owner.ptr(), &written), None);
        assert_eq!(windows_sequence(std::ptr::null_mut(), &written), None);
        Ok(())
    }
}

//! What the person had copied comes back after a paste, as on the Mac.
//!
//! It is read in the moment the citation replaces it, with the clipboard held
//! open, so nothing can change in between. Only content that stands on its own
//! is kept: text with its formatting, a picture, files. An app's private
//! formats belong to its own copy, which ends when Ibis writes.

use super::super::windows_clipboard::{ClipboardMark, private, put, render, wait_for_reader, write};
use clipboard_win::{Clipboard, EnumFormats, formats, raw};
use ibis_core::contract::ClipboardContent;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use winsafe::{self as w, co};

/// Registered formats that hold everything in themselves.
const NAMED: [&str; 4] = [
    "HTML Format",
    "Rich Text Format",
    "PNG",
    // What Chrome, Edge and Electron apps copy beside the HTML.
    "Chromium Web Custom MIME Data Format",
];
/// Whether copied files were cut.
const DROP_EFFECT: &str = "Preferred DropEffect";

/// Longer text, as of a whole spreadsheet, can take its app seconds to hand
/// over, and the paste would wait. The citation then stays on the clipboard.
const TEXT_LIMIT: usize = 1024 * 1024;
/// Nothing larger is held in memory.
const LIMIT: usize = 64 * 1024 * 1024;
/// An app that takes longer than this to answer, or to hand its copy over, is
/// not waited for.
const PATIENCE: Duration = Duration::from_millis(50);
/// Check for the destination's request without holding either clipboard lock.
const AFTER: Duration = Duration::from_millis(20);
/// Windows can refuse one format of a large copy for lack of memory. After this
/// many tries it stays with Ibis, for a later paste over the same citation.
const PUT_TRIES: usize = 3;
/// A destination this many waits behind keeps the citation.
const WAITS: usize = 500;
/// The waits a destination has when another program read the citation first.
const UNSEEN: usize = 50;

/// One copy, by format. It lives only in memory, and is never logged.
pub struct Saved(Vec<(u32, Vec<u8>)>);

struct Pasted {
    receipt: u32,
    /// The clipboard mark with the citation.
    written: ClipboardMark,
    saved: Option<Saved>,
    /// Set until some reader took the data.
    proof: Option<render::Proof>,
    /// The app was sent its paste and may still have to read it.
    owed: bool,
    before_read: Option<ClipboardMark>,
}

impl Pasted {
    fn ready(&mut self) -> bool {
        self.follow();
        !self.owed
    }

    /// Reading the data changes the clipboard's number. It stays the same citation.
    fn follow(&mut self) {
        if let Some(rendered) = (self.proof.as_ref())
            .and_then(|proof| proof.get())
            .and_then(|taken| self.written.rendered(taken))
        {
            self.before_read = Some(std::mem::replace(&mut self.written, rendered));
            self.proof = None;
        }
    }
}

struct State {
    pasted: Option<Pasted>,
    /// The marks just before and after Ibis put the person's
    /// copy back over it: that is theirs again, though Ibis wrote it.
    restored: Option<(ClipboardMark, ClipboardMark)>,
    /// Return can arrive before the first app reads, between its read and
    /// restore, or after both. Only our proven transitions count.
    before_read: Option<ClipboardMark>,
}

impl State {
    // The shell has only a sequence at Return. By the time the engine
    // answers, an earlier paste may have rendered or restored our copy.
    fn matches_press(&self, sequence: u32, sampled: &ClipboardMark) -> bool {
        let has_sequence = |mark: &ClipboardMark| mark.ticket().is_some_and(|ticket| ticket as u32 == sequence);
        if has_sequence(sampled) {
            return true;
        }
        let Some(before) = [
            self.pasted.as_ref().and_then(|copy| copy.before_read.as_ref()),
            self.before_read.as_ref(),
            self.restored.as_ref().map(|(before, _)| before),
        ]
        .into_iter()
        .flatten()
        .find(|mark| has_sequence(mark)) else {
            return false;
        };
        self.at_return(before.clone()).same(&self.at_return(sampled.clone()))
    }

    fn at_return(&self, pressed: ClipboardMark) -> ClipboardMark {
        let pressed = match &self.pasted {
            Some(copy) if copy.before_read.as_ref().is_some_and(|before| pressed.same(before)) => copy.written.clone(),
            _ => pressed,
        };
        match &self.restored {
            Some((before, back))
                if pressed.same(before) || self.before_read.as_ref().is_some_and(|prior| pressed.same(prior)) =>
            {
                back.clone()
            }
            _ => pressed,
        }
    }
}

pub struct GiveBack(Mutex<State>);

pub struct Writing<'a> {
    owner: usize,
    open: Clipboard,
    state: MutexGuard<'a, State>,
}

impl Writing<'_> {
    pub fn matches_press(&self, sequence: u32, sampled: &ClipboardMark) -> bool {
        self.state.matches_press(sequence, sampled)
    }

    pub fn write(
        self,
        content: ClipboardContent<'_>,
        transient: bool,
        pressed: ClipboardMark,
        give_back: bool,
        current: impl FnOnce() -> bool,
    ) -> Result<(Option<ClipboardMark>, Option<Saved>), String> {
        let Self { owner, open, mut state } = self;
        let pressed = state.at_return(pressed);
        let mut saved = None;
        let written = write(owner, open, content, transient, pressed, || {
            if transient && give_back {
                let now = ClipboardMark::capture();
                if let Some(pasted) = state.pasted.as_mut().filter(|pasted| pasted.written.same(&now)) {
                    // A cancelled replacement must leave the earlier paste free to restore its copy.
                    if !current() {
                        return false;
                    }
                    saved = pasted.saved.take();
                    return true;
                }
                saved = read(state.restored.as_ref().is_some_and(|(_, back)| back.same(&now)));
            }
            // The previous owner can take time to answer. A summon may have arrived meanwhile.
            current()
        })?;
        Ok((written, saved))
    }
}

impl GiveBack {
    #[expect(clippy::new_without_default, reason = "it lives in one static")]
    pub const fn new() -> Self {
        Self(Mutex::new(State {
            pasted: None,
            restored: None,
            before_read: None,
        }))
    }

    /// Take the locks in the same order as settle. Never block the picker
    /// window here: EmptyClipboard can send it WM_DESTROYCLIPBOARD.
    pub fn try_open(&self, owner: usize) -> Option<Writing<'_>> {
        let mut state = self.0.try_lock().ok()?;
        let open = Clipboard::new_for(owner as clipboard_win::types::HWND).ok()?;
        // A second paste must not replace data still owed to the first app.
        // Release the clipboard before waiting, so that app can open it.
        if let Some(previous) = state.pasted.as_mut()
            && !previous.ready()
            && previous.written.same(&ClipboardMark::capture())
        {
            return None;
        }
        Some(Writing { owner, open, state })
    }

    /// The citation of `receipt` is on the clipboard, over `saved`.
    pub fn wrote(&self, receipt: u32, written: ClipboardMark, saved: Option<Saved>) {
        if let Ok(mut state) = self.0.lock() {
            state.pasted = Some(Pasted {
                receipt,
                written,
                saved,
                proof: render::proof(),
                owed: false,
                before_read: None,
            });
        }
    }

    pub fn current(&self, receipt: u32) -> bool {
        self.0.lock().is_ok_and(|mut state| {
            state.pasted.as_mut().is_some_and(|copy| {
                copy.follow();
                copy.receipt == receipt && copy.written.current() == Some(true)
            })
        })
    }

    /// A responsive destination can still have Ctrl+V queued. Restore at once
    /// after its process requested citation data from the owner. When another
    /// reader was first, the destination's own read cannot be seen: give it
    /// time, and ask whether it still takes messages.
    pub fn landed(&'static self, receipt: u32, owner: usize) {
        let Some(proof) = render::proof() else { return };
        {
            let Ok(mut state) = self.0.lock() else { return };
            let Some(copy) = state.pasted.as_mut().filter(|p| p.receipt == receipt) else {
                return;
            };
            copy.owed = true;
        }
        let front = w::HWND::GetForegroundWindow().map(|window| window.ptr() as usize);
        let wait = move || {
            let read = (1..=WAITS).any(|waited| {
                std::thread::sleep(AFTER);
                proof
                    .get()
                    .is_some_and(|taken| taken.by_destination || waited % UNSEEN == 0 && front.is_none_or(answers))
            });
            self.settle(receipt, owner, read);
        };
        // Without a thread the citation stays, which is never wrong.
        drop(
            std::thread::Builder::new()
                .name("ibis-give-back".to_owned())
                .spawn(wait),
        );
    }

    fn settle(&self, receipt: u32, owner: usize, read: bool) {
        let Ok(mut state) = self.0.lock() else { return };
        let State {
            pasted,
            restored,
            before_read,
        } = &mut *state;
        let Some(copy) = pasted.as_mut().filter(|pasted| pasted.receipt == receipt) else {
            return;
        };
        copy.follow();
        // Read, or given up on: the next paste need not wait for it.
        copy.owed = false;
        let mut tries = 0;
        while read && let Some(Saved(formats)) = &copy.saved {
            // If a reader outlasts the restore, a later paste over this same
            // citation still owes the original copy. Keep it until then.
            let Some(open) = wait_for_reader(|| Clipboard::new_for(owner as clipboard_win::types::HWND).ok()) else {
                return;
            };
            match put(owner, open, &copy.written, formats) {
                Ok(marks) => {
                    *before_read = copy.before_read.take();
                    *restored = marks;
                    break;
                }
                Err(None) => break,
                Err(Some(citation)) => copy.written = citation,
            }
            tries += 1;
            if tries == PUT_TRIES {
                return;
            }
            std::thread::sleep(PATIENCE);
        }
        if read {
            *pasted = None;
        }
    }
}

/// What the open clipboard holds, unless its app asked for no copy, Ibis itself
/// wrote it, or it cannot be had in time.
fn read(ours: bool) -> Option<Saved> {
    let started = Instant::now();
    if !ours {
        if let Some(owner) = clipboard_win::get_owner() {
            let owner = owner.as_ptr() as usize;
            if window(owner).GetWindowThreadProcessId().1 == std::process::id() || !answers(owner) {
                return None;
            }
        }
        if private() {
            return None;
        }
    }
    let there: Vec<u32> = EnumFormats::new().collect();
    let format = |name| raw::register_format(name).map(std::num::NonZeroU32::get);
    let mut wanted: Vec<u32> = NAMED.into_iter().filter_map(format).collect();
    wanted.push(formats::CF_UNICODETEXT);
    // Windows draws each kind of picture from the first one, which is enough.
    wanted.extend((there.iter()).find(|kind| matches!(**kind, formats::CF_DIB | formats::CF_DIBV5)));
    if there.contains(&formats::CF_HDROP) {
        wanted.push(formats::CF_HDROP);
        wanted.extend(format(DROP_EFFECT));
    }
    if there.contains(&formats::CF_UNICODETEXT) && raw::size(formats::CF_UNICODETEXT)?.get() > TEXT_LIMIT {
        return None;
    }
    let mut left = LIMIT;
    let mut saved = Vec::new();
    for kind in there.into_iter().filter(|kind| wanted.contains(kind)) {
        if started.elapsed() > PATIENCE {
            return None;
        }
        left = left.checked_sub(raw::size(kind)?.get())?;
        let mut data = Vec::new();
        raw::get_vec(kind, &mut data).ok()?;
        saved.push((kind, data));
    }
    (!saved.is_empty()).then_some(Saved(saved))
}

/// Whether the app behind a window takes messages now.
fn answers(raw: usize) -> bool {
    // SAFETY: WM_NULL carries no data and does nothing. The call tells the app is there, or gives up.
    #[allow(unsafe_code)]
    let answer = unsafe {
        window(raw).SendMessageTimeout(
            w::msg::WmNull {},
            co::SMTO::ABORTIFHUNG,
            PATIENCE.as_millis().try_into().unwrap_or(50),
        )
    };
    answer.is_ok()
}

fn window(raw: usize) -> w::HWND {
    // SAFETY: Only a name for a window; every call on it checks that the window still exists.
    #[allow(unsafe_code)]
    unsafe {
        w::HWND::from_ptr(raw as *mut _)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::windows_clipboard::ONE_CLIPBOARD;
    use super::*;

    static BACK: GiveBack = GiveBack::new();

    fn copy(formats: &[(u32, &[u8])]) {
        // Without an owner, as after an app that copied and quit.
        let _open = Clipboard::new_attempts(100).unwrap();
        raw::empty().unwrap();
        for (kind, data) in formats {
            raw::set_without_clear(*kind, data).unwrap();
        }
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    /// Cite as the picker does, then settle as if the app read it.
    fn cite(receipt: u32) {
        cite_since(receipt, ClipboardMark::pressed());
    }

    fn cite_since(receipt: u32, pressed: ClipboardMark) {
        let content = ClipboardContent {
            text: "(Vale, 2024)",
            html: None,
            rtf: None,
        };
        let owner = w::HWND::GetDesktopWindow().ptr() as usize;
        let writing = wait_for_reader(|| BACK.try_open(owner)).unwrap();
        let (written, saved) = writing.write(content, true, pressed, true, || true).unwrap();
        BACK.wrote(receipt, written.unwrap(), saved);
        assert_eq!(text_there(), "(Vale, 2024)");
    }

    fn settle(receipt: u32, read: bool) {
        BACK.settle(receipt, w::HWND::GetDesktopWindow().ptr() as usize, read);
    }

    fn text_there() -> String {
        let mut text = Vec::new();
        let _open = Clipboard::new_attempts(100).unwrap();
        raw::get_string(&mut text).unwrap();
        String::from_utf8(text).unwrap()
    }

    fn held(kind: u32) -> Option<Vec<u8>> {
        let _open = Clipboard::new_attempts(100).unwrap();
        let mut data = Vec::new();
        raw::get_vec(kind, &mut data).ok().map(|_| data)
    }

    #[test]
    fn two_slow_readers_keep_their_own_citations_and_the_original_copy() {
        let proof = render::Proof::default();
        let mut copy = Pasted {
            receipt: 1,
            written: ClipboardMark::from_ticket(1),
            saved: Some(Saved(vec![(13, vec![7])])),
            proof: Some(proof.clone()),
            owed: true,
            before_read: None,
        };
        let taken = |before, after, by_destination| render::Taken {
            before: ClipboardMark::from_ticket(before),
            after: ClipboardMark::from_ticket(after),
            by_destination,
        };
        assert!(!copy.ready());
        // Another reader first: the citation is still the same, and the app still owed.
        assert!(proof.set(taken(1, 2, false)).is_ok());
        assert!(!copy.ready());
        assert_eq!(copy.written.ticket(), Some(2));
        let mut state = State {
            pasted: Some(copy),
            restored: None,
            before_read: None,
        };
        let mark = ClipboardMark::from_ticket;
        assert_eq!(state.at_return(mark(1)), mark(2));
        assert_eq!(state.at_return(mark(9)), mark(9), "another app copied");
        let mut copy = state.pasted.take().unwrap();
        state.before_read = copy.before_read.take();
        state.restored = Some((mark(2), mark(4)));
        assert!(state.matches_press(1, &mark(2)));
        assert!(state.matches_press(1, &mark(4)));
        assert!(state.matches_press(2, &mark(4)));
        assert!(!state.matches_press(1, &mark(9)));
        assert!(!state.matches_press(9, &mark(4)));
        assert_eq!(state.at_return(mark(1)), mark(4));
        assert_eq!(state.at_return(mark(2)), mark(4));
        assert_eq!(state.at_return(mark(9)), mark(9));
        let next = render::Proof::default();
        copy.proof = Some(next.clone());
        assert!(next.set(taken(1, 3, true)).is_ok());
        copy.follow();
        assert_eq!(
            copy.written.ticket(),
            Some(2),
            "the first request cannot acknowledge the second"
        );
        assert_eq!(copy.saved.unwrap().0, [(13, vec![7])]);
    }

    #[test]
    fn an_empty_clipboard_accepts_a_paste() {
        if std::env::var_os("CI").is_none() && std::env::var_os("IBIS_TEST_CLIPBOARD").is_none() {
            return;
        }
        let _alone = ONE_CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        copy(&[]);
        w::SetLastError(co::ERROR::ACCESS_DENIED);
        let empty = ClipboardMark::pressed();
        assert!(empty.ticket().is_some());
        assert!(empty.same(&ClipboardMark::pressed()));
        assert_eq!(empty.current(), Some(true));
        cite_since(1, empty.clone());
        assert!(!empty.same(&ClipboardMark::pressed()));
    }

    #[test]
    fn what_the_person_copied_comes_back_whole_or_the_citation_stays() {
        if std::env::var_os("CI").is_none() && std::env::var_os("IBIS_TEST_CLIPBOARD").is_none() {
            eprintln!("skipped: it would replace what is copied on this computer");
            return;
        }
        let _alone = ONE_CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let named = |name| raw::register_format(name).unwrap().get();
        let (html, own) = (named("HTML Format"), named("Ibis invented private format"));
        let text = utf16("Copied before 山田");
        let mine = |kinds: &[(u32, &[u8])]| copy(kinds);

        mine(&[(own, b"x"), (html, b"<b>Copied</b>"), (formats::CF_UNICODETEXT, &text)]);
        let cancelled = || {
            let pressed = ClipboardMark::pressed();
            let owner = w::HWND::GetDesktopWindow().ptr() as usize;
            let writing = wait_for_reader(|| BACK.try_open(owner)).unwrap();
            let content = ClipboardContent {
                text: "Cancelled citation",
                html: None,
                rtf: None,
            };
            let mut checked = false;
            let result = writing.write(content, true, pressed, true, || {
                checked = true;
                false
            });
            assert!(checked && result.is_err());
        };
        cancelled();
        assert_eq!(held(formats::CF_UNICODETEXT).unwrap(), text);
        cite(1);
        cancelled();
        assert!(BACK.current(1));
        settle(1, true);
        assert_eq!(held(formats::CF_UNICODETEXT).unwrap(), text);
        assert!(held(html).unwrap().starts_with(b"<b>Copied</b>"));
        assert_eq!(held(own), None);

        // It is the person's again: two quick citations and it still comes back, once.
        cite(2);
        cite(3);
        settle(2, true);
        assert_eq!(text_there(), "(Vale, 2024)");
        settle(3, true);
        assert_eq!(held(formats::CF_UNICODETEXT).unwrap(), text);

        // It comes back between the next Return and its citation: that one still goes in.
        cite(9);
        let pressed = ClipboardMark::pressed();
        settle(9, true);
        cite_since(10, pressed);
        settle(10, true);
        assert_eq!(held(formats::CF_UNICODETEXT).unwrap(), text);

        // A picture, more than once.
        let mut picture = vec![40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 32, 0];
        picture.resize(44, 0);
        mine(&[(formats::CF_DIB, &picture)]);
        for receipt in [4, 5] {
            cite(receipt);
            settle(receipt, true);
            assert!(held(formats::CF_DIB).unwrap().starts_with(&picture), "{receipt}");
        }

        // Copied since, by the person: that stays.
        cite(6);
        mine(&[(formats::CF_UNICODETEXT, &utf16("Newer"))]);
        settle(6, true);
        assert_eq!(text_there(), "Newer");

        // A copy that can't be put back leaves the whole citation and is not forgotten.
        mine(&[(formats::CF_UNICODETEXT, &text)]);
        cite(11);
        let refuse = |bad: bool| {
            let mut state = BACK.0.lock().unwrap();
            let Saved(saved) = state.pasted.as_mut().unwrap().saved.as_mut().unwrap();
            if bad {
                saved.push((0, b"x".to_vec()));
            } else {
                saved.pop();
            }
        };
        refuse(true);
        settle(11, true);
        assert_eq!(text_there(), "(Vale, 2024)");
        assert!(BACK.current(11));
        refuse(false);
        settle(11, true);
        assert_eq!(held(formats::CF_UNICODETEXT).unwrap(), text);

        // An app that never read its paste keeps the citation, and so do a
        // password, a private format alone and a whole spreadsheet.
        cite(7);
        settle(7, false);
        assert_eq!(text_there(), "(Vale, 2024)");
        let never = 0_u32.to_le_bytes();
        let long = utf16(&"x".repeat(TEXT_LIMIT));
        for kinds in [
            &[
                (named("CanIncludeInClipboardHistory"), &never[..]),
                (formats::CF_UNICODETEXT, &text),
            ][..],
            &[
                (named("ExcludeClipboardContentFromMonitorProcessing"), b"1"),
                (formats::CF_UNICODETEXT, &text),
            ],
            &[(own, b"x")],
            &[(formats::CF_UNICODETEXT, &long)],
        ] {
            mine(kinds);
            cite(8);
            settle(8, true);
            assert_eq!(text_there(), "(Vale, 2024)");
        }
    }
}

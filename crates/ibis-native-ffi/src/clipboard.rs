use ibis_core::contract::ClipboardContent;
use objc2::rc::autoreleasepool;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::sel;
use objc2_app_kit::{NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardItem, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

/// Marks a pasted citation for clipboard managers to skip
/// (<http://nspasteboard.org>): it is Ibis's way into the app, not a copy the
/// person made.
const TRANSIENT: &str = "org.nspasteboard.TransientType";

/// Nothing larger is held in memory to give back; the citation then stays.
const SAVED_LIMIT: usize = 64 * 1024 * 1024;

/// How long a paste waits to read the clipboard it replaces: one native
/// query's 50 ms (decision 0029). Past it the paste goes ahead and the
/// citation stays.
const SAVE_BUDGET: Duration = Duration::from_millis(50);

/// How long after the paste keys the destination has to read the citation.
/// macOS reports no moment when a paste is read, so text expanders wait
/// (Espanso: 300 ms by default). A copy made meanwhile is never replaced, and
/// a second Command-V in this time pastes the citation again, so the wait
/// errs long for apps that are slow to read the clipboard.
pub(crate) const GIVE_BACK_AFTER: Duration = Duration::from_secs(1);

/// The UTF-8 HTML representation used by macOS clipboard readers.
pub fn macos_html(fragment: &str) -> String {
    // Without the charset declaration AppKit may guess a legacy encoding.
    format!(
        r#"<html><head><meta http-equiv="content-type" content="text/html; charset=utf-8"></head><body>{fragment}</body></html>"#
    )
}

/// Publish the engine's representations and prove the pasteboard is still ours.
/// Returns no count if another process changed ownership during the write.
pub fn publish_macos(board: &NSPasteboard, content: ClipboardContent<'_>) -> Result<Option<isize>, String> {
    publish(board, content, false)
}

/// As [`publish_macos`]; a `transient` citation is marked for clipboard
/// managers to skip.
pub(crate) fn publish(
    board: &NSPasteboard,
    content: ClipboardContent<'_>,
    transient: bool,
) -> Result<Option<isize>, String> {
    let failed = || "The clipboard could not be written.".to_owned();
    let owned_count = board.clearContents();
    // The marker goes first, so no reader sees the citation without it.
    if transient && !board.setData_forType(Some(&NSData::new()), &NSString::from_str(TRANSIENT)) {
        return Err(failed());
    }
    if let Some(html) = content.html
        && !board.setString_forType(
            &NSString::from_str(&macos_html(html)),
            &NSString::from_str("public.html"),
        )
    {
        return Err(failed());
    }
    if let Some(rtf) = content.rtf
        && !board.setData_forType(
            Some(&NSData::with_bytes(rtf.as_bytes())),
            &NSString::from_str("public.rtf"),
        )
    {
        return Err(failed());
    }
    if !board.setString_forType(
        &NSString::from_str(content.text),
        &NSString::from_str("public.utf8-plain-text"),
    ) {
        return Err(failed());
    }
    let written_count = board.changeCount();
    Ok((owned_count == written_count).then_some(written_count))
}

/// Whether the clipboard can be read without macOS asking the person. Since
/// macOS 15.4 a read of another app's copy may ask first, unless the person
/// set Ibis to Always Allow; before 15.4 there is no question.
pub(crate) fn readable_without_asking(board: &NSPasteboard) -> bool {
    !board.respondsToSelector(sel!(accessBehavior)) || board.accessBehavior() == NSPasteboardAccessBehavior::AlwaysAllow
}

/// Every item the clipboard held, with every type it could be read as, in
/// plain bytes so it can leave the reading thread. It lives only in memory
/// until it is given back, and is never logged.
struct Saved(Vec<Vec<(String, Vec<u8>)>>);

/// Reads the clipboard a paste replaces, on its own thread, so a source app
/// that supplies a type slowly, or never, cannot hold up the paste
/// (decision 0029). One read runs at a time: while a read outlives its
/// paste, later pastes read nothing.
pub(crate) struct Saver {
    busy: Arc<AtomicBool>,
    budget: Duration,
    limit: usize,
}

impl Saver {
    pub(crate) fn new() -> Self {
        Self::with(SAVE_BUDGET, SAVED_LIMIT)
    }

    fn with(budget: Duration, limit: usize) -> Self {
        Self {
            busy: Arc::new(AtomicBool::new(false)),
            budget,
            limit,
        }
    }

    /// What `board` holds now, or nothing when it is not read whole within
    /// the budget and the limit.
    fn save(&self, board: &NSPasteboard) -> Option<Saved> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return None;
        }
        let busy = Busy(Arc::clone(&self.busy));
        let name = board.name().to_string();
        let count = board.changeCount();
        let limit = self.limit;
        let abandoned = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&abandoned);
        let (sender, receiver) = mpsc::sync_channel(1);
        // A thread that cannot start drops `busy` with it.
        thread::Builder::new()
            .name("ibis-clipboard-save".to_owned())
            .spawn(move || {
                let _busy = busy;
                let saved = autoreleasepool(|_| {
                    read(
                        &NSPasteboard::pasteboardWithName(&NSString::from_str(&name)),
                        count,
                        limit,
                        &stop,
                    )
                });
                let _ = sender.send(saved);
            })
            .ok()?;
        let saved = receiver.recv_timeout(self.budget).ok().flatten();
        if saved.is_none() {
            abandoned.store(true, Ordering::Release);
        }
        // Copied while it was read: what was saved is not what the paste replaces.
        saved.filter(|_| board.changeCount() == count)
    }
}

/// Frees the reader when its thread ends.
struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Every item and type on `board` while it still holds the write counted
/// `count`, or nothing when any type cannot be read, so a restore is never
/// partial. AppKit tells no size before a read, so each type is measured as
/// it arrives, before Ibis copies it, and reading stops at the first that
/// brings the total over `limit`. That type is still read whole on this
/// thread, then dropped; the paste never waits for it past the budget.
fn read(board: &NSPasteboard, count: isize, limit: usize, stop: &AtomicBool) -> Option<Saved> {
    let mut size = 0usize;
    let mut items = Vec::new();
    for item in board.pasteboardItems()?.to_vec() {
        let mut flavors = Vec::new();
        for kind in item.types().to_vec() {
            if stop.load(Ordering::Acquire) {
                return None;
            }
            let data = item.dataForType(&kind)?;
            size = size.saturating_add(data.len());
            if size > limit {
                return None;
            }
            flavors.push((kind.to_string(), data.to_vec()));
        }
        if flavors.is_empty() {
            return None;
        }
        items.push(flavors);
    }
    (board.changeCount() == count).then_some(Saved(items))
}

/// Put `saved` back while the clipboard still holds the write counted
/// `written`. Returns the new count, or nothing when someone wrote since.
fn give_back(board: &NSPasteboard, saved: &Saved, written: isize) -> Option<isize> {
    if board.changeCount() != written {
        return None;
    }
    let mut items = Vec::with_capacity(saved.0.len());
    for flavors in &saved.0 {
        let item = NSPasteboardItem::new();
        for (kind, data) in flavors {
            if !item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind)) {
                return None;
            }
        }
        items.push(ProtocolObject::<dyn NSPasteboardWriting>::from_retained(item));
    }
    let count = board.clearContents();
    if !items.is_empty() {
        // A refused write leaves the clipboard empty; there is nothing better to put there.
        let _ = board.writeObjects(&NSArray::from_retained_slice(&items));
    }
    Some(count)
}

/// A pasted citation on the clipboard, until its paste settles.
pub(crate) struct Marked {
    receipt: u32,
    /// The change count of the citation write.
    written: isize,
    /// What the clipboard held before, owed back once the paste lands.
    saved: Option<Saved>,
    /// Rewritten without the marker if Ibis only copies.
    citation: (String, Option<String>, Option<String>),
}

impl Marked {
    /// Whether the paste of `receipt` gives a saved clipboard back when it lands.
    pub(crate) fn gives_back(&self, receipt: u32) -> bool {
        self.receipt == receipt && self.saved.is_some()
    }
}

/// Write a citation through `commit`, which calls the given publish at most
/// once and returns the write's receipt, or 0. A paste write carries the
/// transient marker; a copy does not. With `give_back`, which the caller
/// grants only where macOS would not ask, a paste saves what it replaces
/// through `saver`; a paste over an earlier pasted citation still owes what
/// came before that one. Returns the receipt and the pasted citation still to settle.
pub(crate) fn write_citation(
    board: &NSPasteboard,
    saver: &Saver,
    marked: Option<Marked>,
    content: ClipboardContent<'_>,
    paste: bool,
    give_back: bool,
    commit: impl FnOnce(&mut dyn FnMut() -> Result<Option<isize>, String>) -> u32,
) -> (u32, Option<Marked>) {
    // The clipboard still holds an earlier pasted citation, never the person's copy.
    let over_citation = marked
        .as_ref()
        .is_some_and(|marked| marked.written == board.changeCount());
    let fresh = if paste && give_back && !over_citation {
        saver.save(board)
    } else {
        None
    };
    let mut written = None;
    let receipt = commit(&mut || {
        let count = publish(board, content, paste)?;
        written = count;
        Ok(count)
    });
    // Nothing was published: an earlier paste still waits on its own citation.
    let Some(written) = written else {
        return (receipt, marked);
    };
    let saved = if over_citation && give_back {
        marked.and_then(|marked| marked.saved)
    } else {
        fresh
    };
    let marked = (paste && receipt != 0).then(|| Marked {
        receipt,
        written,
        saved,
        citation: (
            content.text.to_owned(),
            content.html.map(str::to_owned),
            content.rtf.map(str::to_owned),
        ),
    });
    (receipt, marked)
}

/// The paste of `receipt` settled. A landed paste gives back what was saved;
/// a paste that became a copy rewrites the citation without the marker, so
/// clipboard managers record it. Something copied since is left alone.
/// Returns the citation's count and the clipboard's new one when Ibis
/// rewrote it.
pub(crate) fn settle(
    board: &NSPasteboard,
    marked: &mut Option<Marked>,
    receipt: u32,
    pasted: bool,
) -> Option<(isize, isize)> {
    let pending = marked.as_ref().map(|marked| (marked.receipt, marked.written))?;
    let next = next(pending, receipt, board.changeCount(), pasted);
    if next == Next::Leave {
        return None;
    }
    let marked = marked.take()?;
    let count = match next {
        Next::GiveBack => give_back(board, marked.saved.as_ref()?, marked.written),
        Next::KeepCitation => {
            let (text, html, rtf) = &marked.citation;
            let content = ClipboardContent {
                text,
                html: html.as_deref(),
                rtf: rtf.as_deref(),
            };
            publish(board, content, false).ok().flatten()
        }
        Next::Leave | Next::Forget => None,
    }?;
    Some((marked.written, count))
}

/// What a settled paste does with the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The pending citation belongs to another write: leave it.
    Leave,
    /// Someone copied since: their copy stays, and anything saved is dropped.
    Forget,
    /// The paste landed: what was saved, if anything, comes back.
    GiveBack,
    /// Ibis only copied: the citation stays, without the transient marker.
    KeepCitation,
}

/// `pending` is the write a marked citation waits on, as (receipt, count).
fn next((owner, written): (u32, isize), receipt: u32, current: isize, pasted: bool) -> Next {
    if owner != receipt {
        Next::Leave
    } else if written != current {
        Next::Forget
    } else if pasted {
        Next::GiveBack
    } else {
        Next::KeepCitation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::rc::Retained;
    use provider::Provider;
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::time::Instant;

    /// AppKit's pasteboards are written from one thread in the app; tests take turns.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn private_board() -> (MutexGuard<'static, ()>, Retained<NSPasteboard>) {
        let turn = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        (turn, NSPasteboard::pasteboardWithUniqueName())
    }

    fn text(board: &NSPasteboard, kind: &str) -> Option<String> {
        board
            .stringForType(&NSString::from_str(kind))
            .map(|value| value.to_string())
    }

    fn content() -> ClipboardContent<'static> {
        ClipboardContent {
            text: "(García, 2021)",
            html: Some("<i>(García, 2021)</i>"),
            rtf: Some(r"{\rtf1 a synthetic citation}"),
        }
    }

    fn copy(board: &NSPasteboard, value: &str) {
        board.clearContents();
        board.setString_forType(
            &NSString::from_str(value),
            &NSString::from_str("public.utf8-plain-text"),
        );
    }

    /// Write as the bridge does with the setting off, with `receipt` standing for the write's.
    fn write(board: &NSPasteboard, marked: Option<Marked>, paste: bool, receipt: u32) -> (u32, Option<Marked>) {
        write_with(board, marked, paste, false, receipt)
    }

    fn write_with(
        board: &NSPasteboard,
        marked: Option<Marked>,
        paste: bool,
        give_back: bool,
        receipt: u32,
    ) -> (u32, Option<Marked>) {
        write_through(
            board,
            &Saver::with(PATIENT, SAVED_LIMIT),
            marked,
            paste,
            give_back,
            receipt,
        )
    }

    fn write_through(
        board: &NSPasteboard,
        saver: &Saver,
        marked: Option<Marked>,
        paste: bool,
        give_back: bool,
        receipt: u32,
    ) -> (u32, Option<Marked>) {
        write_citation(board, saver, marked, content(), paste, give_back, |publish| {
            publish().ok().flatten().map_or(0, |_| receipt)
        })
    }

    /// A budget no busy machine runs out of, so a test that expects a
    /// restore, or no restore for another reason, never depends on timing.
    const PATIENT: Duration = Duration::from_secs(5);

    /// A budget a slow or hung source outlasts.
    const SHORT: Duration = Duration::from_millis(250);

    /// A paste with the setting on, which must finish well before a slow
    /// source answers, and must owe nothing back.
    fn paste_owes_nothing(board: &NSPasteboard, saver: &Saver) {
        let start = Instant::now();
        let (receipt, mut marked) = write_through(board, saver, None, true, true, 7);
        let took = start.elapsed();
        assert!(took < Duration::from_millis(1500), "the paste waited {took:?}");
        assert_eq!(receipt, 7);
        assert!(marked.as_ref().is_some_and(|marked| !marked.gives_back(7)));
        assert_eq!(settle(board, &mut marked, 7, true), None);
        assert_eq!(text(board, "public.utf8-plain-text").as_deref(), Some(content().text));
    }

    /// Waits for a read that outlived its paste to end, as a hung source's does once it answers.
    fn wait_idle(saver: &Saver) {
        let start = Instant::now();
        while saver.busy.load(Ordering::Acquire) {
            assert!(start.elapsed() < Duration::from_secs(10), "the read never ended");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// One invented item with rich text, and an invented type that
    /// `provider` supplies only when read and AppKit cannot convert.
    fn copy_lazily(board: &NSPasteboard, provider: &Provider) {
        board.clearContents();
        let item = NSPasteboardItem::new();
        item.setData_forType(
            &NSData::with_bytes(b"{\\rtf1 invented note}"),
            &NSString::from_str("public.rtf"),
        );
        let kinds = NSArray::from_retained_slice(&[NSString::from_str("org.example.invented-note")]);
        assert!(item.setDataProvider_forTypes(ProtocolObject::from_ref(provider), &kinds));
        let items = [ProtocolObject::<dyn NSPasteboardWriting>::from_retained(item)];
        assert!(board.writeObjects(&NSArray::from_retained_slice(&items)));
    }

    /// Two invented items, the first with two flavors and its own concealed marker.
    fn copy_two_items(board: &NSPasteboard) {
        board.clearContents();
        let first = NSPasteboardItem::new();
        first.setString_forType(
            &NSString::from_str("invented note"),
            &NSString::from_str("public.utf8-plain-text"),
        );
        first.setData_forType(
            &NSData::with_bytes(b"{\\rtf1 invented note}"),
            &NSString::from_str("public.rtf"),
        );
        first.setData_forType(&NSData::new(), &NSString::from_str("org.nspasteboard.ConcealedType"));
        let second = NSPasteboardItem::new();
        second.setString_forType(
            &NSString::from_str("https://example.invalid/a"),
            &NSString::from_str("public.url"),
        );
        let items = [first, second].map(ProtocolObject::<dyn NSPasteboardWriting>::from_retained);
        assert!(board.writeObjects(&NSArray::from_retained_slice(&items)));
    }

    /// Each item's types as AppKit reports them, with any data it converts.
    fn flavors(board: &NSPasteboard) -> Vec<Vec<(String, Option<Vec<u8>>)>> {
        let items = board.pasteboardItems().map(|items| items.to_vec()).unwrap_or_default();
        items
            .iter()
            .map(|item| {
                let kinds = item.types().to_vec();
                kinds
                    .iter()
                    .map(|kind| (kind.to_string(), item.dataForType(kind).map(|data| data.to_vec())))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn shares_the_same_text_in_every_native_flavor() -> Result<(), String> {
        let (_turn, board) = private_board();
        let content = content();
        assert_eq!(publish_macos(&board, content)?, Some(board.changeCount()));
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content.text));
        let html = text(&board, "public.html");
        assert!(html.is_some_and(|value| value.contains("charset=utf-8") && value.contains(content.text)));
        let actual = board
            .dataForType(&NSString::from_str("public.rtf"))
            .map(|value| value.to_vec());
        assert_eq!(actual.as_deref(), content.rtf.map(str::as_bytes));
        assert_eq!(
            text(&board, TRANSIENT),
            None,
            "a copy is recorded by clipboard managers"
        );
        Ok(())
    }

    #[test]
    fn a_pasted_citation_stays_marked_for_clipboard_managers_to_skip() {
        let (_turn, board) = private_board();
        copy(&board, "invented note");
        let (receipt, mut marked) = write(&board, None, true, 7);
        assert_eq!(receipt, 7);
        assert_eq!(text(&board, TRANSIENT).as_deref(), Some(""));
        assert_eq!(
            settle(&board, &mut marked, 7, true),
            None,
            "nothing is read or restored"
        );
        assert!(marked.is_none());
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert_eq!(text(&board, TRANSIENT).as_deref(), Some(""));
    }

    #[test]
    fn a_copy_is_an_ordinary_copy() {
        let (_turn, board) = private_board();
        let (receipt, marked) = write(&board, None, false, 7);
        assert_eq!(receipt, 7);
        assert!(marked.is_none());
        assert_eq!(text(&board, TRANSIENT), None);
    }

    #[test]
    fn a_paste_that_becomes_a_copy_loses_the_marker() {
        let (_turn, board) = private_board();
        let (_, mut marked) = write(&board, None, true, 7);
        assert!(
            settle(&board, &mut marked, 8, false).is_none(),
            "another write's outcome changes nothing"
        );
        assert!(marked.is_some());
        let (written, count) = settle(&board, &mut marked, 7, false).unwrap_or_default();
        assert!(count > written);
        assert_eq!(count, board.changeCount());
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert_eq!(text(&board, TRANSIENT), None);
    }

    #[test]
    fn a_copy_made_after_the_citation_is_left_alone() {
        let (_turn, board) = private_board();
        let (_, mut marked) = write(&board, None, true, 7);
        copy(&board, "copied meanwhile");
        assert_eq!(settle(&board, &mut marked, 7, false), None);
        assert!(marked.is_none());
        assert_eq!(
            text(&board, "public.utf8-plain-text").as_deref(),
            Some("copied meanwhile")
        );
    }

    #[test]
    fn a_write_that_publishes_nothing_leaves_the_earlier_paste_to_settle() {
        let (_turn, board) = private_board();
        let (_, marked) = write(&board, None, true, 7);
        let (receipt, mut marked) = write_citation(&board, &Saver::new(), marked, content(), false, false, |_| 0);
        assert_eq!(receipt, 0);
        assert!(settle(&board, &mut marked, 7, false).is_some());
        assert_eq!(text(&board, TRANSIENT), None);
    }

    #[test]
    fn with_the_setting_off_nothing_is_saved_or_given_back() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, mut marked) = write(&board, None, true, 7);
        assert!(marked.as_ref().is_some_and(|marked| !marked.gives_back(7)));
        assert_eq!(settle(&board, &mut marked, 7, true), None);
        assert!(marked.is_none());
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
    }

    #[test]
    fn a_source_slower_than_the_budget_gives_nothing_back() {
        let (_turn, board) = private_board();
        let (provider, _release) = Provider::new(Duration::from_secs(3), true);
        copy_lazily(&board, &provider);
        let saver = Saver::with(SHORT, SAVED_LIMIT);
        paste_owes_nothing(&board, &saver);
        wait_idle(&saver);
    }

    #[test]
    fn a_source_that_never_answers_holds_up_no_paste() {
        let (_turn, board) = private_board();
        let (provider, release) = Provider::new(Duration::from_secs(60), true);
        copy_lazily(&board, &provider);
        let saver = Saver::with(SHORT, SAVED_LIMIT);
        paste_owes_nothing(&board, &saver);
        // The read still waits on the source: the next paste reads nothing.
        copy_two_items(&board);
        paste_owes_nothing(&board, &saver);
        drop(release);
        wait_idle(&saver);
        copy_two_items(&board);
        let (_, marked) = write_through(&board, &saver, None, true, true, 8);
        assert!(marked.is_some_and(|marked| marked.gives_back(8)), "reading resumes");
    }

    #[test]
    fn a_type_that_cannot_be_read_gives_nothing_back() {
        let (_turn, board) = private_board();
        let (provider, _release) = Provider::new(Duration::ZERO, false);
        copy_lazily(&board, &provider);
        paste_owes_nothing(&board, &Saver::with(PATIENT, SAVED_LIMIT));
    }

    #[test]
    fn a_clipboard_over_the_limit_gives_nothing_back() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let saver = Saver::with(PATIENT, 16);
        paste_owes_nothing(&board, &saver);
        assert!(
            Saver::with(PATIENT, 4096).save(&board).is_some(),
            "the same clipboard fits a larger limit"
        );
    }

    #[test]
    fn a_paste_gives_back_every_item_and_flavor_copied_before() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        assert_eq!(before.len(), 2);
        let (receipt, mut marked) = write_with(&board, None, true, true, 7);
        assert_eq!(receipt, 7);
        assert!(marked.as_ref().is_some_and(|marked| marked.gives_back(7)));
        assert_eq!(
            text(&board, TRANSIENT).as_deref(),
            Some(""),
            "clipboard managers skip it"
        );
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert!(settle(&board, &mut marked, 7, true).is_some());
        assert!(marked.is_none());
        assert_eq!(
            flavors(&board),
            before,
            "every item and flavor, and the source's own marker, come back"
        );
    }

    #[test]
    fn a_copy_made_before_the_give_back_is_left_alone() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, mut marked) = write_with(&board, None, true, true, 7);
        copy(&board, "copied meanwhile");
        assert_eq!(settle(&board, &mut marked, 7, true), None);
        assert!(marked.is_none(), "the saved clipboard is dropped");
        assert_eq!(
            text(&board, "public.utf8-plain-text").as_deref(),
            Some("copied meanwhile")
        );
    }

    #[test]
    fn an_empty_clipboard_comes_back_empty() {
        let (_turn, board) = private_board();
        board.clearContents();
        let (_, mut marked) = write_with(&board, None, true, true, 7);
        assert!(settle(&board, &mut marked, 7, true).is_some());
        assert_eq!(board.pasteboardItems().map(|items| items.len()), Some(0));
    }

    #[test]
    fn a_paste_that_becomes_a_copy_keeps_the_citation_instead_of_giving_back() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, mut marked) = write_with(&board, None, true, true, 7);
        assert!(settle(&board, &mut marked, 7, false).is_some());
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert_eq!(text(&board, TRANSIENT), None);
        assert!(marked.is_none());
    }

    #[test]
    fn copy_keeps_the_citation_whatever_the_setting() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, marked) = write_with(&board, None, true, true, 7);
        let (receipt, marked) = write_with(&board, marked, false, true, 8);
        assert_eq!(receipt, 8);
        assert!(marked.is_none(), "Copy keeps the citation");
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert_eq!(text(&board, TRANSIENT), None);
    }

    #[test]
    fn a_second_paste_still_owes_the_clipboard_from_before_the_first() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        let (_, marked) = write_with(&board, None, true, true, 7);
        let (_, mut marked) = write_with(&board, marked, true, true, 8);
        assert_eq!(
            settle(&board, &mut marked, 7, true),
            None,
            "the first paste's give-back waits for the second"
        );
        assert!(settle(&board, &mut marked, 8, true).is_some());
        assert_eq!(flavors(&board), before);
    }

    #[test]
    fn a_paste_over_an_unsaved_citation_never_gives_that_citation_back() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, marked) = write(&board, None, true, 7);
        let (_, marked) = write_with(&board, marked, true, true, 8);
        assert!(marked.as_ref().is_some_and(|marked| !marked.gives_back(8)));
    }

    #[test]
    fn a_write_that_publishes_nothing_leaves_the_earlier_paste_owed() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        let (_, marked) = write_with(&board, None, true, true, 7);
        let (receipt, mut marked) = write_citation(
            &board,
            &Saver::with(PATIENT, SAVED_LIMIT),
            marked,
            content(),
            true,
            true,
            |_| 0,
        );
        assert_eq!(receipt, 0);
        assert!(settle(&board, &mut marked, 7, true).is_some());
        assert_eq!(flavors(&board), before);
    }

    #[test]
    fn only_the_settled_write_decides_what_happens_to_the_clipboard() {
        // A citation owned by a newer write waits for that one.
        assert_eq!(next((8, 40), 7, 40, true), Next::Leave);
        // Someone copied after the citation: their copy wins either way.
        assert_eq!(next((7, 40), 7, 41, true), Next::Forget);
        assert_eq!(next((7, 40), 7, 41, false), Next::Forget);
        // The clipboard still holds the citation.
        assert_eq!(next((7, 40), 7, 40, true), Next::GiveBack);
        assert_eq!(next((7, 40), 7, 40, false), Next::KeepCitation);
    }

    /// An invented source app that supplies its copy only when it is read.
    #[allow(unsafe_code)]
    mod provider {
        use objc2::rc::Retained;
        use objc2::runtime::{NSObject, NSObjectProtocol};
        use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
        use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType};
        use objc2_foundation::NSData;
        use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
        use std::sync::{Mutex, PoisonError};
        use std::time::Duration;

        pub(super) struct Answer {
            /// The longest the source takes to answer.
            wait: Duration,
            /// Answers early once the test drops its sender.
            release: Mutex<Receiver<()>>,
            /// Whether the answer carries data.
            supplies: bool,
        }

        define_class!(
            #[unsafe(super(NSObject))]
            #[ivars = Answer]
            pub(super) struct Provider;

            unsafe impl NSObjectProtocol for Provider {}

            unsafe impl NSPasteboardItemDataProvider for Provider {
                #[unsafe(method(pasteboard:item:provideDataForType:))]
                fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSPasteboardType) {
                    let answer = self.ivars();
                    let release = answer.release.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = release.recv_timeout(answer.wait);
                    if answer.supplies {
                        item.setData_forType(&NSData::with_bytes(b"invented note"), kind);
                    }
                }
            }
        );

        impl Provider {
            /// A source that answers after `wait`, or once the returned sender is dropped.
            pub(super) fn new(wait: Duration, supplies: bool) -> (Retained<Self>, SyncSender<()>) {
                let (sender, release) = sync_channel(0);
                let this = Self::alloc().set_ivars(Answer {
                    wait,
                    release: Mutex::new(release),
                    supplies,
                });
                // SAFETY: NSObject's designated initializer, called once on a fresh allocation.
                (unsafe { msg_send![super(this), init] }, sender)
            }
        }
    }
}

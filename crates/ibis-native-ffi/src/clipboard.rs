use ibis_core::contract::ClipboardContent;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::sel;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardItem, NSPasteboardType, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSString};
use std::time::Duration;

/// Marks a citation that is on the clipboard only until its paste lands, so
/// clipboard managers do not record it (<http://nspasteboard.org>).
const TRANSIENT: &str = "org.nspasteboard.TransientType";

/// Nothing larger is held in memory to give back; the citation then stays.
const SAVED_LIMIT: usize = 64 * 1024 * 1024;

/// How long after the paste keys the destination has to read the citation.
/// macOS reports no moment when a paste is consumed, so text expanders wait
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
/// managers to skip, because what it replaced comes back after the paste.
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
/// macOS 15.4 a read of another app's copy asks first, unless the person set
/// Ibis to Always Allow; before 15.4 there is no question.
pub(crate) fn readable_without_asking(board: &NSPasteboard) -> bool {
    !board.respondsToSelector(sel!(accessBehavior)) || board.accessBehavior() == NSPasteboardAccessBehavior::AlwaysAllow
}

/// Every item the clipboard held, with every type it could be read as. It
/// lives only in memory until it is given back, and is never logged.
struct Saved(Vec<Vec<(Retained<NSPasteboardType>, Retained<NSData>)>>);

/// Read what the clipboard holds now, or nothing when an item cannot be read
/// or the whole is too large to hold.
fn save(board: &NSPasteboard) -> Option<Saved> {
    let mut size = 0usize;
    let mut items = Vec::new();
    for item in board.pasteboardItems()?.to_vec() {
        let mut flavors = Vec::new();
        for kind in item.types().to_vec() {
            let Some(data) = item.dataForType(&kind) else { continue };
            size = size.saturating_add(data.len());
            if size > SAVED_LIMIT {
                return None;
            }
            flavors.push((kind, data));
        }
        if flavors.is_empty() {
            return None;
        }
        items.push(flavors);
    }
    Some(Saved(items))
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
            if !item.setData_forType(data, kind) {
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

/// What the person had copied, owed back once the paste of `receipt` lands.
pub(crate) struct Owed {
    receipt: u32,
    /// The change count of the citation write.
    written: isize,
    saved: Saved,
    /// Rewritten without the transient marker if Ibis only copies.
    citation: (String, Option<String>, Option<String>),
}

/// Write a citation through `commit`, which calls the given publish at most
/// once and returns the write's receipt, or 0. A copy keeps the citation. A
/// paste saves what it replaces when it is `readable` without macOS asking;
/// a paste over an earlier one still owes the first. Returns the receipt
/// and what is owed now.
pub(crate) fn write_citation(
    board: &NSPasteboard,
    owed: Option<Owed>,
    content: ClipboardContent<'_>,
    paste: bool,
    readable: bool,
    commit: impl FnOnce(&mut dyn FnMut() -> Result<Option<isize>, String>) -> u32,
) -> (u32, Option<Owed>) {
    let carry = paste && owed.as_ref().is_some_and(|owed| owed.written == board.changeCount());
    let fresh = if paste && !carry && readable { save(board) } else { None };
    let transient = carry || fresh.is_some();
    let mut written = None;
    let receipt = commit(&mut || {
        let count = publish(board, content, transient)?;
        written = count;
        Ok(count)
    });
    // Nothing was published: an earlier paste still waits on its own citation.
    let Some(written) = written else { return (receipt, owed) };
    let saved = if carry { owed.map(|owed| owed.saved) } else { fresh };
    let citation = (
        content.text.to_owned(),
        content.html.map(str::to_owned),
        content.rtf.map(str::to_owned),
    );
    let owed = saved.filter(|_| receipt != 0).map(|saved| Owed {
        receipt,
        written,
        saved,
        citation,
    });
    (receipt, owed)
}

/// The paste of `receipt` settled: a landed paste gives the clipboard back,
/// a copy keeps the citation without the marker. Returns the citation's
/// count and the clipboard's new one when Ibis rewrote it.
pub(crate) fn settle(
    board: &NSPasteboard,
    owed: &mut Option<Owed>,
    receipt: u32,
    pasted: bool,
) -> Option<(isize, isize)> {
    let pending = owed.as_ref().map(|owed| (owed.receipt, owed.written))?;
    let next = next(pending, receipt, board.changeCount(), pasted);
    if next == Next::Leave {
        return None;
    }
    let owed = owed.take()?;
    let count = match next {
        Next::GiveBack => give_back(board, &owed.saved, owed.written),
        Next::KeepCitation => {
            let (text, html, rtf) = &owed.citation;
            let content = ClipboardContent {
                text,
                html: html.as_deref(),
                rtf: rtf.as_deref(),
            };
            publish(board, content, false).ok().flatten()
        }
        Next::Leave | Next::Forget => None,
    }?;
    Some((owed.written, count))
}

/// What a settled paste does with the clipboard it replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The pending clipboard belongs to another write: leave it.
    Leave,
    /// Someone copied since: their copy stays, and the saved one is dropped.
    Forget,
    /// The paste landed: what was copied before comes back.
    GiveBack,
    /// Ibis only copied: the citation stays, without the transient marker.
    KeepCitation,
}

/// `pending` is the write a saved clipboard waits on, as (receipt, count).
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
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// AppKit's pasteboards are used from one thread in the app; tests take turns.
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

    /// Write as the bridge does, with `receipt` standing for the write's.
    fn write(board: &NSPasteboard, owed: Option<Owed>, paste: bool, receipt: u32) -> (u32, Option<Owed>) {
        write_citation(board, owed, content(), paste, true, |publish| {
            publish().ok().flatten().map_or(0, |_| receipt)
        })
    }

    #[test]
    fn a_paste_gives_back_every_item_and_flavor_copied_before() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        assert_eq!(before.len(), 2);
        assert!(
            before[0]
                .iter()
                .any(|(kind, _)| kind == "org.nspasteboard.ConcealedType")
        );

        let (receipt, mut owed) = write(&board, None, true, 7);
        assert_eq!(receipt, 7);
        assert_eq!(
            text(&board, TRANSIENT).as_deref(),
            Some(""),
            "clipboard managers skip the citation"
        );
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));

        assert!(settle(&board, &mut owed, 7, true).is_some());
        assert!(owed.is_none());
        assert_eq!(
            flavors(&board),
            before,
            "every item and flavor, and the source's own marker, come back"
        );
    }

    #[test]
    fn a_copy_made_after_the_citation_is_left_alone() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, mut owed) = write(&board, None, true, 7);
        board.clearContents();
        board.setString_forType(
            &NSString::from_str("copied meanwhile"),
            &NSString::from_str("public.utf8-plain-text"),
        );
        assert_eq!(settle(&board, &mut owed, 7, true), None);
        assert!(owed.is_none(), "the saved clipboard is dropped");
        assert_eq!(
            text(&board, "public.utf8-plain-text").as_deref(),
            Some("copied meanwhile")
        );
    }

    #[test]
    fn an_empty_clipboard_comes_back_empty() {
        let (_turn, board) = private_board();
        board.clearContents();
        let (_, mut owed) = write(&board, None, true, 7);
        assert!(settle(&board, &mut owed, 7, true).is_some());
        assert_eq!(board.pasteboardItems().map(|items| items.len()), Some(0));
    }

    #[test]
    fn a_paste_that_becomes_a_copy_keeps_the_citation_as_an_ordinary_copy() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, mut owed) = write(&board, None, true, 7);
        assert!(settle(&board, &mut owed, 7, false).is_some());
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));
        assert_eq!(text(&board, TRANSIENT), None);
        assert!(owed.is_none());
    }

    #[test]
    fn a_copy_or_an_unreadable_clipboard_writes_an_ordinary_copy() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let (_, owed) = write(&board, None, true, 7);
        assert!(owed.is_some());
        let (receipt, owed) = write(&board, owed, false, 8);
        assert_eq!(receipt, 8);
        assert!(owed.is_none(), "Copy keeps the citation");
        assert_eq!(text(&board, TRANSIENT), None);

        copy_two_items(&board);
        let (_, owed) = write_citation(&board, None, content(), true, false, |publish| {
            publish().ok().flatten().map_or(0, |_| 9)
        });
        assert!(owed.is_none(), "nothing is read where macOS would ask");
        assert_eq!(text(&board, TRANSIENT), None);
    }

    #[test]
    fn a_second_paste_still_owes_the_clipboard_from_before_the_first() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        let (_, owed) = write(&board, None, true, 7);
        let (_, mut owed) = write(&board, owed, true, 8);
        assert_eq!(text(&board, TRANSIENT).as_deref(), Some(""));
        assert_eq!(
            settle(&board, &mut owed, 7, true),
            None,
            "the first paste's give-back waits for the second"
        );
        assert!(settle(&board, &mut owed, 8, true).is_some());
        assert_eq!(flavors(&board), before);
    }

    #[test]
    fn a_write_that_publishes_nothing_leaves_the_earlier_paste_owed() {
        let (_turn, board) = private_board();
        copy_two_items(&board);
        let before = flavors(&board);
        let (_, owed) = write(&board, None, true, 7);
        let (receipt, mut owed) = write_citation(&board, owed, content(), false, true, |_| 0);
        assert_eq!(receipt, 0);
        assert!(settle(&board, &mut owed, 7, true).is_some());
        assert_eq!(flavors(&board), before);
    }

    #[test]
    fn only_the_settled_write_decides_what_happens_to_the_clipboard() {
        // A saved clipboard owned by a newer write waits for that one.
        assert_eq!(next((8, 40), 7, 40, true), Next::Leave);
        // Someone copied after the citation: their copy wins either way.
        assert_eq!(next((7, 40), 7, 41, true), Next::Forget);
        assert_eq!(next((7, 40), 7, 41, false), Next::Forget);
        // The clipboard still holds the citation.
        assert_eq!(next((7, 40), 7, 40, true), Next::GiveBack);
        assert_eq!(next((7, 40), 7, 40, false), Next::KeepCitation);
    }
}

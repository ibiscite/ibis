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
pub(crate) struct Saved(Vec<Vec<(Retained<NSPasteboardType>, Retained<NSData>)>>);

/// Read what the clipboard holds now, or nothing when an item cannot be read
/// or the whole is too large to hold. Ask [`readable_without_asking`] first.
pub(crate) fn save(board: &NSPasteboard) -> Option<Saved> {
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
pub(crate) fn give_back(board: &NSPasteboard, saved: &Saved, written: isize) -> Option<isize> {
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

/// What a settled paste does with the clipboard it replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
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
pub(crate) fn next((owner, written): (u32, isize), receipt: u32, current: isize, pasted: bool) -> Next {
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

/// A second paste before the first gives back still owes the person the
/// clipboard they had: carry it while the clipboard holds Ibis's own write.
pub(crate) fn carries(pending: Option<isize>, current: isize) -> bool {
    pending == Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let board = NSPasteboard::pasteboardWithUniqueName();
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

    #[test]
    fn a_paste_gives_back_every_item_and_flavor_copied_before() -> Result<(), String> {
        let board = NSPasteboard::pasteboardWithUniqueName();
        copy_two_items(&board);
        let before = flavors(&board);
        let saved = save(&board).ok_or("the invented items were not saved")?;

        let written = publish(&board, content(), true)?.ok_or("the citation write was not ours")?;
        assert_eq!(
            text(&board, TRANSIENT).as_deref(),
            Some(""),
            "clipboard managers skip the citation"
        );
        assert_eq!(text(&board, "public.utf8-plain-text").as_deref(), Some(content().text));

        let restored = give_back(&board, &saved, written).ok_or("the clipboard was not given back")?;
        assert_eq!(restored, board.changeCount());
        assert_eq!(before.len(), 2);
        assert!(
            before[0]
                .iter()
                .any(|(kind, _)| kind == "org.nspasteboard.ConcealedType")
        );
        assert_eq!(
            flavors(&board),
            before,
            "every item and flavor, and the source's own marker, come back"
        );
        assert_eq!(text(&board, TRANSIENT), None);
        Ok(())
    }

    #[test]
    fn a_copy_made_after_the_citation_is_left_alone() -> Result<(), String> {
        let board = NSPasteboard::pasteboardWithUniqueName();
        copy_two_items(&board);
        let saved = save(&board).ok_or("the invented items were not saved")?;
        let written = publish(&board, content(), true)?.ok_or("the citation write was not ours")?;

        board.clearContents();
        board.setString_forType(
            &NSString::from_str("copied meanwhile"),
            &NSString::from_str("public.utf8-plain-text"),
        );
        assert_eq!(give_back(&board, &saved, written), None);
        assert_eq!(
            text(&board, "public.utf8-plain-text").as_deref(),
            Some("copied meanwhile")
        );
        Ok(())
    }

    #[test]
    fn an_empty_clipboard_comes_back_empty() -> Result<(), String> {
        let board = NSPasteboard::pasteboardWithUniqueName();
        board.clearContents();
        let saved = save(&board).ok_or("an empty clipboard can be saved")?;
        let written = publish(&board, content(), true)?.ok_or("the citation write was not ours")?;
        assert!(give_back(&board, &saved, written).is_some());
        assert_eq!(board.pasteboardItems().map(|items| items.len()), Some(0));
        Ok(())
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

    #[test]
    fn a_second_paste_carries_the_first_clipboard_only_over_its_own_citation() {
        assert!(carries(Some(40), 40));
        assert!(
            !carries(Some(40), 41),
            "a copy made in between is what the person has now"
        );
        assert!(!carries(None, 40));
    }
}

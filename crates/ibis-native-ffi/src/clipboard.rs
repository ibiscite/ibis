use ibis_core::contract::ClipboardContent;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};

/// Marks a pasted citation for clipboard managers to skip
/// (<http://nspasteboard.org>): it is Ibis's way into the app, not a copy the
/// person made.
const TRANSIENT: &str = "org.nspasteboard.TransientType";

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

/// A pasted citation on the clipboard, until its paste settles.
pub(crate) struct Marked {
    receipt: u32,
    /// The change count of the citation write.
    written: isize,
    /// Rewritten without the marker if Ibis only copies.
    citation: (String, Option<String>, Option<String>),
}

/// Write a citation through `commit`, which calls the given publish at most
/// once and returns the write's receipt, or 0. A paste write carries the
/// transient marker; a copy does not. Returns the receipt and the pasted
/// citation still to settle.
pub(crate) fn write_citation(
    board: &NSPasteboard,
    marked: Option<Marked>,
    content: ClipboardContent<'_>,
    paste: bool,
    commit: impl FnOnce(&mut dyn FnMut() -> Result<Option<isize>, String>) -> u32,
) -> (u32, Option<Marked>) {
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
    let marked = (paste && receipt != 0).then(|| Marked {
        receipt,
        written,
        citation: (
            content.text.to_owned(),
            content.html.map(str::to_owned),
            content.rtf.map(str::to_owned),
        ),
    });
    (receipt, marked)
}

/// The paste of `receipt` settled. A paste that became a copy rewrites the
/// citation without the marker, so clipboard managers record it, unless
/// something was copied since. Returns the citation's count and the
/// clipboard's new one when Ibis rewrote it.
pub(crate) fn settle(
    board: &NSPasteboard,
    marked: &mut Option<Marked>,
    receipt: u32,
    pasted: bool,
) -> Option<(isize, isize)> {
    if marked.as_ref()?.receipt != receipt {
        return None;
    }
    let marked = marked.take()?;
    if pasted || board.changeCount() != marked.written {
        return None;
    }
    let (text, html, rtf) = &marked.citation;
    let content = ClipboardContent {
        text,
        html: html.as_deref(),
        rtf: rtf.as_deref(),
    };
    let count = publish(board, content, false).ok().flatten()?;
    Some((marked.written, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::rc::Retained;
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

    fn copy(board: &NSPasteboard, value: &str) {
        board.clearContents();
        board.setString_forType(
            &NSString::from_str(value),
            &NSString::from_str("public.utf8-plain-text"),
        );
    }

    /// Write as the bridge does, with `receipt` standing for the write's.
    fn write(board: &NSPasteboard, marked: Option<Marked>, paste: bool, receipt: u32) -> (u32, Option<Marked>) {
        write_citation(board, marked, content(), paste, |publish| {
            publish().ok().flatten().map_or(0, |_| receipt)
        })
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
        let (receipt, mut marked) = write_citation(&board, marked, content(), false, |_| 0);
        assert_eq!(receipt, 0);
        assert!(settle(&board, &mut marked, 7, false).is_some());
        assert_eq!(text(&board, TRANSIENT), None);
    }
}

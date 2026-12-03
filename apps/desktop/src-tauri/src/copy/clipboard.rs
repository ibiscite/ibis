//! Writing one engine result to the clipboard: plain text, HTML and RTF in
//! one write, so Word, Pages and mail keep italics and other apps get text
//! (#26). The clipboard is not restored afterwards (decision 0009).

use ibis_core::contract::ClipboardContent;

#[cfg(not(target_os = "macos"))]
const FAILED: &str = "The clipboard could not be written.";

/// The system's count of clipboard writes by any app.
#[cfg(target_os = "macos")]
pub(crate) fn sequence() -> Option<i64> {
    i64::try_from(objc2_app_kit::NSPasteboard::generalPasteboard().changeCount()).ok()
}

#[cfg(target_os = "windows")]
pub(crate) fn sequence() -> Option<i64> {
    ibis_native::paste::windows::sequence().map(i64::from)
}

/// Linux keeps no such count; only Ibis's own writes are known.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn sequence() -> Option<i64> {
    None
}

/// The general pasteboard, cleared once and then given every flavor, under
/// the clipboard's one owner.
#[cfg(target_os = "macos")]
pub(crate) fn write(
    app: &tauri::AppHandle,
    attempt: Option<crate::paste::CopyAttempt>,
    content: ClipboardContent<'_>,
) -> Result<u32, String> {
    use tauri::Manager;
    app.state::<crate::paste::LastTarget>().write_copy(attempt, || {
        let count = ibis_native_ffi::publish_macos(&objc2_app_kit::NSPasteboard::generalPasteboard(), content)?;
        Ok(count.and_then(|count| i64::try_from(count).ok()))
    })
}

/// One clipboard write, retried briefly while another app holds it, under
/// the clipboard's one owner.
#[cfg(target_os = "windows")]
pub(crate) fn write(
    app: &tauri::AppHandle,
    attempt: Option<crate::paste::CopyAttempt>,
    content: ClipboardContent<'_>,
) -> Result<u32, String> {
    use ibis_native::paste::windows::{Host, write};
    use tauri::Manager;
    // Tauri's HWND getter may dispatch to the UI thread: resolve it before
    // taking the owner's lock, which the UI thread also takes.
    let owner = crate::paste::windows::TauriHost(app)
        .picker_hwnd()
        .ok_or_else(|| FAILED.to_string())?;
    app.state::<crate::paste::LastTarget>()
        .write_copy(attempt, || Ok(write(owner, content)?.map(i64::from)))
}

/// Text and HTML; Linux apps read HTML for formatting and rarely RTF. Linux
/// keeps no clipboard count, so its writes have receipts and never a ticket.
#[cfg(target_os = "linux")]
#[allow(clippy::disallowed_methods, clippy::disallowed_types)] // The owner itself.
pub(crate) fn write(
    app: &tauri::AppHandle,
    attempt: Option<crate::paste::CopyAttempt>,
    content: ClipboardContent<'_>,
) -> Result<u32, String> {
    use tauri::Manager;
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.state::<crate::paste::LastTarget>().write_copy(attempt, || {
        match content.html {
            Some(html) => app.clipboard().write_html(html, Some(content.text)),
            None => app.clipboard().write_text(content.text),
        }
        .map_err(|_| FAILED.to_string())?;
        Ok(None)
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs a macOS desktop pasteboard server; uses only a private disposable pasteboard"]
    fn paste_snapshot_covers_all_formats_and_detects_replacement_without_reading_contents() {
        // A private disposable board; never touches the person's clipboard.
        let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        let result = ibis_native_ffi::publish_macos(
            &board,
            ClipboardContent {
                text: "[@invented]",
                html: Some("<i>Invented</i>"),
                rtf: Some("{\\rtf1 Invented}"),
            },
        );
        let snapshot = board.changeCount();
        board.clearContents();
        let replaced = board.changeCount();
        assert_eq!(result, Ok(Some(snapshot)));
        assert_ne!(snapshot, replaced);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn appkit_html_import_preserves_non_latin_text() -> Result<(), Box<dyn std::error::Error>> {
        use std::process::Command;
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("decode.m");
        let decoder = directory.path().join("decode");
        // Use AppKit's default encoding detection, as a recipient can. This
        // tiny native decoder avoids unsafe Rust and never opens the clipboard.
        std::fs::write(
            &source,
            r#"
#import <AppKit/AppKit.h>
int main(int argc, const char **argv) { @autoreleasepool {
    if (argc != 2) return 2;
    NSData *data = [[NSString stringWithUTF8String:argv[1]] dataUsingEncoding:NSUTF8StringEncoding];
    NSAttributedString *text = [[NSAttributedString alloc] initWithHTML:data documentAttributes:NULL];
    if (!text) return 3;
    fputs([text.string UTF8String], stdout);
    return 0;
} }
"#,
        )?;
        let compiled = Command::new("clang")
            .args(["-fobjc-arc", "-framework", "AppKit", "-framework", "Foundation"])
            .arg(&source)
            .arg("-o")
            .arg(&decoder)
            .output()?;
        assert!(compiled.status.success(), "native HTML decoder did not compile");
        let decoded = Command::new(decoder)
            .arg(ibis_native_ffi::macos_html("<i>Ŝynthetic 山田</i>"))
            .output()?;
        assert!(decoded.status.success(), "native HTML decoder failed");
        assert_eq!(String::from_utf8(decoded.stdout)?, "Ŝynthetic 山田");
        Ok(())
    }
}

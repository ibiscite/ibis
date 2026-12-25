//! Eager Windows clipboard writes and proof of the completed sequence.

use ibis_core::contract::ClipboardContent;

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

/// The final sequence of a write no other app changed, or `None`. The
/// caller holds the owner's lock, so no other Ibis copy can take the same
/// HWND's ownership between closing the write and proving its sequence.
/// Without a sequence for a paste ticket, an unchanged transient write
/// is republished as an ordinary copy under the same lock. `pressed` is the
/// sequence at Return: a clipboard changed since is left alone. `replacing`
/// runs just before the write, with the clipboard held open.
#[cfg(target_os = "windows")]
pub fn write(
    owner: usize,
    content: ClipboardContent<'_>,
    transient: bool,
    pressed: impl FnOnce() -> Option<u32>,
    replacing: impl FnOnce(),
) -> Result<Option<u32>, String> {
    let owner = owner as clipboard_win::types::HWND;
    use clipboard_win::Clipboard;
    // About 100 ms in all: 20 retries, 5 ms apart.
    let open = Clipboard::new_attempts_for(owner, 20).map_err(|_| FAILED.to_string())?;
    // No other app can write while it is open.
    if !super::untouched_since_press(pressed(), sequence()) {
        return Err(FAILED.to_string());
    }
    replacing();
    let formats = publish(content, transient)?;
    // CloseClipboard can advance the sequence again when Windows adds
    // synthesized text formats.
    let written = WindowsWrite {
        formats,
        sequence: sequence(),
    };
    drop(open);
    let completed = windows_sequence(owner, &written);
    if transient
        && completed.is_none()
        && let Ok(_open) = Clipboard::new_attempts_for(owner, 20)
        && written.sequence_while_open(owner).is_some()
    {
        // Keep the clipboard open between the proof and the ordinary copy.
        publish(content, false)?;
    }
    Ok(completed)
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
/// Returns the new sequence, or `None` when someone wrote since.
#[cfg(target_os = "windows")]
pub(super) fn put(owner: usize, written: u32, saved: &[(u32, Vec<u8>)]) -> Option<u32> {
    use clipboard_win::{Clipboard, raw};
    let owner = owner as clipboard_win::types::HWND;
    let open = Clipboard::new_attempts_for(owner, 20).ok()?;
    if sequence() != Some(written) {
        return None;
    }
    raw::empty().ok()?;
    let mut formats = Vec::new();
    let marks = TRANSIENT_FORMATS.iter().filter_map(|flavor| match flavor {
        Flavor::Bytes(name, data) => Some((raw::register_format(name)?.get(), *data)),
        Flavor::Html(_) | Flavor::Text(_) => None,
    });
    for (format, data) in marks.chain(saved.iter().map(|(format, data)| (*format, data.as_slice()))) {
        // One that is refused leaves the others.
        if raw::set_without_clear(format, data).is_ok() {
            formats.push(format);
        }
    }
    let put = WindowsWrite {
        formats,
        sequence: sequence(),
    };
    drop(open);
    windows_sequence(owner, &put)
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
fn windows_sequence(owner: clipboard_win::types::HWND, written: &WindowsWrite) -> Option<u32> {
    // Reopening without emptying leaves ownership intact and prevents a
    // foreign write during this proof. If another app wins the close/reopen
    // race, copy succeeds but automatic paste has no receipt. Never read data
    // (including a potentially blocked foreign delayed-rendering format).
    let _open = clipboard_win::Clipboard::new().ok()?;
    written.sequence_while_open(owner)
}

#[cfg(any(target_os = "windows", test))]
struct WindowsWrite {
    sequence: Option<u32>,
    formats: Vec<u32>,
}

#[cfg(any(target_os = "windows", test))]
impl WindowsWrite {
    #[cfg(target_os = "windows")]
    fn sequence_while_open(&self, owner: clipboard_win::types::HWND) -> Option<u32> {
        let owns = clipboard_win::get_owner().is_some_and(|current| current.as_ptr() == owner);
        self.owned_sequence(owns, &Self::capture())
    }

    #[cfg(target_os = "windows")]
    fn capture() -> Self {
        Self {
            formats: clipboard_win::EnumFormats::new().collect(),
            sequence: sequence(),
        }
    }

    /// A write is safe to republish only if its owner and sequence still match.
    fn owned_sequence(&self, owns: bool, current: &Self) -> Option<u32> {
        if owns {
            self.completed_sequence(current.sequence, &current.formats)
        } else {
            None
        }
    }

    fn completed_sequence(&self, sequence: Option<u32>, formats: &[u32]) -> Option<u32> {
        // Closing a Unicode-text write can add CF_TEXT (1), CF_OEMTEXT (7)
        // and CF_LOCALE (16), and a picture the other two of CF_BITMAP (2),
        // CF_DIB (8) and CF_DIBV5 (17), each advancing the sequence. Account only for
        // these native additions, never a fixed increment per copy.
        if self.formats.iter().any(|format| !formats.contains(format)) {
            return None;
        }
        let mut synthesized = 0;
        for format in formats.iter().filter(|format| !self.formats.contains(format)) {
            if !matches!(format, 1 | 2 | 7 | 8 | 16 | 17) {
                return None;
            }
            synthesized += 1;
        }
        let expected = self.sequence?.wrapping_add(synthesized);
        // Ownership alone is insufficient: SetClipboardData without Empty
        // can overwrite a format while keeping our HWND as owner. Such a
        // write advances the sequence without adding a synthesized format.
        // Unknown Windows close behavior also refuses paste, without reading
        // any potentially foreign clipboard data.
        (expected != 0 && sequence == Some(expected)).then_some(expected)
    }
}

/// Held by each test that writes to the clipboard, as there is only one.
#[cfg(all(test, target_os = "windows"))]
pub static ONE_CLIPBOARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_clipboard_receipt_accounts_for_format_writes_and_synthesis_on_close() {
        for (formats, sequence) in [
            (vec![13], 19_u32),
            (vec![49_152, 49_153, 13], 21),
            (vec![49_154, 49_155, 49_156, 13], 22),
            (vec![49_154, 49_155, 49_156, 49_152, 49_153, 13], 24),
        ] {
            // EmptyClipboard, then one SetClipboardData per format.
            let written = WindowsWrite {
                sequence: Some(sequence),
                formats: formats.clone(),
            };
            for (synthesized, increments) in [(vec![], 0), (vec![1], 1), (vec![1, 7, 16], 3)] {
                let completed: Vec<_> = formats.iter().chain(&synthesized).copied().collect();
                let final_sequence = sequence + increments;
                assert_eq!(
                    written.completed_sequence(Some(final_sequence), &completed),
                    Some(final_sequence)
                );
                assert_eq!(written.completed_sequence(Some(final_sequence + 1), &completed), None);
                assert_eq!(written.completed_sequence(Some(final_sequence), &completed[1..]), None);
            }
        }
        let wrapping = WindowsWrite {
            sequence: Some(u32::MAX - 1),
            formats: vec![13],
        };
        assert_eq!(wrapping.completed_sequence(Some(1), &[13, 1, 7, 16]), Some(1));
        assert_eq!(wrapping.completed_sequence(None, &[13, 1]), None);
    }

    #[test]
    fn windows_clipboard_receipt_rejects_foreign_changes_even_when_the_owner_stays() {
        let written = WindowsWrite {
            sequence: Some(4),
            formats: vec![49_152, 49_153, 13],
        };
        let completed = [49_152, 49_153, 13, 1, 7, 16];
        assert_eq!(written.completed_sequence(Some(7), &completed), Some(7));
        // A NoClear overwrite of Unicode or synthesized ANSI text advances
        // the sequence without changing the set of formats or the owner.
        assert_eq!(written.completed_sequence(Some(8), &completed), None);
        assert_eq!(written.completed_sequence(Some(4), &completed), None);
        assert_eq!(written.completed_sequence(None, &completed), None);
        // A bonus foreign format must not be counted as Windows synthesis.
        assert_eq!(
            written.completed_sequence(Some(8), &[49_152, 49_153, 13, 1, 7, 16, 49_154]),
            None
        );
        // A removed representation cannot pass even with a matching count.
        assert_eq!(written.completed_sequence(Some(7), &[49_152, 13, 1, 7, 16]), None);
    }

    #[test]
    fn windows_clipboard_republish_requires_ownership_and_an_unchanged_write() {
        let written = WindowsWrite {
            sequence: Some(24),
            formats: vec![49_152, 49_153, 49_154, 13],
        };
        let mut current = WindowsWrite {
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

    // Exercises the native Windows clipboard with invented data in CI.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_clipboard_preserves_format_selection_and_unicode_payloads() -> Result<(), String> {
        use clipboard_win::{
            Clipboard,
            formats::{CF_TEXT, CF_UNICODETEXT},
            raw,
        };
        let _alone = ONE_CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // A session without a desktop, such as SSH, has no clipboard to test.
        // CI always has one, so a failure there still fails.
        if std::env::var_os("CI").is_none() && Clipboard::new_attempts(10).is_err() {
            eprintln!("skipped: this session has no clipboard");
            return Ok(());
        }
        // A stable native HWND for this clipboard-only test; no UI is shown.
        let owner = winsafe::HWND::GetDesktopWindow();
        let text = "Ŝynthetic 山田";
        let html = "<i>Ŝynthetic 山田</i>";
        let rtf = "{\\rtf1\\ansi\\uc1 {\\i \\u348?ynthetic \\u23665?\\u30000?}}";
        let sequence = write(
            owner.ptr() as usize,
            ClipboardContent {
                text,
                html: Some(html),
                rtf: Some(rtf),
            },
            true,
            || None,
            || {},
        )?;
        let sequence = sequence.ok_or("clipboard sequence")?;
        // The receipt must match the completed write, including any sequence
        // increments from synthesized formats on close. Do not assume a fixed
        // increment per copy or a fixed count of synthesized formats.
        assert_eq!(clipboard_win::seq_num().map(std::num::NonZeroU32::get), Some(sequence));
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
        assert_eq!(clipboard_win::seq_num().map(std::num::NonZeroU32::get), Some(sequence));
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
                WindowsWrite::capture()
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
        let next_sequence = write(
            owner.ptr() as usize,
            ClipboardContent {
                text: "[@Synthetic2026]",
                html: None,
                rtf: None,
            },
            false,
            || None,
            || {},
        )?;
        let next_sequence = next_sequence.ok_or("next clipboard sequence")?;
        assert_ne!(next_sequence, sequence);
        assert_eq!(
            clipboard_win::seq_num().map(std::num::NonZeroU32::get),
            Some(next_sequence)
        );
        let open = Clipboard::new_attempts(20).map_err(|_| "reopen clipboard")?;
        for format in [exclude, history, cloud, html_format, rtf_format] {
            assert!(!raw::is_format_avail(format));
        }
        let mut bytes = vec![];
        raw::get_string(&mut bytes).map_err(|_| "plain text")?;
        assert_eq!(bytes, b"[@Synthetic2026]");
        let written = WindowsWrite::capture();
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

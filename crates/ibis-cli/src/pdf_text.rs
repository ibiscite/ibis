//! The PDF extractor's child process: `ibis __extract-pdf`.
//!
//! The parent hands over an opened PDF as standard input and nothing else: no
//! path, no environment but `IBIS_PDFIUM`, no other handle. This process
//! lowers its own limits, reads each page's text and printed label with PDFium,
//! as the Reader does, and answers on standard output. A crash here only fails
//! this one file. The parent bounds the time, checks the answer again and
//! decides what may be cited.

use crate::render::{library, open};
use ibis_sources::pdf::{
    Answer, DETAIL_PAGES, DETAILS, Extracted, LABELS_ONLY, MAX_FILE_BYTES, MAX_PAGE_TEXT_BYTES, MAX_TEXT_BYTES,
    Refusal, Said, has_mark,
    read_details::{stated, truncated},
    render::RenderError,
};
use pdfium_render::prelude::*;
use std::ffi::OsString;
use std::io::{Read, Write};

/// Address space on Linux, a hard backstop behind the parent's memory
/// ceiling (`ibis_sources::pdf::MAX_MEMORY_BYTES`).
#[cfg(unix)]
const MAX_MEMORY_BYTES: u64 = 3 * 1024 * 1024 * 1024;
/// Processor seconds, a backstop behind the parent's ten-second deadline.
#[cfg(unix)]
const MAX_CPU_SECONDS: u64 = 20;

/// The most bytes of labels one file may give.
const MAX_LABEL_BYTES: usize = 1024 * 1024;

/// The child process itself: bounded first, then its input read and answered.
pub fn run_child(arguments: &[OsString]) -> u8 {
    let ask = match arguments {
        [] => Ask::Text,
        [flag] if flag == LABELS_ONLY => Ask::Labels,
        [flag] if flag == DETAILS => Ask::Details,
        _ => return 2,
    };
    #[cfg(unix)]
    if limit_resources().is_err() {
        return 1;
    }
    let mut bytes = Vec::new();
    let answer = match std::io::stdin().lock().take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes) {
        Err(_) => Answer::Refused(Refusal::Damaged),
        Ok(_) => read(&bytes, ask).unwrap_or_else(Answer::Refused),
    };
    let mut output = std::io::stdout().lock();
    match serde_json::to_writer(&mut output, &answer).and_then(|()| output.flush().map_err(serde_json::Error::io)) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Text,
    Labels,
    Details,
}

fn read(bytes: &[u8], ask: Ask) -> Result<Answer, Refusal> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    if !has_mark(bytes) {
        return Err(Refusal::NotPdf);
    }
    let pdfium = library()
        .and_then(|path| Pdfium::bind_to_library(path).ok())
        .map(Pdfium::new)
        .ok_or(Refusal::Unavailable)?;
    let document = open(&pdfium, bytes).map_err(|error| match error {
        RenderError::Password => Refusal::Locked,
        RenderError::TooLarge => Refusal::TooLarge,
        _ => Refusal::Damaged,
    })?;
    let count = u32::try_from(document.pages().len()).map_err(|_| Refusal::Damaged)?;
    // A page PDFium cannot read has no text and no label.
    let pages = document
        .pages()
        .as_range()
        .map(|index| document.pages().get(index).ok());
    if ask == Ask::Details {
        let text = pages
            .take(DETAIL_PAGES)
            .map(|page| truncated(page.as_ref().map(page_text).unwrap_or_default(), MAX_PAGE_TEXT_BYTES))
            .collect();
        let (info, xmp) = stated(bytes);
        return Ok(Answer::Details(Box::new(Said {
            pages: count,
            info,
            xmp,
            text,
        })));
    }
    let (mut text, mut labels) = (Vec::new(), Vec::new());
    let (mut text_bytes, mut label_bytes) = (0, 0);
    for page in pages {
        let label = page
            .as_ref()
            .and_then(|page| page.label())
            .filter(|label| !label.is_empty())
            .map(str::to_owned);
        // Labels alone need the words only to check a label against them.
        let words = page
            .as_ref()
            .filter(|_| ask == Ask::Text || label.is_some())
            .map(page_text)
            .unwrap_or_default();
        text_bytes += words.len();
        label_bytes += label.as_ref().map_or(0, String::len);
        if text_bytes > MAX_TEXT_BYTES || label_bytes > MAX_LABEL_BYTES {
            return Err(Refusal::TooLarge);
        }
        text.push(words);
        labels.push(label);
    }
    if ask == Ask::Text && !text.iter().any(|page| ibis_sources::reading::has_searchable_text(page)) {
        return Err(Refusal::NoText);
    }
    let labelled = labels.iter().any(Option::is_some)
        && !text
            .iter()
            .zip(&labels)
            .any(|(page, label)| label.as_deref().is_some_and(|label| contradicted(page, label)));
    Ok(Answer::Read(Extracted {
        pages: count,
        labels: labelled.then_some(labels),
        text: (ask == Ask::Text).then_some(text),
    }))
}

/// Whether the number printed alone at the top or bottom of a page is not its
/// `label`. A page without such a number says nothing.
fn contradicted(page: &str, label: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let roman = |text: &str| !text.is_empty() && text.bytes().all(|byte| b"ivxlcdmIVXLCDM".contains(&byte));
    let mut lines = page.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next();
    first
        .into_iter()
        .chain(lines.next_back())
        .any(|line| line != label && (digits(line) || roman(line) && roman(label)))
}

/// The page's characters in PDFium's order, one line per text line: the same
/// ones the Reader selects and quotes.
fn page_text(page: &PdfPage) -> String {
    page.text().map_or_else(
        |_| String::new(),
        |text| clean(text.chars().iter().filter_map(|character| character.unicode_char())),
    )
}

/// No control characters but line breaks and tabs: they would only grow the
/// answer and could never be shown. PDFium joins a word broken at a line's
/// end with a mark of its own, given back here as the hyphen the page shows.
fn clean(text: impl Iterator<Item = char>) -> String {
    let mut clean = String::new();
    for character in text {
        match character {
            '\u{2}' | '\u{fffe}' => clean.push_str("-\n"),
            '\u{fb00}' => clean.push_str("ff"),
            '\u{fb01}' => clean.push_str("fi"),
            '\u{fb02}' => clean.push_str("fl"),
            '\u{fb03}' => clean.push_str("ffi"),
            '\u{fb04}' => clean.push_str("ffl"),
            '\u{c}' => clean.push(' '),
            '\n' | '\t' => clean.push(character),
            other if other.is_control() => (),
            other => clean.push(other),
        }
    }
    clean.truncate(clean.trim_end().len());
    clean
}

/// Lower the child's own limits before parsing: no core dumps, processor
/// seconds and, on Linux, address space. The parent's deadline and memory
/// ceiling, the per-stream inflation cap and the file-size cap bound the rest
/// everywhere.
#[cfg(unix)]
pub(crate) fn limit_resources() -> nix::Result<()> {
    use nix::sys::resource::{Resource, getrlimit, setrlimit};
    let limits = [
        (Resource::RLIMIT_CPU, MAX_CPU_SECONDS),
        (Resource::RLIMIT_CORE, 0),
        (Resource::RLIMIT_AS, MAX_MEMORY_BYTES),
    ];
    // Darwin may reject a finite address-space limit, so only Linux sets it.
    let count = if cfg!(target_os = "linux") { 3 } else { 2 };
    for (resource, limit) in limits.into_iter().take(count) {
        let (soft, hard) = getrlimit(resource)?;
        let hard = hard.min(limit);
        setrlimit(resource, soft.min(hard), hard)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "pdf_text_tests.rs"]
mod tests;

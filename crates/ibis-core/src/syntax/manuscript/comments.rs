//! Check explicit Pandoc markers in comments. Source is never a writable
//! TextKind, and its strings, imports and URLs are not manuscript inputs.
use super::{Cited, Found, Manuscript, Places, ScanFinding, ScanProblem, TextKind, Work, marker};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Python,
    Rust,
}

impl Source {
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?;
        [Self::Python, Self::Rust]
            .into_iter()
            .find(|source| ext.eq_ignore_ascii_case(source.extension()))
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Python => "py",
            Self::Rust => "rs",
        }
    }
}

pub fn scan(source: Source, text: &str, stop: &dyn Fn() -> bool) -> Manuscript {
    let mut work = Work::new(text.len().max(marker::MAX_MARKER_BYTES), stop);
    let mut places = Places::new(text);
    let mut out = Manuscript::default();
    let mut at = 0;
    while let Some(offset) = work.find(&text[at..], |c| match source {
        Source::Python => matches!(c, '#' | '"' | '\''),
        Source::Rust => matches!(c, '/' | '"' | '\''),
    }) {
        at += offset;
        let rest = &text[at..];
        let (start, end) = if rest.starts_with('#') || rest.starts_with("//") {
            let start = at + if source == Source::Python { 1 } else { 2 };
            at = work
                .find(&text[start..], |c| c == '\n')
                .map_or(text.len(), |i| start + i);
            (start, at)
        } else if rest.starts_with("/*") {
            let start = at + 2;
            let Some(end) = super::block_comment(text, at, &mut work) else {
                break;
            };
            at = end;
            (start, if text[start..end].ends_with("*/") { end - 2 } else { end })
        } else {
            let next = match source {
                Source::Python => python_string(text, at, &mut work, 0),
                Source::Rust => rust_token(text, at, &mut work),
            };
            let Some(next) = next else {
                // Falling off the end of a literal leaves later comments unread.
                out.problems.push(ScanFinding {
                    place: places.at(at),
                    kind: ScanProblem::TooLong,
                });
                break;
            };
            at = next;
            continue;
        };

        // A damaged marker cannot swallow the following comment. Bare @names
        // are common documentation tags, so require brackets here.
        let comment = &text[start..end];
        if !comment.contains('[') {
            continue;
        }
        let mut bytes = comment.as_bytes().to_vec();
        // Matrix multiplication and Rust binding patterns are not citations.
        // Mask the operator without moving any subsequent citation offsets.
        for (idx, _) in comment.match_indices('@') {
            if comment[idx + 1..].starts_with(char::is_whitespace) {
                bytes[idx] = b' ';
            }
        }
        super::inline(comment, &mut bytes, &mut work);
        let body = super::into_text(bytes);
        for found in marker::read(&body, &mut work) {
            match found {
                Found::Marker(m) if m.narrative => continue,
                Found::Marker(m) => out.citations.push(Cited {
                    place: places.at(start + m.start),
                    end: Some(places.at(start + m.end)),
                    scan: false,
                    live: None,
                    narrative: false,
                    cites: m.cites,
                    quote: super::citation_quote(&body, m.start, m.end, TextKind::Markdown),
                    quote_unclear: false,
                }),
                Found::Problem(p) => out.problems.push(ScanFinding {
                    place: places.at(start + p.start),
                    kind: p.kind,
                }),
            }
        }
    }
    if work.check().is_err() && out.complete() {
        out.problems.push(ScanFinding {
            place: places.at(text.len()),
            kind: ScanProblem::TooLong,
        });
    }
    out
}

fn escaped(text: &str, slash: usize) -> usize {
    slash + 1 + text[slash + 1..].chars().next().map_or(0, char::len_utf8)
}

fn rust_token(text: &str, at: usize, work: &mut Work<'_>) -> Option<usize> {
    let rest = &text[at..];
    if rest.starts_with('/') {
        return Some(at + 1);
    }
    if let Some(after) = rest.strip_prefix('\'') {
        // A lifetime is not a string. Skip a single character only if closed.
        let end = if let Some(digits) = after.strip_prefix("\\u{") {
            // Rust allows at most six hexadecimal digits, with underscores.
            let len = digits
                .bytes()
                .take_while(|c| c.is_ascii_hexdigit() || *c == b'_')
                .count();
            at + 4 + len + usize::from(digits[len..].starts_with('}'))
        } else if after.starts_with("\\x")
            && after
                .as_bytes()
                .get(2..4)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        {
            at + 5
        } else if after.starts_with('\\') {
            escaped(text, at + 1)
        } else {
            at + 1 + after.chars().next().map_or(0, char::len_utf8)
        };
        return Some(if text[end..].starts_with('\'') { end + 1 } else { at + 1 });
    }
    // Raw, byte-raw and C-raw strings end with the opening hash count.
    let prefix = text[..at].trim_end_matches('#');
    let hashes = &text[prefix.len()..at];
    let raw = ["r", "br", "cr"].iter().any(|&mark| {
        prefix
            .strip_suffix(mark)
            .is_some_and(|before| !before.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
    });
    let mut i = at + 1;
    while let Some(offset) = work.find(&text[i..], |c| c == '"' || !raw && c == '\\') {
        i += offset;
        if text[i..].starts_with('\\') {
            i = escaped(text, i);
        } else if !raw || text[i + 1..].starts_with(hashes) {
            return Some(i + 1 + if raw { hashes.len() } else { 0 });
        } else {
            i += 1;
        }
    }
    None
}

fn python_string(text: &str, at: usize, work: &mut Work<'_>, depth: usize) -> Option<usize> {
    if depth >= 32 {
        return None;
    }
    let quote = text.as_bytes()[at];
    let width = if text.as_bytes()[at..].starts_with(&[quote; 3]) {
        3
    } else {
        1
    };
    let delimiter = &text[at..at + width];
    let before = &text[..at];
    let prefix = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let formatted = !prefix.ends_with(|c: char| c.is_alphanumeric() || c == '_')
        && ["f", "fr", "rf", "t", "tr", "rt"]
            .iter()
            .any(|s| before[prefix.len()..].eq_ignore_ascii_case(s));
    let mut i = at + width;
    // A replacement field may reuse the outer quotes. A '#' in its format
    // specifier (e.g. {n:#x}) is literal, not the start of a line comment.
    let mut braces = 0;
    let mut groups = 0usize;
    let mut format = false;
    while let Some(offset) = work.find(&text[i..], |c| {
        c == char::from(quote)
            || c == '\\'
            || formatted && matches!(c, '{' | '}' | '\'' | '"' | '#' | ':' | '(' | ')' | '[' | ']')
    }) {
        i += offset;
        let rest = &text[i..];
        if let Some(after) = rest.strip_prefix('\\') {
            i = if formatted && after.starts_with(['{', '}']) {
                i + 1
            } else {
                escaped(text, i)
            };
        } else if braces == 0 && rest.starts_with(delimiter) {
            return Some(i + width);
        } else if formatted && braces == 0 && rest.starts_with("{{") {
            i += 2;
        } else if formatted && rest.starts_with('{') {
            braces += 1;
            i += 1;
        } else if braces > 0 && rest.starts_with('}') {
            braces -= 1;
            if braces == 0 {
                format = false;
            }
            i += 1;
        } else if braces > 0 && !format && rest.starts_with(['[', '(']) {
            groups += 1;
            i += 1;
        } else if braces > 0 && !format && rest.starts_with([']', ')']) {
            groups = groups.saturating_sub(1);
            i += 1;
        } else if braces == 1 && groups == 0 && rest.starts_with(':') {
            format = true;
            i += 1;
        } else if braces > 0 && !format && rest.starts_with('#') {
            i = work.find(rest, |c| c == '\n').map_or(text.len(), |end| i + end);
        } else if braces > 0 && !format && rest.starts_with(['\'', '"']) {
            i = python_string(text, i, work, depth + 1)?;
        } else {
            i += 1;
        }
    }
    None
}

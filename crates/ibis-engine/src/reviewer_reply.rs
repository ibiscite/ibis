//! Check the quotations in a reply against a single local manuscript.
//! Lines always count source lines, including blank lines and Markdown markup.

use crate::{Cancellation, catalogue, chosen};
use ibis_core::contract::{EngineError, ErrorCode, Language, MAX_QUOTE_CHARS};
use ibis_sources::document::{Refusal, read_text};
use regex::Regex;
use serde::Serialize;
use std::{ops::Range, path::Path, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) const EXTENSIONS: &[&str] = &["txt", "md", "markdown", "qmd", "rmd"];

pub(crate) fn supported(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| EXTENSIONS.iter().any(|name| ext.eq_ignore_ascii_case(name)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct Lines {
    first: usize,
    last: usize,
}

impl Lines {
    fn label(self, language: Language) -> String {
        let first = self.first.to_string();
        if self.first == self.last {
            text(language, "home-place-line", &[("line", &first)])
        } else {
            text(
                language,
                "reply-lines",
                &[("first", &first), ("last", &self.last.to_string())],
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Current,
    Moved,
    Edited,
    Ambiguous,
    Missing,
}

#[derive(Debug, Serialize)]
pub(crate) struct Finding {
    reply_line: usize,
    quote: String,
    cited: Option<Lines>,
    status: Status,
    current: Option<Lines>,
    stale_lines: Option<bool>,
    pub(crate) replacement: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub(crate) findings: Vec<Finding>,
}

fn text(language: Language, id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text_in(language, id, None, args).unwrap_or_else(|| id.to_owned())
}

impl Report {
    pub fn settled(&self) -> bool {
        !self.findings.is_empty() && !self.findings.iter().any(Finding::needs_review)
    }

    pub(crate) fn summary(&self, language: Language) -> String {
        let key = if self.findings.is_empty() {
            "reply-empty"
        } else if self.settled() {
            "reply-current"
        } else {
            "reply-review"
        };
        text(language, key, &[])
    }

    pub fn display(&self, language: Language) -> String {
        let mut lines = vec![self.summary(language)];
        lines.extend(self.findings.iter().map(|row| row.display(language)));
        lines.join("\n")
    }
}

impl Finding {
    pub(crate) fn needs_review(&self) -> bool {
        self.status != Status::Current
    }

    pub(crate) fn display(&self, language: Language) -> String {
        let status = match self.status {
            Status::Current => "reply-unchanged",
            Status::Moved => "reply-moved",
            Status::Edited if self.stale_lines == Some(true) => "reply-edited-moved",
            Status::Edited => "reply-edited",
            Status::Ambiguous => "reply-ambiguous",
            Status::Missing => "reply-missing",
        };
        let mut row = text(language, "reply-location", &[("line", &self.reply_line.to_string())]);
        row.push_str(&format!(" · {}\n“{}”", text(language, status, &[]), self.quote));
        if let Some(cited) = self.cited {
            row.push_str(&format!(" ({})", cited.label(language)));
        }
        if let Some(replacement) = &self.replacement {
            row.push_str(&format!("\n→ {replacement}"));
        } else if self.status == Status::Current
            && self.cited.is_none()
            && let Some(lines) = self.current
        {
            row.push_str(&format!(" ({})", lines.label(language)));
        }
        row
    }
}

/// Neither file is a library. Do not follow references, load settings or open a network service.
pub fn compare(
    manuscript: &Path,
    reply: &Path,
    language: Language,
    cancel: &Cancellation,
) -> Result<Report, EngineError> {
    fn read(path: &Path, limit: u64, cancel: &Cancellation) -> Result<String, EngineError> {
        cancel.check()?;
        if !path.is_absolute() || !supported(path) {
            return Err(ErrorCode::BadInput.into());
        }
        let file = chosen::file(path)?;
        if !supported(&file) {
            return Err(ErrorCode::BadInput.into());
        }
        let stop = cancel.clone();
        let result = read_text(&file, limit, Arc::new(move || stop.is_cancelled()));
        cancel.check()?;
        let body = result.map_err(|why| match why {
            Refusal::TooLarge => ErrorCode::ResourceLimit,
            _ => ErrorCode::BadInput,
        })?;
        if body.chars().any(|c| c != '\r' && ibis_core::model::is_hidden(c)) {
            return Err(ErrorCode::BadInput.into());
        }
        Ok(body)
    }
    let paper = read(manuscript, 2 * 1024 * 1024, cancel)?;
    let letter = read(reply, 512 * 1024, cancel)?;
    check(&paper, &letter, language, cancel)
}

// Join soft wraps, keeping the byte at which each physical line starts.
// Blank lines and Markdown headings separate sentences even without a full stop.
fn manuscript(paper: &str) -> (String, Vec<usize>) {
    let mut body = String::new();
    let mut starts = Vec::new();
    let mut separate = false;
    for line in paper.lines() {
        let line = line.trim();
        let heading = line.starts_with('#');
        if !starts.is_empty() {
            body.push(if separate || heading || line.is_empty() {
                '\n'
            } else {
                ' '
            });
        }
        starts.push(body.len());
        body.push_str(&line.split_whitespace().collect::<Vec<_>>().join(" "));
        separate = heading || line.is_empty();
    }
    (body, starts)
}

// One changed, inserted or removed word in an otherwise intact sentence.
// Never use the old line number to break a tie between plausible revisions.
fn close(before: &[&str], after: &[&str]) -> bool {
    if before.len().max(after.len()) < 4 || before.len().abs_diff(after.len()) > 1 {
        return false;
    }
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    prefix + suffix >= before.len().max(after.len()) - 1
}

enum Match {
    Missing,
    Ambiguous,
    Unique { span: Range<usize>, edited: bool },
}

fn locate(body: &str, quote: &str, cancel: &Cancellation) -> Result<Match, EngineError> {
    // Count overlapping occurrences. A reported measurement such as 2.5 must
    // not verify a quote ending in "2." or starting with "5".
    let inside = |at: usize| {
        let (left, right) = body.split_at(at);
        left.ends_with(char::is_alphanumeric) && right.starts_with(char::is_alphanumeric)
            || left
                .strip_suffix(['.', ','])
                .is_some_and(|s| s.ends_with(char::is_numeric))
                && right.starts_with(char::is_numeric)
            || left.ends_with(char::is_numeric)
                && right
                    .strip_prefix(['.', ','])
                    .is_some_and(|s| s.starts_with(char::is_numeric))
    };
    let mut found = None;
    let mut from = 0;
    while let Some(offset) = body[from..].find(quote) {
        cancel.check()?;
        let start = from + offset;
        let end = start + quote.len();
        if !inside(start) && !inside(end) && found.replace(start..end).is_some() {
            return Ok(Match::Ambiguous);
        }
        from = start + quote.chars().next().map_or(1, char::len_utf8);
    }
    if let Some(span) = found {
        return Ok(Match::Unique { span, edited: false });
    }

    let wanted: Vec<_> = quote.unicode_words().collect();
    if wanted.len() >= 3 {
        for (at, piece) in body.split_sentence_bound_indices() {
            cancel.check()?;
            let sentence = piece.trim();
            if sentence.len() <= MAX_QUOTE_CHARS * 4 && close(&wanted, &sentence.unicode_words().collect::<Vec<_>>()) {
                let start = at + piece.len() - piece.trim_start().len();
                if found.replace(start..start + sentence.len()).is_some() {
                    return Ok(Match::Ambiguous);
                }
            }
        }
    }
    Ok(found.map_or(Match::Missing, |span| Match::Unique { span, edited: true }))
}

fn check(paper: &str, letter: &str, language: Language, cancel: &Cancellation) -> Result<Report, EngineError> {
    let (body, starts) = manuscript(paper);
    let line_at = |at: usize| starts.partition_point(|start| *start <= at);
    // A sentence may wrap across physical lines of the reply, but not across paragraphs.
    let quotes = Regex::new(r#""([^"\r\n]+(?:\r?\n[^"\r\n]+)*)"|“([^“”\r\n]+(?:\r?\n[^“”\r\n]+)*)”"#)
        .map_err(|_| ErrorCode::Internal)?;
    let reference =
        Regex::new(r"(?i)\b(?:lines?|ll?\.?)\s*([0-9]+)(?:\s*[-–—]\s*([0-9]+))?\b").map_err(|_| ErrorCode::Internal)?;
    let mut findings = Vec::new();
    let mut number = 1;
    let mut counted = 0;
    let mut quoted = quotes.captures_iter(letter).peekable();
    let mut previous = 0;
    while let Some(capture) = quoted.next() {
        cancel.check()?;
        let Some(words) = capture.get(1).or_else(|| capture.get(2)) else {
            continue;
        };
        let quote = words.as_str().split_whitespace().collect::<Vec<_>>().join(" ");
        if quote.is_empty() {
            continue;
        }
        // Bound the number of whole-paper searches. Never silently return a partial report.
        if findings.len() >= 128 || quote.chars().count() > MAX_QUOTE_CHARS {
            return Err(ErrorCode::ResourceLimit.into());
        }

        // Consume a trailing reference once, so two quotes on a line do not share it.
        number += letter[counted..words.start()].matches('\n').count();
        counted = words.start();
        let before = letter[previous..words.start()].rsplit('\n').next().unwrap_or_default();
        previous = words.end();
        let next = quoted.peek().and_then(|next| next.get(0));
        let after = letter[previous..next.map_or(letter.len(), |m| m.start())]
            .lines()
            .next()
            .unwrap_or_default();
        let cited = reference
            .captures_iter(before)
            .last()
            .or_else(|| {
                let m = reference.captures(after)?;
                let range = m.get(0)?;
                if next.is_some() && after[range.end()..].trim_start().starts_with(':') {
                    return None;
                }
                previous += range.end();
                Some(m)
            })
            .and_then(|m| {
                let first = m[1].parse().ok()?;
                let last = m.get(2).map_or(Some(first), |n| n.as_str().parse().ok())?;
                Some(Lines { first, last })
            });

        let mut current = None;
        let mut replacement = None;
        let mut stale_lines = None;
        let status = match locate(&body, &quote, cancel)? {
            Match::Missing => Status::Missing,
            Match::Ambiguous => Status::Ambiguous,
            Match::Unique { span, edited } => {
                let lines = Lines {
                    first: line_at(span.start),
                    last: line_at(span.end - 1),
                };
                current = Some(lines);
                stale_lines = cited.map(|old| old != lines);
                if edited || stale_lines == Some(true) {
                    replacement = Some(format!("“{}” ({})", &body[span], lines.label(language)));
                }
                if edited {
                    Status::Edited
                } else if stale_lines == Some(true) {
                    Status::Moved
                } else {
                    Status::Current
                }
            }
        };
        findings.push(Finding {
            reply_line: number,
            quote,
            cited,
            status,
            current,
            stale_lines,
            replacement,
        });
    }
    cancel.check()?;
    Ok(Report { findings })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(paper: &str, reply: &str) -> Vec<Finding> {
        check(paper, reply, Language::English, &Cancellation::default())
            .unwrap()
            .findings
    }

    #[test]
    fn unchanged_words_can_move_and_rewrap_onto_different_lines() {
        let paper = "# Invented study\r\n\r\nThe brass lanterns\r\n  lit the quay.";
        let reply = "Thank you.\nLines 2–3: “The brass lanterns lit\nthe quay.”";
        let found = rows(paper, reply);
        assert_eq!(found[0].reply_line, 2);
        assert_eq!(found[0].status, Status::Moved);
        assert_eq!(
            found[0].replacement.as_deref(),
            Some("“The brass lanterns lit the quay.” (Lines 3–4)")
        );
        let checked = rows(paper, found[0].replacement.as_deref().unwrap());
        assert_eq!(checked[0].status, Status::Current);
        assert_eq!(checked[0].stale_lines, Some(false));
    }

    #[test]
    fn edits_keep_the_actual_sentence_and_check_the_old_range_independently() {
        let paper = "We counted seven gulls. The birds did not\nreturn in June.";
        let reply = "\"We counted six gulls.\" (line 1) “The birds did return in June.” (lines 1-3)";
        let found = rows(paper, reply);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].status, Status::Edited);
        assert_eq!(found[0].stale_lines, Some(false));
        assert_eq!(
            found[0].replacement.as_deref(),
            Some("“We counted seven gulls.” (Line 1)")
        );
        assert_eq!(found[1].status, Status::Edited);
        assert_eq!(found[1].stale_lines, Some(true));
        assert_eq!(
            found[1].replacement.as_deref(),
            Some("“The birds did not return in June.” (Lines 1–2)")
        );
    }

    #[test]
    fn neither_old_line_numbers_nor_similar_wording_break_a_tie() {
        for paper in [
            "We counted six gulls.\nWe counted six gulls.",
            "We counted two gulls.\nWe counted seven gulls.",
        ] {
            let found = rows(paper, "Line 1: “We counted six gulls.”");
            assert_eq!(found[0].status, Status::Ambiguous);
            assert_eq!(found[0].current, None);
            assert_eq!(found[0].replacement, None);
        }
    }

    #[test]
    fn incomplete_reviews_never_report_a_clean_result() {
        let cancel = Cancellation::default();
        let repeated = "“The lamps lit the quay.”\n".repeat(129);
        assert_eq!(
            check("The lamps lit the quay.", &repeated, Language::English, &cancel)
                .unwrap_err()
                .code,
            ErrorCode::ResourceLimit
        );
        cancel.cancel();
        assert_eq!(
            check("", "", Language::English, &cancel).unwrap_err().code,
            ErrorCode::Cancelled
        );
    }

    #[test]
    fn an_unrelated_sentence_on_the_cited_line_is_not_a_replacement() {
        let found = rows("No boats remained in port.", "L. 1 “The cranes flew north.”");
        assert_eq!(found[0].status, Status::Missing);
        assert_eq!(found[0].stale_lines, None);
        assert_eq!(found[0].replacement, None);
        assert!(
            !check(
                "",
                "Line 1, no quoted text.",
                Language::English,
                &Cancellation::default()
            )
            .unwrap()
            .settled()
        );
    }
}

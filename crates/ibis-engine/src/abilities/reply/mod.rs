//! Check the quotations in a reply against a single local manuscript.
//! Lines always count source lines, including blank lines and Markdown markup.

use super::{Ability, Online, Reads, Run, Takes};
use crate::home::{Work, document};
use crate::{Cancellation, catalogue, chosen};
use ibis_core::contract::home::{HomeAction, HomeFinding, HomeFindingKind, HomeResult, HomeTarget};
use ibis_core::contract::{EngineError, ErrorCode, Language, MAX_QUOTE_CHARS};
use ibis_sources::document::{Refusal, read_text};
use regex::Regex;
use serde::Serialize;
use std::{ops::Range, path::Path, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub(super) static ABILITY: Ability = Ability {
    id: "reply",
    mode: Some("check --reply"),
    docs: "Compare double-quoted sentences and line references in a reviewer reply with the manuscript. Both must be local UTF-8 text or Markdown files. Skips citation checks.",
    help: include_str!("help.md"),
    after_help: Some("ibis check revision.md --reply response.txt"),
    reads: Reads::Nothing,
    takes: &[Takes::Document, Takes::SecondFile],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: None,
    run: Run::WithFile {
        extensions: &["txt", "md", "markdown", "qmd", "rmd"],
        local,
        run,
    },
};

fn local(
    manuscript: &Path,
    reply: &Path,
    language: Language,
    cancel: &Cancellation,
) -> Result<(serde_json::Value, String, bool), EngineError> {
    let report = compare(manuscript, reply, language, cancel)?;
    Ok((serde_json::json!(report), report.display(language), report.settled()))
}

fn run(work: &Work, manuscript: &Path, reply: &Path, cancel: &Cancellation) -> Result<HomeResult, String> {
    let words = work.words;
    let report = compare(manuscript, reply, words.0, cancel).map_err(|error| words.error(error))?;
    let file = reply.file_name().unwrap_or_default().to_string_lossy();
    let message = format!("{file} · {}", report.summary(words.0));
    let button = |label: &str, help: &str, target| HomeAction {
        label_id: label.to_owned(),
        label: words.get(label),
        help: words.get(help),
        target,
        line: None,
        batch: None,
    };
    let findings = report
        .findings
        .into_iter()
        .filter(Finding::needs_review)
        .map(|row| HomeFinding {
            kind: HomeFindingKind::Quote,
            text: row.display(words.0),
            location: None,
            place: None,
            action: row.replacement.map(|text| {
                button(
                    "reply-copy",
                    "reply-copy-help",
                    HomeTarget::CopyText {
                        text,
                        message: words.get("reply-copied"),
                    },
                )
            }),
        })
        .collect();
    let mut report = document::plain_report(message, findings);
    report.actions.push(button(
        "reply-reveal",
        "home-reveal-file-help",
        HomeTarget::Reveal {
            path: reply.to_string_lossy().into_owned(),
        },
    ));
    Ok(HomeResult::Report { report })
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
    UnverifiedLines,
    Moved,
    Edited,
    Ambiguous,
    Missing,
    /// A quotation mark that starts no quotation this check can read.
    Unread,
}

#[derive(Debug, Serialize)]
struct Finding {
    reply_line: usize,
    quote: String,
    cited: Option<Lines>,
    status: Status,
    current: Option<Lines>,
    stale_lines: Option<bool>,
    replacement: Option<String>,
}

#[derive(Debug, Serialize)]
struct Report {
    findings: Vec<Finding>,
}

fn text(language: Language, id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text_in(language, id, None, args).unwrap_or_else(|| id.to_owned())
}

impl Report {
    fn settled(&self) -> bool {
        !self.findings.is_empty() && !self.findings.iter().any(Finding::needs_review)
    }

    fn summary(&self, language: Language) -> String {
        let key = if self.findings.is_empty() {
            "reply-empty"
        } else if self.settled() {
            "reply-current"
        } else {
            "reply-review"
        };
        text(language, key, &[])
    }

    fn display(&self, language: Language) -> String {
        let mut lines = vec![self.summary(language)];
        lines.extend(self.findings.iter().map(|row| row.display(language)));
        lines.join("\n")
    }
}

impl Finding {
    fn needs_review(&self) -> bool {
        self.status != Status::Current
    }

    fn display(&self, language: Language) -> String {
        let status = match self.status {
            Status::Current => "reply-unchanged",
            Status::UnverifiedLines => "reply-lines-unverified",
            Status::Moved => "reply-moved",
            Status::Edited if self.stale_lines == Some(true) => "reply-edited-moved",
            Status::Edited => "reply-edited",
            Status::Ambiguous => "reply-ambiguous",
            Status::Missing => "reply-missing",
            Status::Unread => "reply-unread",
        };
        let mut row = text(language, "reply-location", &[("line", &self.reply_line.to_string())]);
        row.push_str(&format!(" · {}\n“{}”", text(language, status, &[]), self.quote));
        if let Some(cited) = self.cited {
            row.push_str(&format!(" ({})", cited.label(language)));
        }
        if let Some(replacement) = &self.replacement {
            row.push_str(&format!("\n→ {replacement}"));
        } else if self.status == Status::UnverifiedLines
            && let Some(lines) = self.current
        {
            row.push_str(&format!(" ({})", lines.label(language)));
        }
        row
    }
}

/// Neither file is a library. Do not follow references, load settings or open a network service.
fn compare(manuscript: &Path, reply: &Path, language: Language, cancel: &Cancellation) -> Result<Report, EngineError> {
    fn read(path: &Path, limit: u64, cancel: &Cancellation) -> Result<String, EngineError> {
        cancel.check()?;
        if !path.is_absolute() || !ABILITY.accepts_file(path) {
            return Err(ErrorCode::BadInput.into());
        }
        let file = chosen::file(path)?;
        if !ABILITY.accepts_file(&file) {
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
// Blank lines, headings and front matter delimiters separate prose even without a full stop.
fn manuscript(paper: &str) -> (String, Vec<usize>) {
    let mut body = String::new();
    let mut starts = Vec::new();
    let mut separate = false;
    for line in paper.lines() {
        let line = line.trim();
        let boundary = line.is_empty() || line.starts_with('#') || line == "---";
        if !starts.is_empty() {
            body.push(if separate || boundary { '\n' } else { ' ' });
        }
        starts.push(body.len());
        body.push_str(&line.split_whitespace().collect::<Vec<_>>().join(" "));
        separate = boundary;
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

fn adjacent_reference(reference: &Regex, before: &str, after: &str, has_next: bool) -> (Option<Lines>, usize) {
    let adjacent =
        |gap: &str| gap.matches('\n').count() <= 1 && gap.chars().all(|c| c.is_whitespace() || ":()[],-–—".contains(c));
    let mut consumed = 0;
    let prefix = reference
        .captures_iter(before)
        .last()
        .filter(|m| m.get(0).is_some_and(|found| adjacent(&before[found.end()..])));
    let found = prefix.or_else(|| {
        let m = reference.captures(after)?;
        let range = m.get(0)?;
        let rest = after[range.end()..].trim_start();
        if !adjacent(&after[..range.start()]) || (has_next && rest.starts_with(':')) {
            return None;
        }
        consumed = range.end();
        // Don't truncate a list of lines or an incomplete range to its first number.
        if rest
            .strip_prefix(',')
            .is_some_and(|s| s.trim_start().starts_with(|c: char| c.is_ascii_digit()))
            || rest.starts_with(['-', '–', '—'])
        {
            return None;
        }
        Some(m)
    });
    let lines = found.and_then(|m| {
        let index = [1, 3, 5].into_iter().find(|&i| m.get(i).is_some())?;
        let first = m[index].parse().ok()?;
        let last = m.get(index + 1).map_or(Some(first), |n| n.as_str().parse().ok())?;
        (first > 0 && first <= last).then_some(Lines { first, last })
    });
    (lines, consumed)
}

// Keep physical newlines intact so the cleaned text still points to the source.
// Strip paired word emphasis only, leaving underscores inside identifiers alone.
fn prose(text: &str) -> Result<String, EngineError> {
    let emphasis =
        Regex::new(r"(?m)(?:\*\*([^\s*](?:[^*\r\n]*[^\s*])?)\*\*|\*([^\s*](?:[^*\r\n]*[^\s*])?)\*|\b_([^_\r\n]+)_\b)")
            .map_err(|_| ErrorCode::Internal)?;
    let quotes = Regex::new(r"(?m)^[ \t]*>[ \t]?").map_err(|_| ErrorCode::Internal)?;
    let text = quotes.replace_all(text, "");
    Ok(emphasis.replace_all(&text, "$1$2$3").into_owned())
}

fn straight(text: &str) -> String {
    text.replace(['‘', '’'], "'")
}

/// Each line with a quotation mark outside the quotations found: one left open, around
/// nothing, single, or another language's. Nothing was compared there, so nobody may think it was.
fn unread(letter: &str, quotes: &Regex) -> Result<Vec<Finding>, EngineError> {
    const MARKS: [char; 13] = ['"', '“', '”', '„', '«', '»', '「', '『', '《', '‘', '‚', '‹', '›'];
    // Straight ones only as a pair around words, since they are apostrophes too: after
    // other punctuation, an s alone is a possessive, as in `et al.'s`.
    let single = Regex::new(concat!(
        r"(?:(?:^|[\s(\[])'[^\s']|\p{P}'(?:[^\s's]|s[^\s']))",
        r"(?:.*[^\s'])?'(?:$|[\s.,;:!?)\]])"
    ))
    .map_err(|_| ErrorCode::Internal)?;
    let mut outside = letter.as_bytes().to_vec();
    let empty = |words: &str| words.chars().all(|c| c.is_whitespace() || MARKS.contains(&c));
    for found in quotes.find_iter(letter).filter(|found| !empty(found.as_str())) {
        for byte in &mut outside[found.range()] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    Ok(String::from_utf8_lossy(&outside)
        .split('\n')
        .zip(letter.split('\n'))
        .enumerate()
        .filter(|(_, (outside, _))| outside.contains(MARKS) || single.is_match(outside))
        .map(|(index, (_, line))| Finding {
            reply_line: index + 1,
            quote: line.trim().chars().take(MAX_QUOTE_CHARS).collect(),
            cited: None,
            status: Status::Unread,
            current: None,
            stale_lines: None,
            replacement: None,
        })
        .take(128)
        .collect())
}

fn check(paper: &str, letter: &str, language: Language, cancel: &Cancellation) -> Result<Report, EngineError> {
    let (body, starts) = manuscript(&straight(&prose(paper)?));
    let marked = prose(letter)?;
    let letter = straight(&marked);
    let line_at = |at: usize| starts.partition_point(|start| *start <= at);
    // A sentence may wrap across physical lines of the reply, but not across paragraphs.
    let quotes = Regex::new(r#""([^"\r\n]+(?:\r?\n[^"\r\n]+)*)"|“([^“”\r\n]+(?:\r?\n[^“”\r\n]+)*)”"#)
        .map_err(|_| ErrorCode::Internal)?;
    // Recognize the line labels copied by every interface language. Do not
    // take a year or measurement without a line label as a reference.
    let reference = Regex::new(concat!(
        r"(?i)(?:\b(?:(?:lines?|líneas?|السطر|الأسطر)[ \t]*|ll?(?:\.[ \t]*|[ \t]+))([0-9]+)(?:[ \t]*(?:[-–—]|to|and)[ \t]*([0-9]+))?\b",
        r"|第\s*([0-9]+)(?:\s*[-–—]\s*([0-9]+))?\s*行",
        r"|([0-9]+)(?:\s*[-–—]\s*([0-9]+))?\s*行目)"
    ))
    .map_err(|_| ErrorCode::Internal)?;
    let mut findings = unread(&marked, &quotes)?;
    let mut number = 1;
    let mut counted = 0;
    let mut quoted = quotes.captures_iter(&letter).peekable();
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
        let Some(whole) = capture.get(0) else { continue };
        let next = quoted.peek().and_then(|next| next.get(0));
        let (cited, consumed) = adjacent_reference(
            &reference,
            &letter[previous..whole.start()],
            &letter[whole.end()..next.map_or(letter.len(), |m| m.start())],
            next.is_some(),
        );
        previous = whole.end() + consumed;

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
                if (edited || stale_lines == Some(true)) && !body[span.clone()].contains(['"', '“', '”']) {
                    replacement = Some(format!(
                        "“{}” ({})",
                        &body[span],
                        catalogue::unmarked(&lines.label(language))
                    ));
                }
                if edited {
                    Status::Edited
                } else if stale_lines == Some(true) {
                    Status::Moved
                } else if cited.is_none() {
                    Status::UnverifiedLines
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
    findings.sort_by_key(|row| row.reply_line);
    Ok(Report { findings })
}

#[cfg(test)]
mod tests;

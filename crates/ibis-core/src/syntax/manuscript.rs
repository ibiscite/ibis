//! What a plain-text manuscript cites: Markdown and Quarto,
//! LaTeX and Typst, read in place by the same bounded readers as pasted text.
//!
//! Each reader first blanks what is not prose (front matter, code, comments,
//! verbatim), keeping every byte offset, then reads citations from what is
//! left. One work allowance covers the whole text: a pathological text stops
//! with a [`ScanProblem::TooLong`] problem and is reported as read only
//! in part, never as a clean check.

use super::marker::{self, Found};
use super::read::{group, pandoc_key_start, typst};
use crate::contract::{
    Cite, Cited, LeftMark, Locator, LocatorTerm, MAX_QUOTE_CHARS, Manuscript, Place, ScanFinding, ScanProblem, TextKind,
};
use crate::locator;
use crate::scan::Work;
use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

pub mod comments;

/// Read `text` as `kind`. `stop` is polled as the allowance is spent.
pub fn scan(kind: TextKind, text: &str, stop: &dyn Fn() -> bool) -> Manuscript {
    read(kind, text, stop, &mut Default::default()).0
}

/// A key written with escapes has no literal range to replace.
pub struct Key {
    pub value: String,
    pub range: Option<Range<usize>>,
    /// The line its citation starts on. The key can stand on a later one.
    pub citation_line: usize,
    wiki: bool,
}

#[derive(Default)]
pub struct Keys {
    pub cited: Vec<Key>,
    labels: HashSet<String>,
}

/// All keys in citation order, including those we cannot edit.
pub fn keys(kind: TextKind, text: &str, stop: &dyn Fn() -> bool) -> Option<Keys> {
    let mut keys = Keys::default();
    let (scan, ranges) = read(kind, text, stop, &mut keys.labels);
    if !scan.complete() || scan.citations.iter().map(|c| c.cites.len()).sum::<usize>() != ranges.len() {
        return None;
    }
    let values = scan.citations.into_iter().flat_map(|citation| {
        let line = citation.place.line;
        citation.cites.into_iter().map(move |cite| (cite, line))
    });
    keys.cited = values
        .zip(ranges)
        .map(|((cite, citation_line), place)| Key {
            value: cite.key,
            range: place.range,
            citation_line,
            wiki: place.wiki,
        })
        .collect();
    Some(keys)
}

#[derive(Default)]
struct Written {
    range: Option<Range<usize>>,
    wiki: bool,
}

/// What to replace around a cited key, keeping the surrounding citation intact.
pub fn replacement(kind: TextKind, text: &str, keys: &Keys, old: &Key, key: &str) -> Option<(Range<usize>, String)> {
    let mut range = old.range.clone()?;
    if !super::valid_key(key, kind == TextKind::Latex) || kind == TextKind::Quarto && cross_reference(key) {
        return None;
    }
    if old.wiki {
        return super::escape::key_fits(super::Escaping::WikiLink, key).then(|| (range, key.to_owned()));
    }
    let before = &text[..range.start];
    let after = &text[range.end..];
    let written = match kind {
        TextKind::Markdown | TextKind::Quarto if !before.ends_with("@{") => super::escape::pandoc_key(key),
        TextKind::Typst if before.ends_with('@') && key.chars().all(label_char) && !key.ends_with([':', '.']) => {
            if keys.labels.contains(key) {
                return None;
            }
            key.to_owned()
        }
        TextKind::Typst if !super::escape::typst_simple_label(key) => {
            let quoted = super::render::quoted(key);
            if before.ends_with('@') && after.starts_with('[') {
                let end = after[1..].find([']', '[', '@', '#', '\\', '/', '*', '"', '\'', '$', '`', '\n', '\r'])? + 2;
                if !after[..end].ends_with(']') {
                    return None;
                }
                range.start -= 1;
                range.end += end;
                format!("#cite(label({quoted}), supplement: {})", &after[..end])
            } else if before.ends_with('@') {
                range.start -= 1;
                format!("#cite(label({quoted}))")
            } else if before.ends_with('<') && after.starts_with('>') {
                range.start -= 1;
                range.end += 1;
                format!("label({quoted})")
            } else if before.ends_with('"') && after.starts_with('"') {
                range.start -= 1;
                range.end += 1;
                quoted
            } else {
                return None;
            }
        }
        _ => key.to_owned(),
    };
    Some((range, written))
}

/// A citation longer than this is not searched for its page.
const MAX_PAGE_CITATION: usize = 4096;
/// Places in one citation that could be its page: more is too tangled to edit.
const MAX_PAGE_PLACES: usize = 16;

/// The page or range to write in a citation.
pub struct NewPages<'a> {
    pub first: &'a str,
    /// The last page of a range.
    pub last: Option<&'a str>,
}

const DASHES: [char; 3] = ['-', '\u{2013}', '\u{2014}'];

/// The page, or the first and last of the range, a locator names, when `pages`
/// can take its place: a range only for one as long.
pub fn cited_pages<'a>(value: &'a str, pages: &NewPages<'_>) -> Option<(&'a str, Option<&'a str>)> {
    // `12f` and `12ff` are open ranges, not a page's name.
    let word = |value: &str| {
        !value.is_empty()
            && value.chars().all(|c| c.is_ascii_alphanumeric())
            && !value
                .trim_end_matches('f')
                .ends_with(|c: char| value.ends_with('f') && c.is_ascii_digit())
    };
    // `A-3` is one page; its hyphen is not a range's.
    if word(value) || locator::prefixed_page(value) {
        return Some((value, None));
    }
    let (first, last) = locator::prefixed_range(value).or_else(|| {
        let (first, last) = value.split_once(DASHES)?;
        Some((first.trim(), last.trim_start_matches(DASHES).trim()))
    })?;
    // A quotation may cover only part of the range the author cited.
    (page_span(first, last)? == page_span(pages.first, pages.last?)?).then_some((first, Some(last)))
}

/// What to replace in `text`, one whole citation, to change the pages of its
/// only reference, and the locator it then reads as. Each place that could be
/// the page is tried and read again: only a change of the locator and nothing
/// else counts, and only when a single place gives it.
pub fn page_replacement(
    kind: TextKind,
    text: &str,
    cited: &Cited,
    pages: &NewPages<'_>,
    stop: &dyn Fn() -> bool,
) -> Option<(Range<usize>, String, Locator)> {
    if text.len() > MAX_PAGE_CITATION || !alone(&scan(kind, text, stop), &cited.cites, cited.narrative) {
        return None;
    }
    let [cite] = cited.cites.as_slice() else { return None };
    let old = cite.locator.as_ref().filter(|old| old.term == LocatorTerm::Page)?;
    let (first, last) = cited_pages(&old.value, pages)?;
    let mut found = None;
    for (tried, (at, _)) in text.match_indices(first).enumerate() {
        if tried == MAX_PAGE_PLACES {
            return None;
        }
        let mut end = at + first.len();
        if text[..at].ends_with(char::is_alphanumeric) {
            continue;
        }
        let written = match (last, pages.last) {
            (None, None) => pages.first.to_owned(),
            (None, Some(new)) => {
                let dash = if kind == TextKind::Latex { "--" } else { "-" };
                format!("{}{dash}{new}", pages.first)
            }
            // A range says that several pages are meant. One page cannot stand for it.
            (Some(_), None) => return None,
            (Some(last), Some(new)) => {
                let rest = &text[end..];
                let between = rest.len()
                    - rest
                        .trim_start_matches(|c: char| c.is_whitespace() || DASHES.contains(&c))
                        .len();
                if !rest[..between].contains(DASHES) || !rest[between..].starts_with(last) {
                    continue;
                }
                end += between + last.len();
                format!("{}{}{new}", pages.first, &rest[..between])
            }
        };
        if text[end..].starts_with(char::is_alphanumeric) {
            continue;
        }
        let read = scan(kind, &format!("{}{written}{}", &text[..at], &text[end..]), stop);
        let Some(locator) = read
            .citations
            .first()
            .and_then(|cited| cited.cites.first()?.locator.clone())
            .filter(|new| new.term == LocatorTerm::Page && same_pages(&new.value, pages))
        else {
            continue;
        };
        let wanted = Cite {
            locator: Some(locator.clone()),
            ..cite.clone()
        };
        if !alone(&read, std::slice::from_ref(&wanted), cited.narrative) {
            continue;
        }
        if found.replace((at..end, written, locator)).is_some() {
            return None;
        }
    }
    found
}

/// Distance between two pages in one numbering system. A shortened end
/// keeps the leading digits of the start: 386–7 ends at 387.
fn page_span(first: &str, last: &str) -> Option<u64> {
    let (start, end) = if first.bytes().chain(last.bytes()).all(|b| b.is_ascii_digit()) {
        let expanded;
        let last = if !last.is_empty() && last.len() < first.len() {
            expanded = format!("{}{last}", &first[..first.len() - last.len()]);
            &expanded
        } else {
            last
        };
        (first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)
    } else {
        let roman = |page: &str| {
            if page.bytes().any(|b| b.is_ascii_lowercase()) && page.bytes().any(|b| b.is_ascii_uppercase()) {
                return None;
            }
            locator::roman(page)
        };
        (roman(first)?, roman(last)?)
    };
    end.checked_sub(start).filter(|span| *span > 0)
}

fn alone(read: &Manuscript, cites: &[Cite], narrative: bool) -> bool {
    read.problems.is_empty()
        && matches!(read.citations.as_slice(), [only] if only.cites == cites && only.narrative == narrative)
}

/// Whether a locator is these pages and no others, however its dash is written.
fn same_pages(value: &str, pages: &NewPages<'_>) -> bool {
    let Some(last) = pages.last else {
        return value == pages.first;
    };
    value
        .strip_prefix(pages.first)
        .and_then(|rest| rest.strip_suffix(last))
        .is_some_and(|dash| {
            dash.contains(['-', '\u{2013}', '\u{2014}'])
                && dash
                    .chars()
                    .all(|c| c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '\u{2014}'))
        })
}

/// `text` with its comments blanked and all else left, code and what only looks
/// like code too. None when a limit stopped it.
pub fn uncommented(kind: TextKind, text: &str, stop: &dyn Fn() -> bool) -> Option<String> {
    let mut work = Work::new(text.len().max(marker::MAX_MARKER_BYTES), stop);
    let (masked, openers): (_, &[(&str, &str)]) = match kind {
        TextKind::Markdown | TextKind::Quarto => (mask_markdown(text, &mut work)?.0, &[("<!--", "-->")]),
        TextKind::Latex => (Tex::read(text, &mut work)?.text, &[("%", "\n")]),
        TextKind::Typst => (lex_typst(text, &mut work)?.masked, &[("//", "\n"), ("/*", "*/")]),
    };
    let mut bytes = text.as_bytes().to_vec();
    let mut at = 0;
    while at < text.len() {
        let opener = openers
            .iter()
            .find(|(open, _)| text.as_bytes()[at..].starts_with(open.as_bytes()));
        let Some((_, close)) = opener.filter(|_| masked.as_bytes()[at] == b' ') else {
            at += 1;
            continue;
        };
        let end = text[at..].find(close).map_or(text.len(), |end| at + end);
        // Up to what the reader left: this can stand in an address.
        let left = |i: &usize| masked.as_bytes()[*i] == bytes[*i] && !bytes[*i].is_ascii_whitespace();
        let mut end = (at..end).find(left).unwrap_or(end);
        while !text.is_char_boundary(end) {
            end += 1;
        }
        blank(&mut bytes, at..end);
        at = end.max(at + 1);
    }
    work.check().ok()?;
    Some(into_text(bytes))
}

fn read(
    kind: TextKind,
    text: &str,
    stop: &dyn Fn() -> bool,
    labels: &mut HashSet<String>,
) -> (Manuscript, Vec<Written>) {
    let mut work = Work::new(text.len().max(marker::MAX_MARKER_BYTES), stop);
    let mut places = Places::new(text);
    let mut out = Manuscript::default();
    let mut keys = Vec::new();
    match kind {
        TextKind::Markdown | TextKind::Quarto => {
            if let Some((masked, everything)) = mask_markdown(text, &mut work) {
                out.cites_everything = everything;
                markdown(kind, &masked, &mut work, &mut places, &mut out, &mut keys);
                left_marks(&masked, &[], &mut work, &mut out);
            }
        }
        TextKind::Latex => {
            if let Some(tex) = Tex::read(text, &mut work) {
                latex(&tex, &mut work, &mut places, &mut out, &mut keys);
                left_marks(&tex.text, &[], &mut work, &mut out);
            }
        }
        TextKind::Typst => typst_text(text, &mut work, &mut places, &mut out, &mut keys, labels),
    }
    if work.check().is_err() && out.complete() {
        out.problems.push(ScanFinding {
            place: places.at(text.len()),
            kind: ScanProblem::TooLong,
        });
    }
    (out, keys)
}

/// The citation of one line that the cursor stands in, and where it is. At its edge
/// the cursor is beside it.
pub fn around(kind: TextKind, line: &str, cursor: usize) -> Option<(Range<usize>, Cited)> {
    let scan = scan(kind, line, &|| false);
    let mut places = Places::new(line);
    scan.citations.into_iter().find_map(|cited| {
        let range = places.offset(cited.place)?..places.offset(cited.end?)?;
        (range.start < cursor && cursor < range.end).then_some((range, cited))
    })
}

/// A mark's words are a search, never a paragraph.
const MAX_MARK_BYTES: usize = 1024;

/// The bytes of the `[cite: words]` mark `text` starts with, and its words.
/// One with an `@` is a citation of its own.
fn left_mark(text: &str) -> Option<(usize, &str)> {
    let words = text
        .get(..6)
        .filter(|start| start.eq_ignore_ascii_case("[cite:"))
        .map(|_| &text[6..])?;
    let end = words.find(['[', ']', '\n', '\r', '@'])?;
    (words[end..].starts_with(']') && end <= MAX_MARK_BYTES).then(|| (6 + end + 1, words[..end].trim()))
}

/// The mark at `place` of `text`, as the scan of the same text gave it.
pub fn left_mark_at(text: &str, place: Place) -> Option<(Range<usize>, &str)> {
    let start = Places::new(text).offset(place)?;
    let (length, words) = left_mark(&text[start..])?;
    Some((start..start + length, words))
}

/// The marks in a line of plain text, such as a paragraph of a Writer document.
pub fn left_marks_in(line: &str) -> Vec<(Range<usize>, &str)> {
    let mut found: Vec<(Range<usize>, &str)> = Vec::new();
    for (start, _) in line.match_indices('[') {
        if let Some((length, words)) = left_mark(&line[start..]) {
            found.push((start..start + length, words));
        }
    }
    found
}

/// The marks in `masked`, outside `code`.
fn left_marks(masked: &str, code: &[Range<usize>], work: &mut Work<'_>, out: &mut Manuscript) {
    let mut places = Places::new(masked);
    let mut code = Ranges { ranges: code, next: 0 };
    let mut at = 0;
    while let Some(offset) = work.find(&masked[at..], |c| c == '[') {
        let start = at + offset;
        at = start + 1;
        // `\[cite: x]` is written to stay as it is.
        if masked[..start].ends_with('\\') || code.contains(start) {
            continue;
        }
        if let Some((length, words)) = left_mark(&masked[start..]) {
            out.marks.push(LeftMark {
                place: places.at(start),
                words: words.to_owned(),
            });
            at = start + length;
        }
    }
}

/// Byte offsets to lines and characters and back, for places given in order.
pub struct Places<'a> {
    text: &'a str,
    line: usize,
    offset: usize,
    column: usize,
}

impl<'a> Places<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            line: 1,
            offset: 0,
            column: 1,
        }
    }

    /// Offsets must not go backwards; a later one is never cheaper to find.
    fn at(&mut self, offset: usize) -> Place {
        let offset = offset.min(self.text.len());
        if offset < self.offset {
            *self = Self::new(self.text);
        }
        for c in self.text[self.offset..offset].chars() {
            self.step(c);
        }
        Place {
            aside: false,
            line: self.line,
            column: self.column,
        }
    }

    /// The byte offset of a place this text has.
    pub fn offset(&mut self, place: Place) -> Option<usize> {
        let wanted = (place.line, place.column);
        if wanted < (self.line, self.column) {
            *self = Self::new(self.text);
        }
        for c in self.text[self.offset..].chars() {
            if (self.line, self.column) >= wanted {
                break;
            }
            self.step(c);
        }
        (!place.aside && (self.line, self.column) == wanted).then_some(self.offset)
    }

    fn step(&mut self, c: char) {
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        self.offset += c.len_utf8();
    }
}

/// Blank `range` of `bytes`, keeping line breaks. Every byte of a character
/// becomes a space, so offsets and character boundaries are kept.
fn blank(bytes: &mut [u8], range: Range<usize>) {
    for byte in &mut bytes[range] {
        if *byte != b'\n' && *byte != b'\r' {
            *byte = b' ';
        }
    }
}

fn into_text(bytes: Vec<u8>) -> String {
    // Only whole characters were replaced by ASCII spaces.
    String::from_utf8(bytes).unwrap_or_default()
}

/// Lines with their byte offsets, each without its line break.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |line| {
        let start = at;
        at += line.len();
        (start, line.trim_end_matches(['\n', '\r']))
    })
}

// ---- Markdown and Quarto ----

/// Quarto reserves these prefixes for cross-references such as `@fig-map`.
const CROSS_REFERENCES: [&str; 20] = [
    "fig", "tbl", "lst", "tip", "nte", "wrn", "imp", "cau", "thm", "lem", "cor", "prp", "cnj", "def", "exm", "exr",
    "sol", "rem", "eq", "sec",
];

pub fn cross_reference(key: &str) -> bool {
    key.split_once('-').is_some_and(|(head, tail)| {
        !tail.is_empty()
            && CROSS_REFERENCES
                .iter()
                .any(|prefix| head.eq_ignore_ascii_case(prefix) && head[1..] == prefix[1..])
    })
}

fn push_unread(out: &mut Manuscript, raw: Option<&str>, latex: bool) {
    let Some(raw) = raw else {
        out.unresolved_includes = true;
        return;
    };
    let path = raw.trim();
    if path.is_empty()
        || path.len() > 1024
        || path.chars().any(char::is_control)
        || (latex && path.contains('\\'))
        || path
            .as_bytes()
            .windows(2)
            .any(|pair| matches!(pair, [b'#', b'1'..=b'9']))
    {
        out.unresolved_includes = true;
        return;
    }
    if !out.unread_files.iter().any(|existing| existing == path) {
        out.unread_files.push(path.to_owned());
    }
}

/// Blanks the front matter `text` starts with up to `end`, except the values
/// that Pandoc prints and may cite in, and says whether `nocite` names `@*`.
fn mask_front(text: &str, end: usize, bytes: &mut [u8]) -> bool {
    let mut field = "";
    let mut everything = false;
    for (start, line) in lines(&text[..end]) {
        let stop = start + line.len();
        let mut from = start;
        if !line.starts_with([' ', '\t', '-']) && !line.trim().is_empty() {
            field = line.split_once(':').map_or("", |(name, _)| name.trim());
            from = (start + line.find(':').map_or(line.len(), |colon| colon + 1)).min(stop);
        }
        if !matches!(field, "nocite" | "title" | "subtitle" | "abstract") || line.trim_end() == "---" {
            blank(bytes, start..stop);
            continue;
        }
        blank(bytes, start..from);
        let value = text[from..stop].trim();
        everything |= field == "nocite" && value.contains("@*");
        // The brackets of a list, which are no citation's.
        if value.starts_with("[\"") || value.starts_with("['") {
            for at in [text[from..stop].find('['), text[from..stop].rfind(']')]
                .into_iter()
                .flatten()
            {
                blank(bytes, from + at..from + at + 1);
            }
        }
    }
    everything
}

// Columns inside quotes, with one content column per open list item.
// Blank lines end a paragraph but keep the surrounding list.
#[derive(Default)]
struct Blocks {
    items: Vec<(usize, usize)>,
    quotes: usize,
    paragraph: bool,
}

fn indentation(mut text: &str, mut column: usize) -> (&str, usize) {
    while text.starts_with([' ', '\t']) {
        column += if text.starts_with(' ') { 1 } else { 4 - column % 4 };
        text = &text[1..];
    }
    (text, column)
}

impl Blocks {
    fn content<'a>(&mut self, mut line: &'a str, fenced: bool) -> (usize, &'a str) {
        let (mut depth, mut column) = (0, 0);
        loop {
            (line, column) = indentation(line, column);
            if line.is_empty() {
                self.quotes = depth;
                return (0, line);
            }
            // Inside a fence, any further quote markers are literal code.
            let quote = line.starts_with('>') && (!fenced || depth < self.quotes);
            while self
                .items
                .last()
                .is_some_and(|&(level, at)| if level > depth { !quote } else { at > column })
            {
                self.items.pop();
                self.paragraph = false;
            }
            let base = self.items.last().map_or(0, |&(_, at)| at);
            let indent = column.saturating_sub(base);
            if quote && indent < 4 {
                depth += 1;
                line = line[1..].strip_prefix(' ').unwrap_or(&line[1..]);
                column = column.min(base);
                continue;
            }
            if self.quotes != depth {
                self.quotes = depth;
                self.paragraph = false;
            }
            let digits = line.bytes().take(9).take_while(u8::is_ascii_digit).count();
            let marker = matches!(line.as_bytes().get(digits), Some(b'-' | b'*' | b'+') if digits == 0)
                || matches!(line.as_bytes().get(digits), Some(b'.' | b')') if digits > 0);
            if fenced || indent >= 4 || !marker || !line[digits + 1..].starts_with([' ', '\t']) {
                return (indent, line);
            }
            column += digits + 1;
            line = &line[digits + 1..];
            let marker_end = column;
            (line, column) = indentation(line, column);
            let content = if column - marker_end > 4 {
                marker_end + 1
            } else {
                column
            };
            self.items.push((depth, content));
            self.paragraph = false;
        }
    }
}

fn mask_markdown(text: &str, work: &mut Work<'_>) -> Option<(String, bool)> {
    let mut everything = false;
    let mut bytes = text.as_bytes().to_vec();
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut blocks = Blocks::default();
    // Unclosed front matter is a rule and text, as Pandoc reads it.
    let mut front = text.starts_with("---\n") || text.starts_with("---\r\n");
    for (start, line) in lines(text) {
        if !work.spend(line.len() + 1) {
            return None;
        }
        let end = start + line.len();
        if front {
            if start > 0 && matches!(line.trim_end(), "---" | "...") {
                everything = mask_front(text, end, &mut bytes);
                front = false;
            }
            continue;
        }
        let depth = blocks.quotes;
        let (mut indent, mut trimmed) = blocks.content(line, fence.is_some());
        if let Some((_, _, from)) = fence
            && blocks.quotes < depth
        {
            // The quote ended before this line, which can start a new block.
            blank(&mut bytes, from..start);
            fence = None;
            (indent, trimmed) = blocks.content(line, false);
        }
        let run = |mark: u8| trimmed.bytes().take_while(|&b| b == mark).count();
        if fence.is_none() {
            if !blocks.paragraph && indent >= 4 {
                blank(&mut bytes, start..end);
                continue;
            }
            let hashes = run(b'#');
            let heading = (1..=6).contains(&hashes)
                && (trimmed.len() == hashes || trimmed[hashes..].starts_with([' ', '\t']))
                || trimmed.trim_end().trim_end_matches(['-', '=']).is_empty();
            blocks.paragraph = !trimmed.is_empty() && !heading;
        }
        match fence {
            Some((mark, length, from)) => {
                if indent < 4 && run(mark) >= length && trimmed[run(mark)..].trim().is_empty() {
                    blank(&mut bytes, from..end);
                    fence = None;
                    blocks.paragraph = false;
                }
            }
            None if indent < 4 => {
                for mark in *b"`~" {
                    let length = run(mark);
                    if length >= 3 && !(mark == b'`' && trimmed[length..].contains('`')) {
                        fence = Some((mark, length, start));
                    }
                }
            }
            None => {}
        }
    }
    if let Some((_, _, from)) = fence {
        let len = bytes.len();
        blank(&mut bytes, from..len);
    }
    let text = into_text(bytes);
    let mut bytes = text.as_bytes().to_vec();
    inline(&text, &mut bytes, work);
    work.check().ok()?;
    Some((into_text(bytes), everything))
}

/// One left-to-right pass over what fenced blocks left: an HTML comment or a
/// `` `code` `` span, whichever opens first, so neither hides the other. A
/// span is a run of backticks closed by a run of the same length within its
/// paragraph; a length that found no closer there is not looked for again.
fn inline(text: &str, bytes: &mut [u8], work: &mut Work<'_>) {
    let ends: Vec<usize> = paragraphs(text)
        .into_iter()
        .map(|(start, block)| start + block.len())
        .collect();
    let mut unclosed: (usize, std::collections::HashSet<usize>) = (usize::MAX, Default::default());
    let mut at = 0;
    while let Some(offset) = work.find(&text[at..], |c| c == '`' || c == '<') {
        let from = at + offset;
        if text[from..].starts_with("<!--") {
            let end = work
                .find_str(&text[from + 4..], "-->")
                .map_or(text.len(), |close| from + 4 + close + 3);
            blank(bytes, from..end);
            at = end;
            continue;
        }
        if text.as_bytes()[from] == b'<' {
            at = from + 1;
            continue;
        }
        let length = text[from..].bytes().take_while(|&b| b == b'`').count();
        let body = from + length;
        let limit = ends
            .get(ends.partition_point(|end| *end < body))
            .copied()
            .unwrap_or(text.len());
        if unclosed.0 != limit {
            unclosed = (limit, Default::default());
        }
        let mut close = None;
        if !unclosed.1.contains(&length) {
            let mut i = body;
            while let Some(next) = text[i..limit].find('`') {
                let run_start = i + next;
                let run = text[run_start..limit].bytes().take_while(|&b| b == b'`').count();
                if !work.spend(run_start - i + run) {
                    return;
                }
                if run == length {
                    close = Some(run_start + run);
                    break;
                }
                i = run_start + run;
            }
        }
        match close {
            Some(end) => {
                blank(bytes, from..end);
                at = end;
            }
            None => {
                unclosed.1.insert(length);
                at = body;
            }
        }
    }
}

fn markdown(
    kind: TextKind,
    text: &str,
    work: &mut Work<'_>,
    places: &mut Places<'_>,
    out: &mut Manuscript,
    keys: &mut Vec<Written>,
) {
    // Pandoc citations never cross a paragraph, so a damaged one stops only its own.
    for (start, block) in paragraphs(text) {
        quarto_includes(block, out);
        for found in marker::read(block, work) {
            match found {
                Found::Marker(mut found) => {
                    if kind == TextKind::Quarto {
                        found.keys.retain(|key| !cross_reference(&block[key.clone()]));
                        found.cites.retain(|cite| !cross_reference(&cite.key));
                    }
                    let wiki = block[found.start..].starts_with("[[");
                    keys.extend(found.keys.iter().map(|key| Written {
                        range: Some(start + key.start..start + key.end),
                        wiki,
                    }));
                    if found.cites.is_empty() {
                        continue;
                    }
                    out.citations.push(Cited {
                        scan: false,
                        place: places.at(start + found.start),
                        end: Some(places.at(start + found.end)),
                        live: None,
                        narrative: found.narrative,
                        cites: found.cites,
                        quote: citation_quote(block, found.start, found.end, kind),
                        quote_unclear: false,
                    });
                }
                Found::Problem(problem) => out.problems.push(ScanFinding {
                    place: places.at(start + problem.start),
                    kind: problem.kind,
                }),
            }
        }
        if work.check().is_err() {
            return;
        }
    }
}

/// Quarto include shortcodes (`{{< include path >}}`) inside a masked paragraph.
fn quarto_includes(block: &str, out: &mut Manuscript) {
    let mut at = 0;
    while let Some(offset) = block[at..].find("{{<") {
        let from = at + offset;
        if block[..from].ends_with('{') {
            at = from + 3;
            continue;
        }
        let body_start = from + 3;
        let Some(close) = block[body_start..].find(">}}") else {
            break;
        };
        let body = block[body_start..body_start + close].trim();
        if let Some(rest) = body.strip_prefix("include")
            && let Some(arg) = rest.strip_prefix(|c: char| c.is_ascii_whitespace())
        {
            let arg = arg.trim();
            let path = if let Some(quoted) = arg.strip_prefix('"') {
                quoted.split_once('"').map(|(path, _)| path)
            } else if let Some(quoted) = arg.strip_prefix('\'') {
                quoted.split_once('\'').map(|(path, _)| path)
            } else {
                arg.split_whitespace().next()
            };
            push_unread(out, path, false);
        }
        at = body_start + close + 3;
    }
}

/// Runs of non-blank lines, with their byte offsets.
fn paragraphs(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut from: Option<usize> = None;
    for (start, line) in lines(text) {
        match (line.trim().is_empty(), from) {
            (true, Some(begin)) => {
                out.push((begin, text[begin..start].trim_end_matches(['\n', '\r'])));
                from = None;
            }
            (false, None) => from = Some(start),
            _ => {}
        }
    }
    if let Some(begin) = from {
        out.push((begin, &text[begin..]));
    }
    out
}

// ---- LaTeX ----

/// Environments whose body is never prose.
const VERBATIM: [&str; 6] = ["verbatim", "verbatim*", "lstlisting", "minted", "comment", "Verbatim"];

/// A malformed declaration can run to the end of the manuscript.
pub fn bibliography_label(raw: &str) -> String {
    raw.lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take_while(|c| !c.is_control())
        .take(80)
        .collect()
}

/// Bibliography names, or the first line of a declaration we cannot read.
pub fn latex_bibliography(text: &str) -> Vec<Result<String, String>> {
    let mut work = Work::new(text.len().max(marker::MAX_MARKER_BYTES), &|| false);
    let mut names = Vec::new();
    let Some(tex) = Tex::read(text, &mut work) else {
        return names;
    };
    let mut done = 0;
    for &start in &tex.commands {
        let name = tex.name(start);
        if start < done || !matches!(name, "addbibresource" | "bibliography") {
            continue;
        }
        let mut rest = tex.text[start + 1 + name.len()..].trim_start();
        let unread = || Err(bibliography_label(&text[start..]));
        let options = optional(&mut rest, '[', ']', &mut work);
        if options == Some(None) {
            names.push(unread());
            break;
        }
        let remote = options.flatten().is_some_and(|options| {
            options.split(',').any(|option| {
                option
                    .split_once('=')
                    .is_some_and(|(key, value)| key.trim() == "location" && value.trim() == "remote")
            })
        });
        let Some(body) = rest.trim_start().strip_prefix('{') else {
            if rest.trim_start().starts_with('\\') {
                names.push(unread());
            }
            continue;
        };
        let (argument, next) = group(body, '{', '}', false, &mut work);
        done = tex.text.len() - next.len();
        let unclear = |name: &str| name.is_empty() || name.contains(['\\', '{', '}']) || name.contains("://");
        let start_of_body = tex.text.len() - body.len();
        let joined = without_comments(&text[start_of_body..start_of_body + argument.len()]);
        if remote || argument.len() == body.len() {
            names.push(unread());
        } else if name == "bibliography" {
            names.extend(joined.split(',').map(|name| {
                let name = name.trim();
                if unclear(name) {
                    unread()
                } else if name.ends_with(".bib") {
                    Ok(name.to_owned())
                } else {
                    Ok(format!("{name}.bib"))
                }
            }));
        } else if unclear(joined.trim()) {
            names.push(unread());
        } else {
            names.push(Ok(joined.trim().to_owned()));
        }
    }
    names
}

/// TeX drops a comment with its line break and the next line's indentation, so a name
/// can go on after one.
fn without_comments(raw: &str) -> String {
    let mut out = String::new();
    let mut commented = false;
    for line in raw.split_inclusive('\n') {
        let line = if commented {
            line.trim_start_matches([' ', '\t'])
        } else {
            line
        };
        let kept = line.split('%').next().unwrap_or_default();
        commented = kept.len() < line.len();
        out.push_str(kept);
    }
    out
}

fn tex_argument<'a>(mut rest: &'a str, work: &mut Work<'_>) -> Option<&'a str> {
    loop {
        rest = work.trim_start(rest);
        if !rest.starts_with('%') {
            return rest.strip_prefix('{');
        }
        rest = &rest[work.find(rest, |c| c == '\n')? + 1..];
    }
}

/// Commands whose first argument is a web address or a path. Nothing in it is a command
/// or a comment, `%` included.
const TEX_ADDRESSES: [&str; 4] = ["url", "href", "nolinkurl", "path"];

/// Where the address of the command that starts `rest`, after its backslash, ends.
fn tex_address(rest: &str, work: &mut Work<'_>) -> Option<usize> {
    let name = rest.find(|c: char| !c.is_ascii_alphabetic())?;
    let command = &rest[..name];
    if !TEX_ADDRESSES.contains(&command) {
        return None;
    }
    let mut start = name;
    let delimiter = rest[start..].chars().next()?;
    // Except in `\href`, a pair of other signs works too, as in `\verb`. Signs that
    // follow the bare name in a sentence or a drawing are left out.
    if command != "href" && delimiter.is_ascii_punctuation() && !r"{}[]()\%#.,;:-".contains(delimiter) {
        let body = start + delimiter.len_utf8();
        let close = body + work.find(&rest[body..], |c| c == delimiter || c == '\n')?;
        return rest[close..]
            .starts_with(delimiter)
            .then(|| close + delimiter.len_utf8());
    }
    start = rest.len() - work.trim_start(&rest[start..]).len();
    if command == "href" && rest[start..].starts_with('[') {
        start += tex_group(&rest[start..], ']', work)?;
        start = rest.len() - work.trim_start(&rest[start..]).len();
    }
    if !rest[start..].starts_with('{') {
        return None;
    }
    Some(start + tex_group(&rest[start..], '}', work)?)
}

/// Where the group that starts `rest` ends, past its `close`. Escaped signs and
/// signs in inner braces close nothing.
fn tex_group(rest: &str, close: char, work: &mut Work<'_>) -> Option<usize> {
    let mut depth = 0;
    let mut blank_line = false;
    let mut chars = rest.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        if !work.spend(c.len_utf8()) {
            return None;
        }
        match c {
            _ if c == close && depth == 0 => return Some(at + c.len_utf8()),
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            // A paragraph ends inside no address: the closing sign is missing.
            '\n' if blank_line => return None,
            _ => {}
        }
        blank_line = c == '\n' || blank_line && c.is_whitespace();
    }
    None
}

/// LaTeX read once: what is no text is blanked, so every offset stays the same, and
/// what is a command is decided here for everyone who looks for one.
struct Tex {
    text: String,
    /// Where each command's backslash is.
    commands: Vec<usize>,
}

impl Tex {
    /// The name of the command at `start`.
    fn name(&self, start: usize) -> &str {
        let rest = &self.text[start + 1..];
        &rest[..rest.bytes().take_while(u8::is_ascii_alphabetic).count()]
    }

    fn read(text: &str, work: &mut Work<'_>) -> Option<Self> {
        let mut commands = Vec::new();
        let mut bytes = text.as_bytes().to_vec();
        let mut at = 0;
        while at < text.len() {
            let Some(offset) = work.find(&text[at..], |c| c == '%' || c == '\\') else {
                break;
            };
            let i = at + offset;
            if text.as_bytes()[i] == b'%' {
                let end = text[i..].find('\n').map_or(text.len(), |n| i + n);
                work.spend(end - i);
                blank(&mut bytes, i..end);
                at = end;
                continue;
            }
            let rest = &text[i + 1..];
            if let Some(argument) = rest.strip_prefix("begin")
                && let Some(after) = tex_argument(argument, work)
                && let Some(end) = after.bytes().take(16).position(|byte| byte == b'}')
                && let name = &after[..end]
                && VERBATIM.contains(&name)
            {
                let close = format!("{{{name}}}");
                let mut end = text.len();
                let mut tail = after;
                while let Some(at) = work.find_str(tail, "\\end") {
                    tail = work.trim_start(&tail[at + 4..]);
                    if let Some(next) = tail.strip_prefix(&close) {
                        end = text.len() - next.len();
                        break;
                    }
                }
                blank(&mut bytes, i..end);
                at = end;
            } else if let Some(after) = rest.strip_prefix("verb")
                && let Some(delimiter) = after.strip_prefix('*').unwrap_or(after).chars().next()
                && !delimiter.is_alphabetic()
                && !delimiter.is_whitespace()
            {
                let body = i + 1 + 4 + usize::from(after.starts_with('*')) + delimiter.len_utf8();
                let end = text[body..].find([delimiter, '\n']).map_or(text.len(), |close| {
                    body + close + text[body + close..].chars().next().map_or(0, char::len_utf8)
                });
                work.spend(end - i);
                blank(&mut bytes, i..end);
                at = end;
            } else if rest
                .strip_prefix("end")
                .is_some_and(|after| after.trim_start_matches([' ', '\t']).starts_with("{document}"))
            {
                let len = bytes.len();
                blank(&mut bytes, i..len);
                break;
            } else if let Some(end) = tex_address(rest, work) {
                blank(&mut bytes, i..i + 1 + end);
                at = i + 1 + end;
            } else {
                // An escaped character, `\%` included, is literal text.
                if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    commands.push(i);
                }
                at = i + 1 + rest.chars().next().map_or(0, char::len_utf8);
            }
        }
        work.check().ok()?;
        Some(Tex {
            text: into_text(bytes),
            commands,
        })
    }
}

/// Commands that take one `{keys}` argument after up to two `[notes]`.
const TEX_SINGLE: [&str; 40] = [
    "cite",
    "Cite",
    "citep",
    "Citep",
    "citet",
    "Citet",
    "citealp",
    "Citealp",
    "citealt",
    "Citealt",
    "citeauthor",
    "Citeauthor",
    "citeyear",
    "citeyearpar",
    "citenum",
    "parencite",
    "Parencite",
    "footcite",
    "footcitetext",
    "textcite",
    "Textcite",
    "smartcite",
    "Smartcite",
    "autocite",
    "Autocite",
    "supercite",
    "citetitle",
    "Citetitle",
    "citedate",
    "citeurl",
    "fullcite",
    "footfullcite",
    "nocite",
    "notecite",
    "Notecite",
    "pnotecite",
    "Pnotecite",
    "fnotecite",
    "citeyearnp",
    "citelist",
];
/// BibLaTeX's multicite commands: `(pre)(post)` then `[pre][post]{key}`, repeated.
const TEX_MULTI: [&str; 13] = [
    "cites",
    "Cites",
    "parencites",
    "Parencites",
    "footcites",
    "footcitetexts",
    "smartcites",
    "Smartcites",
    "textcites",
    "Textcites",
    "supercites",
    "autocites",
    "Autocites",
];
/// `\volcite[pre]{volume}[pages]{key}`: the first braced argument is a volume.
const TEX_VOLUME: [&str; 7] = [
    "volcite", "Volcite", "pvolcite", "Pvolcite", "fvolcite", "tvolcite", "avolcite",
];
const TEX_NARRATIVE: [&str; 7] = [
    "citet",
    "Citet",
    "textcite",
    "Textcite",
    "textcites",
    "Textcites",
    "citeauthor",
];
/// Commands that pull in another file.
const TEX_INCLUDE: [&str; 3] = ["input", "include", "subfile"];

/// One optional `open … close` group at the start of `rest`, consumed:
/// `None` when there is none, `Some(None)` when it runs to the end unclosed,
/// otherwise what it holds.
fn optional<'a>(rest: &mut &'a str, open: char, close: char, work: &mut Work<'_>) -> Option<Option<&'a str>> {
    let after = work.trim_start(rest).strip_prefix(open)?;
    let (body, next) = group(after, open, close, false, work);
    *rest = next;
    Some((body.len() < after.len()).then_some(body))
}

fn latex(tex: &Tex, work: &mut Work<'_>, places: &mut Places<'_>, out: &mut Manuscript, written: &mut Vec<Written>) {
    let text = tex.text.as_str();
    let mut at = 0;
    for &start in &tex.commands {
        if start < at {
            continue;
        }
        let name = tex.name(start);
        let multi = TEX_MULTI.contains(&name);
        let volume = TEX_VOLUME.contains(&name);
        // These commands can change the search directory or execute another file.
        if matches!(
            name,
            "import"
                | "subimport"
                | "includefrom"
                | "subincludefrom"
                | "inputfrom"
                | "subinputfrom"
                | "InputIfFileExists"
                | "subfileinclude"
        ) {
            out.unresolved_includes = true;
        }
        let include = TEX_INCLUDE.contains(&name);
        if !(multi || volume || include || TEX_SINGLE.contains(&name)) {
            continue;
        }
        if include {
            let mut rest = &text[start + 1 + name.len()..];
            let after = work.trim_start(rest);
            let path = if let Some(open) = after.strip_prefix('{') {
                let (body, next) = group(open, '{', '}', false, work);
                if body.len() == open.len() {
                    None
                } else {
                    rest = next;
                    Some(body.trim())
                }
            } else if name == "input" {
                let same_line = rest.trim_start_matches([' ', '\t']);
                let end = same_line
                    .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '\\'))
                    .unwrap_or(same_line.len());
                let token = &same_line[..end];
                if !token.is_empty() && !same_line.starts_with('\\') {
                    rest = &same_line[end..];
                    Some(token)
                } else {
                    None
                }
            } else {
                None
            };
            if work.check().is_err() {
                return;
            }
            push_unread(out, path, true);
            at = text.len() - rest.len();
            continue;
        }
        let mut rest = &text[start + 1 + name.len()..];
        rest = rest.strip_prefix('*').unwrap_or(rest);
        // Each key, with the locator its group's postnote gives when the
        // group holds that key alone: `\cite[p.~12]{key}`.
        let mut keys: Vec<(&str, Option<Locator>)> = Vec::new();
        let mut unclosed = false;
        if multi {
            for _ in 0..2 {
                match optional(&mut rest, '(', ')', work) {
                    Some(Some(_)) => {}
                    Some(None) => unclosed = true,
                    None => break,
                }
            }
        }
        loop {
            let mut postnote = None;
            for _ in 0..2 {
                if unclosed {
                    break;
                }
                match optional(&mut rest, '[', ']', work) {
                    Some(Some(note)) => postnote = Some(note),
                    Some(None) => unclosed = true,
                    None => break,
                }
            }
            if unclosed {
                break;
            }
            let Some(open) = work.trim_start(rest).strip_prefix('{') else {
                break;
            };
            let (mut body, mut after) = group(open, '{', '}', false, work);
            let mut input = open;
            if volume {
                // Skip the volume; its optional pages are the locator, and
                // the key follows.
                rest = after;
                if let Some(pages) = work.trim_start(rest).strip_prefix('[') {
                    let (body, next) = group(pages, '[', ']', false, work);
                    if body.len() == pages.len() {
                        unclosed = true;
                        break;
                    }
                    postnote = Some(body);
                    rest = next;
                }
                let Some(key) = work.trim_start(rest).strip_prefix('{') else {
                    break;
                };
                (body, after) = group(key, '{', '}', false, work);
                input = key;
            }
            if body.len() == input.len() {
                unclosed = true;
                break;
            }
            let group: Vec<&str> = body.split(',').map(str::trim).filter(|key| !key.is_empty()).collect();
            let locator = postnote
                .filter(|_| group.len() == 1)
                .and_then(|note| place(&note.replace('~', " ")));
            keys.extend(group.into_iter().map(|key| (key, locator.clone())));
            rest = after;
            if !multi {
                break;
            }
        }
        if work.check().is_err() {
            return;
        }
        let place = places.at(start);
        if unclosed {
            // Nothing after this citation is scanned, including later inputs.
            out.unresolved_includes = true;
            out.problems.push(ScanFinding {
                place,
                kind: ScanProblem::Unclosed,
            });
            return;
        }
        if keys.iter().any(|(key, _)| *key == "*") {
            out.cites_everything = true;
        }
        let cites: Vec<Cite> = keys
            .into_iter()
            .filter(|(key, _)| {
                *key != "*"
                    && !key
                        .as_bytes()
                        .windows(2)
                        .any(|pair| matches!(pair, [b'#', b'1'..=b'9']))
            })
            .inspect(|(key, _)| {
                written.push(Written {
                    range: Some(marker::place(text, key)),
                    wiki: false,
                })
            })
            .map(|(key, locator)| Cite {
                key: key.to_owned(),
                locator,
                ..Cite::default()
            })
            .collect();
        if !cites.is_empty() {
            out.citations.push(Cited {
                scan: false,
                place,
                end: Some(places.at(text.len() - rest.len())),
                live: None,
                narrative: TEX_NARRATIVE.contains(&name),
                cites,
                quote: citation_quote(text, start, text.len() - rest.len(), TextKind::Latex),
                quote_unclear: false,
            });
        }
        at = text.len() - rest.len();
    }
}

// ---- Typst ----

/// Keywords whose code runs to the end of the line.
const TYPST_LINE: [&str; 5] = ["let", "set", "show", "import", "include"];

/// Typst text with comments and raw text blanked, and the byte ranges that
/// are code, where `@` is never a reference. Code is what follows `#`: the
/// rest of a `#let`, `#set`, `#show`, `#import` or `#include` line, or a
/// call's parentheses; a content block (`[…]`) inside code is markup again.
/// Strings exist only in code.
struct Typst {
    masked: String,
    code: Vec<Range<usize>>,
    unresolved_includes: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Code: parentheses and braces open in it, and whether a line or `;` ends it.
    Code { parens: usize, line: bool },
    /// A content block inside code: brackets open in it.
    Content { brackets: usize },
}

/// The end of the block comment at `at`: Typst's block comments nest.
fn block_comment(text: &str, at: usize, work: &mut Work<'_>) -> Option<usize> {
    let mut depth = 0_usize;
    let mut j = at;
    while j < text.len() {
        if !work.spend(1) {
            return None;
        }
        if text[j..].starts_with("/*") {
            depth += 1;
            j += 2;
        } else if text[j..].starts_with("*/") {
            depth -= 1;
            j += 2;
            if depth == 0 {
                return Some(j);
            }
        } else {
            j += text[j..].chars().next().map_or(1, char::len_utf8);
        }
    }
    Some(text.len())
}

fn lex_typst(text: &str, work: &mut Work<'_>) -> Option<Typst> {
    let mut bytes = text.as_bytes().to_vec();
    let mut code = Vec::new();
    let mut code_from: Option<usize> = None;
    let mut unresolved_includes = false;
    let mut control_flow = false;
    let mut stack: Vec<Mode> = Vec::new();
    let in_code = |stack: &[Mode]| matches!(stack.last(), Some(Mode::Code { .. }));
    let mut at = 0;
    while at < text.len() {
        if !work.spend(1) {
            return None;
        }
        let rest = &text[at..];
        let c = rest.chars().next().unwrap_or(' ');
        let code_now = in_code(&stack);
        // Comments and raw text are blanked in markup and code alike.
        if rest.starts_with("//") && (code_now || !text[..at].ends_with(':')) {
            let end = rest.find('\n').map_or(text.len(), |n| at + n);
            work.spend(end - at);
            blank(&mut bytes, at..end);
            at = end;
            continue;
        }
        if rest.starts_with("/*") {
            let end = block_comment(text, at, work)?;
            blank(&mut bytes, at..end);
            at = end;
            continue;
        }
        if c == '$' {
            // Math has no citations, and its braces and quotes are not code's.
            // A string inside it is text, so its `$` does not close the math.
            let mut j = at + 1;
            let mut string = false;
            while let Some(d) = text[j..].chars().next() {
                if !work.spend(d.len_utf8()) {
                    return None;
                }
                // Comments in math hold no delimiters.
                if !string && text[j..].starts_with("//") {
                    j = text[j..].find('\n').map_or(text.len(), |end| j + end);
                    continue;
                }
                if !string && text[j..].starts_with("/*") {
                    j = block_comment(text, j, work)?;
                    continue;
                }
                j += d.len_utf8();
                match d {
                    '\\' => j += text[j..].chars().next().map_or(0, char::len_utf8),
                    '"' => string = !string,
                    '$' if !string => break,
                    _ => {}
                }
            }
            let end = j.min(text.len());
            blank(&mut bytes, at..end);
            at = end;
            continue;
        }
        if c == '`' {
            let length = rest.bytes().take_while(|&b| b == b'`').count();
            let body = at + length;
            let end = if length == 2 {
                body // An empty raw span.
            } else {
                work.find_str(&text[body..], &rest[..length])
                    .map_or(text.len(), |close| body + close + length)
            };
            blank(&mut bytes, at..end);
            at = end;
            continue;
        }
        let mut next = at + c.len_utf8();
        match (stack.last().copied(), c) {
            (Some(Mode::Code { .. }), 'i') if !text[..at].ends_with(label_char) => {
                // Code can compute paths. Do not treat keywords in strings or comments as inputs.
                unresolved_includes |= ["include", "import"].iter().any(|word| {
                    rest.strip_prefix(word)
                        .is_some_and(|tail| !tail.starts_with(label_char))
                });
            }
            (Some(Mode::Code { .. }), '"') => {
                // A string, to its unescaped closing quote.
                let mut j = at + 1;
                while let Some(d) = text[j..].chars().next() {
                    if !work.spend(d.len_utf8()) {
                        return None;
                    }
                    j += d.len_utf8();
                    match d {
                        '\\' => j += text[j..].chars().next().map_or(0, char::len_utf8),
                        '"' => break,
                        _ => {}
                    }
                }
                next = j.min(text.len());
            }
            (Some(Mode::Code { parens, line }), '(' | '{') => {
                stack.pop();
                stack.push(Mode::Code {
                    parens: parens + 1,
                    line,
                });
            }
            (Some(Mode::Code { parens, line }), ')' | '}') => {
                stack.pop();
                if parens > 1 || line {
                    stack.push(Mode::Code {
                        parens: parens.saturating_sub(1),
                        line,
                    });
                }
            }
            (Some(Mode::Code { parens: 0, line: true }), '\n' | ';') => {
                stack.pop();
            }
            (Some(Mode::Code { .. }), '[') => stack.push(Mode::Content { brackets: 0 }),
            (Some(Mode::Content { brackets }), '[') => {
                stack.pop();
                stack.push(Mode::Content { brackets: brackets + 1 });
            }
            (Some(Mode::Content { brackets }), ']') => {
                stack.pop();
                if brackets > 0 {
                    stack.push(Mode::Content { brackets: brackets - 1 });
                }
            }
            (_, '\\') if !code_now => next += text[next..].chars().next().map_or(0, char::len_utf8),
            (_, '#') if !code_now => {
                let name_len = text[next..]
                    .find(|d: char| !(d.is_alphanumeric() || d == '_' || d == '-' || d == '.'))
                    .unwrap_or(text.len() - next);
                let name = &text[next..next + name_len];
                unresolved_includes |= name == "import";
                control_flow |= matches!(name, "if" | "for" | "while" | "context");
                if TYPST_LINE.contains(&name) {
                    stack.push(Mode::Code { parens: 0, line: true });
                } else if text[next + name_len..].starts_with('(') || (name.is_empty() && text[next..].starts_with('{'))
                {
                    stack.push(Mode::Code { parens: 0, line: false });
                }
                next += name_len;
            }
            _ => {}
        }
        if stack.len() > 256 {
            // Too deep to follow: stop, so the text reads as read in part.
            work.spend(usize::MAX);
            return None;
        }
        match (code_from, in_code(&stack)) {
            // Code starts after `#name`, so the call itself is markup's.
            (None, true) => code_from = Some(next),
            (Some(from), false) => {
                code.push(from..next);
                code_from = None;
            }
            _ => {}
        }
        at = next;
    }
    if let Some(from) = code_from {
        code.push(from..text.len());
    }
    work.check().ok()?;
    let masked = into_text(bytes);
    // An unmarked include in a conditional or loop can depend on its bindings.
    // Keep scanning the content for citations even when we cannot follow the path.
    if control_flow {
        unresolved_includes |= masked
            .split(|c| !label_char(c))
            .any(|word| matches!(word, "include" | "import"));
    }
    Some(Typst {
        masked,
        code,
        unresolved_includes,
    })
}

fn label_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// Whether `offset` is in code; offsets are asked in order.
struct Ranges<'a> {
    ranges: &'a [Range<usize>],
    next: usize,
}

impl Ranges<'_> {
    fn contains(&mut self, offset: usize) -> bool {
        while self.ranges.get(self.next).is_some_and(|range| range.end <= offset) {
            self.next += 1;
        }
        self.ranges.get(self.next).is_some_and(|range| range.contains(&offset))
    }
}

fn typst_text(
    text: &str,
    work: &mut Work<'_>,
    places: &mut Places<'_>,
    out: &mut Manuscript,
    keys: &mut Vec<Written>,
    labels: &mut HashSet<String>,
) {
    let Some(lexed) = lex_typst(text, work) else {
        return;
    };
    out.unresolved_includes |= lexed.unresolved_includes;
    let masked = lexed.masked.as_str();
    // Labels the document defines in markup (`<intro>`): `@intro` refers to them.
    let mut code = Ranges {
        ranges: &lexed.code,
        next: 0,
    };
    let mut at = 0;
    while let Some(offset) = work.find(&masked[at..], |c| c == '<') {
        let start = at + offset + 1;
        let length = masked[start..]
            .find(|c: char| !label_char(c))
            .unwrap_or(masked.len() - start);
        if length > 0 && masked[start + length..].starts_with('>') && !code.contains(start - 1) {
            labels.insert(masked[start..start + length].to_owned());
        }
        at = start + length;
    }
    let mut code = Ranges {
        ranges: &lexed.code,
        next: 0,
    };
    let mut at = 0;
    while let Some(offset) = work.find(&masked[at..], |c| c == '@' || c == '#' || c == '\\') {
        let start = at + offset;
        let rest = &masked[start..];
        if let Some(escaped) = rest.strip_prefix('\\') {
            at = start + 1 + escaped.chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if rest.starts_with('#') {
            if code.contains(start) {
                at = start + 1;
                continue;
            }
            if let Some(after) = rest.strip_prefix("#include")
                && !after.chars().next().is_some_and(label_char)
            {
                let (path, next) = typst_include(after);
                push_unread(out, path.as_deref(), false);
                at = start + "#include".len() + (after.len() - next.len());
                continue;
            }
            match rest.starts_with("#cite(").then(|| typst(rest, work)).flatten() {
                Some(read) => {
                    // One key's `supplement: [p. 12]` is its locator.
                    let arguments = &rest[..rest.len() - read.rest.len()];
                    let locator = (read.keys.len() == 1)
                        .then(|| arguments.split_once("supplement:"))
                        .flatten()
                        .and_then(|(_, after)| supplement(after.trim_start()));
                    keys.extend(read.keys.iter().map(|key| match key {
                        Cow::Borrowed(key) => Written {
                            range: Some(marker::place(masked, key)),
                            wiki: false,
                        },
                        Cow::Owned(_) => Written::default(),
                    }));
                    let cites: Vec<Cite> = read
                        .keys
                        .iter()
                        .map(|key| Cite {
                            key: key.to_string(),
                            locator: locator.clone(),
                            ..Cite::default()
                        })
                        .collect();
                    if !cites.is_empty() {
                        out.citations.push(Cited {
                            scan: false,
                            place: places.at(start),
                            end: Some(places.at(masked.len() - read.rest.len())),
                            live: None,
                            narrative: false,
                            cites,
                            quote: citation_quote(masked, start, masked.len() - read.rest.len(), TextKind::Typst),
                            quote_unclear: false,
                        });
                    }
                    at = masked.len() - read.rest.len();
                }
                None => at = start + 1,
            }
            continue;
        }
        if code.contains(start) || !pandoc_key_start(&masked[..start]) {
            at = start + 1;
            continue;
        }
        let length = masked[start + 1..]
            .find(|c: char| !label_char(c))
            .unwrap_or(masked.len() - start - 1);
        let key = masked[start + 1..start + 1 + length].trim_end_matches(['.', ':']);
        if !key.is_empty() && !labels.contains(key) {
            let after = start + 1 + key.len();
            keys.push(Written {
                range: Some(start + 1..after),
                wiki: false,
            });
            // `@key[p. 12]`: the supplement right after the key.
            let locator = supplement(&masked[after..]);
            let end = after
                + locator
                    .as_ref()
                    .and_then(|_| masked[after..].find(']'))
                    .map_or(0, |close| close + 1);
            out.citations.push(Cited {
                scan: false,
                place: places.at(start),
                end: Some(places.at(end)),
                live: None,
                narrative: true,
                cites: vec![Cite {
                    key: key.to_owned(),
                    locator,
                    ..Cite::default()
                }],
                quote: citation_quote(masked, start, end, TextKind::Typst),
                quote_unclear: false,
            });
        }
        at = start + 1 + key.len().max(1).min(masked.len() - start - 1);
        if work.check().is_err() {
            return;
        }
    }
    left_marks(masked, &lexed.code, work, out);
}

fn typst_include(after: &str) -> (Option<String>, &str) {
    let trimmed = after.trim_start_matches([' ', '\t']);
    if let Some(inside) = trimmed.strip_prefix('(') {
        let Some((path, rest)) = typst_string(inside.trim_start()) else {
            return (None, after);
        };
        let rest = rest.trim_start();
        match rest.strip_prefix(')') {
            Some(next) => (Some(path), next),
            None => (None, after),
        }
    } else {
        match typst_string(trimmed) {
            Some((path, next)) => (Some(path), next),
            None => (None, after),
        }
    }
}

/// Only a positional string or tuple names files. A title can itself be a call.
pub fn typst_bibliography(text: &str) -> Vec<Result<String, String>> {
    let mut work = Work::new(text.len().max(marker::MAX_MARKER_BYTES), &|| false);
    let Some(code) = lex_typst(text, &mut work) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut rest = code.masked.as_str();
    while let Some((before, args)) = rest.split_once("bibliography(") {
        rest = args;
        if before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_')) {
            continue;
        }
        let (mut args, next) = group(args, '(', ')', true, &mut work);
        let at = text.len() - rest.len() - "bibliography(".len() - usize::from(before.ends_with('#'));
        let unread = || Err(bibliography_label(&text[at..]));
        let start = names.len();
        let closed = args.len() < rest.len();
        rest = next;
        if !closed {
            names.push(unread());
            break;
        }
        loop {
            args = args.trim_start();
            if let Some((name, after)) = typst_string(args) {
                if after.trim().is_empty() || after.trim_start().starts_with(',') {
                    names.push(if name.contains("://") { unread() } else { Ok(name) });
                }
                break;
            }
            if let Some(mut list) = args.strip_prefix('(') {
                loop {
                    let Some((name, after)) = typst_string(list.trim_start()) else {
                        names.push(unread());
                        break;
                    };
                    let after = after.trim_start();
                    if !after.starts_with([',', ')']) {
                        names.push(unread());
                        break;
                    }
                    names.push(if name.contains("://") { unread() } else { Ok(name) });
                    list = after.strip_prefix(',').unwrap_or(after).trim_start();
                    if list.starts_with(')') {
                        break;
                    }
                }
                break;
            }
            let Some((key, value)) = args.split_once(':') else {
                break;
            };
            if !key
                .trim()
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            {
                break;
            }
            let mut depth = 0usize;
            args = value;
            while let Some(c) = args.chars().next() {
                if c == '"' {
                    args = typst_string(args).map_or("", |(_, after)| after);
                    continue;
                }
                args = &args[c.len_utf8()..];
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth = depth.saturating_sub(1),
                    ',' if depth == 0 => break,
                    _ => {}
                }
            }
        }
        if names.len() == start {
            names.push(unread());
        }
    }
    names
}

fn typst_string(text: &str) -> Option<(String, &str)> {
    let rest = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let (_, escaped) = chars.next()?;
                match escaped {
                    '"' | '\\' => out.push(escaped),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    _ => {
                        out.push('\\');
                        out.push(escaped);
                    }
                }
            }
            '"' => return Some((out, &rest[i + 1..])),
            _ => out.push(c),
        }
    }
    None
}

/// The locator a Typst supplement `[p. 12]` at the start of `text` gives:
/// plain words only, on one line, as a person writes a page.
fn supplement(text: &str) -> Option<Locator> {
    let inside = text.strip_prefix('[')?;
    let end = inside.find([']', '[', '\n', '#', '@'])?;
    (inside[end..].starts_with(']') && end <= 200)
        .then(|| place(&inside[..end]))
        .flatten()
}

/// The place that opens a postnote or supplement: `12--14`, `p. 3, my emphasis`.
fn place(text: &str) -> Option<Locator> {
    let text = text.trim();
    locator::read_given(text).or_else(|| locator::read_leading(text).map(|(locator, _)| locator))
}

// ---- Quotations ----

const QUOTE_COMMANDS: [&str; 3] = ["\\enquote", "\\textquote", "\\foreignquote"];

fn quote_marks(kind: TextKind) -> impl Iterator<Item = (&'static str, &'static str)> {
    [("“", "”"), ("«", "»"), ("„", "“"), ("``", "''"), ("\"", "\"")]
        .into_iter()
        .filter(move |(open, _)| *open != "``" || kind == TextKind::Latex)
}

/// Only manuscript syntax identifies a block. Office paragraphs use
/// quote_before directly, even if their text happens to start with '>'.
fn citation_quote(text: &str, start: usize, end: usize, kind: TextKind) -> Option<String> {
    let before = &text[..start];
    let head = before.trim_end_matches(|c: char| c.is_whitespace() || c == '~');
    let tail = &text[end..];
    let inline = || quote_before(text, start, kind);
    if before[head.len()..].matches('\n').count() > 1 {
        return inline();
    }
    // Bound the backwards search even in an unbroken paragraph.
    let floor = head.char_indices().rev().nth(MAX_QUOTE_CHARS * 2).map_or(0, |(i, _)| i);
    let region = &head[floor..];
    let body = match kind {
        TextKind::Markdown | TextKind::Quarto => {
            let mut lines = Vec::new();
            for line in region.lines().rev().map(str::trim_start) {
                let Some(words) = line.strip_prefix('>') else {
                    if !lines.is_empty() && line.starts_with(":::") && line.contains("callout-") {
                        return None;
                    }
                    break;
                };
                let words = words.trim();
                if words.starts_with("[!") || words.starts_with('>') || words.starts_with(":::") {
                    return None;
                }
                lines.push(words);
            }
            if lines.is_empty() {
                return inline();
            }
            let mut following = tail.lines();
            let suffix = following.next().unwrap_or("").trim();
            if !matches!(suffix, "" | "." | "!" | "?")
                || following.next().is_some_and(|line| line.trim_start().starts_with('>'))
            {
                return None;
            }
            // `> -- Vale [@vale2024]` under a quotation names its source.
            if lines.len() > 1 && lines[0].starts_with(['-', '–', '—']) {
                lines.remove(0);
            }
            lines.reverse();
            lines.join(" ")
        }
        TextKind::Latex | TextKind::Typst => {
            let pairs: &[(&str, &str)] = if kind == TextKind::Latex {
                &[
                    ("\\begin{quote}", "\\end{quote}"),
                    ("\\begin{quotation}", "\\end{quotation}"),
                    ("\\begin{displayquote}", "\\end{displayquote}"),
                ]
            } else {
                &[("#quote(block: true)[", "]"), ("#quote(block:true)[", "]")]
            };
            let Some(body) = pairs.iter().find_map(|&(open, close)| {
                // The citation either follows the closer or is the last thing inside it.
                let after = tail.trim_start_matches(['.', '!', '?']).trim_start();
                let inside = if after.starts_with(close) {
                    region
                } else {
                    region.strip_suffix(close)?
                };
                let (_, body) = inside.rsplit_once(open)?;
                if kind == TextKind::Typst {
                    // Balanced editorial brackets belong to the quotation.
                    let mut depth = 0usize;
                    for c in body.chars() {
                        match c {
                            '[' => depth += 1,
                            ']' => depth = depth.checked_sub(1)?,
                            _ => {}
                        }
                    }
                    (depth == 0).then_some(body)
                } else {
                    (!body.contains(close)).then_some(body)
                }
            }) else {
                return inline();
            };
            body.trim().to_owned()
        }
    };
    let body = body.trim();
    // `**Note:** …` is the author's own remark.
    let remark = (body.split_whitespace().take(2)).any(|word| word.trim_end_matches(['*', '_']).ends_with(':'));
    if remark || body.contains('@') || body.contains("cite{") || body.contains("cite[") {
        return None;
    }
    if let Some(marked) = quote_before(body, body.len(), kind) {
        return Some(marked);
    }
    // A quotation embedded in commentary does not make the commentary a quotation.
    if quote_marks(kind).any(|(open, close)| body.split_once(open).is_some_and(|(_, rest)| rest.contains(close)))
        || kind == TextKind::Latex && QUOTE_COMMANDS.iter().any(|mark| body.contains(mark))
    {
        return None;
    }
    quote_words(body, kind)
}

/// The words of a quotation that closes just before `start`, in the same
/// paragraph: `"…"`, `“…”`, `«…»`, and in LaTeX also ``` ``…'' ``` and
/// `\enquote{…}`. Markup is removed so the words read as the source prints
/// them; `None` when there is no such quotation or it is too long to be one.
pub fn quote_before(text: &str, start: usize, kind: TextKind) -> Option<String> {
    let head = text[..start].trim_end_matches(|c: char| c.is_whitespace() || c == '~');
    // The paragraph the citation is in, and no more than a long quotation.
    let floor = head.rfind("\n\n").map_or(0, |at| at + 2);
    let floor = head[floor..]
        .char_indices()
        .rev()
        .nth(MAX_QUOTE_CHARS + 16)
        .map_or(floor, |(at, _)| floor + at);
    let region = &head[floor..];
    let body = if kind == TextKind::Latex && region.ends_with('}') {
        let close = region.len() - 1;
        let mut depth = 0usize;
        let open = region[..close].char_indices().rev().find(|&(_, c)| {
            match c {
                '}' => depth += 1,
                '{' if depth == 0 => return true,
                '{' => depth -= 1,
                _ => {}
            }
            false
        })?;
        let command = region[..open.0].trim_end_matches('*');
        if !QUOTE_COMMANDS.iter().any(|name| command.ends_with(name)) {
            return None;
        }
        &region[open.0 + 1..close]
    } else {
        let (open, close) = quote_marks(kind).find(|(_, close)| region.ends_with(close))?;
        let inner = &region[..region.len() - close.len()];
        &inner[inner.rfind(open)? + open.len()..]
    };
    quote_words(body, kind)
}

fn quote_words(body: &str, kind: TextKind) -> Option<String> {
    let words = unmarked(body, kind);
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    (words.chars().any(char::is_alphanumeric) && words.chars().count() <= MAX_QUOTE_CHARS).then_some(words)
}

/// Quoted text without the manuscript's markup: emphasis marks, and in LaTeX
/// command names, braces and ties.
fn unmarked(text: &str, kind: TextKind) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (kind, c) {
            (TextKind::Latex, '\\') => {
                let mut name = false;
                while chars.next_if(char::is_ascii_alphabetic).is_some() {
                    name = true;
                }
                if !name {
                    // `\,`, `\ ` and `\%`: a space or the character itself.
                    match chars.next() {
                        Some(c) if c.is_ascii_punctuation() && c != ',' => out.push(c),
                        Some(_) => out.push(' '),
                        None => {}
                    }
                }
            }
            (TextKind::Latex, '{' | '}') => {}
            (TextKind::Latex, '~') => out.push(' '),
            (_, '*' | '`') if kind != TextKind::Latex => {}
            (TextKind::Typst, '_') => {}
            (TextKind::Markdown | TextKind::Quarto, '_') => {
                let inner = out.ends_with(char::is_alphanumeric);
                let mut count = 1;
                while chars.next_if_eq(&'_').is_some() {
                    count += 1;
                }
                if inner && chars.peek().is_some_and(|c| c.is_alphanumeric()) {
                    out.extend(std::iter::repeat_n('_', count));
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "manuscript_tests.rs"]
mod tests;

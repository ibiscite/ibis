//! Pandoc citation markers in a document's own text, for `ibis format`: the
//! markers Ibis pastes as Pandoc keys (`[see @vale2024, p. 12; -@fen2023]`,
//! `@vale2024 [ch. 3]`). The same key and bracket readers as pasted lists,
//! keeping what those drop: prefixes, locators, suffixes and omitted authors.
//!
//! A bracket with no citation key is ordinary text. A bracket with a key that
//! is not a whole citation is a problem, never guessed at or left in place.

use super::read::{bare_key, pandoc_bracket, pandoc_key_start};
use crate::contract::{Cite, ScanProblem};
use crate::locator::{read_given, read_leading, read_marked};
use crate::scan::Work;
use std::ops::Range;

/// The longest marker read, brackets included.
pub const MAX_MARKER_BYTES: usize = 4096;

/// One citation marker at `start..end` (bytes) of the text it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub start: usize,
    pub end: usize,
    /// `@key`, the author as part of the sentence.
    pub narrative: bool,
    pub scan: bool,
    pub cites: Vec<Cite>,
    /// Where each cite's key stands, in bytes like `start`. Empty for a Scan marker.
    pub keys: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerProblem {
    pub kind: ScanProblem,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Marker(Marker),
    Problem(MarkerProblem),
}

/// Every marker and marker problem in `text`, in order. Linear in `text`:
/// a pathological text stops with one [`ScanProblem::TooLong`].
pub fn markers(text: &str) -> impl Iterator<Item = Found> + '_ {
    markers_in(text, false)
}

/// Office documents can also contain Zotero's five-field Scan markers.
pub fn office_markers(text: &str) -> impl Iterator<Item = Found> + '_ {
    markers_in(text, true)
}

fn markers_in(text: &str, scan: bool) -> impl Iterator<Item = Found> + '_ {
    let mut work = Work::new(text.len().max(MAX_MARKER_BYTES), &|| false);
    let mut at = 0;
    std::iter::from_fn(move || next(text, &mut at, &mut work, scan))
}

/// [`markers`] on one allowance shared with the caller's other reading, so a
/// whole document is linear in its length and stops when cancelled.
pub(crate) fn read<'a>(text: &'a str, work: &'a mut Work<'_>) -> impl Iterator<Item = Found> + 'a {
    let mut at = 0;
    std::iter::from_fn(move || next(text, &mut at, work, false))
}

/// Read only the next marker, so callers can stop at their own count bound
/// without allocating the rest of a paragraph's markers.
fn next(text: &str, at: &mut usize, work: &mut Work<'_>, scan: bool) -> Option<Found> {
    while let Some(c) = text[*at..].chars().next() {
        let read = match c {
            '\\' => {
                // An escaped character is literal text.
                *at += 1 + text[*at + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            // `^[…]` is a note, and what it cites stands in its text.
            '[' if text[..*at].ends_with('^') => None,
            '[' if text[*at..].starts_with("[[") => match wiki(text, *at, work) {
                Some(Wiki::Alias(end)) => {
                    *at = end;
                    continue;
                }
                Some(Wiki::Key(found)) => Some(found),
                None => None,
            },
            '[' => bracket(text, *at, work),
            '{' if scan => super::scannable::read_marker(&text[*at..], *at),
            '@' if pandoc_key_start(&text[..*at]) => narrative(text, *at, work).map(Found::Marker),
            _ => None,
        };
        if work.check().is_err() {
            let problem = Found::Problem(MarkerProblem {
                kind: ScanProblem::TooLong,
                start: *at,
                end: text.len(),
            });
            *at = text.len();
            return Some(problem);
        }
        match read {
            Some(Found::Problem(problem)) if problem.kind == ScanProblem::Unclosed => {
                // Nothing after an unclosed marker can be placed with certainty.
                *at = text.len();
                return Some(Found::Problem(problem));
            }
            Some(read) => {
                *at = match &read {
                    Found::Marker(marker) => marker.end,
                    Found::Problem(problem) => problem.end,
                };
                return Some(read);
            }
            None => *at += c.len_utf8(),
        }
    }
    None
}

enum Wiki {
    /// `[[note|words]]` links to a note by other words than its name, up to here.
    Alias(usize),
    /// `[[@key]]`, a key as Ibis writes it for a wiki.
    Key(Found),
}

fn wiki(text: &str, start: usize, work: &mut Work<'_>) -> Option<Wiki> {
    let inside = &text[start + 2..];
    let end = work.find(inside, |c| matches!(c, ']' | '[' | '\n'))?;
    if !inside[end..].starts_with("]]") {
        return None;
    }
    let after = start + 2 + end + 2;
    if inside[..end].contains('|') {
        return Some(Wiki::Alias(after));
    }
    let key = inside[..end].strip_prefix('@')?;
    if key.is_empty() || !super::escape::key_fits(super::Escaping::WikiLink, key) {
        return Some(Wiki::Alias(after));
    }
    Some(Wiki::Key(Found::Marker(Marker {
        start,
        end: after,
        narrative: false,
        scan: false,
        cites: vec![Cite {
            key: key.to_owned(),
            ..Cite::default()
        }],
        keys: vec![place(text, key)],
    })))
}

/// Whether `text` leaves a bracket open.
fn opens(text: &str) -> bool {
    let (mut depth, mut chars) = (0_i32, text.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

/// At most [`MAX_MARKER_BYTES`] of `text` from `start`, on a character boundary.
fn window(text: &str, start: usize) -> &str {
    let mut end = (start + MAX_MARKER_BYTES).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[start..end]
}

/// Byte offsets of the `@`s in `text` that start a key.
fn key_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == '@' && pandoc_key_start(&text[..i]) {
            starts.push(i);
        }
    }
    starts
}

/// Split at unescaped `;` outside braces.
fn segments(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut from, mut braces, mut escaped) = (0, 0_usize, false);
    for (i, c) in body.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => braces += 1,
            '}' => braces = braces.saturating_sub(1),
            ';' if braces == 0 => {
                parts.push(&body[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[from..]);
    parts
}

fn bracket(text: &str, start: usize, work: &mut Work<'_>) -> Option<Found> {
    let open = &window(text, start)[1..];
    let (body, _) = pandoc_bracket(open, work);
    let closed = body.len() < open.len();
    if !closed {
        // Brackets without a key are prose; an opened citation must close.
        // Looking for a key reads the whole window again, so it is paid for.
        if !work.spend(open.len()) {
            return None;
        }
        // Another bracket before the key holds it: this one is prose, as in
        // "on [0, 1) the map holds [@key]".
        let key = *key_starts(open).first()?;
        return (!open[..key].contains('[')).then(|| {
            Found::Problem(MarkerProblem {
                kind: ScanProblem::Unclosed,
                start,
                end: start + 1 + open.len(),
            })
        });
    }
    let end = start + 1 + body.len() + 1;
    // A bracket around a citation is prose; the citation inside is read next.
    if key_starts(body).first().is_none_or(|key| opens(&body[..*key])) {
        return None;
    }
    // A problem names the whole marker, as the person sees it.
    let problem = |kind| Some(Found::Problem(MarkerProblem { kind, start, end }));
    let (mut cites, mut places) = (Vec::new(), Vec::new());
    for segment in segments(body) {
        let keys = key_starts(segment);
        let Some(&at) = keys.first() else {
            return problem(ScanProblem::WithoutKey);
        };
        if keys.len() > 1 {
            return problem(ScanProblem::TwoKeys);
        }
        let (key, used) = bare_key(&segment[at + 1..], work);
        if key.is_empty() {
            return problem(ScanProblem::WithoutKey);
        }
        let before = &segment[..at];
        let suppress_author = before.ends_with('-');
        let prefix = before.strip_suffix('-').unwrap_or(before);
        let Some(notes) = notes(&segment[at + 1 + used..]) else {
            return problem(ScanProblem::Locator);
        };
        places.push(place(text, key));
        cites.push(Cite {
            key: key.to_owned(),
            prefix: unescape(prefix.trim()),
            suppress_author,
            ..notes
        });
    }
    Some(Found::Marker(Marker {
        scan: false,
        start,
        end,
        narrative: false,
        cites,
        keys: places,
    }))
}

/// Where `part` stands in `text`, which it is a slice of.
pub(super) fn place(text: &str, part: &str) -> Range<usize> {
    let start = part.as_ptr() as usize - text.as_ptr() as usize;
    start..start + part.len()
}

/// `@key`, and its `[locator, suffix]` after one space.
fn narrative(text: &str, start: usize, work: &mut Work<'_>) -> Option<Marker> {
    let after = &text[start + 1..];
    let (key, token) = bare_key(after, work);
    if key.is_empty() {
        return None;
    }
    let used = if after.starts_with('{') { token } else { key.len() };
    let mut marker = Marker {
        scan: false,
        start,
        end: start + 1 + used,
        narrative: true,
        cites: vec![Cite {
            key: key.to_owned(),
            ..Cite::default()
        }],
        keys: vec![place(text, key)],
    };
    if let Some(open) = text[marker.end..].strip_prefix(" [") {
        let open = window(open, 0);
        let (body, _) = pandoc_bracket(open, work);
        if body.len() < open.len()
            && !body.starts_with('[')
            && key_starts(body).is_empty()
            && let Some(notes) = notes(body)
        {
            let key = std::mem::take(&mut marker.cites[0].key);
            marker.cites[0] = Cite { key, ..notes };
            marker.end += 2 + body.len() + 1;
        }
    }
    Some(marker)
}

/// What follows a key: `, p. 12`, `, {p. 12}, and passim`, `, {}see note`.
/// `None` when a braced locator is not one.
fn notes(text: &str) -> Option<Cite> {
    let after = |locator, rest: &str, comma: bool| {
        let rest = rest.trim();
        let suffix = rest.strip_prefix(',').unwrap_or(rest).trim();
        Cite {
            locator,
            suffix: suffix.to_owned(),
            comma: !suffix.is_empty() && (comma || rest.starts_with(',')),
            ..Cite::default()
        }
    };
    let text = text.trim_start();
    let (text, comma) = match text.strip_prefix(',') {
        Some(text) => (text.trim_start(), true),
        None => (text, false),
    };
    if let Some(inner) = text.strip_prefix('{') {
        let close = inner.find('}')?;
        let given = unescape(&inner[..close]);
        let rest = unescape(&inner[close + 1..]);
        return Some(if given.trim().is_empty() {
            after(None, &rest, comma)
        } else {
            after(Some(read_marked(&given)?), &rest, false)
        });
    }
    let whole = unescape(text.trim());
    if let Some(locator) = read_given(&whole) {
        return Some(after(Some(locator), "", false));
    }
    if let Some((locator, rest)) = read_leading(&whole) {
        return Some(after(Some(locator), rest, false));
    }
    if let Some((head, tail)) = text.split_once(',')
        && let Some(locator) = read_given(&unescape(head))
    {
        return Some(after(Some(locator), &unescape(tail), true));
    }
    Some(after(None, &whole, comma))
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Locator, LocatorTerm};

    fn read(text: &str) -> Vec<Found> {
        markers(text).collect()
    }
    fn only(text: &str) -> Marker {
        match read(text).as_slice() {
            [Found::Marker(marker)] => marker.clone(),
            other => panic!("{text}: {other:?}"),
        }
    }
    fn cite(key: &str) -> Cite {
        Cite {
            key: key.into(),
            ..Cite::default()
        }
    }
    fn page(value: &str) -> Option<Locator> {
        Some(Locator {
            term: LocatorTerm::Page,
            value: value.into(),
        })
    }

    #[test]
    fn markers_read_every_form_ibis_pastes() {
        let text = "As shown [@vale2024, p. 12], and [see @fen2023, ch. 3; -@vale2024].";
        let found = read(text);
        let [Found::Marker(first), Found::Marker(second)] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(&text[first.start..first.end], "[@vale2024, p. 12]");
        assert_eq!(
            first.cites,
            [Cite {
                locator: page("12"),
                ..cite("vale2024")
            }]
        );
        assert_eq!(&text[second.start..second.end], "[see @fen2023, ch. 3; -@vale2024]");
        assert_eq!(second.cites[0].prefix, "see");
        assert_eq!(
            second.cites[0].locator.as_ref().map(|l| l.term),
            Some(LocatorTerm::Chapter)
        );
        assert!(second.cites[1].suppress_author);

        let narrative = only("@vale2024 [p. 4] argues.");
        assert!(narrative.narrative);
        assert_eq!((narrative.start, narrative.end), (0, 16));
        assert_eq!(narrative.cites[0].locator, page("4"));
        let narrative = only("as @vale2024.");
        assert_eq!(&"as @vale2024."[narrative.start..narrative.end], "@vale2024");

        // Ibis's own escaping of a suffix and a braced locator.
        assert_eq!(
            only("[@a, {}see note]").cites[0],
            Cite {
                suffix: "see note".into(),
                comma: true,
                ..cite("a")
            }
        );
        assert_eq!(
            only("[@a, {pp. 3-4}, and passim]").cites[0],
            Cite {
                locator: page("3-4"),
                suffix: "and passim".into(),
                comma: true,
                ..cite("a")
            }
        );
        assert_eq!(only("[@{odd key}]").cites[0].key, "odd key");
        for (text, term, value, suffix, comma) in [
            ("[@a, 1045]", LocatorTerm::Page, "1045", "", false),
            ("[@a, pp. 12, 14, and 20]", LocatorTerm::Page, "12, 14", "and 20", true),
            (
                "[@a, p. 12 emphasis added]",
                LocatorTerm::Page,
                "12",
                "emphasis added",
                false,
            ),
            (
                "[@a, p. 12, emphasis [mine]]",
                LocatorTerm::Page,
                "12",
                "emphasis [mine]",
                true,
            ),
            (
                r"[@a, {p. 12}, emphasis \[mine\]]",
                LocatorTerm::Page,
                "12",
                "emphasis [mine]",
                true,
            ),
            ("[@a, sec. 2.1]", LocatorTerm::Section, "2.1", "", false),
            (
                "[@a, {sec. 2.1}, emphasis added]",
                LocatorTerm::Section,
                "2.1",
                "emphasis added",
                true,
            ),
            ("[@a, {p. e123}, see note]", LocatorTerm::Page, "e123", "see note", true),
            ("[@a, p. S12--S14]", LocatorTerm::Page, "S12-S14", "", false),
            (
                "[@a, p. 3, 2nd paragraph]",
                LocatorTerm::Page,
                "3",
                "2nd paragraph",
                true,
            ),
            ("@a [p. 12f.]", LocatorTerm::Page, "12f.", "", false),
        ] {
            let read = &only(text).cites[0];
            let expected = Cite {
                locator: Some(Locator {
                    term,
                    value: value.into(),
                }),
                suffix: suffix.into(),
                comma,
                ..cite("a")
            };
            assert_eq!(*read, expected, "{text}");
        }
    }

    #[test]
    fn prose_is_left_alone_and_damaged_markers_are_problems() {
        for prose in ["write to a@b.example", "[a note]", "costs \\@ 5", "[[@a] around]"] {
            assert!(
                read(prose)
                    .iter()
                    .all(|found| matches!(found, Found::Marker(m) if m.cites[0].key == "a")),
                "{prose}"
            );
        }
        let kinds = |text: &str| {
            read(text)
                .into_iter()
                .map(|found| match found {
                    Found::Problem(problem) => Some(problem.kind),
                    Found::Marker(_) => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds("[@a; see]"), [Some(ScanProblem::WithoutKey)]);
        assert_eq!(kinds("[@a @b]"), [Some(ScanProblem::TwoKeys)]);
        assert_eq!(kinds("[@a, {here}]"), [Some(ScanProblem::Locator)]);
        assert_eq!(kinds("[@a, p. 3 and on"), [Some(ScanProblem::Unclosed)]);
        // A half-open interval, a link by other words and a note are no citations.
        assert_eq!(kinds("on [0, 1) it holds [@a, p. 3], and @b agrees"), [None, None]);
        assert_eq!(kinds("see [[@a|Vale]] and [[@a#Notes|there]]"), []);
        let note = only("A claim.^[See @a, p. 3]");
        assert!(note.narrative && note.cites == [cite("a")]);
        assert_eq!(kinds(&"[ ".repeat(200_000)), [Some(ScanProblem::TooLong)]);
        assert_eq!(kinds(&"[".repeat(200_000)), []);
    }

    #[test]
    fn marker_reading_waits_for_the_consumer_before_allocating_the_next_marker() {
        let text = format!("[@a] [@{}]", "b".repeat(512));
        let cancelled = std::cell::Cell::new(false);
        let stop = || cancelled.get();
        let mut work = Work::new(text.len(), &stop);
        let mut stream = super::read(&text, &mut work);
        assert!(matches!(stream.next(), Some(Found::Marker(marker)) if marker.cites[0].key == "a"));
        cancelled.set(true);
        assert!(matches!(stream.next(), Some(Found::Problem(problem)) if problem.kind == ScanProblem::TooLong));
        assert_eq!(stream.next(), None);
    }
}

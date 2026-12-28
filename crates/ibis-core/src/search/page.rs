//! Reading order and geometry share a coordinate system. A byte in the
//! comparison text names both a byte in the reading and a PDF character.
use super::{UnicodeNormalization, is_cjk_char};
use crate::model::is_hidden;
use std::{collections::HashSet, convert::Infallible, ops::Range};

mod wording;

/// A place to inspect in a current edition. Even an exact candidate carries
/// no authority to cite or reopen a file.
#[derive(Debug, PartialEq, Eq)]
pub struct QuoteCandidate {
    pub chars: Range<usize>,
    pub bytes: Range<usize>,
    /// Keep the spelling restored at a discretionary line break.
    pub quote: String,
    pub exact: bool,
}

#[derive(Default)]
pub struct PageWords {
    pub text: String,
    folded: String,
    origins: Vec<(u32, u32)>,
    breaks: Vec<usize>,
}

impl QuoteCandidate {
    /// Mark the occurrence in its own surroundings, including when two
    /// identical quotations occur in a single sentence.
    pub fn context(&self, page: &PageWords) -> String {
        let before = &page.text[..self.bytes.start];
        let after = &page.text[self.bytes.end..];
        let start = before.char_indices().rev().nth(35).map_or(0, |(at, _)| at);
        let end = after.char_indices().nth(36).map_or(after.len(), |(at, _)| at);
        format!(
            "{}{}“{}”{}{}",
            if start == 0 { "" } else { "…" },
            &before[start..],
            self.quote,
            &after[..end],
            if end == after.len() { "" } else { "…" }
        )
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
    }
}

pub struct PageMatch {
    pub chars: Range<usize>,
    pub bytes: Range<usize>,
    pub quote: String,
}

fn keep_hyphen(before: &str, after: &str, spellings: &HashSet<String>) -> bool {
    // Only a word is ever divided: "1990-1995" and "Anglo-American" are not.
    let (Some(last), Some(first)) = (before.chars().next_back(), after.chars().next()) else {
        return true;
    };
    if !last.is_alphabetic() || !first.is_alphabetic() || last.is_lowercase() && first.is_uppercase() {
        return true;
    }
    let left = before
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let right = after
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if spellings.contains(&format!("{left}{right}")) {
        return false;
    }
    spellings.contains(&format!("{left}-{right}"))
        || (matches!(
            left.as_str(),
            "well" | "self" | "half" | "cross" | "long" | "short" | "high" | "low" | "two" | "three"
        ) && right.chars().count() >= 4)
}

impl PageWords {
    /// Physical lines for the extractor and Read. PDFium can supply
    /// either a break marker alone or a marker followed by CRLF.
    pub fn lines(chars: impl Iterator<Item = char>) -> String {
        Self::physical_lines(chars, |_| {})
    }

    fn physical_lines(chars: impl Iterator<Item = char>, mut origin: impl FnMut(usize)) -> String {
        let mut text = String::new();
        let mut chars = chars.enumerate().peekable();
        while let Some((i, c)) = chars.next() {
            let next = chars.peek().map(|&(_, c)| c);
            let mut emit = |ch| {
                origin(i);
                text.push(ch);
            };
            match c {
                '\r' if next == Some('\n') => (),
                '\r' => emit('\n'),
                '\u{2}' | '\u{fffe}' => {
                    emit('-');
                    if !matches!(next, Some('\n' | '\r')) {
                        emit('\n');
                    }
                }
                '\u{c}' => emit(' '),
                '\u{fb00}'..='\u{fb06}' => [c].into_iter().nfkc().for_each(emit),
                _ if !is_hidden(c) => emit(c),
                _ => (),
            }
        }
        text
    }

    /// Compare the same physical lines as Read, then map the verified range
    /// back to PDF characters. A highlight must never cut through a ligature.
    pub fn quote_on_pdf(raw: &str, quote: &str) -> Option<Range<usize>> {
        let mut origins = Vec::with_capacity(raw.len());
        let lines = Self::physical_lines(raw.chars(), |i| origins.push(i));
        let range = Self::new(&lines).unique_quote(quote)?.chars;
        let splits = |at: usize| at > 0 && at < origins.len() && origins[at - 1] == origins[at];
        if splits(range.start) || splits(range.end) {
            return None;
        }
        Some(origins[range.start]..origins[range.end - 1] + 1)
    }

    pub fn selection(raw: &str, range: Range<usize>) -> String {
        let page = Self::new(raw);
        page.text[page.bytes(&range)].trim().to_owned()
    }

    /// Where characters of the page are in the reading text.
    pub fn bytes(&self, chars: &Range<usize>) -> Range<usize> {
        let byte = |at| {
            let n = self.origins.partition_point(|&(_, i)| (i as usize) < at);
            self.origins.get(n).map_or(self.text.len(), |&(b, _)| b as usize)
        };
        byte(chars.start)..byte(chars.end)
    }

    pub fn new(raw: &str) -> Self {
        let Ok(page) = Self::try_new(raw, || Ok::<(), Infallible>(()));
        page
    }

    /// Stop during long whole-book passes, before publishing a partial index.
    pub fn try_new<E>(raw: &str, check: impl Fn() -> Result<(), E>) -> Result<Self, E> {
        let mut page = Self::default();
        page.origins.reserve(raw.len() + 1);
        let mut lines = 0;
        let mut space = false;
        let mut soft = None;
        let mut prev = ' ';
        let mut spellings = None;
        let mut longest = 0;
        for (n, line) in raw.split(['\n', '\r', '\u{2}', '\u{fffe}']).enumerate() {
            if n.is_multiple_of(256) {
                check()?;
            }
            longest = longest.max(line.trim().chars().count());
        }
        let mut line_start = 0;
        let mut short = false;
        let mut chars = raw.char_indices().enumerate().peekable();
        while let Some((i, (byte, c))) = chars.next() {
            if i.is_multiple_of(4096) {
                check()?;
            }
            if c == '\r' && chars.peek().is_some_and(|&(_, (_, c))| c == '\n') {
                continue;
            }
            if matches!(c, '\n' | '\r' | '\u{2}' | '\u{fffe}') {
                short = raw[line_start..byte].trim().chars().count() * 5 < longest * 4;
                line_start = byte + c.len_utf8();
            }
            match c {
                '\u{2}' | '\u{fffe}' | '\u{ad}' => {
                    soft = Some((i, c));
                    continue;
                }
                '\r' | '\n' => {
                    lines += 1;
                    continue;
                }
                _ if c.is_whitespace() => {
                    space = true;
                    continue;
                }
                _ if is_hidden(c) => continue,
                _ => (),
            }
            let printed = lines == 1
                && matches!(prev, '-' | '‐')
                && c.is_alphabetic()
                && page.text[..page.text.len() - prev.len_utf8()].ends_with(char::is_alphabetic);
            if printed || soft.is_some() {
                let mark = soft.take();
                if let Some((index, '\u{ad}')) = mark {
                    // Keep the optional break in the search mapping only.
                    let at = page.text.len();
                    page.breaks.push(at);
                    page.push('-', index);
                    page.text.truncate(at);
                } else {
                    let words = if let Some(words) = &spellings {
                        words
                    } else {
                        let mut words = HashSet::new();
                        for (n, word) in raw
                            .split(|c: char| !c.is_alphabetic() && !matches!(c, '-' | '‐' | '‑'))
                            .enumerate()
                        {
                            if n.is_multiple_of(1024) {
                                check()?;
                            }
                            if !word.is_empty() {
                                let word = word.to_lowercase();
                                words.insert(if word.contains(['‐', '‑']) {
                                    word.replace(['‐', '‑'], "-")
                                } else {
                                    word
                                });
                            }
                        }
                        spellings.insert(words)
                    };
                    let at = page.text.len() - if printed { prev.len_utf8() } else { 0 };
                    let keep = keep_hyphen(&page.text[..at], &raw[byte..], words);
                    page.breaks.push(at);
                    if !printed && let Some((index, _)) = mark {
                        page.push('-', index);
                    }
                    if !keep {
                        page.text.truncate(at);
                    }
                }
            } else if (space || lines > 0)
                && !page.text.is_empty()
                && !(lines == 1 && is_cjk_char(prev) && is_cjk_char(c))
            {
                page.origins.push((page.text.len() as u32, (i - 1) as u32));
                page.folded.push(' ');
                page.text.push_str(match lines {
                    0 => " ",
                    1 if short && matches!(prev, '.' | '!' | '?') && c.is_uppercase() => "\n",
                    1 => " ",
                    _ => "\n\n",
                });
            }
            lines = 0;
            space = false;
            if ('\u{fb00}'..='\u{fb06}').contains(&c) {
                for letter in [c].into_iter().nfkc() {
                    page.push(letter, i);
                }
            } else {
                page.push(c, i);
            }
            prev = c;
        }
        page.origins.push((page.text.len() as u32, raw.chars().count() as u32));
        Ok(page)
    }

    fn push(&mut self, c: char, i: usize) {
        let origin = (self.text.len() as u32, i as u32);
        self.text.push(c);
        if c.is_ascii() {
            self.folded.push(c.to_ascii_lowercase());
            self.origins.push(origin);
            return;
        }
        let plain = match c {
            '‘' | '’' | '‛' | '′' | 'ʼ' => '\'',
            '“' | '”' | '„' | '‟' | '″' | '«' | '»' => '"',
            '‐'..='―' | '−' => '-',
            _ => c,
        };
        self.folded
            .extend([plain].into_iter().nfkc().flat_map(char::to_lowercase));
        self.origins.resize(self.folded.len(), origin);
    }

    pub fn query(text: &str) -> String {
        Self::new(text).folded
    }

    /// Locate the original wording first, including overlapping occurrences.
    /// A changed word, case or punctuation is only a suggestion for review.
    pub fn quote_candidates(&self, original: &str, limit: usize, stop: &dyn Fn() -> bool) -> Vec<QuoteCandidate> {
        self.quote_candidates_after(original, 0, limit, stop)
    }

    /// A quotation must not begin or end inside a word or decimal number.
    /// The offset is a byte boundary in the normalized page text.
    pub fn inside_word(&self, at: usize) -> bool {
        let part = |c: char| c.is_alphanumeric() && !is_cjk_char(c);
        let (left, right) = self.text.split_at(at);
        left.ends_with(part) && right.starts_with(part)
            || left.ends_with(char::is_numeric)
                && right
                    .strip_prefix(['.', ','])
                    .is_some_and(|tail| tail.starts_with(char::is_numeric))
            || right.starts_with(char::is_numeric)
                && left
                    .strip_suffix(['.', ','])
                    .is_some_and(|head| head.ends_with(char::is_numeric))
    }

    /// When searching two consecutive pages, only count matches that reach
    /// the second. The first page has already had its own result budget.
    pub fn quote_candidates_after(
        &self,
        original: &str,
        after: usize,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> Vec<QuoteCandidate> {
        let wanted = Self::new(original);
        let mut found = Vec::new();
        let mut from = 0;
        let mut exact_count = 0;
        while exact_count < limit && !wanted.folded.is_empty() && !stop() {
            let Some(hit) = self.matches_until(&wanted.folded, from..usize::MAX, stop).next() else {
                break;
            };
            from = hit.chars.start + 1;
            if hit.chars.end <= after || self.inside_word(hit.bytes.start) || self.inside_word(hit.bytes.end) {
                continue;
            }
            let exact = hit.quote.split_whitespace().eq(wanted.text.split_whitespace());
            if found.len() == limit {
                if !exact {
                    continue;
                }
                // A later exact occurrence displaces an earlier difference in case.
                if let Some(i) = found.iter().rposition(|hit: &QuoteCandidate| !hit.exact) {
                    found.remove(i);
                }
            }
            exact_count += usize::from(exact);
            found.push(QuoteCandidate {
                exact,
                quote: hit.quote,
                chars: hit.chars,
                bytes: hit.bytes,
            });
        }
        if found.len() < limit {
            let literal = found.len();
            let mut covered = 0;
            for span in wording::nearby(self, &wanted, stop) {
                // A compatibility expansion can contain punctuation inside one PDF character.
                let splits = |i: usize| i > 0 && self.origins[i - 1].1 == self.origins[i].1;
                if splits(span.start) || splits(span.end) {
                    continue;
                }
                let bytes = self.origins[span.start].0 as usize..self.origins[span.end].0 as usize;
                if bytes.start < covered || self.inside_word(bytes.start) || self.inside_word(bytes.end) {
                    continue;
                }
                let at = found[..literal].partition_point(|hit| hit.bytes.end <= bytes.start);
                if found[..literal].get(at).is_some_and(|hit| hit.bytes.start < bytes.end) {
                    continue;
                }
                let chars = self.source(bytes.clone());
                if chars.end <= after {
                    continue;
                }
                covered = bytes.end;
                found.push(QuoteCandidate {
                    chars,
                    quote: self.text[bytes.clone()].to_owned(),
                    bytes,
                    exact: false,
                });
                if found.len() == limit {
                    break;
                }
            }
        }
        found.sort_by_key(|hit| (!hit.exact, hit.bytes.start));
        found
    }

    /// A verified quotation must keep its wording and identify one passage.
    /// Restart one character after the first start: matches() skips overlaps.
    pub fn unique_quote(&self, quote: &str) -> Option<PageMatch> {
        let query = Self::query(quote);
        let hit = self.matches(&query).next()?;
        if hit.quote != quote
            || self
                .matches_starting_in(&query, hit.chars.start + 1..usize::MAX)
                .next()
                .is_some()
        {
            return None;
        }
        Some(hit)
    }

    pub(super) fn source(&self, bytes: Range<usize>) -> Range<usize> {
        let at = |n| self.origins.partition_point(|&(b, _)| (b as usize) < n);
        self.origins[at(bytes.start)].1 as usize..self.origins[at(bytes.end) - 1].1 as usize + 1
    }

    pub(super) fn broken(&self, at: usize) -> bool {
        self.breaks.binary_search(&at).is_ok()
    }

    /// A printed line-end hyphen may belong to either spelling, independently
    /// of any other break in the same quotation.
    pub fn matches<'a>(&'a self, query: &'a str) -> impl Iterator<Item = PageMatch> + 'a {
        self.matches_starting_in(query, 0..usize::MAX)
    }

    /// Limit candidate starts in source characters. A match may finish beyond the range.
    pub fn matches_starting_in<'a>(
        &'a self,
        query: &'a str,
        starts: Range<usize>,
    ) -> impl Iterator<Item = PageMatch> + 'a {
        self.matches_until(query, starts, &|| false)
    }

    /// Poll even when no candidate starts with the requested letter.
    pub fn matches_until<'a>(
        &'a self,
        query: &'a str,
        starts: Range<usize>,
        stop: &'a dyn Fn() -> bool,
    ) -> impl Iterator<Item = PageMatch> + 'a {
        let offset_at = |at| {
            self.origins
                .partition_point(|&(_, i)| (i as usize) < at)
                .min(self.folded.len())
        };
        let offset = offset_at(starts.start);
        let limit = offset_at(starts.end).max(offset);
        let mut covered = offset;
        let first = query.chars().next().unwrap_or('\0');
        // Split only the search for starts. A match can cross the boundary.
        const BLOCK: usize = 16 * 1024;
        (offset..limit)
            .step_by(BLOCK)
            .take_while(move |_| !stop())
            .flat_map(move |at| {
                let boundary = |mut at| {
                    while !self.folded.is_char_boundary(at) {
                        at += 1;
                    }
                    at
                };
                let left = boundary(at);
                let right = boundary(limit.min(at + BLOCK));
                self.folded[left..right]
                    .match_indices(first)
                    .map(move |(i, _)| left + i)
            })
            .filter_map(move |start| {
                if start < covered || start > 0 && self.origins[start - 1].1 == self.origins[start].1 {
                    return None;
                }
                let mut end = start;
                let mut edits = vec![];
                let mut moved = false;
                let mut crossed = false;
                let mut wanted = query.bytes().peekable();
                while let (Some(&q), Some(&b)) = (wanted.peek(), self.folded.as_bytes().get(end)) {
                    if b == b'-' && self.broken(self.origins[end].0 as usize) {
                        crossed = true;
                        let printed = self.origins[end].0 != self.origins[end + 1].0;
                        if printed != (q == b) {
                            edits.push((self.origins[end].0 as usize, printed));
                        }
                    } else if q == b'-' && b != q && end > start {
                        // The same word can break elsewhere in another edition.
                        moved = true;
                        wanted.next();
                        continue;
                    } else if q != b {
                        break;
                    }
                    if q == b {
                        wanted.next();
                    }
                    end += 1;
                }
                if (moved && !crossed) || wanted.peek().is_some() || self.origins[end - 1].1 == self.origins[end].1 {
                    return None;
                }
                covered = end;
                let bytes = self.origins[start].0 as usize..self.origins[end].0 as usize;
                let mut quote = self.text[bytes.clone()].to_owned();
                for (at, printed) in edits.into_iter().rev() {
                    if printed {
                        quote.remove(at - bytes.start);
                    } else {
                        quote.insert(at - bytes.start, '-');
                    }
                }
                Some(PageMatch {
                    chars: self.origins[start].1 as usize..self.origins[end - 1].1 as usize + 1,
                    bytes,
                    quote,
                })
            })
    }
}

#[test]
fn bounded_starts_allow_the_whole_last_match() {
    let page = PageWords::new("Été harbour harbour");
    assert!(page.matches_starting_in("harbour", 0..4).next().is_none());
    let mut hits = page.matches_starting_in("harbour", 1..5);
    assert_eq!(hits.next().unwrap().chars, 4..11);
    assert!(hits.next().is_none());
}

#[test]
fn whole_characters_survive_folding() {
    for (page, query, expected) in [
        ("İ ﬁne", "i\u{307} fine", "İ fine"),
        ("Árbol — صباح", "árbol - صباح", "Árbol — صباح"),
        ("non‑breaking", "non-breaking", "non‑breaking"),
        ("汉\n字", "汉字", "汉字"),
        ("repre\u{ad}\nsentative", "representative", "representative"),
        (
            "well-\nknown repre-\nsentative",
            "well-known representative",
            "well-known representative",
        ),
    ] {
        let words = PageWords::new(page);
        let hit = words.matches(query).next().unwrap();
        assert_eq!(hit.chars, 0..page.chars().count());
        assert_eq!(hit.quote, expected);
    }
    assert!(PageWords::new("").matches("x").next().is_none());
    assert!(PageWords::new("İ").matches("i").next().is_none());
}

#[test]
fn page_evidence_decides_compounds() {
    for (raw, expected) in [
        ("well\u{2}known", "well-known"),
        ("repre\u{2}sentative", "representative"),
        ("long\u{2}er low\u{2}er high\u{2}est", "longer lower highest"),
        ("well\u{ad}known", "wellknown"),
        (
            "1990\u{2}1995 Anglo\u{2}American CO\u{2}2",
            "1990-1995 Anglo-American CO-2",
        ),
        ("HAR\u{2}BOUR", "HARBOUR"),
        ("well\u{fffe}known wellknown", "wellknown wellknown"),
        ("co-\noperate co-operate", "co-operate co-operate"),
    ] {
        assert_eq!(PageWords::new(raw).text, expected);
    }
    assert_eq!(
        PageWords::selection("co\u{2}operate and co-operate", 0..10),
        "co-operate"
    );
}

#[test]
fn only_short_sentence_lines_break_paragraphs() {
    let raw = "Full line.\r\nNext one.\nEnd.\nLast line.\n\nNew.";
    assert_eq!(
        PageWords::selection(raw, 0..raw.chars().count()),
        "Full line. Next one. End.\nLast line.\n\nNew."
    );
}

#[test]
fn long_book_work_can_stop_even_when_there_is_no_hit() {
    use std::cell::Cell;
    let polls = Cell::new(0);
    let stop = || {
        polls.set(polls.get() + 1);
        polls.get() > 2
    };
    let raw = format!("{}été at dawn {}", "a".repeat(16383), "b".repeat(50000));
    let check = || if stop() { Err("cancelled") } else { Ok(()) };
    assert!(matches!(PageWords::try_new(&raw, check), Err("cancelled")));
    let book = PageWords::new(&raw);
    assert_eq!(book.matches("été at dawn").count(), 1);
    polls.set(0);
    assert_eq!(book.matches_until("z", 0..usize::MAX, &stop).count(), 0);
    assert_eq!(polls.get(), 3);
}

#[test]
fn quotation_candidates_keep_the_actual_words_and_distinct_occurrences() {
    let page = PageWords::new("Été. The boats reached port. The ships reached port. The ships reached port.");
    let found = page.quote_candidates("The ships reached port", 10, &|| false);
    assert_eq!(found.len(), 3);
    assert!(found[0].exact && found[1].exact && !found[2].exact);
    assert!(found[0].chars.end < found[1].chars.start);
    assert_eq!(&page.text[found[2].bytes.clone()], "The boats reached port");
    assert_eq!(found[2].chars.start, 5);
    assert!(
        page.quote_candidates("the ships reached port", 10, &|| false)
            .iter()
            .all(|hit| !hit.exact)
    );
    assert!(page.quote_candidates("The ships reached port", 10, &|| true).is_empty());
    assert!(page.quote_candidates("ship", 10, &|| false).is_empty());
    assert!(PageWords::new("sea sea Sea").quote_candidates("Sea", 1, &|| false)[0].exact);
    let measure = PageWords::new("Depth increased to 3.45 feet");
    assert!(
        !measure
            .quote_candidates("Depth increased to 3", 10, &|| false)
            .iter()
            .any(|hit| hit.exact)
    );
    assert!(measure.quote_candidates("45 feet", 10, &|| false).is_empty());
    assert_eq!(
        PageWords::new("ten ten ten")
            .quote_candidates("ten ten", 10, &|| false)
            .len(),
        2
    );
    assert!(
        PageWords::new("The ﬁsh swam off-\nshore").quote_candidates("The fish swam offshore", 1, &|| false)[0].exact
    );
}

#[test]
fn recovering_quotations_keeps_wrapped_words_and_only_one_suggestion_per_occurrence() {
    let page = PageWords::new("Été. The surprisingly effi-\ncient lantern warms the room.");
    let hits = page.quote_candidates("The surprisingly efficient lantern warms our room", 10, &|| false);
    assert_eq!(hits.len(), 1);
    assert!(!hits[0].exact);
    assert_eq!(hits[0].quote, "The surprisingly efficient lantern warms the room");
    assert_eq!(
        hits[0].chars,
        5.."Été. The surprisingly effi-\ncient lantern warms the room"
            .chars()
            .count()
    );
    let page = PageWords::new("An anti-\ninflammatory effect");
    let hits = page.quote_candidates("anti-inflammatory", 10, &|| false);
    assert!(hits[0].exact);
    assert_eq!(hits[0].quote, "anti-inflammatory");
    assert!(hits[0].context(&page).contains("“anti-inflammatory”"));
    for compound in ["well-known", "well-\nknown"] {
        let page = PageWords::new(&format!("A {compound} lantern warms the room."));
        let hits = page.quote_candidates("A well-known lantern warms our room", 10, &|| false);
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].exact);
        assert_eq!(hits[0].quote, "A well-known lantern warms the room");
    }
    let page = PageWords::new("The old ships reached port. The tall ships reached port.");
    let hits = page.quote_candidates("The ships reached port", 10, &|| false);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].quote, "The old ships reached port");
    assert_eq!(hits[1].quote, "The tall ships reached port");
}

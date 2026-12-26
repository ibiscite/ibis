//! Reading order and geometry share a coordinate system. A byte in the
//! comparison text names both a byte in the reading and a PDF character.
use super::{UnicodeNormalization, is_cjk_char};
use crate::model::is_hidden;
use std::{collections::HashSet, ops::Range};

#[derive(Default)]
pub struct PageWords {
    pub text: String,
    folded: String,
    origins: Vec<(u32, u32)>,
    breaks: Vec<usize>,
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
        let mut text = String::new();
        let mut chars = chars.peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' if chars.peek() == Some(&'\n') => (),
                '\r' => text.push('\n'),
                '\u{2}' | '\u{fffe}' => {
                    text.push('-');
                    if !matches!(chars.peek(), Some('\n' | '\r')) {
                        text.push('\n');
                    }
                }
                '\u{c}' => text.push(' '),
                '\u{fb00}'..='\u{fb06}' => text.extend([c].into_iter().nfkc()),
                _ if !is_hidden(c) => text.push(c),
                _ => (),
            }
        }
        text
    }

    pub fn selection(raw: &str, range: Range<usize>) -> String {
        let page = Self::new(raw);
        let byte = |at| {
            let n = page.origins.partition_point(|&(_, i)| (i as usize) < at);
            page.origins.get(n).map_or(page.text.len(), |&(b, _)| b as usize)
        };
        page.text[byte(range.start)..byte(range.end)].trim().to_owned()
    }

    pub fn new(raw: &str) -> Self {
        let mut page = Self::default();
        page.origins.reserve(raw.len() + 1);
        let mut lines = 0;
        let mut space = false;
        let mut soft = None;
        let mut prev = ' ';
        let mut spellings = None;
        let longest = raw
            .split(['\n', '\r', '\u{2}', '\u{fffe}'])
            .map(|line| line.trim().chars().count())
            .max()
            .unwrap_or_default();
        let mut line_start = 0;
        let mut short = false;
        let mut chars = raw.char_indices().enumerate().peekable();
        while let Some((i, (byte, c))) = chars.next() {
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
                    let words = spellings.get_or_insert_with(|| {
                        raw.replace(['‐', '‑'], "-")
                            .split(|c: char| !c.is_alphabetic() && c != '-')
                            .filter(|w| !w.is_empty())
                            .map(str::to_lowercase)
                            .collect()
                    });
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
        page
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
        let offset_at = |at| {
            self.origins
                .partition_point(|&(_, i)| (i as usize) < at)
                .min(self.folded.len())
        };
        let offset = offset_at(starts.start);
        let limit = offset_at(starts.end).max(offset);
        let mut covered = offset;
        let first = query.chars().next().unwrap_or('\0');
        self.folded[offset..limit]
            .match_indices(first)
            .filter_map(move |(start, _)| {
                let start = start + offset;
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

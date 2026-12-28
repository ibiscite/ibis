//! Reading a locator a person typed, for all 29 CSL locator types: at the end of
//! a search (`smith 2020 p 45`, `garcia, 12-14`) or on its own (`chap. 3`).
//!
//! Only these forms are read, so a plain search is never changed by guesswork:
//! - a label and a value: `p 45`, `p. 45`, `chap. 3`, `§ 2`, `s.v. ratio`;
//! - a full label word joined to its value, as Zotero accepts: `page123`,
//!   `chapter3`, `chap12` (short labels never join: `p53` is a protein);
//! - a label and quoted text, for textual locators: `note "the epigraph"`;
//! - plain page numbers at the end: after a comma (`garcia, 5`), or after a
//!   space when they have two digits or more or are a range (`vale 417`,
//!   `garcia 12-14`); never a four-digit number, which is most likely a year.
//!
//! Abbreviations that are also ordinary words (`no`, `art`, `para`, `n`, `op`)
//! count only with a period. The caller shows what was read (`typed`) so the
//! person can undo it.

use crate::contract::{Locator, LocatorTerm};

/// A search with a locator split off its end.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrailingLocator {
    /// What remains to search for.
    pub search: String,
    pub locator: Locator,
    /// The text read as the locator, exactly as typed.
    pub typed: String,
}

/// Longer text is searched as written; no locator is that long.
pub const MAX_LOCATOR_LEN: usize = 64;

/// What a label accepts as its value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    /// Numbers, ranges and Roman numerals, in lists.
    Numbers,
    /// Also single letters, as in `appendix B`.
    Lettered,
    /// Clock times, as in `timestamp 1:02:03-1:05`.
    Time,
    /// Any short text, as in `s.v. ratio`.
    Text,
}

struct Label {
    term: LocatorTerm,
    /// Whole words, singular and plural; these may join their value.
    words: &'static [&'static str],
    /// Abbreviations, read with or without a period.
    short: &'static [&'static str],
    /// Abbreviations that are also ordinary words, read only with a period.
    dotted: &'static [&'static str],
    value: Value,
}

const fn label(term: LocatorTerm, words: &'static [&'static str], short: &'static [&'static str]) -> Label {
    Label {
        term,
        words,
        short,
        dotted: &[],
        value: Value::Numbers,
    }
}

/// English terms and abbreviations from the CSL `en-US` locale, plus common
/// variants. `c.` (canon) is left out because it usually means circa, and `v.`
/// means verse, never version.
const LABELS: [Label; 29] = {
    use LocatorTerm::*;
    [
        label(Act, &["act", "acts"], &[]),
        Label {
            short: &[],
            dotted: &["app", "apps"],
            value: Value::Lettered,
            ..label(Appendix, &["appendix", "appendices", "appendixes"], &[])
        },
        Label {
            dotted: &["art", "arts"],
            ..label(ArticleLocator, &["article", "articles"], &[])
        },
        label(Book, &["book", "books"], &["bk", "bks"]),
        label(Canon, &["canon", "canons"], &[]),
        label(Chapter, &["chapter", "chapters", "chap"], &["ch", "chaps"]),
        label(Column, &["column", "columns"], &["col", "cols"]),
        label(Elocation, &["location", "locations"], &["loc", "locs"]),
        label(Equation, &["equation", "equations"], &["eq", "eqs"]),
        label(Figure, &["figure", "figures"], &["fig", "figs"]),
        label(Folio, &["folio", "folios"], &["fol", "fols"]),
        Label {
            dotted: &["no", "nos"],
            ..label(Issue, &["issue", "issues"], &[])
        },
        label(Line, &["line", "lines"], &["l", "ll"]),
        Label {
            dotted: &["n"],
            ..label(Note, &["note", "notes"], &["nn", "fn"])
        },
        Label {
            dotted: &["op", "opp"],
            ..label(Opus, &["opus", "opera"], &[])
        },
        label(Page, &["page", "pages"], &["p", "pp", "pg", "pgs"]),
        Label {
            dotted: &["para"],
            ..label(Paragraph, &["paragraph", "paragraphs"], &["paras"])
        },
        label(Part, &["part", "parts"], &["pt", "pts"]),
        Label {
            dotted: &["r", "rr"],
            ..label(Rule, &["rule", "rules"], &[])
        },
        label(Scene, &["scene", "scenes"], &["sc", "scs"]),
        label(Section, &["section", "sections"], &["sec", "sect", "secs"]),
        Label {
            value: Value::Text,
            ..label(SubVerbo, &[], &[])
        },
        Label {
            value: Value::Lettered,
            ..label(Supplement, &["supplement", "supplements"], &["supp", "supps"])
        },
        label(Table, &["table", "tables"], &["tbl", "tbls"]),
        Label {
            value: Value::Time,
            ..label(Timestamp, &["timestamp", "time"], &[])
        },
        Label {
            dotted: &["tit"],
            ..label(TitleLocator, &["title", "titles"], &[])
        },
        label(Verse, &["verse", "verses"], &["v", "vv"]),
        label(Version, &["version", "versions"], &[]),
        label(Volume, &["volume", "volumes"], &["vol", "vols"]),
    ]
};

/// A short English label for `term`, as a reader writes it before a value:
/// "ch.", "fig.", "s.v."; empty for a timestamp.
pub fn short_label(term: LocatorTerm) -> String {
    match term {
        LocatorTerm::SubVerbo => return "s.v.".into(),
        LocatorTerm::Timestamp => return String::new(),
        _ => {}
    }
    let Some(label) = LABELS.iter().find(|label| label.term == term) else {
        return String::new();
    };
    label
        .short
        .first()
        .or_else(|| label.dotted.first())
        .map(|short| format!("{short}."))
        .or_else(|| label.words.first().map(|word| (*word).to_owned()))
        .unwrap_or_default()
}

/// Read `text` as a whole locator, such as `pp. 12-14` or `chap12`.
pub fn parse(text: &str) -> Option<Locator> {
    let text = text.trim();
    (text.len() <= MAX_LOCATOR_LEN).then(|| read(text, false)).flatten()
}

/// Read a locator given on its own, as a person writes one: everything [`parse`]
/// reads, and bare pages such as `12-14`.
pub fn read_given(text: &str) -> Option<Locator> {
    [format!("x {text}"), format!("x, {text}")]
        .iter()
        .filter_map(|query| parse_trailing(query))
        .find(|split| split.search == "x")
        .map(|split| split.locator)
}

/// Read the place a document's citation gives, where it is known to stand, and
/// what follows it: `pp. 12, 14, and 20` is pages 12 and 14, then `, and 20`.
/// There, a label makes a place of printed values a search leaves alone, such
/// as `sec. 2.1`, `p. S12` or `12f.`, and any bare number is a page.
pub fn read_leading(text: &str) -> Option<(Locator, &str)> {
    let text = text.trim_start();
    let (term, kind, rest) = match find_label(text) {
        Some((label, rest)) => (label.term, label.value, rest.trim_start()),
        None if text.starts_with(char::is_numeric) => (LocatorTerm::Page, Value::Numbers, text),
        None => return None,
    };
    let labelled = rest.len() < text.len();
    let printed = |value: &str| match kind {
        Value::Text => false,
        Value::Time => is_value(value, kind),
        _ => value.split([',', '&']).all(|item| {
            is_range(item.trim(), kind)
                || labelled
                    && term == LocatorTerm::Page
                    && (prefixed_page(item.trim()) || prefixed_range(item.trim()).is_some())
                || labelled && item.split(['-', '–', '—']).count() <= 2 && item.split(['-', '–', '—']).all(is_printed)
        }),
    };
    let ends = rest
        .char_indices()
        .filter(|(at, c)| *at <= MAX_LOCATOR_LEN && (c.is_whitespace() || *c == ','))
        .map(|(at, _)| at)
        .chain((rest.len() <= MAX_LOCATOR_LEN).then_some(rest.len()));
    let (end, value) = ends
        .take(24)
        .filter_map(|end| {
            // Pandoc and LaTeX write a range's dash as two or three hyphens.
            let value = rest[..end].trim_end().replace("---", "-").replace("--", "-");
            (printed(&value) && !(ends_in_word(&value) && !rest[end..].trim().is_empty())).then_some((end, value))
        })
        .last()?;
    Some((Locator { term, value }, &rest[end..]))
}

/// Read what a citation marks as its place: any value after a label, or a
/// page with a number in it.
pub fn read_marked(text: &str) -> Option<Locator> {
    let text = text.trim();
    let page = || {
        text.chars().any(char::is_numeric).then(|| Locator {
            term: LocatorTerm::Page,
            value: text.to_owned(),
        })
    };
    read_printed(text).or_else(|| labelled(text)).or_else(page)
}

/// Read a place given by itself, outside any sentence, as a command's option
/// or a tool's field gives it: what [`read_given`] reads, and what a law, a
/// standard or a testimony prints after a label, such as `section 7.1.5`,
/// `art. 5(1)(b)` or `p. 45:12-18`. A second place stays in the value, so
/// `ch. 2, p. 4` keeps its page. Text without a label is never a place here.
pub fn read_alone(text: &str) -> Option<Locator> {
    let text = text.trim();
    let placed = |locator: &Locator| {
        locator.term != LocatorTerm::Timestamp
            && (locator.value.contains(char::is_numeric) || !locator.value.contains(char::is_whitespace))
    };
    (text.len() <= MAX_LOCATOR_LEN)
        .then(|| read_printed(text).or_else(|| labelled(text).filter(placed)))
        .flatten()
}

/// What [`read_given`] reads, and one labelled place in printed values.
fn read_printed(text: &str) -> Option<Locator> {
    read_given(text).or_else(|| {
        read_leading(text)
            .filter(|(_, rest)| rest.is_empty())
            .map(|(locator, _)| locator)
    })
}

/// Any value after a label, as it is written.
fn labelled(text: &str) -> Option<Locator> {
    let (label, rest) = find_label(text)?;
    let value = rest.trim();
    value.chars().any(char::is_alphanumeric).then(|| Locator {
        term: label.term,
        value: value.to_owned(),
    })
}

/// Whether a list ends in letters that more words would make a word: the
/// `I` of `5, I disagree`, or the `a` of `3, a map`.
fn ends_in_word(value: &str) -> bool {
    let Some((before, last)) = value.rsplit_once([',', '&']) else {
        return false;
    };
    let last = last.trim();
    last.chars().all(char::is_alphabetic) && (last.chars().count() == 1 || before.contains(char::is_numeric))
}

/// A letter prefix lets the hyphen belong to the page itself, as in A-3.
pub fn prefixed_page(text: &str) -> bool {
    text.split_once('-').is_some_and(|(prefix, number)| {
        !prefix.is_empty()
            && prefix.chars().all(char::is_alphabetic)
            && !number.is_empty()
            && number.chars().all(char::is_numeric)
    })
}

/// The range separator may itself be a hyphen after LaTeX normalization.
pub fn prefixed_range(text: &str) -> Option<(&str, &str)> {
    text.match_indices(['-', '–', '—']).find_map(|(at, dash)| {
        let first = text[..at].trim();
        let last = text[at + dash.len()..].trim();
        (prefixed_page(first) && prefixed_page(last)).then_some((first, last))
    })
}

/// A printed value with a number in it: `2.1`, `S12`, `e123`, `12f.`, but not
/// a word such as `2nd`.
fn is_printed(text: &str) -> bool {
    let text = text.trim();
    let end = text.trim_end_matches(['.', ')']);
    let after = end
        .trim_start_matches(|c: char| !c.is_numeric())
        .rsplit(char::is_numeric)
        .next();
    text.contains(char::is_numeric)
        && after.is_some_and(|word| word.chars().count() <= 1 || word == "ff")
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | ':' | '/' | '(' | ')'))
}

/// Read one playback time in minutes and seconds, or hours, minutes and seconds.
pub fn read_time(text: &str) -> Option<Locator> {
    let text = text.trim();
    (text.len() <= MAX_LOCATOR_LEN && is_time(text)).then(|| Locator {
        term: LocatorTerm::Timestamp,
        value: text.to_owned(),
    })
}

/// Only a single playback position can be opened. Lists and ranges can still be cited.
pub(crate) fn playback_seconds(locator: &Locator) -> Option<u32> {
    let text = locator.value.trim();
    if locator.term != LocatorTerm::Timestamp || text.len() > MAX_LOCATOR_LEN || !is_time(text) {
        return None;
    }
    text.split(':').try_fold(0u32, |seconds, part| {
        seconds.checked_mul(60)?.checked_add(part.parse().ok()?)
    })
}

/// A typed timestamp can also hold a list or range of playback times.
pub(crate) fn valid_timestamp(text: &str) -> bool {
    let text = text.trim();
    text.len() <= MAX_LOCATOR_LEN && is_value(text, Value::Time)
}

/// Split off an unlabelled time. The caller must establish that it names media.
pub(crate) fn trailing_time(query: &str) -> Option<TrailingLocator> {
    let (search, typed) = query.trim_end().rsplit_once(|c: char| c == ',' || c.is_whitespace())?;
    let locator = read_time(typed)?;
    let search = search.trim_end_matches(|c: char| c == ',' || c.is_whitespace());
    if search.is_empty() {
        return None;
    }
    Some(TrailingLocator {
        search: search.to_owned(),
        locator,
        typed: typed.to_owned(),
    })
}

/// Why a locator field cannot become a locator, and the type that needs a
/// value: the field's own, or the one its typed label names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldError {
    MissingValue(LocatorTerm),
    InvalidValue(LocatorTerm),
}

/// Read a locator field whose type is `term`, as the picker's locator field
/// sends it. A recognised label at its start names the type itself (`chap. 3`
/// in a Page field is chapter 3) and must read fully; anything else is the
/// value as written, so printed labels such as `xii` or `S12` stay literal. A
/// type whose value is text (`sub verbo`) takes any text, label words included.
pub fn read_field(term: LocatorTerm, text: &str) -> Result<Locator, FieldError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(FieldError::MissingValue(term));
    }
    if trimmed.len() > MAX_LOCATOR_LEN {
        return Err(FieldError::InvalidValue(term));
    }
    let takes_text = LABELS
        .iter()
        .any(|label| label.term == term && label.value == Value::Text);
    // Page v is a page, and only `v. 5` is a verse.
    let numbers = term == LocatorTerm::Page && is_value(trimmed, Value::Numbers);
    if !takes_text && !numbers {
        if let Some((label, rest)) = find_label(trimmed) {
            if rest.trim().is_empty() {
                return Err(FieldError::MissingValue(label.term));
            }
            return parse(trimmed).ok_or(FieldError::InvalidValue(label.term));
        }
        // A label that needs a space after it (`s.v.`, `sub verbo`) still names
        // its type when written alone, and still needs its value.
        let spaced = format!("{trimmed} ");
        if let Some((label, _)) = find_label(&spaced).filter(|(_, rest)| rest.trim().is_empty()) {
            return Err(FieldError::MissingValue(label.term));
        }
    }
    if term == LocatorTerm::Timestamp && !valid_timestamp(trimmed) {
        return Err(FieldError::InvalidValue(term));
    }
    Ok(Locator {
        term,
        value: text.to_owned(),
    })
}

/// Split a trailing locator off `query`, or `None` when there is none or
/// nothing would be left to search for.
pub(crate) fn parse_trailing(query: &str) -> Option<TrailingLocator> {
    trailing(query, None, 0)
}

/// Explicit citation input accepts joined abbreviations and the interface's
/// locator names as well as the ordinary locator grammar. The locator starts
/// at byte `from` or later.
pub(crate) fn parse_typed(query: &str, labels: &[(String, LocatorTerm)], from: usize) -> Option<TrailingLocator> {
    trailing(query, Some(labels), from)
}

/// What to read of `tail`, typed after a comma, while its locator is still being typed:
/// nothing for the start of a label (`p`, `chap.`), and `p. 23` of `p. 23-`.
pub fn settled(tail: &str) -> Option<&str> {
    let word = tail.trim().to_lowercase();
    let word = word.trim_end_matches('.');
    let names = |label: &Label| [label.words, label.short, label.dotted].into_iter().flatten();
    if word.is_empty()
        || LABELS
            .iter()
            .any(|label| names(label).any(|name| name.starts_with(word)))
    {
        return Some("");
    }
    let whole = tail.trim_end_matches(['-', '–', '—', ',', '&', ' ']);
    (whole.len() < tail.trim_end().len() && read(whole.trim_start(), true).is_some()).then_some(whole)
}

fn trailing(query: &str, typed_labels: Option<&[(String, LocatorTerm)]>, from: usize) -> Option<TrailingLocator> {
    let q = query.trim_end();
    let floor = q.len().saturating_sub(MAX_LOCATOR_LEN);
    let mut previous = None;
    for (i, c) in q.char_indices() {
        let starts_word =
            !c.is_whitespace() && c != ',' && matches!(previous, Some(p) if p == ',' || char::is_whitespace(p));
        previous = Some(c);
        if i < floor.max(from) || !starts_word {
            continue;
        }
        let search = q[..i].trim_end();
        let after_comma = search.ends_with(',');
        let search = search.trim_end_matches(',').trim_end();
        // Never start inside a range that did not read whole (`2019 - 21`).
        if search.is_empty() || search.ends_with(['-', '–', '—']) {
            continue;
        }
        let tail = &q[i..];
        // After a space a bare number is a page only when it looks like one:
        // two digits or more, or a range (`vale 417`, never `modern art 3`).
        // A label word just before it ("p 45", "decreto n 50") makes it that
        // label's value, which the label rules above decide, never a bare page.
        let last = search.rsplit(char::is_whitespace).next().unwrap_or(search);
        let labelled = [format!("{last} 1"), format!("{last}. 1")]
            .iter()
            .any(|text| find_label(text).is_some_and(|(_, rest)| rest.trim() == "1"));
        let bare =
            (tail.chars().filter(|c| c.is_numeric()).count() >= 2 || tail.contains(['-', '–', '—'])) && !labelled;
        if let Some(locator) =
            read(tail, after_comma || bare).or_else(|| typed_labels.and_then(|labels| explicit_label(tail, labels)))
        {
            if continues_before(q, i, floor) {
                return None;
            }
            return Some(TrailingLocator {
                search: search.to_string(),
                locator,
                typed: tail.to_string(),
            });
        }
    }
    None
}

fn explicit_label(tail: &str, names: &[(String, LocatorTerm)]) -> Option<Locator> {
    for (name, term) in names {
        let Some(prefix) = tail.get(..name.len()) else { continue };
        if prefix.to_lowercase() != name.to_lowercase() {
            continue;
        }
        let rest = &tail[name.len()..];
        if rest.starts_with(|c: char| c.is_whitespace() || c == '.' || c.is_numeric()) {
            let label = LABELS.iter().find(|label| label.term == *term)?;
            let value = rest.trim_start_matches('.').trim();
            if let Some(value) = labelled_value(value, label.value) {
                return Some(Locator {
                    term: *term,
                    value: value.to_owned(),
                });
            }
        }
    }
    let number = tail.find(char::is_numeric)?;
    let (name, value) = tail.split_at(number);
    if name.is_empty() || !name.chars().all(char::is_alphabetic) {
        return None;
    }
    read(&format!("{name} {value}"), false)
}

/// Whether the locator found at `start` is the end of a longer locator that
/// begins before `floor`, so it is too long to read and only its end would be
/// taken. That longer locator is a list of values, possibly after a label
/// (`pp 1, 2, …`). Starts from `floor` on were already tried in order.
fn continues_before(q: &str, start: usize, floor: usize) -> bool {
    let mut before = q[..start].trim_end();
    while let Some(rest) = before.strip_suffix([',', '&']) {
        let rest = rest.trim_end();
        match value_start(rest) {
            Some(item) if item < floor => return true,
            Some(item) => before = rest[..item].trim_end(),
            None => {
                before = rest;
                break;
            }
        }
    }
    let word = before
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    word < floor && find_label(&format!("{} ", &before[word..])).is_some()
}

/// Where the value ending `text` starts, if `text` ends with one. A value is
/// at most three words (`12 - 14`), so only the last three are tried.
fn value_start(text: &str) -> Option<usize> {
    let item = text.rfind([',', '&']).map_or(0, |i| i + 1);
    let mut starts: Vec<usize> = text[item..]
        .char_indices()
        .filter(|&(i, c)| !c.is_whitespace() && text[item..][..i].chars().next_back().is_none_or(char::is_whitespace))
        .map(|(i, _)| item + i)
        .collect();
    starts.drain(..starts.len().saturating_sub(3));
    starts.into_iter().find(|&i| is_range(&text[i..], Value::Numbers))
}

/// Read `tail` as a whole locator.
fn read(tail: &str, after_comma: bool) -> Option<Locator> {
    if let Some((label, rest)) = find_label(tail) {
        let value = rest.trim();
        let value = labelled_value(value, label.value)?;
        return Some(Locator {
            term: label.term,
            value: value.to_string(),
        });
    }
    (after_comma && is_plain_pages(tail)).then(|| Locator {
        term: LocatorTerm::Page,
        value: tail.to_string(),
    })
}

fn labelled_value(value: &str, kind: Value) -> Option<&str> {
    quoted(value)
        .filter(|text| kind != Value::Time || is_value(text, kind))
        .or_else(|| is_value(value, kind).then_some(value))
}

/// The text inside straight or curly double quotes, when it is all of `value`.
fn quoted(value: &str) -> Option<&str> {
    let inner = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| value.strip_prefix('“').and_then(|rest| rest.strip_suffix('”')))?;
    let inner = inner.trim();
    (!inner.is_empty() && !inner.contains(['"', '“', '”'])).then_some(inner)
}

/// A label at the start of `text`, and the text after it. The label must be
/// followed by a space or a period, except a whole word joined to a value
/// that starts with a digit (`page123`).
fn find_label(text: &str) -> Option<(&'static Label, &str)> {
    let by_term = |term| LABELS.iter().find(|label| label.term == term);
    for (sign, term) in [
        ("§§", LocatorTerm::Section),
        ("§", LocatorTerm::Section),
        ("¶¶", LocatorTerm::Paragraph),
        ("¶", LocatorTerm::Paragraph),
    ] {
        if let Some(rest) = text.strip_prefix(sign) {
            return Some((by_term(term)?, rest));
        }
    }
    let lower = text.to_lowercase();
    for (written, term) in [("s.vv.", LocatorTerm::SubVerbo), ("s.v.", LocatorTerm::SubVerbo)] {
        if lower.starts_with(written) && text.is_char_boundary(written.len()) {
            let rest = &text[written.len()..];
            return rest
                .starts_with(char::is_whitespace)
                .then(|| by_term(term).map(|label| (label, rest)))
                .flatten();
        }
    }
    if let Some(rest) = lower.strip_prefix("sub verb") {
        let word = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
        if matches!(&rest[..word], "o" | "is") {
            let skip = "sub verb".len() + word;
            return text[skip..]
                .starts_with(char::is_whitespace)
                .then(|| by_term(LocatorTerm::SubVerbo).map(|label| (label, &text[skip..])))
                .flatten();
        }
    }
    let end = text.find(|c: char| !c.is_alphabetic()).unwrap_or(text.len());
    let word = text[..end].to_lowercase();
    let rest = &text[end..];
    let dot = rest.starts_with('.');
    if word == "s" && dot {
        // German "S. 12" means page; a bare "s" is too common to read.
        return by_term(LocatorTerm::Page).map(|label| (label, &rest[1..]));
    }
    let label = LABELS.iter().find(|label| {
        label.words.contains(&word.as_str())
            || label.short.contains(&word.as_str())
            || dot && label.dotted.contains(&word.as_str())
    })?;
    if dot {
        return Some((label, &rest[1..]));
    }
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        return Some((label, rest));
    }
    (label.words.contains(&word.as_str()) && rest.starts_with(char::is_numeric)).then_some((label, rest))
}

/// One or more values separated by commas or `&`, such as `12`, `24-26`,
/// `3, 7 & 9a`.
fn is_value(text: &str, kind: Value) -> bool {
    if text.is_empty() {
        return false;
    }
    if kind == Value::Text {
        return !text.contains(['"', '“', '”']) && text.chars().any(char::is_alphanumeric);
    }
    text.split([',', '&']).all(|item| is_range(item.trim(), kind))
}

pub(crate) fn page_values(text: &str) -> bool {
    is_value(text, Value::Numbers)
}

/// Plain page numbers: no letters, and no four-digit numbers.
fn is_plain_pages(text: &str) -> bool {
    !text.is_empty()
        && text.split([',', '&']).all(|item| {
            let mut parts = item.trim().split(['-', '–', '—']);
            let plain = |part: Option<&str>| {
                part.is_some_and(|part| {
                    let part = part.trim();
                    let count = part.chars().count();
                    count > 0 && count != 4 && count <= 9 && part.chars().all(char::is_numeric)
                })
            };
            let first = parts.next();
            let second = parts.next();
            parts.next().is_none() && plain(first) && (second.is_none() || plain(second))
        })
}

fn is_range(item: &str, kind: Value) -> bool {
    let mut parts = item.split(['-', '–', '—']);
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    parts.next().is_none() && is_single(first.trim(), kind) && second.is_none_or(|s| is_single(s.trim(), kind))
}

fn is_single(text: &str, kind: Value) -> bool {
    if kind == Value::Time {
        return is_time(text);
    }
    if kind == Value::Lettered && text.chars().count() == 1 && text.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    let end = text.find(|c: char| !c.is_numeric()).unwrap_or(text.len());
    let digits = text[..end].chars().count();
    let rest = &text[end..];
    if digits > 0 {
        let suffix = rest.is_empty()
            || rest.eq_ignore_ascii_case("ff")
            || rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_alphabetic());
        return digits <= 9 && suffix;
    }
    is_roman(text)
}

fn is_time(text: &str) -> bool {
    let Some((before, seconds)) = text.rsplit_once(':') else {
        return false;
    };
    let clock_part = |part: &str| matches!(part.as_bytes(), [b'0'..=b'5', b'0'..=b'9']);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    clock_part(seconds)
        && match before.split_once(':') {
            Some((hours, minutes)) => digits(hours) && clock_part(minutes),
            None => (1..=2).contains(&before.len()) && digits(before),
        }
}

/// A well-formed Roman numeral from 1 to 3999, in either case.
pub fn is_roman(text: &str) -> bool {
    text.len() <= 15 && roman(text).is_some_and(|value| value <= 3999)
}

/// A Roman numeral's value, only when it is written the usual way.
pub fn roman(text: &str) -> Option<u64> {
    const NUMERALS: [(u64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let lower = text.to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 16 {
        return None;
    }
    let (mut rest, mut value) = (lower.as_str(), 0);
    for (amount, numeral) in NUMERALS {
        while let Some(after) = rest.strip_prefix(numeral) {
            value += amount;
            rest = after;
        }
    }
    // Written again from its value, the numeral must come out the same.
    let mut again = String::new();
    let mut left = value;
    for (amount, numeral) in NUMERALS {
        while left >= amount {
            again.push_str(numeral);
            left -= amount;
        }
    }
    (rest.is_empty() && again == lower).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_given_by_itself_takes_what_a_law_or_a_standard_prints() {
        use LocatorTerm::*;
        let read = |text: &str| read_alone(text).map(|place| (place.term, place.value));
        for (text, term, value) in [
            ("section 7.1.5", Section, "7.1.5"),
            ("§ 7.1", Section, "7.1"),
            ("art. 5(1)(b)", ArticleLocator, "5(1)(b)"),
            ("p. 45:12-18", Page, "45:12-18"),
            ("ch. 2, p. 4", Chapter, "2, p. 4"),
            ("section A", Section, "A"),
            ("p. 12", Page, "12"),
            ("12-14", Page, "12-14"),
        ] {
            assert_eq!(read(text), Some((term, value.to_owned())), "{text}");
        }
        let long = format!("section 1.{}", "1".repeat(MAX_LOCATOR_LEN));
        for text in [
            "",
            "lanterns",
            "2nd edition",
            "section",
            "§",
            "part of the story",
            "7.1.5",
            "time 1:99",
            &long,
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_list_of_pages_stops_where_the_sentence_goes_on() {
        for (text, value, rest) in [
            ("p. 5, I disagree", "5", ", I disagree"),
            ("p. 5, mix well", "5", ", mix well"),
            ("fig. 3, a map", "3", ", a map"),
            ("pp. xi, I disagree", "xi", ", I disagree"),
            ("pp. 5, 7 and more", "5, 7", " and more"),
            ("pp. xi, xii and more", "xi, xii", " and more"),
            ("pp. 5, xii", "5, xii", ""),
        ] {
            let (locator, left) = read_leading(text).unwrap();
            assert_eq!((locator.value.as_str(), left), (value, rest), "{text}");
        }
    }

    #[test]
    fn playback_seconds_require_one_clock_time_that_fits() {
        for (value, seconds) in [("0:00", 0), ("12:34", 754), ("1:02:03", 3723), ("100:00:00", 360000)] {
            assert_eq!(playback_seconds(&read_time(value).unwrap()), Some(seconds));
        }
        for value in ["1:60", "1:02-1:03", "1:02, 1:03", "99999999999:00:00", "1193046:28:16"] {
            assert_eq!(
                playback_seconds(&Locator {
                    term: LocatorTerm::Timestamp,
                    value: value.into()
                }),
                None
            );
        }
        assert_eq!(
            playback_seconds(&Locator {
                term: LocatorTerm::Page,
                value: "1:02".into()
            }),
            None
        );
    }

    #[test]
    fn playback_time_has_two_digit_seconds_and_minutes_after_hours() {
        for value in ["0:00", "09:02", "12:34", "1:02:03", "100:00:00"] {
            let time = read_time(value).unwrap();
            assert_eq!((time.term, time.value.as_str()), (LocatorTerm::Timestamp, value));
        }
        for value in [
            "2024",
            "2024-12-01",
            "12:3",
            "12:60",
            "1:60:03",
            "1:2:03",
            "12:34:56:78",
            "-1:02",
        ] {
            assert!(read_time(value).is_none(), "{value}");
        }
    }

    #[derive(serde::Deserialize)]
    struct Case {
        query: String,
        search: String,
        locator: Option<Locator>,
    }

    #[test]
    fn shared_locator_queries_preserve_literal_searches_and_typed_intent() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../../../fixtures/locators.json"))
            .unwrap_or_else(|error| panic!("{error}"));
        for case in cases {
            let read = parse_trailing(&case.query);
            assert_eq!(
                read.as_ref().map(|q| &q.locator),
                case.locator.as_ref(),
                "{}",
                case.query
            );
            assert_eq!(
                read.as_ref().map_or(case.query.as_str(), |q| &q.search),
                case.search,
                "{}",
                case.query
            );
            if let Some(read) = read {
                assert!(case.query.ends_with(&read.typed));
                assert!(read.typed.len() <= MAX_LOCATOR_LEN);
            }
        }
    }

    #[test]
    fn locator_fields_distinguish_literal_values_from_incomplete_or_invalid_labels() {
        let page = |text: &str| read_field(LocatorTerm::Page, text);
        for value in ["", " ", "p", "p.", "PP", "pp.", "page", "pages", "pgs.", "S."] {
            assert_eq!(
                page(value),
                Err(FieldError::MissingValue(LocatorTerm::Page)),
                "{value:?}"
            );
        }
        assert_eq!(page("chap."), Err(FieldError::MissingValue(LocatorTerm::Chapter)));
        assert_eq!(page("§"), Err(FieldError::MissingValue(LocatorTerm::Section)));
        for roman in ["v", "l", "V", "v–viii", "l-lii", "iv, v"] {
            let read = page(roman).unwrap();
            assert_eq!((read.term, read.value.as_str()), (LocatorTerm::Page, roman));
        }
        assert_eq!(page("v. 5").unwrap().term, LocatorTerm::Verse);
        assert_eq!(page("v."), Err(FieldError::MissingValue(LocatorTerm::Verse)));
        for alone in ["s.v.", "S.V.", "s.vv.", "sub verbo", "sub verbis"] {
            assert_eq!(
                page(alone),
                Err(FieldError::MissingValue(LocatorTerm::SubVerbo)),
                "{alone:?}"
            );
        }
        for value in [
            "pp. \"\"",
            "pp. 12 appendix",
            "pp. \"12\" trailing",
            "p. --",
            "pp. ١٢٣٤٥٦٧٨٩٠",
        ] {
            assert_eq!(
                page(value),
                Err(FieldError::InvalidValue(LocatorTerm::Page)),
                "{value:?}"
            );
        }
        assert_eq!(
            page(&"1".repeat(MAX_LOCATOR_LEN + 1)),
            Err(FieldError::InvalidValue(LocatorTerm::Page))
        );
        let read = |term: LocatorTerm, value: &str| {
            Ok(Locator {
                term,
                value: value.into(),
            })
        };
        for (term, typed, expected) in [
            (LocatorTerm::Page, "pp. ١٢–١٥", read(LocatorTerm::Page, "١٢–١٥")),
            (LocatorTerm::Page, " P. iv ", read(LocatorTerm::Page, "iv")),
            (
                LocatorTerm::Page,
                "pp. \"the epigraph\"",
                read(LocatorTerm::Page, "the epigraph"),
            ),
            // Printed labels with no recognised label stay as written.
            (LocatorTerm::Page, "p53", read(LocatorTerm::Page, "p53")),
            (LocatorTerm::Page, "S12", read(LocatorTerm::Page, "S12")),
            (LocatorTerm::Page, "xii–xiv", read(LocatorTerm::Page, "xii–xiv")),
            // A typed label names the type, whatever the field said.
            (LocatorTerm::Page, "chap. 3", read(LocatorTerm::Chapter, "3")),
            (LocatorTerm::Page, "§ 2", read(LocatorTerm::Section, "2")),
            (LocatorTerm::Chapter, "3–5", read(LocatorTerm::Chapter, "3–5")),
            (LocatorTerm::Line, "12-14", read(LocatorTerm::Line, "12-14")),
            (LocatorTerm::Folio, "12r", read(LocatorTerm::Folio, "12r")),
            // Text values keep label words: this is the entry "line", not a line number.
            (LocatorTerm::SubVerbo, "line", read(LocatorTerm::SubVerbo, "line")),
        ] {
            assert_eq!(read_field(term, typed), expected, "{term:?} {typed:?}");
        }
    }

    #[test]
    fn plain_searches_are_left_alone() {
        for query in [
            "smith 2020",
            "smith, 2020",
            "p 45",
            ", 12",
            "tumour suppressor p53",
            "smith p",
            "smith, xii",
            "trains, planes",
            "vitamin d",
            "smith p 45 onwards",
            "smith p 1-2-3",
            "smith p 1234567890",
            "smith, 2020a",
            "smith, 1999, 2001",
            "smith, 1999-2001",
            "smith, 2020-21",
            "railways, 1850s",
            "printing, 3d",
            "video, 4k",
            "agenda para 2030",
            "cartas para mi",
            "decreto n 50",
            "Taylor 2019 - 21",
            "Taylor p 1 - 2 - 34",
            "smith p civil",
            "people v. mill",
            "smith p iiii",
            "yes or no 5",
            "modern art 3",
            "rights of man op 3",
            "smith c. 1900",
            "smith fig\"x\"",
            "smith note \"\"",
            "smith note \"half",
            "reference at 01:23",
            "reference S 12",
            "reference s 12",
            "reference s. civil",
            "smith v2",
            "smith sec61",
            "",
        ] {
            assert_eq!(parse_trailing(query), None, "{query}");
        }
    }
}

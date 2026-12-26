//! The syntax shared by library search and picker discovery.
use super::{MatchField, TERM_CHECK_INTERVAL};
use crate::contract::picker::PickerSort;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text(MatchField),
    Year,
    Type,
    Collection,
    Has,
    Library,
    Sort,
}

pub struct Field {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub kind: FieldKind,
}

const FIELDS: &[Field] = &[
    Field {
        name: "author",
        aliases: &["a"],
        kind: FieldKind::Text(MatchField::Author),
    },
    Field {
        name: "title",
        aliases: &["t"],
        kind: FieldKind::Text(MatchField::Title),
    },
    Field {
        name: "journal",
        aliases: &["j", "container"],
        kind: FieldKind::Text(MatchField::Container),
    },
    Field {
        name: "key",
        aliases: &["k"],
        kind: FieldKind::Text(MatchField::Citekey),
    },
    Field {
        name: "tag",
        aliases: &["#"],
        kind: FieldKind::Text(MatchField::Keyword),
    },
    Field {
        name: "year",
        aliases: &["y"],
        kind: FieldKind::Year,
    },
    Field {
        name: "type",
        aliases: &[],
        kind: FieldKind::Type,
    },
    Field {
        name: "collection",
        aliases: &["in"],
        kind: FieldKind::Collection,
    },
    Field {
        name: "has",
        aliases: &[],
        kind: FieldKind::Has,
    },
    Field {
        name: "library",
        aliases: &["lib"],
        kind: FieldKind::Library,
    },
    Field {
        name: "sort",
        aliases: &[],
        kind: FieldKind::Sort,
    },
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Sort {
    #[default]
    Relevance,
    Year,
    NewestYear,
    Author,
    Title,
    Added,
}

impl Sort {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.to_ascii_lowercase().as_str() {
            "year" => Self::Year,
            "-year" => Self::NewestYear,
            "author" => Self::Author,
            "title" => Self::Title,
            "added" => Self::Added,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding {
    Pdf,
    Doi,
    Notes,
}

#[derive(Clone)]
pub enum Filter {
    Type(Vec<String>),
    Collection(String),
    Has(Holding),
    Library(String),
}

#[derive(Clone)]
pub(super) enum Years {
    Range(i32, i32),
    Prefix(String),
    /// "Since 1945" in words. A title may hold the same words, so either will do.
    Said(i32, i32, String),
}

impl Years {
    fn parse(text: &str) -> Option<Self> {
        if text.ends_with('s') {
            return Self::implicit(text);
        }
        let digits = |text: &str| !text.is_empty() && text.len() <= 4 && text.bytes().all(|b| b.is_ascii_digit());
        let year = |text: &str| {
            (text.len() == 4 && digits(text))
                .then(|| text.parse::<i32>().ok())
                .flatten()
        };
        if let Some(after) = text.strip_prefix('>') {
            return Some(Self::Range(year(after)? + 1, i32::MAX));
        }
        let bound = |text: &str, open| {
            if text.is_empty() || digits(text) && text.len() < 4 {
                Some(open)
            } else {
                year(text)
            }
        };
        if let Some((from, to)) = text.split_once("..").or_else(|| text.split_once(['-', '–', '—'])) {
            let (from, to) = (bound(from, i32::MIN)?, bound(to, i32::MAX)?);
            return Some(Self::Range(from.min(to), from.max(to)));
        }
        if let Some(year) = year(text) {
            return Some(Self::Range(year, year));
        }
        digits(text).then(|| Self::Prefix(text.into()))
    }

    // An isolated four-digit number remains searchable in titles and keys. A
    // closed range or a decade is a date constraint even without a prefix.
    fn implicit(text: &str) -> Option<Self> {
        let year = |text: &str| {
            (text.len() == 4 && text.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| text.parse::<i32>().ok())
                .flatten()
        };
        if let Some(decade) = text.strip_suffix('s').and_then(year).filter(|year| year % 10 == 0) {
            return Some(Self::Range(decade, decade + 9));
        }
        let (from, to) = text.split_once("..").or_else(|| text.split_once(['-', '–', '—']))?;
        let (from, to) = (year(from)?, year(to)?);
        Some(Self::Range(from.min(to), from.max(to)))
    }

    /// Years said in words at the start of `text`, such as "since 2015", "between 2010
    /// and 2015" or "last 5 years", and how many words say it.
    fn said(text: &str) -> Option<(Self, usize)> {
        let mut words = text
            .split_whitespace()
            .map(|word| word.trim_end_matches([',', ';', '.']).to_lowercase());
        let mut said = vec![words.next()?];
        let cue = said[0].clone();
        if !matches!(
            &*cue,
            "since" | "after" | "before" | "until" | "from" | "between" | "last" | "past"
        ) {
            return None;
        }
        let number = |word: &str, digits| {
            (word.len() <= digits && word.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| word.parse::<i32>().ok())
                .flatten()
        };
        said.push(words.next()?);
        let first = number(&said[1], 4)?;
        let (from, to) = match &*cue {
            "last" | "past" => {
                said.push(words.next().filter(|word| matches!(&**word, "years" | "year"))?);
                let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC).year();
                (i32::from(now) - first, i32::MAX)
            }
            _ if said[1].len() != 4 => return None,
            "since" => (first, i32::MAX),
            "after" => (first + 1, i32::MAX),
            "before" => (i32::MIN, first - 1),
            "until" => (i32::MIN, first),
            _ => {
                let joined = if cue == "from" { "to" } else { "and" };
                said.push(words.next().filter(|word| word == joined)?);
                said.push(words.next().filter(|word| word.len() == 4)?);
                let last = number(&said[3], 4)?;
                (first.min(last), first.max(last))
            }
        };
        Some((Self::Said(from, to, said.join(" ")), said.len()))
    }

    /// Whether a record of this year and normalized title is one of them.
    pub(super) fn admit(&self, year: Option<i32>, title: &str) -> bool {
        let within = |from, to| year.is_some_and(|year| (from..=to).contains(&year));
        match self {
            Self::Range(from, to) => within(*from, *to),
            Self::Prefix(prefix) => year.is_some_and(|year| year.to_string().starts_with(prefix)),
            Self::Said(from, to, words) => within(*from, *to) || title.contains(words),
        }
    }
}

/// The year and the letter of a word such as `2020a`. The letter tells two
/// papers of one document apart, by the order of its own list, so it says
/// nothing about a library.
fn lettered_year(word: &str) -> Option<(&str, &str)> {
    let (year, letter) = word.split_at_checked(4)?;
    let decade = letter == "s" && year.ends_with('0');
    (year.bytes().all(|byte| byte.is_ascii_digit()) && matches!(letter.as_bytes(), [b'a'..=b'z']) && !decade)
        .then_some((year, letter))
}

/// [`lettered_year`] of a word of a search, also in brackets and with more
/// letters: `(2020a)`, `2020a,b`.
fn cited_year(word: &str) -> Option<&str> {
    let mut parts = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .split(|c: char| !c.is_alphanumeric());
    let (year, _) = lettered_year(parts.next()?)?;
    parts.all(|part| part.len() == 1).then_some(year)
}

/// The first letter a year has in `text`, as a citation prints it:
/// `Moss, 2020a`, but not in the key `moss2020a`.
pub fn year_letter(text: &str) -> Option<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .find_map(lettered_year)
        .map(|(_, letter)| letter)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QueryTerm {
    pub field: Option<String>,
    pub value: String,
    pub phrase: bool,
    pub negated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct QueryExplanation {
    pub terms: Vec<QueryTerm>,
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum QueryIssueKind {
    UnknownField,
    MissingValue,
    InvalidValue,
    UnclosedQuote,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QueryIssue {
    pub token: String,
    pub reason: QueryIssueKind,
}

impl QueryIssue {
    pub fn message(&self) -> &'static str {
        match self.reason {
            QueryIssueKind::UnknownField => "Unknown prefix, searched as words",
            QueryIssueKind::MissingValue => "Filter needs a value",
            QueryIssueKind::InvalidValue => "Ignored invalid filter or sort",
            QueryIssueKind::UnclosedQuote => "Treated the text after the open quote as a phrase",
        }
    }
}

pub(super) struct TextTerm {
    pub text: String,
    pub field: Option<MatchField>,
    pub phrase: bool,
    pub typing: bool,
    pub negated: bool,
}

#[derive(Default)]
pub struct ParsedQuery<'a> {
    pub(super) raw: &'a str,
    pub(super) words: Vec<TextTerm>,
    pub(super) years: Vec<(Years, bool)>,
    pub(super) sort: Sort,
    pub filters: Vec<(Filter, bool)>,
    pub issues: Vec<QueryIssue>,
    pub hint: Option<&'static Field>,
    pub(super) fielded: bool,
    terms: Vec<QueryTerm>,
    sort_name: Option<String>,
}

impl<'a> ParsedQuery<'a> {
    pub fn apply_picker_sort(&mut self, sort: PickerSort) {
        if self.sort_name.is_none() {
            self.sort = match sort {
                PickerSort::Relevance => Sort::Relevance,
                PickerSort::Year => Sort::NewestYear,
                PickerSort::DateAdded => Sort::Added,
            };
        }
    }

    pub fn parse(raw: &'a str, stop: &dyn Fn() -> bool) -> Option<Self> {
        let mut parsed = Self { raw, ..Self::default() };
        let tokens = split(raw, char::is_whitespace).filter(|token| !token.is_empty());
        let mut tokens = tokens.enumerate().peekable();
        while let Some((n, token)) = tokens.next() {
            if n % TERM_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            let at = token.as_ptr() as usize - raw.as_ptr() as usize;
            if let Some((years, words)) = Years::said(&raw[at..]) {
                for _ in 1..words {
                    tokens.next();
                }
                let Years::Said(.., value) = &years else { continue };
                parsed.terms.push(QueryTerm {
                    field: None,
                    value: value.clone(),
                    phrase: false,
                    negated: false,
                });
                parsed.years.push((years, false));
                continue;
            }
            let last = tokens.peek().is_none();
            let typing = last && !raw.ends_with(char::is_whitespace);
            let negation = token.strip_prefix('-').filter(|rest| !rest.is_empty());
            let body = negation.unwrap_or(token);
            let negated = negation.is_some();
            let (field, text, unknown) = field(body);
            let phrase = text.contains(is_quote);
            if text.chars().filter(|&ch| is_quote(ch)).count() % 2 != 0 {
                parsed.issue(token, QueryIssueKind::UnclosedQuote);
            }
            let value = if phrase {
                text.replace(is_quote, "").trim().to_owned()
            } else {
                // By itself it can only be a part of a key.
                let cited = cited_year(text).filter(|_| field.is_none() && (n > 0 || !last));
                cited.unwrap_or(text).to_owned()
            };
            if unknown {
                parsed.issue(token, QueryIssueKind::UnknownField);
            }
            if let Some(field) = field {
                parsed.fielded = true;
                if value.is_empty() {
                    if last && !negated {
                        parsed.hint = Some(field);
                    }
                    parsed.issue(token, QueryIssueKind::MissingValue);
                    continue;
                }
                let valid = match field.kind {
                    FieldKind::Text(field) => {
                        parsed.words.push(TextTerm {
                            text: value.clone(),
                            field: Some(field),
                            phrase,
                            typing,
                            negated,
                        });
                        true
                    }
                    FieldKind::Year => Years::parse(value.trim_end_matches([',', ';']))
                        .map(|year| parsed.years.push((year, negated)))
                        .is_some(),
                    FieldKind::Sort => Sort::parse(&value)
                        .filter(|_| !negated)
                        .map(|sort| {
                            parsed.sort = sort;
                            parsed.sort_name = Some(value.to_ascii_lowercase());
                        })
                        .is_some(),
                    kind => filter(kind, &value)
                        .map(|filter| parsed.filters.push((filter, negated)))
                        .is_some(),
                };
                if !valid {
                    parsed.issue(token, QueryIssueKind::InvalidValue);
                    continue;
                }
                if field.kind == FieldKind::Sort {
                    continue;
                }
            } else if let Some(years) = (!phrase)
                .then(|| Years::implicit(value.trim_end_matches([',', ';'])))
                .flatten()
            {
                parsed.years.push((years, negated));
            } else {
                parsed.words.push(TextTerm {
                    text: value.clone(),
                    field: None,
                    phrase,
                    typing,
                    negated,
                });
            }
            parsed.terms.push(QueryTerm {
                field: field.map(|field| field.name.to_owned()),
                value,
                phrase,
                negated,
            });
        }
        Some(parsed)
    }

    pub fn explanation(&self) -> QueryExplanation {
        QueryExplanation {
            terms: self.terms.clone(),
            sort: self.sort_name.clone(),
        }
    }

    pub fn has_terms(&self) -> bool {
        !self.terms.is_empty()
    }

    /// A whole-query key or paste must not skip a constraint the person gave.
    pub fn has_filters(&self) -> bool {
        !self.filters.is_empty()
            || !self.years.is_empty()
            || self.words.iter().any(|term| term.field.is_some() || term.negated)
    }

    pub fn permits_shorthand(&self) -> bool {
        let plain = |term: &QueryTerm| term.field.is_none() && !term.negated && !term.phrase;
        let only_words = !self.fielded && self.terms.iter().all(plain);
        let trailing_words = self.sort_name.is_none() && self.hint.is_none() && self.terms.last().is_some_and(plain);
        only_words || trailing_words
    }

    fn issue(&mut self, token: &str, reason: QueryIssueKind) {
        self.issues.push(QueryIssue {
            token: token.to_owned(),
            reason,
        });
    }
}

/// An item's familiar names, shared by ordinary typing and the type filter.
pub fn type_aliases(kind: &str) -> &'static str {
    match kind {
        "article-journal" => "article journal paper",
        "article-magazine" => "article magazine",
        "article-newspaper" => "article newspaper news",
        "article" => "article paper preprint",
        "book" => "book monograph",
        "chapter" => "chapter book",
        "paper-conference" => "conference proceedings paper",
        "thesis" => "thesis dissertation",
        "webpage" => "website web page",
        "post" | "post-weblog" => "web page blog post",
        "motion_picture" => "video film movie",
        "broadcast" => "podcast episode broadcast video",
        "song" => "audio recording music",
        "legislation" => "statute act law",
        "legal_case" => "case court decision judgment",
        "bill" => "bill legislature",
        "software" => "software program code",
        "dataset" => "dataset data",
        "report" => "report technical",
        "manuscript" => "manuscript",
        _ => "",
    }
}

fn filter(kind: FieldKind, value: &str) -> Option<Filter> {
    Some(match kind {
        FieldKind::Type => {
            let types = value
                .split('|')
                .map(|value| value.to_ascii_lowercase())
                .collect::<Vec<_>>();
            if types.iter().any(|value| {
                value.is_empty()
                    || !value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }) {
                return None;
            }
            Filter::Type(types)
        }
        FieldKind::Collection => Filter::Collection(value.to_owned()),
        FieldKind::Library => Filter::Library(value.to_owned()),
        FieldKind::Has => Filter::Has(match value.to_ascii_lowercase().as_str() {
            "pdf" => Holding::Pdf,
            "doi" => Holding::Doi,
            "notes" => Holding::Notes,
            _ => return None,
        }),
        _ => return None,
    })
}

fn field(token: &str) -> (Option<&'static Field>, &str, bool) {
    let (name, value) = if let Some(tag) = token.strip_prefix('#') {
        ("#", tag)
    } else if let Some((name, value)) = token.split_once(':').filter(|(name, _)| {
        !name.is_empty()
            && name.as_bytes()[0].is_ascii_alphabetic()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }) {
        (name, value)
    } else {
        return (None, token, false);
    };
    if let Some(field) = FIELDS.iter().find(|field| {
        field.name.eq_ignore_ascii_case(name) || field.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(name))
    }) {
        (Some(field), value, false)
    } else {
        (None, token, true)
    }
}

pub(super) fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '“' | '”')
}

/// Split query tokens or picker segments while respecting the same quotes.
pub fn split(query: &str, delimiter: impl Fn(char) -> bool) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    query.split(move |ch| {
        if is_quote(ch) {
            quoted = !quoted;
        }
        !quoted && delimiter(ch)
    })
}

/// What a filter asks for, so that the picker can say it in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterMeaning {
    Author(String),
    Journal(String),
    Tag(String),
    /// The first and last year, without one where the range is open.
    Years(Option<i32>, Option<i32>),
    /// The start of a year, such as `201`.
    YearStart(String),
    Type(Vec<String>),
    Collection(String),
    Has(Holding),
    Library(String),
}

/// A filter as typed, with its quotes and negation.
pub struct FilterToken<'a> {
    /// The byte offset in the query.
    pub start: usize,
    pub text: &'a str,
    pub negated: bool,
    /// The person typed on, or closed its quotes. Until then it stays only in the search.
    pub finished: bool,
    pub meaning: FilterMeaning,
}

/// The filters of a query, in every reference it names.
pub fn filter_tokens(query: &str) -> impl Iterator<Item = FilterToken<'_>> {
    split(query, |ch| ch == ';' || ch.is_whitespace()).filter_map(move |text| {
        let body = text.strip_prefix('-');
        let (field, value, _) = field(body.unwrap_or(text));
        let quotes = value.chars().filter(|&ch| is_quote(ch)).count();
        let plain = value.replace(is_quote, "");
        let plain = plain.trim();
        if plain.is_empty() || !quotes.is_multiple_of(2) {
            return None;
        }
        let meaning = match field?.kind {
            FieldKind::Text(MatchField::Author) => FilterMeaning::Author(plain.to_owned()),
            FieldKind::Text(MatchField::Container) => FilterMeaning::Journal(plain.to_owned()),
            FieldKind::Text(MatchField::Keyword) => FilterMeaning::Tag(plain.to_owned()),
            FieldKind::Text(_) | FieldKind::Sort => return None,
            FieldKind::Year => match Years::parse(plain.trim_end_matches(','))? {
                Years::Range(from, to) => {
                    FilterMeaning::Years((from != i32::MIN).then_some(from), (to != i32::MAX).then_some(to))
                }
                Years::Prefix(start) => FilterMeaning::YearStart(start),
                // A field holds no words.
                Years::Said(..) => return None,
            },
            kind => match filter(kind, plain)? {
                Filter::Type(types) => FilterMeaning::Type(types),
                Filter::Collection(name) => FilterMeaning::Collection(name),
                Filter::Has(holding) => FilterMeaning::Has(holding),
                Filter::Library(name) => FilterMeaning::Library(name),
            },
        };
        let start = text.as_ptr() as usize - query.as_ptr() as usize;
        Some(FilterToken {
            start,
            text,
            negated: body.is_some(),
            finished: value.ends_with(is_quote) || start + text.len() < query.len(),
            meaning,
        })
    })
}

/// The query without the filters that start at these offsets.
pub fn without_filters(query: &str, starts: &[usize]) -> String {
    let mut left = query.to_owned();
    let gone: Vec<_> = filter_tokens(query)
        .filter(|token| starts.contains(&token.start))
        .map(|token| token.start..token.start + token.text.len())
        .collect();
    for range in gone.into_iter().rev() {
        let head = left[..range.start].trim_end();
        let tail = left[range.end..].trim_start();
        let space = if head.is_empty() || tail.starts_with(';') {
            ""
        } else {
            " "
        };
        left = format!("{head}{space}{tail}");
    }
    left
}

/// A search as the world outside the library may read it: who, what, where published and
/// which year, as plain words. Every other field stays here, also half typed or not valid.
/// Lines stay lines, so that a pasted list still reads as one.
pub fn public_words(query: &str) -> String {
    query.split('\n').map(public_line).collect::<Vec<_>>().join("\n")
}

fn public_line(query: &str) -> String {
    let mut fielded = false;
    let mut words = Vec::new();
    for token in split(query, char::is_whitespace).filter(|token| !token.is_empty()) {
        let (field, value, _) = field(token.strip_prefix('-').unwrap_or(token));
        let plain = value.replace(is_quote, "");
        let plain = plain.trim();
        let open = !token.chars().filter(|&ch| is_quote(ch)).count().is_multiple_of(2);
        match field.map(|field| field.kind) {
            // A title can hold such a word, as in "In: Proceedings".
            Some(_) if plain.is_empty() => words.push(token.to_owned()),
            Some(kind) => {
                fielded = true;
                let public = match kind {
                    FieldKind::Text(MatchField::Author | MatchField::Title | MatchField::Container) => true,
                    FieldKind::Year => {
                        matches!(Years::parse(plain.trim_end_matches([',', ';'])), Some(Years::Range(from, to)) if from == to)
                    }
                    _ => false,
                };
                if public && !token.starts_with('-') {
                    words.push(plain.to_owned());
                }
            }
            // An open quote runs to the end, over any filter behind it.
            None if open => {
                let inner = public_line(&token.replacen(is_quote, " ", 1));
                fielded |= inner != token.replacen(is_quote, " ", 1);
                words.push(inner.trim().to_owned());
            }
            None => words.push(token.to_owned()),
        }
    }
    if fielded { words.join(" ") } else { query.to_owned() }
}

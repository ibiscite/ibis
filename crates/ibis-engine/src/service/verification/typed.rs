//! The author-and-year citations a document has only as text, as after a trip
//! through another word processor, and the work each one means. The document's
//! own reference list settles that, never the library alone.
use super::{
    BTreeSet, Deserialize, Engine, EngineError, Evidence, Identifier, JsonSchema, Metadata, Record, Serialize,
    author_name, identifiers_in, normalize, numbered, of_record, record_doi, reference_parts, within_pages,
};
use crate::service::{Cancellation, clues::ClueCandidate, error};
use ibis_core::citable::CitableFields;
use ibis_core::contract::{ErrorCode, Locator, LocatorTerm};
use ibis_core::locator::read_alone;
use ibis_core::model::strip_markup;
use ibis_core::shorthand::split_signal;
use std::collections::BTreeMap;

/// Room for a book; a request carries every paragraph.
const MAX_TEXT: usize = 8 * 1024 * 1024;
/// The longest text Word's search takes.
const MAX_CITATION: usize = 255;
const MAX_CANDIDATES: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypedRequest {
    /// The document's text, its reference list included, a paragraph each.
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TypedResult {
    pub citations: Vec<TypedCitation>,
}

/// One citation in the text, in the document's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TypedCitation {
    /// Its paragraph, counted from 0.
    pub paragraph: usize,
    /// The citation exactly as the document has it, with the author named in
    /// the sentence: `(Fen, 2021)` or `Fen (2021)`.
    pub text: String,
    /// The part a citation takes the place of: all of `text`, or the brackets
    /// after an author the sentence names, whose work then leaves the author out.
    pub cite: String,
    /// How many times the paragraph has `cite` before this one.
    pub nth: usize,
    pub references: Vec<TypedReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TypedReference {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<Locator>,
    /// The sentence names the author.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_author: bool,
    /// The works it can mean, the likeliest first.
    pub candidates: Vec<TypedCandidate>,
    /// Why a person must say which work it is. None when the document's own
    /// list accounts for every detail of an unquoted bracketed citation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doubt: Option<TypedDoubt>,
}

/// The identity the preview showed, in the same public CSL form as the Word field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TypedCandidate {
    #[serde(flatten)]
    pub candidate: ClueCandidate,
    pub identity: [serde_json::Value; 4],
}

impl TypedCandidate {
    fn of(record: &Record, alternative: Option<&Engine>) -> Self {
        let csl = serde_json::json!(CitableFields::for_shared_file(record.csl.to_map()));
        let first = csl.get("author").unwrap_or(&csl["editor"]);
        let issued = &csl["issued"];
        Self {
            candidate: ClueCandidate::of(record, alternative),
            identity: [
                csl["DOI"].clone(),
                csl["title"].clone(),
                first[0].clone(),
                issued["date-parts"][0].get(0).unwrap_or(issued).clone(),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TypedDoubt {
    /// Not in a form Ibis reads as one author and one year.
    Unread,
    /// The document or the library has several works by this author from this year.
    Several,
    /// The document's own reference list doesn't have it.
    NotListed,
    /// The list has it, and the library has another work or other details.
    Differs,
    /// What looks like a surname can be part of a date or ordinary prose.
    Ambiguous,
    Quoted,
    NotInLibrary,
}

/// A work the document's own list gives.
struct Listed<'a> {
    evidence: Evidence<'a>,
    authors: Vec<Person>,
    /// The library's works that this one is, by title and author or identifier.
    works: Vec<usize>,
}

struct Known<'a> {
    engine: &'a Engine,
    list: Vec<Listed<'a>>,
    damaged: BTreeSet<String>,
    works: Vec<(&'a Record, Metadata<'a>)>,
    /// The library's works by year and first author; two names for one with a particle.
    by_year: BTreeMap<u16, BTreeMap<String, Vec<usize>>>,
}

/// Authors and a year as a citation gives them.
struct Named<'t> {
    first: String,
    others: Vec<String>,
    et_al: bool,
    year: Year<'t>,
}

/// The first year in a text, and where it stands with its letter.
#[derive(Clone, Copy)]
struct Year<'t> {
    year: u16,
    letter: Option<&'t str>,
    from: usize,
    to: usize,
}

impl Engine {
    pub(crate) fn typed_citations(
        &self,
        request: &TypedRequest,
        cancel: &Cancellation,
    ) -> Result<TypedResult, EngineError> {
        if request.paragraphs.iter().map(String::len).sum::<usize>() > MAX_TEXT {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let state = self.state()?;
        let paragraphs = &request.paragraphs;
        let mut entries: Vec<_> = paragraphs.iter().map(|text| entry(text)).collect();
        // Join only for matching. Word still locates each citation by its original paragraph.
        let mut joined = Vec::new();
        let mut continuation = vec![false; paragraphs.len()];
        for (start, parsed) in entries.iter().enumerate() {
            if parsed.is_none() {
                continue;
            }
            let mut end = start + 1;
            while let Some(next) = paragraphs.get(end)
                && entries[end].is_none()
                && !heading(next.trim())
                && !starts_byline(next.trim())
            {
                continuation[end] = true;
                end += 1;
            }
            if end > start + 1 {
                joined.push((start, paragraphs[start..end].join(" ")));
            }
        }
        for (start, text) in &joined {
            entries[*start] = entry(text);
        }
        let mut known = Known::new(
            self,
            state
                .index
                .snapshot()
                .objects()
                .iter()
                .filter_map(|object| object.object.as_record()),
            entries.iter().flatten().cloned(),
            cancel,
        )?;
        // A damaged list line still casts doubt on either clue we can read.
        let mut in_list = false;
        for (line, entry) in request.paragraphs.iter().zip(&entries) {
            cancel.check()?;
            if entry.as_ref().is_some_and(|(_, people)| !people.is_empty()) {
                in_list = true;
                continue;
            }
            let line = line.trim();
            let heading = heading(line);
            let first = numbered(line).map_or(line, |(_, rest)| rest);
            if entry.is_some() || !heading && (starts_byline(line) || in_list && !first.starts_with('(')) {
                // Even a damaged year suffix must not hide a competing date.
                for digits in first.split(|c: char| !c.is_ascii_digit()).filter(|s| s.len() == 4) {
                    known.damaged.insert(digits.to_owned());
                }
                let before = first.split('(').next().unwrap_or(first);
                if let Some(person) = byline(before).and_then(|names| names.into_iter().next()) {
                    known.damaged.insert(person.family);
                }
                if let Some(name) = first.split([',', '(', '.']).next() {
                    known.damaged.insert(normalize(name));
                }
            }
            in_list |= heading || entry.is_some();
        }
        let mut citations = Vec::new();
        let mut quotes = Vec::new();
        for (paragraph, text) in request.paragraphs.iter().enumerate() {
            cancel.check()?;
            // A possible continuation can also be prose after the list. Offer it, but ask.
            if entries[paragraph].is_none() {
                known.read(paragraph, text, continuation[paragraph], &mut citations, &mut quotes);
            }
        }
        Ok(TypedResult { citations })
    }
}

fn heading(line: &str) -> bool {
    line.len() < 40 && matches!(normalize(line).as_str(), "references" | "bibliography" | "works cited")
}

fn starts_byline(line: &str) -> bool {
    let line = numbered(line).map_or(line, |(_, rest)| rest);
    line.split_once(',').is_some_and(|(name, tail)| {
        author_name(name).is_some() && !line.starts_with('(') && tail.split_whitespace().next().is_some_and(initials)
    })
}

/// `text` as an entry of a reference list, with or without a number.
fn entry(text: &str) -> Option<(Evidence<'_>, Vec<Person>)> {
    let text = text.trim();
    let numbered = numbered(text);
    let text = numbered.map_or(text, |(_, rest)| rest);
    // A second date can belong to the same entry. "Reprinted in 2001."
    // otherwise looks like a surname followed by a year.
    if text.starts_with(['(', '[', '‘', '“', '\'', '"'])
        || text.split_whitespace().next().is_some_and(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "reprint" | "reprinted" | "edition" | "vol." | "volume"
            )
        })
    {
        return None;
    }
    let (before, mut evidence) = if let Some((before, mut evidence)) = reference_parts(text) {
        let year = year_in(text)?;
        if text[..year.from].trim_end_matches([' ', ',', '(']) != before {
            return None;
        }
        // Keep the entire entry after the date. The title guess only ranks suggestions.
        let tail = &text[year.to..];
        evidence.shown = tail
            .strip_prefix(").")
            .or_else(|| tail.strip_prefix('.'))
            .unwrap_or(tail)
            .trim();
        evidence.letter = year.letter;
        (before, evidence)
    } else {
        // Vancouver puts the year after the journal or publisher.
        let (number, _) = numbered?;
        let (before, rest) = text.split_once(". ")?;
        let year = year_in(rest)?;
        let (title, _) = rest.split_once(". ")?;
        if year.from <= title.len() {
            return None;
        }
        (
            before,
            Evidence {
                year: Some(year.year),
                letter: year.letter,
                title: Some(title),
                shown: rest,
                number: Some(number),
                ..Evidence::identified(identifiers_in(text))
            },
        )
    };
    let authors = byline(before).unwrap_or_default();
    // An unreadable byline can still suggest a work, never settle it.
    evidence.author = Some(match authors.first() {
        Some(first) => first.family.clone(),
        None => author_name(before)?,
    });
    evidence.coauthors = authors.iter().skip(1).map(|name| name.family.clone()).collect();
    Some((evidence, authors))
}

impl<'a> Known<'a> {
    fn new(
        engine: &'a Engine,
        records: impl Iterator<Item = &'a Record>,
        list: impl Iterator<Item = (Evidence<'a>, Vec<Person>)>,
        cancel: &Cancellation,
    ) -> Result<Self, EngineError> {
        let mut works: Vec<(&Record, Metadata<'_>)> = Vec::new();
        let mut keys: BTreeMap<&str, usize> = BTreeMap::new();
        let mut by_year: BTreeMap<u16, BTreeMap<String, Vec<usize>>> = BTreeMap::new();
        for record in records {
            cancel.check()?;
            // Copies of one work in two libraries are one.
            if let Ok(Some(key)) = record.citation_key() {
                let first = *keys.entry(key).or_insert(works.len());
                if works
                    .get(first)
                    .is_some_and(|(other, _)| record.csl == other.csl && record.same_work_as(other, key))
                {
                    continue;
                }
            }
            let metadata = Metadata::read(|field| record.csl.get(field), record_doi(record));
            if let Some(year) = metadata.year {
                let names: BTreeSet<_> = [&metadata.author, &metadata.full_author]
                    .into_iter()
                    .flatten()
                    .collect();
                for name in names {
                    let named = by_year.entry(year).or_default();
                    named.entry(name.clone()).or_default().push(works.len());
                }
            }
            works.push((record, metadata));
        }
        let mut known = Self {
            engine,
            list: Vec::new(),
            damaged: BTreeSet::new(),
            works,
            by_year,
        };
        let ids: Vec<Vec<Identifier>> = known.works.iter().map(|(record, _)| of_record(record)).collect();
        for (evidence, authors) in list {
            cancel.check()?;
            // An ISBN can be a chapter's, so it doesn't settle which work it is.
            let given: Vec<_> = (evidence.ids.iter())
                .filter(|id| id.kind != "isbn")
                .map(Identifier::of_work)
                .collect();
            let works = (known.works.iter().zip(&ids).enumerate())
                .filter(|(_, ((_, metadata), ids))| {
                    given.iter().any(|id| ids.contains(id))
                        || metadata.matches_author(&evidence) && metadata.matches_title(&evidence)
                })
                .map(|(at, _)| at)
                .collect();
            known.list.push(Listed {
                evidence,
                authors,
                works,
            });
        }
        Ok(known)
    }

    fn read(
        &self,
        paragraph: usize,
        text: &str,
        continuation: bool,
        citations: &mut Vec<TypedCitation>,
        quotes: &mut Vec<char>,
    ) {
        let mut open = None;
        for (at, mark) in text.char_indices() {
            match mark {
                // A contraction or a trailing possessive can be inside the quotation.
                // If the latter could also close it, keep asking until a clear close.
                '’' | '\'' if apostrophe(&text[..at], &text[at + mark.len_utf8()..]) => {}
                close if quotes.last() == Some(&close) => {
                    quotes.pop();
                }
                '"' | '\'' | '“' | '„' | '«' | '»' | '「' | '『' | '‘' | '‹' | '《' | '〈' | '‚' => {
                    quotes.push(match mark {
                        '“' => '”',
                        '„' => '“',
                        '«' => '»',
                        '»' => '«',
                        '「' => '」',
                        '『' => '』',
                        '‘' => '’',
                        '‹' => '›',
                        '《' => '》',
                        '〈' => '〉',
                        '‚' => '‘',
                        _ => mark,
                    });
                }
                '(' => open = Some((at, !quotes.is_empty())),
                ')' => {
                    let Some((start, quoted)) = open.take() else { continue };
                    let end = at + 1;
                    let inside = &text[start + 1..at];
                    let year = year_in(inside).filter(|year| year.from == 0);
                    let found = match year {
                        Some(year) => self
                            .narrative(&text[..start], inside, year)
                            .map(|(from, reference)| (from, vec![reference])),
                        None => self.group(inside).map(|references| (start, references)),
                    };
                    let Some((from, mut references)) = found else { continue };
                    for reference in &mut references {
                        if quoted || !quotes.is_empty() {
                            reference.doubt.get_or_insert(TypedDoubt::Quoted);
                        } else if continuation {
                            reference.doubt.get_or_insert(TypedDoubt::Ambiguous);
                        }
                    }
                    let (written, cite) = (&text[from..end], &text[start..end]);
                    if cite.encode_utf16().count() > MAX_CITATION {
                        continue;
                    }
                    citations.push(TypedCitation {
                        paragraph,
                        text: written.to_owned(),
                        cite: cite.to_owned(),
                        nth: text[..start].matches(cite).count(),
                        references,
                    });
                }
                _ => {}
            }
        }
    }

    /// `Fen, 2021; see Vale & Ito, 2019, p. 4`: none when it cites nothing.
    fn group(&self, inside: &str) -> Option<Vec<TypedReference>> {
        let mut cites = false;
        let references = inside
            .split(';')
            .map(|part| {
                let part = part.trim();
                let (prefix, rest) = split_signal(part);
                let read = self.named(rest);
                cites |= read.is_some() || self.mentions(part);
                let mut reference = match read.map(|named| (place(&rest[named.year.to..]), named)) {
                    Some((Ok(locator), named)) => self.settle(&named, locator),
                    _ => TypedReference::unread(),
                };
                reference.prefix = prefix.map(str::to_owned);
                reference.text = part.to_owned();
                reference
            })
            .collect();
        cites.then_some(references)
    }

    /// `Fen & Vale, 2021`. Without the comma, `May 2021` names a month as well
    /// as `Fen 2021` a work, so then the list or the library must have it.
    fn named<'t>(&self, text: &'t str) -> Option<Named<'t>> {
        let year = year_in(text)?;
        let written = text[..year.from].trim_end();
        let named = names(written.trim_end_matches(','), year)?;
        (written.ends_with(',') || !self.works(&named).is_empty() || self.listed(&named).next().is_some())
            .then_some(named)
    }

    /// Whether `text` ends in the name of an author with a work from the year after it.
    fn mentions(&self, text: &str) -> bool {
        let Some(year) = year_in(text) else { return false };
        let written = normalize(text[..year.from].trim_end_matches([' ', ',']));
        let named = |author: &String| {
            let before = written.strip_suffix(author.as_str());
            before.is_some_and(|before| !before.ends_with(char::is_alphanumeric))
        };
        self.authors(year.year).any(named)
    }

    /// The authors in the sentence `before` the brackets whose work from
    /// `year` they give, and where the first name starts.
    fn narrative(&self, before: &str, inside: &str, year: Year<'_>) -> Option<(usize, TypedReference)> {
        let written = before.trim_end();
        let starts: Vec<_> = (written.char_indices())
            .filter(|(at, c)| {
                c.is_alphanumeric()
                    && !written[..*at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '\'' | '’'))
            })
            .map(|(at, _)| at)
            .collect();
        // The longest names first: "Fen and Vale" before "Vale".
        let near = &starts[starts.len().saturating_sub(16)..];
        let (from, named) = near.iter().find_map(|&from| {
            let name = &written[from..];
            let name = ["'s", "’s"]
                .into_iter()
                .find_map(|own| name.strip_suffix(own))
                .unwrap_or(name);
            let named = names(name, year)?;
            let has = |coauthors: &[String]| named.others.iter().all(|name| coauthors.contains(name));
            (self.listed(&named).any(|listed| has(&listed.evidence.coauthors))
                || (self.works(&named).iter()).any(|&at| has(&self.works[at].1.coauthors)))
            .then_some((from, named))
        })?;
        // "Vale and Fen (2021)" is no work of Fen's when no list has the two together.
        let joined = [" and", " &"]
            .iter()
            .find_map(|and| written[..from].trim_end().strip_suffix(and));
        let last = joined.and_then(|before| before.split_whitespace().next_back());
        let another =
            last.is_some_and(|word| word.ends_with(char::is_alphabetic) && word.starts_with(char::is_uppercase));
        let mut reference = match place(&inside[year.to..]) {
            Ok(locator) if !another => self.settle(&named, locator),
            _ => TypedReference::unread(),
        };
        reference.text = format!("{}({inside})", &before[from..]);
        reference.suppress_author = true;
        reference.doubt.get_or_insert(TypedDoubt::Ambiguous);
        Some((from, reference))
    }

    fn authors(&self, year: u16) -> impl Iterator<Item = &String> {
        let listed = self
            .list
            .iter()
            .filter(move |listed| listed.evidence.year == Some(year));
        let listed = listed.filter_map(|listed| listed.evidence.author.as_ref());
        (self.by_year.get(&year).into_iter())
            .flat_map(BTreeMap::keys)
            .chain(listed)
    }

    fn works(&self, named: &Named<'_>) -> &[usize] {
        (self.by_year.get(&named.year.year))
            .and_then(|authors| authors.get(&named.first))
            .map_or(&[], Vec::as_slice)
    }

    fn listed(&self, named: &Named<'_>) -> impl Iterator<Item = &Listed<'a>> {
        self.list.iter().filter(|listed| {
            listed.evidence.author.as_ref() == Some(&named.first) && listed.evidence.year == Some(named.year.year)
        })
    }

    fn settle(&self, named: &Named<'_>, locator: Option<Locator>) -> TypedReference {
        let library = self.works(named);
        let mut listed: Vec<_> = self.listed(named).collect();
        // The letter says which of the list's works it is, not which of the library's.
        listed.sort_by_key(|listed| listed.evidence.letter != named.year.letter);
        let mut candidates: Vec<usize> = Vec::new();
        for &work in listed.iter().flat_map(|listed| &listed.works).chain(library) {
            if !candidates.contains(&work) {
                candidates.push(work);
            }
        }
        let doubt = match (candidates.as_slice(), listed.as_slice()) {
            ([], _) => Some(TypedDoubt::NotInLibrary),
            _ if named.year.letter.is_some() || listed.len() > 1 || library.len() > 1 => Some(TypedDoubt::Several),
            (_, []) => Some(TypedDoubt::NotListed),
            ([work], [listed])
                if library == [*work]
                    && !self.damaged.contains(&named.first)
                    && !self.damaged.contains(&named.year.year.to_string())
                    && agrees(&self.works[*work], listed, named, locator.as_ref()) =>
            {
                (MONTHS.contains(&named.first.as_str())
                    || matches!(named.first.as_str(), "spring" | "summer" | "autumn" | "fall" | "winter"))
                .then_some(TypedDoubt::Ambiguous)
            }
            _ => Some(TypedDoubt::Differs),
        };
        TypedReference {
            locator,
            candidates: (candidates.iter().take(MAX_CANDIDATES))
                .map(|&at| TypedCandidate::of(self.works[at].0, (candidates.len() > 1).then_some(self.engine)))
                .collect(),
            doubt,
            ..TypedReference::unread()
        }
    }
}

fn apostrophe(before: &str, after: &str) -> bool {
    before.ends_with(char::is_alphanumeric)
        && (after.starts_with(char::is_alphanumeric)
            || before.ends_with(['s', 'S'])
            || after.trim_start().is_empty()
            || after.trim_start().starts_with(char::is_lowercase))
}

/// A surname and title can find a candidate even when the list rules it out.
fn agrees(
    (record, work): &(&Record, Metadata<'_>),
    entry: &Listed<'_>,
    named: &Named<'_>,
    locator: Option<&Locator>,
) -> bool {
    let listed = &entry.evidence;
    listed.letter.is_none()
        && work.year == listed.year
        && (listed.doi.is_none() || work.doi == listed.doi)
        && work.matches_author(listed)
        && initials_agree(record, &entry.authors)
        && (if named.et_al {
            entry.authors.len() >= 3 && named.others.is_empty()
        } else {
            named.others == listed.coauthors
        })
        && locator.is_none_or(|loc| {
            loc.term != LocatorTerm::Page
                || work
                    .pages
                    .is_none_or(|pages| within_pages(&loc.value, pages) == Some(true))
                    && scalar(record, "number-of-pages").is_none_or(|total| {
                        let Ok(limit) = total.trim().parse::<u64>() else {
                            return false;
                        };
                        super::page_ranges(&loc.value)
                            .is_some_and(|ranges| ranges.iter().all(|&(first, last)| first > 0 && last <= limit))
                    })
        })
        && accounted(record, work, listed).is_some()
}

// Consume only a complete field at the cursor. Never search ahead for a
// familiar word: even a second copy of a valid field needs an explanation.
fn take<'a>(text: &'a str, field: &str) -> Option<&'a str> {
    let field = strip_markup(field);
    let mut words = field
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .peekable();
    words.peek()?;
    let mut rest = text;
    for word in words {
        rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
        let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
        if normalize(&rest[..end]) != normalize(word) {
            return None;
        }
        rest = &rest[end..];
    }
    Some(rest)
}

fn separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '“' | '”' | '"' | '(' | ')' | '[' | ']')
}

fn punctuation(text: &str) -> &str {
    text.trim_matches(separator)
}

// Search folds signs and compatibility characters. A tick needs the title
// itself, including C++, Greek letters and the distinction between 2, ² and ₂.
fn take_title<'a>(text: &'a str, title: &str) -> Option<&'a str> {
    // Plain paragraphs cannot confirm a run's vertical position.
    if title.split('<').skip(1).any(|tag| {
        let name = tag.split('>').next().unwrap_or_default().trim();
        name.eq_ignore_ascii_case("sup") || name.eq_ignore_ascii_case("sub")
    }) {
        return None;
    }
    let title = strip_markup(title);
    let title = title.trim().trim_end_matches('.');
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '“' | '"'));
    let (written, rest) = text.split_at_checked(title.len())?;
    if title.is_empty() || !written.eq_ignore_ascii_case(title) || !rest.is_empty() && !rest.starts_with(separator) {
        return None;
    }
    Some(rest)
}

/// Read the entry in publication order. A number is only consumed in
/// its own slot, including the shorter last page in a Vancouver range.
fn accounted(record: &Record, work: &Metadata<'_>, entry: &Evidence<'_>) -> Option<()> {
    let field = |key| record.csl.get(key).and_then(serde_json::Value::as_str);

    let mut text = entry.shown.trim_end_matches('.');
    if let Some((before, last)) = text.rsplit_once(char::is_whitespace) {
        let doi = ["https://doi.org/", "http://doi.org/", "http://dx.doi.org/", "doi:"]
            .iter()
            .find_map(|prefix| last.strip_prefix(prefix))
            .unwrap_or(last);
        if field("URL") == Some(last) || work.doi.as_ref().is_some_and(|id| id.eq_ignore_ascii_case(doi)) {
            text = before.trim_end().strip_suffix("Retrieved from").unwrap_or(before);
        }
    }
    if let Some(date) = text.strip_prefix(',') {
        let (date, title) = date.split_once(").")?;
        let mut parts = date.split_whitespace();
        let month = parts.next()?;
        let month = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(month));
        let issued = &record.csl.get("issued")?["date-parts"][0];
        if issued[1].as_u64()? != month? as u64 + 1
            || parts.next().is_some_and(|day| day.parse().ok() != issued[2].as_u64())
        {
            return None;
        }
        text = title;
    }
    let rest = take_title(text, field("title")?)?;
    let numbered = entry.number.is_some();
    let mut tail = punctuation(rest);
    if tail.is_empty() {
        return (!numbered).then_some(());
    }
    if !tail.starts_with(char::is_alphanumeric) {
        return None;
    }
    if let Some(edition) = scalar(record, "edition")
        && let Ok(number) = edition.parse::<u32>()
    {
        let ordinal = match number % 100 {
            11..=13 => "th",
            n if n % 10 == 1 => "st",
            n if n % 10 == 2 => "nd",
            n if n % 10 == 3 => "rd",
            _ => "th",
        };
        if let Some(after) = tail.strip_prefix(&format!("{edition}{ordinal} ed")) {
            tail = punctuation(after);
            if tail.is_empty() && !numbered {
                return Some(());
            }
        }
    }
    if field("type") == Some("manuscript") && matches!(tail, "Preprint" | "Manuscript" | "Unpublished manuscript") {
        return Some(());
    }
    let chapter = tail.strip_prefix("In ");
    if let Some(after) = chapter {
        tail = after;
        if let Some((people, after)) = after.split_once("(Ed.)").or_else(|| after.split_once("(Eds.)")) {
            if !people_agree(record.csl.get("editor")?.as_array()?, &byline(people)?) {
                return None;
            }
            tail = punctuation(after);
        }
    }
    let journal = field("container-title");
    let container = journal
        .and_then(|name| take(tail, name))
        .or_else(|| take(tail, field("container-title-short")?))
        .or_else(|| {
            if field("type") != Some("article-journal") {
                return None;
            }
            let short = ibis_csl::medline_abbreviation(&strip_markup(journal?), field("ISSN").unwrap_or_default())?;
            take(tail, &short)
        });
    if let Some(after) = container {
        let after = after.trim_start_matches(['.', ' ']);
        let after = if numbered {
            after.strip_prefix(&work.year?.to_string())?
        } else {
            after
        };
        // Chapters can give both the book and its publisher.
        if let Some((pages, publisher)) = after.split_once("). ") {
            journal_details(record, pages, numbered)?;
            tail = publisher;
        } else {
            return journal_details(record, after, numbered);
        }
    }
    if chapter.is_some() && container.is_none() {
        return None;
    }
    if let Some(place) = field("publisher-place")
        && let Some(after) = take(tail, place).and_then(|s| s.strip_prefix(':'))
    {
        tail = after;
    }
    let rest = punctuation(take(tail, field("publisher")?)?);
    if numbered {
        (rest == work.year?.to_string()).then_some(())
    } else {
        rest.is_empty().then_some(())
    }
}

fn scalar(record: &Record, key: &str) -> Option<String> {
    let value = record.csl.get(key)?;
    Some(value.as_str().map_or_else(|| value.to_string(), str::to_owned))
}

fn journal_details(record: &Record, text: &str, numbered: bool) -> Option<()> {
    let text = text.trim();
    if text.is_empty() {
        return Some(());
    }
    let text = text.strip_prefix([',', ';']).unwrap_or(text).trim_start();
    let mut rest = text;
    if !["pp.", "p.", "(pp.", "(p."].iter().any(|label| text.starts_with(label)) {
        rest = text
            .strip_prefix("Vol.")
            .unwrap_or(text)
            .trim_start()
            .strip_prefix(&scalar(record, "volume")?)?
            .trim_start();
        if let Some(issue) = rest.strip_prefix('(') {
            rest = issue
                .strip_prefix(&scalar(record, "issue")?)?
                .strip_prefix(')')?
                .trim_start();
        }
        if rest.is_empty() {
            return Some(());
        }
        rest = rest.strip_prefix([',', ':'])?.trim_start();
    }
    let rest = rest.trim_start_matches('(');
    let rest = rest
        .strip_prefix("pp.")
        .or_else(|| rest.strip_prefix("p."))
        .unwrap_or(rest);
    let written = rest.trim().replace(['–', '—'], "-");
    let pages = scalar(record, "page")?.replace("--", "-").replace(['–', '—'], "-");
    if written == pages {
        return Some(());
    }
    // Vancouver may omit the repeated leading digits of the last page.
    let (first, last) = pages.split_once('-')?;
    let short = written.strip_prefix(first)?.strip_prefix('-')?;
    if !numbered || short.is_empty() || first.len() != last.len() || !pages.is_ascii() || !last.ends_with(short) {
        return None;
    }
    let omitted = last.len() - short.len();
    (first[..omitted] == last[..omitted]).then_some(())
}

#[derive(Clone)]
struct Person {
    family: String,
    given: Vec<String>,
    suffix: String,
}

fn initials(word: &str) -> bool {
    let letters = word.trim_end_matches('.');
    !letters.is_empty()
        && letters
            .split('.')
            .all(|part| !part.is_empty() && part.chars().count() <= 4 && part.chars().all(char::is_uppercase))
}

fn given_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for word in text.split_whitespace() {
        let plain = normalize(word);
        if initials(word) {
            names.extend(plain.chars().filter(|c| c.is_alphabetic()).map(|c| c.to_string()));
        } else {
            names.extend(plain.split_whitespace().map(str::to_owned));
        }
    }
    names
}

/// A comma after a bare surname introduces given names. After a complete
/// name (initials first or last) it starts the next person. A suffix never
/// takes a person's place.
fn byline(text: &str) -> Option<Vec<Person>> {
    let suffix = |word: &str| matches!(word.trim_end_matches('.'), "Jr" | "Sr" | "II" | "III" | "IV");
    let mut people = Vec::new();
    for (at, group) in text.replace(" and ", " & ").split('&').enumerate() {
        let mut parts = group.trim().trim_end_matches(',').split(',').map(str::trim).peekable();
        while let Some(name) = parts.next() {
            let mut words: Vec<_> = name.split_whitespace().collect();
            let mut ending = if suffix(words.last()?) { words.pop()? } else { "" };
            if let Some(part) = parts.next_if(|part| suffix(part)) {
                if !ending.is_empty() {
                    return None;
                }
                ending = part;
            }
            let given = if initials(words.first()?) {
                let n = words.iter().take_while(|word| initials(word)).count();
                words.drain(..n).collect::<Vec<_>>().join(" ")
            } else if initials(words.last()?) {
                let n = words.iter().rev().take_while(|word| initials(word)).count();
                words.split_off(words.len() - n).join(" ")
            } else if at > 0 && parts.peek().is_none() && words.len() > 1 {
                let last = words.pop()?;
                std::mem::replace(&mut words, vec![last]).join(" ")
            } else {
                parts.next().unwrap_or_default().to_owned()
            };
            if let Some(part) = parts.next_if(|part| suffix(part)) {
                if !ending.is_empty() {
                    return None;
                }
                ending = part;
            }
            let family = words.join(" ");
            let family = author_name(&family).filter(|read| *read == normalize(&family))?;
            people.push(Person {
                family,
                given: given_names(&given),
                suffix: normalize(ending),
            });
        }
    }
    Some(people)
}

fn initials_agree(record: &Record, written: &[Person]) -> bool {
    let Some(authors) = record
        .csl
        .get("author")
        .or_else(|| record.csl.get("editor"))
        .and_then(serde_json::Value::as_array)
    else {
        return false;
    };
    people_agree(authors, written)
}

fn people_agree(authors: &[serde_json::Value], written: &[Person]) -> bool {
    !written.is_empty()
        && written.len() == authors.len()
        && written.iter().zip(authors).all(|(person, name)| {
            let field = |key: &str| strip_markup(name[key].as_str().unwrap_or_default());
            let family = if name["family"].is_string() {
                field("family")
            } else {
                field("literal")
            };
            let full = format!("{} {family}", field("non-dropping-particle"));
            let given = given_names(&field("given"));
            (person.family == normalize(&family) || person.family == normalize(&full))
                && person.suffix == normalize(&field("suffix"))
                && (person.given.len() == given.len()
                    && person
                        .given
                        .iter()
                        .zip(&given)
                        .all(|(a, b)| a == b || a.chars().count() == 1 && b.starts_with(a)))
        })
}

impl TypedReference {
    fn unread() -> Self {
        Self {
            text: String::new(),
            prefix: None,
            locator: None,
            suppress_author: false,
            candidates: Vec::new(),
            doubt: Some(TypedDoubt::Unread),
        }
    }
}

fn year_in(text: &str) -> Option<Year<'_>> {
    let bytes = text.as_bytes();
    let word = |c: char| c.is_alphanumeric();
    let mut from = 0;
    while let Some(at) = text[from..].find(|c: char| c.is_ascii_digit()).map(|at| from + at) {
        let digits = bytes[at..].iter().take_while(|byte| byte.is_ascii_digit()).count();
        let end = at + digits;
        let year = text[at..end]
            .parse()
            .ok()
            .filter(|year| digits == 4 && (1000..=2999).contains(year));
        let letter = text[end..]
            .chars()
            .next()
            .filter(char::is_ascii_lowercase)
            .map(|_| &text[end..=end]);
        let to = end + usize::from(letter.is_some());
        if let Some(year) = year
            && !text[..at].ends_with(word)
            && !text[to..].starts_with(word)
        {
            return Some(Year {
                year,
                letter,
                from: at,
                to,
            });
        }
        from = end;
    }
    None
}

/// The place after a year: none, one with a label, or a page by itself, as
/// Chicago writes it. Another year is no page.
fn place(tail: &str) -> Result<Option<Locator>, ()> {
    let tail = tail.trim();
    let Some(place) = tail.strip_prefix([',', ':']) else {
        return if tail.is_empty() { Ok(None) } else { Err(()) };
    };
    let place = place.trim();
    let page = || {
        let pages = place.split(['-', '–']).all(|page| {
            let page = page.parse::<u32>();
            page.is_ok_and(|page| !(1000..=2999).contains(&page))
        });
        pages.then(|| Locator {
            term: LocatorTerm::Page,
            value: place.to_owned(),
        })
    };
    let place = if place.starts_with(char::is_numeric) {
        page()
    } else {
        read_alone(place)
    };
    place.map(Some).ok_or(())
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The first author's name and the others', in text that has nothing else.
fn names<'t>(text: &str, year: Year<'t>) -> Option<Named<'t>> {
    let text = text.trim();
    let head = [" et al.", " et al"]
        .into_iter()
        .find_map(|others| text.strip_suffix(others));
    let list = head
        .unwrap_or(text)
        .trim_end_matches([' ', ','])
        .replace(" & ", ",")
        .replace(" and ", ",");
    let mut names = Vec::new();
    for name in list.split(',').map(str::trim).filter(|name| !name.is_empty()) {
        let read = author_name(name).filter(|read| *read == normalize(name))?;
        names.push(read);
    }
    let first = names.first()?.clone();
    if names.len() > 1 && names.iter().any(|name| MONTHS.contains(&name.as_str())) {
        return None;
    }
    Some(Named {
        first,
        others: names.split_off(1),
        et_al: head.is_some(),
        year,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use TypedDoubt::*;

    const LIBRARY: &str = r#"
@article{fen2021, title={Invented harbours}, author={Fen, Tavi}, year={2021}, journal={Journal of Invented Places}, volume={9}, number={1}, pages={1--90}}
@article{vale2019, title={Estuary lanterns}, author={Vale, Mira and Ito, Kei}, year={2019}, journal={Journal of Invented Places}, volume={8}, number={1}, pages={7--12}}
@article{dale2015, title={River walls}, author={Dale, Ana and Wren, Bo and Orr, Lin}, year={2015}, journal={Journal of Invented Places}, volume={4}, number={2}, pages={1--9}}
@article{dyk2018, title={Salt meadows}, author={van Dyk, Sam}, year={2018}, journal={Journal of Invented Places}, volume={6}, number={1}, pages={3--9}}
@article{moss2020x, title={Invented mirrors}, author={Moss, Tern}, year={2020}}
@article{moss2020y, title={Invented lanterns}, author={Moss, Tern}, year={2020}}
@article{rook2017, title={Winter tides}, author={Rook, Eli}, year={2017}}
@article{sedge2012, title={Another study altogether}, author={Sedge, Ana}, year={2012}}
@article{may2014, title={Unlisted notes}, author={May, Ola}, year={2014}}
@article{pell2016a, title={Tidal clocks}, author={Pell, Ida}, year={2016}}
@article{pell2016b, title={Tidal bells}, author={Pell, Ida}, year={2016}}
"#;
    const LIST: [&str; 9] = [
        "References",
        "Dale, A., Wren, B., & Orr, L. (2015). River walls. Journal of Invented Places, 4(2), 1–9.",
        "Fen, T. (2021). Invented harbours. Journal of Invented Places, 9(1), 1–90.",
        "Harrow, J. (2018). A paper nobody has. Journal of Invented Places, 7(1), 3–9.",
        "Moss, T. (2020a). Invented lanterns. Journal of Invented Places, 8(1), 1–4.",
        "Moss, T. (2020b). Invented mirrors. Journal of Invented Places, 8(2), 5–8.",
        "Pell, I. (2016). Tidal bells. Journal of Invented Places, 5(1), 5–8.",
        "Sedge, A. (2012). Reeds in winter. Journal of Invented Places, 2(1), 5–8.",
        "Vale, M., & Ito, K. (2019). Estuary lanterns. Journal of Invented Places, 8(1), 7–12.",
    ];

    const HOLLOW: &str = "Hollow, B. (1998). Pilots and their promises. Paper Sky Press.";
    const MOOR: &str = "Nguyễn, T. H. (2032). Mooring by moonlight. Journal of Imaginary Coasts, 13(1), 5-21. https://doi.org/10.5555/paper.moor";
    const REVIEW: &str = r#"
@book{hollow, author={Hollow, Bram}, year={1998}, title={Pilots and their promises}, publisher={Paper Sky Press}}
@article{reed, author={Reed, Ada and Vale, Mira}, year={2025}, title={Maps of islands that drift}, journal={Sea Charts Quarterly}}
@article{vale, author={Vale, Mira}, year={2024}, title={Lantern gardens and the rhythm of imaginary cities}, journal={Journal of Invented Landscapes}}
@article{moor, author={Nguyễn, Thị Hà}, year={2032}, title={Mooring by moonlight}, journal={Journal of Imaginary Coasts}, volume={13}, number={1}, pages={5--21}, doi={10.5555/paper.moor}}
@unpublished{fog, author={Kestrelane, Imri}, year={2023}, title={Clockwork fog: a folding theory}, doi={10.0000/messy.fog.v1}}
@article{published, author={Kestrelane, Imri and Reedmere, Lio}, year={2024}, title={A folding theory of clockwork fog}}
@book{translation, author={Author, Ana}, year={2019}, title={A Translated Work}, translator={Translator, Tom}, publisher={Synthetic Press}}
@report{weather, author={{Institute for Invented Weather}}, year={2030}, title={Storm warnings, 2020 to 2029}}
@article{white, author={Weiß, Hans}, year={2016}, title={Schlaf und Gedächtnis}, journal={Synthetische Zeitschrift}}
@book{nacre, author={Nacre, Vera}, year={2018}, title={Clockwork: an introduction}, publisher={Tides on paper}}
@book{oro, author={Oro, Teo}, year={2015}, title={A Book of Bridges}, publisher={Invented Press}}
@incollection{kim, author={Kim, Su}, year={2018}, title={A Chapter on Tides}}
@book{lind1, author={Lind, Erik}, year={2029}, title={Ice}}
@book{lind2, author={Lind, Maja}, year={2029}, title={Frost}}
"#;

    #[test]
    fn narratives_offer_the_work_but_never_choose_it() {
        for (entry, key, sentences) in [
            (
                HOLLOW,
                "hollow",
                &[
                    "Ada Hollow (1998) disagreed.",
                    "A. Hollow (1998) disagreed.",
                    "de Hollow (1998) disagreed.",
                    "Ray‑Hollow (1998) disagreed.",
                    "Vale und Hollow (1998) disagree.",
                    "Hollow’s (1998)",
                ][..],
            ),
            (
                "Institute for Invented Weather. (2030). Storm warnings, 2020 to 2029.",
                "weather",
                &["Northern Institute for Invented Weather (2030) predicts storms."],
            ),
            (
                "Reed, A., & Vale, M. (2025). Maps of islands that drift. Sea Charts Quarterly.",
                "reed",
                &[
                    "Reed (2025) wrote it.",
                    "Reed's (2025) map.",
                    "Reed et al. (2025) wrote it.",
                ],
            ),
            (
                "Weiß, H. (2016). Schlaf und Gedächtnis. Synthetische Zeitschrift.",
                "white",
                &["Farbe: Weiß (2016)"],
            ),
            (
                "Nacre, V. (2018). Clockwork: an introduction. Tides on paper.",
                "nacre",
                &["Matière : Nacre (2018)"],
            ),
            (
                "Oro, T. (2015). A Book of Bridges. Invented Press.",
                "oro",
                &["Metal: Oro (2015)"],
            ),
            (
                "Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities. Journal of Invented Landscapes.",
                "vale",
                &["Relevo: Vale (2024)", "Figura 1. Vale (2024)", "Vale (2024) found"],
            ),
            ("Kim, S. (2018). A Chapter on Tides.", "kim", &["Kim (2018) doğumlu?"]),
        ] {
            let found = with_library(&[sentences, &["References", entry]].concat(), REVIEW);
            assert_eq!(found.len(), sentences.len(), "{entry}");
            for citation in found {
                assert_eq!(told(&citation)[0].0, key);
                assert!(
                    citation.references[0].suppress_author && citation.references[0].doubt.is_some(),
                    "{citation:?}"
                );
                if citation.text.contains('’') {
                    assert_eq!(citation.cite, "(1998)");
                }
            }
        }
    }

    #[test]
    fn damage_and_year_letters_never_remove_a_rival() {
        let letter = "Hollow, B. (1998a). Pilots and their promises. Paper Sky Press.";
        let broken = "Hollow, B. (1998b) The other pilots. Paper Sky Press.";
        for (first, second) in [
            (letter, broken),
            (letter, ""),
            (HOLLOW, broken),
            (HOLLOW, "Hollow, B. (1999) Another work."),
            (HOLLOW, "Stone, X. (1998) Another work."),
            (HOLLOW, "Stone, X. (1998B) Another work."),
            (HOLLOW, "2. Stone, X. (1998b) Another work. Other Press."),
            (HOLLOW, "Hollow, B. (n.d.). Another work."),
        ] {
            let found = with_library(&["(Hollow, 1998)", "References", first, second], REVIEW);
            assert!(found[0].references[0].doubt.is_some(), "{first} {second}");
        }
    }

    #[test]
    fn every_claim_needs_its_own_field() {
        for (cite, entry) in [
            (
                "(Kestrelane, 2023)",
                "Kestrelane, I. (2023). Clockwork fog: a folding theory. Transactions of the Clockwork Shore, 4, 1-9.",
            ),
            (
                "(Nguyễn, 2032)",
                "Nguyễn, T. H. (2032). Mooring by moonlight. Journal of Imaginary Coasts, 17(3), 101-109.",
            ),
            (
                "(Nguyễn, 2032)",
                "Nguyễn, T. H. (2032). Mooring by moonlight. Coasts: A Different Journal, 13(1), 5-21.",
            ),
            ("(Nguyễn, 2032, p. 99)", MOOR),
            ("(Nguyễn, 2032, pp. 20–22)", MOOR),
            ("(Nguyễn, 2032)", &MOOR.replace("13(1), 5-21", "5(1), 13-21")),
            ("(Nguyễn, 2032)", &MOOR.replace("paper.moor", "paper.other")),
            ("(Nguyễn, 2032)", &MOOR.replace("Imaginary Coasts", "Other Coasts")),
            ("(Nguyễn, 2032)", &format!("{MOOR} Unexplained 13.")),
            (
                "(Author, 2019)",
                "Author, A. (2019). A Translated Work. (A. Other, Trans.). Other Press. (Original work published 1897).",
            ),
            ("(Hollow, 1998)", &HOLLOW.replace("B.", "A.")),
            ("(Hollow, 1998)", &format!("{HOLLOW} https://doi.org/10.5555/missing")),
            ("(Hollow, 1998)", &format!("{HOLLOW} Volume 17.")),
            ("(Hollow, 1998)", &format!("{HOLLOW} Unlisted imprint.")),
            (
                "(Reed, 2025)",
                "Reed, A., & Vale, M. (2025). Maps of islands that drift. Sea Charts Quarterly.",
            ),
            ("She wrote: \"We left (Hollow, 1998, pp. 4-6).\"", HOLLOW),
            ("She wrote: “We left (Hollow, 1998).”", HOLLOW),
        ] {
            let found = with_library(&[cite, "References", entry], REVIEW);
            assert!(found[0].references[0].doubt.is_some(), "{cite} {entry}");
        }
    }

    #[test]
    fn bracketed_names_pages_and_versions() {
        for (cite, entry, key) in [
            ("(Nguyễn, 2032, pp. 5–21)", MOOR, "moor"),
            ("(Hollow, 1998)", HOLLOW, "hollow"),
            (
                "(Institute for Invented Weather, 2030)",
                "Institute for Invented Weather. (2030). Storm warnings, 2020 to 2029.",
                "weather",
            ),
            (
                "(Kestrelane, 2023)",
                "Kestrelane, I. (2023). Clockwork fog: a folding theory. [Preprint]. https://doi.org/10.0000/messy.fog.v1",
                "fog",
            ),
            (
                "(Reed & Vale, 2025)",
                "Reed, A., & Vale, M. (2025). Maps of islands that drift. Sea Charts Quarterly.",
                "reed",
            ),
            (
                "(Vale, 2024)",
                "Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities. Journal of Invented Landscapes.",
                "vale",
            ),
        ] {
            assert_eq!(
                told(&with_library(&[cite, entry], REVIEW)[0]),
                [(key.to_owned(), None)],
                "{cite}"
            );
        }
        let found = with_library(
            &[
                "(Lind, 2029)",
                "(Hollow, 1998; Lind, 2029)",
                "(IIW, 2030)",
                "(Author, 2019a)",
                "(Author, 2019b)",
                "(Author, 1897/2019)",
                "(Author, 2019/1897)",
                "(Author, 1897, 2019)",
                "(Author, 2019 [1897])",
                "References",
                HOLLOW,
                "Lind, E. (2029). Ice.",
                "Lind, M. (2029). Frost.",
                "Author, A. (2019a). A Translated Work.",
                "Author, A. (2019b). Missing.",
            ],
            REVIEW,
        );
        assert_eq!(found.len(), 9);
        assert!(found.iter().all(|one| one.references.iter().any(|r| r.doubt.is_some())));
        assert!(
            with_library(
                &[
                    "[1998] [4] [1,2] (1234) Ray-Hollow (1998) (Hollow, n.d.) (Hollow, in press)",
                    HOLLOW
                ],
                REVIEW
            )
            .is_empty()
        );
    }

    #[test]
    fn letters_follow_the_list_and_distinct_records_still_ask() {
        let found = with_library(
            &[
                "(Okafor, 2031a)",
                "(Okafor, 2031b)",
                "(Vellum & Spindle, 2022)",
                "(Piers, 2025)",
                "Okafor, A. (2031a). Tide tables of an invented harbor.",
                "Okafor, A. (2031b). Lamp keepers and their ledgers.",
                "Vellum, O., & Spindle, I. (2022). Clockwork lamps and their keepers. Transactions of the Clockwork Shore.",
                "Piers, J. (2025). Sailing. Journal of Seas, 1, 1–9.",
            ],
            r#"
@article{lamps,author={Okafor, Ada},title={Lamp keepers and their ledgers},year={2031}}
@article{tides,author={Okafor, Ada},title={Tide tables of an invented harbor},year={2031}}
@article{one,author={Vellum, Orin and Spindle, Iona},title={Clockwork lamps and their keepers},journal={Transactions of the Clockwork Shore},year={2022},doi={10.0000/messy.Lamps}}
@article{two,author={Vellum, O. and Spindle, I.},title={Clockwork Lamps and Their Keepers.},journal={Trans. Clockw. Shore},year={2022},doi={10.0000/messy.Lamps}}
@article{north,author={Piers, Jan},title={Sailing},journal={Journal of Seas},volume={1},year={2025},pages={1--9}}
@article{south,author={Piers, Jan},title={Sailing},journal={Journal of Seas},volume={1},year={2025},pages={11--19}}
"#,
        );
        assert_eq!(found.len(), 4);
        assert_eq!(told(&found[0])[0].0, "tides");
        assert_eq!(told(&found[1])[0].0, "lamps");
        for citation in found {
            assert_eq!(citation.references[0].doubt, Some(Several));
            assert_eq!(citation.references[0].candidates.len(), 2);
        }
    }

    #[test]
    fn particles_editors_dates_and_editions_belong_to_their_fields() {
        let records = r#"
@article{berg,author={van der Berg, Jan and Smith, Jr., John and O'Neil, Mary-Kate},title={Particles, suffixes and apostrophes in names},date={2019-05-03},journal={Names Quarterly}}
@book{maps,author={van der Vale, Iris},title={Maps of islands that drift},publisher={Paper Sky Press},address={Northquay},year={2022},edition={2}}
@incollection{port,author={Port, Ana},title={The harbour},editor={Hill, Brie},booktitle={New maps},publisher={Paper Sky Press},pages={12--15},year={2024}}
"#;
        for (cite, entry, word) in [
            (
                "(van der Berg et al., 2019)",
                "van der Berg, J., Smith, J., Jr., & O’Neil, M.-K. (2019, May 3). Particles, suffixes and apostrophes in names. Names Quarterly.",
                "May",
            ),
            (
                "(van der Vale, 2022)",
                "van der Vale, I. (2022). Maps of islands that drift (2nd ed.). Northquay: Paper Sky Press.",
                "2nd",
            ),
            (
                "(Port, 2024)",
                "Port, A. (2024). The harbour. In B. Hill (Ed.), New maps (pp. 12–15). Paper Sky Press.",
                "Hill",
            ),
        ] {
            assert_eq!(
                with_library(&[cite, entry], records)[0].references[0].doubt,
                None,
                "{entry}"
            );
            assert!(
                with_library(&[cite, &entry.replace(word, "Other")], records)[0].references[0]
                    .doubt
                    .is_some()
            );
        }
    }

    #[test]
    fn quoted_words_can_cross_paragraphs_and_nest() {
        let found = with_library(
            &[
                "“The pilot said",
                "‘Read (Hollow, 1998).’ Then left.” (Hollow, 1998).",
                HOLLOW,
            ],
            REVIEW,
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].references[0].doubt, Some(Quoted));
        assert_eq!(found[1].references[0].doubt, None);
    }

    #[test]
    fn title_signs_and_scripts_distinguish_works() {
        assert_eq!(take_title("C++. Blue Press.", "C++"), Some(". Blue Press."));
        assert_eq!(take_title("C++. Blue Press.", "C"), None);
        assert_eq!(take_title("CO₂ and Δ.", "CO₂ and Δ"), Some("."));
        assert_eq!(take_title("CO2.", "CO<sub>2</sub>"), None);
        assert_eq!(take_title("x2.", "x<sup>2</sup>"), None);
        for (title, written) in [
            ("C", "C++"),
            ("C++", "C"),
            ("C#", "C++"),
            ("C", "C#"),
            ("A B", "A + B"),
            ("A", "A +"),
            ("A2", "A3"),
            ("α", "β"),
            ("Δ", "δ"),
            ("CO2", "CO₂"),
            ("x2", "x²"),
            ("x²", "x₂"),
            ("x<sup>2</sup>", "x2"),
        ] {
            let library = format!(
                "@book{{brook, author={{Brook, Jo}}, year={{2022}}, title={{{title} for pilots}}, publisher={{Blue Press}}}}"
            );
            let entry = format!("Brook, J. (2022). {written} for pilots. Blue Press.");
            let found = with_library(&["(Brook, 2022)", &entry], &library);
            assert!(found[0].references[0].doubt.is_some(), "{title} vs {written}");
        }
    }

    #[test]
    fn a_continuation_must_agree_with_the_same_work() {
        let title = "Hollow, B. (1998). Pilots and their promises";
        let book = REVIEW.replace(
            "publisher={Paper Sky Press}",
            "edition={2}, publisher={Paper Sky Press}",
        );
        for tail in [
            "(3rd ed.). Paper Sky Press.",
            "[Preprint].",
            "Reprinted in 2021.",
            "Reprinted in 2001. A new publisher.",
            "(Reprint, 2001). A new publisher.",
            "Vol. 3.",
            "Volume two (2001). A new publisher.",
        ] {
            let found = with_library(&["(Hollow, 1998)", title, tail], &book);
            assert_eq!(found[0].references[0].doubt, Some(Differs), "{tail}");
        }
        let edition = "(2nd ed.). Paper Sky Press.";
        for entry in [vec![title, edition], vec![title, "(2nd ed.).", "Paper Sky Press."]] {
            let mut body = vec!["(Hollow, 1998)"];
            body.extend(entry);
            assert_eq!(with_library(&body, &book)[0].references[0].doubt, None);
            assert_eq!(with_library(&body, REVIEW)[0].references[0].doubt, Some(Differs));
        }
        let entry = format!("{title} {edition}");
        assert_eq!(
            with_library(&["(Hollow, 1998)", &entry], REVIEW)[0].references[0].doubt,
            Some(Differs)
        );
        let article = [
            "(Vale, 2024)",
            "Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities.",
            "[Preprint]. Coast Archive.",
        ];
        assert_eq!(with_library(&article, REVIEW)[0].references[0].doubt, Some(Differs));

        // A cross-reference in the continuation is not safe to convert either.
        let found = with_library(
            &[
                "(Hollow, 1998)",
                HOLLOW,
                "(Nacre, 2018)",
                "Nacre, V. (2018). Clockwork: an introduction. Tides on paper.",
            ],
            REVIEW,
        );
        assert_eq!(found[1].references[0].doubt, Some(Ambiguous));
    }

    #[test]
    fn page_locators_must_fit_the_book() {
        for total in ["120", r#""120""#] {
            let library = format!(
                r#"[{{"id":"book","type":"book","author":[{{"family":"Hollow","given":"Bram"}}],
                "issued":{{"date-parts":[[1998]]}},"title":"Pilots and their promises",
                "publisher":"Paper Sky Press","number-of-pages":{total}}}]"#
            );
            let citations = with_library(
                &[
                    "(Hollow, 1998, p. 900) (Hollow, 1998, pp. 119–121) (Hollow, 1998, pp. 119–120)",
                    HOLLOW,
                ],
                &library,
            );
            assert_eq!(
                citations.iter().map(|c| c.references[0].doubt).collect::<Vec<_>>(),
                [Some(Differs), Some(Differs), None]
            );
        }
    }

    #[test]
    fn a_possessive_does_not_end_a_quotation() {
        for text in [
            "‘The pilots’ accounts don't agree (Hollow, 1998).’ Then (Hollow, 1998).",
            "'The pilots' accounts don’t agree (Hollow, 1998).' Then (Hollow, 1998).",
            "‘For conscience’ sake, read (Hollow, 1998).’ Then (Hollow, 1998).",
        ] {
            let found = with_library(&[text, HOLLOW], REVIEW);
            assert_eq!(found[0].references[0].doubt, Some(Quoted));
            assert_eq!(found[1].references[0].doubt, None);
        }
        let found = with_library(&["‘The pilots’", "accounts agree (Hollow, 1998).", HOLLOW], REVIEW);
        assert_eq!(found[0].references[0].doubt, Some(Quoted));
    }

    fn typed(body: &[&str]) -> Vec<TypedCitation> {
        with_library(body, LIBRARY)
    }

    fn with_library(body: &[&str], library: &str) -> Vec<TypedCitation> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(if library.starts_with('[') {
            "invented.json"
        } else {
            "invented.bib"
        });
        std::fs::write(&path, library).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        let dyk = "van Dyk, S. (2018). Salt meadows. Journal of Invented Places, 6(1), 3–9.";
        let paragraphs = body
            .iter()
            .chain(&LIST)
            .chain([&dyk])
            .map(|text| (*text).to_owned())
            .collect();
        let request = TypedRequest { paragraphs };
        engine
            .typed_citations(&request, &Cancellation::default())
            .unwrap()
            .citations
    }

    /// Each reference's first key, or `-`, and its doubt.
    fn told(citation: &TypedCitation) -> Vec<(String, Option<TypedDoubt>)> {
        let key = |reference: &TypedReference| {
            let first = reference.candidates.first();
            first
                .and_then(|candidate| candidate.candidate.key.clone())
                .unwrap_or("-".into())
        };
        (citation.references.iter())
            .map(|reference| (key(reference), reference.doubt))
            .collect()
    }

    #[test]
    fn a_citation_the_documents_own_list_settles_has_no_doubt() {
        for (text, cite, expected) in [
            ("(Fen, 2021)", "(Fen, 2021)", vec!["fen2021"]),
            ("(Fen 2021)", "(Fen 2021)", vec!["fen2021"]),
            ("(see Fen, 2021, pp. 4–6)", "(see Fen, 2021, pp. 4–6)", vec!["fen2021"]),
            (
                "(Vale & Ito, 2019; van Dyk, 2018)",
                "(Vale & Ito, 2019; van Dyk, 2018)",
                vec!["vale2019", "dyk2018"],
            ),
            ("(Dale et al., 2015)", "(Dale et al., 2015)", vec!["dale2015"]),
            (
                "(Dale, Wren, & Orr, 2015)",
                "(Dale, Wren, & Orr, 2015)",
                vec!["dale2015"],
            ),
            ("Fen (2021)", "(2021)", vec!["fen2021"]),
            ("Fen’s (2021, p. 88)", "(2021, p. 88)", vec!["fen2021"]),
            ("Vale and Ito (2019)", "(2019)", vec!["vale2019"]),
            ("Dale et al. (2015)", "(2015)", vec!["dale2015"]),
            ("van Dyk (2018)", "(2018)", vec!["dyk2018"]),
        ] {
            let found = typed(&[&format!("As Harbour work shows, {text} counts.")]);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert_eq!((found[0].text.as_str(), found[0].cite.as_str()), (text, cite));
            let expected: Vec<_> = expected
                .into_iter()
                .map(|key| (key.to_owned(), (text != cite).then_some(Ambiguous)))
                .collect();
            assert_eq!(told(&found[0]), expected, "{text}");
            assert_eq!(found[0].references[0].suppress_author, text != cite);
        }
        let place = |text: &str| {
            let reference = typed(&[text])[0].references[0].clone();
            (reference.prefix, reference.locator.map(|locator| locator.value))
        };
        assert_eq!(
            place("(see Fen, 2021, pp. 4–6)"),
            (Some("see".into()), Some("4–6".into()))
        );
        assert_eq!(place("(Fen 2021, 88)"), (None, Some("88".into())));
        assert_eq!(place("Fen (2021, p. 88)"), (None, Some("88".into())));
    }

    #[test]
    fn et_al_needs_coauthors_in_both_forms() {
        let found = typed(&["Fen et al. (2021) and (Fen et al., 2021)."]);
        let doubts: Vec<_> = found.iter().map(|one| one.references[0].doubt).collect();
        assert_eq!(doubts, [Some(Differs), Some(Differs)]);
    }

    #[test]
    fn a_month_or_season_can_be_a_date_even_when_listed() {
        let found = with_library(
            &[
                "In May (2021) it rained. In Winter (2022) it snowed.",
                "(May 2021) and (Winter, 2022).",
                "May, O. (2021). Rain. Journal B.",
                "Winter, I. (2022). Snow. Journal B.",
            ],
            "@article{may2021, title={Rain}, author={May, Ola}, year={2021}}
            @article{winter2022, title={Snow}, author={Winter, Ira}, year={2022}}",
        );
        assert_eq!(found.len(), 4);
        assert!(found.iter().all(|one| one.references[0].doubt.is_some()));
    }

    #[test]
    fn a_month_in_any_pane_language_can_be_a_date() {
        for month in ["Mayo", "أبريل", "五月", "皐月"] {
            let body = format!("{month} (2023)");
            let entry = format!("{month}, B. (2023). River walls. Journal B.");
            let library = format!("@article{{lake, title={{River walls}}, author={{{month}, Bea}}, year={{2023}}}}");
            let found = with_library(&[&body, &entry], &library);
            assert!(found[0].references[0].doubt.is_some(), "{month}");
        }
    }

    fn lake(authors: &str, journal: &str) -> Option<TypedDoubt> {
        let entry = format!("{authors} (2023). River walls. {journal}.");
        with_library(&["(Lake & Bay, 2023)", &entry],
            "@article{lake2023, title={River walls}, author={Lake, Bea Clare and Bay, Sam}, journal={Journal B}, year={2023}}")[0].references[0].doubt
    }

    #[test]
    fn conflicting_initials_alone_require_review() {
        assert_eq!(lake("Lake, B. C., & Bay, S.", "Journal B"), None);
        assert_eq!(lake("Lake, A. C., & Bay, S.", "Journal B"), Some(Differs));
        assert_eq!(lake("Lake, B. D., & Bay, S.", "Journal B"), Some(Differs));
        assert_eq!(lake("Lake, B. C., & Bay, P.", "Journal B"), Some(Differs));
    }

    #[test]
    fn each_initial_belongs_to_its_own_author() {
        for authors in [
            "B. C. Lake and S. Bay",
            "Lake BC, Bay S",
            "Lake B.C., Bay S.",
            "Lake, Bea Clare, & Bay, Sam",
        ] {
            assert_eq!(lake(authors, "Journal B"), None, "{authors}");
        }
        for authors in [
            "B. D. Lake and S. Bay",
            "B. C. Lake and P. Bay",
            "Lake AC, Bay S",
            "Lake BC, Bay P",
            "Lake B.C., Bay P.",
            "Lake, B. C., & Bay, P., Jr.",
            "Lake, B. C., S., & Bay",
            "Lake, Beth Clare, & Bay, Sam",
        ] {
            assert!(lake(authors, "Journal B").is_some(), "{authors}");
        }
    }

    #[test]
    fn full_names_and_suffixes_compare_with_the_same_person() {
        let check = |listed: &str, library: &str| {
            let entry = format!("{listed} (2023). River walls. Journal B.");
            let bib = format!(
                "@article{{lake, title={{River walls}}, author={{{library}}}, journal={{Journal B}}, year={{2023}}}}"
            );
            with_library(&["(Lake, 2023)", &entry], &bib)[0].references[0].doubt
        };
        for given in ["B. C.", "Bea C."] {
            assert_eq!(check("Lake, Bea Clare", &format!("Lake, {given}")), Some(Differs));
        }
        assert_eq!(check("Lake B.C.", "Lake, Bea Clare"), None);
        assert!(check("Lake B.D.", "Lake, Bea Clare").is_some());
        assert_eq!(check("Lake, B. C., Jr.", "Lake, Jr., Bea Clare"), None);
        assert!(check("Lake, B. D., Jr.", "Lake, Jr., Bea Clare").is_some());
        assert!(check("Lake, B. C., Jr.", "Lake, Sr., Bea Clare").is_some());
    }

    #[test]
    fn conflicting_journals_alone_require_review() {
        assert_eq!(lake("Lake, B. C., & Bay, S.", "Journal A"), Some(Differs));
    }

    #[test]
    fn only_known_journal_abbreviations_agree() {
        let library = "@article{lake, title={River walls}, author={Lake, Bea}, year={2023},
            journal={Journal of Clinical Oncology}, shortjournal={JCO}, volume={1}, pages={2--3}}";
        for journal in [
            "Journal of Clinical Oncology",
            "JCO",
            "J. Clin. Oncol.",
            "J Clin Oncol",
            "J Clin One",
        ] {
            let entry = format!("Lake, B. (2023). River walls. {journal}, 1, 2–3.");
            let found = with_library(&["(Lake, 2023)", &entry], library);
            let doubt = found[0].references[0].doubt;
            let expected = (journal == "J Clin One").then_some(Differs);
            assert_eq!(doubt, expected, "{journal}");
        }
    }

    #[test]
    fn identical_bylines_in_two_libraries_have_distinct_details() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        for name in ["north", "south"] {
            let path = folder.path().join(format!("{name}.bib"));
            let paper = format!(
                "@article{{fen, title={{River walls}}, author={{Fen, Bea}}, year={{2021}}, doi={{10.5555/{name}}}}}\n@book{{lee, title={{An Invented Atlas of the {name}}}, author={{Lee, Ada}}, year={{2026}}}}"
            );
            std::fs::write(&path, paper).unwrap();
            engine.open_file(&path, &cancel).unwrap();
        }
        let request = TypedRequest {
            paragraphs: vec![
                "(Fen, 2021)".into(),
                "(Lee, 2026)".into(),
                "Lee, A. (2026). An Invented Atlas of the north.".into(),
            ],
        };
        let result = engine.typed_citations(&request, &cancel).unwrap();
        assert_eq!(result.citations[1].references[0].doubt, Some(Several));
        assert_eq!(result.citations[1].references[0].candidates.len(), 2);
        let reference = &result.citations[0].references[0];
        assert_eq!(reference.doubt, Some(Several));
        assert_eq!(reference.candidates.len(), 2);
        let choices = serde_json::to_value(&reference.candidates).unwrap();
        for name in ["north", "south"] {
            assert!(
                choices.as_array().unwrap().iter().any(|choice| choice["detail"]
                    .as_str()
                    .is_some_and(|text| text.contains(&format!("10.5555/{name}")))),
                "{choices}"
            );
        }
    }

    #[test]
    fn two_works_by_one_author_from_one_year_are_always_asked() {
        // The list's letter says which it is, so that one comes first.
        assert_eq!(
            told(&typed(&["(Moss, 2020a)"])[0]),
            [("moss2020y".into(), Some(Several))]
        );
        assert_eq!(
            told(&typed(&["(Moss, 2020b)"])[0]),
            [("moss2020x".into(), Some(Several))]
        );
        assert_eq!(told(&typed(&["Moss (2020)"])[0])[0].1, Some(Several));
        assert_eq!(typed(&["(Moss, 2020b)"])[0].references[0].candidates.len(), 2);
        // The list has one, the library another as well.
        assert_eq!(
            told(&typed(&["(Pell, 2016)"])[0]),
            [("pell2016b".into(), Some(Several))]
        );
    }

    #[test]
    fn what_the_list_does_not_settle_is_said() {
        for (text, key, doubt) in [
            ("(Harrow, 2018)", "-", NotInLibrary),
            ("Harrow (2018)", "-", NotInLibrary),
            ("(Quill, 2011)", "-", NotInLibrary),
            ("(Rook, 2017)", "rook2017", NotListed),
            ("(May 2014)", "may2014", NotListed),
            ("(Sedge, 2012)", "sedge2012", Differs),
            ("(Fen & Vale, 2021)", "fen2021", Differs),
            ("(Fen, 2021, 2024)", "-", Unread),
            ("Fen (2021, 2024)", "-", Unread),
            ("(as in Fen, 2021)", "-", Unread),
            ("(Fen, 2021, my translation)", "-", Unread),
        ] {
            let found = typed(&[&format!("Reeds grow. {text}.")]);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert_eq!(told(&found[0]), [(key.into(), Some(doubt))], "{text}");
        }
        // One part that can't be read keeps the others.
        let found = typed(&["(Fen, 2021; Table 1)"]);
        assert_eq!(told(&found[0]), [("fen2021".into(), None), ("-".into(), Some(Unread))]);
        // Kept by the pair, never read as Ito's own.
        assert_eq!(typed(&["By Rook and Fen (2021)."])[0].references[0].doubt, Some(Unread));
        assert_eq!(
            told(&typed(&["Vale (2019) and Fen (2021)."])[1]),
            [("fen2021".into(), Some(Ambiguous))]
        );
    }

    #[test]
    fn other_brackets_and_the_list_itself_are_no_citations() {
        let text = "In May (2021) it rained (see Figure 2), twice (n = 2021), in winter (March 2021), once (2021) \
            and (Paris, March 2021) and (1990–2021) and (DOI 10.1234/2021).";
        assert_eq!(typed(&[text]), []);
    }

    #[test]
    fn each_place_is_told_from_the_same_words_before_it() {
        let found = typed(&[
            "(Fen, 2021) and é (Fen, 2021).",
            "(Fen, 2021) as Orr (2021) and Fen (2021)",
        ]);
        let places: Vec<_> = found.iter().map(|one| (one.paragraph, one.nth)).collect();
        assert_eq!(places, [(0, 0), (0, 1), (1, 0), (1, 1)]);
    }
}

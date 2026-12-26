//! The author-and-year citations a document has only as text, as after a trip
//! through another word processor, and the work each one means. The document's
//! own reference list settles that, never the library alone.
use super::{
    BTreeSet, Deserialize, Engine, EngineError, Evidence, Identifier, JsonSchema, Metadata, Record, Serialize,
    author_name, normalize, numbered, of_record, record_doi, reference,
};
use crate::service::{Cancellation, clues::ClueCandidate, error};
use ibis_core::contract::{ErrorCode, Locator, LocatorTerm};
use ibis_core::locator::read_alone;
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
    pub candidates: Vec<ClueCandidate>,
    /// Why a person must say which work it is. None when the document's own
    /// list and the library both have one work for it, the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doubt: Option<TypedDoubt>,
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
    NotInLibrary,
}

/// A work the document's own list gives.
struct Listed<'a> {
    evidence: Evidence<'a>,
    /// The library's works that this one is, by title and author or identifier.
    works: Vec<usize>,
}

struct Known<'a> {
    list: Vec<Listed<'a>>,
    works: Vec<(&'a Record, Metadata<'a>)>,
    /// The library's works by year and first author; two names for one with a particle.
    by_year: BTreeMap<u16, BTreeMap<String, Vec<usize>>>,
}

/// Authors and a year as a citation gives them.
struct Named<'t> {
    first: String,
    others: Vec<String>,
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
        let entries: Vec<_> = request.paragraphs.iter().map(|text| entry(text)).collect();
        let known = Known::new(
            state
                .index
                .snapshot()
                .objects()
                .iter()
                .filter_map(|object| object.object.as_record()),
            entries.iter().flatten().cloned(),
            cancel,
        )?;
        let mut citations = Vec::new();
        for (paragraph, text) in request.paragraphs.iter().enumerate() {
            cancel.check()?;
            // What the list says of a work is not a citation of it.
            if entries[paragraph].is_none() {
                known.read(paragraph, text, &mut citations);
            }
        }
        Ok(TypedResult { citations })
    }
}

/// `text` as an entry of a reference list, with or without a number.
fn entry(text: &str) -> Option<Evidence<'_>> {
    let text = text.trim();
    reference(numbered(text).map_or(text, |(_, rest)| rest))
}

impl<'a> Known<'a> {
    fn new(
        records: impl Iterator<Item = &'a Record>,
        list: impl Iterator<Item = Evidence<'a>>,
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
                    .is_some_and(|(other, _)| record.same_work_as(other, key))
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
            list: Vec::new(),
            works,
            by_year,
        };
        let ids: Vec<Vec<Identifier>> = known.works.iter().map(|(record, _)| of_record(record)).collect();
        for evidence in list {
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
            known.list.push(Listed { evidence, works });
        }
        Ok(known)
    }

    /// The citations in `text`, which is not of the list.
    fn read(&self, paragraph: usize, text: &str, citations: &mut Vec<TypedCitation>) {
        let mut open = None;
        for (at, mark) in text.char_indices() {
            match mark {
                '(' => open = Some(at),
                ')' => {
                    let Some(start) = open.take() else { continue };
                    let end = at + 1;
                    let inside = &text[start + 1..at];
                    let year = year_in(inside).filter(|year| year.from == 0);
                    let found = match year {
                        Some(year) => self
                            .narrative(&text[..start], inside, year)
                            .map(|(from, reference)| (from, vec![reference])),
                        None => self.group(inside).map(|references| (start, references)),
                    };
                    let Some((from, references)) = found else { continue };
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
        let (first, others) = names(written.trim_end_matches(','))?;
        let named = Named { first, others, year };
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
            let (first, others) = names(name)?;
            let named = Named { first, others, year };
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
                if listed.works == [*work]
                    && library == [*work]
                    && self.works[*work].1.problems(&listed.evidence).is_empty()
                    && named.others.iter().all(|name| listed.evidence.coauthors.contains(name)) =>
            {
                None
            }
            _ => Some(TypedDoubt::Differs),
        };
        TypedReference {
            locator,
            candidates: (candidates.iter().take(MAX_CANDIDATES))
                .map(|&at| ClueCandidate::of(self.works[at].0))
                .collect(),
            doubt,
            ..TypedReference::unread()
        }
    }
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

/// The first author's name and the others', in text that has nothing else.
fn names(text: &str) -> Option<(String, Vec<String>)> {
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
    let text = text.trim();
    let text = ["et al.", "et al"]
        .into_iter()
        .find_map(|others| text.strip_suffix(others))
        .unwrap_or(text);
    let list = text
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
    Some((first, names.split_off(1)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use TypedDoubt::*;

    const LIBRARY: &str = r#"
@article{fen2021, title={Invented harbours}, author={Fen, Tavi}, year={2021}}
@article{vale2019, title={Estuary lanterns}, author={Vale, Mira and Ito, Kei}, year={2019}}
@article{dale2015, title={River walls}, author={Dale, Ana and Wren, Bo and Orr, Lin}, year={2015}}
@article{dyk2018, title={Salt meadows}, author={van Dyk, Sam}, year={2018}}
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
        "Fen, T. (2021). Invented harbours. Journal of Invented Places, 9(1), 20–31.",
        "Harrow, J. (2018). A paper nobody has. Journal of Invented Places, 7(1), 3–9.",
        "Moss, T. (2020a). Invented lanterns. Journal of Invented Places, 8(1), 1–4.",
        "Moss, T. (2020b). Invented mirrors. Journal of Invented Places, 8(2), 5–8.",
        "Pell, I. (2016). Tidal bells. Journal of Invented Places, 5(1), 5–8.",
        "Sedge, A. (2012). Reeds in winter. Journal of Invented Places, 2(1), 5–8.",
        "Vale, M., & Ito, K. (2019). Estuary lanterns. Journal of Invented Places, 8(1), 7–12.",
    ];

    fn typed(body: &[&str]) -> Vec<TypedCitation> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("invented.bib");
        std::fs::write(&path, LIBRARY).unwrap();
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
            first.and_then(|candidate| candidate.key.clone()).unwrap_or("-".into())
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
            let expected: Vec<_> = expected.into_iter().map(|key| (key.to_owned(), None)).collect();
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
            [("fen2021".into(), None)]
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

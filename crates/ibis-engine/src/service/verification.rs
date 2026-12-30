//! Resolve evidence in pasted citations without turning it into library
//! records, and find the one work a single pasted reference names.
mod cases;
pub(crate) mod typed;
use super::{Cancellation, DispatchResult, Engine, health};
use crate::catalogue::Audience;
use crate::online::lookup_input::Found;
use crate::online::{self, RetractionStatus, UpdateKind, WorkUpdate};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::system_actions::{
    CitationCorrection, CitationReview, CitationReviewRow, CitationReviewStatus,
};
use ibis_core::contract::{
    CitationKeySource, EngineError, ErrorCode, ErrorReason, ExitCode, Language, LocatorTerm, Record, TextKind,
    usable_citation_key,
};
use ibis_core::identifier::{
    Identifier, arxiv_doi, arxiv_version_asked, dois_in, identifiers_in, of_record, public_doi, record_doi,
};
use ibis_core::search::normalize;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_VERIFY_BYTES: usize = 64 * 1024;
const MAX_CITATIONS: usize = 100;
const MAX_ONLINE: usize = 25;
/// Title searches, for references with no identifier or one no registry knows.
const MAX_SEARCHES: usize = 25;
/// DOIs checked with Crossref for retractions in one request.
const MAX_UPDATES: usize = 50;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyRequest {
    /// Pasted prose or a reference list, with one entry per line.
    pub text: String,
    /// Look up identifiers and cases the library lacks online, and check every matched
    /// DOI for retractions, if Online actions are enabled.
    #[serde(default)]
    pub online: bool,
    /// With `online`: also search Crossref, then OpenAlex, by title for
    /// references that have no identifier or one no service knows.
    #[serde(default)]
    pub search: bool,
    /// With `online` and one explicit DOI, ask OpenAlex for up to 25 works it
    /// references or that cite it. Requires a separate choice for each lookup.
    pub related: Option<RelatedDirection>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RelatedDirection {
    References,
    CitedBy,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct RelatedWorks {
    pub source: VerificationSource,
    pub doi: String,
    pub direction: RelatedDirection,
    pub works: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Verification {
    pub citations: Vec<VerifiedCitation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedWorks>,
    /// False when any citation could not be read or the citation limit was reached.
    pub complete: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct VerifiedCitation {
    pub line: usize,
    pub citation: String,
    pub status: VerificationStatus,
    pub key: Option<String>,
    pub key_sources: Vec<CitationKeySource>,
    pub problems: Vec<VerificationProblem>,
    /// Where the matching work was found.
    pub source: Option<VerificationSource>,
    /// The matching work's DOI.
    pub doi: Option<String>,
    /// What Crossref lists for `doi`, now or from a recent check. Absent when
    /// it was not checked.
    pub retraction: Option<RetractionStatus>,
    /// Retractions, corrections and expressions of concern Crossref lists.
    pub updates: Vec<WorkUpdate>,
    /// Seconds since 1970 when Crossref was asked about `doi`.
    pub retraction_checked: Option<u64>,
    /// Every source asked about this reference, whatever it answered.
    pub checked: Vec<VerificationSource>,
    /// Distinct DOIs, OpenAlex or CourtListener links or local keys to review for an ambiguous match.
    pub candidates: Vec<String>,
    #[serde(skip)]
    #[schemars(skip)]
    fix: Vec<CitationCorrection>,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) online_identifier: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VerificationStatus {
    FoundInLibrary,
    FoundOnline,
    /// Several works fit. Review the alternatives in `candidates`.
    Ambiguous,
    /// A source that could answer was off, unreachable or over this
    /// request's limit, so the reference may still exist.
    NotChecked,
    /// Every source in `checked` answered, and none holds it.
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VerificationSource {
    /// An open library.
    Library,
    /// The registry that issued the DOI (doi.org, Crossref or DataCite).
    Doi,
    Arxiv,
    Pubmed,
    /// Open Library, then Crossref, for an ISBN.
    OpenLibrary,
    /// Crossref's bibliographic search.
    Crossref,
    /// OpenAlex's search.
    Openalex,
    CourtListener,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VerificationProblem {
    Ambiguous,
    YearMismatch,
    DoiMismatch,
    TitleMismatch,
    /// The first author's family name differs.
    AuthorMismatch,
    PageOutOfRange,
    MissingReferenceNumber,
    OnlineUnavailable,
    /// The title looks like a file's path, so it was not sent.
    LooksLikePath,
    /// This request's limit of online checks was reached first.
    LimitReached,
    /// The reference has an identifier no service Ibis asks can answer for.
    IdentifierNotTried,
    /// Another identifier of the reference belongs to a different work.
    IdentifierMismatch,
    /// arXiv has the work, but did not answer for the version asked for.
    VersionNotChecked,
    /// The year has a letter, as in `Moss, 2020a`, and the text has no
    /// reference that says which work of that author and year it means.
    YearLetter,
    /// The work is retracted, partly retracted or withdrawn.
    Retracted,
    /// The work has an expression of concern.
    ExpressionOfConcern,
}

enum Part<T> {
    Read(T),
    Absent,
    Unreadable,
}

#[derive(Clone, Default)]
struct Evidence<'a> {
    line: usize,
    shown: &'a str,
    key: Option<&'a str>,
    /// Identifiers that can answer for the work the text names.
    ids: Vec<Identifier>,
    /// The first of them that is a DOI.
    doi: Option<String>,
    author: Option<String>,
    unclear: bool,
    coauthors: Vec<String>,
    journal: Option<String>,
    year: Option<u16>,
    month_day: Option<(u8, Option<u8>)>,
    written_year: Option<&'a str>,
    /// The `a` of `2020a`: which of two works, by the text's own list.
    letter: Option<&'a str>,
    title: Option<&'a str>,
    title_variants: Vec<String>,
    written_doi: Option<&'a str>,
    page_clause: Option<&'a str>,
    page: Option<&'a str>,
    number: Option<u32>,
    reporter: Option<String>,
}

impl Evidence<'_> {
    fn identified(mut ids: Vec<Identifier>) -> Self {
        let doi = ids.iter().find(|id| id.kind == "doi").map(|id| id.value.clone());
        // Checking, lookup and the consent line must all ask for the same work.
        // An article can also point to a preprint. Only its own work DOI
        // gives way to an explicitly named arXiv version.
        if let Some(version) = ids.iter().find_map(arxiv_version_asked) {
            if let Some(article) = ids
                .iter()
                .find(|id| id.kind == "doi" && !ibis_core::identifier::version_of_doi(&version, &id.value))
            {
                ids = vec![article.clone()];
            } else {
                ids = vec![Identifier::new("arxiv", version)];
            }
        }
        Self {
            ids,
            doi,
            ..Self::default()
        }
    }
}

/// The service that answers for this kind of identifier, if any does.
fn registry(id: &Identifier) -> Option<VerificationSource> {
    match id.kind.as_str() {
        "doi" => Some(VerificationSource::Doi),
        "arxiv" => Some(VerificationSource::Arxiv),
        "pmid" => Some(VerificationSource::Pubmed),
        "isbn" => Some(VerificationSource::OpenLibrary),
        _ => None,
    }
}

#[derive(Clone)]
struct Metadata<'a> {
    full_author: Option<String>,
    author: Option<String>,
    coauthors: Vec<String>,
    journal: Option<String>,
    year: Option<u16>,
    title: Option<String>,
    written_title: Option<&'a str>,
    doi: Option<String>,
    pages: Option<&'a Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmedWork {
    pub title: String,
    author: Option<String>,
    year: Option<u16>,
    doi: Option<String>,
}

impl ConfirmedWork {
    pub(crate) fn title_only(&self) -> Option<&str> {
        let title = self.title.trim();
        (!title.is_empty() && self.author.is_none() && self.year.is_none() && self.doi.is_none()).then_some(title)
    }

    pub(crate) fn read(record: &Record) -> Self {
        Self::from(Metadata::read(|field| record.csl.get(field), record_doi(record)))
    }

    /// The work these fields describe, before any library holds it.
    pub(crate) fn of(fields: &ibis_core::contract::Csl) -> Self {
        Self::from(Metadata::read(
            |field| fields.get(field),
            ibis_core::identifier::csl_doi(fields),
        ))
    }

    /// The work a row of the picker shows.
    pub(crate) fn shown(row: &ibis_core::contract::picker::PickerRow) -> Self {
        Self {
            // A work without a title shows its key.
            title: Some(&row.title)
                .filter(|title| Some(*title) != row.citation_key.as_ref())
                .cloned()
                .unwrap_or_default(),
            author: row.first_author.as_deref().map(normalize),
            year: row.year.as_deref().and_then(|year| year.parse().ok()),
            doi: None,
        }
    }

    fn from(data: Metadata<'_>) -> Self {
        Self {
            title: data
                .written_title
                .map(ibis_core::model::strip_markup)
                .unwrap_or_default(),
            author: data.author,
            year: data.year,
            doi: data.doi,
        }
    }

    /// Whether the reference at this work's address is still the work, asked
    /// before anything kept is taken up again. Zotero never gives an item's
    /// address to another, but in a file a key can move to another entry.
    pub(crate) fn still(&self, record: &Record) -> bool {
        ibis_core::zotero::is_item_key(&record.id.key) || self.can_be(&Self::read(record))
    }

    /// Whether an entry that has this work's key can still be the work.
    /// Someone may have corrected the title, the year or the DOI, but an entry
    /// that agrees in none of them took the key.
    pub(crate) fn can_be(&self, now: &Self) -> bool {
        let known = self.doi.as_ref().zip(now.doi.as_ref());
        if self.agrees(now) {
            return true;
        }
        let (was, now_title) = (title_words(&self.title), title_words(&now.title));
        let changed = self
            .author
            .as_ref()
            .zip(now.author.as_ref())
            .is_some_and(|(a, b)| a != b)
            || self.year.zip(now.year).is_some_and(|(a, b)| a != b);
        if was.is_empty() {
            // Without a title, something else has to name the work.
            let same =
                self.author.is_some() && self.author == now.author || self.year.is_some() && self.year == now.year;
            return known.is_none() && !changed && same;
        }
        if was == now_title {
            return !changed;
        }
        // The same author can have two papers in one year, with alike keys.
        let words = |title: &str| title.split_whitespace().map(str::to_owned).collect::<BTreeSet<_>>();
        let (was, now_title) = (words(&was), words(&now_title));
        let shared = was.intersection(&now_title).count();
        if was.symmetric_difference(&now_title).any(|word| names_another(word)) {
            return false;
        }
        known.is_none() && !changed && shared * 2 >= was.len().min(now_title.len()) && shared > 0
    }

    /// Whether this names the record so fully that only someone who knows the
    /// work could have written it: its DOI, or its title with the author and the
    /// year the record has. For words that nobody vouches for.
    pub(crate) fn described(&self, record: &Record) -> bool {
        let now = Self::read(record);
        if let Some((held, current)) = self.doi.as_ref().zip(now.doi.as_ref()) {
            return held == current;
        }
        let title = title_words(&self.title);
        !title.is_empty()
            && title == title_words(&now.title)
            && (now.author.is_none() || self.author == now.author)
            && (now.year.is_none() || self.year == now.year)
    }

    pub(crate) fn matches(&self, record: &Record) -> bool {
        self.agrees(&Self::read(record))
    }

    fn agrees(&self, now: &Self) -> bool {
        if let Some((saved, current)) = self.doi.as_ref().zip(now.doi.as_ref()) {
            return saved == current;
        }
        let title = title_words(&self.title);
        let author_changed = self
            .author
            .as_ref()
            .zip(now.author.as_ref())
            .is_some_and(|(a, b)| a != b);
        let year_changed = self.year.zip(now.year).is_some_and(|(a, b)| a != b);
        if title.is_empty() {
            // Nothing in the title to compare, so everything else has to be the same.
            return (&self.title, &self.author, self.year) == (&now.title, &now.author, now.year);
        }
        title_words(&now.title) == title && !(author_changed && year_changed)
    }
}

/// Whether a word that only one of two titles has makes them two works: a part's
/// number, or what a notice about a work puts before that work's own title.
fn names_another(word: &str) -> bool {
    const NOTICES: [&str; 12] = [
        "addendum",
        "comment",
        "commentary",
        "correction",
        "corrections",
        "corrigenda",
        "corrigendum",
        "errata",
        "erratum",
        "reply",
        "response",
        "retraction",
    ];
    const PARTS: [&str; 9] = ["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
    word.chars().all(|c| c.is_numeric()) || NOTICES.contains(&word) || PARTS.contains(&word)
}

impl<'a> Metadata<'a> {
    fn read(get: impl Fn(&str) -> Option<&'a Value>, doi: Option<String>) -> Self {
        let mut authors = get("author")
            .or_else(|| get("editor"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|name| {
                let family = name
                    .get("family")
                    .or_else(|| name.get("literal"))
                    .and_then(Value::as_str)
                    .map(|name| normalize(&ibis_core::model::strip_markup(name)));
                let full = name
                    .get("non-dropping-particle")
                    .and_then(Value::as_str)
                    .zip(family.as_ref())
                    .map(|(particle, family)| normalize(&format!("{particle} {family}")));
                (family, full)
            });
        let (author, full_author) = authors.next().unwrap_or_default();
        Self {
            author,
            full_author,
            coauthors: authors
                .take(12)
                .flat_map(|(family, full)| [family, full])
                .flatten()
                .collect(),
            journal: get("container-title").and_then(Value::as_str).map(title_words),
            year: ibis_core::summary::issued_year(get("issued")).and_then(|year| year.try_into().ok()),
            title: get("title").and_then(Value::as_str).map(title_words),
            written_title: get("title").and_then(Value::as_str),
            doi,
            pages: get("page"),
        }
    }

    // Use positive evidence to break ties. Conflicting votes (e.g. one
    // work has the journal, another the coauthors) stay reviewable.
    fn support(&self, item: &Evidence<'_>) -> u8 {
        u8::from(item.year.is_some() && item.year == self.year)
            + u8::from(item.journal.is_some() && item.journal == self.journal)
            + u8::from(!item.coauthors.is_empty() && item.coauthors.iter().all(|name| self.coauthors.contains(name)))
    }

    fn matches_author(&self, item: &Evidence<'_>) -> bool {
        item.author.is_some() && (item.author == self.author || item.author == self.full_author)
    }

    fn matches_title(&self, evidence: &Evidence<'_>) -> bool {
        evidence
            .title
            .is_some_and(|title| Some(title_words(title)) == self.title || self.matches_variant(evidence))
    }

    fn differs_by_subtitle(&self, item: &Evidence<'_>) -> bool {
        let main = |title: &str| title.split_once(':').map(|(main, _)| title_words(main));
        let Some((written, found)) = item.title.zip(self.written_title) else {
            return false;
        };
        main(written).is_some_and(|title| Some(&title) == self.title.as_ref())
            || main(found).is_some_and(|title| title == title_words(written))
    }

    fn matches_variant(&self, evidence: &Evidence<'_>) -> bool {
        self.title
            .as_ref()
            .is_some_and(|title| evidence.title_variants.contains(title))
    }

    fn problems(&self, evidence: &Evidence<'_>) -> Vec<VerificationProblem> {
        use VerificationProblem::*;
        let mut problems = Vec::new();
        if evidence
            .year
            .zip(self.year)
            .is_some_and(|(claimed, year)| claimed != year)
        {
            problems.push(YearMismatch);
        }
        if evidence
            .doi
            .as_ref()
            .zip(self.doi.as_ref())
            .is_some_and(|(claimed, doi)| claimed != doi)
        {
            problems.push(DoiMismatch);
        }
        if evidence.title.is_some() && self.title.is_some() && !self.matches_title(evidence) {
            problems.push(TitleMismatch);
        }
        if evidence.author.is_some() && self.author.is_some() && !self.matches_author(evidence) {
            problems.push(AuthorMismatch);
        }
        if evidence
            .page
            .zip(self.pages)
            .is_some_and(|(page, pages)| outside(page, pages))
        {
            problems.push(PageOutOfRange);
        }
        problems
    }

    fn corrections(
        &self,
        text: &str,
        evidence: &Evidence<'_>,
        problems: &[VerificationProblem],
    ) -> Vec<CitationCorrection> {
        use VerificationProblem::*;
        let edit = |old: &str, replacement: String| {
            let start = old.as_ptr().addr().checked_sub(text.as_ptr().addr())?;
            let end = start.checked_add(old.len())?;
            text.get(start..end)?;
            Some(CitationCorrection {
                start,
                end,
                text: replacement,
            })
        };
        problems
            .iter()
            .filter_map(|problem| match problem {
                YearMismatch => edit(evidence.written_year?, self.year?.to_string()),
                DoiMismatch => {
                    let written = evidence.written_doi?;
                    let doi = self.doi.as_ref()?;
                    let replacement = if written.contains("://") || written.starts_with("doi.org/") {
                        Identifier::new("doi", doi.clone()).public_link()?
                    } else if let Some((prefix, _)) = written.split_once(':') {
                        format!("{prefix}:{doi}")
                    } else {
                        doi.clone()
                    };
                    edit(written, replacement)
                }
                TitleMismatch => {
                    let old = evidence.title?;
                    // An abbreviation may have hidden the break before the journal.
                    if old.contains(". ") || old.contains(", ") && old.contains(char::is_numeric) {
                        return None;
                    }
                    let mut fix = edit(old, ibis_core::model::strip_markup(self.written_title?))?;
                    if fix.text.ends_with(['?', '!', '.']) {
                        if text[fix.end..].starts_with('.') {
                            fix.end += 1;
                        }
                    } else if old.ends_with(['?', '!']) {
                        fix.text.push('.');
                    }
                    Some(fix)
                }
                PageOutOfRange => edit(evidence.page_clause?, String::new()),
                _ => None,
            })
            .collect()
    }
}

fn title_words(title: &str) -> String {
    // Publishers mark a pulled work by renaming it "RETRACTED: …"; the cited
    // title is the original one.
    let title = title.trim_start();
    let title = ["retracted article:", "retracted:", "withdrawn:"]
        .into_iter()
        .find_map(|mark| {
            title
                .get(..mark.len())
                .filter(|start| start.eq_ignore_ascii_case(mark))
                .map(|_| &title[mark.len()..])
        })
        .unwrap_or(title);
    let title = without_section_mark(title);
    normalize(&ibis_core::model::strip_markup(title))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Old journals number their articles in the title, as Mind's "I.—COMPUTING
/// MACHINERY AND INTELLIGENCE"; the cited title leaves the number out.
fn without_section_mark(title: &str) -> &str {
    let numeral = title.len() - title.trim_start_matches(['I', 'V', 'X', 'L', 'C']).len();
    title
        .get(numeral..)
        .filter(|_| numeral > 0)
        .and_then(|rest| rest.strip_prefix('.'))
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix(['—', '–', '-']))
        .map_or(title, str::trim_start)
}

fn page_ranges(text: &str) -> Option<Vec<(u64, u64)>> {
    text.split(',')
        .map(|range| {
            let (first, last) = range
                .split_once(['-', '–', '—'])
                .map_or((range, range), |(first, last)| (first, last.trim_start_matches('-')));
            let first = first.trim().parse().ok()?;
            let last = last.trim().parse().ok()?;
            (first <= last).then_some((first, last))
        })
        .collect()
}

/// Check only complete decimal ranges. Abbreviated ranges and edition-specific
/// labels cannot establish a contradiction.
pub(crate) fn outside(locator: &str, pages: &Value) -> bool {
    within_pages(locator, pages) == Some(false)
}

fn within_pages(locator: &str, pages: &Value) -> Option<bool> {
    let pages = pages.to_string();
    let allowed = page_ranges(pages.trim_matches('"'))?;
    let claimed = page_ranges(locator)?;
    Some(
        claimed
            .into_iter()
            .all(|(first, last)| allowed.iter().any(|&(low, high)| low <= first && last <= high)),
    )
}

impl Engine {
    pub(crate) fn verify(
        &self,
        request: &VerifyRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<Verification>, EngineError> {
        if request.text.len() > MAX_VERIFY_BYTES || request.text.trim().is_empty() {
            return Err(ErrorCode::BadInput.into());
        }
        let http = request
            .online
            .then(|| self.online_http(cancel))
            .transpose()?
            .map(|http| http.until(std::time::Instant::now() + std::time::Duration::from_secs(55)));
        let related = if let Some(direction) = request.related {
            let doi = public_doi(&request.text).ok_or(ErrorCode::BadInput)?;
            let http = http.as_ref().ok_or(ErrorCode::BadInput)?;
            let (works, truncated) = http.related_works(&doi, direction)?;
            cancel.check()?;
            Some(RelatedWorks {
                source: VerificationSource::Openalex,
                doi,
                direction,
                works,
                truncated,
            })
        } else {
            None
        };
        let (snapshot, libraries) = self.health()?;
        let mut evidence = Vec::new();
        let mut complete = true;
        let mut manuscript = None;
        if request.text.contains('@') {
            let reader = self.documents.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
            let scan = reader
                .scan_text(TextKind::Markdown, &request.text, &|| cancel.is_cancelled())
                .map_err(|_| ErrorCode::BadInput)?;
            cancel.check()?;
            complete = scan.complete();
            manuscript = Some(scan);
        }
        if let Some(scan) = &manuscript {
            let lines: Vec<_> = request.text.lines().collect();
            for cited in &scan.citations {
                for (index, cite) in cited.cites.iter().enumerate() {
                    let page = cite
                        .locator
                        .as_ref()
                        .filter(|locator| locator.term == LocatorTerm::Page);
                    let page_clause = page.filter(|_| cite.suffix.is_empty()).and_then(|locator| {
                        let line = lines.get(cited.place.line.checked_sub(1)?)?;
                        let column = line.char_indices().nth(cited.place.column.checked_sub(1)?)?.0;
                        let (inside, _) = line[column..].strip_prefix('[')?.split_once(']')?;
                        let part = inside.split(';').nth(index)?;
                        let (_, clause) = part.split_once(&format!("@{}", cite.key))?;
                        let clause = clause.trim_end();
                        let locator_text = page_locator(clause).or_else(|| clause.strip_prefix(',').map(str::trim))?;
                        (locator_text == locator.value).then_some(clause)
                    });
                    evidence.push(Evidence {
                        line: cited.place.line,
                        shown: &cite.key,
                        key: Some(&cite.key),
                        page: page.map(|locator| locator.value.as_str()),
                        page_clause,
                        ..Evidence::default()
                    });
                }
            }
        }
        complete &= parse_text(&request.text, &mut evidence, cancel)?;
        evidence.sort_by_key(|item| item.line);
        complete &= evidence.len() <= MAX_CITATIONS;
        evidence.truncate(MAX_CITATIONS);
        let identified = evidence.iter().any(|item| !item.ids.is_empty());
        let mut records = Vec::new();
        if evidence.iter().any(|item| item.key.is_none() && item.number.is_none()) {
            for object in snapshot.objects() {
                cancel.check()?;
                if let Some(record) = object.object.as_record() {
                    records.push((
                        record,
                        Metadata::read(|field| record.csl.get(field), record_doi(record)),
                        if identified { of_record(record) } else { Vec::new() },
                    ));
                }
            }
        }
        let searcher = http.as_ref().filter(|_| request.search);
        let mut searches = 0;
        let mut citations = Vec::new();
        let mut online = BTreeMap::new();
        let mut pending = Vec::new();
        for item in evidence {
            cancel.check()?;
            let version = item.ids.iter().find_map(arxiv_version_asked);
            let mut result = VerifiedCitation::new(&item);
            if item.unclear {
                result.status = VerificationStatus::NotChecked;
                citations.push(result);
                continue;
            }
            let (mut unknown, mut untried) = (false, false);
            let mut best = (0, 0);
            let mut candidates = BTreeSet::new();
            let mut found: Option<(&Record, Metadata<'_>)> = None;
            let mut named_works = 0;
            let mut year_differs = false;
            // With no library open, as when only online services are asked, none was checked.
            if item.number.is_none() && !libraries.is_empty() {
                result.checked.push(VerificationSource::Library);
            }
            if item.number.is_some() {
                result.problems.push(VerificationProblem::MissingReferenceNumber);
            } else if let Some(key) = item.key {
                if usable_citation_key(key) && snapshot.has_key(key) {
                    best.0 = 4;
                    found = snapshot
                        .unique_key_owner(key)
                        .and_then(|id| snapshot.get(id))
                        .and_then(|object| object.object.as_record())
                        .map(|record| {
                            (
                                record,
                                Metadata::read(|field| record.csl.get(field), record_doi(record)),
                            )
                        });
                    if found.is_none() {
                        for object in snapshot.objects() {
                            cancel.check()?;
                            if let Some(record) = object.object.as_record().filter(|r| r.answers_to(key))
                                && let Some(label) =
                                    record_doi(record).or_else(|| record.csl.get("title")?.as_str().map(str::to_owned))
                            {
                                candidates.insert(label);
                            }
                        }
                    }
                }
            } else {
                let title = item.title.map(title_words);
                // An ISBN can be a chapter's, so it doesn't settle which work it is.
                let ids: Vec<_> = (item.ids.iter())
                    .filter(|id| id.kind != "isbn")
                    .map(Identifier::of_work)
                    .collect();
                for (record, metadata, known) in &records {
                    cancel.check()?;
                    let exact_version = if let Some(version) = &version {
                        if !ids.iter().any(|id| known.contains(id)) {
                            continue;
                        }
                        match crate::write::record_version(record) {
                            Some(held) if held != *version => continue,
                            Some(_) => true,
                            None => false,
                        }
                    } else {
                        false
                    };
                    let author_matches = metadata.matches_author(&item);
                    let names_match =
                        author_matches && item.coauthors.iter().all(|name| metadata.coauthors.contains(name));
                    if names_match {
                        named_works += 1;
                        year_differs = item
                            .year
                            .zip(metadata.year)
                            .is_some_and(|(given, actual)| given != actual);
                    }
                    let rank = if exact_version {
                        5
                    } else if item.reporter.is_some()
                        && record.csl["type"] == "legal_case"
                        && online::legal::matches_reporter(
                            item.reporter.as_deref(),
                            &record.csl["volume"],
                            &record.csl["container-title"],
                            &record.csl["page"],
                        )
                    {
                        4
                    } else if ids.iter().any(|id| known.contains(id)) {
                        3
                    } else if author_matches
                        && title.is_some()
                        && (title == metadata.title || metadata.matches_variant(&item))
                    {
                        2
                    } else if names_match && item.year.is_some() && item.year == metadata.year {
                        1
                    } else {
                        continue;
                    };
                    let score = (rank, metadata.support(&item));
                    if score > best {
                        best = score;
                        candidates.clear();
                        found = Some((record, metadata.clone()));
                    } else if score == best
                        && !found.as_ref().is_some_and(|(other, _)| {
                            record
                                .citation_key()
                                .ok()
                                .flatten()
                                .is_some_and(|key| record.same_work_as(other, key))
                        })
                    {
                        found = None;
                    }
                    if score == best
                        && let Some(id) = metadata
                            .doi
                            .clone()
                            .or_else(|| record.citation_key().ok().flatten().map(|key| format!("@{key}")))
                            .or_else(|| metadata.written_title.map(|title| title.chars().take(200).collect()))
                    {
                        candidates.insert(id);
                    }
                }
            }
            // Author and year alone fit both works the letter tells apart.
            if best.0 == 1 && item.letter.is_some() && item.title.is_none() && found.is_some() {
                result.status = VerificationStatus::NotChecked;
                result.problems.push(VerificationProblem::YearLetter);
            } else if let Some((record, metadata)) = found {
                result.status = VerificationStatus::FoundInLibrary;
                result.source = Some(VerificationSource::Library);
                result.doi.clone_from(&metadata.doi);
                result.problems = metadata.problems(&item);
                result.fix = metadata.corrections(&request.text, &item, &result.problems);
                if version.is_some() && best.0 != 5 {
                    result.problems.push(VerificationProblem::VersionNotChecked);
                } else if let Ok(Some(key)) = record.citation_key()
                    && snapshot.unique_key_owner(key).is_some()
                {
                    result.key = Some(key.into());
                    result.key_sources = record.citation_keys.iter().map(|claim| claim.source).collect();
                }
            } else if best.0 > 0 {
                result.source = Some(VerificationSource::Library);
                result.ambiguous(candidates);
            } else if item.reporter.is_some() {
                result.status = VerificationStatus::NotChecked;
                pending.push((citations.len(), item));
                citations.push(result);
                continue;
            } else if named_works == 1 && year_differs && item.title.is_none() && item.ids.is_empty() {
                result.problems.push(VerificationProblem::YearMismatch);
            } else if let Some(http) = &http {
                let mut trouble = None;
                // What an identifier of some other work says of this reference.
                let mut other_work: Option<(VerificationProblem, Vec<VerificationProblem>)> = None;
                for id in &item.ids {
                    let Some(registry) = registry(id) else {
                        untried = true;
                        continue;
                    };
                    if !online.contains_key(id) && online.len() < MAX_ONLINE {
                        let mut looked_up = http.identified(id.clone(), cancel).map(|record| (id.clone(), record));
                        // arXiv may not say now what a version says. The work is no less real.
                        let work = id.of_work();
                        if work != *id
                            && matches!(&looked_up, Err(error) if error.code != ErrorCode::NotFound)
                            && let Ok(latest) = http.identified(work.clone(), cancel)
                            && !Metadata::read(|field| latest.get(field), None)
                                .problems(&item)
                                .contains(&VerificationProblem::TitleMismatch)
                        {
                            looked_up = Ok((work, latest));
                        }
                        cancel.check()?;
                        online.insert(id.clone(), looked_up);
                    }
                    if online.contains_key(id) && !result.checked.contains(&registry) {
                        result.checked.push(registry);
                    }
                    let (answered, record) = match online.get(id) {
                        Some(Ok(answer)) => answer,
                        Some(Err(error)) if error.code == ErrorCode::NotFound => {
                            unknown = true;
                            continue;
                        }
                        Some(Err(error)) if error.code != ErrorCode::TimedOut => {
                            trouble = Some(VerificationProblem::OnlineUnavailable);
                            continue;
                        }
                        _ => {
                            trouble = Some(VerificationProblem::LimitReached);
                            continue;
                        }
                    };
                    let metadata =
                        Metadata::read(|field| record.get(field), record["DOI"].as_str().and_then(public_doi));
                    let mut problems = metadata.problems(&item);
                    if id.kind == "isbn" && problems.contains(&VerificationProblem::TitleMismatch) {
                        // The book of a chapter: its own title and author say nothing here.
                        unknown = true;
                        continue;
                    }
                    let other_doi = id.kind == "doi" && metadata.doi.as_ref() != Some(&id.value);
                    if other_doi && !problems.contains(&VerificationProblem::DoiMismatch) {
                        problems.push(VerificationProblem::DoiMismatch);
                    }
                    if other_doi || problems.contains(&VerificationProblem::TitleMismatch) {
                        let which = if id.kind == "doi" {
                            VerificationProblem::DoiMismatch
                        } else {
                            VerificationProblem::IdentifierMismatch
                        };
                        other_work.get_or_insert((which, problems));
                        continue;
                    }
                    if answered != id {
                        problems.push(VerificationProblem::VersionNotChecked);
                    }
                    if let Some((which, _)) = other_work.take()
                        && !problems.contains(&which)
                    {
                        problems.push(which);
                    }
                    trouble = None;
                    result.status = VerificationStatus::FoundOnline;
                    result.source = Some(registry);
                    result.doi = metadata
                        .doi
                        .clone()
                        .or_else(|| (id.kind == "arxiv").then(|| arxiv_doi(&id.of_work().value)));
                    result.fix = metadata.corrections(&request.text, &item, &problems);
                    result.problems = problems;
                    result.online_identifier = Some(match answered.kind.as_str() {
                        "doi" => answered.value.clone(),
                        kind => format!("{kind}:{}", answered.value),
                    });
                    break;
                }
                result
                    .problems
                    .extend(other_work.into_iter().flat_map(|(_, problems)| problems));
                result.problems.extend(trouble);
            }
            if let Some(http) = searcher
                && version.is_none()
                && let Some(title) = item.title
                && result.status == VerificationStatus::NotFound
                && result.problems.is_empty()
                && (unknown || item.ids.iter().all(|id| registry(id).is_none()))
            {
                if searches < MAX_SEARCHES {
                    searches += 1;
                    // Only the DOI is kept here; the record is for a pasted reference.
                    let _ = Self::search_title(
                        http,
                        &search_words(title, &item),
                        &item,
                        &request.text,
                        &mut result,
                        false,
                        cancel,
                    )?;
                } else {
                    result.problems.push(VerificationProblem::LimitReached);
                }
            }
            if untried && result.status == VerificationStatus::NotFound {
                result.problems.push(VerificationProblem::IdentifierNotTried);
            }
            if result.status == VerificationStatus::NotFound
                && (result.checked.is_empty()
                    || result.problems.iter().any(|problem| {
                        matches!(
                            problem,
                            VerificationProblem::OnlineUnavailable
                                | VerificationProblem::LooksLikePath
                                | VerificationProblem::LimitReached
                                | VerificationProblem::IdentifierNotTried
                        )
                    }))
            {
                result.status = VerificationStatus::NotChecked;
            }
            citations.push(result);
        }
        cases::check(http.as_ref(), &pending, &mut citations, cancel)?;
        self.updates(http.as_ref(), &mut citations, cancel)?;
        cancel.check()?;
        Ok(health::Checked {
            value: Verification {
                citations,
                complete,
                related,
            },
            source_health: health::SourceHealth::of(libraries.iter()),
        })
    }
}

impl Engine {
    /// Find a reference with no usable identifier by its title. Only a work
    /// with the same title, and the same first author when the reference names one,
    /// counts. Year, journal and coauthors can distinguish same-title works.
    fn search_title(
        http: &online::http::Http,
        query: &str,
        item: &Evidence<'_>,
        text: &str,
        result: &mut VerifiedCitation,
        offer: bool,
        cancel: &Cancellation,
    ) -> Result<Option<Value>, EngineError> {
        let title = item.title.ok_or_else(online::not_found)?;
        let accept = |record: &Value| {
            let found = Metadata::read(|field| record.get(field), None);
            (found.matches_title(item) || offer && found.differs_by_subtitle(item))
                && (item.author.is_none() || found.matches_author(item))
        };
        let mut asked = Vec::new();
        // Works that only share a title, such as reposts of a famous paper,
        // give way to the cited year's in the next service.
        let of_year =
            |record: &Value| item.year.is_none() || Metadata::read(|field| record.get(field), None).year == item.year;
        // On its own first: with an author and a year around it, a folder with a
        // space in its name no longer looks like one.
        let found = online::may_leave(title)
            .and_then(|()| online::search_works(http, query, accept, of_year, &mut asked, cancel));
        cancel.check()?;
        result.checked.extend(asked.into_iter().map(|service| match service {
            OnlineService::Openalex => VerificationSource::Openalex,
            _ => VerificationSource::Crossref,
        }));
        let (records, service) = match found {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(None),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
            Err(error) if error.reason == Some(ErrorReason::OnlinePath) => {
                result.problems.push(VerificationProblem::LooksLikePath);
                return Ok(None);
            }
            Err(_) => {
                result.problems.push(VerificationProblem::OnlineUnavailable);
                return Ok(None);
            }
        };
        result.source = Some(match service {
            OnlineService::Openalex => VerificationSource::Openalex,
            _ => VerificationSource::Crossref,
        });
        let mut best = 0;
        let mut candidates = BTreeMap::new();
        for record in &records {
            let metadata = Metadata::read(|field| record.get(field), record["DOI"].as_str().and_then(public_doi));
            let score = metadata.support(item);
            if score > best {
                best = score;
                candidates.clear();
            }
            if score == best
                && let Some(id) = metadata
                    .doi
                    .clone()
                    .or_else(|| record["id"].as_str().map(str::to_owned))
            {
                candidates.entry(id).or_insert((record, metadata));
            }
        }
        if candidates.len() > 1 {
            result.ambiguous(candidates.into_keys());
            return Ok(None);
        }
        let Some((record, metadata)) = candidates.into_values().next() else {
            return Ok(None);
        };
        result.status = VerificationStatus::FoundOnline;
        result.problems = metadata.problems(item);
        result.fix = metadata.corrections(text, item, &result.problems);
        result.online_identifier.clone_from(&metadata.doi);
        result.doi = metadata.doi;
        Ok(Some(record.clone()))
    }

    /// Add what Crossref lists about each matched DOI: from a recent check
    /// when there is one, otherwise asked now when online.
    fn updates(
        &self,
        http: Option<&online::http::Http>,
        citations: &mut [VerifiedCitation],
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let status = self.online_status();
        let mut unchecked = Vec::new();
        for row in citations.iter_mut() {
            let Some(doi) = row.doi.clone() else { continue };
            match status
                .as_deref()
                .and_then(|status| online::status::retraction(status, &doi))
            {
                Some(kept) => row.note_updates(
                    kept.retraction
                        .unwrap_or_else(|| RetractionStatus::listed(&kept.updates)),
                    kept.updates.clone(),
                    kept.retraction_checked,
                ),
                None if !unchecked.contains(&doi) => unchecked.push(doi),
                None => {}
            }
        }
        let Some(http) = http.filter(|http| http.allows(OnlineService::Crossref)) else {
            return Ok(());
        };
        if unchecked.len() > MAX_UPDATES {
            for row in citations.iter_mut() {
                if row
                    .doi
                    .as_ref()
                    .is_some_and(|doi| unchecked[MAX_UPDATES..].contains(doi))
                {
                    row.problems.push(VerificationProblem::LimitReached);
                }
            }
            unchecked.truncate(MAX_UPDATES);
        }
        if unchecked.is_empty() {
            return Ok(());
        }
        let checked = online::status::now();
        let checks = online::retraction_checks(http, unchecked, cancel)?;
        if let Ok(settings) = self.online_permission(cancel) {
            online::remember_retractions(settings, &checks);
        }
        for check in checks {
            for row in citations
                .iter_mut()
                .filter(|row| row.doi.as_deref() == Some(check.doi.as_str()))
            {
                let asked = check.status != RetractionStatus::CouldNotCheck;
                if !asked {
                    row.problems.push(VerificationProblem::OnlineUnavailable);
                }
                row.note_updates(check.status, check.updates.clone(), asked.then_some(checked));
            }
        }
        Ok(())
    }
}

impl VerifiedCitation {
    fn new(item: &Evidence<'_>) -> Self {
        Self {
            line: item.line,
            citation: item
                .shown
                .chars()
                .filter(|ch| !ch.is_control() && !ibis_core::model::is_hidden(*ch))
                .take(200)
                .collect(),
            status: VerificationStatus::NotFound,
            key: None,
            key_sources: vec![],
            problems: vec![],
            source: None,
            doi: None,
            retraction: None,
            updates: Vec::new(),
            retraction_checked: None,
            checked: Vec::new(),
            candidates: Vec::new(),
            fix: Vec::new(),
            online_identifier: None,
        }
    }

    fn ambiguous(&mut self, candidates: impl IntoIterator<Item = String>) {
        self.status = VerificationStatus::Ambiguous;
        self.problems.push(VerificationProblem::Ambiguous);
        self.candidates = candidates
            .into_iter()
            .take(10)
            .map(|id| {
                id.chars()
                    .filter(|ch| !ch.is_control() && !ibis_core::model::is_hidden(*ch))
                    .take(200)
                    .collect()
            })
            .collect();
    }

    fn year_only_mismatch(&self) -> bool {
        self.status == VerificationStatus::NotFound && self.problems == [VerificationProblem::YearMismatch]
    }

    fn detail(&self, language: Language) -> String {
        if self.status == VerificationStatus::Ambiguous {
            self.candidates.join(" · ")
        } else {
            let number = self.online_identifier.as_deref().unwrap_or_default();
            problem_labels(language, &self.problems, &number.replacen("arxiv:", "arXiv:", 1)).join(" · ")
        }
    }

    fn note_updates(&mut self, status: RetractionStatus, updates: Vec<WorkUpdate>, checked: Option<u64>) {
        let about_this = |kinds: &[UpdateKind]| {
            updates
                .iter()
                .any(|update| !update.is_notice && kinds.contains(&update.kind))
        };
        let reinstated = about_this(&[UpdateKind::Reinstated]);
        if !reinstated
            && about_this(&[
                UpdateKind::Retracted,
                UpdateKind::PartiallyRetracted,
                UpdateKind::Withdrawn,
            ])
        {
            self.problems.push(VerificationProblem::Retracted);
        }
        if about_this(&[UpdateKind::Concern]) {
            self.problems.push(VerificationProblem::ExpressionOfConcern);
        }
        self.retraction = Some(status);
        self.updates = updates;
        self.retraction_checked = checked;
    }
}

impl VerifyRequest {
    /// A selection can wrap across lines in a PDF, even in the middle of a name.
    pub fn local_selection(text: String) -> Self {
        Self {
            text: joined_selection(&text).unwrap_or(text),
            online: false,
            search: false,
            related: None,
        }
    }
}

fn joined_selection(text: &str) -> Option<String> {
    // The manuscript reader needs the original lines to interpret @keys.
    if text.len() > MAX_VERIFY_BYTES || !text.trim().contains('\n') || text.contains('@') {
        return None;
    }
    let cancel = Cancellation::default();
    let mut split = Vec::new();
    parse_text(text, &mut split, &cancel).ok()?;
    if split.len() > MAX_CITATIONS {
        return None;
    }
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut together = Vec::new();
    if !parse_text(&joined, &mut together, &cancel).ok()? {
        return None;
    }
    if together.len() > split.len() {
        return Some(joined);
    }
    // Keep line numbers for separate citations. A bibliography entry can
    // swallow a following in-text citation as if it were publication details.
    let [entry] = together.as_slice() else { return None };
    let (first, rest) = split.split_first()?;
    if first.year.is_some() && first.year != entry.year {
        return None;
    }
    if !rest.is_empty() {
        // An identifier on a later line can belong to the same reference.
        // Require every identifier to survive, with at most one of each kind.
        let mut kinds = BTreeSet::new();
        if entry.title.is_none()
            || first.author.is_none()
            || rest.iter().any(|row| row.author.is_some() || row.ids.is_empty())
            || !split
                .iter()
                .flat_map(|row| &row.ids)
                .all(|id| kinds.insert(&id.kind) && entry.ids.contains(id))
        {
            return None;
        }
    }
    Some(joined)
}

/// The longest single reference looked up from pasted text.
const MAX_REFERENCE: usize = 2048;

/// One pasted reference, as copied from a reference list or a PDF: line
/// breaks joined and a leading `[12]` or `12.` dropped. A list of several
/// references is not one, and neither is a search that merely has a year
/// in it, such as "Python (2024). Pattern matching": a reference names its
/// author the way reference lists do ("Fen, R.", "Fen and Vale", "et al.")
/// or gives a DOI.
pub(crate) fn joined_reference(text: &str) -> Option<String> {
    (text.len() <= MAX_REFERENCE && !is_reference_list(text))
        .then(|| text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn one_reference(line: &str) -> Option<typed::Listed<'_>> {
    let entry = typed::read(line)?;
    let author = entry.head;
    let item = &entry.evidence;
    let listed = ibis_core::model::names_a_group(author)
        || author.contains(',')
        || [" et al", " and ", " & "].iter().any(|word| author.contains(word));
    let titled = item
        .title
        .is_some_and(|title| title_words(title).chars().filter(|c| c.is_alphabetic()).count() >= 3);
    ((listed || !item.ids.is_empty()) && titled).then_some(entry)
}

/// Several references: more than one numbered line, more than one line
/// that reads as an entry, or more than one DOI.
fn is_reference_list(text: &str) -> bool {
    let multiline = text.contains('\n');
    let entries = text
        .lines()
        .map(str::trim)
        .filter(|line| numbered(line).is_some() || multiline && reference(line).is_some())
        .count();
    let mut dois = dois_in(text);
    dois.dedup();
    entries > 1 || dois.len() > 1
}

/// Whether `text` is a list of references rather than one.
pub(crate) fn is_list_of_references(text: &str) -> bool {
    text.len() <= MAX_VERIFY_BYTES && is_reference_list(text)
}

/// Whether `text` reads as one bibliography entry: an author, a year, then
/// a title.
pub(crate) fn is_reference(text: &str) -> bool {
    joined_reference(text).is_some_and(|line| one_reference(&line).is_some())
}

/// What one pasted reference says by itself, such as `Vale, A., & Fen, B.
/// (2024). Lanterns at dusk. Invented Shore, 7(2), 14–24.` `None` unless every
/// part is clear, so nothing the person pasted is left out.
pub(crate) fn written_record(text: &str) -> Option<serde_json::Map<String, Value>> {
    let line = joined_reference(text)?;
    let entry = one_reference(&line)?;
    let authors = entry.written_authors()?;
    let item = entry.evidence;
    let title = item.title?;
    if !entry.simple_date || item.ids.iter().any(|id| id.kind != "doi") {
        return None;
    }
    let mut fields = match entry.publication {
        Part::Absent => Fields::from_iter([("type".into(), "document".into())]),
        Part::Read(fields)
            if !fields["container-title"]
                .as_str()?
                .contains(|c: char| c.is_ascii_digit() || c == '.') =>
        {
            fields
        }
        _ => return None,
    };
    let mut put = |field: &str, value: Value| fields.insert(field.into(), value);
    put("title", title.into());
    put("author", authors.into());
    put("issued", serde_json::json!({"date-parts": [[item.year?]]}));
    if let Some(doi) = item.doi {
        put("DOI", doi.into());
    }
    Some(fields)
}

fn after_label<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let text = text.trim();
    text.get(..label.len())?
        .eq_ignore_ascii_case(label)
        .then(|| text[label.len()..].trim_start())
}

fn publication(rest: &str) -> Option<serde_json::Map<String, Value>> {
    let rest = rest
        .split_whitespace()
        .filter(|word| {
            if *word == "doi:" {
                return false;
            }
            match ibis_core::identifier::parse_asked(word)
                .as_ref()
                .map(|id| id.kind.as_str())
            {
                Some("doi") => false,
                Some("arxiv") => false,
                Some("pmid") if word.contains(':') => false,
                _ => true,
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let rest = rest.trim_matches(['.', '"', '”', '*', ' ']);
    let mut fields = serde_json::Map::new();
    let mut put = |field: &str, value: Value| fields.insert(field.into(), value);
    put("type", "document".into());
    if !rest.is_empty() {
        // Without a volume the words may be a publisher's.
        let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
        let volume = |text: &str| -> Option<(String, Option<String>)> {
            let text = after_label(text, "vol.").unwrap_or(text.trim()).replace('*', "");
            let (volume, issue) = match text.strip_suffix(')').and_then(|text| text.split_once('(')) {
                Some((volume, issue)) => (volume.trim().to_owned(), Some(issue.to_owned())),
                None => (text, None),
            };
            (digits(&volume) && issue.as_deref().is_none_or(digits)).then_some((volume, issue))
        };
        let (head, last) = rest.rsplit_once(',')?;
        let (journal, (volume, issue), pages) = match head.rsplit_once(',') {
            Some((left, middle))
                if let Some(issue) = after_label(middle, "no.")
                    && digits(issue) =>
            {
                let (journal, number) = left.rsplit_once(',')?;
                let (volume, None) = volume(number)? else { return None };
                (journal, (volume, Some(issue.to_owned())), Some(last.trim()))
            }
            Some((journal, middle)) if volume(middle).is_some() => (journal, volume(middle)?, Some(last.trim())),
            _ => (head, volume(last)?, None),
        };
        // More than a journal: the end of a title, or a volume before pages
        // such as `14, 18`.
        if journal.contains(['?', '!']) {
            return None;
        }
        put("type", "article-journal".into());
        put(
            "container-title",
            ibis_core::model::strip_markup(journal.trim_matches(['*', ' '])).into(),
        );
        put("volume", volume.into());
        if let Some(issue) = issue {
            put("issue", issue.into());
        }
        if let Some(pages) = pages {
            let pages = after_label(pages, "pp.")
                .or_else(|| after_label(pages, "p."))
                .unwrap_or(pages);
            let page = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '–');
            if !pages.chars().all(page) || !pages.contains(|c: char| c.is_ascii_digit()) {
                return None;
            }
            put("page", pages.replace('–', "-").into());
        }
    }
    Some(fields)
}

/// What a title search sends: the title, its first author and the year.
fn search_words(title: &str, item: &Evidence<'_>) -> String {
    let year = item.year.map(|year| year.to_string()).unwrap_or_default();
    let words = [title, item.author.as_deref().unwrap_or_default(), &year].join(" ");
    words.trim().to_owned()
}

/// A registry may omit publication details. Keep checking after a gap, since
/// a later field can still rule out the work.
fn publication_complete(found: &Metadata<'_>, record: &Value, fields: &Part<Fields>) -> Result<bool, EngineError> {
    // An empty tail parses as a document. An unreadable tail needs a choice.
    let Part::Read(fields) = fields else {
        return Ok(matches!(fields, Part::Absent));
    };
    let mut complete = true;
    if let Some(title) = fields.get("container-title").and_then(Value::as_str) {
        let journal = title_words(title);
        match &found.journal {
            Some(other) if *other == journal => {}
            Some(other) if ibis_core::same_paper::abbreviated_container(&journal, other) => complete = false,
            // A second volume may have been parsed as part of the journal.
            Some(other)
                if title
                    .split_once(',')
                    .is_some_and(|(first, _)| title_words(first) == *other) =>
            {
                complete = false
            }
            None => complete = false,
            _ => return Err(online::not_found()),
        }
    }
    for field in ["volume", "issue", "page"] {
        let Some(value) = fields.get(field).and_then(Value::as_str) else {
            continue;
        };
        match &record[field] {
            Value::Null => complete = false,
            Value::String(s) if s == value => {}
            Value::String(s) if field == "page" => {
                let written = ibis_core::same_paper::pages(value);
                let returned = ibis_core::same_paper::pages(s);
                if written != returned {
                    if written.first() != returned.first() || written.len().min(returned.len()) != 1 {
                        return Err(online::not_found());
                    }
                    complete = false;
                }
            }
            Value::Number(n) if n.to_string() == value => {}
            _ => return Err(online::not_found()),
        }
    }
    Ok(complete)
}

pub(crate) struct Pasted<'a> {
    line: &'a str,
    entry: typed::Listed<'a>,
    pub ids: Vec<Identifier>,
}

pub(crate) fn pasted_reference(line: &str) -> Option<Pasted<'_>> {
    let entry = one_reference(line)?;
    let ids = entry
        .evidence
        .ids
        .iter()
        .filter(|id| registry(id).is_some() && id.kind != "isbn")
        .cloned()
        .collect();
    Some(Pasted { line, entry, ids })
}

impl Pasted<'_> {
    pub fn query(&self) -> Result<String, EngineError> {
        let item = &self.entry.evidence;
        let title = item.title.ok_or_else(online::not_found)?;
        online::may_leave(title)?;
        Ok(search_words(title, item))
    }

    /// Only an exact match may be saved without choosing from the results.
    pub fn read(self, engine: &Engine, query: &str, cancel: &Cancellation) -> Result<Found, EngineError> {
        let Self { line, entry, ids } = self;
        let item = &entry.evidence;
        let not_found = || EngineError::because(ErrorCode::NotFound, ErrorReason::OnlineNotFound);
        let fit = |record: Value, asked: Option<&Identifier>| {
            let mut conflicts = false;
            if let Some((written, returned)) = item.doi.as_ref().zip(record["DOI"].as_str().and_then(public_doi))
                && *written != returned
                && !item.ids.iter().filter_map(arxiv_version_asked).any(|v| {
                    ibis_core::identifier::version_of_doi(&v, written)
                        && ibis_core::identifier::version_of_doi(&v, &returned)
                })
            {
                // A verified PMID can identify a misprinted DOI. A person must
                // decide whether to take the correction, even if every detail fits.
                if !asked.is_some_and(|id| id.kind == "pmid" && record["PMID"] == id.value) {
                    return Err(not_found());
                }
                conflicts = true;
            }
            // A work DOI alone does not establish which draft arXiv returned.
            if item.ids.iter().filter_map(arxiv_version_asked).any(|version| {
                record["number"].as_str().and_then(ibis_core::identifier::parse_asked)
                    != Some(Identifier::new("arxiv", version))
            }) {
                return Err(not_found());
            }
            let found = Metadata::read(|field| record.get(field), None);
            let exact_title = found.matches_title(item);
            if !found.matches_author(item)
                || !(exact_title || found.differs_by_subtitle(item))
                || !item.year.zip(found.year).is_some_and(|(a, b)| a.abs_diff(b) <= 1)
                || !item.coauthors.iter().all(|name| found.coauthors.contains(name))
                || !entry.possible(&record)
            {
                return Err(not_found());
            }
            let complete = publication_complete(&found, &record, &entry.publication)?;
            if !conflicts && complete && exact_title && item.year == found.year && entry.confirmed_by(&record) {
                Ok(Found::Named(record, None))
            } else {
                Ok(Found::Offered(vec![online::find::Work {
                    record,
                    open_pdf: None,
                    cited: 0,
                }]))
            }
        };
        let mut missing = None;
        for id in ids {
            let error = match online::lookup_record(engine, &id, cancel) {
                Ok(record) => {
                    if (id.kind != "doi" || record["DOI"].as_str().and_then(public_doi).as_ref() == Some(&id.value))
                        && let Ok(found) = fit(record, Some(&id))
                    {
                        return Ok(found);
                    }
                    not_found()
                }
                Err(error) => error,
            };
            cancel.check()?;
            // A service that never answered matters more than one that has nothing.
            if missing
                .as_ref()
                .is_none_or(|error: &EngineError| error.code == ErrorCode::NotFound)
            {
                missing = Some(error);
            }
        }
        if let Some(error) = missing {
            return Err(error);
        }
        let http = engine.online_http(cancel)?;
        let mut result = VerifiedCitation::new(item);
        let found = Engine::search_title(&http, query, item, line, &mut result, true, cancel)?;
        if result.problems.contains(&VerificationProblem::OnlineUnavailable) {
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::OnlineOffline,
            ));
        }
        let found = found.ok_or_else(not_found)?;
        // The DOI's registry has the fullest record; OpenAlex's own record
        // serves when that registry is off or unreachable, or there is no DOI.
        let from_openalex = result.source == Some(VerificationSource::Openalex);
        let record = match &result.doi {
            Some(doi) => match online::lookup_record(engine, &Identifier::new("doi", doi.clone()), cancel) {
                Err(error) if from_openalex && error.code != ErrorCode::Cancelled => Ok(found),
                looked_up => looked_up,
            },
            None if from_openalex => Ok(found),
            None => Err(not_found()),
        }?;
        if record["DOI"].as_str().and_then(public_doi) != result.doi {
            return Err(not_found());
        }
        fit(record, None)
    }
}

fn parse_text<'a>(
    text: &'a str,
    citations: &mut Vec<Evidence<'a>>,
    cancel: &Cancellation,
) -> Result<bool, EngineError> {
    let mut complete = true;
    let mut definitions = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        cancel.check()?;
        if citations.len() > MAX_CITATIONS {
            break;
        }
        let line = line.trim();
        let at = index + 1;
        let (number, rest) = numbered(line).unwrap_or((0, line));
        let list = online::legal::reported_case(rest)
            .map(|(reporter, title, year)| Evidence {
                reporter: Some(reporter),
                title,
                year,
                ..Evidence::default()
            })
            .or_else(|| reference(line))
            .or_else(|| {
                if number == 0 {
                    return None;
                }
                // One work can have several identifiers, but only one DOI.
                let ids = identifiers_in(rest);
                let dois = ids.iter().filter(|id| id.kind == "doi").count();
                (dois == 1 || ids.len() == 1).then(|| Evidence::identified(ids))
            });
        if number != 0
            && let Some(item) = list
        {
            let item = Evidence {
                line: at,
                shown: line,
                ..item
            };
            definitions
                .entry(number)
                .and_modify(|entry| *entry = None)
                .or_insert_with(|| Some(item.clone()));
            citations.push(item);
            continue;
        }
        if let Some(item) = list {
            citations.push(Evidence {
                line: at,
                shown: line,
                ..item
            });
            continue;
        }
        // One of each kind is one work, as PubMed copies it. Two DOIs are two works.
        let ids = identifiers_in(line);
        let kinds: BTreeSet<_> = ids.iter().map(|id| id.kind.clone()).collect();
        let works = if ids.is_empty() || kinds.len() < ids.len() {
            ids.into_iter().map(|id| vec![id]).collect()
        } else {
            vec![ids]
        };
        citations.extend(works.into_iter().map(|ids| Evidence {
            line: at,
            shown: line,
            ..Evidence::identified(ids)
        }));
        let mut remainder = line;
        while let Some((before, rest)) = remainder.split_once('(') {
            let Some((inside, after)) = rest.split_once(')') else {
                break;
            };
            for (position, part) in inside.split(';').enumerate() {
                let part = part.trim();
                if let Some((name, year, written_year, tail)) = author_year(part, (position == 0).then_some(before))
                    && let Some(author) = author_name(name)
                {
                    citations.push(Evidence {
                        line: at,
                        shown: if part.starts_with(written_year) && position == 0 && !inside.contains(';') {
                            let start = before.trim_end().len() - name.len();
                            &remainder[start..remainder.len() - after.len()]
                        } else {
                            part
                        },
                        author: Some(author),
                        coauthors: coauthors(name),
                        year: Some(year.year),
                        written_year: Some(written_year),
                        letter: year.letter,
                        page_clause: Some(tail),
                        page: page_locator(tail).or_else(|| tail.strip_prefix(',').map(str::trim)),
                        ..Evidence::default()
                    });
                } else if part.split([',', ' ']).any(|word| {
                    word.get(..4)
                        .and_then(|s| s.parse::<u16>().ok())
                        .is_some_and(|y| (1000..=2999).contains(&y))
                }) {
                    complete = false;
                }
            }
            remainder = after;
        }
        let mut remainder = line;
        while let Some((_, rest)) = remainder.split_once('[') {
            let Some((inside, after)) = rest.split_once(']') else {
                break;
            };
            if let Some((numbers, page)) = numbers(inside) {
                citations.extend(numbers.into_iter().map(|number| Evidence {
                    line: at,
                    shown: inside,
                    number: Some(number),
                    page,
                    page_clause: page.and_then(|_| inside.find(',').map(|start| &inside[start..])),
                    ..Evidence::default()
                }));
            }
            remainder = after;
        }
    }
    let lettered: Vec<Evidence> = citations
        .iter()
        .filter(|item| item.letter.is_some() && item.title.is_some())
        .cloned()
        .collect();
    for item in citations.iter_mut() {
        let by_letter = || {
            let same =
                |entry: &&Evidence| (&entry.author, entry.year, entry.letter) == (&item.author, item.year, item.letter);
            let mut entries = lettered.iter().filter(same);
            let one = entries
                .next()
                .filter(|_| item.letter.is_some() && item.title.is_none())?;
            entries.next().is_none().then_some(one)
        };
        let definition = match item.number {
            Some(number) => definitions.get(&number).and_then(Option::as_ref),
            None => by_letter(),
        };
        if let Some(definition) = definition {
            *item = Evidence {
                line: item.line,
                shown: item.shown,
                page: item.page,
                page_clause: item.page_clause,
                ..definition.clone()
            };
        }
    }
    Ok(complete)
}

fn numbered(line: &str) -> Option<(u32, &str)> {
    let (number, rest) = if let Some(line) = line.strip_prefix('[') {
        line.split_once(']')?
    } else {
        line.split_once(['.', ')'])?
    };
    let rest = rest.strip_prefix(char::is_whitespace)?.trim_start();
    Some((number.parse().ok()?, rest))
}

fn numbers(inside: &str) -> Option<(Vec<u32>, Option<&str>)> {
    let (inside, page) = inside.split_once(',').map_or((inside, None), |(n, tail)| {
        page_locator(tail).map_or((inside, None), |page| (n, Some(page)))
    });
    let mut numbers = Vec::new();
    for term in inside.split(',') {
        let (start, end) = term.split_once(['-', '–']).unwrap_or((term, term));
        let start: u32 = start.trim().parse().ok()?;
        let end: u32 = end.trim().parse().ok()?;
        if start == 0 || start > end || end - start > MAX_CITATIONS as u32 {
            return None;
        }
        numbers.extend(start..=end);
        if numbers.len() > MAX_CITATIONS {
            return None;
        }
    }
    Some((numbers, page))
}

fn reference(text: &str) -> Option<Evidence<'_>> {
    let mut item = typed::read(text)?.evidence;
    // A list definition is not a reference to another numbered entry.
    item.number = None;
    Some(item)
}

type Fields = serde_json::Map<String, Value>;

fn description(text: &str) -> Option<(&str, Evidence<'_>, Part<Fields>, bool)> {
    let (before, year, written_year, tail) = author_year(text, None)?;
    let simple_date = tail.starts_with(").");
    let mut month_day = None;
    let shown = if let Some(date) = tail.strip_prefix(',') {
        let (date, title) = date.split_once(").")?;
        let plain = ibis_core::model::strip_markup(date.trim());
        let (month, day) = if let Some((m, d)) = plain.strip_suffix('日').and_then(|s| s.split_once('月')) {
            (m.parse().ok()?, Some(d.parse().ok()?))
        } else {
            let mut words = plain.split_whitespace();
            let month = typed::month_number(words.next()?)?;
            let day = words.next().map(str::parse).transpose().ok()?;
            if words.next().is_some() {
                return None;
            }
            (month, day)
        };
        if !(1..=12).contains(&month) || day.is_some_and(|d| !(1..=31).contains(&d)) {
            return None;
        }
        month_day = Some((month, day));
        title
    } else {
        tail.strip_prefix(").").or_else(|| tail.strip_prefix(". "))?
    }
    .trim();
    let title = shown;
    let mut title_variants = Vec::new();
    let mut boundary = None;
    for (at, mark) in title.match_indices(['.', '?', '!']) {
        let end = at + 1;
        if end < title.len() && !title[end..].starts_with(char::is_whitespace) {
            continue;
        }
        let word = title[..at].split_whitespace().next_back().unwrap_or("");
        let abbreviation = mark == "."
            && (word.contains('.')
                || matches!(word, "Dr" | "Mr" | "Mrs" | "Prof" | "St" | "v" | "vs" | "etc")
                || title[end..].trim_start().starts_with('§'));
        if boundary.is_none() && (!abbreviation || end == title.len()) {
            boundary = Some(end);
        } else if title_variants.len() < 8 {
            title_variants.push(title_words(&title[..end]));
        }
    }
    let (title, rest) = title.split_at(boundary.unwrap_or(title.len()));
    let title = title.trim_matches(['"', '“', '”', '*', '.']);
    if title.is_empty()
        || ["http:", "https:", "doi:", "arxiv:"]
            .iter()
            .any(|prefix| title.to_lowercase().starts_with(prefix))
    {
        return None;
    }
    let known = Evidence::identified(identifiers_in(text));
    let written_doi = known.doi.as_ref().and_then(|doi| {
        text.split_whitespace()
            .map(|word| {
                word.trim_matches(['<', '>', '"', '[', ']'])
                    .trim_end_matches(['.', ',', ';'])
            })
            .find(|word| public_doi(word).as_ref() == Some(doi))
    });
    Some((
        before,
        Evidence {
            shown,
            month_day,
            written_doi,
            written_year: Some(written_year),
            letter: year.letter,
            journal: rest
                .split([',', ';'])
                .next()
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.contains(':') && public_doi(name).is_none())
                .map(title_words),
            year: Some(year.year),
            title: Some(title),
            title_variants,
            ..known
        },
        match publication(rest) {
            Some(fields) if fields["type"] == "document" => Part::Absent,
            Some(fields) => Part::Read(fields),
            None => Part::Unreadable,
        },
        simple_date,
    ))
}

/// The first year in a text, and where it stands with its letter.
#[derive(Clone, Copy)]
struct Year<'t> {
    year: u16,
    letter: Option<&'t str>,
    from: usize,
    to: usize,
}

fn year_in(text: &str) -> Option<Year<'_>> {
    text.match_indices(['1', '2']).find_map(|(from, _)| {
        if text[..from].ends_with(char::is_alphanumeric) {
            return None;
        }
        let end = from + 4;
        let year = text.get(from..end)?.parse().ok()?;
        let letter = text
            .get(end..=end)
            .filter(|s| s.starts_with(|c: char| c.is_ascii_lowercase()));
        let to = end + usize::from(letter.is_some());
        (!text[to..].starts_with(char::is_alphanumeric)).then_some(Year { year, letter, from, to })
    })
}

fn author_year<'a>(text: &'a str, before: Option<&'a str>) -> Option<(&'a str, Year<'a>, &'a str, &'a str)> {
    let year @ Year { from, to, .. } = year_in(text)?;
    let rest = &text[from..];
    let name = text[..from].trim_end_matches([' ', ',', '(']);
    let tail = &text[to..];
    if name.is_empty() {
        // "He et al. (2016)" names "He", not "al.".
        let before = before?.trim_end();
        let head = without_et_al(before);
        let last = head.split_whitespace().next_back()?;
        let mut start = head.len() - last.len();
        let prefix = head[..start].trim_end();
        if let Some(first) = prefix.strip_suffix(" and").or_else(|| prefix.strip_suffix(" &"))
            && let Some(surname) = first.split_whitespace().next_back()
            && author_name(surname).is_some()
        {
            start = first.trim_end().len() - surname.len();
        }
        let name = &before[start..];
        return Some((name, year, &rest[..4], tail));
    }
    Some((name, year, &rest[..4], tail))
}

fn coauthors(text: &str) -> Vec<String> {
    // Paired surnames in prose, and alternating surnames and initials in APA lists.
    let mut authors = text
        .split(',')
        .step_by(2)
        .skip(1)
        .filter_map(|name| author_name(name.trim_start_matches([' ', '&'])))
        .take(12)
        .collect::<Vec<_>>();
    if let Some((_, last)) = text.rsplit_once(" & ").or_else(|| text.rsplit_once(" and "))
        && let Some(name) = author_name(last)
        && !authors.contains(&name)
    {
        authors.push(name);
    }
    authors
}

fn without_et_al(text: &str) -> &str {
    text.strip_suffix("et al.")
        .or_else(|| text.strip_suffix("et al"))
        .filter(|head| head.ends_with(char::is_whitespace))
        .map_or(text, str::trim_end)
}

fn author_name(text: &str) -> Option<String> {
    let text = without_et_al(text);
    // The first author ends at whichever comes first, so "He, K., Ren, S.,
    // & Sun, J." gives "He" and "Fen and Vale, R." gives "Fen".
    let end = [" et al.", " and ", " & ", ","]
        .into_iter()
        .filter_map(|separator| text.find(separator))
        .min()
        .unwrap_or(text.len());
    let plain = ibis_core::model::strip_markup(&text[..end]);
    let text = plain.trim_matches(|c: char| !c.is_alphabetic());
    const PARTICLES: &[&str] = &[
        "van", "von", "de", "den", "der", "del", "da", "das", "dos", "do", "du", "des", "la", "le", "di", "zu", "zur",
        "ter", "ten",
    ];
    (text.len() <= 80
        && text
            .split_whitespace()
            .find(|word| !PARTICLES.contains(word))
            .is_some_and(|word| word.starts_with(|c: char| !c.is_lowercase()))
        && text
            .chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '’'))
        && text.split_whitespace().count() <= 4)
        .then(|| normalize(text))
}

fn page_locator(text: &str) -> Option<&str> {
    let text = text.trim_start_matches([',', ' ']);
    let page = ["pp.", "p.", "pages ", "page "]
        .into_iter()
        .find_map(|label| text.strip_prefix(label))?;
    let page = page.trim();
    (!page.is_empty()).then_some(page)
}

pub(crate) fn answer(
    engine: &Engine,
    request: VerifyRequest,
    cancel: &Cancellation,
) -> Result<DispatchResult<health::Checked<Verification>>, EngineError> {
    let data = engine.verify(&request, cancel)?;
    let text = data.value.report_for(Language::default(), Audience::Cli);
    let findings = !data.value.complete
        || data.value.citations.is_empty()
        || data.value.citations.iter().any(|row| {
            !matches!(
                row.status,
                VerificationStatus::FoundInLibrary | VerificationStatus::FoundOnline
            ) || !row.problems.is_empty()
        });
    DispatchResult {
        source_findings: data.source_health.is_stale() || (findings && !data.source_health.is_ok()),
        data,
        text: Some(text),
        exit_code: if findings { ExitCode::Findings } else { ExitCode::Ok },
    }
    .bounded()
}

impl Verification {
    pub(crate) fn picker_review(
        self,
        language: Language,
        library: Option<ibis_core::contract::LibraryId>,
        text: String,
    ) -> CitationReview {
        use CitationReviewStatus::*;
        let report = self.report(language);
        let message = if self.citations.is_empty() {
            Some("verify-empty")
        } else if !self.complete {
            Some("verify-incomplete")
        } else {
            None
        };
        let rows = self
            .citations
            .into_iter()
            .map(|row| {
                let (status, label) = match row.status {
                    VerificationStatus::FoundInLibrary if row.problems.is_empty() => (InLibrary, "verify-in-library"),
                    VerificationStatus::FoundInLibrary => (Mismatch, "verify-mismatch"),
                    VerificationStatus::FoundOnline => (FoundOnline, "verify-online"),
                    VerificationStatus::Ambiguous => (NotFound, "verify-ambiguous"),
                    VerificationStatus::NotChecked => (NotFound, "verify-not-checked"),
                    VerificationStatus::NotFound if row.year_only_mismatch() => (Mismatch, "verify-mismatch"),
                    VerificationStatus::NotFound => (NotFound, "verify-not-found"),
                };
                CitationReviewRow {
                    detail: row.detail(language),
                    citation: row.citation,
                    label: crate::catalogue::say(language, label, &[]),
                    status,
                    fix: row.fix,
                    fixed: false,
                    identifier: row.online_identifier,
                }
            })
            .collect();
        CitationReview {
            copy: crate::system_actions::citation_copy(language, text, 0),
            rows,
            message: message.map(|id| crate::catalogue::say(language, id, &[])),
            report,
            library,
        }
    }

    pub(crate) fn report(&self, language: Language) -> String {
        self.report_for(language, Audience::App)
    }

    fn report_for(&self, language: Language, audience: Audience) -> String {
        let say = |id: &str, args: &[(&str, &str)]| crate::catalogue::render_in(language, id, audience, None, args);
        let word = |id| say(id, &[]);
        let mut lines = Vec::new();
        for citation in &self.citations {
            if citation.year_only_mismatch() {
                lines.push(format!(
                    "{} · {} · {}",
                    citation.line,
                    citation.citation,
                    word("verify-year")
                ));
                continue;
            }
            let status = word(match citation.status {
                VerificationStatus::FoundInLibrary => "verify-in-library",
                VerificationStatus::FoundOnline => "verify-online",
                VerificationStatus::Ambiguous => "verify-ambiguous",
                VerificationStatus::NotChecked => "verify-not-checked",
                VerificationStatus::NotFound => "verify-not-found",
            });
            let key = citation
                .key
                .as_ref()
                .map(|key| format!(" (@{key})"))
                .unwrap_or_default();
            let mut problems = citation.detail(language);
            if !problems.is_empty() {
                problems.insert_str(0, " · ");
            }
            // "Not found" means little without the places that were asked.
            if citation.status == VerificationStatus::NotFound && !citation.checked.is_empty() {
                let asked: Vec<_> = citation
                    .checked
                    .iter()
                    .map(|source| {
                        word(match source {
                            VerificationSource::Library => "verify-source-library",
                            VerificationSource::Doi => "verify-source-doi",
                            VerificationSource::Arxiv => "verify-source-arxiv",
                            VerificationSource::Pubmed => "verify-source-pubmed",
                            VerificationSource::OpenLibrary => "verify-source-open-library",
                            VerificationSource::Crossref => "verify-source-crossref",
                            VerificationSource::Openalex => "verify-source-openalex",
                            VerificationSource::CourtListener => "verify-source-court-listener",
                        })
                    })
                    .collect();
                let asked = asked.join(", ");
                problems.push_str(" · ");
                problems.push_str(&say("verify-asked", &[("sources", &asked)]));
            }
            lines.push(format!(
                "{} · {} · {status}{key}{problems}",
                citation.line, citation.citation
            ));
        }
        if let Some(related) = &self.related {
            let label = word(match related.direction {
                RelatedDirection::References => "verify-references",
                RelatedDirection::CitedBy => "verify-cited-by",
            });
            lines.push(format!("{} · {label}", related.doi));
            lines.extend(related.works.iter().cloned());
            if related.truncated {
                lines.push("…".into());
            }
        }
        if lines.is_empty() {
            lines.push(word("verify-empty"));
        }
        if !self.complete {
            lines.push(word("verify-incomplete"));
        }
        lines.join("\n")
    }
}

/// `number` is the identifier that answered.
fn problem_labels(language: Language, problems: &[VerificationProblem], number: &str) -> Vec<String> {
    use VerificationProblem::*;
    problems
        .iter()
        .map(|problem| {
            crate::catalogue::say(
                language,
                match problem {
                    Ambiguous => "verify-ambiguous",
                    YearMismatch => "verify-year",
                    DoiMismatch => "verify-doi",
                    TitleMismatch => "verify-title",
                    AuthorMismatch => "verify-author",
                    PageOutOfRange => "verify-page",
                    MissingReferenceNumber => "verify-number",
                    OnlineUnavailable => "verify-online-unavailable",
                    LooksLikePath => "verify-path",
                    LimitReached => "verify-limit",
                    IdentifierNotTried => "verify-identifier-not-tried",
                    IdentifierMismatch => "verify-identifier",
                    VersionNotChecked => "verify-version-not-checked",
                    YearLetter => "verify-year-letter",
                    Retracted => "verify-retracted",
                    ExpressionOfConcern => "verify-concern",
                },
                &[("number", number)],
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_reference_retains_damage_and_only_the_letter_on_its_date() {
        let line = "Fen, R. (2024). The 2023b survey. Journal, bad pages.";
        let entry = typed::read(line).unwrap();
        assert_eq!(entry.evidence.letter, None);
        assert!(matches!(entry.publication, Part::Unreadable));
        assert!(written_record(line).is_none());
        let plain = "Fen, R. (2024b). The survey.";
        assert!(matches!(typed::read(plain).unwrap().publication, Part::Absent));
        assert_eq!(reference(plain).unwrap().letter, Some("b"));
        let numbered = reference("[3] Fen R. The survey. Journal. 2024;1:2-4.").unwrap();
        assert_eq!(
            (numbered.author.as_deref(), numbered.year, numbered.title),
            (Some("fen"), Some(2024), Some("The survey"))
        );
        assert!(reference("Fen, R. (2024A). The survey.").is_none());
        assert!(reference("Reprinted in 2001. Other Press.").is_none());
        assert!(reference("Revised edition (2001). Other Press.").is_none());
        let author = serde_json::json!({"author":[{"family":"Fen","given":"Rowan"}]});
        assert!(typed::read(plain).unwrap().confirmed_by(&author));
        for by in [
            "Fen, Rowan A. (2024)",
            "Fen, Raven (2024)",
            "Fen, R., Jr. (2024)",
            "Fen, R. (2024, May 1)",
        ] {
            assert!(!typed::read(&format!("{by}. Survey.")).unwrap().confirmed_by(&author));
        }
    }

    #[test]
    fn full_dates_start_a_reference() {
        for date in [
            "2023, March 4",
            "2023, March",
            "2023, 3月4日",
            "2023, <i>March</i> 4",
            r#"2023, <span class="nocase">March</span> 4"#,
        ] {
            let line = format!("Fen, R. ({date}). Invented lanterns return. Invented News.");
            assert_eq!(reference(&line).unwrap().title, Some("Invented lanterns return"));
        }
        assert!(reference("See (Fen, 2023, p. 4). More words.").is_none());
    }

    #[test]
    fn particles_match_split_family_names() {
        let data = serde_json::json!({"author":[{"family":"Dijk","non-dropping-particle":"van"}]});
        let work = Metadata::read(|field| data.get(field), None);
        for name in [
            "van Dijk",
            "Van Dijk",
            "Dijk",
            "<i>van Dijk</i>",
            r#"<span class="nocase">van</span> Dijk"#,
        ] {
            let line = format!("{name}, J. (2020). Invented lamps.");
            assert!(work.problems(&reference(&line).unwrap()).is_empty());
        }
        for name in ["de Souza", "von Berg", "van der Meer", "de García", "山田"] {
            assert!(author_name(name).is_some());
        }
    }

    /// The keys' letters run the other way, as in a library that got them
    /// before the document was written.
    #[test]
    fn a_year_letter_means_the_work_the_texts_own_list_gives_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("moss.bib");
        let lanterns = "@article{moss2020b, title={Invented lanterns}, author={Moss, Tern}, year={2020}}";
        let mirrors = "@article{moss2020a, title={Invented mirrors}, author={Moss, Tern}, year={2020}}";
        let rows = |library: &str, text: &str| {
            std::fs::write(&path, library).unwrap();
            let engine = Engine::new().unwrap().without_file_watches();
            engine.open_file(&path, &Cancellation::default()).unwrap();
            let request = VerifyRequest {
                text: text.into(),
                online: false,
                search: false,
                related: None,
            };
            let checked = engine.verify(&request, &Cancellation::default()).unwrap();
            checked.value.citations
        };
        let both = format!("{lanterns}\n{mirrors}\n");
        let list = "Moss, T. (2020a). Invented lanterns.\nMoss, T. (2020b). Invented mirrors.";
        let cited = "Lamps (Moss, 2020a) and glass (Moss, 2020b).";
        let settled = rows(&both, &format!("{cited}\n\n{list}"));
        let keys: Vec<_> = settled.iter().map(|row| row.key.as_deref().unwrap()).collect();
        assert_eq!(keys, ["moss2020b", "moss2020a", "moss2020b", "moss2020a"]);

        // Without the list, two works stay two, and one is not both.
        let open = rows(&both, cited);
        assert!(
            open.iter()
                .all(|row| row.status == VerificationStatus::Ambiguous && row.candidates.len() == 2)
        );
        for row in rows(lanterns, cited) {
            assert_eq!(row.status, VerificationStatus::NotChecked);
            assert_eq!(row.problems, [VerificationProblem::YearLetter]);
            assert_eq!(row.key, None);
        }
    }

    #[test]
    fn year_letters_keep_both_citations() {
        let mut rows = Vec::new();
        parse_text("(Vale, 2024a) and (Vale, 2024b)", &mut rows, &Cancellation::default()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(!parse_text("(Vale, 2024aa)", &mut rows, &Cancellation::default()).unwrap());
        assert_eq!(rows[0].written_year, Some("2024"));
        assert_eq!(
            reference("Vale, A. (2024a). Lanterns of the North.").unwrap().year,
            Some(2024)
        );
    }

    #[test]
    fn title_ends_before_the_journal() {
        for title in [
            "Do lamps matter?",
            "Light!",
            "Trade between the U.S. and Canada",
            "<i>夜の灯</i>?",
            r#"<span class="nocase">X</span> returns!"#,
        ] {
            let stop = if title.ends_with(['?', '!']) { "" } else { "." };
            let line = format!("Fen, R. (2020). {title}{stop} Lantern Studies, 12(3), 4-9.");
            let item = reference(&line).unwrap();
            assert_eq!(item.title, Some(title));
            let data = serde_json::json!({"title":title});
            assert!(Metadata::read(|field| data.get(field), None).problems(&item).is_empty());
        }
        let data = serde_json::json!({"title":"Do lamps matter?"});
        let work = Metadata::read(|field| data.get(field), None);
        for old in ["Do lights matter?", "Do lights matter."] {
            let mut line = format!("Fen, R. (2020). {old} Lantern Studies, 12(3), 4-9.");
            let item = reference(&line).unwrap();
            let fixes = work.corrections(&line, &item, &work.problems(&item));
            let fix = &fixes[0];
            line.replace_range(fix.start..fix.end, &fix.text);
            assert_eq!(line, "Fen, R. (2020). Do lamps matter? Lantern Studies, 12(3), 4-9.");
        }
        let data = serde_json::json!({"title":"Why? A history of lamps"});
        let work = Metadata::read(|field| data.get(field), None);
        let item = reference("Fen, R. (2020). Why? A history of lamps. Lantern Studies.").unwrap();
        assert!(work.problems(&item).is_empty());
    }

    #[test]
    fn a_kept_work_is_told_from_another_with_its_key() {
        let work = |title: &str, author: &str, year: u16, doi: &str| ConfirmedWork {
            title: title.into(),
            author: (!author.is_empty()).then(|| author.into()),
            year: (year > 0).then_some(year),
            doi: (!doi.is_empty()).then(|| doi.into()),
        };
        let tides = work("Coastal tides", "vale", 2020, "");
        let corrected = [
            work("Coastal tides and winds", "vale", 2020, ""),
            work("Coastal tides", "vale", 2021, ""),
            work("RETRACTED: Coastal tides", "vale", 2020, "10.5555/tides"),
        ];
        assert!(corrected[0].can_be(&tides) && tides.can_be(&corrected[0]) && tides.can_be(&corrected[2]));
        for other in [
            "Erratum: Coastal tides",
            "Reply to Coastal tides",
            "Coastal tides 2",
            "Coastal tides II",
            "Paper bridges",
        ] {
            assert!(!tides.can_be(&work(other, "vale", 2020, "")), "{other}");
        }
        assert!(!work("Coastal tides 1", "vale", 2020, "").can_be(&work("Coastal tides 2", "vale", 2020, "")));
        // Without a title, an author or a year has to agree, and nothing may disagree.
        let untitled = work("", "", 0, "");
        assert!(untitled.can_be(&untitled));
        assert!(!untitled.can_be(&tides));
        assert!(work("", "vale", 0, "").can_be(&tides));
        assert!(!work("", "fen", 2020, "").can_be(&tides));
        assert!(!work("", "vale", 2020, "10.5555/reeds").can_be(&work("Coastal tides", "vale", 2020, "10.5555/tides")));
    }

    #[test]
    fn narrative_surnames_survive_extra_space() {
        for name in [
            "李  et al.",
            "李\u{a0} et al.",
            "李\u{a0}et al.",
            "Été  et al.",
            "李  and Vale",
            "李\u{a0} & Vale",
        ] {
            let before = format!("See {name}\u{a0}");
            let (read, ..) = author_year("2015", Some(&before)).unwrap();
            assert_eq!(read, name);
            assert_eq!(author_name(read), author_name(name.split_whitespace().next().unwrap()));
        }
    }

    #[test]
    fn reads_apa_author_lists_narrative_et_al_and_retracted_titles() {
        let entry = reference(
            "Fen, R., Vale, B., Moss, T., & Lark, J. (2016). Invented lantern trials. In Proceedings of Invented Lamps (pp. 7-9).",
        )
        .unwrap();
        assert_eq!(entry.author.as_deref(), Some("fen"));
        assert_eq!(entry.title, Some("Invented lantern trials"));
        let (name, year, _, _) = author_year("2016", Some("As Fen et al. ")).unwrap();
        assert_eq!((author_name(name).as_deref(), year.year), (Some("fen"), 2016));
        assert_eq!(
            title_words("RETRACTED: Invented lantern trials"),
            title_words("Invented lantern trials")
        );
        assert_eq!(title_words("Retracted article: Invented lamps"), "invented lamps");
        assert_eq!(title_words("Retraction: Invented lamps"), "retraction invented lamps");
        // An old journal's article number before the title.
        assert_eq!(title_words("IV.—INVENTED LANTERN TRIALS"), "invented lantern trials");
        assert_eq!(title_words("II. - Invented lamps"), "invented lamps");
        assert_eq!(title_words("I. Invented lamps"), "i invented lamps");
        assert_eq!(title_words("XL-5 lamps"), "xl 5 lamps");
    }

    #[test]
    fn verification_breaks_local_ties_only_with_corroborating_evidence() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("twins.bib");
        std::fs::write(&path, r#"
            @article{vale,title={Invented twins},author={Fen, R and Vale, B},year={2025},journal={Lantern Studies},doi={10.5555/vale}}
            @article{moss,title={Invented twins},author={Fen, R and Moss, T},year={2025},journal={Signal Studies},doi={10.5555/moss}}
            @article{lamp,title={An invented lamp},author={Lark, J},year={2025},doi={10.5555/lamp}}
        "#).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let text = "Fen and Vale (2025). Invented twins.\n\
                    Fen, R. (2025). Invented twins. Signal Studies, 12.\n\
                    Fen, R. (2025). Invented twins. doi:10.5555/vale\n\
                    Fen, R., & Vale, B. (2025). Invented twins. Signal Studies, 12.\n\
                    (Fen & Moss, 2025)\n(Fen et al., 2025)\n\
                    Fen, R. (2025). Invented twins. doi:10.5555/lamp";
        let rows = engine
            .verify(
                &VerifyRequest {
                    text: text.into(),
                    online: false,
                    search: false,
                    related: None,
                },
                &cancel,
            )
            .unwrap()
            .value
            .citations;
        assert_eq!(
            rows.iter().map(|r| r.key.as_deref()).collect::<Vec<_>>(),
            [
                Some("vale"),
                Some("moss"),
                Some("vale"),
                None,
                Some("moss"),
                None,
                Some("lamp")
            ]
        );
        assert!(rows[6].problems.contains(&VerificationProblem::TitleMismatch));
        for i in [3, 5] {
            assert_eq!(rows[i].status, VerificationStatus::Ambiguous);
            assert_eq!(rows[i].candidates, ["10.5555/moss", "10.5555/vale"]);
        }
    }

    #[test]
    fn narrative_year_needs_one_work_with_the_written_names() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tides.bib");
        std::fs::write(
            &path,
            r#"
            @book{tide,title={Invented tides},author={Vellum, A and Orgar, B},year={2012}}
            @book{ebb,title={Invented ebb},author={Fen, A and Orgar, B},year={2012}}
            @book{flow,title={Invented flow},author={Fen, A and Moss, B},year={2013}}
        "#,
        )
        .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let result = engine.verify(&VerifyRequest {
            text: "See Vellum (2015) here.\nAs Fen and Orgar (2013) wrote.\nFen (2015)\nVellum & Moss (2012)\nVellum (2012)\n(Vellum, 2015)".into(),
            online: false, search: false, related: None
        }, &cancel).unwrap().value;
        let rows = &result.citations;
        assert_eq!(rows[0].citation, "Vellum (2015)");
        assert_eq!(rows[1].citation, "Fen and Orgar (2013)");
        for i in [0, 1, 5] {
            assert_eq!(rows[i].problems, [VerificationProblem::YearMismatch]);
            assert_eq!(rows[i].status, VerificationStatus::NotFound);
            assert!(rows[i].key.is_none());
        }
        for i in [2, 3] {
            assert!(rows[i].problems.is_empty());
            assert_eq!(rows[i].status, VerificationStatus::NotFound);
        }
        assert_eq!(rows[4].key.as_deref(), Some("tide"));
        assert_eq!(rows[5].citation, "Vellum, 2015");
        assert!(
            result
                .report(Language::default())
                .contains("Vellum (2015) · Year differs")
        );
    }

    #[test]
    fn verifies_pasted_citations_and_flags_conflicting_evidence() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lanterns.bib");
        std::fs::write(&path, "@article{vale2024, title={Invented lanterns}, author={Vale, Nora}, year={2024}, pages={4--12}, doi={10.5555/invented.1}}").unwrap();
        let engine = Engine::new()
            .unwrap()
            .with_documents_in_process()
            .without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let result = engine.verify(&VerifyRequest {
            text: "A lantern [@vale2024, p. 18].\nA second mention (Vale 2024, 16).\nA citation [1, p. 16] and [9].\n\n[1] Vale, N. (2023). Invented lanterns. doi:10.5555/invented.other\nVale, N. (2024). Other lanterns. doi:10.5555/invented.1\n10.5555/invented.1\n@missing\nSee [2].\n[2] N. Vale, “Invented lanterns,” 2024, doi:10.5555/invented.1".into(),
            online: false,
            search: false, related: None }, &cancel).unwrap();
        let rows = result.value.citations;
        let on = |line| rows.iter().filter(|row| row.line == line).collect::<Vec<_>>();
        use VerificationProblem::*;
        use VerificationStatus::*;
        assert_eq!(on(1)[0].problems, [PageOutOfRange]);
        assert_eq!(on(2)[0].key.as_deref(), Some("vale2024"));
        assert_eq!(on(2)[0].problems, [PageOutOfRange]);
        assert_eq!(on(3)[0].problems, [YearMismatch, DoiMismatch, PageOutOfRange]);
        assert_eq!(on(3)[1].problems, [MissingReferenceNumber]);
        assert_eq!(on(6)[0].problems, [TitleMismatch]);
        assert_eq!(on(7)[0].key_sources, [CitationKeySource::Bibtex]);
        assert_eq!(on(8)[0].status, NotFound);
        assert_eq!(on(9)[0].key.as_deref(), Some("vale2024"));
        assert_eq!(on(10).len(), 1);
        assert!(result.value.complete);
        assert_eq!(engine.snapshot().unwrap().objects().len(), 1);
    }
    #[test]
    fn picker_verification_edits_only_supported_spans_in_the_original_text() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lanterns.bib");
        std::fs::write(&path, "@article{vale2024,title={Invented lanterns},author={Vale, Nora},year={2024},pages={4--12},doi={10.5555/invented.1}}").unwrap();
        let engine = Engine::new()
            .unwrap()
            .with_documents_in_process()
            .without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let text = "A café [1, p. 18] and [@missing].\n\n[1] Vale, N. (2023). Old lanterns. doi:10.5555/invented.1\n";
        let verified = engine
            .verify(
                &VerifyRequest {
                    text: text.into(),
                    online: false,
                    search: false,
                    related: None,
                },
                &cancel,
            )
            .unwrap();
        let review = verified
            .value
            .picker_review(Language::default(), engine.default_add_library(), text.into());
        assert!(matches!(
            review.rows[0].status,
            CitationReviewStatus::NotFound | CitationReviewStatus::Mismatch
        ));
        let mut review = review;
        for index in 0..review.rows.len() {
            if !review.rows[index].fix.is_empty() && !review.rows[index].fixed {
                review = crate::system_actions::fix_citation(Language::default(), text, review, index).unwrap();
            }
        }
        assert_eq!(review.copy.count, 3);
        assert_eq!(
            review.copy.text,
            "A café [1] and [@missing].\n\n[1] Vale, N. (2024). Invented lanterns. doi:10.5555/invented.1\n"
        );
    }
}

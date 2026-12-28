//! Works published since a day that cite what a draft cites. OpenAlex gets the
//! public DOIs of the draft's references, its own work IDs and the dates. The
//! draft, its label and its path stay here, where the overlap is counted too.
use super::http::Http;
use super::{Answer, Kind, answer, doi_path, input, lookup_openalex, manuscript_inputs};
use crate::{Cancellation, Engine};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use jiff::civil::Date;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// References compared in one search, and works of OpenAlex they may stand for.
/// With [`BATCH`] and [`PAGES`] this is at most six requests; OpenAlex allows
/// about a hundred a day without a key.
const MAX_REFERENCES: usize = 100;
const BATCH: usize = 50;
const PAGES: usize = 2;
/// The most works listed, and titles of shared references named for each.
const MAX_WORKS: usize = 25;
const NAMED: usize = 5;
const MAX_LABEL: usize = 200;
/// A longer DOI would make the address of a whole batch too long.
const MAX_DOI: usize = 100;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewWorksRequest {
    /// The draft, as an absolute path. It is read on this computer and never sent.
    pub document: PathBuf,
    /// The first day of publication to include, as YYYY-MM-DD.
    pub since: String,
    /// Your name for this draft in the result. The file's name without one. Never sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A reference of the draft that a newer work cites too.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct SharedReference {
    pub doi: String,
    /// The title OpenAlex lists.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct NewWork {
    /// The work's OpenAlex link.
    pub id: String,
    pub doi: Option<String>,
    pub title: String,
    /// The journal or other place it appeared in.
    pub container: Option<String>,
    /// The day of publication OpenAlex lists, as YYYY-MM-DD.
    pub published: String,
    /// Why it is listed: the draft's references it cites, at least one.
    pub shared: Vec<SharedReference>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct NewWorksResult {
    pub label: String,
    pub since: String,
    /// The most shared references first, then the newest. No more than 25.
    pub works: Vec<NewWork>,
    /// How many works were found, listed or not.
    pub found: usize,
    /// The draft's references that were compared.
    pub compared: usize,
    /// DOIs OpenAlex has no work for.
    pub unknown: Vec<String>,
    /// DOIs not compared: past the limit, or OpenAlex gave no answer.
    pub not_checked: usize,
    /// Citations in the draft that no open library explains.
    pub unresolved_citations: usize,
    /// False when OpenAlex had more works than Ibis read, or stopped answering,
    /// so some may be missing.
    pub complete: bool,
}

/// What one search found, before a draft's name is put on it.
pub(crate) struct Found {
    pub(super) works: Vec<NewWork>,
    pub(super) compared: usize,
    unknown: Vec<String>,
    pub(super) not_checked: usize,
    pub(super) complete: bool,
}

/// Today where the person is.
pub(super) fn today() -> Date {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date()
}

/// A day to look from, as YYYY-MM-DD. `None` for no date or one still to come.
pub fn baseline(text: &str) -> Option<String> {
    since(text).map(|date| date.to_string())
}

fn since(text: &str) -> Option<Date> {
    let date: Date = text.trim().parse().ok()?;
    (date.year() > 0 && date <= today()).then_some(date)
}

/// The day this many months ago.
pub(crate) fn months_ago(months: i32) -> Option<String> {
    let date = today().checked_sub(jiff::Span::new().months(months)).ok()?;
    Some(date.to_string())
}

/// The name for a draft in the result: the person's own, or else the file's.
pub(crate) fn new_works_label(document: &Path, label: Option<&str>) -> String {
    label.map(str::trim).filter(|label| !label.is_empty()).map_or_else(
        || {
            let name = document.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        },
        |label| label.chars().take(MAX_LABEL).collect(),
    )
}

/// The public DOIs a draft cites or names itself.
pub(crate) fn document_dois(
    document: &crate::OnlineDocument,
    cancel: &Cancellation,
) -> Result<Vec<String>, EngineError> {
    manuscript_inputs(document, Kind::Doi, cancel)
}

pub(crate) fn new_works(engine: &Engine, request: NewWorksRequest, cancel: &Cancellation) -> Answer<NewWorksResult> {
    engine.online_http(cancel)?.require(OnlineService::Openalex)?;
    if !request.document.is_absolute() || since(&request.since).is_none() {
        return Err(EngineError::new(ErrorCode::BadInput));
    }
    let label = new_works_label(&request.document, request.label.as_deref());
    let document = engine.online_manuscript(&request.document, cancel)?;
    let dois = document_dois(&document, cancel)?;
    let result = search(engine, label, &dois, document.unresolved, &request.since, cancel)?;
    let lines: Vec<_> = std::iter::once(result.summary())
        .chain(
            result
                .works
                .iter()
                .enumerate()
                .map(|(at, work)| format!("{}. {}", at + 1, work.line().replace('\n', "\n   "))),
        )
        .chain(result.notes())
        .collect();
    let findings = !result.complete || result.not_checked > 0 || result.unresolved_citations > 0;
    answer(result, lines.join("\n"), findings)
}

/// Search for `dois`, which the person has seen or asked for, and name the result `label`.
pub(crate) fn search(
    engine: &Engine,
    label: String,
    dois: &[String],
    unresolved_citations: usize,
    from: &str,
    cancel: &Cancellation,
) -> Result<NewWorksResult, EngineError> {
    let from = since(from).ok_or_else(input)?;
    let found = find(&engine.online_http(cancel)?, dois, from, cancel)?;
    let mut works = found.works;
    let count = works.len();
    works.truncate(MAX_WORKS);
    Ok(NewWorksResult {
        label,
        since: from.to_string(),
        works,
        found: count,
        compared: found.compared,
        unknown: found.unknown,
        not_checked: found.not_checked,
        unresolved_citations,
        complete: found.complete,
    })
}

/// Whether a DOI can stand in a filter: these characters are the filter's own.
fn filters(doi: &str) -> bool {
    doi.len() <= MAX_DOI
        && !doi.contains(|c: char| c.is_whitespace() || c.is_control() || ['|', ',', '+', '"', '\\', '$'].contains(&c))
}

/// The DOIs a search asks about, in the draft's order.
pub(crate) fn asked(dois: &[String]) -> Vec<&str> {
    let dois = dois.iter().map(String::as_str);
    dois.filter(|doi| filters(doi)).take(MAX_REFERENCES).collect()
}

/// A withdrawn permission or a cancelled request ends the search. After any other
/// failure Ibis asks nothing more and keeps what it has.
fn ends(error: &EngineError) -> bool {
    error.code == ErrorCode::Cancelled
        || matches!(
            error.reason,
            Some(ErrorReason::OnlineActionsOff | ErrorReason::OnlineServiceOff)
        )
}

pub(super) fn find(http: &Http, dois: &[String], since: Date, cancel: &Cancellation) -> Result<Found, EngineError> {
    http.require(OnlineService::Openalex)?;
    let asked = asked(dois);
    let mut failure = None;
    let mut known = BTreeMap::new();
    let mut answered = BTreeSet::new();
    let mut whole = true;
    for batch in asked.chunks(BATCH) {
        cancel.check()?;
        match lookup_openalex::by_dois(http, batch) {
            Ok((works, more)) => {
                // With works left out, a DOI without one here may still have one.
                let seen: BTreeSet<_> = works.iter().map(|(_, shared)| shared.doi.as_str()).collect();
                answered.extend(batch.iter().copied().filter(|doi| !more || seen.contains(doi)));
                whole &= !more;
                known.extend(works);
            }
            Err(error) if ends(&error) => return Err(error),
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    let compared: BTreeSet<_> = known.values().map(|shared| shared.doi.clone()).collect();
    let mut found = Found {
        works: Vec::new(),
        compared: compared.len(),
        unknown: answered
            .iter()
            .filter(|doi| !compared.contains(**doi))
            .map(|doi| (*doi).to_owned())
            .collect(),
        not_checked: dois.len() - answered.len(),
        complete: whole && failure.is_none(),
    };
    if known.is_empty() {
        return failure.map_or(Ok(found), Err);
    }

    // OpenAlex can hold one DOI many times. Each DOI has its first work asked about
    // before any has a second, and the limit keeps the number of requests.
    let mut first = BTreeSet::new();
    let (mut digits, others): (Vec<_>, Vec<_>) = known.iter().partition(|(_, shared)| first.insert(&shared.doi));
    digits.extend(others);
    found.complete &= digits.len() <= MAX_REFERENCES;
    let digits: Vec<_> = digits
        .into_iter()
        .take(MAX_REFERENCES)
        .map(|(digits, _)| digits.as_str())
        .collect();

    // A work dated ahead of today is not published yet.
    let until = today();
    let mut works = BTreeMap::new();
    let mut read = false;
    'asking: for batch in digits.chunks(BATCH) {
        for page in 1..=PAGES {
            cancel.check()?;
            match lookup_openalex::citing(http, batch, (since, until), page) {
                Ok((citing, more)) => {
                    read = true;
                    works.extend(citing.into_iter().map(|work| (work.digits.clone(), work)));
                    if !more {
                        break;
                    }
                    found.complete &= page < PAGES;
                }
                Err(error) if ends(&error) => return Err(error),
                Err(error) => {
                    if !read {
                        return Err(error);
                    }
                    found.complete = false;
                    break 'asking;
                }
            }
        }
    }
    cancel.check()?;

    let cited: BTreeSet<_> = dois.iter().map(String::as_str).collect();
    for work in works.into_values() {
        if known.contains_key(&work.digits)
            || work.doi.as_deref().is_some_and(|doi| cited.contains(doi))
            || !(since..=until).contains(&work.date)
        {
            continue;
        }
        let shared: BTreeMap<_, _> = work
            .references
            .iter()
            .filter_map(|digits| known.get(digits))
            .map(|shared| (&shared.doi, shared))
            .collect();
        if shared.is_empty() {
            continue;
        }
        found.works.push(NewWork {
            id: format!("https://openalex.org/W{}", work.digits),
            doi: work.doi,
            title: work.title,
            container: work.container,
            published: work.date.to_string(),
            shared: shared.into_values().cloned().collect(),
        });
    }
    found.works.sort_by(|a, b| {
        let overlap = b.shared.len().cmp(&a.shared.len());
        overlap
            .then_with(|| b.published.cmp(&a.published))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(found)
}

fn words(id: &str, args: &[(&str, &str)], count: usize) -> String {
    crate::catalogue::counted(id, args, &[("count", count)]).unwrap_or_else(|| id.to_owned())
}

impl NewWork {
    /// Where to read about it.
    pub(crate) fn link(&self) -> String {
        let page = self.doi.as_ref().and_then(|doi| {
            let mut page = url::Url::parse("https://doi.org/").ok()?;
            doi_path(&mut page, doi).ok()?;
            Some(page.into())
        });
        page.unwrap_or_else(|| self.id.clone())
    }

    /// The work on one line, and on the next the references it shares.
    pub(crate) fn line(&self) -> String {
        let about: Vec<_> = [Some(self.title.as_str()), self.container.as_deref()]
            .into_iter()
            .flatten()
            .chain([self.published.as_str(), self.doi.as_deref().unwrap_or(self.id.as_str())])
            .collect();
        let mut named: Vec<_> = self
            .shared
            .iter()
            .take(NAMED)
            .map(|shared| shared.title.as_deref().unwrap_or(&shared.doi))
            .collect();
        if self.shared.len() > NAMED {
            named.push("…");
        }
        let shares = words("new-works-shares", &[("works", &named.join("; "))], self.shared.len());
        format!("{}\n{shares}", about.join(" · "))
    }
}

impl NewWorksResult {
    pub(crate) fn summary(&self) -> String {
        let args = [("label", self.label.as_str()), ("since", self.since.as_str())];
        let id = if self.compared == 0 {
            "new-works-nothing-compared"
        } else if self.found == 0 {
            "new-works-none"
        } else {
            "new-works-found"
        };
        words(id, &args, self.found)
    }

    /// What was left out, one sentence each.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        let mut note = |id, count| {
            if count > 0 {
                notes.push(words(id, &[], count));
            }
        };
        note(
            "new-works-shown",
            if self.found > self.works.len() {
                self.works.len()
            } else {
                0
            },
        );
        note("new-works-incomplete", usize::from(!self.complete));
        note("new-works-not-checked", self.not_checked);
        note("new-works-unknown", self.unknown.len());
        note("new-works-unresolved", self.unresolved_citations);
        notes
    }
}

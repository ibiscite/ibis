//! Reviews that suggest changes and never make them: DOIs and ISBNs checked
//! locally and then online, author names from ORCID, and Unpaywall's
//! open-access status. A suggestion names a reference's new field values,
//! before and after, so a person or agent applies it the usual way.
use super::{
    Answer, CheckOnlineRequest, CheckScope, Kind, Limited, OpenAccess, answer, input, inputs, lines,
    lookup_crossref::{missing_doi, resolves},
    lookup_orcid, lookup_unpaywall, plain, status,
};
use crate::{Cancellation, Engine};
use ibis_core::contract::change::{EntryChange, EntryChangeKind, FieldChange};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ItemRef, LibraryObject, Record};
use ibis_core::identifier::{isbn13, public_doi, record_doi};
use ibis_core::summary::issued_year;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::http::Http;

/// The most works looked up online in one review, so a large library
/// cannot turn one request into thousands.
const MAX_ONLINE: usize = 200;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct SuggestedChange {
    /// The reference in its library.
    pub item: ItemRef,
    /// The reference's title, to name it.
    pub label: String,
    /// The new CSL-JSON values, applied the usual way. Nothing is written
    /// until they are.
    pub fields: Map<String, Value>,
    /// The same change in the one change-set shape: the entry by citation
    /// key, and each field as the library holds it now and with the change.
    pub entry: EntryChange,
    /// Why, in a sentence.
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IdentifierProblem {
    InvalidDoi,
    InvalidIsbn,
    DoiNotFound,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct IdentifierIssue {
    /// The reference's citation key.
    pub record: String,
    pub field: String,
    pub value: String,
    pub problem: IdentifierProblem,
}

/// Suggested changes, problems with no safe fix, and one unified diff of
/// every suggestion. Suggestions are never written by the review itself.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Suggestions {
    pub changes: Vec<SuggestedChange>,
    pub issues: Vec<IdentifierIssue>,
    pub diff: String,
    /// Whether the online part ran; it needs its service switched on.
    pub online: bool,
    /// Works not checked online: past the limit for one run, after the
    /// service asked Ibis to slow down, or when it could not answer.
    pub not_checked: usize,
    /// Works whose title looks like the path of a file, which is never sent.
    pub held_back: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OpenAccessStatus {
    Found,
    NotFound,
    CouldNotCheck,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct OpenAccessCheck {
    pub doi: String,
    pub status: OpenAccessStatus,
    pub open_access: Option<OpenAccess>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct OpenAccessResult {
    pub checks: Vec<OpenAccessCheck>,
    /// Why an explicit check could offer only manual alternatives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<ErrorReason>,
    /// Browser links for works without a free copy, offered only to a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_copies: Option<super::CopyOptions>,
    pub not_checked: usize,
    pub unresolved_citations: usize,
}

fn word(id: &str, args: &[(&str, &str)]) -> String {
    crate::catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned())
}

/// The records a review reads: an open library or a `.bib` file.
fn records(engine: &Engine, target: CheckScope, cancel: &Cancellation) -> Result<Vec<Record>, EngineError> {
    let (snapshot, library) = match target {
        CheckScope::Library { library } => {
            if engine
                .libraries()?
                .libraries
                .iter()
                .all(|info| library.as_ref().is_some_and(|id| *id != info.id))
            {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen));
            }
            ((*engine.snapshot()?).clone(), library)
        }
        CheckScope::Bib { path } => (super::bib_snapshot(engine, &path, cancel)?, None),
        CheckScope::One { .. } | CheckScope::Manuscript { .. } => return Err(input()),
    };
    let mut records = Vec::new();
    for item in snapshot.objects() {
        cancel.check()?;
        if let LibraryObject::Record(record) = &item.object
            && library.as_ref().is_none_or(|id| *id == record.id.library)
        {
            records.push(record.clone());
        }
    }
    Ok(records)
}

fn key(record: &Record) -> String {
    record
        .citation_keys
        .first()
        .map_or_else(|| record.id.key.clone(), |key| key.value.clone())
}

fn text<'a>(fields: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Value::as_str)
}

/// One suggestion: the fields to set on a record, each before and after.
fn suggest(record: &Record, fields: Map<String, Value>, reason: String) -> Option<SuggestedChange> {
    let now = record.csl.to_map();
    let shown = |value: Option<&Value>| value.filter(|value| !value.is_null()).map(shown_value);
    let changed: Vec<FieldChange> = fields
        .iter()
        .map(|(name, value)| FieldChange::new(name.clone(), shown(now.get(name)), shown(Some(value))))
        .filter(|change| change.before != change.after)
        .collect();
    (!changed.is_empty()).then(|| SuggestedChange {
        item: record.id.clone(),
        label: text(&now, "title").unwrap_or_default().to_owned(),
        fields,
        entry: EntryChange::new(
            EntryChangeKind::Changed,
            key(record),
            None,
            text(&now, "title").map(str::to_owned),
            changed,
        ),
        reason,
    })
}

/// One fix per entry, its suggestions' fields together, in the shape a
/// `bib` fix's `set` takes. Names keep only their CSL parts.
pub fn fixes(suggested: &[SuggestedChange]) -> Vec<ibis_core::contract::change::EntryFields> {
    let mut merged: std::collections::BTreeMap<&str, Map<String, Value>> = std::collections::BTreeMap::new();
    for change in suggested {
        let fields = merged.entry(&change.entry.key).or_default();
        for (name, value) in &change.fields {
            fields.insert(name.clone(), value.clone());
        }
    }
    merged
        .into_iter()
        .filter_map(|(key, mut fields)| {
            fields.insert("key".into(), json!(key));
            for names in ["author", "editor"] {
                if let Some(Value::Array(people)) = fields.get_mut(names) {
                    for person in people {
                        if let Value::Object(parts) = person {
                            parts.retain(|part, _| {
                                matches!(
                                    part.as_str(),
                                    "family"
                                        | "given"
                                        | "dropping-particle"
                                        | "non-dropping-particle"
                                        | "suffix"
                                        | "literal"
                                )
                            });
                        }
                    }
                }
            }
            serde_json::from_value(Value::Object(fields)).ok()
        })
        .collect()
}

/// A field as a person reads it: text as it is, and a list of names as
/// "Family, Given; Family, Given" rather than its JSON.
fn shown_value(value: &Value) -> String {
    let name = |person: &Value| {
        if let Some(literal) = person["literal"].as_str() {
            return Some(literal.to_owned());
        }
        let mut text = person["family"].as_str()?.to_owned();
        for part in ["given", "suffix"] {
            if let Some(part) = person[part].as_str().filter(|part| !part.is_empty()) {
                text.push_str(", ");
                text.push_str(part);
            }
        }
        Some(text)
    };
    match value {
        Value::String(text) => text.clone(),
        Value::Array(people) => people
            .iter()
            .map(name)
            .collect::<Option<Vec<_>>>()
            .map_or_else(|| value.to_string(), |names| names.join("; ")),
        _ => value.to_string(),
    }
}

/// A suggestion's entry as lines, the key then each field, as the library
/// holds it (`after` false) or with the change.
fn entry_lines(entry: &EntryChange, after: bool) -> String {
    let mut text = format!("{}\n", entry.key);
    for change in &entry.fields {
        let value = if after { &change.after } else { &change.before };
        text.push_str(&format!(
            "  {}: {}\n",
            change.field,
            value.as_deref().unwrap_or_default()
        ));
    }
    text
}

fn suggestions(
    changes: Vec<SuggestedChange>,
    issues: Vec<IdentifierIssue>,
    online: bool,
    not_checked: usize,
    held_back: usize,
) -> Answer<Suggestions> {
    let diff = changes
        .iter()
        .map(|change| {
            ibis_core::diff::unified(
                &change.entry.key,
                &entry_lines(&change.entry, false),
                &entry_lines(&change.entry, true),
            )
        })
        .collect::<Vec<_>>()
        .join("");
    let mut text: Vec<String> = issues
        .iter()
        .map(|issue| {
            let id = match issue.problem {
                IdentifierProblem::InvalidDoi => "review-invalid-doi",
                IdentifierProblem::InvalidIsbn => "review-invalid-isbn",
                IdentifierProblem::DoiNotFound => "review-doi-not-found",
            };
            word(id, &[("key", &issue.record), ("value", &issue.value)])
        })
        .collect();
    text.extend(changes.iter().map(|change| change.reason.clone()));
    if text.is_empty() {
        text.push(word("review-nothing", &[]));
    }
    if !online {
        text.push(word("review-offline", &[]));
    } else {
        let left_out = [("review-not-checked", not_checked), ("review-held-back", held_back)];
        let told = left_out
            .iter()
            .filter(|(_, count)| *count > 0)
            .filter_map(|(id, count)| crate::catalogue::counted(id, &[], &[("count", *count)]));
        text.extend(Some(told.collect::<Vec<_>>().join(" ")).filter(|line| !line.is_empty()));
    }
    if !diff.is_empty() {
        text.push(diff.trim_end().to_owned());
    }
    let findings = !changes.is_empty() || !issues.is_empty();
    answer(
        Suggestions {
            changes,
            issues,
            diff,
            online,
            not_checked,
            held_back,
        },
        text.join("\n"),
        findings,
    )
}

/// The online client when Online actions and `service` are both on.
fn online(engine: &Engine, service: OnlineService, cancel: &Cancellation) -> Option<Http> {
    engine.online_http(cancel).ok().filter(|http| http.allows(service))
}

// Resume a large review without keeping the titles or names we asked about.
struct Batch<'a> {
    settings: &'a std::path::Path,
    key: String,
    start: usize,
    len: usize,
}

impl<'a> Batch<'a> {
    fn resume<T>(settings: &'a std::path::Path, kind: &str, target: &CheckScope, rows: &mut [T]) -> Option<Self> {
        if rows.len() <= MAX_ONLINE {
            return None;
        }
        use sha2::{Digest, Sha256};
        let key = ibis_core::contract::hex(&Sha256::digest(serde_json::to_vec(&(kind, target)).ok()?));
        let len = rows.len();
        let start = status::read(settings)
            .review_position
            .get(&key)
            .map_or(0, |(_, at)| at % len);
        rows.rotate_left(start);
        Some(Self {
            settings,
            key,
            start,
            len,
        })
    }

    fn advance(self, count: usize) {
        status::update(self.settings, |kept| {
            kept.review_position
                .insert(self.key, (status::now(), (self.start + count) % self.len));
        });
    }
}

/// Check every DOI and ISBN: format and checksum here, then with doi.org and
/// Crossref when Crossref is switched on. Suggests tidied DOIs and DOIs for
/// works that have none only on an exact title and year match.
pub(crate) fn identifiers(
    engine: &Engine,
    request: super::CheckIdentifiersRequest,
    cancel: &Cancellation,
) -> Answer<Suggestions> {
    let mut records = records(engine, request.target.clone(), cancel)?;
    let http = online(engine, OnlineService::Crossref, cancel);
    let mut changes = Vec::new();
    let mut issues = Vec::new();
    let batch = if http.is_some() {
        Batch::resume(
            engine.online_permission(cancel)?,
            if request.search_titles { "titles" } else { "identifiers" },
            &request.target,
            &mut records,
        )
    } else {
        None
    };
    let mut through = 0;
    let mut asked = 0;
    let mut limited = false;
    let (mut not_checked, mut held_back) = (0, 0);
    for record in &records {
        cancel.check()?;
        if !limited && asked < MAX_ONLINE {
            through += 1;
        }
        let fields = record.csl.to_map();
        let issue = |field: &str, value: &str, problem| IdentifierIssue {
            record: key(record),
            field: field.into(),
            value: value.into(),
            problem,
        };
        if let Some(isbns) = text(&fields, "ISBN") {
            for part in isbns.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
                let numbers = part
                    .strip_suffix(')')
                    .and_then(|s| s.rsplit_once('('))
                    .or_else(|| part.strip_suffix(']').and_then(|s| s.rsplit_once('[')))
                    .map_or(part, |(numbers, _)| numbers.trim());
                let valid = isbn13(numbers).is_some()
                    || !numbers.is_empty() && numbers.split_whitespace().all(|each| isbn13(each).is_some());
                if !valid {
                    issues.push(issue("ISBN", part, IdentifierProblem::InvalidIsbn));
                }
            }
        }
        let online = http.as_ref().filter(|_| !limited && asked < MAX_ONLINE);
        // An empty field, as some exports leave behind, is no DOI to repair.
        let doi = text(&fields, "DOI").filter(|raw| !raw.trim().is_empty());
        let wants_online = match doi {
            Some(raw) => public_doi(raw).is_some(),
            None => {
                request.search_titles && text(&fields, "title").is_some() && issued_year(fields.get("issued")).is_some()
            }
        };
        if http.is_some() && online.is_none() && wants_online {
            not_checked += 1;
        }
        match doi {
            Some(raw) => match public_doi(raw) {
                None => issues.push(issue("DOI", raw, IdentifierProblem::InvalidDoi)),
                Some(doi) => {
                    // DOIs ignore case, so a capital letter alone is not worth a change.
                    if !doi.eq_ignore_ascii_case(raw.trim()) {
                        let tidied = cased(raw, &doi);
                        let reason = word("review-doi-tidied", &[("key", &key(record)), ("value", &tidied)]);
                        changes.extend(suggest(record, Map::from_iter([("DOI".into(), json!(tidied))]), reason));
                    }
                    if let Some(http) = online {
                        asked += 1;
                        match resolves(http, &doi) {
                            Ok(false) => issues.push(issue("DOI", &doi, IdentifierProblem::DoiNotFound)),
                            Ok(true) => {}
                            Err(Limited) => {
                                limited = true;
                                not_checked += 1;
                            }
                        }
                    }
                }
            },
            None => {
                if request.search_titles
                    && let Some(http) = online
                    && let (Some(title), Some(year)) = (text(&fields, "title"), issued_year(fields.get("issued")))
                {
                    asked += 1;
                    match missing_doi(http, title, year.into()) {
                        Ok(Some(doi)) => {
                            let reason = word("review-doi-found", &[("key", &key(record)), ("value", &doi)]);
                            changes.extend(suggest(record, Map::from_iter([("DOI".into(), json!(doi))]), reason));
                        }
                        Ok(None) => {}
                        Err(error) if error.reason == Some(ErrorReason::OnlinePath) => {
                            asked -= 1;
                            held_back += 1;
                        }
                        Err(error) => {
                            limited |= error.reason == Some(ErrorReason::OnlineLimited);
                            not_checked += 1;
                        }
                    }
                }
            }
        }
    }
    if let Some(batch) = batch {
        batch.advance(through);
    }
    suggestions(changes, issues, http.is_some(), not_checked, held_back)
}

/// `doi` as `raw` wrote it, keeping the publisher's capitals, when `raw` holds it.
fn cased(raw: &str, doi: &str) -> String {
    raw.char_indices()
        .filter_map(|(start, _)| raw.get(start..start + doi.len()))
        .find(|part| part.eq_ignore_ascii_case(doi))
        .map_or_else(|| doi.to_owned(), str::to_owned)
}

/// Suggest fuller author names from ORCID: for each work with a DOI, the
/// people ORCID lists for that DOI, matched on family name, whose given
/// names the record holds only as initials or not at all.
pub(crate) fn names(engine: &Engine, request: CheckOnlineRequest, cancel: &Cancellation) -> Answer<Suggestions> {
    let http = engine.online_http(cancel)?;
    http.require(OnlineService::Orcid)?;
    let records = records(engine, request.target.clone(), cancel)?;
    let mut changes = Vec::new();
    let mut with_authors: Vec<_> = records
        .iter()
        .filter_map(|record| match (record_doi(record), record.csl.get("author")) {
            (Some(doi), Some(Value::Array(authors))) => Some((record, doi, authors.clone())),
            _ => None,
        })
        .collect();
    let batch = Batch::resume(
        engine.online_permission(cancel)?,
        "names",
        &request.target,
        &mut with_authors,
    );
    let mut not_checked = with_authors.len().saturating_sub(MAX_ONLINE);
    for (record, doi, authors) in with_authors.into_iter().take(MAX_ONLINE) {
        cancel.check()?;
        let Ok(people) = lookup_orcid::names(&http, &doi) else {
            not_checked += 1;
            continue;
        };
        let mut fuller = authors.clone();
        let mut named = Vec::new();
        for (index, author) in fuller.iter_mut().enumerate() {
            let Some(family) = author["family"].as_str().map(str::to_owned) else {
                continue;
            };
            let given = author["given"].as_str().unwrap_or_default().to_owned();
            let matches: Vec<_> = people
                .iter()
                .filter(|(_, other_family)| plain(other_family) == plain(&family))
                .collect();
            if let [(other_given, _)] = matches.as_slice()
                && other_given.chars().count() > given.chars().count()
                && initials_of(&given, other_given)
                && !authors
                    .iter()
                    .enumerate()
                    .any(|(i, other)| i != index && fits(other, &family, other_given))
            {
                author["given"] = json!(other_given);
                named.push(format!("{other_given} {family}"));
            }
        }
        if !named.is_empty() {
            let reason = word("review-names", &[("key", &key(record)), ("value", &named.join(", "))]);
            changes.extend(suggest(
                record,
                Map::from_iter([("author".into(), Value::Array(fuller))]),
                reason,
            ));
        }
    }
    if let Some(batch) = batch {
        batch.advance(MAX_ONLINE);
    }
    suggestions(changes, Vec::new(), true, not_checked, 0)
}

fn fits(author: &Value, family: &str, given: &str) -> bool {
    use ibis_core::model::strip_markup;
    author["family"]
        .as_str()
        .is_some_and(|name| plain(&strip_markup(name)) == plain(family))
        && initials_of(&strip_markup(author["given"].as_str().unwrap_or_default()), given)
}

/// Whether `short` is `full` written with initials, or empty.
pub(crate) fn initials_of(short: &str, full: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| c.is_whitespace() || c == '.' || c == '-')
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (short, full) = (words(short), words(full));
    short.len() <= full.len()
        && short
            .iter()
            .zip(&full)
            .all(|(short, full)| short == full || (short.chars().count() == 1 && full.starts_with(short.as_str())))
}

/// Ask Unpaywall where a free copy of each DOI is. Needs an email address,
/// which Unpaywall asks every caller to send.
pub(crate) fn open_access(
    engine: &Engine,
    request: CheckOnlineRequest,
    cancel: &Cancellation,
) -> Answer<OpenAccessResult> {
    let single = matches!(request.target, CheckScope::One { .. });
    let mut problem = None;
    let (checks, unresolved_citations) = match unpaywall_ready(engine, cancel) {
        Ok(ready) => {
            let (dois, unresolved) = inputs(engine, request.target, Kind::Doi, cancel)?;
            (open_access_checks(engine, ready, dois, cancel)?, unresolved)
        }
        // A single explicit DOI can still be opened by hand without enabling
        // Unpaywall. Keep the master switch and batch/assistant permissions.
        Err(error) if single && !engine.for_ai_app && error.reason == Some(ErrorReason::OnlineServiceOff) => {
            problem = error.reason;
            let (dois, unresolved) = inputs(engine, request.target, Kind::Doi, cancel)?;
            (
                dois.into_iter()
                    .map(|doi| OpenAccessCheck {
                        doi,
                        status: OpenAccessStatus::CouldNotCheck,
                        open_access: None,
                    })
                    .collect(),
                unresolved,
            )
        }
        Err(error) => return Err(error),
    };
    let mut text = if problem.is_some() {
        format!("Unpaywall · {}", word("reason-online-service-off", &[]))
    } else {
        lines(
            checks.iter().map(open_access_line),
            "No DOIs to check.",
            unresolved_citations,
        )
    };
    let not_checked = checks
        .iter()
        .filter(|check| check.status == OpenAccessStatus::CouldNotCheck)
        .count();
    if not_checked > 0
        && problem.is_none()
        && let Some(note) = crate::catalogue::counted("review-not-checked", &[], &[("count", not_checked)])
    {
        text.push('\n');
        text.push_str(&note);
    }
    let other_copies = match checks.as_slice() {
        [check] if single && free_location(check).is_none() => super::CopyOptions::for_doi(engine, None, &check.doi),
        _ => None,
    };
    if let Some(options) = &other_copies {
        options.append_to(&mut text);
    }
    answer(
        OpenAccessResult {
            checks,
            problem,
            other_copies,
            not_checked,
            unresolved_citations,
        },
        text,
        not_checked > 0 || unresolved_citations > 0,
    )
}

/// Unpaywall, switched on with its email, and the client to ask it with.
pub(crate) struct UnpaywallReady {
    pub(super) http: Http,
}

pub(crate) fn unpaywall_ready(engine: &Engine, cancel: &Cancellation) -> Result<UnpaywallReady, EngineError> {
    let settings = engine.online_permission(cancel)?;
    let http = engine.online_http(cancel)?;
    let no_email = || EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::UnpaywallEmailMissing);
    // Switched on without an email, Unpaywall is unusable for that reason, not because it is off.
    if crate::settings::load(settings).cites().is_ok_and(|saved| {
        saved.portable.online_services().contains(&OnlineService::Unpaywall) && saved.portable.unpaywall_email.is_none()
    }) {
        return Err(no_email());
    }
    http.require(OnlineService::Unpaywall)?;
    Ok(UnpaywallReady { http })
}

/// Where Unpaywall finds a free copy of each DOI, from what it said within
/// the last while when it can.
pub(crate) fn open_access_checks(
    engine: &Engine,
    ready: UnpaywallReady,
    dois: Vec<String>,
    cancel: &Cancellation,
) -> Result<Vec<OpenAccessCheck>, EngineError> {
    let settings = engine.online_permission(cancel)?;
    let kept = status::read(settings);
    let mut checks = Vec::new();
    let mut asked = 0;
    for doi in dois {
        cancel.check()?;
        let cached = kept
            .dois
            .get(&doi.to_lowercase())
            .filter(|entry| status::fresh(entry.open_access_checked, status::DOI_TTL));
        let check = match cached {
            Some(entry) => OpenAccessCheck {
                status: if entry.open_access.is_some() {
                    OpenAccessStatus::Found
                } else {
                    OpenAccessStatus::NotFound
                },
                open_access: entry.open_access.clone(),
                doi,
            },
            // Keep one result per input for the PDF download plan.
            None if asked == MAX_ONLINE => OpenAccessCheck {
                doi,
                status: OpenAccessStatus::CouldNotCheck,
                open_access: None,
            },
            None => {
                asked += 1;
                lookup_unpaywall::check(&ready.http, doi)
            }
        };
        checks.push(check);
    }
    let checked = status::now();
    status::update(settings, |kept| {
        for check in checks
            .iter()
            .filter(|check| check.status != OpenAccessStatus::CouldNotCheck)
        {
            let entry = kept.dois.entry(check.doi.to_lowercase()).or_default();
            if status::fresh(entry.open_access_checked, status::DOI_TTL) {
                continue;
            }
            entry.open_access_checked = Some(checked);
            entry.open_access.clone_from(&check.open_access);
        }
    });
    Ok(checks)
}

fn free_location(check: &OpenAccessCheck) -> Option<(&OpenAccess, &str)> {
    let found = check.open_access.as_ref().filter(|found| found.is_oa)?;
    let url = [found.pdf_url.as_deref(), found.url.as_deref()]
        .into_iter()
        .flatten()
        .find(|url| ibis_core::citable::PublicUrl::new(url).is_some() && super::http::link(url).is_ok())?;
    Some((found, url))
}

/// Display links as individual choices. The copied reply retains the addresses.
pub(crate) fn picker_copies(
    engine: &Engine,
    doi: String,
    language: ibis_core::contract::Language,
    cancel: &Cancellation,
) -> Result<(String, ibis_core::contract::picker::PickerCopies, bool), EngineError> {
    use crate::catalogue::say;
    use ibis_core::contract::picker::PickerCopies;
    let request = CheckOnlineRequest {
        target: CheckScope::One { value: doi.clone() },
    };
    let (problem, checked, options) = match engine.call::<crate::method::methods::OpenAccess>(request, cancel) {
        Ok(result) => (
            result.data.problem,
            result.data.checks.into_iter().next(),
            result.data.other_copies,
        ),
        Err(error) if error.reason == Some(ErrorReason::UnpaywallEmailMissing) => (
            error.reason,
            None,
            super::CopyOptions::for_doi(engine, Some(language), &doi),
        ),
        Err(error) => return Err(error),
    };
    if let Some((found, url)) = checked.as_ref().and_then(free_location) {
        let destination = super::http::link(url)?;
        let host = destination.host_str().ok_or_else(input)?;
        let message = say(
            language,
            "online-oa-free",
            &[
                ("doi", &doi),
                ("url", host),
                ("version", found.version.as_deref().unwrap_or("unknown")),
            ],
        );
        let action = if found.pdf_url.as_deref() == Some(url) {
            "picker-online-open-pdf"
        } else {
            "picker-row-open-link"
        };
        let link = super::CopyLink {
            label: say(language, action, &[]),
            url: url.into(),
        };
        let copy_text = format!("{message}\n{url}");
        return Ok((
            message,
            PickerCopies {
                links: vec![link],
                copy_text,
            },
            false,
        ));
    }
    let options = options.ok_or_else(super::off)?;
    let mut message = match problem {
        Some(ErrorReason::UnpaywallEmailMissing) => say(language, "reason-unpaywall-email-missing", &[]),
        Some(ErrorReason::OnlineServiceOff) => {
            format!("Unpaywall · {}", say(language, "reason-online-service-off", &[]))
        }
        _ => {
            let id = no_free_copy(checked.ok_or_else(input)?.status);
            say(language, id, &[("doi", &doi)])
        }
    };
    let settings = problem.is_some() || options.note.is_some();
    let mut copy_text = message.clone();
    options.append_to(&mut copy_text);
    if let Some(note) = options.note {
        message.push(' ');
        message.push_str(&note);
    }
    Ok((
        message,
        PickerCopies {
            links: options.links,
            copy_text,
        },
        settings,
    ))
}

fn no_free_copy(status: OpenAccessStatus) -> &'static str {
    match status {
        OpenAccessStatus::Found => "online-oa-closed",
        OpenAccessStatus::NotFound => "online-oa-not-found",
        OpenAccessStatus::CouldNotCheck => "online-oa-unavailable",
    }
}

fn open_access_line(check: &OpenAccessCheck) -> String {
    match (check.status, free_location(check)) {
        (_, Some((found, url))) => word(
            "online-oa-free",
            &[
                ("doi", &check.doi),
                ("url", url),
                ("version", found.version.as_deref().unwrap_or("unknown")),
            ],
        ),
        (status, None) => word(no_free_copy(status), &[("doi", &check.doi)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_match_only_the_names_they_abbreviate() {
        assert!(fits(
            &json!({"family":"<i>林</i>","given":"<span class=\"nocase\">明</span>"}),
            "林",
            "明 华"
        ));
        assert!(initials_of("A.", "Ada"));
        assert!(initials_of("A. B.", "Ada Bea"));
        assert!(initials_of("", "Ada"));
        assert!(!initials_of("B.", "Ada"));
        assert!(!initials_of("Ann", "Ada"));
    }
}

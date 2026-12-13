//! Reviews that suggest changes and never make them: DOIs and ISBNs checked
//! locally and then online, author names from ORCID, and Unpaywall's
//! open-access status. A suggestion names a reference's new field values,
//! before and after, so a person or agent applies it the usual way.
use super::{
    Answer, CheckOnlineRequest, CheckScope, JSON, Kind, Limited, OpenAccess, answer, doi_path, input, inputs, lines,
    status,
};
use crate::{Cancellation, Engine};
use ibis_core::contract::change::{EntryChange, EntryChangeKind, FieldChange};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ItemRef, LibraryObject, Record};
use ibis_core::identifier::{isbn13, public_doi, record_doi};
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
        CheckScope::Bib { path } => (super::bib_snapshot(&path)?, None),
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
        .map(|(name, value)| FieldChange {
            field: name.clone(),
            before: shown(now.get(name)),
            after: shown(Some(value)),
        })
        .filter(|change| change.before != change.after)
        .collect();
    (!changed.is_empty()).then(|| SuggestedChange {
        item: record.id.clone(),
        label: text(&now, "title").unwrap_or_default().to_owned(),
        fields,
        entry: EntryChange {
            change: EntryChangeKind::Changed,
            key: key(record),
            new_key: None,
            title: text(&now, "title").map(str::to_owned),
            fields: changed,
        },
        reason,
    })
}

/// One fix per entry, its suggestions' fields together, in the shape a
/// `bib/run` fix's `set` takes. Names keep only their CSL parts.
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
    } else if not_checked > 0 {
        text.push(word("review-not-checked", &[("count", &not_checked.to_string())]));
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
        },
        text.join("\n"),
        findings,
    )
}

/// The online client when Online actions and `service` are both on.
fn online(engine: &Engine, service: OnlineService, cancel: &Cancellation) -> Option<Http> {
    engine.online_http(cancel).ok().filter(|http| http.allows(service))
}

/// Check every DOI and ISBN: format and checksum here, then with doi.org and
/// Crossref when Crossref is switched on. Suggests tidied DOIs and DOIs for
/// works that have none only on an exact title and year match.
pub(crate) fn identifiers(engine: &Engine, request: CheckOnlineRequest, cancel: &Cancellation) -> Answer<Suggestions> {
    let records = records(engine, request.target, cancel)?;
    let http = online(engine, OnlineService::Crossref, cancel);
    let mut changes = Vec::new();
    let mut issues = Vec::new();
    let mut asked = 0;
    let mut limited = false;
    let mut not_checked = 0;
    for record in &records {
        cancel.check()?;
        let fields = record.csl.to_map();
        let issue = |field: &str, value: &str, problem| IdentifierIssue {
            record: key(record),
            field: field.into(),
            value: value.into(),
            problem,
        };
        if let Some(isbns) = text(&fields, "ISBN") {
            for part in isbns.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
                let valid = isbn13(part).is_some() || part.split_whitespace().all(|each| isbn13(each).is_some());
                if !valid {
                    issues.push(issue("ISBN", part, IdentifierProblem::InvalidIsbn));
                }
            }
        }
        let online = http.as_ref().filter(|_| !limited && asked < MAX_ONLINE);
        let wants_online = match text(&fields, "DOI") {
            Some(raw) => public_doi(raw).is_some(),
            None => text(&fields, "title").is_some() && year(&fields).is_some(),
        };
        if http.is_some() && online.is_none() && wants_online {
            not_checked += 1;
        }
        match text(&fields, "DOI") {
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
                if let Some(http) = online
                    && let (Some(title), Some(year)) = (text(&fields, "title"), year(&fields))
                {
                    asked += 1;
                    match missing_doi(http, title, year) {
                        Ok(Some(doi)) => {
                            let reason = word("review-doi-found", &[("key", &key(record)), ("value", &doi)]);
                            changes.extend(suggest(record, Map::from_iter([("DOI".into(), json!(doi))]), reason));
                        }
                        Ok(None) => {}
                        Err(Limited) => {
                            limited = true;
                            not_checked += 1;
                        }
                    }
                }
            }
        }
    }
    suggestions(changes, issues, http.is_some(), not_checked)
}

/// `doi` as `raw` wrote it, keeping the publisher's capitals, when `raw` holds it.
fn cased(raw: &str, doi: &str) -> String {
    raw.char_indices()
        .filter_map(|(start, _)| raw.get(start..start + doi.len()))
        .find(|part| part.eq_ignore_ascii_case(doi))
        .map_or_else(|| doi.to_owned(), str::to_owned)
}

fn year(fields: &Map<String, Value>) -> Option<i64> {
    fields.get("issued")?.pointer("/date-parts/0/0").and_then(|year| {
        year.as_i64()
            .or_else(|| year.as_str().and_then(|text| text.parse().ok()))
    })
}

/// Whether doi.org knows `doi`. Only a 429 stops the batch.
fn resolves(http: &Http, doi: &str) -> Result<bool, Limited> {
    let Ok(mut endpoint) = http.endpoint("https://doi.org/api/handles/") else {
        return Ok(true);
    };
    if doi_path(&mut endpoint, doi).is_err() {
        return Ok(true);
    }
    match http.get(&endpoint, JSON).map(|response| response.status().as_u16()) {
        Ok(429) => Err(Limited),
        Ok(404) => Ok(false),
        // A transport error is not evidence that the DOI is wrong.
        _ => Ok(true),
    }
}

/// Crossref's DOI for a work with exactly this title and year, if just one has it.
fn missing_doi(http: &Http, title: &str, year: i64) -> Result<Option<String>, Limited> {
    let Ok(mut endpoint) = http.endpoint("https://api.crossref.org/works") else {
        return Ok(None);
    };
    endpoint
        .query_pairs_mut()
        .append_pair("query.bibliographic", title)
        .append_pair("rows", "5")
        .append_pair("select", "DOI,title,issued");
    let response = match http.get(&endpoint, JSON) {
        Ok(response) if response.status().as_u16() == 429 => return Err(Limited),
        Ok(response) => response,
        Err(_) => return Ok(None),
    };
    let Ok(body) = super::metadata_response(response) else {
        return Ok(None);
    };
    let wanted = plain(title);
    let found: Vec<String> = super::array(&body["message"]["items"])
        .filter(|item| {
            super::array(&item["title"])
                .filter_map(Value::as_str)
                .any(|candidate| plain(candidate) == wanted)
                && year_of(item) == Some(year)
        })
        .filter_map(|item| item["DOI"].as_str().and_then(public_doi))
        .collect();
    Ok(match found.as_slice() {
        [doi] => Some(doi.clone()),
        _ => None,
    })
}

fn year_of(item: &Value) -> Option<i64> {
    item.pointer("/issued/date-parts/0/0").and_then(Value::as_i64)
}

/// Lowercase letters and digits, one space between words.
fn plain(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Suggest fuller author names from ORCID: for each work with a DOI, the
/// people ORCID lists for that DOI, matched on family name, whose given
/// names the record holds only as initials or not at all.
pub(crate) fn names(engine: &Engine, request: CheckOnlineRequest, cancel: &Cancellation) -> Answer<Suggestions> {
    let http = engine.online_http(cancel)?;
    http.require(OnlineService::Orcid)?;
    let records = records(engine, request.target, cancel)?;
    let mut changes = Vec::new();
    let with_authors: Vec<_> = records
        .iter()
        .filter_map(|record| match (record_doi(record), record.csl.get("author")) {
            (Some(doi), Some(Value::Array(authors))) => Some((record, doi, authors.clone())),
            _ => None,
        })
        .collect();
    let mut not_checked = with_authors.len().saturating_sub(MAX_ONLINE);
    for (record, doi, authors) in with_authors.into_iter().take(MAX_ONLINE) {
        cancel.check()?;
        let Ok(people) = orcid(&http, &doi) else {
            not_checked += 1;
            continue;
        };
        let mut fuller = authors.clone();
        let mut named = Vec::new();
        for author in &mut fuller {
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
    suggestions(changes, Vec::new(), true, not_checked)
}

/// Whether `short` is `full` written with initials, or empty.
fn initials_of(short: &str, full: &str) -> bool {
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

/// ORCID's people for a DOI, as (given names, family name).
fn orcid(http: &Http, doi: &str) -> Result<Vec<(String, String)>, EngineError> {
    let mut endpoint = http.endpoint("https://pub.orcid.org/v3.0/expanded-search/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("q", &format!("doi-self:\"{doi}\""))
        .append_pair("rows", "50");
    let body = super::metadata(http, &endpoint, JSON)?;
    Ok(super::array(&body["expanded-result"])
        .filter_map(|person| {
            Some((
                person["given-names"].as_str()?.trim().to_owned(),
                person["family-names"].as_str()?.trim().to_owned(),
            ))
        })
        .filter(|(given, family)| !given.is_empty() && !family.is_empty())
        .collect())
}

/// Ask Unpaywall where a free copy of each DOI is. Needs an email address,
/// which Unpaywall asks every caller to send.
pub(crate) fn open_access(
    engine: &Engine,
    request: CheckOnlineRequest,
    cancel: &Cancellation,
) -> Answer<OpenAccessResult> {
    let ready = unpaywall_ready(engine, cancel)?;
    let (dois, unresolved_citations) = inputs(engine, request.target, Kind::Doi, cancel)?;
    let checks = open_access_checks(engine, ready, dois, cancel)?;
    let text = lines(
        checks.iter().map(open_access_line),
        "No DOIs to check.",
        unresolved_citations,
    );
    let findings = checks
        .iter()
        .any(|check| check.status == OpenAccessStatus::CouldNotCheck);
    answer(
        OpenAccessResult {
            checks,
            unresolved_citations,
        },
        text,
        findings || unresolved_citations > 0,
    )
}

/// Unpaywall, switched on with its email, and the client to ask it with.
pub(crate) struct UnpaywallReady {
    http: Http,
    email: String,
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
    let email = http.email().ok_or_else(no_email)?.to_owned();
    Ok(UnpaywallReady { http, email })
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
    for doi in dois.into_iter().take(MAX_ONLINE) {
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
            None => unpaywall(&ready.http, &ready.email, doi),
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
            entry.open_access_checked = Some(checked);
            entry.open_access.clone_from(&check.open_access);
        }
    });
    Ok(checks)
}

fn unpaywall(http: &Http, email: &str, doi: String) -> OpenAccessCheck {
    let mut check = OpenAccessCheck {
        doi,
        status: OpenAccessStatus::CouldNotCheck,
        open_access: None,
    };
    let Ok(mut endpoint) = http.endpoint("https://api.unpaywall.org/v2/") else {
        return check;
    };
    if doi_path(&mut endpoint, &check.doi).is_err() {
        return check;
    }
    endpoint.query_pairs_mut().append_pair("email", email);
    match super::metadata(http, &endpoint, JSON) {
        Ok(body) => {
            let best = &body["best_oa_location"];
            let location = if best["url_for_pdf"].is_string() {
                best
            } else {
                super::array(&body["oa_locations"])
                    .find(|location| location["url_for_pdf"].is_string())
                    .unwrap_or(best)
            };
            let text = |value: &Value| value.as_str().map(str::to_owned);
            check.status = OpenAccessStatus::Found;
            check.open_access = Some(OpenAccess {
                is_oa: body["is_oa"].as_bool().unwrap_or_default(),
                status: text(&body["oa_status"]),
                url: text(&location["url"]),
                pdf_url: text(&location["url_for_pdf"]),
                license: text(&location["license"]),
                version: text(&location["version"]),
            });
        }
        Err(error) if error.code == ErrorCode::NotFound => check.status = OpenAccessStatus::NotFound,
        Err(_) => {}
    }
    check
}

fn open_access_line(check: &OpenAccessCheck) -> String {
    let free = check
        .open_access
        .as_ref()
        .filter(|found| found.is_oa)
        .and_then(|found| found.pdf_url.as_ref().or(found.url.as_ref()).map(|url| (found, url)));
    match (check.status, free) {
        (_, Some((found, url))) => word(
            "online-oa-free",
            &[
                ("doi", &check.doi),
                ("url", url),
                ("version", found.version.as_deref().unwrap_or("unknown")),
            ],
        ),
        (OpenAccessStatus::Found, None) => word("online-oa-closed", &[("doi", &check.doi)]),
        (OpenAccessStatus::NotFound, None) => word("online-oa-not-found", &[("doi", &check.doi)]),
        (OpenAccessStatus::CouldNotCheck, None) => word("online-oa-unavailable", &[("doi", &check.doi)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_match_only_the_names_they_abbreviate() {
        assert!(initials_of("A.", "Ada"));
        assert!(initials_of("A. B.", "Ada Bea"));
        assert!(initials_of("", "Ada"));
        assert!(!initials_of("B.", "Ada"));
        assert!(!initials_of("Ann", "Ada"));
    }
}

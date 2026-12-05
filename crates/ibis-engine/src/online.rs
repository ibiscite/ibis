//! Explicit, opt-in requests. Resolving a batch is local. Only its DOI or URL
//! strings reach the transport, and a lookup stays in memory until separately added.
pub(crate) mod http;
mod integrate;

use crate::request::RecordsRequest;
use crate::{Cancellation, DispatchResult, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::{
    CitationForm, EngineError, ErrorCode, ErrorReason, ExitCode, LibraryId, LibraryObject, OutputSpec,
};
use ibis_core::identifier::{Identifier, parse_query, public_doi};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use url::Url;

use http::{Http, json, location};
pub use integrate::{AddRequest, Added, BibUndo, Destination, UndoRequest, Undone};
pub(crate) use integrate::{add, undo};

const CSL: &str = "application/vnd.citationstyles.csl+json";
const JSON: &str = "application/json";

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookupRequest {
    /// DOI, PMID (digits, pmid: or a PubMed link), or a recognized arXiv ID.
    pub identifier: String,
    /// CSL style ID. Defaults to APA.
    pub style: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookupResult {
    pub record: Value,
    pub citation: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "kebab-case", deny_unknown_fields)]
pub enum CheckScope {
    One { value: String },
    Library { library: Option<LibraryId> },
    Manuscript { document: PathBuf },
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckOnlineRequest {
    pub target: CheckScope,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchiveRequest {
    pub url: String,
    /// Explicitly allow Wayback to take a public snapshot if none exists.
    #[serde(default)]
    pub save: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ArchiveStatus {
    Existing,
    NoSnapshot,
    Saved,
    Requested,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct ArchiveResult {
    pub status: ArchiveStatus,
    pub snapshot_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateKind {
    Retracted,
    PartiallyRetracted,
    Withdrawn,
    Corrected,
    Concern,
    Reinstated,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
pub struct WorkUpdate {
    pub kind: UpdateKind,
    /// True when the DOI checked is itself a notice about another work.
    pub is_notice: bool,
    pub related_doi: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RetractionStatus {
    UpdatesListed,
    NoUpdatesListed,
    NoCrossrefRecord,
    CouldNotCheck,
    InvalidDoi,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct RetractionCheck {
    pub doi: String,
    pub status: RetractionStatus,
    pub updates: Vec<WorkUpdate>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct RetractionResult {
    pub checks: Vec<RetractionCheck>,
    pub unresolved_citations: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LinkStatus {
    Alive,
    Redirected,
    Dead,
    CouldNotCheck,
    InvalidUrl,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LinkCheck {
    pub url: String,
    pub status: LinkStatus,
    pub final_url: Option<String>,
    pub http_status: Option<u16>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LinkResult {
    pub checks: Vec<LinkCheck>,
    pub unresolved_citations: usize,
}

type Answer<T> = Result<DispatchResult<T>, EngineError>;

pub(crate) fn input() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::OnlineInput)
}

fn service() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineService)
}

fn not_found() -> EngineError {
    EngineError::because(ErrorCode::NotFound, ErrorReason::OnlineNotFound)
}

pub(crate) fn off() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineActionsOff)
}

fn answer<T: Serialize>(data: T, text: String, findings: bool) -> Answer<T> {
    DispatchResult {
        data,
        text: Some(text),
        exit_code: if findings { ExitCode::Findings } else { ExitCode::Ok },
        source_findings: false,
    }
    .bounded()
}

fn identifier(text: &str) -> Option<Identifier> {
    let text = text.trim();
    if !text.is_empty() && text.len() <= 12 && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some(Identifier::Pmid(text.to_owned()));
    }
    match parse_query(text)? {
        Identifier::Doi(_) => public_doi(text).map(Identifier::Doi),
        other => Some(other),
    }
}

pub(crate) fn lookup_identifier(text: &str) -> bool {
    matches!(
        identifier(text),
        Some(Identifier::Doi(_) | Identifier::Pmid(_) | Identifier::Arxiv(_))
    )
}

pub(crate) fn lookup(engine: &Engine, request: LookupRequest, cancel: &Cancellation) -> Answer<LookupResult> {
    let http = engine.online_http(cancel)?;
    let identifier = identifier(&request.identifier).ok_or_else(input)?;
    let record = match identifier {
        Identifier::Doi(doi) => doi_record(http, &doi, cancel)?,
        Identifier::Arxiv(arxiv) => doi_record(http, &format!("10.48550/arxiv.{arxiv}"), cancel)?,
        Identifier::Pmid(pmid) => pubmed_record(http, &pmid, cancel)?,
        Identifier::Isbn(_) => return Err(input()),
    };
    let citation = engine.cite_records(
        &RecordsRequest {
            strict: false,
            records: vec![record.clone()],
            output: OutputSpec::Csl {
                style: request.style.unwrap_or_else(|| "apa".into()),
            },
            form: CitationForm::BibliographyOnly,
            output_locale: None,
            items: None,
        },
        cancel,
    )?;
    let text = citation.copy_content(1).ok_or_else(service)?.text.to_owned();
    answer(
        LookupResult {
            record,
            citation: text.clone(),
        },
        text,
        false,
    )
}

fn pubmed_record(http: &Http, pmid: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.ncbi.nlm.nih.gov/lit/ctxp/v1/pubmed/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("id", pmid)
        .append_pair("format", "csl");
    let id = format!("pmid:{pmid}");
    if let Ok(response) = http.get(&endpoint, JSON) {
        // Both interfaces belong to NCBI. Don't try the other one to work around a limit.
        if response.status().as_u16() == 429 {
            return Err(service());
        }
        match metadata_response(response).and_then(|record| normalize_record(record, &id)) {
            Ok(record) => return Ok(record),
            Err(error) if error.code == ErrorCode::NotFound => return Err(error),
            Err(_) => {}
        }
    }
    cancel.check()?;
    let mut endpoint = http.endpoint("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi")?;
    endpoint
        .query_pairs_mut()
        .append_pair("db", "pubmed")
        .append_pair("id", pmid)
        .append_pair("retmode", "json");
    let summary = metadata(http, &endpoint, JSON)?;
    let result = summary["result"].as_object().ok_or_else(service)?;
    let record = result
        .get(pmid)
        .filter(|record| record["uid"].as_str() == Some(pmid))
        .ok_or_else(not_found)?;
    let mut item = value!({"type": "article-journal", "title": record["title"], "PMID": pmid});
    for (from, to) in [
        ("fulljournalname", "container-title"),
        ("source", "container-title-short"),
        ("volume", "volume"),
        ("issue", "issue"),
        ("pages", "page"),
        ("issn", "ISSN"),
    ] {
        if let Some(text) = record[from].as_str().filter(|text| !text.is_empty()) {
            item[to] = value!(text);
        }
    }
    if let Some(date) = record["pubdate"].as_str().or_else(|| record["epubdate"].as_str()) {
        let mut words = date.split_whitespace();
        if let Some(year) = words.next().and_then(|word| word.parse::<u16>().ok()) {
            let mut parts = vec![year];
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            if let Some(month) = words
                .next()
                .and_then(|word| months.iter().position(|month| *month == word))
            {
                parts.push(month as u16 + 1);
                parts.extend(
                    words
                        .next()
                        .and_then(|word| word.parse::<u16>().ok())
                        .filter(|day| (1..=31).contains(day)),
                );
            }
            item["issued"] = value!({"date-parts":[parts]});
        } else {
            item["issued"] = value!({"literal":date});
        }
    }
    let authors = array(&record["authors"])
        .filter_map(|author| {
            let name = author["name"].as_str()?;
            Some(if author["authtype"] == "CollectiveName" {
                value!({"literal": name})
            } else if let Some((family, given)) = name.rsplit_once(' ') {
                value!({"family": family, "given": given})
            } else {
                value!({"family": name})
            })
        })
        .collect::<Vec<_>>();
    if !authors.is_empty() {
        item["author"] = value!(authors);
    }
    if let Some(doi) = array(&record["articleids"])
        .find(|id| id["idtype"] == "doi")
        .and_then(|id| doi_value(&id["value"]))
    {
        item["DOI"] = value!(doi);
    }
    normalize_record(item, &id)
}

fn doi_record(http: &Http, doi: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://doi.org/")?;
    doi_path(&mut endpoint, doi)?;
    let response = http.get(&endpoint, CSL)?;
    let record = if response.status().is_redirection() {
        let next = location(&response, "location", &endpoint).ok_or_else(service)?;
        if !trusted_doi_redirect(&next) {
            return Err(service());
        }
        cancel.check()?;
        metadata(http, &next, CSL)?
    } else {
        metadata_response(response)?
    };
    normalize_record(record, doi)
}

fn trusted_doi_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some("api.crossref.org" | "data.crosscite.org" | "api.datacite.org")
        )
}

fn doi_path(url: &mut Url, doi: &str) -> Result<(), EngineError> {
    // Keep the registry/suffix separator, while encoding URL syntax inside the DOI.
    let mut path = url.path_segments_mut().map_err(|_| input())?;
    path.pop_if_empty().extend(doi.split('/'));
    Ok(())
}

fn metadata(http: &Http, endpoint: &Url, accept: &str) -> Result<Value, EngineError> {
    metadata_response(http.get(endpoint, accept)?)
}

fn metadata_response(response: ureq::http::Response<ureq::Body>) -> Result<Value, EngineError> {
    match response.status().as_u16() {
        200..=299 => json(response),
        404 => Err(not_found()),
        _ => Err(service()),
    }
}

fn normalize_record(record: Value, id: &str) -> Result<Value, EngineError> {
    let Value::Object(mut fields) = record else {
        return Err(service());
    };
    if let Some(kind) = fields.get_mut("type")
        && let Some(mapped) = match kind.as_str() {
            Some("journal-article") => Some("article-journal"),
            Some("book-chapter" | "book-part" | "book-section") => Some("chapter"),
            Some("proceedings-article") => Some("paper-conference"),
            Some("posted-content" | "preprint") => Some("article"),
            Some("dissertation") => Some("thesis"),
            Some("monograph" | "edited-book" | "reference-book" | "proceedings") => Some("book"),
            _ => None,
        }
    {
        *kind = value!(mapped);
    }
    for name in ["title", "container-title", "container-title-short", "publisher"] {
        if let Some(field) = fields.get_mut(name)
            && let Some(items) = field.as_array()
            && let Some(text) = items.iter().find_map(Value::as_str)
        {
            *field = value!(text);
        }
    }
    let mut record = serde_json::to_value(CitableFields::new(fields)).map_err(|_| service())?;
    if record["type"].as_str().is_none() || record["title"].as_str().is_none() {
        return Err(service());
    }
    record["id"] = Value::String(id.to_owned());
    Ok(record)
}

pub(crate) fn retraction(
    engine: &Engine,
    request: CheckOnlineRequest,
    cancel: &Cancellation,
) -> Answer<RetractionResult> {
    let http = engine.online_http(cancel)?;
    let (inputs, unresolved_citations) = inputs(engine, request.target, Kind::Doi, cancel)?;
    let mut checks = Vec::with_capacity(inputs.len());
    let mut rate_limited = false;
    for doi in inputs {
        cancel.check()?;
        let mut check = RetractionCheck {
            doi,
            status: RetractionStatus::CouldNotCheck,
            updates: Vec::new(),
        };
        if !rate_limited {
            match crossref(http, &check.doi) {
                Ok((status, updates)) => {
                    check.status = status;
                    check.updates = updates;
                }
                Err(Limited) => rate_limited = true,
            }
        }
        checks.push(check);
    }
    cancel.check()?;
    let text = lines(
        checks.iter().map(retraction_line),
        "No DOIs to check.",
        unresolved_citations,
    );
    let findings = checks
        .iter()
        .any(|check| check.status != RetractionStatus::NoUpdatesListed);
    answer(
        RetractionResult {
            checks,
            unresolved_citations,
        },
        text,
        findings || unresolved_citations > 0,
    )
}

struct Limited;

fn crossref(http: &Http, doi: &str) -> Result<(RetractionStatus, Vec<WorkUpdate>), Limited> {
    use RetractionStatus::*;
    let result = || {
        if public_doi(doi).is_none() {
            return Some((InvalidDoi, Vec::new()));
        }
        let mut endpoint = http.endpoint("https://api.crossref.org/works/").ok()?;
        doi_path(&mut endpoint, doi).ok()?;
        let Ok(response) = http.get(&endpoint, JSON) else {
            return Some((CouldNotCheck, Vec::new()));
        };
        match response.status().as_u16() {
            429 => return None,
            404 => return Some((NoCrossrefRecord, Vec::new())),
            _ => {}
        }
        let Some(message) = metadata_response(response)
            .ok()
            .and_then(|mut body| body.get_mut("message").map(Value::take))
            .filter(Value::is_object)
        else {
            return Some((CouldNotCheck, Vec::new()));
        };
        let mut updates = BTreeSet::new();
        for (field, is_notice) in [("updated-by", false), ("update-to", true)] {
            for update in array(&message[field]) {
                if let Some(kind) = update["type"].as_str().and_then(update_kind) {
                    let related_doi = ["/DOI", "/updated/DOI", "/doi"]
                        .into_iter()
                        .filter_map(|path| update.pointer(path).and_then(doi_value))
                        .find(|related| related != doi);
                    updates.insert(WorkUpdate {
                        kind,
                        is_notice,
                        related_doi,
                    });
                }
            }
        }
        for (field, kind, is_notice) in [
            ("is-retracted-by", UpdateKind::Retracted, false),
            ("is-retraction-of", UpdateKind::Retracted, true),
            ("is-corrected-by", UpdateKind::Corrected, false),
            ("is-correction-of", UpdateKind::Corrected, true),
            ("has-expression-of-concern", UpdateKind::Concern, false),
            ("is-expression-of-concern-for", UpdateKind::Concern, true),
        ] {
            for update in array(&message["relation"][field]) {
                updates.insert(WorkUpdate {
                    kind,
                    is_notice,
                    related_doi: doi_value(&update["id"]).filter(|related| related != doi),
                });
            }
        }
        let linked: BTreeSet<_> = updates
            .iter()
            .filter(|update| update.related_doi.is_some())
            .map(|update| (update.kind, update.is_notice))
            .collect();
        updates.retain(|update| update.related_doi.is_some() || !linked.contains(&(update.kind, update.is_notice)));
        Some((
            if updates.is_empty() {
                NoUpdatesListed
            } else {
                UpdatesListed
            },
            updates.into_iter().collect(),
        ))
    };
    // Transport errors are per-DOI findings. Only a 429 stops the batch.
    // Keep the status distinct from an absent record or an empty updates list.
    result().ok_or(Limited)
}

fn doi_value(value: &Value) -> Option<String> {
    public_doi(value.as_str()?)
}

fn array(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn update_kind(kind: &str) -> Option<UpdateKind> {
    let kind = kind.to_ascii_lowercase().replace([' ', '_'], "-");
    match kind.as_str() {
        "retraction" => Some(UpdateKind::Retracted),
        "partial-retraction" => Some(UpdateKind::PartiallyRetracted),
        "withdrawal" | "removal" => Some(UpdateKind::Withdrawn),
        "correction" | "erratum" | "corrigendum" | "clarification" | "addendum" => Some(UpdateKind::Corrected),
        "expression-of-concern" => Some(UpdateKind::Concern),
        "reinstatement" => Some(UpdateKind::Reinstated),
        _ => None,
    }
}

fn retraction_line(check: &RetractionCheck) -> String {
    let status = match check.status {
        RetractionStatus::NoUpdatesListed => "No updates listed by Crossref",
        RetractionStatus::NoCrossrefRecord => "No Crossref record",
        RetractionStatus::CouldNotCheck => "Could not check with Crossref",
        RetractionStatus::InvalidDoi => "Invalid DOI",
        RetractionStatus::UpdatesListed => {
            let updates = check
                .updates
                .iter()
                .map(|update| {
                    let action = match (update.kind, update.is_notice) {
                        (UpdateKind::Retracted, false) => "Retracted",
                        (UpdateKind::PartiallyRetracted, false) => "Partially retracted",
                        (UpdateKind::Withdrawn, false) => "Withdrawn or removed",
                        (UpdateKind::Corrected, false) => "Corrected",
                        (UpdateKind::Concern, false) => "Expression of concern",
                        (UpdateKind::Reinstated, false) => "Reinstated",
                        (UpdateKind::Retracted, true) => "Retraction notice",
                        (UpdateKind::PartiallyRetracted, true) => "Partial retraction notice",
                        (UpdateKind::Withdrawn, true) => "Withdrawal or removal notice",
                        (UpdateKind::Corrected, true) => "Correction notice",
                        (UpdateKind::Concern, true) => "Expression of concern about another work",
                        (UpdateKind::Reinstated, true) => "Reinstatement notice",
                    };
                    update
                        .related_doi
                        .as_ref()
                        .map_or_else(|| action.to_owned(), |doi| format!("{action} ({doi})"))
                })
                .collect::<Vec<_>>()
                .join(", ");
            return format!("{} — {updates}", check.doi);
        }
    };
    format!("{} — {status}", check.doi)
}

pub(crate) fn dead_link(engine: &Engine, request: CheckOnlineRequest, cancel: &Cancellation) -> Answer<LinkResult> {
    let http = engine.online_http(cancel)?;
    let (inputs, unresolved_citations) = inputs(engine, request.target, Kind::Url, cancel)?;
    let mut checks = Vec::with_capacity(inputs.len());
    // One link per worker and at most four workers. Join in input order.
    for group in inputs.chunks(4) {
        cancel.check()?;
        std::thread::scope(|scope| {
            let workers = group
                .iter()
                .map(|input| scope.spawn(move || check_link(http, input, cancel)))
                .collect::<Vec<_>>();
            for worker in workers {
                checks.push(worker.join().map_err(|_| EngineError::new(ErrorCode::Internal))?);
            }
            Ok::<_, EngineError>(())
        })?;
    }
    cancel.check()?;
    let text = lines(checks.iter().map(link_line), "No links to check.", unresolved_citations);
    let findings = checks
        .iter()
        .any(|check| !matches!(check.status, LinkStatus::Alive | LinkStatus::Redirected));
    answer(
        LinkResult {
            checks,
            unresolved_citations,
        },
        text,
        findings || unresolved_citations > 0,
    )
}

fn check_link(http: &Http, value: &str, cancel: &Cancellation) -> LinkCheck {
    use LinkStatus::*;
    let mut check = LinkCheck {
        url: value.to_owned(),
        status: InvalidUrl,
        final_url: None,
        http_status: None,
    };
    let Ok(mut current) = http.link(value) else {
        return check;
    };
    check.url = current.to_string();
    check.status = CouldNotCheck;
    let deadline = Instant::now() + Duration::from_secs(12);
    let probe = |current: &Url, get| {
        cancel.check()?;
        let remaining = deadline.checked_duration_since(Instant::now()).ok_or_else(service)?;
        http.probe(current, get, remaining)
    };
    for hop in 0..=http::REDIRECTS {
        let Ok(mut response) = probe(&current, false) else {
            break;
        };
        if matches!(response.status().as_u16(), 403 | 405 | 501) {
            // Some hosts accept GET only. Read the response headers, never its content.
            let Ok(get) = probe(&current, true) else { break };
            response = get;
        }
        let status = response.status().as_u16();
        check.http_status = Some(status);
        match status {
            200..=299 => {
                check.status = if hop == 0 { Alive } else { Redirected };
                check.final_url = (hop != 0).then(|| current.to_string());
                return check;
            }
            301 | 302 | 303 | 307 | 308 if hop < http::REDIRECTS => {
                let Some(next) = location(&response, "location", &current).and_then(|url| http.link(url.as_str()).ok())
                else {
                    break;
                };
                current = next;
            }
            404 | 410 => {
                check.status = Dead;
                check.final_url = (hop != 0).then(|| current.to_string());
                return check;
            }
            _ => break,
        }
    }
    check
}

fn link_line(check: &LinkCheck) -> String {
    let label = match check.status {
        LinkStatus::Alive => "Alive",
        LinkStatus::Redirected => "Redirected",
        LinkStatus::Dead => "Dead",
        LinkStatus::CouldNotCheck => "Could not check",
        LinkStatus::InvalidUrl => "Invalid or nonpublic link",
    };
    let final_url = check
        .final_url
        .as_ref()
        .map_or_else(String::new, |url| format!(" → {url}"));
    let status = check
        .http_status
        .map_or_else(String::new, |code| format!(" (HTTP {code})"));
    format!("{} — {label}{final_url}{status}", check.url)
}

pub(crate) fn archive(engine: &Engine, request: ArchiveRequest, cancel: &Cancellation) -> Answer<ArchiveResult> {
    let http = engine.online_http(cancel)?;
    let url = http.link(&request.url)?;
    let mut available = http.endpoint("https://archive.org/wayback/available")?;
    available.query_pairs_mut().append_pair("url", url.as_str());
    let available = metadata(http, &available, JSON)?;
    let snapshots = available["archived_snapshots"].as_object().ok_or_else(service)?;
    if let Some(found) = snapshots.get("closest").filter(|found| found["available"] == true) {
        let snapshot = found["url"].as_str().and_then(snapshot_url).ok_or_else(service)?;
        return archive_result(ArchiveStatus::Existing, Some(snapshot));
    }
    if !request.save {
        return archive_result(ArchiveStatus::NoSnapshot, None);
    }
    cancel.check()?;
    let save = http.endpoint("https://web.archive.org/save/")?;
    let target = Url::parse(&format!("{save}{url}")).map_err(|_| input())?;
    let response = http.get(&target, "*/*")?;
    let snapshot = ["content-location", "location"]
        .into_iter()
        .find_map(|name| location(&response, name, &save).and_then(|url| snapshot_url(url.as_str())));
    match (response.status().as_u16(), snapshot) {
        (200..=299 | 301 | 302 | 303 | 307 | 308, Some(snapshot)) => {
            archive_result(ArchiveStatus::Saved, Some(snapshot))
        }
        (202, None) => archive_result(ArchiveStatus::Requested, None),
        _ => Err(service()),
    }
}

fn snapshot_url(value: &str) -> Option<String> {
    let mut url = http::link(value).ok()?;
    if url.host_str() != Some("web.archive.org") || url.port().is_some() {
        return None;
    }
    let (timestamp, target) = url.path().strip_prefix("/web/")?.split_once('/')?;
    if timestamp.len() != 14 || !timestamp.bytes().all(|byte| byte.is_ascii_digit()) || target.is_empty() {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.into())
}

fn archive_result(status: ArchiveStatus, snapshot_url: Option<String>) -> Answer<ArchiveResult> {
    let text = snapshot_url.clone().unwrap_or_else(|| match status {
        ArchiveStatus::Requested => "Wayback accepted the request. A snapshot URL is not available yet.".into(),
        _ => "No snapshot found in Wayback.".into(),
    });
    answer(
        ArchiveResult { status, snapshot_url },
        text,
        matches!(status, ArchiveStatus::NoSnapshot | ArchiveStatus::Requested),
    )
}

#[derive(Clone, Copy)]
enum Kind {
    Doi,
    Url,
}

fn inputs(
    engine: &Engine,
    target: CheckScope,
    kind: Kind,
    cancel: &Cancellation,
) -> Result<(Vec<String>, usize), EngineError> {
    let mut values = BTreeSet::new();
    let mut unresolved = 0;
    let mut library = None;
    let mut cited = None;
    let snapshot = match target {
        CheckScope::One { value } => {
            return match kind {
                Kind::Doi => public_doi(&value).map(|doi| (vec![doi], 0)).ok_or_else(input),
                Kind::Url => Ok((vec![http::link(&value)?.into()], 0)),
            };
        }
        CheckScope::Library { library: selected } => {
            if engine
                .libraries()?
                .libraries
                .iter()
                .all(|info| selected.as_ref().is_some_and(|id| *id != info.id))
            {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen));
            }
            library = selected;
            engine.snapshot()?
        }
        CheckScope::Manuscript { document } => {
            let document = engine.online_manuscript(&document, cancel)?;
            cited = document.items;
            unresolved = document.unresolved;
            match kind {
                Kind::Doi => values.extend(document.links.dois),
                Kind::Url => values.extend(document.links.urls.iter().filter_map(|value| public_link(value))),
            }
            document.snapshot
        }
    };
    for item in snapshot.objects() {
        cancel.check()?;
        if let LibraryObject::Record(record) = &item.object
            && library.as_ref().is_none_or(|id| *id == record.id.library)
            && cited.as_ref().is_none_or(|items| items.contains(&record.id))
        {
            match kind {
                Kind::Doi => {
                    for field in ["DOI", "URL"] {
                        values.extend(record.csl.get(field).and_then(doi_value));
                    }
                    values.extend(record.identifiers.iter().filter_map(|identifier| match identifier {
                        Identifier::Doi(doi) => public_doi(doi),
                        _ => None,
                    }));
                }
                Kind::Url => {
                    if let Some(value) = record.csl.get("URL").and_then(Value::as_str) {
                        // Keep only valid URLs and normalize them before deduplication.
                        values.extend(http::link(value).ok().map(String::from));
                    }
                }
            }
        }
    }
    Ok((values.into_iter().collect(), unresolved))
}

pub(crate) fn public_link(value: &str) -> Option<String> {
    http::link(value).ok().map(String::from)
}

fn lines(lines: impl Iterator<Item = String>, empty: &str, unresolved: usize) -> String {
    let mut text = lines.collect::<Vec<_>>().join("\n");
    if text.is_empty() {
        text.push_str(empty);
    }
    if unresolved > 0 {
        text.push_str(&format!(
            "\nCould not resolve {unresolved} cited reference(s) from the open libraries."
        ));
    }
    text
}

#[cfg(test)]
mod tests;

//! Explicit, opt-in requests. Resolving a batch is local. Only its DOI or URL
//! strings reach the transport, and a lookup stays in memory until separately added.
mod download;
pub(crate) mod gist;
pub(crate) mod http;
mod integrate;
mod legal;
mod lookup_input;
mod providers;
mod review;
mod software;
pub(crate) mod status;
mod web;
mod wikidata;
pub(crate) mod zenodo;

use crate::request::RecordsRequest;
use crate::{Cancellation, DispatchResult, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{
    CitationForm, EngineError, ErrorCode, ErrorReason, ExitCode, ItemRef, LibraryId, LibraryObject, OutputSpec,
    Snapshot,
};
use ibis_core::identifier::{arxiv_from_doi, public_doi};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

pub(crate) use download::pdf as download_pdf;
use http::{Http, json, location};
pub use integrate::{AddRequest, AddUndo, Added, AdditionPreview, Destination, UndoRequest, Undone};
pub(crate) use integrate::{add, undo, zotero_item};
pub(crate) use legal::identity as legal_identity;
pub(crate) use lookup_input::accepts_text;
pub(crate) use lookup_input::local_pdf_reference;
pub(crate) use providers::search_works;
pub use review::{
    IdentifierIssue, IdentifierProblem, OpenAccessCheck, OpenAccessResult, OpenAccessStatus, SuggestedChange,
    Suggestions, fixes,
};
pub(crate) use review::{identifiers, names, open_access, open_access_checks, unpaywall_ready};

const CSL: &str = "application/vnd.citationstyles.csl+json";
const JSON: &str = "application/json";

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookupRequest {
    /// Ask OpenAlex for the first five related works. Requires an exact OpenAlex work ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<Relation>,
    /// Identifier, software package (`pypi:NAME`, `cran:NAME`, `npm:NAME`, `github:OWNER/REPO`, a Zenodo record
    /// or a `CITATION.cff` path), Wikidata QID, public URL, legal citation, pasted reference, title or search text.
    /// Use either this or a PDF.
    #[serde(default)]
    pub identifier: String,
    /// Read this local PDF before looking up an identifier.
    pub pdf: Option<PathBuf>,
    /// CSL style ID. Defaults to APA.
    pub style: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookupResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedWorks>,
    /// The id a citation of this lookup names, with `record` beside it.
    pub id: ItemRef,
    pub record: Value,
    pub citation: String,
    /// A freely available PDF link reported by OpenAlex.
    pub open_pdf: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Relation {
    References,
    CitedBy,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct RelatedWorks {
    pub source: OnlineService,
    pub work: String,
    pub direction: Relation,
    /// Review candidates only. No automatic addition or replacement.
    pub records: Vec<Value>,
}

pub(crate) fn lookup_library() -> LibraryId {
    LibraryId::digest(b"picker online lookup")
}

/// Materialize a looked-up record for a citation without publishing a library.
pub(crate) fn lookup_snapshot(record: &Value) -> Result<Arc<Snapshot>, EngineError> {
    let read = ibis_sources::request_records(&lookup_library(), std::slice::from_ref(record)).map_err(|_| input())?;
    let [record] = read.records.try_into().map_err(|_| input())?;
    Snapshot::new(vec![LibraryObject::Record(record)])
        .map(Arc::new)
        .map_err(|_| input())
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "kebab-case", deny_unknown_fields)]
pub enum CheckScope {
    One {
        value: String,
    },
    Library {
        library: Option<LibraryId>,
    },
    Manuscript {
        document: PathBuf,
    },
    /// A `.bib` or other library file, read without opening it.
    Bib {
        path: PathBuf,
    },
}

/// A `.bib` file's records, read once without opening it.
fn bib_snapshot(path: &std::path::Path) -> Result<Snapshot, EngineError> {
    let (path, text) = integrate::bibliography(path)?;
    let loaded = ibis_sources::load_text(ibis_sources::library_id(&path), "reference.bib", &text)
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::OnlineBib))?;
    Ok(loaded.snapshot)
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
    /// The day Wayback captured the snapshot, as YYYY-MM-DD.
    pub snapshot_date: Option<String>,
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

impl RetractionStatus {
    /// The status a kept check's updates stand for.
    pub(crate) fn listed(updates: &[WorkUpdate]) -> Self {
        if updates.is_empty() {
            Self::NoUpdatesListed
        } else {
            Self::UpdatesListed
        }
    }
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

/// What Unpaywall says about a DOI's free copies.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct OpenAccess {
    pub is_oa: bool,
    /// Unpaywall's `oa_status`: gold, green, hybrid, bronze or closed.
    pub status: Option<String>,
    /// The best free copy's page and PDF.
    pub url: Option<String>,
    pub pdf_url: Option<String>,
    pub license: Option<String>,
    /// submittedVersion, acceptedVersion or publishedVersion.
    pub version: Option<String>,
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
    /// For a dead link, Wayback's closest snapshot and the day it was
    /// captured, when Wayback is switched on and has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_date: Option<String>,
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

/// No server could be reached at all: the computer is probably offline.
pub(crate) fn offline() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineOffline)
}

/// The service asked Ibis to slow down.
fn limited() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineLimited)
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

pub(crate) fn lookup(engine: &Engine, request: LookupRequest, cancel: &Cancellation) -> Answer<LookupResult> {
    // A pasted reference or a CITATION.cff file is read here, with no request.
    if !lookup_input::local(&request) {
        engine.check_online_actions(cancel)?;
    }
    let related = request
        .related
        .map(|direction| {
            let digits = providers::openalex_id(request.identifier.trim()).ok_or_else(input)?;
            Ok::<_, EngineError>((direction, digits))
        })
        .transpose()?;
    let (record, open_pdf) = lookup_input::record(engine, &request, cancel)?;
    let mut result = preview_lookup(engine, record, open_pdf, request.style, cancel)?;
    if let Some((direction, digits)) = related {
        result.related = Some(providers::related(&engine.online_http(cancel)?, digits, direction)?);
        cancel.check()?;
    }
    let text = result.citation.clone();
    answer(result, text, false)
}

pub(crate) fn preview_lookup(
    engine: &Engine,
    record: Value,
    open_pdf: Option<String>,
    style: Option<String>,
    cancel: &Cancellation,
) -> Result<LookupResult, EngineError> {
    let style = style.unwrap_or_else(|| "apa".into());
    let form = ibis_csl::reference_form(&style).unwrap_or(CitationForm::BibliographyOnly);
    let citation = engine.cite_records(
        &RecordsRequest {
            strict: false,
            records: vec![record.clone()],
            output: OutputSpec::Csl { style },
            form,
            output_locale: None,
            items: None,
        },
        cancel,
    )?;
    let text = citation.copy_content(1).ok_or_else(service)?.text.to_owned();
    let snapshot = lookup_snapshot(&record)?;
    let [object] = snapshot.objects() else {
        return Err(input());
    };
    let LibraryObject::Record(found) = &object.object else {
        return Err(input());
    };
    Ok(LookupResult {
        related: None,
        id: found.id.clone(),
        record,
        citation: text,
        open_pdf,
    })
}

/// Resolve one identifier to its record, the same way a lookup does.
pub(crate) fn lookup_record(
    engine: &Engine,
    identifier: &ibis_core::identifier::Identifier,
    cancel: &Cancellation,
) -> Result<Value, EngineError> {
    let record = lookup_input::identified(engine, identifier.clone(), cancel)?;
    cancel.check()?;
    Ok(record)
}

fn isbn_record(http: &Http, isbn: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.crossref.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("filter", &format!("isbn:{isbn}"))
        .append_pair("rows", "20");
    let result = metadata(http, &endpoint, JSON)?;
    let mut matches = array(&result["message"]["items"]).filter(|record| {
        matches!(
            record["type"].as_str(),
            Some("book" | "monograph" | "edited-book" | "reference-book")
        ) && array(&record["ISBN"]).filter_map(Value::as_str).any(|id| {
            ibis_core::identifier::parse_query(id)
                .is_some_and(|identifier| identifier.kind == "isbn" && identifier.value == isbn)
        })
    });
    let mut record = matches.next().ok_or_else(not_found)?.clone();
    if matches.next().is_some() {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
    }
    record["ISBN"] = value!(isbn);
    normalize_record(record, &format!("isbn:{isbn}"))
}

fn pubmed_record(http: &Http, pmid: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.ncbi.nlm.nih.gov/lit/ctxp/v1/pubmed/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("id", pmid)
        .append_pair("format", "csl");
    let id = format!("pmid:{pmid}");
    // NCBI answers 406 to a bare `application/json`; it needs a wildcard too.
    if let Ok(response) = http.get(&endpoint, "application/json, */*;q=0.1") {
        // Both interfaces belong to NCBI. Don't try the other one to work around a limit.
        if response.status().as_u16() == 429 {
            return Err(limited());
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
            } else {
                summary_name(name)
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

/// A PubMed summary name, "Family Initials" with an optional suffix such as
/// "de Azevedo WF Jr".
fn summary_name(name: &str) -> Value {
    let (rest, suffix) = match name.rsplit_once(' ') {
        Some((rest, last)) if matches!(last, "Jr" | "Sr" | "2nd" | "3rd" | "4th" | "II" | "III" | "IV") => {
            (rest, Some(last))
        }
        _ => (name, None),
    };
    let mut person = match rest.rsplit_once(' ') {
        Some((family, given)) => value!({"family": family, "given": given}),
        None => value!({"family": rest}),
    };
    if let Some(suffix) = suffix {
        person["suffix"] = value!(suffix);
    }
    person
}

fn doi_record(http: &Http, doi: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://doi.org/")?;
    doi_path(&mut endpoint, doi)?;
    let response = http.get(&endpoint, CSL)?;
    let mut record = if response.status().is_redirection() {
        let next = location(&response, "location", &endpoint).ok_or_else(service)?;
        if !trusted_doi_redirect(&next) {
            return Err(service());
        }
        cancel.check()?;
        metadata(http, &next, CSL)?
    } else {
        metadata_response(response)?
    };
    if record.is_object() {
        // The registry's DOI wins only when it names another work, as an
        // alias does; otherwise the DOI keeps the case it was asked in.
        let returned = record["DOI"].as_str().and_then(public_doi);
        if returned.is_none_or(|returned| Some(returned) == public_doi(doi)) {
            record["DOI"] = value!(doi);
        }
    }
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
        429 => Err(limited()),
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
    if let Some(arxiv) = arxiv_from_doi(id) {
        fields.insert("type".into(), value!("article"));
        fields.insert("number".into(), value!(format!("arXiv:{arxiv}")));
        fields.insert("publisher".into(), value!("arXiv"));
        fields.insert("DOI".into(), value!(id));
    }
    let fields = CitableFields::new(fields);
    let mut record = serde_json::to_value(&fields).map_err(|_| service())?;
    if record["type"].as_str().is_none()
        || record["title"].as_str().is_none() && !ibis_core::citation::has_legal_details(&fields)
    {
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
    let settings = engine.online_permission(cancel)?;
    let http = &engine.online_http(cancel)?;
    http.require(OnlineService::Crossref)?;
    let (inputs, unresolved_citations) = inputs(engine, request.target, Kind::Doi, cancel)?;
    let checks = retraction_checks(http, inputs, cancel)?;
    remember_retractions(settings, &checks);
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

pub(crate) fn retraction_checks(
    http: &Http,
    inputs: Vec<String>,
    cancel: &Cancellation,
) -> Result<Vec<RetractionCheck>, EngineError> {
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
    Ok(checks)
}

/// Keep Crossref's answers so search can flag the works until they expire.
pub(crate) fn remember_retractions(settings: &std::path::Path, checks: &[RetractionCheck]) {
    let answered: Vec<_> = checks
        .iter()
        .filter(|check| {
            matches!(
                check.status,
                RetractionStatus::UpdatesListed
                    | RetractionStatus::NoUpdatesListed
                    | RetractionStatus::NoCrossrefRecord
            )
        })
        .collect();
    if answered.is_empty() {
        return;
    }
    let checked = status::now();
    status::update(settings, |kept| {
        for check in answered {
            let entry = kept.dois.entry(check.doi.to_lowercase()).or_default();
            entry.retraction_checked = Some(checked);
            entry.retraction = Some(check.status);
            entry.updates.clone_from(&check.updates);
        }
    });
}

/// Ask Crossref about a newly added work's DOI when Crossref is switched on,
/// keep the answer, and return a line to show when it lists updates.
pub(crate) fn check_added(settings: &std::path::Path, http: &Http, doi: &str, cancel: &Cancellation) -> Option<String> {
    if !http.allows(OnlineService::Crossref) {
        return None;
    }
    let checks = retraction_checks(http, vec![doi.to_owned()], cancel).ok()?;
    remember_retractions(settings, &checks);
    checks
        .first()
        .filter(|check| check.status == RetractionStatus::UpdatesListed)
        .map(retraction_line)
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
    let word =
        |id: &str, args: &[(&str, &str)]| crate::catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned());
    let id = match check.status {
        RetractionStatus::NoUpdatesListed => "online-doi-no-updates",
        RetractionStatus::NoCrossrefRecord => "online-doi-not-found",
        RetractionStatus::CouldNotCheck => "online-doi-unavailable",
        RetractionStatus::InvalidDoi => "online-doi-invalid",
        RetractionStatus::UpdatesListed => "online-doi-updates",
    };
    let updates = check
        .updates
        .iter()
        .map(|update| {
            let kind = word(update_word(update.kind), &[]);
            let kind = if update.is_notice {
                word("online-update-notice", &[("update", &kind)])
            } else {
                kind
            };
            update.related_doi.as_ref().map_or(kind.clone(), |doi| {
                word("online-update-related", &[("update", &kind), ("doi", doi)])
            })
        })
        .collect::<Vec<_>>()
        .join(", ");
    word(id, &[("doi", &check.doi), ("updates", &updates)])
}

/// The word for an update, shared by every place that names one.
pub fn update_word(kind: UpdateKind) -> &'static str {
    match kind {
        UpdateKind::Retracted => "home-update-retracted",
        UpdateKind::PartiallyRetracted => "home-update-partial",
        UpdateKind::Withdrawn => "home-update-withdrawn",
        UpdateKind::Corrected => "home-update-corrected",
        UpdateKind::Concern => "home-update-concern",
        UpdateKind::Reinstated => "home-update-reinstated",
    }
}

pub(crate) fn dead_link(engine: &Engine, request: CheckOnlineRequest, cancel: &Cancellation) -> Answer<LinkResult> {
    let http = &engine.online_http(cancel)?;
    http.require(OnlineService::Websites)?;
    let settings = engine.online_permission(cancel)?;
    let (inputs, unresolved_citations) = inputs(engine, request.target, Kind::Url, cancel)?;
    let mut checks = link_checks(http, &inputs, cancel)?;
    if http.allows(OnlineService::Wayback) {
        for check in checks.iter_mut().filter(|check| check.status == LinkStatus::Dead) {
            cancel.check()?;
            if let Ok(url) = http.link(&check.url)
                && let Ok(Some(snapshot)) = wayback(http, &url)
            {
                check.snapshot_date = snapshot_date(&snapshot);
                check.snapshot_url = Some(snapshot);
            }
        }
    }
    remember_links(settings, &checks);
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

fn link_checks(http: &Http, inputs: &[String], cancel: &Cancellation) -> Result<Vec<LinkCheck>, EngineError> {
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
    Ok(checks)
}

fn check_link(http: &Http, value: &str, cancel: &Cancellation) -> LinkCheck {
    use LinkStatus::*;
    let mut check = LinkCheck {
        url: value.to_owned(),
        status: InvalidUrl,
        final_url: None,
        http_status: None,
        snapshot_url: None,
        snapshot_date: None,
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
    let snapshot = check.snapshot_url.as_ref().map_or_else(String::new, |url| {
        let date = check.snapshot_date.as_deref().unwrap_or_default();
        format!("\n  Wayback snapshot {date}: {url}")
    });
    format!("{} — {label}{final_url}{status}{snapshot}", check.url)
}

/// Keep what link checks found so search and packs can show it offline.
fn remember_links(settings: &std::path::Path, checks: &[LinkCheck]) {
    let checked = status::now();
    let found: Vec<_> = checks
        .iter()
        .filter(|check| {
            matches!(
                check.status,
                LinkStatus::Alive | LinkStatus::Redirected | LinkStatus::Dead
            )
        })
        .collect();
    if found.is_empty() {
        return;
    }
    status::update(settings, |kept| {
        for check in found {
            let entry = kept.links.entry(check.url.clone()).or_default();
            entry.checked = Some(checked);
            entry.status = Some(check.status);
            if check.snapshot_url.is_some() {
                entry.snapshot_url.clone_from(&check.snapshot_url);
                entry.snapshot_date.clone_from(&check.snapshot_date);
            }
        }
    });
}

/// Wayback's closest snapshot of `url`, if it has one.
fn wayback(http: &Http, url: &Url) -> Result<Option<String>, EngineError> {
    let mut available = http.endpoint("https://archive.org/wayback/available")?;
    available.query_pairs_mut().append_pair("url", url.as_str());
    let available = metadata(http, &available, JSON)?;
    let snapshots = available["archived_snapshots"].as_object().ok_or_else(service)?;
    snapshots
        .get("closest")
        .filter(|found| found["available"] == true)
        .map(|found| found["url"].as_str().and_then(snapshot_url).ok_or_else(service))
        .transpose()
}

/// The capture day of a Wayback snapshot URL, as YYYY-MM-DD.
fn snapshot_date(snapshot: &str) -> Option<String> {
    let stamp = snapshot.split("/web/").nth(1)?.get(..8)?;
    stamp
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| format!("{}-{}-{}", &stamp[..4], &stamp[4..6], &stamp[6..8]))
}

pub(crate) fn archive(engine: &Engine, request: ArchiveRequest, cancel: &Cancellation) -> Answer<ArchiveResult> {
    let http = &engine.online_http(cancel)?;
    http.require(OnlineService::Wayback)?;
    let settings = engine.online_permission(cancel)?;
    let url = http.link(&request.url)?;
    if let Some(snapshot) = wayback(http, &url)? {
        return archive_result(settings, &url, ArchiveStatus::Existing, Some(snapshot));
    }
    if !request.save {
        return archive_result(settings, &url, ArchiveStatus::NoSnapshot, None);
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
            archive_result(settings, &url, ArchiveStatus::Saved, Some(snapshot))
        }
        (202, None) => archive_result(settings, &url, ArchiveStatus::Requested, None),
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

fn archive_result(
    settings: &std::path::Path,
    url: &Url,
    status: ArchiveStatus,
    snapshot_url: Option<String>,
) -> Answer<ArchiveResult> {
    let snapshot_date = snapshot_url.as_deref().and_then(snapshot_date);
    if let Some(snapshot) = &snapshot_url {
        status::update(settings, |kept| {
            let entry = kept.links.entry(url.to_string()).or_default();
            entry.snapshot_url = Some(snapshot.clone());
            entry.snapshot_date.clone_from(&snapshot_date);
        });
    }
    let text = snapshot_url.as_ref().map_or_else(
        || match status {
            ArchiveStatus::Requested => "Wayback accepted the request. A snapshot URL is not available yet.".into(),
            _ => "No snapshot found in Wayback.".into(),
        },
        |snapshot| format!("{snapshot} ({})", snapshot_date.as_deref().unwrap_or_default()),
    );
    answer(
        ArchiveResult {
            status,
            snapshot_url,
            snapshot_date,
        },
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
    match target {
        CheckScope::One { value } => match kind {
            Kind::Doi => public_doi(&value).map(|doi| (vec![doi], 0)).ok_or_else(input),
            Kind::Url => Ok((vec![http::link(&value)?.into()], 0)),
        },
        CheckScope::Library { library: selected } => {
            if engine
                .libraries()?
                .libraries
                .iter()
                .all(|info| selected.as_ref().is_some_and(|id| *id != info.id))
            {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen));
            }
            let snapshot = engine.snapshot()?;
            Ok((
                record_inputs(&snapshot, selected.as_ref(), None, kind, BTreeSet::new(), cancel)?,
                0,
            ))
        }
        CheckScope::Manuscript { document } => {
            let document = engine.online_manuscript(&document, cancel)?;
            Ok((manuscript_inputs(&document, kind, cancel)?, document.unresolved))
        }
        CheckScope::Bib { path } => Ok((
            record_inputs(&bib_snapshot(&path)?, None, None, kind, BTreeSet::new(), cancel)?,
            0,
        )),
    }
}

pub(crate) fn check_document_links(
    engine: &Engine,
    document: &crate::OnlineDocument,
    cancel: &Cancellation,
) -> Result<(Vec<LinkCheck>, Vec<RetractionCheck>), EngineError> {
    // Each check runs only while its service is switched on.
    let settings = engine.online_permission(cancel)?;
    let http = &engine.online_http(cancel)?;
    let links = if http.allows(OnlineService::Websites) {
        link_checks(http, &manuscript_inputs(document, Kind::Url, cancel)?, cancel)?
    } else {
        Vec::new()
    };
    let dois = if http.allows(OnlineService::Crossref) {
        retraction_checks(http, manuscript_inputs(document, Kind::Doi, cancel)?, cancel)?
    } else {
        Vec::new()
    };
    remember_retractions(settings, &dois);
    remember_links(settings, &links);
    Ok((links, dois))
}

fn manuscript_inputs(
    document: &crate::OnlineDocument,
    kind: Kind,
    cancel: &Cancellation,
) -> Result<Vec<String>, EngineError> {
    let values = match kind {
        Kind::Doi => document.links.dois.clone(),
        Kind::Url => document
            .links
            .urls
            .iter()
            .filter_map(|value| public_link(value))
            .collect(),
    };
    record_inputs(&document.snapshot, None, document.items.as_ref(), kind, values, cancel)
}

fn record_inputs(
    snapshot: &ibis_core::contract::Snapshot,
    library: Option<&ibis_core::contract::LibraryId>,
    cited: Option<&BTreeSet<ItemRef>>,
    kind: Kind,
    mut values: BTreeSet<String>,
    cancel: &Cancellation,
) -> Result<Vec<String>, EngineError> {
    for item in snapshot.objects() {
        cancel.check()?;
        if let LibraryObject::Record(record) = &item.object
            && library.is_none_or(|id| *id == record.id.library)
            && cited.is_none_or(|items| items.contains(&record.id))
        {
            match kind {
                Kind::Doi => {
                    for field in ["DOI", "URL"] {
                        values.extend(record.csl.get(field).and_then(doi_value));
                    }
                    values.extend(
                        record
                            .identifiers
                            .iter()
                            .filter(|identifier| identifier.kind == "doi")
                            .filter_map(|identifier| public_doi(&identifier.value)),
                    );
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
    Ok(values.into_iter().collect())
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

//! Explicit, opt-in requests. Resolving a batch is local. Only its DOI or URL
//! strings reach the transport, and a lookup stays in memory until separately added.
pub(crate) mod cases;
pub mod catalogue_search;
mod download;
pub(crate) mod find;
pub(crate) mod grant;
pub(crate) mod http;
mod integrate;
mod later_citations;
pub(crate) mod legal;
pub(crate) mod lookup_input;
mod medical;
mod place;
mod providers;
mod review;
pub(crate) mod shared_bib;
mod software;
pub(crate) mod status;
pub(crate) mod university;

include!(concat!(env!("OUT_DIR"), "/catalogues.rs"));

use crate::request::RecordsRequest;
use crate::service::verification::RelatedDirection;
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
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

pub(crate) use download::pdf as download_pdf;
#[allow(unused_imports, reason = "an ability may be removed")]
pub(crate) use download::snapshot as snapshot_pdf;
pub use grant::GrantMatch;
use http::{Http, location};
pub use ibis_core::contract::picker::CopyLink;
pub use integrate::{AddRequest, Added, AdditionPreview, Destination, UndoRequest, Undone};
pub(crate) use integrate::{add, add_checked, undo, zotero_item};
pub use later_citations::LaterCitation;
pub(crate) use legal::identity as legal_identity;
pub(crate) use lookup_input::{Disclosure, accepts_text, outgoing, say_sent, shows_first};
pub(crate) use lookup_input::{local_pdf_reference, pdf_draft, pdf_identifier};
#[allow(unused_imports, reason = "abilities stand on it, and any of them can go")]
pub(crate) use lookup_openalex::overlap;
#[allow(unused_imports, reason = "an ability may be removed")]
pub(crate) use lookup_unpaywall::check as check_unpaywall;
#[allow(unused_imports, reason = "an ability may be removed")]
pub(crate) use lookup_wayback::{Publication, closest, publish};
pub(crate) use place::may_leave;
pub(crate) use providers::person;
pub(crate) use providers::search_works;
pub use review::{
    IdentifierIssue, IdentifierProblem, OpenAccessCheck, OpenAccessResult, OpenAccessStatus, SuggestedChange,
    Suggestions, fixes,
};
pub(crate) use review::{identifiers, names, open_access, open_access_checks, unpaywall_ready};
pub use university::CopyOptions;

/// Today where the person is.
pub(crate) fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date()
}

/// The filename supplies the stable ID. Named software is requested
/// explicitly. Every other catalogue has its own Settings switch.
struct Catalogue {
    id: &'static str,
    hosts: &'static [&'static str],
    access: Access,
}

type SearchWorks = fn(&Http, &str) -> Result<Vec<Value>, EngineError>;

enum Access {
    Service(OnlineService),
    Search(OnlineService, SearchWorks),
    Software {
        parse: fn(&str) -> Option<String>,
        read: fn(&Http, &str) -> Result<Value, EngineError>,
    },
}

impl Catalogue {
    fn switch(&self) -> Option<OnlineService> {
        match self.access {
            Access::Service(service) | Access::Search(service, _) => Some(service),
            Access::Software { .. } => None,
        }
    }

    const fn service(id: &'static str, service: OnlineService, hosts: &'static [&'static str]) -> Self {
        Self {
            id,
            hosts,
            access: Access::Service(service),
        }
    }
}

fn catalogues() -> impl Iterator<Item = &'static Catalogue> {
    CATALOGUES.iter().copied().chain(catalogue_search::OWNERS)
}

/// Present switches in the contract's order, independent of file order.
pub(crate) fn services() -> impl Iterator<Item = (OnlineService, &'static str)> {
    let mut services: Vec<_> = catalogues()
        .filter_map(|source| Some((source.switch()?, source.id)))
        .filter(|&(service, _)| crate::resting::service_offered(service))
        .collect();
    services.sort_unstable();
    services.into_iter()
}

const CSL: &str = "application/vnd.citationstyles.csl+json";
const JSON: &str = "application/json";

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookupRequest {
    /// Ask OpenAlex for the first five related works. Requires an exact OpenAlex work ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedDirection>,
    /// Identifier, software package (`pypi:NAME`, `cran:NAME`, `npm:NAME`, `github:OWNER/REPO` or a Zenodo
    /// record), Wikidata QID, public URL, legal citation, pasted reference, title or search text.
    /// `grant:NUMBER` finds works by award number. Add `funder:10.13039/ID` to require the same funder.
    /// Never a file: a file goes in a field of its own, which AI apps do not have.
    #[serde(default)]
    pub identifier: String,
    /// Read this local PDF before looking up an identifier.
    pub pdf: Option<PathBuf>,
    /// Read this local `CITATION.cff` file. Nothing is looked up online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cff: Option<PathBuf>,
    /// CSL style ID. Defaults to APA.
    pub style: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookupResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<LookupRelatedWorks>,
    /// The work an identifier or a whole reference named. Absent beside `choices`:
    /// none of those is the answer before a person chooses it.
    #[serde(flatten)]
    pub found: Option<LookedUp>,
    /// Up to five matches by words, or verified awards from the first 100 Crossref results.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<LookupChoice>,
}

/// The one work a lookup found.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookedUp {
    /// The id a citation of this lookup names, with `record` beside it.
    pub id: ItemRef,
    pub record: Value,
    pub citation: String,
    /// A freely available PDF link reported by OpenAlex.
    pub open_pdf: Option<String>,
    /// The catalogue names other people on the title page than in its list of
    /// authors, so `record` may lack one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub authors_differ: bool,
}

/// One work a search offers.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookupChoice {
    pub record: Value,
    /// Matching award numbers with their own funders, as listed by the source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<GrantMatch>,
    /// A freely available PDF link reported by OpenAlex.
    pub open_pdf: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LookupRelatedWorks {
    pub source: OnlineService,
    pub work: String,
    pub direction: RelatedDirection,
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
fn bib_snapshot(engine: &Engine, path: &std::path::Path, cancel: &Cancellation) -> Result<Snapshot, EngineError> {
    engine.may_send_from(path)?;
    let (path, bytes) = engine.asked_bib(path, cancel)?;
    let text =
        String::from_utf8(bytes).map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::OnlineBib))?;
    let loaded = ibis_sources::load_text(ibis_sources::library_id(&path), "reference.bib", &text)
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::OnlineBib))?;
    Ok(loaded.snapshot)
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckIdentifiersRequest {
    pub target: CheckScope,
    #[serde(default)]
    pub search_titles: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckOnlineRequest {
    pub target: CheckScope,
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
    #[serde(skip)]
    pub(crate) facts: later_citations::Facts,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct RetractionResult {
    pub checks: Vec<RetractionCheck>,
    pub unresolved_citations: usize,
    /// Checked papers published after Retraction Watch's date for the withdrawal
    /// of a work they cite. Empty does not mean there are none: a paper is named
    /// only when its publisher's reference list and both dates are known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub later_citations: Vec<LaterCitation>,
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

/// The text looks like a path, so nothing was sent.
pub(crate) fn path() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::OnlinePath)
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

pub(crate) fn not_found() -> EngineError {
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

/// Direct CLI lookups supply the prefix themselves. The picker also binds
/// the request to the words and destination on the screen that was pressed.
pub(crate) fn picker_lookup(
    engine: &Engine,
    request: LookupRequest,
    pressed: Option<&str>,
    cancel: &Cancellation,
) -> Answer<LookupResult> {
    if let Some(query) = lookup_input::requested_search(&request.identifier) {
        return catalogue_lookup(engine, request, query, Some(pressed.ok_or_else(input)?), cancel);
    }
    engine.call::<crate::method::methods::Lookup>(request, cancel)
}

fn catalogue_lookup(
    engine: &Engine,
    request: LookupRequest,
    query: Result<(catalogue_search::Source, String), EngineError>,
    pressed: Option<&str>,
    cancel: &Cancellation,
) -> Answer<LookupResult> {
    if engine.for_ai_app || request.related.is_some() || request.pdf.is_some() || request.cff.is_some() {
        return Err(input());
    }
    let (source, words) = query?;
    let http = engine.online_http(cancel)?;
    let destination = source.destination(engine)?;
    http.require(source.service)?;
    let search = source.search_at(&words, find::OFFERED, destination)?;
    if pressed.is_some_and(|token| token != lookup_input::catalogue_consent(&search, &words)) {
        return Err(input());
    }
    let bytes = http.search(&search)?;
    cancel.check()?;
    let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
    let result = search.read(&bytes, &today)?;
    let language = crate::catalogue::language();
    let name = format!("settings-online-service-{}", search.service().id());
    let source = search
        .configured_label()
        .unwrap_or_else(|| crate::catalogue::say(language, &name, &[]));
    let text = crate::catalogue::say(
        language,
        "online-catalogue-choices",
        &[("source", &source), ("works", &offered(&result.choices))],
    );
    answer(result, text, false)
}

pub(crate) fn lookup(engine: &Engine, request: LookupRequest, cancel: &Cancellation) -> Answer<LookupResult> {
    cancel.check()?;
    if let Some(query) = lookup_input::requested_search(&request.identifier) {
        return catalogue_lookup(engine, request, query, None, cancel);
    }
    let related = request
        .related
        .map(|direction| {
            let digits = lookup_openalex::id(request.identifier.trim()).ok_or_else(input)?;
            Ok::<_, EngineError>((direction, digits))
        })
        .transpose()?;
    let (record, open_pdf) = match lookup_input::look_up(engine, &request, cancel)? {
        lookup_input::Found::Named(record, open_pdf) => (record, open_pdf),
        lookup_input::Found::Grants(choices) => return offer_choices(choices, "online-grant-choices"),
        lookup_input::Found::Offered(works) => {
            let offer = |work: find::Work| LookupChoice {
                record: work.record,
                open_pdf: work.open_pdf,
                grants: Vec::new(),
            };
            return offer_choices(works.into_iter().map(offer).collect(), "online-lookup-choices");
        }
    };
    let found = preview_lookup(engine, record, open_pdf, request.style, cancel)?;
    let related = related
        .map(|(direction, digits)| lookup_openalex::related(&engine.online_http(cancel)?, digits, direction))
        .transpose()?;
    cancel.check()?;
    let mut text = found.citation.clone();
    if found.authors_differ {
        let warning = crate::write::Unverified::AuthorsDiffer.message(crate::catalogue::language());
        text.push_str(&format!("\n\n{warning}"));
    }
    let result = LookupResult {
        related,
        found: Some(found),
        choices: Vec::new(),
    };
    answer(result, text, false)
}

fn offer_choices(choices: Vec<LookupChoice>, message: &str) -> Answer<LookupResult> {
    let text = crate::catalogue::say(crate::catalogue::language(), message, &[("works", &offered(&choices))]);
    let result = LookupResult {
        related: None,
        found: None,
        choices,
    };
    answer(result, text, false)
}

/// The works a search offers as a numbered list, each with the identifier that names it.
pub fn offered(choices: &[LookupChoice]) -> String {
    let mut lines = Vec::new();
    for (at, choice) in choices.iter().enumerate() {
        let title = choice.record["title"].as_str().unwrap_or_default();
        let mut short: String = title.chars().take(120).collect();
        if short.len() < title.len() {
            short.push('…');
        }
        let authors = choice.record["author"].as_array().map_or(&[][..], Vec::as_slice);
        let author = authors
            .first()
            .and_then(|author| author["family"].as_str().or(author["literal"].as_str()));
        let year = choice.record["issued"]["date-parts"][0][0]
            .as_u64()
            .map(|year| year.to_string());
        let about: Vec<&str> = author.into_iter().chain(year.as_deref()).collect();
        let key = choice.record["id"].as_str().unwrap_or_default();
        let id = if lookup_input::prefix(key).is_some() {
            key
        } else {
            choice.record["DOI"].as_str().unwrap_or(key)
        };
        lines.push(format!("{}. {short} ({}) {id}", at + 1, about.join(", ")));
        for grant in &choice.grants {
            lines.push(format!("   {}", grant.line(crate::catalogue::language())));
        }
    }
    lines.join("\n")
}

pub(crate) fn preview_lookup(
    engine: &Engine,
    mut record: Value,
    open_pdf: Option<String>,
    style: Option<String>,
    cancel: &Cancellation,
) -> Result<LookedUp, EngineError> {
    let authors_differ = authors_differ(&record);
    if let Some(fields) = record.as_object_mut() {
        fields.remove(AUTHORS_DIFFER);
    }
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
    Ok(LookedUp {
        id: found.id.clone(),
        record,
        citation: text,
        open_pdf,
        authors_differ,
    })
}

/// Set on a looked-up record whose catalogue names other people on the title
/// page than in its list of authors. No library keeps it.
pub(crate) const AUTHORS_DIFFER: &str = "authors-differ";

pub(crate) fn authors_differ(record: &Value) -> bool {
    record[AUTHORS_DIFFER] == true
}

/// Resolve one identifier to its record, the same way a lookup does.
pub(crate) fn lookup_record(
    engine: &Engine,
    identifier: &ibis_core::identifier::Identifier,
    cancel: &Cancellation,
) -> Result<Value, EngineError> {
    let record = engine.online_http(cancel)?.identified(identifier.clone(), cancel)?;
    cancel.check()?;
    Ok(record)
}

pub(crate) fn doi_path(url: &mut Url, doi: &str) -> Result<(), EngineError> {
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
        200..=299 => http::json(response),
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
        *kind = json!(mapped);
    }
    for name in ["title", "container-title", "container-title-short", "publisher"] {
        if let Some(field) = fields.get_mut(name)
            && let Some(items) = field.as_array()
            && let Some(text) = items.iter().find_map(Value::as_str)
        {
            *field = json!(text);
        }
    }
    if let Some(arxiv) = arxiv_from_doi(id) {
        fields.insert("type".into(), json!("article"));
        fields.insert("number".into(), json!(format!("arXiv:{arxiv}")));
        fields.insert("publisher".into(), json!("arXiv"));
        fields.insert("DOI".into(), json!(id));
    }
    ibis_core::dates::read_raw(fields.iter_mut());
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
    let (inputs, left, every_doi) = match request.target {
        CheckScope::Manuscript { document } => {
            let document = engine.online_manuscript(&document, cancel)?;
            (
                manuscript_inputs(&document, Kind::Doi, cancel)?,
                Left::of(&document),
                Some(later_citations::knows_every_doi(&document)),
            )
        }
        target => {
            let (inputs, left) = inputs(engine, target, Kind::Doi, cancel)?;
            (inputs, left, None)
        }
    };
    let checks = retraction_checks(http, inputs, cancel)?;
    remember_retractions(settings, &checks);
    let later_citations = later_citations::find(&checks, &later_citations::kept(engine, settings), every_doi);
    let say = |id: &str, args: &[(&str, &str)]| crate::catalogue::say(None, id, args);
    let text = lines(
        checks
            .iter()
            .map(retraction_line)
            .chain(later_citations.iter().map(|later| later.message(say))),
        "No DOIs to check.",
        left,
    );
    let findings = checks
        .iter()
        .any(|check| check.status != RetractionStatus::NoUpdatesListed);
    let findings = findings || !later_citations.is_empty() || left.any();
    answer(
        RetractionResult {
            checks,
            unresolved_citations: left.unresolved,
            later_citations,
        },
        text,
        findings,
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
            facts: Default::default(),
        };
        if !rate_limited {
            match lookup_crossref::updates(http, &check.doi) {
                Ok((status, updates, facts)) => {
                    check.status = status;
                    check.updates = updates;
                    check.facts = facts;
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
            entry.withdrawn.clone_from(&check.facts.withdrawn);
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

fn doi_value(value: &Value) -> Option<String> {
    public_doi(value.as_str()?)
}

fn array(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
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
    // An address the app sent is its own. One from the person's files or library
    // stays here unless it is public.
    let withholds = engine.for_ai_app && !matches!(request.target, CheckScope::One { .. });
    let (inputs, left) = inputs(engine, request.target, Kind::Url, cancel)?;
    let mut checks = link_checks(http, &inputs, cancel)?;
    if withholds {
        checks.retain(|check| match check.status {
            LinkStatus::InvalidUrl => false,
            LinkStatus::CouldNotCheck => http.link_to_name(&check.url).is_ok(),
            _ => true,
        });
    }
    let withheld = inputs.len() - checks.len();
    if http.allows(OnlineService::Wayback) {
        for check in checks.iter_mut().filter(|check| check.status == LinkStatus::Dead) {
            cancel.check()?;
            if let Ok(url) = http.link(&check.url)
                && let Ok(Some(capture)) = lookup_wayback::closest(http, &url)
            {
                check.snapshot_date = Some(capture.date.to_string());
                check.snapshot_url = Some(capture.snapshot.into());
            }
        }
    }
    remember_links(settings, &checks);
    let mut text = lines(checks.iter().map(link_line), "No links to check.", left);
    if withheld > 0 {
        text.push_str(&format!("\nLeft out because they may not be public: {withheld}"));
    }
    let findings = checks
        .iter()
        .any(|check| !matches!(check.status, LinkStatus::Alive | LinkStatus::Redirected));
    answer(
        LinkResult {
            checks,
            unresolved_citations: left.unresolved,
        },
        text,
        findings || withheld > 0 || left.any(),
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
                .map(|input| scope.spawn(crate::catalogue::carried(move || check_link(http, input, cancel))))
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

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Doi,
    Url,
}

/// What a document cites that a check couldn't look at.
#[derive(Clone, Copy, Default)]
struct Left {
    unresolved: usize,
    /// Works cited only by `\nocite{*}`, with no bibliography that says which.
    unnamed: bool,
}

impl Left {
    fn of(document: &crate::OnlineDocument) -> Self {
        Self {
            unresolved: document.unresolved,
            unnamed: document.cites_more,
        }
    }

    fn any(self) -> bool {
        self.unresolved > 0 || self.unnamed
    }
}

fn inputs(
    engine: &Engine,
    target: CheckScope,
    kind: Kind,
    cancel: &Cancellation,
) -> Result<(Vec<String>, Left), EngineError> {
    match target {
        CheckScope::One { value } => match kind {
            Kind::Doi => public_doi(&value)
                .map(|doi| (vec![doi], Left::default()))
                .ok_or_else(input),
            Kind::Url => Ok((vec![http::link(&value)?.into()], Left::default())),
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
                Left::default(),
            ))
        }
        CheckScope::Manuscript { document } => {
            let document = engine.online_manuscript(&document, cancel)?;
            Ok((manuscript_inputs(&document, kind, cancel)?, Left::of(&document)))
        }
        CheckScope::Bib { path } => Ok((
            record_inputs(
                &bib_snapshot(engine, &path, cancel)?,
                None,
                None,
                kind,
                BTreeSet::new(),
                cancel,
            )?,
            Left::default(),
        )),
    }
}

/// A cited case CourtListener could be asked about, and what it said.
pub(crate) struct CaseCheck {
    pub item: ItemRef,
    pub case: cases::Case,
    pub holds: cases::Holds,
}

pub(crate) struct DocumentChecks {
    pub cases: Vec<CaseCheck>,
    /// Cases are cited, their lookup is on, and no token is saved.
    pub needs_court_token: bool,
    pub urls: Vec<LinkCheck>,
    pub dois: Vec<RetractionCheck>,
    pub later: Vec<LaterCitation>,
}

/// What a document check sends, by the service that hears it. A service that
/// is switched off hears nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outgoing {
    pub dois: BTreeSet<String>,
    pub urls: BTreeSet<String>,
    pub cases: BTreeSet<String>,
}

impl Outgoing {
    pub fn of(engine: &Engine, document: &crate::OnlineDocument, cancel: &Cancellation) -> Result<Self, EngineError> {
        engine.online_permission(cancel)?;
        let http = engine.online_http(cancel)?;
        let mut all = Self::default();
        if http.allows(OnlineService::Crossref) {
            all.dois.extend(manuscript_inputs(document, Kind::Doi, cancel)?);
        }
        if http.allows(OnlineService::Websites) {
            all.urls.extend(manuscript_inputs(document, Kind::Url, cancel)?);
        }
        if http.allows(OnlineService::CourtListener) {
            all.cases
                .extend(cited_cases(document).into_iter().map(|(_, case)| case.citation));
        }
        Ok(all)
    }

    pub fn is_empty(&self) -> bool {
        self.dois.is_empty() && self.urls.is_empty() && self.cases.is_empty()
    }

    pub fn both(&self, other: &Self) -> Self {
        Self {
            dois: &self.dois & &other.dois,
            urls: &self.urls & &other.urls,
            cases: &self.cases & &other.cases,
        }
    }

    pub fn without(&self, other: &Self) -> Self {
        Self {
            dois: &self.dois - &other.dois,
            urls: &self.urls - &other.urls,
            cases: &self.cases - &other.cases,
        }
    }
}

/// Ask about `send` alone, which the person has seen.
pub(crate) fn check_document_links(
    engine: &Engine,
    document: &crate::OnlineDocument,
    send: &Outgoing,
    cancel: &Cancellation,
) -> Result<DocumentChecks, EngineError> {
    // Each check runs only while its service is switched on.
    let settings = engine.online_permission(cancel)?;
    let http = &engine.online_http(cancel)?;
    let links = if http.allows(OnlineService::Websites) {
        link_checks(http, &send.urls.iter().cloned().collect::<Vec<_>>(), cancel)?
    } else {
        Vec::new()
    };
    let dois = if http.allows(OnlineService::Crossref) {
        retraction_checks(http, send.dois.iter().cloned().collect(), cancel)?
    } else {
        Vec::new()
    };
    remember_retractions(settings, &dois);
    remember_links(settings, &links);
    let (cases, needs_court_token) = if http.allows(OnlineService::CourtListener) {
        case_checks(http, document, &send.cases, cancel)?
    } else {
        Default::default()
    };
    let later = later_citations::find(
        &dois,
        &later_citations::kept(engine, settings),
        Some(later_citations::knows_every_doi(document)),
    );
    Ok(DocumentChecks {
        cases,
        needs_court_token,
        urls: links,
        dois,
        later,
    })
}

/// The updates Crossref listed for what `document` cites when they were last
/// asked for, without asking again.
pub(crate) fn remembered_updates(
    settings: &std::path::Path,
    document: &crate::OnlineDocument,
    cancel: &Cancellation,
) -> Result<Vec<RetractionCheck>, EngineError> {
    let kept = status::read(settings);
    if kept.dois.is_empty() {
        return Ok(Vec::new());
    }
    Ok(manuscript_inputs(document, Kind::Doi, cancel)?
        .into_iter()
        .filter_map(|doi| {
            let updates = status::updates(&kept, &doi).filter(|updates| !updates.is_empty())?;
            Some(RetractionCheck {
                doi,
                status: RetractionStatus::UpdatesListed,
                updates,
                facts: Default::default(),
            })
        })
        .collect())
}

fn cited_cases(document: &crate::OnlineDocument) -> Vec<(ItemRef, cases::Case)> {
    (document.snapshot.objects().iter())
        .filter_map(|item| item.object.as_record())
        .filter(|record| document.items.contains(&record.id))
        .filter_map(|record| Some((record.id.clone(), cases::Case::of_record(&record.csl)?)))
        .collect()
}

/// The cases a document cites, and whether they wait for a token.
fn case_checks(
    http: &Http,
    document: &crate::OnlineDocument,
    send: &BTreeSet<String>,
    cancel: &Cancellation,
) -> Result<(Vec<CaseCheck>, bool), EngineError> {
    let mut cited = cited_cases(document);
    cited.retain(|(_, case)| send.contains(&case.citation));
    if cited.is_empty() {
        return Ok(Default::default());
    }
    let asked: BTreeSet<_> = cited
        .iter()
        .map(|(_, case)| case.citation.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(cases::MAX_CASES)
        .collect();
    let reply = cases::ask(http, asked, cancel);
    cancel.check()?;
    if matches!(reply, Ok(None)) {
        return Ok((Vec::new(), true));
    }
    let checks = cited
        .into_iter()
        .map(|(item, case)| CaseCheck {
            holds: match &reply {
                Ok(Some(reply)) => case.read(reply),
                _ => cases::Holds::Unanswered,
            },
            item,
            case,
        })
        .collect();
    Ok((checks, false))
}

pub(crate) fn manuscript_inputs(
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
    record_inputs(&document.snapshot, None, Some(&document.items), kind, values, cancel)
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

fn lines(lines: impl Iterator<Item = String>, empty: &str, left: Left) -> String {
    let mut text = lines.collect::<Vec<_>>().join("\n");
    if text.is_empty() {
        text.push_str(empty);
    }
    if left.unresolved > 0 {
        text.push_str(&format!(
            "\nCould not resolve {} cited reference(s) from the open libraries.",
            left.unresolved
        ));
    }
    if left.unnamed {
        text.push('\n');
        text.push_str(&crate::catalogue::say(None, "check-nocite-left", &[]));
    }
    text
}

/// Lowercase letters and digits, one space between words.
fn plain(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
pub(crate) mod tests;

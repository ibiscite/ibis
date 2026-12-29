//! Typed services retain an immutable snapshot while refresh prepares its replacement.
use crate::{Method, request::*};
use ibis_core::{
    citable::{CitableFields, FieldProjection},
    contract::*,
    search::{
        MatchField, SearchOptions, SearchScope, SnapshotIndex, TextAccess,
        query::{FieldKind, ParsedQuery, QueryExplanation, QueryIssue},
    },
};
use ibis_csl::CitationRepresentations;
pub use ibis_csl::{
    DocumentOptions, LocaleEntry as LocaleInfo, Release as UpstreamRelease, StyleEntry as StyleInfo,
    StylePage as StylesResult,
};
use ibis_os::sync::MutexExt;
pub use ibis_sources::FileLoads;
pub use ibis_sources::{SourceCapability, SourceWarning, WarningCause, WarningCode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::{Arc, Mutex, RwLock, Weak, mpsc},
};

#[path = "health.rs"]
pub mod health;
pub(crate) mod sources;
pub use sources::{PreparedFileReload, PreparedZoteroReload};

pub(crate) mod formatting;
pub use formatting::{Cancellation, Formatting};
mod prepared;
mod receipt;
mod search_content;
pub use prepared::{CitationCommitError, PreparedCitation};
pub(crate) use search_content::{PassageRequest, observe_library, pdf_search_changed};
pub(crate) mod accounts;
pub(crate) mod answers;
pub use answers::MethodSchema;
pub(crate) mod bibfile;
pub(crate) mod choices;
mod clues;
pub(crate) mod document;
pub(crate) mod preflight;
mod project;
mod query;
pub(crate) use query::FilterName;
pub(crate) mod reading;
pub(crate) mod verification;
pub(crate) mod zotero_web;
pub use ibis_sources::pdf::IndexProgress;
pub use verification::typed::{TypedCitation, TypedDoubt, TypedReference, TypedRequest, TypedResult};
pub use verification::{MAX_VERIFY_BYTES, Verification, VerifyRequest};
pub(crate) mod share;
pub(crate) mod shared_bib;
mod shorthand;
pub use bibfile::*;
pub use choices::Choices;
pub use clues::{ClueCandidate, CluesRequest, CluesResult};
pub use document::BibliographyName;
pub use document::{
    CheckRequest, CheckResult, Checked as DocumentChecked, CitationPlace, CitedRevision, CorrectedCite, ExportRequest,
    ExportResult, Field, FieldCite, FieldEdit, FieldIndent, FieldSet, FieldsAnswer, FieldsApp, FieldsRefusal,
    FieldsRequest, FieldsResult, Finding, FormatIssue, FormatIssueKind, FormatRefusal, FormatReport, FormatRequest,
    FormatResult, KeptField, KeptReason, ManuscriptKind, MissingHelp, MoveStep, PageCorrection, PagesRefusal,
    PagesRequest, PagesResult, PagesReview, PagesWritten, PlacementRequest, PlacementResult,
    Problem as DocumentProblem, QuotedFile, Read as DocumentRead, ReferenceSetEdit, ReferenceSetRequest,
    ReferenceSetResult, ReviewRequest, Revision, RevisionChange, RevisionReview, SetOffer, SpacedCitation,
    UnresolvedPage, UnresolvedReason, Which, WithoutPdf, WordInsertion, WordParagraph, WordPlacement, WordSelection,
    WordStep, bibliography_files, citation_spaces, missing_work, plan_placement, plan_word_placement,
};
pub(crate) use document::{CitedInField, bibliography_heading};
pub(crate) use document::{DocumentCheck, OnlineDocument, OpenMark};
pub use ibis_sources::project::{Doubt, EntryRefusal, KeyCheck, ProjectProblem, ProjectRead};
pub(crate) use project::same_file;
pub use project::{
    EntryResult, ProjectAssessment, ProjectAssessmentState, ProjectKey, ProjectMutation, ProjectResult,
    WritingCitation, project_name,
};
pub use reading::*;
pub use search_content::{UnreadPdfs, UnreadReason, no_matches_unread, unread_summary};
pub use share::*;
pub use shared_bib::SharedBib;
pub use zotero_web::{ZoteroWebAccount, ZoteroWebChoice};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WatchWarning {
    LiveRefreshOff,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LibraryInfo {
    pub id: LibraryId,
    pub kind: LibraryKind,
    /// What this library offers, as its reader declared.
    pub capabilities: Vec<SourceCapability>,
    /// Changes whenever the library's published content may have changed;
    /// a tool that mirrors the library rereads it only then.
    pub revision: Fingerprint,
    /// Its references, without what is attached to them.
    pub objects: usize,
    pub warnings: Vec<ibis_sources::SourceWarning>,
    pub warnings_total: usize,
    pub refresh_error: Option<ErrorCode>,
    /// What a person can do about `refresh_error`, when the failure says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_reason: Option<ErrorReason>,
    pub updated_at_ms: u64,
    /// A readable source remains usable when automatic updates are unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_warning: Option<WatchWarning>,
    /// Which Zotero library this is, for a Zotero library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zotero: Option<ZoteroLibrary>,
    /// Which zotero.org library this is, for one read online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zotero_web: Option<ibis_core::zotero::WebLibrary>,
    /// Every repeated citation key, beyond the warnings shown, so a lookup can
    /// say why the key selects nothing.
    #[serde(skip)]
    #[schemars(skip)]
    pub duplicate_keys: std::collections::BTreeMap<String, Vec<ibis_sources::SourceWarning>>,
    /// Later entries under a repeated key are absent from the search index.
    #[serde(skip)]
    #[schemars(skip)]
    pub repeats: Vec<ClueCandidate>,
    /// Each skipped entry whose header names its key, with why it was skipped.
    #[serde(skip)]
    #[schemars(skip)]
    pub damaged_keys: std::collections::BTreeMap<String, ibis_sources::SourceWarning>,
    /// The read stopped at a limit, so a key past it selects nothing.
    #[serde(skip)]
    #[schemars(skip)]
    pub cut_short: bool,
    /// How Zotero was read, set when the read was published; diagnostics only.
    #[serde(skip)]
    #[schemars(skip)]
    pub zotero_read: Option<ibis_core::contract::diagnostics::ZoteroRead>,
}
impl LibraryInfo {
    fn clean(id: LibraryId, kind: LibraryKind, capabilities: &[SourceCapability], revision: Fingerprint) -> Self {
        Self {
            id,
            kind,
            capabilities: capabilities.to_vec(),
            revision,
            objects: 0,
            warnings: vec![],
            warnings_total: 0,
            refresh_error: None,
            refresh_reason: None,
            updated_at_ms: now_ms(),
            watch_warning: None,
            zotero: None,
            zotero_web: None,
            duplicate_keys: Default::default(),
            repeats: Vec::new(),
            damaged_keys: Default::default(),
            cut_short: false,
            zotero_read: None,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LibrariesResult {
    pub libraries: Vec<LibraryInfo>,
    /// Answers `zotero-profiles`: each profile's safe name, never its location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_profiles: Option<Vec<String>>,
    /// Answers `zotero-profiles`: whether a Zotero library is on this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_installed: Option<bool>,
    /// Answers `zotero-groups`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_groups: Option<Vec<ZoteroGroup>>,
    /// Answers `zotero-web-key` and `zotero-web-account`: what the saved key reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zotero_web: Option<zotero_web::ZoteroWebAccount>,
    /// Answers `zotero-web-account` and `forget-zotero-web`: whether a zotero.org key is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zotero_web_key_saved: Option<bool>,
}
/// A Zotero group library by its public ID and a name safe to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ZoteroGroup {
    pub id: u64,
    pub name: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    /// Sources of attachment terms, for the final permission and freshness checks.
    #[serde(skip)]
    #[schemars(skip)]
    pub attachments: Vec<Arc<str>>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    pub item: SnapshotObject,
    /// The title without formatting marks, for a list that shows plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub score: u32,
    pub matched: Vec<MatchField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<SearchDisplay>,
    /// Some term matched only with one typo.
    pub typo: bool,
    /// Some terms did not match: one of the closest matches, given only when
    /// nothing matches every term.
    pub partial: bool,
    /// Which typed words a closest match has. Every front end reads them in the match reasons.
    #[serde(skip)]
    #[schemars(skip)]
    pub clues: Vec<ibis_core::search::Clue>,
    /// Retractions, corrections and concerns Crossref listed for this DOI
    /// at the last online check, while that check is recent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updates: Vec<crate::online::WorkUpdate>,
    /// The record's link was dead at the last recent link check.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dead_link: bool,
    /// Where the highlights that matched are. For the picker alone.
    #[serde(skip)]
    #[schemars(skip)]
    pub highlight: Option<ibis_core::search::HighlightPages>,
    /// What the words are in, when the reference was found by what it says. For the picker alone.
    #[serde(skip)]
    #[schemars(skip)]
    pub said: Option<ibis_core::search::Said>,
}
/// One reference with its title as every front end shows it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Shown {
    #[serde(flatten)]
    pub item: SnapshotObject,
    /// The title without formatting marks, for a card that shows plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}
pub const REFERENCE_CHECK: usize = 8;

/// A unique key, or an opaque identity, checked against the work originally shown.
pub fn checked_reference(snapshot: &Snapshot, object: &SnapshotObject) -> String {
    let id = object.object.id();
    let base = object
        .object
        .as_record()
        .and_then(|r| r.citation_key().ok().flatten())
        .filter(|key| snapshot.unique_key_owner(key) == Some(id))
        .filter(|key| {
            !key.starts_with("id:")
                && key.chars().count() <= 1000
                && !key.chars().any(ibis_core::model::is_hidden)
                && *key
                    == ibis_core::model::strip_markup(key)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
        })
        .map_or_else(|| id.opaque_reference(), str::to_owned);
    let check = object.fingerprints.cite.as_str();
    format!("{base}#{}", &check[..REFERENCE_CHECK.min(check.len())])
}

pub(crate) fn plain_title(item: &SnapshotObject) -> Option<String> {
    item.object.as_record()?.summary().title
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchDisplay {
    pub title: String,
    pub byline: String,
    pub match_reasons: Vec<String>,
}

/// Unmatched citation keys and identifiers in a recognized paste.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PastedList {
    pub missing: Vec<String>,
    /// Hits that are one more copy of the paper an earlier hit stands for.
    /// Cite the earlier one alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeated: Vec<ItemRef>,
    /// Whether the text names one thing only, however many references have it.
    #[serde(skip)]
    pub(crate) alone: bool,
    /// Public resolver addresses for unmatched identifiers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public_links: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PassageSuggestion {
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) attachment: Option<ItemRef>,
    #[serde(rename = "ref")]
    pub reference: String,
    pub key: String,
    /// Physical PDF page to inspect, never a citation locator.
    pub near_page: Option<u32>,
    /// Always false for a suggested passage.
    pub exact: bool,
    pub sentence: String,
    pub note: String,
    pub title: String,
    pub byline: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    #[serde(skip)]
    #[schemars(skip)]
    pub text_generation: u64,
    pub snapshot: Fingerprints,
    #[serde(default)]
    pub closest_passages: Vec<PassageSuggestion>,
    pub hits: Vec<SearchHit>,
    /// True when every match is included; independent of library source health.
    pub complete: bool,
    /// The extra match was checked. Incomplete PDF coverage alone cannot establish this.
    #[serde(skip)]
    #[schemars(skip)]
    pub more_matches: bool,
    /// PDFs this search did not look in, grouped by reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<UnreadPdfs>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<PastedList>,
    /// When several collections match the filter, these are the ones searched.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<CollectionMatch>,
    /// What was read around the query when asked for: a signal off its start
    /// (`see`) and a locator off its end (`417`), with what remains to search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shorthand: Option<ibis_core::shorthand::Shorthand>,
    /// A signal or page could have been read, but the words as typed name
    /// something in the library (a title, key or number), so they were searched
    /// as words (maintainer, 2026-11-18). A comma asks for the page: `room, 22`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept_words: bool,
    pub parsed_query: QueryExplanation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<QueryIssue>,
    #[serde(skip)]
    #[schemars(skip)]
    pub hint: Option<String>,
    /// A completion already explains the final filter's missing value.
    #[serde(skip)]
    #[schemars(skip)]
    pub has_completions: bool,
    /// The libraries searched, as they were when these hits were found.
    pub source_health: health::SourceHealth,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CollectionMatch {
    pub key: String,
    pub name: String,
    pub library: LibraryId,
    pub library_name: String,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZoteroLinkResult {
    pub uri: String,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct DispatchResult<T = Value> {
    pub data: T,
    pub exit_code: ExitCode,
    /// Checked terminal content; record exports may report refused records beside it.
    pub text: Option<String>,
    pub source_findings: bool,
}
/// Whether the best-ranked hit is strong enough to choose without asking.
pub(crate) fn decisive(score: u32, partial: bool, typo: bool, next: Option<u32>) -> bool {
    !partial && !typo && next.is_none_or(|next| score > next)
}

impl<T: Serialize> DispatchResult<T> {
    /// Every frontend shares the same serialized result budget.
    pub fn bounded(self) -> Result<Self, EngineError> {
        crate::wire::encode(&value(&self.data)?, crate::protocol::MAX_RESULT_BYTES)
            .map_err(|_| error(ErrorCode::ResourceLimit))?;
        Ok(self)
    }

    pub fn map_data<U>(self, map: impl FnOnce(T) -> U) -> DispatchResult<U> {
        DispatchResult {
            data: map(self.data),
            exit_code: self.exit_code,
            text: self.text,
            source_findings: self.source_findings,
        }
    }
    pub fn wire(self) -> Result<DispatchResult, EngineError> {
        let data = value(&self.data)?;
        Ok(self.map_data(|_| data))
    }
}

/// Public answers carry only the result. Only the requested method can read it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Reply {
    Libraries(health::Checked<LibrariesResult>),
    Search(Box<SearchResult>),
    Show(Box<health::Checked<Shown>>),
    ZoteroLink(health::Checked<ZoteroLinkResult>),
    Citation(Box<health::Checked<CitationResult>>),
    Project(health::Checked<ProjectResult>),
    Check(health::Checked<CheckResult>),
    Authorities(crate::authorities::Authorities),
    Trials(crate::trials::Trials),
    Verify(health::Checked<verification::Verification>),
    PdfIndex(reading::IndexReceipt),
    IndexStatus(IndexProgress),
    ImportPreflight(preflight::ImportPreflight),
    Format(FormatResult),
    CorrectPages(health::Checked<PagesResult>),
    ReferenceSet(ReferenceSetResult),
    Entry(health::Checked<EntryResult>),
    Outline(health::Checked<OutlineResult>),
    Read(health::Checked<ReadResult>),
    FindIn(health::Checked<FindInResult>),
    Quote(health::Checked<QuoteResult>),
    Highlights(health::Checked<HighlightsResult>),
    Ability(health::Checked<ibis_core::contract::ability::AbilityAnswer>),
    PageImage(health::Checked<PageImageResult>),
    Share(Box<health::Checked<ShareResult>>),
    Upload(Box<health::Checked<UploadResult>>),
    ExportBib(health::Checked<ExportBibResult>),
    Fields(FieldsResult),
    Placement(PlacementResult),
    Clues(CluesResult),
    Typed(TypedResult),
    Styles(StylesResult),
    Outputs(crate::outputs::OutputsResult),
    Choices(choices::Choices),
    Schema(Vec<answers::MethodSchema>),
    Lookup(crate::online::LookupResult),
    Added(crate::online::Added),
    Undone(crate::online::Undone),
    Retractions(crate::online::RetractionResult),
    Links(crate::online::LinkResult),
    Archive(crate::online::ArchiveResult),
    NewWorks(crate::online::NewWorksResult),
    GrantReport(crate::online::GrantReportResult),
    Carry(crate::write::carry::CarryResult),
    OpenAccess(crate::online::OpenAccessResult),
    Changes(crate::online::Suggestions),
    Bib(Box<crate::write::bibtools::BibResult>),
}
impl DispatchResult<health::Checked<CitationResult>> {
    pub fn citation(
        result: health::Checked<CitationResult>,
        expected_items: usize,
        output: &OutputSpec,
    ) -> Result<Self, EngineError> {
        let health::Checked {
            value: result,
            source_health,
        } = result;
        // A cited reference with a field that could not be read never passes as clean.
        let unread = result
            .warnings
            .iter()
            .any(|warning| warning.code == CitationWarningCode::SourceField);
        let stale = source_health.is_stale() || result.receipt.as_ref().is_some_and(receipt::stale);
        let text = result
            .copy_content(expected_items)
            .map(|content| content.text.to_owned())
            .or_else(|| {
                // Sharing can keep usable records while naming those refused.
                // A citation still requires the canonical completeness gate.
                (crate::outputs::named(output).is_some_and(|output| output.exports_records)
                    && result.outcomes.len() == expected_items
                    && result
                        .outcomes
                        .iter()
                        .enumerate()
                        .all(|(index, outcome)| match outcome {
                            ItemOutcome::Rendered { item } => *item == index,
                            ItemOutcome::Refused { item, error } => *item == index && *error != CitationError::Unknown,
                            ItemOutcome::Unknown => false,
                        })
                    && result
                        .outcomes
                        .iter()
                        .any(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                    && result.html.is_none()
                    && result.rtf.is_none()
                    && !result.text.trim().is_empty()
                    && !result.text.contains('\0')
                    && result.content_matches_hash())
                .then(|| result.text.clone())
            });
        let exit_code = if result.is_complete() && result.losses.is_empty() && text.is_some() && !unread && !stale {
            ExitCode::Ok
        } else {
            ExitCode::Findings
        };
        Self {
            source_findings: stale || (exit_code != ExitCode::Ok && !source_health.is_ok()),
            data: health::Checked {
                value: result,
                source_health,
            },
            exit_code,
            text,
        }
        .bounded()
    }
}

#[derive(Clone)]
struct State {
    /// Accepted data/diagnostic identity; read errors alone do not replace it.
    accepted: Arc<()>,
    /// Reopening unchanged Zotero data keeps the background text reader.
    text_revision: Arc<()>,
    zotero_generation: u64,
    zotero_ready: bool,
    /// A Zotero read failed since the last one that succeeded: the next is
    /// a whole read, whatever a part-read may have taken in.
    zotero_reread: bool,
    zotero_search: Option<(Arc<ibis_sources::zotero_source::ZoteroReading>, u16)>,
    index: Arc<SnapshotIndex>,
    libraries: BTreeMap<LibraryId, LibraryInfo>,
}
pub(crate) struct Shared {
    pub(crate) citations: crate::citations::Registry,
    state: RwLock<Arc<State>>,
    /// Serializes publications without blocking readers during index building.
    pub(crate) publication: Mutex<()>,
    /// Who waits for the libraries to change.
    waiting: Mutex<Vec<Weak<dyn Fn() + Send + Sync>>>,
    sources: Mutex<sources::Registry>,
    search_content: Mutex<Option<search_content::Indexing>>,
    agent_search_content: Mutex<Option<search_content::Indexing>>,
    zotero_children: Mutex<Weak<ibis_sources::zotero_source::ZoteroReading>>,
}
impl Shared {
    fn new(state: Arc<State>) -> Self {
        Self {
            citations: crate::citations::Registry::default(),
            state: RwLock::new(state),
            publication: Mutex::new(()),
            waiting: Mutex::default(),
            sources: Mutex::new(sources::Registry::default()),
            search_content: Mutex::default(),
            agent_search_content: Mutex::default(),
            zotero_children: Mutex::default(),
        }
    }
}
#[derive(Default)]
pub(crate) struct SearchTurn<'a> {
    pub sort: ibis_core::contract::picker::PickerSort,
    pub context: crate::recents::learning::Context<'a>,
    pub access: TextAccess<'a>,
    /// CLI and MCP wait for text and include checked references and passages.
    pub deadline: Option<std::time::Instant>,
    pub metadata_only: bool,
    pub rejected: Option<(u64, &'a BTreeSet<ItemRef>)>,
    pub excluded: Option<&'a std::cell::RefCell<BTreeSet<ItemRef>>>,
    /// Ask of this reference alone whether the words find it.
    pub only: Option<&'a ItemRef>,
    /// Find the sentence each result was found by.
    pub sentences: bool,
}

/// How this process reads documents, for what has no [`Engine`] at hand.
static DOCUMENTS: std::sync::OnceLock<ibis_sources::document::DocumentReader> = std::sync::OnceLock::new();

pub(crate) fn document_reader() -> Option<ibis_sources::document::DocumentReader> {
    #[cfg(test)]
    let _ = DOCUMENTS.set(ibis_sources::document::DocumentReader::in_process());
    DOCUMENTS.get().cloned()
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) shared: Arc<Shared>,
    formatting: Formatting,
    resources: Arc<sources::Owners>,
    file_loads: Option<Arc<FileLoads>>,
    watch_files: bool,
    /// Reads PDFs in a child process; without one, PDFs stay unread.
    pdf: Option<ibis_sources::pdf::PdfReader>,
    documents: Option<ibis_sources::document::DocumentReader>,
    /// The `ibis` executable that serves built-in source adapters.
    built_in_sources: Option<std::path::PathBuf>,
    external_sources: Arc<BTreeMap<String, std::path::PathBuf>>,
    source_directory: Option<std::path::PathBuf>,
    #[cfg(test)]
    attachment_text_outside_library: bool,
    online_settings: Option<std::path::PathBuf>,
    search_client: Option<(Option<String>, bool)>,
    zotero_better_bibtex: Option<bool>,
    /// Every path in a request is one an AI app named; see [`Engine::asked`].
    pub(crate) for_ai_app: bool,
    /// The only libraries this engine may have; see [`Engine::open_granted`].
    granted: Option<Arc<BTreeSet<LibraryId>>>,
    #[cfg(test)]
    pub(crate) online_test_http: Option<Arc<crate::online::http::Http>>,
}
fn not_granted() -> EngineError {
    EngineError::because(ErrorCode::NotFound, ErrorReason::ShortcutsPermission)
}

/// The id of the library file or folder at `path`, before it is read.
fn file_library(path: &std::path::Path) -> Result<LibraryId, EngineError> {
    let path = std::path::absolute(path).map_err(|_| error(ErrorCode::BadInput))?;
    ibis_sources::inspect_io(move || ibis_sources::named_library_id(&path))
        .ok_or_else(|| error(ErrorCode::SourceUnavailable))
}

/// The libraries whose id is in `granted`, in their order, and those ids.
fn among<T: Copy>(
    libraries: &[T],
    ids: impl IntoIterator<Item = LibraryId>,
    granted: &BTreeSet<LibraryId>,
) -> (Vec<T>, BTreeSet<LibraryId>) {
    let known = libraries.iter().copied().zip(ids);
    known.filter(|(_, id)| granted.contains(id)).unzip()
}

fn snapshot_libraries(snapshot: &Snapshot) -> BTreeMap<LibraryId, LibraryInfo> {
    let mut libraries = BTreeMap::<LibraryId, LibraryInfo>::new();
    for item in snapshot.objects() {
        let id = item.object.id().library.clone();
        libraries
            .entry(id.clone())
            .or_insert_with(|| {
                // One snapshot holds every library here, so each takes its revision.
                let revision = snapshot.fingerprints().full.clone();
                LibraryInfo::clean(id, LibraryKind::Snapshot, SourceCapability::SNAPSHOT, revision)
            })
            .objects += 1;
    }
    libraries
}

impl Engine {
    /// Connections with different selections can reuse the same immutable file records.
    pub fn with_file_loads(mut self, loads: Arc<FileLoads>) -> Self {
        self.file_loads = Some(loads);
        self
    }

    pub fn new() -> Result<Self, EngineError> {
        let _ = crate::home::clear_old_packs();
        Self::empty()
    }

    fn empty() -> Result<Self, EngineError> {
        Ok(Self::from_snapshot(Arc::new(
            Snapshot::new(vec![]).map_err(|_| error(ErrorCode::Internal))?,
        )))
    }

    /// Keep the host's readers, formatting and immutable file cache. Source
    /// owners and the publication barrier always belong to just one session.
    pub(crate) fn isolated(&self) -> Result<Self, EngineError> {
        let empty = Self::empty()?;
        Ok(Self {
            shared: empty.shared,
            resources: empty.resources,
            watch_files: false,
            ..self.clone()
        })
    }

    /// Choose the local settings profile that controls explicit online requests.
    pub fn with_online_settings(mut self, path: std::path::PathBuf) -> Self {
        self.online_settings = Some(path);
        self
    }

    /// Use the Better BibTeX setting from the revision that chose the libraries.
    pub fn with_zotero_better_bibtex(mut self, enabled: bool) -> Self {
        self.zotero_better_bibtex = Some(enabled);
        self
    }

    /// The same engine, answering an AI app.
    pub fn for_ai_app(&self) -> Self {
        Self {
            for_ai_app: true,
            ..self.clone()
        }
    }

    /// The same engine with nothing of any library in it, for an AI app the
    /// person keeps out of their libraries.
    pub fn without_libraries(&self) -> Result<Self, EngineError> {
        self.isolated()
    }

    /// An engine of its own with only those libraries of `source` that are in
    /// `granted`, for something outside Ibis the person let use no others. Their
    /// ids are found before anything is read, so a library that is off is never
    /// read, synced or searched, and trouble with it stops nothing. Nothing here
    /// changes the libraries, syncs or index of the engine it came from. A Zotero
    /// profile nothing tells from another opens none of its libraries. It never
    /// opens another file later either, so nothing it answers, suggests or looks
    /// up online can come from one.
    pub(crate) fn open_granted(
        &self,
        source: &crate::settings::LibrarySetting,
        granted: &BTreeSet<LibraryId>,
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Self, EngineError> {
        use crate::settings::{LibrarySetting, WebLibraries, ZoteroLibraries};
        cancel.check()?;
        if granted.is_empty() {
            return Err(not_granted());
        }
        let engine = Self {
            resources: Arc::new(self.resources.unopened()),
            ..self.isolated()?
        };
        let whole = |id: LibraryId| (Some(source.clone()), BTreeSet::from([id]));
        let (chosen, ids) = match source {
            LibrarySetting::Bibtex(path) => whole(file_library(path)?),
            LibrarySetting::SharedBib(bib) => whole(ibis_sources::shared_bib_id(&bib.to_string())),
            LibrarySetting::Zotero(libraries) => {
                let libraries = libraries.libraries();
                let ids = engine.zotero_ids(libraries, profile, cancel)?;
                let (on, ids) = among(libraries, ids, granted);
                (ZoteroLibraries::new(on).map(LibrarySetting::Zotero), ids)
            }
            LibrarySetting::ZoteroWeb(libraries) => {
                let libraries = libraries.libraries();
                let ids = libraries
                    .iter()
                    .map(|library| ibis_sources::zotero_web::library_id(*library));
                let (on, ids) = among(libraries, ids, granted);
                (WebLibraries::new(on).map(LibrarySetting::ZoteroWeb), ids)
            }
        };
        let chosen = chosen.filter(|_| ids.is_subset(granted)).ok_or_else(not_granted)?;
        let ids = Arc::new(ids);
        // Zotero may change to another profile once it was asked, so each read
        // of it asks again before it asks for an item.
        engine.resources.only(ids.clone());
        let engine = Self {
            granted: Some(ids),
            ..engine
        };
        engine.open_chosen(Some(&chosen), profile, cancel)?;
        for library in engine.state()?.libraries.keys() {
            engine.check_granted(library)?;
        }
        Ok(engine)
    }

    /// Whether this engine answers something the person let into some libraries only.
    pub(crate) fn limited_to_granted(&self) -> bool {
        self.granted.is_some()
    }

    /// Refused for a library this engine was not given.
    fn check_granted(&self, library: &LibraryId) -> Result<(), EngineError> {
        match &self.granted {
            Some(granted) if !granted.contains(library) => Err(not_granted()),
            _ => Ok(()),
        }
    }

    /// The same for a file, before it is read.
    fn check_granted_file(&self, path: &std::path::Path) -> Result<(), EngineError> {
        if self.granted.is_none() {
            return Ok(());
        }
        self.check_granted(&file_library(path)?)
    }

    /// Whether `other` shows the same libraries, whatever is read next.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    pub(crate) fn settings_path(&self) -> Option<&std::path::Path> {
        self.online_settings.as_deref()
    }

    /// Check the current, usable setting at the point of a request.
    pub fn online_actions_enabled(&self) -> bool {
        self.online_settings.as_deref().is_some_and(|path| {
            crate::settings::load(path)
                .cites()
                .is_ok_and(|settings| settings.portable.online_actions())
        })
    }

    pub(crate) fn online_permission(&self, cancel: &Cancellation) -> Result<&std::path::Path, EngineError> {
        cancel.check()?;
        self.online_settings
            .as_deref()
            .filter(|_| self.online_actions_enabled())
            .ok_or_else(crate::online::off)
    }

    pub fn check_online_actions(&self, cancel: &Cancellation) -> Result<(), EngineError> {
        self.online_permission(cancel).map(|_| ())
    }

    /// Refused while `service`, or every online action, is switched off.
    pub fn check_online_service(
        &self,
        service: ibis_core::contract::settings::OnlineService,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.online_http(cancel)?.require(service)
    }

    /// What online checks last found, when this engine has a settings profile.
    pub(crate) fn online_status(&self) -> Option<Arc<crate::online::status::Status>> {
        self.online_settings.as_deref().map(crate::online::status::read)
    }

    pub(crate) fn online_http(&self, cancel: &Cancellation) -> Result<crate::online::http::Http, EngineError> {
        use ibis_core::contract::settings::OnlineService;
        let path = self.online_permission(cancel)?;
        let services = crate::settings::load(path)
            .cites()
            .map(|settings| {
                let portable = &settings.portable;
                OnlineService::ALL
                    .into_iter()
                    .filter(|service| portable.online_service(*service))
                    .collect()
            })
            .unwrap_or_default();
        #[cfg(test)]
        if let Some(http) = &self.online_test_http {
            return Ok(http.allowing(cancel, services, Some(path)));
        }
        Ok(crate::online::http::Http::shared().allowing(cancel, services, Some(path)))
    }

    /// One-shot callers read files without installing background watches.
    pub fn without_file_watches(mut self) -> Self {
        self.watch_files = false;
        self
    }
    /// Read PDF attachments with `reader`, which starts an `ibis` executable as
    /// a short-lived child for each file. The desktop app never parses a PDF itself.
    pub fn with_pdf_reader(mut self, reader: ibis_sources::pdf::PdfReader) -> Self {
        self.pdf = Some(reader);
        self
    }
    /// The PDF reader this engine was given, if any.
    pub(crate) fn pdf_reader(&self) -> Option<&ibis_sources::pdf::PdfReader> {
        self.pdf.as_ref()
    }
    /// Read documents (manuscripts for `check` and `export`) with `program`,
    /// an `ibis` executable started as `ibis __document` for each file.
    /// The engine never parses a document itself.
    pub fn with_document_reader(mut self, program: std::path::PathBuf) -> Self {
        let reader = ibis_sources::document::DocumentReader::new(program);
        let _ = DOCUMENTS.set(reader.clone());
        self.documents = Some(reader);
        self
    }
    /// Read documents in this process: tests only.
    #[cfg(test)]
    pub(crate) fn with_documents_in_process(mut self) -> Self {
        self.documents = Some(ibis_sources::document::DocumentReader::in_process());
        self
    }
    /// Serve built-in source adapters with `program`, an `ibis` executable
    /// started as `ibis __source NAME` for each read.
    pub fn with_built_in_sources(mut self, program: std::path::PathBuf) -> Self {
        self.built_in_sources = Some(program);
        self
    }
    /// Approve external adapters by name for the lifetime of this engine.
    pub fn with_external_sources(mut self, sources: BTreeMap<String, std::path::PathBuf>) -> Self {
        self.external_sources = Arc::new(sources);
        self
    }
    /// Run source adapters in the caller's working directory.
    pub fn with_source_directory(mut self, directory: Option<std::path::PathBuf>) -> Self {
        self.source_directory = directory;
        self
    }
    #[cfg(test)]
    pub fn with_attachment_text_outside_library(mut self, allowed: bool) -> Self {
        self.attachment_text_outside_library = allowed;
        self
    }
    /// Whether attachment files beyond a library's own folder and Zotero's
    /// folders may be opened, read and packed: the person's setting, read now
    /// so a change applies at once.
    pub(crate) fn outside_library(&self) -> bool {
        #[cfg(test)]
        if self.attachment_text_outside_library {
            return true;
        }
        self.online_settings.as_deref().is_some_and(|path| {
            crate::settings::load(path)
                .cites()
                .is_ok_and(|saved| saved.device.attachment_text_outside_library)
        })
    }
    /// Reuse a session's compiled style when replacing its library.
    pub fn with_formatting(mut self, formatting: Formatting) -> Self {
        self.formatting = formatting;
        self
    }
    pub fn from_snapshot(snapshot: Arc<Snapshot>) -> Self {
        let libraries = snapshot_libraries(&snapshot);
        Self {
            formatting: Formatting::default(),
            shared: Arc::new(Shared::new(Arc::new(State {
                accepted: Arc::new(()),
                text_revision: Arc::new(()),
                zotero_generation: 0,
                zotero_ready: true,
                zotero_reread: false,
                zotero_search: None,
                index: Arc::new(SnapshotIndex::new(snapshot)),
                libraries,
            }))),
            resources: Arc::new(sources::Owners::default()),
            file_loads: None,
            watch_files: true,
            pdf: None,
            documents: None,
            built_in_sources: None,
            external_sources: Arc::default(),
            source_directory: None,
            #[cfg(test)]
            attachment_text_outside_library: false,
            online_settings: None,
            search_client: None,
            zotero_better_bibtex: None,
            for_ai_app: false,
            granted: None,
            #[cfg(test)]
            online_test_http: None,
        }
    }
    /// An isolated IPv4-loopback transport for synthetic clients.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_zotero_port(port: u16) -> Result<Self, EngineError> {
        Self::with_zotero_profile(port, b"")
    }
    /// The same, with `profile` standing for a Zotero profile's data directory.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_zotero_profile(port: u16, profile: &[u8]) -> Result<Self, EngineError> {
        let mut engine = Self::new()?;
        engine.resources = Arc::new(sources::Owners::on_port(port, profile));
        Ok(engine)
    }
    fn state(&self) -> Result<Arc<State>, EngineError> {
        self.shared.state_view()
    }
    /// One reference from the open libraries; anything else is not found.
    pub(crate) fn library_record(&self, item: &ItemSelector) -> Result<Record, EngineError> {
        let state = self.state()?;
        match &select(state.index.snapshot(), &state.libraries, item)?.object {
            LibraryObject::Record(record) => Ok(record.clone()),
            _ => Err(error(ErrorCode::NotFound)),
        }
    }
    pub(crate) fn page_reference(&self, page: &ibis_core::identifier::BrowserPage) -> Option<Arc<SnapshotObject>> {
        let state = self.state().ok()?;
        if state
            .libraries
            .values()
            .any(|library| library.cut_short || library.refresh_error.is_some())
        {
            return None;
        }
        state.index.unique_page(page).cloned()
    }

    pub fn snapshot(&self) -> Result<Arc<Snapshot>, EngineError> {
        Ok(self.state()?.index.snapshot().clone())
    }
    /// Call `wake` whenever the libraries change, while the answer is held.
    pub(crate) fn on_change(&self, wake: impl Fn() + Send + Sync + 'static) -> Arc<dyn Fn() + Send + Sync> {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        self.shared.waiting.recover_lock().push(Arc::downgrade(&wake));
        wake
    }
    /// Publish a library a caller read itself, keeping what the read found:
    /// warnings, damaged and repeated keys, and whether it stopped short, so
    /// lookups answer as they do for a library the engine opened. The engine
    /// holds no source behind it, so it is a snapshot and offers only what its
    /// records can serve: no original entries, attachments or proposals.
    pub fn publish_library(&self, loaded: &ibis_sources::LoadedLibrary) -> Result<(), EngineError> {
        let mut info = sources::info(loaded);
        info.kind = LibraryKind::Snapshot;
        info.capabilities.retain(|capability| !capability.needs_source());
        self.shared.install(info, &loaded.snapshot, None)
    }

    /// The libraries, by name, whose references answer to this key.
    pub fn key_sources(&self, key: &str) -> Result<Vec<String>, EngineError> {
        let state = self.state()?;
        let sources = self.shared.sources.recover_lock();
        let mut names = Vec::new();
        for item in state.index.snapshot().objects() {
            if let LibraryObject::Record(record) = &item.object
                && record.answers_to(key)
                && let Some(info) = state.libraries.get(&record.id.library)
            {
                let name = library_name(info, sources.file_path(&record.id.library).as_deref());
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }
    /// The source's display name, with no parent folder or private URL.
    pub fn picker_library_name(&self, id: &LibraryId) -> Option<String> {
        let state = self.state().ok()?;
        let info = state.libraries.get(id)?;
        let sources = self.shared.sources.recover_lock();
        let name = library_name(info, sources.file_path(id).as_deref());
        Some(crate::picker::library_display_name(info.kind, &name))
    }

    pub fn libraries(&self) -> Result<LibrariesResult, EngineError> {
        Ok(self.libraries_checked()?.value)
    }
    /// The libraries, with the health of every one of them.
    pub fn libraries_checked(&self) -> Result<health::Checked<LibrariesResult>, EngineError> {
        let state = self.state()?;
        Ok(health::Checked {
            source_health: health::SourceHealth::of(state.libraries.values()),
            value: LibrariesResult {
                libraries: state.libraries.values().cloned().collect(),
                zotero_profiles: None,
                zotero_installed: None,
                zotero_groups: None,
                zotero_web: None,
                zotero_web_key_saved: None,
            },
        })
    }
    pub fn search(&self, request: &SearchRequest, cancel: &Cancellation) -> Result<SearchResult, EngineError> {
        cancel.check()?;
        self.accept_web()?;
        self.search_with_total(request, &[], cancel).map(|(result, _)| result)
    }

    /// The CLI may wait for PDF text. Public RPC never waits.
    pub fn one_shot_search(
        &self,
        request: SearchRequest,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        answers::search_result(self.command_search(&request, cancel)?)
            .map(|answer| answer.map_data(|found| Reply::Search(Box::new(found))))
    }

    pub(super) fn command_search(
        &self,
        request: &SearchRequest,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        self.command_answer(request, None, cancel)
    }

    /// Use the same ranker for a connected agent, with its attachment grant.
    #[cfg(test)]
    pub(crate) fn search_for_agent(
        &self,
        request: &SearchRequest,
        attachments: &BTreeSet<LibraryId>,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        cancel.check()?;
        self.accept_web()?;
        self.search_with_sort(
            request,
            &[],
            cancel,
            SearchTurn {
                access: TextAccess::Agent(attachments),
                ..SearchTurn::default()
            },
        )
        .map(|(result, _)| result)
    }

    pub(crate) fn sample_words(
        &self,
        filters: &str,
        words: &[&str],
        sort: picker::PickerSort,
        chosen: Option<&ItemRef>,
        cancel: &Cancellation,
    ) -> Result<Vec<(usize, Vec<SearchHit>)>, EngineError> {
        let state = self.state()?;
        let stop = || cancel.is_cancelled();
        let reading = query::read(self, &state, filters, SearchScope::default(), cancel)?;
        let scope = SearchScope {
            items: reading.allowed.as_ref(),
            ..Default::default()
        };
        let (content, _) = self.search_content(&state, scope, TextAccess::Local);
        let samples = state
            .index
            .sample_words(&reading.parsed, words, scope, content.as_deref(), sort, chosen, &stop)
            .ok_or(ErrorCode::Cancelled)?;
        let mut groups = Vec::new();
        for (word, (count, hits)) in words.iter().zip(samples) {
            if count == 0 {
                groups.push((0, Vec::new()));
                continue;
            }
            let parsed = ParsedQuery::parse(word, &stop).ok_or(ErrorCode::Cancelled)?;
            let found = hits.iter().map(|hit| (hit.item.object.id(), hit.matched.as_slice()));
            let said = state.index.said(&parsed, found, content.as_deref(), &stop);
            let hits = hits
                .into_iter()
                .zip(said)
                .map(|(hit, said)| SearchHit {
                    attachments: hit.attachments,
                    reference: None,
                    item: hit.item.clone(),
                    title: None,
                    score: hit.score,
                    matched: hit.matched,
                    display: None,
                    typo: false,
                    partial: false,
                    clues: Vec::new(),
                    updates: Vec::new(),
                    dead_link: false,
                    highlight: hit.highlight,
                    said,
                })
                .collect();
            groups.push((count, hits));
            if chosen.is_none() && groups.iter().filter(|(count, _)| *count != 0).count() == 2 {
                break;
            }
        }
        Ok(groups)
    }

    /// Keep the caller's identity with its background reader after the request ends.
    pub fn with_search_client(mut self, path: &std::path::Path, app: Option<&str>, outside: bool) -> Self {
        self.online_settings = Some(path.to_owned());
        self.search_client = Some((app.map(str::to_owned), outside));
        self
    }

    pub fn search_for_mcp(
        &self,
        request: &SearchRequest,
        attachments: &BTreeSet<LibraryId>,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        self.command_answer(request, Some(attachments), cancel)
    }

    pub(crate) fn search_with_total(
        &self,
        request: &SearchRequest,
        locator_labels: &[(String, LocatorTerm)],
        cancel: &Cancellation,
    ) -> Result<(SearchResult, usize), EngineError> {
        self.search_with_sort(request, locator_labels, cancel, SearchTurn::default())
    }

    pub(crate) fn search_with_sort(
        &self,
        request: &SearchRequest,
        locator_labels: &[(String, LocatorTerm)],
        cancel: &Cancellation,
        turn: SearchTurn<'_>,
    ) -> Result<(SearchResult, usize), EngineError> {
        cancel.check()?;
        if request.query.len() > 64 * 1024
            || !(1..=1000).contains(&request.limit)
            || request.context.as_ref().is_some_and(|context| {
                context.app.as_ref().is_some_and(|app| app.id.len() > 512)
                    || context.cited.len() > 4096
                    || context.cited.iter().any(|reference| reference.len() > 128)
            })
            || request.libraries.as_ref().is_some_and(|ids| ids.len() > 1000)
            || [&request.tag, &request.collection]
                .into_iter()
                .flatten()
                .any(|value| value.trim().is_empty() || value.len() > 64 * 1024)
        {
            return Err(error(ErrorCode::BadInput));
        }
        let state = self.state()?;
        if request
            .libraries
            .as_ref()
            .is_some_and(|libraries| libraries.iter().any(|id| !state.libraries.contains_key(id)))
        {
            return Err(error(ErrorCode::NotFound));
        }
        let source_health = health::SourceHealth::of(state.libraries.values().filter(|library| {
            request
                .libraries
                .as_ref()
                .is_none_or(|scope| scope.contains(&library.id))
        }));
        let (items, collections) = search_filters(&state, request, cancel)?;
        let items = match turn.only {
            Some(only) => Some(HashSet::from([only])),
            None => items,
        };
        let base_scope = SearchScope {
            libraries: request.libraries.as_deref(),
            items: items.as_ref(),
        };
        let stop = || cancel.is_cancelled();
        let cancelled = || error(ErrorCode::Cancelled);
        let query::Reading {
            parsed,
            jumped,
            pasted,
            allowed: filtered,
        } = query::read(self, &state, &request.query, base_scope, cancel)?;
        let scope = SearchScope {
            items: filtered.as_ref().or(base_scope.items),
            ..base_scope
        };
        // A locator can follow search terms. It cannot take a field or phrase's value.
        let interpret =
            request.interpret_locator && pasted.is_none() && jumped.is_empty() && parsed.permits_shorthand();
        let shorthand::Reading {
            shorthand,
            media_hits,
            kept_words,
        } = if interpret {
            shorthand::read(&state, request, scope, locator_labels, turn.access, cancel)?
        } else {
            shorthand::Reading::default()
        };
        let mut parsed = match &shorthand {
            Some(read) => ParsedQuery::parse(&read.search, &stop).ok_or_else(cancelled)?,
            None => parsed,
        };
        parsed.apply_picker_sort(turn.sort);
        let jump = !jumped.is_empty();
        let (mut content, unread) = if turn.metadata_only {
            (None, search_content::unfinished(&state, scope, turn.access))
        } else if let Some(deadline) = turn.deadline {
            self.wait_for_content(&state, scope, turn.access, cancel, deadline)?
        } else {
            self.search_content(&state, scope, turn.access)
        };
        if let Some((generation, rejected)) = turn.rejected
            && !rejected.is_empty()
            && let Some(content) = &mut content
            && content.generation == generation
        {
            Arc::make_mut(content).omit_attachments(rejected);
        }
        let (mut hits, total, list) = match (pasted, media_hits) {
            _ if jump => {
                let total = jumped.len();
                (jumped, total, None)
            }
            (Some(list), _) => {
                let total = list.hits.len();
                (
                    list.hits,
                    total,
                    Some(PastedList {
                        missing: list.missing,
                        repeated: list.repeated.into_iter().cloned().collect(),
                        alone: list.alone,
                        public_links: list.public_links,
                    }),
                )
            }
            (None, Some((hits, total))) => (hits, total, None),
            (None, None) => {
                let context = crate::recents::learning::Context {
                    app: turn
                        .context
                        .app
                        .or(request.context.as_ref().and_then(|context| context.app.as_ref())),
                    ..turn.context
                };
                let mut affinities = self.online_settings.as_deref().and_then(|path| {
                    let cited = request
                        .context
                        .as_ref()
                        .map(|context| context.cited.as_slice())
                        .unwrap_or_default();
                    crate::recents::learning::affinities(path, context, state.index.snapshot(), cited)
                });
                // What Zotero's reader showed lately orders equal results too.
                if let Some((reading, _)) = &state.zotero_search {
                    crate::recents::learning::add_reading(
                        &mut affinities,
                        reading.read_times(),
                        crate::service::now_ms() / 1000,
                    );
                }
                let options = SearchOptions {
                    affinities: affinities.as_ref(),
                    content: content.as_deref(),
                    access: turn.access,
                    excluded: turn.excluded,
                };
                let (hits, total) = state
                    .index
                    .search_parsed(&parsed, request.limit + 1, scope, options, &stop)
                    .ok_or_else(cancelled)?;
                (hits, total, None)
            }
        };
        let hint = if jump || list.is_some() {
            None
        } else if parsed.hint.is_some_and(|field| field.kind == FieldKind::Year) {
            Some("y:2019..2021 · y:>2018".into())
        } else {
            let snapshot = state.index.snapshot();
            let hint_items = if parsed.hint.is_some() && parsed.has_terms() {
                let (matching, _) = state
                    .index
                    .search_parsed(
                        &parsed,
                        snapshot.objects().len(),
                        scope,
                        SearchOptions {
                            access: turn.access,
                            ..SearchOptions::default()
                        },
                        &stop,
                    )
                    .ok_or_else(cancelled)?;
                Some(
                    matching
                        .into_iter()
                        .filter(|hit| !hit.partial)
                        .map(|hit| hit.item.object.id())
                        .collect(),
                )
            } else {
                None
            };
            let hint_scope = SearchScope {
                items: hint_items.as_ref().or(scope.items),
                ..scope
            };
            let hints = query::hints(&state, &parsed, hint_scope, cancel)?;
            (!hints.is_empty()).then(|| {
                hints
                    .into_iter()
                    .map(|(name, count)| format!("{name} ({count})"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
        };
        let coverage = if hits.is_empty()
            || unread
                .iter()
                .any(|u| matches!(u.reason, UnreadReason::StillReading | UnreadReason::PartlyRead) || u.count.is_none())
        {
            unread_summary(&unread, crate::catalogue::language())
        } else {
            None
        };
        let has_completions = hint.is_some();
        let hint = match (hint, coverage) {
            (Some(hint), Some(line)) => Some(format!("{hint} · {line}")),
            (hint, line) => hint.or(line),
        };
        let parsed_query = parsed.explanation();
        let ignored = if jump || list.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut parsed.issues)
        };
        let more_matches = list.is_none() && total > request.limit;
        let complete = !more_matches
            && !unread.iter().any(|u| {
                u.reason == UnreadReason::Inventory
                    || (turn.deadline.is_some() || matches!(turn.access, TextAccess::Agent(_)))
                        && matches!(
                            u.reason,
                            UnreadReason::TimedOut | UnreadReason::CouldNotOpen | UnreadReason::StillReading
                        )
            });
        // Check the extra hit as well before it can affect completeness.
        if list.is_none() && turn.rejected.is_none() {
            hits.truncate(request.limit);
        }
        let status = self.online_status();
        let zotero = self.zotero_reading_now();
        let flags = |item: &SnapshotObject| {
            let LibraryObject::Record(record) = &item.object else {
                return (Vec::new(), false);
            };
            let mut updates = ibis_core::identifier::record_doi(record)
                .zip(status.as_deref())
                .and_then(|(doi, status)| crate::online::status::updates(status, &doi))
                .unwrap_or_default();
            // Zotero's own retraction mark stands in while Crossref has said
            // nothing recent, so the flag works offline too.
            if updates.is_empty() && zotero.as_ref().is_some_and(|zotero| zotero.retracted(&record.id)) {
                updates.push(crate::online::WorkUpdate {
                    kind: crate::online::UpdateKind::Retracted,
                    is_notice: false,
                    related_doi: None,
                });
            }
            let Some(status) = status.as_deref() else {
                return (updates, false);
            };
            let dead = record
                .csl
                .get("URL")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|url| crate::online::status::dead(status, url));
            (updates, dead)
        };
        let said = if turn.sentences && !jump && list.is_none() {
            let found = hits.iter().map(|hit| {
                (
                    hit.item.object.id(),
                    if hit.partial { &[][..] } else { &hit.matched[..] },
                )
            });
            state.index.said(&parsed, found, content.as_deref(), &stop)
        } else {
            Vec::new()
        };
        let mut result = SearchResult {
            text_generation: content.as_ref().map_or(0, |c| c.generation),
            closest_passages: vec![],
            unread,
            complete,
            more_matches,
            snapshot: state.index.snapshot().fingerprints().clone(),
            list,
            collections,
            hits: hits
                .into_iter()
                .zip(said.into_iter().chain(std::iter::repeat(None)))
                .map(|(hit, said)| {
                    let (updates, dead_link) = flags(hit.item);
                    SearchHit {
                        reference: turn
                            .deadline
                            .is_some()
                            .then(|| checked_reference(state.index.snapshot(), hit.item)),
                        updates,
                        dead_link,
                        title: plain_title(hit.item),
                        item: hit.item.clone(),
                        score: hit.score,
                        display: request
                            .display
                            .and_then(|language| crate::picker::search_display(hit.item, &hit, language)),
                        matched: hit.matched,
                        typo: hit.typo,
                        partial: hit.partial,
                        clues: hit.clues,
                        highlight: hit.highlight,
                        said,
                        attachments: hit.attachments,
                    }
                })
                .collect(),
            shorthand,
            kept_words,
            parsed_query,
            ignored,
            hint,
            has_completions,
            source_health,
        };
        if let Some(deadline) = turn.deadline
            && std::time::Instant::now() < deadline
            && request.tag.is_none()
            && request.collection.is_none()
            && !matches!(turn.access, TextAccess::Agent(libraries) if libraries.is_empty())
            && let Some(content) = content
            && let Some(query) = result.passage_query(&request.query)
        {
            let matches = query.prepare().and_then(|query| {
                state.index.closest_passages(&query, &content, scope, turn.access, &|| {
                    stop() || std::time::Instant::now() >= deadline
                })
            });
            let snapshot = state.index.snapshot();
            result.closest_passages = matches
                .unwrap_or_default()
                .into_iter()
                .filter_map(|passage| {
                    let item = snapshot.get(&passage.item)?;
                    let record = item.object.as_record()?;
                    let key = record
                        .citation_key()
                        .ok()
                        .flatten()
                        .filter(|key| snapshot.unique_key_owner(key) == Some(&passage.item))
                        .map_or_else(|| passage.item.opaque_reference(), str::to_owned);
                    let row = crate::picker::row(item, Language::English, Default::default())?;
                    Some(PassageSuggestion {
                        attachment: Some(ItemRef {
                            library: passage.item.library.clone(),
                            key: passage.attachment.to_string(),
                        }),
                        reference: checked_reference(snapshot, item),
                        key,
                        near_page: passage.near_page,
                        exact: false,
                        sentence: passage.sentence,
                        note: crate::catalogue::say(Language::English, "search-passages-note", &[]),
                        title: row.title,
                        byline: row.full_byline,
                    })
                })
                .collect();
        }
        // MCP checks its budget after rejecting stale files and dropping the probe.
        if turn.rejected.is_none() {
            ensure_budget(&result)?;
        }
        cancel.check()?;
        Ok((result, total))
    }

    pub fn show(&self, request: &ShowRequest) -> Result<SnapshotObject, EngineError> {
        Ok(self.show_checked(request)?.value)
    }
    /// The object, with the health of the libraries the lookup read.
    pub fn show_checked(&self, request: &ShowRequest) -> Result<health::Checked<SnapshotObject>, EngineError> {
        let state = self.state()?;
        let selected = select(state.index.snapshot(), &state.libraries, &request.item)?;
        ensure_budget(selected)?;
        Ok(health::Checked {
            source_health: consulted(&state, &request.item, &selected.object.id().library),
            value: selected.clone(),
        })
    }
    /// The citation, with the health of every library: finding a key reads them all.
    pub fn cite_keys_checked(
        &self,
        request: &KeyCitationRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CitationResult>, EngineError> {
        Ok(self
            .prepare_consulting(&self.key_citation_request(request, cancel)?, true, cancel)?
            .into_checked())
    }
    fn key_citation_request(
        &self,
        request: &KeyCitationRequest,
        cancel: &Cancellation,
    ) -> Result<CitationRequest, EngineError> {
        cancel.check()?;
        if request.keys.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        ibis_core::citation::check_item_limit(request.keys.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyKeys))?;
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let output = crate::outputs::resolve(&request.output)?;
        let items = request
            .keys
            .iter()
            .map(|key| {
                cancel.check()?;
                let selected = select(snapshot, &state.libraries, &ItemSelector::Key(key.key.clone()))?;
                Ok(CitationItem {
                    expected_cite: Some(selected.fingerprints.cite.clone()),
                    locator: key.locator.clone(),
                    prefix: key.prefix.clone(),
                    suffix: key.suffix.clone(),
                    suppress_author: key.suppress_author,
                    ..CitationItem::new(selected.object.id().clone())
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        Ok(CitationRequest {
            strict: request.strict,
            items,
            keep_order: request.keep_order || matches!(output, OutputSpec::Key { .. } | OutputSpec::Template { .. }),
            output,
            form: request.form,
            input_language: None,
            output_locale: request.output_locale.clone(),
        })
    }
    /// Cite or export records sent with the request (#1539). No library is
    /// opened or changed: the records live only for this call.
    pub fn cite_records(&self, request: &RecordsRequest, cancel: &Cancellation) -> Result<CitationResult, EngineError> {
        self.cite_records_within(request, MAX_RECORDS_BYTES, cancel)
    }
    /// [`Self::cite_records`] with records of up to `max_bytes` in all: a
    /// reference set read from a file is bounded as a file, not a request.
    pub(crate) fn cite_records_within(
        &self,
        request: &RecordsRequest,
        max_bytes: usize,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        cancel.check()?;
        if request.records.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        // Records are far shallower than any transport limit allows, so the
        // same records meet the same limits however they arrive.
        ibis_core::citation::check_item_limit(request.records.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyRecords))?;
        if request.records.iter().any(|record| depth(record) > MAX_RECORD_DEPTH)
            || crate::wire::serialized_size(&request.records, max_bytes).is_err()
        {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let library = LibraryId::digest(b"records sent with a request");
        let read = ibis_sources::request_records(&library, &request.records)
            .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::RejectedRecord))?;
        if read
            .warnings
            .iter()
            .any(|warning| warning.code == ibis_sources::WarningCode::DuplicateKey)
        {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DuplicateRecord));
        }
        // Clean output never leaves a record out without saying so.
        if read.records.len() != request.records.len() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::RejectedRecord));
        }
        cancel.check()?;
        let item = |id: &str| ItemRef {
            library: library.clone(),
            key: format!("record:{id}"),
        };
        let picks: Vec<RecordItem> = match &request.items {
            Some(items) => items.clone(),
            None => read
                .records
                .iter()
                .map(|record| RecordItem {
                    // Exactly one prefix: an id may itself start with `record:`.
                    id: record
                        .id
                        .key
                        .strip_prefix("record:")
                        .unwrap_or(&record.id.key)
                        .to_owned(),
                    ..RecordItem::default()
                })
                .collect(),
        };
        if picks.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        ibis_core::citation::check_item_limit(picks.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyRecordItems))?;
        let snapshot = Arc::new(
            Snapshot::new(read.records.into_iter().map(LibraryObject::Record).collect())
                .map_err(|_| error(ErrorCode::BadInput))?,
        );
        let items = picks
            .into_iter()
            .map(|pick| {
                let id = item(&pick.id);
                let expected_cite = snapshot
                    .get(&id)
                    .ok_or_else(|| error(ErrorCode::NotFound))?
                    .fingerprints
                    .cite
                    .clone();
                Ok(CitationItem {
                    expected_cite: Some(expected_cite),
                    locator: pick.locator,
                    prefix: pick.prefix,
                    suffix: pick.suffix,
                    suppress_author: pick.suppress_author,
                    ..CitationItem::new(id)
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        let output = crate::outputs::resolve(&request.output)?;
        let citation = CitationRequest {
            strict: request.strict,
            items,
            keep_order: matches!(output, OutputSpec::Key { .. } | OutputSpec::Template { .. }),
            output,
            form: request.form,
            input_language: None,
            output_locale: request.output_locale.clone(),
        };
        self.cite_snapshot(
            &receipt::CitationContext {
                source_failure: None,
                snapshot,
                sources: Vec::new(),
                zotero: BTreeMap::new(),
            },
            &citation,
            cancel,
        )
    }
    /// Why records sent with a request would not all be cited: each warning's
    /// `line` is a record's place in the list, from one. Nothing is opened.
    pub fn record_problems(records: &[Value]) -> Vec<SourceWarning> {
        ibis_sources::request_records(&LibraryId::digest(b"records sent with a request"), records).map_or_else(
            |_| vec![SourceWarning::at(ibis_sources::WarningCode::Syntax, None)],
            |read| read.warnings,
        )
    }
    pub fn cite(&self, request: &CitationRequest, cancel: &Cancellation) -> Result<CitationResult, EngineError> {
        self.prepare_citation(request, cancel)
            .map(PreparedCitation::into_result)
    }
    fn cite_snapshot(
        &self,
        context: &receipt::CitationContext,
        request: &CitationRequest,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let resolved = crate::outputs::resolve_request(request)?;
        self.cite_resolved(
            context,
            &resolved,
            CitableFields::new,
            CitationRepresentations::Clipboard,
            cancel,
        )
    }
    fn cite_resolved(
        &self,
        context: &receipt::CitationContext,
        resolved: &crate::outputs::ResolvedRequest,
        project_fields: FieldProjection,
        representations: CitationRepresentations,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let request = &resolved.request;
        let snapshot = &context.snapshot;
        crate::wire::serialized_size(request, crate::protocol::MAX_REQUEST_BYTES)
            .map_err(|_| error(ErrorCode::ResourceLimit))?;
        let key_error = EngineError::citation;
        let is_timestamp = |item: &CitationItem| {
            item.locator
                .as_ref()
                .is_some_and(|locator| locator.term == LocatorTerm::Timestamp)
        };
        // Both marker formats accept only their own fixed locator vocabulary.
        if matches!(
            &request.output,
            OutputSpec::Key {
                syntax, ..
            } if matches!(syntax.as_str(), "ascii-doc" | "scannable-cite")
        ) && request.items.iter().any(is_timestamp)
        {
            return Err(key_error(CitationError::UnsupportedTimestamp));
        }
        let mut result = match &request.output {
            OutputSpec::Key { syntax, .. } if syntax == "scannable-cite" => {
                // Which Zotero library each reference came from is the engine's
                // own record of what it read; an id names one library for good.
                ibis_core::syntax::scannable::cite(snapshot, request, |library| context.zotero.get(library).copied())
                    .map_err(key_error)?
            }
            OutputSpec::Key { .. } => {
                // A .bib that names no dialect is written in the project's.
                let mut named = std::borrow::Cow::Borrowed(request);
                if matches!(&request.output, OutputSpec::Key { syntax, command: None } if syntax == "bibtex") {
                    let libraries: Vec<_> = request.items.iter().map(|pick| &pick.item.library).collect();
                    bibfile::name_dialect(&mut named.to_mut().output, || {
                        self.bib_dialect(None, None, None, libraries.iter().copied())
                    });
                }
                let project_fields: FieldProjection = match &named.output {
                    OutputSpec::Key { syntax, .. } if syntax == "csv" => match representations {
                        CitationRepresentations::Clipboard => CitableFields::for_csv,
                        CitationRepresentations::ReadingList => CitableFields::for_shared_csv,
                    },
                    _ => project_fields,
                };
                ibis_core::syntax::cite_with_fields(snapshot, &named, project_fields).map_err(key_error)?
            }
            OutputSpec::Template { name } => crate::outputs::template(name)
                .ok_or_else(|| error(ErrorCode::Internal))?
                .cite(snapshot, request, project_fields)
                .map_err(key_error)?,
            OutputSpec::Csl { .. } => self.formatted(
                snapshot,
                request,
                cancel,
                resolved.formatted.as_ref().ok_or_else(|| error(ErrorCode::Internal))?,
                project_fields,
                representations,
            )?,
            OutputSpec::Preset { name } if name == crate::outputs::READING_LIST => self
                .formatted(
                    snapshot,
                    request,
                    cancel,
                    resolved.formatted.as_ref().ok_or_else(|| error(ErrorCode::Internal))?,
                    CitableFields::for_shared_file,
                    CitationRepresentations::ReadingList,
                )?
                .plain_only(),
            OutputSpec::Preset { .. } => return Err(error(ErrorCode::Internal)),
        };
        cancel.check()?;
        // A locator loss normally leaves the rest of the citation available.
        // A playback position is required to cite the requested moment.
        if result.losses.iter().any(|loss| {
            loss.field == LossField::Locator
                && loss
                    .item
                    .and_then(|index| request.items.get(index))
                    .is_some_and(is_timestamp)
        }) {
            return Err(key_error(CitationError::UnsupportedTimestamp));
        }
        if representations == CitationRepresentations::Clipboard {
            receipt::attach(&mut result, request, context)?;
        }
        ensure_budget(&result)?;
        Ok(result)
    }
    pub fn dispatch(
        &self,
        method: Method,
        params: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult, EngineError> {
        self.reply(method, params, cancel)?.wire()
    }

    pub fn reply(
        &self,
        method: Method,
        params: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        cancel.check()?;
        crate::protocol::validate_shape(params).map_err(|_| error(ErrorCode::BadInput))?;
        (method.row().route)(self, params, cancel)
    }

    /// Answers one method with typed values: what dispatch does once it has
    /// read the name and the parameters.
    pub fn call<M: crate::method::Row>(
        &self,
        params: M::Params,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<M::Result>, EngineError> {
        cancel.check()?;
        if !M::METHOD.offered() {
            return Err(error(ErrorCode::Usage));
        }
        M::answer(self, params, cancel)
    }
}
/// The libraries a lookup read: every one for a key, the record's own for an id.
fn consulted(state: &State, selector: &ItemSelector, library: &LibraryId) -> health::SourceHealth {
    health::SourceHealth::of(
        state
            .libraries
            .values()
            .filter(|info| matches!(selector, ItemSelector::Key(_)) || &info.id == library),
    )
}
impl State {
    fn with_failure(&self, library: &LibraryId, failure: EngineError) -> Result<Self, EngineError> {
        let mut next = self.clone();
        let info = next
            .libraries
            .get_mut(library)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        info.refresh_error = Some(failure.code);
        info.refresh_reason = failure.reason;
        Ok(next)
    }

    fn same_publication(&self, current: &Self) -> bool {
        Arc::ptr_eq(&self.accepted, &current.accepted)
            && self.zotero_generation == current.zotero_generation
            && self.zotero_ready == current.zotero_ready
    }

    /// Build immutable publication data off the native selection lock.
    fn replacement(
        old: &Self,
        entries: Vec<(LibraryInfo, &Snapshot)>,
        replaced: impl Fn(&LibraryInfo) -> bool,
    ) -> Result<Self, EngineError> {
        if entries.iter().any(|(info, snapshot)| {
            snapshot
                .objects()
                .iter()
                .any(|item| item.object.id().library != info.id)
        }) {
            return Err(error(ErrorCode::BadInput));
        }
        let replaced: std::collections::BTreeSet<_> = old
            .libraries
            .values()
            .filter(|info| replaced(info))
            .map(|info| &info.id)
            .chain(entries.iter().map(|(info, _)| &info.id))
            .collect();
        // Unchanged libraries keep their prepared objects; nothing is re-fingerprinted.
        let combined = old
            .index
            .snapshot()
            .merged_many(
                &entries.iter().map(|(_, snapshot)| *snapshot).collect::<Vec<_>>(),
                |id| !replaced.contains(id),
            )
            .map_err(|_| error(ErrorCode::BadInput))?;
        let combined = Arc::new(combined);
        let read_zotero = entries.iter().any(|(info, _)| info.kind == LibraryKind::Zotero);
        let zotero_ready = old.zotero_ready || read_zotero;
        let mut libraries = old.libraries.clone();
        libraries.retain(|id, _| !replaced.contains(id));
        libraries.extend(entries.into_iter().map(|(info, _)| (info.id.clone(), info)));
        let index = if combined.fingerprints().full == old.index.snapshot().fingerprints().full {
            old.index.clone()
        } else {
            Arc::new(SnapshotIndex::updated(combined, &old.index))
        };
        let next = State {
            accepted: Arc::new(()),
            text_revision: Arc::new(()),
            zotero_generation: old.zotero_generation,
            zotero_ready,
            zotero_reread: old.zotero_reread && !read_zotero,
            zotero_search: old.zotero_search.clone(),
            index,
            libraries,
        };
        Ok(next)
    }
}

impl Shared {
    fn state_view(&self) -> Result<Arc<State>, EngineError> {
        self.state
            .read()
            .map(|state| state.clone())
            .map_err(|_| error(ErrorCode::Internal))
    }
    fn notify(&self) -> Result<(), EngineError> {
        // Index completion can also notify, outside the publication mutex.
        // Keep its view current until it has joined the publication order.
        let _state = self.state.read().map_err(|_| error(ErrorCode::Internal))?;
        self.waiting.recover_lock().retain(|wake| {
            let wake = wake.upgrade();
            if let Some(wake) = &wake {
                wake();
            }
            wake.is_some()
        });
        Ok(())
    }

    fn install(&self, info: LibraryInfo, snapshot: &Snapshot, remove: Option<LibraryId>) -> Result<(), EngineError> {
        self.publish(vec![(info, snapshot)], |old| remove.as_ref() == Some(&old.id), None)
    }
    /// Replace `entries`' own libraries and every one `replaced` matches, in
    /// one publication.
    fn publish(
        &self,
        entries: Vec<(LibraryInfo, &Snapshot)>,
        replaced: impl Fn(&LibraryInfo) -> bool,
        zotero_search: Option<(ibis_sources::zotero_source::ZoteroReading, u16)>,
    ) -> Result<(), EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        let mut next = State::replacement(&old, entries, replaced)?;
        if let Some((reading, port)) = zotero_search {
            if old.zotero_search.as_ref().is_some_and(|(previous, previous_port)| {
                *previous_port == port && previous.same_search_content(&reading)
            }) {
                if Arc::ptr_eq(&next.index, &old.index) {
                    next.text_revision = old.text_revision.clone();
                }
            } else {
                next.zotero_search = Some((Arc::new(reading), port));
            }
        }
        let removed = old.libraries.keys().any(|id| !next.libraries.contains_key(id));
        *self.state.write().map_err(|_| error(ErrorCode::Internal))? = Arc::new(next);
        if removed {
            pdf_search_changed(true);
        }
        self.notify()
    }
    fn begin_zotero_read(&self) -> Result<(), EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        let generation = old
            .zotero_generation
            .checked_add(1)
            .ok_or_else(|| error(ErrorCode::ResourceLimit))?;
        *self.state.write().map_err(|_| error(ErrorCode::Internal))? = Arc::new(State {
            zotero_generation: generation,
            zotero_ready: false,
            ..(*old).clone()
        });
        Ok(())
    }
    /// After a failed read, the last successful one is what Zotero holds as
    /// far as Ibis knows: cite from it again. The generation moved when the
    /// read began, so a copy prepared before it is checked afresh. The next
    /// read is a whole one.
    fn keep_zotero_read(&self) -> Result<(), EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        let mut next = (*old).clone();
        next.zotero_reread = true;
        next.zotero_ready |= old
            .libraries
            .values()
            .any(|library| library.kind == LibraryKind::Zotero);
        *self.state.write().map_err(|_| error(ErrorCode::Internal))? = Arc::new(next);
        self.notify()
    }
    fn failed(&self, library: &LibraryId, failure: impl Into<EngineError>) -> Result<(), EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        *self.state.write().map_err(|_| error(ErrorCode::Internal))? =
            Arc::new(old.with_failure(library, failure.into())?);
        self.notify()
    }
}
/// The deepest a record sent with a request may nest: CSL names and dates
/// need four levels.
const MAX_RECORD_DEPTH: usize = 16;
/// The most JSON the records of one request may take.
const MAX_RECORDS_BYTES: usize = 512 * 1024;
fn depth(value: &Value) -> usize {
    let mut deepest = 0;
    let mut pending = vec![(value, 1)];
    while let Some((value, level)) = pending.pop() {
        deepest = deepest.max(level);
        match value {
            Value::Array(values) => pending.extend(values.iter().map(|value| (value, level + 1))),
            Value::Object(values) => pending.extend(values.values().map(|value| (value, level + 1))),
            _ => {}
        }
    }
    deepest
}
/// Seconds since 1970 now.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn search_filters<'a>(
    state: &'a State,
    request: &SearchRequest,
    cancel: &Cancellation,
) -> Result<(Option<HashSet<&'a ItemRef>>, Vec<CollectionMatch>), EngineError> {
    let tag = request.tag.as_ref().map(|tag| tag.trim().to_lowercase());
    // The resolver folds names and keys, but library IDs are case sensitive.
    let collection = request.collection.as_deref();
    if tag.is_none() && collection.is_none() {
        return Ok((None, Vec::new()));
    }
    let snapshot = state.index.snapshot();
    let mut tagged = HashSet::new();
    let key = query::collection_key;
    for object in snapshot.objects() {
        cancel.check()?;
        let id = object.object.id();
        if request
            .libraries
            .as_ref()
            .is_some_and(|scope| !scope.contains(&id.library))
        {
            continue;
        }
        if let LibraryObject::Tag(found) = &object.object
            && tag.as_ref().is_some_and(|name| *name == found.name.to_lowercase())
        {
            tagged.extend(&found.items);
        }
    }
    let matched = collection.map_or_else(Vec::new, |value| {
        query::collections(state, value, request.libraries.as_deref())
    });
    let choices = if matched.len() > 1 {
        matched
            .iter()
            .map(|found| CollectionMatch {
                key: key(&found.id).to_owned(),
                name: found.name.clone(),
                library: found.id.library.clone(),
                library_name: state.libraries.get(&found.id.library).map_or_else(
                    || "Library".into(),
                    |info| {
                        if info.zotero == Some(ZoteroLibrary::User) {
                            "My Library".into()
                        } else {
                            library_name(info, None)
                        }
                    },
                ),
                parent: found
                    .parent
                    .as_ref()
                    .and_then(|id| snapshot.get(id))
                    .and_then(|parent| match &parent.object {
                        LibraryObject::Collection(parent) => Some(parent.name.clone()),
                        _ => None,
                    }),
            })
            .collect()
    } else {
        Vec::new()
    };
    let items = if collection.is_some() {
        matched
            .into_iter()
            .flat_map(|found| &found.items)
            .filter(|item| tag.is_none() || tagged.contains(*item))
            .collect()
    } else {
        tagged
    };
    Ok((Some(items), choices))
}

fn ensure_budget(value: &impl Serialize) -> Result<(), EngineError> {
    crate::wire::serialized_size(value, crate::protocol::MAX_RESULT_BYTES)
        .map(|_| ())
        .map_err(|_| error(ErrorCode::ResourceLimit))
}
/// A library's file name, or its kind when it has none worth showing.
fn library_name(info: &LibraryInfo, path: Option<&std::path::Path>) -> String {
    if let Some(ZoteroLibrary::Group(id)) = info.zotero {
        return format!("Zotero group {id}");
    }
    if let Some(ibis_core::zotero::WebLibrary::Group(id)) = info.zotero_web {
        return format!("zotero.org group {id}");
    }
    let name: String = path
        .and_then(std::path::Path::file_name)
        .map(|name| name.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .filter(|&ch| !ibis_core::model::is_hidden(ch) && !ch.is_control())
        .take(120)
        .collect();
    if !name.trim().is_empty() {
        return name;
    }
    match info.kind {
        LibraryKind::File => "Bibliography file",
        LibraryKind::Endnote => "EndNote XML",
        LibraryKind::Zotero => "Zotero",
        LibraryKind::Snapshot => "Library",
        LibraryKind::Adapter => "Reference manager",
        LibraryKind::Folder => "PDF folder",
        LibraryKind::ZoteroWeb => "zotero.org",
        LibraryKind::SharedBib => "Shared bibliography",
    }
    .to_owned()
}

fn select<'a>(
    snapshot: &'a Snapshot,
    libraries: &BTreeMap<LibraryId, LibraryInfo>,
    selector: &ItemSelector,
) -> Result<&'a SnapshotObject, EngineError> {
    match selector {
        ItemSelector::Id(id) => snapshot.get(id).ok_or_else(|| error(ErrorCode::NotFound)),
        ItemSelector::Key(key) => {
            if key.len() > 64 * 1024 || key.is_empty() {
                return Err(error(ErrorCode::BadInput));
            }
            let mut matches = snapshot.objects().iter().filter(|item| {
                let LibraryObject::Record(record) = &item.object else {
                    return false;
                };
                record.answers_to(key)
            });
            let found = matches.next().ok_or_else(|| {
                if libraries
                    .values()
                    .any(|library| library.duplicate_keys.contains_key(key))
                {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::DuplicateKey)
                } else if libraries.values().any(|library| library.damaged_keys.contains_key(key)) {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::DamagedEntry)
                } else if libraries.values().any(|library| library.cut_short) {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::LibraryCutShort)
                } else {
                    error(ErrorCode::NotFound)
                }
            })?;
            // Copies of one work in several libraries resolve to the first; only
            // different works make the key ambiguous.
            let LibraryObject::Record(first) = &found.object else {
                unreachable!("only records answer to keys")
            };
            if matches
                .any(|other| !matches!(&other.object, LibraryObject::Record(other) if first.same_work_as(other, key)))
            {
                return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
            }
            Ok(found)
        }
    }
}
pub(crate) fn parameters<T: DeserializeOwned>(params: &Value) -> Result<T, EngineError> {
    let empty = json!({});
    T::deserialize(if params.is_null() { &empty } else { params }).map_err(|_| error(ErrorCode::BadInput))
}
fn value(value: impl Serialize) -> Result<Value, EngineError> {
    serde_json::to_value(value).map_err(|_| error(ErrorCode::Internal))
}
pub(crate) fn error(code: ErrorCode) -> EngineError {
    EngineError::new(code)
}

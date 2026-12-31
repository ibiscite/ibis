//! Typed services retain an immutable snapshot while refresh prepares its replacement.
#[cfg(test)]
use crate::Method;
use crate::request::*;
use ibis_core::{contract::*, search::SnapshotIndex};
pub use ibis_csl::{
    DocumentOptions, LocaleEntry as LocaleInfo, Release as UpstreamRelease, StyleEntry as StyleInfo,
    StylePage as StylesResult,
};
use ibis_os::sync::MutexExt;
pub use ibis_sources::FileLoads;
pub use ibis_sources::{SourceCapability, SourceWarning, WarningCause, WarningCode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::{
    collections::{BTreeMap, BTreeSet},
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
use answers::ensure_budget;
pub(crate) use answers::parameters;
pub use answers::{DispatchResult, MethodSchema};
mod cite;
mod records;
pub(crate) use records::plain_title;
pub use records::{REFERENCE_CHECK, Shown, checked_reference};
use records::{consulted, select};
mod search;
pub use search::{CollectionMatch, PassageSuggestion, PastedList, SearchDisplay, SearchHit, SearchResult};
pub(crate) use search::{SearchTurn, decisive};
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
pub(crate) use document::CitedInField;
pub use document::{
    CheckRequest, CheckResult, Checked as DocumentChecked, CitationPlace, CitedRevision, CorrectedCite, ExportRequest,
    ExportResult, Field, FieldCite, FieldEdit, FieldIndent, FieldSet, FieldsAnswer, FieldsApp, FieldsRefusal,
    FieldsRequest, FieldsResult, Finding, FormatIssue, FormatIssueKind, FormatRefusal, FormatReport, FormatRequest,
    FormatResult, HeadingEdit, KeptField, KeptReason, ManuscriptKind, MissingHelp, MoveStep, PageCorrection,
    PagesRefusal, PagesRequest, PagesResult, PagesReview, PagesWritten, PlacementRequest, PlacementResult,
    Problem as DocumentProblem, QuotedFile, ReferenceSetEdit, ReferenceSetRequest, ReferenceSetResult, ReviewRequest,
    Revision, RevisionChange, RevisionReview, SetOffer, SpacedCitation, UnresolvedPage, UnresolvedReason, Which,
    WithoutPdf, WordInsertion, WordParagraph, WordPlacement, WordSelection, WordStep, bibliography_files,
    citation_spaces, missing_work, plan_placement, plan_word_placement,
};
pub(crate) use document::{DocumentCheck, OnlineDocument, OpenMark, Read as DocumentRead};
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
    /// The last references of a file, in its order.
    #[serde(skip)]
    #[schemars(skip)]
    pub last: Vec<ItemRef>,
    /// How Zotero was read, set when the read was published; diagnostics only.
    #[serde(skip)]
    #[schemars(skip)]
    pub zotero_read: Option<ibis_core::contract::diagnostics::ZoteroRead>,
}
/// A key several entries share, of which the first answers, as in LaTeX.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatedKey {
    pub key: String,
    /// Where each of its entries starts.
    pub lines: Vec<usize>,
}

impl LibraryInfo {
    /// The lines of the entries that share `key`.
    pub(crate) fn repeated_lines(&self, key: &str) -> Vec<usize> {
        let entries = self.duplicate_keys.get(key).into_iter().flatten();
        entries.filter_map(|warning| warning.line).collect()
    }

    /// `key`, if several entries share it and the first one answers.
    pub fn repeated(&self, key: &str) -> Option<RepeatedKey> {
        let first = self.duplicate_keys.get(key)?.first()?;
        (first.code == ibis_sources::WarningCode::RepeatedKey).then(|| RepeatedKey {
            key: key.to_owned(),
            lines: self.repeated_lines(key),
        })
    }

    /// The repeated keys whose later entries, which no search finds, hold every word.
    pub fn repeated_with(&self, words: &str) -> impl Iterator<Item = RepeatedKey> {
        let words = ibis_core::same_paper::words(words);
        self.repeats.iter().filter_map(move |work| {
            let key = work.key.as_deref()?;
            let said = [Some(key), work.title.as_deref(), work.year.as_deref()];
            let said: Vec<_> = said
                .into_iter()
                .flatten()
                .chain(work.authors.iter().map(String::as_str))
                .collect();
            let said = ibis_core::same_paper::words(&said.join(" "));
            (!words.is_empty() && words.iter().all(|word| said.contains(word)))
                .then(|| self.repeated(key))
                .flatten()
        })
    }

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
            last: vec![],
            zotero_read: None,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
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
pub use crate::method::Reply;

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
/// How this process reads documents, for what has no [`Engine`] at hand.
static DOCUMENTS: std::sync::OnceLock<ibis_sources::document::DocumentReader> = std::sync::OnceLock::new();

pub(crate) fn document_reader() -> Option<ibis_sources::document::DocumentReader> {
    #[cfg(test)]
    let _ = DOCUMENTS.set(ibis_sources::document::DocumentReader::in_process());
    DOCUMENTS.get().cloned()
}

#[derive(Clone)]
pub struct Engine {
    demo_profile: Option<Arc<std::fs::File>>,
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
    /// That app's name in the settings, where it has one.
    ai_app: Option<String>,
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
        let demo_profile = ibis_os::paths::config_dir()
            .map(|folder| crate::demo::pin(&folder))
            .transpose()
            .map_err(|_| error(ErrorCode::SourceUnavailable))?
            .flatten();
        crate::preview::recover();
        crate::demo::recover();
        reading::recover_shares();
        let _ = crate::home::clear_old_packs();
        let mut engine = Self::empty()?;
        engine.demo_profile = demo_profile.map(Arc::new);
        Ok(engine)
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

    /// The name the settings know that app by.
    pub fn named(mut self, app: Option<&str>) -> Self {
        self.ai_app = app.map(str::to_owned);
        self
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
        let http = crate::online::http::Http::shared();
        #[cfg(test)]
        let http = self.online_test_http.as_deref().unwrap_or(http);
        let http = http.allowing(cancel, services, Some(path));
        Ok(if self.for_ai_app {
            http.for_ai_app(self.ai_app.as_deref())
        } else {
            http
        })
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
            demo_profile: None,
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
            ai_app: None,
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

    pub fn libraries(&self) -> Result<LibrariesResult, EngineError> {
        Ok(self.libraries_checked()?.value)
    }
    /// The libraries, with the health of every one of them.
    pub fn libraries_checked(&self) -> Result<health::Checked<LibrariesResult>, EngineError> {
        self.listing(LibrariesResult::default())
    }

    fn listing(&self, mut value: LibrariesResult) -> Result<health::Checked<LibrariesResult>, EngineError> {
        let state = self.state()?;
        value.libraries = state.libraries.values().cloned().collect();
        value.zotero_installed = value
            .zotero_profiles
            .is_some()
            .then(ibis_sources::zotero_source::installed);
        Ok(health::Checked {
            source_health: health::SourceHealth::of(state.libraries.values()),
            value,
        })
    }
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

pub(crate) fn error(code: ErrorCode) -> EngineError {
    EngineError::new(code)
}

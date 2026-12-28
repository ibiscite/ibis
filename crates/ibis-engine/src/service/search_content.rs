//! Publish searchable text and the remaining PDF counts together.
mod cache;
pub(crate) use cache::observe_library;

use super::*;
use ibis_core::search::{Passage, SearchContent};
use ibis_sources::{
    pdf::Refusal,
    zotero_source::{LocalZotero, SearchOrigin, SearchRead, SearchUse, ZoteroReading},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

// A settings save retires the in-memory result even when the library
// snapshot itself did not change.
const RECHECK: Duration = Duration::from_secs(3);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static SETTINGS: AtomicU64 = AtomicU64::new(0);
pub(crate) fn pdf_search_changed(clear: bool) {
    SETTINGS.fetch_add(1, Ordering::Release);
    if clear {
        cache::clear();
    }
}

/// Why a group of PDFs was not looked in during a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnreadReason {
    StillReading,
    Inventory,
    OutsideLibrary,
    SwitchedOff,
    TooLarge,
    CouldNotOpen,
    CloudOnly,
    Missing,
    SearchLimit,
    TimedOut,
    PartlyRead,
}

fn refusal(reason: Refusal) -> UnreadReason {
    match reason {
        Refusal::TooLarge => UnreadReason::TooLarge,
        Refusal::CloudOnly => UnreadReason::CloudOnly,
        Refusal::Missing => UnreadReason::Missing,
        Refusal::TimedOut => UnreadReason::TimedOut,
        _ => UnreadReason::CouldNotOpen,
    }
}

/// PDFs a search did not look in, grouped by reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnreadPdfs {
    pub reason: UnreadReason,
    /// Absent for AI apps when reading is switched off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

/// One short localized line explaining which PDFs were not searched.
pub fn unread_summary(unread: &[UnreadPdfs], language: Language) -> Option<String> {
    if unread.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(unread.len());
    for entry in unread {
        let Some(count @ 1..) = entry.count else { continue };
        let id = match entry.reason {
            UnreadReason::Inventory => "search-unread-inventory",
            UnreadReason::StillReading => "search-unread-still-reading",
            UnreadReason::TooLarge => "search-unread-too-large",
            UnreadReason::CouldNotOpen => "search-unread-could-not-open",
            UnreadReason::OutsideLibrary => "search-unread-outside-library",
            UnreadReason::SwitchedOff => "search-unread-switched-off",
            UnreadReason::CloudOnly => "search-unread-cloud-only",
            UnreadReason::Missing => "search-unread-missing",
            UnreadReason::SearchLimit => "search-unread-search-limit",
            UnreadReason::TimedOut => "search-unread-timed-out",
            UnreadReason::PartlyRead => "search-unread-partly-read",
        };
        if let Some(part) = crate::catalogue::count_in(language, id, count) {
            parts.push(part);
        }
    }
    let mut lines = Vec::new();
    if !parts.is_empty() {
        lines.push(crate::catalogue::text_in(
            language,
            "search-unread-line",
            None,
            &[("reasons", &parts.join(", "))],
        )?);
    }
    if unread
        .iter()
        .any(|entry| entry.reason == UnreadReason::SwitchedOff && entry.count.is_none())
    {
        lines.push(crate::catalogue::text_in(language, "search-pdfs-skipped", None, &[])?);
    }
    (!lines.is_empty()).then(|| lines.join(" "))
}

/// Empty-result line for an unfinished or partial search; never a plain "No matches".
pub fn no_matches_unread(unread: &[UnreadPdfs], language: Language) -> Option<String> {
    let coverage = unread_summary(unread, language)?;
    let id = if unread.iter().any(|entry| entry.reason == UnreadReason::StillReading) {
        "search-no-matches-reading"
    } else {
        "search-no-matches-partial"
    };
    crate::catalogue::text_in(language, id, None, &[("coverage", &coverage)])
}

#[derive(Clone)]
enum Admitted {
    Zotero(SearchOrigin, Instant),
    File(FileLocation),
}

#[derive(Clone)]
struct FileLocation {
    library: Arc<(PathBuf, ibis_sources::SourceRevision)>,
    original: String,
    read: Option<FileText>,
    stamp: Option<ibis_sources::pdf::PdfStamp>,
}

#[derive(Clone)]
struct FileText {
    path: PathBuf,
    digest: Fingerprint,
}
impl FileText {
    fn key(&self, id: &ItemRef, agent: bool) -> String {
        if agent {
            id.key.clone()
        } else {
            Fingerprint::of_bytes(self.path.as_os_str().as_encoded_bytes())
                .as_str()
                .to_owned()
        }
    }
}

impl FileLocation {
    #[allow(clippy::too_many_arguments)]
    fn index(
        &mut self,
        path: Result<Option<PathBuf>, ibis_sources::SourceError>,
        id: &ItemRef,
        parent: &ItemRef,
        content: &mut SearchContent,
        reader: &ibis_sources::pdf::PdfReader,
        cache: Option<&cache::Session>,
        revision: &Revision,
        stop: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Option<UnreadReason> {
        let agent = revision.allowed.is_some();
        self.stamp = None;
        if let Some(read) = self.read.take() {
            content.remove_attachment(parent, &read.key(id, agent));
        }
        match path {
            Ok(Some(path)) => match cache::pages(cache, id, reader, &path, stop, revision, &mut self.stamp) {
                Ok((read, pages)) => {
                    let key = read.key(id, agent);
                    self.read = Some(read);
                    let pages = pages.iter().map(String::as_str).collect::<Vec<_>>();
                    if !content.add_pdf(parent.clone(), &key, &pages, Some(1), None) {
                        return Some(if agent {
                            UnreadReason::SearchLimit
                        } else {
                            UnreadReason::TooLarge
                        });
                    }
                    // The extractor keeps an empty slot for a scan or a page it couldn't open.
                    pages
                        .iter()
                        .any(|page| !ibis_sources::reading::has_searchable_text(page))
                        .then_some(UnreadReason::PartlyRead)
                }
                Err(reason) if agent => Some(refusal(reason)),
                Err(Refusal::TooLarge) => Some(UnreadReason::TooLarge),
                Err(_) => Some(UnreadReason::CouldNotOpen),
            },
            Err(ibis_sources::SourceError::AttachmentOutsideLibrary) => Some(UnreadReason::OutsideLibrary),
            Ok(None) | Err(ibis_sources::SourceError::Missing) if agent => Some(UnreadReason::Missing),
            Err(ibis_sources::SourceError::OnlineOnly) if agent => Some(UnreadReason::CloudOnly),
            _ => Some(UnreadReason::CouldNotOpen),
        }
    }
}

// An obsolete attachment simply stops matching. A failed read also
// contributes to coverage on the rerank and subsequent searches.
type Failures = BTreeMap<ItemRef, Option<UnreadReason>>;

fn source_refusal(error: ibis_sources::SourceError) -> Refusal {
    use ibis_sources::SourceError;
    match error {
        SourceError::Missing | SourceError::AttachmentOutsideLibrary => Refusal::Missing,
        SourceError::Cancelled | SourceError::TimedOut => Refusal::TimedOut,
        _ => Refusal::Unavailable,
    }
}

fn record_failure(failed: &mut Failures, id: &ItemRef, result: Result<bool, Refusal>) {
    let reason = match result {
        Ok(true) => return,
        Ok(false) | Err(Refusal::Missing | Refusal::NotPdf) => None,
        Err(Refusal::TimedOut) => Some(UnreadReason::TimedOut),
        Err(_) => Some(UnreadReason::CouldNotOpen),
    };
    failed.insert(id.clone(), reason);
}

type Coverage = BTreeMap<ItemRef, (ItemRef, Option<UnreadReason>)>;

// Never accumulate a disabled library’s PDF count, even for a partial or timed-out search.
fn tally(
    totals: &mut BTreeMap<UnreadReason, Option<usize>>,
    access: TextAccess<'_>,
    library: &LibraryId,
    reason: Option<UnreadReason>,
) {
    if matches!(access, TextAccess::Agent(ids) if !ids.contains(library) || reason == Some(UnreadReason::SwitchedOff)) {
        totals.insert(UnreadReason::SwitchedOff, None);
    } else if let Some(reason) = reason {
        *totals.entry(reason).or_default().get_or_insert(0) += 1;
    }
}

fn pending_libraries<'a>(state: &'a State, libraries: Option<&'a [LibraryId]>) -> impl Iterator<Item = &'a LibraryId> {
    state.zotero_search.iter().flat_map(move |(reading, _)| {
        state.libraries.keys().filter(move |id| {
            libraries.is_none_or(|ids| ids.contains(id)) && reading.reads(id) && reading.missing_inventory(id)
        })
    })
}

fn missing_inventory(state: &State, access: TextAccess<'_>, libraries: Option<&[LibraryId]>) -> usize {
    pending_libraries(state, libraries)
        .filter(|id| !matches!(access, TextAccess::Agent(ids) if !ids.contains(*id)))
        .count()
}

// An excluded library never holds up a search. Until its inventory arrives,
// report the permission setting without assuming it contains any PDFs.
fn initial_counts(
    state: &State,
    scope: SearchScope<'_>,
    access: TextAccess<'_>,
) -> BTreeMap<UnreadReason, Option<usize>> {
    let mut totals = BTreeMap::new();
    if let TextAccess::Agent(allowed) = access
        && pending_libraries(state, scope.libraries).any(|id| {
            !allowed.contains(id)
                && scope
                    .items
                    .is_none_or(|items| items.iter().any(|item| &item.library == id))
        })
    {
        totals.insert(UnreadReason::SwitchedOff, None);
    }
    totals
}

fn counts(state: &State, pdfs: &Coverage, scope: SearchScope<'_>, access: TextAccess<'_>) -> Vec<UnreadPdfs> {
    let mut counts = initial_counts(state, scope, access);
    for (parent, reason) in pdfs.values() {
        if scope.libraries.is_some_and(|ids| !ids.contains(&parent.library))
            || scope.items.is_some_and(|items| !items.contains(parent))
        {
            continue;
        }
        tally(&mut counts, access, &parent.library, *reason);
    }
    counts
        .into_iter()
        .map(|(reason, count)| UnreadPdfs { reason, count })
        .collect()
}

pub(super) fn unfinished(state: &State, scope: SearchScope<'_>, access: TextAccess<'_>) -> Vec<UnreadPdfs> {
    let mut totals = initial_counts(state, scope, access);
    let mut count = |library: &LibraryId, key: &str| {
        if scope.libraries.is_some_and(|ids| !ids.contains(library))
            || scope.items.is_some_and(|items| {
                !items.contains(&ItemRef {
                    library: library.clone(),
                    key: key.into(),
                })
            })
        {
            return;
        }
        tally(&mut totals, access, library, Some(UnreadReason::TimedOut));
    };
    for parent in state.index.pdfs().filter_map(|a| a.parent.as_ref()) {
        count(&parent.library, &parent.key);
    }
    if let Some((reading, _)) = &state.zotero_search {
        reading.visit_pdf_attachments(|id, _, parent| count(id, parent));
    }
    let mut unread: Vec<_> = totals
        .into_iter()
        .map(|(reason, count)| UnreadPdfs { reason, count })
        .collect();
    let count = missing_inventory(state, access, scope.libraries);
    if count > 0 {
        unread.push(UnreadPdfs {
            reason: UnreadReason::Inventory,
            count: Some(count),
        });
    }
    unread
}

#[derive(Clone)]
struct Revision {
    // Only the file reader uses the PDF cache. Zotero supplies its own text and highlights.
    file_settings: Option<u64>,
    allowed: Option<BTreeSet<LibraryId>>,
    client: Option<(PathBuf, Option<String>)>,
    outside: bool,
    admitted: Arc<Mutex<BTreeMap<ItemRef, Admitted>>>,
    publication: Weak<()>,
    zotero: Option<Weak<ZoteroReading>>,
}

impl Revision {
    // Grants can change in another process. Never poll settings in the
    // person's worker or inside the extractor's hot cancellation loop.
    fn permitted(&self) -> bool {
        use crate::settings::agent_access;
        use ibis_core::contract::settings::SettingsAttachmentGrant;
        let (Some((path, app)), Some(ids)) = (&self.client, &self.allowed) else {
            return true;
        };
        let app = app.as_deref();
        crate::settings::load_at_once(path).cites().is_ok_and(|saved| {
            saved.device.attachment_text_outside_library == self.outside
                && app.map_or_else(
                    || agent_access::active(saved, None),
                    |id| agent_access::search_enabled(saved, id),
                )
                && ids
                    .iter()
                    .all(|id| agent_access::attachment(saved, app, id).grant == SettingsAttachmentGrant::Remember)
        })
    }

    fn slot<'a>(&self, shared: &'a Shared) -> &'a Mutex<Option<Indexing>> {
        if self.allowed.is_some() {
            &shared.agent_search_content
        } else {
            &shared.search_content
        }
    }

    fn settings_current(&self) -> bool {
        self.file_settings
            .is_none_or(|settings| SETTINGS.load(Ordering::Acquire) == settings)
    }

    fn matches(&self, other: &Self) -> bool {
        self.file_settings == other.file_settings
            && self.allowed == other.allowed
            && self.client == other.client
            && self.outside == other.outside
            && self.publication.ptr_eq(&other.publication)
            && match (&self.zotero, &other.zotero) {
                (Some(previous), Some(current)) => previous.ptr_eq(current),
                (None, None) => true,
                _ => false,
            }
    }
}

pub(super) struct Indexing {
    revision: Revision,
    cancel: Cancellation,
    ready: Option<Arc<SearchContent>>,
    /// Nothing more is to be read.
    whole: bool,
    /// A command can wait for a due check even when no PDF was missing.
    refreshing: bool,
    check_at: Option<Instant>,
    pdfs: Coverage,
    retry: BTreeSet<ItemRef>,
    /// Tells a search that came too early that it can run again.
    wake: Vec<Weak<dyn Fn() + Send + Sync>>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

impl Indexing {
    fn omit_pending(&mut self) {
        if !self.retry.is_empty()
            && let Some(ready) = &mut self.ready
        {
            let content = Arc::make_mut(ready);
            content.omit_attachments(&self.retry);
            content.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn listen(&mut self, wake: &Wake) {
        self.wake.retain(|w| w.strong_count() > 0);
        let listener = Arc::downgrade(wake);
        if !self.wake.iter().any(|w| w.ptr_eq(&listener)) {
            self.wake.push(listener);
        }
    }
}

/// Leave parsing, folding and stemming to the worker after typing rests.
#[derive(Clone)]
pub(crate) struct PassageRequest {
    text: String,
    pub(crate) generation: u64,
    listed: BTreeSet<ItemRef>,
}

impl PassageRequest {
    pub(crate) fn prepare(&self) -> Option<ibis_core::search::PassageQuery> {
        Some(ibis_core::search::PassageQuery::new(&self.text, !self.listed.is_empty())?.excluding(self.listed.clone()))
    }
}

impl SearchResult {
    pub(crate) fn passage_query(&self, text: &str) -> Option<PassageRequest> {
        let guesses = !self.hits.is_empty();
        if text.split_whitespace().nth(if guesses { 7 } else { 2 }).is_none()
            || self.list.is_some()
            || self.shorthand.is_some()
            || self.kept_words
            || !self.ignored.is_empty()
            || self.parsed_query.sort.is_some()
            || self
                .parsed_query
                .terms
                .iter()
                .any(|term| term.field.is_some() || term.phrase || term.negated)
        {
            return None;
        }
        Some(PassageRequest {
            text: text.into(),
            generation: self.text_generation,
            listed: self.hits.iter().map(|hit| hit.item.object.id().clone()).collect(),
        })
    }
}

impl Engine {
    /// The words of `search` that only the PDF of `item` has, to find them in it.
    pub(crate) fn passage(&self, search: &str, item: &ItemRef) -> Option<Passage> {
        let state = self.state().ok()?;
        let content = self
            .search_content(&state, SearchScope::default(), TextAccess::Local)
            .0?;
        state.index.passage(search, item, &content, &|| false)
    }

    /// Ranking may itself have started a refresh. Subscribe under the
    /// publication lock, or arrange a retry if the wake has already passed.
    pub(crate) fn listen_for_words(&self, used: u64, wake: Option<Wake>) -> Option<u64> {
        let mut slot = self.shared.search_content.recover_lock();
        let current = slot.as_mut()?;
        if current.ready.as_ref().map_or(0, |text| text.generation) != used {
            drop(slot);
            if let Some(wake) = wake {
                wake();
            }
        } else if current.whole {
            return None;
        } else if let Some(wake) = wake {
            current.listen(&wake);
        }
        Some(used)
    }

    /// Subscribe to changes and return the generation of an unfinished publication.
    pub(crate) fn words_unread(&self, wake: Option<Wake>) -> Option<u64> {
        let state = self.state().ok()?;
        self.search_content(&state, SearchScope::default(), TextAccess::Local);
        let mut cache = self.shared.search_content.recover_lock();
        let indexing = cache.as_mut().filter(|indexing| {
            !indexing.whole
                && indexing
                    .revision
                    .publication
                    .ptr_eq(&Arc::downgrade(&state.text_revision))
        })?;
        if let Some(wake) = wake {
            indexing.listen(&wake);
        }
        Some(indexing.ready.as_ref().map_or(0, |c| c.generation))
    }

    /// The caller can stop waiting even when an OS read or a transport is
    /// blocked. Only the request is cancelled, never the shared text reader.
    pub(super) fn command_answer(
        &self,
        request: &SearchRequest,
        allowed: Option<&BTreeSet<LibraryId>>,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        let deadline = Instant::now() + Duration::from_secs(5);
        // Give metadata a chance to survive even a blocked final file read.
        // Both attempts end on the original clock.
        for (metadata_only, until) in [(false, deadline - Duration::from_millis(200)), (true, deadline)] {
            cancel.check()?;
            let worker = cancel.child();
            let (send, receive) = mpsc::sync_channel(1);
            let wake = send.clone();
            let _registration = cancel.on_cancel(Arc::new(move || {
                let _ = wake.try_send(None);
            }))?;
            let engine = self.clone();
            let job = worker.clone();
            let query = request.clone();
            let grants = allowed.cloned();
            std::thread::Builder::new()
                .name("ibis-command-search".into())
                .spawn(move || {
                    let result = engine.checked_answer(&query, grants.as_ref(), &job, deadline, metadata_only);
                    let _ = send.try_send(Some(result));
                })
                .map_err(|_| error(ErrorCode::ResourceLimit))?;
            let answer = receive.recv_timeout(until.saturating_duration_since(Instant::now()));
            cancel.check()?;
            if let Ok(Some(result)) = answer
                && Instant::now() < deadline
                && let Some(answer) = result?
            {
                return Ok(answer);
            }
            worker.cancel();
        }

        // Even the metadata ranking ran out of time. Do no more searching.
        let state = self.state()?;
        let libraries = request.libraries.as_deref();
        let scope = SearchScope { libraries, items: None };
        Ok(SearchResult {
            snapshot: state.index.snapshot().fingerprints().clone(),
            complete: false,
            more_matches: false,
            unread: unfinished(&state, scope, allowed.map_or(TextAccess::Local, TextAccess::Agent)),
            source_health: health::SourceHealth::of(
                state
                    .libraries
                    .values()
                    .filter(|l| libraries.is_none_or(|ids| ids.contains(&l.id))),
            ),
            text_generation: 0,
            closest_passages: vec![],
            hits: vec![],
            list: None,
            collections: vec![],
            shorthand: None,
            kept_words: false,
            parsed_query: Default::default(),
            ignored: vec![],
            hint: None,
            has_completions: false,
        })
    }

    /// Wait for the background read of Zotero's attachments and marks.
    /// Subscribe before checking again so a quick publication cannot be missed.
    pub(super) fn wait_for_inventory(
        &self,
        mut state: Arc<State>,
        access: TextAccess<'_>,
        libraries: Option<&[LibraryId]>,
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<Option<Arc<State>>, EngineError> {
        if missing_inventory(&state, access, libraries) > 0 {
            let (send, receive) = mpsc::sync_channel(1);
            let wake = send.clone();
            let _subscription = self.subscribe(move || {
                let _ = send.try_send(());
            })?;
            let _registration = cancel.on_cancel(Arc::new(move || {
                let _ = wake.try_send(());
            }))?;
            loop {
                cancel.check()?;
                state = self.state()?;
                if missing_inventory(&state, access, libraries) == 0 {
                    break;
                }
                if receive
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_err()
                {
                    return Ok(None);
                }
            }
        }
        Ok(Some(state))
    }

    fn checked_answer(
        &self,
        request: &SearchRequest,
        allowed: Option<&BTreeSet<LibraryId>>,
        cancel: &Cancellation,
        deadline: Instant,
        metadata_only: bool,
    ) -> Result<Option<SearchResult>, EngineError> {
        if !metadata_only {
            self.accept_web()?;
        }
        let access = allowed.map_or(TextAccess::Local, TextAccess::Agent);
        let mut state = self.state()?;
        let stale = |state: &State, verify_log| {
            let stop = cancel.clone();
            state.zotero_search.as_ref().is_some_and(|(z, _)| {
                !z.database_current(
                    verify_log,
                    Arc::new(move || stop.is_cancelled() || Instant::now() >= deadline),
                )
            })
        };
        if !metadata_only && stale(&state, false) {
            if self.read_zotero(false, None, None, cancel).is_err() {
                return Ok(None);
            }
            state = self.state()?;
            if stale(&state, false) {
                return Ok(None);
            }
        }
        if !metadata_only {
            let Some(ready) = self.wait_for_inventory(state, access, request.libraries.as_deref(), cancel, deadline)?
            else {
                return Ok(None);
            };
            state = ready;
        }
        // A retry republishes old and fresh attachments together. Only the
        // ones read before this search need another look on a complete miss.
        let started = Instant::now();
        let mut generation = 0;
        let mut rejected = BTreeSet::new();
        loop {
            if Instant::now() >= deadline {
                return Ok(None);
            }
            let excluded = std::cell::RefCell::default();
            let (mut answer, _) = self.search_with_sort(
                request,
                &[],
                cancel,
                SearchTurn {
                    access,
                    deadline: Some(deadline),
                    metadata_only,
                    rejected: allowed.map(|_| (generation, &rejected)),
                    excluded: Some(&excluded),
                    ..Default::default()
                },
            )?;
            if allowed.is_some() {
                if generation != answer.text_generation {
                    generation = answer.text_generation;
                    rejected.clear();
                }
                let mut sources: BTreeMap<_, _> = excluded
                    .into_inner()
                    .into_iter()
                    .map(|id| (id, SearchUse::Exclusion))
                    .collect();
                for hit in &answer.hits {
                    if hit.attachments.is_empty() && hit.matched.contains(&MatchField::Attachment) {
                        return Ok(None);
                    }
                    for key in &hit.attachments {
                        sources.insert(
                            ItemRef {
                                library: hit.item.object.id().library.clone(),
                                key: key.to_string(),
                            },
                            SearchUse::Contributor,
                        );
                    }
                }
                for passage in &answer.closest_passages {
                    let Some(id) = &passage.attachment else { return Ok(None) };
                    sources.insert(id.clone(), SearchUse::Contributor);
                }
                // A suggestion cannot prove there was no exact match.
                // File times and the Zotero inventory can survive a replacement.
                if answer.complete
                    && answer.hits.is_empty()
                    && answer.list.is_none()
                    && rejected.is_empty()
                    && let Some(index) = self.shared.agent_search_content.recover_lock().as_ref()
                    && index.ready.as_ref().is_some_and(|ready| ready.generation == generation)
                {
                    for (id, file) in index.revision.admitted.recover_lock().iter() {
                        let cached = match file {
                            Admitted::Zotero(_, read) => *read <= started,
                            Admitted::File(file) => file.read.is_some(),
                        };
                        if cached && request.libraries.as_ref().is_none_or(|ids| ids.contains(&id.library)) {
                            sources.insert(id.clone(), SearchUse::Contributor);
                        }
                    }
                }
                let failed =
                    self.failed_sources(generation, sources, &rejected, cancel, deadline, |checked, pdf| {
                        checked.index.snapshot().fingerprints() == &answer.snapshot && !stale(checked, pdf)
                    })?;
                let mut slot = self.shared.agent_search_content.recover_lock();
                if generation != 0
                    && slot
                        .as_ref()
                        .and_then(|index| index.ready.as_ref())
                        .is_none_or(|ready| ready.generation != generation)
                {
                    continue;
                }
                let Some(failed) = failed else {
                    drop(slot);
                    if !cancel.is_cancelled() {
                        let _ = self.read_zotero(false, None, None, cancel);
                    }
                    return Ok(None);
                };
                if !failed.is_empty() {
                    let before = rejected.len();
                    for (id, reason) in failed {
                        if let Some(reason) = reason
                            && let Some((_, why)) = slot.as_mut().and_then(|index| index.pdfs.get_mut(&id))
                        {
                            *why = Some(reason);
                        }
                        rejected.insert(id);
                    }
                    if before == rejected.len() {
                        return Ok(None);
                    }
                    continue;
                }
                if !rejected.is_empty()
                    && let Some(index) = slot.as_mut()
                {
                    let mut admitted = index.revision.admitted.recover_lock();
                    for id in rejected {
                        match admitted.get_mut(&id) {
                            Some(Admitted::File(file)) => {
                                if index.pdfs.get(&id).is_some_and(|(_, reason)| reason.is_some()) {
                                    file.stamp = None;
                                    index.check_at = Some(Instant::now());
                                }
                            }
                            Some(Admitted::Zotero(_, _)) => {
                                admitted.remove(&id);
                                index.retry.insert(id);
                            }
                            None => {}
                        }
                    }
                    drop(admitted);
                    index.omit_pending();
                }
                drop(slot);
                if answer.list.is_none() {
                    answer.hits.truncate(request.limit);
                }
                ensure_budget(&answer)?;
            } else if !metadata_only && !self.local_files_current(&answer, request, cancel, started, deadline) {
                // Only metadata can be handed back while a replacement is read.
                return Ok(None);
            } else if !metadata_only && stale(&state, false) {
                let _ = self.read_zotero(false, None, None, cancel);
                return Ok(None);
            }
            return Ok(Some(answer));
        }
    }

    // The picker can replace a row on the next publication. A CLI reply
    // leaves the daemon once, including any sentence and page it names.
    fn local_files_current(
        &self,
        answer: &SearchResult,
        request: &SearchRequest,
        cancel: &Cancellation,
        started: Instant,
        deadline: Instant,
    ) -> bool {
        if answer.text_generation == 0 {
            return true;
        }
        let slot = &self.shared.search_content;
        let same = |index: &Indexing| {
            index
                .ready
                .as_ref()
                .is_some_and(|ready| ready.generation == answer.text_generation)
                && index.revision.settings_current()
        };
        let revision = slot
            .recover_lock()
            .as_ref()
            .filter(|index| same(index))
            .map(|index| index.revision.clone());
        let Some(revision) = revision else { return false };
        let contributors: BTreeSet<&str> = answer
            .hits
            .iter()
            .flat_map(|hit| hit.attachments.iter().map(AsRef::as_ref))
            .chain(
                answer
                    .closest_passages
                    .iter()
                    .filter_map(|passage| Some(passage.attachment.as_ref()?.key.as_str())),
            )
            .collect();
        let miss = answer.complete && answer.hits.is_empty() && answer.list.is_none();
        let files: Vec<_> = revision
            .admitted
            .recover_lock()
            .iter()
            .filter_map(|(id, source)| {
                if request.libraries.as_ref().is_some_and(|ids| !ids.contains(&id.library)) {
                    return None;
                }
                match source {
                    Admitted::File(file) if file.read.is_some() => Some((id.clone(), source.clone())),
                    Admitted::Zotero(SearchOrigin::Desktop(_), read)
                        if *read <= started && (miss || contributors.contains(id.key.as_str())) =>
                    {
                        Some((id.clone(), source.clone()))
                    }
                    _ => None,
                }
            })
            .collect();
        let cancel = cancel.clone();
        let stop = Arc::new(move || cancel.is_cancelled() || Instant::now() >= deadline);
        let Ok(state) = self.state() else { return false };
        if !revision.publication.ptr_eq(&Arc::downgrade(&state.text_revision)) {
            return false;
        }
        let mut zotero = state
            .zotero_search
            .as_ref()
            .map(|(reader, port)| reader.desktop_search_check(*port, stop.clone(), deadline));
        for (id, source) in files {
            if stop() {
                return false;
            }
            if let Admitted::Zotero(SearchOrigin::Desktop(saved), _) = &source {
                if zotero.as_mut().is_some_and(|check| check(&id, saved)) {
                    continue;
                }
                // Discard only this local publication. Its listeners need
                // another turn even if a replacement has not arrived yet.
                let retired = slot.recover_lock().take_if(|index| same(index));
                if let Some(index) = retired {
                    index.cancel.cancel();
                    for listener in index.wake.into_iter().filter_map(|w| w.upgrade()) {
                        listener();
                    }
                }
                return false;
            }
            let Admitted::File(file) = source else { return false };
            let Some(read) = &file.read else { continue };
            let path = file.library.1.attachment_resolver(revision.outside)(&file.original, &*stop);
            if path.as_ref().ok().and_then(|p| p.as_ref()) == Some(&read.path)
                && if miss || !contributors.is_empty() && contributors.contains(read.key(&id, false).as_str()) {
                    ibis_sources::pdf::PdfReader::attachment_snapshot(&read.path, stop.clone())
                        .is_ok_and(|(_, bytes)| Fingerprint::of_bytes(&bytes) == read.digest)
                } else {
                    ibis_sources::pdf::LocalPdf::open_any(&read.path, stop.clone())
                        .is_ok_and(|pdf| Some(pdf.stamp()) == file.stamp)
                }
            {
                continue;
            }
            if let Some(index) = slot.recover_lock().as_mut().filter(|index| same(index)) {
                if let Some(Admitted::File(changed)) = index.revision.admitted.recover_lock().get_mut(&id) {
                    changed.stamp = None;
                }
                index.check_at = Some(Instant::now());
            }
            return false;
        }
        slot.recover_lock().as_ref().is_some_and(same)
    }

    /// Wait for the same background reader as the picker. The deadline and
    /// cancellation belong to this request, not to the shared reader.
    pub(super) fn wait_for_content(
        &self,
        state: &Arc<State>,
        scope: SearchScope<'_>,
        access: TextAccess<'_>,
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<(Option<Arc<SearchContent>>, Vec<UnreadPdfs>), EngineError> {
        // Leave time to rank and check the partial publication.
        let deadline = deadline - Duration::from_millis(500);
        let first = self.search_content(state, scope, access);
        cancel.check()?;
        if first.0.is_none() && !first.1.iter().any(|p| p.reason == UnreadReason::StillReading) {
            return Ok(first);
        }
        let (send, ready) = mpsc::sync_channel(1);
        let wake: Wake = Arc::new(move || {
            let _ = send.try_send(());
        });
        let _registration = cancel.on_cancel(wake.clone())?;
        loop {
            cancel.check()?;
            let slot = match access {
                TextAccess::Agent(_) => &self.shared.agent_search_content,
                TextAccess::Local => &self.shared.search_content,
            };
            let mut cache = slot.recover_lock();
            let Some(current) = cache.as_mut().filter(|c| {
                c.revision.publication.ptr_eq(&Arc::downgrade(&state.text_revision))
                    && c.revision.allowed.as_ref()
                        == match access {
                            TextAccess::Local => None,
                            TextAccess::Agent(ids) => Some(ids),
                        }
                    && c.revision.settings_current()
            }) else {
                return Ok(first);
            };
            let unread = counts(state, &current.pdfs, scope, access);
            if current.whole
                || Instant::now() >= deadline
                || (!current.refreshing && !unread.iter().any(|p| p.reason == UnreadReason::StillReading))
            {
                return Ok((current.ready.clone(), unread));
            }
            current.listen(&wake);
            drop(cache);
            // The first wake can be just Zotero's highlights. Each further
            // publication uses the time left on the same deadline.
            let _ = ready.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
    }

    /// Validate every contributor, including the extra hit used to decide
    /// completeness. A failed source is removed before reranking.
    fn failed_sources(
        &self,
        generation: u64,
        mut sources: BTreeMap<ItemRef, SearchUse>,
        rejected: &BTreeSet<ItemRef>,
        cancel: &Cancellation,
        deadline: Instant,
        database_current: impl FnOnce(&State, bool) -> bool,
    ) -> Result<Option<Failures>, EngineError> {
        let state = self.state()?;
        let decided = !sources.is_empty();
        if generation == 0 {
            return Ok(database_current(&state, false).then(Failures::new));
        }
        let revision = self
            .shared
            .agent_search_content
            .recover_lock()
            .as_ref()
            .filter(|index| {
                index.revision.publication.ptr_eq(&Arc::downgrade(&state.text_revision))
                    && index.revision.settings_current()
                    && index.ready.as_ref().is_some_and(|c| c.generation == generation)
            })
            .map(|index| index.revision.clone());
        let stopped = cancel.clone();
        let stopped: Arc<dyn Fn() -> bool + Send + Sync> =
            Arc::new(move || stopped.is_cancelled() || Instant::now() >= deadline);
        let Some(revision) = revision else {
            return Ok(database_current(&state, decided).then(|| sources.into_keys().map(|id| (id, None)).collect()));
        };
        let outside = revision.outside;
        let mut checked = BTreeMap::new();
        let mut files = Vec::new();
        let mut zotero = state
            .zotero_search
            .as_ref()
            .map(|(z, port)| z.search_check(*port, outside, stopped.clone(), deadline, || revision.permitted()));
        // Availability is independent of the words guessed. Unrelated
        // files get a stamp check and live Zotero shares one inventory.
        for (id, file) in revision.admitted.recover_lock().iter() {
            if !rejected.contains(id) && !matches!(file, Admitted::File(file) if file.read.is_none()) {
                sources.entry(id.clone()).or_insert(SearchUse::Coverage);
            }
        }
        if !revision.permitted() {
            return Ok(database_current(&state, decided).then(|| sources.into_keys().map(|id| (id, None)).collect()));
        }
        let mut verify = |id: &ItemRef, usage: SearchUse| -> Result<bool, Refusal> {
            if revision.allowed.as_ref().is_none_or(|ids| !ids.contains(&id.library)) {
                return Ok(false);
            }
            let admission = revision.admitted.recover_lock().get(id).cloned();
            match admission {
                Some(Admitted::File(file)) => {
                    let Some(read) = file.read else { return Ok(false) };
                    let (library, seen) = file.library.as_ref();
                    let current = *checked
                        .entry(library.clone())
                        .or_insert_with(|| seen.check_current(library, &*stopped).map_err(source_refusal));
                    if !current?
                        || seen.attachment_resolver(outside)(&file.original, &*stopped)
                            .map_err(source_refusal)?
                            .as_ref()
                            != Some(&read.path)
                    {
                        return Ok(false);
                    }
                    let stamp = if usage == SearchUse::Contributor {
                        if !revision.permitted() {
                            return Ok(false);
                        }
                        let (stamp, bytes) =
                            ibis_sources::pdf::PdfReader::attachment_snapshot(&read.path, stopped.clone())?;
                        if Fingerprint::of_bytes(&bytes) != read.digest {
                            // A replacement still needs reading. Only a removed
                            // source can silently disappear from coverage.
                            return Err(Refusal::Unavailable);
                        }
                        stamp
                    } else {
                        file.stamp.ok_or(Refusal::Unavailable)?
                    };
                    files.push((id.clone(), read.path, stamp));
                    Ok(true)
                }
                Some(Admitted::Zotero(SearchOrigin::Agent(file), _)) => {
                    let check = zotero.as_mut().ok_or(Refusal::Unavailable)?;
                    check(id, &file, usage)
                }
                _ => Ok(false),
            }
        };
        let mut failed = Failures::new();
        for (id, &usage) in &sources {
            if stopped() {
                return Ok(None);
            }
            record_failure(&mut failed, id, verify(id, usage));
        }
        if !database_current(&state, decided) {
            return Ok(None);
        }
        // Contributors have had their bytes checked. For exclusions this
        // final stamp comparison is the only open of the PDF.
        for (id, path, stamp) in files {
            if stopped() {
                return Ok(None);
            }
            let result = if revision.permitted() {
                ibis_sources::pdf::LocalPdf::open_any(&path, stopped.clone()).and_then(|pdf| {
                    if pdf.stamp() == stamp {
                        Ok(true)
                    } else {
                        Err(Refusal::Unavailable)
                    }
                })
            } else {
                Ok(false)
            };
            record_failure(&mut failed, &id, result);
        }
        // Only unavailability matters for unrelated files. A stale file
        // that did not affect the result needs no rerank or reindex here.
        failed.retain(|id, reason| reason.is_some() || sources[id] != SearchUse::Coverage);
        cancel.check()?;
        if !Arc::ptr_eq(&state.text_revision, &self.state()?.text_revision) || !revision.settings_current() {
            return Ok(Some(sources.into_keys().map(|id| (id, None)).collect()));
        }
        Ok(Some(failed))
    }

    pub(crate) fn passage_source(
        &self,
        snapshot: &Arc<Snapshot>,
        generation: u64,
    ) -> Option<(Arc<SnapshotIndex>, Arc<SearchContent>)> {
        let state = self.state().ok()?;
        let cache = self.shared.search_content.recover_lock();
        let current = cache.as_ref()?;
        if !Arc::ptr_eq(snapshot, state.index.snapshot())
            || !current
                .revision
                .publication
                .ptr_eq(&Arc::downgrade(&state.text_revision))
            || current.revision.allowed.is_some()
            || !current.revision.settings_current()
        {
            return None;
        }
        Some((
            state.index.clone(),
            current.ready.clone().filter(|c| c.generation == generation)?,
        ))
    }

    pub(super) fn search_content(
        &self,
        state: &Arc<State>,
        scope: SearchScope<'_>,
        access: TextAccess<'_>,
    ) -> (Option<Arc<SearchContent>>, Vec<UnreadPdfs>) {
        let files = state.index.pdfs().next().is_some();
        if !files && state.zotero_search.is_none() {
            return (None, vec![]);
        }
        let enabled = files && self.pdf.is_some();
        let revision = Revision {
            file_settings: enabled.then(|| SETTINGS.load(Ordering::Acquire)),
            admitted: Arc::default(),
            client: match access {
                TextAccess::Agent(_) => self
                    .online_settings
                    .clone()
                    .map(|path| (path, self.search_client.as_ref().and_then(|(app, _)| app.clone()))),
                TextAccess::Local => None,
            },
            outside: matches!(access, TextAccess::Agent(_))
                && self
                    .search_client
                    .as_ref()
                    .map_or_else(|| self.outside_library(), |(_, outside)| *outside),
            allowed: match access {
                TextAccess::Local => None,
                TextAccess::Agent(libraries) => Some(libraries.clone()),
            },
            publication: Arc::downgrade(&state.text_revision),
            zotero: state.zotero_search.as_ref().map(|(reading, _)| Arc::downgrade(reading)),
        };
        let slot = revision.slot(&self.shared);
        let mut cache = slot.recover_lock();
        if let Some(previous) = cache.as_mut()
            && previous.revision.matches(&revision)
        {
            if previous.whole && !previous.retry.is_empty() {
                self.start_read(state, previous, enabled);
            } else if previous.whole
                && previous.check_at.is_some_and(|at| Instant::now() >= at)
                && let Some(ready) = previous.ready.clone()
            {
                previous.check_at = None;
                previous.refreshing = true;
                previous.whole = false;
                let engine = self.clone();
                let revision = previous.revision.clone();
                let cancel = previous.cancel.clone();
                if std::thread::Builder::new()
                    .name("ibis-check-pdfs".into())
                    .spawn(move || engine.refresh_files(revision, cancel, ready))
                    .is_err()
                {
                    previous.whole = true;
                    previous.refreshing = false;
                    previous.check_at = Some(Instant::now() + RECHECK);
                }
            }
            return (previous.ready.clone(), counts(state, &previous.pdfs, scope, access));
        }
        let mut wake = Vec::new();
        if let Some(previous) = cache.as_mut() {
            previous.cancel.cancel();
            wake = std::mem::take(&mut previous.wake);
        }
        let item = |library: &LibraryId, key: &str| ItemRef {
            library: library.clone(),
            key: key.into(),
        };
        if matches!(access, TextAccess::Agent(ids) if ids.is_empty()) {
            *cache = None;
            drop(cache);
            for listener in wake.into_iter().filter_map(|w| w.upgrade()) {
                listener();
            }
            return (None, unfinished(state, scope, access));
        }
        let mut pdfs = Coverage::new();
        for a in state.index.pdfs() {
            if let Some(parent) = &a.parent {
                pdfs.insert(
                    a.id.clone(),
                    (
                        parent.clone(),
                        Some(if enabled {
                            UnreadReason::StillReading
                        } else {
                            UnreadReason::SwitchedOff
                        }),
                    ),
                );
            }
        }
        if let Some((z, _)) = &state.zotero_search {
            z.visit_pdf_attachments(|library, key, parent| {
                pdfs.insert(
                    item(library, key),
                    (item(library, parent), Some(UnreadReason::StillReading)),
                );
            });
        }
        let whole = state.zotero_search.is_none() && (!enabled || pdfs.is_empty());
        let pending = cache.insert(Indexing {
            revision,
            cancel: Cancellation::default(),
            ready: None,
            whole,
            refreshing: false,
            check_at: None,
            pdfs,
            retry: BTreeSet::new(),
            wake,
        });
        if !whole {
            self.start_read(state, pending, enabled);
        }
        let unread = counts(state, &pending.pdfs, scope, access);
        if pending.whole {
            drop(cache);
            self.wake_searches(slot);
        }
        (None, unread)
    }

    fn start_read(&self, state: &Arc<State>, pending: &mut Indexing, enabled: bool) {
        let revision = pending.revision.clone();
        let cancel = pending.cancel.clone();
        let ready = pending.ready.clone();
        let retry = pending.retry.clone();
        pending.whole = false;
        pending.check_at = None;
        for id in &retry {
            if let Some((_, why)) = pending.pdfs.get_mut(id) {
                *why = Some(UnreadReason::StillReading);
            }
        }
        let mut pdfs = pending.pdfs.clone();
        let state = state.clone();
        let engine = self.clone();
        if std::thread::Builder::new()
            .name("ibis-search-text".into())
            .spawn(move || {
                let publish = |mut content: SearchContent, whole, mut pdfs: Coverage| {
                    let permitted = revision.permitted();
                    let mut cache = revision.slot(&engine.shared).recover_lock();
                    if let Some(current) = cache
                        .as_mut()
                        .filter(|current| current.revision.matches(&revision) && current.cancel.same(&cancel))
                    {
                        if !permitted {
                            let wake = std::mem::take(&mut current.wake);
                            *cache = None;
                            drop(cache);
                            cancel.cancel();
                            for listener in wake.into_iter().filter_map(|w| w.upgrade()) {
                                listener();
                            }
                            return;
                        }
                        content.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
                        current.ready = Some(Arc::new(content));
                        // A later batch of local files must not restore a
                        // Zotero result rejected while this worker ran.
                        for id in current.retry.difference(&retry) {
                            if let Some(status) = current.pdfs.get(id) {
                                pdfs.insert(id.clone(), status.clone());
                            }
                        }
                        current.retry.retain(|id| {
                            !retry.contains(id)
                                || matches!(
                                    pdfs.get(id),
                                    Some((_, Some(UnreadReason::CouldNotOpen | UnreadReason::TimedOut)))
                                )
                        });
                        current.omit_pending();
                        current.whole = whole;
                        if whole && enabled && current.check_at.is_none() {
                            current.check_at = Some(Instant::now() + RECHECK);
                        }
                        current.pdfs = pdfs;
                        drop(cache);
                        engine.wake_searches(revision.slot(&engine.shared));
                        let _ = engine.shared.notify();
                    }
                };
                let mut content = ready.as_deref().cloned().unwrap_or_default();
                if revision.allowed.is_none()
                    && let Some((zotero, _)) = &state.zotero_search
                {
                    // These are at hand. The text of every PDF takes a while.
                    zotero.index_marks(&mut content);
                    publish(content.clone(), false, pdfs.clone());
                }
                Self::index_zotero(&state, &mut content, &cancel, &revision, &mut pdfs, &retry);
                if retry.is_empty() {
                    content = engine.index_files(&state, content, &cancel, &revision, &mut pdfs, &|content, pdfs| {
                        publish(content.clone(), false, pdfs.clone());
                    });
                }
                for (_, why) in pdfs.values_mut() {
                    if *why == Some(UnreadReason::StillReading) {
                        *why = Some(if content.has_room() {
                            UnreadReason::CouldNotOpen
                        } else if revision.allowed.is_some() {
                            UnreadReason::SearchLimit
                        } else {
                            UnreadReason::TooLarge
                        });
                    }
                }
                publish(content, true, pdfs);
            })
            .is_err()
        {
            pending.whole = true;
            for (_, why) in pending.pdfs.values_mut() {
                if *why == Some(UnreadReason::StillReading) {
                    *why = Some(UnreadReason::CouldNotOpen);
                }
            }
        }
    }

    // Search starts this pass at most once per interval. The picker keeps
    // its publication until a changed file has been read on this worker.
    fn refresh_files(&self, revision: Revision, cancel: Cancellation, mut ready: Arc<SearchContent>) {
        let (Some(reader), Some(settings)) = (&self.pdf, revision.file_settings) else {
            return;
        };
        let stale = cancel.clone();
        let stop = Arc::new(move || stale.is_cancelled() || SETTINGS.load(Ordering::Acquire) != settings);
        let slot = revision.slot(&self.shared);
        let files = revision
            .admitted
            .recover_lock()
            .iter()
            .filter_map(|(id, file)| {
                if let Admitted::File(file) = file {
                    Some((id.clone(), file.clone()))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let mut changes = Vec::new();
        let mut libraries = BTreeMap::new();
        let mut cache = None;
        for (id, mut file) in files {
            if stop() || !revision.permitted() {
                break;
            }
            let (library, seen) = file.library.as_ref();
            if revision.allowed.is_some()
                && !*libraries
                    .entry(library.clone())
                    .or_insert_with(|| seen.is_current(library))
            {
                continue;
            }
            let path = seen.attachment_resolver(revision.outside)(&file.original, &*stop);
            let current = path.as_ref().ok().and_then(|p| p.as_ref()).and_then(|path| {
                if !revision.permitted() {
                    return None;
                }
                // Only the identity, size and mtime are needed here. The
                // snapshot reader checks the PDF header on an actual change.
                ibis_sources::pdf::LocalPdf::open_any(path, stop.clone())
                    .ok()
                    .map(|pdf| (path, pdf.stamp()))
            });
            let unchanged = match current {
                None => file.read.is_none() && file.stamp.is_none(),
                Some((path, stamp)) => {
                    file.stamp == Some(stamp) && file.read.as_ref().is_none_or(|read| read.path == *path)
                }
            };
            if unchanged {
                continue;
            }
            let observed = current.map(|(_, stamp)| stamp);
            let Some(parent) = slot
                .recover_lock()
                .as_ref()
                .filter(|i| i.cancel.same(&cancel))
                .and_then(|i| i.pdfs.get(&id).map(|(parent, _)| parent.clone()))
            else {
                return;
            };
            let cache = cache.get_or_insert_with(|| {
                let folders = self.shared.sources.recover_lock().file_paths();
                cache::open(&folders)
            });
            let reason = file.index(
                path,
                &id,
                &parent,
                Arc::make_mut(&mut ready),
                reader,
                cache.as_ref(),
                &revision,
                stop.clone(),
            );
            // A malformed replacement may have no PDF snapshot. Avoid
            // repeatedly opening it until its metadata changes again.
            if file.stamp.is_none() && reason == Some(UnreadReason::CouldNotOpen) {
                file.stamp = observed;
            }
            changes.push((id, file, reason));
        }
        let permitted = revision.permitted();
        let mut cache = slot.recover_lock();
        let Some(index) = cache.as_mut().filter(|i| i.cancel.same(&cancel)) else {
            return;
        };
        index.whole = true;
        index.refreshing = false;
        index.check_at = Some(Instant::now() + RECHECK);
        if changes.is_empty() || !permitted || stop() {
            drop(cache);
            self.wake_searches(slot);
            return;
        }
        let mut admitted = revision.admitted.recover_lock();
        for (id, file, reason) in changes {
            if let Some((_, why)) = index.pdfs.get_mut(&id) {
                *why = reason;
            }
            admitted.insert(id, Admitted::File(file));
        }
        drop(admitted);
        Arc::make_mut(&mut ready).generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        index.ready = Some(ready);
        index.omit_pending();
        drop(cache);
        self.wake_searches(slot);
        let _ = self.shared.notify();
    }

    fn wake_searches(&self, slot: &Mutex<Option<Indexing>>) {
        let listeners = slot.recover_lock().as_ref().map(|current| current.wake.clone());
        for wake in listeners.into_iter().flatten().filter_map(|w| w.upgrade()) {
            wake();
        }
    }

    fn index_zotero(
        state: &State,
        content: &mut SearchContent,
        cancel: &Cancellation,
        revision: &Revision,
        pdfs: &mut Coverage,
        retry: &BTreeSet<ItemRef>,
    ) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let stop = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled() || Instant::now() >= deadline)
        };
        if let Some((zotero, port)) = &state.zotero_search {
            zotero.index_search_text(
                LocalZotero::on_port(*port),
                content,
                stop.clone(),
                revision.allowed.as_ref().map(|ids| (ids, revision.outside, retry)),
                &|| revision.permitted(),
                |id, read, file| {
                    if let Some(file) = file {
                        revision
                            .admitted
                            .recover_lock()
                            .insert(id.clone(), Admitted::Zotero(file, Instant::now()));
                    }
                    if let Some((_, why)) = pdfs.get_mut(&id) {
                        *why = match read {
                            SearchRead::Complete => None,
                            SearchRead::Partial => Some(UnreadReason::PartlyRead),
                            SearchRead::OutsideLibrary => Some(UnreadReason::OutsideLibrary),
                            SearchRead::Refused(reason) => Some(refusal(reason)),
                            SearchRead::Budget => Some(UnreadReason::SearchLimit),
                            SearchRead::CouldNotOpen => Some(UnreadReason::CouldNotOpen),
                        };
                    }
                },
            );
        }
    }

    fn index_files(
        &self,
        state: &State,
        mut content: SearchContent,
        cancel: &Cancellation,
        revision: &Revision,
        pdfs: &mut Coverage,
        progress: &dyn Fn(&SearchContent, &Coverage),
    ) -> SearchContent {
        let (Some(reader), Some(settings)) = (&self.pdf, revision.file_settings) else {
            return content;
        };
        // Each local read already has a deadline. A slow file should not
        // strand every PDF that follows it.
        let cancel = cancel.clone();
        let stop = Arc::new(move || cancel.is_cancelled() || SETTINGS.load(Ordering::Acquire) != settings);
        let mut last = Instant::now();
        let mut due = false;
        let snapshot = state.index.snapshot();
        let mut parents: BTreeMap<PathBuf, BTreeMap<&ItemRef, &SnapshotObject>> = BTreeMap::new();
        let registry = self.shared.sources.recover_lock();
        for attachment in state.index.pdfs() {
            if stop() {
                return content;
            }
            if revision
                .allowed
                .as_ref()
                .is_some_and(|ids| !ids.contains(&attachment.id.library))
            {
                continue;
            }
            if let Some(parent) = attachment.parent.as_ref().and_then(|id| snapshot.get(id))
                && let Some(path) = registry.file_path(&attachment.id.library)
            {
                parents.entry(path).or_default().insert(parent.object.id(), parent);
            }
        }
        let folders = registry.file_paths();
        drop(registry);
        if parents.is_empty() {
            return content;
        }
        let cache = cache::open(&folders);
        let listed = revision.allowed.as_ref().map(|ids| {
            Self::listed_files(state, None)
                .take_while(|_| !stop())
                .filter(|(file, _)| ids.contains(&file.id.library) && file.availability != Availability::Online)
                .map(|(file, _)| &file.id)
                .collect::<BTreeSet<_>>()
        });
        if stop() {
            return content;
        }
        for (library, parents) in parents {
            if stop() || !content.has_room() {
                break;
            }
            let source: Vec<_> = parents
                .values()
                .map(|row| (row.object.id(), &row.fingerprints.full))
                .collect();
            let Ok((seen, attachments)) = ibis_sources::attachment_locations(&library, &source, &*stop, |_, _, _| {})
            else {
                continue;
            };
            let library = Arc::new((library, seen.revision()));
            let resolve = library.1.attachment_resolver(revision.outside);
            for ((parent, _), attachments) in parents.into_iter().zip(attachments) {
                for (key, original) in attachments {
                    if stop() || !content.has_room() {
                        return content;
                    }
                    let id = ItemRef {
                        library: parent.library.clone(),
                        key,
                    };
                    if listed.as_ref().is_some_and(|allowed| !allowed.contains(&id)) {
                        continue;
                    }
                    if !revision.permitted() {
                        return content;
                    }
                    // Publish progress only when another eligible read really follows.
                    if due && pdfs.contains_key(&id) {
                        progress(&content, pdfs);
                        last = Instant::now();
                    }
                    let Some((parent, why)) = pdfs.get_mut(&id) else {
                        continue;
                    };
                    let mut file = FileLocation {
                        library: library.clone(),
                        original,
                        read: None,
                        stamp: None,
                    };
                    let path = resolve(&file.original, &*stop);
                    *why = file.index(
                        path,
                        &id,
                        parent,
                        &mut content,
                        reader,
                        cache.as_ref(),
                        revision,
                        stop.clone(),
                    );
                    revision.admitted.recover_lock().insert(id, Admitted::File(file));
                    due = last.elapsed() >= Duration::from_secs(1);
                }
            }
        }
        content
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod passage_tests {
    use super::*;
    use crate::picker::tests::indexed_birds;

    #[cfg(unix)]
    #[test]
    fn one_shot_search_returns_partial_text_and_the_reader_continues() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let home = crate::test_support::scratch().unwrap();
        let root = home.path();
        let bib = root.join("birds.bib");
        fs::write(
            &bib,
            "@book{a,title={First},file={:a.pdf:PDF}}\n@book{b,title={Second},file={:b.pdf:PDF}}",
        )
        .unwrap();
        let program = root.join("invented-ibis");
        // The first PDF takes long enough to publish progress. Hold the
        // second until the command has returned, without starting a new job.
        fs::write(
            &program,
            r#"#!/bin/sh
cat >/dev/null
if mkdir "$0.first" 2>/dev/null; then
    sleep 1
else
    while [ ! -f "$0.continue" ]; do sleep 0.05; done
fi
printf '{"read":{"pages":1,"labels":null,"text":["Brass lantern"]}}'
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["a.pdf", "b.pdf"] {
            fs::write(root.join(name), b"%PDF-1.7\n").unwrap();
        }
        let reader = ibis_sources::pdf::PdfReader::new(program.clone());
        let engine = Engine::new().unwrap().without_file_watches().with_pdf_reader(reader);
        let cancel = Cancellation::default();
        engine.open_file_id(&bib, &cancel).unwrap();
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let first = engine.command_search(&request, &cancel).unwrap();
        fs::write(program.with_extension("continue"), []).unwrap();
        assert_eq!(first.hits.len(), 1);
        assert_eq!(
            first.unread,
            [UnreadPdfs {
                reason: UnreadReason::StillReading,
                count: Some(1)
            }]
        );
        let next = engine.command_search(&request, &cancel).unwrap();
        assert_eq!(next.hits.len(), 2);
        assert!(next.unread.is_empty());
    }

    #[test]
    fn two_partial_publications_are_distinct_even_with_one_snapshot() {
        let (_home, engine) = indexed_birds("Nesting gulls shelter from winter storms.");
        let request = serde_json::from_value(json!({"query":"nesting gulls shelter"})).unwrap();
        let exact = engine.command_search(&request, &Cancellation::default()).unwrap();
        assert_eq!(exact.hits.len(), 1);
        let snapshot = engine.snapshot().unwrap();
        let old = exact.text_generation;
        {
            // A stale result can request a recheck while the original worker
            // still has pending text. The two readers must never overlap.
            let mut cache = engine.shared.search_content.recover_lock();
            let current = cache.as_mut().unwrap();
            current.whole = false;
            current.check_at = Some(Instant::now());
        }
        assert_eq!(engine.words_unread(None), Some(old));
        {
            let cache = engine.shared.search_content.recover_lock();
            let current = cache.as_ref().unwrap();
            assert!(!current.refreshing && current.check_at.is_some());
        }
        assert!(engine.passage_source(&snapshot, old).is_some());
        let next = GENERATION.fetch_add(1, Ordering::Relaxed);
        {
            let mut cache = engine.shared.search_content.recover_lock();
            Arc::make_mut(cache.as_mut().unwrap().ready.as_mut().unwrap()).generation = next;
        }
        assert_eq!(engine.words_unread(None), Some(next));
        assert!(engine.passage_source(&snapshot, old).is_none());
        assert!(engine.passage_source(&snapshot, next).is_some());
    }

    #[test]
    fn picker_search_notices_a_refresh_finished_before_subscription() {
        let (_home, engine) = indexed_birds("Nesting gulls shelter from winter storms.");
        let request = serde_json::from_value(json!({"query":"nesting gulls shelter"})).unwrap();
        engine.command_search(&request, &Cancellation::default()).unwrap();
        let found = crate::picker::search(
            &engine,
            "nesting gulls shelter",
            &[],
            Language::English,
            Default::default(),
            &Cancellation::default(),
        )
        .unwrap();
        let used = found.generation.unwrap();
        let (send, wake) = mpsc::channel();
        let listener: Wake = Arc::new(move || {
            let _ = send.send(());
        });
        assert!(engine.words_unread(None).is_none());
        // The check started when ranking acquired the publication and
        // finished before the picker could register its interest.
        {
            let mut slot = engine.shared.search_content.recover_lock();
            let index = slot.as_mut().unwrap();
            assert_eq!(index.ready.as_ref().unwrap().generation, used);
            Arc::make_mut(index.ready.as_mut().unwrap()).generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        assert_eq!(engine.listen_for_words(used, Some(listener)), Some(used));
        wake.try_recv().unwrap();
    }

    #[test]
    fn public_search_does_not_join_a_pending_command_wait() {
        let (_home, engine) = indexed_birds("Nesting gulls shelter from winter storms.");
        let cancel = Cancellation::default();
        let query = json!({"query":"The gull nests were sheltered during the winter gales"});
        let request = serde_json::from_value(query.clone()).unwrap();
        // The daemon's one-shot command uses the same wire contract as the CLI.
        let Reply::Search(answer) = engine.one_shot_search(request, &cancel).unwrap().data else {
            panic!()
        };
        assert_eq!(answer.closest_passages.len(), 1);
        let suggestion = serde_json::to_value(&answer.closest_passages[0]).unwrap();
        assert_eq!(suggestion["near_page"], 1);
        assert_eq!(suggestion["exact"], false);
        assert!(suggestion.get("page").is_none());
        {
            let mut cache = engine.shared.search_content.recover_lock();
            let current = cache.as_mut().unwrap();
            current.whole = false;
            for (_, reason) in current.pdfs.values_mut() {
                *reason = Some(UnreadReason::StillReading);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let answer = engine.reply(Method::Search, &query, &cancel).unwrap();
        let Reply::Search(data) = answer.data else { panic!() };
        assert!(data.closest_passages.is_empty());
        assert!(Instant::now() < deadline);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn one(reason: UnreadReason) -> UnreadPdfs {
        UnreadPdfs { reason, count: Some(1) }
    }

    #[test]
    fn unfinished_agent_search_counts_only_permitted_pdfs_in_scope() {
        let home = crate::test_support::scratch().unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let open = |key: &str| {
            let bib = home.path().join(format!("{key}.bib"));
            fs::write(
                &bib,
                format!("@book{{{key},title={{Atlas}},file={{:a.pdf:PDF;:b.pdf:PDF}}}}"),
            )
            .unwrap();
            engine.open_file_id(&bib, &Cancellation::default()).unwrap()
        };
        let allowed = [open("north")];
        open("south");
        let state = engine.state().unwrap();
        let grants = BTreeSet::from(allowed.clone());
        let access = TextAccess::Agent(&grants);
        let unread = unfinished(&state, SearchScope::default(), access);
        assert_eq!(
            json!(unread),
            json!([{"reason":"switched-off"}, {"reason":"timed-out","count":2}])
        );
        let line = no_matches_unread(&unread, Language::English).unwrap();
        assert!(line.contains("2 PDFs") && line.contains("Read files"), "{line}");
        let scope = SearchScope {
            libraries: Some(&allowed),
            items: None,
        };
        assert_eq!(
            json!(unfinished(&state, scope, access)),
            json!([{"reason":"timed-out","count":2}])
        );
    }

    fn check_linked_pdf(engine: Engine, home: &Path, personal_hits: usize) {
        let settings = home.join("settings.json");
        let engine = engine.with_online_settings(settings.clone());
        let cancel = Cancellation::default();
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);

        // Warm the person's index, including the live child inventory.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = engine.search(&request, &cancel).unwrap();
            if reply.hits.len() == personal_hits && !reply.unread.iter().any(|u| u.reason == UnreadReason::StillReading)
            {
                break;
            }
            assert!(Instant::now() < deadline, "personal search did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
        for outside in [false, true, false] {
            fs::write(
                &settings,
                json!({"schema_version":2, "attachment_text":granted, "attachment_text_outside_library":outside})
                    .to_string(),
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let reply = engine.search_for_agent(&request, &granted, &cancel).unwrap();
                if !outside {
                    assert!(reply.hits.is_empty(), "a previous index exposed an outside PDF");
                }
                if !reply.unread.iter().any(|u| u.reason == UnreadReason::StillReading) {
                    assert_eq!(reply.hits.len(), usize::from(outside));
                    let mut expected = Vec::new();
                    if !outside {
                        expected.push(one(UnreadReason::OutsideLibrary));
                    }
                    if personal_hits == 0 {
                        // The second bibliography PDF is past the reader's listing limit.
                        expected.push(one(UnreadReason::CouldNotOpen));
                    }
                    assert_eq!(reply.unread, expected);
                    break;
                }
                assert!(Instant::now() < deadline, "agent indexing did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let previous = engine
            .shared
            .agent_search_content
            .recover_lock()
            .as_ref()
            .unwrap()
            .cancel
            .clone();
        let denied = engine.search_for_mcp(&request, &BTreeSet::new(), &cancel).unwrap();
        assert!(denied.hits.is_empty());
        assert!(previous.is_cancelled());
        assert!(engine.shared.agent_search_content.recover_lock().is_none());
        assert_eq!(engine.search(&request, &cancel).unwrap().hits.len(), personal_hits);
    }

    fn open_live(server: &sources::zotero_fixture::Server) -> Engine {
        let engine = Engine::with_zotero_port(server.port).unwrap();
        let cancel = Cancellation::default();
        engine
            .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
            .unwrap();
        engine
    }

    fn agent_search(engine: &Engine, count: usize) -> SearchResult {
        let cancel = Cancellation::default();
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
        let request = serde_json::from_value(json!({"query":"brass lantern","limit": count})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while missing_inventory(&engine.state().unwrap(), TextAccess::Local, None) != 0 {
            assert!(Instant::now() < deadline, "attachment inventory did not arrive");
            std::thread::sleep(Duration::from_millis(10));
        }
        let denied = engine.search_for_agent(&request, &BTreeSet::new(), &cancel).unwrap();
        assert_eq!(json!(denied.unread), json!([{"reason":"switched-off"}]));
        loop {
            let result = engine.search_for_agent(&request, &granted, &cancel).unwrap();
            if !result
                .unread
                .iter()
                .any(|entry| entry.reason == UnreadReason::StillReading)
            {
                return result;
            }
            assert!(Instant::now() < deadline, "agent index did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn live_agent_search_reuses_the_inventory_for_three_hundred_pdfs() {
        let home = crate::test_support::scratch().unwrap();
        let server = sources::zotero_fixture::Server::with_pdfs(300);
        server.attachment.lock().unwrap()["data"]["filename"] = json!("book.pdf");
        // Only the first file is downloaded. The rest use the same storage root.
        let folder = home.path().join("storage/PDF00000");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("book.pdf"), b"%PDF-1.7\n").unwrap();
        let path = home.path().join("storage/PDFA0001/book.pdf");
        *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(path).unwrap().into());
        let result = agent_search(&open_live(&server), 300);
        assert!(result.unread.is_empty());
        assert_eq!(result.hits.len(), 300);
        let requests = server.requests.lock().unwrap();
        let calls = |part: &str| requests.iter().filter(|line| line.contains(part)).count();
        assert_eq!(calls("/items?itemType=attachment&"), 1);
        assert_eq!(calls("/children?"), 0);
        assert_eq!(calls("/file/view/url"), 1);
        assert_eq!(calls("/fulltext "), 300);
    }

    fn check_partial_pdf(engine: &Engine) {
        let search = |query: &str| {
            let request = serde_json::from_value(json!({"query":query})).unwrap();
            engine.command_search(&request, &Cancellation::default()).unwrap()
        };
        let hit = search("brass lantern");
        assert_eq!(hit.hits.len(), 1);
        assert_eq!(hit.unread, [one(UnreadReason::PartlyRead)]);
        assert!(hit.hint.is_some());
        let miss = search("periwinkle");
        assert!(miss.hits.is_empty() && !miss.more_matches);
        assert_eq!(miss.unread, hit.unread);
        let line = no_matches_unread(&miss.unread, Language::English).unwrap();
        assert!(line.contains("only partly read"), "{line}");
    }

    #[test]
    fn live_search_reports_partial_pages() {
        for missing in [true, false] {
            let server = sources::zotero_fixture::Server::new();
            if missing {
                server.fulltext.lock().unwrap()["totalPages"] = json!(100);
            } else {
                server.fulltext.lock().unwrap()["content"] = json!("Maps\u{c} — \u{c}Brass lantern");
            }
            let engine = open_live(&server);
            check_partial_pdf(&engine);
            let result = agent_search(&engine, 1);
            assert_eq!(result.hits.len(), 1);
            assert_eq!(result.unread, [one(UnreadReason::PartlyRead)]);
        }
    }

    #[test]
    fn closed_search_reports_partial_pages() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed_with_pages(home.path(), 0, Some("storage:book.pdf"), 100);
        check_partial_pdf(&engine);
    }

    #[test]
    fn live_agent_search_reports_omitted_text_and_missing_files() {
        let server = sources::zotero_fixture::Server::new();
        server.fulltext.lock().unwrap()["content"] = json!(format!("brass lantern {}", " ".repeat(2 * 1024 * 1024)));
        let result = agent_search(&open_live(&server), 1);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.unread, [one(UnreadReason::SearchLimit)]);

        let server = sources::zotero_fixture::Server::new();
        server.attachment.lock().unwrap()["data"]["filename"] = json!("missing.pdf");
        server.fulltext.lock().unwrap()["content"] = json!("");
        let result = agent_search(&open_live(&server), 1);
        assert!(result.hits.is_empty());
        assert_eq!(result.unread, [one(UnreadReason::Missing)]);
    }

    #[test]
    fn live_zotero_agent_search_respects_linked_pdf_permission() {
        let home = crate::test_support::scratch().unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        let server = sources::zotero_fixture::Server::new();
        {
            let mut file = server.attachment.lock().unwrap();
            file["data"]["linkMode"] = json!("linked_file");
            file["data"]["path"] = json!(linked);
        }
        check_linked_pdf(open_live(&server), home.path(), 1);
    }

    fn open_closed(home: &Path, mode: i64, location: Option<&str>) -> Engine {
        open_closed_with_pages(home, mode, location, 1)
    }

    fn open_closed_with_pages(home: &Path, mode: i64, location: Option<&str>, total: u32) -> Engine {
        let engine = sources::tests::invented_profiles(home, 0)().unwrap();
        let data = home.join("library");
        let db = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
        db.execute(
            "INSERT INTO itemAttachments VALUES(14,10,?1,'application/pdf',?2,NULL)",
            rusqlite::params![mode, location],
        )
        .unwrap();
        db.execute("INSERT INTO fulltextItems VALUES(14,1,?1,13,13,1,1)", [total])
            .unwrap();
        drop(db);
        let folder = data.join("storage/FILE0001");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(".zotero-ft-cache"), "Brass lantern").unwrap();
        let open = json!({"action":"open-zotero","profile":"Invented library"});
        engine
            .dispatch(Method::Libraries, &open, &Cancellation::default())
            .unwrap();
        engine
    }

    fn granted_search(engine: &Engine, query: &str) -> SearchResult {
        let cancel = Cancellation::default();
        let allowed = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
        let request = serde_json::from_value(json!({"query":query})).unwrap();
        engine.search_for_mcp(&request, &allowed, &cancel).unwrap()
    }

    #[cfg(unix)]
    fn slow_book(root: &Path) -> (Engine, LibraryId) {
        use std::os::unix::fs::PermissionsExt;
        let bib = root.join("books.bib");
        let padding = "notes.txt;".repeat(99);
        fs::write(&bib, format!("@book{{book,title={{Atlas}},file={{:book.pdf:PDF}}}}\n@book{{maps,title={{Maps}},file={{{padding}unlisted.pdf}}}}")).unwrap();
        fs::write(root.join("book.pdf"), b"%PDF-1.7\n").unwrap();
        let program = root.join("extract");
        // Only one PDF is listed. It crosses the progress interval.
        fs::write(
            &program,
            r#"#!/bin/sh
cat >/dev/null
sleep 1
printf '{"read":{"pages":1,"labels":null,"text":["Amber lantern."]}}'
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
        let granted = engine.open_file_id(&bib, &Cancellation::default()).unwrap();
        (engine, granted)
    }

    #[cfg(unix)]
    #[test]
    fn the_last_slow_pdf_publishes_once_and_survives_the_agent_check() {
        let home = crate::test_support::scratch().unwrap();
        let root = home.path();
        let (engine, granted) = slow_book(root);
        let other = root.join("other.bib");
        fs::write(&other, "@book{other,title={Other},file={:other.pdf:PDF}}").unwrap();
        engine.open_file_id(&other, &Cancellation::default()).unwrap();
        let (send, notified) = mpsc::sync_channel(1);
        let events = engine
            .subscribe(move || {
                let _ = send.try_send(());
            })
            .unwrap();
        let before = events.snapshot().sequence;
        let request = serde_json::from_value(json!({"query":"lantern"})).unwrap();
        let answer = engine
            .search_for_mcp(&request, &BTreeSet::from([granted]), &Cancellation::default())
            .unwrap();
        assert_eq!(
            answer.unread,
            [
                UnreadPdfs {
                    reason: UnreadReason::SwitchedOff,
                    count: None
                },
                one(UnreadReason::CouldNotOpen)
            ]
        );
        notified.recv_timeout(Duration::from_secs(2)).unwrap();
        let after = events.snapshot().sequence;
        assert_eq!(answer.hits.len(), 1);
        assert_eq!(after - before, 1);
    }

    #[cfg(unix)]
    #[test]
    fn search_rechecks_earlier_files_after_slow_reads() {
        let home = crate::test_support::scratch().unwrap();
        let root = home.path();
        let (engine, _) = slow_book(root);
        let answer = granted_search(&engine, "lantern");
        assert_eq!(answer.hits.len(), 1);
        // Replace the first contributor during the last slow check.
        let hit = &answer.hits[0];
        let files = BTreeMap::from([(
            ItemRef {
                library: hit.item.object.id().library.clone(),
                key: hit.attachments[0].to_string(),
            },
            SearchUse::Contributor,
        )]);
        let failed = engine
            .failed_sources(
                answer.text_generation,
                files,
                &BTreeSet::new(),
                &Cancellation::default(),
                Instant::now() + Duration::from_secs(5),
                |_, log| {
                    assert!(log);
                    fs::write(root.join("book.pdf"), b"%PDF-1.7\nreplaced").unwrap();
                    true
                },
            )
            .unwrap();
        assert_eq!(failed.unwrap().len(), 1);
    }

    #[test]
    fn a_metadata_search_still_checks_the_database() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        let answer = granted_search(&engine, "zirconium");
        assert!(!answer.hits.is_empty());
        let failed = engine
            .failed_sources(
                answer.text_generation,
                BTreeMap::new(),
                &BTreeSet::new(),
                &Cancellation::default(),
                Instant::now() + Duration::from_secs(5),
                |_, log| {
                    assert!(!log);
                    false
                },
            )
            .unwrap();
        assert!(failed.is_none());
    }

    #[test]
    fn unverifiable_search_text_is_unread_even_with_metadata_hits() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        assert_eq!(granted_search(&engine, "brass").hits.len(), 1);
        fs::write(home.path().join("library/storage/FILE0001/.zotero-ft-cache"), [0xff]).unwrap();
        for query in ["quartz", "brass", "zirconium"] {
            let answer = granted_search(&engine, query);
            assert_eq!(answer.hits.is_empty(), query != "zirconium");
            assert_eq!(answer.unread, [one(UnreadReason::CouldNotOpen)], "{query}");
            assert!(!answer.complete, "{query}");
        }
    }

    #[test]
    fn warm_search_checks_999_exclusions_without_reading_the_pdfs() {
        let dir = crate::test_support::scratch().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bib = root.join("papers.bib");
        let records = (0..1000)
            .map(|n| format!("@book{{p{n},title={{Atlas {n}}},file={{p{n}.pdf}}}}\n"))
            .collect::<String>();
        fs::write(&bib, records).unwrap();
        let settings = root.join("settings.json");
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_search_client(&settings, None, false);
        let cancel = Cancellation::default();
        let library = engine.open_file_id(&bib, &cancel).unwrap();
        fs::write(
            &settings,
            json!({"schema_version":2,"attachment_text":[library]}).to_string(),
        )
        .unwrap();
        let allowed = BTreeSet::from([library]);
        engine.search_content(
            &engine.state().unwrap(),
            SearchScope::default(),
            TextAccess::Agent(&allowed),
        );
        // Seed only the extraction results. Keep the real paths, stamps, grants and ranker.
        let (seen, _) = ibis_sources::attachment_locations(&bib, &[], &|| false, |_, _, _| {}).unwrap();
        let library = Arc::new((bib, seen.revision()));
        let mut content = SearchContent::default();
        {
            let mut slot = engine.shared.agent_search_content.recover_lock();
            let index = slot.as_mut().unwrap();
            assert_eq!(index.pdfs.len(), 1000);
            let mut admitted = index.revision.admitted.recover_lock();
            for (id, (parent, why)) in &mut index.pdfs {
                let original = format!("{}.pdf", parent.key.strip_prefix("record:").unwrap());
                let path = root.join(&original);
                let shown = parent.key == "record:p0";
                let words = if shown { "coastal" } else { "coastal survey" };
                let bytes = b"%PDF-1.7\n";
                fs::write(&path, bytes).unwrap();
                let stamp = ibis_sources::pdf::LocalPdf::open_any(&path, Arc::new(|| false))
                    .unwrap()
                    .stamp();
                // A digest check on any exclusion would reject it.
                let digest = Fingerprint::of_bytes(if shown { bytes } else { b"stale" });
                admitted.insert(
                    id.clone(),
                    Admitted::File(FileLocation {
                        library: library.clone(),
                        original,
                        stamp: Some(stamp),
                        read: Some(FileText { path, digest }),
                    }),
                );
                content.add_pdf(parent.clone(), &id.key, &[words], Some(1), None);
                *why = None;
            }
            content.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
            index.ready = Some(Arc::new(content));
        }
        let request = serde_json::from_value(json!({"query":"coastal -survey","limit":1})).unwrap();
        let start = Instant::now();
        let answer = engine.search_for_mcp(&request, &allowed, &cancel).unwrap();
        let elapsed = start.elapsed();
        eprintln!("warm exclusion search {elapsed:?}");
        assert!(answer.complete && answer.unread.is_empty());
        assert_eq!(answer.hits.len(), 1);
        assert_eq!(answer.hits[0].item.object.id().key, "record:p0");
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
        let slot = engine.shared.agent_search_content.recover_lock();
        let admitted = slot.as_ref().unwrap().revision.admitted.recover_lock();
        assert_eq!(admitted.len(), 1000);
        assert!(
            admitted
                .values()
                .all(|file| matches!(file, Admitted::File(f) if f.stamp.is_some()))
        );
    }

    #[test]
    fn closed_search_rechecks_indexed_words_without_a_download() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        assert_eq!(granted_search(&engine, "brass lantern").hits.len(), 1);
        fs::write(
            home.path().join("library/storage/FILE0001/.zotero-ft-cache"),
            "Azure glacier",
        )
        .unwrap();
        let reader = engine
            .shared
            .agent_search_content
            .recover_lock()
            .as_ref()
            .unwrap()
            .cancel
            .clone();
        let stale = granted_search(&engine, "brass lantern");
        assert!(stale.hits.is_empty() && !stale.complete);
        assert_eq!(stale.unread, [one(UnreadReason::CouldNotOpen)]);
        assert!(
            !reader.is_cancelled(),
            "a stale attachment retired the whole publication"
        );
        assert_eq!(granted_search(&engine, "azure glacier").hits.len(), 1);
    }

    #[test]
    fn a_closed_zotero_miss_is_incomplete_until_changed_text_is_read() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        assert_eq!(granted_search(&engine, "brass").hits.len(), 1);
        fs::write(
            home.path().join("library/storage/FILE0001/.zotero-ft-cache"),
            "A new azure glacier",
        )
        .unwrap();
        let miss = granted_search(&engine, "azure");
        assert!(miss.hits.is_empty() && !miss.complete);
        assert_eq!(miss.unread, [one(UnreadReason::CouldNotOpen)]);
        let fresh = granted_search(&engine, "azure");
        assert_eq!(fresh.hits.len(), 1);
        assert!(fresh.complete && fresh.unread.is_empty());
    }

    #[test]
    fn live_search_checks_the_words_that_excluded_a_paper() {
        let server = sources::zotero_fixture::Server::new();
        let engine = open_live(&server);
        assert_eq!(granted_search(&engine, "brass").hits.len(), 1);
        let excluded = granted_search(&engine, "brass -lantern");
        assert!(excluded.hits.is_empty() && excluded.complete);
        server.fulltext.lock().unwrap()["content"] = json!("Brass");
        let changed = granted_search(&engine, "brass -lantern");
        assert!(!changed.complete && !changed.unread.is_empty());
        assert_eq!(granted_search(&engine, "brass -lantern").hits.len(), 1);
    }

    #[test]
    fn live_retry_does_not_vouch_for_the_other_papers_in_the_index() {
        let server = sources::zotero_fixture::Server::with_pdfs(2);
        let engine = open_live(&server);
        assert_eq!(granted_search(&engine, "brass").hits.len(), 2);
        let mut fresh = std::mem::replace(&mut *server.fulltext.lock().unwrap(), json!({}));
        assert!(!granted_search(&engine, "t:REF00001 brass").complete);
        // Paper 1 is retried, but paper 0 quietly changed since its first read.
        fresh["content"] = json!("Azure glacier");
        *server.fulltext.lock().unwrap() = fresh;
        let changed = granted_search(&engine, "t:REF00000 azure");
        assert!(!changed.complete && changed.hits.is_empty());
        assert_eq!(changed.unread, [one(UnreadReason::CouldNotOpen)]);
        assert_eq!(granted_search(&engine, "t:REF00000 azure").hits.len(), 1);
    }

    #[test]
    fn a_live_miss_rechecks_the_warm_index_before_claiming_full_coverage() {
        let server = sources::zotero_fixture::Server::new();
        let engine = open_live(&server);
        assert_eq!(granted_search(&engine, "brass").hits.len(), 1);
        let good = std::mem::replace(&mut *server.fulltext.lock().unwrap(), json!({}));
        let miss = granted_search(&engine, "quartz");
        assert!(miss.hits.is_empty() && !miss.complete);
        assert_eq!(miss.unread, [one(UnreadReason::CouldNotOpen)]);
        *server.fulltext.lock().unwrap() = good;
        let recovered = granted_search(&engine, "quartz");
        assert!(recovered.hits.is_empty() && recovered.complete && recovered.unread.is_empty());
    }

    #[test]
    fn live_search_retries_only_the_unverified_attachment() {
        let server = sources::zotero_fixture::Server::with_pdfs(3);
        let engine = open_live(&server);
        assert_eq!(granted_search(&engine, "brass").hits.len(), 3);
        let good = server.fulltext.lock().unwrap().clone();
        *server.fulltext.lock().unwrap() = json!({});
        let rejected = granted_search(&engine, "t:REF00001 brass");
        assert!(rejected.hits.is_empty());
        assert_eq!(rejected.unread, [one(UnreadReason::CouldNotOpen)]);
        assert!(!rejected.complete);
        let miss = granted_search(&engine, "quartz");
        assert_eq!(miss.unread, rejected.unread);
        assert!(!miss.complete);
        server.requests.lock().unwrap().clear();
        *server.fulltext.lock().unwrap() = good;
        // A metadata hit does not require proving a miss across the other PDFs.
        let next = granted_search(&engine, "atlas");
        assert_eq!(next.hits.len(), 3);
        assert!(next.complete && next.unread.is_empty());
        let calls = server.requests.lock().unwrap();
        let reads: Vec<_> = calls.iter().filter(|r| r.contains("/fulltext ")).collect();
        assert_eq!(reads.len(), 1);
        assert!(reads[0].contains("PDF00001"));
    }

    #[test]
    fn live_search_rechecks_indexed_words() {
        let server = sources::zotero_fixture::Server::new();
        let engine = open_live(&server);
        assert_eq!(granted_search(&engine, "brass lantern").hits.len(), 1);
        server.fulltext.lock().unwrap()["content"] = json!("Azure glacier");
        assert!(granted_search(&engine, "brass lantern").hits.is_empty());
        assert_eq!(granted_search(&engine, "azure glacier").hits.len(), 1);
    }

    #[test]
    fn a_search_rejection_does_not_follow_a_new_publication() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        let answer = granted_search(&engine, "brass lantern");
        let library = answer.hits[0].item.object.id().library.clone();
        let rejected = BTreeSet::from([ItemRef {
            library: library.clone(),
            key: "FILE0001".into(),
        }]);
        let allowed = BTreeSet::from([library]);
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let turn = SearchTurn {
            access: TextAccess::Agent(&allowed),
            rejected: Some((answer.text_generation - 1, &rejected)),
            ..Default::default()
        };
        let (again, _) = engine
            .search_with_sort(&request, &[], &Cancellation::default(), turn)
            .unwrap();
        assert_eq!(again.hits.len(), 1);
    }

    #[test]
    fn closed_search_rejects_relinked_cached_words_before_indexing_and_on_return() {
        for warm in [false, true] {
            let home = crate::test_support::scratch().unwrap();
            let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
            if warm {
                assert_eq!(granted_search(&engine, "brass lantern").hits.len(), 1);
            }
            let data = home.path().join("library");
            let db = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
            db.execute(
                "UPDATE itemAttachments SET linkMode=2, path=?1 WHERE itemID=14",
                [home.path().join("outside.pdf").to_str().unwrap()],
            )
            .unwrap();
            drop(db);
            fs::write(data.join("storage/FILE0001/.zotero-ft-cache"), "Outside telescope").unwrap();
            let query = if warm { "brass lantern" } else { "outside telescope" };
            assert!(granted_search(&engine, query).hits.is_empty(), "warm={warm}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn search_ignores_stamp_only_jobs_even_from_a_different_queue_owner() {
        use ibis_sources::pdf::PdfReader;
        use std::os::unix::fs::PermissionsExt;
        for reopen in [false, true] {
            let home = crate::test_support::scratch().unwrap();
            let root = home.path();
            let bib = root.join("books.bib");
            fs::write(&bib, "@book{book,title={Atlas},file={:book.pdf:PDF}}").unwrap();
            let file = root.join("book.pdf");
            fs::write(&file, b"%PDF-1.7\nOld").unwrap();
            let modified = file.metadata().unwrap().modified().unwrap();
            let program = root.join("extract");
            fs::write(
                &program,
                r#"#!/bin/sh
word=$(tail -n 1)
printf '{"read":{"pages":1,"labels":null,"text":["%s lantern"]}}' "$word"
"#,
            )
            .unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let reader = || PdfReader::new(program.clone()).with_index(root.join("queue"), None);
            let first = reader();
            let index = first.index().unwrap();
            index.enqueue(&file, Arc::new(|| false)).unwrap();
            let end = Instant::now() + Duration::from_secs(10);
            while index.progress().ready == 0 {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(10));
            }
            let reader = if reopen { reader() } else { first };
            fs::write(&file, b"%PDF-1.7\nNew").unwrap();
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(modified)
                .unwrap();
            let engine = Engine::new().unwrap().without_file_watches().with_pdf_reader(reader);
            let cancel = Cancellation::default();
            engine.open_file_id(&bib, &cancel).unwrap();
            let request = serde_json::from_value(json!({"query":"new lantern"})).unwrap();
            assert_eq!(engine.command_search(&request, &cancel).unwrap().hits.len(), 1);
            assert!(granted_search(&engine, "old").hits.is_empty());
        }
    }

    #[test]
    fn live_first_command_waits_for_inventory() {
        let server = sources::zotero_fixture::Server::new();
        server.pause_children.store(true, Ordering::SeqCst);
        let engine = open_live(&server);
        let pause = server.pause_children.clone();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            pause.store(false, Ordering::SeqCst);
        });
        let cancel = Cancellation::default();
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let first = engine.command_search(&request, &cancel).unwrap();
        release.join().unwrap();
        assert_eq!(first.hits.len(), 1);
    }

    #[test]
    fn live_disabled_search_gives_guidance_before_inventory_arrives() {
        let server = sources::zotero_fixture::Server::new();
        server.pause_children.store(true, Ordering::SeqCst);
        let engine = open_live(&server);
        server.wait_for_payload();
        let home = crate::test_support::scratch().unwrap();
        let bib = home.path().join("other.bib");
        fs::write(&bib, "@book{atlas,title={Atlas}}").unwrap();
        let cancel = Cancellation::default();
        let other = engine.open_file_id(&bib, &cancel).unwrap();
        let mut request: SearchRequest = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let granted = BTreeSet::from([other.clone()]);
        for allowed in [&BTreeSet::new(), &granted] {
            let state = engine.state().unwrap();
            assert_eq!(missing_inventory(&state, TextAccess::Local, None), 1);
            assert_eq!(missing_inventory(&state, TextAccess::Agent(allowed), None), 0);
            let answer = engine.search_for_mcp(&request, allowed, &cancel).unwrap();
            assert!(answer.hits.is_empty() && answer.complete);
            assert_eq!(json!(answer.unread), json!([{"reason":"switched-off"}]));
            let line = no_matches_unread(&answer.unread, Language::English).unwrap();
            assert!(line.contains("Remember") && line.contains("Read files"), "{line}");
        }
        request.libraries = Some(vec![other]);
        let scoped = engine.search_for_mcp(&request, &granted, &cancel).unwrap();
        assert!(scoped.unread.is_empty());
    }

    #[test]
    fn live_first_command_reports_an_unfinished_inventory() {
        let server = sources::zotero_fixture::Server::new();
        server.pause_children.store(true, Ordering::SeqCst);
        let engine = open_live(&server);
        let answer = granted_search(&engine, "brass lantern");
        assert!(!answer.complete);
        assert_eq!(answer.unread, [one(UnreadReason::Inventory)]);
    }

    #[test]
    fn a_warm_command_never_quotes_replaced_zotero_text() {
        let server = sources::zotero_fixture::Server::new();
        let home = crate::test_support::scratch().unwrap();
        for live in [true, false] {
            let engine = if live {
                open_live(&server)
            } else {
                open_closed(home.path(), 0, Some("storage:book.pdf"))
            };
            let search = |query: &str| {
                let request = serde_json::from_value(json!({"query":query})).unwrap();
                engine.command_search(&request, &Cancellation::default()).unwrap()
            };
            assert_eq!(search("brass lantern").hits.len(), 1);
            if live {
                server.fulltext.lock().unwrap()["content"] = json!("Azure glacier");
            } else {
                fs::write(
                    home.path().join("library/storage/FILE0001/.zotero-ft-cache"),
                    "Azure glacier",
                )
                .unwrap();
            }
            let stale = search("brass lantern");
            assert!(stale.hits.is_empty() && stale.closest_passages.is_empty() && !stale.complete);
            assert_eq!(search("azure glacier").hits.len(), 1);
        }
    }

    #[test]
    fn live_second_command_joins_the_unfinished_read() {
        let server = sources::zotero_fixture::Server::new();
        server.pause_fulltext.store(true, Ordering::Release);
        let engine = open_live(&server);
        let end = Instant::now() + Duration::from_secs(5);
        while missing_inventory(&engine.state().unwrap(), TextAccess::Local, None) != 0 {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        let cancel = Cancellation::default();
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let first = engine.command_search(&request, &cancel).unwrap();
        assert_eq!(first.unread, [one(UnreadReason::StillReading)]);
        engine
            .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
            .unwrap();
        let pause = server.pause_fulltext.clone();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            pause.store(false, Ordering::Release);
        });
        let next = engine.command_search(&request, &cancel).unwrap();
        release.join().unwrap();
        assert_eq!(next.hits.len(), 1);
        assert_eq!(
            server
                .requests
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.contains("/fulltext "))
                .count(),
            1
        );
    }

    #[test]
    fn search_deadline_includes_the_final_file_check() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:book.pdf"));
        assert_eq!(granted_search(&engine, "brass lantern").hits.len(), 1);
        let admitted = engine
            .shared
            .agent_search_content
            .recover_lock()
            .as_ref()
            .unwrap()
            .revision
            .admitted
            .clone();
        // Stall only the final check, after the index has already been published.
        let guard = admitted.recover_lock();
        let other = engine.clone();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(granted_search(&other, "brass lantern"));
        });
        let answer = receive.recv_timeout(Duration::from_secs(6)).unwrap();
        drop(guard);
        assert!(answer.hits.is_empty());
        assert_eq!(answer.unread, [one(UnreadReason::TimedOut)]);
        assert!(!answer.complete);
    }

    #[test]
    fn live_search_bounds_the_final_inventory_check() {
        let server = sources::zotero_fixture::Server::new();
        let engine = open_live(&server);
        assert_eq!(agent_search(&engine, 1).hits.len(), 1);
        server.pause_children.store(true, Ordering::SeqCst);
        let started = Instant::now();
        let answer = granted_search(&engine, "brass lantern");
        server.pause_children.store(false, Ordering::SeqCst);
        assert!(started.elapsed() < Duration::from_secs(6));
        assert!(answer.hits.is_empty());
        assert_eq!(answer.unread, [one(UnreadReason::TimedOut)]);
    }

    #[test]
    fn changing_a_file_library_keeps_zoteros_indexed_text_available() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:missing.pdf"));
        assert_eq!(agent_search(&engine, 1).hits.len(), 1);

        pdf_search_changed(false);
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let result = engine
            .search_for_agent(&request, &granted, &Cancellation::default())
            .unwrap();
        assert_eq!(result.hits.len(), 1);
        assert!(result.unread.is_empty());
    }

    #[test]
    fn closed_zotero_agent_search_respects_linked_pdf_permission() {
        let home = crate::test_support::scratch().unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        check_linked_pdf(
            open_closed(home.path(), 2, Some(linked.to_str().unwrap())),
            home.path(),
            1,
        );
    }

    #[test]
    fn indexed_zotero_text_alone_cannot_authorize_a_page_image() {
        let home = crate::test_support::scratch().unwrap();
        let root = home.path();
        let engine = open_closed(root, 0, Some("storage:paper.pdf")).with_pdf_reader(
            ibis_sources::pdf::PdfReader::new(root.join("missing-extractor"))
                .with_index(root.join("index"), Some(root.join("unused-helper"))),
        );
        let cancel = Cancellation::default();
        let item = ItemSelector::Id(ItemRef {
            library: engine.libraries().unwrap().libraries[0].id.clone(),
            key: "SYNTH001".into(),
        });
        let outline = OutlineRequest { item };
        let selected = || engine.outline(&outline, &cancel).unwrap().value.attachments.remove(0);
        let attachment = selected();
        assert_eq!(attachment.text, TextAvailability::Available);
        // A later download requires a fresh id even when the extractor
        // cannot start and the indexed text stays the same.
        let bytes = ibis_sources::pdf::invented::invented_pdf(&["Brass lantern"], None);
        fs::write(root.join("library/storage/FILE0001/paper.pdf"), &bytes).unwrap();
        let request = PageImageRequest {
            attachment: attachment.id,
            pdf_page: 1,
            width: None,
        };
        let failure = engine.page_image(&request, &cancel).err().unwrap();
        assert_eq!(failure.code, ErrorCode::NotFound);
        let current = selected();
        assert_ne!(current.id, request.attachment);
        assert_eq!(current.text, TextAvailability::Available);
        let sent = engine
            .attachment_file(&current.id, bytes.len() as u64, &cancel)
            .unwrap();
        assert_eq!(sent.value.bytes, bytes.len() as u64);
    }

    #[test]
    fn reader_and_agent_agree_on_indexed_text_with_and_without_a_download() {
        use ibis_sources::{reading::TextState, zotero_source::ZoteroError};
        for live in [true, false] {
            let imported = (0, "imported_file");
            let linked = (2, "linked_file");
            for ((mode, link_mode), location, expected) in [
                (imported, Some("storage:missing.pdf"), None),
                ((1, "imported_url"), None, None),
                (linked, None, Some(UnreadReason::Missing)),
                (linked, Some("attachments:missing.pdf"), Some(UnreadReason::Missing)),
                #[cfg(unix)]
                (imported, Some("storage:escape.pdf"), Some(UnreadReason::OutsideLibrary)),
            ] {
                let home = crate::test_support::scratch().unwrap();
                let key = if live { "PDFA0001" } else { "FILE0001" };
                let folder = home.path().join("library/storage").join(key);
                fs::create_dir_all(&folder).unwrap();
                #[cfg(unix)]
                if location == Some("storage:escape.pdf") {
                    let target = home.path().join("outside.pdf");
                    fs::write(&target, b"%PDF-1.7\n").unwrap();
                    std::os::unix::fs::symlink(target, folder.join("escape.pdf")).unwrap();
                }
                let server = live.then(sources::zotero_fixture::Server::new);
                let engine = if let Some(server) = &server {
                    {
                        let mut file = server.attachment.lock().unwrap();
                        let data = &mut file["data"];
                        data["linkMode"] = json!(link_mode);
                        if let Some(name) = location.and_then(|path| path.strip_prefix("storage:")) {
                            data["filename"] = json!(name);
                            // Zotero answers 404 for a file it hasn't downloaded.
                            if name == "escape.pdf" {
                                *server.attachment_file_url.lock().unwrap() =
                                    Some(url::Url::from_file_path(folder.join(name)).unwrap().into());
                            }
                        } else if let Some(path) = location {
                            data["path"] = json!(path);
                        }
                    }
                    open_live(server)
                } else {
                    let missing = folder.join("missing.pdf");
                    let path = if mode == 2 && location.is_some() {
                        missing.to_str()
                    } else {
                        location
                    };
                    open_closed(home.path(), mode, path)
                };
                let case = format!("live={live} mode={mode} location={location:?}");
                let result = agent_search(&engine, 1);
                assert_eq!(result.hits.len(), usize::from(expected.is_none()), "{case}");
                assert_eq!(
                    result.unread,
                    expected.map(one).into_iter().collect::<Vec<_>>(),
                    "{case}"
                );

                let (reader, port) = engine.zotero_reading().unwrap();
                let mut transport = LocalZotero::on_port(port);
                let parent = ItemRef {
                    library: engine.libraries().unwrap().libraries[0].id.clone(),
                    key: if live { "SYNTH234" } else { "SYNTH001" }.into(),
                };
                let files = reader.attachments(&mut transport, &parent).unwrap();
                let file = files.iter().find(|a| a.key == key).unwrap();
                let read = reader.text(&mut transport, &parent, file, None, false, Arc::new(|| false));
                let unread = match read {
                    Ok((TextState::Text(_), None)) => None,
                    Ok((TextState::Refused(Refusal::Missing), None)) => Some(UnreadReason::Missing),
                    Err(ZoteroError::AttachmentOutsideLibrary) => Some(UnreadReason::OutsideLibrary),
                    other => panic!("unexpected reader result for {case}: {other:?}"),
                };
                assert_eq!(unread, expected, "{case}");
                if let Some(server) = server
                    && expected.is_some()
                {
                    let calls = server.requests.lock().unwrap();
                    assert!(!calls.iter().any(|line| line.contains("/fulltext")), "{case}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn bib_agent_search_respects_linked_pdf_permission_and_listing_limit() {
        use std::os::unix::fs::PermissionsExt;

        let home = crate::test_support::scratch().unwrap();
        let folder = home.path().join("library");
        fs::create_dir(&folder).unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        let bib = folder.join("books.bib");
        // Attachment 99 sorts past the reader's limit even in snapshot key order.
        let padding = "notes.txt;".repeat(99);
        let path = linked.display();
        fs::write(&bib, format!(
            "@book{{atlas,title={{Atlas}},file={{{path}}}}}\n@book{{maps,title={{Maps}},file={{{padding}{path}}}}}\n"
        )).unwrap();
        let program = home.path().join("invented-ibis");
        fs::write(
            &program,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":null,\"text\":[\"Brass lantern\"]}}'\n",
        ).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
        engine.open_file_id(&bib, &Cancellation::default()).unwrap();
        check_linked_pdf(engine, home.path(), 0);
    }
}

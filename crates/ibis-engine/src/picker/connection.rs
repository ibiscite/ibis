//! One native shell's picker connection: the engine answers each turn of the
//! shell method table. The transport frames requests and replies, holds the
//! delivery fence and bounds the acknowledgement; it knows nothing of turns.
use super::LibraryRead as Library;
use super::announcements::Change;
use super::correction::Correcting;
pub use super::delivery::held_effect;
use super::editors::{self, Attached, Editors};
use super::watches;
use super::{Drafts, PdfPlaces, PickerDraft, PickerPractice, PickerResume, PickerSession, assistant, delivery};
use crate::citations::SessionId;
use crate::diagnostics::{self, Problems};
use crate::method::{ShellMethod, ShellRow, shell_methods};
use crate::recents::{List, RecentGroup, SessionReferences};
use crate::settings::{self, Owner};
use crate::{Cancellation, Engine, PreparedFileReload};
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::events::Event;
use ibis_core::contract::picker::*;
use ibis_core::contract::system_actions::{RecentAction, SystemAction, SystemActionResult, SystemCitation};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, Language};
use ibis_core::destination::{AppId, CopyReason, System};
use ibis_os::file_io::{Admission, Error as WorkerError};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// What every connection of one engine process shares.
pub struct Services<'a> {
    /// A fresh engine over the process's shared caches.
    pub engine: &'a (dyn Fn() -> Result<Engine, EngineError> + Sync),
    /// The one settings owner of a settings file.
    pub settings: &'a (dyn Fn(PathBuf) -> Arc<Owner> + Sync),
    /// Recent citations, one list per settings file.
    pub histories: &'a Histories,
    /// The latest refusals, for the diagnostics report.
    pub problems: &'a Problems,
    /// Shared read limits and immutable Zotero publications.
    pub checks: &'a Checks,
    /// Wake the ordered stream even when no picker turn is in flight.
    pub wake_changes: Arc<dyn Fn() + Send + Sync>,
    /// Submit a completed library opening to the ordered stream.
    pub library_changed: Arc<dyn Fn(LibraryCompletion) + Send + Sync>,
}

#[cfg(test)]
type ReadFixture = dyn Fn(&Engine, bool) -> Result<(), EngineError> + Send + Sync;

/// The process-wide facilities used by picker openings and refreshes.
#[derive(Clone, Default)]
pub struct Checks {
    #[cfg(test)]
    pub(crate) read_fixture: Option<Arc<ReadFixture>>,
    reads: crate::library::Reads,
    zotero: Arc<crate::service::sources::picker::Cache>,
}

impl Checks {
    fn session(&self, selection: Option<Selection>) -> LibrarySession {
        LibrarySession {
            selection,
            checks: self.clone(),
        }
    }

    /// Warm the host from disk without waiting on Zotero at startup.
    pub fn preload_zotero(&self, engine: Engine, settings: PathBuf) -> Option<std::thread::JoinHandle<()>> {
        let cache = self.zotero.clone();
        std::thread::Builder::new()
            .name("ibis-preload-zotero".into())
            .spawn(move || cache.preload(&engine, &settings))
            .ok()
    }
}

/// Any change to a closed Zotero's file costs a full read. After one, checks
/// leave the file alone for ten times as long as it took, and at least this
/// long, so a new reference shows soon and many saves cost little.
const FULL_CHECK_REST: Duration = Duration::from_secs(10);

/// How soon the Library window asks what a read beside it found.
const HOME_READ_AGAIN_MS: u32 = 300;

/// The effective choice captured from one settings read. File and Web
/// choices do not depend on the local Zotero profile or Better BibTeX.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub(crate) struct Selection {
    source: settings::LibrarySetting,
    profile: Option<String>,
    better_bibtex: bool,
    explicit: bool,
}

impl Selection {
    pub(crate) fn new(source: settings::LibrarySetting, saved: Option<&settings::Settings>) -> Self {
        let local = saved.filter(|_| matches!(source, settings::LibrarySetting::Zotero(_)));
        Self {
            source,
            profile: local.and_then(|s| s.device.zotero_profile.clone()),
            better_bibtex: local.and_then(|s| s.device.zotero_better_bibtex).unwrap_or(true),
            explicit: false,
        }
    }

    pub(crate) fn file(path: PathBuf) -> Self {
        Self {
            explicit: true,
            ..Self::new(settings::LibrarySetting::Bibtex(path), None)
        }
    }

    fn configure(&self, engine: Engine) -> Engine {
        engine.with_zotero_better_bibtex(self.better_bibtex)
    }

    /// Another choice may have been saved while this one was read.
    fn stands(&self, settings: &Path) -> Result<(), EngineError> {
        let saved = settings::load(settings);
        let choice = saved.cites().map_err(settings::SettingsError::code)?;
        if !self.is_chosen(choice) {
            return Err(ErrorCode::Cancelled.into());
        }
        Ok(())
    }

    /// Whether this is the library these settings choose, read as they say.
    fn is_chosen(&self, saved: &settings::Settings) -> bool {
        saved.chosen() == Some(&self.source) && Self::new(self.source.clone(), Some(saved)) == *self
    }
}

/// A separate opening of the same picker connection. It shares read limits
/// and immutable caches, never the visible selection or its publication.
#[derive(Default, Clone)]
pub(crate) struct LibrarySession {
    pub selection: Option<Selection>,
    pub checks: Checks,
}

/// The library as the Reader read it for one turn.
pub(crate) struct Publication {
    pub engine: Engine,
    /// Whether it could be read.
    pub available: bool,
}

impl LibrarySession {
    fn load(self, engine: Engine, reload: bool, stop: &Cancellation) -> Result<Loaded, EngineError> {
        let Some(library) = self.selection else {
            return Ok(Loaded {
                engine,
                looked: Some(SystemTime::now()),
            });
        };
        let mut engine = library.configure(engine);
        let cache = self.checks.zotero;
        let source = library.source.clone();
        let worker_cancel = stop.clone();
        #[cfg(test)]
        let fixture = self.checks.read_fixture;
        let operation = crate::catalogue::carried(move || {
            let started = SystemTime::now();
            #[cfg(test)]
            if let Some(read) = fixture {
                read(&engine, reload)?;
                return Ok(Loaded {
                    engine,
                    looked: Some(started),
                });
            }
            let mut open = || match &library.source {
                settings::LibrarySetting::Zotero(libraries) => cache.open(
                    &mut engine,
                    libraries.libraries(),
                    library.profile.as_deref(),
                    reload,
                    &worker_cancel,
                ),
                source => super::open_library(&engine, source, reload, library.profile.as_deref(), &worker_cancel)
                    .map(|()| false),
            };
            let opened = match open() {
                Err(failure) if failure.code == ErrorCode::Cancelled && !worker_cancel.is_cancelled() => open(),
                opened => opened,
            };
            opened.map(|reused| Loaded {
                engine,
                looked: (!reused).then_some(started),
            })
        });
        self.checks
            .reads
            .run(&source, stop, Admission::Immediate, operation)
            .map_err(|error| crate::library::worker_error(&source, error))?
    }

    pub(crate) fn key(&self) -> Option<Fingerprint> {
        Some(Fingerprint::of_bytes(
            &serde_json::to_vec(self.selection.as_ref()?).ok()?,
        ))
    }

    pub(crate) fn reader(
        mut self,
        host: &Engine,
        path: &Path,
        cancel: &Cancellation,
        deadline: Instant,
        reload: bool,
    ) -> Result<Publication, EngineError> {
        let fresh = || Ok::<_, EngineError>(host.isolated()?.with_online_settings(path.to_owned()));
        self.checks
            .reads
            .limit_to(deadline.saturating_duration_since(Instant::now()));
        let (engine, available) = match self.load(fresh()?, reload, cancel) {
            Ok(loaded) => (loaded.engine, true),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
            // Never use a partial publication after a failed read. The PDF opens without it.
            Err(_) => (fresh()?, false),
        };
        cancel.check()?;
        Ok(Publication { engine, available })
    }
}

/// The chosen library as it is now, for a command that promises current
/// details without a picker opening first. `engine` must be a fresh one.
pub fn current_library(engine: Engine, path: &Path, cancel: &Cancellation) -> Result<Engine, EngineError> {
    let saved = settings::load(path);
    let choice = saved.cites().map_err(settings::SettingsError::code)?;
    let mut engine = engine
        .with_online_settings(path.to_owned())
        .with_zotero_better_bibtex(choice.device.zotero_better_bibtex.unwrap_or(true));
    let profile = choice.device.zotero_profile.as_deref();
    // Word can keep newer embedded details when current data isn't available.
    match choice.chosen() {
        Some(settings::LibrarySetting::Zotero(libraries)) => crate::service::sources::picker::Cache::default()
            .read_current(&mut engine, libraries.libraries(), profile, cancel)?,
        Some(source) => super::open_library(&engine, source, true, profile, cancel)?,
        None => {}
    }
    Ok(engine)
}

/// One pending read per connection. The worker's identity is independent of
/// the visible opening revision, which can change when another opening joins.
struct Loading {
    selection: Selection,
    id: Arc<()>,
    cancel: Cancellation,
    /// None when the Library window waits, which has no picker to open.
    opening: Option<Opening>,
    revision: u64,
}

impl Loading {
    fn can_join(&self, selection: Option<&Selection>, reload: bool) -> bool {
        !reload && selection == Some(&self.selection)
    }
}

/// Passed back to the connection between turns, never straight to the wire.
pub struct LibraryCompletion {
    id: Arc<()>,
    read: Result<Loaded, EngineError>,
}

struct Loaded {
    engine: Engine,
    /// When this read of the source began, or None for an earlier read's copy.
    looked: Option<SystemTime>,
}

/// What an opening asked for that waits for its library.
#[derive(Default)]
struct Opening {
    language: Language,
    presentation: Option<PickerPresentation>,
    reload: bool,
    fresh: bool,
    resume: Option<PickerResume>,
    app_run: Option<String>,
}

/// What a check found, waiting for a search or opening boundary.
enum Found {
    /// With when the next full check may start.
    Zotero(crate::service::sources::picker::Check, Instant),
    File(PreparedFileReload),
    Healthy,
    /// Something was saved while it read, so what it read is out of date.
    Retired,
    Failed(EngineError),
}

/// Who answers a connection, and whether its delivery may paste.
pub enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { paste: bool },
    /// The warm daemon. A delivery turn holds `turn`, so a drain waits for
    /// the shell's acknowledgement. A delivery may paste only when `unfenced`
    /// is given and says the shell holds the delivery fence; with no fence
    /// the connection copies only.
    Warm {
        turn: &'a Mutex<()>,
        draining: &'a AtomicBool,
        unfenced: Option<&'a (dyn Fn() -> io::Result<bool> + Sync)>,
        editors: &'a OnceLock<Arc<Editors>>,
    },
}

impl Access<'_> {
    fn permits_paste(&self) -> bool {
        match self {
            Self::Private { paste } => *paste,
            Self::Warm { unfenced, .. } => unfenced.is_some(),
        }
    }
}

/// How a turn ended.
pub enum Turned {
    /// The reply to send.
    Reply(Result<Value, ShellError>),
    /// A delivery whose grant went out through `grant`; nothing more to send.
    Delivered,
    /// The engine is draining: end the connection without a reply.
    Draining,
}

/// The recent citations of each settings profile a process has opened.
#[derive(Default)]
pub struct Histories(Mutex<BTreeMap<PathBuf, Arc<History>>>);

impl Histories {
    fn of(&self, settings: &Path) -> Arc<History> {
        let mut histories = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        histories
            .entry(settings.to_path_buf())
            .or_insert_with(|| Arc::new(History::open(settings)))
            .clone()
    }
}

/// Recent references, confirmed citations and formats for one settings profile.
struct History {
    refs: SessionReferences,
    citations: Mutex<CitationHistory>,
    formats: Mutex<Vec<String>>,
    app_runs: Arc<super::reference_list::AppRuns>,
    checked_documents: crate::home::CheckedDocuments,
}

struct CitationHistory {
    enabled: bool,
    recent: Vec<RecentCitation>,
}

struct RecentCitation {
    draft: PickerDraft,
    id: Fingerprint,
    label: String,
    citation: SystemCitation,
    bibliography: Option<SystemCitation>,
}

impl History {
    fn open(path: &Path) -> Self {
        let loaded = settings::load(path);
        let enabled = loaded.cites().is_ok_and(|saved| saved.portable.recent_citations());
        let refs = SessionReferences::default();
        *refs.lock() = List::open(path.with_file_name("recents.json"), enabled);
        if !enabled {
            let _ = crate::recents::clear_disabled(path);
        }
        let history = Self {
            refs,
            citations: Mutex::new(CitationHistory {
                enabled,
                recent: Vec::new(),
            }),
            formats: Mutex::default(),
            app_runs: Arc::default(),
            checked_documents: Default::default(),
        };
        if let Ok(saved) = loaded.cites() {
            for entry in &saved.device.app_outputs {
                history.record_format(&entry.output);
            }
        }
        history
    }

    fn record_format(&self, id: &str) {
        if !crate::outputs::find(id)
            .as_deref()
            .is_some_and(super::format_scope::can_remember)
        {
            return;
        }
        let mut recent = self.formats.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        recent.retain(|choice| choice != id);
        recent.insert(0, id.to_owned());
        // Keep one extra in case the suggested format is in the history.
        recent.truncate(4);
    }

    fn wanted(path: &Path) -> bool {
        settings::load(path)
            .cites()
            .is_ok_and(|settings| settings.portable.recent_citations())
    }

    fn citation_history(&self, path: &Path) -> std::sync::MutexGuard<'_, CitationHistory> {
        let mut history = self.citations.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let enabled = Self::wanted(path);
        if history.enabled != enabled {
            let _ = self.refs.set_enabled(enabled);
            history.enabled = enabled;
            if !enabled {
                history.recent.clear();
                self.app_runs.forget();
                self.checked_documents.clear();
            }
        }
        history
    }

    fn enabled(&self, path: &Path) -> bool {
        self.citation_history(path).enabled
    }

    fn forget(&self) -> io::Result<()> {
        let mut history = self.citations.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        history.recent.clear();
        self.app_runs.forget();
        self.checked_documents.clear();
        self.refs.forget()
    }

    fn last(&self, path: &Path) -> Option<PickerDraft> {
        self.citation_history(path)
            .recent
            .first()
            .map(|recent| recent.draft.clone())
    }

    fn recent_copies(&self, path: &Path) -> Vec<RecentCopy> {
        self.citation_history(path)
            .recent
            .iter()
            .flat_map(|recent| {
                let entry =
                    crate::catalogue::say(None, "picker-tray-recent-bibliography", &[("citation", &recent.label)]);
                [(false, recent.label.clone()), (true, entry)].map(|(bibliography, label)| RecentCopy {
                    label,
                    action: RecentAction {
                        id: recent.id.clone(),
                        bibliography,
                    },
                })
            })
            .collect()
    }

    fn opening_groups(&self, path: &Path) -> Vec<RecentGroup> {
        if self.enabled(path) {
            self.refs.lock().opening_groups()
        } else {
            Vec::new()
        }
    }

    fn copying(
        &self,
        path: &Path,
        id: &Fingerprint,
        bibliography: bool,
    ) -> Option<(PickerDraft, Option<SystemCitation>)> {
        self.citation_history(path)
            .recent
            .iter()
            .find(|recent| &recent.id == id)
            .map(|recent| {
                let content = if bibliography {
                    recent.bibliography.clone()
                } else {
                    Some(recent.citation.clone())
                };
                (recent.draft.clone(), content)
            })
    }

    fn recent(&self, path: &Path, app: Option<&AppId>) -> Vec<ItemRef> {
        if self.enabled(path) {
            self.refs.lock().ids(app.map(AppId::normalized).as_deref())
        } else {
            Vec::new()
        }
    }

    /// Saved before the delivery turn ends, so an engine that exits next,
    /// drained or closed, keeps what was copied.
    fn record(
        &self,
        path: &Path,
        app: Option<&AppId>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
        citation: Option<(PickerDraft, SystemCitation, Option<SystemCitation>)>,
        reference_list: Option<(super::reference_list::AppReferenceList, Arc<()>)>,
    ) -> bool {
        let mut history = self.citation_history(path);
        if !history.enabled {
            return false;
        }
        if let Some(((list, epoch), (draft, ..))) = reference_list.zip(citation.as_ref()) {
            list.record(&epoch, &draft.items);
        }
        let epoch = self.refs.lock().epoch();
        self.refs
            .record(&epoch, app.map(AppId::normalized).as_deref(), document, items);
        let _ = self.refs.flush();
        if let Some((draft, mut citation, mut bibliography)) = citation
            && !draft.is_empty()
            && !citation.text.is_empty()
            && citation.text.len() <= 64 * 1024
        {
            let flat = citation.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut label: String = flat.chars().take(72).collect();
            if label.len() < flat.len() {
                label.push('…');
            }
            for content in std::iter::once(&mut citation).chain(bibliography.iter_mut()) {
                content.html = content.html.take().filter(|html| html.len() <= 256 * 1024);
                content.rtf = content.rtf.take().filter(|rtf| rtf.len() <= 256 * 1024);
            }
            let id =
                Fingerprint::of_bytes(&serde_json::to_vec(&(&draft, &citation, &bibliography)).unwrap_or_default());
            history.recent.retain(|recent| recent.draft != draft);
            history.recent.insert(
                0,
                RecentCitation {
                    draft,
                    id,
                    label,
                    citation,
                    bibliography,
                },
            );
            history.recent.truncate(5);
        }
        !history.recent.is_empty()
    }
}

/// Snapshot the target at grant time. Re-entry can change the picker
/// before a held write finishes, and an uncertain write is not a success.
struct Delivered {
    /// The library its citation was collected in.
    library: Option<settings::LibrarySetting>,
    /// It changed one of the document's. The collected one still waits.
    corrected: bool,
    items: Vec<ItemRef>,
    citation: Option<(PickerDraft, SystemCitation, Option<SystemCitation>)>,
    reference_list: Option<(super::reference_list::AppReferenceList, Arc<()>)>,
    target: Option<AppId>,
    identity: Option<String>,
    name: Option<String>,
    document: Option<PickerHistoryDocument>,
    owed: Option<crate::additions::Owed>,
}

/// One shell's picker session and the settings profile it reads.
pub struct Connection<'a> {
    services: Services<'a>,
    access: Access<'a>,
    settings: PathBuf,
    changes: Option<Arc<crate::events::Subscription>>,
    engine: Engine,
    selection: Option<Selection>,
    /// When the last look at the open source that succeeded began. None while
    /// only an earlier read's copy is open.
    looked: Option<SystemTime>,
    retained_failure: Option<EngineError>,
    /// For Settings: the last library read apart from the one open here, as
    /// a reference count or the reason the read failed. A failed open or a
    /// replacement Settings validated sets it; a successful open clears it.
    checked: Option<(settings::LibrarySetting, Result<usize, Option<ErrorReason>>)>,
    target: Option<AppId>,
    target_identity: Option<String>,
    history_document: Option<PickerHistoryDocument>,
    site: Option<AppId>,
    session: PickerSession,
    pending: Option<(Instant, Delivered)>,
    /// Typing and moving answer with the rows; the citation follows (`rows_first`).
    rows_first: bool,
    /// A citation formatted by `send_preview`, for the next drain.
    pushed: Option<PickerState>,
    home: crate::home::Session,
    /// Whose last known references the Library window shows.
    last_known: Option<Selection>,
    /// What the window's rows come from changed since its last overview.
    rows_changed: bool,
    /// The last check read something out of date and has to read again.
    retired: bool,
    preview: crate::preview::shell::Shell,
    preview_picker_open: bool,
    spotlight: crate::system_actions::Spotlight,
    practice: Option<PickerPractice>,
    /// The language the shell speaks: the one it named in `picker/hello`, else
    /// the one it last opened in, else English. Every word of a turn uses it.
    language: Language,
    /// Whether the shell named its language in `picker/hello`, after which
    /// the connection keeps that language and refuses another.
    greeted: bool,
    drafts: Drafts,
    /// The library the session's citation belongs to: the one last asked for, also when it could not be read.
    citing: Option<settings::LibrarySetting>,
    /// Citations that wait for the library they were collected in, and since when.
    waiting: Vec<(Option<settings::LibrarySetting>, PickerResume, SystemTime)>,
    /// The Word pane keeps its citation on this connection only.
    memory_only_draft: bool,
    /// The citation last saved to `picker-draft.json`, and when, so typing
    /// alone writes nothing until the saved copy nears its expiry. None
    /// writes at the next turn.
    saved: Option<(PickerDraft, Instant)>,
    /// The check an opening started on the open library, still running or done.
    check: Option<(Cancellation, JoinHandle<()>)>,
    /// When a check may next read this whole Zotero selection again.
    next_full: Option<Instant>,
    /// What the last check found and when it began, not yet taken up.
    found: Arc<Mutex<Option<(SystemTime, Found)>>>,
    /// The library an opening still waits for.
    loading: Option<Loading>,
    editors: Arc<Editors>,
    editor: Option<editors::Request>,
    editor_listener: Option<Attached>,
    last_delivery: Option<delivery::Granted>,
    ai_files: Option<watches::Files>,
    ai_dirty: Arc<AtomicBool>,
    library_files: Option<watches::Files>,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        self.stop_check();
        self.stop_loading();
        self.leave_editor();
        self.keep_editor_citation();
    }
}

impl<'a> Connection<'a> {
    /// A connection reading that settings file, with its drafts and recent
    /// citations beside it.
    pub fn new(services: Services<'a>, access: Access<'a>, settings: PathBuf) -> Result<Self, EngineError> {
        let create = || Editors::new((services.settings)(settings.clone()));
        let editors = match &access {
            Access::Warm { editors, .. } => editors.get_or_init(create).clone(),
            Access::Private { .. } => create(),
        };
        Ok(Self {
            editors,
            engine: (services.engine)()?.with_online_settings(settings.clone()),
            services,
            changes: None,
            access,
            drafts: Drafts::beside(&settings),
            citing: None,
            waiting: Vec::new(),
            memory_only_draft: false,
            settings,
            selection: None,
            looked: None,
            retained_failure: None,
            checked: None,
            target: None,
            target_identity: None,
            history_document: None,
            site: None,
            session: PickerSession::default(),
            pending: None,
            rows_first: false,
            pushed: None,
            home: crate::home::Session::default(),
            last_known: None,
            rows_changed: false,
            retired: false,
            preview: Default::default(),
            preview_picker_open: false,
            spotlight: crate::system_actions::Spotlight::default(),
            practice: None,
            language: Language::default(),
            greeted: false,
            saved: None,
            check: None,
            next_full: None,
            found: Arc::default(),
            loading: None,
            editor: None,
            editor_listener: None,
            last_delivery: None,
            ai_files: None,
            ai_dirty: Arc::default(),
            library_files: None,
        })
    }

    /// The last reply left its citation pending and this shell listens for
    /// changes, so `send_preview` is due once the shell stops sending.
    pub fn owes_preview(&self) -> bool {
        self.changes.is_some() && self.practice.is_none() && self.session.owes_preview
    }

    /// Format the pending citation and queue it with the other changes.
    pub fn send_preview(&mut self) {
        self.session.owes_preview = false;
        let _speaking = crate::catalogue::speak(self.language);
        self.pushed = self.act_announced(PickerIntent::Preview).ok();
    }

    /// The next idle turn that needs to withdraw a visible clue.
    pub fn suggestion_deadline(&self) -> Option<Instant> {
        self.changes.as_ref()?;
        self.session.suggestion_deadline()
    }

    pub fn drain_changes(&mut self) -> std::collections::VecDeque<ibis_core::contract::events::Change> {
        use ibis_core::contract::{events::Event, preview::PreviewReply};
        if self.changes.is_none() {
            return Default::default();
        }
        let _speaking = crate::catalogue::speak(self.language);
        let mut events = Vec::new();
        if let Some(mut state) = self.session.search_late(&self.engine) {
            self.session
                .announcements
                .update(&mut state, Change::Edit, self.language);
            self.pushed = Some(state);
        }
        if let Some(state) = self.pushed.take() {
            events.push((state.revision, Event::Picker { state: Arc::new(state) }));
        }
        if let Some((revision, suggestion)) = self.session.take_suggestion() {
            events.push((revision, Event::Suggestion { suggestion }));
        }
        for include_pdf in [false, true] {
            if let Some((revision, item, mut peek)) = self.session.take_peek(include_pdf) {
                self.show_peek_history(&item, &mut peek, true);
                events.push((
                    revision,
                    Event::Peek {
                        item,
                        include_pdf,
                        peek: Arc::new(peek),
                    },
                ));
            }
        }
        for job in self.preview.ready() {
            let reply = self
                .preview_turn(true, |shell, mut cx| shell.finish(job, &mut cx))
                .unwrap_or_else(|error| PreviewReply::Failure {
                    title: String::new(),
                    message: crate::catalogue::message_in(
                        self.language,
                        &error.recovery_info().message,
                        crate::catalogue::Audience::App,
                    ),
                    no_pdf: false,
                    retry: false,
                    recovery: None,
                });
            if matches!(reply, PreviewReply::Started { .. }) {
                continue;
            }
            events.push((
                job,
                Event::Preview {
                    job,
                    reply: Arc::new(reply),
                },
            ));
        }
        let mut pending = self
            .changes
            .as_ref()
            .map(|changes| changes.drain_workers(events))
            .unwrap_or_default();
        if self.ai_files.is_some() {
            let settings = pending.iter().any(|c| matches!(c.event, Event::Settings { .. }));
            if settings {
                self.editors.refresh();
            }
            if self.ai_dirty.swap(false, Ordering::AcqRel) || settings {
                self.refresh_additions();
                if let Some(changes) = &self.changes {
                    pending.extend(changes.drain());
                }
            }
        }
        pending
    }

    fn preview_turn(
        &mut self,
        settings: bool,
        run: impl FnOnce(
            &mut crate::preview::shell::Shell,
            crate::preview::shell::Context<'_>,
        ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError>,
    ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError> {
        use ibis_core::contract::preview::{PreviewEffect, PreviewReply};
        let places = self
            .history()
            .enabled(&self.settings)
            .then(|| PdfPlaces::beside(&self.settings));
        let saved = settings.then(|| self.owner().view());
        let chosen = saved.as_ref().and_then(|s| s.cites().ok());
        let library = chosen.and_then(|s| s.chosen().cloned());
        let loaded = self.source().is_some();
        let profile = chosen.and_then(|s| s.device.zotero_profile.clone());
        let link_source = if self.preview_picker_open {
            self.loading
                .as_ref()
                .map(|pending| &pending.selection)
                .or(self.selection.as_ref())
                .cloned()
        } else {
            chosen
                .and_then(|s| s.chosen().cloned())
                .map(|source| Selection::new(source, chosen))
        };
        let cx = crate::preview::shell::Context {
            links: self.services.checks.session(link_source),
            settings: &self.settings,
            engine: &self.engine,
            picker: self.preview_picker_open.then_some(&mut self.session),
            places,
            library,
            loaded,
            profile,
            output: chosen.map(|settings| crate::format::choose(settings, None).output),
            output_locale: chosen.and_then(|s| s.portable.citation_locale.clone()),
        };

        let result = run(&mut self.preview, cx);
        if matches!(
            result,
            Ok(PreviewReply::Effect {
                value: PreviewEffect::Added {},
                ..
            })
        ) {
            self.keep();
        }
        result
    }

    /// A refusal as the shell receives it, in words of the picker's language.
    pub fn refusal(&self, error: EngineError) -> ShellError {
        refusal(self.language, error)
    }

    /// Wait for the library check the last opening started, so the next
    /// search or opening can take up what it found.
    #[cfg(any(test, feature = "test-support"))]
    pub fn finish_check(&mut self) {
        if let Some((_, check)) = self.check.take() {
            let _ = check.join();
        }
    }

    fn source(&self) -> Option<&settings::LibrarySetting> {
        self.selection.as_ref().map(|selection| &selection.source)
    }

    /// How current the open references are: when Ibis last looked at their
    /// source and could read it. None while they are only an earlier read's.
    fn looked_at_source(&self) -> Option<SystemTime> {
        let source = self.source()?;
        let open = self.engine.libraries().ok()?.libraries;
        match source {
            settings::LibrarySetting::Zotero(_) => self.looked,
            settings::LibrarySetting::ZoteroWeb(_) => open
                .iter()
                .filter(|info| info.zotero_web.is_some())
                .map(|info| {
                    let synced = SystemTime::UNIX_EPOCH + Duration::from_millis(info.updated_at_ms);
                    info.refresh_error.is_none().then_some(synced)
                })
                .min()
                .flatten(),
            // A watched file is read again as soon as it changes.
            settings::LibrarySetting::Bibtex(_) => open
                .iter()
                .all(|info| info.watch_warning.is_none() && info.refresh_error.is_none())
                .then(SystemTime::now)
                .or(self.looked),
        }
    }

    /// Give obsolete workers a slot the connection no longer reads.
    fn stop_check(&mut self) {
        if let Some((cancel, _)) = self.check.take() {
            cancel.cancel();
        }
        self.found = Arc::default();
        self.next_full = None;
    }

    /// Check beside the opening. A stalled read of another selection can use
    /// a worker slot, but it cannot hold this connection's check or cooldown.
    fn start_check(&mut self, source: &settings::LibrarySetting, whole: bool) {
        let waiting = self
            .found
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        let running = self.check.as_ref().is_some_and(|(_, thread)| !thread.is_finished());
        if waiting || running {
            return;
        }
        if matches!(source, settings::LibrarySetting::Bibtex(_))
            && self.retained_failure.is_none()
            && self.engine.libraries().is_ok_and(|info| {
                info.libraries
                    .iter()
                    .all(|info| info.watch_warning.is_none() && info.refresh_error.is_none())
            })
        {
            return;
        }
        let engine = self.engine.clone();
        let found = self.found.clone();
        let cache = self.services.checks.zotero.clone();
        let reads = self.services.checks.reads.clone();
        let source = source.clone();
        let checking = source.clone();
        let within_budget = self.next_full.is_none_or(|at| at <= Instant::now());
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let worker_cancel = stop.clone();
        let check = crate::catalogue::carried(move || -> Result<Found, EngineError> {
            let started = Instant::now();
            match checking {
                settings::LibrarySetting::Zotero(_) => {
                    let check = cache.check(&engine, &worker_cancel, whole, within_budget)?;
                    cache.keep(&engine, &check, started);
                    let rest = FULL_CHECK_REST.max(started.elapsed() * 10);
                    Ok(Found::Zotero(check, Instant::now() + rest))
                }
                settings::LibrarySetting::ZoteroWeb(libraries) => {
                    engine.check_zotero_web(libraries.libraries(), &worker_cancel)?;
                    Ok(Found::Healthy)
                }
                settings::LibrarySetting::Bibtex(path) => {
                    engine.prepare_file_reload(&path, &worker_cancel).map(Found::File)
                }
            }
        });
        let spawned = std::thread::Builder::new()
            .name("ibis-picker-check".into())
            .spawn(move || {
                let started = SystemTime::now();
                let result = match reads.run(&source, &stop, Admission::Optional, check) {
                    Ok(Ok(read)) => read,
                    Ok(Err(failure)) if failure.code != ErrorCode::Cancelled => Found::Failed(failure),
                    Err(WorkerError::TimedOut) => {
                        Found::Failed(crate::library::worker_error(&source, WorkerError::TimedOut))
                    }
                    Ok(Err(_)) if !stop.is_cancelled() => Found::Retired,
                    _ => return,
                };
                *found.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((started, result));
            });
        if let Ok(thread) = spawned {
            self.check = Some((cancel, thread));
        }
    }

    /// Accept staged results only at a search or opening boundary. The
    /// prepared reads also check the exact publication they started from.
    fn take_found(&mut self, whole: bool) -> bool {
        let web_changed = self.engine.accept_web().unwrap_or(false);
        let found = {
            let mut slot = self.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !whole && matches!(&*slot, Some((_, Found::Zotero(check, _))) if check.full && check.healthy) {
                return false;
            }
            slot.take()
        };
        if found.is_some() {
            self.check = None;
        }
        match found {
            Some((started, Found::Zotero(check, at))) => {
                let changed = check.read.is_some();
                if let Some(read) = check.read
                    && let Err(failure) = self.engine.accept_zotero_reload(read)
                {
                    self.retired = failure.code == ErrorCode::Cancelled;
                    return false;
                }
                if check.full {
                    self.next_full = Some(at);
                }
                if check.healthy && check.observed {
                    self.looked = Some(started);
                }
                let recovered = check.healthy && self.retained_failure.take().is_some();
                changed || recovered
            }
            Some((started, Found::File(read))) => match self.engine.accept_file_reload(read) {
                Ok(()) => {
                    self.looked = Some(started);
                    self.retained_failure = None;
                    true
                }
                Err(failure) if failure.code == ErrorCode::Cancelled => {
                    self.retired = true;
                    false
                }
                Err(failure) => {
                    self.retained_failure = Some(failure);
                    true
                }
            },
            Some((_, Found::Retired)) => {
                self.retired = true;
                false
            }
            Some((_, Found::Healthy)) => self.retained_failure.take().is_some() || web_changed,
            Some((_, Found::Failed(failure))) => {
                self.retained_failure = Some(failure);
                true
            }
            None => web_changed,
        }
    }

    fn copy_recent(&self, file: Option<String>, copy: &RecentAction) -> Result<SystemActionResult, EngineError> {
        let history = self.history();
        let (draft, citation) = history
            .copying(&self.settings, &copy.id, copy.bibliography)
            .ok_or(ErrorCode::NotFound)?;
        let loaded = self.owner().read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        let engine = (self.services.engine)()?;
        let cancel = Cancellation::default();
        crate::system_actions::open(&engine, saved, file, &cancel)?;
        let snapshot = engine.snapshot()?;
        if draft.items.iter().any(|kept| kept.located(&snapshot).is_none()) {
            return Err(ErrorCode::NotFound.into());
        }
        let citation = match citation {
            Some(citation) => citation,
            None => {
                // Key formats don't render reference entries during delivery.
                let style = draft.held.as_deref().filter(|id| {
                    crate::outputs::find(id)
                        .is_some_and(|format| matches!(format.output, ibis_core::contract::OutputSpec::Csl { .. }))
                });
                let items: std::collections::BTreeSet<_> = draft.items.into_iter().map(|kept| kept.item).collect();
                crate::system_actions::render(&engine, items.into_iter().collect(), style, true, saved, &cancel)?
            }
        };
        if !history
            .citation_history(&self.settings)
            .recent
            .iter()
            .any(|recent| recent.id == copy.id)
        {
            return Err(ErrorCode::NotFound.into());
        }
        Ok(SystemActionResult::Citation { citation })
    }

    /// Answer one turn. A held delivery calls `grant` with its grant, which
    /// sends it and returns the shell's word that its native write ended.
    pub fn answer(
        &mut self,
        method: ShellMethod,
        params: &Value,
        until: Instant,
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<DeliveryAck>,
    ) -> io::Result<Turned> {
        // Every word in this turn is in the shell's language, whatever the
        // process's: Settings, notices and refusals included.
        let _speaking = crate::catalogue::speak(self.language);
        // Practice holds the session apart from any library until an opening.
        if self.practice.is_some()
            && !matches!(
                method,
                ShellMethod::Hello | ShellMethod::Open | ShellMethod::PracticeOpen | ShellMethod::Practice
            )
        {
            return Ok(Turned::Reply(Err(self.refusal(ErrorCode::Usage.into()))));
        }
        let places = self
            .history()
            .enabled(&self.settings)
            .then(|| PdfPlaces::beside(&self.settings));
        self.session.set_pdf_places(places);
        // A refusal is kept for diagnostics once, where it is made.
        let mut noted = false;
        #[deny(unreachable_patterns)]
        let result = match method {
            ShellMethod::Hello => answer::<shell_methods::Hello>(params, |request| {
                let _speaking = self.speak_as(request.language)?;
                self.greeted = true;
                Ok(PickerHelloResult {
                    language: self.language,
                })
            }),
            ShellMethod::ChangesSubscribe => answer::<shell_methods::ChangesSubscribe>(params, |request| {
                if let Some(changes) = &self.changes {
                    return Ok(changes.snapshot());
                }
                let owner = self.owner();
                let changes = Arc::new(owner.subscribe(request.resume, self.services.wake_changes.clone())?);
                if request.desktop {
                    let dirty = self.ai_dirty.clone();
                    let wake = self.services.wake_changes.clone();
                    self.ai_files = Some(
                        watches::Files::new(
                            move || {
                                if !dirty.swap(true, Ordering::AcqRel) {
                                    wake();
                                }
                            },
                            true,
                        )
                        .map_err(|_| ErrorCode::SourceUnavailable)?,
                    );
                    self.editor_listener = Some(self.editors.attach(&changes));
                    owner.updates.listen(&owner, &changes);
                    owner.additions.listen(&changes, self.language);
                }
                self.session.wake = Some(self.services.wake_changes.clone());
                self.preview.subscribe(self.services.wake_changes.clone());
                self.changes = Some(changes.clone());
                self.refresh_additions();
                Ok(changes.snapshot())
            }),
            ShellMethod::CapturePolicy => answer::<shell_methods::CapturePolicy>(params, |request| {
                super::capture_policy(&request, &self.settings)
            }),
            ShellMethod::WriteLookup => answer::<shell_methods::WriteLookup>(params, |request| {
                delivery::resolve_write(
                    &self.settings,
                    request,
                    self.language,
                    &self.owner().view().settings.portable,
                )
            }),
            ShellMethod::DeliveryReceipt => answer::<shell_methods::DeliveryReceipt>(params, |mut request| {
                let grant = self.last_delivery.as_ref().ok_or(ErrorCode::BadInput)?;
                grant.validate(&mut request)?;
                let delivery::Granted { id, expected, .. } = grant;
                if self.pending.as_ref().is_some_and(|(until, _)| Instant::now() >= *until) {
                    return Err(ErrorCode::TimedOut.into());
                }
                // A decline or direct send already settled at the grant.
                if !matches!(expected, delivery::Expected::Failed | delivery::Expected::Sent(..)) {
                    let outcome = crate::delivered::Deliveries::beside(&self.settings)
                        .finish(id, request.effect)
                        .map_err(|_| ErrorCode::SourceUnavailable)?;
                    let ack = if let Some((_, mut delivered)) = self.pending.take() {
                        let owed = delivered.owed.take();
                        match request.effect {
                            DeliveryEffect::WriteFailed {} => {
                                if let Some(owed) = owed {
                                    owed.failed();
                                }
                                self.session.forget_preview();
                            }
                            DeliveryEffect::Unknown { .. } => {
                                self.citation_left(delivered.library, delivered.corrected);
                            }
                            _ => {
                                if let Some(owed) = owed {
                                    owed.arrived();
                                }
                                let (library, corrected) = (delivered.library.clone(), delivered.corrected);
                                self.record_delivery(delivered);
                                self.citation_left(library, corrected);
                            }
                        }
                        DeliveryAck::Held
                    } else {
                        DeliveryAck::Written
                    };
                    if let Some(changes) = &self.changes {
                        changes.delivery(Some(ack), outcome);
                    }
                }
                let grant = self.last_delivery.take().ok_or(ErrorCode::BadInput)?;
                let mut receipt = grant.finish(request, &self.owner().view().settings.portable);
                self.session.set_receipt(&mut receipt);
                Ok(receipt)
            }),
            ShellMethod::Bib => answer::<shell_methods::Bib>(params, |request| {
                let change = self.home.change(request)?;
                let result = change
                    .engine
                    .as_ref()
                    .unwrap_or(&self.engine)
                    .bib(&change.request, &Cancellation::default())?;
                if let Some(outcome) = result.outcome(&change.request) {
                    self.record_write(outcome)?;
                }
                Ok(change.reply(crate::home::Words(crate::catalogue::language()), result))
            }),
            ShellMethod::ProjectUndo => answer::<shell_methods::ProjectUndo>(params, |request| {
                let store = crate::write::Proposals::beside(&self.settings);
                let append = &request.append;
                let result = crate::write::bib::undo(&store, &append.file, &append.token, &Cancellation::default());
                let undone = result.is_ok();
                if undone {
                    self.owner().additions.undone(&append.token);
                }
                let mutation = match &result {
                    Ok(()) => crate::ProjectMutation::Undone,
                    Err(error) => crate::ProjectMutation::Refused {
                        problem: error.problem().clone(),
                    },
                };
                if let Some(outcome) = mutation.outcome(append.token.as_str()) {
                    self.record_write(outcome)?;
                }
                let message = match result {
                    Ok(()) => crate::catalogue::say(
                        request.language,
                        "picker-project-undone",
                        &[("project", &append.project)],
                    ),
                    Err(error) => {
                        let problem: ibis_core::contract::Problem = error.into();
                        crate::catalogue::message_in(
                            request.language,
                            &problem.info.message,
                            crate::catalogue::Audience::App,
                        )
                    }
                };
                Ok(ProjectUndoResult { undone, message })
            }),
            ShellMethod::ProjectDecide => answer::<shell_methods::ProjectDecide>(params, |request| {
                Ok(ProjectDecideResult {
                    query: self.owner().additions.decide(&request.id, request.decision)?,
                })
            }),
            ShellMethod::Open => answer::<shell_methods::Open>(params, |request| {
                if let Some(changes) = &self.changes {
                    changes.clear_opening();
                }
                let result = self.open(request)?;
                self.preview_picker_open = true;
                Ok(result)
            }),
            ShellMethod::LibraryWatch => {
                answer::<shell_methods::LibraryWatch>(params, |request| self.watch_libraries(request.after))
            }
            ShellMethod::PracticeOpen => {
                answer::<shell_methods::PracticeOpen>(params, |request| self.open_practice(request))
            }
            ShellMethod::Practice => answer::<shell_methods::Practice>(params, |request| {
                self.practice.as_mut().ok_or(ErrorCode::BadInput)?.act(request)
            }),
            ShellMethod::Act => answer::<shell_methods::Act>(params, |intent| self.act_announced(intent)),
            ShellMethod::Format => answer::<shell_methods::Format>(params, |_| {
                let mut state = self.read_format()?;
                // The shell now shows what is really there. What is pressed on that means it.
                if self.session.refused.take().is_some() {
                    self.session.retire_presses(&state);
                }
                self.session
                    .announcements
                    .update(&mut state, Change::Refresh, self.language);
                Ok(state)
            }),
            ShellMethod::FormatMenu => answer::<shell_methods::FormatMenu>(params, |request| self.format_menu(request)),
            ShellMethod::FormatPreview => answer::<shell_methods::FormatPreview>(params, |request| {
                self.session.format_preview(&self.engine, request)
            }),
            ShellMethod::WhyFormat => {
                answer::<shell_methods::WhyFormat>(params, |request| self.session.why_format(&self.engine, request))
            }
            ShellMethod::Peek => answer::<shell_methods::Peek>(params, |request| {
                let item = request.item.clone();
                let include_history = request.include_pdf == Some(true);
                let mut reply = self.session.peek(&self.engine, request)?;
                if !reply.pending {
                    self.show_peek_history(&item, &mut reply, include_history);
                }
                Ok(reply)
            }),
            ShellMethod::Drag => {
                answer::<shell_methods::Drag>(params, |request| self.session.drag(&self.engine, request))
            }
            ShellMethod::PreviewOpen
            | ShellMethod::PreviewPage
            | ShellMethod::PreviewOutline
            | ShellMethod::PreviewTile
            | ShellMethod::PreviewRelease
            | ShellMethod::PreviewText
            | ShellMethod::PreviewFind
            | ShellMethod::PreviewGoTo
            | ShellMethod::PreviewSelect
            | ShellMethod::PreviewAct
            | ShellMethod::PreviewLink
            | ShellMethod::PreviewPlace
            | ShellMethod::PreviewHighlights
            | ShellMethod::PreviewClose
            | ShellMethod::PreviewCancel
            | ShellMethod::PreviewKeys
            | ShellMethod::PreviewWords => self
                .preview_turn(
                    matches!(method, ShellMethod::PreviewOpen | ShellMethod::PreviewAct),
                    |shell, cx| shell.call(method, params.clone(), cx),
                )
                .map(|reply| serde_json::json!(reply)),
            ShellMethod::ChangeFormat => answer::<shell_methods::ChangeFormat>(params, |request| {
                let mut state = self.change_format(request)?;
                self.session
                    .announcements
                    .update(&mut state, Change::Refresh, self.language);
                Ok(state)
            }),
            ShellMethod::Forms => answer::<shell_methods::Forms>(params, |request| {
                super::forms(&self.engine, request, Cancellation::default()).map_err(|error| {
                    self.services.problems.note(method.as_str(), error.problem());
                    noted = true;
                    ErrorCode::Cancelled.into()
                })
            }),
            ShellMethod::SettingsRead => {
                answer::<shell_methods::SettingsRead>(params, |request| self.read_settings(request))
            }
            ShellMethod::SettingsWatch => answer::<shell_methods::SettingsWatch>(params, |request| {
                use ibis_core::contract::settings::{SettingsReadRequest, SettingsWatchResult};
                let generation = self.watch(&self.owner().changes().settings, request.after, method);
                let snapshot = (generation != request.after)
                    .then(|| self.read_settings(SettingsReadRequest::Read {}))
                    .transpose()?;
                Ok(SettingsWatchResult { generation, snapshot })
            }),
            ShellMethod::SettingsChange => answer::<shell_methods::SettingsChange>(params, |request| {
                use ibis_core::contract::settings::SettingsChangeRequest;
                // Secret entry and removal never reach the settings owner or its history.
                let account = match &request {
                    SettingsChangeRequest::Enter { purpose, text } => Some((*purpose, Some(text.as_str()))),
                    SettingsChangeRequest::ForgetAccount { purpose } => Some((*purpose, None)),
                    _ => None,
                };
                if let Some((purpose, value)) = account {
                    self.engine.change_account(purpose, value)?;
                    return self.read_settings(ibis_core::contract::settings::SettingsReadRequest::Read {});
                }
                if let SettingsChangeRequest::AskZotero {} = &request {
                    // The Settings window opens no library of its own.
                    current_library((self.services.engine)()?, &self.settings, &Cancellation::default())?
                        .ask_zotero()?;
                    return self.read_settings(ibis_core::contract::settings::SettingsReadRequest::Read {});
                }
                if let SettingsChangeRequest::SyncZoteroWeb {} = &request {
                    let read = || {
                        settings::native::read_settings(
                            ibis_core::contract::settings::SettingsReadRequest::Read {},
                            &self.owner(),
                            self.opened().as_ref(),
                        )
                    };
                    let chosen: Vec<crate::settings::WebLibrary> = read()?
                        .zotero_web
                        .iter()
                        .filter_map(|library| library.parse().ok())
                        .collect();
                    if chosen.is_empty() {
                        return Err(ErrorCode::BadInput.into());
                    }
                    // A failed sync keeps the copies; the page says why.
                    match self
                        .engine
                        .open_zotero_web(Some(&chosen), true, &Cancellation::default())
                    {
                        Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
                        _ => return read(),
                    }
                }
                let clear_history = matches!(request, SettingsChangeRequest::ClearHistory {});
                let endpoint_change = matches!(
                    request,
                    SettingsChangeRequest::SetEditorEndpoint { .. }
                        | SettingsChangeRequest::ResetPage {
                            page: ibis_core::contract::settings::SettingsPageId::Editors
                        }
                );
                let engine = self.services.engine;
                let mut checked = None;
                let opened = self.opened();
                let edit = || {
                    settings::native::change_settings(request, &self.owner(), opened.as_ref(), |library, saved| {
                        // Validate a replacement off to the side so the current picker ticket stays usable.
                        let choice = Selection::new(library.clone(), Some(saved));
                        let engine = choice.configure(engine()?.with_online_settings(self.settings.clone()));
                        let profile = choice.profile.as_deref();
                        let cancel = Cancellation::default();
                        let mut folder_without_pdfs = false;
                        if let settings::LibrarySetting::Bibtex(path) = library {
                            let candidate = path.clone();
                            let folder = ibis_sources::inspect_io(move || candidate.is_dir())
                                .ok_or(ErrorCode::SourceUnavailable)?;
                            if folder {
                                let proposals = crate::write::Proposals::beside(&self.settings);
                                let kept = crate::write::Kept::gather(|skip| {
                                    engine.keep_folder(&proposals, path, skip, &cancel)
                                })
                                .map_err(|error| error.category())?;
                                folder_without_pdfs = kept.kept == 0 && kept.retried.is_empty() && !kept.cut_short;
                            }
                        }
                        if let Err(error) = super::open_library(&engine, library, false, profile, &cancel) {
                            if folder_without_pdfs && error.reason == Some(ErrorReason::MissingFile) {
                                return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat));
                            }
                            return Err(error);
                        }
                        let (snapshot, _) = engine.health()?;
                        let references = crate::health::counts(&snapshot).values().sum();
                        checked = Some((library.clone(), Ok(references)));
                        Ok(references)
                    })
                };
                let (mut saved, endpoint) = if endpoint_change {
                    self.editors.change(edit)?
                } else {
                    (edit()?, self.editors.status())
                };
                saved.editor_endpoint = endpoint;
                let history = self.history();
                if clear_history {
                    history.forget().map_err(|_| ErrorCode::SourceUnavailable)?;
                }
                if checked.is_some() {
                    self.checked = checked;
                }
                // A changed key, size or row detail reaches the open picker's next reply.
                // A changed format does not: the shown preview stops delivering, as for any
                // format chosen in Settings while the picker is open.
                if let Ok(settings) = self.owner().read().cites() {
                    self.session
                        .set_choices(&self.engine, settings.portable.picker_choices());
                    // GTK checks focus and consent at delivery. Other shells
                    // capture their paste policy when opening the picker.
                    if crate::SYSTEM == System::Linux {
                        let refusal = self.opening_paste_refusal(settings.portable.paste());
                        let writer = delivery::writer_ready(self.target.as_ref(), settings.portable.paste);
                        self.session.set_paste_refusal(refusal, writer);
                    }
                }
                saved.recent_copies = history.recent_copies(&self.settings);
                self.session.has_last_citation = !saved.recent_copies.is_empty();
                Ok(saved)
            }),
            ShellMethod::SettingsSearch => {
                answer::<shell_methods::SettingsSearch>(params, |request| Ok(settings::declaration::search(&request)))
            }
            ShellMethod::SettingsAi => answer::<shell_methods::SettingsAi>(params, |_| {
                let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                self.ai_settings(crate::agent_apps::settings(&home))
            }),
            ShellMethod::SettingsAiChange => answer::<shell_methods::SettingsAiChange>(params, |request| {
                let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                self.ai_settings(crate::agent_apps::change_settings(&home, &self.settings, request)?)
            }),
            ShellMethod::SystemAction => answer::<shell_methods::SystemAction>(params, |request| {
                if let SystemAction::Recent { copy } = &request.action {
                    self.copy_recent(request.file, copy)
                } else {
                    crate::system_actions::perform(request, &self.settings, self.services.engine, &mut self.spotlight)
                }
            }),
            ShellMethod::Integration => answer::<shell_methods::Integration>(params, |request| {
                // Writer's extension is built in this turn, including its menu and messages.
                let _speaking = self.speak_as(request.language)?;
                crate::system_actions::integration(request, &(self.services.settings)(self.settings.clone()))
            }),
            ShellMethod::Maintenance => answer::<shell_methods::Maintenance>(params, crate::system_actions::maintain),
            ShellMethod::SystemReferenceChange => answer::<shell_methods::SystemReferenceChange>(params, |request| {
                use ibis_core::contract::system_actions::{AiAdditionDecision as Decision, SystemReferenceChange};
                let authorizing = matches!(request, SystemReferenceChange::AuthorizeZoteroAdds {});
                let proposal = match &request {
                    SystemReferenceChange::ReviewAiAddition {
                        decision: Decision::Add { id } | Decision::Remove { id },
                    } => Some(id.clone()),
                    _ => None,
                };
                let result = crate::system_actions::change_reference(request, &self.settings, self.services.engine);
                if authorizing && result.is_ok() {
                    self.refresh_additions();
                }
                if let Some(id) = proposal
                    && let Ok(proposal) = crate::write::Proposals::beside(&self.settings).get(&id)
                    && let Some(outcome) = proposal.outcome()
                {
                    self.record_write(outcome)?;
                }
                result
            }),
            ShellMethod::SpotlightChange => answer::<shell_methods::SpotlightChange>(params, |request| {
                crate::system_actions::change_spotlight(request, &self.owner(), self.services.engine)
            }),
            ShellMethod::Updates => {
                answer::<shell_methods::Updates>(params, |request| crate::updates::answer(request, &self.owner()))
            }
            ShellMethod::SettingsFile => {
                answer::<shell_methods::SettingsFile>(params, |_request| settings::native::settings_file(&self.owner()))
            }
            ShellMethod::SettingsDetail => answer::<shell_methods::SettingsDetail>(params, |request| {
                let saved = settings::native::read_settings(
                    ibis_core::contract::settings::SettingsReadRequest::Read {},
                    &self.owner(),
                    self.opened().as_ref(),
                )?;
                let recent = self
                    .history()
                    .formats
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                settings::detail::read(request, saved, &recent, &self.engine, || {
                    let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                    self.ai_settings(crate::agent_apps::settings(&home))
                })
            }),
            ShellMethod::SettingsCatalogue => {
                answer::<shell_methods::SettingsCatalogue>(params, settings::native::settings_catalogue)
            }
            ShellMethod::SettingsLicences => answer::<shell_methods::SettingsLicences>(params, crate::about::licences),
            ShellMethod::SettingsImport => answer::<shell_methods::SettingsImport>(params, |request| {
                settings::native::settings_backup(request, &self.owner(), true)
            }),
            ShellMethod::SettingsExport => answer::<shell_methods::SettingsExport>(params, |request| {
                settings::native::settings_backup(request, &self.owner(), false)
            }),
            ShellMethod::WelcomeLookup => answer::<shell_methods::WelcomeLookup>(params, |request| {
                if !self
                    .owner()
                    .read()
                    .cites()
                    .is_ok_and(|saved| saved.portable.online_actions())
                {
                    return Err(crate::online::off());
                }
                let identifier = ibis_core::identifier::public_doi(&request.doi).ok_or(ErrorCode::BadInput)?;
                let answer = crate::online::lookup(
                    &self.engine,
                    crate::online::LookupRequest {
                        related: None,
                        identifier,
                        pdf: None,
                        cff: None,
                        style: None,
                    },
                    &Cancellation::default(),
                )?;
                Ok(ibis_core::contract::settings::WelcomeLookupResult {
                    citation: answer.data.citation,
                })
            }),
            ShellMethod::Diagnostics => {
                answer::<shell_methods::Diagnostics>(params, |request| self.diagnostics(request))
            }
            ShellMethod::Feedback => answer::<shell_methods::Feedback>(params, |request| {
                Ok(crate::about::feedback(
                    request.kind,
                    request.os_version.as_ref().map(|version| version.as_str()),
                ))
            }),
            ShellMethod::HomeModel => {
                answer::<shell_methods::HomeModel>(params, |request| Ok(crate::home::model(request)))
            }
            ShellMethod::HomeRecord => {
                answer::<shell_methods::HomeRecord>(params, |request| Ok(crate::home::record_form(request)))
            }
            ShellMethod::HomeBrowse => answer::<shell_methods::HomeBrowse>(params, |request| {
                let beside = crate::home::Beside {
                    settings: &self.settings,
                    opening: self.history().opening_groups(&self.settings),
                };
                self.home.browse.read(request, beside)
            }),
            ShellMethod::HomeOverview => {
                answer::<shell_methods::HomeOverview>(params, |request| self.home_overview(request))
            }
            ShellMethod::HomeStart => answer::<shell_methods::HomeStart>(params, |request| {
                let changes = self.changes.as_ref().ok_or(ErrorCode::BadInput)?;
                let history = self.history();
                self.home.checked_documents = history.checked_documents.clone();
                self.home.cited = history.enabled(&self.settings).then(|| history.refs.clone());
                self.home
                    .start(request, self.services.engine, self.settings.clone(), changes.clone())
            }),
            ShellMethod::HomeCancel => {
                answer::<shell_methods::HomeCancel>(params, |request| self.home.cancel(request.id))
            }
            ShellMethod::Deliver => return self.deliver(params, until, grant),
        };
        if let Err(error) = &result
            && !noted
        {
            self.services.problems.note(method.as_str(), *error);
        }
        self.keep_bib();
        Ok(Turned::Reply(result.map_err(|error| self.refusal(error))))
    }

    /// Whole or not at all: never while the library could not be opened. That
    /// it is the one Settings choose is asked when the file is written.
    fn keep_bib(&self) {
        let Some(file) = self.owner().view().settings.device.kept_bib.clone() else {
            return;
        };
        let whole = match &self.selection {
            Some(selection) => !selection.explicit,
            None => false,
        };
        if whole
            && self.retained_failure.is_none()
            && let Some(looked) = self.looked_at_source()
        {
            let (selection, settings, kept) = (self.selection.clone(), self.settings.clone(), file.clone());
            let chosen = move || {
                let saved = settings::load(&settings);
                saved.cites().is_ok_and(|saved| {
                    saved.device.kept_bib.as_ref() == Some(&kept)
                        && match &selection {
                            Some(selection) => selection.is_chosen(saved),
                            None => saved.chosen().is_none(),
                        }
                })
            };
            crate::kept::check(&self.engine, &file, looked, Box::new(chosen));
        }
    }

    fn record_write(&self, outcome: crate::write::WriteOutcome) -> Result<(), EngineError> {
        let changes = self.changes.as_deref();
        if crate::delivered::Deliveries::beside(&self.settings)
            .record(outcome.clone(), changes.map(|changes| changes.session()), true)
            .map_err(|_| ErrorCode::SourceUnavailable)?
            && let Some(changes) = changes
        {
            changes.delivery(None, outcome);
        }
        Ok(())
    }

    fn owner(&self) -> Arc<Owner> {
        (self.services.settings)(self.settings.clone())
    }

    fn read_settings(
        &self,
        request: ibis_core::contract::settings::SettingsReadRequest,
    ) -> Result<ibis_core::contract::settings::SettingsResult, EngineError> {
        let mut saved = settings::native::read_settings(request, &self.owner(), self.opened().as_ref())?;
        saved.recent_copies = self.history().recent_copies(&self.settings);
        saved.editor_endpoint = self.editors.status();
        Ok(saved)
    }

    fn watch(&self, changes: &watches::Generation, after: u64, method: ShellMethod) -> u64 {
        let draining = match self.access {
            Access::Warm { draining, .. } => Some(draining),
            Access::Private { .. } => None,
        };
        // Leave time in the transport deadline to read the snapshot and send it.
        changes.wait(
            after,
            method.deadline().duration() - std::time::Duration::from_secs(5),
            draining,
        )
    }

    fn watch_libraries(
        &mut self,
        after: u64,
    ) -> Result<ibis_core::contract::settings::LibraryWatchResult, EngineError> {
        use ibis_core::contract::settings::{LibraryWatchResult, SettingsReadRequest};
        let owner = self.owner();
        let changes = owner.changes().libraries.clone();
        let chosen = |view: &settings::Loaded| match &view.settings.portable.library {
            Some(settings::LibrarySetting::Bibtex(path)) => Some(path.clone()),
            _ => None,
        };
        let mut paths: Vec<_> = chosen(&owner.view()).into_iter().collect();
        if self.library_files.is_none() {
            let signal = changes.clone();
            self.library_files = watches::Files::new(move || signal.advance(), false).ok();
            if let Some(files) = &mut self.library_files {
                files.bind(paths.clone(), false);
            }
        }
        let generation = self.watch(&changes, after, ShellMethod::LibraryWatch);
        let snapshot = if generation != after {
            let snapshot = self.read_settings(SettingsReadRequest::Discover {})?;
            paths.extend(chosen(&owner.view()));
            paths.extend(
                snapshot
                    .found_libraries
                    .iter()
                    .flatten()
                    .map(|library| PathBuf::from(&library.file)),
            );
            if let Some(files) = &mut self.library_files {
                files.bind(paths, false);
            }
            Some(snapshot)
        } else {
            None
        };
        Ok(LibraryWatchResult { generation, snapshot })
    }

    fn refresh_additions(&mut self) {
        let (Some(files), Some(changes)) = (&mut self.ai_files, &self.changes) else {
            return;
        };
        let store = crate::write::Proposals::beside(&self.settings);
        files.bind([store.dir().to_owned()], true);
        if let Ok(state) = crate::write::review_state(&self.settings, self.language, 0) {
            changes.view(Event::AiAdditions { state: Arc::new(state) });
        }
    }

    fn leave_editor(&mut self) {
        if let Some(request) = self.editor.take() {
            self.editors.cancel(&request.id);
        }
    }

    /// What was collected for an editor that never got it is the person's citation
    /// from here on. One that was waiting when the editor asked is an Undo away.
    fn keep_editor_citation(&mut self) {
        if !self.session.has_unsent_editor_citation() {
            return;
        }
        let library = self.citing.clone();
        let waiting = self
            .waiting_citation(library.as_ref(), false)
            .map(|resume| resume.citation);
        let waiting = waiting.or_else(|| {
            let deliveries = crate::delivered::Deliveries::beside(&self.settings);
            Some(self.drafts.unsent(library.as_ref(), &deliveries)?.0)
        });
        let waiting = waiting.map(|draft| PickerDraft { waiting: None, ..draft });
        self.session.keep_editor_citation(waiting);
        self.keep();
    }

    fn end_editor_delivery(&mut self) {
        self.leave_editor();
        let loaded = self.owner().view();
        let defaults = settings::Settings::default();
        let scope = super::format_scope::for_destination(loaded.cites().unwrap_or(&defaults), None, None);
        self.engine.citations().invalidate(SessionId::PICKER);
        self.session.end_editor(scope);
    }

    fn history(&self) -> Arc<History> {
        self.services.histories.of(&self.settings)
    }

    fn show_peek_history(&self, item: &ItemRef, peek: &mut PickerPeek, include_deliveries: bool) {
        let history = self.history();
        if !history.enabled(&self.settings) {
            return;
        }
        history.checked_documents.show(self.language, item, peek);
        if !include_deliveries {
            return;
        }
        let groups = history.refs.lock();
        let titles = groups
            .groups()
            .iter()
            .filter(|group| group.items.contains(item))
            .take(5)
            .map(|group| {
                let app = AppId {
                    system: crate::SYSTEM,
                    id: group.app.clone(),
                };
                let name = ibis_core::destination::lookup(&app).map_or(app.id.as_str(), |app| app.name);
                group.document.as_ref().map_or_else(
                    || name.to_owned(),
                    |document| {
                        crate::catalogue::say(
                            self.language,
                            "home-cited-group",
                            &[("document", &document.name), ("app", name)],
                        )
                    },
                )
            })
            .collect::<Vec<_>>();
        peek.history = (!titles.is_empty()).then_some(titles);
    }

    /// What Settings may say about the library this connection read last.
    fn opened(&self) -> Option<settings::native::Opened<'_>> {
        use settings::native::Opened;
        // The open library's live count outlasts an earlier check of the same library.
        let checked = self
            .checked
            .as_ref()
            .filter(|(library, _)| Some(library) != self.source());
        match checked {
            Some((library, Ok(references))) => Some(Opened::Ready {
                library,
                references: *references,
            }),
            Some((library, Err(reason))) => Some(Opened::Failed {
                library,
                reason: *reason,
            }),
            None => {
                let library = self.source()?;
                let (snapshot, _) = self.engine.health().ok()?;
                let references = crate::health::counts(&snapshot).values().sum();
                Some(Opened::Ready { library, references })
            }
        }
    }

    fn open(&mut self, request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        // Writer asks for its citations in the picker itself, never in a pane or for an editor.
        let pane = request.presentation.as_ref().is_some_and(|shown| shown.word_pane);
        let asked = (request.editor.is_none() && !pane && !self.memory_only_draft)
            .then(crate::libreoffice::asked)
            .flatten();
        self.open_on(request, asked)
    }

    /// `asked` is a citation of the open Writer document, to be changed.
    fn open_on(
        &mut self,
        request: PickerOpenRequest,
        asked: Option<crate::libreoffice::Asked>,
    ) -> Result<PickerOpenResult, EngineError> {
        let saved = settings::load(&self.settings);
        let choice = saved.cites().ok();
        let selection = super::open_library_setting(&request, choice)?.map(|source| {
            let mut selection = Selection::new(source, choice);
            selection.explicit = request.file.is_some();
            selection
        });
        let join = self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.can_join(selection.as_ref(), request.reload));
        let continuing_editor = self
            .editor
            .as_ref()
            .is_some_and(|editor| request.editor.as_ref() == Some(&editor.id));
        let editor = request
            .editor
            .as_deref()
            .map(|id| self.editors.claim(id, continuing_editor).ok_or(ErrorCode::NotFound))
            .transpose()?;
        if !continuing_editor {
            self.leave_editor();
            self.keep_editor_citation();
        }
        self.editor = editor.clone();
        self.session.clear_suggestion();
        let _speaking = self.speak_as(request.language)?;
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        (self.site, self.target, self.target_identity) = if editor.is_some() {
            (None, None, None)
        } else {
            (
                super::open_site(&request),
                super::open_destination(&request),
                request.identity,
            )
        };
        self.history_document = request.history_document;
        self.rows_first = request.rows_first;
        self.memory_only_draft |= request
            .presentation
            .as_ref()
            .is_some_and(|presentation| presentation.word_pane);
        let fresh = editor.is_none() && request.summoned.unwrap_or(!request.resume);
        // Asked in Writer. With another known app in front, that picker never opened.
        let elsewhere = |app: &AppId| !delivery::is_writer(app) && ibis_core::destination::lookup(app).is_some();
        let asked = asked.filter(|_| !self.target.as_ref().is_some_and(elsewhere));
        if asked.is_some() && !self.target.as_ref().is_some_and(delivery::is_writer) {
            (self.target, self.target_identity) = (Some(crate::libreoffice::app()), None);
        }
        // The library can be read again while a citation is being changed.
        let unread = (self.loading.as_ref())
            .and_then(|loading| loading.opening.as_ref()?.resume.as_ref())
            .is_some_and(|resume| resume.correcting.is_some());
        let still_correcting = asked.is_none() && editor.is_none() && !fresh && (unread || self.session.corrects());
        let corrects = asked.is_some() || still_correcting;
        let library = selection.as_ref().map(|selection| selection.source.clone());
        let switched = self.citing != library;
        if switched {
            self.switch_citation(library.clone());
        } else if asked.is_some() || editor.is_some() && !continuing_editor {
            self.put_citation_away(library.clone());
        }
        let waiting = if editor.is_none() && !corrects {
            self.waiting_citation(library.as_ref(), fresh)
                .filter(|_| request.resume)
        } else {
            None
        };
        // The session owns the latest query. A pending draft follows a
        // continuing opening and is verified against the library it receives.
        let pending = self.loading.as_mut().filter(|_| {
            corrects == unread
                && asked.is_none()
                && request.resume
                && !switched
                && (continuing_editor || corrects || (editor.is_none() && self.session.keeps_draft()))
        });
        let continuing_pending = pending.is_some();
        let mut resume = if let Some(asked) = asked {
            Some(PickerResume {
                correcting: Some(Correcting::Asked(asked)),
                ..PickerResume::default()
            })
        } else if let Some(loading) = pending {
            let mut current = self.session.take_resume(true).unwrap_or_default();
            if let Some(saved) = loading.opening.as_mut().and_then(|opening| opening.resume.take()) {
                current.citation = saved.citation;
                current.correcting = saved.correcting;
                current.dismissed_for = saved.dismissed_for;
                current.destination = saved.destination;
            }
            Some(current)
        } else if still_correcting {
            self.session.take_resume(true)
        } else if editor.is_some() {
            continuing_editor
                .then(|| self.session.take_resume(request.resume))
                .flatten()
        } else if waiting.is_some() {
            waiting
        } else if !switched && (self.selection.is_some() || self.session.has_library()) && self.session.keeps_draft() {
            self.session.take_resume(request.resume)
        } else if !self.memory_only_draft && request.resume && self.history().enabled(&self.settings) {
            let deliveries = crate::delivered::Deliveries::beside(&self.settings);
            self.drafts
                .unsent(library.as_ref(), &deliveries)
                .map(|(draft, age)| PickerResume {
                    citation: draft,
                    dismissed_for: fresh.then_some(age),
                    ..PickerResume::default()
                })
        } else {
            None
        };
        if !join {
            self.stop_loading();
        }
        if fresh
            && !corrects
            && !continuing_pending
            && saved.cites().is_ok_and(|saved| saved.portable.remember_search())
            && let Some(query) = self.session.last_search()
        {
            let resumed = resume.get_or_insert_with(PickerResume::default);
            if resumed.query.is_empty() {
                resumed.query = query.to_owned();
                resumed.query_offered = true;
            }
        }
        if !self.memory_only_draft && editor.is_none() && resume.is_none() {
            let _ = self.drafts.save(library.as_ref(), &PickerDraft::default());
        }
        if fresh {
            if let Ok((_, prior)) = self.owner().change(|saved| {
                let show_tips = saved.portable.show_tips();
                let memory = &mut saved.device.picker_notices;
                memory.openings = memory.openings.saturating_add(1).min(4);
                if show_tips {
                    memory.choose_daily_tip(super::session::today(std::time::SystemTime::now()), |tip| {
                        cfg!(target_os = "macos")
                            || !matches!(
                                tip,
                                NoticePrompt::DragTip | NoticePrompt::VerifyTip | NoticePrompt::DetailsTip
                            )
                    });
                }
                let prior = memory.clone();
                memory.previous_opening_offered = false;
                Ok::<_, settings::SettingsError>(prior)
            }) {
                self.session.begin_notices(prior);
            } else {
                self.session.suppress_notices();
            }
        }
        let library = if join {
            Library::Loading
        } else {
            let whole = resume.as_ref().is_none_or(|resume| resume.citation.is_empty());
            self.read_library(selection.as_ref(), request.reload, whole)?
        };
        let mut opening = Opening {
            language: request.language,
            presentation: request.presentation,
            reload: request.reload
                || (join
                    && self
                        .loading
                        .as_ref()
                        .and_then(|loading| loading.opening.as_ref())
                        .is_some_and(|opening| opening.reload)),
            fresh,
            resume,
            app_run: request.app_run,
        };
        let loading = matches!(library, Library::Loading);
        let source = selection.as_ref().map(|selection| &selection.source);
        let result = self.finish_open(source, library, &mut opening, None);
        if let Some(pending) = self.loading.as_mut().filter(|_| join) {
            pending.opening = Some(opening);
            pending.revision = result.revision;
        } else if loading && let Some(selection) = selection {
            self.start_loading(selection, Some(opening), result.revision)?;
        }
        Ok(result)
    }

    /// The window shows Zotero's last known references at once. A read goes on
    /// beside it, so typing never waits, and the window asks again for more.
    fn home_overview(
        &mut self,
        request: ibis_core::contract::home::HomeOverviewRequest,
    ) -> Result<ibis_core::contract::home::HomeLibraryOverview, EngineError> {
        let saved = settings::load(&self.settings);
        let selection = saved
            .cites()
            .ok()
            .filter(|_| request.library_file.is_none())
            .and_then(|saved| Some(Selection::new(saved.chosen()?.clone(), Some(saved))));
        let Some((selection, settings::LibrarySetting::Zotero(libraries))) =
            selection.as_ref().map(|selection| (selection, &selection.source))
        else {
            return self
                .home
                .overview(request, (self.services.engine)()?, self.settings.clone());
        };
        let mut open = self.selection.as_ref() == Some(selection);
        if !open && self.last_known.as_ref() != Some(selection) {
            self.stop_check();
            self.stop_loading();
            self.engine = selection.configure((self.services.engine)()?.with_online_settings(self.settings.clone()));
            self.selection = None;
            self.looked = None;
            self.checked = None;
            self.retained_failure = None;
            self.last_known = Some(selection.clone());
            // What was read last, also before a restart, shows while Zotero is read again.
            open = self.services.checks.zotero.use_snapshot(
                &mut self.engine,
                libraries.libraries(),
                selection.profile.as_deref(),
            );
            self.selection = open.then(|| selection.clone());
        }
        if open {
            self.last_known = None;
            self.rows_changed |= self.take_found(true);
            // Another opening may have read Zotero since. A read of this one's own comes first.
            if self.check.is_none() {
                self.rows_changed |= self.services.checks.zotero.use_newer(
                    &mut self.engine,
                    libraries.libraries(),
                    selection.profile.as_deref(),
                );
            }
            let retired = std::mem::take(&mut self.retired);
            if !request.again || retired {
                // Unlike a picker opening, a visit is rare enough to always read a changed file.
                self.next_full = None;
                self.start_check(&selection.source, true);
            }
        } else if self.loading.is_none() && !request.again {
            self.start_loading(selection.clone(), None, 0)?;
        }
        let checking = self.check.as_ref().is_some_and(|(_, thread)| !thread.is_finished());
        let found = self
            .found
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        let mut overview = self.home.opened(
            request.language,
            self.engine.clone(),
            &self.settings,
            &selection.source,
            self.retained_failure,
            self.loading.is_some(),
        )?;
        overview.read_again_ms = (self.loading.is_some() || checking || found).then_some(HOME_READ_AGAIN_MS);
        overview.rows_changed = std::mem::take(&mut self.rows_changed) || !request.again;
        Ok(overview)
    }

    /// Explicit file openings stay scoped to the named file.
    fn read_library(
        &mut self,
        selection: Option<&Selection>,
        reload: bool,
        whole: bool,
    ) -> Result<Library, EngineError> {
        let changed = selection != self.selection.as_ref() || (selection.is_none() && self.checked.is_some());
        if changed || reload {
            self.stop_check();
        }
        if changed {
            let engine = (self.services.engine)()?.with_online_settings(self.settings.clone());
            self.engine = if let Some(selection) = selection {
                selection.configure(engine)
            } else {
                engine
            };
            self.selection = None;
            self.looked = None;
            self.checked = None;
            self.retained_failure = None;
            if let Some(selection) = selection
                && let settings::LibrarySetting::Zotero(libraries) = &selection.source
                && self.services.checks.zotero.use_snapshot(
                    &mut self.engine,
                    libraries.libraries(),
                    selection.profile.as_deref(),
                )
            {
                self.selection = Some(selection.clone());
            }
        }
        if let Some(selection) = selection {
            if reload || self.selection.is_none() {
                return Ok(Library::Loading);
            }
            self.take_found(whole);
            self.start_check(&selection.source, whole);
        }
        Ok(Library::Read(None))
    }

    fn start_loading(
        &mut self,
        selection: Selection,
        opening: Option<Opening>,
        revision: u64,
    ) -> Result<(), EngineError> {
        let engine = (self.services.engine)()?.with_online_settings(self.settings.clone());
        let session = self.services.checks.session(Some(selection.clone()));
        let (chosen, settings) = (selection.clone(), self.settings.clone());
        let notify = self.services.library_changed.clone();
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let reload = opening.as_ref().is_some_and(|opening| opening.reload);
        let id = Arc::new(());
        let completed = id.clone();
        std::thread::Builder::new()
            .name("ibis-picker-load".into())
            .spawn(crate::catalogue::carried(move || {
                let read = session.load(engine, reload, &stop).and_then(|loaded| {
                    if !chosen.explicit {
                        chosen.stands(&settings)?;
                    }
                    Ok(loaded)
                });
                if stop.is_cancelled() && read.as_ref().is_err_and(|e| e.code == ErrorCode::Cancelled) {
                    return;
                }
                notify(LibraryCompletion { id: completed, read });
            }))
            .map_err(|_| ErrorCode::SourceUnavailable)?;
        self.loading = Some(Loading {
            selection,
            id,
            cancel,
            opening,
            revision,
        });
        Ok(())
    }

    fn stop_loading(&mut self) {
        if let Some(loading) = self.loading.take() {
            loading.cancel.cancel();
        }
    }

    /// Reject superseded work before taking the current opening or changing
    /// anything visible. A joined read completes the latest opening revision.
    pub fn complete_library(&mut self, completion: LibraryCompletion) -> Option<PickerOpenResult> {
        if !Arc::ptr_eq(&self.loading.as_ref()?.id, &completion.id) {
            return None;
        }
        let _speaking = crate::catalogue::speak(self.language);
        let Loading {
            selection,
            opening,
            revision,
            ..
        } = self.loading.take()?;
        let Some(mut opening) = opening else {
            if let Library::Read(Some(failure)) = self.take_up(selection, completion.read, true) {
                self.retained_failure = Some(failure);
            }
            self.rows_changed = true;
            return None;
        };
        let source = selection.source.clone();
        let whole = opening.resume.as_ref().is_none_or(|resume| resume.citation.is_empty());
        let library = self.take_up(selection, completion.read, whole);
        let result = self.finish_open(Some(&source), library, &mut opening, Some(revision));
        if let Some(changes) = &self.changes {
            changes.opened(result);
            return None;
        }
        Some(result)
    }

    /// On a failed refresh, only a complete matching publication may stay.
    fn take_up(&mut self, selection: Selection, read: Result<Loaded, EngineError>, whole: bool) -> Library {
        self.checked = None;
        let read = read.and_then(|loaded| {
            if !selection.explicit {
                selection.stands(&self.settings)?;
            }
            Ok(loaded)
        });
        self.retained_failure = None;
        match read {
            Ok(Loaded { engine, looked }) => {
                self.engine = engine;
                self.looked = looked;
                if looked.is_none() {
                    self.start_check(&selection.source, whole);
                }
                self.selection = Some(selection);
            }
            Err(error)
                if self.selection.as_ref() == Some(&selection) && error.reason != Some(ErrorReason::MissingFile) =>
            {
                self.retained_failure = Some(error);
                self.start_check(&selection.source, whole);
            }
            Err(error) => {
                self.selection = None;
                self.checked = Some((selection.source, Err(error.reason)));
                return Library::Read(Some(error));
            }
        }
        Library::Read(None)
    }

    fn opening_paste_refusal(&self, enabled: bool) -> Option<CopyReason> {
        if self.editor.is_some() {
            return None;
        }
        delivery::opening_refusal(
            &self.settings,
            crate::SYSTEM,
            self.target.as_ref().map(|app| (app, self.target_identity.as_deref())),
            enabled,
            self.access.permits_paste(),
        )
    }

    /// Answer an opening from what its library read found: the session
    /// opened over it, or over the library still loading. What waits for
    /// the library (a resumed draft, the reference list, a milestone) waits
    /// in `opening` until it is read.
    fn finish_open(
        &mut self,
        source: Option<&settings::LibrarySetting>,
        library: Library,
        opening: &mut Opening,
        completing: Option<u64>,
    ) -> PickerOpenResult {
        let read = library;
        let loading = matches!(read, Library::Loading);
        let degraded = if loading { None } else { self.retained_failure };
        let saved = settings::load(&self.settings);
        let history = self.history();
        let recent = history.recent(&self.settings, self.target.as_ref());
        self.session.has_last_citation = history.last(&self.settings).is_some();
        let editor = self.editor.clone();
        let reference_list = opening
            .app_run
            .as_deref()
            .filter(|_| editor.is_none() && !loading)
            .and_then(|run| history.app_runs.open(run, self.target.as_ref()));
        let corrects = opening
            .resume
            .as_ref()
            .is_some_and(|resume| resume.correcting.is_some());
        let resume = if loading {
            opening.resume.as_ref().map(PickerResume::while_loading)
        } else {
            opening.resume.take()
        };
        let mut unread = None;
        // Each opening reads what settings choose for the picker.
        let choices = saved
            .cites()
            .map(|saved| saved.portable.picker_choices())
            .unwrap_or_default();
        self.session.set_choices(&self.engine, choices);
        let refusal = self.opening_paste_refusal(saved.cites().is_ok_and(|saved| saved.portable.paste()));
        let writer_ready = saved
            .cites()
            .is_ok_and(|saved| delivery::writer_ready(self.target.as_ref(), saved.portable.paste))
            || corrects && crate::libreoffice::ready();
        if writer_ready && completing.is_none() {
            crate::libreoffice::warm();
        }
        let language = opening.language;
        let presentation = opening.presentation.clone().unwrap_or_default();
        let history_document = self.history_document.clone();
        let (session, engine) = (&mut self.session, &self.engine);
        let mut result = super::open_result(
            &self.settings,
            editor.as_ref().map_or(
                super::Destination::App {
                    app: self.target.as_ref(),
                    site: self.site.as_ref(),
                },
                super::Destination::Editor,
            ),
            source,
            read,
            language,
            |scope, mut pending| {
                pending.paste_refusal = refusal;
                pending.writer_ready = writer_ready;
                pending.corrects = corrects;
                pending.history_document = history_document;
                pending.presentation = presentation;
                if let Some(failure) = degraded {
                    pending.problem = Some(super::refresh_failed(language, failure.reason));
                }
                let ready = pending.ready();
                pending.reference_list = reference_list;
                // A library that cannot be read empties no citation.
                let resume = if ready || loading {
                    resume
                } else {
                    unread = resume;
                    None
                };
                if completing.is_some() {
                    session.complete_library(engine, pending, resume)
                } else {
                    session.open(engine, pending, scope.clone(), recent, language, resume)
                }
            },
        );
        self.citation_waits(self.citing.clone(), unread);
        if let Some(revision) = completing {
            result.revision = revision;
        } else {
            self.learn_project();
        }
        if !loading {
            self.engine.words_unread(None); // Read beside the opening, so the first search has them.
        }
        // Wherever the library was switched, the picker that opens on it says so and can undo it.
        if completing.is_none()
            && !self.session.word_pane()
            && let Ok(saved) = saved.cites()
            && saved.portable.library.as_ref() == source
            && let Some(undo) = self.owner().library_undo(saved)
        {
            self.session.set_library_undo(undo);
        }
        let ready = result
            .libraries
            .iter()
            .any(|library| library.condition == PickerLibraryCondition::Ready);
        // A ready opening writes what it holds, so a restored citation is as
        // fresh as its opening; one still loading leaves the file alone.
        self.saved = (!ready).then(|| (PickerDraft::default(), Instant::now()));
        if ready {
            if opening.reload && degraded.is_none() && !self.session.undoes_library() {
                self.session.set_remark(crate::catalogue::say(
                    self.language,
                    "library-reloaded",
                    &[(
                        "name",
                        &super::actions::library_display_name(result.libraries[0].kind, &result.libraries[0].name),
                    )],
                ));
            } else if opening.fresh && degraded.is_none() {
                self.milestone();
            }
            self.keep();
        }
        self.session.assistant_notice = self.assistant_notice();
        self.show_project_reference();
        if self.session.has_remark()
            || self.session.undoes_library()
            || self.session.assistant_notice.is_some()
            || self.session.project_reference.is_some()
        {
            let mut refreshed = self.session.state(&self.engine);
            refreshed.deliver = result.state.deliver.take();
            result.state = refreshed;
        }
        // Over Zotero, or in the Word pane, the picker offers what was just
        // highlighted in Zotero's reader. The pane cites it in the document's
        // own style, so its card holds no format and no citation text.
        let word_pane = self.session.word_pane();
        if ready
            && matches!(self.source(), Some(settings::LibrarySetting::Zotero(_)))
            && let Some(target) = self
                .target
                .as_ref()
                .filter(|app| word_pane || ibis_core::destination::finds_in_app(app))
            && let Ok(saved) = saved.cites()
        {
            let format = if word_pane {
                None
            } else {
                let history = self.history();
                let last = history
                    .refs
                    .lock()
                    .apps()
                    .map(|id| AppId {
                        system: target.system,
                        id: id.into(),
                    })
                    .find(|app| !ibis_core::destination::finds_in_app(app));
                crate::format::choose(saved, last.as_ref()).id
            };
            let change = self
                .changes
                .as_ref()
                .filter(|_| word_pane)
                .map(|s| (Arc::downgrade(s), result.revision));
            result.state.suggestion_pending = self.session.read_suggestion(&self.engine, format, change);
        }
        self.session
            .announcements
            .update(&mut result.state, Change::Refresh, language);
        result
    }

    fn milestone(&mut self) {
        let references = self.engine.health().ok().map_or(0, |(_, libraries)| {
            libraries.iter().map(|library| library.objects).sum()
        });
        let milestone = [
            (10_000, "delight-library10000"),
            (1_000, "delight-library1000"),
            (100, "delight-library100"),
        ]
        .into_iter()
        .find(|(threshold, _)| references >= *threshold);
        let Ok((_, remark)) = self.owner().change(|saved| {
            if !saved.portable.small_surprises() {
                return Ok::<_, settings::SettingsError>(None);
            }
            if let Some(count) = saved
                .device
                .delights
                .as_mut()
                .and_then(|delights| delights.citation_milestone.take())
            {
                return Ok(crate::catalogue::count_in(
                    self.language,
                    "delight-citation",
                    count as usize,
                ));
            }
            let Some((threshold, id)) = milestone else {
                return Ok(None);
            };
            let delights = saved.device.delights.get_or_insert_default();
            if threshold <= delights.library_milestone {
                return Ok(None);
            }
            delights.library_milestone = threshold;
            Ok(Some(crate::catalogue::say(self.language, id, &[])))
        }) else {
            return;
        };
        if let Some(text) = remark {
            self.session.set_remark(text);
        }
    }

    /// Speak `language` from here on. A shell that named its language in
    /// `picker/hello` keeps it: a request for another is a mistake in the shell.
    fn speak_as(&mut self, language: Language) -> Result<crate::catalogue::Speaking, EngineError> {
        if self.greeted && language != self.language {
            return Err(ErrorCode::Usage.into());
        }
        self.language = language;
        Ok(crate::catalogue::speak(language))
    }

    fn open_practice(&mut self, request: PickerPracticeOpenRequest) -> Result<PickerPracticeResult, EngineError> {
        self.leave_editor();
        self.session.clear_suggestion();
        let _speaking = self.speak_as(request.language)?;
        let choices = settings::load(&self.settings)
            .cites()
            .map(|saved| saved.portable.picker_choices())
            .unwrap_or_default();
        let (practice, result) = PickerPractice::open(request.language, choices)?;
        self.stop_loading();
        self.engine.citations().invalidate(SessionId::PICKER);
        self.home.clear();
        self.practice = Some(practice);
        Ok(result)
    }

    fn act_announced(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        self.session.after_refusal(&intent)?;
        let change = Change::from(&intent);
        let chooses = PickerSession::chooses_rows(&intent);
        let answer = self.act(intent);
        if chooses {
            self.session.refused = answer.as_ref().err().copied();
        }
        let mut state = answer?;
        self.session.announcements.update(&mut state, change, self.language);
        Ok(state)
    }

    fn act(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        // Some connection-owned intents never reach the session.
        self.session.observe_input(&intent);
        if self.session.app_reference_list().is_some() {
            self.history().enabled(&self.settings);
        }
        if matches!(
            intent,
            PickerIntent::Online {
                command: PickerActionId::EnableOnlineLookup
            }
        ) {
            if !self.session.awaiting_lookup_consent() {
                return Err(ErrorCode::BadInput.into());
            }
            self.owner()
                .change(|saved| {
                    saved.portable.set_online_actions(true);
                    Ok::<_, settings::SettingsError>(())
                })
                .map_err(|error| error.code())?;
        }
        let intent = match intent {
            PickerIntent::AssistantOutput { id, decision, file } => {
                return self.decide_assistant_output(id, decision, file);
            }
            intent => intent,
        };
        let dismissing = matches!(intent, PickerIntent::Dismiss);
        if dismissing {
            self.preview_picker_open = false;
            self.leave_editor();
            self.keep_editor_citation();
        }
        // What these intents teach or forget of answered notices is saved, so
        // the next launch remembers it too.
        let before = matches!(
            intent,
            PickerIntent::Type { .. }
                | PickerIntent::OpenPalette { .. }
                | PickerIntent::InputUsed { mouse: false, .. }
                | PickerIntent::NoticeContext { .. }
        )
        .then(|| self.session.notice_memory().retired.clone());
        let crash_report = self.session.notice_crash_report();
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt: NoticePrompt::ProjectReference,
            feedback,
        } = intent
        {
            return self.decide_project_reference(opening, feedback);
        }
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt,
            feedback,
        } = &intent
            && self.session.accepts_notice_feedback(*opening, *prompt, *feedback)
            && self
                .owner()
                .change(|saved| {
                    saved.device.picker_notices.record(*prompt, *feedback, crash_report);
                    Ok::<_, settings::SettingsError>(())
                })
                .is_err()
        {
            self.session.suppress_notices();
            return Err(ErrorCode::SourceUnavailable.into());
        }
        let intent = match intent {
            PickerIntent::ScreenText { lines } => self.session.screen_text(&lines)?,
            PickerIntent::ZoteroRows { titles } => {
                self.session.zotero_selected_rows(&self.engine, titles);
                None
            }
            intent => Some(intent),
        };
        // Typing replaces the rows, so it takes up what a check found;
        // every other intent acts on the rows the shell last showed.
        if let Some(PickerIntent::Type { query }) = &intent
            && super::session::accepts_query(query)
        {
            let whole = self.session.draft().is_empty();
            if self.take_found(whole) {
                let status = self
                    .retained_failure
                    .map(|failure| super::refresh_failed(self.language, failure.reason));
                self.session.set_refresh_problem(status);
                self.session.refresh(&self.engine);
            }
            let again = std::mem::take(&mut self.retired) || self.retained_failure.is_some();
            if let Some(source) = self.source().cloned().filter(|_| again && self.loading.is_none()) {
                self.start_check(&source, whole);
            }
        }
        // Typing and moving answer with the rows, and the citation follows.
        self.session.defer_preview(
            self.rows_first
                && matches!(
                    intent,
                    Some(PickerIntent::Type { .. } | PickerIntent::Move { .. } | PickerIntent::Highlight { .. })
                ),
        );
        let format_choice = match &intent {
            Some(PickerIntent::UseFormat { id }) => id.clone(),
            _ => None,
        };
        self.session.assistant_notice = if dismissing { None } else { self.assistant_notice() };
        self.show_project_reference();
        let state = match intent {
            Some(PickerIntent::ReopenLast) => self
                .history()
                .last(&self.settings)
                .ok_or_else(|| ErrorCode::NotFound.into())
                .and_then(|last| self.session.reopen_last(&self.engine, last)),
            Some(intent) => self.session.apply_intent(&self.engine, intent),
            None => Ok(self.session.state(&self.engine)),
        };
        // A refused intent leaves nothing deferred for the next reply.
        self.session.defer_preview(false);
        let mut state = state?;
        if let Some(seconds) = state.kept_seconds {
            self.owner().updates.wait(Duration::from_secs(seconds));
        }
        if let Some(token) = self.session.undone_library.take() {
            self.owner().undo_reset(token)?;
            state.effect = Some(PickerEffect::ReopenLibrary {});
        }
        if let Some(id) = format_choice {
            self.history().record_format(&id);
        }
        if let Some(before) = before {
            let after = &self.session.notice_memory().retired;
            let learned: Vec<_> = after.difference(&before).cloned().collect();
            let forgot: Vec<_> = before.difference(after).cloned().collect();
            if !learned.is_empty() || !forgot.is_empty() {
                let _ = self.owner().change(|saved| {
                    let memory = &mut saved.device.picker_notices;
                    for prompt in learned {
                        memory.retire_id(prompt);
                    }
                    for prompt in &forgot {
                        memory.retired.remove(prompt);
                    }
                    Ok::<_, settings::SettingsError>(())
                });
            }
        }
        self.keep();
        Ok(state)
    }

    fn show_project_reference(&mut self) {
        let project = self.session.scope().and_then(|scope| scope.project.clone());
        self.session.project_reference = self.owner().additions.open(project.as_deref());
    }

    /// The person answered or dismissed the notice about a cited reference
    /// that is not in its project's `.bib`. An answer to an earlier message
    /// leaves the one shown now alone.
    fn decide_project_reference(&mut self, message: u64, feedback: NoticeFeedback) -> Result<PickerState, EngineError> {
        if !matches!(feedback, NoticeFeedback::Shown) {
            let shown = self.session.project_reference.take();
            if let Some(shown) = shown.filter(|shown| crate::additions::message(shown) == message) {
                let decision = match shown.actions.first() {
                    Some(first) if matches!(feedback, NoticeFeedback::Answered) => first.decision,
                    _ => ProjectReferenceDecision::Dismiss,
                };
                if let Some(query) = self.owner().additions.decide(&shown.id, decision)? {
                    return self.act(PickerIntent::Type { query });
                }
            }
        }
        self.show_project_reference();
        Ok(self.session.state(&self.engine))
    }

    fn assistant_notice(&self) -> Option<PickerNotice> {
        let proposal = assistant::next(&self.engine, &self.settings)?;
        let rows = self.session.prepare_output_insert(&self.engine, &proposal.items).ok()?;
        let title = &rows.first()?.title;
        let app = crate::agent_apps::label(&proposal.app)?;
        let text = crate::catalogue::say(
            self.language,
            if rows.len() == 1 {
                "picker-assistant-output"
            } else {
                "picker-assistant-output-more"
            },
            &[("app", app), ("title", title), ("count", &(rows.len() - 1).to_string())],
        );
        let action_label = crate::catalogue::say(
            self.language,
            match proposal.kind {
                PickerOutputKind::Insert => "picker-assistant-insert",
                PickerOutputKind::Export => "picker-assistant-export",
            },
            &[],
        );
        Some(PickerNotice {
            id: 0,
            remaining_ms: None,
            text,
            kind: PickerNoticeKind::Offer,
            action: Some(PickerNoticeAction::Respond),
            action_label: Some(action_label),
            command: Some(PickerActionId::RespondToNotice),
            status: None,
            dismissible: true,
            prompt: None,
            opening: 0,
            assistant_output: Some(PickerAssistantOutput {
                id: proposal.id,
                kind: proposal.kind,
            }),
        })
    }

    fn decide_assistant_output(
        &mut self,
        id: Fingerprint,
        decision: PickerOutputDecision,
        file: Option<String>,
    ) -> Result<PickerState, EngineError> {
        if decision == PickerOutputDecision::Reject && file.is_some() {
            return Err(ErrorCode::BadInput.into());
        }
        let decided = assistant::decide(&self.engine, &self.settings, &id, decision, |proposal| {
            if !self.session.can_review_output(proposal.kind) {
                return Err(ErrorCode::BadInput.into());
            }
            match (proposal.kind, file) {
                (PickerOutputKind::Insert, None) => self
                    .session
                    .prepare_output_insert(&self.engine, &proposal.items)
                    .map(Some),
                (PickerOutputKind::Export, Some(file)) => {
                    self.engine.share(
                        &crate::request::ShareRequest {
                            items: proposal
                                .items
                                .iter()
                                .cloned()
                                .map(crate::request::ItemSelector::Id)
                                .collect(),
                            document: None,
                            style: None,
                            output_locale: None,
                            pdfs: false,
                            reference_files: true,
                            folder: false,
                            numbered: false,
                            sources: false,
                            destination: Some(PathBuf::from(file)),
                            dialect: None,
                        },
                        &Cancellation::default(),
                    )?;
                    Ok(None)
                }
                _ => Err(ErrorCode::BadInput.into()),
            }
        });
        let approved = match decided {
            Ok(approved) => approved,
            // Show what the proposal holds now, so the next press answers that.
            Err(error) => {
                self.session.assistant_notice = self.assistant_notice();
                return Err(error);
            }
        };
        let exported = matches!(approved, Some(None));
        match approved {
            Some(Some(rows)) => self.session.stage_output_insert(rows),
            Some(None) => self.session.set_remark(crate::catalogue::say(
                self.language,
                "picker-assistant-export-done",
                &[],
            )),
            None => {}
        }
        self.session.assistant_notice = if exported { None } else { self.assistant_notice() };
        let state = self.session.state(&self.engine);
        self.keep();
        Ok(state)
    }

    fn read_format(&mut self) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Ok(self.session.refresh(&self.engine));
        }
        let owner = self.owner();
        let scope = super::read_format(&owner, self.target.as_ref(), self.site.as_ref())?;
        Ok(self.set_scope(scope))
    }

    fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Err(ErrorCode::Usage.into());
        }
        if let PickerChangeFormatRequest::CitationLocale { locale } = request {
            let owner = self.owner();
            settings::native::change_settings(
                ibis_core::contract::settings::SettingsChangeRequest::SetCitationLocale { locale },
                &owner,
                self.opened().as_ref(),
                |_, _| Err(ErrorCode::BadInput.into()),
            )?;
            let loaded = owner.read();
            let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
            self.session.set_choices(&self.engine, saved.portable.picker_choices());
            return Ok(self.session.refresh(&self.engine));
        }
        let pin = matches!(request, PickerChangeFormatRequest::Pin { .. });
        let chosen = match &request {
            PickerChangeFormatRequest::Remember { format, .. }
            | PickerChangeFormatRequest::MakeUsual { format, .. } => Some(format.clone()),
            _ => None,
        };
        let owner = self.owner();
        let scope = super::change_format(request, &owner, self.target.as_ref(), self.site.as_ref())?;
        if pin {
            return Ok(self.session.state(&self.engine));
        }
        if let Some(chosen) = chosen {
            self.history().record_format(&chosen);
        }
        Ok(self.set_scope(scope))
    }

    fn format_menu(&self, request: PickerFormatMenuRequest) -> Result<PickerFormatMenu, EngineError> {
        let scope = self
            .session
            .format_menu_scope(request.revision)
            .ok_or(ErrorCode::BadInput)?;
        if request.query.len() > 4096 {
            return Err(ErrorCode::BadInput.into());
        }
        let owner = self.owner();
        let loaded = owner.read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        Ok(super::format_scope::menu(
            self.language,
            &request,
            self.format_choices(&saved.portable.pinned_styles),
            scope,
            self.session.format().as_deref(),
            saved,
            self.target
                .as_ref()
                .is_some_and(|app| app.system != ibis_core::destination::System::Web),
        ))
    }

    fn set_scope(&mut self, scope: PickerFormatScope) -> PickerState {
        if self.session.app_reference_list().is_some() {
            self.history().enabled(&self.settings);
        }
        if self.session.scope() != Some(&scope) {
            self.engine.citations().invalidate(SessionId::PICKER);
        }
        let state = self.session.set_scope(&self.engine, scope);
        self.learn_project();
        self.keep();
        state
    }

    /// Have the project's keys ready before a citation needs them.
    fn learn_project(&self) {
        let owner = self.owner();
        let loaded = owner.view();
        if let Some(name) = self.session.scope().and_then(|scope| scope.project.as_deref())
            && let Ok(saved) = loaded.cites()
            && let Ok(writing) = settings::writings::find(saved, name)
            && let Some(path) = &writing.bibliography
        {
            owner.additions.learn(path);
        }
    }

    fn format_choices(&self, pinned: &[String]) -> super::format_scope::PickerFormatChoices {
        let history = self.history();
        let formats = history
            .formats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        super::format_scope::menu_choices(
            self.language,
            self.target.as_ref(),
            self.site.as_ref(),
            &formats,
            pinned,
        )
    }

    fn ai_settings(
        &self,
        mut result: ibis_core::contract::settings::SettingsAiResult,
    ) -> Result<ibis_core::contract::settings::SettingsAiResult, EngineError> {
        use ibis_core::contract::settings::SettingsAiLibrary;
        use settings::agent_access::{activity, attachment, attachment_override};
        let loaded = self.owner().read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        result.log_queries = saved.device.ai_log_queries;
        result.paused = saved.device.pause_ai;
        let names = |library: &crate::LibraryInfo| {
            self.engine
                .picker_library_name(&library.id)
                .unwrap_or_else(|| library.id.as_str().to_owned())
        };
        let library_grant = |id, name, app: Option<&str>| {
            let current = attachment(saved, app, &id);
            SettingsAiLibrary {
                override_grant: app
                    .and_then(|app| attachment_override(saved, app, &id))
                    .map(|rule| rule.grant),
                id,
                name,
                grant: current.grant,
                granted: current.granted,
            }
        };
        result.libraries = self
            .engine
            .libraries()?
            .libraries
            .into_iter()
            .filter(|library| {
                library
                    .capabilities
                    .contains(&ibis_sources::SourceCapability::AttachmentText)
            })
            .map(|library| {
                let name = names(&library);
                library_grant(library.id, name, None)
            })
            .collect();
        if let Some(settings::LibrarySetting::Bibtex(path)) = &saved.portable.library
            && let Ok(absolute) = std::path::absolute(path)
            && let Some(id) = ibis_sources::inspect_io(move || ibis_sources::named_library_id(&absolute))
            && !result.libraries.iter().any(|library| library.id == id)
        {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            result.libraries.push(library_grant(id, name, None));
        }
        result.manual_adding = settings::agent_access::adding_enabled(saved, settings::agent_access::MANUAL);
        result.manual_highlights = settings::agent_access::highlights_enabled(saved, None);
        for app in &mut result.apps {
            let id = if app.managed {
                app.id.as_str()
            } else {
                settings::agent_access::MANUAL
            };
            app.adding_enabled = app.connected && settings::agent_access::adding_enabled(saved, id);
            app.activity = activity(&self.settings, &app.id);
            app.search_enabled = app.connected && settings::agent_access::search_enabled(saved, id);
            app.outputs_enabled = app.connected && settings::agent_access::outputs_enabled(saved, id);
            let highlights = app.managed.then_some(app.id.as_str());
            app.highlights_enabled = app.connected && settings::agent_access::highlights_enabled(saved, highlights);
            if let Some(grants) = saved.device.ai_grants.get(&app.id) {
                app.highlights_grant = grants.highlights.filter(|_| app.highlights_enabled);
                app.search_grant = grants.search.filter(|_| app.search_enabled);
                app.outputs_grant = grants.outputs.filter(|_| app.outputs_enabled);
            }
            app.libraries = result
                .libraries
                .iter()
                .map(|library| {
                    library_grant(
                        library.id.clone(),
                        library.name.clone(),
                        app.managed.then_some(app.id.as_str()),
                    )
                })
                .collect();
        }
        Ok(result)
    }

    fn diagnostics(
        &self,
        request: ibis_core::contract::diagnostics::DiagnosticsRequest,
    ) -> Result<ibis_core::contract::diagnostics::DiagnosticsReport, EngineError> {
        let cancel = Cancellation::default();
        let (_, libraries) = self.engine.health()?;
        Ok(diagnostics::report(diagnostics::Facts {
            engine: match &self.access {
                Access::Warm { .. } => AnsweringEngine::Daemon,
                Access::Private { .. } => AnsweringEngine::Private,
            },
            sources: libraries.iter().map(diagnostics::source).collect(),
            // Opening any library saves the key the same way; inspecting it
            // instead would fix an unsaved key for this whole process.
            checks: diagnostics::checks(Some(self.settings.clone()), Ok(crate::identity::ids_last()), &cancel),
            problems: self.services.problems.latest(),
            shell: request.shell,
        }))
    }

    /// The held turn: the grant goes out through `grant`, and the turn ends
    /// with the shell's word on its native write.
    fn deliver(
        &mut self,
        params: &Value,
        until: Instant,
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<DeliveryAck>,
    ) -> io::Result<Turned> {
        let method = ShellMethod::Deliver.as_str();
        let refuse = |connection: &Self, error: EngineError| {
            connection.services.problems.note(method, error);
            Ok(Turned::Reply(Err(connection.refusal(error))))
        };
        let _turn = match &self.access {
            Access::Warm {
                turn,
                draining,
                unfenced,
                ..
            } => {
                let held = turn.lock().map_err(|_| io::Error::other("delivery unavailable"))?;
                if draining.load(Ordering::Acquire) {
                    return Ok(Turned::Draining);
                }
                // A pasting shell holds the endpoint fence for the whole turn.
                if let Some(unfenced) = unfenced
                    && unfenced()?
                {
                    return refuse(self, ErrorCode::BadInput.into());
                }
                Some(held)
            }
            Access::Private { .. } => None,
        };
        if self.session.palette_input().is_some() {
            return refuse(self, ErrorCode::BadInput.into());
        }
        let Ok(request) = decode::<shell_methods::Deliver>(params) else {
            return refuse(self, ErrorCode::BadInput.into());
        };
        let delivery = request.delivery.clone();
        let promised_paste = request.intent.promised_paste();
        // Check before looking up a spent ticket, even after reconnecting.
        // The atomic claim under the writer leases also catches races.
        if crate::delivered::Deliveries::beside(&self.settings).contains(&delivery) {
            return refuse(self, ErrorCode::AlreadyDelivered.into());
        }
        if self.pending.is_some() {
            return refuse(self, ErrorCode::Cancelled.into());
        }
        let editor = self.editor.as_ref();
        if editor.is_some_and(|request| !self.editors.waiting(&request.id)) {
            self.end_editor_delivery();
            return refuse(self, ErrorCode::Cancelled.into());
        }
        let copy_to_clipboard = matches!(request.intent, DeliveryIntent::Copy {});
        let corrects = self.session.corrects();
        let remember_citation = !request.intent.bibliography()
            && !corrects
            && !self.session.shares_references()
            && !self.session.has_prepared_reference_list();
        let mut citation_text = None;
        let mut granted = None;
        let mut editor_finished = false;
        let mut editor_has_it = false;
        let mut pasting = false;
        let entered = self.session.take_entered();
        let (session, target, site) = (&self.session, self.target.as_ref(), self.site.as_ref());
        let reference_list = session
            .app_reference_list()
            .filter(|_| remember_citation)
            .cloned()
            .and_then(|list| list.epoch().map(|epoch| (list, epoch)));
        let corrected = |new| session.corrected(new);
        let target_label = session.delivery_target();
        let owner = self.owner();
        let delivered = delivery::deliver(
            &self.engine,
            &self.settings,
            request,
            delivery::Context {
                additions: &owner.additions,
                session: self.changes.as_ref().map(|changes| changes.session()),
                draft: (editor.is_none() && !corrects && !self.memory_only_draft)
                    .then(|| session.draft().fingerprint())
                    .flatten(),
                until,
                system: crate::SYSTEM,
                destination: target.map(|app| (app, self.target_identity.as_deref())),
                target_label: target_label.as_deref(),
                refusal: session.delivery_refusal().or_else(|| {
                    if !self.access.permits_paste() {
                        Some(CopyReason::UnsupportedSystem)
                    } else {
                        (!session.paste_ready()).then_some(CopyReason::PasteUnavailable)
                    }
                }),
                promised_editable: session.promises_editable(),
                corrected: corrects.then_some(&corrected),
                entered,
                shares_references: session.shares_references(),
                language: self.language,
                editor: editor.map(|request| PickerEditorDelivery {
                    copy: copy_to_clipboard || request.copy,
                }),
                bibliography: session.bibliography(),
                project: session.scope().and_then(|scope| scope.project.as_deref()),
                word_pane: session.word_pane(),
                keep_open: session.keep_open(),
            },
            |saved| match editor {
                Some(request) => session.answers_editor(request),
                None => {
                    session.reference_list_is_current(saved)
                        && session
                            .scope()
                            .is_some_and(|scope| super::scope_is_current(scope, saved, target, site))
                }
            },
            |result: PickerDeliverResult| -> io::Result<DeliveryAck> {
                if let Some(request) = editor {
                    // The request may have ended between checking the ticket and the grant.
                    if !self.editors.waiting(&request.id) {
                        editor_finished = true;
                        return Ok(DeliveryAck::Declined);
                    }
                    editor_finished = true;
                    let accepted = grant(&result)?;
                    if accepted == DeliveryAck::Held {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if copy_to_clipboard {
                        return Ok(accepted);
                    }
                    // The optional clipboard effect ends before the editor receives its citation.
                    let written = (accepted == DeliveryAck::Written)
                        .then(|| self.editors.answer(&request.id, result.text, until))
                        .flatten();
                    editor_has_it = written.is_some();
                    return Ok(if written == Some(true) {
                        DeliveryAck::Written
                    } else {
                        DeliveryAck::Declined
                    });
                }
                pasting = result.plan.action == DeliveryAction::Paste || result.destination_send.is_some();
                // The shell keeps the restart fence until its last native effect.
                let accepted = grant(&result)?;
                if accepted == DeliveryAck::Held && result.word.is_none() && !session.word_pane() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                granted = Some(delivery::Granted {
                    id: delivery.clone(),
                    promised_paste,
                    expected: delivery::Expected::from_grant(&result, accepted),
                    text: result.text.clone(),
                    target_label: result.plan.target_label,
                    language: self.language,
                });
                if (accepted != DeliveryAck::Declined || result.destination_send.is_some()) && remember_citation {
                    citation_text = Some(SystemCitation {
                        text: result.text,
                        html: result.html,
                        rtf: result.rtf,
                    });
                }
                Ok(accepted)
            },
        );
        if let Some(changes) = &self.changes
            && let Ok(delivery::Delivered { ack: Ok(ack), .. }) = &delivered
            && let Ok(Some(outcome)) =
                crate::delivered::Deliveries::beside(&self.settings).lookup(&ibis_core::contract::write::WriteLookup {
                    operation: delivery.clone().into(),
                    session: Some(changes.session().into()),
                })
        {
            changes.delivery(Some(*ack), outcome);
        }
        let for_editor = editor.is_some();
        if editor_finished {
            self.end_editor_delivery();
        }
        if editor_has_it {
            self.session.editor_has_it();
        }
        match delivered {
            Ok(delivered) if for_editor => {
                if delivered.ack? == DeliveryAck::Written {
                    self.session.delivery_closed();
                    Ok(Turned::Reply(Ok(Value::Bool(true))))
                } else {
                    refuse(self, ErrorCode::Cancelled.into())
                }
            }
            Ok(delivery::Delivered {
                ack: copied,
                items,
                owed,
            }) => {
                // A paste granted but never acknowledged may have happened:
                // it is not offered again after a restart.
                if pasting && copied.is_err() {
                    self.session.delivery_closed();
                    self.keep();
                }
                let ack = copied?;
                self.last_delivery = granted;
                if ack != DeliveryAck::Declined {
                    let citation = citation_text.map(|citation| {
                        let bibliography = self
                            .session
                            .bibliography()
                            .filter(|entry| {
                                let text = &entry.content.text;
                                !text.is_empty() && text.len() <= 64 * 1024 && text != &citation.text
                            })
                            .map(|entry| SystemCitation {
                                text: entry.content.text.clone(),
                                html: entry.html.clone(),
                                rtf: entry.rtf.clone(),
                            });
                        (self.session.delivery_draft(), citation, bibliography)
                    });
                    let delivered = Delivered {
                        library: self.citing.clone(),
                        corrected: corrects,
                        items,
                        citation,
                        reference_list,
                        target: self.target.clone(),
                        identity: self.target_identity.clone(),
                        name: self.session.captured_name().map(str::to_owned),
                        document: self.history_document.clone(),
                        owed,
                    };
                    if ack == DeliveryAck::Held {
                        self.pending = Some((
                            Instant::now() + ShellMethod::DeliveryReceipt.deadline().duration(),
                            delivered,
                        ));
                    } else {
                        self.record_delivery(delivered);
                        self.session.delivery_closed();
                        self.keep();
                    }
                } else {
                    // The write failed after its ticket was spent: render again.
                    self.session.forget_preview();
                }
                Ok(Turned::Delivered)
            }
            Err(error) => {
                self.services.problems.note(method, error.problem());
                let error = match error {
                    crate::citations::SessionError::Engine(error) => error,
                    _ => ErrorCode::Cancelled.into(),
                };
                if error.reason == Some(ErrorReason::NotTaken) {
                    self.session.not_taken();
                }
                Ok(Turned::Reply(Err(self.refusal(error))))
            }
        }
    }

    fn record_delivery(&mut self, delivered: Delivered) {
        let Delivered {
            items,
            citation,
            reference_list,
            target,
            identity,
            name,
            document,
            library: _,
            corrected: _,
            owed: _,
        } = delivered;
        let settings = self.settings.clone();
        if citation.is_some() && !items.iter().any(|item| item.library == crate::online::lookup_library()) {
            let context = crate::recents::learning::Context {
                app: target.as_ref(),
                document: document.as_ref().map(|doc| doc.identity.as_str()),
                shelf: &[],
            };
            let _ = crate::recents::learning::record(&settings, context, &items);
            self.session.has_last_citation = self.history().record(
                &settings,
                target.as_ref(),
                document.as_ref(),
                &items,
                citation,
                reference_list,
            );
        }
        if let Some(app) = &target {
            crate::grants::Grants::beside(&settings).remember(app, identity.as_deref(), name.as_deref());
        }
        let _ = self.owner().change(|saved| {
            let surprises = saved.portable.small_surprises();
            let delights = saved.device.delights.get_or_insert_default();
            delights.paste_count = delights.paste_count.saturating_add(1);
            if surprises && matches!(delights.paste_count, 1 | 10 | 100 | 1_000 | 10_000) {
                delights.citation_milestone = Some(delights.paste_count);
            }
            Ok::<_, settings::SettingsError>(())
        });
    }

    /// A citation belongs to the library it was collected in. The one from before waits there with its
    /// pages and order, and `library` starts with its own and an empty search.
    fn switch_citation(&mut self, library: Option<settings::LibrarySetting>) {
        let before = std::mem::replace(&mut self.citing, library);
        self.put_citation_away(before);
        self.session.forget_search();
    }

    /// The citation of `library` waits there, also while an editor asks for one of its own.
    fn put_citation_away(&mut self, library: Option<settings::LibrarySetting>) {
        // One whose library is still being read waits in that opening.
        let citation = match self.loading.as_mut().and_then(|loading| loading.opening.as_mut()) {
            Some(opening) => opening.resume.take(),
            None if self.session.keeps_draft() => self.session.take_resume(true),
            None => None,
        };
        self.citation_waits(library, citation);
    }

    fn citation_waits(&mut self, library: Option<settings::LibrarySetting>, citation: Option<PickerResume>) {
        let Some(resume) = citation.filter(|resume| !resume.citation.is_empty()) else {
            return;
        };
        let since = SystemTime::now() - resume.dismissed_for.unwrap_or_default();
        self.waiting.retain(|(waits_for, ..)| *waits_for != library);
        self.waiting.push((library, resume, since));
    }

    /// The citation collected in `library` is in a document, or may be. Another library can be open by the
    /// time a slow insertion answers, and that one's citation stays.
    fn citation_left(&mut self, library: Option<settings::LibrarySetting>, corrected: bool) {
        if library == self.citing {
            self.session.delivery_closed();
            self.keep();
            return;
        }
        if corrected {
            return;
        }
        self.waiting.retain(|(waits_for, ..)| *waits_for != library);
        if !self.memory_only_draft {
            let _ = self.drafts.save(library.as_ref(), &PickerDraft::default());
        }
    }

    fn waiting_citation(&mut self, library: Option<&settings::LibrarySetting>, fresh: bool) -> Option<PickerResume> {
        let place = self
            .waiting
            .iter()
            .position(|(waits_for, ..)| waits_for.as_ref() == library)?;
        let (_, resume, since) = self.waiting.remove(place);
        let age = since.elapsed().ok().filter(|age| *age < super::DRAFT_KEPT_FOR)?;
        Some(PickerResume {
            citation: resume.citation,
            destination: resume.destination,
            dismissed_for: fresh.then_some(age),
            ..PickerResume::default()
        })
    }

    /// Save the citation when it changed, for an engine that takes over.
    /// Nothing is kept while recent citations are off, and a
    /// file that cannot be written costs only that.
    fn keep(&mut self) {
        if self.memory_only_draft
            || self.loading.is_some()
            || !self.session.keeps_draft()
            || self.session.has_prepared_reference_list()
        {
            return;
        }
        let enabled = self.history().enabled(&self.settings);
        let draft = if enabled {
            self.session.draft()
        } else {
            PickerDraft::default()
        };
        let current = self.saved.as_ref().is_some_and(|(saved, at)| {
            *saved == draft && (draft.is_empty() || at.elapsed() < super::DRAFT_KEPT_FOR / 2)
        });
        if !current {
            // A citation that wasn't written is tried again at the next turn.
            let written = if enabled {
                self.drafts.save(self.citing.as_ref(), &draft)
            } else {
                self.drafts.clear()
            };
            self.saved = written.is_ok().then(|| (draft, Instant::now()));
        }
    }
}

fn decode<M: ShellRow>(params: &Value) -> Result<M::Params, EngineError> {
    serde_json::from_value(params.clone()).map_err(|_| ErrorCode::BadInput.into())
}

fn answer<M: ShellRow>(
    params: &Value,
    handler: impl FnOnce(M::Params) -> Result<M::Result, EngineError>,
) -> Result<Value, EngineError> {
    let reply = handler(decode::<M>(params)?)?;
    serde_json::to_value(reply).map_err(|_| ErrorCode::Internal.into())
}

/// A refusal as a shell receives it, in words of its language.
pub fn refusal(language: Language, error: EngineError) -> ShellError {
    let problem = ibis_core::contract::Problem::from(error);
    ShellError {
        code: error.code,
        reason: error.reason,
        citation_error: error.citation_error,
        text: crate::catalogue::message_in(language, &problem.info.message, crate::catalogue::Audience::App),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{preview::PreviewTarget, request::ItemSelector};
    use ibis_core::contract::preview::PreviewReply;
    use serde_json::json;

    #[test]
    fn the_settings_window_asks_zotero_without_a_library_of_its_own() {
        let server = crate::service::sources::zotero_fixture::Server::new();
        crate::write::serve_zotero(|line, _| {
            assert_eq!(line, "GET /api/", "Settings only asks which Zotero this is");
            (200, 1, json!(null))
        });
        crate::write::allow_in_zotero(false);
        let home = crate::test_support::TestHome::new().unwrap();
        let settings = home.path().join("settings.json");
        std::fs::write(&settings, r#"{"library":{"zotero":"user"}}"#).unwrap();
        let owner = Arc::new(Owner::open(settings.clone()));
        let services = Services {
            engine: &|| Ok(Engine::with_zotero_port(server.port)?.without_file_watches()),
            settings: &|_| owner.clone(),
            histories: &Histories::default(),
            problems: &Problems::default(),
            checks: &Checks::default(),
            wake_changes: Arc::new(|| {}),
            library_changed: Arc::new(|_| {}),
        };
        let mut window = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
        let answer = window.answer(
            ShellMethod::SettingsChange,
            &json!({"operation":"ask-zotero"}),
            Instant::now(),
            |_| unreachable!(),
        );
        assert!(matches!(answer, Ok(Turned::Reply(Ok(_)))));
        assert!(crate::write::allow_in_zotero(true), "Zotero was asked");
    }

    #[test]
    fn open_pdf_uses_the_explicit_picker_publication_without_a_reader_file_argument() {
        let home = crate::test_support::TestHome::new().unwrap();
        let settings = home.path().join("settings.json");
        let owner = Arc::new(Owner::open(settings.clone()));
        let file = home.path().join("picker.bib");
        let pdf = home.path().join("atlas.pdf");
        std::fs::write(&file, "@book{atlas,title={Island Atlas},file={:atlas.pdf:PDF}}").unwrap();
        std::fs::write(&pdf, b"%PDF-1.7\ninvented").unwrap();
        let (send, loaded) = std::sync::mpsc::channel();
        let services = Services {
            engine: &|| Ok(Engine::new()?.without_file_watches()),
            settings: &|_| owner.clone(),
            histories: &Histories::default(),
            problems: &Problems::default(),
            checks: &Checks::default(),
            wake_changes: Arc::new(|| {}),
            library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
        };
        let mut picker = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
        let call = |picker: &mut Connection, method, args| match picker
            .answer(method, &args, Instant::now(), |_| unreachable!())
            .unwrap()
        {
            Turned::Reply(result) => result.unwrap(),
            _ => unreachable!(),
        };
        call(&mut picker, ShellMethod::Open, json!({"language":"en-US","file":file}));
        picker
            .complete_library(loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
            .unwrap();
        let state: PickerState = serde_json::from_value(call(
            &mut picker,
            ShellMethod::Act,
            json!(PickerIntent::Type { query: "Atlas".into() }),
        ))
        .unwrap();
        let item = state.screen.sections[0].rows[0].id.clone();
        picker
            .preview_turn(true, |_, cx| {
                assert!(cx.picker.is_some());
                assert!(
                    cx.library.is_none(),
                    "an attachment must not reload the explicit file as the saved library"
                );
                assert_eq!(cx.links.selection, Some(Selection::file(file)));
                let target = PreviewTarget::Item {
                    item: ItemSelector::Id(item.clone()),
                    attachment: None,
                };
                let (source, _, _) = cx.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
                assert_eq!(source.reference, Some(item));
                assert_eq!(source.path.canonicalize().unwrap(), pdf.canonicalize().unwrap());
                Ok(PreviewReply::Empty {})
            })
            .unwrap();
    }

    /// Libraries in a home of their own, and what every picker opened there shares.
    struct Switching {
        home: crate::test_support::TestHome,
        settings: PathBuf,
        owners: Box<dyn Fn(PathBuf) -> Arc<Owner> + Sync>,
        histories: Histories,
        problems: Problems,
        checks: Checks,
        send: std::sync::mpsc::Sender<LibraryCompletion>,
        loaded: std::sync::mpsc::Receiver<LibraryCompletion>,
    }

    impl Switching {
        fn new() -> Self {
            let home = crate::test_support::TestHome::new().unwrap();
            let settings = home.path().join("settings.json");
            let owner = Arc::new(Owner::open(settings.clone()));
            let (send, loaded) = std::sync::mpsc::channel();
            Self {
                home,
                settings,
                owners: Box::new(move |_| owner.clone()),
                histories: Histories::default(),
                problems: Problems::default(),
                checks: Checks::default(),
                send,
                loaded,
            }
        }

        fn file(&self, name: &str, text: &str) -> String {
            let path = self.home.path().join(name);
            std::fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_owned()
        }

        /// A picker as an app that just started has it.
        fn picker(&self) -> Switcher<'_> {
            let send = self.send.clone();
            let services = Services {
                engine: &|| Ok(Engine::new()?.without_file_watches()),
                settings: &*self.owners,
                histories: &self.histories,
                problems: &self.problems,
                checks: &self.checks,
                wake_changes: Arc::new(|| {}),
                library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
            };
            let picker = Connection::new(services, Access::Private { paste: false }, self.settings.clone()).unwrap();
            Switcher {
                picker,
                loaded: &self.loaded,
            }
        }
    }

    struct Switcher<'a> {
        picker: Connection<'a>,
        loaded: &'a std::sync::mpsc::Receiver<LibraryCompletion>,
    }

    impl Switcher<'_> {
        fn call(&mut self, method: ShellMethod, args: Value) -> Value {
            match self
                .picker
                .answer(method, &args, Instant::now(), |_| unreachable!())
                .unwrap()
            {
                Turned::Reply(result) => result.unwrap(),
                _ => unreachable!(),
            }
        }

        /// As each app opens it, while loading and when read.
        fn open(&mut self, reload: bool) -> (PickerState, PickerOpenResult) {
            self.open_with(json!({"language":"en-US","resume":true,"summoned":!reload,"reload":reload}))
        }

        fn open_with(&mut self, request: Value) -> (PickerState, PickerOpenResult) {
            let reply = self.call(ShellMethod::Open, request);
            let opening: PickerOpenResult = serde_json::from_value(reply.clone()).unwrap();
            let opened = if opening.libraries[0].condition == PickerLibraryCondition::Loading {
                let read = self.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
                self.picker.complete_library(read).unwrap()
            } else {
                serde_json::from_value(reply).unwrap()
            };
            (opening.state, opened)
        }

        fn act(&mut self, intent: PickerIntent) -> PickerState {
            serde_json::from_value(self.call(ShellMethod::Act, json!(intent))).unwrap()
        }

        fn choose(&mut self, file: &str) {
            let request = ibis_core::contract::settings::SettingsChangeRequest::ChooseFile { file: file.to_owned() };
            self.call(ShellMethod::SettingsChange, json!(request));
        }
    }

    fn cited(state: &PickerState) -> Vec<(String, Option<String>)> {
        let added = state.citation.iter().filter(|entry| entry.added);
        added
            .map(|entry| (entry.row.title.clone(), entry.note.clone()))
            .collect()
    }

    #[test]
    fn a_citation_waits_in_the_library_it_was_collected_in() {
        for recent_citations in [true, false] {
            let rig = Switching::new();
            let harbour = "@book{atlas,title={Island Atlas},author={Vale, Ann}}\n@book{tide,title={Tide Tables},author={Moss, Cy}}";
            let first = rig.file("harbour.bib", harbour);
            let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
            let saved = json!({"library":{"bibtex":first},"recent_citations":recent_citations});
            std::fs::write(&rig.settings, saved.to_string()).unwrap();
            let mut picker = rig.picker();
            picker.open(false);
            let mut collect = |query: &str| {
                picker.act(PickerIntent::Type { query: query.into() });
                picker.act(PickerIntent::Add)
            };
            collect("moss 12");
            let item = collect("vale 17").citation[1].row.id.clone();
            let kept = cited(&picker.act(PickerIntent::Reorder {
                item,
                occurrence: None,
                step: -1,
            }));
            assert_eq!(kept.len(), 2);
            assert_eq!(kept[0], ("Island Atlas".into(), Some("p. 17".into())));

            // Another library starts with a citation of its own, and Undo comes back to this one.
            picker.choose(&second);
            assert_eq!(cited(&picker.open(true).1.state), []);
            picker.act(PickerIntent::Undo);
            let back = picker.open(false).1.state;
            assert_eq!(cited(&back), kept);
            assert!(back.keep_order);

            // So does choosing it, and neither citation writes over the other.
            picker.choose(&second);
            picker.open(true);
            picker.act(PickerIntent::Type { query: "fen 13".into() });
            let other = cited(&picker.act(PickerIntent::Add));
            assert_eq!(other.len(), 1);
            picker.choose(&first);
            assert_eq!(cited(&picker.open(true).1.state), kept);

            // A library that cannot be read for a while empties nothing.
            let named = json!({"file":first,"language":"en-US","resume":true,"summoned":true});
            std::fs::remove_file(&first).unwrap();
            picker.choose(&second);
            picker.open(true);
            for _ in 0..2 {
                let missing = picker.open_with(named.clone()).1;
                assert!(missing.libraries[0].condition == PickerLibraryCondition::Missing);
                assert_eq!(cited(&missing.state), []);
            }
            rig.file("harbour.bib", harbour);
            picker.choose(&first);
            assert_eq!(cited(&picker.open(true).1.state), kept);

            // An engine that starts anew finds both.
            if recent_citations {
                drop(picker);
                picker = rig.picker();
                assert_eq!(cited(&picker.open(false).1.state), kept);
            }
            picker.choose(&second);
            assert_eq!(cited(&picker.open(true).1.state), other);

            // Start Over is for the open library alone.
            picker.act(PickerIntent::StartOver);
            picker.choose(&first);
            assert_eq!(cited(&picker.open(true).1.state), kept);
            picker.choose(&second);
            assert_eq!(cited(&picker.open(true).1.state), []);
        }
    }

    /// A citation as a Writer document holds it, of these addresses and details.
    fn held(items: &Value) -> crate::libreoffice::Asked {
        let json =
            json!({"citationID":"invented1", "properties":{"noteIndex":0}, "citationItems":items, "ibisManaged":true});
        crate::libreoffice::Asked {
            document: "invented document".into(),
            id: "b1".into(),
            code: format!("ZOTERO_ITEM CSL_CITATION {json} RNDinvented1"),
            style: Some("apa".into()),
        }
    }

    impl Switcher<'_> {
        fn edit(&mut self, asked: &crate::libreoffice::Asked) -> PickerState {
            let request = json!({"language":"en-US","resume":true,"summoned":true});
            let request = serde_json::from_value(request).unwrap();
            let opening = self.picker.open_on(request, Some(asked.clone())).unwrap();
            if opening.libraries[0].condition == PickerLibraryCondition::Loading {
                let read = self.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
                return self.picker.complete_library(read).unwrap().state;
            }
            opening.state
        }

        /// What Return sends to the document.
        fn answer_to(&self) -> Vec<crate::CorrectedCite> {
            let session = &self.picker.session;
            let new = |entry: &PickerEntry| PickerWordReference {
                identity: entry.row.title.clone(),
                item_data: "{}".into(),
                ..serde_json::from_value(json!({"identity":"", "item_data":""})).unwrap()
            };
            let new = session.pending().iter().map(new).collect();
            session.corrected(new).unwrap().cites
        }
    }

    const HARBOUR: &str = "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2020}}\n@book{tide,title={Tide Tables},author={Moss, Cy},year={2021}}";

    /// The address and details a new citation of this reference has.
    fn cited_as(picker: &mut Switcher<'_>, query: &str) -> (String, Value) {
        let found = picker.act(PickerIntent::Type { query: query.into() });
        let item = found.screen.sections[0].rows[0].id.clone();
        let snapshot = picker.picker.engine.snapshot().unwrap();
        let record = snapshot.get(&item).unwrap().object.as_record().unwrap().clone();
        picker.act(PickerIntent::Type { query: String::new() });
        let (address, data) = crate::library::identity::field_record(&record).unwrap();
        (address, data.into())
    }

    fn titles(state: &PickerState) -> Vec<String> {
        cited(state).into_iter().map(|(title, _)| title).collect()
    }

    #[test]
    fn a_citation_of_the_document_is_shown_as_the_document_holds_it() {
        use crate::CorrectedCite::Kept;
        let rig = Switching::new();
        let harbour = rig.file("harbour.bib", HARBOUR);
        std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let (atlas, atlas_data) = cited_as(&mut picker, "atlas");
        let (tide, _) = cited_as(&mut picker, "tide");
        picker.act(PickerIntent::Type {
            query: "moss 12".into(),
        });
        let own = cited(&picker.act(PickerIntent::Add));
        picker.act(PickerIntent::Dismiss);

        let lost = json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen","given":"Bo"}],"issued":{"date-parts":[[1999]]}});
        let other = json!({"type":"book","title":"Another Work Entirely","author":[{"family":"Reed","given":"Di"}],"issued":{"date-parts":[[1987]]}});
        let asked = held(&json!([
            {"uris":[atlas], "itemData":atlas_data, "locator":"17", "label":"page", "prefix":"see "},
            {"uris":["http://zotero.org/users/local/invented/items/GONE2345"], "itemData":lost},
            // Its address now belongs to Tide Tables.
            {"uris":[tide], "itemData":other},
        ]));
        let shown = picker.edit(&asked);
        let whole = ["Island Atlas", "Lost Lanterns", "Another Work Entirely"];
        assert_eq!(titles(&shown), whole);
        assert_eq!(shown.citation[0].details.locator.as_ref().unwrap().value, "17");
        assert_eq!(shown.citation[0].details.prefix.as_deref(), Some("see "));
        let preview = shown.screen.preview.clone().unwrap().text;
        for part in ["see Vale", "17", "Fen", "1999", "Reed", "1987"] {
            assert!(preview.contains(part), "{part}: {preview}");
        }
        assert!(!preview.contains("Moss"), "{preview}");
        assert_eq!(shown.format.as_deref(), Some("apa"));
        // Return without a change changes nothing: each is the document's own, by its place.
        let unchanged = |cites: Vec<crate::CorrectedCite>| {
            assert_eq!(cites.len(), 3);
            for (place, cite) in cites.into_iter().enumerate() {
                assert!(matches!(cite, Kept { index, was, now } if index == place && was == now));
            }
        };
        unchanged(picker.answer_to());
        // What only the document has shows no key of Ibis's own, and can't be cited once more.
        assert!(shown.citation[0].row.citation_key.is_some());
        assert_eq!(shown.citation[1].row.citation_key, None);
        let occurrence = shown.citation[1].edit_target.occurrence.unwrap();
        let again = picker.act(PickerIntent::Repeat { occurrence });
        assert_eq!(titles(&again), whole);
        assert!(
            again
                .screen
                .notice
                .unwrap()
                .text
                .starts_with("Your library doesn’t have")
        );

        // The library is read again meanwhile, and has lost another one.
        rig.file(
            "harbour.bib",
            "@book{tide,title={Tide Tables},author={Moss, Cy},year={2021}}",
        );
        let read = picker.open(true).1.state;
        assert_eq!(titles(&read), whole);
        assert_eq!(read.screen.preview.unwrap().text, preview);
        unchanged(picker.answer_to());

        // Esc drops it, and the citation collected before is back.
        picker.act(PickerIntent::Dismiss);
        assert_eq!(cited(&picker.open(false).1.state), own);
        assert!(!picker.picker.session.corrects());
        // It is never kept for a later start.
        drop(picker);
        assert_eq!(cited(&rig.picker().open(false).1.state), own);
    }

    #[test]
    fn return_sends_a_changed_citation_whole() {
        use crate::CorrectedCite::{Kept, New};
        let rig = Switching::new();
        let harbour = rig.file("harbour.bib", HARBOUR);
        std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let (atlas, atlas_data) = cited_as(&mut picker, "atlas");
        let lost = json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen","given":"Bo"}]});
        let asked = held(&json!([
            {"uris":["urn:ibis:gone"], "itemData":lost, "suppress-author":true},
            {"uris":[atlas], "itemData":atlas_data},
        ]));
        let shown = picker.edit(&asked);
        assert_eq!(
            shown.citation[0].details.form,
            Some(ibis_core::contract::CitationForm::YearOnly)
        );
        let details = PickerDetails {
            suffix: Some(" and after".into()),
            ..PickerDetails::default()
        };
        picker.act(PickerIntent::Details {
            target: shown.citation[0].edit_target.clone(),
            details: details.clone(),
            keep_search: None,
        });
        picker.act(PickerIntent::Remove {
            item: shown.citation[1].row.id.clone(),
            occurrence: None,
        });
        picker.act(PickerIntent::Type {
            query: "moss 12".into(),
        });
        let state = picker.act(PickerIntent::Add);
        assert_eq!(titles(&state), ["Lost Lanterns", "Tide Tables"]);
        assert_eq!(
            state.forms,
            [
                ibis_core::contract::CitationForm::Normal,
                ibis_core::contract::CitationForm::YearOnly
            ]
        );
        let [Kept { index: 0, was, now }, New(new)] = &picker.answer_to()[..] else {
            panic!("the citation is not sent whole");
        };
        assert_eq!(was.form, Some(ibis_core::contract::CitationForm::YearOnly));
        assert_eq!(*now, details);
        assert_eq!(new.identity, "Tide Tables");
        // The next citation the document asks for takes the place of this one.
        let next = held(&json!([{"uris":[atlas], "itemData":atlas_data}]));
        assert_eq!(titles(&picker.edit(&next)), ["Island Atlas"]);
    }

    #[test]
    fn a_reference_cited_twice_keeps_what_the_document_has_of_each() {
        use crate::CorrectedCite::Kept;
        let rig = Switching::new();
        let harbour = rig.file("harbour.bib", HARBOUR);
        std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let (atlas, data) = cited_as(&mut picker, "atlas");
        let twice = json!([{"uris":[atlas], "itemData":data}, {"uris":[atlas], "itemData":data, "locator":"17"}]);
        let shown = picker.edit(&held(&twice));
        assert_eq!(titles(&shown), ["Island Atlas", "Island Atlas"]);
        picker.act(PickerIntent::Remove {
            item: shown.citation[0].row.id.clone(),
            occurrence: shown.citation[0].edit_target.occurrence,
        });
        let second =
            |cites: Vec<crate::CorrectedCite>| matches!(&cites[..], [Kept { index: 1, was, now }] if was == now);
        assert!(second(picker.answer_to()));
        // Also after the library was read again.
        let read = picker.open(true).1.state;
        assert_eq!(titles(&read), ["Island Atlas"]);
        assert!(second(picker.answer_to()));
        // Cited again it takes the free place, and a third time it is a new one.
        for _ in 0..2 {
            let occurrence = read.citation[0].edit_target.occurrence.unwrap();
            picker.act(PickerIntent::Repeat { occurrence });
        }
        let cites = picker.answer_to();
        let places = cites.iter().map(|cite| match cite {
            Kept { index, .. } => Some(*index),
            crate::CorrectedCite::New(_) => None,
        });
        assert_eq!(places.collect::<Vec<_>>(), [Some(1), Some(0), None]);
    }

    #[test]
    fn a_citation_being_changed_stays_so_until_it_is_sent_or_left() {
        let rig = Switching::new();
        let harbour = rig.file("harbour.bib", HARBOUR);
        let river = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
        std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let (atlas, data) = cited_as(&mut picker, "atlas");
        picker.act(PickerIntent::Type {
            query: "moss 12".into(),
        });
        let own = cited(&picker.act(PickerIntent::Add));
        picker.act(PickerIntent::Dismiss);
        let mut asked = held(&json!([{"uris":[atlas], "itemData":data}]));
        asked.code = asked
            .code
            .replace("\"noteIndex\":0", "\"noteIndex\":0,\"unsorted\":true");
        asked.style = Some("nature".into());

        // Start Over empties it, and it is still the document's, in the document's style.
        assert!(titles(&picker.edit(&asked)) == ["Island Atlas"] && picker.picker.session.keeps_order());
        let empty = picker.act(PickerIntent::StartOver);
        assert_eq!(titles(&empty), [""; 0]);
        assert!(picker.picker.session.corrects());
        assert_eq!(empty.format.as_deref(), Some("nature"));
        let back = picker.act(PickerIntent::Undo);
        assert_eq!(titles(&back), ["Island Atlas"]);
        assert!(picker.picker.session.keeps_order());
        assert_eq!(picker.answer_to().len(), 1);

        // The library is switched while it is being read again.
        let reload = json!({"language":"en-US","resume":true,"summoned":false,"reload":true});
        picker.call(ShellMethod::Open, reload.clone());
        picker.choose(&river);
        picker.call(ShellMethod::Open, reload);
        while picker.picker.loading.is_some() {
            let read = picker.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            picker.picker.complete_library(read);
        }
        picker.act(PickerIntent::Dismiss);
        picker.choose(&harbour);
        picker.open(true);
        picker.act(PickerIntent::Dismiss);
        assert_eq!(cited(&picker.open(false).1.state), own);
        assert!(!picker.picker.session.corrects());
        drop(picker);
        assert_eq!(cited(&rig.picker().open(false).1.state), own);

        // With another app in front, the picker Writer asked for never opened.
        let mut picker = rig.picker();
        let request = |app: &str| {
            serde_json::from_value(json!({"language":"en-US","resume":true,"summoned":true,"app":app})).unwrap()
        };
        let (word, writer) = if cfg!(target_os = "macos") {
            ("com.apple.textedit", "org.libreoffice.script")
        } else if cfg!(windows) {
            ("outlook.exe", "soffice.bin")
        } else {
            ("thunderbird", "soffice.bin")
        };
        for (app, corrects) in [(word, false), (writer, true)] {
            picker.picker.open_on(request(app), Some(asked.clone())).unwrap();
            if picker.picker.loading.is_some() {
                let read = picker.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
                picker.picker.complete_library(read).unwrap();
            }
            assert_eq!(picker.picker.session.corrects(), corrects, "{app}");
        }
    }

    #[test]
    fn a_press_in_another_app_right_after_a_library_change_finds_its_citation() {
        let rig = Switching::new();
        let first = rig.file("harbour.bib", "@book{atlas,title={Island Atlas},author={Vale, Ann}}");
        let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
        std::fs::write(&rig.settings, json!({"library":{"bibtex":first}}).to_string()).unwrap();
        let mut picker = rig.picker();
        let mut pressed = 0;
        let mut press = || {
            pressed += 1;
            json!({"language":"en-US","resume":true,"summoned":true,"app":format!("invented-{pressed}.exe")})
        };
        picker.open(false);
        picker.act(PickerIntent::Type {
            query: "vale 17".into(),
        });
        let harbour = cited(&picker.act(PickerIntent::Add));
        assert_eq!(harbour.len(), 1);

        // Pressed before the picker has opened the chosen library.
        picker.choose(&second);
        picker.act(PickerIntent::Dismiss);
        assert_eq!(cited(&picker.open_with(press()).1.state), []);
        picker.act(PickerIntent::Type { query: "fen 13".into() });
        let river = cited(&picker.act(PickerIntent::Add));
        assert_eq!(river.len(), 1);

        // Pressed while that library is still being read.
        picker.choose(&first);
        picker.call(
            ShellMethod::Open,
            json!({"language":"en-US","resume":true,"summoned":false,"reload":true}),
        );
        picker.act(PickerIntent::Dismiss);
        assert_eq!(cited(&picker.open_with(press()).1.state), harbour);

        // Pressed right after Undo, before the picker is back in the library.
        picker.choose(&second);
        picker.open(true);
        picker.act(PickerIntent::Undo);
        picker.act(PickerIntent::Dismiss);
        assert_eq!(cited(&picker.open_with(press()).1.state), harbour);
        picker.choose(&second);
        assert_eq!(cited(&picker.open_with(press()).1.state), river);
    }

    #[test]
    fn a_library_switch_is_undone_by_the_picker_notice_that_says_it() {
        let rig = Switching::new();
        let first = rig.file("harbour.bib", "@book{atlas,title={Island Atlas},author={Vale, Ann}}");
        let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
        let empty = rig.file("empty.bib", "");
        std::fs::write(&rig.settings, json!({"library":{"bibtex":first}}).to_string()).unwrap();
        let mut picker = rig.picker();
        let undoes = |state: &PickerState| {
            let notice = state.screen.notice.as_ref().expect("the switch is not said");
            assert_eq!(notice.text, "Library switched.");
            assert_eq!(notice.action_label.as_deref(), Some("Undo"));
            assert_eq!(notice.command, Some(PickerActionId::Undo));
            assert!(notice.remaining_ms.is_some_and(|left| left <= 6_000));
            assert!(state.can_undo);
        };
        let reopens = |state: &PickerState| assert_eq!(state.effect, Some(PickerEffect::ReopenLibrary {}));
        let settled = |state: &PickerState| {
            assert!(!state.can_undo);
            let notice = state.screen.notice.as_ref();
            assert!(notice.is_none_or(|notice| notice.kind != PickerNoticeKind::Undo));
        };
        settled(&picker.open(false).1.state);

        // An empty library: the picker offers to open it, and Undo beside that, also when summoned again.
        // The search from before stays with the library it was made in.
        picker.act(PickerIntent::Type { query: "atlas".into() });
        picker.choose(&empty);
        for reload in [true, false] {
            let (opening, opened) = picker.open(reload);
            undoes(&opening);
            undoes(&opened.state);
            let screen = opened.state.screen.empty.expect("an empty library says so");
            assert_eq!(screen.primary.unwrap().id, PickerActionId::AddReference);
        }
        let undone = picker.act(PickerIntent::Undo);
        reopens(&undone);
        settled(&undone);
        let (_, back) = picker.open(false);
        assert_eq!(back.libraries[0].file.as_deref(), Some(first.as_str()));
        settled(&back.state);

        // The newest change is the one Undo takes back, so the citation's own Undo never competes.
        picker.choose(&second);
        undoes(&picker.open(false).1.state);
        // Undone in the middle of a search, the library from before starts with an empty one.
        picker.act(PickerIntent::Type { query: "delta".into() });
        reopens(&picker.act(PickerIntent::Undo));
        let (_, back) = picker.open(false);
        assert_eq!(back.libraries[0].file.as_deref(), Some(first.as_str()));
        assert_eq!(back.state.query, "");
        picker.choose(&second);
        picker.open(false);
        picker.act(PickerIntent::Type { query: "delta".into() });
        let added = picker.act(PickerIntent::Add);
        assert!(added.screen.notice.is_none() && added.can_undo);
        let removed = picker.act(PickerIntent::Undo);
        assert!(removed.effect.is_none() && removed.citation.iter().all(|entry| !entry.added));
        assert_eq!(picker.open(true).1.libraries[0].file.as_deref(), Some(second.as_str()));

        // The command in the palette is the same Undo.
        picker.act(PickerIntent::Type { query: ">undo".into() });
        let press = json!({"intent":"enter","run_action":true});
        let ran: PickerState = serde_json::from_value(picker.call(ShellMethod::Act, press)).unwrap();
        reopens(&ran);
        assert_eq!(picker.open(false).1.libraries[0].file.as_deref(), Some(first.as_str()));
    }
}

//! One native shell's picker connection: the engine answers each turn of the
//! shell method table. The transport frames requests and replies, holds the
//! delivery fence and bounds the acknowledgement; it knows nothing of turns.
use super::editors::{Attached, Editors};
use super::{Drafts, PickerDraft, PickerPractice, PickerSession};
use crate::citations::SessionId;
use crate::diagnostics::{self, Problems};
use crate::method::{ShellMethod, ShellRow, shell_methods};
use crate::recents::{List, SessionReferences};
use crate::settings::{self, Owner};
use crate::{Cancellation, Engine, PreparedFileReload, PreparedZoteroReload};
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::picker::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ItemRef, Language};
use ibis_core::destination::AppId;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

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
    /// The one library check that may run in this process at a time.
    pub checks: &'a Checks,
}

/// Whether a picker opening's library check is running in this process, and
/// when one last read a whole Zotero library again.
#[derive(Default)]
pub struct Checks {
    running: Arc<AtomicBool>,
    full: Arc<Mutex<Option<Instant>>>,
}

/// A check reads a whole Zotero library again at most this often, as a
/// closed Zotero's copy costs a full read every time.
const FULL_CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(120);

/// Whether a whole read that could not start now should be tried again.
#[derive(PartialEq, Eq)]
enum Retry {
    No,
    Later,
}

/// Park what a check found, unless it was cancelled: checked under the slot's
/// lock, so a connection that cancels and then empties the slot never sees a
/// stale read land after it. A whole read waiting holds every change.
fn park(found: &Mutex<Option<Found>>, stop: &Cancellation, read: Option<Found>) {
    let mut found = found.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(read) = read
        && !stop.is_cancelled()
        && !matches!(*found, Some(Found::Whole(_)))
    {
        *found = Some(read);
    }
}

/// A check's read, run on its own thread.
type Check = dyn FnOnce(&Cancellation) -> Option<Found> + Send;

/// What a check found, waiting for the connection to take it up between
/// turns, so the rows a turn acts on are the rows the shell last showed.
enum Found {
    /// What Zotero reports changed, for the connection's own engine.
    Changes(PreparedZoteroReload),
    /// A file read again.
    File(PreparedFileReload),
    /// Zotero must be read whole again (it restarted, or sharing came back).
    StartsOver,
    /// A whole Zotero library read again on an engine of its own, for an
    /// opening with no citation in progress.
    Whole(Engine),
}

/// Who answers a connection, and whether its delivery may paste.
pub enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { paste: bool },
    /// The warm daemon. A delivery turn holds `turn`, so a drain waits for
    /// the shell's acknowledgement. A delivery may paste only when `unfenced`
    /// is given and says the shell holds the delivery fence; with no fence
    /// the connection copies only. Only the daemon serves editors.
    Warm {
        turn: &'a Mutex<()>,
        draining: &'a AtomicBool,
        unfenced: Option<&'a (dyn Fn() -> io::Result<bool> + Sync)>,
        editors: &'a OnceLock<Arc<Editors>>,
    },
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

/// The recent citations of one settings profile.
struct History {
    refs: SessionReferences,
    enabled: Mutex<bool>,
}

impl History {
    fn open(path: &Path) -> Self {
        let enabled = Self::wanted(path);
        let refs = SessionReferences::default();
        *refs.lock() = List::open(path.with_file_name("recents.json"), enabled);
        if !enabled {
            let _ = crate::recents::clear_disabled(path);
        }
        Self {
            refs,
            enabled: Mutex::new(enabled),
        }
    }

    fn wanted(path: &Path) -> bool {
        settings::load(path)
            .cites()
            .is_ok_and(|settings| settings.portable.recent_citations())
    }

    fn enabled(&self, path: &Path) -> bool {
        let Ok(mut previous) = self.enabled.lock() else {
            return false;
        };
        let enabled = Self::wanted(path);
        if *previous != enabled {
            let _ = self.refs.set_enabled(enabled);
            *previous = enabled;
        }
        enabled
    }

    fn recent(&self, path: &Path, app: Option<&AppId>) -> Vec<ItemRef> {
        if self.enabled(path) {
            self.refs.lock().ids(app.map(AppId::normalized).as_deref()).to_vec()
        } else {
            Vec::new()
        }
    }

    /// Saved before the delivery turn ends, so an engine that exits next,
    /// drained or closed, keeps what was copied.
    fn record(&self, path: &Path, app: Option<&AppId>, items: &[ItemRef]) {
        if self.enabled(path) {
            let epoch = self.refs.lock().epoch();
            self.refs.record(&epoch, app.map(AppId::normalized).as_deref(), items);
            let _ = self.refs.flush();
        }
    }
}

/// One shell's picker session and the settings profile it reads.
pub struct Connection<'a> {
    services: Services<'a>,
    access: Access<'a>,
    settings: PathBuf,
    engine: Engine,
    source: Option<settings::LibrarySetting>,
    /// For Settings: the last library read apart from the one open here, as
    /// a reference count or the reason the read failed. A failed open or a
    /// replacement Settings validated sets it; a successful open clears it.
    checked: Option<(settings::LibrarySetting, Result<usize, Option<ErrorReason>>)>,
    target: Option<AppId>,
    target_identity: Option<String>,
    site: Option<AppId>,
    session: PickerSession,
    practice: Option<PickerPractice>,
    paste_at_opening: bool,
    /// The language the shell last opened in, for the words of a refusal.
    language: Language,
    drafts: Drafts,
    /// The citation last saved to `picker-draft.json`, and when, so typing
    /// alone writes nothing until the saved copy nears its expiry. None
    /// writes at the next turn.
    saved: Option<(PickerDraft, Instant)>,
    /// The check an opening started on the open library, still running or done.
    check: Option<(Cancellation, JoinHandle<()>)>,
    /// An opening whose check waits for another connection's to end.
    owed: bool,
    /// What the last check found, not yet taken up.
    found: Arc<Mutex<Option<Found>>>,
    /// The editor request this opening answers.
    editor: Option<u64>,
    /// This connection waits for editor requests: the endpoint may listen.
    waiting: Option<Attached>,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        self.stop_check();
        // A closed picker answers nobody: its editor hears that it was cancelled.
        self.leave_editor();
    }
}

impl<'a> Connection<'a> {
    /// A connection reading that settings file, with its drafts and recent
    /// citations beside it.
    pub fn new(services: Services<'a>, access: Access<'a>, settings: PathBuf) -> Result<Self, EngineError> {
        Ok(Self {
            engine: (services.engine)()?,
            services,
            access,
            drafts: Drafts::beside(&settings),
            settings,
            source: None,
            checked: None,
            target: None,
            target_identity: None,
            site: None,
            session: PickerSession::default(),
            practice: None,
            paste_at_opening: false,
            language: Language::default(),
            saved: None,
            check: None,
            owed: false,
            found: Arc::default(),
            editor: None,
            waiting: None,
        })
    }

    /// A refusal as the shell receives it, in words of the picker's language.
    pub fn refusal(&self, error: EngineError) -> ShellError {
        let problem = ibis_core::contract::Problem::from(error);
        ShellError {
            code: error.code,
            reason: error.reason,
            citation_error: error.citation_error,
            text: crate::catalogue::message_in(self.language, &problem.info.message, crate::catalogue::Audience::App),
        }
    }

    /// Wait for the library check the last opening started, so the next
    /// search or opening can take up what it found.
    pub fn finish_check(&mut self) {
        if let Some((_, check)) = self.check.take() {
            let _ = check.join();
        }
    }

    /// Cancel the running check without waiting: a stalled source may hold
    /// it, and once cancelled it can no longer publish.
    fn stop_check(&mut self) {
        if let Some((cancel, _)) = self.check.take() {
            cancel.cancel();
        }
    }

    /// Check the open library for changes beside the opening, so a slow or
    /// refusing source never delays or empties the picker: Zotero always, a
    /// file only when it cannot be watched or failed to read. The check only
    /// reads; the connection takes up what it found at the next search or
    /// opening. A Zotero read that would start over (Zotero closed, refusing,
    /// replaced or older than 10) stops before it begins, so copies stay
    /// ready, and reads the whole library on an engine of its own instead.
    fn start_check(&mut self, source: &settings::LibrarySetting) {
        if matches!(
            *self.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
            Some(Found::Whole(_))
        ) {
            // A whole read waits to be taken up: it holds every change.
            self.owed = false;
            return;
        }
        let running = self.services.checks.running.clone();
        if running.swap(true, Ordering::AcqRel) {
            // Another connection's check holds the one slot: run at a later turn.
            self.owed = true;
            return;
        }
        self.owed = false;
        self.check = None;
        let engine = self.engine.clone();
        let found = self.found.clone();
        let check: Box<Check> = match source {
            settings::LibrarySetting::Zotero(libraries) => {
                let libraries = libraries.libraries().to_vec();
                Box::new(move |cancel| {
                    let starts_over = std::cell::Cell::new(false);
                    let refuse = |_: &mut dyn FnMut() -> Result<(), EngineError>| {
                        starts_over.set(true);
                        Err(ErrorCode::Cancelled.into())
                    };
                    match engine.prepare_zotero_reload_guarded(false, Some(&libraries), None, cancel, refuse) {
                        Ok(read) => Some(Found::Changes(read)),
                        Err(_) if starts_over.get() => Some(Found::StartsOver),
                        Err(_) => None,
                    }
                })
            }
            settings::LibrarySetting::Bibtex(path) => {
                let unwatched = engine.libraries().is_ok_and(|info| {
                    info.libraries
                        .iter()
                        .any(|info| info.watch_warning.is_some() || info.refresh_error.is_some())
                });
                if !unwatched {
                    running.store(false, Ordering::Release);
                    return;
                }
                let path = path.clone();
                Box::new(move |cancel| engine.prepare_file_reload(&path, cancel).ok().map(Found::File))
            }
        };
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let done = running.clone();
        let spawned = std::thread::Builder::new()
            .name("ibis-picker-check".into())
            .spawn(move || {
                park(&found, &stop, check(&stop));
                done.store(false, Ordering::Release);
            });
        match spawned {
            Ok(thread) => self.check = Some((cancel, thread)),
            Err(_) => running.store(false, Ordering::Release),
        }
    }

    /// Read the whole Zotero library again on an engine of its own, beside
    /// the picker, at most once every [`FULL_CHECK_EVERY`] in this process.
    fn start_whole(&mut self) -> Retry {
        let Some(settings::LibrarySetting::Zotero(libraries)) = &self.source else {
            return Retry::No;
        };
        let running = self.services.checks.running.clone();
        if running.swap(true, Ordering::AcqRel) {
            // Another picker's check holds the one slot: try at a later turn.
            return Retry::Later;
        }
        let checks = self.services.checks;
        let mut last = checks.full.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < FULL_CHECK_EVERY) {
            running.store(false, Ordering::Release);
            return Retry::No;
        }
        let Ok(spare) = (self.services.engine)() else {
            running.store(false, Ordering::Release);
            return Retry::No;
        };
        let libraries = libraries.libraries().to_vec();
        let found = self.found.clone();
        let cancel = Cancellation::default();
        let stop = cancel.clone();
        let done = running.clone();
        let spawned = std::thread::Builder::new()
            .name("ibis-picker-check".into())
            .spawn(move || {
                let read = spare
                    .prepare_zotero_reload(true, Some(&libraries), None, &stop)
                    .and_then(|read| spare.accept_zotero_reload(read));
                park(&found, &stop, read.ok().map(|()| Found::Whole(spare)));
                done.store(false, Ordering::Release);
            });
        match spawned {
            Ok(thread) => {
                *last = Some(Instant::now());
                self.check = Some((cancel, thread));
            }
            Err(_) => running.store(false, Ordering::Release),
        }
        Retry::No
    }

    /// Take up what the last check found, when it has ended. A whole library
    /// read again replaces the engine only when `whole` says nothing was
    /// made from the current one. Whether anything changed.
    fn take_found(&mut self, whole: bool) -> bool {
        if self.check.as_ref().is_some_and(|(_, thread)| !thread.is_finished()) {
            return false;
        }
        let mut found = self.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match found.take() {
            // A read the engine has moved past since is refused, and dropped.
            Some(Found::Changes(read)) => self.engine.accept_zotero_reload(read).is_ok(),
            Some(Found::File(read)) => self.engine.accept_file_reload(read).is_ok(),
            Some(Found::Whole(engine)) if whole => {
                self.engine = engine;
                true
            }
            Some(Found::StartsOver) => {
                drop(found);
                if self.start_whole() == Retry::Later {
                    self.found
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get_or_insert(Found::StartsOver);
                }
                false
            }
            waiting => {
                *found = waiting;
                false
            }
        }
    }

    /// Answer one turn. A held delivery calls `grant` with its grant, which
    /// sends it and returns the shell's word that its native write ended.
    pub fn answer(
        &mut self,
        method: ShellMethod,
        params: &Value,
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<bool>,
    ) -> io::Result<Turned> {
        // Practice holds the session apart from any library until an opening.
        if self.practice.is_some()
            && !matches!(
                method,
                ShellMethod::Open | ShellMethod::PracticeOpen | ShellMethod::Practice
            )
        {
            return Ok(Turned::Reply(Err(self.refusal(ErrorCode::Usage.into()))));
        }
        if self.owed
            && method != ShellMethod::Open
            && let Some(source) = self.source.clone()
        {
            self.start_check(&source);
        }
        // A refusal is kept for diagnostics once, where it is made.
        let mut noted = false;
        let result = match method {
            ShellMethod::CapturePolicy => answer::<shell_methods::CapturePolicy>(params, |request| {
                super::capture_policy(&request, &self.settings)
            }),
            ShellMethod::Open => answer::<shell_methods::Open>(params, |request| self.open(request)),
            ShellMethod::PracticeOpen => {
                answer::<shell_methods::PracticeOpen>(params, |request| self.open_practice(request))
            }
            ShellMethod::EditorWait => answer::<shell_methods::EditorWait>(params, |request| {
                let editors = self.editors().ok_or(ErrorCode::Usage)?;
                if self.waiting.is_none() {
                    self.waiting = Some(editors.attach());
                }
                Ok(editors.wait(request.after))
            }),
            ShellMethod::Practice => answer::<shell_methods::Practice>(params, |request| {
                self.practice.as_mut().ok_or(ErrorCode::BadInput)?.act(request)
            }),
            ShellMethod::Act => answer::<shell_methods::Act>(params, |intent| self.act(intent)),
            ShellMethod::Format => answer::<shell_methods::Format>(params, |_| self.read_format()),
            ShellMethod::ChangeFormat => {
                answer::<shell_methods::ChangeFormat>(params, |request| self.change_format(request))
            }
            ShellMethod::Forms => answer::<shell_methods::Forms>(params, |request| {
                super::forms(&self.engine, request, Cancellation::default()).map_err(|error| {
                    self.services.problems.note(method.as_str(), error.problem());
                    noted = true;
                    ErrorCode::Cancelled.into()
                })
            }),
            ShellMethod::SettingsRead => answer::<shell_methods::SettingsRead>(params, |request| {
                let mut saved = settings::native::read_settings(request, &self.owner(), self.opened().as_ref())?;
                if let Some(editors) = self.editors() {
                    saved.editor_endpoint = editors.status(saved.editor_endpoint);
                }
                Ok(saved)
            }),
            ShellMethod::SettingsChange => answer::<shell_methods::SettingsChange>(params, |request| {
                let engine = self.services.engine;
                let mut checked = None;
                let mut saved = {
                    let opened = self.opened();
                    settings::native::change_settings(request, &self.owner(), opened.as_ref(), |library| {
                        // Validate a replacement off to the side so the current picker ticket stays usable.
                        let engine = engine()?;
                        super::open_library(&engine, library, false, &Cancellation::default())?;
                        let (snapshot, _) = engine.health()?;
                        let references = crate::health::counts(&snapshot).values().sum();
                        checked = Some((library.clone(), Ok(references)));
                        Ok(references)
                    })?
                };
                if checked.is_some() {
                    self.checked = checked;
                }
                // A changed key, size or row detail reaches the open picker's next reply.
                // A changed format does not: the shown preview stops delivering, as for any
                // format chosen in Settings while the picker is open.
                if let Ok(settings) = self.owner().read().cites() {
                    self.session
                        .set_choices(&self.engine, settings.portable.picker_choices());
                }
                if let Some(editors) = self.editors() {
                    // The listener follows the switch before Settings hears back.
                    editors.apply();
                    saved.editor_endpoint = editors.status(saved.editor_endpoint);
                }
                Ok(saved)
            }),
            ShellMethod::SettingsSearch => {
                answer::<shell_methods::SettingsSearch>(params, |request| Ok(settings::declaration::search(&request)))
            }
            ShellMethod::SettingsFile => {
                answer::<shell_methods::SettingsFile>(params, |_request| settings::native::settings_file(&self.owner()))
            }
            ShellMethod::Diagnostics => {
                answer::<shell_methods::Diagnostics>(params, |request| self.diagnostics(request))
            }
            ShellMethod::Deliver => return self.deliver(params, grant),
        };
        if let Err(error) = &result
            && !noted
        {
            self.services.problems.note(method.as_str(), *error);
        }
        Ok(Turned::Reply(result.map_err(|error| self.refusal(error))))
    }

    fn owner(&self) -> Arc<Owner> {
        (self.services.settings)(self.settings.clone())
    }

    /// The daemon's editor endpoint; a shell's own engine has none.
    fn editors(&self) -> Option<Arc<Editors>> {
        match &self.access {
            Access::Warm { editors, .. } => Some(editors.get_or_init(|| Editors::new(self.owner())).clone()),
            Access::Private { .. } => None,
        }
    }

    /// Leave the editor request this opening answered, ending it.
    fn leave_editor(&mut self) {
        if let Some(id) = self.editor.take()
            && let Access::Warm { editors, .. } = &self.access
            && let Some(editors) = editors.get()
        {
            editors.cancel(id);
        }
    }

    fn history(&self) -> Arc<History> {
        self.services.histories.of(&self.settings)
    }

    /// What Settings may say about the library this connection read last.
    fn opened(&self) -> Option<settings::native::Opened<'_>> {
        use settings::native::Opened;
        // The open library's live count outlasts an earlier check of the same library.
        let checked = self
            .checked
            .as_ref()
            .filter(|(library, _)| Some(library) != self.source.as_ref());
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
                let library = self.source.as_ref()?;
                let (snapshot, _) = self.engine.health().ok()?;
                let references = crate::health::counts(&snapshot).values().sum();
                Some(Opened::Ready { library, references })
            }
        }
    }

    fn open(&mut self, request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        self.session.clear_zotero_highlight();
        // A new opening answers only the request it names; any other ends.
        let editor = match request.editor {
            Some(id) => {
                let waiting = self
                    .editors()
                    .and_then(|editors| editors.request(id))
                    .ok_or(ErrorCode::NotFound)?;
                if self.editor != Some(id) {
                    self.leave_editor();
                }
                self.editor = Some(id);
                Some(waiting)
            }
            None => {
                self.leave_editor();
                None
            }
        };
        self.language = request.language;
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.paste_at_opening = false;
        self.site = super::open_site(&request);
        self.target = super::open_destination(&request);
        self.target_identity = request.identity.clone();
        let source = super::open_library_setting(&request, &self.settings)?;
        let resume = if editor.is_some() {
            None
        } else if self.session.scope().is_some() {
            self.session.take_resume(request.resume)
        } else if request.resume && self.history().enabled(&self.settings) {
            self.drafts.load().map(Into::into)
        } else {
            None
        };
        let mut error = None;
        if request.reload || source != self.source {
            self.stop_check();
            self.owed = false;
            *self.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            if source != self.source {
                // Each picker connection has its own library selection; file
                // reads and formatting still use the process's shared caches.
                self.engine = (self.services.engine)()?;
                self.source = None;
            }
            let cancel = Cancellation::default();
            let open = |engine: &Engine| {
                source.as_ref().map_or(Ok(()), |source| {
                    super::open_library(engine, source, request.reload, &cancel)
                })
            };
            // A cancelled check that published first retires this read once.
            let opened = match open(&self.engine) {
                Err(failure) if failure.code == ErrorCode::Cancelled => open(&self.engine),
                opened => opened,
            };
            self.checked = None;
            match opened {
                Ok(()) => self.source = source.clone(),
                Err(failure) => {
                    // The next opening reads the library again.
                    self.source = None;
                    self.checked = source.clone().map(|library| (library, Err(failure.reason)));
                    error = Some(failure);
                }
            }
        } else if let Some(source) = &source {
            // A reference added since the last opening is found without a
            // restart; a citation in progress keeps the copy it was made from.
            self.take_found(resume.as_ref().is_none_or(|resume| resume.citation.is_empty()));
            self.start_check(source);
        }
        let recent = self.history().recent(&self.settings, self.target.as_ref());
        // Each opening reads what settings choose for the picker.
        let saved = settings::load(&self.settings);
        if let Ok(saved) = saved.cites() {
            self.session.set_choices(&self.engine, saved.portable.picker_choices());
        }
        if resume.is_none() {
            let _ = self.drafts.save(&PickerDraft::default());
        }
        if !request.resume {
            if let Ok((_, prior)) = self.owner().change(|saved| {
                let prior = saved.device.picker_notices.clone();
                saved.device.picker_notices.previous_opening_offered = false;
                Ok::<_, settings::SettingsError>(prior)
            }) {
                self.session.begin_notices(prior);
            } else {
                self.session.suppress_notices();
            }
        }
        let (session, engine) = (&mut self.session, &self.engine);
        let mut result = super::open_result(
            &self.settings,
            editor.as_ref().map_or(
                super::Opening::Destination {
                    app: self.target.as_ref(),
                    site: self.site.as_ref(),
                },
                super::Opening::Editor,
            ),
            source.as_ref(),
            error,
            request.language,
            |scope, opening| {
                let ready = opening.ready();
                session.open(
                    engine,
                    opening,
                    scope.clone(),
                    recent,
                    request.language,
                    resume.filter(|_| ready),
                )
            },
        );
        let ready = result
            .libraries
            .iter()
            .any(|library| library.condition == PickerLibraryCondition::Ready);
        // A ready opening writes what it holds, so a restored citation is as
        // fresh as its opening; one still loading leaves the file alone.
        self.saved = (!ready).then(|| (PickerDraft::default(), Instant::now()));
        if ready {
            self.keep();
        }
        if ready
            && matches!(self.source, Some(settings::LibrarySetting::Zotero(_)))
            && let Some(target) = self
                .target
                .as_ref()
                .filter(|app| ibis_core::destination::finds_in_app(app))
            && let Ok(saved) = saved.cites()
        {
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
            let format = crate::format::choose(saved, last.as_ref()).id;
            result.state.zotero_highlight_pending = self.session.read_zotero_highlight(&self.engine, format);
        }
        self.paste_at_opening = result.paste_enabled && ready;
        Ok(result)
    }

    fn open_practice(&mut self, request: PickerPracticeOpenRequest) -> Result<PickerPracticeResult, EngineError> {
        self.session.clear_zotero_highlight();
        self.language = request.language;
        let choices = settings::load(&self.settings)
            .cites()
            .map(|saved| saved.portable.picker_choices())
            .unwrap_or_default();
        let (practice, result) = PickerPractice::open(request.language, choices)?;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.practice = Some(practice);
        Ok(result)
    }

    fn act(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt,
            feedback,
        } = &intent
            && self.session.accepts_notice_feedback(*opening, *prompt, *feedback)
            && self
                .owner()
                .change(|saved| {
                    saved.device.picker_notices.record(*prompt, *feedback);
                    Ok::<_, settings::SettingsError>(())
                })
                .is_err()
        {
            self.session.suppress_notices();
            return Err(ErrorCode::SourceUnavailable.into());
        }
        // Typing replaces the rows, so it takes up what a check found;
        // every other intent acts on the rows the shell last showed.
        if let PickerIntent::Type { query } = &intent
            && super::session::accepts_query(query)
            && self.take_found(false)
        {
            self.session.refresh(&self.engine);
        }
        let dismissed = matches!(intent, PickerIntent::Dismiss);
        let state = self.session.act(&self.engine, intent)?;
        // Closing the picker is how a person says no to an editor.
        if dismissed {
            self.leave_editor();
        }
        self.keep();
        Ok(state)
    }

    fn read_format(&mut self) -> Result<PickerState, EngineError> {
        if self.editor.is_some() {
            // An editor's format stays the one it asked for.
            return Ok(self.session.refresh(&self.engine));
        }
        let owner = self.owner();
        let scope = super::read_format(&owner, self.target.as_ref(), self.site.as_ref())?;
        Ok(self.set_scope(scope))
    }

    fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        if self.editor.is_some() {
            return Err(ErrorCode::Usage.into());
        }
        let owner = self.owner();
        let scope = super::change_format(request, &owner, self.target.as_ref(), self.site.as_ref())?;
        Ok(self.set_scope(scope))
    }

    fn set_scope(&mut self, scope: PickerFormatScope) -> PickerState {
        if self.session.scope() != Some(&scope) {
            self.engine.citations().invalidate(SessionId::PICKER);
        }
        let state = self.session.set_scope(&self.engine, scope);
        self.keep();
        state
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
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<bool>,
    ) -> io::Result<Turned> {
        let method = ShellMethod::Deliver.as_str();
        let refuse = |connection: &Self, error: EngineError| {
            connection.services.problems.note(method, error);
            Ok(Turned::Reply(Err(connection.refusal(error))))
        };
        let (_turn, may_paste) = match &self.access {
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
                (Some(held), unfenced.is_some())
            }
            Access::Private { paste } => (None, *paste),
        };
        let Ok(request) = decode::<shell_methods::Deliver>(params) else {
            return refuse(self, ErrorCode::BadInput.into());
        };
        let mut pasting = false;
        // An editor's opening sends the citation there, never pastes.
        let editor = self.editor.and_then(|id| match &self.access {
            Access::Warm { editors, .. } => Some((id, editors.get()?.clone())),
            Access::Private { .. } => None,
        });
        // The editor's request ended before the grant: nothing was sent.
        let mut ended = false;
        let (session, target, site) = (&self.session, self.target.as_ref(), self.site.as_ref());
        let delivered = super::deliver(
            &self.engine,
            &self.settings,
            request,
            // A copy-only connection is never granted a paste, whatever it asks.
            self.paste_at_opening && may_paste,
            target.map(|app| (app, self.target_identity.as_deref())),
            |saved| match &editor {
                Some((request, editors)) => editors
                    .request(*request)
                    .is_some_and(|waiting| session.answers_editor(&waiting)),
                None => session
                    .scope()
                    .is_some_and(|scope| super::scope_is_current(scope, saved, target, site)),
            },
            |mut result: PickerDeliverResult| {
                if let Some((request, editors)) = &editor {
                    let Some(waiting) = editors.request(*request) else {
                        // It ended as the person chose: nothing is sent or written.
                        ended = true;
                        return Ok(false);
                    };
                    result.paste = false;
                    result.give_back = false;
                    result.editor = Some(PickerEditorAnswer {
                        copy: waiting.clipboard,
                    });
                    // The editor hears once the shell's own copy is done, so
                    // nothing the answer sets off can interrupt that copy. The
                    // person chose: it hears even when the shell has gone.
                    let written = grant(&result);
                    editors.answer(*request, &result.text);
                    return written;
                }
                pasting = result.paste;
                // The shell keeps the restart fence until its last native effect.
                grant(&result)
            },
        );
        // An answered or ended request leaves the opening; a refused
        // delivery keeps it bound, so the next Return still answers it.
        if editor.is_some() && (ended || delivered.is_ok()) {
            self.editor = None;
        }
        if ended {
            // Its ticket was spent: render again.
            self.session.forget_preview();
            return Ok(Turned::Reply(Err(self.refusal(ErrorCode::Cancelled.into()))));
        }
        match delivered {
            Ok((copied, items)) => {
                // A paste granted but never acknowledged may have happened:
                // it is not offered again after a restart.
                if pasting && copied.is_err() {
                    self.session.delivered();
                    self.keep();
                }
                if copied? {
                    let (settings, target) = (self.settings.clone(), self.target.clone());
                    self.history().record(&settings, target.as_ref(), &items);
                    self.session.delivered();
                    self.keep();
                } else {
                    // The write failed after its ticket was spent: render again.
                    self.session.forget_preview();
                }
                Ok(Turned::Delivered)
            }
            Err(error) => {
                self.services.problems.note(method, error.problem());
                Ok(Turned::Reply(Err(self.refusal(ErrorCode::Cancelled.into()))))
            }
        }
    }

    /// Save the citation when it changed, for an engine that takes over
    /// (decision 0065). Nothing is kept while recent citations are off, and a
    /// file that cannot be written costs only that.
    fn keep(&mut self) {
        let draft = if self.history().enabled(&self.settings) {
            self.session.draft()
        } else {
            PickerDraft::default()
        };
        let current = self.saved.as_ref().is_some_and(|(saved, at)| {
            *saved == draft && (draft.is_empty() || at.elapsed() < super::DRAFT_KEPT_FOR / 2)
        });
        if !current {
            let _ = self.drafts.save(&draft);
            self.saved = Some((draft, Instant::now()));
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

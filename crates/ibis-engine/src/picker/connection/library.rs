//! Reading the library the picker cites from, and checking whether it changed.

use super::*;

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
    pub(super) fn session(&self, selection: Option<Selection>) -> LibrarySession {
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
/// While Zotero is closed or doesn't let Ibis read, the window looks again this often.
const HOME_ZOTERO_AWAY_MS: u32 = 3000;

/// The effective choice captured from one settings read. File and Web
/// choices do not depend on the local Zotero profile or Better BibTeX.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub(crate) struct Selection {
    pub(super) source: settings::LibrarySetting,
    pub(super) profile: Option<String>,
    better_bibtex: bool,
    pub(super) explicit: bool,
    /// Other sources belong to this opening and participate in its cache key.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    additional: Vec<settings::LibrarySetting>,
}

impl Selection {
    pub(crate) fn new(source: settings::LibrarySetting, saved: Option<&settings::Settings>) -> Self {
        let local = saved.filter(|_| matches!(source, settings::LibrarySetting::Zotero(_)));
        Self {
            source,
            profile: local.and_then(|s| s.device.zotero_profile.clone()),
            better_bibtex: local.and_then(|s| s.device.zotero_better_bibtex).unwrap_or(true),
            explicit: false,
            additional: Vec::new(),
        }
    }

    pub(crate) fn file(path: PathBuf) -> Self {
        Self {
            explicit: true,
            ..Self::new(settings::LibrarySetting::Bibtex(path), None)
        }
    }

    pub(super) fn vault(vault: PickerVault) -> Result<Self, EngineError> {
        use settings::{LibrarySetting, ZoteroLibrary};
        let mut sources = Vec::new();
        for file in vault.files {
            let path = PathBuf::from(file);
            if !path.is_absolute() || !crate::names_a_library(&path) || !path.is_file() {
                return Err(ErrorCode::BadInput.into());
            }
            sources.push(LibrarySetting::Bibtex(path));
        }
        if vault.zotero {
            sources.push(LibrarySetting::Zotero(ZoteroLibrary::User.into()));
        }
        let mut sources = sources.into_iter();
        let primary = sources.next().ok_or(ErrorCode::BadInput)?;
        Ok(Self {
            explicit: true,
            additional: sources.collect(),
            ..Self::new(primary, None)
        })
    }

    pub(super) fn configure(&self, engine: Engine) -> Engine {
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
    pub(super) fn is_chosen(&self, saved: &settings::Settings) -> bool {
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
    pub(super) fn load(self, engine: Engine, reload: bool, stop: &Cancellation) -> Result<Loaded, EngineError> {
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
                source => {
                    crate::picker::open_library(&engine, source, reload, library.profile.as_deref(), &worker_cancel)
                        .map(|()| false)
                }
            };
            let opened = match open() {
                Err(failure) if failure.code == ErrorCode::Cancelled && !worker_cancel.is_cancelled() => open(),
                opened => opened,
            };
            let reused = opened?;
            // Publish only once the whole selection has opened. Never add
            // vault files to a shared Zotero snapshot.
            for source in &library.additional {
                crate::picker::open_library(&engine, source, reload, None, &worker_cancel)?;
            }
            Ok(Loaded {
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
        // Opening a PDF is no request to go online.
        let shared = |chosen: &Selection| matches!(chosen.source, settings::LibrarySetting::SharedBib(_));
        let reload = reload && !self.selection.as_ref().is_some_and(shared);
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
        // Only the person's own Reload fetches a shared bibliography.
        Some(source) => {
            let reload = !matches!(source, settings::LibrarySetting::SharedBib(_));
            crate::picker::open_library(&engine, source, reload, profile, cancel)?;
        }
        None => {}
    }
    Ok(engine)
}

/// One pending read per connection. The worker's identity is independent of
/// the visible opening revision, which can change when another opening joins.
pub(super) struct Loading {
    pub(super) selection: Selection,
    pub(super) id: Arc<()>,
    cancel: Cancellation,
    /// None when the Library window waits, which has no picker to open.
    pub(super) opening: Option<Opening>,
    pub(super) revision: u64,
}

impl Loading {
    pub(super) fn can_join(&self, selection: Option<&Selection>, reload: bool) -> bool {
        !reload && selection == Some(&self.selection)
    }
}

/// Passed back to the connection between turns, never straight to the wire.
pub struct LibraryCompletion {
    pub(super) id: Arc<()>,
    pub(super) read: Result<Loaded, EngineError>,
}

pub(super) struct Loaded {
    pub(super) engine: Engine,
    /// When this read of the source began, or None for an earlier read's copy.
    pub(super) looked: Option<SystemTime>,
}

/// What a check found, waiting for a search or opening boundary.
pub(super) enum Found {
    /// With when the next full check may start.
    Zotero(crate::service::sources::picker::Check, Instant),
    File(PreparedFileReload),
    Healthy,
    /// Something was saved while it read, so what it read is out of date.
    Retired,
    Failed(EngineError),
}

impl<'a> Connection<'a> {
    /// Wait for the library check the last opening started, so the next
    /// search or opening can take up what it found.
    #[cfg(any(test, feature = "test-support"))]
    pub fn finish_check(&mut self) {
        if let Some((_, check)) = self.check.take() {
            let _ = check.join();
        }
    }

    pub(super) fn source(&self) -> Option<&settings::LibrarySetting> {
        self.selection.as_ref().map(|selection| &selection.source)
    }

    /// How current the open references are: when Ibis last looked at their
    /// source and could read it. None while they are only an earlier read's.
    pub(super) fn looked_at_source(&self) -> Option<SystemTime> {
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
            settings::LibrarySetting::SharedBib(_) => open
                .first()
                .filter(|info| info.refresh_error.is_none())
                .map(|info| SystemTime::UNIX_EPOCH + Duration::from_millis(info.updated_at_ms)),
            // A watched file is read again as soon as it changes.
            settings::LibrarySetting::Bibtex(_) => open
                .iter()
                .all(|info| info.watch_warning.is_none() && info.refresh_error.is_none())
                .then(SystemTime::now)
                .or(self.looked),
        }
    }

    /// Give obsolete workers a slot the connection no longer reads.
    pub(super) fn stop_check(&mut self) {
        if let Some((cancel, _)) = self.check.take() {
            cancel.cancel();
        }
        self.found = Arc::default();
        self.next_full = None;
    }

    /// Check beside the opening. A stalled read of another selection can use
    /// a worker slot, but it cannot hold this connection's check or cooldown.
    pub(super) fn start_check(&mut self, source: &settings::LibrarySetting) {
        // A check would go online, and only the person's own Reload may.
        if matches!(source, settings::LibrarySetting::SharedBib(_)) {
            return;
        }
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
                    let check = cache.check(&engine, &worker_cancel, within_budget)?;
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
                settings::LibrarySetting::SharedBib(_) => Ok(Found::Healthy),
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

    /// A PDF opens before the first search takes up what the check found.
    pub(super) fn lend_files(&self) {
        let found = self.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, Found::Zotero(check, _))) = &*found
            && let Some(read) = &check.read
        {
            self.engine.lend_files(read);
        }
    }

    /// Accept staged results only at a search or opening boundary. The
    /// prepared reads also check the exact publication they started from.
    pub(super) fn take_found(&mut self) -> bool {
        let web_changed = self.engine.accept_web().unwrap_or(false);
        let found = self
            .found
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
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
            Some((_, Found::Failed(failure))) => self.retained_failure.replace(failure) != Some(failure),
            None => web_changed,
        }
    }

    /// The window shows Zotero's last known references at once. A read goes on
    /// beside it, so typing never waits, and the window asks again for more.
    pub(super) fn home_overview(
        &mut self,
        request: ibis_core::contract::home::HomeOverviewRequest,
    ) -> Result<ibis_core::contract::home::HomeLibraryOverview, EngineError> {
        self.home.browse.shown = self.history().shown.clone();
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
        // The last answer asked for one more look at Zotero.
        let look_again = std::mem::take(&mut self.look_again);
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
            self.rows_changed |= self.take_found();
            // Another opening may have read Zotero since. A read of this one's own comes first.
            if self.check.is_none() {
                self.rows_changed |= self.services.checks.zotero.use_newer(
                    &mut self.engine,
                    libraries.libraries(),
                    selection.profile.as_deref(),
                );
            }
            let retired = std::mem::take(&mut self.retired);
            if !request.again || retired || look_again {
                // Unlike a picker opening, a visit is rare enough to always read a changed file.
                self.next_full = None;
                self.start_check(&selection.source);
            }
        } else if self.loading.is_none() && (!request.again || look_again) {
            self.start_loading(selection.clone(), None, 0)?;
        }
        let checking = self.check.as_ref().is_some_and(|(_, thread)| !thread.is_finished());
        let found = self
            .found
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        let away = self.retained_failure.is_some_and(|failure| {
            matches!(
                failure.reason,
                Some(ErrorReason::ZoteroNeedsOpening | ErrorReason::ZoteroSharingOff)
            )
        });
        let mut overview = self.home.opened(
            request.language,
            self.engine.clone(),
            &self.settings,
            &selection.source,
            self.retained_failure,
            // The problem stays on screen until it is over, so the window doesn't flicker.
            self.loading.is_some() && !away,
        )?;
        let busy = self.loading.is_some() || checking || found;
        self.look_again = away && !busy;
        overview.read_again_ms = match (busy, away) {
            (true, _) => Some(HOME_READ_AGAIN_MS),
            (false, true) => Some(HOME_ZOTERO_AWAY_MS),
            (false, false) => None,
        };
        overview.rows_changed = std::mem::take(&mut self.rows_changed) || !request.again;
        Ok(overview)
    }

    // A failed refresh can leave a usable snapshot. A removed file cannot.
    pub(super) fn file_missing(&self) -> bool {
        matches!(self.source(), Some(settings::LibrarySetting::Bibtex(_)))
            && self
                .retained_failure
                .is_some_and(|failure| failure.reason == Some(ErrorReason::MissingFile))
    }

    /// Explicit file openings stay scoped to the named file.
    pub(super) fn read_library(&mut self, selection: Option<&Selection>, reload: bool) -> Result<Library, EngineError> {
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
            self.take_found();
            if self.file_missing() {
                self.stop_check();
                return Ok(Library::Loading);
            }
            self.start_check(&selection.source);
        }
        Ok(Library::Read(None))
    }

    pub(super) fn start_loading(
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

    pub(super) fn stop_loading(&mut self) {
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
            let before = self.retained_failure;
            if let Library::Read(Some(failure)) = self.take_up(selection, completion.read) {
                self.retained_failure = Some(failure);
            }
            self.rows_changed |= self.retained_failure.is_none() || self.retained_failure != before;
            return None;
        };
        let source = selection.source.clone();
        let library = self.take_up(selection, completion.read);
        Some(self.finish_open(Some(&source), library, &mut opening, Some(revision)))
    }

    /// On a failed refresh, only a complete matching publication may stay.
    pub(super) fn take_up(&mut self, selection: Selection, read: Result<Loaded, EngineError>) -> Library {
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
                // A shared list can open successfully from its saved copy
                // even though the requested refresh failed.
                if matches!(selection.source, settings::LibrarySetting::SharedBib(_)) {
                    self.retained_failure = engine.libraries().ok().and_then(|result| {
                        let info = result.libraries.first()?;
                        let mut failure = EngineError::new(info.refresh_error?);
                        failure.reason = info.refresh_reason;
                        Some(failure)
                    });
                }
                self.engine = engine;
                self.looked = looked;
                if looked.is_none() {
                    self.start_check(&selection.source);
                }
                self.selection = Some(selection);
            }
            Err(error)
                if self.selection.as_ref() == Some(&selection) && error.reason != Some(ErrorReason::MissingFile) =>
            {
                self.retained_failure = Some(error);
                self.start_check(&selection.source);
            }
            Err(error) => {
                self.selection = None;
                self.checked = Some((selection.source, Err(error.reason)));
                return Library::Read(Some(error));
            }
        }
        Library::Read(None)
    }
}

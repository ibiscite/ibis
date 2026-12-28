//! Source handles stay outside Shared: callbacks upgrade only publication state.
pub(crate) mod picker;
use super::*;
pub(super) use crate::integrations::zotero_error;
use crate::integrations::{self, Choice, Context, FILE, Local, Read, WatchResult, ZOTERO};
use ibis_os::sync::MutexExt;
use ibis_sources::adapter::{AdapterError, SourceAdapter};
use ibis_sources::zotero_source::{Library, LiveError, ZoteroError, ZoteroReading, ZoteroSource};
use ibis_sources::{LoadedLibrary, SourceError, SourceRevision, SourceWatch};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
const MAX_FILES: usize = 64;
const MAX_RELOAD_ATTEMPTS: usize = 3;
const MAX_WARNING_DETAILS: usize = 256;

enum Retirement {
    Retire,
    Refuse,
    Skip,
}

#[cfg(test)]
#[path = "../../tests/support/zotero.rs"]
#[allow(dead_code)]
pub(crate) mod zotero_fixture;
#[derive(Default)]
pub(super) struct Owners {
    pub(super) operation: Mutex<()>,
    watches: Mutex<BTreeMap<u64, SourceWatch>>,
    /// Each open adapter library with the adapter and library name that read it.
    adapters: Mutex<Adapters>,
    zotero: Mutex<ZoteroSource>,
    /// The open zotero.org libraries and any refresh waiting for a search or opening.
    pub(super) web: super::zotero_web::WebLock,
    /// The address of the open shared bibliography, for a reload the person asks for.
    pub(super) shared_bib: Mutex<Option<super::shared_bib::SharedBib>>,
    zotero_port: Option<u16>,
    // An isolated endpoint can host different profiles on the same port.
    fixed_profile: Option<LibraryId>,
    #[cfg(test)]
    zotero_discovery: Option<Arc<ibis_sources::zotero_source::discovery::Discovery>>,
    /// What the last closed read listed. Apart from `zotero`, which a read
    /// holds throughout, so listing never waits for one to finish.
    closed_groups: Mutex<Option<Vec<ibis_sources::zotero_source::Group>>>,
    #[cfg(test)]
    fail_watches: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    before_watch: Mutex<Option<Box<dyn Fn() + Send>>>,
}

#[derive(Default)]
struct Adapters {
    libraries: BTreeMap<LibraryId, (SourceAdapter, Option<String>)>,
    // A generation is kept alive by its read, including before a first
    // library is published. Weak entries let completed/failed reads expire.
    reads: BTreeMap<(String, Option<String>), Weak<u64>>,
    /// Publications since the oldest pending read, keyed by resolved identity
    /// so aliases cannot restore older records. Keep retired scopes too.
    published: BTreeMap<LibraryId, u64>,
    publication: u64,
}
impl Owners {
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn on_port(port: u16, profile: &[u8]) -> Self {
        let source = ZoteroSource::default().on_profile(profile);
        Self {
            fixed_profile: source.id_of(Library::User),
            zotero: Mutex::new(source),
            zotero_port: Some(port),
            ..Self::default()
        }
    }
}
impl Owners {
    /// Nothing open yet, asking the same Zotero and zotero.org as these.
    pub(super) fn unopened(&self) -> Self {
        // Only an isolated endpoint has a profile to keep; a read finds this computer's.
        let source = self.zotero_port.map(|_| {
            let source = self.zotero.recover_lock();
            source.choosing(&[Library::User]).unwrap_or_default()
        });
        Self {
            zotero: Mutex::new(source.unwrap_or_default()),
            zotero_port: self.zotero_port,
            fixed_profile: self.fixed_profile.clone(),
            #[cfg(test)]
            zotero_discovery: self.zotero_discovery.clone(),
            #[cfg(test)]
            web: Mutex::new(self.web.recover_lock().unopened()),
            ..Self::default()
        }
    }
    /// Zotero is read for no other library than these.
    pub(super) fn only(&self, ids: Arc<BTreeSet<LibraryId>>) {
        self.zotero.recover_lock().only(ids);
    }
}
#[derive(Default)]
pub(super) struct Registry {
    next: u64,
    slots: BTreeMap<u64, Slot>,
}

struct Slot {
    generation: u64,
    path: PathBuf,
    loaded: Arc<LoadedLibrary>,
    revision: SourceRevision,
    /// This read can satisfy a later open from the parsed-file cache.
    reusable: bool,
}
impl Registry {
    /// What the open files held when they were read.
    pub(super) fn read_from(&self) -> impl Iterator<Item = &Fingerprint> {
        self.slots.values().map(|slot| slot.revision.digest())
    }

    /// Where a file library was read from; other sources have no file.
    pub(super) fn file_path(&self, library: &LibraryId) -> Option<PathBuf> {
        self.slots
            .values()
            .find(|slot| slot.loaded.library == *library)
            .map(|slot| slot.path.clone())
    }

    /// Every open library file, as the person named it, with its identity:
    /// the real place it was read from.
    pub(super) fn file_paths(&self) -> Vec<(PathBuf, LibraryId)> {
        self.slots
            .values()
            .map(|slot| (slot.path.clone(), slot.loaded.library.clone()))
            .collect()
    }

    /// The path a proposal for `library` may be written to: that of a file
    /// read as this library whose reader declared proposals. The permission
    /// and the destination always come from the same read.
    pub(super) fn proposal_path(&self, library: &LibraryId) -> Option<PathBuf> {
        self.slots
            .values()
            .find(|slot| {
                slot.loaded.library == *library && slot.loaded.capabilities.contains(&SourceCapability::Proposals)
            })
            .map(|slot| slot.path.clone())
    }
}
/// A strict read outcome prepared privately, including source-health failures.
/// No publication occurs until the client accepts it under its selection guard.
pub struct PreparedFileReload {
    origin: Weak<Shared>,
    base: Arc<State>,
    slot: u64,
    generation: u64,
    path: PathBuf,
    read: Result<FileReloadRead, EngineError>,
    cancel: Cancellation,
}

/// Zotero data and health kept private until the client accepts them under its
/// current selection guard. A guarded full read retires citations immediately.
pub struct PreparedZoteroReload {
    origin: Weak<Shared>,
    base: Arc<State>,
    next: State,
    source: ZoteroSource,
    closed_groups: Option<Vec<ibis_sources::zotero_source::Group>>,
    outcome: Result<(), EngineError>,
    cancel: Cancellation,
}
struct FileReloadRead {
    loaded: LoadedLibrary,
    observation: ibis_sources::SourceSnapshot,
    next: State,
    watch: Option<SourceWatch>,
    activation: mpsc::Sender<()>,
}
impl PreparedFileReload {
    pub fn source_path(&self) -> Option<&Path> {
        self.read.as_ref().ok().map(|read| read.observation.source_path())
    }
}

pub(super) fn adapter_error(error: AdapterError) -> EngineError {
    use ibis_core::contract::ErrorReason;
    let reason = match error {
        AdapterError::Cancelled => return super::error(ErrorCode::Cancelled),
        AdapterError::NotFound => ErrorReason::SourceNotFound,
        AdapterError::ManagerClosed => ErrorReason::SourceManagerClosed,
        AdapterError::LibraryNeeded => ErrorReason::SourceLibraryNeeded,
        AdapterError::LibraryNotFound => ErrorReason::SourceLibraryNotFound,
        AdapterError::PermissionDenied => ErrorReason::SourcePermission,
        AdapterError::Failed => ErrorReason::SourceFailed,
    };
    EngineError::because(ErrorCode::SourceUnavailable, reason)
}

pub(super) fn source_error(error: SourceError) -> EngineError {
    use ibis_core::contract::ErrorReason;
    super::error(match error {
        SourceError::Missing => return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::MissingFile),
        SourceError::TimedOut => {
            return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FileReadTimeout);
        }
        SourceError::OnlineOnly => {
            return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineOnlyFile);
        }
        SourceError::Changing => return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FileChanging),
        SourceError::PermissionDenied => {
            return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FilePermission);
        }
        // A folder, a file that is not text, or text that is not reference data
        // is not a library Ibis reads, whatever its name says.
        SourceError::UnknownFormat
        | SourceError::NotRegular
        | SourceError::Unreadable
        | SourceError::Incomplete
        | SourceError::InvalidData => return EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat),
        SourceError::CsvTemplate => return EngineError::because(ErrorCode::BadInput, ErrorReason::CsvTemplate),
        SourceError::AttachmentOutsideLibrary => {
            return EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::AttachmentOutsideLibrary);
        }
        SourceError::Cancelled => ErrorCode::Cancelled,
        SourceError::TooLarge => ErrorCode::ResourceLimit,
        SourceError::Unavailable | SourceError::WatchUnavailable => ErrorCode::SourceUnavailable,
    })
}
pub(crate) fn info(loaded: &LoadedLibrary) -> LibraryInfo {
    LibraryInfo {
        id: loaded.library.clone(),
        kind: loaded.kind,
        capabilities: loaded.capabilities.to_vec(),
        revision: loaded.snapshot.fingerprints().full.clone(),
        objects: loaded
            .snapshot
            .objects()
            .iter()
            .filter(|item| matches!(item.object, LibraryObject::Record(_)))
            .count(),
        warnings: loaded.warnings.iter().take(MAX_WARNING_DETAILS).cloned().collect(),
        warnings_total: loaded.warnings.len(),
        refresh_error: None,
        refresh_reason: None,
        updated_at_ms: now_ms(),
        watch_warning: None,
        zotero: None,
        zotero_web: None,
        duplicate_keys: loaded.duplicate_keys.clone(),
        repeats: loaded
            .repeats
            .iter()
            .map(|record| ClueCandidate::of(record, None))
            .collect(),
        damaged_keys: loaded.damaged_keys.clone(),
        cut_short: loaded.cut_short,
        zotero_read: None,
    }
}
impl Engine {
    /// Read on a private source clone. No source or operation lock is held
    /// during acquisition, so an abandoned read cannot block the next choice.
    pub fn prepare_zotero_reload(
        &self,
        reload: bool,
        libraries: Option<&[ZoteroLibrary]>,
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<PreparedZoteroReload, EngineError> {
        self.prepare_zotero(reload, libraries, profile, cancel, Retirement::Retire)
    }

    fn prepare_zotero(
        &self,
        reload: bool,
        libraries: Option<&[ZoteroLibrary]>,
        profile: Option<&str>,
        cancel: &Cancellation,
        retirement: Retirement,
    ) -> Result<PreparedZoteroReload, EngineError> {
        cancel.check()?;
        let (base, source, groups) = {
            let _operation = self.resources.operation.recover_lock();
            let source = self.resources.zotero.recover_lock().clone();
            let groups = self.resources.closed_groups.recover_lock().clone();
            (self.state()?, source, groups)
        };
        // Reuse the complete read policy against isolated publication state.
        // Retire the active engine only while the client still owns this read.
        let candidate = self.apart(base.clone(), source, groups);
        let mut expected = base;
        let mut retirement_error = None;
        let outcome = candidate.read_zotero_observed(reload, libraries, profile, cancel, || {
            let result = (|| {
                match retirement {
                    Retirement::Skip => return Ok(()),
                    Retirement::Refuse => return Err(error(ErrorCode::Cancelled)),
                    Retirement::Retire => {}
                }
                let _publication = self.shared.publication.recover_lock();
                let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
                cancel.check()?;
                if !expected.same_publication(&state) {
                    return Err(error(ErrorCode::Cancelled));
                }
                let mut next = (**state).clone();
                next.zotero_generation = next
                    .zotero_generation
                    .checked_add(1)
                    .ok_or_else(|| error(ErrorCode::ResourceLimit))?;
                next.zotero_ready = false;
                let next = Arc::new(next);
                *state = next.clone();
                expected = next;
                Ok(())
            })();
            if let Err(failure) = result {
                retirement_error = Some(failure);
            }
            result
        });
        if let Some(failure) = retirement_error {
            return Err(failure);
        }
        cancel.check()?;
        let next = (*candidate.state()?).clone();
        let resources = Arc::try_unwrap(candidate.resources).map_err(|_| error(ErrorCode::Internal))?;
        Ok(PreparedZoteroReload {
            origin: Arc::downgrade(&self.shared),
            base: expected,
            next,
            source: ibis_os::sync::recover(resources.zotero.into_inner()),
            closed_groups: ibis_os::sync::recover(resources.closed_groups.into_inner()),
            outcome,
            cancel: cancel.clone(),
        })
    }

    /// This engine with a publication of its own.
    fn apart(
        &self,
        state: Arc<State>,
        source: ZoteroSource,
        groups: Option<Vec<ibis_sources::zotero_source::Group>>,
    ) -> Engine {
        Engine {
            shared: Arc::new(Shared::new(state)),
            formatting: self.formatting.clone(),
            resources: Arc::new(Owners {
                zotero: Mutex::new(source),
                zotero_port: self.resources.zotero_port,
                fixed_profile: self.resources.fixed_profile.clone(),
                #[cfg(test)]
                zotero_discovery: self.resources.zotero_discovery.clone(),
                closed_groups: Mutex::new(groups),
                ..Owners::default()
            }),
            file_loads: self.file_loads.clone(),
            watch_files: false,
            pdf: self.pdf.clone(),
            documents: self.documents.clone(),
            built_in_sources: self.built_in_sources.clone(),
            external_sources: self.external_sources.clone(),
            source_directory: self.source_directory.clone(),
            #[cfg(test)]
            attachment_text_outside_library: self.attachment_text_outside_library,
            online_settings: self.online_settings.clone(),
            search_client: self.search_client.clone(),
            zotero_better_bibtex: self.zotero_better_bibtex,
            for_ai_app: self.for_ai_app,
            granted: self.granted.clone(),
            #[cfg(test)]
            online_test_http: self.online_test_http.clone(),
        }
    }

    /// Accept data and health together. Another accepted publication or a
    /// cancellation retires this candidate, even when its fingerprints match.
    pub fn accept_zotero_reload(&self, mut prepared: PreparedZoteroReload) -> Result<(), EngineError> {
        prepared.cancel.check()?;
        if !Weak::ptr_eq(&prepared.origin, &Arc::downgrade(&self.shared)) {
            return Err(error(ErrorCode::BadInput));
        }
        let _operation = self.resources.operation.recover_lock();
        let mut source = self.resources.zotero.recover_lock();
        let mut groups = self.resources.closed_groups.recover_lock();
        let registry = self.shared.sources.recover_lock();
        let _publication = self.shared.publication.recover_lock();
        let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
        prepared.cancel.check()?;
        if !prepared.base.same_publication(&state) {
            return Err(error(ErrorCode::Cancelled));
        }
        // A concurrent file-health update does not retire this Zotero read.
        for (id, info) in &mut prepared.next.libraries {
            if info.kind != LibraryKind::Zotero
                && let Some(current) = state.libraries.get(id)
            {
                *info = current.clone();
            }
        }
        // Read failures and Better BibTeX-only updates retain the holdings of
        // the same inventory, including enrichment that finished during preparation.
        if prepared.outcome.is_err()
            || prepared
                .next
                .zotero_search
                .as_ref()
                .zip(prepared.base.zotero_search.as_ref())
                .is_some_and(|((next, _), (base, _))| Arc::ptr_eq(next, base))
        {
            prepared.next.zotero_search = state.zotero_search.clone();
        }
        *state = Arc::new(prepared.next);
        *source = prepared.source;
        *groups = prepared.closed_groups;
        drop(state);
        drop(registry);
        self.shared.notify()?;
        if prepared.outcome.is_ok() {
            self.shared.schedule_zotero_children();
        }
        prepared.outcome
    }

    pub(crate) fn open_file(&self, path: &Path, cancel: &Cancellation) -> Result<(), EngineError> {
        self.open_file_id(path, cancel).map(|_| ())
    }

    /// The library chosen by this open, even when it was already warm.
    pub fn open_file_id(&self, path: &Path, cancel: &Cancellation) -> Result<LibraryId, EngineError> {
        cancel.check()?;
        self.check_granted_file(path)?;
        let operation = self.resources.operation.recover_lock();
        let path = std::path::absolute(path).map_err(|_| error(ErrorCode::BadInput))?;
        // A folder of PDFs is read as the `.bib` Ibis keeps in it.
        let asked = path.clone();
        let path = ibis_sources::inspect_io(move || ibis_sources::folder::library_file(&asked))
            .ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
        let Read {
            loaded,
            observation,
            revision,
        } = FILE
            .read(
                Context {
                    cancel,
                    loads: self.file_loads.as_deref(),
                },
                Choice::Open(&path),
            )
            .map_err(source_error)?;
        let library = loaded.library.clone();
        cancel.check()?;
        self.check_granted(&library)?;
        let checked = {
            let registry = self.shared.sources.recover_lock();
            // Attachment probes can require a fresh read of identical bytes.
            // Keep the joined index if the probes also gave the same answer.
            registry.slots.values().any(|slot| {
                slot.path == path
                    && (slot.reusable && revision.as_ref() == Some(&slot.revision)
                        || loaded.kind != LibraryKind::Folder
                            && slot.revision == observation.revision()
                            && slot.loaded.snapshot.fingerprints().full == loaded.snapshot.fingerprints().full)
            }) && self.shared.file_checked(&library)?
        };
        if !checked {
            self.install_file(path, loaded, observation, revision, cancel)?;
        }
        drop(operation);
        Ok(library)
    }
    /// Prepare the read and watch without publishing. Source failures are also
    /// carried to acceptance, so superseded requests cannot change source health.
    pub fn prepare_file_reload(&self, path: &Path, cancel: &Cancellation) -> Result<PreparedFileReload, EngineError> {
        self.prepare_file_reload_expected(path, None, cancel)
    }

    fn prepare_file_reload_expected(
        &self,
        path: &Path,
        expected: Option<(u64, u64)>,
        cancel: &Cancellation,
    ) -> Result<PreparedFileReload, EngineError> {
        cancel.check()?;
        let path = std::path::absolute(path).map_err(|_| error(ErrorCode::BadInput))?;
        let (slot, generation, base, previous, other_owners) = {
            let registry = self.shared.sources.recover_lock();
            let (&id, slot) = registry
                .slots
                .iter()
                .find(|(_, slot)| slot.path == path)
                .ok_or_else(|| error(ErrorCode::NotFound))?;
            if expected.is_some_and(|expected| expected != (id, slot.generation)) {
                return Err(error(ErrorCode::Cancelled));
            }
            (
                id,
                slot.generation,
                self.state()?,
                slot.loaded.library.clone(),
                registry
                    .slots
                    .iter()
                    .any(|(other, other_slot)| *other != id && other_slot.loaded.library == slot.loaded.library),
            )
        };
        let read = (|| {
            let Read {
                loaded, observation, ..
            } = FILE
                .read(
                    Context { cancel, loads: None },
                    Choice::Reload(&path, base.index.snapshot()),
                )
                .map_err(source_error)?;
            cancel.check()?;
            let library = loaded.library.clone();
            let mut next = State::replacement(&base, vec![(info(&loaded), &loaded.snapshot)], |old| {
                !other_owners && old.id == previous
            })?;
            // Canonicalization and native registration can stall. Keep them off
            // the selection lock; callbacks wait for this exact acceptance.
            let (activation, callback) = self.reload_watch_callback(slot, generation.wrapping_add(1));
            let (watch, warning) = if self.watch_files {
                match self.watch(&path, Some(observation.clone()), loaded.snapshot.clone(), callback) {
                    Ok(watch) => (Some(watch), None),
                    Err(_) => (None, Some(WatchWarning::LiveRefreshOff)),
                }
            } else {
                (None, None)
            };
            next.libraries
                .get_mut(&library)
                .ok_or_else(|| error(ErrorCode::Internal))?
                .watch_warning = warning;
            Ok(FileReloadRead {
                loaded,
                observation,
                next,
                watch,
                activation,
            })
        })();
        cancel.check()?;
        Ok(PreparedFileReload {
            origin: Arc::downgrade(&self.shared),
            base,
            slot,
            generation,
            path,
            read,
            cancel: cancel.clone(),
        })
    }

    /// The caller holds its selection guard. Parsing/index/watch setup is done;
    /// any newer accepted publication retires this candidate, including watcher R2.
    pub fn accept_file_reload(&self, prepared: PreparedFileReload) -> Result<(), EngineError> {
        prepared.cancel.check()?;
        if !Weak::ptr_eq(&prepared.origin, &Arc::downgrade(&self.shared)) {
            return Err(error(ErrorCode::BadInput));
        }
        let _operation = self.resources.operation.recover_lock();
        let mut registry = self.shared.sources.recover_lock();
        let slot = registry
            .slots
            .get(&prepared.slot)
            .ok_or_else(|| error(ErrorCode::Cancelled))?;
        if slot.generation != prepared.generation || slot.path != prepared.path {
            return Err(error(ErrorCode::Cancelled));
        }
        let _publication = self.shared.publication.recover_lock();
        let generation = slot.generation.wrapping_add(1);
        let id = prepared.slot;
        prepared.cancel.check()?;
        // Recheck under the state write barrier: direct publishers need no source lock.
        let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
        if !prepared.base.same_publication(&state) {
            return Err(error(ErrorCode::Cancelled));
        }
        let mut read = match prepared.read {
            Ok(read) => read,
            Err(failure) => {
                *state = Arc::new(state.with_failure(&slot.loaded.library, failure)?);
                drop(state);
                self.shared.notify()?;
                return Err(failure);
            }
        };
        // Failed reads may update health while parsing/indexing. A fresh repair
        // clears its own error, while unrelated libraries keep their latest health.
        for (id, info) in &mut read.next.libraries {
            if *id != read.loaded.library
                && let Some(current) = state.libraries.get(id)
            {
                info.refresh_error = current.refresh_error;
                info.refresh_reason = current.refresh_reason;
                info.watch_warning = current.watch_warning;
            }
        }
        read.next.zotero_search = state.zotero_search.clone();
        *state = Arc::new(read.next);
        registry.slots.insert(
            id,
            Slot {
                generation,
                path: prepared.path,
                loaded: Arc::new(read.loaded),
                revision: read.observation.revision(),
                reusable: false,
            },
        );
        drop(state);
        drop(registry);
        let old = {
            let mut watches = self.resources.watches.recover_lock();
            match read.watch {
                Some(watch) => watches.insert(id, watch),
                None => watches.remove(&id),
            }
        };
        // Each candidate has its own one-shot gate, so an abandoned watch with
        // the same next slot generation can never publish another read's data.
        let _ = read.activation.send(());
        drop(old);
        self.shared.notify()?;
        Ok(())
    }

    fn reload_watch_callback(
        &self,
        id: u64,
        generation: u64,
    ) -> (
        mpsc::Sender<()>,
        impl Fn(WatchResult) -> Option<Snapshot> + Send + Sync + 'static,
    ) {
        let (activation, accepted) = mpsc::channel();
        let accepted = Mutex::new(accepted);
        let active = std::sync::OnceLock::new();
        let weak = Arc::downgrade(&self.shared);
        let callback = move |candidate| {
            if !*active.get_or_init(|| accepted.recover_lock().recv().is_ok()) {
                return None;
            }
            weak.upgrade()
                .and_then(|shared| shared.file_changed(id, generation, candidate))
        };
        (activation, callback)
    }

    pub(super) fn install_file(
        &self,
        path: PathBuf,
        mut loaded: LoadedLibrary,
        observation: ibis_sources::SourceSnapshot,
        cached_revision: Option<SourceRevision>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        loaded.snapshot.reuse_unchanged(self.snapshot()?.as_ref());
        let mut registry = self.shared.sources.recover_lock();
        let existing = registry
            .slots
            .iter()
            .find(|(_, slot)| slot.path == path)
            .or_else(|| {
                registry
                    .slots
                    .iter()
                    .find(|(_, slot)| slot.loaded.library == loaded.library)
            })
            .map(|(id, slot)| (*id, slot.generation, slot.loaded.library.clone()));
        if existing.is_none() && registry.slots.len() >= MAX_FILES {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let id = existing.as_ref().map(|entry| entry.0).unwrap_or(registry.next);
        let generation = existing.as_ref().map_or(0, |entry| entry.1.wrapping_add(1));
        let weak = Arc::downgrade(&self.shared);
        let callback = move |candidate| {
            weak.upgrade()
                .and_then(|shared| shared.file_changed(id, generation, candidate))
        };
        let reusable = cached_revision.is_some();
        let revision = cached_revision.unwrap_or_else(|| observation.revision());
        let (watch, watch_warning) = if self.watch_files {
            match self.watch(&path, Some(observation), loaded.snapshot.clone(), callback) {
                Ok(watch) => (Some(watch), None),
                Err(_) => (None, Some(WatchWarning::LiveRefreshOff)),
            }
        } else {
            (None, None)
        };
        let previous = existing.as_ref().map(|entry| entry.2.clone()).filter(|old| {
            *old != loaded.library
                && !registry
                    .slots
                    .iter()
                    .any(|(other, slot)| *other != id && slot.loaded.library == *old)
        });
        let mut library_info = info(&loaded);
        library_info.watch_warning = watch_warning;
        cancel.check()?;
        if let Err(error) = self.shared.install(library_info, &loaded.snapshot, previous) {
            drop(registry);
            drop(watch);
            return Err(error);
        }
        registry.next = registry.next.max(id.wrapping_add(1));
        registry.slots.insert(
            id,
            Slot {
                generation,
                path,
                loaded: Arc::new(loaded),
                revision,
                reusable,
            },
        );
        drop(registry);
        let old = {
            let mut watches = self.resources.watches.recover_lock();
            match watch {
                Some(watch) => watches.insert(id, watch),
                None => watches.remove(&id),
            }
        };
        drop(old);
        cancel.check()
    }
    fn watch(
        &self,
        path: &Path,
        observation: Option<ibis_sources::SourceSnapshot>,
        model: Snapshot,
        callback: impl Fn(WatchResult) -> Option<Snapshot> + Send + Sync + 'static,
    ) -> Result<SourceWatch, SourceError> {
        #[cfg(test)]
        if let Some(before_watch) = self.resources.before_watch.recover_lock().as_ref() {
            before_watch();
        }
        #[cfg(test)]
        if self.resources.fail_watches.load(Ordering::Relaxed) {
            return Err(SourceError::WatchUnavailable);
        }
        SourceWatch::with_library(path, observation, model, Box::new(callback))
    }

    /// Open the library Settings choose. None chosen is an empty library.
    pub fn open_chosen(
        &self,
        source: Option<&crate::settings::LibrarySetting>,
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        source.map_or(Ok(()), |source| {
            crate::picker::open_library(self, source, false, profile, cancel)
        })
    }

    /// How many keys in the open files name entries Ibis has to leave out.
    pub(crate) fn unread_entries(&self) -> usize {
        self.state().map_or(0, |state| {
            let keys = |library: &LibraryInfo| library.duplicate_keys.len() + library.damaged_keys.len();
            state.libraries.values().map(keys).sum()
        })
    }

    /// What the entries of the open files said when Ibis read them, by their key.
    pub(crate) fn entries_said(&self) -> BTreeMap<String, Fingerprint> {
        let registry = self.shared.sources.recover_lock();
        let entries = registry.slots.values().flat_map(|slot| &slot.loaded.entries);
        entries
            .filter_map(|(key, said)| Some((key.strip_prefix("record:")?.to_owned(), said.clone())))
            .collect()
    }

    /// A reference as its library file had it when it was loaded.
    pub(crate) fn source_row(&self, item: &ItemRef) -> Option<SnapshotObject> {
        let registry = self.shared.sources.recover_lock();
        let mut rows = registry
            .slots
            .values()
            .filter_map(|slot| slot.loaded.snapshot.get(item));
        rows.next().cloned()
    }

    /// Whether every library file still is as these references were read from it.
    pub(crate) fn reads_current_files(&self) -> bool {
        self.changed_files().is_empty()
    }

    /// Whether an open library is this file, by whatever path it was named.
    pub(crate) fn reads_from(&self, file: &Path) -> bool {
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let open = self.shared.sources.recover_lock().file_paths();
        let file = real(file);
        open.iter().any(|(path, _)| real(path) == file)
    }

    fn changed_files(&self) -> Vec<PathBuf> {
        let files: Vec<_> = {
            let registry = self.shared.sources.recover_lock();
            let slots = registry.slots.values();
            slots.map(|slot| (slot.path.clone(), slot.revision.clone())).collect()
        };
        let changed = files.into_iter().filter(|(path, revision)| !revision.is_current(path));
        changed.map(|(path, _)| path).collect()
    }

    /// Read the library files that changed again, for an engine that doesn't
    /// watch them. One that can't be read now stays as it was last read.
    pub(crate) fn read_changed_files(&self, cancel: &Cancellation) {
        for path in self.changed_files() {
            if let Ok(reload) = self.prepare_file_reload(&path, cancel)
                && reload.read.is_ok()
            {
                // A newer read of the same file may have come first.
                let _ = self.accept_file_reload(reload);
            }
        }
    }

    /// File watchers publish after a quiet interval. Check the actual source
    /// before a picker writes, while holding the publication barrier that ties
    /// these revisions to the in-memory citation snapshot.
    pub(crate) fn lock_picker_delivery(
        &self,
        items: &[ItemRef],
    ) -> Result<MutexGuard<'_, ()>, crate::citations::SessionError> {
        // File publishers take the registry before taking publication.
        let registry = self.shared.sources.recover_lock();
        let publication = self.shared.publication.lock().map_err(|_| ErrorCode::Internal)?;
        let files: Vec<_> = registry
            .slots
            .values()
            .filter(|slot| items.iter().any(|item| item.library == slot.loaded.library))
            .map(|slot| (slot.path.clone(), slot.revision.clone()))
            .collect();
        drop(registry);
        if files.iter().any(|(path, revision)| !revision.is_current(path)) {
            return Err(crate::citations::SessionError::SnapshotChanged);
        }
        Ok(publication)
    }
    /// Read and publish a named adapter approved by this engine.
    pub fn open_source(
        &self,
        name: &str,
        library: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(LibraryInfo, String), EngineError> {
        cancel.check()?;
        let configured = self.external_sources.get(name).map(|path| path.as_path());
        let adapter =
            integrations::adapter(name, self.built_in_sources.as_deref(), configured).map_err(adapter_error)?;
        let adapter = match &self.source_directory {
            Some(directory) => adapter.with_directory(directory.clone()),
            None => adapter,
        };
        self.open_adapter(adapter, library, cancel)
    }

    /// Read and publish a library, returning the exact published info and the
    /// adapter’s own change token. A change of scope replaces the library read
    /// before, so no earlier handle finds a record in it. A failure publishes
    /// nothing.
    pub fn open_adapter(
        &self,
        adapter: SourceAdapter,
        library: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(LibraryInfo, String), EngineError> {
        cancel.check()?;
        let source = (adapter.name().to_owned(), library.map(str::to_owned));
        let generation = {
            let mut adapters = self.resources.adapters.recover_lock();
            adapters.reads.retain(|_, read| read.strong_count() != 0);
            let oldest = adapters
                .reads
                .values()
                .filter_map(Weak::upgrade)
                .map(|read| *read)
                .min()
                .unwrap_or(adapters.publication);
            adapters.published.retain(|_, publication| *publication > oldest);
            if !adapters.reads.contains_key(&source) && adapters.reads.len() >= MAX_FILES {
                return Err(error(ErrorCode::ResourceLimit));
            }
            let generation = Arc::new(adapters.publication);
            adapters.reads.insert(source.clone(), Arc::downgrade(&generation));
            generation
        };
        let load = adapter
            .read(library, &|| cancel.is_cancelled())
            .map_err(adapter_error)?;
        cancel.check()?;
        let _operation = self.resources.operation.recover_lock();
        let mut adapters = self.resources.adapters.recover_lock();
        let _publication = self.shared.publication.recover_lock();
        cancel.check()?;
        if !adapters
            .reads
            .get(&source)
            .is_some_and(|latest| latest.ptr_eq(&Arc::downgrade(&generation)))
            || adapters
                .published
                .get(&load.loaded.library)
                .is_some_and(|publication| *publication > *generation)
        {
            return Err(error(ErrorCode::Cancelled));
        }
        let mut loaded = load.loaded;
        loaded.snapshot.reuse_unchanged(self.snapshot()?.as_ref());
        let previous = adapters
            .libraries
            .iter()
            .find(|(id, (old, name))| {
                **id != loaded.library && old.name() == adapter.name() && name.as_deref() == library
            })
            .map(|(id, _)| id.clone());
        if previous.is_none()
            && !adapters.libraries.contains_key(&loaded.library)
            && adapters.libraries.len() >= MAX_FILES
        {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let observed = info(&loaded);
        let publication = adapters
            .publication
            .checked_add(1)
            .ok_or_else(|| error(ErrorCode::ResourceLimit))?;
        let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
        let next = State::replacement(&state, vec![(observed.clone(), &loaded.snapshot)], |old| {
            previous.as_ref() == Some(&old.id)
        })?;
        cancel.check()?;
        *state = Arc::new(next);
        drop(state);
        if let Some(previous) = previous {
            adapters.libraries.remove(&previous);
            adapters.published.insert(previous, publication);
        }
        adapters.publication = publication;
        adapters.published.insert(loaded.library.clone(), publication);
        adapters.libraries.insert(loaded.library.clone(), (adapter, source.1));
        self.shared.notify()?;
        Ok((observed, load.token))
    }

    /// Read every adapter library again, or only `library`: a failure keeps
    /// the last good read and reports it in that library's health.
    fn reload_adapters(&self, library: Option<&LibraryId>, cancel: &Cancellation) -> Result<bool, EngineError> {
        let chosen: Vec<_> = self
            .resources
            .adapters
            .recover_lock()
            .libraries
            .iter()
            .filter(|(id, _)| library.is_none_or(|wanted| wanted == *id))
            .map(|(id, (adapter, name))| (id.clone(), adapter.clone(), name.clone()))
            .collect();
        let found = !chosen.is_empty();
        for (id, adapter, name) in chosen {
            if let Err(failure) = self.open_adapter(adapter, name.as_deref(), cancel) {
                if failure.code == ErrorCode::Cancelled {
                    return Err(failure);
                }
                self.shared.failed(&id, failure)?;
                if library.is_some() {
                    return Err(failure);
                }
            }
        }
        Ok(found)
    }

    /// Read every library again, or only `library`, wherever it is kept.
    pub(crate) fn reload_libraries(
        &self,
        library: Option<&LibraryId>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        if let Some(id) = library {
            let web = self.state()?.libraries.get(id).and_then(|info| info.zotero_web);
            return match web {
                Some(web) => self.reload_zotero_web(Some(web), cancel),
                None => self.reload_files(Some(id), cancel),
            };
        }

        self.reload_files(None, cancel)?;
        if self.state()?.libraries.values().any(|info| info.zotero_web.is_some()) {
            self.reload_zotero_web(None, cancel)?;
        }
        Ok(())
    }

    fn reload_files(&self, library: Option<&LibraryId>, cancel: &Cancellation) -> Result<(), EngineError> {
        if self.reload_adapters(library, cancel)? && library.is_some() {
            return Ok(());
        }
        let loaded_zotero = self
            .resources
            .zotero
            .recover_lock()
            .current()
            .iter()
            .any(|loaded| library.is_none_or(|id| *id == loaded.library));
        if loaded_zotero {
            let result = self.read_zotero(true, None, None, cancel);
            if library.is_some() {
                return result;
            }
            if let Err(failure) = result
                && failure.code == ErrorCode::Cancelled
            {
                return Err(failure);
            }
        }
        let state = self.state()?;
        if library.is_some_and(|id| !state.libraries.contains_key(id)) {
            return Err(error(ErrorCode::NotFound));
        }
        let paths: Vec<_> = self
            .shared
            .sources
            .recover_lock()
            .slots
            .iter()
            .filter(|(_, slot)| library.is_none_or(|id| slot.loaded.library == *id))
            .map(|(slot, source)| (*slot, source.generation, source.path.clone()))
            .collect();
        if library.is_some() && paths.is_empty() {
            return Err(error(ErrorCode::SourceUnavailable));
        }
        for (slot, generation, path) in paths {
            let mut reload = Err(error(ErrorCode::Cancelled));
            // A watcher publishing first retires this read, not the person's
            // request: read again, so Reload still ends on what the file holds.
            for _ in 0..MAX_RELOAD_ATTEMPTS {
                cancel.check()?;
                reload = self
                    .prepare_file_reload_expected(&path, Some((slot, generation)), cancel)
                    .and_then(|prepared| self.accept_file_reload(prepared));
                if !matches!(&reload, Err(failure) if failure.code == ErrorCode::Cancelled) {
                    break;
                }
            }
            if let Err(failure) = reload {
                if failure.code == ErrorCode::Cancelled {
                    return Err(failure);
                }
                if library.is_some() {
                    return Err(failure);
                }
            }
        }
        Ok(())
    }
}
impl Engine {
    /// Read the chosen Zotero libraries; `libraries` replaces the choice. A
    /// new choice takes effect only once all its libraries are read, and the
    /// libraries no longer chosen leave in the same publication.
    /// The ids these Zotero libraries have, found without reading any of them.
    pub(super) fn zotero_ids(
        &self,
        libraries: &[ZoteroLibrary],
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Vec<LibraryId>, EngineError> {
        cancel.check()?;
        let source = self.resources.zotero.recover_lock().clone();
        let mut source = source.with_profile(profile.map(str::to_owned));
        let stop = cancel.clone();
        let cancelled = Arc::new(move || stop.is_cancelled());
        #[cfg(test)]
        if let Some(found) = &self.resources.zotero_discovery {
            return source
                .identify_discovered(self.zotero_port(), Ok(found), libraries, cancelled)
                .map_err(zotero_error);
        }
        match self.resources.zotero_port {
            Some(port) => source.identify(port, Err(ZoteroError::Location), libraries, cancelled),
            None => source.identify_native(libraries, cancelled),
        }
        .map_err(zotero_error)
    }

    pub(super) fn read_zotero(
        &self,
        reload: bool,
        libraries: Option<&[ZoteroLibrary]>,
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.read_zotero_observed(reload, libraries, profile, cancel, || Ok(()))?;
        self.shared.schedule_zotero_children();
        Ok(())
    }

    fn better_bibtex(&self) -> bool {
        self.zotero_better_bibtex.unwrap_or_else(|| {
            self.online_settings
                .as_ref()
                .map(|path| crate::settings::load(path))
                .and_then(|loaded| loaded.cites().ok()?.device.zotero_better_bibtex)
                .unwrap_or(true)
        })
    }

    fn read_zotero_observed(
        &self,
        reload: bool,
        libraries: Option<&[ZoteroLibrary]>,
        profile: Option<&str>,
        cancel: &Cancellation,
        mut on_begin: impl FnMut() -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        cancel.check()?;
        let _operation = self.resources.operation.recover_lock();
        let mut source = self.resources.zotero.recover_lock();
        let wanted: Vec<Library> = match libraries {
            Some(libraries) => libraries.to_vec(),
            None => source.libraries(),
        };
        let profile = profile.or(source.profile()).map(str::to_owned);
        let better_bibtex = self.better_bibtex();
        let mut chosen = (source.libraries() != wanted
            || source.profile() != profile.as_deref()
            || source.better_bibtex() != better_bibtex)
            .then(|| {
                source
                    .choosing(&wanted)
                    .map(|new| new.with_profile(profile).with_better_bibtex(better_bibtex))
                    .map_err(|_| error(ErrorCode::BadInput))
            })
            .transpose()?;
        let state = self.state()?;
        let reload = reload || !state.zotero_ready || state.zotero_reread;
        let mut guard_error = None;
        let mut began = false;
        let mut on_full = || {
            if !began {
                if let Err(failure) = on_begin().and_then(|()| self.shared.begin_zotero_read()) {
                    guard_error = Some(failure);
                    return Err(LiveError::Cancelled);
                }
                began = true;
            }
            Ok(())
        };
        let target = chosen.as_mut().unwrap_or(&mut *source);
        let result = ZOTERO.read_local(
            cancel,
            Local {
                source: target,
                reload,
                port: self.resources.zotero_port,
                #[cfg(test)]
                discovery: self.resources.zotero_discovery.as_ref(),
                on_full: &mut on_full,
            },
        );
        if let Some(failure) = guard_error {
            return Err(failure);
        }
        match result {
            Ok(loaded) => {
                cancel.check()?;
                let entries = loaded
                    .iter()
                    .map(|(info, read)| (info.clone(), &read.snapshot))
                    .collect();
                let port = self.zotero_port();
                self.shared.publish(
                    entries,
                    |old| old.kind == LibraryKind::Zotero,
                    Some((target.search_reading(), port)),
                )?;
                if let Some(chosen) = chosen {
                    *source = chosen;
                }
                *self.resources.closed_groups.recover_lock() = source.closed_groups().map(<[_]>::to_vec);
                Ok(())
            }
            Err(failure) => {
                let failure = zotero_error(failure);
                let code = failure.code;
                // Any failed read retires the Zotero copies prepared before it,
                // even when only a new choice failed: its full read already
                // began, and the copy guard does not tell them apart.
                if code != ErrorCode::Cancelled {
                    if !began {
                        on_begin()?;
                        self.shared.begin_zotero_read()?;
                    }
                    // A new choice that fails says nothing about the old one.
                    if chosen.is_none() {
                        for previous in source.current() {
                            let _ = self.shared.failed(&previous.library, failure);
                        }
                    }
                    // Zotero being closed or refusing never blocks citing:
                    // the last successful read stays, and its age shows.
                    self.shared.keep_zotero_read()?;
                }
                Err(failure)
            }
        }
    }
    /// What reads the chosen Zotero libraries' attachments, and the port
    /// Zotero answers on while it runs.
    pub(crate) fn zotero_reading(&self) -> Result<(ibis_sources::zotero_source::ZoteroReading, u16), EngineError> {
        let reading = self.resources.zotero.recover_lock().reading();
        Ok((reading, self.zotero_port()))
    }
    /// [`Self::zotero_reading`] without waiting: `None` while a Zotero read
    /// holds the source, so typing never waits on Zotero. For signals that
    /// only order or mark results.
    pub(crate) fn zotero_reading_now(&self) -> Option<ibis_sources::zotero_source::ZoteroReading> {
        match self.resources.zotero.try_lock() {
            Ok(source) => Some(source.reading()),
            Err(std::sync::TryLockError::Poisoned(source)) => Some(source.into_inner().reading()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
    /// The port Zotero answers on while it runs.
    pub(crate) fn zotero_port(&self) -> u16 {
        self.resources
            .zotero_port
            .unwrap_or(ibis_sources::zotero_source::DEFAULT_PORT)
    }
    /// The Zotero profiles here by name, for a choice while Zotero is closed.
    pub(super) fn zotero_profiles(&self) -> Result<Vec<String>, EngineError> {
        ibis_sources::zotero_source::profiles().map_err(|_| error(ErrorCode::SourceUnavailable))
    }
    /// Group libraries by name. Zotero answers while it runs; a closed Zotero
    /// has only what its last read listed, which never starts another read.
    pub(crate) fn zotero_groups(&self) -> Result<Vec<ZoteroGroup>, EngineError> {
        integrations::groups(self.zotero_port(), || {
            self.resources.closed_groups.recover_lock().clone()
        })
    }
}

impl Shared {
    /// Call only for an accepted Zotero read. The worker owns no source or
    /// publication locks while talking to Zotero and keeps the engine weak.
    fn schedule_zotero_children(self: &Arc<Self>) {
        let mut scheduled = self.zotero_children.recover_lock();
        let Ok(state) = self.state_view() else { return };
        let Some((reading, port)) = state
            .zotero_search
            .as_ref()
            .filter(|(reading, _)| state.zotero_ready && reading.needs_child_inventory())
        else {
            return;
        };
        let expected = Arc::downgrade(reading);
        if scheduled.ptr_eq(&expected) {
            return;
        }
        let reading = reading.clone();
        let port = *port;
        let shared = Arc::downgrade(self);
        if std::thread::Builder::new()
            .name("ibis-zotero-holdings".into())
            .spawn(move || {
                let matches = |state: &State| {
                    state
                        .zotero_search
                        .as_ref()
                        .is_some_and(|(current, _)| Arc::ptr_eq(current, &reading))
                };
                let cancelled = || {
                    shared
                        .upgrade()
                        .and_then(|shared| shared.state_view().ok())
                        .is_none_or(|state| !matches(&state))
                };
                let enriched = (*reading).clone().with_child_inventory(port, &cancelled);
                if let Some(shared) = shared.upgrade() {
                    shared.finish_zotero_children(&reading, enriched, port);
                }
            })
            .is_ok()
        {
            *scheduled = expected;
        }
    }

    fn finish_zotero_children(&self, expected: &Arc<ZoteroReading>, enriched: ZoteroReading, port: u16) {
        let _publication = self.publication.recover_lock();
        let Ok(mut state) = self.state.write() else { return };
        if state
            .zotero_search
            .as_ref()
            .is_some_and(|(reading, _)| Arc::ptr_eq(reading, expected))
        {
            let mut next = (**state).clone();
            next.zotero_search = Some((Arc::new(enriched), port));
            *state = Arc::new(next);
            drop(state);
            let _ = self.notify();
        }
    }

    /// The bytes were checked now even when the warm parse and index still apply.
    fn file_checked(&self, library: &LibraryId) -> Result<bool, EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        let Some(info) = old.libraries.get(library).filter(|info| info.refresh_error.is_none()) else {
            return Ok(false);
        };
        let checked = now_ms();
        if checked != info.updated_at_ms {
            let mut next = (*old).clone();
            if let Some(info) = next.libraries.get_mut(library) {
                info.updated_at_ms = checked;
            }
            *self.state.write().map_err(|_| error(ErrorCode::Internal))? = Arc::new(next);
        }
        Ok(true)
    }

    fn file_changed(&self, id: u64, generation: u64, candidate: WatchResult) -> Option<Snapshot> {
        let mut registry = self.sources.recover_lock();
        let slot = registry.slots.get(&id)?;
        if slot.generation != generation {
            return None;
        }
        let previous = slot.loaded.library.clone();
        match candidate {
            Err(failure) => {
                if failure == SourceError::WatchUnavailable {
                    let _ = self.file_watch_unavailable(&previous);
                } else {
                    // The whole error, so a refresh says why as an open would.
                    let _ = self.failed(&previous, source_error(failure));
                }
                None
            }
            Ok((mut loaded, revision)) => {
                if let Ok(state) = self.state_view() {
                    loaded.snapshot.reuse_unchanged(state.index.snapshot());
                }
                let remove = (previous != loaded.library
                    && !registry
                        .slots
                        .iter()
                        .any(|(other, slot)| *other != id && slot.loaded.library == previous))
                .then_some(previous.clone());
                match self.install(info(&loaded), &loaded.snapshot, remove) {
                    Ok(()) => {
                        let installed = loaded.snapshot.clone();
                        let slot = registry.slots.get_mut(&id)?;
                        slot.loaded = Arc::new(loaded);
                        slot.revision = revision;
                        slot.reusable = false;
                        Some(installed)
                    }
                    Err(failure) => {
                        let _ = self.failed(&previous, failure.code);
                        None
                    }
                }
            }
        }
    }

    fn file_watch_unavailable(&self, library: &LibraryId) -> Result<(), EngineError> {
        let _publication = self.publication.recover_lock();
        let old = self.state_view()?;
        // No source observation completed: observers must not advance their
        // successful-check time just because watch health changed.
        let mut next = old.with_failure(library, error(ErrorCode::SourceUnavailable))?;
        next.libraries
            .get_mut(library)
            .ok_or_else(|| error(ErrorCode::NotFound))?
            .watch_warning = Some(WatchWarning::LiveRefreshOff);
        *self.state.write().map_err(|_| error(ErrorCode::Internal))? = Arc::new(next);
        self.notify()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn late_holdings_cannot_replace_a_newer_zotero_inventory() {
        let engine = Engine::new().unwrap();
        let source = ZoteroSource::default();
        let earlier = Arc::new(source.search_reading());
        let current = Arc::new(source.search_reading());
        let ready = |reading, port| {
            let mut state = (*engine.state().unwrap()).clone();
            state.zotero_search = Some((reading, port));
            state.zotero_ready = true;
            *engine.shared.state.write().unwrap() = Arc::new(state);
        };
        ready(earlier.clone(), 1);
        ready(current.clone(), 2);

        engine
            .shared
            .finish_zotero_children(&earlier, source.search_reading(), 1);
        let published = engine.state().unwrap();
        let (reading, port) = published.zotero_search.as_ref().unwrap();
        assert!(Arc::ptr_eq(reading, &current));
        assert_eq!(*port, 2);
    }

    #[test]
    fn incompatible_newer_zotero_schema_names_only_the_fixed_table_in_json() {
        let failure = zotero_error(ibis_sources::zotero_source::ZoteroError::Closed(
            ibis_sources::zotero_source::ClosedError::TooNew {
                table: ZoteroTable::FieldsCombined,
            },
        ));
        assert_eq!(
            serde_json::to_value(failure).unwrap(),
            serde_json::json!({
                "code":"newer-format", "detail":{"table":"fieldsCombined"},
                "message":{"id":"error-newer-format","args":{}},
                "recovery":{"action":"upgrade-ibis"},"focus":"recovery-action"
            })
        );
    }

    #[test]
    fn a_library_read_that_ran_out_of_time_says_so_instead_of_asking_for_a_download() {
        let failure = source_error(SourceError::TimedOut);
        assert_eq!(failure.code, ErrorCode::SourceUnavailable);
        assert_eq!(failure.reason, Some(ibis_core::contract::ErrorReason::FileReadTimeout));
        for load in [
            crate::library::LoadError::File(failure),
            crate::library::LoadError::FileRefresh(failure),
        ] {
            assert_eq!(load.message_id(), "app-library-file-timed-out");
            assert!(!load.to_string().contains("online-only"), "{load}");
        }
    }

    #[test]
    fn each_library_read_failure_has_its_own_words() {
        use ibis_core::contract::ErrorReason;
        for (failure, reason, id) in [
            (
                SourceError::OnlineOnly,
                Some(ErrorReason::OnlineOnlyFile),
                "app-library-file-online-only",
            ),
            (
                SourceError::Changing,
                Some(ErrorReason::FileChanging),
                "app-library-file-changing",
            ),
            (
                SourceError::PermissionDenied,
                Some(ErrorReason::FilePermission),
                "app-library-file-permission",
            ),
            (
                SourceError::Missing,
                Some(ErrorReason::MissingFile),
                "app-library-file-moved",
            ),
            (SourceError::Unavailable, None, "app-library-file-unavailable"),
        ] {
            let engine = source_error(failure);
            assert_eq!(engine.code, ErrorCode::SourceUnavailable, "{failure:?}");
            assert_eq!(engine.reason, reason, "{failure:?}");
            for load in [
                crate::library::LoadError::File(engine),
                crate::library::LoadError::FileRefresh(engine),
            ] {
                assert_eq!(load.message_id(), id, "{failure:?}");
                assert_eq!(
                    load.to_string().contains("download"),
                    failure == SourceError::OnlineOnly,
                    "{load}"
                );
            }
        }
    }

    use super::*;

    pub(crate) fn invented_profiles(home: &Path, port: u16) -> impl Fn() -> Result<Engine, EngineError> {
        invented_home(home, port, &["library", "other"])
    }

    /// A Zotero profile for each folder in `home`; the first has the library.
    fn invented_home(home: &Path, port: u16, folders: &[&str]) -> impl Fn() -> Result<Engine, EngineError> {
        use ibis_sources::zotero_source::discovery::{DiscoveryRoots, Platform, discover};

        let data = home.join(folders[0]);
        let registry = home.join(".zotero/zotero");
        let mut ini = String::new();
        for (index, folder) in folders.iter().enumerate() {
            let path = &home.join(folder);
            let name = &format!("Invented {folder}");
            let profile = registry.join(name);
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::create_dir_all(path).unwrap();
            let prefs = format!(
                "user_pref(\"extensions.zotero.dataDir\", {});\nuser_pref(\"extensions.zotero.useDataDir\", true);\n",
                serde_json::to_string(path).unwrap()
            );
            std::fs::write(profile.join("prefs.js"), prefs).unwrap();
            ini.push_str(&format!("[Profile{index}]\nName={name}\nIsRelative=1\nPath={name}\n"));
        }
        std::fs::write(registry.join("profiles.ini"), ini).unwrap();
        let found = Arc::new(discover(&DiscoveryRoots::new(Platform::Linux, home.into(), None)));
        let path = data.join("zotero.sqlite");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(include_str!("../../../ibis-sources/fixtures/zotero/closed/schema.sql"))
            .unwrap();
        db.execute_batch(include_str!(
            "../../../ibis-sources/fixtures/zotero/closed/zotero10.sql"
        ))
        .unwrap();
        db.execute_batch("UPDATE itemDataValues SET value='Closed Zirconium' WHERE valueID=1")
            .unwrap();
        drop(db);
        move || -> Result<Engine, EngineError> {
            let mut engine = Engine::with_zotero_port(port)?;
            Arc::get_mut(&mut engine.resources).unwrap().zotero_discovery = Some(found.clone());
            Ok(engine)
        }
    }

    /// Signs the Zotero profile in `folder` in to the account `user`.
    pub(crate) fn sign_in(home: &Path, folder: &str, user: i64) {
        let db = rusqlite::Connection::open(home.join(folder).join("zotero.sqlite")).unwrap();
        db.execute_batch(&format!(
            "CREATE TABLE settings(setting TEXT,key TEXT,value,PRIMARY KEY(setting,key));
             INSERT INTO settings VALUES('account','userID',{user});"
        ))
        .unwrap();
    }

    #[test]
    fn closed_profiles_require_a_choice() {
        let home = crate::test_support::scratch().unwrap();
        // Port zero exercises the unreachable path without contacting a running app.
        let new = invented_profiles(home.path(), 0);
        let engine = new().unwrap();
        let cancel = Cancellation::default();
        let libraries = [Library::User, Library::Group(4321)];
        let open = |profile| engine.read_zotero(false, Some(&libraries), profile, &cancel);
        assert_eq!(open(None).unwrap_err().reason, Some(ErrorReason::ZoteroProfileNeeded));
        assert!(engine.snapshot().unwrap().objects().is_empty());
        open(Some("Invented library")).unwrap();
        let listed = engine.libraries().unwrap().libraries;
        assert_eq!(listed.len(), 2);
        assert_eq!(engine.zotero_groups().unwrap()[0].id, 4321);
    }

    #[test]
    fn a_granted_group_opens_without_reading_the_other_zotero_libraries() {
        let server = zotero_fixture::Server::new();
        let host = Engine::with_zotero_port(server.port).unwrap();
        let cancel = Cancellation::default();
        // Group 99 is not in this Zotero.
        let libraries = [Library::User, Library::Group(7), Library::Group(99)];
        let ids = host.zotero_ids(&libraries, None, &cancel).unwrap();
        assert!(server.requests.lock().unwrap().is_empty());
        let chosen = crate::settings::ZoteroLibraries::new(libraries.to_vec()).unwrap();
        let chosen = crate::settings::LibrarySetting::Zotero(chosen);
        let engine = host
            .open_granted(&chosen, &[ids[1].clone()].into(), None, &cancel)
            .unwrap();
        let open: Vec<_> = engine.state().unwrap().libraries.keys().cloned().collect();
        assert_eq!(open, [ids[1].clone()]);
        let search = serde_json::from_value(json!({"query":"atlas"})).unwrap();
        engine.search(&search, &cancel).unwrap();
        let requests = server.requests.lock().unwrap();
        assert!(requests.iter().any(|line| line.contains("groups/7/")));
        for off in ["groups/99/", "users/0/items"] {
            assert!(!requests.iter().any(|line| line.contains(off)), "{requests:?}");
        }
        // The app's own engine opened, searched and indexed nothing.
        assert!(host.state().unwrap().libraries.is_empty());
        assert!(host.shared.search_content.recover_lock().is_none());
    }

    #[test]
    fn a_granted_group_is_known_before_one_of_several_closed_profiles_is_read() {
        let home = crate::test_support::scratch().unwrap();
        // Port zero exercises the unreachable path without contacting a running app.
        let host = invented_profiles(home.path(), 0)().unwrap();
        sign_in(home.path(), "library", 4242);
        let cancel = Cancellation::default();
        let libraries = [Library::User, Library::Group(4321)];
        let profile = Some("Invented library");
        let ids = host.zotero_ids(&libraries, profile, &cancel).unwrap();
        assert_eq!(
            host.zotero_ids(&libraries, None, &cancel).unwrap_err().reason,
            Some(ErrorReason::ZoteroProfileNeeded)
        );
        let chosen = crate::settings::ZoteroLibraries::new(libraries.to_vec()).unwrap();
        let chosen = crate::settings::LibrarySetting::Zotero(chosen);
        let open = |granted: &BTreeSet<LibraryId>| host.open_granted(&chosen, granted, profile, &cancel);
        let listed = |engine: &Engine| {
            engine
                .state()
                .unwrap()
                .libraries
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>()
        };
        let group = BTreeSet::from([ids[1].clone()]);
        assert_eq!(listed(&open(&group).unwrap()), group);
        // The ids are those the whole read gives.
        host.read_zotero(false, Some(&libraries), profile, &cancel).unwrap();
        assert_eq!(listed(&host), ids.into_iter().collect());
        let elsewhere = BTreeSet::from([LibraryId::digest(b"invented other profile")]);
        assert_eq!(
            open(&elsewhere).err().unwrap().reason,
            Some(ErrorReason::ShortcutsPermission)
        );
    }

    #[test]
    fn a_grant_in_one_zotero_profile_opens_nothing_in_another() {
        let home = crate::test_support::scratch().unwrap();
        let new = invented_profiles(home.path(), 0);
        let file = |folder: &str| home.path().join(folder).join("zotero.sqlite");
        std::fs::copy(file("library"), file("other")).unwrap();
        let cancel = Cancellation::default();
        let libraries = [Library::User, Library::Group(4321)];
        let chosen = crate::settings::ZoteroLibraries::new(libraries.to_vec()).unwrap();
        let chosen = crate::settings::LibrarySetting::Zotero(chosen);
        let (one, other) = (Some("Invented library"), Some("Invented other"));
        let refused = Some(ErrorReason::ShortcutsPermission);
        let host = new().unwrap();
        let ids = |profile| {
            let ids = host.zotero_ids(&libraries, profile, &cancel);
            ids.map(BTreeSet::from_iter).map_err(|error| error.reason)
        };
        let open = |granted: &BTreeSet<LibraryId>, profile| {
            let opened = host.open_granted(&chosen, granted, profile, &cancel);
            opened.map(|_| ()).map_err(|error| error.reason)
        };
        let read = |engine: &Engine, profile| {
            let read = engine.read_zotero(false, Some(&libraries), profile, &cancel);
            read.map_err(|error| error.reason)
        };
        let listed =
            |engine: &Engine| -> BTreeSet<LibraryId> { engine.state().unwrap().libraries.keys().cloned().collect() };

        // Without an account the two have the same ids, so a grant opens neither.
        // Ibis itself still reads both.
        let (first, second) = (new().unwrap(), new().unwrap());
        read(&first, one).unwrap();
        read(&second, other).unwrap();
        let alike = listed(&first);
        assert_eq!((alike.len(), &alike), (2, &listed(&second)));
        for profile in [one, other] {
            assert_eq!(ids(profile), Err(refused));
            assert_eq!(open(&alike, profile), Err(refused));
        }

        sign_in(home.path(), "library", 4242);
        assert_eq!(ids(other), Err(refused));
        sign_in(home.path(), "other", 4243);
        let granted = ids(one).unwrap();
        assert!(granted.is_disjoint(&ids(other).unwrap()));
        assert_eq!(open(&granted, one), Ok(()));
        assert_eq!(open(&granted, other), Err(refused));

        // The other profile is there by the time the libraries are read.
        let late = new().unwrap();
        late.resources.only(Arc::new(granted.clone()));
        assert_eq!(read(&late, other), Err(refused));
        assert!(listed(&late).is_empty());
        assert_eq!(read(&late, one), Ok(()));
        assert_eq!(listed(&late), granted);
    }

    #[test]
    fn sharing_off_reads_the_chosen_database_and_recovers_in_place() {
        let home = crate::test_support::scratch().unwrap();
        let path = home.path().join("library/zotero.sqlite");
        let server = zotero_fixture::Server::new();
        let engine = invented_profiles(home.path(), server.port);
        let cancel = Cancellation::default();
        let open = |profile| json!({"action":"open-zotero","profile":profile});
        let refusal = Some(ErrorReason::ZoteroSharingOff);
        server.sharing_off.store(true, Ordering::SeqCst);
        let empty = engine().unwrap();
        assert_eq!(
            empty
                .dispatch(Method::Libraries, &open("Invented other"), &cancel)
                .unwrap_err()
                .reason,
            Some(ErrorReason::ZoteroProfileNeeded)
        );
        assert!(empty.snapshot().unwrap().objects().is_empty());
        // Zotero's switch is the way out of a file Ibis cannot read.
        let database = std::fs::read(&path).unwrap();
        std::fs::write(&path, "damaged").unwrap();
        let failed = empty.dispatch(Method::Libraries, &open("Invented library"), &cancel);
        assert_eq!(failed.unwrap_err().reason, refusal);
        std::fs::write(&path, database).unwrap();

        let engine = engine().unwrap();
        engine
            .dispatch(Method::Libraries, &open("Invented library"), &cancel)
            .unwrap();
        let listed = || engine.libraries().unwrap().libraries.remove(0);
        assert_eq!(listed().refresh_reason, None);
        assert_eq!(
            listed().zotero_read,
            Some(ibis_core::contract::diagnostics::ZoteroRead::Closed)
        );
        assert!(listed().capabilities.contains(&SourceCapability::AttachmentText));
        let hits = |query: &str| {
            let reply = engine
                .dispatch(Method::Search, &json!({"query": query}), &cancel)
                .unwrap();
            reply.data["hits"].as_array().unwrap().len()
        };
        let refresh = |reload| {
            let prepared = engine.prepare_zotero_reload(reload, None, None, &cancel).unwrap();
            engine.accept_zotero_reload(prepared)
        };
        assert_eq!(hits("Zirconium"), 1);

        // What Zotero saves next is read at the next refresh.
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("UPDATE itemDataValues SET value='Closed Yttrium' WHERE valueID=1")
            .unwrap();
        drop(db);
        refresh(false).unwrap();
        assert_eq!((hits("Yttrium"), hits("Zirconium")), (1, 0));

        server.malformed_response.store(true, Ordering::SeqCst);
        assert!(refresh(true).is_err());
        assert!(listed().refresh_error.is_some());
        assert_ne!(listed().refresh_reason, refusal);
        assert_eq!(hits("Yttrium"), 1);

        server.malformed_response.store(false, Ordering::SeqCst);
        server.sharing_off.store(false, Ordering::SeqCst);
        *server.title.lock().unwrap() = "Current live atlas".into();
        refresh(true).unwrap();
        assert_eq!(listed().refresh_error, None);
        assert_eq!((hits("Current live"), hits("Yttrium")), (1, 0));
    }

    /// The picker checks often. Only a changed file costs a whole read, with
    /// Zotero closed and with its sharing off.
    #[test]
    fn an_unchanged_database_is_not_read_again_by_a_check() {
        let server = zotero_fixture::Server::new();
        server.sharing_off.store(true, Ordering::SeqCst);
        // Nothing answers on port zero. A lone profile needs no question about whose it is.
        for (port, folders) in [(0, 1), (0, 2), (server.port, 1), (server.port, 2)] {
            let home = crate::test_support::scratch().unwrap();
            let engine = invented_home(home.path(), port, &["library", "other"][..folders])().unwrap();
            let cancel = Cancellation::default();
            engine
                .read_zotero(false, Some(&[Library::User]), Some("Invented library"), &cancel)
                .unwrap();
            let cache = picker::Cache::default();
            let check = || {
                let check = cache.check(&engine, &cancel, true, true).unwrap();
                if let Some(read) = check.read {
                    engine.accept_zotero_reload(read).unwrap();
                }
                (check.full, check.healthy)
            };
            assert_eq!((check(), check()), ((false, true), (false, true)), "{port} {folders}");
            let db = rusqlite::Connection::open(home.path().join("library/zotero.sqlite")).unwrap();
            db.execute_batch("UPDATE itemDataValues SET value='Closed Yttrium' WHERE valueID=1")
                .unwrap();
            drop(db);
            assert_eq!((check(), check()), ((true, true), (false, true)), "{port} {folders}");
        }
    }

    /// The citation left unfinished in the last run must not keep this one on
    /// the copy, which cannot search attachments.
    #[test]
    fn a_library_kept_from_the_last_run_is_read_whole_beside_a_citation() {
        let home = crate::test_support::scratch().unwrap();
        let engine = invented_home(home.path(), 0, &["library"])().unwrap();
        let cancel = Cancellation::default();
        let kept = engine
            .resources
            .zotero
            .recover_lock()
            .choosing(&[Library::User])
            .unwrap();
        engine
            .read_zotero(false, Some(&[Library::User]), None, &cancel)
            .unwrap();
        // Its references are known, and nothing was read in this run.
        *engine.resources.zotero.recover_lock() = kept;
        let cache = picker::Cache::default();
        let check = cache.check(&engine, &cancel, false, true).unwrap();
        assert!(check.healthy && !check.full);
        engine.accept_zotero_reload(check.read.unwrap()).unwrap();
        assert_eq!(
            engine.resources.zotero.recover_lock().mode(),
            Some(ibis_sources::zotero_source::ZoteroMode::Closed)
        );
    }

    #[test]
    fn a_warm_file_check_advances_its_successful_read_time_without_reparsing() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("synthetic.bib");
        std::fs::write(&path, "@article{demo,title={Synthetic widgets}}").unwrap();
        let loads = Arc::new(ibis_sources::FileLoads::default());
        let engine = Engine::new().unwrap().with_file_loads(loads.clone());
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let first = engine.libraries().unwrap().libraries.remove(0);
        let item = engine.snapshot().unwrap().objects()[0].object.id().clone();
        let cite = json!({"items":[{"item":item}], "output":{"kind":"preset","name":"pandoc"}});
        let receipt = |engine: &Engine| {
            engine.dispatch(Method::Cite, &cite, &cancel).unwrap().data["receipt"]["sources"][0]["last_successful_read_ms"]
                .as_u64().unwrap()
        };
        assert_eq!(receipt(&engine), first.updated_at_ms);
        std::thread::sleep(std::time::Duration::from_millis(20));
        engine.open_file(&path, &cancel).unwrap();
        let second = engine.libraries().unwrap().libraries.remove(0);
        assert!(second.updated_at_ms > first.updated_at_ms);
        assert_eq!(receipt(&engine), second.updated_at_ms);
        assert_eq!(second.revision, first.revision);
        assert_eq!(loads.parses(), 1);
    }

    #[test]
    fn a_library_with_pdf_links_is_read_again_only_when_a_linked_file_changes() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("synthetic.bib");
        let library = |title: &str| {
            format!(
                "@article{{one,title={{{title}}},file={{one.pdf}}}}\n\
                 @article{{two,title={{Invented gears}},file={{two.pdf}}}}\n\
                 @article{{three,title={{Invented springs}},file={{three.pdf}}}}\n"
            )
        };
        std::fs::write(&path, library("Synthetic widgets")).unwrap();
        let loads = Arc::new(ibis_sources::FileLoads::default());
        let cancel = Cancellation::default();
        // Each open is a new connection, as when the picker follows the window.
        let availability = || {
            let engine = Engine::new().unwrap().with_file_loads(loads.clone());
            engine.open_file(&path, &cancel).unwrap();
            let snapshot = engine.snapshot().unwrap();
            let mut found: Vec<_> = snapshot
                .objects()
                .iter()
                .filter_map(|item| match &item.object {
                    LibraryObject::Attachment(attachment) => {
                        Some((attachment.parent.clone().unwrap().key, attachment.availability))
                    }
                    _ => None,
                })
                .collect();
            found.sort_by(|left, right| left.0.cmp(&right.0));
            found
        };
        let broken = Availability::BrokenLink;
        let on_disk = Availability::OnDisk;
        let three = |one, two, three| {
            vec![
                ("record:one".to_owned(), one),
                ("record:three".to_owned(), three),
                ("record:two".to_owned(), two),
            ]
        };
        assert_eq!(availability(), three(broken, broken, broken));
        assert_eq!(availability(), three(broken, broken, broken));
        assert_eq!(loads.parses(), 1);
        std::fs::write(dir.path().join("two.pdf"), b"%PDF-1.4 invented").unwrap();
        assert_eq!(availability(), three(broken, on_disk, broken));
        assert_eq!(loads.parses(), 2);
        // One entry edited while another's file appears: unchanged entries
        // are reused from the last read, their attachments asked again.
        std::fs::write(&path, library("Synthetic levers")).unwrap();
        std::fs::write(dir.path().join("three.pdf"), b"%PDF-1.4 invented").unwrap();
        assert_eq!(availability(), three(broken, on_disk, on_disk));
        assert_eq!(availability(), three(broken, on_disk, on_disk));
        assert_eq!(loads.parses(), 3);
    }

    #[test]
    fn readable_file_still_returns_results_when_watch_creation_fails() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("synthetic.bib");
        std::fs::write(&path, "@article{demo,title={Synthetic widgets},year={2026}}\n").unwrap();
        let engine = Engine::new().unwrap();
        engine.resources.fail_watches.store(true, Ordering::Relaxed);
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let result = engine
            .dispatch(Method::Search, &json!({"query":"widgets"}), &cancel)
            .unwrap();
        assert_eq!(result.exit_code, ExitCode::Ok);
        assert_eq!(result.data["hits"].as_array().unwrap().len(), 1);
        assert_eq!(
            engine.libraries().unwrap().libraries[0].watch_warning,
            Some(WatchWarning::LiveRefreshOff)
        );
        assert!(engine.resources.watches.recover_lock().is_empty());
        let listed = engine
            .dispatch(Method::Libraries, &json!({"action":"list"}), &cancel)
            .unwrap();
        assert_eq!(listed.exit_code, ExitCode::Ok);
        assert_eq!(listed.data["libraries"][0]["watch_warning"], "live-refresh-off");
        let cited = engine
            .cite_keys_checked(
                &KeyCitationRequest {
                    keys: vec!["demo".into()],
                    output: OutputSpec::Key {
                        syntax: "pandoc".into(),
                        command: None,
                    },
                    form: CitationForm::Normal,
                    strict: false,
                    output_locale: None,
                    keep_order: false,
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(
            DispatchResult::citation(cited, 1, &OutputSpec::Preset { name: "pandoc".into() })
                .unwrap()
                .wire()
                .unwrap()
                .text
                .as_deref(),
            Some("[@demo]")
        );
        engine.reload_libraries(None, &cancel).unwrap();
        assert_eq!(
            engine.libraries().unwrap().libraries[0].watch_warning,
            Some(WatchWarning::LiveRefreshOff)
        );
    }
    #[test]
    fn old_callbacks_cannot_replace_new_data_and_equal_hash_updates_still_replace_owner() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("synthetic.bib");
        let write = |title: &str| std::fs::write(&path, format!("@article{{demo,title={{{title}}}}}\n")).unwrap();
        write("Original");
        let (old, old_source) = ibis_sources::load_file_snapshot(&path, &|| false).unwrap();
        let engine = Engine::new().unwrap();
        let cancel = Cancellation::default();
        engine.open_file(&path, &cancel).unwrap();
        let (id, generation) = engine
            .shared
            .sources
            .recover_lock()
            .slots
            .iter()
            .map(|(id, slot)| (*id, slot.generation))
            .next()
            .unwrap();
        write("Replacement");
        engine.open_file(&path, &cancel).unwrap();
        let fresh = engine.snapshot().unwrap().fingerprints().clone();
        assert!(
            engine
                .shared
                .file_changed(id, generation, Ok((old, old_source.revision())))
                .is_none()
        );
        assert_eq!(engine.snapshot().unwrap().fingerprints(), &fresh);
        let (generation, prior, revision) = {
            let registry = engine.shared.sources.recover_lock();
            let slot = registry.slots.get(&id).unwrap();
            (slot.generation, slot.loaded.clone(), slot.revision.clone())
        };
        let mut same = (*prior).clone();
        same.warnings = vec![
            ibis_sources::SourceWarning {
                code: ibis_sources::WarningCode::Field,
                line: None,
                key: None,
                entry: None,
                cause: None,
                field: None,
            };
            MAX_WARNING_DETAILS + 1
        ];
        let prepared_index = engine.state().unwrap().index.clone();
        assert!(
            engine
                .shared
                .file_changed(id, generation, Ok((same, revision)))
                .is_some()
        );
        assert!(Arc::ptr_eq(&prepared_index, &engine.state().unwrap().index));
        let libraries = engine.libraries().unwrap();
        assert_eq!(libraries.libraries[0].warnings.len(), MAX_WARNING_DETAILS);
        assert_eq!(libraries.libraries[0].warnings_total, MAX_WARNING_DETAILS + 1);
        assert_eq!(engine.snapshot().unwrap().fingerprints(), &fresh);
        let registry = engine.shared.sources.recover_lock();
        assert!(!Arc::ptr_eq(&registry.slots[&id].loaded, &prior));
        drop(registry);
        let handles = Arc::downgrade(&engine.resources);
        let publication = engine.shared.clone();
        drop(engine);
        assert!(
            handles.upgrade().is_none(),
            "publication readers cannot retain source handles"
        );
        assert!(publication.state_view().is_ok());
    }
}

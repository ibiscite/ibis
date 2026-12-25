//! The host shares bounded immutable Zotero publications. Each picker owns
//! its selection, citation registry, health and acceptance of refreshes.
use super::*;
use crate::settings::{self, LibrarySetting};
use ibis_sources::zotero_local::api::{Presence, presence};
use ibis_sources::zotero_source::ZoteroMode;
use std::io::Read;
use std::sync::{TryLockError, Weak};
use std::time::{Duration, Instant};

const FILE: &str = "zotero-local.json";
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const PUBLICATIONS: usize = 4;

#[derive(Clone, PartialEq, Eq)]
struct Key {
    settings: PathBuf,
    port: u16,
    fixed_profile: Option<LibraryId>,
    profile: Option<String>,
    better_bibtex: bool,
    libraries: Vec<Library>,
}

impl Key {
    fn new(engine: &Engine, libraries: &[Library], profile: Option<&str>) -> Option<Self> {
        Some(Self {
            settings: engine.online_settings.clone()?,
            port: engine.zotero_port(),
            fixed_profile: engine.resources.fixed_profile.clone(),
            profile: profile.map(str::to_owned),
            better_bibtex: engine.better_bibtex(),
            libraries: libraries.to_vec(),
        })
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    loading: Mutex<Vec<(Key, Weak<Mutex<()>>)>>,
    writing: Mutex<()>,
    latest: Mutex<Vec<Arc<Publication>>>,
}

struct Publication {
    at: Instant,
    restored: bool,
    key: Key,
    state: Arc<State>,
    source: ZoteroSource,
}

pub(crate) struct Check {
    pub(crate) read: Option<PreparedZoteroReload>,
    pub(crate) full: bool,
    pub(crate) healthy: bool,
    pub(crate) observed: bool,
}

// Only mapped references, collections, tags and their library metadata.
// Never persist the reader, child text, attachment paths or API credentials.
#[derive(Serialize, Deserialize)]
struct Saved {
    profile: Option<String>,
    better_bibtex: bool,
    libraries: Vec<LibraryInfo>,
    snapshot: Arc<Snapshot>,
}

impl Cache {
    pub(crate) fn preload(&self, engine: &Engine, path: &Path) {
        let loaded = settings::load(path);
        let Ok(choice) = loaded.cites() else { return };
        let Some(LibrarySetting::Zotero(libraries)) = &choice.portable.library else {
            return;
        };
        if choice.portable.search_library() {
            let key = Key {
                settings: path.to_path_buf(),
                port: engine.zotero_port(),
                fixed_profile: engine.resources.fixed_profile.clone(),
                profile: choice.device.zotero_profile.clone(),
                better_bibtex: choice.device.zotero_better_bibtex.unwrap_or(true),
                libraries: libraries.libraries().to_vec(),
            };
            self.restore(engine, &key);
        }
    }

    fn restore(&self, engine: &Engine, key: &Key) {
        if self.matching(key).is_none()
            && let Some(saved) = Publication::load(engine, key)
        {
            let mut latest = self.latest.recover_lock();
            if !latest.iter().any(|entry| entry.key == *key) {
                latest.push(Arc::new(saved));
                latest.truncate(PUBLICATIONS);
            }
        }
    }

    fn gate(&self, key: &Key) -> Arc<Mutex<()>> {
        let mut loading = self.loading.recover_lock();
        loading.retain(|(_, gate)| gate.strong_count() > 0);
        if let Some(gate) = loading
            .iter()
            .find(|(current, _)| current == key)
            .and_then(|(_, gate)| gate.upgrade())
        {
            return gate;
        }
        let gate = Arc::new(Mutex::new(()));
        loading.push((key.clone(), Arc::downgrade(&gate)));
        gate
    }

    /// Join a cold read of this exact selection. Reload starts a new read
    /// even if an obsolete worker still holds the gate.
    pub(crate) fn open(
        self: &Arc<Self>,
        engine: &mut Engine,
        libraries: &[Library],
        profile: Option<&str>,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<bool, EngineError> {
        cancel.check()?;
        let started = Instant::now();
        let key = Key::new(engine, libraries, profile).ok_or(ErrorCode::Internal)?;
        let gate = (!reload).then(|| self.gate(&key));
        let _loading = if let Some(gate) = &gate {
            if self.use_snapshot(engine, libraries, profile) {
                return Ok(true);
            }
            let guard = loop {
                cancel.check()?;
                match gate.try_lock() {
                    Ok(guard) => break guard,
                    Err(TryLockError::Poisoned(error)) => break error.into_inner(),
                    Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
                }
            };
            self.restore(engine, &key);
            if self.use_snapshot(engine, libraries, profile) {
                return Ok(true);
            }
            Some(guard)
        } else {
            None
        };
        engine.read_zotero(reload, Some(libraries), profile, cancel)?;
        cancel.check()?;
        self.remember(engine, started);
        Ok(false)
    }

    /// Read what Zotero holds now, from the saved copy on when there is one.
    /// The copy itself is the app's to replace.
    pub(crate) fn read_current(
        &self,
        engine: &mut Engine,
        libraries: &[Library],
        profile: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let key = Key::new(engine, libraries, profile).ok_or(ErrorCode::Internal)?;
        self.restore(engine, &key);
        if !self.use_snapshot(engine, libraries, profile) {
            return engine.read_zotero(false, Some(libraries), profile, cancel);
        }
        let check = self.check(engine, cancel, true, true)?;
        if let Some(read) = check.read {
            engine.accept_zotero_reload(read)?;
        }
        if check.healthy {
            Ok(())
        } else {
            Err(ErrorCode::SourceUnavailable.into())
        }
    }

    /// Take a matching publication without waiting for a reader or disk preload.
    pub(crate) fn use_snapshot(&self, engine: &mut Engine, libraries: &[Library], profile: Option<&str>) -> bool {
        let Some(saved) = Key::new(engine, libraries, profile).and_then(|key| self.matching(&key)) else {
            return false;
        };
        engine.shared = Arc::new(Shared::new(saved.state.clone()));
        *engine.resources.zotero.recover_lock() = saved.source.clone();
        *engine.resources.closed_groups.recover_lock() = saved.source.closed_groups().map(<[_]>::to_vec);
        engine.shared.schedule_zotero_children();
        true
    }

    /// Take what another opening read since this one did. False with nothing newer.
    pub(crate) fn use_newer(&self, engine: &mut Engine, libraries: &[Library], profile: Option<&str>) -> bool {
        let newer = Key::new(engine, libraries, profile)
            .and_then(|key| self.matching(&key))
            .is_some_and(|saved| {
                engine
                    .state()
                    .is_ok_and(|state| !Arc::ptr_eq(&state.accepted, &saved.state.accepted))
            });
        newer && self.use_snapshot(engine, libraries, profile)
    }

    fn matching(&self, key: &Key) -> Option<Arc<Publication>> {
        self.latest
            .recover_lock()
            .iter()
            .find(|saved| saved.key == *key)
            .cloned()
    }

    /// Stage health and data against the exact publication the check started
    /// from. A failed full read leaves the last complete selection searchable.
    pub(crate) fn check(
        &self,
        engine: &Engine,
        cancel: &Cancellation,
        whole: bool,
        within_budget: bool,
    ) -> Result<Check, EngineError> {
        let base = engine.state()?;
        let source = engine.resources.zotero.recover_lock().clone();
        // A copy kept from an earlier run has no attachments. Its first read is
        // whole, also beside an unfinished citation.
        let first = source.mode().is_none();
        let whole = whole || first;
        let libraries = source.libraries();
        let prepare = |next: State, source: ZoteroSource| PreparedZoteroReload {
            origin: Arc::downgrade(&engine.shared),
            base: base.clone(),
            next,
            closed_groups: source.closed_groups().map(<[_]>::to_vec),
            source,
            outcome: Ok(()),
            cancel: cancel.clone(),
        };
        let update = Some(ErrorReason::ZoteroUpdateNeeded);
        let stale = base.libraries.values().any(|info| info.refresh_error.is_some());
        let key = Key::new(engine, &libraries, source.profile());
        if let Some(saved) = key.and_then(|key| self.matching(&key))
            && !Arc::ptr_eq(&base.accepted, &saved.state.accepted)
        {
            let healthy = saved.state.libraries.values().all(|info| info.refresh_error.is_none());
            let mut next = (*saved.state).clone();
            next.zotero_generation = base.zotero_generation.checked_add(1).ok_or(ErrorCode::ResourceLimit)?;
            return Ok(Check {
                read: Some(prepare(next, saved.source.clone())),
                full: false,
                healthy,
                observed: false,
            });
        }
        let mut transport = ibis_sources::zotero_source::LocalZotero::on_port(engine.zotero_port());
        let recovering_access = base.libraries.values().any(|info| {
            matches!(
                info.refresh_reason,
                Some(ErrorReason::ZoteroSharingOff | ErrorReason::ZoteroNeedsOpening | ErrorReason::ZoteroUpdateNeeded)
            )
        });
        // An inventory alone cannot clear a failure or verify independent Better BibTeX keys.
        let incremental = (|| -> Result<_, EngineError> {
            if !stale
                && !source.check_better_bibtex()
                && source
                    .picker_unchanged(&mut transport, &|| cancel.is_cancelled())
                    .map_err(zotero_error)?
            {
                return Ok(None);
            }
            let mut refuse = |_: &mut dyn FnMut() -> Result<(), EngineError>| Err(error(ErrorCode::Cancelled));
            let read = engine.prepare_zotero(false, Some(&libraries), None, cancel, Some(&mut refuse))?;
            read.outcome?;
            // Nothing new, so nothing to take up. The next check goes on from here.
            let same = read.source.current().iter().map(Arc::as_ptr);
            if base.zotero_ready && !stale && same.eq(source.current().iter().map(Arc::as_ptr)) {
                let mut current = engine.resources.zotero.recover_lock();
                if current
                    .current()
                    .iter()
                    .map(Arc::as_ptr)
                    .eq(source.current().iter().map(Arc::as_ptr))
                {
                    *current = read.source;
                }
                return Ok(None);
            }
            Ok(Some(read))
        })();
        let mut full = false;
        let mut probe_failure = None;
        let read = match incremental {
            Err(mut failure) if failure.reason != update => {
                cancel.check()?;
                // The API root can identify an old Zotero before a full read starts.
                let presence = presence(&mut transport);
                cancel.check()?;
                failure = match presence {
                    Presence::TooOld => zotero_error(LiveError::TooOld.into()),
                    // The library came from Zotero's file, which a full read asks again.
                    _ if source.mode() == Some(ZoteroMode::Closed) => failure,
                    Presence::AccessOff if failure.code == ErrorCode::Cancelled => {
                        zotero_error(LiveError::NotAllowed.into())
                    }
                    Presence::Absent if failure.code == ErrorCode::Cancelled => {
                        EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroNeedsOpening)
                    }
                    _ => failure,
                };
                let available_again = recovering_access && presence == Presence::Available;
                if whole && (within_budget || available_again) && failure.reason != update {
                    full = !first;
                    probe_failure = (failure.code != ErrorCode::Cancelled).then_some(failure);
                    engine
                        .prepare_zotero(true, Some(&libraries), None, cancel, None)
                        .and_then(|read| read.outcome.map(|()| Some(read)))
                } else {
                    Err(failure)
                }
            }
            read => read,
        };
        match read {
            Ok(read) => {
                let healthy = read.as_ref().map_or(!stale, |read| {
                    read.next.libraries.values().all(|info| info.refresh_error.is_none())
                });
                if read.is_none() && healthy {
                    // Zotero is unchanged, but the last read of its highlights can have broken off.
                    engine.shared.schedule_zotero_children();
                }
                Ok(Check {
                    read,
                    full,
                    healthy,
                    observed: true,
                })
            }
            Err(failure) => {
                cancel.check()?;
                let failure = if failure.code == ErrorCode::Cancelled {
                    probe_failure
                } else if failure.code == ErrorCode::SourceUnavailable && failure.reason.is_none() {
                    probe_failure.or(Some(failure))
                } else {
                    Some(failure)
                };
                let read = failure.map(|failure| {
                    let mut next = (*base).clone();
                    for info in next
                        .libraries
                        .values_mut()
                        .filter(|info| info.kind == LibraryKind::Zotero)
                    {
                        info.refresh_error = Some(failure.code);
                        info.refresh_reason = failure.reason;
                    }
                    prepare(next, source)
                });
                Ok(Check {
                    read,
                    full,
                    healthy: false,
                    observed: false,
                })
            }
        }
    }

    /// Share what a healthy check found with the next opening.
    pub(crate) fn keep(self: &Arc<Self>, engine: &Engine, check: &Check, at: Instant) {
        let Some(read) = check.read.as_ref().filter(|_| check.healthy && check.observed) else {
            return;
        };
        let apart = engine.apart(
            Arc::new(read.next.clone()),
            read.source.clone(),
            read.closed_groups.clone(),
        );
        self.remember(&apart, at);
    }

    pub(crate) fn remember(self: &Arc<Self>, engine: &Engine, at: Instant) {
        let Ok(state) = engine.state() else { return };
        let source = engine.resources.zotero.recover_lock().clone();
        let Some(key) = Key::new(engine, &source.libraries(), source.profile()) else {
            return;
        };
        if !state.zotero_ready
            || key
                .libraries
                .iter()
                .any(|library| !state.libraries.values().any(|info| info.zotero == Some(*library)))
        {
            return;
        }
        // Only the provider's own rows may enter the shared cache.
        let state = if state.libraries.values().any(|info| info.kind != LibraryKind::Zotero) {
            let Ok(filtered) = State::replacement(&state, vec![], |info| info.kind != LibraryKind::Zotero) else {
                return;
            };
            Arc::new(State {
                accepted: state.accepted.clone(),
                ..filtered
            })
        } else {
            state
        };
        let next = Arc::new(Publication {
            at,
            restored: false,
            key,
            state,
            source,
        });
        // A picker may accept a result well after another relay finished a
        // newer read. Guard each selection independently.
        let mut latest = self.latest.recover_lock();
        if let Some(index) = latest.iter().position(|current| current.key == next.key) {
            if !latest[index].restored && latest[index].at > at {
                return;
            }
            latest.remove(index);
        }
        latest.insert(0, next.clone());
        latest.truncate(PUBLICATIONS);
        drop(latest);
        let cache = self.clone();
        let _ = std::thread::Builder::new()
            .name("ibis-save-zotero".into())
            .spawn(move || {
                let _writing = cache.writing.recover_lock();
                let loaded = settings::load(&next.key.settings);
                if loaded.cites().is_ok_and(|saved| {
                    saved.portable.search_library()
                        && matches!(&saved.portable.library, Some(LibrarySetting::Zotero(chosen)) if chosen.libraries() == next.key.libraries)
                        && saved.device.zotero_profile == next.key.profile
                        && saved.device.zotero_better_bibtex.unwrap_or(true) == next.key.better_bibtex
                }) && cache.matching(&next.key).is_some_and(|current| current.same_copy(&next))
                {
                    next.save();
                }
            });
    }
}

impl Publication {
    fn same_copy(&self, other: &Self) -> bool {
        self.key == other.key
            && self.state.index.snapshot().fingerprints() == other.state.index.snapshot().fingerprints()
    }

    fn save(&self) {
        let saved = Saved {
            profile: self.source.profile().map(str::to_owned),
            better_bibtex: self.source.better_bibtex(),
            libraries: self.state.libraries.values().cloned().collect(),
            snapshot: self.state.index.snapshot().clone(),
        };
        // All library choices share one file. It may now hold another choice.
        let path = self.key.settings.with_file_name(FILE);
        let Ok(bytes) = serde_json::to_vec(&saved) else { return };
        if bytes.len() as u64 > MAX_BYTES {
            return;
        }
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
            && let Ok(mut file) = std::fs::File::open(&path)
        {
            let mut buffer = [0; 8192];
            if bytes.chunks(buffer.len()).all(|chunk| {
                let part = &mut buffer[..chunk.len()];
                file.read_exact(part).is_ok() && part == chunk
            }) {
                return;
            }
        }
        if let Ok(file) = ibis_os::atomic_file::AtomicFile::new(&path, &bytes) {
            let _ = file.replace();
        }
    }

    fn load(engine: &Engine, key: &Key) -> Option<Self> {
        let path = key.settings.with_file_name(FILE);
        let metadata = std::fs::symlink_metadata(&path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            return None;
        }
        let saved: Saved = serde_json::from_slice(&bytes).ok()?;
        if saved.profile != key.profile
            || saved.better_bibtex != key.better_bibtex
            || saved.libraries.len() != key.libraries.len()
        {
            return None;
        }
        let mut source = engine
            .resources
            .zotero
            .recover_lock()
            .choosing(&key.libraries)
            .ok()?
            .with_profile(saved.profile)
            .with_better_bibtex(saved.better_bibtex);
        if engine.resources.zotero_port.is_none() {
            source.use_native_profile();
        }
        let mut info = BTreeMap::new();
        for mut library in saved.libraries {
            let id = library.zotero?;
            if library.kind != LibraryKind::Zotero
                || !key.libraries.contains(&id)
                || source.id_of(id)? != library.id
                || info.contains_key(&library.id)
            {
                return None;
            }
            library.zotero_read = Some(ibis_core::contract::diagnostics::ZoteroRead::Cached);
            info.insert(library.id.clone(), library);
        }
        if saved.snapshot.objects().iter().any(|row| {
            !info.contains_key(&row.object.id().library)
                || !matches!(
                    row.object,
                    LibraryObject::Record(_) | LibraryObject::Collection(_) | LibraryObject::Tag(_)
                )
        }) {
            return None;
        }
        let state = State {
            accepted: Arc::new(()),
            zotero_generation: 0,
            zotero_ready: true,
            zotero_reread: false,
            zotero_search: None,
            index: Arc::new(SnapshotIndex::new(saved.snapshot)),
            libraries: info,
        };
        Some(Self {
            at: Instant::now(),
            restored: true,
            key: key.clone(),
            state: Arc::new(state),
            source,
        })
    }
}

#[cfg(test)]
#[test]
fn a_saved_picker_snapshot_is_searchable_before_refresh_and_bound_to_its_profile() {
    let home = tempfile::tempdir().unwrap();
    let settings = home.path().join("settings.json");
    let owner = settings::Owner::open(settings.clone());
    owner
        .change(|saved| {
            saved.portable.library = Some(LibrarySetting::Zotero(Library::User.into()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let new = || {
        Engine::with_zotero_port(1)
            .unwrap()
            .with_online_settings(settings.clone())
    };
    let engine = new();
    let source = engine.resources.zotero.recover_lock().clone();
    let id = source.id_of(Library::User).unwrap();
    install_fixture(&engine, id, Some("Invented atlas"));
    let publication = Publication {
        at: Instant::now(),
        restored: false,
        key: Key::new(&engine, &[Library::User], None).unwrap(),
        state: engine.state().unwrap(),
        source,
    };
    publication.save();
    let path = home.path().join(FILE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    let cache = Arc::new(Cache::default());
    cache.preload(&new(), &settings);
    let cancel = Cancellation::default();
    let open = || {
        let mut picker = new();
        assert!(cache.open(&mut picker, &[Library::User], None, false, &cancel).unwrap());
        picker
    };
    // A delayed result from a different turn must not replace the preload.
    cache.remember(&new(), publication.at);
    let first = open();
    let second = open();
    assert!(Arc::ptr_eq(&first.snapshot().unwrap(), &second.snapshot().unwrap()));
    assert!(!Arc::ptr_eq(&first.shared, &second.shared));
    assert_eq!(
        first
            .dispatch(Method::Search, &json!({"query":"atlas","limit":1}), &cancel)
            .unwrap()
            .data["hits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Another selection replaced the file while this one stayed in memory.
    let mut saved: Saved = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    saved.libraries[0].zotero = Some(Library::Group(7));
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(Publication::load(&first, &publication.key).is_none());
    cache.remember(&first, Instant::now());
    let until = Instant::now() + std::time::Duration::from_secs(3);
    while Publication::load(&first, &publication.key).is_none() {
        assert!(Instant::now() < until, "the selected library was not saved again");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut other = Engine::with_zotero_profile(1, b"other")
        .unwrap()
        .with_online_settings(settings.clone());
    assert!(!cache.use_snapshot(&mut other, &[Library::User], None));
    assert!(Publication::load(&other, &publication.key).is_none());
    owner
        .change(|saved| {
            saved.portable.library = Some(LibrarySetting::Zotero(Library::Group(7).into()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let group = Key::new(&new(), &[Library::Group(7)], None).unwrap();
    assert!(Publication::load(&new(), &group).is_none());
    std::fs::write(path, b"{").unwrap();
    assert!(Publication::load(&new(), &publication.key).is_none());
}

#[cfg(test)]
pub(crate) fn install_fixture(engine: &Engine, id: LibraryId, title: Option<&str>) {
    use serde_json::json;
    let snapshot = Snapshot::new(
        title
            .into_iter()
            .map(|title| {
                LibraryObject::Record(Record {
                    id: ItemRef {
                        library: id.clone(),
                        key: "SYNTH234".into(),
                    },
                    csl: serde_json::from_value(json!({"type": "book", "title": title})).unwrap(),
                    added_at: None,
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                })
            })
            .collect(),
    )
    .unwrap();
    let mut library = LibraryInfo::clean(id, LibraryKind::Zotero, &[], snapshot.fingerprints().full.clone());
    library.zotero = Some(Library::User);
    engine.shared.install(library, &snapshot, None).unwrap();
}

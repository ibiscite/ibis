//! The host keeps one immutable Zotero publication. Each picker still owns
//! its selection, citation registry and the point at which it takes up changes.
use super::*;
use crate::settings::{self, LibrarySetting};
use ibis_sources::zotero_local::api::{Presence, presence};
use std::io::Read;
use std::time::Instant;

const FILE: &str = "zotero-local.json";
const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Cache {
    // Only background threads wait for a cold read or a disk write.
    loading: Mutex<()>,
    writing: Mutex<()>,
    latest: Mutex<Option<Arc<Publication>>>,
}

struct Publication {
    at: Instant,
    settings: PathBuf,
    port: u16,
    state: Arc<State>,
    source: ZoteroSource,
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
    pub(crate) fn preload(&self, engine: &Engine, settings: &Path) {
        let _loading = self.loading.recover_lock();
        self.restore(engine, settings);
    }

    fn restore(&self, engine: &Engine, settings: &Path) {
        if self.latest.recover_lock().is_none()
            && let Some(saved) = Publication::load(engine, settings)
        {
            self.latest.recover_lock().get_or_insert(Arc::new(saved));
        }
    }

    /// Join a simultaneous opening, or start the first read. A warm opening
    /// starts its own check once the connection has taken up the snapshot.
    pub(crate) fn open(
        self: &Arc<Self>,
        engine: &mut Engine,
        libraries: &[Library],
        profile: Option<&str>,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<bool, EngineError> {
        cancel.check()?;
        if !reload && self.use_snapshot(engine, libraries, profile) {
            return Ok(true);
        }
        let _loading = self.loading.recover_lock();
        cancel.check()?;
        let settings = engine.online_settings.as_deref().ok_or(ErrorCode::Internal)?;
        if !reload {
            // The first relay may arrive before the preload thread starts.
            self.restore(engine, settings);
            if self.use_snapshot(engine, libraries, profile) {
                return Ok(true);
            }
        }
        engine.read_zotero(reload, Some(libraries), profile, cancel)?;
        cancel.check()?;
        self.remember(engine, Instant::now());
        Ok(false)
    }

    /// Take the matching publication without waiting for a reader or disk preload.
    pub(crate) fn use_snapshot(&self, engine: &mut Engine, libraries: &[Library], profile: Option<&str>) -> bool {
        let Some(saved) = self.matching(engine, libraries, profile) else {
            return false;
        };
        engine.shared = Arc::new(Shared::new(saved.state.clone()));
        *engine.resources.zotero.recover_lock() = saved.source.clone();
        *engine.resources.closed_groups.recover_lock() = saved.source.closed_groups().map(<[_]>::to_vec);
        true
    }

    fn matching(&self, engine: &Engine, libraries: &[Library], profile: Option<&str>) -> Option<Arc<Publication>> {
        let saved = self.latest.recover_lock().clone()?;
        (Some(&saved.settings) == engine.online_settings.as_ref()
            && saved.port == engine.zotero_port()
            && saved.source.libraries() == libraries
            && saved.source.profile() == profile
            && saved.source.better_bibtex() == engine.better_bibtex())
        .then_some(saved)
    }

    /// A relay can still be showing a previous publication while another
    /// accepts an edit. Take up the shared read at the usual turn boundary.
    pub(crate) fn check(
        &self,
        engine: &Engine,
        libraries: &[Library],
        cancel: &Cancellation,
    ) -> Result<Option<PreparedZoteroReload>, EngineError> {
        let base = engine.state()?;
        let source = engine.resources.zotero.recover_lock().clone();
        let prepare = |next: State, source: ZoteroSource| PreparedZoteroReload {
            origin: Arc::downgrade(&engine.shared),
            base: base.clone(),
            next,
            closed_groups: source.closed_groups().map(<[_]>::to_vec),
            source,
            outcome: Ok(()),
            cancel: cancel.clone(),
        };
        if let Some(saved) = self.matching(engine, libraries, source.profile())
            && !Arc::ptr_eq(&base.accepted, &saved.state.accepted)
        {
            return Ok(Some(prepare((*saved.state).clone(), saved.source.clone())));
        }
        // An old Zotero cannot be fixed by starting over. Keep the last good
        // references and publish the notice at the same boundary as edits.
        let update = Some(ErrorReason::ZoteroUpdateNeeded);
        let checking_update = base.libraries.values().any(|info| info.refresh_reason == update);
        let check = || -> Result<_, EngineError> {
            // Depending on the selection, compare the Zotero inventories or
            // prepare a read that also checks Better BibTeX's independent keys.
            let mut transport = ibis_sources::zotero_source::LocalZotero::on_port(engine.zotero_port());
            if !checking_update
                && !source.check_better_bibtex()
                && source
                    .picker_unchanged(&mut transport, &|| cancel.is_cancelled())
                    .map_err(zotero_error)?
            {
                return Ok(None);
            }
            // Before starting over, check the API root for an older Zotero
            // without reading the library again.
            let mut refuse = |_: &mut dyn FnMut() -> Result<(), EngineError>| {
                cancel.check()?;
                if presence(&mut transport) == Presence::TooOld {
                    return Err(zotero_error(LiveError::TooOld.into()));
                }
                Err(error(ErrorCode::Cancelled))
            };
            let prepared = engine.prepare_zotero(
                false,
                Some(libraries),
                None,
                cancel,
                (source.mode().is_some() && !checking_update).then_some(&mut refuse),
            )?;
            prepared.outcome?;
            Ok(Some(prepared))
        };
        match check() {
            Err(failure) if failure.reason == update => {
                if checking_update {
                    return Ok(None);
                }
                let mut next = (*base).clone();
                for info in next
                    .libraries
                    .values_mut()
                    .filter(|info| info.kind == LibraryKind::Zotero)
                {
                    info.refresh_error = Some(failure.code);
                    info.refresh_reason = update;
                }
                Ok(Some(prepare(next, source)))
            }
            result => result,
        }
    }

    pub(crate) fn remember(self: &Arc<Self>, engine: &Engine, at: Instant) {
        let Some(settings) = engine.online_settings.clone() else {
            return;
        };
        let Ok(state) = engine.state() else { return };
        let source = engine.resources.zotero.recover_lock().clone();
        let next = Arc::new(Publication {
            at,
            settings,
            port: engine.zotero_port(),
            state,
            source,
        });
        // A picker can hold a completed read through an entire citation.
        // Never let a late acceptance overwrite another relay's newer read.
        let mut latest = self.latest.recover_lock();
        if latest.as_ref().is_some_and(|current| current.at > at) {
            return;
        }
        let old = latest.replace(next.clone());
        drop(latest);
        if old.is_some_and(|old| old.same_copy(&next)) {
            return;
        }
        let cache = self.clone();
        let _ = std::thread::Builder::new()
            .name("ibis-save-zotero".into())
            .spawn(move || {
                let _writing = cache.writing.recover_lock();
                if cache
                    .latest
                    .recover_lock()
                    .as_ref()
                    .is_some_and(|current| current.same_copy(&next))
                {
                    next.save();
                }
            });
    }
}

impl Publication {
    fn same_copy(&self, other: &Self) -> bool {
        self.settings == other.settings
            && self.source.profile() == other.source.profile()
            && self.source.better_bibtex() == other.source.better_bibtex()
            && self.source.libraries() == other.source.libraries()
            && self.state.index.snapshot().fingerprints() == other.state.index.snapshot().fingerprints()
    }

    fn save(&self) {
        let saved = Saved {
            profile: self.source.profile().map(str::to_owned),
            better_bibtex: self.source.better_bibtex(),
            libraries: self.state.libraries.values().cloned().collect(),
            snapshot: self.state.index.snapshot().clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&saved)
            && bytes.len() as u64 <= MAX_BYTES
            && let Ok(file) = ibis_os::atomic_file::AtomicFile::new(&self.settings.with_file_name(FILE), &bytes)
        {
            let _ = file.replace();
        }
    }

    fn load(engine: &Engine, settings: &Path) -> Option<Self> {
        let loaded = settings::load(settings);
        let choice = loaded.cites().ok()?;
        let LibrarySetting::Zotero(libraries) = choice.portable.library.as_ref()? else {
            return None;
        };
        if !choice.portable.search_library() {
            return None;
        }
        let path = settings.with_file_name(FILE);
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
        if saved.profile != choice.device.zotero_profile
            || saved.better_bibtex != choice.device.zotero_better_bibtex.unwrap_or(true)
            || saved.libraries.len() != libraries.libraries().len()
        {
            return None;
        }
        let mut source = engine
            .resources
            .zotero
            .recover_lock()
            .choosing(libraries.libraries())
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
                || !libraries.libraries().contains(&id)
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
            settings: settings.to_owned(),
            port: engine.zotero_port(),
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
    let snapshot = Snapshot::new(vec![LibraryObject::Record(Record {
        id: ItemRef {
            library: id.clone(),
            key: "SYNTH234".into(),
        },
        csl: serde_json::from_value(json!({"type": "book", "title": "Invented atlas"})).unwrap(),
        added_at: None,
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
    })])
    .unwrap();
    let mut library = LibraryInfo::clean(id, LibraryKind::Zotero, &[], snapshot.fingerprints().full.clone());
    library.zotero = Some(Library::User);
    engine.shared.install(library, &snapshot, None).unwrap();
    let publication = Publication {
        at: Instant::now(),
        settings: settings.clone(),
        port: engine.zotero_port(),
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
    let other = Engine::with_zotero_profile(1, b"other").unwrap();
    assert!(Publication::load(&other, &settings).is_none());
    owner
        .change(|saved| {
            saved.portable.library = Some(LibrarySetting::Zotero(Library::Group(7).into()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    assert!(Publication::load(&new(), &settings).is_none());
    std::fs::write(path, b"{").unwrap();
    assert!(Publication::load(&new(), &settings).is_none());
}

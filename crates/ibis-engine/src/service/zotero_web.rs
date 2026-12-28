//! zotero.org libraries, for people who use Zotero without its app.
//!
//! The person's API key lives in the system's password store, under one
//! account the CLI and every app share; requests and results never carry it
//! back out. Each library's last complete read is kept in the cache folder,
//! so it searches offline and opens at once. A sync asks zotero.org only what
//! changed, at most every few minutes unless the person asks, and a failed
//! sync keeps the copy, with the reason in the library's health.
//! A write also verifies Online actions and the current scoped grant.

use super::{Engine, State, error};
use crate::Cancellation;
use crate::integrations::{Web, ZOTERO};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryKind};
use ibis_core::zotero::WebLibrary;
use ibis_os::sync::MutexExt;
use ibis_sources::zotero_local::api::{Response, TransportError};
use ibis_sources::zotero_web::{self, KeyAccess, Limits, WebCopy, WebError, WebTransport};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::accounts;
/// An automatic sync waits this long after the last one.
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// One sync stops after this long, inside the app's two-minute bound for a
/// read; a large first read carries on from there next time.
const SYNC_WITHIN: Duration = Duration::from_secs(90);

/// What the saved key reads, for choosing libraries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ZoteroWebAccount {
    /// The libraries the key may read: the person's own first, then groups by name.
    pub libraries: Vec<ZoteroWebChoice>,
}

/// Where the sync of the chosen zotero.org libraries stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WebSync {
    Running,
    Done {
        /// When the least recent of them was last read; none until all were.
        synced_at_ms: Option<u64>,
        failure: Option<EngineError>,
    },
}

/// One zotero.org library the key reads, with a name safe to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ZoteroWebChoice {
    pub library: WebLibrary,
    pub name: String,
}

/// The open zotero.org libraries and their copies.
#[derive(Default)]
pub(super) struct WebOwner {
    current: Selection,
    active: Option<(Vec<WebLibrary>, Cancellation)>,
    staged: Option<Prepared>,
    #[cfg(test)]
    pace: Pace,
    #[cfg(test)]
    pub(crate) test: Option<TestPlace>,
}

/// A worker shares unchanged copies and edits its own checkpoint.
#[derive(Clone, Default)]
struct Selection {
    cache: Option<PathBuf>,
    chosen: Vec<WebLibrary>,
    copies: BTreeMap<WebLibrary, Arc<WebCopy>>,
    /// The failure of each library's last sync, cleared by a good one.
    failures: BTreeMap<WebLibrary, EngineError>,
    /// The kept file each copy came from or went to, so a copy another
    /// engine or process kept since is read instead of syncing again.
    stamps: BTreeMap<WebLibrary, Stamp>,
}

struct Prepared {
    cancel: Cancellation,
    base: Arc<State>,
    next: State,
    selection: Selection,
}

impl WebOwner {
    /// Nothing open, with the same key and kept copies in a test.
    #[cfg(test)]
    pub(super) fn unopened(&self) -> Self {
        Self {
            test: self.test.as_ref().map(|test| TestPlace {
                key: Mutex::new(test.key.recover_lock().clone()),
                cache: test.cache.clone(),
                http: test.http.clone(),
                transport: test.transport.clone(),
            }),
            ..Self::default()
        }
    }

    fn retire(&mut self) {
        if let Some((_, active)) = self.active.take() {
            active.cancel();
        }
        self.staged = None;
    }
}

/// Where tests keep the key and the copies instead of the real places.
#[cfg(test)]
pub(crate) struct TestPlace {
    pub key: Mutex<Option<String>>,
    pub cache: PathBuf,
    pub http: std::sync::Arc<crate::online::http::Http>,
    transport: Option<Arc<Mutex<dyn WebTransport + Send>>>,
}

pub(super) type WebLock = Mutex<WebOwner>;

/// When this process last synced each library, and until when zotero.org asked
/// it to wait: one pace for every engine, since each library choice opens its
/// own. An engine with only some of the libraries never puts off the others.
#[derive(Default)]
struct Pace {
    tried: BTreeMap<WebLibrary, Instant>,
    wait_until: Option<Instant>,
}

#[cfg(not(test))]
static PACE: Mutex<Pace> = Mutex::new(Pace {
    tried: BTreeMap::new(),
    wait_until: None,
});

/// The key typed by the person, when it has a key's shape: zotero.org keys
/// are 24 letters and digits. Nothing else reaches a header.
fn valid_key(key: &str) -> Option<&str> {
    let key = key.trim();
    (!key.is_empty() && key.len() <= 64 && key.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(key)
}

pub(crate) fn web_error(failure: WebError) -> EngineError {
    use ErrorCode::*;
    match failure {
        WebError::Offline | WebError::TimedOut => EngineError::because(SourceUnavailable, ErrorReason::OnlineOffline),
        WebError::KeyRefused => EngineError::because(SourceUnavailable, ErrorReason::ZoteroWebKeyRefused),
        WebError::LibraryNotFound => EngineError::because(NotFound, ErrorReason::SourceLibraryNotFound),
        WebError::Busy { .. } => EngineError::because(SourceUnavailable, ErrorReason::OnlineLimited),
        WebError::Unfinished => EngineError::because(SourceUnavailable, ErrorReason::ZoteroWebUnfinished),
        WebError::Limit => error(ResourceLimit),
        WebError::Cancelled => error(Cancelled),
        // A library that kept changing is still arriving, as while Zotero uploads it.
        WebError::Changing => EngineError::because(SourceUnavailable, ErrorReason::ZoteroWebUnfinished),
        WebError::Incomplete | WebError::Status(_) => {
            EngineError::because(SourceUnavailable, ErrorReason::OnlineService)
        }
    }
}

/// Only the account ID is retained with the destination. Re-read the
/// native key and current scope on every execution, including Undo.
pub(crate) fn write_key(
    settings: &std::path::Path,
    target: WebLibrary,
) -> Result<(u64, String), crate::write::WriteError> {
    use crate::write::WriteProblem;
    if crate::settings::test_profile()
        || cfg!(test)
        || !crate::settings::load(settings)
            .cites()
            .is_ok_and(|saved| saved.portable.online_actions())
    {
        return Err(WriteProblem::LookupOff.into());
    }
    let secret = ibis_os::secrets::read(accounts::ZOTERO)?;
    let key = secret
        .as_deref()
        .and_then(valid_key)
        .ok_or(WriteProblem::ZoteroAuthorization)?;
    let response = crate::online::http::Http::shared()
        .zotero_web("keys/current", key, None)
        .map_err(|_| WriteProblem::ZoteroWrite)?;
    if response.status != 200 {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    let data: serde_json::Value =
        serde_json::from_slice(&response.body).map_err(|_| WriteProblem::ZoteroAuthorization)?;
    let account = write_scope(&data, target)?;
    Ok((account, key.into()))
}

fn write_scope(data: &serde_json::Value, target: WebLibrary) -> Result<u64, crate::write::WriteProblem> {
    use crate::write::WriteProblem;
    let account = data["userID"]
        .as_u64()
        .filter(|id| (1..=i64::MAX as u64).contains(id))
        .ok_or(WriteProblem::ZoteroAuthorization)?;
    let access = &data["access"];
    let grant = match target {
        WebLibrary::User(id) if id == account => &access["user"],
        WebLibrary::Group(id) if (1..=i64::MAX as u64).contains(&id) => {
            let groups = &access["groups"];
            groups.get(id.to_string()).unwrap_or(&groups["all"])
        }
        _ => return Err(WriteProblem::ZoteroAuthorization),
    };
    if grant["library"] != true || grant["write"] != true {
        return Err(WriteProblem::ZoteroReadOnly);
    }
    Ok(account)
}

#[cfg(test)]
#[test]
fn writing_requires_the_exact_account_and_group_grant() {
    use serde_json::json;
    let mut current = json!({"userID":475,"access":{"user":{"library":true,"write":true},"groups":{"all":{"library":true,"write":true},"42":{"library":true,"write":false}}}});
    assert!(write_scope(&current, WebLibrary::User(476)).is_err());
    assert!(write_scope(&current, WebLibrary::Group(42)).is_err());
    current["access"]["groups"]["42"]["write"] = json!(true);
    assert_eq!(write_scope(&current, WebLibrary::Group(42)), Ok(475));
    current["access"]["groups"]["42"]["library"] = json!(false);
    assert!(write_scope(&current, WebLibrary::Group(42)).is_err());
}

struct Transport<'a> {
    web: &'a WebLock,
    http: crate::online::http::Http,
    key: String,
    #[cfg(test)]
    fake: Option<Arc<Mutex<dyn WebTransport + Send>>>,
}

impl WebTransport for Transport<'_> {
    fn wait_seconds(&self) -> Option<u64> {
        self.web.recover_lock().pace(|pace| {
            pace.wait_until?
                .checked_duration_since(Instant::now())
                .map(|left| left.as_secs() + 1)
        })
    }

    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
        #[cfg(test)]
        let response = match &self.fake {
            Some(fake) => ibis_os::sync::recover(fake.lock()).get(path, known)?,
            None => self.http.zotero_web(path, &self.key, known)?,
        };
        #[cfg(not(test))]
        let response = self.http.zotero_web(path, &self.key, known)?;
        // Even a cancelled read may have received a process-wide delay.
        if let Some(seconds) = zotero_web::backoff(&response) {
            let until = Instant::now() + Duration::from_secs(seconds);
            self.web
                .recover_lock()
                .pace(|pace| pace.wait_until = pace.wait_until.max(Some(until)));
        }
        Ok(response)
    }
}

/// When a kept file last changed, and its size.
type Stamp = (std::time::SystemTime, u64);

fn stamp(path: &std::path::Path) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

fn copy_name(library: WebLibrary) -> String {
    match library {
        WebLibrary::User(id) => format!("user-{id}.json"),
        WebLibrary::Group(id) => format!("group-{id}.json"),
    }
}

impl WebOwner {
    fn pace<T>(&mut self, work: impl FnOnce(&mut Pace) -> T) -> T {
        #[cfg(test)]
        return work(&mut self.pace);
        #[cfg(not(test))]
        work(&mut PACE.recover_lock())
    }

    fn cache(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            return Some(test.cache.clone());
        }
        crate::identity::cache_dir().map(|cache| cache.join("zotero-web"))
    }

    fn http(&self) -> crate::online::http::Http {
        #[cfg(test)]
        if let Some(test) = &self.test {
            return (*test.http).clone();
        }
        crate::online::http::Http::shared().clone()
    }

    fn read_key(&self) -> Result<Option<String>, EngineError> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            return Ok(test.key.recover_lock().clone());
        }
        accounts::read(accounts::ZOTERO)
    }

    fn write_key(&self, key: Option<&str>) -> Result<(), EngineError> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            *test.key.recover_lock() = key.map(str::to_owned);
            return Ok(());
        }
        accounts::change(accounts::ZOTERO, key)
    }
}

impl Selection {
    /// Whether a group this read asked for is gone.
    fn missing_group(&self, mode: Read) -> bool {
        self.failures.iter().any(|(id, failure)| {
            !matches!(mode, Read::Reload(Some(target)) if target != *id)
                && matches!(id, WebLibrary::Group(_))
                && matches!(
                    failure.reason,
                    Some(ErrorReason::SourceLibraryNotFound | ErrorReason::ZoteroWebKeyRefused)
                )
        })
    }

    /// The kept copy of `library`, or a new one when none is kept or it is unreadable.
    fn load(&mut self, library: WebLibrary) -> WebCopy {
        // A rejected older format may be replaced after an online rebuild.
        if let Some(cache) = &self.cache
            && let Some(old) = stamp(&cache.join(copy_name(library)))
        {
            self.stamps.insert(library, old);
        }
        self.read_kept(library).unwrap_or_else(|| WebCopy::new(library))
    }

    /// The kept copy of `library` as it is on this computer now.
    fn read_kept(&mut self, library: WebLibrary) -> Option<WebCopy> {
        let (copy, kept) = self.kept(library)?;
        self.stamps.insert(library, kept);
        if copy.carrying_on() {
            self.failures.insert(library, web_error(WebError::Unfinished));
        } else {
            self.failures.remove(&library);
        }
        Some(copy)
    }

    fn kept(&self, library: WebLibrary) -> Option<(WebCopy, Stamp)> {
        let path = self.cache.as_ref()?.join(copy_name(library));
        let before = stamp(&path)?;
        let file = std::fs::File::open(&path).ok()?;
        let mut bytes = Vec::new();
        use std::io::Read;
        file.take(zotero_web::MAX_COPY_BYTES + 1).read_to_end(&mut bytes).ok()?;
        Some((WebCopy::from_bytes(&bytes, library)?, before))
    }

    /// Whether the kept file changed since this engine read or kept it.
    fn kept_since(&self, library: WebLibrary) -> bool {
        let now = self
            .cache
            .as_ref()
            .and_then(|cache| stamp(&cache.join(copy_name(library))));
        now.is_some() && now.as_ref() != self.stamps.get(&library)
    }

    /// Take up the copy another engine or process kept since this one read
    /// or kept it: its sync got further. True when the copy changed.
    fn catch_up(&mut self, library: WebLibrary) -> bool {
        if !self.kept_since(library) {
            return false;
        }
        match self.read_kept(library) {
            Some(kept) => {
                self.copies.insert(library, Arc::new(kept));
                true
            }
            None => false,
        }
    }

    /// Keep `copy` privately; a copy that cannot be kept is read again next time.
    fn keep(&mut self, copy: &WebCopy, web: &WebLock, cancel: &Cancellation) {
        let Some(cache) = &self.cache else {
            return;
        };
        if std::fs::create_dir_all(cache).is_err() {
            return;
        }
        // The copies hold the person's references: only they may read them.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(cache, std::fs::Permissions::from_mode(0o700));
        }
        let path = cache.join(copy_name(copy.library()));
        // A checkpoint can hold both the old and new versions of many items.
        // Never replace a readable file with one we cannot read back.
        let bytes = copy.to_bytes();
        if bytes.is_empty() || bytes.len() as u64 > zotero_web::MAX_COPY_BYTES {
            return;
        }
        let Ok(staged) = ibis_os::atomic_file::AtomicFile::new(&path, &bytes) else {
            return;
        };
        // Forget or a superseding read may have retired this worker during I/O.
        let _owner = web.recover_lock();
        if !cancel.is_cancelled()
            && stamp(&path).as_ref() == self.stamps.get(&copy.library())
            && staged.replace().is_ok()
            && let Some(kept) = stamp(&path)
        {
            self.stamps.insert(copy.library(), kept);
        }
    }

    fn forget(&mut self, library: WebLibrary) -> Result<(), EngineError> {
        if let Some(cache) = &self.cache
            && let Err(error) = std::fs::remove_file(cache.join(copy_name(library)))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(EngineError::new(ErrorCode::SourceUnavailable));
        }
        self.stamps.remove(&library);
        Ok(())
    }
}

/// Only opening and explicit reload may publish on the calling thread.
/// Picker checks already have a bounded worker and only stage their result.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Kept,
    Open,
    Reload(Option<WebLibrary>),
    Check,
}

struct WebRead {
    owners: Arc<super::sources::Owners>,
    selection: Selection,
    base: Arc<State>,
    cancel: Cancellation,
    changed: bool,
}

impl Drop for WebRead {
    fn drop(&mut self) {
        let mut owner = self.owners.web.recover_lock();
        if owner
            .active
            .as_ref()
            .is_some_and(|(_, active)| active.same(&self.cancel))
        {
            owner.active = None;
        }
    }
}

impl WebRead {
    fn missing(&self) -> Option<EngineError> {
        let selection = &self.selection;
        selection
            .chosen
            .iter()
            .find(|id| !selection.copies[id].complete())
            .map(|id| {
                selection
                    .failures
                    .get(id)
                    .copied()
                    .unwrap_or_else(|| web_error(WebError::Unfinished))
            })
    }

    /// Build the index privately. A 304 or a failed check only changes
    /// timestamps and health, never the published records or fingerprints.
    fn prepare(&self) -> Result<Prepared, EngineError> {
        let Self {
            selection,
            base,
            cancel,
            ..
        } = self;
        cancel.check()?;
        let mut next = if self.changed {
            let loaded = ZOTERO
                .read_web(
                    cancel,
                    Web {
                        libraries: &selection.chosen,
                        copies: &selection.copies,
                        previous: base.index.snapshot(),
                    },
                )
                .map_err(super::sources::zotero_error)?;
            let entries = loaded
                .iter()
                .map(|(info, read)| (info.clone(), &read.snapshot))
                .collect();
            State::replacement(base, entries, |old| old.kind == LibraryKind::ZoteroWeb)?
        } else {
            (**base).clone()
        };
        for info in next.libraries.values_mut() {
            if let Some(library) = info.zotero_web {
                let failure = selection.failures.get(&library);
                info.updated_at_ms = selection.copies[&library].synced_at_ms().unwrap_or(info.updated_at_ms);
                info.refresh_error = failure.map(|error| error.code);
                info.refresh_reason = failure.and_then(|error| error.reason);
            }
        }
        cancel.check()?;
        Ok(Prepared {
            base: base.clone(),
            next,
            selection: selection.clone(),
            cancel: cancel.clone(),
        })
    }
}

impl Engine {
    pub(crate) fn open_zotero_web(
        &self,
        libraries: Option<&[WebLibrary]>,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.read_web(libraries, if reload { Read::Reload(None) } else { Read::Open }, cancel)
    }

    /// Read only complete copies on this computer, without consulting the key
    /// store, scheduling a refresh or delaying a later automatic sync.
    pub fn open_kept_zotero_web(&self, libraries: &[WebLibrary], cancel: &Cancellation) -> Result<(), EngineError> {
        self.read_web(Some(libraries), Read::Kept, cancel)
    }

    pub(super) fn reload_zotero_web(
        &self,
        library: Option<WebLibrary>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.read_web(None, Read::Reload(library), cancel)
    }

    pub(crate) fn check_zotero_web(&self, libraries: &[WebLibrary], cancel: &Cancellation) -> Result<(), EngineError> {
        self.read_web(Some(libraries), Read::Check, cancel)
    }

    fn read_web(&self, libraries: Option<&[WebLibrary]>, mode: Read, cancel: &Cancellation) -> Result<(), EngineError> {
        cancel.check()?;
        if mode != Read::Check {
            self.accept_web()?;
        }
        let mut owner = self.resources.web.recover_lock();
        let chosen = libraries.unwrap_or(&owner.current.chosen);
        if chosen.is_empty() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::NoLibraryChosen));
        }
        if let Read::Reload(Some(id)) = mode
            && !chosen.contains(&id)
        {
            return Err(error(ErrorCode::NotFound));
        }
        let same = chosen == owner.current.chosen;
        if mode == Read::Check && !same {
            return Err(error(ErrorCode::Cancelled));
        }
        let base = self.state()?;
        let published = same
            && chosen
                .iter()
                .all(|id| base.libraries.contains_key(&zotero_web::library_id(*id)));
        if published && !matches!(mode, Read::Reload(_)) {
            if let Some((pending, token)) = &owner.active
                && !token.is_cancelled()
                && (pending == chosen || mode == Read::Check)
            {
                return Ok(());
            }
            if owner.staged.is_some() {
                return Ok(());
            }
        }
        let selection = if same {
            owner.current.clone()
        } else {
            let libraries = crate::settings::WebLibraries::new(chosen.to_vec()).ok_or(ErrorCode::BadInput)?;
            Selection {
                chosen: libraries.into(),
                cache: owner.cache(),
                ..Selection::default()
            }
        };
        owner.retire();
        let token = cancel.child();
        owner.active = Some((selection.chosen.clone(), token.clone()));
        drop(owner);

        let mut read = WebRead {
            owners: self.resources.clone(),
            selection,
            base,
            changed: !published,
            cancel: token,
        };
        for library in read.selection.chosen.clone() {
            if let Read::Reload(Some(target)) = mode
                && library != target
            {
                continue;
            }
            if !read.selection.copies.contains_key(&library) {
                let copy = read.selection.load(library);
                read.selection.copies.insert(library, Arc::new(copy));
            } else if read.selection.catch_up(library) {
                read.changed = true;
            }
        }
        let missing = read.missing();
        let complete = missing.is_none();
        read.cancel.check()?;
        if complete && read.changed && mode != Read::Check && (!published || matches!(mode, Read::Open | Read::Kept)) {
            // A complete matching cache is usable before even consulting
            // the password store. No partial selection is ever installed.
            read.base = self.publish_web(read.prepare()?)?;
            read.changed = false;
        }
        if mode == Read::Kept {
            return missing.map_or(Ok(()), Err);
        }
        let unfinished = read
            .selection
            .failures
            .values()
            .any(|failure| failure.reason == Some(ErrorReason::ZoteroWebUnfinished));
        let sync = self.resources.web.recover_lock().pace(|pace| {
            let now = Instant::now();
            let chosen = &read.selection.chosen;
            let due = chosen.iter().any(|library| {
                let last = pace.tried.get(library);
                last.is_none_or(|last| now.duration_since(*last) >= SYNC_EVERY)
            });
            let sync = matches!(mode, Read::Reload(_)) || due || unfinished || !complete;
            if sync && pace.wait_until.is_none_or(|until| now >= until) {
                pace.tried.extend(chosen.iter().map(|library| (*library, now)));
            }
            sync
        });
        if !sync && !read.changed {
            return Ok(());
        }
        if complete && mode == Read::Open {
            let engine = self.clone();
            std::thread::Builder::new()
                .name("ibis-web-refresh".into())
                .spawn(crate::catalogue::carried(move || {
                    let _ = engine.finish_web(read, Read::Check, true);
                }))
                .map_err(|_| error(ErrorCode::ResourceLimit))?;
            return Ok(());
        }
        self.finish_web(read, mode, sync)
    }

    fn finish_web(&self, mut read: WebRead, mode: Read, sync: bool) -> Result<(), EngineError> {
        if sync {
            self.sync_web(&mut read, mode)?;
        }
        read.cancel.check()?;
        if let Some(failure) = read.missing() {
            let mut owner = self.resources.web.recover_lock();
            read.cancel.check()?;
            if owner.current.chosen.is_empty() || owner.current.chosen == read.selection.chosen {
                owner.current = std::mem::take(&mut read.selection);
            }
            return Err(failure);
        }
        let prepared = read.prepare()?;
        if mode == Read::Check {
            let mut owner = self.resources.web.recover_lock();
            read.cancel.check()?;
            owner.staged = Some(prepared);
        } else {
            self.publish_web(prepared)?;
        }
        Ok(())
    }

    fn transport(&self, key: Option<String>) -> Result<Transport<'_>, EngineError> {
        let web = &self.resources.web;
        let owner = web.recover_lock();
        let key = match key {
            Some(key) => key,
            None => owner
                .read_key()?
                .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebKeyNeeded))?,
        };
        Ok(Transport {
            web,
            http: owner.http(),
            key,
            #[cfg(test)]
            fake: owner.test.as_ref().and_then(|test| test.transport.clone()),
        })
    }

    fn sync_web(&self, read: &mut WebRead, mode: Read) -> Result<(), EngineError> {
        let mut transport = self.transport(None);
        let started = Instant::now();
        let selection = &mut read.selection;
        let mut keep = Vec::new();
        for library in selection.chosen.clone() {
            if let Read::Reload(Some(target)) = mode
                && library != target
            {
                continue;
            }
            read.cancel.check()?;
            let transport = match &mut transport {
                Ok(transport) => transport,
                Err(failure) => {
                    selection.failures.insert(library, *failure);
                    continue;
                }
            };
            if transport.wait_seconds().is_some() {
                selection.failures.insert(
                    library,
                    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineLimited),
                );
                continue;
            }
            let limits = Limits {
                elapsed: SYNC_WITHIN.saturating_sub(started.elapsed()),
                ..Limits::default()
            };
            let copy = selection
                .copies
                .get_mut(&library)
                .ok_or_else(|| error(ErrorCode::Internal))?;
            let resuming = copy.carrying_on();
            let synced =
                Arc::make_mut(copy).sync_within(transport, super::now_ms(), limits, &|| read.cancel.is_cancelled());
            match synced {
                Ok(synced) => {
                    read.changed |= synced.changed;
                    selection.failures.remove(&library);
                }
                Err(WebError::Cancelled) => return Err(error(ErrorCode::Cancelled)),
                Err(failure) => {
                    selection.failures.insert(library, web_error(failure));
                }
            }
            if synced.is_ok() || resuming || copy.carrying_on() {
                keep.push(copy.clone());
            }
        }
        // A later group can disappear after an earlier one changed. Keep
        // the last matching selection both in search and on disk. The first
        // read can still checkpoint progress until every group is present.
        if selection.missing_group(mode) {
            let owner = self.resources.web.recover_lock();
            read.cancel.check()?;
            let current = &owner.current;
            if current.chosen == selection.chosen && current.copies.values().all(|copy| copy.complete()) {
                selection.copies.clone_from(&current.copies);
                selection.stamps.clone_from(&current.stamps);
                read.changed = false;
                return Ok(());
            }
        }
        for copy in keep {
            read.cancel.check()?;
            selection.keep(&copy, &self.resources.web, &read.cancel);
        }
        Ok(())
    }

    /// Search never waits for a worker, a file publication or an active delivery.
    pub(crate) fn accept_web(&self) -> Result<bool, EngineError> {
        let Ok(mut owner) = self.resources.web.try_lock() else {
            return Ok(false);
        };
        if owner.staged.is_none() {
            return Ok(false);
        }
        let Ok(_publication) = self.shared.publication.try_lock() else {
            return Ok(false);
        };
        let Some(prepared) = owner.staged.take() else {
            return Ok(false);
        };
        if prepared.cancel.is_cancelled() || !prepared.base.same_publication(self.state()?.as_ref()) {
            return Ok(false);
        }
        self.install_web(&mut owner, prepared)?;
        Ok(true)
    }

    fn publish_web(&self, prepared: Prepared) -> Result<Arc<State>, EngineError> {
        let mut owner = self.resources.web.recover_lock();
        let _publication = self.shared.publication.recover_lock();
        prepared.cancel.check()?;
        self.install_web(&mut owner, prepared)
    }

    fn install_web(&self, owner: &mut WebOwner, mut prepared: Prepared) -> Result<Arc<State>, EngineError> {
        let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
        if !prepared.base.same_publication(&state) {
            return Err(error(ErrorCode::Cancelled));
        }
        // Unrelated health and child enrichment can advance without replacing the index.
        for (id, info) in &mut prepared.next.libraries {
            if info.zotero_web.is_none()
                && let Some(current) = state.libraries.get(id)
            {
                *info = current.clone();
            }
        }
        prepared.next.zotero_search = state.zotero_search.clone();
        prepared.next.zotero_reread = state.zotero_reread;
        owner.current = prepared.selection;
        let next = Arc::new(prepared.next);
        *state = next.clone();
        drop(state);
        self.shared.notify()?;
        Ok(next)
    }

    /// Check `key` with zotero.org, then save it in the password store in
    /// place of any earlier one. Answers what it reads.
    pub(crate) fn save_zotero_web_key(
        &self,
        key: &str,
        cancel: &Cancellation,
    ) -> Result<ZoteroWebAccount, EngineError> {
        let key = valid_key(key)
            .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::ZoteroWebKeyRefused))?;
        let account = account(&mut self.transport(Some(key.to_owned()))?, cancel)?;
        let mut owner = self.resources.web.recover_lock();
        owner.write_key(Some(key))?;
        owner.retire();
        owner.pace(|pace| pace.tried.clear());
        Ok(account)
    }

    /// What the saved key reads.
    pub(crate) fn zotero_web_account(&self, cancel: &Cancellation) -> Result<ZoteroWebAccount, EngineError> {
        account(&mut self.transport(None)?, cancel)
    }

    /// Whether a key is saved, without asking zotero.org.
    pub(crate) fn zotero_web_key_saved(&self) -> Result<bool, EngineError> {
        self.glance(|owner, _| Ok(owner.read_key()?.is_some()))
    }

    /// Where the sync of `libraries` stands, without waiting for one that
    /// is running: when every one was last read whole, and the latest
    /// failure. Copies not open yet are read from this computer.
    pub(crate) fn zotero_web_sync(&self, libraries: &[WebLibrary]) -> WebSync {
        self.glance(|owner, busy| {
            if busy || owner.active.is_some() {
                return WebSync::Running;
            }
            let unopened = Selection {
                cache: owner.cache(),
                ..Selection::default()
            };
            let current = if owner.current.chosen.is_empty() {
                &unopened
            } else {
                &owner.current
            };
            let owner = owner.staged.as_ref().map_or(current, |ready| &ready.selection);
            let mut synced_at_ms: Option<u64> = None;
            let mut failure = None;
            for &library in libraries {
                // A copy kept since by another engine or process says when it synced.
                let (at, problem) = match owner.copies.get(&library) {
                    Some(copy) if !owner.kept_since(library) => {
                        (copy.synced_at_ms(), owner.failures.get(&library).copied())
                    }
                    _ => owner
                        .kept(library)
                        .map(|(copy, _)| {
                            (
                                copy.synced_at_ms(),
                                copy.carrying_on().then(|| web_error(WebError::Unfinished)),
                            )
                        })
                        .unwrap_or_default(),
                };
                failure = failure.or(problem);
                let Some(at) = at else {
                    synced_at_ms = None;
                    break;
                };
                synced_at_ms = Some(synced_at_ms.map_or(at, |oldest| oldest.min(at)));
            }
            WebSync::Done { synced_at_ms, failure }
        })
    }

    /// Look at the owner, or, while a sync holds it, at a fresh one that
    /// reads the same password store; `look` learns which.
    fn glance<T>(&self, look: impl FnOnce(&WebOwner, bool) -> T) -> T {
        match self.resources.web.try_lock() {
            Ok(owner) => look(&owner, false),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => look(&poisoned.into_inner(), false),
            // Tests keep their key and copies in the owner, so they wait for it.
            #[cfg(test)]
            Err(std::sync::TryLockError::WouldBlock) => look(&self.resources.web.recover_lock(), false),
            #[cfg(not(test))]
            Err(std::sync::TryLockError::WouldBlock) => look(&WebOwner::default(), true),
        }
    }

    /// Remove the key from the password store, and the kept copies of
    /// `libraries` from this computer. The libraries stay open until closed.
    pub(crate) fn forget_zotero_web(&self, libraries: &[WebLibrary], key: bool) -> Result<(), EngineError> {
        let mut owner = self.resources.web.recover_lock();
        if key {
            owner.write_key(None)?;
        }
        owner.retire();
        owner.current.cache = owner.cache();
        for &library in libraries {
            owner.current.forget(library)?;
        }
        Ok(())
    }
}

#[cfg(test)]
impl Engine {
    fn wait_for_web(&self) {
        let start = Instant::now();
        while self.resources.web.recover_lock().active.is_some() {
            assert!(start.elapsed() < Duration::from_secs(10), "Web sync stalled");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn owner_pace_reset(&self) {
        self.resources.web.recover_lock().pace = Pace::default();
    }
}

fn account(transport: &mut Transport<'_>, cancel: &Cancellation) -> Result<ZoteroWebAccount, EngineError> {
    let cancelled = || cancel.is_cancelled();
    let access: KeyAccess = zotero_web::key_access(transport, &cancelled).map_err(web_error)?;
    let mut libraries = Vec::new();
    if access.user_library {
        libraries.push(ZoteroWebChoice {
            library: WebLibrary::User(access.user_id),
            name: crate::catalogue::say(None, "settings-zotero-web-my-library", &[]),
        });
    }
    if access.all_groups || !access.groups.is_empty() {
        let mut groups = zotero_web::groups(transport, access.user_id, &cancelled).map_err(web_error)?;
        groups.retain(|group| access.reads(WebLibrary::Group(group.id)));
        groups.sort_by_key(|group| group.name.to_lowercase());
        libraries.extend(groups.into_iter().map(|group| ZoteroWebChoice {
            library: WebLibrary::Group(group.id),
            name: group.name,
        }));
    }
    Ok(ZoteroWebAccount { libraries })
}

#[cfg(test)]
mod tests {
    mod delivery;
    mod reload;
    use super::*;
    use crate::online::http::Http;
    use crate::service::LibraryInfo;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const KEY: &str = "InventedKey0123456789abc";

    /// zotero.org as invented answers: the key's access, one library of
    /// two items, and whatever `refuse` turns away.
    struct Fake {
        url: url::Url,
        requests: Arc<Mutex<Vec<String>>>,
        refuse: Arc<AtomicBool>,
        /// The library is empty, as before Zotero has uploaded it.
        empty: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    }

    fn answer(
        target: &str,
        key: &str,
        known: Option<u64>,
        refuse: bool,
        empty: bool,
    ) -> (u16, Vec<(&'static str, String)>, Value) {
        if key != KEY || refuse {
            return (403, vec![], json!("Forbidden"));
        }
        if empty {
            let version = vec![("Last-Modified-Version", "5".to_owned())];
            return match target {
                "/users/475/items/top?format=versions" if known == Some(5) => (304, version, Value::Null),
                "/users/475/items/top?format=versions" => (200, version, json!({})),
                "/users/475/collections?format=json&include=data&limit=100&start=0" => {
                    let mut headers = version;
                    headers.push(("Total-Results", "0".into()));
                    (200, headers, json!([]))
                }
                _ => (404, vec![], json!("Not found")),
            };
        }
        let version = |v: u64| vec![("Last-Modified-Version", v.to_string())];
        let row = |key: &str, title: &str| {
            json!({"key": key, "version": 3, "data": {"key": key, "version": 3, "itemType": "book",
                "title": title, "creators": [{"creatorType": "author", "lastName": "Vale", "firstName": "Tomas"}],
                "date": "2024", "dateModified": "2024-01-02T03:04:05Z"}})
        };
        match target {
            "/keys/current" => (
                200,
                vec![],
                json!({"userID": 475, "access": {"user": {"library": true}, "groups": {"all": {"library": true}}}}),
            ),
            "/users/475/groups?format=json&limit=100&start=0" => (
                200,
                vec![("Total-Results", "1".into())],
                json!([{"id": 42, "data": {"name": "Invented lab"}}]),
            ),
            "/users/475/items/top?format=versions" if known == Some(7) => (304, version(7), Value::Null),
            "/users/475/items/top?format=versions" => (200, version(7), json!({"ITEM0001": 3, "ITEM0002": 3})),
            "/users/475/items?itemKey=ITEM0001,ITEM0002&format=json&include=data&limit=50" => (
                200,
                version(7),
                json!([
                    row("ITEM0001", "Invented harbour tides"),
                    row("ITEM0002", "Invented lantern signals")
                ]),
            ),
            "/users/475/collections?format=json&include=data&limit=100&start=0" => {
                let mut headers = version(7);
                headers.push(("Total-Results", "0".into()));
                (200, headers, json!([]))
            }
            _ => (404, vec![], json!("Not found")),
        }
    }

    impl Fake {
        fn new() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = url::Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let refuse = Arc::new(AtomicBool::new(false));
            let empty = Arc::new(AtomicBool::new(false));
            let stop = Arc::new(AtomicBool::new(false));
            let (seen, refusing, emptied, stopped) = (requests.clone(), refuse.clone(), empty.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    let Ok((mut socket, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    socket.set_nonblocking(false).unwrap();
                    let mut read = BufReader::new(socket.try_clone().unwrap());
                    let mut line = String::new();
                    read.read_line(&mut line).unwrap();
                    let (mut key, mut known) = (String::new(), None);
                    loop {
                        let mut header = String::new();
                        read.read_line(&mut header).unwrap();
                        if header == "\r\n" || header.is_empty() {
                            break;
                        }
                        let (name, value) = header.split_once(':').unwrap();
                        match name.to_ascii_lowercase().as_str() {
                            "zotero-api-key" => key = value.trim().to_owned(),
                            "if-modified-since-version" => known = value.trim().parse().ok(),
                            _ => {}
                        }
                    }
                    let target = line.split_whitespace().nth(1).unwrap().to_owned();
                    seen.lock().unwrap().push(target.clone());
                    let (status, headers, body) = answer(
                        &target,
                        &key,
                        known,
                        refusing.load(Ordering::Relaxed),
                        emptied.load(Ordering::Relaxed),
                    );
                    let body = if body.is_null() {
                        String::new()
                    } else {
                        body.to_string()
                    };
                    let mut reply = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (name, value) in headers {
                        reply.push_str(&format!("{name}: {value}\r\n"));
                    }
                    reply.push_str("\r\n");
                    reply.push_str(&body);
                    let _ = socket.write_all(reply.as_bytes());
                }
            });
            Self {
                url,
                requests,
                refuse,
                empty,
                stop,
            }
        }

        fn engine(&self, place: &std::path::Path, key: Option<&str>) -> Engine {
            engine_at(self.url.clone(), place, key)
        }

        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut *self.requests.lock().unwrap())
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    fn engine_at(url: url::Url, place: &std::path::Path, key: Option<&str>) -> Engine {
        let mut engine = Engine::new().unwrap().without_file_watches();
        let owners = Arc::get_mut(&mut engine.resources).unwrap();
        owners.web.get_mut().unwrap().test = Some(TestPlace {
            key: Mutex::new(key.map(str::to_owned)),
            cache: place.join("cache"),
            http: Arc::new(Http::local(url)),
            transport: None,
        });
        engine
    }

    fn titles(engine: &Engine) -> Vec<String> {
        let found = engine
            .search(
                &crate::request::SearchRequest {
                    query: "invented".into(),
                    limit: 10,
                    libraries: None,
                    tag: None,
                    collection: None,
                    display: None,
                    context: None,
                    interpret_locator: false,
                },
                &Cancellation::default(),
            )
            .unwrap();
        let mut titles: Vec<String> = found
            .hits
            .iter()
            .filter_map(|hit| hit.item.object.as_record())
            .filter_map(|record| record.csl.get("title").and_then(Value::as_str).map(str::to_owned))
            .collect();
        titles.sort();
        titles
    }

    fn web_info(engine: &Engine) -> LibraryInfo {
        let listed = engine.libraries().unwrap().libraries;
        let [info] = listed.as_slice() else {
            panic!("one library, not {listed:?}")
        };
        info.clone()
    }

    const USER: WebLibrary = WebLibrary::User(475);

    /// The same answers without a socket, so a request can time out immediately.
    #[derive(Default, Clone)]
    pub(super) struct InMemory {
        requests: Arc<Mutex<Vec<String>>>,
        empty: Arc<AtomicBool>,
        timeout_collections: Arc<AtomicBool>,
    }

    impl InMemory {
        fn engine(&self, place: &std::path::Path) -> Engine {
            let mut engine = engine_at(url::Url::parse("http://127.0.0.1:0/").unwrap(), place, Some(KEY));
            let owners = Arc::get_mut(&mut engine.resources).unwrap();
            owners.web.get_mut().unwrap().test.as_mut().unwrap().transport = Some(Arc::new(Mutex::new(self.clone())));
            engine
        }

        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut *self.requests.lock().unwrap())
        }
    }

    impl WebTransport for InMemory {
        fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
            let target = format!("/{path}");
            self.requests.lock().unwrap().push(target.clone());
            if path.contains("/collections?") && self.timeout_collections.load(Ordering::Relaxed) {
                return Err(TransportError::TimedOut);
            }
            let (status, headers, mut body) = answer(&target, KEY, known, false, self.empty.load(Ordering::Relaxed));
            if path.contains("/items?itemKey=") {
                let rows = body.as_array_mut().unwrap();
                rows.push(rows[0].clone());
            }
            Ok(Response {
                status,
                headers: headers
                    .into_iter()
                    .map(|(name, value)| (name.to_owned(), value))
                    .collect(),
                body: body.to_string().into_bytes(),
            })
        }
    }

    #[test]
    fn a_copied_citation_uses_only_the_kept_zotero_copy_even_when_a_sync_is_due() {
        use crate::system_actions::{Spotlight, perform};
        use ibis_core::contract::{Language, system_actions::*};

        let fake = InMemory::default();
        let place = tempfile::tempdir().unwrap();
        let settings = place.path().join("settings.json");
        std::fs::write(
            &settings,
            r#"{"schema_version":2,"online_actions":true,"library":{"zotero-web":[{"user":475}]}}"#,
        )
        .unwrap();
        let check = || {
            let engine = fake.engine(place.path());
            let request = SystemActionRequest {
                language: Language::English,
                file: None,
                action: SystemAction::CheckCopiedCitation {
                    text: "Vale, T. (2024). Invented harbour tides.".into(),
                },
            };
            let result = perform(request, &settings, || Ok(engine.clone()), &mut Spotlight::default());
            engine.wait_for_web();
            assert!(fake.asked().is_empty());
            assert!(engine.resources.web.recover_lock().pace.tried.is_empty());
            result
        };
        // No copy yet. A local check must not start the first sync either.
        assert_eq!(check().err().unwrap().reason, Some(ErrorReason::ZoteroWebUnfinished));
        fake.engine(place.path())
            .open_zotero_web(Some(&[USER]), false, &Cancellation::default())
            .unwrap();
        assert_eq!(fake.asked().len(), 3);
        // A new engine has never tried to sync, so a normal open would refresh.
        let SystemActionResult::CitationReview { review } = check().unwrap() else {
            panic!("expected a review")
        };
        assert_eq!(review.rows.len(), 1);
        assert!(matches!(review.rows[0].status, CitationReviewStatus::InLibrary));
    }

    #[test]
    fn sync_reports_unique_references_when_zotero_repeats_a_row() {
        let fake = InMemory::default();
        let place = tempfile::tempdir().unwrap();
        let engine = fake.engine(place.path());
        engine
            .open_zotero_web(Some(&[USER]), false, &Cancellation::default())
            .unwrap();
        assert_eq!(web_info(&engine).objects, 2);
        assert_eq!(titles(&engine), ["Invented harbour tides", "Invented lantern signals"]);
        assert_eq!(fake.asked().len(), 3);
    }

    #[test]
    fn a_collection_timeout_atomically_checkpoints_an_update_for_another_engine() {
        use std::io::Read;
        let fake = InMemory::default();
        let place = tempfile::tempdir().unwrap();
        let cancel = Cancellation::default();
        fake.empty.store(true, Ordering::Relaxed);
        let engine = fake.engine(place.path());
        engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
        let last = web_info(&engine).updated_at_ms;
        let path = place.path().join("cache/user-475.json");
        let mut reader = std::fs::File::open(&path).unwrap();

        fake.empty.store(false, Ordering::Relaxed);
        fake.timeout_collections.store(true, Ordering::Relaxed);
        engine.owner_pace_reset();
        engine.open_zotero_web(None, true, &cancel).unwrap();
        let info = web_info(&engine);
        assert_eq!(info.refresh_reason, Some(ErrorReason::ZoteroWebUnfinished));
        assert_eq!((info.objects, info.updated_at_ms), (0, last));
        // An existing reader sees the old file intact. A new one sees the checkpoint.
        let mut old = Vec::new();
        reader.read_to_end(&mut old).unwrap();
        assert!(!WebCopy::from_bytes(&old, USER).unwrap().carrying_on());
        let kept = WebCopy::from_bytes(&std::fs::read(&path).unwrap(), USER).unwrap();
        assert!(kept.carrying_on());
        assert_eq!(kept.synced_at_ms(), Some(last));

        fake.asked();
        fake.timeout_collections.store(false, Ordering::Relaxed);
        let other = fake.engine(place.path());
        assert_eq!(
            other.zotero_web_sync(&[USER]),
            WebSync::Done {
                synced_at_ms: Some(last),
                failure: Some(web_error(WebError::Unfinished)),
            }
        );
        other.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
        other.wait_for_web();
        assert_eq!(titles(&other).len(), 2);
        assert_eq!(
            fake.asked(),
            [
                "/users/475/items/top?format=versions",
                "/users/475/collections?format=json&include=data&limit=100&start=0",
            ]
        );
        assert_eq!(web_info(&other).objects, 2);
        assert_eq!(web_info(&other).refresh_reason, None);
        assert!(matches!(
            engine.zotero_web_sync(&[USER]),
            WebSync::Done { failure: None, .. }
        ));
    }

    #[test]
    fn last_sync_has_a_display_value_after_another_engine_syncs() {
        use ibis_core::contract::settings::{SettingsDetailRequest, SettingsDetailTarget, SettingsReadRequest};
        let fake = InMemory::default();
        let place = tempfile::tempdir().unwrap();
        let settings = crate::settings::Owner::open(place.path().join("settings.json"));
        let engine = fake.engine(place.path());
        let sync_row = || {
            let mut saved =
                crate::settings::native::read_settings(SettingsReadRequest::Read {}, &settings, None).unwrap();
            saved.zotero_web = vec![USER.to_string()];
            let page = crate::settings::detail::read(
                SettingsDetailRequest {
                    target: SettingsDetailTarget::ZoteroWeb {},
                    query: None,
                },
                saved,
                &[],
                &engine,
                || unreachable!(),
            )
            .unwrap();
            page.groups
                .into_iter()
                .flat_map(|group| group.rows)
                .find(|row| row.id == "sync")
                .unwrap()
        };
        assert_eq!(sync_row().value.as_deref(), Some("Not synced yet"));
        let other = fake.engine(place.path());
        other
            .open_zotero_web(Some(&[USER]), false, &Cancellation::default())
            .unwrap();
        let row = sync_row();
        let at = jiff::Timestamp::from_millisecond(web_info(&other).updated_at_ms as i64)
            .unwrap()
            .to_zoned_datetime(jiff::tz::TimeZone::system());
        assert_eq!(row.value, Some(at.strftime("%Y-%m-%d %H:%M").to_string()));
        assert_eq!(row.timestamp, None);
    }

    #[test]
    fn a_key_is_checked_before_it_is_saved_and_lists_what_it_reads() {
        let fake = Fake::new();
        let place = tempfile::tempdir().unwrap();
        let engine = fake.engine(place.path(), None);
        let cancel = Cancellation::default();
        assert_eq!(
            engine.zotero_web_account(&cancel).unwrap_err().reason,
            Some(ErrorReason::ZoteroWebKeyNeeded)
        );
        let refused = engine
            .save_zotero_web_key("WrongKey0123456789abcdef", &cancel)
            .unwrap_err();
        assert_eq!(refused.reason, Some(ErrorReason::ZoteroWebKeyRefused));
        assert!(!engine.zotero_web_key_saved().unwrap());
        // Nothing that is not a key's shape reaches a header.
        let shaped = engine.save_zotero_web_key("key\r\nX-Other: 1", &cancel).unwrap_err();
        assert_eq!(shaped.code, ErrorCode::BadInput);
        let account = engine.save_zotero_web_key(&format!("  {KEY}\n"), &cancel).unwrap();
        assert!(engine.zotero_web_key_saved().unwrap());
        assert_eq!(
            account.libraries,
            [
                ZoteroWebChoice {
                    library: USER,
                    name: "My Library".into()
                },
                ZoteroWebChoice {
                    library: WebLibrary::Group(42),
                    name: "Invented lab".into()
                }
            ]
        );
        engine.forget_zotero_web(&[], true).unwrap();
        assert!(!engine.zotero_web_key_saved().unwrap());
    }

    #[test]
    fn a_library_opens_from_zotero_org_then_from_its_copy_offline_and_keeps_it_through_a_refused_key() {
        let fake = Fake::new();
        let place = tempfile::tempdir().unwrap();
        let cancel = Cancellation::default();

        // Without a key there is nothing to show.
        let engine = fake.engine(place.path(), None);
        let failure = engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap_err();
        assert_eq!(failure.reason, Some(ErrorReason::ZoteroWebKeyNeeded));
        assert!(fake.asked().is_empty());
        assert!(matches!(
            engine.zotero_web_sync(&[USER]),
            WebSync::Done { synced_at_ms: None, failure: Some(failure) }
                if failure.reason == Some(ErrorReason::ZoteroWebKeyNeeded)
        ));

        let engine = fake.engine(place.path(), Some(KEY));
        engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
        assert_eq!(titles(&engine), ["Invented harbour tides", "Invented lantern signals"]);
        let info = web_info(&engine);
        assert_eq!(
            (info.kind, info.zotero_web, info.refresh_error),
            (LibraryKind::ZoteroWeb, Some(USER), None)
        );
        assert_eq!(fake.asked().len(), 3);
        assert!(place.path().join("cache/user-475.json").is_file());
        let WebSync::Done {
            synced_at_ms: Some(synced),
            failure: None,
        } = engine.zotero_web_sync(&[USER])
        else {
            panic!("a read library has a sync time")
        };
        assert_eq!(synced, info.updated_at_ms);
        // A sync another process made shows too: the copy on this computer says when.
        let other = fake.engine(place.path(), Some(KEY));
        assert!(matches!(other.zotero_web_sync(&[USER]), WebSync::Done { synced_at_ms: Some(at), .. } if at == synced));

        // Soon after, nothing is asked; asked for, only "anything new?".
        engine.open_zotero_web(None, false, &cancel).unwrap();
        assert!(fake.asked().is_empty());
        engine.owner_pace_reset();
        engine.open_zotero_web(None, true, &cancel).unwrap();
        assert_eq!(fake.asked(), ["/users/475/items/top?format=versions"]);

        // Offline, a new engine opens the kept copy and says why it is not current.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let unreachable = url::Url::parse(&format!("http://{}/", closed.local_addr().unwrap())).unwrap();
        drop(closed);
        let offline = engine_at(unreachable, place.path(), Some(KEY));
        offline.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
        offline.wait_for_web();
        assert_eq!(titles(&offline), ["Invented harbour tides", "Invented lantern signals"]);
        let info = web_info(&offline);
        assert_eq!(info.refresh_reason, Some(ErrorReason::OnlineOffline));

        // A refused key keeps the references and names the fix.
        fake.refuse.store(true, Ordering::Relaxed);
        let refused = fake.engine(place.path(), Some(KEY));
        refused.open_zotero_web(Some(&[USER]), true, &cancel).unwrap();
        assert_eq!(titles(&refused).len(), 2);
        let info = web_info(&refused);
        assert_eq!(info.refresh_reason, Some(ErrorReason::ZoteroWebKeyRefused));
        assert!(matches!(
            refused.zotero_web_sync(&[USER]),
            WebSync::Done { synced_at_ms: Some(_), failure: Some(failure) }
                if failure.reason == Some(ErrorReason::ZoteroWebKeyRefused)
        ));
        let said = crate::library::LoadError::ZoteroWeb(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::ZoteroWebKeyRefused,
        ))
        .to_string();
        assert!(said.contains("API key"), "{said}");

        // Forgetting the copy leaves zotero.org alone and the next open reads it again.
        refused.forget_zotero_web(&[USER], false).unwrap();
        assert!(!place.path().join("cache/user-475.json").exists());
    }

    #[test]
    fn forget_reports_an_unremovable_copy() {
        let place = tempfile::tempdir().unwrap();
        let engine = engine_at("http://127.0.0.1:1234/".parse().unwrap(), place.path(), None);
        engine.forget_zotero_web(&[USER], false).unwrap();
        std::fs::create_dir_all(place.path().join("cache/user-475.json")).unwrap();
        assert!(engine.forget_zotero_web(&[USER], false).is_err());
    }

    #[test]
    fn a_copy_another_process_finished_replaces_an_early_empty_one_without_syncing_again() {
        let fake = Fake::new();
        let place = tempfile::tempdir().unwrap();
        let cancel = Cancellation::default();

        // Read before Zotero uploaded anything: a whole, empty library.
        fake.empty.store(true, Ordering::Relaxed);
        let picker = fake.engine(place.path(), Some(KEY));
        picker.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
        assert!(titles(&picker).is_empty());

        // Another process, such as `ibis zotero-web sync`, reads the uploaded library and keeps it.
        fake.empty.store(false, Ordering::Relaxed);
        let cli = fake.engine(place.path(), Some(KEY));
        cli.open_zotero_web(Some(&[USER]), true, &cancel).unwrap();
        assert_eq!(titles(&cli), ["Invented harbour tides", "Invented lantern signals"]);
        fake.asked();

        // The picker takes up that copy at its next opening, before its own sync is due.
        picker.open_zotero_web(None, false, &cancel).unwrap();
        assert_eq!(titles(&picker), ["Invented harbour tides", "Invented lantern signals"]);
        assert!(fake.asked().is_empty());
        assert!(matches!(
            picker.zotero_web_sync(&[USER]),
            WebSync::Done {
                synced_at_ms: Some(_),
                failure: None
            }
        ));
        // Its own write is not news to it.
        picker.open_zotero_web(None, false, &cancel).unwrap();
        assert!(!picker.resources.web.recover_lock().current.kept_since(USER));
    }
}

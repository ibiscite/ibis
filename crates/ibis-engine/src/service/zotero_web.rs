//! zotero.org libraries, for people who use Zotero without its app.
//!
//! The person's API key lives in the system's password store, under one
//! account the CLI and every app share; requests and results never carry it
//! back out. Each library's last complete read is kept in the cache folder,
//! so it searches offline and opens at once. A sync asks zotero.org only what
//! changed, at most every few minutes unless the person asks, and a failed
//! sync keeps the copy, with the reason in the library's health.
//! Read-only: writes stay in Zotero.

use super::sources::info;
use super::{Engine, LibraryInfo, State, error};
use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryKind};
use ibis_core::zotero::WebLibrary;
use ibis_os::sync::MutexExt;
use ibis_sources::zotero_local::api::{Response, TransportError};
use ibis_sources::zotero_web::{self, KeyAccess, Limits, WebCopy, WebError, WebTransport};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The password-store account that holds the key.
pub const ACCOUNT: &str = "zotero.org";
/// An automatic sync waits this long after the last one.
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// A sync asked for, or a first read, waits at least this long after the last.
const SYNC_AGAIN: Duration = Duration::from_secs(10);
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
    chosen: Vec<WebLibrary>,
    copies: BTreeMap<WebLibrary, WebCopy>,
    /// The failure of each library's last sync, cleared by a good one.
    failures: BTreeMap<WebLibrary, EngineError>,
    /// The kept file each copy came from or went to, so a copy another
    /// engine or process kept since is read instead of syncing again.
    stamps: BTreeMap<WebLibrary, Stamp>,
    #[cfg(test)]
    pace: Pace,
    #[cfg(test)]
    pub(crate) test: Option<TestPlace>,
}

/// Where tests keep the key and the copies instead of the real places.
#[cfg(test)]
pub(crate) struct TestPlace {
    pub key: Mutex<Option<String>>,
    pub cache: PathBuf,
    pub http: std::sync::Arc<crate::online::http::Http>,
    transport: Option<tests::InMemory>,
}

pub(super) type WebLock = Mutex<WebOwner>;

/// When this process last synced, and until when zotero.org asked it to
/// wait: one pace for every engine, since each library choice opens its own.
#[derive(Default)]
struct Pace {
    tried: Option<Instant>,
    wait_until: Option<Instant>,
}

#[cfg(not(test))]
static PACE: Mutex<Pace> = Mutex::new(Pace {
    tried: None,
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

fn store_error(_: ibis_os::secrets::SecretError) -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebKeyStore)
}

struct Transport<'a> {
    http: &'a crate::online::http::Http,
    key: &'a str,
}

impl WebTransport for Transport<'_> {
    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
        self.http.zotero_web(path, self.key, known)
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

    fn wait(&mut self, seconds: u64) {
        let until = Instant::now() + Duration::from_secs(seconds.clamp(1, 3600));
        self.pace(|pace| pace.wait_until = Some(until));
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
        if crate::settings::test_profile() {
            return Ok(None);
        }
        ibis_os::secrets::read(ACCOUNT).map_err(store_error)
    }

    fn write_key(&self, key: Option<&str>) -> Result<(), EngineError> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            *test.key.recover_lock() = key.map(str::to_owned);
            return Ok(());
        }
        match key {
            Some(key) => ibis_os::secrets::write(ACCOUNT, key),
            None => ibis_os::secrets::delete(ACCOUNT),
        }
        .map_err(store_error)
    }

    /// The kept copy of `library`, or a new one when none is kept or it is unreadable.
    fn load(&mut self, library: WebLibrary) -> WebCopy {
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
        let path = self.cache()?.join(copy_name(library));
        let before = stamp(&path)?;
        let file = std::fs::File::open(&path).ok()?;
        let mut bytes = Vec::new();
        use std::io::Read;
        file.take(zotero_web::MAX_COPY_BYTES + 1).read_to_end(&mut bytes).ok()?;
        Some((WebCopy::from_bytes(&bytes, library)?, before))
    }

    /// Whether the kept file changed since this engine read or kept it.
    fn kept_since(&self, library: WebLibrary) -> bool {
        let now = self.cache().and_then(|cache| stamp(&cache.join(copy_name(library))));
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
                self.copies.insert(library, kept);
                true
            }
            None => false,
        }
    }

    /// Keep `copy` privately; a copy that cannot be kept is read again next time.
    fn keep(&mut self, copy: &WebCopy) {
        let Some(cache) = self.cache() else {
            return;
        };
        if std::fs::create_dir_all(&cache).is_err() {
            return;
        }
        // The copies hold the person's references: only they may read them.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o700));
        }
        let path = cache.join(copy_name(copy.library()));
        // A checkpoint can hold both the old and new versions of many items.
        // Never replace a readable file with one we cannot read back.
        let bytes = copy.to_bytes();
        if bytes.is_empty() || bytes.len() as u64 > zotero_web::MAX_COPY_BYTES {
            return;
        }
        if let Ok(staged) = ibis_os::atomic_file::AtomicFile::new(&path, &bytes)
            && staged.replace().is_ok()
            && let Some(kept) = stamp(&path)
        {
            self.stamps.insert(copy.library(), kept);
        }
    }

    fn forget(&mut self, library: WebLibrary) {
        if let Some(cache) = self.cache() {
            let _ = std::fs::remove_file(cache.join(copy_name(library)));
        }
        self.stamps.remove(&library);
    }
}

impl Engine {
    /// Open `libraries`, or the open ones again: kept copies at once, then a
    /// sync when one is due, `reload` asks for one, or a library has never
    /// been read whole. Fails only when a library has nothing to show.
    pub(crate) fn open_zotero_web(
        &self,
        libraries: Option<&[WebLibrary]>,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        cancel.check()?;
        let mut owner = self.resources.web.recover_lock();
        let chosen = match libraries {
            Some(libraries) => libraries.to_vec(),
            None => owner.chosen.clone(),
        };
        if chosen.is_empty() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::NoLibraryChosen));
        }
        // A different selection is staged independently. Until every copy
        // can be published, the previous selection remains usable.
        let previous = (!owner.chosen.is_empty() && owner.chosen != chosen).then(|| {
            (
                std::mem::take(&mut owner.chosen),
                std::mem::take(&mut owner.copies),
                std::mem::take(&mut owner.failures),
                std::mem::take(&mut owner.stamps),
            )
        });
        let result = self.open_web_selection(&mut owner, chosen, reload, cancel);
        if result.is_err()
            && let Some((chosen, copies, failures, stamps)) = previous
        {
            owner.chosen = chosen;
            owner.copies = copies;
            owner.failures = failures;
            owner.stamps = stamps;
        }
        result
    }

    fn open_web_selection(
        &self,
        owner: &mut WebOwner,
        chosen: Vec<WebLibrary>,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let mut changed = Vec::new();
        for &library in &chosen {
            if !owner.copies.contains_key(&library) {
                let copy = owner.load(library);
                owner.copies.insert(library, copy);
                changed.push(library);
            } else if owner.catch_up(library) {
                changed.push(library);
            }
        }
        owner.chosen = chosen.clone();
        let now = Instant::now();
        let (waiting, tried) = owner.pace(|pace| (pace.wait_until.is_some_and(|until| now < until), pace.tried));
        let incomplete = owner.copies.values().any(|copy| !copy.complete());
        // A sync cut short by its time carries on at once, so a large library arrives in minutes.
        let unfinished = owner
            .failures
            .values()
            .any(|failure| failure.reason == Some(ErrorReason::ZoteroWebUnfinished));
        let since = tried.map(|tried| now.duration_since(tried));
        let due = since.is_none_or(|since| since >= SYNC_EVERY);
        // Asking again at once only repeats the answer just given.
        let asked = since.is_none_or(|since| since >= SYNC_AGAIN);
        if !waiting && (due || unfinished || (asked && (reload || incomplete))) {
            owner.pace(|pace| pace.tried = Some(now));
            changed.extend(self.sync_web(owner, cancel)?);
        }
        if let Some(library) = chosen
            .iter()
            .find(|library| owner.copies.get(library).is_none_or(|copy| !copy.complete()))
        {
            return Err(owner.failures.get(library).copied().unwrap_or_else(|| {
                EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebUnfinished)
            }));
        }
        if !changed.is_empty() || !self.web_published(&chosen)? {
            self.publish_web(owner, cancel)?;
        }
        Ok(())
    }

    /// Sync every chosen library; returns those whose copy or health changed.
    fn sync_web(&self, owner: &mut WebOwner, cancel: &Cancellation) -> Result<Vec<WebLibrary>, EngineError> {
        let before = owner.failures.clone();
        let key = match owner.read_key() {
            Ok(Some(key)) => Some(key),
            Ok(None) => {
                let needed = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebKeyNeeded);
                for &library in &owner.chosen {
                    owner.failures.insert(library, needed);
                }
                None
            }
            Err(failure) => {
                for &library in &owner.chosen {
                    owner.failures.insert(library, failure);
                }
                None
            }
        };
        let mut changed = Vec::new();
        if let Some(key) = key {
            let http = owner.http();
            let mut transport = Transport { http: &http, key: &key };
            #[cfg(test)]
            let mut fake = owner.test.as_ref().and_then(|test| test.transport.clone());
            #[cfg(test)]
            let transport: &mut dyn WebTransport = match &mut fake {
                Some(fake) => fake,
                None => &mut transport,
            };
            #[cfg(not(test))]
            let transport = &mut transport;
            let started = Instant::now();
            let cancelled = || cancel.is_cancelled();
            for library in owner.chosen.clone() {
                let Some(mut copy) = owner.copies.remove(&library) else {
                    continue;
                };
                let limits = Limits {
                    elapsed: SYNC_WITHIN.saturating_sub(started.elapsed()),
                    ..Limits::default()
                };
                let synced = copy.sync_within(transport, super::now_ms(), limits, &cancelled);
                match synced {
                    Ok(synced) => {
                        if let Some(seconds) = synced.backoff {
                            owner.wait(seconds);
                        }
                        owner.keep(&copy);
                        owner.failures.remove(&library);
                        if synced.changed {
                            changed.push(library);
                        }
                    }
                    Err(WebError::Cancelled) => {}
                    Err(failure) => {
                        if let WebError::Busy { seconds } = failure {
                            owner.wait(seconds);
                        }
                        // Keep what the read fetched, so the next sync, here or in
                        // another process, carries on instead of starting again.
                        if !copy.complete() || copy.carrying_on() {
                            owner.keep(&copy);
                        }
                        owner.failures.insert(library, web_error(failure));
                    }
                }
                owner.copies.insert(library, copy);
                if matches!(synced, Err(WebError::Cancelled)) {
                    return Err(error(ErrorCode::Cancelled));
                }
            }
        }
        changed.extend(
            owner
                .chosen
                .iter()
                .copied()
                .filter(|library| before.get(library) != owner.failures.get(library)),
        );
        Ok(changed)
    }

    /// Whether every chosen library is published, and nothing else from zotero.org.
    fn web_published(&self, chosen: &[WebLibrary]) -> Result<bool, EngineError> {
        let state = self.state()?;
        let published: Vec<WebLibrary> = state.libraries.values().filter_map(|info| info.zotero_web).collect();
        Ok(published.len() == chosen.len() && chosen.iter().all(|library| published.contains(library)))
    }

    /// Publish every complete copy, with its last sync's failure, in place of
    /// the zotero.org libraries published before.
    fn publish_web(&self, owner: &WebOwner, cancel: &Cancellation) -> Result<(), EngineError> {
        let cancelled = || cancel.is_cancelled();
        let mut loaded = Vec::new();
        for library in &owner.chosen {
            let Some(copy) = owner.copies.get(library).filter(|copy| copy.complete()) else {
                continue;
            };
            let read = copy.loaded(&cancelled).map_err(super::sources::zotero_error)?;
            let mut observed: LibraryInfo = info(&read);
            observed.zotero_web = Some(*library);
            observed.updated_at_ms = copy.synced_at_ms().unwrap_or(observed.updated_at_ms);
            if let Some(failure) = owner.failures.get(library) {
                observed.refresh_error = Some(failure.code);
                observed.refresh_reason = failure.reason;
            }
            loaded.push((observed, read));
        }
        cancel.check()?;
        let _operation = self.resources.operation.recover_lock();
        let _publication = self.shared.publication.recover_lock();
        let current = self.snapshot()?;
        for (_, read) in &mut loaded {
            if let Some(read) = std::sync::Arc::get_mut(read) {
                read.snapshot.reuse_unchanged(current.as_ref());
            }
        }
        let mut state = self.shared.state.write().map_err(|_| error(ErrorCode::Internal))?;
        let entries = loaded
            .iter()
            .map(|(observed, read)| (observed.clone(), &read.snapshot))
            .collect();
        let next = State::replacement(&state, entries, |old| old.kind == LibraryKind::ZoteroWeb)?;
        *state = std::sync::Arc::new(next);
        drop(state);
        self.shared.notify()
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
        let mut owner = self.resources.web.recover_lock();
        let account = account(&owner.http(), key, cancel)?;
        owner.write_key(Some(key))?;
        owner.pace(|pace| *pace = Pace::default());
        Ok(account)
    }

    /// What the saved key reads.
    pub(crate) fn zotero_web_account(&self, cancel: &Cancellation) -> Result<ZoteroWebAccount, EngineError> {
        let (key, http) = self.glance(|owner, _| Ok::<_, EngineError>((owner.read_key()?, owner.http())))?;
        let key =
            key.ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebKeyNeeded))?;
        account(&http, &key, cancel)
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
            if busy {
                return WebSync::Running;
            }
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
        for &library in libraries {
            owner.forget(library);
        }
        Ok(())
    }
}

#[cfg(test)]
impl Engine {
    fn owner_pace_reset(&self) {
        self.resources.web.recover_lock().pace = Pace::default();
    }
}

fn account(
    http: &crate::online::http::Http,
    key: &str,
    cancel: &Cancellation,
) -> Result<ZoteroWebAccount, EngineError> {
    let mut transport = Transport { http, key };
    let cancelled = || cancel.is_cancelled();
    let access: KeyAccess = zotero_web::key_access(&mut transport, &cancelled).map_err(web_error)?;
    let mut libraries = Vec::new();
    if access.user_library {
        libraries.push(ZoteroWebChoice {
            library: WebLibrary::User(access.user_id),
            name: crate::catalogue::say(None, "settings-zotero-web-my-library", &[]),
        });
    }
    if access.all_groups || !access.groups.is_empty() {
        let mut groups = zotero_web::groups(&mut transport, access.user_id, &cancelled).map_err(web_error)?;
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
    use super::*;
    use crate::online::http::Http;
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
            owners.web.get_mut().unwrap().test.as_mut().unwrap().transport = Some(self.clone());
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
        cli.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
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
        assert!(!picker.resources.web.recover_lock().kept_since(USER));
    }

    #[test]
    fn a_library_that_keeps_changing_is_still_arriving() {
        assert_eq!(
            web_error(WebError::Changing).reason,
            Some(ErrorReason::ZoteroWebUnfinished)
        );
    }
}

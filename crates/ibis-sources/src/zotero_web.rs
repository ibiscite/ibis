//! zotero.org libraries, read with the Zotero Web API (version 3) and the
//! person's own API key, for people who use Zotero without its app.
//!
//! Read-only: every request is a GET. The transport sends each one to
//! `https://api.zotero.org/` with the key; this module never touches the
//! network or the key. The last complete read is kept as a [`WebCopy`], so
//! the library searches while offline, and the next sync asks only whether
//! the library changed and fetches just the items whose version moved
//! (zotero.org's syncing guide). A sync that sees the library change while it
//! reads starts again, and a failed sync leaves the copy as it was.

use crate::zotero_local::CollectionData;
use crate::zotero_local::api::{Response, TransportError};
use crate::zotero_local::live::{self, LiveError, LiveWarning};
use crate::zotero_local::valid_key;
use crate::{LoadedLibrary, SourceWarning, WarningCode};
use ibis_core::contract::{LibraryId, LibraryKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;

/// Items asked for in one request, as many as zotero.org allows.
const BATCH: usize = 50;
/// Collections asked for in one request.
const PAGE: usize = 100;
/// A copy file larger than this is not read.
pub const MAX_COPY_BYTES: u64 = 512 * 1024 * 1024;
const COPY_VERSION: u32 = 2;

pub use ibis_core::zotero::WebLibrary;

fn prefix(library: WebLibrary) -> String {
    match library {
        WebLibrary::User(id) => format!("users/{id}"),
        WebLibrary::Group(id) => format!("groups/{id}"),
    }
}

/// The id a zotero.org library has in Ibis, the same on every computer.
pub fn library_id(library: WebLibrary) -> LibraryId {
    crate::identity::library_id(LibraryKind::ZoteroWeb, &[b"zotero.org", library.to_string().as_bytes()])
}

/// Sends one GET to zotero.org. `path` follows `https://api.zotero.org/`;
/// `known` is the library version the caller holds, sent so zotero.org can
/// answer "not modified".
pub trait WebTransport {
    /// A server delay observed on a different library or account request.
    fn wait_seconds(&self) -> Option<u64> {
        None
    }

    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError>;
}

/// Why zotero.org could not be read. Fixed words; never a key or content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WebError {
    #[error("zotero.org could not be reached")]
    Offline,
    #[error("zotero.org did not answer in time")]
    TimedOut,
    #[error("zotero.org refused the API key: it is wrong, was deleted, or cannot read this library")]
    KeyRefused,
    #[error("zotero.org has no such library, or the key cannot see it")]
    LibraryNotFound,
    #[error("zotero.org asked Ibis to wait {seconds} seconds")]
    Busy { seconds: u64 },
    #[error("the library kept changing while it was read")]
    Changing,
    #[error("zotero.org's answer was incomplete")]
    Incomplete,
    #[error("the library is larger than Ibis reads")]
    Limit,
    #[error("zotero.org was still sending the library when the time for this sync ran out")]
    Unfinished,
    #[error("reading zotero.org was cancelled")]
    Cancelled,
    #[error("zotero.org answered with an unexpected status ({0})")]
    Status(u16),
}

impl From<LiveError> for WebError {
    fn from(error: LiveError) -> Self {
        match error {
            LiveError::Transport(TransportError::Unreachable | TransportError::TimedOut) => Self::Offline,
            LiveError::Transport(TransportError::TooLarge) | LiveError::Limit => Self::Limit,
            LiveError::Cancelled => Self::Cancelled,
            LiveError::Changing => Self::Changing,
            LiveError::Status(status) => Self::Status(status),
            _ => Self::Incomplete,
        }
    }
}

/// What a key may read, from `keys/current`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyAccess {
    /// The zotero.org user who made the key.
    pub user_id: u64,
    /// The key reads that user's personal library.
    pub user_library: bool,
    /// The key reads every group the user is in.
    pub all_groups: bool,
    /// Groups the key reads one by one.
    pub groups: Vec<u64>,
}

impl KeyAccess {
    pub fn reads(&self, library: WebLibrary) -> bool {
        match library {
            WebLibrary::User(id) => id == self.user_id && self.user_library,
            WebLibrary::Group(id) => self.all_groups || self.groups.contains(&id),
        }
    }
}

/// A group library the key's user is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebGroup {
    pub id: u64,
    pub name: String,
}

/// Per-sync limits.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub requests: usize,
    pub bytes: usize,
    pub items: usize,
    pub elapsed: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            requests: 12_000,
            bytes: 512 * 1024 * 1024,
            items: 1_000_000,
            elapsed: Duration::from_secs(600),
        }
    }
}

struct Budget<'a> {
    limits: Limits,
    started: Instant,
    backoff: Option<u64>,
    cancelled: &'a dyn Fn() -> bool,
}

enum Answer {
    Read(Response),
    NotModified,
}

impl Budget<'_> {
    fn get(&mut self, transport: &mut dyn WebTransport, path: &str, known: Option<u64>) -> Result<Answer, WebError> {
        if (self.cancelled)() {
            return Err(WebError::Cancelled);
        }
        if let Some(seconds) = self.backoff.or_else(|| transport.wait_seconds()) {
            return Err(WebError::Busy { seconds });
        }
        if self.started.elapsed() >= self.limits.elapsed {
            return Err(WebError::Unfinished);
        }
        self.limits.requests = self.limits.requests.checked_sub(1).ok_or(WebError::Limit)?;
        let response = transport.get(path, known).map_err(|error| match error {
            TransportError::Unreachable => WebError::Offline,
            TransportError::TimedOut => WebError::TimedOut,
            TransportError::TooLarge => WebError::Limit,
            TransportError::Malformed => WebError::Incomplete,
        })?;
        if (self.cancelled)() {
            return Err(WebError::Cancelled);
        }
        self.limits.bytes = self
            .limits
            .bytes
            .checked_sub(response.body.len())
            .ok_or(WebError::Limit)?;
        self.backoff = backoff(&response);
        match response.status {
            200 => Ok(Answer::Read(response)),
            304 if known.is_some() => Ok(Answer::NotModified),
            304 => Err(WebError::Incomplete),
            401 | 403 => Err(WebError::KeyRefused),
            404 => Err(WebError::LibraryNotFound),
            429 | 503 => Err(WebError::Busy {
                seconds: self.backoff.unwrap_or(60),
            }),
            status => Err(WebError::Status(status)),
        }
    }
}

/// How many seconds zotero.org asks us to wait before any further request.
/// A successful response may still carry Backoff, including a conditional 304.
pub fn backoff(response: &Response) -> Option<u64> {
    let wait = response.header("Backoff").and_then(number);
    let wait = match response.status {
        429 | 503 => Some(wait.max(response.header("Retry-After").and_then(number)).unwrap_or(60)),
        _ => wait,
    };
    wait.map(|seconds| seconds.clamp(1, 3600))
}

fn number(text: &str) -> Option<u64> {
    (!text.is_empty() && text.len() <= 19 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn version(response: &Response) -> Result<u64, WebError> {
    response
        .header("Last-Modified-Version")
        .and_then(number)
        .ok_or(WebError::Incomplete)
}

fn json(response: &Response) -> Result<Value, WebError> {
    serde_json::from_slice(&response.body).map_err(|_| WebError::Incomplete)
}

/// What the key reads.
pub fn key_access(transport: &mut dyn WebTransport, cancelled: &dyn Fn() -> bool) -> Result<KeyAccess, WebError> {
    let mut budget = Budget {
        limits: Limits::default(),
        started: Instant::now(),
        backoff: None,
        cancelled,
    };
    let Answer::Read(response) = budget.get(transport, "keys/current", None)? else {
        return Err(WebError::Incomplete);
    };
    let value = json(&response)?;
    let user_id = value["userID"].as_u64().ok_or(WebError::Incomplete)?;
    let access = &value["access"];
    let user_library = access["user"]["library"] == true;
    let mut all_groups = false;
    let mut groups = Vec::new();
    if let Some(found) = access["groups"].as_object() {
        for (id, rights) in found {
            if rights["library"] != true {
                continue;
            }
            match id.as_str() {
                "all" => all_groups = true,
                id => groups.push(number(id).ok_or(WebError::Incomplete)?),
            }
        }
    }
    groups.sort_unstable();
    Ok(KeyAccess {
        user_id,
        user_library,
        all_groups,
        groups,
    })
}

/// The group libraries `user_id` is in, by name.
pub fn groups(
    transport: &mut dyn WebTransport,
    user_id: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<WebGroup>, WebError> {
    let mut budget = Budget {
        limits: Limits::default(),
        started: Instant::now(),
        backoff: None,
        cancelled,
    };
    let mut found = Vec::new();
    loop {
        let path = format!("users/{user_id}/groups?format=json&limit={PAGE}&start={}", found.len());
        let Answer::Read(response) = budget.get(transport, &path, None)? else {
            return Err(WebError::Incomplete);
        };
        let total = response.header("Total-Results").and_then(number);
        let rows = json(&response)?;
        let rows = rows.as_array().ok_or(WebError::Incomplete)?;
        for row in rows {
            let id = row["id"].as_u64().ok_or(WebError::Incomplete)?;
            let name = row["data"]["name"].as_str().unwrap_or_default();
            found.push(WebGroup {
                id,
                name: name.chars().filter(|c| !c.is_control()).take(256).collect(),
            });
        }
        if rows.is_empty() || total.is_none_or(|total| found.len() as u64 >= total) || found.len() > 10_000 {
            return Ok(found);
        }
    }
}

/// The result of a sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Synced {
    /// Something in the library changed since the last sync.
    pub changed: bool,
    /// zotero.org asked clients to wait this many seconds before the next request.
    pub backoff: Option<u64>,
}

type Collections = BTreeMap<String, (String, Option<String>)>;

/// Only complete pages from one listing can supply the next offset.
#[derive(Clone, Serialize, Deserialize)]
struct CollectionPages {
    version: u64,
    total: usize,
    rows: Collections,
}

/// The last complete read of one zotero.org library, kept on this computer.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebCopy {
    format: u32,
    library: WebLibrary,
    /// The library's version when it was read; 0 before the first read.
    version: u64,
    /// Every top-level item's version, kept or not.
    versions: Arc<BTreeMap<String, u64>>,
    /// Published and staging copies share immutable rows. A conditional
    /// check can update its timestamp without cloning every item payload.
    items: Arc<BTreeMap<String, Arc<Value>>>,
    collections: Arc<Collections>,
    /// When the last sync ended, in milliseconds since 1970; 0 before.
    synced_at_ms: u64,
    /// Rows a sync fetched before it stopped, by key with their version, so
    /// the next sync carries on instead of fetching them again. Never shown:
    /// only a complete read becomes the copy.
    pending: BTreeMap<String, (u64, Arc<Value>)>,
    pages: Option<CollectionPages>,
}

impl fmt::Debug for WebCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebCopy")
            .field("library", &self.library)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl WebCopy {
    /// A library not read yet.
    pub fn new(library: WebLibrary) -> Self {
        Self {
            format: COPY_VERSION,
            library,
            version: 0,
            versions: Arc::default(),
            items: Arc::default(),
            collections: Arc::default(),
            synced_at_ms: 0,
            pending: BTreeMap::new(),
            pages: None,
        }
    }

    /// The library has been read completely at least once.
    pub fn complete(&self) -> bool {
        self.version != 0
    }

    /// A sync stopped part way and kept what it fetched, for the next one.
    pub fn carrying_on(&self) -> bool {
        !self.pending.is_empty() || self.pages.is_some()
    }

    pub fn library(&self) -> WebLibrary {
        self.library
    }

    /// When the last successful sync ended, or `None` before the first.
    pub fn synced_at_ms(&self) -> Option<u64> {
        (self.synced_at_ms != 0).then_some(self.synced_at_ms)
    }

    /// The copy as bytes to keep in a private file.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// A kept copy of `library`, or `None` when it is not one.
    pub fn from_bytes(bytes: &[u8], library: WebLibrary) -> Option<Self> {
        if bytes.len() as u64 > MAX_COPY_BYTES {
            return None;
        }
        serde_json::from_slice::<Self>(bytes)
            .ok()
            .filter(|copy| copy.format == COPY_VERSION && copy.library == library)
            .filter(|copy| copy.items.keys().all(|key| copy.versions.contains_key(key)))
    }

    /// Bring the copy up to date with zotero.org. Only a complete, consistent
    /// read replaces it; any failure leaves it as it was.
    pub fn sync(
        &mut self,
        transport: &mut dyn WebTransport,
        now_ms: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Synced, WebError> {
        self.sync_within(transport, now_ms, Limits::default(), cancelled)
    }

    pub fn sync_within(
        &mut self,
        transport: &mut dyn WebTransport,
        now_ms: u64,
        limits: Limits,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Synced, WebError> {
        let mut budget = Budget {
            limits,
            started: Instant::now(),
            backoff: None,
            cancelled,
        };
        for _ in 0..3 {
            match self.read(transport, &mut budget) {
                Err(WebError::Changing) => continue,
                Err(WebError::TimedOut) if self.carrying_on() => return Err(WebError::Unfinished),
                Err(error) => return Err(error),
                Ok(synced) => {
                    self.synced_at_ms = now_ms;
                    return Ok(synced);
                }
            }
        }
        Err(WebError::Changing)
    }

    fn read(&mut self, transport: &mut dyn WebTransport, budget: &mut Budget<'_>) -> Result<Synced, WebError> {
        let prefix = prefix(self.library);
        let known = (self.version != 0).then_some(self.version);
        let response = match budget.get(transport, &format!("{prefix}/items/top?format=versions"), known)? {
            Answer::NotModified => {
                self.pending.clear();
                self.pages = None;
                return Ok(Synced {
                    changed: false,
                    backoff: budget.backoff,
                });
            }
            Answer::Read(response) => response,
        };
        let version = version(&response)?;
        if self.pages.as_ref().is_some_and(|pages| pages.version != version) {
            self.pages = None;
        }
        let listed = json(&response)?;
        let listed = listed.as_object().ok_or(WebError::Incomplete)?;
        if listed.len() > budget.limits.items {
            return Err(WebError::Limit);
        }
        let mut versions = BTreeMap::new();
        for (key, item_version) in listed {
            if !valid_key(key) {
                return Err(WebError::Incomplete);
            }
            versions.insert(key.clone(), item_version.as_u64().ok_or(WebError::Incomplete)?);
        }
        // Keep only progress that still matches this listing. Fetch directly
        // into pending so a later collection failure keeps every verified row.
        self.pending.retain(|key, (item_version, _)| {
            versions.get(key) == Some(item_version) && self.versions.get(key) != Some(item_version)
        });
        let wanted: Vec<String> = versions
            .iter()
            .filter(|(key, item_version)| {
                self.versions.get(*key) != Some(*item_version) && !self.pending.contains_key(*key)
            })
            .map(|(key, _)| key.clone())
            .collect();
        self.fetch(transport, budget, &prefix, version, &versions, &wanted)?;
        // Publish only after the last fallible request. Until then the last
        // complete version, its items and its collections stay together.
        if version != self.version {
            self.collections = Arc::new(self.read_collections(transport, budget, version)?);
        }
        let items_changed = *self.versions != versions;
        let changed = self.version != version || items_changed;
        if items_changed {
            let items = Arc::make_mut(&mut self.items);
            items.retain(|key, _| versions.get(key) == self.versions.get(key));
            for (key, (_, row)) in std::mem::take(&mut self.pending) {
                if !row.is_null() {
                    items.insert(key, row);
                }
            }
            self.versions = Arc::new(versions);
        }
        self.version = version;
        Ok(Synced {
            changed,
            backoff: budget.backoff,
        })
    }

    /// Fetch `wanted` in batches into `pending`, each row with its version;
    /// a row Ibis keeps nothing of is kept as null so it is not asked again.
    fn fetch(
        &mut self,
        transport: &mut dyn WebTransport,
        budget: &mut Budget<'_>,
        prefix: &str,
        version: u64,
        versions: &BTreeMap<String, u64>,
        wanted: &[String],
    ) -> Result<(), WebError> {
        for keys in wanted.chunks(BATCH) {
            let path = format!(
                "{prefix}/items?itemKey={}&format=json&include=data&limit={BATCH}",
                keys.join(",")
            );
            let Answer::Read(response) = budget.get(transport, &path, None)? else {
                return Err(WebError::Incomplete);
            };
            if self::version(&response)? != version {
                return Err(WebError::Changing);
            }
            let rows = json(&response)?;
            let rows = rows.as_array().ok_or(WebError::Incomplete)?;
            // Validate the whole response before saving progress. An identical
            // repeat counts once, but a conflicting row invalidates the batch.
            let mut batch = BTreeMap::new();
            for row in rows {
                let live::ItemRow {
                    key,
                    item,
                    warning,
                    version: row_version,
                } = live::item_row(row.clone()).map_err(WebError::from)?;
                let key = key.ok_or(WebError::Incomplete)?;
                if !keys.contains(&key) {
                    return Err(WebError::Incomplete);
                }
                if let Some((_, _, previous)) = batch.get(&key) {
                    if *previous != row {
                        return Err(WebError::Incomplete);
                    }
                    continue;
                }
                let item_version = versions[&key];
                if row_version.ok_or(WebError::Incomplete)? != item_version {
                    return Err(WebError::Changing);
                }
                batch.insert(key, (item_version, item.is_some() || warning.is_some(), row));
            }
            let complete = batch.len() == keys.len();
            // A short answer can still save work. The next listing checks
            // these versions again before we ask for the missing keys.
            for (key, (item_version, keep, row)) in batch {
                let kept = if keep { row.clone() } else { Value::Null };
                self.pending.insert(key, (item_version, Arc::new(kept)));
            }
            if !complete {
                return Err(WebError::Changing);
            }
        }
        Ok(())
    }

    fn read_collections(
        &mut self,
        transport: &mut dyn WebTransport,
        budget: &mut Budget<'_>,
        version: u64,
    ) -> Result<Collections, WebError> {
        let prefix = prefix(self.library);
        loop {
            let start = self.pages.as_ref().map_or(0, |pages| pages.rows.len());
            let path = format!("{prefix}/collections?format=json&include=data&limit={PAGE}&start={start}");
            let Answer::Read(response) = budget.get(transport, &path, None)? else {
                return Err(WebError::Incomplete);
            };
            // Transport interruptions preserve the offset. An inconsistent
            // page invalidates the sequence, so the next read starts at zero.
            let previous = self.pages.take();
            if self::version(&response)? != version {
                return Err(WebError::Changing);
            }
            let total = response
                .header("Total-Results")
                .and_then(number)
                .ok_or(WebError::Incomplete)?;
            let total = usize::try_from(total).map_err(|_| WebError::Limit)?;
            if total > budget.limits.items {
                return Err(WebError::Limit);
            }
            if previous.as_ref().is_some_and(|pages| pages.total != total) {
                return Err(WebError::Incomplete);
            }
            let mut collections = previous.map(|pages| pages.rows).unwrap_or_default();
            let rows = json(&response)?;
            let rows = rows.as_array().ok_or(WebError::Incomplete)?;
            if rows.len() > PAGE || start + rows.len() > total || (rows.is_empty() && start < total) {
                return Err(WebError::Incomplete);
            }
            for row in rows {
                let data = &row["data"];
                let key = data["key"]
                    .as_str()
                    .filter(|key| valid_key(key))
                    .ok_or(WebError::Incomplete)?;
                let name = data["name"].as_str().ok_or(WebError::Incomplete)?;
                if name.len() > 256 * 1024 {
                    return Err(WebError::Limit);
                }
                let parent = match &data["parentCollection"] {
                    Value::Null | Value::Bool(false) => None,
                    Value::String(key) if valid_key(key) => Some(key.clone()),
                    _ => return Err(WebError::Incomplete),
                };
                if collections.insert(key.to_owned(), (name.to_owned(), parent)).is_some() {
                    return Err(WebError::Incomplete);
                }
            }
            if collections.len() == total {
                return Ok(collections);
            }
            self.pages = Some(CollectionPages {
                version,
                total,
                rows: collections,
            });
        }
    }

    /// The copy as a library Ibis searches and cites from.
    pub fn loaded(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<LoadedLibrary>, crate::zotero_source::ZoteroError> {
        let mut warnings = Vec::new();
        let mut items = Vec::with_capacity(self.items.len());
        for row in self.items.values() {
            match live::item_row(row.as_ref().clone()) {
                Ok(live::ItemRow { item: Some(item), .. }) => items.push(crate::zotero::ZoteroItem::from(&item)),
                Ok(live::ItemRow {
                    item: None, warning, ..
                }) => warnings.push(SourceWarning {
                    code: match warning {
                        Some(LiveWarning::ItemTooLarge) => WarningCode::WorkLimit,
                        _ => WarningCode::Field,
                    },
                    line: None,
                    key: None,
                    entry: None,
                    cause: None,
                    field: None,
                }),
                Err(_) => warnings.push(SourceWarning::at(WarningCode::Field, None)),
            }
        }
        let collections: BTreeMap<String, CollectionData> = self
            .collections
            .iter()
            .map(|(key, (name, parent))| {
                (
                    key.clone(),
                    CollectionData {
                        name: name.clone(),
                        parent: parent.clone(),
                    },
                )
            })
            .collect();
        crate::zotero_source::map_zotero_items(
            library_id(self.library),
            LibraryKind::ZoteroWeb,
            crate::SourceCapability::ZOTERO_WEB,
            items,
            collections.iter(),
            warnings,
            cancelled,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// zotero.org as a list of expected requests and their answers.
    #[derive(Default)]
    struct Fake {
        answers: VecDeque<(String, Option<u64>, Response)>,
        timeout: Option<&'static str>,
    }

    impl Fake {
        fn expect(mut self, path: &str, known: Option<u64>, status: u16, version: Option<u64>, body: Value) -> Self {
            let mut headers = vec![("Zotero-API-Version".to_owned(), "3".to_owned())];
            if let Some(version) = version {
                headers.push(("Last-Modified-Version".to_owned(), version.to_string()));
            }
            if let Some(rows) = body.as_array() {
                headers.push(("Total-Results".to_owned(), rows.len().to_string()));
            }
            self.answers.push_back((
                path.to_owned(),
                known,
                Response {
                    status,
                    headers,
                    body: if body.is_null() {
                        Vec::new()
                    } else {
                        body.to_string().into_bytes()
                    },
                },
            ));
            self
        }

        fn header(mut self, name: &str, value: &str) -> Self {
            let (_, _, response) = self.answers.back_mut().unwrap();
            response.headers.push((name.to_owned(), value.to_owned()));
            self
        }

        fn total(mut self, total: u64) -> Self {
            let (_, _, response) = self.answers.back_mut().unwrap();
            let (_, value) = response
                .headers
                .iter_mut()
                .find(|(name, _)| name == "Total-Results")
                .unwrap();
            *value = total.to_string();
            self
        }
    }

    impl WebTransport for Fake {
        fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
            if self.timeout == Some(path) {
                return Err(TransportError::TimedOut);
            }
            let (expected, expected_known, response) = self.answers.pop_front().expect("an unexpected request");
            assert_eq!((path, known), (expected.as_str(), expected_known));
            Ok(response)
        }
    }

    fn row(key: &str, version: u64, title: &str) -> Value {
        serde_json::json!({"key": key, "version": version, "data": {
            "key": key, "version": version, "itemType": "book", "title": title,
            "creators": [{"creatorType": "author", "firstName": "Tomas", "lastName": "Vale"}],
            "date": "2024", "tags": [{"tag": "tides"}], "collections": ["COLL0001"],
            "dateModified": "2024-01-02T03:04:05Z"
        }})
    }

    fn titles(copy: &WebCopy) -> Vec<String> {
        let loaded = copy.loaded(&|| false).unwrap();
        let mut titles: Vec<String> = loaded
            .snapshot
            .objects()
            .iter()
            .filter_map(|object| match &object.object {
                ibis_core::contract::LibraryObject::Record(record) => {
                    record.csl.get("title").and_then(Value::as_str).map(str::to_owned)
                }
                _ => None,
            })
            .collect();
        titles.sort();
        titles
    }

    const LIBRARY: WebLibrary = WebLibrary::User(475);
    const LIST: &str = "users/475/items/top?format=versions";
    const COLLECTIONS: &str = "users/475/collections?format=json&include=data&limit=100&start=0";
    const COLLECTIONS_NEXT: &str = "users/475/collections?format=json&include=data&limit=100&start=1";

    #[test]
    fn backoff_pauses_before_the_next_request_and_survives_a_finished_sync() {
        let mut copy = WebCopy::new(LIBRARY);
        let mut fake = Fake::default().expect(LIST, None, 304, None, Value::Null);
        assert_eq!(copy.sync(&mut fake, 1, &|| false), Err(WebError::Incomplete));

        let listing = serde_json::json!({"AAAA0001": 3});
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), listing.clone())
            .expect(
                "users/475/items?itemKey=AAAA0001&format=json&include=data&limit=50",
                None,
                200,
                Some(3),
                serde_json::json!([row("AAAA0001", 3, "Lanterns")]),
            )
            .header("Backoff", "12");
        assert_eq!(copy.sync(&mut fake, 2, &|| false), Err(WebError::Busy { seconds: 12 }));
        assert!(copy.carrying_on());
        assert!(!copy.complete());

        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), listing)
            .expect(COLLECTIONS, None, 200, Some(3), serde_json::json!([]))
            .header("Backoff", "9")
            .expect(LIST, Some(3), 304, None, Value::Null)
            .header("Backoff", "7")
            .expect(LIST, Some(3), 503, None, Value::Null)
            .header("Retry-After", "22");
        assert_eq!(copy.sync(&mut fake, 3, &|| false).unwrap().backoff, Some(9));
        assert_eq!(copy.sync(&mut fake, 4, &|| false).unwrap().backoff, Some(7));
        assert_eq!(copy.sync(&mut fake, 5, &|| false), Err(WebError::Busy { seconds: 22 }));
        assert_eq!(copy.synced_at_ms(), Some(4));
        assert!(fake.answers.is_empty());
    }

    #[test]
    fn an_item_batch_requires_the_requested_keys_with_consistent_rows() {
        let listing = serde_json::json!({"AAAA0001": 3, "AAAA0002": 3});
        let first = row("AAAA0001", 3, "Invented lanterns");
        let second = row("AAAA0002", 3, "Invented tides");
        let path = "users/475/items?itemKey=AAAA0001,AAAA0002&format=json&include=data&limit=50";
        let mut copy = WebCopy::new(LIBRARY);
        for rows in [
            serde_json::json!([first, row("AAAA0001", 3, "Another lantern"), second]),
            serde_json::json!([first, row("AAAA0003", 3, "Invented harbors")]),
        ] {
            let mut fake = Fake::default()
                .expect(LIST, None, 200, Some(3), listing.clone())
                .expect(path, None, 200, Some(3), rows);
            assert_eq!(copy.sync(&mut fake, 1, &|| false), Err(WebError::Incomplete));
            assert!(!copy.complete());
            assert!(!copy.carrying_on());
            assert!(fake.answers.is_empty());
        }
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), listing.clone())
            .expect(path, None, 200, Some(3), serde_json::json!([first, first]))
            .expect(LIST, None, 200, Some(3), listing)
            .expect(
                "users/475/items?itemKey=AAAA0002&format=json&include=data&limit=50",
                None,
                200,
                Some(3),
                serde_json::json!([second, second]),
            )
            .expect(COLLECTIONS, None, 200, Some(3), serde_json::json!([]));
        copy.sync(&mut fake, 2, &|| false).unwrap();
        assert_eq!(titles(&copy), ["Invented lanterns", "Invented tides"]);
        assert!(fake.answers.is_empty());
    }

    #[test]
    fn missing_items_keep_the_last_complete_copy_until_a_retry_finishes() {
        let one = "users/475/items?itemKey=AAAA0001&format=json&include=data&limit=50";
        let both = "users/475/items?itemKey=AAAA0001,AAAA0002&format=json&include=data&limit=50";
        let mut copy = WebCopy::new(LIBRARY);
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(1), serde_json::json!({"AAAA0001": 1}))
            .expect(
                one,
                None,
                200,
                Some(1),
                serde_json::json!([row("AAAA0001", 1, "Old tides")]),
            )
            .expect(COLLECTIONS, None, 200, Some(1), serde_json::json!([]));
        copy.sync(&mut fake, 1, &|| false).unwrap();

        let listing = serde_json::json!({"AAAA0001": 2, "AAAA0002": 2});
        let mut fake = Fake::default()
            .expect(LIST, Some(1), 200, Some(2), listing.clone())
            .expect(
                both,
                None,
                200,
                Some(2),
                serde_json::json!([row("AAAA0002", 2, "Harbors")]),
            );
        for _ in 0..2 {
            fake = fake.expect(LIST, Some(1), 200, Some(2), listing.clone()).expect(
                one,
                None,
                200,
                Some(2),
                serde_json::json!([]),
            );
        }
        assert_eq!(copy.sync(&mut fake, 2, &|| false), Err(WebError::Changing));
        assert!(fake.answers.is_empty());
        let mut copy = WebCopy::from_bytes(&copy.to_bytes(), LIBRARY).unwrap();
        assert_eq!(titles(&copy), ["Old tides"]);
        assert_eq!(copy.synced_at_ms(), Some(1));

        let mut fake = Fake::default()
            .expect(LIST, Some(1), 200, Some(2), listing)
            .expect(
                one,
                None,
                200,
                Some(2),
                serde_json::json!([row("AAAA0001", 2, "New tides")]),
            )
            .expect(COLLECTIONS, None, 200, Some(2), serde_json::json!([]));
        copy.sync(&mut fake, 3, &|| false).unwrap();
        assert_eq!(titles(&copy), ["Harbors", "New tides"]);
        assert!(!copy.carrying_on());
    }

    #[test]
    fn collection_pages_require_a_stable_total_and_each_key_once() {
        let first = serde_json::json!({"data": {"key": "COLL0001", "name": "Tides"}});
        let second = serde_json::json!({"data": {"key": "COLL0002", "name": "Harbors"}});
        let mut copy = WebCopy::new(LIBRARY);
        for (total, rows) in [
            (1, serde_json::json!([])),
            (3, serde_json::json!([second])),
            (2, serde_json::json!([])),
            (2, serde_json::json!([first])),
            (2, serde_json::json!([first, second])),
        ] {
            let mut fake = Fake::default()
                .expect(LIST, None, 200, Some(3), serde_json::json!({}))
                .expect(COLLECTIONS, None, 200, Some(3), serde_json::json!([first]))
                .total(2)
                .expect(COLLECTIONS_NEXT, None, 200, Some(3), rows)
                .total(total);
            assert_eq!(copy.sync(&mut fake, 1, &|| false), Err(WebError::Incomplete));
            assert!(!copy.complete());
            assert!(copy.collections.is_empty());
            assert!(fake.answers.is_empty());
        }
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), serde_json::json!({}))
            .expect(COLLECTIONS, None, 200, Some(3), serde_json::json!([first]))
            .total(2)
            .expect(COLLECTIONS_NEXT, None, 200, Some(3), serde_json::json!([second]))
            .total(2);
        copy.sync(&mut fake, 2, &|| false).unwrap();
        assert_eq!(copy.collections.len(), 2);
        assert!(fake.answers.is_empty());
    }

    #[test]
    fn interrupted_collection_pages_resume_only_for_the_same_version_and_total() {
        let first = serde_json::json!([{"data": {"key": "COLL0001", "name": "Tides"}}]);
        let second = serde_json::json!([{"data": {"key": "COLL0002", "name": "Lanterns"}}]);
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), serde_json::json!({}))
            .expect(COLLECTIONS, None, 200, Some(3), first)
            .total(2);
        fake.timeout = Some(COLLECTIONS_NEXT);
        let mut copy = WebCopy::new(LIBRARY);
        assert_eq!(copy.sync(&mut fake, 1, &|| false), Err(WebError::Unfinished));
        assert!(copy.carrying_on());
        assert!(copy.collections.is_empty());
        let checkpoint = copy.to_bytes();

        let mut copy = WebCopy::from_bytes(&checkpoint, LIBRARY).unwrap();
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), serde_json::json!({}))
            .expect(COLLECTIONS_NEXT, None, 200, Some(3), second.clone())
            .total(2);
        copy.sync(&mut fake, 2, &|| false).unwrap();
        assert_eq!(copy.collections.len(), 2);
        assert!(!copy.carrying_on());

        let mut copy = WebCopy::from_bytes(&checkpoint, LIBRARY).unwrap();
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), serde_json::json!({}))
            .expect(COLLECTIONS_NEXT, None, 200, Some(3), second.clone())
            .total(3);
        assert_eq!(copy.sync(&mut fake, 2, &|| false), Err(WebError::Incomplete));
        assert!(!copy.carrying_on());
        assert!(!copy.complete());

        let mut copy = WebCopy::from_bytes(&checkpoint, LIBRARY).unwrap();
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(4), serde_json::json!({}))
            .expect(COLLECTIONS, None, 200, Some(4), second);
        copy.sync(&mut fake, 3, &|| false).unwrap();
        assert_eq!(copy.collections.len(), 1);
        assert!(copy.collections.contains_key("COLL0002"));
    }

    #[test]
    fn a_collection_timeout_keeps_items_for_the_next_sync() {
        let listing = serde_json::json!({"AAAA0001": 3});
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(3), listing.clone())
            .expect(
                "users/475/items?itemKey=AAAA0001&format=json&include=data&limit=50",
                None,
                200,
                Some(3),
                serde_json::json!([row("AAAA0001", 3, "Invented lanterns")]),
            );
        fake.timeout = Some(COLLECTIONS);
        let mut copy = WebCopy::new(LIBRARY);
        let result = copy.sync(&mut fake, 1, &|| false);
        let mut copy = WebCopy::from_bytes(&copy.to_bytes(), LIBRARY).unwrap();
        assert!(copy.carrying_on());
        assert_eq!(result, Err(WebError::Unfinished));
        assert_eq!(copy.synced_at_ms(), None);
        assert!(!copy.complete());
        assert!(titles(&copy).is_empty());
        let mut fake = Fake::default().expect(LIST, None, 200, Some(3), listing).expect(
            COLLECTIONS,
            None,
            200,
            Some(3),
            serde_json::json!([]),
        );
        copy.sync(&mut fake, 2, &|| false).unwrap();
        assert!(!copy.carrying_on());
        assert_eq!(copy.synced_at_ms(), Some(2));
        assert_eq!(titles(&copy), ["Invented lanterns"]);
    }

    #[test]
    fn a_library_is_read_then_only_its_changed_items_and_nothing_when_unchanged() {
        let collections = serde_json::json!([{"key": "COLL0001", "data": {"key": "COLL0001", "name": "Tides", "parentCollection": false}}]);
        let mut fake = Fake::default()
            .expect("users/475/items/top?format=versions", None, 200, Some(9), serde_json::json!({"AAAA0001": 3, "AAAA0002": 9, "NOTE0001": 4}))
            .expect(
                "users/475/items?itemKey=AAAA0001,AAAA0002,NOTE0001&format=json&include=data&limit=50",
                None,
                200,
                Some(9),
                serde_json::json!([row("AAAA0001", 3, "Invented lanterns"), row("AAAA0002", 9, "Invented tides"),
                    {"key": "NOTE0001", "version": 4, "data": {"key": "NOTE0001", "version": 4, "itemType": "note", "note": "x", "dateModified": "2024-01-02T03:04:05Z"}}]),
            )
            .expect("users/475/collections?format=json&include=data&limit=100&start=0", None, 200, Some(9), collections.clone());
        let mut copy = WebCopy::new(LIBRARY);
        let synced = copy.sync(&mut fake, 1_000, &|| false).unwrap();
        assert!(synced.changed);
        assert_eq!(titles(&copy), ["Invented lanterns", "Invented tides"]);
        let loaded = copy.loaded(&|| false).unwrap();
        assert_eq!(loaded.kind, LibraryKind::ZoteroWeb);
        assert!(loaded.snapshot.objects().iter().any(|object| matches!(&object.object, ibis_core::contract::LibraryObject::Collection(found) if found.name == "Tides" && found.items.len() == 2)));

        // Unchanged: one request, answered "not modified".
        let mut fake = Fake::default().expect("users/475/items/top?format=versions", Some(9), 304, None, Value::Null);
        assert!(!copy.sync(&mut fake, 2_000, &|| false).unwrap().changed);
        assert_eq!(copy.synced_at_ms(), Some(2_000));

        // One item edited, one removed: only the edited one is fetched.
        let mut fake = Fake::default()
            .expect(
                "users/475/items/top?format=versions",
                Some(9),
                200,
                Some(12),
                serde_json::json!({"AAAA0001": 12, "NOTE0001": 4}),
            )
            .expect(
                "users/475/items?itemKey=AAAA0001&format=json&include=data&limit=50",
                None,
                200,
                Some(12),
                serde_json::json!([row("AAAA0001", 12, "Invented lanterns, revised")]),
            )
            .expect(
                "users/475/collections?format=json&include=data&limit=100&start=0",
                None,
                200,
                Some(12),
                collections,
            );
        assert!(copy.sync(&mut fake, 3_000, &|| false).unwrap().changed);
        assert_eq!(titles(&copy), ["Invented lanterns, revised"]);

        // The kept copy reads back as itself, and only for its own library.
        let bytes = copy.to_bytes();
        let again = WebCopy::from_bytes(&bytes, LIBRARY).unwrap();
        assert_eq!(titles(&again), ["Invented lanterns, revised"]);
        assert!(WebCopy::from_bytes(&bytes, WebLibrary::Group(475)).is_none());
        let mut old = copy;
        old.format = COPY_VERSION - 1;
        assert!(WebCopy::from_bytes(&old.to_bytes(), LIBRARY).is_none());
    }

    #[test]
    fn a_change_during_the_read_starts_again_and_a_failure_keeps_the_copy() {
        let mut copy = WebCopy::new(WebLibrary::Group(42));
        let collections = serde_json::json!([]);
        let mut fake = Fake::default()
            .expect(
                "groups/42/items/top?format=versions",
                None,
                200,
                Some(5),
                serde_json::json!({"AAAA0001": 5}),
            )
            .expect(
                "groups/42/items?itemKey=AAAA0001&format=json&include=data&limit=50",
                None,
                200,
                Some(6),
                serde_json::json!([row("AAAA0001", 6, "Moved on")]),
            )
            .expect(
                "groups/42/items/top?format=versions",
                None,
                200,
                Some(6),
                serde_json::json!({"AAAA0001": 6}),
            )
            .expect(
                "groups/42/items?itemKey=AAAA0001&format=json&include=data&limit=50",
                None,
                200,
                Some(6),
                serde_json::json!([row("AAAA0001", 6, "Settled")]),
            )
            .expect(
                "groups/42/collections?format=json&include=data&limit=100&start=0",
                None,
                200,
                Some(6),
                collections,
            );
        copy.sync(&mut fake, 1, &|| false).unwrap();
        assert_eq!(titles(&copy), ["Settled"]);

        for (status, error) in [
            (403, WebError::KeyRefused),
            (404, WebError::LibraryNotFound),
            (429, WebError::Busy { seconds: 60 }),
        ] {
            let mut fake = Fake::default().expect(
                "groups/42/items/top?format=versions",
                Some(6),
                status,
                None,
                Value::Null,
            );
            assert_eq!(copy.sync(&mut fake, 2, &|| false), Err(error));
            assert_eq!(titles(&copy), ["Settled"]);
            assert_eq!(copy.synced_at_ms(), Some(1));
        }

        struct Unreachable;
        impl WebTransport for Unreachable {
            fn get(&mut self, _: &str, _: Option<u64>) -> Result<Response, TransportError> {
                Err(TransportError::Unreachable)
            }
        }
        assert_eq!(copy.sync(&mut Unreachable, 3, &|| false), Err(WebError::Offline));
        assert_eq!(titles(&copy), ["Settled"]);
    }

    #[test]
    fn a_first_read_cut_short_carries_on_where_it_stopped() {
        let keys: Vec<String> = (0..51).map(|n| format!("ITEM{n:04}")).collect();
        let listing: serde_json::Map<String, Value> = keys.iter().map(|key| (key.clone(), Value::from(2))).collect();
        let first: Vec<Value> = keys[..50].iter().map(|key| row(key, 2, key)).collect();
        let mut fake = Fake::default()
            .expect(
                "users/475/items/top?format=versions",
                None,
                200,
                Some(2),
                Value::Object(listing.clone()),
            )
            .expect(
                &format!(
                    "users/475/items?itemKey={}&format=json&include=data&limit=50",
                    keys[..50].join(",")
                ),
                None,
                200,
                Some(2),
                Value::Array(first),
            )
            .expect(
                &format!("users/475/items?itemKey={}&format=json&include=data&limit=50", keys[50]),
                None,
                503,
                None,
                Value::Null,
            );
        let mut copy = WebCopy::new(LIBRARY);
        assert_eq!(copy.sync(&mut fake, 1, &|| false), Err(WebError::Busy { seconds: 60 }));
        assert!(!copy.complete());
        assert!(copy.carrying_on());
        assert_eq!(copy.synced_at_ms(), None);
        // The kept progress travels with the copy file.
        let mut copy = WebCopy::from_bytes(&copy.to_bytes(), LIBRARY).unwrap();

        // A key from an earlier batch does not belong to the resumed batch.
        let path = format!("users/475/items?itemKey={}&format=json&include=data&limit=50", keys[50]);
        let mut fake = Fake::default()
            .expect(LIST, None, 200, Some(2), Value::Object(listing.clone()))
            .expect(
                &path,
                None,
                200,
                Some(2),
                serde_json::json!([row(&keys[0], 2, &keys[0]), row(&keys[50], 2, &keys[50])]),
            );
        assert_eq!(copy.sync(&mut fake, 2, &|| false), Err(WebError::Incomplete));
        assert_eq!(copy.pending.len(), 50);

        // Only the item not fetched yet is asked for.
        let mut fake = Fake::default()
            .expect(
                "users/475/items/top?format=versions",
                None,
                200,
                Some(2),
                Value::Object(listing),
            )
            .expect(
                &path,
                None,
                200,
                Some(2),
                serde_json::json!([row(&keys[50], 2, &keys[50])]),
            )
            .expect(
                "users/475/collections?format=json&include=data&limit=100&start=0",
                None,
                200,
                Some(2),
                serde_json::json!([]),
            );
        assert!(copy.sync(&mut fake, 3, &|| false).unwrap().changed);
        assert!(copy.complete());
        assert_eq!(titles(&copy).len(), 51);
        assert!(copy.pending.is_empty());
    }

    #[test]
    fn a_key_says_which_libraries_it_reads() {
        let mut fake = Fake::default().expect(
            "keys/current",
            None,
            200,
            None,
            serde_json::json!({"userID": 475, "username": "invented", "access": {"user": {"library": true}, "groups": {"42": {"library": true}, "43": {"library": false}}}}),
        );
        let access = key_access(&mut fake, &|| false).unwrap();
        assert!(access.reads(WebLibrary::User(475)));
        assert!(!access.reads(WebLibrary::User(476)));
        assert!(access.reads(WebLibrary::Group(42)));
        assert!(!access.reads(WebLibrary::Group(43)));
        let mut fake = Fake::default().expect("keys/current", None, 403, None, Value::Null);
        assert_eq!(key_access(&mut fake, &|| false), Err(WebError::KeyRefused));
        let mut fake = Fake::default().expect(
            "users/475/groups?format=json&limit=100&start=0",
            None,
            200,
            None,
            serde_json::json!([{"id": 42, "data": {"name": "Invented lab"}}]),
        );
        assert_eq!(
            groups(&mut fake, 475, &|| false).unwrap(),
            [WebGroup {
                id: 42,
                name: "Invented lab".into()
            }]
        );
    }
}

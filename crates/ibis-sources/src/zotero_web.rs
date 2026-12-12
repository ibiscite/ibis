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
const COPY_VERSION: u32 = 1;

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
    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError>;
}

/// Why zotero.org could not be read. Fixed words; never a key or content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WebError {
    #[error("zotero.org could not be reached")]
    Offline,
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
        if self.started.elapsed() >= self.limits.elapsed {
            return Err(WebError::Unfinished);
        }
        self.limits.requests = self.limits.requests.checked_sub(1).ok_or(WebError::Limit)?;
        let response = transport.get(path, known).map_err(|error| match error {
            TransportError::Unreachable | TransportError::TimedOut => WebError::Offline,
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
        let wait = || {
            response
                .header("Retry-After")
                .or_else(|| response.header("Backoff"))
                .and_then(|seconds| seconds.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(1, 3600)
        };
        match response.status {
            200 => Ok(Answer::Read(response)),
            304 => Ok(Answer::NotModified),
            401 | 403 => Err(WebError::KeyRefused),
            404 => Err(WebError::LibraryNotFound),
            429 | 503 => Err(WebError::Busy { seconds: wait() }),
            status => Err(WebError::Status(status)),
        }
    }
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

/// The last complete read of one zotero.org library, kept on this computer.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebCopy {
    format: u32,
    library: WebLibrary,
    /// The library's version when it was read; 0 before the first read.
    version: u64,
    /// Every top-level item's version, kept or not.
    versions: BTreeMap<String, u64>,
    /// Each kept item's row as zotero.org sent it.
    items: BTreeMap<String, Value>,
    collections: BTreeMap<String, (String, Option<String>)>,
    /// When the last sync ended, in milliseconds since 1970; 0 before.
    synced_at_ms: u64,
    /// Rows a sync fetched before it stopped, by key with their version, so
    /// the next sync carries on instead of fetching them again. Never shown:
    /// only a complete read becomes the copy.
    #[serde(default)]
    pending: BTreeMap<String, (u64, Value)>,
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
            versions: BTreeMap::new(),
            items: BTreeMap::new(),
            collections: BTreeMap::new(),
            synced_at_ms: 0,
            pending: BTreeMap::new(),
        }
    }

    /// The library has been read completely at least once.
    pub fn complete(&self) -> bool {
        self.version != 0
    }

    /// A sync stopped part way and kept what it fetched, for the next one.
    pub fn carrying_on(&self) -> bool {
        !self.pending.is_empty()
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
            cancelled,
        };
        for _ in 0..3 {
            match self.read(transport, &mut budget) {
                Err(WebError::Changing) => continue,
                Err(error) => return Err(error),
                Ok(None) => {
                    self.synced_at_ms = now_ms;
                    return Ok(Synced {
                        changed: false,
                        backoff: None,
                    });
                }
                Ok(Some((mut next, backoff))) => {
                    next.synced_at_ms = now_ms;
                    let changed = next.version != self.version
                        || next.items != self.items
                        || next.collections != self.collections;
                    *self = next;
                    return Ok(Synced { changed, backoff });
                }
            }
        }
        Err(WebError::Changing)
    }

    /// The library read again, or `None` when zotero.org says nothing changed.
    #[allow(clippy::type_complexity)]
    fn read(
        &mut self,
        transport: &mut dyn WebTransport,
        budget: &mut Budget<'_>,
    ) -> Result<Option<(Self, Option<u64>)>, WebError> {
        let prefix = prefix(self.library);
        let known = (self.version != 0).then_some(self.version);
        let response = match budget.get(transport, &format!("{prefix}/items/top?format=versions"), known)? {
            Answer::NotModified => return Ok(None),
            Answer::Read(response) => response,
        };
        let version = version(&response)?;
        let backoff = response.header("Backoff").and_then(number);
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
        let mut items: BTreeMap<String, Value> = self
            .items
            .iter()
            .filter(|(key, _)| versions.get(*key) == self.versions.get(*key))
            .map(|(key, row)| (key.clone(), row.clone()))
            .collect();
        let changed: Vec<&String> = versions
            .iter()
            .filter(|(key, item_version)| self.versions.get(*key) != Some(*item_version))
            .map(|(key, _)| key)
            .collect();
        let mut fetched = BTreeMap::new();
        let mut wanted = Vec::new();
        for key in changed {
            match self.pending.get(key) {
                Some((pending, row)) if versions.get(key) == Some(pending) => {
                    if !row.is_null() {
                        items.insert(key.clone(), row.clone());
                    }
                }
                _ => wanted.push(key.clone()),
            }
        }
        let fetching = self.fetch(transport, budget, &prefix, version, &versions, &wanted, &mut fetched);
        for (key, (item_version, row)) in &fetched {
            if !row.is_null() {
                items.insert(key.clone(), row.clone());
            }
            if fetching.is_err() && self.pending.len() < budget.limits.items {
                self.pending.insert(key.clone(), (*item_version, row.clone()));
            }
        }
        fetching?;
        let collections = if version == self.version {
            self.collections.clone()
        } else {
            self.read_collections(transport, budget, version)?
        };
        Ok(Some((
            Self {
                format: COPY_VERSION,
                library: self.library,
                version,
                versions,
                items,
                collections,
                synced_at_ms: self.synced_at_ms,
                pending: BTreeMap::new(),
            },
            backoff,
        )))
    }

    /// Fetch `wanted` in batches into `fetched`, each row with its version;
    /// a row Ibis keeps nothing of is kept as null so it is not asked again.
    #[allow(clippy::too_many_arguments)]
    fn fetch(
        &self,
        transport: &mut dyn WebTransport,
        budget: &mut Budget<'_>,
        prefix: &str,
        version: u64,
        versions: &BTreeMap<String, u64>,
        wanted: &[String],
        fetched: &mut BTreeMap<String, (u64, Value)>,
    ) -> Result<(), WebError> {
        for keys in wanted.chunks(BATCH) {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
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
            let mut answered = 0;
            for row in rows {
                let live::ItemRow {
                    key,
                    item,
                    warning,
                    version: row_version,
                } = live::item_row(row.clone()).map_err(WebError::from)?;
                let Some(key) = key.filter(|key| keys.contains(&key.as_str())) else {
                    return Err(WebError::Incomplete);
                };
                let Some(&item_version) = versions.get(&key) else {
                    return Err(WebError::Incomplete);
                };
                if row_version.is_some_and(|row_version| row_version != item_version) {
                    return Err(WebError::Changing);
                }
                let kept = if item.is_some() || warning.is_some() {
                    row.clone()
                } else {
                    Value::Null
                };
                fetched.insert(key, (item_version, kept));
                answered += 1;
            }
            // An item deleted since the listing is missing from the answer.
            if answered != keys.len() {
                return Err(WebError::Changing);
            }
        }
        Ok(())
    }

    fn read_collections(
        &self,
        transport: &mut dyn WebTransport,
        budget: &mut Budget<'_>,
        version: u64,
    ) -> Result<BTreeMap<String, (String, Option<String>)>, WebError> {
        let prefix = prefix(self.library);
        let mut collections = BTreeMap::new();
        loop {
            let start = collections.len();
            let path = format!("{prefix}/collections?format=json&include=data&limit={PAGE}&start={start}");
            let Answer::Read(response) = budget.get(transport, &path, None)? else {
                return Err(WebError::Incomplete);
            };
            if self::version(&response)? != version {
                return Err(WebError::Changing);
            }
            let total = response
                .header("Total-Results")
                .and_then(number)
                .ok_or(WebError::Incomplete)?;
            if total as usize > budget.limits.items {
                return Err(WebError::Limit);
            }
            let rows = json(&response)?;
            let rows = rows.as_array().ok_or(WebError::Incomplete)?;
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
                collections.insert(key.to_owned(), (name.to_owned(), parent));
            }
            if collections.len() as u64 >= total || rows.is_empty() {
                return Ok(collections);
            }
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
            match live::item_row(row.clone()) {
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
    }

    impl WebTransport for Fake {
        fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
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
                &format!("users/475/items?itemKey={}&format=json&include=data&limit=50", keys[50]),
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
        assert!(copy.sync(&mut fake, 2, &|| false).unwrap().changed);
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

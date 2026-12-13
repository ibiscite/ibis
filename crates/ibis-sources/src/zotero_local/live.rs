//! Read-only, bounded raw local-API acquisition. Never invokes an exporter.
//!
//! Protocol pinned to Zotero db41b99fddcc52d38897c59c161b6adaca036afb,
//! server_localAPI.js: versions/keys at 504–548, itemKey at 1057–1068.
//! Zotero 10 versions are local transaction counters.
//! The transport supplies only loopback GETs; it never follows response links.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::{CollectionData, Highlight, valid_key};
use crate::zotero_local::api::{Response, Transport, TransportError};
use ibis_core::source::IdentityClaims;
pub use ibis_core::zotero::Library;
use serde_json::Value;

const KEY_BATCH: usize = 50;

/// The server filters itemType, but cannot filter annotationType. Walk only
/// a few one-item pages, newest first, before giving up on an opening.
pub(crate) fn newest_highlight(
    transport: &mut impl Transport,
    library: Library,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Highlight>, LiveError> {
    let prefix = LiveReader::new(library).prefix();
    let mut budget = Budget::new(
        Limits {
            requests: 16,
            ..Limits::default()
        },
        cancelled,
    );
    for start in 0..8 {
        let response = budget.get(
            transport,
            &format!("{prefix}/items?itemType=annotation&sort=dateModified&direction=desc&limit=1&start={start}"),
        )?;
        let rows = rows(&response)?;
        let annotation = match rows.as_slice() {
            [] => return Ok(None),
            [row] if row["data"]["itemType"] == "annotation" => &row["data"],
            _ => return Err(LiveError::Incomplete),
        };
        if annotation["deleted"] == true
            || !matches!(annotation["annotationType"].as_str(), Some("highlight" | "underline"))
        {
            continue;
        }
        let Some(attachment) = annotation["parentItem"].as_str().filter(|key| valid_key(key)) else {
            return Ok(None);
        };
        let response = budget.get(transport, &format!("{prefix}/items/{attachment}"))?;
        let row: Value = serde_json::from_slice(&response.body).map_err(|_| LiveError::Incomplete)?;
        let data = &row["data"];
        if data["key"] != attachment
            || data["itemType"] != "attachment"
            || data["contentType"] != "application/pdf"
            || data["deleted"] == true
        {
            continue;
        }
        return Ok((|| {
            Highlight::new(
                data["parentItem"].as_str()?,
                annotation["annotationPageLabel"].as_str(),
                annotation["annotationText"].as_str()?,
                timestamp(annotation["dateModified"].as_str()?)?,
            )
        })());
    }
    Err(LiveError::Limit)
}

/// The reader annotations on `attachments`, in each one's reading order:
/// one request per attachment, made only when asked.
pub(crate) fn annotations(
    transport: &mut impl Transport,
    library: Library,
    attachments: &[String],
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<super::ItemAnnotation>, LiveError> {
    use super::{AnnotationKind, ItemAnnotation, MAX_ANNOTATIONS};
    let prefix = LiveReader::new(library).prefix();
    let mut budget = Budget::new(
        Limits {
            requests: 64,
            bytes: 32 * 1024 * 1024,
            ..Limits::default()
        },
        cancelled,
    );
    const PAGE: usize = 100;
    let mut found = Vec::new();
    for attachment in attachments.iter().filter(|key| valid_key(key)) {
        // The API cannot sort by reading order, so one attachment's pages are
        // gathered whole and then sorted.
        let mut sorted: Vec<(String, ItemAnnotation)> = Vec::new();
        for start in (0..).step_by(PAGE) {
            let response = budget.get(
                transport,
                &format!("{prefix}/items/{attachment}/children?itemType=annotation&limit={PAGE}&start={start}"),
            )?;
            let rows = rows(&response)?;
            sorted.extend(rows.iter().filter_map(|row| {
                let data = &row["data"];
                if data["itemType"] != "annotation"
                    || data["deleted"] == true
                    || data["parentItem"] != attachment.as_str()
                {
                    return None;
                }
                let annotation = ItemAnnotation::new(
                    data["key"].as_str()?,
                    attachment,
                    AnnotationKind::from_name(data["annotationType"].as_str()?)?,
                    data["annotationText"].as_str(),
                    data["annotationComment"].as_str(),
                    data["annotationPageLabel"].as_str(),
                    data["annotationColor"].as_str(),
                )?;
                Some((
                    data["annotationSortIndex"].as_str().unwrap_or_default().to_owned(),
                    annotation,
                ))
            }));
            if rows.len() < PAGE || found.len() + sorted.len() >= MAX_ANNOTATIONS {
                break;
            }
        }
        sorted.sort_by(|(a, _), (b, _)| a.cmp(b));
        found.extend(sorted.into_iter().map(|(_, annotation)| annotation));
        if found.len() >= MAX_ANNOTATIONS {
            found.truncate(MAX_ANNOTATIONS);
            break;
        }
    }
    Ok(found)
}

/// Raw bibliographic data. Locations, versions and modification watermarks are
/// provider state, never fields passed to the shared source mapper.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemData {
    pub key: String,
    pub item_type: String,
    pub creators: Vec<CreatorData>,
    pub fields: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}
impl fmt::Debug for ItemData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemData").finish_non_exhaustive()
    }
}

impl From<&ItemData> for crate::zotero::ZoteroItem {
    fn from(raw: &ItemData) -> Self {
        Self {
            key: raw.key.clone(),
            item_type: raw.item_type.clone(),
            fields: raw.fields.clone(),
            tags: raw.tags.clone(),
            collections: raw.collections.clone(),
            creators: raw
                .creators
                .iter()
                .map(|creator| crate::zotero::ZoteroCreator {
                    creator_type: creator.creator_type.clone(),
                    first_name: creator.first_name.clone(),
                    last_name: creator.last_name.clone(),
                    name: creator.name.clone(),
                    field_mode: creator.field_mode,
                })
                .collect(),
            better_bibtex_keys: Vec::new(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct CreatorData {
    pub creator_type: String,
    pub first_name: String,
    pub last_name: String,
    pub name: String,
    pub field_mode: u8,
}
impl fmt::Debug for CreatorData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatorData").finish_non_exhaustive()
    }
}

pub use super::api::LiveError;

/// Per-refresh limits, shared across selected libraries and every retry. Cancellation is cooperative:
/// an in-flight Transport call is bounded by the transport's own deadline.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Changed,
    Unchanged,
}

/// Fixed diagnostics only; omitted payloads and private keys are not retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveWarning {
    ItemTooLarge,
    MalformedItem,
}

#[derive(PartialEq, Eq)]
struct Inventory {
    server: String,
    version: u64,
    versions: BTreeMap<String, u64>,
}
#[derive(Clone, PartialEq, Eq)]
struct Entry {
    warning: Option<LiveWarning>,
    item: Option<ItemData>,
    modified: Option<String>,
}
struct State {
    inventory: Inventory,
    entries: BTreeMap<String, Arc<Entry>>,
    collections: Arc<BTreeMap<String, CollectionData>>,
    retained: OnceLock<(usize, usize)>,
}

/// A failed/cancelled refresh never replaces the last successful state.
/// A caller publishes its immutable mapped snapshot only after this succeeds.
#[derive(Clone)]
pub struct LiveReader {
    library: Library,
    state: Option<Arc<State>>,
    limits: Limits,
}
impl fmt::Debug for LiveReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveReader")
            .field("loaded", &self.state.is_some())
            .finish_non_exhaustive()
    }
}
impl LiveReader {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            state: None,
            limits: Limits::default(),
        }
    }
    pub fn with_limits(library: Library, limits: Limits) -> Self {
        Self {
            library,
            state: None,
            limits,
        }
    }
    pub fn library(&self) -> Library {
        self.library
    }
    pub fn items(&self) -> Vec<&ItemData> {
        self.iter_items().collect()
    }
    pub(crate) fn iter_items(&self) -> impl Iterator<Item = &ItemData> {
        self.state
            .iter()
            .flat_map(|state| state.entries.values())
            .filter_map(|entry| entry.item.as_ref())
    }
    pub(crate) fn item(&self, key: &str) -> Option<&ItemData> {
        self.state.as_ref()?.entries.get(key)?.item.as_ref()
    }
    pub fn collections(&self) -> impl Iterator<Item = (&String, &CollectionData)> {
        self.state.iter().flat_map(|state| state.collections.iter())
    }
    pub(crate) fn revision(&self) -> Option<(&str, u64)> {
        let inventory = &self.state.as_ref()?.inventory;
        Some((&inventory.server, inventory.version))
    }
    pub(crate) fn same_state(&self, other: &Self) -> bool {
        self.state
            .as_ref()
            .zip(other.state.as_ref())
            .is_some_and(|(left, right)| Arc::ptr_eq(left, right))
    }
    /// Per-item warnings survive cache reuse without retaining skipped payloads.
    pub fn warnings(&self) -> impl Iterator<Item = LiveWarning> + '_ {
        self.state
            .iter()
            .flat_map(|state| state.entries.values())
            .filter_map(|entry| entry.warning)
    }
    /// Charge retained cache payloads, including nonbibliographic IDs and
    /// collection/string allocations. This is independent of refresh I/O: a
    /// growing library must not accumulate a new allowance on every refresh.
    pub fn retained_size(&self) -> (usize, usize) {
        self.state.as_deref().map_or((0, 0), State::retained_size)
    }
    /// Compare Zotero's local transaction counters without fetching items.
    pub(crate) fn matches_inventory(
        &self,
        transport: &mut impl Transport,
        budget: &mut Budget<'_>,
    ) -> Result<bool, LiveError> {
        let Some(state) = &self.state else { return Ok(false) };
        let matches = self.inventory(transport, budget)? == state.inventory;
        if matches {
            budget.retain(state)?;
        }
        Ok(matches)
    }
}

impl State {
    fn retained_size(&self) -> (usize, usize) {
        *self.retained.get_or_init(|| self.measure())
    }
    fn measure(&self) -> (usize, usize) {
        let mut bytes = 1024usize;
        for (key, entry) in &self.entries {
            bytes = bytes.saturating_add(512 + key.capacity() + entry.modified.as_ref().map_or(0, String::capacity));
            if let Some(item) = &entry.item {
                bytes = bytes.saturating_add(item.key.capacity() + item.item_type.capacity());
                bytes = bytes.saturating_add(
                    item.creators
                        .capacity()
                        .saturating_mul(std::mem::size_of::<CreatorData>()),
                );
                for creator in &item.creators {
                    for text in [
                        &creator.creator_type,
                        &creator.first_name,
                        &creator.last_name,
                        &creator.name,
                    ] {
                        bytes = bytes.saturating_add(text.capacity());
                    }
                }
                for (name, value) in &item.fields {
                    bytes = bytes.saturating_add(128 + name.capacity() + value.capacity());
                }
                for text in item.tags.iter().chain(&item.collections) {
                    bytes = bytes.saturating_add(64 + text.capacity());
                }
            }
        }
        for (key, collection) in self.collections.iter() {
            bytes = bytes.saturating_add(
                128 + key.capacity()
                    + collection.name.capacity()
                    + collection.parent.as_ref().map_or(0, String::capacity),
            );
        }
        for key in self.inventory.versions.keys() {
            bytes = bytes.saturating_add(96 + key.capacity());
        }
        bytes = bytes.saturating_add(self.inventory.server.capacity());
        (self.entries.len(), bytes)
    }
}

impl LiveReader {
    /// Reload and any server/counter discontinuity discard cached payloads.
    pub fn refresh(
        &mut self,
        transport: &mut impl Transport,
        reload: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Refresh, LiveError> {
        self.refresh_observed(transport, reload, cancelled, &mut || Ok(()))
    }
    /// Retire a native preview before a full read with unproven continuity.
    pub fn refresh_observed(
        &mut self,
        transport: &mut impl Transport,
        reload: bool,
        cancelled: &impl Fn() -> bool,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Refresh, LiveError> {
        self.refresh_with_budget(transport, reload, &mut Budget::new(self.limits, cancelled), on_full)
    }
    pub(crate) fn refresh_with_budget(
        &mut self,
        transport: &mut impl Transport,
        reload: bool,
        budget: &mut Budget<'_>,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Refresh, LiveError> {
        if self.library == Library::Group(0) {
            return Err(LiveError::GroupNotFound);
        }
        budget.check()?;
        if reload || self.state.is_none() {
            on_full()?;
        }
        for attempt in 0..3 {
            let next = match self.read(transport, reload || attempt != 0, budget, on_full) {
                Err(LiveError::Changing) => {
                    on_full()?;
                    continue;
                }
                outcome => outcome?,
            };
            budget.retain(&next)?;
            budget.check()?;
            let changed = self.state.as_ref().is_none_or(|old| {
                !Arc::ptr_eq(old, &next)
                    && (old.entries != next.entries
                        || old.collections != next.collections
                        || old.inventory.server != next.inventory.server)
            });
            self.state = Some(next);
            return Ok(if changed { Refresh::Changed } else { Refresh::Unchanged });
        }
        Err(LiveError::Changing)
    }
    fn prefix(&self) -> String {
        match self.library {
            Library::User => "users/0".into(),
            Library::Group(id) => format!("groups/{id}"),
        }
    }
    fn inventory(&self, transport: &mut impl Transport, budget: &mut Budget<'_>) -> Result<Inventory, LiveError> {
        let response = budget.get(transport, &format!("{}/items/top?format=versions", self.prefix()))?;
        let (server, version) = metadata(&response)?;
        let value: Value = serde_json::from_slice(&response.body).map_err(|_| LiveError::Incomplete)?;
        let object = value.as_object().ok_or(LiveError::Incomplete)?;
        if object.len() > budget.items_left {
            return Err(LiveError::Limit);
        }
        let mut versions = BTreeMap::new();
        for (key, value) in object {
            if !valid_key(key) {
                return Err(LiveError::Incomplete);
            }
            let value = value.as_u64().ok_or(LiveError::Incomplete)?;
            if value > version {
                return Err(LiveError::Changing);
            }
            versions.insert(key.clone(), value);
        }
        let total = count(&response)?;
        if total != versions.len() {
            return Err(LiveError::Incomplete);
        }
        Ok(Inventory {
            server: server.to_owned(),
            version,
            versions,
        })
    }
    fn read(
        &self,
        transport: &mut impl Transport,
        reload: bool,
        budget: &mut Budget<'_>,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Arc<State>, LiveError> {
        let before = self.inventory(transport, budget)?;
        let previous = self
            .state
            .as_ref()
            .filter(|s| !reload && s.inventory.server == before.server && s.inventory.version <= before.version);
        if let Some(state) = previous.filter(|state| state.inventory == before) {
            return Ok(state.clone());
        }
        if previous.is_none() {
            on_full()?;
        }
        let mut entries = previous.map(|s| s.entries.clone()).unwrap_or_default();
        entries.retain(|key, _| before.versions.contains_key(key));
        let mut seen_version = before.version;
        let changed: Vec<_> = before
            .versions
            .iter()
            .filter(|(key, version)| previous.is_none_or(|s| s.inventory.versions.get(*key) != Some(*version)))
            .map(|(key, _)| key.clone())
            .collect();
        for keys in changed.chunks(KEY_BATCH) {
            let response = budget.get(
                transport,
                &format!(
                    "{}/items/top?format=json&include=data&itemKey={}&limit={KEY_BATCH}",
                    self.prefix(),
                    keys.join(",")
                ),
            )?;
            let version = fence(&response, &before)?;
            if version < seen_version {
                return Err(LiveError::Changing);
            }
            seen_version = version;
            let rows = rows(&response)?;
            if rows.len() != keys.len() || count(&response)? != keys.len() {
                return Err(LiveError::Changing);
            }
            let mut claims = IdentityClaims::default();
            for row in &rows {
                if let Some(key) = row_key(row)? {
                    if !keys.iter().any(|requested| requested == key) {
                        return Err(LiveError::Changing);
                    }
                    claims.claim(key.to_owned(), ());
                }
            }
            if claims.duplicates().next().is_some() {
                return Err(LiveError::Changing);
            }
            let mut unkeyed = Vec::new();
            for row in rows {
                let (key, entry, version) = entry(row)?;
                let Some(key) = key else {
                    unkeyed.push(version);
                    continue;
                };
                if version.is_some_and(|version| before.versions[&key] != version) {
                    return Err(LiveError::Changing);
                }
                entries.insert(key, Arc::new(entry));
            }
            // Anonymous omissions account for exactly the unreturned keys.
            // Never associate bibliographic data with a guessed identity.
            let mut missing: Vec<_> = keys.iter().filter(|key| !claims.is_unique(*key)).collect();
            let missing_count = missing.len();
            for version in unkeyed.iter().flatten() {
                let Some(index) = missing.iter().position(|key| before.versions[*key] == *version) else {
                    return Err(LiveError::Changing);
                };
                missing.swap_remove(index);
            }
            if unkeyed.len() != missing_count {
                return Err(LiveError::Changing);
            }
            for key in keys.iter().filter(|key| !claims.is_unique(*key)) {
                entries.insert(key.clone(), Arc::new(malformed_entry()));
            }
        }
        let collections = match previous.filter(|s| s.inventory.version == before.version) {
            Some(state) => state.collections.clone(),
            None => Arc::new(self.read_collections(transport, budget, &before)?),
        };
        let after = self.inventory(transport, budget)?;
        if before != after || after.version < seen_version || entries.len() != after.versions.len() {
            return Err(LiveError::Changing);
        }
        Ok(Arc::new(State {
            inventory: after,
            entries,
            collections,
            retained: OnceLock::new(),
        }))
    }

    fn read_collections(
        &self,
        transport: &mut impl Transport,
        budget: &mut Budget<'_>,
        inventory: &Inventory,
    ) -> Result<BTreeMap<String, CollectionData>, LiveError> {
        const PAGE: usize = 100;
        let mut collections = BTreeMap::new();
        let mut expected = None;
        loop {
            let start = collections.len();
            let response = budget.get(
                transport,
                &format!(
                    "{}/collections?format=json&include=data&limit={PAGE}&start={start}",
                    self.prefix()
                ),
            )?;
            if fence(&response, inventory)? != inventory.version {
                return Err(LiveError::Changing);
            }
            let total = count(&response)?;
            if total > budget.collections_left {
                return Err(LiveError::Limit);
            }
            let page = rows(&response)?;
            if *expected.get_or_insert(total) != total || page.len() != total.saturating_sub(start).min(PAGE) {
                return Err(LiveError::Changing);
            }
            for row in page {
                let data = row.get("data").ok_or(LiveError::Incomplete)?;
                let key = row_key(&row)?.ok_or(LiveError::Incomplete)?;
                let name = data["name"].as_str().ok_or(LiveError::Incomplete)?;
                if name.len() > 256 * 1024 {
                    return Err(LiveError::Limit);
                }
                let parent = match data.get("parentCollection") {
                    None | Some(Value::Bool(false)) => None,
                    Some(Value::String(key)) if valid_key(key) => Some(key.clone()),
                    _ => return Err(LiveError::Incomplete),
                };
                if collections
                    .insert(
                        key.to_owned(),
                        CollectionData {
                            name: name.to_owned(),
                            parent,
                        },
                    )
                    .is_some()
                {
                    return Err(LiveError::Changing);
                }
            }
            if collections.len() == total {
                return Ok(collections);
            }
        }
    }
}

pub(crate) struct Budget<'a> {
    limits: Limits,
    items_left: usize,
    collections_left: usize,
    retained_bytes_left: usize,
    started: Instant,
    cancelled: &'a dyn Fn() -> bool,
}
impl<'a> Budget<'a> {
    pub(crate) fn new(limits: Limits, cancelled: &'a dyn Fn() -> bool) -> Self {
        Self {
            limits,
            items_left: limits.items,
            collections_left: limits.items,
            retained_bytes_left: limits.bytes,
            started: Instant::now(),
            cancelled,
        }
    }
    fn retain(&mut self, state: &State) -> Result<(), LiveError> {
        let (items, bytes) = state.retained_size();
        let items_left = self.items_left.checked_sub(items).ok_or(LiveError::Limit)?;
        let collections_left = self
            .collections_left
            .checked_sub(state.collections.len())
            .ok_or(LiveError::Limit)?;
        let bytes_left = self.retained_bytes_left.checked_sub(bytes).ok_or(LiveError::Limit)?;
        self.items_left = items_left;
        self.collections_left = collections_left;
        self.retained_bytes_left = bytes_left;
        Ok(())
    }
    fn check(&self) -> Result<(), LiveError> {
        if (self.cancelled)() {
            return Err(LiveError::Cancelled);
        }
        if self.started.elapsed() >= self.limits.elapsed {
            return Err(LiveError::Transport(TransportError::TimedOut));
        }
        Ok(())
    }
    pub(crate) fn get(&mut self, transport: &mut impl Transport, path: &str) -> Result<Response, LiveError> {
        self.check()?;
        if self.limits.requests == 0 {
            return Err(LiveError::Limit);
        }
        self.limits.requests -= 1;
        let response = transport.get(path).map_err(LiveError::Transport)?;
        self.check()?;
        self.limits.bytes = self
            .limits
            .bytes
            .checked_sub(response.body.len())
            .ok_or(LiveError::Limit)?;
        super::api::checked(response, path.starts_with("groups/"))
    }
}
pub(super) fn metadata(response: &Response) -> Result<(&str, u64), LiveError> {
    let server = response
        .header("Zotero-Server-ID")
        .filter(|id| !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(LiveError::Incomplete)?;
    let version = response
        .header("Last-Modified-Version")
        .and_then(number)
        .ok_or(LiveError::Incomplete)?;
    Ok((server, version))
}
fn fence(response: &Response, inventory: &Inventory) -> Result<u64, LiveError> {
    let (server, version) = metadata(response)?;
    if server != inventory.server {
        return Err(LiveError::Changing);
    }
    Ok(version)
}
fn number(value: &str) -> Option<u64> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}
fn count(response: &Response) -> Result<usize, LiveError> {
    response
        .header("Total-Results")
        .and_then(number)
        .and_then(|n| n.try_into().ok())
        .ok_or(LiveError::Incomplete)
}
fn rows(response: &Response) -> Result<Vec<Value>, LiveError> {
    serde_json::from_slice::<Vec<Value>>(&response.body).map_err(|_| LiveError::Incomplete)
}

#[cfg(test)]
#[test]
fn uneven_groups_use_a_shared_budget_and_stop_at_the_total_limit() {
    use serde_json::json;

    struct Groups;
    impl Transport for Groups {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let group = path.strip_prefix("groups/").unwrap().split('/').next().unwrap();
            let keys = match group {
                "1" => &["SYN00001", "SYN00002", "SYN00003"][..],
                "2" => &["SYN00004"][..],
                "3" => &["SYN00005"][..],
                _ => unreachable!(),
            };
            let (body, total) = if path.contains("/collections?") {
                (json!([]), 0)
            } else if path.ends_with("format=versions") {
                let inventory: serde_json::Map<_, _> = keys.iter().map(|key| (key.to_string(), json!(1))).collect();
                (Value::Object(inventory), keys.len())
            } else {
                let rows: Vec<_> = keys.iter().map(|key| json!({
                    "key":key,"version":1,"data":{
                        "key":key,"version":1,"itemType":"book","title":"Invented atlas","dateModified":"2026-12-12T00:00:00Z"
                    }
                })).collect();
                (json!(rows), keys.len())
            };
            Ok(Response {
                status: 200,
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0".into()),
                    ("Zotero-Server-ID".into(), "invented".into()),
                    ("Last-Modified-Version".into(), "1".into()),
                    ("Total-Results".into(), total.to_string()),
                ],
                body: serde_json::to_vec(&body).unwrap(),
            })
        }
    }

    let mut budget = Budget::new(
        Limits {
            requests: 9,
            items: 4,
            ..Limits::default()
        },
        &|| false,
    );
    let mut large = LiveReader::new(Library::Group(1));
    let mut small = LiveReader::new(Library::Group(2));
    let mut extra = LiveReader::new(Library::Group(3));
    for (reader, count) in [(&mut large, 3), (&mut small, 1)] {
        reader
            .refresh_with_budget(&mut Groups, false, &mut budget, &mut || Ok(()))
            .unwrap();
        assert_eq!(reader.items().len(), count);
    }
    assert_eq!(
        extra.refresh_with_budget(&mut Groups, false, &mut budget, &mut || Ok(())),
        Err(LiveError::Limit)
    );
    assert!(extra.items().is_empty());
}
pub(super) fn timestamp(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return None;
    }
    let part = |a: usize, b: usize| std::str::from_utf8(&bytes[a..b]).ok().and_then(number);
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        part(0, 4),
        part(5, 7),
        part(8, 10),
        part(11, 13),
        part(14, 16),
        part(17, 19),
    ) else {
        return None;
    };
    let days = match month {
        2 => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    if !(year > 0 && (1..=days).contains(&day) && hour < 24 && minute < 60 && second < 60) {
        return None;
    }
    let year = year as i64 - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month = month as i64;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    Some(days * 86400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64)
}
fn malformed_entry() -> Entry {
    Entry {
        warning: Some(LiveWarning::MalformedItem),
        item: None,
        modified: None,
    }
}

fn row_key(row: &Value) -> Result<Option<&str>, LiveError> {
    let inner = row.pointer("/data/key");
    if row.get("key").zip(inner).is_some_and(|(outer, inner)| outer != inner) {
        return Err(LiveError::Incomplete);
    }
    Ok(row
        .get("key")
        .or(inner)
        .and_then(Value::as_str)
        .filter(|key| valid_key(key)))
}

/// One item row from Zotero's local API or zotero.org, which answer alike:
/// its key, its data (none for a note, attachment, annotation or trashed
/// item, or one too large to keep), a warning, and its version.
pub(crate) fn item_row(row: Value) -> Result<ItemRow, LiveError> {
    let (key, entry, version) = entry(row)?;
    Ok(ItemRow {
        key,
        item: entry.item,
        warning: entry.warning,
        version,
    })
}

pub(crate) struct ItemRow {
    pub(crate) key: Option<String>,
    pub(crate) item: Option<ItemData>,
    pub(crate) warning: Option<LiveWarning>,
    pub(crate) version: Option<u64>,
}

fn entry(row: Value) -> Result<(Option<String>, Entry, Option<u64>), LiveError> {
    let data = row.get("data").and_then(Value::as_object);
    let inner_version = data.and_then(|data| data.get("version"));
    if row
        .get("version")
        .zip(inner_version)
        .is_some_and(|(outer, inner)| outer != inner)
    {
        return Err(LiveError::Incomplete);
    }
    let key = row_key(&row)?;
    if key.is_none()
        || data.is_none_or(|data| {
            data.keys()
                .all(|name| matches!(name.as_str(), "key" | "version" | "itemType"))
        })
    {
        let version = row.get("version").or(inner_version).and_then(Value::as_u64);
        return Ok((key.map(str::to_owned), malformed_entry(), version));
    }
    let data = row
        .get("data")
        .and_then(Value::as_object)
        .ok_or(LiveError::Incomplete)?;
    let key = data
        .get("key")
        .and_then(Value::as_str)
        .filter(|key| valid_key(key))
        .ok_or(LiveError::Incomplete)?;
    if row.get("key").and_then(Value::as_str) != Some(key) {
        return Err(LiveError::Incomplete);
    }
    let version = data
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(LiveError::Incomplete)?;
    if row.get("version").and_then(Value::as_u64) != Some(version) {
        return Err(LiveError::Incomplete);
    }
    let modified = data
        .get("dateModified")
        .and_then(Value::as_str)
        .filter(|v| timestamp(v).is_some())
        .ok_or(LiveError::Incomplete)?
        .to_owned();
    let kind = data
        .get("itemType")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .ok_or(LiveError::Incomplete)?;
    let (item, warning) = if matches!(kind, "note" | "attachment" | "annotation")
        || data.get("deleted").is_some_and(|v| v == 1 || v == true)
    {
        (None, None)
    } else {
        match item_data(data, key, kind) {
            Ok(item) => (Some(item), None),
            Err(LiveError::Limit) => (None, Some(LiveWarning::ItemTooLarge)),
            Err(error) => return Err(error),
        }
    };
    Ok((
        Some(key.to_owned()),
        Entry {
            warning,
            item,
            modified: Some(modified),
        },
        Some(version),
    ))
}

fn item_data(data: &serde_json::Map<String, Value>, key: &str, kind: &str) -> Result<ItemData, LiveError> {
    if serde_json::to_vec(data).map_err(|_| LiveError::Incomplete)?.len() > 2 * 1024 * 1024 {
        return Err(LiveError::Limit);
    }
    let mut creators = Vec::new();
    if let Some(values) = data.get("creators") {
        let values = values.as_array().ok_or(LiveError::Incomplete)?;
        if values.len() > 4096 {
            return Err(LiveError::Limit);
        }
        for value in values {
            let object = value.as_object().ok_or(LiveError::Incomplete)?;
            let text = |name| -> Result<String, LiveError> {
                match object.get(name) {
                    None => Ok(String::new()),
                    Some(Value::String(text)) if text.len() <= 256 * 1024 => Ok(text.clone()),
                    Some(Value::String(_)) => Err(LiveError::Limit),
                    _ => Err(LiveError::Incomplete),
                }
            };
            let field_mode = match object.get("fieldMode") {
                None => 0,
                Some(v) => v.as_u64().filter(|v| *v <= 1).ok_or(LiveError::Incomplete)? as u8,
            };
            creators.push(CreatorData {
                creator_type: text("creatorType")?,
                first_name: text("firstName")?,
                last_name: text("lastName")?,
                name: text("name")?,
                field_mode,
            });
        }
    }
    let mut fields = BTreeMap::new();
    for (name, value) in data {
        if matches!(
            name.as_str(),
            "key"
                | "creators"
                | "tags"
                | "collections"
                | "relations"
                | "itemType"
                | "dateModified"
                | "parentItem"
                | "version"
                | "deleted"
                | "path"
                | "filename"
                | "note"
                | "contentType"
                | "linkMode"
                | "md5"
                | "charset"
                | "mtime"
        ) {
            continue;
        }
        if value.as_str().is_some_and(|text| text.len() > 256 * 1024) {
            return Err(LiveError::Limit);
        }
        let text = match value {
            Value::String(text) => text.clone(),
            Value::Number(number) if matches!(name.as_str(), "title" | "publicationTitle" | "volume") => {
                number.to_string()
            }
            // Keep the label as an empty marker for schema-aware Field warnings.
            _ => String::new(),
        };
        fields.insert(name.clone(), text);
    }
    if fields.len() > 256 {
        return Err(LiveError::Limit);
    }
    let strings = |field, read: fn(&Value) -> Option<&str>| -> Result<Vec<String>, LiveError> {
        let Some(values) = data.get(field) else {
            return Ok(Vec::new());
        };
        let mut values = values
            .as_array()
            .ok_or(LiveError::Incomplete)?
            .iter()
            .map(|value| read(value).map(str::to_owned).ok_or(LiveError::Incomplete))
            .collect::<Result<Vec<_>, _>>()?;
        values.sort_unstable();
        values.dedup();
        Ok(values)
    };
    Ok(ItemData {
        key: key.into(),
        item_type: kind.into(),
        creators,
        fields,
        tags: strings("tags", |value| value.get("tag")?.as_str().filter(|tag| !tag.is_empty()))?,
        collections: strings("collections", |value| value.as_str().filter(|key| valid_key(key)))?,
    })
}

#[cfg(test)]
#[test]
fn newest_highlight_reads_one_item_per_page_and_trims_at_a_word_boundary() {
    use serde_json::json;
    use std::collections::VecDeque;
    struct Fake(VecDeque<(&'static str, Value)>);
    impl Transport for Fake {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let (expected, body) = self.0.pop_front().unwrap();
            assert_eq!(path, expected);
            Ok(Response {
                status: 200,
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0".into()),
                ],
                body: serde_json::to_vec(&body).unwrap(),
            })
        }
    }
    let whole_words = "éclair ".repeat(39);
    let mut zotero = Fake(VecDeque::from([
        (
            "users/0/items?itemType=annotation&sort=dateModified&direction=desc&limit=1&start=0",
            json!([{"data":{"itemType":"annotation","annotationType":"note"}}]),
        ),
        (
            "users/0/items?itemType=annotation&sort=dateModified&direction=desc&limit=1&start=1",
            json!([{"data":{
                "itemType":"annotation","annotationType":"highlight","parentItem":"FILE0001",
                "annotationPageLabel":"xxiv","annotationText":format!("{whole_words}experiment"),
                "dateModified":"2026-10-27T12:00:00Z"
            }}]),
        ),
        (
            "users/0/items/FILE0001",
            json!({"data":{
                "itemType":"attachment","contentType":"application/pdf","key":"FILE0001","parentItem":"SYNTH001"
            }}),
        ),
    ]));
    let highlight = newest_highlight(&mut zotero, Library::User, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(highlight.parent_key, "SYNTH001");
    assert_eq!(highlight.page_label.as_deref(), Some("xxiv"));
    assert_eq!(highlight.excerpt, whole_words.trim_end());
    assert_eq!(highlight.excerpt.chars().count(), 272);
    assert!(zotero.0.is_empty());
}

#[cfg(test)]
#[test]
fn annotations_page_through_each_attachment_and_keep_reading_order() {
    use serde_json::json;
    use std::collections::VecDeque;
    struct Fake(VecDeque<(String, Value)>);
    impl Transport for Fake {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let (expected, body) = self.0.pop_front().unwrap();
            assert_eq!(path, expected);
            Ok(Response {
                status: 200,
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0".into()),
                ],
                body: serde_json::to_vec(&body).unwrap(),
            })
        }
    }
    let row = |key: &str, kind: &str, text: Value, order: &str| {
        json!({"data":{
            "key":key,"itemType":"annotation","parentItem":"FILE0001","annotationType":kind,
            "annotationText":text,"annotationComment":"","annotationPageLabel":"7",
            "annotationColor":"#FFD400","annotationSortIndex":order
        }})
    };
    // A full first page: one hundred image annotations, which hold no words.
    let full: Vec<Value> = (0..100)
        .map(|n| row(&format!("IMAG{n:04}"), "image", Value::Null, "00009|000000|00000"))
        .collect();
    let mut zotero = Fake(VecDeque::from([
        (
            "groups/7/items/FILE0001/children?itemType=annotation&limit=100&start=0".to_owned(),
            Value::Array(full),
        ),
        (
            "groups/7/items/FILE0001/children?itemType=annotation&limit=100&start=100".to_owned(),
            json!([
                row("LATE0001", "highlight", json!("Later words."), "00001|000200|00000"),
                row("EARL0001", "underline", json!("Earlier words."), "00001|000100|00000"),
                {"data":{"key":"GONE0001","itemType":"annotation","parentItem":"FILE0001","deleted":true,
                    "annotationType":"highlight","annotationText":"Trashed.","annotationSortIndex":"00000|000000|00000"}}
            ]),
        ),
    ]));
    let found = annotations(&mut zotero, Library::Group(7), &["FILE0001".to_owned()], &|| false).unwrap();
    let keys: Vec<_> = found
        .iter()
        .map(|found| (found.key.as_str(), found.text.as_str()))
        .collect();
    assert_eq!(keys, [("EARL0001", "Earlier words."), ("LATE0001", "Later words.")]);
    assert_eq!(found[0].color.as_deref(), Some("#ffd400"));
    assert!(zotero.0.is_empty());
}

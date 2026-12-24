//! One field journal per committed object. A change supersedes only the
//! revisions it observed, including when both peers wrote the same value.
//! The SQLite data column is a read cache. Never journal a source projection.
use super::{
    identity::random_id,
    store::{LocalLibrary, commit, read_objects, unavailable},
};
use ibis_core::contract::{
    CitationItem, CitationKey, CitationKeySource, Collection, EngineError, ErrorCode, ErrorReason, Fingerprint,
    ItemRef, LibraryId, LibraryObject, Record, Snapshot, SnapshotObject, Tag, usable_citation_key,
};
use ibis_core::same_paper::Description;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, EngineError>;
type Fields = BTreeMap<String, Value>;
type Values = BTreeMap<String, Fields>;

fn stale() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: String,
    seen: BTreeSet<String>,
    fields: Fields,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub(super) item: ItemRef,
    kind: String,
    changes: Vec<Change>,
}

// Ordered authors are one CSL variable. Memberships and aliases are sets,
// so adding one never overwrites a different offline addition.
fn fields(object: &LibraryObject) -> Result<(String, Fields)> {
    let mut wire = serde_json::to_value(object).map_err(unavailable)?;
    let kind = wire["kind"].as_str().ok_or(ErrorCode::BadInput)?.to_owned();
    let mut fields: Fields = serde_json::from_value(wire["data"].take()).map_err(unavailable)?;
    fields.remove("id");
    if let Some(Value::Object(csl)) = fields.remove("csl") {
        fields.extend(csl.into_iter().map(|(k, v)| (format!("csl/{k}"), v)));
    }
    for name in ["items", "aliases"] {
        if let Some(Value::Array(values)) = fields.remove(name) {
            for value in values {
                let key = value
                    .as_str()
                    .or_else(|| value["key"].as_str())
                    .ok_or(ErrorCode::BadInput)?;
                fields.insert(format!("{name}/{key}"), value);
            }
        }
    }
    Ok((kind, fields))
}

fn selected(values: &Fields) -> &Value {
    values.values().next().unwrap_or(&Value::Null)
}

fn conflict(values: &Fields) -> bool {
    values.values().any(|v| v != selected(values))
}

impl History {
    pub(crate) fn item(&self) -> &ItemRef {
        &self.item
    }

    pub(super) fn current(&self) -> Result<LibraryObject> {
        self.object(&self.values()?)
    }

    pub(crate) fn pdf_hashes(&self) -> Result<Vec<Fingerprint>> {
        self.changes
            .iter()
            .filter_map(|change| change.fields.get("content_hash"))
            .filter(|value| !value.is_null())
            .map(|value| serde_json::from_value(value.clone()).map_err(|_| ErrorCode::BadInput.into()))
            .collect()
    }

    pub(super) fn new(object: &LibraryObject) -> Result<Self> {
        let (kind, mut fields) = fields(object)?;
        fields.insert("live".into(), json!(true));
        Ok(Self {
            item: object.id().clone(),
            kind,
            changes: vec![Change {
                id: random_id()?,
                seen: BTreeSet::new(),
                fields,
            }],
        })
    }

    // Inputs are complete, dependency-first item histories. Reject missing
    // parents and conflicting reuses of a revision before updating the cache.
    fn values(&self) -> Result<Values> {
        let mut values = Values::new();
        let mut known = BTreeSet::new();
        if !valid_id(&self.item.key) || self.changes.is_empty() {
            return Err(ErrorCode::BadInput.into());
        }
        for change in &self.changes {
            if !valid_id(&change.id)
                || change.seen.is_empty() != known.is_empty()
                || !change.seen.is_subset(&known)
                || !known.insert(change.id.clone())
                || !change.fields.get("live").is_some_and(Value::is_boolean)
            {
                return Err(ErrorCode::BadInput.into());
            }
            for (name, value) in &change.fields {
                if !self.valid_field(name, value) {
                    return Err(ErrorCode::BadInput.into());
                }
                let writers = values.entry(name.clone()).or_default();
                writers.retain(|id, _| !change.seen.contains(id));
                writers.insert(change.id.clone(), value.clone());
            }
        }
        Ok(values)
    }

    fn valid_field(&self, name: &str, value: &Value) -> bool {
        let scoped = |id: &ItemRef| id.library == self.item.library && valid_id(&id.key) && id != &self.item;
        if name == "live" {
            return value.is_boolean();
        }
        if let Some(key) = name.strip_prefix("version/") {
            return self.kind == "record"
                && valid_id(key)
                && key != self.item.key
                && (value.is_null() || value == true);
        }
        if name == "parent" || name == "redirect" || name.starts_with("items/") {
            let allowed = match name {
                "redirect" => self.kind == "record",
                "parent" => matches!(self.kind.as_str(), "annotation" | "attachment" | "note" | "collection"),
                _ => matches!(self.kind.as_str(), "collection" | "tag"),
            };
            return allowed
                && (value.is_null()
                    || serde_json::from_value::<ItemRef>(value.clone())
                        .is_ok_and(|id| scoped(&id) && name.strip_prefix("items/").is_none_or(|key| key == id.key)));
        }
        if let Some(key) = name.strip_prefix("aliases/") {
            return self.kind == "record" && usable_citation_key(key) && (value.is_null() || value == key);
        }
        if let Some(field) = name.strip_prefix("csl/") {
            return self.kind == "record" && !matches!(field, "id" | "file" | "citation-key");
        }
        match self.kind.as_str() {
            "record" => matches!(name, "citation_keys" | "identifiers" | "warnings" | "added_at"),
            "annotation" => matches!(name, "text" | "comment" | "page_label" | "page_index"),
            "note" => name == "text",
            "attachment" => matches!(name, "title" | "media_type" | "content_hash" | "availability"),
            "collection" | "tag" => name == "name",
            _ => false,
        }
    }

    fn join(&mut self, other: &Self) -> Result<()> {
        if self.kind != other.kind || self.item != other.item || self.changes.first() != other.changes.first() {
            return Err(ErrorCode::BadInput.into());
        }
        other.values()?;
        let known: BTreeMap<_, _> = self.changes.iter().map(|c| (&c.id, c)).collect();
        let mut extra = vec![];
        for change in &other.changes {
            match known.get(&change.id) {
                None => extra.push(change.clone()),
                Some(old) if *old != change => return Err(ErrorCode::BadInput.into()),
                _ => (),
            }
        }
        self.changes.extend(extra);
        // Canonical dependency order also gives both reviewers the same token.
        let mut depth = BTreeMap::new();
        for change in &self.changes {
            let level = change.seen.iter().map(|id| depth[id]).max().unwrap_or(0usize) + 1;
            depth.insert(change.id.clone(), level);
        }
        self.changes
            .sort_by(|a, b| (depth[&a.id], &a.id).cmp(&(depth[&b.id], &b.id)));
        Ok(())
    }

    fn change(&mut self, values: &Values, mut patch: Fields) -> Result<()> {
        patch.entry("live".into()).or_insert(json!(true));
        let seen = patch
            .keys()
            .filter_map(|key| values.get(key))
            .flat_map(|v| v.keys().cloned())
            .collect();
        self.changes.push(Change {
            id: random_id()?,
            seen,
            fields: patch,
        });
        Ok(())
    }

    fn edit(&mut self, object: &LibraryObject) -> Result<()> {
        let values = self.values()?;
        if values.values().any(conflict)
            || selected(&values["live"]) != true
            || values.get("redirect").is_some_and(|v| !selected(v).is_null())
        {
            return Err(stale());
        }
        let (kind, mut next) = fields(object)?;
        if self.kind != kind || self.item != *object.id() {
            return Err(ErrorCode::BadInput.into());
        }
        for key in values.keys().filter(|key| !special(key)) {
            next.entry(key.clone()).or_insert(Value::Null);
        }
        next.retain(|k, v| values.get(k).map(selected) != Some(v));
        if !next.is_empty() {
            self.change(&values, next)?;
        }
        Ok(())
    }

    fn object(&self, values: &Values) -> Result<LibraryObject> {
        let mut data = json!({"id":self.item});
        let mut aliases = vec![];
        let mut items = vec![];
        if self.kind == "record" {
            data["csl"] = json!({});
        }
        for (name, writers) in values {
            let value = selected(writers);
            if value.is_null() || special(name) {
                continue;
            }
            if let Some(k) = name.strip_prefix("csl/") {
                data["csl"][k] = value.clone();
            } else if name.starts_with("aliases/") {
                aliases.push(value);
            } else if name.starts_with("items/") {
                items.push(value);
            } else {
                data[name] = value.clone();
            }
        }
        if self.kind == "record" {
            data["aliases"] = json!(aliases);
        }
        if matches!(self.kind.as_str(), "collection" | "tag") {
            data["items"] = json!(items);
        }
        let object: LibraryObject =
            serde_json::from_value(json!({"kind":self.kind,"data":data})).map_err(|_| ErrorCode::BadInput)?;
        if let LibraryObject::Record(r) = &object
            && (r.citation_keys.len() != 1
                || r.citation_keys[0].source != CitationKeySource::Ibis
                || r.lookup_keys().any(|k| !usable_citation_key(k)))
        {
            return Err(ErrorCode::BadInput.into());
        }
        Ok(object)
    }
}

fn special(key: &str) -> bool {
    matches!(key, "live" | "redirect") || key.starts_with("version/")
}

fn load(db: &Connection, id: &ItemRef) -> Result<Option<History>> {
    let data: Option<Vec<u8>> = db
        .prepare("SELECT history FROM objects WHERE id=?")
        .map_err(unavailable)?
        .query_row([&id.key], |r| r.get(0))
        .optional()
        .map_err(unavailable)?;
    data.map(|b| serde_json::from_slice(&b).map_err(unavailable))
        .transpose()
}

pub(crate) fn save(db: &Connection, object: &LibraryObject) -> Result<()> {
    let history = if let Some(mut history) = load(db, object.id())? {
        history.edit(object)?;
        history
    } else {
        History::new(object)?
    };
    persist(db, &history)
}

pub(super) fn persist(db: &Connection, history: &History) -> Result<()> {
    let values = history.values()?;
    let object = history.object(&values)?;
    let unusual = values.iter().any(|(key, v)| {
        conflict(v)
            || (special(key)
                && if key == "live" {
                    selected(v) != true
                } else {
                    !selected(v).is_null()
                })
    });
    let data = serde_json::to_string(&object).map_err(unavailable)?;
    let encoded = serde_json::to_vec(history).map_err(unavailable)?;
    db.prepare(
        "INSERT INTO objects(id,data,history,unusual) VALUES(?1,?2,?3,?4)
        ON CONFLICT(id) DO UPDATE SET data=excluded.data,history=excluded.history,unusual=excluded.unusual
        WHERE objects.history<>excluded.history",
    )
    .map_err(unavailable)?
    .execute(params![history.item.key, data, encoded, unusual])
    .map_err(unavailable)?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Conflict {
    Field {
        item: ItemRef,
        field: String,
        choices: Vec<Value>,
    },
    Redirect {
        path: Vec<ItemRef>,
    },
    Key {
        key: String,
        owners: Vec<ItemRef>,
    },
}

#[derive(Default, Debug, Eq, PartialEq)]
pub struct Review {
    pub conflicts: Vec<Conflict>,
    pub redirects: BTreeMap<ItemRef, ItemRef>,
    pub versions: BTreeSet<(ItemRef, ItemRef)>,
    pub trashed: BTreeSet<ItemRef>,
    /// Gone from their source, or from one that is not connected. Ibis keeps
    /// them for the documents that cite them, and offers them nowhere.
    pub(crate) away: BTreeSet<ItemRef>,
    /// What the connected source has, by the key each entry has in its file.
    /// Zotero's have none here.
    here: BTreeMap<ItemRef, String>,
    /// Who answers to a key that others also carry, as an old name or while
    /// they are away.
    owners: BTreeMap<String, ItemRef>,
    blocked: BTreeSet<ItemRef>,
    revisions: BTreeMap<ItemRef, Fingerprint>,
}

impl Review {
    pub(crate) fn revision(&self, item: &ItemRef) -> Option<&Fingerprint> {
        self.revisions.get(item)
    }

    /// In the Trash, merged into another or waiting for a choice, so no source
    /// changes it.
    pub(crate) fn set_aside(&self, item: &ItemRef) -> bool {
        self.trashed.contains(item) || self.blocked.contains(item) || self.redirects.contains_key(item)
    }

    pub fn resolve(&self, item: &ItemRef) -> Option<&ItemRef> {
        self.redirects
            .get(item)
            .or_else(|| self.revisions.get_key_value(item).map(|(id, _)| id))
            .filter(|id| !self.blocked.contains(*id) && !self.trashed.contains(*id) && !self.away.contains(*id))
    }

    pub(crate) fn collect(db: &Connection, objects: &[LibraryObject]) -> Result<Self> {
        Self::beside(db, connected(db)?.as_deref(), objects)
    }

    /// Reviewed as if `source` were connected.
    fn beside(db: &Connection, source: Option<&str>, objects: &[LibraryObject]) -> Result<Self> {
        let (away, here) = (away(db, source)?, here(db, source)?);
        let ids = || objects.iter().map(LibraryObject::id);
        let away = ids().filter(|id| away.contains(&id.key)).cloned().collect();
        let here = ids().filter_map(|id| Some((id.clone(), here.get(&id.key)?.clone())));
        Self::reviewed(db, objects, away, here.collect())
    }

    /// Reviewed with what a read has just found to be away, and to be `here`.
    pub(crate) fn reviewed(
        db: &Connection,
        objects: &[LibraryObject],
        away: BTreeSet<ItemRef>,
        here: BTreeMap<ItemRef, String>,
    ) -> Result<Self> {
        let mut review = Self {
            away,
            here,
            ..Self::default()
        };
        let mut edges = BTreeMap::new();
        let mut statement = db
            .prepare("SELECT history FROM objects WHERE unusual ORDER BY id")
            .map_err(unavailable)?;
        let mut rows = statement.query([]).map_err(unavailable)?;
        while let Some(row) = rows.next().map_err(unavailable)? {
            let history: History =
                serde_json::from_slice(row.get_ref(0).map_err(unavailable)?.as_blob().map_err(unavailable)?)
                    .map_err(unavailable)?;
            let item = &history.item;
            for (field, writers) in history.values()? {
                if conflict(&writers) {
                    review.blocked.insert(item.clone());
                    let mut choices = Vec::new();
                    for value in writers.into_values() {
                        if !choices.contains(&value) {
                            choices.push(value);
                        }
                    }
                    review.conflicts.push(Conflict::Field {
                        item: item.clone(),
                        field,
                        choices,
                    });
                    continue;
                }
                let value = selected(&writers);
                if field == "live" && value == false {
                    review.trashed.insert(item.clone());
                }
                if field == "redirect" && !value.is_null() {
                    let target: ItemRef = serde_json::from_value(value.clone()).map_err(|_| ErrorCode::BadInput)?;
                    edges.insert(item.clone(), target);
                }
                if let Some(key) = field.strip_prefix("version/")
                    && value == true
                {
                    review.versions.insert((
                        item.clone(),
                        ItemRef {
                            library: item.library.clone(),
                            key: key.to_owned(),
                        },
                    ));
                }
            }
        }
        let records: BTreeSet<_> = objects
            .iter()
            .filter_map(LibraryObject::as_record)
            .map(|r| &r.id)
            .collect();
        // Walk each edge once. An unresolved chain never selects a target.
        for start in edges.keys() {
            if review.blocked.contains(start) || review.redirects.contains_key(start) {
                continue;
            }
            let mut path = vec![];
            let mut seen = BTreeSet::new();
            let mut at = start;
            while let Some(next) = edges.get(at) {
                if review.blocked.contains(at) || review.trashed.contains(at) || !seen.insert(at) {
                    break;
                }
                if let Some(target) = review.redirects.get(at) {
                    at = target;
                    break;
                }
                path.push(at.clone());
                at = next;
            }
            if edges.contains_key(at)
                || !records.contains(at)
                || review.trashed.contains(at)
                || review.blocked.contains(at)
            {
                review.blocked.extend(path.iter().cloned());
                if !path.is_empty() {
                    review.conflicts.push(Conflict::Redirect { path });
                }
            } else {
                let target = at.clone();
                for id in path {
                    review.redirects.insert(id, target.clone());
                }
            }
        }
        let mut claims: BTreeMap<String, (BTreeSet<ItemRef>, BTreeSet<ItemRef>)> = BTreeMap::new();
        for record in objects.iter().filter_map(LibraryObject::as_record) {
            if review.trashed.contains(&record.id) {
                continue;
            }
            let id = review.redirects.get(&record.id).unwrap_or(&record.id);
            for key in record.lookup_keys() {
                let (owners, current) = claims.entry(key.to_ascii_lowercase()).or_default();
                owners.insert(id.clone());
                if id == &record.id && record.citation_keys.iter().any(|own| own.value == key) {
                    current.insert(id.clone());
                }
            }
        }
        let mut named: BTreeMap<String, BTreeSet<ItemRef>> = BTreeMap::new();
        for (id, name) in review.here.iter().filter(|(_, name)| !name.is_empty()) {
            let kept = review.redirects.get(id);
            let name = name.to_ascii_lowercase();
            if let Some(kept) = kept {
                claims.entry(name.clone()).or_default().0.insert(kept.clone());
            }
            named.entry(name).or_default().insert(kept.unwrap_or(id).clone());
        }
        let connected = review.connected();
        let nothing = BTreeSet::new();
        for (key, (mut owners, mut current)) in claims {
            if owners.len() < 2 {
                continue;
            }
            let named = named.get(key.as_str()).unwrap_or(&nothing) & &owners;
            // One that is away keeps its name while nothing here goes by it.
            for ids in [&mut owners, &mut current] {
                if ids.iter().any(|id| !review.away.contains(id)) {
                    ids.retain(|id| !review.away.contains(id));
                }
            }
            // An entry's key in the connected file finds that entry, whatever
            // the person calls it. Of two that go by one key, it is the one in
            // the connected source.
            let mut chosen = current.clone();
            chosen.retain(|id| connected.contains(id));
            let sole = [&named, &owners, &current, &chosen]
                .into_iter()
                .find(|ids| ids.len() == 1);
            if let Some(owner) = sole.and_then(BTreeSet::first) {
                review.owners.insert(key, owner.clone());
            } else if owners.is_disjoint(&review.away) {
                review.conflicts.push(Conflict::Key {
                    key,
                    owners: owners.into_iter().collect(),
                });
            }
        }
        Ok(review)
    }

    /// What the connected source has, by the reference that was kept of each.
    fn connected(&self) -> BTreeSet<ItemRef> {
        let kept = |id| self.redirects.get(id).unwrap_or(id).clone();
        self.here.keys().map(kept).collect()
    }

    /// What belonged to a merged reference belongs to the one that was kept.
    pub(crate) fn follow(&self, objects: &mut [LibraryObject]) {
        let kept = |id: &mut ItemRef| {
            if let Some(target) = self.redirects.get(id) {
                *id = target.clone();
            }
        };
        for object in objects {
            match object {
                LibraryObject::Attachment(file) => file.parent.iter_mut().for_each(kept),
                LibraryObject::Note(note) => note.parent.iter_mut().for_each(kept),
                LibraryObject::Collection(Collection { items, .. }) | LibraryObject::Tag(Tag { items, .. }) => {
                    items.iter_mut().for_each(kept);
                    let mut seen = BTreeSet::new();
                    items.retain(|id| seen.insert(id.clone()));
                }
                LibraryObject::Record(_) | LibraryObject::Annotation(_) => {}
            }
        }
    }
}

/// The references merged into `item`, also through another.
pub(crate) fn merged_into(db: &Connection, item: &str) -> Result<BTreeSet<String>> {
    let mut edges = BTreeMap::new();
    let mut statement = db
        .prepare("SELECT history FROM objects WHERE unusual")
        .map_err(unavailable)?;
    let mut rows = statement.query([]).map_err(unavailable)?;
    while let Some(row) = rows.next().map_err(unavailable)? {
        let history: History =
            serde_json::from_slice(row.get_ref(0).map_err(unavailable)?.as_blob().map_err(unavailable)?)
                .map_err(unavailable)?;
        if let Some(target) = history.values()?.get("redirect").filter(|v| !selected(v).is_null()) {
            let target: ItemRef = serde_json::from_value(selected(target).clone()).map_err(|_| ErrorCode::BadInput)?;
            edges.insert(history.item.key, target.key);
        }
    }
    let mut found = BTreeSet::from([item.to_owned()]);
    while let Some(next) = edges
        .iter()
        .find(|(from, to)| found.contains(*to) && !found.contains(*from))
    {
        found.insert(next.0.clone());
    }
    Ok(found)
}

/// The connected source is a file, by its library, or Zotero as a whole.
pub(crate) const ZOTERO: &str = "zotero";

/// Remember which source is connected. What came from another leaves the
/// Library until that one is connected again.
pub(crate) fn connect(db: &Connection, source: Option<&str>) -> Result<()> {
    if connected(db)?.as_deref() == source {
        return Ok(());
    }
    db.execute("DELETE FROM connected", []).map_err(unavailable)?;
    if let Some(source) = source {
        db.execute("INSERT INTO connected VALUES (1, ?1)", [source])
            .map_err(unavailable)?;
    }
    Ok(())
}

pub(crate) fn connected(db: &Connection) -> Result<Option<String>> {
    db.query_row("SELECT source FROM connected", [], |row| row.get(0))
        .optional()
        .map_err(unavailable)
}

/// References that came from a source and that `source` does not have now. One
/// a person made or claimed is theirs, so it is never away.
fn away(db: &Connection, source: Option<&str>) -> Result<BTreeSet<String>> {
    let mut rows = db
        .prepare(
            "SELECT item FROM source_items WHERE gone OR item NOT IN
             (SELECT item FROM source_links WHERE iif(projection IS NULL, source, ?2) = ?1)",
        )
        .map_err(unavailable)?;
    let rows = rows.query_map(params![source.unwrap_or_default(), ZOTERO], |row| row.get(0));
    rows.and_then(Iterator::collect).map_err(unavailable)
}

/// The name a `.bib` entry goes by, from the identity its reader gives it.
pub(crate) fn entry_name(external: &str) -> &str {
    external.strip_prefix("record:").unwrap_or(external)
}

/// What `source` has now, as [`Review::here`] says it. An entry that lost its
/// key to another, or left its file, is linked under its own ID.
fn here(db: &Connection, source: Option<&str>) -> Result<BTreeMap<String, String>> {
    let mut rows = db
        .prepare(
            "SELECT item, iif(projection IS NULL, external, '') FROM source_links
             WHERE iif(projection IS NULL, source, ?2) = ?1 AND external<>item AND item NOT IN (SELECT item FROM source_items WHERE gone)",
        )
        .map_err(unavailable)?;
    let rows = rows.query_map(params![source.unwrap_or_default(), ZOTERO], |row| {
        let external: String = row.get(1)?;
        Ok((row.get(0)?, entry_name(&external).to_owned()))
    });
    rows.and_then(Iterator::collect).map_err(unavailable)
}

/// The key in the connected file of each reference that has an entry there.
pub(crate) fn entries(db: &Connection, id: &LibraryId) -> Result<BTreeMap<ItemRef, String>> {
    let found = here(db, connected(db)?.as_deref())?.into_iter();
    let local = |key| ItemRef {
        library: id.clone(),
        key,
    };
    Ok(found.map(|(key, name)| (local(key), name)).collect())
}

/// A person claimed it, so no source takes it away. Whether it was gone from
/// its source comes back, for [`disown`], or `None` when it was theirs already.
pub(crate) fn own(db: &Connection, item: &str) -> Result<Option<bool>> {
    db.query_row("DELETE FROM source_items WHERE item=?1 RETURNING gone", [item], |row| {
        row.get(0)
    })
    .optional()
    .map_err(unavailable)
}

/// It belongs to its source again, as before [`own`].
pub(crate) fn disown(db: &Connection, item: &str, gone: bool) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO source_items VALUES (?1, ?2)",
        params![item, gone],
    )
    .map_err(unavailable)?;
    Ok(())
}

pub(crate) fn committed(db: &Connection, id: &LibraryId) -> Result<Snapshot> {
    let tx = db.unchecked_transaction().map_err(unavailable)?;
    snapshot(&tx, read_objects(&tx, id)?)
}

/// What the saved records answer when `source` is chosen and can't be read.
pub(crate) fn unread(db: &Connection, id: &LibraryId, source: Option<&str>, offer: Offer) -> Result<Snapshot> {
    let tx = db.unchecked_transaction().map_err(unavailable)?;
    let objects = read_objects(&tx, id)?;
    offered(Review::beside(&tx, source, &objects)?, objects, offer)
}

pub(crate) fn snapshot(db: &Connection, objects: Vec<LibraryObject>) -> Result<Snapshot> {
    offered(Review::collect(db, &objects)?, objects, Offer::Library)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    /// What the picker, the Library window, commands and AI apps show. What is
    /// away answers only to its ID, for a citation being built.
    Library,
    /// What is away answers to its key too, for the citations a document has.
    Document,
}

pub(crate) fn offered(review: Review, mut objects: Vec<LibraryObject>, offer: Offer) -> Result<Snapshot> {
    let mut aliases: BTreeMap<&ItemRef, BTreeSet<String>> = BTreeMap::new();
    let mut disputed = BTreeSet::new();
    for issue in &review.conflicts {
        if let Conflict::Key { key, .. } = issue {
            disputed.insert(key);
        }
    }
    for record in objects.iter().filter_map(LibraryObject::as_record) {
        if let Some(target) = review.redirects.get(&record.id) {
            aliases
                .entry(target)
                .or_default()
                .extend(record.lookup_keys().map(str::to_owned));
            let named = review.here.get(&record.id).filter(|name| !name.is_empty());
            aliases.entry(target).or_default().extend(named.cloned());
        }
    }
    objects.retain(|o| {
        let id = o.id();
        !review.blocked.contains(id) && !review.trashed.contains(id) && !review.redirects.contains_key(id)
    });
    review.follow(&mut objects);
    for object in &mut objects {
        if let LibraryObject::Record(r) = object {
            for key in aliases.remove(&r.id).unwrap_or_default() {
                if !r.answers_to(&key) {
                    r.aliases.push(key);
                }
            }
            r.aliases.sort_unstable();
            let id = &r.id;
            let theirs = |key: &str| {
                let key = key.to_ascii_lowercase();
                !disputed.contains(&key) && review.owners.get(&key).is_none_or(|owner| owner == id)
            };
            r.citation_keys.retain(|key| theirs(&key.value));
            r.aliases.retain(|key| theirs(key));
        }
    }
    let mut away = Vec::new();
    if offer == Offer::Library {
        (away, objects) = objects.into_iter().partition(|object| {
            let parent = match object {
                LibraryObject::Attachment(file) => file.parent.as_ref(),
                LibraryObject::Note(note) => note.parent.as_ref(),
                _ => None,
            };
            review.away.contains(parent.unwrap_or(object.id()))
        });
    }
    Ok(Snapshot::new(objects)
        .map_err(unavailable)?
        .with_away(away)
        .map_err(unavailable)?
        .with_redirects(review.redirects))
}

fn inspect(db: &Connection, id: &LibraryId) -> Result<Review> {
    review_objects(db, id, &read_objects(db, id)?)
}

pub(crate) fn review_objects(db: &Connection, id: &LibraryId, objects: &[LibraryObject]) -> Result<Review> {
    let mut review = Review::collect(db, objects)?;
    let mut stmt = db.prepare("SELECT id,history FROM objects").map_err(unavailable)?;
    let mut rows = stmt.query([]).map_err(unavailable)?;
    while let Some(row) = rows.next().map_err(unavailable)? {
        let key = row.get(0).map_err(unavailable)?;
        let digest = Fingerprint::of_bytes(row.get_ref(1).map_err(unavailable)?.as_blob().map_err(unavailable)?);
        review.revisions.insert(
            ItemRef {
                library: id.clone(),
                key,
            },
            digest,
        );
    }
    Ok(review)
}

pub(crate) fn review(db: &Connection, id: &LibraryId) -> Result<Review> {
    inspect(db, id)
}

/// A key that cites `now`, and cited another work, `before`: one in a source
/// that is not connected, or one of the person's own that the connected source
/// took it from. A document that has it may name the wrong one.
pub(crate) struct ReusedKey {
    pub key: String,
    pub now: Record,
    pub before: Record,
}

pub(crate) fn reused_keys(db: &Connection, id: &LibraryId) -> Result<Vec<ReusedKey>> {
    let tx = db.unchecked_transaction().map_err(unavailable)?;
    let objects = read_objects(&tx, id)?;
    let review = Review::collect(&tx, &objects)?;
    let records: BTreeMap<_, _> = objects
        .iter()
        .filter_map(LibraryObject::as_record)
        .map(|record| (&record.id, record))
        .collect();
    let connected = review.connected();
    let mut found = Vec::new();
    for before in records.values().filter(|r| !review.set_aside(&r.id)) {
        let away = review.away.contains(&before.id);
        let lost = |owner: &ItemRef| connected.contains(owner) && !connected.contains(&before.id);
        for key in before.lookup_keys() {
            let owner = review.owners.get(&key.to_ascii_lowercase());
            if let Some(now) = owner
                .filter(|id| !review.away.contains(*id) && (away || lost(id)))
                .and_then(|id| records.get(id))
                && (!crate::write::same_work(now, before)
                    || Description::of(&now.csl).contradicts(&Description::of(&before.csl)))
            {
                found.push(ReusedKey {
                    key: key.to_owned(),
                    now: (*now).clone(),
                    before: (*before).clone(),
                });
            }
        }
    }
    Ok(found)
}

pub(crate) fn histories(db: &Connection) -> Result<Vec<History>> {
    let mut stmt = db
        .prepare("SELECT history FROM objects ORDER BY id")
        .map_err(unavailable)?;
    let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0)).map_err(unavailable)?;
    rows.map(|row| serde_json::from_slice(&row.map_err(unavailable)?).map_err(unavailable))
        .collect()
}

pub(crate) fn replay_in(db: &Connection, library: &LibraryId, other: &History) -> Result<()> {
    if other.item.library != *library {
        return Err(ErrorCode::BadInput.into());
    }
    if let Some(mut ours) = load(db, &other.item)? {
        ours.join(other)?;
        persist(db, &ours)
    } else {
        persist(db, other)
    }
}

pub enum Decision {
    Choose { field: String, value: Value },
    Trash(bool),
    Redirect(Option<ItemRef>),
    Relate { other: ItemRef, related: bool },
    ReleaseKey { key: String, replacement: Option<String> },
}

pub(crate) fn decide_in(tx: &Connection, before: &Review, item: &ItemRef, decision: Decision) -> Result<()> {
    let mut history = load(tx, item)?.ok_or(ErrorCode::NotFound)?;
    let values = history.values()?;
    let object = history.object(&values)?;
    let mut patch = Fields::new();
    match decision {
        Decision::Choose { field, value } => {
            if !values
                .get(&field)
                .is_some_and(|v| conflict(v) && v.values().any(|c| *c == value))
            {
                return Err(ErrorCode::BadInput.into());
            }
            patch.insert(field, value);
        }
        Decision::Trash(trash) => {
            patch.insert("live".into(), json!(!trash));
        }
        Decision::Redirect(None) => {
            patch.insert("redirect".into(), Value::Null);
        }
        Decision::Redirect(Some(ref other)) | Decision::Relate { ref other, .. } => {
            if object.as_record().is_none()
                || item == other
                || before.resolve(other) != Some(other)
                || load(tx, other)?.is_none_or(|h| h.kind != "record")
            {
                return Err(ErrorCode::BadInput.into());
            }
            if let Decision::Relate { related, .. } = decision {
                if before.resolve(item) != Some(item) {
                    return Err(stale());
                }
                patch.insert(
                    format!("version/{}", other.key),
                    if related { json!(true) } else { Value::Null },
                );
            } else {
                patch.insert("redirect".into(), json!(other));
            }
        }
        Decision::ReleaseKey { key, replacement } => {
            let record = object.as_record().ok_or(ErrorCode::BadInput)?;
            if !before
                .conflicts
                .iter()
                .any(|issue| matches!(issue,Conflict::Key{key:k,..} if k.eq_ignore_ascii_case(&key)))
                || !record.lookup_keys().any(|k| k.eq_ignore_ascii_case(&key))
            {
                return Err(ErrorCode::BadInput.into());
            }
            for alias in &record.aliases {
                if alias.eq_ignore_ascii_case(&key) {
                    patch.insert(format!("aliases/{alias}"), Value::Null);
                }
            }
            if record.citation_keys[0].value.eq_ignore_ascii_case(&key) {
                let value = replacement
                    .filter(|k| usable_citation_key(k) && !k.eq_ignore_ascii_case(&key))
                    .ok_or(ErrorCode::BadInput)?;
                patch.insert(
                    "citation_keys".into(),
                    json!([CitationKey {
                        value,
                        source: CitationKeySource::Ibis
                    }]),
                );
            }
        }
    }
    if (conflict(&values["live"]) || selected(&values["live"]) == false) && !patch.contains_key("live") {
        return Err(stale());
    }
    history.change(&values, patch)?;
    persist(tx, &history)?;
    Ok(())
}

impl LocalLibrary {
    pub fn review(&self) -> Result<Review> {
        let db = self.db.unchecked_transaction().map_err(unavailable)?;
        inspect(&db, &self.id)
    }

    pub fn histories(&self) -> Result<Vec<History>> {
        histories(&self.db)
    }

    pub fn replay(&mut self, histories: &[History]) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        for other in histories {
            replay_in(&tx, &self.id, other)?;
        }
        let view = snapshot(&tx, read_objects(&tx, &self.id)?)?;
        commit(tx)?;
        self.publish(view)
    }

    /// The chosen value observes all reviewed revisions. A different
    /// contender arriving before commit requires another review.
    pub fn decide(&mut self, before: &Review, item: &ItemRef, decision: Decision) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        if &inspect(&tx, &self.id)? != before || !before.revisions.contains_key(item) {
            return Err(stale());
        }
        decide_in(&tx, before, item, decision)?;
        let view = snapshot(&tx, read_objects(&tx, &self.id)?)?;
        commit(tx)?;
        self.publish(view)
    }
}

/// The replacement is a proposal. The original citation and any annotation
/// still refer to the cited edition until a document owner accepts a change.
#[derive(Debug)]
pub struct Replacement {
    pub cited: Record,
    pub proposed: Record,
    pub original: CitationItem,
    pub replacement: CitationItem,
}

impl LocalLibrary {
    pub fn preview_replacement(&self, citation: &CitationItem, target: &ItemRef) -> Result<Replacement> {
        let db = self.db.unchecked_transaction().map_err(unavailable)?;
        let objects = read_objects(&db, &self.id)?;
        let review = Review::collect(&db, &objects)?;
        if !review.versions.contains(&(citation.item.clone(), target.clone()))
            && !review.versions.contains(&(target.clone(), citation.item.clone()))
        {
            return Err(ErrorCode::BadInput.into());
        }
        let view = snapshot(&db, objects)?;
        let from = view.get(&citation.item).ok_or(ErrorCode::NotFound)?;
        let to = view.get(target).ok_or(ErrorCode::NotFound)?;
        if citation
            .expected_cite
            .as_ref()
            .is_some_and(|fp| fp != &from.fingerprints.cite)
        {
            return Err(stale());
        }
        let record = |o: &SnapshotObject| {
            o.object
                .as_record()
                .filter(|r| matches!(r.citation_key(), Ok(Some(_))))
                .cloned()
                .ok_or(ErrorCode::BadInput)
        };
        let mut replacement = citation.clone();
        replacement.item = target.clone();
        replacement.expected_cite = Some(to.fingerprints.cite.clone());
        // Never attach an old page's mark to different bytes.
        replacement.annotation = None;
        replacement.expected_annotation_cite = None;
        Ok(Replacement {
            cited: record(from)?,
            proposed: record(to)?,
            original: citation.clone(),
            replacement,
        })
    }
}

/// The observation stored with a source link is local to this device. Exclude
/// the provider key so a rename can still match an unchanged import.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Base {
    csl: ibis_core::contract::Csl,
    warnings: Vec<ibis_core::contract::CitationWarningCode>,
    identifiers: Vec<ibis_core::identifier::Identifier>,
    added_at: Option<String>,
}

impl Base {
    pub(crate) fn doi(&self) -> Option<String> {
        ibis_core::identifier::csl_doi(&self.csl)
    }

    pub(crate) fn of(record: &Record) -> Self {
        let mut csl = record.csl.clone();
        for field in ["id", "citation-key", "file"] {
            csl.remove(field);
        }
        Self {
            csl,
            warnings: record.warnings.clone(),
            identifiers: record.identifiers.clone(),
            added_at: record.added_at.clone(),
        }
    }

    /// Whether a saved reference says exactly this. When it was added is no fact
    /// about the work.
    pub(crate) fn is(&self, record: &Record) -> bool {
        let saved = Self::of(record);
        self.csl == saved.csl && self.identifiers == saved.identifiers && self.warnings == saved.warnings
    }

    pub(crate) fn title(&self) -> Option<String> {
        self.csl.get("title")?.as_str().map(str::to_lowercase)
    }

    /// Whether both give the same title or the same DOI.
    pub(crate) fn agrees(&self, other: &Self) -> bool {
        let title = |base: &Self| base.title().map(|title| ibis_core::same_paper::words(&title));
        let doi = |base: &Self| base.doi().map(|doi| doi.to_lowercase());
        title(self).is_some_and(|words| !words.is_empty() && Some(words) == title(other))
            || self.doi().is_some() && doi(self) == doi(other)
    }

    pub(crate) fn into_csl(self) -> ibis_core::contract::Csl {
        self.csl
    }

    /// Take up what the source changed since `base`. A field the person
    /// corrected in Ibis stays theirs.
    pub(crate) fn apply(self, record: &mut Record, base: &Self) {
        fn merge<T: PartialEq>(local: &mut T, base: &T, incoming: T) {
            if local == base {
                *local = incoming;
            }
        }
        merge(&mut record.warnings, &base.warnings, self.warnings);
        merge(&mut record.identifiers, &base.identifiers, self.identifiers);
        // A second export can omit the original provider's import date.
        if self.added_at.is_some() {
            merge(&mut record.added_at, &base.added_at, self.added_at);
        }
        for key in base.csl.keys().chain(self.csl.keys()) {
            if record.csl.get(key) != base.csl.get(key) {
                continue;
            }
            if let Some(value) = self.csl.get(key) {
                record.csl.insert(key.clone(), value.clone());
            } else {
                record.csl.remove(key);
            }
        }
    }
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;

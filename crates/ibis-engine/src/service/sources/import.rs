//! Only accepted observations enter the private store. A source's opaque
//! library ID already scopes its external keys to the adapter and library.
//! Links and import bases are device data, never fields in a saved record.
use super::*;
use crate::library::{
    identity::random_id,
    merge::{self, Base, Offer, entry_name},
    store::{LocalLibrary, commit, read_objects, unavailable},
};
use ibis_core::identifier::record_doi;
use ibis_core::same_paper::Description;
use rusqlite::{TransactionBehavior, params};
use std::collections::HashMap;

/// SQLite's data_version is local to a connection. Keep one read-only
/// observer across reads so even two commits in one clock tick invalidate
/// the page, picker and document/command snapshots. Sample before reading,
/// and only remember a generation after a successful publication.
#[derive(Default)]
pub(crate) struct LibraryWatch {
    reader: Option<(PathBuf, rusqlite::Connection, i64)>,
    generation: u64,
}

impl LibraryWatch {
    pub(crate) fn current(&mut self, root: &Path) -> Result<Option<u64>, EngineError> {
        if self.reader.as_ref().is_none_or(|(path, ..)| path != root) {
            let Some(db) = LocalLibrary::existing(root)? else {
                self.reader = None;
                return Ok(None);
            };
            self.reader = Some((root.to_owned(), db, -1));
        }
        let (_, db, last) = self.reader.as_mut().ok_or(ErrorCode::Internal)?;
        let version = db
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .map_err(unavailable)?;
        if version != *last {
            self.generation += 1;
            *last = version;
        }
        Ok(Some(self.generation))
    }
}

/// Which identities and authority the reader needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LibraryView {
    App,
    /// Import Files. What it brings in is the person's own, whatever is connected.
    Import,
    Document,
    /// Read-only picker with local IDs for exact links and provider IDs
    /// for everything else. Opening a loose PDF never imports a library.
    Reader,
    Command,
    Granted,
    Explicit,
}

impl LibraryView {
    pub(crate) fn app(explicit: bool) -> Self {
        if explicit { Self::Explicit } else { Self::App }
    }

    pub fn command(granted: bool) -> Self {
        if granted { Self::Granted } else { Self::Command }
    }

    fn read_only(self) -> bool {
        matches!(self, Self::Command | Self::Granted | Self::Reader)
    }
}

/// One entry as its source gives it now.
struct Entry<'a> {
    observed: &'a Record,
    incoming: Base,
    encoded: String,
    digest: String,
    doi: Option<String>,
    /// All its fields, as `LoadedLibrary::entries` has them.
    said: Option<&'a Fingerprint>,
}

/// How an entry is recognized as a reference Ibis already has, surest first.
/// Every entry tries one way before any tries the next, and a reference is
/// recognized once, so a guess never takes what a surer entry holds.
#[derive(Clone, Copy)]
enum Recognized {
    /// The same key and contents as last time.
    Unchanged,
    /// The same contents under another key in this source.
    Renamed,
    /// The same key.
    Linked,
    /// The same item of a Zotero library that has another ID now: a second
    /// profile, a moved data folder and zotero.org each give it one. Zotero
    /// makes its item keys at random, so one names the same item in each. Its
    /// title or DOI must still be the one last read, or it is a new reference.
    Rehomed,
    /// The same key and contents in a file that has moved.
    Moved,
    /// The person's own reference was added from an entry that said the same in
    /// every field, nothing was changed in Ibis since, and it answers to this key.
    Same,
    /// The same, under another key.
    Alike,
    /// Two files can cite one work by two keys, so a reference from another
    /// file is only this one if it goes by the same key there.
    Doi,
}

/// The key now names another work: neither its DOI nor its title is the same.
/// A citation must not follow the key to it.
fn replaced(base: &Base, record: &Record, entry: &Entry) -> bool {
    let new = entry.incoming.doi();
    let changed = |old: Option<String>| {
        old.zip(new.as_ref())
            .is_some_and(|(old, new)| !old.eq_ignore_ascii_case(new))
    };
    changed(base.doi()) && changed(doi(record)) && base.title() != entry.incoming.title()
}

/// The name the library remembers a chosen source by.
fn connected(source: &crate::settings::LibrarySetting) -> String {
    match source {
        crate::settings::LibrarySetting::Bibtex(path) => ibis_sources::named_library_id(path).as_str().to_owned(),
        _ => merge::ZOTERO.to_owned(),
    }
}

fn doi(record: &Record) -> Option<String> {
    record_doi(record).map(|value| value.to_ascii_lowercase())
}

impl LocalLibrary {
    /// A repeated or moved import is a refresh. Detaching stops observation
    /// and leaves both the record and the evidence needed to recognize it.
    pub fn import(&mut self, source: &LoadedLibrary, cancel: &Cancellation) -> Result<(), EngineError> {
        self.ingest(source, LibraryView::Import, cancel)?;
        self.publish(merge::committed(&self.db, &self.id)?)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn connected(&mut self, source: &LoadedLibrary) -> Result<Snapshot, EngineError> {
        Ok(self
            .ingest(source, LibraryView::App, &Cancellation::default())?
            .snapshot)
    }

    fn ingest(
        &mut self,
        source: &LoadedLibrary,
        view: LibraryView,
        cancel: &Cancellation,
    ) -> Result<Imported, EngineError> {
        cancel.check()?;
        let file = (!matches!(source.kind, LibraryKind::Zotero | LibraryKind::ZoteroWeb)).then_some(&source.library);
        // An entry that cannot be read now is still in the file, so what it
        // last said answers for it. One past the reader's limit may be there.
        let unread = |external: &str| {
            let name = entry_name(external);
            source.cut_short || source.damaged_keys.contains_key(name) || source.duplicate_keys.contains_key(name)
        };
        self.apply(&source.snapshot, file, view, unread, &source.entries, cancel)
    }

    /// Only the app commits an observation. Read-only views include unimported rows.
    fn apply(
        &mut self,
        source: &Snapshot,
        file: Option<&LibraryId>,
        view: LibraryView,
        unread: impl Fn(&str) -> bool,
        said: &HashMap<String, Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<Imported, EngineError> {
        let private = file.is_none();
        let keep = matches!(view, LibraryView::App | LibraryView::Import);
        let read_only = view.read_only();
        let behavior = if read_only {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        };
        let tx = self.db.transaction_with_behavior(behavior).map_err(unavailable)?;
        let mut objects = read_objects(&tx, &self.id)?;
        let review = merge::Review::collect(&tx, &objects)?;
        let mut ids = HashMap::new();
        let mut dois: HashMap<String, Vec<usize>> = HashMap::new();
        let mut keys = crate::write::ImportKeys::default();
        for (index, object) in objects.iter().enumerate() {
            if let Some(record) = object.as_record() {
                ids.insert(record.id.key.clone(), index);
                if let Some(doi) = doi(record) {
                    dois.entry(doi).or_default().push(index);
                }
            }
        }
        let mut links = HashMap::new();
        let mut prior = HashMap::new();
        let mut moved = HashMap::new();
        let mut bases: HashMap<usize, String> = HashMap::new();
        let mut names: HashMap<usize, HashSet<String>> = HashMap::new();
        let mut projections = HashSet::new();
        let read_now: HashSet<_> = source.objects().iter().map(|row| &row.object.id().library).collect();
        let mut elsewhere = HashMap::new();
        {
            let mut stmt = tx
                .prepare("SELECT source, external, item, base, projection IS NOT NULL FROM source_links")
                .map_err(unavailable)?;
            let mut rows = stmt.query([]).map_err(unavailable)?;
            while let Some(row) = rows.next().map_err(unavailable)? {
                let bound: String = row.get(0).map_err(unavailable)?;
                let key: String = row.get(1).map_err(unavailable)?;
                let id: String = row.get(2).map_err(unavailable)?;
                let index = *ids.get(&id).ok_or(ErrorCode::SourceUnavailable)?;
                let base: String = row.get(3).map_err(unavailable)?;
                let projection: bool = row.get(4).map_err(unavailable)?;
                if (private || view == LibraryView::Reader) && projection
                    || file.is_some_and(|scope| scope.as_str() == bound)
                {
                    bases.insert(index, base.clone());
                    let external = ItemRef {
                        library: LibraryId::new(&bound).map_err(unavailable)?,
                        key: key.clone(),
                    };
                    if private && !read_now.contains(&external.library) {
                        let entry = elsewhere.entry(key.clone()).or_insert(Some(index));
                        if *entry != Some(index) {
                            *entry = None;
                        }
                    }
                    links.insert(external, index);
                }
                // Never infer an account or profile from matching fields.
                if projection {
                    projections.insert(index);
                    continue;
                }
                // Exact previous contents can identify a renamed key in
                // this source or an unchanged entry in a relocated file.
                if private {
                    continue;
                }
                names.entry(index).or_default().insert(entry_name(&key).to_owned());
                let digest = Fingerprint::of_bytes(base.as_bytes()).as_str().to_owned();
                if file.is_none_or(|scope| scope.as_str() != bound) {
                    let previous = moved.entry((index, key.clone())).or_insert_with(|| Some(base.clone()));
                    if previous.as_ref() != Some(&base) {
                        *previous = None;
                    }
                }
                for identity in [(true, bound, digest.clone()), (false, key, digest)] {
                    let entry = prior.entry(identity).or_insert(Some(index));
                    if *entry != Some(index) {
                        *entry = None;
                    }
                }
            }
        }
        // What the entry said that each of the person's own was added from.
        let mut added: HashMap<usize, String> = HashMap::new();
        if !private {
            let mut stmt = tx.prepare("SELECT item, said FROM imported").map_err(unavailable)?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))
                .map_err(unavailable)?;
            for row in rows {
                let (item, said) = row.map_err(unavailable)?;
                added.insert(*ids.get(&item).ok_or(ErrorCode::SourceUnavailable)?, said);
            }
        }
        // A reference from another source is away, so its keys are free here.
        let borrowed: HashMap<String, bool> = tx
            .prepare("SELECT item, gone FROM source_items")
            .and_then(|mut rows| rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect())
            .map_err(unavailable)?;
        for (index, record) in objects
            .iter()
            .enumerate()
            .filter_map(|(i, o)| Some((i, o.as_record()?)))
        {
            if bases.contains_key(&index) || !borrowed.contains_key(&record.id.key) {
                keys.reserve(record);
            } else {
                keys.keep_away(record);
            }
        }
        let mut linked = HashMap::new();
        let mut entries = Vec::new();
        for row in source.objects() {
            cancel.check()?;
            let Some(observed) = row.object.as_record() else {
                continue;
            };
            if file.is_some_and(|scope| scope != &observed.id.library) {
                return Err(ErrorCode::BadInput.into());
            }
            // A grant covers this exact source link, never a match inferred
            // from a DOI or a relocated file.
            if matches!(view, LibraryView::Granted | LibraryView::Reader) && !links.contains_key(&observed.id) {
                continue;
            }
            let incoming = Base::of(observed);
            let encoded = serde_json::to_string(&incoming).map_err(unavailable)?;
            entries.push(Entry {
                observed,
                incoming,
                digest: Fingerprint::of_bytes(encoded.as_bytes()).as_str().to_owned(),
                encoded,
                doi: (!private && view != LibraryView::Reader)
                    .then(|| doi(observed))
                    .flatten(),
                said: said.get(&observed.id.key),
            });
        }
        // The one that an entry can be. A merged one stays merged. One in the
        // Trash is not in its way.
        let mut own: HashMap<&str, Option<usize>> = HashMap::new();
        for (&index, said) in &added {
            let id = objects[index].id();
            if !review.set_aside(id) || review.redirects.contains_key(id) {
                own.entry(said).and_modify(|one| *one = None).or_insert(Some(index));
            }
        }
        let mut saying: HashMap<&str, usize> = HashMap::new();
        for said in entries.iter().filter_map(|entry| entry.said) {
            *saying.entry(said.as_str()).or_default() += 1;
        }
        let mine = |object: &LibraryObject| !private && !borrowed.contains_key(&object.id().key);
        let mine: Vec<bool> = objects.iter().map(mine).collect();
        let mut matched: Vec<Option<usize>> = vec![None; entries.len()];
        for way in [
            Recognized::Unchanged,
            Recognized::Renamed,
            Recognized::Linked,
            Recognized::Rehomed,
            Recognized::Moved,
            Recognized::Same,
            Recognized::Alike,
            Recognized::Doi,
        ] {
            cancel.check()?;
            for (entry, matched) in entries.iter().zip(&mut matched).filter(|(_, index)| index.is_none()) {
                let id = &entry.observed.id;
                let direct = links.get(id).copied();
                let known = |same_source: bool, name: &str| {
                    let contents = (same_source, name.to_owned(), entry.digest.clone());
                    prior.get(&contents).copied().flatten()
                };
                let found = match way {
                    Recognized::Unchanged => direct.filter(|index| bases.get(index) == Some(&entry.encoded)),
                    Recognized::Renamed => known(true, id.library.as_str()),
                    Recognized::Linked => match direct {
                        Some(index) if !private => {
                            let base = serde_json::from_str(&bases[&index]).map_err(unavailable)?;
                            let record = objects[index].as_record().ok_or(ErrorCode::SourceUnavailable)?;
                            (!replaced(&base, record, entry)).then_some(index)
                        }
                        direct => direct,
                    },
                    Recognized::Rehomed => match elsewhere.get(&id.key).copied().flatten() {
                        Some(index) => {
                            let base = serde_json::from_str(&bases[&index]).map_err(unavailable)?;
                            entry.incoming.agrees(&base).then_some(index)
                        }
                        None => None,
                    },
                    Recognized::Moved => known(false, &id.key),
                    Recognized::Same | Recognized::Alike => entry
                        .said
                        .filter(|said| matches!(way, Recognized::Same) || saying[said.as_str()] == 1)
                        .and_then(|said| own.get(said.as_str()).copied().flatten())
                        .filter(|index| {
                            objects[*index].as_record().is_some_and(|record| {
                                entry.incoming.is(record)
                                    && (matches!(way, Recognized::Alike) || record.answers_to(entry_name(&id.key)))
                            })
                        }),
                    Recognized::Doi => {
                        let mut owners: Vec<_> = entry.doi.iter().filter_map(|doi| dois.get(doi)).flatten().collect();
                        owners.retain(|index| {
                            !linked.contains_key(*index)
                                && !projections.contains(*index)
                                && (bases.contains_key(*index)
                                    || !borrowed.contains_key(&objects[**index].id().key)
                                    || names
                                        .get(*index)
                                        .is_some_and(|names| names.contains(entry_name(&id.key))))
                                && !review.set_aside(objects[**index].id())
                                // A book and its chapters can share a DOI. A
                                // file that named it before may correct it.
                                && (names.contains_key(*index)
                                    || objects[**index].as_record().is_some_and(|record| {
                                        !Description::of(&record.csl).contradicts(&Description::of(&entry.observed.csl))
                                    }))
                        });
                        if owners.len() > 1 {
                            owners.retain(|index| !review.away.contains(objects[**index].id()));
                        }
                        (owners.len() == 1).then(|| *owners[0])
                    }
                };
                // A person's own reference is the entry only while that says what
                // it said when it was added. Where Ibis never knew that, or has
                // lost it, the entry must show that it is the same work.
                // A merged one is the entry only while that says the very same.
                let still = |index: usize| {
                    let merged = !private && review.redirects.contains_key(objects[index].id());
                    if !mine[index] && !merged {
                        return true;
                    }
                    if let Some(before) = added.get(&index) {
                        return entry.said.is_some_and(|said| said.as_str() == before);
                    }
                    let exact = bases.get(&index) == Some(&entry.encoded)
                        || matches!(way, Recognized::Renamed | Recognized::Moved);
                    exact
                        || !merged
                            && objects[index].as_record().is_some_and(|record| {
                                entry.incoming.is(record)
                                    || doi(record).is_some_and(|own| Some(own) == doi(entry.observed))
                                        && !Description::of(&record.csl)
                                            .contradicts(&Description::of(&entry.observed.csl))
                            })
                };
                if let Some(index) = found.filter(|index| !linked.contains_key(index) && still(*index)) {
                    linked.insert(index, id.clone());
                    *matched = Some(index);
                }
            }
        }
        let unnamed: HashSet<String> = HashSet::new();
        let mut fresh = Vec::new();
        for (entry, matched) in entries.into_iter().zip(matched) {
            cancel.check()?;
            let Entry {
                observed,
                incoming,
                encoded,
                ..
            } = entry;
            let mut unchanged = false;
            let mut record = if let Some(index) = matched {
                let mut record = objects[index].as_record().ok_or(ErrorCode::SourceUnavailable)?.clone();
                let base = bases.remove(&index);
                let same = links.get(&observed.id) == Some(&index);
                // In the Trash, merged or waiting for a choice. Its news is
                // taken up once that is undone. What a merged one goes by in
                // the file finds the one that was kept.
                if review.set_aside(&record.id) {
                    if !private && !read_only && !same && review.redirects.contains_key(&record.id) {
                        fresh.push((&observed.id, record.id.key, base.unwrap_or(encoded), None));
                    }
                    continue;
                }
                unchanged = !private && same && base.as_ref() == Some(&encoded);
                if !mine[index]
                    && let Some(base) = base.or_else(|| moved.remove(&(index, observed.id.key.clone())).flatten())
                {
                    incoming.apply(&mut record, &serde_json::from_str(&base).map_err(unavailable)?);
                }
                record
            } else if read_only {
                continue;
            } else {
                let mut record = observed.clone();
                record.id = ItemRef {
                    library: self.id.clone(),
                    key: random_id()?,
                };
                record.csl = incoming.into_csl();
                record.citation_keys.clear();
                record.aliases.clear();
                record
            };
            if private {
                keys.assign_shared(&mut record, observed)?;
            } else {
                // The person's own goes by the key it has.
                let named = |index| names.get(&index).filter(|_| !mine[index]);
                keys.assign(
                    &mut record,
                    observed,
                    matched.map(|index| named(index).unwrap_or(&unnamed)),
                )?;
            }
            let index = matched.unwrap_or(objects.len());
            if read_only {
                objects[index] = LibraryObject::Record(record);
                continue;
            }
            let id = record.id.key.clone();
            let object = LibraryObject::Record(record);
            let mut projection = None;
            if objects.get(index) != Some(&object) {
                let stored = if private {
                    // Persist only the random identity and assigned key as
                    // Ibis data. Everything supplied by Zotero is device-only.
                    projection = Some(serde_json::to_string(&object).map_err(unavailable)?);
                    Some(crate::library::store::link_data(&object)?)
                } else {
                    None
                };
                merge::save(&tx, stored.as_ref().unwrap_or(&object))?;
                if matched.is_some() {
                    objects[index] = object;
                } else {
                    if view == LibraryView::App {
                        tx.execute("INSERT INTO source_items VALUES (?1, 0)", [&id])
                            .map_err(unavailable)?;
                    }
                    linked.insert(index, observed.id.clone());
                    objects.push(object);
                }
            } else if private {
                if links.get(&observed.id) == Some(&index) {
                    continue;
                }
                projection = Some(serde_json::to_string(&object).map_err(unavailable)?);
            }
            if unchanged {
                continue;
            }
            fresh.push((&observed.id, id, encoded, projection));
        }
        // Two entries can trade keys, so every old link goes before a new one.
        // A reference that lost its key to another keeps a link under its own
        // ID with what its entry last said, and is known again by that.
        for (external, item, ..) in &fresh {
            tx.execute(
                "UPDATE source_links SET external=item WHERE source=?1 AND external=?2 AND item<>?3",
                params![external.library.as_str(), external.key, item],
            )
            .and(tx.execute(
                "DELETE FROM source_links WHERE item=?2 AND (source=?1 OR ?3 AND projection IS NOT NULL)",
                params![external.library.as_str(), item, private],
            ))
            .map_err(unavailable)?;
        }
        for (external, item, base, projection) in &fresh {
            tx.execute(
                "INSERT INTO source_links(source, external, item, base, projection) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![external.library.as_str(), external.key, item, base, projection],
            )
            .map_err(unavailable)?;
        }
        // The Reader can mark a PDF before Ibis has a reference for its entry.
        if !fresh.is_empty() {
            tx.execute(
                "UPDATE highlights SET library=?1, item=source_links.item FROM source_links
                 WHERE source=library AND external=highlights.item",
                [self.id.as_str()],
            )
            .map_err(unavailable)?;
        }
        let refs: HashMap<_, _> = linked
            .into_iter()
            .map(|(i, external)| (objects[i].id().clone(), external))
            .collect();
        let review = if view == LibraryView::Import {
            for id in refs.keys() {
                merge::own(&tx, &id.key)?;
            }
            merge::Review::collect(&tx, &objects)?
        } else {
            // Only the app remembers what left, so a command works it out again
            // from this read. An unread entry stands as it did.
            let held: HashSet<_> = links
                .iter()
                .filter(|(external, _)| unread(&external.key))
                .map(|(_, &index)| objects[index].id().key.as_str())
                .collect();
            let lost: HashSet<_> = bases.keys().map(|&index| objects[index].id().key.as_str()).collect();
            // One of the person's own is no longer in the file once its entry is
            // gone. If that said something else, it is not from there at all.
            if keep && !private {
                for (external, &index) in &links {
                    let id = objects[index].id();
                    if !refs.contains_key(id) && !borrowed.contains_key(&id.key) && !unread(&external.key) {
                        tx.execute(
                            "UPDATE source_links SET external=item WHERE source=?1 AND item=?2",
                            params![external.library.as_str(), id.key],
                        )
                        .map_err(unavailable)?;
                    }
                }
                tx.execute(
                    "DELETE FROM source_links WHERE external=item AND item IN (SELECT item FROM imported)",
                    [],
                )
                .map_err(unavailable)?;
            }
            let mut away = BTreeSet::new();
            for (item, before) in borrowed {
                let id = ItemRef {
                    library: self.id.clone(),
                    key: item,
                };
                let key = id.key.as_str();
                let (here, held) = (refs.contains_key(&id), held.contains(key));
                let gone = !here && (before || lost.contains(key) && !held);
                if keep && gone != before {
                    tx.execute("UPDATE source_items SET gone=?2 WHERE item=?1", params![key, gone])
                        .map_err(unavailable)?;
                }
                if gone || !here && !held {
                    away.insert(id);
                }
            }
            if keep {
                merge::connect(&tx, Some(file.map_or(merge::ZOTERO, LibraryId::as_str)))?;
            }
            // Again, because a saved entry changes who answers to a key.
            let here = refs.iter().map(|(id, external)| {
                let name = if private { "" } else { entry_name(&external.key) };
                (id.clone(), name.to_owned())
            });
            merge::Review::reviewed(&tx, &objects, away, here.collect())?
        };
        let mut command = CommandView::default();
        let mut snapshot = merge::offered(
            review,
            objects,
            if view == LibraryView::Document {
                Offer::Document
            } else {
                Offer::Library
            },
        )?;
        if view == LibraryView::Reader {
            // Keep reviewed local redirects and the exact provider mapping.
            let active: HashSet<_> = refs.values().collect();
            let rows = source
                .objects()
                .iter()
                .filter(|row| !active.contains(row.object.id()))
                .map(|row| row.object.clone())
                .collect();
            snapshot = snapshot
                .merged(&Snapshot::new(rows).map_err(unavailable)?, |_| true)
                .map_err(unavailable)?;
        } else if read_only {
            snapshot = command.project(source, &snapshot, &refs, view)?;
        }
        cancel.check()?;
        if keep {
            commit(tx)?;
        }
        Ok(Imported {
            snapshot,
            refs,
            command,
        })
    }
}

fn provider(state: &State) -> Result<Snapshot, EngineError> {
    state
        .index
        .snapshot()
        .merged_many(&[], |id| {
            state
                .libraries
                .get(id)
                .is_some_and(|info| matches!(info.kind, LibraryKind::Zotero | LibraryKind::ZoteroWeb))
        })
        .map_err(unavailable)
}

/// Moves when another connection saves, never for this one's own saves.
fn others(library: &LocalLibrary) -> Result<i64, EngineError> {
    library
        .db
        .query_row("PRAGMA data_version", [], |row| row.get(0))
        .map_err(unavailable)
}

pub(super) struct Observation {
    index: Weak<SnapshotIndex>,
    stamp: (Option<u64>, LibraryView, bool),
    command: CommandView,
}

struct Imported {
    snapshot: Snapshot,
    refs: HashMap<ItemRef, ItemRef>,
    command: CommandView,
}

/// A command exposes source IDs with local edits. Keep the proof for each
/// changed parent with the view, independently of other files opened later.
/// The original lives only as long as the source read that supplied it.
#[derive(Default)]
struct CommandView {
    originals: HashMap<String, Weak<SnapshotObject>>,
}

impl CommandView {
    fn project(
        &mut self,
        source: &Snapshot,
        local: &Snapshot,
        refs: &HashMap<ItemRef, ItemRef>,
        view: LibraryView,
    ) -> Result<Snapshot, EngineError> {
        let active: HashSet<_> = refs.values().collect();
        let mut rows: Vec<_> = source
            .objects()
            .iter()
            .filter(|row| !active.contains(row.object.id()))
            .map(|row| row.object.clone())
            .collect();
        // A key finds the chosen library's own entry, also before the app has
        // read it, as [`merge::Review`] decides afterwards.
        let stated: HashSet<_> = rows
            .iter()
            .filter_map(LibraryObject::as_record)
            .flat_map(|record| &record.citation_keys)
            .map(|key| key.value.to_ascii_lowercase())
            .collect();
        for row in local.objects() {
            let entry = refs.get(row.object.id());
            let ours = entry.is_none();
            if view == LibraryView::Granted && ours {
                continue;
            }
            let mut object = translate(row.object.clone(), |id| Some(refs.get(id).unwrap_or(id).clone()));
            // Also one from the file, by a key that this gives to another entry
            // now. In Zotero two items can share one.
            let name = entry.map(|entry| entry.key.strip_prefix("record:"));
            if let LibraryObject::Record(record) = &mut object
                && name != Some(None)
            {
                let free = |key: &str| name == Some(Some(key)) || !stated.contains(&key.to_ascii_lowercase());
                record.citation_keys.retain(|key| free(&key.value));
                record.aliases.retain(|key| free(key));
            }
            rows.push(object);
        }
        let snapshot = Snapshot::new(rows).map_err(unavailable)?;
        for original in source.objects() {
            let id = original.object.id();
            if active.contains(id)
                && let Some(shown) = snapshot.get(id)
                && shown.fingerprints.full != original.fingerprints.full
            {
                self.originals
                    .insert(shown.fingerprints.full.as_str().to_owned(), Arc::downgrade(original));
            }
        }
        Ok(snapshot)
    }
}

/// A picker may observe one file. Only that live binding may resolve its
/// original entries and attachments. Detached items carry no file authority.
pub(super) struct Binding {
    settings: PathBuf,
    pub(super) refs: HashMap<ItemRef, ItemRef>,
}

impl Binding {
    pub(super) fn project(
        &mut self,
        state: &State,
        file: &LoadedLibrary,
        path: &Path,
        cancel: &Cancellation,
    ) -> Result<State, EngineError> {
        let saved = crate::settings::load(&self.settings);
        let choice = saved.cites().map_err(crate::settings::SettingsError::code)?;
        if !choice.portable.search_library()
            || !matches!(&choice.portable.library,
            Some(crate::settings::LibrarySetting::Bibtex(selected)) if selected == path || selected.join(ibis_sources::folder::LIBRARY_FILE) == path)
        {
            return Err(ErrorCode::Cancelled.into());
        }
        let mut local = LocalLibrary::connect(&crate::settings::library_root(&self.settings)?)?;
        let Imported { snapshot, refs, .. } = local.ingest(file, LibraryView::App, cancel)?;
        let saved = LoadedLibrary::new(local.id, LibraryKind::Snapshot, SourceCapability::SNAPSHOT, snapshot);
        let children = children(&file.snapshot, &refs);
        let children = Snapshot::new(children).map_err(unavailable)?;
        let mut source = info(file);
        source.watch_warning = state.libraries.get(&file.library).and_then(|old| old.watch_warning);
        let mut next = State::replacement(
            state,
            vec![(source, &children), (info(&saved), &saved.snapshot)],
            |_| false,
        )?;
        next.bind_desktop_refs(&refs);
        self.refs = refs;
        Ok(next)
    }
}

fn children(source: &Snapshot, refs: &HashMap<ItemRef, ItemRef>) -> Vec<LibraryObject> {
    let parents: HashMap<_, _> = refs.iter().map(|(id, external)| (external, id)).collect();
    source
        .objects()
        .iter()
        .filter(|row| row.object.as_record().is_none())
        .map(|row| translate(row.object.clone(), |id| parents.get(id).copied().cloned()))
        .collect()
}

// Every edge to a record follows the same translation as the record itself,
// whether a picker shows source children or a command shows local ones.
fn translate(mut object: LibraryObject, target: impl Fn(&ItemRef) -> Option<ItemRef>) -> LibraryObject {
    match &mut object {
        LibraryObject::Record(r) => {
            if let Some(id) = target(&r.id) {
                r.id = id;
            }
        }
        LibraryObject::Attachment(a) => a.parent = a.parent.as_ref().and_then(target),
        LibraryObject::Note(n) => n.parent = n.parent.as_ref().and_then(target),
        LibraryObject::Collection(c) => c.items = c.items.iter().filter_map(target).collect(),
        LibraryObject::Tag(t) => t.items = t.items.iter().filter_map(target).collect(),
        LibraryObject::Annotation(_) => {}
    }
    object
}

impl State {
    fn bind_desktop_refs(&mut self, refs: &HashMap<ItemRef, ItemRef>) {
        self.desktop_refs = Arc::new(
            refs.iter()
                .map(|(local, external)| (external.opaque_reference(), local.clone()))
                .collect(),
        );
    }

    /// Only active manager links translate between Ibis IDs and provider
    /// handles. Both directions belong to this immutable publication.
    pub(in crate::service) fn counterpart<'a>(&'a self, id: &'a ItemRef) -> &'a ItemRef {
        self.manager.get(id).unwrap_or(id)
    }
}

impl Engine {
    pub(crate) fn picker_reference(&self, query: &str) -> Option<String> {
        query.strip_prefix("id:")?;
        Some(self.state().ok()?.desktop_refs.get(query)?.opaque_reference())
    }

    /// How many keys in the open files name entries Ibis has to leave out.
    pub(crate) fn unread_entries(&self) -> usize {
        self.state().map_or(0, |state| {
            let keys = |library: &LibraryInfo| library.duplicate_keys.len() + library.damaged_keys.len();
            state.libraries.values().map(keys).sum()
        })
    }

    /// Ibis's own ID for a reference that a process without this link, such as
    /// an assistant's, names by its source's.
    pub(crate) fn linked_reference(&self, id: &ItemRef) -> ItemRef {
        self.state()
            .ok()
            .and_then(|state| state.desktop_refs.get(&id.opaque_reference()).cloned())
            .unwrap_or_else(|| id.clone())
    }

    // A document check sees provider IDs. Match only the active binding,
    // without reading the file or guessing from a citation key.
    pub(crate) fn checked_source(&self, item: &ItemRef) -> Option<ItemRef> {
        self.shared
            .sources
            .recover_lock()
            .binding
            .as_ref()
            .and_then(|binding| binding.refs.get(item).cloned())
            .or_else(|| self.state().ok()?.manager.get(item).cloned())
    }

    pub(crate) fn manager_counterpart(&self, id: &ItemRef) -> ItemRef {
        self.state()
            .ok()
            .and_then(|state| state.manager.get(id).cloned())
            .unwrap_or_else(|| id.clone())
    }

    /// What each entry of the open `.bib` said when it was read, by its key.
    pub(crate) fn entries_said(&self) -> HashMap<String, Fingerprint> {
        let registry = self.shared.sources.recover_lock();
        let entries = registry.slots.values().flat_map(|slot| &slot.loaded.entries);
        entries
            .map(|(external, said)| (entry_name(external).to_owned(), said.clone()))
            .collect()
    }

    pub fn open_chosen(
        &self,
        settings: &Path,
        source: Option<&crate::settings::LibrarySetting>,
        profile: Option<&str>,
        view: LibraryView,
        cancel: &Cancellation,
    ) -> Result<Option<EngineError>, EngineError> {
        let read = source.map(|source| crate::picker::open_library(self, source, false, profile, cancel));
        self.finish_chosen(settings, view, read, cancel)
    }

    /// Take up what the Library saved since a picker read its source, so one
    /// record answers in both. The new publication retires a source read that
    /// began before it. Says whether that changed what the engine shows.
    pub(crate) fn refresh_committed(&self, settings: &Path) -> Result<bool, EngineError> {
        let root = crate::settings::library_root(settings)?;
        let saved = {
            let mut registry = self.shared.sources.recover_lock();
            let saved = registry.watch.current(&root)?;
            if saved.is_none() || saved == registry.refreshed {
                return Ok(false);
            }
            saved
        };
        let newer = self.newer_save(&root)?;
        let published = newer.is_some();
        if let Some((local, snapshot)) = newer {
            self.publish_committed(&local.id, &snapshot, None, crate::sync::folder::health(&local.db)?)?;
        }
        self.shared.sources.recover_lock().refreshed = saved;
        Ok(published)
    }

    /// The Library as last saved, if that isn't what is shown here.
    fn newer_save(&self, root: &Path) -> Result<Option<(LocalLibrary, Snapshot)>, EngineError> {
        let local = LocalLibrary::connect(root)?;
        let state = self.state()?;
        let Some(shown) = state.libraries.get(&local.id) else {
            return Ok(None);
        };
        let snapshot = merge::committed(&local.db, &local.id)?;
        Ok((shown.revision != snapshot.fingerprints().full).then_some((local, snapshot)))
    }

    /// Whether what is shown here is the Library as last saved, with its files
    /// as they are now. Every source is read into the Library, so its saves
    /// count what any window or process of Ibis read or changed.
    pub(crate) fn shows_last_save(&self) -> bool {
        self.reads_current_files()
            && self
                .settings_path()
                .is_none_or(|settings| self.at_last_save(settings).unwrap_or(false))
    }

    fn at_last_save(&self, settings: &Path) -> Result<bool, EngineError> {
        let root = crate::settings::library_root(settings)?;
        let index = Arc::downgrade(&self.state()?.index);
        let saved = {
            let mut registry = self.shared.sources.recover_lock();
            let saved = registry.watch.current(&root)?;
            let read = registry.observed.as_ref();
            if saved.is_none()
                || saved == registry.refreshed
                || read.is_some_and(|read| read.stamp.0 == saved && read.index.ptr_eq(&index))
            {
                return Ok(true);
            }
            let behind = registry.behind.as_ref();
            if behind.is_some_and(|(at, shown)| Some(*at) == saved && shown.ptr_eq(&index)) {
                return Ok(false);
            }
            saved
        };
        let current = self.newer_save(&root)?.is_none();
        self.shared.sources.recover_lock().behind = saved.filter(|_| !current).map(|saved| (saved, index));
        Ok(current)
    }

    /// Finish a chosen opening, including reads staged behind the picker's
    /// selection guard. A failed source is a warning only with saved records.
    pub(crate) fn finish_chosen(
        &self,
        settings: &Path,
        view: LibraryView,
        read: Option<Result<(), EngineError>>,
        cancel: &Cancellation,
    ) -> Result<Option<EngineError>, EngineError> {
        use LibraryView::*;
        if view == Explicit {
            return read.transpose().map(|_| None);
        }
        let root = crate::settings::library_root(settings)?;
        let mut registry = self.shared.sources.recover_lock();
        let saved = registry.watch.current(&root)?;
        let failure = read.transpose().err();
        if view == Reader && saved.is_none() {
            cancel.check()?;
            return Ok(failure);
        }
        if let Some(error) = failure
            && (view == Granted || error.code == ErrorCode::Cancelled || saved.is_none())
        {
            return Err(error);
        }
        let offline = read != Some(Ok(()));
        let _publication = self.shared.publication.recover_lock();
        let state = self.state()?;
        let mut stamp = (saved, view, offline);
        if let Some(seen) = &registry.observed
            && seen.stamp == stamp
            && seen.index.ptr_eq(&Arc::downgrade(&state.index))
        {
            return Ok(failure);
        }
        let slot = registry.slots.values().next();
        let mut command = CommandView::default();
        let next = if offline && view != Reader {
            if view == Granted {
                return Err(ErrorCode::NotFound.into());
            }
            let local = LocalLibrary::connect(&root)?;
            let source = crate::settings::load(settings);
            let source = source.cites().ok().and_then(|saved| saved.chosen()).map(connected);
            if view == App {
                merge::connect(&local.db, source.as_deref())?;
            }
            let offer = if view == Document {
                Offer::Document
            } else {
                Offer::Library
            };
            let snapshot = merge::unread(&local.db, &local.id, source.as_deref(), offer)?;
            if let Some(error) = failure
                && !snapshot.objects().iter().any(|o| o.object.as_record().is_some())
            {
                return Err(error);
            }
            registry.binding = None;
            let library = LoadedLibrary::new(local.id, LibraryKind::Snapshot, SourceCapability::SNAPSHOT, snapshot);
            State::replacement(&state, vec![(info(&library), &library.snapshot)], |_| true)?
        } else if view == App
            && let Some(slot) = slot
        {
            let mut binding = Binding {
                settings: settings.to_owned(),
                refs: HashMap::new(),
            };
            let next = binding.project(&state, &slot.loaded, &slot.path, cancel)?;
            registry.binding = Some(binding);
            next
        } else {
            if saved.is_none() && matches!(view, Command | Granted) {
                return Ok(None);
            }
            let mut local = LocalLibrary::connect(&root)?;
            let before = others(&local)?;
            let imported = match slot {
                Some(slot) => local.ingest(&slot.loaded, view, cancel)?,
                None => local.apply(&provider(&state)?, None, view, |_| false, &HashMap::new(), cancel)?,
            };
            command = imported.command;
            let mut snapshot = imported.snapshot;
            let refs = imported.refs;
            let mut next = (*state).clone();
            if matches!(view, App | Document | Reader) {
                next.bind_desktop_refs(&refs);
            }
            if view == App {
                let children = Snapshot::new(children(state.index.snapshot(), &refs)).map_err(unavailable)?;
                snapshot = snapshot.merged(&children, |_| true).map_err(unavailable)?;
            }
            if matches!(view, App | Reader) {
                next.manager = Arc::new(
                    refs.into_iter()
                        .flat_map(|(a, b)| [(a.clone(), b.clone()), (b, a)])
                        .collect(),
                );
            }
            next.libraries.remove(&local.id);
            for (id, library) in snapshot_libraries(&snapshot) {
                if let Some(original) = next.libraries.get_mut(&id) {
                    original.revision = library.revision;
                } else {
                    next.libraries.insert(id, library);
                }
            }
            next.index = Arc::new(SnapshotIndex::updated(Arc::new(snapshot), &state.index));
            if view == App {
                // What this read itself saved is shown already. A save by
                // anyone else in between is taken up as usual.
                let now = registry.watch.current(&root)?;
                if others(&local)? == before {
                    stamp.0 = now;
                    registry.refreshed = now;
                }
            }
            next
        };
        registry.observed = Some(Observation {
            index: Arc::downgrade(&next.index),
            stamp,
            command,
        });
        *self.shared.state.write().map_err(unavailable)? = Arc::new(next);
        self.shared.notify()?;
        Ok(failure)
    }

    /// Say which source is connected before it is read, so the saved
    /// references answer for it and another source's leave.
    pub(crate) fn connect_source(&self, settings: &Path) -> Result<(), EngineError> {
        let local = LocalLibrary::connect(&crate::settings::library_root(settings)?)?;
        let saved = crate::settings::load(settings);
        let source = saved.cites().ok().and_then(|saved| saved.chosen()).map(connected);
        merge::connect(&local.db, source.as_deref())
    }

    pub(crate) fn accept_source(&self, settings: &Path) -> Result<(), EngineError> {
        self.take_up_source(settings, &Cancellation::default())
    }

    pub(crate) fn take_up_source(&self, settings: &Path, cancel: &Cancellation) -> Result<(), EngineError> {
        self.finish_chosen(settings, LibraryView::App, Some(Ok(())), cancel)
            .map(|_| ())
    }

    /// File reads still prove the provider's ID and fingerprint against
    /// current bytes. A local ID alone grants no access to an attachment.
    pub(crate) fn file_parent<'a>(&self, parent: &'a SnapshotObject) -> std::borrow::Cow<'a, SnapshotObject> {
        use std::borrow::Cow;
        let original = self
            .shared
            .sources
            .recover_lock()
            .observed
            .as_ref()
            .and_then(|view| view.command.originals.get(parent.fingerprints.full.as_str()))
            .and_then(Weak::upgrade)
            .map(Arc::unwrap_or_clone);
        original
            .or_else(|| self.linked_file(parent.object.id()).map(|(_, row)| row))
            .map_or(Cow::Borrowed(parent), Cow::Owned)
    }

    /// What the connected file lists for each of its references, by Library id.
    pub(crate) fn listed_attachments(&self) -> BTreeMap<ItemRef, Vec<Attachment>> {
        let registry = self.shared.sources.recover_lock();
        let (Some(binding), Some(slot)) = (&registry.binding, registry.slots.values().next()) else {
            return BTreeMap::new();
        };
        let local: HashMap<_, _> = binding.refs.iter().map(|(item, external)| (external, item)).collect();
        let mut found = BTreeMap::<_, Vec<_>>::new();
        for object in slot.loaded.snapshot.objects() {
            if let LibraryObject::Attachment(file) = &object.object
                && let Some(item) = file.parent.as_ref().and_then(|parent| local.get(parent))
            {
                found.entry((*item).clone()).or_default().push(file.clone());
            }
        }
        found
    }

    /// A reference as its library file had it when it was loaded, by the file's id.
    pub(crate) fn source_row(&self, source: &ItemRef) -> Option<SnapshotObject> {
        let registry = self.shared.sources.recover_lock();
        let mut rows = registry
            .slots
            .values()
            .filter_map(|slot| slot.loaded.snapshot.get(source));
        rows.next().cloned()
    }

    pub(crate) fn linked_file(&self, item: &ItemRef) -> Option<(PathBuf, SnapshotObject)> {
        let registry = self.shared.sources.recover_lock();
        let external = registry.binding.as_ref()?.refs.get(item)?;
        let slot = registry.slots.values().next()?;
        Some((slot.path.clone(), slot.loaded.snapshot.get(external)?.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestHome;

    #[test]
    fn refresh_merges_independent_edits_and_takes_every_entry() {
        let home = TestHome::new().unwrap();
        let file = home.path().join("export.bib");
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let read = |key: &str, title: &str, year: u16, extra: &str| {
            std::fs::write(
                &file,
                format!("@book{{{key}, title={{{title}}},year={{{year}}}, doi={{10.1234/tide}}}}\n{extra}"),
            )
            .unwrap();
            ibis_sources::load_file(&file).unwrap()
        };
        let cancel = &Cancellation::default();
        let before = library.connected(&read("first", "Invented Tide", 2020, "")).unwrap();
        let row = &before.objects()[0];
        let id = row.object.id();
        let mut fields = row.object.as_record().unwrap().csl.clone();
        fields.insert("title".into(), json!("An edited tide"));
        library
            .edit(id, &row.fingerprints.full, fields, Some("mine"))
            .unwrap()
            .published
            .unwrap();
        let current = library.connected(&read("second", "Invented Tide", 2026, "")).unwrap();
        for key in ["first", "mine", "second"] {
            assert_eq!(current.unique_key_owner(key), Some(id));
        }
        let record = current.get(id).unwrap().object.as_record().unwrap();
        assert_eq!(record.citation_key(), Ok(Some("mine")));
        assert_eq!(record.csl["title"], "An edited tide");
        assert_eq!(record.csl["issued"]["date-parts"][0][0], 2026);
        // A command answers with the edit, and the rest of the file is read as usual.
        let clash = read("second", "Different", 2026, "@book{a,title={Rollback}}");
        let shown = library.ingest(&clash, LibraryView::Command, cancel).unwrap().snapshot;
        for (key, title) in [("mine", "An edited tide"), ("a", "Rollback")] {
            let id = shown.unique_key_owner(key).unwrap();
            assert_eq!(shown.get(id).unwrap().object.as_record().unwrap().csl["title"], title);
        }
        library.connected(&clash).unwrap();
        let mut offered = |year: u16, extra: &str| {
            let shown = library
                .connected(&read("second", "Invented Tide", year, extra))
                .unwrap();
            assert_eq!(
                shown.get(id).unwrap().object.as_record().unwrap().csl["title"],
                "An edited tide"
            );
            shown
        };
        // Another entry now goes by the first one's old key.
        let shown = offered(2027, "@book{FIRST,title={Unrelated}}");
        assert_ne!(shown.unique_key_owner("FIRST"), Some(id));
        assert!(shown.unique_key_owner("FIRST").is_some() && !shown.has_key("first"));
        // Two entries with one DOI are two references, however often they are read.
        for year in [2027, 2028] {
            let shown = offered(year, "@book{z,title={Other},doi={10.1234/TIDE}}");
            assert_eq!(shown.objects().len(), 2);
            assert_ne!(shown.unique_key_owner("z"), Some(id));
        }
    }

    #[test]
    fn an_entry_that_cannot_be_read_costs_nothing_else_and_keeps_what_it_last_said() {
        let home = TestHome::new().unwrap();
        let path = home.path().join("invented.bib");
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let mut read = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let file = ibis_sources::load_file(&path).unwrap();
            let cancel = &Cancellation::default();
            // A command says the same before the app has seen the change.
            let command = library.ingest(&file, LibraryView::Command, cancel).unwrap().snapshot;
            let shown = library.connected(&file).unwrap();
            let keys = |snapshot: &Snapshot| ["tide", "lantern"].map(|key| snapshot.unique_key_owner(key).is_some());
            assert_eq!(keys(&command), keys(&shown));
            (shown.objects().len(), shown.unique_key_owner("tide").cloned())
        };
        let lantern = "@book{lantern,title={Invented Lantern}}\n";
        let good = format!("{lantern}@book{{tide,title={{Invented Tide}}}}\n");
        for bad in [
            format!("{lantern}@book{{tide,title={{Invented Tide}}, = }}\n"),
            format!("{lantern}@book{{tide,title={{Invented Tide}}"),
        ] {
            assert_eq!(read(lantern), (1, None));
            assert_eq!(read(&bad), (1, None), "{bad}");
            let known = read(&good);
            assert!(known.0 == 2 && known.1.is_some());
            // It is still in the file, so what it last said stays.
            assert_eq!(read(&bad), known, "{bad}");
            assert_eq!(read(&good), known);
        }
        // The first entry under a key answers for it, as in LaTeX.
        let known = read(&good);
        assert_eq!(read(&format!("{good}@book{{tide,title={{Another Tide}}}}\n")), known);
        assert_eq!(read(lantern), (1, None));
    }

    #[test]
    fn what_a_person_imports_is_theirs_whatever_the_file_or_the_source_says_later() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let file = |name: &str, text: &str| {
            let path = home.path().join(name);
            std::fs::write(&path, text).unwrap();
            ibis_sources::load_file(&path).unwrap()
        };
        let source = file("source.bib", "@book{tide,title={Tide}}");
        let tide = library.connected(&source).unwrap().objects()[0].object.id().clone();
        let cancel = &Cancellation::default();
        library
            .import(&file("sent.bib", "@book{lamp,title={Lamp}}"), cancel)
            .unwrap();
        // Bringing in a file says nothing about the source that is connected.
        assert_eq!(
            library.engine().snapshot().unwrap().unique_key_owner("tide"),
            Some(&tide)
        );
        let emptied = file("sent.bib", "@book{shore,title={Shore}}");
        library.import(&emptied, cancel).unwrap();
        let shown = library.connected(&source).unwrap();
        assert!(["tide", "lamp", "shore"].iter().all(|key| shown.has_key(key)));
    }

    #[test]
    fn a_corrected_entry_without_a_key_is_offered_once_and_the_cited_one_is_kept() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let path = home.path().join("invented.ris");
        let mut observe = |year: u16| {
            std::fs::write(
                &path,
                format!("TY  - BOOK\nTI  - Invented Tides\nPY  - {year}\nER  - \n"),
            )
            .unwrap();
            let file = ibis_sources::load_file(&path).unwrap();
            let seen = library
                .ingest(&file, LibraryView::App, &Cancellation::default())
                .unwrap();
            assert_eq!(seen.snapshot.objects().len(), 1);
            seen.snapshot.objects()[0].object.id().clone()
        };
        let cited = observe(2024);
        let corrected = observe(2025);
        assert_ne!(cited, corrected);
        let kept = read_objects(&library.db, &library.id).unwrap();
        assert!([&cited, &corrected].iter().all(|id| kept.iter().any(|o| o.id() == *id)));
        // Without its file too, only the corrected one is offered.
        let offline = merge::committed(&library.db, &library.id).unwrap();
        assert!(offline.listed(&cited).is_none() && offline.listed(&corrected).is_some());
    }

    #[test]
    fn a_reference_goes_by_its_key_in_the_file_and_never_follows_it_to_another_work() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let path = home.path().join("invented.bib");
        let mut import = |first: &str, second: &str| {
            let text = format!("@book{{{first},title={{Tides}}}}\n@book{{{second},title={{Lanterns}}}}");
            std::fs::write(&path, text).unwrap();
            let shown = library.connected(&ibis_sources::load_file(&path).unwrap()).unwrap();
            [first, second].map(|key| {
                let id = shown.unique_key_owner(key).unwrap();
                let record = shown.get(id).unwrap().object.as_record().unwrap();
                assert_eq!(record.citation_key(), Ok(Some(key)));
                id.clone()
            })
        };
        let first = import("one", "two");
        assert_eq!(import("two", "one"), first);
        assert_eq!(import("three", "one"), first);
        assert_eq!(import("one", "two"), first);
    }

    #[test]
    fn manager_refresh_after_moving_an_export_preserves_the_last_import_base() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let original = home.path().join("old.bib");
        let moved = home.path().join("new.bib");
        let import = |library: &mut LocalLibrary, path: &Path, title: &str| {
            std::fs::write(path, format!("@book{{tide,title={{{title}}},doi={{10.1234/tide}}}}")).unwrap();
            library.connected(&ibis_sources::load_file(path).unwrap()).unwrap()
        };
        let before = import(&mut library, &original, "First");
        let id = before.unique_key_owner("tide").unwrap();
        std::fs::rename(&original, &moved).unwrap();
        let after = import(&mut library, &moved, "Revised");
        assert_eq!(after.objects().len(), 1);
        assert_eq!(
            after.get(id).unwrap().object.as_record().unwrap().csl["title"],
            "Revised"
        );
    }

    #[test]
    fn manager_refresh_accepts_an_independent_edited_key() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let path = home.path().join("invented.bib");
        std::fs::write(&path, "@book{suggestion,title={Invented}}").unwrap();
        let mut source = ibis_sources::load_file(&path).unwrap();
        source.kind = LibraryKind::Zotero;
        library.import(&source, &Cancellation::default()).unwrap();
        let before = library.engine().snapshot().unwrap();
        let row = &before.objects()[0];
        let record = row.object.as_record().unwrap();
        library
            .edit(&record.id, &row.fingerprints.full, record.csl.clone(), Some("chosen"))
            .unwrap()
            .published
            .unwrap();
        library.import(&source, &Cancellation::default()).unwrap();
        let snapshot = library.engine().snapshot().unwrap();
        assert_eq!(snapshot.unique_key_owner("suggestion"), Some(&record.id));
        assert_eq!(snapshot.unique_key_owner("chosen"), Some(&record.id));
        let raw: String = library
            .db
            .query_row("SELECT data FROM objects", [], |r| r.get(0))
            .unwrap();
        assert!(raw.contains("chosen") && !raw.contains("suggestion") && !raw.contains("Invented"));
    }

    #[test]
    fn copies_that_share_a_zotero_key_both_open_and_a_deleted_one_is_no_longer_offered() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let copy = |place: &str| {
            LibraryObject::Record(Record {
                id: ItemRef {
                    library: LibraryId::digest(place.as_bytes()),
                    key: "ITEM0001".into(),
                },
                csl: serde_json::from_value(json!({"title": "Invented Tides", "type": "book"})).unwrap(),
                citation_keys: vec![CitationKey {
                    value: "tides".into(),
                    source: CitationKeySource::BetterBibtex,
                }],
                aliases: vec![],
                identifiers: vec![],
                warnings: vec![],
                added_at: None,
            })
        };
        let mut read = |objects: Vec<LibraryObject>| {
            let seen = Snapshot::new(objects).unwrap();
            let library = library
                .apply(
                    &seen,
                    None,
                    LibraryView::App,
                    |_| false,
                    &HashMap::new(),
                    &Cancellation::default(),
                )
                .unwrap();
            library.snapshot
        };
        let both = read(vec![copy("mine"), copy("group")]);
        assert_eq!(both.objects().len(), 2);
        assert!(both.unique_key_owner("tides").is_some());
        let group = read(vec![copy("group")]);
        assert_eq!(group.objects().len(), 1);
        assert_eq!(read(vec![copy("mine"), copy("group")]), both);
    }

    /// A second Zotero profile, a moved data folder and zotero.org each give
    /// the same library another ID. Its items keep their own keys.
    #[test]
    fn a_zotero_item_is_the_same_reference_when_its_library_has_another_id() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let item = |place: &str, key: &str, title: &str| {
            let (title, doi) = title.split_once(" doi:").unwrap_or((title, ""));
            LibraryObject::Record(Record {
                id: ItemRef {
                    library: LibraryId::digest(place.as_bytes()),
                    key: key.into(),
                },
                csl: serde_json::from_value(json!({"title": title, "type": "book", "DOI": doi})).unwrap(),
                citation_keys: vec![],
                aliases: vec![],
                identifiers: vec![],
                warnings: vec![],
                added_at: None,
            })
        };
        let mut read = |objects: Vec<LibraryObject>| {
            let external: Vec<_> = objects.iter().map(|object| object.id().clone()).collect();
            let seen = Snapshot::new(objects).unwrap();
            let read = library
                .apply(
                    &seen,
                    None,
                    LibraryView::App,
                    |_| false,
                    &HashMap::new(),
                    &Cancellation::default(),
                )
                .unwrap();
            assert_eq!(read.snapshot.objects().len(), external.len());
            let local = |external| {
                let mut refs = read.refs.iter().filter(|(_, from)| *from == external);
                refs.next().unwrap().0.clone()
            };
            external.iter().map(local).collect::<Vec<_>>()
        };
        let one = read(vec![
            item("app", "ITEM0001", "Tides"),
            item("app", "ITEM0002", "Lamps doi:10.5555/lamps"),
        ]);
        // The same words are read elsewhere, and one item is new there.
        let two = read(vec![
            item("org", "ITEM0003", "Shores"),
            item("org", "ITEM0001", "Tides"),
            item("org", "ITEM0002", "Lamps, Revised doi:10.5555/LAMPS"),
        ]);
        assert_eq!(two[1..], one);
        assert_eq!(
            read(vec![
                item("app", "ITEM0001", "Tides"),
                item("app", "ITEM0002", "Lamps doi:10.5555/lamps")
            ]),
            one
        );
        // Neither the title nor the DOI is the one last read, so it is another work.
        let other = read(vec![
            item("org", "ITEM0001", "Bridges"),
            item("org", "ITEM0002", "TIDES"),
        ]);
        assert!(other.iter().all(|new| !one.contains(new)));
        // Two libraries read together each keep their own.
        let both = read(vec![
            item("app", "ITEM0001", "Tides"),
            item("group", "ITEM0001", "Tides"),
        ]);
        assert_eq!(both[0], one[0]);
        assert_ne!(both[1], one[0]);
    }

    #[test]
    fn manager_refresh_keeps_the_assigned_key_and_only_the_link_is_shareable() {
        let home = TestHome::new().unwrap();
        let settings = home.path().join("settings.json");
        let engine = Engine::new().unwrap();
        let id = ItemRef {
            library: LibraryId::digest(b"invented group"),
            key: "ITEM0001".into(),
        };
        let observe = |title: &str, key: &str| {
            let record = Record {
                id: id.clone(),
                csl: serde_json::from_value(json!({"title": title, "type":"book"})).unwrap(),
                citation_keys: vec![CitationKey {
                    value: key.into(),
                    source: CitationKeySource::BetterBibtex,
                }],
                aliases: vec![],
                identifiers: vec![],
                warnings: vec![],
                added_at: None,
            };
            let snapshot = Snapshot::new(vec![LibraryObject::Record(record)]).unwrap();
            let source = LoadedLibrary::new(
                id.library.clone(),
                LibraryKind::Zotero,
                SourceCapability::SNAPSHOT,
                snapshot,
            );
            engine.shared.install(info(&source), &source.snapshot, None).unwrap();
            if key == "claim" {
                for view in [LibraryView::Command, LibraryView::Granted] {
                    let command = Engine::new().unwrap();
                    command.shared.install(info(&source), &source.snapshot, None).unwrap();
                    command
                        .finish_chosen(&settings, view, Some(Ok(())), &Cancellation::default())
                        .unwrap();
                    let shown = command.snapshot().unwrap();
                    let record = shown.get(&id).unwrap().object.as_record().unwrap();
                    assert_eq!(record.csl["title"], title);
                    assert_eq!(record.citation_key(), Ok(Some("stable")));
                    let saved = LocalLibrary::open_in(home.path()).unwrap();
                    assert!(!saved.engine().snapshot().unwrap().has_key("claim"));
                }
            }
            engine.accept_source(&settings).unwrap();
            let view = engine.snapshot().unwrap();
            assert_eq!(view.objects().len(), 1);
            let row = view.objects()[0].object.as_record().unwrap();
            assert_eq!(row.citation_key(), Ok(Some("stable")));
            assert_eq!(row.csl["title"], title);
            assert_eq!(
                engine.picker_reference(&id.opaque_reference()),
                Some(row.id.opaque_reference())
            );
            let local = LocalLibrary::open_in(home.path()).unwrap();
            let raw: String = local
                .db
                .query_row("SELECT data FROM objects", [], |r| r.get(0))
                .unwrap();
            assert!(!raw.contains(title) && !raw.contains("claim") && !raw.contains("ITEM0001"));
            let saved = local.engine().snapshot().unwrap();
            assert_eq!(saved.objects().len(), 1);
            assert_eq!(row.id, *saved.unique_key_owner("stable").unwrap());
            saved.unique_key_owner("stable").unwrap().clone()
        };
        let first = observe("Invented currents", "stable");
        assert_ne!(id, first);
        assert_eq!(observe("Revised currents", "claim"), first);
        let detached = Engine::new().unwrap();
        detached
            .open_chosen(&settings, None, None, LibraryView::Document, &Cancellation::default())
            .unwrap();
        assert_eq!(detached.snapshot().unwrap().unique_key_owner("claim"), Some(&first));
    }

    #[test]
    fn only_the_active_file_resolves_attachments_and_publishes_accepted_reloads() {
        let home = TestHome::new().unwrap();
        let path = home.path().join("invented.bib");
        let settings = home.path().join("settings.json");
        let write = |key: &str| {
            std::fs::write(
                &path,
                format!("@book{{{key},title={{Invented Tide}},year={{2026}},file={{invented.pdf}}}}"),
            )
            .unwrap()
        };
        write("start");
        std::fs::write(home.path().join("invented.pdf"), b"%PDF-1.4\ninvented").unwrap();
        let owner = crate::settings::Owner::open(settings.clone());
        let choose = |chosen: bool| {
            owner
                .change(|saved| {
                    saved.portable.library = chosen.then(|| crate::settings::LibrarySetting::Bibtex(path.clone()));
                    Ok::<_, crate::settings::SettingsError>(())
                })
                .unwrap()
        };
        choose(true);
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = &Cancellation::default();
        engine.open_file_id(&path, cancel).unwrap();
        engine.accept_source(&settings).unwrap();
        let first = engine.snapshot().unwrap();
        let id = first.unique_key_owner("start").unwrap();
        assert!(engine.picker_file_uri(id, cancel).is_some());
        let warm = Engine::new()
            .unwrap()
            .with_file_loads(Arc::default())
            .without_file_watches();
        let chosen = crate::settings::LibrarySetting::Bibtex(path.clone());
        let open = || {
            warm.open_chosen(&settings, Some(&chosen), None, LibraryView::Command, cancel)
                .unwrap();
            warm.snapshot().unwrap()
        };
        let current = open();
        assert!(Arc::ptr_eq(&current, &open()));
        let mut local = LocalLibrary::open_in(home.path()).unwrap();
        let row = first.get(id).unwrap();
        let mut fields = row.object.as_record().unwrap().csl.clone();
        fields.insert("title".into(), json!("Edited tide"));
        local
            .edit(id, &row.fingerprints.full, fields, None)
            .unwrap()
            .published
            .unwrap();
        let edited = open();
        assert_eq!(
            edited
                .get(edited.unique_key_owner("start").unwrap())
                .unwrap()
                .object
                .as_record()
                .unwrap()
                .csl["title"],
            "Edited tide"
        );
        assert!(Arc::ptr_eq(&edited, &open()));
        write("renamed");
        let stale = engine.prepare_file_reload(&path, cancel).unwrap();
        let read = engine.prepare_file_reload(&path, cancel).unwrap();
        engine.accept_file_reload(read).unwrap();
        assert_eq!(engine.accept_file_reload(stale).unwrap_err().code, ErrorCode::Cancelled);
        assert_eq!(engine.snapshot().unwrap().unique_key_owner("renamed"), Some(id));
        let current = || {
            let engine = Engine::new().unwrap().without_file_watches();
            crate::picker::connection::current_library(engine, &settings, cancel)
                .unwrap()
                .snapshot()
                .unwrap()
        };
        // A document command reads the file's correction and leaves saving it to the app.
        write("corrected");
        assert_eq!(current().unique_key_owner("corrected"), Some(id));
        write("abandoned");
        let read = engine.prepare_file_reload(&path, cancel).unwrap();
        choose(false);
        assert!(!current().has_key("abandoned"));
        assert_eq!(engine.accept_file_reload(read).unwrap_err().code, ErrorCode::Cancelled);
        let detached = Engine::new().unwrap();
        detached
            .open_chosen(&settings, None, None, LibraryView::Document, &Cancellation::default())
            .unwrap();
        let after = detached.snapshot().unwrap();
        assert_eq!(after.objects().len(), 1);
        assert_eq!(after.unique_key_owner("renamed"), Some(id));
        assert!(!after.has_key("corrected") && !after.has_key("abandoned"));
        assert!(detached.picker_file_uri(id, cancel).is_none());
    }
}

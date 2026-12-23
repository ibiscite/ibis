//! Only accepted observations enter the private store. A source's opaque
//! library ID already scopes its external keys to the adapter and library.
//! Links and import bases are device data, never fields in a saved record.
use super::*;
use crate::library::{
    identity::random_id,
    merge::{self, Base},
    store::{LocalLibrary, read_objects, unavailable},
};
use ibis_core::identifier::record_doi;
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

fn review(reason: ErrorReason) -> EngineError {
    EngineError::because(ErrorCode::BadInput, reason)
}

fn doi(record: &Record) -> Option<String> {
    record_doi(record).map(|value| value.to_ascii_lowercase())
}

impl LocalLibrary {
    /// A repeated or moved import is a refresh. Detaching stops observation
    /// and leaves both the record and the evidence needed to recognize it.
    pub fn import(&mut self, source: &LoadedLibrary, cancel: &Cancellation) -> Result<(), EngineError> {
        self.ingest(source, LibraryView::App, cancel)?;
        self.publish(merge::committed(&self.db, &self.id)?)
    }

    fn ingest(
        &mut self,
        source: &LoadedLibrary,
        view: LibraryView,
        cancel: &Cancellation,
    ) -> Result<Imported, EngineError> {
        cancel.check()?;
        // Saving a partial read would retire the entries it skipped. A command
        // saves nothing, so it answers from the rest and warns as for any file.
        if !view.read_only() {
            if source.cut_short || !source.damaged_keys.is_empty() {
                return Err(review(ErrorReason::DamagedEntry));
            }
            if !source.duplicate_keys.is_empty() {
                return Err(review(ErrorReason::DuplicateKey));
            }
        }
        let file = (!matches!(source.kind, LibraryKind::Zotero | LibraryKind::ZoteroWeb)).then_some(&source.library);
        self.apply(&source.snapshot, file, view, cancel)
    }

    /// Only the app commits an observation. Read-only views include unimported rows.
    fn apply(
        &mut self,
        source: &Snapshot,
        file: Option<&LibraryId>,
        view: LibraryView,
        cancel: &Cancellation,
    ) -> Result<Imported, EngineError> {
        let private = file.is_none();
        let keep = view == LibraryView::App;
        let read_only = view.read_only();
        let behavior = if read_only {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        };
        let tx = self.db.transaction_with_behavior(behavior).map_err(unavailable)?;
        let mut objects = read_objects(&tx, &self.id)?;
        let mut ids = HashMap::new();
        let mut dois = HashMap::new();
        let mut keys = crate::write::ImportKeys::default();
        let mut projections = HashSet::new();
        for (index, object) in objects.iter().enumerate() {
            if let Some(record) = object.as_record() {
                ids.insert(record.id.key.clone(), index);
                if let Some(doi) = doi(record) {
                    dois.entry(doi).and_modify(|found| *found = None).or_insert(Some(index));
                }
                keys.reserve(record);
            }
        }
        let mut links = HashMap::new();
        let mut prior = HashMap::new();
        let mut moved = HashMap::new();
        let mut bases = HashMap::new();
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
                    bases.insert(index, serde_json::from_str::<Base>(&base).map_err(unavailable)?);
                    links.insert(
                        ItemRef {
                            library: LibraryId::new(&bound).map_err(unavailable)?,
                            key: key.clone(),
                        },
                        index,
                    );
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
                let digest = Fingerprint::of_bytes(base.as_bytes());
                if file.is_none_or(|scope| scope.as_str() != bound) {
                    let previous = moved.entry((index, key.clone())).or_insert_with(|| Some(base.clone()));
                    if previous.as_ref() != Some(&base) {
                        *previous = None;
                    }
                }
                for identity in [
                    (true, bound, digest.as_str().to_owned()),
                    (false, key, digest.as_str().to_owned()),
                ] {
                    let entry = prior.entry(identity).or_insert(Some(index));
                    if *entry != Some(index) {
                        *entry = None;
                    }
                }
            }
        }
        dois.retain(|_, owner| !owner.is_some_and(|i| projections.contains(&i)));
        // An outbound copy remains Ibis-owned. Reimport supplies a
        // provider handle only, never a replacement for the original.
        let mut copies = HashMap::new();
        if private {
            let mut stmt = tx.prepare("SELECT source,external,item FROM zotero_jobs JOIN zotero_scopes USING(target) WHERE external IS NOT NULL").map_err(unavailable)?;
            let mut rows = stmt.query([]).map_err(unavailable)?;
            while let Some(row) = rows.next().map_err(unavailable)? {
                let item: String = row.get(2).map_err(unavailable)?;
                if let Some(index) = ids.get(&item) {
                    let source: String = row.get(0).map_err(unavailable)?;
                    copies.insert(
                        ItemRef {
                            library: LibraryId::new(&source).map_err(unavailable)?,
                            key: row.get(1).map_err(unavailable)?,
                        },
                        *index,
                    );
                }
            }
        }
        let mut linked = HashMap::new();
        let mut command = CommandView::default();
        for row in source.objects() {
            cancel.check()?;
            let Some(observed) = row.object.as_record() else {
                continue;
            };
            if file.is_some_and(|scope| scope != &observed.id.library) {
                return Err(ErrorCode::BadInput.into());
            }
            // A grant covers this exact source link, never a match inferred
            // from a DOI, a relocated file or an outbound copy.
            if matches!(view, LibraryView::Granted | LibraryView::Reader) && !links.contains_key(&observed.id) {
                continue;
            }
            if let Some(&index) = copies.get(&observed.id) {
                if links.get(&observed.id).is_some_and(|prior| *prior != index) {
                    return Err(review(ErrorReason::AdditionDuplicate));
                }
                linked.insert(index, observed.id.clone());
                continue;
            }
            let scope = observed.id.library.as_str();
            let external = &observed.id.key;
            let incoming = Base::of(observed);
            let encoded = serde_json::to_string(&incoming).map_err(unavailable)?;
            let direct = links.get(&observed.id);
            let identifier = (!private && view != LibraryView::Reader)
                .then(|| doi(observed))
                .flatten();
            let by_doi = identifier.as_ref().and_then(|key| dois.get(key));
            let mut matched = direct.copied();
            let mut consider = |candidate: &Option<usize>| -> Result<(), EngineError> {
                let index = candidate.ok_or_else(|| review(ErrorReason::AdditionDuplicate))?;
                if matched.replace(index).is_some_and(|old| old != index) {
                    return Err(review(ErrorReason::AdditionDuplicate));
                }
                Ok(())
            };
            if let Some(candidate) = by_doi {
                consider(candidate)?;
            }
            if let Some(&direct) = direct
                && !private
            {
                // Entries that exchanged keys: a citation must not follow the key to another work.
                let digest = Fingerprint::of_bytes(encoded.as_bytes());
                if prior
                    .get(&(true, scope.to_owned(), digest.as_str().to_owned()))
                    .is_some_and(|owner| owner.is_some_and(|owner| owner != direct))
                {
                    return Err(review(ErrorReason::AdditionDuplicate));
                }
            } else if !private {
                let digest = Fingerprint::of_bytes(encoded.as_bytes());
                for (same_scope, name) in [(true, scope), (false, external.as_str())] {
                    if let Some(candidate) = prior.get(&(same_scope, name.to_owned(), digest.as_str().to_owned())) {
                        consider(candidate)?;
                    }
                }
            }
            if read_only && matched.is_none() {
                continue;
            }
            let index = matched.unwrap_or(objects.len());
            if linked.insert(index, observed.id.clone()).is_some() {
                return Err(review(ErrorReason::AdditionDuplicate));
            }

            let mut record = if let Some(index) = matched {
                let mut record = objects[index].as_record().ok_or(ErrorCode::SourceUnavailable)?.clone();
                // A local correction doesn't change the identity of an exact link.
                // Compare the incoming DOI with what this source last supplied.
                if let Some(incoming) = &identifier
                    && doi(&record).is_some_and(|local| &local != incoming)
                    && !direct
                        .and_then(|i| bases.get(i))
                        .and_then(Base::doi)
                        .is_some_and(|old| old.eq_ignore_ascii_case(incoming))
                {
                    return Err(review(ErrorReason::AdditionDuplicate));
                }
                let mut base = bases.remove(&index);
                if base.is_none()
                    && by_doi.is_some()
                    && let Some(previous) = moved.remove(&(index, external.clone()))
                {
                    let previous = previous.ok_or_else(|| review(ErrorReason::AdditionChanged))?;
                    base = Some(serde_json::from_str(&previous).map_err(unavailable)?);
                }
                if let Some(base) = base {
                    let saved = read_only.then(|| record.clone());
                    match (incoming.apply(&mut record, Some(&base)), saved) {
                        // One field awaiting review in the app costs a command
                        // only that record's news, never every other edit.
                        (Err(error), Some(saved)) if error.reason == Some(ErrorReason::AdditionChanged) => {
                            record = saved;
                            command.warning = Some(error);
                        }
                        (applied, _) => applied?,
                    }
                }
                record
            } else {
                let mut record = observed.clone();
                record.id = ItemRef {
                    library: self.id.clone(),
                    key: random_id()?,
                };
                incoming.apply(&mut record, None)?;
                record.citation_keys.clear();
                record.aliases.clear();
                record
            };
            keys.assign(&mut record, observed, private)?;
            if let Some(doi) = identifier {
                dois.insert(doi, Some(index));
            }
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
                    tx.execute("INSERT INTO source_items VALUES (?1, 0)", [&id])
                        .map_err(unavailable)?;
                    objects.push(object);
                }
            } else if private {
                continue;
            }
            tx.execute(
                "INSERT INTO source_links(source, external, item, base, projection) VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(source,item) DO UPDATE SET external=excluded.external,base=excluded.base,projection=excluded.projection
                WHERE external<>excluded.external OR base<>excluded.base OR projection IS NOT excluded.projection",
                params![scope, external, id, encoded, projection],
            )
            .map_err(unavailable)?;
        }
        let refs: HashMap<_, _> = linked
            .into_iter()
            .map(|(i, external)| (objects[i].id().clone(), external))
            .collect();
        // Gone from the source, or outside the libraries chosen now. Only the
        // app remembers it, so a command works it out again from this read.
        let mut review = merge::Review::collect(&tx, &objects)?;
        for id in refs.keys() {
            if review.gone.remove(id) && keep {
                tx.execute("UPDATE source_items SET gone=0 WHERE item=?1", [&id.key])
                    .map_err(unavailable)?;
            }
        }
        if !bases.is_empty() {
            let mut imported = tx
                .prepare("SELECT EXISTS(SELECT 1 FROM source_items WHERE item=?1)")
                .map_err(unavailable)?;
            for id in bases.keys().map(|&index| objects[index].id()) {
                let imported: bool = imported.query_row([&id.key], |row| row.get(0)).map_err(unavailable)?;
                if imported && review.gone.insert(id.clone()) && keep {
                    tx.execute("UPDATE source_items SET gone=1 WHERE item=?1", [&id.key])
                        .map_err(unavailable)?;
                }
            }
        }
        let mut snapshot = merge::offered(review, objects)?;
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
            tx.commit().map_err(unavailable)?;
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
    warning: Option<EngineError>,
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
        for row in local.objects() {
            if view == LibraryView::Granted && !refs.contains_key(row.object.id()) {
                continue;
            }
            rows.push(translate(row.object.clone(), |id| {
                Some(refs.get(id).unwrap_or(id).clone())
            }));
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

    pub fn open_chosen(
        &self,
        settings: &Path,
        source: Option<&crate::settings::LibrarySetting>,
        profile: Option<&str>,
        view: LibraryView,
        cancel: &Cancellation,
    ) -> Result<Option<EngineError>, EngineError> {
        let read = source.map(|source| crate::picker::open_library(self, source, false, profile, cancel));
        let read_alone = read == Some(Ok(()));
        match self.finish_chosen(settings, view, read, cancel) {
            // A source the Library can't take yet still opens alone, so its
            // problems can be seen and checked.
            Err(error) if read_alone && error.code == ErrorCode::BadInput => Ok(Some(error)),
            opened => opened,
        }
    }

    /// A rejected import leaves the standalone file available for diagnostics.
    /// Only a selection from My Library needs the committed view instead.
    pub(crate) fn restore_selection(
        &self,
        settings: &Path,
        items: &[ItemRef],
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        if !items.is_empty() {
            let local = LocalLibrary::connect(&crate::settings::library_root(settings)?)?;
            if items.iter().all(|id| id.library == local.id) {
                self.finish_chosen(settings, LibraryView::App, None, cancel)?;
            }
        }
        Ok(())
    }

    /// Take up what the Library saved since a picker read its source, so one
    /// record answers in both. The new publication retires a source read that
    /// began before it. `seen` is the last save this picker took up.
    pub(crate) fn refresh_committed(&self, settings: &Path) -> Result<(), EngineError> {
        let root = crate::settings::library_root(settings)?;
        let saved = {
            let mut registry = self.shared.sources.recover_lock();
            let saved = registry.watch.current(&root)?;
            if saved.is_none() || saved == registry.refreshed {
                return Ok(());
            }
            saved
        };
        let local = LocalLibrary::connect(&root)?;
        if let Some(shown) = self.state()?.libraries.get(&local.id) {
            let snapshot = merge::committed(&local.db, &local.id)?;
            if shown.revision != snapshot.fingerprints().full {
                self.publish_committed(&local.id, &snapshot, None, crate::sync::folder::health(&local.db)?)?;
            }
        }
        self.shared.sources.recover_lock().refreshed = saved;
        Ok(())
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
        let stamp = (saved, view, offline);
        if let Some(seen) = &registry.observed
            && seen.stamp == stamp
            && seen.index.ptr_eq(&Arc::downgrade(&state.index))
        {
            return Ok(failure.or(seen.command.warning));
        }
        let slot = registry.slots.values().next();
        let mut command = CommandView::default();
        let next = if offline && view != Reader {
            if view == Granted {
                return Err(ErrorCode::NotFound.into());
            }
            let local = LocalLibrary::connect(&root)?;
            let snapshot = merge::committed(&local.db, &local.id)?;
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
            let imported = match slot {
                Some(slot) => local.ingest(&slot.loaded, view, cancel)?,
                None => local.apply(&provider(&state)?, None, view, cancel)?,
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
            next
        };
        let warning = failure.or(command.warning);
        registry.observed = Some(Observation {
            index: Arc::downgrade(&next.index),
            stamp,
            command,
        });
        *self.shared.state.write().map_err(unavailable)? = Arc::new(next);
        self.shared.notify()?;
        Ok(warning)
    }

    pub(crate) fn accept_source(&self, settings: &Path) -> Result<(), EngineError> {
        self.finish_chosen(settings, LibraryView::App, Some(Ok(())), &Cancellation::default())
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
    fn refresh_merges_independent_edits_and_rolls_back_conflicts_and_alias_collisions() {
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
        library
            .import(&read("first", "Invented Tide", 2020, ""), cancel)
            .unwrap();
        let before = library.engine().snapshot().unwrap();
        let row = &before.objects()[0];
        let id = row.object.id();
        let mut fields = row.object.as_record().unwrap().csl.clone();
        fields.insert("title".into(), json!("An edited tide"));
        library
            .edit(id, &row.fingerprints.full, fields, Some("mine"))
            .unwrap()
            .published
            .unwrap();
        library
            .import(&read("second", "Invented Tide", 2026, ""), cancel)
            .unwrap();
        let current = library.engine().snapshot().unwrap();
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
        for (observation, reason) in [
            (
                read("second", "Different", 2026, "@book{a,title={Rollback}}"),
                ErrorReason::AdditionChanged,
            ),
            (
                read("second", "Invented Tide", 2027, "@book{FIRST,title={Unrelated}}"),
                ErrorReason::DuplicateKey,
            ),
            (
                read(
                    "second",
                    "Invented Tide",
                    2027,
                    "@book{z,title={Other},doi={10.1234/TIDE}}",
                ),
                ErrorReason::AdditionDuplicate,
            ),
        ] {
            assert_eq!(library.import(&observation, cancel).unwrap_err().reason, Some(reason));
            library.refresh().unwrap();
            assert_eq!(library.engine().snapshot().unwrap(), current);
        }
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
        assert!(offline.get(&cited).is_none() && offline.get(&corrected).is_some());
    }

    #[test]
    fn entries_that_exchange_keys_never_exchange_their_citations() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let path = home.path().join("invented.bib");
        let mut import = |first: &str, second: &str| {
            let text = format!("@book{{one,title={{{first}}}}}\n@book{{two,title={{{second}}}}}");
            std::fs::write(&path, text).unwrap();
            library.import(&ibis_sources::load_file(&path).unwrap(), &Cancellation::default())
        };
        import("Tides", "Lanterns").unwrap();
        assert_eq!(
            import("Lanterns", "Tides").unwrap_err().reason,
            Some(ErrorReason::AdditionDuplicate)
        );
        import("Tides", "Lanterns, revised").unwrap();
    }

    #[test]
    fn manager_refresh_after_moving_an_export_preserves_the_last_import_base() {
        let home = TestHome::new().unwrap();
        let mut library = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let original = home.path().join("old.bib");
        let moved = home.path().join("new.bib");
        let import = |library: &mut LocalLibrary, path: &Path, title: &str| {
            std::fs::write(path, format!("@book{{tide,title={{{title}}},doi={{10.1234/tide}}}}")).unwrap();
            library
                .import(&ibis_sources::load_file(path).unwrap(), &Cancellation::default())
                .unwrap();
        };
        import(&mut library, &original, "First");
        let before = library.engine().snapshot().unwrap();
        let id = before.unique_key_owner("tide").unwrap();
        std::fs::rename(&original, &moved).unwrap();
        import(&mut library, &moved, "Revised");
        let after = library.engine().snapshot().unwrap();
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
                .apply(&seen, None, LibraryView::App, &Cancellation::default())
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

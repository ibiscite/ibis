//! Bounded recent identities on disk; session references and undo only in memory.
use crate::MAX_CITATION_ITEMS;
use ibis_core::contract::picker::PickerHistoryDocument;
use ibis_core::contract::{ItemRef, LibraryObject, Snapshot, SnapshotObject};
use ibis_os::sync::MutexExt;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

pub(crate) mod learning;

const MAX_UNDO: usize = 20;
const MAX_GROUPS: usize = 20;
const MAX_RECENT: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecentGroup {
    pub app: String,
    pub document: Option<PickerHistoryDocument>,
    pub items: Vec<ItemRef>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedHistory {
    groups: Vec<RecentGroup>,
    search: Vec<learning::Citation>,
}

impl SavedHistory {
    fn open(path: &Path) -> Self {
        Self::read(path).unwrap_or_default()
    }

    fn read(path: &Path) -> Option<Self> {
        let bytes = crate::settings::read_regular_bytes(path).ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let saved: Self = serde_json::from_slice(&bytes).ok()?;
        if saved.groups.len() > MAX_GROUPS || saved.search.len() > learning::MAX_CITATIONS {
            return None;
        }
        let valid_groups = saved.groups.iter().enumerate().all(|(i, group)| {
            valid(&group.app)
                && group.document.as_ref().is_none_or(valid_document)
                && saved.groups[..i].iter().all(|other| other.scope() != group.scope())
                && group.items.len() <= MAX_RECENT
                && group
                    .items
                    .iter()
                    .enumerate()
                    .all(|(i, item)| valid(&item.key) && !group.items[..i].contains(item))
        });
        (valid_groups && saved.search.iter().all(learning::Citation::valid)).then_some(saved)
    }

    fn save(&mut self, path: &Path) -> io::Result<()> {
        let mut text = serde_json::to_string(self)?;
        while text.len() > MAX_BYTES {
            if self.search.pop().is_none() {
                self.groups.pop();
            }
            text = serde_json::to_string(self)?;
        }
        crate::settings::backup::save(path, &text, true)
    }
}

impl RecentGroup {
    fn scope(&self) -> (&str, Option<&str>) {
        (
            &self.app,
            self.document.as_ref().map(|document| document.identity.as_str()),
        )
    }
}

fn merge_group(groups: &mut Vec<RecentGroup>, mut update: RecentGroup) {
    if let Some(at) = groups.iter().position(|group| group.scope() == update.scope()) {
        for item in groups.remove(at).items {
            if update.items.len() == MAX_RECENT {
                break;
            }
            if !update.items.contains(&item) {
                update.items.push(item);
            }
        }
    }
    groups.insert(0, update);
    groups.truncate(MAX_GROUPS);
}

fn valid_document(document: &PickerHistoryDocument) -> bool {
    valid(&document.name)
        && !document.name.contains(['/', '\\'])
        && !document.name.chars().any(ibis_core::model::is_hidden)
        && document.identity.len() == 64
        && document.identity.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Undo restores removed identities without discarding newer citations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undo {
    Removed { item: ItemRef, at: usize },
    Reset { items: Vec<ItemRef>, overflowed: bool },
}

#[derive(Debug, Default)]
pub struct List {
    path: Option<PathBuf>,
    entries: Arc<Vec<RecentGroup>>,
    enabled: bool,
    pub forget_failed: bool,
    epoch: Arc<()>,
    /// In the order first cited; each record once.
    pub items: Vec<ItemRef>,
    pub undo: Vec<Undo>,
    /// References left off because the list reached the citation limit.
    pub overflowed: bool,
    pub revision: u32,
    /// This run's citations per app, in the order first cited there; memory only.
    here: Vec<(String, Vec<ItemRef>)>,
    /// Grouped deliveries from this run, without the groups read from disk.
    opening: Vec<RecentGroup>,
    /// Only the deliveries that have yet to be merged into the on-disk history.
    pending: Vec<RecentGroup>,
}

impl List {
    pub fn open(path: PathBuf, enabled: bool) -> Self {
        let entries = if enabled {
            SavedHistory::open(&path).groups
        } else {
            Vec::new()
        };
        Self {
            path: Some(path),
            entries: Arc::new(entries),
            enabled,
            forget_failed: !enabled,
            ..Self::default()
        }
    }
    pub fn epoch(&self) -> Arc<()> {
        Arc::clone(&self.epoch)
    }
    pub fn has_history(&self) -> bool {
        !self.entries.is_empty()
    }
    pub fn ids(&self, app: Option<&str>) -> Vec<ItemRef> {
        let mut recent = Vec::new();
        for item in self
            .entries
            .iter()
            .filter(|group| Some(group.app.as_str()) == app)
            .flat_map(|group| &group.items)
        {
            if !recent.contains(item) {
                recent.push(item.clone());
                if recent.len() == MAX_RECENT {
                    break;
                }
            }
        }
        recent
    }

    pub(crate) fn groups(&self) -> &[RecentGroup] {
        &self.entries
    }

    pub(crate) fn opening_groups(&self) -> Vec<RecentGroup> {
        self.opening.clone()
    }

    /// Apps ordered by the latest delivery recorded for each.
    pub(crate) fn apps(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|group| group.app.as_str())
    }
    /// What this app's reference list holds: the references cited into it since
    /// Ibis opened, in the order first cited there, that are still in the list
    /// (Remove, Reset List and Undo apply to it too).
    pub fn cited_here(&self, app: &str) -> Vec<ItemRef> {
        self.app_items(app)
            .iter()
            .filter(|item| self.items.contains(item))
            .cloned()
            .collect()
    }

    /// References cited in this app, before any edits to a combined list.
    pub(crate) fn app_items(&self, app: &str) -> &[ItemRef] {
        self.here
            .iter()
            .find(|(id, _)| id == app)
            .map_or(&[], |(_, cited)| cited.as_slice())
    }
    fn forget(&mut self) {
        self.epoch = Arc::new(());
        self.entries = Arc::default();
        self.here.clear();
        self.opening.clear();
        self.pending.clear();
        self.forget_failed = true;
    }
    pub(crate) fn note_here(&mut self, app: &str, items: &[ItemRef]) {
        let at = match self.here.iter().position(|(id, _)| id == app) {
            Some(at) => at,
            None => {
                if self.here.len() >= 20 {
                    self.here.remove(0);
                }
                self.here.push((app.into(), Vec::new()));
                self.here.len() - 1
            }
        };
        let cited = &mut self.here[at].1;
        for item in items {
            if !cited.contains(item) && cited.len() < MAX_CITATION_ITEMS {
                cited.push(item.clone());
            }
        }
    }
    fn record(
        &mut self,
        epoch: &Arc<()>,
        app: Option<&str>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
    ) {
        if let Some(app) = app.filter(|app| valid(app) && Arc::ptr_eq(epoch, &self.epoch)) {
            self.note_here(app, items);
        }
        let Some(app) = app.filter(|app| valid(app) && self.enabled && Arc::ptr_eq(epoch, &self.epoch)) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let mut recent = Vec::new();
        for item in items {
            if valid(&item.key) && !recent.contains(item) && recent.len() < MAX_RECENT {
                recent.push(item.clone());
            }
        }
        if recent.is_empty() {
            return;
        }
        let update = RecentGroup {
            app: app.into(),
            document: document.filter(|document| valid_document(document)).cloned(),
            items: recent,
        };
        merge_group(Arc::make_mut(&mut self.entries), update.clone());
        merge_group(&mut self.opening, update.clone());
        merge_group(&mut self.pending, update);
    }
    pub fn add(&mut self, cited: impl IntoIterator<Item = ItemRef>) {
        for item in cited {
            if !self.items.contains(&item) {
                if self.items.len() >= MAX_CITATION_ITEMS {
                    self.overflowed = true;
                } else {
                    self.items.push(item);
                }
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }

    fn push_undo(&mut self, undo: Undo) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(undo);
    }

    pub fn remove(&mut self, item: &ItemRef) {
        if let Some(at) = self.items.iter().position(|existing| existing == item) {
            let item = self.items.remove(at);
            self.push_undo(Undo::Removed { item, at });
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn reset(&mut self) {
        if !self.items.is_empty() {
            let items = std::mem::take(&mut self.items);
            let overflowed = std::mem::take(&mut self.overflowed);
            self.push_undo(Undo::Reset { items, overflowed });
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn undo(&mut self) {
        let (mut restored, overflowed) = match self.undo.pop() {
            Some(Undo::Removed { item, at }) if !self.items.contains(&item) => {
                let mut restored = self.items.clone();
                restored.insert(at.min(restored.len()), item);
                (restored, false)
            }
            Some(Undo::Reset { items, overflowed }) => (items, overflowed),
            _ => return,
        };
        let newer = std::mem::take(&mut self.items);
        let mut room = MAX_CITATION_ITEMS - newer.len();
        restored.retain(|item| {
            if newer.contains(item) {
                return true;
            }
            let restore = room > 0;
            room = room.saturating_sub(1);
            self.overflowed |= !restore;
            restore
        });
        self.overflowed |= overflowed;
        self.items = restored;
        self.add(newer);
        self.revision = self.revision.wrapping_add(1);
    }
}

pub struct SessionReferences {
    list: Arc<Mutex<List>>,
    writer: mpsc::SyncSender<Option<mpsc::SyncSender<io::Result<()>>>>,
}
impl Default for SessionReferences {
    fn default() -> Self {
        let list = Arc::new(Mutex::new(List::default()));
        let (writer, work) = mpsc::sync_channel::<Option<mpsc::SyncSender<io::Result<()>>>>(1);
        let state = Arc::clone(&list);
        std::thread::spawn(move || {
            while let Ok(reply) = work.recv() {
                let (path, observed, merge) = {
                    let current = state.recover_lock();
                    // A forgotten or disabled history replaces the file. Otherwise
                    // the writer adds only deliveries that are still waiting.
                    let merge = (!current.forget_failed).then(|| current.pending.clone());
                    (current.path.clone(), Arc::clone(&current.entries), merge)
                };
                let mut entries = (*observed).clone();
                let saved = save(path, &mut entries, merge);
                let mut current = state.recover_lock();
                if Arc::ptr_eq(&observed, &current.entries) && saved.is_ok() {
                    current.forget_failed = false;
                    current.pending.clear();
                    current.entries = Arc::new(entries);
                }
                drop(current);
                if let Some(reply) = reply {
                    let _ = reply.send(saved);
                }
            }
        });
        Self { list, writer }
    }
}
impl SessionReferences {
    pub fn lock(&self) -> std::sync::MutexGuard<'_, List> {
        self.list.recover_lock()
    }
    pub fn items(&self) -> Vec<ItemRef> {
        self.lock().items.clone()
    }
    pub fn record(
        &self,
        epoch: &Arc<()>,
        app: Option<&str>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
    ) {
        self.lock().record(epoch, app, document, items);
        let _ = self.writer.try_send(None);
    }
    /// Wait for the serialized writer without holding the memory/clipboard lock.
    pub fn flush(&self) -> io::Result<()> {
        let (reply, done) = mpsc::sync_channel(1);
        self.writer.send(Some(reply)).map_err(io::Error::other)?;
        done.recv().map_err(io::Error::other)?
    }
    pub fn flush_timeout(&self, timeout: std::time::Duration) -> io::Result<()> {
        let (reply, done) = mpsc::sync_channel(1);
        self.writer.try_send(Some(reply)).map_err(io::Error::other)?;
        done.recv_timeout(timeout).map_err(io::Error::other)?
    }
    pub fn forget(&self) -> io::Result<()> {
        self.lock().forget();
        self.flush()
    }
    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        self.lock().enabled = enabled;
        if enabled { Ok(()) } else { self.forget() }
    }
}

const MAX_BYTES: usize = 256 * 1024;
fn valid(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

/// Merge deliveries under the settings writer lock. Each process sees the
/// others' deliveries even when they cited into the same app and document.
fn save(path: Option<PathBuf>, entries: &mut Vec<RecentGroup>, merge: Option<Vec<RecentGroup>>) -> io::Result<()> {
    #[cfg(test)]
    tests::before_save(path.as_deref());
    let Some(path) = path else { return Ok(()) };
    let settings =
        (path.file_name().is_some_and(|name| name == "recents.json")).then(|| path.with_file_name("settings.json"));
    // During the desktop transition, share the settings lease so a pending
    // desktop save cannot put history back after consent was turned off.
    let _writer = settings
        .as_deref()
        .map(crate::settings::writer_lock)
        .transpose()
        .map_err(io::Error::other)?;
    let mut saved = SavedHistory::open(&path);
    if settings.as_deref().is_some_and(disabled) {
        entries.clear();
    } else if let Some(updates) = merge {
        *entries = std::mem::take(&mut saved.groups);
        if updates.is_empty() {
            return Ok(());
        }
        for update in updates.into_iter().rev() {
            merge_group(entries, update);
        }
    }
    saved.groups.clone_from(entries);
    if settings.as_deref().is_some_and(|path| !learning::enabled(path)) {
        saved.search.clear();
    }
    saved.save(&path)?;
    *entries = saved.groups;
    Ok(())
}

fn disabled(settings: &std::path::Path) -> bool {
    crate::settings::load(settings)
        .cites()
        .is_ok_and(|settings| !settings.portable.recent_citations())
}

/// Apply a saved privacy choice even when the app is closed. A later settings
/// save may have already turned history back on, so check again under its lease.
pub fn clear_disabled(settings: &std::path::Path) -> io::Result<()> {
    if disabled(settings) {
        // The citation being built is kept under the same switch.
        crate::picker::Drafts::beside(settings).save(&crate::picker::PickerDraft::default())?;
        crate::picker::PdfPlaces::beside(settings).forget()?;
    }
    let path = settings.with_file_name("recents.json");
    if !path.is_file() {
        return Ok(());
    }
    let _writer = crate::settings::writer_lock(settings).map_err(io::Error::other)?;
    let clear_groups = disabled(settings);
    let clear_search = !learning::enabled(settings);
    if !clear_groups && !clear_search {
        return Ok(());
    }
    let parsed = SavedHistory::read(&path);
    let mut changed = parsed.is_none();
    let mut history = parsed.unwrap_or_default();
    if clear_groups && !history.groups.is_empty() {
        history.groups.clear();
        changed = true;
    }
    if clear_search && !history.search.is_empty() {
        history.search.clear();
        changed = true;
    }
    if changed { history.save(&path) } else { Ok(()) }
}

/// Resolve current records, then source-added records, without repeating rows.
pub fn resolve<'a>(snapshot: &'a Snapshot, ids: &[ItemRef], include_added: bool) -> Vec<(&'a SnapshotObject, bool)> {
    resolve_with_added(snapshot, ids, if include_added { 3 } else { 0 })
}

pub(crate) fn resolve_with_added<'a>(
    snapshot: &'a Snapshot,
    ids: &[ItemRef],
    added_limit: usize,
) -> Vec<(&'a SnapshotObject, bool)> {
    let mut picked: Vec<_> = ids
        .iter()
        .filter_map(|id| snapshot.get(id))
        .filter(|object| matches!(object.object, LibraryObject::Record(_)))
        .take(3)
        .map(|object| (object, true))
        .collect();
    if added_limit != 0 {
        let mut added: Vec<_> = snapshot
            .objects()
            .iter()
            .filter_map(|object| {
                let LibraryObject::Record(record) = &object.object else {
                    return None;
                };
                let date = record.added_at.as_deref().and_then(ibis_core::contract::added_date)?;
                (!picked.iter().any(|(picked, _)| picked.object.id() == &record.id)).then_some((date, object.as_ref()))
            })
            .collect();
        added.sort_by(|(a, ar), (b, br)| b.cmp(a).then_with(|| ar.object.id().cmp(br.object.id())));
        picked.extend(added.into_iter().take(added_limit).map(|(_, object)| (object, false)));
    }
    picked
}
#[cfg(test)]
mod tests;

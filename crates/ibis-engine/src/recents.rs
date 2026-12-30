//! Bounded recent identities on disk.
use ibis_core::contract::picker::{PickerDetails, PickerHistoryDocument};
use ibis_core::contract::{Fingerprint, ItemRef, LibraryObject, Snapshot, SnapshotObject};
use ibis_os::sync::MutexExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

pub(crate) mod learning;

const MAX_GROUPS: usize = 20;
const MAX_RECENT: usize = 30;
const MAX_CITED: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecentGroup {
    pub app: String,
    pub document: Option<PickerHistoryDocument>,
    pub items: Vec<ItemRef>,
    /// At most one recent description per item, even without a named document.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    revisions: Vec<CitedVersion>,
    /// The last citations made there, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited: Vec<Cited>,
}

/// The app and document whose citations are offered again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DocumentScope {
    app: String,
    identity: String,
}

impl DocumentScope {
    /// None unless both are known.
    pub(crate) fn of(app: Option<&str>, document: Option<&PickerHistoryDocument>) -> Option<Self> {
        Some(Self {
            app: app.filter(|app| valid(app))?.to_owned(),
            identity: document.filter(|document| valid_document(document))?.identity.clone(),
        })
    }
}

/// A citation with its pages, to offer again where it was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cited {
    pub items: Vec<CitedItem>,
    pub keep_order: bool,
    pub at_ms: u64,
}

/// Each version can be remembered even when the whole citation cannot be repeated.
#[derive(Default)]
pub(crate) struct CitationCapture {
    pub repeat: Option<Cited>,
    pub revisions: Vec<CitedVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CitedItem {
    pub item: ItemRef,
    pub work: Fingerprint,
    pub details: PickerDetails,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CitedVersion {
    pub item: ItemRef,
    pub identity: Fingerprint,
    pub revision: crate::Revision,
    pub at_ms: u64,
}

/// Consult the private file only on a local review or its confirmation.
pub(crate) fn versions(settings: &Path) -> Vec<CitedVersion> {
    if !crate::settings::load(settings)
        .cites()
        .is_ok_and(|s| s.portable.recent_citations())
    {
        return Vec::new();
    }
    let mut versions: Vec<_> = SavedHistory::open(&file(settings))
        .groups
        .into_iter()
        .flat_map(|group| group.revisions)
        .collect();
    versions.sort_by_key(|entry| std::cmp::Reverse(entry.at_ms));
    let mut seen = HashSet::new();
    versions.retain(|entry| seen.insert(entry.item.clone()));
    versions
}

impl Cited {
    fn valid(&self) -> bool {
        !self.items.is_empty() && self.items.len() <= MAX_RECENT && self.items.iter().all(|kept| valid(&kept.item.key))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedHistory {
    #[serde(default)]
    generation: u64,
    groups: Vec<RecentGroup>,
    search: Vec<learning::Citation>,
}

impl SavedHistory {
    fn open(path: &Path) -> Self {
        Self::read(path).unwrap_or_default()
    }

    fn read(path: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        let file = match ibis_os::paths::open_history(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Self::default()),
            result => result.ok()?,
        };
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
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
                && group.revisions.len() <= group.items.len()
                && group
                    .revisions
                    .iter()
                    .all(|entry| group.items.contains(&entry.item) && entry.revision.readable())
                && group.cited.len() <= MAX_CITED
                && group.cited.iter().all(Cited::valid)
        });
        (valid_groups && saved.search.iter().all(learning::Citation::valid)).then_some(saved)
    }

    fn save(&mut self, path: &Path) -> io::Result<()> {
        let mut text = serde_json::to_string(self)?;
        while text.len() > MAX_BYTES {
            if let Some(group) = self.groups.iter_mut().rev().find(|group| !group.revisions.is_empty()) {
                group.revisions.clear();
                text = serde_json::to_string(self)?;
                continue;
            }
            let cited = self.groups.iter_mut().rev().find(|group| !group.cited.is_empty());
            if let Some(group) = cited {
                group.cited.pop();
            } else if self.search.pop().is_none() {
                self.groups.pop();
            }
            text = serde_json::to_string(self)?;
        }
        prepare(path)?;
        crate::settings::backup::save(path, &text, true)?;
        #[cfg(windows)]
        if let Some(settings) = ibis_os::paths::settings_file()
            && file(&settings) == path
        {
            remove_roaming(path, &settings.with_file_name("recents.json"))?;
        }
        Ok(())
    }
}

#[cfg(any(windows, test))]
fn remove_roaming(local: &Path, roaming: &Path) -> io::Result<()> {
    if local != roaming
        && roaming.symlink_metadata().is_ok_and(|file| file.is_file())
        && ibis_sources::real_path(local)? != ibis_sources::real_path(roaming)?
    {
        fs::remove_file(roaming)?;
    }
    Ok(())
}

pub(crate) fn file(settings: &Path) -> PathBuf {
    #[cfg(windows)]
    if std::env::var_os("IBIS_CONFIG_DIR").is_none()
        && ibis_os::paths::settings_file().as_deref() == Some(settings)
        && let Some(profile) = ibis_os::paths::local_profile()
    {
        return profile.join("recents.json");
    }
    settings.with_file_name("recents.json")
}

// Only while holding the settings writer lock. AtomicFile numbers its staging files from 1.
fn prepare(path: &Path) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(number) = name.to_str().and_then(|name| name.strip_prefix("recents.json.tmp-"))
            && let Ok(index @ 1..=1000) = number.parse::<u16>()
            && index.to_string() == number
        {
            fs::remove_file(entry.path())?;
        }
    }
    match ibis_os::paths::open_history(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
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

// A newer delivery supersedes this item's version in every app, even if
// it had no readable version. Keep the other apps' repeat lists intact.
fn forget_versions(groups: &mut [RecentGroup], items: &HashSet<ItemRef>) {
    for group in groups {
        group.revisions.retain(|entry| !items.contains(&entry.item));
    }
}

fn merge_group(groups: &mut Vec<RecentGroup>, mut update: RecentGroup) {
    if let Some(at) = groups.iter().position(|group| group.scope() == update.scope()) {
        let before = groups.remove(at);
        for item in before.items {
            if update.items.len() == MAX_RECENT {
                break;
            }
            if !update.items.contains(&item) {
                update.items.push(item);
            }
        }
        for old in before.revisions {
            if update.items.contains(&old.item) && !update.revisions.iter().any(|entry| entry.item == old.item) {
                update.revisions.push(old);
            }
        }
        for cited in before.cited {
            let again = |kept: &Cited| (&kept.items, kept.keep_order) == (&cited.items, cited.keep_order);
            if update.cited.len() < MAX_CITED && !update.cited.iter().any(again) {
                update.cited.push(cited);
            }
        }
    }
    groups.insert(0, update);
    groups.truncate(MAX_GROUPS);
}

pub(crate) fn valid_document(document: &PickerHistoryDocument) -> bool {
    valid(&document.name)
        && !document.name.contains(['/', '\\'])
        && !document.name.chars().any(ibis_core::model::is_hidden)
        && document.identity.len() == 64
        && document.identity.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Debug, Default, Clone)]
struct Pending {
    groups: Vec<RecentGroup>,
    // Invalidation includes items beyond the 30 that fit in a recent list.
    superseded: HashSet<ItemRef>,
}

#[derive(Debug, Default)]
pub struct List {
    path: Option<PathBuf>,
    entries: Arc<Vec<RecentGroup>>,
    enabled: bool,
    pub forget_failed: bool,
    epoch: Arc<u64>,
    settings: Option<PathBuf>,
    /// Grouped deliveries from this run, without the groups read from disk.
    opening: Vec<RecentGroup>,
    /// Only the deliveries that have yet to be merged into the on-disk history.
    pending: Pending,
}

impl List {
    pub fn open(path: PathBuf, enabled: bool) -> Self {
        let saved = SavedHistory::open(&path);
        let entries = if enabled { saved.groups } else { Vec::new() };
        Self {
            epoch: Arc::new(saved.generation),
            settings: Some(path.with_file_name("settings.json")),
            path: Some(path),
            entries: Arc::new(entries),
            enabled,
            forget_failed: !enabled,
            ..Self::default()
        }
    }
    pub(crate) fn beside(settings: &Path, enabled: bool) -> Self {
        let mut list = Self::open(file(settings), enabled);
        list.settings = Some(settings.to_owned());
        list
    }

    pub(crate) fn refresh(&mut self) -> bool {
        let Some(saved) = self.path.as_deref().and_then(SavedHistory::read) else {
            return false;
        };
        let changed = *self.epoch != saved.generation;
        if changed || self.pending.groups.is_empty() && !self.forget_failed {
            self.adopt(saved);
        }
        changed
    }

    fn adopt(&mut self, saved: SavedHistory) {
        if *self.epoch != saved.generation {
            self.epoch = Arc::new(saved.generation);
            self.opening.clear();
        }
        self.entries = Arc::new(if self.enabled { saved.groups } else { Vec::new() });
        self.pending = Pending::default();
        self.forget_failed = false;
    }

    pub fn epoch(&self) -> Arc<u64> {
        Arc::clone(&self.epoch)
    }
    #[cfg(test)]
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

    pub(crate) fn cited(&self, document: Option<&DocumentScope>) -> Vec<Cited> {
        let Some(document) = document else {
            return Vec::new();
        };
        let scope = (document.app.as_str(), Some(document.identity.as_str()));
        let group = self.entries.iter().find(|group| group.scope() == scope);
        group.map(|group| group.cited.clone()).unwrap_or_default()
    }

    pub(crate) fn opening_groups(&self) -> Vec<RecentGroup> {
        self.opening.clone()
    }

    pub(crate) fn consent(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.forget();
        self.forget_failed = !enabled;
    }

    fn forget(&mut self) {
        self.epoch = Arc::new(*self.epoch);
        self.entries = Arc::default();
        self.opening.clear();
        self.pending = Pending::default();
        self.forget_failed = true;
    }
    pub(crate) fn record(
        &mut self,
        epoch: &Arc<u64>,
        app: Option<&str>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
        capture: Option<CitationCapture>,
    ) {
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
        let document = document.filter(|document| valid_document(document));
        let CitationCapture { repeat, mut revisions } = capture.unwrap_or_default();
        let mut seen = HashSet::new();
        revisions.retain(|entry| recent.contains(&entry.item) && seen.insert(entry.item.clone()));
        let update = RecentGroup {
            revisions,
            app: app.into(),
            document: document.cloned(),
            cited: repeat
                .filter(|citation| document.is_some() && citation.valid())
                .into_iter()
                .collect(),
            items: recent,
        };
        let delivered: HashSet<_> = items.iter().filter(|item| valid(&item.key)).cloned().collect();
        // Bound the backlog if the writer stalls. Beyond the limit the merge
        // discards old version hints rather than suggesting a stale reference.
        if self.pending.superseded.len() <= crate::MAX_CITATION_ITEMS {
            self.pending.superseded.extend(delivered.iter().cloned());
        }
        for groups in [
            Arc::make_mut(&mut self.entries),
            &mut self.opening,
            &mut self.pending.groups,
        ] {
            forget_versions(groups, &delivered);
            merge_group(groups, update.clone());
        }
    }
}

#[derive(Clone)]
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
                let (paths, observed, generation, merge) = {
                    let current = state.recover_lock();
                    // A forgotten or disabled history replaces the file. Otherwise
                    // the writer adds only deliveries that are still waiting.
                    let merge = (!current.forget_failed).then(|| current.pending.clone());
                    let paths = current.path.clone().zip(current.settings.clone());
                    (paths, Arc::clone(&current.entries), *current.epoch, merge)
                };
                let saved = save(paths, generation, merge).map(|history| {
                    let mut current = state.recover_lock();
                    if let Some(history) = history.filter(|_| Arc::ptr_eq(&observed, &current.entries)) {
                        current.adopt(history);
                    }
                });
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
    pub(crate) fn record(
        &self,
        epoch: &Arc<u64>,
        app: Option<&str>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
        capture: Option<CitationCapture>,
    ) {
        self.lock().record(epoch, app, document, items, capture);
        let _ = self.writer.try_send(None);
    }
    /// Wait for the serialized writer without holding the memory/clipboard lock.
    pub fn flush(&self) -> io::Result<()> {
        let (reply, done) = mpsc::sync_channel(1);
        self.writer.send(Some(reply)).map_err(io::Error::other)?;
        done.recv().map_err(io::Error::other)?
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
fn save(
    paths: Option<(PathBuf, PathBuf)>,
    generation: u64,
    merge: Option<Pending>,
) -> io::Result<Option<SavedHistory>> {
    let Some((path, settings)) = paths else { return Ok(None) };
    #[cfg(test)]
    tests::before_save(Some(&path));
    if merge.is_none() {
        crate::picker::Drafts::beside(&settings).forget_repeats(generation)?;
    }
    let _writer = crate::settings::writer_lock(&settings).map_err(io::Error::other)?;
    let mut saved = SavedHistory::read(&path).unwrap_or(SavedHistory {
        generation,
        ..Default::default()
    });
    // A newer generation satisfies a pending clear too.
    if saved.generation != generation {
        return Ok(Some(saved));
    }
    if let Some(updates) = merge.filter(|_| !disabled(&settings)) {
        if updates.groups.is_empty() {
            return Ok(Some(saved));
        }
        // Clear old entries before merging any pending groups. A single batch
        // can contain the same item in two apps but only one latest version.
        if updates.superseded.len() > crate::MAX_CITATION_ITEMS {
            for group in &mut saved.groups {
                group.revisions.clear();
            }
        } else {
            forget_versions(&mut saved.groups, &updates.superseded);
        }
        for update in updates.groups.into_iter().rev() {
            merge_group(&mut saved.groups, update);
        }
    } else {
        saved.groups.clear();
        saved.generation = generation.wrapping_add(1);
    }
    if !learning::enabled(&settings) {
        saved.search.clear();
    }
    saved.save(&path)?;
    Ok(Some(saved))
}

pub(crate) fn disabled(settings: &std::path::Path) -> bool {
    crate::settings::load(settings)
        .cites()
        .is_ok_and(|settings| !settings.portable.recent_citations())
}

/// The setting was saved even though removing the history failed.
pub fn clear_failure(off: bool) -> String {
    use crate::catalogue::say;
    let step = say(None, "settings-clear-history", &[]);
    let detail = if off {
        say(None, "home-history-off", &[])
    } else {
        String::new()
    };
    say(None, "maintenance-step-failed", &[("step", &step), ("detail", &detail)])
}

/// Stands from before history is turned off until what was kept is gone.
fn owed(settings: &Path) -> PathBuf {
    settings.with_file_name("clearing")
}

pub(crate) fn owe_clearing(settings: &Path) -> io::Result<()> {
    std::fs::File::create(owed(settings))?.sync_all()
}

/// Finish a clearing that was stopped midway. Every start of Ibis asks, a
/// command too, so without one it costs only the question.
pub fn finish_clearing(settings: &Path) {
    if owed(settings).exists() {
        // What can't be cleared now is still owed at the next start.
        let _ = clear_disabled(settings);
    }
}

/// Apply a saved privacy choice even when the app is closed. A later settings
/// save may have already turned history back on, so check again under its lease.
pub fn clear_disabled(settings: &std::path::Path) -> io::Result<()> {
    let mut cleanup = Ok(());
    let off = disabled(settings);
    if off {
        cleanup = crate::picker::Drafts::beside(settings)
            .clear()
            .and(crate::picker::PdfPlaces::beside(settings).forget())
            .and(
                crate::write::Proposals::beside(settings)
                    .forget_history()
                    .map_err(|_| io::Error::other("logbook")),
            );
    }
    let _writer = crate::settings::writer_lock(settings).map_err(io::Error::other)?;
    let loaded = crate::settings::load(settings);
    let saved = &loaded.cites().map_err(|_| io::ErrorKind::InvalidData)?.portable;
    clear_locked(settings, !saved.recent_citations(), !saved.learn_search()).and(cleanup)?;
    // Turned off since the first look: only the groups are gone, the rest is still owed.
    if off == !saved.recent_citations() {
        match std::fs::remove_file(owed(settings)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => (),
        }
    }
    Ok(())
}

/// The caller owns the settings writer lock.
pub(crate) fn clear_locked(settings: &Path, clear_groups: bool, clear_search: bool) -> io::Result<()> {
    if !clear_groups && !clear_search {
        return Ok(());
    }
    let path = file(settings);
    prepare(&path)?;
    if !path.try_exists()? {
        return Ok(());
    }
    let parsed = SavedHistory::read(&path);
    let mut changed = parsed.is_none();
    let mut history = parsed.unwrap_or_default();
    if clear_groups && !history.groups.is_empty() {
        history.groups.clear();
        history.generation = history.generation.wrapping_add(1);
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

/// Snapshots are sorted by identity. Use the bibliography only for order,
/// and take the records themselves from the same snapshot as the search.
pub(crate) fn last_in_file<'a>(
    engine: &crate::Engine,
    library: &crate::LibraryInfo,
    snapshot: &'a Snapshot,
) -> Option<(String, Vec<&'a SnapshotObject>)> {
    if library.objects == 0 || !library.capabilities.contains(&crate::SourceCapability::OriginalEntries) {
        return None;
    }
    let path = engine.file_path(&library.id).ok()??;
    let text = crate::write::bib::read(&path).ok()?;
    let bib = ibis_sources::bibtex_edit::BibFile::for_adding(&text).ok()?;
    let mut last = Vec::new();
    for entry in bib.entries().iter().rev() {
        let Some(id) = snapshot.unique_key_owner(&entry.key) else {
            continue;
        };
        if id.library == library.id && !last.contains(&id) {
            last.push(id);
            if last.len() == 5 {
                break;
            }
        }
    }
    let rows = last.into_iter().rev().filter_map(|id| snapshot.get(id)).collect();
    Some((path.file_stem()?.to_string_lossy().into_owned(), rows))
}

#[cfg(test)]
mod tests;

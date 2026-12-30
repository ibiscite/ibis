//! The words of changes made while Citation history is off. They are in memory
//! alone, never on the disk. Ibis's background process has them and they end
//! with it. A writing app's command ends at once, so it hands its words over
//! and asks for them again.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Each with its size.
type Held = BTreeMap<PathBuf, (Change, usize)>;
static HELD: Mutex<Held> = Mutex::new(BTreeMap::new());
/// As much as all of them may take. Then the oldest goes, and with it its Undo.
const MOST: usize = 64 * 1024 * 1024;
static KEEPER: OnceLock<Box<dyn Keeper>> = OnceLock::new();
/// Changes whose words the background process doesn't have. It never gets them later.
static GONE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
/// Changes whose words end with this command, because no open Ibis app has them.
static ENDING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
/// The open Ibis apps that the background process serves. Without one it ends
/// a minute after the last command.
static APPS: AtomicUsize = AtomicUsize::new(0);

/// An open Ibis app. While it is, the background process stays, and the words in it.
pub(crate) struct App(());

impl App {
    pub fn open() -> Self {
        APPS.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        APPS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The way to the words in Ibis's background process. Without that process
/// they are in this one alone.
pub trait Keeper: Send + Sync {
    /// The changes in this folder whose words it has.
    fn names(&self, folder: &Path) -> std::io::Result<Vec<PathBuf>>;
    fn words(&self, name: &Path) -> std::io::Result<Option<String>>;
    /// None lets them go. Whether an open Ibis app has them now.
    fn keep(&self, name: &Path, words: Option<String>) -> std::io::Result<bool>;
}

/// For a process that isn't the background process.
pub fn keep_with(keeper: Box<dyn Keeper>) {
    let _ = KEEPER.set(keeper);
}

/// The background process itself.
pub struct Here;

impl Keeper for Here {
    fn names(&self, folder: &Path) -> std::io::Result<Vec<PathBuf>> {
        let held = held();
        Ok(held
            .keys()
            .filter(|name| name.parent() == Some(folder))
            .cloned()
            .collect())
    }

    fn words(&self, name: &Path) -> std::io::Result<Option<String>> {
        let words = held().get(name).map(|(change, _)| serde_json::to_string(change));
        Ok(words.transpose()?)
    }

    fn keep(&self, name: &Path, words: Option<String>) -> std::io::Result<bool> {
        let change = words.as_deref().map(serde_json::from_str).transpose()?;
        put(name.to_owned(), change);
        Ok(APPS.load(Ordering::Relaxed) > 0)
    }
}

fn held() -> MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A record has two names, and its words one.
fn name(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    Some(path.with_file_name(name.strip_prefix(OPEN).unwrap_or(name)))
}

/// The names of the records beside `name`.
fn records(name: &Path) -> BTreeSet<PathBuf> {
    let entries = name.parent().and_then(|folder| std::fs::read_dir(folder).ok());
    let entries = entries.into_iter().flatten().flatten();
    entries.filter_map(|entry| self::name(&entry.path())).collect()
}

fn put(name: PathBuf, change: Option<Change>) {
    let records = records(&name);
    let mut held = held();
    // The words go with their record.
    held.retain(|path, _| path.parent() != name.parent() || records.contains(path));
    held.remove(&name);
    let Some(change) = change else { return };
    let size = serde_json::to_vec(&change).map_or(usize::MAX, |words| words.len());
    if size > MOST {
        return;
    }
    let oldest = |held: &Held| {
        let made = |path: &PathBuf| std::fs::metadata(path).and_then(|record| record.modified()).ok();
        held.keys().min_by_key(|path| made(path)).cloned()
    };
    while held.values().map(|(_, size)| size).sum::<usize>() > MOST - size {
        let Some(path) = oldest(&held) else { break };
        held.remove(&path);
    }
    held.insert(name, (change, size));
}

fn ending() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    ENDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether an open Ibis app has the words of this record, for the next command.
pub(super) fn lasts(path: &Path) -> bool {
    match KEEPER.get() {
        Some(_) => name(path).is_some_and(|name| !ending().contains(&name)),
        None => APPS.load(Ordering::Relaxed) > 0,
    }
}

pub(super) fn keep(path: &Path, record: &Record) {
    let Some(name) = name(path) else { return };
    let change = record.edits().any(|(edit, _)| edit.has_way_back()).then(|| {
        let mut change = record.change.clone();
        let sides = change.steps.iter_mut().flat_map(|step| &mut step.edits);
        for text in sides.flat_map(|edit| edit.before.iter_mut().chain(&mut edit.after)) {
            text.bytes = None;
        }
        change
    });
    if let Some(keeper) = KEEPER.get() {
        let words = change.as_ref().and_then(|change| serde_json::to_string(change).ok());
        if !keeper.keep(&name, words).unwrap_or(false) && change.is_some() {
            ending().insert(name.clone());
        } else {
            ending().remove(&name);
        }
    }
    put(name, change);
}

/// Take over the words of `name` that only the background process has.
fn fetch(name: &Path) {
    let Some(keeper) = KEEPER.get() else { return };
    let mut gone = GONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if gone.contains(name) || held().contains_key(name) {
        return;
    }
    let Some(folder) = name.parent() else { return };
    // Look at the folder first. A change made after that is asked for later.
    let here = records(name);
    let theirs = match keeper.names(folder) {
        Ok(theirs) => theirs,
        // Nothing runs there, so the words ended with it.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => vec![],
        // It may answer the next time.
        Err(_) => return,
    };
    gone.extend(here.into_iter().filter(|name| !theirs.contains(name)));
    if !theirs.iter().any(|held| held == name) {
        gone.insert(name.to_owned());
        return;
    }
    let Ok(words) = keeper.words(name) else { return };
    match words.and_then(|words| serde_json::from_str(&words).ok()) {
        Some(change) => put(name.to_owned(), Some(change)),
        None => _ = gone.insert(name.to_owned()),
    }
}

/// Whether `words` are of the change on the disk, spot by spot.
fn of_the_same(record: &Change, words: &Change) -> bool {
    let spots = |change: &Change| -> Vec<Vec<String>> {
        let steps = change.steps.iter();
        steps
            .map(|step| step.edits.iter().map(|edit| edit.spot.clone()).collect())
            .collect()
    };
    spots(record) == spots(words)
}

/// Give `record` back the words that are still in memory.
pub(super) fn give(path: &Path, record: &mut Record) {
    let Some(name) = name(path) else { return };
    if record
        .edits()
        .any(|(edit, state)| state.stands() && !edit.has_way_back())
    {
        fetch(&name);
    }
    let held = held();
    let Some((change, _)) = held.get(&name).filter(|(words, _)| of_the_same(&record.change, words)) else {
        return;
    };
    record.private = true;
    record.change.title.clone_from(&change.title);
    record.change.undo.clone_from(&change.undo);
    record.change.renamed.clone_from(&change.renamed);
    let steps = record.change.steps.iter_mut().zip(&change.steps).zip(&record.states);
    for ((step, held), states) in steps {
        for (at, state) in states.iter().enumerate() {
            if offered(step, state) {
                step.edits[at].clone_from(&held.edits[at]);
            }
        }
    }
}

/// As after a restart.
#[cfg(test)]
pub(crate) fn end() {
    held().clear();
}

#[cfg(test)]
pub(crate) fn any() -> bool {
    !held().is_empty()
}

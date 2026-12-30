//! The words of changes made while Citation history is off. They are in memory
//! alone, never on the disk. Ibis's background process has them and they end
//! with it. A writing app's command ends at once, so it hands its words over
//! and asks for them again.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

static HELD: Mutex<BTreeMap<PathBuf, Change>> = Mutex::new(BTreeMap::new());
static KEEPER: OnceLock<Box<dyn Keeper>> = OnceLock::new();
/// Changes whose words the background process doesn't have. It never gets them later.
static GONE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The way to the words in Ibis's background process. Without that process
/// they are in this one alone.
pub trait Keeper: Send + Sync {
    /// The changes in this folder whose words it has.
    fn names(&self, folder: &Path) -> std::io::Result<Vec<PathBuf>>;
    fn words(&self, name: &Path) -> std::io::Result<Option<String>>;
    /// None lets them go.
    fn keep(&self, name: &Path, words: Option<String>) -> std::io::Result<()>;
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
        Ok(held().get(name).map(serde_json::to_string).transpose()?)
    }

    fn keep(&self, name: &Path, words: Option<String>) -> std::io::Result<()> {
        let change = words.as_deref().map(serde_json::from_str).transpose()?;
        put(name.to_owned(), change);
        Ok(())
    }
}

fn held() -> MutexGuard<'static, BTreeMap<PathBuf, Change>> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A record has two names, and its words one.
fn name(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    Some(path.with_file_name(name.strip_prefix(OPEN).unwrap_or(name)))
}

fn put(name: PathBuf, change: Option<Change>) {
    let mut held = held();
    // The words go with their record.
    held.retain(|path, _| {
        let open = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| format!("{OPEN}{name}"));
        path.exists() || open.is_some_and(|open| path.with_file_name(open).exists())
    });
    match change {
        Some(change) => held.insert(name, change),
        None => held.remove(&name),
    };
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
        if let Err(error) = keeper.keep(&name, words) {
            ibis_os::sync::log(format_args!("words for Undo stay in this process: {error}"));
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
    let here: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| self::name(&entry.ok()?.path()))
        .collect();
    let theirs = keeper.names(folder).unwrap_or_default();
    gone.extend(here.into_iter().filter(|name| !theirs.contains(name)));
    if theirs.iter().any(|held| held == name)
        && let Ok(Some(words)) = keeper.words(name)
        && let Ok(change) = serde_json::from_str(&words)
    {
        put(name.to_owned(), Some(change));
    } else {
        gone.insert(name.to_owned());
    }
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
    let Some(change) = held.get(&name) else { return };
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

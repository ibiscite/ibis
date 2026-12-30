//! The words of changes made while Citation history is off. They are in this
//! process alone and end with it, and Undo of an edit or a removal with them.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

static HELD: Mutex<BTreeMap<PathBuf, Change>> = Mutex::new(BTreeMap::new());

/// A record has two names, and its words one.
fn name(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    Some(path.with_file_name(name.strip_prefix(OPEN).unwrap_or(name)))
}

pub(super) fn keep(path: &Path, record: &Record) {
    let Some(name) = name(path) else { return };
    let mut held = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // The words go with their record.
    held.retain(|path, _| {
        let open = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| format!("{OPEN}{name}"));
        path.exists() || open.is_some_and(|open| path.with_file_name(open).exists())
    });
    if !record.edits().any(|(edit, _)| edit.has_way_back()) {
        held.remove(&name);
        return;
    }
    let mut change = record.change.clone();
    let sides = change.steps.iter_mut().flat_map(|step| &mut step.edits);
    for text in sides.flat_map(|edit| edit.before.iter_mut().chain(&mut edit.after)) {
        text.bytes = None;
    }
    held.insert(name, change);
}

/// Give `record` back the words that this process still has.
pub(super) fn give(path: &Path, record: &mut Record) {
    let Some(name) = name(path) else { return };
    let held = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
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
    HELD.lock().unwrap().clear();
}

#[cfg(test)]
pub(crate) fn any() -> bool {
    !HELD.lock().unwrap().is_empty()
}

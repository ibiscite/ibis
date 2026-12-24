//! Undo in Word and Writer brings the citations back and leaves the stored
//! preferences, so the document then names a style its citations no longer
//! have. The Word pane remembers which citations had which preferences while
//! it is open. A command is a program of its own, so it remembers in a file,
//! as digests: neither the document's name nor its text is in it.
use super::document::Snapshot;
use ibis_os::atomic_file::AtomicFile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};

/// The documents remembered, each by its preferences: Zotero puts an id of the
/// document in them.
const KEPT: usize = 50;

#[derive(Serialize, Deserialize)]
struct Styled {
    /// The digest of the preferences the document stores now.
    stored: String,
    /// The preferences earlier citations had, by the digest of the citations.
    sides: BTreeMap<String, String>,
}

/// The preferences the document's citations have now: those it stores, unless
/// an Undo took the citations back to earlier ones.
pub(super) fn current(snapshot: &Snapshot) -> Option<String> {
    let stored = snapshot.prefs.as_ref()?;
    let digest = digest(stored);
    load()
        .into_iter()
        .find(|styled| styled.stored == digest)
        .and_then(|mut styled| styled.sides.remove(&state(snapshot)))
        .or_else(|| Some(stored.clone()))
}

/// Remembers that the citations in `before` had the preferences `old`, now that
/// the document stores `new`. Failing to is no reason to fail a finished change.
pub(super) fn remember(before: &Snapshot, old: &str, new: &str, changed: bool) {
    let mut all = load();
    let mut sides = BTreeMap::new();
    // Citations that look the same in both styles cannot tell which one is back.
    if changed {
        let stored = before.prefs.as_deref().map(digest);
        if let Some(styled) = all.iter().find(|styled| Some(&styled.stored) == stored.as_ref()) {
            sides.clone_from(&styled.sides);
        }
        sides.insert(state(before), old.to_owned());
    }
    let stored = digest(new);
    all.retain(|styled| styled.stored != stored);
    all.push(Styled { stored, sides });
    all.drain(..all.len().saturating_sub(KEPT));
    let Some(path) = path() else { return };
    let _ = path.parent().map(std::fs::create_dir_all);
    if let Ok(bytes) = serde_json::to_vec(&all) {
        let _ = AtomicFile::new(&path, &bytes).and_then(AtomicFile::replace_unflushed);
    }
}

fn load() -> Vec<Styled> {
    path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn state(snapshot: &Snapshot) -> String {
    let citations: Vec<_> = (snapshot.fields.iter())
        .map(|field| (field.code.trim(), field.text.as_str()))
        .collect();
    digest(&serde_json::to_string(&citations).unwrap_or_default())
}

fn digest(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(not(test))]
fn path() -> Option<PathBuf> {
    // A throwaway profile keeps everything in its own folder.
    let folder = if ibis_os::paths::test_profile() {
        ibis_os::paths::config_dir()
    } else {
        ibis_sources::identity::cache_dir()
    };
    Some(folder?.join("citation-styles.json"))
}

#[cfg(test)]
fn path() -> Option<PathBuf> {
    thread_local!(static FOLDER: tempfile::TempDir = tempfile::tempdir().unwrap());
    Some(FOLDER.with(|folder| folder.path().join("citation-styles.json")))
}

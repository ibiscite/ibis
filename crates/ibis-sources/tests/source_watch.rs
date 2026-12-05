//! The real platform watcher, using synthetic files only.
#![cfg(test)]
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use ibis_core::contract::{LibraryObject, Record};
use ibis_sources::LoadedLibrary;
fn records(library: &LoadedLibrary) -> Vec<&Record> {
    library
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        })
        .collect()
}
use ibis_sources::{SourceError, SourceWatch};

fn next(rx: &Receiver<Result<LoadedLibrary, SourceError>>) -> Result<LoadedLibrary, SourceError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .unwrap_or_else(|| panic!("watcher did not settle before the deadline"));
        match rx
            .recv_timeout(remaining)
            .unwrap_or_else(|e| panic!("watcher did not report: {e}"))
        {
            Err(SourceError::Changing) => continue,
            result => return result,
        }
    }
}

#[test]
fn interrupted_writes_replacements_deletion_and_empty_files() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("références synthetic.bib");
    std::fs::write(&path, "@misc{old, title={Old}}").unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = mpsc::channel();
    let _watch = SourceWatch::new(&path, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let initial = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(records(&initial).len(), 1);
    // A settled save with a damaged entry loads as an open would: the rest
    // loads and the damaged entry warns. Two identical reads rule out a save
    // still being written.
    std::fs::write(&path, "@misc{kept}\n@misc{partial, title={Unclosed}").unwrap_or_else(|e| panic!("{e}"));
    let damaged = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(records(&damaged)[0].citation_keys[0].value, "kept");
    assert_eq!(damaged.warnings.len(), 1);
    let replacement = dir.path().join("replacement.tmp");
    std::fs::write(&replacement, "@misc{new, title={New}}").unwrap_or_else(|e| panic!("{e}"));
    // Exercise overwrite on Windows as well as Unix, as an editor save does.
    std::fs::rename(&replacement, &path).unwrap_or_else(|e| panic!("{e}"));
    let loaded = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(records(&loaded)[0].citation_keys[0].value, "new");
    assert_eq!(records(&loaded)[0].id.library, records(&initial)[0].id.library);
    std::fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(next(&rx), Err(SourceError::Missing)));
    std::fs::write(&path, "").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(next(&rx).map(|l| records(&l).len()), Ok(0));
    std::fs::write(&path, [0xff]).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(next(&rx), Err(SourceError::Unreadable)));
}

#[test]
#[allow(clippy::disallowed_methods)]
fn changes_before_watch_registration_are_still_loaded_even_at_the_same_size() {
    use ibis_sources::load_file_snapshot;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("library.bib");
    std::fs::write(&path, "@misc{old}").unwrap_or_else(|e| panic!("{e}"));
    let (_, snapshot) = load_file_snapshot(&path, &|| false).unwrap_or_else(|e| panic!("{e}"));
    let modified = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&path, "@misc{new}").unwrap_or_else(|e| panic!("{e}"));
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|f| f.set_modified(modified))
        .unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = mpsc::channel();
    let _watch = SourceWatch::with_snapshot(&path, snapshot, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("new".into())
    );
}

#[test]
fn json_reloads_retain_failed_snapshot_and_accept_stable_empty_array() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let path = dir.path().join("synthetic.json");
    std::fs::write(&path, r#"[{"id":"old","type":"book"}]"#).unwrap_or_else(|error| panic!("{error}"));
    let (tx, rx) = mpsc::channel();
    let _watch = SourceWatch::new(&path, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|error| panic!("{error}"));
    let first = next(&rx).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(records(&first).len(), 1);
    std::fs::write(&path, "[{\"id\":").unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(next(&rx).err(), Some(SourceError::Incomplete));
    assert_eq!(records(&first).len(), 1);
    let replacement = dir.path().join("replacement.tmp");
    std::fs::write(&replacement, r#"[{"id":"new","type":"book"}]"#).unwrap_or_else(|error| panic!("{error}"));
    std::fs::rename(replacement, &path).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        records(&next(&rx).unwrap_or_else(|error| panic!("{error}")))[0].id.key,
        "record:new"
    );
    std::fs::write(&path, "[]").unwrap_or_else(|error| panic!("{error}"));
    assert!(records(&next(&rx).unwrap_or_else(|error| panic!("{error}"))).is_empty());
}

/// The stress-test regression: a library opened with one damaged entry kept
/// its first snapshot forever, because every later reload refused the damage.
#[test]
fn a_library_opened_with_one_damaged_entry_keeps_refreshing() {
    use ibis_sources::{load_file, load_file_snapshot, reload_file};
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("synthetic.bib");
    let library = |title: &str| {
        format!(
            "@book{{first,title={{{title}}},author={{Avery Researcher}}}}\n\
             @book{{broken,title={{Unclosed\n\
             @book{{second,title={{Other Synthetic Work}}}}\n"
        )
    };
    let original = library("Synthetic Lantern");
    std::fs::write(&path, &original).unwrap_or_else(|e| panic!("{e}"));
    let save = |text: &str| {
        // An editor's atomic save: write beside, then rename over.
        let temporary = dir.path().join("synthetic.bib.tmp");
        std::fs::write(&temporary, text).unwrap_or_else(|e| panic!("{e}"));
        std::fs::rename(&temporary, &path).unwrap_or_else(|e| panic!("{e}"));
    };
    let titles = |loaded: &LoadedLibrary| -> Vec<String> {
        records(loaded)
            .iter()
            .map(|record| record.csl["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let (initial, observation) = load_file_snapshot(&path, &|| false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(titles(&initial), ["Synthetic Lantern", "Other Synthetic Work"]);
    assert_eq!(initial.warnings.len(), 1);
    let (tx, rx) = mpsc::channel();
    let watch = SourceWatch::with_snapshot(&path, observation, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    // Unchanged bytes publish nothing.
    assert!(rx.recv_timeout(Duration::from_millis(900)).is_err());

    // A save far from the damage is picked up, keeping the same warning.
    save(&library("Synthetic Zebra"));
    let edited = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(titles(&edited), ["Synthetic Zebra", "Other Synthetic Work"]);
    assert_eq!(edited.warnings, initial.warnings);

    // Restoring the exact bytes it opened with gives the library it opened with.
    save(&original);
    let restored = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(restored.snapshot.fingerprints(), initial.snapshot.fingerprints());
    assert_eq!(restored.warnings, initial.warnings);

    // Failed I/O keeps reporting, and the damaged library recovers after it.
    std::fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(next(&rx).err(), Some(SourceError::Missing));
    save(&library("Synthetic Recovered"));
    let recovered = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(titles(&recovered), ["Synthetic Recovered", "Other Synthetic Work"]);
    assert_eq!(recovered.warnings, initial.warnings);

    // Close and reopen: an explicit Reload and a fresh open agree.
    drop(watch);
    let reloaded = reload_file(&path).unwrap_or_else(|e| panic!("{e}"));
    let reopened = load_file(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(reloaded.snapshot.fingerprints(), reopened.snapshot.fingerprints());
    assert_eq!(reloaded.warnings, reopened.warnings);
    assert_eq!(titles(&reloaded), ["Synthetic Recovered", "Other Synthetic Work"]);
}

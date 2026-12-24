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
fn a_recreated_directory_keeps_refreshing_and_can_be_closed_and_reopened() {
    let root = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let parent = root.path().join("selected");
    std::fs::create_dir(&parent).unwrap_or_else(|e| panic!("{e}"));
    let path = parent.join("synthetic.bib");
    std::fs::write(&path, "@misc{before}").unwrap_or_else(|e| panic!("{e}"));
    let watch = || {
        let (tx, rx) = mpsc::channel();
        let watch = SourceWatch::new(&path, move |result| {
            let _ = tx.send(result);
        })
        .unwrap_or_else(|e| panic!("{e}"));
        (watch, rx)
    };
    let (watcher, rx) = watch();
    assert_eq!(
        records(&next(&rx).unwrap_or_else(|e| panic!("{e}")))[0].citation_key(),
        Ok(Some("before"))
    );
    std::fs::remove_dir_all(&parent).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        next(&rx).is_err(),
        "keep the previously displayed references with a failure"
    );
    std::fs::create_dir(&parent).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&path, "@misc{restored}").unwrap_or_else(|e| panic!("{e}"));
    let until_key = |rx: &Receiver<_>, key: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let result = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("no refreshed {key}: {e}"));
            if let Ok(loaded) = result
                && records(&loaded)[0].citation_key() == Ok(Some(key))
            {
                assert_eq!(records(&loaded).len(), 1);
                break;
            }
        }
    };
    until_key(&rx, "restored");
    // Recovery alone is insufficient: a later save must still reach the picker.
    std::fs::write(&path, "@misc{later}").unwrap_or_else(|e| panic!("{e}"));
    until_key(&rx, "later");
    drop(watcher);
    let (watcher, rx) = watch();
    until_key(&rx, "later");
    std::fs::write(&path, "@misc{reopened}").unwrap_or_else(|e| panic!("{e}"));
    until_key(&rx, "reopened");
    drop(watcher);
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
fn change_bursts_publish_only_the_settled_contents() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("library.bib");
    std::fs::write(&path, "@misc{old}").unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let mut first_load = Some(paused);
    let _watch = SourceWatch::new(&path, move |result| {
        let loaded = result.is_ok();
        let _ = tx.send(result);
        // Hold the worker inside its first successful callback. File events
        // still arrive, but no intermediate write can be read or published,
        // even if this test thread is descheduled between writes.
        if loaded && let Some(paused) = first_load.take() {
            let _ = paused.recv();
        }
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(next(&rx).is_ok());
    for contents in ["", "@misc{partial,", "@misc{new}"] {
        std::fs::write(&path, contents).unwrap_or_else(|e| panic!("{e}"));
    }
    resume.send(()).unwrap_or_else(|e| panic!("{e}"));
    let loaded = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    let keys: Vec<_> = records(&loaded)
        .iter()
        .map(|r| r.citation_keys[0].value.as_str())
        .collect();
    assert_eq!(keys, ["new"]);
    // Native backends can deliver duplicate notifications later. A quiet
    // interval cannot establish their absence, so assert contents instead.
}

#[cfg(unix)]
#[test]
fn symlink_target_changes_and_retargeting_keep_reloading() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    for name in ["selected", "first", "second"] {
        std::fs::create_dir(dir.path().join(name)).unwrap_or_else(|e| panic!("{e}"));
    }
    let selected = dir.path().join("selected/library.bib");
    let first = dir.path().join("first/target.bib");
    let second = dir.path().join("second/target.bib");
    std::fs::write(&first, "@misc{first}").unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&second, "@misc{second}").unwrap_or_else(|e| panic!("{e}"));
    symlink(&first, &selected).unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = mpsc::channel();
    let _watch = SourceWatch::new(&selected, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("first".into())
    );
    std::fs::write(&first, "@misc{first_updated}").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("first_updated".into())
    );
    std::fs::remove_file(&selected).unwrap_or_else(|e| panic!("{e}"));
    symlink(&second, &selected).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("second".into())
    );
    std::fs::write(&first, "@misc{obsolete}").unwrap_or_else(|e| panic!("{e}"));
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    std::fs::write(&second, "@misc{second_updated}").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("second_updated".into())
    );
    std::fs::remove_file(&second).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(next(&rx).err(), Some(SourceError::Missing));
    std::fs::write(&second, "@misc{restored}").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("restored".into())
    );
}

#[test]
#[allow(clippy::disallowed_methods)]
fn changes_before_watch_registration_are_still_loaded_even_at_the_same_size() {
    use ibis_sources::load_file_snapshot;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("library.bib");
    std::fs::write(&path, "@misc{old}").unwrap_or_else(|e| panic!("{e}"));
    let (loaded, snapshot) = load_file_snapshot(&path, &|| false).unwrap_or_else(|e| panic!("{e}"));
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
    let _watch = SourceWatch::with_library(&path, Some(snapshot), loaded.snapshot, move |result| {
        let _ = tx.send(result.map(|(loaded, _)| loaded));
        None
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("new".into())
    );
}

#[test]
fn unavailable_reads_wait_for_events_instead_of_polling() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = dir.path().join("library.bib");
    std::fs::write(&path, "@misc{old}").unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = mpsc::channel();
    let watch = SourceWatch::new(&path, move |result| {
        let _ = tx.send(result);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let last_good = next(&rx).unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(next(&rx).err(), Some(SourceError::Missing));
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    assert_eq!(records(&last_good)[0].citation_keys[0].value, "old");
    std::fs::write(&path, "@misc{new}").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        next(&rx).map(|l| records(&l)[0].citation_keys[0].value.clone()),
        Ok("new".into())
    );
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    std::fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(next(&rx).err(), Some(SourceError::Missing));
    drop(watch);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(10)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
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
    let watch = SourceWatch::with_library(&path, Some(observation), initial.snapshot.clone(), move |result| {
        let _ = tx.send(result.map(|(loaded, _)| loaded));
        None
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

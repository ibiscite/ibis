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

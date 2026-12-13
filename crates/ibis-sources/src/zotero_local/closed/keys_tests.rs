use crate::zotero_local::closed::tests::{control, fixture, read_fixture};
use crate::zotero_local::closed::{ClosedSnapshot, private_copy::Store};
use std::path::Path;

fn read_only(dir: &Path, json: &str) {
    std::fs::create_dir_all(dir.join("better-bibtex")).unwrap_or_else(|_| panic!("synthetic folder"));
    std::fs::write(dir.join("better-bibtex").join("read-only.json"), json).unwrap_or_else(|_| panic!("synthetic keys"));
}

fn keys(snapshot: &ClosedSnapshot) -> Vec<Vec<String>> {
    snapshot
        .libraries
        .iter()
        .flat_map(|library| &library.items)
        .map(|item| item.data.better_bibtex_keys.clone())
        .collect()
}

fn read(dir: &Path) -> ClosedSnapshot {
    read_fixture(dir).unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(unix)]
#[test]
fn better_bibtex_files_that_cannot_be_copied_never_fail_the_library() {
    // A file where Better BibTeX keeps its folder.
    let dir = fixture();
    std::fs::write(dir.path().join("better-bibtex"), b"synthetic").unwrap_or_else(|_| panic!("synthetic file"));
    let snapshot = read(dir.path());
    assert!(snapshot.better_bibtex_unknown);
    assert_eq!(snapshot.libraries[0].items.len(), 1);
}

#[test]
fn read_only_keys_fill_only_items_without_their_own_key() {
    let dir = fixture();
    read_only(
        dir.path(),
        r#"[{"itemID": 10, "libraryID": 1, "itemKey": "SYNTH001", "citationKey": "Other2020"},
            {"itemID": 11, "libraryID": 2, "itemKey": "SYNTH001", "citationKey": "Shadow2020"}]"#,
    );
    let snapshot = read(dir.path());
    // The personal item has Zotero's own key, which Better BibTeX serves.
    assert_eq!(keys(&snapshot), [vec![], vec!["Shadow2020"]]);
    assert!(!snapshot.better_bibtex_unknown);

    read_only(dir.path(), "{not json");
    let snapshot = read(dir.path());
    assert!(snapshot.better_bibtex_unknown);
    assert_eq!(keys(&snapshot), [Vec::<String>::new(), vec![]]);
}

#[test]
fn a_key_file_changing_during_the_copy_is_copied_again() {
    let dir = fixture();
    read_only(dir.path(), "[]");
    let scratch = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic scratch"));
    let store_root = Store::open(scratch.path(), &control()).unwrap_or_else(|e| panic!("{e}"));
    let mut attempts = 0;
    let snapshot = store_root
        .read_with(
            dir.path(),
            &control(),
            None,
            &mut || {
                attempts += 1;
                if attempts == 1 {
                    read_only(
                        dir.path(),
                        r#"[{"itemID":11,"libraryID":2,"itemKey":"SYNTH001","citationKey":"Changed2020"}]"#,
                    );
                }
                Ok(())
            },
            &mut || Ok(()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(attempts, 2);
    assert_eq!(keys(&snapshot)[1], ["Changed2020"]);
}

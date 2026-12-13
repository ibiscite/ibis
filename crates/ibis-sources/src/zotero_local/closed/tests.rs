use super::*;

pub(super) fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic database directory"));
    let db =
        rusqlite::Connection::open(dir.path().join("zotero.sqlite")).unwrap_or_else(|_| panic!("synthetic database"));
    db.execute_batch(include_str!("../../../fixtures/zotero/closed/schema.sql"))
        .unwrap_or_else(|_| panic!("synthetic schema"));
    db.execute_batch(include_str!("../../../fixtures/zotero/closed/zotero10.sql"))
        .unwrap_or_else(|_| panic!("synthetic version schema"));
    drop(db);
    dir
}

pub(super) fn edit(dir: &Path, sql: &str) {
    let db = rusqlite::Connection::open(dir.join("zotero.sqlite")).unwrap_or_else(|_| panic!("synthetic edit"));
    db.execute_batch(sql).unwrap_or_else(|_| panic!("synthetic SQL"));
}

pub(super) fn control() -> Control {
    Control::new(Arc::new(|| false))
}

pub(super) fn read_fixture(dir: &Path) -> Result<ClosedSnapshot, ClosedError> {
    let scratch = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic scratch"));
    let control = control();
    let store = private_copy::Store::open(scratch.path(), &control)?;
    store.read_with(dir, &control, None, &mut || Ok(()), &mut || Ok(()))
}

#[test]
fn closed_reader_copies_and_reads_synthetic_database() {
    let source = fixture();
    edit(source.path(), "UPDATE version SET version=129");
    assert_eq!(read_fixture(source.path()).map(|s| s.schema_version), Ok(129));
}

/// Only this test can open the invented database. A real Zotero process on
/// the machine has no bearing on it. Keep the deadline and cancellation checks.
fn fixture_reader(cache: &Path) -> ClosedReader {
    ClosedReader {
        check_closed: Control::check,
        ..ClosedReader::new(cache)
    }
}

#[test]
fn closed_and_committed_reads_only_load_selected_library_payloads() {
    let source = fixture();
    edit(
        source.path(),
        "
        INSERT INTO libraries VALUES(4,'group');
        INSERT INTO groups VALUES(1234,4,'Invented Unselected Group');
        INSERT INTO items VALUES(17,4,'',1,1,'2020-01-01','2020-01-01');
        INSERT INTO items VALUES(18,2,'NOTE0002',1,3,'2020-01-01','2020-01-01');
        INSERT INTO items VALUES(19,2,'FILE0002',1,4,'2020-01-01','2020-01-01');
        INSERT INTO collections VALUES(1,1,'PERSONAL','Invented Personal Collection',NULL);
        INSERT INTO collections VALUES(2,2,'GROUP','Invented Group Collection',NULL);
        INSERT INTO itemNotes VALUES(13,10,'Invented personal note','');
        INSERT INTO itemNotes VALUES(18,11,'Invented group note','');
        INSERT INTO itemAttachments VALUES(14,10,0,'application/pdf','storage:personal.pdf',NULL);
        INSERT INTO itemAttachments VALUES(19,11,0,'application/pdf','storage:group.pdf',NULL);
        CREATE TABLE retractedItems(itemID INTEGER PRIMARY KEY);
        INSERT INTO retractedItems VALUES(10),(11);
        ",
    );
    let cache = tempfile::tempdir().unwrap();
    let reader = fixture_reader(cache.path());
    let personal = reader
        .read_selected(source.path(), vec![Library::User], Arc::new(|| false))
        .unwrap();
    let saved = reader
        .read_committed(source.path(), vec![Library::Group(4321)], Arc::new(|| false))
        .unwrap()
        .snapshot;
    for (snapshot, selected) in [(personal, 1), (saved, 2)] {
        assert_eq!(snapshot.libraries.len(), 3);
        assert_eq!(snapshot.libraries[1].name, "Invented Reading Group");
        assert_eq!(snapshot.libraries[2].name, "Invented Unselected Group");
        for library in snapshot.libraries {
            let expected = usize::from(library.library_id == selected);
            assert_eq!(library.items.len(), expected);
            assert_eq!(library.collections.len(), expected);
        }
        let attachments = snapshot.attachments.unwrap();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].library_id, selected);
        assert_eq!(snapshot.notes.len(), 1);
        assert_eq!(snapshot.notes[0].library_id, selected);
        assert_eq!(snapshot.retracted, vec![(selected, "SYNTH001".to_owned())]);
    }
}

#[test]
fn annotations_are_refused_if_zotero_starts_during_the_source_check() {
    let source = fixture();
    let cache = tempfile::tempdir().unwrap();
    fixture_reader(cache.path()).read(source.path()).unwrap();
    let mut checks = 0;
    let result = private_copy::Store::query_annotations(
        cache.path(),
        source.path(),
        &control(),
        |_| {
            checks += 1;
            if checks == 1 { Ok(()) } else { Err(ClosedError::Running) }
        },
        |_| Ok(()),
    );
    assert_eq!(result, Err(ClosedError::Running));
    assert_eq!(checks, 2);
}

#[test]
fn newest_highlight_uses_the_closed_copy_and_stays_in_the_selected_libraries() {
    let source = fixture();
    edit(
        source.path(),
        "
        CREATE TABLE itemAnnotations(itemID INTEGER PRIMARY KEY,parentItemID INT,type INT,text TEXT,pageLabel TEXT);
        INSERT INTO itemAttachments VALUES(14,10,0,'application/pdf','storage:invented.pdf',NULL);
        INSERT INTO itemAttachments VALUES(21,11,0,'application/pdf','storage:group.pdf',NULL);
        INSERT INTO itemAttachments VALUES(23,10,0,'application/pdf','storage:misfiled.pdf',NULL);
        INSERT INTO items VALUES
          (19,1,'ANNO0002',1,5,'2020-01-01 00:00:00','2020-02-01 00:00:00'),
          (20,1,'ANNO0003',1,5,'2020-01-01 00:00:00','2020-03-01 00:00:00'),
          (21,2,'FILE0002',1,4,'2020-01-01 00:00:00','2020-04-01 00:00:00'),
          (22,2,'ANNO0004',1,5,'2020-01-01 00:00:00','2020-04-01 00:00:00'),
          (23,2,'FILE0003',1,4,'2020-01-01 00:00:00','2020-05-01 00:00:00'),
          (24,1,'ANNO0005',1,5,'2020-01-01 00:00:00','2020-05-01 00:00:00');
        INSERT INTO itemAnnotations VALUES
          (15,14,1,'An invented older highlight.','41'),
          (19,14,5,'The invented underline.','42'),
          (20,14,2,NULL,'43'),
          (22,21,1,'A newer invented group highlight.','44'),
          (24,23,1,'An invented highlight with a cross-library attachment.','45');
    ",
    );
    let cache = tempfile::tempdir().unwrap();
    let reader = fixture_reader(cache.path());
    reader.read(source.path()).unwrap();
    use ibis_core::zotero::Library;
    let read = |libraries| {
        reader
            .newest_highlight(source.path(), libraries, Arc::new(|| false))
            .unwrap()
            .unwrap()
    };
    let (library, highlight) = read(vec![Library::User]);
    assert_eq!(library, Library::User);
    assert_eq!(highlight.parent_key, "SYNTH001");
    assert_eq!(highlight.page_label.as_deref(), Some("42"));
    assert_eq!(highlight.excerpt, "The invented underline.");
    let (library, highlight) = read(vec![Library::User, Library::Group(4321)]);
    assert_eq!(library, Library::Group(4321));
    assert_eq!(highlight.page_label.as_deref(), Some("44"));
}

#[test]
fn an_items_annotations_come_in_reading_order_from_its_own_library_only() {
    let source = fixture();
    edit(
        source.path(),
        "
        CREATE TABLE itemAnnotations(itemID INTEGER PRIMARY KEY,parentItemID INT NOT NULL,type INTEGER NOT NULL,
          authorName TEXT,text TEXT,comment TEXT,color TEXT,pageLabel TEXT,sortIndex TEXT NOT NULL,
          position TEXT NOT NULL,isExternal INT NOT NULL);
        INSERT INTO itemAttachments VALUES(14,10,0,'application/pdf','storage:invented.pdf',NULL);
        INSERT INTO itemAttachments VALUES(21,11,0,'application/pdf','storage:group.pdf',NULL);
        INSERT INTO items VALUES
          (19,1,'ANNO0002',1,5,'2020-01-01 00:00:00','2020-02-01 00:00:00'),
          (20,1,'ANNO0003',1,5,'2020-01-01 00:00:00','2020-03-01 00:00:00'),
          (21,2,'FILE0002',1,4,'2020-01-01 00:00:00','2020-04-01 00:00:00'),
          (22,2,'ANNO0004',1,5,'2020-01-01 00:00:00','2020-04-01 00:00:00'),
          (24,1,'ANNO0005',1,5,'2020-01-01 00:00:00','2020-05-01 00:00:00'),
          (25,1,'ANNO0006',1,5,'2020-01-01 00:00:00','2020-05-01 00:00:00');
        INSERT INTO itemAnnotations VALUES
          (15,14,1,NULL,'Second on the page.',NULL,'#FFD400','42','00001|000200|00100','{}',0),
          (19,14,5,NULL,'First on the page.','Key claim','#2ea8e5','42','00001|000100|00100','{}',0),
          (20,14,2,NULL,NULL,'Check the method',NULL,'43','00002|000100|00100','{}',0),
          (22,21,1,NULL,'A group highlight.',NULL,NULL,'44','00001|000100|00100','{}',0),
          (24,14,3,NULL,NULL,NULL,NULL,'45','00003|000100|00100','{}',0),
          (25,14,1,NULL,'A trashed highlight.',NULL,NULL,'46','00004|000100|00100','{}',0);
        INSERT INTO deletedItems VALUES(25);
    ",
    );
    let cache = tempfile::tempdir().unwrap();
    let reader = fixture_reader(cache.path());
    reader.read(source.path()).unwrap();
    use crate::zotero_local::AnnotationKind;
    use ibis_core::zotero::Library;
    let found = reader
        .annotations(source.path(), Library::User, "SYNTH001", Arc::new(|| false))
        .unwrap();
    let shown: Vec<_> = found
        .iter()
        .map(|found| {
            (
                found.kind,
                found.text.as_str(),
                found.comment.as_str(),
                found.page_label.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (AnnotationKind::Underline, "First on the page.", "Key claim", Some("42")),
            (AnnotationKind::Highlight, "Second on the page.", "", Some("42")),
            (AnnotationKind::Note, "", "Check the method", Some("43")),
        ]
    );
    assert_eq!(found[0].attachment, "FILE0001");
    assert_eq!(found[1].color.as_deref(), Some("#ffd400"));
    // The same key in a group library names the group's own item.
    let group = reader
        .annotations(source.path(), Library::Group(4321), "SYNTH001", Arc::new(|| false))
        .unwrap();
    assert_eq!(group.len(), 1);
    assert_eq!(
        (group[0].text.as_str(), group[0].attachment.as_str()),
        ("A group highlight.", "FILE0002")
    );
}

#[test]
fn zotero_10_returns_neutral_fields_groups_and_ordered_creators() {
    let dir = fixture();
    let original = std::fs::read(dir.path().join("zotero.sqlite")).unwrap_or_default();
    let snapshot = read_fixture(dir.path()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(snapshot.schema_version, 131);
    assert_eq!(snapshot.libraries.len(), 2);
    let personal = &snapshot.libraries[0];
    assert_eq!(personal.items.len(), 1);
    let item = &personal.items[0];
    assert_eq!(item.data.key, "SYNTH001");
    assert_eq!(item.data.item_type, "book");
    assert_eq!(item.data.fields.get("date").map(String::as_str), Some("Spring 2020"));
    assert_eq!(
        item.data.fields.get("accessDate").map(String::as_str),
        Some("2020-02-03 04:05:06")
    );
    assert_eq!(
        item.metadata.stored_fields.get("date").map(String::as_str),
        Some("2020-00-00 Spring 2020")
    );
    assert_eq!(item.data.creators.len(), 2);
    assert_eq!(item.data.creators[0].creator_type, "author");
    assert_eq!(item.data.creators[0].last_name, "Example");
    assert_eq!(item.data.creators[1].name, "Synthetic Institute");
    assert_eq!(item.data.creators[1].field_mode, 1);
    assert_eq!(snapshot.libraries[1].group_id, Some(4321));
    assert_eq!(snapshot.libraries[1].name, "Invented Reading Group");
    assert_eq!(snapshot.libraries[1].items.len(), 1);
    assert_eq!(
        std::fs::read(dir.path().join("zotero.sqlite")).unwrap_or_default(),
        original
    );
    assert!(!dir.path().join("zotero.sqlite-shm").exists());
}

#[test]
fn rejects_old_damaged_and_missing_databases() {
    let old = fixture();
    edit(old.path(), "UPDATE version SET version=128");
    assert_eq!(read_fixture(old.path()).err(), Some(ClosedError::TooOld));
    let dir = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic dir"));
    assert_eq!(read_fixture(dir.path()).err(), Some(ClosedError::NotFound));
    std::fs::write(dir.path().join("zotero.sqlite"), b"synthetic damaged database")
        .unwrap_or_else(|_| panic!("synthetic bytes"));
    assert_eq!(read_fixture(dir.path()).err(), Some(ClosedError::Damaged));
}

#[test]
fn cloud_synced_synthetic_directory_returns_a_fixed_warning() {
    let source = fixture();
    let root = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic cloud root"));
    let data = root.path().join("Dropbox").join("Zotero");
    std::fs::create_dir_all(&data).unwrap_or_else(|_| panic!("synthetic cloud dir"));
    std::fs::copy(source.path().join("zotero.sqlite"), data.join("zotero.sqlite"))
        .unwrap_or_else(|_| panic!("synthetic cloud db"));
    assert_eq!(
        read_fixture(&data).map(|s| s.warnings),
        Ok(vec![ClosedWarning::CloudSyncedDirectory])
    );
}

#[test]
fn newer_compatible_schema_reads_with_one_source_warning_and_leaves_source_untouched() {
    let dir = fixture();
    edit(dir.path(), "UPDATE version SET version=132");
    let before = std::fs::read(dir.path().join("zotero.sqlite")).unwrap_or_else(|_| panic!("synthetic source bytes"));
    let snapshot = read_fixture(dir.path()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        snapshot.libraries[0].items[0].data.fields["title"],
        "The Synthetic Atlas"
    );
    assert_eq!(snapshot.warnings, vec![ClosedWarning::NewerThanTested]);
    assert_eq!(
        std::fs::read(dir.path().join("zotero.sqlite")).unwrap_or_else(|_| panic!("synthetic source bytes")),
        before
    );
}

#[test]
fn newer_schema_refuses_missing_columns_and_changed_lookup_shapes() {
    for (change, table) in [
        ("ALTER TABLE items DROP COLUMN dateModified", ZoteroTable::Items),
        (
            "ALTER TABLE fieldsCombined DROP COLUMN fieldName",
            ZoteroTable::FieldsCombined,
        ),
        ("DROP TABLE itemTypesCombined", ZoteroTable::ItemTypesCombined),
        (
            "DROP TABLE itemDataValues; CREATE TABLE itemDataValues(valueID INTEGER PRIMARY KEY, value TEXT UNIQUE)",
            ZoteroTable::ItemDataValues,
        ),
        (
            "DROP TABLE creatorTypes; CREATE TABLE creatorTypes(creatorTypeID INTEGER PRIMARY KEY, creatorType BLOB)",
            ZoteroTable::CreatorTypes,
        ),
        (
            "DROP TABLE fieldsCombined; CREATE TABLE fieldsCombined(fieldID INT, fieldName TEXT)",
            ZoteroTable::FieldsCombined,
        ),
        (
            "ALTER TABLE items ADD COLUMN computed TEXT GENERATED ALWAYS AS (key) VIRTUAL",
            ZoteroTable::Items,
        ),
    ] {
        let dir = fixture();
        edit(dir.path(), "UPDATE version SET version=132");
        edit(dir.path(), change);
        let error = read_fixture(dir.path())
            .err()
            .unwrap_or_else(|| panic!("incompatible schema accepted"));
        assert_eq!(error, ClosedError::TooNew { table });
        assert_eq!(
            error.to_string(),
            "this Zotero database is newer than Ibis knows; update Ibis or open Zotero",
            "{change}"
        );
    }
}

#[test]
fn the_text_cache_is_read_from_a_regular_file_in_the_attachments_folder() {
    let data = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic data directory"));
    let folder = data.path().join("storage").join("FILE0001");
    std::fs::create_dir_all(&folder).unwrap_or_else(|_| panic!("synthetic storage"));
    assert_eq!(read_text_cache(data.path(), "FILE0001", Arc::new(|| false)), Ok(None));
    std::fs::write(
        folder.join(".zotero-ft-cache"),
        "Invented page one.\u{c}Invented page two.",
    )
    .unwrap_or_else(|_| panic!("synthetic cache"));
    assert_eq!(
        read_text_cache(data.path(), "FILE0001", Arc::new(|| false)),
        Ok(Some("Invented page one.\u{c}Invented page two.".into()))
    );
    assert_eq!(read_text_cache(data.path(), "NOFOLDER", Arc::new(|| false)), Ok(None));
    let large = data.path().join("storage").join("LARGE001");
    std::fs::create_dir_all(&large).unwrap_or_else(|_| panic!("synthetic storage"));
    std::fs::write(
        large.join(".zotero-ft-cache"),
        vec![b'a'; crate::zotero_local::fulltext::MAX_TEXT_BYTES + 1],
    )
    .unwrap_or_else(|_| panic!("synthetic cache"));
    assert_eq!(
        read_text_cache(data.path(), "LARGE001", Arc::new(|| false)),
        Err(ClosedError::TooLarge)
    );
    assert_eq!(
        read_text_cache(data.path(), "../storage", Arc::new(|| false)),
        Err(ClosedError::UnsafeSource)
    );
    #[cfg(unix)]
    {
        let linked = data.path().join("storage").join("LINKED01");
        std::fs::create_dir_all(&linked).unwrap_or_else(|_| panic!("synthetic storage"));
        std::os::unix::fs::symlink(folder.join(".zotero-ft-cache"), linked.join(".zotero-ft-cache"))
            .unwrap_or_else(|_| panic!("synthetic link"));
        assert!(
            read_text_cache(data.path(), "LINKED01", Arc::new(|| false)).is_err(),
            "a linked cache is not followed"
        );
    }
}

#[cfg(unix)]
#[test]
fn text_cache_refuses_linked_storage_directories() {
    let data = tempfile::tempdir().unwrap();
    let storage = data.path().join("storage");
    let secret = storage.join("SECRET01");
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join(".zotero-ft-cache"), "Invented secret text").unwrap();
    std::os::unix::fs::symlink("SECRET01", storage.join("ALLOW001")).unwrap();
    assert!(
        read_text_cache(data.path(), "ALLOW001", Arc::new(|| false)).is_err(),
        "a sibling attachment is not followed"
    );

    let other = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(&storage, other.path().join("storage")).unwrap();
    assert!(
        read_text_cache(other.path(), "SECRET01", Arc::new(|| false)).is_err(),
        "storage itself is not followed"
    );
    let linked_data = other.path().join("linked-data");
    std::os::unix::fs::symlink(data.path(), &linked_data).unwrap();
    assert_eq!(
        read_text_cache(&linked_data, "SECRET01", Arc::new(|| false)),
        Ok(Some("Invented secret text".into())),
        "links in the selected root are resolved once"
    );
    assert!(
        read_text_cache(&linked_data, "ALLOW001", Arc::new(|| false)).is_err(),
        "resolving the root does not authorize links below it"
    );
}

fn stopped_cache_read(cancel: bool) {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    let cancelled = Arc::new(AtomicBool::new(false));
    let token = cancelled.clone();
    // Give the I/O worker time to start on a busy machine. The read itself
    // cannot complete until the test releases it.
    let budget = Duration::from_secs(if cancel { 5 } else { 1 });
    let (started, ready) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (finished, result) = mpsc::channel();
    let caller = std::thread::spawn(move || {
        let control = Control::within(Arc::new(move || token.load(Ordering::SeqCst)), budget);
        // A read that stalls in the kernel until released.
        let answer = control.io(move |_| {
            started.send(()).unwrap();
            released.recv().unwrap();
            Ok(())
        });
        finished.send(answer).unwrap();
    });
    ready.recv_timeout(Duration::from_secs(1)).unwrap();
    if cancel {
        cancelled.store(true, Ordering::SeqCst);
    }
    // The caller must be released while the injected read is still stalled.
    let grace = Duration::from_millis(500);
    let answer = result.recv_timeout(if cancel { grace } else { budget + grace });
    release.send(()).unwrap();
    caller.join().unwrap();
    assert_eq!(
        answer.ok(),
        Some(Err(if cancel {
            ClosedError::Cancelled
        } else {
            ClosedError::TimedOut
        }))
    );
}

#[test]
fn text_cache_deadline_releases_the_caller_during_a_stalled_read() {
    stopped_cache_read(false);
}

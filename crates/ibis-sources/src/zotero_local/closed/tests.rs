use super::*;

pub(crate) fn fixture() -> tempfile::TempDir {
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

/// The synthetic database, for more rows without a wait for the disk after each.
pub(crate) fn open(dir: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(dir.join("zotero.sqlite")).unwrap_or_else(|_| panic!("synthetic edit"));
    db.pragma_update(None, "synchronous", "OFF")
        .unwrap_or_else(|_| panic!("synthetic edit"));
    db
}

pub(super) fn edit(dir: &Path, sql: &str) {
    open(dir).execute_batch(sql).unwrap_or_else(|_| panic!("synthetic SQL"));
}

pub(super) fn control() -> Control {
    Control::within(Arc::new(|| false), Duration::from_secs(60))
}

pub(super) fn read_fixture(dir: &Path) -> Result<ClosedSnapshot, ClosedError> {
    read_all(dir)
}

#[test]
fn newest_highlight_stays_in_the_selected_libraries() {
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
    use ibis_core::zotero::Library;
    let read = |libraries| {
        newest_highlight(source.path(), libraries, Arc::new(|| false))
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
          (19,14,5,NULL,'First on the page.','Key claim','#2ea8e5','42','00001|000100|00100',
            '{\"pageIndex\":3,\"rects\":[[72,700.5,300.25,712]],\"nextPageRects\":[[72,90,120,102]]}',0),
          (20,14,2,NULL,NULL,'Check the method',NULL,'43','00002|000100|00100','{}',0),
          (22,21,1,NULL,'A group highlight.',NULL,NULL,'44','00001|000100|00100','{}',0),
          (24,14,3,NULL,NULL,NULL,NULL,'45','00003|000100|00100','{}',0),
          (25,14,1,NULL,'A trashed highlight.',NULL,NULL,'46','00004|000100|00100','{}',0);
        INSERT INTO deletedItems VALUES(25);
    ",
    );
    use crate::zotero_local::AnnotationKind;
    use ibis_core::zotero::Library;
    let found = annotations(source.path(), Library::User, "SYNTH001", Arc::new(|| false)).unwrap();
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
    let places: Vec<_> = found[0]
        .places
        .iter()
        .map(|place| (place.page, place.rects.clone()))
        .collect();
    assert_eq!(
        places,
        [
            (4, vec![[72_000, 700_500, 300_250, 712_000]]),
            (5, vec![[72_000, 90_000, 120_000, 102_000]])
        ]
    );
    assert!(found[1].places.is_empty() && found[2].places.is_empty());
    // The same key in a group library names the group's own item.
    let group = annotations(source.path(), Library::Group(4321), "SYNTH001", Arc::new(|| false)).unwrap();
    assert_eq!(group.len(), 1);
    assert_eq!(
        (group[0].text.as_str(), group[0].attachment.as_str()),
        ("A group highlight.", "FILE0002")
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
        edit(dir.path(), "UPDATE version SET version=134");
        edit(dir.path(), change);
        let error = read_fixture(dir.path())
            .err()
            .unwrap_or_else(|| panic!("incompatible schema accepted"));
        assert_eq!(error, ClosedError::TooNew { table }, "{change}");
    }
}

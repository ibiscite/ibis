use super::*;
use crate::zotero_local::closed::tests::{edit, fixture, open, read_fixture};

#[test]
fn closed_reference_tags_and_collections_keep_library_and_parent() {
    let source = fixture();
    edit(
        source.path(),
        "
        INSERT INTO tags VALUES(1,'maps'),(2,'atlas');
        INSERT INTO itemTags VALUES(10,1,0),(10,2,1),(12,1,0);
        INSERT INTO collections VALUES
            (1,1,'COL00000','Invented maps',NULL),
            (2,1,'COL00100','Renamed maps',1),
            (3,2,'COL00100','Group maps',NULL),
            (4,1,'COL00004','Trashed maps',NULL),
            (5,1,'COL00005','Child of trash',4);
        INSERT INTO deletedCollections VALUES(4);
        INSERT INTO collectionItems VALUES(2,10),(3,11),(4,10),(5,10),(2,12);",
    );
    let snapshot = read_fixture(source.path()).unwrap();
    let personal = &snapshot.libraries[0];
    assert_eq!(personal.items[0].data.tags, ["atlas", "maps"]);
    assert_eq!(personal.items[0].data.collections, ["COL00100"]);
    assert_eq!(personal.collections.len(), 2);
    assert_eq!(personal.collections["COL00100"].name, "Renamed maps");
    assert_eq!(personal.collections["COL00100"].parent.as_deref(), Some("COL00000"));
    let group = &snapshot.libraries[1];
    assert_eq!(group.items[0].data.collections, ["COL00100"]);
    assert_eq!(group.collections["COL00100"].name, "Group maps");
}

#[test]
fn break_foundation_orphaned_library_is_not_silently_discarded() {
    let dir = fixture();
    edit(dir.path(), "UPDATE items SET libraryID=999 WHERE itemID=10;");
    let result = read_fixture(dir.path());
    assert!(
        result.is_err(),
        "orphaned bibliographic item disappeared in a successful snapshot: {:?}",
        result.map(|snapshot| (
            snapshot
                .libraries
                .iter()
                .map(|library| library.items.len())
                .sum::<usize>(),
            snapshot.warnings
        ))
    );
}

#[test]
fn rejects_views_virtual_tables_generated_columns_and_duplicate_identity() {
    for sql in [
        "ALTER TABLE fieldsCombined RENAME TO oldfields; CREATE VIEW fieldsCombined AS SELECT * FROM oldfields;",
        "DROP TABLE fieldsCombined; CREATE VIRTUAL TABLE fieldsCombined USING fts5(fieldID,fieldName);",
        "ALTER TABLE fieldsCombined ADD COLUMN generated TEXT GENERATED ALWAYS AS (fieldName);",
        "UPDATE items SET key='SYNTH001' WHERE itemID=12; DELETE FROM deletedItems;",
        "UPDATE items SET key='SYNTH001' WHERE itemID=13;",
        "UPDATE items SET key='SYNTH001' WHERE itemID=12;",
        "UPDATE libraries SET type='invented' WHERE libraryID=1;",
        "INSERT INTO itemData VALUES(10,1,1);",
        "UPDATE creators SET fieldMode=2;",
        "INSERT INTO itemCreators VALUES(10,1,1,0);",
    ] {
        let dir = fixture();
        edit(dir.path(), sql);
        assert!(read_fixture(dir.path()).is_err());
    }
}

#[test]
fn oversized_fields_and_excessive_creators_leave_other_items_readable() {
    for problem in ["field", "creators", "field-count", "creator-name"] {
        let dir = fixture();
        edit(
            dir.path(),
            "INSERT INTO items VALUES(17,1,'NORMAL01',1,1,'2020-01-01 00:00:00','2020-01-01 00:00:00');
         INSERT INTO itemDataValues VALUES(999,'An unaffected synthetic book');
         INSERT INTO itemData VALUES(17,1,999);",
        );
        let sql = match problem {
            "creators" => {
                "WITH RECURSIVE n(x) AS (SELECT 2 UNION ALL SELECT x+1 FROM n WHERE x<5153)
         INSERT INTO creators SELECT x+100,'Synthetic','Collaborator '||x,0 FROM n;
         WITH RECURSIVE n(x) AS (SELECT 2 UNION ALL SELECT x+1 FROM n WHERE x<5153)
         INSERT INTO itemCreators SELECT 10,x+100,1,x FROM n;"
            }
            "field-count" => {
                "WITH RECURSIVE n(x) AS (SELECT 6 UNION ALL SELECT x+1 FROM n WHERE x<262)
                INSERT INTO fieldsCombined SELECT x,'syntheticField'||x FROM n;
                INSERT INTO itemData SELECT 10,fieldID,999 FROM fieldsCombined WHERE fieldID>=6;"
            }
            "creator-name" => "UPDATE creators SET firstName=printf('%.*c',300000,'x') WHERE creatorID=1;",
            _ => "UPDATE itemDataValues SET value=printf('%.*c',300000,'x') WHERE valueID=1;",
        };
        edit(dir.path(), sql);
        let snapshot = read_fixture(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(snapshot.libraries[0].items.len(), 1);
        assert_eq!(snapshot.libraries[0].items[0].data.key, "NORMAL01");
        assert_eq!(
            snapshot.libraries[0].items[0]
                .data
                .fields
                .get("title")
                .map(String::as_str),
            Some("An unaffected synthetic book")
        );
        assert!(
            snapshot.warnings.contains(&super::ClosedWarning::ItemTooLarge {
                library_id: 1,
                key: "SYNTH001".into(),
            }),
            "omitted item identity must be reported"
        );
        assert_eq!(snapshot.warnings.len(), if problem == "field" { 2 } else { 1 });
        assert!(!format!("{:?}", snapshot.warnings).contains("SYNTH001"));
    }
}

#[test]
fn journal_recovery_is_refused_without_interpreting_external_paths() {
    let dir = fixture();
    let outside = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic outside"));
    let sentinel = outside.path().join("sentinel");
    std::fs::write(&sentinel, b"synthetic sentinel").unwrap_or_else(|_| panic!("sentinel"));
    let mut journal = vec![0u8; 512];
    journal[0] = 0xd9;
    journal.extend_from_slice(sentinel.as_os_str().as_encoded_bytes());
    std::fs::write(dir.path().join("zotero.sqlite-journal"), journal).unwrap_or_else(|_| panic!("synthetic journal"));
    assert_eq!(read_fixture(dir.path()).err(), Some(ClosedError::NeedsRecovery));
    assert_eq!(std::fs::read(sentinel).unwrap_or_default(), b"synthetic sentinel");
}

#[test]
fn excessive_schema_objects_are_refused_before_they_are_materialized() {
    let dir = fixture();
    let mut sql = String::from("BEGIN;");
    for i in 0..1100 {
        sql.push_str(&format!("CREATE TABLE synthetic_extra_{i}(x);"));
    }
    sql.push_str("COMMIT;");
    edit(dir.path(), &sql);
    assert!(read_fixture(dir.path()).is_err());
}

#[test]
fn numeric_fields_use_zoteros_javascript_number_strings() {
    for (sql, expected) in [
        ("3", "3"),
        ("1.25", "1.25"),
        ("-0.0", "0"),
        ("1e-7", "1e-7"),
        ("1e-6", "0.000001"),
        ("1e20", "100000000000000000000"),
        ("1e21", "1e+21"),
        ("9007199254740993", "9007199254740992"),
    ] {
        let dir = fixture();
        edit(
            dir.path(),
            &format!("UPDATE itemDataValues SET value={sql} WHERE valueID=1;"),
        );
        let snapshot = read_fixture(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            snapshot.libraries[0].items[0]
                .data
                .fields
                .get("title")
                .map(String::as_str),
            Some(expected)
        );
    }
}

#[test]
fn fifty_thousand_realistic_articles_fit_the_closed_reader() {
    let dir = fixture();
    edit(
        dir.path(),
        r#"
        BEGIN;
        DELETE FROM items; DELETE FROM itemData; DELETE FROM itemDataValues;
        DELETE FROM itemCreators; DELETE FROM deletedItems;
        INSERT INTO fieldsCombined VALUES(6,'abstractNote'),(7,'publicationTitle'),(8,'volume'),(9,'issue'),(10,'pages'),(11,'DOI'),(12,'url');
        INSERT INTO itemDataValues VALUES
          (1,'Synthetic large-library article'),(2,'2020-00-00 2020'),(3,'2020-01-01 00:00:00'),
          (4,'SyntheticLargeKey'),(5,'Invented metadata for a bounded library test'),
          (6,printf('%.*c',1700,'a')),(7,'Journal of Invented Scale'),(8,'12'),(9,'3'),
          (10,'101-120'),(11,'10.0000/synthetic-scale'),(12,'https://example.invalid/synthetic');
        WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<50000)
          INSERT INTO items SELECT 100+x,1,printf('S%07d',x),1,2,'2020-01-01 00:00:00','2020-02-01 00:00:00' FROM n;
        INSERT INTO itemData SELECT itemID,fieldID,fieldID FROM items CROSS JOIN fieldsCombined;
        INSERT INTO creators VALUES(3,'Bea','Invented',0);
        INSERT INTO creatorTypes VALUES(3,'translator');
        INSERT INTO itemCreators SELECT itemID,1,1,0 FROM items;
        INSERT INTO itemCreators SELECT itemID,2,2,1 FROM items;
        INSERT INTO itemCreators SELECT itemID,3,3,2 FROM items;
        COMMIT;
    "#,
    );
    let snapshot = read_fixture(dir.path()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(snapshot.libraries[0].items.len(), 50000);
    let last = &snapshot.libraries[0].items[49999];
    assert_eq!(last.data.key, "S0050000");
    assert_eq!(last.data.fields.len(), 12);
    assert_eq!(last.data.fields.get("abstractNote").map(String::len), Some(1700));
    assert_eq!(last.data.creators.len(), 3);
    assert_eq!(
        last.metadata
            .stored_fields
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["date"]
    );
}

#[test]
fn attachments_carry_zoteros_index_counts_and_never_fail_a_read() {
    let dir = fixture();
    edit(
        dir.path(),
        "INSERT INTO itemAttachments VALUES(14,10,0,'application/pdf','storage:invented.pdf',1780000000);
         INSERT INTO items VALUES(17,1,'LINK0001',1,4,'2020-01-01 00:00:00','2020-01-01 00:00:00');
         INSERT INTO itemAttachments VALUES(17,10,3,NULL,NULL,NULL);
         INSERT INTO fulltextItems(itemID,indexedPages,totalPages) VALUES(14,2,12);
         INSERT INTO itemDataValues VALUES(900,'Invented full text');
         INSERT INTO itemData VALUES(14,1,900);
         INSERT INTO items VALUES(18,2,'NOTE0002',2,3,'2020-01-01 00:00:00','2020-01-01 00:00:00');
         INSERT INTO itemNotes(itemID,parentItemID,note) VALUES(13,10,'Invented note'),(18,11,'Deleted invented note');
         INSERT INTO deletedItems(itemID) VALUES(18);",
    );
    let snapshot = read_fixture(dir.path()).unwrap();
    assert_eq!(
        snapshot
            .notes
            .iter()
            .map(|note| (note.library_id, note.parent.as_str(), note.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "SYNTH001", "Invented note")]
    );
    let attachments = snapshot.attachments.unwrap();
    assert_eq!(attachments.len(), 2);
    let pdf = attachments
        .iter()
        .find(|attachment| attachment.key == "FILE0001")
        .unwrap();
    assert_eq!((pdf.library_id, pdf.parent.as_str()), (1, "SYNTH001"));
    assert_eq!(
        (pdf.title.as_str(), pdf.content_type.as_str()),
        ("Invented full text", "application/pdf")
    );
    assert!(!pdf.link_only);
    assert_eq!(pdf.path, "storage:invented.pdf");
    assert!(
        pdf.indexed
            == Some(IndexedCounts {
                indexed_pages: Some(2),
                total_pages: Some(12)
            })
    );
    let link = attachments
        .iter()
        .find(|attachment| attachment.key == "LINK0001")
        .unwrap();
    assert!(link.link_only && link.indexed.is_none() && link.content_type.is_empty() && link.path.is_empty());
    assert_eq!((pdf.last_read, link.last_read), (Some(1_780_000_000), None));

    // Zotero's retraction check keeps its marks in its own table.
    assert!(read_fixture(dir.path()).unwrap().retracted.is_empty());
    edit(
        dir.path(),
        "CREATE TABLE retractedItems(itemID INTEGER PRIMARY KEY,data TEXT,flag INT DEFAULT 0);
         INSERT INTO retractedItems(itemID,data) VALUES(10,'{}'),(18,'{}');",
    );
    assert_eq!(
        read_fixture(dir.path()).unwrap().retracted,
        [(1, "SYNTH001".to_owned())]
    );

    // A layout without Zotero's full-text table still reads every reference.
    edit(dir.path(), "DROP TABLE fulltextItems;");
    let snapshot = read_fixture(dir.path()).unwrap();
    assert!(snapshot.attachments.is_none());
    assert_eq!(snapshot.libraries[0].items.len(), 1);
}

#[test]
fn a_highlight_limit_discards_the_list_and_leaves_the_budget_usable() {
    let source = fixture();
    let db = open(source.path());
    let budget = Budget {
        text: Cell::new(500),
        rows: Cell::new(10),
        exceeded: Cell::new(false),
    };
    assert!(highlights(&db, &budget, "1").unwrap().is_none());
    db.execute_batch("
        CREATE TABLE itemAnnotations(itemID INTEGER PRIMARY KEY,parentItemID INT,type INT,text TEXT,comment TEXT,pageLabel TEXT,sortIndex TEXT);
        INSERT INTO itemAttachments VALUES(14,10,0,'application/pdf','storage:a.pdf',NULL);
        INSERT INTO items VALUES(20,1,'ANNO0002',1,5,'2020-01-01','2020-01-01');
        INSERT INTO itemAnnotations VALUES(15,14,1,'one',NULL,NULL,'1'),(20,14,1,'two',NULL,NULL,'2');
    ").unwrap();
    assert!(highlights(&db, &budget, "1").unwrap().is_none());
    assert!(!budget.exceeded.get());
    budget.charge(500).unwrap();
}

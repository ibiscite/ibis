use super::*;
use crate::zotero_local::closed::tests::{edit, fixture, read_fixture};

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
    assert_eq!(personal.items[0].tags, ["atlas", "maps"]);
    assert_eq!(personal.items[0].collections, ["COL00100"]);
    assert_eq!(personal.collections.len(), 2);
    assert_eq!(personal.collections["COL00100"].name, "Renamed maps");
    assert_eq!(personal.collections["COL00100"].parent.as_deref(), Some("COL00000"));
    let group = &snapshot.libraries[1];
    assert_eq!(group.items[0].collections, ["COL00100"]);
    assert_eq!(group.collections["COL00100"].name, "Group maps");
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
fn a_patents_priority_date_reads_as_typed_from_zotero_10_and_11() {
    assert!(date_field("patent", "priorityDate"));
    for (stored, typed) in [
        ("May 3, 2001", "May 3, 2001"),
        ("2001-05-03", "2001-05-03"),
        ("2001-05-03 May 3, 2001", "May 3, 2001"),
        ("0000-00-00 before the war", "before the war"),
    ] {
        assert_eq!(multipart(stored), typed);
    }
}

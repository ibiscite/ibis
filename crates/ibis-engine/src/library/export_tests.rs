use super::*;
use crate::{Cancellation, test_support::TestHome};
use ibis_core::contract::{ItemRef, LibraryKind, Note};
use ibis_sources::pdf::invented::invented_pdf;
use serde_json::{Value, json};
use std::io::Cursor;

fn device(local: &LocalLibrary) -> String {
    local
        .db
        .query_row("SELECT device FROM library", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_backup_reads_back_whole_and_never_installs_an_unverified_pdf() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let pdf = invented_pdf(&["The invented shore"], None);
    let saved = local
        .add(
            serde_json::from_value(json!({"title":"Shore","type":"book","file":"/private/secret.pdf"})).unwrap(),
            Some("Shore"),
            Some(&pdf),
        )
        .unwrap();
    saved.published.unwrap();
    let note = ItemRef {
        library: saved.item.library.clone(),
        key: random_id().unwrap(),
    };
    let written = LibraryObject::Note(Note {
        id: note.clone(),
        parent: Some(saved.item.clone()),
        text: "# North\n".into(),
    });
    local.replay(&[History::new(&written).unwrap()]).unwrap();
    let archive = local.backup(Cursor::new(vec![])).unwrap().into_inner();
    let mut zip = ZipArchive::new(Cursor::new(&archive)).unwrap();
    let name = format!("items/{}.json", saved.item.key);
    let raw = entry(&mut zip, &name, MAX_COPY).unwrap();
    let item: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(item["data"]["csl"], json!({"title":"Shore","type":"book"}));
    assert_eq!(
        entry(&mut zip, &format!("notes/{}.md", note.key), MAX_COPY).unwrap(),
        b"# North\n"
    );
    let mut corrupt = ZipWriter::new(Cursor::new(vec![]));
    for path in ["history.json", "history.sha256"] {
        put(
            &mut corrupt,
            path,
            &entry(&mut zip, path, MAX_HISTORY).unwrap(),
            MAX_HISTORY,
        )
        .unwrap();
    }
    let hash = Fingerprint::of_bytes(&pdf);
    put(
        &mut corrupt,
        &format!("pdf/{}.pdf", hash.as_str()),
        b"%PDF-1.4\nwrong",
        pdf::MAX_FILE_BYTES,
    )
    .unwrap();
    let folder = home.path().join("elsewhere");
    let mut restored = LocalLibrary::open_in(&folder).unwrap();
    let initial = device(&restored);
    assert!(restored.restore(corrupt.finish().unwrap()).is_err());
    assert_eq!(device(&restored), initial);
    assert!(restored.histories().unwrap().is_empty());
    restored.restore(Cursor::new(&archive)).unwrap();
    assert!(restored.restore(Cursor::new(&archive)).is_err());
    drop(restored);
    let restored = LocalLibrary::open_in(&folder).unwrap();
    assert_ne!(device(&restored), device(&local));
    assert_ne!(device(&restored), initial);
    let view = restored.engine().snapshot().unwrap();
    assert_eq!(view, local.engine().snapshot().unwrap());
    let file = view
        .objects()
        .iter()
        .find(|o| matches!(o.object, LibraryObject::Attachment(_)))
        .unwrap();
    assert_eq!(restored.pdf(file.object.id()).unwrap(), pdf);
}

#[test]
fn manager_payload_and_private_claims_never_enter_history_or_plain_files() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let file = home.path().join("invented.bib");
    let mut id = None;
    for key in ["Stable", "SecretKey"] {
        std::fs::write(&file, format!("@book{{{key},title={{PrivateTitle}}}}")).unwrap();
        let mut source = ibis_sources::load_file(&file).unwrap();
        source.kind = LibraryKind::Zotero;
        let mut record = source.snapshot.objects()[0].object.as_record().unwrap().clone();
        record.id = id.get_or_insert_with(|| record.id.clone()).clone();
        source.snapshot = ibis_core::contract::Snapshot::new(vec![LibraryObject::Record(record)]).unwrap();
        local.import(&source, &Cancellation::default()).unwrap();
    }
    let mut zip = ZipArchive::new(local.backup(Cursor::new(vec![])).unwrap()).unwrap();
    for i in 0..zip.len() {
        let mut text = String::new();
        zip.by_index(i).unwrap().read_to_string(&mut text).unwrap();
        assert!(!text.contains("PrivateTitle") && !text.contains("SecretKey") && !text.contains("invented.bib"));
    }
}

/// Restored on a new computer, and then the sources are connected again.
#[test]
fn a_restored_reference_from_a_source_waits_for_it_and_is_recognized() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let [file, zotero] = ["papers.bib", "zotero.bib"].map(|name| {
        let path = home.path().join(name);
        std::fs::write(&path, "@book{tide,title={Tide}}\n@book{lamp,title={Lamp}}").unwrap();
        let mut source = ibis_sources::load_file(&path).unwrap();
        if name == "zotero.bib" {
            source.kind = LibraryKind::Zotero;
        }
        source
    });
    let ids = |library: &mut LocalLibrary| {
        [&file, &zotero].map(|source| {
            let shown = library.connected(source).unwrap();
            ["tide", "lamp"].map(|key| {
                let id = shown.unique_key_owner(key).unwrap();
                assert!(
                    shown
                        .get(id)
                        .unwrap()
                        .object
                        .as_record()
                        .unwrap()
                        .csl
                        .contains_key("title")
                );
                id.clone()
            })
        })
    };
    let before = ids(&mut local);
    let river = local
        .add(
            serde_json::from_value(json!({"title":"River","type":"book"})).unwrap(),
            Some("river"),
            None,
        )
        .unwrap();
    let archive = local.backup(Cursor::new(vec![])).unwrap();
    let mut restored = LocalLibrary::open_in(&home.path().join("elsewhere")).unwrap();
    restored.restore(archive).unwrap();
    let shown = restored.engine().snapshot().unwrap();
    assert_eq!(shown.objects().len(), 1);
    assert!(shown.get(&river.item).is_some());
    assert_eq!(ids(&mut restored), before);
}

#[test]
fn a_backup_brings_back_every_table_of_a_persons_own_work() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    // The library has the tables its declaration names, and no others.
    let mut found: Vec<String> = local
        .db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    found.retain(|name| !name.starts_with("sqlite_"));
    let mut declared = TABLES.map(|(name, ..)| name);
    declared.sort_unstable();
    assert_eq!(found, declared);

    let shore = local
        .add(
            serde_json::from_value(json!({"title":"Shore","type":"book"})).unwrap(),
            Some("Shore"),
            None,
        )
        .unwrap();
    shore.published.unwrap();
    // Every table kept by its rows holds one, so a table added later is compared too.
    for table in own_tables() {
        let columns: Vec<(String, String)> = local
            .db
            .prepare(&format!("SELECT name,type FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        let row: Vec<Cell> = columns
            .iter()
            .map(|(name, kind)| match kind.as_str() {
                _ if table == "imported" && name == "item" => Cell::Text(shore.item.key.clone()),
                "INTEGER" => Cell::Number(3),
                "BLOB" => Cell::Bytes(BASE64.encode([0, 159, 255])),
                _ => Cell::Text(format!("Invented {name}")),
            })
            .collect();
        write_rows(&local.db, table, &[row]).unwrap();
    }
    let archive = local.backup(Cursor::new(vec![])).unwrap();
    let mut restored = LocalLibrary::open_in(&home.path().join("elsewhere")).unwrap();
    restored.restore(archive).unwrap();
    assert_eq!(
        restored.engine().snapshot().unwrap(),
        local.engine().snapshot().unwrap()
    );
    for table in own_tables() {
        let rows = read_rows(&restored.db, table).unwrap();
        assert_eq!(rows.len(), 1, "{table}");
        assert_eq!(rows, read_rows(&local.db, table).unwrap(), "{table}");
    }
}

#[test]
fn a_backup_from_before_ibis_had_a_table_can_be_restored() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let shore = serde_json::from_value(json!({"title":"Shore","type":"book"})).unwrap();
    let shore = local.add(shore, Some("shore"), None).unwrap().item;
    let mut zip = ZipArchive::new(local.backup(Cursor::new(vec![])).unwrap()).unwrap();
    let mut history: serde_json::Value =
        serde_json::from_slice(&entry(&mut zip, "history.json", MAX_HISTORY).unwrap()).unwrap();
    let mut with = |change: fn(&mut serde_json::Map<String, serde_json::Value>)| {
        change(history["rows"].as_object_mut().unwrap());
        let history = serde_json::to_vec(&history).unwrap();
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        put(&mut zip, "history.json", &history, MAX_HISTORY).unwrap();
        let hash = Fingerprint::of_bytes(&history);
        put(&mut zip, "history.sha256", hash.as_str().as_bytes(), 64).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let mut restored = LocalLibrary::open_in(elsewhere.path()).unwrap();
        restored.restore(zip.finish().unwrap())?;
        Ok::<_, EngineError>(restored.engine().snapshot().unwrap().listed(&shore).is_some())
    };
    assert_eq!(with(|rows| assert!(rows.remove("imported").is_some())), Ok(true));
    assert!(with(|rows| assert!(rows.insert("unknown".into(), json!([])).is_none())).is_err());
}

#[test]
fn a_backup_made_while_another_window_saves_can_be_restored() {
    let home = TestHome::new().unwrap();
    let path = home.path().join("invented.bib");
    let read = |count: u32| {
        let entry = |n: u32| format!("@book{{tide{n},title={{Invented Tide {n}}}}}\n");
        std::fs::write(&path, (0..count).map(entry).collect::<String>()).unwrap();
        ibis_sources::load_file(&path).unwrap()
    };
    let local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    std::thread::scope(|scope| {
        let saving = scope.spawn(|| {
            let mut other = LocalLibrary::open_in(&home.config_dir()).unwrap();
            for count in 1..60 {
                other.connected(&read(count)).unwrap();
            }
        });
        let mut made = 0;
        while !saving.is_finished() {
            let Ok(archive) = local.backup(Cursor::new(vec![])) else {
                continue;
            };
            let mut restored = LocalLibrary::open_in(&home.path().join(format!("restored{made}"))).unwrap();
            restored.restore(Cursor::new(archive.into_inner())).unwrap();
            made += 1;
        }
        assert!(made > 0);
    });
}

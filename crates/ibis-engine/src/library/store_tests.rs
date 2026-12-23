use super::*;
use crate::{Cancellation, library::identity::field_record, test_support::TestHome};
use ibis_core::contract::{CitationRequest, events::Event};
use ibis_sources::{
    pdf::{Extracted, invented},
    reading::DocumentText,
};
use serde_json::json;

fn fields(title: &str) -> Csl {
    serde_json::from_value(json!({
        "id":"provider-123", "file":"/private/fiction.pdf", "citation-key":"provider-123",
        "type":"book", "author":[{"family":"Vale"}], "title":title, "issued":{"date-parts":[[2026]]}
    }))
    .unwrap()
}

#[test]
fn manual_entry_cites_the_printed_page_and_exports_after_an_offline_move() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let changes = local.engine().subscribe(|| {}).unwrap();
    changes.snapshot();
    let bytes = invented::invented_pdf(&["Cover", "The invented tide"], Some(&[(1, Some("D"), "", 37)]));
    let saved = local.add(fields("Tides"), None, Some(&bytes)).unwrap();
    saved.published.unwrap();
    assert!(matches!(
        changes.drain().pop_front().unwrap().event,
        Event::Library {
            libraries: 1,
            objects: 2,
            sync: None,
        }
    ));
    let before = local.engine().snapshot().unwrap();
    let item = before.get(&saved.item).unwrap();
    assert_eq!(
        item.object.as_record().unwrap().citation_key(),
        Ok(Some("vale2026tides"))
    );
    let attachment = before
        .objects()
        .iter()
        .find_map(|entry| match &entry.object {
            LibraryObject::Attachment(a) if a.parent.as_ref() == Some(&saved.item) => Some(a),
            _ => None,
        })
        .unwrap();
    let encoded = serde_json::to_string(&before).unwrap();
    assert!(!encoded.contains("provider-123") && !encoded.contains("/private/"));
    drop(changes);
    drop(local);
    let moved = home.path().join("elsewhere");
    fs::rename(home.config_dir(), &moved).unwrap();
    let local = LocalLibrary::open_in(&moved).unwrap();
    assert_eq!(local.engine().snapshot().unwrap(), before);
    let stored = local.pdf(&attachment.id).unwrap();
    assert_eq!(stored, bytes);
    let read = Extracted {
        pages: 2,
        labels: Some(vec![None, Some("37".into())]),
        text: Some(vec!["Cover".into(), "The invented tide".into()]),
    };
    let text = DocumentText::from_pdf(pdf::checked(read, false).unwrap());
    let label = text.cite_page(2).unwrap();
    let mut request: CitationRequest = serde_json::from_value(json!({
        "items":[{"item":saved.item,"expected_cite":item.fingerprints.cite,"locator":{"term":"page","value":label}}],
        "output":{"kind":"key","syntax":"pandoc"}
    }))
    .unwrap();
    let cite = |request: &CitationRequest| local.engine().cite(request, &Cancellation::default()).unwrap().text;
    assert_eq!(cite(&request), "[@vale2026tides, p. 37]");
    request.items[0].locator = None;
    request.output = ibis_core::syntax::BibDialect::Bibtex.output();
    let export = cite(&request);
    assert!(export.contains("vale2026tides") && export.contains("Tides"));
    assert!(!export.contains("private") && !export.contains(&saved.item.key));
}

#[test]
fn rename_keeps_the_document_identity_and_rejects_stale_writers_and_alias_collisions() {
    let home = TestHome::new().unwrap();
    let open = || LocalLibrary::open_in(&home.config_dir()).unwrap();
    let mut first = open();
    let saved = first.add(fields("Tides"), Some("old"), None).unwrap();
    saved.published.unwrap();
    let before = first.engine().snapshot().unwrap();
    let old = before.get(&saved.item).unwrap();
    let uri = field_record(old.object.as_record().unwrap()).unwrap().0;
    let mut second = open();
    let next = first
        .edit(&saved.item, &old.fingerprints.full, fields("Currents"), Some("new"))
        .unwrap();
    next.published.unwrap();
    assert_eq!(next.item, saved.item);
    let changes = second.engine().subscribe(|| {}).unwrap();
    changes.snapshot();
    assert!(
        second
            .edit(&saved.item, &old.fingerprints.full, fields("Stale"), None)
            .is_err()
    );
    assert!(second.add(fields("Different"), Some("OLD"), None).is_err());
    assert!(changes.drain().is_empty());
    second.refresh().unwrap();
    let after = second.engine().snapshot().unwrap();
    assert_eq!(after.unique_key_owner("old"), Some(&saved.item));
    assert_eq!(after.unique_key_owner("new"), Some(&saved.item));
    let fresh = after.get(&saved.item).unwrap();
    assert_ne!(fresh.fingerprints.cite, old.fingerprints.cite);
    assert_eq!(field_record(fresh.object.as_record().unwrap()).unwrap().0, uri);
}

#[test]
fn concurrent_processes_and_interrupted_publication_recover_exactly_the_committed_items() {
    const CHILD: &str = "IBIS_S1_CHILD";
    if let Ok(action) = std::env::var(CHILD) {
        let mut local = LocalLibrary::open().unwrap();
        if action == "rollback" {
            local
                .db
                .commit_hook(Some(|| -> bool { std::process::exit(71) }))
                .unwrap();
        }
        let _watch = local
            .engine()
            .subscribe({
                let publishing = action == "publish";
                move || {
                    if publishing {
                        std::process::exit(72);
                    }
                }
            })
            .unwrap();
        let saved = local.add(fields("Tides"), None, None).unwrap();
        saved.published.unwrap();
        fs::write(local.root.join(action), serde_json::to_vec(&saved.item).unwrap()).unwrap();
        return;
    }
    let home = TestHome::new().unwrap();
    let spawn = |action| {
        home.command(std::env::current_exe().unwrap())
            .args(["--exact", "library::store::tests::concurrent_processes_and_interrupted_publication_recover_exactly_the_committed_items", "--nocapture"])
            .env(CHILD, action)
            .spawn()
            .unwrap()
    };
    let mut a = spawn("one");
    let mut b = spawn("two");
    assert!(a.wait().unwrap().success() && b.wait().unwrap().success());
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let before = local.engine().snapshot().unwrap();
    assert_eq!(before.objects().len(), 2);
    for file in ["one", "two"] {
        let id: ItemRef = serde_json::from_slice(&fs::read(local.root.join(file)).unwrap()).unwrap();
        assert_eq!(id.library, local.id);
        assert!(before.get(&id).is_some());
    }
    assert_eq!(spawn("rollback").wait().unwrap().code(), Some(71));
    local.refresh().unwrap();
    assert_eq!(local.engine().snapshot().unwrap(), before);
    assert_eq!(spawn("publish").wait().unwrap().code(), Some(72));
    local.refresh().unwrap();
    let after = local.engine().snapshot().unwrap();
    assert_eq!(after.objects().len(), 3);
    for key in ["vale2026tides", "vale2026tidesa", "vale2026tidesb"] {
        assert!(after.unique_key_owner(key).is_some());
    }
    drop(local);
    assert_eq!(
        LocalLibrary::open_in(&home.config_dir())
            .unwrap()
            .engine()
            .snapshot()
            .unwrap(),
        after
    );
}

#[test]
fn a_stale_snapshot_cannot_read_a_detached_pdf() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let bytes = invented::invented_pdf(&["Tides"], None);
    local
        .add(fields("Tides"), None, Some(&bytes))
        .unwrap()
        .published
        .unwrap();
    let snapshot = local.engine().snapshot().unwrap();
    let file = snapshot
        .objects()
        .iter()
        .find(|o| matches!(o.object, LibraryObject::Attachment(_)))
        .unwrap()
        .object
        .id();
    let engine = local
        .engine()
        .clone()
        .with_online_settings(home.config_dir().join("settings.json"));
    let preview = || {
        engine.preview_snapshot(
            crate::preview::PreviewTarget::Item {
                item: crate::request::ItemSelector::Key("vale2026tides".into()),
                attachment: None,
            },
            &Cancellation::default(),
        )
    };
    let (source, hash, content) = preview().unwrap();
    assert_eq!(source.title.as_deref(), Some("Tides"));
    assert_eq!(hash, Fingerprint::of_bytes(&bytes));
    assert_eq!(content, bytes);
    let other = Connection::open(local.root.join("library.sqlite")).unwrap();
    assert_eq!(other.execute("DELETE FROM objects WHERE id=?", [&file.key]).unwrap(), 1);
    assert!(preview().is_err());
    assert!(local.pdf(file).is_err());
}

#[cfg(unix)]
#[test]
fn a_linked_home_folder_opens_and_reports_the_same_library() {
    let real = tempfile::tempdir().unwrap();
    let links = tempfile::tempdir().unwrap();
    let home = links.path().join("home");
    std::os::unix::fs::symlink(real.path(), &home).unwrap();
    assert!(!LocalLibrary::has_records(&home).unwrap());
    let mut library = LocalLibrary::open_in(&home).unwrap();
    assert!(!LocalLibrary::has_records(&home).unwrap());
    let fields = serde_json::from_value(serde_json::json!({"type":"book","title":"Invented tides"})).unwrap();
    library.add(fields, None, None).unwrap().published.unwrap();
    assert!(LocalLibrary::has_records(&home).unwrap());
}

#[cfg(unix)]
#[test]
fn private_storage_refuses_links_and_replaced_bytes() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let root = local.root.clone();
    let db = root.join("library.sqlite");
    let bytes = invented::invented_pdf(&["Invented"], None);
    let saved = local.add(fields("Tides"), None, Some(&bytes)).unwrap();
    saved.published.unwrap();
    let blob = pdf_path(&root, &Fingerprint::of_bytes(&bytes)).unwrap();
    for path in [&root, &db, &root.join("pdf"), &blob] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
    fs::write(&blob, b"changed").unwrap();
    assert!(local.add(fields("Other"), None, Some(&bytes)).is_err());
    assert_eq!(fs::read(&blob).unwrap(), b"changed");
    drop(local);
    let other = home.path().join("other");
    fs::rename(&db, &other).unwrap();
    symlink(&other, &db).unwrap();
    assert!(LocalLibrary::open_in(&home.config_dir()).is_err());
}

#[test]
fn reader_links_are_device_only_from_the_first_connection() {
    let home = TestHome::new().unwrap();
    let local = LocalLibrary::connect(&home.config_dir()).unwrap();
    assert!(local.db.table_exists(None, "reader_links").unwrap());
    assert!(
        TABLES
            .iter()
            .any(|(name, kept, _)| *name == "reader_links" && *kept == Kept::Here)
    );
}

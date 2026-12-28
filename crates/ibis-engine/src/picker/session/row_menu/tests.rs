#![allow(clippy::unwrap_used)]

use super::*;

// Candidate index for measuring shared membership across renders. Keep the
// snapshot and its derived data together so the index cannot outlive its input.
struct IndexedPdfs {
    snapshot: Arc<Snapshot>,
    parents: HashSet<ItemRef>,
}

impl IndexedPdfs {
    fn new(snapshot: Arc<Snapshot>) -> Self {
        let parents = snapshot
            .objects()
            .iter()
            .filter_map(|object| pdf_parent(&object.object).cloned())
            .collect();
        Self { snapshot, parents }
    }

    fn menus(&self, session: &PickerSession, engine: &Engine, sections: &[PickerSection]) -> Vec<PickerRowMenu> {
        session.row_menus_with_files(engine, &self.snapshot, sections, &[], |item| RowFiles {
            pdf: self.parents.contains(item),
            choose: false,
        })
    }
}

fn item(key: String) -> ItemRef {
    ItemRef {
        library: LibraryId::digest(b"invented row menu library"),
        key,
    }
}

fn record(number: usize) -> LibraryObject {
    LibraryObject::Record(Record {
        id: item(format!("work-{number:05}")),
        csl: [("title".into(), serde_json::json!(format!("Invented work {number}")))]
            .into_iter()
            .collect(),
        added_at: None,
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
    })
}

fn pdf(number: usize, availability: Availability) -> LibraryObject {
    LibraryObject::Attachment(Attachment {
        id: item(format!("pdf-{number:05}")),
        parent: Some(item(format!("work-{number:05}"))),
        title: "Invented PDF".into(),
        media_type: "application/pdf".into(),
        availability,
        content_hash: None,
    })
}

fn section(snapshot: &Snapshot, count: usize) -> PickerSection {
    let rows = snapshot
        .objects()
        .iter()
        .filter_map(|object| crate::picker::row(object, Language::English, Default::default()))
        .take(count)
        .collect();
    PickerSection {
        word: None,
        more: None,
        kind: PickerSectionKind::Best,
        title: None,
        heading: false,
        rows,
    }
}

fn assert_same_menus(left: &[PickerRowMenu], right: &[PickerRowMenu]) {
    assert_eq!(left.len(), right.len());
    for (left, right) in left.iter().zip(right) {
        assert_eq!(left.items, right.items);
        assert!(left.groups == right.groups && left.actions == right.actions);
    }
}

fn pdf_rows(menus: &[PickerRowMenu]) -> Vec<ItemRef> {
    menus
        .iter()
        .filter(|menu| {
            menu.groups
                .iter()
                .flat_map(|group| &group.commands)
                .any(|command| command.id == PickerRowAction::OpenPdf)
        })
        .flat_map(|menu| menu.items.iter().cloned())
        .collect()
}

#[test]
fn bibdesk_links_percent_encode_the_key() {
    assert_eq!(bibdesk_link("vale:2024/b"), "x-bdsk://vale%3A2024%2Fb");
}

#[test]
fn pdf_row_menus_follow_snapshot_refresh() {
    let snapshot = Arc::new(Snapshot::new(vec![record(0), record(1), pdf(0, Availability::OnDisk)]).unwrap());
    let engine = Engine::from_snapshot(snapshot);
    let first = IndexedPdfs::new(engine.snapshot().unwrap());
    let sections = [section(&first.snapshot, 2)];
    let session = PickerSession::default();
    let original = session.row_menus(&engine, &sections, &[]);
    assert_eq!(pdf_rows(&original), [item("work-00000".into())]);
    assert_same_menus(&original, &first.menus(&session, &engine, &sections));

    let fresh = Snapshot::new(vec![
        record(0),
        record(1),
        pdf(0, Availability::Online),
        pdf(1, Availability::CloudPlaceholder),
    ])
    .unwrap();
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            item("work-00000".into()).library,
            LibraryKind::Snapshot,
            crate::SourceCapability::SNAPSHOT,
            fresh,
        ))
        .unwrap();
    let refreshed = IndexedPdfs::new(engine.snapshot().unwrap());
    let updated = session.row_menus(&engine, &sections, &[]);
    assert_eq!(pdf_rows(&updated), [item("work-00001".into())]);
    assert_same_menus(&updated, &refreshed.menus(&session, &engine, &sections));
    assert_same_menus(&original, &first.menus(&session, &engine, &sections));
}

#[test]
fn attachment_menu_opens_and_saves_the_selected_file_and_refuses_stale_choices() {
    use crate::picker::tests::{act, session};
    use serde_json::json;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = ibis_sources::plain_path(&dir.path().canonicalize().unwrap());
    for folder in ["draft", "final"] {
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("table.csv"), folder).unwrap();
    }
    fs::write(root.join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    let library = root.join("invented.bib");
    fs::write(
        &library,
        "@book{atlas,title={Invented Atlas},file={atlas.pdf;Draft:draft/table.csv:text/csv;\
        Final:final/table.csv:text/csv;absent.md;https://example.invalid/online.pdf}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
    let item = shown.highlight.unwrap();
    let commands = &shown.screen.row_menus[0].groups;
    for action in [PickerRowAction::OpenPdf, PickerRowAction::Attachments] {
        assert!(commands.iter().flat_map(|g| &g.commands).any(|c| c.id == action));
    }
    let menu = act(
        &mut picker,
        &engine,
        json!({"intent":"row-action","item":item,"action":"attachments"}),
    );
    let Some(PickerEffect::Attachments { files, .. }) = menu.effect else {
        panic!("file choices")
    };
    assert_eq!(files.len(), 3);
    let mut tables = files.iter().filter(|file| file.label.ends_with("table.csv"));
    let draft = tables.next().unwrap();
    let selected = tables.next().unwrap();
    assert_ne!(draft.id, selected.id);
    assert!(draft.label.contains("Draft") && selected.label.contains("Final"));
    assert!(selected.name.ends_with(".csv") && selected.can_open);
    assert!(
        engine
            .attachment_file(&selected.id, 1024, &Cancellation::default())
            .is_err()
    );
    let open = PickerIntent::OpenAttachment {
        item: item.clone(),
        attachment: selected.id.clone(),
    };
    assert!(matches!(picker.act(&engine, open.clone()).unwrap().effect,
        Some(PickerEffect::Open { uri, page: None }) if uri.ends_with("/final/table.csv")));
    let copy = root.join("copy.csv");
    let save = |replace| PickerIntent::SaveAttachment {
        item: item.clone(),
        attachment: selected.id.clone(),
        destination: copy.to_str().unwrap().to_owned(),
        replace,
    };
    picker.act(&engine, save(false)).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), b"final");
    fs::write(&copy, "unrelated").unwrap();
    assert!(picker.act(&engine, save(false)).is_err());
    fs::write(root.join("final/table.csv"), "new edition").unwrap();
    assert!(picker.act(&engine, open).is_err());
    assert!(picker.act(&engine, save(true)).is_err());
    assert_eq!(fs::read(&copy).unwrap(), b"unrelated");
}

#[test]
fn an_attachment_without_a_pdf_can_be_saved_but_executables_cannot_be_launched() {
    use crate::picker::tests::{act, session};
    use serde_json::json;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = ibis_sources::plain_path(&dir.path().canonicalize().unwrap());
    fs::write(root.join("notes.exe"), "invented bytes").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        fs::write(root.join("script.txt"), "invented").unwrap();
        fs::set_permissions(root.join("script.txt"), fs::Permissions::from_mode(0o700)).unwrap();
        symlink(root.join("notes.exe"), root.join("alias.txt")).unwrap();
    }
    let library = root.join("invented.bib");
    fs::write(
        &library,
        "@book{atlas,title={Invented Atlas},file={:notes.exe:text/plain;script.txt;alias.txt}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
    let item = shown.highlight.unwrap();
    assert!(pdf_rows(&shown.screen.row_menus).is_empty());
    let menu = act(
        &mut picker,
        &engine,
        json!({"intent":"row-action","item":item,"action":"attachments"}),
    );
    let Some(PickerEffect::Attachments { files, .. }) = menu.effect else {
        panic!("file choices")
    };
    assert_eq!(files.len(), if cfg!(unix) { 2 } else { 1 });
    for file in &files {
        assert!(!file.can_open);
        assert!(
            picker
                .act(
                    &engine,
                    PickerIntent::OpenAttachment {
                        item: item.clone(),
                        attachment: file.id.clone()
                    }
                )
                .is_err()
        );
    }
    let copy = root.join("copy.bin");
    let file = files.iter().find(|file| file.label.ends_with("notes.exe")).unwrap();
    let saved = act(
        &mut picker,
        &engine,
        json!({"intent":"save-attachment","item":item,"attachment":file.id,"destination":copy,"replace":false}),
    );
    assert!(saved.effect.is_none());
    assert_eq!(fs::read(&copy).unwrap(), b"invented bytes");
}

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
        session.row_menus_with_pdfs(engine, &self.snapshot, sections, &[], |item| {
            self.parents.contains(item)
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

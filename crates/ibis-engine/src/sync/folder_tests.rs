use super::*;
use crate::{
    Cancellation,
    library::{
        identity::random_id,
        merge::{Conflict, Decision},
    },
    test_support::TestHome,
};
use ibis_core::contract::{Collection, ItemRef, LibraryKind, LibraryObject, Record, Snapshot, events::Event};
use ibis_sources::{LoadedLibrary, SourceCapability, pdf::invented::invented_pdf};
use serde_json::json;
use std::io::Cursor;

fn local(home: &TestHome, name: &str) -> LocalLibrary {
    LocalLibrary::open_in(&home.path().join(name)).unwrap()
}

fn add(library: &mut LocalLibrary, name: &str, pdf: Option<&[u8]>) -> ItemRef {
    let saved = library
        .add(
            serde_json::from_value(json!({"type":"book","title":name})).unwrap(),
            Some(name),
            pdf,
        )
        .unwrap();
    saved.published.unwrap();
    saved.item
}

fn carrier(home: &TestHome, name: &str) -> PathBuf {
    let folder = home.path().join(name);
    fs::create_dir(&folder).unwrap();
    folder
}

fn log_path(folder: &Folder) -> PathBuf {
    folder.root.join(format!("{}.jsonl", folder.device))
}

fn deliver(from: &Folder, to: &Path) {
    let file = log_path(from);
    fs::copy(&file, to.join(file.file_name().unwrap())).unwrap();
}

#[test]
fn collection_rename_delete_membership_and_redirect_cycles_converge_in_both_orders() {
    let home = TestHome::new().unwrap();
    let mut a = local(&home, "a");
    let first = add(&mut a, "Tern", None);
    let second = add(&mut a, "Gannet", None);
    let mut collection = Collection {
        id: ItemRef {
            library: a.id.clone(),
            key: random_id().unwrap(),
        },
        parent: None,
        name: "Coast".into(),
        items: vec![],
    };
    merge::save(&a.db, &LibraryObject::Collection(collection.clone())).unwrap();
    let root = carrier(&home, "exchange-a");
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let mut b = local(&home, "b");
    let other = carrier(&home, "exchange-b");
    deliver(&left, &other);
    let right = Folder::join(&mut b, &other, &a.id).unwrap();
    right.scan(&mut b).unwrap();

    collection.items = vec![first.clone()];
    merge::save(&a.db, &LibraryObject::Collection(collection.clone())).unwrap();
    collection.items = vec![second.clone()];
    merge::save(&b.db, &LibraryObject::Collection(collection.clone())).unwrap();
    left.scan(&mut a).unwrap();
    right.scan(&mut b).unwrap();
    deliver(&left, &other);
    deliver(&right, &root);
    left.scan(&mut a).unwrap();
    right.scan(&mut b).unwrap();
    let snapshot = a.engine().snapshot().unwrap();
    assert!(matches!(&snapshot.get(&collection.id).unwrap().object,
        LibraryObject::Collection(c) if c.items.len() == 2));
    assert_eq!(a.histories().unwrap(), b.histories().unwrap());

    collection.items = vec![first.clone(), second.clone()];
    collection.name = "Northern coast".into();
    merge::save(&a.db, &LibraryObject::Collection(collection.clone())).unwrap();
    a.decide(&a.review().unwrap(), &first, Decision::Redirect(Some(second.clone())))
        .unwrap();
    b.decide(&b.review().unwrap(), &collection.id, Decision::Trash(true))
        .unwrap();
    b.decide(&b.review().unwrap(), &second, Decision::Redirect(Some(first.clone())))
        .unwrap();
    left.scan(&mut a).unwrap();
    right.scan(&mut b).unwrap();
    deliver(&left, &other);
    deliver(&right, &root);
    left.scan(&mut a).unwrap();
    right.scan(&mut b).unwrap();

    let review = a.review().unwrap();
    assert_eq!(review, b.review().unwrap());
    assert_eq!(a.histories().unwrap(), b.histories().unwrap());
    assert!(
        review
            .conflicts
            .iter()
            .any(|issue| matches!(issue, Conflict::Field { item, field, .. }
        if item == &collection.id && field == "live"))
    );
    assert!(
        review
            .conflicts
            .iter()
            .any(|issue| matches!(issue, Conflict::Redirect { .. }))
    );
    assert!(review.resolve(&first).is_none());
    assert!(review.resolve(&second).is_none());
}

#[test]
fn offline_third_peer_holds_the_baseline_until_it_acknowledges_then_restores_with_a_new_id() {
    let home = TestHome::new().unwrap();
    let root = carrier(&home, "exchange");
    let mut a = local(&home, "a");
    let pdf = invented_pdf(&["Terns over invented water"], None);
    let item = add(&mut a, "Tern", Some(&pdf));
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let mut b = local(&home, "b");
    let middle = Folder::join(&mut b, &root, &a.id).unwrap();
    middle.scan(&mut b).unwrap();
    let mut c = local(&home, "c");
    let third = Folder::join(&mut c, &root, &a.id).unwrap();
    third.scan(&mut c).unwrap();
    assert_eq!(left.scan(&mut a).unwrap().waiting_for_peers, 0);

    assert!(left.compact(&mut a, &[]).unwrap().compacted_through.is_none());
    let retained = fs::read(log_path(&left)).unwrap();
    middle.scan(&mut b).unwrap();
    assert_eq!(left.scan(&mut a).unwrap().waiting_for_peers, 1);
    assert_eq!(fs::read(log_path(&left)).unwrap(), retained);
    drop(c);

    let mut c = local(&home, "c");
    Folder::resume(&c).unwrap().unwrap().scan(&mut c).unwrap();
    let compacted = left.scan(&mut a).unwrap();
    assert_eq!(compacted.waiting_for_peers, 0);
    assert!(compacted.compacted_through.is_some());
    assert!(fs::read(log_path(&left)).unwrap().len() < retained.len());
    a.decide(&a.review().unwrap(), &item, Decision::Trash(true)).unwrap();
    left.scan(&mut a).unwrap();

    let backup = c.backup(Cursor::new(Vec::new())).unwrap().into_inner();
    let mut restored = local(&home, "restored");
    restored.restore(Cursor::new(backup)).unwrap();
    let fresh = Folder::join(&mut restored, &root, &a.id).unwrap();
    assert_ne!(fresh.device, third.device);
    fresh.scan(&mut restored).unwrap();
    assert!(restored.review().unwrap().trashed.contains(&item));
    assert_eq!(a.histories().unwrap(), restored.histories().unwrap());

    let unpublished = add(&mut c, "Offline", None);
    middle.scan(&mut b).unwrap();
    left.compact(&mut a, std::slice::from_ref(&third.device)).unwrap();
    assert_eq!(third.scan(&mut c).unwrap().problem, Some(SyncProblem::Rejoin));
    assert!(c.engine().snapshot().unwrap().get(&unpublished).is_some());
    let backup = c.backup(Cursor::new(Vec::new())).unwrap().into_inner();
    let mut rejoined = local(&home, "rejoined");
    rejoined.restore(Cursor::new(backup)).unwrap();
    let replacement = Folder::join(&mut rejoined, &root, &a.id).unwrap();
    assert_eq!(
        replacement.scan(&mut rejoined).unwrap().problem,
        Some(SyncProblem::Review)
    );
    assert!(!log_path(&replacement).exists());
    let review = replacement.restore_review(&rejoined).unwrap();
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].item(), &unpublished);
    replacement.approve_restore(&mut rejoined, &review).unwrap();
    assert!(replacement.scan(&mut rejoined).unwrap().problem.is_none());
    left.scan(&mut a).unwrap();
    assert!(a.engine().snapshot().unwrap().get(&unpublished).is_some());
}

#[test]
fn a_partial_tail_never_advances_replay_and_own_repair_refuses_a_fork() {
    let home = TestHome::new().unwrap();
    let mut a = local(&home, "a");
    let first = add(&mut a, "Tern", None);
    let root = carrier(&home, "exchange");
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let mut b = local(&home, "b");
    let right = Folder::join(&mut b, &root, &a.id).unwrap();
    right.scan(&mut b).unwrap();
    let watch = b.engine().subscribe(|| {}).unwrap();
    watch.snapshot();

    let prior = fs::read(log_path(&left)).unwrap();
    let second = add(&mut a, "Gannet", None);
    left.scan(&mut a).unwrap();
    let bytes = fs::read(log_path(&left)).unwrap();
    fs::write(log_path(&left), &bytes[..bytes.len() - 1]).unwrap();
    let waiting = right.scan(&mut b).unwrap();
    assert_eq!(waiting.problem, Some(SyncProblem::Waiting));
    assert!(b.engine().snapshot().unwrap().get(&first).is_some());
    assert!(b.engine().snapshot().unwrap().get(&second).is_none());
    assert_eq!(right.scan(&mut b).unwrap().not_syncing_since, waiting.not_syncing_since);

    drop(a);
    let mut a = local(&home, "a");
    assert!(
        Folder::resume(&a)
            .unwrap()
            .unwrap()
            .scan(&mut a)
            .unwrap()
            .problem
            .is_none()
    );
    assert_eq!(fs::read(log_path(&left)).unwrap(), bytes);
    assert!(right.scan(&mut b).unwrap().not_syncing_since.is_none());
    assert!(b.engine().snapshot().unwrap().get(&second).is_some());
    let snap = watch.snapshot();
    assert!(
        matches!(&snap.changes.last().unwrap().event, Event::Library { objects: 2, sync: Some(health), .. }
        if health.problem.is_none())
    );
    let mut fork = prior;
    fork.extend_from_slice(b"foreign tail");
    fs::write(log_path(&left), &fork).unwrap();
    assert_eq!(left.scan(&mut a).unwrap().problem, Some(SyncProblem::Fork));
    assert_eq!(fs::read(log_path(&left)).unwrap(), fork);
}

#[test]
fn an_unknown_format_keeps_the_verified_prefix_and_pauses_outbound_history() {
    let home = TestHome::new().unwrap();
    let mut a = local(&home, "a");
    let first = add(&mut a, "Tern", None);
    let root = carrier(&home, "exchange");
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let mut b = local(&home, "b");
    let right = Folder::join(&mut b, &root, &a.id).unwrap();
    right.scan(&mut b).unwrap();
    let b_wire = fs::read(log_path(&right)).unwrap();
    let second = add(&mut a, "Gannet", None);
    left.scan(&mut a).unwrap();
    let prefix = fs::read(log_path(&left)).unwrap();
    let third = add(&mut a, "Gull", None);
    left.scan(&mut a).unwrap();
    let wire = fs::read(log_path(&left)).unwrap();
    let unknown = std::str::from_utf8(&wire[prefix.len()..])
        .unwrap()
        .replacen("\"version\":1", "\"version\":2", 1);
    fs::write(log_path(&left), [prefix, unknown.into_bytes()].concat()).unwrap();
    let local = add(&mut b, "Kingfisher", None);
    assert_eq!(right.scan(&mut b).unwrap().problem, Some(SyncProblem::Format));
    let view = b.engine().snapshot().unwrap();
    for present in [&first, &second, &local] {
        assert!(view.get(present).is_some());
    }
    assert!(view.get(&third).is_none());
    assert_eq!(fs::read(log_path(&right)).unwrap(), b_wire);
    fs::write(log_path(&left), wire).unwrap();
    assert!(right.scan(&mut b).unwrap().problem.is_none());
    assert!(b.engine().snapshot().unwrap().get(&third).is_some());
}

#[test]
fn exported_sync_history_carries_no_zotero_projection() {
    let home = TestHome::new().unwrap();
    let mut a = local(&home, "a");
    let id = ItemRef {
        library: LibraryId::digest(b"invented group"),
        key: "ITEM0001".into(),
    };
    let provider = Record {
        id: id.clone(),
        csl: serde_json::from_value(json!({"type":"book","title":"Invented private Zotero title"})).unwrap(),
        citation_keys: vec![],
        aliases: vec!["from-better-bibtex".into()],
        warnings: vec![],
        identifiers: vec![],
        added_at: None,
    };
    let source = LoadedLibrary::new(
        id.library,
        LibraryKind::Zotero,
        SourceCapability::SNAPSHOT,
        Snapshot::new(vec![LibraryObject::Record(provider)]).unwrap(),
    );
    a.import(&source, &Cancellation::default()).unwrap();
    let saved = a.engine().snapshot().unwrap();
    assert_eq!(
        saved.objects()[0].object.as_record().unwrap().csl["title"],
        "Invented private Zotero title"
    );

    let root = carrier(&home, "exchange");
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let wire = fs::read_to_string(log_path(&left)).unwrap();
    for private in ["Invented private Zotero title", "ITEM0001", "from-better-bibtex"] {
        assert!(!wire.contains(private));
    }
    let mut b = local(&home, "b");
    Folder::join(&mut b, &root, &a.id).unwrap().scan(&mut b).unwrap();
    assert_eq!(a.histories().unwrap(), b.histories().unwrap());
    assert!(
        b.engine().snapshot().unwrap().objects()[0]
            .object
            .as_record()
            .unwrap()
            .csl
            .get("title")
            .is_none()
    );
}

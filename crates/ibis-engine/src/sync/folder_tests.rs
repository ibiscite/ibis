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

/// Computers that edit while apart, each with its own copy of the folder. A
/// cloud client brings the others' files late, twice, half-copied or in an
/// older version, and Ibis can stop at any point of a write.
struct Apart {
    home: TestHome,
    sides: Vec<Side>,
    /// What was typed and that nobody who saw it has replaced.
    typed: BTreeMap<(ItemRef, &'static str), Vec<String>>,
    count: usize,
}

struct Side {
    library: LocalLibrary,
    folder: Folder,
    name: String,
    /// Every version of this computer's file, as a cloud client saw it.
    versions: Vec<Vec<u8>>,
}

impl Side {
    fn scan(&mut self) -> SyncHealth {
        let health = self.folder.scan(&mut self.library).unwrap();
        self.sent();
        health
    }

    fn sent(&mut self) {
        if let Ok(now) = fs::read(log_path(&self.folder))
            && self.versions.last() != Some(&now)
        {
            self.versions.push(now);
        }
    }

    fn objects(&self) -> Vec<LibraryObject> {
        crate::library::store::read_objects(&self.library.db, &self.library.id).unwrap()
    }

    /// Everything a person can see here: what is saved, and each choice of a conflict.
    fn shown(&self) -> String {
        let review = self.library.review().unwrap();
        format!(
            "{}{:?}",
            serde_json::to_string(&self.objects()).unwrap(),
            review.conflicts
        )
    }
}

impl Apart {
    fn new() -> (Self, Vec<ItemRef>) {
        let home = TestHome::new().unwrap();
        let mut a = local(&home, "0");
        let first = add(&mut a, "Tern", None);
        let second = add(&mut a, "Gannet", None);
        let id = || ItemRef {
            library: a.id.clone(),
            key: random_id().unwrap(),
        };
        let (group, note) = (id(), id());
        let collection = Collection {
            id: group.clone(),
            parent: None,
            name: "Coast".into(),
            items: vec![],
        };
        merge::save(&a.db, &LibraryObject::Collection(collection)).unwrap();
        let text = ibis_core::contract::Note {
            id: note.clone(),
            parent: Some(first.clone()),
            text: "Start".into(),
        };
        merge::save(&a.db, &LibraryObject::Note(text)).unwrap();
        let folder = Folder::seed(&mut a, &carrier(&home, "folder0")).unwrap();
        let shared = a.id.clone();
        let mut sides = vec![Side {
            library: a,
            folder,
            name: "0".into(),
            versions: vec![],
        }];
        sides[0].scan();
        for name in ["1", "2"] {
            let mut library = local(&home, name);
            let root = carrier(&home, &format!("folder{name}"));
            deliver(&sides[0].folder, &root);
            let folder = Folder::join(&mut library, &root, &shared).unwrap();
            sides.push(Side {
                library,
                folder,
                name: name.into(),
                versions: vec![],
            });
            assert!(sides.last_mut().unwrap().scan().problem.is_none());
        }
        let world = Self {
            home,
            sides,
            typed: BTreeMap::new(),
            count: 0,
        };
        (world, vec![first, second, group, note])
    }

    fn step(&mut self, items: &[ItemRef], who: usize, what: usize, pick: usize) {
        let other = (who + 1 + pick % 2) % 3;
        match what {
            0..=6 => self.edit(items, who, what, pick),
            7 | 8 => {
                self.sides[who].scan();
            }
            // Ibis stopped partway through its own file, or before writing it.
            9 => {
                let path = log_path(&self.sides[who].folder);
                let bytes = fs::read(&path).unwrap();
                fs::write(&path, &bytes[..bytes.len() - pick % (bytes.len() / 2)]).unwrap();
                self.sides[who].library = local(&self.home, &self.sides[who].name);
            }
            10 => {
                let side = &mut self.sides[who];
                let _ = side.folder.compact(&mut side.library, &[]).unwrap();
                side.sent();
            }
            // The other file arrives whole, half-copied, in an older version, or as a conflicted copy.
            _ => {
                let from = &self.sides[who];
                let (now, any) = (
                    from.versions.last().unwrap(),
                    &from.versions[pick % from.versions.len()],
                );
                let bytes = match what {
                    11 | 12 => &now[..],
                    13 => &now[..pick % now.len()],
                    _ => &any[..],
                };
                let name = if what == 15 {
                    format!("{} (conflicted copy).jsonl", from.folder.device)
                } else {
                    format!("{}.jsonl", from.folder.device)
                };
                fs::write(self.sides[other].folder.root.join(name), bytes).unwrap();
            }
        }
    }

    fn edit(&mut self, items: &[ItemRef], who: usize, what: usize, pick: usize) {
        self.count += 1;
        let word = format!("w{}w", self.count);
        let side = &mut self.sides[who];
        let before = side.shown();
        let review = side.library.review().unwrap();
        let record = &items[pick % 2];
        let mut objects = side.objects().into_iter();
        let mut change = |item: &ItemRef, edit: &dyn Fn(&mut LibraryObject)| {
            let mut object = objects.find(|object| object.id() == item).unwrap();
            edit(&mut object);
            merge::save(&side.library.db, &object).is_ok()
        };
        let (item, field, done) = match what {
            0 | 1 => {
                let shown = side.library.engine().snapshot().unwrap();
                let Some(row) = shown.get(record) else { return };
                let (mut fields, mut key, mut name) = (row.object.as_record().unwrap().csl.clone(), None, "key");
                if what == 0 {
                    name = ["title", "publisher"][pick / 2 % 2];
                    fields.insert(name.into(), json!(word));
                } else {
                    key = Some(word.as_str());
                }
                let saved = side.library.edit(record, &row.fingerprints.full, fields, key);
                (record, name, saved.is_ok())
            }
            2 => {
                let text = word.clone();
                let done = change(&items[3], &|object| {
                    let LibraryObject::Note(note) = object else { panic!() };
                    note.text = text.clone();
                });
                (&items[3], "text", done)
            }
            3 => {
                let name = word.clone();
                let done = change(&items[2], &|object| {
                    let LibraryObject::Collection(group) = object else {
                        panic!()
                    };
                    group.name = name.clone();
                });
                (&items[2], "name", done)
            }
            4 => {
                change(&items[2], &|object| {
                    let LibraryObject::Collection(group) = object else {
                        panic!()
                    };
                    if group.items.contains(record) {
                        group.items.retain(|item| item != record);
                    } else {
                        group.items.push(record.clone());
                    }
                });
                return;
            }
            5 => {
                let (item, trash) = (&items[pick % 4], !review.trashed.contains(&items[pick % 4]));
                let decision = match pick / 4 % 3 {
                    0 if pick % 4 < 2 && trash => Decision::Redirect(Some(items[1 - pick % 2].clone())),
                    1 if pick % 4 < 2 => Decision::Redirect(None),
                    _ => Decision::Trash(trash),
                };
                let _ = side.library.decide(&review, item, decision);
                return;
            }
            _ => {
                let Some(Conflict::Field { item, field, choices }) =
                    review.conflicts.get(pick % review.conflicts.len().max(1))
                else {
                    return;
                };
                let value = choices[pick % choices.len()].clone();
                let decision = Decision::Choose {
                    field: field.clone(),
                    value: value.clone(),
                };
                if side.library.decide(&review, item, decision).is_ok() {
                    let name = match field.as_str() {
                        "csl/title" => "title",
                        "csl/publisher" => "publisher",
                        "citation_keys" => "key",
                        "text" => "text",
                        "name" => "name",
                        _ => return,
                    };
                    let (chosen, seen) = (value.to_string(), format!("{choices:?}"));
                    if let Some(typed) = self.typed.get_mut(&(item.clone(), name)) {
                        typed.retain(|word| chosen.contains(word) || !seen.contains(word));
                    }
                }
                return;
            }
        };
        if done {
            let typed = self.typed.entry((item.clone(), field)).or_default();
            typed.retain(|word| !before.contains(word));
            typed.push(word);
        }
    }

    /// Every file arrives whole until nobody has anything left to say.
    fn settle(&mut self) {
        for round in 0.. {
            let written = |world: &Self| world.sides.iter().map(|side| side.versions.len()).sum::<usize>();
            let before = written(self);
            let health: Vec<_> = self.sides.iter_mut().map(Side::scan).collect();
            let quiet = written(self) == before
                && health
                    .iter()
                    .all(|health| health.problem.is_none() && health.waiting_for_peers == 0);
            assert!(quiet || round < 12, "never settles: {health:?}");
            for from in 0..3 {
                for to in (0..3).filter(|to| *to != from) {
                    deliver(&self.sides[from].folder, &self.sides[to].folder.root);
                }
            }
            if quiet && round > 2 {
                break;
            }
        }
        for side in &self.sides {
            assert_eq!(
                side.library.histories().unwrap(),
                self.sides[0].library.histories().unwrap()
            );
            assert_eq!(side.library.review().unwrap(), self.sides[0].library.review().unwrap());
            let shown = side.shown();
            for (field, words) in &self.typed {
                for word in words {
                    assert!(shown.contains(word), "{word} in {field:?} is gone from {}", side.name);
                }
            }
        }
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(12),
        failure_persistence: None,
        ..Default::default()
    })]
    #[test]
    fn computers_that_were_apart_end_the_same_and_nothing_typed_is_gone(
        steps in proptest::collection::vec((0usize..3, 0usize..16, 0usize..100_000), 1..40)
    ) {
        let (mut world, items) = Apart::new();
        for (who, what, pick) in steps {
            world.step(&items, who, what, pick);
        }
        world.settle();
    }
}

/// Two computers with one library each, both up to date.
fn paired(home: &TestHome) -> (LocalLibrary, Folder, LocalLibrary, Folder) {
    let root = carrier(home, "exchange");
    let mut a = local(home, "a");
    add(&mut a, "Tern", None);
    let left = Folder::seed(&mut a, &root).unwrap();
    left.scan(&mut a).unwrap();
    let mut b = local(home, "b");
    let right = Folder::join(&mut b, &root, &a.id).unwrap();
    right.scan(&mut b).unwrap();
    left.scan(&mut a).unwrap();
    (a, left, b, right)
}

/// A third computer joined, and the one that tidies its file has not heard of it.
#[test]
fn a_computer_catches_up_after_a_baseline_replaced_what_it_had_not_read() {
    let home = TestHome::new().unwrap();
    let (mut a, left, mut b, right) = paired(&home);
    let mut c = local(&home, "c");
    let apart = carrier(&home, "apart");
    deliver(&left, &apart);
    let third = Folder::join(&mut c, &apart, &a.id).unwrap();
    assert_eq!(third.scan(&mut c).unwrap().problem, None);
    let late = add(&mut a, "Gull", None);
    left.scan(&mut a).unwrap();
    right.scan(&mut b).unwrap();
    for _ in 0..2 {
        left.compact(&mut a, &[]).unwrap();
        right.scan(&mut b).unwrap();
    }
    assert!(left.scan(&mut a).unwrap().compacted_through.is_some());
    deliver(&left, &apart);
    assert_eq!(third.scan(&mut c).unwrap().problem, None);
    assert!(c.engine().snapshot().unwrap().get(&late).is_some());
}

#[test]
fn a_half_copied_pdf_holds_back_no_other() {
    let home = TestHome::new().unwrap();
    let (mut a, left, mut b, right) = paired(&home);
    let mut names: Vec<_> = ["Gull", "Heron"]
        .map(|name| {
            let pdf = invented_pdf(&[name], None);
            add(&mut a, name, Some(&pdf));
            Fingerprint::of_bytes(&pdf).as_str().to_owned()
        })
        .into();
    names.sort();
    left.scan(&mut a).unwrap();
    let first = left
        .root
        .join(&left.device)
        .join("pdf")
        .join(format!("{}.pdf", names[0]));
    let whole = fs::read(&first).unwrap();
    fs::write(&first, &whole[..whole.len() / 2]).unwrap();
    let health = right.scan(&mut b).unwrap();
    assert_eq!(
        (health.problem, health.outstanding_files),
        (Some(SyncProblem::Damaged), 1)
    );
    fs::write(&first, &whole).unwrap();
    let health = right.scan(&mut b).unwrap();
    assert_eq!((health.problem, health.outstanding_files), (None, 0));
}

/// A profile folder moved to a new computer, with the old one still in use.
#[test]
fn a_copied_profile_never_looks_in_step_with_the_one_it_came_from() {
    let home = TestHome::new().unwrap();
    let (a, _, mut b, right) = paired(&home);
    let database = a.root.join("library.sqlite");
    let twin = local(&home, "twin");
    let to = twin.root.join("library.sqlite");
    drop((a, twin));
    fs::copy(&database, &to).unwrap();
    let (mut a, mut twin) = (local(&home, "a"), local(&home, "twin"));
    let left = Folder::resume(&a).unwrap().unwrap();
    let same = Folder::resume(&twin).unwrap().unwrap();
    assert_eq!(left.device, same.device);
    add(&mut a, "Gull", None);
    assert_eq!(left.scan(&mut a).unwrap().problem, None);
    // Even before it says anything of its own.
    assert_eq!(same.scan(&mut twin).unwrap().problem, Some(SyncProblem::Fork));
    add(&mut twin, "Heron", None);
    assert_eq!(same.scan(&mut twin).unwrap().problem, Some(SyncProblem::Fork));
    // The cloud keeps the twin's file and the others say so.
    right.scan(&mut b).unwrap();
    let own = log_path(&left);
    let lines = fs::read(&own).unwrap();
    let from: Vec<u8> = twin
        .db
        .prepare("SELECT line FROM sync_out ORDER BY counter")
        .unwrap()
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .unwrap()
        .flat_map(|line| line.unwrap())
        .collect();
    assert_ne!(from, lines);
    fs::write(&own, &from).unwrap();
    assert_eq!(left.scan(&mut a).unwrap().problem, Some(SyncProblem::Fork));
    assert_eq!(right.scan(&mut b).unwrap().problem, Some(SyncProblem::Fork));
}

use super::*;
use crate::test_support::TestHome;
use ibis_core::contract::{Annotation, Csl, Tag};
use ibis_sources::pdf::invented::invented_pdf;

fn add(local: &mut LocalLibrary, name: &str) -> ItemRef {
    let csl: Csl = serde_json::from_value(json!({"type":"book","title":name,"author":[{"family":"Tern"}]})).unwrap();
    let saved = local.add(csl, Some(name), None).unwrap();
    saved.published.unwrap();
    saved.item
}

fn peer(home: &TestHome, name: &str, original: &LocalLibrary) -> LocalLibrary {
    let mut local = LocalLibrary::open_in(&home.path().join(name)).unwrap();
    local.id = original.id.clone();
    local
        .db
        .execute("UPDATE library SET id=?", [local.id.as_str()])
        .unwrap();
    local.replay(&original.histories().unwrap()).unwrap();
    local
}

fn edit(local: &mut LocalLibrary, item: &ItemRef, field: &str, value: Value, key: Option<&str>) {
    let view = local.engine().snapshot().unwrap();
    let row = view.get(item).unwrap();
    let mut csl = row.object.as_record().unwrap().csl.clone();
    csl.insert(field.into(), value);
    local
        .edit(item, &row.fingerprints.full, csl, key)
        .unwrap()
        .published
        .unwrap();
}

fn converge(a: &mut LocalLibrary, b: &mut LocalLibrary) -> Review {
    let left = a.histories().unwrap();
    let right = b.histories().unwrap();
    for _ in 0..2 {
        a.replay(&right).unwrap();
        b.replay(&left).unwrap();
    }
    assert_eq!(a.histories().unwrap(), b.histories().unwrap());
    assert_eq!(a.engine().snapshot().unwrap(), b.engine().snapshot().unwrap());
    let review = a.review().unwrap();
    assert_eq!(review, b.review().unwrap());
    review
}

#[test]
fn replay_merges_fields_and_memberships_and_review_observes_both_ordered_author_lists() {
    let home = TestHome::new().unwrap();
    let mut a = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let first = add(&mut a, "Draft");
    let second = add(&mut a, "Journal");
    let mut tag = Tag {
        id: ItemRef {
            library: a.id.clone(),
            key: random_id().unwrap(),
        },
        name: "Studies".into(),
        items: vec![],
    };
    save(&a.db, &LibraryObject::Tag(tag.clone())).unwrap();
    let mut b = peer(&home, "b", &a);
    for (local, id) in [(&mut a, &first), (&mut b, &second)] {
        tag.items = vec![id.clone()];
        save(&local.db, &LibraryObject::Tag(tag.clone())).unwrap();
    }
    edit(&mut a, &first, "title", json!("Tide"), None);
    edit(&mut b, &first, "publisher", json!("Lake"), None);
    let left = json!([{"family":"North"},{"family":"West"}]);
    let right = json!([{"family":"West"},{"family":"North"}]);
    edit(&mut a, &first, "author", left.clone(), None);
    edit(&mut b, &first, "author", right, None);
    let before = a.review().unwrap();
    let review = converge(&mut a, &mut b);
    assert!(
        matches!(&review.conflicts[..],[Conflict::Field{field,choices,..}] if field=="csl/author" && choices.len()==2)
    );
    let choose = || Decision::Choose {
        field: "csl/author".into(),
        value: left.clone(),
    };
    assert!(a.decide(&before, &first, choose()).is_err());
    a.decide(&review, &first, choose()).unwrap();
    assert!(converge(&mut a, &mut b).conflicts.is_empty());
    let view = b.engine().snapshot().unwrap();
    let fields = &view.get(&first).unwrap().object.as_record().unwrap().csl;
    assert_eq!(fields["title"], "Tide");
    assert_eq!(fields["publisher"], "Lake");
    assert_eq!(fields["author"], left);
    assert!(matches!(&view.get(&tag.id).unwrap().object,LibraryObject::Tag(t) if t.items.len()==2));
}

#[test]
fn competing_redirects_cycles_and_retired_claims_need_explicit_choices() {
    for cycle in [true, false] {
        let home = TestHome::new().unwrap();
        let mut a = LocalLibrary::open_in(&home.config_dir()).unwrap();
        let x = add(&mut a, "One");
        let y = add(&mut a, "Two");
        let z = add(&mut a, "Three");
        let mut b = peer(&home, "b", &a);
        a.decide(&a.review().unwrap(), &x, Decision::Redirect(Some(y.clone())))
            .unwrap();
        let (from, to) = if cycle { (&y, &x) } else { (&x, &z) };
        b.decide(&b.review().unwrap(), from, Decision::Redirect(Some(to.clone())))
            .unwrap();
        let review = converge(&mut a, &mut b);
        assert_eq!(review.resolve(&x), None);
        assert_eq!(review.conflicts.len(), 1);
        if cycle {
            a.decide(&review, &y, Decision::Redirect(None)).unwrap();
        } else {
            a.decide(
                &review,
                &x,
                Decision::Choose {
                    field: "redirect".into(),
                    value: json!(y),
                },
            )
            .unwrap();
        }
        let final_review = converge(&mut a, &mut b);
        assert_eq!(final_review.resolve(&x), Some(&y));
        assert_eq!(b.engine().snapshot().unwrap().unique_key_owner("One"), Some(&y));
    }
}

#[test]
fn case_folded_claims_block_key_output_and_delete_versus_edit_keeps_the_edit() {
    let home = TestHome::new().unwrap();
    let mut a = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let x = add(&mut a, "One");
    let y = add(&mut a, "Two");
    let z = add(&mut a, "Three");
    let mut b = peer(&home, "b", &a);
    edit(&mut a, &x, "title", json!("North"), Some("Tide"));
    edit(&mut b, &y, "title", json!("South"), Some("TIDE"));
    edit(&mut b, &z, "title", json!("West"), None);
    a.decide(&a.review().unwrap(), &z, Decision::Trash(true)).unwrap();
    let review = converge(&mut a, &mut b);
    assert_eq!(review.conflicts.len(), 2);
    let view = a.engine().snapshot().unwrap();
    for id in [&x, &y] {
        let request =
            serde_json::from_value(json!({"items":[{"item":id}],"output":{"kind":"key","syntax":"pandoc"}})).unwrap();
        let result = ibis_core::syntax::cite(&view, &request).unwrap();
        assert!(matches!(
            &result.outcomes[..],
            [ibis_core::contract::ItemOutcome::Refused { .. }]
        ));
        assert!(result.text.is_empty());
    }
    assert!(view.get(&z).is_none());
    a.decide(
        &review,
        &y,
        Decision::ReleaseKey {
            key: "tide".into(),
            replacement: Some("South".into()),
        },
    )
    .unwrap();
    a.decide(&a.review().unwrap(), &z, Decision::Trash(false)).unwrap();
    assert!(converge(&mut a, &mut b).conflicts.is_empty());
    let view = b.engine().snapshot().unwrap();
    assert_eq!(view.unique_key_owner("Tide"), Some(&x));
    assert_eq!(view.unique_key_owner("South"), Some(&y));
    assert_eq!(view.get(&z).unwrap().object.as_record().unwrap().csl["title"], "West");
}

#[test]
fn version_preview_keeps_the_cited_edition_locator_and_mark() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let saved = local
        .add(
            serde_json::from_value(json!({"title":"Tide","type":"book"})).unwrap(),
            Some("Draft"),
            Some(&invented_pdf(&["Draft"], None)),
        )
        .unwrap();
    saved.published.unwrap();
    let draft = saved.item;
    let journal = add(&mut local, "Journal");
    let view = local.engine().snapshot().unwrap();
    let attachment = view
        .objects()
        .iter()
        .find(|r| matches!(r.object, LibraryObject::Attachment(_)))
        .unwrap()
        .object
        .id();
    let mark = ItemRef {
        library: draft.library.clone(),
        key: random_id().unwrap(),
    };
    let annotation = LibraryObject::Annotation(Annotation {
        id: mark.clone(),
        parent: attachment.clone(),
        page_label: Some("iv".into()),
        page_index: Some(0),
        text: "Draft".into(),
        comment: String::new(),
    });
    save(&local.db, &annotation).unwrap();
    let cite: CitationItem =
        serde_json::from_value(json!({"item":draft,"annotation":mark,"locator":{"term":"page","value":"iv"}})).unwrap();
    assert!(local.preview_replacement(&cite, &journal).is_err());
    local
        .decide(
            &local.review().unwrap(),
            &draft,
            Decision::Relate {
                other: journal.clone(),
                related: true,
            },
        )
        .unwrap();
    let proposal = local.preview_replacement(&cite, &journal).unwrap();
    assert_eq!(proposal.original, cite);
    assert_eq!(proposal.replacement.locator, cite.locator);
    assert_eq!(proposal.replacement.annotation, None);
    assert_eq!(proposal.cited.citation_key(), Ok(Some("Draft")));
    assert_eq!(proposal.proposed.citation_key(), Ok(Some("Journal")));
    assert_eq!(
        local.engine().snapshot().unwrap().get(&mark).unwrap().object,
        annotation
    );
}

#[test]
fn pinned_replay_matches_the_plain_copy_and_rejects_missing_dependencies() {
    let mut journal: History = serde_json::from_str(include_str!("../../../../fixtures/sync/replay.json")).unwrap();
    let expected: Value = serde_json::from_str(include_str!("../../../../fixtures/sync/backup-item.json")).unwrap();
    assert_eq!(
        serde_json::to_value(journal.object(&journal.values().unwrap()).unwrap()).unwrap(),
        expected
    );
    journal.changes.remove(0);
    assert!(journal.values().is_err());
}

proptest::proptest! {
    #[test]
    fn three_offline_branches_converge_after_partial_delivery(titles in proptest::array::uniform3("[A-D]{1,3}"), order in 0usize..3) {
        let base:History=serde_json::from_str(include_str!("../../../../fixtures/sync/replay.json")).unwrap();
        let branches=titles.map(|title|{
            let mut h=base.clone();
            h.change(&h.values().unwrap(),Fields::from([("csl/title".into(),json!(title))])).unwrap();
            h
        });
        let mut forward=base.clone();
        let mut other=base;
        for i in 0..3 {
            forward.join(&branches[i]).unwrap();
            other.join(&branches[(order+3-i)%3]).unwrap();
        }
        other.join(&forward).unwrap();
        proptest::prop_assert_eq!(forward,other);
    }
}

#[test]
#[ignore = "100k invented records, run explicitly with --ignored --nocapture"]
fn measure_offline_replay() {
    use std::time::Instant;
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let rows: Vec<_> = (0..100_000)
        .map(|i| {
            let mut record: LibraryObject =
                serde_json::from_str(include_str!("../../../../fixtures/sync/backup-item.json")).unwrap();
            if let LibraryObject::Record(r) = &mut record {
                r.id.library = local.id.clone();
                r.id.key = format!("{i:032x}");
                r.citation_keys[0].value = format!("Tern{i}");
                r.csl.insert("title".into(), json!(format!("Tide study {i}")));
            }
            History::new(&record).unwrap()
        })
        .collect();
    let bytes = serde_json::to_vec(&rows).unwrap().len();
    let start = Instant::now();
    local.replay(&rows).unwrap();
    let replay = start.elapsed();
    drop(rows);
    let path = local.root.join("library.sqlite");
    drop(local);
    let start = Instant::now();
    let local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(local.engine().snapshot().unwrap().objects().len(), 100_000);
    eprintln!(
        "100k histories {bytes} bytes, SQLite {} bytes, replay {replay:?}, reopen {elapsed:?}",
        path.metadata().unwrap().len()
    );
}

#[test]
fn invalid_parent_or_unknown_scope_rolls_back_the_entire_replay() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let mut record: History = serde_json::from_str(include_str!("../../../../fixtures/sync/replay.json")).unwrap();
    record.item.library = local.id.clone();
    let mut child = History::new(&LibraryObject::Note(ibis_core::contract::Note {
        id: ItemRef {
            library: local.id.clone(),
            key: random_id().unwrap(),
        },
        parent: Some(ItemRef {
            library: LibraryId::digest(b"another library"),
            key: record.item.key.clone(),
        }),
        text: "Cross-library".into(),
    }))
    .unwrap();
    assert!(local.replay(&[record.clone(), child.clone()]).is_err());
    child.item.library = LibraryId::digest(b"another library");
    assert!(local.replay(&[record, child]).is_err());
    assert!(local.histories().unwrap().is_empty());
}

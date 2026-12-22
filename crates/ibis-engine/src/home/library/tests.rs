use super::*;
use HomeLibraryChange::*;
use ibis_core::contract::Language;

fn window(dir: &Path) -> Work {
    Work::local(
        &dir.join("settings.json"),
        Words(Language::English),
        crate::Engine::new().unwrap().without_file_watches(),
    )
}
fn read(work: &Work, query: HomeLibraryQuery) -> HomeLibraryView {
    Browse::default()
        .read(
            HomeBrowseRequest {
                query,
                select_all: Some(true),
                language: Language::English,
            },
            &work.settings,
        )
        .unwrap()
}
fn add(work: &Work, key: &str) {
    work.change_library(Add {
        key: key.into(),
        title: format!("Invented {key}"),
        venue: "Harbour".into(),
        author: "Ash".into(),
        year: "2024".into(),
        notes: String::new(),
    })
    .unwrap();
}
#[test]
fn stale_batches_do_nothing_and_undo_guards_both_sides_of_a_merge() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "moon");
    add(&w, "sun");
    let query = HomeLibraryQuery::default();
    let trash = read(
        &w,
        HomeLibraryQuery {
            trash: true,
            ..Default::default()
        },
    );
    assert!(!trash.can_add && !trash.can_select_all);
    let initial = read(&w, query.clone());
    assert!(initial.rows.iter().all(|row| !row.can_open));
    let mut items = initial.selection;
    w.change_library(SetVenue {
        items: vec![items[1].clone()],
        venue: "Atlas".into(),
    })
    .unwrap();
    assert!(w.change_library(Trash { items: items.clone() }).is_err());
    assert_eq!(read(&w, query.clone()).total, 2);
    w.change_library(Undo {}).unwrap();
    let view = read(&w, query.clone());
    assert!(view.rows.iter().all(|r| r.venue == "Harbour"));
    items = view.selection;
    w.change_library(Merge {
        keep: items[0].clone(),
        retire: items[1].clone(),
    })
    .unwrap();
    let view = read(&w, query.clone());
    assert!(view.can_undo);
    assert_eq!(view.total, 1);
    w.change_library(Undo {}).unwrap();
    let view = read(&w, query.clone());
    assert_eq!(view.total, 2);
    w.change_library(SetVenue {
        items: view.selection,
        venue: "Atlas".into(),
    })
    .unwrap();
    let mut local = LocalLibrary::connect(dir.path()).unwrap();
    let snap = merge::committed(&local.db, &local.id).unwrap();
    let row = &snap.objects()[0];
    let mut fields = row.object.as_record().unwrap().csl.clone();
    fields.insert("title".into(), json!("Another window"));
    let _ = local
        .edit(row.object.id(), &row.fingerprints.full, fields, None)
        .unwrap();
    assert!(!read(&w, query.clone()).can_undo);
    assert!(w.change_library(Undo {}).is_err());
    assert!(read(&w, query).rows.iter().all(|r| r.venue == "Atlas"));
}
#[test]
fn collection_deletion_keeps_works_and_only_confirmed_trash_can_be_purged() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "stone");
    add(&w, "leaf");
    w.change_library(CreateCollection { name: "Field".into() }).unwrap();
    let all = || read(&w, Default::default());
    let group = || all().collections.remove(0);
    w.change_library(AddToCollection {
        items: all().selection,
        collection: group().id,
    })
    .unwrap();
    assert!(all().rows.iter().all(|r| r.collections.len() == 1));
    w.change_library(Undo {}).unwrap();
    assert!(all().rows.iter().all(|r| r.collections.is_empty()));
    w.change_library(AddToCollection {
        items: all().selection,
        collection: group().id,
    })
    .unwrap();
    w.change_library(DeleteCollection {
        collection: group().id,
        revision: group().revision.unwrap(),
    })
    .unwrap();
    assert!(all().collections.is_empty());
    assert_eq!(all().total, 2);
    assert!(
        w.change_library(DeletePermanently {
            items: all().selection,
            confirmed: true
        })
        .is_err()
    );
    w.change_library(Trash { items: all().selection }).unwrap();
    let trash = || {
        read(
            &w,
            HomeLibraryQuery {
                trash: true,
                ..Default::default()
            },
        )
    };
    assert!(
        w.change_library(DeletePermanently {
            items: trash().selection,
            confirmed: false
        })
        .is_err()
    );
    assert_eq!(trash().total, 2);
    w.change_library(DeletePermanently {
        items: trash().selection,
        confirmed: true,
    })
    .unwrap();
    assert_eq!(trash().total, 0);
}
#[test]
fn source_and_year_share_the_local_key_and_disconnection_is_visible() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let file = dir.path().join("invented.bib");
    std::fs::write(&w.settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
    std::fs::write(
        &file,
        "@book{lantern,title={Invented lamp},year={2024},url={https://example.org/lamp}}\n@book{drift,title={Invented cloud},year={2023}}",
    )
    .unwrap();
    let mut session = crate::home::Session::default();
    let overview = session
        .overview(
            HomeOverviewRequest {
                language: Language::English,
                library_file: None,
            },
            w.engine.clone(),
            w.settings.clone(),
        )
        .unwrap();
    assert!(overview.problem.is_none());
    add(&w, "river");
    let all = read(
        &w,
        HomeLibraryQuery {
            query: "lantern".into(),
            ..Default::default()
        },
    );
    assert_eq!(all.total, 1);
    assert_eq!(all.sort, HomeLibrarySort::Relevance);
    assert!(all.can_select_all && all.can_add && all.rows[0].can_open);
    let query = HomeLibraryQuery {
        source: Some(all.sources[0].id.clone()),
        year: Some("2024".into()),
        ..Default::default()
    };
    let view = read(&w, query.clone());
    assert_eq!(view.total, 1);
    assert_eq!(view.rows[0].item, all.rows[0].item);
    assert_eq!(view.rows[0].key, "lantern");
    assert_eq!(view.sort, HomeLibrarySort::DateAdded);
    assert!(view.sources[0].problem.is_none());
    std::fs::remove_file(file).unwrap();
    let view = read(&w, query);
    assert_eq!(view.sources[0].problem.as_ref(), Some(&view.matches));
}
#[test]
fn hundred_thousand_works_sort_before_paging() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "seed");
    let local = LocalLibrary::connect(dir.path()).unwrap();
    // Seed ordinary rows in one operation so the budget measures only browsing.
    local.db.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<99999)
        INSERT INTO objects SELECT printf('%032x',i),json_set(data,'$.data.id.key',printf('%032x',i),'$.data.csl.title',printf('A%05d',100000-i),'$.data.citation_keys[0].value',printf('k%d',i)),history,0 FROM n CROSS JOIN objects;").unwrap();
    let start = std::time::Instant::now();
    let mut reader = Browse::default();
    let view = reader
        .read(
            HomeBrowseRequest {
                language: Language::English,
                select_all: None,
                query: HomeLibraryQuery {
                    offset: 99000,
                    sort: Some(HomeLibrarySort::Title),
                    ..Default::default()
                },
            },
            &w.settings,
        )
        .unwrap();
    assert_eq!(view.total, 100000);
    assert!(!view.can_select_all);
    assert_eq!(view.sort, HomeLibrarySort::Title);
    assert_eq!(view.rows.len(), PAGE_ROWS);
    assert_eq!(view.rows[0].title, "A99001");
    let selected = view.rows[0].item.clone();
    let next = reader
        .read(
            HomeBrowseRequest {
                language: Language::English,
                select_all: None,
                query: HomeLibraryQuery {
                    offset: 99300,
                    selected: Some(selected.clone()),
                    ..view.query
                },
            },
            &w.settings,
        )
        .unwrap();
    assert_eq!(next.selected.unwrap().item, selected);
    assert_eq!(next.rows[0].title, "A99301");
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn a_key_rename_keeps_the_alias_and_invalidates_the_other_windows_undo() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "sun");
    add(&w, "moon");
    let mut reader = Browse::default();
    let mut refresh = || {
        reader
            .read(
                HomeBrowseRequest {
                    language: Language::English,
                    query: Default::default(),
                    select_all: Some(true),
                },
                &w.settings,
            )
            .unwrap()
    };
    let mut selected = refresh().selection;
    let keep = selected.pop().unwrap();
    let retire = selected.pop().unwrap();
    w.change_library(Merge { keep, retire }).unwrap();
    let view = refresh();
    assert_eq!(view.total, 1);
    assert!(view.can_undo);
    let r = &view.rows[0];
    w.change_library(Edit {
        item: r.item.clone(),
        revision: r.revision.clone(),
        key: "orbit".into(),
        venue: "Atlas".into(),
        title: r.title.clone(),
        author: r.author.clone(),
        year: r.year.clone(),
        notes: String::new(),
    })
    .unwrap();
    let after = refresh();
    assert!(!after.can_undo);
    assert!(w.change_library(Undo {}).is_err());
    assert_eq!(after.rows[0].key, "orbit");
    assert_eq!(after.rows[0].venue, "Atlas");
    let alias = read(
        &w,
        HomeLibraryQuery {
            query: r.key.clone(),
            ..Default::default()
        },
    );
    assert_eq!(alias.rows[0].item, r.item);
}

#[test]
fn select_all_crosses_page_boundaries_and_never_silently_truncates() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let file = dir.path().join("sky.bib");
    let bib = (0..=SELECTION_LIMIT)
        .map(|i| {
            let year = if i <= PAGE_ROWS { 2020 } else { 2021 };
            format!("@book{{sky{i},title={{Sky {i}}},year={{{year}}}}}\n")
        })
        .collect::<String>();
    std::fs::write(&file, bib).unwrap();
    w.change_library(ImportFiles {
        paths: vec![file.to_str().unwrap().into()],
    })
    .unwrap();
    let view = read(
        &w,
        HomeLibraryQuery {
            offset: PAGE_ROWS,
            year: Some("2020".into()),
            ..Default::default()
        },
    );
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.selection.len(), PAGE_ROWS + 1);
    assert_eq!(view.selection.last().unwrap().item, view.rows[0].item);
    assert!(
        Browse::default()
            .read(
                HomeBrowseRequest {
                    language: Language::English,
                    query: Default::default(),
                    select_all: Some(true)
                },
                &w.settings
            )
            .is_err()
    );
}

#[test]
fn a_typed_author_is_cited_by_family_name_and_a_new_co_author_leaves_the_others_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let named = |author: &str| Add {
        key: "log".into(),
        title: "Invented Log".into(),
        venue: String::new(),
        author: author.into(),
        year: "2025".into(),
        notes: String::new(),
    };
    w.change_library(named("Rowan Quill; de Vale, Avery Ann; World Harbour Union"))
        .unwrap();
    let authors = || {
        let local = LocalLibrary::open_in(dir.path()).unwrap();
        let shown = local.engine().snapshot().unwrap();
        shown.objects()[0].object.as_record().unwrap().csl["author"].clone()
    };
    let first = json!([
        {"family":"Quill", "given":"Rowan"},
        {"family":"de Vale", "given":"Avery Ann"},
        {"literal":"World Harbour Union"}
    ]);
    assert_eq!(authors(), first);
    let row = read(&w, HomeLibraryQuery::default()).rows.remove(0);
    w.change_library(Edit {
        item: row.item,
        revision: row.revision,
        title: row.title,
        author: format!("{}; Mina Hart", row.author),
        year: row.year,
        key: row.key,
        venue: row.venue,
        notes: row.notes,
    })
    .unwrap();
    let mut second = first;
    second
        .as_array_mut()
        .unwrap()
        .push(json!({"family":"Hart", "given":"Mina"}));
    assert_eq!(authors(), second);
}

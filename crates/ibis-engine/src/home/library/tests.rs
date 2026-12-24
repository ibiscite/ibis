use super::*;
use crate::LibraryView;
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
/// Also of a library too large for Select All.
fn total(work: &Work) -> usize {
    let request = HomeBrowseRequest {
        query: Default::default(),
        select_all: None,
        language: Language::English,
    };
    Browse::default().read(request, &work.settings).unwrap().total
}
fn draft(original: Option<HomeLibraryItem>, values: &[(&str, &str)]) -> RecordDraft {
    RecordDraft {
        original,
        item_type: fields::DEFAULT_TYPE.into(),
        people: vec![],
        values: values
            .iter()
            .map(|&(id, v)| RecordValue {
                id: id.into(),
                value: v.into(),
            })
            .collect(),
    }
}
fn add(work: &Work, key: &str) {
    let mut draft = draft(
        None,
        &[
            ("citation-key", key),
            ("title", &format!("Invented {key}")),
            ("container-title", "Harbour"),
            ("issued", "2024"),
        ],
    );
    draft.people.push(RecordPerson {
        origin: None,
        role: RecordRole::Author,
        name: RecordName::Person {
            family: "Ash".into(),
            given: String::new(),
        },
    });
    assert!(matches!(
        work.change_library(Save { draft }).unwrap(),
        HomeResult::LibraryChanged { .. }
    ));
}
/// Press Undo as the page shows it.
fn take_back(w: &Work) {
    let undo = read(w, Default::default()).undo.unwrap();
    w.change_library(Undo { change: undo.change }).unwrap();
}
#[test]
fn a_change_answers_with_its_own_undo() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let change = |change| match w.change_library(change).unwrap() {
        HomeResult::LibraryChanged { undo, .. } => undo,
        _ => unreachable!(),
    };
    let make = |name: &str| change(CreateCollection { name: name.into() }).unwrap();
    // Another window saves before this one has read the list again.
    let (first, second) = (make("Water"), make("Shore"));
    assert!(first.change != second.change);
    assert!(w.change_library(Undo { change: first.change }).is_err());
    assert_eq!(read(&w, Default::default()).collections.len(), 2);
    assert!(change(Undo { change: second.change }).is_none());
    assert_eq!(read(&w, Default::default()).collections[0].title, "Water");
}
#[test]
fn undo_takes_back_the_change_it_names_and_no_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    save(&w, draft(None, &[("title", "Tide")]));
    w.change_library(CreateCollection { name: "Water".into() }).unwrap();
    let shown = read(&w, Default::default());
    let trash = |items| w.change_library(Trash { items }).unwrap();
    trash(shown.selection.clone());
    let first = read(&w, Default::default()).undo.unwrap();
    assert!(first.label.contains("Move to Trash"));
    // The same change made again is another one.
    take_back(&w);
    trash(read(&w, Default::default()).selection);
    assert!(
        w.change_library(Undo {
            change: first.change.clone()
        })
        .is_err()
    );
    let first = read(&w, Default::default()).undo.unwrap();
    // Another window makes a change before Undo is pressed here.
    let bin = HomeLibraryQuery {
        trash: true,
        ..Default::default()
    };
    w.change_library(Restore {
        items: read(&w, bin).selection,
    })
    .unwrap();
    let group = &read(&w, Default::default()).collections[0];
    w.change_library(RenameCollection {
        collection: group.id.clone(),
        revision: group.revision.clone().unwrap(),
        name: "Shore".into(),
    })
    .unwrap();
    assert!(w.change_library(Undo { change: first.change }).is_err());
    let now = read(&w, Default::default());
    assert_eq!((now.total, now.collections[0].title.as_str()), (1, "Shore"));
    assert!(now.undo.unwrap().label.contains("Rename Collection"));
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
    take_back(&w);
    let view = read(&w, query.clone());
    assert!(view.rows.iter().all(|r| r.venue == "Harbour"));
    items = view.selection;
    w.change_library(Merge {
        keep: items[0].clone(),
        retire: items[1].clone(),
    })
    .unwrap();
    let view = read(&w, query.clone());
    assert!(view.undo.is_some());
    assert_eq!(view.total, 1);
    take_back(&w);
    let view = read(&w, query.clone());
    assert_eq!(view.total, 2);
    w.change_library(SetVenue {
        items: view.selection,
        venue: "Atlas".into(),
    })
    .unwrap();
    let venue = read(&w, query.clone()).undo.unwrap().change;
    let mut local = LocalLibrary::connect(dir.path()).unwrap();
    let snap = merge::committed(&local.db, &local.id).unwrap();
    let row = &snap.objects()[0];
    let mut fields = row.object.as_record().unwrap().csl.clone();
    fields.insert("title".into(), json!("Another window"));
    let _ = local
        .edit(row.object.id(), &row.fingerprints.full, fields, None)
        .unwrap();
    assert!(read(&w, query.clone()).undo.is_none());
    assert!(w.change_library(Undo { change: venue }).is_err());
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
    take_back(&w);
    assert!(all().rows.iter().all(|r| r.collections.is_empty()));
    w.change_library(AddToCollection {
        items: all().selection,
        collection: group().id,
    })
    .unwrap();
    let shown = HomeLibraryQuery {
        collection: Some(group().id),
        ..Default::default()
    };
    w.change_library(DeleteCollection {
        collection: group().id,
        revision: group().revision.unwrap(),
    })
    .unwrap();
    assert!(all().collections.is_empty());
    assert_eq!(all().total, 2);
    // The page that showed the collection goes on with every reference.
    let after = read(&w, shown);
    assert_eq!((after.total, &after.query), (2, &all().query));
    // A Select All that was on its way chose the collection's, not all of these.
    assert!(after.selection.is_empty());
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
    // A note written while the question is open is not deleted unseen.
    let asked = trash().selection;
    let local = LocalLibrary::connect(&crate::settings::library_root(&w.settings).unwrap()).unwrap();
    local
        .db
        .execute(
            "INSERT INTO highlights VALUES ('note', ?1, ?2, 'slot', '{}')",
            [asked[0].item.library.as_str(), &asked[0].item.key],
        )
        .unwrap();
    let delete = |items| w.change_library(DeletePermanently { items, confirmed: true });
    assert!(delete(asked).is_err());
    // It does not keep the reference in the Trash either.
    take_back(&w);
    assert_eq!(trash().total, 0);
    w.change_library(Trash { items: all().selection }).unwrap();
    let asked = trash().selection;
    local
        .db
        .execute("UPDATE highlights SET data='{\"note\":\"longer\"}'", [])
        .unwrap();
    assert!(delete(asked).is_err());
    // Nor is a PDF that came since.
    let asked = trash().selection;
    let file = LibraryObject::Attachment(Attachment {
        id: ItemRef {
            key: crate::library::identity::random_id().unwrap(),
            ..asked[0].item.clone()
        },
        parent: Some(asked[0].item.clone()),
        title: String::new(),
        media_type: "application/pdf".into(),
        availability: Availability::OnDisk,
        content_hash: Some(ibis_core::contract::Fingerprint::of_bytes(b"invented")),
    });
    merge::save(&local.db, &file).unwrap();
    assert!(delete(asked).is_err());
    assert_eq!(trash().total, 2);
    delete(trash().selection).unwrap();
    assert_eq!(trash().total, 0);
}
/// The Library window and the picker answer the same words with the same references.
#[test]
fn the_window_and_the_picker_read_a_search_the_same_way() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let file = dir.path().join("invented.bib");
    std::fs::write(&w.settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
    std::fs::write(
        &file,
        "@book{lantern,title={Invented Lamp},year={2020},file={lamp.pdf},keywords={harbour},groups={Light}}\n\
         @article{reef,title={Invented Reef},year={2024},doi={10.5555/reef}}\n\
         @comment{jabref-meta: grouping:\n0 AllEntriesGroup:;\n1 StaticGroup:Light\\;0\\;1\\;\\;\\;\\;;\n}",
    )
    .unwrap();
    std::fs::write(dir.path().join("lamp.pdf"), b"%PDF-1.4\ninvented").unwrap();
    save(&w, draft(None, &[("title", "Invented River")]));
    w.change_library(CreateCollection { name: "Water".into() }).unwrap();
    let river = HomeLibraryQuery {
        query: "river".into(),
        ..Default::default()
    };
    let page = read(&w, river);
    w.change_library(AddToCollection {
        items: page.selection,
        collection: page.collections[0].id.clone(),
    })
    .unwrap();
    let mut session = crate::home::Session::default();
    let request = HomeOverviewRequest {
        language: Language::English,
        library_file: None,
        again: false,
    };
    let overview = session.overview(request, w.engine.clone(), w.settings.clone()).unwrap();
    assert_eq!(
        (overview.problem, overview.references),
        (None, Some("3 references".into()))
    );
    for (text, expected) in [
        // One reference goes by this key.
        ("invented", "River"),
        ("invent", "Lamp Reef River"),
        ("invented has:pdf", "Lamp"),
        ("-has:pdf", "Reef River"),
        ("has:doi", "Reef"),
        ("type:book invented", "Lamp"),
        ("y:>2021", "Reef"),
        ("in:Water", "River"),
        ("in:Light", "Lamp"),
        ("#harbour", "Lamp"),
        ("lib:invented", "Lamp Reef"),
        ("https://doi.org/10.5555/reef", "Reef"),
        ("in:nothing invented", ""),
    ] {
        let request = HomeBrowseRequest {
            select_all: None,
            language: Language::English,
            query: HomeLibraryQuery {
                query: text.into(),
                ..Default::default()
            },
        };
        let rows = session.browse.read(request, &w.settings).unwrap().rows;
        let request = serde_json::from_value(json!({"query":text,"limit":50})).unwrap();
        let hits = w.engine.search(&request, &Default::default()).unwrap().hits;
        let names = |titles: Vec<String>| {
            let names: BTreeSet<_> = titles.iter().map(|title| title.replace("Invented ", "")).collect();
            names.into_iter().collect::<Vec<_>>().join(" ")
        };
        let picker = hits
            .iter()
            .map(|hit| field(hit.item.object.as_record().unwrap(), "title").to_owned());
        assert_eq!(names(picker.collect()), expected, "the picker: {text}");
        assert_eq!(
            names(rows.into_iter().map(|row| row.title).collect()),
            expected,
            "the window: {text}"
        );
    }
}

#[test]
fn a_pdf_listed_in_the_connected_file_shows_filters_and_opens() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let file = dir.path().join("invented.bib");
    std::fs::write(&w.settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
    std::fs::write(
        &file,
        "@book{lantern,title={Invented lamp},file={Lamp Notes.pdf}}\n\
         @book{web,title={Invented reef},file={Reef:https\\://example.org/reef.pdf:application/pdf}}\n\
         @book{drift,title={Invented cloud}}",
    )
    .unwrap();
    let mut session = crate::home::Session::default();
    let request = HomeOverviewRequest {
        language: Language::English,
        library_file: None,
        again: false,
    };
    session.overview(request, w.engine.clone(), w.settings.clone()).unwrap();
    let mut read = |pdf, selected| {
        let query = HomeLibraryQuery {
            pdf,
            selected,
            ..Default::default()
        };
        let request = HomeBrowseRequest {
            select_all: None,
            language: Language::English,
            query,
        };
        session.browse.read(request, &w.settings).unwrap()
    };
    let with = read(Some(HomeLibraryPdf::With), None);
    assert_eq!(
        with.rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(),
        ["Invented lamp"]
    );
    assert!(with.rows[0].has_pdf && with.rows[0].can_open);
    assert!(
        with.rows[0]
            .told_apart
            .ends_with(&format!("{} · PDF", with.rows[0].key))
    );
    assert_eq!(read(Some(HomeLibraryPdf::Without), None).total, 2);
    let details = read(None, Some(with.rows[0].item.clone())).selected.unwrap().details;
    assert!(
        details.iter().any(|row| row.label == "Files" && row.value == "PDF"),
        "{:?}",
        details.iter().map(|row| (&row.label, &row.value)).collect::<Vec<_>>()
    );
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
                again: false,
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
fn sorting_by_name_goes_by_family_and_ignores_accents() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let text = "@book{a,title={Invented yard},author={Reed, Ada}}\n@book{b,title={{\\'E}cluse},author={Álvarez, Zoë}}\n\
        @book{c,title={Invented zone}}\n@book{d,title={Invented dune},author={Fen, Mira}}";
    let all = pasted(&work, text);
    let shown = all.rows.iter().find(|row| row.title == "Écluse").unwrap();
    assert!(
        shown.details.iter().any(|detail| detail.value == "Écluse"),
        "{}",
        json!(shown)
    );
    work.change_library(ticked(&all)).unwrap();
    let sorted = |sort| {
        let query = HomeLibraryQuery {
            sort: Some(sort),
            ..Default::default()
        };
        read(&work, query)
            .rows
            .into_iter()
            .map(|row| row.title)
            .collect::<Vec<_>>()
    };
    let by_author = ["Écluse", "Invented dune", "Invented yard", "Invented zone"];
    assert_eq!(sorted(HomeLibrarySort::Author), by_author);
    assert_eq!(sorted(HomeLibrarySort::Title), by_author);
}

#[test]
fn a_key_rename_keeps_the_alias_and_replaces_the_other_windows_undo() {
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
    assert!(view.undo.is_some());
    let r = &view.rows[0];
    w.change_library(Save {
        draft: draft(
            Some(view.selection[0].clone()),
            &[("citation-key", "orbit"), ("container-title", "Atlas")],
        ),
    })
    .unwrap();
    let after = refresh();
    assert!(after.undo.is_some());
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
fn every_kind_of_file_the_import_dialog_offers_is_imported() {
    const BIB: &str = "@book{harbour, title = {An Invented Harbour}, author = {Vale, Iris}, year = {2031}}";
    const RIS: &str = "TY  - BOOK\nTI  - An Invented Harbour\nAU  - Vale, Iris\nPY  - 2031\nER  - \n";
    const JSON: &str = r#"[{"id":"harbour","type":"book","title":"An Invented Harbour",
        "author":[{"family":"Vale","given":"Iris"}],"issued":{"date-parts":[[2031]]}}]"#;
    let offered = crate::home::model(HomeReadRequest {
        language: Language::English,
    })
    .library_import_extensions;
    for ending in offered {
        let text = match ending.as_str() {
            "bib" | "bibtex" | "biblatex" => BIB,
            "json" | "csljson" => JSON,
            "ris" | "txt" => RIS,
            "csv" => "type,title,author,issued\nbook,An Invented Harbour,\"Vale, Iris\",2031\n",
            "xml" => {
                "<xml><records><record><ref-type name=\"Book\">6</ref-type><contributors><authors><author>Vale, Iris</author>\
                 </authors></contributors><titles><title>An Invented Harbour</title></titles><dates><year>2031</year></dates>\
                 </record></records></xml>"
            }
            "enw" => "%0 Book\n%T An Invented Harbour\n%A Vale, Iris\n%D 2031\n",
            // `intake_reviews_one_folder_keeps_copies_and_undoes_the_batch` imports real PDFs.
            "pdf" => continue,
            new => panic!("The import dialog offers .{new}: add a file of that kind here"),
        };
        let dir = tempfile::tempdir().unwrap();
        let w = window(dir.path());
        let file = dir.path().join(format!("export.{ending}"));
        std::fs::write(&file, text).unwrap();
        let found = review(
            &w,
            ReadIntake {
                target: None,
                paths: vec![file.to_string_lossy().into_owned()],
                text: String::new(),
            },
        );
        assert_eq!(titles(&found), ["An Invented Harbour"], ".{ending}");
        w.change_library(SaveIntake {
            revision: found.revision,
            picks: vec![IntakePick { index: 0, choice: None }],
        })
        .unwrap();
        let saved = read(&w, HomeLibraryQuery::default()).rows;
        let saved: Vec<_> = saved.iter().map(|row| [&row.title, &row.author, &row.year]).collect();
        assert_eq!(saved, [["An Invented Harbour", "Iris Vale", "2031"]], ".{ending}");
    }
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
    let mut library = LocalLibrary::connect(&crate::settings::library_root(&w.settings).unwrap()).unwrap();
    library
        .import(&ibis_sources::inspect_import(&file, &|| false).unwrap(), &w.cancel)
        .unwrap();
    let view = read(
        &w,
        HomeLibraryQuery {
            offset: PAGE_ROWS,
            year: Some("2020".into()),
            ..Default::default()
        },
    );
    assert_eq!(view.selection.len(), PAGE_ROWS + 1);
    let chosen: Vec<_> = view.selection.iter().map(|chosen| &chosen.item).collect();
    let shown: Vec<_> = view.rows.iter().map(|row| &row.item).collect();
    assert_eq!(shown, chosen, "the list shows every reference Select All chose");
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

fn form(work: &Work, item: Option<ItemRef>, draft: Option<RecordDraft>) -> RecordForm {
    Browse::default()
        .record(
            HomeRecordRequest {
                language: Language::English,
                item,
                draft,
            },
            &work.settings,
        )
        .unwrap()
}
fn typed(form: &RecordForm) -> RecordDraft {
    RecordDraft {
        original: form.original.clone(),
        item_type: form.item_type.clone(),
        people: form.people.iter().map(|p| p.person.clone()).collect(),
        values: form
            .fields
            .iter()
            .map(|f| RecordValue {
                id: f.id.clone(),
                value: f.value.clone(),
            })
            .collect(),
    }
}
fn set(d: &mut RecordDraft, id: &str, value: &str) {
    d.values.iter_mut().find(|f| f.id == id).unwrap().value = value.into();
}
fn save(w: &Work, draft: RecordDraft) {
    assert!(matches!(
        w.change_library(Save { draft }).unwrap(),
        HomeResult::LibraryChanged { .. }
    ));
}
fn rejected(w: &Work, draft: RecordDraft) -> RecordForm {
    let HomeResult::RecordProblems { form } = w.change_library(Save { draft }).unwrap() else {
        panic!("expected the form")
    };
    *form
}
fn seed(dir: &Path, fields: Value) -> ItemRef {
    let mut local = LocalLibrary::connect(dir).unwrap();
    local
        .add(serde_json::from_value(fields).unwrap(), Some("atlas"), None)
        .unwrap()
        .item
}
fn stored(dir: &Path, id: &ItemRef) -> Record {
    let local = LocalLibrary::connect(dir).unwrap();
    merge::committed(&local.db, &local.id)
        .unwrap()
        .get(id)
        .unwrap()
        .object
        .as_record()
        .unwrap()
        .clone()
}

#[test]
fn record_form_reorders_an_organization_and_recovers_every_value() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let id = seed(
        dir.path(),
        json!({"type":"book","title":"Atlas","custom-river":{"foo":[1,2]}}),
    );
    let open = || form(&w, Some(id.clone()), None);
    let first = open();
    assert!(first.kept.unwrap().contains("custom-river"));
    let mut d = typed(&open());
    d.people = [
        RecordName::Person {
            family: "Vale".into(),
            given: "Ada".into(),
        },
        RecordName::Organization {
            name: "Harbor; Union".into(),
        },
        RecordName::Person {
            family: "Quill".into(),
            given: "Rowan".into(),
        },
    ]
    .into_iter()
    .map(|name| RecordPerson {
        origin: None,
        role: RecordRole::Author,
        name,
    })
    .collect();
    set(&mut d, "issued", "2024-02");
    save(&w, d);
    let before = stored(dir.path(), &id);
    assert_eq!(before.csl["issued"], json!({"date-parts":[[2024,2]]}));
    assert_eq!(before.csl["author"][1], json!({"literal":"Harbor; Union"}));
    let mut d = typed(&open());
    d.people.swap(0, 1);
    set(&mut d, "note", "First line\nSecond line ");
    set(&mut d, "title", " ");
    set(&mut d, "issued", "2025-02-29");
    set(&mut d, "DOI", "missing prefix");
    let failed = rejected(&w, d.clone());
    assert_eq!(failed.fields.iter().filter(|f| f.problem.is_some()).count(), 3);
    assert_eq!(json!(typed(&failed)), json!(d));
    assert_eq!(json!(stored(dir.path(), &id)), json!(before));
    let mut fixed = typed(&failed);
    set(&mut fixed, "title", "Revised Atlas");
    set(&mut fixed, "issued", "2024-02");
    set(&mut fixed, "DOI", "10.1234/atlas");
    save(&w, fixed);
    let after = stored(dir.path(), &id);
    assert_eq!(after.csl["author"][0], before.csl["author"][1]);
    assert_eq!(after.csl["custom-river"], before.csl["custom-river"]);
    assert_eq!(after.csl["note"], "First line\nSecond line ");
    assert_eq!(after.csl["issued"], before.csl["issued"]);
    take_back(&w);
    assert_eq!(json!(stored(dir.path(), &id)), json!(before));
}

#[test]
fn identical_names_keep_their_particles_and_suffixes_across_roles_and_ranges_survive() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let range = json!({"date-parts":[[1998,2],[2001]],"circa":true});
    let id = seed(
        dir.path(),
        json!({"type":"map","title":"Atlas","issued":range,
        "author":[{"family":"Vale","non-dropping-particle":"de","suffix":"Jr."},{"family":"Vale"}]}),
    );
    let opened = form(&w, Some(id.clone()), None);
    assert!(opened.types.iter().any(|t| t.label == "map"));
    let mut d = typed(&opened);
    d.people.reverse();
    d.people[1].role = RecordRole::Translator;
    d.people[1].name = RecordName::Person {
        family: "Vale".into(),
        given: "Ash".into(),
    };
    set(&mut d, "publisher", "West");
    save(&w, d);
    let r = stored(dir.path(), &id);
    assert_eq!(r.csl["type"], "map");
    assert_eq!(r.csl["issued"], range);
    assert_eq!(r.csl["author"], json!([{"family":"Vale"}]));
    assert_eq!(
        r.csl["translator"],
        json!([{"family":"Vale","given":"Ash","non-dropping-particle":"de","suffix":"Jr."}])
    );
}

#[test]
fn type_changes_keep_text_and_duplicate_keys_and_stale_saves_return_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "river");
    let mut d = typed(&form(&w, None, None));
    assert_eq!(d.item_type, "article-journal");
    set(&mut d, "title", "Typed title");
    set(&mut d, "issue", " 04 ");
    set(&mut d, "issued", "in press");
    set(&mut d, "citation-key", "RIVER");
    let before = json!(d);
    for kind in ["book", "article-journal"] {
        d.item_type = kind.into();
        let changed = form(&w, None, Some(d));
        assert_eq!(
            changed.fields.iter().find(|f| f.id == "issue").unwrap().visible,
            kind == "article-journal"
        );
        d = typed(&changed);
    }
    assert_eq!(json!(d), before);
    let failed = rejected(&w, d);
    assert!(
        failed
            .fields
            .iter()
            .any(|f| f.id == "citation-key" && f.problem.is_some())
    );
    let mut fixed = typed(&failed);
    set(&mut fixed, "citation-key", "atlas");
    save(&w, fixed);
    let id = read(&w, Default::default())
        .rows
        .into_iter()
        .find(|r| r.key == "atlas")
        .unwrap()
        .item;
    assert_eq!(stored(dir.path(), &id).csl["issued"], json!({"literal":"in press"}));
    let mut d = typed(&form(&w, Some(id.clone()), None));
    let mut other = d.clone();
    set(&mut other, "title", "Other window");
    save(&w, other);
    set(&mut d, "title", "My changes");
    let failed = rejected(&w, d.clone());
    assert_eq!(failed.problem, Some(w.words.error(stale_edit())));
    assert_eq!(json!(typed(&failed)), json!(d));
    assert_eq!(stored(dir.path(), &id).csl["title"], "Other window");
}

#[test]
fn one_save_refreshes_a_warm_page_picker_document_and_command() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    add(&w, "river");
    let mut page = Browse::default();
    let mut row = || {
        page.read(
            HomeBrowseRequest {
                language: Language::English,
                query: Default::default(),
                select_all: None,
            },
            &w.settings,
        )
        .unwrap()
        .rows
        .remove(0)
    };
    let initial = row();
    let picker = crate::Engine::new().unwrap().without_file_watches();
    let document = crate::Engine::new().unwrap().without_file_watches();
    let command = crate::Engine::new().unwrap().without_file_watches();
    let read = |engine: &crate::Engine, view| {
        engine
            .open_chosen(&w.settings, None, None, view, &crate::Cancellation::default())
            .unwrap();
        engine.snapshot().unwrap()
    };
    read(&picker, LibraryView::App);
    picker.refresh_committed(&w.settings).unwrap();
    read(&document, LibraryView::Document);
    read(&command, LibraryView::Command);
    let mut d = typed(&form(&w, Some(initial.item.clone()), None));
    set(&mut d, "title", "Changed river");
    set(&mut d, "issued", "2024-02-29");
    save(&w, d);
    assert_eq!(row().title, "Changed river");
    picker.refresh_committed(&w.settings).unwrap();
    for snapshot in [
        picker.snapshot().unwrap(),
        read(&document, LibraryView::Document),
        read(&command, LibraryView::Command),
    ] {
        let record = snapshot.get(&initial.item).unwrap().object.as_record().unwrap();
        assert_eq!(record.csl["title"], "Changed river");
        assert_eq!(record.csl["issued"], json!({"date-parts":[[2024,2,29]]}));
    }
}

#[test]
fn a_reference_its_file_lost_is_offered_nowhere_unless_a_person_added_it() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let mut own = draft(None, &[("title", "River"), ("DOI", "10.5555/river")]);
    own.item_type = "article-journal".into();
    save(&w, own);
    let [first, second] = ["first.bib", "second.bib"].map(|name| dir.path().join(name));
    let lantern = "@book{lantern,title={Lantern}}";
    let river = "@article{river,title={River},doi={10.5555/river}}";
    let offered = |file: &Path, entries: &str| {
        std::fs::write(file, entries).unwrap();
        let source = LibrarySetting::Bibtex(file.to_owned());
        std::fs::write(&w.settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
        // A command reads the file before the app has recorded the change.
        let shown = [LibraryView::Command, LibraryView::App, LibraryView::Command].map(|view| {
            let engine = crate::Engine::new().unwrap().without_file_watches();
            engine
                .open_chosen(&w.settings, Some(&source), None, view, &crate::Cancellation::default())
                .unwrap();
            let snapshot = engine.snapshot().unwrap();
            let records = snapshot.objects().iter().filter_map(|row| row.object.as_record());
            records
                .map(|record| field(record, "title").to_owned())
                .collect::<BTreeSet<_>>()
        });
        let rows = read(&w, HomeLibraryQuery::default()).rows;
        let page: BTreeSet<_> = rows.into_iter().map(|row| row.title).collect();
        assert!(shown.iter().all(|titles| *titles == page), "{page:?} {shown:?}");
        page.into_iter().collect::<Vec<_>>().join(", ")
    };
    assert_eq!(offered(&first, &format!("{lantern}{river}")), "Lantern, River");
    assert_eq!(offered(&first, ""), "River");
    assert_eq!(offered(&second, "@book{drift,title={Drift}}"), "Drift, River");
    assert_eq!(offered(&first, lantern), "Lantern, River");
}

#[test]
fn an_empty_creator_has_its_own_problem_and_undo_removes_the_new_entry() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let mut d = draft(
        None,
        &[
            ("title", "Invented lantern"),
            ("URL", "https://example.org/lantern"),
            ("DOI", "10.1234/lantern"),
        ],
    );
    d.people.push(RecordPerson {
        role: RecordRole::Editor,
        origin: None,
        name: RecordName::Organization { name: String::new() },
    });
    let failed = rejected(&w, d);
    assert!(failed.people[0].problem.is_some());
    let mut corrected = typed(&failed);
    corrected.people[0].name = RecordName::Organization {
        name: "Lantern Group".into(),
    };
    save(&w, corrected);
    let item = read(&w, Default::default()).rows.remove(0).item;
    let details = read(
        &w,
        HomeLibraryQuery {
            selected: Some(item),
            ..Default::default()
        },
    )
    .selected
    .unwrap()
    .details;
    assert!(
        details
            .iter()
            .any(|r| r.label == "Editor" && r.value == "Lantern Group")
    );
    assert_eq!(details.iter().filter(|r| r.link.is_some()).count(), 2);
    take_back(&w);
    assert_eq!(read(&w, Default::default()).total, 0);
}

const SOURCE: &str = "@book{tide,title={Invented Tide},doi={10.1234/tide},file={tide.pdf}}";

fn edited_source(dir: &Path) -> (Work, LibrarySetting, ItemRef) {
    let w = window(dir);
    let file = dir.join("tide.bib");
    std::fs::write(&file, SOURCE).unwrap();
    std::fs::write(dir.join("tide.pdf"), b"%PDF-1.4\ninvented").unwrap();
    std::fs::write(&w.settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
    let source = LibrarySetting::Bibtex(file);
    w.engine
        .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default())
        .unwrap();
    let id = read(&w, Default::default()).rows.remove(0).item;
    let mut draft = typed(&form(&w, Some(id.clone()), None));
    set(&mut draft, "title", "Local Tide");
    save(&w, draft);
    (w, source, id)
}

#[test]
fn edited_source_files_use_the_original_parent_for_commands_and_grants() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, _) = edited_source(dir.path());
    for view in [LibraryView::Command, LibraryView::Granted] {
        let reader = window(dir.path()).engine;
        reader
            .open_chosen(&w.settings, Some(&source), None, view, &Default::default())
            .unwrap();
        let snapshot = reader.snapshot().unwrap();
        let id = snapshot.unique_key_owner("tide").unwrap();
        assert_eq!(
            snapshot.get(id).unwrap().object.as_record().unwrap().csl["title"],
            "Local Tide"
        );
        assert!(reader.picker_file_uri(id, &Default::default()).is_some());
    }
}

#[test]
fn edited_source_collection_members_follow_command_ids() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, _) = edited_source(dir.path());
    w.change_library(CreateCollection { name: "Shoals".into() }).unwrap();
    let mut page = read(&w, Default::default());
    w.change_library(AddToCollection {
        items: page.selection,
        collection: page.collections.remove(0).id,
    })
    .unwrap();
    let reader = window(dir.path()).engine;
    reader
        .open_chosen(
            &w.settings,
            Some(&source),
            None,
            LibraryView::Command,
            &Default::default(),
        )
        .unwrap();
    let snapshot = reader.snapshot().unwrap();
    let id = snapshot.unique_key_owner("tide").unwrap();
    assert!(
        snapshot
            .objects()
            .iter()
            .any(|row| matches!(&row.object, LibraryObject::Collection(c) if c.items.contains(id)))
    );
}

/// What every reader shows under the key `tide` once its file says `news`.
fn after_news(dir: &Path, news: &str) -> Vec<Record> {
    let (w, source, _) = edited_source(dir);
    std::fs::write(dir.join("tide.bib"), news).unwrap();
    let views = [LibraryView::Command, LibraryView::Reader, LibraryView::App];
    let shown = views.map(|view| {
        let reader = window(dir).engine;
        let opened = reader.open_chosen(&w.settings, Some(&source), None, view, &Default::default());
        assert_eq!(opened, Ok(None));
        let snapshot = reader.snapshot().unwrap();
        let shown = snapshot.get(snapshot.unique_key_owner("tide").unwrap()).unwrap();
        shown.object.as_record().unwrap().clone()
    });
    shown.into()
}

#[test]
fn a_correction_made_in_ibis_stays_while_its_file_changes() {
    let dir = tempfile::tempdir().unwrap();
    let news = "@book{tide,title={Upstream Tide},publisher={Invented Press},doi={10.1234/tide}}";
    for record in after_news(dir.path(), news) {
        assert_eq!(record.csl["title"], "Local Tide");
        assert_eq!(record.csl["publisher"], "Invented Press");
    }
}

#[test]
fn the_library_says_how_many_entries_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, _) = edited_source(dir.path());
    let lantern = "@book{lantern,title={Invented Lantern}}";
    std::fs::write(
        dir.path().join("tide.bib"),
        format!("{lantern}\n@book{{lantern,title={{Another}}}}\n{lantern}\n{SOURCE}"),
    )
    .unwrap();
    let read = w
        .engine
        .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default());
    let overview = w.library_overview(Some(&source), read.unwrap());
    assert_eq!(overview.problem, None);
    let expected = [("home-library-references", 2), ("home-library-unread", 1)];
    let expected = expected.map(|(id, count)| w.words.counted(id, &[("count", count)]));
    assert_eq!(overview.references, Some(expected.join(" · ")));
}

#[test]
fn a_deleted_entry_stays_away_when_the_library_saves_something_else() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, _) = edited_source(dir.path());
    let picker = window(dir.path()).engine;
    let open = || {
        let opened = picker.open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default());
        assert_eq!(opened, Ok(None));
    };
    open();
    assert!(picker.snapshot().unwrap().has_key("tide"));
    std::fs::write(dir.path().join("tide.bib"), "@book{lantern,title={Invented Lantern}}").unwrap();
    open();
    save(&w, draft(None, &[("title", "River")]));
    picker.refresh_committed(&w.settings).unwrap();
    let shown = picker.snapshot().unwrap();
    assert!(shown.has_key("lantern") && !shown.has_key("tide"));
    assert_eq!(
        shown
            .objects()
            .iter()
            .filter(|row| row.object.as_record().is_some())
            .count(),
        2
    );
}

/// A PDF saved under its file name, merged into the reference typed for it.
#[test]
fn a_merged_reference_brings_its_pdf_and_collections() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let mut local = LocalLibrary::open_in(dir.path()).unwrap();
    let fields = serde_json::from_value(json!({"type":"book","title":"s2.0-main"})).unwrap();
    drop(local.add(fields, None, Some(b"%PDF-1.4\ninvented")).unwrap());
    w.change_library(CreateCollection { name: "Water".into() }).unwrap();
    let page = read(&w, Default::default());
    w.change_library(AddToCollection {
        items: page.selection,
        collection: page.collections[0].id.clone(),
    })
    .unwrap();
    save(&w, draft(None, &[("title", "River")]));
    let page = read(&w, Default::default());
    let kept = page.rows.iter().position(|row| row.title == "River").unwrap();
    w.change_library(Merge {
        keep: page.selection[kept].clone(),
        retire: page.selection[1 - kept].clone(),
    })
    .unwrap();
    let find = |query: HomeLibraryQuery| {
        let rows = read(&w, query).rows;
        rows.into_iter().map(|row| row.title).collect::<Vec<_>>().join(", ")
    };
    let with_pdf = || HomeLibraryQuery {
        pdf: Some(HomeLibraryPdf::With),
        ..Default::default()
    };
    let in_water = || HomeLibraryQuery {
        query: "in:Water has:pdf".into(),
        ..Default::default()
    };
    assert_eq!((find(with_pdf()), find(in_water())), ("River".into(), "River".into()));
    let river = &page.rows[kept].item;
    let shown = LocalLibrary::open_in(dir.path()).unwrap().engine().snapshot().unwrap();
    let files = shown
        .objects()
        .iter()
        .filter(|row| matches!(&row.object, LibraryObject::Attachment(file) if file.parent.as_ref() == Some(river)));
    assert_eq!(files.count(), 1);
    take_back(&w);
    assert_eq!(find(in_water()), "s2.0-main");
}

#[test]
fn an_undone_merge_or_restore_gives_the_reference_back_to_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let (w, first, tide) = edited_source(dir.path());
    save(&w, draft(None, &[("title", "River")]));
    let titles = |trash| {
        let query = HomeLibraryQuery {
            trash,
            ..Default::default()
        };
        let rows = read(&w, query).rows.into_iter().map(|row| row.title);
        rows.collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")
    };
    let item = |trash, id: &ItemRef| {
        let query = HomeLibraryQuery {
            trash,
            ..Default::default()
        };
        let items = read(&w, query).selection;
        items.into_iter().find(|item| item.item == *id).unwrap()
    };
    let page = read(&w, Default::default());
    let river = page.rows.iter().find(|row| row.title == "River").unwrap();
    w.change_library(Merge {
        keep: item(false, &tide),
        retire: item(false, &river.item),
    })
    .unwrap();
    take_back(&w);
    assert_eq!(titles(false), "Local Tide, River");

    let other = dir.path().join("other.bib");
    std::fs::write(&other, "@book{lamp,title={Lamp}}").unwrap();
    let choose = |source: &LibrarySetting| {
        std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
        window(dir.path())
            .engine
            .open_chosen(&w.settings, Some(source), None, LibraryView::App, &Default::default())
            .unwrap();
    };
    let second = LibrarySetting::Bibtex(other);
    choose(&second);
    assert_eq!(titles(false), "Lamp, River");

    // The same for one taken out of the Trash while its source is away.
    choose(&first);
    w.change_library(Trash {
        items: vec![item(false, &tide)],
    })
    .unwrap();
    choose(&second);
    let restore = Restore {
        items: vec![item(true, &tide)],
    };
    w.change_library(restore).unwrap();
    assert_eq!(titles(false), "Lamp, Local Tide, River");
    take_back(&w);
    choose(&first);
    w.change_library(Restore {
        items: vec![item(true, &tide)],
    })
    .unwrap();
    choose(&second);
    assert_eq!(titles(false), "Lamp, River");
}

#[test]
fn a_source_left_behind_keeps_what_was_done_to_it_and_never_takes_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let text = "@book{tide,title={Tide},doi={10.1234/tide}}\n@book{lamp,title={Lamp}}";
    let [zotero, export] = ["zotero.bib", "export.bib"].map(|name| dir.path().join(name));
    std::fs::write(&zotero, text).unwrap();
    std::fs::write(&export, text).unwrap();
    let connect = |file: &Path| {
        let mut source = ibis_sources::load_file(file).unwrap();
        if file == zotero {
            source.kind = ibis_core::contract::LibraryKind::Zotero;
        }
        LocalLibrary::open_in(dir.path()).unwrap().connected(&source).unwrap()
    };
    // Which copy answers to each key, by where it came from.
    let owners = |snapshot: &Snapshot, file: &Path| {
        let source = ibis_sources::library_id(&file.canonicalize().unwrap());
        let local = LocalLibrary::open_in(dir.path()).unwrap();
        ["tide", "lamp"].map(|key| {
            let id = snapshot.unique_key_owner(key).expect(key);
            let from: String = local
                .db
                .query_row("SELECT source FROM source_links WHERE item=?", [&id.key], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(from, source.as_str(), "{key}");
            assert_eq!(
                snapshot.get(id).unwrap().object.as_record().unwrap().citation_key(),
                Ok(Some(key))
            );
            id.clone()
        })
    };
    let first = owners(&connect(&zotero), &zotero);
    w.change_library(CreateCollection { name: "Water".into() }).unwrap();
    let page = read(&w, Default::default());
    w.change_library(AddToCollection {
        items: page.selection,
        collection: page.collections[0].id.clone(),
    })
    .unwrap();
    let second = owners(&connect(&export), &export);
    assert!(first.iter().all(|id| !second.contains(id)));
    assert_eq!(read(&w, Default::default()).rows.len(), 2);
    let back = connect(&zotero);
    assert_eq!(owners(&back, &zotero), first);
    let group = back.objects().iter().find_map(|row| match &row.object {
        LibraryObject::Collection(group) => Some(group.items.clone()),
        _ => None,
    });
    assert!(first.iter().all(|id| group.as_ref().unwrap().contains(id)));
    assert_eq!(owners(&connect(&export), &export), second);
}

/// Cite and organize from one file, work from another, then come back.
#[test]
fn a_reference_comes_back_with_its_source_and_its_documents_never_lost_it() {
    let dir = tempfile::tempdir().unwrap();
    let (w, first, tide) = edited_source(dir.path());
    w.change_library(CreateCollection { name: "Shoals".into() }).unwrap();
    let page = read(&w, Default::default());
    w.change_library(AddToCollection {
        items: page.selection,
        collection: page.collections[0].id.clone(),
    })
    .unwrap();
    save(&w, draft(None, &[("title", "River")]));
    // On a Mac and Linux the file's folder is a link, as cloud folders often are.
    let shelf = dir.path().join("shelf");
    #[cfg(windows)]
    std::fs::create_dir(&shelf).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(tempfile::tempdir_in(dir.path()).unwrap().keep(), &shelf).unwrap();
    let other = shelf.join("other.bib");
    // Another paper goes by the key, and the same work by another key.
    std::fs::write(
        &other,
        "@book{tide,title={Lamp}}\n@book{vale,title={Upstream},doi={10.1234/tide}}",
    )
    .unwrap();
    let choose = |source: Option<&LibrarySetting>, view| {
        std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
        let engine = window(dir.path()).engine;
        engine
            .open_chosen(&w.settings, source, None, view, &Default::default())
            .unwrap();
        engine.snapshot().unwrap()
    };
    let titles = |query: &str| {
        let query = HomeLibraryQuery {
            query: query.into(),
            ..Default::default()
        };
        let rows = read(&w, query).rows.into_iter().map(|row| row.title);
        rows.collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")
    };
    let title = |snapshot: &Snapshot, id: &ItemRef| {
        let row = snapshot.get(id)?;
        Some(field(row.object.as_record()?, "title").to_owned())
    };
    let second = LibrarySetting::Bibtex(other.clone());
    // What a document or a command reads agrees before and after the app has switched.
    for _ in 0..2 {
        let document = choose(Some(&second), LibraryView::Document);
        assert_eq!(title(&document, &tide).as_deref(), Some("Local Tide"));
        let command = choose(Some(&second), LibraryView::Command);
        for snapshot in [&document, &command, &choose(Some(&second), LibraryView::App)] {
            let owner = snapshot.unique_key_owner("tide").unwrap();
            assert_eq!(title(snapshot, owner).as_deref(), Some("Lamp"));
        }
        assert!(command.get(&tide).is_none());
        assert_eq!(
            (titles(""), titles("in:Shoals")),
            ("Lamp, River, Upstream".into(), "".into())
        );
    }
    // One moved with its entries unchanged is the same file.
    let elsewhere = dir.path().join("elsewhere.bib");
    let lamp = |snapshot: &Snapshot| snapshot.unique_key_owner("tide").cloned();
    let before = lamp(&choose(Some(&second), LibraryView::App));
    std::fs::rename(&other, &elsewhere).unwrap();
    let moved = choose(Some(&LibrarySetting::Bibtex(elsewhere.clone())), LibraryView::App);
    assert_eq!((lamp(&moved), titles("")), (before, "Lamp, River, Upstream".into()));
    std::fs::rename(&elsewhere, &other).unwrap();
    choose(Some(&second), LibraryView::App);
    // Nor does it take anything away while another program holds it.
    std::fs::write(&w.settings, json!({"library":second}).to_string()).unwrap();
    let locked = window(dir.path()).engine;
    let refused = Some(Err(ErrorCode::SourceUnavailable.into()));
    locked
        .finish_chosen(&w.settings, LibraryView::App, refused, &Default::default())
        .unwrap();
    assert_eq!(titles(""), "Lamp, River, Upstream");
    // Out of reach, a file still answers with what it last said.
    std::fs::remove_file(&other).unwrap();
    let offline = choose(Some(&second), LibraryView::App);
    assert_eq!(
        offline
            .objects()
            .iter()
            .filter(|row| row.object.as_record().is_some())
            .count(),
        3
    );
    assert_eq!(titles(""), "Lamp, River, Upstream");
    let none = choose(None, LibraryView::App);
    // Whoever holds it still can cite it, and nothing offers it.
    assert_eq!(title(&none, &tide).as_deref(), Some("Local Tide"));
    assert!(none.listed(&tide).is_none() && none.unique_key_owner("tide").is_none());
    assert!(crate::recents::resolve(&none, std::slice::from_ref(&tide), false).is_empty());
    assert_eq!(titles(""), "River");
    let back = choose(Some(&first), LibraryView::App);
    assert_eq!(back.unique_key_owner("tide"), Some(&tide));
    assert_eq!(
        (titles(""), titles("in:Shoals")),
        ("Local Tide, River".into(), "Local Tide".into())
    );
}

#[test]
fn a_correction_does_not_follow_the_key_to_another_work() {
    let dir = tempfile::tempdir().unwrap();
    for record in after_news(dir.path(), "@book{tide,title={Upstream Tide},doi={10.1234/other}}") {
        assert_eq!(record.csl["title"], "Upstream Tide");
    }
}

/// A slip in the file, saved and put right, or another branch of it.
#[test]
fn a_reference_comes_back_when_its_entry_does_after_another_took_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, tide) = edited_source(dir.path());
    let open = |text: &str| {
        std::fs::write(dir.path().join("tide.bib"), text).unwrap();
        let opened = window(dir.path()).engine.open_chosen(
            &w.settings,
            Some(&source),
            None,
            LibraryView::App,
            &Default::default(),
        );
        assert_eq!(opened, Ok(None));
        let shown = LocalLibrary::open_in(dir.path()).unwrap().engine().snapshot().unwrap();
        shown.unique_key_owner("tide").cloned().unwrap()
    };
    let lamp = "@book{lamp,title={Invented Lamp}}";
    let before = open(&format!("{SOURCE}\n{lamp}"));
    assert_eq!(before, tide);
    for slip in [
        // Another work is pasted over the entry.
        "@book{tide,title={Another Work},doi={10.1234/other}}".to_owned(),
        // The entry goes, and the next one is given its key.
        lamp.replace("lamp", "tide"),
    ] {
        assert_ne!(open(&slip), tide);
        assert_eq!(open(&format!("{SOURCE}\n{lamp}")), tide, "{slip}");
        assert_eq!(stored(dir.path(), &tide).csl["title"], "Local Tide");
    }
    // One that never had a DOI is known by its contents.
    let plain = "@book{tide,title={Plain Tide}}";
    let first = open(&format!("{plain}\n{lamp}"));
    assert_ne!(open(&lamp.replace("lamp", "tide")), first);
    assert_eq!(open(&format!("{plain}\n{lamp}")), first);
}

/// A person corrects a title in Ibis, then in the file too.
#[test]
fn undo_never_brings_back_what_the_file_no_longer_says() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, id) = edited_source(dir.path());
    assert!(read(&w, Default::default()).undo.is_some());
    std::fs::write(
        dir.path().join("tide.bib"),
        SOURCE.replace("Invented Tide", "Revised Tide"),
    )
    .unwrap();
    let opened = w
        .engine
        .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default());
    assert_eq!(opened, Ok(None));
    assert_eq!(stored(dir.path(), &id).csl["title"], "Local Tide");
    if read(&w, Default::default()).undo.is_some() {
        take_back(&w);
        assert_eq!(stored(dir.path(), &id).csl["title"], "Revised Tide");
    }
}

#[test]
fn a_corrected_doi_is_the_same_reference_in_ibis_or_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, id) = edited_source(dir.path());
    let refresh = |doi: &str| {
        std::fs::write(dir.path().join("tide.bib"), SOURCE.replace("10.1234/tide", doi)).unwrap();
        let opened = window(dir.path()).engine.open_chosen(
            &w.settings,
            Some(&source),
            None,
            LibraryView::App,
            &Default::default(),
        );
        assert_eq!(opened, Ok(None));
        stored(dir.path(), &id).csl["DOI"].clone()
    };
    assert_eq!(refresh("10.1234/tides"), "10.1234/tides");
    let mut draft = typed(&form(&w, Some(id.clone()), None));
    set(&mut draft, "DOI", "10.1234/corrected");
    save(&w, draft);
    assert_eq!(refresh("10.1234/tides"), "10.1234/corrected");
    assert_eq!(refresh("10.1234/other"), "10.1234/corrected");
    assert_eq!(read(&w, Default::default()).total, 1);
}

/// A person deletes a reference, then its entry changes in the file.
#[test]
fn a_change_to_a_deleted_reference_leaves_the_rest_readable() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, id) = edited_source(dir.path());
    let page = read(&w, Default::default());
    w.change_library(Trash { items: page.selection }).unwrap();
    let news = format!(
        "{}\n@book{{lantern,title={{Invented Lantern}}}}",
        SOURCE.replace("doi=", "publisher={Invented Press},doi=")
    );
    std::fs::write(dir.path().join("tide.bib"), news).unwrap();
    let open = || {
        let opened = w
            .engine
            .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default());
        assert_eq!(opened, Ok(None));
    };
    open();
    assert_eq!(read(&w, Default::default()).total, 1);
    take_back(&w);
    open();
    assert_eq!(read(&w, Default::default()).total, 2);
    assert_eq!(stored(dir.path(), &id).csl["publisher"], "Invented Press");
}

#[test]
fn edited_source_offline_cannot_supply_current_document_data() {
    let dir = tempfile::tempdir().unwrap();
    let (w, _, _) = edited_source(dir.path());
    std::fs::remove_file(dir.path().join("tide.bib")).unwrap();
    assert!(
        crate::picker::connection::current_library(window(dir.path()).engine, &w.settings, &Default::default())
            .is_err()
    );
}

#[test]
fn projected_records_offer_only_the_key_and_keep_provider_data_through_undo() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let path = dir.path().join("provider.bib");
    std::fs::write(&path, "@book{tide,title={Invented Tide},author={Vale, Ada}}").unwrap();
    let mut source = ibis_sources::load_file(&path).unwrap();
    source.kind = ibis_core::contract::LibraryKind::Zotero;
    let mut local = LocalLibrary::open_in(dir.path()).unwrap();
    local.import(&source, &Default::default()).unwrap();
    let id = read(&w, Default::default()).rows.remove(0).item;
    let before = stored(dir.path(), &id);
    let shown = form(&w, Some(id.clone()), None);
    assert!(shown.types.is_empty() && shown.roles.is_empty() && shown.people.is_empty());
    assert_eq!(shown.fields.len(), 1);
    let mut draft = typed(&shown);
    set(&mut draft, "citation-key", "chosen");
    draft.item_type = "report".into();
    draft.values.push(RecordValue {
        id: "title".into(),
        value: "Ignored".into(),
    });
    save(&w, draft);
    let after = stored(dir.path(), &id);
    assert_eq!(after.csl, before.csl);
    assert_eq!(after.citation_key(), Ok(Some("chosen")));
    take_back(&w);
    assert_eq!(stored(dir.path(), &id), before);
}

#[test]
fn edited_source_attachment_proof_survives_opening_an_additional_file() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, _) = edited_source(dir.path());
    let reader = window(dir.path()).engine;
    reader
        .open_chosen(
            &w.settings,
            Some(&source),
            None,
            LibraryView::Command,
            &Default::default(),
        )
        .unwrap();
    let other = dir.path().join("other.bib");
    std::fs::write(&other, "@book{other,title={Other Shore}}").unwrap();
    reader.open_file_id(&other, &Default::default()).unwrap();
    let snapshot = reader.snapshot().unwrap();
    let id = snapshot.unique_key_owner("tide").unwrap();
    assert!(reader.picker_file_uri(id, &Default::default()).is_some());
    std::fs::write(dir.path().join("tide.bib"), SOURCE.replace("Invented", "Changed")).unwrap();
    assert!(reader.picker_file_uri(id, &Default::default()).is_none());
}

#[test]
fn projected_records_with_missing_titles_can_still_change_keys() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let path = dir.path().join("provider.bib");
    std::fs::write(&path, "@book{tide,title={Invented Tide}}").unwrap();
    let mut source = ibis_sources::load_file(&path).unwrap();
    source.kind = ibis_core::contract::LibraryKind::Zotero;
    let mut row = source.snapshot.objects()[0].object.clone();
    let LibraryObject::Record(r) = &mut row else {
        unreachable!()
    };
    r.csl.remove("title");
    source.snapshot = ibis_core::contract::Snapshot::new(vec![row]).unwrap();
    let mut local = LocalLibrary::open_in(dir.path()).unwrap();
    local.import(&source, &Default::default()).unwrap();
    let id = read(&w, Default::default()).rows.remove(0).item;
    let mut draft = typed(&form(&w, Some(id.clone()), None));
    set(&mut draft, "citation-key", "shoal");
    save(&w, draft);
    let after = stored(dir.path(), &id);
    assert!(!after.csl.contains_key("title"));
    assert_eq!(after.citation_key(), Ok(Some("shoal")));
}

fn pick(index: usize, choice: Option<IntakeChoice>) -> IntakePick {
    IntakePick { index, choice }
}

fn review(work: &Work, change: HomeLibraryChange) -> IntakeReview {
    let HomeResult::Intake { review } = work.change_library(change).unwrap() else {
        panic!()
    };
    review
}

fn pasted(work: &Work, text: &str) -> IntakeReview {
    let text = text.into();
    review(
        work,
        ReadIntake {
            target: None,
            paths: vec![],
            text,
        },
    )
}

/// Saves what the review starts with ticked, as pressing Save at once does.
fn ticked(review: &IntakeReview) -> HomeLibraryChange {
    let rows = review.rows.iter().enumerate();
    SaveIntake {
        revision: review.revision,
        picks: rows
            .filter(|(_, row)| row.state == IntakeState::Selected)
            .map(|(i, row)| pick(i, row.choices.first().map(|option| option.choice)))
            .collect(),
    }
}

fn titles(review: &IntakeReview) -> Vec<&str> {
    review.rows.iter().map(|row| row.title.as_str()).collect()
}

/// The window lists a thousand works. One more row stands for the others.
#[test]
fn intake_saves_a_whole_library_and_knows_it_the_second_time() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let path = dir.path().join("whole.bib");
    let mut text: String = (0..1200)
        .map(|i| format!("@book{{k{i},title={{Invented volume {i}}},year=1999,volume=1}}\n"))
        .collect();
    // Another work under a key the file already used is a row like any other.
    text += "@book{k7,title={Invented appendix},year=2001}";
    std::fs::write(&path, text).unwrap();
    let whole = || ReadIntake {
        target: None,
        paths: vec![path.display().to_string()],
        text: String::new(),
    };
    let open = review(&work, whole());
    assert_eq!(open.rows.len(), 1001);
    let summary = work
        .words
        .counted("intake-summary", &[("new", 1201), ("held", 0), ("unread", 0)]);
    assert_eq!(open.message.as_deref(), Some(summary.as_str()));
    let rest = open.rows.last().unwrap();
    assert_eq!(rest.title, work.words.counted("intake-rest", &[("count", 201)]));
    work.change_library(ticked(&open)).unwrap();
    assert_eq!(total(&work), 1201);

    let again = review(&work, whole());
    assert!(again.rows.iter().all(|row| row.state != IntakeState::Selected));
    // Only what the person ticks is saved.
    let one = "@book{k9999,title={Invented last volume},year=1999}";
    std::fs::write(&path, std::fs::read_to_string(&path).unwrap() + one).unwrap();
    let grown = review(&work, whole());
    work.change_library(ticked(&grown)).unwrap();
    assert_eq!(total(&work), 1202);

    // What differs from the library needs a decision, so none is saved unseen.
    let changed = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, changed.replace("volume=1", "volume=2,publisher={Reed}")).unwrap();
    let differing = review(&work, whole());
    assert_eq!(differing.rows.len(), 1001);
    assert!(differing.rows[1000].state == IntakeState::Unreadable);
    // A pick of a row without a choice is refused, and names no hidden work.
    for index in [1000, 1001] {
        let picks = vec![pick(index, None)];
        let revision = differing.revision;
        assert!(work.change_library(SaveIntake { revision, picks }).is_err());
    }
}

/// Two papers can share a title, authors and year. The DOI says which is meant.
#[test]
fn intake_finds_a_work_by_its_doi_before_its_title() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let entry = |n: u8, more: &str| {
        format!("@book{{k{n},title={{Invented tides}},year=2020,doi={{10.5555/tide.{n}}}{more}}}\n")
    };
    for n in [1, 2] {
        let open = pasted(&work, &entry(n, ""));
        let both = open.rows[0].choices.last().map(|option| option.choice);
        let revision = open.revision;
        let picks = vec![pick(0, both)];
        work.change_library(SaveIntake { revision, picks }).unwrap();
    }
    work.change_library(ticked(&pasted(&work, &entry(2, ",publisher={Reed}"))))
        .unwrap();
    let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let filled = |key: &str| {
        let id = snapshot.unique_key_owner(key).unwrap();
        let record = snapshot.get(id).unwrap().object.as_record().unwrap();
        record.csl.get("publisher").is_some()
    };
    assert!(!filled("k1") && filled("k2"));
}

/// The second paper under a key gets one of its own. A document may cite it by
/// that key, so it comes back out of the Trash with it, and with its details.
#[test]
fn intake_brings_back_a_work_with_the_key_ibis_gave_it() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let first = "@book{k,title={Invented reeds},year=2020}";
    let second = "@book{k,title={Invented sedges},year=2021,publisher={Reed}}";
    for entry in [first, second] {
        work.change_library(ticked(&pasted(&work, entry))).unwrap();
    }
    let sedges = || {
        let rows = read(&work, Default::default()).rows;
        rows.into_iter().find(|row| row.title == "Invented sedges")
    };
    let record = |item: &ItemRef| {
        let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
        let snapshot = library.engine().snapshot().unwrap();
        snapshot.get(item).unwrap().object.as_record().unwrap().clone()
    };
    let before = sedges().unwrap();
    let was = record(&before.item);
    take_back(&work);
    assert!(sedges().is_none());
    let sparse = second.replace(",publisher={Reed}", "");
    work.change_library(ticked(&pasted(&work, &sparse))).unwrap();
    let after = sedges().unwrap();
    assert_eq!(after.item, before.item);
    assert_eq!(record(&after.item), was);
}

/// A saved book without a year can be either edition. Only the person knows.
#[test]
fn intake_lets_the_person_choose_which_of_two_editions_a_saved_book_is() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    work.change_library(ticked(&pasted(&work, "@book{k,title={Invented tides}}")))
        .unwrap();
    let editions = "@book{a,title={Invented tides},year=2020}\n@book{b,title={Invented tides},year=2021}";
    let open = pasted(&work, editions);
    assert_eq!(open.rows.len(), 2);
    assert!(open.rows.iter().all(|row| row.state == IntakeState::Available));
}

/// The first of two to state a key keeps it, and a key Ibis makes up is never
/// one that a later work states.
#[test]
fn intake_gives_no_work_a_key_that_another_one_states() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let entries = [("k", "Invented hills"), ("k", "Reeds"), ("reeds", "Invented lakes")];
    let paths = entries.iter().enumerate().map(|(i, (key, title))| {
        let path = dir.path().join(format!("{i}.bib"));
        std::fs::write(&path, format!("@book{{{key},title={{{title}}}}}")).unwrap();
        path.display().to_string()
    });
    let open = review(
        &work,
        ReadIntake {
            target: None,
            paths: paths.collect(),
            text: String::new(),
        },
    );
    work.change_library(ticked(&open)).unwrap();
    let page = read(&work, Default::default());
    let key = |title: &str| page.rows.iter().find(|row| row.title == title).unwrap().key.clone();
    assert_eq!(key("Invented hills"), "k");
    assert_eq!(key("Invented lakes"), "reeds");
    assert_ne!(key("Reeds"), "reeds");
}

/// A key the review showed as free can be used elsewhere before Save.
#[test]
fn intake_is_read_again_when_its_key_was_taken_since() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let open = pasted(&work, "@book{k,title={Invented reeds}}");
    save(
        &work,
        draft(None, &[("title", "Invented hills"), ("citation-key", "k")]),
    );
    let again = review(&work, ticked(&open));
    let taken = work.words.get("intake-key");
    assert!(again.rows[0].reason.contains(&taken), "{}", json!(again.rows));
    work.change_library(ticked(&again)).unwrap();
    assert_eq!(read(&work, Default::default()).total, 2);
}

/// Works left out with the row for the rest stay out once they are listed.
#[test]
fn intake_keeps_the_rest_left_out_when_it_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let path = dir.path().join("whole.bib");
    let entries = |from: usize| -> String {
        (from..1002)
            .map(|i| format!("@book{{k{i},title={{Invented volume {i}}}}}\n"))
            .collect()
    };
    std::fs::write(&path, entries(0)).unwrap();
    let whole = ReadIntake {
        target: None,
        paths: vec![path.display().to_string()],
        text: String::new(),
    };
    let open = review(&work, whole);
    let without_rest = |review: &IntakeReview| {
        let SaveIntake { revision, mut picks } = ticked(review) else {
            unreachable!()
        };
        picks.retain(|pick| pick.index < 1000);
        SaveIntake { revision, picks }
    };
    std::fs::write(&path, entries(1)).unwrap();
    let again = review(&work, without_rest(&open));
    assert_eq!(again.rows.len(), 1001);
    let left_out = |index: usize| again.rows[index].state == IntakeState::Available;
    assert!(!left_out(998) && left_out(999) && left_out(1000));
}

/// A paper in the Trash with the DOI is the one meant, not another with its title.
#[test]
fn intake_takes_the_paper_with_the_doi_out_of_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let entry = |n: u8| format!("@book{{k{n},title={{Invented tides}},year=2020,doi={{10.5555/tide.{n}}}}}\n");
    work.change_library(ticked(&pasted(&work, &entry(1)))).unwrap();
    let first = read(&work, Default::default());
    let gone = first.rows[0].item.clone();
    let items = first.selection.clone();
    work.change_library(Trash { items }).unwrap();
    // Another paper with this title is saved after it.
    let other = pasted(&work, &entry(2));
    let picks = vec![pick(0, other.rows[0].choices.last().map(|option| option.choice))];
    let revision = other.revision;
    work.change_library(SaveIntake { revision, picks }).unwrap();
    let again = pasted(&work, &entry(1));
    let trashed = work.words.get("intake-trashed");
    assert!(again.rows[0].reason.contains(&trashed), "{}", json!(again.rows));
    work.change_library(ticked(&again)).unwrap();
    let page = read(&work, Default::default());
    assert!(page.total == 2 && page.rows.iter().any(|row| row.item == gone));
}

/// The reference was read, so only its PDF is missing.
#[test]
fn intake_says_on_the_reference_that_its_pdf_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let file = dir.path().join("two.bib");
    std::fs::write(
        &file,
        "@book{a,title={Invented lake},year=2020,file={gone.pdf}}\n@book{b,title={Invented reeds},year=2021}",
    )
    .unwrap();
    let read = work.change_library(ReadIntake {
        target: None,
        paths: vec![file.display().to_string()],
        text: String::new(),
    });
    let Ok(HomeResult::Intake { review }) = read else {
        panic!()
    };
    let said = json!(review).to_string();
    assert_eq!(review.rows.len(), 2, "{said}");
    assert!(
        review.rows.iter().all(|row| row.state == IntakeState::Selected),
        "{said}"
    );
    assert!(review.rows[0].reason.contains("PDF"), "{said}");
    let message = review.message.unwrap();
    assert!(message.contains("read: 0") && message.contains("open: 1"), "{message}");
}

/// Two chapters of one book share its ISBN, and even their title.
#[test]
fn intake_keeps_two_chapters_of_one_book_apart() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let chapter = |n: u8| {
        format!(
            "@incollection{{c{n},title={{Introduction}},year=2020,isbn={{9780306406157}},doi={{10.5555/part.{n}}}}}"
        )
    };
    work.change_library(ticked(&pasted(&work, &chapter(1)))).unwrap();
    let other = pasted(&work, &chapter(2));
    assert!(other.rows[0].state == IntakeState::Available, "{}", json!(other.rows));
    let both = pasted(&work, &format!("{}\n{}", chapter(2), chapter(3)));
    assert_eq!(both.rows.len(), 2);
}

/// Its old key names another paper now, so it comes back under one of its own.
#[test]
fn intake_restores_no_key_that_another_reference_goes_by() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let lake = "@book{k,title={Invented lake},year=2020}";
    w.change_library(ticked(&pasted(&w, lake))).unwrap();
    let items = read(&w, Default::default()).selection;
    w.change_library(Trash { items }).unwrap();
    let file = dir.path().join("reeds.bib");
    std::fs::write(&file, "@book{k,title={Invented reeds},year=2021}").unwrap();
    let source = LibrarySetting::Bibtex(file);
    std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
    let engine = window(dir.path()).engine;
    engine
        .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default())
        .unwrap();
    w.change_library(ticked(&pasted(&w, lake))).unwrap();
    let page = read(&w, Default::default());
    let key = |title: &str| page.rows.iter().find(|row| row.title == title).unwrap().key.clone();
    assert_eq!(key("Invented reeds"), "k");
    assert_ne!(key("Invented lake"), "k");
}

/// A document may cite it, also after its file is no longer the library.
#[test]
fn intake_brings_back_a_trashed_work_whose_source_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let file = dir.path().join("lake.bib");
    let entry = "@book{lake,title={Invented lake},year=2020}";
    std::fs::write(&file, entry).unwrap();
    let source = LibrarySetting::Bibtex(file);
    let open = |source: Option<&LibrarySetting>| {
        std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
        let engine = window(dir.path()).engine;
        engine
            .open_chosen(&w.settings, source, None, LibraryView::App, &Default::default())
            .unwrap();
    };
    open(Some(&source));
    let page = read(&w, Default::default());
    let lake = page.rows[0].item.clone();
    w.change_library(Trash { items: page.selection }).unwrap();
    open(None);
    w.change_library(ticked(&pasted(&w, entry))).unwrap();
    let page = read(&w, Default::default());
    assert_eq!((page.total, &page.rows[0].item), (1, &lake));
    assert_eq!(page.rows[0].key, "lake");
    take_back(&w);
    assert_eq!(read(&w, Default::default()).total, 0);
}

#[test]
fn own_references_are_exported_while_another_file_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    add(&work, "reed2024");
    let item = read(&work, Default::default()).rows[0].item.clone();
    let open = dir.path().join("open.bib");
    std::fs::write(&open, "@book{lake2020,title={Invented lake},year=2020}").unwrap();
    let saved = dir.path().join("saved.bib");
    let request = HomeStartRequest {
        language: Language::English,
        library_file: Some(open.display().to_string()),
        work: HomeWork::ExportReferences {
            items: vec![item],
            format: HomeExportFormat::Bibtex,
            destination: saved.display().to_string(),
            style: None,
        },
    };
    work.execute(request, None, None).map(drop).unwrap();
    assert!(std::fs::read_to_string(saved).unwrap().contains("reed2024"));
}

#[test]
fn intake_takes_a_work_back_out_of_the_trash_with_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let entry = "@book{own2020,title={Invented delta},year=2020}";
    let keys = |work: &Work| -> Vec<String> {
        let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
        let snapshot = library.engine().snapshot().unwrap();
        let rows = read(work, Default::default()).rows;
        rows.iter()
            .map(|row| {
                let record = snapshot.get(&row.item).unwrap().object.as_record().unwrap();
                record.citation_key().unwrap().unwrap().to_owned()
            })
            .collect()
    };
    work.change_library(ticked(&pasted(&work, entry))).unwrap();
    let first = read(&work, Default::default()).rows[0].item.clone();
    take_back(&work);
    assert_eq!(read(&work, Default::default()).total, 0);

    let again = pasted(
        &work,
        "@book{own2020,title={Invented delta},year=2020,publisher={Reed}}",
    );
    assert!(again.rows[0].reason.contains(&work.words.get("intake-trashed")));
    work.change_library(ticked(&again)).unwrap();
    assert_eq!(keys(&work), ["own2020"]);
    assert_eq!(read(&work, Default::default()).rows[0].item, first);

    // Undo puts it back as it was, and another paper never takes its key.
    take_back(&work);
    assert_eq!(read(&work, Default::default()).total, 0);
    let other = pasted(&work, "@book{own2020,title={Invented mountain},year=2020}");
    assert!(!other.rows[0].reason.contains(&work.words.get("intake-trashed")));
    work.change_library(ticked(&other)).unwrap();
    assert_ne!(keys(&work), ["own2020"]);
}

#[test]
fn intake_mixes_sources_compares_without_writing_and_undoes_once() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let folder = dir.path().join("incoming");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(
        folder.join("a.bib"),
        "@book{one,title={Invented delta},year=2026}\n@book{two,title={Invented lake}}",
    )
    .unwrap();
    std::fs::write(folder.join("b.ris"), "TY  - JOUR\nTI  - Invented sky\nER  - \n").unwrap();
    std::fs::write(folder.join("c.json"), "broken").unwrap();
    std::fs::write(
        folder.join("d.enw"),
        "%0 Book\n%T Invented plain\n%A Marsh, Lee\n%D 2026\n%X Invented summary\n%K reeds\n\n",
    )
    .unwrap();
    let proposed = || {
        review(
            &work,
            ReadIntake {
                target: None,
                paths: vec![folder.display().to_string()],
                text: "@book{third,title={Invented delta},publisher={Reed},year=2024}".into(),
            },
        )
    };
    let first = proposed();
    assert_eq!(first.rows.len(), 6, "{}", json!(first.rows));
    assert!(first.rows[5].state == IntakeState::Unreadable);
    assert!(first.message.unwrap().contains("New: 5"));
    assert!(
        LocalLibrary::existing(&crate::settings::library_root(&work.settings).unwrap())
            .unwrap()
            .is_none()
    );
    let all = proposed();
    let HomeResult::LibraryChanged { message, .. } = work.change_library(ticked(&all)).unwrap() else {
        panic!()
    };
    assert_eq!(message, work.words.counted("intake-saved", &[("count", 5)]));
    let page = read(&work, Default::default());
    assert_eq!(page.total, 5);
    let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let plain = page.rows.iter().find(|row| row.title == "Invented plain").unwrap();
    let plain = snapshot.get(&plain.item).unwrap().object.as_record().unwrap();
    assert_eq!(plain.csl.get("abstract").unwrap(), "Invented summary");
    assert_eq!(plain.csl.get("keyword").unwrap(), "reeds");

    // Missing details start ticked and change nothing already there.
    let more = pasted(
        &work,
        "@article{another,title={Invented delta},year=2026,publisher={Reed}}",
    );
    assert!(more.rows[0].state == IntakeState::Selected && more.rows[0].choices[0].choice == IntakeChoice::Fill);
    work.change_library(ticked(&more)).unwrap();
    let page = read(&work, Default::default());
    assert_eq!(page.total, 5);
    assert!(page.undo.unwrap().label.contains("Add Missing Details and Files"));
    take_back(&work);
    assert_eq!(read(&work, Default::default()).total, 5);

    // With nothing to add, a saved work starts unticked and can only be saved apart.
    let again = proposed();
    assert!(again.rows[..5].iter().all(|row| row.state == IntakeState::Available));
    assert_eq!(again.rows[0].choices.len(), 1);
    work.change_library(SaveIntake {
        revision: again.revision,
        picks: vec![pick(0, Some(IntakeChoice::Both)), pick(1, Some(IntakeChoice::Both))],
    })
    .unwrap();
    assert_eq!(read(&work, Default::default()).total, 7);
    take_back(&work);
    assert_eq!(read(&work, Default::default()).total, 5);
}

#[test]
fn intake_reads_one_work_once_and_keeps_two_that_disagree_apart() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    // The undated entry matches both dated ones, which are two works.
    let text = "@book{a,title={Invented tides}}\n@book{b,title={Invented tides},year=2020}\n\
        @book{c,title={Invented tides},year=2021}\n@book{d,title={Invented tides},year=2021,publisher={Reed}}";
    let all = pasted(&work, text);
    assert_eq!(titles(&all), ["Invented tides", "Invented tides"]);
    assert!(all.rows.iter().all(|row| row.state == IntakeState::Selected));
    work.change_library(ticked(&all)).unwrap();
    let years = |page: &HomeLibraryView| page.rows.iter().map(|row| row.year.clone()).collect::<BTreeSet<_>>();
    assert_eq!(years(&read(&work, Default::default())).len(), 2);

    // The same identifier with another title: both are shown, one starts unticked.
    let twice = pasted(
        &work,
        "@article{e,title={Invented Shores},eprinttype={arxiv},eprint={2301.12345}}\n\
         @article{f,title={Invented Harbors},eprinttype={arxiv},eprint={2301.12345}}",
    );
    let repeat = twice
        .rows
        .iter()
        .position(|row| row.state == IntakeState::Available)
        .unwrap();
    assert_eq!(twice.rows[repeat].title, "Invented Harbors");
    assert!(twice.rows[1 - repeat].state == IntakeState::Selected);
    work.change_library(SaveIntake {
        revision: twice.revision,
        picks: vec![pick(repeat, None)],
    })
    .unwrap();
    let page = read(&work, Default::default());
    assert_eq!(page.total, 3);
    let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let harbor = page.rows.iter().find(|row| row.title == "Invented Harbors").unwrap();
    let saved = snapshot.get(&harbor.item).unwrap().object.as_record().unwrap();
    assert!(
        saved
            .identifiers
            .iter()
            .any(|id| id.kind == "arxiv" && id.value == "2301.12345")
    );
}

#[test]
fn intake_keeps_a_review_when_something_else_changes_and_names_a_taken_key() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    work.change_library(ticked(&pasted(&work, "@book{reed,title={Invented reeds}}")))
        .unwrap();
    let held = read(&work, Default::default()).rows[0].item.clone();
    let add = "@book{reed,title={Invented sedges}}\n@book{more,title={Invented reeds},year=2026}";
    // Another connection to the same Library, as another window or device has.
    let other = window(dir.path());

    let open = pasted(&work, add);
    assert_eq!(titles(&open), ["Invented reeds", "Invented sedges"]);
    assert!(open.rows[1].reason.contains(&work.words.get("intake-key")));
    other
        .change_library(ticked(&pasted(&other, "@book{x,title={Invented rushes}}")))
        .unwrap();
    other
        .change_library(CreateCollection {
            name: "Invented marsh".into(),
        })
        .unwrap();
    let HomeResult::LibraryChanged { .. } = work.change_library(ticked(&open)).unwrap() else {
        panic!("an unrelated change read the review again")
    };
    assert_eq!(read(&work, Default::default()).total, 3);

    // A change to the very reference the review would fill does ask again.
    let open = pasted(&work, "@book{y,title={Invented reeds},publisher={Reed}}");
    other
        .change_library(ticked(&pasted(
            &other,
            "@book{z,title={Invented reeds},publisher={Marsh}}",
        )))
        .unwrap();
    let again = review(&work, ticked(&open));
    assert!(again.message.is_some());
    assert!(again.rows[0].state == IntakeState::Available);
    assert!(read(&work, Default::default()).rows.iter().any(|row| row.item == held));
}

#[test]
fn intake_offers_both_papers_under_one_key_and_gives_the_second_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let path = dir.path().join("refs.bib");
    let text = "@book{reed,title={Invented reeds},year=2024} @book{reed,title={Invented sedges},year=2025}\n\
                @book{reed,title={Invented reeds},year=2024}\n@book{reed,title={Invented";
    std::fs::write(&path, text).unwrap();
    let open = review(
        &work,
        ReadIntake {
            target: None,
            paths: vec![path.display().to_string()],
            text: String::new(),
        },
    );
    let offered: Vec<_> = open
        .rows
        .iter()
        .filter(|row| row.state == IntakeState::Selected)
        .collect();
    assert_eq!(
        offered.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(),
        ["Invented reeds", "Invented sedges"]
    );
    let new_key = work.words.get("intake-key");
    assert!(!offered[0].reason.contains(&new_key) && offered[1].reason.contains(&new_key));
    work.change_library(ticked(&open)).unwrap();
    let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let keys: std::collections::BTreeMap<_, _> = read(&work, Default::default())
        .rows
        .iter()
        .map(|row| {
            let record = snapshot.get(&row.item).unwrap().object.as_record().unwrap();
            (row.title.clone(), record.citation_key().unwrap().unwrap().to_owned())
        })
        .collect();
    assert_eq!(keys["Invented reeds"], "reed");
    assert_ne!(keys["Invented sedges"], "reed");
}

#[test]
fn intake_changed_file_rolls_back_previous_rows_then_refreshes() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let paths = ["a.bib", "b.bib"].map(|file| dir.path().join(file));
    for (i, path) in paths.iter().enumerate() {
        std::fs::write(path, format!("@book{{k{i},title={{Invented {i}}}}}")).unwrap();
    }
    let HomeResult::Intake { review } = work
        .change_library(ReadIntake {
            target: None,
            paths: paths.iter().map(|p| p.display().to_string()).collect(),
            text: String::new(),
        })
        .unwrap()
    else {
        panic!()
    };
    std::fs::write(&paths[1], "@book{k1,title={Invented 2}}").unwrap();
    let save = || SaveIntake {
        revision: review.revision,
        picks: vec![pick(0, None), pick(1, None)],
    };
    let HomeResult::Intake { review } = work.change_library(save()).unwrap() else {
        panic!()
    };
    assert!(review.message.is_some());
    assert_eq!(review.rows[1].title, "Invented 2");
    assert_eq!(read(&work, Default::default()).total, 0);
    work.change_library(save()).unwrap();
    assert_eq!(read(&work, Default::default()).total, 2);
    assert!(work.change_library(save()).is_err());
    take_back(&work);
    assert_eq!(read(&work, Default::default()).total, 0);
}

#[test]
#[cfg(unix)]
fn intake_follows_a_link_once() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let work = window(&root);
    let (real, other) = (root.join("real.bib"), root.join("other.bib"));
    std::fs::write(&real, "@book{a,title={Invented reeds}}").unwrap();
    std::fs::write(&other, "@book{b,title={Invented moss}}").unwrap();
    std::fs::write(root.join("notes.txt"), "Invented notes").unwrap();
    let (link, wrong) = (root.join("link.bib"), root.join("wrong.bib"));
    symlink(&real, &link).unwrap();
    symlink(root.join("notes.txt"), &wrong).unwrap();
    let first = review(
        &work,
        ReadIntake {
            target: None,
            paths: [&link, &wrong].map(|p| p.display().to_string()).into(),
            text: String::new(),
        },
    );
    assert_eq!(titles(&first), ["Invented reeds", "wrong.bib"]);
    assert!(first.rows[1].state == IntakeState::Unreadable);

    // The link leads elsewhere now, but the review stays with the first file.
    std::fs::remove_file(&link).unwrap();
    symlink(&other, &link).unwrap();
    std::fs::write(&real, "@book{a,title={Invented reeds again}}").unwrap();
    let again = review(&work, ticked(&first));
    assert_eq!(titles(&again), ["Invented reeds again", "wrong.bib"]);
}

#[test]
fn intake_keeps_every_decision_when_it_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    work.change_library(ticked(&pasted(&work, "@book{reed,title={Invented reeds}}")))
        .unwrap();
    let file = dir.path().join("more.bib");
    let entries =
        "@book{a,title={Invented reeds},year=2026}\n@book{b,title={Invented tides}}\n@book{c,title={Invented lakes}}";
    std::fs::write(&file, entries).unwrap();
    let open = review(
        &work,
        ReadIntake {
            target: None,
            paths: vec![file.display().to_string()],
            text: String::new(),
        },
    );
    assert_eq!(titles(&open), ["Invented reeds", "Invented tides", "Invented lakes"]);
    // The first apart instead of filled in, the second left out.
    let picks = vec![pick(0, Some(IntakeChoice::Both)), pick(2, None)];
    std::fs::write(&file, format!("{entries}\n@book{{d,title={{Invented hills}}}}")).unwrap();
    let again = review(
        &work,
        SaveIntake {
            revision: open.revision,
            picks,
        },
    );
    let states: Vec<_> = again
        .rows
        .iter()
        .map(|row| (row.title.as_str(), row.state == IntakeState::Selected))
        .collect();
    assert_eq!(
        states,
        [
            ("Invented reeds", true),
            ("Invented tides", false),
            ("Invented lakes", true),
            ("Invented hills", true)
        ]
    );
    assert!(again.rows[0].choices[0].choice == IntakeChoice::Both);
}

#[test]
fn intake_sends_no_prose_before_it_is_asked_and_takes_no_stated_key() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    std::fs::write(&work.settings, r#"{"online_actions":true}"#).unwrap();
    let prose = pasted(&work, "An invented finding nobody has published");
    assert!(prose.look_up.is_some());
    assert_eq!(titles(&prose), ["An invented finding nobody has published"]);

    work.change_library(ticked(&pasted(&work, "@book{x,title={Invented hills}}")))
        .unwrap();
    // The first would be given the key the second states.
    work.change_library(ticked(&pasted(
        &work,
        "@book{x,title={Invented reeds},author={Marsh, Lee},year=2026}\n@book{marsh2026,title={Invented lakes}}",
    )))
    .unwrap();
    let page = read(&work, Default::default());
    let key = |title: &str| page.rows.iter().find(|row| row.title == title).unwrap().key.clone();
    assert_eq!(key("Invented lakes"), "marsh2026");
    assert_ne!(key("Invented reeds"), "x");
}

/// Answers a DOI and finds nothing else, and tells every request it got.
fn catalogue() -> (crate::online::http::Http, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let (asked, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(&stream).lines().map_while(std::result::Result::ok);
            let request: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let found = request[0].contains("reeds");
            if asked.send(request[0].clone()).is_err() {
                return;
            }
            let body = r#"{"DOI":"10.5555/reeds","type":"book","title":"Invented reeds"}"#;
            let (status, body) = if found { ("200 OK", body) } else { ("404 Not Found", "") };
            let length = body.len();
            let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}");
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (crate::online::http::Http::local(url.parse().unwrap()), requests)
}

/// A stand-in for `ibis __extract-pdf`: each [`paper`] holds its own answer.
fn read_papers(dir: &Path, work: &mut Work) {
    #[cfg(unix)]
    let program = {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join("invented-ibis");
        std::fs::write(&program, "#!/bin/sh\ngrep -a '^{\"details\"'\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        program
    };
    #[cfg(windows)]
    let program = {
        let program = dir.join("invented-ibis.cmd");
        // The reader may start no other program and has no PATH: cmd reads and answers by itself.
        let script = "@setlocal enabledelayedexpansion\r\n@set /p paper=\r\n@echo(!paper:*{={!\r\n";
        std::fs::write(&program, script).unwrap();
        program
    };
    work.engine = work
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
}

fn paper(dir: &Path, name: &str, title: &str, doi: &str) -> String {
    let doi = Some(doi.to_owned());
    paper_that_says(
        dir,
        name,
        title,
        ibis_sources::pdf::Stated {
            doi,
            ..Default::default()
        },
    )
}

fn paper_that_says(dir: &Path, name: &str, title: &str, said: ibis_sources::pdf::Stated) -> String {
    use ibis_sources::pdf::{Answer, Said, Stated};
    let info = Stated {
        title: Some(title.into()),
        ..said
    };
    let said = Said {
        pages: 1,
        info,
        xmp: Stated::default(),
        text: vec![],
    };
    let answer = serde_json::to_string(&Answer::Details(Box::new(said))).unwrap();
    let path = dir.join(name).with_extension("pdf");
    std::fs::write(&path, format!("%PDF-1.7\n{answer}\n")).unwrap();
    path.display().to_string()
}

#[test]
fn a_lookup_sends_only_the_ticked_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut work = window(dir.path());
    let (http, requests) = catalogue();
    work.engine.online_test_http = Some(Arc::new(http));
    let services = r#"{"online_actions":true,"online_services":["crossref","openalex","websites"]}"#;
    std::fs::write(&work.settings, services).unwrap();
    read_papers(dir.path(), &mut work);
    let papers = ["open-paper", "private-paper"].map(|name| {
        paper(
            dir.path(),
            name,
            &format!("An invented {name}"),
            &format!("10.5555/{name}"),
        )
    });
    let first = review(
        &work,
        ReadIntake {
            target: None,
            paths: papers.to_vec(),
            text: "10.5555/reeds\nAn open invented finding\nA private invented finding".into(),
        },
    );
    assert!(first.look_up.is_some());
    let asked = requests.try_iter().collect::<Vec<_>>();
    assert!(
        !asked.is_empty() && asked.iter().all(|line| line.contains("reeds")),
        "{asked:?}"
    );
    let rows = first.rows.iter().enumerate();
    let picks: Vec<_> = rows
        .filter(|(_, row)| row.title.contains("open"))
        .map(|(i, _)| pick(i, None))
        .collect();
    let reeds = |review: &IntakeReview| titles(review).contains(&"Invented reeds");
    assert!(reeds(&first), "{}", json!(first.rows));
    assert_eq!((picks.len(), first.rows.len()), (2, 5));

    let again = review(
        &work,
        LookUpIntake {
            revision: first.revision,
            picks,
        },
    );
    let asked = requests.try_iter().collect::<Vec<_>>().join("\n");
    assert!(asked.contains("An+open+invented"), "{asked}");
    assert!(asked.contains("open-paper"), "{asked}");
    assert!(!asked.contains("private") && !asked.contains("reeds"), "{asked}");
    // What was found before stays, and what stayed here can still be asked about.
    assert!(reeds(&again) && again.look_up.is_some(), "{}", json!(again.rows));
    let left_out = again.rows.iter().filter(|row| row.state == IntakeState::Available);
    assert_eq!(left_out.count(), 3, "{}", json!(again.rows));
}

#[test]
fn a_lookup_sends_nothing_unticked_changed_or_alike() {
    let dir = tempfile::tempdir().unwrap();
    let mut work = window(dir.path());
    let (http, requests) = catalogue();
    work.engine.online_test_http = Some(Arc::new(http));
    let services = r#"{"online_actions":true,"online_services":["crossref","openalex","websites"]}"#;
    std::fs::write(&work.settings, services).unwrap();
    read_papers(dir.path(), &mut work);
    let paths = vec![
        paper(dir.path(), "first", "An invented pair", "10.5555/first"),
        paper(dir.path(), "second", "An invented pair", "10.5555/second"),
        paper(dir.path(), "third", "An invented third", "10.5555/third"),
    ];
    let first = review(
        &work,
        ReadIntake {
            target: None,
            paths,
            // Its lookup failed once, before anything was ticked.
            text: "10.5555/unknown".into(),
        },
    );
    let asked = || requests.try_iter().collect::<Vec<_>>().join("\n");
    let at_first = asked();
    assert!(
        at_first.contains("unknown") && !at_first.contains("first"),
        "{at_first}"
    );
    assert_eq!(first.rows.len(), 4, "{}", json!(first.rows));
    let look_up = |review: &IntakeReview, picks| {
        let revision = review.revision;
        self::review(&work, LookUpIntake { revision, picks })
    };

    let none = look_up(&first, vec![]);
    assert_eq!(asked(), "");
    assert!(none.look_up.is_some());

    // Two papers under one title: only the ticked one is asked about.
    let row = |review: &IntakeReview, holds: &str| {
        let holds = |row: &IntakeRow| json!(row.details).to_string().contains(holds);
        review.rows.iter().position(holds).unwrap()
    };
    let one = look_up(&none, vec![pick(row(&none, "10.5555/second"), None)]);
    let sent = asked();
    assert!(sent.contains("second"), "{sent}");
    assert!(
        !["first", "third", "unknown"].iter().any(|other| sent.contains(other)),
        "{sent}"
    );

    // The person was never shown what the file holds now.
    let third = pick(row(&one, "10.5555/third"), None);
    paper(dir.path(), "third", "A private invented third", "10.5555/private");
    let changed = look_up(&one, vec![third]);
    assert_eq!(asked(), "");
    assert!(changed.message.as_ref().is_some_and(|text| text.contains("changed")));
    assert!(changed.look_up.is_some());

    // Saving asks nothing, also when it has to show the review again.
    let private = pick(row(&changed, "10.5555/private"), None);
    let unknown = pick(row(&changed, "10.5555/unknown"), None);
    paper(dir.path(), "third", "Another invented third", "10.5555/another");
    let again = review(
        &work,
        SaveIntake {
            revision: changed.revision,
            picks: vec![private, unknown],
        },
    );
    assert_eq!(asked(), "");
    assert!(titles(&again).contains(&"Another invented third"));
}

#[test]
fn a_tick_stays_with_the_file_it_was_given_to() {
    let dir = tempfile::tempdir().unwrap();
    let mut work = window(dir.path());
    let (http, requests) = catalogue();
    work.engine.online_test_http = Some(Arc::new(http));
    let services = r#"{"online_actions":true,"online_services":["crossref","openalex","websites","arxiv"]}"#;
    std::fs::write(&work.settings, services).unwrap();
    read_papers(dir.path(), &mut work);
    // Under one title, another DOI makes another work and another journal a repeat.
    for second in ["10.5555/second", ""] {
        let said = |name: &str, doi: &str| ibis_sources::pdf::Stated {
            doi: (!doi.is_empty()).then(|| doi.into()),
            container: Some(format!("The {name} journal")),
            ..Default::default()
        };
        let paper = |name, doi| paper_that_says(dir.path(), name, "An invented pair", said(name, doi));
        let paths = vec![paper("first", "10.5555/first"), paper("second", second)];
        let given = ReadIntake {
            target: None,
            paths: paths.clone(),
            text: String::new(),
        };
        let shown = review(&work, given);
        assert_eq!(shown.rows.len(), 2, "{}", json!(shown.rows));
        let look_up = |review: &IntakeReview, picks| {
            let revision = review.revision;
            self::review(&work, LookUpIntake { revision, picks })
        };
        let holds = |row: &IntakeRow| json!(row.details).to_string().contains("second.pdf");
        let ticked = pick(shown.rows.iter().position(holds).unwrap(), None);
        std::fs::remove_file(&paths[1]).unwrap();
        let left = look_up(&shown, vec![ticked]);
        let ticked = left.rows.iter().enumerate();
        let ticked = ticked.filter(|(_, row)| row.state == IntakeState::Selected);
        let ticked: Vec<_> = ticked.map(|(index, _)| pick(index, None)).collect();
        assert_eq!(json!(ticked), json!([]), "{}", json!(left.rows));
        look_up(&left, ticked);
        let sent = requests.try_iter().collect::<Vec<_>>().join("\n");
        assert_eq!(sent, "", "{}", json!(left.rows));
    }
}

#[test]
fn intake_offline_keeps_what_was_given_and_reads_a_case_here() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    std::fs::write(&work.settings, r#"{"online_actions":false}"#).unwrap();
    let all = pasted(
        &work,
        "10.1234/invented\n9780306406157\narXiv:2301.12345\n12345678\nhttps://example.org/invented/page",
    );
    assert_eq!(all.rows.len(), 5);
    let off = |row: &IntakeRow| row.reason.contains("Online actions are off");
    assert!(all.rows.iter().all(off), "{}", json!(all.rows));
    work.change_library(ticked(&all)).unwrap();
    let page = read(&work, Default::default());
    assert_eq!(page.total, 5);
    let library = LocalLibrary::open_in(&crate::settings::library_root(&work.settings).unwrap()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    assert!(snapshot.objects().iter().any(|object| {
        let record = object.object.as_record();
        record.is_some_and(|r| {
            r.csl
                .get("URL")
                .is_some_and(|url| url == "https://example.org/invented/page")
        })
    }));
    let case = pasted(&work, "Reed v. Marsh, 410 U.S. 113 (1973)");
    assert!(!off(&case.rows[0]), "{}", json!(case.rows));
    assert!(case.rows[0].details.len() > 2, "{}", json!(case.rows));
}

#[test]
fn a_failed_intake_save_can_be_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut work = window(dir.path());
    let HomeResult::Intake { review } = work
        .change_library(ReadIntake {
            target: None,
            paths: vec![],
            text: "@book{reed,title={Invented reeds}}".into(),
        })
        .unwrap()
    else {
        panic!()
    };
    let save = |picks| SaveIntake {
        revision: review.revision,
        picks,
    };
    assert!(work.change_library(save(vec![pick(9, None)])).is_err());
    assert_eq!(read(&work, Default::default()).total, 0);
    // Neither does a review that was cancelled, or a file whose reading was.
    work.cancel.cancel();
    let again = ReadIntake {
        target: None,
        paths: vec![],
        text: "Invented sedges".into(),
    };
    assert_eq!(work.change_library(again).err().unwrap().code, ErrorCode::Cancelled);
    let stopped = intake::reread(&dir.path().join("invented.pdf"), &work).unwrap_err();
    assert_eq!(stopped.code, ErrorCode::Cancelled);
    work.cancel = Default::default();
    work.change_library(save(vec![pick(0, None)])).unwrap();
    assert_eq!(read(&work, Default::default()).total, 1);
}

/// What left with its source does not count as saved, and keeps its key.
#[test]
fn intake_adds_what_only_a_source_left_behind_has() {
    let dir = tempfile::tempdir().unwrap();
    let (w, source, tide) = edited_source(dir.path());
    let open = |source: Option<&LibrarySetting>| {
        std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
        let engine = window(dir.path()).engine;
        engine
            .open_chosen(&w.settings, source, None, LibraryView::App, &Default::default())
            .unwrap();
    };
    open(None);
    let review = pasted(&w, SOURCE);
    assert!(review.rows[0].state == IntakeState::Selected, "{}", json!(review.rows));
    w.change_library(ticked(&review)).unwrap();
    let page = read(&w, Default::default());
    assert_eq!(page.rows.len(), 1);
    assert_ne!(page.rows[0].item, tide);
    let added = stored(dir.path(), &page.rows[0].item);
    assert!(added.citation_key().unwrap().is_some_and(|key| key != "tide"));
    // Both are in the Library when the source comes back.
    open(Some(&source));
    assert_eq!(read(&w, Default::default()).rows.len(), 2);
}

/// A merge hands the PDF over, so the review and the save must agree on it.
#[test]
fn intake_completes_a_merged_reference() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let mut local = LocalLibrary::open_in(dir.path()).unwrap();
    let fields = serde_json::from_value(json!({"type":"book","title":"s2.0-main"})).unwrap();
    drop(local.add(fields, None, Some(b"%PDF-1.4\ninvented")).unwrap());
    save(&w, draft(None, &[("title", "River")]));
    let page = read(&w, Default::default());
    let kept = page.rows.iter().position(|row| row.title == "River").unwrap();
    w.change_library(Merge {
        keep: page.selection[kept].clone(),
        retire: page.selection[1 - kept].clone(),
    })
    .unwrap();
    let more = pasted(&w, "@book{river,title={River},publisher={Reed}}");
    assert!(
        more.rows[0].choices[0].choice == IntakeChoice::Fill,
        "{}",
        json!(more.rows)
    );
    w.change_library(ticked(&more)).unwrap();
    assert_eq!(stored(dir.path(), &page.rows[kept].item).csl["publisher"], "Reed");
}

#[test]
fn a_key_that_ibis_makes_up_is_never_one_a_document_may_already_cite() {
    let dir = tempfile::tempdir().unwrap();
    let w = window(dir.path());
    let open = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        let source = LibrarySetting::Bibtex(path);
        std::fs::write(&w.settings, json!({"library":source}).to_string()).unwrap();
        let engine = window(dir.path()).engine;
        engine
            .open_chosen(&w.settings, Some(&source), None, LibraryView::App, &Default::default())
            .unwrap();
        read(&w, Default::default())
            .rows
            .into_iter()
            .map(|row| row.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        open(
            "first.bib",
            "@book{ash2024tides,title={Tides},author={Ash, Mo},year={2024}}"
        ),
        ["ash2024tides"]
    );
    // RIS has no keys, so Ibis gives one. The first file's reference is away.
    let ris = "TY  - BOOK\nTI  - Tides Again\nAU  - Ash, Mo\nPY  - 2024\nER  - \n";
    assert_eq!(open("second.ris", ris), ["ash2024tidesa"]);
}

#[test]
fn two_papers_never_complete_one_reference() {
    let dir = tempfile::tempdir().unwrap();
    let work = window(dir.path());
    let atlas = json!({"type":"article-journal","title":"Invented tides","author":[{"family":"Reed","given":"Ana"}],
        "issued":{"date-parts":[[2026]]}});
    let held = seed(dir.path(), atlas);
    let entry = |key: &str| {
        format!("@article{{{key},title={{Invented tides}},author={{Reed, Ana}},year={{2026}},doi={{10.5555/{key}}}}}\n")
    };
    let shown = pasted(&work, &(entry("first") + &entry("second")));
    let choices = |row: &IntakeRow| row.choices.iter().map(|option| option.choice).collect::<Vec<_>>();
    let offered: Vec<_> = shown.rows.iter().map(choices).collect();
    use IntakeChoice::*;
    assert_eq!(
        json!(offered),
        json!([[Fill, Both], [Fill, Both]]),
        "{}",
        json!(shown.rows)
    );
    assert!(shown.rows.iter().all(|row| row.state == IntakeState::Available));

    let save = |revision, first, second| {
        let picks = vec![pick(0, Some(first)), pick(1, Some(second))];
        work.change_library(SaveIntake { revision, picks }).unwrap()
    };
    // Both for one reference: nothing is saved, and the review says why.
    let HomeResult::Intake { review } = save(shown.revision, Fill, Fill) else {
        panic!("saved");
    };
    assert!(review.message.unwrap().contains("different works"));
    assert_eq!(field(&stored(dir.path(), &held), "DOI"), "");
    save(review.revision, Fill, Both);
    let dois: Vec<_> = read(&work, Default::default())
        .rows
        .iter()
        .map(|row| field(&stored(dir.path(), &row.item), "DOI").to_owned())
        .collect();
    assert_eq!(field(&stored(dir.path(), &held), "DOI"), "10.5555/first");
    assert!(dois.contains(&"10.5555/second".to_owned()), "{dois:?}");
}

/// A .bib whose entries were added to Ibis before it is chosen as the library.
struct Chosen {
    dir: tempfile::TempDir,
    w: Work,
}
const LAMP: &str = "@book{lamp,title={Lamp},author={Reed, Ada},year=2020}";
impl Chosen {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let w = window(dir.path());
        Self { dir, w }
    }
    fn imported(text: &str) -> Self {
        let it = Self::new();
        let open = it.offered(text);
        it.w.change_library(ticked(&open)).unwrap();
        it
    }
    fn file(&self, text: &str) -> PathBuf {
        let path = self.dir.path().join("refs.bib");
        std::fs::write(&path, text).unwrap();
        path
    }
    fn offered(&self, text: &str) -> IntakeReview {
        let read = ReadIntake {
            target: None,
            paths: vec![self.file(text).display().to_string()],
            text: String::new(),
        };
        review(&self.w, read)
    }
    fn open(&self, source: Option<&LibrarySetting>, view: LibraryView) -> std::sync::Arc<Snapshot> {
        std::fs::write(&self.w.settings, json!({"library":source}).to_string()).unwrap();
        let engine = window(self.dir.path()).engine;
        engine
            .open_chosen(&self.w.settings, source, None, view, &Default::default())
            .unwrap();
        engine.snapshot().unwrap()
    }
    /// Choose the file, now saying `text`. What is listed, and what each key
    /// finds: the same in the app, a document and a command, before and after.
    fn choose(&self, text: &str, keys: &[&str]) -> String {
        let source = LibrarySetting::Bibtex(self.file(text));
        let cited = |view| {
            let now = self.open(Some(&source), view);
            let found = keys.iter().map(|key| {
                let record = now.unique_key_owner(key).and_then(|id| now.get(id)?.object.as_record());
                let said = record.map_or("nothing".into(), |r| {
                    format!("{} {}", field(r, "title"), field(r, "volume"))
                });
                format!("{key}: {}", said.trim())
            });
            found.collect::<Vec<_>>().join(", ")
        };
        let before = [cited(LibraryView::Document), cited(LibraryView::Command)];
        let app = cited(LibraryView::App);
        for one in before
            .into_iter()
            .chain([cited(LibraryView::Document), cited(LibraryView::Command)])
        {
            assert_eq!(one, app);
        }
        format!("{} | {app}", self.listed())
    }
    fn listed(&self) -> String {
        let mut rows: Vec<_> = read(&self.w, Default::default())
            .rows
            .into_iter()
            .map(|r| r.title)
            .collect();
        rows.sort();
        rows.join(", ")
    }
    fn item(&self, title: &str) -> HomeLibraryItem {
        let page = read(&self.w, Default::default());
        let id = &page.rows.iter().find(|row| row.title == title).unwrap().item;
        page.selection.iter().find(|item| item.item == *id).unwrap().clone()
    }
    fn correct(&self, title: &str, field: &str, value: &str) {
        let mut draft = typed(&form(&self.w, Some(self.item(title).item), None));
        set(&mut draft, field, value);
        save(&self.w, draft);
    }
}

#[test]
fn a_file_imported_and_then_chosen_lists_each_work_once() {
    let text = format!("{LAMP}\n@book{{tide,title={{Tide}},doi={{10.5555/tide}}}}");
    let it = Chosen::imported(&text);
    let lamp = it.item("Lamp").item;
    let once = "Lamp, Tide | lamp: Lamp, tide: Tide";
    assert_eq!(it.choose(&text, &["lamp", "tide"]), once);
    assert_eq!(it.item("Lamp").item, lamp);
    // It says which file it comes from, and that file is read.
    let page = read(&it.w, Default::default());
    assert_eq!(page.sources.len(), 1);
    assert!(page.sources[0].problem.is_none());
    assert!(page.rows.iter().all(|row| row.sources.len() == 1));
    // The file adds nothing a second time, and its works stay without it.
    assert!(
        it.offered(&text)
            .rows
            .iter()
            .all(|row| row.state != IntakeState::Selected)
    );
    it.open(None, LibraryView::App);
    assert_eq!(it.listed(), "Lamp, Tide");
    assert_eq!(it.choose(&text, &["lamp", "tide"]), once);
    assert_eq!(it.item("Lamp").item, lamp);
}

/// The entry has the reference's key but is not all the same: both stay, no
/// word of either changes, and the key finds the file's.
#[test]
fn a_chosen_file_never_joins_what_differs() {
    let handbook = "doi={10.5555/handbook}";
    for (what, one, other) in [
        (
            "volumes",
            "@book{atlas,title={Atlas},volume=1}",
            "@book{atlas,title={Atlas},volume=2}",
        ),
        (
            "parts",
            "@book{atlas,title={Atlas}}",
            "@book{atlas,title={Atlas Part II}}",
        ),
        (
            "a book and its chapter",
            "@inbook{atlas,title={Atlas},chapter=1,publisher={Reed}}",
            "@inbook{atlas,title={Atlas},chapter=2,publisher={Reed}}",
        ),
        (
            "two chapters with one DOI",
            &format!("@incollection{{atlas,title={{Tides}},booktitle={{Atlas}},pages={{1--9}},{handbook}}}"),
            &format!("@incollection{{atlas,title={{Lamps}},booktitle={{Atlas}},pages={{10--19}},{handbook}}}"),
        ),
        (
            "a book and a chapter with its DOI",
            &format!("@book{{atlas,title={{Atlas}},{handbook}}}"),
            &format!("@incollection{{atlas,title={{Atlas}},booktitle={{Atlas}},pages={{1--9}},{handbook}}}"),
        ),
        (
            "arXiv numbers",
            "@misc{atlas,title={Note},eprint={2401.00001},eprinttype={arxiv}}",
            "@misc{atlas,title={Note},eprint={2401.00002},eprinttype={arxiv}}",
        ),
        (
            "chapters of two books the file lacks",
            "@incollection{atlas,title={Introduction},crossref={coast}}",
            "@incollection{atlas,title={Introduction},crossref={hills}}",
        ),
        (
            "a field Ibis does not use",
            "@misc{atlas,title={Note},customa={one}}",
            "@misc{atlas,title={Note},customa={two}}",
        ),
    ] {
        for (one, other) in [(one, other), (other, one)] {
            let it = Chosen::imported(one);
            let mine = read(&it.w, Default::default()).rows.remove(0).item;
            let before = stored(it.dir.path(), &mine);
            it.choose(other, &["atlas"]);
            let source = LibrarySetting::Bibtex(it.file(other));
            let now = it.open(Some(&source), LibraryView::App);
            assert_eq!(read(&it.w, Default::default()).rows.len(), 2, "{what}");
            assert_eq!(stored(it.dir.path(), &mine).csl, before.csl, "{what}");
            let theirs = now.unique_key_owner("atlas").unwrap();
            assert_ne!(*theirs, mine, "{what}");
            // Without the file, the key is the person's again.
            let alone = it.open(None, LibraryView::App);
            assert_eq!(alone.unique_key_owner("atlas"), Some(&mine), "{what}");
            assert_eq!(stored(it.dir.path(), &mine), before, "{what}");
        }
    }
}

/// Also when a reference with the chapter's DOI was typed in Ibis.
#[test]
fn a_chosen_chapter_is_not_the_book_a_person_typed() {
    let it = Chosen::new();
    save(&it.w, draft(None, &[("title", "Atlas"), ("DOI", "10.5555/handbook")]));
    let chapter = "@incollection{tides,title={Tides},booktitle={Atlas},doi={10.5555/handbook}}";
    assert_eq!(it.choose(chapter, &["tides"]), "Atlas, Tides | tides: Tides");
}

#[test]
fn a_file_chosen_later_never_changes_what_the_person_added() {
    let changed = LAMP.replace("year=2020", "year=2020,volume=3");
    // Whether the entry changed before the file was chosen or after.
    for joined in [false, true] {
        let it = Chosen::imported(LAMP);
        let mine = it.item("Lamp").item;
        if joined {
            assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp | lamp: Lamp");
        }
        let before = stored(it.dir.path(), &mine);
        assert_eq!(it.choose(&changed, &["lamp"]), "Lamp, Lamp | lamp: Lamp 3");
        assert_eq!(stored(it.dir.path(), &mine).csl, before.csl);
        // Only the file's own says that it comes from the file.
        let from = read(&it.w, Default::default()).rows.into_iter();
        let from: Vec<_> = from.filter(|row| !row.sources.is_empty()).collect();
        assert!(from.len() == 1 && from[0].item != mine);
        // The file's own follows the file from here on.
        assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp, Lamp | lamp: Lamp");
        assert_eq!(stored(it.dir.path(), &mine).csl, before.csl);
    }
}

/// A correction made before the file was chosen makes them two. One made
/// after it stays, and the file does not come back beside it.
#[test]
fn a_reference_corrected_in_ibis_is_no_copy_of_its_entry() {
    let it = Chosen::imported(LAMP);
    it.correct("Lamp", "publisher", "Harbour");
    assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp, Lamp | lamp: Lamp");

    let it = Chosen::imported(LAMP);
    it.choose(LAMP, &["lamp"]);
    it.correct("Lamp", "publisher", "Harbour");
    assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp | lamp: Lamp");
    assert_eq!(
        field(&stored(it.dir.path(), &it.item("Lamp").item), "publisher"),
        "Harbour"
    );
}

#[test]
fn a_key_chosen_in_ibis_is_never_replaced_by_the_files() {
    let key = |it: &Chosen| {
        let record = stored(it.dir.path(), &it.item("Lamp").item);
        record.citation_key().unwrap().unwrap().to_owned()
    };
    for joined in [false, true] {
        let it = Chosen::imported(LAMP);
        if joined {
            it.choose(LAMP, &["lamp"]);
        }
        it.correct("Lamp", "citation-key", "mine");
        for _ in 0..2 {
            assert_eq!(it.choose(LAMP, &["mine", "lamp"]), "Lamp | mine: Lamp, lamp: Lamp");
            assert_eq!(key(&it), "mine");
        }
        let renamed = LAMP.replace("{lamp", "{reed2020");
        assert_eq!(
            it.choose(&renamed, &["mine", "reed2020"]),
            "Lamp | mine: Lamp, reed2020: Lamp"
        );
        assert_eq!(key(&it), "mine");
    }
    // Pasted under one key, and in the file under another.
    let it = Chosen::new();
    it.w.change_library(ticked(&pasted(&it.w, LAMP))).unwrap();
    let renamed = LAMP.replace("{lamp", "{reed2020");
    assert_eq!(
        it.choose(&renamed, &["reed2020", "lamp"]),
        "Lamp | reed2020: Lamp, lamp: Lamp"
    );
    assert_eq!(key(&it), "lamp");
}

/// Also one typed in Ibis that a file has under the same DOI.
#[test]
fn a_key_typed_in_ibis_stays_when_a_file_has_the_paper() {
    let it = Chosen::new();
    let typed = [("citation-key", "mine"), ("title", "Tide"), ("DOI", "10.5555/tide")];
    save(&it.w, draft(None, &typed));
    let text = "@article{smith2020,title={Tide},doi={10.5555/tide}}";
    assert_eq!(
        it.choose(text, &["mine", "smith2020"]),
        "Tide | mine: Tide, smith2020: Tide"
    );
    let record = stored(it.dir.path(), &it.item("Tide").item);
    assert_eq!(record.citation_key(), Ok(Some("mine")));
}

/// What Check Library says about keys that mean another work now.
fn warned(it: &Chosen) -> String {
    let local = LocalLibrary::connect(it.dir.path()).unwrap();
    let found = merge::reused_keys(&local.db, &local.id).unwrap();
    let said = |r: &merge::ReusedKey| format!("{} {} {}", r.key, field(&r.now, "title"), field(&r.before, "title"));
    found.iter().map(said).collect::<Vec<_>>().join(", ")
}

/// The person's *Lamp* has the key that the file gives *Reef*, which got
/// another one in Ibis. A document written with the file means *Reef*.
#[test]
fn a_files_key_finds_its_entry_whatever_ibis_calls_it() {
    let it = Chosen::new();
    it.w.change_library(ticked(&pasted(&it.w, "@book{k,title={Lamp}}")))
        .unwrap();
    let reef = "@book{k,title={Reef}}";
    it.w.change_library(ticked(&it.offered(reef))).unwrap();
    it.correct("Reef", "citation-key", "reefmine");
    for _ in 0..2 {
        assert_eq!(
            it.choose(reef, &["k", "reefmine"]),
            "Lamp, Reef | k: Reef, reefmine: Reef"
        );
    }
    // Check Library says that the key meant another work.
    assert_eq!(warned(&it), "k Reef Lamp");
    // Once the entry leaves the file, the key is the person's again.
    let other = "@book{moss,title={Moss}}";
    assert_eq!(
        it.choose(other, &["k", "reefmine"]),
        "Lamp, Moss, Reef | k: Lamp, reefmine: Reef"
    );
    assert_eq!(warned(&it), "");
    // Two volumes under one key are two works as well.
    let it = Chosen::imported("@book{atlas,title={Atlas},volume=1}");
    it.choose("@book{atlas,title={Atlas},volume=2}", &["atlas"]);
    assert_eq!(warned(&it), "atlas Atlas Atlas");
}

/// Also in a backup put back, and in a library from before Ibis kept what an
/// imported entry said: what is not known is not taken for the same.
#[test]
fn a_file_never_changes_an_imported_work_that_ibis_knows_too_little_about() {
    let marsh = "@book{k,title={Marsh Birds},year=2020}";
    let forest = "@book{k,title={Forest Mammals},year=2025}";
    let doi = "@book{k,title={Marsh Birds},volume=1,doi={10.5555/marsh}}";
    let [volume, corrected] = ["volume=2", "volume=1,publisher={Reed}"].map(|field| doi.replace("volume=1", field));
    fn forgotten(it: Chosen) -> Chosen {
        let local = LocalLibrary::open_in(it.dir.path()).unwrap();
        assert_eq!(local.db.execute("DELETE FROM imported", []).unwrap(), 1);
        it
    }
    fn restored(it: Chosen) -> Chosen {
        let backup = LocalLibrary::open_in(it.dir.path())
            .unwrap()
            .backup(std::io::Cursor::new(vec![]));
        let it = Chosen::new();
        let mut local = LocalLibrary::open_in(it.dir.path()).unwrap();
        local.restore(backup.unwrap()).unwrap();
        it
    }
    for joined in [true, false] {
        for (before, after, both) in [
            (marsh, forest, "Forest Mammals, Marsh Birds | k: Forest Mammals"),
            (doi, volume.as_str(), "Marsh Birds, Marsh Birds | k: Marsh Birds 2"),
        ] {
            for lost in [forgotten as fn(Chosen) -> Chosen, restored, |it| {
                forgotten(restored(it))
            }] {
                let it = Chosen::imported(before);
                if joined {
                    it.choose(before, &["k"]);
                }
                let mine = it.item("Marsh Birds").item;
                let it = lost(it);
                let was = stored(it.dir.path(), &mine);
                assert_eq!(it.choose(after, &["k"]), both);
                assert_eq!(stored(it.dir.path(), &mine).csl, was.csl);
            }
        }
        // One DOI and nothing against it is one work. The file still adds
        // nothing to what the person has.
        let it = Chosen::imported(doi);
        if joined {
            it.choose(doi, &["k"]);
        }
        let it = forgotten(it);
        let was = stored(it.dir.path(), &it.item("Marsh Birds").item);
        for _ in 0..2 {
            assert_eq!(it.choose(&corrected, &["k"]), "Marsh Birds | k: Marsh Birds 1");
            assert_eq!(stored(it.dir.path(), &was.id).csl, was.csl);
        }
    }
}

/// The file has the merged *Reef* under a key that is *Lamp*'s in Ibis. The key
/// finds what *Reef* was merged into, also when the file can't be read.
#[test]
fn a_files_key_finds_what_its_entry_was_merged_into() {
    let it = Chosen::imported("@book{k,title={Lamp}}\n@book{r,title={Reef}}\n@book{s,title={The Reef}}");
    let (keep, retire) = (it.item("The Reef"), it.item("Reef"));
    it.w.change_library(Merge { keep, retire }).unwrap();
    let reef = "@book{k,title={Reef}}";
    let found = "Lamp, The Reef | k: The Reef, r: The Reef, s: The Reef";
    for _ in 0..2 {
        assert_eq!(it.choose(reef, &["k", "r", "s"]), found);
    }
    assert_eq!(warned(&it), "k The Reef Lamp");
    let source = LibrarySetting::Bibtex(it.file(reef));
    std::fs::remove_file(it.dir.path().join("refs.bib")).unwrap();
    let id = it.item("The Reef").item;
    let engine = window(it.dir.path()).engine;
    let _ = engine.open_chosen(
        &it.w.settings,
        Some(&source),
        None,
        LibraryView::App,
        &Default::default(),
    );
    assert_eq!(engine.snapshot().unwrap().unique_key_owner("k"), Some(&id));
    // Without the file, the key is Lamp's again.
    let alone = it.open(None, LibraryView::App);
    assert_eq!(alone.unique_key_owner("k"), Some(&it.item("Lamp").item));
}

/// The link to a merged entry ends once the entry under its key says anything
/// else, whether the works came from the file or were imported first.
#[test]
fn a_merged_entry_that_changes_stands_for_itself() {
    let shore = "@book{s,title={The Reef},doi={https://doi.org/10.5555/reef}}";
    let file = |entries: &str| format!("{entries}\n{shore}");
    let start = file("@book{r,title={Reef}}");
    let renamed = file("@book{k,title={Reef}}");
    let took = file("@book{k,title={Reef}}\n@book{r,title={Moss}}");
    for imported in [false, true] {
        for (text, keys, found) in [
            // Its new key goes to another paper, and it is gone.
            (
                file("@book{k,title={Moss}}"),
                ["k", "s"],
                "Moss, The Reef | k: Moss, s: The Reef",
            ),
            // It keeps its new key, and its old one goes to another paper.
            (took.clone(), ["k", "r"], "Moss, The Reef | k: The Reef, r: Moss"),
            // It is corrected, or was all along another paper.
            (
                file("@book{k,title={Reef Fish}}"),
                ["k", "s"],
                "Reef Fish, The Reef | k: Reef Fish, s: The Reef",
            ),
        ] {
            let it = if imported {
                Chosen::imported(&start)
            } else {
                Chosen::new()
            };
            it.choose(&start, &["r", "s"]);
            let (keep, retire) = (it.item("The Reef"), it.item("Reef"));
            it.w.change_library(Merge { keep, retire }).unwrap();
            let both = "The Reef | r: The Reef, s: The Reef";
            assert_eq!(it.choose(&start, &["r", "s"]), both);
            let both = "The Reef | k: The Reef, s: The Reef";
            assert_eq!(it.choose(&renamed, &["k", "s"]), both);
            for _ in 0..2 {
                assert_eq!(it.choose(&text, &keys), found, "{imported}");
            }
        }
    }
}

/// Check Library corrects an entry only from the reference it is linked to: here
/// the merged one had the key that the file gives to another paper now.
#[test]
fn a_check_corrects_only_the_entry_a_reference_came_from() {
    let reef = "@book{k,title={Reef},doi={https://doi.org/10.5555/reef}}";
    let fixed = |it: &Chosen, text: &str| {
        it.choose(text, &[]);
        let source = LibrarySetting::Bibtex(it.file(text));
        let work = window(it.dir.path());
        work.engine
            .open_chosen(
                &it.w.settings,
                Some(&source),
                None,
                LibraryView::App,
                &Default::default(),
            )
            .unwrap();
        work.check_library(Some(&it.dir.path().join("refs.bib"))).unwrap();
        let fixes: Vec<_> = work
            .targets
            .borrow()
            .iter()
            .flat_map(|target| match target {
                Target::Correct { set, .. } => set
                    .iter()
                    .map(|entry| format!("{} {:?}", entry.key, entry.doi))
                    .collect(),
                _ => vec![],
            })
            .collect();
        fixes.join(", ")
    };
    for imported in [false, true] {
        let start = format!("{reef}\n@book{{s,title={{Shoal}}}}");
        let it = if imported {
            Chosen::imported(&start)
        } else {
            Chosen::new()
        };
        assert_eq!(fixed(&it, &start), r#"k Some("10.5555/reef")"#);
        let (keep, retire) = (it.item("Reef"), it.item("Shoal"));
        it.w.change_library(Merge { keep, retire }).unwrap();
        assert_eq!(fixed(&it, &start), r#"k Some("10.5555/reef")"#);
        assert_eq!(fixed(&it, &start.replace("{k,", "{z,")), r#"z Some("10.5555/reef")"#);
        for moss in ["@book{k,title={Moss}}", "@book{k,title={Moss}}\n@book{s,title={Shoal}}"] {
            assert_eq!(fixed(&it, moss), "", "{imported}");
        }
    }
    // The person's own *Reef* has the key in Ibis, and the file's was merged
    // into it.
    let it = Chosen::imported(reef);
    let shoal = "@book{r,title={Shoal}}";
    it.choose(shoal, &["r"]);
    let (keep, retire) = (it.item("Reef"), it.item("Shoal"));
    it.w.change_library(Merge { keep, retire }).unwrap();
    let renamed = shoal.replace("{r,", "{k,");
    assert_eq!(it.choose(&renamed, &["k", "r"]), "Reef | k: Reef, r: Reef");
    assert_eq!(fixed(&it, &renamed), "");
    let lamp = "@book{k,title={Lamp},doi={10.5555/lamp}}";
    assert_eq!(it.choose(lamp, &["k", "r"]), "Lamp, Reef | k: Lamp, r: Reef");
    assert_eq!(fixed(&it, lamp), "");
    // Called something else in Ibis.
    let it = Chosen::imported(reef);
    it.correct("Reef", "citation-key", "mine");
    assert_eq!(fixed(&it, reef), r#"k Some("10.5555/reef")"#);
}

/// Two that say the same: neither is taken for the entry.
#[test]
fn an_entry_that_fits_two_references_is_neither() {
    let it = Chosen::imported(LAMP);
    let open = it.offered(LAMP);
    let both = SaveIntake {
        revision: open.revision,
        picks: vec![pick(0, Some(IntakeChoice::Both))],
    };
    it.w.change_library(both).unwrap();
    assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp, Lamp, Lamp | lamp: Lamp");
    // Nor is one reference taken for either of two entries.
    let it = Chosen::imported(LAMP);
    let two = format!(
        "{}\n{}",
        LAMP.replace("{lamp", "{north"),
        LAMP.replace("{lamp", "{south")
    );
    let mine = it.item("Lamp").item;
    it.choose(&two, &["north", "south"]);
    let now = it.open(Some(&LibrarySetting::Bibtex(it.file(&two))), LibraryView::App);
    assert_eq!(now.unique_key_owner("lamp"), Some(&mine));
    assert_eq!(it.listed(), "Lamp, Lamp, Lamp");
}

/// An import taken back, or a work deleted, does not hide the file's entry. A
/// work merged into another stays merged.
#[test]
fn a_chosen_file_shows_what_was_undone_and_keeps_what_was_merged() {
    let it = Chosen::imported(LAMP);
    take_back(&it.w);
    assert_eq!(it.listed(), "");
    assert_eq!(it.choose(LAMP, &["lamp"]), "Lamp | lamp: Lamp");

    let text = format!("{LAMP}\n@book{{shoal,title={{Shoal}},year=1999}}");
    let it = Chosen::imported(&text);
    let (keep, retire) = (it.item("Shoal"), it.item("Lamp"));
    it.w.change_library(Merge { keep, retire }).unwrap();
    assert_eq!(
        it.choose(&text, &["shoal", "lamp"]),
        "Shoal | shoal: Shoal, lamp: Shoal"
    );
}

/// A journal's editorials share a title, and most say nothing else that tells
/// them apart at a glance.
#[test]
fn thousands_with_one_title_are_joined_as_fast_as_any() {
    let text = |title: &str| -> String {
        let entry = |i| {
            let title = title.replace('#', &format!("{i}"));
            format!("@article{{e{i},title={{{title}}},journal={{Tides}},year=2020,volume={i}}}\n")
        };
        (0..5000).map(entry).collect()
    };
    let took = |title: &str| {
        let it = Chosen::new();
        let source = ibis_sources::load_file(&it.file(&text(title))).unwrap();
        let mut local = LocalLibrary::open_in(it.dir.path()).unwrap();
        let tx = local.db.transaction().unwrap();
        for row in source.snapshot.objects() {
            let mut record = row.object.as_record().unwrap().clone();
            let said = &source.entries[&record.id.key];
            record.csl = merge::Base::of(&record).into_csl();
            record.citation_keys[0].source = ibis_core::contract::CitationKeySource::Ibis;
            record.id = ItemRef {
                library: local.id.clone(),
                key: random_id().unwrap(),
            };
            merge::save(&tx, &LibraryObject::Record(record.clone())).unwrap();
            let row = params![record.id.key, said.as_str()];
            tx.execute("INSERT INTO imported VALUES (?1, ?2)", row).unwrap();
        }
        tx.commit().unwrap();
        let start = std::time::Instant::now();
        let now = local.connected(&source).unwrap();
        assert_eq!(now.objects().len(), 5000);
        start.elapsed()
    };
    let (alike, apart) = (took("Editorial"), took("Editorial #"));
    assert!(
        alike < apart * 3 + std::time::Duration::from_secs(1),
        "{alike:?} {apart:?}"
    );
}

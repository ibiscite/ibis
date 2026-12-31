use super::*;
use ibis_core::contract::LibraryObject;
use ibis_core::contract::Snapshot;
use serde_json::json;
use std::sync::Mutex;

type Meanwhile = Box<dyn Fn(&str)>;

thread_local! {
    /// The key of the item that never came.
    static LOST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// What else happens while Zotero answers.
    static MEANWHILE: std::cell::RefCell<Option<Meanwhile>> = const { std::cell::RefCell::new(None) };
}

/// Items by key: the title, the version, and whether it is in the bin.
type Items = Arc<Mutex<Vec<(String, String, u64, bool)>>>;

/// A Zotero that keeps what it is sent and refuses the title `refused`.
/// Its first answer about a title with “Lost” or “Late” breaks off; the
/// late one was kept all the same.
fn zotero(refused: &'static str) -> (Items, Destination) {
    let items = Items::default();
    let kept = items.clone();
    let mut version = 3;
    let mut broke = HashSet::new();
    let route = zotero::tests::serve(move |line, sent| {
        MEANWHILE.with_borrow(|other| other.iter().for_each(|other| other(line)));
        let mut items = kept.lock().unwrap();
        let key = line.split("/items/").nth(1).map(|key| key[..8].to_owned());
        let at = key.and_then(|key| items.iter().position(|item| item.0 == key));
        if line.contains("itemTypeCreatorTypes") {
            return (200, version, json!([{"creatorType":"author"}]));
        }
        if line.contains("itemTypeFields") {
            return (200, version, json!([{"field":"title"}]));
        }
        if line.contains("/items/top?") {
            return (200, version, json!([]));
        }
        if line.starts_with("POST") && line.ends_with("/collections") {
            version += 1;
            return (200, version, json!({"successful":{"0":{"key":"ABCD2345"}}}));
        }
        if line.starts_with("POST") {
            let title = sent[0]["title"].as_str().unwrap();
            if title == refused {
                return (412, version, Value::Null);
            }
            let key = sent[0]["key"].as_str().unwrap();
            assert!(items.iter().all(|item| item.0 != key), "a key is one item");
            let breaks = (title.contains("Lost") || title.contains("Late")) && broke.insert(title.to_owned());
            if breaks && title.contains("Lost") {
                LOST.set(key.to_owned());
                return (500, version, Value::Null);
            }
            version += 1;
            items.push((key.to_owned(), title.to_owned(), version, false));
            if breaks {
                return (500, version, Value::Null);
            }
            return (200, version, json!({"successful":{"0":{"key":key}}}));
        }
        let Some(item) = at.map(|at| &mut items[at]) else {
            return if line.contains("/items/") {
                (404, version, Value::Null)
            } else if line.contains("format=versions") {
                (200, version, json!({}))
            } else {
                (200, version, json!([]))
            };
        };
        if line.contains("/children") {
            return (200, version, json!([]));
        }
        if line.starts_with("PATCH") {
            version += 1;
            item.3 = true;
            return (204, version, Value::Null);
        }
        (
            200,
            version,
            json!({"key":item.0,"version":item.2,"data":{"deleted":item.3}}),
        )
    });
    let destination = Destination::Zotero {
        library: LibraryId::new("invented").unwrap(),
        zotero: ibis_core::zotero::Library::User,
        route,
        name: "Zotero".into(),
    };
    (items, destination)
}

fn works(titles: &[&str]) -> Vec<NewWork> {
    let fields = |title: &&str| json!({"type":"book","title":title,"author":[{"family":"Vale"}]});
    titles
        .iter()
        .map(|title| NewWork {
            fields: fields(title).as_object().unwrap().clone(),
            key: None,
            apart: false,
            pdfs: vec![],
        })
        .collect()
}

fn there(items: &Items) -> Vec<String> {
    let items = items.lock().unwrap();
    items.iter().filter(|item| !item.3).map(|item| item.1.clone()).collect()
}

#[test]
fn zotero_keeps_what_it_took_before_a_refusal_and_undo_takes_back_only_that() {
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, destination) = zotero("Invented Bridge");
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let titles = ["Invented Atlas", "Invented Lake", "Invented Bridge", "Invented Moor"];
    let batch = engine
        .add_works(&settings, &destination, |_| Ok(works(&titles)), &cancel)
        .unwrap();
    assert_eq!(batch.added, 2);
    assert!(batch.stopped.is_some());
    assert_eq!(there(&items), ["Invented Atlas", "Invented Lake"]);

    // A new window needs only the record, even if the requests are gone.
    let store = Proposals::beside(&settings);
    for row in store.list().unwrap() {
        std::fs::remove_file(store.path(&row.id)).unwrap();
    }
    let engine = Engine::new().unwrap();
    // Someone corrects the first in Zotero: Undo leaves it for good.
    items.lock().unwrap()[0].2 += 40;
    engine.undo_named(&settings, batch.undo.as_ref(), &cancel).unwrap_err();
    assert_eq!(there(&items), ["Invented Atlas"]);
    assert!(undo::offer(&Proposals::beside(&settings), &batch.undo.unwrap()).is_none());
}

/// The question alone tells zotero.org nothing of the work it is about.
#[test]
fn zotero_org_hears_of_a_work_only_after_the_yes() {
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, mut destination) = zotero("");
    let Destination::Zotero { route, .. } = &mut destination else {
        unreachable!()
    };
    *route = zotero::Route::Web { account: 475 };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let lines = seen.clone();
    MEANWHILE.set(Some(Box::new(move |line| lines.lock().unwrap().push(line.to_owned()))));
    let engine = Engine::new().unwrap();
    let fields = json!({"type":"book","title":"Invented Atlas","DOI":"10.5555/atlas"});
    let ask = |shown: Option<Fingerprint>| {
        let request = ReferenceRequest::by_person(destination.clone(), fields.as_object().unwrap().clone());
        let review = Review::Confirm {
            shown,
            create: false,
            also: None,
        };
        engine
            .add(&settings, request, review, None, &Cancellation::default())
            .unwrap()
    };
    let AddOutcome::Preview(preview) = ask(None) else {
        panic!("a question first")
    };
    let asked = |what: &str| seen.lock().unwrap().iter().any(|line| line.contains(what));
    assert!(!asked("atlas") && !asked("POST"), "{:?}", seen.lock().unwrap());
    assert!(there(&items).is_empty());
    let done = ask(Some(preview.changes.confirm));
    assert!(matches!(done, AddOutcome::Added { .. }));
    assert!(asked("q=10.5555%2Fatlas"));
    assert_eq!(there(&items), ["Invented Atlas"]);
}

#[test]
fn files_change_and_nothing_is_called_broken_off_while_zotero_answers() {
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, destination) = zotero("");
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let store = Proposals::beside(&settings);
    let (seen, root) = (Arc::new(Mutex::new(Vec::new())), engine.zotero_root());
    let (lines, beside, path) = (seen.clone(), store.clone(), settings.clone());
    MEANWHILE.set(Some(Box::new(move |line| {
        // Another window changes a file, which settles what a stop left behind.
        let files = beside
            .lock()
            .unwrap_or_else(|_| panic!("files wait for Zotero at {line}"));
        files.recover(files.list().unwrap(), &path, &root).unwrap();
        assert!(files.alone_in_zotero().is_none(), "two at once in Zotero");
        lines.lock().unwrap().push(line.to_owned());
    })));
    let batch = engine
        .add_works(&settings, &destination, |_| Ok(works(&["Invented Atlas"])), &cancel)
        .unwrap();
    assert_eq!((batch.added, there(&items).len()), (1, 1));
    engine.undo_named(&settings, batch.undo.as_ref(), &cancel).unwrap();
    MEANWHILE.set(None);
    assert_eq!(there(&items), [""; 0]);
    let lines = seen.lock().unwrap();
    assert!(lines.iter().any(|line| line.starts_with("POST")) && lines.iter().any(|line| line.starts_with("PATCH")));
    assert!(store.lock().unwrap().alone_in_zotero().is_some());
}

#[test]
fn an_addition_that_broke_off_is_tried_again_under_its_key_and_never_made_twice() {
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, destination) = zotero("");
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let add = |title: &str, apart| {
        let mut works = works(&[title]);
        works[0].apart = apart;
        engine
            .add_works(&settings, &destination, |_| Ok(works), &cancel)
            .map_err(|error| error.kind())
    };
    for apart in [false, true] {
        let title = format!("Invented Lost {apart}");
        assert_eq!(add(&title, apart).err(), Some(WriteProblem::ZoteroWrite));
        assert!(!there(&items).contains(&title));
        let batch = add(&title, apart).unwrap();
        assert_eq!(items.lock().unwrap().last().unwrap().0, LOST.take());
        engine.undo_named(&settings, batch.undo.as_ref(), &cancel).unwrap();
        assert!(!there(&items).contains(&title));
    }

    // An app's request is not taken for what the person tried to add.
    assert_eq!(add("Invented Lost words", false).err(), Some(WriteProblem::ZoteroWrite));
    let store = Proposals::beside(&settings);
    let tried = store.list().unwrap().pop().unwrap();
    let mut asked = ReferenceRequest::by_person(destination.clone(), works(&["Invented Lost words"]).remove(0).fields);
    asked.source = Some(crate::write::Source {
        app: "codex".into(),
        name: "Codex".into(),
    });
    let refused = engine.submit_add(&settings, asked, &cancel).unwrap_err();
    assert_eq!(refused.kind(), WriteProblem::AlreadyInLibrary);
    assert_eq!(store.get(&tried.id).unwrap(), tried);

    // One that came all the same is there: Ibis says so and adds nothing,
    // whether or not someone changed it since.
    for (title, changed) in [("Invented Late too", 0), ("Invented Late", 40)] {
        assert_eq!(add(title, false).err(), Some(WriteProblem::ZoteroWrite));
        items.lock().unwrap().last_mut().unwrap().2 += changed;
        for _ in 0..2 {
            assert_eq!(add(title, false).err(), Some(WriteProblem::AlreadyInLibrary));
        }
    }
    assert_eq!(there(&items), ["Invented Late too", "Invented Late"]);
    items.lock().unwrap().retain(|item| item.1 == "Invented Late");

    // So does the next try for a separate copy, once.
    assert_eq!(add("Invented Late copy", true).err(), Some(WriteProblem::ZoteroWrite));
    assert_eq!(
        add("Invented Late copy", true).err(),
        Some(WriteProblem::AlreadyInLibrary)
    );
    items.lock().unwrap().retain(|item| item.1 == "Invented Late");
    // Someone who wants another copy gets it, and so does one who threw it away.
    add("Invented Late", true).unwrap();
    assert_eq!(there(&items).len(), 2);
    items.lock().unwrap().iter_mut().for_each(|item| item.3 = true);
    add("Invented Late", false).unwrap();
    assert_eq!(there(&items), ["Invented Late"]);
}

/// Zotero is only asked for a DOI, so a paper without one is found among what
/// this library shows. A doubt adds it: a second copy costs less than a lost work.
#[test]
fn a_paper_without_a_doi_that_zotero_has_is_not_added_again() {
    let dir = crate::test_support::scratch().unwrap();
    let held = json!({"id":"ABCD2345","type":"article-journal","title":"Tides of an Invented Coast",
        "author":[{"family":"Vale","given":"Mira"},{"family":"Fen","given":"Tavi"}],
        "issued":{"date-parts":[[2021]]},"container-title":"Invented Shores","volume":"4","page":"10-19"});
    let file = dir.path().join("invented.csljson");
    std::fs::write(&file, json!([held]).to_string()).unwrap();
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    engine.open_file_id(&file, &cancel).unwrap();
    // As Zotero keys it.
    let mut record = engine.snapshot().unwrap().objects()[0]
        .object
        .as_record()
        .unwrap()
        .clone();
    record.id.key = "ABCD2345".into();
    let id = record.id.clone();
    let snapshot = Snapshot::new(vec![LibraryObject::Record(record)]).unwrap();
    let engine = Engine::from_snapshot(Arc::new(snapshot));
    let (items, mut destination) = zotero("");
    if let Destination::Zotero { library, .. } = &mut destination {
        *library = id.library;
    }
    // Each with a journal of its own, so that nothing is known of the last try.
    let adds = |n: usize, change: &Value, deleted: bool| {
        *items.lock().unwrap() = vec![(id.key.clone(), "Tides".to_owned(), 7, deleted)];
        let mut fields = held.as_object().unwrap().clone();
        fields.remove("id");
        for (name, value) in change.as_object().unwrap() {
            fields.insert(name.clone(), value.clone());
        }
        let mut works = works(&["Tides"]);
        works[0].fields = fields;
        let home = dir.path().join(format!("{n}-{deleted}"));
        std::fs::create_dir(&home).unwrap();
        let settings = home.join("settings.json");
        let result = engine.add_works(&settings, &destination, |_| Ok(works), &cancel);
        let added = items.lock().unwrap().len() == 2;
        assert_eq!(added, result.is_ok(), "{:?}", result.err());
        added
    };
    let people = |given: [&str; 2]| json!([{"family":"Vale","given":given[0]},{"family":"Fen","given":given[1]}]);
    let same = [
        json!({}),
        json!({"title":"Tides of an invented coast.","author":people(["M.", "T."])}),
    ];
    let others = [
        json!({"title":"Tides of an Invented Coast: Part Two"}),
        json!({"issued":{"date-parts":[[2022]]}}),
        json!({"issued":null}),
        json!({"author":[{"family":"Vale","given":"Mira"}]}),
        json!({"author":people(["Mira", "Ana"])}),
        json!({"page":"20-29"}),
        json!({"page":null}),
        json!({"volume":"5"}),
        json!({"container-title":"Another Invented Journal"}),
        json!({"type":"paper-conference"}),
    ];
    for (n, change) in same.iter().chain(&others).enumerate() {
        assert_eq!(adds(n, change, false), n >= same.len(), "{change}");
    }
    // What was thrown away in Zotero since can come back.
    assert!(adds(0, &same[0], true));
}

#[test]
fn an_apps_request_that_broke_off_waits_again_and_keeps_its_key() {
    use ibis_core::contract::system_actions::AiAdditionDecision::Add;
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, destination) = zotero("");
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let store = Proposals::beside(&settings);
    drop(store.lock().unwrap());
    for (title, waits) in [("Invented Lost", true), ("Invented Late", false)] {
        let mut asked = ReferenceRequest::by_person(destination.clone(), works(&[title]).remove(0).fields);
        asked.source = Some(crate::write::Source {
            app: "codex".into(),
            name: "Codex".into(),
        });
        let id = engine.submit_add(&settings, asked, &cancel).unwrap().id;
        let shown: Value = serde_json::from_str(store.get(&id).unwrap().question.as_deref().unwrap()).unwrap();
        let add = || engine.review_ai_addition(&settings, Add { id: id.clone() }, &cancel);
        assert_eq!(add().unwrap_err().kind(), WriteProblem::ZoteroWrite);
        store
            .lock()
            .unwrap()
            .recover(store.list().unwrap(), &settings, &engine.zotero_root())
            .unwrap();
        let status = if waits {
            ReviewState::Pending
        } else {
            ReviewState::Applied
        };
        assert_eq!(store.get(&id).unwrap().status, status);
        assert_eq!(add().is_ok(), waits);
        assert_eq!(store.get(&id).unwrap().status, ReviewState::Applied);
        assert_eq!(items.lock().unwrap().iter().filter(|item| item.1 == title).count(), 1);
        assert_eq!(shown["key"], items.lock().unwrap().last().unwrap().0);
        if waits {
            assert_eq!(items.lock().unwrap().last().unwrap().0, LOST.take());
        }
    }
}

#[test]
fn a_whole_library_is_never_sent_to_zotero_one_by_one() {
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let (items, destination) = zotero("");
    let titles: Vec<String> = (0..=MAX_ZOTERO).map(|i| format!("Invented volume {i}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let refused = Engine::new().unwrap().add_works(
        &settings,
        &destination,
        |_| Ok(works(&titles)),
        &Cancellation::default(),
    );
    assert!(refused.is_err());
    assert_eq!(there(&items), [""; 0]);
}

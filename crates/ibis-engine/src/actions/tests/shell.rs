use super::*;
use ibis_core::contract::{ErrorReason, Fingerprint};
use std::time::Instant;

use crate::test_support::snapshot;

pub(super) fn cases(s: &mut Session<'_>, root: &Path, file: &str) {
    let language = Language::English;
    let overview = s.run(ShellMethod::HomeOverview, json!({"language":language}));
    assert!(overview["problem"].is_null(), "{overview}");
    let page = s
        .request::<shell_methods::HomeLibrary>(json!({
            "language":language,"revision":0,"values":[],"selected":[]
        }))
        .unwrap();
    assert!(page["rows"].as_array().unwrap().is_empty());
    assert_eq!(
        s.turn(
            ShellMethod::HomeLibrary,
            json!({
                "language":language,"revision":page["revision"],"command":"apply","values":[],"selected":[]
            })
        )
        .unwrap_err()
        .code,
        ErrorCode::BadInput
    );
    let values: Vec<_> = page["fields"].as_array().unwrap().iter().map(|f| &f["value"]).collect();
    let form = s.run(
        ShellMethod::HomeLibrary,
        json!({
            "language":language,"revision":page["revision"],"command":"new","values":values,"selected":[]
        }),
    );
    s.run(
        ShellMethod::HomeLibrary,
        json!({
            "language":language,"revision":form["revision"],"command":"save",
            "values":["Invented moonlight","Gale","2026","moonlight","",""],"selected":[]
        }),
    );
    let local = s.run(ShellMethod::Open, json!({"language":language}));
    assert_eq!(local["libraries"][0]["condition"], "ready");
    let hit = s.run(ShellMethod::Act, json!({"intent":"type","query":"moonlight"}));
    assert!(hit["highlight"].is_object(), "{hit}");
    preferences(s, root, file);
    let state = picker(s, file);
    delivery(s, file, &state["screen"]["preview"]);
    system_actions(s, &state["highlight"], file);
    home(s, root, file);
    preview_cases(s);
    offline_library(s, root, file);
}

fn preferences(s: &mut Session<'_>, root: &Path, file: &str) {
    use shell_methods::*;
    let key = Fingerprint::of_bytes(b"invented");
    let settings = s
        .request::<SettingsChange>(json!({"operation":"choose-file","file":file}))
        .unwrap();
    assert_eq!(settings["tray_library"]["file"], file);
    snapshot(
        &settings["tray_library"],
        json!({"summary":"invented.bib","actions":[
            {"command":"open","label":"Open \u{2068}invented.bib\u{2069}"},
            {"command":"reload","label":"Reload Library"},
            {"command":"choose","label":"Switch Library\u{2026}"}
        ]}),
    );
    for (key, value) in [
        ("appearance", json!("dark")),
        ("text_size", json!("larger")),
        ("paste", json!(false)),
    ] {
        s.run(
            ShellMethod::SettingsChange,
            json!({"operation":"set","key":key,"value":value}),
        );
    }
    let path = s.request::<SettingsFile>(json!({})).unwrap();
    assert_eq!(path["path"], json!(root.join("settings.json")));
    let search = s.request::<SettingsSearch>(json!({"query":"Reload Library"})).unwrap();
    assert_eq!(search["hits"][0], json!({"page":"libraries","row":"reload-library"}));
    let detail = s
        .request::<SettingsDetail>(json!({"target":{"kind":"library-sync"}}))
        .unwrap();
    snapshot(
        &detail["groups"][0]["rows"][0]["controls"][0],
        json!({"kind":"button","main":true,"action":{"kind":"pick-file","purpose":"sync-folder"}}),
    );
    let links = s.run(ShellMethod::SettingsDetail, json!({"target":{"kind":"about-links"}}));
    let rows = links["groups"][0]["rows"].as_array().unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        assert_eq!(row["controls"][0]["label"], row["label"]);
        assert_eq!(row["controls"][0]["action"]["kind"], "open-link");
        assert_eq!(row["controls"][0]["action"]["url"], row["id"]);
    }
    let ai = s.request::<SettingsAi>(json!({})).unwrap();
    assert!(!ai["apps"].as_array().unwrap().is_empty());
    let stale = s.request::<SettingsAiChange>(json!({"app":"invented","operation":"connect","revision":key}));
    assert_eq!(stale.unwrap_err().code, ErrorCode::BadInput);
    let updates = s.request::<Updates>(json!({"kind":"read"})).unwrap();
    assert_eq!(updates["state"], "never");
    let licence = s.request::<SettingsLicences>(json!({"operation":"project"})).unwrap();
    assert!(!licence["text"].as_str().unwrap().is_empty());
    let backup = json!({"file":root.join("backup.json")});
    let exported = s.request::<SettingsExport>(backup.clone()).unwrap();
    snapshot(&exported, json!({"message":"Settings exported."}));
    let imported = s.request::<SettingsImport>(backup).unwrap();
    snapshot(&imported, json!({"message":"Settings imported."}));
    let lookup = s.request::<WelcomeLookup>(json!({"doi":"10.1234/invented"}));
    assert_eq!(lookup.unwrap_err().reason, Some(ErrorReason::OnlineActionsOff));
}

fn picker(s: &mut Session<'_>, file: &str) -> Value {
    use shell_methods::*;
    let language = Language::English;
    let exercise = s.request::<PracticeOpen>(json!({"language":language})).unwrap();
    assert!(exercise["state"]["query"].as_str().unwrap().is_empty());
    let practice = s
        .request::<Practice>(json!({"action":"type","query":"shannon"}))
        .unwrap();
    assert_eq!(practice["preview"]["text"], "(Shannon, 1948) [Sample]");
    assert_eq!(
        s.run(ShellMethod::Practice, json!({"action":"complete"}))["completed"],
        practice["preview"]["text"]
    );

    let opened = s
        .request::<Open>(json!({"language":language,"app":"com.apple.TextEdit","file":file,
        "history_document":{"name":"Invented Draft.md","identity":"a".repeat(64)}}))
        .unwrap();
    snapshot(
        &opened,
        json!({"appearance":"dark","text_size":"larger","paste_enabled":false}),
    );
    let result = s
        .connection
        .complete_library(s.loaded.recv_timeout(Duration::from_secs(10)).unwrap())
        .unwrap();
    assert_eq!(result.revision, opened["revision"].as_u64().unwrap());
    assert_eq!(result.libraries[0].file.as_deref(), Some(file));
    let format = s.request::<Format>(json!({})).unwrap();
    assert_eq!(format["format_scope"], opened["format_scope"]);
    let changed = s
        .request::<ChangeFormat>(json!({"action":"remember","format":"apa","expected":format["format_scope"]}))
        .unwrap();
    assert_eq!(changed["format"], "apa");
    let state = s.run(ShellMethod::Act, json!({"intent":"type","query":"lantern"}));
    let revision = &state["revision"];
    let item = &state["highlight"];
    let preview = &state["screen"]["preview"];
    assert_eq!(preview["text"], "(Vale, 2026)");
    let menu = s
        .request::<FormatMenu>(json!({"revision":revision,"query":"apa","selection":"apa"}))
        .unwrap();
    assert_eq!(menu["preferred_selection"], "apa");
    let edition = s.run(
        ShellMethod::FormatMenu,
        json!({"revision":revision,"query":"chicago 17th author-date"}),
    );
    assert_eq!(edition["preferred_selection"], "chicago-author-date-17th-edition");
    assert_eq!(edition["groups"][0]["label"], "More");
    let empty = s.run(
        ShellMethod::FormatMenu,
        json!({"revision":revision,"query":"zzqxvnoformat"}),
    );
    snapshot(&empty, json!({"groups":[],"preferred_selection":null}));
    let sample = s
        .request::<FormatPreview>(json!({"revision":revision,"id":"apa"}))
        .unwrap();
    assert_eq!(sample["citation"]["text"], preview["text"]);
    let why = s.request::<WhyFormat>(json!({"revision":revision})).unwrap();
    assert_eq!(why["title"], "Why This Format?");
    let row = json!({"revision":revision,"item":item});
    let subscription = s.run(ShellMethod::ChangesSubscribe, json!({}));
    let pending = s.request::<Peek>(row.clone()).unwrap();
    assert_eq!(pending["pending"], true);
    let deadline = Instant::now() + Duration::from_secs(5);
    let peek = loop {
        if let Some(peek) = s.connection.drain_changes().into_iter().find_map(|change| {
            if let ibis_core::contract::events::Event::Peek {
                item: completed, peek, ..
            } = change.event
            {
                assert_eq!(json!(change.session), subscription["session"]);
                assert_eq!(&json!(change.revision), revision);
                assert_eq!(&json!(completed), item);
                return Some(json!(peek));
            }
            None
        }) {
            break peek;
        }
        assert!(Instant::now() < deadline, "Peek did not finish on its subscription");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(peek["citation"]["text"], preview["text"]);
    let drag = s.request::<Drag>(row).unwrap();
    let shelf = s.run(ShellMethod::Drag, json!({"revision":revision}));
    for payload in [drag, shelf] {
        snapshot(&payload, json!({"text":preview["text"],"html":null,"rtf":null}));
    }
    let forms = s
        .request::<Forms>(json!({"item":0,"ticket":preview["ticket"],"content_hash":preview["content_hash"]}))
        .unwrap();
    assert!(!forms["forms"].as_array().unwrap().is_empty());

    state
}

fn delivery(s: &mut Session<'_>, file: &str, preview: &Value) {
    use shell_methods::*;
    let language = Language::English;
    let deliver = s.case::<Deliver>();
    let request = json!({"ticket":preview["ticket"],"content_hash":preview["content_hash"],
        "intent":{"action":"copy"},"delivery":"0123456789abcdef0123456789abcdef"});
    let until = Instant::now() + deliver.deadline().duration();
    let outcome = s
        .connection
        .answer(deliver, &request, until, |grant| {
            assert_eq!(grant.text, preview["text"]);
            Ok(DeliveryAck::Written)
        })
        .unwrap();
    assert!(matches!(outcome, Turned::Delivered));

    let saved = s.request::<SettingsRead>(json!({"operation":"read"})).unwrap();
    let copies = saved["recent_copies"].as_array().unwrap();
    assert_eq!(
        copies
            .iter()
            .map(|c| c["action"]["bibliography"].as_bool().unwrap())
            .collect::<Vec<_>>(),
        [false, true]
    );
    let system = s.case::<SystemAction>();
    for copy in copies {
        let action = json!({"action":"recent","copy":copy["action"]});
        let answer = s.run(system, json!({"language":language,"file":file,"action":action}));
        let expected = if copy["action"]["bibliography"] == true {
            &preview["entry"]
        } else {
            preview
        };
        assert_eq!(answer["citation"]["text"], expected["text"]);
    }
}

fn system_actions(s: &mut Session<'_>, item: &Value, file: &str) {
    use shell_methods::*;
    let language = Language::English;
    let key = Fingerprint::of_bytes(b"unknown project");
    let undo = s
        .request::<ProjectUndo>(json!({"language":language,"project":"Missing","token":key}))
        .unwrap();
    assert_eq!(undo["undone"], false);
    let review = s
        .request::<SystemReferenceChange>(
            json!({"action":"review-ai-addition","decision":{"choice":"keep-all","ids":[]}}),
        )
        .unwrap();
    assert_eq!(review["completed"], true);
    let search = json!({"language":language,"action":{"action":"desktop-search","query":"lantern"}});
    let id = serde_json::from_value::<ibis_core::contract::ItemRef>(item.clone())
        .unwrap()
        .opaque_reference();
    let metas = json!({"language":language,"action":{"action":"desktop-references","ids":["stale",id]}});
    for request in [&search, &metas] {
        assert_eq!(s.run(ShellMethod::SystemAction, request.clone())["rows"], json!([]));
    }
    let grant = s
        .request::<SpotlightChange>(json!({"library":item["library"],"enabled":true}))
        .unwrap();
    assert_eq!(grant, json!({"enabled":true}));
    for request in [search, metas.clone()] {
        let reply = s.run(ShellMethod::SystemAction, request);
        assert_eq!(reply["rows"].as_array().unwrap().len(), 1);
        assert_eq!(reply["rows"][0]["id"], id);
    }
    s.run(
        ShellMethod::SpotlightChange,
        json!({"library":item["library"],"enabled":false}),
    );
    assert_eq!(s.run(ShellMethod::SystemAction, metas)["rows"], json!([]));
    let vaults = s
        .request::<Integration>(json!({"language":language,"action":{"action":"obsidian-status"}}))
        .unwrap();
    assert_eq!(vaults["vaults"], json!([]));
    // The unit-test executable cannot supply an ibis CLI maintenance plan.
    // A failed planner must not produce a confirmation or attempt a repair.
    let plan = s.request::<Maintenance>(json!({"action":"repair"}));
    assert_eq!(plan.unwrap_err().code, ErrorCode::Internal);
    let report = s.request::<Diagnostics>(json!({})).unwrap();
    assert_eq!(report["sources"].as_array().unwrap().len(), 1);
    assert!(!report["text"].as_str().unwrap().contains(file));
    let feedback = s.request::<Feedback>(json!({"kind":"idea"})).unwrap();
    assert!(feedback["url"].as_str().unwrap().contains("/issues/new"));
}

fn preview_cases(s: &mut Session<'_>) {
    use shell_methods::*;
    let open = s
        .request::<PreviewOpen>(json!({"target":{"kind":"key","key":"lantern"}}))
        .unwrap();
    assert_eq!(open["kind"], "started");
    s.run(ShellMethod::PreviewCancel, json!({"job":open["job"]}));
    // A cancelled view cannot serve even a well-formed request. Closing
    // again is safe if the shell and the worker finish at the same time.
    let page = json!({"doc":1,"page":1});
    let point = json!({"page":1,"x":0,"y":0});
    for reply in [
        s.request::<PreviewPage>(page.clone()),
        s.request::<PreviewOutline>(json!({"doc":1})),
        s.request::<PreviewText>(page.clone()),
        s.request::<PreviewFind>(json!({"doc":1,"query":"lantern","mode":"text"})),
        s.request::<PreviewSelect>(json!({"doc":1,"from":point,"to":point,"mode":"text"})),
        s.request::<PreviewAct>(json!({"doc":1,"action":"print"})),
        s.request::<PreviewPlace>(page),
    ] {
        assert_eq!(reply.unwrap_err().code, ErrorCode::NotFound);
    }
    assert_eq!(
        s.request::<PreviewClose>(json!({"doc":1})).unwrap(),
        json!({"kind":"empty"})
    );
}

fn job<'a>(s: &mut Session<'_>, file: impl Into<Option<&'a str>>, work: Value) -> Value {
    s.run(ShellMethod::ChangesSubscribe, json!({}));
    let mut reply = s.run(
        ShellMethod::HomeStart,
        json!({"language":Language::English,"library_file":file.into(),"work":work}),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while reply["running"] == true {
        assert!(Instant::now() < deadline, "{reply}");
        std::thread::sleep(Duration::from_millis(2));
        for change in s.connection.drain_changes() {
            if let ibis_core::contract::events::Event::Job { job } = change.event
                && json!(job.id) == reply["id"]
            {
                reply = json!(job);
            }
        }
    }
    assert!(!reply["result"].is_null(), "{reply}");
    reply["result"].take()
}

fn home(s: &mut Session<'_>, root: &Path, file: &str) {
    use shell_methods::*;
    let language = Language::English;
    let model = s.request::<HomeModel>(json!({"language":language})).unwrap();
    snapshot(
        &model,
        json!({"sections":[
            {"section":"library","title":"My Library"},
            {"section":"this-document","title":"This Document"},
            {"section":"cited","title":"Cited"},
            {"section":"added-by-ai","title":"Added by AI"}
        ]}),
    );
    snapshot(&model["words"], json!({"open_upload":"Open on service"}));
    let overview = json!({"language":language});
    let before = s.request::<HomeOverview>(overview.clone()).unwrap();
    assert_eq!(before["path"], file);
    snapshot(
        &before,
        json!({"name":"invented","references":"One reference","checked":"Not checked yet","problem":null}),
    );
    assert_eq!(
        before["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["label_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["home-check-library", "home-tidy-file", "home-rename-files"]
    );
    let item = &before["page"]["rows"][0]["item"];
    assert_eq!(before["page"]["rows"][0]["title"], "Invented Lantern");
    let mut query = json!({"text":"lantern","year":"2026","offset":0,"selected":item});
    let browse = |query: &Value| json!({"language":language,"browse":query});
    let page = &s.run(ShellMethod::HomeOverview, browse(&query))["page"];
    assert_eq!(page["query"]["selected"], *item);
    assert!(page["peek"].as_str().unwrap().contains("Lantern"));
    for (index, command) in ["copy-citation", "open-reference"].into_iter().enumerate() {
        assert_eq!(page["actions"][index]["target"], json!({"command":command,"item":item}));
    }
    query["year"] = json!("2024");
    let empty = &s.run(ShellMethod::HomeOverview, browse(&query))["page"];
    assert_eq!(empty["rows"], json!([]));
    assert!(empty["query"]["selected"].is_null() && empty["peek"].is_null());
    assert_eq!(empty["actions"], json!([]));
    s.case::<HomeStart>();
    let history = job(s, file, json!({"action":"cited"}));
    let opening = job(s, file, json!({"action":"cited-since-opening"}));
    assert_eq!(history["groups"], opening["groups"]);
    let group = &history["groups"][0];
    assert_eq!(group["app"], "com.apple.textedit");
    assert!(group["title"].as_str().unwrap().contains("Invented Draft.md"));
    assert_eq!(group["references"][0]["title"], "Invented Lantern");
    s.run(
        ShellMethod::SettingsChange,
        json!({"operation":"set","key":"recent_citations","value":false}),
    );
    for action in ["cited", "cited-since-opening"] {
        assert_eq!(job(s, file, json!({"action":action}))["groups"], json!([]));
    }
    job(s, file, json!({"action":"check-library"}));
    assert_eq!(
        s.run(ShellMethod::HomeOverview, overview.clone())["checked"],
        "Checked today"
    );
    document(s, root);
    std::fs::remove_file(file).unwrap();
    let gone = s.run(ShellMethod::HomeOverview, overview);
    assert_eq!(gone["actions"], json!([]));
    assert!(gone["references"].is_null() && gone["problem"].is_string());
}

fn document(s: &mut Session<'_>, root: &Path) {
    use crate::request::{BibRequest, CitedAs, ItemSelector};
    use crate::write::bibtools::BibResult;
    use ibis_core::contract::home::{HomeResult, HomeTarget, HomeWork};
    use serde_json::json;
    use std::fs;

    const LIBRARY: &str = "@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}, publisher={Fictional Press}, doi={not-a-doi}}\n";
    let library = root.join("test.bib");
    fs::write(&library, LIBRARY).unwrap();
    let refs = root.join("refs.bib").to_str().unwrap().to_owned();
    let existing = "@book{kept2020, title={Kept}, year={2020}}\n";
    fs::write(&refs, existing).unwrap();
    let path = root.join("draft.tex").to_str().unwrap().to_owned();
    let manuscript = "\\cite{vale2026lantern}, \\cite{kept2020}, \\cite{lantern2025}.\n\\bibliography{refs}\n";
    fs::write(&path, manuscript).unwrap();

    let mut run =
        |work| -> HomeResult { serde_json::from_value(job(s, library.to_str().unwrap(), json!(work))).unwrap() };
    let HomeResult::Report { report } = run(HomeWork::CheckDocument { path: path.clone() }) else {
        panic!("Expected a document report");
    };
    let action = report
        .findings
        .iter()
        .filter_map(|f| f.action.as_ref())
        .find(|a| matches!(a.target, HomeTarget::Add { .. }))
        .unwrap();
    let HomeTarget::Add { file, entries, .. } = &action.target else {
        unreachable!()
    };
    let [addition] = entries.as_slice() else {
        panic!("expected one addition")
    };
    let (label, key, item) = (&action.label, &addition.key, &addition.item);
    assert_eq!(crate::catalogue::unmarked(label), "Add to refs.bib");
    assert_eq!(file, &refs);
    assert_eq!(key, "vale2026lantern");
    assert!(item.key.ends_with("lantern2026"));
    assert!(report.batch.is_none());

    // A follow-up job can run while the document report remains visible.
    assert!(matches!(
        run(HomeWork::ReviewBibliography {
            items: vec![item.clone()],
            style: None,
        }),
        HomeResult::Bibliography { .. }
    ));

    let bib = s.case::<shell_methods::Bib>();
    let request = |apply| {
        json!(BibRequest::Add {
            revision: Some(action.revision),
            path: file.into(),
            entries: vec![CitedAs {
                key: key.clone(),
                item: ItemSelector::Id(item.clone()),
            }],
            apply,
        })
    };
    let mut stale = request(None);
    stale["revision"] = json!(action.revision + 1);
    assert_eq!(s.turn(bib, stale).unwrap_err().code, ErrorCode::BadInput);
    let mut add = |apply| serde_json::from_value(s.run(bib, request(apply))).unwrap();
    let BibResult::Preview(preview) = add(None) else {
        panic!("Expected an Add preview");
    };
    assert_eq!(
        preview.changes.presentation,
        ibis_core::contract::change::ChangePresentation::Inline
    );
    assert_eq!(preview.changes.entries[0].key, *key);
    assert_eq!(fs::read_to_string(&refs).unwrap(), existing);
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(&library).unwrap(), LIBRARY);

    // An edit in the source library cannot replace the reference in the preview.
    let edited_library = LIBRARY.replace("An Invented Lantern", "A Different Work");
    fs::write(&library, &edited_library).unwrap();
    assert!(matches!(add(Some(preview.changes.confirm)), BibResult::Applied(_)));
    let after = fs::read_to_string(&refs).unwrap();
    assert!(after.starts_with(existing), "{after}");
    assert!(after.contains("{vale2026lantern,"), "{after}");
    assert!(after.contains("An Invented Lantern"), "{after}");
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(&library).unwrap(), edited_library);
}

fn offline_library(s: &mut Session<'_>, root: &Path, configured: &str) {
    use ibis_core::contract::home::HomeLibraryQuery;
    use shell_methods::HomeBrowse;

    let method = s.case::<HomeBrowse>();
    let read = |s: &mut Session<'_>, query: &HomeLibraryQuery| {
        s.run(method, json!({"language":Language::English,"query":query}))
    };
    let change = |s: &mut Session<'_>, change| job(s, None, json!({"action":"library-change","change":change}));
    let added = change(
        s,
        json!({
            "action":"add","title":"Synthetic River Survey","author":"Vale, Ada","year":"2024",
            "notes":"First pass\nFollow up near the western bank."
        }),
    );
    let item = &added["item"];
    let mut query = HomeLibraryQuery {
        query: "river".into(),
        selected: Some(serde_json::from_value(item.clone()).unwrap()),
        ..Default::default()
    };
    let found = read(s, &query);
    assert_eq!(found["rows"].as_array().unwrap().len(), 1);
    snapshot(
        &found["selected"],
        json!({
            "item":item,"title":"Synthetic River Survey","year":"2024","notes":"First pass\nFollow up near the western bank."
        }),
    );
    let edited = change(
        s,
        json!({
            "action":"edit","item":item,"revision":found["selected"]["revision"],"title":"Synthetic River Survey",
            "author":"Ada Vale","year":"2024","notes":"Revised prose\nAn unchanged second line."
        }),
    );
    assert_eq!(edited["item"], *item);
    change(s, json!({"action":"create-collection","name":"Water Studies"}));
    let fresh = read(s, &query);
    let collection = fresh["collections"][0]["id"].clone();
    let revision = fresh["selected"]["revision"].clone();
    change(
        s,
        json!({"action":"add-to-collection","item":item,"revision":revision,"collection":collection}),
    );
    query.collection = Some(collection.as_str().unwrap().to_owned());
    assert_eq!(read(s, &query)["rows"][0]["item"], *item);
    let copied = job(s, None, json!({"action":"copy-citation","items":[item]}));
    assert!(!copied["text"].as_str().unwrap().is_empty());

    change(s, json!({"action":"trash","item":item,"revision":revision}));
    assert_eq!(read(s, &query)["rows"], json!([]));
    query.trash = true;
    let trash = read(s, &query);
    assert_eq!(trash["selected"]["item"], *item);
    assert_ne!(trash["selected"]["revision"], revision);
    change(
        s,
        json!({"action":"restore","item":item,"revision":trash["selected"]["revision"]}),
    );

    query.trash = false;
    query.collection = None;
    change(s, json!({"action":"save-search","name":"River surveys","query":query}));
    let saved = read(s, &query)["saved_searches"][0]["id"].as_str().unwrap().to_owned();
    let file = root.join("river-import.ris");
    std::fs::write(
        &file,
        "TY  - JOUR\nTI  - River Surveys at Night\nAU  - Ash, Al\nPY  - 2025\nER  - \n",
    )
    .unwrap();
    change(s, json!({"action":"import-files","paths":[file]}));
    let reopened = read(
        s,
        &HomeLibraryQuery {
            saved_search: Some(saved),
            selected: query.selected,
            ..Default::default()
        },
    );
    assert_eq!(reopened["rows"].as_array().unwrap().len(), 2);
    assert_eq!(reopened["query"]["query"], "river");
    assert_eq!(
        reopened["selected"]["notes"],
        "Revised prose\nAn unchanged second line."
    );

    let library = crate::library::store::LocalLibrary::open_in(root).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let item_ref = serde_json::from_value(item.clone()).unwrap();
    let record = snapshot.get(&item_ref).unwrap().object.as_record().unwrap();
    let key = record.citation_key().unwrap().unwrap();
    let manuscript = root.join("offline-river.md");
    std::fs::write(&manuscript, format!("An invented observation [@{key}, p. 4].\n")).unwrap();
    let opened = job(s, None, json!({"action":"open-document","path":manuscript}));
    assert_eq!(opened["report"]["citations"][0]["items"], json!([item]));

    // The same document check can use My Library and the configured source.
    std::fs::write(configured, "@book{harbor2026, title={Invented Harbor}, year={2026}}\n").unwrap();
    std::fs::write(
        &manuscript,
        format!("An invented observation [@{key}]. See also [@harbor2026].\n"),
    )
    .unwrap();
    let opened = job(s, None, json!({"action":"open-document","path":manuscript}));
    let citations = opened["report"]["citations"].as_array().unwrap();
    assert_eq!(citations.len(), 2);
    assert_eq!(citations[0]["items"], json!([item]));
    assert_eq!(citations[1]["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        citations[1]["items"][0]["library"], item["library"],
        "The file joins My Library"
    );

    let pdf = root.join("Invented tidal notes.pdf");
    std::fs::write(
        &pdf,
        include_bytes!("../../../../../fixtures/native-macos/tidal-notebook.pdf"),
    )
    .unwrap();
    let imported_pdf = change(s, json!({"action":"import-files","paths":[pdf]}));
    let owned = imported_pdf["item"].clone();
    let with_pdf = read(
        s,
        &HomeLibraryQuery {
            pdf: Some(ibis_core::contract::home::HomeLibraryPdf::With),
            selected: Some(serde_json::from_value(owned.clone()).unwrap()),
            ..Default::default()
        },
    );
    assert_eq!(with_pdf["selected"]["has_pdf"], true);
    let opened = job(s, None, json!({"action":"open-reference","item":owned}));
    assert!(opened["uri"].as_str().unwrap().starts_with("file:"));
    assert!(!opened["uri"].as_str().unwrap().contains("Invented%20tidal%20notes"));
}

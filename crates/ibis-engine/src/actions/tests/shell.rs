use super::*;
use ibis_core::contract::{ErrorReason, Fingerprint};
use std::time::Instant;

use crate::test_support::snapshot;

pub(super) fn cases(s: &mut Session<'_>, root: &Path, file: &str) {
    let language = Language::English;
    let overview = s.run(ShellMethod::HomeOverview, json!({"language":language}));
    assert!(overview["problem"].is_null(), "{overview}");
    preferences(s, root, file);
    let state = picker(s, file);
    delivery(s, file, &state["screen"]["preview"]);
    system_actions(s, &state["highlight"], file);
    home(s, root, file);
    preview_cases(s);
    library_page(s, root, file);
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
        json!({"summary":"invented","actions":[
            {"command":"open","label":"Open \u{2068}invented\u{2069}"},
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
    let links = s
        .request::<SettingsDetail>(json!({"target":{"kind":"about-links"}}))
        .unwrap();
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
    for (entry, notice) in [
        ("export-settings", "Settings exported."),
        ("import-settings", "Settings imported."),
    ] {
        let request = json!({"operation":"enter","entry":{"kind":entry},"text":root.join("backup.json")});
        assert_eq!(s.run(ShellMethod::SettingsChange, request)["notice"], notice);
    }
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
    assert_eq!(practice["preview"]["text"], "(Shannon, 1948)");
    let landed = s.run(ShellMethod::Practice, json!({"action":"complete"}));
    assert_eq!(landed["completed"], practice["preview"]["text"]);
    let sheet = s
        .request::<PracticePaper>(json!({"citations":[landed["cited"]],"output":"ieee"}))
        .unwrap();
    assert_eq!(sheet["citations"], json!(["[1]"]));
    s.run(
        ShellMethod::PracticePaper,
        json!({"citations":[landed["cited"]],"output":"apa"}),
    );
    s.run(ShellMethod::PracticeOpen, json!({"language":language}));
    s.run(ShellMethod::Practice, json!({"action":"type","query":"Turing 433"}));
    let paged = s.run(ShellMethod::Practice, json!({"action":"complete"}));
    let apa = s.run(
        ShellMethod::PracticePaper,
        json!({"citations":[landed["cited"], paged["cited"]],"output":"apa"}),
    );
    assert_eq!(apa["citations"], json!(["(Shannon, 1948)", "(Turing, 1950, p. 433)"]));
    assert_eq!(apa["references"].as_array().unwrap().len(), 2);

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
    s.run(ShellMethod::ChangesSubscribe, json!({}));
    let pending = s.request::<Peek>(row.clone()).unwrap();
    assert_eq!(pending["pending"], true);
    let deadline = Instant::now() + Duration::from_secs(5);
    let peek = loop {
        if let Some(peek) = s.connection.drain_changes().into_iter().find_map(|change| {
            if let ibis_core::contract::events::Event::Peek {
                revision: asked,
                item: completed,
                peek,
                ..
            } = change
            {
                assert_eq!(&json!(asked), revision);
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
        .request::<ProjectUndo>(json!({"language":language,"undo":key}))
        .unwrap();
    assert_eq!(undo["undone"], false);
    let decided = s
        .request::<ProjectDecide>(json!({"id":key,"decision":"dismiss"}))
        .unwrap();
    assert!(decided["query"].is_null());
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
    let find = json!({"language":language,"action":{"action":"search","query":"lantern"}});
    let refused = s.turn(ShellMethod::SystemAction, find.clone()).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    let allowed = s
        .request::<ShortcutsChange>(json!({"library":item["library"],"enabled":true}))
        .unwrap();
    assert_eq!(allowed, json!({"enabled":true}));
    let found = s.run(ShellMethod::SystemAction, find);
    assert_eq!(found["references"][0]["id"], id);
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
        s.request::<PreviewFind>(json!({"doc":1,"query":"lantern"})),
        s.request::<PreviewGoTo>(json!({"doc":1,"printed":"12"})),
        s.request::<PreviewSelect>(json!({"doc":1,"from":point,"to":point,"mode":"text"})),
        s.request::<PreviewAct>(json!({"doc":1,"action":"print"})),
        s.request::<PreviewPlace>(page),
        s.request::<PreviewHighlights>(json!({"doc":1})),
    ] {
        assert_eq!(reply.unwrap_err().code, ErrorCode::NotFound);
    }
    assert_eq!(
        s.request::<PreviewClose>(json!({"doc":1})).unwrap(),
        json!({"kind":"empty"})
    );
}

fn job<'a>(s: &mut Session<'_>, file: impl Into<Option<&'a str>>, work: Value) -> Value {
    let _ = s.turn(ShellMethod::ChangesSubscribe, json!({}));
    let mut reply = s.run(
        ShellMethod::HomeStart,
        json!({"language":Language::English,"library_file":file.into(),"work":work}),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while reply["running"] == true {
        assert!(Instant::now() < deadline, "{reply}");
        std::thread::sleep(Duration::from_millis(2));
        for change in s.connection.drain_changes() {
            if let ibis_core::contract::events::Event::Job { job } = change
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
            {"section":"library","title":"Library"},
            {"section":"this-document","title":"This Document"}
        ]}),
    );
    snapshot(&model["words"], json!({"open_sent":"Open on service"}));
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
        [
            "home-check-library",
            "home-merge",
            "home-tidy-file",
            "home-rename-files"
        ]
    );
    assert_eq!(
        before["actions"][1]["target"],
        json!({"command":"merge","extensions":["bib"]})
    );
    s.case::<HomeStart>();
    let save = s.case::<HomeSaveShare>();
    let copy = root.join("copy.bib");
    // Only a file the Share sheet has ready is saved, never one a caller names.
    let refused = s.run(
        save,
        json!({"language":language,"library_file":file,"path":file,"destination":copy.to_str().unwrap(),"replace":false}),
    );
    assert!(refused["problem"].is_string(), "{refused}");
    assert!(!copy.exists());
    let cited = |s: &mut Session<'_>, list: &str| {
        s.run(
            ShellMethod::HomeBrowse,
            json!({"language":language,"query":{"offset":0,"query":"","list":{"list":list}}}),
        )
    };
    for list in ["cited", "cited-since-opening"] {
        let view = cited(s, list);
        assert_eq!(view["rows"][0]["title"], "Invented Lantern");
        let place = view["lists"]
            .as_array()
            .unwrap()
            .iter()
            .find(|list| list["app"] == "com.apple.textedit")
            .unwrap();
        assert!(place["title"].as_str().unwrap().contains("Invented Draft.md"));
    }
    s.run(
        ShellMethod::SettingsChange,
        json!({"operation":"set","key":"recent_citations","value":false}),
    );
    for list in ["cited", "cited-since-opening"] {
        assert_eq!(cited(s, list)["rows"], json!([]));
    }
    job(s, file, json!({"action":"check-library"}));
    assert_eq!(
        s.run(ShellMethod::HomeOverview, overview.clone())["checked"],
        "Partly checked today",
        "without the network, the lookups are left out"
    );
    document(s, root);
    let library = std::fs::read(file).unwrap();
    std::fs::remove_file(file).unwrap();
    let gone = s.run(ShellMethod::HomeOverview, overview);
    assert_eq!(gone["actions"], json!([]));
    assert!(gone["references"].is_null() && gone["problem"].is_string());
    std::fs::write(file, library).unwrap();
}

fn document(s: &mut Session<'_>, root: &Path) {
    use ibis_core::contract::home::{
        HomeChange, HomeChangeResult, HomeLibraryChange, HomeOffer, HomeResult, HomeTarget, HomeWork,
    };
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
    let (label, offer) = report
        .findings
        .iter()
        .filter_map(|f| f.action.as_ref())
        .find_map(|action| match action.target {
            HomeTarget::Change { offer, .. } => Some((&action.label, offer)),
            _ => None,
        })
        .unwrap();
    assert_eq!(crate::catalogue::unmarked(label), "Add to refs.bib");
    assert!(report.batch.is_none());

    // A follow-up job can run while the document report remains visible.
    let intake = HomeLibraryChange::ReadIntake {
        paths: vec![],
        text: "@book{tide, title={Invented Tide}}".into(),
    };
    assert!(matches!(
        run(HomeWork::LibraryChange { change: intake }),
        HomeResult::Card { .. }
    ));

    let bib = s.case::<shell_methods::Bib>();
    let newer = HomeOffer {
        revision: offer.revision + 1,
        ..offer
    };
    let ask = |offer| json!(HomeChange::Offered { offer, apply: None });
    assert_eq!(s.turn(bib, ask(newer)).unwrap_err().code, ErrorCode::BadInput);
    let HomeChangeResult::Preview { changes, apply } = serde_json::from_value(s.run(bib, ask(offer))).unwrap() else {
        panic!("Expected an Add preview");
    };
    assert_eq!(
        changes.presentation,
        ibis_core::contract::change::ChangePresentation::Inline
    );
    assert_eq!(changes.entries[0].key, "vale2026lantern");
    assert_eq!(fs::read_to_string(&refs).unwrap(), existing);
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(&library).unwrap(), LIBRARY);

    // An edit in the source library cannot replace the reference in the preview.
    let edited_library = LIBRARY.replace("An Invented Lantern", "A Different Work");
    fs::write(&library, &edited_library).unwrap();
    assert!(matches!(
        serde_json::from_value(s.run(bib, json!(apply))).unwrap(),
        HomeChangeResult::Applied { .. }
    ));
    let after = fs::read_to_string(&refs).unwrap();
    assert!(after.starts_with(existing), "{after}");
    assert!(after.contains("{vale2026lantern,"), "{after}");
    assert!(after.contains("An Invented Lantern"), "{after}");
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    assert_eq!(std::fs::read_to_string(&library).unwrap(), edited_library);
}

fn library_page(s: &mut Session<'_>, root: &Path, configured: &str) {
    use ibis_core::contract::home::HomeLibraryQuery;
    use shell_methods::HomeBrowse;

    let method = s.case::<HomeBrowse>();
    let read = |s: &mut Session<'_>, query: &HomeLibraryQuery| {
        s.run(ShellMethod::HomeOverview, json!({"language":Language::English}));
        s.run(method, json!({"language":Language::English,"query":query}))
    };
    let change = |s: &mut Session<'_>, change| job(s, None, json!({"action":"library-change","change":change}));
    let record = s.case::<shell_methods::HomeRecord>();
    let form = s.run(record, json!({"language":Language::English}));
    let overview = s.run(ShellMethod::HomeOverview, json!({"language":Language::English}));
    let added = change(
        s,
        json!({"action":"save","library":overview["destination"],"draft":{
            "item_type":form["item_type"],"people":[{"role":"author","name":{"kind":"person","family":"Vale","given":"Ada"}}],
            "values":[{"id":"title","value":"Synthetic River Survey"},{"id":"issued","value":"2024"},
                {"id":"abstract","value":"First pass near the western bank."}]
        }}),
    );
    assert_eq!(added["items"].as_array().unwrap().len(), 1);
    let item = &added["items"][0];
    let query = HomeLibraryQuery {
        query: "river".into(),
        selected: Some(serde_json::from_value(item.clone()).unwrap()),
        ..Default::default()
    };
    let found = read(s, &query);
    assert_eq!(found["rows"].as_array().unwrap().len(), 1);
    let mut details = found["selected"]["details"].as_array().unwrap().iter();
    let said = details.find(|row| row["label"] == "Abstract").unwrap();
    assert_eq!(said["value"], "First pass near the western bank.");
    let copied = job(s, None, json!({"action":"copy-citation","items":[item]}));
    assert!(!copied["text"].as_str().unwrap().is_empty());

    let file = root.join("river-import.ris");
    std::fs::write(
        &file,
        "TY  - JOUR\nTI  - River Surveys at Night\nAU  - Ash, Al\nPY  - 2025\nER  - \n",
    )
    .unwrap();
    let proposal = change(s, json!({"action":"read-intake","paths":[file],"text":""}));
    let card = &proposal["card"];
    assert_eq!(card["rows"][0]["tick"]["on"], true);
    let press = json!({"act":"press","button":"main"});
    job(
        s,
        None,
        json!({"action":"card","revision":card["revision"],"act":press,"typed":[]}),
    );
    assert_eq!(read(s, &query)["rows"].as_array().unwrap().len(), 2);

    // Both are in the person's own file, and a document that cites them finds them.
    let saved = std::fs::read_to_string(configured).unwrap();
    assert!(saved.contains("River Surveys at Night"), "{saved}");
    let key = found["selected"]["key"].as_str().unwrap();
    assert!(saved.contains(&format!("{{{key},")), "{saved}");
    let manuscript = root.join("offline-river.md");
    std::fs::write(&manuscript, format!("An invented observation [@{key}, p. 4].\n")).unwrap();
    let opened = job(s, None, json!({"action":"open-document","path":manuscript}));
    assert_eq!(opened["report"]["citations"][0]["items"], json!([item]));
}

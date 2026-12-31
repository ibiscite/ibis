use super::*;
use ibis_core::contract::Fingerprint;
use std::time::Instant;

use crate::test_support::snapshot;

pub(super) fn cases(s: &mut Session<'_>, root: &Path, file: &str) {
    let language = Language::English;
    let overview = s.run(ShellMethod::HomeOverview, json!({"language":language}));
    assert!(overview["problem"].is_null(), "{overview}");
    preferences(s, root, file);
    let item = picker(s, file);
    system_actions(s, &item, file);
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
    assert_eq!(
        search["hits"][0],
        json!({"page":"libraries","row":"reload-library","title":"Reload Library","detail":null})
    );
    let search = s.run(ShellMethod::SettingsSearch, json!({"query":"crossref"}));
    let service = &search["hits"][0];
    assert_eq!(service["detail"], json!({"kind":"online-services","at":"crossref"}));
    let mut act = |input| {
        let request = json!({"operation":"act","input":input});
        s.run(ShellMethod::SettingsRead, request)["screen"].clone()
    };
    let online = act(json!({"act":"show","page":service["page"],"detail":service["detail"]}));
    let lines = online["body"].as_array().unwrap().iter();
    let mut lines = lines.flat_map(|section| section["rows"].as_array().unwrap());
    let landing = lines.find(|line| line["origin"] == service["row"]).unwrap();
    assert_eq!(landing["label"], "Crossref and DataCite");
    let links = act(json!({"act":"show","page":"about","detail":{"kind":"about-links"}}));
    let sections = links["body"].as_array().unwrap();
    let rows: Vec<_> = sections
        .iter()
        .flat_map(|section| section["rows"].as_array().unwrap())
        .collect();
    assert!(!rows.is_empty());
    let mut screen = links["number"].clone();
    for row in rows {
        let button = &row["parts"][0];
        assert_eq!(button["label"], row["label"]);
        let pressed = act(json!({"act":"press","screen":screen,"id":button["id"]}));
        assert_eq!(pressed["effect"]["kind"], "open-link");
        assert!(
            row["id"]
                .as_str()
                .unwrap()
                .ends_with(pressed["effect"]["url"].as_str().unwrap())
        );
        screen = act(json!({"act":"finished","screen":pressed["number"],"success":true}))["number"].clone();
    }
    let ai = s.request::<SettingsAi>(json!({})).unwrap();
    assert!(!ai["apps"].as_array().unwrap().is_empty());
    let stale = s.request::<SettingsAiChange>(json!({"app":"invented","operation":"connect","revision":key}));
    assert_eq!(stale.unwrap_err().code, ErrorCode::BadInput);
    let updates = s.request::<Updates>(json!({"kind":"read"})).unwrap();
    assert_eq!(updates["state"], "never");
    for (entry, notice) in [
        (json!({"kind":"export-settings","replace":false}), "Settings exported."),
        (json!({"kind":"import-settings"}), "Settings imported."),
    ] {
        let request = json!({"operation":"enter","entry":entry,"text":root.join("backup.json")});
        assert_eq!(s.run(ShellMethod::SettingsChange, request)["notice"], notice);
    }
}

fn picker(s: &mut Session<'_>, file: &str) -> Value {
    use shell_methods::*;
    let language = Language::English;
    s.case::<PracticePaper>();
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
    s.case::<SystemAction>();
    s.request::<SettingsRead>(json!({"operation":"read"})).unwrap();
    s.run(ShellMethod::ChangesSubscribe, json!({}));
    s.run(
        ShellMethod::Type,
        json!({"opening":result.revision,"number":1,"text":"lantern"}),
    );
    use ibis_core::contract::events::Event;
    use ibis_core::contract::picking::PickerTask;
    let until = Instant::now() + Duration::from_secs(5);
    let mut picked = None;
    loop {
        for event in s.connection.drain_changes() {
            match event {
                Event::Scene { scene } if picked.is_none() && scene.field.typed == 1 && scene.main.is_some() => {
                    let line = scene.citation.as_ref().unwrap();
                    picked = Some((json!(line.references[0].item), line.text.clone().unwrap()));
                    s.run(
                        ShellMethod::Press,
                        json!({
                            "opening":scene.opening,"scene":scene.number,"what":{"touch":"button","id":"copy"}
                        }),
                    );
                }
                Event::Task { task } => {
                    let PickerTask::Deliver { delivery } = &task.task else {
                        panic!("expected delivery")
                    };
                    let (item, preview) = picked.unwrap();
                    assert_eq!(delivery.text, preview);
                    s.run(
                        ShellMethod::Done,
                        json!({
                            "id":task.id,"outcome":{"outcome":"delivered","effect":{"outcome":"copied"}}
                        }),
                    );
                    return item;
                }
                _ => {}
            }
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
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
        s.request::<PreviewFind>(json!({"doc":1,"question":1})),
        s.request::<PreviewGoTo>(json!({"doc":1,"printed":"12"})),
        s.request::<PreviewSelect>(json!({"doc":1,"from":point,"to":point,"mode":"text"})),
        s.request::<PreviewAct>(json!({"doc":1,"screen":0,"action":"print"})),
        s.request::<PreviewPlace>(json!({"doc":1,"input":{"kind":"show"}})),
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
    let file = file.into();
    let page = s.run(
        ShellMethod::HomeOverview,
        json!({"language":Language::English,"library_file":file}),
    );
    let mut reply = s.run(
        ShellMethod::HomeStart,
        json!({"language":Language::English,"library_file":file,"work":work,"basis":page["basis"]}),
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
    assert!(model.get("words").is_none() && model.get("share").is_none());
    let overview = json!({"language":language});
    let before = s.request::<HomeOverview>(overview.clone()).unwrap();
    assert_eq!(before["path"], file);
    let check = crate::abilities::find("check-library").is_some();
    let checked = if check { "Not checked yet" } else { "" };
    snapshot(
        &before,
        json!({"name":"invented","references":"One reference","checked":checked,"problem":null}),
    );
    assert_eq!(
        before["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["label_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        check
            .then_some("home-check-library")
            .into_iter()
            .chain(["home-merge", "home-tidy-file", "home-rename-files"])
            .collect::<Vec<_>>()
    );
    assert_eq!(
        before["actions"][usize::from(check)]["target"],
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
    if check {
        job(
            s,
            file,
            json!({"action":"offered","offer":before["actions"][0]["target"]["offer"]}),
        );
        assert_eq!(
            s.run(ShellMethod::HomeOverview, overview.clone())["checked"],
            "Partly checked today",
            "without the network, the lookups are left out"
        );
    }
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

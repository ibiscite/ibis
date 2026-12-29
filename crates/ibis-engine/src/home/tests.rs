use super::*;
use crate::request::BibRequest;
use crate::write::bibtools::BibResult;
use ibis_core::contract::events::Event;
use std::fs;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LIBRARY: &str = "@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}, publisher={Fictional Press}, doi={not-a-doi}}\n";

struct Fixture {
    _folder: tempfile::TempDir,
    settings: PathBuf,
    library: PathBuf,
    jobs: Session,
    changes: Arc<Subscription>,
    ready: mpsc::Receiver<()>,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = ibis_sources::plain_disk(&folder.path().canonicalize().unwrap());
        let settings = path.join("settings.json");
        let library = path.join("test.bib");
        fs::write(&settings, r#"{"online_actions":false}"#).unwrap();
        fs::write(&library, LIBRARY).unwrap();
        let (wake, ready) = mpsc::channel();
        let changes = crate::events::Feed::default()
            .subscribe(move || {
                let _ = wake.send(());
            })
            .unwrap();
        Self {
            changes: Arc::new(changes),
            ready,
            _folder: folder,
            settings,
            library,
            jobs: Session::default(),
        }
    }

    fn engine() -> Result<Engine, EngineError> {
        Ok(Engine::new()?.without_file_watches().with_documents_in_process())
    }

    fn run(&mut self, work: HomeWork) -> HomeJobState {
        self.run_from(Some(self.library.to_str().unwrap().into()), work)
    }

    /// Without a file named, the window reads the saved library.
    fn run_from(&mut self, library_file: Option<String>, work: HomeWork) -> HomeJobState {
        let job = self
            .jobs
            .start(
                HomeStartRequest {
                    language: Language::default(),
                    library_file,
                    work,
                },
                Self::engine,
                self.settings.clone(),
                self.changes.clone(),
            )
            .unwrap();
        self.wait_for(job.id, |state| !state.running)
    }

    fn wait_for(&self, id: u64, until: impl Fn(&HomeJobState) -> bool) -> HomeJobState {
        // A debug build formats 310 references in 5 seconds on a quiet computer and in
        // over 10 on a busy one. This limit only ends a job that never answers.
        let deadline = Instant::now() + Duration::from_mins(1);
        loop {
            self.ready
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("missing job event");
            for change in self.changes.drain() {
                if let Event::Job { job } = change
                    && job.id == id
                    && until(&job)
                {
                    return (*job).clone();
                }
            }
        }
    }

    fn rows(&mut self) -> HomeLibraryView {
        self.overview();
        self.jobs
            .browse
            .read(
                HomeBrowseRequest {
                    selection: None,
                    query: Default::default(),
                    select_all: None,
                    language: Language::English,
                },
                Beside {
                    settings: &self.settings,
                    opening: vec![],
                },
            )
            .unwrap()
    }
    fn overview(&mut self) -> HomeLibraryOverview {
        let request = HomeOverviewRequest {
            language: Language::default(),
            library_file: Some(self.library.to_str().unwrap().into()),
            again: false,
        };
        self.jobs
            .overview(request, Self::engine().unwrap(), self.settings.clone())
            .unwrap()
    }

    fn report(&mut self, work: HomeWork) -> HomeReport {
        let job = self.run(work);
        let Some(HomeResult::Report { report }) = job.result else {
            panic!("{}", job.status)
        };
        report
    }

    /// What the engine remembers under the action an app would send back.
    fn target(&self, action: &HomeAction) -> Target {
        self.jobs
            .state
            .recover_lock()
            .memory
            .find(offer(action))
            .expect("the action is not remembered")
            .1
            .clone()
    }

    fn path(&self, name: &str) -> String {
        self.library.with_file_name(name).to_str().unwrap().to_owned()
    }
}

fn offer(action: &HomeAction) -> HomeOffer {
    match action.target {
        HomeTarget::Run { offer, .. } | HomeTarget::Change { offer, .. } => offer,
        _ => panic!("{} is not an offer", action.label),
    }
}

/// The first finding's action that names something to do.
fn fix(report: &HomeReport) -> &HomeAction {
    report
        .findings
        .iter()
        .filter_map(|finding| finding.action.as_ref())
        .find(|action| matches!(action.target, HomeTarget::Run { .. } | HomeTarget::Change { .. }))
        .expect("no fix is offered")
}

#[test]
fn the_window_runs_every_ability_and_never_on_another_library() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    let mut fixture = Fixture::new();
    for ability in crate::abilities::ALL.iter().filter(|ability| ability.takes.is_empty()) {
        let work = || HomeWork::Ability {
            id: ability.id.into(),
            items: vec![],
        };
        if ability.reads == crate::abilities::Reads::LocalZotero {
            assert!(fixture.run(work()).result.is_none(), "{} read a .bib", ability.id);
        }
        let settings = fixture.settings.with_file_name("zotero.json");
        fs::write(&settings, r#"{"library":{"zotero":"user"}}"#).unwrap();
        let request = HomeStartRequest {
            language: Language::English,
            library_file: None,
            work: work(),
        };
        let engine = || Engine::with_zotero_port(server.port);
        let job = fixture
            .jobs
            .start(request, engine, settings, fixture.changes.clone())
            .unwrap();
        let done = fixture.wait_for(job.id, |state| !state.running);
        let Some(HomeResult::Rows { rows }) = done.result else {
            panic!("{}: {}", ability.id, done.status);
        };
        assert_eq!(rows.title, ability.offer(Words(Language::English)).title);
    }
    let unknown = HomeWork::Ability {
        id: "gone".into(),
        items: vec![],
    };
    assert!(fixture.run(unknown).result.is_none());
}

/// Whichever ability brings references into a project, from the window's card to its Undo.
#[test]
fn a_change_waits_on_a_card_for_the_project_and_the_yes_and_can_be_undone() {
    use crate::abilities::{ALL, Takes};
    let takes = [Takes::Project, Takes::Works];
    let Some(ability) = ALL.iter().find(|ability| ability.takes == takes) else {
        return;
    };
    let mut fixture = Fixture::new();
    let words = |fixture: &Fixture| {
        let saved = settings::load(&fixture.settings);
        super::ability::for_works(Words(Language::English), saved.cites().unwrap(), false)
    };
    assert!(words(&fixture).is_empty(), "offered with no project to change");
    let files = ["essay.bib", "thesis.bib"].map(|name| fixture.path(name));
    for file in &files {
        fs::write(file, "% Invented\n").unwrap();
    }
    let project = |name: &str, file: &str, takes: bool| serde_json::json!({"name":name, "format":"pandoc", "bibliography":file, "append_to_bibliography":takes});
    let writings = [
        project("Essay", &files[0], true),
        project("Notes", &files[0], false),
        project("Thesis", &files[1], true),
    ];
    let saved = serde_json::json!({"schema_version":2, "online_actions":false, "writings":writings});
    fs::write(&fixture.settings, saved.to_string()).unwrap();
    assert_eq!(words(&fixture)[0].id, ability.id);

    let item = fixture.rows().rows[0].item.clone();
    let mut reopened = Fixture::new();
    reopened.settings = fixture.settings.clone();
    reopened.library = fixture.library.clone();
    let mut run = |work| {
        let settings = fixture.settings.clone();
        let engine = move || Ok(Fixture::engine()?.with_online_settings(settings));
        let request = HomeStartRequest {
            language: Language::English,
            library_file: Some(fixture.library.to_str().unwrap().into()),
            work,
        };
        let settings = fixture.settings.clone();
        let job = fixture
            .jobs
            .start(request, engine, settings, fixture.changes.clone())
            .unwrap();
        let done = fixture.wait_for(job.id, |state| !state.running);
        done.result.ok_or(done.status)
    };
    let card = |result| match result {
        Ok(HomeResult::Card { card }) => *card,
        Ok(_) => panic!("no card"),
        Err(status) => panic!("{status}"),
    };
    let first = card(run(HomeWork::Ability {
        id: ability.id.into(),
        items: vec![item],
    }));
    let ticked = |card: &HomeCard| -> Vec<(String, bool)> {
        let rows = card.rows.iter();
        rows.filter_map(|row| Some((row.title.clone()?, row.tick?.on)))
            .collect()
    };
    assert_eq!(ticked(&first), [("Essay".into(), true), ("Thesis".into(), false)]);
    let answer = |card: &HomeCard, act| HomeWork::Card {
        revision: card.revision,
        act,
        typed: vec![],
    };
    let second = card(run(answer(&first, CardAct::Tick { row: "1".into() })));
    assert_eq!(ticked(&second), [("Essay".into(), false), ("Thesis".into(), true)]);
    let shown = second.rows.last().unwrap();
    assert_eq!(shown.heading.as_deref(), Some("thesis.bib"));
    assert!(shown.details[0].contains("lantern2026"), "{:?}", shown.details);
    for file in &files {
        assert_eq!(fs::read_to_string(file).unwrap(), "% Invented\n");
    }
    let press = || CardAct::Press {
        button: CardRole::Main,
        file: None,
    };
    let Ok(HomeResult::LibraryChanged { undo: Some(undo), .. }) = run(answer(&second, press())) else {
        panic!("no change with an Undo");
    };
    assert!(fs::read_to_string(&files[1]).unwrap().contains(&shown.details[0]));
    assert_eq!(fs::read_to_string(&files[0]).unwrap(), "% Invented\n");
    assert!(run(answer(&second, press())).is_err(), "one yes made two changes");
    // The Library refresh and a new window both get Undo from the browse reply.
    assert_eq!(reopened.rows().undo, Some(undo.clone()));
    let mut other = Fixture::new();
    other.settings = reopened.settings.clone();
    assert!(other.rows().undo.is_none(), "another library with the same works");
    let change = HomeLibraryChange::Undo { change: undo.change };
    assert!(
        other
            .run(HomeWork::LibraryChange { change: change.clone() })
            .result
            .is_none()
    );
    let mut disabled = saved.clone();
    disabled["writings"][2]["append_to_bibliography"] = false.into();
    fs::write(&reopened.settings, disabled.to_string()).unwrap();
    assert!(reopened.rows().undo.is_none());
    assert!(run(HomeWork::LibraryChange { change: change.clone() }).is_err());
    fs::write(&reopened.settings, saved.to_string()).unwrap();
    assert!(run(HomeWork::LibraryChange { change }).is_ok());
    assert!(reopened.rows().undo.is_none());
    assert_eq!(fs::read_to_string(&files[1]).unwrap(), "% Invented\n");
}

#[test]
fn library_undo_does_not_pick_up_a_project_addition_from_the_command_line() {
    let mut fixture = Fixture::new();
    let project = fixture.path("draft.bib");
    fs::write(&project, "% Invented\n").unwrap();
    let saved = serde_json::json!({
        "schema_version": 2, "online_actions": false,
        "writings": [{"name":"Thesis","format":"pandoc","bibliography":project}]
    });
    fs::write(&fixture.settings, saved.to_string()).unwrap();
    let engine = Fixture::engine()
        .unwrap()
        .with_online_settings(fixture.settings.clone());
    let cancel = Cancellation::default();
    engine.open_file(&fixture.library, &cancel).unwrap();
    let add = |yes| {
        let request = AbilityRequest {
            project: Some("Thesis".into()),
            items: vec![ItemSelector::Key("lantern2026".into())],
            yes,
            ..AbilityRequest::of("add-to-project")
        };
        let AbilityAnswer::Change(change) = engine.ability(&request, Language::English, &cancel).unwrap().value else {
            panic!("no proposal");
        };
        change
    };
    let made = add(add(None).yes).made.unwrap();
    assert!(fixture.rows().undo.is_none());
    let change = HomeLibraryChange::Undo { change: made };
    assert!(fixture.run(HomeWork::LibraryChange { change }).result.is_none());
    assert!(fs::read_to_string(project).unwrap().contains("lantern2026"));
}

#[test]
fn cancelled_and_superseded_workers_cannot_publish_a_late_document() {
    let mut fixture = Fixture::new();
    let session = &mut fixture.jobs;
    // Hold a check at its first progress notification. Finish it explicitly
    // after each transition, independent of the OS scheduler.
    let changes = fixture.changes.clone();
    let pending = |id| Job::new(id, Words(Language::default()), changes.clone(), true, false);
    let document = |name: &str| HomeDocument {
        path: name.into(),
        name: name.into(),
        actions: Vec::new(),
    };
    let late = |worker: &Progress| {
        worker.phase(|job| job.opened_document = Some(document("stale.md")));
        assert!(changes.drain().is_empty(), "an invalidated worker published progress");
        worker.finish(
            Ok(HomeResult::Document {
                document: document("stale.md"),
            }),
            |_, _| {},
        );
    };
    session.next = 1;
    session.state.recover_lock().last = Some(pending(1));
    let worker = Progress {
        id: 1,
        session: Arc::downgrade(&session.state),
    };
    worker.phase(|job| job.opened_document = Some(document("first.md")));
    session.cancel(1).unwrap();
    changes.drain();
    late(&worker);
    let Some(Event::Job { job }) = changes.drain().pop_back() else {
        panic!()
    };
    assert!(!job.running && job.result.is_none());
    assert_eq!(job.opened_document.as_ref().unwrap().path, "first.md");
    assert_eq!(job.status, "Canceled.");

    session.next = 2;
    let old = pending(2);
    let token = old.cancel.clone();
    session.state.recover_lock().last = Some(old);
    let worker = Progress {
        id: 2,
        session: Arc::downgrade(&session.state),
    };
    let path = fixture.path("second.md");
    let job = fixture.run(HomeWork::ChooseDocument { path: path.clone() });
    assert!(token.is_cancelled());
    assert!(fixture.jobs.cancel(2).is_err());
    late(&worker);
    assert!(changes.drain().is_empty());
    assert!(matches!(&job.result, Some(HomeResult::Document { document }) if document.path == path));
}

#[test]
fn unreadable_office_file_never_offers_finish() {
    let mut fixture = Fixture::new();
    let path = fixture.path("unreadable.docx");
    fs::write(&path, "broken").unwrap();
    let job = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    assert!(job.result.is_none());
    assert_eq!(job.opened_document.unwrap().path, path);
    let destination = fixture.path("copy.docx");
    let denied = fixture.run(HomeWork::FinishDocument {
        replace: false,
        path,
        destination: destination.clone(),
        style: None,
    });
    assert_eq!(denied.status, Words(Language::default()).get("home-report-changed"));
    assert!(!Path::new(&destination).exists());
}

#[test]
fn opening_keeps_the_selection_when_the_local_check_fails() {
    let mut fixture = Fixture::new();
    let path = fixture.path("invented.md");
    fs::write(&path, "Read [@lantern2026].\n").unwrap();
    fs::remove_file(&fixture.library).unwrap();

    let failed = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    assert_eq!(failed.opened_document.unwrap().path, path);
    assert!(failed.result.is_none());
    assert_eq!(
        failed.status,
        fixture.run(HomeWork::CheckDocumentLocal { path: path.clone() }).status
    );

    let chosen = fixture.run(HomeWork::ChooseDocument { path });
    assert!(matches!(chosen.result, Some(HomeResult::Document { .. })));
    assert!(chosen.opened_document.is_none());

    let rejected = fixture.run(HomeWork::OpenDocument {
        path: fixture.path("invented.pdf"),
    });
    assert_eq!(
        rejected.status,
        Words(Language::default()).get("home-unsupported-document")
    );
    assert!(rejected.opened_document.is_none() && rejected.result.is_none());
}

#[test]
fn source_comments_open_locally_with_no_script_launch_or_edit() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    fs::write(fixture.path("model.json"), r#"[{"citation-key":"lantern2026"}]"#).unwrap();
    for (name, code, prefix) in [
        ("model.PY", "label = \"NCT1234567 https://example.org/ [@string]\"", "#"),
        (
            "model.rs",
            "const LABEL: &str = \"NCT1234567 https://example.org/ [@string]\";",
            "//",
        ),
    ] {
        let path = fixture.path(name);
        let text = format!("{code}\n{prefix} [@lantern2026, p. 9]\n{prefix} [@unknown]\n");
        fs::write(&path, &text).unwrap();
        let opened = fixture.run(HomeWork::OpenDocument { path: path.clone() });
        let document = opened.opened_document.unwrap();
        assert!(
            !document
                .actions
                .iter()
                .any(|action| matches!(action.target, HomeTarget::OpenDocument { .. }))
        );
        let Some(HomeResult::Report { report }) = opened.result else {
            panic!("{}", opened.status)
        };
        assert!(
            !report
                .actions
                .iter()
                .any(|action| action.label_id == "home-compare-set")
        );
        assert_eq!(report.citations.len(), 2);
        assert_eq!(report.citations[0].works, ["An Invented Lantern"]);
        let [finding] = report.findings.as_slice() else {
            panic!("{}", report.message)
        };
        assert_eq!(finding.place.unwrap().line, 3);
        assert!(matches!(
            finding.action.as_ref().map(|action| &action.target),
            Some(HomeTarget::Reveal { .. })
        ));
        let tools = report.tools.unwrap();
        assert!(tools.pack.is_none() && tools.finish.is_none() && tools.exports.is_empty());
        let checked = fixture.report(HomeWork::CheckDocument { path: path.clone() });
        assert_eq!(checked.findings.len(), 1);
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
}

#[test]
fn reviewer_reply_offers_only_a_local_copy_of_a_unique_revision() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.txt");
    let reply = fixture.path("response.md");
    let draft = "We found six lanterns by the river.\n";
    let response = "Line 1: “We found four lanterns by the river.”\n“Unrelated words.”";
    fs::write(&path, draft).unwrap();
    fs::write(&reply, response).unwrap();
    fs::remove_file(&fixture.library).unwrap();
    let opened = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    let document = opened.opened_document.unwrap();
    assert!(document.actions.iter().any(|action| matches!(
        &action.target, HomeTarget::CompareReply { path: selected, extensions }
            if selected == &path && extensions.iter().any(|ext| ext == "md")
    )));
    let report = fixture.report(HomeWork::CompareReply {
        path: path.clone(),
        reply: reply.clone(),
    });
    assert!(report.tools.is_none() && report.saved.is_none());
    assert!(matches!(
        &report.findings[0].action.as_ref().unwrap().target,
        HomeTarget::CopyReply { text, .. } if text == "“We found six lanterns by the river.” (Line 1)"
    ));
    assert!(report.findings[1].action.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), draft);
    assert_eq!(fs::read_to_string(reply).unwrap(), response);
}

/// Adding a reference and undoing that check the document again, and must not
/// send its links and cases when the person had only opened it.
#[test]
fn checking_again_goes_online_only_after_a_check_that_did() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    let path = fixture.path("invented.qmd");
    fs::write(&path, "Read [@lantern2026].\n").unwrap();
    let other = fixture.path("other.qmd");
    fs::write(&other, "Read [@lantern2026].\n").unwrap();
    let mut offline = |work: HomeWork| {
        let local = Words(Language::default()).get("home-local-first");
        fixture.report(work).note.is_some_and(|note| note.contains(&local))
    };
    let again = |path: &String| HomeWork::RecheckDocument { path: path.clone() };
    assert!(offline(again(&path)));
    assert!(offline(HomeWork::OpenDocument { path: path.clone() }));
    assert!(offline(again(&path)));
    assert!(!offline(HomeWork::CheckDocument { path: path.clone() }));
    assert!(!offline(again(&path)) && !offline(again(&path)));
    assert!(offline(again(&other)));
    assert!(offline(HomeWork::OpenDocument { path: path.clone() }));
    assert!(offline(again(&path)));
}

#[test]
fn opening_checks_offline_even_when_online_actions_are_enabled() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    let path = fixture.path("invented.qmd");
    fs::write(&path, "Read [@lantern2026].\n").unwrap();

    let opened = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    let document = opened.opened_document.unwrap();
    assert_eq!(document.path, path);
    assert_eq!(
        document
            .actions
            .iter()
            .map(|action| action.label_id.as_str())
            .collect::<Vec<_>>(),
        [
            "home-check-document",
            "home-open-document",
            "home-reveal-file",
            "reply-compare"
        ]
    );
    assert!(matches!(&document.actions[1].target, HomeTarget::OpenDocument {path:p} if p == &path));
    assert!(matches!(&document.actions[2].target, HomeTarget::Reveal {path:p} if p == &path));
    let Some(HomeResult::Report { report }) = opened.result else {
        panic!("{}", opened.status)
    };
    assert!(
        report
            .note
            .unwrap()
            .contains(&Words(Language::default()).get("home-local-first"))
    );
    assert_eq!(report.citations[0].works, ["An Invented Lantern"]);
}

#[test]
fn share_reviews_the_actual_files_from_each_origin_and_keeps_earlier_handoffs() {
    crate::resting::wake();
    let model = model(HomeReadRequest {
        language: Language::default(),
    });
    assert!(
        model
            .sections
            .iter()
            .map(|row| row.section)
            .eq([HomeSection::Library, HomeSection::ThisDocument,])
    );
    let defaults = as_pack();
    let mut fixture = Fixture::new();
    let path = fixture.path("Field notes.qmd");
    fs::write(&path, "Read [@lantern2026].\n").unwrap();
    fs::write(
        &fixture.library,
        LIBRARY.replace("doi={not-a-doi}", "file={:local.pdf:PDF;:offline.pdf:PDF}"),
    )
    .unwrap();
    fs::write(fixture.path("local.pdf"), b"%PDF-1.7\ninvented").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let item = report.citations[0].items[0].clone();
    crate::picker::Drafts::beside(&fixture.settings)
        .save(
            settings::load(&fixture.settings)
                .cites()
                .unwrap()
                .portable
                .library
                .as_ref(),
            &crate::picker::PickerDraft {
                items: vec![crate::picker::KeptItem {
                    item: item.clone(),
                    work: crate::service::verification::ConfirmedWork::of(
                        &serde_json::from_str(r#"{"title":"An Invented Lantern"}"#).unwrap(),
                    ),
                    details: Default::default(),
                    page_proposed: false,
                    origin: Default::default(),
                }],
                ..Default::default()
            },
        )
        .unwrap();
    let selection = HomePackSource::Selection {
        items: vec![item.clone(), item],
    };
    let filename = |pack: &HomeShare| pack.handoff.as_ref().unwrap().files[0].filename.clone();
    let prepare = |fixture: &mut Fixture, source, choice| {
        let job = fixture.run(HomeWork::PrepareShare { source, choice });
        let Some(HomeResult::Share { share: pack }) = job.result else {
            panic!("{}", job.status)
        };
        let pack = if let Some(revision) = pack.acknowledge {
            assert!(pack.handoff.is_none());
            let released = fixture.run(HomeWork::AcknowledgeShare { revision });
            let Some(HomeResult::Share { share: pack }) = released.result else {
                panic!("{}", released.status)
            };
            pack
        } else {
            pack
        };
        assert!(pack.preview.len() == 1 && pack.preview[0].contains("An Invented Lantern"));
        assert_eq!(
            Path::new(packed_path(&pack)).file_name().unwrap().to_str().unwrap(),
            filename(&pack)
        );
        pack
    };
    let light = prepare(&mut fixture, selection.clone(), defaults.clone());
    assert_eq!(
        packed(&light),
        ["Reading list.html", "Reading list.md", "Reading list.txt"]
    );
    assert!(light.exclusions.is_empty());
    // One line for each ability that sends a pack, while none has an account.
    let blocked = &light.handoff.as_ref().unwrap().sends;
    assert!(blocked.iter().all(|offer| offer.confirmation.is_none()));
    let titles = crate::abilities::sends().map(|sends| Words(Language::default()).get(sends.title));
    assert!(blocked.iter().map(|offer| offer.destination.clone()).eq(titles));
    let denied = fixture.run(HomeWork::Send {
        confirmation: "invented".into(),
    });
    assert!(denied.result.is_none());
    assert_eq!(denied.status, Words(Language::default()).get("send-changed"));
    assert!(
        light
            .handoff
            .as_ref()
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .contains("Lantern")
    );
    let choice = HomeShareChoice {
        pdfs: true,
        reference_files: true,
        numbered: true,
        style: Some("apa".into()),
        ..as_pack()
    };
    let first = prepare(&mut fixture, HomePackSource::Draft { items: vec![] }, choice.clone());
    assert_eq!(filename(&first), "References.zip");
    let first_files = packed(&first);
    assert!(first.handoff.as_ref().unwrap().text.is_none() && first.handoff.as_ref().unwrap().html.is_none());
    assert_eq!(first.exclusions.len(), 1);
    assert!(first.exclusions[0].contains("An Invented Lantern"));
    assert!(
        first_files
            .iter()
            .any(|name| name.starts_with("Attachments/01 ") && name.ends_with(".pdf"))
    );
    for ext in ["bib", "ris", "csv", "json"] {
        assert!(first_files.contains(&format!("References.{ext}")));
    }
    let failed = fixture.run(HomeWork::PrepareShare {
        source: HomePackSource::Selection { items: vec![] },
        choice: defaults,
    });
    assert!(failed.result.is_none());
    let newer = prepare(&mut fixture, selection, choice.clone());
    assert_ne!(packed_path(&first), packed_path(&newer));
    fs::write(&path, "Read [@lantern2026] and [@unresolved].").unwrap();
    fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let folder = prepare(
        &mut fixture,
        HomePackSource::Document { path },
        HomeShareChoice { folder: true, ..choice },
    );
    assert_eq!(filename(&folder), "Field notes");
    assert_eq!(first_files, packed(&folder));
    assert!(folder.exclusions[0].contains("unresolved"));
    assert_eq!(newer.exclusions, folder.exclusions[1..]);
    drop(fixture);
    // The recipient opens the original ZIP only after the source and job session are gone.
    let mut zip = zip::ZipArchive::new(fs::File::open(packed_path(&first)).unwrap()).unwrap();
    assert_eq!(zip.len(), first_files.len());
    for name in &first_files {
        let content = fs::read(Path::new(packed_path(&folder)).join(name)).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name(name).unwrap(), &mut bytes).unwrap();
        assert_eq!(bytes, content, "{name}");
        if name == "Reading list.txt" {
            assert!(bytes.starts_with(b"01 "));
        }
    }
    drop(zip);
    for pack in [first, newer, folder, light] {
        let root = Path::new(packed_path(&pack)).parent().unwrap();
        assert!(root.file_name().unwrap().to_string_lossy().starts_with("ibis-pack-"));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn pack_review_names_the_files_left_out_without_their_folders() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{a, title={Tide tables}, file={:local.pdf:PDF;:private/absent-supplement.pdf:PDF;:bad.pdf:PDF}}\n\
         @book{b, title={Coastal survey}, file={:private/absent-primary.pdf:PDF}}\n\
         @book{c, title={Field notes}}\n\
         @book{d, title={Foreign file}, file={D:/private/foreign.pdf:PDF}}\n\
         @book{e, title={A dot}, file={:.:PDF}}\n\
         @book{f, title={A directory}, file={:folder.pdf:PDF}}\n",
    )
    .unwrap();
    fs::write(fixture.path("local.pdf"), b"%PDF-1.7\ninvented").unwrap();
    fs::write(fixture.path("bad.pdf"), b"no PDF here").unwrap();
    fs::create_dir(fixture.path("folder.pdf")).unwrap();
    let path = fixture.path("paper.md");
    fs::write(&path, "Read [@b; @c; @a; @d; @e; @f].").unwrap();
    let job = fixture.run(HomeWork::PrepareShare {
        source: HomePackSource::Document { path },
        choice: HomeShareChoice {
            pdfs: true,
            ..as_pack()
        },
    });
    let Some(HomeResult::Share { share: pack }) = job.result else {
        panic!("{}", job.status)
    };
    assert!(pack.handoff.is_none());
    let lines = &pack.exclusions;
    for (title, file) in [
        ("Tide tables", "absent-supplement.pdf"),
        ("Tide tables", "bad.pdf"),
        ("Coastal survey", "absent-primary.pdf"),
        ("Foreign file", "foreign.pdf"),
    ] {
        assert!(
            lines.iter().any(|line| line.contains(title) && line.contains(file)),
            "{lines:?}"
        );
    }
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Field notes") && !line.contains(".pdf"))
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("private") || line.contains("local.pdf"))
    );
    let folder = fixture.library.parent().unwrap().file_name().unwrap().to_str().unwrap();
    assert!(!lines.iter().any(|line| line.contains(folder)), "{lines:?}");
    assert!(lines.iter().any(|line| line.contains("A directory")));
    assert!(!lines.iter().any(|line| line.contains("folder.pdf")), "{lines:?}");
    let Some(HomeResult::Share { share: pack }) = fixture.run(HomeWork::AcknowledgeShare { revision: job.id }).result
    else {
        panic!()
    };
    fs::remove_dir_all(Path::new(packed_path(&pack)).parent().unwrap()).unwrap();
}

#[test]
fn a_review_of_an_older_document_cannot_release_its_pack() {
    for checked in [true, false] {
        let mut f = Fixture::new();
        let path = f.path("chapter.md");
        let original = "Read [@lantern2026] and [@missing].";
        fs::write(&path, original).unwrap();
        let source = if checked {
            f.report(HomeWork::OpenDocument { path: path.clone() });
            HomePackSource::CheckedDocument { path: path.clone() }
        } else {
            HomePackSource::Document { path: path.clone() }
        };
        let prepare = HomeWork::PrepareShare {
            source,
            choice: as_pack(),
        };
        for edit in ["Read [@missing].", "Revised [@lantern2026] and [@missing].", ""] {
            let review = f.run(prepare.clone());
            let Some(HomeResult::Share { share: pack }) = review.result else {
                panic!("{}", review.status)
            };
            assert!(pack.handoff.is_none());
            let accept = HomeWork::AcknowledgeShare {
                revision: pack.acknowledge.unwrap(),
            };
            if edit.is_empty() {
                fs::remove_file(&path).unwrap();
            } else {
                fs::write(&path, edit).unwrap();
            }
            let refused = f.run(accept.clone());
            assert!(
                refused.result.is_none() && refused.status.contains("Check it again"),
                "{}",
                refused.status
            );
            fs::write(&path, original).unwrap();
            assert!(f.run(accept).result.is_none(), "a refusal spends the review");
        }
    }
}

#[test]
fn a_document_review_covers_the_cited_work_and_its_attachment() {
    let mut f = Fixture::new();
    let path = f.path("notes.md");
    let pdf = f.path("local.pdf");
    let bib = f.path("paper.bib");
    let book = "@book{night, title={A winter night}, file={:local.pdf:PDF}}\n";
    fs::write(&path, "---\nbibliography: paper.bib\n---\nRead [@night; @missing].").unwrap();
    fs::write(&bib, book).unwrap();
    fs::write(&pdf, b"%PDF-1.7\noriginal").unwrap();
    for (file, bytes) in [
        (&bib, "@book{night, title={An entirely different book}}\n"),
        (&pdf, "%PDF-1.7\nreplacement"),
    ] {
        f.report(HomeWork::OpenDocument { path: path.clone() });
        let review = f.run(HomeWork::PrepareShare {
            source: HomePackSource::CheckedDocument { path: path.clone() },
            choice: HomeShareChoice {
                folder: true,
                pdfs: true,
                ..as_pack()
            },
        });
        let Some(HomeResult::Share { share: pack }) = review.result else {
            panic!("{}", review.status)
        };
        assert!(pack.handoff.is_none());
        fs::write(file, bytes).unwrap();
        let refused = f.run(HomeWork::AcknowledgeShare {
            revision: pack.acknowledge.unwrap(),
        });
        assert!(
            refused.result.is_none() && refused.status.contains("Check it again"),
            "{}",
            refused.status
        );
        fs::write(&bib, book).unwrap();
    }
}

#[test]
fn a_document_review_checks_the_bytes_even_if_the_pdf_stamp_is_unchanged() {
    let mut f = Fixture::new();
    let path = f.path("notes.md");
    let pdf = f.path("night.pdf");
    fs::write(&path, "Read [@night; @missing].").unwrap();
    fs::write(
        &f.library,
        "@book{night, title={A winter night}, file={:night.pdf:PDF}}\n",
    )
    .unwrap();
    fs::write(&pdf, b"%PDF-1.7\nfirst").unwrap();
    let modified = fs::metadata(&pdf).unwrap().modified().unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    let share = HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: HomeShareChoice {
            pdfs: true,
            ..as_pack()
        },
    };
    let review = f.run(share.clone());
    let Some(HomeResult::Share { share: pack }) = review.result else {
        panic!("{}", review.status)
    };
    let mut file = fs::File::create(&pdf).unwrap();
    std::io::Write::write_all(&mut file, b"%PDF-1.7\nother").unwrap();
    file.set_modified(modified).unwrap();
    drop(file);
    assert_eq!(fs::metadata(&pdf).unwrap().modified().unwrap(), modified);
    let refused = f.run(HomeWork::AcknowledgeShare {
        revision: pack.acknowledge.unwrap(),
    });
    assert!(refused.result.is_none(), "{}", refused.status);
    assert!(f.run(share).result.is_none());
}

#[test]
fn an_unchanged_bom_document_can_be_shared() {
    let mut f = Fixture::new();
    let path = f.path("chapter.md");
    fs::write(&path, "\u{feff}Read [@lantern2026].").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    let shared = f.run(HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: as_pack(),
    });
    let Some(HomeResult::Share { share: pack }) = shared.result else {
        panic!("{}", shared.status)
    };
    assert!(pack.handoff.is_some());
}

#[test]
fn a_repeated_pack_includes_a_replacement_pdf_only_after_a_new_check() {
    let mut f = Fixture::new();
    let path = f.path("notes.md");
    let pdf = f.path("night.pdf");
    fs::write(&path, "Read [@night].").unwrap();
    fs::write(
        &f.library,
        "@book{night, title={A winter night}, file={:night.pdf:PDF}}\n",
    )
    .unwrap();
    fs::write(&pdf, b"%PDF-1.7\noriginal").unwrap();
    let check = HomeWork::OpenDocument { path: path.clone() };
    let share = HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: HomeShareChoice {
            pdfs: true,
            folder: true,
            ..as_pack()
        },
    };
    let file = |job: HomeJobState| {
        let Some(HomeResult::Share { share: pack }) = job.result else {
            panic!("{}", job.status)
        };
        let files = packed(&pack);
        let pdf = files.iter().find(|name| name.ends_with(".pdf")).unwrap();
        Path::new(packed_path(&pack)).join(pdf)
    };
    f.report(check.clone());
    let first = file(f.run(share.clone()));
    fs::write(&pdf, b"%PDF-1.7\nreplacement").unwrap();
    for _ in 0..2 {
        let refused = f.run(share.clone());
        assert!(
            refused.result.is_none() && refused.status.contains("Check it again"),
            "{}",
            refused.status
        );
    }
    f.report(check);
    let next = file(f.run(share));
    assert_eq!(fs::read(&first).unwrap(), b"%PDF-1.7\noriginal");
    assert_eq!(fs::read(&next).unwrap(), b"%PDF-1.7\nreplacement");
}

#[test]
fn browsing_a_replacement_does_not_update_a_document_pack() {
    let mut f = Fixture::new();
    let path = f.path("draft.md");
    fs::write(&path, "[@lantern2026]").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    let prepare = HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: as_pack(),
    };
    assert!(matches!(f.run(prepare.clone()).result, Some(HomeResult::Share { .. })));
    fs::write(
        &f.library,
        LIBRARY
            .replace("An Invented Lantern", "A different work")
            .replace("Vale, Ada", "North, Ian"),
    )
    .unwrap();
    f.rows();
    assert!(f.run(prepare).result.is_none());
}

#[test]
fn a_document_review_names_the_same_omissions_until_approval() {
    let mut f = Fixture::new();
    let path = f.path("notes.md");
    fs::write(&path, "[@night]").unwrap();
    let book = "@book{night, title={A winter night}, file={:missing-a.pdf:PDF}}\n";
    fs::write(&f.library, book).unwrap();
    let review = f.run(HomeWork::PrepareShare {
        source: HomePackSource::Document { path },
        choice: HomeShareChoice {
            pdfs: true,
            ..as_pack()
        },
    });
    let Some(HomeResult::Share { share: pack }) = review.result else {
        panic!("{}", review.status)
    };
    assert!(pack.exclusions.iter().any(|line| line.contains("missing-a.pdf")));
    fs::write(&f.library, book.replace("missing-a", "missing-b")).unwrap();
    let refused = f.run(HomeWork::AcknowledgeShare {
        revision: pack.acknowledge.unwrap(),
    });
    assert!(refused.result.is_none(), "{}", refused.status);
}

#[test]
fn excluded_files_hold_the_staged_pack_until_this_review_is_acknowledged() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.library, LIBRARY.replace("Vale, Ada", "/home/ada/secret.pdf")).unwrap();
    let path = fixture.path("notes.md");
    fs::write(&path, "Read [@lantern2026] and [@missing].").unwrap();
    fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let job = fixture.run(HomeWork::PrepareShare {
        source: HomePackSource::Document { path },
        choice: as_pack(),
    });
    let Some(HomeResult::Share { share: pack }) = job.result else {
        panic!("{}", job.status)
    };
    assert!(
        pack.exclusions
            .iter()
            .any(|line| line.contains("name") && line.contains("An Invented Lantern")),
        "{:?}",
        pack.exclusions
    );
    assert!(!pack.exclusions.iter().any(|line| line.contains("secret")));
    assert_eq!(pack.acknowledge, Some(job.id));
    assert!(pack.handoff.is_none());
    let accept = HomeWork::AcknowledgeShare { revision: job.id };
    let Some(HomeResult::Share { share: pack }) = fixture.run(accept.clone()).result else {
        panic!()
    };
    assert!(pack.acknowledge.is_none());
    assert!(Path::new(packed_path(&pack)).exists());
    assert!(fixture.run(accept).result.is_none());
    fs::remove_dir_all(Path::new(packed_path(&pack)).parent().unwrap()).unwrap();
}

#[test]
fn a_document_whose_own_list_is_missing_hands_out_no_other_paper() {
    let mut fixture = Fixture::new();
    let path = fixture.path("chapter.tex");
    let citing = r"\addbibresource{chapter.bib} Read \cite{lantern2026} and \cite{lantern2025}.";
    fs::write(&path, citing).unwrap();
    let own = "@book{lantern2026, title={The Chapter's Own Lantern}, author={Fen, Bo}, year={2020}}\n\
        @book{lantern2025, title={The Chapter's Own Harbour}, author={Fen, Bo}, year={2021}}";
    fs::write(fixture.path("chapter.bib"), own).unwrap();
    fixture.report(HomeWork::OpenDocument { path: path.clone() });
    fs::remove_file(fixture.path("chapter.bib")).unwrap();
    let destination = fixture.path("cited.bib");
    let share = HomeWork::PrepareShare {
        source: HomePackSource::Document { path: path.clone() },
        choice: HomeShareChoice {
            folder: true,
            reference_files: true,
            ..as_pack()
        },
    };
    let export = HomeWork::ExportDocument {
        path: path.clone(),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: destination.clone(),
        replace: false,
    };
    for work in [share.clone(), export.clone()] {
        let job = fixture.run(work);
        assert!(job.result.is_none());
        assert!(job.status.contains("chapter.bib"), "{}", job.status);
    }
    assert!(!Path::new(&destination).exists());
    let report = fixture.report(HomeWork::OpenDocument { path: path.clone() });
    // Neither found in the open library nor called missing, and no key to change to.
    assert!(report.findings.is_empty(), "{:?}", report.findings.len());
    assert!(report.actions.is_empty() && report.batch.is_none());
    assert!(report.citations.iter().all(|cited| cited.items.is_empty()));
    assert!(report.tools.as_ref().is_none_or(|tools| tools.items.is_empty()));
    assert!(report.note.as_ref().unwrap().contains("chapter.bib"));
    assert!(!report.note.as_ref().unwrap().contains("open library"));

    fs::write(fixture.path("chapter.bib"), own).unwrap();
    fixture.report(HomeWork::OpenDocument { path });
    let job = fixture.run(share);
    let Some(HomeResult::Share { share: pack }) = job.result else {
        panic!("{}", job.status)
    };
    assert!(pack.preview.iter().any(|line| line.contains("Own Lantern")));
    assert!(pack.preview.iter().any(|line| line.contains("Own Harbour")));
    let staged = Path::new(packed_path(&pack)).parent().unwrap();
    fs::remove_dir_all(staged).unwrap();
    fixture.report(export);
    assert!(fs::read_to_string(&destination).unwrap().contains("Own Lantern"));
}

#[test]
fn an_unwritten_ris_date_names_the_reference_in_the_pack_review() {
    let mut fixture = Fixture::new();
    fixture.library = fixture.path("invented.csljson").into();
    fs::write(
        &fixture.library,
        r#"[{"id":"ancient","type":"book","title":"Ancient Notes","citation-key":"ancient","issued":{"date-parts":[[-44]]}}]"#,
    )
    .unwrap();
    let path = fixture.path("notes.md");
    fs::write(&path, "Read [@ancient].").unwrap();
    fixture.report(HomeWork::OpenDocument { path: path.clone() });
    let job = fixture.run(HomeWork::PrepareShare {
        source: HomePackSource::Document { path },
        choice: HomeShareChoice {
            reference_files: true,
            ..as_pack()
        },
    });
    let Some(HomeResult::Share { share: pack }) = job.result else {
        panic!("{}", job.status)
    };
    assert!(
        pack.exclusions
            .iter()
            .any(|line| line.contains("References.ris") && line.contains("Ancient Notes")),
        "{:?}",
        pack.exclusions
    );
    assert_eq!(pack.acknowledge, Some(job.id));
    assert!(pack.handoff.is_none());
}

#[test]
fn previewing_an_empty_draft_explains_why_there_is_nothing_to_share() {
    let job = Fixture::new().run(HomeWork::PrepareShare {
        source: HomePackSource::Draft { items: vec![] },
        choice: as_pack(),
    });
    assert!(job.result.is_none());
    assert!(job.status.contains("0 references · 0 attachments"), "{}", job.status);
}

#[test]
fn exporting_a_cited_reference_without_a_key_explains_the_refusal_before_writing() {
    let mut fixture = Fixture::new();
    fixture.library = fixture.path("invented.csljson").into();
    fs::write(
        &fixture.library,
        r#"[{"id":"lantern","type":"book","title":"An Invented Lantern"}]"#,
    )
    .unwrap();
    fixture.rows();
    let loaded = ibis_sources::load_file(&fixture.library).unwrap();
    let item = loaded.snapshot.objects()[0].object.id().clone();
    let destination = fixture.path("references.bib");
    let job = fixture.run(HomeWork::ExportReferences {
        replace: false,
        view: None,
        items: vec![item],
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: destination.clone(),
    });
    assert_eq!(
        job.status,
        Words(Language::default()).problem(ibis_core::contract::CitationError::MissingKey.problem())
    );
    assert!(!std::path::Path::new(&destination).exists());
}

#[test]
fn peek_shows_documents_from_successful_checks_and_replaces_rechecked_citations() {
    use ibis_core::contract::picker::PickerPeek;

    let mut fixture = Fixture::new();
    let path = fixture.path("invented.qmd");
    let check = HomeWork::CheckDocumentLocal { path: path.clone() };
    fs::write(&path, "Read [@lantern2026] twice [@lantern2026].\n").unwrap();
    let report = fixture.report(check.clone());
    let engine = Fixture::engine().unwrap();
    settings::Owner::open(fixture.settings.clone())
        .change(|saved| {
            saved.portable.library = Some(settings::LibrarySetting::Bibtex(fixture.library.clone()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    engine.open_file_id(&fixture.library, &Cancellation::default()).unwrap();
    let snapshot = engine.snapshot().unwrap();
    let item = snapshot.unique_key_owner("lantern2026").unwrap();
    assert_eq!(item, &report.citations[0].items[0]);
    let checked = fixture.jobs.checked_documents.clone();
    let note = |documents: &CheckedDocuments| {
        let mut peek = PickerPeek {
            sentence: None,
            menu: vec![],
            publication: vec![],
            pending: false,
            heading: String::new(),
            citation: None,
            entry: None,
            note: Some("Existing detail".into()),
            file_uri: None,
            history: None,
        };
        documents.show(Language::default(), item, &mut peek);
        peek.note.unwrap()
    };
    assert_eq!(
        note(&checked),
        "Existing detail\nCited in checked documents\ninvented.qmd"
    );
    assert_eq!(note(&CheckedDocuments::default()), "Existing detail");

    fs::write(&path, "The invented archive has no citations.\n").unwrap();
    fixture.report(check);
    assert_eq!(note(&checked), "Existing detail");
}

#[test]
fn the_chosen_library_shares_every_reference_file() {
    let mut fixture = Fixture::new();
    let library = fixture.library.to_str().unwrap().to_owned();
    fs::write(
        &fixture.settings,
        serde_json::json!({"online_actions": false, "library": {"bibtex": library}}).to_string(),
    )
    .unwrap();
    let engine = Fixture::engine().unwrap();
    let source = settings::LibrarySetting::Bibtex(fixture.library.clone());
    crate::picker::open_library(&engine, &source, false, None, &Cancellation::default()).unwrap();
    let path = fixture.path("invented.md");
    fs::write(&path, "Read [@lantern2026] in the invented archive.\n").unwrap();
    for file in [None, Some(library)] {
        fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let job = fixture.run_from(
            file.clone(),
            HomeWork::PrepareShare {
                source: HomePackSource::Document { path: path.clone() },
                choice: HomeShareChoice {
                    reference_files: true,
                    ..as_pack()
                },
            },
        );
        let Some(HomeResult::Share { share: pack }) = job.result else {
            panic!("{}", job.status)
        };
        assert!(pack.exclusions.is_empty(), "{file:?}: {:?}", pack.exclusions);
        assert!(packed(&pack).iter().any(|name| name == "References.bib"), "{file:?}");
    }
}

#[test]
fn reviewed_packs_are_kept_for_a_day() {
    let mut fixture = Fixture::new();
    let manuscript = fixture.path("invented.md");
    fs::write(&manuscript, "Read [@lantern2026].").unwrap();
    fixture.report(HomeWork::CheckDocumentLocal {
        path: manuscript.clone(),
    });
    let pack = |fixture: &mut Fixture| {
        let job = fixture.run(HomeWork::PrepareShare {
            source: HomePackSource::Document {
                path: manuscript.clone(),
            },
            choice: as_pack(),
        });
        let Some(HomeResult::Share { share: pack }) = job.result else {
            panic!("{}", job.status);
        };
        PathBuf::from(packed_path(&pack))
    };
    let older = pack(&mut fixture);
    let recent = pack(&mut fixture);
    let stage = older.parent().unwrap();
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.write(true).custom_flags(0x02000000); // FILE_FLAG_BACKUP_SEMANTICS
    }
    options
        .open(stage)
        .and_then(|dir| dir.set_modified(std::time::SystemTime::now() - Duration::from_secs(25 * 60 * 60)))
        .unwrap();
    Fixture::engine().unwrap();
    assert!(!older.exists());
    assert!(recent.is_file());
}

#[test]
fn check_exports_and_packs_the_references_a_document_cites() {
    let mut fixture = Fixture::new();
    let path = fixture.path("invented.qmd");
    fs::write(
        &path,
        "Read [@lantern2026] and [@missingWork] in the invented archive.\n",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckDocument { path: path.clone() });
    assert!(
        report
            .note
            .as_deref()
            .is_some_and(|note| note.contains("Online actions"))
    );
    assert_eq!(
        report
            .citations
            .iter()
            .map(|cited| cited.items.len())
            .collect::<Vec<_>>(),
        [1, 0],
        "{:?}",
        report.citations.iter().map(|cited| &cited.text).collect::<Vec<_>>()
    );
    assert_eq!(
        report
            .citations
            .iter()
            .map(|cited| cited.works.len())
            .collect::<Vec<_>>(),
        [1, 0]
    );
    assert!(report.findings.iter().any(|finding| {
        finding.text.contains("missingWork")
            && matches!(&finding.action, Some(HomeAction {target: HomeTarget::OpenDocument { path: p }, ..}) if p == &path)
            && finding
                .location
                .as_deref()
                .is_some_and(|location| location.starts_with("Line"))
            && finding.place.as_ref().is_some_and(|place| place.line == 1)
    }));
    assert!(
        report
            .findings
            .iter()
            .any(|finding| finding.text.contains("DOI for") && finding.text.contains("lantern2026"))
    );

    let exported = fixture.path("cited.bib");
    let report = fixture.report(HomeWork::ExportDocument {
        replace: false,
        path: path.clone(),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: exported.clone(),
    });
    assert_eq!(report.saved.as_deref(), Some(exported.as_str()));
    let bibtex = fs::read_to_string(&exported).unwrap();
    assert!(bibtex.contains("@book{lantern2026"));
    assert!(!bibtex.contains("missingWork"));
    assert_eq!(report.findings.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_running_open_document_check_can_be_cancelled_without_losing_the_selection() {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = Fixture::new();
    let program = PathBuf::from(fixture.path("slow-reader"));
    fs::write(&program, "#!/bin/sh\nexec /bin/sleep 20\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let path = fixture.path("invented.docx");
    fs::write(&path, b"Invented document").unwrap();
    let mut job = fixture
        .jobs
        .start(
            HomeStartRequest {
                language: Language::default(),
                library_file: None,
                work: HomeWork::OpenDocument { path: path.clone() },
            },
            || Ok(Engine::new()?.with_document_reader(program)),
            fixture.settings.clone(),
            fixture.changes.clone(),
        )
        .unwrap();
    job = fixture.wait_for(job.id, |job| job.status.contains("Checking citations"));
    assert!(job.running && job.cancellable);
    assert_eq!(job.opened_document.as_ref().unwrap().path, path);
    fixture.jobs.cancel(job.id).unwrap();
    job = fixture.wait_for(job.id, |job| !job.running);
    assert!(job.result.is_none());
    assert_eq!(job.status, "Canceled.");
    assert_eq!(job.opened_document.unwrap().path, path);
}

#[test]
fn check_library_shows_the_broken_line_before_offering_changes() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{fen,title={Invented Rivers},doi={https://doi.org/10.5555/rivers}}\n@book{broken,title={Unclosed\n",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    assert!(report.fixes.is_none(), "a damaged file can't preview fixes");
    assert!(report.findings.iter().any(|f| crate::catalogue::unmarked(&f.text).contains("line 2")
        && matches!(&f.action, Some(HomeAction {target: HomeTarget::OpenDocument {path}, ..}) if path == fixture.library.to_str().unwrap())));
    assert_eq!(report.message, "No changes to suggest, 1 other finding.");
    assert!(report.note.as_deref().unwrap().contains("One entry can’t be read"));
}

#[test]
fn check_library_opens_duplicates_and_names_missing_pdfs() {
    let mut fixture = Fixture::new();
    fs::write(fixture.path("here.pdf"), b"%PDF-1.7\n").unwrap();
    fs::write(&fixture.library, "@book{fen,title={Invented Rivers},author={Rook, Mo},year=1999,file={gone.pdf}}\n@book{reed,title={Invented Rivers},author={Rook, Mo},year=1999,file={here.pdf}}\n").unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    let duplicate = report
        .findings
        .iter()
        .find(|f| matches!(f.kind, HomeFindingKind::Duplicate))
        .unwrap();
    assert!(
        matches!(&duplicate.action, Some(HomeAction {target: HomeTarget::OpenDocument {path}, ..}) if path == fixture.library.to_str().unwrap())
    );
    let missing = report
        .findings
        .iter()
        .filter(|f| f.text.contains("PDF"))
        .collect::<Vec<_>>();
    assert_eq!(missing.len(), 1);
    assert!(missing[0].text.contains("fen"));
}

#[test]
fn check_library_offline_reports_bad_identifiers_and_hands_back_the_fixes_for_review() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        format!("{LIBRARY}\n@article{{fen2025, author={{Fen, Rui}}, title={{Invented Bridges}}, year={{2025}}, doi={{https://doi.org/10.5555/Bridges}}}}\n"),
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    assert_eq!(report.message, "1 change to review, 1 other finding.");
    assert_eq!(report.findings.len(), 1);
    assert!(matches!(report.findings[0].kind, HomeFindingKind::Identifier));
    assert!(report.findings[0].action.is_none());
    assert!(
        report.findings[0].text.contains("not-a-doi"),
        "{}",
        report.findings[0].text
    );
    let offer = report.fixes.unwrap();
    // Reading the overview again must not end the review the check opened.
    assert_eq!(fixture.overview().checked, "Partly checked today");
    let change = fixture.jobs.change(HomeChange::Offered { offer, apply: None }).unwrap();
    let BibRequest::Fix { path, set, .. } = change.request else {
        panic!("expected corrections")
    };
    assert_eq!(path, fixture.library);
    let [entry] = set.as_slice() else {
        panic!("expected one correction")
    };
    assert_eq!(
        (entry.key.as_str(), entry.doi.as_deref()),
        ("fen2025", Some("10.5555/Bridges"))
    );
    let words = Words(Language::default());
    assert_eq!(report.note.unwrap(), words.get("review-offline"));

    fs::write(
        &fixture.library,
        "@article{fen, author={Fen, Rui}, title={Invented Bridges}, year={2025}, doi={10.5555/bridges}}\n",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    assert_eq!(report.note.unwrap(), words.get("review-offline"));
    assert_eq!(
        report.message,
        "No changes to suggest, nothing else found in what was checked."
    );
}

#[test]
fn library_copy_keeps_the_numbered_style() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.settings, r#"{"output":"nature"}"#).unwrap();
    fixture.rows();
    let loaded = ibis_sources::load_file(&fixture.library).unwrap();
    let items = vec![loaded.snapshot.objects()[0].object.id().clone()];
    let copy = fixture.run(HomeWork::CopyCitation {
        items: items.clone(),
        app: None,
    });
    let entry = fixture.run(HomeWork::ReviewBibliography {
        view: None,
        items,
        style: Some("nature".into()),
    });
    let Some(HomeResult::Copied { text, .. }) = copy.result else {
        panic!("{}", copy.status);
    };
    let Some(HomeResult::Bibliography { text: expected, .. }) = entry.result else {
        panic!("{}", entry.status);
    };
    assert_eq!(text, expected);
}

#[test]
fn library_copy_says_which_key_is_missing() {
    let mut fixture = Fixture::new();
    let library = fixture.library.with_extension("csljson");
    fs::write(
        &library,
        r#"[{"id":"lantern","type":"book","title":"An Invented Lantern"}]"#,
    )
    .unwrap();
    fixture.library = library;
    fixture.rows();
    let loaded = ibis_sources::load_file(&fixture.library).unwrap();
    let copy = fixture.run(HomeWork::CopyCitation {
        items: vec![loaded.snapshot.objects()[0].object.id().clone()],
        app: Some("org.example.writer".into()),
    });
    assert!(copy.result.is_none());
    assert_eq!(
        copy.status,
        Words(Language::default()).problem(ibis_core::contract::CitationError::MissingKey.problem())
    );
}

/// It counts under the app its list belongs to, or under Ibis.
#[test]
fn a_citation_copied_in_the_library_window_counts_as_cited() {
    let mut fixture = Fixture::new();
    let history = crate::recents::SessionReferences::default();
    history.set_enabled(true).unwrap();
    fixture.jobs.cited = Some(history.clone());
    fixture.rows();
    let loaded = ibis_sources::load_file(&fixture.library).unwrap();
    let item = loaded.snapshot.objects()[0].object.id().clone();
    for app in [None, Some("com.example.writer".to_owned())] {
        let job = fixture.run(HomeWork::CopyCitation {
            items: vec![item.clone()],
            app,
        });
        assert!(matches!(job.result, Some(HomeResult::Copied { .. })), "{}", job.status);
    }
    let groups = |history: &crate::recents::SessionReferences| {
        let list = history.lock();
        let groups = list.groups().iter();
        groups
            .map(|group| (group.app.clone(), group.items.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        groups(&history),
        [
            ("com.example.writer".into(), vec![item.clone()]),
            ("ibis".into(), vec![item])
        ]
    );
}

/// Two keys for one paper print it twice, so the check names them. Another
/// edition is a work of its own.
#[test]
fn check_library_names_a_paper_kept_under_two_keys() {
    let mut fixture = Fixture::new();
    let fen = "author={Fen, Rui}, title={Invented Bridges}, year={2025}";
    fs::write(
        &fixture.library,
        format!(
            "@article{{fen2025, {fen}, doi={{10.5555/bridges}}}}\n@article{{fenbridges, {fen}}}\n\
             @book{{moss1, author={{Moss, Ivo}}, title={{Moss}}, year={{2020}}, edition={{1}}}}\n\
             @book{{moss2, author={{Moss, Ivo}}, title={{Moss}}, year={{2020}}, edition={{2}}}}\n"
        ),
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    let named: Vec<_> = report.findings.iter().map(|finding| finding.text.as_str()).collect();
    assert_eq!(
        named,
        ["“\u{2068}Invented Bridges\u{2069}” is in this library more than once: \u{2068}fen2025, fenbridges\u{2069}"]
    );
}

/// The file gives the key to another paper after the check, before the change is
/// shown or after.
#[test]
fn a_fix_from_a_check_is_never_written_to_another_paper() {
    let lantern = "@book{k,title={Lantern},doi={https://doi.org/10.5555/lantern}}\n";
    let other = "@book{k,title={Other Lamp},doi={10.5555/lamp}}\n";
    let more = "@book{moss,title={Moss}}\n";
    for named in [false, true] {
        let mut fixture = Fixture::new();
        let file = fixture.library.clone();
        let source = crate::settings::LibrarySetting::Bibtex(file.clone());
        let saved = serde_json::json!({"online_actions": false, "library": source});
        fs::write(&fixture.settings, saved.to_string()).unwrap();
        fs::write(&file, lantern).unwrap();
        let job = fixture.run_from(named.then(|| file.to_str().unwrap().into()), HomeWork::CheckLibrary {});
        let Some(HomeResult::Report { report }) = job.result else {
            panic!("{}", job.status)
        };
        let offer = report.fixes.unwrap();
        let engine = Fixture::engine()
            .unwrap()
            .with_online_settings(fixture.settings.clone());
        let ask = |apply| {
            let request = fixture
                .jobs
                .change(HomeChange::Offered { offer, apply })
                .unwrap()
                .request;
            engine.bib(&request, &Cancellation::default()).unwrap()
        };
        let changed = |result| {
            matches!(
                result,
                BibResult::Refused {
                    refusal: WriteProblem::Changed,
                    ..
                }
            )
        };
        // Another entry in the file is no reason to refuse.
        fs::write(&file, format!("{lantern}{more}")).unwrap();
        let BibResult::Preview(shown) = ask(None) else {
            panic!("expected the change")
        };
        fs::write(&file, format!("{other}{more}")).unwrap();
        assert!(changed(ask(None)));
        assert!(changed(ask(Some(shown.changes.confirm.clone()))));
        fs::write(&file, more).unwrap();
        assert!(changed(ask(None)));
        assert_eq!(fs::read_to_string(&file).unwrap(), more);
        fs::write(&file, format!("{lantern}{more}")).unwrap();
        let made = ask(Some(shown.changes.confirm));
        assert!(matches!(made, BibResult::Applied(_)), "{made:?}");
        assert!(fs::read_to_string(&file).unwrap().contains("doi={10.5555/lantern}"));
    }
}

#[test]
fn a_check_offers_to_add_the_clearly_named_reference_to_the_manuscripts_own_bib() {
    use crate::method::ShellMethod;
    use crate::picker::connection::{Access, Checks, Connection, Histories, Services, Turned};
    use serde_json::json;

    let fixture = Fixture::new();
    let refs = fixture.path("refs.bib");
    let existing = "@book{kept2020, title={Kept}, year={2020}}\n";
    fs::write(&refs, existing).unwrap();
    let path = fixture.path("draft.tex");
    let manuscript = "\\cite{vale2026lantern}, \\cite{kept2020}, \\cite{lantern2025}.\n\\bibliography{refs}\n";
    fs::write(&path, manuscript).unwrap();

    let owner = Arc::new(settings::Owner::open(fixture.settings.clone()));
    let settings = |_| Arc::clone(&owner);
    let (wake, ready) = mpsc::channel();
    let services = Services {
        engine: &|| Ok(Engine::new()?.with_documents_in_process()),
        settings: &settings,
        histories: &Histories::default(),
        problems: &crate::diagnostics::Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(move || {
            let _ = wake.send(());
        }),
        library_changed: Arc::new(|_| {}),
    };
    let mut connection = Connection::new(services, Access::Private { paste: false }, fixture.settings.clone()).unwrap();
    let turn = |connection: &mut Connection, method: ShellMethod, params| match connection
        .answer(
            method,
            &params,
            Instant::now() + method.deadline().duration(),
            |_| unreachable!(),
        )
        .unwrap()
    {
        Turned::Reply(reply) => reply.unwrap(),
        _ => panic!("Expected a reply to {method:?}"),
    };
    turn(&mut connection, ShellMethod::ChangesSubscribe, json!({}));
    let mut run = |work| {
        let started: HomeJobState = serde_json::from_value(turn(
            &mut connection,
            ShellMethod::HomeStart,
            json!(HomeStartRequest {
                language: Language::default(),
                library_file: Some(fixture.library.to_str().unwrap().into()),
                work,
            }),
        ))
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            ready
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("Home never signalled progress or completion");
            for change in connection.drain_changes() {
                if let Event::Job { job } = change {
                    assert_eq!(job.id, started.id);
                    let job = Arc::unwrap_or_clone(job);
                    if !job.running {
                        return job.result.unwrap_or_else(|| panic!("{}", job.status));
                    }
                }
            }
        }
    };
    let HomeResult::Report { report } = run(HomeWork::CheckDocument { path: path.clone() }) else {
        panic!("Expected a document report");
    };
    // The finding carries its own fix; the typo's finding carries none.
    let action = report
        .findings
        .iter()
        .filter_map(|finding| finding.action.as_ref())
        .find(|action| matches!(&action.target, HomeTarget::Change { recheck: Some(again), .. } if *again == path))
        .expect("Expected Add");
    assert_eq!(crate::catalogue::unmarked(&action.label), "Add to refs.bib");
    // A follow-up job can run while the document report remains visible.
    let intake = HomeLibraryChange::ReadIntake {
        paths: vec![],
        text: "@book{tide, title={Invented Tide}}".into(),
    };
    assert!(matches!(
        run(HomeWork::LibraryChange { change: intake }),
        HomeResult::Card { .. }
    ));

    let mut change =
        |request: HomeChange| serde_json::from_value(turn(&mut connection, ShellMethod::Bib, json!(request))).unwrap();
    let HomeChangeResult::Preview { changes, apply } = change(HomeChange::Offered {
        offer: offer(action),
        apply: None,
    }) else {
        panic!("Expected an Add preview");
    };
    assert_eq!(
        changes.presentation,
        ibis_core::contract::change::ChangePresentation::Inline
    );
    assert_eq!(changes.entries[0].key, "vale2026lantern");
    assert_eq!(fs::read_to_string(&refs).unwrap(), existing);
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(&fixture.library).unwrap(), LIBRARY);

    // An edit in the source library cannot replace the reference in the preview.
    let edited_library = LIBRARY.replace("An Invented Lantern", "A Different Work");
    fs::write(&fixture.library, &edited_library).unwrap();
    let HomeChangeResult::Applied { undo: Some(undo), .. } = change(apply.clone()) else {
        panic!("Expected the reviewed addition");
    };
    let after = fs::read_to_string(&refs).unwrap();
    assert!(after.starts_with(existing), "{after}");
    assert!(after.contains("{vale2026lantern,"), "{after}");
    assert!(after.contains("An Invented Lantern"), "{after}");
    // The reply's own requests make the change, refuse it twice and take it back.
    let refused = |result| match result {
        HomeChangeResult::Refused { message } => message,
        _ => panic!("Expected a refusal"),
    };
    let words = Words(Language::default());
    assert_eq!(
        refused(change(apply.clone())),
        "Another entry now uses this citation key; nothing was written."
    );
    // A damaged file names the line to mend.
    let whole = fs::read_to_string(&refs).unwrap();
    fs::write(&refs, format!("{whole}@book{{broken, title={{Unclosed\n")).unwrap();
    let line = whole.lines().count() + 1;
    assert_eq!(
        refused(change(apply)),
        words.with("home-bib-damaged-at", &[("line", &line.to_string())])
    );
    fs::write(&refs, whole).unwrap();
    let HomeChangeResult::Undone { message: Some(left) } = change(undo.clone()) else {
        panic!("name the citation")
    };
    assert!(left.contains("vale2026lantern") && left.contains("draft.tex"), "{left}");
    assert_eq!(fs::read_to_string(&refs).unwrap(), after);
    assert_eq!(fs::read_to_string(&path).unwrap(), manuscript);
    let edited = manuscript.replace(r"\cite{vale2026lantern}, ", "");
    fs::write(&path, &edited).unwrap();
    assert!(
        matches!(change(undo), HomeChangeResult::Undone { message: Some(message) } if message.contains("vale2026lantern"))
    );
    assert_eq!(fs::read_to_string(&refs).unwrap(), existing);
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(fs::read_to_string(&fixture.library).unwrap(), edited_library);

    turn(&mut connection, ShellMethod::PracticeOpen, json!({"language":"en-US"}));
    let cancel = ShellMethod::HomeCancel;
    assert!(matches!(
        connection
            .answer(
                cancel,
                &json!({"id":2}),
                Instant::now() + cancel.deadline().duration(),
                |_| unreachable!(),
            )
            .unwrap(),
        Turned::Reply(Err(_))
    ));
    turn(
        &mut connection,
        ShellMethod::Open,
        json!({"language":"en-US","file":fixture.library}),
    );
    assert!(
        !connection
            .drain_changes()
            .iter()
            .any(|change| matches!(change, Event::Job { .. })),
    );
}

/// Closing the window ends its connection. The next one still offers Undo.
#[test]
fn undo_of_a_corrected_key_outlives_the_window() {
    use crate::method::ShellMethod;
    use crate::picker::connection::{Access, Checks, Connection, Histories, Services, Turned};
    use serde_json::json;

    let fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let original = "As shown [@lantern2025].\n";
    fs::write(&path, original).unwrap();
    let owner = Arc::new(settings::Owner::open(fixture.settings.clone()));
    let (settings, histories) = (|_| Arc::clone(&owner), Histories::default());
    let (problems, checks) = (crate::diagnostics::Problems::default(), Checks::default());
    let engine = || Ok(Engine::new()?.with_documents_in_process());
    let (wake, ready) = mpsc::channel();
    let open = || {
        let wake = wake.clone();
        let services = Services {
            engine: &engine,
            settings: &settings,
            histories: &histories,
            problems: &problems,
            checks: &checks,
            wake_changes: Arc::new(move || {
                let _ = wake.send(());
            }),
            library_changed: Arc::new(|_| {}),
        };
        Connection::new(services, Access::Private { paste: false }, fixture.settings.clone()).unwrap()
    };
    let turn = |window: &mut Connection, method: ShellMethod, params| match window
        .answer(
            method,
            &params,
            Instant::now() + method.deadline().duration(),
            |_| unreachable!(),
        )
        .unwrap()
    {
        Turned::Reply(reply) => reply.unwrap(),
        _ => panic!("Expected a reply to {method:?}"),
    };
    let run = |window: &mut Connection, work| {
        let request = HomeStartRequest {
            language: Language::default(),
            library_file: Some(fixture.library.to_str().unwrap().into()),
            work,
        };
        turn(window, ShellMethod::HomeStart, json!(request));
        loop {
            ready.recv_timeout(Duration::from_secs(5)).expect("Home never finished");
            for change in window.drain_changes() {
                if let Event::Job { job } = change
                    && !job.running
                {
                    return job.result.clone().unwrap_or_else(|| panic!("{}", job.status));
                }
            }
        }
    };
    let offered = |window: &mut Connection| {
        let language = Language::default();
        let library = json!({"language":language, "library_file":fixture.library});
        turn(window, ShellMethod::HomeOverview, library);
        let request = HomeBrowseRequest {
            selection: None,
            select_all: None,
            language,
            query: HomeLibraryQuery::default(),
        };
        serde_json::from_value::<HomeLibraryView>(turn(window, ShellMethod::HomeBrowse, json!(request)))
            .unwrap()
            .undo
    };

    let mut first = open();
    turn(&mut first, ShellMethod::ChangesSubscribe, json!({}));
    let check = HomeWork::CheckDocumentLocal { path: path.clone() };
    let HomeResult::Report { report } = run(&mut first, check) else {
        panic!("Expected a report")
    };
    assert!(offered(&mut first).is_none());
    let correct = HomeWork::Offered {
        offer: offer(fix(&report)),
    };
    run(&mut first, correct);
    assert_eq!(fs::read_to_string(&path).unwrap(), "As shown [@lantern2026].\n");
    drop(first);

    let mut second = open();
    turn(&mut second, ShellMethod::ChangesSubscribe, json!({}));
    let undo = offered(&mut second).unwrap();
    assert_eq!(crate::catalogue::unmarked(&undo.label), "Undo Change to draft.md");
    let change = HomeLibraryChange::Undo { change: undo.change };
    run(&mut second, HomeWork::LibraryChange { change });
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(offered(&mut second).is_none());

    // The same for a change to the bibliography, taken back by its own window.
    let tidy = "@article{tide, title={Invented DNA tide}}\n";
    fs::write(&fixture.library, tidy).unwrap();
    let bib = |window: &mut Connection, change: HomeChange| {
        serde_json::from_value::<HomeChangeResult>(turn(window, ShellMethod::Bib, json!(change))).unwrap()
    };
    let library = json!({"language":Language::default(), "library_file":fixture.library});
    let overview: HomeLibraryOverview =
        serde_json::from_value(turn(&mut second, ShellMethod::HomeOverview, library)).unwrap();
    let offers = overview.actions.iter().filter_map(|action| match action.target {
        HomeTarget::Change { offer, .. } => Some(offer),
        _ => None,
    });
    let undo = offers
        .filter_map(
            |offer| match bib(&mut second, HomeChange::Offered { offer, apply: None }) {
                HomeChangeResult::Preview { apply, .. } => Some(bib(&mut second, apply)),
                _ => None,
            },
        )
        .find_map(|result| match result {
            HomeChangeResult::Applied { undo, .. } => undo,
            _ => None,
        })
        .unwrap();
    assert_ne!(fs::read_to_string(&fixture.library).unwrap(), tidy);
    let label = offered(&mut open()).unwrap().label;
    assert_eq!(crate::catalogue::unmarked(&label), "Undo Change to test.bib");
    assert!(matches!(
        bib(&mut second, undo),
        HomeChangeResult::Undone { message: Some(message) } if message.contains("tide")
    ));
    assert_eq!(fs::read_to_string(&fixture.library).unwrap(), tidy);
    assert!(offered(&mut second).is_none());
}

#[test]
fn partial_bibliography_uses_readable_files_and_names_unread_files() {
    let mut fixture = Fixture::new();
    fs::write(fixture.path("empty.bib"), "@book{other, title={Other}}").unwrap();
    let path = fixture.path("missing.tex");
    fs::write(
        &path,
        r"\cite{other}\cite{lantern2026}\input{part.tex}\bibliography{empty,gone}",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert!(!report.citations[0].works.is_empty());
    assert!(report.citations[1].works.is_empty());
    let note = report.note.unwrap();
    assert!(note.contains("may be") && note.contains("empty.bib"), "{note}");
    assert!(note.contains("gone.bib") && note.contains("part.tex"), "{note}");
}

#[test]
fn a_check_uses_the_manuscripts_own_bibliography_and_names_it() {
    let mut fixture = Fixture::new();
    let refs = fixture.path("refs.bib");
    fs::write(
        &refs,
        "@book{paper2025, author={Fen, Tavi}, title={Kept Lanterns}, year={2025}}\n",
    )
    .unwrap();
    let path = fixture.path("draft.tex");
    fs::write(
        &path,
        "\\cite{paper2025} and \\cite{lantern2026}.\n\\bibliography{refs}\n",
    )
    .unwrap();

    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert!(
        report
            .note
            .as_deref()
            .is_some_and(|note| crate::catalogue::unmarked(note).contains("Checked against refs.bib.")),
        "{:?}",
        report.note
    );
    assert_eq!(report.citations[0].works, ["Kept Lanterns"]);
    assert!(report.citations[1].works.is_empty());
    let [finding] = report.findings.as_slice() else {
        panic!("{:?}", report.findings.iter().map(|f| &f.text).collect::<Vec<_>>());
    };
    assert!(finding.text.contains("lantern2026"), "{}", finding.text);
    assert_eq!(
        crate::catalogue::unmarked(&finding.action.as_ref().unwrap().label),
        "Add to refs.bib"
    );
}

#[test]
fn a_check_offers_to_compare_each_distinct_set_even_with_identical_bytes() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let saved = r#"[{"citation-key":"lantern2026","type":"book","title":"An Invented Lantern"}]"#;
    for name in ["draft.json", "References.json"] {
        fs::write(fixture.path(name), saved).unwrap();
    }
    for text in ["No citations.", "See [@lantern2026]."] {
        fs::write(&path, text).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let actions: Vec<_> = report
            .actions
            .iter()
            .filter(|action| action.label_id == "home-compare-set")
            .map(|action| crate::catalogue::unmarked(&action.label).to_string())
            .collect();
        if text.starts_with("No") {
            assert!(actions.is_empty());
        } else {
            assert_eq!(actions, ["Compare with draft.json", "Compare with References.json"]);
        }
    }
}

#[test]
fn lab_note_citations_show_only_the_chosen_sets_revision_at_every_mention() {
    let mut fixture = Fixture::new();
    let path = fixture.path("lab.md");
    fs::write(&path, "[@lantern2026; @wash]. Again [@wash].").unwrap();
    for (file, version) in [("lab.json", "1"), ("references.json", "3")] {
        let saved = serde_json::json!([
            {"id":"wash","citation-key":"wash","type":"report","title":"Invented rinse protocol",
             "version":version, "DOI":format!("10.5555/rinse.v{version}")},
            {"id":"lantern2026","citation-key":"lantern2026","type":"book",
             "title":"An Invented Lantern","author":[{"family":"Vale","given":"Ada"}],
             "version":"2","issued":{"date-parts":[[2025,3,4]]}}
        ]);
        fs::write(fixture.path(file), saved.to_string()).unwrap();
    }
    let mut report = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert!(report.citations.iter().all(|row| row.revisions.is_empty()));
    for (file, version) in [("references.json", "3"), ("lab.json", "1")] {
        let compare = report
            .actions
            .iter()
            .find(|action| {
                action.label_id == "home-compare-set" && crate::catalogue::unmarked(&action.label).ends_with(file)
            })
            .unwrap();
        report = fixture.report(HomeWork::Offered { offer: offer(compare) });
        let [first, second] = report.citations.as_slice() else {
            panic!()
        };
        assert_eq!(first.revisions.len(), 2);
        assert!(
            crate::catalogue::unmarked(&first.revisions[0]).contains("In your library now: no version, dated 2026")
        );
        assert_eq!(second.revisions, first.revisions[1..]);
        assert_eq!(
            crate::catalogue::unmarked(&second.revisions[0]),
            format!("wash · Saved: version {version}, DOI 10.5555/rinse.v{version}.")
        );
        assert!(second.items.is_empty());
    }
}

#[test]
fn a_check_offers_to_compare_with_the_references_saved_beside_the_document() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@lantern2026].\n").unwrap();
    let compares = |report: &HomeReport| -> Vec<HomeAction> {
        report
            .actions
            .iter()
            .filter(|action| action.label_id == "home-compare-set")
            .cloned()
            .collect()
    };
    // Another JSON file of that name is not a set, and offers nothing.
    let set = fixture.path("references.json");
    fs::write(&set, r#"{"name": "invented"}"#).unwrap();
    fs::write(fixture.path("draft.json"), "[]").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert!(compares(&report).is_empty());

    let saved = r#"[{"id": "lantern2026", "citation-key": "lantern2026", "type": "book",
        "title": "An Invented Lantern", "author":[{"family":"Vale","given":"Ada"}], "version": "1", "issued": {"date-parts": [[2025, 3, 4]]}}]"#;
    fs::write(&set, saved).unwrap();
    let library = fs::read_to_string(&fixture.library).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    // Until asked, the check says nothing about the set.
    assert!(report.findings.iter().all(|finding| !finding.text.contains("saved")));
    let offers = compares(&report);
    let [compare] = offers.as_slice() else {
        panic!("{offers:?}")
    };
    assert_eq!(
        crate::catalogue::unmarked(&compare.label),
        "Compare with references.json"
    );

    let compared = fixture.report(HomeWork::Offered { offer: offer(compare) });
    let texts: Vec<_> = compared
        .findings
        .iter()
        .map(|finding| crate::catalogue::unmarked(&finding.text).to_string())
        .collect();
    assert!(
        texts.iter().any(|text| {
            text.starts_with("lantern2026 changed since the references were saved. Saved: version 1, dated 2025-03-04")
                && text.contains("In your library now: no version, dated 2026")
        }),
        "{texts:?}"
    );
    let note = compared.note.as_deref().map(crate::catalogue::unmarked).unwrap();
    assert!(note.contains("Compared with references.json."), "{note}");
    assert_eq!(fs::read_to_string(&set).unwrap(), saved);
    assert_eq!(fs::read_to_string(&fixture.library).unwrap(), library);
    assert_eq!(fs::read_to_string(&path).unwrap(), "See [@lantern2026].\n");

    // The set was damaged after it was offered.
    let again = compares(&compared);
    fs::write(&set, "{").unwrap();
    let job = fixture.run(HomeWork::Offered {
        offer: offer(&again[0]),
    });
    assert!(job.result.is_none());
    assert_eq!(job.status, Words(Language::default()).get("home-set-unreadable"));
}

#[test]
fn a_manuscript_the_person_opened_offers_additions_to_the_bib_it_names_wherever_that_is() {
    let mut fixture = Fixture::new();
    let folder = fixture.library.parent().unwrap().to_owned();
    fs::write(
        &fixture.library,
        format!("{LIBRARY}@book{{bridges2024, author={{Fen, Tavi}}, title={{Invented Bridges}}, year={{2024}}}}\n"),
    )
    .unwrap();
    fs::create_dir(folder.join("paper")).unwrap();
    fs::write(folder.join("refs.bib"), "").unwrap();
    let path = fixture.path("paper/draft.tex");
    let mut names = vec!["../refs"];
    if cfg!(unix) {
        // One library linked into each paper's folder.
        #[cfg(unix)]
        std::os::unix::fs::symlink("../refs.bib", folder.join("paper/linked.bib")).unwrap();
        names.push("linked");
    }
    for name in names {
        let text = format!("\\cite{{vale2026lantern,fen2024bridges}}\n\\bibliography{{{name}}}\n");
        fs::write(&path, text).unwrap();
        fs::write(folder.join("refs.bib"), "").unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let offered = offer(&report.batch.unwrap());
        let ask = |apply| {
            let change = fixture
                .jobs
                .change(HomeChange::Offered { offer: offered, apply })
                .unwrap();
            change
                .engine
                .unwrap()
                .bib(&change.request, &Cancellation::default())
                .unwrap()
        };
        let BibResult::Preview(preview) = ask(None) else {
            panic!("{name}")
        };
        // The review names the real file, and nothing is written before it.
        let shown = Path::new(&preview.changes.file);
        assert!(
            shown.ends_with(folder.join("refs.bib").strip_prefix(folder.parent().unwrap()).unwrap()),
            "{shown:?}"
        );
        assert_eq!(fs::read_to_string(folder.join("refs.bib")).unwrap(), "");
        assert!(
            matches!(ask(Some(preview.changes.confirm)), BibResult::Applied(_)),
            "{name}"
        );
        let written = fs::read_to_string(folder.join("refs.bib")).unwrap();
        assert!(written.contains("fen2024bridges"), "{written}");
    }
}

#[cfg(unix)]
#[test]
fn a_document_swapped_for_a_link_since_it_was_checked_is_not_exported() {
    use std::os::unix::fs::symlink;
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let other = fixture.path("other.md");
    fs::write(&path, "As shown [@lantern2026].\n").unwrap();
    fs::write(&other, "Someone else's words [@lantern2026].\n").unwrap();
    fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    fs::remove_file(&path).unwrap();
    symlink(&other, &path).unwrap();
    let destination = fixture.path("cited.bib");
    let refused = fixture.run(HomeWork::ExportDocument {
        replace: false,
        path,
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: destination.clone(),
    });
    assert!(refused.result.is_none(), "{}", refused.status);
    assert!(refused.status.contains("Choose the file again"), "{}", refused.status);
    assert!(!Path::new(&destination).exists());
}

#[test]
fn multiple_missing_keys_offer_one_batch_for_the_manuscripts_file() {
    use ibis_core::contract::change::ChangePresentation;

    let mut fixture = Fixture::new();
    let refs = fixture.path("refs.bib");
    fs::write(&refs, "@inbook{leaf,title={Leaves},crossref={fen2024bridges}}\n").unwrap();
    fs::write(
        &fixture.library,
        format!("{LIBRARY}@book{{bridges2024, author={{Fen, Tavi}}, title={{Invented Bridges}}, year={{2024}}}}\n"),
    )
    .unwrap();
    let path = fixture.path("draft.tex");
    fs::write(
        &path,
        "\\cite{vale2026lantern,fen2024bridges}, \\cite{vale2026lantern}.\n\\bibliography{refs}\n",
    )
    .unwrap();
    // A missing parent leaves only one safe addition.
    let linked = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert!(linked.batch.is_none());
    fs::write(&refs, "").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let batch = report.batch.unwrap();
    let Target::Add { entries, .. } = fixture.target(&batch) else {
        panic!("no batch")
    };
    let shown = batch.batch.as_ref().unwrap();
    assert_eq!((shown.path.as_str(), shown.name.as_str()), (refs.as_str(), "refs.bib"));
    assert_eq!(shown.entries, "vale2026lantern, fen2024bridges");

    let ask = HomeChange::Offered {
        offer: offer(&batch),
        apply: None,
    };
    let change = fixture.jobs.change(ask.clone()).unwrap();
    let engine = change.engine.unwrap();
    let add = |apply| BibRequest::Add {
        path: refs.clone().into(),
        entries: entries.clone(),
        apply,
    };
    assert_eq!(change.request, add(None));
    let run = |request| engine.bib(&request, &Cancellation::default()).unwrap();
    let BibResult::Preview(preview) = run(add(None)) else {
        panic!("expected a batch preview")
    };
    assert_eq!(preview.changes.presentation, ChangePresentation::Batch);
    assert_eq!(preview.changes.entries.len(), 2);
    assert_eq!(fs::read_to_string(&refs).unwrap(), "");
    for entry in &entries {
        assert!(preview.changes.diff.contains(&entry.key));
    }
    let confirmed = add(Some(preview.changes.confirm));
    let external = "@book{external, title={New work}}\n";
    fs::write(&refs, external).unwrap();
    assert!(matches!(run(confirmed.clone()), BibResult::Refused { .. }));
    assert_eq!(fs::read_to_string(&refs).unwrap(), external);
    fs::write(&refs, "").unwrap();
    let BibResult::Applied(applied) = run(confirmed.clone()) else {
        panic!("expected the reviewed batch")
    };
    let written = fs::read_to_string(&refs).unwrap();
    for entry in &entries {
        assert!(written.contains(&entry.key));
    }
    assert!(matches!(run(confirmed), BibResult::Refused { .. }));
    let undo = BibRequest::Undo {
        path: refs.clone().into(),
        token: applied.undo.unwrap(),
    };
    let BibResult::Undone { claims, .. } = run(undo.clone()) else {
        panic!("name both citations")
    };
    assert_eq!(claims.len(), 2);
    for entry in &entries {
        assert!(
            claims
                .iter()
                .any(|claim| claim.spot == entry.key && claim.is == ibis_core::contract::write::Became::Used)
        );
    }
    assert_eq!(fs::read_to_string(&refs).unwrap(), written);
    fs::write(fixture.path("draft.tex"), "No longer cited.").unwrap();
    assert!(matches!(run(undo), BibResult::Undone { .. }));
    assert_eq!(fs::read_to_string(&refs).unwrap(), "");

    // Even a failed read of a new selection must retire the old report's fixes.
    let other = fixture.path("missing.md");
    let replaced = fixture.run(HomeWork::OpenDocument { path: other.clone() });
    assert_eq!(replaced.opened_document.unwrap().path, other);
    assert!(fixture.jobs.change(ask).is_err());
}

#[test]
fn only_what_the_newest_report_or_overview_offers_can_be_done() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let original = "See [@lantern2025].\n";
    fs::write(&path, original).unwrap();
    let report = fixture.report(HomeWork::OpenDocument { path: path.clone() });
    let rename = offer(fix(&report));
    let overview = fixture.overview();
    let tidy = overview
        .actions
        .iter()
        .find(|action| action.label_id == "home-tidy-file")
        .unwrap();
    let ask = |offer| HomeChange::Offered { offer, apply: None };

    // Neither a job nor a change can be asked for in the other's place, or by another number.
    let refused = Words(Language::default()).get("home-report-changed");
    let beyond = HomeOffer {
        number: usize::MAX,
        ..rename
    };
    for offer in [offer(tidy), beyond] {
        assert_eq!(fixture.run(HomeWork::Offered { offer }).status, refused);
    }
    assert!(fixture.jobs.change(ask(rename)).is_err());
    assert!(fixture.jobs.change(ask(beyond)).is_err());

    // Every connection starts anew: an earlier window's offer is not one of its own.
    assert!(Session::default().change(ask(offer(tidy))).is_err());

    // The same overview keeps its offers, so an open review survives it. Another library ends them.
    assert_eq!(fixture.overview().actions, overview.actions);
    assert!(fixture.jobs.change(ask(offer(tidy))).is_ok());
    fixture.library = fixture.path("other.bib").into();
    fs::write(&fixture.library, LIBRARY).unwrap();
    fixture.overview();
    assert!(fixture.jobs.change(ask(offer(tidy))).is_err());

    // Only a newer report ends the document's offers.
    fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert_eq!(fixture.run(HomeWork::Offered { offer: rename }).status, refused);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn a_typo_whose_words_name_the_same_reference_is_still_fixed() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{okafor2019, author={Okafor, Nneka}, title={Tidal Gardens}, year={2019}}\n",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@okafr2019].\n").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let [finding] = report.findings.as_slice() else {
        panic!("{:?}", report.findings.iter().map(|f| &f.text).collect::<Vec<_>>());
    };
    // The key's words point to the very reference the typo is near.
    assert!(finding.text.contains("Okafor (2019)"), "{}", finding.text);
    assert_eq!(
        crate::catalogue::unmarked(&finding.action.as_ref().unwrap().label),
        "Use okafor2019"
    );
}

#[test]
fn manuscript_check_shows_both_works_without_a_rename() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.library, "@book{lamp,title={North}}\n@book{lamp,title={South}}").unwrap();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@lam].").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let finding = &report.findings[0];
    assert!(
        finding.text.contains("North") && finding.text.contains("South"),
        "{}",
        finding.text
    );
    assert!(finding.action.as_ref().is_none_or(|action| action.line.is_none()));
}

#[test]
fn a_likely_typo_is_fixed_in_the_manuscript_with_one_undo() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let original = "\u{feff}Intro.\r\n\r\nThe lantern2025 scans show it [@lantern2025, p. 4].\r\n";
    fs::write(&path, original).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let action = fix(&report);
    assert!(matches!(
        action.target,
        HomeTarget::Run {
            clears_report: true,
            ..
        }
    ));
    assert_eq!(crate::catalogue::unmarked(&action.label), "Use lantern2026");
    let line = action.line.as_ref().unwrap();
    assert_eq!(line.before, "The lantern2025 scans show it [@lantern2025, p. 4].");
    assert_eq!(line.after, "The lantern2025 scans show it [@lantern2026, p. 4].");

    let fixed = fixture.report(HomeWork::Offered { offer: offer(action) });
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "\u{feff}Intro.\r\n\r\nThe lantern2025 scans show it [@lantern2026, p. 4].\r\n"
    );
    assert!(
        fixed
            .findings
            .iter()
            .all(|finding| finding.action.as_ref().is_none_or(|action| action.line.is_none())),
        "{:?}",
        fixed.message
    );
    let undo = fixed.undo.unwrap();
    assert_eq!(
        crate::catalogue::unmarked(&undo.label),
        "draft.md now cites lantern2026."
    );

    // Opened again, the document still offers it, unless it changed since.
    let again = |fixture: &mut Fixture| {
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        report.undo.map(|undo| undo.change)
    };
    assert_eq!(again(&mut fixture), Some(undo.change.clone()));
    let repaired = fs::read(&path).unwrap();
    fs::write(&path, "Another text [@lantern2026].\n").unwrap();
    assert_eq!(again(&mut fixture), None);
    fs::write(&path, repaired).unwrap();

    let undone = fixture.report(HomeWork::UndoRename {
        change: undo.change.clone(),
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(undone.undo.is_none());
    assert!(matches!(fixture.target(fix(&undone)), Target::Rename(_)));
    // The undo is spent once the file is back.
    let job = fixture.run(HomeWork::UndoRename { change: undo.change });
    assert!(job.result.is_none(), "{}", job.status);
}

#[cfg(unix)]
#[test]
fn a_document_and_library_chosen_through_links_change_where_they_really_are() {
    use std::os::unix::fs::symlink;
    let mut fixture = Fixture::new();
    let folder = fixture.library.parent().unwrap().to_owned();
    fs::create_dir(folder.join("thesis")).unwrap();
    symlink("thesis", folder.join("current")).unwrap();
    let real = folder.join("thesis/draft.md");
    fs::write(&real, "As shown [@lantern2025].\n").unwrap();
    symlink("draft.md", folder.join("thesis/link.md")).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal {
        path: folder.join("current/link.md").to_str().unwrap().into(),
    });
    fixture.report(HomeWork::Offered {
        offer: offer(fix(&report)),
    });
    assert_eq!(fs::read_to_string(&real).unwrap(), "As shown [@lantern2026].\n");

    // An offered fix stays with the file it was made for: a link that took
    // that file's place since, to the same words elsewhere, is not followed.
    fs::write(&real, "As shown [@lantern2025].\n").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal {
        path: real.to_str().unwrap().into(),
    });
    let elsewhere = folder.join("elsewhere.md");
    fs::rename(&real, &elsewhere).unwrap();
    symlink(&elsewhere, &real).unwrap();
    let refused = fixture.run(HomeWork::Offered {
        offer: offer(fix(&report)),
    });
    assert!(refused.result.is_none(), "{}", refused.status);
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "As shown [@lantern2025].\n");

    // The library's own file, opened through a link.
    let library = std::mem::replace(&mut fixture.library, folder.join("linked.bib"));
    symlink("test.bib", &fixture.library).unwrap();
    let overview = fixture.overview();
    assert!(
        overview
            .actions
            .iter()
            .filter(|action| matches!(action.target, HomeTarget::Change { .. }))
            .any(|action| matches!(fixture.target(action), Target::TidyFile { path } if path == library)),
        "{overview:?}"
    );
    for link in ["linked.bib", "current", "thesis/link.md"] {
        assert!(fs::symlink_metadata(folder.join(link)).unwrap().is_symlink(), "{link}");
    }
}

#[test]
fn a_check_names_a_trial_number_of_the_wrong_length_where_it_is() {
    let mut fixture = Fixture::new();
    let path = fixture.path("trial.md");
    fs::write(
        &path,
        "An invented trial, NCT01234567, enrolled 40 people.\n\nIts follow-up is NCT0123456.\n",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckDocument { path });
    let trials: Vec<_> = report
        .findings
        .iter()
        .filter(|finding| finding.text.contains("NCT"))
        .collect();
    assert_eq!(
        trials.len(),
        1,
        "{:?}",
        report.findings.iter().map(|f| &f.text).collect::<Vec<_>>()
    );
    assert!(matches!(trials[0].kind, HomeFindingKind::Identifier));
    assert!(
        trials[0].text.contains("NCT0123456") && trials[0].text.contains('8'),
        "{}",
        trials[0].text
    );
    assert_eq!(trials[0].place.as_ref().map(|place| place.line), Some(3));
}

#[test]
fn free_copy_quote_is_an_explicit_action_on_a_local_document_finding() {
    let mut fixture = Fixture::new();
    let path = fixture.path("invented.md");
    let manuscript = "Vale writes “a private silver lighthouse” [@lantern2026, p. 35].";
    fs::write(&path, manuscript).unwrap();
    let bib = LIBRARY.replace("not-a-doi", "10.5555/lanterns");
    fs::write(&fixture.library, &bib).unwrap();
    for off in [
        r#"{"online_actions":false}"#,
        r#"{"online_actions":true,"online_services":["unpaywall"]}"#,
    ] {
        fs::write(&fixture.settings, off).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        assert!(!report.findings.iter().any(|finding| {
            finding
                .action
                .as_ref()
                .is_some_and(|action| action.label_id == "home-check-free-copy")
        }));
    }
    let settings = r#"{"online_actions":true,"online_services":["unpaywall"],"unpaywall_email":"reader@example.org"}"#;
    fs::write(&fixture.settings, settings).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let action = fix(&report);
    assert_eq!(action.label_id, "home-check-free-copy");
    let ask = offer(action);
    assert!(
        fixture
            .run(HomeWork::Answered {
                offer: ask,
                values: vec![]
            })
            .result
            .is_none()
    );
    let preview = fixture.report(HomeWork::Offered { offer: ask });
    assert!(preview.message.contains("10.5555/lanterns") && preview.message.contains("reader@example.org"));
    assert!(!preview.message.contains("private"));
    let form = preview.form.unwrap();
    assert!(form.fields.is_empty());
    // A change to the address requires a fresh disclosure. Back is always local.
    fs::write(&fixture.settings, settings.replace("reader@", "another@")).unwrap();
    let revised = fixture.report(HomeWork::Answered {
        offer: form.offer,
        values: vec![],
    });
    assert!(revised.message.contains("another@example.org"));
    let back = offer(&revised.actions[0]);
    let returned = fixture.report(HomeWork::Offered { offer: back });
    assert_eq!(fix(&returned).label_id, "home-check-free-copy");
    let stale = fixture.run(HomeWork::Answered {
        offer: revised.form.unwrap().offer,
        values: vec![],
    });
    assert!(stale.result.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(fixture.library).unwrap(), bib);
}

#[test]
fn a_document_report_shows_what_leaves_before_it_looks_for_new_works() {
    let mut fixture = Fixture::new();
    let path = fixture.path("private-draft.md");
    fs::write(&path, "See https://doi.org/10.5555/nw-one and [@lantern2026].\n").unwrap();
    let offered = |report: &HomeReport| {
        let mut actions = report.actions.iter();
        actions.find(|action| action.label_id == "home-new-works").cloned()
    };
    for off in [
        r#"{"online_actions":false}"#,
        r#"{"online_actions":true,"online_services":["crossref"]}"#,
    ] {
        fs::write(&fixture.settings, off).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        assert!(offered(&report).is_none(), "{off}");
    }
    let on = r#"{"online_actions":true,"online_services":["openalex"]}"#;
    fs::write(&fixture.settings, on).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let values = |label: &str, since: &str| {
        [("label", label), ("since", since)]
            .map(|(id, value)| RecordValue {
                id: id.into(),
                value: value.into(),
            })
            .to_vec()
    };
    // Nothing is searched for before the DOIs have been shown.
    let early = fixture.run(HomeWork::Answered {
        offer: offer(&offered(&report).unwrap()),
        values: values("", "2026-01-01"),
    });
    assert!(early.result.is_none());
    let ask = fixture.report(HomeWork::Offered {
        offer: offer(&offered(&report).unwrap()),
    });
    let sent: Vec<_> = ask.citations.iter().map(|sent| sent.text.as_str()).collect();
    assert_eq!(sent, ["10.5555/nw-one"]);
    let form = ask.form.unwrap();
    assert_eq!(form.fields[0].value, "private-draft.md");
    assert!(crate::online::baseline(&form.fields[1].value).is_some());

    // A date still to come gives the form back as it was filled in.
    let again = fixture.report(HomeWork::Answered {
        offer: form.offer,
        values: values("Private label", "9999-01-01"),
    });
    let form = again.form.unwrap();
    let filled: Vec<_> = form.fields.iter().map(|field| field.value.as_str()).collect();
    assert_eq!(filled, ["Private label", "9999-01-01"]);
    assert!(form.fields[1].problem.is_some());
    assert_eq!(again.citations.len(), 1);

    let server = crate::online::tests::Server::new();
    let mut engine = Fixture::engine().unwrap();
    engine.online_test_http = Some(Arc::new(server.http()));
    let work = Work::local(&fixture.settings, Words(Language::English), engine);
    let dois = vec!["10.5555/nw-one".to_owned(), "10.5555/nw-two".to_owned()];
    let found = work.new_works(path, dois, 0, &values(" Private label ", "2026-01-01"));
    let HomeResult::Report { report } = found.unwrap() else {
        panic!("expected a report")
    };
    assert!(report.message.contains("Private label"), "{}", report.message);
    assert!(report.message.contains("2026-01-01"), "{}", report.message);
    for request in server.requests.lock().unwrap().iter() {
        let sent = format!("{}{}", request.line, request.headers).to_lowercase();
        assert!(!sent.contains("private"), "{sent}");
    }
    assert_eq!(report.findings.len(), 3);
    let first = &report.findings[0];
    assert!(matches!(first.kind, HomeFindingKind::NewWork));
    assert!(
        first
            .text
            .contains("Shares 2 references: Invented tides; Invented lamps")
    );
    assert!(matches!(
        &first.action.as_ref().unwrap().target,
        HomeTarget::OpenLink { url } if url == "https://doi.org/10.5555/nw-both"
    ));
}

#[test]
fn a_document_is_compared_with_a_grant_after_the_window_says_what_goes_out() {
    if crate::abilities::find("grant-report").is_none() {
        return;
    }
    let mut fixture = Fixture::new();
    let path = fixture.path("private-report.md");
    fs::write(&path, "Moss A. An invented tide. See [@lantern2026].\n").unwrap();
    let on = r#"{"online_actions":true,"online_services":["crossref"]}"#;
    fs::write(&fixture.settings, on).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let action = report
        .actions
        .iter()
        .find(|action| action.label_id == "grant-report-title");
    let ask = fixture.report(HomeWork::Offered {
        offer: offer(action.unwrap()),
    });
    assert!(ask.message.contains("Crossref gets the award number"));
    let answer = |number: &str| {
        [RecordValue {
            id: "grant".into(),
            value: number.into(),
        }]
    };
    assert!(ask.message.contains("the funder’s DOI if you add it"));
    // The first offer only shows the form, so an answer to it sends nothing.
    let early = fixture.run(HomeWork::Answered {
        offer: offer(action.unwrap()),
        values: answer("AB-42").to_vec(),
    });
    assert!(early.result.is_none(), "{}", early.status);
    // A number that can't be asked about gives the form back.
    let again = fixture.report(HomeWork::Answered {
        offer: ask.form.unwrap().offer,
        values: answer("AB-42,has-funder:1").to_vec(),
    });
    let form = again.form.unwrap();
    assert_eq!(form.fields[0].value, "AB-42,has-funder:1");
    assert!(form.fields[0].problem.is_some());

    let server = crate::online::tests::Server::new();
    let mut engine = Fixture::engine().unwrap();
    engine.online_test_http = Some(Arc::new(server.http()));
    engine.open_file(&fixture.library, &Cancellation::default()).unwrap();
    let work = Work::local(&fixture.settings, Words(Language::English), engine);
    let mut request = AbilityRequest::of("grant-report");
    request.document = Some(path.into());
    let HomeResult::Report { report } = work.answer_form(request, answer(" AB-42 ").to_vec()).unwrap() else {
        panic!("expected a report")
    };
    assert!(report.message.contains("3 of 4"), "{}", report.message);
    assert!(
        report.message.contains("its list can lack papers"),
        "{}",
        report.message
    );
    assert_eq!(report.findings.len(), 3);
    assert!(
        report
            .findings
            .iter()
            .all(|finding| !finding.text.contains("An invented tide"))
    );
    assert!(matches!(
        &report.findings[0].action.as_ref().unwrap().target,
        HomeTarget::OpenLink { url } if url == "https://doi.org/10.5555/quay"
    ));
}

#[test]
fn an_entry_without_a_key_is_named_and_offered_one() {
    let mut fixture = Fixture::new();
    let kept = fs::read_to_string(&fixture.library).unwrap();
    fs::write(
        &fixture.library,
        format!("{kept}\n@book{{, title={{Tide songs}}, author={{Moss, Lee}}, year={{2020}}}}\n"),
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckLibrary {});
    let finding = (report.findings.iter())
        .find(|finding| finding.text.contains("has no citation key"))
        .unwrap();
    let action = finding.action.as_ref().unwrap();
    assert_eq!(action.label_id, "home-give-keys");
    assert!(matches!(fixture.target(action), Target::GiveKeys { .. }));
}

#[test]
fn a_copied_paragraph_brings_its_paper_along_from_a_text_checked_before() {
    let mut fixture = Fixture::new();
    let line = "Lanterns stood along the invented harbour [@vale2024].\n";
    for (name, entry) in [
        ("one", "title={Harbour lanterns}"),
        ("two", "title={Quiet orchards},year={1990}"),
    ] {
        let text = format!("---\nbibliography: {name}.bib\n---\n{line}");
        fs::write(fixture.path(&format!("{name}.md")), text).unwrap();
        fs::write(
            fixture.path(&format!("{name}.bib")),
            format!("@book{{vale2024,{entry}}}\n"),
        )
        .unwrap();
    }
    fixture.report(HomeWork::CheckDocumentLocal {
        path: fixture.path("one.md"),
    });
    let two = fixture.path("two.md");
    let before = fs::read_to_string(&two).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: two.clone() });
    let press = |fixture: &mut Fixture, report: &HomeReport, id: &str| {
        let found = report.findings.iter().filter_map(|finding| finding.action.as_ref());
        let action = found.chain(&report.actions).find(|action| action.label_id == id);
        let offer = offer(action.unwrap_or_else(|| panic!("no {id}")));
        fixture.report(HomeWork::Offered { offer })
    };
    let ask = press(&mut fixture, &report, "home-carry");
    let typed = |value: String| {
        [RecordValue {
            id: "from".into(),
            value,
        }]
        .to_vec()
    };
    let again = fixture.report(HomeWork::Answered {
        offer: ask.form.as_ref().unwrap().offer,
        values: typed("one.md".into()),
    });
    assert!(again.form.as_ref().unwrap().fields[0].problem.is_some());
    let shown = fixture.report(HomeWork::Answered {
        offer: again.form.unwrap().offer,
        values: typed(fixture.path("one.md")),
    });
    assert!(
        shown
            .findings
            .iter()
            .any(|finding| finding.text.contains("Quiet orchards"))
    );
    let done = press(&mut fixture, &shown, "home-carry-do");
    assert!(fs::read_to_string(&two).unwrap().contains("[@vale2024a]"));
    let undo = done.undo.unwrap();
    let undone = fixture.report(HomeWork::UndoRename { change: undo.change });
    assert!(undone.undo.is_none());
    assert_eq!(fs::read_to_string(&two).unwrap(), before);
}

#[test]
fn a_document_report_places_a_paper_that_cites_a_work_withdrawn_before_it() {
    let fixture = Fixture::new();
    let on = r#"{"online_actions":true,"online_services":["crossref"]}"#;
    fs::write(&fixture.settings, on).unwrap();
    fs::write(
        &fixture.library,
        "@article{vale2020, title={Invented tides}, year={2020}, doi={10.5555/later-citing}}\n\
         @article{fen2015, title={Invented lamps}, year={2015}, doi={10.5555/later-withdrawn}}\n\
         @book{moss2016, title={Invented moss}, year={2016}}\n",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    let server = crate::online::tests::Server::new();
    let mut engine = Fixture::engine().unwrap();
    engine.online_test_http = Some(Arc::new(server.http()));
    engine.open_file(&fixture.library, &Cancellation::default()).unwrap();
    let direct = "Your document also cites 10.5555/later-withdrawn itself.";
    let indirect = "Ibis found no citation of 10.5555/later-withdrawn in your document.";
    // The first check keeps the withdrawal for the others.
    for (others, says) in [
        (" and [@fen2015]", Some(direct)),
        ("", Some(indirect)),
        (" and [@moss2016]", None),
    ] {
        fs::write(&path, format!("Invented.\n\nSee [@vale2020]{others}.\n")).unwrap();
        let work = Work::local(&fixture.settings, Words(Language::English), engine.clone());
        let HomeResult::Report { report } = work.check(work.standing(&path).unwrap(), true).unwrap() else {
            panic!("expected a report")
        };
        // The interface sets names apart with invisible isolation marks.
        let plain = |finding: &HomeFinding| finding.text.replace(['\u{2068}', '\u{2069}'], "");
        let texts: Vec<_> = report.findings.iter().map(plain).collect();
        let at = texts
            .iter()
            .position(|text| {
                text.contains("10.5555/later-citing, published 2020-03-05, cites 10.5555/later-withdrawn.")
            })
            .unwrap_or_else(|| panic!("{texts:?}"));
        let (later, text) = (&report.findings[at], &texts[at]);
        assert!(matches!(later.kind, HomeFindingKind::Retraction));
        assert!(text.contains("2018-01-02"), "{text}");
        for wording in [direct, indirect] {
            assert_eq!(text.contains(wording), says == Some(wording), "{text}");
        }
        assert_eq!(later.place.as_ref().map(|place| place.line), Some(3));
    }
}

#[test]
fn citations_preserve_reverse_library_order_and_repetitions() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        format!("{LIBRARY}@book{{atlas, title={{Atlas}}, year={{2024}}}}\n"),
    )
    .unwrap();
    let path = fixture.path("reverse.md");
    fs::write(&path, "[@lantern2026] then [@atlas] then [@lantern2026].\n").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert_eq!(
        report.citations.iter().flat_map(|row| &row.works).collect::<Vec<_>>(),
        ["An Invented Lantern", "Atlas", "An Invented Lantern"]
    );
}

#[test]
fn stale_rename_cannot_change_a_switched_or_edited_manuscript() {
    for switch in [true, false] {
        let mut fixture = Fixture::new();
        let path = fixture.path("first.md");
        let original = "See [@lantern2025].\n";
        fs::write(&path, original).unwrap();
        let first = fixture.report(HomeWork::OpenDocument { path: path.clone() });
        let offer = offer(fix(&first));
        if switch {
            let other = fixture.path("second.md");
            fs::write(&other, original).unwrap();
            fixture.report(HomeWork::OpenDocument { path: other });
        } else {
            fs::write(&path, "Different text [@lantern2025].\n").unwrap();
        }
        let changed = fs::read_to_string(&path).unwrap();
        let denied = fixture.run(HomeWork::Offered { offer });
        assert!(denied.result.is_none());
        assert_eq!(fs::read_to_string(path).unwrap(), changed);
    }
}

#[test]
fn review_next_separates_evidence_recheck_and_clean_copy() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.library, "@book{first, title={Lamp}}").unwrap();
    let path = fixture.path("paper.md");
    let mut review = |text: &str| {
        fs::write(&path, text).unwrap();
        let report = fixture.report(HomeWork::OpenDocument { path: path.clone() });
        serde_json::to_value(report.tools.unwrap()).unwrap()["review"].clone()
    };
    let mixed = review("[@first] [@absent]\n[@unknown]");
    assert_eq!(mixed["primary"]["label"], "Review Next");
    assert_eq!(mixed["evidence"][0]["next"]["index"], 1);
    assert!(mixed["evidence"][0]["previous"].is_null());
    assert_eq!(mixed["evidence"][1]["previous"]["index"], 0);
    assert!(mixed["evidence"][1]["next"].is_null());
    assert_eq!(mixed["evidence"][1]["primary"]["kind"], "recheck");
    assert_eq!(review("No citations")["primary"]["kind"], "recheck");
    assert_eq!(review("[@first]")["primary"]["kind"], "bibliography");
}

#[test]
fn report_controls_follow_the_scan_and_export_in_citation_order() {
    use std::io::Write;
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        concat!(
            "@book{first, author={Vale, Ada}, title={The Lantern}, year={2026}, url={https://example.org/lantern}}\n",
            "@book{second, author={Wren, Tavi}, title={The Bridge}, year={2025}}\n",
        ),
    )
    .unwrap();
    let model = model(HomeReadRequest {
        language: Language::default(),
    });
    let choices = |exports: &[HomeExport]| {
        exports
            .iter()
            .map(|e| {
                let format = serde_json::to_value(e.format).unwrap();
                format!("{}.{} {}", e.file.basename, e.file.extension, format.as_str().unwrap())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        choices(&model.exports),
        [
            "References.bib bibtex",
            "References.ris ris",
            "References.json csl-json",
            "References.csv csv",
            "CITATION.cff citation-cff",
            "References.html reading-list-html",
            "References.md reading-list-markdown",
            "References.txt reading-list-text",
        ]
    );
    assert!(model.styles.iter().any(|style| style.id == "apa"));
    let path = fixture.path("Field notes.docx");
    for (index, (text, note, count, finish)) in [
        ("No citations", "", 0, false),
        ("[@missing]", "", 0, false),
        ("[@first] and [@missing]", "", 1, false),
        // Notes are checked, and stay as they are when the text is formatted.
        ("[@second]", "[@missing] and [@first]", 2, true),
        ("No citations", "[@first] and [@missing]", 1, false),
        ("[@second] and [@first] and [@second]", "", 2, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file("[Content_Types].xml", options).unwrap();
        archive
            .write_all(
                b"<Types>application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml</Types>",
            )
            .unwrap();
        archive.start_file("word/document.xml", options).unwrap();
        write!(archive,r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#).unwrap();
        archive.start_file("word/footnotes.xml", options).unwrap();
        write!(archive,r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>{note}</w:t></w:r></w:p></w:footnote></w:footnotes>"#).unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        fs::write(&path, &bytes).unwrap();
        let report = fixture.report(HomeWork::OpenDocument { path: path.clone() });
        let tools = report.tools.unwrap();
        assert_eq!(tools.items.len(), count, "{text} {note}");
        match &tools.pack {
            Some(HomePackSource::CheckedDocument { path: source }) => {
                assert!(count > 0);
                assert_eq!(source, &path);
            }
            None => assert_eq!(count, 0),
            _ => panic!("a document must keep its own pack source"),
        }
        assert_eq!(tools.finish.is_some(), finish, "{text} {note}");
        assert_eq!(report.findings.is_empty(), ![text, note].concat().contains("missing"));
        if count == 0 {
            assert!(tools.exports.is_empty());
            continue;
        }
        assert_eq!(
            choices(&tools.exports),
            choices(&model.exports)
                .iter()
                .map(|name| name.replace("References.", "Field notes."))
                .collect::<Vec<_>>()
        );
        if count == 1 {
            assert_eq!(tools.summary, "2 references");
            let result = fixture.run(HomeWork::OpenReference {
                item: tools.items[0].clone(),
            });
            assert!(matches!(result.result, Some(HomeResult::Open { uri }) if uri == "https://example.org/lantern"));
            continue;
        }
        let finish = tools.finish.unwrap();
        assert_eq!(finish.basename, "Field notes-finished");
        let saved = fixture.path(&format!("copy{index}.{}", finish.extension));
        let result = fixture.report(HomeWork::FinishDocument {
            replace: false,
            path: path.clone(),
            destination: saved.clone(),
            style: Some("apa".into()),
        });
        assert_eq!(result.saved, Some(saved));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        for (document, cited) in tools.exports.iter().zip(&model.exports) {
            let destination = |origin| fixture.path(&format!("{origin}-{index}.{}", document.file.extension));
            let file = destination("manuscript");
            let selection = destination("cited");
            let style = Some("ieee".to_owned());
            fixture.report(HomeWork::ExportDocument {
                replace: false,
                path: path.clone(),
                format: document.format,
                destination: file.clone(),
                style: style.clone(),
            });
            fixture.report(HomeWork::ExportReferences {
                replace: false,
                view: None,
                items: tools.items.clone(),
                format: cited.format,
                destination: selection.clone(),
                style,
            });
            let contents = fs::read_to_string(&file).unwrap();
            assert!(!contents.is_empty());
            assert_eq!(contents, fs::read_to_string(selection).unwrap(), "{file}");
            if matches!(document.format, HomeExportFormat::ReadingListMarkdown) {
                // IEEE sets a book's title in italics.
                assert!(
                    contents.contains(" *The Bridge*") && contents.lines().all(|line| line.starts_with("- ")),
                    "{contents}"
                );
            }
            if matches!(document.format, HomeExportFormat::Bibtex) {
                assert!(contents.find("{second,").unwrap() < contents.find("{first,").unwrap());
            }
        }
    }
}

mod data;

#[test]
fn a_reference_from_the_chosen_file_opens_the_pdf_beside_it_even_after_a_key_repeats() {
    let mut fixture = Fixture::new();
    let folder = fixture.library.parent().unwrap().to_owned();
    let pdf = folder.join("atlas.pdf");
    fs::write(&pdf, "%PDF-1.4\n").unwrap();
    let atlas = "@book{atlas,title={Invented Atlas},author={Vale, Avery},year={2020},url={https://example.org/atlas},file={:atlas.pdf:PDF}}\n";
    fs::write(&fixture.library, atlas).unwrap();
    fs::write(
        &fixture.settings,
        serde_json::json!({"online_actions":false,"library":{"bibtex":fixture.library}}).to_string(),
    )
    .unwrap();
    let manuscript = folder.join("draft.md");
    fs::write(&manuscript, "[@atlas]").unwrap();
    let open = |fixture: &mut Fixture| {
        let path = manuscript.to_str().unwrap().to_owned();
        let state = fixture.run_from(None, HomeWork::OpenDocument { path });
        let Some(HomeResult::Report { report }) = state.result else {
            panic!("{}", state.status)
        };
        let item = report.tools.unwrap().items[0].clone();
        let opened = fixture.run_from(None, HomeWork::OpenReference { item: item.clone() });
        assert!(
            matches!(opened.result, Some(HomeResult::Read { item: found }) if found == item),
            "{}",
            opened.status
        );
    };
    open(&mut fixture);
    // A PDF that is not there opens the Reader too, which says so, and not the web page.
    fs::remove_file(&pdf).unwrap();
    open(&mut fixture);
    fs::write(&pdf, "%PDF-1.4\n").unwrap();
    // The Library can't take a file that repeats a key, but the rest of the
    // file still answers.
    let twice = "@book{twice,title={Invented Tide},year={2021}}\n".repeat(2);
    fs::write(&fixture.library, format!("{atlas}{twice}")).unwrap();
    open(&mut fixture);
}

#[test]
fn a_change_saved_as_cancel_arrives_is_reported_as_saved() {
    let mut fixture = Fixture::new();
    let changes = fixture.changes.clone();
    let session = &mut fixture.jobs;
    let mut finish = |id, saved: Result<HomeResult, String>| {
        let work = HomeWork::LibraryChange {
            change: HomeLibraryChange::Undo {
                change: Fingerprint::of_bytes(b"invented"),
            },
        };
        session.next = id;
        session.state.recover_lock().last = Some(Job::new(
            id,
            Words(Language::default()),
            changes.clone(),
            false,
            writes(&work),
        ));
        let worker = Progress {
            id,
            session: Arc::downgrade(&session.state),
        };
        session.cancel(id).unwrap();
        worker.finish(saved, |_, _| {});
        let state = session.state.recover_lock().last.as_ref().unwrap().state.clone();
        assert!(!state.running);
        state
    };
    let state = finish(
        1,
        Ok(HomeResult::LibraryChanged {
            problem: false,
            message: "Undo".into(),
            items: vec![],
            undo: None,
        }),
    );
    assert_ne!(state.status, "Canceled.");
    assert!(matches!(state.result, Some(HomeResult::LibraryChanged { .. })));
    // Stopped in time: nothing was saved.
    let state = finish(2, Err("An invented problem".into()));
    assert_eq!(state.status, "Canceled.");
    assert!(state.result.is_none());
}

#[test]
fn document_reading_list_uses_the_citation_language() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.settings,
        r#"{"online_actions":false,"citation_locale":"de-DE"}"#,
    )
    .unwrap();
    fs::write(
        &fixture.library,
        "@book{atlas,author={Vale, Ana},title={Invented Atlas}}",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    fs::write(&path, "[@atlas]").unwrap();
    fixture.report(HomeWork::CheckDocument { path: path.clone() });
    let destination = fixture.path("list.md");
    fixture.report(HomeWork::ExportDocument {
        replace: false,
        path,
        format: HomeExportFormat::ReadingListMarkdown,
        style: Some("apa".into()),
        destination: destination.clone(),
    });
    let list = fs::read_to_string(destination).unwrap();
    assert!(list.contains("o.\u{a0}J."), "{list}");
}

#[test]
fn jobs_refuse_a_different_work_at_the_same_key() {
    let mut f = Fixture::new();
    let items = vec![f.rows().rows[0].item.clone()];
    let copy = HomeWork::CopyCitation {
        items: items.clone(),
        app: None,
    };
    fs::write(&f.library, LIBRARY.replace("year={2026}", "year={2025}")).unwrap();
    assert!(matches!(f.run(copy.clone()).result, Some(HomeResult::Copied { .. })));
    fs::write(&f.library, LIBRARY.replace("An Invented Lantern", "Coastal tides")).unwrap();
    let destination = f.path("out.bib");
    let ability = crate::abilities::ALL.iter().find(|ability| !ability.takes.is_empty());
    let ability = ability.map(|ability| HomeWork::Ability {
        id: ability.id.into(),
        items: items.clone(),
    });
    let others = [
        copy,
        HomeWork::ExportReferences {
            replace: false,
            view: None,
            items: items.clone(),
            destination: destination.clone(),
            style: None,
            format: HomeExportFormat::Bibtex,
        },
        HomeWork::PrepareShare {
            source: HomePackSource::Selection { items },
            choice: as_pack(),
        },
    ];
    for work in others.into_iter().chain(ability) {
        let job = f.run(work);
        assert!(
            job.result.is_none() && job.status.contains("Invented Lantern"),
            "{}",
            job.status
        );
    }
    assert!(!Path::new(&destination).exists());
}

#[test]
fn picker_and_window_share_the_work_collected() {
    let mut f = Fixture::new();
    let engine = Fixture::engine().unwrap();
    engine.open_file(&f.library, &Cancellation::default()).unwrap();
    let mut picker = crate::picker::tests::session(&engine, "bibtex");
    picker
        .shown_works
        .library(Some(&settings::LibrarySetting::Bibtex(f.library.clone())));
    f.jobs.picked = picker.shown_works.clone();
    use crate::picker::tests::act;
    act(
        &mut picker,
        &engine,
        serde_json::json!({"intent":"type","query":"lantern"}),
    );
    let added = act(&mut picker, &engine, serde_json::json!({"intent":"add"}));
    let share = HomeWork::PrepareShare {
        source: HomePackSource::Draft {
            items: vec![added.citation[0].row.id.clone()],
        },
        choice: as_pack(),
    };
    let job = f.run(share.clone());
    assert!(job.result.is_some(), "{}", job.status);
    fs::write(&f.library, LIBRARY.replace("An Invented Lantern", "Coastal tides")).unwrap();
    // The window shows the new entry now. The picker still holds the work collected before.
    f.rows();
    assert!(f.run(share).result.is_none());
}

#[test]
fn a_checked_document_never_shares_a_work_that_took_the_key_later() {
    let mut f = Fixture::new();
    let path = f.path("paper.md");
    fs::write(&path, "[@lantern2026]").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    fs::write(&f.library, LIBRARY.replace("An Invented Lantern", "Coastal tides")).unwrap();
    // The Library page shows the new entry now. The report was about the one before.
    f.rows();
    let job = f.run(HomeWork::PrepareShare {
        source: HomePackSource::Document { path },
        choice: Default::default(),
    });
    assert!(
        job.result.is_none() && job.status.contains("Invented Lantern"),
        "{}",
        job.status
    );
}

#[test]
fn a_report_stops_when_its_document_changes() {
    let mut f = Fixture::new();
    let path = f.path("paper.md");
    fs::write(&path, "[@lantern2026]").unwrap();
    let report = f.report(HomeWork::OpenDocument { path: path.clone() });
    fs::write(&path, "Changed [@lantern2026]").unwrap();
    let share = f.run(HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: as_pack(),
    });
    assert!(share.status.contains("document changed"), "{}", share.status);
    // The work is still the one shown, and copying it says nothing about the document.
    let copy = f.run(HomeWork::CopyCitation {
        items: report.tools.unwrap().items,
        app: None,
    });
    assert!(
        matches!(copy.result, Some(HomeResult::Copied { .. })),
        "{}",
        copy.status
    );
}

/// The way that packs files, with every extra off.
fn as_pack() -> HomeShareChoice {
    HomeShareChoice {
        way: Some(HomeShareAs::Pack),
        ..Default::default()
    }
}

/// The names of the files a pack holds, from the pack itself.
fn packed(share: &HomeShare) -> Vec<String> {
    let path = Path::new(packed_path(share));
    let mut names: Vec<_> = if path.is_dir() {
        let inside = |folder: &Path| {
            fs::read_dir(folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect::<Vec<_>>()
        };
        inside(path)
            .into_iter()
            .flat_map(|entry| if entry.is_dir() { inside(&entry) } else { vec![entry] })
            .map(|file| file.strip_prefix(path).unwrap().to_str().unwrap().replace('\\', "/"))
            .collect()
    } else {
        let zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        zip.file_names().map(|name| name.unwrap().into_owned()).collect()
    };
    names.sort();
    names
}

fn packed_path(share: &HomeShare) -> &str {
    &share.handoff.as_ref().unwrap().files[0].path
}

fn prepare(f: &mut Fixture, source: HomePackSource, choice: HomeShareChoice) -> HomeShare {
    let job = f.run(HomeWork::PrepareShare { source, choice });
    let Some(HomeResult::Share { share }) = job.result else {
        panic!("{}", job.status)
    };
    share
}

#[test]
fn share_protects_the_document_and_its_bibliographies() {
    let mut f = Fixture::new();
    let paper = f.path("paper.md");
    let refs = f.path("refs.bib");
    let more = f.path("more.bib");
    fs::write(&paper, "---\nbibliography: [refs.bib, more.bib]\n---\n[@lantern2026]").unwrap();
    fs::write(&refs, format!("{LIBRARY}@book{{tide,title={{Tide tables}}}}")).unwrap();
    fs::write(&more, "@book{coast,title={Coastal notes}}").unwrap();
    f.report(HomeWork::OpenDocument { path: paper.clone() });
    let engine = Fixture::engine().unwrap();
    let settings = f.settings.clone();
    let save = |session: &Session, file: &HomeShareFile, to: Option<&str>| {
        session
            .save_share(
                HomeSaveShareRequest {
                    language: Language::English,
                    library_file: None,
                    path: file.path.clone(),
                    destination: to.map(str::to_owned),
                    replace: to.is_some(),
                },
                &engine,
                Fixture::engine,
                &settings,
                Instant::now() + Duration::from_secs(10),
            )
            .problem
    };
    let later = f.path("later.bib");
    fs::write(&later, LIBRARY).unwrap();
    let original = fs::read(&paper).unwrap();
    let mut previous = None;
    for way in [HomeShareAs::ReferenceFile, HomeShareAs::Pack, HomeShareAs::Bibliography] {
        let share = prepare(
            &mut f,
            HomePackSource::CheckedDocument { path: paper.clone() },
            HomeShareChoice {
                way: Some(way),
                format: Some(HomeExportFormat::Bibtex),
                ..Default::default()
            },
        );
        if let Some(file) = previous.take() {
            assert!(save(&f.jobs, &file, None).unwrap().contains("out of date"));
        }
        let files = share.handoff.unwrap().files;
        assert!(!files.is_empty());
        assert_eq!(save(&f.jobs, &files[0], None), None);
        // The draft can change while the save dialog is open. Protect both sets of inputs.
        fs::write(&paper, "---\n\"bibliography\": later.bib\n---\n[@lantern2026]").unwrap();
        for file in files {
            let fresh = f.path("stale-export.bib");
            assert!(save(&f.jobs, &file, None).is_some());
            assert!(save(&f.jobs, &file, Some(&fresh)).is_some());
            assert!(!Path::new(&fresh).exists());
            for kept in [&refs, &more, &paper, &later] {
                let before = fs::read(kept).unwrap();
                let problem = save(&f.jobs, &file, Some(kept)).unwrap();
                assert!(problem.contains("Ibis reads this file itself"), "{problem}");
                assert_eq!(fs::read(kept).unwrap(), before);
            }
            previous = Some(file);
        }
        fs::write(&paper, &original).unwrap();
        f.report(HomeWork::OpenDocument { path: paper.clone() });
    }
    let items = vec![f.rows().rows[0].item.clone()];
    let share = prepare(&mut f, HomePackSource::Selection { items }, Default::default());
    let file = &share.handoff.unwrap().files[0];
    assert_eq!(save(&f.jobs, file, None), None);
    assert_eq!(save(&f.jobs, file, Some(&refs)), None);
}

#[cfg(unix)]
#[test]
fn share_keeps_the_original_bibliography_when_its_folder_is_redirected() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let engine = Fixture::engine().unwrap();
    let paper = f.path("paper.md");
    let alias = f.path("references");
    for dir in ["first", "second"] {
        fs::create_dir(f.path(dir)).unwrap();
        fs::write(f.path(&format!("{dir}/refs.bib")), LIBRARY).unwrap();
    }
    symlink("first", &alias).unwrap();
    fs::write(&paper, "---\nbibliography: references/refs.bib\n---\n[@lantern2026]").unwrap();
    let original = saving::Origin::read(&engine, Path::new(&paper), &Cancellation::default()).unwrap();
    fs::remove_file(&alias).unwrap();
    symlink("second", &alias).unwrap();
    let first = PathBuf::from(f.path("first/refs.bib"));
    assert!(
        original
            .files
            .iter()
            .any(|path| crate::service::same_file(path, &first))
    );
}

#[test]
fn share_reference_file_keeps_explicit_citations_alongside_nocite_all() {
    let mut f = Fixture::new();
    let paper = f.path("paper.tex");
    fs::write(&paper, r"\cite{lantern2026}\nocite{*}").unwrap();
    f.report(HomeWork::OpenDocument { path: paper.clone() });
    let share = prepare(
        &mut f,
        HomePackSource::CheckedDocument { path: paper },
        HomeShareChoice {
            way: Some(HomeShareAs::ReferenceFile),
            format: Some(HomeExportFormat::Bibtex),
            ..Default::default()
        },
    );
    let file = &share.handoff.unwrap().files[0];
    assert!(fs::read_to_string(&file.path).unwrap().contains("lantern2026"));
    let result = f.jobs.save_share(
        HomeSaveShareRequest {
            language: Language::English,
            library_file: None,
            path: file.path.clone(),
            destination: None,
            replace: false,
        },
        &Fixture::engine().unwrap(),
        Fixture::engine,
        &f.settings,
        Instant::now() + Duration::from_secs(10),
    );
    assert_eq!(result.problem, None);
}

#[cfg(unix)]
#[test]
fn share_resolves_the_folder_library_before_its_parent_moves() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let alias = f.path("current");
    for dir in ["original", "other"] {
        fs::create_dir(f.path(dir)).unwrap();
        fs::write(
            Path::new(&f.path(dir)).join(ibis_sources::folder::LIBRARY_FILE),
            LIBRARY,
        )
        .unwrap();
    }
    symlink("original", &alias).unwrap();
    let library = saving::resolved_library(Path::new(&alias)).unwrap();
    fs::remove_file(&alias).unwrap();
    symlink("other", &alias).unwrap();
    let original = PathBuf::from(f.path("original")).join(ibis_sources::folder::LIBRARY_FILE);
    assert!(crate::service::same_file(&library, &original));
    assert!(!crate::service::same_file(
        &library,
        &saving::resolved_library(Path::new(&alias)).unwrap()
    ));
}

#[test]
fn share_previews_the_staged_rendering_and_keeps_only_the_file_format() {
    use HomeShareAs::*;
    let mut f = Fixture::new();
    f.jobs.owner = Some(Arc::new(settings::Owner::open(f.settings.clone())));
    fs::write(
        &f.library,
        LIBRARY.replace(
            "doi={not-a-doi}",
            "doi={10.5555/lantern},url={https://example.org/other}",
        ),
    )
    .unwrap();
    let source = HomePackSource::Selection {
        items: vec![f.rows().rows[0].item.clone()],
    };
    for way in [Bibliography, Citation, Links, ReferenceFile, Pack] {
        let share = prepare(
            &mut f,
            source.clone(),
            HomeShareChoice {
                way: Some(way),
                format: Some(HomeExportFormat::Ris),
                ..Default::default()
            },
        );
        assert!(share.scope.contains("selected reference"));
        assert_eq!(share.ways.len(), 5);
        assert_eq!(share.has_style, matches!(way, Bibliography | Citation | Pack));
        let named: Vec<_> = share.formats.iter().map(|format| format.label.as_str()).collect();
        assert_eq!(
            named,
            if way == ReferenceFile {
                vec!["BibTeX", "RIS", "CSL-JSON", "CSV", "CITATION.cff"]
            } else {
                vec![]
            }
        );
        let out = share.handoff.unwrap();
        let text = out.text.unwrap();
        assert!(text.contains(&share.preview[0]), "{text} vs {:?}", share.preview);
        if way == Links {
            assert_eq!(text, "https://doi.org/10.5555/lantern");
        }
        assert_eq!(
            out.files.len(),
            match way {
                Bibliography | Citation => 4,
                Links => 2,
                _ => 1,
            }
        );
        for file in out.files {
            assert!(Path::new(&file.path).is_file());
            if way == Pack {
                assert!(file.filename.ends_with(".zip"));
                continue;
            }
            let actual = fs::read_to_string(file.path).unwrap();
            assert!(!actual.is_empty());
            match file.filename.rsplit('.').next().unwrap() {
                "html" => assert_eq!(Some(&actual), out.html.as_ref()),
                "rtf" => assert_eq!(Some(&actual), out.rtf.as_ref()),
                "md" => assert!(actual.contains("Vale")),
                "txt" | "ris" => assert_eq!(actual, text),
                other => panic!("{other}"),
            }
        }
        // The format is kept after the sheet has its answer, and the next sheet stops a late write.
        if way == ReferenceFile {
            let started = Instant::now();
            while settings::load(&f.settings).settings.device.share_format != Some(HomeExportFormat::Ris) {
                assert!(started.elapsed() < Duration::from_secs(20), "the format was not kept");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    let sheet = prepare(
        &mut f,
        source.clone(),
        HomeShareChoice {
            way: Some(ReferenceFile),
            ..Default::default()
        },
    );
    assert_eq!(sheet.choice.format, Some(HomeExportFormat::Ris));
    fs::write(&f.library, LIBRARY.replace("An Invented Lantern", "Distant islands")).unwrap();
    let job = f.run(HomeWork::PrepareShare {
        source,
        choice: Default::default(),
    });
    assert!(job.result.is_none() && job.status.contains("changed"));
}

#[test]
fn share_withholds_missing_links_and_pdfs_until_this_review_is_accepted() {
    let mut f = Fixture::new();
    fs::write(
        &f.library,
        format!("{LIBRARY}@book{{light,title={{Invented lights}},url={{https://example.org/light}}}}"),
    )
    .unwrap();
    let source = HomePackSource::Selection {
        items: f.rows().rows.into_iter().map(|r| r.item).collect(),
    };
    for way in [HomeShareAs::Links, HomeShareAs::Pack] {
        let share = prepare(
            &mut f,
            source.clone(),
            HomeShareChoice {
                way: Some(way),
                pdfs: true,
                ..Default::default()
            },
        );
        assert!(!share.exclusions.is_empty() && share.handoff.is_none());
        let accept = HomeWork::AcknowledgeShare {
            revision: share.acknowledge.unwrap(),
        };
        let Some(HomeResult::Share { share }) = f.run(accept.clone()).result else {
            panic!()
        };
        assert!(share.handoff.is_some() && share.acknowledge.is_none());
        assert!(f.run(accept).result.is_none());
    }
}

#[test]
fn a_whole_list_export_cannot_cross_a_library_switch() {
    let mut f = Fixture::new();
    let first = f.rows().query;
    f.library = f.library.with_file_name("other.bib");
    fs::write(&f.library, "@book{other,title={Invented hillside}}").unwrap();
    let current = f.rows().query;
    assert_ne!(first.revision, current.revision);
    let destination = f.path("export.bib");
    fs::write(&destination, "Earlier export").unwrap();
    let export = |query| HomeWork::ExportReferences {
        replace: true,
        items: vec![],
        view: Some(query),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: destination.clone(),
    };
    for stale in [first, HomeLibraryQuery::default()] {
        let job = f.run(export(stale));
        assert!(job.result.is_none(), "{}", job.status);
        assert_eq!(fs::read_to_string(&destination).unwrap(), "Earlier export");
    }
    f.report(export(current));
    assert!(fs::read_to_string(&destination).unwrap().contains("Invented hillside"));
}

#[test]
fn share_uses_the_whole_filtered_list_in_its_shown_order() {
    let mut f = Fixture::new();
    let mut bib = LIBRARY.to_owned();
    for n in 0..310 {
        bib.push_str(&format!(
            "@book{{t{n},title={{Tides {n:03}}},url={{https://example.org/{n}}}}}\n"
        ));
    }
    fs::write(&f.library, &bib).unwrap();
    f.overview();
    let query = HomeLibraryQuery {
        query: "Tides".into(),
        sort: Some(HomeLibrarySort::Title),
        ..Default::default()
    };
    let view = f
        .jobs
        .browse
        .read(
            HomeBrowseRequest {
                selection: None,
                query,
                language: Language::English,
                select_all: None,
            },
            Beside {
                settings: &f.settings,
                opening: vec![],
            },
        )
        .unwrap();
    assert!(view.rows.len() < 310);
    let query = view.query;
    let list = f.run(HomeWork::ReviewBibliography {
        items: vec![],
        style: None,
        view: Some(query.clone()),
    });
    let Some(HomeResult::Bibliography { text, .. }) = list.result else {
        panic!("{}", list.status)
    };
    assert!(text.contains("Tides 309"));
    fs::write(&f.library, format!("{bib}@book{{more,title={{Tides 000a}}}}")).unwrap();
    let share = prepare(
        &mut f,
        HomePackSource::Shown { query },
        HomeShareChoice {
            way: Some(HomeShareAs::Links),
            ..Default::default()
        },
    );
    let text = share.handoff.unwrap().text.unwrap();
    assert_eq!(text.lines().count(), 310);
    assert!(text.ends_with("/309"));
    assert_eq!(share.preview, text.lines().take(3).collect::<Vec<_>>());
    assert!(share.more.unwrap().contains("307"));
}

#[test]
fn a_shared_reference_file_says_when_it_holds_abstracts_or_keywords() {
    for (more, said) in [
        ("", None),
        (",abstract={Invented.}", Some("includes abstracts")),
        (
            ",abstract={Invented.},keywords={salt}",
            Some("includes abstracts and keywords"),
        ),
    ] {
        for format in [
            HomeExportFormat::Bibtex,
            HomeExportFormat::CslJson,
            HomeExportFormat::Csv,
        ] {
            let mut f = Fixture::new();
            fs::write(
                &f.library,
                format!(
                    "@book{{tides,title={{Tides}},publisher={{\\textasciitilde{{}}invented-reader/press}}{more}}}\n"
                ),
            )
            .unwrap();
            let items = vec![f.rows().rows[0].item.clone()];
            let share = prepare(
                &mut f,
                HomePackSource::Selection { items },
                HomeShareChoice {
                    way: Some(HomeShareAs::ReferenceFile),
                    format: Some(format),
                    ..Default::default()
                },
            );
            let text = share.handoff.unwrap().text.unwrap();
            assert!(text.contains("Tides") && !text.contains("invented-reader"), "{text}");
            let detail = share.detail.unwrap();
            let said = said.filter(|_| format != HomeExportFormat::Csv);
            match said {
                Some(said) => assert!(detail.ends_with(said), "{format:?}: {detail}"),
                None => assert!(!detail.contains("includes"), "{format:?}: {detail}"),
            }
        }
    }
}

#[test]
fn changing_the_share_choice_supersedes_the_first_and_keeps_the_report() {
    let mut f = Fixture::new();
    let path = f.path("Test.md");
    fs::write(&path, "[@lantern2026]").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    let source = HomePackSource::Document { path: path.clone() };
    let request = HomeWork::PrepareShare {
        source: source.clone(),
        choice: HomeShareChoice {
            way: Some(HomeShareAs::Pack),
            ..Default::default()
        },
    };
    f.jobs
        .start(
            HomeStartRequest {
                work: request,
                library_file: Some(f.library.to_string_lossy().into_owned()),
                language: Language::English,
            },
            Fixture::engine,
            f.settings.clone(),
            f.changes.clone(),
        )
        .unwrap();
    let share = prepare(&mut f, source.clone(), HomeShareChoice::default());
    assert_eq!(share.ways.len(), 4);
    assert!(share.scope.contains("Test.md") && share.has_style && share.can_copy);
    fs::write(&path, "Changed").unwrap();
    let job = f.run(HomeWork::PrepareShare {
        source,
        choice: Default::default(),
    });
    assert!(job.result.is_none() && job.status.contains("document changed"));
}

#[test]
fn home_refuses_an_unseen_reference_and_never_truncates_a_large_list() {
    let mut f = Fixture::new();
    let library = ibis_sources::load_file(&f.library).unwrap();
    let id = library.snapshot.objects()[0].object.id().clone();
    let unshown = f.run(HomeWork::CopyCitation {
        items: vec![id],
        app: None,
    });
    assert!(unshown.result.is_none() && unshown.status.contains("again"));
    let bib: String = (0..=ibis_core::syntax::MAX_CITATION_ITEMS)
        .map(|n| format!("@book{{key{n},title={{Invented book {n}}}}}\n"))
        .collect();
    fs::write(&f.library, bib).unwrap();
    let query = f.rows().query;
    let job = f.run(HomeWork::PrepareShare {
        source: HomePackSource::Shown { query },
        choice: Default::default(),
    });
    assert!(
        job.result.is_none() && job.status.contains("Choose up to"),
        "{}",
        job.status
    );
}

#[test]
fn sharing_compares_a_document_only_with_a_list_that_was_shown() {
    let mut f = Fixture::new();
    let path = f.path("paper.md");
    fs::write(&path, "[@lantern2026]").unwrap();
    let share = |source| HomeWork::PrepareShare {
        source,
        choice: as_pack(),
    };
    let unseen = || share(HomePackSource::Document { path: path.clone() });
    // No one saw a list, so the document is read as it stands, also after another one was checked.
    let job = f.run(unseen());
    assert!(matches!(job.result, Some(HomeResult::Share { .. })), "{}", job.status);
    let other = f.path("other.md");
    fs::write(&other, "Another paper [@lantern2026]").unwrap();
    f.report(HomeWork::OpenDocument { path: other });
    let job = f.run(unseen());
    assert!(matches!(job.result, Some(HomeResult::Share { .. })), "{}", job.status);
    // A list on screen that this engine no longer remembers, as after a restart, stops the share.
    let pack = f
        .report(HomeWork::OpenDocument { path: path.clone() })
        .tools
        .unwrap()
        .pack
        .unwrap();
    let job = f.run(share(pack.clone()));
    assert!(matches!(job.result, Some(HomeResult::Share { .. })), "{}", job.status);
    f.jobs = Session::default();
    let job = f.run(share(pack));
    assert!(
        job.result.is_none() && job.status.contains("Check it again"),
        "{}",
        job.status
    );
    // Whoever asks, a document that was checked is still compared.
    f.report(HomeWork::OpenDocument { path: path.clone() });
    fs::write(&path, "Changed [@lantern2026]").unwrap();
    assert!(f.run(unseen()).result.is_none());
}

#[test]
fn a_document_with_its_own_bibliography_is_shared_until_a_key_there_moves() {
    let mut f = Fixture::new();
    let refs = f.path("refs.bib");
    let book = |title| format!("@book{{paper2025, author={{Fen, Tavi}}, title={{{title}}}, year={{2025}}}}\n");
    fs::write(&refs, book("Kept Lanterns")).unwrap();
    let path = f.path("draft.tex");
    fs::write(&path, "\\cite{paper2025}\n\\bibliography{refs}\n").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    let share = || HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path: path.clone() },
        choice: as_pack(),
    };
    let job = f.run(share());
    assert!(job.result.is_some(), "{}", job.status);
    // The sheet shows the entry of that bibliography, which the open library lacks.
    let checked = HomePackSource::CheckedDocument { path: path.clone() };
    let sheet = prepare(&mut f, checked.clone(), Default::default());
    assert!(sheet.preview[0].contains("Kept Lanterns"), "{:?}", sheet.preview);
    fs::write(&refs, book("Invented Tide Tables")).unwrap();
    let job = f.run(HomeWork::PrepareShare {
        source: checked,
        choice: Default::default(),
    });
    assert!(
        job.result.is_none() && job.status.contains("Kept Lanterns"),
        "{}",
        job.status
    );
    let job = f.run(share());
    assert!(
        job.result.is_none() && job.status.contains("Kept Lanterns"),
        "{}",
        job.status
    );
}

#[test]
fn a_document_pack_cannot_gain_a_work_after_the_report() {
    let mut f = Fixture::new();
    let path = f.path("report.md");
    fs::write(&path, "[@lantern2026] [@tide]").unwrap();
    f.report(HomeWork::OpenDocument { path: path.clone() });
    fs::write(&f.library, format!("{LIBRARY}@book{{tide,title={{Tide tables}}}}")).unwrap();
    let job = f.run(HomeWork::PrepareShare {
        source: HomePackSource::CheckedDocument { path },
        choice: as_pack(),
    });
    assert!(
        job.result.is_none() && job.status.contains("Check it again"),
        "{}",
        job.status
    );
}

mod merge {
    use super::*;
    use HomeLibraryChange::*;

    fn read(path: String) -> HomeWork {
        HomeWork::LibraryChange {
            change: ReadMerge { path },
        }
    }

    fn answer(revision: u64, act: CardAct) -> HomeWork {
        HomeWork::Card {
            revision,
            act,
            typed: vec![],
        }
    }

    fn tick(revision: u64, id: usize) -> HomeWork {
        answer(revision, CardAct::Tick { row: id.to_string() })
    }

    fn open(revision: u64, id: usize) -> HomeWork {
        answer(revision, CardAct::Open { row: id.to_string() })
    }

    fn press(revision: u64, button: CardRole, file: Option<String>) -> HomeWork {
        answer(revision, CardAct::Press { button, file })
    }

    fn apply(revision: u64) -> HomeWork {
        press(revision, CardRole::Main, None)
    }

    fn with_text(revision: u64, file: Option<String>) -> HomeWork {
        press(revision, file.as_ref().map_or(CardRole::Back, |_| CardRole::More), file)
    }

    /// The card, sorted by what its rows are.
    struct Shown {
        revision: u64,
        heading: String,
        message: Option<String>,
        lines: Vec<Line>,
        clashes: Vec<CardRow>,
        places: Vec<CardRow>,
        only_yours: Vec<String>,
        formatting: Option<String>,
        apply: String,
        can_apply: bool,
        back: Option<String>,
        choose_text: Option<String>,
    }

    struct Line {
        id: usize,
        label: String,
        taken: bool,
        enabled: bool,
        details: Option<Vec<String>>,
    }

    impl Shown {
        fn of(card: &HomeCard) -> Self {
            let kind = |kind: &str| -> Vec<CardRow> {
                let rows = card.rows.iter().filter(|row| row.id.starts_with(kind));
                rows.cloned().collect()
            };
            let label = |role| {
                let button = card.buttons.iter().find(|button| button.role == role);
                button.map(|button| button.label.clone())
            };
            let main = card
                .buttons
                .iter()
                .find(|button| button.role == CardRole::Main)
                .unwrap();
            let line = |row: &CardRow| {
                Some(Line {
                    id: row.id.parse().ok()?,
                    label: row.title.clone()?,
                    taken: row.tick?.on,
                    enabled: row.tick?.enabled,
                    details: row.more.as_ref().map(|more| more.lines.clone().unwrap_or_default()),
                })
            };
            Self {
                revision: card.revision,
                heading: card.heading.clone(),
                message: card.message.clone(),
                lines: card.rows.iter().filter_map(line).collect(),
                clashes: kind("clash"),
                places: kind("place"),
                only_yours: kind("yours").into_iter().flat_map(|row| row.details).collect(),
                formatting: kind("formatting").into_iter().flat_map(|row| row.details).next(),
                apply: main.label.clone(),
                can_apply: main.enabled,
                back: label(CardRole::Back),
                choose_text: label(CardRole::More),
            }
        }
    }

    impl Fixture {
        fn compare(&mut self, work: HomeWork) -> Shown {
            let job = self.run(work);
            let Some(HomeResult::Card { card }) = job.result else {
                panic!("{}", job.status)
            };
            Shown::of(&card)
        }

        fn apply_list(&mut self, revision: u64) -> UndoOffer {
            let job = self.run(apply(revision));
            let Some(HomeResult::LibraryChanged { undo: Some(undo), .. }) = job.result else {
                panic!("{}", job.status)
            };
            assert_eq!(self.rows().undo.unwrap().change, undo.change);
            undo
        }

        fn undo_list(&mut self, undo: UndoOffer) {
            let job = self.run(HomeWork::LibraryChange {
                change: Undo { change: undo.change },
            });
            assert!(
                matches!(job.result, Some(HomeResult::LibraryChanged { undo: None, .. })),
                "{}",
                job.status
            );
        }
    }

    #[test]
    fn both_ways_in_show_real_changes_and_only_apply_writes() {
        let mut f = Fixture::new();
        let ours = "@article{fen,author={Fen, Ada},year=2023,title={Sea},pages={401-420}}\n@book{wren,title={Hill},author={Wren, Eva},year=2016}\n@article{a,doi={10.5555/sea},pages={1--3},note={Cold sea}}";
        let theirs = "@article{fen,author={Fen, Ada},year=2023,title={Sea},pages={401-422},volume=12}\n@book{ok,author={Okafor, May},year=2019,title={Salt roads}}\n@article{a,doi={10.5555/sea},pages={1–3},note={Cold  sea}}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("Mira.bib");
        fs::write(&path, theirs).unwrap();
        assert!(
            f.overview()
                .actions
                .iter()
                .any(|a| matches!(&a.target, HomeTarget::Merge { extensions } if extensions == &["bib"]))
        );
        let picked = f.compare(read(path.clone()));
        let dropped = f.compare(HomeWork::LibraryChange {
            change: DropFiles {
                paths: vec![path.clone()],
            },
        });
        assert!(dropped.heading.contains("Mira.bib"));
        assert_eq!(dropped.lines.len(), 3);
        assert_eq!(picked.apply, dropped.apply);
        assert!(dropped.apply.contains('2'));
        assert_eq!(dropped.only_yours.len(), 1);
        assert!(dropped.only_yours[0].contains("Wren"));
        assert!(dropped.formatting.unwrap().contains("spacing"));
        let line = |of: &str| dropped.lines.iter().find(|line| line.label.contains(of)).unwrap();
        let pages = line("401-422");
        assert!(pages.enabled && !pages.taken && pages.label.contains("401-420") && pages.label.contains("401-422"));
        assert!(line("12").taken);
        assert!(line("Salt roads").taken);
        let selected = f.compare(tick(dropped.revision, pages.id));
        assert!(selected.lines.iter().all(|line| line.taken));
        assert!(selected.apply.contains('3'));
        let chosen = f.compare(tick(selected.revision, line("Salt roads").id));
        assert!(chosen.can_apply && chosen.apply.contains('2'));
        for change in [apply(selected.revision), tick(chosen.revision, 0)] {
            assert!(f.run(change).result.is_none());
        }
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        let undo = f.apply_list(chosen.revision);
        let after = fs::read_to_string(&f.library).unwrap();
        assert!(after.contains("401-422") && after.contains("volume") && after.contains("wren"));
        assert!(!after.contains("Salt roads"));
        assert_eq!(fs::read_to_string(path).unwrap(), theirs);
        f.undo_list(undo);
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
    }

    #[test]
    fn a_new_revision_never_applies_old_line_numbers() {
        let mut f = Fixture::new();
        let path = f.path("returned.bib");
        fs::write(&path, "@book{a,title={Waves}}").unwrap();
        let first = f.compare(read(path.clone()));
        fs::write(&path, "@book{b,title={Marshes}}").unwrap();
        let fresh = f.compare(apply(first.revision));
        assert!(fresh.message.unwrap().contains("changed"));
        assert!(fresh.lines[0].taken && fresh.lines[0].label.contains("Marshes"));
        assert_eq!(fs::read_to_string(&f.library).unwrap(), LIBRARY);
        fs::write(&f.library, "@book{c,title={Roads}}").unwrap();
        let again = f.compare(tick(fresh.revision, fresh.lines[0].id));
        assert!(again.message.is_some() && again.lines[0].taken);
        assert_ne!(fresh.revision, again.revision);
    }

    #[test]
    fn a_cached_tick_does_not_authorize_a_later_version() {
        let mut f = Fixture::new();
        let path = f.path("returned.bib");
        fs::write(&path, "@book{a,title={Waves}}\n@book{b,title={Reeds}}").unwrap();
        let first = f.compare(read(path.clone()));
        let next = f.compare(tick(first.revision, first.lines[0].id));
        assert!(next.can_apply && !next.lines[0].taken);
        fs::write(&path, "@book{c,title={Forests}}").unwrap();
        let stale = f.compare(apply(next.revision));
        assert!(stale.message.is_some() && stale.lines[0].label.contains("Forests"));
        assert_eq!(fs::read_to_string(&f.library).unwrap(), LIBRARY);
    }

    #[test]
    fn a_shared_key_changes_only_the_previewed_text_and_one_undo_restores_both() {
        let mut f = Fixture::new();
        let ours = "@book{fen,title={Clouds},author={Fen, May},year=2023}";
        let theirs = "@book{fen,title={Mist},author={Lee, Eva},year=2025}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("other.bib");
        fs::write(&path, theirs).unwrap();
        let text = f.path("their.tex");
        let original = "% \\cite{fen}\n\\cite{fen}\n\\cite{fen}";
        fs::write(&text, original).unwrap();
        let view = f.compare(read(path.clone()));
        assert_eq!(view.choose_text.as_deref(), Some("Change it in their text"));
        assert!(view.clashes[0].details[0].contains("Clouds"));
        assert!(view.clashes[0].details[1].contains("Mist"));
        let preview = |revision| with_text(revision, Some(text.clone()));
        let proposed = f.compare(preview(view.revision));
        assert_eq!(proposed.places.len(), 2);
        assert!(proposed.places[0].heading.as_ref().unwrap().contains("their.tex"));
        assert!(proposed.places[0].details[0].contains("\\cite{fen}"));
        assert!(proposed.places[0].details[1].contains("\\cite{fena}"));
        assert!(proposed.back.is_some() && proposed.can_apply && proposed.apply.contains('2'));
        assert_eq!(fs::read_to_string(&text).unwrap(), original);
        let back = f.compare(with_text(proposed.revision, None));
        assert!(back.places.is_empty() && back.choose_text.is_some());
        let proposal = f.compare(preview(back.revision));
        let edited = format!("{original}\nMore");
        fs::write(&text, &edited).unwrap();
        let fresh = f.compare(apply(proposal.revision));
        assert!(fresh.message.is_some() && fresh.places.is_empty());
        assert_eq!(fs::read_to_string(&text).unwrap(), edited);
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        let proposal = f.compare(preview(fresh.revision));
        let undo = f.apply_list(proposal.revision);
        let merged = fs::read_to_string(&f.library).unwrap();
        assert!(merged.starts_with(ours) && merged.contains("@book{fena,"));
        let written = fs::read_to_string(&text).unwrap();
        assert_eq!(written, "% \\cite{fen}\n\\cite{fena}\n\\cite{fena}\nMore");
        let changed = written.replace("fena", "someone");
        fs::write(&text, &changed).unwrap();
        assert!(
            f.run(HomeWork::LibraryChange {
                change: Undo {
                    change: undo.change.clone()
                }
            })
            .result
            .is_none()
        );
        assert_eq!(fs::read_to_string(&f.library).unwrap(), merged);
        assert_eq!(fs::read_to_string(&text).unwrap(), changed);
        // The text may come back, so the way to take it back stays.
        assert!(f.rows().undo.is_some());

        fs::write(&text, &edited).unwrap();
        fs::write(&f.library, ours).unwrap();
        let view = f.compare(read(path.clone()));
        let proposal = f.compare(preview(view.revision));
        let undo = f.apply_list(proposal.revision);
        assert_eq!(fs::read_to_string(&text).unwrap(), written);
        fs::write(&text, format!("{written}!")).unwrap();
        f.undo_list(undo);
        assert_eq!(fs::read_to_string(&text).unwrap(), format!("{edited}!"));
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        assert_eq!(fs::read_to_string(path).unwrap(), theirs);
    }

    #[test]
    fn a_merge_receipt_belongs_only_to_the_library_it_names() {
        let mut f = Fixture::new();
        let path = f.path("incoming.bib");
        fs::write(&path, "@book{a,title={Waves}}").unwrap();
        let review = f.compare(read(path));
        let other = f.path("second.bib");
        fs::write(&other, LIBRARY).unwrap();
        let late = f.run_from(Some(other), tick(review.revision, 1));
        assert!(late.result.is_none());
        let undo = f.apply_list(review.revision);
        assert!(undo.label.contains("test.bib"));
        let original = f.library.clone();
        let written = fs::read(&original).unwrap();
        f.library = original.with_file_name("second.bib");
        assert!(f.rows().undo.is_none());
        assert!(
            f.run(HomeWork::LibraryChange {
                change: Undo {
                    change: undo.change.clone()
                }
            })
            .result
            .is_none()
        );
        assert_eq!(fs::read(&original).unwrap(), written);
        // The list is in the profile, not in the window.
        f.jobs = Session::default();
        assert!(f.rows().undo.is_none());
        f.library = original;
        assert_eq!(f.rows().undo.unwrap().change, undo.change);
        f.undo_list(undo);
        assert_eq!(fs::read_to_string(f.library).unwrap(), LIBRARY);
    }

    #[test]
    fn otherwise_identical_lines_name_the_key_and_title() {
        let mut f = Fixture::new();
        let ours = "@article{one,title={Waves},doi={10.5555/waves},author={Vale, May},year=2025,pages={401-420}}\n@article{two,title={Forests},doi={10.5555/forests},author={Vale, May},year=2025,pages={401-420}}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("theirs.bib");
        fs::write(&path, ours.replace("420", "422")).unwrap();
        let view = f.compare(read(path));
        assert_eq!(view.lines.len(), 2);
        for (key, title) in [("one", "Waves"), ("two", "Forests")] {
            assert!(
                view.lines
                    .iter()
                    .any(|l| l.label.contains(key) && l.label.contains(title))
            );
        }
    }

    #[test]
    fn details_are_for_one_entry_and_include_the_definitions_it_brings() {
        let mut f = Fixture::new();
        let path = f.path("theirs.bib");
        fs::write(&path,"@string{press={North}}\n@book{a,title={Waves},publisher=press,file={papers/waves.pdf}}\n@book{b,title={Trees}}").unwrap();
        let view = f.compare(read(path.clone()));
        assert!(view.lines.iter().all(|l| l.details.as_ref().unwrap().is_empty()));
        let id = view.lines.iter().find(|l| l.label.contains("Waves")).unwrap().id;
        let show = |revision| super::merge::open(revision, id);
        let open = f.compare(show(view.revision));
        let text = open
            .lines
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .details
            .as_ref()
            .unwrap()
            .join(" ");
        for value in ["Waves", "papers/waves.pdf", "press", "North"] {
            assert!(text.contains(value), "{text}")
        }
        assert!(!text.contains("Trees"));
        let closed = f.compare(show(open.revision));
        assert!(closed.lines.iter().all(|l| l.details.as_ref().unwrap().is_empty()));
        fs::write(&path, "@book{b,title={Trees}}").unwrap();
        let fresh = f.compare(show(closed.revision));
        assert!(fresh.message.is_some() && fresh.lines.len() == 1);
        assert_eq!(fs::read_to_string(f.library).unwrap(), LIBRARY);
    }

    #[test]
    fn leaving_out_a_book_and_its_chapter_cannot_hide_a_citation_chain() {
        let mut f = Fixture::new();
        let ours = "@book{y,title={Sea},doi={10.5555/sea}}";
        let theirs = "@book{x,title={Sea},doi={10.5555/sea}}\n@book{y,title={Sky}}\n@inbook{cloud,title={Clouds},crossref={y}}\n@book{ice,title={Ice}}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("other.bib");
        fs::write(&path, theirs).unwrap();
        let first = f.compare(read(path.clone()));
        let left = f.compare(tick(
            first.revision,
            first.lines.iter().find(|l| l.label.contains("Sky")).unwrap().id,
        ));
        assert!(left.choose_text.is_some());
        assert_eq!(left.lines.iter().filter(|l| !l.taken).count(), 2);
        let text = f.path("draft.md");
        // Even when only x is cited, changing x to y could switch papers on retry.
        for draft in ["[@x]", "[@x]\n[@y]"] {
            fs::write(&text, draft).unwrap();
            let blocked = f.run(with_text(left.revision, Some(text.clone())));
            assert!(
                blocked.result.is_none() && blocked.status.contains("draft.md:1"),
                "{}",
                blocked.status
            );
            if draft.contains("@y") {
                assert!(blocked.status.contains("draft.md:2"), "{}", blocked.status);
            }
            assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
            assert_eq!(fs::read_to_string(&text).unwrap(), draft);
        }
        let undo = f.apply_list(left.revision);
        let saved = fs::read_to_string(&f.library).unwrap();
        assert!(saved.contains("Ice") && !saved.contains("Sky") && !saved.contains("Clouds"));
        assert_eq!(fs::read_to_string(text).unwrap(), "[@x]\n[@y]");
        assert_eq!(fs::read_to_string(path).unwrap(), theirs);
        f.undo_list(undo);
        assert_eq!(fs::read_to_string(f.library).unwrap(), ours);
    }

    #[test]
    fn an_omitted_clash_blocks_only_the_text_update() {
        let mut f = Fixture::new();
        let ours = "@book{fen,title={Clouds},author={Fen, May},year=2023}\n@book{lake,title={Hills},author={Hill, Eva},year=2020}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("other.bib");
        fs::write(&path,"@book{fen,title={Mist},author={Lee, Eva},year=2025}\n@book{lake,title={Trees},author={Tree, May},year=2024}").unwrap();
        let text = f.path("their.md");
        fs::write(&text, "[@fen] and [@lake]").unwrap();
        let first = f.compare(read(path));
        let left = f.compare(tick(
            first.revision,
            first.lines.iter().find(|l| l.label.contains("Mist")).unwrap().id,
        ));
        assert!(left.choose_text.is_some());
        let blocked = f.run(with_text(left.revision, Some(text.clone())));
        assert!(
            blocked.result.is_none() && blocked.status.contains("fen") && blocked.status.contains("their.md"),
            "{}",
            blocked.status
        );
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        f.apply_list(left.revision);
        let saved = fs::read_to_string(&f.library).unwrap();
        assert!(saved.contains("Trees") && !saved.contains("Mist"));
        assert_eq!(fs::read_to_string(text).unwrap(), "[@fen] and [@lake]");
    }

    #[test]
    fn a_link_to_another_file_is_left_out_of_the_line_details_and_write() {
        let mut f = Fixture::new();
        let path = other_folder(&f, "@book{sea,title={Sea},file={wrong.pdf;kept.pdf;missing.pdf}}");
        fs::write(f.path("wrong.pdf"), "one").unwrap();
        fs::write(f.path("colleague/wrong.pdf"), "another").unwrap();
        fs::write(f.path("kept.pdf"), "same").unwrap();
        fs::hard_link(f.path("kept.pdf"), f.path("colleague/kept.pdf")).unwrap();
        let view = f.compare(read(path));
        for name in ["wrong.pdf", "kept.pdf", "missing.pdf"] {
            assert!(view.lines[0].label.contains(name), "{}", view.lines[0].label);
        }
        let open = f.compare(open(view.revision, view.lines[0].id));
        let details = open.lines[0].details.as_ref().unwrap().join(" ");
        assert!(!details.contains(".pdf"), "{details}");
        f.apply_list(open.revision);
        assert!(!fs::read_to_string(&f.library).unwrap().contains("file="));
        assert!(attachment_parents(&f).is_empty());
    }

    fn attachment_parents(f: &Fixture) -> Vec<String> {
        use ibis_core::contract::LibraryObject;
        let loaded = ibis_sources::load_file(&f.library).unwrap();
        loaded
            .snapshot
            .objects()
            .iter()
            .filter_map(|o| match &o.object {
                LibraryObject::Attachment(a) => Some(a.parent.as_ref().unwrap().key.clone()),
                _ => None,
            })
            .collect()
    }

    fn other_folder(f: &Fixture, contents: &str) -> String {
        let dir = f.library.with_file_name("colleague");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("other.bib");
        fs::write(&path, contents).unwrap();
        path.display().to_string()
    }

    #[cfg(windows)]
    #[test]
    fn a_root_relative_link_still_depends_on_the_library_drive() {
        let mut f = Fixture::new();
        let pdf = f.library.with_file_name("local.pdf");
        fs::write(&pdf, "unrelated").unwrap();
        // Strip the drive, including a possible verbatim prefix. The
        // resulting path is inside our folder but outside the other one.
        let root_relative: PathBuf = pdf.components().skip(1).collect();
        let link = root_relative.to_str().unwrap().replace('\\', "/");
        assert!(link.starts_with('/'));
        let path = other_folder(&f, &format!("@book{{a,title={{Hill}},file={{{link}}}}}"));
        let view = f.compare(read(path));
        assert!(view.lines[0].label.contains("local.pdf"));
        f.apply_list(view.revision);
        assert!(attachment_parents(&f).is_empty());
    }

    const FIRST_PDF: &str =
        "YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoWWZpcnN0LnBkZggLGAAAAAAAAAEBAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAi";

    #[test]
    fn a_parent_choice_cannot_replace_an_existing_bibdesk_file_on_the_entry_or_a_descendant() {
        for (fields, child, affected) in [
            (format!(",bdsk-file-1={{{FIRST_PDF}}}"), String::new(), "ours"),
            (
                String::new(),
                format!("@inbook{{hill,title={{Hill}},crossref={{ours}},bdsk-file-1={{{FIRST_PDF}}}}}"),
                "hill",
            ),
        ] {
            let mut f = Fixture::new();
            let ours = format!(
                "@book{{ours,title={{Atlas}},doi={{10.5555/atlas}}{fields}}}\n@book{{volume,title={{Volume}},doi={{10.5555/volume}},file={{book.pdf}}}}\n{child}"
            );
            fs::write(&f.library, &ours).unwrap();
            fs::write(f.path("book.pdf"), "book").unwrap();
            fs::write(f.path("first.pdf"), "chapter").unwrap();
            let path = f.path("other.bib");
            fs::write(&path, "@book{ours,title={Atlas},doi={10.5555/atlas},crossref={volume}}\n@book{volume,title={Volume},doi={10.5555/volume}}\n@book{ice,title={Ice}}").unwrap();
            let view = f.compare(read(path));
            let link = view.lines.iter().find(|line| line.label.contains("first.pdf")).unwrap();
            assert!(
                !link.taken && link.label.contains("book.pdf") && link.label.contains(affected),
                "{}",
                link.label
            );
            let blocked = f.run(tick(view.revision, link.id));
            assert!(
                blocked.result.is_none() && blocked.status.contains(affected) && blocked.status.contains("attachment"),
                "{}",
                blocked.status
            );
            assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
            let undo = f.apply_list(view.revision);
            let saved = fs::read_to_string(&f.library).unwrap();
            assert!(saved.starts_with(&ours) && saved.contains("Ice"));
            f.undo_list(undo);
            assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        }
    }

    #[test]
    fn relinking_a_chapter_keeps_its_bibdesk_file_instead_of_the_books_pdf() {
        let first = FIRST_PDF;
        let chapter = format!("@inbook{{hill,title={{Hill}},crossref={{theirs}},bdsk-file-1={{{first}}}}}");
        for (ours, theirs) in [
            (
                "@book{ours,title={Atlas},doi={10.5555/atlas},file={book.pdf}}",
                "@book{theirs,title={Atlas},doi={10.5555/atlas}}",
            ),
            // The book acquires its own parent only when taking a field.
            (
                "@book{ours,title={Atlas},doi={10.5555/atlas}}\n@book{volume,title={Volume},doi={10.5555/volume},file={book.pdf}}",
                "@book{theirs,title={Atlas},doi={10.5555/atlas},crossref={volume}}\n@book{volume,title={Volume},doi={10.5555/volume}}",
            ),
        ] {
            let mut f = Fixture::new();
            fs::write(&f.library, ours).unwrap();
            fs::write(f.path("book.pdf"), "book").unwrap();
            fs::write(f.path("first.pdf"), "chapter").unwrap();
            let path = other_folder(
                &f,
                &format!("{theirs}\n{chapter}\n@inbook{{bare,title={{Bare}},crossref={{theirs}}}}"),
            );
            fs::hard_link(f.path("first.pdf"), f.path("colleague/first.pdf")).unwrap();
            let view = f.compare(read(path));
            let undo = f.apply_list(view.revision);
            let saved = fs::read_to_string(&f.library).unwrap();
            assert!(saved.contains("crossref={ours}") && saved.contains(first), "{saved}");
            let parents = |name| {
                ibis_sources::attachment_parents(&f.library, Path::new(&f.path(name)), false, &|| false)
                    .unwrap()
                    .into_iter()
                    .map(|(parent, _)| parent.key)
                    .collect::<Vec<_>>()
            };
            assert_eq!(parents("first.pdf"), ["record:hill"]);
            let book = parents("book.pdf");
            assert!(book.iter().any(|key| key == "record:ours"));
            assert!(!book.iter().any(|key| key == "record:hill" || key == "record:bare"));
            assert!(saved.contains("@inbook{bare") && !attachment_parents(&f).iter().any(|key| key == "record:bare"));
            f.undo_list(undo);
            assert_eq!(fs::read_to_string(f.library).unwrap(), ours);
        }
    }

    #[test]
    fn a_chapter_without_its_files_does_not_inherit_the_books_pdf() {
        let mut f = Fixture::new();
        let book = "@book{atlas,title={Atlas},file={book.pdf;absent.pdf}}";
        let chapter = "@inbook{hill,title={Hill},crossref={atlas},file={chapter.pdf},file={notes.pdf}}";
        let path = other_folder(&f, &format!("{book}\n{chapter}"));
        fs::write(f.path("chapter.pdf"), "unrelated").unwrap();
        fs::write(f.path("book.pdf"), "same").unwrap();
        fs::hard_link(f.path("book.pdf"), f.path("colleague/book.pdf")).unwrap();
        let view = f.compare(read(path));
        assert!(view.lines[1].label.contains("chapter.pdf") && view.lines[1].label.contains("notes.pdf"));
        f.apply_list(view.revision);
        let saved = fs::read_to_string(&f.library).unwrap();
        assert!(saved.contains(book) && saved.contains("@inbook{hill"), "{saved}");
        assert!(
            !saved.contains("chapter.pdf") && !saved.contains("notes.pdf"),
            "{saved}"
        );
        assert_eq!(attachment_parents(&f), ["record:atlas", "record:atlas"]);
    }

    #[test]
    fn every_attachment_field_and_occurrence_counts() {
        // Two invented BibDesk relativePath property lists.
        let first = FIRST_PDF;
        let last = "YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoWGxhc3QucGRmCAsYAAAAAAAAAQEAAAAAAAAAAwAAAAAAAAAAAAAAAAAAACE=";
        for fields in [
            "file={first.pdf},file={last.pdf}".to_owned(),
            "file={last.pdf},file={first.pdf}".to_owned(),
            format!("bdsk-file-1={{{first}}},bdsk-file-2={{{last}}}"),
            format!("file={{last.pdf}},bdsk-file-1={{{first}}}"),
        ] {
            let mut f = Fixture::new();
            fs::write(f.path("first.pdf"), "unrelated").unwrap();
            let path = other_folder(&f, &format!("@book{{a,title={{Hill}},{fields}}}"));
            let view = f.compare(read(path));
            let line = &view.lines[0].label;
            assert!(line.contains("first.pdf") && line.contains("last.pdf"), "{line}");
            f.apply_list(view.revision);
            let saved = fs::read_to_string(&f.library).unwrap();
            assert!(!saved.contains("bdsk-file-") && !saved.contains("file="), "{saved}");
            assert!(attachment_parents(&f).is_empty());
        }
    }

    #[test]
    fn a_unicode_alternative_or_an_inconclusive_probe_cannot_keep_a_link() {
        let mut f = Fixture::new();
        fs::write(f.path("cafe\u{301}.pdf"), "unrelated").unwrap();
        fs::create_dir(f.path("paper.pdf")).unwrap();
        let path = other_folder(
            &f,
            "@book{a,title={Hill},file={café.pdf}}\n@book{b,title={Vale},file={paper.pdf}}",
        );
        let view = f.compare(read(path));
        assert!(view.lines[0].label.contains("café.pdf"));
        assert!(view.lines[1].label.contains("paper.pdf"));
        f.apply_list(view.revision);
        assert!(attachment_parents(&f).is_empty());
    }

    #[test]
    fn a_discarded_alias_cannot_take_a_chapter_with_it() {
        let mut f = Fixture::new();
        fs::write(&f.library, "@book{p,title={Atlas},doi={10.5555/atlas}}").unwrap();
        let path = f.path("other.bib");
        fs::write(
            &path,
            concat!(
                "@book{q,title={Atlas},doi={10.5555/atlas}}\n",
                "@article{r,title={Clouds},ids={p}}\n",
                "@inbook{c,title={Hill},crossref={q}}"
            ),
        )
        .unwrap();
        let view = f.compare(read(path));
        let left = f.compare(tick(
            view.revision,
            view.lines.iter().find(|l| l.label.contains("Clouds")).unwrap().id,
        ));
        assert!(left.lines.iter().any(|l| l.label.contains("Hill") && l.taken));
        f.apply_list(left.revision);
        let saved = fs::read_to_string(&f.library).unwrap();
        assert!(saved.contains("crossref={p}") && !saved.contains("Clouds"), "{saved}");
    }

    #[test]
    fn missing_parents_and_case_only_keys_offer_their_text() {
        for (ours, theirs, old, new) in [
            (
                "@article{coast,title={Sea},doi={10.5555/sea},ids={shore}}",
                "@article{coast,title={Sea},doi={10.5555/sea},ids={Shore}}",
                "Shore",
                "coast",
            ),
            (
                "@inbook{chap,title={Chapter},crossref={pa}}",
                "@book{pa,title={Coastal Studies}}",
                "pa",
                "paa",
            ),
            (
                "@article{shore,title={Sea},doi={10.5555/sea}}",
                "@article{Shore,title={Sea},doi={10.5555/sea}}",
                "Shore",
                "shore",
            ),
        ] {
            let mut f = Fixture::new();
            fs::write(&f.library, ours).unwrap();
            let path = f.path("other.bib");
            fs::write(&path, theirs).unwrap();
            let text = f.path("draft.md");
            fs::write(&text, format!("[@{old}]")).unwrap();
            let view = f.compare(read(path));
            assert!(view.choose_text.is_some(), "{old}");
            let preview = f.compare(with_text(view.revision, Some(text)));
            assert!(preview.can_apply && preview.places[0].details[1].contains(&format!("@{new}]")));
        }
    }

    #[test]
    fn selecting_a_chapter_needs_the_book_but_not_its_sibling() {
        let mut f = Fixture::new();
        let path = f.path("other.bib");
        fs::write(
            &path,
            "@book{p,title={Atlas}}\n@inbook{a,title={Hills},crossref={p}}\n@inbook{b,title={Lakes},crossref={p}}",
        )
        .unwrap();
        let view = f.compare(read(path));
        let selected = |v: &Shown| v.lines.iter().filter(|l| l.taken).map(|l| l.id).collect::<Vec<_>>();
        let one = f.compare(tick(view.revision, 2));
        assert_eq!(selected(&one), [1, 3]);
        let none = f.compare(tick(one.revision, 1));
        assert!(selected(&none).is_empty() && none.message.is_some());
        let two = f.compare(tick(none.revision, 2));
        assert_eq!(selected(&two), [1, 2]);
        assert!(two.message.is_some());
        f.apply_list(two.revision);
        let after = fs::read_to_string(f.library).unwrap();
        assert!(after.contains("Atlas") && after.contains("Hills") && !after.contains("Lakes"));
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_folder_attribute_does_not_disable_a_writable_list() {
        let mut f = Fixture::new();
        let path = f.path("other.bib");
        fs::write(&path, "@book{a,title={Hills}}").unwrap();
        let parent = f.library.parent().unwrap().to_owned();
        let original = fs::metadata(&parent).unwrap().permissions();
        let mut marked = original.clone();
        marked.set_readonly(true);
        fs::set_permissions(&parent, marked).unwrap();
        let view = f.compare(read(path));
        fs::set_permissions(&parent, original).unwrap();
        assert!(view.can_apply && view.lines[0].enabled);
    }

    #[test]
    fn a_pair_can_be_left_out_and_restored_together() {
        let mut f = Fixture::new();
        let path = f.path("pair.bib");
        fs::write(
            &path,
            "@book{a,title={Waves},related={b}}\n@book{b,title={Trees},related={a}}\n@book{c,title={Reeds}}",
        )
        .unwrap();
        let first = f.compare(read(path));
        let off = f.compare(tick(first.revision, 1));
        assert!(off.message.unwrap().contains("together"));
        assert_eq!(off.lines.iter().filter(|l| l.taken).count(), 1);
        let on = f.compare(tick(off.revision, 2));
        assert!(on.message.unwrap().contains("together") && on.lines.iter().all(|l| l.taken));
        let off = f.compare(tick(on.revision, 2));
        f.apply_list(off.revision);
        let text = fs::read_to_string(f.library).unwrap();
        assert!(text.contains("Reeds") && !text.contains("Trees") && !text.contains("Waves"));
    }

    #[test]
    fn a_cancel_after_a_tick_still_delivers_its_revision() {
        let mut f = Fixture::new();
        let path = f.path("other.bib");
        fs::write(&path, "@book{hill,title={Hill}}").unwrap();
        let first = f.compare(read(path));
        let Some(HomeResult::Card { card }) = f.run(tick(first.revision, 1)).result else {
            panic!("expected the card")
        };
        let revision = card.revision;
        let id = f.jobs.next + 1;
        f.jobs.next = id;
        f.jobs.state.recover_lock().last = Some(Job::new(
            id,
            Words(Language::default()),
            f.changes.clone(),
            false,
            false,
        ));
        let progress = Progress {
            id,
            session: Arc::downgrade(&f.jobs.state),
        };
        f.jobs.cancel(id).unwrap();
        progress.finish(Ok(HomeResult::Card { card }), |_, _| {});
        assert!(
            matches!(&f.jobs.state.recover_lock().last.as_ref().unwrap().state.result,
            Some(HomeResult::Card{card}) if card.revision==revision)
        );
        assert!(f.compare(tick(revision, 1)).can_apply);
    }

    #[test]
    fn only_definitions_are_explained_without_a_write() {
        let mut f = Fixture::new();
        let path = f.path("only.bib");
        fs::write(&path, "@string{press={North}}").unwrap();
        let view = f.compare(read(path));
        assert!(!view.can_apply && view.message.unwrap().contains("only definitions"));
        assert_eq!(fs::read_to_string(f.library).unwrap(), LIBRARY);
    }

    #[test]
    fn another_key_for_the_same_paper_can_change_just_the_text() {
        let mut f = Fixture::new();
        let ours = "@article{shore,title={Sea},doi={10.5555/sea}}";
        fs::write(&f.library, ours).unwrap();
        let path = f.path("sea.bib");
        fs::write(&path, ours.replace("shore", "coast")).unwrap();
        let text = f.path("sea.md");
        fs::write(&text, "[@coast]").unwrap();
        let view = f.compare(read(path));
        assert!(view.choose_text.is_some() && !view.can_apply);
        let proposal = f.compare(with_text(view.revision, Some(text.clone())));
        assert!(proposal.can_apply && proposal.places[0].details[1].contains("shore"));
        assert_eq!(fs::read_to_string(&text).unwrap(), "[@coast]");
        let undo = f.apply_list(proposal.revision);
        assert_eq!(fs::read_to_string(&text).unwrap(), "[@shore]");
        assert_eq!(fs::read_to_string(&f.library).unwrap(), ours);
        f.undo_list(undo);
        assert_eq!(fs::read_to_string(&text).unwrap(), "[@coast]");
    }

    #[test]
    fn a_read_only_destination_explains_why_ticks_are_off() {
        let mut f = Fixture::new();
        let path = f.path("returned.bib");
        fs::write(&path, "@book{hill,title={Hill}}").unwrap();
        let permissions = fs::metadata(&f.library).unwrap().permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&f.library, locked).unwrap();
        let view = f.compare(read(path));
        fs::set_permissions(&f.library, permissions).unwrap();
        assert!(!view.can_apply && !view.lines[0].enabled);
        assert!(view.message.unwrap().contains("can’t write"));
    }

    #[test]
    fn a_non_list_is_refused_and_an_empty_list_cannot_delete_anything() {
        let mut f = Fixture::new();
        let path = f.path("draft.txt");
        fs::write(&path, LIBRARY).unwrap();
        let refused = f.run(read(path));
        assert!(refused.result.is_none() && refused.status.contains(".bib"));
        let path = f.path("empty.bib");
        fs::write(&path, "").unwrap();
        let view = f.compare(read(path));
        assert!(view.lines.is_empty() && !view.can_apply && view.message.is_some());
        assert_eq!(view.only_yours.len(), 1);
        let change = apply(view.revision);
        assert!(f.run(change).result.is_none());
        assert_eq!(fs::read_to_string(&f.library).unwrap(), LIBRARY);
    }
}

#[test]
fn a_file_is_replaced_only_when_the_person_agreed_and_never_the_one_ibis_reads() {
    let mut f = Fixture::new();
    let item = f.rows().rows[0].item.clone();
    let out = f.path("out.bib");
    let before = fs::read(&f.library).unwrap();
    let export = |to: String, replace| HomeWork::ExportReferences {
        view: None,
        items: vec![item.clone()],
        format: HomeExportFormat::Bibtex,
        style: None,
        destination: to,
        replace,
    };
    assert_eq!(
        f.report(export(out.clone(), false)).saved.as_deref(),
        Some(out.as_str())
    );
    let first = fs::read(&out).unwrap();
    fs::write(&out, "Invented older list").unwrap();
    // It appeared after the system's window closed, so nobody agreed.
    assert!(f.run(export(out.clone(), false)).result.is_none());
    assert_eq!(fs::read(&out).unwrap(), b"Invented older list");
    assert_eq!(f.report(export(out.clone(), true)).saved.as_deref(), Some(out.as_str()));
    assert_eq!(fs::read(&out).unwrap(), first);
    let library = f.library.to_str().unwrap().to_owned();
    let refused = f.run(export(library, true));
    assert!(refused.result.is_none());
    assert!(
        refused.status.contains("Ibis reads this file itself"),
        "{}",
        refused.status
    );
    assert_eq!(fs::read(&f.library).unwrap(), before);

    // A document's own bibliography, and the document, stay too.
    let (paper, own) = (f.path("paper.md"), f.path("own.bib"));
    fs::write(&own, &before).unwrap();
    fs::write(&paper, "---\nbibliography: own.bib\n---\nAs shown [@lantern2026].\n").unwrap();
    f.report(HomeWork::CheckDocumentLocal { path: paper.clone() });
    for kept in [&own, &paper] {
        let was = fs::read(kept).unwrap();
        let refused = f.run(HomeWork::ExportDocument {
            path: paper.clone(),
            format: HomeExportFormat::Bibtex,
            style: None,
            destination: kept.clone(),
            replace: true,
        });
        assert!(
            refused.status.contains("Ibis reads this file itself"),
            "{}",
            refused.status
        );
        assert_eq!(&fs::read(kept).unwrap(), &was);
    }
}

#[test]
fn export_protects_the_bibliography_named_in_an_include() {
    let mut f = Fixture::new();
    let path = f.path("paper.tex");
    let refs = f.path("refs.bib");
    fs::write(&path, "\\input{sources}\n\\cite{lantern2026}").unwrap();
    fs::write(f.path("sources.tex"), "\\bibliography{refs}").unwrap();
    fs::write(&refs, LIBRARY).unwrap();
    f.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let export = |destination| HomeWork::ExportDocument {
        path: path.clone(),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination,
        replace: true,
    };
    let refused = f.run(export(refs.clone()));
    assert!(
        refused.status.contains("Ibis reads this file itself"),
        "{}",
        refused.status
    );
    assert_eq!(fs::read(&refs).unwrap(), LIBRARY.as_bytes());
    let out = f.path("other.bib");
    fs::write(&out, "Older list").unwrap();
    assert_eq!(f.report(export(out.clone())).saved, Some(out));
}

#[test]
fn export_protects_the_typst_root_bibliography_from_a_nested_chapter() {
    let mut f = Fixture::new();
    let path = f.path("paper.typ");
    fs::create_dir(f.path("chapters")).unwrap();
    fs::write(&path, "#include \"chapters/one.typ\"\n@lantern2026").unwrap();
    fs::write(f.path("chapters/one.typ"), r#"#bibliography("/refs.bib")"#).unwrap();
    let refs = f.path("refs.bib");
    let other = f.path("chapters/refs.bib");
    for file in [&refs, &other] {
        fs::write(file, "Older list").unwrap();
    }
    f.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let export = |destination| HomeWork::ExportDocument {
        path: path.clone(),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination,
        replace: true,
    };
    let refused = f.run(export(refs.clone()));
    assert!(
        refused.status.contains("Ibis reads this file itself"),
        "{}",
        refused.status
    );
    assert_eq!(fs::read(&refs).unwrap(), b"Older list");
    assert_eq!(f.report(export(other.clone())).saved, Some(other));
}

#[test]
fn export_protects_existing_bibliographies_for_computed_includes() {
    for (name, text) in [
        ("paper.tex", r"\input{\chapters/sources} \cite{lantern2026}"),
        ("paper.tex", r"\import{chapters/}{sources} \cite{lantern2026}"),
        ("paper.tex", r"\cite{lantern2026} \cite{unfinished \input{sources}"),
        ("paper.typ", "#if true { include \"one.typ\" }\n@lantern2026"),
        ("paper.typ", "#for ch in chapters { include ch }\n@lantern2026"),
        ("paper.typ", "#include filename\n@lantern2026"),
        ("paper.typ", "#{ include \"chapter.typ\" }\n@lantern2026"),
        ("paper.typ", "#import \"template.typ\": article\n@lantern2026"),
    ] {
        let mut f = Fixture::new();
        let path = f.path(name);
        fs::write(&path, text).unwrap();
        f.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let out = f.path("refs.bib");
        fs::write(&out, "Older list").unwrap();
        let refused = f.run(HomeWork::ExportDocument {
            path,
            format: HomeExportFormat::Bibtex,
            style: None,
            destination: out.clone(),
            replace: true,
        });
        assert!(
            refused.status.contains("Ibis reads this file itself"),
            "{text}: {}",
            refused.status
        );
        assert_eq!(fs::read(&out).unwrap(), b"Older list");
    }
}

#[test]
fn export_protects_existing_bibliographies_when_an_include_is_unread() {
    let mut f = Fixture::new();
    let path = f.path("paper.tex");
    fs::write(&path, "\\input{sources}\n\\cite{lantern2026}").unwrap();
    fs::write(f.path("sources.tex"), "\\input{missing}").unwrap();
    f.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let export = |destination| HomeWork::ExportDocument {
        path: path.clone(),
        format: HomeExportFormat::Bibtex,
        style: None,
        destination,
        replace: true,
    };
    for name in ["refs.bib", "refs.JSON", "refs.yaml", "refs.yml", "refs.ris"] {
        let out = f.path(name);
        fs::write(&out, "Older list").unwrap();
        let refused = f.run(export(out.clone()));
        assert!(
            refused.status.contains("Ibis reads this file itself"),
            "{}",
            refused.status
        );
        assert_eq!(fs::read(&out).unwrap(), b"Older list");
    }
    let new = f.path("new.bib");
    assert_eq!(f.report(export(new.clone())).saved, Some(new));
}

#[test]
fn manuscript_guard_rechecks_the_rename() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let library = fixture.path("named.bib");
    let original = "---\nbibliography: named.bib\n---\n[@lam]";
    fs::write(&path, original).unwrap();
    for changed in [
        "@book{lamp,title={North}}\n@book{lam,title={South}}",
        "@book{lamp,title={North}}\n@book{lab,title={South}}",
        "@book{lamp,title={South}}",
        "@book{lamp,title={North}}\n@book{lamp,title={South}}",
    ] {
        fs::write(&library, "@book{lamp,title={North}}").unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        fs::write(&library, changed).unwrap();
        let denied = fixture.run(HomeWork::Offered {
            offer: offer(fix(&report)),
        });
        assert!(denied.result.is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}

#[test]
fn a_mistyped_key_on_the_second_line_of_a_citation_is_corrected() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.tex");
    fs::write(
        fixture.path("named.bib"),
        "@book{vale2026,title={South}}\n@book{lantern2025,title={North}}",
    )
    .unwrap();
    let text = "\\addbibresource{named.bib}\nAs shown \\autocite{vale2026,\n  lanternn2025}.\n";
    fs::write(&path, text).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    fixture.report(HomeWork::Offered {
        offer: offer(fix(&report)),
    });
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        text.replace("lanternn2025", "lantern2025")
    );
}

#[cfg(unix)]
fn run_pages(fixture: &mut Fixture, work: HomeWork) -> HomeJobState {
    let program = PathBuf::from(fixture.path("invented-ibis"));
    let job = fixture
        .jobs
        .start(
            HomeStartRequest {
                language: Language::default(),
                library_file: Some(fixture.library.to_str().unwrap().into()),
                work,
            },
            move || Ok(Fixture::engine()?.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program))),
            fixture.settings.clone(),
            fixture.changes.clone(),
        )
        .unwrap();
    fixture.wait_for(job.id, |state| !state.running)
}

#[cfg(unix)]
fn page_report(job: HomeJobState) -> HomeReport {
    match job.result {
        Some(HomeResult::Report { report }) => report,
        _ => panic!("{}", job.status),
    }
}

#[cfg(unix)]
fn checked_pages() -> (Fixture, HomeOffer) {
    use std::os::unix::fs::PermissionsExt;
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{lantern2026, title={An Invented Lantern}, year={2026}, file={exhibit.pdf}}\n",
    )
    .unwrap();
    fs::write(fixture.path("exhibit.pdf"), "%PDF-1.7\n").unwrap();
    let program = PathBuf::from(fixture.path("invented-ibis"));
    fs::write(
        &program,
        r#"#!/bin/sh
cat >/dev/null
printf '%s' '{"read":{"pages":2,"labels":["11","12"],"text":["Lanterns guide every ship home.","The tide turns at dawn here."]}}'
"#,
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let path = fixture.path("brief.md");
    let draft = "\"Lanterns guide every ship\" [@lantern2026, p. 8].\n\n\
                 \"The tide turns at dawn\" [@lantern2026, p. 9].\n\nPlain [@lantern2026, p. 9].\n";
    fs::write(&path, draft).unwrap();
    let checked = page_report(run_pages(&mut fixture, HomeWork::CheckDocument { path }));
    let action = checked
        .actions
        .iter()
        .find(|action| action.label_id == "home-pages-review")
        .expect("no review is offered");
    (fixture, offer(action))
}

#[cfg(unix)]
#[test]
fn page_review_is_available_even_when_the_first_check_agrees() {
    let (mut fixture, _) = checked_pages();
    let path = fixture.path("brief.md");
    fs::write(&path, "\"Lanterns guide every ship\" [@lantern2026, p. 11].").unwrap();
    let checked = page_report(run_pages(&mut fixture, HomeWork::CheckDocument { path }));
    assert!(
        checked
            .actions
            .iter()
            .any(|action| action.label_id == "home-pages-review")
    );
}

#[cfg(unix)]
#[test]
fn a_moved_page_is_saved_only_when_it_is_ticked_in_the_review_on_screen() {
    let (mut fixture, action) = checked_pages();
    let path = fixture.path("brief.md");
    let draft = fs::read_to_string(&path).unwrap();
    let save = |offer, chosen: &[&str], destination: &str| HomeWork::SaveCorrections {
        offer,
        chosen: chosen.iter().map(|id| (*id).to_owned()).collect(),
        destination: destination.to_owned(),
        replace: false,
    };
    let copy = fixture.path("brief-pages.md");
    // The check's own offer is not a review.
    let early = run_pages(&mut fixture, save(action, &["0123456789abcdef"], &copy));
    assert_eq!(early.status, Words(Language::default()).get("home-report-changed"));

    let review = page_report(run_pages(&mut fixture, HomeWork::Offered { offer: action }));
    assert_eq!(review.findings.len(), 1);
    let corrections = review.corrections.unwrap();
    assert_eq!(corrections.file.basename, "brief-pages");
    assert_eq!(corrections.rows.len(), 2);
    assert_eq!(corrections.rows[1].line.after, "[@lantern2026, p. 12]");
    let chosen = [corrections.rows[1].id.as_str()];
    let saved = page_report(run_pages(&mut fixture, save(corrections.offer, &chosen, &copy)));
    assert_eq!(saved.saved.as_deref(), Some(copy.as_str()));
    assert_eq!(fs::read_to_string(&copy).unwrap(), draft.replacen("p. 9", "p. 12", 1));
    assert_eq!(fs::read_to_string(&path).unwrap(), draft);

    // The review stays on screen after a save, and ends with the text it read.
    fs::write(&path, format!("{draft}More.\n")).unwrap();
    let other = fixture.path("later.md");
    let stale = run_pages(&mut fixture, save(corrections.offer, &chosen, &other));
    assert_eq!(stale.status, Words(Language::default()).get("home-pages-changed"));
    assert!(!Path::new(&other).exists());
}

#[cfg(unix)]
#[test]
fn page_corrections_never_replace_an_existing_destination() {
    use std::os::unix::fs::symlink;

    let (mut fixture, offer) = checked_pages();
    let review = page_report(run_pages(&mut fixture, HomeWork::Offered { offer }));
    let corrections = review.corrections.unwrap();
    let file = fixture.path("notes.md");
    let link = fixture.path("link.md");
    let dangling = fixture.path("dangling.md");
    let absent = fixture.path("absent.md");
    fs::write(&file, "Keep these notes.").unwrap();
    symlink(&file, &link).unwrap();
    symlink(&absent, &dangling).unwrap();

    for destination in [&file, &link, &dangling] {
        let refused = run_pages(
            &mut fixture,
            HomeWork::SaveCorrections {
                offer: corrections.offer,
                chosen: vec![corrections.rows[0].id.clone()],
                destination: destination.clone(),
                replace: true,
            },
        );
        assert_eq!(
            refused.status,
            Words(Language::default()).get("home-finish-destination")
        );
        assert!(refused.result.is_none());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "Keep these notes.");
    assert_eq!(fs::read_link(link).unwrap(), Path::new(&file));
    assert_eq!(fs::read_link(dangling).unwrap(), Path::new(&absent));
    assert!(!Path::new(&absent).exists());
}

#[test]
fn a_checked_document_asks_for_another_look_once_per_save() {
    let mut fixture = Fixture::new();
    let bib = fixture.path("own.bib");
    let path = fixture.path("draft.md");
    let entry = |key: &str| format!("@book{{{key}, title={{Invented Lamps}}, year={{2020}}}}\n");
    fs::write(&bib, entry("lamps")).unwrap();
    fs::write(&path, "---\nbibliography: own.bib\n---\n\nSee [@lamps; @harbour].\n").unwrap();
    let changes = fixture.changes.clone();
    // Without a watcher nothing is promised, so there is nothing to see here.
    let seen = |fixture: &mut Fixture| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(path) = fixture.jobs.outdated(&changes) {
                return Some(path);
            }
            if Instant::now() > deadline {
                return None;
            }
            let _ = fixture.ready.recv_timeout(Duration::from_millis(100));
        }
    };
    let report = fixture.report(HomeWork::CheckDocument { path: path.clone() });
    assert_eq!(report.findings.len(), 1);
    assert_eq!(fixture.jobs.outdated(&changes), None);

    fs::write(&bib, entry("lamps") + &entry("harbour")).unwrap();
    assert_eq!(seen(&mut fixture).as_ref(), Some(&path));
    assert_eq!(fixture.jobs.outdated(&changes), None);
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert!(report.findings.is_empty(), "{}", report.message);

    fs::write(&path, "---\nbibliography: own.bib\n---\n\nSee [@lamps; @absent].\n").unwrap();
    assert_eq!(seen(&mut fixture).as_ref(), Some(&path));
    fixture.jobs.clear();
    fs::write(&path, "Closed.\n").unwrap();
    assert_eq!(fixture.jobs.outdated(&changes), None);
}

#[test]
fn missing_pdfs_stand_in_one_line_that_counts_for_nothing() {
    let mut fixture = Fixture::new();
    let bib = fixture.path("own.bib");
    let path = fixture.path("draft.md");
    fs::write(fixture.path("lamps.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
    let entry = |key: &str, more: &str| format!("@book{{{key}, title={{Invented {key}}}, year={{2020}}{more}}}\n");
    fs::write(
        &path,
        "---\nbibliography: own.bib\n---\n\nSee [@lamps; @harbour; @kites].\n",
    )
    .unwrap();

    // Someone who keeps no PDFs here hears nothing of them.
    let plain = ["lamps", "harbour", "kites"].map(|key| entry(key, "")).concat();
    fs::write(&bib, plain).unwrap();
    let report = fixture.report(HomeWork::CheckDocument { path: path.clone() });
    assert!(report.findings.is_empty(), "{}", report.message);

    let with_one = entry("lamps", ", file={lamps.pdf}") + &entry("harbour", "") + &entry("kites", "");
    fs::write(&bib, with_one).unwrap();
    let report = fixture.report(HomeWork::CheckDocument { path });
    let [finding] = report.findings.as_slice() else {
        panic!("{}", report.message)
    };
    assert_eq!(
        finding.text.replace(['\u{2068}', '\u{2069}'], ""),
        "No PDF for 2 references: harbour, kites"
    );
    assert!(finding.place.is_none() && finding.action.is_none());
    assert!(!report.message.contains("attention"), "{}", report.message);
    let review = report.tools.unwrap().review;
    assert!(!matches!(review.primary.kind, ReviewKind::ReviewNext));
    assert_eq!(review.evidence.len(), 1);
}

#[test]
fn an_offline_check_keeps_what_crossref_said_before() {
    let mut fixture = Fixture::new();
    let bib = fixture.path("own.bib");
    let path = fixture.path("draft.md");
    fs::write(
        &bib,
        "@article{lamps, title={Invented Lamps}, year={2020}, doi={10.5555/Lamps}}\n",
    )
    .unwrap();
    fs::write(&path, "---\nbibliography: own.bib\n---\n\nSee [@lamps].\n").unwrap();
    crate::online::status::update(&fixture.settings, |kept| {
        let entry = kept.dois.entry("10.5555/lamps".into()).or_default();
        entry.retraction_checked = Some(crate::online::status::now());
        entry.retraction = Some(crate::online::RetractionStatus::UpdatesListed);
        entry.updates = vec![crate::online::WorkUpdate {
            kind: crate::online::UpdateKind::Retracted,
            is_notice: false,
            related_doi: None,
        }];
    });
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let [finding] = report.findings.as_slice() else {
        panic!("{}", report.message)
    };
    assert!(matches!(finding.kind, HomeFindingKind::Retraction));
    assert!(finding.text.contains("retraction"), "{}", finding.text);
}

fn marked(library: &str, name: &str, text: &str) -> (Fixture, String, HomeReport) {
    let mut fixture = Fixture::new();
    fs::write(&fixture.library, library).unwrap();
    let path = fixture.path(name);
    fs::write(&path, text).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    (fixture, path, report)
}

const LANTERNS: &str = "@book{rivera2024, author={Rivera, Ari}, title={Marsh maps}, year={2024}}
@book{vale2019, author={Vale, Emery}, title={Estuary lanterns}, year={2019}}
@book{quill2019, author={Quill, Sam}, title={Estuary lanterns}, year={2019}}";

#[test]
fn a_clear_mark_is_filled_in_one_press_with_undo() {
    for (name, text, after) in [
        (
            "draft.md",
            "\u{feff}Kept [@vale2019].\r\nIt floods [cite: Rivera, marsh maps, p. 42] often.\r\n",
            "\u{feff}Kept [@vale2019].\r\nIt floods [@rivera2024, p. 42] often.\r\n",
        ),
        (
            "draft.tex",
            "A \\parencite{vale2019}.\nIt floods [cite: Rivera marsh maps].\n",
            "A \\parencite{vale2019}.\nIt floods \\parencite{rivera2024}.\n",
        ),
        (
            "draft.typ",
            "It floods [cite: Rivera marsh maps; Vale estuary lanterns].\n",
            "It floods @rivera2024 @vale2019.\n",
        ),
    ] {
        let (mut fixture, path, report) = marked(LANTERNS, name, text);
        let action = fix(&report);
        assert_eq!(action.label, "Fill In", "{name}");
        let line = action.line.as_ref().unwrap();
        assert!(line.before.contains("[cite: Rivera") && line.after.contains("rivera2024"));
        let offer = offer(action);
        let filled = fixture.report(HomeWork::Offered { offer });
        assert_eq!(fs::read_to_string(&path).unwrap(), after);
        assert!(!filled.findings.iter().any(|finding| finding.text.contains("fill in")));
        let undo = filled.undo.unwrap();
        let undone = fixture.report(HomeWork::UndoRename { change: undo.change });
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(fix(&undone).label, "Fill In");
    }
}

#[test]
fn an_unclear_mark_shows_its_matches_and_a_search() {
    let text = "One [cite: estuary lanterns; Rivera marsh maps, p. 4].\n";
    let (mut fixture, path, report) = marked(LANTERNS, "draft.md", text);
    let choose = fix(&report);
    assert!(choose.line.is_none());
    let asked = fixture.report(HomeWork::Offered { offer: offer(choose) });
    assert_eq!(asked.findings.len(), 2);
    let form = asked.form.unwrap();
    assert_eq!(form.fields[0].value, "estuary lanterns; Rivera marsh maps, p. 4");
    let quill = asked.findings.iter().find(|row| row.text.contains("Quill")).unwrap();
    // The other reference is clear, so this one press writes both.
    let line = quill.action.as_ref().unwrap().line.as_ref().unwrap();
    assert_eq!(line.after, "One [@quill2019; @rivera2024, p. 4].");

    // Other words find another reference for the same mark.
    let searched = fixture.report(HomeWork::Answered {
        offer: form.offer,
        values: vec![RecordValue {
            id: form.fields[0].id.clone(),
            value: "Vale".into(),
        }],
    });
    let vale = searched.findings[0].action.as_ref().unwrap();
    let vale = offer(vale);
    // The document changed on screen since: nothing is written over it.
    fs::write(&path, format!("New.\n{text}")).unwrap();
    let job = fixture.run(HomeWork::Offered { offer: vale });
    assert!(job.result.is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("New.\n{text}"));
}

#[test]
fn a_mark_no_reference_matches_can_still_be_searched() {
    let (mut fixture, _, report) = marked(LANTERNS, "draft.md", "One [cite: bananas] and [cite:].\n");
    assert_eq!(report.findings.len(), 2);
    let asked = fixture.report(HomeWork::Offered {
        offer: offer(fix(&report)),
    });
    assert!(asked.findings.is_empty() && asked.form.is_some());
}

/// A reference only the open library has goes into the document's own file next.
#[test]
fn a_mark_can_name_a_reference_the_documents_file_lacks() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.library, LANTERNS).unwrap();
    fs::write(
        fixture.path("own.bib"),
        "@book{moss2020, author={Moss, Tern}, title={Mirrors}, year={2020}}",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    fs::write(
        &path,
        "---\nbibliography: own.bib\n---\nOne [cite: Rivera marsh maps].\n",
    )
    .unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let filled = fixture.report(HomeWork::Offered {
        offer: offer(fix(&report)),
    });
    assert!(fs::read_to_string(&path).unwrap().ends_with("One [@rivera2024].\n"));
    assert!(matches!(fixture.target(fix(&filled)), Target::Add { .. }));
}

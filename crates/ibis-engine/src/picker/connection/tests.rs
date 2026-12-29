use super::*;
use crate::{preview::PreviewTarget, request::ItemSelector};
use ibis_core::contract::preview::PreviewReply;
use ibis_core::contract::settings::{Preference, PreferenceValue, SettingsChangeRequest};
use serde_json::json;

mod document_library;

#[test]
fn the_settings_window_asks_zotero_without_a_library_of_its_own() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    crate::write::serve_zotero(|line, _| {
        assert_eq!(line, "GET /api/", "Settings only asks which Zotero this is");
        (200, 1, json!(null))
    });
    crate::write::allow_in_zotero(false);
    let home = crate::test_support::TestHome::new().unwrap();
    let settings = home.path().join("settings.json");
    std::fs::write(&settings, r#"{"library":{"zotero":"user"}}"#).unwrap();
    let owner = Arc::new(Owner::open(settings.clone()));
    let services = Services {
        engine: &|| Ok(Engine::with_zotero_port(server.port)?.without_file_watches()),
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(|_| {}),
    };
    let mut window = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
    let answer = window.answer(
        ShellMethod::SettingsChange,
        &json!({"operation":"ask-zotero"}),
        Instant::now(),
        |_| unreachable!(),
    );
    assert!(matches!(answer, Ok(Turned::Reply(Ok(_)))));
    assert!(crate::write::allow_in_zotero(true), "Zotero was asked");
}

/// A save makes the read that is going on out of date. What was added in Zotero
/// meanwhile must not wait for the next visit.
#[test]
fn a_read_that_a_save_made_out_of_date_is_done_again() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    let home = crate::test_support::TestHome::new().unwrap();
    let settings = home.path().join("settings.json");
    std::fs::write(&settings, r#"{"library":{"zotero":"user"}}"#).unwrap();
    let owner = Arc::new(Owner::open(settings.clone()));
    let (send, loaded) = std::sync::mpsc::channel();
    let services = Services {
        engine: &|| Ok(Engine::with_zotero_port(server.port)?.without_file_watches()),
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
    };
    let mut picker = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
    let call = |picker: &mut Connection, method, args| match picker
        .answer(method, &args, Instant::now(), |_| unreachable!())
        .unwrap()
    {
        Turned::Reply(result) => result.unwrap(),
        _ => unreachable!(),
    };
    call(&mut picker, ShellMethod::Open, json!({"language":"en-US"}));
    let read = loaded.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    picker.complete_library(read).unwrap();
    let mut search = |query: &str| {
        let intent = PickerIntent::Type { query: query.into() };
        call(&mut picker, ShellMethod::Act, json!(intent));
        picker.finish_check();
        let found = picker.found.lock().unwrap().take();
        picker.check = None;
        *picker.found.lock().unwrap() = Some((SystemTime::now(), Found::Retired));
        found.is_some()
    };
    search("a");
    assert!(search("at"), "Zotero was not read again");
}

#[test]
fn open_pdf_uses_the_explicit_picker_publication_without_a_reader_file_argument() {
    let home = crate::test_support::TestHome::new().unwrap();
    let settings = home.path().join("settings.json");
    let owner = Arc::new(Owner::open(settings.clone()));
    let file = home.path().join("picker.bib");
    let pdf = home.path().join("atlas.pdf");
    std::fs::write(&file, "@book{atlas,title={Island Atlas},file={:atlas.pdf:PDF}}").unwrap();
    std::fs::write(&pdf, b"%PDF-1.7\ninvented").unwrap();
    let (send, loaded) = std::sync::mpsc::channel();
    let services = Services {
        engine: &|| Ok(Engine::new()?.without_file_watches()),
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
    };
    let mut picker = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
    let call = |picker: &mut Connection, method, args| match picker
        .answer(method, &args, Instant::now(), |_| unreachable!())
        .unwrap()
    {
        Turned::Reply(result) => result.unwrap(),
        _ => unreachable!(),
    };
    call(&mut picker, ShellMethod::Open, json!({"language":"en-US","file":file}));
    picker
        .complete_library(loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
        .unwrap();
    let state: PickerState = serde_json::from_value(call(
        &mut picker,
        ShellMethod::Act,
        json!(PickerIntent::Type { query: "Atlas".into() }),
    ))
    .unwrap();
    let item = state.screen.sections[0].rows[0].id.clone();
    picker
        .preview_turn(true, |_, cx| {
            assert!(cx.picker.is_some());
            assert!(
                cx.library.is_none(),
                "an attachment must not reload the explicit file as the saved library"
            );
            assert_eq!(cx.links.selection, Some(Selection::file(file)));
            let target = PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: None,
            };
            let (source, _, _) = cx.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
            assert_eq!(source.reference, Some(item));
            assert_eq!(source.path.canonicalize().unwrap(), pdf.canonicalize().unwrap());
            Ok(PreviewReply::Empty {})
        })
        .unwrap();
}

/// Libraries in a home of their own, and what every picker opened there shares.
struct Switching {
    home: crate::test_support::TestHome,
    settings: PathBuf,
    owners: Box<dyn Fn(PathBuf) -> Arc<Owner> + Sync>,
    histories: Histories,
    problems: Problems,
    checks: Checks,
    send: std::sync::mpsc::Sender<LibraryCompletion>,
    loaded: std::sync::mpsc::Receiver<LibraryCompletion>,
}

impl Switching {
    fn new() -> Self {
        let home = crate::test_support::TestHome::new().unwrap();
        let settings = home.path().join("settings.json");
        let owner = Arc::new(Owner::open(settings.clone()));
        let (send, loaded) = std::sync::mpsc::channel();
        Self {
            home,
            settings,
            owners: Box::new(move |_| owner.clone()),
            histories: Histories::default(),
            problems: Problems::default(),
            checks: Checks::default(),
            send,
            loaded,
        }
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.home.path().join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }

    /// A picker as an app that just started has it.
    fn picker(&self) -> Switcher<'_> {
        let send = self.send.clone();
        let services = Services {
            engine: &|| Ok(Engine::new()?.without_file_watches()),
            settings: &*self.owners,
            histories: &self.histories,
            problems: &self.problems,
            checks: &self.checks,
            wake_changes: Arc::new(|| {}),
            library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
        };
        let picker = Connection::new(services, Access::Private { paste: false }, self.settings.clone()).unwrap();
        Switcher {
            picker,
            loaded: &self.loaded,
        }
    }
}

struct Switcher<'a> {
    picker: Connection<'a>,
    loaded: &'a std::sync::mpsc::Receiver<LibraryCompletion>,
}

impl Switcher<'_> {
    fn call(&mut self, method: ShellMethod, args: Value) -> Value {
        self.reply(method, args).unwrap()
    }

    fn reply(&mut self, method: ShellMethod, args: Value) -> Result<Value, ShellError> {
        match self
            .picker
            .answer(
                method,
                &args,
                Instant::now() + Duration::from_secs(5),
                |_| unreachable!(),
            )
            .unwrap()
        {
            Turned::Reply(result) => result,
            _ => unreachable!(),
        }
    }

    /// As each app opens it, while loading and when read.
    fn open(&mut self, reload: bool) -> (PickerState, PickerOpenResult) {
        self.open_with(json!({"language":"en-US","resume":true,"summoned":!reload,"reload":reload}))
    }

    fn open_with(&mut self, request: Value) -> (PickerState, PickerOpenResult) {
        let reply = self.call(ShellMethod::Open, request);
        let opening: PickerOpenResult = serde_json::from_value(reply.clone()).unwrap();
        let opened = if opening.libraries[0].condition == PickerLibraryCondition::Loading {
            let read = self.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            self.picker.complete_library(read).unwrap()
        } else {
            serde_json::from_value(reply).unwrap()
        };
        (opening.state, opened)
    }

    fn act(&mut self, intent: PickerIntent) -> PickerState {
        serde_json::from_value(self.call(ShellMethod::Act, json!(intent))).unwrap()
    }

    fn choose(&mut self, file: &str) {
        let request = ibis_core::contract::settings::SettingsChangeRequest::ChooseFile { file: file.to_owned() };
        self.call(ShellMethod::SettingsChange, json!(request));
    }
}

#[test]
fn failed_shared_bib_reload_keeps_citing_and_reports_the_failure() {
    let rig = Switching::new();
    let bib: settings::SharedBib = "https://group.example/refs.bib".parse().unwrap();
    let saved = json!({"library":{"shared-bib":bib},"online_actions":false,"show_tips":false});
    std::fs::write(&rig.settings, saved.to_string()).unwrap();
    let cache = rig.home.path().join("shared-bib");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(
        cache.join(format!("{}.bib", bib.digest().as_str())),
        "@book{atlas, title={Island Atlas}, author={Vale, Ana}, year={2026}}",
    )
    .unwrap();
    let mut picker = rig.picker();
    let (_, opened) = picker.open(true);
    assert!(opened.libraries[0].condition == PickerLibraryCondition::Ready);
    let notice = opened.state.screen.notice.unwrap();
    assert_eq!(notice.status.unwrap().cause, PickerProblemKind::LibraryRefreshFailed);
    assert_eq!(
        picker.picker.retained_failure.unwrap().reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    let search = picker.act(PickerIntent::Type { query: "Atlas".into() });
    assert_eq!(search.screen.sections[0].rows.len(), 1);
}

#[test]
fn the_entry_count_precedes_the_tip_and_leaves_on_typing() {
    for tips in [true, false] {
        let rig = Switching::new();
        let file = rig.file(
            "invented.csv",
            "type,title,author,issued\nbook,Island Atlas,Vale,2026\nbook,Delta,Vale,2026,extra\n",
        );
        let saved = json!({"show_tips":tips});
        std::fs::write(&rig.settings, saved.to_string()).unwrap();
        let mut picker = rig.picker();
        let opened = picker.open_with(json!({"language":"en-US","file":file})).1.state;
        let notice = opened.screen.notice.unwrap();
        assert_eq!(notice.status.unwrap().cause, PickerProblemKind::LibraryWarnings);
        assert_eq!(notice.text, crate::health::entries_to_check(Language::English, 1));
        let check = PickerActionId::CheckLibrary;
        assert_eq!(notice.command, Some(check));
        let action = opened.screen.actions.iter().find(|a| a.id == check).unwrap();
        assert!(action.enabled && action.keys.is_empty());
        assert_eq!(notice.action_label.as_deref(), Some("Check Library"));
        assert_eq!(action.label, "Check Library");
        let typed = picker.act(PickerIntent::Type { query: "Atlas".into() });
        assert!(typed.screen.notice.is_none());
        assert!(typed.screen.actions.iter().all(|a| a.id != check));
    }
}

#[test]
fn turning_tips_off_keeps_the_empty_picker_quiet() {
    let rig = Switching::new();
    coast(&rig, json!({"show_tips":false}));
    let mut picker = rig.picker();
    let opened = picker.open(false).1.state;
    assert!(opened.screen.notice.is_none());
    assert!(opened.screen.empty_search_hint.is_none());
}

fn keys_shown(opening: u64) -> PickerIntent {
    PickerIntent::NoticeFeedback {
        opening,
        prompt: NoticePrompt::FirstKeysTip,
        feedback: NoticeFeedback::Shown,
    }
}

#[test]
fn only_skipping_practice_teaches_the_keys_for_three_visible_openings() {
    for (practiced, tips) in [
        (Some(false), true),
        (Some(true), true),
        (None, true),
        (Some(false), false),
    ] {
        let rig = Switching::new();
        coast(&rig, json!({"show_tips": tips}));
        if let Some(practiced) = practiced {
            rig.picker().call(
                ShellMethod::SettingsChange,
                json!({
                    "operation": "finish-welcome", "place": "word", "practiced": practiced
                }),
            );
        }
        for opening in 1..=4 {
            let mut picker = rig.picker();
            let state = picker.open(false).1.state;
            let teaches = practiced == Some(false) && tips && opening <= 3;
            let hint = state.screen.empty_search_hint;
            assert_eq!(
                hint.is_some(),
                teaches,
                "practice {practiced:?}, tips {tips}, opening {opening}"
            );
            if let Some(hint) = hint {
                assert!(hint.text.contains(if cfg!(target_os = "macos") {
                    "Shift+Return"
                } else {
                    "Shift+Enter"
                }));
                assert!(state.screen.notice.is_none());
                let shown = picker.act(keys_shown(hint.opening));
                assert_eq!(shown.screen.empty_search_hint.unwrap().text, hint.text);
                assert!(picker.reply(ShellMethod::Act, json!(keys_shown(hint.opening))).is_err());
                let resumed = picker.open_with(json!({"language":"en-US","resume":true,"summoned":false}));
                let again = resumed.1.state.screen.empty_search_hint.unwrap();
                assert_eq!((again.opening, again.text), (hint.opening, hint.text));
                // An explicit reload takes the notice slot without counting as a new summon.
                let reloaded = picker.open(true).1.state.screen;
                assert!(
                    reloaded
                        .notice
                        .is_some_and(|notice| notice.text.starts_with("Reloaded "))
                );
                assert!(reloaded.empty_search_hint.is_none());
                assert!(type_in(&mut picker, "Vale").screen.empty_search_hint.is_none());
            }
        }
    }
}

#[test]
fn rapid_reopens_under_a_copy_receipt_do_not_spend_the_key_reminder() {
    let rig = Switching::new();
    coast(&rig, json!({"show_copy_receipt":true}));
    let mut picker = rig.picker();
    picker.call(
        ShellMethod::SettingsChange,
        json!({"operation":"finish-welcome","place":"word","practiced":false}),
    );
    let first = picker.open(false).1.state.screen.empty_search_hint.unwrap();
    let typed = type_in(&mut picker, "Vale");
    assert!(typed.screen.empty_search_hint.is_none());
    let request = delivery_request(&typed);
    deliver_request(&mut picker, &typed, &request);
    picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":request["delivery"],"effect":{"outcome":"copied","reason":null}}),
    );
    // The Mac acknowledges the visible reminder after the write, even though typing hid it.
    picker.act(keys_shown(first.opening));
    for _ in 0..3 {
        let screen = picker.open(false).1.state.screen;
        assert!(matches!(screen.notice.unwrap().kind, PickerNoticeKind::Copy));
        assert!(screen.empty_search_hint.is_none());
    }
    assert!(
        picker
            .reply(ShellMethod::Act, json!(keys_shown(first.opening)))
            .is_err()
    );

    // A new shell has no pending receipt. A reply overtaken by typing never reached the screen.
    let mut picker = rig.picker();
    for _ in 0..3 {
        assert!(picker.open(false).1.state.screen.empty_search_hint.is_some());
        type_in(&mut picker, "Vale");
        type_in(&mut picker, "");
    }
    for _ in 0..2 {
        let hint = picker.open(false).1.state.screen.empty_search_hint.unwrap();
        picker.act(keys_shown(hint.opening));
    }
    let after = picker.open(false).1.state.screen;
    assert!(after.empty_search_hint.is_none());
    assert!(matches!(after.notice.unwrap().kind, PickerNoticeKind::Tip));
}

#[test]
fn waiting_additions_reach_a_separate_picker_before_the_daily_tip() {
    use ibis_core::contract::system_actions::{AiAdditionDecision, SystemReferenceChange};

    let rig = Switching::new();
    let file = rig.file("books.bib", "@book{atlas,title={Island Atlas},author={Vale, Ann}}");
    let saved = json!({"library":{"bibtex":file},"online_actions":false});
    std::fs::write(&rig.settings, saved.to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let fields = json!({
        "type":"article-journal", "title":"Quiet signals",
        "author":[{"family":"Vale"}], "issued":{"date-parts":[[2024]]}
    });
    let proposal = picker
        .picker
        .engine
        .add_from_ai(
            &rig.settings,
            Some("codex"),
            "Codex",
            crate::write::AddReference::Library {
                library: None,
                identifier: None,
                fields: fields.as_object().unwrap().clone(),
            },
            &Cancellation::default(),
        )
        .unwrap();
    let mut desktop = rig.picker();
    desktop.call(ShellMethod::ChangesSubscribe, json!({"desktop":true}));
    let review = PickerActionId::ReviewAiAdditions;
    for _ in 0..3 {
        let state = picker.open(false).1.state;
        let notice = state.screen.notice.unwrap();
        assert_eq!(notice.text, "One request from an AI app awaits review");
        assert_eq!(notice.command, Some(review));
        let action = state.screen.actions.iter().find(|a| a.id == review).unwrap();
        assert!(action.keys.is_empty());
    }
    let found = picker.act(PickerIntent::Type { query: "Atlas".into() });
    assert_eq!(found.screen.notice.unwrap().command, Some(review));
    desktop.call(
        ShellMethod::SystemReferenceChange,
        json!(SystemReferenceChange::ReviewAiAddition {
            decision: AiAdditionDecision::DontAdd { id: proposal.id },
        }),
    );
    let cleared = picker.act(PickerIntent::Type { query: String::new() });
    assert!(cleared.screen.actions.iter().all(|a| a.id != review));
    let reopened = picker.open(false).1.state;
    assert!(reopened.screen.notice.unwrap().kind == PickerNoticeKind::Tip);
    let typed = picker.act(PickerIntent::Type { query: "Atlas".into() });
    assert!(typed.screen.notice.is_none());
}

fn cited(state: &PickerState) -> Vec<(String, Option<String>)> {
    let added = state.citation.iter().filter(|entry| entry.added);
    added
        .map(|entry| (entry.row.title.clone(), entry.note.clone()))
        .collect()
}

#[test]
fn picker_offers_every_document_format_the_library_checks() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    picker.choose(&rig.file("atlas.bib", "@book{atlas,title={Island Atlas}}"));
    let (_, opened) = picker.open(false);
    assert_eq!(opened.document_extensions, crate::home::document::EXTENSIONS);
}

#[test]
fn a_citation_waits_in_the_library_it_was_collected_in() {
    for recent_citations in [true, false] {
        let rig = Switching::new();
        let harbour =
            "@book{atlas,title={Island Atlas},author={Vale, Ann}}\n@book{tide,title={Tide Tables},author={Moss, Cy}}";
        let first = rig.file("harbour.bib", harbour);
        let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
        let saved = json!({"library":{"bibtex":first},"recent_citations":recent_citations});
        std::fs::write(&rig.settings, saved.to_string()).unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let mut collect = |query: &str| {
            picker.act(PickerIntent::Type { query: query.into() });
            picker.act(PickerIntent::Add {
                shown: None,
                details: None,
            })
        };
        collect("moss 12");
        let item = collect("vale 17").citation[1].row.id.clone();
        let kept = cited(&picker.act(PickerIntent::Reorder {
            item,
            occurrence: None,
            step: -1,
        }));
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0], ("Island Atlas".into(), Some("p. 17".into())));

        // Another library starts with a citation of its own, and Undo comes back to this one.
        picker.choose(&second);
        assert_eq!(cited(&picker.open(true).1.state), []);
        picker.act(PickerIntent::Undo);
        let back = picker.open(false).1.state;
        assert_eq!(cited(&back), kept);
        assert!(back.keep_order);

        // So does choosing it, and neither citation writes over the other.
        picker.choose(&second);
        picker.open(true);
        picker.act(PickerIntent::Type { query: "fen 13".into() });
        let other = cited(&picker.act(PickerIntent::Add {
            shown: None,
            details: None,
        }));
        assert_eq!(other.len(), 1);
        picker.choose(&first);
        assert_eq!(cited(&picker.open(true).1.state), kept);

        // A library that cannot be read for a while empties nothing.
        let named = json!({"file":first,"language":"en-US","resume":true,"summoned":true});
        std::fs::remove_file(&first).unwrap();
        picker.choose(&second);
        picker.open(true);
        for _ in 0..2 {
            let missing = picker.open_with(named.clone()).1;
            assert!(missing.libraries[0].condition == PickerLibraryCondition::Missing);
            assert_eq!(cited(&missing.state), []);
        }
        rig.file("harbour.bib", harbour);
        picker.choose(&first);
        assert_eq!(cited(&picker.open(true).1.state), kept);

        // An engine that starts anew finds both.
        if recent_citations {
            drop(picker);
            picker = rig.picker();
            assert_eq!(cited(&picker.open(false).1.state), kept);
        }
        picker.choose(&second);
        assert_eq!(cited(&picker.open(true).1.state), other);

        // Start Over is for the open library alone.
        picker.act(PickerIntent::StartOver);
        picker.choose(&first);
        assert_eq!(cited(&picker.open(true).1.state), kept);
        picker.choose(&second);
        assert_eq!(cited(&picker.open(true).1.state), []);
    }
}

/// A citation as a Writer document holds it, of these addresses and details.
fn held(items: &Value) -> crate::Asked {
    let json =
        json!({"citationID":"invented1", "properties":{"noteIndex":0}, "citationItems":items, "ibisManaged":true});
    crate::Asked {
        document: "invented document".into(),
        id: "b1".into(),
        code: format!("ZOTERO_ITEM CSL_CITATION {json} RNDinvented1"),
        text: String::new(),
        among: None,
        style: Some("apa".into()),
    }
}

impl Switcher<'_> {
    fn edit(&mut self, asked: &crate::Asked) -> PickerState {
        let request = json!({"language":"en-US","resume":true,"summoned":true});
        let request = serde_json::from_value(request).unwrap();
        let opening = self.picker.open_on(request, Some(asked.clone())).unwrap();
        if opening.libraries[0].condition == PickerLibraryCondition::Loading {
            let read = self.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            return self.picker.complete_library(read).unwrap().state;
        }
        opening.state
    }

    /// What Return sends to the document.
    fn answer_to(&self) -> Vec<crate::CorrectedCite> {
        let session = &self.picker.session;
        let new = |entry: &PickerEntry| PickerWordReference {
            identity: entry.row.title.clone(),
            item_data: "{}".into(),
            ..serde_json::from_value(json!({"identity":"", "item_data":""})).unwrap()
        };
        let new = session.pending().iter().map(new).collect();
        session.corrected(new).unwrap().cites
    }
}

const HARBOUR: &str = "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2020}}\n@book{tide,title={Tide Tables},author={Moss, Cy},year={2021}}";

/// The address and details a new citation of this reference has.
fn cited_as(picker: &mut Switcher<'_>, query: &str) -> (String, Value) {
    let found = picker.act(PickerIntent::Type { query: query.into() });
    let item = found.screen.sections[0].rows[0].id.clone();
    let snapshot = picker.picker.engine.snapshot().unwrap();
    let record = snapshot.get(&item).unwrap().object.as_record().unwrap().clone();
    picker.act(PickerIntent::Type { query: String::new() });
    let (address, data) = crate::library::identity::field_record(&record).unwrap();
    (address, data.into())
}

fn titles(state: &PickerState) -> Vec<String> {
    cited(state).into_iter().map(|(title, _)| title).collect()
}

/// The whole citation, with what is only highlighted.
fn whole(state: &PickerState) -> Vec<&str> {
    state.citation.iter().map(|entry| entry.row.title.as_str()).collect()
}

fn return_while_loading(picker: &mut Switcher<'_>, paper: &ItemRef) -> PickerState {
    let request = json!({"language":"en-US","resume":true,"summoned":false,"reload":true});
    let loading: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, request)).unwrap();
    assert_eq!(loading.state.highlight.as_ref(), Some(paper));
    assert!(picker.act(press(&loading.state, None)).deliver.is_none());
    let read = picker.loaded.recv_timeout(Duration::from_secs(5)).unwrap();
    picker.picker.complete_library(read).unwrap().state
}

#[test]
fn return_during_a_reload_cites_the_row_on_screen_once() {
    for (chosen, page) in [(false, false), (true, false), (true, true)] {
        let rig = Switching::new();
        let books = "@book{marsh,title={Marsh Lanterns}}\n@book{lake,title={Lake Lanterns}}";
        let file = rig.file("lanterns.bib", books);
        std::fs::write(
            &rig.settings,
            json!({"library":{"bibtex":file},"output":"pandoc"}).to_string(),
        )
        .unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let shown = type_in(&mut picker, "lanterns");
        let row = &shown.screen.sections[0].rows[usize::from(chosen)];
        if chosen {
            picker.act(PickerIntent::Highlight { item: row.id.clone() });
        }
        if page {
            type_in(&mut picker, "lanterns, p. 23");
        }
        rig.file("lanterns.bib", &format!("{books}\n@book{{new,title={{Lanterns}}}}"));
        let ready = return_while_loading(&mut picker, &row.id);
        assert_eq!(listed(&ready)[0], "Lanterns");
        assert_eq!(ready.highlight.as_ref(), Some(&row.id));
        assert_eq!(ready.citation[0].row.id, row.id);
        if page {
            assert_eq!(ready.citation[0].details.locator.as_ref().unwrap().value, "23");
        }
        assert!(ready.deliver.is_some());
        assert!(picker.act(PickerIntent::Preview).deliver.is_none());
        if !chosen {
            let fresh = picker.open(false).1.state;
            assert_eq!(fresh.highlight.as_ref(), Some(&fresh.screen.sections[0].rows[0].id));
        }
    }
}

#[test]
fn return_shows_a_paper_that_came_with_a_refresh_before_it_cites_it() {
    // With one more letter before Return, and with the same words sent again.
    for query in ["lanterns", "lantern"] {
        let rig = Switching::new();
        let book = "@book{lake,title={Lake Lanterns}}";
        let file = rig.file("lanterns.bib", book);
        std::fs::write(
            &rig.settings,
            json!({"library":{"bibtex":file},"output":"pandoc"}).to_string(),
        )
        .unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let shown = type_in(&mut picker, "lantern");
        assert_eq!(whole(&shown), ["Lake Lanterns"]);
        rig.file("lanterns.bib", "@book{new,title={Lanterns}}");
        let read = (picker.picker.engine)
            .prepare_file_reload(Path::new(&file), &Cancellation::default())
            .unwrap();
        *picker.picker.found.lock().unwrap() = Some((SystemTime::now(), Found::File(read)));
        picker.act(PickerIntent::Type { query: query.into() });
        let new = picker.act(press(&shown, None));
        assert_eq!(whole(&new), ["Lanterns"], "{query}");
        assert!(new.deliver.is_none(), "{query}: it was never on screen");
        assert!(picker.act(press(&new, None)).deliver.is_some(), "{query}");
    }
}

#[test]
fn a_reload_keeps_a_typed_page_off_other_papers() {
    let vale = "@book{marsh,title={Marsh Lanterns},author={Vale, Ann},year={2022}}";
    let fen = "@book{lake,title={Lake Lanterns},author={Fen, Bo},year={2024}}";
    let reed = "@book{marsh,title={River Lanterns},author={Reed, Cy},year={2025}}";
    for (replacement, title, expected) in [
        ("", "Lake Lanterns", "(Fen, 2024, p. 24)"),
        (reed, "River Lanterns", "(Reed, 2025, p. 24)"),
    ] {
        let rig = Switching::new();
        let file = rig.file("lanterns.bib", &format!("{fen}\n{vale}"));
        std::fs::write(
            &rig.settings,
            json!({"library":{"bibtex":file},"output":"apa"}).to_string(),
        )
        .unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let shown = type_in(&mut picker, "lanterns");
        let rows = &shown.screen.sections[0].rows;
        let paper = &rows.iter().find(|row| row.title == "Marsh Lanterns").unwrap().id;
        picker.act(PickerIntent::Highlight { item: paper.clone() });
        let typed = type_in(&mut picker, "lanterns, p. 23");
        assert_eq!(typed.screen.preview.as_ref().unwrap().text, "(Vale, 2022, p. 23)");

        rig.file("lanterns.bib", &format!("{fen}\n{replacement}"));
        let ready = return_while_loading(&mut picker, paper);
        let stale = picker.act(press(&typed, Some(paper.clone())));
        let again = picker.act(press(&ready, None));
        for state in [&ready, &stale, &again] {
            assert_eq!(state.query, "lanterns, p. 23");
            assert!(!state.screen.can_add);
            assert!(state.deliver.is_none(), "{title}");
            assert!(state.screen.preview.is_none(), "{title}");
            assert!(state.screen.shown_preview.is_none(), "{title}");
        }

        let reloaded = picker.open(true).1.state;
        assert!(reloaded.screen.preview.is_none());
        assert!(picker.act(press(&reloaded, None)).deliver.is_none());
        let partial = type_in(&mut picker, "lanterns, p.");
        assert!(partial.screen.preview.is_none());
        let changed = type_in(&mut picker, "lanterns, p. 24");
        assert!(changed.screen.preview.is_none());
        assert!(picker.act(press(&again, None)).deliver.is_none());
        assert!(picker.act(press(&changed, None)).deliver.is_none());
        let sorted = picker.act(PickerIntent::Sort { sort: PickerSort::Year });
        assert!(sorted.screen.preview.is_none());
        let rows = &sorted.screen.sections[0].rows;
        let item = rows.iter().find(|row| row.title == title).unwrap().id.clone();
        let chosen = picker.act(PickerIntent::Highlight { item });
        let sent = picker.act(press(&chosen, None));
        assert!(sent.deliver.is_some());
        assert_eq!(deliver(&mut picker, &sent), expected);
    }
}

#[test]
fn adding_a_visible_row_after_reload_resolves_the_typed_page() {
    let fen = "@book{lake,title={Lake Island},author={Fen, Bo},year={2024}}";
    let reed = "@book{atlas,title={River Island},author={Reed, Cy},year={2025}}";
    for (replacement, title, expected) in [
        ("", "Lake Island", "(Fen, 2024, p. 23)"),
        (reed, "River Island", "(Reed, 2025, p. 23)"),
    ] {
        let rig = Switching::new();
        coast(&rig, json!({"output":"apa"}));
        let mut picker = rig.picker();
        picker.open(false);
        let typed = type_in(&mut picker, "island, p. 23");
        assert_eq!(typed.screen.preview.unwrap().text, "(Vale, 2022, p. 23)");

        rig.file("coast.bib", &format!("{fen}\n{replacement}"));
        let mut state = picker.open(true).1.state;
        for _ in 0..3 {
            state = picker.act(press(&state, None));
            assert!(state.deliver.is_none());
            assert!(state.screen.preview.is_none());
        }

        let rows = &state.screen.sections[0].rows;
        let item = rows.iter().find(|row| row.title == title).unwrap().id.clone();
        let added = picker.act(PickerIntent::Toggle { item, target: None });
        assert!(added.deliver.is_none());
        assert_eq!(added.citation.len(), 1);
        assert!(added.citation[0].added);
        assert_eq!(added.screen.preview.as_ref().unwrap().text, expected);
        let sent = picker.act(press(&added, None));
        assert!(sent.deliver.is_some());
        assert_eq!(deliver(&mut picker, &sent), expected);
    }
}

#[test]
fn a_page_stays_bound_after_reselection_or_a_move_during_reload() {
    let original = "@book{marsh,title={Marsh Lanterns},author={Vale, Ann},year={2022}}";
    for action in ["reselect", "move", "type"] {
        let rig = Switching::new();
        let file = rig.file("lanterns.bib", original);
        std::fs::write(
            &rig.settings,
            json!({"library":{"bibtex":file},"output":"apa"}).to_string(),
        )
        .unwrap();
        let mut picker = rig.picker();
        picker.open(false);
        let typed = type_in(&mut picker, "lanterns, p. 23");
        let item = typed.highlight.unwrap();
        if action == "reselect" {
            picker.act(PickerIntent::Remove {
                item: item.clone(),
                occurrence: None,
            });
            let again = picker.act(PickerIntent::Highlight { item: item.clone() });
            assert_eq!(again.citation[0].details.locator.as_ref().unwrap().value, "23");
        }
        rig.file("lanterns.bib", &original.replace("Vale", "Reed"));
        let request = json!({"language":"en-US","resume":true,"summoned":false,"reload":true});
        let loading: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, request)).unwrap();
        if action == "type" {
            type_in(&mut picker, "lanterns, p. 24");
        } else if action == "move" {
            picker.act(PickerIntent::Move {
                step: -1,
                shown: Some(loading.state.revision),
            });
        }
        let read = picker.loaded.recv_timeout(Duration::from_secs(5)).unwrap();
        let ready = picker.picker.complete_library(read).unwrap().state;
        assert!(ready.screen.preview.is_none());
        assert!(picker.act(press(&ready, None)).deliver.is_none());
    }
}

#[test]
fn a_reload_checks_pages_before_a_semicolon_too() {
    let rig = Switching::new();
    let original = "@book{marsh,title={Marsh Lanterns},author={Vale, Ann},year={2022}}";
    let file = rig.file("lanterns.bib", original);
    std::fs::write(
        &rig.settings,
        json!({"library":{"bibtex":file},"output":"apa"}).to_string(),
    )
    .unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let typed = type_in(&mut picker, "lanterns, p. 23;");
    assert_eq!(typed.citation[0].details.locator.as_ref().unwrap().value, "23");
    rig.file("lanterns.bib", &format!("{original}\n@book{{new,title={{Lanterns}}}}"));
    let better = picker.open(true).1.state;
    assert_eq!(better.citation[0].row.id, typed.citation[0].row.id);
    assert_eq!(better.citation[0].details.locator.as_ref().unwrap().value, "23");
    rig.file("lanterns.bib", &original.replace("Vale", "Reed"));
    let ready = picker.open(true).1.state;
    assert!(ready.citation.is_empty());
    assert!(ready.screen.preview.is_none());
    assert!(!ready.status.is_empty());
    assert!(picker.act(press(&ready, None)).deliver.is_none());
    for query in ["lanterns, p.;", "lanterns, p. 24;"] {
        let edited = type_in(&mut picker, query);
        assert!(edited.citation.is_empty());
        assert!(edited.screen.preview.is_none());
        assert!(picker.act(press(&edited, None)).deliver.is_none());
    }
    let cleared = type_in(&mut picker, "lanterns;");
    assert_eq!(cleared.citation.len(), 1);
    assert!(cleared.citation[0].details.locator.is_none());
    assert_ne!(cleared.citation[0].row.cite, typed.citation[0].row.cite);
}

#[test]
fn return_never_cites_a_replacement_before_the_redraw() {
    let marsh = "@book{marsh,title={Marsh Lanterns}}";
    let lake = "@book{lake,title={Lake Lanterns}}";
    for (words, step) in [("lanterns", 0), ("lanterns", 1), ("lanterns zephyrs", -1)] {
        for loading in [false, true] {
            let rig = Switching::new();
            let file = rig.file("lanterns.bib", &format!("{marsh}\n{lake}"));
            std::fs::write(
                &rig.settings,
                json!({"library":{"bibtex":file},"output":"pandoc"}).to_string(),
            )
            .unwrap();
            let mut picker = rig.picker();
            picker.open(false);
            let mut shown = type_in(&mut picker, words);
            if step < 0 {
                assert_eq!(shown.screen.sections[0].word.as_deref(), Some("lanterns"));
            }
            if step != 0 {
                shown = picker.act(PickerIntent::Move {
                    step,
                    shown: Some(shown.revision),
                });
            }
            let paper = &shown.citation[0].row;
            assert_eq!(shown.highlight.as_ref(), Some(&paper.id));
            let remaining = match (step, paper.title.as_str()) {
                (-1, _) => "@book{new,title={Lanterns Zephyrs}}",
                (_, "Marsh Lanterns") => lake,
                _ => marsh,
            };
            rig.file("lanterns.bib", remaining);
            let first = if loading {
                return_while_loading(&mut picker, &paper.id)
            } else {
                let connection = &mut picker.picker;
                connection
                    .engine
                    .open_file_id(Path::new(&file), &Cancellation::default())
                    .unwrap();
                connection.session.refresh(&connection.engine);
                picker.act(press(&shown, None))
            };
            assert_ne!(first.citation[0].row.id, paper.id);
            assert!(first.deliver.is_none(), "{words}, step {step}, loading {loading}");
            let sent = picker.act(press(&first, None));
            assert!(sent.deliver.is_some());
            assert_eq!(sent.citation[0].row.id, first.citation[0].row.id);
        }
    }
}

#[test]
fn only_the_copy_being_confirmed_can_return_to_the_picker() {
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", &HARBOUR.replace("Tide Tables", "Island Tides"));
    std::fs::write(
        &rig.settings,
        json!({"library":{"bibtex":harbour},"output":"apa"}).to_string(),
    )
    .unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    picker.act(PickerIntent::UseFormat {
        id: Some("pandoc".into()),
    });
    let matches = type_in(&mut picker, "island");
    let second = &matches.screen.sections[0].rows[1];
    let text = format!("[@{}]", second.citation_key.as_deref().unwrap());
    let mut state = picker.act(PickerIntent::Highlight {
        item: second.id.clone(),
    });
    for replaced in ["before", "after", "too late"] {
        let request = delivery_request(&state);
        let id = &request["delivery"];
        let changed = json!({"delivery":id, "effect":delivery::CLIPBOARD_CHANGED});
        if replaced == "before" {
            let until = Instant::now() + crate::Deadline::Delivery.duration();
            let turn = picker
                .picker
                .answer(ShellMethod::Deliver, &request, until, |_| Ok(DeliveryAck::Declined));
            assert!(matches!(turn, Ok(Turned::Delivered)));
        } else {
            deliver_request(&mut picker, &state, &request);
            picker.call(
                ShellMethod::DeliveryReceipt,
                json!({"delivery":id,"effect":{"outcome":"copied"}}),
            );
            if replaced == "too late" {
                type_in(&mut picker, "moss");
                assert!(picker.reply(ShellMethod::DeliveryReceipt, changed).is_err());
                assert_eq!(picker.act(PickerIntent::Preview).query, "moss");
                break;
            }
        }
        let retry = picker.call(ShellMethod::DeliveryReceipt, changed.clone());
        assert_eq!(retry["effect"]["outcome"], "write-failed");
        assert_eq!(retry["text"], "The clipboard changed. Copy the citation again.");
        assert_eq!(retry["counts_for_login"], false);
        assert!(picker.reply(ShellMethod::DeliveryReceipt, changed).is_err());
        state = picker.act(PickerIntent::Preview);
        assert!(state.format_held);
        assert_eq!(state.format.as_deref(), Some("pandoc"));
        assert_eq!(state.screen.preview.as_ref().unwrap().text, text);
        assert_eq!(state.citation.len(), 1);
        assert_eq!(state.citation[0].row.id, second.id);
        if replaced == "after" {
            assert!(state.query.is_empty() && state.citation[0].added);
            state = picker.act(press(&state, None));
            assert!(state.deliver.is_some());
            assert_eq!(state.screen.preview.as_ref().unwrap().text, text);
            assert_eq!(state.citation.len(), 1);
            assert_eq!(state.citation[0].row.id, second.id);
        }
        assert_ne!(
            state.screen.preview.as_ref().unwrap().ticket,
            request["ticket"].as_str().unwrap()
        );
    }
}

#[test]
fn a_stopped_delivery_leaves_the_citation_and_undo_in_the_picker() {
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    picker.act(PickerIntent::Type { query: "atlas".into() });
    let added = picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    });
    let preview = added.screen.preview.unwrap();
    let id = "a".repeat(32);
    let request = json!({
        "delivery": id, "ticket": preview.ticket, "content_hash": preview.content_hash,
        "intent": DeliveryIntent::Copy {}
    });
    let until = Instant::now() + crate::Deadline::Delivery.duration();
    let turn = picker
        .picker
        .answer(ShellMethod::Deliver, &request, until, |_| Ok(DeliveryAck::Stopped));
    assert!(matches!(turn, Ok(Turned::Delivered)));
    let receipt = picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":id,"effect":{"outcome":"stopped"}}),
    );
    assert_eq!(receipt["text"], "The citation stayed in the picker.");
    assert_eq!(receipt["say_outside"], false);
    assert_eq!(receipt["counts_for_login"], false);
    assert!(picker.picker.history().last(&rig.settings).is_none());
    let saved = picker.picker.owner().view();
    let delights = saved.settings.device.delights.as_ref();
    assert!(delights.is_none_or(|d| d.paste_count == 0));
    let still_here = picker.act(PickerIntent::Preview);
    assert_eq!(titles(&still_here), ["Island Atlas"]);
    assert_ne!(still_here.screen.preview.unwrap().ticket, preview.ticket);
    let typed = picker.act(PickerIntent::Type { query: "moss".into() });
    assert_eq!(receipt["text"], typed.screen.notice.unwrap().text);
    assert!(cited(&picker.act(PickerIntent::Undo)).is_empty());
    picker.act(PickerIntent::Dismiss);
    let reopened = picker.open(false).1.state;
    assert!(reopened.screen.notice.is_none_or(|n| receipt["text"] != n.text));
}

/// Every app follows `keep_draft` alone, so it must agree with what the picker still holds.
#[test]
fn a_receipt_says_whether_the_draft_is_still_in_the_picker() {
    for (ack, outcome, switched) in [
        (DeliveryAck::Declined, "write-failed", false),
        (DeliveryAck::Stopped, "stopped", false),
        (DeliveryAck::Written, "copied", false),
        (DeliveryAck::Written, "copied", true),
    ] {
        let rig = Switching::new();
        coast(&rig, json!({}));
        let river = rig.file("river.bib", "@book{fen,title={Fen Birds},author={Fen, Bo}}");
        let mut picker = rig.picker();
        picker.open(false);
        let state = type_in(&mut picker, "atlas");
        let request = delivery_request(&state);
        let until = Instant::now() + crate::Deadline::Delivery.duration();
        let turn = picker.picker.answer(ShellMethod::Deliver, &request, until, |_| Ok(ack));
        assert!(matches!(turn, Ok(Turned::Delivered)));
        if switched {
            picker.choose(&river);
            picker.open(true);
        }
        let receipt = picker.call(
            ShellMethod::DeliveryReceipt,
            json!({"delivery":request["delivery"],"effect":{"outcome":outcome}}),
        );
        let kept = matches!(ack, DeliveryAck::Declined | DeliveryAck::Stopped);
        assert_eq!(receipt["keep_draft"], kept, "{outcome} {switched}");
        let after = picker.act(PickerIntent::Preview);
        assert_eq!(after.query.is_empty(), !kept, "{outcome} {switched}");
        assert_eq!(after.citation.is_empty(), !kept, "{outcome} {switched}");
    }
}

#[test]
fn a_citation_of_the_document_is_shown_as_the_document_holds_it() {
    use crate::CorrectedCite::Kept;
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, atlas_data) = cited_as(&mut picker, "atlas");
    let (tide, _) = cited_as(&mut picker, "tide");
    picker.act(PickerIntent::Type {
        query: "moss 12".into(),
    });
    let own = cited(&picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    }));
    picker.act(PickerIntent::Dismiss);

    let lost = json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen","given":"Bo"}],"issued":{"date-parts":[[1999]]}});
    let other = json!({"type":"book","title":"Another Work Entirely","author":[{"family":"Reed","given":"Di"}],"issued":{"date-parts":[[1987]]}});
    let asked = held(&json!([
        {"uris":[atlas], "itemData":atlas_data, "locator":"17", "label":"page", "prefix":"see "},
        {"uris":["http://zotero.org/users/local/invented/items/GONE2345"], "itemData":lost},
        // Its address now belongs to Tide Tables.
        {"uris":[tide], "itemData":other},
    ]));
    let shown = picker.edit(&asked);
    let whole = ["Lost Lanterns", "Another Work Entirely", "Island Atlas"];
    assert_eq!(titles(&shown), whole);
    assert_eq!(shown.citation[2].details.locator.as_ref().unwrap().value, "17");
    assert_eq!(shown.citation[2].details.prefix.as_deref(), Some("see "));
    let preview = shown.screen.preview.clone().unwrap().text;
    for part in ["see Vale", "17", "Fen", "1999", "Reed", "1987"] {
        assert!(preview.contains(part), "{part}: {preview}");
    }
    assert!(!preview.contains("Moss"), "{preview}");
    assert_eq!(shown.format.as_deref(), Some("apa"));
    // Return without a change changes nothing: each is the document's own, by its place.
    let unchanged = |cites: Vec<crate::CorrectedCite>| {
        assert_eq!(cites.len(), 3);
        for (place, cite) in cites.into_iter().enumerate() {
            assert!(matches!(cite, Kept { index, was, now } if index == place && was == now));
        }
    };
    unchanged(picker.answer_to());
    // What only the document has shows no key of Ibis's own, and can't be cited once more.
    assert!(shown.citation[2].row.citation_key.is_some());
    assert_eq!(shown.citation[0].row.citation_key, None);
    let occurrence = shown.citation[0].edit_target.occurrence.unwrap();
    let again = picker.act(PickerIntent::Repeat { occurrence });
    assert_eq!(titles(&again), whole);
    assert!(
        again
            .screen
            .notice
            .unwrap()
            .text
            .starts_with("Your library doesn’t have")
    );

    // The library is read again meanwhile, and has lost another one.
    rig.file(
        "harbour.bib",
        "@book{tide,title={Tide Tables},author={Moss, Cy},year={2021}}",
    );
    let read = picker.open(true).1.state;
    assert_eq!(titles(&read), whole);
    assert_eq!(read.screen.preview.unwrap().text, preview);
    unchanged(picker.answer_to());

    // Esc drops it, and the citation collected before is back.
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open(false).1.state), own);
    assert!(!picker.picker.session.corrects());
    // It is never kept for a later start.
    drop(picker);
    assert_eq!(cited(&rig.picker().open(false).1.state), own);
}

#[test]
fn a_replaced_writer_copy_keeps_the_correction_apart_from_the_collected_draft() {
    let rig = coast_library();
    let mut picker = rig.picker();
    picker.open(false);
    type_in(&mut picker, "moss 12");
    let own = cited(&picker.act(add()));
    picker.act(PickerIntent::Dismiss);
    let lost =
        json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen"}],"issued":{"date-parts":[[1999]]}});
    let asked = held(&json!([{
        "uris":["http://zotero.org/users/local/invented/items/GONE2345"], "itemData":lost, "locator":"17", "label":"page"
    }]));
    let shown = picker.edit(&asked);
    replace_copy(&mut picker, &shown);
    assert!(picker.picker.session.corrects());
    assert_eq!(cited(&picker.act(PickerIntent::Preview)), cited(&shown));
    assert!(matches!(
        picker.answer_to().as_slice(),
        [crate::CorrectedCite::Kept { index: 0, .. }]
    ));
    assert_eq!(cited(&rig.picker().open(false).1.state), own);
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open(false).1.state), own);
}

#[test]
fn a_replaced_copy_still_lets_undo_bring_back_the_draft_before_an_editor_request() {
    let rig = coast_library();
    let mut picker = rig.picker();
    in_apa(&mut picker);
    in_document(&mut picker);
    type_in(&mut picker, "moss 12");
    let own = cited(&picker.act(add()));
    let waiting = picker.picker.session.draft();
    picker.act(PickerIntent::StartOver);
    type_in(&mut picker, "vale 71");
    picker.act(add());
    picker.picker.session.keep_editor_citation(Some(waiting));
    picker.act(PickerIntent::Dismiss);
    let shown = picker.open(false).1.state;
    assert_eq!(titles(&shown), ["Island Atlas"]);
    replace_copy(&mut picker, &shown);
    assert_eq!(cited(&picker.act(PickerIntent::Undo)), own);
}

#[test]
fn return_sends_a_changed_citation_whole() {
    use crate::CorrectedCite::{Kept, New};
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, atlas_data) = cited_as(&mut picker, "atlas");
    let lost = json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen","given":"Bo"}]});
    let asked = held(&json!([
        {"uris":["urn:ibis:gone"], "itemData":lost, "suppress-author":true},
        {"uris":[atlas], "itemData":atlas_data},
    ]));
    let shown = picker.edit(&asked);
    assert_eq!(
        shown.citation[0].details.form,
        Some(ibis_core::contract::CitationForm::YearOnly)
    );
    let details = PickerDetails {
        suffix: Some(" and after".into()),
        ..PickerDetails::default()
    };
    picker.act(PickerIntent::Details {
        target: shown.citation[0].edit_target.clone(),
        details: details.clone(),
        keep_search: None,
    });
    picker.act(PickerIntent::Remove {
        item: shown.citation[1].row.id.clone(),
        occurrence: None,
    });
    picker.act(PickerIntent::Type {
        query: "moss 12".into(),
    });
    let state = picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    });
    assert_eq!(titles(&state), ["Lost Lanterns", "Tide Tables"]);
    assert_eq!(
        state.forms,
        [
            ibis_core::contract::CitationForm::Normal,
            ibis_core::contract::CitationForm::YearOnly
        ]
    );
    let [Kept { index: 0, was, now }, New(new)] = &picker.answer_to()[..] else {
        panic!("the citation is not sent whole");
    };
    assert_eq!(was.form, Some(ibis_core::contract::CitationForm::YearOnly));
    assert_eq!(*now, details);
    assert_eq!(new.identity, "Tide Tables");
    // The next citation the document asks for takes the place of this one.
    let next = held(&json!([{"uris":[atlas], "itemData":atlas_data}]));
    assert_eq!(titles(&picker.edit(&next)), ["Island Atlas"]);
}

#[test]
fn return_puts_the_chosen_paper_in_place_of_the_only_one() {
    use crate::CorrectedCite::{Kept, New};
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, data) = cited_as(&mut picker, "atlas");
    let one = held(&json!([{"uris":[atlas], "itemData":data, "locator":"17", "prefix":"see "}]));
    let kept = |cites: Vec<crate::CorrectedCite>| matches!(&cites[..], [Kept { index: 0, was, now }] if was == now);

    // Opened and nothing chosen, it is the document's own.
    picker.edit(&one);
    assert!(kept(picker.answer_to()));
    // The page was the old paper's. The words before it are the sentence's.
    let state = picker.act(PickerIntent::Type { query: "moss".into() });
    assert_eq!(whole(&state), ["Tide Tables"]);
    assert_eq!(state.citation[0].details.prefix.as_deref(), Some("see "));
    assert!(state.citation[0].details.locator.is_none());
    assert!(matches!(&picker.answer_to()[..], [New(new)] if new.identity == "Tide Tables"));
    // A page typed for the new one is its own.
    let state = picker.act(PickerIntent::Type {
        query: "moss 12".into(),
    });
    assert_eq!(state.citation[0].details.locator.as_ref().unwrap().value, "12");
    // Its details stay with it, and Undo brings the document's back.
    let state = picker.act(PickerIntent::Details {
        target: state.citation[0].edit_target.clone(),
        details: PickerDetails {
            suffix: Some(" and after".into()),
            ..state.citation[0].details.clone()
        },
        keep_search: None,
    });
    assert_eq!(whole(&state), ["Tide Tables"]);
    assert!(matches!(&picker.answer_to()[..], [New(_)]));
    let state = picker.act(PickerIntent::Undo);
    assert_eq!(whole(&state), ["Island Atlas"]);
    assert!(kept(picker.answer_to()));
    // The search emptied, nothing is replaced. The paper itself is no other one.
    picker.act(PickerIntent::Type { query: "moss".into() });
    picker.act(PickerIntent::ClearSearch);
    assert!(kept(picker.answer_to()));
    picker.act(PickerIntent::Type { query: "atlas".into() });
    assert!(kept(picker.answer_to()));

    // Adding keeps both, and so does a match for a citation of several.
    picker.act(PickerIntent::Type { query: "moss".into() });
    let state = picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    });
    assert_eq!(whole(&state), ["Tide Tables", "Island Atlas"]);
    let lost = json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen"}]});
    let two = held(&json!([{"uris":[atlas], "itemData":data}, {"uris":["urn:ibis:gone"], "itemData":lost}]));
    picker.edit(&two);
    let state = picker.act(PickerIntent::Type { query: "moss".into() });
    assert_eq!(whole(&state), ["Lost Lanterns", "Tide Tables", "Island Atlas"]);
}

#[test]
fn a_paper_in_place_of_the_documents_stays_new_after_a_replaced_copy() {
    let rig = coast_library();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, data) = cited_as(&mut picker, "atlas");
    picker.edit(&held(&json!([{"uris":[atlas], "itemData":data}])));
    let shown = picker.act(PickerIntent::Type { query: "moss".into() });
    replace_copy(&mut picker, &shown);
    assert!(matches!(picker.answer_to().as_slice(), [crate::CorrectedCite::New(_)]));
}

#[test]
fn a_reference_cited_twice_keeps_what_the_document_has_of_each() {
    use crate::CorrectedCite::Kept;
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, data) = cited_as(&mut picker, "atlas");
    let twice = json!([{"uris":[atlas], "itemData":data}, {"uris":[atlas], "itemData":data, "locator":"17"}]);
    let shown = picker.edit(&held(&twice));
    assert_eq!(titles(&shown), ["Island Atlas", "Island Atlas"]);
    picker.act(PickerIntent::Remove {
        item: shown.citation[0].row.id.clone(),
        occurrence: shown.citation[0].edit_target.occurrence,
    });
    let second = |cites: Vec<crate::CorrectedCite>| matches!(&cites[..], [Kept { index: 1, was, now }] if was == now);
    assert!(second(picker.answer_to()));
    // Also after the library was read again.
    let read = picker.open(true).1.state;
    assert_eq!(titles(&read), ["Island Atlas"]);
    assert!(second(picker.answer_to()));
    // Cited again it takes the free place, and a third time it is a new one.
    for _ in 0..2 {
        let occurrence = read.citation[0].edit_target.occurrence.unwrap();
        picker.act(PickerIntent::Repeat { occurrence });
    }
    let cites = picker.answer_to();
    let places = cites.iter().map(|cite| match cite {
        Kept { index, .. } => Some(*index),
        _ => None,
    });
    assert_eq!(places.collect::<Vec<_>>(), [Some(1), Some(0), None]);
}

#[test]
fn a_citation_being_changed_stays_so_until_it_is_sent_or_left() {
    let rig = Switching::new();
    let harbour = rig.file("harbour.bib", HARBOUR);
    let river = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
    std::fs::write(&rig.settings, json!({"library":{"bibtex":harbour}}).to_string()).unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    let (atlas, data) = cited_as(&mut picker, "atlas");
    picker.act(PickerIntent::Type {
        query: "moss 12".into(),
    });
    let own = cited(&picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    }));
    picker.act(PickerIntent::Dismiss);
    let mut asked = held(&json!([{"uris":[atlas], "itemData":data}]));
    asked.code = asked
        .code
        .replace("\"noteIndex\":0", "\"noteIndex\":0,\"unsorted\":true");
    asked.style = Some("nature".into());

    // Start Over empties it, and it is still the document's, in the document's style.
    assert!(titles(&picker.edit(&asked)) == ["Island Atlas"] && picker.picker.session.keeps_order());
    let empty = picker.act(PickerIntent::StartOver);
    assert_eq!(titles(&empty), [""; 0]);
    assert!(picker.picker.session.corrects());
    assert_eq!(empty.format.as_deref(), Some("nature"));
    let back = picker.act(PickerIntent::Undo);
    assert_eq!(titles(&back), ["Island Atlas"]);
    assert!(picker.picker.session.keeps_order());
    assert_eq!(picker.answer_to().len(), 1);

    // The library is switched while it is being read again.
    let reload = json!({"language":"en-US","resume":true,"summoned":false,"reload":true});
    picker.call(ShellMethod::Open, reload.clone());
    picker.choose(&river);
    picker.call(ShellMethod::Open, reload);
    while picker.picker.loading.is_some() {
        let read = picker.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        picker.picker.complete_library(read);
    }
    picker.act(PickerIntent::Dismiss);
    picker.choose(&harbour);
    picker.open(true);
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open(false).1.state), own);
    assert!(!picker.picker.session.corrects());
    drop(picker);
    assert_eq!(cited(&rig.picker().open(false).1.state), own);

    // With another app in front, the picker Writer asked for never opened.
    let mut picker = rig.picker();
    let request = |app: &str| {
        serde_json::from_value(json!({"language":"en-US","resume":true,"summoned":true,"app":app})).unwrap()
    };
    let (word, writer) = if cfg!(target_os = "macos") {
        ("com.apple.textedit", "org.libreoffice.script")
    } else if cfg!(windows) {
        ("outlook.exe", "soffice.bin")
    } else {
        ("thunderbird", "soffice.bin")
    };
    for (app, corrects) in [(word, false), (writer, true)] {
        picker.picker.open_on(request(app), Some(asked.clone())).unwrap();
        if picker.picker.loading.is_some() {
            let read = picker.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            picker.picker.complete_library(read).unwrap();
        }
        assert_eq!(picker.picker.session.corrects(), corrects, "{app}");
    }
}

#[test]
fn a_press_in_another_app_right_after_a_library_change_finds_its_citation() {
    let rig = Switching::new();
    let first = rig.file("harbour.bib", "@book{atlas,title={Island Atlas},author={Vale, Ann}}");
    let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
    std::fs::write(&rig.settings, json!({"library":{"bibtex":first}}).to_string()).unwrap();
    let mut picker = rig.picker();
    let mut pressed = 0;
    let mut press = || {
        pressed += 1;
        json!({"language":"en-US","resume":true,"summoned":true,"app":format!("invented-{pressed}.exe")})
    };
    picker.open(false);
    picker.act(PickerIntent::Type {
        query: "vale 17".into(),
    });
    let harbour = cited(&picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    }));
    assert_eq!(harbour.len(), 1);

    // Pressed before the picker has opened the chosen library.
    picker.choose(&second);
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open_with(press()).1.state), []);
    picker.act(PickerIntent::Type { query: "fen 13".into() });
    let river = cited(&picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    }));
    assert_eq!(river.len(), 1);

    // Pressed while that library is still being read.
    picker.choose(&first);
    picker.call(
        ShellMethod::Open,
        json!({"language":"en-US","resume":true,"summoned":false,"reload":true}),
    );
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open_with(press()).1.state), harbour);

    // Pressed right after Undo, before the picker is back in the library.
    picker.choose(&second);
    picker.open(true);
    picker.act(PickerIntent::Undo);
    picker.act(PickerIntent::Dismiss);
    assert_eq!(cited(&picker.open_with(press()).1.state), harbour);
    picker.choose(&second);
    assert_eq!(cited(&picker.open_with(press()).1.state), river);
}

#[test]
fn a_library_switch_is_undone_by_the_picker_notice_that_says_it() {
    let rig = Switching::new();
    let first = rig.file("harbour.bib", "@book{atlas,title={Island Atlas},author={Vale, Ann}}");
    let second = rig.file("river.bib", "@book{delta,title={River Delta},author={Fen, Bo}}");
    let empty = rig.file("empty.bib", "");
    std::fs::write(&rig.settings, json!({"library":{"bibtex":first}}).to_string()).unwrap();
    let mut picker = rig.picker();
    let undoes = |state: &PickerState| {
        let notice = state.screen.notice.as_ref().expect("the switch is not said");
        assert_eq!(notice.text, "Library switched.");
        assert_eq!(notice.action_label.as_deref(), Some("Undo"));
        assert_eq!(notice.command, Some(PickerActionId::Undo));
        assert!(notice.remaining_ms.is_some_and(|left| left <= 6_000));
        assert!(state.can_undo);
    };
    let reopens = |state: &PickerState| assert_eq!(state.effect, Some(PickerEffect::ReopenLibrary {}));
    let settled = |state: &PickerState| {
        assert!(!state.can_undo);
        let notice = state.screen.notice.as_ref();
        assert!(notice.is_none_or(|notice| notice.kind != PickerNoticeKind::Undo));
    };
    settled(&picker.open(false).1.state);

    // An empty library: the picker offers to open it, and Undo beside that, also when summoned again.
    // The search from before stays with the library it was made in.
    picker.act(PickerIntent::Type { query: "atlas".into() });
    picker.choose(&empty);
    for reload in [true, false] {
        let (opening, opened) = picker.open(reload);
        assert!(opening.query_set);
        undoes(&opening);
        undoes(&opened.state);
        let screen = opened.state.screen.empty.expect("an empty library says so");
        assert_eq!(screen.primary.unwrap().id, PickerActionId::AddReference);
    }
    let undone = picker.act(PickerIntent::Undo);
    reopens(&undone);
    settled(&undone);
    let (_, back) = picker.open(false);
    assert_eq!(back.libraries[0].file.as_deref(), Some(first.as_str()));
    settled(&back.state);

    // The newest change is the one Undo takes back, so the citation's own Undo never competes.
    picker.choose(&second);
    undoes(&picker.open(false).1.state);
    // Undone in the middle of a search, the library from before starts with an empty one.
    picker.act(PickerIntent::Type { query: "delta".into() });
    let undo = picker.act(PickerIntent::Undo);
    assert!(!undo.query_set);
    reopens(&undo);
    let (_, back) = picker.open(false);
    assert_eq!(back.libraries[0].file.as_deref(), Some(first.as_str()));
    assert_eq!(back.state.query, "");
    picker.choose(&second);
    picker.open(false);
    picker.act(PickerIntent::Type { query: "delta".into() });
    let added = picker.act(PickerIntent::Add {
        shown: None,
        details: None,
    });
    assert!(added.screen.notice.is_none() && added.can_undo);
    let removed = picker.act(PickerIntent::Undo);
    assert!(removed.effect.is_none() && removed.citation.iter().all(|entry| !entry.added));
    assert_eq!(picker.open(true).1.libraries[0].file.as_deref(), Some(second.as_str()));

    // The command in the palette is the same Undo.
    picker.act(PickerIntent::OpenPalette { target: None });
    picker.act(PickerIntent::Type { query: "undo".into() });
    let press = json!({"intent":"enter","run_action":true});
    let ran: PickerState = serde_json::from_value(picker.call(ShellMethod::Act, press)).unwrap();
    reopens(&ran);
    assert_eq!(picker.open(false).1.libraries[0].file.as_deref(), Some(first.as_str()));
}

#[test]
fn an_open_picker_finds_what_its_file_says_now() {
    use crate::picker::connection::{Access, Checks, Connection, Histories, Services, Turned};
    use crate::{method::ShellMethod, settings};
    use std::sync::{Arc, mpsc};

    let home = crate::test_support::TestHome::new().unwrap();
    let file = home.path().join("invented.bib");
    let original = "@book{reef,title={Invented Tides},year={2020},file={reef.pdf}}\n@book{atlas,title={Kept Atlas}}\n";
    std::fs::write(&file, original).unwrap();
    std::fs::write(home.path().join("reef.pdf"), b"%PDF-1.4\ninvented").unwrap();
    let path = home.path().join("settings.json");
    let owner = Arc::new(settings::Owner::open(path.clone()));
    owner
        .change(|saved| {
            saved.portable.library = Some(settings::LibrarySetting::Bibtex(file.clone()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let (send, loaded) = mpsc::channel();
    let services = Services {
        engine: &|| Engine::new(),
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &crate::diagnostics::Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
    };
    let mut picker = Connection::new(services, Access::Private { paste: false }, path).unwrap();
    let call = |picker: &mut Connection, method, args| match picker
        .answer(method, &args, std::time::Instant::now(), |_| unreachable!())
        .unwrap()
    {
        Turned::Reply(reply) => reply.unwrap(),
        _ => unreachable!(),
    };
    let find = |picker: &mut Connection, query: &str| {
        call(picker, ShellMethod::Open, json!({"language":"en-US"}));
        let state: PickerState = serde_json::from_value(call(
            picker,
            ShellMethod::Act,
            json!(PickerIntent::Type { query: query.into() }),
        ))
        .unwrap();
        state
            .screen
            .references()
            .map(|row| (row.id.clone(), row.title.clone()))
            .collect::<Vec<_>>()
    };
    call(&mut picker, ShellMethod::Open, json!({"language":"en-US"}));
    picker
        .complete_library(loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
        .unwrap();
    let before = find(&mut picker, "tides");
    assert_eq!(before[0].1, "Invented Tides");

    // Another program saves the file; the picker looks at it when it opens.
    for title in ["Lantern Almanac", "Harbour Ledger"] {
        std::fs::write(&file, original.replace("Invented Tides", title)).unwrap();
        let start = std::time::Instant::now();
        while find(&mut picker, title).first() != Some(&(before[0].0.clone(), title.into())) {
            assert!(start.elapsed().as_secs() < 5, "{title}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[test]
fn an_older_window_never_writes_the_kept_bib() {
    use crate::picker::connection::{Access, Checks, Connection, Histories, Services};
    use crate::{method::ShellMethod, settings};
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };

    let home = crate::test_support::TestHome::new().unwrap();
    let path = home.path().join("settings.json");
    let owner = Arc::new(settings::Owner::open(path.clone()));
    let kept = crate::kept::accepts(&home.path().join("kept.bib")).unwrap();
    let file = home.path().join("invented.bib");
    owner
        .change(|saved| {
            saved.device.kept_bib = Some(kept.clone());
            saved.portable.library = Some(settings::LibrarySetting::Bibtex(file.clone()));
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let add = |key: &str| {
        let before = std::fs::read_to_string(&file).unwrap_or_default();
        std::fs::write(&file, format!("{before}@book{{{key},title={{Invented {key}}}}}\n")).unwrap();
    };
    let (engine, histories) = (|| Engine::new(), Histories::default());
    let (problems, checks) = (crate::diagnostics::Problems::default(), Checks::default());
    let settings = |_| owner.clone();
    let (send, loaded) = mpsc::channel();
    let window = || {
        let services = Services {
            engine: &engine,
            settings: &settings,
            histories: &histories,
            problems: &problems,
            checks: &checks,
            wake_changes: Arc::new(|| {}),
            library_changed: {
                let send = send.clone();
                Arc::new(move |read| send.send(read).unwrap())
            },
        };
        Connection::new(services, Access::Private { paste: false }, path.clone()).unwrap()
    };
    let call = |window: &mut Connection, method, args| {
        let turned = window.answer(method, &args, std::time::Instant::now(), |_| unreachable!());
        assert!(turned.is_ok(), "{method:?}");
    };
    let read = || std::fs::read_to_string(&kept).unwrap_or_default();
    let holds = |key: &str| {
        let start = std::time::Instant::now();
        while !read().contains(key) {
            assert!(start.elapsed() < Duration::from_secs(5), "no {key}: {}", read());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let open = |window: &mut Connection| call(window, ShellMethod::Open, json!({"language":"en-US"}));
    let first = |window: &mut Connection| {
        open(window);
        let read = loaded.recv_timeout(Duration::from_secs(5)).unwrap();
        window.complete_library(read).unwrap();
        open(window);
    };

    add("tides");
    let mut older = window();
    first(&mut older);
    holds("tides");
    add("harbour");
    first(&mut window());
    holds("harbour");
    let typed = json!(PickerIntent::Type { query: "tides".into() });
    call(&mut older, ShellMethod::Act, typed);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(read().contains("harbour"), "{}", read());
    // Opened again it shows the newest save, and the file follows.
    add("lantern");
    let start = std::time::Instant::now();
    while !read().contains("lantern") {
        assert!(start.elapsed() < Duration::from_secs(5), "{}", read());
        open(&mut older);
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_citation_being_built_never_takes_the_same_key_from_another_library() {
    use crate::picker::connection::{Access, Checks, Connection, Histories, Services, Turned};
    use crate::{method::ShellMethod, settings};
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    let home = crate::test_support::TestHome::new().unwrap();
    let write = |name: &str, entries: &str| {
        let file = home.path().join(name);
        std::fs::write(&file, entries).unwrap();
        file
    };
    let first = write(
        "first.bib",
        "@book{tide,title={Invented Tides},author={Vale, Orin},year={2020}}",
    );
    let second = write(
        "second.bib",
        "@book{tide,title={Lamp Tides},author={Marlowe, Neri},year={2021}}",
    );
    let path = home.path().join("settings.json");
    let owner = Arc::new(settings::Owner::open(path.clone()));
    let choose = |file: &std::path::Path| {
        owner
            .change(|saved| {
                saved.portable.library = Some(settings::LibrarySetting::Bibtex(file.to_owned()));
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap();
    };
    let (send, loaded) = mpsc::channel();
    let services = Services {
        engine: &|| Ok(Engine::new()?.without_file_watches()),
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &crate::diagnostics::Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
    };
    choose(&first);
    let mut picker = Connection::new(services, Access::Private { paste: false }, path).unwrap();
    let call = |picker: &mut Connection, method, args| match picker
        .answer(method, &args, Instant::now(), |_| unreachable!())
        .unwrap()
    {
        Turned::Reply(reply) => reply.unwrap(),
        _ => unreachable!(),
    };
    let act = |picker: &mut Connection, intent| -> PickerState {
        serde_json::from_value(call(picker, ShellMethod::Act, json!(intent))).unwrap()
    };
    let open = |picker: &mut Connection| {
        let opened = call(picker, ShellMethod::Open, json!({"language":"en-US","resume":true}));
        // A busy computer can take longer than half a second to read even this library.
        let loading = opened["libraries"][0]["condition"] == "loading";
        let mut wait = Duration::from_millis(if loading { 30_000 } else { 500 });
        while let Ok(read) = loaded.recv_timeout(wait) {
            picker.complete_library(read).unwrap();
            wait = Duration::from_millis(500);
        }
    };
    let found = |picker: &mut Connection| {
        let state = act(picker, PickerIntent::Type { query: "tides".into() });
        state
            .screen
            .references()
            .map(|row| row.title.clone())
            .collect::<Vec<_>>()
    };
    open(&mut picker);
    assert_eq!(found(&mut picker), ["Invented Tides"]);
    act(
        &mut picker,
        PickerIntent::Add {
            shown: None,
            details: None,
        },
    );

    choose(&second);
    open(&mut picker);
    assert_eq!(found(&mut picker), ["Lamp Tides"]);
    let state = act(&mut picker, PickerIntent::Type { query: String::new() });
    assert!(
        state.citation.iter().all(|row| !row.added),
        "another library has a citation of its own"
    );

    choose(&first);
    open(&mut picker);
    let state = act(&mut picker, PickerIntent::Preview);
    assert_eq!(state.citation.iter().filter(|row| row.added).count(), 1);
    let shown = json!(state.screen.preview).to_string();
    assert!(shown.contains("Vale") && !shown.contains("Marlowe"), "{shown}");
}

#[test]
fn home_jobs_know_rows_from_browse_and_another_picker_connection() {
    use ibis_core::contract::home::*;
    let rig = Switching::new();
    let file = rig.file(
        "books.bib",
        "@book{atlas,title={Island Atlas},author={Vale, Ann}}\n@book{tide,title={Tide Tables},author={Moss, Cy}}",
    );
    std::fs::write(
        &rig.settings,
        json!({"library":{"bibtex":file},"online_actions":false}).to_string(),
    )
    .unwrap();
    let mut picker = rig.picker();
    picker.open(false);
    picker.act(PickerIntent::Type { query: "Atlas".into() });
    let selected = picker
        .act(PickerIntent::Add {
            shown: None,
            details: None,
        })
        .citation[0]
        .row
        .id
        .clone();
    let mut window = rig.picker();
    window.call(ShellMethod::HomeOverview, json!({"language":"en-US"}));
    let rows = window.call(
        ShellMethod::HomeBrowse,
        json!({"language":"en-US","query":{"query":"Tide","offset":0}}),
    );
    let view: HomeLibraryView = serde_json::from_value(rows).unwrap();
    assert_eq!(view.rows.len(), 1);
    let request = HomeStartRequest {
        language: Language::English,
        library_file: None,
        work: HomeWork::PrepareShare {
            source: HomePackSource::Selection {
                items: vec![selected, view.rows[0].item.clone()],
            },
            choice: HomeShareChoice {
                way: Some(HomeShareAs::Pack),
                ..Default::default()
            },
        },
    };
    let result = run_home_job(&mut window, request);
    assert!(matches!(result, HomeResult::Share { share } if share.preview.len() == 2));
}

fn run_home_job(
    window: &mut Switcher<'_>,
    request: ibis_core::contract::home::HomeStartRequest,
) -> ibis_core::contract::home::HomeResult {
    use ibis_core::contract::events::Event;
    let (wake, ready) = std::sync::mpsc::channel();
    window.picker.changes = Some(Arc::new(
        crate::events::Feed::default()
            .subscribe(move || {
                let _ = wake.send(());
            })
            .unwrap(),
    ));
    window.call(ShellMethod::HomeStart, json!(request));
    loop {
        ready.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        for change in window.picker.drain_changes() {
            if let Event::Job { job } = change
                && !job.running
            {
                return job.result.clone().unwrap_or_else(|| panic!("{}", job.status));
            }
        }
    }
}

#[test]
fn checking_the_library_keeps_the_live_draft_and_its_undo_history() {
    use ibis_core::contract::home::*;
    let rig = Switching::new();
    let file = rig.file("coast.bib", &format!("{COAST}\n@book{{broken,title={{Unclosed\n"));
    std::fs::write(
        &rig.settings,
        json!({"online_actions":false,"show_tips":false}).to_string(),
    )
    .unwrap();
    let mut picker = rig.picker();
    picker.open_with(json!({"language":"en-US","file":file}));
    picker.act(PickerIntent::UseFormat { id: Some("apa".into()) });
    type_in(&mut picker, "vale 17");
    picker.act(add());
    type_in(&mut picker, "moss 32");
    picker.act(add());
    let staged = picker.act(PickerIntent::KeepOrder { on: true });
    assert_eq!(titles(&staged), ["Island Atlas", "Tide Tables"]);
    let mut details = staged.citation[1].details.clone();
    details.prefix = Some("see ".into());
    let draft = picker.act(PickerIntent::Details {
        target: staged.citation[1].edit_target.clone(),
        details,
        keep_search: None,
    });
    let notice = draft.screen.notice.as_ref().unwrap();
    assert_eq!(notice.command, Some(PickerActionId::CheckLibrary));

    // The Library window checks the source on its own connection, even before it has been saved in Settings.
    let mut window = rig.picker();
    let overview: HomeLibraryOverview = serde_json::from_value(window.call(
        ShellMethod::HomeOverview,
        json!({"language":"en-US","library_file":file}),
    ))
    .unwrap();
    let check = overview
        .actions
        .iter()
        .find(|action| matches!(action.target, HomeTarget::CheckLibrary {}))
        .unwrap();
    assert_eq!(notice.action_label.as_ref(), Some(&check.label));
    let result = run_home_job(
        &mut window,
        HomeStartRequest {
            language: Language::English,
            library_file: overview.path,
            work: HomeWork::CheckLibrary {},
        },
    );
    assert!(matches!(result, HomeResult::Report { report } if !report.findings.is_empty()));
    drop(window);

    let returned = picker.act(PickerIntent::RefreshNotice {});
    assert_eq!(cited(&returned), cited(&draft));
    assert!(returned.keep_order && returned.can_undo && returned.resumed.is_none());
    for (entry, page) in returned.citation.iter().zip(["17", "32"]) {
        assert_eq!(entry.details.locator.as_ref().unwrap().value, page);
    }
    assert_eq!(returned.citation[1].details.prefix.as_deref(), Some("see "));
    // The editor still addresses the occurrence on which it opened, before the check.
    let mut continued = returned.citation[1].details.clone();
    continued.suffix = Some(" and following".into());
    let edited = picker.act(PickerIntent::Details {
        target: staged.citation[1].edit_target.clone(),
        details: continued.clone(),
        keep_search: None,
    });
    assert_eq!(edited.citation[1].details, continued);
    let undone = picker.act(PickerIntent::Undo);
    let original = &staged.citation[1];
    let restored = undone
        .citation
        .iter()
        .find(|entry| entry.row.id == original.row.id)
        .unwrap();
    // Undo takes back what the step did. What was written by hand since then stays.
    assert_eq!(restored.details, continued);
    assert_ne!(undone.keep_order, returned.keep_order);
}

/// Opens the picker over a document of an invented app, or over none.
fn over(picker: &mut Switcher<'_>, document: Option<char>) -> PickerState {
    let document = document.map(|id| json!({"name":"Invented Draft.md","identity":id.to_string().repeat(64)}));
    let request = json!({"language":"en-US","app":"com.apple.TextEdit","summoned":true,"history_document":document});
    picker.open_with(request).1.state
}

/// Summons the picker over `document` of `app`, taking back what was collected.
fn back_over(picker: &mut Switcher<'_>, app: Option<&str>, document: Option<char>) -> PickerState {
    let document = document.map(|id| json!({"name":"Invented Draft.md","identity":id.to_string().repeat(64)}));
    let request = json!({"language":"en-US","resume":true,"summoned":true,"app":app,"history_document":document});
    picker.open_with(request).1.state
}

const EDITOR: Option<&str> = Some("com.apple.TextEdit");

/// The app of [`over`] writes APA from here on.
fn in_apa(picker: &mut Switcher<'_>) {
    over(picker, None);
    let scope = picker.call(ShellMethod::Format, json!({}))["format_scope"].clone();
    let apa = json!({"action":"remember","format":"apa","expected":scope});
    picker.call(ShellMethod::ChangeFormat, apa);
}

fn press(state: &PickerState, clicked: Option<ItemRef>) -> PickerIntent {
    PickerIntent::Enter {
        press: None,
        shown: Some(state.revision),
        variant: DeliveryVariant::Primary,
        copy: false,
        run_action: clicked.is_none(),
        clicked,
        page: None,
    }
}

fn delivery_request(state: &PickerState) -> Value {
    let mut request = match &state.deliver {
        Some(order) => json!({"ticket":order.ticket,"content_hash":order.content_hash,"intent":order.intent}),
        None => {
            let preview = state.screen.preview.as_ref().unwrap();
            json!({"ticket":preview.ticket,"content_hash":preview.content_hash,"intent":{"action":"copy"}})
        }
    };
    static DELIVERY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    request["delivery"] = json!(format!("{:032x}", DELIVERY.fetch_add(1, Ordering::Relaxed)));
    request
}

/// Copies what the picker shows, as Return does.
fn deliver(picker: &mut Switcher<'_>, state: &PickerState) -> String {
    deliver_request(picker, state, &delivery_request(state))
}

fn deliver_request(picker: &mut Switcher<'_>, state: &PickerState, request: &Value) -> String {
    let preview = state.screen.preview.as_ref().unwrap();
    let mut written = None;
    let outcome = picker
        .picker
        .answer(
            ShellMethod::Deliver,
            request,
            Instant::now() + Duration::from_secs(5),
            |grant| {
                assert_eq!(grant.text, preview.text);
                written = Some(grant.text.clone());
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap();
    if let Turned::Reply(reply) = &outcome {
        panic!("{reply:?}");
    }
    assert!(matches!(outcome, Turned::Delivered));
    written.unwrap()
}

fn listed(state: &PickerState) -> Vec<&str> {
    let rows = state.screen.sections.iter().flat_map(|section| &section.rows);
    rows.map(|row| row.title.as_str()).collect()
}

fn type_in(picker: &mut Switcher<'_>, query: &str) -> PickerState {
    picker.act(PickerIntent::Type { query: query.into() })
}

fn add() -> PickerIntent {
    PickerIntent::Add {
        shown: None,
        details: None,
    }
}

const COAST: &str = "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2022}}
@book{tide,title={Tide Tables},author={Moss, Cy},year={2020}}
@book{delta,title={River Delta},author={Fen, Bo},year={2021}}";

fn coast(rig: &Switching, more: Value) {
    let file = rig.file("coast.bib", COAST);
    let mut saved = json!({"library":{"bibtex":file},"online_actions":false});
    saved.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    std::fs::write(&rig.settings, saved.to_string()).unwrap();
}

#[test]
fn a_late_word_sample_between_return_and_delivery_keeps_the_placeholder() {
    let rig = Switching::new();
    coast(&rig, json!({"paste":false}));
    let mut picker = rig.picker();
    picker.open(false);
    type_in(&mut picker, "island zzqxv");
    picker.act(PickerIntent::OpenPalette { target: None });
    let mark = type_in(&mut picker, "placeholder");
    assert_eq!(
        mark.palette.as_ref().unwrap().action,
        Some(PickerActionId::LeavePlaceholder)
    );

    // Only the search started by closing Commands should wake this listener.
    let (wake, ready) = std::sync::mpsc::channel();
    picker.picker.services.wake_changes = Arc::new(move || {
        let _ = wake.send(());
    });
    picker.call(ShellMethod::ChangesSubscribe, json!({}));
    let entered = picker.act(press(&mark, None));
    assert!(entered.deliver.as_ref().unwrap().placeholder);
    let request = delivery_request(&entered);
    let connection = &mut picker.picker;
    assert!(connection.session.sample_pending());
    if let Some(due) = connection.session.passage_deadline() {
        connection.session.start_passages(&connection.engine, due);
    }
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        ready
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .unwrap();
        if connection.drain_changes().into_iter().any(|change| {
            matches!(change,
                Event::Picker { state } if state.revision > entered.revision && state.deliver.is_none()
                    && state.screen.sections.iter().any(|s| s.word.as_deref() == Some("island"))
            )
        }) {
            break;
        }
    }
    // A passive request from the shell can arrive before the grant too.
    assert!(picker.act(PickerIntent::Preview).deliver.is_none());
    let outcome = picker
        .picker
        .answer(
            ShellMethod::Deliver,
            &request,
            Instant::now() + Duration::from_secs(5),
            |grant| {
                assert_eq!(grant.text, "[cite: island zzqxv]");
                assert_eq!(grant.plan.action, DeliveryAction::Copy);
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap();
    assert!(matches!(outcome, Turned::Delivered));
    let mut replay = request;
    replay["delivery"] = json!("a".repeat(32));
    assert!(picker.reply(ShellMethod::Deliver, replay).is_err());
}

#[test]
fn a_placeholder_copies_the_source_search_once_and_never_becomes_a_recent_citation() {
    let rig = Switching::new();
    coast(&rig, json!({"paste":false}));
    let mut picker = rig.picker();
    picker.open(false);
    let issue = |picker: &mut Switcher<'_>| {
        type_in(picker, "Rivera, marsh maps, p. 42");
        picker.act(PickerIntent::OpenPalette { target: None });
        let mark = type_in(picker, "placeholder");
        assert_eq!(
            mark.palette.as_ref().unwrap().action,
            Some(PickerActionId::LeavePlaceholder)
        );
        let entered = picker.act(press(&mark, None));
        assert_eq!(entered.query, "Rivera, marsh maps, p. 42");
        assert!(!entered.deliver.as_ref().unwrap().intent.promised_paste());
        delivery_request(&entered)
    };
    let stale = issue(&mut picker);
    type_in(&mut picker, "other words");
    assert!(picker.reply(ShellMethod::Deliver, stale).is_err());

    let mut changed = issue(&mut picker);
    changed["intent"] = json!({"action":"return","shown":"paste","shown_reason":null});
    assert!(picker.reply(ShellMethod::Deliver, changed).is_err());

    let cancelled = issue(&mut picker);
    let outcome = picker.picker.answer(
        ShellMethod::Deliver,
        &cancelled,
        Instant::now() + Duration::from_secs(5),
        |_| Ok(DeliveryAck::Stopped),
    );
    assert!(matches!(outcome, Ok(Turned::Delivered)));
    assert_eq!(picker.act(PickerIntent::Preview).query, "Rivera, marsh maps, p. 42");

    let request = issue(&mut picker);
    let outcome = picker
        .picker
        .answer(
            ShellMethod::Deliver,
            &request,
            Instant::now() + Duration::from_secs(5),
            |grant| {
                assert_eq!(grant.plan.action, DeliveryAction::Copy);
                assert_eq!(grant.text, "[cite: Rivera, marsh maps, p. 42]");
                assert!(grant.word.is_none() && grant.html.is_none() && grant.rtf.is_none());
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap();
    assert!(matches!(outcome, Turned::Delivered));
    assert!(picker.picker.history().last(&rig.settings).is_none());
    assert!(picker.picker.session.draft().is_empty());
    let id = &request["delivery"];
    picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":id,"effect":{"outcome":"copied"}}),
    );
    picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":id,"effect":delivery::CLIPBOARD_CHANGED}),
    );
    assert_eq!(picker.act(PickerIntent::Preview).query, "Rivera, marsh maps, p. 42");
    assert!(picker.reply(ShellMethod::Deliver, request).is_err());
}

#[test]
fn a_fast_return_delivers_once_and_the_receipt_explains_the_missing_page() {
    let mut explanation = String::new();
    for fast in [false, true] {
        let rig = Switching::new();
        coast(&rig, json!({}));
        let mut picker = rig.picker();
        picker.open_with(json!({"language":"en-US","rows_first":fast}));
        picker.act(PickerIntent::UseFormat {
            id: Some("ieee".into()),
        });
        let typed = type_in(&mut picker, "vale p. 42");
        assert_eq!(typed.screen.preview_pending, fast);
        if !fast {
            explanation = typed.screen.left_out.unwrap();
            assert!(explanation.contains("page"));
        }
        let entered = picker.act(PickerIntent::Enter {
            press: Some(1),
            shown: Some(typed.revision),
            variant: DeliveryVariant::Primary,
            copy: false,
            run_action: true,
            clicked: None,
            page: None,
        });
        let press = entered.deliver.as_ref().unwrap();
        assert_eq!(press.press, 1);
        assert_eq!(press.ticket, entered.screen.preview.as_ref().unwrap().ticket);
        assert_eq!(entered.screen.left_out.is_none(), fast);
        let request = delivery_request(&entered);
        deliver_request(&mut picker, &entered, &request);
        let receipt = picker.call(
            ShellMethod::DeliveryReceipt,
            json!({"delivery":request["delivery"],"effect":{"outcome":"copied","reason":null}}),
        );
        let text = receipt["text"].as_str().unwrap();
        assert_eq!(text.matches(explanation.as_str()).count(), usize::from(fast));
        if fast {
            assert_eq!(receipt["show"], true);
            let until = Instant::now() + Duration::from_secs(5);
            let retry = picker
                .picker
                .answer(ShellMethod::Deliver, &request, until, |_| panic!("second write"))
                .unwrap();
            assert!(matches!(retry, Turned::Reply(Err(_))));
        }
        assert!(picker.act(PickerIntent::Preview).deliver.is_none());
    }
}

#[test]
fn before_typing_the_citations_of_this_document_are_there_to_make_again() {
    let rig = Switching::new();
    coast(&rig, json!({}));
    let mut picker = rig.picker();
    in_apa(&mut picker);

    // A document without citations starts as before, with papers.
    let first = over(&mut picker, Some('a'));
    assert!(first.screen.sections.iter().all(|section| section.title.is_none()));
    assert!(listed(&first).iter().all(|title| !title.contains('(')));

    let typed = type_in(&mut picker, "vale 71");
    let one = deliver(&mut picker, &typed);
    over(&mut picker, Some('a'));
    type_in(&mut picker, "moss 12");
    picker.act(add());
    type_in(&mut picker, "fen");
    let both = picker.act(add());
    let two = deliver(&mut picker, &both);
    assert_eq!(
        (one.as_str(), two.as_str()),
        ("(Vale, 2022, p. 71)", "(Fen, 2021; Moss, 2020, p. 12)")
    );

    // An Ibis that starts anew knows them too, the last one first.
    drop(picker);
    let mut picker = rig.picker();
    let state = over(&mut picker, Some('a'));
    assert_eq!(listed(&state), [two.as_str(), one.as_str()]);
    let section = &state.screen.sections[0];
    assert_eq!(section.title.as_deref(), Some("Cited in this document"));
    assert!(section.heading);
    assert_eq!(
        section.rows[0].full_byline,
        "\u{2068}Tide Tables\u{2069}, and 1 more · just now"
    );
    assert_eq!(section.rows[1].full_byline, "Island Atlas · just now");
    let shown = section.rows[0].citation.as_ref().unwrap();
    let text: String = shown
        .nodes
        .iter()
        .flat_map(|n| &n.content)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(text, two);

    // The first is ready: the screen shows it, and Return makes it whole, pages and all.
    assert_eq!(state.highlight.as_ref(), Some(&section.rows[0].id));
    assert_eq!(state.screen.preview.as_ref().unwrap().text, two);
    let entered = picker.act(press(&state, None));
    assert!(entered.deliver.is_some());
    assert_eq!(entered.screen.preview.as_ref().unwrap().text, two);
    assert_eq!(deliver(&mut picker, &entered), text);
    // So does a press on another.
    let reopened = over(&mut picker, Some('a'));
    let clicked = picker.act(press(&reopened, Some(section.rows[1].id.clone())));
    assert!(clicked.deliver.is_some());
    assert_eq!(deliver(&mut picker, &clicked), one);
    assert_eq!(listed(&over(&mut picker, Some('a'))), [one.as_str(), two.as_str()]);

    // Another document has nothing to repeat, and neither has an app that names none.
    for document in [Some('b'), None] {
        let other = over(&mut picker, document);
        assert!(!listed(&other).is_empty());
        assert!(listed(&other).iter().all(|title| !title.contains('(')));
    }
    // Without a document only the reference is remembered.
    type_in(&mut picker, "fen 13");
    let nowhere = picker.act(add());
    deliver(&mut picker, &nowhere);
    let app = over(&mut picker, None);
    assert!(listed(&app).contains(&"River Delta"));
    assert!(listed(&app).iter().all(|title| !title.contains('(')));
    let saved = std::fs::read_to_string(rig.settings.with_file_name("recents.json")).unwrap();
    assert!(!saved.contains(r#""value":"13""#));
    assert_eq!(listed(&over(&mut picker, Some('a'))), [one.as_str(), two.as_str()]);
}

#[test]
fn a_citation_to_repeat_can_be_changed_first_and_is_gone_while_searching() {
    let rig = Switching::new();
    coast(&rig, json!({}));
    let mut picker = rig.picker();
    in_apa(&mut picker);
    over(&mut picker, Some('a'));
    type_in(&mut picker, "moss 12");
    picker.act(add());
    type_in(&mut picker, "fen");
    let both = picker.act(add());
    let two = deliver(&mut picker, &both);

    let state = over(&mut picker, Some('a'));
    assert_eq!(listed(&state), [two.as_str()]);
    // Nothing on it acts on a single paper: it stands for two.
    assert!(state.screen.row_menus.is_empty());
    let target = &state
        .citation
        .iter()
        .find(|entry| entry.row.title == "River Delta")
        .unwrap()
        .edit_target;
    let edited = picker.act(PickerIntent::Details {
        target: target.clone(),
        details: PickerDetails {
            locator: Some(ibis_core::contract::Locator {
                term: ibis_core::contract::LocatorTerm::Page,
                value: "9".into(),
            }),
            ..PickerDetails::default()
        },
        keep_search: None,
    });
    assert_eq!(
        edited.screen.preview.as_ref().unwrap().text,
        "(Fen, 2021, p. 9; Moss, 2020, p. 12)"
    );
    assert_eq!(cited(&edited).len(), 2);
    // With a citation begun, the list has papers for it, and Undo brings the citations back.
    assert!(listed(&edited).iter().all(|title| !title.contains('(')));
    let undone = picker.act(PickerIntent::Undo);
    assert_eq!(cited(&undone), []);
    assert_eq!(listed(&undone), [two.as_str()]);

    assert_eq!(listed(&type_in(&mut picker, "atlas")), ["Island Atlas"]);
    assert_eq!(listed(&type_in(&mut picker, "")), [two.as_str()]);
    // Another format writes it another way.
    let latex = picker.act(PickerIntent::UseFormat {
        id: Some("cite".into()),
    });
    assert_eq!(listed(&latex), [r"\cite[p.~12]{tide}, \cite{delta}"]);
}

const TIDES: &str = "@dataset{tides, title={Invented Tides}, author={Vale, Avery}, date={2025-03-04}, version={1.2}, doi={10.5555/tides.v1}}";

#[test]
fn check_library_offers_the_changed_dataset_only_after_a_successful_citation() {
    use ibis_core::contract::home::*;
    let rig = coast_library();
    let file = rig.file("coast.bib", TIDES);
    let mut picker = rig.picker();
    in_apa(&mut picker);
    // No document identity is available on some systems.
    over(&mut picker, None);
    let state = type_in(&mut picker, "tides");
    assert!(crate::recents::versions(&rig.settings).is_empty());
    picker
        .picker
        .answer(
            ShellMethod::Deliver,
            &delivery_request(&state),
            Instant::now() + Duration::from_secs(5),
            |_| Ok(DeliveryAck::Declined),
        )
        .unwrap();
    assert!(crate::recents::versions(&rig.settings).is_empty());
    drop(picker);
    let mut picker = rig.picker();
    over(&mut picker, None);
    let state = type_in(&mut picker, "tides");
    deliver(&mut picker, &state);
    drop(picker);
    let history = std::fs::read_to_string(crate::recents::file(&rig.settings)).unwrap();
    assert!(!history.contains("Invented Tides"));
    let current = TIDES
        .replace("1.2", "2.0")
        .replace("2025-03-04", "2026-05-06")
        .replace("v1", "v2");
    rig.file("coast.bib", &current);
    let mut window = rig.picker();
    let mut run = |work| {
        run_home_job(
            &mut window,
            HomeStartRequest {
                language: Language::English,
                library_file: Some(file.clone()),
                work,
            },
        )
    };
    let HomeResult::Report { report } = run(HomeWork::CheckLibrary {}) else {
        panic!()
    };
    let (finding, offer) = report
        .findings
        .iter()
        .find_map(|row| match row.action.as_ref()?.target {
            HomeTarget::SaveRevision { offer, .. } => Some((row, offer)),
            _ => None,
        })
        .unwrap();
    for value in ["1.2", "2025-03-04", "tides.v1", "2.0", "2026-05-06", "tides.v2"] {
        assert!(finding.text.contains(value), "{}", finding.text);
    }
    let path = rig.home.path().join("updated.json");
    assert!(!path.exists());
    let destination = path.to_str().unwrap().to_owned();
    let HomeResult::Report { report } = run(HomeWork::SaveRevision {
        offer,
        destination: destination.clone(),
    }) else {
        panic!()
    };
    assert_eq!(report.saved, Some(destination));
    let bytes = std::fs::read_to_string(path).unwrap();
    let saved: Vec<Value> = serde_json::from_str(&bytes).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["citation-key"], "tides");
    assert_eq!(saved[0]["version"], "2.0");
    assert!(!bytes.contains("tides.v1") && !bytes.contains("TextEdit"));
    assert_eq!(std::fs::read_to_string(file).unwrap(), current);
    assert_eq!(
        crate::recents::versions(&rig.settings)[0].revision.version.as_deref(),
        Some("1.2")
    );
}

#[test]
fn a_mixed_citation_retains_the_dataset_without_offering_a_partial_repeat() {
    let rig = coast_library();
    rig.file("coast.bib", TIDES);
    let mut first = rig.picker();
    over(&mut first, Some('b'));
    let state = type_in(&mut first, "tides");
    deliver(&mut first, &state);
    drop(first);
    assert_eq!(
        crate::recents::versions(&rig.settings)[0].revision.version.as_deref(),
        Some("1.2")
    );

    let updated = TIDES.replace("1.2", "2.0");
    rig.file(
        "coast.bib",
        &format!("{updated}\n@book{{atlas,title={{Island Atlas}}}}"),
    );
    let mut picker = rig.picker();
    let open = |picker: &mut Switcher<'_>| {
        picker
            .open_with(json!({
                "language":"en-US","app":"org.invented.Writer","summoned":true,
                "history_document":{"name":"Invented Draft.md","identity":"a".repeat(64)}
            }))
            .1
            .state
    };
    open(&mut picker);
    type_in(&mut picker, "island");
    picker.act(add());
    type_in(&mut picker, "tides");
    let both = picker.act(add());
    assert_eq!(both.citation.len(), 2);
    let text = deliver(&mut picker, &both);
    drop(picker);
    let history = crate::recents::versions(&rig.settings);
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].revision.version.as_deref(), Some("2.0"));
    let mut picker = rig.picker();
    let opened = open(&mut picker);
    assert!(!listed(&opened).contains(&text.as_str()));
    assert!(
        opened
            .screen
            .sections
            .iter()
            .all(|s| s.title.as_deref() != Some("Cited in this document"))
    );
    drop(picker);

    // An unversioned citation must not resurrect the first app's version.
    let unversioned = TIDES.replace("date={2025-03-04}, version={1.2}, ", "");
    rig.file("coast.bib", &unversioned);
    let mut last = rig.picker();
    open(&mut last);
    let state = type_in(&mut last, "tides");
    deliver(&mut last, &state);
    drop(last);
    assert!(crate::recents::versions(&rig.settings).is_empty());
}

#[test]
fn a_date_only_review_cannot_overwrite_a_set_or_outlive_a_changed_work_or_history_clear() {
    use crate::{ReferenceSetEdit, ReferenceSetRequest, ReferenceSetResult};
    let rig = coast_library();
    let original = TIDES.replace("version={1.2}, ", "");
    let file = rig.file("coast.bib", &original);
    let mut picker = rig.picker();
    in_apa(&mut picker);
    over(&mut picker, Some('a'));
    let state = type_in(&mut picker, "tides");
    deliver(&mut picker, &state);
    drop(picker);
    let cancel = Cancellation::default();
    let path = rig.home.path().join("new.json");
    let engine = |text: &str| {
        rig.file("coast.bib", text);
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(rig.settings.clone());
        engine.open_file(Path::new(&file), &cancel).unwrap();
        engine
    };
    let review = |engine: &Engine, confirm| {
        engine.edit_reference_set(
            &ReferenceSetRequest {
                path: path.clone(),
                edit: ReferenceSetEdit::Cited {
                    key: "tides".into(),
                    confirm,
                },
            },
            &cancel,
        )
    };
    let current = original.replace("2025-03-04", "2025-03-05");
    let unchanged = engine(&original);
    let ReferenceSetResult::Reviewed { review: same } = review(&unchanged, None).unwrap() else {
        panic!()
    };
    assert!(same.confirm.is_none());
    let changed = engine(&current);
    assert!(changed.for_ai_app().recent_revisions(&cancel).unwrap().is_empty());
    let ReferenceSetResult::Reviewed { review: preview } = review(&changed, None).unwrap() else {
        panic!()
    };
    assert_eq!(preview.cited.issued.as_deref(), Some("2025-03-04"));
    assert!(preview.confirm.is_some());
    assert!(!path.exists());
    std::fs::write(&path, "[]").unwrap();
    assert_eq!(
        review(&changed, preview.confirm.clone()).unwrap_err().reason,
        Some(ErrorReason::DestinationExists)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]");
    std::fs::remove_file(&path).unwrap();
    // The library changed while the save dialog was open, before a watcher published it.
    rig.file("coast.bib", &current.replace("03-05", "03-06"));
    assert!(matches!(
        review(&changed, preview.confirm.clone()).unwrap(),
        ReferenceSetResult::Unavailable {}
    ));
    assert!(!path.exists());
    for different in [
        current.replace("03-05", "03-06"),
        current.replace("date=", "publisher={Elsewhere}, date="),
        current.replace("Invented Tides", "Different Study"),
        current.replace("Vale", "Moss"),
        format!("{current}\n{original}"),
    ] {
        assert!(matches!(
            review(&engine(&different), preview.confirm.clone()).unwrap(),
            ReferenceSetResult::Unavailable {}
        ));
        assert!(!path.exists());
    }
    history::History::open(&rig.settings).forget().unwrap();
    assert!(crate::recents::versions(&rig.settings).is_empty());
    assert!(matches!(
        review(&engine(&current), preview.confirm).unwrap(),
        ReferenceSetResult::Unavailable {}
    ));
    assert!(!path.exists());
}

#[test]
fn a_citation_is_offered_again_only_whole_and_only_with_history_on() {
    let rig = Switching::new();
    coast(&rig, json!({}));
    let mut picker = rig.picker();
    in_apa(&mut picker);
    over(&mut picker, Some('a'));
    type_in(&mut picker, "moss 12");
    picker.act(add());
    type_in(&mut picker, "fen");
    let both = picker.act(add());
    deliver(&mut picker, &both);
    drop(picker);

    // One of its papers is another work now.
    rig.file(
        "coast.bib",
        &COAST
            .replace("River Delta", "Glacier Songs")
            .replace("Fen, Bo", "Holt, Di"),
    );
    let mut picker = rig.picker();
    let changed = over(&mut picker, Some('a'));
    assert!(listed(&changed).iter().all(|title| !title.contains('(')));
    drop(picker);

    coast(&rig, json!({"recent_citations":false}));
    let mut off = rig.picker();
    assert!(
        listed(&over(&mut off, Some('a')))
            .iter()
            .all(|title| !title.contains('('))
    );
    let saved = std::fs::read_to_string(rig.settings.with_file_name("recents.json")).unwrap_or_default();
    assert!(!saved.contains("cited"), "{saved}");
}

#[test]
fn a_page_is_offered_only_where_the_citations_made_here_have_pages() {
    let rig = Switching::new();
    coast(&rig, json!({}));
    let mut picker = rig.picker();
    in_apa(&mut picker);
    let offers = |state: &PickerState| state.screen.add_page.is_some();
    let mut cite = |query: &str| {
        over(&mut picker, Some('a'));
        let state = type_in(&mut picker, query);
        let offered = offers(&state);
        deliver(&mut picker, &state);
        offered
    };
    assert!(!cite("vale"), "a citation without a page is complete");
    assert!(!cite("moss"));
    assert!(!cite("fen 13"), "it has one");
    assert!(!cite("vale"), "one citation of three has a page");
    assert!(!cite("moss 12"));
    // The older two without a page still count, and they are two of four.
    assert!(cite("fen"), "half of them have one");
    // To make one again is not to be asked about it.
    let state = over(&mut picker, Some('a'));
    assert_eq!(listed(&state)[0], "(Fen, 2021)");
    assert!(!offers(&state));
    // Another document is another habit.
    over(&mut picker, Some('b'));
    assert!(!offers(&type_in(&mut picker, "vale")));

    coast(&rig, json!({"always_add_page":true}));
    over(&mut picker, Some('b'));
    assert!(offers(&type_in(&mut picker, "vale")));
}

fn in_document(picker: &mut Switcher<'_>) -> PickerState {
    over(picker, Some('a'))
}

#[test]
fn only_a_bare_citation_can_be_repeated_from_a_screen_or_selection() {
    let rig = Switching::new();
    coast(&rig, json!({}));
    let mut picker = rig.picker();
    in_apa(&mut picker);
    let selected = |text: &str| PickerIntent::Selected { text: text.into() };
    in_document(&mut picker);
    let screen = picker.act(PickerIntent::ScreenText {
        lines: vec!["vale 71".into()],
    });
    assert_eq!(deliver(&mut picker, &screen), "(Vale, 2022, p. 71)");
    in_document(&mut picker);
    picker.act(selected("vale"));
    type_in(&mut picker, "vale 92");
    picker.act(add());
    assert!(!rig.settings.with_file_name("picker-draft.json").exists());
    type_in(&mut picker, "moss");
    let both = picker.act(add());
    assert!(deliver(&mut picker, &both).contains("92"));
    let saved = std::fs::read_to_string(rig.settings.with_file_name("recents.json")).unwrap();
    assert!(!saved.contains("cited"), "{saved}");
    in_document(&mut picker);
    let bare = picker.act(selected("vale"));
    let expected = deliver(&mut picker, &bare);
    assert_eq!(listed(&in_document(&mut picker)), [expected.as_str()]);
    picker.act(selected("vale 71"));
    picker.act(PickerIntent::ClearSearch);
    let fresh = type_in(&mut picker, "moss 12");
    let typed = deliver(&mut picker, &fresh);
    assert_eq!(listed(&in_document(&mut picker))[0], typed);
}

fn history_off() -> SettingsChangeRequest {
    SettingsChangeRequest::Set {
        key: Preference::RecentCitations,
        value: PreferenceValue::Switch(false),
    }
}

fn remembered(rig: &Switching) -> (Switcher<'_>, PickerState) {
    let mut picker = rig.picker();
    in_apa(&mut picker);
    in_document(&mut picker);
    let typed = type_in(&mut picker, "vale 71");
    let text = deliver(&mut picker, &typed);
    let first = in_document(&mut picker);
    assert_eq!(listed(&first), [text.as_str()]);
    (picker, first)
}

fn coast_library() -> Switching {
    let rig = Switching::new();
    coast(&rig, json!({}));
    rig
}

fn replace_copy(picker: &mut Switcher<'_>, state: &PickerState) {
    let request = delivery_request(state);
    deliver_request(picker, state, &request);
    let id = &request["delivery"];
    picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":id,"effect":{"outcome":"copied"}}),
    );
    let retry = picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":id,"effect":delivery::CLIPBOARD_CHANGED}),
    );
    assert_eq!(retry["effect"]["outcome"], "write-failed");
}

#[test]
fn a_replaced_copy_does_not_revive_a_removed_work_in_a_key_list() {
    let rig = Switching::new();
    let books = rig.file(
        "books.bib",
        "@book{vale2024,title={Imaginary lanterns},author={Vale, Mira},year={2024}}
         @book{fen2023,title={Invented bridges},author={Fen, Tavi},year={2023}}",
    );
    let mut picker = rig.picker();
    picker.choose(&books);
    in_apa(&mut picker);
    in_document(&mut picker);
    let query = "fen2023, vale2024";
    let removed = crate::picker::tests::add_then_remove(&mut picker.picker.session, &picker.picker.engine, query);
    assert_eq!(removed.screen.preview.as_ref().unwrap().text, "(Vale, 2024)");
    replace_copy(&mut picker, &removed);

    let retry = picker.act(PickerIntent::Preview);
    assert!(retry.query.is_empty());
    assert_eq!(retry.citation.len(), 1);
    assert_eq!(titles(&retry), ["Imaginary lanterns"]);
    assert_eq!(retry.screen.preview.unwrap().text, "(Vale, 2024)");
    let typed = type_in(&mut picker, query);
    assert_eq!(typed.citation.len(), 2);
    assert_eq!(typed.screen.preview.unwrap().text, "(Fen, 2023; Vale, 2024)");
}

#[test]
fn a_replaced_copy_keeps_missing_papers_in_place_and_the_waiting_draft() {
    let rig = coast_library();
    let mut picker = rig.picker();
    in_apa(&mut picker);
    in_document(&mut picker);
    type_in(&mut picker, "fen 13");
    assert_eq!(titles(&picker.act(add())), ["River Delta"]);
    let waiting = picker.picker.session.draft();
    picker.act(PickerIntent::StartOver);
    for query in ["vale 71", "moss 12"] {
        type_in(&mut picker, query);
        picker.act(add());
    }
    picker.picker.session.keep_editor_citation(Some(waiting.clone()));
    picker.act(PickerIntent::Dismiss);
    let collected = picker.picker.session.draft();
    assert_eq!(collected.items.len(), 2);
    assert_eq!(collected.waiting.as_deref(), Some(&waiting));
    drop(picker);

    let missing = COAST
        .lines()
        .filter(|line| !line.contains("Moss"))
        .collect::<Vec<_>>()
        .join("\n");
    rig.file("coast.bib", &missing);
    let mut picker = rig.picker();
    let shown = picker.open(false).1.state;
    assert_eq!(titles(&shown), ["Island Atlas"]);
    replace_copy(&mut picker, &shown);
    let recovered = picker.picker.session.draft();
    assert_eq!(recovered.items, collected.items);
    assert_eq!(recovered.waiting.as_deref(), Some(&waiting));
    drop(picker);

    rig.file("coast.bib", COAST);
    let mut picker = rig.picker();
    picker.open(false);
    assert_eq!(picker.picker.session.draft().items, collected.items);
    assert_eq!(titles(&picker.act(PickerIntent::Undo)), ["River Delta"]);
}

#[test]
fn a_replaced_copy_keeps_a_screen_page_only_in_memory() {
    for staged in [false, true] {
        let rig = coast_library();
        let mut picker = rig.picker();
        in_apa(&mut picker);
        in_document(&mut picker);
        let mut state = picker.act(PickerIntent::ScreenText {
            lines: vec!["vale 71".into()],
        });
        if staged {
            picker.act(add());
            type_in(&mut picker, "moss 12");
            state = picker.act(add());
        }
        replace_copy(&mut picker, &state);
        let draft = picker.picker.session.draft();
        assert_eq!(draft.items[0].details.locator.as_ref().unwrap().value, "71");
        let saved = std::fs::read_to_string(rig.settings.with_file_name("picker-draft.json")).unwrap_or_default();
        assert!(!saved.contains("Island Atlas"), "{saved}");
        assert_eq!(saved.contains("Tide Tables"), staged);
    }
}

#[test]
fn a_replaced_copy_forgets_only_its_repeated_entries_on_clear() {
    for staged in [false, true] {
        let rig = coast_library();
        let (mut picker, mut state) = remembered(&rig);
        if staged {
            picker.act(add());
            type_in(&mut picker, "moss");
            state = picker.act(add());
        }
        replace_copy(&mut picker, &state);
        assert_eq!(picker.picker.session.draft().items.len(), state.citation.len());
        rig.picker().picker.history().forget().unwrap();
        let expected = if staged { vec!["Tide Tables"] } else { vec![] };
        assert_eq!(titles(&picker.act(PickerIntent::Preview)), expected);
        let saved = std::fs::read_to_string(rig.settings.with_file_name("picker-draft.json")).unwrap_or_default();
        assert!(!saved.contains("Island Atlas"), "{saved}");
    }
}

#[test]
fn a_clear_retires_the_marked_row_and_prepared_delivery() {
    for change in [Some(SettingsChangeRequest::ClearHistory {}), Some(history_off()), None] {
        let rig = coast_library();
        let (mut picker, row) = remembered(&rig);
        let entered = picker.act(press(&row, None));
        assert!(entered.deliver.is_some());
        if let Some(change) = change {
            rig.picker().call(ShellMethod::SettingsChange, json!(change));
        } else {
            history::History::open(&rig.settings).forget().unwrap();
        }
        assert!(picker.reply(ShellMethod::Deliver, delivery_request(&entered)).is_err());
        // Simulate a watcher that reported the change after delivery.
        picker.picker.history().dirty.store(true, Ordering::Release);
        let after = picker.act(press(&row, None));
        assert!(after.deliver.is_none());
        assert_ne!(after.highlight, row.highlight);
        assert!(!listed(&after).iter().any(|text| text.contains("71")));
    }
}

#[test]
fn a_repeat_checks_the_work_and_its_pages_after_reopening() {
    for (before, after, doi, offered) in [
        ("Vale, Ann", "Vale, Ada", true, false),
        ("2022", "2023", true, false),
        ("10.1234/one", "10.1234/two", true, false),
        ("Island Atlas", "Island Atlas revised", true, true),
        ("Island Atlas", "Island Atlas revised", false, false),
        ("pages={10--80}", "pages={10--20}", true, false),
    ] {
        let rig = coast_library();
        let doi = if doi { ",doi={10.1234/one}" } else { "" };
        let old = COAST.replace("year={2022}", &format!("year={{2022}},pages={{10--80}}{doi}"));
        rig.file("coast.bib", &old);
        drop(remembered(&rig));
        rig.file("coast.bib", &old.replace(before, after));
        let state = in_document(&mut rig.picker());
        let has_page = listed(&state).iter().any(|row| row.contains("71"));
        assert_eq!(has_page, offered, "{after}");
    }
}

#[test]
fn add_stages_the_repeat_on_the_displayed_screen() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    let search = type_in(&mut picker, "moss");
    let shown = picker.act(PickerIntent::ClearSearch);
    let stage = |revision| PickerIntent::Add {
        shown: Some(revision),
        details: None,
    };
    assert!(cited(&picker.act(stage(search.revision))).is_empty());
    let added = picker.act(stage(shown.revision));
    assert_eq!(titles(&added), ["Island Atlas"]);
    assert_eq!(added.citation[0].details.locator.as_ref().unwrap().value, "71");
}

#[test]
fn a_staged_repeat_still_checks_the_work_and_page_after_dismissal() {
    for (before, after, valid) in [
        ("10.1234/one", "10.1234/two", false),
        ("pages={10--80}", "pages={10--20}", false),
        ("pages={10--80}", "pages={60--90}", true),
        ("Island Atlas", "Revised charts", true),
    ] {
        let rig = coast_library();
        let old = COAST.replace("year={2022}", "year={2022},pages={10--80},doi={10.1234/one}");
        rig.file("coast.bib", &old);
        let (mut picker, _) = remembered(&rig);
        assert_eq!(titles(&picker.act(add())), ["Island Atlas"]);
        picker.act(PickerIntent::Dismiss);
        drop(picker);
        rig.file("coast.bib", &old.replace(before, after));
        let mut picker = rig.picker();
        let restored = back_over(&mut picker, EDITOR, Some('a'));
        assert_eq!(cited(&restored).len(), usize::from(valid), "{after}");
        if valid {
            assert_eq!(restored.citation[0].details.locator.as_ref().unwrap().value, "71");
        } else {
            assert!(
                restored.citation.iter().all(|entry| entry.details.locator.is_none()),
                "{after}"
            );
        }
        rig.picker().picker.history().forget().unwrap();
        picker.act(PickerIntent::Preview);
        assert!(picker.picker.session.draft().is_empty());
    }
}

/// Every opening that is not on the document a repeat came from.
const ELSEWHERE: [(Option<&str>, Option<char>); 4] = [
    (EDITOR, Some('b')),
    (Some("com.example.invented"), Some('a')),
    (EDITOR, None),
    (None, Some('a')),
];

fn saved_draft(rig: &Switching) -> String {
    std::fs::read_to_string(rig.settings.with_file_name("picker-draft.json")).unwrap_or_default()
}

/// Closes the picker and summons it again: the same one when `warm`, else as after a restart.
fn again_over<'a>(
    rig: &'a Switching,
    mut picker: Switcher<'a>,
    warm: bool,
    (app, document): (Option<&str>, Option<char>),
) -> (Switcher<'a>, PickerState) {
    picker.act(PickerIntent::Dismiss);
    if !warm {
        drop(picker);
        picker = rig.picker();
    }
    let state = back_over(&mut picker, app, document);
    (picker, state)
}

#[test]
fn writer_repeat_belongs_to_the_launch_and_document_that_requested_it() {
    let rig = coast_library();
    let mut picker = rig.picker();
    let writer = crate::libreoffice::app().id;
    let offer = |id: &str| {
        let token = crate::library::identity::random_id().unwrap();
        let opening: crate::libreoffice::Opening = serde_json::from_value(json!({
            "token":token, "document":{"name":"Invented.odt","identity":id.repeat(64)}
        }))
        .unwrap();
        opening.offer_beside(&rig.settings)
    };
    let open = |app: &str, token: Option<String>, summoned| {
        json!({
            "language":"en-US", "resume":true, "summoned":summoned, "app":app, "writer_token":token,
        })
    };
    let first = offer("a").unwrap();
    picker.open_with(open(&writer, Some(first.clone()), true));
    assert_eq!(
        picker.picker.history_document.as_ref().unwrap().identity,
        "a".repeat(64)
    );
    let scope = picker.call(ShellMethod::Format, json!({}))["format_scope"].clone();
    picker.call(
        ShellMethod::ChangeFormat,
        json!({"action":"remember","format":"apa","expected":scope}),
    );
    let typed = type_in(&mut picker, "vale 71");
    let written = deliver(&mut picker, &typed);
    let again = offer("a").unwrap();
    let state = picker.open_with(open(&writer, Some(again.clone()), true)).1.state;
    assert_eq!(listed(&state), [written.as_str()]);
    let mut reload = open(&writer, Some(again), false);
    reload["reload"] = json!(true);
    picker.open_with(reload);
    assert!(picker.picker.writer_binding.token().is_some());
    let other = picker.open_with(open(&writer, offer("b"), true)).1.state;
    assert!(!listed(&other).contains(&written.as_str()));
    for request in [
        open(&writer, Some(first), true),
        open("com.example.invented", offer("a"), true),
        open("", offer("a"), true),
    ] {
        picker.open_with(request);
        assert!(picker.picker.history_document.is_none());
        assert!(picker.picker.writer_binding == WriterBinding::Unverified);
    }
    for app in [&writer[..], "com.example.invented"] {
        picker.open_with(open(app, None, true));
        assert!(picker.picker.history_document.is_none());
        assert!(picker.picker.writer_binding == WriterBinding::Ordinary);
    }
    coast(&rig, json!({"recent_citations":false}));
    assert!(offer("a").is_none());
}

#[test]
fn opened_from_writer_the_picker_shows_the_papers_own_style() {
    let rig = coast_library();
    let mut picker = rig.picker();
    let writer = crate::libreoffice::app().id;
    let mut open = |style: Option<&str>| {
        let prefs = |style| format!(r#"<data data-version="3"><style id="{style}"/><prefs/></data>"#);
        // Writer keeps long preferences in pieces, in no set order.
        let properties = style.map_or(json!([]), |style| {
            let text = prefs(style);
            json!([["ZOTERO_PREF_2", &text[30..]], ["ZOTERO_PREF_1", &text[..30]]])
        });
        let opening: crate::libreoffice::Opening = serde_json::from_value(json!({
            "token":crate::library::identity::random_id().unwrap(), "properties":properties,
            "document":{"name":"Invented.odt","identity":"a".repeat(64)}
        }))
        .unwrap();
        let token = opening.offer_beside(&rig.settings).unwrap();
        picker.open_with(json!({"language":"en-US","summoned":true,"app":writer,"writer_token":token}));
        let typed = type_in(&mut picker, "vale 71");
        (typed.format.unwrap(), typed.screen.preview.unwrap().text)
    };
    let usual = open(None);
    let own = open(Some("http://www.zotero.org/styles/ieee"));
    assert_eq!(
        (own.0.as_str(), own.1.as_str()),
        ("ieee", "A. Vale, Island Atlas. 2022.")
    );
    assert_eq!(open(None), usual, "the next paper has its own style");
    assert_ne!(usual, own);
}

#[test]
fn a_staged_repeat_returns_only_to_its_own_document() {
    for warm in [true, false] {
        let rig = coast_library();
        let (mut picker, _) = remembered(&rig);
        let staged = picker.act(add());
        let (_, back) = again_over(&rig, picker, warm, (EDITOR, Some('a')));
        assert_eq!(cited(&back), cited(&staged), "warm {warm}");
        assert!(back.resumed.is_some());

        for place in ELSEWHERE {
            let rig = coast_library();
            let (mut picker, _) = remembered(&rig);
            picker.act(add());
            picker.act(PickerIntent::KeepOrder { on: true });
            assert!(saved_draft(&rig).contains("Island Atlas"));
            let (picker, state) = again_over(&rig, picker, warm, place);
            assert!(
                state.citation.iter().all(|entry| !entry.added),
                "warm {warm}, {place:?}"
            );
            assert!(state.resumed.is_none() && !state.keep_order, "warm {warm}, {place:?}");
            assert!(!listed(&state).iter().any(|row| row.contains("71")), "{place:?}");
            assert!(
                state
                    .screen
                    .notice
                    .is_none_or(|notice| !notice.text.contains("open library"))
            );
            // Not even as a paper the library lacks, nor in the file.
            assert!(picker.picker.session.draft().is_empty(), "warm {warm}, {place:?}");
            assert!(!saved_draft(&rig).contains("Island Atlas"), "warm {warm}, {place:?}");
        }
    }
}

#[test]
fn an_edited_or_doubled_repeat_leaves_only_the_ordinary_papers_elsewhere() {
    for warm in [true, false] {
        for place in ELSEWHERE.into_iter().chain([(EDITOR, Some('a'))]) {
            let rig = coast_library();
            let (mut picker, _) = remembered(&rig);
            let staged = picker.act(add());
            let target = staged.citation[0].edit_target.clone();
            let details = json!({"intent":"details","target":target,
                "details":{"locator":{"term":"page","value":"92"},"prefix":"see"}});
            picker.call(ShellMethod::Act, details);
            let occurrence = target.occurrence.unwrap();
            picker.act(PickerIntent::Repeat { occurrence });
            type_in(&mut picker, "moss 12");
            let all = picker.act(add());
            assert_eq!(cited(&all).len(), 3);
            let (picker, state) = again_over(&rig, picker, warm, place);
            if place == (EDITOR, Some('a')) {
                assert_eq!(cited(&state), cited(&all), "warm {warm}");
                continue;
            }
            assert_eq!(titles(&state), ["Tide Tables"], "warm {warm}, {place:?}");
            assert_eq!(cited(&state)[0].1.as_deref(), Some("p. 12"));
            assert!(state.resumed.is_some());
            assert_eq!(picker.picker.session.draft().items.len(), 1);
            assert!(!saved_draft(&rig).contains("Island Atlas"), "warm {warm}, {place:?}");
        }
    }
}

#[test]
fn an_ordinary_draft_follows_into_any_document() {
    for warm in [true, false] {
        for place in ELSEWHERE {
            let rig = coast_library();
            let (mut picker, _) = remembered(&rig);
            type_in(&mut picker, "moss 12");
            let staged = picker.act(add());
            let (_, state) = again_over(&rig, picker, warm, place);
            assert_eq!(cited(&state), cited(&staged), "warm {warm}, {place:?}");
        }
    }
}

#[test]
fn a_damaged_delivery_record_brings_the_citation_back_with_a_warning() {
    let rig = coast_library();
    let mut picker = rig.picker();
    picker.open(false);
    type_in(&mut picker, "moss 12");
    let staged = picker.act(add());
    drop(picker);
    let record = rig.settings.with_file_name("deliveries.json");
    std::fs::write(record, "{\"version\":2,\"entries\":[{\"at").unwrap();
    let mut picker = rig.picker();
    let (_, back) = picker.open(false);
    assert_eq!(cited(&back.state), cited(&staged));
    let notice = back.state.screen.notice.unwrap();
    assert!(notice.text.contains("Check the document"), "{}", notice.text);
    // Once the person has done something, they have seen it.
    assert!(picker.act(PickerIntent::Preview).screen.notice.is_some());
    let typed = picker.act(PickerIntent::Type { query: "island".into() });
    assert!(
        typed
            .screen
            .notice
            .is_none_or(|notice| !notice.text.contains("Check the document"))
    );
}

#[test]
fn a_saved_repeat_without_its_document_is_not_offered() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    picker.act(add());
    drop(picker);
    let file = rig.settings.with_file_name("picker-draft.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let origin = saved["drafts"][0]["draft"]["items"][0]["origin"]
        .as_object_mut()
        .unwrap();
    assert!(origin.remove("of").is_some());
    std::fs::write(&file, saved.to_string()).unwrap();
    let state = back_over(&mut rig.picker(), EDITOR, Some('a'));
    assert!(cited(&state).is_empty());
}

#[test]
fn changing_language_retires_the_old_return() {
    let rig = coast_library();
    let (mut picker, before) = remembered(&rig);
    let change = SettingsChangeRequest::SetCitationLocale {
        locale: Some("de-DE".into()),
    };
    picker.call(ShellMethod::SettingsChange, json!(change));
    let state = picker.act(press(&before, None));
    assert!(state.deliver.is_none());
    assert_ne!(listed(&before), listed(&state));
    let entered = picker.act(press(&state, None));
    assert!(entered.deliver.is_some());
    assert_eq!(deliver(&mut picker, &entered), listed(&state)[0]);
}

#[test]
fn a_stopped_word_reservation_releases_the_grant_and_keeps_the_citation() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    let state = picker
        .open_with(json!({
            "language":"en-US", "app":"com.apple.TextEdit", "summoned":true,
            "presentation":{"word_pane":true},
            "history_document":{"name":"Invented Draft.md","identity":"a".repeat(64)}
        }))
        .1
        .state;
    let request = delivery_request(&state);
    let until = Instant::now() + Duration::from_secs(5);
    let held = picker
        .picker
        .answer(ShellMethod::Deliver, &request, until, |_| Ok(DeliveryAck::Held));
    assert!(matches!(held, Ok(Turned::Delivered)));
    assert!(picker.picker.pending.is_some());
    let receipt = picker.call(
        ShellMethod::DeliveryReceipt,
        json!({"delivery":request["delivery"],"effect":{"outcome":"stopped"}}),
    );
    assert_eq!(receipt["effect"]["outcome"], "stopped");
    assert!(picker.picker.pending.is_none());
    let kept = picker.act(PickerIntent::Preview);
    assert_eq!(listed(&kept), listed(&state));
    assert_eq!(kept.highlight, state.highlight);
    let preview = kept.screen.preview.unwrap();
    assert_eq!(preview.text, state.screen.preview.unwrap().text);
    assert_ne!(preview.ticket, request["ticket"].as_str().unwrap());
}

#[test]
fn a_clear_between_a_grant_and_its_receipt_wins() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    let request = json!({
        "language":"en-US", "app":"com.apple.TextEdit", "summoned":true,
        "presentation":{"word_pane":true},
        "history_document":{"name":"Invented Draft.md","identity":"a".repeat(64)}
    });
    let state = picker.open_with(request).1.state;
    assert!(listed(&state)[0].contains("71"));
    let request = delivery_request(&state);
    let until = Instant::now() + Duration::from_secs(5);
    let held = picker
        .picker
        .answer(ShellMethod::Deliver, &request, until, |_| Ok(DeliveryAck::Held));
    assert!(matches!(held, Ok(Turned::Delivered)));
    history::History::open(&rig.settings).forget().unwrap();
    let (_, held) = picker.picker.pending.take().unwrap();
    picker.picker.record_delivery(held);
    assert!(!List::beside(&rig.settings, true).has_history());
    assert!(picker.picker.history().last(&rig.settings).is_none());
}

#[test]
fn failed_history_cleanup_is_named_and_retried_by_the_open_picker() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    let file = rig.settings.with_file_name("recents.json");
    let original = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let error = picker
        .reply(ShellMethod::SettingsChange, json!(history_off()))
        .unwrap_err();
    assert!(error.text.contains("Clear citation history"), "{}", error.text);
    assert!(!settings::load(&rig.settings).settings.portable.recent_citations());
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, original).unwrap();
    over(&mut picker, Some('a'));
    assert!(!List::beside(&rig.settings, true).has_history());
}

#[test]
fn clearing_removes_only_repeats_and_drops_positional_undo() {
    for remove in [false, true] {
        let rig = coast_library();
        let (mut picker, _) = remembered(&rig);
        picker.act(add());
        // Keep the repeat first even though APA sorts Moss before Vale.
        picker.act(PickerIntent::KeepOrder { on: true });
        type_in(&mut picker, "moss");
        let both = picker.act(add());
        assert_eq!(titles(&both), ["Island Atlas", "Tide Tables"]);
        if remove {
            picker.act(PickerIntent::Remove {
                item: both.citation[1].row.id.clone(),
                occurrence: None,
            });
        } else {
            picker.act(PickerIntent::Dismiss);
            assert_eq!(cited(&back_over(&mut picker, EDITOR, Some('a'))), cited(&both));
            drop(picker);
            picker = rig.picker();
            assert_eq!(cited(&back_over(&mut picker, EDITOR, Some('a'))), cited(&both));
        }
        rig.picker().picker.history().forget().unwrap();
        let file = rig.settings.with_file_name("picker-draft.json");
        let saved = std::fs::read_to_string(file).unwrap_or_default();
        assert!(!saved.contains("Island Atlas"));
        let after = picker.act(PickerIntent::Undo);
        let expected = if remove { vec![] } else { vec!["Tide Tables"] };
        assert_eq!(titles(&after), expected);
    }
}

#[test]
fn reopen_last_keeps_an_unchanged_title_only_work_but_rejects_a_reused_key() {
    let rig = coast_library();
    let book = "@book{atlas,title={Island Atlas}}";
    rig.file("coast.bib", book);
    let mut picker = rig.picker();
    picker.open(false);
    let typed = type_in(&mut picker, "island");
    deliver(&mut picker, &typed);
    picker.open(false);
    let reopened = picker.act(PickerIntent::ReopenLast);
    assert_eq!(titles(&reopened), ["Island Atlas"]);
    picker.act(PickerIntent::Dismiss);
    drop(picker);
    let mut picker = rig.picker();
    assert_eq!(titles(&picker.open(false).1.state), ["Island Atlas"]);
    picker.act(PickerIntent::Dismiss);
    drop(picker);
    rig.file("coast.bib", &book.replace("Island Atlas", "Island Atlas of Rivers"));
    let mut picker = rig.picker();
    assert!(cited(&picker.open(false).1.state).is_empty());
    assert!(picker.reply(ShellMethod::Act, json!(PickerIntent::ReopenLast)).is_err());
}

#[test]
fn a_row_clicked_after_a_finished_search_joins_its_citation() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    let shown = type_in(&mut picker, "moss;");
    let mut rows = shown.screen.sections.iter().flat_map(|section| &section.rows);
    let atlas = &rows.find(|row| row.title == "Island Atlas").unwrap().id;
    let sent = picker.act(press(&shown, Some(atlas.clone())));
    assert!(sent.deliver.is_some());
    assert_eq!(sent.screen.preview.unwrap().text, "(Moss, 2020; Vale, 2022)");
}

#[test]
fn undo_brings_back_the_citation_that_reopen_last_replaced() {
    let rig = coast_library();
    let (mut picker, _) = remembered(&rig);
    picker.act(PickerIntent::StartOver);
    type_in(&mut picker, "moss");
    assert_eq!(titles(&picker.act(add())), ["Tide Tables"]);
    let shown = type_in(&mut picker, "see moss, p. 23");
    assert_eq!(shown.screen.preview.unwrap().text, "(see Moss, 2020, p. 23)");
    let reopened = picker.act(PickerIntent::ReopenLast);
    assert_eq!(titles(&reopened), ["Island Atlas"]);
    assert!(reopened.can_undo);
    let back = picker.act(PickerIntent::Undo);
    assert_eq!(titles(&back), ["Tide Tables"]);
    assert_eq!(back.screen.preview.unwrap().text, "(see Moss, 2020, p. 23)");
}

#[test]
fn reopen_last_delivers_without_a_history_file() {
    let rig = Switching::new();
    coast(&rig, json!({"learn_search":false}));
    let mut picker = rig.picker();
    picker.open(false);
    let state = type_in(&mut picker, "vale");
    let text = deliver(&mut picker, &state);
    assert!(!rig.settings.with_file_name("recents.json").exists());
    picker.open(false);
    let state = picker.act(PickerIntent::ReopenLast);
    let entered = picker.act(press(&state, None));
    assert_eq!(deliver(&mut picker, &entered), text);
}

#[test]
fn paused_ai_access_can_always_be_resumed_from_the_menu() {
    use ibis_core::contract::system_actions::{SystemActionRequest, SystemActionResult};
    let rig = Switching::new();
    let mut desktop = rig.picker();
    desktop.call(
        ShellMethod::SettingsChange,
        json!(SettingsChangeRequest::PauseAi { paused: true }),
    );
    crate::settings::agent_access::record(&rig.settings, "codex", "search", None, None, true);
    let status = desktop.call(
        ShellMethod::SystemAction,
        json!(SystemActionRequest {
            language: Language::default(),
            file: None,
            action: SystemAction::AiStatus {},
        }),
    );
    let SystemActionResult::AiStatus {
        paused,
        can_pause,
        last_request_ms,
        ..
    } = serde_json::from_value(status).unwrap()
    else {
        panic!()
    };
    assert_eq!((paused, can_pause, last_request_ms), (true, true, None));
}

#[test]
fn proposed_edits_use_the_desktop_grant_and_only_the_reviewed_row_changes() {
    use ibis_core::contract::system_actions::{SystemActionRequest, SystemActionResult, SystemReferenceChange};

    let rig = Switching::new();
    let before = "@book{a,title={Wind}}\n@book{b,title={Water},year=1999}\n";
    let file = rig.file("weather.bib", before);
    let mut desktop = rig.picker();
    desktop.choose(&file);
    desktop.open(false);
    let snapshot = desktop.picker.engine.snapshot().unwrap();
    let edit = |key: &str, field, value| {
        let item = snapshot.get(snapshot.unique_key_owner(key).unwrap()).unwrap();
        desktop
            .picker
            .engine
            .propose_edit(&rig.settings, "codex", item, field, value, &Cancellation::default())
    };
    assert!(edit("a", "title", "Storm").is_err());
    let mut settings = rig.picker();
    settings.call(
        ShellMethod::SettingsChange,
        json!(SettingsChangeRequest::SetAiEdits {
            app: "codex".into(),
            library: snapshot.unique_key_owner("a").unwrap().library.clone(),
            enabled: true,
        }),
    );
    let first = edit("a", "title", "Storm").unwrap();
    let second = edit("b", "year", "2001").unwrap();
    let page = desktop.call(
        ShellMethod::SystemAction,
        json!(SystemActionRequest {
            language: Language::default(),
            file: None,
            action: SystemAction::AiAdditions { offset: 0 },
        }),
    );
    let SystemActionResult::AiAdditions { state } = serde_json::from_value(page).unwrap() else {
        panic!()
    };
    assert_eq!(state.confirmations.len(), 2);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    for (id, label) in [(second, "Apply Edit"), (first, "Decline")] {
        let row = state.confirmations.iter().find(|row| row.id == id).unwrap();
        let choice = row.choices.iter().find(|choice| choice.label == label).unwrap();
        desktop.call(
            ShellMethod::SystemReferenceChange,
            json!(SystemReferenceChange::ReviewAiAddition {
                decision: choice.decision.clone(),
            }),
        );
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), before.replace("1999", "{2001}"));
}

#[test]
fn what_was_at_the_cursor_reaches_only_the_opening_it_was_read_for() {
    let rig = coast_library();
    let mut picker = rig.picker();
    let app = if cfg!(target_os = "macos") {
        "com.apple.textedit"
    } else if cfg!(windows) {
        "notepad.exe"
    } else {
        "gedit"
    };
    let open = |picker: &mut Switcher<'_>| {
        let request = json!({"language":"en-US","resume":true,"summoned":true,"app":app});
        let opened = picker
            .picker
            .open_on(serde_json::from_value(request).unwrap(), None)
            .unwrap();
        if picker.picker.loading.is_some() {
            let read = picker.loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            picker.picker.complete_library(read).unwrap();
        }
        opened.revision
    };
    let first = open(&mut picker);
    assert_eq!(picker.picker.asks_here, Some(first));
    picker.act(PickerIntent::Dismiss);
    assert_eq!(picker.picker.asks_here, None);
    let second = open(&mut picker);
    let here = |opening| PickerIntent::TextHere {
        opening,
        before: "Tides [@".into(),
        after: "gone2020] rise".into(),
    };
    // A late answer for the first leaves the question of the second open.
    picker.act(here(first));
    assert_eq!(picker.picker.asks_here, Some(second), "{first} came for {second}");
    picker.act(here(second));
    assert_eq!(picker.picker.asks_here, None);
}

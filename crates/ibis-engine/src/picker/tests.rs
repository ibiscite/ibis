use super::delivery::{Context, ReceiptFacts, deliver, receipt};
use super::*;
use crate::format::FormatFrom;
use ibis_core::destination::System;
use serde_json::json;

pub(super) fn library(records: Vec<serde_json::Value>) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    (dir, engine)
}

#[test]
fn library_counts_use_the_same_words_in_the_picker() {
    let health = health::SourceHealth {
        status: health::HealthStatus::Findings,
        findings: vec![health::SourceFinding::SourceWarnings {
            library: LibraryId::new("invented").unwrap(),
            count: 3,
        }],
    };
    assert_eq!(health.entries_to_check(), 3);
    let status = source_status(health, Language::English);
    assert_eq!(status[0].text, "3 entries to check");
    assert!(status[0].cause == PickerProblemKind::LibraryWarnings);
}

fn find(engine: &Engine, query: &str, recent: &[ItemRef], language: Language) -> PickerSearchResult {
    search(
        engine,
        query,
        recent,
        language,
        SearchPresentation::default(),
        &Cancellation::default(),
    )
    .unwrap()
}

pub(super) fn scope(format: &str) -> PickerFormatScope {
    PickerFormatScope {
        format: Some(format.into()),
        from: FormatFrom::Yours,
        kind: crate::format::kind_of(&crate::outputs::find(format).unwrap().output),
        usual_format: Some(format.into()),
        usual_suggested: false,
        remembers_for: None,
        remembered_for: None,
        project: None,
        requires_bibliography: false,
    }
}

pub(super) fn ready_library() -> PickerOpening {
    PickerOpening {
        library: Some(PickerLibrary {
            name: "references.bib".into(),
            kind: LibraryKind::File,
            condition: PickerLibraryCondition::Ready,
            file: None,
        }),
        ..PickerOpening::default()
    }
}

pub(crate) fn session(engine: &Engine, format: &str) -> PickerSession {
    let mut session = PickerSession::default();
    session.open(
        engine,
        ready_library(),
        scope(format),
        Vec::new(),
        Language::English,
        None,
    );
    session
}

pub(crate) fn act(session: &mut PickerSession, engine: &Engine, intent: serde_json::Value) -> PickerState {
    session.act(engine, serde_json::from_value(intent).unwrap()).unwrap()
}

pub(super) fn delivered(engine: &Engine, state: &PickerState) -> std::sync::Arc<crate::service::PreparedCitation> {
    let delivery = state.deliver.as_ref().expect("Return should cite at once");
    engine
        .citations()
        .prepared(SessionId::PICKER, &delivery.ticket, &delivery.content_hash)
        .unwrap()
}

fn ambiguous_books() -> (tempfile::TempDir, Engine) {
    library(vec![
        json!({"id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns", "type":"book",
            "author":[{"family":"Vale"}], "issued":{"date-parts":[[2024]]}}),
        json!({"id":"fen", "citation-key":"fen2024", "title":"Imaginary bridges", "type":"book",
            "author":[{"family":"Fen"}], "issued":{"date-parts":[[2024]]}}),
    ])
}

pub(super) fn two_books() -> (tempfile::TempDir, Engine) {
    library(vec![
        json!({"id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns", "type":"article-journal",
            "author":[{"family":"Vale","given":"Mira"}], "issued":{"date-parts":[[2024]]}}),
        json!({"id":"fen", "citation-key":"fen2023", "title":"Invented bridges", "type":"book",
            "author":[{"family":"Fen","given":"Tavi"}], "issued":{"date-parts":[[2023]]}}),
    ])
}

#[test]
fn keep_open_lasts_past_closing_and_the_larger_size_does_not() {
    use ibis_core::contract::settings::PickerSize;
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let initial = picker.state(&engine).screen;
    let base_size = initial.size;
    assert!(!initial.keep_open);
    picker.act(&engine, PickerIntent::SetKeepOpen { on: true }).unwrap();
    let large = picker.act(&engine, PickerIntent::ToggleLargerPicker {}).unwrap().screen;
    assert!(large.keep_open);
    assert_eq!(large.size, PickerSize::Large);
    picker
        .act(
            &engine,
            PickerIntent::UseFormat {
                id: Some("pandoc".into()),
            },
        )
        .unwrap();
    let hidden = picker.act(&engine, PickerIntent::Dismiss).unwrap().screen;
    assert!(hidden.keep_open);
    assert_eq!(hidden.size, base_size);
    let resume = picker.take_resume(false);
    let reopened = picker.open(
        &engine,
        ready_library(),
        scope("pandoc"),
        Vec::new(),
        Language::English,
        resume,
    );
    assert!(reopened.screen.keep_open);
    assert_eq!(picker.draft().held.as_deref(), Some("pandoc"));
    picker.act(&engine, PickerIntent::ToggleLargerPicker {}).unwrap();
    picker.delivery_closed();
    let delivered = picker.state(&engine).screen;
    assert!(delivered.keep_open);
    assert_eq!(delivered.size, base_size);
    assert!(
        !picker
            .act(&engine, PickerIntent::SetKeepOpen { on: false })
            .unwrap()
            .screen
            .keep_open
    );
}

proptest::proptest! {
    #[test]
    fn queued_edits_preserve_other_occurrences_and_commands(
        edits in proptest::collection::vec((0..5u8, 0..3u64, proptest::option::of(proptest::bool::ANY)), 1..40)
    ) {
        let mut queue = Vec::<PickerIntent>::new();
        let mut expected = Vec::new();
        for (i, &(kind, occurrence, keep_search)) in edits.iter().enumerate() {
            let item = ItemRef { library: LibraryId::new("invented").unwrap(), key: "vale".into() };
            let intent = match kind {
                0 => PickerIntent::Type { query: i.to_string() },
                1 => PickerIntent::Details {
                    target: PickerEditTarget {item, occurrence: Some(occurrence), revision:1, index:0}, keep_search,
                    details: PickerDetails { suffix: Some(i.to_string()), ..Default::default() },
                },
                2 => PickerIntent::Move { step: 1, shown: None },
                3 => PickerIntent::Highlight { item },
                _ => PickerIntent::Enter {
 press: None, shown: None, variant: Default::default(), copy: false, seen: None, clicked: None, page: None, run_action: true },
            };
            if queue.last().is_some_and(|prior| intent.replaces_adjacent(prior)) {
                queue.pop();
            }
            if !edits.get(i + 1).is_some_and(|next| match kind {
                0 => next.0 == 0,
                1 => next == &edits[i],
                _ => false,
            }) {
                expected.push(serde_json::to_value(&intent).unwrap());
            }
            queue.push(intent);
        }
        proptest::prop_assert_eq!(serde_json::to_value(queue).unwrap(), json!(expected));
    }
}

#[test]
fn return_during_library_read_belongs_to_one_uninterrupted_search() {
    let (_dir, engine) = two_books();
    for (later, deliver) in [
        (vec![json!({"intent":"preview"})], true),
        (vec![json!({"intent":"move","step":1})], false),
        (
            vec![
                json!({"intent":"type","query":"bridges"}),
                json!({"intent":"type","query":"lanterns"}),
            ],
            false,
        ),
        (vec![json!({"intent":"dismiss"})], false),
    ] {
        let mut picker = PickerSession::default();
        let mut loading = ready_library();
        loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
        picker.open(&engine, loading, scope("pandoc"), vec![], Language::English, None);
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        for press in [3, 4] {
            let early = act(
                &mut picker,
                &engine,
                json!({"intent":"enter","press":press,"shown":shown.revision,"run_action":true}),
            );
            assert!(early.deliver.is_none() && early.effect.is_none());
        }
        for intent in later {
            assert!(act(&mut picker, &engine, intent).deliver.is_none());
        }
        let ready = picker.complete_library(&engine, ready_library(), None);
        assert_eq!(
            ready.deliver.map(|deliver| deliver.press),
            deliver.then_some(4),
            "the last press"
        );
        assert!(picker.state(&engine).deliver.is_none());
    }
}

#[test]
fn return_on_a_visible_loading_snapshot_keeps_the_seen_row() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = PickerSession::default();
    let mut loading = ready_library();
    loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
    picker.open(&engine, loading, scope("pandoc"), vec![], Language::English, None);
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
    let row = shown.highlight.unwrap();
    act(
        &mut picker,
        &engine,
        json!({"intent":"enter","seen":row,"run_action":true}),
    );
    let ready = picker.complete_library(&engine, ready_library(), None);
    assert!(!ready.citation_decided);
    assert!(ready.deliver.is_some() && ready.highlight.as_ref() == Some(&row));
}

#[test]
fn return_and_copy_on_the_same_search_echo_their_own_press() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let mut enter = |press: u64, copy: bool| {
        act(
            &mut picker,
            &engine,
            json!({
                "intent":"enter","press":press,"shown":shown.revision,"copy":copy,"run_action":false
            }),
        )
        .deliver
        .unwrap()
    };
    let first = enter(41, false);
    let second = enter(43, true);
    assert_eq!((first.press, second.press), (41, 43));
    assert!(matches!(second.intent, DeliveryIntent::Copy {}));
    assert_eq!(first.content_hash, second.content_hash);
}

#[test]
fn a_press_delivers_only_what_the_screen_it_names_showed() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "pandoc");
    let start = picker.state(&engine);
    // Only a screen that showed the tied row may deliver it.
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
    let enter = |picker: &mut PickerSession, shown: u64, variant: &str| {
        let (variant, copy) = variant
            .strip_prefix("copied ")
            .map_or((variant, false), |kind| (kind, true));
        let press = json!({"intent":"enter","press":9,"shown":shown,"variant":variant,"copy":copy,"run_action":false});
        act(picker, &engine, press)
    };
    assert!(
        enter(&mut picker, start.revision, "primary").deliver.is_none(),
        "an older search"
    );
    assert!(
        enter(&mut picker, shown.revision + 100, "primary").deliver.is_none(),
        "an unknown screen"
    );
    for (variant, intent) in [
        ("primary", json!({"action":"return","shown":"copy","shown_reason":null})),
        ("copy", json!({"action":"copy"})),
        (
            "bibliography",
            json!({"action":"return-bibliography","shown":"copy","shown_reason":null}),
        ),
        ("copied primary", json!({"action":"copy"})),
        ("copied bibliography", json!({"action":"copy-bibliography"})),
    ] {
        let state = enter(&mut picker, shown.revision, variant);
        let (deliver, preview) = (state.deliver.unwrap(), state.screen.preview.unwrap());
        assert_eq!((deliver.press, deliver.ticket), (9, preview.ticket), "{variant}");
        let mut answered = serde_json::to_value(deliver.intent).unwrap();
        if let Some(reason) = answered.get_mut("shown_reason") {
            *reason = json!(null);
        }
        assert_eq!(answered, intent, "{variant}");
    }
    // Commands answers a delivery with the delivery itself, not with another command to run.
    // Return copies here, so Commands has one row for both.
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let row = session::palette::command_id(PickerActionId::Deliver);
    let run = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","press":10,"copy":true,"shown":commands.revision,"clicked":row,"run_action":true}),
    );
    assert_eq!(run.deliver.unwrap().intent, DeliveryIntent::Copy {});
    assert!(run.effect.is_none() && run.palette.is_none());
}

#[test]
fn a_return_before_a_button_showed_follows_the_paste_setting() {
    let (_dir, engine) = two_books();
    let over_an_app = |paste_ready| {
        let mut opening = ready_library();
        opening.presentation.paste_ready = paste_ready;
        opening
    };
    let mut picker = PickerSession::default();
    let open = |picker: &mut PickerSession, paste_ready| {
        picker.open(
            &engine,
            over_an_app(paste_ready),
            scope("pandoc"),
            vec![],
            Language::English,
            None,
        )
    };
    let search = |picker: &mut PickerSession, query: &str| act(picker, &engine, json!({"intent":"type","query":query}));
    let press = |picker: &mut PickerSession, shown: Option<u64>| {
        let enter = json!({"intent":"enter","press":1,"shown":shown,"run_action":true});
        act(picker, &engine, enter).deliver.unwrap().intent
    };
    let returns = |shown| DeliveryIntent::Return {
        shown,
        shown_reason: None,
    };

    // Nothing drawn yet: an app names no screen, or none it ever had.
    let waits = |picker: &mut PickerSession, shown: Option<u64>| {
        let enter = json!({"intent":"enter","press":1,"shown":shown,"run_action":true});
        let state = act(picker, &engine, enter);
        assert!(state.deliver.is_none(), "{shown:?}");
        state.revision
    };
    for shown in [None, Some(0)] {
        open(&mut picker, true);
        search(&mut picker, "lanterns");
        let now = waits(&mut picker, shown);
        assert_eq!(
            press(&mut picker, Some(now)),
            returns(DeliveryAction::Paste),
            "{shown:?}"
        );
    }
    // An online offer showed no citation either.
    let missed = search(&mut picker, "qqqqq");
    assert!(missed.screen.preview.is_none());
    search(&mut picker, "lanterns");
    waits(&mut picker, Some(missed.revision));

    // A button that said Copy is taken at its word, whatever was searched since.
    open(&mut picker, false);
    let copies = search(&mut picker, "lanterns");
    assert_eq!(copies.screen.delivery_plan.action, DeliveryAction::Copy);
    search(&mut picker, "lantern");
    assert_eq!(press(&mut picker, Some(copies.revision)), returns(DeliveryAction::Copy));
    // The next opening owes it nothing, although an app may still name its screen.
    act(&mut picker, &engine, json!({"intent":"dismiss"}));
    open(&mut picker, true);
    search(&mut picker, "lanterns");
    let now = waits(&mut picker, Some(copies.revision));
    assert_eq!(press(&mut picker, Some(now)), returns(DeliveryAction::Paste));
}

#[test]
fn a_return_does_nothing_but_cite_until_the_screen_offers_more() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let ready = picker.state(&engine);
    let blocked = picker.open(
        &engine,
        PickerOpening::default(),
        scope("pandoc"),
        Vec::new(),
        Language::English,
        None,
    );
    assert!(matches!(blocked.screen.enter_action, Some(PickerEnterAction::Recovery)));
    let enter = |shown: Option<u64>| json!({"intent":"enter","press":1,"shown":shown,"run_action":true});
    for shown in [None, Some(ready.revision)] {
        let early = act(&mut picker, &engine, enter(shown));
        assert!(early.effect.is_none() && early.deliver.is_none(), "{shown:?}");
        assert!(matches!(early.screen.enter_action, Some(PickerEnterAction::Recovery)));
    }
    let asked = act(&mut picker, &engine, enter(Some(blocked.revision)));
    assert!(matches!(asked.effect, Some(PickerEffect::Run { .. })));
}

#[test]
fn a_second_press_does_nothing_on_the_screen_the_first_one_opened() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let commands = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    let enter = |shown: u64| json!({"intent":"enter","press":9,"shown":shown,"run_action":true});
    let run = act(&mut picker, &engine, enter(commands.revision));
    assert!(run.effect.is_some() && run.palette.is_none());
    // Both presses meant the command. The citation it uncovered was never on screen.
    let second = act(&mut picker, &engine, enter(commands.revision));
    assert!(second.deliver.is_none() && second.effect.is_none());
    assert!(act(&mut picker, &engine, enter(second.revision)).deliver.is_some());

    // What is typed next means itself, however old the screen still is.
    act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let commands = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    act(&mut picker, &engine, enter(commands.revision));
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(act(&mut picker, &engine, enter(commands.revision)).deliver.is_some());
}

#[test]
fn ordinary_return_resolves_recovery_and_survives_passive_notices() {
    let (_dir, engine) = two_books();
    let mut picker = PickerSession::default();
    let enter = |shown| PickerIntent::Enter {
        press: None,
        shown: Some(shown),
        variant: Default::default(),
        copy: false,
        seen: None,
        clicked: None,
        page: None,
        run_action: true,
    };
    let shown = picker.state(&engine);
    let recovery = shown.screen.empty.unwrap().primary.unwrap().id;
    let state = picker.act(&engine, enter(shown.revision)).unwrap();
    assert!(matches!(state.effect, Some(PickerEffect::Run { action }) if action == recovery));

    let mut picker = session(&engine, "pandoc");
    picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "lanterns".into(),
            },
        )
        .unwrap();
    let shown = picker
        .act(
            &engine,
            PickerIntent::NoticeContext {
                offers: vec![NoticePrompt::RestartToUpdate],
                completed_deliveries: 0,
                crash_report: None,
            },
        )
        .unwrap()
        .revision;
    let decided = picker.act(&engine, enter(shown)).unwrap();
    assert!(decided.deliver.is_some());
    picker.delivery_closed();
    assert!(picker.act(&engine, enter(shown)).unwrap().deliver.is_none());
}

fn offered(state: &PickerState, id: PickerActionId) -> Option<&PickerAction> {
    state.screen.actions.iter().find(|action| action.id == id)
}

#[test]
fn start_over_is_offered_only_when_there_is_something_to_start_over() {
    let (_dir, engine) = two_books();
    let (vale, okafor) = ids(&engine);
    let mut picker = with_recent(&engine, vec![vale.clone()]);
    let starts_over = |state: &PickerState| offered(state, PickerActionId::StartOver).unwrap().enabled;

    let fresh = picker.state(&engine);
    assert!(fresh.highlight.is_some() && !starts_over(&fresh));
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(starts_over(&added));
    // From Commands it says once that the citation is gone, beside Undo.
    act(&mut picker, &engine, json!({"intent":"open-palette"}));
    act(&mut picker, &engine, json!({"intent":"type","query":"start over"}));
    let cleared = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","variant":"primary","run_action":true}),
    );
    assert!(cleared.citation.iter().all(|entry| !entry.added) && !starts_over(&cleared));
    assert_eq!(cleared.screen.notice.unwrap().text, "Citation cleared.");
    assert_eq!(cleared.reads_as, None);

    // A row the person moved to is kept by a closed picker too.
    let mut picker = with_recent(&engine, vec![vale, okafor]);
    let moved = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert!(starts_over(&moved));
    assert!(!starts_over(&act(&mut picker, &engine, json!({"intent":"start-over"}))));
}

#[test]
fn restart_to_update_is_offered_only_while_an_update_waits() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    picker.begin_notices(picker.notice_memory().clone());
    assert!(offered(&picker.state(&engine), PickerActionId::RespondToNotice).is_none());
    let update = PickerIntent::NoticeContext {
        offers: vec![NoticePrompt::RestartToUpdate],
        completed_deliveries: 0,
        crash_report: None,
    };
    let ready = picker.act(&engine, update).unwrap();
    let answer = offered(&ready, PickerActionId::RespondToNotice).unwrap();
    assert!(answer.enabled && answer.label == "Restart to Update");
}

#[test]
fn screen_text_searches_like_typing_and_empty_text_preserves_the_search() {
    let (_dir, engine) = two_books();
    let recognized = || PickerIntent::ScreenText {
        lines: vec!["Imaginary".into(), "lanterns".into()],
    };
    assert!(PickerSession::default().act(&engine, recognized()).is_err());
    let mut picker = session(&engine, "pandoc");
    let typed = act(
        &mut picker,
        &engine,
        json!({"intent":"type", "query":"Imaginary lanterns"}),
    );
    act(&mut picker, &engine, json!({"intent":"clear-search"}));
    // The menu bar can start a screen search with Commands still open.
    let commands = picker.act(&engine, PickerIntent::OpenPalette { target: None }).unwrap();
    assert!(commands.palette.is_some());
    let snipped = act(
        &mut picker,
        &engine,
        json!({"intent":"screen-text", "lines":["Imaginary", "lanterns"]}),
    );
    assert!(snipped.query_set && !typed.query_set);
    assert!(snipped.palette.is_none());
    assert_eq!(snipped.query, typed.query);
    assert_eq!(
        snipped.screen.sections[0].rows[0].id,
        typed.screen.sections[0].rows[0].id
    );
    assert_eq!(snipped.screen.preview.unwrap().text, typed.screen.preview.unwrap().text);

    let empty = act(&mut picker, &engine, json!({"intent":"screen-text", "lines":[]}));
    assert!(!empty.query_set);
    assert_eq!(empty.query, snipped.query);
    assert_eq!(
        empty.screen.sections[0].rows[0].id,
        snipped.screen.sections[0].rows[0].id
    );
    let status = empty.screen.notice.unwrap().status.unwrap();
    assert_eq!(status.cause, PickerProblemKind::NoScreenText);
    assert_eq!(status.text, "No text found in that area.");
    assert!(status.fix.is_none());
}

#[test]
fn undoing_removed_reference_preserves_newer_locator_edits() {
    let (_dir, engine) = two_books();
    for remove in ["remove", "toggle"] {
        let mut picker = session(&engine, "pandoc");
        let mut add = |query| {
            act(&mut picker, &engine, json!({"intent":"type","query":query}));
            act(&mut picker, &engine, json!({"intent":"add"})).citation
        };
        let first = add("lanterns")[0].row.id.clone();
        let pair = add("bridges");
        let second = pair[1].row.id.clone();
        let mut page = |target: &PickerEditTarget, number, prefix| {
            act(
                &mut picker,
                &engine,
                json!({"intent":"details","target":target,"details":{
                    "locator":{"term":"page","value":number}, "prefix":prefix,
                }}),
            )
        };
        let first_edit = page(&pair[0].edit_target, "3", "see");
        let first_details = first_edit.citation[0].details.clone();
        page(&first_edit.citation[1].edit_target, "12", "before");
        let removed = act(&mut picker, &engine, json!({"intent":remove,"item":first}));
        assert_eq!(removed.citation.len(), 1);
        assert!(removed.can_undo);
        assert!(matches!(removed.screen.notice.unwrap().kind, PickerNoticeKind::Undo));
        let edited = act(
            &mut picker,
            &engine,
            json!({"intent":"details","target":removed.citation[0].edit_target,"details":{
                "locator":{"term":"page","value":"28"}, "prefix":"compare",
            }}),
        );
        assert!(matches!(edited.screen.notice.unwrap().kind, PickerNoticeKind::Undo));
        let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
        assert!(restored.screen.notice.is_none());
        assert_eq!(restored.citation.len(), 2);
        assert_eq!(restored.citation[0].row.id, first);
        assert_eq!(restored.citation[0].details, first_details);
        assert_eq!(restored.citation[1].row.id, second);
        assert_eq!(restored.citation[1].details, edited.citation[0].details);
        assert!(!restored.can_undo);
        assert_eq!(
            restored.screen.preview.unwrap().text,
            "[see @vale2024, p. 3; compare @fen2023, p. 28]"
        );
    }
}

#[test]
fn undoing_removed_reference_respects_current_format() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    let item = added.citation[0].row.id.clone();
    let detailed = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":added.citation[0].edit_target,"details":{"form":"year-only"}}),
    );
    assert_eq!(detailed.citation[0].details.form, Some(CitationForm::YearOnly));
    act(&mut picker, &engine, json!({"intent":"remove","item":item}));
    act(&mut picker, &engine, json!({"intent":"use-format","id":"keys"}));
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(restored.citation[0].row.id, item);
    assert_eq!(restored.citation[0].details.form, None);
    assert_eq!(restored.screen.preview.unwrap().text, "vale2024");
}

#[test]
fn undoing_reorder_respects_current_format() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(added.added_label, None, "one reference needs no count");
    let item = added.citation[0].row.id.clone();
    act(&mut picker, &engine, json!({"intent":"type","query":"bridges"}));
    let both = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(both.added_label.as_deref(), Some("2 chosen"));
    let detailed = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":both.citation[0].edit_target,"details":{"form":"year-only"}}),
    );
    assert_eq!(detailed.citation[0].details.form, Some(CitationForm::YearOnly));
    let reordered = act(&mut picker, &engine, json!({"intent":"reorder","item":item,"step":1}));
    assert_eq!(reordered.citation[1].row.id, item);
    act(&mut picker, &engine, json!({"intent":"use-format","id":"keys"}));
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(restored.citation[0].row.id, item);
    assert_eq!(restored.citation[0].details.form, None);
    assert!(!restored.can_undo);
    let preview = restored.screen.preview.unwrap();
    assert_eq!(preview.text, "vale2024, fen2023");
}

#[test]
fn undoing_removed_reference_retires_its_notice_when_replaced() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    let removed = act(
        &mut picker,
        &engine,
        json!({"intent":"remove","item":added.citation[0].row.id}),
    );
    // Undo is the notice's own button, so a long name never pushes it out of view.
    let notice = removed.screen.notice.unwrap();
    assert!(matches!(notice.kind, PickerNoticeKind::Undo));
    assert_eq!(notice.command, Some(PickerActionId::Undo));
    assert_eq!(notice.action_label.as_deref(), Some("Undo"));
    act(&mut picker, &engine, json!({"intent":"type","query":"bridges"}));
    let bridge = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(bridge.screen.notice.is_none());
    assert!(bridge.can_undo);
    let reverted = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert!(reverted.citation.is_empty());
    assert!(!reverted.can_undo);
}

#[test]
fn the_word_pane_is_granted_the_citation_as_word_fields_hold_it() {
    let (dir, engine) = library(vec![json!({"id":"taylor","type":"book","title":"Taylor field notes",
        "author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}})]);
    let mut picker = session(&engine, "apa");
    let mut grant = |word_pane| {
        act(&mut picker, &engine, json!({"intent":"type","query":""}));
        let state = act(&mut picker, &engine, json!({"intent":"type","query":"taylor p12"}));
        let preview = state.screen.preview.unwrap();
        let mut word = None;
        let acknowledged = deliver(
            &engine,
            &dir.path().join("settings.json"),
            PickerDeliverRequest {
                ticket: preview.ticket.clone(),
                content_hash: preview.content_hash.clone(),
                intent: DeliveryIntent::Return {
                    shown: DeliveryAction::Copy,
                    shown_reason: None,
                },
                refusal: None,
                delivery: format!("{:032x}", u8::from(word_pane)).try_into().unwrap(),
            },
            Context {
                word_pane,
                ..Context::default()
            },
            |_| true,
            |grant| {
                word = grant.word;
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap()
        .ack;
        assert_eq!(acknowledged.unwrap(), DeliveryAck::Written);
        (word, state.citation[0].row.id.clone())
    };
    // A copy carries no Word citation; the pane, which writes it itself, does.
    assert!(grant(false).0.is_none());
    let (word, item) = grant(true);
    let word = word.unwrap();
    assert_eq!(word.style, "apa");
    assert_eq!(word.references.len(), 1);
    assert_eq!(
        word.references[0].identity,
        format!("urn:ibis:{}", item.identity_digest().as_str())
    );
    assert_eq!(
        word.references[0].locator,
        Some(ibis_core::contract::Locator {
            term: ibis_core::contract::LocatorTerm::Page,
            value: "12".into()
        })
    );
}

#[test]
fn only_the_cited_file_can_withhold_picker_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("lantern.bib");
    let b = dir.path().join("bridge.bib");
    std::fs::write(
        &a,
        "@book{lantern,title={Imaginary Lantern},author={Vale, Ada},year={2026}}",
    )
    .unwrap();
    std::fs::write(&b, "@book{bridge,title={Invented Bridge},author={Fen, Jo},year={2025}}").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    for path in [&a, &b] {
        engine.open_file_id(path, &Cancellation::default()).unwrap();
    }
    let settings = dir.path().join("settings.json");
    let mut picker = session(&engine, "apa");
    let request = |preview: PickerPreviewResult| PickerDeliverRequest {
        ticket: preview.ticket,
        content_hash: preview.content_hash,
        intent: DeliveryIntent::Copy {},
        refusal: None,
        delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
    };
    let old = act(&mut picker, &engine, json!({"intent":"type","query":"bridge"}));
    assert_eq!(old.screen.preview.as_ref().unwrap().text, "(Fen, 2025)");
    std::fs::remove_file(&b).unwrap();
    let denied = deliver(
        &engine,
        &settings,
        request(old.screen.preview.unwrap()),
        Context::default(),
        |_| true,
        |_| panic!("missing file must withhold the grant"),
    );
    assert_eq!(denied.map(drop).unwrap_err(), SessionError::SnapshotChanged);

    let current = act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
    let acknowledged = deliver(
        &engine,
        &settings,
        request(current.screen.preview.unwrap()),
        Context::default(),
        |_| true,
        |grant| {
            assert_eq!(grant.text, "(Vale, 2026)");
            Ok(DeliveryAck::Written)
        },
    )
    .unwrap()
    .ack;
    assert_eq!(acknowledged.unwrap(), DeliveryAck::Written);
}

#[test]
fn sections_count_the_untruncated_search_and_fill_recent_sections() {
    let (_dir, engine) = library(
        (0..53)
            .map(|n| {
                json!({
                    "id": format!("invented-{n:02}"), "title": format!("Imaginary lantern {n}"),
                    "type": "article-journal", "author": [{"family": "Vale", "given": "Mira"}],
                    "container-title": "Journal of Imaginary Lanterns", "date-added": "2026-01-05"
                })
            })
            .collect(),
    );
    let result = find(&engine, "lantern", &[], Language::English);
    assert_eq!(result.count_label.as_deref(), Some("53 results"));
    assert_eq!(result.sections[0].kind, PickerSectionKind::Best);
    assert_eq!(result.sections[0].rows.len(), 50);
    let selected = &result.sections[0].rows[0];
    assert_eq!(selected.authors, ["Mira Vale"]);
    assert_eq!(selected.first_author.as_deref(), Some("Vale"));
    assert_eq!(selected.item_type.as_deref(), Some("article-journal"));
    assert_eq!(
        selected.bylines,
        [
            "Mira Vale · Journal of Imaginary Lanterns",
            "Vale · Journal of Imaginary Lanterns",
            "Mira Vale",
            "Vale",
        ]
    );
    let recents = find(&engine, "", std::slice::from_ref(&selected.id), Language::English);
    assert_eq!(recents.count_label, None);
    assert_eq!(recents.sections[0].kind, PickerSectionKind::CitedHere);
    assert_eq!(recents.sections[0].rows[0].id, selected.id);
    assert_eq!(recents.sections[1].kind, PickerSectionKind::RecentlyAdded);
    assert_eq!(recents.sections[1].rows.len(), 12);
    assert!(recents.sections[1].rows.iter().all(|row| row.id != selected.id));
    assert_eq!(recents.sections[0].rows[0].full_byline, selected.full_byline);
}

#[test]
fn picker_projects_journal_and_web_details_from_a_ris_library() {
    let engine = Engine::new().unwrap().without_file_watches();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ris/picker-row-metadata.ris");
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let inspect = |query| find(&engine, query, &[], Language::English).sections[0].rows[0].clone();

    let article = inspect("lantern survey");
    assert_eq!(article.journal.as_deref(), Some("Journal of Imaginary Quays"));
    assert_eq!(article.date_text.as_deref(), Some("2024"));
    assert_eq!(
        article
            .line_parts
            .iter()
            .map(|p| (p.text.as_str(), p.priority))
            .collect::<Vec<_>>(),
        [("Mira Vale", 1), ("2024", 2), ("Journal of Imaginary Quays 12(3)", 0)]
    );
    assert_eq!(article.bylines[0], "Mira Vale · Journal of Imaginary Quays 12(3)");
    assert_eq!(
        article.full_byline,
        "Mira Vale · 2024 · Journal of Imaginary Quays 12(3)"
    );

    let published = inspect("tide calendar");
    assert_eq!(published.year.as_deref(), Some("2025"));
    assert_eq!(published.date_text.as_deref(), Some("2025-02-19"));
    assert_eq!(
        published.bylines,
        [
            "Imaginary Harbour Observatory · harbour.example.org",
            "Imaginary Harbour Observatory"
        ]
    );
    assert_eq!(
        published.full_byline,
        "Imaginary Harbour Observatory · 2025-02-19 · harbour.example.org"
    );

    let accessed = inspect("tide report");
    assert!(accessed.year.is_none());
    assert!(accessed.journal.is_none());
    assert_eq!(accessed.date_text.as_deref(), Some("read 2025-03-04"));
    assert_eq!(accessed.bylines[0], "Tavi Fen · tides.example.org");
    assert_eq!(accessed.full_byline, "Tavi Fen · read 2025-03-04 · tides.example.org");

    let missing = inspect("untimed notice");
    assert!(missing.date_text.is_none());
    assert!(missing.journal.is_none());
    assert!(missing.full_byline.is_empty() && missing.bylines.is_empty());

    let book = inspect("bridge book");
    assert_eq!(book.bylines[0], "Ada Linn · Invented Society Press");
    assert_eq!(book.date_text.as_deref(), Some("2021"));
}

#[test]
fn row_details_hide_only_the_shown_lines() {
    let engine = Engine::new().unwrap().without_file_watches();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ris/picker-row-metadata.ris");
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let inspect = |query, details| {
        search(
            &engine,
            query,
            &[],
            Language::English,
            SearchPresentation {
                details,
                ..SearchPresentation::default()
            },
            &Cancellation::default(),
        )
        .unwrap()
        .sections[0]
            .rows[0]
            .clone()
    };
    let shown = |authors, year, venue| RowDetails {
        authors,
        year,
        venue,
        ..RowDetails::default()
    };

    let article = inspect("lantern survey", shown(false, true, true));
    assert_eq!(article.bylines[0], "Journal of Imaginary Quays 12(3)");
    assert_eq!(article.full_byline, "2024 · Journal of Imaginary Quays 12(3)");
    // Peek, search and screen readers keep every fact.
    assert_eq!(article.authors, ["Mira Vale"]);
    let article = inspect("lantern survey", shown(true, false, true));
    assert!(article.date_text.is_none());
    assert_eq!(article.year.as_deref(), Some("2024"));
    assert_eq!(article.full_byline, "Mira Vale · Journal of Imaginary Quays 12(3)");
    let article = inspect("lantern survey", shown(true, true, false));
    assert_eq!(article.bylines, ["Mira Vale", "Vale"]);
    assert_eq!(article.journal.as_deref(), Some("Journal of Imaginary Quays"));

    // A web page's site is its venue, so without venues its authors show.
    let page = inspect("tide report", shown(true, true, false));
    assert_eq!(page.bylines[0], "Tavi Fen");
    let page = inspect("tide calendar", shown(true, true, false));
    assert!(
        page.bylines.iter().all(|line| !line.contains("harbour.example.org")),
        "{:?}",
        page.bylines
    );

    for query in ["lantern survey", "tide calendar", "tide report", "bridge book"] {
        let bare = inspect(query, shown(false, false, false));
        assert!(
            bare.full_byline.is_empty() && bare.bylines.is_empty(),
            "{query}: {:?}",
            bare.bylines
        );
        assert!(bare.date_text.is_none(), "{query}");
    }
}

#[test]
fn picker_keeps_only_the_publication_details_given_by_csl() {
    let (_dir, engine) = library(vec![
        json!({"id":"article", "title":"Invented issue only", "type":"article-journal",
            "issue":3, "publisher":"Fictional Press"}),
        json!({"id":"page", "title":"Invented monthly bulletin", "type":"webpage",
            "issued":{"date-parts":[[2025,3]]}, "accessed":{"date-parts":[[2025,4,1]]}}),
        json!({"id":"accessed", "title":"Invented annual report page", "type":"webpage",
            "accessed":{"date-parts":[[2025]]}}),
    ]);
    let inspect = |query| find(&engine, query, &[], Language::English).sections[0].rows[0].clone();
    let article = inspect("issue only");
    assert_eq!(article.bylines, ["(3)"]);
    assert!(article.journal.is_none() && article.date_text.is_none());
    assert_eq!(inspect("monthly bulletin").date_text.as_deref(), Some("2025-03"));
    assert_eq!(inspect("annual report").date_text.as_deref(), Some("read 2025"));
}

#[test]
fn picker_web_date_gives_raw_precedence_over_a_conflicting_literal() {
    let (_dir, engine) = library(vec![json!({
        "id":"invented", "title":"Invented lantern calendar", "type":"webpage",
        "issued":{"raw":"2025-03-04", "literal":"1998"}
    })]);
    let result = find(&engine, "lantern calendar", &[], Language::English);
    let row = &result.sections[0].rows[0];
    assert_eq!(row.year.as_deref(), Some("2025"));
    assert_eq!(row.date_text.as_deref(), Some("2025-03-04"));
    assert_eq!(row.full_byline, "2025-03-04");
}

#[test]
fn picker_web_date_keeps_numeric_and_string_circa_flags() {
    let (_dir, engine) = library(vec![
        json!({"id":"numeric", "title":"Invented numeric flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":1}}),
        json!({"id":"string", "title":"Invented string flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":"1"}}),
        json!({"id":"exact", "title":"Invented exact flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":0}}),
    ]);
    let dates = ["numeric flag", "string flag", "exact flag"].map(|query| {
        let result = find(&engine, query, &[], Language::English);
        result.sections[0].rows[0].date_text.clone().unwrap()
    });
    assert_eq!(dates, ["~2025-03", "~2025-03", "2025-03"]);
}

#[test]
fn a_row_says_as_much_as_its_size_allows() {
    use ibis_core::contract::settings::Density;
    let (_dir, engine) = library(vec![
        json!({
            "id":"shore", "type":"article-journal", "title":"Shorelines", "container-title":"Quays",
            "author":[{"family":"Vale"}], "issued":{"date-parts":[[2024]]},
            "abstract":"<p>Abstract: Tides, <i>e.g.</i> in Fen, move sand. More follows.</p>"
        }),
        json!({"id":"fen", "type":"book", "title":"Shoreless", "abstract":" "}),
    ]);
    let snapshot = engine.snapshot().unwrap();
    let shown = |key: &str, size| {
        let object = snapshot
            .objects()
            .iter()
            .find(|object| object.object.id().key.contains(key));
        let details = RowDetails {
            size,
            ..RowDetails::default()
        };
        let row = super::row(object.unwrap(), Language::English, details).unwrap();
        (row.bylines.first().cloned().unwrap_or_default(), row.about)
    };
    let about = Some("Tides, e.g. in Fen, move sand.".to_owned());
    assert_eq!(shown("shore", Density::Small), ("Vale".into(), None));
    assert_eq!(shown("shore", Density::Medium), ("Vale · Quays".into(), None));
    assert_eq!(shown("shore", Density::Large), ("Vale · Quays".into(), about));
    assert_eq!(shown("fen", Density::Large).1, None);
}

#[test]
fn picker_title_keeps_comparisons_and_drops_formatting() {
    let (_dir, engine) = library(vec![json!({"id":"shore","type":"book",
        "title":"<span class = \"nocase\">X</span> <i>Sea birds</i> <I >海鳥</I> p < 0.05"})]);
    let result = find(&engine, "birds", &[], Language::English);
    assert_eq!(result.sections[0].rows[0].title, "X Sea birds 海鳥 p < 0.05");
}

#[test]
fn search_explains_an_author_hidden_by_et_al() {
    let (_dir, engine) = library(vec![json!({
        "id":"birds", "title":"Invented birds", "type":"book",
        "author":[{"family":"Rook"},{"family":"Vale"},{"family":"林"},{"family":"Müller"}]
    })]);
    let reasons = |q| {
        find(&engine, q, &[], Language::English).sections[0].rows[0]
            .match_reasons
            .clone()
    };
    assert!(reasons("rook").is_empty());
    assert_eq!(reasons("muller"), ["Matched in the authors"]);
    assert_eq!(reasons("author:muller"), ["Matched in the authors"]);
    assert_eq!(reasons("rook muller"), ["Matched in the authors"]);
}

#[test]
fn search_explains_unexpected_matches_without_labelling_ordinary_rows() {
    let (_dir, engine) = library(vec![json!({
        "id": "invented", "title": "Invented lanterns", "type": "article-journal",
        "container-title": "Imaginary Letters", "issued": {"date-parts":[[2022]]},
        "abstract": "A fictional catalogue of peregrinations.", "keyword": "pernoctation", "date-added": "2026-01-05"
    })]);
    let reasons = |query, language| {
        find(&engine, query, &[], language)
            .sections
            .into_iter()
            .flat_map(|section| section.rows)
            .next()
            .unwrap_or_else(|| panic!("no result for {query:?}"))
            .match_reasons
    };
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "peregrinations");
    let peek = picker
        .peek(
            &engine,
            PickerPeekRequest {
                item: state.highlight.unwrap(),
                revision: state.revision,
                include_pdf: None,
            },
        )
        .unwrap();
    let found = find(&engine, "peregrinations", &[], Language::English);
    assert!(peek.sentence.is_some() && peek.sentence == found.sections[0].rows[0].sentence);
    let parts = &found.sections[0].rows[0].line_parts;
    assert_eq!(
        parts.iter().map(|part| part.text.as_str()).collect::<Vec<_>>(),
        ["2022", "In the abstract"]
    );
    assert_eq!(
        reasons("peregrinations", Language::English),
        ["Matched in the abstract"]
    );
    let said = |query| {
        let row = find(&engine, query, &[], Language::English)
            .sections
            .remove(0)
            .rows
            .remove(0);
        let words = row.sentence.map_or(Vec::new(), |sentence| sentence.words);
        words
            .into_iter()
            .map(|words| (words.text, words.found))
            .collect::<Vec<_>>()
    };
    let words = |text: &str, found| (text.to_owned(), found);
    assert_eq!(
        said("peregrin"),
        [
            words("A fictional catalogue of ", false),
            words("peregrinations", true),
            words(".", false)
        ]
    );
    for query in ["lanterns", "pernoctation", "lantrns"] {
        assert_eq!(said(query), [], "{query}: the title leads");
    }
    assert_eq!(reasons("lantrns", Language::English), ["Spelling match"]);
    assert_eq!(
        reasons("pernoctation unobtainium", Language::English),
        ["Matched in the keywords"]
    );
    assert!(reasons("lanterns peregrinations", Language::English).is_empty());
    assert!(reasons("", Language::English).is_empty());
}

#[test]
fn locator_recovery_names_the_reference_that_needs_editing() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let owner = state.citation[0].row.id.clone();
    let original = state.citation[0].edit_target.occurrence.unwrap();
    let state = act(&mut picker, &engine, json!({"intent":"repeat","occurrence":original}));
    let repeated = state.citation[1].edit_target.occurrence.unwrap();
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":state.citation[1].edit_target,
            "details":{"locator":{"term":"page","value":"17 [appendix]"},
            "prefix":null,"suffix":"and compare","form":null}}),
    );
    let status = state.screen.notice.unwrap().status.unwrap();
    assert!(matches!(status.fix, Some(PickerFix::EditLocator)));
    assert_eq!(status.item, Some(owner));
    assert_eq!(status.occurrence, Some(repeated));
}

#[test]
fn typed_references_read_as_the_citation_that_will_be_delivered() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"vale p12; fen ch3"}),
    );
    assert_eq!(state.query, "vale p12; fen ch3");
    assert_eq!(state.citation.len(), 2);
    assert!(
        state
            .citation
            .iter()
            .all(|entry| !entry.added && entry.details.locator.is_some())
    );
    assert_eq!(state.citation[1].note.as_deref(), Some("p. 12"));
    assert_eq!(
        state.reads_as.as_deref().map(crate::catalogue::unmarked).as_deref(),
        Some("Chapter 3 · then 1 more reference")
    );
    let preview = state.screen.preview.unwrap();
    assert!(preview.text.contains("12") && preview.text.contains('3'));
    let nodes = preview.display.nodes;
    let mut owners: Vec<_> = nodes.iter().filter_map(|node| node.item).collect();
    owners.sort_unstable();
    assert_eq!(owners, [0, 1]);
    assert_eq!(
        nodes
            .into_iter()
            .flat_map(|node| node.content)
            .map(|run| run.text)
            .collect::<String>(),
        preview.text
    );
    // A signal is read only before more words; a plain title search is left alone.
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"see vale"}));
    assert_eq!(state.citation[0].details.prefix.as_deref(), Some("see"));
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"invented bridges"}),
    );
    assert_eq!(state.reads_as, None);
}

pub(super) fn add_then_remove(picker: &mut PickerSession, engine: &Engine, query: &str) -> PickerState {
    let found = typed(picker, engine, query);
    let toggle = json!({"intent":"toggle","item":found.highlight});
    act(picker, engine, toggle.clone());
    act(picker, engine, toggle)
}

#[test]
fn removed_work_in_a_key_list() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let removed = add_then_remove(&mut picker, &engine, "fen2023, vale2024");
    assert_eq!(removed.highlight, Some(ids(&engine).1));
    assert_eq!(removed.citation[0].edit_target.index, 0);
    let sent = returns_on(&engine, &mut picker, &removed);
    assert_eq!(sent.screen.preview.unwrap().text, "(Vale, 2024)");
    assert_eq!(sent.deliver.unwrap().ticket, removed.screen.preview.unwrap().ticket);
    assert_eq!(removed.screen.delivery_plan.title, "Copy Citation");
}

#[test]
fn removed_work_in_a_finished_search() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    add_then_remove(&mut picker, &engine, "fen");
    let next = typed(&mut picker, &engine, "fen; vale");
    let sent = returns_on(&engine, &mut picker, &next);
    assert_eq!(sent.screen.preview.unwrap().text, "(Vale, 2024)");
    assert_eq!(sent.deliver.unwrap().ticket, next.screen.preview.unwrap().ticket);
    assert_eq!(next.screen.delivery_plan.title, "Copy Citation");
}

#[test]
fn removed_work_keeps_its_page_after_a_semicolon() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    add_then_remove(&mut picker, &engine, "imaginary 17");
    let other = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert!(other.citation[0].details.locator.is_none());
    let next = typed(&mut picker, &engine, "imaginary 17;");
    let sent = returns_on(&engine, &mut picker, &next);
    assert_eq!(sent.deliver.unwrap().ticket, next.screen.preview.unwrap().ticket);
    assert_eq!(sent.screen.preview.unwrap().text, other.screen.preview.unwrap().text);
}

#[test]
fn removed_work_does_not_lend_its_page_to_a_second_removal() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    add_then_remove(&mut picker, &engine, "imaginary 17");
    let other = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    let second = json!({"intent":"toggle","item":other.highlight});
    act(&mut picker, &engine, second.clone());
    act(&mut picker, &engine, second.clone());
    let added = act(&mut picker, &engine, second);
    assert_eq!(added.screen.preview.unwrap().text, other.screen.preview.unwrap().text);
}

#[test]
fn removed_work_stays_out_when_adding_it_again_is_undone() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let vale = typed(&mut picker, &engine, "vale");
    act(&mut picker, &engine, json!({"intent":"toggle","item":vale.highlight}));
    let removed = add_then_remove(&mut picker, &engine, "fen");
    let again = act(
        &mut picker,
        &engine,
        json!({"intent":"toggle","item":removed.highlight}),
    );
    let undo = act(&mut picker, &engine, json!({"intent":"undo"}));
    let sent = returns_on(&engine, &mut picker, &undo);
    assert_eq!(sent.deliver.unwrap().ticket, undo.screen.preview.unwrap().ticket);
    assert_eq!(sent.screen.preview.unwrap().text, removed.screen.preview.unwrap().text);
    let redo = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert_eq!(redo.screen.preview.unwrap().text, again.screen.preview.unwrap().text);
    assert!(redo.citation.iter().all(|entry| entry.added));
}

#[test]
fn removed_work_returns_on_retyping_the_same_words() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    add_then_remove(&mut picker, &engine, "fen");
    assert!(picker.refresh(&engine).citation.is_empty());
    let replaced = typed(&mut picker, &engine, "fen");
    let sent = returns_on(&engine, &mut picker, &replaced);
    assert_eq!(sent.screen.preview.unwrap().text, "(Fen, 2023)");
    assert_eq!(sent.deliver.unwrap().ticket, replaced.screen.preview.unwrap().ticket);
}

#[test]
fn removing_the_highlighted_reference_keeps_it_out_of_the_citation() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = session(&engine, "apa");
    typed(&mut picker, &engine, "vale");
    let first = act(&mut picker, &engine, json!({"intent":"toggle","item":vale}));
    typed(&mut picker, &engine, "fen");
    let both = act(&mut picker, &engine, json!({"intent":"toggle","item":fen}));
    let fen_entry = both.citation.iter().find(|entry| entry.row.id == fen).unwrap();
    let removed = act(
        &mut picker,
        &engine,
        json!({"intent":"remove","item":fen,"occurrence":fen_entry.edit_target.occurrence}),
    );
    let only_vale = |state: &PickerState| {
        assert_eq!(state.screen.delivery_plan.title, first.screen.delivery_plan.title);
        assert_eq!(state.screen.preview.as_ref().unwrap().text, "(Vale, 2024)");
        assert_eq!(state.citation.len(), 1);
        assert_eq!(state.citation[0].row.id, vale);
    };
    only_vale(&removed);
    let late = picker.refresh(&engine);
    assert_eq!(late.highlight.as_ref(), Some(&fen));
    only_vale(&late);
    for run_action in [true, false] {
        let press = json!({"intent":"enter","shown":late.revision,"run_action":run_action});
        let sent = act(&mut picker, &engine, press);
        only_vale(&sent);
        assert_eq!(
            sent.deliver.unwrap().ticket,
            late.screen.preview.as_ref().unwrap().ticket
        );
    }
    let add = json!({"intent":"add","shown":late.revision});
    only_vale(&act(&mut picker, &engine, add));
    let again = typed(&mut picker, &engine, "bridges");
    assert_eq!(again.citation.len(), 2);
    assert!(again.citation.iter().any(|entry| entry.row.id == fen && !entry.added));
}

#[test]
fn removing_the_only_highlighted_reference_waits_for_a_choice() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let toggle = json!({"intent":"toggle","item":fen});
    for backspace in [true, false] {
        let mut picker = with_recent(&engine, vec![vale.clone()]);
        typed(&mut picker, &engine, "fen 17");
        let added = act(&mut picker, &engine, toggle.clone());
        let remove = if backspace {
            json!({"intent":"backspace","shown":added.revision})
        } else {
            toggle.clone()
        };
        let empty = act(&mut picker, &engine, remove);
        assert_eq!(empty.highlight.as_ref(), Some(&fen));
        assert!(empty.citation.is_empty() && empty.screen.preview.is_none());
        assert!(!empty.screen.can_add && !matches!(empty.screen.enter_action, Some(PickerEnterAction::Deliver)));
        assert!(returns_on(&engine, &mut picker, &empty).deliver.is_none());
        assert!(act(&mut picker, &engine, json!({"intent":"add"})).citation.is_empty());
        let chosen = if backspace {
            let clicked = act(&mut picker, &engine, click(&empty, &fen));
            assert!(clicked.deliver.is_some());
            clicked
        } else {
            act(&mut picker, &engine, toggle.clone())
        };
        assert_eq!(chosen.citation.len(), 1);
        assert_eq!(chosen.citation[0].row.id, fen);
        assert_eq!(chosen.citation[0].note.as_deref(), Some("p. 17"));
    }
}

#[test]
fn removing_a_reference_keeps_its_page_off_the_next_row() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    let found = typed(&mut picker, &engine, "imaginary 17");
    let row = found.highlight.unwrap();
    let added = act(&mut picker, &engine, json!({"intent":"toggle","item":row}));
    let occurrence = added.citation[0].edit_target.occurrence;
    let remove = json!({"intent":"remove","item":row,"occurrence":occurrence});
    let twice = act(&mut picker, &engine, json!({"intent":"repeat","occurrence":occurrence}));
    let once = act(&mut picker, &engine, remove);
    assert_eq!(once.citation.len(), 1);
    assert_eq!(
        once.citation[0].edit_target.occurrence,
        twice.citation[1].edit_target.occurrence
    );
    let empty = act(&mut picker, &engine, json!({"intent":"toggle","item":row}));
    assert!(empty.citation.is_empty());
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(restored.citation.len(), 1);
    assert_eq!(
        restored.citation[0].edit_target.occurrence,
        once.citation[0].edit_target.occurrence
    );
    assert_eq!(restored.citation[0].note.as_deref(), Some("p. 17"));
    let removed = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert!(removed.citation.is_empty());
    let edge = act(&mut picker, &engine, json!({"intent":"move","step":-1}));
    assert!(edge.citation.is_empty());
    let other = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert_ne!(other.citation[0].row.id, row);
    assert!(other.citation[0].details.locator.is_none());
    let both = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(both.citation.len(), 2);
    for entry in both.citation {
        assert_eq!(entry.note.as_deref(), (entry.row.id == row).then_some("p. 17"));
    }
    act(&mut picker, &engine, json!({"intent":"redo"}));
    let back = act(&mut picker, &engine, json!({"intent":"move","step":-1}));
    assert_eq!(back.citation[0].row.id, row);
    assert_eq!(back.citation[0].note.as_deref(), Some("p. 17"));
}

#[test]
fn removing_another_reference_keeps_the_pending_highlight() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = session(&engine, "apa");
    typed(&mut picker, &engine, "vale 12");
    act(&mut picker, &engine, json!({"intent":"toggle","item":vale}));
    typed(&mut picker, &engine, "fen");
    let removed = act(&mut picker, &engine, json!({"intent":"remove","item":vale}));
    assert_eq!(removed.citation.len(), 1);
    assert_eq!(removed.citation[0].row.id, fen);
    assert!(!removed.citation[0].added && removed.citation[0].details.locator.is_none());
    assert!(returns_on(&engine, &mut picker, &removed).deliver.is_some());
}

#[test]
fn toggle_preserves_a_compound_query_and_tab_stages_every_pending_reference() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    for word_pane in [false, true] {
        let mut picker = session(&engine, "apa");
        let presentation = PickerPresentation {
            word_pane,
            ..Default::default()
        };
        picker
            .act(&engine, PickerIntent::Presentation { presentation })
            .unwrap();
        let query = "vale p12; fen ch3";
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert_eq!(typed.highlight.as_ref(), Some(&fen));
        let toggle = typed
            .screen
            .actions
            .into_iter()
            .find(|a| a.id == PickerActionId::Toggle)
            .unwrap();
        let staged = picker.act(&engine, *toggle.intent.unwrap()).unwrap();
        assert_eq!(staged.query, query);
        assert_eq!(staged.citation.iter().filter(|entry| entry.added).count(), 1);
        let one = &staged.citation[0];
        assert_eq!(one.row.id, fen);
        assert_eq!(one.details.locator.as_ref().unwrap().value, "3");
        let toggle = staged.screen.actions.iter().find(|a| a.id == PickerActionId::Toggle);
        let toggle = toggle.unwrap();
        assert!(toggle.keys.is_empty(), "the key adds, and this row now removes");
        let removed = picker.act(&engine, *toggle.intent.clone().unwrap()).unwrap();
        assert_eq!(removed.query, query);
        assert_eq!(shown_titles(&removed), ["Imaginary lanterns"]);
        assert!(removed.citation.iter().all(|entry| !entry.added));
        let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
        assert_eq!(restored.citation[0].edit_target.occurrence, one.edit_target.occurrence);
        assert!(restored.screen.can_add);
        let both = act(&mut picker, &engine, json!({"intent":"add"}));
        assert!(both.query.is_empty() && both.citation.iter().all(|entry| entry.added));
        assert_eq!(both.citation.len(), 2);
        assert_eq!(both.citation[0].edit_target.occurrence, one.edit_target.occurrence);
        assert_eq!(both.citation[1].row.id, vale);
        assert_eq!(both.citation[1].note.as_deref(), Some("p. 12"));
        act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
        let again = act(&mut picker, &engine, json!({"intent":"add"}));
        assert!(again.query.is_empty());
        assert_eq!(again.citation.len(), 2, "adding never removes a duplicate");
        let undo = act(&mut picker, &engine, json!({"intent":"undo"}));
        assert_eq!(undo.citation.len(), 1);
        assert_eq!(undo.citation[0].edit_target.occurrence, one.edit_target.occurrence);
    }
}

#[test]
fn tab_adds_and_the_citation_keeps_its_own_order_with_undo() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(state.query, "");
    assert_eq!(
        state.citation.len(),
        1,
        "the recent list beside an added citation isn’t cited"
    );
    assert!(state.citation[0].added);
    assert_eq!(state.citation[0].note.as_deref(), Some("p. 12"));
    let vale = state.citation[0].row.id.clone();
    act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let typing = act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    assert_eq!(
        typing.citation.len(),
        2,
        "Return would also cite the highlighted reference"
    );
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let fen = state.citation[0].row.id.clone();
    assert!(state.citation.iter().all(|entry| entry.added));
    let state = act(&mut picker, &engine, json!({"intent":"reorder","item":fen,"step":1}));
    assert_eq!(state.citation[1].row.id, fen);
    assert!(state.keep_order);
    let state = act(&mut picker, &engine, json!({"intent":"remove","item":vale}));
    assert_eq!(state.citation.len(), 1);
    let state = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(state.citation.len(), 2);
    assert!(!state.can_undo);
    let first = state.revision;
    let state = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert!(state.revision > first);
    picker.delivered();
    let resume = picker.take_resume(false);
    let state = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        Language::English,
        resume,
    );
    assert!(state.citation.len() <= 1 && state.citation.iter().all(|entry| !entry.added));
}

#[test]
fn page_menu_key_and_palette_follow_the_focused_occurrence_and_reject_stale_targets() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    let first = &added.citation[0].edit_target;
    let mut state = act(
        &mut picker,
        &engine,
        json!({"intent":"repeat","occurrence":first.occurrence}),
    );
    let edit = |target: &PickerEditTarget, value| {
        json!({"intent":"details", "target":target,
        "details":{"locator":{"term":"chapter","value":value}}})
    };
    for index in [0, 1] {
        let row = &state.citation[index].edit_target;
        act(&mut picker, &engine, json!({"intent":"input-used","mouse":false}));
        let commands = act(&mut picker, &engine, json!({"intent":"open-palette","target":row}));
        let command = commands
            .screen
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .find(|row| row.command == Some(PickerActionId::Page))
            .unwrap();
        let run = act(
            &mut picker,
            &engine,
            json!({"intent":"enter","run_action":true,"clicked":command.id}),
        );
        assert!(matches!(
            run.effect,
            Some(PickerEffect::Run {
                action: PickerActionId::Page
            })
        ));
        let key = run
            .screen
            .actions
            .iter()
            .find(|a| a.id == PickerActionId::Page)
            .unwrap();
        let target = key.edit_target.as_ref().unwrap();
        assert!(run.screen.row_menus.iter().any(|menu| menu.items.contains(&row.item)
            && menu.actions.iter().any(|a| a.id == key.id && a.label == key.label)));
        assert_eq!(target, &run.citation[index].edit_target);
        assert_eq!(target.occurrence, row.occurrence);
        state = act(&mut picker, &engine, edit(target, ["3", "7"][index]));
    }
    let stale = &state.citation[1].edit_target;
    let remove = state
        .screen
        .actions
        .iter()
        .find(|a| a.id == PickerActionId::Toggle)
        .unwrap()
        .intent
        .clone()
        .unwrap();
    act(&mut picker, &engine, json!({"intent":"keep-order","on":true}));
    picker.act(&engine, *remove).unwrap();
    let state = act(&mut picker, &engine, edit(stale, "99"));
    let mut wrong = state.citation[1].edit_target.clone();
    wrong.occurrence = first.occurrence;
    let state = act(&mut picker, &engine, edit(&wrong, "99"));
    assert_eq!(
        state
            .citation
            .iter()
            .map(|entry| entry.details.locator.as_ref().unwrap().value.as_str())
            .collect::<Vec<_>>(),
        ["3", "7"]
    );
}

#[test]
fn adding_an_already_cited_reference_explains_how_to_repeat_with_the_typed_page() {
    let (_dir, engine) = library(vec![json!({"id":"taylor","type":"book","title":"Taylor field notes",
            "author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}})]);
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"taylor p12"}));
    let first = act(&mut picker, &engine, json!({"intent":"add"}));
    act(&mut picker, &engine, json!({"intent":"type","query":"taylor p22"}));
    let duplicate = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(duplicate.citation.len(), 1);
    let notice = duplicate.screen.notice.unwrap();
    assert!(matches!(notice.kind, PickerNoticeKind::Remark));
    assert!(notice.text.contains("Cite This Reference Again"));
    let repeated = act(
        &mut picker,
        &engine,
        json!({"intent":"repeat","occurrence":first.citation[0].edit_target.occurrence}),
    );
    assert_eq!(
        repeated
            .citation
            .iter()
            .map(|entry| entry.details.locator.as_ref().unwrap().value.as_str())
            .collect::<Vec<_>>(),
        ["12", "22"]
    );
}

#[test]
fn a_page_typed_for_a_chosen_work_is_cited_or_refused_in_words() {
    let (_dir, engine) = library(vec![json!({"id":"taylor","type":"book","title":"Taylor field notes",
            "author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}})]);
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"taylor"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let typed = act(&mut picker, &engine, json!({"intent":"type","query":"taylor, p. 23"}));
    assert_eq!(typed.citation.len(), 1);
    assert_eq!(typed.screen.preview.as_ref().unwrap().text, "(Taylor, 2026, p. 23)");
    // Taken away again before it was added, the page leaves no trace.
    let back = act(&mut picker, &engine, json!({"intent":"type","query":"taylor"}));
    assert_eq!(back.screen.preview.as_ref().unwrap().text, "(Taylor, 2026)");
    act(&mut picker, &engine, json!({"intent":"type","query":"taylor, p. 23"}));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(added.screen.preview.as_ref().unwrap().text, "(Taylor, 2026, p. 23)");
    // A page the person gave stays, and the other one is not shown as if it were cited.
    let other = act(&mut picker, &engine, json!({"intent":"type","query":"taylor, p. 40"}));
    assert_eq!(other.screen.preview.as_ref().unwrap().text, "(Taylor, 2026, p. 23)");
    let said = other.reads_as.unwrap();
    assert!(
        said.contains("already in the citation") && !said.contains("40"),
        "{said}"
    );
    let undone = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(undone.citation.len(), 1);
}

#[test]
fn a_page_or_prefix_taken_away_stays_away_while_the_search_still_has_it() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    typed(&mut picker, &engine, "lanterns");
    act(&mut picker, &engine, json!({"intent":"add"}));
    let shown = typed(&mut picker, &engine, "see lanterns, p. 23");
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(see Vale, 2024, p. 23)");
    let edit = |picker: &mut PickerSession, shown: &PickerState, details| {
        act(
            picker,
            &engine,
            json!({"intent":"details","target":shown.citation[0].edit_target,"details":details}),
        )
    };
    let shown = edit(&mut picker, &shown, json!({"prefix":"see"}));
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(see Vale, 2024)");
    let shown = edit(&mut picker, &shown, json!({}));
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(Vale, 2024)");
    // Typed again, both count again.
    let shown = typed(&mut picker, &engine, "see lanterns, p. 24");
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(see Vale, 2024, p. 24)");
    // Also for a paper that was away while they were typed.
    let shown = edit(&mut picker, &shown, json!({}));
    let vale = &shown.citation[0].row.id;
    act(&mut picker, &engine, json!({"intent":"remove","item":vale}));
    typed(&mut picker, &engine, "see lanterns, p. 25");
    let shown = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(see Vale, 2024, p. 25)");
    // Start Over takes the search away, and Undo still brings back what it gave.
    act(&mut picker, &engine, json!({"intent":"start-over"}));
    let shown = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(shown.query, "");
    assert_eq!(shown.screen.preview.as_ref().unwrap().text, "(see Vale, 2024, p. 25)");
}

fn check_first_typed_page(added: bool) {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    if added {
        typed(&mut picker, &engine, "lanterns");
        act(&mut picker, &engine, json!({"intent":"add"}));
    }
    let shown = typed(&mut picker, &engine, "lanterns, p. 17; lanterns, p. 63");
    let sent = press_return(&mut picker, &engine, &shown);
    let said = shown.reads_as.unwrap();
    let preview = shown.screen.preview.unwrap().text;
    let citation = delivered(&engine, &sent);
    assert_eq!(shown.citation.len(), 1);
    assert_eq!(preview, "(Vale, 2024, p. 17)");
    assert_eq!(citation.result().text, preview);
    assert!(
        said.contains("already in the citation") && !said.contains("63"),
        "{said}"
    );
}

#[test]
fn a_repeated_paper_keeps_the_first_typed_page() {
    check_first_typed_page(false);
}

#[test]
fn an_added_paper_keeps_the_first_of_two_pages_typed_together() {
    check_first_typed_page(true);
}

#[test]
fn repeated_reference_occurrences_keep_their_pages_through_delivery() {
    let (dir, engine) = library(vec![
        json!({"id":"taylor","type":"book","title":"Taylor field notes",
            "author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}}),
        json!({"id":"rivera","type":"book","title":"Rivera field notes",
            "author":[{"family":"Rivera"}],"issued":{"date-parts":[[2024]]}}),
    ]);
    let mut picker = session(&engine, "apa");
    let mut add = |query| {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        act(&mut picker, &engine, json!({"intent":"add"}))
    };
    let single = add("taylor p12");
    assert!(single.screen.repeat_reference.is_some());
    assert_eq!(single.screen.preview.as_ref().unwrap().text, "(Taylor, 2026, p. 12)");
    let item = &single.citation[0].row.id;
    let original = single.citation[0].edit_target.occurrence.unwrap();
    assert_eq!(
        single.screen.shelf,
        Some(PickerShelf::Edit {
            target: single.citation[0].edit_target.clone()
        })
    );
    let pair = add("rivera");
    assert_eq!(single.screen.disclosure, single.citation[0].note);
    assert_eq!(pair.screen.disclosure.as_deref(), Some("2 works"));
    let rivera = pair.citation[0].edit_target.occurrence.unwrap();
    // Editing the second row in the shelf does not select it in search.
    let edited = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":pair.citation[1].edit_target,
            "details":{"locator":{"term":"page","value":"12"}}}),
    );
    let page = edited
        .screen
        .actions
        .iter()
        .find(|a| a.id == PickerActionId::Page)
        .unwrap();
    assert_eq!(page.edit_target.as_ref(), Some(&edited.citation[0].edit_target));
    act(&mut picker, &engine, json!({"intent":"keep-order","on":true}));
    let repeated = act(&mut picker, &engine, json!({"intent":"repeat","occurrence":original}));
    let later = repeated.citation[2].edit_target.occurrence.unwrap();
    let command = repeated
        .screen
        .actions
        .iter()
        .find(|a| a.id == PickerActionId::Page)
        .unwrap();
    assert_eq!(
        serde_json::to_value(command).unwrap()["edit_target"],
        json!({"item":item,"occurrence":later,"revision":repeated.revision,"index":2})
    );
    assert_eq!(repeated.screen.shelf, Some(PickerShelf::References {}));
    assert_ne!(original, later);
    assert_eq!(repeated.citation[2].row.id, *item);
    assert_eq!(repeated.citation[2].details, PickerDetails::default());
    assert_eq!(repeated.screen.chosen_label.as_deref(), Some("3 chosen"));
    let works: std::collections::BTreeSet<_> = repeated.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(works.len(), 2, "two works, one of them cited twice");
    assert!(
        repeated
            .screen
            .sections
            .iter()
            .all(|section| section.rows.iter().all(|row| row.id != *item)),
        "a chosen work stays in the card, not the list"
    );

    let page = |target: &PickerEditTarget, value| {
        json!({"intent":"details", "target":target,
        "details":{"locator":{"term":"page","value":value}}})
    };
    let ids = |state: &PickerState| {
        state
            .citation
            .iter()
            .map(|entry| entry.edit_target.occurrence.unwrap())
            .collect::<Vec<_>>()
    };
    let detailed = act(&mut picker, &engine, page(command.edit_target.as_ref().unwrap(), "47"));
    let in_order = "(Taylor, 2026, p. 12; Rivera, 2024; Taylor, 2026, p. 47)";
    let reversed = "(Taylor, 2026, p. 47; Rivera, 2024; Taylor, 2026, p. 12)";
    let preview = detailed.screen.preview.unwrap();
    assert_eq!(preview.text, in_order);
    for (index, page) in [(0, "12"), (2, "47")] {
        let run: String = preview
            .display
            .nodes
            .iter()
            .filter(|node| node.item == Some(index))
            .flat_map(|node| node.content.iter().map(|part| part.text.as_str()))
            .collect();
        assert!(run.contains(&format!("p. {page}")), "{run}");
    }
    let reorder = |occurrence, step| json!({"intent":"reorder","item":item,"occurrence":occurrence,"step":step});
    let moved = act(&mut picker, &engine, reorder(later, -1));
    assert_eq!(moved.screen.shelf, Some(PickerShelf::References {}));
    assert_eq!(ids(&moved), [original, later, rivera]);
    assert_eq!(
        moved.screen.preview.unwrap().text,
        "(Taylor, 2026, p. 12, 2026, p. 47; Rivera, 2024)"
    );
    let undone = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(ids(&undone), [original, rivera, later]);
    assert_eq!(undone.screen.preview.unwrap().text, in_order);
    let redone = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert_eq!(ids(&redone), [original, later, rivera]);
    act(&mut picker, &engine, reorder(later, -1));
    let moved = act(&mut picker, &engine, reorder(original, 1));
    assert_eq!(ids(&moved), [later, rivera, original]);
    assert_eq!(moved.screen.preview.unwrap().text, reversed);

    let remove = json!({"intent":"remove","item":item,"occurrence":original});
    let removed = act(&mut picker, &engine, remove.clone());
    assert_eq!(ids(&removed), [later, rivera]);
    let stale = act(&mut picker, &engine, page(&moved.citation[2].edit_target, "99"));
    assert_eq!(stale.citation[0].note.as_deref(), Some("p. 47"));
    act(&mut picker, &engine, page(&stale.citation[0].edit_target, "48"));
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(restored.screen.shelf, Some(PickerShelf::References {}));
    assert_eq!(ids(&restored), [later, rivera, original]);
    assert_eq!(
        restored.screen.preview.unwrap().text,
        "(Taylor, 2026, p. 48; Rivera, 2024; Taylor, 2026, p. 12)"
    );
    let removed_again = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert_eq!(ids(&removed_again), [later, rivera]);
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    act(&mut picker, &engine, page(&restored.citation[0].edit_target, "47"));

    let draft = picker.draft();
    let resumed = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        Language::English,
        Some(draft.into()),
    );
    assert!(ids(&resumed).iter().all(|id| *id > later));
    let stale_remove = act(&mut picker, &engine, remove);
    assert_eq!(ids(&stale_remove), ids(&resumed));
    let preview = stale_remove.screen.preview.unwrap();
    assert_eq!(preview.text, reversed);
    let acknowledged = deliver(
        &engine,
        &dir.path().join("settings.json"),
        PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            intent: DeliveryIntent::Copy {},
            refusal: None,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        },
        Context::default(),
        |_| true,
        |grant| {
            assert_eq!(grant.text, reversed);
            Ok(DeliveryAck::Written)
        },
    )
    .unwrap()
    .ack;
    assert_eq!(acknowledged.unwrap(), DeliveryAck::Written);

    let mut entries_only = session(&engine, "ieee");
    act(&mut entries_only, &engine, json!({"intent":"type","query":"taylor"}));
    let state = act(&mut entries_only, &engine, json!({"intent":"add"}));
    assert!(state.screen.repeat_reference.is_none());
    let occurrence = state.citation[0].edit_target.occurrence.unwrap();
    let state = act(
        &mut entries_only,
        &engine,
        json!({"intent":"repeat","occurrence":occurrence}),
    );
    assert_eq!(ids(&state), [occurrence]);
}

#[test]
fn a_format_used_once_drops_forms_it_cannot_write() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":state.citation[0].edit_target,"details":{"locator":null,"prefix":null,"suffix":null,"form":"narrative"}}),
    );
    assert_eq!(state.citation[0].details.form, Some(CitationForm::Narrative));
    let state = act(&mut picker, &engine, json!({"intent":"use-format","id":"cite"}));
    assert!(state.format_held);
    assert_eq!(state.format.as_deref(), Some("cite"));
    assert!(state.citation[0].details.form.is_none() || state.forms.contains(&CitationForm::Narrative));
    assert!(
        picker
            .act(
                &engine,
                serde_json::from_value(json!({"intent":"use-format","id":"nothing"})).unwrap()
            )
            .is_err()
    );
}

#[test]
fn an_entry_drawn_once_is_drawn_again_when_its_reference_changes() {
    let (dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let entry = |state: PickerState| state.screen.preview.and_then(|preview| preview.entry).unwrap().text;
    assert!(entry(act(&mut picker, &engine, json!({"intent":"type","query":"vale"}))).contains("Imaginary lanterns"));
    assert!(entry(act(&mut picker, &engine, json!({"intent":"type","query":"fen"}))).contains("Invented bridges"));
    // Back to the first reference: the kept entry, still its own.
    assert!(entry(act(&mut picker, &engine, json!({"intent":"type","query":"vale"}))).contains("Imaginary lanterns"));
    let path = dir.path().join("invented.csljson");
    let edited = std::fs::read_to_string(&path)
        .unwrap()
        .replace("Imaginary lanterns", "Imaginary harbours");
    std::fs::write(&path, edited).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    picker.refresh(&engine);
    assert!(entry(act(&mut picker, &engine, json!({"intent":"type","query":"vale"}))).contains("Imaginary harbours"));
}

#[test]
fn the_reader_shows_the_staged_citation_without_changing_the_picker() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let before = act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let item = before
        .citation
        .iter()
        .find(|entry| !entry.added)
        .unwrap()
        .row
        .id
        .clone();
    let page = Some(Locator {
        term: LocatorTerm::Page,
        value: "41".into(),
    });
    let (_, shown) = picker.preview_citation(&engine, &item, page.clone()).unwrap();
    assert!(shown.contains("Vale") && shown.contains("Fen") && shown.contains("41"));
    assert_eq!(picker.pending().iter().filter(|entry| entry.added).count(), 1);
    let ticket = before.screen.preview.unwrap();
    assert!(
        engine
            .citations()
            .prepared(SessionId::PICKER, &ticket.ticket, &ticket.content_hash)
            .is_ok()
    );
    picker
        .stage_preview(&engine, &item, page, ibis_core::contract::preview::PreviewNext::Deliver)
        .unwrap();
    let after = act(&mut picker, &engine, json!({"intent":"preview"}));
    assert_eq!(shown, after.screen.preview.unwrap().text);

    act(&mut picker, &engine, json!({"intent":"type","query":"fen 41"}));
    let (_, cleared) = picker.preview_citation(&engine, &item, None).unwrap();
    assert!(!cleared.contains("41"));
    picker
        .stage_preview(&engine, &item, None, ibis_core::contract::preview::PreviewNext::Deliver)
        .unwrap();
    assert_eq!(
        cleared,
        act(&mut picker, &engine, json!({"intent":"preview"}))
            .screen
            .preview
            .unwrap()
            .text
    );
}

#[test]
fn format_preview_renders_the_highlight_and_draft_without_changing_the_delivery_ticket() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let request = |revision, id: &str| PickerFormatPreviewRequest {
        id: id.into(),
        revision,
    };
    let highlighted = act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let apa = picker
        .format_preview(&engine, request(highlighted.revision, "apa"))
        .unwrap();
    assert_eq!(
        apa.citation.as_ref().map(|citation| citation.text.as_str()),
        Some("(Vale, 2024, p. 12)")
    );
    assert_eq!(
        picker
            .format_preview(&engine, request(highlighted.revision, "apa"))
            .unwrap()
            .citation
            .map(|citation| citation.text),
        apa.citation.map(|citation| citation.text)
    );
    assert!(apa.entry.unwrap().text.contains("Imaginary lanterns"));
    let shown = highlighted.screen.preview.unwrap();
    assert!(
        engine
            .citations()
            .prepared(SessionId::PICKER, &shown.ticket, &shown.content_hash)
            .is_ok()
    );
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(
        picker
            .format_preview(&engine, request(highlighted.revision, "apa"))
            .unwrap()
            .citation
            .is_none()
    );
    let refs = picker
        .format_preview(&engine, request(added.revision, "reading-list"))
        .unwrap()
        .citation
        .unwrap()
        .text;
    assert!(refs.contains("Imaginary lanterns") && !refs.contains("p. 12"), "{refs}");
    let selected = act(&mut picker, &engine, json!({"intent":"use-format","id":"reading-list"}));
    assert_eq!(selected.screen.preview.unwrap().text, refs);
    assert_eq!(selected.screen.delivery_plan.title, "Copy References");
    assert_eq!(selected.citation[0].note.as_deref(), Some("p. 12"));
    assert!(
        picker
            .format_preview(&engine, request(selected.revision, "made-up"))
            .is_err()
    );

    let long = "invented ".repeat(65);
    let state = act(&mut picker, &engine, json!({"intent":"use-format","id":"apa"}));
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":state.citation[0].edit_target,"details":{"prefix":long}}),
    );
    let capped = picker
        .format_preview(&engine, request(state.revision, "apa"))
        .unwrap()
        .citation
        .unwrap()
        .text;
    assert_eq!(capped.chars().count(), 512);
    assert!(capped.ends_with('…'));
    assert!(state.screen.preview.unwrap().text.len() > capped.len());
}

#[test]
fn why_format_offers_a_one_time_choice_and_a_guarded_default_without_a_destination() {
    let (dir, engine) = two_books();
    let saved = crate::settings::Owner::open(dir.path().join("settings.json"));
    let original = read_format(&saved, None, None).unwrap();
    let mut picker = session(&engine, "apa");
    picker.set_scope(&engine, original.clone());
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let why = picker
        .why_format(
            &engine,
            PickerWhyFormatRequest {
                revision: state.revision,
            },
        )
        .unwrap();
    assert_eq!(why.options.len(), 2);
    assert!(crate::catalogue::unmarked(&why.reason).contains("suggests APA"));
    let alternative = &why.options[1];
    let once = alternative.use_once.as_ref().unwrap().id.clone();
    assert_ne!(why.options[0].text, alternative.text);
    let active = picker
        .act(&engine, PickerIntent::UseFormat { id: once.clone() })
        .unwrap();
    assert!(active.format_held);
    assert_eq!(active.screen.preview.unwrap().text, alternative.text.clone().unwrap());
    assert_eq!(read_format(&saved, None, None).unwrap(), original);

    let request = serde_json::to_value(alternative.make_default.as_ref().unwrap()).unwrap();
    let scope = change_format(serde_json::from_value(request.clone()).unwrap(), &saved, None, None).unwrap();
    assert_eq!(scope.format, once);
    assert_eq!(scope.from, FormatFrom::Yours);
    assert!(change_format(serde_json::from_value(request).unwrap(), &saved, None, None).is_err());
}

#[test]
fn drag_reads_one_visible_work_or_the_whole_shelf_without_consuming_its_ticket() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "chicago-notes-bibliography");
    let first = act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let vale = first.highlight.unwrap();
    act(&mut picker, &engine, json!({"intent":"add"}));
    let second = act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let fen = second.highlight.unwrap();
    let read = |picker: &PickerSession, revision, item| picker.drag(&engine, PickerDragRequest { revision, item });

    let row = read(&picker, second.revision, Some(fen.clone())).unwrap();
    assert!(row.text.to_lowercase().contains("invented bridges"), "{}", row.text);
    assert!(!row.text.contains("Vale"));
    assert!(row.html.as_deref().is_some_and(|html| html.contains("<i>")));
    assert!(row.rtf.as_deref().is_some_and(|rtf| rtf.contains("\\i")));
    let copy = picker
        .act(
            &engine,
            PickerIntent::RowAction {
                item: fen.clone(),
                action: PickerRowAction::CopyCitation,
            },
        )
        .unwrap();
    assert_eq!(copy.effect, Some(PickerEffect::CopyCitation { content: row }));
    let current = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(
        read(&picker, current.revision, Some(fen.clone())).is_err(),
        "hidden row"
    );
    let shelf = read(&picker, current.revision, None).unwrap();
    let preview = current.screen.preview.unwrap();
    assert!(
        shelf.text.contains("Vale") && shelf.text.contains("Fen"),
        "{}",
        shelf.text
    );
    assert_eq!(shelf.text, preview.text);
    assert_eq!(shelf.html, preview.html);
    assert_eq!(shelf.rtf, preview.rtf);
    assert!(
        engine
            .citations()
            .prepared(SessionId::PICKER, &preview.ticket, &preview.content_hash)
            .is_ok()
    );
    assert!(read(&picker, second.revision, Some(fen)).is_err());
    assert!(read(&picker, second.revision, None).is_err());
    let visible = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let page = visible
        .screen
        .actions
        .iter()
        .find(|action| action.id == PickerActionId::Page)
        .unwrap();
    assert_eq!(page.edit_target.as_ref().map(|target| &target.item), Some(&vale));
    let row = read(&picker, visible.revision, Some(vale)).unwrap();
    assert!(row.text.contains("Vale") && row.text.contains("12"), "{}", row.text);
    assert!(!row.text.contains("Fen"));
}

#[test]
fn a_search_after_citing_a_page_looks_past_that_page() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let at = picker.peek_location(state.revision, &state.highlight.unwrap()).unwrap();
    assert_eq!((at.printed.as_deref(), at.words.as_deref()), (Some("12"), Some("vale")));
}

#[test]
fn only_a_quotation_is_taken_for_one() {
    use ibis_core::search::{MatchField, PassageFit, PassagePlace, Said};
    let quotes = |field, fit, words: usize| {
        let text = "Gulls nest late in the rain.";
        let end = text.match_indices(' ').nth(words - 1).map_or(text.len(), |(at, _)| at);
        is_quotation(&Said {
            field,
            page: None,
            text: text.into(),
            place: PassagePlace {
                fit,
                spread: 0,
                found: std::iter::once(0..end).collect(),
            },
            mentions: Vec::new(),
        })
    };
    use PassageFit::{Apart, Together, Typed};
    assert!(quotes(MatchField::Attachment, Typed, 4));
    // With the author's name typed beside them.
    assert!(quotes(MatchField::Highlight, Together, 5));
    // Three words, words that stand apart, and what the abstract or a note says.
    assert!(!quotes(MatchField::Attachment, Typed, 3));
    assert!(!quotes(MatchField::Attachment, Apart, 5));
    assert!(!quotes(MatchField::Abstract, Typed, 5));
    assert!(!quotes(MatchField::Note, Typed, 5));
}

#[test]
fn a_missing_page_has_a_word_to_press_that_is_never_delivered() {
    let (_dir, engine) = two_books();
    let session = |format: &str| {
        let mut picker = session(&engine, format);
        let choices = PickerChoices {
            always_add_page: true,
            ..PickerChoices::default()
        };
        picker.set_choices(&engine, choices);
        picker
    };
    let mut added = session("apa");
    act(&mut added, &engine, json!({"intent":"type","query":"vale"}));
    let state = act(&mut added, &engine, json!({"intent":"add"}));
    assert!(state.citation[0].added);
    assert!(state.screen.add_page.unwrap().target == state.citation[0].edit_target);

    let mut picker = session("apa");
    let line = |state: &PickerState| {
        let add = state.screen.add_page.as_ref()?;
        let text = |runs: &[citation::DisplayRun]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
        Some(format!("{}{}{}", text(&add.before), add.label, text(&add.after)))
    };
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    assert_eq!(line(&state).as_deref(), Some("(Vale, 2024, add page)"));
    assert_eq!(state.screen.preview.as_ref().unwrap().text, "(Vale, 2024)");
    let target = &state.screen.add_page.as_ref().unwrap().target;
    assert!(*target == state.citation[0].edit_target);

    let paged = act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    assert_eq!(line(&paged), None);
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(line(&added), None);
    // The word belongs to the reference being cited now, whatever pages the others have.
    let both = act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let shown = line(&both).unwrap();
    assert!(shown.contains("(Fen, 2023, add page; Vale, 2024, p. 12)"), "{shown}");
    let target = &both.screen.add_page.as_ref().unwrap().target;
    let marked = both.citation.iter().find(|entry| entry.edit_target == *target);
    assert_eq!(marked.unwrap().row.title, "Invented bridges");

    for (format, expected) in [
        ("pandoc", Some("[@vale2024, add page]")),
        // Its line shows the reference entry, which has no page.
        ("ieee", None),
        ("bibtex", None),
    ] {
        let mut picker = session(format);
        let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
        assert_eq!(line(&state).as_deref(), expected, "{format}");
    }
}

#[test]
fn rendered_peek_uses_the_row_without_editing_the_citation() {
    let (_dir, engine) = library(vec![json!({
        "id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns", "type":"article-journal",
        "author":[{"family":"Vale","given":"Mira"}], "issued":{"date-parts":[[2024]]},
        "abstract":"An <i>invented</i> survey.", "volume":"4", "issue":"2", "DOI":"10.5555/invented"
    })]);
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let item = state.highlight.unwrap();
    assert_eq!(state.screen.peek_target.as_ref().map(|row| &row.id), Some(&item));
    assert_eq!(
        state.screen.shelf,
        Some(PickerShelf::Edit {
            target: state.citation[0].edit_target.clone()
        })
    );
    let request = |revision| PickerPeekRequest {
        item: item.clone(),
        revision,
        include_pdf: None,
    };
    let (send, receive) = std::sync::mpsc::channel();
    picker.wake = Some(std::sync::Arc::new(move || send.send(()).unwrap()));
    let show = |picker: &mut PickerSession, revision| {
        assert!(picker.peek(&engine, request(revision))?.pending);
        receive.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        let (at, shown, result) = picker.take_peek(false).unwrap();
        assert_eq!((at, shown), (revision, item.clone()));
        Ok::<_, EngineError>(result)
    };
    let at = picker.peek_location(state.revision, &item).unwrap();
    assert_eq!((at.printed.as_deref(), at.words), (Some("12"), None));
    let peek = show(&mut picker, state.revision).unwrap();
    assert!(!picker.peek(&engine, request(state.revision)).unwrap().pending);
    use ibis_core::contract::picker::PickerPeekSection::*;
    assert!(matches!(
        peek.menu.as_slice(),
        [Key, Citation, Bibliography, Note, History]
    ));
    assert_eq!(
        peek.publication,
        ["An invented survey.", "4(2)", "DOI 10.5555/invented"]
    );
    assert_eq!(peek.citation.unwrap().text, "(Vale, 2024)");
    assert!(peek.entry.unwrap().text.contains("Imaginary lanterns"));
    let delivery = state.screen.preview.unwrap();
    assert_eq!(delivery.text, "(Vale, 2024, p. 12)");
    assert!(
        engine
            .citations()
            .prepared(SessionId::PICKER, &delivery.ticket, &delivery.content_hash)
            .is_ok()
    );

    let numbered = act(&mut picker, &engine, json!({"intent":"use-format","id":"ieee"}));
    assert!(show(&mut picker, state.revision).is_err());
    let peek = show(&mut picker, numbered.revision).unwrap();
    assert!(peek.citation.is_none());
    assert!(peek.entry.is_some());
    assert!(peek.note.unwrap().contains("document supplies"));

    let sharing = act(&mut picker, &engine, json!({"intent":"use-format","id":"reading-list"}));
    let peek = show(&mut picker, sharing.revision).unwrap();
    assert_eq!(peek.citation.unwrap().text, "(Vale, 2024)");
    assert!(peek.entry.is_some());

    let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert_ne!(commands.highlight.as_ref(), Some(&item));
    assert_eq!(commands.screen.peek_target.as_ref().map(|row| &row.id), Some(&item));
    assert!(commands.screen.shelf.is_none());
    assert!(picker.peek(&engine, request(sharing.revision)).is_err());
    assert!(show(&mut picker, commands.revision).unwrap().entry.is_some());
    let closed = act(&mut picker, &engine, json!({"intent":"close-palette"}));
    assert_eq!(closed.screen.peek_target.as_ref().map(|row| &row.id), Some(&item));
    assert!(picker.peek(&engine, request(commands.revision)).is_err());
}

#[test]
fn redo_repeats_the_last_citation_edit_and_a_new_edit_replaces_it() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let first = act(&mut picker, &engine, json!({"intent":"add"}));
    let item = &first.citation[0].row.id;
    let undone = act(&mut picker, &engine, json!({"intent":"undo"}));
    assert!(undone.can_redo && !undone.can_undo);
    assert!(undone.citation.iter().all(|entry| !entry.added));
    let action = undone
        .screen
        .actions
        .iter()
        .find(|action| action.id == PickerActionId::Redo)
        .unwrap();
    assert!(action.enabled);
    let redone = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert!(redone.can_undo && !redone.can_redo);
    assert_eq!(redone.citation[0].note.as_deref(), Some("p. 12"));
    act(&mut picker, &engine, json!({"intent":"remove","item":item}));
    act(&mut picker, &engine, json!({"intent":"undo"}));
    let removed_again = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert!(removed_again.can_undo && !removed_again.can_redo);
    assert!(matches!(
        removed_again.screen.notice.unwrap().kind,
        PickerNoticeKind::Undo
    ));
    let restored = act(&mut picker, &engine, json!({"intent":"undo"}));
    let edited = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":restored.citation[0].edit_target,
        "details":{"locator":{"term":"page","value":"13"}}}),
    );
    assert!(!edited.can_redo);
    let unchanged = act(&mut picker, &engine, json!({"intent":"redo"}));
    assert_eq!(unchanged.citation[0].note.as_deref(), Some("p. 13"));
}

#[test]
fn a_name_of_many_words_offers_a_few_short_bylines() {
    let name = "a ".repeat(20_000);
    let (_dir, engine) = library(vec![
        json!({"id":"long", "title":"Invented wordy body", "type":"report",
        "author":[{"literal": name}], "issued":{"date-parts":[[2020]]}}),
    ]);
    let found = find(&engine, "wordy", &[], Language::English);
    let row = &found.sections[0].rows[0];
    assert!(row.bylines.len() <= 12, "{} bylines", row.bylines.len());
    let shortened: Vec<_> = row.bylines.iter().filter(|line| line.ends_with('…')).collect();
    assert!(!shortened.is_empty());
    assert!(shortened.iter().all(|line| line.len() <= 200));
}

fn ids(engine: &Engine) -> (ItemRef, ItemRef) {
    let id = |query| {
        find(engine, query, &[], Language::English).sections[0].rows[0]
            .id
            .clone()
    };
    (id("vale"), id("fen"))
}

fn with_recent(engine: &Engine, recent: Vec<ItemRef>) -> PickerSession {
    let mut session = PickerSession::default();
    session.open(engine, ready_library(), scope("apa"), recent, Language::English, None);
    session
}

#[test]
fn a_trailing_semicolon_cites_only_what_was_typed() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = with_recent(&engine, vec![fen.clone()]);
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale;"}));
    assert_eq!(
        state.highlight.as_ref(),
        Some(&fen),
        "the recent list shows after the semicolon"
    );
    let cited: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(cited, std::slice::from_ref(&vale));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let added: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(added, [vale], "Tab adds what was typed, not the recent row beside it");
}

/// An early Return may deliver only a citation the person could expect.
#[test]
fn a_typed_reference_is_decided_only_by_a_best_or_chosen_row() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    let decided = |state: &PickerState| {
        assert_eq!(state.citation.len(), 1, "the highlighted row is cited");
        state.citation_decided
    };
    for (query, expected, case) in [("lanterns", true, "a best match"), ("imaginary", false, "a tie")] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert_eq!(decided(&state), expected, "{case}");
    }

    let state = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
    let second = state.screen.sections[0].rows[1].id.clone();
    let state = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert_eq!(state.highlight.as_ref(), Some(&second));
    assert!(decided(&state), "the person moved the highlight");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary "}));
    assert!(decided(&state), "a chosen row stays chosen while it is listed");
    let first = state.screen.sections[0].rows[0].id.clone();
    let state = act(&mut picker, &engine, json!({"intent":"highlight","item":first}));
    assert!(decided(&state), "the person picked the first row");

    let bridges = state.screen.sections[0]
        .rows
        .iter()
        .find(|row| row.title == "Imaginary bridges");
    let bridges = bridges.unwrap().id.clone();
    act(&mut picker, &engine, json!({"intent":"highlight","item":bridges}));
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterms"}));
    assert_ne!(state.highlight.as_ref(), Some(&bridges), "the chosen row dropped out");
    assert!(state.citation.is_empty(), "the spelling suggestion wasn’t chosen");

    let mut picker = with_recent(&engine, vec![bridges.clone()]);
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(
        state
            .screen
            .sections
            .iter()
            .all(|section| section.kind != PickerSectionKind::Chosen),
        "the citation card holds what is chosen, not a list"
    );
    assert!(state.highlight.is_none());
    assert!(state.citation.iter().all(|entry| entry.added));
    assert!(decided(&state), "an added citation cites no guessed row");
}

/// A Return that beats the search brings the match up. The next one cites it.
#[test]
fn an_early_return_shows_the_match_and_waits_for_the_next() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    let press = |state: &PickerState| json!({"intent":"enter","shown":state.revision,"run_action":true});
    let typed = |query: &str| json!({"intent":"type","query":query});

    let empty = act(&mut picker, &engine, typed(""));
    act(&mut picker, &engine, typed("lanterns"));
    let first = act(&mut picker, &engine, press(&empty));
    assert!(first.deliver.is_none(), "the match was not on screen");
    assert!(first.highlight.is_some() && first.citation_decided && first.screen.preview.is_some());
    let again = act(&mut picker, &engine, press(&empty));
    assert!(
        again.deliver.is_none(),
        "a second press on the same old screen saw no more"
    );
    let second = act(&mut picker, &engine, press(&again));
    assert!(second.deliver.is_some(), "now it was");

    // Another match took the place of the one on screen.
    let bridges = act(&mut picker, &engine, typed("imaginary bridges"));
    let lanterns = act(&mut picker, &engine, typed("lanterns"));
    assert_ne!(bridges.highlight, lanterns.highlight);
    let stale = act(&mut picker, &engine, press(&bridges));
    assert!(stale.deliver.is_none());

    // The last letters changed nothing: a quick writer waits for nothing.
    let part = act(&mut picker, &engine, typed("lantern"));
    let whole = act(&mut picker, &engine, typed("lanterns"));
    assert_eq!(part.highlight, whole.highlight);
    let quick = act(&mut picker, &engine, press(&part));
    assert!(quick.deliver.is_some());

    // Nor does a second work slip in behind the one that was on screen.
    act(&mut picker, &engine, typed("lanterns; imaginary bridges"));
    let half = act(&mut picker, &engine, press(&whole));
    assert_eq!((half.citation.len(), half.deliver.is_none()), (2, true));
    let both = act(&mut picker, &engine, press(&half));
    assert!(both.deliver.is_some());
}

/// Return is decided once, in the engine, for every shell: a citation the
/// engine only guessed is delivered only when it cites the row on screen.
#[test]
fn enter_delivers_only_a_decided_citation_or_the_row_on_screen() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    let best = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(best.deliver.is_none(), "only enter answers with a delivery");
    let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":false}));
    assert!(state.deliver.is_none(), "even a best match is shown first");
    let tie = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
    let shown = tie.highlight.clone().unwrap();
    let rows = tie.screen.references();
    let other = rows.map(|row| row.id.clone()).find(|id| *id != shown).unwrap();
    let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":false}));
    assert!(state.deliver.is_none(), "a guessed row nobody saw stays up to choose");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","seen":other,"run_action":false}),
    );
    assert!(state.deliver.is_none(), "a different row was on screen");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","seen":shown,"run_action":false}),
    );
    assert!(state.deliver.is_some(), "the row on screen delivers");
    let state = act(&mut picker, &engine, click(&tie, &other));
    assert_eq!(state.highlight.as_ref(), Some(&other));
    assert_eq!(state.citation[0].row.id, other);
    assert!(state.deliver.is_some());

    act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":state.citation[0].edit_target,"details":{"locator":{"term":"page","value":"12"}}}),
    );
    let page = |value| json!({"item":other,"locator":{"term":"page","value":value}});
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","page":page("9"),"run_action":false}),
    );
    assert!(state.deliver.is_none(), "the citation no longer carries the Peek page");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","page":page("12"),"run_action":false}),
    );
    assert!(state.deliver.is_some());

    commands(&mut picker, &engine, "settings");
    let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
    assert!(state.deliver.is_none(), "Return runs the highlighted command instead");
    assert!(state.palette.is_none() && state.effect.is_some());
}

#[test]
fn the_selection_becomes_the_search_and_leaves_with_the_picker_when_untouched() {
    let (_dir, engine) = two_books();
    let mut picker = with_recent(&engine, Vec::new());
    let selected = |text: &str| PickerIntent::Selected { text: text.into() };
    let typed = |query: &str| PickerIntent::Type { query: query.into() };
    let reopen = |picker: &mut PickerSession| {
        let resume = picker.take_resume(false);
        picker.open(
            &engine,
            ready_library(),
            scope("pandoc"),
            Vec::new(),
            Language::English,
            resume,
        )
    };

    for passage in ["two\nlines", "   ", &"x".repeat(121)] {
        assert_eq!(picker.act(&engine, selected(passage)).unwrap().query, "");
    }
    let state = picker.act(&engine, selected(" north ")).unwrap();
    assert_eq!((state.query.as_str(), state.query_selected), ("north", true));
    let hidden = picker.act(&engine, PickerIntent::Dismiss).unwrap();
    assert_eq!((hidden.query.as_str(), hidden.kept_seconds), ("", None));
    assert_eq!(reopen(&mut picker).query, "");

    // Typed over, it is the person's: it stays, and the same selection leaves it alone.
    picker.act(&engine, selected("north")).unwrap();
    assert!(!picker.act(&engine, typed("north b")).unwrap().query_selected);
    assert!(
        picker
            .act(&engine, PickerIntent::Dismiss)
            .unwrap()
            .kept_seconds
            .is_some()
    );
    let back = reopen(&mut picker);
    assert_eq!((back.query.as_str(), back.query_selected), ("north b", true));
    assert_eq!(picker.act(&engine, selected("north")).unwrap().query, "north b");
    // A newer selection is what the person wants now.
    assert_eq!(picker.act(&engine, selected("bridges")).unwrap().query, "bridges");
}

#[test]
fn removing_the_highlight_clears_the_choice_kept_for_resume() {
    let (_dir, engine) = two_books();
    let (vale, _) = ids(&engine);
    let mut picker = with_recent(&engine, vec![vale.clone()]);
    let state = act(&mut picker, &engine, json!({"intent":"highlight","item":vale}));
    assert_eq!(state.highlight.as_ref(), Some(&vale));
    assert_eq!(picker.take_resume(true).unwrap().chosen.as_ref(), Some(&vale));

    act(&mut picker, &engine, json!({"intent":"remove","item":vale}));
    let resume = picker.take_resume(true).unwrap();
    assert!(resume.highlight.is_none());
    assert!(resume.chosen.is_none());
}

#[test]
fn after_add_return_and_reference_actions_use_the_shelf_until_down_selects_a_visible_result() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = with_recent(&engine, vec![vale.clone(), fen.clone()]);
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    let shelf = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(shelf.highlight.is_none());
    assert_eq!(shelf.screen.sections[0].rows[0].id, fen);
    assert_eq!(shelf.screen.peek_target.as_ref().unwrap().id, vale);
    assert_eq!(shelf.screen.row_menu_target.as_ref(), Some(&vale));
    for id in [PickerActionId::Peek, PickerActionId::RowMenu] {
        assert!(
            shelf
                .screen
                .actions
                .iter()
                .any(|action| action.id == id && action.enabled)
        );
    }
    assert!(
        picker
            .peek(
                &engine,
                PickerPeekRequest {
                    item: vale.clone(),
                    revision: shelf.revision,
                    include_pdf: None
                }
            )
            .is_ok()
    );
    let enter = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
    assert!(enter.deliver.is_some() && enter.citation_decided);
    assert_eq!(enter.screen.preview.unwrap().text, "(Vale, 2024, p. 12)");
    let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let command = commands
        .screen
        .sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.command == Some(PickerActionId::RowMenu))
        .unwrap();
    let returned = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"clicked":command.id}),
    );
    assert!(matches!(
        returned.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::RowMenu
        })
    ));
    assert_eq!(returned.screen.row_menu_target.as_ref(), Some(&vale));
    assert!(returned.screen.row_menus.iter().any(|menu| {
        menu.items.contains(&vale)
            && menu
                .groups
                .iter()
                .flat_map(|group| &group.commands)
                .any(|command| command.id == PickerRowAction::CopyKey)
    }));
    let copy = picker
        .act(
            &engine,
            PickerIntent::RowAction {
                item: vale.clone(),
                action: PickerRowAction::CopyKey,
            },
        )
        .unwrap();
    assert!(matches!(copy.effect, Some(PickerEffect::Copy { text }) if text == "vale2024"));
    let moved = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    assert_eq!(moved.highlight.as_ref(), Some(&fen));
    assert_eq!(moved.screen.peek_target.as_ref().unwrap().id, fen);
    assert_eq!(moved.screen.row_menu_target.as_ref(), Some(&fen));
    assert_eq!(moved.citation.len(), 2);
    // A delayed poll must not retarget the new revision to the old shelf work.
    let stale = PickerPeekRequest {
        item: vale,
        revision: moved.revision,
        include_pdf: None,
    };
    assert!(picker.peek(&engine, stale).is_err());
}

#[test]
fn adding_from_recents_promotes_the_explicitly_highlighted_reference() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = with_recent(&engine, vec![vale.clone(), fen.clone()]);
    let state = act(&mut picker, &engine, json!({"intent":"highlight","item":vale}));
    assert_eq!(state.highlight.as_ref(), Some(&vale));
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert_eq!(
        added.citation.len(),
        1,
        "Return includes only the added reference before selection"
    );
    let state = act(&mut picker, &engine, json!({"intent":"highlight","item":fen}));
    assert_eq!(state.citation.len(), 2, "Return includes the selected reference");
    assert_eq!(state.screen.tokens[0].item, fen);
    assert!(!state.screen.tokens[0].added);
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let cited: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(cited, [fen, vale]);
}

#[test]
fn editing_one_typed_reference_keeps_the_others() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = session(&engine, "apa");
    let typed = act(&mut picker, &engine, json!({"intent":"type","query":"vale 12; fen"}));
    assert_eq!(typed.citation.len(), 2);
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":typed.citation[0].edit_target,"details":{"locator":{"term":"chapter","value":"3"},
            "prefix":null,"suffix":null,"form":null}}),
    );
    assert_eq!(state.query, "");
    let cited: Vec<_> = state
        .citation
        .iter()
        .map(|entry| (entry.row.id.clone(), entry.added))
        .collect();
    assert_eq!(cited, [(fen, true), (vale, true)]);
    assert_eq!(state.citation[1].note.as_deref(), Some("p. 12"));
}

#[test]
fn an_unmatched_reference_blocks_the_citation() {
    let (_dir, engine) = two_books();
    let (_, fen) = ids(&engine);
    let mut picker = with_recent(&engine, vec![fen]);
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"nobody-invented;"}),
    );
    assert!(state.citation.is_empty(), "the recent row isn’t cited in its place");
    assert!(state.screen.preview.is_none(), "nothing can be delivered");
    assert!(!state.status.is_empty(), "the person is told what to fix");
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(state.citation.is_empty(), "Tab adds nothing either");
}

#[test]
fn a_pasted_list_cites_every_key_in_order() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = session(&engine, "ieee");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"fen2023, vale2024"}),
    );
    let cited: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(cited, [fen.clone(), vale.clone()]);
    // Keys separated only by spaces are a list too, when every word is a key.
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"vale2024 fen2023"}),
    );
    let cited: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(cited, [vale, fen]);
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"vale2024 harbour"}),
    );
    assert!(state.citation.len() < 2, "a word that isn’t a key keeps the search");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"@fen2023 @nobody2020"}),
    );
    assert!(
        state.screen.preview.is_none(),
        "a missing key is never dropped silently"
    );
    assert!(!state.status.is_empty());
}

#[test]
fn partial_pdf_coverage_keeps_the_duplicate_and_ignored_filter_warnings() {
    let fog = |id: &str| json!({"id":id,"type":"article-journal","title":"Study of fog","DOI":"10.5555/fog.1"});
    let (_dir, engine) = library(vec![fog("one"), fog("two")]);
    for (query, warning) in [
        ("10.5555/fog.1", "in this library more than once"),
        ("fog sort:sideways", "sort:sideways"),
    ] {
        let request = serde_json::from_value(json!({"query":query})).unwrap();
        let mut result = engine.command_search(&request, &Cancellation::default()).unwrap();
        assert!(!result.hits.is_empty());
        let coverage = "1 PDF (only partly read)";
        result.hint = Some(coverage.into());
        let hint = search_hint(&mut result, Language::English).unwrap();
        assert!(hint.contains(warning) && hint.ends_with(coverage), "{query}: {hint}");
    }
}

#[test]
fn one_identifier_gives_one_citation_when_a_library_has_the_paper_twice() {
    let fog = |id: &str, given: &str, title: &str| {
        json!({"id":id, "citation-key":id, "type":"article-journal", "title":title,
            "author":[{"family":"Orr","given":given}], "issued":{"date-parts":[[2015]]},
            "DOI":"10.5555/fog.1", "ISBN":"9780306406157"})
    };
    let other = json!({"id":"rook", "citation-key":"rook", "type":"book", "title":"A clock for the tides",
        "author":[{"family":"Rook","given":"Tam"}], "DOI":"10.5555/tides"});
    let (_dir, engine) = library(vec![
        fog("one", "Sam", "A study of fog"),
        fog("two", "S.", "A Study of Fog."),
        other,
    ]);
    let cited =
        |state: &PickerState| -> Vec<_> { state.citation.iter().map(|entry| entry.row.id.key.clone()).collect() };
    for query in [
        "10.5555/fog.1",
        "https://doi.org/10.5555/FOG.1",
        "ISBN 978-0-306-40615-7",
    ] {
        let mut picker = session(&engine, "apa");
        let state = typed(&mut picker, &engine, query);
        assert_eq!(cited(&state), ["record:one"], "{query}");
        assert!(state.citation_decided, "{query}");
        assert_eq!(titles(&state).len(), 2, "both are offered: {query}");
        let said = state.reads_as.as_deref().unwrap_or_default();
        assert!(said.contains("in this library more than once"), "{query}: {said}");
        // The person can take the other copy instead.
        let state = choose(&mut picker, &engine, &state, "A Study of Fog.");
        assert_eq!(cited(&state), ["record:two"], "{query}");
    }
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "10.5555/fog.1 10.5555/tides");
    assert_eq!(cited(&state), ["record:one", "record:rook"]);
    let state = typed(&mut picker, &engine, "10.5555/fog.1; rook");
    assert_eq!(cited(&state), ["record:one", "record:rook"]);
    let state = typed(&mut picker, &engine, "10.5555/tides");
    assert_eq!(cited(&state), ["record:rook"]);
    assert_eq!(state.reads_as, None);
}

#[test]
fn one_identifier_of_two_works_waits_for_a_choice() {
    let part = |id: &str, title: &str, family: &str| {
        json!({"id":id, "citation-key":id, "type":"chapter", "title":title,
            "author":[{"family":family}], "DOI":"10.5555/tides"})
    };
    let (_dir, engine) = library(vec![
        part("low", "Low water", "Vale"),
        part("high", "High water", "Fen"),
    ]);
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "10.5555/tides");
    assert_eq!(state.citation.len(), 1);
    assert!(!state.citation_decided, "neither is taken unseen");
    assert_eq!(state.reads_as, None);
}

#[test]
fn picker_screen_distinguishes_an_empty_library_from_first_run() {
    let (_dir, engine) = library(Vec::new());
    let mut picker = PickerSession::default();
    let state = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        Language::English,
        None,
    );
    let empty = state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::NewLibrary));
    assert!(empty.title.starts_with("No references in"), "an empty library says so");

    let state = picker.open(
        &engine,
        PickerOpening::default(),
        scope("apa"),
        Vec::new(),
        Language::English,
        None,
    );
    let empty = state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::NewLibrary));
    assert!(matches!(empty.primary.unwrap().id, PickerActionId::ChooseLibrary));
    assert!(matches!(state.screen.enter_action, Some(PickerEnterAction::Recovery)));

    let practice = act(
        &mut picker,
        &engine,
        json!({
            "intent":"presentation",
            "presentation": {"zotero_presence":"absent"}
        }),
    );
    let empty = practice.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::PracticeOffer));
    assert!(matches!(empty.primary.unwrap().id, PickerActionId::Practice));
}

#[test]
fn return_in_an_empty_library_follows_the_action_shown() {
    let (_dir, engine) = library(Vec::new());
    let mut picker = session(&engine, "apa");
    let blank = typed(&mut picker, &engine, "");
    let add = press_return(&mut picker, &engine, &blank);
    assert_eq!(
        add.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::AddReference
        })
    );
    assert!(add.deliver.is_none());

    let shown = typed(&mut picker, &engine, "invented");
    assert_eq!(shown.screen.references().count(), 0);
    assert_eq!(shown.count_label.as_deref(), Some("0 results"));
    assert!(shown.screen.peek_target.is_none() && shown.screen.row_menu_target.is_none());
    assert!(shown.citation.is_empty() && !shown.screen.can_add);
    assert!(shown.screen.lookup_line.is_some());
    let asked = press_return(&mut picker, &engine, &shown);
    assert!(asked.deliver.is_none() && asked.effect.is_none());
    assert!(picker.awaiting_lookup_consent());
}

#[test]
fn picker_screen_does_not_offer_paste_without_a_citation() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(
        &mut picker,
        &engine,
        json!({
            "intent":"presentation",
            "presentation": {"target_name":"TextEdit","paste_ready":true}
        }),
    );
    let found = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert_eq!(found.screen.delivery_plan.action, DeliveryAction::Paste);
    // The app's name keeps its own direction in any language's sentence.
    assert_eq!(found.screen.delivery_plan.title, "Paste into \u{2068}TextEdit\u{2069}");
    assert!(found.screen.empty.is_none());

    let missed = act(&mut picker, &engine, json!({"intent":"type","query":"zzznevermatched"}));
    assert_eq!(missed.screen.delivery_plan.action, DeliveryAction::Copy);
    assert_eq!(missed.screen.delivery_plan.title, "Copy Citation");
    assert!(missed.screen.empty.is_none());
    assert_eq!(
        commands_shown(&missed),
        [
            PickerActionId::LookupOnline,
            PickerActionId::AddReference,
            PickerActionId::LeavePlaceholder
        ]
    );
    assert_eq!(
        crate::catalogue::unmarked(missed.screen.lookup_line.as_deref().unwrap()),
        "Sends only “zzznevermatched” to OpenAlex."
    );
    let deliver = missed
        .screen
        .actions
        .iter()
        .find(|a| a.id == PickerActionId::Deliver)
        .unwrap();
    assert!(!deliver.enabled);
    assert_eq!(deliver.refusal.as_ref().unwrap().cause, PickerProblemKind::NoSelection);
}

#[test]
fn the_very_words_a_lookup_sends_show_before_anyone_presses() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let long = "zebras of the northern marsh and the slow return of their invented quiet herds";
    // The words that name a work, at most six.
    let words = "zebras northern marsh return invented quiet";
    let doi = "10.5555/zzz.never.matched";
    let registry = "Crossref and DataCite, OpenAlex, doi.org, api.crossref.org, data.crosscite.org, api.datacite.org";
    let by_title = format!("{registry}, arXiv");
    for (typed, sent, to) in [
        (long.to_owned(), words, "OpenAlex"),
        // A search's own places and tags stay here.
        (format!("{long} #private in:Secret"), words, "OpenAlex"),
        (doi.to_owned(), doi, registry),
        // An identifier goes in its plain form, without the address it was copied as.
        (format!("https://doi.org/{}", doi.to_uppercase()), doi, registry),
        (
            "ISBN 978-0-306-40615-7".to_owned(),
            "9780306406157",
            "Open Library, Crossref and DataCite",
        ),
        (
            "Vale, M., & Okafor, T. (2020). Zebras of the quiet marsh. Journal of Invented Birds, 4, 1-9.".to_owned(),
            "Zebras of the quiet marsh vale 2020",
            &by_title,
        ),
    ] {
        let missed = act(&mut picker, &engine, json!({"intent":"type","query":typed}));
        let row = missed.screen.lookup_line.as_ref();
        let line = catalogue::unmarked(row.or_else(|| missed.screen.empty.as_ref()?.detail.as_ref()).unwrap());
        assert!(line.ends_with(&format!("“{sent}” to {to}.")), "{line}");
        assert!(!line.contains("private") && !line.contains("Secret"));
        if row.is_some() {
            assert_eq!(line, format!("Sends only “{sent}” to {to}."));
        }
    }

    // A very long address says how much more goes than the line holds.
    let address = format!("https://example.org/page?private={}", "a".repeat(400));
    let missed = act(&mut picker, &engine, json!({"intent":"type","query":address}));
    let line = crate::catalogue::unmarked(missed.screen.lookup_line.as_ref().unwrap());
    let more = address.len() - 300;
    assert!(
        line.ends_with(&format!(
            "{}… and {more} more characters” to example.org.",
            &address[280..300]
        )),
        "{line}"
    );

    // When a filter hides the match, the lookup is still offered, so the line stays.
    let hidden = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"lanterns #elsewhere"}),
    );
    let empty = hidden.screen.empty.unwrap();
    assert_eq!(empty.secondary.unwrap().id, PickerActionId::LookupOnline);
    assert_eq!(
        empty.detail.as_deref().map(crate::catalogue::unmarked).unwrap(),
        "1 reference matches without that filter. Looking it up online sends “lanterns” to OpenAlex."
    );

    // An entry is read here: nothing leaves, so nothing is named.
    let entry = "@book{zz, title={Zebras}, author={Vale, Mira}, year={2020}}";
    let missed = act(&mut picker, &engine, json!({"intent":"type","query":entry}));
    let detail = missed.screen.empty.unwrap().detail.unwrap();
    assert!(!detail.contains("Zebras"), "{detail}");

    // While online actions are off, the question names it, and only the question.
    act(&mut picker, &engine, json!({"intent":"type","query":long}));
    let asked = act(
        &mut picker,
        &engine,
        json!({"intent":"online","command":"lookup-online"}),
    );
    let notice = crate::catalogue::unmarked(&asked.screen.notice.unwrap().text);
    assert!(notice.contains(&format!("“{words}”")), "{notice}");
    assert!(asked.screen.lookup_line.is_none());
    assert!(
        !asked
            .screen
            .empty
            .and_then(|card| card.detail)
            .is_some_and(|line| line.contains(words))
    );
}

#[test]
fn no_matches_offers_search_without_a_leading_minus() {
    let (_dir, engine) = library(vec![json!({"id":"birds", "title":"Invented birds", "type":"book",
        "author":[{"family":"Rook"}], "issued":{"date-parts":[[1999]]}})]);
    let mut picker = session(&engine, "apa");
    let missed = act(&mut picker, &engine, json!({"intent":"type","query":"-rook 1999"}));
    let action = missed.screen.empty.unwrap().primary.unwrap();
    assert_eq!(crate::catalogue::unmarked(&action.label), "Search for rook 1999");
    let found = act(
        &mut picker,
        &engine,
        serde_json::to_value(action.intent.unwrap()).unwrap(),
    );
    assert_eq!(found.screen.sections[0].rows[0].title, "Invented birds");
}

#[test]
fn picker_primary_button_follows_return_across_screens() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    // The shells gate accent by enter_action. An empty card's first button
    // or an available command can exist without being the primary button.
    let primary_count = |screen: &PickerScreen| {
        let (delivery, recovery, save) = match screen.enter_action {
            Some(PickerEnterAction::Deliver) => (screen.show_action_row, false, false),
            Some(PickerEnterAction::Recovery) => (
                false,
                screen
                    .empty
                    .as_ref()
                    .and_then(|empty| empty.primary.as_ref())
                    .is_some_and(|action| action.enabled),
                false,
            ),
            Some(PickerEnterAction::ConfirmAddition) => (
                false,
                false,
                screen
                    .addition
                    .as_ref()
                    .and_then(|addition| addition.review.as_ref())
                    .is_some(),
            ),
            Some(PickerEnterAction::RunPalette) | None => (screen.lookup_line.is_some(), false, false),
        };
        usize::from(delivery) + usize::from(recovery) + usize::from(save)
    };

    let none = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    assert!(none.screen.lookup_line.is_some());
    assert!(matches!(none.screen.enter_action, Some(PickerEnterAction::RunPalette)));
    assert_eq!(primary_count(&none.screen), 1);
    let idle = press_return(&mut picker, &engine, &none);
    assert!(idle.deliver.is_none() && idle.effect.is_none());

    let results = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(matches!(results.screen.enter_action, Some(PickerEnterAction::Deliver)));
    assert_eq!(primary_count(&results.screen), 1);
    let delivered = press_return(&mut picker, &engine, &results);
    assert!(delivered.deliver.is_some() && delivered.effect.is_none());

    let palette = commands(&mut picker, &engine, "settings");
    assert!(matches!(
        palette.screen.enter_action,
        Some(PickerEnterAction::RunPalette)
    ));
    assert!(!palette.screen.show_action_row);
    assert_eq!(primary_count(&palette.screen), 0);
    let command = press_return(&mut picker, &engine, &palette);
    assert!(command.deliver.is_none() && command.effect.is_some());

    let blocked = picker.open(
        &engine,
        PickerOpening::default(),
        scope("apa"),
        Vec::new(),
        Language::English,
        None,
    );
    assert!(matches!(blocked.screen.enter_action, Some(PickerEnterAction::Recovery)));
    assert!(!blocked.screen.show_action_row);
    assert_eq!(primary_count(&blocked.screen), 1);
    let action = blocked.screen.empty.as_ref().unwrap().primary.as_ref().unwrap().id;
    let recovered = press_return(&mut picker, &engine, &blocked);
    assert!(recovered.deliver.is_none());
    assert_eq!(recovered.effect, Some(PickerEffect::Run { action }));
}

#[test]
fn a_word_sample_keeps_the_highlight_page_of_the_chosen_paper() {
    let home = crate::test_support::scratch().unwrap();
    let engine = crate::service::sources::tests::invented_profiles(home.path(), 0)().unwrap();
    let db = rusqlite::Connection::open(home.path().join("library/zotero.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE itemAnnotations(itemID INTEGER PRIMARY KEY,parentItemID INT,type INT,text TEXT,
            comment TEXT,pageLabel TEXT,sortIndex TEXT,position TEXT);
         INSERT INTO items VALUES(20,1,'PDFILE01',1,4,'2020-01-01','2020-01-01'),
            (30,1,'MARK0001',1,5,'2020-01-01','2020-01-01');
         INSERT INTO itemAttachments VALUES(20,10,0,'application/pdf','storage:invented.pdf',NULL);
         INSERT INTO itemAnnotations VALUES(30,20,1,'Lanterns shine here.', '', '42', '1', '{\"pageIndex\":41}');",
    )
    .unwrap();
    drop(db);
    let open = json!({"action":"open-zotero","profile":"Invented library"});
    engine
        .dispatch(crate::Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    // Finish indexing before the passage and word workers start.
    let (send, ready) = std::sync::mpsc::channel();
    let wake = Arc::new(move || {
        let _ = send.send(());
    });
    while engine.words_unread(Some(wake.clone())).is_some() {
        ready.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    }
    let mut picker = session(&engine, "pandoc");
    let (send, woken) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = send.send(());
    }));
    let words = "lanterns zzqxv kqqwc";
    typed(&mut picker, &engine, words);
    // The picker lets the passage worker claim a row before word samples.
    picker.start_passages(&engine, picker.passage_deadline().unwrap());
    let shown = wait_for_passages(&mut picker, &engine, &woken);
    assert_eq!(shown.screen.sections[0].word.as_deref(), Some("lanterns"));
    let row = &shown.screen.sections[0].rows[0];
    assert!(row.sentence.is_some());
    let moved = act(&mut picker, &engine, json!({"intent":"highlight","item":row.id}));
    assert_eq!(moved.citation[0].details.locator.as_ref().unwrap().value, "42");
    assert!(press_return(&mut picker, &engine, &moved).deliver.is_some());
    let query = format!("{words}, p. 23");
    let page = typed(&mut picker, &engine, &query);
    assert_eq!(page.highlight.as_ref(), Some(&row.id));
    assert_eq!(page.citation[0].details.locator.as_ref().unwrap().value, "23");
    if let Some(due) = picker.passage_deadline() {
        picker.start_passages(&engine, due);
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    assert!(picker.sample_pending());
    while picker.sample_pending() {
        woken
            .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
        assert!(
            picker.search_late(&engine).is_none(),
            "the same sample leaves the page on screen"
        );
    }
    let cleared = typed(&mut picker, &engine, words);
    assert_eq!(cleared.citation[0].details.locator.as_ref().unwrap().value, "42");
    // Return can beat both the page redraw and the next sample.
    typed(&mut picker, &engine, &query);
    let sent = press_return(&mut picker, &engine, &cleared);
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, row.id);
    assert_eq!(sent.citation[0].details.locator.as_ref().unwrap().value, "23");
}

#[test]
fn a_chosen_paper_keeps_a_place_when_another_word_finds_papers() {
    let book = |i: i32, title: &str| json!({"id":format!("book{i}"), "type":"book", "title":title, "issued":{"date-parts":[[2000 + i]]}});
    let mut books: Vec<_> = (0..4).map(|i| book(i, &format!("Marsh lanterns {i}"))).collect();
    let (dir, engine) = library(books.clone());
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"sort","sort":"year"}));
    let (send, woken) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = send.send(());
    }));
    let sample = |picker: &mut PickerSession| {
        woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        picker.search_late(&engine).unwrap()
    };
    typed(&mut picker, &engine, "lanterns zephyrs");
    let shown = sample(&mut picker);
    let fourth = &shown.screen.sections[0].rows[3];
    choose(&mut picker, &engine, &shown, &fourth.title);

    books.push(book(4, "Zephyrs"));
    books.extend((5..10).map(|i| book(i, "Lanterns")));
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let page = typed(&mut picker, &engine, "lanterns zephyrs, p. 23");
    assert_eq!(page.highlight.as_ref(), Some(&fourth.id));
    let late = sample(&mut picker);
    let groups = &late.screen.sections;
    assert_eq!(groups[0].rows.len(), 2);
    assert!(groups[0].rows.iter().any(|row| row.id == fourth.id));
    assert_eq!(groups[1].word.as_deref(), Some("zephyrs"));
    assert_eq!(late.highlight.as_ref(), Some(&fourth.id));
    let sent = press_return(&mut picker, &engine, &page);
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, fourth.id);
    assert_eq!(sent.citation[0].details.locator.as_ref().unwrap().value, "23");

    // The same record still exists, but no longer matches either word.
    books[0]["title"] = json!("Tide Tables");
    std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    typed(&mut picker, &engine, "lanterns zephyrs, p. 24");
    let late = sample(&mut picker);
    assert!(late.screen.references().all(|row| row.id != fourth.id));
    assert!(late.citation.is_empty());
}

#[test]
fn word_samples_are_bounded_and_never_hold_typing() {
    let (_dir, engine) = two_books();
    let long = find(
        &engine,
        "zzqxv xqqwa jqqwb kqqwc lanterns bridges",
        &[],
        Language::English,
    );
    assert!(long.sections.iter().all(|section| section.word.is_none()));
    let mut picker = session(&engine, "apa");
    let (wake, woken) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = wake.send(());
    }));
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns zzqxv"}));
    assert!(shown.screen.sections.iter().all(|section| section.word.is_none()));
    woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let sample = picker.search_late(&engine).unwrap();
    assert_eq!(sample.screen.sections[0].word.as_deref(), Some("lanterns"));
    assert_eq!(sample.highlight, shown.highlight);
    act(&mut picker, &engine, json!({"intent":"type","query":"bridges zzqxv"}));
    woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let exact = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(picker.search_late(&engine).is_none());
    assert!(press_return(&mut picker, &engine, &exact).deliver.is_some());
}

#[test]
fn only_the_first_two_words_with_papers_get_a_sample() {
    let books = (0..7)
        .map(|i| {
            let title = match i {
                0..=4 => "Hérons",
                5 => "Bridges",
                _ => "Harbours",
            };
            json!({"id":format!("book{i}"), "type":"book", "title":format!("{title} {i}")})
        })
        .collect();
    let (_dir, engine) = library(books);
    let mut picker = session(&engine, "apa");
    let mut type_words = |query: &str| act(&mut picker, &engine, json!({"intent":"type","query":query}));
    for (query, sizes) in [
        ("zzqxv herons bridges harbours", [2, 1]),
        ("bridges herons harbours", [1, 2]),
    ] {
        let state = type_words(query);
        let [first, second, online] = state.screen.sections.as_slice() else {
            panic!("{query}")
        };
        assert_eq!([first.rows.len(), second.rows.len()], sizes);
        assert_eq!(state.highlight.as_ref(), Some(&online.rows[0].id));
        assert_eq!(online.rows[0].command, Some(PickerActionId::LookupOnline));
        assert_eq!(
            catalogue::unmarked(&online.rows[0].title),
            format!("Look online for “{query}”")
        );
        assert!(!online.heading && online.rows.len() == 2 && state.citation.is_empty());
        assert_eq!(online.rows[1].command, Some(PickerActionId::LeavePlaceholder));
        assert_eq!(
            catalogue::unmarked(state.screen.lookup_line.as_ref().unwrap()),
            format!("Sends only “{query}” to OpenAlex.")
        );
    }
    let state = type_words("zzqxv herons herons zzzzz");
    let [only, _] = state.screen.sections.as_slice() else {
        panic!()
    };
    assert_eq!(only.rows.len(), 4);
    for row in &only.rows {
        let title = row.marks.iter().find(|mark| mark.line == row.title).unwrap();
        assert_eq!(title.ranges, [PickerRange { start: 0, end: 6 }]);
    }
    assert_eq!(catalogue::unmarked(only.title.as_ref().unwrap()), "Only herons");
    assert_eq!(catalogue::unmarked(only.more.as_ref().unwrap()), "See all 5");
    let all = type_words(only.word.as_ref().unwrap());
    assert_eq!(all.screen.sections[0].rows.len(), 5);
    assert!(all.screen.lookup_line.is_none());
    let single = type_words("bridges zzqxv");
    assert_eq!(
        catalogue::unmarked(single.screen.sections[0].more.as_ref().unwrap()),
        "1 paper"
    );
}

#[test]
fn a_paper_with_two_of_three_clues_leads_and_names_the_wrong_one() {
    let (_dir, engine) = library(vec![
        json!({"id":"both", "type":"book", "title":"Lanterns and bridges", "issued":{"date-parts":[[2011]]}}),
        json!({"id":"one", "type":"book", "title":"Lanterns", "issued":{"date-parts":[[2024]]}}),
        json!({"id":"two", "type":"book", "title":"More lanterns", "issued":{"date-parts":[[2025]]}}),
    ]);
    for query in [
        "lanterns bridges zzqxv",
        "zzqxv lanterns bridges",
        "lanterns zzqxv bridges, p. 23",
    ] {
        let result = find(&engine, query, &[], Language::English);
        let [section] = result.sections.as_slice() else {
            panic!("{query}")
        };
        assert!(result.near && section.word.is_none(), "{query}");
        let row = &section.rows[0];
        assert_eq!(row.title, "Lanterns and bridges", "{query}");
        let reasons: Vec<_> = row
            .match_reasons
            .iter()
            .map(|reason| catalogue::unmarked(reason))
            .collect();
        assert_eq!(reasons, ["Missing “zzqxv”", "Matches “lanterns”, “bridges”"], "{query}");
        // The wrong clue is the part a row of any size shows.
        let warning = row.line_parts.iter().find(|part| part.priority == 3).unwrap();
        assert_eq!(warning.text, row.match_reasons[0]);
    }
    // The year is the wrong clue. Papers with fewer clues follow, however new.
    let sorted = SearchPresentation {
        sort: PickerSort::Year,
        ..SearchPresentation::default()
    };
    let result = search(
        &engine,
        "lanterns bridges 2019",
        &[],
        Language::English,
        sorted,
        &Cancellation::default(),
    )
    .unwrap();
    let titles: Vec<_> = result.sections[0].rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Lanterns and bridges", "More lanterns", "Lanterns"]);
    let last = &result.sections[0].rows[2].match_reasons;
    assert_eq!(catalogue::unmarked(&last[0]), "Missing “bridges”, “2019”");
    // One right word alone still groups the papers by word.
    let single = find(&engine, "lanterns zzqxv", &[], Language::English);
    assert_eq!(single.sections[0].word.as_deref(), Some("lanterns"));
}

#[test]
fn a_nearly_right_search_waits_for_a_choice_among_a_few_papers() {
    let books = (0..7)
        .map(|i| json!({"id":format!("book{i}"), "type":"book", "title":format!("Lanterns and bridges {i}")}))
        .collect();
    let (_dir, engine) = library(books);
    let mut picker = session(&engine, "apa");
    let shown = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"lanterns bridges zzqxv"}),
    );
    assert_eq!(shown.screen.sections[0].rows.len(), 4);
    assert!(shown.screen.lookup_line.is_some() && shown.citation.is_empty());
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":shown.revision}),
    );
    assert_eq!(moved.highlight.as_ref(), Some(&shown.screen.sections[0].rows[3].id));
    assert!(press_return(&mut picker, &engine, &moved).deliver.is_some());
}

#[test]
fn an_exact_match_leads_even_when_newer_spellings_fill_a_page() {
    let books = (0..60)
        .map(|id| {
            let (name, year) = if id == 0 { ("Smith", 2020) } else { ("Smyth", 2025) };
            json!({"id":format!("book{id}"), "type":"book", "title":format!("Lanterns {id}"),
                "author":[{"family":name}], "issued":{"date-parts":[[year]]}})
        })
        .collect();
    let (_dir, engine) = library(books);
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"sort","sort":"year"}));
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"smith "}));
    let rows = &shown.screen.sections[0].rows;
    assert_eq!(rows[0].title, "Lanterns 0");
    assert_eq!(shown.highlight.as_ref(), Some(&rows[0].id));
    let sent = press_return(&mut picker, &engine, &shown);
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, rows[0].id);
    act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":shown.revision}),
    );
    let sent = press_return(&mut picker, &engine, &shown);
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, rows[1].id);
}

#[test]
fn a_refresh_cannot_exchange_a_lookup_and_a_citation() {
    let (_dir, empty) = library(vec![json!({"id":"other","type":"book","title":"Rivers"})]);
    let (_books, full) = two_books();
    for (before, after) in [(&empty, &full), (&full, &empty)] {
        let mut picker = session(before, "apa");
        let shown = act(&mut picker, before, json!({"intent":"type","query":"lanterns"}));
        let refreshed = picker.refresh(after);
        assert_ne!(
            shown.screen.lookup_line.is_some(),
            refreshed.screen.lookup_line.is_some()
        );
        let result = press_return(&mut picker, after, &shown);
        assert!(result.deliver.is_none() && !picker.awaiting_lookup_consent());
        let result = press_return(&mut picker, after, &refreshed);
        assert_eq!(result.deliver.is_some(), refreshed.screen.lookup_line.is_none());
        assert_eq!(picker.awaiting_lookup_consent(), refreshed.screen.lookup_line.is_some());
    }
}

#[test]
fn moving_back_to_look_online_forgets_the_paper_on_refresh() {
    let book = |id: &str, name: &str| json!({"id":id,"type":"book","title":id,"author":[{"family":name}]});
    let smyth = book("Lanterns", "Smyth");
    let (dir, engine) = library(vec![smyth.clone()]);
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "smith ");
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":shown.revision}),
    );
    assert_eq!(moved.citation[0].row.title, "Lanterns");
    let back = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":moved.revision}),
    );
    assert!(back.screen.lookup_line.is_some());
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, json!([smyth, book("Bridges", "Smith")]).to_string()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let refreshed = picker.refresh(&engine);
    assert!(
        refreshed
            .screen
            .references()
            .any(|row| row.id == moved.citation[0].row.id)
    );
    assert_eq!(selected(&refreshed), "Bridges");
    assert!(press_return(&mut picker, &engine, &back).deliver.is_none());
}

#[test]
fn near_and_spelling_rows_wait_for_a_choice() {
    let (_dir, engine) = two_books();
    for query in ["lanterns zzqxv", "lanterms"] {
        let mut picker = session(&engine, "apa");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let paper = &shown.screen.sections[0].rows[0];
        if query == "lanterms" {
            assert_eq!(paper.match_reasons, ["Spelling match"]);
        }
        assert!(shown.screen.preview.is_none() && shown.screen.lookup_line.is_some());
        assert!(shown.screen.peek_target.is_none());
        let moved = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":-1,"shown":shown.revision}),
        );
        assert_eq!(moved.highlight.as_ref(), Some(&paper.id));
        assert_eq!(moved.screen.peek_target.as_ref().map(|row| &row.id), Some(&paper.id));
        assert_eq!(moved.screen.preview.as_ref().unwrap().text, "(Vale, 2024)");
        assert!(moved.screen.lookup_line.is_none());
        assert!(matches!(moved.screen.enter_action, Some(PickerEnterAction::Deliver)));
        // The arrow can be ahead of the screen when Return follows.
        assert!(press_return(&mut picker, &engine, &shown).deliver.is_some());
        assert!(press_return(&mut picker, &engine, &moved).deliver.is_some());
        let back = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":1,"shown":moved.revision}),
        );
        assert!(back.screen.lookup_line.is_some() && back.citation.is_empty());
        assert!(back.screen.peek_target.is_none());
        assert!(press_return(&mut picker, &engine, &back).deliver.is_none());
        assert!(picker.awaiting_lookup_consent());
    }
}

#[test]
fn a_pane_without_lookups_never_marks_a_near_paper() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"word_pane":true}}),
    );
    let near = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns zzqxv"}));
    assert!(near.highlight.is_none() && near.screen.lookup_line.is_none());
    assert!(commands_shown(&near).is_empty());
    assert!(press_return(&mut picker, &engine, &near).deliver.is_none());
}

#[test]
fn only_return_on_the_visible_placeholder_leaves_a_mark() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"target_name":"Word","paste_ready":true}}),
    );
    let search = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    let add = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":search.revision}),
    );
    let mark = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":add.revision}),
    );
    let row = mark
        .screen
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|row| Some(&row.id) == mark.highlight.as_ref())
        .unwrap();
    assert_eq!(row.command, Some(PickerActionId::LeavePlaceholder));
    assert_eq!(catalogue::unmarked(&row.title), "Paste Placeholder [cite: zzqxv]");
    assert!(mark.reads_as.as_deref().unwrap().contains("Find Placeholders"));
    assert!(mark.screen.lookup_line.is_none());
    assert!(press_return(&mut picker, &engine, &search).deliver.is_none());
    let sent = press_return(&mut picker, &engine, &mark);
    let order = sent.deliver.unwrap();
    assert!(order.intent.promised_paste());
    assert_eq!(order.content_hash, Fingerprint::of_bytes(b"[cite: zzqxv]").as_str());
    assert!(!picker.awaiting_lookup_consent());
    assert!(press_return(&mut picker, &engine, &mark).deliver.is_none());
}

#[test]
fn cancelling_a_placeholder_keeps_the_search_and_a_draft_never_becomes_a_mark() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    for query in ["", "Vale; Fen", "Vale [42]", "Vale\nFen", "Vale #private"] {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
        assert!(
            !commands_shown(&commands).contains(&PickerActionId::LeavePlaceholder),
            "{query}"
        );
        act(&mut picker, &engine, json!({"intent":"close-palette"}));
    }
    let found = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert!(commands_shown(&commands).contains(&PickerActionId::LeavePlaceholder));
    let closed = act(&mut picker, &engine, json!({"intent":"close-palette"}));
    assert!(closed.deliver.is_none());
    assert_eq!(closed.query, found.query);
    assert_eq!(closed.highlight, found.highlight);
    act(&mut picker, &engine, json!({"intent":"add"}));
    act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    let commands = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert!(!commands_shown(&commands).contains(&PickerActionId::LeavePlaceholder));
    let closed = act(&mut picker, &engine, json!({"intent":"close-palette"}));
    assert_eq!(closed.screen.preview.unwrap().text, "(Vale, 2024)");
}

#[test]
fn moving_to_add_reference_opens_it_without_a_lookup() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    let add = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":state.revision}),
    );
    assert!(add.screen.lookup_line.is_none());
    let result = press_return(&mut picker, &engine, &add);
    assert_eq!(
        result.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::AddReference
        })
    );
    assert!(result.query.is_empty() && result.deliver.is_none() && !picker.awaiting_lookup_consent());
}

#[test]
fn return_looks_up_only_the_shown_empty_query_once() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    let enter = json!({"intent":"enter","run_action":true,"shown":state.revision});
    let first = act(&mut picker, &engine, enter.clone());
    assert!(first.deliver.is_none());
    assert!(picker.awaiting_lookup_consent());
    assert!(first.screen.enter_action.is_none());
    let second = act(&mut picker, &engine, enter);
    assert!(second.effect.is_none() && second.deliver.is_none());
}

#[test]
fn a_queued_return_cannot_cite_the_lookup_result_before_it_is_shown() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    // Legal references use the same lookup locally, without a network or consent prompt.
    let shown = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"Reed v. Marsh, 410 U.S. 113 (1973)"}),
    );
    let enter = json!({"intent":"enter","run_action":true,"shown":shown.revision});
    let result = act(&mut picker, &engine, enter.clone());
    assert!(
        result.highlight.is_some() && result.deliver.is_none(),
        "{}",
        json!(result.screen.empty)
    );
    let queued = act(&mut picker, &engine, enter);
    assert!(queued.deliver.is_none() && queued.effect.is_none());
    assert!(queued.highlight == result.highlight);
}

#[test]
fn return_delivers_the_chosen_citation_when_the_next_search_has_no_matches() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
    let empty = state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::NoMatches));
    assert_eq!(empty.primary.unwrap().id, PickerActionId::LookupOnline);
    assert!(matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver)));

    let entered = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
    assert!(entered.deliver.is_some() && entered.effect.is_none());
    assert_eq!(entered.screen.preview.unwrap().text, "(Vale, 2024)");
}

#[test]
fn text_size_actions_follow_the_saved_size() {
    use PickerActionId::{LargerText, ResetTextSize, SmallerText};
    use ibis_core::contract::settings::TextSize;
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let enabled = |state: &PickerState, id| {
        state
            .screen
            .actions
            .iter()
            .find(|action| action.id == id)
            .unwrap()
            .enabled
    };
    for (size, larger, smaller, reset) in [
        (TextSize::Smaller, true, false, true),
        (TextSize::Default, true, true, false),
        (TextSize::Larger, false, true, true),
    ] {
        picker.set_choices(
            &engine,
            PickerChoices {
                text_size: size,
                ..PickerChoices::default()
            },
        );
        let state = act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
        assert_eq!(
            [
                enabled(&state, LargerText),
                enabled(&state, SmallerText),
                enabled(&state, ResetTextSize)
            ],
            [larger, smaller, reset],
            "{size:?}"
        );
    }
}

#[test]
fn every_action_carries_this_systems_keys_and_a_custom_key_comes_first() {
    use PickerActionId::{Actions, Peek, ResetTextSize};
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let keys = |state: &PickerState, id| {
        let action = state.screen.actions.iter().find(|action| action.id == id).unwrap();
        crate::keys::written(&action.keys)
    };
    let defaults = |id| -> Vec<String> {
        crate::keys::defaults(id, crate::SYSTEM)
            .iter()
            .map(|key| (*key).to_owned())
            .collect()
    };
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    for id in [Peek, Actions, ResetTextSize] {
        assert_eq!(keys(&state, id), defaults(id), "{id:?}");
    }
    if cfg!(windows) {
        assert_eq!(keys(&state, PickerActionId::Copy), ["Control+c"]);
    }
    let custom = std::collections::BTreeMap::from([(Peek.into(), "F8".to_owned())]);
    picker.set_choices(
        &engine,
        PickerChoices {
            keys: crate::keys::picker_keys(crate::SYSTEM, None, &custom),
            ..PickerChoices::default()
        },
    );
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
    let peek = keys(&state, Peek);
    assert_eq!(peek[0], "F8");
    assert_eq!(peek[1..], defaults(Peek)[1..]);
}

#[test]
fn the_footer_takes_the_keyboard_only_while_it_is_shown() {
    let focus_footer = |state: &PickerState| {
        let action = state
            .screen
            .actions
            .iter()
            .find(|action| action.id == PickerActionId::FocusFooter)
            .unwrap();
        assert_eq!(action.label, "Focus Picker Footer");
        assert_eq!(crate::keys::written(&action.keys), ["Shift+Tab"]);
        action.enabled
    };
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    assert!(focus_footer(&act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"zzznevermatched"})
    )));

    let none = picker.open(
        &engine,
        PickerOpening::default(),
        scope("apa"),
        Vec::new(),
        Language::English,
        None,
    );
    assert!(!focus_footer(&none));
    let (_practice, practice) =
        PickerSession::open_practice(&engine, Language::English, None, PickerChoices::default());
    assert!(!focus_footer(&practice));
}

#[test]
fn picker_open_names_the_library_and_offers_its_fix() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("references.bib");
    let source = settings::LibrarySetting::Bibtex(path.clone());
    let engine = Engine::new().unwrap();
    let open = |source, error| {
        open_result(
            &dir.path().join("settings.json"),
            Destination::App { app: None, site: None },
            source,
            LibraryRead::Read(error),
            Language::English,
            |scope, opening| {
                PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
            },
        )
    };
    let local = open(None, None);
    // With nothing chosen there is nothing to search.
    assert!(local.state.screen.search_prompt.is_none());
    assert!(matches!(
        local.state.screen.empty.unwrap().kind,
        PickerEmptyKind::NewLibrary
    ));

    let error = Some(ErrorCode::BadInput.into());
    let unreadable = open(Some(&source), error);
    assert!(unreadable.state.screen.search_prompt.is_none());
    let empty = unreadable.state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::Unreadable));
    // The library by its name, never its file extension.
    assert_eq!(crate::catalogue::unmarked(&empty.title), "Can’t read references");
    assert_eq!(
        empty.detail.as_deref().map(crate::catalogue::unmarked).as_deref(),
        Some("The library file doesn’t contain valid reference data.")
    );
    assert!(matches!(empty.primary.unwrap().id, PickerActionId::ChooseLibrary));
    assert!(empty.secondary.is_none());
    assert!(unreadable.state.screen.notice.is_none() && !unreadable.state.screen.show_action_row);
    assert!(matches!(
        unreadable.state.screen.enter_action,
        Some(PickerEnterAction::Recovery)
    ));
    assert_eq!(unreadable.status[0].cause, PickerProblemKind::LibraryUnreadable);
    assert_eq!(unreadable.status[0].subject.as_deref(), Some("references"));

    let error = EngineError {
        reason: Some(ErrorReason::MissingFile),
        ..EngineError::new(ErrorCode::NotFound)
    };
    let missing = open(Some(&source), Some(error));
    assert!(missing.state.screen.search_prompt.is_none());
    let empty = missing.state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::Missing));
    assert!(matches!(empty.primary.unwrap().id, PickerActionId::LocateLibrary));
    let replace = empty.secondary.unwrap();
    assert_eq!(replace.id, PickerActionId::ChooseLibrary);
    assert_eq!(replace.label, "Replace Library…");

    let zotero = settings::LibrarySetting::Zotero(ibis_core::zotero::Library::User.into());
    let sharing_off = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroSharingOff);
    let opened = open(Some(&zotero), Some(sharing_off));
    assert!(opened.status[0].fix == Some(PickerFix::OpenZotero));
    let empty = opened.state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::Unreadable));
    let primary = empty.primary.as_ref().unwrap();
    assert!(matches!(primary.id, PickerActionId::OpenSource) && primary.enabled);
    assert_eq!(primary.label, "Open Zotero");
    assert_eq!(
        empty.detail.as_deref(),
        Some(
            "In Zotero, open Settings › Advanced and turn on “Allow other applications on this computer to \
             communicate with Zotero”. Ibis tries again each time it opens."
        )
    );
    let closed = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroNeedsOpening);
    let closed = open(Some(&zotero), Some(closed));
    assert!(closed.status[0].fix == Some(PickerFix::OpenZotero));
    let empty = closed.state.screen.empty.unwrap();
    assert_eq!(empty.primary.unwrap().label, "Open Zotero");
    assert!(empty.detail.unwrap().contains("can’t be read while it is closed"));
}

#[test]
fn an_older_zotero_gives_one_localized_update_message_on_open_and_refresh() {
    use ibis_sources::zotero_local::api::{Response, Transport, TransportError};
    use ibis_sources::zotero_source::ZoteroSource;

    struct OldZotero;
    impl Transport for OldZotero {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            assert!(path.ends_with("format=versions"));
            Ok(Response {
                status: 200,
                headers: vec![("X-Zotero-Version".into(), "9.0".into())],
                body: Vec::new(),
            })
        }
    }

    let Err(failure) = ZoteroSource::default().refresh(&mut OldZotero, false, &|| false) else {
        panic!("an older server cannot supply a library")
    };
    let reason = failure.reason().unwrap();
    assert_eq!(reason, ErrorReason::ZoteroUpdateNeeded);
    let error = EngineError::because(ErrorCode::SourceUnavailable, reason);
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new().unwrap();
    let source = settings::LibrarySetting::Zotero(ibis_core::zotero::Library::User.into());
    for language in Language::ALL {
        let opened = open_result(
            &dir.path().join("settings.json"),
            Destination::App { app: None, site: None },
            Some(&source),
            LibraryRead::Read(Some(error)),
            language,
            |scope, opening| PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), language, None),
        );
        let [problem] = opened.status.as_slice() else {
            panic!("one update message")
        };
        let empty = opened.state.screen.empty.unwrap();
        assert_eq!(empty.title, problem.text);
        assert!(empty.detail.is_none());
        let health = health::SourceHealth {
            status: health::HealthStatus::Findings,
            findings: ["personal", "group"]
                .map(|id| health::SourceFinding::RefreshFailed {
                    library: ibis_core::contract::LibraryId::new(id).unwrap(),
                    error: error.code,
                    reason: error.reason,
                    info: error.recovery_info(),
                    last_successful_read_ms: 1,
                })
                .into(),
        };
        let notices = source_status(health, language);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].text, problem.text);
        assert_eq!(
            problem.text == "Update to Zotero 10 to use your library in Ibis.",
            language == Language::English
        );
    }
}

#[test]
fn a_failed_refresh_names_what_went_away() {
    // A file gone since it was read asks to be found; its references can still be cited.
    let gone = refresh_failed(Language::English, Some(ErrorReason::MissingFile));
    assert!(gone.cause == PickerProblemKind::LibraryMissing);
    assert!(gone.fix == Some(PickerFix::LocateLibrary));
    assert!(gone.text.contains("moved or was deleted"));
    // Zotero closed keeps the last read and says so by name.
    let closed = refresh_failed(Language::English, Some(ErrorReason::ZoteroNeedsOpening));
    assert!(closed.cause == PickerProblemKind::LibraryRefreshFailed);
    assert!(closed.fix == Some(PickerFix::OpenZotero));
    assert!(closed.text.starts_with("Zotero closed"));
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    picker.set_refresh_problem(Some(closed));
    let kept = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let notice = kept.screen.notice.unwrap();
    assert_eq!(notice.action_label.as_deref(), Some("Open Zotero"));
    assert!(notice.remaining_ms.is_some());
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(added.screen.preview.is_some());
    let other = refresh_failed(Language::English, None);
    assert_eq!(
        other.text,
        "The library couldn’t be refreshed; keeping the last loaded references."
    );
}

#[test]
#[cfg(target_os = "macos")]
fn a_library_macos_keeps_out_opens_its_privacy_setting() {
    let dir = tempfile::tempdir().unwrap();
    let source = settings::LibrarySetting::Bibtex(dir.path().join("references.bib"));
    let engine = Engine::new().unwrap();
    let denied = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FilePermission);
    let opened = open_result(
        &dir.path().join("settings.json"),
        Destination::App { app: None, site: None },
        Some(&source),
        LibraryRead::Read(Some(denied)),
        Language::English,
        |scope, opening| {
            PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
        },
    );
    assert!(opened.status[0].fix == Some(PickerFix::AllowFileAccess));
    let empty = opened.state.screen.empty.unwrap();
    let primary = empty.primary.unwrap();
    assert!(matches!(primary.id, PickerActionId::AllowFileAccess) && primary.enabled);
    assert!(matches!(empty.secondary.unwrap().id, PickerActionId::Reload));
}

#[test]
fn a_library_too_large_to_read_says_how_to_make_it_readable() {
    let dir = tempfile::tempdir().unwrap();
    let source = settings::LibrarySetting::Bibtex(dir.path().join("references.bib"));
    let engine = Engine::new().unwrap();
    let opened = open_result(
        &dir.path().join("settings.json"),
        Destination::App { app: None, site: None },
        Some(&source),
        LibraryRead::Read(Some(ErrorCode::ResourceLimit.into())),
        Language::English,
        |scope, opening| {
            PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
        },
    );
    let detail = opened.state.screen.empty.unwrap().detail.unwrap();
    assert!(
        detail.contains("split it into smaller files, or keep the library in Zotero"),
        "{detail}"
    );
}

#[test]
fn unreadable_settings_say_so_before_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, "{ not settings").unwrap();
    let engine = Engine::new().unwrap();
    let opened = open_result(
        &path,
        Destination::App { app: None, site: None },
        None,
        LibraryRead::Read(None),
        Language::English,
        |scope, opening| {
            PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
        },
    );
    assert_eq!(opened.status[0].cause, PickerProblemKind::SettingsUnreadable);
    let empty = opened.state.screen.empty.unwrap();
    assert!(matches!(empty.kind, PickerEmptyKind::Unreadable));
    let (primary, secondary) = (empty.primary.unwrap(), empty.secondary.unwrap());
    assert!(matches!(primary.id, PickerActionId::Settings) && primary.enabled);
    assert!(matches!(secondary.id, PickerActionId::ChooseLibrary) && secondary.enabled);

    // A library that reads still searches; the status keeps naming the settings.
    let library = settings::LibrarySetting::Bibtex(dir.path().join("references.bib"));
    let readable = open_result(
        &path,
        Destination::App { app: None, site: None },
        Some(&library),
        LibraryRead::Read(None),
        Language::English,
        |scope, opening| {
            PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
        },
    );
    assert_eq!(readable.status[0].cause, PickerProblemKind::SettingsUnreadable);
    assert!(readable.state.screen.search_prompt.is_some());
    assert!(!matches!(
        readable.state.screen.empty.map(|empty| empty.kind),
        Some(PickerEmptyKind::Unreadable)
    ));
}

#[test]
fn standing_copy_policy_stays_quiet() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
    assert!(typed.screen.notice.is_none());
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"copy":"paste-off"}}),
    );
    assert!(state.screen.notice.is_none());
    assert!(matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver)));
}

#[test]
fn preview_warns_in_words_without_blocking_a_citation() {
    let (_dir, engine) = library(vec![
        json!({"id":"vale", "citation-key":"vale2024", "title":"Imaginary Lanterns",
        "type":"article-journal", "author":[{"family":"Vale","given":"Mira"}], "issued":{"date-parts":[[2024]]}}),
    ]);
    let mut picker = session(&engine, "reading-list");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
    let preview = state.screen.preview.unwrap();
    assert!(!preview.ticket.is_empty());
    assert!(preview.warnings.iter().any(|warning| {
        warning.item == Some(0)
            && warning.text.contains("APA expects sentence case")
            && warning.text.contains("vale2024")
    }));
}

#[test]
fn one_line_under_the_preview_says_why_a_page_or_a_year_letter_is_missing() {
    let work = |id: &str, title: &str| {
        json!({"id":id, "citation-key":id, "title":title, "type":"article-journal",
            "author":[{"family":"Moss","given":"Tern"}], "issued":{"date-parts":[[2020]]}})
    };
    let (_dir, engine) = library(vec![
        work("moss2020a", "Invented lanterns"),
        work("moss2020b", "Invented mirrors"),
    ]);
    // The marks that keep a word's direction are not drawn.
    let line = |state: &PickerState| state.screen.left_out.as_deref().map(catalogue::unmarked);
    let said = |format: &str, query: &str| {
        let mut picker = session(&engine, format);
        line(&act(&mut picker, &engine, json!({"intent":"type","query":query})))
    };
    // A numbered style shows the reference entry, which has no place for the page.
    assert_eq!(
        said("ieee", "lanterns p. 12").unwrap(),
        "Numbered styles give the full reference here, without the page or location."
    );
    // Nothing is said where nothing is missing.
    for (format, query) in [
        ("ieee", "lanterns"),
        ("apa", "lanterns p. 12"),
        ("pandoc", "lanterns p. 12"),
    ] {
        assert_eq!(said(format, query), None, "{format} {query}");
    }

    let mut picker = session(&engine, "apa");
    for query in ["lanterns", "mirrors"] {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        act(&mut picker, &engine, json!({"intent":"add"}));
    }
    let state = act(&mut picker, &engine, json!({"intent":"type","query":""}));
    assert_eq!(state.screen.preview.as_ref().unwrap().text, "(Moss, 2020, 2020)");
    assert!(line(&state).unwrap().starts_with("Year letters are left out."));
    let pane = act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"word_pane":true}}),
    );
    assert!(pane.screen.preview.is_some() && pane.screen.left_out.is_none());
}

#[test]
fn the_loss_is_spoken_once_and_stays_with_the_preview_through_receipts_and_tips() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "ieee");
    let mut previous = receipt(
        System::Windows,
        ReceiptFacts {
            effect: DeliveryEffect::Copied { reason: None },
            target_label: None,
            attempted_paste: false,
            language: Language::English,
            word: None,
        },
        &settings::Portable::default(),
        None,
    );
    previous.show = true;
    picker.set_receipt(&mut previous);
    let mut state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns p. 42"}));
    let loss = state.screen.left_out.clone().unwrap();
    assert!(loss.contains("page"));
    assert_eq!(state.screen.notice.as_ref().unwrap().text, previous.text);
    let mut speech = announcements::Announcements::default();
    speech.update(&mut state, announcements::Change::Edit, Language::English);
    assert_eq!(state.announcement.as_ref().unwrap().citation, [loss.as_str()]);
    speech.update(&mut state, announcements::Change::Refresh, Language::English);
    assert!(state.announcement.is_none());

    let mut picker = session(&engine, "ieee");
    picker.begin_notices(session::NoticeMemory::default());
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns p. 42"}));
    let tip = act(
        &mut picker,
        &engine,
        json!({"intent":"input-used","mouse":true,"action":"actions"}),
    );
    assert!(matches!(tip.screen.notice.unwrap().kind, PickerNoticeKind::Tip));
    assert_eq!(tip.screen.left_out.as_ref(), Some(&loss));

    let (mut live, _) = pending_over(&engine, "winword.exe", "ieee", None, "lanterns p. 42");
    let state = live.state(&engine);
    assert!(live.promises_editable() && state.screen.left_out.is_none());
}

#[test]
fn a_paste_that_needs_permission_offers_to_turn_on_pasting() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bibtex/picker-library-warning.bib");
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lantern"}));
    for (reason, allows) in [
        ("no-permission", true),
        ("accessibility-required", true),
        ("secure-field", false),
    ] {
        let state = act(
            &mut picker,
            &engine,
            json!({"intent":"presentation","presentation":{"copy":reason}}),
        );
        let notice = state.screen.notice.unwrap();
        assert!(matches!(notice.kind, PickerNoticeKind::Copy));
        if allows && crate::SYSTEM == System::Macos {
            assert!(matches!(notice.action, Some(PickerNoticeAction::Fix)));
            assert!(notice.command == Some(PickerActionId::AllowPaste));
            assert_eq!(notice.action_label.as_deref(), Some("Turn On Pasting…"));
            let status = notice.status.unwrap();
            assert_eq!(status.cause, PickerProblemKind::PasteNotAllowed);
            assert!(status.fix == Some(PickerFix::AllowPaste));
            let action = state
                .screen
                .actions
                .iter()
                .find(|action| action.id == PickerActionId::AllowPaste);
            assert!(action.is_some_and(|action| action.enabled && action.group.is_none()));
        } else {
            assert!(notice.action.is_none() && notice.command.is_none());
            assert!(
                state
                    .screen
                    .actions
                    .iter()
                    .any(|action| action.id == PickerActionId::AllowPaste && !action.enabled)
            );
        }
    }
}

#[test]
fn picker_words_reject_transport_diagnostics() {
    assert!(
        native_message(
            Language::English,
            &EngineError::new(ErrorCode::BadInput).recovery_info().message
        )
        .is_none()
    );
    for language in Language::ALL {
        assert!(shell_words(language).values().all(|word| !word.starts_with("error-")));
    }
}

#[test]
fn shells_can_report_an_effect_but_cannot_supply_the_paste_decision() {
    let mut report = json!({"delivery":"a".repeat(32), "effect":{"outcome":"copied","reason":null}});
    assert!(serde_json::from_value::<PickerDeliveryReceiptRequest>(report.clone()).is_ok());
    for key in ["attempted_paste", "target_label", "language", "word_refused"] {
        report[key] = json!(false);
        assert!(
            serde_json::from_value::<PickerDeliveryReceiptRequest>(report.clone()).is_err(),
            "{key}"
        );
        report.as_object_mut().unwrap().remove(key);
    }
}

#[test]
fn delivery_receipts_name_the_effect_and_the_platform_key() {
    let preferences = settings::Portable::default();
    let copied = |system, reason, app: Option<&str>| {
        let text = receipt(
            system,
            ReceiptFacts {
                language: Language::English,
                effect: DeliveryEffect::Copied { reason },
                target_label: app.map(str::to_owned),
                attempted_paste: true,
                word: None,
            },
            &preferences,
            None,
        )
        .text;
        crate::catalogue::unmarked(&text)
    };
    assert_eq!(
        copied(System::Windows, Some(CopyReason::ElevatedApp), Some("Word")),
        "Copied. Word runs as administrator. Press Ctrl+V there."
    );
    assert_eq!(
        copied(System::Macos, Some(CopyReason::SecureField), None),
        "Copied. Ibis doesn’t paste into password fields. Press ⌘V to paste."
    );
    assert_eq!(copied(System::Linux, None, None), "Copied. Press Ctrl+V to paste.");
    let sent = receipt(
        System::Windows,
        ReceiptFacts {
            effect: DeliveryEffect::PasteSent {},
            target_label: Some("Word".into()),
            attempted_paste: true,
            language: Language::English,
            word: None,
        },
        &preferences,
        None,
    );
    assert_eq!(crate::catalogue::unmarked(&sent.text), "Paste sent to Word.");
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let mut uncertain = receipt(
        System::Windows,
        ReceiptFacts {
            effect: DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::PartialInput,
            },
            target_label: Some("Word".into()),
            attempted_paste: true,
            language: Language::English,
            word: None,
        },
        &preferences,
        None,
    );
    act(&mut picker, &engine, json!({"intent":"set-keep-open","on":true}));
    picker.set_receipt(&mut uncertain);
    assert!(
        !uncertain.say_outside,
        "a kept-open picker comes back and says it itself"
    );
    act(&mut picker, &engine, json!({"intent":"set-keep-open","on":false}));
    picker.set_receipt(&mut uncertain);
    assert!(uncertain.say_outside);
    let shown = act(&mut picker, &engine, json!({"intent":"refresh-notice"}));
    let notice = shown.screen.notice.unwrap();
    assert_eq!(notice.text, uncertain.text);
    assert!(matches!(notice.kind, PickerNoticeKind::Remark));
    assert!(notice.command.is_none());
    assert_eq!(
        crate::catalogue::unmarked(&uncertain.text),
        "Ibis couldn’t finish sending paste. Check Word and press Ctrl+V there only if the citation is missing."
    );
}

#[test]
fn copy_receipt_switches_control_confirmation_and_preview_independently() {
    let citation = "(Vale, 2024)";
    for show_copy_receipt in [false, true] {
        for show_copied_text in [false, true] {
            let preferences = settings::Portable {
                show_copy_receipt: Some(show_copy_receipt),
                show_copied_text: Some(show_copied_text),
                ..settings::Portable::default()
            };
            let decide = |effect, attempted_paste| {
                receipt(
                    System::Macos,
                    ReceiptFacts {
                        effect,
                        target_label: Some("Invented Writer".into()),
                        attempted_paste,
                        language: Language::English,
                        word: None,
                    },
                    &preferences,
                    Some(citation.into()),
                )
            };

            for reason in [None, Some(CopyReason::PasteOff)] {
                let copied = decide(DeliveryEffect::Copied { reason }, false);
                assert_eq!(copied.show, show_copy_receipt);
                assert_eq!(
                    copied.copied_text.as_deref(),
                    (show_copy_receipt && show_copied_text).then_some(citation)
                );
                assert!(copied.counts_for_login);
                assert!(!copied.needs_attention && !copied.say_outside);
            }

            let denied = decide(
                DeliveryEffect::Copied {
                    reason: Some(CopyReason::NoPermission),
                },
                true,
            );
            assert!(denied.fix == Some(PickerFix::AllowPaste));
            assert!(denied.show);
            assert!(denied.copied_text.is_none());
            assert!(!denied.counts_for_login);
            assert!(denied.needs_attention);

            for (effect, attempted_paste) in [
                (
                    DeliveryEffect::Copied {
                        reason: Some(CopyReason::TargetChanged),
                    },
                    false,
                ),
                // Nowhere to paste: the picker closes, and nothing went in anywhere.
                (
                    DeliveryEffect::Copied {
                        reason: Some(CopyReason::NoTarget),
                    },
                    false,
                ),
                // The button said Paste, and Paste was turned off meanwhile.
                (
                    DeliveryEffect::Copied {
                        reason: Some(CopyReason::PasteOff),
                    },
                    true,
                ),
                (
                    DeliveryEffect::Unknown {
                        uncertainty: PasteUncertainty::PartialInput,
                    },
                    true,
                ),
                (DeliveryEffect::WriteFailed {}, false),
                (DeliveryEffect::PasteSent {}, true),
            ] {
                let result = decide(effect, attempted_paste);
                assert!(result.show, "{effect:?}");
                assert_eq!(result.keep_draft, matches!(effect, DeliveryEffect::WriteFailed {}));
                assert_eq!(result.needs_attention, !matches!(effect, DeliveryEffect::PasteSent {}));
                assert_eq!(result.say_outside, result.needs_attention, "{effect:?}");
                assert!(!result.text.contains(citation));
                assert!(result.copied_text.is_none(), "{effect:?}");
            }
        }
    }
}

fn refused_word_draft(reason: ibis_core::contract::picker::WordRefusal) {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let mut refusal = receipt(
        System::Windows,
        ReceiptFacts {
            effect: DeliveryEffect::WriteFailed {},
            target_label: Some("Word".into()),
            attempted_paste: true,
            language: Language::English,
            word: Some(ibis_core::contract::picker::WordInsertion::Refused { reason }),
        },
        &settings::Portable::default(),
        None,
    );
    picker.set_receipt(&mut refusal);
    assert!(refusal.say_outside);
    act(&mut picker, &engine, json!({"intent":"dismiss"}));
    let resume = picker.take_resume(true);
    let state = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        vec![],
        Language::English,
        resume,
    );
    assert_eq!(state.query, "vale");
    let notice = state.screen.notice.expect("a refusal must stay with the draft");
    assert_eq!(notice.text, refusal.text);
    assert_eq!(notice.command, Some(PickerActionId::Deliver));
    assert_eq!(notice.remaining_ms, None);
}

#[test]
fn refusal_after_leaving_word_keeps_the_reason() {
    refused_word_draft(ibis_core::contract::picker::WordRefusal::NotInFront);
}

#[test]
fn refusal_after_a_document_change_offers_retry() {
    refused_word_draft(ibis_core::contract::picker::WordRefusal::Changed);
}

#[test]
fn writer_seen_is_quiet_and_unknown_asks_once() {
    use ibis_core::contract::picker::DestinationSend;
    for send in [DestinationSend::Confirmed, DestinationSend::Unconfirmed] {
        for copied in [true, false] {
            let result = receipt(
                System::Windows,
                ReceiptFacts {
                    effect: DeliveryEffect::DestinationSent { send, copied },
                    language: Language::English,
                    target_label: Some("LibreOffice".into()),
                    attempted_paste: true,
                    word: None,
                },
                &settings::Portable::default(),
                None,
            );
            assert_eq!(result.show, send == DestinationSend::Unconfirmed);
            // A later summon still needs the outcome of the earlier send.
            assert!(!result.text.is_empty());
            assert_eq!(result.say_outside, result.show);
            assert!(!result.text.contains("Ctrl+V"));
        }
    }
}

#[test]
fn a_word_receipt_gives_words_own_reason_and_never_advises_fixed_text() {
    use ibis_core::contract::picker::{WordInsertion, WordRefusal};
    let preferences = settings::Portable {
        show_copy_receipt: Some(false),
        show_copied_text: Some(false),
        ..settings::Portable::default()
    };
    let told = |system, language, word| {
        let refused = matches!(word, WordInsertion::Refused { .. } | WordInsertion::Damaged { .. });
        receipt(
            system,
            ReceiptFacts {
                effect: if refused {
                    DeliveryEffect::WriteFailed {}
                } else if matches!(word, WordInsertion::TrackingOff {} | WordInsertion::Unconfirmed {}) {
                    DeliveryEffect::Unknown {
                        uncertainty: ibis_core::contract::picker::PasteUncertainty::WordField,
                    }
                } else {
                    DeliveryEffect::WordInserted {}
                },
                target_label: Some("Word".into()),
                attempted_paste: true,
                language,
                word: Some(word),
            },
            &preferences,
            None,
        )
    };
    let warning = told(System::Macos, Language::English, WordInsertion::TrackingOff {});
    assert!(warning.needs_attention && warning.say_outside && warning.text.contains("Track Changes"));
    let ordinary = told(System::Macos, Language::English, WordInsertion::Unconfirmed {});
    assert!(!ordinary.text.contains("Track Changes"));
    use WordRefusal::*;
    let reasons = [
        Automation,
        NotInFront,
        NoAnswer,
        NoDocument,
        Changed,
        Selection,
        Protected,
        Zotero,
        Unreadable,
        Reference,
        AnotherWork,
        Citation,
        Locator,
        Style,
        TooLarge,
        Failed,
    ];
    for language in Language::ALL {
        let damaged = told(
            System::Windows,
            language,
            WordInsertion::Damaged {
                message: "7 Vale".into(),
            },
        );
        assert!(damaged.say_outside && damaged.text.contains("Vale") && damaged.text.contains('7'));
        let mut said = std::collections::BTreeSet::new();
        for reason in reasons {
            let refused = told(System::Windows, language, WordInsertion::Refused { reason });
            assert!(refused.show && refused.needs_attention && refused.fix.is_none());
            assert!(!refused.text.contains("picker-word"), "{}", refused.text);
            said.insert(refused.text);
        }
        assert_eq!(said.len(), reasons.len(), "{language:?}: each reason has its own words");
    }
    let english = |system, reason| told(system, Language::English, WordInsertion::Refused { reason });
    assert!(english(System::Macos, Zotero).text.contains("Zotero"));
    let denied = english(System::Macos, Automation);
    assert!(denied.fix == Some(PickerFix::AllowAutomation));
    assert!(denied.text.contains("Automation"), "{}", denied.text);

    let written = |edited, stale: Option<&str>| {
        let receipt = told(
            System::Windows,
            Language::English,
            WordInsertion::Written {
                edited,
                stale: stale.map(str::to_owned),
            },
        );
        assert_eq!((receipt.show, receipt.say_outside), (stale.is_some(), stale.is_some()));
        (crate::catalogue::unmarked(&receipt.text), receipt.needs_attention)
    };
    assert_eq!(
        written(0, None),
        ("Inserted an editable citation in Word.".into(), false)
    );
    let (text, attention) = written(1, None);
    assert!(!attention && text.contains("1 other citation "), "{text}");
    let (text, attention) = written(1, Some("“[1] (see also)” would now be “[2]”."));
    assert!(
        attention && text.ends_with("“[1] (see also)” would now be “[2]”."),
        "{text}"
    );
}

#[test]
fn a_format_owner_is_named_by_its_app_never_its_id() {
    let (_dir, engine) = two_books();
    for (id, named) in [
        ("org.example.inventededitor", None),
        ("winword.exe", Some("Microsoft Word")),
    ] {
        let mut picker = PickerSession::default();
        let state = picker.open(
            &engine,
            ready_library(),
            PickerFormatScope {
                from: FormatFrom::Suggestion,
                remembers_for: Some(id.into()),
                ..scope("apa")
            },
            Vec::new(),
            Language::English,
            None,
        );
        let context = state.screen.format_context.unwrap();
        assert!(!context.contains(id), "{context}");
        assert_eq!(
            named.is_some_and(|name| context.contains(name)),
            named.is_some(),
            "{context}"
        );
    }
}

#[test]
fn power_search_agrees_with_the_picker_and_discovers_fields_and_actions() {
    use crate::request::SearchRequest;
    use ibis_core::contract::{Attachment, Availability, Collection, Note, Tag};
    use std::sync::Arc;

    let library = LibraryId::new("invented").unwrap();
    let item = |key: &str| ItemRef {
        library: library.clone(),
        key: key.into(),
    };
    let records: Vec<_> = (2015..=2024)
        .map(|year| {
            let key = format!("lantern{year}");
            let early = year < 2020;
            let mut csl = json!({
                "type": if early { "book" } else { "article-journal" },
                "title": if early { "Amber Lantern" } else { "Blue Lantern" },
                "author": [{"family":if early { "García" } else { "Åström" },"given":"Ari"}],
                "container-title": if early { "Bright Review" } else { "Dark Review" },
                "issued":{"date-parts":[[year]]},
            });
            if year == 2019 {
                csl["ISBN"] = json!("978-0-306-40615-7");
                csl["URL"] = json!("https://example.net/invented");
            }
            if year == 2021 {
                csl["DOI"] = json!("10.5555/invented.2021");
            }
            LibraryObject::Record(
                serde_json::from_value(json!({
                    "id":item(&key), "added_at":format!("2030-02-{:02}", 25 - year % 100),
                    "csl":csl, "citation_keys":[{"value":key,"source":"bibtex"}]
                }))
                .unwrap(),
            )
        })
        .collect();
    let objects = records
        .into_iter()
        .chain([
            LibraryObject::Attachment(Attachment {
                id: item("invented-pdf"),
                parent: Some(item("lantern2020")),
                title: "Invented PDF".into(),
                media_type: "application/pdf".into(),
                availability: Availability::Online,
                content_hash: None,
            }),
            LibraryObject::Note(Note {
                id: item("invented-note"),
                parent: Some(item("lantern2022")),
                text: "Invented note".into(),
            }),
            LibraryObject::Collection(Collection {
                id: item("collection:TEST0001"),
                parent: None,
                name: "Field Work".into(),
                items: vec![item("lantern2019"), item("lantern2020")],
            }),
            LibraryObject::Tag(Tag {
                id: item("tag:invented"),
                name: "Night Shift".into(),
                items: vec![item("lantern2020"), item("lantern2021")],
            }),
        ])
        .collect();
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()));
    let search = |query: &str, limit| {
        engine
            .search(
                &SearchRequest {
                    display: None,
                    context: None,
                    query: query.into(),
                    limit,
                    libraries: None,
                    tag: None,
                    collection: None,
                    interpret_locator: false,
                },
                &Cancellation::default(),
            )
            .unwrap()
    };
    let keys = |result: &crate::SearchResult| {
        result
            .hits
            .iter()
            .map(|hit| hit.item.object.id().key.clone())
            .collect::<Vec<_>>()
    };
    for (query, expected) in [
        ("a:garcia t:\"amber lantern\" y:2019..2021", vec!["lantern2019"]),
        (
            "journal:\"Dark Review\" y:>2022 sort:year",
            vec!["lantern2023", "lantern2024"],
        ),
        ("in:\"Field Work\" -a:garcia", vec!["lantern2020"]),
        (
            "#\"Night Shift\" type:article sort:-year",
            vec!["lantern2021", "lantern2020"],
        ),
        (
            "lib:invented in:TEST0001 sort:author",
            vec!["lantern2020", "lantern2019"],
        ),
        ("type:book|chapter k:lantern2015", vec!["lantern2015"]),
        ("type:article has:pdf", vec!["lantern2020"]),
        ("has:notes -has:pdf", vec!["lantern2022"]),
        ("has:doi", vec!["lantern2021"]),
        ("y:2019..2020 sort:title", vec!["lantern2019", "lantern2020"]),
        ("y:2019..2020 sort:added", vec!["lantern2019", "lantern2020"]),
        ("https://doi.org/10.5555/invented.2021", vec!["lantern2021"]),
        ("https://example.net/invented", vec!["lantern2019"]),
        ("978-0-306-40615-7", vec!["lantern2019"]),
        ("lantern2015", vec!["lantern2015"]),
    ] {
        assert_eq!(keys(&search(query, 50)), expected, "{query}");
        let found = find(&engine, query, &[], Language::English);
        let picker_keys = found
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| row.id.key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(picker_keys, expected, "{query}");
    }
    assert_eq!(keys(&search("sort:year", 1)), ["lantern2015"]);
    assert!(!search("sort:year", 1).complete);
    let malformed = search("blue:lantern sort:sideways y:soon", 50);
    assert_eq!(malformed.ignored.len(), 3);
    assert_eq!(malformed.hits.len(), 5, "unknown prefix is searched as words");
    assert!(keys(&search("-y:2015..2023", 50)).contains(&"lantern2024".into()));
    assert_eq!(search("-#\"Night Shift\"", 50).hits.len(), 8);

    for (query, expected) in [
        ("a:", "Ari García (5)"),
        ("j:", "Dark Review (5)"),
        ("#", "Night Shift (2)"),
        ("in:", "Field Work (2)"),
        ("y:", "y:2019..2021"),
        ("y:2021 a:", "Ari Åström (1)"),
    ] {
        let found = find(&engine, query, &[], Language::English);
        let hint = found.hint.unwrap_or_default();
        assert!(hint.contains(expected), "{query}");
        assert!(!hint.contains("Filter needs a value"), "{query}: {hint}");
        let mut with_scan = search(query, 50);
        let completion = with_scan.hint.take().unwrap();
        with_scan.hint = Some(format!("{completion} · 1 PDF (only partly read)"));
        let combined = search_hint(&mut with_scan, Language::English).unwrap();
        assert!(
            combined.starts_with(&completion) && combined.ends_with("(only partly read)"),
            "{combined}"
        );
    }

    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lantern2019"}));
    let state = commands(&mut picker, &engine, "open reference");
    let command = state.palette.unwrap();
    assert_eq!(command.action, Some(PickerActionId::OpenReference));
    assert_eq!(state.citation[0].row.id, item("lantern2019"));
    let stale = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"clicked":item("lantern2019")}),
    );
    assert_eq!(stale.query, "open reference");
    assert!(stale.effect.is_none());
    let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
    assert_eq!(state.query, "lantern2019");
    assert!(state.palette.is_none());
    assert_eq!(
        state.reads_as.as_deref().map(crate::catalogue::unmarked).as_deref(),
        Some("Open Reference…")
    );
    assert_eq!(
        state.effect,
        Some(PickerEffect::Open {
            uri: "https://example.net/invented".into(),
            page: None
        })
    );
    let state = commands(&mut picker, &engine, "details");
    assert!(
        state.screen.sections[0]
            .rows
            .iter()
            .any(|row| row.title.contains("Peek"))
    );
    let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
    assert!(state.reads_as.unwrap_or_default().contains("Amber Lantern"));
    assert_eq!(state.query, "lantern2019");
    assert!(state.palette.is_none());
    let state = commands(&mut picker, &engine, "settings");
    assert_eq!(state.palette.unwrap().action, Some(PickerActionId::Settings));
    let state = commands(&mut picker, &engine, "nothing matches this");
    assert!(state.palette.unwrap().action.is_none());
}

#[test]
fn word_document_commands_show_only_over_word_on_windows_and_mac() {
    let (_dir, engine) = two_books();
    let word_app = if crate::SYSTEM == ibis_core::destination::System::Windows {
        "WINWORD.EXE"
    } else {
        "com.microsoft.Word"
    };
    for (app, shown) in [
        (word_app, cfg!(any(windows, target_os = "macos"))),
        ("com.apple.TextEdit", false),
    ] {
        let mut session = PickerSession::default();
        let opening = PickerOpening {
            target_app: Some(ibis_core::destination::AppId {
                system: crate::SYSTEM,
                id: app.into(),
            }),
            ..ready_library()
        };
        session.open(&engine, opening, scope("apa"), Vec::new(), Language::English, None);
        let state = act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}));
        let ids: Vec<_> = state.screen.actions.iter().map(|action| action.id).collect();
        for id in [
            PickerActionId::WordBibliography,
            PickerActionId::WordRefresh,
            PickerActionId::WordRestyle,
        ] {
            assert_eq!(ids.contains(&id), shown, "{app}: {id:?}");
        }
    }
}

#[test]
fn queued_toggles_read_the_current_state_when_applied() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type", "query":"vale; fen"}));
    let mut state = act(&mut picker, &engine, json!({"intent":"add"}));
    for id in [
        PickerActionId::KeepOpen,
        PickerActionId::KeepOrder,
        PickerActionId::LargerPicker,
    ] {
        let action = state.screen.actions.iter().find(|a| a.id == id).unwrap();
        let initial = action.checked.unwrap();
        let intent = *action.intent.clone().unwrap();
        for expected in [!initial, initial] {
            state = picker.act(&engine, intent.clone()).unwrap();
            assert_eq!(
                state.screen.actions.iter().find(|a| a.id == id).unwrap().checked,
                Some(expected),
                "{id:?}"
            );
        }
    }
}

#[test]
fn copy_entry_keeps_the_numbered_style_shown_in_the_picker() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "nature");
    for intent in [
        json!({"intent":"type","query":"vale2024"}),
        json!({"intent":"use-format","id":"ieee"}),
    ] {
        let state = act(&mut picker, &engine, intent);
        let preview = state.screen.preview.unwrap();
        let copied = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item: state.highlight.unwrap(),
                    action: PickerRowAction::CopyEntry,
                },
            )
            .unwrap();
        let Some(PickerEffect::CopyCitation { content }) = copied.effect else {
            panic!("no entry copied");
        };
        assert_eq!(content.text, preview.text);
        assert_eq!(content.html, preview.html);
        assert_eq!(content.rtf, preview.rtf);
    }
}

#[test]
fn copy_entry_distinguishes_chicago_notes_with_and_without_a_bibliography() {
    let (_dir, engine) = two_books();
    for style in ["chicago-notes", "chicago-notes-bibliography"] {
        let mut picker = session(&engine, style);
        let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale2024"}));
        let entry = state.screen.preview.unwrap().entry;
        let copied = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item: state.highlight.unwrap(),
                    action: PickerRowAction::CopyEntry,
                },
            )
            .unwrap();
        if style == "chicago-notes" {
            assert!(entry.is_none());
            assert!(copied.effect.is_none());
            assert!(copied.screen.notice.is_some());
        } else {
            let Some(PickerEffect::CopyCitation { content }) = copied.effect else {
                panic!("no entry copied");
            };
            assert_eq!(content.text, entry.unwrap().text);
        }
    }
}

#[test]
fn return_bibliography_keeps_the_apps_numbered_style_for_both_references() {
    let (dir, engine) = two_books();
    let word = AppId {
        system: System::Macos,
        id: "com.microsoft.Word".into(),
    };
    let mut saved = settings::Settings::default();
    saved.remember_app_output(&word, "nature".into());
    let scope = format_scope::for_destination(&saved, Some(&word), None);
    assert_eq!(scope.from, FormatFrom::App);
    let mut picker = PickerSession::default();
    picker.open(&engine, ready_library(), scope, Vec::new(), Language::English, None);
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"fen2023, vale2024"}),
    );
    let preview = state.screen.preview.unwrap();
    assert!(preview.text.contains("Fen") && preview.text.contains("Vale"));
    deliver(
        &engine,
        &dir.path().join("settings.json"),
        PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            intent: DeliveryIntent::ReturnBibliography {
                shown: DeliveryAction::Copy,
                shown_reason: None,
            },
            refusal: None,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        },
        Context {
            bibliography: picker.bibliography(),
            ..Context::default()
        },
        |_| true,
        |grant| {
            assert_eq!(grant.text, preview.text);
            assert_eq!(grant.html, preview.html);
            assert_eq!(grant.rtf, preview.rtf);
            assert!(grant.word.is_none());
            Ok(DeliveryAck::Written)
        },
    )
    .unwrap();
}

#[test]
fn bibliography_delivery_palette_requires_a_supported_shell_and_preview_entry() {
    let (_dir, engine) = two_books();
    for (format, has_entry) in [("apa", true), ("nature", true), ("pandoc", false)] {
        let mut picker = session(&engine, format);
        let selected = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        assert_eq!(
            selected.screen.preview.as_ref().unwrap().entry.is_some(),
            has_entry && format != "nature",
            "{format}"
        );
        let enabled = |state: &PickerState| {
            state
                .screen
                .actions
                .iter()
                .find(|action| action.id == PickerActionId::DeliverBibliography)
                .map(|action| action.enabled)
        };
        assert_eq!(enabled(&selected), Some(has_entry));

        let palette = commands(&mut picker, &engine, "deliver bibliography entry");
        let supported = matches!(crate::SYSTEM, System::Macos | System::Windows | System::Linux);
        assert_eq!(enabled(&palette), supported.then_some(has_entry));
        if supported && has_entry {
            let run = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
            assert!(run.effect.is_none());
            assert!(matches!(
                run.deliver.unwrap().intent,
                DeliveryIntent::ReturnBibliography { .. }
            ));
            assert_eq!(run.screen.preview.unwrap().entry.is_some(), format != "nature");
        }
    }
}

#[test]
fn add_behind_a_search_stages_only_the_new_match() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    for query in ["", "missing", "missing;", "vale"] {
        let old = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert_eq!(crate::keys::written(old.screen.add_key.as_slice()), ["Shift+Return"]);
    }
    let shown = picker.state(&engine).revision;
    act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let added = act(&mut picker, &engine, json!({"intent":"add","shown":shown}));
    assert_eq!(added.citation.len(), 1);
    assert!(added.citation[0].added);
    assert_eq!(added.citation[0].row.id, ids(&engine).1);
    let palette = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert!(palette.screen.add_key.is_none());
}

#[test]
fn delayed_adds_keep_down_then_shift_return_and_the_next_paper() {
    let (_dir, engine) = library(vec![
        json!({"id":"garden","title":"Lantern gardens","author":[{"family":"Vale"}],"type":"book"}),
        json!({"id":"maps","title":"Maps of islands","author":[{"family":"Vale"}],"type":"book"}),
        json!({"id":"clouds","title":"Clockwork clouds","type":"book"}),
    ]);
    for delayed in [true, false] {
        let mut picker = session(&engine, "apa");
        let empty = typed(&mut picker, &engine, "");
        assert_eq!(crate::keys::written(empty.screen.add_key.as_slice()), ["Shift+Return"]);
        let matches = typed(&mut picker, &engine, "Vale");
        let rows = titles(&matches);
        assert_eq!(rows.len(), 2);
        // With the relay paused the shell sends the empty screen's revision
        // for Down and both Adds, even as the engine processes new typing.
        let shown = if delayed { empty.revision } else { matches.revision };
        let down = act(&mut picker, &engine, json!({"intent":"move","step":1,"shown":shown}));
        assert_eq!(down.highlight.as_ref(), Some(&rows[1].0));
        assert_eq!(down.citation_decided, !delayed);
        let first = act(&mut picker, &engine, json!({"intent":"add","shown":shown}));
        assert!(first.query.is_empty() && first.citation[0].added);
        assert_eq!(first.citation[0].row.id, rows[1].0);
        let next = typed(&mut picker, &engine, "Clockwork clouds");
        let second = if delayed { empty.revision } else { next.revision };
        let done = act(&mut picker, &engine, json!({"intent":"add","shown":second}));
        assert!(done.query.is_empty());
        assert_eq!(done.citation.len(), 2);
        assert!(
            done.citation
                .iter()
                .all(|entry| entry.added && entry.details.locator.is_none())
        );
        assert!(done.citation.iter().any(|entry| entry.row.id == rows[1].0));
        assert!(done.citation.iter().any(|entry| entry.row.title == "Clockwork clouds"));
    }
}

#[test]
fn add_takes_pending_references_even_when_there_is_no_highlight() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let empty = act(&mut picker, &engine, json!({"intent":"type","query":""}));
    assert!(!empty.screen.can_add);
    let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(typed.highlight.is_some() && typed.screen.can_add);
    let palette = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert!(!palette.screen.can_add, "the palette runs commands, it adds nothing");
    act(&mut picker, &engine, json!({"intent":"close-palette"}));
    let nothing = act(
        &mut picker,
        &engine,
        json!({"intent":"type","query":"zzzz no such book"}),
    );
    assert!(nothing.screen.lookup_line.is_some() && !nothing.screen.can_add);
    let complete = act(&mut picker, &engine, json!({"intent":"type","query":"vale;"}));
    assert!(complete.highlight.is_none() && complete.screen.can_add);
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(added.query.is_empty());
    assert_eq!(added.citation.len(), 1);
    assert!(added.citation[0].added);
    assert_eq!(added.citation[0].row.id, ids(&engine).0);
}

#[test]
fn searches_and_drafts_keep_the_opening_frame() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let frame =
        |screen: PickerScreen| super::layout::picker_frame(crate::settings::declaration::Platform::HERE, screen.size);
    let opening = frame(picker.state(&engine).screen);
    for input in [
        json!({"intent":"open-palette"}),
        json!({"intent":"close-palette"}),
        json!({"intent":"type","query":"lanterns"}),
        json!({"intent":"add"}),
        json!({"intent":"type","query":"zzqxv"}),
        json!({"intent":"type","query":""}),
    ] {
        assert_eq!(frame(act(&mut picker, &engine, input).screen), opening);
    }
}

#[test]
fn checking_a_copied_citation_from_commands_keeps_the_picker_search() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let before = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let menu = commands(&mut picker, &engine, "check copied citation locally");
    assert_eq!(
        commands_shown(&menu).first(),
        Some(&PickerActionId::CheckCopiedCitation)
    );
    let ran = press_return(&mut picker, &engine, &menu);
    assert_eq!(
        ran.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::CheckCopiedCitation
        })
    );
    assert!(ran.deliver.is_none());
    assert_eq!(ran.query, before.query);
    assert_eq!(ran.highlight, before.highlight);
}

#[test]
fn printed_page_opens_a_native_review_from_actions() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let photo = commands(&mut picker, &engine, "photo");
    assert_eq!(commands_shown(&photo), [PickerActionId::ReadPagePhoto]);
    let review = press_return(&mut picker, &engine, &photo);
    assert!(matches!(
        review.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::ReadPagePhoto
        })
    ));
    assert_eq!(review.query, "lanterns");
}

#[test]
fn palette_opens_from_the_key_and_the_optional_prefix() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let result = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert!(result.screen.preview.is_some());
    let palette = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    assert!(matches!(
        palette.screen.enter_action,
        Some(PickerEnterAction::RunPalette)
    ));
    assert!(!palette.screen.show_action_row && palette.screen.preview.is_none());
    assert!(
        palette
            .screen
            .keys
            .iter()
            .any(|row| row.keys.iter().any(|key| key.key == "/" || key.key == "?")),
        "the help names the key that lists every key"
    );
    let closed = act(&mut picker, &engine, json!({"intent":"close-palette"}));
    assert_eq!(closed.query, result.query);
    assert_eq!(closed.highlight, result.highlight);

    let named = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    assert!(commands_shown(&named).contains(&PickerActionId::Settings));
    picker.set_choices(
        &engine,
        PickerChoices {
            commands_in_search: false,
            ..PickerChoices::default()
        },
    );
    let hidden = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    assert!(!commands_shown(&hidden).contains(&PickerActionId::Settings));
}

/// On the Mac the command that opens the library has the library's name on it.
#[test]
fn a_librarys_own_name_is_no_command() {
    let (_dir, engine) = two_books();
    let mut screen = session(&engine, "apa").state(&engine).screen;
    let open = (screen.actions.iter_mut())
        .find(|action| action.id == PickerActionId::OpenSource)
        .unwrap();
    open.label = "Open Lantern papers".into();
    open.enabled = true;
    let finds = |typed: &str| {
        let found = super::session::palette::named(&screen, typed, false, Language::default());
        found.iter().any(|action| action.id == PickerActionId::OpenSource)
    };
    assert!(finds("open"));
    assert!(!finds("lantern") && !finds("open lantern"));
}

#[test]
fn browsing_commands_groups_them_by_job_and_typing_ranks_one_list() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let browsing = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let titles: Vec<_> = browsing
        .screen
        .sections
        .iter()
        .map(|section| section.title.clone())
        .collect();
    assert!(titles.len() > 1, "each job has its heading: {titles:?}");
    assert!(
        titles.iter().all(Option::is_some),
        "every block has a heading: {titles:?}"
    );
    let citation = browsing
        .screen
        .sections
        .iter()
        .find(|section| section.title.as_deref() == Some("This citation"))
        .unwrap();
    assert!(
        matches!(
            citation.rows[0].command,
            Some(PickerActionId::Deliver | PickerActionId::Copy)
        ),
        "cite and copy lead the citation's group"
    );
    let mut unique = titles.clone();
    unique.dedup();
    assert_eq!(unique, titles, "a group appears once");
    let names: Vec<_> = citation.rows.iter().map(|row| row.title.clone()).collect();
    let mut once = names.clone();
    once.sort();
    once.dedup();
    assert_eq!(
        once.len(),
        names.len(),
        "no command stands twice under one name: {names:?}"
    );
    let typed = commands(&mut picker, &engine, "settings");
    assert_eq!(typed.screen.sections.len(), 1);
    assert!(typed.screen.sections[0].title.is_none());
}

#[test]
fn every_native_picker_completes_scopes_from_the_screen_it_showed() {
    use ibis_core::contract::{Collection, Tag};
    let item = |key: &str| ItemRef {
        library: LibraryId::new("invented").unwrap(),
        key: key.into(),
    };
    let snapshot = Snapshot::new(vec![
        LibraryObject::Collection(Collection {
            id: item("collection:ROOT0001"),
            parent: None,
            name: "Field Work".into(),
            items: vec![],
        }),
        LibraryObject::Collection(Collection {
            id: item("collection:LEAF0001"),
            parent: Some(item("collection:ROOT0001")),
            name: "東京".into(),
            items: vec![],
        }),
        LibraryObject::Tag(Tag {
            id: item("tag:night"),
            name: "Night Shift".into(),
            items: vec![],
        }),
    ])
    .unwrap();
    let engine = Engine::from_snapshot(std::sync::Arc::new(snapshot)).without_file_watches();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("北.csljson");
    std::fs::write(&file, r#"[{"id":"vale","type":"book","title":"Lantern"}]"#).unwrap();
    engine.open_file_id(&file, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    for (query, label, completed, count) in [
        ("vale #ni", "Night Shift", r#"vale #"Night Shift" "#.to_owned(), 1),
        ("in:東", "東京", r#"in:"invented/LEAF0001" "#.to_owned(), 1),
        ("lib:", "北.csljson", r#"lib:"北.csljson" "#.to_owned(), 2),
    ] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert!(state.screen.filters.is_empty() && state.screen.empty.is_none() && state.reads_as.is_none());
        let choices = state.screen.scope_suggestions.unwrap();
        assert_eq!(choices.len(), count);
        let index = choices.iter().position(|choice| choice.label == label).unwrap();
        let take = json!({"intent":"complete-scope","shown":state.revision,"index":index});
        let done = act(&mut picker, &engine, take.clone());
        assert_eq!(done.query, completed);
        assert!(done.query_set && done.screen.scope_suggestions.is_none());
        assert!(!act(&mut picker, &engine, take).query_set);
    }
    act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"word_pane":true}}),
    );
    let pane = act(&mut picker, &engine, json!({"intent":"type","query":"#ni"}));
    assert!(pane.screen.scope_suggestions.is_none());
}

#[test]
fn a_collection_filter_keeps_the_paper_of_the_row_chosen() {
    use crate::request::SearchRequest;
    use ibis_core::contract::Collection;

    let item = |library: &str, key: &str| ItemRef {
        library: LibraryId::new(library).unwrap(),
        key: key.into(),
    };
    let paper = |library: &str, key: &str| {
        LibraryObject::Record(
            serde_json::from_value(json!({
                "id":item(library,key), "csl":{"type":"book","title":format!("Paper {key}")}
            }))
            .unwrap(),
        )
    };
    let collection = |library: &str, key: &str, name: &str, parent: Option<&str>, paper: &str| {
        let id = |key: &str| item(library, &format!("collection:{key}"));
        LibraryObject::Collection(Collection {
            id: id(key),
            name: name.into(),
            parent: parent.map(id),
            items: vec![item(library, paper)],
        })
    };
    let snapshot = Snapshot::new(vec![
        paper("Mine", "A"),
        paper("Mine", "B"),
        paper("mine", "C"),
        collection("Mine", "ABCD1234", "Thesis", None, "A"),
        collection("Mine", "BOOK0002", "ABCD1234", None, "B"),
        collection("Mine", "NOTES001", "Reading", Some("ABCD1234"), "A"),
        collection("Mine", "NOTES002", "Reading", Some("BOOK0002"), "B"),
        collection("Mine", "QUOTE001", "A \"blue\" day", None, "A"),
        collection("Mine", "FIELD001", "  Café: Field work  ", None, "B"),
        collection("Mine", "COAST001", "Coast", None, "A"),
        collection("mine", "COAST001", "Coast", None, "C"),
        collection("mine", "BOOK0002", "Other", None, "C"),
    ])
    .unwrap();
    let engine = Engine::from_snapshot(std::sync::Arc::new(snapshot));
    let mut picker = session(&engine, "apa");
    picker.set_choices(
        &engine,
        PickerChoices {
            remember_search: true,
            ..Default::default()
        },
    );
    // A row found by its collection names it, and its place where two share a name.
    for (typed, reason) in [
        ("thesis", "Matched in the collection \u{2068}Thesis\u{2069}"),
        (
            "field work",
            "Matched in the collection \u{2068}Café: Field work\u{2069}",
        ),
    ] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":typed}));
        let reasons: Vec<_> = state
            .screen
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .flat_map(|row| &row.match_reasons)
            .collect();
        assert!(reasons.iter().any(|said| *said == reason), "{typed}: {reasons:?}");
    }
    for (typed, label, value, key) in [
        ("in:abcd", "ABCD1234 (Library)", "Mine/BOOK0002", "B"),
        ("in:th", "Thesis", "Mine/ABCD1234", "A"),
        ("in:read", "Reading (Thesis)", "Mine/NOTES001", "A"),
        ("in:read", "Reading (ABCD1234)", "Mine/NOTES002", "B"),
        ("in:a", "A \"blue\" day (Library)", "Mine/QUOTE001", "A"),
        ("in:CAFE\u{301}", "Café: Field work", "Mine/FIELD001", "B"),
        ("in:co", "Coast (Library / Mine/COAST001)", "Mine/COAST001", "A"),
        ("in:co", "Coast (Library / mine/COAST001)", "mine/COAST001", "C"),
    ] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":typed}));
        let choices = state.screen.scope_suggestions.unwrap();
        let index = choices.iter().position(|choice| choice.label == label).unwrap();
        let done = act(
            &mut picker,
            &engine,
            json!({"intent":"complete-scope","shown":state.revision,"index":index}),
        );
        assert_eq!(done.query, format!("in:\"{value}\" "));
        assert_eq!(picker.last_search(), Some(done.query.as_str()));
        let chip = &done.screen.filters[0].label;
        assert!(chip.contains(label.split(" (").next().unwrap()), "{chip}");
        if label.starts_with("Reading") {
            assert!(chip.contains(if key == "A" { "Thesis" } else { "ABCD1234" }));
        }
        let rows: Vec<_> = done.screen.sections.iter().flat_map(|section| &section.rows).collect();
        assert_eq!(rows.len(), 1, "{label}");
        assert_eq!(rows[0].id.key, key, "{label}");
    }

    let hints = find(&engine, "in:", &[], Language::English).hint.unwrap();
    assert!(hints.contains("ABCD1234 (Mine/BOOK0002) (1)"));
    assert!(hints.contains("Coast (Mine/COAST001) (1)"));
    assert!(hints.contains("Coast (mine/COAST001) (1)"));

    // The CLI and connected apps take the same filter outside the query, too.
    let cancel = Cancellation::default();
    for (value, expected) in [("abcd1234", "A"), ("Mine/book0002", "B"), ("mine/BOOK0002", "C")] {
        let request: SearchRequest = serde_json::from_value(json!({"query":"","collection":value})).unwrap();
        for result in [
            engine.search(&request, &cancel).unwrap(),
            engine.search_for_agent(&request, &Default::default(), &cancel).unwrap(),
        ] {
            assert_eq!(result.hits.len(), 1);
            assert_eq!(result.hits[0].item.object.id().key, expected);
        }
    }
    // A second library arrives after the suggestion was drawn. Replaying
    // the choice still names the same collection, even after a rename.
    let shown = typed(&mut picker, &engine, "in:th");
    let refreshed = |name: Option<&str>| {
        let mut objects = vec![
            paper("Mine", "A"),
            paper("Group", "C"),
            collection("Group", "BOOK0002", "Thesis", None, "C"),
            collection("Group", "BOOK0003", "Mine/ABCD1234", None, "C"),
            collection("Group", "BOOK0004", "Maps/Charts", None, "C"),
        ];
        if let Some(name) = name {
            objects.push(collection("Mine", "ABCD1234", name, None, "A"));
        }
        Engine::from_snapshot(std::sync::Arc::new(Snapshot::new(objects).unwrap()))
    };
    let both = refreshed(Some("Thesis"));
    let chosen = act(
        &mut picker,
        &both,
        json!({"intent":"complete-scope","shown":shown.revision,"index":0}),
    );
    let saved = picker.last_search().unwrap().to_owned();
    assert_eq!(saved, r#"in:"Mine/ABCD1234" "#);
    assert_eq!(titles(&chosen).len(), 1);
    assert_eq!(titles(&chosen)[0].0.key, "A");
    assert_eq!(titles(&typed(&mut picker, &both, "in:Thesis ")).len(), 2);
    let renamed = refreshed(Some("Books"));
    let restored = typed(&mut picker, &renamed, &saved);
    assert_eq!(titles(&restored)[0].0.key, "A");
    assert!(restored.screen.filters[0].label.contains("Books"));
    let missing = refreshed(None);
    let gone = typed(&mut picker, &missing, &saved);
    assert!(titles(&gone).is_empty());
    assert!(gone.screen.empty.is_some());
    assert_eq!(titles(&typed(&mut picker, &missing, "in:Maps/Charts "))[0].0.key, "C");
    for params in [json!({"query":saved}), json!({"query":"","collection":"Mine/ABCD1234"})] {
        let request: SearchRequest = serde_json::from_value(params).unwrap();
        assert!(missing.search(&request, &cancel).unwrap().hits.is_empty());
        assert!(
            missing
                .search_for_agent(&request, &Default::default(), &cancel)
                .unwrap()
                .hits
                .is_empty()
        );
    }
}

#[test]
fn a_literal_citation_key_never_overrides_a_filter() {
    use ibis_core::contract::Collection;
    let item = |key: &str| ItemRef {
        library: LibraryId::new("Mine").unwrap(),
        key: key.into(),
    };
    let paper = |key: &str, title: &str, keys: &[&str]| {
        let keys: Vec<_> = keys
            .iter()
            .map(|value| json!({"value":value,"source":"bibtex"}))
            .collect();
        LibraryObject::Record(
            serde_json::from_value(json!({
                "id":item(key), "csl":{"type":"book","title":title}, "citation_keys":keys
            }))
            .unwrap(),
        )
    };
    let qualified = r#"in:"Mine/BOOK0001""#;
    let name = r#"in:"Thesis""#;
    let snapshot = Snapshot::new(vec![
        paper("A", "Atlas", &[]),
        paper("B", "Bridges", &[name, qualified, "t:atlas", "atlas"]),
        LibraryObject::Collection(Collection {
            id: item("collection:BOOK0001"),
            name: "Thesis".into(),
            parent: None,
            items: vec![item("A")],
        }),
    ])
    .unwrap();
    let engine = Engine::from_snapshot(std::sync::Arc::new(snapshot));
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "in:th");
    let chosen = act(
        &mut picker,
        &engine,
        json!({"intent":"complete-scope","shown":shown.revision,"index":0}),
    );
    assert_eq!(titles(&chosen), [(item("A"), "Atlas".to_owned())]);
    for query in [name, qualified, "t:atlas"] {
        assert_eq!(
            titles(&typed(&mut picker, &engine, query)),
            [(item("A"), "Atlas".to_owned())]
        );
    }
    assert_eq!(
        titles(&typed(&mut picker, &engine, "atlas")),
        [(item("B"), "Bridges".to_owned())]
    );
}

#[test]
fn places_with_the_same_name_are_offered_apart_and_each_finds_its_own() {
    use ibis_core::contract::Collection;
    let dir = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for folder in ["One", "Two"] {
        let file = dir.path().join(folder).join("refs.csljson");
        std::fs::create_dir(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            format!(r#"[{{"id":"vale","type":"book","title":"Lantern {folder}"}}]"#),
        )
        .unwrap();
        files.push(file);
    }
    let item = |key: &str| ItemRef {
        library: LibraryId::new("invented").unwrap(),
        key: key.into(),
    };
    let collection = |key: &str, parent: Option<&str>, name: &str| {
        LibraryObject::Collection(Collection {
            id: item(&format!("collection:{key}")),
            parent: parent.map(|key| item(&format!("collection:{key}"))),
            name: name.into(),
            items: vec![],
        })
    };
    let snapshot = Snapshot::new(vec![
        collection("THESIS01", None, "Thesis"),
        collection("GRANT001", None, "Grant"),
        collection("DRAFTS01", Some("THESIS01"), "Drafts"),
        collection("DRAFTS02", Some("GRANT001"), "Drafts"),
        collection("DRAFTS03", None, "Drafts"),
        collection("OLD00001", Some("DRAFTS01"), "Old"),
        collection("OLD00002", Some("DRAFTS02"), "Old"),
    ])
    .unwrap();
    let engine = Engine::from_snapshot(std::sync::Arc::new(snapshot)).without_file_watches();
    let ids: Vec<_> = files
        .iter()
        .map(|file| engine.open_file_id(file, &Cancellation::default()).unwrap())
        .collect();
    let mut picker = session(&engine, "apa");
    let mut offered = |query: &str| {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let choices = state.screen.scope_suggestions.unwrap();
        choices
            .into_iter()
            .map(|choice| (choice.label, choice.query))
            .collect::<Vec<_>>()
    };
    let choice = |label: &str, query: String| (label.to_owned(), query);
    assert_eq!(
        offered("in:dra"),
        [
            choice("Drafts (Thesis)", r#"in:"invented/DRAFTS01" "#.into()),
            choice("Drafts (Grant)", r#"in:"invented/DRAFTS02" "#.into()),
            choice("Drafts (Library)", r#"in:"invented/DRAFTS03" "#.into()),
        ]
    );
    // The collections around them are called the same too.
    assert_eq!(
        offered("in:old"),
        [
            choice("Old (Library / Thesis / Drafts)", r#"in:"invented/OLD00001" "#.into()),
            choice("Old (Library / Grant / Drafts)", r#"in:"invented/OLD00002" "#.into()),
        ]
    );
    let mut files = offered("lib:refs");
    files.sort();
    assert_eq!(
        files,
        [
            choice("refs.csljson (One)", format!(r#"lib:"{}" "#, ids[0].as_str())),
            choice("refs.csljson (Two)", format!(r#"lib:"{}" "#, ids[1].as_str())),
        ]
    );
}

#[test]
fn filter_chips_remove_the_exact_token_and_sort_keeps_the_citation_choice() {
    let (_dir, engine) = library(vec![
        json!({"id":"new","type":"book","title":"Invented Lantern New","author":[{"family":"Vale","given":"Mira"}],
            "issued":{"date-parts":[[2025]]},"date-added":"2024-01-01"}),
        json!({"id":"old","type":"book","title":"Invented Lantern Old","author":[{"family":"Vale","given":"Mira"}],
            "issued":{"date-parts":[[2020]]},"date-added":"2025-01-01"}),
    ]);
    let mut picker = session(&engine, "apa");
    let query = r#"author:"Mira Vale" lantern type:book "#;
    let filtered = act(&mut picker, &engine, json!({"intent":"type","query":query}));
    assert_eq!(filtered.screen.filters.len(), 2);
    let start = filtered.screen.filters[0].start;
    let stale = act(
        &mut picker,
        &engine,
        json!({"intent":"remove-filter","query":"other","start":start}),
    );
    assert_eq!(stale.query, query);
    let removed = act(
        &mut picker,
        &engine,
        json!({"intent":"remove-filter","query":query,"start":start}),
    );
    assert_eq!(removed.query, "lantern type:book ");
    assert_eq!(removed.screen.filters.len(), 1);
    let year = act(&mut picker, &engine, json!({"intent":"sort","sort":"year"}));
    let first = &year.screen.sections[0].rows[0].id;
    assert!(year.screen.sections[0].rows[0].title.ends_with("New"));
    let chosen = act(&mut picker, &engine, json!({"intent":"highlight","item":first}));
    let added = act(&mut picker, &engine, json!({"intent":"sort","sort":"date-added"}));
    assert!(added.screen.sections[0].rows[0].title.ends_with("Old"));
    assert_eq!(added.highlight, chosen.highlight);
    assert!(added.citation_decided);

    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"sort","sort":"year"}));
    let year = typed(&mut picker, &engine, "lantern, p. 23");
    let added = act(&mut picker, &engine, json!({"intent":"sort","sort":"date-added"}));
    assert_ne!(year.highlight, added.highlight);
    assert_eq!(added.highlight.as_ref(), Some(&added.screen.sections[0].rows[0].id));
    assert_eq!(added.citation[0].details.locator.as_ref().unwrap().value, "23");
}

#[test]
fn references_with_the_same_commands_share_one_menu() {
    let (_dir, engine) = library(vec![
        json!({"id":"vale", "title":"Imaginary lanterns", "type":"article-journal",
        "DOI":"10.5555/invented.1?#", "author":[{"family":"Vale","given":"Mira"}]}),
        json!({"id":"fen", "title":"Imaginary harbours", "type":"article-journal",
        "DOI":"10.5555/invented.2", "author":[{"family":"Fen","given":"Ada"}]}),
        json!({"id":"orr", "title":"Imaginary bridges", "type":"article-journal",
        "author":[{"family":"Orr","given":"Ida"}]}),
    ]);
    let mut picker = session(&engine, "pandoc");
    let shown = act(&mut picker, &engine, json!({"intent":"type", "query":"imaginary"}));
    let other = shown.screen.references().find(|r| r.id.key == "record:orr").unwrap();
    let shown = act(&mut picker, &engine, json!({"intent":"highlight", "item":other.id}));
    let menus = &shown.screen.row_menus;
    let keys = |menu: &PickerRowMenu| {
        let mut keys: Vec<_> = menu.items.iter().map(|item| item.key.clone()).collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(menus.len(), 2);
    let with_doi = menus.iter().find(|menu| menu.items.len() == 2).unwrap();
    assert_eq!(keys(with_doi), ["record:fen", "record:vale"]);
    let without = menus.iter().find(|menu| menu.items.len() == 1).unwrap();
    assert!(
        with_doi
            .groups
            .iter()
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::CopyDoi)
    );
    assert!(
        !without
            .groups
            .iter()
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::CopyDoi)
    );
}

#[test]
fn picker_highlights_follow_the_menu_row_even_when_another_reference_is_selected() {
    let server = crate::service::sources::zotero_fixture::Server::with_pdfs(2);
    // The server deliberately returns both papers' marks for either attachment.
    *server.highlight.lock().unwrap() = Some(json!([
        {"key":"ANNO0001","itemType":"annotation","parentItem":"PDF00000","annotationType":"highlight",
         "annotationText":"Brass lanterns.","annotationComment":"First claim","annotationPageLabel":"12"},
        {"key":"ANNO0002","itemType":"annotation","parentItem":"PDF00001","annotationType":"underline",
         "annotationText":"Azure glaciers."},
        {"key":"ANNO0003","itemType":"annotation","parentItem":"PDF00001","annotationType":"note",
         "annotationComment":"Separate note"}
    ]));
    let engine = Engine::with_zotero_port(server.port).unwrap();
    engine
        .dispatch(
            crate::Method::Libraries,
            &json!({"action":"open-zotero"}),
            &Cancellation::default(),
        )
        .unwrap();
    let mut opening = ready_library();
    opening.library.as_mut().unwrap().kind = LibraryKind::Zotero;
    let mut picker = PickerSession::default();
    picker.open(&engine, opening, scope("apa"), vec![], Language::English, None);
    let shown = typed(&mut picker, &engine, "Atlas");
    let row = |title: &str| shown.screen.references().find(|r| r.title == title).unwrap();
    let first = row("Atlas REF00000");
    let second = row("Atlas REF00001");
    assert!(shown.screen.row_menus.iter().any(|menu| {
        menu.items.contains(&second.id)
            && menu
                .groups
                .iter()
                .flat_map(|group| &group.commands)
                .any(|command| command.id == PickerRowAction::Highlights)
    }));
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.contains("/children?itemType=annotation"))
    );
    let mut show = |row: &PickerRow| {
        let reply = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item: row.id.clone(),
                    action: PickerRowAction::Highlights,
                },
            )
            .unwrap();
        assert_eq!(reply.highlight, shown.highlight);
        assert_eq!(reply.query, shown.query);
        assert_eq!(reply.citation.len(), shown.citation.len());
        for (before, after) in shown.citation.iter().zip(&reply.citation) {
            assert_eq!(before.row.id, after.row.id);
            assert!(before.details == after.details && before.added == after.added);
        }
        let Some(PickerEffect::Highlights { value }) = reply.effect else {
            panic!()
        };
        assert_eq!(value.reference, row.title);
        value
    };
    let other = show(second);
    assert_eq!(other.message, None);
    assert_eq!(
        other.marks,
        [PickerHighlight {
            page: None,
            quote: "Azure glaciers.".into(),
            comment: None
        }]
    );
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.contains("PDF00000/children?itemType=annotation"))
    );
    let own = show(first);
    assert_eq!(own.marks.len(), 1);
    assert_eq!(own.marks[0].quote, "Brass lanterns.");
    assert_eq!(own.marks[0].comment.as_deref(), Some("First claim"));
    assert!(own.marks[0].page.as_ref().unwrap().contains("12"));
    let mut stale = first.clone();
    stale.cite = Fingerprint::of_bytes(b"replaced");
    let unavailable = engine.picker_highlights(&stale, Language::English, &Cancellation::default());
    assert!(unavailable.marks.is_empty() && unavailable.message.is_some());
    *server.highlight.lock().unwrap() = None;
    let empty = show(second);
    assert!(empty.marks.is_empty() && empty.message.is_some());
    assert_ne!(empty.message, unavailable.message);
    server
        .malformed_response
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(show(first), unavailable);
    drop(server);
    assert_eq!(show(first), unavailable);
    assert!(typed(&mut picker, &engine, "Atlas").effect.is_none());
}

#[test]
fn picker_highlights_are_not_offered_or_accepted_for_file_rows() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "lanterns");
    assert!(
        !shown
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::Highlights)
    );
    assert!(
        picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item: shown.highlight.unwrap(),
                    action: PickerRowAction::Highlights,
                }
            )
            .is_err()
    );
}

#[test]
fn the_opening_key_opens_the_pdf_else_the_link_and_says_when_there_is_neither() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    std::fs::write(dir.path().join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(
        &path,
        "@book{atlas,title={Invented atlas},file={atlas.pdf}}
        @book{tides,title={Imaginary tides},url={https://example.org/tides},file={moved.pdf}}
        @book{reef,title={Pretend reef}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "pandoc");
    let mut open = |query: &str| {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let state = act(&mut picker, &engine, json!({"intent":"open-reference"}));
        assert_eq!(state.query, query);
        assert!(state.citation.iter().all(|entry| !entry.added), "opening cites nothing");
        (state.effect, state.screen.notice.map(|notice| notice.text))
    };
    assert!(matches!(
        open("atlas").0,
        Some(PickerEffect::Preview { printed: None, .. })
    ));
    assert!(matches!(open("atlas p. 12").0, Some(PickerEffect::Preview { printed: Some(page), .. }) if page == "12"));
    assert!(matches!(open("tides").0, Some(PickerEffect::Open { uri, .. }) if uri == "https://example.org/tides"));
    let (effect, said) = open("reef");
    assert!(effect.is_none());
    assert!(said.unwrap().contains("find a file or link"));
    assert!(open("no such paper").0.is_none());
}

#[test]
fn quick_look_follows_the_reference_from_results_to_shelf_and_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    std::fs::write(dir.path().join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(&path, "@book{atlas,title={Invented atlas},file={atlas.pdf}}").unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
    let item = state.highlight.clone().unwrap();
    let shelf = act(&mut picker, &engine, json!({"intent":"add"}));
    for screen in [state.screen, shelf.screen] {
        assert!(
            screen
                .actions
                .iter()
                .any(|a| a.id == PickerActionId::QuickLookPdf && a.enabled)
        );
        assert!(screen.row_menus.iter().any(|menu| {
            menu.items.contains(&item)
                && menu
                    .groups
                    .iter()
                    .flat_map(|group| &group.commands)
                    .any(|command| command.id == PickerRowAction::QuickLookPdf)
        }));
    }
    let effect = picker
        .act(
            &engine,
            PickerIntent::RowAction {
                action: PickerRowAction::QuickLookPdf,
                item,
            },
        )
        .unwrap()
        .effect;
    assert!(
        matches!(&effect, Some(PickerEffect::QuickLook { uris }) if uris.len() == 1 && uris[0].ends_with("/atlas.pdf"))
    );
    let palette = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let command = palette
        .screen
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|row| row.command == Some(PickerActionId::QuickLookPdf))
        .unwrap();
    let run = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"clicked":command.id}),
    );
    assert_eq!(run.effect, effect);
    let palette = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let shortcut = palette
        .screen
        .actions
        .into_iter()
        .find(|action| action.id == PickerActionId::QuickLookPdf)
        .unwrap();
    assert_eq!(picker.act(&engine, *shortcut.intent.unwrap()).unwrap().effect, effect);
}

#[test]
fn open_reference_resolves_a_pasted_identifier_without_a_library_hit_or_online_lookup() {
    let (_dir, engine) = two_books();
    for (query, uri) in [
        ("RFC 999999", Some("https://www.rfc-editor.org/rfc/rfc999999.html")),
        ("10.5555/a+b?#", Some("https://doi.org/10.5555/a%2Bb%3F%23")),
        ("PMID:009876543", Some("https://pubmed.ncbi.nlm.nih.gov/9876543/")),
        ("9876543", Some("https://pubmed.ncbi.nlm.nih.gov/9876543/")),
        ("arXiv:2601.98765v3", Some("https://arxiv.org/abs/2601.98765v3")),
        (
            "ISBN 978-0-0000-0042-2",
            Some("https://openlibrary.org/isbn/9780000000422"),
        ),
        (
            "Northwind v. Tides, 123 F.3d 456 (9th Cir. 1999)",
            Some("https://www.courtlistener.com/?type=o&q=%22123+F.3d+456%22"),
        ),
        (
            "987 U.S. 654",
            Some("https://www.courtlistener.com/?type=o&q=%22987+U.S.+654%22"),
        ),
        ("https://atlas.example/a+b#map", Some("https://atlas.example/a+b#map")),
        (
            "www.arxiv.org/abs/2601.98765v3.",
            Some("https://arxiv.org/abs/2601.98765v3"),
        ),
        ("www.atlas.example/9876543", Some("https://www.atlas.example/9876543")),
        ("www.atlas.local/9876543", None),
        ("http://localhost/private", None),
        ("https://reader:pass@atlas.example/private", None),
        ("https://192.168.1.2/private", None),
        ("file:///invented/private.pdf", None),
        ("ISBN 978-0-0000-0042-3", None),
        ("Northwind v. Tides", None),
        ("123 My Notes 456", None),
        ("Northwind v. , 123 F.3d 456", None),
        ("Northwind v. Tides, 123 F.3d 456\n(1999)", None),
        ("123 F.3d 456 &private", None),
        ("123 F.3d 0", None),
        ("invented unmatched title", None),
    ] {
        let mut picker = session(&engine, "pandoc");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert!(typed.effect.is_none() && typed.deliver.is_none(), "{query}");
        let shortcut = typed
            .screen
            .actions
            .into_iter()
            .find(|action| action.id == PickerActionId::OpenReference)
            .and_then(|action| action.intent);
        assert_eq!(shortcut.is_some(), uri.is_some(), "{query}");
        let expected = uri.map(|uri| PickerEffect::Open {
            uri: uri.into(),
            page: None,
        });
        if let Some(intent) = shortcut {
            assert_eq!(picker.act(&engine, *intent).unwrap().effect, expected, "{query}");
        }
        let state = commands(&mut picker, &engine, "open reference");
        assert!(state.effect.is_none(), "{query}");
        assert_eq!(
            // The Mac's own Open "references.bib" also matches these words.
            state
                .palette
                .unwrap()
                .action
                .filter(|id| *id == PickerActionId::OpenReference),
            uri.map(|_| PickerActionId::OpenReference),
            "{query}"
        );
        if uri.is_some() {
            let state = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
            assert_eq!(state.query, query);
            assert_eq!(state.effect, expected, "{query}");
        }
    }
}

#[test]
fn open_reference_uses_the_saved_case_reporter_only_when_the_record_has_no_link() {
    let (_dir, engine) = library(vec![
        json!({"id":"north","title":"Northwind v. Tides","type":"legal_case",
            "volume":"123","container-title":"F. Supp. 3d","page":"456"}),
        json!({"id":"east","title":"Eastwind v. Waves","type":"legal_case",
            "volume":"234","container-title":"U.S.","page":"567","URL":"https://court.example/opinion"}),
        json!({"id":"west","title":"Westwind v. Seas","type":"legal_case",
            "volume":"345","container-title":"U.S. &notes","page":"678"}),
    ]);
    let mut picker = session(&engine, "pandoc");
    let mut open = |query: &str| {
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert!(typed.highlight.is_some() && typed.effect.is_none());
        act(&mut picker, &engine, json!({"intent":"open-reference"})).effect
    };
    assert_eq!(
        open("Northwind"),
        Some(PickerEffect::Open {
            uri: "https://www.courtlistener.com/?type=o&q=%22123+F.+Supp.+3d+456%22".into(),
            page: None,
        })
    );
    assert!(matches!(open("Eastwind"), Some(PickerEffect::Open { uri, .. }) if uri == "https://court.example/opinion"));
    assert!(open("Westwind").is_none());
}

#[test]
fn copy_ai_question_uses_only_the_selected_works_bibliographic_fields() {
    let (dir, engine) = library(vec![json!({
        "id":"private-id", "type":"article-journal", "citation-key":"vale2024",
        "title":"Lanterns and \"light\"", "author":[{"family":"Vale","given":"Mira"}],
        "issued":{"date-parts":[[2024]]}, "DOI":"10.5555/lanterns",
        "container-title":"Invented Journal", "URL":"https://example.org/private-locator",
        "note":"private-note", "annote":"private-annotation", "abstract":"private-abstract"
    })]);
    let mut picker = session(&engine, "pandoc");
    let shown = typed(&mut picker, &engine, "lanterns");
    let menu = &shown.screen.row_menus[0];
    let copy = menu
        .groups
        .iter()
        .find(|group| group.commands.iter().any(|c| c.id == PickerRowAction::CopyEntry))
        .unwrap();
    assert!(
        copy.commands
            .iter()
            .any(|c| c.id == PickerRowAction::CopyAiQuestion && c.label == "Copy AI Question")
    );
    let intent = || PickerIntent::RowAction {
        item: menu.items[0].clone(),
        action: PickerRowAction::CopyAiQuestion,
    };
    let result = picker.act(&engine, intent()).unwrap();
    assert!(result.deliver.is_none());
    let Some(PickerEffect::Copy { text }) = result.effect else {
        panic!("expected plain text")
    };
    assert!(text.contains('?') && text.contains("Ibis") && !text.contains("private"));
    let data = text.lines().find(|line| line.starts_with('{')).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data).unwrap(),
        json!({
            "title":"Lanterns and \"light\"", "authors":["Mira Vale"], "year":"2024",
            "venue":"Invented Journal", "doi":"10.5555/lanterns", "citekey":"vale2024"
        })
    );

    // The same source id now names a different work, before the picker refreshes.
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, r#"[{"id":"private-id","type":"book","title":"Other lanterns"}]"#).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    assert!(picker.act(&engine, intent()).is_err());
}

#[test]
fn ai_question_requires_one_current_reference_with_a_shareable_identity() {
    let (_dir, engine) = library(vec![
        json!({"id":"one","type":"book","title":"Imaginary lanterns"}),
        json!({"id":"two","type":"book","title":"Imaginary bridges"}),
        json!({"id":"secret","type":"book","title":"/Users/Invented/Private.pdf","author":[{"family":"Vale"}]}),
        json!({"id":"hidden","type":"book","citation-key":"C:\\Private\\Book.pdf","DOI":"10.5555/harbours",
            "author":[{"family":"Reed"}]}),
    ]);
    let mut picker = session(&engine, "apa");
    let offers = |state: &PickerState| {
        state
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::CopyAiQuestion)
    };
    let found = typed(&mut picker, &engine, "imaginary");
    let first = choose(&mut picker, &engine, &found, "Imaginary lanterns");
    assert!(offers(&first));
    let intent = |state: &PickerState| PickerIntent::RowAction {
        item: state.highlight.clone().unwrap(),
        action: PickerRowAction::CopyAiQuestion,
    };
    let second = choose(&mut picker, &engine, &first, "Imaginary bridges");
    assert!(offers(&second));
    assert!(picker.act(&engine, intent(&first)).is_err());
    let both = typed(&mut picker, &engine, "lanterns; bridges");
    assert_eq!(both.citation.len(), 2);
    assert!(!offers(&both));
    assert!(picker.act(&engine, intent(&second)).is_err());
    let private = typed(&mut picker, &engine, "vale");
    assert!(!offers(&private));
    assert!(picker.act(&engine, intent(&private)).is_err());
    let doi = typed(&mut picker, &engine, "reed");
    assert!(offers(&doi));
    assert!(matches!(
        picker.act(&engine, intent(&doi)).unwrap().effect,
        Some(PickerEffect::Copy { text }) if text.contains("10.5555/harbours") && !text.contains("Private")
    ));
}

#[test]
fn opening_a_recording_at_a_timestamp_needs_an_explicit_current_row_action() {
    let original = "https://www.youtube.com/watch?v=coast&list=sea&t=9s#notes";
    let (_dir, engine) = library(vec![
        json!({"id":"coast","title":"Coastcast","type":"broadcast","URL":original}),
        json!({"id":"marsh","title":"Marshcast","type":"song","URL":"https://example.org/marsh"}),
        json!({"id":"field","title":"Fieldbook","type":"book","URL":original}),
    ]);
    let mut picker = session(&engine, "apa");
    let offered = |state: &PickerState| {
        state
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::OpenAtTimestamp)
    };
    let intent = |state: &PickerState, action| PickerIntent::RowAction {
        item: state.highlight.clone().unwrap(),
        action,
    };
    let shown = typed(&mut picker, &engine, "Coastcast 12:34");
    assert!(shown.effect.is_none() && offered(&shown));
    assert!(
        shown
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::OpenAtTimestamp && command.label == "Open at 12:34")
    );
    assert!(
        shown
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::CopyAtTimestamp && command.label == "Copy Link at 12:34")
    );
    let copied = picker
        .act(&engine, intent(&shown, PickerRowAction::CopyAtTimestamp))
        .unwrap();
    assert!(matches!(copied.effect, Some(PickerEffect::Copy { text })
        if text == "https://www.youtube.com/watch?v=coast&t=754s"));
    assert_eq!(copied.citation[0].details.locator, shown.citation[0].details.locator);
    let plain = picker.act(&engine, intent(&shown, PickerRowAction::CopyLink)).unwrap();
    assert!(matches!(plain.effect, Some(PickerEffect::Copy { text }) if text == original));
    let seek = || intent(&shown, PickerRowAction::OpenAtTimestamp);
    let opened = picker.act(&engine, seek()).unwrap();
    assert!(matches!(opened.effect, Some(PickerEffect::Open { uri, page: None })
        if uri == "https://www.youtube.com/watch?v=coast&list=sea&t=754s#notes"));
    assert_eq!(opened.citation[0].details.locator, shown.citation[0].details.locator);
    let normal = picker.act(&engine, intent(&shown, PickerRowAction::OpenLink)).unwrap();
    assert!(matches!(normal.effect, Some(PickerEffect::Open { uri, page: None }) if uri == original));

    for query in [
        "Coastcast",
        "Coastcast p. 12",
        "Coastcast time 1:02-1:04",
        "Marshcast 1:02",
        "Fieldbook time 1:02",
    ] {
        let state = typed(&mut picker, &engine, query);
        assert!(
            picker
                .act(&engine, intent(&state, PickerRowAction::CopyAtTimestamp))
                .is_err(),
            "{query}"
        );
        assert!(state.effect.is_none() && !offered(&state), "{query}");
        assert!(
            picker
                .act(&engine, intent(&state, PickerRowAction::OpenAtTimestamp))
                .is_err(),
            "{query}"
        );
    }
}

#[test]
fn a_playlist_can_open_but_has_no_shareable_recording_time() {
    let (_dir, engine) = library(vec![json!({
        "id":"series","title":"Coastcast","type":"broadcast",
        "URL":"https://www.youtube.com/embed/videoseries?list=private"
    })]);
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "Coastcast 12:34");
    let offered = |action| {
        shown
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == action)
    };
    assert!(offered(PickerRowAction::OpenAtTimestamp));
    assert!(!offered(PickerRowAction::CopyAtTimestamp));
    let copy = PickerIntent::RowAction {
        item: shown.highlight.unwrap(),
        action: PickerRowAction::CopyAtTimestamp,
    };
    assert!(picker.act(&engine, copy).is_err());
}

#[test]
fn recording_menu_rejects_repeated_and_changed_recordings() {
    let film =
        |id: &str| json!({"id":"film","type":"broadcast","title":"Coastcast","URL":format!("https://youtu.be/{id}")});
    let (dir, engine) = library(vec![film("first")]);
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "Coastcast 1:23");
    let seek = |action| PickerIntent::RowAction {
        item: shown.highlight.clone().unwrap(),
        action,
    };
    let added = act(&mut picker, &engine, json!({"intent":"add"}));
    let occurrence = added.citation[0].edit_target.occurrence.unwrap();
    let repeated = act(&mut picker, &engine, json!({"intent":"repeat","occurrence":occurrence}));
    assert_eq!(repeated.citation.len(), 2);
    assert!(
        !repeated
            .screen
            .row_menus
            .iter()
            .flat_map(|menu| &menu.groups)
            .flat_map(|group| &group.commands)
            .any(|command| command.id == PickerRowAction::OpenAtTimestamp)
    );
    for action in [PickerRowAction::OpenAtTimestamp, PickerRowAction::CopyAtTimestamp] {
        assert!(picker.act(&engine, seek(action)).is_err());
    }

    let mut current = session(&engine, "apa");
    let original = typed(&mut current, &engine, "Coastcast 1:23");
    assert_eq!(original.highlight, shown.highlight);
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, serde_json::to_vec(&[film("other")]).unwrap()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    for action in [PickerRowAction::OpenAtTimestamp, PickerRowAction::CopyAtTimestamp] {
        assert!(current.act(&engine, seek(action)).is_err());
    }
}

#[test]
fn reference_actions_copy_each_export_format_and_open_the_doi() {
    let (_dir, engine) = library(vec![
        json!({"id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns",
        "type":"article-journal", "DOI":"10.5555/invented.1?#", "author":[{"family":"Vale","given":"Mira"}],
        "issued":{"date-parts":[[2024]]}}),
    ]);
    let mut picker = session(&engine, "pandoc");
    let shown = act(&mut picker, &engine, json!({"intent":"type", "query":"lanterns"}));
    let menu = &shown.screen.row_menus[0];
    assert_eq!(menu.groups.len(), 2, "a work without files has no Files submenu");
    let offered: Vec<_> = menu
        .groups
        .iter()
        .flat_map(|group| &group.commands)
        .map(|command| command.id)
        .collect();
    for action in [
        PickerRowAction::CopyRis,
        PickerRowAction::CopyCslJson,
        PickerRowAction::OpenLink,
    ] {
        assert!(offered.contains(&action));
    }
    // No PDF, no Zotero, and the library is not a .bib file BibDesk opens.
    for action in [
        PickerRowAction::QuickLookPdf,
        PickerRowAction::OpenPdfInZotero,
        PickerRowAction::RevealPdf,
        PickerRowAction::ShowInBibdesk,
    ] {
        assert!(!offered.contains(&action));
    }
    let mut run = |action| {
        let intent = PickerIntent::RowAction {
            item: menu.items[0].clone(),
            action,
        };
        match picker.act(&engine, intent).unwrap().effect {
            Some(PickerEffect::Copy { text } | PickerEffect::Open { uri: text, .. }) => text,
            _ => panic!("no effect"),
        }
    };
    assert!(run(PickerRowAction::CopyRis).starts_with("TY  - JOUR"));
    assert!(run(PickerRowAction::CopyCslJson).contains("\"citation-key\": \"vale2024\""));
    assert_eq!(
        run(PickerRowAction::OpenLink),
        "https://doi.org/10.5555/invented.1%3F%23"
    );
    let no_entry = picker
        .act(
            &engine,
            PickerIntent::RowAction {
                item: menu.items[0].clone(),
                action: PickerRowAction::CopyEntry,
            },
        )
        .unwrap();
    assert!(no_entry.effect.is_none());
    assert!(no_entry.screen.notice.is_some());
    act(&mut picker, &engine, json!({"intent":"use-format","id":"nature"}));
    // The reference keeps its italics, unless settings ask for plain text.
    for plain in [false, true] {
        picker.set_choices(
            &engine,
            PickerChoices {
                plain_references: plain,
                ..Default::default()
            },
        );
        let intent = PickerIntent::RowAction {
            item: menu.items[0].clone(),
            action: PickerRowAction::CopyEntry,
        };
        let Some(PickerEffect::CopyCitation { content }) = picker.act(&engine, intent).unwrap().effect else {
            panic!("no copy");
        };
        assert!(content.text.contains("lanterns"));
        assert_eq!(content.html.is_none(), plain);
        assert_eq!(content.rtf.is_none(), plain);
    }
    let shelf = act(&mut picker, &engine, json!({"intent":"add"}));
    let commands = commands(&mut picker, &engine, "open reference");
    let result = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"seen":commands.highlight}),
    );
    assert_eq!(
        result.effect,
        Some(PickerEffect::Open {
            uri: "https://doi.org/10.5555/invented.1%3F%23".into(),
            page: None
        })
    );
    for id in [PickerActionId::RetractionCheck, PickerActionId::FindFreeCopy] {
        assert!(shelf.screen.actions.iter().any(|a| a.id == id && a.enabled));
    }
}

#[test]
fn flagged_rows_name_the_notice_before_a_dead_link_and_open_it() {
    crate::resting::wake();
    use crate::online::{LinkStatus, UpdateKind, WorkUpdate, status};
    let capture = "https://web.archive.org/web/20250102030405/https://example.org/harbours";
    let (dir, engine) = library(vec![
        json!({"id":"vale", "title":"Invented tides", "type":"article-journal", "DOI":"10.5555/Invented.1",
            "URL":"https://example.org/tides"}),
        json!({"id":"fen", "title":"Invented harbours", "type":"webpage", "URL":"https://example.org/harbours"}),
    ]);
    let settings = dir.path().join("settings.json");
    let engine = engine.with_online_settings(settings.clone());
    status::update(&settings, |kept| {
        let entry = kept.dois.entry("10.5555/invented.1".into()).or_default();
        entry.retraction_checked = Some(status::now());
        entry.updates = [UpdateKind::Corrected, UpdateKind::Retracted]
            .map(|kind| WorkUpdate {
                kind,
                is_notice: false,
                related_doi: Some(format!("10.5555/notice.{kind:?}")),
            })
            .into();
        for (url, snapshot) in [("tides", None), ("harbours", Some(capture))] {
            let link = kept.links.entry(format!("https://example.org/{url}")).or_default();
            link.checked = Some(status::now());
            link.status = Some(LinkStatus::Dead);
            link.snapshot_url = snapshot.map(str::to_owned);
        }
    });
    let mut picker = session(&engine, "pandoc");
    let shown = act(&mut picker, &engine, json!({"intent":"type", "query":"invented"}));
    let rows = &shown.screen.sections[0].rows;
    let flag = |title: &str| {
        rows.iter()
            .find(|row| row.title == title)
            .unwrap()
            .flag
            .clone()
            .unwrap()
    };
    let tides = flag("Invented tides");
    assert!(tides.kind == PickerRowFlagKind::Retraction && tides.title == "Retracted");
    assert_eq!(tides.action.unwrap().label, "Open Notice");
    let harbours = flag("Invented harbours");
    assert!(harbours.kind == PickerRowFlagKind::DeadLink);
    assert_eq!(harbours.action.unwrap().label, "Open Archived Copy");
    let mut open = |title: &str| {
        let item = rows.iter().find(|row| row.title == title).unwrap().id.clone();
        let intent = PickerIntent::RowAction {
            item,
            action: PickerRowAction::OpenFlagged,
        };
        match picker.act(&engine, intent).unwrap().effect {
            Some(PickerEffect::Open { uri, .. }) => uri,
            _ => panic!("no page opened"),
        }
    };
    assert_eq!(open("Invented tides"), "https://doi.org/10.5555/notice.Retracted");
    assert_eq!(open("Invented harbours"), capture);
}

#[test]
fn zoteros_retraction_mark_flags_a_row_offline_and_crossref_wins() {
    use crate::online::{UpdateKind, WorkUpdate, status};
    let mut csl = serde_json::Map::new();
    csl.insert("title".into(), json!("Invented tides"));
    csl.insert("DOI".into(), json!("10.5555/Invented.1"));
    let record = ibis_core::contract::Record {
        id: ItemRef {
            library: ibis_core::contract::LibraryId::digest(b"invented zotero library"),
            key: "SYNTH001".into(),
        },
        added_at: None,
        csl: csl.into(),
        citation_keys: Vec::new(),
        aliases: Vec::new(),
        warnings: Vec::new(),
        identifiers: Vec::new(),
    };
    let mut unfinished = record.clone();
    unfinished.csl.insert("title".into(), json!("10.5555/Invented.1"));
    assert_eq!(
        super::flag(None, &unfinished, false, Language::English)
            .unwrap()
            .0
            .title,
        "Unfinished reference"
    );
    // No online check at all: Zotero's mark alone flags the row.
    let (flag, page) = super::flag(None, &record, true, Language::English).unwrap();
    assert!(flag.kind == PickerRowFlagKind::Retraction && flag.title == "Retracted");
    assert_eq!(
        flag.line,
        "Zotero marks this work as retracted. Read the notice before citing."
    );
    assert_eq!(flag.action.unwrap().label, "Open DOI");
    assert_eq!(page.as_deref(), Some("https://doi.org/10.5555/invented.1"));
    assert!(super::flag(None, &record, false, Language::English).is_none());
    // A recent Crossref answer names the notice, so it wins.
    let mut kept = status::Status::default();
    let entry = kept.dois.entry("10.5555/invented.1".into()).or_default();
    entry.retraction_checked = Some(status::now());
    entry.updates = vec![WorkUpdate {
        kind: UpdateKind::Retracted,
        is_notice: false,
        related_doi: Some("10.5555/notice".into()),
    }];
    let (flag, page) = super::flag(Some(&kept), &record, true, Language::English).unwrap();
    assert!(flag.line.starts_with("Crossref"));
    assert_eq!(page.as_deref(), Some("https://doi.org/10.5555/notice"));
    kept.dois
        .get_mut("10.5555/invented.1")
        .unwrap()
        .updates
        .push(WorkUpdate {
            kind: UpdateKind::Reinstated,
            is_notice: false,
            related_doi: None,
        });
    assert!(super::flag(Some(&kept), &record, false, Language::English).is_none());
}

#[test]
fn a_term_that_also_names_the_type_is_explained_by_the_other_field() {
    use ibis_core::search::MatchField::{Container, ItemType};
    let english = Language::default();
    let said = |matched: &[ibis_core::search::MatchField]| {
        super::match_reasons(matched, None, false, None, false, None, english)
    };
    assert_eq!(said(&[ItemType, Container]), ["Matched in the journal or book"]);
    assert_eq!(said(&[ItemType]), ["Matched in the reference type"]);
}

#[test]
fn word_rows_only_act_on_the_current_result_without_changing_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    std::fs::write(dir.path().join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(
        &path,
        r#"@book{vale,title={Invented Atlas},author={Vale, Ada},year={2025},file={atlas.pdf}}
        @book{fen,title={Invented Bridges},author={Fen, Rowan},year={2026}}"#,
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    act(
        &mut picker,
        &engine,
        json!({"intent":"presentation","presentation":{"word_pane":true}}),
    );
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let vale = state.highlight.unwrap();
    assert!(
        state.screen.row_menus[0]
            .groups
            .iter()
            .flat_map(|group| &group.commands)
            .map(|cmd| cmd.id)
            .eq([PickerRowAction::CopyCitation, PickerRowAction::OpenPdf])
    );
    let open = act(
        &mut picker,
        &engine,
        json!({"intent":"row-action","item":vale,"action":"open-pdf"}),
    );
    assert!(matches!(open.effect, Some(PickerEffect::Open {uri, page:None}) if uri.ends_with("/atlas.pdf")));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let fen = state.highlight.unwrap();
    let menu = state
        .screen
        .row_menus
        .iter()
        .find(|menu| menu.items.contains(&fen))
        .unwrap();
    assert!(
        menu.groups
            .iter()
            .flat_map(|group| &group.commands)
            .map(|cmd| cmd.id)
            .eq([PickerRowAction::CopyCitation])
    );
    let mut run = |item, action| picker.act(&engine, PickerIntent::RowAction { item, action });
    assert!(run(vale.clone(), PickerRowAction::CopyCitation).is_err());
    assert!(run(fen.clone(), PickerRowAction::CopyKey).is_err());
    assert!(run(fen.clone(), PickerRowAction::OpenPdf).is_err());
    let copied = run(fen, PickerRowAction::CopyCitation).unwrap();
    assert!(
        matches!(copied.effect, Some(PickerEffect::CopyCitation {content}) if content.text.contains("Fen") && !content.text.contains("Vale"))
    );
    assert!(copied.citation.iter().any(|entry| entry.added && entry.row.id == vale));
}

#[test]
fn local_suggestions_are_unique_dismissible_and_leave_the_draft_intact() {
    let (_dir, engine) = library(vec![
        json!({"id":"vale","citation-key":"vale2024","title":"Imaginary lanterns","type":"book","DOI":"10.1234/lantern"}),
        json!({"id":"fen","citation-key":"fen2023","title":"Invented bridges","type":"book"}),
        json!({"id":"fan","citation-key":"fan2023","title":"Invented bridges","type":"book"}),
    ]);
    let mut picker = session(&engine, "pandoc");
    let suggest = |source: &str, text: &str| json!({"intent":"suggest","source":source,"text":text});
    for (source, text) in [
        ("clipboard", "@vale2024"),
        ("clipboard", r"C:\Invented\Imaginary lanterns.PDF"),
        ("browser", "https://doi.org/10.1234/lantern"),
    ] {
        let state = act(&mut picker, &engine, suggest(source, text));
        let card = state.suggestion.unwrap();
        assert_eq!(card.title, "Imaginary lanterns");
        assert!(!card.excerpt.contains("private"));
        assert!(
            act(&mut picker, &engine, json!({"intent":"dismiss-suggestion"}))
                .suggestion
                .is_none()
        );
        assert!(
            picker
                .act(&engine, PickerIntent::CiteSuggestion { offer: card.offer })
                .unwrap()
                .citation
                .is_empty()
        );
    }
    for text in ["Invented bridges", "https://example.invalid/unknown", ""] {
        assert!(
            act(&mut picker, &engine, suggest("clipboard", text))
                .suggestion
                .is_none()
        );
    }
    let fen = act(&mut picker, &engine, suggest("clipboard", "fen2023"))
        .suggestion
        .unwrap();
    picker
        .act(&engine, PickerIntent::CiteSuggestion { offer: fen.offer })
        .unwrap();
    let vale = act(&mut picker, &engine, suggest("clipboard", "vale2024"))
        .suggestion
        .unwrap();
    let state = picker
        .act(&engine, PickerIntent::CiteSuggestion { offer: vale.offer })
        .unwrap();
    assert_eq!(state.citation.iter().filter(|row| row.added).count(), 2);
    assert!(state.suggestion.is_none());
    assert!(state.deliver.is_none());
}

pub(super) fn reader_library() -> (tempfile::TempDir, Engine, crate::preview::PreviewSource, Fingerprint) {
    let dir = crate::test_support::scratch().unwrap();
    let bib = dir.path().join("references.bib");
    std::fs::write(&bib, "@book{vale,title={Imaginary lanterns},file={:first.pdf:PDF}}").unwrap();
    std::fs::write(dir.path().join("first.pdf"), b"%PDF-1.7\nfirst").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine.open_file_id(&bib, &cancel).unwrap();
    let target = crate::preview::PreviewTarget::Item {
        item: crate::request::ItemSelector::Key("vale".into()),
        attachment: None,
    };
    let (source, revision, _) = engine.preview_snapshot(target, &cancel).unwrap();
    (dir, engine, source, revision)
}

pub(super) fn reader_suggestion(
    picker: &mut PickerSession,
    engine: &Engine,
    reader: &PickerReaderPage,
) -> Option<PickerSuggestion> {
    let (send, received) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = send.send(());
    }));
    let offered = act(picker, engine, json!({"intent":"suggest-reader-page", "reader":reader}));
    assert!(offered.suggestion_pending && offered.suggestion.is_none());
    assert!(offered.citation.is_empty() && offered.deliver.is_none());
    received.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    picker.take_suggestion().unwrap().1
}

#[test]
fn reader_page_needs_a_link_and_only_cites_the_printed_label() {
    let (_dir, engine, source, revision) = reader_library();
    let mut picker = session(&engine, "pandoc");
    let by_title = json!({"intent":"suggest","source":"pdf","text":"Imaginary lanterns.pdf"});
    assert!(act(&mut picker, &engine, by_title).suggestion.is_none());
    for printed in [Some("ix"), None, Some("bad label")] {
        let mut picker = session(&engine, "pandoc");
        let reader = source.reader_page(&revision, 17, printed).unwrap();
        let card = reader_suggestion(&mut picker, &engine, &reader).unwrap();
        assert_eq!(card.item, source.reference);
        assert!(card.page.as_deref().unwrap().contains("17"));
        let added = picker
            .act(&engine, PickerIntent::CiteSuggestion { offer: card.offer })
            .unwrap();
        assert!(added.citation[0].added && added.deliver.is_none());
        let locator = added.citation[0].details.locator.as_ref();
        assert_eq!(
            locator.map(|l| l.value.as_str()),
            printed.filter(|label| *label == "ix")
        );
        assert_eq!(card.citation.unwrap(), added.screen.preview.unwrap().text);
        let next = source.reader_page(&revision, 18, Some("x")).unwrap();
        let staged = picker
            .act(&engine, PickerIntent::SuggestReaderPage { reader: next })
            .unwrap();
        assert!(!staged.suggestion_pending && staged.suggestion.is_none());
        assert_eq!(staged.citation[0].details.locator.as_ref(), locator);
    }
}

#[test]
fn reader_page_refuses_a_changed_pdf_before_offer_or_acceptance() {
    let (_dir, engine, source, revision) = reader_library();
    let reader = source.reader_page(&revision, 3, Some("42")).unwrap();
    let mut picker = session(&engine, "pandoc");
    let card = reader_suggestion(&mut picker, &engine, &reader).unwrap();
    std::fs::write(&source.path, b"%PDF-1.7\nother").unwrap();
    assert!(
        picker
            .act(&engine, PickerIntent::CiteSuggestion { offer: card.offer })
            .unwrap()
            .citation
            .is_empty()
    );
    assert!(reader_suggestion(&mut picker, &engine, &reader).is_none());
}

#[test]
fn reader_page_refuses_a_different_attachment_even_with_the_same_bytes() {
    let (dir, engine, source, revision) = reader_library();
    let reader = source.reader_page(&revision, 3, Some("42")).unwrap();
    let mut picker = session(&engine, "pandoc");
    std::fs::copy(&source.path, dir.path().join("second.pdf")).unwrap();
    let bib = dir.path().join("references.bib");
    std::fs::write(&bib, "@book{vale,title={Imaginary lanterns},file={:second.pdf:PDF}}").unwrap();
    engine.open_file_id(&bib, &Cancellation::default()).unwrap();
    assert!(engine.snapshot().unwrap().get(&reader.item).is_some());
    assert!(reader_suggestion(&mut picker, &engine, &reader).is_none());
}

#[test]
fn reader_page_keeps_its_label_and_library_together() {
    let (_dir, engine, source, revision) = reader_library();
    let mut reader = source.reader_page(&revision, 3, Some("42")).unwrap();
    let mut picker = session(&engine, "pandoc");
    reader.printed = Some("43".into());
    assert!(reader_suggestion(&mut picker, &engine, &reader).is_none());
    reader.printed = Some("42".into());
    reader.item.library = LibraryId::new("other").unwrap();
    assert!(reader_suggestion(&mut picker, &engine, &reader).is_none());
}

#[test]
fn a_staged_work_cannot_offer_a_different_clipboard_page() {
    let (_dir, engine) = library(vec![json!({
        "id":"vale","citation-key":"vale2024","title":"Lanterns","type":"book",
        "URL":"https://example.org/lantern.pdf"
    })]);
    let mut picker = session(&engine, "pandoc");
    let suggest = |page: u32| {
        json!({"intent":"suggest", "source":"clipboard",
        "text":format!("https://example.org/lantern.pdf, p. {page}")})
    };
    let stale = act(&mut picker, &engine, suggest(7)).suggestion.unwrap();
    let card = act(&mut picker, &engine, suggest(9)).suggestion.unwrap();
    let ignored = picker
        .act(&engine, PickerIntent::CiteSuggestion { offer: stale.offer })
        .unwrap();
    assert!(ignored.citation.is_empty());
    assert_eq!(ignored.suggestion.unwrap().offer, card.offer);
    picker
        .act(&engine, PickerIntent::CiteSuggestion { offer: card.offer })
        .unwrap();
    let staged = act(&mut picker, &engine, suggest(10));
    assert!(staged.suggestion.is_none());
    assert_eq!(staged.citation[0].details.locator.as_ref().unwrap().value, "9");
}

#[test]
fn browser_page_and_explicit_clipboard_link_resolve_the_same_local_work() {
    let (_dir, engine) = library(vec![
        json!({"id":"vale","citation-key":"vale2024","title":"Lanterns","type":"book",
            "URL":"https://example.org/lantern.pdf"}),
        json!({"id":"fen","citation-key":"fen2023","title":"Lanterns","type":"webpage",
            "URL":"https://example.org/bridges"}),
    ]);
    let address = "https://example.org/lantern.pdf#page=17";
    let captured = ibis_core::identifier::BrowserPage::read(address).unwrap();
    for (source, text, printed) in [
        ("browser", serde_json::to_string(&captured).unwrap(), None),
        ("clipboard", address.to_owned(), None),
        ("clipboard", format!("{address}, p. 9"), Some("9")),
        ("browser", "https://example.org/bridges".to_owned(), None),
    ] {
        let mut picker = session(&engine, "pandoc");
        let offered = act(
            &mut picker,
            &engine,
            json!({"intent":"suggest","source":source,"text":text}),
        );
        assert!(offered.query.is_empty() && offered.citation.is_empty() && offered.deliver.is_none());
        let card = offered.suggestion.unwrap();
        let pdf = !text.ends_with("bridges");
        assert_eq!(card.page.as_ref().is_some_and(|p| p.contains("17")), pdf);
        assert!(!card.excerpt.contains("example.org"));
        let added = picker
            .act(&engine, PickerIntent::CiteSuggestion { offer: card.offer })
            .unwrap();
        let entry = &added.citation[0];
        assert_eq!(
            entry.row.citation_key.as_deref(),
            Some(if pdf { "vale2024" } else { "fen2023" })
        );
        assert_eq!(entry.details.locator.as_ref().map(|l| l.value.as_str()), printed);
        assert_eq!(card.citation.unwrap(), added.screen.preview.unwrap().text);
    }
}

#[test]
fn browser_page_refuses_ambiguous_identity_and_private_address_bar_selections() {
    let (_dir, engine) = library(vec![
        json!({"id":"a","title":"One","type":"book","URL":"https://example.org/same.pdf"}),
        json!({"id":"b","title":"Two","type":"book","URL":"https://example.org/same.pdf#page=8"}),
        json!({"id":"c","title":"Three","type":"book","DOI":"10.1234/lantern"}),
        json!({"id":"d","title":"Four","type":"book","URL":"https://example.org/10.1234/lantern"}),
    ]);
    let mut picker = session(&engine, "pandoc");
    for text in [
        "https://example.org/same.pdf#page=7",
        "https://example.org/10.1234/lantern",
        "https://doi.org/10.1234/lantern?token=invented",
        "https://example.local/10.1234/lantern",
        "https://unknown.example.org/other",
        "One",
    ] {
        let state = act(
            &mut picker,
            &engine,
            json!({"intent":"suggest","source":"browser","text":text}),
        );
        assert!(state.suggestion.is_none() && state.query.is_empty(), "{text}");
    }
    let mut opening = ready_library();
    opening.target_app = Some(ibis_core::destination::AppId {
        system: System::Windows,
        id: "msedge.exe".into(),
    });
    picker.open(&engine, opening, scope("pandoc"), vec![], Language::English, None);
    for address in [
        "https://doi.org/10.1234/lantern?token=invented",
        "doi.org/10.1234/lantern?token=invented",
        "example.org/private/path",
        "example.org?token=invented",
        "example.org#private",
        "intranet.local/notes",
        "localhost:8080/private",
        "intranet:8443/review?token=invented",
        "intranet/review?token=invented",
    ] {
        let state = act(&mut picker, &engine, json!({"intent":"selected","text":address}));
        assert!(state.suggestion.is_none() && state.query.is_empty());
        let state = act(
            &mut picker,
            &engine,
            json!({"intent":"suggest","source":"clipboard","text":address}),
        );
        assert!(state.suggestion.is_none() && state.query.is_empty());
    }
}

#[test]
fn browser_page_keeps_titles_dois_and_pdf_filenames_as_local_text() {
    let (_dir, engine) = library(vec![
        json!({"id":"a","title":"HIV/AIDS: what next?","type":"book"}),
        json!({"id":"b","title":"Paper #2","type":"book"}),
        json!({"id":"c","title":"One","type":"book","DOI":"10.1234/lantern;2-#"}),
    ]);
    let mut picker = session(&engine, "pandoc");
    for (text, expected) in [
        ("HIV/AIDS: what next?", "HIV/AIDS: what next?"),
        ("/home/invented/Paper #2.pdf", "Paper #2"),
        ("10.1234/lantern;2-#", "One"),
    ] {
        let state = act(
            &mut picker,
            &engine,
            json!({"intent":"suggest","source":"clipboard","text":text}),
        );
        assert_eq!(
            state.suggestion.as_ref().map(|card| card.title.as_str()),
            Some(expected),
            "{text}"
        );
    }
    let mut opening = ready_library();
    opening.target_app = Some(ibis_core::destination::AppId {
        system: System::Windows,
        id: "msedge.exe".into(),
    });
    picker.open(&engine, opening, scope("pandoc"), vec![], Language::English, None);
    let text = "Is HIV/AIDS curable?";
    let state = act(&mut picker, &engine, json!({"intent":"selected","text":text}));
    assert_eq!(state.query, text);
}

/// Two references that tie on their last word, and one that `lantern, p` finds too.
fn keepers() -> (tempfile::TempDir, Engine) {
    let book = |id: &str, title: &str| json!({"id":id, "citation-key":id, "title":title, "type":"book"});
    library(vec![
        book("marsh", "Marsh Lanterns"),
        book("keepers", "The Lantern Keepers"),
        book("papers", "Lantern Papers"),
    ])
}

fn titles(state: &PickerState) -> Vec<(ItemRef, String)> {
    state
        .screen
        .references()
        .map(|row| (row.id.clone(), row.title.clone()))
        .collect()
}

fn selected(state: &PickerState) -> String {
    let rows = titles(state).into_iter();
    rows.filter(|(id, _)| Some(id) == state.highlight.as_ref())
        .map(|(_, title)| title)
        .collect()
}

/// Every text on the way from `from` to `to`, one letter at a time.
fn letters<'a>(from: &str, to: &'a str) -> impl Iterator<Item = &'a str> {
    let start = from.len();
    to.char_indices()
        .map(|(at, letter)| &to[..at + letter.len_utf8()])
        .filter(move |text| text.len() > start)
}

fn typed(picker: &mut PickerSession, engine: &Engine, query: &str) -> PickerState {
    act(picker, engine, json!({"intent":"type","query":query}))
}

/// Move by hand to `title`.
fn choose(picker: &mut PickerSession, engine: &Engine, state: &PickerState, title: &str) -> PickerState {
    let item = titles(state).into_iter().find(|(_, found)| found == title).unwrap().0;
    act(picker, engine, json!({"intent":"highlight","item":item}))
}

#[test]
fn new_words_select_their_first_match() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    for word in ["lanterns", "keepers", "lantern papers"] {
        for query in letters("", word) {
            let state = typed(&mut picker, &engine, query);
            assert_eq!(selected(&state), titles(&state)[0].1, "{query:?}");
        }
    }
    // Typed fast: the last screen the person saw was for fewer words.
    let early = typed(&mut picker, &engine, "lan");
    let last = typed(&mut picker, &engine, "marsh");
    assert_ne!(early.highlight, last.highlight);
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","seen":early.highlight,"run_action":false}),
    );
    assert_eq!(state.citation[0].row.title, "Marsh Lanterns");
    assert!(state.deliver.is_none());
    let sent = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","shown":state.revision,"run_action":true}),
    );
    let delivery = sent.deliver.unwrap();
    let cited = engine
        .citations()
        .prepared(SessionId::PICKER, &delivery.ticket, &delivery.content_hash)
        .unwrap();
    assert_eq!(cited.items(), [last.highlight.unwrap()]);
}

#[test]
fn a_match_shown_for_fewer_letters_gives_way_to_a_better_one() {
    let (_dir, engine) = library(vec![
        json!({"id":"fish", "title":"Lanternfish atlas", "type":"book", "issued":{"date-parts":[[2026]]}}),
        json!({"id":"census", "title":"A lantern census", "type":"book", "issued":{"date-parts":[[2020]]}}),
    ]);
    let mut picker = session(&engine, "apa");
    let early = typed(&mut picker, &engine, "lant");
    assert_eq!(selected(&early), titles(&early)[0].1);
    let state = typed(&mut picker, &engine, "lantern");
    assert_eq!(titles(&state)[0].1, "A lantern census");
    assert_eq!(selected(&state), "A lantern census");
    let seen = state.highlight;
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","seen":seen,"run_action":false}),
    );
    assert!(state.deliver.is_some());
    assert_eq!(state.citation[0].row.title, "A lantern census");
}

#[test]
fn a_tie_with_a_repeated_paper_waits_for_a_choice() {
    let (_dir, engine) = ambiguous_books();
    let mut early = Vec::new();
    for added in [false, true] {
        for page in ["", ", p. 63"] {
            let mut picker = session(&engine, "pandoc");
            let both = typed(&mut picker, &engine, "imaginary");
            assert!(!both.citation_decided);
            let rows = titles(&both);
            assert_eq!(rows.len(), 2);
            let (first, title) = &rows[0];
            let before = typed(&mut picker, &engine, title);
            let (before, query) = if added {
                let shelf = act(&mut picker, &engine, json!({"intent":"add"}));
                (shelf, format!("imaginary{page}"))
            } else {
                (before, format!("{title}; imaginary{page}"))
            };
            let tie = typed(&mut picker, &engine, &query);
            assert_eq!(titles(&tie), rows);
            assert_eq!(tie.highlight.as_ref(), Some(first));
            assert_eq!(tie.citation.len(), 1);
            assert_eq!(tie.citation[0].row.id, *first);
            assert_eq!(tie.citation[0].added, added);

            let open = press_return(&mut picker, &engine, &before);
            if tie.citation_decided || open.deliver.is_some() {
                early.push(query);
            }
            act(
                &mut picker,
                &engine,
                json!({"intent":"move","step":1,"shown":open.revision}),
            );
            let sent = press_return(&mut picker, &engine, &open);
            assert_eq!(delivered(&engine, &sent).items(), [first.clone(), rows[1].0.clone()]);
            assert!(sent.citation[0].details.locator.is_none());
            let locator = sent.citation[1].details.locator.as_ref();
            assert_eq!(locator.map(|p| p.value.as_str()), (!page.is_empty()).then_some("63"));
        }
    }
    assert!(early.is_empty(), "decided before a choice: {early:?}");
}

#[test]
fn a_second_return_cites_the_first_of_a_tie_the_first_one_left_open() {
    let book = |id: &str, title: &str| json!({"id":id, "title":title, "type":"book"});
    let (_dir, engine) = library(vec![
        book("bridges", "Imaginary bridges"),
        book("lanterns", "Imaginary lanterns"),
    ]);
    let mut picker = session(&engine, "apa");
    let before = typed(&mut picker, &engine, "imag");
    typed(&mut picker, &engine, "imaginary");
    // As every app sends it: the screen the press was made on, and no row.
    let enter = |shown: u64| json!({"intent":"enter","shown":shown,"run_action":true});
    let open = act(&mut picker, &engine, enter(before.revision));
    assert!(open.deliver.is_none(), "nobody saw these rows yet");
    assert_eq!(titles(&open).len(), 2);
    assert_eq!(selected(&open), titles(&open)[0].1);
    let state = act(&mut picker, &engine, enter(open.revision));
    assert!(state.deliver.is_some(), "now the row was on screen");
    assert_eq!(state.citation[0].row.id, titles(&open)[0].0);
}

#[test]
fn a_row_moved_to_stays_while_it_is_listed() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    for title in ["Marsh Lanterns", "The Lantern Keepers", "Lantern Papers"] {
        typed(&mut picker, &engine, "");
        let state = typed(&mut picker, &engine, "lanter");
        choose(&mut picker, &engine, &state, title);
        assert_eq!(selected(&typed(&mut picker, &engine, "lantern")), title);
        // The page is no search word, not even while it is half typed.
        for query in letters("lantern", "lantern, p. 23-25") {
            let state = typed(&mut picker, &engine, query);
            assert_eq!(selected(&state), title, "{query:?}");
            let page = state.citation[0]
                .details
                .locator
                .as_ref()
                .map(|page| page.value.as_str());
            let read = query.strip_prefix("lantern, p. ").filter(|page| !page.is_empty());
            assert_eq!(page, read.map(|page| page.trim_end_matches('-')), "{query:?}");
        }
        // Typed fast, the last letters of the word and the start of a page arrive in one search.
        for text in ["lantern, p", "lantern, p. 23", "lantern p"] {
            typed(&mut picker, &engine, "");
            let state = typed(&mut picker, &engine, "lanter");
            choose(&mut picker, &engine, &state, title);
            let state = typed(&mut picker, &engine, text);
            if text.contains(',') {
                assert_eq!(selected(&state), title, "{text:?}");
            }
            let state = typed(&mut picker, &engine, &format!("{}. 23", text.trim_end_matches(". 23")));
            assert_eq!(selected(&state), title, "{text:?}");
        }
        typed(&mut picker, &engine, "");
        let state = typed(&mut picker, &engine, "lantern");
        choose(&mut picker, &engine, &state, title);
        // A prefix typed before the words settles on the same row.
        for text in ["s lantern", "se lantern"] {
            typed(&mut picker, &engine, text);
        }
        assert_eq!(selected(&typed(&mut picker, &engine, "see lantern")), title);
    }
    // Starting the search again starts the choice again.
    typed(&mut picker, &engine, "");
    let state = typed(&mut picker, &engine, "lantern");
    assert_eq!(selected(&state), titles(&state)[0].1);
}

#[test]
fn a_row_moved_to_stays_after_another_reference_and_an_author() {
    let book = |id: &str, title: &str| json!({"id":id, "title":title, "type":"book", "author":[{"family":"Vale","given":"Iris"}]});
    let (_dir, engine) = library(vec![
        book("census", "Quartz census"),
        book("atlas", "Quartz atlas"),
        book("tides", "Tide tables"),
    ]);
    let mut picker = session(&engine, "apa");
    for (start, grown) in [
        ("vale", ["vale, quartz, p", "vale, quartz, p. 23"]),
        (
            "tide, p. 1; quart",
            ["tide, p. 1; quartz, p", "tide, p. 1; quartz, p. 23"],
        ),
    ] {
        for title in ["Quartz census", "Quartz atlas"] {
            typed(&mut picker, &engine, "");
            let state = typed(&mut picker, &engine, start);
            choose(&mut picker, &engine, &state, title);
            for text in grown {
                assert_eq!(selected(&typed(&mut picker, &engine, text)), title, "{text:?}");
            }
        }
    }

    // The next reference leaves the finished one as it was chosen, however fast it comes.
    let cited = |state: &PickerState| {
        let mut titles: Vec<_> = state.citation.iter().map(|entry| entry.row.title.clone()).collect();
        titles.sort();
        titles
    };
    for title in ["Quartz census", "Quartz atlas"] {
        for steps in [
            &["quartz, p. 23; tide"][..],
            &[
                "quartz",
                "quartz, p. 23",
                "quartz, p. 23;",
                "quartz, p. 23; t",
                "quartz, p. 23; tide",
            ],
        ] {
            typed(&mut picker, &engine, "");
            let state = typed(&mut picker, &engine, "quart");
            choose(&mut picker, &engine, &state, title);
            let mut state = typed(&mut picker, &engine, steps[0]);
            for text in &steps[1..] {
                state = typed(&mut picker, &engine, text);
            }
            assert_eq!(cited(&state), [title, "Tide tables"], "{steps:?}");
            // Back in the first reference, it is still the chosen one.
            assert_eq!(
                selected(&typed(&mut picker, &engine, "quartz, p. 23")),
                title,
                "{steps:?}"
            );
        }
    }
    // Two references with the same words keep their own rows.
    typed(&mut picker, &engine, "");
    let state = typed(&mut picker, &engine, "quartz");
    choose(&mut picker, &engine, &state, "Quartz atlas");
    let state = typed(&mut picker, &engine, "quartz; quartz");
    choose(&mut picker, &engine, &state, "Quartz census");
    let state = typed(&mut picker, &engine, "quartz; quartz; tide");
    assert_eq!(cited(&state), ["Quartz atlas", "Quartz census", "Tide tables"]);
    // Taking the second one out again leaves the first as it was.
    assert_eq!(cited(&typed(&mut picker, &engine, "quartz")), ["Quartz atlas"]);
}

#[test]
fn each_reference_in_the_search_keeps_its_own_row() {
    let book = |id: &str, title: &str| json!({"id":id, "title":title, "type":"book", "author":[{"family":"Vale","given":"Iris"}]});
    let (_dir, engine) = library(vec![
        book("one", "Quartz"),
        book("two", "Quartz atlas"),
        book("three", "Quartz census"),
        book("four", "Quartz red; blue"),
        book("five", "Quartz red; blue atlas"),
        book("six", "Tide tables"),
    ]);
    // Each step types a whole search, then moves to a row when it names one.
    let run = |picker: &mut PickerSession, steps: &[(&str, &str)]| {
        let mut state = typed(picker, &engine, "");
        for (text, title) in steps {
            state = typed(picker, &engine, text);
            if !title.is_empty() {
                choose(picker, &engine, &state, title);
                state = picker.refresh(&engine);
            }
        }
        let mut titles: Vec<_> = state.citation.iter().map(|entry| entry.row.title.clone()).collect();
        titles.sort();
        titles
    };
    let (atlas, census) = ("Quartz atlas", "Quartz census");
    for (steps, wanted) in [
        // Spaces before the first word.
        (
            &[(" quartz", atlas), (" quartz; tide", "")][..],
            &[atlas, "Tide tables"][..],
        ),
        // A semicolon in quotes belongs to the words, so the later choice counts.
        (
            &[
                ("quartz", "Quartz red; blue atlas"),
                ("quartz \"red; blue\"", "Quartz red; blue"),
                ("quartz \"red; blue\"; tide", ""),
            ],
            &["Quartz red; blue", "Tide tables"],
        ),
        // Changing one reference leaves the others alone.
        (
            &[
                ("quartz", atlas),
                ("quartz; quartz", census),
                ("quartz; quartz; tide", ""),
                ("tide; quartz; tide", ""),
            ],
            &[census, "Tide tables"],
        ),
        (
            &[("quartz", atlas), ("quartz; quartz", census), (" quartz", "")],
            &[census],
        ),
        // A corrected page and a word put in front are the same choice.
        (
            &[
                ("quartz, p. 23", atlas),
                ("quartz, p. 24", ""),
                ("quartz, p. 24; tide", ""),
            ],
            &[atlas, "Tide tables"],
        ),
        (
            &[
                ("red", "Quartz red; blue atlas"),
                ("quartz red", ""),
                ("quartz red; tide", ""),
            ],
            &["Quartz red; blue atlas", "Tide tables"],
        ),
        // Other words are another search.
        (
            &[("quartz", atlas), ("quartz; tide", ""), ("census; tide", "")],
            &[census, "Tide tables"],
        ),
    ] {
        let mut picker = session(&engine, "apa");
        assert_eq!(run(&mut picker, steps), wanted, "{steps:?}");
    }
    // A row taken out of the citation is no longer the choice.
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "quartz");
    choose(&mut picker, &engine, &state, census);
    let item = picker.refresh(&engine).highlight.unwrap();
    act(&mut picker, &engine, json!({"intent":"remove", "item":item}));
    let state = typed(&mut picker, &engine, "quartz; tide");
    assert!(state.citation.iter().all(|entry| entry.row.title != census));
    // Closing and opening again within a moment keeps every choice.
    let mut picker = session(&engine, "apa");
    run(&mut picker, &[("quartz", atlas), ("quartz; tide", "")]);
    picker.dismiss_at(std::time::SystemTime::now());
    let resume = picker.take_resume(true);
    assert!(resume.is_some());
    let state = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        Language::English,
        resume,
    );
    let titles: Vec<_> = state.citation.iter().map(|entry| entry.row.title.as_str()).collect();
    assert_eq!(titles, [atlas, "Tide tables"]);
}

/// Typing on while the library is read again keeps the rows chosen before.
#[test]
fn typing_during_a_reload_keeps_every_choice() {
    let (_dir, engine) = library(vec![
        json!({"id":"one", "title":"Quartz", "type":"book"}),
        json!({"id":"two", "title":"Quartz atlas", "type":"book"}),
        json!({"id":"three", "title":"Tide tables", "type":"book"}),
    ]);
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "quartz");
    choose(&mut picker, &engine, &state, "Quartz atlas");
    typed(&mut picker, &engine, "quartz; ti");
    let resume = picker.take_resume(true).unwrap();
    let mut loading = ready_library();
    loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
    let meanwhile = Some(resume.while_loading());
    picker.open(&engine, loading, scope("apa"), Vec::new(), Language::English, meanwhile);
    typed(&mut picker, &engine, "quartz; tide");
    let state = picker.complete_library(&engine, ready_library(), Some(resume));
    let titles: Vec<_> = state.citation.iter().map(|entry| entry.row.title.as_str()).collect();
    assert_eq!(titles, ["Quartz atlas", "Tide tables"]);
}

/// A list sorted by year can offer a book that the best matches leave out.
#[test]
fn a_row_chosen_far_down_the_matches_stays() {
    let mut books: Vec<_> = (0..1100)
        .map(|number| json!({"id":format!("q{number}"), "title":format!("Quartz {number}"), "type":"book", "issued":{"date-parts":[[1990]]}}))
        .collect();
    books.push(json!({"id":"part", "title":"Quartzite", "type":"book", "issued":{"date-parts":[[2041]]}}));
    books.push(json!({"id":"tide", "title":"Tide tables", "type":"book"}));
    books.push(json!({"id":"late", "title":"Harbour walls", "type":"book", "author":[{"family":"Quartz","given":"Iris"}], "issued":{"date-parts":[[2040]]}}));
    let (_dir, engine) = library(books);
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"sort", "sort":"year"}));
    let state = typed(&mut picker, &engine, "quartz");
    choose(&mut picker, &engine, &state, "Harbour walls");
    let state = typed(&mut picker, &engine, "quartz; tide");
    let mut titles: Vec<_> = state.citation.iter().map(|entry| entry.row.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Harbour walls", "Tide tables"]);
    // Sorted another way it leaves the list, and another book is shown instead.
    act(&mut picker, &engine, json!({"intent":"sort", "sort":"year"}));
    let state = typed(&mut picker, &engine, "quartz");
    choose(&mut picker, &engine, &state, "Quartzite");
    let state = act(&mut picker, &engine, json!({"intent":"sort", "sort":"relevance"}));
    assert_eq!(selected(&state), "Harbour walls");
    let state = typed(&mut picker, &engine, "quartz; tide");
    assert!(state.citation.iter().all(|entry| entry.row.title != "Quartzite"));
}

/// Another match never takes the place of a chosen reference that left the library.
#[test]
fn a_chosen_row_that_left_the_library_is_asked_for_again() {
    let (dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "lantern");
    choose(&mut picker, &engine, &state, "Lantern Papers");
    typed(&mut picker, &engine, "lantern; marsh");
    let path = dir.path().join("invented.csljson");
    let mut records: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    records.retain(|record| record["id"] != "papers");
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let state = picker.refresh(&engine);
    assert!(state.citation.is_empty(), "no other match is cited");
    assert!(
        state.status.iter().any(|said| said.text.contains("lantern")),
        "it says which one to choose again"
    );
    assert!(picker.blocked(), "nothing is cited until it is settled");
}

/// A choice inside a pasted list never hides that another key is missing.
#[test]
fn a_chosen_row_does_not_hide_a_missing_key() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "@fen2023 @nobody2020");
    let title = titles(&state)[0].1.clone();
    choose(&mut picker, &engine, &state, &title);
    let state = typed(&mut picker, &engine, "@fen2023 @nobody2020; vale2024");
    assert!(!state.status.is_empty(), "the missing key is named");
    assert!(picker.blocked(), "nothing is cited until it is settled");
}

#[test]
fn a_reload_keeps_the_row_on_screen() {
    let (dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let state = typed(&mut picker, &engine, "lanterns");
    let shown = selected(&state);
    let path = dir.path().join("invented.csljson");
    let mut records: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    records.push(json!({"id":"new", "citation-key":"new", "title":"Lanterns", "type":"book"}));
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let state = picker.refresh(&engine);
    assert_eq!(
        titles(&state)[0].1,
        "Lanterns",
        "the reload put another reference first"
    );
    assert_eq!(selected(&state), shown);
    // One more letter is a new search.
    typed(&mut picker, &engine, "lantern");
    assert_eq!(selected(&typed(&mut picker, &engine, "lanterns")), "Lanterns");
}

#[test]
fn an_emptied_search_selects_the_first_recent_reference() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let rows = titles(&typed(&mut picker, &engine, "lantern"));
    let recent: Vec<_> = rows.iter().map(|(id, _)| id.clone()).collect();
    picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        recent.clone(),
        Language::English,
        None,
    );
    let state = typed(&mut picker, &engine, "marsh");
    assert_eq!(selected(&state), "Marsh Lanterns");
    let state = typed(&mut picker, &engine, "");
    assert_eq!(titles(&state).len(), 3);
    assert!(state.screen.sections.iter().all(|section| section.heading));
    assert!(
        state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::SuggestClipboard && action.enabled)
    );
    assert_eq!(selected(&state), titles(&state)[0].1);
    let last = titles(&state)[2].1.clone();
    choose(&mut picker, &engine, &state, &last);
    assert_eq!(
        selected(&picker.refresh(&engine)),
        last,
        "a reload leaves the choice alone"
    );
}

/// The next opening starts at what was cited last, not at the row the closed list started with.
#[test]
fn the_next_opening_starts_at_the_last_citation() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = with_recent(&engine, Vec::new());
    let cite = |picker: &mut PickerSession, words: &[&str], recent: &[&ItemRef]| {
        for word in words {
            act(picker, &engine, json!({"intent":"type","query":word}));
            if words.len() > 1 {
                act(picker, &engine, json!({"intent":"add"}));
            }
        }
        picker.delivered();
        // The closed picker empties its search, over the recent list from before.
        act(picker, &engine, json!({"intent":"type","query":""}));
        let resume = picker.take_resume(false);
        let recent = recent.iter().map(|id| (*id).clone()).collect();
        picker.open(
            &engine,
            ready_library(),
            scope("apa"),
            recent,
            Language::English,
            resume,
        )
    };
    let state = cite(&mut picker, &["vale"], &[&vale]);
    assert_eq!(state.highlight.as_ref(), Some(&vale));
    let state = cite(&mut picker, &["fen"], &[&fen, &vale]);
    assert_eq!(state.highlight.as_ref(), Some(&fen), "cited last");
    let state = cite(&mut picker, &["fen", "vale"], &[&vale, &fen]);
    assert_eq!(state.highlight.as_ref(), Some(&vale), "two in one citation");

    // A row the person moved to is still theirs after Escape.
    act(&mut picker, &engine, json!({"intent":"highlight","item":fen}));
    picker.dismiss_at(std::time::SystemTime::now());
    let resume = picker.take_resume(true);
    let recent = vec![vale.clone(), fen.clone()];
    let state = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        recent,
        Language::English,
        resume,
    );
    assert_eq!(state.highlight.as_ref(), Some(&fen), "moved to, then closed");
}

#[test]
fn a_locator_starts_at_the_kind_that_suits_the_reference_until_one_is_chosen() {
    let (_dir, engine) = library(vec![
        json!({"id": "coastcast", "title": "Coastcast forecast", "type": "broadcast"}),
        json!({"id": "quaycode", "title": "Quaycode access act", "type": "legislation"}),
        json!({"id": "brinebook", "title": "Brinebook field notes", "type": "book"}),
    ]);
    for (query, kind) in [
        ("coastcast", LocatorTerm::Timestamp),
        ("quaycode", LocatorTerm::Section),
        ("brinebook", LocatorTerm::Page),
    ] {
        let mut picker = session(&engine, "apa");
        let found = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert_eq!(found.citation[0].locator_kind, kind, "{query}");
        let chosen = act(
            &mut picker,
            &engine,
            json!({"intent":"details","target":found.citation[0].edit_target,
                "details":{"locator":{"term":"chapter","value":"3"},"prefix":null,"suffix":null,"form":null}}),
        );
        assert_eq!(chosen.citation[0].locator_kind, LocatorTerm::Chapter, "{query}");
    }
}

/// Rows on screen over Word or Writer, their citation not formatted yet.
fn pending_over(
    engine: &Engine,
    app: &str,
    format: &str,
    refusal: Option<ibis_core::destination::CopyReason>,
    query: &str,
) -> (PickerSession, PickerState) {
    let mut picker = PickerSession::default();
    let mut opening = ready_library();
    opening.target_app = Some(ibis_core::destination::AppId {
        system: ibis_core::destination::System::Windows,
        id: app.into(),
    });
    opening.presentation.paste_ready = true;
    picker.open(engine, opening, scope(format), Vec::new(), Language::English, None);
    picker.set_paste_refusal(refusal, app == "soffice.bin");
    picker.defer_preview(true);
    let state = act(&mut picker, engine, json!({"intent":"type","query":query}));
    assert!(state.screen.preview.is_none() && state.screen.preview_pending);
    (picker, state)
}

fn cited_in_word(items: &serde_json::Value) -> crate::Asked {
    let code = json!({"citationID":"invented1","properties":{"noteIndex":0},"citationItems":items,"ibisManaged":true});
    crate::Asked {
        document: "Invented.docx".into(),
        id: "b1".into(),
        code: format!(" ADDIN ZOTERO_ITEM CSL_CITATION {code} "),
        text: "(see Fen, 1999, p. 17)".into(),
        style: Some("apa".into()),
        among: None,
    }
}

#[test]
fn the_citation_at_the_cursor_of_word_is_replaced_by_the_paper_chosen() {
    let (dir, engine) = two_books();
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, r#"{"paste":true,"word_fields":true}"#).unwrap();
    let lost =
        json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen"}],"issued":{"date-parts":[[1999]]}});
    let items = json!([{"uris":["urn:ibis:gone"],"itemData":lost,"locator":"17","label":"page","prefix":"see ",
        "suffix":", emphasis added"}]);
    let asked = cited_in_word(&items);
    let whole = |state: &PickerState| {
        state
            .citation
            .iter()
            .map(|entry| entry.row.title.clone())
            .collect::<Vec<_>>()
    };

    // The search typed meanwhile stays, and its paper takes the place of the old one.
    let (mut picker, typed) = pending_over(&engine, "winword.exe", "ieee", None, "lanterns p. 42");
    let before = whole(&typed);
    picker.citation_here(&engine, asked.clone());
    let state = picker.state(&engine);
    assert_eq!((state.query.as_str(), whole(&state)), ("lanterns p. 42", before));
    assert_eq!(
        state.screen.preview.as_ref().unwrap().text,
        "(see Vale, 2024, p. 42, emphasis added)"
    );
    assert_eq!(
        state.screen.replaces.as_deref(),
        Some("\u{2068}(see Fen, 1999, p. 17)\u{2069} becomes")
    );
    // A press on the screen before it shows this one first.
    assert!(returns_on(&engine, &mut picker, &typed).deliver.is_none());
    let state = picker.state(&engine);
    let entered = returns_on(&engine, &mut picker, &state);
    let order = entered.deliver.unwrap();
    let app = AppId {
        system: System::Windows,
        id: "winword.exe".into(),
    };
    let mut word = None;
    deliver(
        &engine,
        &settings,
        PickerDeliverRequest {
            ticket: order.ticket,
            content_hash: order.content_hash,
            intent: order.intent,
            refusal: None,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        },
        Context {
            system: System::Windows,
            destination: Some((&app, None)),
            promised_editable: true,
            corrected: Some(&|new| picker.corrected(new)),
            ..Context::default()
        },
        |_| true,
        |grant| {
            word = grant.word;
            Ok(DeliveryAck::Written)
        },
    )
    .unwrap();
    let change: crate::Corrected = serde_json::from_str(&word.unwrap().change.unwrap()).unwrap();
    assert_eq!(change.asked, asked);
    assert!(
        matches!(&change.cites[..], [crate::CorrectedCite::New(new)] if new.prefix == "see " && new.suffix == ", emphasis added")
    );

    // One being made stays, another app has no such citation, and what can't be read is said.
    let (mut picker, _) = pending_over(&engine, "winword.exe", "apa", None, "lanterns");
    act(&mut picker, &engine, json!({"intent":"add"}));
    picker.citation_here(&engine, asked.clone());
    assert!(!picker.corrects());
    let (mut picker, _) = pending_over(&engine, "notepad.exe", "apa", None, "lanterns");
    picker.citation_here(&engine, asked.clone());
    assert!(!picker.corrects());
    let refused = Some(ibis_core::destination::CopyReason::PasteOff);
    let (mut picker, _) = pending_over(&engine, "winword.exe", "apa", refused, "lanterns");
    picker.citation_here(&engine, asked.clone());
    assert!(!picker.corrects());
    let (mut picker, _) = pending_over(&engine, "winword.exe", "apa", None, "lanterns");
    picker.citation_here(
        &engine,
        crate::Asked {
            code: " ADDIN ZOTERO_ITEM CSL_CITATION {} ".into(),
            ..asked
        },
    );
    assert!(!picker.corrects());
    let said = picker.state(&engine).screen.notice.unwrap().text;
    assert!(said.starts_with("Ibis can’t change the citation"), "{said}");
}

/// A library of papers by key, and a picker over a text editor with a search typed.
fn over_text(keys: &[&str], format: &str, query: &str) -> (tempfile::TempDir, Engine, PickerSession, PickerState) {
    let entries = keys
        .iter()
        .map(|key| json!({"id":key, "citation-key":key, "title":format!("Book {key}"), "type":"book"}));
    let (dir, engine) = library(entries.collect());
    let (mut picker, _) = pending_over(&engine, "notepad.exe", format, None, "book");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":query}));
    (dir, engine, picker, state)
}

#[test]
fn a_citation_written_in_text_is_replaced_in_its_own_form() {
    for (format, before, after, expected, over) in [
        ("pandoc", "Tides rise [@ol", "d2020]. More", "[@new2024]", "[@old2020]"),
        (
            "pandoc",
            "Tides 🌊 [see @ol",
            "d2020, p. 3]",
            "[see @new2024]",
            "[see @old2020, p. 3]",
        ),
        // The writer's words stay on both sides, and only the page goes.
        (
            "pandoc",
            "Tides [see @ol",
            "d2020, {p. 3}, emphasis added]",
            "[see @new2024, {}emphasis added]",
            "[see @old2020, {p. 3}, emphasis added]",
        ),
        ("pandoc", "As @ol", "d2020 says", "@new2024", "@old2020"),
        ("pandoc-bare", "Tides @ol", "d2020", "@new2024", "@old2020"),
        (
            "autocite",
            "Tides\\autocite[see][3]{ol",
            "d2020}.",
            "\\autocite[see][]{new2024}",
            "\\autocite[see][3]{old2020}",
        ),
        // The document's own command stays, whatever the picker writes here.
        (
            "autocite",
            "As \\citet{ol",
            "d2020} says",
            "\\citet{new2024}",
            "\\citet{old2020}",
        ),
        (
            "pandoc",
            "Tides~\\cite{ol",
            "d2020}",
            "\\cite{new2024}",
            "\\cite{old2020}",
        ),
        // A page as the person wrote it, where Ibis would write "p. 12".
        (
            "natbib",
            "Tides \\citep[1",
            "2]{old2020}",
            "\\citep{new2024}",
            "\\citep[12]{old2020}",
        ),
        (
            "cite",
            "Tides \\cite[p.~1",
            "2]{old2020}",
            "\\cite{new2024}",
            "\\cite[p.~12]{old2020}",
        ),
        ("typst", "Tides @ol", "d2020[p. 3].", "@new2024", "@old2020[p. 3]"),
        (
            "typst",
            "As #cite(<ol",
            "d2020>, form: \"prose\") says",
            "#cite(<new2024>, form: \"prose\")",
            "#cite(<old2020>, form: \"prose\")",
        ),
    ] {
        let (_dir, engine, mut picker, typed) = over_text(&["old2020", "new2024"], format, "new2024");
        picker.text_here(&engine, before, after);
        let found = picker.over().unwrap_or_else(|| panic!("{before}|{after}"));
        let units = |text: &str| text.encode_utf16().count();
        assert_eq!((found.before + found.after, &*found.text), (units(over), over));
        assert!(units(before) >= found.before && units(after) >= found.after, "{over}");
        assert!(returns_on(&engine, &mut picker, &typed).deliver.is_none());
        let state = picker.state(&engine);
        assert_eq!(state.screen.preview.as_ref().unwrap().text, expected);
        assert_eq!(state.screen.replaces, Some(format!("\u{2068}{over}\u{2069} becomes")));
        assert!(returns_on(&engine, &mut picker, &state).deliver.is_some());
        // Nothing chosen writes the same again.
        let (_dir, engine, mut picker, _) = over_text(&["old2020", "new2024"], format, "");
        picker.text_here(&engine, before, after);
        let screen = picker.state(&engine).screen;
        assert_eq!((screen.preview.unwrap().text.as_str(), screen.replaces), (over, None));
    }
}

#[test]
fn the_old_paper_stays_when_the_search_names_it() {
    for (query, expected) in [
        ("old2020; new2024", "[see @old2020, p. 3; @new2024]"),
        ("new2024; old2020", "[see @old2020, p. 3; @new2024]"),
        ("new2024", "[see @new2024]"),
    ] {
        let (_dir, engine, mut picker, _) = over_text(&["old2020", "new2024"], "pandoc", query);
        picker.text_here(&engine, "Tides [see @old", "2020, p. 3] rise");
        assert_eq!(picker.state(&engine).screen.preview.unwrap().text, expected, "{query}");
    }
    // A page typed for it is one more reason to stay.
    for query in ["new2024; old2020 12", "old2020 12; new2024"] {
        let (_dir, engine, mut picker, _) = over_text(&["old2020", "new2024"], "pandoc", query);
        picker.text_here(&engine, "Tides [@old", "2020] rise");
        let text = picker.state(&engine).screen.preview.unwrap().text;
        assert_eq!(text, "[@old2020, p. 12; @new2024]", "{query}");
    }
}

#[test]
fn a_latex_page_counts_however_it_is_written() {
    for (text, now) in [
        ("\\cite[3]{old2020}", "\\cite[p.~3]{old2020}"),
        ("\\cite[p. 3]{old2020}", "\\cite[p.~3]{old2020}"),
        ("\\citep[see][p. 3]{old2020}", "\\citep[see][p.~3]{old2020}"),
    ] {
        let (_dir, engine, mut picker, _) = over_text(&["old2020"], "autocite", "");
        picker.text_here(&engine, "\\", &text[1..]);
        assert_eq!(picker.over().map(|over| &*over.text), Some(text));
        assert_eq!(picker.state(&engine).screen.preview.unwrap().text, now);
    }
}

#[test]
fn a_paper_joins_a_written_citation_of_several() {
    let (_dir, engine, mut picker, _) = over_text(&["one", "two", "new2024"], "pandoc", "new2024");
    picker.text_here(&engine, "Tides [see @one, p. 3; @t", "wo] rise");
    let text = picker.state(&engine).screen.preview.unwrap().text;
    assert_eq!(text, "[see @one, p. 3; @two; @new2024]");
}

#[test]
fn text_that_ibis_would_not_write_the_same_is_left_alone() {
    for (before, after, said) in [
        ("Tides [@old2020", "] rise", true),
        ("Tides [@old2020]", " rise", false),
        ("Tides rise", " here", false),
        ("Write to fen@ol", "d2020.org", false),
        ("Tides [@gone", "2020] rise", true),
        // The key inside is no citation of its own.
        ("Tides [@old", "2020, p. 3, emphasis added] rise", true),
        ("Ask @some", "one", false),
        ("Tides [@old2020 with  its", " own words] rise", true),
        ("Tides \\cite[a", " {b} c][d]{old2020,gone2020}", true),
    ] {
        let (_dir, engine, mut picker, _) = over_text(&["old2020", "new2024"], "pandoc", "new2024");
        picker.text_here(&engine, before, after);
        let notice = picker.state(&engine).screen.notice.map(|notice| notice.text);
        let whole = before.ends_with("[@old2020") && after.starts_with(']');
        assert_eq!(picker.over().is_some(), whole, "{before}|{after}");
        let unread = notice.is_some_and(|text| text.starts_with("Ibis can’t change the citation"));
        assert_eq!(unread, said && !whole, "{before}|{after}");
    }
    // Word has fields, and a citation being made stays.
    let (_dir, engine, _, _) = over_text(&["old2020"], "pandoc", "");
    let (mut picker, _) = pending_over(&engine, "winword.exe", "pandoc", None, "old2020");
    picker.text_here(&engine, "[@old", "2020]");
    assert!(picker.over().is_none());
    let (mut picker, _) = pending_over(&engine, "notepad.exe", "pandoc", None, "old2020");
    act(&mut picker, &engine, json!({"intent":"add"}));
    picker.text_here(&engine, "[@old", "2020]");
    assert!(picker.over().is_none());
}

#[test]
fn only_a_paste_says_what_it_replaces() {
    let app = AppId {
        system: System::Windows,
        id: "notepad.exe".into(),
    };
    for copy in [true, false] {
        let (dir, engine, mut picker, _) = over_text(&["old2020", "new2024"], "pandoc", "new2024");
        let settings = dir.path().join("settings.json");
        std::fs::write(&settings, r#"{"paste":true}"#).unwrap();
        picker.text_here(&engine, "Tides [@old", "2020] rise");
        let state = picker.state(&engine);
        let order = returns_on(&engine, &mut picker, &state).deliver.unwrap();
        let mut granted = None;
        deliver(
            &engine,
            &settings,
            PickerDeliverRequest {
                ticket: order.ticket,
                content_hash: order.content_hash,
                intent: if copy { DeliveryIntent::Copy {} } else { order.intent },
                refusal: None,
                delivery: "a".repeat(32).try_into().unwrap(),
            },
            Context {
                system: System::Windows,
                destination: Some((&app, None)),
                over: picker.over(),
                ..Context::default()
            },
            |_| true,
            |grant| {
                granted = Some((grant.text, grant.over));
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap();
        let (text, over) = granted.unwrap();
        assert_eq!(text, "[@new2024]");
        let over = over.map(|over| (over.before, over.after, over.text));
        assert_eq!(over, (!copy).then(|| (5, 5, "[@old2020]".to_owned())));
    }
}

fn returns_on(engine: &Engine, picker: &mut PickerSession, state: &PickerState) -> PickerState {
    act(
        picker,
        engine,
        json!({"intent":"enter","shown":state.revision,"seen":state.highlight,"run_action":true}),
    )
}

#[test]
fn writer_menu_offers_copy_when_only_plain_text_could_go_to_the_window() {
    let (dir, engine) = two_books();
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, r#"{"paste":true,"word_fields":true}"#).unwrap();
    let app = crate::libreoffice::app();
    let verified = WriterBinding::Verified("a".repeat(32));
    for (serial, (format, ready, binding, editable)) in [
        ("pandoc", true, &verified, false),
        ("apa", false, &verified, false), // installed add-on is out of date
        ("apa", true, &WriterBinding::Unverified, false),
        ("apa", true, &verified, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut picker = PickerSession::default();
        let mut opening = ready_library();
        opening.presentation.paste_ready = true;
        opening.target_app = Some(app.clone());
        opening.writer_ready = ready;
        opening.writer_binding = binding.clone();
        picker.open(&engine, opening, scope(format), Vec::new(), Language::English, None);
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        let action = if editable {
            DeliveryAction::Paste
        } else {
            DeliveryAction::Copy
        };
        assert_eq!(typed.screen.delivery_plan.action, action);
        assert_eq!(picker.promises_editable(), editable);
        let entered = returns_on(&engine, &mut picker, &typed);
        let order = entered.deliver.unwrap();
        assert!(matches!(order.intent, DeliveryIntent::Return { shown, .. } if shown == action));
        if editable {
            continue;
        }
        // Even a delayed press naming a previous Paste button must not
        // release paste keys or attempt an unsupported Writer insertion.
        let mut copied = false;
        deliver(
            &engine,
            &settings,
            PickerDeliverRequest {
                ticket: order.ticket,
                content_hash: order.content_hash,
                intent: DeliveryIntent::Return {
                    shown: DeliveryAction::Paste,
                    shown_reason: None,
                },
                refusal: None,
                delivery: format!("{serial:032x}").try_into().unwrap(),
            },
            Context {
                destination: Some((&app, None)),
                writer_binding: binding,
                promised_editable: picker.promises_editable(),
                ..Context::default()
            },
            |_| true,
            |grant| {
                assert_eq!(grant.plan.action, DeliveryAction::Copy);
                assert!(!grant.authorize_send && grant.destination_send.is_none());
                assert_eq!(grant.text, typed.screen.preview.as_ref().unwrap().text);
                copied = true;
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap()
        .ack
        .unwrap();
        assert!(copied);
    }
}

#[test]
fn a_return_before_the_citation_is_formatted_keeps_what_the_button_will_say() {
    use ibis_core::contract::picker::DeliveryAction;
    use ibis_core::contract::picker::DeliveryIntent;
    use ibis_core::destination::CopyReason;
    let (_dir, engine) = two_books();
    for (app, refusal, title) in [
        ("soffice.bin", Some(CopyReason::PasteOff), "Paste into LibreOffice"),
        ("soffice.bin", None, "Paste into LibreOffice"),
        ("winword.exe", None, "Paste into Word"),
    ] {
        let (mut picker, pending) = pending_over(&engine, app, "apa", refusal, "lanterns");
        let said = |state: &PickerState| {
            (
                state.screen.delivery_plan.action,
                state.screen.delivery_plan.title.replace(['\u{2068}', '\u{2069}'], ""),
            )
        };
        assert_eq!(said(&pending), (DeliveryAction::Paste, title.into()), "{app}");
        let entered = returns_on(&engine, &mut picker, &pending);
        assert_eq!(said(&entered), said(&pending), "{app}");
        let intent = entered.deliver.expect(app).intent;
        assert!(
            matches!(
                intent,
                DeliveryIntent::Return {
                    shown: DeliveryAction::Paste,
                    ..
                }
            ),
            "{app}"
        );
        assert!(picker.promises_editable(), "{app}: plain text may follow");
    }
}

#[test]
fn a_citation_that_turns_out_plain_is_shown_before_it_goes_anywhere() {
    use ibis_core::contract::picker::DeliveryAction;
    use ibis_core::destination::CopyReason;
    let (_dir, engine) = two_books();
    for (app, refusal, then) in [
        ("soffice.bin", Some(CopyReason::PasteOff), DeliveryAction::Copy),
        ("soffice.bin", None, DeliveryAction::Paste),
        ("winword.exe", None, DeliveryAction::Paste),
    ] {
        let (mut picker, pending) = pending_over(&engine, app, "apa", refusal, "lanterns");
        // Switched off between the rows and the finished citation.
        picker.set_choices(
            &engine,
            PickerChoices {
                word_fields: false,
                ..PickerChoices::default()
            },
        );
        let redrawn = returns_on(&engine, &mut picker, &pending);
        assert!(redrawn.deliver.is_none(), "{app}");
        assert_eq!(redrawn.screen.delivery_plan.action, then, "{app}");
        assert!(!picker.promises_editable(), "{app}");
        assert_eq!(redrawn.screen.preview.as_ref().unwrap().text, "(Vale, 2024)", "{app}");
        assert!(returns_on(&engine, &mut picker, &redrawn).deliver.is_some(), "{app}");
    }
    // A format without fields never promises them.
    let (keys, _) = pending_over(&engine, "winword.exe", "pandoc", None, "lanterns");
    assert!(!keys.promises_editable());
}

/// A Zotero with `Invented lanterns`, which has no citation key, and `other`,
/// where a write shows in the next read.
fn keyless_zotero(
    fields: serde_json::Value,
) -> (
    crate::service::sources::zotero_fixture::Server,
    tempfile::TempDir,
    Engine,
) {
    let server = crate::service::sources::zotero_fixture::Server::new();
    *server.added.lock().unwrap() = Some(fields);
    let kept = server.added.clone();
    crate::write::serve_zotero(move |line, sent| {
        let mut item = kept.lock().unwrap();
        let item = item.as_mut().unwrap();
        let version = item["version"].as_u64().unwrap_or(2);
        if line.starts_with("PATCH") {
            assert!(line.ends_with("/items/SYNTH567"), "{line}");
            assert_eq!(sent.as_object().unwrap().len(), 1, "only the key is sent: {sent}");
            item["citationKey"] = sent["citationKey"].clone();
            item["version"] = json!(version + 1);
            return (204, version + 1, json!(null));
        }
        (200, version, json!({"key":"SYNTH567","version":version,"data":item}))
    });
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let engine = Engine::with_zotero_port(server.port)
        .unwrap()
        .with_online_settings(settings);
    engine
        .dispatch(
            crate::Method::Libraries,
            &json!({"action":"open-zotero"}),
            &Default::default(),
        )
        .unwrap();
    (server, dir, engine)
}

fn invented_lanterns() -> serde_json::Value {
    json!({"itemType":"book","title":"Invented lanterns","date":"2024",
        "creators":[{"creatorType":"author","firstName":"Mira","lastName":"Vale"}]})
}

#[test]
fn a_format_that_cites_by_key_saves_a_missing_one_in_zotero_only_when_asked() {
    let (server, _dir, engine) = keyless_zotero(invented_lanterns());
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let notice = state.screen.notice.clone().unwrap();
    let status = notice.status.unwrap();
    assert!(status.cause == PickerProblemKind::NoCitationKey);
    assert!(status.fix == Some(PickerFix::SaveCitationKeys));
    assert_eq!(
        notice.text,
        "\u{201c}\u{2068}Invented lanterns\u{2069}\u{201d} has no citation key. \
         Save \u{2068}vale2024invented\u{2069} as its key in Zotero?"
    );
    assert_eq!(notice.command, Some(PickerActionId::SaveCitationKeys));
    assert_eq!(notice.action_label.as_deref(), Some("Save in Zotero"));
    assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());

    let state = act(&mut picker, &engine, answer(&state));
    assert_eq!(
        state.screen.notice.unwrap().text,
        "Saved in Zotero: \u{2068}vale2024invented\u{2069}"
    );
    assert_eq!(
        server.added.lock().unwrap().as_ref().unwrap()["citationKey"],
        "vale2024invented"
    );
    assert_eq!(state.query, "lanterns");
    assert_eq!(state.screen.preview.unwrap().text, "[@vale2024invented]");
}

/// The first time, the button has Zotero ask, and the same button then saves.
#[test]
fn zotero_is_asked_for_permission_by_the_button_that_needs_it() {
    let (server, _dir, engine) = keyless_zotero(invented_lanterns());
    crate::write::allow_in_zotero(false);
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let state = act(&mut picker, &engine, answer(&state));
    let again = answer(&state);
    let notice = state.screen.notice.unwrap();
    assert!(
        notice.text.starts_with("Choose Always Allow in Zotero") && notice.text.contains("Save in Zotero"),
        "{}",
        notice.text
    );
    assert_eq!(notice.command, Some(PickerActionId::SaveCitationKeys));
    assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());
    assert!(crate::write::allow_in_zotero(true), "Zotero was asked");

    let state = act(&mut picker, &engine, again);
    assert_eq!(state.screen.preview.unwrap().text, "[@vale2024invented]");
}

/// The edit the message's button carries.
fn answer(state: &PickerState) -> serde_json::Value {
    let mut actions = state.screen.actions.iter();
    let save = actions.find(|action| action.id == PickerActionId::SaveCitationKeys);
    json!(save.and_then(|action| action.intent.clone()).unwrap())
}

/// The offer for one work, pressed after `meanwhile` changed something.
fn press_a_key_offer_after(meanwhile: impl FnOnce(&mut serde_json::Value)) -> (serde_json::Value, bool) {
    // A style never prints this article's address, as it has pages.
    let mut article = invented_lanterns();
    article["itemType"] = json!("journalArticle");
    article["pages"] = json!("1-9");
    article["url"] = json!("https://example.org/draft");
    let (server, _dir, engine) = keyless_zotero(article);
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let pressed = serde_json::from_value(answer(&state)).unwrap();
    let mut item = server.added.lock().unwrap().clone().unwrap();
    meanwhile(&mut item);
    *server.added.lock().unwrap() = Some(item.clone());
    let said = picker.act(&engine, pressed).ok();
    let saved = said.and_then(|state| state.screen.notice);
    let saved = saved.is_some_and(|notice| notice.text.starts_with("Saved"));
    let now = server.added.lock().unwrap().clone().unwrap();
    assert_eq!(saved, now != item, "{now}");
    (now, saved)
}

#[test]
fn a_key_added_in_zotero_meanwhile_is_kept() {
    assert!(press_a_key_offer_after(|_| {}).1);
    let (item, _) = press_a_key_offer_after(|item| item["citationKey"] = json!("own-key"));
    assert_eq!(item["citationKey"], "own-key");
    for extra in [
        "Citation Key: own",
        "citation-key: own",
        "citationKey: own",
        "Read. {:citation-key: own}",
    ] {
        let (item, saved) = press_a_key_offer_after(|item| item["extra"] = json!(extra));
        assert!(!saved && item["citationKey"].is_null(), "{extra}");
    }
}

#[test]
fn an_offered_key_is_saved_only_for_the_reference_as_it_was() {
    let title = json!("Invented lanterns of the coast");
    for (field, now) in [("title", title), ("url", json!("https://example.org/lanterns"))] {
        assert!(!press_a_key_offer_after(|item| item[field] = now).1, "{field}");
    }
}

#[test]
fn an_offered_key_that_another_reference_took_is_not_saved() {
    let (server, dir, engine) = keyless_zotero(invented_lanterns());
    let engine = engine.without_file_watches();
    let file = dir.path().join("other.bib");
    std::fs::write(&file, "@book{bridge,title={Imagined bridge}}\n").unwrap();
    engine.open_file(&file, &Default::default()).unwrap();
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    // Another program saves the file, and Ibis has not read it again yet.
    std::fs::write(&file, "@book{vale2024invented,title={Imagined bridge}}\n").unwrap();
    let _ = picker.act(&engine, serde_json::from_value(answer(&state)).unwrap());
    assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());
}

#[test]
fn an_offered_key_is_not_saved_when_the_library_cannot_be_read_again() {
    let (server, _dir, engine) = keyless_zotero(invented_lanterns());
    let mut picker = session(&engine, "pandoc");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    server.added.lock().unwrap().as_mut().unwrap()["title"] = json!("Paper bridges");
    server.sharing_off.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = picker.act(&engine, serde_json::from_value(answer(&state)).unwrap());
    assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());
}

#[test]
fn only_the_offer_the_button_showed_is_answered() {
    let (server, _dir, engine) = keyless_zotero(invented_lanterns());
    let mut picker = session(&engine, "pandoc");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let older = json!({"intent":"save-citation-keys","offer":ibis_core::contract::Fingerprint::of_bytes(b"older")});
    for pressed in [older, json!({"intent":"online","command":"save-citation-keys"})] {
        assert!(picker.act(&engine, serde_json::from_value(pressed).unwrap()).is_err());
    }
    assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());
}

#[test]
fn a_style_never_asks_for_a_citation_key() {
    let (_server, _dir, engine) = keyless_zotero(invented_lanterns());
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    assert_eq!(state.screen.preview.unwrap().text, "(Vale, 2024)");
    assert!(state.screen.notice.is_none_or(|notice| notice.status.is_none()));
}

pub(crate) fn indexed_birds(text: &str) -> (tempfile::TempDir, Engine) {
    bird_library(text, None)
}

fn bird_library(text: &str, second: Option<&str>) -> (tempfile::TempDir, Engine) {
    let home = crate::test_support::scratch().unwrap();
    let engine = crate::service::sources::tests::invented_profiles(home.path(), 0)().unwrap();
    let data = home.path().join("library");
    let database = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
    database
        .execute_batch(
            "INSERT INTO items VALUES(20,1,'PDFILE01',1,4,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemAttachments VALUES(20,10,0,'application/pdf','storage:invented.pdf',NULL);
             INSERT INTO fulltextItems VALUES(20,1,1,20,20,1,1);",
        )
        .unwrap();
    if let Some(second) = second {
        database
            .execute_batch(
                "INSERT INTO items VALUES(21,1,'SYNTH002',1,1,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemDataValues VALUES(21,'Northern colonies');
             INSERT INTO itemData VALUES(21,1,21);
             INSERT INTO items VALUES(22,1,'PDFILE02',1,4,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemAttachments VALUES(22,21,0,'application/pdf','storage:second.pdf',NULL);
             INSERT INTO fulltextItems VALUES(22,1,1,20,20,1,1);",
            )
            .unwrap();
        let folder = data.join("storage/PDFILE02");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(".zotero-ft-cache"), second).unwrap();
    }
    drop(database);
    let folder = data.join("storage/PDFILE01");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("invented.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(folder.join(".zotero-ft-cache"), text).unwrap();
    let open = json!({"action":"open-zotero","profile":"Invented library"});
    engine
        .dispatch(crate::Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    (home, engine)
}

const BIRD_SENTENCE: &str = "Nesting gulls shelter from winter storms.";
const BIRD_QUERY: &str = "The gull nests were sheltered during the winter gales";

pub(super) fn bird_picker(engine: &Engine) -> PickerSession {
    let request = serde_json::from_value(json!({"query":"nesting gulls shelter"})).unwrap();
    engine.command_search(&request, &Cancellation::default()).unwrap();
    let mut opening = ready_library();
    opening.library.as_mut().unwrap().kind = LibraryKind::Zotero;
    let mut picker = PickerSession::default();
    picker.open(engine, opening, scope("apa"), vec![], Language::English, None);
    picker
}

// Both the word sample and the passage worker wake this session.
fn wait_for_passages(
    picker: &mut PickerSession,
    engine: &Engine,
    woken: &std::sync::mpsc::Receiver<()>,
) -> PickerState {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        woken
            .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
        if let Some(state) = picker.search_late(engine) {
            return state;
        }
    }
}

pub(super) fn bird_passages(picker: &mut PickerSession, engine: &Engine) -> PickerState {
    let (send, woken) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = send.send(());
    }));
    let mut first = typed(picker, engine, BIRD_QUERY);
    picker
        .announcements
        .update(&mut first, announcements::Change::Edit, Language::English);
    picker.start_passages(engine, picker.passage_deadline().unwrap());
    let mut late = wait_for_passages(picker, engine, &woken);
    picker
        .announcements
        .update(&mut late, announcements::Change::Edit, Language::English);
    late
}

#[test]
fn a_whole_sentence_keeps_its_exact_hit_and_suggests_only_the_other_paper() {
    let (_home, engine) = bird_library(BIRD_SENTENCE, Some(BIRD_QUERY));
    let mut picker = bird_picker(&engine);
    let state = bird_passages(&mut picker, &engine);
    let papers: Vec<_> = state
        .screen
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|row| row.command.is_none())
        .map(|row| (row.id.key.as_str(), picker.shown_passage(&row.id, BIRD_QUERY).is_some()))
        .collect();
    assert_eq!(papers, [("SYNTH002", false), ("SYNTH001", true)]);
    let request = serde_json::from_value(json!({"query":BIRD_QUERY})).unwrap();
    let cancel = Cancellation::default();
    let allowed = engine
        .libraries()
        .unwrap()
        .libraries
        .into_iter()
        .map(|l| l.id)
        .collect();
    let agent = engine.search_for_mcp(&request, &allowed, &cancel).unwrap();
    for answer in [engine.command_search(&request, &cancel).unwrap(), agent] {
        assert_eq!(answer.hits.len(), 1);
        assert_eq!(answer.hits[0].item.object.id().key, "SYNTH002");
        assert_eq!(answer.closest_passages.len(), 1);
        assert_eq!(answer.closest_passages[0].sentence, BIRD_SENTENCE);
    }
}

#[test]
fn a_stale_press_cannot_confirm_the_other_kind_of_row_for_the_same_paper() {
    let (_home, engine) = indexed_birds(BIRD_SENTENCE);
    for guess_first in [false, true] {
        let mut picker = bird_picker(&engine);
        let ordinary = |p: &mut PickerSession| typed(p, &engine, "nesting gulls shelter");
        let (old, current) = if guess_first {
            let late = bird_passages(&mut picker, &engine);
            let old = act(
                &mut picker,
                &engine,
                json!({"intent":"move","step":-1,"shown":late.revision}),
            );
            (old, ordinary(&mut picker))
        } else {
            (ordinary(&mut picker), bird_passages(&mut picker, &engine))
        };
        let item = old.highlight.as_ref().unwrap();
        assert!(
            current
                .screen
                .sections
                .iter()
                .flat_map(|s| &s.rows)
                .any(|row| &row.id == item)
        );
        let up = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":-1,"shown":old.revision}),
        );
        assert!(!up.citation_decided);
        assert!(press_return(&mut picker, &engine, &old).deliver.is_none());
        assert!(
            picker
                .drag(
                    &engine,
                    PickerDragRequest {
                        revision: old.revision,
                        item: Some(item.clone())
                    }
                )
                .is_err()
        );
        let add = act(&mut picker, &engine, json!({"intent":"add","shown":old.revision}));
        assert!(!add.citation.iter().any(|entry| entry.added));
    }
}

#[test]
fn delayed_adds_do_not_take_an_unseen_passage_or_its_page() {
    let (_home, engine) = indexed_birds(BIRD_SENTENCE);
    for arrow in [false, true] {
        let mut picker = bird_picker(&engine);
        let old = typed(&mut picker, &engine, "");
        let late = bird_passages(&mut picker, &engine);
        assert!(
            !late
                .screen
                .references()
                .any(|row| Some(&row.id) == late.highlight.as_ref())
        );
        if arrow {
            let up = act(
                &mut picker,
                &engine,
                json!({"intent":"move","step":-1,"shown":old.revision}),
            );
            assert!(!up.citation_decided);
        }
        let add = act(&mut picker, &engine, json!({"intent":"add","shown":old.revision}));
        assert_eq!(add.query, BIRD_QUERY);
        assert!(
            add.citation
                .iter()
                .all(|entry| !entry.added && entry.details.locator.is_none())
        );
    }
    let mut picker = bird_picker(&engine);
    let late = bird_passages(&mut picker, &engine);
    act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":late.revision}),
    );
    let chosen = act(&mut picker, &engine, json!({"intent":"add","shown":late.revision}));
    assert_eq!(chosen.citation.len(), 1);
    assert!(chosen.citation[0].added && chosen.citation[0].details.locator.is_none());
}

#[test]
fn staging_a_passage_opens_the_ordinary_paper_from_the_shelf() {
    let (_home, engine) = indexed_birds(BIRD_SENTENCE);
    for toggle in [false, true] {
        let mut picker = bird_picker(&engine);
        let late = bird_passages(&mut picker, &engine);
        let chosen = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":-1,"shown":late.revision}),
        );
        let item = chosen.highlight.unwrap();
        let staged = if toggle {
            act(&mut picker, &engine, json!({"intent":"toggle","item":item}));
            typed(&mut picker, &engine, "")
        } else {
            act(&mut picker, &engine, json!({"intent":"add","shown":chosen.revision}))
        };
        let entry = &staged.citation[0];
        assert!(entry.added && entry.row.sentence.is_none() && entry.row.match_reasons.is_empty());
        let opened = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item,
                    action: PickerRowAction::OpenPdf,
                },
            )
            .unwrap();
        assert!(matches!(opened.effect, Some(PickerEffect::Open { page: None, .. })));
    }
}

#[test]
fn late_passages_and_the_chosen_sentence_are_spoken() {
    let (_home, engine) = indexed_birds(BIRD_SENTENCE);
    let mut picker = bird_picker(&engine);
    let late = bird_passages(&mut picker, &engine);
    let arrival = late.announcement.unwrap().results.unwrap();
    assert!(arrival.count.unwrap().contains("similar passage"));
    assert!(arrival.selection.is_none());
    let mut moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":late.revision}),
    );
    picker
        .announcements
        .update(&mut moved, announcements::Change::Edit, Language::English);
    let spoken = moved.announcement.unwrap().results.unwrap().selection.unwrap();
    assert!(spoken.contains("Similar, not exact") && spoken.contains(BIRD_SENTENCE));
}

#[test]
fn a_late_passage_waits_for_a_choice_and_never_supplies_a_citation_page() {
    let sentence = "Nesting gulls shelter from winter storms.";
    let (_home, engine) = indexed_birds(sentence);
    let request = serde_json::from_value(json!({"query":"nesting gulls shelter"})).unwrap();
    let exact = engine.command_search(&request, &Cancellation::default()).unwrap();
    assert_eq!(exact.hits.len(), 1);
    assert!(exact.passage_query("nesting gulls shelter").is_none());
    let mut opening = ready_library();
    opening.library.as_mut().unwrap().kind = LibraryKind::Zotero;
    let mut picker = PickerSession::default();
    picker.open(&engine, opening, scope("apa"), vec![], Language::English, None);
    let (send, woken) = std::sync::mpsc::channel();
    picker.wake = Some(Arc::new(move || {
        let _ = send.send(());
    }));
    let query = "The gull nests were sheltered during the winter gales";
    let first = typed(&mut picker, &engine, query);
    assert!(first.screen.references().next().is_none());
    let due = picker.passage_deadline().unwrap();
    picker.start_passages(&engine, due - std::time::Duration::from_millis(1));
    assert_eq!(picker.passage_deadline(), Some(due));
    // Even an answer already on its way is discarded by the next key.
    picker.start_passages(&engine, picker.passage_deadline().unwrap());
    woken.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    typed(&mut picker, &engine, "zirconium");
    assert!(picker.search_late(&engine).is_none());
    typed(&mut picker, &engine, query);
    picker.start_passages(&engine, picker.passage_deadline().unwrap());
    let late = wait_for_passages(&mut picker, &engine, &woken);
    let section = late
        .screen
        .sections
        .iter()
        .find(|section| section.kind == PickerSectionKind::Closest && !section.rows.is_empty())
        .unwrap();
    assert!(section.heading);
    assert_eq!(section.title.as_deref(), Some("Closest passages"));
    let row = &section.rows[0];
    assert_eq!(row.sentence.as_ref().unwrap().words[0].text, sentence);
    assert!(
        row.match_reasons
            .iter()
            .any(|reason| reason.contains("Similar, not exact"))
    );
    assert!(row.match_reasons.iter().any(|reason| reason == "near page 1"));
    assert_eq!(late.highlight, first.highlight);
    assert!(late.citation.is_empty());
    assert!(late.screen.preview.is_none());
    assert!(!matches!(late.screen.enter_action, Some(PickerEnterAction::Deliver)));
    // Return can run the already marked lookup. Keep its consent prompt out of the arrow test.
    let mut blind = bird_picker(&engine);
    let offered = bird_passages(&mut blind, &engine);
    let pressed = press_return(&mut blind, &engine, &offered);
    assert!(pressed.deliver.is_none() && pressed.citation.is_empty());
    let queued = act(&mut picker, &engine, json!({"intent":"add","shown":first.revision}));
    assert!(queued.citation.is_empty());
    // The lookup command sits below the passage.
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":queued.revision}),
    );
    assert_eq!(moved.highlight.as_ref(), Some(&row.id));
    assert!(moved.citation[0].details.locator.is_none());
    let at = picker.peek_location(moved.revision, &row.id).unwrap();
    assert!(at.printed.is_none() && at.quote.is_none());
    assert_eq!(at.words.as_deref(), Some(query));
    let passage = picker.shown_passage(&row.id, at.words.as_deref().unwrap()).unwrap();
    assert!(passage.place(sentence).is_some());
    assert_eq!(
        passage.source.as_ref().unwrap().0,
        crate::picker::pdf_places::key(&row.id, "PDFILE01")
    );
    for action in [PickerRowAction::OpenPdf, PickerRowAction::OpenPdfInZotero] {
        let opened = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item: row.id.clone(),
                    action,
                },
            )
            .unwrap();
        let Some(PickerEffect::Open { uri, page }) = opened.effect else {
            panic!()
        };
        if action == PickerRowAction::OpenPdf {
            assert!(uri.ends_with("/PDFILE01/invented.pdf"), "{uri}");
            assert_eq!(page.map(|p| p.get()), Some(1));
        } else {
            assert!(uri.ends_with("/PDFILE01?page=1"), "{uri}");
        }
    }
    let shown = picker.state(&engine);
    let drag = picker
        .drag(
            &engine,
            PickerDragRequest {
                revision: shown.revision,
                item: Some(row.id.clone()),
            },
        )
        .unwrap();
    assert!(!drag.text.contains("p. 1"), "{}", drag.text);
    let copied = picker
        .act(
            &engine,
            PickerIntent::RowAction {
                item: row.id.clone(),
                action: PickerRowAction::CopyCitation,
            },
        )
        .unwrap();
    assert_eq!(copied.effect, Some(PickerEffect::CopyCitation { content: drag }));
    let sent = press_return(&mut picker, &engine, &copied);
    assert!(sent.deliver.is_some());
    assert!(sent.citation[0].details.locator.is_none());
    let staged = act(&mut picker, &engine, json!({"intent":"add","shown":sent.revision}));
    assert!(staged.citation[0].added && staged.citation[0].details.locator.is_none());
}

#[cfg(unix)]
#[test]
fn a_single_search_wakes_when_a_replaced_pdf_is_ready() {
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
    let home = crate::test_support::scratch().unwrap();
    let root = home.path();
    let bib = root.join("birds.bib");
    let pdf = root.join("birds.pdf");
    fs::write(&bib, "@book{birds,title={Atlas},file={:birds.pdf:PDF}}").unwrap();
    fs::write(&pdf, b"%PDF-1.7\n").unwrap();
    let reader = root.join("reader");
    fs::write(
        &reader,
        r#"#!/bin/sh
if grep -q replaced; then
    while [ ! -f "$0.continue" ]; do sleep 0.05; done
    word=gannets
else
    word=sparrows
fi
printf '{"read":{"pages":1,"labels":null,"text":["%s"]}}' "$word"
"#,
    )
    .unwrap();
    fs::set_permissions(&reader, fs::Permissions::from_mode(0o700)).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(reader));
    let cancel = Cancellation::default();
    engine.open_file_id(&bib, &cancel).unwrap();
    let request = serde_json::from_value(json!({"query":"sparrows"})).unwrap();
    assert_eq!(engine.command_search(&request, &cancel).unwrap().hits.len(), 1);
    let mut picker = session(&engine, "pandoc");
    let (send, wake) = std::sync::mpsc::channel();
    picker.wake = Some(std::sync::Arc::new(move || {
        let _ = send.send(());
    }));
    fs::write(&pdf, b"%PDF-1.7\nreplaced").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    let first = typed(&mut picker, &engine, "gannets");
    fs::write(root.join("reader.continue"), []).unwrap();
    assert!(titles(&first).is_empty());
    wake.recv_timeout(Duration::from_secs(5)).unwrap();
    let next = picker.search_late(&engine).unwrap();
    assert_eq!(titles(&next).len(), 1);
    assert!(picker.search_late(&engine).is_none());
}

/// Right after a start the words inside PDFs are still being read. The search
/// runs again by itself, unless its screen is the same or already in use: a new
/// screen would close an open Peek.
#[test]
fn a_search_before_the_words_in_pdfs_runs_again_with_them() {
    for (query, used, again) in [
        ("marbled gannets", false, true),
        ("marbled gannets", true, false),
        ("zirconium", false, true),
    ] {
        let (_home, engine) = indexed_birds("Two harbours. Marbled gannets nest late. An end.");
        let mut session = session(&engine, "pandoc");
        let (send, woken) = std::sync::mpsc::channel();
        session.wake = Some(std::sync::Arc::new(move || send.send(()).unwrap()));
        let typed = session
            .act(&engine, PickerIntent::Type { query: query.into() })
            .unwrap();
        if used {
            session
                .act(
                    &engine,
                    PickerIntent::Add {
                        shown: None,
                        details: None,
                    },
                )
                .unwrap();
        }
        // A quick reader can have the words before the search; then nothing is late.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut late = Vec::new();
        while engine.words_unread(None).is_some() {
            assert!(std::time::Instant::now() < end, "the words are never read");
            late.extend(session.search_late(&engine));
            std::thread::yield_now();
        }
        late.extend(session.search_late(&engine));
        assert!(session.search_late(&engine).is_none(), "once is enough");
        assert!(late.len() <= usize::from(again), "{query}");
        if !late.is_empty() {
            woken.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
        }
        if !used {
            let state = late.first().unwrap_or(&typed);
            let [row] = &state.screen.sections[0].rows[..] else {
                panic!("{query}")
            };
            if query == "zirconium" {
                assert!(
                    state
                        .reads_as
                        .as_ref()
                        .is_none_or(|text| !text.contains("still reading"))
                );
            } else {
                let sentence = row.sentence.as_ref().unwrap();
                let words = sentence.words.iter().map(|words| (words.text.as_str(), words.found));
                assert_eq!(
                    words.collect::<Vec<_>>(),
                    [("Marbled gannets", true), (" nest late.", false)]
                );
                assert_eq!(sentence.place, "In the PDF");
                let request = PickerPeekRequest {
                    item: row.id.clone(),
                    revision: state.revision,
                    include_pdf: None,
                };
                let peek = session.peek(&engine, request).unwrap();
                assert!(peek.sentence.is_none(), "The opened PDF supplies its own sentence");
            }
        }
    }
}

#[test]
fn down_moves_on_the_screen_it_was_pressed_on() {
    let book = |id: &str, title: &str, who: &str, year: i32| json!({"id":id, "title":title, "type":"book", "keyword":"mineral", "author":[{"family":who}], "issued":{"date-parts":[[year]]}});
    let (_dir, engine) = library(vec![
        book("atlas", "Quartzite atlas", "Taylor", 2026),
        book("census", "A quartz census", "Vale", 2020),
    ]);
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "quartz");
    assert_eq!(selected(&shown), "A quartz census");
    assert_eq!(titles(&shown)[1].1, "Quartzite atlas");
    // The new list has them the other way round, and nobody has seen it when Down and Return are pressed.
    let unseen = typed(&mut picker, &engine, "mineral, quart");
    assert_eq!(titles(&unseen)[1].1, "A quartz census");
    act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":shown.revision}),
    );
    typed(&mut picker, &engine, "mineral, quartz, p. 23");
    let state = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","shown":shown.revision,"run_action":true}),
    );
    assert!(state.deliver.is_some());
    assert_eq!(state.citation[0].row.title, "Quartzite atlas");
    assert_eq!(state.citation[0].details.locator.as_ref().unwrap().value, "23");
}

/// The library is read again while a page is typed, and one of the answers misses the chosen row.
#[test]
fn a_choice_missing_from_one_answer_comes_back_with_its_row() {
    let book = |id: &str, title: &str, who: &str, year: i32| json!({"id":id, "title":title, "type":"book", "author":[{"family":who}], "issued":{"date-parts":[[year]]}});
    let books = [
        book("atlas", "Quartzite atlas", "Taylor", 2026),
        book("census", "A quartz census", "Vale", 2020),
    ];
    for rest in [&["quar, p. 23"][..], &["quar,", "quar, p", "quar, p. 2", "quar, p. 23"]] {
        let (dir, engine) = library(books.to_vec());
        let path = dir.path().join("invented.csljson");
        let mut picker = session(&engine, "apa");
        let shown = typed(&mut picker, &engine, "quar");
        assert_eq!(selected(&shown), "Quartzite atlas");
        let down = json!({"intent":"move","step":1,"shown":shown.revision});
        let moved = act(&mut picker, &engine, down);
        assert_eq!(selected(&moved), "A quartz census");
        for held in [&books[..1], &books[..]] {
            std::fs::write(&path, serde_json::to_vec(held).unwrap()).unwrap();
            engine.open_file_id(&path, &Cancellation::default()).unwrap();
            picker.refresh(&engine);
        }
        assert_eq!(selected(&picker.state(&engine)), "A quartz census");
        for query in rest {
            assert_eq!(
                selected(&typed(&mut picker, &engine, query)),
                "A quartz census",
                "{query}"
            );
        }
        let state = picker.state(&engine);
        let enter = json!({"intent":"enter","shown":state.revision,"run_action":true});
        let sent = act(&mut picker, &engine, enter);
        assert!(sent.deliver.is_some());
        assert_eq!(sent.citation[0].row.title, "A quartz census");
        assert_eq!(sent.citation[0].details.locator.as_ref().unwrap().value, "23");
    }
}

fn click(shown: &PickerState, item: &ItemRef) -> serde_json::Value {
    json!({"intent":"enter","shown":shown.revision,"clicked":item,"run_action":false,"press":7})
}

#[test]
fn click_number_two_while_the_library_loads() {
    let (_dir, engine) = keepers();
    let mut picker = PickerSession::default();
    let mut loading = ready_library();
    loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
    picker.open(&engine, loading, scope("pandoc"), vec![], Language::English, None);
    let shown = typed(&mut picker, &engine, "lantern");
    let second = &titles(&shown)[1].0;
    assert_ne!(shown.highlight.as_ref(), Some(second));
    let held = act(&mut picker, &engine, click(&shown, second));
    assert_eq!(held.highlight.as_ref(), Some(second));
    assert!(held.deliver.is_none());
    let ready = picker.complete_library(&engine, ready_library(), None);
    assert_eq!(ready.deliver.unwrap().press, 7);
    assert_eq!(&ready.citation[0].row.id, second);
    let later = typed(&mut picker, &engine, "lantern, p. 23");
    assert_eq!(&later.citation[0].row.id, second);
    assert_eq!(later.citation[0].details.locator.as_ref().unwrap().value, "23");
    assert!(later.deliver.is_none());
}

#[test]
fn click_after_add_keeps_the_first_reference() {
    let (_dir, engine) = two_books();
    let (vale, fen) = ids(&engine);
    let mut picker = with_recent(&engine, vec![vale.clone(), fen.clone()]);
    typed(&mut picker, &engine, "vale");
    let shelf = act(&mut picker, &engine, json!({"intent":"add"}));
    let sent = act(&mut picker, &engine, click(&shelf, &fen));
    assert!(sent.deliver.is_some());
    assert_eq!(
        sent.citation.iter().map(|entry| &entry.row.id).collect::<Vec<_>>(),
        [&fen, &vale]
    );
}

#[test]
fn click_as_search_empties_follows_a_moved_row_and_ignores_a_missing_one() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let rows = titles(&typed(&mut picker, &engine, "lantern"));
    let mut picker = with_recent(&engine, vec![rows[2].0.clone(), rows[0].0.clone()]);
    let shown = typed(&mut picker, &engine, "lantern");
    let empty = typed(&mut picker, &engine, "");
    assert_eq!(titles(&shown)[0], rows[0]);
    assert_eq!(titles(&empty)[1], rows[0]);
    assert!(!titles(&empty).contains(&rows[1]));
    let gone = act(&mut picker, &engine, click(&shown, &rows[1].0));
    assert!(gone.deliver.is_none());
    assert_eq!(gone.highlight, empty.highlight);
    let sent = act(&mut picker, &engine, click(&shown, &rows[0].0));
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, rows[0].0);
}

#[test]
fn two_arrows_on_one_screen_move_twice() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "lantern");
    for index in [1, 2] {
        let moved = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":1,"shown":shown.revision}),
        );
        assert_eq!(selected(&moved), titles(&shown)[index].1);
    }
    typed(&mut picker, &engine, "lantern, p. 23");
    let sent = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","shown":shown.revision,"run_action":true}),
    );
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].row.id, titles(&shown)[2].0);
}

#[test]
fn down_without_a_matching_row_shows_the_choice_before_return_cites_it() {
    let (_dir, engine) = keepers();
    for query in ["lantern", "no such book"] {
        let mut picker = session(&engine, "apa");
        let shown = typed(&mut picker, &engine, query);
        let newest = typed(&mut picker, &engine, "keepers");
        assert_eq!(titles(&newest).len(), 1);
        assert_ne!(titles(&shown).get(1), titles(&newest).first());
        let down = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":1,"shown":shown.revision}),
        );
        assert!(!down.citation_decided);
        let enter = |revision: u64| json!({"intent":"enter","shown":revision,"run_action":true});
        let first = act(&mut picker, &engine, enter(shown.revision));
        assert!(first.deliver.is_none());
        typed(&mut picker, &engine, "keepers, p. 23");
        let sent = act(&mut picker, &engine, enter(first.revision));
        assert!(sent.deliver.is_some());
        assert_eq!(sent.citation[0].row.id, titles(&newest)[0].0);
    }
}

#[test]
fn down_cannot_run_a_command_that_was_not_on_screen() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let shown = commands(&mut picker, &engine, "zzzzzz");
    assert!(shown.highlight.is_none());
    // A command typed out runs at once, however fast Return follows.
    commands(&mut picker, &engine, "reload");
    let enter = |revision: u64| json!({"intent":"enter","shown":revision,"run_action":true});
    assert!(act(&mut picker, &engine, enter(shown.revision)).effect.is_some());
    let shown = commands(&mut picker, &engine, "zzzzzz");
    commands(&mut picker, &engine, "reload");
    act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":shown.revision}),
    );
    let first = act(&mut picker, &engine, enter(shown.revision));
    assert!(first.effect.is_none() && first.palette.is_some());
    assert!(act(&mut picker, &engine, enter(first.revision)).effect.is_some());
}

#[test]
fn an_arrow_after_a_click_starts_from_the_clicked_row() {
    let (_dir, engine) = keepers();
    let mut picker = session(&engine, "apa");
    let shown = typed(&mut picker, &engine, "lantern");
    let rows = titles(&shown);
    act(&mut picker, &engine, json!({"intent":"highlight","item":rows[1].0}));
    let down = json!({"intent":"move","step":1,"shown":shown.revision});
    assert_eq!(selected(&act(&mut picker, &engine, down)), rows[2].1);
}

#[test]
fn a_bare_record_id_is_not_a_citation_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("books.json");
    std::fs::write(&path, r#"[{"id":"SYNTH567","type":"book","title":"Invented Atlas"}]"#).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine.open_file_id(&path, &cancel).unwrap();
    let found = search(
        &engine,
        "Atlas",
        &[],
        Language::English,
        SearchPresentation::default(),
        &cancel,
    )
    .unwrap();
    assert_eq!(found.sections[0].rows[0].citation_key, None);
}

#[test]
fn unread_pdf_only_explains_a_miss_after_reading_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("coast.bib");
    std::fs::write(&bib, "@book{wharf,title={Quiet harbor},file={wharf.pdf}}").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&bib, &Cancellation::default()).unwrap();
    assert!(find(&engine, "harbor", &[], Language::English).hint.is_none());
    let mut picker = session(&engine, "pandoc");
    let missed = act(&mut picker, &engine, json!({"intent":"type","query":"sundial"}));
    assert!(missed.reads_as.unwrap().contains("reading switched off"));
}

fn ordered_books() -> (tempfile::TempDir, Engine, PickerSession) {
    let (dir, engine) = library(vec![
        json!({"id":"v","type":"book","title":"Lanterns","author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}}),
        json!({"id":"f","type":"book","title":"Bridges","author":[{"family":"Fen"}],"issued":{"date-parts":[[2023]]}}),
        json!({"id":"e","type":"book","title":"Rivers","author":[{"family":"Fen"}],"issued":{"date-parts":[[2020]]}}),
    ]);
    let mut picker = session(&engine, "apa");
    for query in ["lanterns", "bridges"] {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        act(&mut picker, &engine, json!({"intent":"add"}));
    }
    (dir, engine, picker)
}

fn shown_titles(state: &PickerState) -> Vec<&str> {
    state.citation.iter().map(|entry| entry.row.title.as_str()).collect()
}

#[test]
fn shown_order_three_and_same_author() {
    let (_dir, e, mut p) = ordered_books();
    act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    assert_eq!(
        shown_titles(&act(&mut p, &e, json!({"intent":"add"}))),
        ["Rivers", "Bridges", "Lanterns"]
    );
}

#[test]
fn shown_order_numbered_and_late_preview() {
    let (_dir, e, mut p) = ordered_books();
    p.defer_preview(true);
    let pending = act(&mut p, &e, json!({"intent":"use-format","id":"ieee"}));
    assert!(pending.screen.preview_pending);
    assert_eq!(shown_titles(&pending), ["Bridges", "Lanterns"]);
    assert_eq!(shown_titles(&p.state(&e)), ["Lanterns", "Bridges"]);
}

#[test]
fn shown_order_keep_and_undo() {
    let (_dir, e, mut p) = ordered_books();
    for (on, expected) in [(true, ["Lanterns", "Bridges"]), (false, ["Bridges", "Lanterns"])] {
        assert_eq!(
            shown_titles(&act(&mut p, &e, json!({"intent":"keep-order","on":on}))),
            expected
        );
    }
    assert_eq!(
        shown_titles(&act(&mut p, &e, json!({"intent":"undo"}))),
        ["Lanterns", "Bridges"]
    );
}

#[test]
fn shown_order_move_and_undo() {
    let (_dir, e, mut p) = ordered_books();
    let row = p.state(&e).citation[1].row.id.clone();
    let moved = act(&mut p, &e, json!({"intent":"reorder","item":row,"step":-1}));
    assert_eq!(shown_titles(&moved), ["Lanterns", "Bridges"]);
    assert!(moved.keep_order);
    let undone = act(&mut p, &e, json!({"intent":"undo"}));
    assert!(!undone.keep_order);
    assert_eq!(shown_titles(&undone), ["Bridges", "Lanterns"]);
}

#[test]
fn shown_order_page() {
    let (_dir, e, mut p) = ordered_books();
    let target = p.state(&e).citation[1].edit_target.clone();
    let edited = act(
        &mut p,
        &e,
        json!({"intent":"details","target":target,"details":{"locator":{"term":"page","value":"17"}}}),
    );
    assert_eq!(
        edited
            .citation
            .iter()
            .find(|entry| entry.note.is_some())
            .unwrap()
            .row
            .title,
        "Lanterns"
    );
}

#[test]
fn shown_order_backspace() {
    let (_dir, e, mut p) = ordered_books();
    let shown = p.state(&e).revision;
    assert_eq!(
        shown_titles(&act(&mut p, &e, json!({"intent":"backspace","shown":shown}))),
        ["Bridges"]
    );
    assert_eq!(
        shown_titles(&act(&mut p, &e, json!({"intent":"undo"}))),
        ["Bridges", "Lanterns"]
    );
}

#[test]
fn shown_order_backspace_twice_spares_a_later_addition() {
    let (_dir, e, mut p) = ordered_books();
    let screen = act(&mut p, &e, json!({"intent":"use-format","id":"ieee"}));
    let back = json!({"intent":"backspace","shown":screen.revision});
    act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    act(&mut p, &e, json!({"intent":"add"}));
    assert_eq!(shown_titles(&act(&mut p, &e, back.clone())), ["Lanterns", "Rivers"]);
    assert_eq!(shown_titles(&act(&mut p, &e, back)), ["Rivers"]);
}

#[test]
fn shown_order_backspace_spares_the_first_occurrence() {
    let (_dir, e, mut p) = ordered_books();
    let first = p.state(&e).citation[1].edit_target.occurrence;
    let twice = act(&mut p, &e, json!({"intent":"repeat","occurrence":first}));
    assert_eq!(shown_titles(&twice), ["Bridges", "Lanterns", "Lanterns"]);
    let back = json!({"intent":"backspace","shown":twice.revision});
    let once = act(&mut p, &e, back);
    assert_eq!(shown_titles(&once), ["Bridges", "Lanterns"]);
    assert_eq!(once.citation[1].edit_target.occurrence, first);
    let target = &once.citation[1].edit_target;
    act(
        &mut p,
        &e,
        json!({"intent":"remove","item":target.item,"occurrence":first}),
    );
    let stale = act(&mut p, &e, json!({"intent":"backspace","shown":once.revision}));
    assert_eq!(shown_titles(&stale), ["Bridges"]);
}

fn add_from_details(screen: &PickerState, index: usize) -> serde_json::Value {
    json!({"intent":"add","shown":screen.revision,"details":screen.citation[index].row.id})
}

#[test]
fn add_from_details_of_a_kept_reference_leaves_the_search_alone() {
    let (_dir, e, mut p) = ordered_books();
    let screen = act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    let next = act(&mut p, &e, add_from_details(&screen, 1));
    assert_eq!(next.query, "rivers");
    assert!(!next.query_set && !next.citation[0].added);
}

#[test]
fn add_from_details_keeps_the_proposal() {
    let (_dir, e, mut p) = ordered_books();
    let screen = act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    let next = act(&mut p, &e, add_from_details(&screen, 0));
    assert!(next.query_set && next.query.is_empty());
    assert!(next.citation[0].added);
}

#[test]
fn add_from_details_skips_a_replacement_proposal() {
    let (_dir, e, mut p) = ordered_books();
    let screen = act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    act(&mut p, &e, json!({"intent":"start-over"}));
    act(&mut p, &e, json!({"intent":"type","query":"bridges"}));
    let next = act(&mut p, &e, add_from_details(&screen, 0));
    assert_eq!(next.query, "bridges");
    assert!(!next.citation[0].added);
}

#[test]
fn shown_order_pending_keeps_the_proposed_row() {
    let (_dir, e, mut p) = ordered_books();
    let proposed = act(&mut p, &e, json!({"intent":"type","query":"rivers"}));
    assert!(!proposed.citation[0].added);
    p.defer_preview(true);
    let pending = act(&mut p, &e, json!({"intent":"use-format","id":"ieee"}));
    assert!(pending.screen.preview_pending);
    assert_eq!(shown_titles(&pending), shown_titles(&proposed));
}

#[test]
fn details_tab_order_reaches_show_as_after_the_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new().unwrap();
    let opened = open_result(
        &dir.path().join("settings.json"),
        Destination::App { app: None, site: None },
        None,
        LibraryRead::Read(None),
        Language::English,
        |scope, opening| {
            PickerSession::default().open(&engine, opening, scope.clone(), Vec::new(), Language::English, None)
        },
    );
    assert_eq!(
        serde_json::to_value(opened).unwrap()["details_tab_order"],
        json!(["locator-kind", "locator-value", "prefix", "suffix", "show-as"])
    );
}

#[test]
fn unavailable_style_stays_visible_and_cannot_be_copied() {
    let (_dir, engine) = two_books();
    for id in ["custom-0123456789abcdef0123456789abcdef", "future-style"] {
        let mut saved = crate::settings::Settings::default();
        saved.portable.output = Some(id.into());
        let scope = super::format_scope::for_destination(&saved, None, None);
        assert_eq!(scope.format.as_deref(), Some(id));
        let mut picker = PickerSession::default();
        picker.open(&engine, ready_library(), scope, Vec::new(), Language::English, None);
        let state = typed(&mut picker, &engine, "vale");
        assert_eq!(state.screen.format_name, "Style missing");
        assert_eq!(state.screen.format_accessibility_label, state.screen.format_name);
        let notice = state.screen.notice.unwrap();
        assert_eq!(
            notice.text,
            "The style you chose is missing. Add its .csl file in Settings › Citing, or choose another."
        );
        assert!(notice.status.unwrap().fix == Some(PickerFix::ChooseFormat));
        assert!(!state.screen.preview_pending && state.screen.shown_preview.is_none());
        assert!(state.screen.preview.is_none());
    }
}

#[test]
fn a_page_does_not_decide_a_tie_at_a_semicolon() {
    let (_dir, engine) = ambiguous_books();
    let mut picker = session(&engine, "apa");
    let page = typed(&mut picker, &engine, "imaginary, p. 23");
    assert!(!page.citation_decided);
    let next = typed(&mut picker, &engine, "imaginary, p. 23;");
    assert!(next.citation.is_empty());
    assert!(press_return(&mut picker, &engine, &next).deliver.is_none());
}

#[test]
fn a_stale_arrow_cannot_add_an_unseen_guess() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let shown = typed(&mut picker, &engine, "bridges");
    typed(&mut picker, &engine, "lanterms");
    act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":shown.revision}),
    );
    let page = typed(&mut picker, &engine, "lanterms, p. 23");
    assert!(!page.citation_decided);
    assert_eq!(page.citation[0].row.title, "Imaginary lanterns");
    assert!(press_return(&mut picker, &engine, &shown).deliver.is_none());
    let queued = act(&mut picker, &engine, json!({"intent":"add","shown":shown.revision}));
    assert!(!queued.citation[0].added);
    let add = act(&mut picker, &engine, json!({"intent":"add"}));
    assert!(!add.citation[0].added);
    assert_eq!(add.query, "lanterms, p. 23");
    let next = typed(&mut picker, &engine, "lanterms, p. 23; bridges");
    assert!(press_return(&mut picker, &engine, &next).deliver.is_none());
}

#[test]
fn only_the_reply_that_sets_the_search_replaces_it() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "pandoc");
    let shown = typed(&mut picker, &engine, "bridges");
    picker.defer_preview(true);
    let fast = typed(&mut picker, &engine, "lanterns");
    assert!(fast.screen.preview_pending);
    let preview = picker.state(&engine);
    let redraw = picker.act(&engine, PickerIntent::RefreshNotice {}).unwrap();
    let down = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":shown.revision}),
    );
    let enter = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","shown":shown.revision,"run_action":true}),
    );
    let page = typed(&mut picker, &engine, "lanterns, p. 23");
    let add = picker
        .act(
            &engine,
            PickerIntent::Add {
                shown: None,
                details: None,
            },
        )
        .unwrap();
    assert!(add.citation[0].added);
    assert_eq!(add.citation[0].details.locator.as_ref().unwrap().value, "23");
    let undo = picker.act(&engine, PickerIntent::Undo).unwrap();
    let offer = act(
        &mut picker,
        &engine,
        json!({"intent":"suggest","source":"clipboard","text":"@vale2024"}),
    );
    assert!(offer.suggestion.is_some());
    let taken = picker
        .act(
            &engine,
            PickerIntent::CiteSuggestion {
                offer: offer.suggestion.unwrap().offer,
            },
        )
        .unwrap();
    assert!(taken.citation[0].added);
    typed(&mut picker, &engine, "bridges");
    let clear = picker.act(&engine, PickerIntent::ClearSearch).unwrap();
    typed(&mut picker, &engine, "vale");
    let start = picker.act(&engine, PickerIntent::StartOver).unwrap();

    let mut loading = ready_library();
    loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
    let switched = picker.open(&engine, loading, scope("pandoc"), vec![], Language::English, None);
    let loading = typed(&mut picker, &engine, "lanterns");
    let held = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","press":4,"shown":loading.revision,"run_action":true}),
    );
    let ready = picker.complete_library(&engine, ready_library(), None);
    assert_eq!(ready.deliver.as_ref().unwrap().press, 4);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    picker.set_library_undo(crate::settings::LibraryUndo {
        token: 1,
        shown_until: until,
        until,
    });
    typed(&mut picker, &engine, "bridges");
    let back = picker.act(&engine, PickerIntent::Undo).unwrap();
    assert_eq!(picker.undone_library, Some(1));

    for (name, reply, set, words) in [
        ("changed list", fast, false, "lanterns"),
        ("pushed preview", preview, false, "lanterns"),
        ("redrawn list", redraw, false, "lanterns"),
        ("down", down, false, "lanterns"),
        ("return", enter, false, "lanterns"),
        ("page", page, false, "lanterns, p. 23"),
        ("add with page", add, true, ""),
        ("undo citation", undo, false, ""),
        ("suggestion", taken, false, ""),
        ("clear", clear, true, ""),
        ("start over", start, true, ""),
        ("switch", switched, true, ""),
        ("held return", held, false, "lanterns"),
        ("library ready", ready, false, "lanterns"),
        ("undo switch", back, false, "bridges"),
    ] {
        assert_eq!((reply.query_set, reply.query.as_str()), (set, words), "{name}");
    }
}

#[test]
fn a_number_in_a_doi_is_still_a_typed_page() {
    let (_dir, engine) = library(vec![json!({
        "id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns", "type":"article-journal",
        "author":[{"family":"Vale","given":"Mira"}], "issued":{"date-parts":[[2024]]}, "DOI":"10.1234/invented"
    })]);
    let mut picker = session(&engine, "apa");
    for page in ["10", "12"] {
        let state = act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":format!("vale {page}")}),
        );
        assert_eq!(state.screen.preview.unwrap().text, format!("(Vale, 2024, p. {page})"));
    }
}

/// The command panel, with `query` typed in it.
fn commands(picker: &mut PickerSession, engine: &Engine, query: &str) -> PickerState {
    act(picker, engine, json!({"intent":"open-palette"}));
    act(picker, engine, json!({"intent":"type","query":query}))
}

/// Return on the screen that `state` showed.
fn press_return(picker: &mut PickerSession, engine: &Engine, state: &PickerState) -> PickerState {
    act(
        picker,
        engine,
        json!({"intent":"enter","shown":state.revision,"seen":state.highlight,"run_action":true}),
    )
}

fn commands_shown(state: &PickerState) -> Vec<PickerActionId> {
    let rows = state.screen.sections.iter().flat_map(|section| &section.rows);
    rows.filter_map(|row| row.command).collect()
}

/// References whose titles use the words that name commands.
fn titles_like_commands() -> (tempfile::TempDir, Engine) {
    let book = |id: &str, title: &str| {
        json!({"id":id,"citation-key":id,"title":title,"type":"book",
            "author":[{"family":"Vale","given":"Mira"}],"issued":{"date-parts":[[2021]]}})
    };
    library(vec![
        book("export", "Exporting the Marsh"),
        book("share", "Share of the Harbour"),
        book("settings", "Settings of a Quiet Valley"),
        book("undo", "Undoing Knots"),
    ])
}

#[test]
fn a_word_in_a_title_finds_the_paper_and_its_command_waits_below() {
    let (_dir, engine) = titles_like_commands();
    let mut picker = session(&engine, "apa");
    for (word, key) in [
        ("settings", "settings"),
        ("export", "export"),
        ("share", "share"),
        ("undo", "undo"),
    ] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":word}));
        assert_eq!(state.highlight.as_ref().unwrap().key, format!("record:{key}"), "{word}");
        let rows: Vec<_> = state.screen.sections.iter().flat_map(|section| &section.rows).collect();
        assert!(rows[0].command.is_none(), "{word}: the paper comes first");
        let first = rows.iter().position(|row| row.command.is_some()).unwrap_or(rows.len());
        assert!(rows[first..].iter().all(|row| row.command.is_some()), "{word}");
        assert!(rows.len() - first <= 3, "{word}");
        assert!(
            matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver)),
            "{word}"
        );
    }

    let state = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    assert_eq!(commands_shown(&state), [PickerActionId::Settings]);
    let cited = press_return(&mut picker, &engine, &state);
    assert!(
        cited.deliver.is_some() && cited.effect.is_none(),
        "Return cites the paper"
    );
}

#[test]
fn a_command_below_runs_once_the_person_moves_to_it() {
    let (_dir, engine) = titles_like_commands();
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    let paper = state.highlight.clone();
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":state.revision}),
    );
    assert_ne!(moved.highlight, paper);
    assert!(matches!(moved.screen.enter_action, Some(PickerEnterAction::RunPalette)));
    assert!(
        moved.citation.iter().all(|entry| entry.added),
        "no paper is offered beside it"
    );
    let mut other = session(&engine, "apa");
    act(&mut other, &engine, json!({"intent":"type","query":"settings"}));
    act(
        &mut other,
        &engine,
        json!({"intent":"highlight","item":moved.highlight}),
    );
    let added = act(&mut other, &engine, json!({"intent":"add"}));
    assert!(added.citation.is_empty(), "nor added by its key");

    // Up goes back to the paper, and Return cites it again.
    let back = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":-1,"shown":moved.revision}),
    );
    assert_eq!(back.highlight, paper);
    assert!(press_return(&mut picker, &engine, &back).deliver.is_some());

    let state = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":state.revision}),
    );
    let ran = press_return(&mut picker, &engine, &moved);
    assert!(ran.deliver.is_none());
    assert_eq!(
        ran.effect,
        Some(PickerEffect::Run {
            action: PickerActionId::Settings
        })
    );
    assert_eq!(ran.query, "", "the word named the command, so it is done");
}

#[test]
fn a_click_runs_a_command_below_and_a_library_update_keeps_the_mark() {
    let (_dir, engine) = titles_like_commands();
    let mut picker = session(&engine, "apa");
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    let moved = act(
        &mut picker,
        &engine,
        json!({"intent":"move","step":1,"shown":state.revision}),
    );
    picker.set_choices(
        &engine,
        PickerChoices {
            details: RowDetails {
                authors: !RowDetails::default().authors,
                ..RowDetails::default()
            },
            ..PickerChoices::default()
        },
    );
    assert_eq!(picker.state(&engine).highlight, moved.highlight);
    let typed = act(&mut picker, &engine, json!({"intent":"type","query":"setting"}));
    assert_eq!(typed.highlight, state.highlight, "typing on returns to the papers");
    let ran = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"clicked":moved.highlight,"shown":typed.revision}),
    );
    assert!(ran.deliver.is_none() && ran.effect.is_some());
}

#[test]
fn a_command_is_marked_only_when_no_paper_fits_and_runs_only_once_seen() {
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let papers = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let state = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
    assert!(matches!(state.screen.enter_action, Some(PickerEnterAction::RunPalette)));
    assert!(state.screen.empty.is_none(), "the command is the answer");
    // Return was pressed while the papers still stood there.
    let early = act(
        &mut picker,
        &engine,
        json!({"intent":"enter","run_action":true,"shown":papers.revision,"seen":papers.highlight}),
    );
    assert!(early.deliver.is_none() && early.effect.is_none());
    assert!(press_return(&mut picker, &engine, &early).effect.is_some());

    // Two letters, a filter or a word that names nothing bring no command.
    for query in ["se", "author:settings", "settings of nowhere"] {
        let state = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert!(!commands_shown(&state).contains(&PickerActionId::Settings), "{query}");
    }
}

#[test]
fn the_panel_starts_with_the_marked_paper_and_keeps_the_list_behind() {
    let (_dir, engine) = titles_like_commands();
    let mut picker = session(&engine, "apa");
    let list = act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let open = act(&mut picker, &engine, json!({"intent":"open-palette"}));
    let panel = open.palette.unwrap();
    assert_eq!(panel.marked, list.highlight);
    let title = |state: &[PickerSection]| -> Vec<_> {
        state
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| row.title.clone())
            .collect()
    };
    let behind = title(&panel.behind);
    assert_eq!(behind, title(&list.screen.sections), "the list behind doesn't change");
    assert_eq!(panel.about.as_ref(), behind.first());
    assert_eq!(open.screen.sections[0].title.as_deref(), Some("This reference"));
}

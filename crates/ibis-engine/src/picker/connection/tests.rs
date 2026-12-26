use super::*;
use crate::{preview::PreviewTarget, request::ItemSelector};
use ibis_core::contract::preview::PreviewReply;
use serde_json::json;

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
        match self
            .picker
            .answer(method, &args, Instant::now(), |_| unreachable!())
            .unwrap()
        {
            Turned::Reply(result) => result.unwrap(),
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
        assert_eq!(notice.text, "One reference from an AI app waits for your answer");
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
fn held(items: &Value) -> crate::libreoffice::Asked {
    let json =
        json!({"citationID":"invented1", "properties":{"noteIndex":0}, "citationItems":items, "ibisManaged":true});
    crate::libreoffice::Asked {
        document: "invented document".into(),
        id: "b1".into(),
        code: format!("ZOTERO_ITEM CSL_CITATION {json} RNDinvented1"),
        style: Some("apa".into()),
    }
}

impl Switcher<'_> {
    fn edit(&mut self, asked: &crate::libreoffice::Asked) -> PickerState {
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
        let rows = state.screen.sections.into_iter().flat_map(|section| section.rows);
        rows.map(|row| (row.id, row.title)).collect::<Vec<_>>()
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
        let rows = state.screen.sections.into_iter().flat_map(|section| section.rows);
        rows.map(|row| row.title).collect::<Vec<_>>()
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
    use ibis_core::contract::{events::Event, home::*};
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
    let (wake, ready) = std::sync::mpsc::channel();
    window.picker.changes = Some(Arc::new(
        crate::events::Feed::default()
            .subscribe(None, move || {
                let _ = wake.send(());
            })
            .unwrap(),
    ));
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
        work: HomeWork::Share {
            source: HomePackSource::Selection {
                items: vec![selected, view.rows[0].item.clone()],
            },
            options: Default::default(),
        },
    };
    window.call(ShellMethod::HomeStart, json!(request));
    loop {
        ready.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        for change in window.picker.drain_changes() {
            if let Event::Job { job } = change.event
                && !job.running
            {
                assert!(
                    matches!(&job.result,Some(HomeResult::Pack{pack}) if pack.titles.len()==2),
                    "{}",
                    job.status
                );
                return;
            }
        }
    }
}

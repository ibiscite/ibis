mod files;
#[cfg(target_os = "linux")]
mod writer;
use super::*;
use crate::{preview::PreviewTarget, request::ItemSelector};
use ibis_core::contract::preview::PreviewReply;
use ibis_core::contract::settings::SettingsChangeRequest;
use serde_json::json;

#[test]
fn the_settings_window_asks_zotero_without_a_library_of_its_own() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    crate::write::serve_zotero(|line, _| {
        assert_eq!(line, "GET /api/", "Settings only asks which Zotero this is");
        (200, 1, json!(null))
    });
    crate::write::allow_in_zotero(false);
    let rig = zotero_rig(&server);
    rig.picker()
        .call(ShellMethod::SettingsChange, json!({"operation":"ask-zotero"}));
    assert!(crate::write::allow_in_zotero(true), "Zotero was asked");
}

#[test]
fn only_a_save_this_computers_zotero_refuses_has_it_ask() {
    use ibis_core::contract::{Language, write::WriteProblem};
    crate::write::serve_zotero(|line, _| unreachable!("{line}"));
    for (refusal, asks) in [
        (WriteProblem::ZoteroAuthorization, true),
        (WriteProblem::ZoteroKey, false),
        (WriteProblem::ZoteroReadOnly, false),
    ] {
        let said = crate::home::Words(Language::English).problem(refusal.problem());
        assert_eq!(crate::write::allow_in_zotero(true), asks, "{said}");
        assert_eq!(said.contains("Choose Always Allow in Zotero’s window"), asks, "{said}");
    }
}

/// A save makes the read that is going on out of date. What was added in Zotero
/// meanwhile must not wait for the next visit.
#[test]
fn a_read_that_a_save_made_out_of_date_is_done_again() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    let rig = zotero_rig(&server);
    let mut p = rig.picker();
    let opening = p.open(false);
    let mut search = |query: &str| {
        p.type_in(opening, query.len() as u64, query);
        let picker = &mut p.picker;
        picker.finish_check();
        picker.check = None;
        picker
            .found
            .lock()
            .unwrap()
            .replace((SystemTime::now(), Found::Retired))
            .is_some()
    };
    search("a");
    assert!(search("at"), "Zotero was not read again");
}

#[test]
fn open_pdf_uses_the_explicit_picker_publication_without_a_reader_file_argument() {
    let rig = Switching::new();
    let file = rig.file("picker.bib", "@book{atlas,title={Island Atlas},file={:atlas.pdf:PDF}}");
    let pdf = PathBuf::from(rig.file("atlas.pdf", "%PDF-1.7\ninvented"));
    let mut p = rig.picker();
    p.open_with(json!({"language":"en-US","file":file}));
    let picker = &mut p.picker;
    let item = picker
        .engine
        .snapshot()
        .unwrap()
        .unique_key_owner("atlas")
        .unwrap()
        .clone();
    picker
        .preview_turn(true, |_, cx| {
            assert!(cx.picker.is_some());
            assert!(
                cx.library.is_none(),
                "an attachment must not reload the explicit file as the saved library"
            );
            assert_eq!(cx.links.selection, Some(Selection::file(file.into())));
            let target = PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: None,
            };
            let (source, _, _) = cx.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
            assert_eq!(source.reference, Some(item));
            assert_eq!(
                ibis_sources::real_path(&source.path).unwrap(),
                ibis_sources::real_path(&pdf).unwrap()
            );
            Ok(PreviewReply::Empty {})
        })
        .unwrap();
}

/// Libraries in a home of their own, and what every picker opened there shares.
struct Switching {
    engine: Box<dyn Fn() -> Result<Engine, ibis_core::contract::EngineError> + Sync>,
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
        let owner = OnceLock::new();
        let (send, loaded) = std::sync::mpsc::channel();
        Self {
            engine: Box::new(|| Ok(Engine::new()?.without_file_watches())),
            home,
            settings,
            owners: Box::new(move |path| owner.get_or_init(|| Arc::new(Owner::open(path))).clone()),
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

    /// Changes some settings and keeps the others, such as the chosen library.
    fn set(&self, changed: Value) {
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&self.settings).unwrap()).unwrap();
        saved
            .as_object_mut()
            .unwrap()
            .extend(changed.as_object().unwrap().clone());
        std::fs::write(&self.settings, saved.to_string()).unwrap();
    }

    /// A picker as an app that just started has it.
    fn picker(&self) -> Switcher<'_> {
        let send = self.send.clone();
        let services = Services {
            engine: &*self.engine,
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
        self.reply(method, args).unwrap_or_else(|e| panic!("{method:?}: {e:?}"))
    }

    fn reply(&mut self, method: ShellMethod, args: Value) -> Result<Value, ShellError> {
        match self
            .picker
            .answer(method, &args, Instant::now() + Duration::from_secs(5))
            .unwrap()
        {
            Turned::Reply(result) => result,
            _ => unreachable!(),
        }
    }

    fn open(&mut self, reload: bool) -> u64 {
        self.open_with(json!({"language":"en-US","reload":reload}))
    }

    fn open_with(&mut self, params: Value) -> u64 {
        if self.picker.changes.is_none() {
            self.call(ShellMethod::ChangesSubscribe, json!({}));
        }
        let reply = self.call(ShellMethod::Open, params);
        assert!(reply.get("state").is_none());
        let opening: PickerOpenResult = serde_json::from_value(reply).unwrap();
        assert_eq!(opening.document_extensions, crate::home::document::EXTENSIONS);
        if opening
            .libraries
            .first()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Loading)
        {
            let read = self.loaded.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(self.picker.complete_library(read).unwrap().revision, opening.revision);
        }
        opening.revision
    }

    fn press(&mut self, scene: &PickerScene, what: Value, guard: u64) {
        self.call(
            ShellMethod::Press,
            json!({"opening":scene.opening,"scene":scene.number,"what":what,"clipboard_guard":guard}),
        );
    }

    fn type_in(&mut self, opening: u64, number: u64, text: &str) {
        self.call(
            ShellMethod::Type,
            json!({"opening":opening,"number":number,"text":text}),
        );
    }

    fn settle(&mut self) -> (Arc<PickerScene>, Vec<Arc<PickerTaskNews>>) {
        let until = Instant::now() + Duration::from_secs(10);
        let mut tasks = Vec::new();
        let mut scene = None;
        loop {
            for event in self.picker.drain_changes() {
                match event {
                    Event::Scene { scene: s } => scene = Some(s),
                    Event::Task { task } => {
                        assert!(scene.is_some());
                        tasks.push(task);
                    }
                    _ => (),
                }
            }
            if self.picker.runner.as_ref().unwrap().idle() {
                return (scene.unwrap(), tasks);
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[track_caller]
    fn scene(&mut self) -> Arc<PickerScene> {
        let (scene, tasks) = self.settle();
        assert!(tasks.is_empty());
        scene
    }

    fn search(&mut self, opening: u64, number: u64, text: &str) -> Arc<PickerScene> {
        self.type_in(opening, number, text);
        self.scene()
    }

    fn start(&mut self, text: &str) -> Arc<PickerScene> {
        let opening = self.open(false);
        self.search(opening, 1, text)
    }

    #[track_caller]
    fn touch(&mut self, scene: &PickerScene, what: Value, guard: u64) -> Arc<PickerScene> {
        self.press(scene, what, guard);
        self.scene()
    }

    #[track_caller]
    fn task(&mut self, scene: &PickerScene, what: Value, guard: u64) -> (Arc<PickerScene>, Arc<PickerTaskNews>) {
        self.press(scene, what, guard);
        let (scene, mut tasks) = self.settle();
        assert_eq!(tasks.len(), 1, "{}", json!(scene.says));
        (scene, tasks.pop().unwrap())
    }

    fn done(&mut self, task: &PickerTaskNews, outcome: Value) {
        self.call(ShellMethod::Done, json!({"id":task.id,"outcome":outcome}));
    }

    fn choose(&mut self, file: &str) {
        let request = SettingsChangeRequest::ChooseFile { file: file.to_owned() };
        self.call(ShellMethod::SettingsChange, json!(request));
    }
}

use ibis_core::contract::picking::{PickerScene, PickerTask, PickerTaskNews};

fn books(rig: &Switching) -> Switcher<'_> {
    let mut picker = rig.picker();
    picker.choose(&rig.file(
        "atlas.bib",
        "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2021}}
@book{tide,title={Tide Tables},author={Vale, Tim},year={2023}}",
    ));
    picker
}

fn handover(task: &PickerTaskNews) -> &ibis_core::contract::picking::PickerHandOver {
    let PickerTask::Deliver { delivery } = &task.task else {
        panic!("expected a delivery")
    };
    delivery
}

fn cited(scene: &PickerScene) -> &[ibis_core::contract::picking::PickerReference] {
    &scene.citation.as_ref().unwrap().references
}

fn citation_text(scene: &PickerScene) -> Option<&str> {
    scene.citation.as_ref().unwrap().text.as_deref()
}

fn row(id: &str, row: usize) -> Value {
    json!({"touch":"button","id":id,"on":{"at":"row","row":row}})
}

fn reference_button(id: &str, reference: usize) -> Value {
    json!({"touch":"button","id":id,"on":{"at":"reference","reference":reference}})
}

fn button(id: &str) -> Value {
    json!({"touch":"button","id":id})
}

#[test]
fn copied_text_is_only_in_the_requested_live_receipt() {
    for (receipt, text) in [(true, true), (true, false), (false, true)] {
        for paste in [false, true] {
            let rig = Switching::new();
            std::fs::write(
                &rig.settings,
                json!({"show_copy_receipt":receipt, "show_copied_text":text, "paste":true}).to_string(),
            )
            .unwrap();
            let mut p = books(&rig);
            p.picker.access = Access::Private { paste: true };
            let opening = p.open_with(json!({"language":"en-US","app":"com.apple.TextEdit",
                "presentation":{"paste_ready":true}}));
            let shown = p.search(opening, 1, "atlas, p. 41");
            let expected = citation_text(&shown).unwrap();
            let (_, task) = p.task(&shown, button(if paste { "cite" } else { "copy" }), 37);
            let grant = handover(&task);
            assert_eq!(grant.text, expected);
            assert_eq!(
                grant.action,
                if paste {
                    DeliveryAction::Paste
                } else {
                    DeliveryAction::Copy
                }
            );
            assert_eq!(task.clipboard_guard, Some(37));
            let effect = if paste {
                DeliveryEffect::PasteSent {}
            } else {
                DeliveryEffect::Copied { reason: None }
            };
            p.done(&task, json!({"outcome":"delivered","effect":effect}));
            let after = p.scene();
            let done = after
                .says
                .iter()
                .find(|s| s.kind == ibis_core::contract::picking::PickerSayKind::Done);
            assert_eq!(done.is_some(), paste || receipt);
            assert_eq!(
                done.is_some_and(|s| s.text.ends_with(expected)),
                !paste && receipt && text
            );
            assert!(
                after
                    .says
                    .iter()
                    .all(|s| s.outside.as_ref().is_none_or(|s| !s.contains(expected)))
            );
        }
    }
}

#[test]
fn return_needs_the_offer_on_that_drawing_and_carries_the_original_clipboard_count() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let empty = p.scene();
    p.type_in(opening, 1, "atlas");
    let atlas = p.touch(&empty, button("cite"), 1);
    assert!(atlas.main.is_some());
    p.type_in(opening, 2, "tide");
    let tide = p.touch(&atlas, button("cite"), 2);
    assert_eq!(cited(&tide)[0].label, "Tide Tables");
    p.type_in(opening, 3, "see tide, p. 41");
    let with_page = p.touch(&tide, button("cite"), 32);
    let (sending, task) = p.task(&with_page, button("cite"), 33);
    assert_eq!(task.clipboard_guard, Some(33));
    let delivery = handover(&task);
    assert_eq!(citation_text(&sending), Some(delivery.text.as_str()));
    assert!(crate::logbook::Logbook::beside(&rig.settings).contains(&task.id));
    p.done(&task, json!({"outcome":"delivered","effect":DeliveryEffect::Stopped{}}));
    let stopped = p.scene();
    assert_eq!(cited(&stopped)[0].details.locator.as_ref().unwrap().value, "41");
    p.touch(&tide, button("cite"), 34);
    let (_, task) = p.task(&stopped, button("cite"), 35);

    let done = json!({"id":task.id,"outcome":{"outcome":"delivered","effect":DeliveryEffect::Copied{reason:None}}});
    p.call(ShellMethod::Done, done.clone());
    p.call(ShellMethod::Done, done);
    assert!(p.scene().citation.is_none());
    // Reopened before the app draws the emptied field, Search is still told to be empty.
    p.open(false);
    let set = p.scene().field.set.clone().unwrap();
    assert!(set.text.is_empty() && set.after == 0);
}

#[test]
fn a_search_without_a_match_turns_add_off_and_keeps_its_key_for_the_next_words() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let none = p.search(opening, 1, "zzzz");
    let named = |scene: &PickerScene, id: &str| scene.buttons.iter().find(|b| b.id == id).cloned();
    let add = named(&none, "add").unwrap();
    assert!(add.off.is_some() && add.keys.is_empty());
    let held = named(&none, "add-next").unwrap();
    assert!(held.off.is_none() && !held.keys.is_empty());
    p.type_in(opening, 2, "atlas");
    let added = p.touch(&none, button("add-next"), 2);
    assert_eq!(cited(&added).len(), 1);
    let found = p.search(opening, 3, "tide");
    assert!(named(&found, "add").unwrap().off.is_none() && named(&found, "add-next").is_none());
}

#[test]
fn a_single_match_has_one_plus_and_the_draft_keeps_its_shortcut() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let found = p.search(opening, 1, "atlas, p. 7");
    assert!(!found.footer.iter().any(|id| id == "add"));
    assert!(found.buttons.iter().any(|b| b.id == "add" && !b.keys.is_empty()));
    let plus = found.row_menus[0].toggle.as_deref().unwrap();
    let added = p.touch(&found, row(plus, 0), 1);
    assert_eq!(cited(&added).len(), 1);
    assert_eq!(cited(&added)[0].details.locator.as_ref().unwrap().value, "7");
    assert!(!added.footer.iter().any(|id| id == "add"));
}

#[test]
fn shift_return_adds_one_clear_match_pages_stay_with_the_work_and_undo_removes_only_the_last() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let empty = p.scene();
    p.type_in(opening, 1, "vale");
    let many = p.touch(&empty, button("add-next"), 1);
    assert!(!many.says.is_empty() && many.field.set.is_none());
    p.type_in(opening, 2, "atlas, p. 7");
    let first = p.touch(&many, button("add"), 2);
    assert_eq!(first.field.set.as_ref().unwrap().after, 2);
    p.type_in(opening, 3, "tide");
    let both = p.touch(&first, button("add-next"), 3);
    assert_eq!(cited(&both).len(), 2);
    let one = p.touch(&both, button("undo"), 4);
    let refs = cited(&one);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].details.locator.as_ref().unwrap().value, "7");
    p.press(&one, button("redo"), 5);
    assert_eq!(cited(&p.scene()).len(), 2);
}

#[test]
fn retry_saves_the_latest_draft_after_a_write_failure() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let empty = p.scene();
    let path = rig.settings.with_file_name("picker-draft.json");
    std::fs::create_dir(&path).unwrap();
    p.type_in(opening, 1, "atlas");
    let first = p.touch(&empty, button("add-next"), 1);
    assert!(
        first
            .says
            .iter()
            .any(|line| line.buttons.iter().any(|b| b == "retry-save"))
    );
    p.type_in(opening, 2, "tide");
    let both = p.touch(&first, button("add-next"), 2);
    assert_eq!(cited(&both).len(), 2);
    std::fs::remove_dir(&path).unwrap();
    p.press(&both, button("retry-save"), 3);
    assert!(!p.scene().buttons.iter().any(|b| b.id == "retry-save"));
    drop(p);
    let mut reopened = rig.picker();
    reopened.open_with(json!({"language":"en-US","resume":true}));
    assert_eq!(cited(&reopened.scene()).len(), 2);
}

#[test]
fn escape_before_dispatch_cancels_and_a_missing_receipt_does_not_repeat_the_write() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let offer = p.start("atlas");
    p.press(&offer, button("cite"), 1);
    let kept = p.touch(&offer, button("escape"), 1);
    assert!(kept.citation.is_some());
    p.press(&kept, button("cite"), 2);
    let (sent, tasks) = p.settle();
    assert_eq!(tasks.len(), 1);
    p.press(&sent, button("escape"), 3);
    assert!(!p.scene().says.is_empty());
    p.picker.runner.as_mut().unwrap().expire();
    let unknown = p.scene();
    assert!(
        unknown
            .says
            .iter()
            .any(|say| say.buttons.contains(&"arrived".to_string()))
    );
    p.press(&unknown, button("arrived"), 4);
    assert!(p.scene().citation.is_none());
}

#[test]
fn a_second_return_cannot_replace_a_handover_and_a_restart_warns_without_repeating_it() {
    let rig = Switching::new();
    rig.file("settings.json", r#"{"paste":true}"#);
    let mut p = books(&rig);
    p.picker.access = Access::Private { paste: true };
    let opening =
        p.open_with(json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{"paste_ready":true}}));
    let atlas = p.search(opening, 1, "atlas");
    let kept = p.touch(&atlas, button("add"), 1);
    let (waiting, first) = p.task(&kept, button("cite"), 37);
    assert_eq!(handover(&first).action, DeliveryAction::Paste);
    assert_eq!(first.clipboard_guard, Some(37));
    p.press(&waiting, button("cite"), 38);
    assert!(p.settle().1.is_empty());
    drop(p);
    let mut p = rig.picker();
    p.open_with(json!({"language":"en-US","resume":true}));
    let back = p.scene();
    assert!(back.citation.is_none());
    assert!(back.says.iter().any(|s| s.text.contains("Check the document")));
}

#[test]
fn an_unreadable_record_restores_the_shelf_and_warns_instead_of_sending() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas");
    p.press(&atlas, button("add"), 1);
    assert!(cited(&p.scene())[0].added);
    drop(p);
    let book = rig.settings.with_file_name("logbook");
    std::fs::create_dir_all(&book).unwrap();
    std::fs::write(book.join("deliveries"), "{").unwrap();
    let mut p = rig.picker();
    p.open_with(json!({"language":"en-US", "resume":true}));
    let back = p.scene();
    assert_eq!(cited(&back)[0].label, "Island Atlas");
    assert!(back.says.iter().any(|s| s.text.contains("Check the document")));
}

#[test]
fn a_pane_inserts_the_reviewed_page_in_its_documents_style() {
    let rig = Switching::new();
    rig.file("settings.json", r#"{"always_add_page":true}"#);
    let mut p = books(&rig);
    let opening = p.open_with(json!({"language":"en-US","presentation":{"word_pane":true}}));
    let first = p.scene();
    p.press(&first, json!({"touch":"document-style","id":"apa"}), 0);
    let atlas = p.search(opening, 1, "atlas");
    let page = &atlas.citation.as_ref().unwrap().add_page.as_ref().unwrap().button;
    let edit = p.touch(&atlas, button(page), 0);
    assert!(edit.panel.is_some());
    p.press(
        &edit,
        json!({"touch":"details","reference":0,"control":"locator-value","locator_kind":"page",
      "details":{"locator":{"term":"page","value":"23"}}}),
        0,
    );
    let editing = p.scene();
    let offered = p.touch(&editing, button("escape"), 0);
    let (_, task) = p.task(&offered, button(offered.main.as_deref().unwrap()), 0);
    let delivery = handover(&task);
    assert_eq!(delivery.action, DeliveryAction::SendToEditor);
    assert!(delivery.text.contains("23"));
    assert_eq!(delivery.word.as_ref().unwrap().style, "apa");
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::WordInserted{}}),
    );
    assert!(p.scene().citation.is_none());
}

#[test]
fn changing_the_text_or_starting_composition_releases_a_waiting_key() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let empty = p.scene();
    p.type_in(opening, 1, "atlas");
    p.press(&empty, button("add-next"), 1);
    let tide = p.search(opening, 2, "tide");
    assert!(!cited(&tide)[0].added);
    p.type_in(opening, 3, "tide, p. 4");
    p.press(&tide, button("cite"), 7);
    let current = p.touch(&tide, json!({"touch":"composing"}), 8);
    assert!(current.citation.is_some());
    p.type_in(opening, 4, "tide, p. 42");
    p.press(&current, button("cite"), 9);
    p.press(&current, json!({"touch":"drag","provider":"stale","row":0}), 10);
    assert!(p.scene().citation.is_some());
}

#[test]
fn typing_during_a_grant_survives_the_receipt_even_if_the_new_text_names_the_same_work() {
    for effect in [
        DeliveryEffect::Stopped {},
        DeliveryEffect::Copied { reason: None },
        DeliveryEffect::WriteFailed {},
    ] {
        for (query, label) in [("tide, p. 4", "Tide Tables"), ("atlas, p. 4", "Island Atlas")] {
            let rig = Switching::new();
            let mut p = books(&rig);
            let open = p.open(false);
            let shown = p.search(open, 1, "atlas, p. 2");
            let (_, task) = p.task(&shown, button("copy"), 7);
            let delivery = handover(&task);
            assert_eq!(Some(delivery.text.as_str()), citation_text(&shown));
            p.search(open, 2, query);
            p.done(&task, json!({"outcome":"delivered","effect":effect}));
            let after = p.scene();
            assert_eq!(after.field.typed, 2);
            assert!(after.field.set.is_none());
            let entry = &cited(&after)[0];
            assert_eq!(entry.label, label);
            assert_eq!(entry.details.locator.as_ref().unwrap().value, "4");
        }
    }
}

#[test]
fn a_pasted_entry_needs_its_own_confirmation_and_does_not_cite() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let path = rig.home.path().join("atlas.bib");
    let original = std::fs::read_to_string(&path).unwrap();
    let opening = p.open(false);
    p.type_in(
        opening,
        1,
        "@book{newbook,title={Northern Caves},author={Vale, Jo},year={2017}}",
    );
    let entry = p.scene();
    let preview = p.touch(&entry, button("save-entry"), 1);
    assert!(
        matches!(
            preview.panel,
            Some(ibis_core::contract::picking::PickerPanel::Ask { .. })
        ),
        "{}",
        json!(preview)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    p.touch(&preview, button("escape"), 1);
    p.touch(&preview, button("confirm-save"), 1);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    let review = p.touch(&entry, button("save-entry"), 1);
    let saved = p.touch(&review, button("confirm-save"), 1);
    assert!(saved.field.set.is_none() && saved.main.is_none(), "{}", json!(saved));
    assert!(
        std::fs::read_to_string(&path).unwrap().contains("Northern Caves"),
        "{}",
        json!(saved)
    );
    assert!(saved.buttons.iter().any(|b| b.id == "undo-entry"));
    // A second press from the old review, a button missing from its scene
    // and a change in paste capability must leave this receipt actionable.
    let again = p.touch(&review, button("confirm-save"), 1);
    assert!(again.buttons.iter().any(|b| b.id == "undo-entry"));
    let missing = p.touch(&saved, button("dismiss-notice-stale"), 1);
    assert!(missing.buttons.iter().any(|b| b.id == "undo-entry"));
    let away = p.touch(
        &missing,
        json!({"touch":"front","paste_ready":false,"copy":"target-changed"}),
        1,
    );
    assert!(away.buttons.iter().any(|b| b.id == "undo-entry"));
    p.touch(&away, button("undo-entry"), 1);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Northern Caves"));
}

#[test]
fn local_entries_are_read_only_when_whole_and_never_cite_a_search_hit() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    for (i, text) in [
        "@book{atlas,title={Another Atlas}}",
        "TY  - BOOK\nTI  - Another Atlas\nER  -",
        r#"{"type":"book","title":"Another Atlas"}"#,
    ]
    .iter()
    .enumerate()
    {
        p.type_in(opening, i as u64 + 1, text);
        let shown = p.scene();
        assert_eq!(shown.empty.as_ref().unwrap().title, "Another Atlas");
        assert!(shown.main.is_none());
    }
    assert!(crate::online::lookup_input::pasted_record("@book{atlas,title={Another Atlas}").is_none());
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
        let turned = window.answer(method, &args, std::time::Instant::now());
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
    let opening = older.runner.as_ref().unwrap().opening();
    call(
        &mut older,
        ShellMethod::Type,
        json!({"opening":opening,"number":1,"text":"tides"}),
    );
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
    let opening = picker.open(false);
    picker.type_in(opening, 1, "Atlas");
    let found = picker.scene();
    picker.press(&found, button("add"), 1);
    let selected = cited(&picker.scene())[0].item.clone();
    let mut window = rig.picker();
    let page = window.call(ShellMethod::HomeOverview, json!({"language":"en-US"}));
    let rows = window.call(
        ShellMethod::HomeBrowse,
        json!({"language":"en-US","query":{"query":"Tide","offset":0}}),
    );
    let view: HomeLibraryView = serde_json::from_value(rows).unwrap();
    assert_eq!(view.rows.len(), 1);
    let request = HomeStartRequest {
        language: Language::English,
        library_file: None,
        basis: serde_json::from_value(page["basis"].clone()).unwrap(),
        work: HomeWork::ShareCard {
            source: HomePackSource::Selection {
                items: vec![selected, view.rows[0].item.clone()],
            },
            style: None,
            way: Some(HomeShareAs::Pack),
        },
    };
    let result = run_home_job(&mut window, request);
    let HomeResult::Card { card } = result else {
        panic!("no share card")
    };
    let row = card.rows.iter().find(|row| row.preview.is_some()).unwrap();
    assert_eq!(row.preview.as_ref().unwrap().entries, 2, "{:?}", row.details);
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

/// A save that reached a replaced file can come to light long after the change.
#[test]
fn an_open_app_is_told_at_once_of_another_programs_save() {
    use ibis_core::contract::events::Event;
    let rig = Switching::new();
    let mut desktop = rig.picker();
    desktop.call(ShellMethod::ChangesSubscribe, json!({"desktop": true}));
    let store = crate::write::Proposals::beside(&rig.settings);
    std::fs::create_dir_all(store.dir()).unwrap();
    desktop.picker.drain_changes();
    let kept = "weather (other save 1).bib";
    let notice = crate::catalogue::Notice::OtherSave {
        file: "weather.bib".into(),
        kept: kept.into(),
    };
    store.report(notice).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let told = |events: Vec<Event>| {
        events.iter().any(
            |event| matches!(event, Event::ProjectAdditions { notice: Some(notice), .. } if notice.text.contains(kept)),
        )
    };
    while !told(desktop.picker.drain_changes().into_iter().collect()) {
        assert!(std::time::Instant::now() < until, "nobody was told");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(store.news(Language::English).is_none());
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
fn a_format_menu_owns_return_and_one_undo_restores_the_original_format() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas");
    let menu = p.touch(&atlas, button(atlas.format_button.as_deref().unwrap()), 0);
    assert!(!menu.buttons.iter().any(|b| b.id == "cite"));
    let other = menu
        .buttons
        .iter()
        .find(|b| b.id.starts_with("style-") && b.checked == Some(false))
        .unwrap();
    p.press(&menu, json!({"touch":"filter","text":other.label}), 0);
    let filtered = p.touch(&menu, button(&other.id), 0);
    assert_eq!(json!(filtered.panel)["filter"], other.label);
    assert_eq!(filtered.format, atlas.format);
    let changed = p.touch(&filtered, button(&other.id), 0);
    assert_ne!(changed.format, atlas.format);
    p.press(&changed, button("undo"), 0);
    assert_eq!(p.scene().format, atlas.format);
}

#[test]
fn a_repeat_has_its_own_page_and_undo_leaves_the_first_one() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let first = p.start("atlas, p. 7");
    let shelf = p.touch(&first, button("add"), 1);
    let repeated = p.touch(&shelf, reference_button("repeat", 0), 1);
    assert_eq!(cited(&repeated).len(), 2);
    let edit = p.touch(&repeated, reference_button("details", 1), 1);
    let changed = p.touch(&edit,json!({"touch":"details","reference":1,"control":"locator-value","locator_kind":"page","details":{"locator":{"term":"page","value":"12"}}}),1);
    let refs = cited(&changed);
    assert_ne!(refs[0].id, refs[1].id);
    assert_eq!(refs[0].details.locator.as_ref().unwrap().value, "7");
    assert_eq!(refs[1].details.locator.as_ref().unwrap().value, "12");
    let closed = p.touch(&changed, button("escape"), 1);
    let undone = p.touch(&closed, button("undo"), 1);
    assert_eq!(cited(&undone).len(), 1);
}

#[test]
fn an_open_browser_page_arrives_as_a_local_match_without_its_address() {
    let rig = Switching::new();
    let mut p = rig.picker();
    p.choose(&rig.file(
        "shore.bib",
        "@book{shore,title={Island Atlas},author={Vale, Ann},year={2021},doi={10.5555/shore}}",
    ));
    p.open(false);
    let first = p.scene();
    let page = ibis_core::identifier::BrowserPage::read("https://doi.org/10.5555/shore").unwrap();
    let wire = serde_json::to_string(&page).unwrap();
    assert!(!wire.contains("https://"));
    let next = p.touch(&first, json!({"touch":"browser","url":wire}), 1);
    assert!(next.clue.is_some());
}

#[test]
fn alongside_peek_follows_the_mark_without_changing_the_hand_over() {
    for paste in [false, true] {
        let mut baseline = None;
        for enabled in [false, true] {
            let rig = Switching::new();
            std::fs::write(
                &rig.settings,
                json!({"preview_panel":enabled,"paste":true,"output":"apa"}).to_string(),
            )
            .unwrap();
            let mut p = books(&rig);
            p.picker.access = Access::Private { paste: true };
            let opening =
                p.open_with(json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{"paste_ready":true}}));
            assert!(p.scene().peek.is_none());
            let first = p.search(opening, 1, "vale");
            assert_eq!(first.peek.is_some(), enabled);
            let moved = p.touch(&first, json!({"touch":"move","steps":1}), 8);
            if enabled {
                let paper = &moved.peek.as_ref().unwrap().paper;
                assert_ne!(paper.heading, first.peek.as_ref().unwrap().paper.heading);
                assert_eq!(paper.heading, cited(&moved)[0].label);
                assert!(
                    paper.citation.is_some() && paper.entry.is_some(),
                    "{} {}",
                    moved.format,
                    json!(paper)
                );
            }
            let typed = p.search(opening, 2, "tide, p. 41");
            assert!(typed.panel.is_none() && typed.field.set.is_none());
            assert_eq!(typed.main.as_deref(), Some("cite"));
            let (_, task) = p.task(&typed, button(if paste { "cite" } else { "copy" }), 8);
            let grant = handover(&task);
            assert_eq!(Some(grant.text.as_str()), citation_text(&typed));
            let payload = json!([
                grant.action,
                grant.text,
                grant.html,
                grant.rtf,
                grant.give_back,
                task.clipboard_guard
            ]);
            assert_eq!(baseline.get_or_insert_with(|| payload.clone()), &payload);
            let effect = if paste {
                DeliveryEffect::PasteSent {}
            } else {
                DeliveryEffect::Copied { reason: None }
            };
            p.done(&task, json!({"outcome":"delivered","effect":effect}));
            assert!(p.scene().peek.is_none());
        }
    }
}

#[test]
fn a_late_selection_cannot_replace_the_persons_search() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let first = p.scene();
    p.type_in(opening, 1, "tide");
    let tide = p.touch(&first, json!({"touch":"selected","text":"atlas"}), 1);
    assert!(tide.field.set.is_none());
    assert_eq!(cited(&tide)[0].label, "Tide Tables");
    let inline = &tide.row_menus[0].inline;
    for key in ["picker-add-named", "picker-peek-named"] {
        let name = crate::catalogue::say(None, key, &[("name", "Tide Tables")]);
        assert!(tide.buttons.iter().any(|b| inline.contains(&b.id) && b.label == name));
    }
    let peek = p.touch(&tide, button("cmd-Peek"), 1);
    assert!(!peek.buttons.iter().any(|b| b.id == "cite"));
    let paper = &peek.peek.as_ref().unwrap().paper;
    let source = crate::catalogue::say(None, "key-source-bibtex", &[]);
    let key = crate::catalogue::say(None, "picker-key-origin", &[("key", "tide"), ("sources", &source)]);
    assert!(paper.publication.contains(&key));
    assert!(paper.citation.is_some());
    assert!(
        paper
            .entry
            .as_ref()
            .is_some_and(|entry| entry.text.to_lowercase().contains("tide tables"))
    );
    let (_, task) = p.task(&peek, button("peek-copy-key"), 1);

    assert!(matches!(&task.task, PickerTask::Copy { text, .. } if text == "tide"));
}

#[test]
fn changing_libraries_searches_the_visible_words_alongside_the_new_shelf() {
    let rig = Switching::new();
    let turn = Mutex::new(());
    let draining = AtomicBool::new(false);
    let editors = OnceLock::new();
    let mut p = books(&rig);
    let open = p.open(false);
    let tide = p.search(open, 1, "tide, p. 27");
    p.press(&tide, button("add"), 1);
    assert!(cited(&p.scene())[0].added);
    let other = rig.file(
        "other.bib",
        "@book{other,title={Other Atlas},author={Lind, Bo},year={2022}}",
    );
    let reload = |p: &mut Switcher<'_>, during: Option<&str>| {
        let open = p.call(
            ShellMethod::Open,
            json!({"language":"en-US","resume":true,"reload":true}),
        );
        let number = open["revision"].as_u64().unwrap();
        if let Some(words) = during {
            p.type_in(number, 1, words);
        }
        p.picker
            .complete_library(p.loaded.recv_timeout(Duration::from_secs(5)).unwrap())
            .unwrap();
        number
    };
    p.choose(&other);
    let number = reload(&mut p, None);
    p.type_in(number, 1, "atlas");
    assert_eq!(cited(&p.scene())[0].label, "Other Atlas");
    p.choose(rig.home.path().join("atlas.bib").to_str().unwrap());
    reload(&mut p, None);
    let back = p.scene();
    let refs = cited(&back);
    let tide = refs.iter().find(|r| r.label == "Tide Tables" && r.added).unwrap();
    assert_eq!(tide.details.locator.as_ref().unwrap().value, "27");
    assert!(refs.iter().any(|r| r.label == "Island Atlas" && !r.added));
    assert_eq!(back.field.set.as_ref().unwrap().text, "atlas");
    reload(&mut p, Some("tide"));
    let after = p.scene();
    assert_eq!(after.field.typed, 1);
    assert!(!cited(&after).iter().any(|r| r.label == "Island Atlas"));

    // A vault can add a second file for this opening on the owner-only link.
    let vault = |file: &str| {
        json!({
            "language":"en-US","presentation":{"word_pane":true},
            "vault":{"files":[rig.home.path().join("atlas.bib"),file],"zotero":false}
        })
    };
    assert!(p.reply(ShellMethod::Open, vault(&other)).is_err());
    p.picker.access = Access::Warm {
        turn: &turn,
        draining: &draining,
        paste: false,
        editors: &editors,
    };
    for invalid in [
        "relative.bib",
        rig.home.path().join("missing.bib").to_str().unwrap(),
        &rig.file("note.md", "Note"),
    ] {
        assert!(p.reply(ShellMethod::Open, vault(invalid)).is_err());
    }
    p.open_with(vault(&other));
    let read = p.picker.engine.snapshot().unwrap();
    assert!(read.unique_key_owner("atlas").is_some());
    assert!(read.unique_key_owner("other").is_some());
    p.open(false);
    assert!(p.picker.engine.snapshot().unwrap().unique_key_owner("other").is_none());
}

fn editing(rig: &Switching) -> Switcher<'_> {
    std::fs::write(&rig.settings, r#"{"paste":true,"word_fields":true}"#).unwrap();
    let mut p = books(rig);
    p.picker.access = Access::Private { paste: true };
    p
}

#[test]
fn correcting_at_the_caret_or_over_a_selection_preserves_the_whole_citation() {
    let text = "[see @atlas, p. 3; @tide]";
    for (before, after, selected) in [
        ("Tides 🌊 [see @at", "las, p. 3; @tide] rise", None),
        ("Tides 🌊 ", " rise", Some(text)),
    ] {
        let rig = Switching::new();
        let mut p = editing(&rig);
        p.open_with(
            json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{"paste_ready":true,
            "document":{"kind":"text","before":before,"after":after,"selected":selected}}}),
        );
        let scene = p.scene();
        assert_eq!(
            scene.citation.as_ref().and_then(|c| c.text.as_deref()),
            Some(text),
            "{}",
            json!(scene.says)
        );
        p.press(&scene, button("cite"), 0);
        let (scene, tasks) = p.settle();
        assert_eq!(tasks.len(), 1, "{}", json!(scene.says));
        let delivery = handover(&tasks[0]);
        assert_eq!(delivery.action, DeliveryAction::Paste);
        let over = delivery.over.as_ref().unwrap();
        assert_eq!(over.text, text);
        assert_eq!(over.before, if selected.is_some() { 0 } else { 8 });
        assert_eq!(over.after, if selected.is_some() { 0 } else { text.len() - 8 });
        assert_eq!(delivery.text, text);
    }
}

#[test]
fn correcting_never_falls_through_to_a_fresh_insertion() {
    for document in [
        json!({"kind":"unavailable"}),
        json!({"kind":"word","citation":"broken"}),
        json!({"kind":"text","before":"[@go","after":"ne]"}),
    ] {
        let rig = Switching::new();
        let mut p = editing(&rig);
        let opening = p.open_with(json!({"language":"en-US","app":"com.apple.TextEdit",
            "presentation":{"paste_ready":true,"document":document}}));
        let scene = p.search(opening, 1, "atlas");
        assert!(!scene.says.is_empty());
        p.press(&scene, button("cite"), 0);
        assert!(p.settle().1.is_empty());
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn correcting_word_previews_its_style_and_returns_each_original_reference() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let item =
        json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen"}],"issued":{"date-parts":[[1999]]}});
    let code = json!({"citationID":"invented","properties":{"noteIndex":0},"ibisManaged":true,"citationItems":[
        {"uris":["urn:ibis:gone"],"itemData":item,"locator":"17","label":"page","prefix":"see "},
        {"uris":["urn:ibis:gone"],"itemData":item,"locator":"42","label":"page"}]});
    let asked = crate::Asked {
        document: "Invented.docx".into(),
        id: "b1".into(),
        code: format!(" ADDIN ZOTERO_ITEM CSL_CITATION {code} "),
        text: "(see Fen 1999)".into(),
        style: Some("apa".into()),
        among: None,
    };
    let word = if cfg!(target_os = "macos") {
        "com.microsoft.Word"
    } else {
        "winword.exe"
    };
    p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
        "document":{"kind":"word","style":"apa","citation":serde_json::to_string(&asked).unwrap()}}}));
    let s = p.scene();
    assert!(
        cited(&s)
            .iter()
            .all(|r| r.problem.as_deref().is_some_and(|p| p.contains("library")))
    );
    let preview = s.citation.as_ref().and_then(|c| c.text.as_deref()).unwrap_or_default();
    assert!(
        preview.contains("1999") && preview.contains("17") && preview.contains("42"),
        "{preview} {}",
        json!(s.says)
    );
    p.press(&s, button("cite"), 0);
    let (scene, tasks) = p.settle();
    assert_eq!(tasks.len(), 1, "{}", json!(scene.says));
    let delivery = handover(&tasks[0]);
    let field = delivery.word.as_ref().unwrap();
    assert_eq!(field.style, "apa");
    let change: crate::Corrected = serde_json::from_str(field.change.as_ref().unwrap()).unwrap();
    assert_eq!(change.asked, asked);
    assert_eq!(change.cites.len(), 2);
    for (i, cite) in change.cites.iter().enumerate() {
        let crate::CorrectedCite::Kept { index, was, now } = cite else {
            panic!()
        };
        assert_eq!(*index, i);
        assert_eq!(was, now);
    }
}

#[test]
fn correcting_one_work_keeps_prefix_but_the_page_belongs_to_the_work() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let opening = p.open_with(
        json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{"paste_ready":true,
        "document":{"kind":"text","before":"[see @at","after":"las, p. 3]"}}}),
    );
    let original = p.scene();
    p.type_in(opening, 1, "tide");
    let changed = p.touch(&original, button("cite"), 0);
    assert_eq!(citation_text(&changed), Some("[see @tide]"));
    let references = cited(&changed);
    assert_eq!(references.len(), 1);
    assert!(references[0].problem.is_none());
    let shelf = p.touch(&changed, button("add"), 1);
    assert_eq!(cited(&shelf).len(), 1);
    let restored = p.touch(&shelf, button("undo"), 1);
    assert_eq!(citation_text(&restored), Some("[see @atlas, p. 3]"));
    let changed = p.search(opening, 2, "tide, p. 41");
    let (_, task) = p.task(&changed, button("cite"), 2);
    let delivery = handover(&task);
    assert_eq!(delivery.over.as_ref().unwrap().text, "[see @atlas, p. 3]");
    assert_eq!(delivery.text, "[see @tide, p. 41]");
}

#[test]
fn only_the_current_pdf_handle_can_drag_a_copy_of_its_file() {
    let rig = Switching::new();
    let mut p = rig.picker();
    let bytes = "%PDF-1.7\ninvented";
    let original = rig.file("first.pdf", bytes);
    p.choose(&rig.file(
        "drag.bib",
        "@book{vale,title={Imaginary lanterns},file={:first.pdf:PDF}}\n@book{other,title={Other book}}",
    ));
    let opening = p.open(false);
    let one = p.search(opening, 1, "lanterns");
    assert!(one.row_menus[0].drag_file.is_some());
    let drag = json!({"touch":"drag-file","provider":"file","row":0});
    let (earlier, task) = p.task(&one, drag.clone(), 1);
    let PickerTask::Drag { content, provider } = &task.task else {
        panic!("missing PDF drag")
    };
    assert_eq!(provider, "file");
    let path = url::Url::parse(content.file_uri.as_deref().unwrap())
        .unwrap()
        .to_file_path()
        .unwrap();
    assert_ne!(path, PathBuf::from(original));
    assert_eq!(std::fs::read_to_string(path).unwrap(), bytes);
    let other = p.search(opening, 2, "Other");
    assert!(other.row_menus[0].drag_file.is_none());
    p.press(&earlier, drag.clone(), 2);
    assert!(p.settle().1.is_empty());
    p.press(&other, drag, 2);
    assert!(p.settle().1.is_empty());
}

#[test]
fn dragging_a_row_or_the_shelf_carries_exactly_the_references_on_that_drawing() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let one = p.search(opening, 1, "atlas");
    p.touch(&one, button("add"), 1);
    let two = p.search(opening, 2, "tide");
    let (current, task) = p.task(&two, json!({"touch":"drag","provider":"row","row":0}), 2);
    let PickerTask::Drag { content, provider } = &task.task else {
        panic!()
    };
    assert_eq!(provider, "row");
    let row = content.text.clone();
    let (current, task) = p.task(&current, json!({"touch":"drag","provider":"shelf"}), 3);
    let PickerTask::Drag { content, .. } = &task.task else {
        panic!()
    };
    assert_eq!(Some(content.text.as_str()), citation_text(&two));
    assert_ne!(row, content.text);
    p.press(&current, button("undo"), 4);
    let last = p.touch(&two, json!({"touch":"drag","provider":"late","row":0}), 5);
    assert_eq!(Some(row.as_str()), citation_text(&last));
}

#[test]
fn a_field_keeps_its_page_for_the_same_work_under_another_library_key() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let item = json!({"type":"book","title":"Island Atlas","author":[{"family":"Vale","given":"Ann"}],"issued":{"date-parts":[[2021]]}});
    let code = json!({"citationID":"invented","properties":{"noteIndex":0},"ibisManaged":true,"citationItems":[
        {"uris":["urn:ibis:elsewhere"],"itemData":item,"locator":"12","label":"page","prefix":"see ","suffix":" here"}]});
    let offer: crate::libreoffice::Opening = serde_json::from_value(json!({
        "token":"a".repeat(32), "correction":{"document":"Draft.odt","id":"b1","style":"apa",
        "code":format!(" ADDIN ZOTERO_ITEM CSL_CITATION {code} "), "text":"(see Vale 2021, p. 12 here)"}
    }))
    .unwrap();
    let token = offer.offer_beside(&rig.settings).unwrap();
    let app = if cfg!(target_os = "macos") {
        "org.libreoffice.script"
    } else {
        "soffice.bin"
    };
    let opening = p.open_with(json!({"language":"en-US","summoned":true,"app":app,
        "writer_token":token,"presentation":{"paste_ready":true}}));
    p.scene();
    for (n, query, page) in [
        (1, "atlas", Some("12")),
        (2, "tide", None),
        (3, "tide, p. 7", Some("7")),
    ] {
        let scene = p.search(opening, n, query);
        let details = &cited(&scene)[0].details;
        assert_eq!(details.locator.as_ref().map(|l| l.value.as_str()), page, "{query}");
        assert_eq!(details.prefix.as_deref().map(str::trim), Some("see"));
        assert_eq!(details.suffix.as_deref().map(str::trim), Some("here"));
    }
}

#[test]
fn correcting_writer_keeps_a_separate_draft_and_preserves_a_second_reference() {
    crate::libreoffice::STAND_IN.store(true, std::sync::atomic::Ordering::Relaxed);
    let rig = Switching::new();
    let mut p = editing(&rig);
    let first = p.start("tide, p. 90");
    p.touch(&first, button("add"), 0);
    let item =
        json!({"type":"book","title":"Lost Lanterns","author":[{"family":"Fen"}],"issued":{"date-parts":[[1999]]}});
    let code = json!({"citationID":"invented","properties":{"noteIndex":0,"unsorted":true},"ibisManaged":true,"citationItems":[
        {"uris":["urn:ibis:gone"],"itemData":item,"locator":"17","label":"page","prefix":"see "},
        {"uris":["urn:ibis:gone"],"itemData":item,"locator":"42","label":"page"}]});
    let asked = crate::Asked {
        document: "Invented.odt".into(),
        id: "b1".into(),
        code: format!(" ADDIN ZOTERO_ITEM CSL_CITATION {code} "),
        text: "(see Fen 1999)".into(),
        style: Some("apa".into()),
        among: None,
    };
    let offer: crate::libreoffice::Opening = serde_json::from_value(json!({
        "token":"a".repeat(32), "correction":asked
    }))
    .unwrap();
    let token = offer.offer_beside(&rig.settings).unwrap();
    let app = if cfg!(target_os = "macos") {
        "org.libreoffice.script"
    } else {
        "soffice.bin"
    };
    let request = serde_json::from_value(json!({"language":"en-US","resume":true,"summoned":true,
        "app":app,"writer_token":token,"presentation":{"paste_ready":true}}))
    .unwrap();
    let result = p.picker.open(request).unwrap();
    if result.libraries[0].condition == PickerLibraryCondition::Loading {
        p.picker
            .complete_library(p.loaded.recv_timeout(Duration::from_secs(5)).unwrap())
            .unwrap();
    }
    let scene = p.scene();
    assert_eq!(cited(&scene).len(), 2);
    let edit = p.touch(&scene, reference_button("details", 0), 1);
    let editing = p.touch(&edit,json!({"touch":"details","reference":0,"control":"locator-value","locator_kind":"page","details":{"locator":{"term":"page","value":"27"}}}),1);
    let changed = p.touch(&editing, button("escape"), 1);
    let preview = citation_text(&changed).unwrap();
    assert!(
        preview.contains("27") && preview.contains("42") && preview.contains("see"),
        "{preview}"
    );
    let session = &p.picker.runner.as_ref().unwrap().session;
    let stub = serde_json::from_value(json!({"identity":"urn:ibis:item","item_data":"{}"})).unwrap();
    let corrected = session.corrected(vec![stub; 2]).unwrap();
    assert_eq!(corrected.asked, asked);
    assert!(corrected.unsorted);
    for (i, cite) in corrected.cites.iter().enumerate() {
        let crate::CorrectedCite::Kept { index, was, now } = cite else {
            panic!()
        };
        assert_eq!(*index, i);
        assert_eq!(was.prefix, now.prefix);
        assert_eq!(now.locator.as_ref().unwrap().value, ["27", "42"][i]);
    }
    // The picker leaves before Writer gets the citation. This Writer takes
    // nothing, so it comes back, with everything in it, and says that nothing was written.
    let mut shown = changed.clone();
    for left in ["done", "failed"] {
        p.press(&shown, button("cite"), 1);
        let (_, tasks) = p.settle();
        assert!(matches!(&tasks[..], [task] if matches!(task.task, PickerTask::Away {})));
        p.done(&tasks[0], json!({"outcome":left}));
        let (scene, tasks) = p.settle();
        assert!(matches!(&tasks[..], [task] if matches!(task.task, PickerTask::Back {})));
        assert_eq!(citation_text(&scene), Some(preview));
        assert!(!scene.says.is_empty());
        p.done(&tasks[0], json!({"outcome":"done"}));
        shown = scene;
    }
    for reload in [false, true] {
        p.open_with(
            json!({"language":"en-US","resume":true,"reload":reload,"summoned":false,
            "app":app,"writer_token":token,"presentation":{"paste_ready":true}}),
        );
        let refreshed = p.scene();
        assert_eq!(citation_text(&refreshed), Some(preview));
    }
    for missing in [Value::Null, json!("b".repeat(32))] {
        let reload = serde_json::from_value(json!({"language":"en-US","resume":true,"reload":true,
            "app":app,"writer_token":missing,"presentation":{"paste_ready":true}}))
        .unwrap();
        assert!(p.picker.open(reload).is_err());
    }
    p.open_with(json!({"language":"en-US","resume":true}));
    let resumed = p.scene();
    let refs = cited(&resumed);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].details.locator.as_ref().unwrap().value, "90");
}

#[test]
fn an_old_place_or_a_partial_selection_never_authorizes_a_replacement() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let open = |before: &str, selected: &str, after: &str| {
        json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{
        "paste_ready":true,"document":{"kind":"text","before":before,"after":after,"selected":selected}}})
    };
    p.open_with(open("", "[@atlas]", ""));
    let first = p.scene();
    p.open_with(open("", "[@tide]", ""));
    let second = p.scene();
    p.press(&first, button("cite"), 1);
    let still = p.touch(&second, json!({"touch":"cursor","before":"[@at","after":"las]"}), 2);
    assert_eq!(citation_text(&still), Some("[@tide]"));
    let open = p.open_with(open("[see ", "@atlas", "; @tide]"));
    let partial = p.search(open, 1, "tide");
    assert!(!partial.says.is_empty());
    assert!(partial.main.is_none());
    p.press(&partial, button("cite"), 3);
    assert!(p.settle().1.is_empty());
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_switch_away_from_word_does_not_turn_the_next_opening_into_a_copy() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(target_os = "macos") {
        "com.microsoft.Word"
    } else {
        "winword.exe"
    };
    let open = json!({"language":"en-US","app":word,"resume":true,"summoned":true,
        "presentation":{"paste_ready":true,"document":{"kind":"word","style":"apa"}}});
    let away = json!({"touch":"front","paste_ready":false,"copy":"target-changed"});
    let first = p.open_with(open.clone());
    let previous = p.search(first, 1, "atlas");
    let blocked = p.touch(&previous, away.clone(), 1);
    let (_, copy) = p.task(&blocked, button("cite"), 2);
    assert!(handover(&copy).word.is_none());
    assert_eq!(handover(&copy).action, DeliveryAction::Copy);
    p.done(
        &copy,
        json!({"outcome":"delivered","effect":DeliveryEffect::Copied{reason:None}}),
    );
    p.scene();

    let next = p.open_with(open);
    p.press(&previous, away, 3);
    let current = p.search(next, 1, "tide");
    let (_, insert) = p.task(&current, button("cite"), 4);
    assert!(handover(&insert).word.is_some());
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn summoning_word_on_the_next_line_or_in_another_paper_leaves_the_review_behind() {
    use crate::FieldsApp::Word;
    use crate::word::{Document, Paper};

    let word = if cfg!(target_os = "macos") {
        "com.microsoft.Word"
    } else {
        "winword.exe"
    };
    let summon = |p: &mut Switcher<'_>, paper: &mut Paper, review: bool| {
        let page = paper.read().unwrap();
        let citation = review.then(|| page.asked(Word, &page.fields[0]).unwrap());
        p.open_with(json!({"language":"en-US","app":word,"resume":true,"summoned":true,
            "presentation":{"paste_ready":true,"document":{"kind":"word","style":page.style(Word),
                "citation":citation.map(|a|serde_json::to_string(&a).unwrap())}}}))
    };
    let cite = |p: &mut Switcher<'_>, paper: &mut Paper, opening, search: &str| {
        let scene = p.search(opening, 1, search);
        let (_, task) = p.task(&scene, button("cite"), 1);
        paper.insert_from_picker(handover(&task).word.as_ref().unwrap());
        p.done(
            &task,
            json!({"outcome":"delivered","effect":DeliveryEffect::WordInserted{},
            "word":{"outcome":"written","edited":0}}),
        );
        p.scene();
    };
    for other in [false, true] {
        let rig = Switching::new();
        let mut p = editing(&rig);
        p.choose(&rig.file(
            "paper.bib",
            "@book{pearl,title={Quiet Maps},author={Pearl, Ivo},year={2020}}
            @book{moor,title={Sea Roads},author={Moor, Eve},year={2022}}",
        ));
        let mut paper = Paper::for_picker("Draft.docx");
        let first = summon(&mut p, &mut paper, false);
        cite(&mut p, &mut paper, first, "pearl");
        let pearl = paper.read().unwrap().fields;
        summon(&mut p, &mut paper, true);
        let review = p.scene();
        assert_eq!(cited(&review)[0].label, "Quiet Maps");
        assert!(review.citation.as_ref().unwrap().replaces.is_some());

        let mut second = Paper::for_picker("Other.docx");
        let target = if other { &mut second } else { &mut paper };
        let opening = summon(&mut p, target, false);
        p.press(&review, button("cite"), 1);
        cite(&mut p, target, opening, "moor");
        let now = target.read().unwrap().fields;
        assert_eq!(now.len(), if other { 1 } else { 2 });
        assert!(now.last().unwrap().text.contains("Moor"));
        assert_eq!(paper.read().unwrap().fields[..1], pearl);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn restyling_word_only_offers_document_styles_and_names_the_actual_style() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(target_os = "macos") {
        "com.microsoft.Word"
    } else {
        "winword.exe"
    };
    let opening = p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
        "document":{"kind":"word","style":"ieee"}}}));
    let original = p.search(opening, 1, "atlas");
    let menu = p.touch(&original, button("cmd-WordRestyle"), 1);
    assert_eq!(
        json!(menu.panel)["about"],
        "Restyle Document · Now \u{2068}IEEE\u{2069}"
    );
    assert!(menu.buttons.iter().any(|b| b.id == "style-apa"));
    assert!(
        !menu
            .buttons
            .iter()
            .any(|b| matches!(b.id.as_str(), "style-pandoc" | "pin" | "alternative"))
    );
    let filtered = p.touch(&menu, json!({"touch":"filter","text":"pandoc"}), 1);
    assert!(!filtered.buttons.iter().any(|b| b.id == "style-pandoc"));
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn the_first_new_word_preview_uses_the_document_style_and_refusal_keeps_the_text() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(target_os = "macos") {
        "com.microsoft.Word"
    } else {
        "winword.exe"
    };
    let opening = p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
        "document":{"kind":"word","style":"apa"}}}));
    let original = p.search(opening, 1, "atlas, p. 23");
    let preview = citation_text(&original).unwrap();
    assert!(preview.contains("Vale") && preview.contains("2021") && preview.contains("23"));
    let (_, task) = p.task(&original, button("cite"), 7);
    let delivery = handover(&task);
    let field = delivery.word.as_ref().unwrap();
    assert_eq!(delivery.text, preview);
    assert!(field.change.is_none());
    assert_eq!(field.style, "apa");
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::WriteFailed{},
        "word":{"outcome":"refused","reason":"changed"}}),
    );
    let kept = p.scene();
    assert!(kept.field.set.is_none());
    assert_eq!(citation_text(&kept), Some(preview));
    p.press(&original, button("cite"), 8);
    assert!(p.settle().1.is_empty());
}

#[test]
fn replacing_one_work_in_a_group_preserves_the_other_but_not_the_old_page() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    p.choose(&rig.file(
        "three.bib",
        "@book{atlas,title={Island Atlas}}\n@book{tide,title={Tide Tables}}\n@book{moon,title={Moon Rise}}",
    ));
    let opening = p.open_with(
        json!({"language":"en-US","app":"com.apple.TextEdit","presentation":{"paste_ready":true,
        "document":{"kind":"text","before":"[see @at","after":"las, p. 3; @tide]"}}}),
    );
    let three = p.search(opening, 1, "moon");
    let changed = p.touch(&three, reference_button("replace", 0), 1);
    assert_eq!(citation_text(&changed), Some("[see @moon; @tide]"));
    let original = p.touch(&changed, button("undo"), 2);
    assert_eq!(citation_text(&original), Some("[see @atlas, p. 3; @tide]"));
}

fn reader(rig: &Switching) -> Switcher<'_> {
    let mut p = rig.picker();
    rig.file("first.pdf", "%PDF-1.7\nfirst");
    p.choose(&rig.file(
        "reader.bib",
        "@book{vale,title={Imaginary lanterns},file={:first.pdf:PDF}}",
    ));
    p
}

#[test]
fn reading_a_pdf_stages_the_reviewed_page_once_and_never_delivers_on_its_own() {
    let rig = Switching::new();
    let mut p = reader(&rig);
    let open = p.open(false);
    let scene = p.search(open, 1, "lanterns, p. 14");
    let (_, task) = p.task(&scene, row("read-paper", 0), 1);

    let PickerTask::Read {
        item,
        attachment: None,
        printed,
        words,
    } = &task.task
    else {
        panic!()
    };
    assert_eq!(printed.as_deref(), Some("14"));
    assert!(words.is_none());
    let locator = crate::picker::page_locator("19");
    let session = &mut p.picker.runner.as_mut().unwrap().session;
    let engine = &p.picker.engine;
    let (_, text) = session.preview_citation(engine, item, locator.clone()).unwrap();
    assert!(text.contains("19"));
    assert_eq!(session.citation()[0].details.locator.as_ref().unwrap().value, "14");
    session
        .stage_preview(engine, item, locator, ibis_core::contract::preview::PreviewNext::Search)
        .unwrap();
    p.picker.reader_changed();
    let staged = p.scene();
    let line = staged.citation.as_ref().unwrap();
    assert_eq!(line.references.len(), 1);
    assert!(line.references[0].added);
    assert_eq!(line.references[0].details.locator.as_ref().unwrap().value, "19");
    assert_eq!(line.text.as_deref(), Some(text.as_str()));
    let session = &mut p.picker.runner.as_mut().unwrap().session;
    session.stage_page(&p.picker.engine, item, None).unwrap();
    p.picker.reader_changed();
    let still = p.scene();
    assert_eq!(citation_text(&still), Some(text.as_str()));
    let previous = p.touch(&still, button("undo"), 2);
    assert_eq!(cited(&previous)[0].details.locator.as_ref().unwrap().value, "14");
    p.press(&previous, button("redo"), 3);
    assert_eq!(citation_text(&p.scene()), Some(text.as_str()));
    // Opened again for the same work, the reader still leaves Search empty.
    let again = p.search(open, 4, "lanterns");
    assert!(again.field.set.as_ref().is_none_or(|set| set.after < 4));
    let session = &mut p.picker.runner.as_mut().unwrap().session;
    session
        .stage_page(&p.picker.engine, item, crate::picker::page_locator("20"))
        .unwrap();
    p.picker.reader_changed();
    let back = p.scene();
    let set = back.field.set.as_ref().unwrap();
    assert_eq!((set.text.as_str(), set.after), ("", 4));
    let references = cited(&back);
    assert_eq!(references.len(), 1);
    assert_eq!(references[0].details.locator.as_ref().unwrap().value, "20");
    assert!(
        back.says
            .iter()
            .all(|m| m.text != crate::catalogue::say(None, "picker-reference-already-added", &[]))
    );
}

#[test]
fn a_reader_clue_only_carries_a_printed_label_and_must_still_name_the_opened_file() {
    use crate::preview::PreviewTarget;
    use crate::request::ItemSelector;
    for (printed, typed, expected, changed) in [
        (Some("ix"), None, Some("ix"), false),
        (None, None, None, false),
        (Some("bad label"), None, None, false),
        (Some("ix"), Some("611"), None, true),
        (Some("141"), Some("611"), Some("611"), false),
        (None, Some("58"), Some("58"), false),
    ] {
        let rig = Switching::new();
        let mut p = reader(&rig);
        p.open(false);
        let first = p.scene();
        let target = PreviewTarget::Item {
            item: ItemSelector::Key("vale".into()),
            attachment: None,
        };
        let (source, revision, _) = p
            .picker
            .engine
            .preview_snapshot(target, &crate::Cancellation::default())
            .unwrap();
        let mut page = source.reader_page(&revision, 17, printed).unwrap();
        page.typed = typed.map(str::to_owned);
        let clue = p.touch(&first, json!({"touch":"page","page":page}), 1);
        assert!(clue.clue.is_some());
        if changed {
            rig.file("first.pdf", "%PDF-1.7\nchanged");
        }
        let added = p.touch(&clue, button("use-page"), 2);
        if changed {
            assert!(added.citation.is_none());
            continue;
        }
        let line = added.citation.as_ref().unwrap();
        assert!(line.references[0].added);
        assert_eq!(
            line.references[0].details.locator.as_ref().map(|l| l.value.as_str()),
            expected
        );
    }
}

#[test]
fn shell_observations_do_not_consume_a_held_press_or_its_clipboard_guard() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let empty = p.scene();
    p.type_in(opening, 1, "atlas");
    p.press(&empty, button("add-next"), 7);
    p.press(&empty, json!({"touch":"shown","say":1}), 8);
    let added = p.touch(&empty, json!({"touch":"used","button":"add","mouse":false}), 9);
    assert!(cited(&added)[0].added);
    let (_, task) = p.task(&added, json!({"touch":"drag","provider":"invented"}), 10);
    let failure = json!({"id":task.id,"outcome":{"outcome":"failed"}});
    p.call(ShellMethod::Done, failure.clone());
    let problem = p.scene();
    assert!(!problem.says.is_empty());
    p.call(ShellMethod::Done, failure);
    p.type_in(opening, 2, "tide");
    assert!(p.scene().says.is_empty());
}

#[cfg(unix)]
#[test]
fn a_pane_quotation_needs_a_new_press_and_the_same_file_through_delivery() {
    // A concurrent fork can keep a just-written executable busy. An unreadable
    // outline would then name a different revision from the subsequent read.
    let program = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/picker-quotation.sh");
    for changed in [false, true] {
        let rig = Switching::new();
        let mut p = rig.picker();
        rig.file("atlas.pdf", "%PDF-1.7\n");
        p.choose(&rig.file(
            "quote.bib",
            "@book{atlas,title={Island Atlas},author={Lee, Ada},year={2026},file={atlas.pdf}}",
        ));
        let opening = p.open_with(json!({"language":"en-US","presentation":{"word_pane":true}}));
        let first = p.scene();
        p.picker.engine = p
            .picker
            .engine
            .clone()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program.clone()));
        let outline = p
            .picker
            .engine
            .outline(
                &crate::request::OutlineRequest {
                    item: ItemSelector::Key("atlas".into()),
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value;
        assert_eq!(outline.attachments[0].text, crate::service::TextAvailability::Available);
        let attachment = &outline.attachments[0].id;
        p.press(&first, json!({"touch":"document-style","id":"apa"}), 0);
        let atlas = p.search(opening, 1, "atlas");
        let review = p.touch(&atlas,json!({"touch":"passage","attachment":attachment,"pdf_page":1,"words":"The atlas holds a brass lantern.","quoting":true}),0);
        assert!(
            review.says.iter().any(|s| s.text.contains("brass lantern")),
            "{}",
            json!(review.says)
        );
        assert_eq!(cited(&review)[0].details.locator.as_ref().unwrap().value, "17");
        let same = p.touch(&atlas, button("cite"), 0);
        assert!(same.says.iter().any(|s| s.text.contains("brass lantern")));
        if changed {
            rig.file("atlas.pdf", "%PDF-1.7\nreplaced");
        }
        p.press(&same, button("cite"), 0);
        let (_, tasks) = p.settle();
        if changed {
            assert!(tasks.is_empty());
            continue;
        }
        let delivery = handover(&tasks[0]);
        assert_eq!(delivery.before.as_deref(), Some("“The atlas holds a brass lantern.” "));
        assert!(delivery.text.contains("17"));
    }
}

fn zotero_rig(server: &crate::service::sources::zotero_fixture::Server) -> Switching {
    let port = server.port;
    let mut rig = Switching::new();
    rig.engine = Box::new(move || Ok(Engine::with_zotero_port(port)?.without_file_watches()));
    rig.file("settings.json", r#"{"library":{"zotero":"user"}}"#);
    rig
}

fn invented_lanterns() -> serde_json::Value {
    json!({"itemType":"book","title":"Invented lanterns","date":"2024",
        "creators":[{"creatorType":"author","firstName":"Mira","lastName":"Vale"}]})
}

#[test]
fn cite_selection_stages_the_shown_zotero_order_and_waits_for_a_new_press() {
    let app = match crate::SYSTEM {
        ibis_core::destination::System::Macos => "org.zotero.zotero",
        ibis_core::destination::System::Windows => "zotero.exe",
        _ => "zotero",
    };
    let pick =
        |key: &str| json!({"uri": format!("http://zotero.org/users/local/abcd1234/items/{key}"), "itemType":"book"});
    for bbt in [true, false] {
        let server = crate::service::sources::zotero_fixture::Server::new();
        *server.added.lock().unwrap() = Some(invented_lanterns());
        if bbt {
            *server.better_bibtex_selection.lock().unwrap() =
                Some(json!([pick("SYNTH567"), pick("SYNTH234"), pick("SYNTH567")]));
        }
        let rig = zotero_rig(&server);
        let mut p = rig.picker();
        p.open_with(json!({"language":"en-US","app":app}));
        if !bbt {
            let empty = p.scene();
            p.press(
                &empty,
                json!({"touch":"zotero-rows", "titles":["Invented lanterns", "unknown", "invented  ATLAS."]}),
                0,
            );
        }
        let shown = p.scene();
        assert_eq!(
            shown.clue.as_ref().unwrap().detail,
            "Invented lanterns · Invented atlas"
        );
        let staged = p.touch(&shown, button("cite-selection"), 0);
        let rows = cited(&staged);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "Invented lanterns");
        assert_eq!(rows[1].label, "Invented atlas");
        p.press(&shown, button("cite"), 0);
        assert!(p.scene().citation.is_some());
    }
}

#[test]
fn zotero_keys_are_written_only_for_the_exact_offer_and_an_unchanged_library() {
    for change in [
        "none",
        "permission",
        "key",
        "extra",
        "alias",
        "other",
        "title",
        "url",
        "sharing",
        "typed",
    ] {
        let server = crate::service::sources::zotero_fixture::Server::new();
        let mut article = invented_lanterns();
        article["itemType"] = json!("journalArticle");
        article["pages"] = json!("1-9");
        article["url"] = json!("https://example.org/draft");
        *server.added.lock().unwrap() = Some(article);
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

        let rig = zotero_rig(&server);
        let mut p = rig.picker();
        let opening = p.open(false);
        let book = p.search(opening, 1, "lanterns");
        assert!(!book.buttons.iter().any(|b| b.id == "save-keys"));
        let menu = p.touch(&book, button(book.format_button.as_deref().unwrap()), 0);
        let menu = p.touch(&menu, json!({"touch":"filter","text":"Pandoc"}), 0);
        assert!(
            menu.buttons.iter().any(|b| b.id == "style-pandoc"),
            "{}",
            json!(menu.buttons)
        );
        let mut offer = p.touch(&menu, button("style-pandoc"), 0);
        assert!(
            offer.says.iter().any(|s| s.text.contains("vale2024invented")),
            "{}",
            json!(offer.says)
        );
        let mut item = server.added.lock().unwrap().clone().unwrap();
        assert!(item["citationKey"].is_null());
        match change {
            "permission" => {
                crate::write::allow_in_zotero(false);
                p.press(&offer, button("save-keys"), 0);
                offer = p.scene();
                assert!(crate::write::allow_in_zotero(true));
                assert!(server.added.lock().unwrap().as_ref().unwrap()["citationKey"].is_null());
            }
            "key" => item["citationKey"] = json!("own-key"),
            "extra" => item["extra"] = json!("Citation Key: own"),
            "alias" => item["extra"] = json!("Read. {:citation-key: own}"),
            "title" => item["title"] = json!("Invented lanterns of the coast"),
            "url" => item["url"] = json!("https://example.org/lanterns"),
            "other" => {
                let file = rig.home.path().join("other.bib");
                rig.file("other.bib", "@book{bridge,title={Imagined bridge}}");
                p.picker.engine.open_file(&file, &Default::default()).unwrap();
                rig.file("other.bib", "@book{vale2024invented,title={Imagined bridge}}");
            }
            "sharing" => server.sharing_off.store(true, std::sync::atomic::Ordering::Relaxed),
            "typed" => p.type_in(opening, 2, "new"),
            _ => (),
        }
        *server.added.lock().unwrap() = Some(item.clone());
        let result = p.touch(&offer, button("save-keys"), 0);
        let now = server.added.lock().unwrap().clone().unwrap();
        if matches!(change, "none" | "permission") {
            assert_eq!(
                now["citationKey"],
                "vale2024invented",
                "{change} {}",
                json!(result.says)
            );
            assert_eq!(citation_text(&result), Some("[@vale2024invented]"));
        } else {
            assert_eq!(now, item, "{change}");
        }
    }
}

fn project_app(rig: &Switching, file: &str) -> String {
    let app = ibis_core::destination::AppId::named("com.invented.writer", crate::SYSTEM);
    let settings = json!({"schema_version":2,
        "writings":[{"name":"Paper","format":"pandoc","bibliography":file}],
        "writing_apps":{(crate::app_context::app_key(&app)):"Paper"}});
    std::fs::write(&rig.settings, settings.to_string()).unwrap();
    app.id
}

fn project_preview<'a>(rig: &'a Switching, entry: &str) -> (Switcher<'a>, String, Arc<PickerScene>) {
    let project = rig.file("project.bib", "% Original\n");
    let source = rig.file("source.bib", entry);
    let app = project_app(rig, &project);
    let mut p = rig.picker();
    let opening = p.open_with(json!({"language":"en-US","file":source,"app":app}));
    let scene = p.search(opening, 1, "atlas");
    assert_eq!(citation_text(&scene), Some("[@atlas]"));
    (p, project, scene)
}

#[test]
fn a_project_key_taken_after_preview_stops_return_and_drag_even_without_a_doi() {
    for owner in ["atlas", "shore,ids={other,atlas}"] {
        let rig = Switching::new();
        let (mut p, project, scene) = project_preview(&rig, "@book{atlas,title={Island Atlas}}");
        let taken = format!("@book{{{owner},title={{Misty Shore}},doi={{10.5555/shore}}}}");
        std::fs::write(&project, &taken).unwrap();
        p.press(&scene, json!({"touch":"drag","provider":"held","row":0}), 1);
        let (next, tasks) = p.settle();
        assert!(tasks.is_empty(), "drag with {owner}");
        p.press(&next, button("cite"), 2);
        let (refused, tasks) = p.settle();
        assert!(tasks.is_empty(), "Return with {owner}");
        assert!(!refused.says.is_empty());
        assert_eq!(std::fs::read_to_string(&project).unwrap(), taken);
    }
}

#[test]
fn a_key_promised_to_one_work_is_given_again_only_to_that_work() {
    for (second, sent) in [
        ("title={Misty Shore},author={Fen, Ada},year={2011}", 0),
        ("title={Misty Shore}", 0),
        ("title={Island Atlas},author={Vale, Jo},year={2020}", 1),
        ("title={Island Atlas: A Survey},author={Vale, Jo}", 1),
        ("title={Island Atlas},year={2020}", 1),
        ("title={Island Atlas}", 1),
    ] {
        let rig = Switching::new();
        let first = "@book{atlas,title={Island Atlas},author={Vale, Jo},year={2020}}";
        let (mut p, project, shown) = project_preview(&rig, first);
        // Sent, and the app never said whether it arrived.
        let _ = p.task(&shown, button("cite"), 1);
        let file = rig.file("second.bib", &format!("@book{{atlas,{second}}}"));
        let app = project_app(&rig, &project);
        let mut p = rig.picker();
        let opening = p.open_with(json!({"language":"en-US","file":file,"app":app}));
        let scene = p.search(opening, 1, "atlas");
        assert_eq!(citation_text(&scene), Some("[@atlas]"));
        p.press(&scene, button("cite"), 2);
        let (_, tasks) = p.settle();
        assert_eq!(tasks.len(), sent, "{second}");
    }
}

#[test]
fn a_drag_checks_the_project_and_source_again_for_both_the_row_and_the_citation() {
    let rig = Switching::new();
    let (mut p, project, mut scene) = project_preview(&rig, "@book{atlas,title={Island Atlas},doi={10.5555/atlas}}");
    for changed in 0..4 {
        match changed {
            1 => std::fs::write(&project, "@book{shore,ids={atlas},title={Shore},doi={10.5555/shore}}").unwrap(),
            2 => {
                project_app(&rig, &rig.file("second.bib", "% New\n"));
            }
            3 => {
                project_app(&rig, &project);
                std::fs::write(&project, "% Original\n").unwrap();
                rig.file("source.bib", "@book{atlas,title={Other book}}");
            }
            _ => (),
        }
        for row in [Some(0), None] {
            p.press(&scene, json!({"touch":"drag","provider":"held","row":row}), 1);
            let (next, tasks) = p.settle();
            assert_eq!(tasks.len(), usize::from(changed == 0), "case {changed}, row {row:?}");
            scene = next;
        }
    }
}

#[test]
fn saving_to_zotero_needs_a_fresh_confirmation_and_never_cites() {
    let server = crate::service::sources::zotero_fixture::Server::new();
    let saved = server.added.clone();
    crate::write::serve_zotero(move |line, body| match line {
        "GET /api/" | "GET /api/users/0/items?format=versions&limit=1" => (200, 1, json!({})),
        "GET /api/itemTypeFields?itemType=book" => (
            200,
            1,
            json!([{"field":"title"},{"field":"date"},{"field":"citationKey"}]),
        ),
        "GET /api/itemTypeCreatorTypes?itemType=book" => (200, 1, json!([{"creatorType":"author"}])),
        "POST /api/users/0/items" => {
            assert_eq!(body[0]["title"], "Northern Caves");
            assert!(saved.lock().unwrap().replace(body[0].clone()).is_none());
            (200, 2, json!({"successful":{"0":{"key":body[0]["key"]}}}))
        }
        get if get.starts_with("GET /api/users/0/items/") => match &*saved.lock().unwrap() {
            Some(_) if get.contains("/children") => (200, 2, json!([])),
            Some(item) => (200, 2, json!({"key":item["key"],"version":2,"data":item})),
            None => (404, 1, json!(null)),
        },
        patch if patch.starts_with("PATCH /api/users/0/items/") => {
            assert_eq!(*body, json!({"deleted":1}));
            assert!(saved.lock().unwrap().take().is_some());
            (204, 3, json!(null))
        }
        _ => panic!("{line}"),
    });
    let rig = zotero_rig(&server);
    let mut p = rig.picker();
    let opening = p.open(false);
    let text = "@book{newbook,title={Northern Caves},author={Vale, Jo},year={2017}}";
    let entry = p.search(opening, 1, text);
    let first = p.touch(&entry, button("save-entry"), 0);
    assert!(first.panel.is_some(), "{}", json!(first.says));
    p.type_in(opening, 2, "changed");
    p.touch(&first, button("confirm-save"), 0);
    assert!(server.added.lock().unwrap().is_none());
    let entry = p.search(opening, 3, text);
    let preview = p.touch(&entry, button("save-entry"), 0);
    let saved = p.touch(&preview, button("confirm-save"), 0);
    assert!(server.added.lock().unwrap().is_some(), "{}", json!(saved.says));
    assert!(saved.field.set.is_none());
    let undone = p.touch(&saved, button("undo-entry"), 0);
    assert!(server.added.lock().unwrap().is_none());
    let said = json!(undone.says).to_string();
    assert!(said.contains("Took back"), "{said}");
}

#[cfg(unix)]
#[test]
fn dropping_a_new_pdf_needs_review_of_the_same_file_and_never_changes_the_field() {
    use std::os::unix::fs::PermissionsExt;
    for changed in [true, false] {
        let rig = Switching::new();
        let mut p = books(&rig);
        p.open(false);
        let first = p.scene();
        let said = ibis_sources::pdf::Said {
            pages: 1,
            info: ibis_sources::pdf::Stated {
                title: Some("Invented brass lanterns".into()),
                ..Default::default()
            },
            xmp: Default::default(),
            text: vec!["Invented brass lanterns".into()],
        };
        let answer = serde_json::to_string(&ibis_sources::pdf::Answer::Details(Box::new(said))).unwrap();
        // The reader script contains the key "invented". Beside the .bib it
        // would rightly count as a possible draft using the new reference.
        let tools = crate::test_support::scratch().unwrap();
        let program = tools.path().join("invented-ibis");
        std::fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        p.picker.engine = p
            .picker
            .engine
            .clone()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
        let pdf = "%PDF-1.7\ninvented\n";
        let path = rig.file("study.pdf", pdf);
        let bib = rig.home.path().join("atlas.bib");
        let before = std::fs::read_to_string(&bib).unwrap();
        let proposed = p.touch(&first, json!({"touch":"drop","what":{"kind":"file","path":path}}), 0);
        assert_eq!(
            proposed.clue.as_ref().map(|c| c.title.as_str()),
            Some("Invented brass lanterns"),
            "{}",
            json!(proposed.says)
        );
        let review = p.touch(&proposed, button("review-pdf"), 0);
        assert!(
            json!(review.panel).to_string().contains("study.pdf"),
            "{}",
            json!(review.says)
        );
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), before);
        if changed {
            rig.file("study.pdf", "%PDF-1.7\ndifferent\n");
        }
        let result = p.touch(&review, button("confirm-save"), 0);
        assert!(result.field.set.is_none());
        let after = std::fs::read_to_string(&bib).unwrap();
        if changed {
            assert_eq!(after, before);
            assert!(!result.says.is_empty());
        } else {
            assert!(after.contains("Invented brass lanterns"), "{}", json!(result.says));
            assert!(after.contains(".pdf"));
            let undone = p.touch(&result, button("undo-entry"), 0);
            let left = std::fs::read_to_string(&bib).unwrap();
            assert_eq!(left, before, "{}", json!(undone.says));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), pdf);
        }
    }
}

#[test]
fn an_editor_cites_as_the_file_in_front_takes_it() {
    let code = ["com.microsoft.VSCode", "Code.exe", "code"][if cfg!(target_os = "macos") {
        0
    } else if cfg!(windows) {
        1
    } else {
        2
    }];
    let rig = Switching::new();
    let mut p = books(&rig);
    for (text, format) in [("latex", "cite"), ("typst", "typst"), ("markdown", "pandoc")] {
        p.open_with(json!({"language":"en-US","app":code,"summoned":true,"resume":false,
            "presentation":{"text":text}}));
        assert_eq!(p.picker.runner.as_ref().unwrap().scope.format.as_deref(), Some(format));
    }
}

#[test]
fn a_manuscript_needs_both_presses_and_the_same_declaration_and_window() {
    for change in ["none", "typed", "edited", "window", "encoded"] {
        let rig = Switching::new();
        let mut p = books(&rig);
        let path = rig.file("Ink draft.tex", r"\bibliography{local}");
        rig.file("local.bib", "@book{beacon,title={Beacon Hall},year={2026}}");
        let url = url::Url::from_file_path(path).unwrap().to_string();
        let url = if change == "encoded" {
            url.replace("Ink", "%2FInk")
        } else {
            url
        };
        let mut ask = json!({"language":"en-US","app":"org.example.Ink","summoned":true,"resume":true,
            "history_document":{"name":"Ink draft.tex","identity":"a".repeat(64)},
            "presentation":{"foreground_document":url}});
        let opening = p.open_with(ask.clone());
        let first = p.scene();
        if change == "encoded" {
            assert!(first.clue.is_none());
            continue;
        }
        assert!(first.clue.is_some(), "{}", json!(first.says));
        let reviewed = p.touch(&first, button("document-library"), 0);
        assert_eq!(
            reviewed.clue.as_ref().map(|c| c.detail.as_str()),
            Some("local.bib"),
            "{}",
            json!(reviewed.says)
        );
        if change == "typed" {
            p.type_in(opening, 1, "atlas");
        }
        if change == "edited" {
            rig.file("Ink draft.tex", r"\bibliography{other}");
        }
        p.press(&reviewed, button("document-library"), 0);
        let (_, tasks) = p.settle();
        if matches!(change, "typed" | "edited") {
            assert!(tasks.is_empty());
            continue;
        }
        assert!(matches!(tasks[0].task, PickerTask::Reload {}));
        ask["summoned"] = json!(false);
        ask["reload"] = json!(true);
        ask["presentation"] = json!({});
        if change == "window" {
            ask["history_document"]["identity"] = json!("b".repeat(64));
        }
        let opening = p.open_with(ask);
        let result = p.search(opening, 1, "beacon");
        if change == "window" {
            assert!(result.main.is_none());
        } else {
            assert_eq!(citation_text(&result), Some(r"\cite{beacon}"));
            rig.file("Ink draft.tex", r"\bibliography{other}");
            p.press(&result, button("cite"), 0);
            let (_, tasks) = p.settle();
            assert!(tasks.is_empty());
        }
    }
}

#[test]
fn only_this_document_can_stage_a_whole_previous_citation_with_its_pages() {
    for change in ["none", "changed", "clear", "other"] {
        let rig = Switching::new();
        let mut p = books(&rig);
        let ask = |letter: &str| {
            json!({"language":"en-US","app":"org.example.Ink","summoned":true,"resume":true,
            "history_document":{"name":"Draft.tex","identity":letter.repeat(64)}})
        };
        let opening = p.open_with(ask("a"));
        let atlas = p.search(opening, 1, "atlas, p. 7");
        p.touch(&atlas, button("add"), 0);
        let both = p.search(opening, 2, "tide, p. 12");
        assert_eq!(cited(&both).len(), 2);
        let (_, task) = p.task(&both, button("cite"), 0);
        p.done(
            &task,
            json!({"outcome":"delivered","effect":DeliveryEffect::Copied{reason:None}}),
        );
        let _ = p.scene();
        p.open_with(ask("b"));
        assert!(p.scene().clue.is_none());
        if change == "changed" {
            rig.file("atlas.bib","@book{atlas,title={Wrong Work},year={2030}}\n@book{tide,title={Tide Tables},author={Vale, Tim},year={2023}}");
        }
        let mut again = ask("a");
        again["reload"] = json!(true);
        p.open_with(again);
        let offered = p.scene();
        if change == "changed" {
            assert!(offered.clue.is_none());
            continue;
        }
        assert!(
            offered.buttons.iter().any(|b| b.id == "cited-0"),
            "{}",
            json!(offered.clue)
        );
        let label = &offered.buttons.iter().find(|b| b.id == "cited-0").unwrap().label;
        assert!(label.starts_with(citation_text(&both).unwrap()), "{label}");
        let staged = p.touch(&offered, button("cited-0"), 0);
        let refs = cited(&staged);
        assert_eq!(
            refs.iter()
                .map(|r| r.details.locator.as_ref().unwrap().value.as_str())
                .collect::<Vec<_>>(),
            ["7", "12"]
        );
        match change {
            "other" => {
                p.open_with(ask("b"));
                assert!(p.scene().citation.is_none());
            }
            "clear" => {
                p.call(
                    ShellMethod::SettingsChange,
                    json!(SettingsChangeRequest::ClearHistory {}),
                );
                let cleared = p.touch(&staged, button("cite"), 0);
                assert!(cleared.clue.is_none() && cleared.citation.is_none());
            }
            _ => {
                p.press(&staged, button("undo"), 0);
                assert!(p.scene().citation.is_none());
            }
        }
    }
}

#[test]
fn waiting_additions_invite_review_without_acting_on_the_proposal() {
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
            crate::write::AddReference {
                library: None,
                identifier: None,
                fields: fields.as_object().unwrap().clone(),
            },
            &Cancellation::default(),
        )
        .unwrap();
    let mut desktop = rig.picker();
    desktop.call(ShellMethod::ChangesSubscribe, json!({"desktop":true}));

    let opening = picker.open(false);
    let scene = picker.scene();
    assert!(
        scene
            .says
            .iter()
            .any(|s| s.text == "One request from an AI app awaits review")
    );
    picker.type_in(opening, 1, "atlas");
    let typed = picker.scene();
    picker.press(&typed, button("review-proposals"), 0);
    let (_, tasks) = picker.settle();
    assert!(matches!(&tasks[0].task,PickerTask::Home{page} if page=="added-by-ai"));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Quiet signals"));
    desktop.call(
        ShellMethod::SystemReferenceChange,
        json!(SystemReferenceChange::ReviewAiAddition {
            decision: AiAdditionDecision::DontAdd { id: proposal.id },
        }),
    );

    picker.type_in(opening, 2, "");
    let cleared = picker.scene();
    assert!(!cleared.buttons.iter().any(|b| b.id == "review-proposals"));
}

#[test]
fn text_size_commands_persist_without_changing_the_search() {
    use ibis_core::contract::settings::TextSize::*;
    let rig = Switching::new();
    let mut p = books(&rig);
    let mut scene = p.start("atlas, p. 19");
    let citation = scene.citation.as_ref().unwrap().text.clone();
    for (id, size) in [
        ("cmd-LargerText", Larger),
        ("cmd-SmallerText", Default),
        ("cmd-SmallerText", Smaller),
        ("cmd-ResetTextSize", Default),
    ] {
        p.press(&scene, button(id), 0);
        scene = p.scene();
        assert_eq!(scene.text_size, size);
        assert_eq!(settings::load(&rig.settings).settings.portable.text_size(), size);
        assert!(scene.field.set.is_none());
        assert_eq!(scene.citation.as_ref().unwrap().text, citation);
        let limit = if size == Default { "cmd-ResetTextSize" } else { id };
        let reason = scene
            .buttons
            .iter()
            .find(|b| b.id == limit)
            .unwrap()
            .off
            .clone()
            .unwrap();
        p.press(&scene, button(limit), 0);
        scene = p.scene();
        assert!(scene.says.iter().any(|s| s.text == reason));
    }
}

#[test]
fn keyboard_help_leaves_the_offer_and_field_alone() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas, p. 19");
    let help = atlas.buttons.iter().find(|b| b.id == "cmd-KeyboardHelp").unwrap();
    assert!(!help.keys.is_empty());
    let delivery = atlas.shortcuts.iter().find(|g| g.title == "Deliver").unwrap();
    assert!(
        delivery
            .items
            .iter()
            .any(|item| item.keys.iter().any(|k| k.key == "Return" && k.modifiers.is_empty()))
    );
    p.press(&atlas, button(&help.id), 0);
    let (same, tasks) = p.settle();
    assert!(matches!(tasks.as_slice(),[task] if matches!(task.task,PickerTask::Help{})));
    assert!(same.field.set.is_none());
    assert_eq!(
        same.citation.as_ref().unwrap().text,
        atlas.citation.as_ref().unwrap().text
    );
    let menu = p.touch(&same, button("cmd-Actions"), 0);
    p.press(&menu, button(&help.id), 0);
    let (menu, tasks) = p.settle();
    assert!(matches!(tasks.as_slice(),[task] if matches!(task.task,PickerTask::Help{})));
    let returns: Vec<_> = menu
        .shortcuts
        .iter()
        .flat_map(|g| &g.items)
        .filter(|item| item.keys.iter().any(|k| k.key == "Return" && k.modifiers.is_empty()))
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(returns, ["Run Command"]);
    // The key that opened the commands closes them.
    let back = p.touch(&menu, button("cmd-Actions"), 0);
    assert!(
        back.panel.is_none(),
        "{:?}",
        serde_json::json!(back.panel)
            .to_string()
            .chars()
            .take(300)
            .collect::<String>()
    );
    assert!(back.citation.is_some(), "no citation");
}

#[test]
fn browsing_a_format_shows_a_sample_page_without_replacing_the_citation_ticket() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas, p. 7");
    let menu = p.touch(&atlas, button(atlas.format_button.as_deref().unwrap()), 0);
    let formats = p.touch(&menu, json!({"touch":"filter","text":"APA"}), 0);
    assert!(formats.buttons.iter().any(|b| b.id == "style-apa"));
    let page = p.touch(&formats, json!({"touch":"mark","id":"style-apa"}), 0);
    let panel = json!(page.panel);
    let preview = &panel["preview"];
    assert_eq!(preview["sample"]["heading"], "References", "{preview}");
    assert!(preview["citation"]["text"].as_str().unwrap().contains("7"));
    assert!(preview["entry"]["text"].as_str().unwrap().contains("Island"));
    // The example is one sentence, also around a whole entry with its own full stop.
    let ending = |format: &str, words: &str| {
        let mut p = books(&rig);
        let atlas = p.start("atlas, p. 7");
        let menu = p.touch(&atlas, button(atlas.format_button.as_deref().unwrap()), 0);
        let formats = p.touch(&menu, json!({"touch":"filter","text":words}), 0);
        let page = p.touch(&formats, json!({"touch":"mark","id":format!("style-{format}")}), 0);
        let preview = json!(page.panel)["preview"].clone();
        format!(
            "{}{}",
            preview["citation"]["text"].as_str().unwrap(),
            preview["sample"]["after"].as_str().unwrap()
        )
    };
    for (format, words) in [("apa", "APA"), ("ieee", "IEEE"), ("nature", "Nature")] {
        let shown = ending(format, words);
        assert!(shown.ends_with('.') && !shown.ends_with(".."), "{format}: {shown}");
    }
    let back = p.touch(&page, button("escape"), 0);
    let (_, task) = p.task(&back, button("cite"), 1);
    let delivery = handover(&task);
    assert_eq!(Some(&delivery.text), atlas.citation.as_ref().unwrap().text.as_ref());
}

#[test]
fn an_expired_writer_menu_command_cannot_offer_a_fresh_insertion_or_drag() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let opening = p.open_with(json!({"language":"en-US","app":"soffice.bin",
      "writer_token":"f".repeat(32),"summoned":true,"presentation":{"paste_ready":true}}));
    let shown = p.search(opening, 1, "atlas");
    assert!(p.picker.runner.as_ref().unwrap().session.refused.is_some());
    p.press(&shown, button("cite"), 1);
    assert!(p.settle().1.is_empty());
}

#[test]
fn a_draft_resumed_over_another_app_names_the_change_and_keeps_the_page() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open_with(json!({"language":"en-US","app":"org.example.Ink"}));
    let typed = p.search(opening, 1, "atlas, p. 19");
    p.touch(&typed, button("add"), 1);
    p.open_with(json!({"language":"en-US","resume":true,"app":"org.example.Page"}));
    let resumed = p.scene();
    assert!(
        resumed
            .says
            .iter()
            .any(|s| s.text.contains("different app") && s.text.contains("just now"))
    );
    assert_eq!(cited(&resumed)[0].details.locator.as_ref().unwrap().value, "19");
}

#[test]
fn undo_library_uses_only_the_live_settings_receipt() {
    let rig = Switching::new();
    let mut p = books(&rig);
    p.open(false);
    let _ = p.scene();
    let other = rig.file(
        "other.bib",
        "@book{other,title={Other Atlas},author={Lind, Bo},year={2022}}",
    );
    p.choose(&other);
    p.open(true);
    let switched = p.scene();
    assert_eq!(switched.library.as_deref(), Some("other"));
    assert!(switched.says[0].buttons.iter().any(|id| id == "undo-library"));
    assert!(switched.says[0].close.is_some());
    p.press(&switched, button("undo-library"), 1);
    let (_, tasks) = p.settle();
    assert!(tasks.iter().any(|t| matches!(t.task, PickerTask::Reload {})));
    let opening = p.open(true);
    p.type_in(opening, 1, "tide");
    assert_eq!(cited(&p.scene())[0].label, "Tide Tables");
}

#[test]
fn details_keep_the_same_reference_from_first_letter_to_shelf() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let first = p.start("atlas, p. 12");
    let edit = p.touch(&first, reference_button("details", 0), 1);
    let id = &cited(&edit)[0].id;
    p.press(
        &edit,
        json!({"touch":"details","reference":0,"control":"prefix","locator_kind":"page","details":{"prefix":"s"}}),
        1,
    );
    let typed = p.scene();
    assert_eq!(&cited(&typed)[0].id, id);
    let shelf = p.touch(&typed, button("finish-details"), 1);
    let added = &cited(&shelf)[0];
    assert!(added.added);
    assert_eq!(&added.id, id);
    assert_eq!(added.details.prefix.as_deref(), Some("s"));
    assert_eq!(added.details.locator.as_ref().unwrap().value, "12");
}

#[test]
fn add_from_details_only_takes_the_proposal_that_was_opened() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let first = p.search(opening, 1, "atlas");
    p.touch(&first, button("add"), 1);
    let two = p.search(opening, 2, "tide, p. 28");
    let details = |scene: &PickerScene, added: bool| {
        let reference = cited(scene).iter().position(|r| r.added == added).unwrap();
        reference_button("details", reference)
    };
    let edit = p.touch(&two, details(&two, true), 1);
    let back = p.touch(&edit, button("finish-details"), 1);
    assert!(cited(&back).iter().any(|r| !r.added));
    let proposal = p.touch(&back, details(&back, false), 1);
    p.type_in(opening, 3, "tide, p. 31");
    let changed = p.touch(&proposal, button("finish-details"), 1);
    assert!(cited(&changed).iter().any(|r| !r.added));
    let ready = p.touch(&changed, details(&changed, false), 1);
    let shelf = p.touch(&ready, button("finish-details"), 1);
    assert!(cited(&shelf).iter().all(|r| r.added));
    assert_eq!(shelf.field.set.as_ref().unwrap().after, 3);
}

#[test]
fn choosing_a_manuscript_reviews_the_named_bib_and_rechecks_it_before_switching() {
    for change in [false, true] {
        let rig = Switching::new();
        let mut p = books(&rig);
        let path = rig.file("Ink.tex", r"\bibliography{local}");
        rig.file("local.bib", "@book{beacon,title={Beacon Hall},year={2026}}");
        p.open(false);
        let scene = p.scene();
        let (_, task) = p.task(&scene, button("cmd-ChooseManuscript"), 1);
        assert!(matches!(task.task, PickerTask::ChooseFile { .. }));
        p.done(&task, json!({"outcome":"chosen","path":path}));
        let review = p.scene();
        assert_eq!(review.clue.as_ref().unwrap().detail, "local.bib");
        if change {
            rig.file("Ink.tex", r"\bibliography{other}");
        }
        p.press(&review, button("document-library"), 1);
        let (_, tasks) = p.settle();
        if change {
            assert!(tasks.is_empty());
        } else {
            assert!(matches!(tasks[0].task, PickerTask::Reload {}));
            let opening = p.open_with(json!({"language":"en-US","resume":true,"reload":true,"summoned":false}));
            p.type_in(opening, 1, "beacon");
            assert_eq!(citation_text(&p.scene()), Some(r"\cite{beacon}"));
            assert_eq!(
                settings::load(&rig.settings).settings.device.document_libraries.len(),
                1
            );
        }
    }
}

#[test]
fn clipboard_match_requires_one_exact_local_work_and_preserves_the_search() {
    let rig = Switching::new();
    let mut p = rig.picker();
    p.choose(&rig.file(
        "islands.bib",
        "@book{atlas,title={Island Atlas},author={Vale, Ann},year={2021}}
@book{tide,title={Tide Tables},author={Vale, Tim},year={2023}}
@book{coast,title={Island Coast},author={Vale, Ann},year={2022}}
@book{coast2,title={Island Coast},author={Beck, Mo},year={2014}}",
    ));
    let mut scene = p.start("tide, p. 8");
    for (text, exact) in [("Island", false), ("Island Coast", false), ("Island Atlas", true)] {
        let (_, task) = p.task(&scene, button("cmd-SuggestClipboard"), 9);
        assert_eq!(task.clipboard_guard, Some(9));
        p.done(&task, json!({"outcome":"text","text":text}));
        scene = p.scene();
        assert_eq!(scene.clue.as_ref().unwrap().title == text, exact);
    }
    let added = p.touch(&scene, button("cite-selection"), 0);
    assert!(added.field.set.is_none());
    let rows = cited(&added);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].label, "Island Atlas");
    assert_eq!(rows[1].label, "Tide Tables");
}

#[test]
fn pasted_identifier_opens_only_on_a_press_for_that_exact_destination() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let old = p.search(opening, 1, "10.1234/wharf");
    p.type_in(opening, 2, "10.1234/lantern");
    let shown = p.touch(&old, button("open-identifier"), 0);
    let (_, task) = p.task(&shown, button("open-identifier"), 0);

    assert!(matches!(&task.task, PickerTask::Open { uri, .. } if uri == "https://doi.org/10.1234/lantern"));
}

#[test]
fn checking_the_clipboard_is_local_and_a_late_capture_cannot_replace_a_search() {
    for late in [true, false] {
        let rig = Switching::new();
        let mut p = books(&rig);
        let opening = p.open(false);
        let first = p.search(opening, 1, "tide, p. 8");
        let (_, task) = p.task(&first, button("cmd-CheckCopiedCitation"), 9);
        assert_eq!(task.clipboard_guard, Some(9));
        assert!(matches!(
            task.task,
            PickerTask::Capture {
                source: ibis_core::contract::picking::PickerCapture::Clipboard
            }
        ));
        if late {
            p.type_in(opening, 2, "atlas");
        }
        p.done(&task, json!({"outcome":"text","text":"[@atlas]"}));
        let (after, tasks) = p.settle();
        assert!(tasks.is_empty());
        assert!(after.field.set.is_none());
        assert_eq!(after.clue.is_some(), !late);
        assert_eq!(
            cited(&after)[0].label,
            if late { "Island Atlas" } else { "Tide Tables" }
        );
    }
}

#[test]
fn welcome_practice_keeps_the_page_and_returns_to_the_unfinished_search() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let typed = p.search(opening, 1, "tide, p. 8");
    p.touch(&typed, button("add"), 0);
    let prior = p.search(opening, 2, "atlas");
    let sample = p.open_with(json!({"language":"en-US","practice":{"language":"en-US","words":"Turing 433"}}));
    let guide = p.scene();
    assert!(guide.field.set.as_ref().unwrap().text.is_empty());
    assert!(guide.clue.as_ref().unwrap().detail.contains("Turing 433"));
    assert!(!guide.buttons.iter().any(|b| b.id.starts_with("cmd-")));
    let preview = p.search(sample, 1, "Turing 433");
    assert!(
        preview
            .buttons
            .iter()
            .any(|b| b.id == "cite" && b.label == "Practice Citation")
    );
    let (_, task) = p.task(&preview, button("cite"), 0);

    let PickerTask::PracticeComplete { citation, items } = &task.task else {
        panic!()
    };
    assert!(citation.contains("433"));
    assert_eq!(items[0].locator.as_ref().unwrap().value, "433");
    p.open_with(json!({"language":"en-US","practice":{"language":"en-US"}}));
    let fresh = p.scene();
    assert!(fresh.field.prompt.contains("Shannon"));
    let (_, task) = p.task(&fresh, button("own-library"), 0);

    assert!(matches!(task.task, PickerTask::UseOwnLibrary {}));
    p.open_with(json!({"language":"en-US","resume":true}));
    let back = p.scene();
    assert_eq!(back.field.set.as_ref().unwrap().text, "atlas");
    let restored = cited(&back);
    assert_eq!(restored.len(), 2);
    for (now, earlier) in restored.iter().zip(cited(&prior)) {
        assert_eq!(now.item, earlier.item);
        assert_eq!(now.details, earlier.details);
        assert_eq!(now.added, earlier.added);
    }
}

#[test]
fn library_selection_says_use_references_and_only_returns_the_selected_work() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open_with(json!({"language":"en-US","choose":"many"}));
    let shown = p.search(opening, 1, "atlas");
    assert!(
        shown
            .buttons
            .iter()
            .any(|b| b.id == "cite" && b.label == "Use References")
    );
    let (_, task) = p.task(&shown, button("cite"), 0);

    let PickerTask::Chosen { works } = &task.task else {
        panic!()
    };
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].item, cited(&shown)[0].item);
}

#[test]
fn share_reviews_only_the_staged_references_from_the_pressed_scene() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let typed = p.search(opening, 1, "atlas");
    assert!(!typed.buttons.iter().any(|b| b.id == "cmd-ShareReferences"));
    p.touch(&typed, button("add"), 0);
    let shown = p.search(opening, 2, "tide, p. 8");
    let (still, task) = p.task(&shown, button("cmd-ShareReferences"), 0);

    let PickerTask::Share { works } = &task.task else {
        panic!()
    };
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].item, cited(&shown)[0].item);
    assert_eq!(still.field, shown.field);
    assert_eq!(still.field.typed, 2);
    assert!(still.field.set.as_ref().is_none_or(|set| set.after < still.field.typed));
    p.done(&task, json!({"outcome":"done"}));
    let both = p.touch(&still, button("add"), 0);
    p.press(&shown, button("cmd-ShareReferences"), 0);
    assert_eq!(cited(&p.scene()).len(), 2);
    let (_, task) = p.task(&both, button("cmd-ShareReferences"), 0);

    let PickerTask::Share { works } = &task.task else {
        panic!()
    };
    assert_eq!(works.len(), 2);
    for (work, staged) in works.iter().zip(cited(&both)) {
        assert_eq!(work.item, staged.item);
    }
}

#[test]
fn add_reference_from_no_matches_keeps_the_query_local_and_intact() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let shown = p.start("Unlisted marbles");
    assert!(
        shown
            .empty
            .as_ref()
            .unwrap()
            .buttons
            .iter()
            .any(|id| id == "add-reference")
    );
    let (scene, task) = p.task(&shown, button("add-reference"), 0);
    assert!(scene.field.set.is_none());
    assert_eq!(scene.empty, shown.empty);

    assert!(matches!(&task.task, PickerTask::Home { page } if page == "add-reference"));
}

#[test]
fn the_picker_opens_the_named_library_list_without_staging_it() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let mut first = p.search(opening, 1, "tide");
    for (id, expected) in [
        ("cmd-CitedSinceOpening", "cited-since-opening"),
        ("cmd-CheckLibrary", "check-library"),
        ("cmd-AddReference", "add-reference"),
    ] {
        if matches!(expected, "check-library" | "add-reference") && crate::abilities::find(expected).is_none() {
            continue;
        }
        p.press(&first, button(id), 1);
        let (scene, tasks) = p.settle();
        assert!(
            tasks
                .iter()
                .any(|t| matches!(&t.task, PickerTask::Home { page } if page == expected))
        );
        assert!(!cited(&scene)[0].added);
        first = scene;
        p.call(
            ShellMethod::Done,
            json!({"id":tasks[0].id,"outcome":{"outcome":"done"}}),
        );
    }
}

#[test]
fn placeholder_only_takes_one_unfiltered_literal_search_and_never_a_newer_one() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let open = p.open(false);
    for (i, query) in ["in:Private marsh", "marsh; reef", "[marsh]", "atlas"]
        .into_iter()
        .enumerate()
    {
        p.type_in(open, i as u64 + 1, query);
        assert!(!p.scene().buttons.iter().any(|b| b.id == "cmd-LeavePlaceholder"));
    }
    let miss = p.search(open, 5, "unlisted marsh");
    assert!(miss.buttons.iter().any(|b| b.id == "cmd-LeavePlaceholder"));
    p.type_in(open, 6, "marsh maps, p. 42");
    let newer = p.touch(&miss, button("cmd-LeavePlaceholder"), 7);
    let (_, task) = p.task(&newer, button("cmd-LeavePlaceholder"), 8);
    let delivery = handover(&task);
    assert_eq!(delivery.text, "[cite: marsh maps, p. 42]");
    assert!(delivery.word.is_none());
    assert_eq!(task.clipboard_guard, Some(8));
}

#[test]
fn pinning_a_browsed_format_keeps_its_filter_selection_and_sample() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas, p. 7");
    let menu = p.touch(&atlas, button("cmd-WhyFormat"), 0);
    assert_eq!(menu.footer, ["references", "pin"]);
    assert!(
        matches!(&menu.panel, Some(ibis_core::contract::picking::PickerPanel::Menu { groups, .. })
        if groups.iter().all(|group| group.buttons.iter().all(|id| id != "references")))
    );
    let pins = |scene: &PickerScene| {
        let panel = json!(scene.panel);
        let groups = panel["groups"].as_array().unwrap();
        let mut pinned = groups.iter().filter(|g| g["label"] == "Pinned formats");
        let items = pinned.next().map(|group| group["buttons"].clone()).unwrap_or(json!([]));
        assert!(pinned.next().is_none());
        items
    };
    assert_eq!(pins(&menu), json!([]));
    assert_ne!(menu.main.as_deref(), Some("pin"));
    let filtered = p.touch(&menu, json!({"touch":"filter","text":"IEEE"}), 0);
    let selected = p.touch(&filtered, json!({"touch":"mark","id":"style-ieee"}), 0);
    let preview = json!(selected.panel)["preview"].clone();
    assert!(!preview.is_null());
    let pinned = p.touch(&selected, button("pin"), 0);
    assert_eq!(pins(&pinned), json!(["style-ieee"]));
    let unpinned = p.touch(&pinned, button("pin"), 0);
    assert_eq!(pins(&unpinned), json!([]));
    for scene in [&pinned, &unpinned] {
        assert_eq!(scene.footer, ["references", "pin"]);
        let panel = json!(scene.panel);
        assert_eq!(panel["filter"], "IEEE");
        assert_eq!(panel["marked"], "style-ieee");
        assert_eq!(scene.main.as_deref(), Some("style-ieee"));
        assert_eq!(panel["preview"], preview);
        assert_eq!(scene.format, atlas.format);
    }
    let none = p.touch(&unpinned, json!({"touch":"filter","text":"zzzznotastyle"}), 0);
    assert!(!none.buttons.iter().any(|b| b.id == "pin"));
    assert_eq!(none.footer, ["references"]);
}

#[test]
fn why_format_offers_a_reversible_pin_and_a_way_back_to_references() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let atlas = p.start("atlas");
    let menu = p.touch(&atlas, button("cmd-WhyFormat"), 0);
    let label = |scene: &PickerScene| scene.buttons.iter().find(|b| b.id == "pin").unwrap().label.clone();
    let before = label(&menu);
    let pinned = p.touch(&menu, button("pin"), 0);
    assert_ne!(label(&pinned), before);
    let restored = p.touch(&pinned, button("pin"), 0);
    assert_eq!(label(&restored), before);
    let back = p.touch(&restored, button("references"), 0);
    assert!(back.panel.is_none());
    assert_eq!(back.format, atlas.format);
    assert_eq!(
        back.citation.as_ref().unwrap().text,
        atlas.citation.as_ref().unwrap().text
    );
}

#[test]
fn removal_names_the_work_and_a_dismissed_undo_cannot_change_a_later_edit() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open_with(json!({"language":"en-US","presentation":{"word_pane":true}}));
    let hit = p.search(opening, 1, "atlas, p. 9");
    let added = p.touch(&hit, button("add"), 2);
    let removed = p.touch(&added, json!({"touch":"backspace"}), 3);
    let receipt = removed.says.first().unwrap();
    assert!(receipt.text.contains("Island Atlas"));
    let undo = &receipt.buttons[0];
    let deadline = p.picker.runner.as_ref().unwrap().deadline().unwrap();
    for paused in [true, false] {
        p.press(
            &removed,
            json!({"touch":"pause-notice","say":receipt.id,"paused":paused}),
            3,
        );
        let after = p.picker.runner.as_ref().unwrap().deadline().unwrap();
        assert_eq!(after > deadline + Duration::from_secs(30), paused);
    }
    let restored = p.touch(&removed, button(undo), 3);
    assert_eq!(cited(&restored)[0].details.locator.as_ref().unwrap().value, "9");
    let second = p.touch(&restored, json!({"touch":"backspace"}), 3);
    let unchanged = p.touch(&removed, button(undo), 4);
    assert_ne!(second.says.first().unwrap().id, receipt.id);
    assert!(unchanged.citation.is_none());
}

#[test]
fn removing_one_filter_keeps_the_other_and_never_changes_later_typing() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let filtered = p.search(opening, 1, r#"author:"Ann Vale" atlas type:book "#);
    assert_eq!(filtered.filters.len(), 2);
    let remove = button(&filtered.filters[0].button);
    let lifted = p.touch(&filtered, remove.clone(), 0);
    assert_eq!(lifted.field.set.as_ref().unwrap().text, "atlas type:book ");
    assert_eq!(lifted.filters.len(), 1);
    p.type_in(opening, 2, "tide");
    let tide = p.touch(&filtered, remove, 0);
    // A set stays in later scenes. Only a new id could overwrite the new typing.
    assert_eq!(tide.field.set, lifted.field.set);
    assert_eq!(tide.field.typed, 2);
    assert_eq!(cited(&tide)[0].label, "Tide Tables");
}

#[test]
fn choosing_another_bib_requires_review_of_that_file() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let path = rig.file("other.bib", "@book{x,title={Existing work}}");
    let opening = p.open(false);
    p.type_in(
        opening,
        1,
        "@book{newbook,title={Northern Caves},author={Vale, Jo},year={2017}}",
    );
    let entry = p.scene();
    let first = p.touch(&entry, button("save-entry"), 1);
    let (_, task) = p.task(&first, button("choose-bib"), 1);
    assert!(matches!(task.task, PickerTask::ChooseFile { .. }));
    p.done(&task, json!({"outcome":"chosen","path":path}));
    let other = p.scene();
    assert!(json!(other.panel).to_string().contains("other.bib"));
    p.touch(&first, button("confirm-save"), 1);
    assert!(!std::fs::read_to_string(path).unwrap().contains("Northern Caves"));
}

#[test]
fn remembered_search_is_selected_and_never_replaces_new_typing() {
    let rig = Switching::new();
    rig.file(
        "settings.json",
        r#"{"remember_search":true,"commands_in_search":false}"#,
    );
    let mut p = books(&rig);
    let opening = p.open(false);
    p.type_in(opening, 1, "settings");
    assert!(!p.scene().footer.iter().any(|id| id == "cmd-Settings"));
    p.type_in(opening, 2, "atlas");
    p.type_in(opening, 1, "tide");
    assert!(p.scene().citation.as_ref().unwrap().add_page.is_none());
    let again = p.open(false);
    let scene = p.scene();
    let recalled = scene.field.set.as_ref().unwrap();
    assert!(recalled.selected && recalled.text == "atlas" && recalled.after == 0);
    p.type_in(again, 1, "tide");
    p.press(&scene, button("cite"), 1);
    assert_eq!(cited(&p.scene())[0].label, "Tide Tables");
}

#[test]
fn over_zotero_return_opens_the_paper_only_when_chosen() {
    let app = match crate::SYSTEM {
        ibis_core::destination::System::Macos => "org.zotero.zotero",
        ibis_core::destination::System::Windows => "zotero.exe",
        _ => "zotero",
    };
    let returns = |scene: &PickerScene, id: &str| {
        let button = scene.buttons.iter().find(|b| b.id == id).unwrap();
        button.keys.iter().any(|k| k.key == "Return" && k.modifiers.is_empty())
    };
    for (on, app, more, opens) in [
        (true, app, "url={https://example.org/atlas}", true),
        (true, app, "file={atlas.pdf}", true),
        (false, app, "url={https://example.org/atlas}", false),
        (true, "org.example.editor", "url={https://example.org/atlas}", false),
        // Nothing to open, so Return cites.
        (true, app, "", false),
        (true, app, "file={gone.pdf}", false),
    ] {
        let rig = Switching::new();
        rig.file("settings.json", &json!({"return_opens_in_zotero": on}).to_string());
        rig.file("atlas.pdf", "%PDF-1.4\n");
        let mut p = rig.picker();
        let atlas = format!("@book{{atlas,title={{Island Atlas}},author={{Vale, Ann}},year={{2021}},{more}}}");
        p.choose(&rig.file("atlas.bib", &atlas));
        let opening = p.open_with(json!({"language":"en-US","app":app}));
        let found = p.search(opening, 1, "atlas");
        let main = if opens { "cmd-OpenReference" } else { "cite" };
        assert_eq!(found.main.as_deref(), Some(main));
        assert!(returns(&found, main) && returns(&found, "cite") != opens);
        // Citing stays one key away, and what is gathered is always cited.
        let added = p.touch(&found, button("add"), 0);
        assert_eq!(added.main.as_deref(), Some("cite"));
        assert!(returns(&added, "cite"));
    }
}

#[test]
fn settings_choose_what_a_row_of_the_open_picker_says() {
    let rig = Switching::new();
    let mut p = rig.picker();
    let atlas = "@article{atlas,title={Island Atlas},author={Vale, Ann},year={2021},journal={Invented Tides},doi={10.5555/atlas}}";
    p.choose(&rig.file("atlas.bib", atlas));
    let line = |p: &mut Switcher, words: &str| {
        let scene = p.start(words);
        let row = &scene.sections[0].rows[0];
        (row.bylines.first().cloned().unwrap_or_default(), row.date_text.clone())
    };
    assert_eq!(
        line(&mut p, "atlas"),
        ("Ann Vale · Invented Tides".into(), Some("2021".into()))
    );
    rig.set(json!({"row_authors": false, "row_year": false, "row_venue": false, "row_citekey": true, "row_doi": true}));
    assert_eq!(line(&mut p, "island"), ("atlas · 10.5555/atlas".into(), None));
}

#[test]
fn a_library_left_out_of_search_is_said_instead_of_searching_on() {
    let rig = Switching::new();
    let mut p = books(&rig);
    rig.set(json!({"search_library": false}));
    let scene = p.start("atlas");
    assert!(!scene.searching);
    assert!(scene.empty.as_ref().is_some_and(|empty| !empty.buttons.is_empty()));
}

#[test]
fn a_paper_named_like_a_command_keeps_return_and_commands_match_synonyms() {
    let rig = Switching::new();
    let mut p = rig.picker();
    p.choose(&rig.file(
        "actions.bib",
        "@book{settings,title={Settings},author={Vale, Tim},year={2021}}",
    ));
    let results = p.start("settings");
    assert_eq!(results.main.as_deref(), Some("cite"));
    assert!(results.footer.iter().any(|id| id == "cmd-Settings"));
    let menu = p.touch(&results, button("cmd-Actions"), 0);
    assert!(menu.buttons.iter().any(|button| button.id == "cmd-Page"));
    assert!(!menu.buttons.iter().any(|button| button.id == "cmd-CitationDetails"));
    p.press(&menu, json!({"touch":"filter","text":"preferences"}), 0);
    assert_eq!(p.scene().main.as_deref(), Some("cmd-Settings"));
}

#[test]
fn return_does_not_accept_an_online_question_or_a_later_query() {
    let rig = Switching::new();
    let file = rig.file(
        "books.bib",
        "@book{tide,title={Tide Tables},author={Vale, Tim},year={2023}}",
    );
    std::fs::write(
        &rig.settings,
        json!({"library":{"bibtex":file},"online_actions":false}).to_string(),
    )
    .unwrap();
    let mut p = rig.picker();
    let opening = p.open(false);
    let miss = p.search(opening, 1, "10.1234/imaginary");
    assert!(miss.buttons.iter().any(|b| b.id == "lookup" && b.keys.is_empty()));
    let question = p.touch(&miss, button("lookup"), 0);
    assert!(matches!(
        question.panel,
        Some(ibis_core::contract::picking::PickerPanel::Ask { .. })
    ));
    assert!(question.main.is_none());
    assert!(
        question
            .buttons
            .iter()
            .all(|b| b.keys.iter().all(|k| k.key != "Return"))
    );
    p.touch(&question, button("cite"), 0);
    p.type_in(opening, 2, "tide");
    let now = p.touch(&question, button("enable-online"), 0);
    assert_eq!(now.main.as_deref(), Some("cite"));
    assert!(
        !crate::settings::load(&rig.settings)
            .cites()
            .unwrap()
            .portable
            .online_actions()
    );
}

#[test]
fn a_proposal_needs_its_own_press_and_a_stale_save_panel_cannot_export() {
    use ibis_core::contract::picker::PickerOutputKind;
    let rig = Switching::new();
    let mut p = books(&rig);
    p.open(false);
    let _ = p.scene();
    let item = p
        .picker
        .engine
        .snapshot()
        .unwrap()
        .unique_key_owner("atlas")
        .unwrap()
        .clone();
    crate::picker::assistant::propose(
        &p.picker.engine,
        &rig.settings,
        "codex",
        PickerOutputKind::Export,
        vec![item],
    )
    .unwrap();
    let opening = p.open(false);
    let shown = p.scene();
    assert!(
        shown
            .buttons
            .iter()
            .any(|b| b.id == "assistant-review" && b.keys.is_empty())
    );
    assert!(shown.main.is_none());
    let again = p.touch(&shown, button("cite"), 0);
    let (_, task) = p.task(&again, button("assistant-review"), 0);
    assert!(matches!(&task.task, PickerTask::SaveFile { replace: false, .. }));
    p.type_in(opening, 1, "atlas");
    p.type_in(opening, 2, "");
    let path = rig.home.path().join("not-approved.zip");
    p.done(&task, json!({"outcome":"chosen","path":path}));
    let _ = p.scene();
    assert!(!path.exists());
    assert!(crate::picker::assistant::next(&p.picker.engine, &rig.settings).is_some());
}

#[test]
fn a_failed_project_append_names_the_work_and_retries_only_once() {
    let rig = Switching::new();
    let (mut p, project, shown) = project_preview(&rig, "@book{atlas,title={Island Atlas},year={2020}}");
    let (_, task) = p.task(&shown, button("cite"), 1);
    std::fs::remove_file(&project).unwrap();
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::Copied{reason:None}}),
    );
    let until = Instant::now() + Duration::from_secs(10);
    let problem = loop {
        if let Some(scene) = p.picker.drain_changes().into_iter().find_map(|event| match event {
            Event::Scene { scene }
                if scene
                    .says
                    .iter()
                    .any(|s| s.text.contains("Island Atlas") && s.text.contains("project.bib")) =>
            {
                Some(scene)
            }
            _ => None,
        }) {
            break scene;
        }
        assert!(Instant::now() < until, "no project warning");
        std::thread::sleep(Duration::from_millis(5));
    };
    std::fs::write(&project, "% Back\n").unwrap();
    p.press(&problem, button("project-0"), 1);
    let until = Instant::now() + Duration::from_secs(10);
    // ReplaceFileW can briefly leave the name absent while the worker swaps the file.
    while !std::fs::read_to_string(&project).is_ok_and(|text| text.contains("@book{atlas,")) {
        assert!(Instant::now() < until, "no retry");
        std::thread::sleep(Duration::from_millis(5));
    }
    p.touch(&problem, button("project-0"), 1);
    assert_eq!(
        std::fs::read_to_string(&project)
            .unwrap()
            .matches("@book{atlas,")
            .count(),
        1
    );
}

#[test]
fn saving_and_sending_a_lookup_requires_the_explicit_combined_button() {
    let rig = Switching::new();
    let mut p = books(&rig);
    p.start("a distant moon");
    let r = p.picker.runner.as_mut().unwrap();
    r.session
        .offer_lookup(Arc::new(json!({"id":"moon","type":"book","title":"A distant moon",
        "author":[{"family":"Shore","given":"June"}],"issued":{"date-parts":[[2021]]}})));
    r.draw();
    let hits = p.scene();
    let review = p.touch(&hits, button("review-0"), 1);
    assert!(review.main.is_none());
    assert!(review.buttons.iter().any(|b| b.id == "save-cite" && b.keys.is_empty()));
    p.press(&review, button("save-cite"), 2);
    let (saved, tasks) = p.settle();
    assert!(
        std::fs::read_to_string(rig.home.path().join("atlas.bib"))
            .unwrap()
            .contains("A distant moon")
    );
    assert_eq!(tasks.len(), 1, "{}", json!(saved.says));
    let delivery = handover(&tasks[0]);
    assert!(delivery.text.contains("Shore"), "{}", delivery.text);
    assert_eq!(tasks[0].clipboard_guard, Some(2));
}

#[test]
fn one_row_copies_only_the_displayed_work_under_the_original_clipboard_guard() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let tide = p.search(opening, 1, "tide");
    let copy = row("copy-bibtex", 0);
    p.type_in(opening, 2, "atlas");
    let atlas = p.touch(&tide, copy.clone(), 7);
    let (_, task) = p.task(&atlas, copy, 8);
    assert_eq!(task.clipboard_guard, Some(8));
    assert!(
        matches!(&task.task, PickerTask::Copy {text,..} if text.contains("Island Atlas") && !text.contains("Tide Tables"))
    );
}

#[test]
fn a_failed_capture_only_reads_the_screenshot_on_a_second_press() {
    let rig = Switching::new();
    let mut p = books(&rig);
    p.open(false);
    let shown = p.scene();
    let (_, capture) = p.task(&shown, button("cmd-SearchFromScreen"), 4);
    p.done(&capture, json!({"outcome":"failed"}));
    let offered = p.scene();
    let (_, copied) = p.task(&offered, button("picker-use-copied-screenshot"), 7);
    assert_eq!(copied.clipboard_guard, Some(7));
    assert!(matches!(
        copied.task,
        PickerTask::Capture {
            source: ibis_core::contract::picking::PickerCapture::Screenshot,
        }
    ));
}

#[test]
fn screen_capture_never_replaces_typing() {
    for (before, during, words, expected) in [
        (
            false,
            false,
            "Atlas\n[DOI:10.5555/Tides.2031)]",
            Some("10.5555/tides.2031"),
        ),
        (
            false,
            false,
            "Biol-\nogy of the Northern Marsh",
            Some("Biology of the Northern Marsh"),
        ),
        (true, false, "Island Atlas", None),
        (false, true, "Island Atlas", None),
        (false, false, "  ", None),
    ] {
        let rig = Switching::new();
        let mut p = books(&rig);
        let opening = p.open(false);
        if before {
            p.type_in(opening, 1, "tide, p. 8");
        }
        let shown = p.scene();
        let (reading, task) = p.task(&shown, button("cmd-SearchFromScreen"), 4);
        assert!(reading.says.iter().any(|s| s.text == "Reading…"));
        assert!(matches!(
            task.task,
            PickerTask::Capture {
                source: ibis_core::contract::picking::PickerCapture::Screen,
            }
        ));
        if during {
            p.type_in(opening, 1, "tide, p. 8");
        }
        p.done(&task, json!({"outcome":"text","text":words}));
        let after = p.scene();
        assert_eq!(after.field.set.as_ref().map(|s| s.text.as_str()), expected);
        if before || during {
            assert_eq!(cited(&after)[0].label, "Tide Tables");
            assert_eq!(
                after.clue.as_ref().map(|c| c.detail.as_str()),
                before.then_some("Island Atlas")
            );
        } else if words.trim().is_empty() {
            assert!(after.says.iter().any(|s| s.text.contains("No text")));
        }
    }
}

#[test]
fn a_notice_answer_only_applies_to_its_visible_report_and_its_opening() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let show = |p: &mut Switcher<'_>, written| {
        p.open_with(json!({"language":"en-US","presentation":{"crash_report":written,"update_ready":"1.2.3"}}));
        p.scene()
    };
    let first = show(&mut p, 12);
    let old = button(&first.says[0].buttons[0]);
    let next = show(&mut p, 13);
    p.press(&next, old, 11);
    let (_, task) = p.task(&next, button(&next.says[0].buttons[0]), 12);
    assert_eq!(task.clipboard_guard, Some(12));
    assert!(matches!(task.task, PickerTask::CopyCrashReport { written: 13 }));
    let after = show(&mut p, 13);
    assert!(after.says[0].text.contains("1.2.3"));
}

#[test]
fn login_needs_three_deliveries_and_only_a_visible_milestone_counts() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let owner = p.picker.owner();
    let show = |p: &mut Switcher<'_>| {
        p.open_with(json!({"language":"en-US","presentation":{"offer_login":true}}));
        p.scene()
    };
    owner
        .change(|s| {
            let d = s.device.delights.get_or_insert_default();
            d.paste_count = 2;
            d.citation_milestone = Some(1);
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let first = show(&mut p);
    assert_eq!(first.says[0].text, "First citation");
    owner
        .change(|s| {
            s.device.delights.get_or_insert_default().paste_count = 3;
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    let login = show(&mut p);
    assert_eq!(login.says[0].text, "Open Ibis at login?");
    p.touch(&login, button(login.says[0].close.as_deref().unwrap()), 1);
    let next = show(&mut p);
    assert_eq!(next.says[0].text, "First citation");
    p.press(&next, json!({"touch":"shown","say":next.says[0].id}), 1);
    assert!(
        owner
            .view()
            .settings
            .device
            .delights
            .as_ref()
            .unwrap()
            .citation_milestone
            .is_none()
    );
}

#[test]
fn a_moved_library_offers_locate_and_replace_and_keeps_typing() {
    let rig = Switching::new();
    let mut p = books(&rig);
    std::fs::rename(rig.home.path().join("atlas.bib"), rig.home.path().join("moved.bib")).unwrap();
    let missing = p.start("Island");
    let offer = missing
        .says
        .iter()
        .find(|s| s.text.contains("atlas"))
        .unwrap_or_else(|| panic!("{}", json!(missing)));
    assert_eq!(offer.buttons.len(), 2);
    let (scene, task) = p.task(&missing, button(&offer.buttons[0]), 1);

    assert!(matches!(task.task, PickerTask::LocateLibrary {}));
    assert_eq!(scene.field.typed, 1);
    assert!(scene.field.set.is_none());

    // The pane may reload the selected source but never launch a chooser.
    p.open_with(json!({"language":"en-US","presentation":{"word_pane":true}}));
    let pane = p.scene();
    let notice = pane.says.iter().find(|say| say.text.contains("atlas")).unwrap();
    assert!(notice.id < (1 << 53));
    assert_eq!(notice.buttons, ["cmd-Reload"]);
    assert!(
        pane.buttons
            .iter()
            .any(|b| b.id == "cmd-Reload" && b.symbol.as_deref() == Some("refresh"))
    );
    let (_, task) = p.task(&pane, button(&notice.buttons[0]), 0);
    assert!(matches!(task.task, PickerTask::Reload {}));
}

#[test]
fn a_manager_observation_requests_the_zotero_selection_only_before_typing() {
    use crate::picker::citing::known::Fact;
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    let scene = p.scene();
    // Exercise the live manager path with an offline library and no Zotero server.
    p.picker.runner.as_mut().unwrap().session.zotero = true;
    let manager = json!({"touch":"manager","zotero":"available","previous":false});
    p.press(&scene, manager.clone(), 0);
    assert!(matches!(
        p.picker.runner.as_ref().unwrap().session.fact,
        Some(Fact::Zotero(_))
    ));
    p.type_in(opening, 1, "atlas");
    p.press(&scene, manager, 0);
    assert!(!matches!(
        p.picker.runner.as_ref().unwrap().session.fact,
        Some(Fact::Zotero(_))
    ));
    assert_eq!(p.scene().field.typed, 1);
}

#[test]
fn locating_a_file_is_offered_only_while_the_last_check_says_it_is_missing() {
    let rig = Switching::new();
    let mut p = books(&rig);
    let opening = p.open(false);
    p.scene();
    let gone = EngineError::because(ErrorCode::NotFound, ErrorReason::MissingFile);
    for (number, found) in [(1, Found::Failed(gone)), (2, Found::Healthy)] {
        p.picker.stop_check();
        *p.picker.found.lock().unwrap() = Some((SystemTime::now(), found));
        let scene = p.search(opening, number, "atlas");
        assert_eq!(
            scene
                .buttons
                .iter()
                .any(|b| b.id == "cmd-LocateLibrary" && b.off.is_none()),
            number == 1
        );
        assert_eq!(
            scene
                .buttons
                .iter()
                .any(|b| b.id == "cmd-OpenSource" && b.off.is_none()),
            number == 2
        );
        assert_eq!(scene.main.is_some(), number == 2);
    }
}

/// Text typed into the code instead of the catalogue can never be translated.
/// In `en-XA` everything the catalogue says is accented, so such text stands out.
#[test]
fn the_picker_shows_no_text_that_skipped_the_catalogue() {
    crate::catalogue::accent();
    let rig = Switching::new();
    let mut p = books(&rig);
    let mut shown = Vec::new();
    let opening = p.open(false);
    for (number, text) in [
        "",
        "tide",
        "colour:tide",
        "author:",
        "sort:sideways",
        "\"tide",
        "nothing here",
        // The marker itself, as it is copied.
        "[cite: author:]",
        "10.1234/tide",
        ">",
    ]
    .into_iter()
    .enumerate()
    {
        shown.push(json!(&*p.search(opening, number as u64 + 1, text)));
    }
    let tide = p.search(opening, 20, "tide");
    for menu in ["cmd-Peek", "cmd-Actions"] {
        if tide.buttons.iter().any(|button| button.id == menu) {
            shown.push(json!(&*p.touch(&tide, button(menu), 1)));
        }
    }
    let tide = p.search(opening, 21, "tide");
    let added = p.touch(&tide, button("add"), 1);
    shown.push(json!(&*p.touch(&added, reference_button("details", 0), 1)));
    shown.push(json!(&*added));
    let own = [
        "Island Atlas",
        "Tide Tables",
        "Ann Vale",
        "Tim Vale",
        "Vale, Ann",
        "Vale, Tim",
        "nothing here",
        // The marker itself, as it is copied.
        "[cite: author:]",
    ];
    let skipped = crate::catalogue::unspoken(&json!(shown), &own);
    assert!(skipped.is_empty(), "not in the catalogue: {skipped:#?}");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn word_bibliography_closes_only_on_its_own_confirmed_receipt() {
    for confirmed in [true, false] {
        let rig = Switching::new();
        let mut p = editing(&rig);
        let word = if cfg!(windows) {
            "winword.exe"
        } else {
            "com.microsoft.Word"
        };
        p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
            "document":{"kind":"word","style":"apa"}}}));
        let scene = p.scene();
        let commands = p.touch(&scene, button("cmd-Actions"), 0);
        let (_, task) = p.task(&commands, button("cmd-WordBibliography"), 0);
        assert!(matches!(&task.task, PickerTask::Word { format: Some(f), .. } if f == "apa"));
        p.done(&task, json!({"outcome":if confirmed {"done"} else {"failed"}}));
        let (scene, tasks) = p.settle();
        if confirmed {
            assert_eq!(tasks.len(), 1);
            assert!(matches!(tasks[0].task, PickerTask::Close {}));
        } else {
            assert!(tasks.is_empty());
            assert!(
                scene
                    .says
                    .iter()
                    .any(|s| s.text.contains("Check the document") && s.outside.is_some())
            );
        }
        assert!(!json!(scene.says).to_string().contains("Nothing was written"));
    }
}

#[test]
fn words_read_late_from_the_app_leave_the_commands_open() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    p.open_with(json!({"language":"en-US","presentation":{"paste_ready":true}}));
    let scene = p.scene();
    let commands = p.touch(&scene, button("cmd-Actions"), 0);
    assert!(commands.panel.is_some());
    let read = p.touch(&scene, json!({"touch":"browser","url":"https://example.org/paper"}), 0);
    assert!(read.panel.is_some());
    let read = p.touch(&scene, json!({"touch":"selected","text":"atlas"}), 0);
    assert!(read.panel.is_some());
    let back = p.touch(&read, button("cmd-Actions"), 0);
    assert!(back.panel.is_none());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_document_command_that_refused_comes_back_with_its_reason() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(windows) {
        "winword.exe"
    } else {
        "com.microsoft.Word"
    };
    p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
        "document":{"kind":"word","style":"apa"}}}));
    let scene = p.scene();
    let commands = p.touch(&scene, button("cmd-Actions"), 0);
    let (_, task) = p.task(&commands, button("cmd-WordRefresh"), 0);
    let reason = crate::catalogue::say(None, "word-pane-refusal-zotero-confirmation", &[]);
    p.done(&task, json!({"outcome":"text","text":reason}));
    let (scene, tasks) = p.settle();
    assert!(matches!(&tasks[..], [news] if matches!(news.task, PickerTask::Back {})));
    assert!(scene.says.iter().any(|s| s.text == reason));
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn word_unconfirmed_receipt_never_claims_nothing_was_written() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(windows) {
        "winword.exe"
    } else {
        "com.microsoft.Word"
    };
    let opening = p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
        "document":{"kind":"word","style":"apa"}}}));
    let scene = p.search(opening, 1, "atlas");
    let (_, task) = p.task(&scene, button("cite"), 7);
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::Stopped{},
        "word":{"outcome":"unconfirmed"}}),
    );
    let scene = p.scene();
    assert!(scene.says.iter().any(|s| s.text.contains("Check the document")));
    assert!(!json!(scene.says).to_string().contains("Nothing was written"));
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn word_commands_offer_the_documents_undo_only_when_the_draft_has_none() {
    use crate::word::{Document, Paper};
    use ibis_core::contract::picker::PickerActionId;
    let rig = Switching::new();
    let mut p = editing(&rig);
    let mut paper = Paper::for_picker("Charts.docx");
    let word = if cfg!(windows) {
        "winword.exe"
    } else {
        "com.microsoft.Word"
    };
    let open = |p: &mut Switcher<'_>, paper: &mut Paper| {
        let page = paper.read().unwrap();
        let undo = page.undo_offer(&paper.settings().unwrap());
        p.open_with(json!({"language":"en-US","app":word,"presentation":{"paste_ready":true,
            "document":{"kind":"word","style":"apa","undo":undo}}}))
    };
    let opening = open(&mut p, &mut paper);
    let atlas = p.search(opening, 1, "atlas");
    assert!(atlas.buttons.iter().any(|b| b.id == "undo" && b.off.is_some()));
    let (_, task) = p.task(&atlas, button("cite"), 1);
    paper.insert_from_picker(handover(&task).word.as_ref().unwrap());
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::WordInserted{},
        "word":{"outcome":"written","edited":0}}),
    );
    p.scene();
    let expected = paper.read().unwrap().undo_offer(&paper.settings().unwrap()).unwrap();
    let opening = open(&mut p, &mut paper);
    let atlas = p.search(opening, 1, "atlas");
    let added = p.touch(&atlas, button("add"), 0);
    assert!(added.buttons.iter().any(|b| b.id == "undo" && b.label == "Undo"));
    let local = p.touch(&added, button("undo"), 0);
    let commands = p.touch(&local, button("cmd-Actions"), 0);
    assert!(
        commands
            .buttons
            .iter()
            .any(|b| b.id == "undo" && b.label == "Undo Last Ibis Change")
    );
    let (_, task) = p.task(&commands, button("undo"), 0);
    assert!(matches!(&task.task, PickerTask::Word {
        command: PickerActionId::Undo, change: Some(id), format: None,
    } if *id == expected));
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn words_undo_comes_before_the_steps_of_a_citation_emptied_in_an_earlier_opening() {
    let rig = Switching::new();
    let mut p = editing(&rig);
    let word = if cfg!(windows) {
        "winword.exe"
    } else {
        "com.microsoft.Word"
    };
    let undo = json!("ab".repeat(32));
    let open = |p: &mut Switcher<'_>| {
        p.open_with(
            json!({"language":"en-US","app":word,"resume":true,"summoned":true,"presentation":{"paste_ready":true,
            "document":{"kind":"word","style":"apa","undo":undo}}}),
        )
    };
    let opening = open(&mut p);
    let atlas = p.search(opening, 1, "atlas");
    let added = p.touch(&atlas, button("add"), 0);
    let emptied = p.touch(&added, json!({"touch":"backspace"}), 0);
    // In the same opening, Undo still brings the reference back.
    let back = p.touch(&emptied, button("undo"), 0);
    assert_eq!(back.citation.as_ref().unwrap().references.len(), 1);
    p.touch(&back, json!({"touch":"backspace"}), 0);
    let opening = open(&mut p);
    let atlas = p.search(opening, 1, "atlas");
    let commands = p.touch(&atlas, button("cmd-Actions"), 0);
    let (_, task) = p.task(&commands, button("undo"), 0);
    assert!(matches!(&task.task, PickerTask::Word { change: Some(id), .. } if json!(id) == undo));
}

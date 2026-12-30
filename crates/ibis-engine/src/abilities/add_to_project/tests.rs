use super::ABILITY;
use crate::abilities::changes::{Asked, AskedStatus, asked_by, confirmations, to_review, undo};
use crate::request::{AbilityRequest, ItemSelector};
use crate::write::source;
use crate::{Cancellation, Engine};
use ibis_core::contract::ability::{AbilityAnswer, ShownChange};
use ibis_core::contract::system_actions::AiAdditionDecision;
use ibis_core::contract::{EngineError, Fingerprint, Language};
use serde_json::json;
use std::path::PathBuf;

const PROJECT: &str = "% Invented thesis\r\n@book(harbor,\r\n\ttitle={Invented Harbor}\r\n)\r\n";
const LIBRARY: &str =
    "@article{lantern, title={Invented Lantern}, author={Vale, Ada}, year={2026}, doi={10.5555/lantern}}
@book{bridge, title={Imagined Bridge}, author={Fen, Mira}, year={2019}}
";

/// Without the marks that keep a name's writing direction to itself.
fn plain(text: &str) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

struct Desk {
    _dir: tempfile::TempDir,
    project: PathBuf,
    settings: PathBuf,
    engine: Engine,
}

impl Desk {
    fn new() -> Self {
        let dir = crate::test_support::scratch().unwrap();
        let root = ibis_sources::real_path(dir.path()).unwrap();
        let (project, library, settings) = (
            root.join("thesis.bib"),
            root.join("library.bib"),
            root.join("settings.json"),
        );
        std::fs::write(&project, PROJECT).unwrap();
        std::fs::write(&library, LIBRARY).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(settings.clone());
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let desk = Self {
            _dir: dir,
            project,
            settings,
            engine,
        };
        desk.save(true, false);
        desk
    }

    fn save(&self, appends: bool, denied: bool) {
        let saved = json!({
            "schema_version":2, "online_actions":false,
            "writings":[{"name":"Thesis","format":"pandoc","bibliography":self.project,"append_to_bibliography":appends}],
            "ai_grants":{"cursor":{"adding_denied":denied}}
        });
        std::fs::write(&self.settings, saved.to_string()).unwrap();
    }

    fn request(&self, keys: &[&str], yes: Option<Fingerprint>) -> AbilityRequest {
        AbilityRequest {
            project: Some("Thesis".into()),
            items: keys.iter().map(|key| ItemSelector::Key((*key).to_owned())).collect(),
            yes,
            ..AbilityRequest::of(ABILITY.id)
        }
    }

    fn run(&self, keys: &[&str], yes: Option<Fingerprint>) -> Result<ShownChange, EngineError> {
        let request = self.request(keys, yes);
        let answer = self
            .engine
            .ability(&request, Language::English, &Cancellation::default());
        match answer?.value {
            AbilityAnswer::Change(change) => Ok(change),
            other => panic!("{other:?}"),
        }
    }

    fn ask(&self, keys: &[&str]) -> Result<Asked, EngineError> {
        let request = self.request(keys, None);
        let app = source(Some("cursor"), "Invented name");
        self.engine
            .ability_for_app(&ABILITY, &request, app, &Cancellation::default())
    }

    fn decide(&self, decision: AiAdditionDecision) -> Result<(), crate::write::WriteError> {
        self.engine
            .review_ai_addition(&self.settings, decision, &Cancellation::default())
    }

    fn undo(&self, id: &Fingerprint) -> String {
        let claims = undo(&self.engine, &self.settings, id.as_str(), &Cancellation::default())
            .unwrap()
            .unwrap();
        plain(&crate::catalogue::left(Some(Language::English), &[], &claims).unwrap())
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.project).unwrap()
    }

    fn write(&self, text: &str) {
        std::fs::write(&self.project, text).unwrap();
    }
}

fn id(asked: &Asked) -> String {
    asked.addition.as_ref().unwrap().as_str().to_owned()
}

#[test]
fn a_person_sees_the_whole_change_says_yes_and_takes_it_back() {
    let desk = Desk::new();
    let shown = desk.run(&["lantern", "bridge"], None).unwrap();
    assert_eq!(desk.text(), PROJECT);
    assert_eq!(plain(&shown.title), "Add to Thesis");
    let [document] = &shown.documents[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(document.name, "thesis.bib");
    let spots: Vec<_> = document.edits.iter().map(|edit| edit.spot.as_str()).collect();
    assert_eq!(spots, ["lantern", "bridge"]);

    let made = desk.run(&["lantern", "bridge"], shown.yes.clone()).unwrap();
    let text = desk.text();
    assert!(text.starts_with(PROJECT), "{text}");
    for edit in &document.edits {
        assert!(
            edit.before.is_none() && text.contains(edit.after.as_deref().unwrap()),
            "{text}"
        );
    }
    assert!(!text.contains("Added by AI"));

    // Asked again, there is nothing to do, and the old yes does nothing.
    let again = desk.run(&["lantern", "bridge"], None).unwrap();
    assert!(again.yes.is_none() && again.documents.is_empty() && again.notices.len() == 2);
    assert!(desk.run(&["lantern", "bridge"], shown.yes).is_err());
    assert_eq!(desk.text(), text);

    assert_eq!(
        desk.undo(&made.made.unwrap()),
        "Took back lantern, bridge. No text in the file’s folder needs them."
    );
    assert_eq!(desk.text(), PROJECT);
}

#[test]
fn a_yes_covers_what_was_shown_and_nothing_else() {
    let desk = Desk::new();
    let shown = desk.run(&["lantern"], None).unwrap();
    assert!(desk.run(&["bridge"], shown.yes.clone()).is_err());
    assert_eq!(desk.text(), PROJECT);

    // A co-author saves elsewhere in the file: the yes still says the same.
    let elsewhere = format!("{PROJECT}% A co-author's note\r\n");
    desk.write(&elsewhere);
    let made = desk.run(&["lantern"], shown.yes).unwrap();
    assert!(desk.text().starts_with(&elsewhere));
    desk.undo(&made.made.unwrap());
    assert_eq!(desk.text(), elsewhere);

    // They take the key for another work: nothing is written.
    let shown = desk.run(&["lantern"], None).unwrap();
    let taken =
        format!("{PROJECT}@book{{lantern, title={{Someone Else's Lamp}}, author={{Other, Ana}}, year={{1990}}}}\r\n");
    desk.write(&taken);
    assert!(desk.run(&["lantern"], shown.yes).is_err());
    assert_eq!(desk.text(), taken);
}

#[test]
fn a_co_authors_key_for_the_same_work_wins() {
    let desk = Desk::new();
    let theirs = "@article{vale26, title={Invented Lantern}, doi={10.5555/LANTERN}}\n";
    desk.write(theirs);
    let shown = desk.run(&["lantern"], None).unwrap();
    assert_eq!(plain(&shown.notices.join("\n")), "vale26 is already in Thesis.");
    assert!(shown.yes.is_none());
    assert_eq!(desk.text(), theirs);
}

#[test]
fn undo_leaves_what_a_co_author_changed_or_uses() {
    let desk = Desk::new();
    let yes = desk.run(&["lantern", "bridge"], None).unwrap().yes;
    let made = desk.run(&["lantern", "bridge"], yes).unwrap().made.unwrap();
    desk.write(&desk.text().replace("Imagined Bridge", "Imagined Bridges"));
    assert_eq!(
        desk.undo(&made),
        "Took back lantern. No text in the file’s folder needs it. bridge stays, because it was changed since."
    );
    let text = desk.text();
    assert!(
        text.contains("Imagined Bridges") && !text.contains("Invented Lantern"),
        "{text}"
    );
}

#[test]
fn an_app_only_asks_and_a_person_answers() {
    let desk = Desk::new();
    let asked = desk.ask(&["lantern"]).unwrap();
    assert_eq!(asked.status, AskedStatus::Pending);
    assert_eq!(desk.text(), PROJECT);
    // Asked twice, it is one question.
    assert_eq!(desk.ask(&["lantern"]).unwrap().addition, asked.addition);
    let [question] = &confirmations(&desk.settings, Language::English)[..] else {
        panic!()
    };
    for said in ["Add to Thesis", "thesis.bib", "+ ", "Invented Lantern", "Added by AI"] {
        assert!(plain(&question.explanation).contains(said), "{}", question.explanation);
    }

    desk.decide(AiAdditionDecision::Add { id: id(&asked) }).unwrap();
    assert!(desk.text().contains("Invented Lantern") && desk.text().contains("Added by AI"));
    assert!(confirmations(&desk.settings, Language::English).is_empty());
    assert_eq!(asked_by(&desk.settings, "cursor")[0].status, AskedStatus::Applied);
    assert!(asked_by(&desk.settings, "codex").is_empty());
    assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
    assert_eq!(to_review(&desk.settings).len(), 1);

    desk.decide(AiAdditionDecision::Remove { id: id(&asked) }).unwrap();
    assert_eq!(desk.text(), PROJECT);
    assert_eq!(asked_by(&desk.settings, "cursor")[0].status, AskedStatus::Undone);
    assert!(to_review(&desk.settings).is_empty());

    let asked = desk.ask(&["bridge"]).unwrap();
    desk.decide(AiAdditionDecision::DontAdd { id: id(&asked) }).unwrap();
    assert_eq!(desk.text(), PROJECT);
    assert_eq!(asked_by(&desk.settings, "cursor")[0].status, AskedStatus::Rejected);
    assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
}

#[test]
fn a_question_names_what_it_leaves_out_and_offers_no_yes_that_would_fail() {
    let desk = Desk::new();
    let asked = desk.ask(&["lantern"]).unwrap();
    desk.decide(AiAdditionDecision::Add { id: id(&asked) }).unwrap();
    let asked = desk.ask(&["lantern", "bridge"]).unwrap();
    let left = "lantern is already in Thesis.";
    assert_eq!(plain(&asked.notices.join(" ")), left);
    let question = || confirmations(&desk.settings, Language::English).remove(0);
    assert!(plain(&question().explanation).contains(left));
    assert_eq!(question().choices.len(), 2);
    std::fs::write(
        &desk.project,
        format!("{}\n@book{{bridge,title={{Other}}}}\n", desk.text()),
    )
    .unwrap();
    let question = question();
    assert_eq!(question.choices.len(), 1, "only no is left");
    assert!(plain(&question.explanation).contains("any more"));
    assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
}

#[test]
fn an_app_loses_its_question_with_its_permission() {
    let desk = Desk::new();
    let asked = desk.ask(&["lantern"]).unwrap();
    for (appends, denied) in [(true, true), (false, false)] {
        desk.save(appends, denied);
        assert!(desk.ask(&["bridge"]).is_err());
        let [question] = &confirmations(&desk.settings, Language::English)[..] else {
            panic!()
        };
        assert_eq!(question.choices.len(), 1, "only no is left");
        assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
        assert_eq!(desk.text(), PROJECT);
    }
    // An app names a project, never a file, and never brings its own yes.
    desk.save(true, false);
    let app = || source(Some("cursor"), "");
    let mut file = desk.request(&["lantern"], None);
    file.project = Some(desk.project.display().to_string());
    let mut yes = desk.request(&["lantern"], None);
    yes.yes = desk.run(&["lantern"], None).unwrap().yes;
    for request in [file, yes] {
        let refused = desk
            .engine
            .ability_for_app(&ABILITY, &request, app(), &Cancellation::default());
        assert!(refused.is_err());
    }
    assert_eq!(desk.text(), PROJECT);
}

#[test]
fn of_two_answers_at_once_one_writes() {
    let desk = Desk::new();
    let yes = desk.run(&["lantern"], None).unwrap().yes;
    let made = std::thread::scope(|scope| {
        let runs = [(); 4].map(|()| scope.spawn(|| desk.run(&["lantern"], yes.clone()).is_ok()));
        runs.into_iter()
            .filter_map(|run| run.join().unwrap().then_some(()))
            .count()
    });
    assert_eq!(made, 1);
    assert_eq!(desk.text().matches("Invented Lantern").count(), 1);
}

#[test]
fn a_question_survives_a_stop_on_either_side_of_the_write() {
    let desk = Desk::new();
    let asked = desk.ask(&["lantern"]).unwrap();
    let place = desk
        .settings
        .with_file_name("logbook")
        .join(format!("waiting-{}.json", id(&asked)));
    let undecided = std::fs::read(&place).unwrap();
    // A co-author writes while the question waits.
    let theirs = format!("{PROJECT}% A co-author's note\r\n");
    desk.write(&theirs);
    desk.decide(AiAdditionDecision::Add { id: id(&asked) }).unwrap();
    let text = desk.text();
    let made = crate::write::Proposals::beside(&desk.settings).logbook().undoable();
    let mark = Fingerprint::of_bytes(text.as_bytes());
    assert_eq!(
        made[0].1.change.steps[0].mark, mark,
        "the step no longer knows its own write"
    );
    // Stopped after the write and before the note about it: the logbook knows.
    std::fs::write(&place, &undecided).unwrap();
    assert!(confirmations(&desk.settings, Language::English).is_empty());
    assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
    assert_eq!(desk.text(), text);
    desk.decide(AiAdditionDecision::Remove { id: id(&asked) }).unwrap();
    assert_eq!(desk.text(), theirs);
}

#[test]
fn a_logbook_of_a_newer_ibis_stops_a_yes() {
    let desk = Desk::new();
    let yes = desk.run(&["lantern"], None).unwrap().yes;
    let made = desk.run(&["lantern"], yes).unwrap().made.unwrap();
    let asked = desk.ask(&["bridge"]).unwrap();
    let before = desk.text();
    let place = desk.settings.with_file_name("logbook").join(made.as_str());
    let record = std::fs::read_to_string(&place).unwrap();
    let newer = record.replace("\"logbook\":1", "\"logbook\":2");
    assert_ne!(newer, record);
    std::fs::write(&place, newer).unwrap();
    assert!(desk.decide(AiAdditionDecision::Add { id: id(&asked) }).is_err());
    assert_eq!(desk.text(), before);
}

#[test]
fn a_new_work_never_becomes_the_missing_parent_of_a_chapter() {
    let desk = Desk::new();
    let text = "@inbook{leaf,title={Leaves},crossref={bridge}}\n";
    desk.write(text);
    assert!(desk.run(&["bridge"], None).is_err());
    assert_eq!(desk.text(), text);
}

#[test]
fn a_different_book_without_a_doi_is_a_clash() {
    let desk = Desk::new();
    desk.write("@book{bridge,title={Winter Maps},author={Vale, Ada},year={1980}}\n");
    assert!(desk.run(&["bridge"], None).is_err());
}

#[test]
fn a_matching_doi_does_not_settle_a_shared_key() {
    let desk = Desk::new();
    desk.write(
        "@article{vale26,title={Invented Lantern},doi={10.5555/lantern}}\n\
         @book{other,ids={vale26},title={Winter Maps}}\n",
    );
    assert!(desk.run(&["lantern"], None).is_err());
}

#[test]
fn a_waiting_addition_respects_a_coauthors_new_key() {
    let desk = Desk::new();
    let asked = desk.ask(&["lantern"]).unwrap();
    let theirs = format!("{PROJECT}@article{{vale26,title={{Invented Lantern}},doi={{10.5555/lantern}}}}\r\n");
    desk.write(&theirs);
    let _ = desk.decide(AiAdditionDecision::Add { id: id(&asked) });
    assert_eq!(desk.text(), theirs);
}

#[test]
fn two_keys_for_one_doi_add_one_work() {
    let desk = Desk::new();
    let other = desk.project.with_file_name("other.bib");
    std::fs::write(&other, LIBRARY.lines().next().unwrap().replace("{lantern,", "{vale26,")).unwrap();
    desk.engine.open_file(&other, &Cancellation::default()).unwrap();
    let shown = desk.run(&["lantern", "vale26"], None).unwrap();
    assert_eq!(shown.documents[0].edits.len(), 1);
}

#[test]
fn a_library_correction_while_the_cli_waits_requires_a_new_preview() {
    let desk = Desk::new();
    let yes = desk.run(&["bridge"], None).unwrap().yes.unwrap();
    let library = desk.project.with_file_name("library.bib");
    std::fs::write(library, LIBRARY.replace("Imagined Bridge", "Winter Maps")).unwrap();
    let _ = desk.run(&["bridge"], Some(yes));
    assert_eq!(desk.text(), PROJECT);
}

#[test]
fn an_offered_undo_still_works_after_two_refusals() {
    let desk = Desk::new();
    let asked = desk.ask(&["bridge"]).unwrap();
    desk.decide(AiAdditionDecision::Add { id: id(&asked) }).unwrap();
    let draft = desk.project.with_file_name("draft.md");
    std::fs::write(&draft, "See [@bridge].").unwrap();
    let remove = || desk.decide(AiAdditionDecision::Remove { id: id(&asked) });
    assert!(remove().is_err());
    assert!(remove().is_err());
    std::fs::write(draft, "").unwrap();
    assert_eq!(to_review(&desk.settings).len(), 1);
    remove().unwrap();
    assert_eq!(desk.text(), PROJECT);
}

#[test]
fn an_app_never_hears_the_key_a_project_uses() {
    let desk = Desk::new();
    desk.write("@article{vale26,title={Invented Lantern},doi={10.5555/lantern}}\n");
    let asked = desk.ask(&["lantern"]).unwrap();
    assert_eq!(asked.status, AskedStatus::Nothing);
    assert_eq!(plain(&asked.title), "Add to Thesis");
}

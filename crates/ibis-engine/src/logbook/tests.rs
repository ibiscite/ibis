//! What the shared laws of all documents leave open.
use super::*;
use crate::write::Proposals;
use std::cell::Cell;

type All = dyn Fn() -> String;
type Someone = dyn Fn(Option<&str>);

/// A document to try, with the two spots of a change in it.
struct Tried {
    _dir: tempfile::TempDir,
    files: Proposals,
    logbook: Logbook,
    step: Step,
    /// Everything it holds.
    all: Box<All>,
    /// Someone else changes the spot, or what stands apart from all spots.
    someone: Box<Someone>,
}

fn a_bib() -> Tried {
    use ibis_sources::bibtex_edit::BibFile;
    let dir = crate::test_support::scratch().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("project.bib");
    let before = "@book{old,title={Invented Harbor}}";
    std::fs::write(&path, before).unwrap();
    let entries = ["lantern", "bridge"].map(|key| (key.to_owned(), format!("@book{{{key},title={{Invented}}}}")));
    let step = bib::adding(&path, &BibFile::read(before).unwrap(), &entries).unwrap();
    let settings = dir.path().join("settings.json");
    let read = {
        let path = path.clone();
        move || std::fs::read_to_string(&path).unwrap()
    };
    let (look, place) = (read.clone(), path.clone());
    Tried {
        files: Proposals::beside(&settings),
        logbook: Logbook::beside(&settings),
        step,
        all: Box::new(read),
        someone: Box::new(move |spot| {
            let text = match spot {
                Some(key) => look().replace(&format!("{{{key},"), &format!("{{{key},note={{Mine}},")),
                None => look() + "% A note of someone else\n",
            };
            std::fs::write(&place, text).unwrap();
        }),
        _dir: dir,
    }
}

impl Tried {
    fn change(&self) -> Change {
        Change {
            proposed_by: None,
            yes: Fingerprint::of_bytes(b"shown"),
            steps: vec![self.step.clone()],
        }
    }

    fn make(&self) -> Result<Fingerprint, WriteError> {
        self.logbook
            .make(&self.files.lock().unwrap(), self.change(), &|| Ok(()))
    }

    fn undo(&self, id: &Fingerprint) -> Result<Vec<String>, WriteError> {
        self.logbook
            .undo(&self.files.lock().unwrap(), id, &Cancellation::default())
    }

    fn look(&self) -> Vec<Now> {
        self.step.document.carrier().look(&self.step).unwrap().now
    }
}

#[test]
fn undo_leaves_the_document_as_it_was_and_the_record_without_its_text() {
    let tried = a_bib();
    let before = (tried.all)();
    let id = tried.make().unwrap();
    assert_eq!(tried.look(), [Now::After; 2]);
    assert_eq!(tried.logbook.undoable().len(), 1);
    assert!(tried.undo(&id).unwrap().is_empty());
    assert_eq!((tried.all)(), before);
    assert!(tried.undo(&id).is_err());
    let kept = std::fs::read_to_string(tried.logbook.place(&id)).unwrap();
    assert!(kept.contains("taken-back") && !kept.contains("Invented"), "{kept}");
}

#[test]
fn a_spot_changed_at_the_last_moment_stops_the_whole_step() {
    let tried = a_bib();
    let files = tried.files.lock().unwrap();
    let meddled = Cell::new(false);
    let check = || {
        if !meddled.replace(true) {
            (tried.someone)(None);
        }
        Ok(())
    };
    let made = tried.logbook.make(&files, tried.change(), &check);
    assert!(made.is_err() && meddled.get());
    assert_eq!(tried.look(), [Now::Before; 2]);
    assert!((tried.all)().contains("someone else"));
    assert!(tried.logbook.undoable().is_empty() && tried.logbook.places().is_empty());
}

#[test]
fn an_ibis_that_does_not_know_the_record_changes_nothing() {
    let tried = a_bib();
    let id = tried.make().unwrap();
    let place = tried.logbook.place(&id);
    let newer = std::fs::read_to_string(&place)
        .unwrap()
        .replacen("\"logbook\":1", "\"logbook\":2", 1);
    std::fs::write(&place, &newer).unwrap();
    let before = (tried.all)();
    assert_eq!(tried.make().unwrap_err().kind(), WriteProblem::NewerIbis);
    assert_eq!((tried.all)(), before);
    assert_eq!(std::fs::read_to_string(&place).unwrap(), newer);
}

/// The words of a change without its proof can be someone else's.
#[test]
fn equal_words_alone_are_unknown_and_nobody_touches_them() {
    let tried = a_bib();
    let id = tried.logbook.begin(tried.change()).unwrap();
    let permit = tried.logbook.start(&id, 0).unwrap();
    let order = tried.step.order(&permit, &[State::Started; 2]);
    tried.step.document.carrier().carry_out(&order, &|| Ok(())).unwrap();
    (tried.someone)(None);
    let left = (tried.all)();
    let said = tried.files.interrupted(ibis_core::contract::Language::default());
    assert!(said.unwrap().contains("lantern, bridge"));
    assert_eq!(tried.logbook.record(&id).unwrap().states[0], [State::Unknown; 2]);
    assert!(tried.undo(&id).is_err());
    assert_eq!((tried.all)(), left);
}

/// Three steps: the second needs the first, the third stands by itself.
#[test]
fn a_step_that_failed_stops_only_what_needs_it() {
    let tried = a_bib();
    let mut change = tried.change();
    for name in ["needs.bib", "free.bib"] {
        let path = tried._dir.path().join(name);
        change.steps.push(Step {
            document: Document::Bib { path },
            ..tried.step.clone()
        });
    }
    change.steps[1].edits[0].needs = vec![(0, 0)];
    let id = tried.logbook.begin(change).unwrap();
    // The document has a change under way, so it takes no second one.
    assert!(tried.logbook.begin(tried.change()).is_err());
    assert!(tried.logbook.start(&id, 1).is_err());
    let permit = tried.logbook.start(&id, 0).unwrap();
    assert!(tried.logbook.start(&id, 0).is_err() && tried.logbook.start(&id, 2).is_err());
    tried.logbook.ended(&permit, State::NotDone).unwrap();
    assert!(tried.logbook.ended(&permit, State::Done).is_err());
    assert!(tried.logbook.start(&id, 1).is_err());
    let free = tried.logbook.start(&id, 2).unwrap();
    // Too late to believe: the step stays open, to be read again.
    let late = Permit { until: 0, ..free };
    tried.logbook.ended(&late, State::Done).unwrap();
    let states = tried.logbook.record(&id).unwrap().states;
    assert_eq!(
        states,
        [State::NotDone, State::NotDone, State::Started].map(|state| vec![state; 2])
    );
}

/// What an edit that stays counts on stays too.
#[test]
fn undo_keeps_what_the_rest_needs() {
    let tried = a_bib();
    let other = a_bib();
    let mut change = tried.change();
    let mut step = other.step.clone();
    step.edits[1].needs = vec![(0, 0)];
    change.steps.push(step);
    let id = tried
        .logbook
        .make(&tried.files.lock().unwrap(), change, &|| Ok(()))
        .unwrap();
    (other.someone)(Some("bridge"));
    assert_eq!(tried.undo(&id).unwrap(), ["lantern", "bridge"]);
    assert_eq!(tried.look(), [Now::After, Now::Before]);
    assert_eq!(other.look(), [Now::Before, Now::Changed]);
}

/// Each kind of change to a list: by spot where it has one, and Undo gives every
/// byte back.
#[test]
fn a_list_changes_by_entry_string_or_as_a_whole() {
    let press = "@string{press = {Shore}}";
    let keyless = "@article{, title={Reeds}}";
    let [sky, sea] = ["sky", "sea"].map(|key| format!("@book{{{key},title={{{key}}},publisher=press}}"));
    let old = "@book{old,title={Hill}}";
    for (before, after, spots) in [
        (
            format!("{old}\n"),
            format!("{old}\n\n{press}\n\n{sky}\n"),
            vec!["@string{press}", "sky"],
        ),
        (
            old.to_owned(),
            format!("{old}\n\n{press}\n{sky}\n{sea}\n"),
            vec!["@string{press}", "sky", "sea"],
        ),
        (
            format!("{keyless}\n{old}\n"),
            format!("@article{{reeds, title={{Reeds}}}}\n{old}\n"),
            vec!["reeds"],
        ),
        (format!("{old}\n"), "@book{hill,title={Hill}}\n".into(), vec!["hill"]),
        (
            format!("{old}\r\n"),
            format!("{}\r\n", old.replace("Hill", "Dale")),
            vec!["old"],
        ),
        (
            format!("{press}\n{sky}\n{sea}\n"),
            format!("{press}\n{sea}\n{sky}\n"),
            vec![""],
        ),
        (format!("% A note\n{old}\n{sea}\n"), format!("{old}\n"), vec![""]),
    ] {
        let step = bib::step(Path::new("invented.bib"), &before, &after).unwrap();
        assert_eq!(
            step.edits.iter().map(|edit| edit.spot.as_str()).collect::<Vec<_>>(),
            spots,
            "{after}"
        );
        let go = |text: &str, back| {
            let moves: Vec<_> = step.edits.iter().map(|edit| Move { edit, back }).collect();
            bib::moved(text, &moves).unwrap()
        };
        assert_eq!(go(&before, false), after);
        assert_eq!(go(&after, true), before);
    }
}

/// Two entries without a key that read the same can't be told apart, and a key
/// that someone took meanwhile is theirs.
#[test]
fn an_entry_without_a_key_gets_one_only_while_it_is_the_only_one() {
    let keyless = "@article{, title={Reeds}}\n";
    let keyed = "@article{reeds, title={Reeds}}\n";
    let step = bib::step(Path::new("invented.bib"), keyless, keyed).unwrap();
    let go = |text: &str, back| {
        let moves: Vec<_> = step.edits.iter().map(|edit| Move { edit, back }).collect();
        bib::moved(text, &moves)
    };
    for taken in [keyless, "@book{Reeds,title={Another}}\n", "@book{b,ids={reeds}}\n"] {
        assert!(go(&format!("{keyless}{taken}"), false).is_err(), "{taken}");
    }
    assert!(go(&format!("{keyed}@book{{b,crossref={{reeds}}}}\n"), true).is_ok());
}

#[test]
fn undo_leaves_a_string_that_something_else_uses() {
    let mut tried = a_bib();
    let Document::Bib { path } = tried.step.document.clone() else {
        panic!()
    };
    let before = (tried.all)();
    let added = "@string{press = {Shore}}\n\n@book{sky,title={Sky},publisher=press}";
    tried.step = bib::step(&path, &before, &format!("{before}\n\n{added}\n")).unwrap();
    let id = tried.make().unwrap();
    let theirs = "@book{sea,title={Sea},publisher = PRESS}\n";
    std::fs::write(&path, (tried.all)() + theirs).unwrap();
    assert_eq!(tried.undo(&id).unwrap(), ["@string{press}"]);
    assert_eq!(
        (tried.all)(),
        format!("{before}\n\n@string{{press = {{Shore}}}}\n{theirs}")
    );
}

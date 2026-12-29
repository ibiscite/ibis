//! What the logbook makes of a stop, of someone else and of a doubt, tried on
//! a `.bib`.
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

    /// Write it, or take it out again, and tell the logbook nothing.
    fn write(&self, id: &Fingerprint, back: bool) {
        let order = Order {
            permit: permit(id, 0, back),
            mark: &self.step.mark,
            moves: self.step.edits.iter().map(|edit| Move { edit, back }).collect(),
        };
        self.step.document.carrier().carry_out(&order, &|| Ok(())).unwrap();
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
fn what_someone_else_wrote_stays_and_is_named() {
    let tried = a_bib();
    let id = tried.make().unwrap();
    (tried.someone)(None);
    (tried.someone)(Some(&tried.step.edits[0].spot));
    assert_eq!(tried.undo(&id).unwrap(), [tried.step.edits[0].spot.clone()]);
    let left = (tried.all)();
    assert!(left.contains("Mine") && left.contains("someone else"), "{left}");
    assert_eq!(tried.look(), [Now::Changed, Now::Before]);

    // With every spot changed there is nothing to take back.
    let tried = a_bib();
    let id = tried.make().unwrap();
    tried
        .step
        .edits
        .iter()
        .for_each(|edit| (tried.someone)(Some(&edit.spot)));
    let left = (tried.all)();
    assert!(tried.undo(&id).is_err());
    assert_eq!((tried.all)(), left);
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

/// Everything after the first line can be lost, and Ibis can stop anywhere.
#[test]
fn after_any_stop_the_record_says_what_stands() {
    for (written, told) in [(false, 0), (false, 1), (true, 0), (true, 1), (true, 2)] {
        let tried = a_bib();
        let id = tried.logbook.begin(tried.change()).unwrap();
        let permit = (told > 0).then(|| tried.logbook.start(&id, 0).unwrap());
        if written {
            tried.write(&id, false);
        }
        if told > 1 {
            tried.logbook.ended(permit.as_ref().unwrap(), State::Done).unwrap();
        }
        // The next look at any file ends it.
        drop(tried.files.lock().unwrap());
        let state = tried.logbook.record(&id).unwrap().states[0].0;
        assert_eq!(state, if written { State::Done } else { State::NotDone });
        assert_eq!(tried.logbook.undoable().len(), usize::from(written));
        if written {
            tried.undo(&id).unwrap();
        }
        tried.make().unwrap();
    }
    // And in the middle of an Undo.
    for written in [false, true] {
        let tried = a_bib();
        let id = tried.make().unwrap();
        let open = tried.logbook.dir.join(format!("{OPEN}{}", id.as_str()));
        std::fs::rename(tried.logbook.place(&id), open).unwrap();
        tried.logbook.add(&id, &Line::Undoing(true), true).unwrap();
        if written {
            tried.write(&id, true);
        }
        drop(tried.files.lock().unwrap());
        assert_eq!(tried.logbook.undoable().len(), usize::from(!written));
        assert_eq!(tried.undo(&id).is_ok(), !written);
        assert_eq!(tried.look(), [Now::Before; 2]);
    }
}

#[test]
fn a_damaged_record_is_unknown_and_never_nothing() {
    let tried = a_bib();
    let id = tried.make().unwrap();
    let place = tried.logbook.place(&id);
    let whole = std::fs::read(&place).unwrap();
    // A line cut short: the document is asked again.
    std::fs::write(&place, [whole.as_slice(), b"{\"step\":{\"st"].concat()).unwrap();
    std::fs::rename(&place, tried.logbook.dir.join(format!("{OPEN}{}", id.as_str()))).unwrap();
    drop(tried.files.lock().unwrap());
    assert_eq!(tried.logbook.record(&id).unwrap().states[0].0, State::Done);
    // The first line: nobody knows, and the person hears of it once.
    let open = tried.logbook.dir.join(format!("{OPEN}{}", id.as_str()));
    let _ = std::fs::remove_file(tried.logbook.place(&id));
    std::fs::write(&open, &whole[..40]).unwrap();
    let said = |files: &Proposals| files.interrupted(ibis_core::contract::Language::default());
    assert!(said(&tried.files).is_some());
    assert!(said(&tried.files).is_none() && !open.exists());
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

/// Someone saved right before the files traded places, and Ibis stopped before
/// it looked at what came out.
#[test]
fn a_save_that_came_out_in_a_stop_is_kept_and_named() {
    let tried = a_bib();
    let before = (tried.all)();
    let id = tried.logbook.begin(tried.change()).unwrap();
    tried.logbook.start(&id, 0).unwrap();
    tried.write(&id, false);
    let Document::Bib { path } = &tried.step.document;
    let print = Fingerprint::of_bytes(before.as_bytes());
    let aside = crate::write::change::aside(path, &print, &tried.step.mark).unwrap();
    std::fs::write(&aside, "@book{theirs,title={A Quiet Save}}").unwrap();
    let told = tried.files.interrupted(ibis_core::contract::Language::default());
    assert!(told.unwrap().contains("project (other save 1).bib"));
    let kept = std::fs::read_to_string(path.with_file_name("project (other save 1).bib"));
    assert!(kept.unwrap().contains("A Quiet Save") && !aside.exists());
    assert_eq!(tried.logbook.record(&id).unwrap().states[0].0, State::Done);
    // What Ibis replaced itself just goes.
    let id = tried.undo(&id).and_then(|_| tried.make()).unwrap();
    std::fs::write(&aside, before).unwrap();
    std::fs::rename(
        tried.logbook.place(&id),
        tried.logbook.dir.join(format!("{OPEN}{}", id.as_str())),
    )
    .unwrap();
    tried.logbook.add(&id, &said(0, State::Started), true).unwrap();
    assert!(
        tried
            .files
            .interrupted(ibis_core::contract::Language::default())
            .is_none()
            && !aside.exists()
    );
}

/// The words of a change without its proof can be someone else's.
#[test]
fn equal_words_alone_are_unknown_and_nobody_touches_them() {
    let tried = a_bib();
    let id = tried.logbook.begin(tried.change()).unwrap();
    tried.logbook.start(&id, 0).unwrap();
    tried.write(&id, false);
    (tried.someone)(None);
    let left = (tried.all)();
    let said = tried.files.interrupted(ibis_core::contract::Language::default());
    assert!(said.unwrap().contains("lantern, bridge"));
    assert_eq!(tried.logbook.record(&id).unwrap().states[0].0, State::Unknown);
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
    let states: Vec<_> = states.into_iter().map(|(state, _)| state).collect();
    assert_eq!(states, [State::NotDone, State::NotDone, State::Started]);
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

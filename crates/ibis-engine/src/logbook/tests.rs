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
    let path = ibis_sources::real_path(dir.path()).unwrap().join("project.bib");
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
            action: "invent".into(),
            title: "Invent".into(),
            proposed_by: None,
            answers: None,
            yes: Fingerprint::of_bytes(b"shown"),
            renamed: vec![],
            undo: Undo::Here,
            steps: vec![self.step.clone()],
        }
    }

    fn make(&self) -> Result<Fingerprint, WriteError> {
        self.logbook
            .make(&self.files.lock().unwrap(), self.change(), &|| Ok(()))
            .map(|receipt| receipt.change)
    }

    fn undo(&self, id: &Fingerprint) -> Result<Vec<String>, WriteError> {
        stays(
            self.logbook
                .undo(&self.files.lock().unwrap(), id, &Cancellation::default()),
        )
    }

    fn look(&self) -> Vec<Now> {
        self.step.document.carrier().unwrap().look(&self.step).unwrap().now
    }
}

/// The spots that Undo left, or an error when it left all.
pub(super) fn stays(claims: Result<Vec<Claim>, WriteError>) -> Result<Vec<String>, WriteError> {
    let undone = crate::write::undo::Undone {
        claims: claims?,
        ..Default::default()
    };
    if undone.refused() {
        return Err(WriteProblem::Changed.into());
    }
    let left = |is| matches!(is, Became::Changed | Became::Used | Became::CantTell);
    let claims = undone.claims.into_iter().filter(|claim| left(claim.is));
    Ok(claims.map(|claim| claim.spot).collect())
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
fn an_append_cannot_supply_another_writers_missing_parent() {
    const CHILD: &str = "\n@inbook{leaf,crossref={lantern}}\n";
    let tried = a_bib();
    let theirs = (tried.all)() + CHILD;
    laws::when(tried.step.document.file().unwrap(), "carry", |path| {
        std::fs::write(path, std::fs::read_to_string(path).unwrap() + CHILD).unwrap();
    });
    assert!(tried.make().is_err());
    assert_eq!((tried.all)(), theirs);
}

#[test]
fn undo_cannot_restore_a_chapter_under_someone_elses_parent() {
    let mut tried = a_bib();
    let path = tried.step.document.file().unwrap().to_owned();
    let independent = "@book{elm,title={Leaves}}";
    let before = format!("@book{{oak,title={{Trees}}}}\n@inbook{{leaf,crossref={{oak}}}}\n{independent}\n");
    std::fs::write(&path, &before).unwrap();
    tried.step = bib::step(&path, Some(&before), "").unwrap();
    let id = tried.make().unwrap();
    let theirs = "@book{oak,title={Rocks}}\n";
    std::fs::write(&path, theirs).unwrap();
    assert_eq!(tried.undo(&id).unwrap(), ["oak", "leaf"]);
    let text = (tried.all)();
    assert!(text.contains(theirs) && text.contains(independent), "{text}");
    assert!(!text.contains("leaf") && !text.contains("Trees"), "{text}");
}

#[test]
fn a_new_string_cannot_hide_a_swap_of_two_keys() {
    let mut tried = a_bib();
    let path = tried.step.document.file().unwrap().to_owned();
    let before = "@book{a,title={Trees}}\n@book{b,title={Rocks}}\n";
    let after = "@string{x={X}}\n@book{b,title={Trees}}\n@book{a,title={Rocks}}\n";
    std::fs::write(&path, before).unwrap();
    std::fs::write(path.with_file_name("draft.tex"), r"\cite{a}").unwrap();
    let made = bib::step(&path, Some(before), after).and_then(|step| {
        tried.step = step;
        tried.make()
    });
    assert!(made.is_err());
    assert_eq!((tried.all)(), before);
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
    let order = tried.step.order(&permit, &[State::Started, State::Started]);
    tried
        .step
        .document
        .carrier()
        .unwrap()
        .carry_out(&order, &|_| Ok(()))
        .unwrap();
    (tried.someone)(None);
    let left = (tried.all)();
    let said = tried.files.interrupted(ibis_core::contract::Language::default());
    assert!(said.unwrap().contains("lantern, bridge"));
    assert_eq!(
        tried.logbook.record(&id).unwrap().states[0],
        [State::Unknown, State::Unknown]
    );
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
        [State::NotDone, State::NotDone, State::Started].map(|state| vec![state.clone(), state])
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
        .unwrap()
        .change;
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
        (
            format!("{old}\n{sky}\n% Keep this\n{press}\n@preamble{{{{Note}}}}\n"),
            format!("{old}\n% Keep this\n@preamble{{{{Note}}}}\n"),
            vec!["sky", "@string{press}"],
        ),
        (format!("% A note\n{old}\n{sea}\n"), format!("{old}\n"), vec![""]),
    ] {
        let step = bib::step(Path::new("invented.bib"), Some(&before), &after).unwrap();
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
    let step = bib::step(Path::new("invented.bib"), Some(keyless), keyed).unwrap();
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
    tried.step = bib::step(&path, Some(&before), &format!("{before}\n\n{added}\n")).unwrap();
    let id = tried.make().unwrap();
    let theirs = "@book{sea,title={Sea},publisher = PRESS}\n";
    std::fs::write(&path, (tried.all)() + theirs).unwrap();
    assert_eq!(tried.undo(&id).unwrap(), ["@string{press}"]);
    assert_eq!(
        (tried.all)(),
        format!("{before}\n\n@string{{press = {{Shore}}}}\n{theirs}")
    );
}

/// Undo asks the drafts beside the list, what they include, and every link.
#[test]
fn undo_leaves_what_a_draft_or_a_link_still_needs() {
    let used = |by: &str| (Became::Used, Some(by.to_owned()));
    let cant_tell = |by: Option<&str>| (Became::CantTell, by.map(str::to_owned));
    let gone = (Became::TakenBack, None);
    for (name, text, lantern) in [
        ("draft.md", "See [@lantern].", used("draft.md")),
        ("draft.md", "A lantern stands there.", cant_tell(Some("draft.md"))),
        ("draft.md", "A lantern-tree. <!-- lantern -->", gone.clone()),
        ("draft.tex", "% lantern\n\\url{a%b}", gone.clone()),
        (
            "draft.tex",
            "\\url{a%b}\\ownalias{lantern}",
            cant_tell(Some("draft.tex")),
        ),
        ("draft.typ", "// lantern\n/* lantern */", gone.clone()),
        ("draft.typ", "#let one = cite(<lantern>)", cant_tell(Some("draft.typ"))),
        ("draft.tex", "\\cite{Lantern}", used("draft.tex")),
        ("draft.tex", "\\nocite{*}", gone.clone()),
        ("draft.tex", "\\input{parts/one}", used("one.tex")),
        ("draft.tex", "\\input{parts/lost}", cant_tell(Some("lost.tex"))),
        ("project.bib", "@inbook{part,crossref=\"lan\" # \"tern\"}", used("part")),
        (
            "project.bib",
            "@string{up={lantern}}\n@inbook{part,xdata=up}",
            used("part"),
        ),
        ("project.bib", "@inbook{part,crossref=nowhere}", cant_tell(None)),
        ("project.bib", "@book{part,note=nowhere}", gone.clone()),
    ] {
        let tried = a_bib();
        let path = tried.step.document.file().unwrap().to_owned();
        let id = tried.make().unwrap();
        std::fs::create_dir(path.with_file_name("parts")).unwrap();
        std::fs::write(path.with_file_name("parts/one.tex"), "\\cite{lantern}").unwrap();
        let file = path.with_file_name(name);
        let before = std::fs::read_to_string(&file).unwrap_or_default();
        std::fs::write(&file, before + text).unwrap();
        let files = tried.files.lock().unwrap();
        let claims = tried.logbook.undo(&files, &id, &Cancellation::default()).unwrap();
        let claim = &claims[0];
        let by = claim.by.as_ref().map(|by| {
            std::path::Path::new(by)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        });
        assert_eq!((claim.spot.as_str(), (claim.is, by)), ("lantern", lantern), "{text}");
        assert_eq!((tried.all)().contains("@book{lantern,"), claim.is != Became::TakenBack);
    }
}

/// Each state has its own words, and what stays is never told as taken back.
#[test]
fn every_state_is_told_as_it_is() {
    use State::*;
    let states = [
        Planned,
        Started,
        Done,
        NotDone,
        Unknown,
        TakingBack,
        TakenBack,
        Gone,
        Left(Why::Changed),
        Left(Why::Used("draft.md".into())),
        Left(Why::CantTell(None)),
        Left(Why::CantTell(Some("draft.md".into()))),
    ];
    let mut words = std::collections::BTreeMap::new();
    for state in states {
        for spots in [vec!["fen"], vec!["fen", "sea"], vec![""]] {
            let claims: Vec<_> = spots
                .iter()
                .map(|spot| Edit {
                    spot: (*spot).into(),
                    before: None,
                    after: None,
                    at: None,
                    needs: vec![],
                })
                .map(|edit| {
                    state.claim(
                        &Document::Bib {
                            path: "refs.bib".into(),
                        },
                        &edit,
                    )
                })
                .collect();
            let said = crate::catalogue::left(None, &[], &claims).unwrap();
            assert!(
                spots.iter().all(|spot| said.contains(spot)) && !said.contains("claim-"),
                "{said}"
            );
            assert_eq!(said.contains("Took back"), state == TakenBack);
            assert_eq!(said.contains("No text in"), state == TakenBack && spots != [""]);
            let is = words.entry(said).or_insert(claims[0].is);
            assert_eq!(*is, claims[0].is);
        }
    }
}

/// A step isn't made once something it was planned by reads otherwise. What the
/// change itself wrote before doesn't count, nor what stands beside.
#[test]
fn a_step_is_made_only_by_what_it_was_planned_by() {
    let relied = |tried: &Tried, spot: &str| Relied {
        document: tried.step.document.clone(),
        spot: spot.into(),
        print: tried.step.document.carrier().unwrap().print(spot).unwrap(),
    };
    for (first, second) in [(true, false), (false, true), (false, false)] {
        let (tried, other) = (a_bib(), a_bib());
        let mut change = tried.change();
        change.steps[0].relies = vec![relied(&other, "old")];
        let mut step = other.step.clone();
        step.relies = vec![relied(&tried, ""), relied(&tried, "lantern"), relied(&other, "old")];
        change.steps.push(step);
        let before = (tried.all)();
        // Someone writes beside it before all, or into it at some moment.
        (other.someone)(None);
        if first {
            (other.someone)(Some("old"));
        }
        let looks = Cell::new(0);
        let check = || {
            looks.set(looks.get() + 1);
            if second && looks.get() == 1 {
                (other.someone)(Some("old"));
            }
            Ok(())
        };
        let files = tried.files.lock().unwrap();
        let made = tried.logbook.make(&files, change, &check);
        if first {
            assert_eq!(made.unwrap_err().kind(), WriteProblem::Changed);
            assert_eq!((tried.all)(), before);
            assert!(tried.logbook.places().is_empty());
            continue;
        }
        let receipt = made.unwrap();
        let last = if second { Became::NotDone } else { Became::Done };
        let is: Vec<_> = receipt.claims.iter().map(|claim| claim.is).collect();
        assert_eq!(is, [Became::Done, Became::Done, last, last]);
    }
}

#![allow(clippy::unwrap_used)]

use super::*;
use ibis_core::contract::{Locator, LocatorTerm};
use ibis_engine::request::ItemSelector;
use ibis_engine::{Cancellation, Engine};
use std::path::Path;

/// A stand-in for Word: fields written in place, each in the text or alone in
/// a footnote at its place.
#[derive(Default, Clone)]
struct Paper {
    track_after_insert: bool,
    written: Vec<FieldEdit>,
    confirm_zotero: bool,
    name: String,
    pieces: Vec<(String, String)>,
    fields: Vec<(String, String)>,
    /// Which fields sit in a footnote, by position.
    noted: Vec<bool>,
    /// Which fields are held, by position.
    held: Vec<bool>,
    /// Where `placeholder` inserts instead of the end.
    insert_at: Option<usize>,
    /// Whether the next placeholder lands held.
    new_held: bool,
    /// Fixed placeholder text reported by `shown`, as Word puts in a new field.
    placeholder_text: Option<&'static str>,
    /// Suffix appended to a new placeholder's code, as Writer does.
    writer_suffix: Option<&'static str>,
    /// Something changes the document after this many reads.
    meddle_after: Option<usize>,
    reads: usize,
    insertions: usize,
    /// Headings placed above new bibliographies.
    headings: Vec<String>,
    /// Whether each new citation was said to be a raised number.
    raised: Vec<bool>,
    write_error: Option<Problem>,
    /// Word stops answering after this many changes, counting each move, each
    /// field written and the preferences.
    stops_after: Option<usize>,
    /// A person changes the document just before the first move.
    typed_before_moves: bool,
    /// Another document comes to the front just before the first move.
    switched_before_moves: bool,
    switched: bool,
    switched_before_write: bool,
    /// What the person types into the new field before the citation is written.
    typed_into_new: Option<&'static str>,
    /// Word makes the first note and never puts the citation in it.
    stops_in_a_note: bool,
    blank_notes: usize,
    /// What a note says beside its citation, by the citation's id.
    prose: std::collections::BTreeMap<String, String>,
}

impl Paper {
    fn new() -> Self {
        Self {
            name: "Invented.docx".to_owned(),
            ..Self::default()
        }
    }

    /// The id Word gives the field at `index`: `b<n>` in the text, `n<note>.1` in a footnote.
    fn id(&self, index: usize) -> String {
        let noted = self.noted[index];
        let count = (0..=index).filter(|i| self.noted[*i] == noted).count();
        if noted {
            format!("n{count}.1")
        } else {
            format!("b{count}")
        }
    }

    fn change(&mut self) -> Result<(), Problem> {
        match &mut self.stops_after {
            Some(0) => Err(Problem::Word(None)),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// A person puts another citation at the end.
    fn cite_by_hand(&mut self) {
        self.fields
            .push((" ADDIN ZOTERO_ITEM CSL_CITATION {} ".to_owned(), "typed".to_owned()));
        self.noted.push(false);
        if !self.held.is_empty() {
            self.held.push(false);
        }
    }

    fn index(&self, id: &str) -> usize {
        (0..self.fields.len()).find(|index| self.id(*index) == id).unwrap()
    }
}

impl Document for Paper {
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        self.confirm_zotero
            .then_some(())
            .ok_or(Problem::Refused("cancelled".into()))
    }

    fn read(&mut self) -> Result<Snapshot, Problem> {
        self.reads += 1;
        if self.switched {
            return Err(Problem::Switched);
        }
        if self.meddle_after.is_some_and(|after| self.reads > after) {
            self.cite_by_hand();
            self.meddle_after = None;
        }
        let fields = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, (code, text))| DocField {
                id: self.id(index),
                at: index as i64,
                note: if self.noted[index] {
                    self.id(index)[1..].split('.').next().unwrap().parse().unwrap()
                } else {
                    0
                },
                code: code.clone(),
                text: text.clone(),
                fixed: false,
                held: self.held.get(index).copied().unwrap_or(false),
            })
            .collect();
        Ok(Snapshot {
            tracked: self.track_after_insert && self.insertions > 0,
            notes: self.noted.iter().filter(|noted| **noted).count() + self.blank_notes,
            ..Snapshot::new(self.name.clone(), self.pieces.clone(), fields)
        })
    }

    fn placeholder(&mut self, insert: Insertion) -> Result<String, Problem> {
        self.insertions += 1;
        let (mut code, footnote) = match insert {
            Insertion::Citation { code, footnote, raised } => {
                self.raised.push(raised);
                (code, footnote)
            }
            Insertion::Bibliography { code, heading } => {
                self.headings.push(heading);
                (code, false)
            }
        };
        if let Some(suffix) = self.writer_suffix {
            code = format!("{code} {suffix}");
        }
        let text = self
            .typed_into_new
            .take()
            .or(self.placeholder_text)
            .unwrap_or_default()
            .to_owned();
        let at = self.insert_at.take().unwrap_or(self.fields.len());
        self.held.resize(self.fields.len(), false);
        self.fields.insert(at, (code, text));
        self.noted.insert(at, footnote);
        self.held.insert(at, std::mem::take(&mut self.new_held));
        Ok(self.id(at))
    }

    fn shown(&self) -> Option<&str> {
        self.writer_suffix
            .is_none()
            .then(|| self.placeholder_text.unwrap_or(""))
    }

    fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem> {
        let index = self.index(id);
        let expected = self
            .writer_suffix
            .map_or_else(|| code.to_owned(), |suffix| format!("{code} {suffix}"));
        let empty = self.placeholder_text.unwrap_or("");
        if self
            .fields
            .get(index)
            .is_some_and(|(now, text)| *now == expected && text == empty)
        {
            self.fields.remove(index);
            self.noted.remove(index);
            if index < self.held.len() {
                self.held.remove(index);
            }
        }
        Ok(())
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
        self.written = edits.iter().map(|edit| edit.source.clone()).collect();
        if let Some(problem) = self.write_error.take() {
            return Err(problem);
        }
        if std::mem::take(&mut self.switched_before_write) {
            return Err(Problem::Switched);
        }
        for edit in edits {
            let (code, text) = &self.fields[self.index(&edit.id)];
            if *code != edit.expect || *text != edit.old_text {
                return Err(Problem::Changed);
            }
        }
        for edit in edits {
            self.change()?;
            let index = self.index(&edit.id);
            let (code, text) = &mut self.fields[index];
            *code = edit.code.clone();
            if !edit.code_only {
                *text = edit.text.clone();
            }
        }
        if let Some(prefs) = prefs {
            self.change()?;
            self.pieces = prefs.to_vec();
        }
        Ok(())
    }

    fn places(&mut self, _notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
        Ok(ids
            .iter()
            .map(|id| CitationPlace {
                ids: vec![id.clone()],
                notes_before: (0..self.index(id)).filter(|at| self.noted[*at]).count() as u32,
                outside: Some(self.prose.get(id).cloned().unwrap_or_default()),
                ..CitationPlace::default()
            })
            .collect())
    }

    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
        if std::mem::take(&mut self.typed_before_moves) {
            self.cite_by_hand();
            return Err(Problem::Changed);
        }
        if self.switched_before_moves {
            self.switched = true;
            return Err(Problem::Switched);
        }
        if self.stops_in_a_note {
            self.blank_notes += 1;
            return Err(Problem::Word(None));
        }
        for step in steps {
            self.change()?;
            let (id, noted) = match step {
                MoveStep::ToNote { id, .. } => (id, true),
                MoveStep::ToText { citations } => (&citations[0].id, false),
            };
            let index = self.index(id);
            self.noted[index] = noted;
        }
        Ok(())
    }
}

fn engine() -> Engine {
    let engine = Engine::new().unwrap().without_file_watches();
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/matrix/bibtex.bib");
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    engine
}

fn ask(engine: &Engine) -> impl FnMut(&FieldsRequest) -> Result<FieldsResult, Problem> + '_ {
    |request| {
        engine
            .document_fields(request, &Cancellation::default())
            .map_err(|_| Problem::Engine)
    }
}

fn cite(key: &str) -> Vec<FieldCite> {
    vec![FieldCite {
        item: ItemSelector::Key(key.to_owned()),
        record: None,
        locator: None,
        prefix: String::new(),
        suffix: String::new(),
        suppress_author: false,
    }]
}

#[test]
fn writer_checks_the_document_again_after_zotero_confirmation() {
    let engine = engine();
    let mut paper = Paper::new();
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    paper.fields[0].0 = paper.fields[0]
        .0
        .replace("urn:ibis:", "http://zotero.org/groups/12/items/");
    let original = paper.fields[0].clone();
    let refresh = |paper: &mut Paper| {
        run_in(
            paper,
            FieldsApp::Libreoffice,
            Command::Refresh,
            None,
            false,
            &mut ask(&engine),
        )
    };
    assert_eq!(refresh(&mut paper), Err(Problem::Refused("cancelled".into())));
    paper.confirm_zotero = true;
    paper.meddle_after = Some(paper.reads + 1);
    assert_eq!(refresh(&mut paper), Err(Problem::Changed));
    assert_eq!(paper.fields[0], original);
}

#[test]
fn a_missing_reference_is_refused_before_word_creates_a_placeholder() {
    let engine = engine();
    let mut paper = Paper::new();
    let result = run(
        &mut paper,
        Command::Insert(cite("missing-reference")),
        Some("apa"),
        false,
        &mut ask(&engine),
    );
    assert_eq!(result, Err(Problem::Refused("reference".to_owned())));
    assert_eq!(paper.insertions, 0);
}

#[test]
fn a_new_citation_is_placed_as_the_style_prints_it() {
    let engine = engine();
    let mut paper = Paper::new();
    for style in ["apa", "nature"] {
        let mut insert = |command| run(&mut paper, command, Some(style), true, &mut ask(&engine)).unwrap();
        insert(Command::Insert(cite("vale2024")));
    }
    assert_eq!(paper.raised, [false, true]);
}

#[test]
fn an_unconfirmed_word_change_does_not_remove_its_placeholder() {
    let engine = engine();
    let mut paper = Paper {
        write_error: Some(Problem::ChangeUnconfirmed),
        ..Paper::new()
    };
    let result = run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    );
    assert_eq!(result, Err(Problem::ChangeUnconfirmed));
    assert_eq!(paper.fields, [(PLACEHOLDER.to_owned(), String::new())]);
}

#[test]
fn a_citation_joins_a_document_that_keeps_them_in_its_own_style() {
    let engine = engine();
    let mut paper = Paper::new();
    let first = Command::Insert(cite("vale2024"));
    run(&mut paper, first, Some("apa"), false, &mut ask(&engine)).unwrap();
    assert!(paper.pieces[0].1.contains("apa"), "{:?}", paper.pieces);
    // The picker formatted in another style; the document keeps APA.
    let second = Command::Insert(cite("vale2024"));
    let outcome = run(
        &mut paper,
        second,
        Some("modern-language-association"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    assert_eq!(
        outcome,
        Outcome::Written {
            written: 1,
            kept: 0,
            style_back: None,
            unprinted: false,
            edited: 0,
            held: 0,
            stale: None,
            warning: None,
            unresolved: None,
            outdated: false,
            tracked: false,
        }
    );
    assert_eq!(paper.fields.len(), 2);
    assert!(paper.fields[1].0.starts_with(" ADDIN ZOTERO_ITEM CSL_CITATION {"));
    assert_eq!(paper.fields[0].1, paper.fields[1].1);
    assert!(paper.fields[1].1.contains("2024"), "{}", paper.fields[1].1);
    assert!(paper.pieces[0].1.contains("apa"));
}

#[test]
fn a_document_that_changes_meanwhile_keeps_no_empty_field() {
    let engine = engine();
    let mut paper = Paper::new();
    paper.meddle_after = Some(1);
    let insert = Command::Insert(cite("vale2024"));
    let problem = run(&mut paper, insert, Some("apa"), false, &mut ask(&engine)).unwrap_err();
    assert_eq!(problem, Problem::Changed);
    assert!(
        paper.fields.iter().all(|(_, text)| !text.is_empty()),
        "{:?}",
        paper.fields
    );
}

#[test]
fn a_correction_in_the_library_reaches_the_document_only_when_asked() {
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("invented.bib");
    let read = |year: &str| {
        let entry = format!("@article{{tide,title={{Invented Tides}},author={{Vale, Mira}},year={{{year}}}}}\n");
        std::fs::write(&library, entry).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_id(&library, &Cancellation::default()).unwrap();
        engine
    };
    let mut paper = Paper::new();
    let insert = Command::Insert(cite("tide"));
    run(&mut paper, insert, Some("apa"), false, &mut ask(&read("2024"))).unwrap();
    let corrected = read("2025");
    run(&mut paper, Command::Refresh, None, false, &mut ask(&corrected)).unwrap();
    assert_eq!(paper.fields[0].1, "(Vale, 2024)");
    run(
        &mut paper,
        Command::RefreshFromLibrary,
        None,
        false,
        &mut ask(&corrected),
    )
    .unwrap();
    assert_eq!(paper.fields[0].1, "(Vale, 2025)");
    // A reference the library lost keeps the details in the document.
    let kept = run(
        &mut paper,
        Command::RefreshFromLibrary,
        None,
        false,
        &mut ask(&engine()),
    )
    .unwrap();
    assert!(
        matches!(
            kept,
            Outcome::Written {
                unresolved: Some(_),
                ..
            }
        ),
        "{kept:?}"
    );
    assert_eq!(paper.fields[0].1, "(Vale, 2025)");
}

#[test]
fn a_bibliography_lists_what_the_document_cites() {
    let engine = engine();
    let mut paper = Paper::new();
    let insert = Command::Insert(cite("vale2024"));
    run(&mut paper, insert, Some("apa"), false, &mut ask(&engine)).unwrap();
    run(&mut paper, Command::Bibliography, None, false, &mut ask(&engine)).unwrap();
    // APA calls its list References; a citation alone gets no heading.
    assert_eq!(paper.headings, ["References"]);
    assert!(paper.fields[1].0.contains("ZOTERO_BIBL"));
    assert!(paper.fields[1].1.contains("Lanterns"), "{}", paper.fields[1].1);
    let again = run(&mut paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(
        again,
        Outcome::Written {
            written: 0,
            kept: 0,
            style_back: None,
            unprinted: false,
            edited: 0,
            held: 0,
            stale: None,
            warning: None,
            unresolved: None,
            outdated: false,
            tracked: false,
        }
    );
}

#[test]
fn a_document_writer_saved_without_citations_is_not_called_uncited() {
    let engine = engine();
    let mut paper = Paper::new();
    let refresh = |paper: &mut Paper| run(paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap_err();
    assert_eq!(refresh(&mut paper), Problem::Refused("no-citations".into()));
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    carry(&mut paper, FieldsApp::Libreoffice).unwrap();
    assert!(paper.fields[0].0.starts_with("ZOTERO_ITEM "), "{}", paper.fields[0].0);
    paper.fields.clear();
    paper.noted.clear();
    let problem = refresh(&mut paper);
    assert_eq!(problem, Problem::Refused("citations-lost".into()));
    assert!(problem.sentence().contains("LibreOffice"), "{}", problem.sentence());
}

#[test]
fn a_restyle_moves_citations_between_the_text_and_footnotes() {
    let engine = engine();
    let mut paper = Paper::new();
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    run(&mut paper, Command::Bibliography, None, false, &mut ask(&engine)).unwrap();
    let notes = Some("chicago-notes-bibliography");
    paper.fields[0].0.push(' '); // The first Undo mark travels with the citation.
    run(&mut paper, Command::Refresh, notes, true, &mut ask(&engine)).unwrap();
    assert_eq!(
        paper.noted,
        [true, false],
        "the citation moves into a footnote, the bibliography stays"
    );
    assert!(
        paper.fields[0].1.contains("Lanterns at the Edge"),
        "{}",
        paper.fields[0].1
    );
    // A new citation in a note style goes into a footnote of its own.
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        None,
        false,
        &mut ask(&engine),
    )
    .unwrap();
    assert_eq!(paper.noted.iter().filter(|noted| **noted).count(), 2);
    paper.prose.insert("n2.1".into(), " See , for contrast.".into());
    paper.fields[0].0.push(' ');
    run(&mut paper, Command::Refresh, Some("apa"), true, &mut ask(&engine)).unwrap();
    // The second note says something of its own, so its citation stays there.
    assert_eq!(paper.noted, [false, false, true]);
    assert!(
        paper.fields[0].1.contains("(Vale & Øster, 2024)"),
        "{}",
        paper.fields[0].1
    );
    let noted = paper.noted.clone();
    paper.prose.clear();
    run(&mut paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(paper.noted, noted, "a refresh in an in-text style leaves notes alone");
}

/// Two citations and a bibliography in the text, in APA.
fn cited(engine: &Engine) -> Paper {
    let mut paper = Paper::new();
    for command in [
        Command::Insert(cite("vale2024")),
        Command::Insert(cite("vale2024")),
        Command::Bibliography,
    ] {
        run(&mut paper, command, Some("apa"), false, &mut ask(engine)).unwrap();
    }
    paper
}

const NOTES: Option<&str> = Some("chicago-notes-bibliography");
/// More places to stop than a small restyle has.
const MOST_STOPS: usize = 50;

#[test]
fn word_style_undo_checks_the_paper_before_and_after_every_stop() {
    use ibis_engine::word_undo::{Checkpoint, History, Mark, Outcome as Undo, undo};

    // Body code, result, note, prose, note reference and formatting. Word doesn't report bold.
    type Body = [&'static str; 6];
    type Step = (usize, &'static str);
    const BEFORE: Body = ["ADDIN A ", "Vale, by hand", "", "earlier", "", ""];
    const AFTER: Body = ["", "[1]", "ADDIN B  ", "earlier", "mark", ""];
    const OLD: [&str; 3] = ["<data>APA", "</data>", ""];
    const NEW: [&str; 3] = ["<data>", "IEEE", "</data>"];

    #[derive(Clone)]
    struct Word {
        body: Body,
        prefs: [&'static str; 3],
        past: Vec<Step>,
        future: Vec<Step>,
        stop: usize,
        fail_piece: Option<usize>,
        typing: bool,
        coauthor: bool,
        recovering: bool,
        unanswered_undo_landed: Option<bool>,
        lost: bool,
    }
    impl Word {
        fn swap(&mut self, (key, value): Step) -> Step {
            (key, std::mem::replace(&mut self.body[key], value))
        }
        fn edit(&mut self, step: Step) {
            let inverse = self.swap(step);
            self.past.push(inverse);
            self.future.clear();
        }
    }
    impl History for Word {
        fn matches(&self, point: Checkpoint) -> bool {
            let (body, prefs) = match point {
                Checkpoint::After => (AFTER, NEW),
                Checkpoint::BeforeWithNewPreferences => (BEFORE, NEW),
                Checkpoint::Before => (BEFORE, OLD),
            };
            self.body[..5] == body[..5] && self.prefs.concat() == prefs.concat()
        }
        fn first(&self) -> Option<Mark> {
            Some(match self.body[0] {
                "ADDIN A  " => Mark::Present,
                "ADDIN A " => Mark::Removed,
                _ => Mark::Other,
            })
        }
        fn last(&self) -> Option<Mark> {
            Some(if self.body[2] == "ADDIN B " {
                Mark::Removed
            } else {
                Mark::Present
            })
        }
        fn undo_one(&mut self) -> Option<bool> {
            if self.unanswered_undo_landed == Some(false) {
                return None;
            }
            if self.stop == 0 {
                return Some(false);
            }
            self.stop -= 1;
            let Some(step) = self.past.pop() else {
                return Some(false);
            };
            assert_ne!(step, (3, ""), "crossed the person's earlier edit");
            let inverse = self.swap(step);
            self.future.push(inverse);
            if step.0 == 4 {
                if self.typing {
                    self.edit((3, "typed"));
                }
                if self.coauthor {
                    self.body[3] = "remote";
                }
            }
            self.unanswered_undo_landed.is_none().then_some(true)
        }
        fn recover(&mut self) -> bool {
            self.recovering = true;
            true
        }
        fn redo(&mut self, steps: usize) -> bool {
            assert!(self.recovering);
            for _ in 0..steps {
                let Some(step) = self.future.pop() else { return false };
                if self.lost {
                    return false;
                }
                let inverse = self.swap(step);
                self.past.push(inverse);
            }
            true
        }
        fn pieces(&self) -> usize {
            NEW.len()
        }
        fn put(&mut self, i: usize, before: bool) -> bool {
            self.prefs[i] = if before { OLD[i] } else { NEW[i] };
            !before || self.fail_piece != Some(i)
        }
    }
    let mut word = Word {
        body: BEFORE,
        prefs: NEW,
        past: vec![(3, "")],
        future: vec![],
        stop: usize::MAX,
        fail_piece: None,
        typing: false,
        coauthor: false,
        recovering: false,
        unanswered_undo_landed: None,
        lost: false,
    };
    for step in [
        (0, "ADDIN A  "),
        // Word undoes the code, field, default text and reference separately.
        (4, "mark"),
        (2, "No Reference"),
        (2, " AUTOTEXTLIST  "),
        (2, "ADDIN A  "),
        (0, ""),
        (1, "[1]"),
        (2, "ADDIN B "),
        (2, "ADDIN B  "),
    ] {
        word.edit(step);
    }
    let steps = word.past.len() - 1;
    for index in 0..5 {
        let mut w = word.clone();
        w.edit((index, "mine"));
        assert_eq!(undo(&mut w), Undo::Refused);
        assert_eq!(w.body[index], "mine");
    }
    assert_eq!(
        Undo::Elsewhere.message(Some("choose another style")),
        Undo::Elsewhere.message(None)
    );
    let mut w = word.clone();
    w.prefs[1] = "changed";
    assert_eq!(undo(&mut w), Undo::Refused);
    let mut w = word.clone();
    w.edit((5, "bold"));
    assert_eq!(undo(&mut w), Undo::Refused);
    assert_eq!(w.body[5], "bold");
    assert_eq!(w.past.len(), steps + 2);
    for landed in [true, false] {
        let mut w = Word {
            unanswered_undo_landed: Some(landed),
            ..word.clone()
        };
        w.edit((5, "bold"));
        assert_eq!(undo(&mut w), Undo::Unconfirmed);
        assert!(w.recovering);
        assert_eq!(w.body[5], if landed { "" } else { "bold" });
    }
    for stop in 0..steps {
        let mut w = Word { stop, ..word.clone() };
        assert_eq!(undo(&mut w), Undo::StillChanged);
        assert_eq!(w.body, AFTER);
        assert_eq!(w.past, word.past);
    }
    for i in 0..NEW.len() {
        let mut w = Word {
            fail_piece: Some(i),
            ..word.clone()
        };
        assert_eq!(undo(&mut w), Undo::StillChanged);
        assert_eq!((w.body, w.prefs), (AFTER, NEW));
    }
    let mut w = Word {
        coauthor: true,
        ..word.clone()
    };
    assert_eq!(undo(&mut w), Undo::Unconfirmed);
    assert_eq!(w.body[3], "remote");
    assert_eq!(w.body[..3], AFTER[..3]);
    let mut w = Word {
        stop: 2,
        lost: true,
        ..word.clone()
    };
    assert_eq!(undo(&mut w), Undo::Unconfirmed);
    for typing in [false, true] {
        let mut w = Word { typing, ..word.clone() };
        assert_eq!(undo(&mut w), Undo::Restored(steps + usize::from(typing)));
        assert_eq!((w.body, w.prefs), (BEFORE, OLD));
        assert_eq!(undo(&mut w), Undo::Refused);
    }
}

#[test]
fn a_restyle_that_loses_the_engine_leaves_the_document_as_it_was() {
    let engine = engine();
    let mut answered = 0;
    loop {
        assert!(answered < MOST_STOPS, "the restyle never finished");
        let mut paper = cited(&engine);
        let before = paper.read().unwrap();
        let mut left = answered;
        let mut working = ask(&engine);
        let result = run(&mut paper, Command::Refresh, NOTES, true, &mut |request| {
            if left == 0 {
                return Err(Problem::Engine);
            }
            left -= 1;
            working(request)
        });
        if result.is_ok() {
            assert_eq!(paper.noted, [true, true, false]);
            break;
        }
        assert_eq!(result, Err(Problem::Engine), "after {answered} answers");
        assert_eq!(paper.read().unwrap(), before, "after {answered} answers");
        answered += 1;
    }
    assert_eq!(answered, 2, "one answer names the moves, the other is the whole change");
}

#[test]
fn a_restyle_that_word_stops_halfway_says_how_to_go_back() {
    let engine = engine();
    let mut changes = 0;
    loop {
        assert!(changes < MOST_STOPS, "the restyle never finished");
        let mut paper = cited(&engine);
        let before = paper.read().unwrap();
        paper.stops_after = Some(changes);
        let result = run(&mut paper, Command::Refresh, NOTES, true, &mut ask(&engine));
        let same = paper.read().unwrap() == before;
        match result {
            Ok(_) => break,
            Err(problem) => {
                let said = if same { Problem::Word(None) } else { Problem::Halfway };
                assert_eq!(problem, said, "after {changes} changes");
                let prefs = paper.read().unwrap().prefs;
                assert_eq!(prefs, before.prefs, "Undo does not bring the style back");
            }
        }
        assert_eq!(same, changes == 0);
        changes += 1;
    }
    assert!(changes > 4, "two moves, the preferences and the fields: {changes}");
    assert!(Problem::Halfway.sentence().contains("Choose Undo"));
}

#[test]
fn refusal_names_the_damaged_citation_without_changing_the_paper() {
    let engine = engine();
    let mut paper = cited(&engine);
    paper.fields[0].0.truncate(24);
    let before = paper.fields.clone();
    let problem = run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap_err();
    assert_eq!(paper.fields, before);
    assert!(
        serde_json::to_string(&problem.insertion())
            .unwrap()
            .contains(&before[0].1)
    );
}

#[test]
fn a_citation_refused_before_it_is_written_leaves_no_field() {
    let engine = engine();
    let mut paper = cited(&engine);
    let before = paper.fields.clone();
    paper.switched_before_write = true;
    let insert = |paper: &mut Paper| {
        run(
            paper,
            Command::Insert(cite("vale2024")),
            Some("apa"),
            false,
            &mut ask(&engine),
        )
    };
    assert_eq!(insert(&mut paper), Err(Problem::Switched));
    assert_eq!(paper.fields, before);
    assert!(insert(&mut paper).is_ok());
}

#[test]
fn the_picker_hears_when_word_may_have_left_tracking_off() {
    let engine = engine();
    let mut paper = Paper {
        write_error: Some(Problem::TrackingOff),
        ..Paper::new()
    };
    let problem = run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap_err();
    assert_eq!(
        problem.insertion(),
        ibis_core::contract::picker::WordInsertion::TrackingOff {}
    );
}

#[test]
fn words_typed_into_the_new_field_are_kept() {
    let engine = engine();
    let mut paper = cited(&engine);
    paper.typed_into_new = Some("see Vale");
    let result = run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    );
    assert!(result.is_err());
    assert!(paper.fields.iter().any(|(_, text)| text == "see Vale"));
}

#[test]
fn only_what_ibis_changed_is_taken_back() {
    let engine = engine();
    let restyle = |paper: &mut Paper| run(paper, Command::Refresh, NOTES, true, &mut ask(&engine));
    // Nothing is moved yet: Undo would take back what the person did.
    let mut paper = cited(&engine);
    paper.typed_before_moves = true;
    assert_eq!(restyle(&mut paper), Err(Problem::Changed));
    assert!(paper.noted.iter().all(|noted| !noted));
    // Undo would work on the document that came to the front.
    let mut paper = cited(&engine);
    paper.switched_before_moves = true;
    assert_eq!(restyle(&mut paper), Err(Problem::Switched));
    // A blank note has no citation to show it, and only Undo takes it away.
    let mut paper = cited(&engine);
    paper.stops_in_a_note = true;
    assert_eq!(restyle(&mut paper), Err(Problem::Halfway));
    // Once the citations moved, the person's change stops the rest.
    let mut paper = cited(&engine);
    paper.meddle_after = Some(paper.reads + 2);
    assert_eq!(restyle(&mut paper), Err(Problem::Halfway));
    assert_eq!(paper.noted, [true, true, false, false]);
}

#[test]
fn spans_count_word_positions_across_paragraphs() {
    let run = |text: &str, italic: bool| DisplayRun {
        text: text.to_owned(),
        italic,
        bold: false,
        script: Script::Normal,
        small_caps: false,
        underline: false,
    };
    let edit = FieldEdit {
        id: "b1".to_owned(),
        expect: String::new(),
        code: "code".to_owned(),
        paragraphs: vec![vec![run("Øster, ", false), run("Maps", true)], vec![run("𝔐", true)]],
        text: String::new(),
        indent: Some(FieldIndent {
            left_points: 36,
            first_line_points: -36,
        }),
        code_only: false,
    };
    let edit = Edit::new(&edit, "old");
    assert_eq!(edit.text, "Øster, Maps\r𝔐");
    assert_eq!(edit.spans, [(7, 11, "i".to_owned()), (12, 14, "i".to_owned())]);
}

#[test]
fn preferences_split_and_join_in_zotero_pieces() {
    let prefs = format!("{}🐦ن", "界".repeat(254));
    let pieces = pref_pieces(&prefs);
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].0, "ZOTERO_PREF_1");
    assert!(pieces.iter().all(|(_, value)| value.encode_utf16().count() <= 255));
    let mut shuffled = pieces.clone();
    shuffled.reverse();
    shuffled.push(("Other".to_owned(), "x".to_owned()));
    assert_eq!(Snapshot::new(String::new(), shuffled, Vec::new()).prefs, Some(prefs));
}

/// A link to a bookmark that Zotero made is a field of Word's own, and its code
/// names Zotero too.
#[test]
fn a_link_that_only_names_zotero_does_not_stop_a_refresh() {
    let engine = engine();
    let mut paper = cited(&engine);
    let citations = paper.fields.len();
    let link = (" REF ZOTERO_BREF_invented \\h ".to_owned(), "the list".to_owned());
    paper.fields.insert(0, link.clone());
    paper.noted.insert(0, false);
    let done = run(&mut paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap();
    assert!(matches!(done, Outcome::Written { unresolved: None, .. }), "{done:?}");
    assert_eq!(paper.fields[0], link);
    assert_eq!(paper.fields.len(), citations + 1);
}

#[test]
fn inserting_when_projection_cannot_be_reused_formats_twice() {
    let engine = engine();
    let count_insert = |paper: &mut Paper, cites: Vec<FieldCite>, style: Option<&str>| {
        let mut asks = 0;
        let mut set_asks = 0;
        let mut working = ask(&engine);
        let result = run(paper, Command::Insert(cites), style, false, &mut |request| {
            asks += 1;
            if request.fields.iter().any(|field| field.set.is_some()) {
                set_asks += 1;
            }
            working(request)
        });
        (result, asks, set_asks)
    };

    // In the middle of an in-text paper.
    let mut middle = Paper::new();
    for key in ["vale2024", "muller2019"] {
        run(
            &mut middle,
            Command::Insert(cite(key)),
            Some("apa"),
            false,
            &mut ask(&engine),
        )
        .unwrap();
    }
    middle.insert_at = Some(1);
    let (result, asks, _) = count_insert(&mut middle, cite("kim2018"), Some("apa"));
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(asks, 2);

    // In a footnote (note style).
    let mut footnote = Paper::new();
    let (result, asks, _) = count_insert(&mut footnote, cite("vale2024"), NOTES);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(asks, 2);
    assert_eq!(footnote.noted, [true]);

    // With a bibliography field after it.
    let mut before_bib = cited(&engine);
    before_bib.insert_at = Some(2);
    let (result, asks, _) = count_insert(&mut before_bib, cite("muller2019"), Some("apa"));
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(asks, 2);
    assert!(
        before_bib.fields[3].1.contains("Gazetteer"),
        "{}",
        before_bib.fields[3].1
    );

    // With a held field.
    let mut held = Paper::new();
    run(
        &mut held,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    held.new_held = true;
    let (result, asks, _) = count_insert(&mut held, cite("muller2019"), Some("apa"));
    assert!(matches!(result, Ok(Outcome::Written { held: 1, .. })), "{result:?}");
    assert_eq!(asks, 2);

    // After a refusal: fallback `ask(&snapshot)` must not be reused for `next`.
    let mut refused = Paper::new();
    run(
        &mut refused,
        Command::Insert(cite("vale2024")),
        Some("nature"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    let mut with_page = cite("muller2019");
    with_page[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "9".to_owned(),
    });
    let (result, asks, set_asks) = count_insert(&mut refused, with_page, Some("nature"));
    assert_eq!(result, Err(Problem::Refused("locator-not-printed".to_owned())));
    assert_eq!(set_asks, 2);
    assert_eq!(asks, 3);
}

fn invented() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("works.bib");
    let mut books = String::new();
    for i in 0..101 {
        let given = ["Mira", "Mira", "Mina", "Marta", "Leo"][i % 5];
        books.push_str(&format!(
            "@book{{book{i},author={{Vale, {given}}},title={{Harbour {i}}},publisher={{North}},year={{2020}}}}\n"
        ));
    }
    std::fs::write(&path, books).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    (dir, engine)
}

// Build the starting paper in one engine call, outside the timing.
fn starting_paper(engine: &Engine, app: FieldsApp, style: &str, keys: &[usize], notes: bool) -> Paper {
    let mut paper = Paper::new();
    for i in 0..keys.len() {
        let code = if app == FieldsApp::Word {
            PLACEHOLDER.to_owned()
        } else {
            format!("ZOTERO_ITEM CSL_CITATION {{}} RNDold{i}")
        };
        paper.fields.push((code, String::new()));
        paper.noted.push(notes);
    }
    let snapshot = paper.read().unwrap();
    let request = FieldsRequest {
        adopt_zotero: false,
        current_library: false,
        app,
        prefs: None,
        style: Some(style.into()),
        default_style: true,
        locale: None,
        places: None,
        fields: snapshot
            .fields()
            .zip(keys)
            .map(|(mut field, key)| {
                field.set = Some(FieldSet::Citation(cite(&format!("book{key}"))));
                field
            })
            .collect(),
    };
    let answer = match answered(ask(engine)(&request).unwrap()) {
        Ok(answer) => answer,
        Err(Problem::Refused(reason))
            if style != "apa" && matches!(reason.as_str(), "citation" | "style-cannot-write") =>
        {
            // Start with existing citations and ask for the refusing style on insertion.
            let mut existing = starting_paper(engine, app, "apa", keys, notes);
            existing.pieces.clear();
            return existing;
        }
        Err(error) => panic!("{style}: {error:?}"),
    };
    store(&mut paper, &snapshot, &answer, None).unwrap();
    paper.written.clear();
    paper.writer_suffix = (app == FieldsApp::Libreoffice).then_some("RNDdeadbeef");
    // Windows marks the place with unique text. The Mac leaves it empty.
    if cfg!(windows) && app == FieldsApp::Word {
        paper.placeholder_text = Some("0123456789abcdef0123456789abcdef");
    }
    paper
}

fn insert_trial(
    engine: &Engine,
    app: FieldsApp,
    mut paper: Paper,
    at: usize,
    twice: bool,
    style: &str,
) -> Result<(Paper, usize, std::time::Duration), Problem> {
    paper.insert_at = Some(at);
    // Changing tracking forces the original second request with identical engine input.
    paper.track_after_insert = twice;
    let mut calls = 0;
    let mut elapsed = std::time::Duration::ZERO;
    run_in(
        &mut paper,
        app,
        Command::Insert(cite("book100")),
        Some(style),
        false,
        &mut |request| {
            calls += 1;
            let start = std::time::Instant::now();
            let result = ask(engine)(request);
            elapsed += start.elapsed();
            result
        },
    )?;
    Ok((paper, calls, elapsed))
}

// Only the new random citationID may differ. Keep even JSON whitespace and key order.
fn edit_bytes(mut paper: Paper, at: usize) -> Vec<u8> {
    let id = paper.id(at);
    let new = paper.written.iter_mut().find(|edit| edit.id == id).unwrap();
    let start = new.code.find("\"citationID\":\"").unwrap() + "\"citationID\":\"".len();
    assert_eq!(new.code.as_bytes()[start + 10], b'"');
    new.code.replace_range(start..start + 10, "0000000000");
    serde_json::to_vec(&paper.written).unwrap()
}

fn compare_styles(all: bool) {
    let parts = if all { 6 } else { 1 };
    let totals = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..parts)
            .map(|part| scope.spawn(move || compare_part(all, part, parts)))
            .collect();
        runs.into_iter()
            .map(|run| run.join().unwrap())
            .fold([0; 4], |sum, one| std::array::from_fn(|i| sum[i] + one[i]))
    });
    let [comparisons, reused, differences, refused] = totals;
    eprintln!("{comparisons} comparisons, {reused} reused, {differences} differences, {refused} matching refusals");
    assert!(reused > 0);
    assert_eq!(differences, 0);
}

fn compare_part(all: bool, part: usize, parts: usize) -> [usize; 4] {
    let (_dir, engine) = invented();
    let catalog = engine
        .styles(&ibis_engine::request::StylesRequest {
            limit: 20000,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(catalog.total, catalog.styles.len());
    let mut seed = 12345 + u32::try_from(part).unwrap();
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize
    };
    let (mut comparisons, mut reused, mut differences) = (0, 0, 0);
    let mut refused = 0;
    for style in catalog
        .styles
        .iter()
        .filter(|s| s.parent.is_none())
        .skip(part)
        .step_by(parts)
    {
        if !all && !["apa", "ieee", "chicago-notes-bibliography", "chicago-author-date"].contains(&style.id.as_str()) {
            continue;
        }
        let n = if all { 5 + random() % 36 } else { 5 };
        let mut keys = vec![0, 0, 1, 2, 0];
        keys.extend((5..n).map(|_| random() % 20));
        for (app, notes) in [(FieldsApp::Word, false), (FieldsApp::Libreoffice, true)] {
            let base = starting_paper(&engine, app, &style.id, &keys, notes);
            for at in [0, n / 2, n] {
                let trial = |twice| insert_trial(&engine, app, base.clone(), at, twice, &style.id);
                let (one, calls, _) = match trial(false) {
                    Ok(result) => result,
                    Err(error @ Problem::Refused(_)) if all => {
                        assert_eq!(trial(true).err(), Some(error), "{}", style.id);
                        if at == 0 {
                            eprintln!("refused {} {app:?}", style.id);
                        }
                        refused += 1;
                        continue;
                    }
                    Err(error) => panic!("{}: {error:?}", style.id),
                };
                let (two, full, _) = trial(true).unwrap();
                assert_eq!(full, 2);
                assert_eq!(calls, if at == n && !one.noted[at] { 1 } else { 2 });
                reused += usize::from(calls == 1);
                comparisons += 1;
                if edit_bytes(one, at) != edit_bytes(two, at) {
                    differences += 1;
                    eprintln!("difference {} {app:?} {at}/{n} calls={calls}", style.id);
                }
            }
        }
    }
    [comparisons, reused, differences, refused]
}

#[test]
fn insertion_sample() {
    compare_styles(false);
}

#[test]
#[ignore = "all independent CSL styles"]
fn insertion_all_styles() {
    compare_styles(true);
}

#[test]
#[ignore = "release timing"]
fn insertion_time() {
    let (_dir, engine) = invented();
    let app = FieldsApp::Libreoffice;
    for fresh in [true, false] {
        for n in [10, 40, 100] {
            let paper = starting_paper(&engine, app, "apa", &(0..n).collect::<Vec<_>>(), false);
            let mut timings = [Vec::new(), Vec::new()];
            for _ in 0..5 {
                for (i, values) in timings.iter_mut().enumerate() {
                    let other = fresh.then(invented);
                    let trial = other.as_ref().map_or(&engine, |(_, engine)| engine);
                    let (_, calls, time) = insert_trial(trial, app, paper.clone(), n, i == 0, "apa").unwrap();
                    assert_eq!(calls, 2 - i);
                    values.push(time);
                }
            }
            for values in &mut timings {
                values.sort();
            }
            eprintln!("fresh={fresh} {n}: {:?} -> {:?}", timings[0][2], timings[1][2]);
        }
    }
}

#[test]
fn a_move_cannot_authorize_writing_a_newly_held_field() {
    let mut paper = cited(&engine());
    let before = paper.read().unwrap();
    paper.noted[0] = true;
    let mut moved = paper.read().unwrap();
    assert!(before.follow(&moved, FieldsAnswer::default()).is_ok());
    moved.fields[0].held = true;
    assert!(matches!(
        before.follow(&moved, FieldsAnswer::default()),
        Err(Problem::Changed)
    ));
}

#[test]
fn only_field_numbers_and_the_new_placeholder_can_change() {
    let mut projected = Snapshot::new("paper".into(), vec![], vec![]);
    for id in ["b1", "pending"] {
        projected.fields.push(DocField {
            id: id.into(),
            at: 0,
            note: 0,
            code: PLACEHOLDER.into(),
            text: String::new(),
            fixed: false,
            held: false,
        });
    }
    let mut placed = projected.clone();
    placed.fields[0].id = "b3".into();
    placed.fields[1].id = "b4".into();
    let reuse = |next: &Snapshot| {
        projected.reuse(
            next,
            "b4",
            FieldsApp::Word,
            PLACEHOLDER,
            FieldsAnswer {
                unprinted: vec!["b1".into(), "pending".into()],
                ..FieldsAnswer::default()
            },
        )
    };
    assert_eq!(reuse(&placed).unwrap().unprinted, ["b3", "b4"]);
    let changes: &[fn(&mut Snapshot)] = &[
        |s| s.notes += 1,
        |s| s.tracked = true,
        |s| s.prefs = Some("changed".into()),
        |s| s.fields[0].fixed = true,
        |s| s.fields[0].held = true,
        |s| s.fields[0].note = 1,
        |s| s.fields[0].id = "e1.1".into(),
        |s| s.fields[0].id = "b4".into(),
        |s| s.fields[0].code.push(' '),
        |s| s.fields[0].text.push('x'),
        |s| s.fields[1].code.push(' '),
        |s| s.fields[1].fixed = true,
    ];
    for change in changes {
        let mut next = placed.clone();
        change(&mut next);
        assert!(reuse(&next).is_none(), "{next:?}");
    }
}

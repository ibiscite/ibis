#![allow(clippy::unwrap_used)]

use super::*;
use ibis_engine::request::ItemSelector;
use ibis_engine::{Cancellation, Engine};
use std::path::Path;

/// A stand-in for Word: fields written in place, each in the text or alone in
/// a footnote at its place.
#[derive(Default)]
struct Paper {
    confirm_zotero: bool,
    name: String,
    pieces: Vec<(String, String)>,
    fields: Vec<(String, String)>,
    /// Which fields sit in a footnote, by position.
    noted: Vec<bool>,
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
                held: false,
            })
            .collect();
        Ok(Snapshot {
            notes: self.noted.iter().filter(|noted| **noted).count() + self.blank_notes,
            ..Snapshot::new(self.name.clone(), self.pieces.clone(), fields)
        })
    }

    fn placeholder(&mut self, insert: Insertion) -> Result<String, Problem> {
        self.insertions += 1;
        let (code, footnote) = match insert {
            Insertion::Citation { code, footnote, raised } => {
                self.raised.push(raised);
                (code, footnote)
            }
            Insertion::Bibliography { code, heading } => {
                self.headings.push(heading);
                (code, false)
            }
        };
        self.fields
            .push((code, self.typed_into_new.take().unwrap_or_default().into()));
        self.noted.push(footnote);
        Ok(self.id(self.fields.len() - 1))
    }

    fn shown(&self) -> Option<&str> {
        Some("")
    }

    fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem> {
        let index = self.index(id);
        if self
            .fields
            .get(index)
            .is_some_and(|(now, text)| now == code && text.is_empty())
        {
            self.fields.remove(index);
            self.noted.remove(index);
        }
        Ok(())
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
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
            edited: 0,
            held: 0,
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
            edited: 0,
            held: 0,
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

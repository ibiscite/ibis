#![allow(clippy::unwrap_used)]

use super::snapshot::*;
use super::*;
use crate::request::ItemSelector;
use crate::{
    Cancellation, CitationPlace, DocumentOptions, Engine, Field, FieldCite, FieldEdit, FieldIndent, FieldsApp,
    FieldsRequest, FieldsResult, MoveStep, WordInsertion as Insertion,
};
use ibis_core::contract::{DisplayRun, Locator, LocatorTerm, Script};
use std::path::Path;

/// A stand-in for Word: fields written in place, each in the text or alone in
/// a footnote at its place.
#[derive(Default, Clone)]
pub(crate) struct Paper {
    /// Word, unless a test says otherwise.
    app: Option<FieldsApp>,
    book: Option<std::sync::Arc<tempfile::TempDir>>,
    planned: Option<Projected>,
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
    selected: Option<String>,
    prepare_first: bool,
    /// Suffix appended to a new placeholder's code, as Writer does.
    writer_suffix: Option<&'static str>,
    /// Something changes the document after this many reads.
    meddle_after: Option<usize>,
    /// Word stops answering revision queries for the first field after this many reads.
    hold_after: Option<usize>,
    reads: usize,
    insertions: usize,
    /// Headings placed above new bibliographies.
    headings: Vec<String>,
    /// Whether each new citation was said to be a raised number.
    raised: Vec<bool>,
    write_error: Option<Problem>,
    /// Write just the result (Mac) or the code (Windows and pane), then fail or quit.
    split: Option<(bool, Option<std::path::PathBuf>)>,
    lose_reply: bool,
    /// Word stops answering after this many changes, counting each move, each
    /// field written and the preferences.
    stops_after: Option<usize>,
    interrupt: Option<usize>,
    fail_move_read: bool,
    fail_next_read: bool,
    /// A person changes the document just before the first move.
    typed_before_moves: bool,
    /// Another document comes to the front just before the first move.
    switched_before_moves: bool,
    switched: bool,
    switched_before_write: bool,
    /// A bookmark, lock or unreadable range that prevents returning to a style.
    protected_range: bool,
    /// What the person types into the new field before the citation is written.
    typed_into_new: Option<&'static str>,
    /// Word makes the first note and never puts the citation in it.
    stops_in_a_note: bool,
    undo_move: bool,
    blank_notes: usize,
    /// What a note says beside its citation, by the citation's id.
    prose: std::collections::BTreeMap<String, String>,
}

type Projected = (Vec<(String, String)>, Vec<bool>, Vec<bool>);

impl Paper {
    fn preview(&mut self, insert: Insertion) -> Result<String, Problem> {
        self.insertions += 1;
        let (mut code, footnote) = match insert {
            Insertion::Citation { code, footnote, raised } => {
                self.raised.push(raised);
                (code, footnote)
            }
            Insertion::Bibliography { code, heading } => {
                let code = crate::service::document::with_heading(&code, &heading);
                self.headings.push(heading);
                (code, false)
            }
        };
        if let Some(suffix) = self.writer_suffix {
            code = format!("{code} {suffix}");
        }
        let text = self.typed_into_new.take().unwrap_or_default().to_owned();
        let at = self.insert_at.take().unwrap_or(self.fields.len());
        self.held.resize(self.fields.len(), false);
        self.fields.insert(at, (code, text));
        self.noted.insert(at, footnote);
        self.held.insert(at, false);
        Ok(self.id(at))
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn for_picker(name: &str) -> Self {
        Self {
            book: Some(std::sync::Arc::new(tempfile::tempdir().unwrap())),
            name: name.into(),
            ..Self::default()
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn insert_from_picker(&mut self, word: &ibis_core::contract::picker::PickerWordCitation) {
        assert!(word.change.is_none());
        let insert = Command::InsertResolved(word.references.clone());
        run(self, insert, Some(&word.style), false, &mut ask(&engine())).unwrap();
    }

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
        if let Some(left) = self.interrupt {
            self.interrupt = left.checked_sub(1);
            if left == 0 {
                return Err(Problem::Word(Some(-1708)));
            }
        }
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

impl StyleDocument for Paper {
    fn bind_style_window(&mut self, path: &Path) -> Result<(), Problem> {
        if path != Path::new("/Papers/Invented.docx") {
            return Err(Problem::Switched);
        }
        Ok(())
    }

    fn guard_style_ranges(&mut self, snapshot: &Snapshot, _writing: bool) -> Result<(), Problem> {
        if self.protected_range || self.fields.len() != snapshot.fields.len() {
            return Err(Problem::Changed);
        }
        Ok(())
    }
}

impl Document for Paper {
    fn host(&self) -> Option<FieldsApp> {
        self.book.as_ref().map(|_| self.app.unwrap_or(FieldsApp::Word))
    }
    fn settings(&self) -> Option<std::path::PathBuf> {
        if let Some((_, Some(dir))) = &self.split {
            return Some(dir.join("settings"));
        }
        Some(self.book.as_ref()?.path().join("settings"))
    }
    fn project(&mut self, _: &Snapshot, insert: Insertion) -> Result<(Snapshot, String), Problem> {
        let mut paper = self.clone();
        if self.prepare_first {
            paper.insert_at = Some(0);
        }
        let id = paper.preview(insert)?;
        let next = paper.read()?;
        if self.typed_into_new.take().is_some() {
            self.fields.clone_from(&paper.fields);
            self.noted.clone_from(&paper.noted);
        }
        self.insert_at = None;
        // The projected reading is in memory.
        if !self.prepare_first {
            self.reads = paper.reads;
        }
        self.raised = paper.raised;
        self.headings = paper.headings;
        self.planned = Some((paper.fields, paper.noted, paper.held));
        Ok((next, id))
    }
    fn selected_citation(&self, _: &Snapshot) -> Result<Option<String>, Problem> {
        Ok(self.selected.clone())
    }

    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        self.confirm_zotero
            .then_some(())
            .ok_or(Problem::Refused("cancelled".into()))
    }

    fn read(&mut self) -> Result<Snapshot, Problem> {
        if std::mem::take(&mut self.fail_next_read) {
            return Err(Problem::Word(Some(-1708)));
        }
        self.reads += 1;
        if self.switched {
            return Err(Problem::Switched);
        }
        if self.meddle_after.is_some_and(|after| self.reads > after) {
            self.cite_by_hand();
            self.meddle_after = None;
        }
        let hold_first = self.hold_after.is_some_and(|after| self.reads > after);
        let fields = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, (code, text))| DocField {
                id: self.id(index),
                new_note: false,
                at: index as i64,
                note: if self.noted[index] {
                    self.id(index)[1..].split('.').next().unwrap().parse().unwrap()
                } else {
                    0
                },
                code: code.clone(),
                text: text.clone(),
                fixed: false,
                cause: None,
                held: (index == 0 && hold_first) || self.held.get(index).copied().unwrap_or(false),
            })
            .collect();
        Ok(Snapshot {
            tracked: self.track_after_insert && self.insertions > 0,
            notes: self.noted.iter().filter(|noted| **noted).count() + self.blank_notes,
            ..Snapshot::new(self.name.clone(), self.pieces.clone(), fields)
        })
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
        self.written = edits.iter().map(|edit| edit.source.clone()).collect();
        if let Some(problem) = self.write_error.take() {
            return Err(problem);
        }
        if std::mem::take(&mut self.switched_before_write) {
            return Err(Problem::Switched);
        }
        if let Some((fields, noted, held)) = self.planned.take() {
            self.insertions += usize::from(!self.prepare_first);
            self.fields = fields;
            self.noted = noted;
            self.held = held;
        }
        for edit in edits {
            let (code, text) = &self.fields[self.index(&edit.id)];
            if *code != edit.expect || *text != edit.old_text {
                return Err(Problem::Changed);
            }
        }
        for edit in edits {
            self.change()?;
            if let Some(heading) = &edit.source.heading
                && self.headings.pop_if(|above| *above == heading.was).is_some()
                && !heading.now.is_empty()
            {
                self.headings.push(heading.now.clone());
            }
            let index = self.index(&edit.id);
            if edit.code.is_empty() && edit.text.is_empty() {
                self.fields.remove(index);
                self.noted.remove(index);
                self.held.remove(index);
                continue;
            }
            let (code, text) = &mut self.fields[index];
            if !edit.code_only
                && *code != edit.code
                && *text != edit.text
                && let Some((result_first, quit)) = self.split.take()
            {
                if result_first {
                    text.clone_from(&edit.text);
                } else {
                    code.clone_from(&edit.code);
                }
                if let Some(dir) = quit {
                    std::fs::write(dir.join("fields"), serde_json::to_vec(&self.fields).unwrap()).unwrap();
                    std::process::exit(73);
                }
                return Err(Problem::Word(None));
            }
            *code = edit.code.clone();
            if !edit.code_only {
                *text = edit.text.clone();
            }
        }
        if let Some(prefs) = prefs {
            self.change()?;
            self.pieces = prefs.to_vec();
        }
        if self.lose_reply {
            // The host pads the instruction and rewrites JSON whitespace.
            for edit in edits {
                let index = self.index(&edit.id);
                let code = &mut self.fields[index].0;
                *code = format!("  {}  ", code.replacen('{', "{ ", 1));
            }
            return Err(Problem::ChangeUnconfirmed);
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
        if self.undo_move {
            return Ok(());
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
        self.fail_next_read = self.fail_move_read;
        if self.interrupt == Some(0) {
            self.change()?;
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

fn run(
    document: &mut dyn Document,
    command: Command,
    style: Option<&str>,
    restyle: bool,
    fields: &mut Fields<'_>,
) -> Result<Outcome, Problem> {
    super::run(document, FieldsApp::Word, command, &Look::new(style, restyle), fields)
}

fn ask(engine: &Engine) -> impl FnMut(&FieldsRequest, Option<DocumentOptions>) -> Result<FieldsResult, Problem> + '_ {
    |request, options| {
        engine
            .document_fields_with_options(request, options, &Cancellation::default(), &mut |_, _| ())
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
        super::run(
            paper,
            FieldsApp::Libreoffice,
            Command::Refresh,
            &Look::default(),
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
fn writer_only_adopts_the_fields_seen_before_inserting() {
    let engine = engine();
    let mut paper = Paper::new();
    paper.writer_suffix = Some("RNDabc");
    let insert = |paper: &mut Paper, command| {
        super::run(
            paper,
            FieldsApp::Libreoffice,
            command,
            &Look::new(Some("apa"), false),
            &mut ask(&engine),
        )
    };
    insert(&mut paper, Command::Insert(cite("vale2024"))).unwrap();
    paper.fields[0].0 = paper.fields[0]
        .0
        .replace("urn:ibis:", "http://zotero.org/groups/12/items/");
    let original = paper.fields.clone();
    let item = serde_json::json!({
        "id": "urn:ibis:marsh", "type": "book", "title": "Invented Patterns",
        "author": [{"family": "Marsh"}], "issued": {"date-parts": [[2017]]}
    });
    let pick = Command::InsertResolved(vec![
        serde_json::from_value(serde_json::json!({
            "identity": item["id"], "item_data": item.to_string()
        }))
        .unwrap(),
    ]);
    assert_eq!(
        insert(&mut paper, pick.clone()),
        Err(Problem::Refused("cancelled".into()))
    );
    assert_eq!(paper.fields, original);
    paper.confirm_zotero = true;
    paper.hold_after = Some(paper.reads + 1);
    assert_eq!(insert(&mut paper, pick.clone()), Err(Problem::Changed));
    assert_eq!(paper.fields, original);
    paper.hold_after = None;
    paper.insert_at = Some(0);
    insert(&mut paper, pick).unwrap();
    assert_eq!(paper.fields[0].1, "(Marsh, 2017)");
    assert_eq!(paper.fields[1].1, original[0].1);
}

#[test]
fn a_missing_reference_never_reaches_the_writer() {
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
fn an_unconfirmed_insertion_leaves_no_empty_field() {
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
    assert!(paper.fields.is_empty());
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
        Outcome {
            written: 1,
            ..Outcome::default()
        }
    );
    assert_eq!(paper.fields.len(), 2);
    assert!(paper.fields[1].0.starts_with(" ADDIN ZOTERO_ITEM CSL_CITATION {"));
    assert_eq!(paper.fields[0].1, paper.fields[1].1);
    assert!(paper.fields[1].1.contains("2024"), "{}", paper.fields[1].1);
    assert!(paper.pieces[0].1.contains("apa"));
}

#[test]
fn the_citation_the_picker_opened_on_is_replaced_where_it_stands_or_nothing_is() {
    let engine = engine();
    let mut paper = Paper::new();
    let mut first = cite("vale2024");
    first[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "41".into(),
    });
    let insert = |paper: &mut Paper, command| run(paper, command, Some("apa"), false, &mut ask(&engine));
    insert(&mut paper, Command::Insert(first)).unwrap();
    insert(&mut paper, Command::Insert(cite("vale2024"))).unwrap();
    let snapshot = paper.read().unwrap();
    let start = snapshot.fields[0].at;
    let asked = snapshot.citation_at(start).unwrap();
    assert_eq!((asked.id.as_str(), asked.style.as_deref()), ("b1", Some("apa")));
    // Between citations the picker still learns the document's style.
    assert_eq!(snapshot.offer(Some(start)), (Some(asked.clone()), Some("apa".into())));
    assert_eq!(snapshot.offer(None), (None, Some("apa".into())));
    assert_eq!(Paper::new().read().unwrap().offer(None), (None, None));
    let item = serde_json::json!({
        "id": "urn:ibis:marsh", "type": "book", "title": "Invented Patterns",
        "author": [{"family": "Marsh"}], "issued": {"date-parts": [[2017]]}
    });
    let marsh = serde_json::from_value(serde_json::json!({
        "identity": item["id"], "item_data": item.to_string()
    }))
    .unwrap();
    let change = crate::Corrected {
        asked,
        cites: vec![crate::CorrectedCite::New(marsh)],
        unsorted: false,
    };
    let offered = Some(&change.asked);
    let other = snapshot.asked(FieldsApp::Word, &snapshot.fields[1]).unwrap();
    let correct = Command::Correct(change.clone());
    assert_eq!(correct.check_picker_target(offered, offered), Ok(()));
    assert_eq!(correct.check_picker_target(offered, None), Err(Problem::Changed));
    assert_eq!(
        correct.check_picker_target(offered, Some(&other)),
        Err(Problem::Changed)
    );
    let new = Command::InsertResolved(vec![]);
    assert_eq!(new.check_picker_target(offered, None), Ok(()));
    assert_eq!(new.check_picker_target(None, offered), Err(Problem::Changed));
    let before = paper.clone();
    insert(&mut paper, Command::Correct(change.clone())).unwrap();
    assert_eq!(paper.fields.len(), 2);
    assert_eq!(paper.fields[0].1, "(Marsh, 2017)");
    assert_eq!(paper.fields[1], before.fields[1]);
    // It is no longer the one that was shown, or this is another document.
    let written = paper.fields.clone();
    let refused = |paper: &mut Paper| match insert(paper, Command::Correct(change.clone())) {
        Err(problem) => problem.insertion(),
        Ok(_) => panic!("another citation was replaced"),
    };
    let changed = ibis_core::contract::picker::WordInsertion::Refused {
        reason: ibis_core::contract::picker::WordRefusal::Changed,
    };
    assert_eq!(refused(&mut paper), changed);
    assert_eq!(paper.fields, written);
    let mut other = before.clone();
    other.name = "Another.docx".into();
    assert_eq!(refused(&mut other), changed);
    // The same citation and items no longer suffice after the code or style changed.
    let mut recoded = before.clone();
    recoded.fields[0].0 = recoded.fields[0].0.replacen('{', "{ ", 1);
    assert_ne!(recoded.fields[0].0, before.fields[0].0);
    let whole = recoded.fields.clone();
    assert_eq!(refused(&mut recoded), changed);
    assert_eq!(recoded.fields, whole);
    let mut restyled = change.clone();
    restyled.asked.style = Some("ieee".into());
    let mut original = before.clone();
    assert!(insert(&mut original, Command::Correct(restyled)).is_err());
    assert_eq!(original.fields, before.fields);
    // The person gave it other words meanwhile. Neither they nor the paper under them change.
    let mut reworded = before;
    reworded.fields[0].1 = "(VALE, 2024)".into();
    let whole = reworded.fields.clone();
    let edited = ibis_core::contract::picker::WordInsertion::Refused {
        reason: ibis_core::contract::picker::WordRefusal::Edited,
    };
    assert_eq!(refused(&mut reworded), edited);
    assert_eq!(reworded.fields, whole);
}

#[test]
fn of_two_equal_citations_only_the_one_that_was_shown_is_replaced() {
    let engine = engine();
    let mut paper = Paper::new();
    let insert = |paper: &mut Paper, command| run(paper, command, Some("apa"), false, &mut ask(&engine));
    insert(&mut paper, Command::Insert(cite("vale2024"))).unwrap();
    // Copied and pasted.
    paper.fields.push(paper.fields[0].clone());
    paper.noted.push(false);
    paper.held.push(false);
    let snapshot = paper.read().unwrap();
    let asked = |place: usize| snapshot.citation_at(snapshot.fields[place].at).unwrap();
    let change = |asked: crate::Asked| {
        let item = serde_json::json!({"id": "urn:ibis:marsh", "type": "book", "title": "Invented Patterns",
            "author": [{"family": "Marsh"}], "issued": {"date-parts": [[2017]]}});
        let marsh = serde_json::json!({"identity": item["id"], "item_data": item.to_string()});
        Command::Correct(crate::Corrected {
            asked,
            cites: vec![crate::CorrectedCite::New(serde_json::from_value(marsh).unwrap())],
            unsorted: false,
        })
    };
    let mut same = paper.clone();
    insert(&mut same, change(asked(1))).unwrap();
    let texts: Vec<_> = same.fields.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["(Vale & Øster, 2024)", "(Marsh, 2017)"]);

    // Someone cites something before both, so the numbers name others now.
    let mut moved = paper.clone();
    moved.insert_at = Some(0);
    insert(&mut moved, Command::Insert(cite("vale2024"))).unwrap();
    // Or one of the two is gone.
    let mut fewer = paper.clone();
    fewer.fields.remove(0);
    fewer.noted.remove(0);
    fewer.held.remove(0);
    for mut paper in [moved, fewer] {
        for place in 0..2 {
            let before = paper.fields.clone();
            assert!(insert(&mut paper, change(asked(place))).is_err());
            assert_eq!(paper.fields, before);
        }
    }
}

#[test]
fn a_second_word_citation_keeps_the_first_one_with_its_page_and_words() {
    let engine = engine();
    let mut original = Paper::new();
    let mut first = cite("vale2024");
    first[0].prefix = "see ".into();
    first[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "41".into(),
    });
    first[0].suffix = ", for contrast".into();
    let insert = |paper: &mut Paper, command| run(paper, command, Some("apa"), false, &mut ask(&engine));
    insert(&mut original, Command::Insert(first)).unwrap();
    let item = serde_json::json!({
        "id": "urn:ibis:marsh", "type": "book", "title": "Invented Patterns",
        "author": [{"family": "Marsh"}], "issued": {"date-parts": [[2017]]}
    });
    for at in [0, 1] {
        let mut paper = original.clone();
        paper.insert_at = Some(at);
        let reference = serde_json::from_value(serde_json::json!({
            "identity": item["id"], "item_data": item.to_string()
        }))
        .unwrap();
        insert(&mut paper, Command::InsertResolved(vec![reference])).unwrap();
        assert_eq!(paper.fields.len(), 2);
        assert_eq!(paper.fields[1 - at], original.fields[0]);
        assert_eq!(paper.fields[at].1, "(Marsh, 2017)");
    }
}

#[test]
fn the_selected_field_is_the_only_one_replaced_and_a_stale_preview_writes_nothing() {
    let engine = engine();
    let mut paper = Paper::new();
    for _ in 0..2 {
        run(
            &mut paper,
            Command::Insert(cite("vale2024")),
            Some("apa"),
            false,
            &mut ask(&engine),
        )
        .unwrap();
    }
    let before = paper.fields.clone();
    paper.selected = Some("b2".into());
    let mut late = paper.clone();
    run(
        &mut late,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    assert_eq!(&late.fields[..2], &before);
    assert_eq!(late.fields.len(), 3);
    let item = serde_json::json!({
        "id": "urn:ibis:marsh", "type": "book", "title": "Marsh",
        "author": [{"family": "Marsh"}], "issued": {"date-parts": [[2017]]}
    });
    let reference = serde_json::from_value(serde_json::json!({
        "identity": item["id"], "item_data": item.to_string()
    }))
    .unwrap();
    let pick = Command::InsertResolved(vec![reference]);
    assert_eq!(
        run(&mut paper, pick.clone(), Some("ieee"), false, &mut ask(&engine)),
        Err(Problem::Changed)
    );
    assert_eq!(paper.fields, before);
    run(&mut paper, pick, Some("apa"), false, &mut ask(&engine)).unwrap();
    assert_eq!(paper.fields.len(), 2);
    assert_eq!(paper.fields[0], before[0]);
    assert!(paper.fields[1].1.contains("Marsh"));
    assert_eq!(paper.insertions, 2);
}

#[test]
fn a_prepared_citation_before_the_first_goes_in_whole_or_not_at_all() {
    let engine = engine();
    let mut paper = Paper::new();
    paper.prepare_first = true;
    let insert = |paper: &mut Paper| {
        let command = Command::Insert(cite("vale2024"));
        run(paper, command, Some("apa"), false, &mut ask(&engine))
    };
    for count in 1..=2 {
        assert_eq!(insert(&mut paper).unwrap().written, 1);
        assert_eq!(paper.reads, count);
        assert_eq!(paper.fields.len(), count);
        assert_eq!(paper.fields[0].1, "(Vale & Øster, 2024)");
        assert!(paper.fields[0].0.contains("citationID"));
        assert_eq!(paper.insertions, 0);
    }
    let before = paper.fields.clone();
    paper.switched_before_write = true;
    assert_eq!(insert(&mut paper), Err(Problem::Switched));
    assert_eq!(paper.fields, before);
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
            Outcome {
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
    let second = run(&mut paper, Command::Bibliography, None, false, &mut ask(&engine)).unwrap_err();
    assert_eq!(second, Problem::Refused("second-bibliography".into()));
    assert!(second.sentence().contains("already has a bibliography"));
    let again = run(&mut paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(
        again,
        Outcome {
            written: 0,
            ..Outcome::default()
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
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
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
    let outcome = run(&mut paper, Command::Refresh, Some("apa"), true, &mut ask(&engine)).unwrap();
    assert!(matches!(outcome, Outcome { warning: Some(ref message), .. } if message.contains("1 stayed")));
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

#[test]
fn a_pair_read_back_with_its_mark_outweighs_a_lost_reply() {
    let engine = engine();
    let mut pair = cite("vale2024");
    pair.extend(cite("muller2019"));
    for held in [false, true] {
        let mut paper = Paper::new();
        paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
        paper.lose_reply = true;
        paper.hold_after = held.then_some(2);
        let answer = run(
            &mut paper,
            Command::Insert(pair.clone()),
            Some("apa"),
            false,
            &mut ask(&engine),
        );
        assert_eq!(paper.fields.len(), 1);
        let words = &paper.fields[0].1;
        assert!(words.contains("Vale") && words.contains("Müller"), "{words}");
        if held {
            assert!(matches!(answer, Err(Problem::ChangeUnconfirmed)));
        } else {
            assert_eq!(answer.unwrap().written, 1);
        }
    }
}

#[test]
fn undo_returns_a_citation_to_the_text_only_while_its_note_is_bare() {
    let engine = engine();
    let mut paper = body_citations(&engine);
    let before = paper.fields.clone();
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    run(&mut paper, Command::Refresh, NOTES, true, &mut ask(&engine)).unwrap();
    assert_eq!(paper.noted, [true, true]);
    let now = paper.read().unwrap();
    let another = ibis_core::contract::Fingerprint::of_bytes(b"another change");
    assert_eq!(
        paper.take_back(&now, UndoTarget::Style(&another), &mut ask(&engine)),
        Err(Problem::Changed)
    );
    assert_eq!(paper.read().unwrap(), now);
    paper.prose.insert("n1.1".into(), "Other words".into());
    let left = run(&mut paper, Command::Undo, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(left.written, 0);
    assert!(left.warning.as_deref().unwrap().contains("Vale"));
    assert_eq!(paper.noted, [true, true]);
    paper.prose.clear();
    run(&mut paper, Command::Undo, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(paper.noted, [false, false]);
    assert_eq!(paper.fields, before);
}

fn body_citations(engine: &Engine) -> Paper {
    let mut paper = Paper::new();
    for _ in 0..2 {
        run(
            &mut paper,
            Command::Insert(cite("vale2024")),
            Some("apa"),
            false,
            &mut ask(engine),
        )
        .unwrap();
    }
    paper
}

/// Two citations and a bibliography in the text, in APA.
fn cited(engine: &Engine) -> Paper {
    let mut paper = body_citations(engine);
    run(&mut paper, Command::Bibliography, Some("apa"), false, &mut ask(engine)).unwrap();
    paper
}

fn restyle_in_window(
    paper: &mut Paper,
    path: &Path,
    style: &str,
    fields: &mut Fields<'_>,
) -> Result<(Outcome, Option<StyleUndo>), Problem> {
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    restyle(paper, path, style, fields)
}

const SAVED_PAPER: &str = "/Papers/Invented.docx";

#[test]
fn undo_restores_the_formatted_bibliography() {
    let engine = engine();
    let mut paper = cited(&engine);
    let original = paper.written.iter().find(|e| e.code.contains("ZOTERO_BIBL ")).unwrap();
    let paragraphs = original.paragraphs.clone();
    assert!(paragraphs.iter().flatten().any(|r| r.italic));
    let before = paper.fields.clone();
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    let first = paper.read().unwrap().fields.remove(0);
    let change = Command::Revise(first, crate::FieldSet::Citation(cite("muller2019")));
    run(&mut paper, change, None, false, &mut ask(&engine)).unwrap();
    assert_ne!(paper.fields.last(), before.last());
    run(&mut paper, Command::Undo, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(paper.fields, before);
    let restored = paper.written.iter().find(|e| e.code.contains("ZOTERO_BIBL ")).unwrap();
    assert_eq!(restored.paragraphs, paragraphs);
}

#[test]
fn taking_back_a_later_edit_leaves_the_earlier_style_and_insertion_undoable() {
    let engine = engine();
    let mut paper = Paper::new();
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    let mut ask = ask(&engine);
    let mut pair = cite("vale2024");
    pair.extend(cite("muller2019"));
    run(&mut paper, Command::Insert(pair), Some("apa"), false, &mut ask).unwrap();
    let apa = paper.fields.clone();
    let (_, offer) = restyle(&mut paper, Path::new(SAVED_PAPER), "ieee", &mut ask).unwrap();
    let numbered = paper.fields.clone();
    run(&mut paper, Command::Refresh, NOTES, true, &mut ask).unwrap();
    run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
    assert_eq!(paper.fields, numbered);
    offer.unwrap().apply(&mut paper, &mut ask).unwrap();
    assert_eq!(paper.fields, apa);
    run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
    assert!(paper.fields.is_empty());
    let nothing = run(&mut paper, Command::Undo, None, false, &mut ask).unwrap_err();
    assert_eq!(nothing.sentence(), "There’s nothing to undo.");
}

#[test]
fn a_citation_taken_back_leaves_no_words_in_the_record() {
    let engine = engine();
    for app in [FieldsApp::Word, FieldsApp::Libreoffice, FieldsApp::GoogleDocs] {
        let mut paper = Paper::new();
        let folder = std::sync::Arc::new(tempfile::tempdir().unwrap());
        paper.book = Some(folder.clone());
        paper.app = Some(app);
        let kept = || {
            let files = std::fs::read_dir(folder.path().join("logbook")).unwrap();
            let files = files.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap());
            files
                .filter(|text| text.contains("Vale") || text.contains("Müller"))
                .count()
        };
        let mut ask = ask(&engine);
        for key in ["vale2024", "muller2019"] {
            run(&mut paper, Command::Insert(cite(key)), Some("apa"), false, &mut ask).unwrap();
        }
        assert_eq!(kept(), 2, "{app:?}");
        run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
        assert_eq!((paper.fields.len(), kept()), (1, 1), "{app:?}");
        // The first one can still be taken back, and then goes too.
        run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
        assert_eq!((paper.fields.len(), kept()), (0, 0), "{app:?}");
    }
}

#[test]
fn the_heading_ibis_wrote_follows_its_list() {
    let engine = engine();
    let mut paper = Paper::new();
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    let mut ask = ask(&engine);
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask,
    )
    .unwrap();
    run(&mut paper, Command::Bibliography, None, false, &mut ask).unwrap();
    assert_eq!(paper.headings, ["References"]);
    run(
        &mut paper,
        Command::Refresh,
        Some("modern-language-association"),
        true,
        &mut ask,
    )
    .unwrap();
    assert_eq!(paper.headings, ["Works Cited"]);
    run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
    assert_eq!(paper.headings, ["References"]);
    // Words the person put there are theirs.
    paper.headings = vec!["Sources".into()];
    run(
        &mut paper,
        Command::Refresh,
        Some("modern-language-association"),
        true,
        &mut ask,
    )
    .unwrap();
    run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
    assert_eq!(paper.headings, ["Sources"]);
    paper.headings = vec!["References".into()];
    run(&mut paper, Command::Undo, None, false, &mut ask).unwrap();
    assert!(paper.headings.is_empty());
    assert_eq!(paper.fields.len(), 1);
}

#[test]
fn restore_style_reformats_the_live_body_citations_once_more() {
    let engine = engine();
    let mut paper = body_citations(&engine);
    let original = paper.fields.clone();
    let (_, offer) = restyle_in_window(&mut paper, Path::new(SAVED_PAPER), "ieee", &mut ask(&engine)).unwrap();
    let changed = paper.fields.clone();
    assert_ne!(changed[0].1, original[0].1);
    let mut requests = 0;
    offer
        .unwrap()
        .apply(&mut paper, &mut |request, _| {
            requests += 1;
            assert_eq!(request.style.as_deref(), Some("apa"));
            assert_eq!(request.confirmed_word_style().as_deref(), Some("ieee"));
            assert!(!request.current_library && !request.adopt_zotero);
            assert!(request.fields.iter().all(|field| field.set.is_none()));
            assert_eq!(request.fields[0].text, changed[0].1);
            ask(&engine)(request, None)
        })
        .unwrap();
    assert_eq!(requests, 1);
    for (field, before) in paper.fields.iter().zip(&original) {
        assert_eq!(field.1, before.1);
    }
    let now = paper.read().unwrap();
    assert_eq!(
        Field::document_style(
            FieldsApp::Word,
            now.prefs.as_deref(),
            now.fields.iter().map(|field| field.code.as_str())
        )
        .as_deref(),
        Some("apa")
    );
    assert_eq!(paper.written.len(), 2);
}

#[test]
fn restore_style_is_not_offered_when_the_conversion_cannot_be_verified() {
    let engine = engine();
    let paper = body_citations(&engine);
    for risk in [
        "same",
        "tracked",
        "held",
        "edited",
        "anchor",
        "notes",
        "mixed",
        "bibliography",
        "raised",
        "post-write",
    ] {
        let mut paper = paper.clone();
        let style = match risk {
            "same" => "apa",
            "notes" => "chicago-notes-bibliography",
            "raised" => "nature",
            _ => "ieee",
        };
        match risk {
            "tracked" => paper.track_after_insert = true,
            "held" => paper.held[0] = true,
            "edited" => paper.fields[0].1.push_str(" by hand"),
            "anchor" => paper.protected_range = true,
            "bibliography" => paper = cited(&engine),
            "mixed" => paper.fields[0].0 = paper.fields[0].0.replace(r#""style":"apa""#, r#""style":"ieee""#),
            "post-write" => paper.meddle_after = Some(paper.reads + 2),
            _ => {}
        }
        let (_, offer) = restyle_in_window(&mut paper, Path::new(SAVED_PAPER), style, &mut ask(&engine)).unwrap();
        assert!(offer.is_none(), "{risk}");
    }
}

#[test]
fn restore_style_rechecks_the_window_fields_and_protections_before_writing() {
    let engine = engine();
    let paper = body_citations(&engine);
    for risk in [
        "window",
        "typed",
        "code",
        "preferences",
        "note",
        "tracked",
        "locked",
        "held-late",
        "formatter",
    ] {
        let mut paper = paper.clone();
        let (_, offer) = restyle_in_window(&mut paper, Path::new(SAVED_PAPER), "ieee", &mut ask(&engine)).unwrap();
        paper.written.clear();
        match risk {
            "window" => paper.switched = true,
            "typed" => paper.fields[0].1.push_str(" typed since"),
            "code" => {
                let code = &mut paper.fields[1].0;
                *code = code.replacen("Lanterns", "Different title", 1);
                assert!(code.contains("Different title"));
            }
            "preferences" => paper.pieces[0].1.push(' '),
            "note" => paper.blank_notes += 1,
            "tracked" => paper.track_after_insert = true,
            "locked" => paper.protected_range = true,
            "held-late" => paper.hold_after = Some(paper.reads + 1),
            _ => {}
        }
        let before = paper.clone();
        let result = offer.unwrap().apply(&mut paper, &mut |request, _| {
            if risk == "formatter" {
                Err(Problem::Engine)
            } else {
                ask(&engine)(request, None)
            }
        });
        assert!(result.is_err(), "{risk}");
        assert!(paper.written.is_empty(), "{risk}");
        assert_eq!(paper.pieces, before.pieces);
        assert_eq!(paper.fields, before.fields);
        assert_eq!(paper.noted, before.noted);
    }
}

#[test]
fn restore_style_path_mismatch_withdraws_only_the_offer() {
    let engine = engine();
    let mut paper = body_citations(&engine);
    let before = paper.fields.clone();
    let (_, offer) = restyle_in_window(
        &mut paper,
        Path::new("/Elsewhere/Invented.docx"),
        "ieee",
        &mut ask(&engine),
    )
    .unwrap();
    assert!(offer.is_none());
    assert_ne!(paper.fields[0].1, before[0].1);
    assert_eq!(paper.written.len(), 2);
}

#[test]
fn restore_style_refuses_formatted_plans_both_at_the_offer_and_the_click() {
    let engine = engine();
    for attempt in [1, 2] {
        for indent in [false, true] {
            let mut paper = body_citations(&engine);
            let mut returns = 0;
            let mut format = |request: &FieldsRequest, _: Option<DocumentOptions>| {
                let mut result = ask(&engine)(request, None)?;
                if request.style.as_deref() == Some("apa")
                    && let FieldsResult::Refreshed(answer) = &mut result
                {
                    returns += 1;
                    if returns == attempt {
                        let last = answer.edits.last_mut().unwrap();
                        if indent {
                            last.indent = Some(FieldIndent {
                                left_points: 36,
                                first_line_points: -36,
                            });
                        } else {
                            last.paragraphs[0][0].italic = true;
                        }
                    }
                }
                Ok(result)
            };
            let (_, offer) = restyle_in_window(&mut paper, Path::new(SAVED_PAPER), "ieee", &mut format).unwrap();
            if attempt == 1 {
                assert!(offer.is_none());
            } else {
                paper.written.clear();
                assert_eq!(offer.unwrap().apply(&mut paper, &mut format), Err(Problem::Changed));
                assert!(paper.written.is_empty());
            }
            assert_eq!(returns, attempt);
        }
    }
}

#[test]
fn restore_style_reports_a_stopped_or_unconfirmed_batch() {
    let engine = engine();
    for stop in [1, 2, 3] {
        let mut paper = body_citations(&engine);
        let (_, offer) = restyle_in_window(&mut paper, Path::new(SAVED_PAPER), "ieee", &mut ask(&engine)).unwrap();
        if stop == 3 {
            // Word reports success, but the final read no longer matches.
            paper.meddle_after = Some(paper.reads + 2);
        } else {
            paper.stops_after = Some(stop);
        }
        assert_eq!(
            offer.unwrap().apply(&mut paper, &mut ask(&engine)),
            Err(Problem::Halfway)
        );
    }
}

const NOTES: Option<&str> = Some("chicago-notes-bibliography");
/// More places to stop than a small restyle has.
const MOST_STOPS: usize = 50;

#[test]
fn a_citation_first_held_on_the_final_read_stops_the_write() {
    let engine = engine();
    let mut paper = cited(&engine);
    let before = paper.fields.clone();
    let prefs = paper.pieces.clone();
    paper.written.clear();
    paper.hold_after = Some(paper.reads + 1);
    let restyle = |paper: &mut Paper| run(paper, Command::Refresh, Some("nature"), true, &mut ask(&engine));
    assert_eq!(restyle(&mut paper), Err(Problem::Changed));
    assert!(paper.written.is_empty());
    assert_eq!(paper.fields, before);
    assert_eq!(paper.pieces, prefs);

    // On retry the engine knows to leave this result alone and can restyle the other one.
    let result = restyle(&mut paper).unwrap();
    assert!(matches!(result, Outcome { held: 1, .. }));
    assert_eq!(paper.fields[0].1, before[0].1);
    assert_ne!(paper.fields[1].1, before[1].1);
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
        let result = run(&mut paper, Command::Refresh, NOTES, true, &mut |request, _| {
            if left == 0 {
                return Err(Problem::Engine);
            }
            left -= 1;
            working(request, None)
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
fn an_interrupted_move_finishes_without_losing_a_comment_or_copying_a_citation() {
    let engine = engine();
    for from_notes in [false, true] {
        let mut original = cited(&engine);
        if from_notes {
            run(&mut original, Command::Refresh, NOTES, true, &mut ask(&engine)).unwrap();
        }
        let style = if from_notes { Some("apa") } else { NOTES };
        for comment in [false, true] {
            original.held[0] = comment;
            let mut target = original.clone();
            run(&mut target, Command::Refresh, style, true, &mut ask(&engine)).unwrap();
            let moves = if comment { 1 } else { 2 };
            assert_eq!(
                target.noted,
                [if comment { from_notes } else { !from_notes }, !from_notes, false]
            );
            for stop in 0..=moves + target.written.len() + 1 {
                let mut paper = original.clone();
                paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
                paper.interrupt = Some(stop);
                paper.fail_move_read = stop == moves + target.written.len() + 1;
                paper.lose_reply = paper.fail_move_read;
                let result = run(&mut paper, Command::Refresh, style, true, &mut ask(&engine));
                if stop == 0 {
                    assert!(result.is_err());
                    assert_eq!(paper.read().unwrap(), original.read().unwrap());
                    continue;
                }
                assert!(result.is_ok(), "{from_notes} {comment} stop {stop}: {result:?}");
                let after = paper.read().unwrap();
                assert_eq!(after.style(FieldsApp::Word).as_deref(), style);
                assert_eq!(paper.noted, target.noted);
                assert_eq!(paper.fields.len(), target.fields.len());
                for (field, (code, text)) in after.fields.iter().zip(&target.fields) {
                    assert!(field.shows(code, text), "stop {stop} {}", field.id);
                }
                if comment {
                    assert_eq!(paper.fields[0], original.fields[0]);
                }
            }
        }
    }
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
    // The exact old words, restored by Undo, are in the wrong story.
    let mut paper = cited(&engine);
    paper.undo_move = true;
    let before = paper.read().unwrap();
    assert_eq!(restyle(&mut paper), Err(Problem::Halfway));
    assert_eq!(paper.read().unwrap(), before);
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
        heading: None,
        remove_note: false,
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
    assert!(matches!(done, Outcome { unresolved: None, .. }), "{done:?}");
    assert_eq!(paper.fields[0], link);
    assert_eq!(paper.fields.len(), citations + 1);
}

#[test]
fn a_citation_is_formatted_once_at_the_measured_place() {
    let engine = engine();
    let count_insert = |paper: &mut Paper, cites: Vec<FieldCite>, style: Option<&str>| {
        let mut asks = 0;
        let mut set_asks = 0;
        let mut working = ask(&engine);
        let result = run(paper, Command::Insert(cites), style, false, &mut |request, _| {
            asks += 1;
            if request.fields.iter().any(|field| field.set.is_some()) {
                set_asks += 1;
            }
            working(request, None)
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
    assert_eq!(asks, 1);

    // In a footnote (note style).
    let mut footnote = Paper::new();
    let (result, asks, _) = count_insert(&mut footnote, cite("vale2024"), NOTES);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(asks, 1);
    assert_eq!(footnote.noted, [true]);

    // With a bibliography field after it.
    let mut before_bib = cited(&engine);
    before_bib.insert_at = Some(2);
    let (result, asks, _) = count_insert(&mut before_bib, cite("muller2019"), Some("apa"));
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(asks, 1);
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
    held.hold_after = Some(held.reads + 1);
    let (result, asks, _) = count_insert(&mut held, cite("muller2019"), Some("apa"));
    assert!(matches!(result, Ok(Outcome { held: 1, .. })), "{result:?}");
    assert_eq!(asks, 1);

    // A locator the style would omit still stops insertion.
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
    assert_eq!(set_asks, 1);
    assert_eq!(asks, 1);
}

/// Carries the steps out for an app that can only ask.
fn by_steps(paper: &mut Paper, start: serde_json::Value, engine: &Engine) -> (serde_json::Value, usize) {
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let exchanges = Exchanges::new(paper.settings().or_else(|| Some(dir.path().join("settings.json"))));
    let mut message = json!({ "start": start });
    let mut projected = None;
    for steps in 0.. {
        let answer = exchanges
            .turn(serde_json::from_value(message).unwrap(), &mut ask(engine))
            .unwrap();
        let mut answer = serde_json::to_value(answer).unwrap();
        let Some(step) = answer.get_mut("step").map(Value::take) else {
            return (answer, steps);
        };
        let list = |key: &str| serde_json::from_value::<Vec<String>>(step[key].clone()).unwrap();
        let did = match step["do"].as_str().unwrap() {
            "read" => projected.as_mut().unwrap_or(&mut *paper).read().map(
                |now| json!({ "prefs": now.prefs, "fields": now.fields, "notes": now.notes, "tracked": now.tracked }),
            ),
            "project" => projected
                .insert(paper.clone())
                .preview(serde_json::from_value(step["insert"].clone()).unwrap())
                .map(Value::from),
            "write" => {
                let prefs = step["prefs"].as_str().map(pref_pieces);
                if let Some(next) = projected.take() {
                    *paper = next;
                }
                let now = paper.clone().read().unwrap();
                let edits: Vec<FieldEdit> = serde_json::from_value(step["edits"].clone()).unwrap();
                let old = |id: &str| now.fields.iter().find(|field| field.id == id).unwrap();
                let edits: Vec<_> = edits.iter().map(|edit| Edit::new(edit, &old(&edit.id).text)).collect();
                paper.write(prefs.as_deref(), &edits).map(Value::from)
            }
            "places" => paper
                .places(step["notes"] == true, &list("ids"))
                .map(|places| json!(places)),
            "convert" => paper
                .convert(&serde_json::from_value::<Vec<MoveStep>>(step["steps"].clone()).unwrap())
                .map(Value::from),
            step => panic!("{step}"),
        };
        let said = match did {
            Ok(value) => json!({ "did": value }),
            Err(Problem::Changed) => json!({ "failed": "changed" }),
            Err(_) => json!({ "failed": "failed" }),
        };
        message = json!({ "said": [answer["turn"], said] });
    }
    unreachable!()
}

#[test]
fn an_app_that_can_only_ask_writes_what_word_itself_writes() {
    use serde_json::json;
    let engine = engine();
    let mut paper = Paper::new();
    let reference = serde_json::to_value(cite("vale2024")).unwrap();
    let start = json!({ "app": "word", "command": { "insert": reference }, "look": { "style": "apa" } });
    let (done, _) = by_steps(&mut paper, start.clone(), &engine);
    assert_eq!(done["done"]["written"], 1, "{done}");
    by_steps(&mut paper, start, &engine);
    by_steps(&mut paper, json!({ "app": "word", "command": "bibliography" }), &engine);

    // A style with notes moves both citations, and the answer to that is one plan.
    let mut direct = paper.clone();
    run(&mut direct, Command::Refresh, NOTES, true, &mut ask(&engine)).unwrap();
    let notes = json!({ "app": "word", "command": "refresh", "look": { "style": NOTES, "restyle": true } });
    let (done, steps) = by_steps(&mut paper, notes, &engine);
    assert_eq!(steps, 6, "read, places, convert, read, write, read back: {done}");
    assert_eq!(paper.fields, direct.fields);
    assert_eq!(paper.noted, [true, true, false]);

    let (list, _) = by_steps(&mut paper, json!({ "app": "word" }), &engine);
    assert_eq!(list["entries"]["entries"].as_array().unwrap().len(), 1, "{list}");
}

#[test]
fn an_app_hears_why_nothing_or_only_a_part_was_written() {
    use serde_json::json;
    const CHILD: &str = "IBIS_TEST_WORD_STOP";
    let engine = engine();
    let mut start = Paper::new();
    start.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    run(
        &mut start,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask(&engine),
    )
    .unwrap();
    let child = std::env::var_os(CHILD).map(std::path::PathBuf::from);
    if let Some(dir) = &child {
        assert!(dir.join(".ibis-test-profile").is_file());
        (start.fields, start.pieces) = serde_json::from_slice(&std::fs::read(dir.join("before")).unwrap()).unwrap();
    }
    let first = start.read().unwrap().fields.remove(0);
    let revise = Command::Revise(first, crate::FieldSet::Citation(cite("muller2019")));
    for (host, result_first) in [("Windows", false), ("Mac", true), ("pane", false)] {
        if child.is_some() && std::env::var("IBIS_TEST_HOST").unwrap() != host {
            continue;
        }
        for quit in [false, true] {
            let mut paper = start.clone();
            paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
            let act = |paper: &mut Paper, command: Command| {
                if host == "pane" {
                    let (answer, _) = by_steps(paper, json!({"app":"word","command":command}), &engine);
                    if answer["stopped"]["why"] == "halfway" {
                        Err(Problem::Halfway)
                    } else if answer.get("done").is_some() {
                        Ok(())
                    } else {
                        Err(Problem::Changed)
                    }
                } else {
                    run(paper, command, None, false, &mut ask(&engine)).map(drop)
                }
            };
            if quit {
                let dir = paper.book.as_ref().unwrap().path();
                crate::test_support::mark_test_profile(dir).unwrap();
                let before = serde_json::to_vec(&(&start.fields, &start.pieces)).unwrap();
                std::fs::write(dir.join("before"), before).unwrap();
                let home = crate::test_support::TestHome::new().unwrap();
                let result = home
                    .command(std::env::current_exe().unwrap())
                    .args(["--exact", std::thread::current().name().unwrap()])
                    .env(CHILD, dir)
                    .env("IBIS_TEST_HOST", host)
                    .env("TMPDIR", home.path())
                    .env("TMP", home.path())
                    .output()
                    .unwrap();
                assert_eq!(result.status.code(), Some(73), "{result:?}");
                paper.fields = serde_json::from_slice(&std::fs::read(dir.join("fields")).unwrap()).unwrap();
                // Expire just this permit, leaving other tests' clocks alone.
                let book = crate::logbook::Logbook::beside(&paper.settings().unwrap());
                let mut record = book.all().pop().unwrap();
                assert!(book.is_open());
                record.at = 0;
                let open = std::fs::read_dir(book.dir())
                    .unwrap()
                    .flatten()
                    .find(|e| e.file_name().to_string_lossy().starts_with("open-"))
                    .unwrap();
                std::fs::write(open.path(), serde_json::to_string(&record).unwrap() + "\n").unwrap();
            } else {
                paper.split = Some((result_first, child.clone()));
                assert!(act(&mut paper, revise.clone()).is_err());
                assert!(child.is_none(), "{host} did not stop between writes");
            }
            assert_eq!(paper.fields[0].0 == start.fields[0].0, result_first);
            assert_ne!(paper.fields[0].1 == start.fields[0].1, result_first);
            assert_eq!(
                act(&mut paper, Command::Refresh),
                Err(Problem::Halfway),
                "{host} {quit}"
            );
            let mut typed = paper.clone();
            typed.fields[0].1.push_str(" my words");
            let theirs = typed.fields.clone();
            let _ = act(&mut typed, Command::Undo);
            assert_eq!(typed.fields, theirs);
            act(&mut paper, Command::Undo).unwrap();
            assert_eq!(paper.fields, start.fields);
        }
    }
    let mut paper = cited(&engine);
    let missing = json!({ "app": "word", "command": { "insert": cite("nobody1900") } });
    let before = paper.fields.clone();
    let (stopped, _) = by_steps(&mut paper, missing, &engine);
    assert_eq!(stopped["stopped"]["why"], "refused", "{stopped}");
    assert_eq!(stopped["stopped"]["reason"], "reference", "{stopped}");
    assert_eq!(paper.fields, before);

    let notes = json!({ "app": "word", "command": "refresh", "look": { "style": NOTES, "restyle": true } });
    paper.stops_after = Some(1);
    let (stopped, _) = by_steps(&mut paper, notes, &engine);
    assert_eq!(stopped["stopped"]["why"], "halfway", "{stopped}");

    // An answer to a question nobody asked, as after a restart, is no answer.
    let stray = serde_json::from_value(json!({ "said": [7, { "did": null }] })).unwrap();
    assert!(Exchanges::default().turn(stray, &mut ask(&engine)).is_none());
}

#[test]
fn word_typing_after_return_stays_after_the_opening_in_body_and_notes() {
    for story in ["", "n1", "e2"] {
        let edge = |prefix: &str| word_edge(story, prefix);
        let start = edge("An ");
        let end = edge("An atlas");
        let insert = |text: &str, left| {
            let mut text = text.to_owned();
            let at = end.locate(left, |p| {
                let i = p.position as usize;
                Ok((edge(text.get(..i).ok_or(Problem::Changed)?), i))
            })?;
            text.insert_str(at, "[1]");
            Ok::<_, Problem>(text)
        };
        assert_eq!(insert("An atlas", None).unwrap(), "An atlas[1]");
        assert_eq!(insert("An atlas typed here.", None).unwrap(), "An atlas[1] typed here.");
        assert_eq!(
            insert("An atlas remains.", Some(&start)).unwrap(),
            "An atlas[1] remains."
        );
        assert_eq!(insert("An replacement.", Some(&start)).unwrap(), "An [1]replacement.");
        assert_eq!(insert("No atlas", Some(&start)), Err(Problem::Changed));
        for now in [
            InsertionPoint {
                enclosing: 1,
                ..end.clone()
            },
            InsertionPoint {
                story: "n9".into(),
                ..end.clone()
            },
            InsertionPoint {
                prior: 1,
                ..end.clone()
            },
        ] {
            assert_eq!(end.locate(None, |_| Ok((now.clone(), ()))), Err(Problem::Changed));
        }
        assert_eq!(
            end.locate(Some(&start), |_| Err::<(_, ()), _>(Problem::Switched)),
            Err(Problem::Switched)
        );
    }
}

#[test]
fn word_typing_in_a_note_never_creates_a_nested_note() {
    let mut page = Snapshot::new("Rain".into(), vec![], vec![]);
    page.notes = 1;
    page.fields = ["b1", "n1.1", "n1.2", "b2"]
        .into_iter()
        .zip([1, 7, 7, 12])
        .map(|(id, at)| DocField {
            id: id.into(),
            at,
            ..Default::default()
        })
        .collect();
    for footnote in [true, false] {
        let mut insert = Insertion::Citation {
            code: PLACEHOLDER.into(),
            footnote,
            raised: false,
        };
        let (next, id) = page.project_insertion(&mut insert, 44, 0, Some(("n1", 7, 1))).unwrap();
        assert!(matches!(insert, Insertion::Citation { footnote: false, .. }));
        assert_eq!(next.notes, 1);
        assert_eq!(next.fields[2].id, id);
        assert_eq!(next.fields[2].note, 1);
    }
}

#[test]
fn with_history_off_undo_of_a_citation_is_in_memory_alone() {
    let engine = engine();
    let mut ask = ask(&engine);
    for restarted in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let mut paper = Paper::new();
        std::fs::write(
            folder.path().join("settings.json"),
            r#"{"schema_version":2,"recent_citations":false}"#,
        )
        .unwrap();
        crate::recents::clear_disabled(&folder.path().join("settings.json")).unwrap();
        paper.book = Some(std::sync::Arc::new(folder));
        let settings = paper.settings().unwrap();
        run(
            &mut paper,
            Command::Insert(cite("vale2024")),
            Some("apa"),
            false,
            &mut ask,
        )
        .unwrap();
        let written = paper.fields[0].1.clone();
        for file in std::fs::read_dir(settings.with_file_name("logbook")).unwrap() {
            let path = file.unwrap().path();
            if path.is_file() {
                assert!(!std::fs::read_to_string(path).unwrap().contains(&written));
            }
        }
        if restarted {
            crate::logbook::held::end();
        }
        let offered = paper.read().unwrap().undo_offer(&settings);
        assert_eq!(offered.is_none(), restarted);
        if let Some(offered) = offered {
            run(&mut paper, Command::UndoOffered(offered), None, false, &mut ask).unwrap();
            assert!(paper.fields.is_empty());
        }
    }
}

#[test]
fn word_picker_undo_is_bound_to_one_unchanged_logbook_entry() {
    let engine = engine();
    let mut ask = ask(&engine);
    let mut paper = Paper::new();
    paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
    let settings = paper.settings().unwrap();
    let offer = |p: &mut Paper| p.read().unwrap().undo_offer(&settings);
    assert_eq!(offer(&mut paper), None);
    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask,
    )
    .unwrap();
    let offered = offer(&mut paper).unwrap();
    let undo = || Command::UndoOffered(offered.clone());
    let mut other = Paper::new();
    other.book = paper.book.clone();
    other.name = "Other.docx".into();
    run(
        &mut other,
        Command::Insert(cite("muller2019")),
        Some("apa"),
        false,
        &mut ask,
    )
    .unwrap();
    for mut changed in [other, paper.clone()] {
        if changed.name == paper.name {
            changed.fields[0].1.push_str(" by hand");
            assert_eq!(offer(&mut changed), None);
        }
        let kept = changed.fields.clone();
        assert_eq!(run(&mut changed, undo(), None, false, &mut ask), Err(Problem::Changed));
        assert_eq!(changed.fields, kept);
    }
    let result = run(&mut paper, undo(), None, false, &mut ask).unwrap();
    assert!(result.written > 0);
    assert!(result.warning.unwrap().contains("Took back"));
    assert!(paper.fields.is_empty());
    assert_eq!(offer(&mut paper), None);

    run(
        &mut paper,
        Command::Insert(cite("vale2024")),
        Some("apa"),
        false,
        &mut ask,
    )
    .unwrap();
    let first = offer(&mut paper).unwrap();
    run(&mut paper, Command::Insert(cite("muller2019")), None, false, &mut ask).unwrap();
    let latest = offer(&mut paper).unwrap();
    assert_ne!(first, latest);
    let kept = paper.fields.clone();
    assert_eq!(
        run(&mut paper, Command::UndoOffered(first), None, false, &mut ask),
        Err(Problem::Changed)
    );
    assert_eq!(paper.fields, kept);
    assert_eq!(offer(&mut paper), Some(latest));
}

#[test]
fn interrupted_word_undo_after_moving_notes_reports_halfway_and_keeps_the_record_open() {
    use crate::logbook::{Logbook, State};

    let engine = engine();
    let mut fields = ask(&engine);
    for fail_read in [true, false] {
        let mut paper = cited(&engine);
        paper.book = Some(std::sync::Arc::new(tempfile::tempdir().unwrap()));
        let settings = paper.settings().unwrap();
        run(&mut paper, Command::Refresh, NOTES, true, &mut fields).unwrap();
        assert_eq!(paper.noted, [true, true, false]);
        run(&mut paper, Command::Refresh, Some("apa"), true, &mut fields).unwrap();
        assert_eq!(paper.noted, [false, false, false]);
        let offered = paper.read().unwrap().undo_offer(&settings).unwrap();
        let prefs = paper.pieces.clone();

        paper.fail_move_read = fail_read;
        paper.switched_before_write = !fail_read;
        assert_eq!(
            run(
                &mut paper,
                Command::UndoOffered(offered.clone()),
                None,
                false,
                &mut fields
            ),
            Err(Problem::Halfway)
        );
        assert_eq!(paper.noted, [true, true, false]);
        assert_eq!(paper.pieces, prefs);
        let record = Logbook::beside(&settings).record(&offered).unwrap();
        assert!(record.states.iter().flatten().any(|state| *state == State::TakingBack));
    }
}

fn word_edge(story: &str, prefix: &str) -> InsertionPoint {
    InsertionPoint {
        story: story.into(),
        position: prefix.len() as i64,
        before: prefix.into(),
        enclosing: 0,
        prior: 0,
    }
}

#[test]
fn word_return_distinguishes_typing_from_a_move() {
    let cursor = |prefix, length, selected: bool| {
        let point = word_edge("", prefix);
        let left = selected.then(|| word_edge("", "ab"));
        let start = left.as_ref().map_or(point.position, |p| p.position);
        WordCursor {
            start,
            point,
            left,
            length,
        }
    };
    for (before, length, expected) in [
        ("ab", 8, Some(2)),
        ("ax", 8, None),
        ("abXY", 10, Some(2)),
        ("axXY", 10, None),
        ("abcde", 8, Some(5)),
        ("abcXY", 10, None),
        ("a", 7, None),
    ] {
        let live = cursor(before, length, false);
        let chosen = cursor("ab", 8, false).resolve(live);
        assert_eq!(chosen.ok().map(|c| c.point.position), expected, "{before}");
    }
    let collapsed = cursor("abcde", 8, true).resolve(cursor("abcde", 8, false)).unwrap();
    assert_eq!(collapsed.point.position, 5);
    for replacement in ["abX", "abXYZ", "ablonger"] {
        let live = cursor(replacement, replacement.len() as i64 + 3, false);
        let chosen = cursor("abcde", 8, true).resolve(live).unwrap();
        assert_eq!(chosen.point.position, 2);
    }
    let mut note = cursor("ab", 8, false);
    note.point.story = "n1".into();
    assert!(cursor("ab", 8, false).resolve(note).is_err());
}

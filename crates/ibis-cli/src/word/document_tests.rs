#![allow(clippy::unwrap_used)]

use super::*;
use ibis_engine::request::ItemSelector;
use ibis_engine::{Cancellation, Engine};
use std::path::Path;

/// A stand-in for Word: fields in the text only, written in place.
#[derive(Default)]
struct Paper {
    name: String,
    pieces: Vec<(String, String)>,
    fields: Vec<(String, String)>,
    /// Something changes the document after this many reads.
    meddle_after: Option<usize>,
    reads: usize,
}

impl Paper {
    fn new() -> Self {
        Self {
            name: "Invented.docx".to_owned(),
            ..Self::default()
        }
    }
}

impl Document for Paper {
    fn read(&mut self) -> Result<Snapshot, Problem> {
        self.reads += 1;
        if self.meddle_after.is_some_and(|after| self.reads > after) {
            self.fields
                .push((" ADDIN ZOTERO_ITEM CSL_CITATION {} ".to_owned(), "typed".to_owned()));
            self.meddle_after = None;
        }
        let fields = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, (code, text))| DocField {
                id: format!("b{}", index + 1),
                at: index as i64,
                note: 0,
                code: code.clone(),
                text: text.clone(),
            })
            .collect();
        Ok(Snapshot::new(self.name.clone(), self.pieces.clone(), fields))
    }

    fn placeholder(&mut self, code: &str, footnote: bool) -> Result<String, Problem> {
        assert!(!footnote, "APA writes in the text");
        self.fields.push((code.to_owned(), String::new()));
        Ok(format!("b{}", self.fields.len()))
    }

    fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem> {
        let index: usize = id[1..].parse::<usize>().unwrap() - 1;
        if self
            .fields
            .get(index)
            .is_some_and(|(now, text)| now == code && text.is_empty())
        {
            self.fields.remove(index);
        }
        Ok(())
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<Vec<String>, Problem> {
        if let Some(prefs) = prefs {
            self.pieces = prefs.to_vec();
        }
        let mut changed = Vec::new();
        for edit in edits {
            let index: usize = edit.id[1..].parse::<usize>().unwrap() - 1;
            match self.fields.get_mut(index) {
                Some((code, text)) if *code == edit.expect && *text == edit.old_text => {
                    *code = edit.code.clone();
                    if !edit.code_only {
                        *text = edit.text.clone();
                    }
                }
                _ => changed.push(edit.id.clone()),
            }
        }
        Ok(changed)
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
        locator: None,
        prefix: String::new(),
        suffix: String::new(),
        suppress_author: false,
    }]
}

#[test]
fn the_picker_leaves_a_document_without_citations_for_its_text() {
    let engine = engine();
    let mut paper = Paper::new();
    let insert = Command::Insert {
        references: cite("vale2024"),
        only_live: true,
    };
    let outcome = run(&mut paper, insert, Some("apa"), false, &mut ask(&engine)).unwrap();
    assert_eq!(outcome, Outcome::Plain);
    assert!(paper.fields.is_empty() && paper.pieces.is_empty());
}

#[test]
fn a_citation_joins_a_document_that_keeps_them_in_its_own_style() {
    let engine = engine();
    let mut paper = Paper::new();
    let first = Command::Insert {
        references: cite("vale2024"),
        only_live: false,
    };
    run(&mut paper, first, Some("apa"), false, &mut ask(&engine)).unwrap();
    assert!(paper.pieces[0].1.contains("apa"), "{:?}", paper.pieces);
    // The picker formatted in another style; the document keeps APA.
    let second = Command::Insert {
        references: cite("vale2024"),
        only_live: true,
    };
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
            changed: 0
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
    let insert = Command::Insert {
        references: cite("vale2024"),
        only_live: false,
    };
    let problem = run(&mut paper, insert, Some("apa"), false, &mut ask(&engine)).unwrap_err();
    assert_eq!(problem, Problem::Changed);
    assert!(
        paper.fields.iter().all(|(_, text)| !text.is_empty()),
        "{:?}",
        paper.fields
    );
}

#[test]
fn a_bibliography_lists_what_the_document_cites() {
    let engine = engine();
    let mut paper = Paper::new();
    let insert = Command::Insert {
        references: cite("vale2024"),
        only_live: false,
    };
    run(&mut paper, insert, Some("apa"), false, &mut ask(&engine)).unwrap();
    run(&mut paper, Command::Bibliography, None, false, &mut ask(&engine)).unwrap();
    assert!(paper.fields[1].0.contains("ZOTERO_BIBL"));
    assert!(paper.fields[1].1.contains("Lanterns"), "{}", paper.fields[1].1);
    let again = run(&mut paper, Command::Refresh, None, false, &mut ask(&engine)).unwrap();
    assert_eq!(
        again,
        Outcome::Written {
            written: 0,
            kept: 0,
            changed: 0
        }
    );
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
        hanging_indent: true,
        code_only: false,
    };
    let edit = Edit::new(&edit, "old");
    assert_eq!(edit.text, "Øster, Maps\r𝔐");
    assert_eq!(edit.spans, [(7, 11, "i".to_owned()), (12, 14, "i".to_owned())]);
}

#[test]
fn preferences_split_and_join_in_zotero_pieces() {
    let prefs = "é".repeat(300);
    let pieces = pref_pieces(&prefs);
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].0, "ZOTERO_PREF_1");
    assert_eq!(pieces[0].1.chars().count(), 255);
    let mut shuffled = pieces.clone();
    shuffled.reverse();
    shuffled.push(("Other".to_owned(), "x".to_owned()));
    assert_eq!(Snapshot::new(String::new(), shuffled, Vec::new()).prefs, Some(prefs));
}

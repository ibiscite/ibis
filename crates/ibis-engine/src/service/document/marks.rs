//! `[cite: …]` marks in a text file: the references each may stand for, and
//! the citation that takes its place.
use super::{Engine, State};
use crate::Cancellation;
use crate::service::clues::{self, Clue, ClueReference};
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, EngineError, ErrorCode, ItemRef, LossField, OutputSpec, Place,
    TextKind, TextRun,
};
use std::path::Path;
use std::sync::Arc;

/// Later marks in one document are listed without matches.
const MAX_MATCHED: usize = 100;

/// The libraries a document's marks are looked up in: its own bibliography
/// first, then the open library, whose references can be added to it.
pub(super) struct Looked {
    pub own: Arc<State>,
    pub library: Option<Arc<State>>,
}

/// A mark and what it may stand for.
pub(crate) struct OpenMark {
    pub place: Place,
    pub words: String,
    /// Empty when the words can't be looked up.
    pub references: Vec<ClueReference>,
    state: Arc<State>,
}

impl Looked {
    pub(super) fn mark(&self, place: Place, words: &str, cancel: &Cancellation) -> Result<OpenMark, EngineError> {
        let mut first = None;
        for state in std::iter::once(&self.own).chain(&self.library) {
            let references = match clues::resolve(state, words, cancel)? {
                Clue::Matched { references } => references,
                Clue::Invalid { .. } => Vec::new(),
            };
            let whole = !references.is_empty() && references.iter().all(|one| !one.candidates.is_empty());
            let mark = OpenMark {
                place,
                words: words.to_owned(),
                references,
                state: state.clone(),
            };
            // One citation comes from one place.
            if whole {
                return Ok(mark);
            }
            first.get_or_insert(mark);
        }
        first.ok_or_else(|| super::error(ErrorCode::Internal))
    }

    pub(super) fn marks(
        &self,
        marks: &[ibis_core::contract::LeftMark],
        cancel: &Cancellation,
    ) -> Result<Vec<OpenMark>, EngineError> {
        (marks.iter().take(MAX_MATCHED))
            .map(|mark| self.mark(mark.place, &mark.words, cancel))
            .collect()
    }
}

impl OpenMark {
    /// The citation of `picks`, one for each reference the mark names, as
    /// `text` writes citations, and the keys it cites. None when a reference
    /// has no key, or what was typed with it would be lost.
    pub(crate) fn citation(&self, kind: TextKind, text: &str, picks: &[ItemRef]) -> Option<(String, Vec<String>)> {
        if picks.is_empty() || picks.len() != self.references.len() {
            return None;
        }
        let snapshot = self.state.index.snapshot();
        let mut keys = Vec::new();
        let mut items = Vec::new();
        for (pick, asked) in picks.iter().zip(&self.references) {
            if !asked.candidates.iter().any(|found| found.item == *pick) {
                return None;
            }
            let record = snapshot.get(pick)?.object.as_record()?;
            keys.push(record.citation_key().ok()??.to_owned());
            let mut item = CitationItem::new(pick.clone());
            item.locator.clone_from(&asked.locator);
            item.prefix = (asked.prefix.iter())
                .map(|text| TextRun {
                    text: text.clone(),
                    ..Default::default()
                })
                .collect();
            items.push(item);
        }
        let (syntax, command) = match kind {
            TextKind::Markdown | TextKind::Quarto => ("pandoc", None),
            TextKind::Latex => {
                let (syntax, command) = latex_command(text);
                // natbib has one command for each form.
                (syntax, (syntax != "natbib").then(|| command.to_owned()))
            }
            TextKind::Typst => ("typst", None),
        };
        let request = CitationRequest {
            strict: false,
            items,
            form: CitationForm::Normal,
            keep_order: true,
            output: OutputSpec::Key {
                syntax: syntax.to_owned(),
                command,
            },
            input_language: None,
            output_locale: None,
        };
        let written = ibis_core::syntax::cite(snapshot, &request).ok()?;
        let whole = !written.losses.iter().any(|loss| loss.field == LossField::Locator);
        (whole && !written.text.is_empty()).then_some((written.text, keys))
    }
}

/// The citation command the text already uses most, else `\cite`.
fn latex_command(text: &str) -> (&'static str, &'static str) {
    let used = |command: &str| {
        text.split(&format!("\\{command}"))
            .skip(1)
            .filter(|after| after.starts_with(['{', '[']))
            .count()
    };
    let mut best = (("latex", "cite"), 0);
    for (syntax, command) in [
        ("latex", "cite"),
        ("natbib", "citep"),
        ("biblatex", "autocite"),
        ("biblatex", "parencite"),
    ] {
        let count = used(command);
        if count > best.1 {
            best = ((syntax, command), count);
        }
    }
    best.0
}

impl Engine {
    /// The mark at `place` looked up again, for `words` in place of its own.
    pub(crate) fn open_mark(
        &self,
        document: &Path,
        place: Place,
        words: &str,
        cancel: &Cancellation,
    ) -> Result<OpenMark, EngineError> {
        let found = self.bibliography_for_check(document, cancel)?;
        let checker = found.engine.as_ref().unwrap_or(self);
        let scanned =
            (checker.scan_manuscript(document, cancel)?).map_err(|_| super::error(ErrorCode::SourceUnavailable))?;
        let looked = Looked {
            own: scanned.state,
            library: self.library_beside(&found)?,
        };
        looked.mark(place, words, cancel)
    }

    /// The open library, where a document's own bibliography was read whole.
    pub(super) fn library_beside(
        &self,
        found: &super::own_bibliography::Bibliography,
    ) -> Result<Option<Arc<State>>, EngineError> {
        (found.engine.is_some() && found.failed.is_empty())
            .then(|| self.state())
            .transpose()
    }
}

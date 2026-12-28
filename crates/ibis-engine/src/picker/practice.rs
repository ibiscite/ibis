//! One picker connection's practice exercise over the bundled sample records.
use super::PickerSession;
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use std::sync::Arc;

use crate::demo::SAMPLES;

/// An engine with no saved source or access to the normal picker's tickets.
pub struct PickerPractice {
    engine: Engine,
    session: PickerSession,
    output: OutputSpec,
    /// What the introduction asks for, in lower case.
    words: Option<String>,
}

impl PickerPractice {
    pub fn open(
        language: Language,
        words: Option<String>,
        output: Option<String>,
        choices: super::PickerChoices,
    ) -> Result<(Self, PickerPracticeResult), EngineError> {
        let output = crate::outputs::find(output.as_deref().unwrap_or("apa")).ok_or(ErrorCode::BadInput)?;
        let output = output.output.clone();
        let engine = samples()?;
        let asked = words.as_ref().map(|words| words.to_lowercase());
        let (session, state) = PickerSession::open_practice(&engine, language, words, choices);
        let mut practice = Self {
            engine,
            session,
            output,
            words: asked,
        };
        let result = practice.result(state, false)?;
        Ok((practice, result))
    }

    pub fn act(&mut self, request: PickerPracticeRequest) -> Result<PickerPracticeResult, EngineError> {
        let intent = match request {
            PickerPracticeRequest::Type { query } => PickerIntent::Type { query },
            PickerPracticeRequest::Move { step } => PickerIntent::Move { step, shown: None },
            PickerPracticeRequest::Highlight { item } => PickerIntent::Highlight { item },
            PickerPracticeRequest::Command { item } => {
                if !self.session.practice_command(&item) {
                    return Err(ErrorCode::BadInput.into());
                }
                PickerIntent::Enter {
                    press: None,
                    shown: None,
                    variant: DeliveryVariant::Primary,
                    copy: false,
                    seen: None,
                    clicked: Some(item),
                    page: None,
                    run_action: true,
                }
            }
            PickerPracticeRequest::Add => PickerIntent::Add {
                shown: None,
                details: None,
            },
            PickerPracticeRequest::Complete => {
                let state = self.session.refresh(&self.engine);
                return self.result(state, true);
            }
        };
        let state = self.session.act(&self.engine, intent)?;
        self.result(state, false)
    }

    fn result(&mut self, mut state: PickerState, complete: bool) -> Result<PickerPracticeResult, EngineError> {
        // The picker's staged works, highlight and pages, but never a delivery ticket.
        let preview = (!state.citation.is_empty() && !self.session.blocked() && !self.session.marks_command())
            .then(|| self.preview(&state.citation))
            .transpose()?;
        let (completed, cited) = if complete {
            let text = preview.as_ref().ok_or(ErrorCode::BadInput)?.text.clone();
            (Some(text), self.request(&state.citation)?.items)
        } else {
            (None, Vec::new())
        };
        self.session.announcements.update(
            &mut state,
            super::announcements::Change::Refresh,
            self.session.language(),
        );
        // "Turing" already finds the paper; the page number is still to come.
        let query = state.query.trim().to_lowercase();
        let unfinished = |words: &String| *words != query && words.starts_with(&query);
        let typed = preview.is_some() && !query.is_empty() && !self.words.as_ref().is_some_and(unfinished);
        Ok(PickerPracticeResult {
            state,
            preview,
            typed,
            completed,
            cited,
        })
    }

    fn request(&self, entries: &[PickerEntry]) -> Result<CitationRequest, EngineError> {
        let entries = entries.iter().map(|entry| (&entry.row, &entry.details));
        let mut draft = super::citation_draft(entries, "apa", false);
        draft.output = self.output.clone();
        crate::citations::draft_request(draft).map_err(|_| EngineError::citation(CitationError::TooManyItems))
    }

    fn preview(&self, entries: &[PickerEntry]) -> Result<PickerPracticePreview, EngineError> {
        let result = self
            .engine
            .prepare_citation(&self.request(entries)?, &Cancellation::default())?
            .into_result();
        Ok(PickerPracticePreview {
            text: result.text,
            display: result.display,
        })
    }
}

/// The bundled famous papers, apart from every library.
pub(super) fn samples() -> Result<Engine, EngineError> {
    let records: Vec<serde_json::Value> = serde_json::from_str(SAMPLES).map_err(|_| ErrorCode::Internal)?;
    let loaded = ibis_sources::request_records(&LibraryId::digest(b"ibis-native-practice"), &records)
        .map_err(|_| ErrorCode::Internal)?;
    let snapshot = Snapshot::new(loaded.records.into_iter().map(LibraryObject::Record).collect())
        .map_err(|_| ErrorCode::Internal)?;
    Ok(Engine::from_snapshot(Arc::new(snapshot)))
}

/// The sheet as a whole, so a numbered style numbers it as a document would.
pub(super) fn paper(engine: &Engine, request: PickerPracticePaperRequest) -> Result<PickerPracticePaper, EngineError> {
    let output = crate::outputs::find(&request.output).ok_or(ErrorCode::BadInput)?;
    let cancel = Cancellation::default();
    if let OutputSpec::Csl { style } = &output.output {
        return engine.sample_document(style, request.citations, &cancel);
    }
    let citations = request.citations.into_iter().map(|items| {
        let request = CitationRequest {
            strict: true,
            items,
            form: CitationForm::Normal,
            keep_order: false,
            output: output.output.clone(),
            input_language: None,
            output_locale: None,
        };
        Ok(engine.prepare_citation(&request, &cancel)?.into_result().text)
    });
    Ok(PickerPracticePaper {
        citations: citations.collect::<Result<_, EngineError>>()?,
        references: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_citation_looks_as_it_will_where_the_person_writes() {
        for (output, expected) in [
            (None, "(Shannon, 1948)"),
            (Some("cite"), "\\cite{"),
            (Some("pandoc"), "[@"),
        ] {
            let (mut practice, _) =
                PickerPractice::open(Language::default(), None, output.map(String::from), Default::default()).unwrap();
            let query = "Shannon".to_owned();
            practice.act(PickerPracticeRequest::Type { query }).unwrap();
            let cited = practice
                .act(PickerPracticeRequest::Complete)
                .unwrap()
                .completed
                .unwrap();
            assert!(cited.starts_with(expected), "{cited}");
        }
        assert!(PickerPractice::open(Language::default(), None, Some("invented".into()), Default::default()).is_err());
    }

    #[test]
    fn the_sheet_follows_every_style_and_editor() {
        let (mut practice, _) = PickerPractice::open(Language::default(), None, None, Default::default()).unwrap();
        let mut cite = |query: &str| {
            practice
                .act(PickerPracticeRequest::Type { query: query.into() })
                .unwrap();
            practice.act(PickerPracticeRequest::Complete).unwrap()
        };
        let paged = cite("shannon 380");
        assert_eq!(paged.completed.as_deref(), Some("(Shannon, 1948, p. 380)"));
        let plain = cite("turing");
        assert_eq!(plain.completed.as_deref(), Some("(Turing, 1950)"));
        let engine = samples().unwrap();
        let paper = |output: &str| {
            let citations = vec![paged.cited.clone(), plain.cited.clone()];
            paper(
                &engine,
                PickerPracticePaperRequest {
                    output: output.into(),
                    citations,
                },
            )
            .unwrap()
        };
        let ieee = paper("ieee");
        assert_eq!(ieee.citations, ["[1, p. 380]", "[2]"]);
        assert_eq!(ieee.references.len(), 2);
        assert_eq!(paper("apa").citations, ["(Shannon, 1948, p. 380)", "(Turing, 1950)"]);
        let latex = paper("cite");
        assert_eq!(latex.citations, ["\\cite[p.~380]{shannon1948}", "\\cite{turing1950}"]);
        assert!(latex.references.is_empty());
    }

    #[test]
    fn welcome_searches_for_commands_but_only_runs_one_it_showed() {
        let (mut practice, _) =
            PickerPractice::open(Language::English, Some("Turing 433".into()), None, Default::default()).unwrap();
        let settings = PickerPracticeRequest::Type {
            query: "settings".into(),
        };
        let result = practice.act(settings).unwrap();
        let section = &result.state.screen.sections[0];
        assert!(section.heading);
        assert_eq!(section.rows[0].command, Some(PickerActionId::Settings));
        assert!(result.preview.is_none());
        let item = section.rows[0].id.clone();
        let ran = practice
            .act(PickerPracticeRequest::Command { item: item.clone() })
            .unwrap();
        assert_eq!(
            ran.state.effect,
            Some(PickerEffect::Run {
                action: PickerActionId::Settings
            })
        );
        assert!(ran.state.deliver.is_none() && ran.completed.is_none());
        let result = practice
            .act(PickerPracticeRequest::Type {
                query: "Turing 433".into(),
            })
            .unwrap();
        assert!(result.state.screen.sections[0].heading);
        assert!(practice.act(PickerPracticeRequest::Command { item }).is_err());
        let result = practice.act(PickerPracticeRequest::Complete).unwrap();
        assert_eq!(result.completed.as_deref(), Some("(Turing, 1950, p. 433)"));
        assert!(result.state.deliver.is_none());
    }

    #[test]
    fn the_example_counts_as_typed_with_its_page() {
        let (mut practice, opened) =
            PickerPractice::open(Language::default(), Some("Turing 433".into()), None, Default::default()).unwrap();
        assert!(!opened.typed);
        for (query, typed) in [
            ("tur", false),
            ("Turing", false),
            ("Turing ", false),
            ("turing 433", true),
            ("shannon", true),
            ("nothing like this", false),
            ("", false),
        ] {
            let query = query.to_owned();
            let result = practice
                .act(PickerPracticeRequest::Type { query: query.clone() })
                .unwrap();
            assert_eq!(result.typed, typed, "{query:?}");
        }
    }

    #[test]
    fn the_hint_follows_the_first_paper() {
        let (mut practice, opened) = PickerPractice::open(Language::default(), None, None, Default::default()).unwrap();
        let hint = |result: &PickerPracticeResult| {
            let detail = result.state.screen.empty.as_ref().unwrap().detail.clone().unwrap();
            // The catalogue marks where a value stands in a sentence of another direction.
            detail.replace(['\u{2068}', '\u{2069}'], "")
        };
        assert!(hint(&opened).starts_with("Type shannon"));
        let asked = PickerPractice::open(Language::default(), Some("Turing 433".into()), None, Default::default())
            .unwrap()
            .1;
        assert!(hint(&asked).starts_with("Type Turing 433"), "{}", hint(&asked));
        practice
            .act(PickerPracticeRequest::Type {
                query: "shannon".into(),
            })
            .unwrap();
        let added = practice.act(PickerPracticeRequest::Add).unwrap();
        assert!(added.preview.is_some());
        assert!(hint(&added).contains("type darwin"), "{}", hint(&added));
        let next = practice
            .act(PickerPracticeRequest::Type { query: "darwin".into() })
            .unwrap();
        assert!(
            next.state.screen.empty.is_none(),
            "the hint names a paper that is there"
        );
    }
}

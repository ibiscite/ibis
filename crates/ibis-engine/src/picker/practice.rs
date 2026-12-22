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
}

impl PickerPractice {
    pub fn open(
        language: Language,
        choices: super::PickerChoices,
    ) -> Result<(Self, PickerPracticeResult), EngineError> {
        let records: Vec<serde_json::Value> = serde_json::from_str(SAMPLES).map_err(|_| ErrorCode::Internal)?;
        let loaded = ibis_sources::request_records(&LibraryId::digest(b"ibis-native-practice"), &records)
            .map_err(|_| ErrorCode::Internal)?;
        let snapshot = Snapshot::new(loaded.records.into_iter().map(LibraryObject::Record).collect())
            .map_err(|_| ErrorCode::Internal)?;
        let engine = Engine::from_snapshot(Arc::new(snapshot));
        let (session, state) = PickerSession::open_practice(&engine, language, choices);
        let mut practice = Self { engine, session };
        let result = practice.result(state, false)?;
        Ok((practice, result))
    }

    pub fn act(&mut self, request: PickerPracticeRequest) -> Result<PickerPracticeResult, EngineError> {
        let intent = match request {
            PickerPracticeRequest::Type { query } => PickerIntent::Type { query },
            PickerPracticeRequest::Move { step } => PickerIntent::Move { step },
            PickerPracticeRequest::Highlight { item } => PickerIntent::Highlight { item },
            PickerPracticeRequest::Complete => {
                let state = self.session.refresh(&self.engine);
                return self.result(state, true);
            }
        };
        let state = self.session.act(&self.engine, intent)?;
        self.result(state, false)
    }

    fn result(&mut self, mut state: PickerState, complete: bool) -> Result<PickerPracticeResult, EngineError> {
        // Practice returns one highlighted reference. Shorthand can help find
        // it, but the exercise does not add locators or build citation groups.
        state.citation.clear();
        state.reads_as = None;
        let preview = self
            .session
            .practice_selection()
            .map(|row| {
                state.citation.push(PickerEntry {
                    row: row.clone(),
                    details: PickerDetails::default(),
                    added: false,
                    edit_target: PickerEditTarget {
                        item: row.id.clone(),
                        index: 0,
                        revision: state.revision,
                        occurrence: None,
                    },
                    note: None,
                });
                self.preview(row)
            })
            .transpose()?;
        let completed = if complete {
            Some(preview.as_ref().ok_or(ErrorCode::BadInput)?.text.clone())
        } else {
            None
        };
        self.session.announcements.update(
            &mut state,
            super::announcements::Change::Refresh,
            self.session.language(),
        );
        Ok(PickerPracticeResult {
            state,
            preview,
            completed,
        })
    }

    fn preview(&self, row: &PickerRow) -> Result<PickerPracticePreview, EngineError> {
        let request = CitationRequest {
            items: vec![CitationItem {
                item: row.id.clone(),
                expected_cite: Some(row.cite.clone()),
                form: None,
                locator: None,
                prefix: vec![],
                suffix: vec![],
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
            }],
            output: OutputSpec::Csl { style: "apa".into() },
            form: CitationForm::Normal,
            keep_order: false,
            strict: false,
            input_language: None,
            output_locale: None,
        };
        let result = self
            .engine
            .prepare_citation(&request, &Cancellation::default())?
            .mark_sample()?
            .into_result();
        Ok(PickerPracticePreview {
            text: result.text,
            display: result.display,
        })
    }
}

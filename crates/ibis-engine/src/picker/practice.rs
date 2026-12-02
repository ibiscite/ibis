//! One picker connection's practice exercise over the bundled invented records.
use super::{PickerDetails, PickerEntry, PickerIntent, PickerRow, PickerSession, PickerState};
use crate::{Cancellation, Engine, catalogue::Language};
use ibis_core::contract::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// Keep the same records that the desktop app bundles and the website exercises.
const SAMPLES: &str = include_str!("../../../../apps/desktop/src-tauri/resources/samples.csljson");

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerPracticeRequest {
    Open { language: Language },
    Type { query: String },
    Move { step: i32 },
    Highlight { item: ItemRef },
    Complete,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPracticeResult {
    pub state: PickerState,
    pub preview: Option<PickerPracticePreview>,
    /// Text for the in-app practice line after Return.
    pub completed: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPracticePreview {
    pub text: String,
    pub display: DisplayTree,
}

/// An engine with no saved source or access to the normal picker's tickets.
pub struct PickerPractice {
    engine: Engine,
    session: PickerSession,
}

impl PickerPractice {
    pub fn open(language: Language) -> Result<(Self, PickerPracticeResult), EngineError> {
        let records: Vec<serde_json::Value> = serde_json::from_str(SAMPLES).map_err(|_| ErrorCode::Internal)?;
        let loaded = ibis_sources::request_records(&LibraryId::digest(b"ibis-native-practice"), &records)
            .map_err(|_| ErrorCode::Internal)?;
        let snapshot = Snapshot::new(loaded.records.into_iter().map(LibraryObject::Record).collect())
            .map_err(|_| ErrorCode::Internal)?;
        let engine = Engine::from_snapshot(Arc::new(snapshot));
        let (session, state) = PickerSession::open_practice(&engine, language);
        let practice = Self { engine, session };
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
            PickerPracticeRequest::Open { .. } => return Err(ErrorCode::BadInput.into()),
        };
        let state = self.session.act(&self.engine, intent)?;
        self.result(state, false)
    }

    fn result(&self, mut state: PickerState, complete: bool) -> Result<PickerPracticeResult, EngineError> {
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

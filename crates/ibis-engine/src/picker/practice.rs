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
            PickerPracticeRequest::Move { step } => PickerIntent::Move { step, shown: None },
            PickerPracticeRequest::Highlight { item } => PickerIntent::Highlight { item },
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
        // Use the picker's staged works and highlight, but never issue a delivery
        // ticket or apply shorthand locators in the sample sentence.
        state.reads_as = None;
        for entry in &mut state.citation {
            entry.details = PickerDetails::default();
            entry.note = None;
        }
        let preview = (!state.citation.is_empty() && !self.session.blocked())
            .then(|| self.preview(&state.citation))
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

    fn preview(&self, entries: &[PickerEntry]) -> Result<PickerPracticePreview, EngineError> {
        let request = CitationRequest {
            items: entries
                .iter()
                .map(|entry| CitationItem {
                    item: entry.row.id.clone(),
                    expected_cite: Some(entry.row.cite.clone()),
                    form: None,
                    locator: None,
                    prefix: vec![],
                    suffix: vec![],
                    suppress_author: false,
                    annotation: None,
                    expected_annotation_cite: None,
                })
                .collect(),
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
            .into_result();
        Ok(PickerPracticePreview {
            text: result.text,
            display: result.display,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_follows_the_first_paper() {
        let (mut practice, opened) = PickerPractice::open(Language::default(), Default::default()).unwrap();
        let hint = |result: &PickerPracticeResult| result.state.screen.empty.as_ref().unwrap().detail.clone().unwrap();
        assert!(hint(&opened).starts_with("Type shannon"));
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

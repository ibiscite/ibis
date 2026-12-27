use super::PickerSession;
use crate::picker::citation_draft;
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::{PickerDetails, PickerDragRequest, PickerDragResult, PickerRow};
use ibis_core::contract::{CitationResult, EngineError, ErrorCode};

impl PickerSession {
    pub(crate) fn drag(&self, engine: &Engine, request: PickerDragRequest) -> Result<PickerDragResult, EngineError> {
        if request.revision != self.revision
            || !self.opening.ready()
            || self.practice
            || self.asked_from_outside()
            || self.palette_input().is_some()
            || request.item.is_none()
                && (self.pending().iter()).any(|entry| {
                    self.online.gets_key(&entry.row.id) || !entry.added && self.online.awaits_choice(&entry.row.id)
                })
        {
            return Err(ErrorCode::BadInput.into());
        }

        if let Some(again) = request.item.as_ref().and_then(|item| self.again_row(item)) {
            let entries = again.entries.iter().map(|(row, details, _)| (row, details));
            return self.copy(engine, entries.collect(), again.keep_order);
        }
        if let Some(item) = request.item {
            let row = self.rows().find(|row| row.id == item).ok_or(ErrorCode::BadInput)?;
            return self.copy_row(engine, row);
        }

        let cached = self.rendered.as_ref().ok_or(ErrorCode::BadInput)?;
        let shown = &cached.result.as_ref().map_err(|_| ErrorCode::BadInput)?.shown;
        if self.last_shown.is_none() {
            return Err(ErrorCode::BadInput.into());
        }
        let prepared = engine
            .citations()
            .prepared(crate::citations::SessionId::PICKER, &shown.ticket, &shown.content_hash)
            .map_err(|_| ErrorCode::BadInput)?;
        payload(prepared.result(), cached.entries.len())
    }

    pub(super) fn copy_row(&self, engine: &Engine, row: &PickerRow) -> Result<PickerDragResult, EngineError> {
        if self.online.awaits_choice(&row.id) {
            return Err(ErrorCode::BadInput.into());
        }
        let (entries, _) = self.pending_decided();
        let mut matches = entries.iter().filter(|entry| entry.row.id == row.id);
        let details = match (matches.next(), matches.next()) {
            (None, _) => self.cited_details(&row.id),
            (Some(entry), None) => entry.details.clone(),
            (Some(_), Some(_)) => PickerDetails::default(),
        };
        self.copy(engine, vec![(row, &details)], false)
    }

    fn copy(
        &self,
        engine: &Engine,
        entries: Vec<(&PickerRow, &PickerDetails)>,
        keep_order: bool,
    ) -> Result<PickerDragResult, EngineError> {
        let count = entries.len();
        let format = self.format().ok_or(ErrorCode::BadInput)?;
        let mut draft = citation_draft(entries, &format, keep_order);
        draft.output_locale.clone_from(&self.choices.citation_locale);
        let request = crate::citations::draft_request(draft).map_err(|_| ErrorCode::BadInput)?;
        let prepared = engine.prepare_picker_citation(&request, self.outside().as_ref(), &Cancellation::default())?;
        payload(prepared.result(), count)
    }
}

fn payload(result: &CitationResult, count: usize) -> Result<PickerDragResult, EngineError> {
    let content = result.copy_content(count).ok_or(ErrorCode::BadInput)?;
    Ok(PickerDragResult {
        text: content.text.to_owned(),
        html: content.html.map(str::to_owned),
        rtf: content.rtf.map(str::to_owned),
    })
}

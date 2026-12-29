//! A reviewed reader page can add an occurrence, never dispatch a citation.
use super::*;
use crate::{Cancellation, Engine};
use ibis_core::contract::{CitationRequest, EngineError, ErrorCode, Locator, picker::PickerRow, preview::PreviewNext};

impl Session {
    pub(crate) fn check_row(&self, number: u64, id: &ItemRef) -> Result<(), EngineError> {
        self.screens
            .iter()
            .any(|s| s.number == number && s.picks.iter().any(|pick| &pick.row.id == id))
            .then_some(())
            .ok_or_else(|| ErrorCode::BadInput.into())
    }

    fn reader_item(
        &self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<(PickerRow, PickerDetails), EngineError> {
        let snapshot = engine.snapshot()?;
        let source = snapshot.get(item).ok_or(ErrorCode::NotFound)?;
        let row = crate::picker::row(source, self.language, self.controls.details).ok_or(ErrorCode::NotFound)?;
        let mut details = self
            .citation()
            .into_iter()
            .find(|c| &c.row.id == item)
            .map(|c| c.details)
            .unwrap_or_default();
        details.locator = locator;
        Ok((row, details))
    }

    pub(crate) fn preview_citation(
        &self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<(CitationRequest, String), EngineError> {
        let added = self.reader_item(engine, item, locator)?;
        let mut rows: Vec<_> = self.citation().into_iter().map(|c| (c.row, c.details)).collect();
        if let Some(at) = rows.iter().position(|(row, _)| &row.id == item) {
            rows[at] = added;
        } else {
            rows.push(added);
        }
        let mut draft = crate::picker::citation_draft(
            rows.iter().map(|(r, d)| (r, d)),
            self.current_style().ok_or(ErrorCode::BadInput)?,
            self.person.draft.keep_order,
        );
        draft.output_locale = self.known.front.locale.clone();
        let request = crate::citations::draft_request(draft).map_err(|_| ErrorCode::BadInput)?;
        let prepared = engine.prepare_picker_citation(&request, None, &Cancellation::default())?;
        let text = prepared
            .result()
            .copy_content(rows.len())
            .ok_or(ErrorCode::BadInput)?
            .text
            .to_owned();
        Ok((request, text))
    }

    pub(crate) fn stage_preview(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
        _: PreviewNext,
    ) -> Result<(), EngineError> {
        self.stage_page(engine, item, locator)
    }
    pub(in crate::picker) fn stage_page(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<(), EngineError> {
        self.reader = Some(self.reader_item(engine, item, locator)?);
        Ok(())
    }

    pub(super) fn add_reader(&mut self, out: &mut Vec<Out>) {
        let Some((row, details)) = self.reader.take() else {
            return;
        };
        if let Some(id) = self
            .person
            .draft
            .items
            .iter()
            .find(|i| i.kept.item == row.id)
            .map(|i| i.occurrence)
        {
            if self.person.draft.set_details(id, details) {
                self.save(out);
            }
        } else {
            let occurrence = self.person.draft.next_occurrence();
            let item = Item {
                occurrence,
                kept: KeptItem::new(&row, &details, false),
                row: Some(row),
            };
            self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
        }
    }
}

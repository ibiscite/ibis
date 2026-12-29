//! A reviewed reader page can add an occurrence, never dispatch a citation.
use super::*;
use crate::{Cancellation, Engine};
use ibis_core::contract::{CitationRequest, EngineError, ErrorCode, Locator, picker::PickerRow, preview::PreviewNext};

impl Session {
    pub(crate) fn passage(&self, number: u64, id: &ItemRef, words: &str) -> Option<ibis_core::search::Passage> {
        self.screens
            .iter()
            .find(|s| s.number == number && s.words == words)?
            .picks
            .iter()
            .find(|p| &p.row.id == id)?
            .passage
            .clone()
    }

    pub(crate) fn check_row(&self, number: u64, id: &ItemRef) -> Result<(), EngineError> {
        self.screens
            .iter()
            .any(|s| {
                s.number == number
                    && (s.picks.iter().any(|pick| &pick.row.id == id)
                        || s.offer
                            .as_ref()
                            .is_some_and(|offer| offer.works.iter().any(|work| &work.item == id)))
            })
            .then_some(())
            .ok_or_else(|| ErrorCode::BadInput.into())
    }

    fn reader_item(
        &self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<(PickerRow, PickerDetails), EngineError> {
        if self.correction.is_some()
            || self.refused.is_some()
            || self.sent().is_some()
            || self.unknown().is_some()
            || self.known.searching(&self.person, self.language)
        {
            return Err(ErrorCode::BadInput.into());
        }
        let snapshot = engine.snapshot()?;
        let source = snapshot.get(item).ok_or(ErrorCode::NotFound)?;
        let row = crate::picker::row(source, self.language, self.controls.details).ok_or(ErrorCode::NotFound)?;
        let mut entries = self.citation().into_iter().filter(|c| &c.row.id == item);
        let first = entries.next();
        if entries.next().is_some() || first.as_ref().is_some_and(|c| c.row.cite != row.cite) {
            return Err(ErrorCode::BadInput.into());
        }
        let mut details = first.map(|c| c.details).unwrap_or_default();
        details.locator = locator.or(details.locator);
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
        // Commit the occurrence the reader just reviewed. Otherwise the
        // typed page would immediately override the page it supplied.
        if !self.person.field.is_empty() && self.citation().iter().any(|c| c.row.id == row.id) {
            let known = self.reading().duplicate;
            let notice = self.notice.clone();
            self.add(out);
            // Its page comes back for the reference on the shelf, so a repeat is no mistake.
            if known && !self.person.field.is_empty() {
                self.notice = notice;
                self.clear_search(out);
            }
        }
        if let Some(id) = self
            .person
            .draft
            .items
            .iter()
            .find(|i| i.kept.item == row.id)
            .map(|i| i.occurrence)
        {
            self.edit(
                Edit::Page {
                    id,
                    locator: details.locator,
                    proposed: false,
                },
                out,
            );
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

impl Excerpt {
    pub(in crate::picker) fn before(&self) -> Option<String> {
        self.quoting.then(|| format!("“{}” ", self.words))
    }

    pub(in crate::picker) fn current(&self, engine: &Engine) -> bool {
        engine
            .picker_excerpt(
                &self.item,
                &self.cite,
                &self.attachment,
                self.physical,
                &self.words,
                &Cancellation::default().within(std::time::Duration::from_secs(3)),
            )
            .is_some_and(|(words, label)| words == self.words && label == self.printed)
    }
}

impl Session {
    pub(in crate::picker) fn review_excerpt(
        &self,
        engine: &Engine,
        number: u64,
        attachment: String,
        physical: u32,
        words: String,
        quoting: bool,
    ) -> Option<Arc<Excerpt>> {
        let screen = self.screens.iter().find(|s| s.number == number)?;
        if !self.known.front.pane
            || self.sent().is_some()
            || self.unknown().is_some()
            || screen.typing != self.person.field.number()
            || self.menu.is_some()
            || self.panel.is_some()
            || !screen.offer.as_ref().is_some_and(|o| self.stands(&Press::Add, o))
        {
            return None;
        }
        let row = &screen.picks.get(screen.marked?)?.row;
        let cites = self.citation();
        let mut matches = cites.iter().filter(|c| c.row.id == row.id);
        let existing = matches.next();
        if matches.next().is_some() || existing.is_some_and(|c| c.row.cite != row.cite) {
            return None;
        }
        let (words, printed) = engine.picker_excerpt(
            &row.id,
            &row.cite,
            &attachment,
            physical,
            &words,
            &Cancellation::default().within(std::time::Duration::from_secs(3)),
        )?;
        Some(Arc::new(Excerpt {
            item: row.id.clone(),
            cite: row.cite.clone(),
            attachment,
            physical,
            words,
            printed,
            quoting,
        }))
    }
}

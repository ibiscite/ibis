use super::*;

impl PickerSession {
    /// Return decides here, once, for every shell. It never delivers a row the
    /// person has not seen: the citation must be the engine's decided one or
    /// cite the highlight that was on screen when Return was pressed.
    pub(super) fn enter(
        &mut self,
        engine: &Engine,
        seen: Option<ItemRef>,
        clicked: Option<ItemRef>,
        page: Option<PickerEnterPage>,
        run_action: bool,
    ) -> Result<PickerState, EngineError> {
        let mut state = self.state(engine);
        if run_action {
            match state.screen.enter_action {
                Some(PickerEnterAction::RunPalette) => return self.run_palette(engine, None),
                Some(PickerEnterAction::ConfirmAddition) => {
                    let review = state
                        .screen
                        .addition
                        .and_then(|addition| addition.review)
                        .ok_or_else(crate::online::input)?;
                    self.confirm_lookup(engine, review.confirm)?;
                    return Ok(self.state(engine));
                }
                Some(PickerEnterAction::Recovery) => {
                    state.effect = state
                        .screen
                        .empty
                        .as_ref()
                        .and_then(|empty| empty.primary.as_ref())
                        .map(|primary| PickerEffect::Run { action: primary.id });
                    return Ok(state);
                }
                Some(PickerEnterAction::Deliver) => {}
                None => return Ok(state),
            }
        }
        if state.screen.preview.is_none() {
            return Ok(state);
        }
        state.deliver = if let Some(page) = page {
            state
                .citation
                .iter()
                .any(|entry| entry.row.id == page.item && entry.details.locator.as_ref() == Some(&page.locator))
        } else if clicked.is_some() && clicked != state.highlight {
            false
        } else {
            state.citation_decided || (seen.is_some() && seen == state.highlight)
        };
        Ok(state)
    }
}

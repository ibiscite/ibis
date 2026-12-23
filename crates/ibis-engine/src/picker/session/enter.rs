use super::*;

/// A screen a shell may have shown: what a press on it can have meant.
pub(super) struct Shown {
    revision: u64,
    query: String,
    highlight: Option<ItemRef>,
    plan: (DeliveryAction, Option<CopyReason>),
    /// What the reference list row said it does.
    list: Option<(DeliveryAction, Option<CopyReason>)>,
}

/// A press, with what was on screen when it was made.
pub(super) struct Press {
    id: Option<u64>,
    variant: DeliveryVariant,
    seen: Option<ItemRef>,
    action: DeliveryAction,
    reason: Option<CopyReason>,
}

impl Press {
    pub(super) fn from_commands(self, variant: DeliveryVariant, seen: Option<ItemRef>) -> Self {
        Self { variant, seen, ..self }
    }
}

/// More screens than a shell can fall behind while a person types.
const SHOWN: usize = 64;

impl PickerSession {
    pub(super) fn note_shown(&mut self, state: &PickerState) {
        if self.shown.len() == SHOWN {
            self.shown.pop_front();
        }
        self.shown.push_back(Shown {
            revision: state.revision,
            query: state.query.clone(),
            highlight: state.highlight.clone(),
            plan: (state.screen.delivery_plan.action, state.screen.delivery_plan.reason),
            list: state
                .screen
                .reference_list
                .as_ref()
                .map(|list| (list.plan.action, list.plan.reason)),
        });
    }

    /// A screen the engine no longer knows showed nothing: the press copies,
    /// and only what the engine is sure of.
    pub(super) fn press(
        &self,
        id: Option<u64>,
        shown: Option<u64>,
        variant: DeliveryVariant,
        seen: Option<ItemRef>,
    ) -> Press {
        let screen = shown.and_then(|revision| self.shown.iter().rfind(|screen| screen.revision == revision));
        let (action, reason) = screen
            .and_then(|screen| match variant {
                DeliveryVariant::ReferenceList => screen.list,
                _ => Some(screen.plan),
            })
            .unwrap_or((DeliveryAction::Copy, None));
        Press {
            id,
            variant,
            seen: match shown {
                None => seen,
                Some(_) => screen
                    .filter(|screen| screen.query == self.query)
                    .and_then(|screen| screen.highlight.clone()),
            },
            action,
            reason,
        }
    }

    /// Return decides here, once, for every shell. It never delivers a row the
    /// person has not seen: the citation must be the engine's decided one or
    /// cite the highlight that was on screen when Return was pressed.
    pub(super) fn enter(
        &mut self,
        engine: &Engine,
        mut press: Press,
        clicked: Option<ItemRef>,
        page: Option<PickerEnterPage>,
        run_action: bool,
    ) -> Result<PickerState, EngineError> {
        if self.palette_input().is_some() {
            return if run_action {
                self.run_palette(engine, clicked.as_ref(), press)
            } else {
                Ok(self.state(engine))
            };
        }
        if press.variant == DeliveryVariant::ReferenceList {
            self.prepare_reference_list(engine)?;
            let mut state = self.state(engine);
            state.deliver = Self::delivery(&state, press);
            return Ok(state);
        }
        let mut state = self.state(engine);
        if run_action {
            match state.screen.enter_action {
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
                Some(PickerEnterAction::RunPalette) | None => return Ok(state),
            }
        }
        let clicked_is_current = clicked.is_none() || clicked == state.highlight;
        state.deliver = if let Some(page) = page {
            state
                .citation
                .iter()
                .any(|entry| entry.row.id == page.item && entry.details.locator.as_ref() == Some(&page.locator))
                .then(|| Self::grant(&state, press))
                .flatten()
        } else {
            // A chosen row was on screen, but a new reply can have replaced the rows since.
            press.seen = clicked.or(press.seen);
            Self::delivery(&state, press).filter(|_| clicked_is_current)
        };
        Ok(state)
    }

    pub(super) fn delivery(state: &PickerState, press: Press) -> Option<PickerDelivery> {
        (state.citation_decided || (press.seen.is_some() && press.seen == state.highlight))
            .then(|| Self::grant(state, press))
            .flatten()
    }

    fn grant(state: &PickerState, press: Press) -> Option<PickerDelivery> {
        let preview = state.screen.preview.as_ref()?;
        let (shown, shown_reason) = (press.action, press.reason);
        Some(PickerDelivery {
            press: press.id.unwrap_or_default(),
            ticket: preview.ticket.clone(),
            content_hash: preview.content_hash.clone(),
            intent: match press.variant {
                DeliveryVariant::Primary | DeliveryVariant::ReferenceList => {
                    DeliveryIntent::Return { shown, shown_reason }
                }
                DeliveryVariant::Copy => DeliveryIntent::Copy {},
                DeliveryVariant::Bibliography => DeliveryIntent::ReturnBibliography { shown, shown_reason },
                DeliveryVariant::CopyBibliography => DeliveryIntent::CopyBibliography {},
            },
        })
    }

    /// Everything cited in this app since Ibis opened, as the citation.
    fn prepare_reference_list(&mut self, engine: &Engine) -> Result<(), EngineError> {
        let list = self.reference_list(engine).ok_or(ErrorCode::BadInput)?;
        let kind = self.reference_list_kind().ok_or(ErrorCode::BadInput)?;
        self.save_selection_undo(Some(self.held.clone()));
        self.query.clear();
        self.palette_from_key = false;
        self.palette_feedback = None;
        self.online.reset();
        self.search(engine)?;
        self.clear_selection();
        let language = self.language;
        let row_details = self.choices.details;
        let rows = list
            .items
            .iter()
            .filter_map(|id| crate::picker::row(list.snapshot.get(id)?, language, row_details))
            .map(|row| {
                (
                    row,
                    PickerDetails {
                        form: (kind == ReferenceListKind::Bibliography).then_some(CitationForm::BibliographyOnly),
                        ..PickerDetails::default()
                    },
                )
            });
        if kind == ReferenceListKind::Bibtex {
            self.held = Some(REFERENCE_LIST_RECORDS.into());
        }
        self.replace_added(rows);
        self.keep_order = false;
        self.prepared_reference_list = Some(list.epoch);
        Ok(())
    }
}

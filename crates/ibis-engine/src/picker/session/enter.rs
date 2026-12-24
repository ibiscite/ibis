use super::*;

/// A screen a shell may have shown: what a press on it can have meant.
pub(super) struct Shown {
    revision: u64,
    query: String,
    highlight: Option<ItemRef>,
    /// What the delivery button said it does, where there was one.
    plan: Option<Plan>,
    editable: bool,
    /// What the reference list row said it does.
    list: Option<Plan>,
    offer: Option<Offer>,
}

/// What Return does on a screen.
#[derive(Clone, PartialEq)]
enum Offer {
    Deliver,
    Confirm(Fingerprint),
    Recover(PickerActionId),
}

impl Offer {
    fn of(state: &PickerState) -> Option<Self> {
        let screen = &state.screen;
        match screen.enter_action? {
            PickerEnterAction::Deliver => Some(Self::Deliver),
            PickerEnterAction::ConfirmAddition => {
                let review = screen.addition.as_ref()?.review.as_ref()?;
                Some(Self::Confirm(review.confirm.clone()))
            }
            PickerEnterAction::Recovery => {
                let primary = screen.empty.as_ref()?.primary.as_ref()?;
                Some(Self::Recover(primary.id))
            }
            PickerEnterAction::RunPalette => None,
        }
    }
}

type Plan = (DeliveryAction, Option<CopyReason>);

/// A press, with what was on screen when it was made.
pub(super) struct Press {
    id: Option<u64>,
    variant: DeliveryVariant,
    copy: bool,
    seen: Option<ItemRef>,
    plan: Option<Plan>,
    /// Whether the button said that the citation stays editable, where one was shown.
    editable: Option<bool>,
    list: Option<Plan>,
    offer: Option<Offer>,
}

impl Press {
    pub(super) fn with_command(self, variant: DeliveryVariant, seen: Option<ItemRef>) -> Self {
        Self { variant, seen, ..self }
    }

    /// What the screen said this delivery does. A press made before the screen
    /// said anything asks for a paste: the person's own setting then decides, as
    /// for any paste.
    fn said(&self) -> Plan {
        match self.variant {
            DeliveryVariant::ReferenceList => self.list,
            _ => self.plan,
        }
        .unwrap_or((DeliveryAction::Paste, None))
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
            plan: state
                .screen
                .actions
                .iter()
                .any(|action| action.id == PickerActionId::Deliver && action.enabled)
                .then_some((state.screen.delivery_plan.action, state.screen.delivery_plan.reason)),
            editable: self.promises_editable,
            list: state
                .screen
                .reference_list
                .as_ref()
                .map(|list| (list.plan.action, list.plan.reason)),
            offer: Offer::of(state),
        });
    }

    /// The picker closed. Its screens say nothing about the next opening, where
    /// an app can still name the last one it drew.
    pub(super) fn forget_shown(&mut self) {
        self.shown.clear();
        self.closed_at = self.revision;
    }

    /// `state` replaced what was on screen without the person asking to see it: a
    /// press ran a command, or a refused search was taken back. A press made on an
    /// earlier screen meant that one, so it does nothing here. Typing starts afresh.
    pub(in crate::picker) fn retire_presses(&mut self, state: &PickerState) {
        self.presses_from = state.revision;
    }

    /// A screen of this opening that the engine no longer knows can have said
    /// anything: the press copies, and only what the engine is sure of. `None`
    /// for a press on a retired screen.
    pub(super) fn press(
        &self,
        id: Option<u64>,
        shown: Option<u64>,
        variant: DeliveryVariant,
        copy: bool,
        seen: Option<ItemRef>,
    ) -> Option<Press> {
        if shown.is_some_and(|revision| revision < self.presses_from) {
            return None;
        }
        let screen = shown.and_then(|revision| self.shown.iter().rfind(|screen| screen.revision == revision));
        let lost = screen.is_none() && shown.is_some_and(|revision| revision > self.closed_at);
        let copies = lost.then_some((DeliveryAction::Copy, None));
        Some(Press {
            id,
            variant,
            copy,
            seen: match shown {
                None => seen,
                Some(_) => screen
                    .filter(|screen| screen.query == self.query)
                    .and_then(|screen| screen.highlight.clone()),
            },
            plan: screen.and_then(|screen| screen.plan).or(copies),
            editable: screen.map(|screen| screen.editable),
            list: screen.and_then(|screen| screen.list).or(copies),
            offer: screen
                .filter(|screen| screen.query == self.query)
                .and_then(|screen| screen.offer.clone()),
        })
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
            if !run_action {
                return Ok(self.state(engine));
            }
            let state = self.run_palette(engine, clicked.as_ref(), press)?;
            self.retire_presses(&state);
            return Ok(state);
        }
        if press.variant == DeliveryVariant::ReferenceList {
            self.prepare_reference_list(engine)?;
            let mut state = self.state(engine);
            state.deliver = self.delivery(&state, press);
            return Ok(state);
        }
        let mut state = self.state(engine);
        // What the button said holds. If the citation can't be editable after all, or a
        // setting changed, the button says so first, and the next Return decides.
        if press.editable == Some(true)
            && !self.promises_editable
            && press.variant == DeliveryVariant::Primary
            && !press.copy
        {
            self.retire_presses(&state);
            return Ok(state);
        }
        self.promises_editable = press.editable.unwrap_or(self.promises_editable);
        // A clicked reference delivers itself; only Return follows what the screen offers next.
        if run_action && clicked.is_none() {
            // A review or a recovery that arrived since the press is shown first,
            // and the next Return decides.
            let offer =
                Offer::of(&state).filter(|offer| *offer == Offer::Deliver || press.offer.as_ref() == Some(offer));
            match offer {
                Some(Offer::Deliver) => {}
                Some(Offer::Confirm(confirm)) => {
                    self.confirm_lookup(engine, confirm)?;
                    let state = self.state(engine);
                    self.retire_presses(&state);
                    return Ok(state);
                }
                Some(Offer::Recover(action)) => {
                    state.effect = Some(PickerEffect::Run { action });
                    self.retire_presses(&state);
                    return Ok(state);
                }
                None => return Ok(state),
            }
        }
        let clicked_is_current = clicked.is_none() || clicked == state.highlight;
        state.deliver = if let Some(page) = page {
            state
                .citation
                .iter()
                .any(|entry| entry.row.id == page.item && entry.details.locator.as_ref() == Some(&page.locator))
                .then(|| self.grant(&state, press))
                .flatten()
        } else {
            // A chosen row was on screen, but a new reply can have replaced the rows since.
            press.seen = clicked.or(press.seen);
            self.delivery(&state, press).filter(|_| clicked_is_current)
        };
        Ok(state)
    }

    pub(super) fn delivery(&self, state: &PickerState, press: Press) -> Option<PickerDelivery> {
        (state.citation_decided || (press.seen.is_some() && press.seen == state.highlight))
            .then(|| self.grant(state, press))
            .flatten()
    }

    fn grant(&self, state: &PickerState, press: Press) -> Option<PickerDelivery> {
        let preview = state.screen.preview.as_ref()?;
        let (shown, shown_reason) = press.said();
        let waits = !press.copy
            && press.variant == DeliveryVariant::Primary
            && shown == DeliveryAction::Paste
            && self.app_takes_it();
        Some(PickerDelivery {
            waiting: waits.then(|| {
                let app = self.delivery_target().unwrap_or_default();
                crate::catalogue::say(self.language, "picker-delivery-waiting", &[("app", &app)])
            }),
            press: press.id.unwrap_or_default(),
            ticket: preview.ticket.clone(),
            content_hash: preview.content_hash.clone(),
            intent: match (press.variant, press.copy) {
                (DeliveryVariant::Bibliography, true) => DeliveryIntent::CopyBibliography {},
                (DeliveryVariant::Bibliography, false) => DeliveryIntent::ReturnBibliography { shown, shown_reason },
                (DeliveryVariant::Copy, _) | (_, true) => DeliveryIntent::Copy {},
                (DeliveryVariant::Primary | DeliveryVariant::ReferenceList, false) => {
                    DeliveryIntent::Return { shown, shown_reason }
                }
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

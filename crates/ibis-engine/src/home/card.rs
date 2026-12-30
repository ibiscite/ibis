//! The one card of a window: what is being decided, and who answers for it.
//! Edits name a card. A press confirms exactly the revision on screen.
use super::*;
use crate::home::library::{intake::Proposal, merge::Selection};

pub(super) type Pending = Arc<Mutex<Option<Held>>>;

/// A report stays on screen when a Library sheet opens.
pub(super) type Pages = Arc<Mutex<Option<(Export, HomeCard)>>>;
pub(super) enum Export {
    Pages(String),
    Text,
}

/// What stands behind the card on screen.
pub(super) enum Held {
    Merge(Box<Selection>),
    Intake(Box<Proposal>),
    Ability(Box<ability::Proposed>),
}

impl Held {
    fn accepts(&self, revision: u64, act: &CardAct) -> bool {
        self.revision() == revision
            || (!writes(act)
                && revision
                    == match self {
                        Self::Merge(held) => held.base(),
                        Self::Intake(held) => held.base,
                        Self::Ability(held) => held.base,
                    })
    }

    pub(super) fn revision(&self) -> u64 {
        match self {
            Self::Merge(held) => held.revision(),
            Self::Intake(held) => held.revision(),
            Self::Ability(held) => held.revision,
        }
    }
}

/// Any button can save. A cancelled preparation is withdrawn separately.
pub(super) fn writes(act: &CardAct) -> bool {
    matches!(act, CardAct::Press { .. })
}

pub(super) fn supersedes(work: &HomeWork, job: &HomeJobState) -> bool {
    let (HomeWork::Card { revision, act, .. }, Some(HomeResult::Card { card })) = (work, &job.result) else {
        return false;
    };
    matches!(act, CardAct::Set { .. } | CardAct::Open { .. } | CardAct::Choose { .. })
        && (*revision == card.base || *revision == card.revision)
}

impl Work {
    /// Answer edits before starting a worker. A lookup still has work to do,
    /// so it publishes the editable review alongside its progress.
    pub(super) fn start_card(&self, work: &HomeWork, job: &mut Job) -> bool {
        let HomeWork::Card { revision, act, typed } = work else {
            return false;
        };
        if let Some(answer) = self.answer_held(None, *revision, act, typed) {
            let state = Arc::make_mut(&mut job.state);
            state.result = Some(answer);
            state.status = self.words.get("home-done");
            state.running = false;
            state.cancellable = false;
            return true;
        }
        if let Some(Held::Intake(held)) = self.card.recover_lock().as_mut()
            && let Some(card) = held.preparing(self.words, *revision, act, typed)
        {
            Arc::make_mut(&mut job.state).result = Some(HomeResult::Card { card: Box::new(card) });
        }
        false
    }

    /// Publish the new decisions only with this job's final answer. A replaced
    /// or cancelled worker cannot leave its proposal behind the visible card.
    pub(in crate::home) fn hold_intake(&self, proposal: Proposal) {
        if self.progress.id == 0 {
            *self.card.recover_lock() = Some(Held::Intake(Box::new(proposal)));
        } else {
            self.progress
                .update(|job, _| job.prepared = Some((self.card.clone(), Box::new(proposal))));
        }
    }
}

pub(super) fn button(role: CardRole, label: String, enabled: bool) -> CardButton {
    CardButton {
        explicit: false,
        role,
        lost: None,
        label,
        enabled,
        ask: None,
    }
}

/// A line that only says something.
pub(super) fn note(id: String, text: String) -> CardRow {
    CardRow {
        id,
        details: vec![text],
        ..Default::default()
    }
}

/// The row that starts with the keyboard.
pub(super) fn first_tick(rows: &[CardRow]) -> Option<String> {
    let mut rows = rows.iter();
    rows.find(|row| row.tick.is_some_and(|tick| tick.enabled))
        .map(|row| row.id.clone())
}

impl Work {
    pub(super) fn card_ended(&self) -> String {
        self.words.get("home-card-ended")
    }

    /// Before the library opens, try what the held card can answer alone. The
    /// rest falls through to [`Self::answer_card`].
    pub(super) fn answer_held(
        &self,
        library: Option<&Path>,
        revision: u64,
        act: &CardAct,
        typed: &[CardTyped],
    ) -> Option<HomeResult> {
        if let CardAct::Choose { row, option } = act {
            return self.filter_page(revision, row, *option);
        }
        let (row, on) = match act {
            CardAct::Set { row, on } => (row, Some(*on)),
            CardAct::Open { row, .. } => (row, None),
            _ => return None,
        };
        if let Some(on) = on
            && let Some((_, card)) = self
                .pages_card
                .recover_lock()
                .as_mut()
                .filter(|(_, card)| card.revision == revision || card.base == revision)
        {
            let next = offers::revision().ok()?;
            card.rows.iter_mut().find(|r| r.id == *row)?.tick.as_mut()?.on = on;
            card.buttons[0].enabled = card.rows.iter().any(|r| r.tick.is_some_and(|t| t.on));
            card.focus = Some(row.clone());
            card.revision = next;
            return Some(HomeResult::Card {
                card: Box::new(card.clone()),
            });
        }
        let place = row.parse().ok()?;
        let mut held = self.card.recover_lock();
        // If the answers crossed, edit the rows that were actually on
        // screen. A lookup can reorder, split or join them.
        if let Some(Held::Intake(proposal)) = held.as_mut()
            && proposal
                .previous
                .as_ref()
                .is_some_and(|p| p.base == revision || p.revision() == revision)
        {
            let mut previous = proposal.previous.take()?;
            let card = previous.turn(self.words, place, act, typed)?;
            *proposal = previous;
            return Some(HomeResult::Card { card: Box::new(card) });
        }
        let card = match held.as_mut().filter(|held| held.accepts(revision, act))? {
            Held::Merge(held) => {
                let file = crate::chosen::file(library?).ok()?;
                held.tick(self.words, &file, place, on?)?
            }
            Held::Ability(_) => return None,
            Held::Intake(held) => held.turn(self.words, place, act, typed)?,
        };
        Some(HomeResult::Card { card: Box::new(card) })
    }

    /// The page corrections on screen: nothing is ticked, and Save waits for a tick.
    pub(crate) fn show_pages(
        &self,
        path: &str,
        heading: String,
        rows: Vec<CardRow>,
        save: String,
        ask: CardAsk,
    ) -> Result<Box<HomeCard>, String> {
        let mut save = button(CardRole::Main, save, false);
        save.ask = Some(ask);
        let revision = offers::revision().map_err(|error| self.words.error(error))?;
        let card = HomeCard {
            base: revision,
            revision,
            heading,
            message: None,
            focus: first_tick(&rows),
            rows,
            buttons: vec![save],
        };
        *self.pages_card.recover_lock() = Some((Export::Pages(path.to_owned()), card.clone()));
        Ok(Box::new(card))
    }

    /// Keep the exact text on screen for Save, even if its source changes.
    pub(crate) fn text_card(&self, heading: String, text: String, ask: CardAsk) -> Result<Box<HomeCard>, String> {
        let revision = offers::revision().map_err(|error| self.words.error(error))?;
        let mut save = button(CardRole::Main, self.words.get("preview-save-as"), true);
        save.ask = Some(ask);
        let card = HomeCard {
            base: revision,
            revision,
            heading,
            message: Some(text),
            focus: None,
            rows: Vec::new(),
            buttons: vec![save],
        };
        *self.pages_card.recover_lock() = Some((Export::Text, card.clone()));
        Ok(Box::new(card))
    }

    pub(crate) fn forget_pages(&self) {
        *self.pages_card.recover_lock() = None;
    }

    pub(super) fn page_path(&self, revision: u64) -> Option<String> {
        self.pages_card
            .recover_lock()
            .as_ref()
            .filter(|(_, card)| card.revision == revision)
            .and_then(|(export, _)| match export {
                Export::Pages(path) => Some(path.clone()),
                Export::Text => None,
            })
    }

    pub(super) fn answer_card(&self, revision: u64, act: CardAct, typed: &[CardTyped]) -> Result<HomeResult, String> {
        if matches!(act, CardAct::Refresh {}) {
            return self.refresh_page(revision);
        }
        if let CardAct::Press {
            button: CardRole::Main,
            file: Some(destination),
        } = &act
        {
            let pages = self.pages_card.recover_lock();
            if let Some((path, card)) = pages
                .as_ref()
                .filter(|(_, card)| card.revision == revision && card.buttons[0].enabled)
            {
                let Export::Pages(path) = path else {
                    let text = card.message.clone().ok_or_else(|| self.card_ended())?;
                    drop(pages);
                    self.write_references(destination, None, text.as_bytes())?;
                    return Ok(document::report(
                        self.words.get("home-done"),
                        vec![],
                        Some(destination.clone()),
                    ));
                };
                let chosen = card
                    .rows
                    .iter()
                    .filter(|row| row.tick.is_some_and(|t| t.on))
                    .map(|row| row.id.clone())
                    .collect();
                let path = path.clone();
                drop(pages);
                return self.save_pages(path, chosen, destination.clone());
            }
        }
        let held = self.card.recover_lock();
        match held.as_ref().filter(|held| held.accepts(revision, &act)) {
            Some(Held::Merge(merge)) => {
                let merge = merge.clone();
                drop(held);
                self.answer_merge(*merge, act)
            }
            Some(Held::Ability(proposed)) => {
                let proposed = proposed.clone();
                drop(held);
                self.answer_ability(*proposed, &act)
            }
            Some(Held::Intake(_)) => {
                drop(held);
                self.answer_intake(revision, &act, typed)
            }
            None => Err(self.card_ended()),
        }
    }
}

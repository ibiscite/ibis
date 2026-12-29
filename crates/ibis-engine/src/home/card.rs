//! The one card of a window: what is being decided, and who answers for it.
//! An app can only answer the card it was sent last.
use super::*;
use crate::home::library::{intake::Proposal, merge::Selection};

pub(super) type Pending = Arc<Mutex<Option<Held>>>;

/// A report stays on screen when a Library sheet opens.
pub(super) type Pages = Arc<Mutex<Option<(String, HomeCard)>>>;

/// What stands behind the card on screen.
pub(super) enum Held {
    Merge(Box<Selection>),
    Intake(Box<Proposal>),
    Ability(Box<ability::Proposed>),
}

impl Held {
    pub(super) fn revision(&self) -> u64 {
        match self {
            Self::Merge(held) => held.revision(),
            Self::Intake(held) => held.revision(),
            Self::Ability(held) => held.revision,
        }
    }
}

/// Whether an answer may change what lasts. Ticks and other ways on only redraw.
pub(super) fn writes(act: &CardAct) -> bool {
    matches!(
        act,
        CardAct::Press {
            button: CardRole::Main,
            ..
        }
    )
}

pub(super) fn button(role: CardRole, label: String, enabled: bool) -> CardButton {
    CardButton {
        role,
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
            CardAct::Open { row } => (row, None),
            _ => return None,
        };
        if let Some(on) = on
            && let Some((_, card)) = self
                .pages_card
                .recover_lock()
                .as_mut()
                .filter(|(_, card)| card.revision == revision)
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
        let card = match held.as_mut().filter(|held| held.revision() == revision)? {
            Held::Merge(held) => {
                let file = crate::chosen::file(library?).ok()?;
                held.tick(self.words, &file, place, on?)?
            }
            Held::Ability(_) => return None,
            Held::Intake(held) => held.turn(self.words, place, on, typed)?,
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
        let card = HomeCard {
            revision: offers::revision().map_err(|error| self.words.error(error))?,
            heading,
            message: None,
            focus: first_tick(&rows),
            rows,
            buttons: vec![save],
        };
        *self.pages_card.recover_lock() = Some((path.to_owned(), card.clone()));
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
            .map(|(path, _)| path.clone())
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
        match held.as_ref().filter(|held| held.revision() == revision) {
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

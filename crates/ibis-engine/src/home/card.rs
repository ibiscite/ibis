//! The one card of a window: what is being decided, and who answers for it.
//! An app can only answer the card it was sent last.
use super::*;
use crate::home::library::{intake::Proposal, merge::Selection};

pub(super) type Pending = Arc<Mutex<Option<Held>>>;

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
        lost: None,
        label,
        enabled,
        extensions: Vec::new(),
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
        let (CardAct::Tick { row } | CardAct::Open { row }) = act else {
            return None;
        };
        let place = row.parse().ok()?;
        let mut held = self.card.recover_lock();
        let card = match held.as_mut().filter(|held| held.revision() == revision)? {
            Held::Merge(held) if matches!(act, CardAct::Tick { .. }) => {
                let file = crate::chosen::file(library?).ok()?;
                held.tick(self.words, &file, place)?
            }
            Held::Merge(_) | Held::Ability(_) => return None,
            Held::Intake(held) => held.turn(self.words, place, matches!(act, CardAct::Open { .. }), typed)?,
        };
        Some(HomeResult::Card { card: Box::new(card) })
    }

    pub(super) fn answer_card(&self, revision: u64, act: CardAct, typed: &[CardTyped]) -> Result<HomeResult, String> {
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

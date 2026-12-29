//! An ability's change on a card, drawn from nothing but what it would write.
use super::*;
use crate::abilities::{self, Ability, Takes};
use crate::home::card::Held;
use ibis_core::contract::ability::{AbilityOffer, ShownChange, ShownEdit};
use ibis_core::contract::write::Claim;

#[derive(Clone)]
pub(super) struct Proposed {
    pub revision: u64,
    request: AbilityRequest,
    /// The projects it could go to. The chosen one is in the request.
    projects: Vec<String>,
}

/// What a person can do with the chosen references.
pub(super) fn for_works(words: Words, saved: &settings::Settings, zotero: bool) -> Vec<AbilityOffer> {
    let projects = !settings::writings::taking(saved).is_empty();
    let offered = |ability: &&&Ability| {
        ability.takes.contains(&Takes::Works)
            && ability.reads.allows(zotero)
            && (projects || !ability.takes.contains(&Takes::Project))
    };
    abilities::ALL
        .iter()
        .filter(offered)
        .map(|ability| ability.offer(words))
        .collect()
}

impl Work {
    pub(super) fn run_ability(&self, id: String, items: Vec<ItemRef>) -> Result<HomeResult, String> {
        let mut request = AbilityRequest::of(&id);
        request.items = items.into_iter().map(ItemSelector::Id).collect();
        let mut projects = Vec::new();
        if abilities::find(&id).is_some_and(|ability| ability.takes.contains(&Takes::Project)) {
            let loaded = settings::load(&self.settings);
            projects = loaded.cites().map(settings::writings::taking).unwrap_or_default();
            request.project = projects.first().cloned();
            if projects.is_empty() {
                return Err(self.words.get("home-report-changed"));
            }
        }
        self.propose(Proposed {
            revision: 0,
            request,
            projects,
        })
    }

    pub(super) fn answer_ability(&self, mut held: Proposed, act: &CardAct) -> Result<HomeResult, String> {
        match act {
            CardAct::Tick { row } => {
                let project = row.parse().ok().and_then(|row: usize| held.projects.get(row));
                held.request.project = Some(project.ok_or_else(|| self.card_ended())?.clone());
                // The yes was for the other one.
                held.request.yes = None;
                self.propose(held)
            }
            CardAct::Press {
                button: CardRole::Main,
                file: None,
            } if held.request.yes.is_some() => self.propose(held),
            _ => Err(self.card_ended()),
        }
    }

    /// Show what the request would change, or make it when it brings a yes.
    fn propose(&self, mut held: Proposed) -> Result<HomeResult, String> {
        let agreed = held.request.yes.is_some();
        let ran = self.engine.ability(&held.request, self.words.0, &self.cancel);
        let change = match ran.map_err(|error| self.words.error(error))?.value {
            AbilityAnswer::Rows(rows) => return Ok(HomeResult::Rows { rows }),
            AbilityAnswer::Change(change) => change,
            // The Share sheet offers those, with a pack.
            AbilityAnswer::Send(_) => return Err(self.card_ended()),
        };
        if agreed {
            *self.card.recover_lock() = None;
            if held.request.project.is_some()
                && let Some(made) = &change.made
            {
                self.remember_project(made);
            }
            let whole = Claim::all_done(&change.claims);
            return Ok(HomeResult::LibraryChanged {
                problem: !whole,
                message: match whole {
                    true => self.words.with("home-change-made", &[("change", &change.title)]),
                    false => crate::catalogue::left(Some(self.words.0), &[], &change.claims).unwrap_or_default(),
                },
                items: Vec::new(),
                undo: change.made.and_then(|made| self.undoable(&made)),
            });
        }
        held.request.yes = change.yes.clone();
        // A press is only for the card it was made on.
        held.revision = offers::revision().map_err(|error| self.words.error(error))?;
        let card = self.change_card(&held, &change);
        *self.card.recover_lock() = Some(Held::Ability(Box::new(held)));
        Ok(HomeResult::Card { card: Box::new(card) })
    }

    fn change_card(&self, held: &Proposed, change: &ShownChange) -> HomeCard {
        let mut rows = Vec::new();
        if held.projects.len() > 1 {
            rows.extend(held.projects.iter().enumerate().map(|(place, project)| CardRow {
                id: place.to_string(),
                tick: Some(CardTick {
                    on: held.request.project.as_ref() == Some(project),
                    enabled: true,
                }),
                title: Some(project.clone()),
                ..Default::default()
            }));
        }
        for (place, document) in change.documents.iter().enumerate() {
            rows.push(CardRow {
                id: format!("document-{place}"),
                heading: Some(document.name.clone()),
                details: document.edits.iter().flat_map(lines).collect(),
                ..Default::default()
            });
        }
        let mut buttons = Vec::new();
        if change.yes.is_some() {
            buttons.push(card::button(CardRole::Main, self.words.get("ai-change-yes"), true));
        }
        buttons.push(card::button(CardRole::Cancel, self.words.get("home-cancel"), true));
        let chosen = rows.iter().find(|row| row.tick.is_some_and(|tick| tick.on));
        HomeCard {
            revision: held.revision,
            heading: change.title.clone(),
            message: (!change.notices.is_empty()).then(|| change.notices.join(" ")),
            focus: chosen.map(|row| row.id.clone()),
            rows,
            buttons,
        }
    }
}

/// What is new stands alone. What replaces something shows both.
fn lines(edit: &ShownEdit) -> Vec<String> {
    let signed = |sign: &str, text: &Option<String>| -> Vec<String> {
        let text = text.as_deref().unwrap_or_default();
        text.lines().map(|line| format!("{sign}{line}")).collect()
    };
    match &edit.before {
        None => signed("", &edit.after),
        Some(_) => [signed("- ", &edit.before), signed("+ ", &edit.after)].concat(),
    }
}

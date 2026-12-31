//! From an ability's plan to a change: shown whole, agreed to by a person, made.
//! Nothing here knows which ability planned it.
use super::{Ability, Answer, Plan};
use crate::catalogue::text_in;
use crate::logbook::waiting::{Became, Waiting};
use crate::logbook::{Change, Document, Record, State, Step, Text};
use crate::request::AbilityRequest;
use crate::settings::{self, agent_access};
use crate::write::{Proposals, Source, WriteError, WriteProblem, project};
use crate::{Cancellation, Engine};
use ibis_core::contract::ability::{ShownChange, ShownDocument, ShownEdit};
use ibis_core::contract::system_actions::{AiAddition, AiAdditionConfirmation, AiAdditionDecision, AiReviewChoice};
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, Language};
use serde::Serialize;
use std::path::Path;

/// What an AI app hears of a change it asked for.
#[derive(Debug, Clone, Serialize)]
pub struct Asked {
    /// None when nothing had to be asked.
    pub addition: Option<Fingerprint>,
    pub status: AskedStatus,
    pub title: String,
    /// What the change leaves out, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskedStatus {
    /// It is so already.
    Nothing,
    Pending,
    Applied,
    /// Look in the document: Ibis can't tell.
    Unknown,
    Rejected,
    Undone,
}

fn name(document: &Document) -> String {
    let file = document.file().map(crate::service::project_name);
    file.unwrap_or_else(|| document.place())
}

/// The places a change touches, by name. A change of a whole document has only that.
fn spots(documents: &[ShownDocument]) -> String {
    let named = documents.iter().flat_map(|document| {
        let edits = document.edits.iter();
        edits.map(|edit| {
            if edit.spot.is_empty() {
                &document.name
            } else {
                &edit.spot
            }
        })
    });
    named.map(String::as_str).collect::<Vec<_>>().join(", ")
}

fn documents(steps: &[Step]) -> Vec<ShownDocument> {
    let side = |text: &Option<Text>| {
        let text = text.as_ref()?.text.as_deref()?;
        Some(text.trim().to_owned())
    };
    let shown = |step: &Step| {
        let edits = step.edits.iter().map(|edit| ShownEdit {
            spot: crate::logbook::text::spot_name(&step.document, &edit.spot).to_owned(),
            before: side(&edit.before),
            after: side(&edit.after),
        });
        ShownDocument {
            name: name(&step.document),
            edits: edits.collect(),
        }
    };
    steps.iter().map(shown).collect()
}

/// Everything a change does, as text: `+` is new, `-` goes. It names the real
/// file, since two can share a name.
fn told(change: &Change) -> String {
    let mut lines = Vec::new();
    for (step, document) in change.steps.iter().zip(documents(&change.steps)) {
        lines.push(step.document.place());
        for edit in document.edits {
            for (sign, text) in [("-", edit.before), ("+", edit.after)] {
                let text = text.unwrap_or_default();
                lines.extend(text.lines().map(|line| format!("{sign} {line}")));
            }
        }
    }
    lines.join("\n")
}

impl Engine {
    pub(super) fn shown_or_made(
        &self,
        action: &str,
        plan: Plan,
        yes: Option<&Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<ShownChange, EngineError> {
        let mut shown = ShownChange {
            title: plan.title.clone(),
            notices: plan.notices,
            yes: None,
            made: None,
            can_undo: false,
            claims: Vec::new(),
            documents: documents(&plan.steps),
        };
        if plan.steps.is_empty() {
            // Someone else did it since it was shown.
            return match yes {
                Some(_) => Err(WriteProblem::Changed.into()),
                None => Ok(shown),
            };
        }
        let mut change = Change::by_person(action, plan.title, plan.steps)?;
        change.undo = plan.undo;
        match yes {
            None => shown.yes = Some(change.yes),
            Some(yes) if *yes == change.yes => {
                let store = self.project_store()?.lock()?;
                let receipt = project::make(&store, change, &|| not_cancelled(cancel))?;
                shown.can_undo = store.logbook().undo_lasts(&receipt.change);
                shown.made = Some(receipt.change);
                shown.claims = receipt.claims;
            }
            Some(_) => return Err(WriteProblem::Changed.into()),
        }
        Ok(shown)
    }

    /// Run an ability for an AI app. A change waits for a person.
    pub fn ability_for_app(
        &self,
        ability: &'static Ability,
        request: &AbilityRequest,
        source: Source,
        cancel: &Cancellation,
    ) -> Result<Asked, EngineError> {
        if !matches!(ability.for_apps, Some(super::AppTool::Propose { .. }))
            || request.id != ability.id
            || request.yes.is_some()
        {
            return Err(ErrorCode::BadInput.into());
        }
        let settings = self.write_settings()?;
        let check = || {
            if settings::load(&settings)
                .cites()
                .is_ok_and(|saved| agent_access::adding_enabled(saved, &source.app))
            {
                Ok(())
            } else {
                Err(EngineError::from(WriteProblem::AddingDisabled))
            }
        };
        check()?;
        let answer = self.run_ability(request, crate::catalogue::language(), super::Origin::App, cancel);
        check()?;
        let answer = answer?;
        // What an ability reads never goes to an app this way.
        let Answer::Change(plan) = answer.value else {
            return Err(ErrorCode::BadInput.into());
        };
        let title = plan.title;
        if plan.steps.is_empty() {
            return Ok(Asked {
                addition: None,
                status: AskedStatus::Nothing,
                title,
                notices: plan.notices,
            });
        }
        let mut change = Change::by_person(ability.id, title.clone(), plan.steps)?;
        change.proposed_by = Some(source.app);
        not_cancelled(cancel)?;
        may(&settings, &change)?;
        let logbook = Proposals::beside(&settings).logbook();
        Ok(Asked {
            addition: Some(logbook.propose(source.name, change, plan.notices.clone())?),
            status: AskedStatus::Pending,
            title,
            notices: plan.notices,
        })
    }

    /// What a person decides about a change an app asked for. None when `id` is no such change.
    pub(crate) fn decide_change(
        &self,
        settings: &Path,
        id: &str,
        decision: Decision,
        cancel: &Cancellation,
    ) -> Option<Result<(), WriteError>> {
        let id: Fingerprint = serde_json::from_value(id.into()).ok()?;
        Proposals::beside(settings).logbook().asked(&id)?;
        Some(self.decide_asked(settings, &id, decision, cancel))
    }

    fn decide_asked(
        &self,
        settings: &Path,
        id: &Fingerprint,
        decision: Decision,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        let store = Proposals::beside(settings).lock()?;
        let logbook = store.logbook();
        let waiting = logbook.asked(id).ok_or(WriteProblem::UnknownProposal)?;
        match (decision, waiting.became) {
            (Decision::No, Became::Undecided) => logbook.decide(id, Became::Declined),
            (Decision::Yes, Became::Undecided) => {
                let change = Change {
                    answers: Some(id.clone()),
                    ..waiting.change
                };
                let check = || {
                    not_cancelled(cancel)?;
                    may(settings, &change)?;
                    project::still_new(&change)
                };
                check()?;
                let change = project::make(&store, change.clone(), &check)?.change;
                // The logbook has it, also where this can't be noted now.
                let _ = logbook.decide(id, Became::Made { change, seen: false });
                Ok(())
            }
            (Decision::Keep, Became::Made { change, .. }) => logbook.decide(id, Became::Made { change, seen: true }),
            (Decision::TakeBack, Became::Made { change, .. }) => {
                drop(store);
                let offer = crate::write::undo::offer(&Proposals::beside(settings), &change);
                let offer = offer.ok_or(WriteProblem::Changed)?;
                let undone = self.undo_change(settings, &offer, cancel)?;
                // It stays where a person sees it, so they hear that it did.
                if undone.refused() {
                    return Err(WriteProblem::Changed.into());
                }
                Ok(())
            }
            _ => Err(WriteProblem::Decided.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Yes,
    No,
    Keep,
    TakeBack,
}

fn not_cancelled(cancel: &Cancellation) -> Result<(), WriteError> {
    Ok(cancel.check().map_err(|_| WriteProblem::Cancelled)?)
}

/// Compare a logbook target with the saved place, without following a new link.
/// Windows canonicalizes a drive path with a verbatim prefix.
pub(crate) fn project_takes(
    saved: &settings::Settings,
    file: &Path,
    resolve: impl Fn(&Path) -> crate::chosen::Chosen,
) -> bool {
    let place = crate::chosen::Chosen::saved(file);
    saved
        .device
        .writings
        .iter()
        .filter(|p| p.appends())
        .filter_map(|p| p.bibliography.as_deref())
        .any(|path| resolve(path) == place)
}

/// Whether the app that asked may still ask, and its documents still take it.
fn may(settings: &Path, change: &Change) -> Result<(), WriteError> {
    let loaded = settings::load(settings);
    let saved = loaded.cites().map_err(|_| WriteProblem::AddingDisabled)?;
    let app = change.proposed_by.as_deref().ok_or(WriteProblem::Invalid)?;
    if !agent_access::adding_enabled(saved, app) {
        return Err(WriteProblem::AddingDisabled.into());
    }
    // Pin a followed link before proposing a change. Merely listing Undo
    // uses the already followed settings and must not save them.
    let pin = |path: &Path| crate::chosen::Chosen::saved(&settings::keep_followed(settings, path));
    let taken = |document: &Document| document.file().is_some_and(|file| project_takes(saved, file, pin));
    if !change.steps.iter().all(|step| taken(&step.document)) {
        return Err(WriteProblem::NoTarget.into());
    }
    Ok(())
}

/// The questions apps have asked and nobody has answered, for the window where
/// a person answers all of them.
pub(crate) fn confirmations(settings: &Path, language: Language) -> Vec<AiAdditionConfirmation> {
    let word = |id, args: &[(&str, &str)]| text_in(language, id, None, args).unwrap_or_default();
    let waiting = Proposals::beside(settings).logbook().waiting();
    let open = waiting
        .into_iter()
        .filter(|(_, asked)| asked.became == Became::Undecided);
    open.map(|(id, asked)| {
        let id = id.as_str().to_owned();
        let mut choices = vec![AiReviewChoice {
            label: word("ai-change-no", &[]),
            decision: AiAdditionDecision::DontAdd { id: id.clone() },
        }];
        let mut change = told(&asked.change);
        for notice in &asked.notices {
            change = format!("{change}\n{notice}");
        }
        if may(settings, &asked.change).is_ok() && project::still_fits(&asked.change).is_ok() {
            choices.push(AiReviewChoice {
                label: word("ai-change-yes", &[]),
                decision: AiAdditionDecision::Add { id: id.clone() },
            });
        } else {
            change = format!("{change}\n{}", word("ai-change-too-late", &[]));
        }
        AiAdditionConfirmation {
            id,
            title: word("ai-change-title", &[("app", &asked.app)]),
            explanation: word(
                "ai-change-message",
                &[("title", &asked.change.title), ("change", &change)],
            ),
            choices,
        }
    })
    .collect()
}

/// Those a person said yes to and has not looked at since, the newest first.
pub(crate) fn to_review(settings: &Path) -> Vec<AiAddition> {
    let logbook = Proposals::beside(settings).logbook();
    let made = logbook.waiting().into_iter().rev();
    made.filter(|(_, asked)| matches!(asked.became, Became::Made { seen: false, .. }))
        .filter_map(|(id, asked)| {
            let record = logbook.made(&asked)?;
            record.undoable().then(|| AiAddition {
                id: id.as_str().to_owned(),
                title: spots(&documents(&record.change.steps)),
                detail: format!("{} · {}", asked.app, record.change.title),
            })
        })
        .collect()
}

/// What became of everything `app` asked for, the newest first.
pub fn asked_by(settings: &Path, app: &str) -> Vec<Asked> {
    let logbook = Proposals::beside(settings).logbook();
    let mine = logbook.waiting().into_iter().rev();
    mine.filter(|(_, waiting)| waiting.change.proposed_by.as_deref() == Some(app))
        .map(|(addition, waiting)| Asked {
            addition: Some(addition),
            status: status(&waiting, logbook.made(&waiting).map(|record| record.states)),
            title: logbook.made(&waiting).map_or(waiting.change.title, |r| r.change.title),
            notices: waiting.notices,
        })
        .collect()
}

fn status(waiting: &Waiting, states: Option<Vec<Vec<State>>>) -> AskedStatus {
    match (&waiting.became, states) {
        (Became::Undecided, _) => AskedStatus::Pending,
        (Became::Declined, _) => AskedStatus::Rejected,
        (Became::Made { .. }, Some(states)) => {
            let all = |is: fn(&State) -> bool| states.iter().flatten().all(is);
            if all(|state| matches!(state, State::Done | State::Left(_))) {
                AskedStatus::Applied
            } else if all(|state| matches!(state, State::TakenBack | State::Gone)) {
                AskedStatus::Undone
            } else {
                AskedStatus::Unknown
            }
        }
        // So old that the logbook let go of it, and of what became of it since.
        (Became::Made { .. }, None) => AskedStatus::Unknown,
    }
}

/// The newest change that can still be taken back, as `undo` names it.
pub fn newest(settings: &Path) -> Option<String> {
    let store = Proposals::beside(settings);
    // A crash can have stopped an earlier try.
    store.settle();
    let (id, _) = store.logbook().undoable().pop()?;
    Some(id.as_str().to_owned())
}

/// What `undo` of this change takes back, and from which documents.
pub fn undoes(settings: &Path, id: &str) -> Option<(String, String)> {
    let id = serde_json::from_value(id.into()).ok()?;
    let store = Proposals::beside(settings);
    // A crash can have stopped an earlier try.
    store.settle();
    let record = store.logbook().record(&id).filter(Record::undoable)?;
    let documents = documents(&record.change.steps);
    let names: Vec<_> = documents.iter().map(|document| document.name.as_str()).collect();
    // One reference is named by its title, where the request still has it.
    let asked = store.list().unwrap_or_default().into_iter().find(|asked| {
        let made = asked.change().cloned();
        made.or_else(|| crate::write::undo::of_zotero(&store, &asked.id))
            .as_ref()
            == Some(&id)
    });
    let title = asked.map(|asked| asked.title().to_owned());
    let title = title.filter(|title| !title.is_empty());
    Some((title.unwrap_or_else(|| spots(&documents)), names.join(", ")))
}

/// Take a change back by its record alone, and say what became of each place.
pub(crate) fn undo(
    engine: &Engine,
    settings: &Path,
    id: &str,
    cancel: &Cancellation,
) -> Result<crate::write::undo::Undone, WriteError> {
    let offer = undoes(settings, id).and_then(|_| {
        let id = serde_json::from_value(id.into()).ok()?;
        crate::write::undo::offer(&Proposals::beside(settings), &id)
    });
    let offer = offer.ok_or(WriteProblem::NothingToUndo)?;
    let undone = engine.undo_change(settings, &offer, cancel)?;
    // A file made for this one addition goes with it, once nothing is left in it.
    if std::fs::metadata(&offer.file).is_ok_and(|file| file.is_file() && file.len() == 0) {
        let made = crate::write::undo::offers(&Proposals::beside(settings));
        let made = made.into_iter().find(|made| {
            made.file == offer.file
                && matches!(&made.step, crate::write::undo::Step::Named { action, .. } if action == crate::write::add::MADE_FOR)
        });
        if let Some(made) = made {
            // Left behind, it is only an empty file.
            let _ = engine.undo_change(settings, &made, cancel);
        }
    }
    Ok(undone)
}

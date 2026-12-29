//! Compare with the set the window offered, using the ordinary manuscript check.
use super::{Ability, Draft, Online, Reads, Run, Takes};
use crate::CheckResult;
use crate::home::Work;
use crate::request::AbilityRequest;
use ibis_core::contract::EngineError;
use ibis_core::contract::home::HomeResult;

pub(super) static ABILITY: Ability = Ability {
    id: "compare-set",
    mode: Some("check --set"),
    docs: "Compare citations with a saved reference set.",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document, Takes::SecondFile],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: None,
    run: Run::Review { offers, run },
};

fn offers(draft: &Draft) -> Result<Vec<AbilityRequest>, EngineError> {
    // Source comments stay within the chosen file and library.
    if draft.check.online.is_none()
        || !matches!(&draft.check.result, CheckResult::Checked(found) if found.read.citations > 0)
    {
        return Ok(Vec::new());
    }
    let sets = draft.engine.sets_beside(draft.path, draft.set, draft.cancel)?;
    Ok(sets
        .into_iter()
        .map(|set| AbilityRequest {
            second: Some(set),
            ..AbilityRequest::of(ABILITY.id)
        })
        .collect())
}

fn run(work: &Work, request: AbilityRequest) -> Result<HomeResult, String> {
    let document = work.offered_document(&request)?;
    work.check_against(
        document,
        false,
        request.second.as_deref().map(|file| (file, "compare-set-unreadable")),
    )
}

#[cfg(test)]
mod tests;

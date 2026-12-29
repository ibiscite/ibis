//! Adds references from the open libraries to a project's own `.bib`.
use super::{Ability, Answer, Known, Online, Plan, Reads, Run, Takes};
use crate::health::Checked;
use ibis_core::contract::EngineError;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "add-to-project",
    docs: "Add references from the open libraries to a project's .bib file, each under its own citation key. Shows the entries first; one Undo takes them out.",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::AnyLibrary,
    takes: &[Takes::Project, Takes::Works],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: Some(
        "Propose references from search for the .bib file of a saved project. Use the exact project name from libraries. The user sees every entry and confirms in Ibis; nothing is added before.",
    ),
    run: Run::Plan(plan),
};

fn plan(known: &Known) -> Result<Checked<Answer>, EngineError> {
    let project = known.project()?;
    let adding = known.adding()?;
    let there = |key: &String| known.word_with("add-to-project-there", &[("key", key), ("project", &project.name)]);
    use crate::logbook::Undo;
    let undo = match known.origin {
        super::Origin::Window(_) => known.engine.library_print().map_or(Undo::Here, Undo::Library),
        _ => Undo::Here,
    };
    known.checked(Answer::Change(Plan {
        undo,
        title: known.word_with("add-to-project-title-for", &[("project", &project.name)]),
        notices: adding.there.iter().map(there).collect(),
        steps: adding.step.into_iter().collect(),
    }))
}

#[cfg(test)]
mod tests;

//! Adds references from the open libraries to a project's own `.bib`.
use super::{Ability, Answer, Known, Plan, Reads, Run, Takes};
use crate::health::Checked;
use ibis_core::contract::EngineError;

pub(super) static ABILITY: Ability = Ability {
    id: "add-to-project",
    docs: "Add references from the open libraries to a project's .bib file, each under its own citation key. Shows the entries first; one Undo takes them out.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Project, Takes::Works],
    for_apps: Some(
        "Propose references from search for the .bib file of a saved project. Use the exact project name from libraries. The user sees every entry and confirms in Ibis; nothing is added before.",
    ),
    run: Run::Plan(plan),
};

fn plan(known: &Known) -> Result<Checked<Answer>, EngineError> {
    let project = known.project()?;
    let mut notices = Vec::new();
    let mut new = Vec::new();
    for work in known.works() {
        // A co-author's key for the same work wins.
        match project.file.read.key_of(work) {
            Some(key) => {
                notices.push(known.word_with("add-to-project-there", &[("key", key), ("project", &project.name)]))
            }
            None => new.push(work),
        }
    }
    let adding = known.adding(&new)?;
    notices.extend(
        adding
            .there
            .iter()
            .map(|key| known.word_with("add-to-project-there", &[("key", key), ("project", &project.name)])),
    );
    known.checked(Answer::Change(Plan {
        title: known.word_with("add-to-project-title-for", &[("project", &project.name)]),
        notices,
        steps: adding.step.into_iter().collect(),
    }))
}

#[cfg(test)]
mod tests;

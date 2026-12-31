//! Adds references from the open libraries to a project's own `.bib`.
use super::{Ability, Answer, Known, Online, Plan, Reads, Run, Takes};
use crate::health::Checked;
use ibis_core::contract::EngineError;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "add-to-project",
    docs: "Add references from the open libraries to a project's .bib file, each under its own citation key. Shows the entries first; one Undo takes them out.",
    help: include_str!("help.md"),
    after_help: Some("Examples:\n  ibis add-to-project thesis.bib vale2024lanterns --file refs.bib"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Project, Takes::Works],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: Some(super::AppTool::Propose {
        name: "add_to_project",
        description: "Propose references from search for the .bib file of a saved project. Use the exact project name from libraries. The user sees every entry and confirms in Ibis; nothing is added before.",
    }),
    run: Run::Project {
        plan,
        missing,
        command: &Command {
            verb: "add",
            about: Some("Add library references under the keys a manuscript already cites"),
            after: Some(
                "Each CITED=SOURCE writes the open libraries' reference SOURCE (its citation key) as a\n\
                 new entry under CITED, the key the manuscript uses, so the citation resolves without\n\
                 editing the manuscript. Existing entries are never changed; a key the file has is refused.\n\
                 ibis check suggests SOURCE for each missing key.\n\n\
                 Example:\n  \
                 ibis bib add refs.bib lin2021lantern=lin-lanterns",
            ),
            arguments: &[Argument {
                name: "entries",
                field: "entries",
                value: "CITED=SOURCE",
                help: "The key the manuscript cites, = and the library reference's citation key",
                kind: Kind::Entries(entry),
            }],
        },
    },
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

use super::bib::{Argument, Command, Kind, Missing, Review};
use crate::{
    DocumentProblem, Finding,
    chosen::Chosen,
    home::Target,
    request::{BibRequest, CitedAs, ItemSelector},
};
use ibis_core::contract::{change::ChangePresentation, home::HomeBatch};
use std::path::{Path, PathBuf};

fn entry(pair: &str) -> Option<CitedAs> {
    let (key, source) = pair.split_once('=')?;
    (!key.trim().is_empty() && !source.trim().is_empty()).then(|| CitedAs {
        key: key.trim().into(),
        item: ItemSelector::Key(source.trim().into()),
    })
}

/// The manuscript's own `.bib` and, for each key it cites that neither an
/// open library nor that file holds, the one reference the key's words
/// clearly name. A likely typo is fixed in the manuscript instead.
fn missing(bibliography: &Path, document: &str, findings: &[Finding]) -> Option<Missing> {
    let wanted: Vec<(&str, &crate::MissingHelp)> = findings
        .iter()
        .filter(|finding| finding.problem == DocumentProblem::Missing)
        .filter_map(|finding| Some((finding.key.as_deref()?, finding.help.as_ref()?)))
        .filter(|(_, help)| help.decided && help.near_keys.is_empty())
        .collect();
    if wanted.is_empty() {
        return None;
    }
    // The person opened this document, so the file it names is theirs too,
    // wherever that is. The review shows its real place before any change.
    let file = PathBuf::from(Chosen::file(bibliography).ok()?);
    let text = std::fs::read_to_string(&file).ok()?;
    let bib = ibis_sources::bibtex_edit::BibFile::read(&text).ok()?;
    let mut additions: Vec<CitedAs> = Vec::new();
    for (key, help) in wanted {
        if !bib.key_unused(key) || additions.iter().any(|added| added.key.eq_ignore_ascii_case(key)) {
            continue;
        }
        if let Some(candidate) = help.candidates.first() {
            additions.push(CitedAs {
                key: key.to_owned(),
                item: ItemSelector::Id(candidate.item.clone()),
            });
        }
    }
    let review = |entries: Vec<CitedAs>| {
        let batch = entries.len() > 1;
        let (label, title, help) = if batch {
            ("home-review-changes", "home-review-changes", "add-to-project-file")
        } else {
            ("home-fix-add", "add-to-project-file", "home-review-help")
        };
        let batch = batch.then(|| HomeBatch {
            path: file.display().to_string(),
            name: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            entries: entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>().join(", "),
        });
        Target::Bib(Box::new(Review {
            label,
            title,
            help,
            batch,
            recheck: Some(document.into()),
            request: BibRequest::Add {
                path: file.clone(),
                entries,
                apply: None,
            },
        }))
    };
    if additions.is_empty() {
        return None;
    }
    let each = additions
        .iter()
        .map(|item| (item.key.clone(), review(vec![item.clone()])))
        .collect();
    let batch =
        (ChangePresentation::for_file(additions.len(), false) == ChangePresentation::Batch).then(|| review(additions));
    Some(Missing { each, batch })
}

#[cfg(test)]
mod tests;

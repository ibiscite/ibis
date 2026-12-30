//! An offer retains its exact inputs in the engine. The client gets only
//! the action and a revision-bound handle. A form can accept new text.
use super::{ALL, Run};
use crate::home::{Target, Work};
use ibis_core::contract::{Snapshot, home::*};
use std::{collections::BTreeMap, sync::Arc};

type Press = dyn Fn(&Work, Option<&[RecordValue]>) -> Result<HomeResult, String> + Send + Sync;
#[derive(Clone)]
pub(crate) struct Prepared {
    pub label_id: &'static str,
    pub label: String,
    pub help: String,
    pub line: Option<HomeLineChange>,
    pub optional: Option<String>,
    pub form: bool,
    pub writes: bool,
    pub cancellable: bool,
    pub run: Arc<Press>,
}

impl Prepared {
    pub fn action(&self, target: HomeTarget) -> HomeAction {
        HomeAction {
            target,
            line: self.line.clone(),
            batch: None,
            label: self.label.clone(),
            label_id: self.label_id.into(),
            help: self.help.clone(),
        }
    }
}
impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label_id)
    }
}
impl PartialEq for Prepared {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.run, &other.run)
    }
}

pub(crate) struct Checked<'a> {
    pub work: &'a Work,
    pub document: &'a HomeDocument,
    pub read: &'a crate::service::DocumentRead,
    pub snapshot: Option<&'a Snapshot>,
    pub marks: &'a [crate::service::OpenMark],
    pub actions: Vec<Target>,
    /// Indexed within this one immutable report.
    pub fixes: BTreeMap<usize, Target>,
}

impl Checked<'_> {
    pub fn offer(&mut self) -> Result<(), String> {
        for ability in ALL {
            if let Run::Document(offer) = ability.run {
                offer(self)?
            }
        }
        Ok(())
    }
}

pub(crate) struct Library {
    pub accepts: fn(&HomeLibraryChange) -> bool,
    pub writes: fn(&HomeLibraryChange) -> bool,
    pub button: Option<fn(&Work) -> Option<Target>>,
    pub run: fn(&Work, &HomeLibraryChange) -> Option<Result<HomeResult, String>>,
}

fn entries() -> impl Iterator<Item = (&'static super::Ability, &'static Library)> {
    ALL.iter().filter_map(|&a| match &a.run {
        Run::Library(entry) => Some((a, entry)),
        _ => None,
    })
}

pub(crate) fn attachment() -> Option<&'static super::Ability> {
    use super::Takes::{Entry, Pdf};
    entries()
        .find(|(ability, _)| ability.takes.contains(&Entry) && ability.takes.contains(&Pdf))
        .map(|(ability, _)| ability)
}

pub(crate) fn library_buttons(work: &Work) -> impl Iterator<Item = Target> + '_ {
    entries().filter_map(move |(_, entry)| entry.button?(work))
}

pub(crate) fn writes(change: &HomeLibraryChange) -> bool {
    matches!(change, HomeLibraryChange::Undo { .. })
        || entries().any(|(_, entry)| (entry.accepts)(change) && (entry.writes)(change))
}

pub(crate) fn library(work: &Work, change: &HomeLibraryChange) -> Result<HomeResult, String> {
    let run = |change: &HomeLibraryChange| {
        entries()
            .filter(|(_, entry)| (entry.accepts)(change))
            .find_map(|(_, entry)| (entry.run)(work, change))
    };
    run(change)
        .or_else(|| match change {
            HomeLibraryChange::DropFiles { paths } => run(&HomeLibraryChange::ReadIntake {
                paths: paths.clone(),
                text: String::new(),
            }),
            _ => None,
        })
        .unwrap_or_else(|| Err(work.words.get("home-report-changed")))
}

/// A system control supplies the typed input directly. Selection checks,
/// cancellation and destination replacement stay with the window session.
pub(crate) struct Task {
    pub accepts: fn(&HomeWork) -> bool,
    pub writes: bool,
    pub run: fn(
        &Work,
        HomeWork,
        &crate::settings::Settings,
        Option<&crate::settings::LibrarySetting>,
    ) -> Result<HomeResult, String>,
}

pub(crate) fn task(work: &HomeWork) -> Option<&'static Task> {
    ALL.iter().find_map(|ability| match &ability.run {
        Run::Window(task) if (task.accepts)(work) => Some(task),
        _ => None,
    })
}

pub(crate) struct Manuscript<'a> {
    pub document: HomeDocument,
    pub comparison: Option<(&'a std::path::Path, &'a str)>,
    pub allow_online: bool,
    pub check: crate::service::DocumentCheck,
    pub reviews: Vec<crate::request::AbilityRequest>,
    pub carry: Option<Target>,
}

impl Manuscript<'_> {
    pub fn report(self, work: &Work) -> Result<HomeResult, String> {
        let run = ALL
            .iter()
            .find_map(|ability| match ability.run {
                Run::Manuscript(run) => Some(run),
                _ => None,
            })
            .ok_or_else(|| work.words.get("home-report-changed"))?;
        run(work, self)
    }
}

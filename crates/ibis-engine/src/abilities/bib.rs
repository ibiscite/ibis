//! One review for a bibliography, whether the options came from the command
//! line, the open library or a finding. The writer owns validation and Undo.
use super::{ALL, Ability, Run};
use crate::home::{Target, Words};
use crate::request::{BibRequest, CitedAs};
use ibis_core::contract::{
    Fingerprint,
    change::EntryFields,
    home::{HomeAction, HomeBatch, HomeTarget},
};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Review {
    pub request: BibRequest,
    pub recheck: Option<String>,
    pub label: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub batch: Option<HomeBatch>,
}

impl Review {
    pub(crate) fn action(&self, words: Words, target: HomeTarget) -> HomeAction {
        let word = |id| match &self.request {
            BibRequest::Add { path, .. } => {
                words.with(id, &[("file", &path.file_name().unwrap_or_default().to_string_lossy())])
            }
            _ => words.get(id),
        };
        HomeAction {
            target,
            label_id: self.label.into(),
            label: word(self.title),
            help: word(self.help),
            batch: self.batch.clone(),
            line: None,
        }
    }

    pub(crate) fn confirm(&self, yes: Option<Fingerprint>) -> Option<(BibRequest, PathBuf)> {
        let mut request = self.request.clone();
        let file = match &mut request {
            BibRequest::Add { path, apply, .. } | BibRequest::Fix { path, apply, .. } => {
                *apply = yes;
                path.clone()
            }
            _ => return None,
        };
        Some((request, file))
    }
}

#[derive(Default)]
pub(crate) struct Missing {
    pub each: std::collections::BTreeMap<String, Target>,
    pub batch: Option<Target>,
}

pub(crate) fn missing(file: Option<&Path>, document: &str, findings: &[crate::Finding]) -> Missing {
    ALL.iter()
        .find_map(|ability| match ability.run {
            Run::Project { missing, .. } => missing(file?, document, findings),
            _ => None,
        })
        .unwrap_or_default()
}

/// Where the same command is available in the window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Menu,
    MissingKey,
    MissingPdf,
    Fields,
    Command,
}

pub struct Flag {
    pub name: &'static str,
    pub help: &'static str,
    pub conflicts: &'static [&'static str],
    pub set: Set,
}

pub enum Set {
    Field(&'static str, fn(&mut BibRequest)),
    Suggest(crate::Method),
}

pub fn suggestions() -> impl Iterator<Item = (&'static str, crate::Method)> {
    fixes()
        .flat_map(|(_, fix)| fix.flags)
        .filter_map(|flag| match flag.set {
            Set::Suggest(method) => Some((flag.name, method)),
            _ => None,
        })
}

/// The button selects its switches together. The CLI can select each alone.
/// A misspelled request field is a compile error on both paths.
macro_rules! flag {
    ($field:ident, $name:literal, $help:expr, $conflicts:expr) => {
        super::bib::Flag {
            name: $name,
            help: $help,
            conflicts: $conflicts,
            set: super::bib::Set::Field(stringify!($field), |request| {
                if let crate::request::BibRequest::Fix { $field, .. } = request {
                    *$field = true;
                }
            }),
        }
    };
}
pub(super) use flag;

pub struct Fix {
    pub flags: &'static [Flag],
    pub(crate) offer: Offer,
    pub(crate) label: &'static str,
    pub(crate) title: &'static str,
    pub(crate) order: u8,
}

pub fn fixes() -> impl Iterator<Item = (&'static Ability, &'static Fix)> {
    let mut all: Vec<_> = ALL
        .iter()
        .filter_map(|&ability| match ability.run {
            Run::Fix(fix) => Some((ability, fix)),
            _ => None,
        })
        .collect();
    all.sort_by_key(|(_, fix)| fix.order);
    all.into_iter()
}

impl Fix {
    fn review(&self, path: PathBuf, set: Vec<EntryFields>) -> Target {
        let mut request = BibRequest::Fix {
            path,
            set,
            keys: None,
            documents: vec![],
            journals: false,
            capitals: false,
            sort: false,
            files: false,
            pdfs: false,
            missing_keys: false,
            apply: None,
        };
        for flag in self.flags {
            if let Set::Field(_, apply) = flag.set {
                apply(&mut request);
            }
        }
        Target::Bib(Box::new(Review {
            request,
            label: self.label,
            title: self.title,
            help: "home-review-help",
            batch: None,
            recheck: None,
        }))
    }
}

pub(crate) fn menu(path: &Path, online: bool) -> impl Iterator<Item = Target> + '_ {
    fixes()
        .filter(move |(_, fix)| fix.offer == Offer::Menu || (online && fix.offer == Offer::MissingPdf))
        .map(|(_, fix)| fix.review(path.into(), vec![]))
}

pub(crate) fn offer(at: Offer, path: &Path, set: Vec<EntryFields>) -> Option<Target> {
    fixes()
        .find(|(_, fix)| fix.offer == at)
        .map(|(_, fix)| fix.review(path.into(), set))
}

/// Nested commands share the review, exact confirmation and Undo of `bib`.
pub struct Command {
    pub verb: &'static str,
    pub about: Option<&'static str>,
    pub after: Option<&'static str>,
    pub arguments: &'static [Argument],
}

pub struct Argument {
    pub name: &'static str,
    pub field: &'static str,
    pub value: &'static str,
    pub help: &'static str,
    pub kind: Kind,
}

pub enum Kind {
    Text,
    Repeated,
    Entries(fn(&str) -> Option<CitedAs>),
    Choice(&'static [&'static str]),
    Files,
    Source,
}

pub fn command(verb: &str) -> Option<(&'static Ability, &'static Command)> {
    ALL.iter().find_map(|&ability| match ability.run {
        Run::Bib(command) | Run::Project { command, .. } if command.verb == verb => Some((ability, command)),
        _ => None,
    })
}

pub type Keep = fn(
    &crate::Engine,
    &crate::write::Proposals,
    &Path,
    &std::collections::BTreeSet<String>,
    &crate::Cancellation,
) -> Result<crate::write::Kept, crate::write::WriteError>;

pub fn folder() -> Option<(&'static Ability, Keep)> {
    ALL.iter().find_map(|&ability| match ability.run {
        Run::Folder(keep) => Some((ability, keep)),
        _ => None,
    })
}

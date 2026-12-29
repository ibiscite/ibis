//! What Ibis can do, one folder each. A folder holds the ability's declaration, its work,
//! its words in every language, its help and its tests. `build.rs` finds the folders, so
//! nothing else names one: the command line, the windows and the AI apps read `ALL`.
//! To take an ability out, delete its folder. What it changed can still be undone.
//!
//! An ability reads and plans. It never writes: [`changes`] shows its plan, gets a
//! person's yes and makes it. One that sends files declares its services, and
//! [`sending`] does the same for them.
use crate::health::Checked;
use crate::home::Words;
use crate::logbook::Step;
use crate::request::{AbilityRequest, ItemSelector};
use crate::service::reading::Marked;
use crate::write::{WriteProblem, project};
use crate::{Cancellation, Engine};
use ibis_core::contract::ability::{AbilityAnswer, AbilityOffer, ShownRows};
use ibis_core::contract::{EngineError, ErrorCode, Language, LibraryId, Record};
use ibis_sources::project::other_doi;
use std::collections::BTreeSet;

pub mod changes;
pub mod sending;

include!(concat!(env!("OUT_DIR"), "/abilities.rs"));

pub struct Ability {
    /// The command, and the name on the wire. Its words start with it.
    pub id: &'static str,
    /// One catalogue line.
    pub docs: &'static str,
    /// Its section in the command line's guide, as Markdown.
    pub help: &'static str,
    pub reads: Reads,
    pub takes: &'static [Takes],
    /// What an AI app is told it is for. Without it no AI app gets it. An app can
    /// only ask for a change: a person says yes in Ibis.
    pub for_apps: Option<&'static str>,
    pub(crate) run: Run,
}

/// What it does when it is asked.
pub(crate) enum Run {
    /// Reads, then lists something or plans a change.
    Plan(fn(&Known) -> Result<Checked<Answer>, EngineError>),
    /// Sends a prepared pack to a service, after a person's yes. AI apps never get it.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    Send(&'static sending::Sends),
}

/// Every ability that sends a pack.
pub(crate) fn sends() -> impl Iterator<Item = &'static sending::Sends> {
    ALL.iter().filter_map(|ability| ability.sends())
}

/// What a person or an app names when they start an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// One project's `.bib`.
    Project,
    /// References from the open libraries.
    Works,
    /// A pack of references, and the service it goes to.
    Pack,
}

#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub(crate) enum Answer {
    Rows(ShownRows),
    Change(Plan),
}

/// A change an ability would make.
pub(crate) struct Plan {
    pub title: String,
    pub notices: Vec<String>,
    /// Empty when there is nothing to do.
    pub steps: Vec<Step>,
}

/// The libraries an ability works on. A window offers it only for those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    AnyLibrary,
    /// Zotero on this computer, never zotero.org.
    LocalZotero,
}

impl Reads {
    pub(crate) fn allows(self, local_zotero: bool) -> bool {
        self == Self::AnyLibrary || local_zotero
    }
}

/// All an ability can reach. Nothing here writes or goes online.
#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub struct Known<'a> {
    engine: &'a Engine,
    words: Words,
    cancel: &'a Cancellation,
    /// The AI app that asks, if one does.
    app: Option<&'a str>,
    project: Option<Project>,
    works: Vec<Record>,
}

/// The project someone named, with its `.bib` as it is now.
#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub struct Project {
    pub name: String,
    pub(crate) file: project::Fresh,
}

#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
impl Known<'_> {
    pub fn project(&self) -> Result<&Project, EngineError> {
        self.project.as_ref().ok_or_else(|| ErrorCode::BadInput.into())
    }

    /// An answer drawn from every open library.
    pub(crate) fn checked(&self, value: Answer) -> Result<Checked<Answer>, EngineError> {
        let (_, source_health) = self.engine.snapshot_with_health()?;
        Ok(Checked { value, source_health })
    }

    pub fn works(&self) -> &[Record] {
        &self.works
    }

    /// The step that brings the works into the project, each once and under its
    /// own key, and the keys of those it has. What an AI app asked for is marked
    /// so in the entry.
    pub(crate) fn adding(&self) -> Result<project::Adding, EngineError> {
        let file = &self.project()?.file;
        let mut there = Vec::new();
        let mut new: Vec<&Record> = Vec::new();
        for work in &self.works {
            match project::held(file, work)? {
                Some(key) => there.push(key.to_owned()),
                None if new.iter().any(|other| other_doi(other, work) == Some(false)) => {}
                None => new.push(work),
            }
        }
        let mut adding = project::adding(file, &new, self.app.is_some(), self.cancel)?;
        adding.there.extend(there);
        Ok(adding)
    }

    /// One of the ability's words, in the reader's language.
    pub fn word(&self, id: &str) -> String {
        self.words.get(id)
    }

    pub fn word_with(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.words.with(id, args)
    }

    pub fn library_name(&self, library: &LibraryId) -> Option<String> {
        self.engine.picker_library_name(library)
    }

    /// Every mark in the PDFs of the open Zotero libraries, as Zotero has them now.
    pub fn pdf_marks(&self, each: impl FnMut(Marked<'_>)) -> Result<crate::health::SourceHealth, EngineError> {
        self.engine.pdf_marks(self.cancel, each)
    }
}

pub fn find(id: &str) -> Option<&'static Ability> {
    ALL.iter().copied().find(|ability| ability.id == id)
}

impl Ability {
    pub fn sends(&self) -> Option<&'static sending::Sends> {
        match self.run {
            Run::Plan(_) => None,
            Run::Send(sends) => Some(sends),
        }
    }

    pub(crate) fn offer(&self, words: Words) -> AbilityOffer {
        AbilityOffer {
            id: self.id.to_owned(),
            title: words.get(&format!("{}-title", self.id)),
        }
    }
}

impl Engine {
    /// Run an ability for a person. A change is only shown, until the request
    /// brings back the `yes` of what was shown.
    pub(crate) fn ability(
        &self,
        request: &AbilityRequest,
        language: Language,
        cancel: &Cancellation,
    ) -> Result<Checked<AbilityAnswer>, EngineError> {
        if find(&request.id).is_some_and(|ability| ability.sends().is_some()) {
            // A request can only ask what would go out. The yes needs the review itself.
            let review = self.review_send(request, cancel)?;
            return Ok(Checked {
                value: AbilityAnswer::Send(review.preview),
                source_health: review.source_health,
            });
        }
        let Checked { value, source_health } = self.run_ability(request, language, None, cancel)?;
        let value = match value {
            Answer::Rows(_) if request.yes.is_some() => return Err(ErrorCode::BadInput.into()),
            Answer::Rows(rows) => AbilityAnswer::Rows(rows),
            Answer::Change(plan) => {
                AbilityAnswer::Change(self.shown_or_made(&request.id, plan, request.yes.as_ref(), cancel)?)
            }
        };
        crate::wire::serialized_size(&value, crate::protocol::MAX_RESULT_BYTES / 2)
            .map_err(|_| ErrorCode::ResourceLimit)?;
        Ok(Checked { value, source_health })
    }

    fn run_ability(
        &self,
        request: &AbilityRequest,
        language: Language,
        app: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Checked<Answer>, EngineError> {
        let ability = find(&request.id).ok_or(ErrorCode::Usage)?;
        let Run::Plan(run) = ability.run else {
            return Err(ErrorCode::BadInput.into());
        };
        let takes = |what| ability.takes.contains(&what);
        if takes(Takes::Project) != request.project.is_some()
            || takes(Takes::Works) == request.items.is_empty()
            || request.items.len() > MAX_WORKS
            || request.send.is_some()
        {
            return Err(ErrorCode::BadInput.into());
        }
        cancel.check()?;
        if request.yes.is_some() {
            // It is for what the libraries hold now, not when they were opened.
            for library in self.libraries_of(&request.items)? {
                let _ = self.reload_libraries(Some(&library), cancel);
            }
        }
        let project = request.project.as_deref();
        let project = project
            .map(|name| self.project_named(name, app.is_some()))
            .transpose()?;
        let works = request.items.iter().map(|item| self.record_of(item));
        run(&Known {
            engine: self,
            words: Words(language),
            cancel,
            app,
            project,
            works: works.collect::<Result<_, _>>()?,
        })
    }

    fn libraries_of(&self, items: &[ItemSelector]) -> Result<BTreeSet<LibraryId>, EngineError> {
        let records = items.iter().map(|item| Ok(self.record_of(item)?.id.library));
        records.collect()
    }

    /// A project by the name a person gave it. A person may also name a `.bib`;
    /// an app only a project that takes additions.
    fn project_named(&self, name: &str, by_app: bool) -> Result<Project, EngineError> {
        let settings = self.write_settings()?;
        let loaded = crate::settings::load(&settings);
        let saved = loaded.cites().ok();
        let writing = saved.and_then(|saved| crate::settings::writings::find(saved, name).ok());
        let path = match writing {
            Some(writing) if !by_app || writing.appends() => writing.bibliography.clone(),
            None if !by_app && std::path::Path::new(name).is_absolute() => Some(name.into()),
            _ => None,
        };
        let mut path = path.ok_or(WriteProblem::NoTarget)?;
        if writing.is_some() {
            path = crate::settings::keep_followed(&settings, &path);
        }
        Ok(Project {
            name: writing.map_or_else(|| crate::service::project_name(&path), |writing| writing.name.clone()),
            file: project::fresh(&path, None)?,
        })
    }
}

/// References one request may name.
const MAX_WORKS: usize = 100;

#[test]
fn an_ability_keeps_everything_about_it_in_its_folder() {
    let folders = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/abilities");
    for ability in ALL {
        let folder = folders.join(ability.id.replace('-', "_"));
        assert!(folder.is_dir(), "{} stands in a folder of another name", ability.id);
        let words = std::fs::read_to_string(folder.join("words/en-US.ftl")).unwrap_or_default();
        for id in crate::catalogue::record::ids(&words) {
            assert!(
                id.starts_with(&format!("{}-", ability.id)),
                "{id} is a word of another part"
            );
        }
        assert!(
            crate::Method::parse(ability.id).is_err(),
            "{} is also a method",
            ability.id
        );
        let sends = ability.sends().is_some();
        assert_eq!(sends, ability.takes == [Takes::Pack], "{} sends a pack", ability.id);
        assert!(!sends || ability.for_apps.is_none(), "an app could send {}", ability.id);
    }
    assert!(find("").is_none());
}

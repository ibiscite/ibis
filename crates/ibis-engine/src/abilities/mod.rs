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
use crate::online::http::Http;
use crate::request::{AbilityRequest, ItemSelector};
use crate::service::reading::Marked;
use crate::write::{WriteProblem, project};
use crate::{Cancellation, Engine};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::ability::{AbilityAnswer, AbilityOffer, ShownRows};
use ibis_core::contract::home::{HomeFindingKind, RecordControl};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, Language, LibraryId, Record};
use ibis_sources::project::other_doi;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub mod bib;
pub mod changes;
pub mod sending;
pub(crate) mod window;

include!(concat!(env!("OUT_DIR"), "/abilities.rs"));

pub struct Ability {
    /// The command, and the name on the wire. Its words start with it.
    pub id: &'static str,
    /// The invocation when this is part of an existing command.
    pub mode: Option<&'static str>,
    /// One catalogue line.
    pub docs: &'static str,
    /// Its section in the command line's guide, as Markdown.
    pub help: &'static str,
    /// Extra instructions and an example after the command's options.
    pub after_help: Option<&'static str>,
    pub reads: Reads,
    pub takes: &'static [Takes],
    /// What else it has to be told: an option of the command, a line of the window's form.
    pub asks: &'static [Question],
    /// An extra condition for offering this beside a checked document.
    pub(crate) offer_if: Option<DocumentCondition>,
    pub online: Online,
    /// A read-only URL lookup, with no access to libraries or permission to publish.
    pub lookup: Option<Lookup>,
    /// No implicit access, even for an ability with the same inputs.
    pub for_apps: Option<AppTool>,
    pub(crate) run: Run,
}

#[derive(Clone, Copy)]
pub enum AppTool {
    /// Only the URL the caller supplies. Publishing stays with the person.
    Lookup { name: &'static str },
    /// A proposal for one library record, never a general library request.
    Add {
        name: &'static str,
        title: &'static str,
        description: &'static str,
        input: fn() -> serde_json::Value,
    },
    /// One literal title or year, for the granted library.
    Edit {
        name: &'static str,
        title: &'static str,
        description: &'static str,
        input: fn() -> serde_json::Value,
    },
    /// Only search handles and a saved project. Confirmation stays in Ibis.
    Propose {
        name: &'static str,
        description: &'static str,
    },
}

pub struct Lookup {
    pub url_help: &'static str,
    pub save_help: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub output: fn() -> serde_json::Value,
}

/// The action on a dead link, if installed.
pub fn for_link() -> Option<&'static Ability> {
    ALL.iter().copied().find(|ability| ability.takes == [Takes::Link])
}

/// A local mode of `check`, never a standalone command or RPC.
pub fn for_quotation() -> Option<&'static Ability> {
    ALL.iter().copied().find(|ability| ability.takes == [Takes::Quotation])
}

pub const MAX_QUOTATION_CHARS: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Quotation {
    pub doi: String,
    pub words: String,
    pub confirm: Option<String>,
}

/// Checks that work only on two files the person chose.
pub fn file_checks() -> impl Iterator<Item = &'static Ability> {
    ALL.iter().copied().filter(|ability| ability.file_types().is_some())
}

type FileCheck = fn(&Path, &Path, Language, &Cancellation) -> Result<(serde_json::Value, String, bool), EngineError>;

/// What it does when it is asked.
pub(crate) enum Run {
    /// Reads, then lists something or plans a change.
    Plan(fn(&Known) -> Result<Checked<Answer>, EngineError>),
    /// A plan that can also supply exact, already cited keys to a bibliography review.
    #[allow(dead_code, reason = "the project folder can be removed")]
    Project {
        plan: fn(&Known) -> Result<Checked<Answer>, EngineError>,
        missing: fn(&Path, &str, &[crate::Finding]) -> Option<bib::Missing>,
        command: &'static bib::Command,
    },
    /// Review the complete read, including links and open marks.
    Manuscript(fn(&crate::home::Work, window::Manuscript) -> Result<ibis_core::contract::home::HomeResult, String>),
    /// An operation invoked directly by a system control.
    Window(window::Task),
    /// A typed library form, file selection or drop. Undo belongs to the logbook.
    Library(window::Library),
    /// Adds buttons to the checked document or to particular findings.
    Document(fn(&mut window::Checked) -> Result<(), String>),
    /// Options that take values in a bibliography command.
    Bib(&'static bib::Command),
    /// Read a batch of PDFs into the folder's own bibliography.
    Folder(bib::Keep),
    /// One or more options of the combined bibliography command.
    Fix(&'static bib::Fix),
    /// An option of an existing check. The window keeps its files with the offer.
    #[allow(dead_code, reason = "any review folder may be removed")]
    Review {
        offers: fn(&Draft) -> Result<Vec<AbilityRequest>, EngineError>,
        run: fn(&crate::home::Work, AbilityRequest) -> Result<ibis_core::contract::home::HomeResult, String>,
    },
    /// Read two local files before opening any library. Never entered by RPC.
    #[allow(dead_code, reason = "any file comparison can be removed")]
    WithFile {
        extensions: &'static [&'static str],
        local: FileCheck,
        run: fn(
            &crate::home::Work,
            &Path,
            &Path,
            &Cancellation,
        ) -> Result<ibis_core::contract::home::HomeResult, String>,
    },
    /// A window report on the whole library it offered to check.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    LibraryReport {
        status: fn(&crate::home::Work, Option<&crate::settings::LibrarySetting>) -> String,
        run: fn(
            &crate::home::Work,
            &crate::settings::LibrarySetting,
            &crate::home::Displayed,
        ) -> Result<ibis_core::contract::home::HomeResult, String>,
    },
    /// Sends a prepared pack to a service, after a person's yes. AI apps never get it.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    Send(&'static sending::Sends),
}

/// What a checked document can offer without reading it a second time.
#[allow(dead_code, reason = "each review may be removed")]
pub(crate) struct Draft<'a> {
    engine: &'a Engine,
    path: &'a Path,
    set: Option<&'a Path>,
    check: &'a crate::service::DocumentCheck,
    cancel: &'a Cancellation,
}

pub(crate) fn reviews(
    engine: &Engine,
    path: &Path,
    set: Option<&Path>,
    check: &crate::service::DocumentCheck,
    cancel: &Cancellation,
) -> Result<Vec<AbilityRequest>, EngineError> {
    let draft = Draft {
        engine,
        path,
        set,
        check,
        cancel,
    };
    let mut reviews = Vec::new();
    for ability in ALL {
        if let Run::Review { offers, .. } = ability.run {
            for mut request in offers(&draft)? {
                request.document = Some(path.to_owned());
                reviews.push(request);
            }
        }
    }
    Ok(reviews)
}

/// Every ability that sends a pack.
pub(crate) fn sends() -> impl Iterator<Item = &'static sending::Sends> {
    ALL.iter().filter_map(|ability| ability.sends())
}

/// What a person or an app names when they start an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// The library named by a window offer.
    Library,
    /// An existing entry, verified against what the person selected.
    Entry,
    /// A local PDF chosen by the person.
    Pdf,
    /// One project's `.bib`.
    Project,
    /// References from the open libraries.
    Works,
    /// A pack of references, and the service it goes to.
    Pack,
    /// One document, read and never changed. The window offers it once the document is checked.
    Document,
    /// A local file chosen beside that document.
    SecondFile,
    /// A public web link. Only an explicit request can publish a copy.
    Link,
    /// A DOI and private words, from stdin or held behind a window offer.
    Quotation,
}

type DocumentCondition = fn(&crate::OnlineDocument, &Cancellation) -> Result<bool, EngineError>;

pub struct Question {
    pub control: RecordControl,
    pub required: bool,
    /// The option, and the last part of its words: `ID-NAME` and `ID-bad-NAME`.
    pub name: &'static str,
    /// What an answer looks like in the command line's help.
    pub value: &'static str,
    pub help: &'static str,
}

/// A calendar date up to and including today in the person’s time zone.
pub fn past_date(text: &str) -> Option<jiff::civil::Date> {
    let date: jiff::civil::Date = text.trim().parse().ok()?;
    (date.year() > 0 && date <= crate::online::today()).then_some(date)
}

/// What leaves the computer, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Online {
    Never,
    /// Only once a person has read what is sent and said to send it. Each service must be on in Settings.
    Asks(&'static [OnlineService]),
    /// Whenever it runs, while each service is on in Settings.
    Settings(&'static [OnlineService]),
}

impl Online {
    pub(crate) fn services(self) -> &'static [OnlineService] {
        match self {
            Self::Never => &[],
            Self::Asks(services) | Self::Settings(services) => services,
        }
    }
}

#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub(crate) enum Answer {
    Rows(ShownRows),
    Report(Report),
    Open {
        uri: Option<String>,
        text: String,
        data: serde_json::Map<String, serde_json::Value>,
    },
    Change(Plan),
    /// An answer is missing or can't be used. A window shows its form, a program gets the error.
    Ask {
        wrong: Option<&'static str>,
        error: EngineError,
        form: Form,
    },
}

/// The form's starting values and the exact list the person is asked to send.
#[derive(Default)]
pub(crate) struct Form {
    /// Bind consent to private input as well as the disclosure, when needed.
    pub shown: Option<Fingerprint>,
    pub message: Option<String>,
    pub defaults: BTreeMap<&'static str, String>,
    pub citations: Vec<String>,
}

/// Only the window holds a record of what it showed. It never comes from the wire.
pub(crate) enum Origin {
    Command,
    App,
    Window(Option<Fingerprint>),
}

pub(crate) fn fingerprint(lines: &[impl serde::Serialize]) -> Result<Fingerprint, EngineError> {
    let bytes = serde_json::to_vec(lines).map_err(|_| ErrorCode::Internal)?;
    Ok(Fingerprint::of_bytes(&bytes))
}

/// What an ability found. The window draws it like a checked document's report, the
/// command line prints it, and `--json` gives `data`.
pub(crate) struct Report {
    pub summary: String,
    pub findings: Vec<Finding>,
    /// What it could not tell, one sentence each.
    pub notes: Vec<String>,
    pub data: serde_json::Map<String, serde_json::Value>,
    /// Whether a script should stop here: something was found or left out.
    pub found: bool,
}

pub(crate) struct Finding {
    pub kind: HomeFindingKind,
    pub text: String,
    /// The web page it opens.
    pub opens: Option<String>,
}

impl Report {
    fn text(&self) -> String {
        let findings = self.findings.iter().enumerate();
        let text = std::iter::once(self.summary.clone())
            .chain(findings.map(|(at, finding)| format!("{}. {}", at + 1, finding.text.replace('\n', "\n   "))))
            .chain(self.notes.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n");
        crate::catalogue::unmarked(&text)
    }
}

/// A change an ability would make.
pub(crate) struct Plan {
    pub undo: crate::logbook::Undo,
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
    /// No library, so none is opened for it.
    Nothing,
}

impl Reads {
    pub(crate) fn allows(self, local_zotero: bool) -> bool {
        self != Self::LocalZotero || local_zotero
    }
}

/// All an ability can reach. Nothing here writes, and it goes online only as declared.
#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub struct Known<'a> {
    engine: &'a Engine,
    words: Words,
    cancel: &'a Cancellation,
    link: Option<(&'a str, bool)>,
    quotation: Option<&'a Quotation>,
    origin: Origin,
    online: Online,
    answers: &'a BTreeMap<String, String>,
    document: Option<&'a Path>,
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

    pub fn document(&self) -> Result<&Path, EngineError> {
        self.document.ok_or_else(|| ErrorCode::BadInput.into())
    }

    /// What a person said to one of its questions.
    pub fn answer(&self, name: &str) -> &str {
        self.answers.get(name).map_or("", |answer| answer.trim())
    }

    /// The services it declared, and no other. One that asks first can't go online unanswered.
    pub(crate) fn online(&self) -> Result<Http, EngineError> {
        if matches!(self.online, Online::Asks(_))
            && (self.answers.is_empty() || matches!(self.origin, Origin::Window(None)))
        {
            return Err(ErrorCode::BadInput.into());
        }
        self.engine.online_for(self.online, self.cancel)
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
        let mut adding = project::adding(file, &new, matches!(self.origin, Origin::App), self.cancel)?;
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

    pub fn counted(&self, id: &str, args: &[(&str, &str)], count: usize) -> String {
        crate::catalogue::counted_in(self.words.0, id, args, &[("count", count)]).unwrap_or_else(|| id.to_owned())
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
    pub(crate) fn file_types(&self) -> Option<&'static [&'static str]> {
        match self.run {
            Run::WithFile { extensions, .. } => Some(extensions),
            _ => None,
        }
    }

    pub(crate) fn accepts_file(&self, file: &Path) -> bool {
        self.file_types().is_some_and(|extensions| {
            file.extension()
                .is_some_and(|ext| extensions.iter().any(|name| ext.eq_ignore_ascii_case(name)))
        })
    }

    /// Run locally, before opening a library or contacting the daemon.
    pub fn check_files(
        &self,
        document: &Path,
        second: &Path,
        language: Language,
        cancel: &Cancellation,
    ) -> Result<(serde_json::Value, String, bool), EngineError> {
        let Run::WithFile { local, .. } = self.run else {
            return Err(ErrorCode::BadInput.into());
        };
        local(document, second, language, cancel)
    }

    pub fn sends(&self) -> Option<&'static sending::Sends> {
        match self.run {
            Run::Send(sends) => Some(sends),
            _ => None,
        }
    }

    /// The words its declaration calls for. Its folder may hold more, which its own code names.
    pub fn words(&self) -> Vec<String> {
        let mut names = vec!["title".to_owned()];
        if self.takes.contains(&Takes::Link) {
            names.extend(["help", "running"].map(str::to_owned));
        }
        if self.file_types().is_some() {
            names.push("choose".into());
        }
        if self.takes.contains(&Takes::Document) || self.takes.contains(&Takes::Library) {
            names.push("help".into());
        }
        if !self.asks.is_empty() {
            names.extend(["ask", "send", "send-help", "running"].map(str::to_owned));
        }
        for asked in self.asks {
            names.push(asked.name.to_owned());
            if asked.required {
                names.push(format!("bad-{}", asked.name));
            }
        }
        if self.takes.contains(&Takes::Quotation) {
            names.extend(["help", "send", "send-help", "running", "confirm"].map(str::to_owned));
        } else if matches!(self.online, Online::Asks(_)) && self.sends().is_none() {
            names.push("sends".into());
        }
        names.iter().map(|name| format!("{}-{name}", self.id)).collect()
    }

    pub(crate) fn offer(&self, words: Words) -> AbilityOffer {
        AbilityOffer {
            id: self.id.to_owned(),
            title: words.get(&format!("{}-title", self.id)),
        }
    }
}

/// A report as the command line prints it, and whether it found anything.
type Told = Option<(String, bool)>;

impl Engine {
    pub(crate) fn library_print(&self) -> Option<Fingerprint> {
        let libraries = self.libraries().ok()?.libraries;
        let ids: Vec<_> = libraries.into_iter().map(|info| info.id).collect();
        if ids.is_empty() {
            return None;
        }
        fingerprint(&ids).ok()
    }

    /// Keep the private input in this process. Only the result goes back to the command.
    pub fn check_quotation(
        &self,
        quotation: &str,
        doi: &str,
        confirm: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(serde_json::Value, String, bool), EngineError> {
        let mut request = AbilityRequest::of(for_quotation().ok_or(ErrorCode::Usage)?.id);
        request.quotation = Some(Box::new(Quotation {
            doi: doi.to_owned(),
            words: quotation.to_owned(),
            confirm: confirm.map(str::to_owned),
        }));
        let answer = self.run_ability(&request, crate::catalogue::language(), Origin::Command, cancel)?;
        let Answer::Report(report) = answer.value else {
            return Err(ErrorCode::Internal.into());
        };
        Ok((serde_json::Value::Object(report.data), report.summary, report.found))
    }

    /// An app can only ask the declared lookup for an existing page.
    pub fn lookup_link(
        &self,
        ability: &Ability,
        url: &str,
        cancel: &Cancellation,
    ) -> Result<(serde_json::Value, String), EngineError> {
        if !matches!(ability.for_apps, Some(AppTool::Lookup { .. })) || ability.reads != Reads::Nothing {
            return Err(ErrorCode::Usage.into());
        }
        let request = AbilityRequest::link(ability, url.to_owned());
        let result = self.run_ability(&request, crate::catalogue::language(), Origin::App, cancel)?;
        let Answer::Open { data, text, .. } = result.value else {
            return Err(ErrorCode::Internal.into());
        };
        Ok((serde_json::Value::Object(data), text))
    }

    /// Run an ability for a person. A change is only shown, until the request
    /// brings back the `yes` of what was shown.
    #[cfg(test)]
    pub(crate) fn ability(
        &self,
        request: &AbilityRequest,
        language: Language,
        cancel: &Cancellation,
    ) -> Result<Checked<AbilityAnswer>, EngineError> {
        Ok(self.ability_told(request, language, cancel)?.0)
    }

    /// The same for the command line, which also gets the words to print and its exit code.
    pub(crate) fn ability_told(
        &self,
        request: &AbilityRequest,
        language: Language,
        cancel: &Cancellation,
    ) -> Result<(Checked<AbilityAnswer>, Told), EngineError> {
        if find(&request.id).is_some_and(|ability| ability.sends().is_some()) {
            // A request can only ask what would go out. The yes needs the review itself.
            let review = self.review_send(request, cancel)?;
            let sent = Checked {
                value: AbilityAnswer::Send(review.preview),
                source_health: review.source_health,
            };
            return Ok((sent, None));
        }
        let answer = self.run_ability(request, language, Origin::Command, cancel)?;
        let told = match &answer.value {
            Answer::Open { text, uri, .. } => Some((text.clone(), uri.is_none())),
            Answer::Report(report) => Some((report.text(), report.found)),
            _ => None,
        };
        Ok((self.answered(request, answer, cancel)?, told))
    }

    pub(crate) fn answered(
        &self,
        request: &AbilityRequest,
        answer: Checked<Answer>,
        cancel: &Cancellation,
    ) -> Result<Checked<AbilityAnswer>, EngineError> {
        let Checked { value, source_health } = answer;
        let value = match value {
            Answer::Ask { error, .. } => return Err(error),
            Answer::Rows(_) | Answer::Report(_) if request.yes.is_some() => return Err(ErrorCode::BadInput.into()),
            Answer::Rows(rows) => AbilityAnswer::Rows(rows),
            Answer::Report(report) => AbilityAnswer::Report(report.data),
            Answer::Open { data, .. } => AbilityAnswer::Report(data),
            Answer::Change(plan) => {
                AbilityAnswer::Change(self.shown_or_made(&request.id, plan, request.yes.as_ref(), cancel)?)
            }
        };
        crate::wire::serialized_size(&value, crate::protocol::MAX_RESULT_BYTES / 2)
            .map_err(|_| ErrorCode::ResourceLimit)?;
        Ok(Checked { value, source_health })
    }

    /// The services an ability may ask now: refused unless every one it declared is on.
    pub(crate) fn online_for(&self, online: Online, cancel: &Cancellation) -> Result<Http, EngineError> {
        if online == Online::Never {
            return Err(ErrorCode::Usage.into());
        }
        let http = self.online_http(cancel)?;
        online
            .services()
            .iter()
            .try_for_each(|service| http.require(*service))?;
        Ok(http)
    }

    pub(crate) fn run_ability(
        &self,
        request: &AbilityRequest,
        language: Language,
        origin: Origin,
        cancel: &Cancellation,
    ) -> Result<Checked<Answer>, EngineError> {
        let ability = find(&request.id).ok_or(ErrorCode::Usage)?;
        let (Run::Plan(run) | Run::Project { plan: run, .. }) = ability.run else {
            return Err(ErrorCode::BadInput.into());
        };
        if matches!(origin, Origin::App) {
            let valid = match ability.for_apps {
                Some(AppTool::Lookup { .. }) => {
                    request.url.is_some() && request.project.is_none() && request.items.is_empty()
                }
                Some(AppTool::Propose { .. }) => {
                    request.url.is_none() && request.project.is_some() && !request.items.is_empty()
                }
                // Library proposals have their own restricted adapters. They
                // can never be made through the general ability entry point.
                Some(AppTool::Add { .. } | AppTool::Edit { .. }) | None => false,
            };
            if !valid
                || request.publish
                || request.yes.is_some()
                || request.second.is_some()
                || request.quotation.is_some()
                || request.document.is_some()
                || !request.answers.is_empty()
            {
                return Err(ErrorCode::BadInput.into());
            }
        }
        let takes = |what| ability.takes.contains(&what);
        if takes(Takes::Project) != request.project.is_some()
            || takes(Takes::Works) == request.items.is_empty()
            || takes(Takes::Link) != request.url.is_some()
            || request.url.is_some() && request.yes.is_some()
            || request.publish && (self.for_ai_app || !takes(Takes::Link) || !matches!(origin, Origin::Command))
            || takes(Takes::Quotation) != request.quotation.is_some()
            || takes(Takes::Quotation) && (request.yes.is_some() || matches!(origin, Origin::App))
            || (takes(Takes::Document) || takes(Takes::Quotation) && matches!(origin, Origin::Window(_)))
                != request.document.is_some()
            || request
                .document
                .as_ref()
                .is_some_and(|path| !path.is_absolute() || request.yes.is_some() || matches!(origin, Origin::App))
            || !request
                .answers
                .keys()
                .all(|name| ability.asks.iter().any(|asked| asked.name == name))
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
            .map(|name| self.project_named(name, matches!(origin, Origin::App)))
            .transpose()?;
        let works = request.items.iter().map(|item| self.library_record(item));
        run(&Known {
            engine: self,
            words: Words(language),
            cancel,
            quotation: request.quotation.as_deref(),
            link: request.url.as_deref().map(|url| (url, request.publish)),
            origin,
            online: ability.online,
            answers: &request.answers,
            document: request.document.as_deref(),
            project,
            works: works.collect::<Result<_, _>>()?,
        })
    }

    fn libraries_of(&self, items: &[ItemSelector]) -> Result<BTreeSet<LibraryId>, EngineError> {
        let records = items.iter().map(|item| Ok(self.library_record(item)?.id.library));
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
            None if !by_app && Path::new(name).is_absolute() => Some(name.into()),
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

/// An answer's fields by their names, for `--json`.
#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
fn named(answer: &impl serde::Serialize) -> serde_json::Map<String, serde_json::Value> {
    match serde_json::to_value(answer) {
        Ok(serde_json::Value::Object(fields)) => fields,
        _ => Default::default(),
    }
}

/// References one request may name.
const MAX_WORKS: usize = 100;

#[test]
fn an_ability_keeps_everything_about_it_in_its_folder() {
    let folders = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/abilities");
    for ability in ALL {
        let folder = folders.join(ability.id.replace('-', "_"));
        assert!(folder.is_dir(), "{} stands in a folder of another name", ability.id);
        let words = std::fs::read_to_string(folder.join("words/en-US.ftl")).unwrap_or_default();
        for id in ability.words() {
            assert!(
                words.contains(&format!("\n{id} = ")) || words.starts_with(&format!("{id} = ")),
                "{id} is missing"
            );
        }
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
        if ability.file_types().is_some() {
            assert_eq!(ability.takes, [Takes::Document, Takes::SecondFile]);
            assert_eq!(ability.reads, Reads::Nothing);
            assert_eq!(ability.online, Online::Never);
            assert!(ability.for_apps.is_none());
        }
        if ability.lookup.is_some() {
            assert_eq!(ability.takes, [Takes::Link]);
            assert_eq!(ability.reads, Reads::Nothing);
        }
        if let Some(tool) = ability.for_apps {
            match tool {
                AppTool::Add { .. } => assert!(matches!(ability.run, Run::Library(_))),
                AppTool::Edit { .. } => assert!(matches!(ability.run, Run::Fix(_))),
                AppTool::Lookup { .. } => assert!(ability.lookup.is_some()),
                AppTool::Propose { .. } => {
                    assert_eq!(ability.takes, [Takes::Project, Takes::Works]);
                    assert_eq!(ability.online, Online::Never);
                }
            }
        }
        let sends = ability.sends().is_some();
        assert_eq!(sends, ability.takes == [Takes::Pack], "{} sends a pack", ability.id);
        assert!(!sends || ability.for_apps.is_none(), "an app could send {}", ability.id);
        assert!(
            ability.for_apps.is_none()
                || !ability
                    .takes
                    .iter()
                    .any(|what| matches!(what, Takes::Document | Takes::Quotation)),
            "{} would give an app a file",
            ability.id
        );
    }
    assert!(find("").is_none());
}

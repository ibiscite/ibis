//! AI clients may queue additions and individual edits. Only a local review
//! decision can commit either. Edits never get an addition's removal receipt.
pub(crate) mod add;
mod ai;
pub(crate) mod bib;
pub mod bibtools;
pub(crate) mod carry;

mod citation_keys;
pub(crate) mod files;
mod folder;
mod key;
pub(crate) mod manuscript;
pub(crate) mod project;
mod saved;
pub(crate) mod undo;
pub use crate::logbook::file::answer_idle;
use crate::logbook::requests;
#[cfg(test)]
mod tests;
pub(crate) mod zotero;
pub(crate) use add::{Batch, MAX_ZOTERO, NewWork};
pub(crate) use citation_keys::{SuggestedKey, offer as key_offer};
pub use zotero::{CollectionReceipt, CollectionReport, Route};
pub(crate) use zotero::{Pdf, ask as ask_zotero, said};
#[cfg(test)]
pub(crate) use zotero::{allow_in_zotero, serve_zotero};

pub use ai::Edit;
pub(crate) use ai::{authorize_zotero, state as review_state, state_with_pending};
pub(crate) use folder::csl as pdf_fields;
pub use folder::{KEEP_BATCH, Kept};
pub use ibis_core::contract::write::{
    MAX_PENDING, MAX_PROPOSAL_BYTES, WriteOutcome, WriteProblem, WriteStatus, WriteTarget,
};
pub(crate) use key::KeyStyle;
pub use key::citation_key;
pub(crate) use requests::Locked;
pub use requests::{MAX_BACKUPS, Proposals};
pub(crate) use zotero::authorized as zotero_allows;

use crate::chosen::Chosen;
use crate::settings::{self, agent_access};
use crate::{Cancellation, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::ChangeSet;
use ibis_core::contract::{
    EngineError, ErrorCode, ErrorDetail, ErrorReason, Fingerprint, ItemRef, LibraryId, Problem, Record,
    usable_citation_key,
};
use ibis_core::{identifier, zotero::Library as ZoteroLibrary};
use ibis_sources::bibtex_edit::BibFile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

pub(crate) const FORMAT: u32 = 5;
const MARKER: &str = "Added by AI";

/// Say in a reference's keywords that an AI app added it.
fn mark(fields: &mut Map<String, Value>) {
    let keywords = fields
        .get("keyword")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let marked = keywords.map_or_else(|| MARKER.to_owned(), |value| format!("{value}, {MARKER}"));
    fields.insert("keyword".into(), Value::String(marked));
}

/// A connection's configured app ID determines authority. A manual client's
/// handshake name is display text only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub app: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub library: LibraryId,
    pub path: PathBuf,
    pub resolved: PathBuf,
}

impl Target {
    /// The existing file the person chose. Every way of adding to one starts
    /// here: a place now reached through a link is no longer their choice, and
    /// Better BibTeX would replace a change to a file it exports.
    fn of(chosen: Chosen) -> Result<Self, WriteError> {
        let target = Self::standing(chosen)?;
        bib::ours(&target.resolved)?;
        Ok(target)
    }

    /// A file by its real place, as a record names it.
    pub(crate) fn real(path: &Path) -> Self {
        Self {
            library: ibis_sources::library_id(path),
            path: path.into(),
            resolved: path.into(),
        }
    }

    fn standing(chosen: Chosen) -> Result<Self, WriteError> {
        // Off this computer's disks nothing was looked at, so look before writing.
        let linked = |place: &Path| place.symlink_metadata().is_ok_and(|seen| seen.is_symlink());
        if !chosen.stands() || chosen.ancestors().any(linked) {
            return Err(WriteProblem::LinkMoved.into());
        }
        let path = PathBuf::from(chosen);
        let resolved = ibis_sources::real_path(&path).map_err(|_| WriteProblem::Unreadable)?;
        Ok(Self {
            library: ibis_sources::library_id(&resolved),
            path,
            resolved,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Destination {
    Bibtex {
        file: Target,
    },
    Zotero {
        library: LibraryId,
        zotero: ZoteroLibrary,
        route: Route,
        name: String,
    },
}

impl Destination {
    pub fn name(&self) -> &str {
        match self {
            Self::Bibtex { file, .. } => file.path.file_name().and_then(|name| name.to_str()).unwrap_or("BibTeX"),
            Self::Zotero { name, .. } => name,
        }
    }

    /// What a review shows the person: for a `.bib` the real file that is
    /// written, since two can share a name and a link can carry any.
    pub fn place(&self) -> String {
        match self {
            Self::Bibtex { file } => place(&file.resolved),
            Self::Zotero { name, .. } => name.clone(),
        }
    }

    pub(crate) fn library(&self) -> &LibraryId {
        match self {
            Self::Bibtex { file, .. } => &file.library,
            Self::Zotero { library, .. } => library,
        }
    }

    pub(crate) fn is_web(&self) -> bool {
        matches!(
            self,
            Self::Zotero {
                route: Route::Web { .. },
                ..
            }
        )
    }

    fn same_library(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bibtex { file: a, .. }, Self::Bibtex { file: b, .. }) => a.resolved == b.resolved,
            (
                Self::Zotero {
                    zotero: a,
                    route: a_route,
                    ..
                },
                Self::Zotero {
                    zotero: b,
                    route: b_route,
                    ..
                },
            ) => a == b && a_route == b_route,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewState {
    Pending,
    Writing,
    Applied,
    Kept,
    Rejected,
    Undone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Unverified {
    NoIdentifier,
    OnlineOff,
    NoMatch,
    LookupUnavailable,
    ConflictingTitle,
    AuthorsDiffer,
}

impl Unverified {
    pub fn message(self, language: ibis_core::contract::Language) -> String {
        crate::catalogue::text_in(language, &crate::catalogue::id("ai-add", self), None, &[]).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum AddedTo {
    Bibtex {
        key: String,
        /// The PDF saved with it, from the library's folder.
        pdf: Option<String>,
        /// The change to the file, which its Undo asks for. None once that is over.
        change: Option<Fingerprint>,
    },
    Zotero {
        key: String,
        version: u64,
        /// The key of the PDF attachment added with it.
        attachment: Option<String>,
        attachment_version: Option<u64>,
    },
}

impl AddedTo {
    pub fn bibtex_key(&self) -> Option<&str> {
        match self {
            Self::Bibtex { key, .. } => Some(key),
            Self::Zotero { .. } => None,
        }
    }
}

/// A question as the CLI or a review reads it, with the outcome drawn
/// from the logbook. It is never written back as a record.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ReferenceRequest {
    pub ibis_proposal: u32,
    /// The exact outgoing entry. Only the person's question shows it.
    #[serde(skip)]
    pub(crate) question: Option<String>,
    pub id: String,
    pub created_ms: u64,
    pub source: Option<Source>,
    pub target: Destination,
    pub fields: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<Edit>,
    pub preferred_key: Option<String>,
    pub unverified: Option<Unverified>,
    pub status: ReviewState,
    pub decided_ms: Option<u64>,
    pub receipt: Option<AddedTo>,
    pub notified: bool,
}

impl ReferenceRequest {
    /// An addition the person asked for: journaled, never marked as an AI's.
    pub(crate) fn by_person(target: Destination, fields: Map<String, Value>) -> Self {
        Self {
            ibis_proposal: FORMAT,
            question: None,
            id: String::new(),
            created_ms: 0,
            source: None,
            target,
            fields,
            edit: None,
            preferred_key: None,
            unverified: None,
            status: ReviewState::Pending,
            decided_ms: None,
            receipt: None,
            notified: true,
        }
    }

    /// The proposal journal remains the authority for additions. Reading
    /// this does not attempt a write or contact an external provider.
    pub fn outcome(&self) -> Option<WriteOutcome> {
        let target = match &self.target {
            Destination::Bibtex { .. } => WriteTarget::Bibtex,
            Destination::Zotero { .. } => WriteTarget::Zotero,
        };
        let status = match self.status {
            ReviewState::Pending => return None,
            ReviewState::Writing => WriteStatus::Unknown,
            ReviewState::Applied | ReviewState::Kept => WriteStatus::Committed,
            ReviewState::Rejected => WriteStatus::Refused,
            ReviewState::Undone => WriteStatus::Undone,
        };
        Some(WriteOutcome {
            operation: self.id.clone(),
            target,
            status,
            effect: None,
            undo: (status == WriteStatus::Committed && self.can_undo()).then(|| self.id.clone()),
        })
    }

    /// Whether a try to send it to Zotero broke off, so nobody knows if it came.
    /// Its receipt then holds the key it was sent under.
    fn broke_off(&self) -> bool {
        matches!(self.status, ReviewState::Pending | ReviewState::Writing)
            && matches!(self.receipt, Some(AddedTo::Zotero { .. }))
    }

    /// Whether what it changed can be taken back, as far as the journal knows.
    fn can_undo(&self) -> bool {
        match &self.receipt {
            Some(AddedTo::Bibtex { change, .. }) => self.edit.is_none() && change.is_some(),
            Some(AddedTo::Zotero { .. }) => true,
            None => matches!(self.target, Destination::Zotero { .. }),
        }
    }

    /// The change to the library's file, while that can be taken back.
    pub(crate) fn change(&self) -> Option<&Fingerprint> {
        match &self.receipt {
            Some(AddedTo::Bibtex { change, .. }) => change.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn question(&self) -> Fingerprint {
        Fingerprint::of_bytes(self.id.as_bytes())
    }

    fn answer(&self, change: &mut crate::logbook::Change) {
        change.answers = Some(self.question());
        change.proposed_by = self.source.as_ref().map(|source| source.app.clone());
    }

    fn changed(&mut self, made: &Fingerprint) {
        if let Some(AddedTo::Bibtex { change, .. }) = &mut self.receipt {
            *change = Some(made.clone());
        }
    }

    /// Its status once it is in the library: what an app added is looked at.
    fn written(&self) -> ReviewState {
        if self.source.is_some() {
            ReviewState::Applied
        } else {
            ReviewState::Kept
        }
    }

    /// Nothing was written. A request from an AI app waits again, so a passing
    /// failure or a crash costs the person only another press of Add.
    fn unwritten(&mut self) {
        self.receipt = None;
        self.status = if self.source.is_some() {
            ReviewState::Pending
        } else {
            ReviewState::Rejected
        };
    }

    pub fn title(&self) -> &str {
        self.fields.get("title").and_then(Value::as_str).unwrap_or("")
    }
}

/// Requests for new references from an AI connection.
pub struct AddReference {
    pub library: Option<LibraryId>,
    pub identifier: Option<String>,
    pub fields: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError {
    kind: WriteProblem,
    problem: Box<Problem>,
    pub credential: Option<ibis_os::secrets::SecretError>,
    /// The line of the library file that is in the way.
    line: Option<NonZeroU32>,
    named: Option<Box<Named>>,
    /// Zotero is open but didn't answer.
    silent: bool,
}

/// The files a refusal names, as a person can read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Named {
    /// Attached files that are in the way.
    files: Vec<String>,
    /// PDFs already in place for the change that was not made. They stay.
    pdfs: Vec<String>,
}

impl WriteError {
    /// Why, without the wording.
    pub fn kind(&self) -> WriteProblem {
        self.kind
    }
}

impl From<ibis_os::secrets::SecretError> for WriteError {
    fn from(reason: ibis_os::secrets::SecretError) -> Self {
        Self {
            credential: Some(reason),
            ..WriteProblem::ZoteroAuthorization.into()
        }
    }
}

impl From<WriteProblem> for WriteError {
    fn from(problem: WriteProblem) -> Self {
        Self {
            kind: problem,
            problem: Box::new(problem.problem()),
            credential: None,
            line: None,
            named: None,
            silent: false,
        }
    }
}

impl WriteError {
    /// Zotero on this computer took the request or not, and never said.
    fn silent() -> Self {
        let error = EngineError {
            reason: Some(ErrorReason::ZoteroSilent),
            ..WriteProblem::ZoteroWrite.into()
        };
        Self {
            problem: Box::new(error.into()),
            silent: true,
            ..WriteProblem::ZoteroWrite.into()
        }
    }

    pub(crate) fn about(field: &str) -> Self {
        Self {
            kind: WriteProblem::Invalid,
            problem: Box::new(WriteProblem::Invalid.about(Some(field))),
            credential: None,
            line: None,
            named: None,
            silent: false,
        }
    }

    /// Refused for what stands on `line` of the library file; 0 when not known.
    fn on_line(kind: WriteProblem, line: usize) -> Self {
        let line = u32::try_from(line).ok().and_then(NonZeroU32::new);
        Self {
            kind,
            problem: Box::new(kind.on_line(line)),
            credential: None,
            line,
            named: None,
            silent: false,
        }
    }

    /// The change was not made, and what it did to `files` stands.
    pub(crate) fn naming<'a>(kind: WriteProblem, files: impl Iterator<Item = &'a str>) -> Self {
        let files: Vec<_> = files.map(clean_label).collect();
        Self {
            problem: Box::new(kind.naming(&files)),
            named: Some(Box::new(Named {
                files,
                ..Named::default()
            })),
            ..kind.into()
        }
    }

    /// The same refusal, saying too that the PDFs at `places` stay.
    fn staying(self, places: &[String]) -> Self {
        let pdfs: Vec<_> = places.iter().map(|place| clean_label(place)).collect();
        let named = self.named.map(|named| *named).unwrap_or_default();
        Self {
            problem: Box::new(self.problem.with_pdfs(&pdfs)),
            named: Some(Box::new(Named { pdfs, ..named })),
            ..self
        }
    }

    /// PDFs already in place for the change that was not made. They stay.
    pub(crate) fn pdfs(&self) -> &[String] {
        self.named.as_ref().map_or(&[], |named| &named.pdfs)
    }

    /// The attached files that are in the way.
    fn files(&self) -> &[String] {
        self.named.as_ref().map_or(&[], |named| &named.files)
    }

    pub fn problem(&self) -> &Problem {
        &self.problem
    }

    pub fn category(&self) -> ErrorCode {
        self.kind.code()
    }
}

impl From<WriteError> for Problem {
    fn from(error: WriteError) -> Self {
        *error.problem
    }
}

/// Every refusal reaches the picker and the CLI as itself: the error names
/// it (`refusal`), so its message and fix are the write's own. A refusal
/// that front ends also tell apart by reason keeps that reason.
impl From<WriteError> for EngineError {
    fn from(error: WriteError) -> Self {
        let mut refused = EngineError::from(error.kind);
        let pdfs_stay = !error.pdfs().is_empty();
        refused.detail = (pdfs_stay || error.line.is_some()).then_some(ErrorDetail {
            table: None,
            line: error.line,
            pdfs_stay,
        });
        let reason = match error.kind {
            WriteProblem::AddingDisabled => ErrorReason::AiAddingDisabled,
            WriteProblem::ZoteroAuthorization => ErrorReason::ZoteroAddAuthorization,
            WriteProblem::ZoteroKey => ErrorReason::ZoteroWebKeyRefused,
            WriteProblem::ZoteroWrite if error.silent => ErrorReason::ZoteroSilent,
            WriteProblem::ZoteroWrite => ErrorReason::OnlineZotero,
            WriteProblem::LookupOff => ErrorReason::OnlineActionsOff,
            WriteProblem::LookupNotFound => ErrorReason::OnlineNotFound,
            WriteProblem::LookupUnavailable => ErrorReason::OnlineService,
            WriteProblem::AlreadyInLibrary => ErrorReason::AdditionDuplicate,
            WriteProblem::Changed => ErrorReason::AdditionChanged,
            WriteProblem::NoTarget | WriteProblem::NotOpen => ErrorReason::NoLibraryChosen,
            _ => return refused,
        };
        Self {
            reason: Some(reason),
            ..refused
        }
    }
}

pub fn enabled(path: &Path, app: Option<&str>) -> bool {
    permission(settings::load(path).cites().ok(), app.unwrap_or(agent_access::MANUAL)).is_ok()
}

fn permission(saved: Option<&settings::Settings>, app: &str) -> Result<(), WriteProblem> {
    saved
        .filter(|saved| agent_access::adding_enabled(saved, app))
        .map(|_| ())
        .ok_or(WriteProblem::AddingDisabled)
}

/// Where a file is, as the person reads it: `~/thesis/refs.bib`.
pub(crate) fn place(path: &Path) -> String {
    let real = ibis_sources::plain_path(path);
    visible(
        &settings::portable_path(&real, std::env::home_dir().as_deref()).unwrap_or_else(|| real.display().to_string()),
    )
}

/// `text` without the characters a person could not see in it.
fn visible(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !ibis_core::model::is_hidden(*c))
        .collect()
}

fn clean_label(text: &str) -> String {
    visible(&ibis_core::model::strip_markup(text))
        .chars()
        .take(180)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether this is the person's own Zotero library, here or online, not a group.
fn is_own(here: Option<&ZoteroLibrary>, web: Option<&ibis_core::zotero::WebLibrary>) -> bool {
    here == Some(&ZoteroLibrary::User) || matches!(web, Some(ibis_core::zotero::WebLibrary::User(_)))
}

impl crate::LibraryInfo {
    /// Whether this is the person's own Zotero library, here or online, not a group.
    pub fn is_own_zotero(&self) -> bool {
        is_own(self.zotero.as_ref(), self.zotero_web.as_ref())
    }
}

/// The person's own Zotero library, or the one there is. Several groups give none:
/// what goes into one is seen by its members, so nothing picks it for the person.
fn own_or_only(
    libraries: impl Iterator<Item = (LibraryId, Option<ZoteroLibrary>, Option<ibis_core::zotero::WebLibrary>)>,
) -> Option<LibraryId> {
    let mut zotero: Vec<_> = libraries
        .filter(|(_, here, web)| here.is_some() || web.is_some())
        .collect();
    if zotero.len() > 1 {
        zotero.retain(|(_, here, web)| is_own(here.as_ref(), web.as_ref()));
    }
    zotero
        .into_iter()
        .min_by_key(|(_, here, _)| here.is_none())
        .map(|(id, ..)| id)
}

/// Who asks. Without a connection of its own, an app's name is only what it says.
pub fn source(app: Option<&str>, claimed_name: &str) -> Source {
    let app = app.unwrap_or(agent_access::MANUAL);
    let name = match app {
        "codex" if claimed_name.eq_ignore_ascii_case("chatgpt") => "ChatGPT".into(),
        "codex" => "Codex".into(),
        _ => crate::agent_apps::label(app).map(str::to_owned).unwrap_or_else(|| {
            let name = clean_label(claimed_name);
            if name.is_empty() { "AI app".into() } else { name }
        }),
    };
    Source { app: app.into(), name }
}

impl Engine {
    pub(crate) fn default_add_library(&self) -> Option<LibraryId> {
        let mut targets = self.libraries().ok()?.libraries.into_iter().filter(|info| {
            info.zotero.is_some() || info.zotero_web.is_some() || self.proposal_path(&info.id).is_some()
        });
        let first = targets.next()?;
        targets.next().is_none().then_some(first.id)
    }

    /// Only a person's verified citation commits here. Agent proposals wait
    /// for review even when the catalogue supplied all the fields.
    pub(super) fn submit_add(
        &self,
        settings_path: &Path,
        proposal: ReferenceRequest,
        cancel: &Cancellation,
    ) -> Result<ReferenceRequest, WriteError> {
        match self.add(settings_path, proposal, Review::None, None, cancel)? {
            AddOutcome::Added { proposal, .. } => Ok(*proposal),
            AddOutcome::Existing(_) | AddOutcome::Preview(_) => Err(WriteProblem::AlreadyInLibrary.into()),
        }
    }

    pub(crate) fn add_destination(
        &self,
        settings: &Path,
        library: Option<&LibraryId>,
    ) -> Result<Destination, WriteError> {
        let libraries = self.libraries().map_err(|_| WriteProblem::NoTarget)?.libraries;
        let id = library
            .cloned()
            .or_else(|| self.default_add_library())
            .ok_or(WriteProblem::NoTarget)?;
        let info = libraries
            .into_iter()
            .find(|info| info.id == id)
            .ok_or(WriteProblem::UnknownLibrary)?;
        if info.zotero.is_some() || info.zotero_web.is_some() {
            let (zotero, route) = crate::integrations::ZOTERO.destination(self, settings, &info)?;
            let name = self.picker_library_name(&info.id).unwrap_or_else(|| "Zotero".into());
            return Ok(Destination::Zotero {
                library: info.id,
                zotero,
                route,
                name,
            });
        }
        let path = self.proposal_path(&info.id).ok_or(WriteProblem::LibraryKind)?;
        let file = Target::of(Chosen::file(&path).map_err(|_| WriteProblem::LinkMoved)?)?;
        // The library is known by the real place it was read from.
        if file.library != info.id {
            return Err(WriteProblem::LinkMoved.into());
        }
        Ok(Destination::Bibtex { file })
    }

    /// Whether a new entry can go into this library file as it is now.
    pub fn takes_entries(&self, library: &LibraryId) -> bool {
        let place = self.proposal_path(library).and_then(|path| Chosen::file(&path).ok());
        place.and_then(|path| Target::of(path).ok()).is_some_and(|file| {
            bib::ours(&file.resolved).is_ok()
                && std::fs::metadata(&file.resolved).is_ok_and(|file| !file.permissions().readonly())
                && bib::read(&file.path).is_ok_and(|text| BibFile::for_adding(&text).is_ok())
        })
    }

    /// The desktop write API of the Zotero this engine reads.
    pub(crate) fn zotero_root(&self) -> String {
        zotero::root(self.zotero_port())
    }

    fn zotero_library(&self) -> Option<LibraryId> {
        let libraries = self.libraries().ok()?.libraries.into_iter();
        own_or_only(libraries.map(|info| (info.id, info.zotero, info.zotero_web)))
    }

    /// The person's own Zotero library, for an addition that names no library.
    /// A group is seen by its members, so it is never taken for it.
    pub(crate) fn own_zotero(&self) -> Result<LibraryId, WriteError> {
        let libraries = self.libraries().map_err(|_| WriteProblem::NoTarget)?.libraries;
        libraries
            .into_iter()
            .filter(crate::LibraryInfo::is_own_zotero)
            .min_by_key(|info| info.zotero.is_none())
            .map(|info| info.id)
            .ok_or(WriteProblem::NoTarget.into())
    }

    /// The library new references go to when the person names none.
    pub(crate) fn add_library(&self) -> Option<LibraryId> {
        self.default_add_library().or_else(|| self.zotero_library())
    }

    /// The Zotero library a person's addition goes to: the one named, or
    /// else My Library, or else the only Zotero library open.
    pub(crate) fn zotero_destination(
        &self,
        settings: &Path,
        library: Option<&LibraryId>,
    ) -> Result<Destination, WriteError> {
        let id = match library {
            Some(id) => id.clone(),
            None => self.zotero_library().ok_or(WriteProblem::NoTarget)?,
        };
        match self.add_destination(settings, Some(&id))? {
            destination @ Destination::Zotero { .. } => Ok(destination),
            Destination::Bibtex { .. } => Err(WriteProblem::LibraryKind.into()),
        }
    }
}

/// Make an empty `.bib` where the person said, and never over something else.
pub(crate) fn start_file(settings: &Path, path: &Path) -> Result<std::path::PathBuf, EngineError> {
    if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
        return Err(ErrorCode::BadInput.into());
    }
    let path = crate::service::destination_path(path)?;
    let files = Proposals::beside(settings).lock()?;
    bib::create(&files, &path, "", ("create-library", "home-local-save"), || Ok(())).map_err(|error| {
        match error.kind() {
            WriteProblem::Changed => EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists),
            _ => error.into(),
        }
    })?;
    // Remembered and shown the way the person knows it.
    Ok(ibis_sources::plain_path(&path))
}

/// Why a new file could not be made.
pub(crate) fn not_created(error: std::io::Error) -> EngineError {
    let reason = match error.kind() {
        std::io::ErrorKind::AlreadyExists => ErrorReason::DestinationExists,
        _ => ErrorReason::DestinationUnwritable,
    };
    EngineError::because(ErrorCode::BadInput, reason)
}

/// Whether an addition is shown before it is made.
pub(crate) enum Review {
    /// No inline preview. Agent requests use the journal's review instead.
    None,
    /// Made only when `shown` names the preview that was shown. With `create`,
    /// a library file that isn't there yet is made for it.
    Confirm {
        shown: Option<Fingerprint>,
        create: bool,
        /// What else the question says. A yes to other words is none.
        also: Option<String>,
    },
    Import(String),
}

/// What [`Engine::add`] did.
pub(crate) enum AddOutcome {
    /// Nothing written: the change, to confirm.
    Preview(Box<AddPreview>),
    /// Nothing written: the work is already in the library.
    Existing(Box<Record>),
    /// Journaled, and written unless it waits for the person.
    Added {
        proposal: Box<ReferenceRequest>,
        /// The new entry as the library reads it, when already known.
        record: Option<Box<Record>>,
        /// Whether the PDF was stored with it, when there was one.
        attachment_saved: Option<bool>,
    },
}

/// An addition shown before it is made.
pub(crate) struct AddPreview {
    pub changes: ChangeSet,
    /// What is written: the entry's text, or the Zotero item.
    pub contents: String,
}

enum Planned {
    Existing(Box<Record>),
    New(Box<Plan>),
}

enum Plan {
    Bibtex {
        before: String,
        after: String,
        key: String,
        pdfs: saved::Copies,
    },
    Zotero {
        client: zotero::Client,
        plan: zotero::Plan,
    },
}

impl Plan {
    /// The change this plan makes, in the one change-set shape.
    fn preview(&self, target: &Destination) -> AddPreview {
        match (self, target) {
            (
                Plan::Bibtex {
                    before, after, pdfs, ..
                },
                Destination::Bibtex { file, .. },
            ) => {
                let confirm = pdfs.confirm(bibtools::confirm(&file.resolved, before, after));
                AddPreview {
                    changes: ChangeSet {
                        file: target.place(),
                        ..bibtools::change_set(target.name(), before, after, &[], confirm)
                    },
                    contents: after[before.len()..].to_owned(),
                }
            }
            (Plan::Zotero { plan, .. }, _) => AddPreview {
                changes: plan.preview(target.name()),
                contents: plan.contents(),
            },
            (Plan::Bibtex { .. }, Destination::Zotero { .. }) => {
                unreachable!("a BibTeX plan is only made for a BibTeX destination")
            }
        }
    }

    /// What a broken-off try kept for this addition: [`zotero::Plan::untaken`].
    fn untaken(&self, tried: Option<AddedTo>) -> Result<Option<AddedTo>, WriteError> {
        match (self, tried) {
            (Plan::Zotero { client, plan }, Some(tried)) => plan.untaken(client, tried),
            _ => Ok(None),
        }
    }

    /// Refuse to add once more what `earlier` added and Zotero has unchanged.
    fn refuse_again(&self, earlier: Option<&AddedTo>) -> Result<(), WriteError> {
        let (Plan::Zotero { client, plan }, Some(earlier)) = (self, earlier) else {
            return Ok(());
        };
        match plan.unchanged(client, earlier) {
            Ok(true) => Err(WriteProblem::AlreadyInLibrary.into()),
            // It is in the bin.
            Err(error) if error.kind != WriteProblem::Changed => Err(error),
            _ => Ok(()),
        }
    }

    /// The new entry, read back through the library loader for its identity.
    fn record(&self, target: &Destination) -> Option<Box<Record>> {
        let (Plan::Bibtex { before, after, .. }, Destination::Bibtex { file, .. }) = (self, target) else {
            return None;
        };
        let loaded = ibis_sources::load_text(file.library.clone(), "addition.bib", &after[before.len()..]).ok()?;
        let [object] = loaded.snapshot.objects() else {
            return None;
        };
        object.object.as_record().cloned().map(Box::new)
    }
}

fn permit_commit<T>(
    path: &Path,
    proposal: &ReferenceRequest,
    apply: impl FnOnce(&ReferenceRequest) -> Result<T, WriteError>,
) -> Result<T, WriteError> {
    if let Some(source) = &proposal.source {
        return settings::with_delivery_settings(path, |saved| {
            permission(saved, &source.app)?;
            apply(proposal)
        })
        .map_err(|_| WriteProblem::AddingDisabled)?;
    }
    apply(proposal)
}

fn cancelled(cancel: &Cancellation) -> Result<(), WriteProblem> {
    cancel.check().map_err(|_| WriteProblem::Cancelled)
}

fn checked_fields(fields: Map<String, Value>) -> Result<Map<String, Value>, WriteError> {
    let clean = CitableFields::new(fields.clone());
    if let Some(name) = fields
        .keys()
        .find(|name| matches!(name.as_str(), "id" | "citation-key") || !clean.plain().contains_key(*name))
    {
        return Err(WriteError::about(name));
    }
    Ok(clean.plain().clone())
}

fn authority(id: &identifier::Identifier) -> bool {
    matches!(id.kind.as_str(), "doi" | "arxiv" | "isbn" | "pmid" | "legal")
}

/// A record's identifiers the duplicate rule compares: its authority
/// identifiers and, for cases and legislation, its printed identity.
fn identifiers(record: &Record) -> Vec<identifier::Identifier> {
    let mut ids: Vec<_> = identifier::of_record(record).into_iter().filter(authority).collect();
    if let Some(id) = crate::online::legal_identity(&record.csl) {
        ids.push(identifier::Identifier::new("legal", id));
    }
    ids
}

fn article_doi(id: &identifier::Identifier) -> bool {
    id.kind == "doi" && identifier::arxiv_from_doi(&id.value).is_none()
}

pub(crate) fn resolve(
    engine: &Engine,
    fields: Map<String, Value>,
    explicit: Option<&str>,
    cancel: &Cancellation,
) -> Result<(Map<String, Value>, Option<Unverified>), WriteError> {
    let identity = Identity::new(&fields);
    let mut id = explicit
        .map(identifier::parse_asked)
        .unwrap_or_else(|| identity.ids.iter().find(|id| authority(id)).cloned());
    if let Some(version) = &identity.version
        && let Some(article) = identity
            .ids
            .iter()
            .find(|id| id.kind == "doi" && !identifier::version_of_doi(version, &id.value))
    {
        if explicit.is_some() && id.as_ref() != Some(article) {
            return Ok((fields, Some(Unverified::NoMatch)));
        }
        id = Some(article.clone());
    } else if let Some(version) = &identity.version {
        let named = identifier::Identifier::new("arxiv", version.clone());
        if explicit.is_some()
            && id
                .as_ref()
                .and_then(identifier::arxiv_asked)
                .is_none_or(|asked| asked != *version && asked != named.of_work().value)
        {
            return Ok((fields, Some(Unverified::NoMatch)));
        }
        id = Some(named);
    }
    let id_given = id.is_some();
    let reason = match id {
        None => Unverified::NoIdentifier,
        Some(_) if !engine.online_actions_enabled() => Unverified::OnlineOff,
        Some(id) => match crate::online::lookup_record(engine, &id, cancel) {
            Ok(Value::Object(record)) => {
                let differ = (record.get(crate::online::AUTHORS_DIFFER)).map(|_| Unverified::AuthorsDiffer);
                let canonical = CitableFields::new(record).plain().clone();
                let looked_up = Identity::new(&canonical);
                if !looked_up.ids.contains(&id.of_work()) {
                    Unverified::NoMatch
                } else if !looked_up.title.is_empty() && !identity.title.is_empty() && identity.title != looked_up.title
                {
                    Unverified::ConflictingTitle
                } else if fields
                    .get("wikidata")
                    .is_some_and(|qid| canonical.get("wikidata") != Some(qid))
                {
                    // A DOI match alone cannot verify the proposed Wikidata item.
                    // Keep the supplied fields together for review.
                    Unverified::NoMatch
                } else if !looked_up.title.is_empty() {
                    return Ok((canonical, differ));
                } else {
                    Unverified::NoMatch
                }
            }
            Ok(_) => Unverified::NoMatch,
            Err(error) if error.code == ErrorCode::Cancelled => return Err(WriteProblem::Cancelled.into()),
            Err(error) if error.code == ErrorCode::NotFound => Unverified::NoMatch,
            Err(_) => Unverified::LookupUnavailable,
        },
    };
    if identity.title.is_empty() {
        // With no title to propose, the identifier was the whole request: say why it gave nothing.
        return Err(match (explicit, id_given, reason) {
            (Some(_), false, _) => WriteError::about("identifier"),
            (_, true, Unverified::OnlineOff) => WriteProblem::LookupOff.into(),
            (_, true, Unverified::NoMatch) => WriteProblem::LookupNotFound.into(),
            (_, true, Unverified::LookupUnavailable) => WriteProblem::LookupUnavailable.into(),
            _ => WriteError::about("title"),
        });
    }
    Ok((fields, Some(reason)))
}

#[derive(Clone)]
pub(crate) struct Identity {
    version: Option<String>,
    ids: Vec<identifier::Identifier>,
    title: String,
    author: Option<String>,
    year: Option<String>,
    book: bool,
}

/// The author or year a work is filed under.
#[derive(Clone, Copy, Hash)]
enum Part<'a> {
    Any,
    Missing,
    Is(&'a str),
}
impl<'a> Part<'a> {
    fn of(stated: &'a Option<String>) -> Self {
        stated.as_deref().map_or(Self::Missing, Self::Is)
    }
}

fn filing(of: &impl std::hash::Hash) -> u64 {
    use std::hash::BuildHasher;
    std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(of)
}

fn version_in_fields<'a>(get: impl Fn(&str) -> Option<&'a Value>) -> Option<String> {
    // BibTeX maps an article's number to the CSL issue.
    ["number", "issue", "URL", "DOI", "archive_location", "note"]
        .into_iter()
        .filter_map(|field| get(field)?.as_str())
        .flat_map(str::lines)
        .filter_map(identifier::parse_asked)
        .find_map(|id| identifier::arxiv_version_asked(&id))
}

pub(crate) fn record_version(record: &Record) -> Option<String> {
    record
        .identifiers
        .iter()
        .find_map(identifier::arxiv_version_asked)
        .or_else(|| version_in_fields(|field| record.csl.get(field)))
}

impl Identity {
    pub(crate) fn of(record: &Record) -> Self {
        let mut identity = Self::read(|field| record.csl.get(field), identifiers(record));
        if let Some(version) = record.identifiers.iter().find_map(identifier::arxiv_version_asked) {
            identity.version = Some(version);
        }
        identity
    }

    fn new(fields: &Map<String, Value>) -> Self {
        let mut value = Value::Object(fields.clone());
        value["id"] = Value::String("addition".into());
        let parsed = ibis_sources::request_records(&crate::online::lookup_library(), std::slice::from_ref(&value)).ok();
        let ids = parsed
            .as_ref()
            .and_then(|parsed| parsed.records.first())
            .map(identifiers)
            .unwrap_or_default();
        Self::read(|field| fields.get(field), ids)
    }

    pub(crate) fn read<'a>(get: impl Fn(&str) -> Option<&'a Value>, ids: Vec<identifier::Identifier>) -> Self {
        let norm = |text: &str| ibis_core::same_paper::words(text).join(" ");
        let author = get("author")
            .or_else(|| get("editor"))
            .and_then(|names| names.get(0))
            .and_then(|name| name.get("family").or_else(|| name.get("literal")))
            .and_then(Value::as_str)
            .map(norm);
        let year = ibis_core::summary::issued_year(get("issued")).map(|year| year.to_string());
        let version = ids
            .iter()
            .find(|id| id.kind == "arxiv")
            .and_then(|_| version_in_fields(&get));
        Self {
            version,
            ids,
            title: get("title").and_then(Value::as_str).map(norm).unwrap_or_default(),
            author,
            year,
            book: get("type").and_then(Value::as_str) == Some("book"),
        }
    }

    /// The line of an entry this work may be in though the library doesn't show
    /// it: one that can't be read, or one whose key an earlier entry has.
    fn unread_in(&self, file: &BibFile<'_>, library: &ibis_sources::LoadedLibrary) -> Option<usize> {
        let repeat = library.repeats.iter().find(|record| self.matches(&Self::of(record)));
        let repeat = repeat
            .and_then(|record| record.csl.get("title"))
            .and_then(Value::as_str);
        // A short title is in many texts that are not this work.
        let title = (self.title.split(' ').count() > 2).then(|| format!(" {} ", self.title));
        let same = |text: &str| {
            let lower = text.to_lowercase().replace('\\', "");
            let plain = ibis_core::same_paper::words(&text.replace(['{', '}'], "")).join(" ");
            self.ids
                .iter()
                .filter(|id| authority(id) && (id.kind != "isbn" || self.book))
                .any(|id| lower.contains(&id.value.to_lowercase()))
                || title.as_ref().is_some_and(|title| format!(" {plain} ").contains(title))
        };
        let unread = file.unread().iter().find(|(_, text)| same(text)).map(|(line, _)| *line);
        let mut keys = std::collections::BTreeMap::<String, usize>::new();
        for entry in file.entries() {
            *keys.entry(entry.key.to_lowercase()).or_default() += 1;
        }
        let hidden = |key: &str| library.damaged_keys.contains_key(key) || keys[&key.to_lowercase()] > 1;
        let mut entries = file.entries().iter().filter(|entry| hidden(&entry.key));
        let unread = unread.or_else(|| entries.find(|entry| same(entry.text())).map(|entry| entry.line()));
        unread.or_else(|| {
            let title = ibis_core::same_paper::words(repeat?);
            let mut entries = file.entries().iter();
            let entry = entries.rfind(|entry| {
                let written = entry.literal("title").and_then(Result::ok).unwrap_or_default();
                ibis_core::same_paper::words(&written.replace(['{', '}'], "")) == title
            });
            Some(entry.map_or(0, |entry| entry.line()))
        })
    }

    pub(crate) fn shares_identifier(&self, other: &Self) -> bool {
        self.ids.iter().any(|id| other.ids.contains(id))
    }

    /// They state one identifier that names this work alone. An ISBN names a
    /// whole book, so it says nothing certain about a chapter.
    pub(crate) fn is_certainly(&self, other: &Self) -> bool {
        self.ids
            .iter()
            .any(|id| authority(id) && (id.kind != "isbn" || self.book && other.book) && other.ids.contains(id))
    }

    /// Both state an identifier of one kind, and not the same: two papers, even
    /// under one title or in one book. A book can have an ISBN for each binding.
    pub(crate) fn contradicts(&self, other: &Self) -> bool {
        self.ids.iter().filter(|id| id.kind != "isbn").any(|id| {
            let mut stated = other.ids.iter().filter(|one| one.kind == id.kind).peekable();
            stated.peek().is_some() && !stated.any(|one| self.ids.contains(one))
        })
    }

    /// Where a work is filed among many. One that matches it is under one of the
    /// places it is `sought` at, so no work is compared with every other.
    pub(crate) fn filed(&self) -> Vec<u64> {
        let mut places = self.id_places();
        if !self.title.is_empty() {
            for author in [Part::of(&self.author), Part::Any] {
                for year in [Part::of(&self.year), Part::Any] {
                    places.push(self.title_place(author, year));
                }
            }
        }
        places
    }

    /// The places for its identifiers, then those for its title. A missing
    /// author or year agrees with any.
    pub(crate) fn sought(&self) -> [Vec<u64>; 2] {
        let parts = |part| match part {
            Part::Missing => vec![Part::Any],
            stated => vec![stated, Part::Missing],
        };
        let mut titles = vec![];
        if !self.title.is_empty() {
            for author in parts(Part::of(&self.author)) {
                for year in parts(Part::of(&self.year)) {
                    titles.push(self.title_place(author, year));
                }
            }
        }
        [self.id_places(), titles]
    }

    fn id_places(&self) -> Vec<u64> {
        self.ids.iter().map(|id| filing(&(&id.kind, &id.value))).collect()
    }

    fn title_place(&self, author: Part, year: Part) -> u64 {
        filing(&(&self.title, author, year))
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        match (&self.version, &other.version) {
            (Some(_), None) | (None, Some(_)) => {
                // The published article can also list a particular preprint.
                self.ids.iter().any(|id| article_doi(id) && other.ids.contains(id))
            }
            _ => self.version == other.version && self.same_work(other),
        }
    }

    /// PDFs often state only a work DOI. Suggest all possible versions, but
    /// never suggest a version that contradicts one the PDF actually names.
    pub(crate) fn possible_pdf_owner(&self, held: &Self, version: Option<&str>) -> bool {
        (version.is_none() || version == held.version.as_deref()) && self.same_work(held)
    }

    fn same_work(&self, other: &Self) -> bool {
        let title = !self.title.is_empty() && self.title == other.title;
        self.ids.iter().any(|id| {
            authority(id) && (id.kind != "isbn" || self.book && other.book || title) && other.ids.contains(id)
        }) || title
            && !self
                .author
                .as_ref()
                .zip(other.author.as_ref())
                .is_some_and(|(a, b)| a != b)
            && !self.year.as_ref().zip(other.year.as_ref()).is_some_and(|(a, b)| a != b)
            // Two DOIs and none shared: an article and its preprint, not one work.
            && !(self.has_doi() && other.has_doi())
    }

    /// [`Self::matches`] without two different identifiers of one kind, an ISBN too.
    fn surely(&self, other: &Self) -> bool {
        let isbns = |one: &Self| one.ids.iter().filter(|id| id.kind == "isbn").count();
        let shared = self.ids.iter().any(|id| id.kind == "isbn" && other.ids.contains(id));
        self.matches(other) && !self.contradicts(other) && (shared || isbns(self) == 0 || isbns(other) == 0)
    }

    fn same_doi(&self, other: &Self) -> bool {
        self.ids.iter().any(|id| id.kind == "doi" && other.ids.contains(id))
    }

    fn has_doi(&self) -> bool {
        self.ids.iter().any(|id| id.kind == "doi")
    }
}

/// The exact work to cite, or a warning if only a different version is held.
pub(crate) fn held<'a>(
    objects: impl IntoIterator<Item = &'a std::sync::Arc<ibis_core::contract::SnapshotObject>>,
    fields: &Map<String, Value>,
) -> (Option<ibis_core::contract::ItemRef>, bool) {
    let wanted = Identity::new(fields);
    let mut another_version = false;
    for object in objects {
        if let Some(record) = object.object.as_record() {
            let held = Identity::of(record);
            if wanted.same_work(&held) {
                if wanted.matches(&held) {
                    return (Some(record.id.clone()), false);
                }
                another_version = true;
            }
        }
    }
    (None, another_version)
}

/// The one duplicate rule: the first record among `objects` that is the
/// same work as `identity`.
fn existing<'a>(
    objects: impl IntoIterator<Item = &'a std::sync::Arc<ibis_core::contract::SnapshotObject>>,
    identity: &Identity,
    cancel: &Cancellation,
) -> Result<Option<Box<Record>>, WriteError> {
    for object in objects {
        cancelled(cancel)?;
        if let Some(record) = object.object.as_record()
            && identity.matches(&Identity::of(record))
        {
            return Ok(Some(Box::new(record.clone())));
        }
    }
    Ok(None)
}

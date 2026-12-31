//! The requests behind a change. The request ID binds a decision to the
//! source, destination and contents shown to the person. Only the logbook
//! can say what came of it.
use super::waiting::{Answers, Became, NAME, Waiting};
use super::{Logbook, State};
use crate::service::now_ms;
use crate::write::{
    self, FORMAT, MAX_PENDING, MAX_PROPOSAL_BYTES, ReferenceRequest, ReviewState, Target, WriteError, WriteProblem,
};
use crate::write::{AddedTo, Destination, Edit, Source, Unverified};
use ibis_core::contract::{Fingerprint, Language};
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Reviewed or declined additions kept for history.
const MAX_HISTORY: usize = 200;
const ID_DIGITS: usize = 16;

/// The question only. What was actually written and what can be
/// taken back are read from the change that answered it.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    source: Option<String>,
    target: Destination,
    fields: Map<String, Value>,
    edit: Option<Edit>,
    preferred_key: Option<String>,
    unverified: Option<Unverified>,
    question: Option<String>,
    notified: bool,
    decided_ms: Option<u64>,
    /// Zotero had no item when asked about this attempt. Only another
    /// approval may try the same key again.
    retry: Option<Fingerprint>,
}

const WAIT: Duration = Duration::from_secs(3);
/// After an answer from Zotero, which must not be lost to a slow change of a file.
const AGAIN: Duration = Duration::from_secs(30);
const RECOVERED: &str = "recovered-";
use crate::catalogue::Notice;

/// The folder proposals are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposals {
    dir: PathBuf,
}

/// A writer holding this lock has settled interrupted changes first.
pub(crate) struct Locked {
    store: Proposals,
    lock: RefCell<Option<FileLock>>,
    /// The turn to change Zotero, which one program has at a time. The system lets
    /// go of it when the program stops, so whoever gets it knows that nothing is
    /// still on its way to Zotero.
    zotero: Option<FileLock>,
}

impl Locked {
    /// Ask or change Zotero without holding up changes to files. Zotero's turn stays
    /// taken. Without that turn, as for a file, the lock that all changes need stays.
    pub(crate) fn asking_zotero<T>(&self, ask: impl FnOnce() -> Result<T, WriteError>) -> Result<T, WriteError> {
        if self.zotero.is_none() {
            return ask();
        }
        drop(self.lock.take());
        let answer = ask();
        // What Zotero got is in the logbook by now. Without the lock the request can't
        // say so, and recovery asks Zotero again.
        let lock = self.store.common(AGAIN).map_err(|_| WriteProblem::ZoteroWrite)?;
        self.lock.replace(Some(lock));
        answer
    }

    /// Only Zotero's turn from here on.
    pub(crate) fn only_zotero(self) -> Option<FileLock> {
        self.zotero
    }

    /// Whether nothing else is at work in Zotero, for as long as the answer is kept.
    pub(crate) fn alone_in_zotero(&self) -> Option<Option<FileLock>> {
        match self.zotero {
            Some(_) => Some(None),
            None => self.store.zotero(Duration::ZERO).ok().map(Some),
        }
    }

    #[cfg(test)]
    pub(crate) fn file(&self) -> fs::File {
        self.lock.borrow().as_ref().unwrap().file().try_clone().unwrap()
    }
}

impl std::ops::Deref for Locked {
    type Target = Proposals;

    fn deref(&self) -> &Proposals {
        &self.store
    }
}

impl Proposals {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder beside the app's `settings.json`.
    pub fn beside(settings: &Path) -> Self {
        Self::new(settings.with_file_name("proposals"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every readable proposal, newest first.
    pub fn list(&self) -> Result<Vec<ReferenceRequest>, WriteError> {
        let entries = match fs::read_dir(self.logbook().dir()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(WriteProblem::StoreUnreadable.into()),
        };
        let names = entries.flatten().map(|entry| entry.file_name());
        let answers = Answers::default();
        let mut proposals: Vec<_> = names
            .filter_map(|name| {
                let id = name
                    .to_str()?
                    .strip_prefix(NAME)?
                    .strip_suffix(".json")
                    .filter(|id| valid_id(id))?;
                self.read(id, &answers).ok()?
            })
            .collect();
        proposals.sort_by(|a, b| b.created_ms.cmp(&a.created_ms).then_with(|| a.id.cmp(&b.id)));
        Ok(proposals)
    }

    /// One proposal by id.
    pub fn get(&self, id: &str) -> Result<ReferenceRequest, WriteError> {
        if !valid_id(id) {
            return Err(WriteProblem::UnknownProposal.into());
        }
        self.read(id, &Answers::default())?
            .ok_or(WriteProblem::ProposalUnreadable.into())
    }

    fn read(&self, id: &str, answers: &Answers) -> Result<Option<ReferenceRequest>, WriteError> {
        let path = self.path(id);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(WriteProblem::UnknownProposal.into());
            }
            Err(_) => return Err(WriteProblem::ProposalUnreadable.into()),
        };
        if !metadata.is_file() || metadata.len() > MAX_PROPOSAL_BYTES as u64 {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        fs::File::open(&path)
            .and_then(|file| file.take(MAX_PROPOSAL_BYTES as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| WriteProblem::ProposalUnreadable)?;
        let Ok(waiting) = serde_json::from_slice::<Waiting<Reference>>(&bytes) else {
            return Ok(None);
        };
        if bytes.len() > MAX_PROPOSAL_BYTES {
            return Ok(None);
        }
        let reference = waiting.change;
        let mut request = ReferenceRequest {
            ibis_proposal: FORMAT,
            id: id.into(),
            created_ms: waiting.at,
            source: reference.source.map(|app| Source { app, name: waiting.app }),
            target: reference.target,
            fields: reference.fields,
            edit: reference.edit,
            preferred_key: reference.preferred_key,
            unverified: reference.unverified,
            question: reference.question,
            notified: reference.notified,
            decided_ms: reference.decided_ms,
            receipt: None,
            status: ReviewState::Pending,
        };
        if waiting.became == Became::Declined {
            request.status = ReviewState::Rejected;
            return Ok(Some(request));
        }
        // Its words left with its Undo, so only the change can say what it was.
        let bare = matches!(waiting.became, Became::Made { .. }) && !has_words(&request.fields, &request.edit);
        if !bare && request_id(&request)? != id {
            return Ok(None);
        }
        let book = self.logbook();
        let (change, seen) = match waiting.became {
            Became::Made { change, seen } => (change, seen),
            _ => {
                let Some(change) = answers.find(&book, &request.question()) else {
                    return Ok(Some(request));
                };
                (change, false)
            }
        };
        let Some(record) = book.record(&change) else {
            request.status = ReviewState::Writing;
            return Ok(Some(request));
        };
        if record.change.answers.as_ref() != Some(&request.question()) {
            return Ok(None);
        }
        let written = if seen || request.source.is_none() {
            ReviewState::Kept
        } else {
            ReviewState::Applied
        };
        let library = request.target.library();
        match &request.target {
            Destination::Bibtex { file } => {
                let at = record
                    .change
                    .steps
                    .iter()
                    .position(|step| step.document.file() == Some(file.resolved.as_path()))
                    .ok_or(WriteProblem::ProposalUnreadable)?;
                let step = &record.change.steps[at];
                let states = &record.states[at];
                let Some(edit) = step.edits.first() else {
                    return Ok(None);
                };
                let key = edit.spot.clone();
                let pdf = step.relies.iter().find_map(|input| {
                    let super::Document::Output { path } = &input.document else {
                        return None;
                    };
                    Some(path.strip_prefix(file.resolved.parent()?).ok()?.to_str()?.to_owned())
                });
                let undo = record.undoable() || states.contains(&State::TakingBack);
                request.status = if states.iter().all(|s| *s == State::NotDone) {
                    return Ok(Some(request));
                } else if states.iter().any(|s| {
                    matches!(s, State::Started | State::Planned) || *s == State::Unknown && record.back.is_empty()
                }) {
                    ReviewState::Writing
                } else if undo {
                    written
                } else if states.iter().any(State::stands) {
                    ReviewState::Kept
                } else if states.iter().all(|s| matches!(s, State::TakenBack | State::Gone)) {
                    ReviewState::Undone
                } else if let Ok(text) = write::bib::read(&file.path)
                    && let Ok(list) = ibis_sources::bibtex_edit::BibFile::for_adding(&text)
                {
                    if request.edit_stands(&list).unwrap_or_else(|| list.key_taken(&key)) {
                        ReviewState::Kept
                    } else {
                        ReviewState::Undone
                    }
                } else {
                    ReviewState::Writing
                };
                request.receipt = Some(AddedTo::Bibtex {
                    key,
                    pdf,
                    change: undo.then_some(change),
                });
            }
            Destination::Zotero { .. } => {
                if let Some(added) = record.added() {
                    if added.target.library() != library {
                        return Ok(None);
                    }
                    request.receipt = Some(added.receipt);
                }
                request.status = match record.item().and_then(|(at, _)| record.states[at].first()) {
                    Some(State::Gone | State::TakenBack) => ReviewState::Undone,
                    Some(State::NotDone) => ReviewState::Pending,
                    Some(State::Unknown) if reference.retry.as_ref() == Some(&change) => ReviewState::Pending,
                    Some(State::Done | State::Left(_)) => written,
                    _ if seen => ReviewState::Kept,
                    _ => ReviewState::Writing,
                };
            }
        }
        Ok(Some(request))
    }

    /// Exclusively hold the journal and library writer across Ibis processes.
    /// A stuck writer leaves other requests free to retry. The holder ends its
    /// change before it lets go, so one still open here was cut short: it is put
    /// right first, and nobody works on top of half a change.
    pub(crate) fn lock(&self) -> Result<Locked, WriteError> {
        self.try_lock().map_err(|e| {
            if e.kind() == WriteProblem::Busy {
                WriteProblem::NotSaved.into()
            } else {
                e
            }
        })
    }

    /// The lock for a change of `target`. One in Zotero first waits for its turn there.
    pub(crate) fn lock_for(&self, target: &Destination) -> Result<Locked, WriteError> {
        match target {
            Destination::Zotero { .. } => self.lock_zotero(),
            Destination::Bibtex { .. } => self.lock(),
        }
    }

    pub(crate) fn lock_zotero(&self) -> Result<Locked, WriteError> {
        let turn = self.zotero(WAIT).map_err(|_| WriteProblem::NotSaved)?;
        self.settled(Some(turn)).map_err(|_| WriteProblem::NotSaved.into())
    }

    pub(super) fn try_lock(&self) -> Result<Locked, WriteError> {
        self.settled(None)
    }

    fn settled(&self, zotero: Option<FileLock>) -> Result<Locked, WriteError> {
        let locked = Locked {
            store: self.clone(),
            lock: RefCell::new(Some(self.common(WAIT)?)),
            zotero,
        };
        self.logbook().settle(&locked);
        Ok(locked)
    }

    fn common(&self, wait: Duration) -> Result<FileLock, WriteError> {
        self.lock_file(".lock", wait)
    }

    fn zotero(&self, wait: Duration) -> Result<FileLock, WriteError> {
        self.lock_file(".zotero", wait)
    }

    fn lock_file(&self, name: &str, wait: Duration) -> Result<FileLock, WriteError> {
        self.folder()?;
        let file = open_private(&self.dir.join(name)).map_err(|_| WriteProblem::NotSaved)?;
        FileLock::acquire(file, wait).map_err(|_| WriteProblem::Busy.into())
    }

    /// Put right what a crash cut short, before a file is only read.
    pub(crate) fn settle(&self) {
        if self.logbook().is_open() {
            drop(self.lock());
        }
    }

    /// Go on with the replaced files that a process before this one left waiting.
    pub fn watch_replaced(&self) {
        super::file::watch_again(self);
    }

    pub(crate) fn forget_history(&self) -> Result<(), WriteError> {
        let book = self.logbook();
        let backups = self.backup_folder();
        if !self.dir.exists() && !book.dir().exists() && !backups.exists() {
            return Ok(());
        }
        let _lock = self.lock()?;
        let _turn = book.turn()?;
        if !book.history_off() {
            return Ok(());
        }
        // Every start does this again, so one that was stopped is finished then.
        if book.dir().exists() {
            book.drop_let_go().map_err(|_| WriteProblem::NotSaved)?;
        }
        drop_backups(&backups).map_err(|_| WriteProblem::NotSaved)?;
        let mut changed = Vec::new();
        for (id, path, open) in book.places() {
            if !open && let Some(mut record) = book.record(&id) {
                record.drop_text(super::offered);
                record.hush();
                let (bytes, private) = super::on_disk(&record)?;
                if fs::read(&path).is_ok_and(|now| now == bytes) {
                    continue;
                }
                if private {
                    super::held::keep(&path, &record);
                }
                changed.push((path, bytes));
            }
        }
        super::disk::put_all(&changed).map_err(|_| WriteProblem::NotSaved)?;
        for proposal in self.list()? {
            // The lock is ours, so nobody is still adding what a person asked for.
            let stopped = proposal.status == ReviewState::Pending && in_memory(&proposal);
            if stopped || !matches!(proposal.status, ReviewState::Pending | ReviewState::Writing) {
                fs::remove_file(self.path(&proposal.id)).map_err(|_| WriteProblem::NotSaved)?;
            }
        }
        Ok(())
    }

    pub(crate) fn logbook(&self) -> Logbook {
        Logbook::beside(&self.dir)
    }

    pub(crate) fn new_id() -> String {
        new_id()
    }

    /// The IDs of the notes of one kind.
    pub(crate) fn notes(&self, prefix: &str) -> Vec<String> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let ids = entries.filter_map(|entry| {
            let name = entry.file_name();
            let id = name.to_str()?.strip_prefix(prefix)?;
            let id = id.strip_suffix(".json")?;
            (valid_id(id) && entry.file_type().is_ok_and(|kind| kind.is_file())).then(|| id.to_owned())
        });
        ids.collect::<BTreeSet<_>>().into_iter().collect()
    }

    fn note(&self, prefix: &str, id: &str) -> PathBuf {
        self.dir.join(format!("{prefix}{id}.json"))
    }

    /// Whole on the disk before anything that needs it begins.
    pub(crate) fn put_note(&self, prefix: &str, id: &str, note: &impl serde::Serialize) -> Result<(), WriteError> {
        let bytes = serde_json::to_vec(note).map_err(|_| WriteProblem::NotSaved)?;
        AtomicFile::new(&self.note(prefix, id), &bytes)
            .and_then(AtomicFile::replace)
            .map_err(|_| WriteProblem::NotSaved)?;
        Ok(())
    }

    pub(crate) fn drop_note(&self, prefix: &str, id: &str) {
        let _ = fs::remove_file(self.note(prefix, id));
    }

    pub(super) fn read_note<T: serde::de::DeserializeOwned>(&self, prefix: &str, id: &str) -> Option<T> {
        let path = self.note(prefix, id);
        let bytes = fs::read(&path).ok()?;
        serde_json::from_slice(&bytes).ok().or_else(|| {
            self.damaged(&path);
            None
        })
    }

    /// Keep a record that nobody can read, and tell the person where it is.
    pub(crate) fn damaged(&self, path: &Path) {
        let damaged = path.with_extension("invalid");
        if self.report(Notice::Damaged(write::place(&damaged))).is_ok() {
            let _ = fs::rename(path, damaged);
        }
    }

    /// Tell the person as soon as a desktop listens or someone uses the command
    /// line. A review or a new write may settle a change before either does.
    pub(crate) fn report(&self, notice: Notice) -> Result<(), WriteError> {
        self.put_note(RECOVERED, &Self::new_id(), &notice)
    }

    pub(crate) fn interrupted(&self, language: Language) -> Option<String> {
        if !self.dir.is_dir() && !self.logbook().is_open() && !self.logbook().is_lost() {
            return None;
        }
        self.logbook().tell_losses(&self.lock().ok()?);
        let _lock = self.lock().ok()?;
        self.news(language)
    }

    /// What [`Self::report`] kept, said once.
    pub fn news(&self, language: Language) -> Option<String> {
        let mut messages = Vec::new();
        for id in self.notes(RECOVERED) {
            if let Some(notice) = self.read_note::<Notice>(RECOVERED, &id) {
                messages.push(notice.words(language));
                self.drop_note(RECOVERED, &id);
            }
        }

        (!messages.is_empty()).then(|| messages.join("\n"))
    }

    fn backup_folder(&self) -> PathBuf {
        self.dir.with_file_name("library-backups")
    }

    /// Keep what the file `target` holds, for the person: in Ibis's data
    /// folder, apart for each file. With Citation history off nothing is kept.
    /// The save itself is a swap, which needs no copy to survive a stop.
    pub(crate) fn back_up(&self, target: &Target, before: &str) -> Result<(), WriteError> {
        if self.logbook().history_off() {
            return Ok(());
        }
        let failed = |_| WriteProblem::BackupFailed;
        let identity = Fingerprint::of_bytes(target.resolved.as_os_str().as_encoded_bytes());
        let dir = self.backup_folder().join(identity.as_str());
        private_folder(&dir).map_err(failed)?;
        let newest = backups(&dir)?.last().map_or(0, |(number, _)| *number);
        let next = newest.checked_add(1).ok_or(WriteProblem::BackupFailed)?;
        let mut name = target
            .resolved
            .file_name()
            .ok_or(WriteProblem::BackupFailed)?
            .to_os_string();
        name.push(format!(".ibis-backup-{next}"));
        let backup = dir.join(name);
        AtomicFile::new(&backup, before.as_bytes())
            .and_then(AtomicFile::create)
            .map_err(failed)?;
        prune_backups(&backup);
        Ok(())
    }

    /// Insert within the journal's bounds while holding its writer lock.
    pub(crate) fn create(
        &self,
        mut proposal: ReferenceRequest,
        kept: Vec<ReferenceRequest>,
    ) -> Result<ReferenceRequest, WriteError> {
        if proposal.source.is_some()
            && kept
                .iter()
                .filter(|proposal| {
                    proposal.status == ReviewState::Pending
                        || proposal.edit.is_some()
                            && matches!(proposal.status, ReviewState::Writing | ReviewState::Applied)
                })
                .count()
                >= MAX_PENDING
        {
            return Err(WriteProblem::TooMany.into());
        }
        let mut decided: Vec<&ReferenceRequest> = kept
            .iter()
            .filter(|proposal| {
                matches!(
                    proposal.status,
                    ReviewState::Kept | ReviewState::Rejected | ReviewState::Undone
                )
            })
            .collect();
        decided.sort_by_key(|proposal| proposal.decided_ms.unwrap_or(proposal.created_ms));
        let excess = decided.len().saturating_sub(MAX_HISTORY);
        for old in decided.into_iter().take(excess) {
            let _ = fs::remove_file(self.path(&old.id));
        }
        let book = self.logbook();
        let _turn = book.turn()?;
        let now = now_ms();
        for attempt in 0..8 {
            proposal.created_ms = now + attempt;
            proposal.id = request_id(&proposal)?;
            if in_memory(&proposal) && book.history_off() {
                return Ok(proposal);
            }
            let saved = AtomicFile::new(&self.path(&proposal.id), &text(&proposal, None)?).and_then(AtomicFile::create);
            match saved {
                Ok(()) => return Ok(proposal),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(WriteProblem::NotSaved.into()),
            }
        }
        Err(WriteProblem::NotSaved.into())
    }

    /// Save a decision on a proposal.
    pub(crate) fn decide(&self, id: &str, status: ReviewState) -> Result<ReferenceRequest, WriteError> {
        let mut proposal = self.get(id)?;
        proposal.status = status;
        proposal.decided_ms = Some(now_ms());
        self.save(&proposal)?;
        Ok(proposal)
    }

    pub(crate) fn save(&self, proposal: &ReferenceRequest) -> Result<(), WriteError> {
        if request_id(proposal)? != proposal.id {
            return Err(WriteProblem::Changed.into());
        }
        let settled = !matches!(
            proposal.status,
            ReviewState::Pending | ReviewState::Writing | ReviewState::Rejected
        );
        if (settled || in_memory(proposal)) && self.logbook().history_off() {
            return match fs::remove_file(self.path(&proposal.id)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(WriteProblem::NotSaved.into()),
                _ => Ok(()),
            };
        }
        let book = self.logbook();
        let _turn = book.turn()?;
        let change = proposal
            .change()
            .cloned()
            .or_else(|| Answers::default().find(&book, &proposal.question()));
        AtomicFile::new(&self.path(&proposal.id), &text(proposal, change)?)
            .and_then(AtomicFile::replace)
            .map_err(|_| WriteProblem::NotSaved)?;
        Ok(())
    }

    pub(crate) fn path(&self, id: &str) -> PathBuf {
        self.logbook().dir().join(format!("{NAME}{id}.json"))
    }

    /// The folder, private to this person when Ibis makes it.
    fn folder(&self) -> Result<(), WriteError> {
        private_folder(&self.dir).map_err(|_| WriteProblem::NotSaved.into())
    }
}

/// With Citation history off, what a person adds to a `.bib` is on disk only in
/// that file. The change itself says how far it came.
fn in_memory(proposal: &ReferenceRequest) -> bool {
    proposal.source.is_none() && matches!(proposal.target, Destination::Bibtex { .. })
}

fn has_words(fields: &Map<String, Value>, edit: &Option<Edit>) -> bool {
    !fields.is_empty() || edit.is_some()
}

impl Logbook {
    /// The words of an added reference go away with its Undo. What became of it
    /// can still be asked.
    pub(super) fn let_requests_go(&self) {
        let answers = Answers::default();
        for entry in fs::read_dir(self.dir()).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let id = name
                .to_str()
                .and_then(|name| name.strip_prefix(NAME)?.strip_suffix(".json"));
            let Some(id) = id.filter(|id| valid_id(id)) else {
                continue;
            };
            let path = entry.path();
            if entry
                .metadata()
                .map_or(true, |data| data.len() > MAX_PROPOSAL_BYTES as u64)
            {
                continue;
            }
            let Some(mut waiting) = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Waiting<Reference>>(&bytes).ok())
            else {
                continue;
            };
            let request = &mut waiting.change;
            let change = match &waiting.became {
                Became::Declined => continue,
                Became::Made { change, .. } => change.clone(),
                Became::Undecided => match answers.find(self, &Fingerprint::of_bytes(id.as_bytes())) {
                    Some(change) => change,
                    None => continue,
                },
            };
            let spent = has_words(&request.fields, &request.edit)
                && self.record(&change).is_some_and(|record| {
                    let mut states = record.states.iter().flatten();
                    !record.undoable()
                        && !record.under_way()
                        && !states.any(|state| matches!(state, State::Unknown | State::NotDone))
                });
            if !spent {
                continue;
            }
            request.fields.clear();
            request.edit = None;
            request.preferred_key = None;
            request.unverified = None;
            request.question = None;
            if waiting.became == Became::Undecided {
                waiting.became = Became::Made { change, seen: false };
            }
            if let Ok(mut bytes) = serde_json::to_vec(&waiting) {
                bytes.push(b'\n');
                let _ = AtomicFile::new(&path, &bytes).and_then(AtomicFile::replace);
            }
        }
    }
}

fn request_id(proposal: &ReferenceRequest) -> Result<String, WriteError> {
    let held = serde_json::to_vec(&(
        proposal.created_ms,
        &proposal.source,
        &proposal.target,
        &proposal.fields,
        &proposal.edit,
        &proposal.preferred_key,
        &proposal.unverified,
        &proposal.question,
    ))
    .map_err(|_| WriteProblem::NotSaved)?;
    Ok(Fingerprint::of_bytes(&held).as_str()[..ID_DIGITS].into())
}

fn text(proposal: &ReferenceRequest, made: Option<Fingerprint>) -> Result<Vec<u8>, WriteError> {
    let mut proposal = proposal.clone();
    if proposal.status == ReviewState::Rejected {
        proposal.source = None;
    }
    if proposal.status == ReviewState::Rejected || proposal.status == ReviewState::Undone && made.is_some() {
        proposal.fields.clear();
        proposal.edit = None;
        proposal.unverified = None;
        proposal.preferred_key = None;
        proposal.question = None;
    }
    let retry = if proposal.status == ReviewState::Pending && matches!(proposal.receipt, Some(AddedTo::Zotero { .. })) {
        made.clone()
    } else {
        None
    };
    let became = match (proposal.status, made) {
        (ReviewState::Rejected, _) => Became::Declined,
        (ReviewState::Applied | ReviewState::Kept | ReviewState::Undone, Some(change)) => Became::Made {
            change,
            seen: proposal.status != ReviewState::Applied,
        },
        _ => Became::Undecided,
    };
    let waiting = Waiting {
        at: proposal.created_ms,
        app: proposal.source.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
        change: Reference {
            source: proposal.source.map(|s| s.app),
            target: proposal.target,
            fields: proposal.fields,
            edit: proposal.edit,
            preferred_key: proposal.preferred_key,
            unverified: proposal.unverified,
            question: proposal.question,
            notified: proposal.notified,
            decided_ms: proposal.decided_ms,
            retry,
        },
        notices: Vec::new(),
        became,
    };
    let mut bytes = serde_json::to_vec(&waiting).map_err(|_| WriteProblem::NotSaved)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_PROPOSAL_BYTES {
        return Err(WriteProblem::TooLarge.into());
    }
    Ok(bytes)
}

/// Unique on this computer, and saying nothing about what was proposed.
fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or_default();
    let mut seed = Vec::new();
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    Fingerprint::of_bytes(&seed).as_str()[..ID_DIGITS].to_owned()
}

fn valid_id(id: &str) -> bool {
    id.len() == ID_DIGITS && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Earlier texts kept of each file: as many changes as Undo steps back through.
pub const MAX_BACKUPS: usize = 20;

/// Remove every copy that `back_up` made, and nothing else.
fn drop_backups(folder: &Path) -> std::io::Result<()> {
    if !fs::symlink_metadata(folder).is_ok_and(|about| about.is_dir()) {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let dir = entry?;
        let ours = dir
            .file_name()
            .to_str()
            .is_some_and(|name| serde_json::from_value::<Fingerprint>(name.into()).is_ok());
        if !ours || !dir.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir.path())? {
            let path = entry?.path();
            if backup_number(&path).is_some() || backup_cut_short(&path) {
                fs::remove_file(path)?;
            }
        }
        // Not when something else lies in it.
        let _ = fs::remove_dir(dir.path());
    }
    Ok(())
}

/// Returns how many it removed, besides copies that a stop cut short.
fn prune_backups(newest: &Path) -> usize {
    for entry in newest
        .parent()
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
    {
        if backup_cut_short(&entry.path()) && fs::remove_file(entry.path()).is_err() {
            ibis_os::sync::log(format_args!("Ibis could not remove an unfinished library backup"));
        }
    }
    let Some(Ok(backups)) = newest.parent().map(backups) else {
        ibis_os::sync::log(format_args!("Ibis could not list old library backups"));
        return 0;
    };
    let excess = backups.len().saturating_sub(MAX_BACKUPS);
    for (_, path) in backups.into_iter().take(excess) {
        if fs::remove_file(path).is_err() {
            ibis_os::sync::log(format_args!("Ibis could not remove an old library backup"));
        }
    }
    excess
}

fn private_folder(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    if fs::symlink_metadata(dir)?.is_dir() {
        Ok(())
    } else {
        Err(std::io::ErrorKind::InvalidInput.into())
    }
}

fn backup_number(path: &Path) -> Option<u64> {
    path.file_name()?.to_str()?.rsplit_once(".ibis-backup-")?.1.parse().ok()
}

/// A stop left this under a save's own name. Only while holding the writer's lock,
/// or it could be one that is being written.
pub(super) fn cut_short(path: &Path) -> bool {
    let number = path.extension().and_then(|end| end.to_str()?.strip_prefix("tmp-"));
    number.is_some_and(|number| number.parse::<u16>().is_ok())
}

fn backup_cut_short(path: &Path) -> bool {
    cut_short(path) && backup_number(&path.with_extension("")).is_some()
}

fn backups(dir: &Path) -> Result<Vec<(u64, PathBuf)>, WriteError> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(|_| WriteProblem::BackupFailed)? {
        let entry = entry.map_err(|_| WriteProblem::BackupFailed)?;
        if let Some(number) = backup_number(&entry.path()) {
            found.push((number, entry.path()));
        }
    }
    found.sort_by_key(|(number, _)| *number);
    Ok(found)
}

//! The requests behind a change. The request ID binds a decision to the
//! source, destination and contents shown to the person. Only the logbook
//! can say what came of it.
use crate::logbook::Logbook;
use crate::service::now_ms;
use crate::write::{self, FORMAT, MAX_PENDING, MAX_PROPOSAL_BYTES, Proposal, Status, Target, WriteError, WriteProblem};
use ibis_core::contract::{Fingerprint, Language};
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Reviewed or declined additions kept for history.
const MAX_HISTORY: usize = 200;
const ID_DIGITS: usize = 16;

#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    #[serde(flatten)]
    proposal: Proposal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    question: Option<String>,
}

const RECOVERED: &str = "recovered-";
/// A message of the catalogue with what it names, said once a desktop listens.
type Line = (String, Vec<(String, String)>);

/// The folder proposals are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposals {
    dir: PathBuf,
}

/// A writer holding this lock has settled interrupted changes first.
pub(crate) struct Locked {
    store: Proposals,
    #[cfg_attr(not(test), expect(dead_code, reason = "held until this is dropped"))]
    lock: FileLock,
}

#[cfg(test)]
impl Locked {
    pub(crate) fn file(&self) -> &fs::File {
        self.lock.file()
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
    pub fn list(&self) -> Result<Vec<Proposal>, WriteError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(WriteProblem::StoreUnreadable.into()),
        };
        let names = entries.flatten().map(|entry| entry.file_name());
        let mut proposals: Vec<_> = names
            .filter_map(|name| {
                let id = name.to_str()?.strip_suffix(".json").filter(|id| valid_id(id))?;
                self.read(id).ok()?
            })
            .collect();
        proposals.sort_by(|a, b| b.created_ms.cmp(&a.created_ms).then_with(|| a.id.cmp(&b.id)));
        Ok(proposals)
    }

    /// One proposal by id.
    pub fn get(&self, id: &str) -> Result<Proposal, WriteError> {
        if !valid_id(id) {
            return Err(WriteProblem::UnknownProposal.into());
        }
        self.read(id)?.ok_or(WriteProblem::ProposalUnreadable.into())
    }

    fn read(&self, id: &str) -> Result<Option<Proposal>, WriteError> {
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
        Ok(serde_json::from_slice::<Stored>(&bytes)
            .ok()
            .map(|mut stored| {
                stored.proposal.question = stored.question;
                stored.proposal
            })
            .filter(|proposal| {
                proposal.ibis_proposal == FORMAT
                    && proposal.id == id
                    && bytes.len() <= MAX_PROPOSAL_BYTES
                    && (request_id(proposal).is_ok_and(|name| name == id)
                        || proposal.status == Status::Rejected
                            && proposal.fields.is_empty()
                            && proposal.receipt.is_none()
                            && proposal.edit.is_none())
            }))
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

    pub(super) fn try_lock(&self) -> Result<Locked, WriteError> {
        self.folder()?;
        let file = open_private(&self.dir.join(".lock")).map_err(|_| WriteProblem::NotSaved)?;
        let lock = FileLock::acquire(file, std::time::Duration::from_secs(3))
            .map_err(|_| WriteError::from(WriteProblem::Busy))?;
        let locked = Locked {
            store: self.clone(),
            lock,
        };
        self.logbook().settle(&locked);
        Ok(locked)
    }

    /// Put right what a crash cut short, before a file is only read.
    pub(crate) fn settle(&self) {
        if self.logbook().is_open() {
            drop(self.lock());
        }
    }

    pub(crate) fn forget_history(&self) -> Result<(), WriteError> {
        let book = self.logbook();
        if !self.dir.exists() && !book.dir().exists() {
            return Ok(());
        }
        let _lock = self.lock()?;
        let _turn = book.turn()?;
        if !book.history_off() {
            return Ok(());
        }
        for (id, path, open) in book.places() {
            if !open && let Some(mut record) = book.record(&id) {
                record.forget();
                super::write(&path, &record)?;
            }
        }
        for proposal in self.list()? {
            if !matches!(proposal.status, Status::Pending | Status::Writing) {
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

    fn read_note<T: serde::de::DeserializeOwned>(&self, prefix: &str, id: &str) -> Option<T> {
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
        let file = ("file".to_owned(), write::place(&damaged));
        if self.report(&[("recovered-damaged".into(), vec![file])]).is_ok() {
            let _ = fs::rename(path, damaged);
        }
    }

    /// A stop left it open whether Ibis or someone else wrote the entries `keys`.
    pub(crate) fn unknown(&self, place: String, keys: &[&str]) -> Result<(), WriteError> {
        let args = vec![("file".into(), place), ("keys".into(), keys.join(", "))];
        self.report(&[("recovered-unknown".into(), args)])
    }

    /// Tell the person at the next start: a review or a new write may settle a
    /// change before a desktop listens.
    pub(crate) fn report(&self, lines: &[Line]) -> Result<(), WriteError> {
        self.put_note(RECOVERED, &Self::new_id(), &lines)
    }

    pub(crate) fn interrupted(&self, language: Language) -> Option<String> {
        if !self.dir.is_dir() && !self.logbook().is_open() && !self.logbook().is_lost() {
            return None;
        }
        self.logbook().tell_losses(&self.lock().ok()?);
        let _lock = self.lock().ok()?;
        let known = write::undo::known(self);
        for mut proposal in self.list().unwrap_or_default() {
            let _ = self.follow_change(&mut proposal, &known);
        }
        let mut messages = Vec::new();
        for id in self.notes(RECOVERED) {
            if let Some(lines) = self.read_note::<Vec<Line>>(RECOVERED, &id) {
                let say = |(message, args): &Line| {
                    let args: Vec<_> = args
                        .iter()
                        .map(|(name, value)| (name.as_str(), value.as_str()))
                        .collect();
                    crate::catalogue::say(language, message, &args)
                };
                messages.push(lines.iter().map(say).collect::<Vec<_>>().join(" "));
                self.drop_note(RECOVERED, &id);
            }
        }

        (!messages.is_empty()).then(|| messages.join("\n"))
    }

    /// Keep what the file `target` holds, for its Undo and for the person: in
    /// Ibis's data folder, apart for each file.
    pub(crate) fn back_up(&self, target: &Target, before: &str) -> Result<PathBuf, WriteError> {
        let failed = |_| WriteProblem::BackupFailed;
        let identity = Fingerprint::of_bytes(target.resolved.as_os_str().as_encoded_bytes());
        let dir = self.dir.with_file_name("library-backups").join(identity.as_str());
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
        Ok(backup)
    }

    /// Insert within the journal's bounds while holding its writer lock.
    pub(crate) fn create(&self, mut proposal: Proposal, kept: Vec<Proposal>) -> Result<Proposal, WriteError> {
        if proposal.source.is_some()
            && kept
                .iter()
                .filter(|proposal| {
                    proposal.status == Status::Pending
                        || proposal.edit.is_some() && matches!(proposal.status, Status::Writing | Status::Applied)
                })
                .count()
                >= MAX_PENDING
        {
            return Err(WriteProblem::TooMany.into());
        }
        let mut decided: Vec<&Proposal> = kept
            .iter()
            .filter(|proposal| matches!(proposal.status, Status::Kept | Status::Rejected | Status::Undone))
            .collect();
        decided.sort_by_key(|proposal| proposal.decided_ms.unwrap_or(proposal.created_ms));
        let excess = decided.len().saturating_sub(MAX_HISTORY);
        for old in decided.into_iter().take(excess) {
            let _ = fs::remove_file(self.path(&old.id));
        }
        let now = now_ms();
        for attempt in 0..8 {
            proposal.created_ms = now + attempt;
            proposal.id = request_id(&proposal)?;
            let saved = AtomicFile::new(&self.path(&proposal.id), &text(&proposal)?).and_then(AtomicFile::create);
            match saved {
                Ok(()) => return Ok(proposal),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(WriteProblem::NotSaved.into()),
            }
        }
        Err(WriteProblem::NotSaved.into())
    }

    /// Save a decision on a proposal.
    pub(crate) fn decide(&self, id: &str, status: Status) -> Result<Proposal, WriteError> {
        let mut proposal = self.get(id)?;
        proposal.status = status;
        proposal.decided_ms = Some(now_ms());
        self.save(&proposal)?;
        Ok(proposal)
    }

    pub(crate) fn save(&self, proposal: &Proposal) -> Result<(), WriteError> {
        if request_id(proposal)? != proposal.id {
            return Err(WriteProblem::Changed.into());
        }
        if !matches!(proposal.status, Status::Pending | Status::Writing | Status::Rejected)
            && self.logbook().history_off()
        {
            return fs::remove_file(self.path(&proposal.id)).map_err(|_| WriteProblem::NotSaved.into());
        }
        AtomicFile::new(&self.path(&proposal.id), &text(proposal)?)
            .and_then(AtomicFile::replace)
            .map_err(|_| WriteProblem::NotSaved)?;
        Ok(())
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// The folder, private to this person when Ibis makes it.
    fn folder(&self) -> Result<(), WriteError> {
        private_folder(&self.dir).map_err(|_| WriteProblem::NotSaved.into())
    }
}

fn request_id(proposal: &Proposal) -> Result<String, WriteError> {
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

fn text(proposal: &Proposal) -> Result<Vec<u8>, WriteError> {
    let mut proposal = proposal.clone();
    if proposal.status == Status::Rejected {
        proposal.fields.clear();
        proposal.source = None;
        proposal.edit = None;
        proposal.unverified = None;
        proposal.preferred_key = None;
        proposal.receipt = None;
        proposal.question = None;
    }
    let question = proposal.question.take();
    let mut bytes = serde_json::to_vec_pretty(&Stored { proposal, question }).map_err(|_| WriteProblem::NotSaved)?;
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

/// Returns how many it removed.
pub(crate) fn prune_backups(newest: &Path) -> usize {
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

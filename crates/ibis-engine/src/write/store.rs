//! Proposals on disk: one private JSON file each, `proposals/ID.json` beside
//! the app's settings, as recent citations are. Each file is written whole
//! and atomically with Unix mode 0600 in a folder with mode 0700. The oldest reviewed records are discarded when the journal fills. A file that cannot be read is left alone and listed as nothing.
use super::{FORMAT, MAX_PENDING, MAX_PROPOSAL_BYTES, Proposal, Status, Target, WriteError, WriteProblem};
use crate::service::now_ms;
use ibis_core::contract::{Fingerprint, Language};
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private, sync_directory};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Reviewed or declined additions kept for history.
const MAX_HISTORY: usize = 200;
const ID_DIGITS: usize = 16;

const RECOVERED: &str = "recovered-";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Recovered {
    UndoDone,
    UndoReady,
    UndoChanged,
    Rename,
    Merge,
    MergeChanged(Vec<PathBuf>),
    Damaged,
}

/// The folder proposals are kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposals {
    dir: PathBuf,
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
        let mut proposals = self.entries(false)?;
        proposals.sort_by(|a, b| b.created_ms.cmp(&a.created_ms).then_with(|| a.id.cmp(&b.id)));
        Ok(proposals)
    }

    /// An I/O error could hide a live receipt until after its key is reused.
    pub(super) fn for_addition(&self) -> Result<Vec<Proposal>, WriteError> {
        self.entries(true)
    }

    fn entries(&self, writing: bool) -> Result<Vec<Proposal>, WriteError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if !writing && error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(WriteProblem::StoreUnreadable.into()),
        };
        let mut proposals = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) if writing => return Err(WriteProblem::StoreUnreadable.into()),
                Err(_) => continue,
            };
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|s| s.strip_suffix(".json"))
                .filter(|id| valid_id(id))
            else {
                continue;
            };
            match self.read(id) {
                Ok(Some(proposal)) => proposals.push(proposal),
                Err(error) if writing => return Err(error),
                _ => {}
            }
        }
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
        Ok(serde_json::from_slice::<Proposal>(&bytes).ok().filter(|proposal| {
            proposal.ibis_proposal == FORMAT && proposal.id == id && bytes.len() <= MAX_PROPOSAL_BYTES
        }))
    }

    /// Exclusively hold the journal and library writer across Ibis processes.
    /// A stuck writer leaves other requests free to retry. The holder ends its
    /// change before it lets go, so one still open here was cut short: it is put
    /// right first, and nobody works on top of half a change.
    pub(crate) fn lock(&self) -> Result<FileLock, WriteError> {
        self.folder()?;
        let file = open_private(&self.dir.join(".lock")).map_err(|_| WriteProblem::NotSaved)?;
        let lock = FileLock::acquire(file, std::time::Duration::from_secs(3))
            .map_err(|_| WriteError::from(WriteProblem::NotSaved))?;
        for note in self.notes(super::files::UNFINISHED) {
            super::files::settle(self, &note, None);
        }
        for record in self.notes(super::merge_text::UNFINISHED) {
            super::merge_text::settle(self, &record);
        }
        Ok(lock)
    }

    /// Put right what a crash cut short, before a file is only read.
    pub(super) fn settle(&self) {
        if [super::files::UNFINISHED, super::merge_text::UNFINISHED]
            .iter()
            .any(|open| !self.notes(open).is_empty())
        {
            drop(self.lock());
        }
    }

    /// As many notes as a file keeps backups.
    pub(super) fn keep_newest(&self, prefix: &str) {
        let mut notes = self.notes(prefix);
        notes.sort_by_key(|note| fs::metadata(note).and_then(|note| note.modified()).ok());
        let excess = notes.len().saturating_sub(MAX_BACKUPS);
        for note in notes.into_iter().take(excess) {
            let _ = fs::remove_file(note);
        }
    }

    /// A plan that must survive until both the attachments and the library
    /// are in place. The writer holds the lock until it retires the note.
    pub(super) fn note(&self, prefix: &str, plan: &impl serde::Serialize) -> Result<PathBuf, WriteError> {
        let bytes = serde_json::to_vec(plan).map_err(|_| WriteProblem::NotSaved)?;
        let note = self.dir.join(format!("{prefix}{}.json", new_id(&bytes, 0)));
        AtomicFile::new(&note, &bytes)
            .and_then(AtomicFile::create)
            .map_err(|_| WriteProblem::NotSaved)?;
        Ok(note)
    }

    pub(super) fn notes(&self, prefix: &str) -> Vec<PathBuf> {
        fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    name.strip_prefix(prefix)
                        .and_then(|name| name.strip_suffix(".json").or_else(|| name.strip_suffix(".waiting")))
                        .is_some_and(valid_id)
                }) && entry.file_type().is_ok_and(|kind| kind.is_file())
            })
            .map(|entry| entry.path())
            .collect()
    }

    // A review or a new write may settle the change before a desktop listens.
    pub(super) fn report(&self, what: Recovered, path: &Path) -> Result<(), WriteError> {
        self.note(RECOVERED, &(what, path)).map(drop)
    }

    pub(super) fn read_note<T: serde::de::DeserializeOwned>(&self, path: &Path) -> Option<T> {
        let bytes = fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok().or_else(|| {
            let damaged = path.with_extension("invalid");
            self.report(Recovered::Damaged, &damaged).ok()?;
            fs::rename(path, damaged).ok()?;
            None
        })
    }

    pub(crate) fn interrupted(&self, language: Language) -> Option<String> {
        if !self.dir.is_dir() {
            return None;
        }
        let _lock = self.lock().ok()?;
        for mut proposal in self
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(Proposal::undo_broke_off)
        {
            let _ = self.recover_undo(&mut proposal);
        }
        let mut messages = Vec::new();
        for note in self.notes(super::files::UNFINISHED) {
            messages.extend(super::files::settle(self, &note, Some(language)));
        }
        messages.extend(super::merge_text::waiting(self, language));
        for note in self.notes(super::saved::ATTACHMENTS) {
            messages.extend(super::saved::settle(self, &note, language));
        }
        for note in self.notes(RECOVERED) {
            if let Some((what, path)) = self.read_note::<(Recovered, PathBuf)>(&note) {
                let mut files = String::new();
                let id = match what {
                    Recovered::UndoDone => "recovered-undo-done",
                    Recovered::UndoReady => "recovered-undo-ready",
                    Recovered::UndoChanged => "recovered-undo-changed",
                    Recovered::Rename => "recovered-rename",
                    Recovered::Merge => "recovered-merge",
                    Recovered::MergeChanged(changed) => {
                        files = changed
                            .iter()
                            .map(|path| super::place(path))
                            .collect::<Vec<_>>()
                            .join(", ");
                        "merge-changed"
                    }
                    Recovered::Damaged => "recovered-damaged",
                };
                messages.push(crate::catalogue::say(
                    language,
                    id,
                    &[("file", &super::place(&path)), ("changed", &files)],
                ));
                let _ = fs::remove_file(note);
            }
        }
        (!messages.is_empty()).then(|| messages.join("\n"))
    }

    /// Commit one library replacement and retain its newest backups together.
    /// The apply transaction already holds this store's writer lock. `undone`
    /// is the backup an undo puts back: the library holds that text again, so
    /// it makes room instead of the backup an earlier change needs.
    pub(super) fn replace_library(
        &self,
        target: &Target,
        before: &[u8],
        after: &[u8],
        undone: Option<&Path>,
        check: impl FnOnce(&Path) -> Result<(), WriteError>,
    ) -> Result<PathBuf, WriteError> {
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        super::merge_text::check_settled(self, target)?;
        let backup = self.backup_path(target)?;
        let undo = undone.map(|path| (path, new_id(&[], 0)));
        let staged = match &undo {
            Some((_, id)) => AtomicFile::new_at(&target.path, after, undo_stage(target, id)),
            None => AtomicFile::new(&target.path, after),
        }
        .and_then(AtomicFile::stored)
        .map_err(|_| WriteProblem::NotWritten)?;
        AtomicFile::new(&backup, before)
            .and_then(AtomicFile::create)
            .map_err(|_| WriteProblem::BackupFailed)?;
        // Withdraw the receipt before publishing. The backup itself records
        // which temporary name the atomic replacement will consume.
        let pending = if let Some((path, id)) = undo {
            let number = backup_number(path).ok_or(WriteProblem::BackupFailed)?;
            let stage = undo_stage(target, &id);
            let text = std::str::from_utf8(after).map_err(|_| WriteProblem::Invalid)?;
            let stamp = super::bib::created(&stage, &stage, text).ok();
            let stamp = stamp.as_ref().map_or("unknown", Fingerprint::as_str);
            let marked = path.with_file_name(format!("undo-{id}-{stamp}.ibis-backup-{number}"));
            sync_directory(&target.path);
            fs::rename(path, &marked).map_err(|_| {
                let _ = fs::remove_file(&backup);
                WriteProblem::BackupFailed
            })?;
            sync_directory(&marked);
            Some((path, marked))
        } else {
            None
        };
        // On refusal keep the stage alive until the receipt has its
        // original name again. Its absence would signal a published Undo.
        let written = match check(&backup) {
            Ok(()) => staged.replace().map_err(|_| WriteProblem::NotWritten.into()),
            Err(problem) => Err(problem),
        };
        if let Err(problem) = written {
            if let Some((path, marked)) = pending
                && fs::rename(marked, path).is_ok()
            {
                sync_directory(path);
            }
            let _ = fs::remove_file(&backup);
            return Err(problem);
        }
        if let Some((path, marked)) = pending {
            let _ = fs::remove_file(super::files::kept(path));
            let _ = fs::remove_file(marked);
        }
        self.prune_backups(&backup);
        Ok(backup)
    }

    /// Backups live in Ibis's data folder, isolated by resolved library identity.
    fn backup_path(&self, target: &Target) -> Result<PathBuf, WriteError> {
        let dir = self.backup_directory(target);
        private_folder(&dir).map_err(|_| WriteProblem::BackupFailed)?;
        let next = self
            .ready_backups(target)?
            .last()
            .map_or(Some(1), |(number, _)| number.checked_add(1))
            .ok_or(WriteProblem::BackupFailed)?;
        Self::backup_at(&dir, target, next)
    }

    fn backup_at(dir: &Path, target: &Target, next: u64) -> Result<PathBuf, WriteError> {
        let mut name = target
            .resolved
            .file_name()
            .ok_or(WriteProblem::BackupFailed)?
            .to_os_string();
        name.push(format!(".ibis-backup-{next}"));
        Ok(dir.join(name))
    }

    fn backup_directory(&self, target: &Target) -> PathBuf {
        let identity = Fingerprint::of_bytes(target.resolved.as_os_str().as_encoded_bytes());
        self.dir.with_file_name("library-backups").join(identity.as_str())
    }

    /// Under the writer lock, before a retry or another replacement. Only
    /// an unpublished Undo still has its own stage, even on drives without
    /// file IDs. A completed Undo must stay spent if the same text returns.
    fn ready_backups(&self, target: &Target) -> Result<Vec<(u64, PathBuf)>, WriteError> {
        let dir = self.backup_directory(target);
        let mut ready = Vec::new();
        for (number, path) in backups(&dir)? {
            let original = Self::backup_at(&dir, target, number)?;
            if path == original {
                ready.push((number, path));
                continue;
            }
            let (id, stamp) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("undo-"))
                .and_then(|name| name.split_once(".ibis-backup-"))
                .and_then(|(note, _)| note.split_once('-'))
                .filter(|(id, stamp)| {
                    valid_id(id)
                        && (*stamp == "unknown" || stamp.len() == 64 && stamp.bytes().all(|b| b.is_ascii_hexdigit()))
                })
                .ok_or(WriteProblem::BackupFailed)?;
            let stage = undo_stage(target, id);
            match fs::symlink_metadata(&stage) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::remove_file(&path).map_err(|_| WriteProblem::BackupFailed)?;
                    let _ = fs::remove_file(super::files::kept(&original));
                    sync_directory(&path);
                    continue;
                }
                Err(_) => return Err(WriteProblem::BackupFailed.into()),
                Ok(metadata) if !metadata.is_file() => continue,
                Ok(_) => {}
            }
            // An intact stage proves Undo never published. Restore only the
            // backup name. The receipt still has to match the current text.
            let text = super::bib::read(&stage)?;
            if text != super::bib::read(&path)?
                || stamp != "unknown" && super::bib::created(&stage, &stage, &text)?.as_str() != stamp
            {
                continue;
            }
            if original.try_exists().map_err(|_| WriteProblem::BackupFailed)? {
                return Err(WriteProblem::BackupFailed.into());
            }
            fs::rename(&path, &original).map_err(|_| WriteProblem::BackupFailed)?;
            sync_directory(&path);
            ready.push((number, original));
            if stamp != "unknown" {
                super::bib::discard_stage(&stage, stamp);
            }
        }
        Ok(ready)
    }

    /// The backup of the change that `names` recognizes, its text, and what
    /// `names` says of the change. An undo keeps a backup too, so the change
    /// before the one just undone is not the newest. Hold the writer lock:
    /// looking up a receipt can settle a stopped Undo.
    pub(super) fn replaced_by<T>(
        &self,
        target: &Target,
        names: impl Fn(&Path, &str) -> Option<T>,
    ) -> Result<(PathBuf, String, T), WriteError> {
        self.ready_backups(target)?
            .into_iter()
            .rev()
            .find_map(|(_, backup)| {
                let before = super::bib::read(&backup).ok()?;
                let change = names(&backup, &before)?;
                Some((backup, before, change))
            })
            .ok_or_else(|| WriteProblem::Changed.into())
    }

    /// Only called after replacement, while holding the proposal writer lock.
    fn prune_backups(&self, backup: &Path) {
        if let Some(dir) = backup.parent() {
            match backups(dir) {
                Ok(backups) => {
                    let excess = backups.len().saturating_sub(MAX_BACKUPS);
                    for (_, path) in backups.into_iter().take(excess) {
                        let _ = fs::remove_file(super::files::kept(&path));
                        if fs::remove_file(path).is_err() {
                            ibis_os::sync::log(format_args!("Ibis could not remove an old library backup"));
                        }
                    }
                }
                Err(_) => ibis_os::sync::log(format_args!("Ibis could not list old library backups")),
            }
        }
    }

    /// Insert within the journal's bounds while holding its writer lock.
    pub(super) fn create(&self, mut proposal: Proposal, kept: Vec<Proposal>) -> Result<Proposal, WriteError> {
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
            .filter(|proposal| {
                !proposal.undo_broke_off()
                    && matches!(proposal.status, Status::Kept | Status::Rejected | Status::Undone)
            })
            .collect();
        decided.sort_by_key(|proposal| proposal.decided_ms.unwrap_or(proposal.created_ms));
        let excess = decided.len().saturating_sub(MAX_HISTORY);
        for old in decided.into_iter().take(excess) {
            let _ = fs::remove_file(self.path(&old.id));
        }
        proposal.created_ms = now_ms();
        let bytes = text(&proposal)?;
        for attempt in 0..8u64 {
            proposal.id = new_id(&bytes, attempt);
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
    pub(super) fn decide(&self, id: &str, status: Status) -> Result<Proposal, WriteError> {
        let mut proposal = self.get(id)?;
        proposal.status = status;
        if status == Status::Undone {
            proposal.undoing = None;
        }
        proposal.decided_ms = Some(now_ms());
        self.save(&proposal)?;
        Ok(proposal)
    }

    pub(super) fn save(&self, proposal: &Proposal) -> Result<(), WriteError> {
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

/// Keep trying when the drive returns, without repeating the same warning.
pub(super) fn first_warning(note: &Path) -> bool {
    if note.extension().is_some_and(|ext| ext == "waiting") {
        return false;
    }
    let _ = fs::rename(note, note.with_extension("waiting"));
    true
}

fn text(proposal: &Proposal) -> Result<Vec<u8>, WriteError> {
    let mut bytes = serde_json::to_vec_pretty(proposal).map_err(|_| WriteProblem::NotSaved)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_PROPOSAL_BYTES {
        return Err(WriteProblem::TooLarge.into());
    }
    Ok(bytes)
}

/// Unique on this computer, and saying nothing about what was proposed.
fn new_id(content: &[u8], attempt: u64) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or_default();
    let mut seed = Vec::with_capacity(content.len() + 48);
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    seed.extend_from_slice(&attempt.to_le_bytes());
    seed.extend_from_slice(content);
    Fingerprint::of_bytes(&seed).as_str()[..ID_DIGITS].to_owned()
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == ID_DIGITS && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Applied library versions retained per library.
pub const MAX_BACKUPS: usize = 5;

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

fn undo_stage(target: &Target, id: &str) -> PathBuf {
    target.path.with_file_name(format!(".ibis-undo-{id}"))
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

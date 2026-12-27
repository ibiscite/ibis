//! Bounded reads and byte-preserving writes for bibliography files.
use super::folder::FileIdentity;
use super::{Proposals, Target, WriteError, WriteProblem};
use crate::Cancellation;
use crate::chosen::Chosen;
use ibis_core::citable::CitableFields;
use ibis_core::contract::Fingerprint;
use ibis_core::syntax::BibDialect;
use ibis_sources::LoadedLibrary;
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use serde_json::{Map, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Read regular UTF-8 text within the library size bound, I/O pool and deadline.
/// Refuse links: replacement would put a file where the link was.
pub(crate) fn read(path: &Path) -> Result<String, WriteError> {
    let path = path.to_path_buf();
    ibis_sources::inspect_io(move || read_sync(&path)).ok_or(WriteProblem::Unreadable)?
}

fn read_sync(path: &Path) -> Result<String, WriteError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| WriteProblem::Unreadable)?;
    if !metadata.is_file() || metadata.len() > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(WriteProblem::Unreadable.into());
    }
    read_file(&std::fs::File::open(path).map_err(|_| WriteProblem::Unreadable)?)
}

fn read_file(file: &std::fs::File) -> Result<String, WriteError> {
    let mut bytes = Vec::new();
    file.take(ibis_sources::MAX_LIBRARY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| WriteProblem::Unreadable)?;
    if bytes.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(WriteProblem::Unreadable.into());
    }
    String::from_utf8(bytes).map_err(|_| WriteProblem::Unreadable.into())
}

/// One writer for each file: Better BibTeX would replace a change to `file`,
/// a canonical path it exports to.
pub(super) fn ours(file: &Path) -> Result<(), WriteProblem> {
    if ibis_sources::zotero_source::kept_by_better_bibtex(file) {
        return Err(WriteProblem::KeptByBetterBibtex);
    }
    Ok(())
}

/// The last look before every write: an export can start after a review opened.
pub(super) fn check_write(target: &Target, text: &str, cancel: &Cancellation) -> Result<(), WriteProblem> {
    ours(&target.resolved)?;
    if std::fs::canonicalize(&target.path).ok().as_ref() != Some(&target.resolved) {
        return Err(WriteProblem::LinkMoved);
    }
    if !read(&target.path).is_ok_and(|latest| latest == text) {
        return Err(WriteProblem::Changed);
    }
    cancel.check().map_err(|_| WriteProblem::Cancelled)
}

pub(super) fn problem(problem: EditProblem) -> WriteError {
    match problem {
        EditProblem::NotClosed(line) => return WriteError::on_line(WriteProblem::NotClosed, line),
        EditProblem::Damaged => WriteProblem::Damaged,
        EditProblem::NotFound => WriteProblem::Changed,
        EditProblem::Repeated => WriteProblem::Repeated,
        // Only a field edit meets a value that is not plain text, and no write edits one.
        EditProblem::NotLiteral => WriteProblem::Invalid,
    }
    .into()
}

/// The references `before` holds, as the library shows them.
pub(super) fn load(file: &Target, before: &str) -> Result<LoadedLibrary, WriteError> {
    ibis_sources::load_text(file.library.clone(), "library.bib", before).map_err(|_| WriteProblem::Damaged.into())
}

/// `before`, for adding entries at its end. Damaged entries and keys used
/// twice stay as they are and are no hindrance, unless one is never closed or
/// the file is past a read limit.
pub(super) fn to_add<'a>(current: &LoadedLibrary, before: &'a str) -> Result<BibFile<'a>, WriteError> {
    if current.cut_short {
        return Err(WriteProblem::Damaged.into());
    }
    BibFile::for_adding(before).map_err(problem)
}

/// The text of `file` with `entry`, which holds `keys`, at its end. Read back
/// before it is written: every earlier entry is as it was, and only these came.
pub(super) fn appended(file: &BibFile<'_>, entry: &str, keys: &[&str]) -> Result<String, WriteError> {
    let after = file.append(entry);
    if !file.only_gains(&after, keys) {
        return Err(WriteProblem::Damaged.into());
    }
    Ok(after)
}

/// The references `before` holds, when all of it can be read and no key names
/// two entries: an entry is only changed in a file that needs no mending.
pub(super) fn sound(file: &Target, before: &str) -> Result<LoadedLibrary, WriteError> {
    let current = load(file, before)?;
    if !current.duplicate_keys.is_empty() {
        return Err(WriteProblem::Repeated.into());
    }
    if current.cut_short || !current.damaged_keys.is_empty() {
        return Err(WriteProblem::Damaged.into());
    }
    Ok(current)
}

/// The one entry writer: a new entry for `file` under `key`, in the file's
/// own dialect (classic entry and field names, including `journal` and
/// `year`, unless the file uses BibLaTeX) and its own layout.
pub(crate) fn entry(file: &BibFile<'_>, key: &str, fields: &Map<String, Value>) -> Result<String, WriteError> {
    Ok(file.style_entry(&entry_text(file, key, fields)?))
}

/// [`entry`] before it takes the file's layout.
pub(super) fn entry_text(file: &BibFile<'_>, key: &str, fields: &Map<String, Value>) -> Result<String, WriteError> {
    let dialect = if file.uses_biblatex() {
        BibDialect::Biblatex
    } else {
        BibDialect::Bibtex
    };
    ibis_core::syntax::bib_entry(dialect, key, &CitableFields::for_shared_file(fields.clone()))
        .ok_or_else(|| WriteError::about("key"))
}

/// The library file at `path`, which must be an absolute `.bib` path.
pub(crate) fn target(path: Chosen) -> Result<Target, WriteError> {
    if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
        return Err(WriteProblem::Invalid.into());
    }
    Target::of(path)
}

/// Names one replacement of `before` by `after`, kept in `backup`.
pub(super) fn token(backup: &Path, before: &str, after: &str) -> Fingerprint {
    let before = Fingerprint::of_bytes(before.as_bytes());
    let after = Fingerprint::of_bytes(after.as_bytes());
    Fingerprint::of_bytes(
        &[
            backup.as_os_str().as_encoded_bytes(),
            before.as_str().as_bytes(),
            after.as_str().as_bytes(),
        ]
        .concat(),
    )
}

/// The backup of the change `named`, which left the library holding `after`.
pub(super) fn backup_of(store: &Proposals, target: &Target, after: &str, named: &Fingerprint) -> Option<PathBuf> {
    let is = |backup: &Path, before: &str| (token(backup, before, after) == *named).then_some(());
    store.replaced_by(target, is).ok().map(|(backup, ..)| backup)
}

/// Names the file at `path`, not only its text `after`: every save makes another one.
pub(super) fn created(path: &Path, object: &Path, after: &str) -> Result<Fingerprint, WriteError> {
    let identity = FileIdentity::of(object, false).ok_or(WriteProblem::Changed)?;
    Ok(creation(path, identity, after))
}

fn creation(path: &Path, FileIdentity(volume, index, detail): FileIdentity, after: &str) -> Fingerprint {
    token(path, &format!("\0created:{volume}:{index}:{detail}"), after)
}

/// Undo can stop between restoring the old list and retiring its backup.
/// A later extraction with identical text must not bring that list back.
pub(super) fn extracted(text: &Fingerprint, file: &Fingerprint) -> Fingerprint {
    Fingerprint::of_bytes(&[text.as_str().as_bytes(), b"\0extracted", file.as_str().as_bytes()].concat())
}

/// Replace `before` with `after` in `target`, keeping a backup, while the
/// file still holds `before`. The caller holds the store's writer lock. The
/// token returned undoes exactly this replacement with [`undo`].
pub(crate) fn replace(
    store: &Proposals,
    target: &Target,
    before: &str,
    after: &str,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    replace_while(store, target, before, after, || Ok(()), cancel)
}

/// Run the last checks after flushing the new text and the backup.
pub(super) fn replace_while(
    store: &Proposals,
    target: &Target,
    before: &str,
    after: &str,
    check: impl FnOnce() -> Result<(), WriteError>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let backup = store.replace_library(target, before.as_bytes(), after.as_bytes(), None, |_| {
        check()?;
        Ok(check_write(target, before, cancel)?)
    })?;
    Ok(token(&backup, before, after))
}

/// Put `before`, which `backup` holds, back in `target` for `current`.
pub(super) fn put_back(
    store: &Proposals,
    target: &Target,
    current: &str,
    backup: &Path,
    before: &str,
    cancel: &Cancellation,
    stands: &dyn Fn() -> Result<(), WriteProblem>,
) -> Result<(), WriteError> {
    store.replace_library(target, current.as_bytes(), before.as_bytes(), Some(backup), |_| {
        stands()?;
        Ok(check_write(target, current, cancel)?)
    })?;
    Ok(())
}

/// The one undo of a written `.bib` change: put back what the change `token`
/// names replaced, or remove the file it created, only while the file is
/// exactly as that change left it. Returns the PDFs the change attached, which
/// stay, from the file's folder.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    expected: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Vec<String>, WriteError> {
    undo_while(store, path, expected, cancel, &|| Ok(()))
}

/// Check the list before Undo restores a companion manuscript. The actual
/// replacement checks again, since either file could change in between.
pub(crate) fn check_merge_undo(store: &Proposals, path: &Path, expected: &Fingerprint) -> Result<(), WriteError> {
    let target = target(Chosen::saved(path))?;
    let current = read(path)?;
    store.replaced_by(&target, |backup, before| {
        (token(backup, before, &current) == *expected).then_some(())
    })?;
    Ok(())
}

pub(crate) fn undo_while(
    store: &Proposals,
    path: &Path,
    expected: &Fingerprint,
    cancel: &Cancellation,
    stands: &dyn Fn() -> Result<(), WriteProblem>,
) -> Result<Vec<String>, WriteError> {
    let _lock = store.lock()?;
    #[cfg(windows)]
    let (current, named) = {
        let name = path.to_owned();
        let (file, text) = ibis_sources::inspect_io(move || {
            // The same opaque token can also name a backup. Restoring one
            // only needs the ordinary read when a writer prevents deletion.
            let Ok(file) = ibis_os::checked_file::windows_file(&name, true) else {
                let text = read_sync(&name).map_err(|_| WriteProblem::Changed)?;
                return Ok((None, text));
            };
            let text = read_file(&file)?;
            Ok::<_, WriteError>((Some(file), text))
        })
        .ok_or(WriteProblem::Unreadable)??;
        let named = match &file {
            Some(file) => FileIdentity::opened(file).map(|identity| creation(path, identity, &text)),
            None => created(path, path, &text).ok(),
        };
        if named.as_ref() == Some(expected) {
            let file = file.ok_or(WriteProblem::Changed)?;
            target(Chosen::saved(path))?;
            cancel.check().map_err(|_| WriteProblem::Cancelled)?;
            ibis_os::checked_file::remove_opened(file).map_err(|_| WriteProblem::NotWritten)?;
            return Ok(Vec::new());
        }
        (text, named)
    };
    #[cfg(not(windows))]
    let (current, named) = {
        let text = read(path)?;
        let named = created(path, path, &text).ok();
        (text, named)
    };
    #[cfg(not(windows))]
    if named.as_ref() == Some(expected) {
        check_write(&target(Chosen::saved(path))?, &current, cancel)?;
        if created(path, path, &current)? != *expected {
            return Err(WriteProblem::Changed.into());
        }
        stands()?;
        std::fs::remove_file(path).map_err(|_| WriteProblem::NotWritten)?;
        ibis_os::atomic_file::sync_directory(path);
        return Ok(Vec::new());
    }
    let target = target(Chosen::saved(path))?;
    enum Change {
        Text,
        Renamed,
        Extracted,
    }
    let (backup, before, change) = store.replaced_by(&target, |backup, before| {
        let text = token(backup, before, &current);
        if text == *expected {
            return Some(Change::Text);
        }
        if super::files::token(&text) == *expected {
            return Some(Change::Renamed);
        }
        (extracted(&text, named.as_ref()?) == *expected).then_some(Change::Extracted)
    })?;
    let files_too = matches!(change, Change::Renamed);
    let renamed = if files_too {
        super::files::reversed(path, &backup, cancel)?
    } else {
        Vec::new()
    };
    let unchanged = || {
        stands()?;
        if matches!(change, Change::Extracted) && created(path, path, &current).ok() != named {
            return Err(WriteProblem::Changed);
        }
        Ok(())
    };
    let write = || put_back(store, &target, &current, &backup, &before, cancel, &unchanged);
    super::files::rename_and(store, path, renamed, write, |()| None)?;
    Ok(if files_too {
        Vec::new()
    } else {
        super::saved::left(path, &before, &current)
    })
}

/// Append cited entries under their chosen keys. The caller holds the writer
/// lock, but may have read the library before taking it.
pub(super) fn append_while(
    store: &Proposals,
    file: &Target,
    before: &str,
    after: &str,
    keys: &[String],
    check: impl FnOnce() -> Result<(), WriteError>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    check_write(file, before, cancel)?;
    let keys: Vec<_> = keys.iter().map(String::as_str).collect();
    Adding::Batch(&keys).publish(store, file, before, after, || {
        replace_while(store, file, before, after, check, cancel)
    })
}

pub(super) enum Adding<'a> {
    One(&'a super::Proposal),
    Batch(&'a [&'a str]),
}

impl Adding<'_> {
    /// The caller holds the writer lock and has checked that the keys are free.
    /// Even if an earlier Undo never made it to disk, its receipt must not
    /// become usable again when the very same entry goes back in.
    pub(super) fn publish(
        self,
        store: &Proposals,
        file: &Target,
        before: &str,
        after: &str,
        write: impl FnOnce() -> Result<Fingerprint, WriteError>,
    ) -> Result<Fingerprint, WriteError> {
        use super::{Destination, Receipt, Status};
        let mut older = Vec::new();
        for mut old in store.for_addition()? {
            let (Destination::Bibtex { file: target, .. }, Some(Receipt::Bibtex { key, .. })) =
                (&old.target, &old.receipt)
            else {
                continue;
            };
            let reused = match self {
                Self::One(new) => {
                    new.id != old.id && new.receipt.as_ref().and_then(Receipt::bibtex_key) == Some(key.as_str())
                }
                Self::Batch(keys) => keys.contains(&key.as_str()),
            };
            if target.resolved != file.resolved || !reused {
                continue;
            }
            // A batch can arrive before recovery. Replacing a completed Undo
            // with a new guard would revive its receipt if this write stopped.
            if old.undo_broke_off() {
                store.recover_undo(&mut old)?;
                if old.undoing.is_some() {
                    return Err(WriteProblem::Changed.into());
                }
                if old.receipt.is_none() {
                    continue;
                }
            }
            match old.status {
                // Recovery must not mistake the new entry for this unfinished write.
                Status::Writing => {
                    old.unwritten();
                    store.save(&old)?;
                }
                Status::Kept | Status::Applied => older.push(old),
                _ => {}
            }
        }
        if older.is_empty() {
            return write();
        }
        // Use the same two file states as a stopped Undo. A stop before the
        // replacement leaves the old receipt ready, one after it retires it.
        let guard = super::PendingUndo {
            before: created(&file.path, &file.resolved, before).ok(),
            after: Fingerprint::of_bytes(after.as_bytes()),
        };
        let guarded = older.iter().try_for_each(|old| {
            let mut pending = old.clone();
            pending.undoing = Some(guard.clone());
            store.save(&pending)
        });
        let result = guarded.and_then(|()| write());
        for old in older {
            if result.is_ok() {
                let _ = store.decide(&old.id, Status::Undone);
            } else {
                let _ = store.save(&old);
            }
        }
        result
    }
}

impl super::PendingUndo {
    pub(super) fn completed(&self, file: &Target, text: &str) -> Result<bool, WriteError> {
        if std::fs::canonicalize(&file.path).ok().as_ref() != Some(&file.resolved) {
            return Err(WriteProblem::LinkMoved.into());
        }
        if Fingerprint::of_bytes(text.as_bytes()) == self.after {
            return Ok(true);
        }
        if self.before.as_ref() == Some(&created(&file.path, &file.resolved, text)?) {
            return Ok(false);
        }
        Err(WriteProblem::Changed.into())
    }
}

/// Remove one appended entry its receipt names, while that entry is as it
/// was added; an entry already gone is left gone. `begun` names the file an
/// earlier try to remove it began on, and `begin` notes this one's. The caller
/// holds the store's writer lock.
pub(super) fn remove_appended(
    store: &Proposals,
    file: &Target,
    receipt: &super::Receipt,
    begun: Option<&super::PendingUndo>,
    begin: impl FnOnce(super::PendingUndo) -> Result<(), WriteError>,
    cancel: &Cancellation,
) -> Result<(), WriteError> {
    let super::Receipt::Bibtex {
        key,
        entry,
        offset,
        length,
        appended,
        ..
    } = receipt
    else {
        return Err(WriteProblem::Invalid.into());
    };
    let before = read(&file.path)?;
    if let Some(begun) = begun
        && begun.completed(file, &before)?
    {
        return Ok(());
    }
    let bibliography = BibFile::for_adding(&before).map_err(problem)?;
    let current = match bibliography.entry(key) {
        // Its key still stands here, in an entry that changed since.
        Err(EditProblem::NotFound) if bibliography.key_taken(key) => return Err(WriteProblem::Changed.into()),
        // The library already has the result of Undo. Record it before returning
        // so an interrupted Undo can never remove a later addition.
        Err(EditProblem::NotFound) => {
            return begin(super::PendingUndo {
                before: None,
                after: Fingerprint::of_bytes(before.as_bytes()),
            });
        }
        current => current.map_err(problem)?,
    };
    if Fingerprint::of_bytes(current.text().as_bytes()) != *entry {
        return Err(WriteProblem::Changed.into());
    }
    let bounds = *offset..offset.checked_add(*length).ok_or(WriteProblem::Changed)?;
    // The same text can stand at the old place inside another entry.
    let place = current.place();
    if place.start < bounds.start || place.end > bounds.end {
        return Err(WriteProblem::Changed.into());
    }
    let removed = before
        .get(bounds.clone())
        .filter(|text| Fingerprint::of_bytes(text.as_bytes()) == *appended)
        .ok_or(WriteProblem::Changed)?;
    // Keep the text written after the entry off the line before it.
    let separator = if bounds.start > 0
        && !before[..bounds.start].ends_with('\n')
        && before[bounds.end..].starts_with(|ch| ch != '\n' && ch != '\r')
    {
        if removed.starts_with("\r\n") { "\r\n" } else { "\n" }
    } else {
        ""
    };
    let mut after = before.clone();
    after.replace_range(bounds, separator);
    begin(super::PendingUndo {
        before: created(&file.path, &file.resolved, &before).ok(),
        after: Fingerprint::of_bytes(after.as_bytes()),
    })?;
    replace(store, file, &before, &after, cancel).map(|_| ())
}

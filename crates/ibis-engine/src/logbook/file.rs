//! How a file that a person's other programs write too gets a new text: on the
//! disk first, traded in one go, and never over a save that isn't the one read.
use crate::write::{self, Locked, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{AtomicFile, OLD, Replaced, StoredFile, settle_aside, sync_directory};
use std::path::{Path, PathBuf};

/// The object at a name, never a symlink. Check a staged file before
/// creating it, or a directory before keeping the PDFs it contains.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FileIdentity(pub u64, pub u128, pub u128);
impl FileIdentity {
    pub(crate) fn named(&self) -> Fingerprint {
        Fingerprint::of_bytes(format!("{self:?}").as_bytes())
    }

    #[cfg(windows)]
    pub(crate) fn opened(file: &std::fs::File) -> Option<Self> {
        let (volume, index) = ibis_os::checked_file::windows_identity(file)?;
        // NTFS may give the staged file its predecessor's creation time on rename.
        Some(Self(volume, index, 0))
    }

    pub(crate) fn of(path: &Path, directory: bool) -> Option<Self> {
        #[cfg(windows)]
        if !directory {
            return Self::opened(&ibis_os::checked_file::windows_file(path, false).ok()?);
        }
        let metadata = std::fs::symlink_metadata(path).ok()?;
        if metadata.is_dir() != directory || (!directory && !metadata.is_file()) {
            return None;
        }
        // Inodes can be reused after deletion. Include birth time where available.
        let birth = metadata
            .created()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_nanos());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Self(metadata.dev(), metadata.ino().into(), birth))
        }
        #[cfg(windows)]
        {
            use winsafe::{HFILE, co};

            // The safe binding takes UTF-8; never open a truncated or lossy path.
            let path = path.to_str().filter(|path| !path.contains('\0'))?;
            let (handle, _) = HFILE::CreateFile(
                path,
                co::GENERIC::default(),
                Some(co::FILE_SHARE::READ | co::FILE_SHARE::WRITE | co::FILE_SHARE::DELETE),
                None,
                co::DISPOSITION::OPEN_EXISTING,
                co::FILE_ATTRIBUTE::NORMAL,
                Some(co::FILE_FLAG::BACKUP_SEMANTICS | co::FILE_FLAG::OPEN_REPARSE_POINT),
                None,
                None,
            )
            .ok()?;
            let info = handle.GetFileInformationByHandle().ok()?;
            // Check the opened object too: the name could have changed since
            // symlink_metadata. A zero index cannot prove a folder's identity.
            if info.dwFileAttributes.has(co::FILE_ATTRIBUTE::DIRECTORY) != directory
                || info.dwFileAttributes.has(co::FILE_ATTRIBUTE::REPARSE_POINT)
                || info.nFileIndex() == 0
            {
                return None;
            }
            Some(Self(
                u64::from(info.dwVolumeSerialNumber),
                info.nFileIndex().into(),
                birth,
            ))
        }
        #[cfg(not(any(unix, windows)))]
        {
            None
        }
    }
}

pub(crate) fn identity(path: &Path) -> Option<Fingerprint> {
    FileIdentity::of(path, false).map(|file| file.named())
}

/// Compare binary copies too, without holding a whole PDF in memory.
pub(super) fn fingerprint(path: &Path) -> Option<Fingerprint> {
    use std::io::Read;
    let path = path.to_owned();
    ibis_sources::inspect_io(move || {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        let file = std::fs::File::open(&path).ok()?;
        Fingerprint::of_reader(file.take(meta.len().saturating_add(1)), &|| false).ok()
    })
    .flatten()
}

pub(super) fn publication(path: &Path, staged: &StoredFile, replaces: bool) -> Result<super::Staged, WriteError> {
    Ok(super::Staged {
        file: identity(staged.staged_path()).ok_or(WriteProblem::NotWritten)?,
        replaces: if replaces {
            Some(identity(path).ok_or(WriteProblem::Changed)?)
        } else {
            None
        },
    })
}

/// Stage every destination of a change before publishing the first.
pub(super) fn prepare(step: &super::Step) -> Result<Option<StoredFile>, WriteError> {
    use super::Document;
    let path = match &step.document {
        Document::Bib { path } | Document::Text { path } => path,
        Document::Output { path } => {
            super::output::prepare(path, step)?;
            return Ok(None);
        }
        _ => return Ok(None),
    };
    let moves: Vec<_> = step
        .edits
        .iter()
        .map(|edit| super::Move { edit, back: false })
        .collect();
    if let [one] = moves.as_slice()
        && one.edit.spot.is_empty()
        && one.edit.before.is_none()
    {
        let text = one
            .edit
            .after
            .as_ref()
            .and_then(|a| a.text.as_ref())
            .ok_or(WriteProblem::Invalid)?;
        return staged(path, text.as_bytes(), &absent(), &step.mark).map(Some);
    }
    if ibis_os::atomic_file::has_other_name(path).map_err(|_| WriteProblem::Unreadable)? {
        return Err(WriteProblem::HardLink.into());
    }
    let before = write::bib::read(path)?;
    let input = Fingerprint::of_bytes(before.as_bytes());
    let after = if matches!(step.document, Document::Bib { .. }) {
        super::bib::moved(&before, &moves)?
    } else {
        super::text::moved(path, &before, &input, &moves)?
    };
    if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(WriteProblem::TooLarge.into());
    }
    if Fingerprint::of_bytes(after.as_bytes()) != step.mark {
        return Err(WriteProblem::Changed.into());
    }
    staged(path, after.as_bytes(), &input, &step.mark).map(Some)
}

impl super::Order<'_> {
    pub(super) fn stage(
        &self,
        path: &Path,
        bytes: &[u8],
        before: &Fingerprint,
        after: &Fingerprint,
    ) -> Result<StoredFile, WriteError> {
        let Some(file) = self.staged.take() else {
            return staged(path, bytes, before, after);
        };
        if after != self.mark || fingerprint(file.staged_path()).as_ref() != Some(after) {
            return Err(WriteProblem::Changed.into());
        }
        Ok(file)
    }
}

/// Two computers can save settings at the same time. Each trades under
/// its own temporary name, and checks what actually came out.
pub(crate) fn settings(staged: StoredFile, before: Option<&Fingerprint>, written: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let Some(before) = before else { return staged.create() };
    let aside = staged.staged_path().to_owned();
    let after = Fingerprint::of_bytes(written.as_bytes());
    match staged.replace_only(
        &aside,
        |file| fingerprint(file).as_ref() == Some(before),
        |file| fingerprint(file).as_ref() == Some(&after),
    )? {
        Replaced::Yes => Ok(()),
        Replaced::No => Err(ErrorKind::AlreadyExists.into()),
        Replaced::Kept(path) => Err(Error::other(write::place(&path))),
    }
}

/// The file is on disk. A stop before the swap leaves a record for [`settle_beside`].
pub(crate) fn staged(
    path: &Path,
    text: &[u8],
    before: &Fingerprint,
    after: &Fingerprint,
) -> Result<StoredFile, WriteError> {
    let aside = aside(path, before, after).ok_or(WriteProblem::NotWritten)?;
    let staged = AtomicFile::editing(path, text, &aside).and_then(AtomicFile::stored);
    Ok(staged.map_err(|_| WriteProblem::NotWritten)?)
}

/// Replace the file at `path` that holds `before` with `after`, and never
/// another program's save.
pub(crate) fn replace(
    path: &Path,
    staged: StoredFile,
    before: &Fingerprint,
    after: &Fingerprint,
) -> Result<(), WriteError> {
    replace_if(path, staged, before, after, |_| true)
}

/// Check what the edit depends on at the last comparison and the identity
/// of the file that actually came out of the trade.
pub(super) fn replace_if(
    path: &Path,
    staged: StoredFile,
    before: &Fingerprint,
    after: &Fingerprint,
    check: impl Fn(&Path) -> bool,
) -> Result<(), WriteError> {
    if ibis_os::atomic_file::has_other_name(path).map_err(|_| WriteProblem::Unreadable)? {
        return Err(WriteProblem::HardLink.into());
    }
    let aside = aside(path, before, after).ok_or(WriteProblem::NotWritten)?;
    let holds = |file: &Path, text: &Fingerprint| fingerprint(file).as_ref() == Some(text);
    let (seen, ours) = (|file: &Path| holds(file, before), |file: &Path| holds(file, after));
    // A disk that failed can have kept an earlier try there.
    match settle_aside(&aside, path, seen, ours) {
        Ok(Replaced::Yes | Replaced::No) => {}
        Ok(Replaced::Kept(_)) => return Err(WriteProblem::OtherSave.into()),
        Err(_) => return Err(WriteProblem::NotWritten.into()),
    }
    // macOS counts a reader as a possible writer too. Give a brief read
    // time to finish before the last comparison. The trade still checks
    // the handle on the file that actually came out.
    #[cfg(target_os = "macos")]
    {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while let Some(problem) = open_elsewhere(path) {
            if problem == WriteProblem::OpenUnknown || std::time::Instant::now() >= until {
                return Err(problem.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let held = |other| {
        seen(path)
            .then(|| open_elsewhere(path))
            .flatten()
            .unwrap_or(other)
            .into()
    };
    match staged.replace_only(&aside, |file| seen(file) && check(file), ours) {
        Ok(Replaced::Yes) => Ok(()),
        Ok(Replaced::Kept(_)) => Err(WriteProblem::OtherSave.into()),
        Ok(Replaced::No) => Err(held(WriteProblem::Changed)),
        Err(_) => Err(held(WriteProblem::NotWritten)),
    }
}

/// Why a file can't be replaced while another program may still write to it.
fn open_elsewhere(path: &Path) -> Option<WriteProblem> {
    use ibis_os::atomic_file::{InUse, open_elsewhere};
    match open_elsewhere(path) {
        InUse::No => None,
        InUse::Yes => Some(WriteProblem::OpenElsewhere),
        InUse::Unknown => Some(WriteProblem::OpenUnknown),
    }
}

/// How much of a print names a text here.
const PRINT: usize = 16;

fn short(print: &Fingerprint) -> &str {
    let print = print.as_str();
    &print[print.len() - PRINT..]
}

/// Where a write to `path` waits. The name says which texts Ibis knows, so
/// after a stop it needs no other record.
pub(crate) fn aside(path: &Path, before: &Fingerprint, after: &Fingerprint) -> Option<PathBuf> {
    let name = asides(path)?;
    Some(path.with_file_name(format!("{name}{}-{}", short(before), short(after))))
}

fn asides(path: &Path) -> Option<String> {
    let name = Fingerprint::of_bytes(path.file_name()?.as_encoded_bytes());
    Some(format!(".ibis-{}-", short(&name)))
}

/// Put away what a stop left beside `path`, and tell the person of a save that
/// someone else made in that moment. For a writer, before it looks at the file.
pub(crate) fn settle_beside(store: &Locked, path: &Path) -> Result<(), WriteError> {
    use ibis_os::atomic_file::{WRITING, settle_writing};
    let failed = |_| WriteError::from(WriteProblem::Unreadable);
    let (Some(folder), Some(start)) = (path.parent(), asides(path)) else {
        return Ok(());
    };
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?.file_name();
        let name = entry.to_str().map(|name| name.strip_suffix(OLD).unwrap_or(name));
        let Some((name, (before, after))) =
            name.and_then(|name| Some((name, name.strip_prefix(&start)?.split_once('-')?)))
        else {
            continue;
        };
        #[cfg(not(windows))]
        if before == "remove" {
            let print = |s: &str| serde_json::from_value::<Fingerprint>(s.into()).ok();
            let Some((id, text)) = after
                .split_once('-')
                .and_then(|(id, text)| Some((print(id)?, print(text)?)))
            else {
                continue;
            };
            let kept = folder.join(name);
            if let Err(error) = finish_removal(path, &kept, &id, &text, || true) {
                match error.kind() {
                    problem if problem.is_theirs() => {}
                    WriteProblem::OtherSave => {
                        store.report(crate::catalogue::Notice::OtherSave {
                            file: write::place(path),
                            kept: write::place(&kept),
                        })?;
                    }
                    _ => return Err(error),
                }
            }
            continue;
        }
        let holds = |file: &Path, text: &str| fingerprint(file).is_some_and(|now| short(&now) == text);
        let writing = after.split_once(WRITING);
        let after = writing.map_or(after, |(text, _)| text);
        if ![before, after]
            .iter()
            .all(|s| s.len() == PRINT && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        if writing.is_some() {
            settle_writing(&folder.join(name), path, |file| holds(file, after)).map_err(failed)?;
            continue;
        }
        let kept = settle_aside(
            &folder.join(name),
            path,
            |file| holds(file, before),
            |file| holds(file, after),
        );
        if let Replaced::Kept(kept) = kept.map_err(failed)? {
            store.report(crate::catalogue::Notice::OtherSave {
                file: write::place(path),
                kept: write::place(&kept),
            })?;
        }
    }
    Ok(())
}

pub(crate) type Rename = (write::files::RenamedFile, write::files::Traits);

/// A PDF takes its new name only after the list is staged. The list on
/// disk decides which names survive a failed swap or an interrupted Undo.
pub(super) fn carry(
    carrier: &dyn super::Carrier,
    order: &super::Order<'_>,
    renamed: &[Rename],
    check: &dyn Fn(Option<super::Staged>) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    if renamed.is_empty() {
        return carrier.carry_out(order, check);
    }
    let super::Document::Bib { path } = &order.permit.document else {
        return Err(WriteProblem::Invalid.into());
    };
    let moves = order.moves(&order.permit.document)?;
    let names: Vec<_> = renamed
        .iter()
        .filter(|(file, _)| {
            moves
                .iter()
                .any(|one| one.edit.spot.is_empty() || one.edit.spot == file.key)
        })
        .cloned()
        .collect();
    let moved = std::cell::Cell::new(false);
    let result = carrier.carry_out(order, &|created| {
        check(created)?;
        let (count, result) = write::files::rename(path, &names, order.permit.back);
        moved.set(count > 0);
        result?;
        order.permit.check()
    });
    if moved.get() && (result.is_err() || order.permit.back) {
        let left = write::files::follow(path, &names);
        if !left.is_empty() {
            return Err(WriteError::naming(
                WriteProblem::NotPutBack,
                left.iter().map(|one| one.name),
            ));
        }
    }
    result
}

pub(super) fn recover_names(files: &Locked, path: &Path, renamed: &[Rename], warned: bool) -> Result<bool, WriteError> {
    let left = write::files::follow(path, renamed);
    let waiting = left.iter().any(|one| !one.taken);
    if !waiting || !warned {
        let places = left
            .iter()
            .flat_map(|one| [Some(one.name), one.conflict])
            .flatten()
            .collect::<Vec<_>>();
        files.report(crate::catalogue::Notice::Names {
            file: write::place(path),
            files: places.into_iter().map(str::to_owned).collect(),
        })?;
    }
    Ok(!waiting)
}

/// Publish only the object whose identity reached the record.
pub(super) fn create(
    order: &super::Order<'_>,
    path: &Path,
    text: &str,
    check: &dyn Fn(Option<super::Staged>) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    let after = Fingerprint::of_bytes(text.as_bytes());
    let staged = order.stage(path, text.as_bytes(), &absent(), &after)?;
    let id = identity(staged.staged_path()).ok_or(WriteProblem::NotWritten)?;
    check(Some(super::Staged {
        file: id.clone(),
        replaces: None,
    }))?;
    write::bib::ours(path)?;
    staged.create_original().map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => WriteProblem::Changed,
        _ => WriteProblem::NotWritten,
    })?;
    if identity(path) != Some(id) || !holds(path, &after) {
        return Err(WriteProblem::NotWritten.into());
    }
    Ok(())
}

/// A mark no UTF-8 file can have, even an empty one.
pub(super) fn absent() -> Fingerprint {
    Fingerprint::of_bytes(&[0xff])
}

fn holds(path: &Path, print: &Fingerprint) -> bool {
    write::bib::read(path).is_ok_and(|text| Fingerprint::of_bytes(text.as_bytes()) == *print)
}

/// Remove a file the change created, only while it is that very file.
pub(super) fn remove(
    path: &Path,
    after: &Fingerprint,
    file: Option<&Fingerprint>,
    safe: impl FnOnce(&Path) -> bool,
) -> Result<(), WriteError> {
    let id = file.ok_or(WriteProblem::Changed)?;
    #[cfg(windows)]
    {
        let opened = ibis_os::checked_file::windows_file(path, true).map_err(|_| WriteProblem::NotWritten)?;
        let same = FileIdentity::opened(&opened).is_some_and(|file| file.named() == *id)
            && write::bib::read_file(&opened).is_ok_and(|text| Fingerprint::of_bytes(text.as_bytes()) == *after);
        if !same || !safe(path) {
            return Err(WriteProblem::Changed.into());
        }
        ibis_os::checked_file::remove_opened(opened).map_err(|_| WriteProblem::NotWritten)?;
    }
    #[cfg(not(windows))]
    {
        write::bib::check_same(&write::Target::real(path), after, &Default::default())?;
        if identity(path).as_ref() != Some(id) {
            return Err(WriteProblem::Changed.into());
        }
        let aside = removal_path(path, id, after).ok_or(WriteProblem::NotWritten)?;
        ibis_os::atomic_file::rename_free(path, &aside).map_err(|_| WriteProblem::NotWritten)?;
        finish_removal(path, &aside, id, after, || safe(&aside))?;
    }
    sync_directory(path);
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn removal_path(path: &Path, id: &Fingerprint, after: &Fingerprint) -> Option<PathBuf> {
    let name = asides(path)?;
    Some(path.with_file_name(format!("{name}remove-{}-{}", id.as_str(), after.as_str())))
}

/// Check the object that actually lost the name. A competing save goes back.
#[cfg(not(windows))]
fn finish_removal(
    path: &Path,
    aside: &Path,
    id: &Fingerprint,
    after: &Fingerprint,
    safe: impl FnOnce() -> bool,
) -> Result<(), WriteError> {
    let mut problem = WriteProblem::Changed;
    if safe() && identity(aside).as_ref() == Some(id) {
        match open_elsewhere(aside) {
            Some(open) => problem = open,
            None if holds(aside, after) => {
                std::fs::remove_file(aside).map_err(|_| WriteProblem::NotWritten)?;
                return Ok(());
            }
            None => {}
        }
    }
    ibis_os::atomic_file::rename_free(aside, path).map_err(|_| WriteProblem::OtherSave)?;
    Err(problem.into())
}

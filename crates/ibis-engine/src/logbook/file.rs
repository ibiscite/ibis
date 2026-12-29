//! How a file that a person's other programs write too gets a new text: on the
//! disk first, traded in one go, and never over a save that isn't the one read.
use crate::write::{self, FileIdentity, Locked, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{AtomicFile, OLD, Replaced, StoredFile, settle_aside, sync_directory};
use std::path::{Path, PathBuf};

pub(crate) fn identity(path: &Path) -> Option<Fingerprint> {
    FileIdentity::of(path, false).map(|file| file.named())
}

/// `text`, on the disk already, to [`replace`] the file at `path`. A stop
/// before that leaves a record for [`settle_beside`].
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
    let (seen, ours) = (|file: &Path| holds(file, before), |file: &Path| holds(file, after));
    // A disk that failed can have kept an earlier try there.
    match settle_aside(&aside, path, seen, ours) {
        Ok(Replaced::Yes | Replaced::No) => {}
        Ok(Replaced::Kept(_)) => return Err(WriteProblem::OtherSave.into()),
        Err(_) => return Err(WriteProblem::NotWritten.into()),
    }
    match staged.replace_only(&aside, |file| seen(file) && check(file), ours) {
        Ok(Replaced::Yes) => Ok(()),
        Ok(Replaced::No) => Err(WriteProblem::Changed.into()),
        Ok(Replaced::Kept(_)) => Err(WriteProblem::OtherSave.into()),
        Err(_) => Err(WriteProblem::NotWritten.into()),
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
            if let Err(error) = finish_removal(path, &kept, &id, &text) {
                match error.kind() {
                    WriteProblem::Changed => {}
                    WriteProblem::OtherSave => {
                        let args =
                            [("file", path), ("kept", &kept)].map(|(name, path)| (name.into(), write::place(path)));
                        store.report(&[("recovered-other-save".into(), args.into())])?;
                    }
                    _ => return Err(error),
                }
            }
            continue;
        }
        let holds = |file: &Path, text: &str| {
            write::bib::read(file).is_ok_and(|now| short(&Fingerprint::of_bytes(now.as_bytes())) == text)
        };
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
            let args = [("file", path), ("kept", &kept)].map(|(name, path)| (name.into(), write::place(path)));
            store.report(&[("recovered-other-save".into(), args.into())])?;
        }
    }
    Ok(())
}

/// Publish only the object whose identity reached the record.
pub(super) fn create(
    path: &Path,
    text: &str,
    check: &dyn Fn(Option<super::Staged>) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    let after = Fingerprint::of_bytes(text.as_bytes());
    let (staged, id) = stage_creation(path, text, &after)?;
    check(Some(super::Staged {
        file: id.clone(),
        replaces: None,
    }))?;
    publish_creation(path, staged, &after, &id)
}

/// Record this identity before the new file can get its name.
pub(crate) fn stage_creation(
    path: &Path,
    text: &str,
    after: &Fingerprint,
) -> Result<(StoredFile, Fingerprint), WriteError> {
    let staged = staged(path, text.as_bytes(), &absent(), after)?;
    let id = identity(staged.staged_path()).ok_or(WriteProblem::NotWritten)?;
    Ok((staged, id))
}

pub(crate) fn publish_creation(
    path: &Path,
    staged: StoredFile,
    after: &Fingerprint,
    id: &Fingerprint,
) -> Result<(), WriteError> {
    write::bib::ours(path)?;
    staged.create_original().map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => WriteProblem::Changed,
        _ => WriteProblem::NotWritten,
    })?;
    if identity(path).as_ref() != Some(id) || !holds(path, after) {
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
pub(crate) fn remove(path: &Path, after: &Fingerprint, file: Option<&Fingerprint>) -> Result<(), WriteError> {
    let id = file.ok_or(WriteProblem::Changed)?;
    #[cfg(windows)]
    {
        let opened = ibis_os::checked_file::windows_file(path, true).map_err(|_| WriteProblem::NotWritten)?;
        let same = FileIdentity::opened(&opened).is_some_and(|file| file.named() == *id)
            && write::bib::read_file(&opened).is_ok_and(|text| Fingerprint::of_bytes(text.as_bytes()) == *after);
        if !same {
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
        finish_removal(path, &aside, id, after)?;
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
fn finish_removal(path: &Path, aside: &Path, id: &Fingerprint, after: &Fingerprint) -> Result<(), WriteError> {
    if identity(aside).as_ref() == Some(id) && holds(aside, after) {
        std::fs::remove_file(aside).map_err(|_| WriteProblem::NotWritten)?;
        return Ok(());
    }
    ibis_os::atomic_file::rename_free(aside, path).map_err(|_| WriteProblem::OtherSave)?;
    Err(WriteProblem::Changed.into())
}

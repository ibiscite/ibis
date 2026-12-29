//! How a file that a person's other programs write too gets a new text: on the
//! disk first, traded in one go, and never over a save that isn't the one read.
use crate::write::{self, Locked, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{AtomicFile, OLD, Replaced, StoredFile, settle_aside};
use std::path::{Path, PathBuf};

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
    match staged.replace_only(&aside, seen, ours) {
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
    // Without its folder or its file there is nothing to say yet.
    for entry in std::fs::read_dir(folder).map_err(failed)?.flatten() {
        let entry = entry.file_name();
        let name = entry.to_str().map(|name| name.strip_suffix(OLD).unwrap_or(name));
        let Some((name, (before, after))) =
            name.and_then(|name| Some((name, name.strip_prefix(&start)?.split_once('-')?)))
        else {
            continue;
        };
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
            let args = [("file", path), ("kept", &kept)].map(|(name, path)| (name.into(), write::place(path)));
            store.report(&[("recovered-other-save".into(), args.into())])?;
        }
    }
    Ok(())
}

//! Bounded reads and byte-preserving writes for bibliography files.
use super::{Proposals, Target, WriteError, WriteProblem, change};
use crate::Cancellation;
use crate::chosen::Chosen;
use ibis_core::citable::CitableFields;
use ibis_core::contract::Fingerprint;
use ibis_core::syntax::BibDialect;
use ibis_sources::LoadedLibrary;
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use serde_json::{Map, Value};
use std::io::Read;
use std::path::Path;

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

pub(super) fn read_file(file: &std::fs::File) -> Result<String, WriteError> {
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
    check_same(target, &Fingerprint::of_bytes(text.as_bytes()), cancel)
}

/// [`check_write`] by what the text's fingerprint is.
pub(super) fn check_same(target: &Target, text: &Fingerprint, cancel: &Cancellation) -> Result<(), WriteProblem> {
    ours(&target.resolved)?;
    if std::fs::canonicalize(&target.path).ok().as_ref() != Some(&target.resolved) {
        return Err(WriteProblem::LinkMoved);
    }
    if !read(&target.path).is_ok_and(|latest| Fingerprint::of_bytes(latest.as_bytes()) == *text) {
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

/// Names one replacement of `before` by `after` in the file at `path`.
pub(super) fn token(path: &Path, before: &str, after: &str) -> Fingerprint {
    let before = Fingerprint::of_bytes(before.as_bytes());
    let after = Fingerprint::of_bytes(after.as_bytes());
    Fingerprint::of_bytes(
        &[
            path.as_os_str().as_encoded_bytes(),
            before.as_str().as_bytes(),
            after.as_str().as_bytes(),
        ]
        .concat(),
    )
}

/// Replace `before` with `after` in `target`, keeping a backup, while the
/// file still holds `before`. The caller holds the store's writer lock. The
/// token returned undoes exactly this replacement with [`super::change::undo`].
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
    change::write(store, change::Plan::edit(target, before, after), |_| Ok(()), check, cancel)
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
    let plan = change::Plan {
        keys: keys.to_vec(),
        ..change::Plan::edit(file, before, after)
    };
    change::write(store, plan, |_| Ok(()), check, cancel)
}

//! Publish the bibliography before any text that needs its keys. Each
//! replacement has the usual backup and Undo, and together they are one
//! change: all of them happen or none does.
use super::{
    Proposals, Target, WriteError, WriteProblem, bib,
    bibtools::{BibChange, FileUndo},
    manuscript,
};
use crate::{Cancellation, chosen::Chosen};
use ibis_core::contract::{Fingerprint, Language};
use ibis_sources::plain_path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct Edit {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

/// How a note's file name starts, beside the proposals.
pub(super) const UNFINISHED: &str = "merge-";

/// A merge into more than one file, noted from before its first replacement
/// until its last. Texts that cite the old keys beside a list with the new ones
/// can cite another paper, so a merge that stops halfway is put back.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Unfinished {
    library: PathBuf,
    /// What changes, in the order it is written: the bibliography, unless it
    /// already has everything, and then its texts.
    files: Vec<Half>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Half {
    path: PathBuf,
    before: Fingerprint,
    after: Fingerprint,
}

enum Settled<'a> {
    /// Every file is as the merge left it, or none is.
    Whole,
    PutBack,
    /// Someone changed these since, so all stay as they are.
    Changed(Vec<&'a Path>),
}

fn stamp(text: &str) -> Fingerprint {
    Fingerprint::of_bytes(text.as_bytes())
}

impl Unfinished {
    fn new(library: &Target, row: &[(Target, &Edit)]) -> Self {
        let files = row.iter().map(|(target, edit)| Half {
            path: target.path.clone(),
            before: stamp(&edit.before),
            after: stamp(&edit.after),
        });
        Self {
            library: library.path.clone(),
            files: files.collect(),
        }
    }

    /// The caller holds the store's writer lock.
    fn settle(&self, store: &Proposals) -> Result<Settled<'_>, WriteError> {
        let (mut written, mut changed) = (Vec::new(), Vec::new());
        for file in &self.files {
            let target = if file.path == self.library {
                bib::target(Chosen::saved(&file.path))?
            } else {
                manuscript::target(&file.path)?
            };
            let text = bib::read(&target.path)?;
            let now = stamp(&text);
            if now == file.after {
                written.push((target, text, &file.before));
            } else if now != file.before {
                changed.push(&*file.path);
            }
        }
        if written.is_empty() || written.len() == self.files.len() {
            return Ok(Settled::Whole);
        }
        if !changed.is_empty() {
            return Ok(Settled::Changed(changed));
        }
        // The texts first: the list keeps the keys they still need.
        for (target, text, before) in written.into_iter().rev() {
            let (backup, old, ()) = store.replaced_by(&target, |_, old| (stamp(old) == *before).then_some(()))?;
            bib::put_back(store, &target, &text, &backup, &old, &Cancellation::default(), &|| {
                Ok(())
            })?;
        }
        Ok(Settled::PutBack)
    }
}

/// Put a merge that a crash cut short back. The caller holds the writer lock.
pub(super) fn settle(store: &Proposals, note: &Path, language: Option<Language>) -> Option<String> {
    let merge: Unfinished = store.read_note(note)?;
    let library = super::place(&merge.library);
    let say =
        |id, files: &str| crate::catalogue::text_in(language?, id, None, &[("library", &library), ("files", files)]);
    match merge.settle(store) {
        Ok(Settled::Whole) => {
            let _ = std::fs::remove_file(note);
            None
        }
        Ok(Settled::PutBack) => {
            store.report(super::store::Recovered::Merge, &merge.library).ok()?;
            let _ = std::fs::remove_file(note);
            None
        }
        Ok(Settled::Changed(files)) => {
            let files: Vec<_> = files.into_iter().map(super::place).collect();
            let message = say("merge-changed", &files.join(", "))?;
            let _ = std::fs::remove_file(note);
            Some(message)
        }
        // A drive that is away can come back.
        Err(_) => {
            let message = say("merge-interrupted", "")?;
            super::store::first_warning(note).then_some(message)
        }
    }
}

pub(super) fn write(
    store: &Proposals,
    library: Edit,
    inputs: &[(PathBuf, Fingerprint)],
    texts: &[Edit],
    change: &mut BibChange,
    cancel: &Cancellation,
) -> Result<(), WriteError> {
    let _lock = store.lock()?;
    let bib = bib::target(Chosen::saved(&library.path))?;
    let check = || {
        for (i, (input, expected)) in inputs.iter().enumerate() {
            cancel.check().map_err(|_| WriteProblem::Cancelled)?;
            let current = if i == 0 {
                bib::read(input).ok().map(|text| Fingerprint::of_bytes(text.as_bytes()))
            } else {
                let stop = cancel.clone();
                ibis_sources::document::read(
                    input,
                    ibis_sources::document::MAX_OFFICE_BYTES,
                    std::sync::Arc::new(move || stop.is_cancelled()),
                )
                .ok()
                .map(|bytes| Fingerprint::of_bytes(&bytes))
            };
            if current.as_ref() != Some(expected) {
                return Err(WriteProblem::Changed);
            }
        }
        Ok(())
    };
    let mut seen = BTreeSet::new();
    let mut row = Vec::new();
    for edit in std::iter::once(&library).chain(texts) {
        let target = if edit.path == library.path {
            bib.clone()
        } else {
            manuscript::target(&edit.path)?
        };
        if !seen.insert(target.resolved.clone()) {
            return Err(WriteProblem::Invalid.into());
        }
        bib::check_write(&target, &edit.before, cancel)?;
        if edit.after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        if !texts.is_empty() {
            // Probe the destination and directory, retaining no staged files.
            drop(ibis_os::atomic_file::AtomicFile::new(&target.path, &[]).map_err(|_| WriteProblem::NotWritten)?);
        }
        if edit.before != edit.after {
            row.push((target, edit));
        }
    }
    let merge = Unfinished::new(&bib, &row);
    let note = (row.len() > 1).then(|| store.note(UNFINISHED, &merge)).transpose()?;
    let written = row.iter().enumerate().try_for_each(|(i, (target, edit))| {
        let stands = || {
            if i == 0 {
                check()?;
            }
            if edit.path != library.path {
                bib::check_write(&bib, &library.after, cancel)?;
            }
            Ok(())
        };
        let token = bib::replace_while(store, target, &edit.before, &edit.after, stands, cancel)?;
        if texts.is_empty() {
            change.undo = Some(token);
        } else {
            change.undos.push(FileUndo {
                file: plain_path(&edit.path),
                token,
            });
        }
        Ok(())
    });
    // The note stays while a file could not be put back.
    if written.is_err() && note.is_some() && !matches!(merge.settle(store), Ok(Settled::Whole | Settled::PutBack)) {
        let changed: Vec<_> = change.undos.iter().map(|undo| super::place(&undo.file)).collect();
        return Err(WriteError::naming(
            WriteProblem::MergeHalfway,
            changed.iter().map(String::as_str),
        ));
    }
    if let Some(note) = note {
        let _ = std::fs::remove_file(note);
    }
    change.undos.reverse();
    written
}

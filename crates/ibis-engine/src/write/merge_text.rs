//! Publish the bibliography before any text that needs its keys. Each
//! replacement stands on its own and has the usual backup and Undo.
use super::{
    Proposals, WriteError, WriteProblem, bib,
    bibtools::{BibChange, FileUndo},
    manuscript,
};
use crate::{Cancellation, chosen::Chosen};
use ibis_core::contract::Fingerprint;
use ibis_sources::plain_path;
use std::collections::BTreeSet;
use std::path::PathBuf;

pub(super) struct Edit {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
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
    for (i, (target, edit)) in row.iter().enumerate() {
        let stands = || {
            if i == 0 {
                check()?;
            }
            if edit.path != library.path {
                bib::check_write(&bib, &library.after, cancel)?;
            }
            Ok(())
        };
        match bib::replace_while(store, target, &edit.before, &edit.after, &stands, cancel) {
            Ok(token) if texts.is_empty() => change.undo = Some(token),
            Ok(token) => change.undos.push(FileUndo {
                file: plain_path(&edit.path),
                token,
            }),
            Err(error) if i == 0 => return Err(error),
            Err(_) => {
                change.not_written = row[i..].iter().map(|(_, edit)| plain_path(&edit.path)).collect();
                let names = change.not_written.iter().map(|p| super::place(p)).collect::<Vec<_>>();
                change.changes.summary =
                    crate::catalogue::text("bib-merge-stopped", None, &[("files", &names.join(", "))])
                        .unwrap_or_default();
                break;
            }
        }
    }
    change.undos.reverse();
    Ok(())
}

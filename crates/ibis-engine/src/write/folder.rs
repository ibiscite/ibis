//! Keeping a folder's PDFs: the one automatic write Ibis
//! makes outside a proposal, and only when the person keeps the folder. Each
//! PDF no entry names yet gets one appended entry in the folder's
//! `ibis-references.bib`, holding only what the PDF said about itself. No
//! entry is edited or removed and no PDF is touched. The append goes through
//! the proposal writer: its cross-process lock, a refusal if the file changed
//! since it was read, and backups before replacing an existing bibliography.

use super::bib;
use super::change::{Edit, Plan};
use super::{Locked, Proposals, Target, WriteError, WriteProblem};
use crate::{Cancellation, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::Fingerprint;
use ibis_sources::bibtex_edit::BibFile;
use ibis_sources::folder::{LIBRARY_FILE, file_value, list, unkept};
use ibis_sources::pdf::{PdfDetails, PdfReader, Refusal};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

/// PDFs read and appended in one write.
pub const KEEP_BATCH: usize = 100;

/// What one keep did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Kept {
    /// Entries appended, one per PDF.
    pub kept: usize,
    /// Of those, PDFs Ibis could not read details from: their entries hold
    /// only the file.
    pub unread: usize,
    /// PDFs to try again at the next keep, folder-relative: they timed out,
    /// were online-only, locked or gone, or the reader could not start.
    pub retried: Vec<String>,
    /// PDFs past this batch, kept by the next batch.
    pub waiting: usize,
    /// The folder held more than one listing reads.
    pub cut_short: bool,
}

impl Kept {
    /// Collect every batch in one keep, giving temporarily unreadable PDFs a
    /// chance on the next run instead of retrying them in the same run.
    pub fn gather<E>(mut keep: impl FnMut(&BTreeSet<String>) -> Result<Self, E>) -> Result<Self, E> {
        let mut total = Self::default();
        let mut skip = BTreeSet::new();
        loop {
            let batch = keep(&skip)?;
            total.kept += batch.kept;
            total.unread += batch.unread;
            total.cut_short |= batch.cut_short;
            skip.extend(batch.retried.iter().cloned());
            total.retried.extend(batch.retried);
            if batch.waiting == 0 {
                return Ok(total);
            }
        }
    }
}

impl Engine {
    /// Keep up to [`KEEP_BATCH`] of `folder`'s unkept PDFs in its
    /// `ibis-references.bib`, creating the file if it is missing. PDFs are
    /// read by the engine's PDF reader; without one nothing is kept. PDFs in
    /// `skip` (those an earlier batch of the same keep must try again later)
    /// are passed over, so they never hold up the PDFs after them.
    pub fn keep_folder(
        &self,
        store: &Proposals,
        folder: &Path,
        skip: &BTreeSet<String>,
        cancel: &Cancellation,
    ) -> Result<Kept, WriteError> {
        let reader: &PdfReader = self.pdf_reader().ok_or(WriteProblem::Unreadable)?;
        let store = store.lock()?;
        // PDFs are opened through the resolved folder in the plain form the
        // reader's local-file checks take; the write goes to the resolved
        // folder, which must still be the same folder when it is replaced. A
        // swap inside the moment between that check and the rename is not
        // caught, as for an applied proposal (write::apply_proposal).
        let given = std::path::absolute(folder).map_err(|_| WriteProblem::Unreadable)?;
        let resolved = std::fs::canonicalize(&given).map_err(|_| WriteProblem::Unreadable)?;
        let identity = FileIdentity::of(&resolved, true).ok_or(WriteProblem::Unreadable)?;
        let readable = ibis_sources::folder::readable(&given).map_err(|_| WriteProblem::Unreadable)?;
        let path = resolved.join(LIBRARY_FILE);
        let before = state(&path)?;
        let text = before.as_deref().unwrap_or_default();
        let file = BibFile::read(text).map_err(bib::problem)?;
        let listing = list(&resolved, &|| cancel.is_cancelled()).map_err(|_| WriteProblem::Unreadable)?;
        let named = ibis_sources::folder::kept_files(text);
        let waiting: Vec<String> = unkept(&listing, &named)
            .into_iter()
            .filter(|relative| !skip.contains(relative))
            .collect();
        let mut report = Kept {
            cut_short: listing.cut_short,
            ..Kept::default()
        };
        // New keys follow the file's own key style.
        let style = ibis_sources::load_text(ibis_sources::folder::library_id(&path), LIBRARY_FILE, text)
            .map(|loaded| super::KeyStyle::infer(loaded.snapshot.objects()))
            .unwrap_or_default();
        let mut taken = BTreeSet::new();
        let mut entries = Vec::new();
        let mut attempted = 0;
        for relative in waiting.iter().take(KEEP_BATCH) {
            attempted += 1;
            let stop = cancel.clone();
            let details = match reader.details(&readable.join(relative), Arc::new(move || stop.is_cancelled())) {
                Ok(details) => Some(details),
                // Settled: this file will never say more.
                Err(Refusal::Damaged | Refusal::NotPdf | Refusal::TooLarge) => None,
                Err(_) => {
                    report.retried.push(relative.clone());
                    continue;
                }
            };
            if cancel.is_cancelled() {
                return Err(WriteProblem::NotWritten.into());
            }
            let fields = details.as_ref().map(csl).unwrap_or_default();
            let key = style.key(&CitableFields::new(key_fields(&fields, relative)), |key| {
                file.key_taken(key) || taken.contains(&key.to_lowercase())
            });
            taken.insert(key.to_lowercase());
            entries.push(entry(&file, &key, fields, relative)?);
            report.unread += usize::from(details.is_none());
        }
        report.waiting = waiting.len() - attempted;
        report.kept = entries.len();
        if entries.is_empty() || cancel.is_cancelled() {
            return if cancel.is_cancelled() {
                Err(WriteProblem::NotWritten.into())
            } else {
                Ok(report)
            };
        }
        let mut after = text.to_owned();
        for entry in &entries {
            after = BibFile::read(&after).map_err(bib::problem)?.append(entry);
        }
        // Nothing may have changed: not the file (absent stays absent, a read
        // failure is a change), not the folder (never swapped for a link or
        // another folder), and the keep not cancelled.
        let check = || {
            if cancel.is_cancelled() {
                return Err(WriteProblem::NotWritten);
            }
            if FileIdentity::of(&resolved, true).as_ref() != Some(&identity)
                || std::fs::canonicalize(&given).ok().as_ref() != Some(&resolved)
            {
                return Err(WriteProblem::FolderChanged);
            }
            match state(&path) {
                Ok(now) if now == before => Ok(()),
                _ => Err(WriteProblem::FolderChanged),
            }
        };
        publish_library(&store, &path, before.as_deref(), &after, check)?;
        // The file watch would see it too; reading now shows the entries at once.
        let _ = self.reload_libraries(None, &Cancellation::default());
        Ok(report)
    }
}

fn publish_library(
    store: &Locked,
    path: &Path,
    before: Option<&str>,
    after: &str,
    check: impl Fn() -> Result<(), WriteProblem>,
) -> Result<(), WriteError> {
    let target = Target {
        library: ibis_sources::folder::library_id(path),
        path: path.to_owned(),
        resolved: path.to_owned(),
    };
    let written = if let Some(before) = before {
        bib::save(
            store,
            &target,
            before,
            after,
            ("index-folder", "home-local-import"),
            &Cancellation::default(),
            check,
        )
    } else {
        let plan = Plan {
            edits: vec![Edit {
                target,
                before: None,
                after: after.to_owned(),
            }],
            ..Plan::default()
        };
        super::change::write(store, plan, |_| Ok(()), || Ok(check()?), &Cancellation::default())
    };
    written.map(drop).map_err(|error| match error.kind() {
        // Another program can save the file after that check.
        WriteProblem::Changed => WriteProblem::FolderChanged.into(),
        _ => error,
    })
}

/// The library file's text, or `None` when there is none; any other failure
/// to read it is an error, never taken for absence.
fn state(path: &Path) -> Result<Option<String>, WriteError> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(WriteProblem::Unreadable.into()),
        Ok(_) => bib::read(path).map(Some),
    }
}

/// The object at a name, never a symlink. Check a staged file before
/// creating it, or a directory before keeping the PDFs it contains.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct FileIdentity(pub u64, pub u128, pub u128);
impl FileIdentity {
    pub(super) fn named(&self) -> Fingerprint {
        Fingerprint::of_bytes(format!("{self:?}").as_bytes())
    }

    #[cfg(windows)]
    pub(super) fn opened(file: &std::fs::File) -> Option<Self> {
        let (volume, index) = ibis_os::checked_file::windows_identity(file)?;
        // NTFS may give the staged file its predecessor's creation time on rename.
        Some(Self(volume, index, file.metadata().ok()?.len().into()))
    }

    pub(super) fn of(path: &Path, directory: bool) -> Option<Self> {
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

/// What a PDF said, as CSL fields: only what it stated.
pub(crate) fn csl(details: &PdfDetails) -> Map<String, Value> {
    let mut fields = Map::new();
    let kind = if details.container.is_some() {
        "article-journal"
    } else {
        "document"
    };
    fields.insert("type".into(), kind.into());
    let mut text = |name: &str, value: &Option<String>| {
        if let Some(value) = value {
            fields.insert(name.into(), value.clone().into());
        }
    };
    text("title", &details.title);
    text("container-title", &details.container);
    text("publisher", &details.publisher);
    text("volume", &details.volume);
    text("issue", &details.issue);
    text("page", &details.page);
    text("DOI", &details.doi);
    if !details.authors.is_empty() {
        fields.insert(
            "author".into(),
            details.authors.iter().map(|name| crate::online::person(name)).collect(),
        );
    }
    if let Some(issued) = &details.issued {
        let parts: Vec<Value> = issued
            .split('-')
            .filter_map(|part| part.parse::<u32>().ok())
            .map(Value::from)
            .collect();
        fields.insert("issued".into(), json!({ "date-parts": [parts] }));
    }
    fields
}

/// The fields a key is made from: the PDF's own, or, when it says nothing a
/// key uses, the words of its file name, for the key alone.
fn key_fields(fields: &Map<String, Value>, relative: &str) -> Map<String, Value> {
    if ["title", "author", "issued"]
        .iter()
        .any(|name| fields.contains_key(*name))
    {
        return fields.clone();
    }
    let stem = Path::new(relative)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("document")
        .replace(['_', '-', '.'], " ");
    let mut named = Map::new();
    named.insert("type".into(), "document".into());
    named.insert("title".into(), stem.into());
    named
}

/// The entry for the PDF at `relative`: Ibis's BibTeX writer over its
/// fields, with the `file` field first.
fn entry(file: &BibFile<'_>, key: &str, mut fields: Map<String, Value>, relative: &str) -> Result<String, WriteError> {
    fields.entry("type").or_insert_with(|| "document".into());
    let text = bib::entry_text(file, key, &fields)?;
    let (head, rest) = text.split_once('\n').ok_or(WriteProblem::Invalid)?;
    Ok(file.style_entry(&format!("{head}\n  file = {{{}}},\n{rest}", file_value(relative))))
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;

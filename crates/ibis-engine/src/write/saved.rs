//! Free PDFs saved beside a `.bib` library and attached to their entries in
//! the same change, removed again by its undo while they are as saved. The
//! copy of a PDF the person gave with one new reference stays: its undo takes
//! out the entry only, since another entry or file may name the copy by then.
//!
//! Only an entry with a DOI and no attached file on this computer gets one.
//! The PDF goes in the folder the library's attachments already use, or a
//! `PDFs` folder beside the `.bib`, under its reference's name.

use super::files::{folder, free_name, inside, joined, once_each, records, split};
use super::{WriteError, WriteProblem};
use crate::online::OpenAccess;
use ibis_core::contract::Fingerprint;
use ibis_sources::attachments::{file_tokens, written_path};
use ibis_sources::bibtex_edit::BibFile;
use ibis_sources::bibtex_tools as tools;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The folder beside the `.bib` for PDFs when its attachments use none yet.
const NEW_FOLDER: &str = "PDFs/";

/// One free PDF to save, as Unpaywall names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FreePdf {
    pub key: String,
    /// Where the free copy is.
    pub url: String,
    /// The new file's path from the library's folder.
    pub to: String,
    /// submittedVersion, acceptedVersion or publishedVersion, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

/// Each entry's key and DOI where the entry has no file on this computer.
pub(super) fn wanted(bib: &Path, text: &str) -> Vec<(String, String)> {
    let Some(base) = folder(bib) else { return Vec::new() };
    let Ok(file) = BibFile::read(text) else {
        return Vec::new();
    };
    let values = tools::field_values(&file, "file");
    let attached: BTreeSet<&str> = values
        .iter()
        .filter(|(_, value)| {
            file_tokens(value).iter().any(|token| {
                token
                    .relative
                    .as_ref()
                    .is_none_or(|relative| inside(&base, relative).is_some())
            })
        })
        .map(|(key, _)| *key)
        .collect();
    let in_parts = |entry: &&ibis_sources::bibtex_edit::Entry<'_>| matches!(entry.literal("file"), Some(Err(_)));
    let in_parts: BTreeSet<&str> = file
        .entries()
        .iter()
        .filter(in_parts)
        .map(|entry| entry.key.as_str())
        .collect();
    records(bib, text)
        .into_iter()
        .filter(|(key, _)| !attached.contains(key.as_str()) && !in_parts.contains(key.as_str()))
        .filter_map(|(key, record)| {
            let doi = record.csl.to_map().get("DOI")?.as_str()?.trim().to_owned();
            (!doi.is_empty()).then_some((key, doi))
        })
        .collect()
}

/// `text` with a free PDF attached to each entry `found` has one for, and
/// the PDFs to save.
pub(super) fn plan(bib: &Path, text: &str, found: &BTreeMap<String, OpenAccess>) -> (String, Vec<FreePdf>) {
    let unchanged = || (text.to_owned(), Vec::new());
    let Some(base) = folder(bib) else { return unchanged() };
    let Ok(file) = BibFile::read(text) else {
        return unchanged();
    };
    let folder = attachments_folder(&base, &file);
    let Some(directory) = joined(&base, &folder).or_else(|| folder.is_empty().then(|| base.clone())) else {
        return unchanged();
    };
    let records = records(bib, text);
    let names = names(text);
    let mut claimed = BTreeSet::new();
    let mut pdfs = Vec::new();
    for (key, access) in found {
        let (Some(record), Some(url)) = (records.get(key), access.pdf_url.as_ref().filter(|_| access.is_oa)) else {
            continue;
        };
        let name = crate::service::reference_file_name(record, Path::new("free.pdf"));
        let Some(name) = free_name(&directory, &folder, None, &names, &name, &mut claimed) else {
            continue;
        };
        pdfs.push(FreePdf {
            key: key.clone(),
            url: url.clone(),
            to: format!("{folder}{name}"),
            version: access.version.clone(),
            license: access.license.clone(),
        });
    }
    (attach(&file, &places(&pdfs)), pdfs)
}

/// `text` to look for file names in: an entry may name one that is missing now.
fn names(text: &str) -> String {
    text.replace('\\', "").to_lowercase()
}

/// Each PDF's entry and its path from the library's folder, as a field writes it.
pub(super) fn places(pdfs: &[FreePdf]) -> Vec<(String, String)> {
    pdfs.iter()
        .map(|pdf| (pdf.key.clone(), written_path(&pdf.to)))
        .collect()
}

/// `file`'s text with each of `pdfs`, by key and written path, attached to its
/// entry, after any file the entry names, written as the file writes
/// attachments. An entry that names its file in parts stays as it is.
pub(super) fn attach(file: &BibFile<'_>, pdfs: &[(String, String)]) -> String {
    let jabref = tools::field_values(file, "file")
        .iter()
        .any(|(_, value)| value.starts_with(':'));
    let replaced: Vec<(usize, String)> = file
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let own = pdfs
                .iter()
                .filter(|(key, _)| *key == entry.key)
                .map(|(_, to)| if jabref { format!(":{to}:PDF") } else { to.clone() });
            let token = own.collect::<Vec<_>>().join(";");
            if token.is_empty() {
                return None;
            }
            let value = match entry.literal("file") {
                Some(Ok(existing)) if !existing.trim().is_empty() => format!("{existing};{token}"),
                Some(Err(_)) => return None,
                _ => token,
            };
            Some((index, entry.edited_text(&[("file", Some(format!("{{{value}}}")))])))
        })
        .collect();
    file.with_entries(&replaced)
}

/// `path` as a file field names it: from the library's folder when it is in
/// there, so the folder can move, else in full. Never copied or moved.
fn named(base: &Path, path: &Path) -> Option<String> {
    let path = path
        .strip_prefix(base)
        .map_or_else(|_| ibis_sources::plain_path(path), Path::to_owned);
    let path = path.to_str()?;
    Some(written_path(&if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }))
}

impl crate::Engine {
    /// Name a PDF on this computer in the `.bib` entry of `item`. Returns the
    /// file and the token that undoes it, or none when the entry has it already.
    /// `is_it` says whether the entry is still the work the person chose.
    pub(crate) fn attach_pdf(
        &self,
        settings: &Path,
        item: &ibis_core::contract::ItemRef,
        is_it: &dyn Fn(&ibis_core::contract::Record) -> bool,
        pdf: &Path,
        cancel: &crate::Cancellation,
    ) -> Result<Option<super::BatchUndo>, WriteError> {
        let super::Destination::Bibtex { file, .. } = self.add_destination(settings, Some(&item.library))? else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let is_pdf = pdf.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
        let pdf = std::fs::canonicalize(pdf).ok().filter(|pdf| is_pdf && pdf.is_file());
        let pdf = pdf.ok_or(WriteProblem::Unreadable)?;
        let store = super::Proposals::beside(settings);
        let _lock = store.lock()?;
        let before = super::bib::read(&file.path)?;
        let bibliography = BibFile::read(&before).map_err(super::bib::problem)?;
        let current = super::bib::sound(&file, &before)?;
        let entry = current.snapshot.get(item).and_then(|object| object.object.as_record());
        if entry.is_some_and(|record| !is_it(record)) {
            return Err(WriteProblem::Changed.into());
        }
        let key = entry
            .and_then(|record| record.citation_key().ok().flatten())
            .ok_or(WriteProblem::UnknownReference)?;
        let base = folder(&file.path).ok_or(WriteProblem::Changed)?;
        let has = |text: &str| {
            let text = BibFile::read(text).ok()?;
            let values = tools::field_values(&text, "file");
            let (_, value) = values.iter().find(|(owner, _)| *owner == key)?;
            let mut paths = file_tokens(value).into_iter().filter_map(|token| token.path);
            paths
                .any(|path| std::fs::canonicalize(base.join(path)).is_ok_and(|path| path == pdf))
                .then_some(())
        };
        if has(&before).is_some() {
            return Ok(None);
        }
        let named = named(&base, &pdf).ok_or(WriteProblem::Invalid)?;
        let after = attach(&bibliography, &[(key.to_owned(), named)]);
        // A name the field can't hold is refused, never written as something else.
        has(&after).ok_or(WriteProblem::Invalid)?;
        super::bib::check_write(&file, &before, cancel)?;
        let token = super::bib::replace(&store, &file, &before, &after, cancel)?;
        let _ = self.reload_libraries(Some(&file.library), &crate::Cancellation::default());
        Ok(Some(super::BatchUndo::File {
            path: file.path.clone(),
            token,
        }))
    }
}

/// The PDFs of new entries, each with its place beside the library and not yet there.
pub(super) struct Copies {
    base: PathBuf,
    folder: String,
    directory: PathBuf,
    names: String,
    claimed: BTreeSet<String>,
    /// By key, as the undo token names them. None for a copy that is there.
    files: BTreeMap<String, Vec<(String, Option<super::Pdf>)>>,
}

impl Copies {
    pub(super) fn new(bib: &Path, text: &str, file: &BibFile<'_>) -> Result<Self, WriteError> {
        let base = folder(bib).ok_or(WriteProblem::Changed)?;
        let folder = attachments_folder(&base, file);
        let directory = joined(&base, &folder)
            .or_else(|| folder.is_empty().then(|| base.clone()))
            .ok_or(WriteProblem::Invalid)?;
        Ok(Self {
            base,
            folder,
            directory,
            names: names(text),
            claimed: BTreeSet::new(),
            files: BTreeMap::new(),
        })
    }

    pub(super) fn add(
        &mut self,
        key: &str,
        fields: &serde_json::Map<String, serde_json::Value>,
        pdf: super::Pdf,
    ) -> Result<(), WriteError> {
        let name = crate::service::fields_file_name(fields, Path::new("new.pdf"));
        let name = free_name(
            &self.directory,
            &self.folder,
            None,
            &self.names,
            &name,
            &mut self.claimed,
        );
        let name = name.ok_or(WriteProblem::NotWritten)?;
        let to = format!("{}{name}", self.folder);
        self.files.entry(key.to_owned()).or_default().push((to, Some(pdf)));
        Ok(())
    }

    /// [`Copies::add`], for a change whose undo leaves the PDF: when an undo or a
    /// try that broke off left the same one here, the entry names that.
    pub(super) fn add_or_name(
        &mut self,
        key: &str,
        fields: &serde_json::Map<String, serde_json::Value>,
        pdf: super::Pdf,
    ) -> Result<(), WriteError> {
        let name = crate::service::fields_file_name(fields, Path::new("new.pdf"));
        if fingerprint(&self.directory.join(&name)) != Some(named_bytes(Sha256::digest(&pdf.bytes))) {
            return self.add(key, fields, pdf);
        }
        let to = format!("{}{name}", self.folder);
        self.files.entry(key.to_owned()).or_default().push((to, None));
        Ok(())
    }

    /// `text` with each PDF attached to its entry.
    pub(super) fn attached(&self, text: String) -> Result<String, WriteError> {
        if self.files.is_empty() {
            return Ok(text);
        }
        let places: Vec<_> = (self.files.iter())
            .flat_map(|(key, files)| files.iter().map(|(to, _)| (key.clone(), written_path(to))))
            .collect();
        let file = BibFile::for_adding(&text).map_err(super::bib::problem)?;
        Ok(attach(&file, &places))
    }

    /// Where the first PDF goes, from the library's folder.
    pub(super) fn first(&self) -> Option<String> {
        self.files.values().flatten().next().map(|(to, _)| to.clone())
    }

    /// Put them all in place, or none.
    pub(super) fn save(self, bib: &Path) -> Result<Vec<(PathBuf, Fingerprint)>, WriteError> {
        // Beside the library, which is there: its folder for PDFs may not be.
        let staged = |(to, pdf): (String, super::Pdf)| Ok((to, super::batch::staged(&self.base, &pdf.bytes)?));
        let new = self
            .files
            .into_values()
            .flatten()
            .filter_map(|(to, pdf)| Some((to, pdf?)));
        let staged: Result<Vec<_>, WriteError> = new.map(staged).collect();
        save(bib, staged?)
    }
}

/// Put each new PDF at its path from the library's folder, never over a file;
/// all or none. Each comes back with its fingerprint, for the undo token.
pub(super) fn save(
    bib: &Path,
    staged: impl IntoIterator<Item = (String, tempfile::NamedTempFile)>,
) -> Result<Vec<(PathBuf, Fingerprint)>, WriteError> {
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let mut saved = Vec::new();
    for (to, file) in staged {
        let placed = place(&base, &to, file);
        match placed {
            Ok(done) => saved.push(done),
            Err(error) => {
                remove(&saved);
                return Err(error);
            }
        }
    }
    Ok(saved)
}

fn place(base: &Path, relative: &str, file: tempfile::NamedTempFile) -> Result<(PathBuf, Fingerprint), WriteError> {
    let to = joined(base, relative).ok_or(WriteProblem::Invalid)?;
    let parent = to.parent().ok_or(WriteProblem::Invalid)?;
    std::fs::create_dir_all(parent).map_err(|_| WriteProblem::NotWritten)?;
    if std::fs::canonicalize(parent).ok().as_deref() != Some(parent) {
        return Err(WriteProblem::Changed.into());
    }
    let fingerprint = fingerprint(file.path()).ok_or(WriteProblem::NotWritten)?;
    file.persist_noclobber(&to).map_err(|_| WriteProblem::Changed)?;
    Ok((to, fingerprint))
}

/// Whether the file at `relative` from the folder of `bib` is there.
pub(super) fn beside(bib: &Path, relative: &str) -> bool {
    folder(bib)
        .and_then(|base| joined(&base, relative))
        .is_some_and(|path| path.is_file())
}

/// Remove files this change saved, each only while it is as saved.
pub(super) fn remove(saved: &[(PathBuf, Fingerprint)]) {
    for (path, bytes) in saved {
        if fingerprint(path).as_ref() == Some(bytes) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The undo token of a change that saved files: it names each file's bytes,
/// so the undo removes them only while they are as saved.
pub(super) fn token(text_token: &Fingerprint, saved: &[(PathBuf, Fingerprint)]) -> Fingerprint {
    let mut bytes = text_token.as_str().as_bytes().to_vec();
    bytes.extend_from_slice(b"\0saved files");
    for (_, fingerprint) in saved {
        bytes.extend_from_slice(fingerprint.as_str().as_bytes());
    }
    Fingerprint::of_bytes(&bytes)
}

/// The files `after` attaches that `before` did not, in the folder of
/// `bib`, with their fingerprints now.
pub(super) fn added(bib: &Path, before: &str, after: &str) -> Option<Vec<(PathBuf, Fingerprint)>> {
    let base = folder(bib)?;
    let (Ok(old), Ok(new)) = (BibFile::for_adding(before), BibFile::for_adding(after)) else {
        return None;
    };
    let old = once_each(tools::field_values(&old, "file"));
    let mut added = Vec::new();
    for (key, value) in once_each(tools::field_values(&new, "file")) {
        let earlier: BTreeSet<String> = old
            .get(key)
            .map(|value| {
                file_tokens(value)
                    .into_iter()
                    .filter_map(|token| token.relative)
                    .collect()
            })
            .unwrap_or_default();
        for relative in file_tokens(value).into_iter().filter_map(|token| token.relative) {
            if !earlier.contains(&relative) {
                let path = inside(&base, &relative)?;
                let fingerprint = fingerprint(&path)?;
                added.push((path, fingerprint));
            }
        }
    }
    Some(added)
}

/// The folder most of the library's attachments are in, from its folder,
/// ending in a separator, or [`NEW_FOLDER`] when none is.
fn attachments_folder(base: &Path, file: &BibFile<'_>) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (_, value) in tools::field_values(file, "file") {
        for relative in file_tokens(value).into_iter().filter_map(|token| token.relative) {
            if inside(base, &relative).is_some() {
                *counts.entry(split(&relative).0.to_owned()).or_default() += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or_else(|| NEW_FOLDER.to_owned(), |(folder, _)| folder)
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer).ok()? {
            0 => break,
            read => digest.update(&buffer[..read]),
        }
    }
    Some(named_bytes(digest.finalize()))
}

fn named_bytes(digest: impl AsRef<[u8]>) -> Fingerprint {
    let hex: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    Fingerprint::of_bytes(hex.as_bytes())
}

//! PDFs saved beside a `.bib` library and attached to their entries in the same
//! change. Undo takes the entries' words back and leaves the PDFs, saying where
//! they are: another entry or file may name them by then, and Ibis can't know.
//!
//! Only an entry with a DOI and no attached file on this computer gets a free one.
//! A PDF goes in the folder the library's attachments already use, or a
//! `PDFs` folder beside the `.bib`, under its reference's name.

use super::files::{folder, found, free_name, inside, joined, name_key, records, split};
use super::folder::FileIdentity;
use super::{WriteError, WriteProblem};
use crate::online::OpenAccess;
use ibis_core::contract::Fingerprint;
use ibis_sources::attachments::{FileToken, file_tokens, written_path};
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

/// Each entry's key and DOI where the entry has no file on this computer and may be given one.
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
    let Some(hides) = tools::first_file_hides(&file) else {
        return Vec::new();
    };
    let unwritable: BTreeSet<&str> = file
        .entries()
        .iter()
        .enumerate()
        .filter(|(place, entry)| match entry.literal("file") {
            Some(literal) => literal.is_err(),
            None => hides.contains(place),
        })
        .map(|(_, entry)| entry.key.as_str())
        .collect();
    records(bib, text)
        .into_iter()
        .filter(|(key, _)| !attached.contains(key.as_str()) && !unwritable.contains(key.as_str()))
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
/// After it, each attached file's path as it is read, since a `file:` link
/// writes a space as `%20`.
pub(super) fn names(text: &str) -> String {
    let mut names = text.replace('\\', "");
    let attached = BibFile::read(text).ok().and_then(|file| tools::attached_paths(&file));
    for path in attached.into_iter().flatten() {
        names.push('\n');
        names.push_str(&path);
    }
    name_key(&names)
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
        let entry = bibliography.entry(key).map_err(super::bib::problem)?;
        let existing = entry.file_tokens().ok_or(WriteProblem::Invalid)?;
        let directory = ibis_sources::plain_path(&base);
        let identity = FileIdentity::of(&pdf, false);
        let chosen = |token: &FileToken| {
            let Some(path) = &token.path else { return false };
            let path = directory.join(path);
            // A hard link has a different canonical name. Follow a symlink
            // only when the name itself didn't give us a regular file.
            if let Some(id) = &identity {
                let other =
                    FileIdentity::of(&path, false).or_else(|| FileIdentity::of(&path.canonicalize().ok()?, false));
                return other.as_ref() == Some(id);
            }
            path.canonicalize().is_ok_and(|path| path == pdf)
        };
        if existing.iter().any(chosen) {
            return Ok(None);
        }
        let literal = entry.literal("file");
        let blocked = match literal {
            None => tools::first_file_hides(&bibliography).is_none_or(|hides| {
                let mut entries = bibliography.entries().iter().enumerate();
                entries.any(|(place, other)| other.key == entry.key && hides.contains(&place))
            }),
            Some(Err(_)) => tools::file_is_shared(&bibliography, entry) != Some(false),
            Some(Ok(_)) => false,
        };
        if blocked {
            return Err(WriteProblem::Invalid.into());
        }
        let named = named(&base, &pdf).ok_or(WriteProblem::Invalid)?;
        let after = if matches!(literal, Some(Err(_))) {
            // Keep the original expression, including comments between parts.
            // Only append to a list whose local files we can account for.
            if identity.is_none() || existing.iter().any(|token| token.path.is_none()) {
                return Err(WriteProblem::Invalid.into());
            }
            for other in bibliography.entries().iter().filter(|other| other.key != key) {
                cancel.check().map_err(|_| WriteProblem::Cancelled)?;
                if other.fields().any(|(name, _)| name.starts_with("bdsk-file-"))
                    || other.has("file") && other.file_tokens().ok_or(WriteProblem::Invalid)?.iter().any(chosen)
                {
                    return Err(WriteProblem::Invalid.into());
                }
            }
            let written = entry.written("file").ok_or(WriteProblem::Invalid)?;
            let first = existing.first().ok_or(WriteProblem::Invalid)?;
            let token = if first.written.starts_with(':') {
                format!(":{named}:PDF")
            } else {
                named
            };
            entry.edited(&[("file", Some(format!("{written} # {{;{token}}}")))])
        } else {
            attach(&bibliography, &[(key.to_owned(), named)])
        };
        // The reader must see every old token followed by just the chosen PDF.
        let edited = BibFile::read(&after).map_err(super::bib::problem)?;
        let tokens = edited
            .entry(key)
            .map_err(super::bib::problem)?
            .file_tokens()
            .ok_or(WriteProblem::Invalid)?;
        let Some((last, old)) = tokens.split_last() else {
            return Err(WriteProblem::Invalid.into());
        };
        if !chosen(last) || !old.iter().map(|t| &t.path).eq(existing.iter().map(|t| &t.path)) {
            return Err(WriteProblem::Invalid.into());
        }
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
    owners: Option<BTreeSet<String>>,
    checked: BTreeMap<PathBuf, Option<Fingerprint>>,
    /// By key: its place, what it holds, and the PDF unless it is there already.
    files: BTreeMap<String, Vec<(String, Fingerprint, Option<super::Pdf>)>>,
}

impl Copies {
    pub(super) fn new(bib: &Path, text: &str, file: &BibFile<'_>) -> Result<Self, WriteError> {
        let base = folder(bib).ok_or(WriteProblem::Changed)?;
        let folder = attachments_folder(&base, file);
        let directory = joined(&base, &folder)
            .or_else(|| folder.is_empty().then(|| base.clone()))
            .ok_or(WriteProblem::Invalid)?;
        let owners = tools::attached_paths(file).map(|paths| {
            paths
                .iter()
                .filter_map(|path| found(&base, path))
                .map(|path| name_key(&path.to_string_lossy()))
                .collect()
        });
        Ok(Self {
            base,
            folder,
            directory,
            names: names(text),
            claimed: BTreeSet::new(),
            owners,
            checked: BTreeMap::new(),
            files: BTreeMap::new(),
        })
    }

    /// Give `key` its PDF. When an undo or a try that broke off left the same one
    /// here, the entry names that.
    pub(super) fn add(
        &mut self,
        key: &str,
        fields: &serde_json::Map<String, serde_json::Value>,
        pdf: super::Pdf,
    ) -> Result<(), WriteError> {
        let name = crate::service::fields_file_name(fields, Path::new("new.pdf"));
        let bytes = named_bytes(Sha256::digest(&pdf.bytes));
        let files = self.files.entry(key.to_owned()).or_default();
        if files.iter().any(|(_, content, _)| *content == bytes) {
            return Ok(());
        }
        let there = self.owners.as_ref().and_then(|owners| {
            super::files::candidates(&name).find(|candidate| {
                let relative = format!("{}{candidate}", self.folder);
                if self.claimed.contains(&name_key(&relative)) || self.names.contains(&name_key(candidate)) {
                    return false;
                }
                let Some(path) = inside(&self.base, &relative) else {
                    return false;
                };
                !owners.contains(&name_key(&path.to_string_lossy()))
                    && self
                        .checked
                        .entry(path)
                        .or_insert_with_key(|path| fingerprint(path))
                        .as_ref()
                        == Some(&bytes)
            })
        });
        let (name, pdf) = match there {
            Some(name) => {
                self.claimed.insert(name_key(&format!("{}{name}", self.folder)));
                (name, None)
            }
            None => {
                let free = free_name(
                    &self.directory,
                    &self.folder,
                    None,
                    &self.names,
                    &name,
                    &mut self.claimed,
                );
                (free.ok_or(WriteProblem::NotWritten)?, Some(pdf))
            }
        };
        files.push((format!("{}{name}", self.folder), bytes, pdf));
        Ok(())
    }

    /// `text` with each PDF attached to its entry.
    pub(super) fn attached(&self, text: String) -> Result<String, WriteError> {
        if self.files.is_empty() {
            return Ok(text);
        }
        let places: Vec<_> = (self.files.iter())
            .flat_map(|(key, files)| files.iter().map(|(to, ..)| (key.clone(), written_path(to))))
            .collect();
        let file = BibFile::for_adding(&text).map_err(super::bib::problem)?;
        Ok(attach(&file, &places))
    }

    /// Where the first PDF goes, from the library's folder.
    pub(super) fn first(&self) -> Option<String> {
        self.files.values().flatten().next().map(|(to, ..)| to.clone())
    }

    /// What a person says yes to with `change`: these PDFs in these places too.
    pub(super) fn confirm(&self, change: Fingerprint) -> Fingerprint {
        let files: Vec<_> = self
            .files
            .values()
            .flatten()
            .map(|(to, bytes, _)| (to, bytes))
            .collect();
        if files.is_empty() {
            return change;
        }
        Fingerprint::of_bytes(&serde_json::to_vec(&(change, files)).unwrap_or_default())
    }

    pub(super) fn save(
        self,
        store: &super::Proposals,
        file: &super::Target,
        before: &str,
        after: &str,
        adding: super::bib::Adding<'_>,
        cancel: &crate::Cancellation,
    ) -> Result<Fingerprint, WriteError> {
        let mut staged = Vec::new();
        let mut expected = BTreeMap::new();
        for (to, bytes, pdf) in self.files.into_values().flatten() {
            super::cancelled(cancel)?;
            if let Some(pdf) = pdf {
                staged.push((to.clone(), super::batch::staged(&self.base, &pdf.bytes)?));
            }
            expected.insert(to, bytes);
        }

        // A single addition already holds the lock and has a proposal on disk.
        let batch = matches!(adding, super::bib::Adding::Batch(_));
        let _lock = batch.then(|| store.lock()).transpose()?;
        super::bib::check_write(file, before, cancel)?;
        let note = if batch && !expected.is_empty() {
            let plan = Attachments {
                bib: file.resolved.clone(),
                before: Fingerprint::of_bytes(before.as_bytes()),
                after: Fingerprint::of_bytes(after.as_bytes()),
                files: expected.clone(),
            };
            Some(store.note(ATTACHMENTS, &plan)?)
        } else {
            None
        };
        let check = || {
            let changed = expected.iter().filter_map(|(to, bytes)| {
                let now = inside(&self.base, to).and_then(|path| fingerprint(&path));
                (now.as_ref() != Some(bytes)).then_some(to.as_str())
            });
            let mut changed = changed.peekable();
            if changed.peek().is_some() {
                return Err(WriteError::naming(WriteProblem::FilesReplaced, changed));
            }
            Ok(())
        };
        let result = adding.publish(store, file, before, after, || {
            save(&file.path, staged, || {
                super::bib::replace_while(store, file, before, after, check, cancel)
            })
        });
        if let Some(note) = note {
            let _ = std::fs::remove_file(note);
        }
        result
    }
}

pub(super) const ATTACHMENTS: &str = "attachments-";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachments {
    bib: PathBuf,
    before: Fingerprint,
    after: Fingerprint,
    files: BTreeMap<String, Fingerprint>,
}

/// Report what reached disk. Even a matching copy may belong to another entry now.
pub(super) fn settle(store: &super::Proposals, note: &Path, language: ibis_core::contract::Language) -> Option<String> {
    let plan: Attachments = store.read_note(note)?;
    let base = plan.bib.parent()?;
    let text = super::bib::read(&plan.bib);
    if text.is_err() && !super::store::first_warning(note) {
        return None;
    }
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for (name, expected) in plan.files {
        let now = inside(base, &name).and_then(|path| fingerprint(&path));
        if now == Some(expected) {
            present.push(super::visible(&name));
        } else {
            missing.push(super::visible(&name));
        }
    }
    let revision = text.as_ref().map(|text| Fingerprint::of_bytes(text.as_bytes()));
    let id = match revision {
        Ok(now) if now == plan.after => "attachments-written",
        Ok(now) if now == plan.before => "attachments-unwritten",
        _ => "attachments-interrupted",
    };
    let mut message = crate::catalogue::text_in(language, id, None, &[("library", &super::place(&plan.bib))])?;
    for (id, names) in [("attachments-present", present), ("attachments-missing", missing)] {
        if !names.is_empty() {
            message.push(' ');
            message.push_str(&crate::catalogue::text_in(
                language,
                id,
                None,
                &[("files", &names.join(", "))],
            )?);
        }
    }
    if text.is_ok() {
        let _ = std::fs::remove_file(note);
    }
    Some(message)
}

/// Put each new PDF at its path from the library's folder, never over a file,
/// then `write` the `.bib` that names them. When that fails, the PDFs in place
/// stay and the error says where, beside why: another save may name them by now.
pub(super) fn save<T>(
    bib: &Path,
    staged: impl IntoIterator<Item = (String, tempfile::NamedTempFile)>,
    write: impl FnOnce() -> Result<T, WriteError>,
) -> Result<T, WriteError> {
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let mut placed = Vec::new();
    let all = staged.into_iter().try_for_each(|(to, file)| {
        place(&base, &to, file)?;
        placed.push(to);
        Ok(())
    });
    all.and_then(|()| write()).map_err(|error| {
        if placed.is_empty() {
            error
        } else {
            error.staying(&placed)
        }
    })
}

fn place(base: &Path, relative: &str, file: tempfile::NamedTempFile) -> Result<(), WriteError> {
    let to = joined(base, relative).ok_or(WriteProblem::Invalid)?;
    let parent = to.parent().ok_or(WriteProblem::Invalid)?;
    std::fs::create_dir_all(parent).map_err(|_| WriteProblem::NotWritten)?;
    if std::fs::canonicalize(parent).ok().as_deref() != Some(parent) {
        return Err(WriteProblem::Changed.into());
    }
    file.persist_noclobber(&to).map_err(|_| WriteProblem::Changed)?;
    ibis_os::atomic_file::sync_directory(&to);
    Ok(())
}

/// The PDFs `after` attaches that `before` did not and that are there, from the
/// folder of `bib`: what an undo leaves.
pub(super) fn left(bib: &Path, before: &str, after: &str) -> Vec<String> {
    let (Ok(old), Ok(new)) = (BibFile::for_adding(before), BibFile::for_adding(after)) else {
        return Vec::new();
    };
    let named = |file| -> BTreeSet<String> {
        let values = tools::field_values(file, "file").into_iter();
        values
            .flat_map(|(_, value)| file_tokens(value))
            .filter_map(|token| token.relative)
            .collect()
    };
    let old = named(&old);
    named(&new)
        .into_iter()
        .filter(|file| !old.contains(file) && file.to_lowercase().ends_with(".pdf") && beside(bib, file))
        .collect()
}

/// Whether the file at `relative` from the folder of `bib` is there.
pub(super) fn beside(bib: &Path, relative: &str) -> bool {
    folder(bib).and_then(|base| inside(&base, relative)).is_some()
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

pub(super) fn fingerprint(path: &Path) -> Option<Fingerprint> {
    content(&std::fs::File::open(path).ok()?).ok()
}

/// What `file` holds, from where it stands.
pub(super) fn content(mut file: &std::fs::File) -> std::io::Result<Fingerprint> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            read => digest.update(&buffer[..read]),
        }
    }
    Ok(named_bytes(digest.finalize()))
}

fn named_bytes(digest: impl AsRef<[u8]>) -> Fingerprint {
    let hex: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    Fingerprint::of_bytes(hex.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::Proposals;
    use ibis_core::contract::Language;
    use std::fs;

    #[cfg(unix)]
    #[test]
    fn a_pdf_named_by_a_link_is_already_taken() {
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("atlas.bib");
        let folder = dir.path().join("PDFs");
        fs::create_dir(&folder).unwrap();
        let fields = serde_json::json!({"type":"book","title":"Invented Reef"});
        let fields = fields.as_object().unwrap();
        let name = crate::service::fields_file_name(fields, Path::new("new.pdf"));
        fs::write(folder.join(&name), b"%PDF reef").unwrap();
        std::os::unix::fs::symlink(folder.join(&name), dir.path().join("old.pdf")).unwrap();
        let text = "@book{a,file={old.pdf}}";
        let file = BibFile::read(text).unwrap();
        let mut copies = Copies::new(&bib, text, &file).unwrap();
        copies
            .add(
                "b",
                fields,
                super::super::Pdf {
                    title: "Reef".into(),
                    bytes: b"%PDF reef".to_vec(),
                },
            )
            .unwrap();
        assert_ne!(copies.first().unwrap(), format!("PDFs/{name}"));
    }

    #[test]
    fn a_free_pdf_hides_no_file_that_opens_now() {
        let bibdesk = "bdsk-file-1={YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoWWZpcnN0LnBkZggLGAAAAAAAAAEBAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAi}";
        let dir = tempfile::tempdir().unwrap();
        for (child, expected) in [
            ("title={Wicks}", vec!["part", "whole"]),
            // A field in the parent would win over the child's BibDesk file.
            (bibdesk, vec![]),
            ("file={own.pdf}", vec!["whole"]),
        ] {
            let text = format!(
                "@book{{whole,title={{Lamps}},doi={{10.1234/whole}}}}\n@xdata{{between,crossref={{whole}}}}\n\
                 @inbook{{part,doi={{10.1234/part}},xdata={{between}},{child}}}"
            );
            fs::write(dir.path().join("own.pdf"), b"%PDF").unwrap();
            let found = wanted(&dir.path().join("atlas.bib"), &text);
            assert_eq!(
                found.iter().map(|(key, _)| key).collect::<Vec<_>>(),
                expected,
                "{child}"
            );
        }
    }

    #[test]
    fn equal_pdfs_belong_to_separate_references() {
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("atlas.bib");
        let fields = serde_json::json!({"type":"book","title":"Invented Reef"});
        let fields = fields.as_object().unwrap();
        let pdf = || super::super::Pdf {
            title: "Reef".into(),
            bytes: b"%PDF reef".to_vec(),
        };
        let name = crate::service::fields_file_name(fields, Path::new("new.pdf"));
        let numbered = name.replace(".pdf", " 2.pdf");
        let folder = dir.path().join("PDFs");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(&numbered), pdf().bytes).unwrap();
        let text = format!("@book{{old,file={{PDFs/{numbered}}}}}\n@book{{a,title={{A}}}}\n@book{{b,title={{B}}}}");
        let file = BibFile::read(&text).unwrap();
        let mut copies = Copies::new(&bib, &text, &file).unwrap();
        for key in ["a", "a", "b"] {
            copies.add(key, fields, pdf()).unwrap();
        }
        let after = copies.attached(text).unwrap();
        assert_eq!(after.matches(&numbered).count(), 1, "{after}");
        assert_eq!(after.matches(&name).count(), 1, "{after}");
        assert!(after.contains(&name.replace(".pdf", " 3.pdf")), "{after}");
        assert_eq!(after.matches(".pdf").count(), 3, "{after}");
    }

    #[test]
    fn an_interrupted_batch_reports_the_copies_and_never_removes_them() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let bib = base.join("islands.bib");
        let store = Proposals::beside(&base.join("settings.json"));
        let restart = || store.interrupted(Language::English);
        let after = "@book{a,file={reef.pdf}}\n@book{b,file={bay.pdf}}\n";
        let plan = Attachments {
            bib: bib.clone(),
            before: Fingerprint::of_bytes(b""),
            after: Fingerprint::of_bytes(after.as_bytes()),
            files: ["reef.pdf", "bay.pdf"]
                .map(|name| (name.into(), named_bytes(Sha256::digest(name))))
                .into(),
        };
        let begin = || {
            let _lock = store.lock().unwrap();
            store.note(ATTACHMENTS, &plan).unwrap();
        };
        fs::write(&bib, "").unwrap();
        begin();
        place(
            &base,
            "reef.pdf",
            super::super::batch::staged(&base, b"reef.pdf").unwrap(),
        )
        .unwrap();
        // Someone else needs the first one now, and took the second name.
        let edit = "@book{other,file={reef.pdf}}";
        fs::write(&bib, edit).unwrap();
        fs::write(base.join("bay.pdf"), "another").unwrap();
        let notice = restart().unwrap();
        assert!(
            notice.contains("islands.bib")
                && notice.contains("matching copies of reef.pdf")
                && notice.contains("right files for bay.pdf"),
            "{notice}"
        );
        assert!(restart().is_none());
        assert_eq!(fs::read_to_string(&bib).unwrap(), edit);
        assert_eq!(fs::read(base.join("reef.pdf")).unwrap(), b"reef.pdf");
        assert_eq!(fs::read(base.join("bay.pdf")).unwrap(), b"another");

        // Both placed, then stopped before the library was replaced.
        fs::write(base.join("bay.pdf"), "bay.pdf").unwrap();
        fs::write(&bib, "").unwrap();
        begin();
        let notice = restart().unwrap();
        assert!(
            notice.contains("weren’t added") && notice.contains("bay.pdf, reef.pdf"),
            "{notice}"
        );
        fs::write(&bib, after).unwrap();
        begin();
        assert!(restart().unwrap().contains("islands.bib"));
        assert!(restart().is_none());
        // Stopped after replacement. Wait for the drive before deciding.
        begin();
        fs::remove_file(&bib).unwrap();
        assert!(restart().is_some());
        assert_eq!(store.notes(ATTACHMENTS).len(), 1);
        assert!(restart().is_none());
        fs::write(&bib, after).unwrap();
        assert!(restart().unwrap().contains("islands.bib"));
        assert!(store.notes(ATTACHMENTS).is_empty());
    }
}

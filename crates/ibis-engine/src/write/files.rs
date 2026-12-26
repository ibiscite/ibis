//! Files a `.bib` library attaches, renamed after their references in the
//! same change that rewrites the `file` field, and named back by its undo.
//!
//! Only a plain file inside the library's folder, written as a path from
//! that folder and attached to one entry, is renamed; it keeps its folder.
//! Files Zotero keeps are never named here: Zotero's own libraries are not
//! `.bib` files Ibis writes.

use super::store::new_id;
use super::{Proposals, WriteError, WriteProblem};
use crate::Cancellation;
use ibis_core::contract::{Fingerprint, LibraryObject, Record};
use ibis_os::atomic_file::{AtomicFile, rename_free, sync_directory};
use ibis_sources::attachments::{file_tokens, relocated};
use ibis_sources::bibtex_edit::BibFile;
use ibis_sources::bibtex_tools as tools;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Names tried for one file: `Name.pdf`, then `Name 2.pdf` up to this.
const MAX_SUFFIX: usize = 99;

/// One attached file renamed, as paths from the library's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RenamedFile {
    pub key: String,
    pub from: String,
    pub to: String,
}

/// `text` with each attached file that can be renamed named after its
/// reference (`Lee 2026 - An Invented Atlas.pdf`), and the renames it needs.
pub(super) fn plan(bib: &Path, text: &str) -> (String, Vec<RenamedFile>) {
    let unchanged = || (text.to_owned(), Vec::new());
    let Some(base) = folder(bib) else { return unchanged() };
    let Ok(file) = BibFile::read(text) else {
        return unchanged();
    };
    let records = records(bib, text);
    let values = once_each(tools::field_values(&file, "file"));
    // By the file itself: another reference can name it by its full path.
    let Some(named) = tools::attached_paths(&file) else {
        return unchanged();
    };
    let mut uses: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for found in named.iter().filter_map(|path| found(&base, path)) {
        *uses.entry(found).or_default() += 1;
    }
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let mut changes: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for (key, value) in &values {
        let Some(record) = records.get(*key) else { continue };
        for token in file_tokens(value) {
            let Some(relative) = token.relative else { continue };
            let Some(from) = inside(&base, &relative) else { continue };
            if uses.get(&from) != Some(&1) || value.matches(token.written.as_str()).count() != 1 {
                continue;
            }
            let name = crate::service::reference_file_name(record, &from);
            let (folder, current) = split(&relative);
            let Some(directory) = from.parent() else { continue };
            let Some(name) = free_name(directory, folder, Some(current), "", &name, &mut claimed) else {
                continue;
            };
            let Some(written) = relocated(&token.written, &relative, &format!("{folder}{name}")) else {
                continue;
            };
            changes.entry(key).or_default().push((token.written, written));
        }
    }
    let after = tools::map_entry_fields(&file, &["file"], |key, _, value| {
        let mut value = value.to_owned();
        for (old, new) in changes.get(key)? {
            value = value.replacen(old.as_str(), new, 1);
        }
        Some(value)
    });
    let renamed = differences(text, &after);
    (after, renamed)
}

/// The renames that take each attached file `before` names to where `after`
/// names it, for entries both have once with as many attachments.
fn differences(before: &str, after: &str) -> Vec<RenamedFile> {
    let (Ok(old), Ok(new)) = (BibFile::read(before), BibFile::read(after)) else {
        return Vec::new();
    };
    let new = once_each(tools::field_values(&new, "file"));
    let mut renamed = Vec::new();
    for (key, value) in once_each(tools::field_values(&old, "file")) {
        let Some(changed) = new.get(key) else { continue };
        let (old, new) = (file_tokens(value), file_tokens(changed));
        if old.len() != new.len() {
            continue;
        }
        for (old, new) in old.into_iter().zip(new) {
            if let (Some(from), Some(to)) = (old.relative, new.relative)
                && from != to
            {
                renamed.push(RenamedFile {
                    key: key.to_owned(),
                    from,
                    to,
                });
            }
        }
    }
    renamed
}

/// A change that renames files, noted from before its first rename until the
/// library names them so. One that a crash cut short is put right from this.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Unfinished {
    /// Where the library really is, whatever a link leads to later.
    bib: PathBuf,
    files: Vec<(RenamedFile, Traits)>,
}

/// What a rename leaves as it is, to know a file by.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Traits {
    length: u64,
    modified_ns: u64,
    /// None for a file a sync service has not downloaded.
    content: Option<Fingerprint>,
}

impl Traits {
    fn of(path: &Path) -> std::io::Result<Self> {
        let metadata = std::fs::symlink_metadata(path)?;
        let modified = metadata.modified()?.duration_since(std::time::UNIX_EPOCH);
        Ok(Self {
            length: metadata.len(),
            modified_ns: modified.map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)),
            content: None,
        })
    }

    /// With its content, without making a sync service download it.
    fn read(path: &Path) -> std::io::Result<Self> {
        let traits = Self::of(path)?;
        let here = !crate::settings::backup::placeholder(&std::fs::symlink_metadata(path)?);
        Ok(Self {
            content: here.then(|| super::saved::fingerprint(path)).flatten(),
            ..traits
        })
    }

    fn untouched(&self, path: &Path) -> bool {
        Self::of(path).is_ok_and(|now| (now.length, now.modified_ns) == (self.length, self.modified_ns))
    }

    /// Whether the file at `path` is the one noted. What it holds says so; its
    /// time only where that was never read, as a sync service can change it.
    fn is(&self, path: &Path) -> bool {
        let Ok(now) = Self::read(path) else { return false };
        match (&self.content, &now.content) {
            (Some(noted), Some(now)) => noted == now,
            _ => self.untouched(path),
        }
    }
}

/// `renamed` in the folder of `bib`, with what tells each file from another.
/// It reads them, which can take a while.
pub(super) fn noted(
    bib: &Path,
    renamed: Vec<RenamedFile>,
    cancel: &Cancellation,
) -> Result<Vec<(RenamedFile, Traits)>, WriteError> {
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let note = |file: RenamedFile| {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        let from = inside(&base, &file.from).ok_or(WriteProblem::Changed)?;
        Ok((file, Traits::read(&from).map_err(|_| WriteProblem::Changed)?))
    };
    renamed.into_iter().map(note).collect()
}

/// The renames of a done change the other way round, from the note `rename_and`
/// kept beside its `backup`. Refused when one of them is another file by now.
pub(super) fn reversed(
    bib: &Path,
    backup: &Path,
    cancel: &Cancellation,
) -> Result<Vec<(RenamedFile, Traits)>, WriteError> {
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let change: Unfinished = std::fs::read(kept(backup))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(WriteProblem::Changed)?;
    let back = (change.files.iter()).map(|(file, _)| RenamedFile {
        key: file.key.clone(),
        from: file.to.clone(),
        to: file.from.clone(),
    });
    let mut other = Vec::new();
    for (file, traits) in &change.files {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        if !inside(&base, &file.to).is_some_and(|path| traits.is(&path)) {
            other.push(split(&file.to).1);
        }
    }
    if !other.is_empty() {
        return Err(WriteError::naming(WriteProblem::FilesReplaced, other.into_iter()));
    }
    let traits = change.files.iter().map(|(file, traits)| {
        let now = inside(&base, &file.to).and_then(|path| Traits::of(&path).ok());
        Some(Traits {
            content: traits.content.clone(),
            ..now?
        })
    });
    let traits: Option<Vec<_>> = traits.collect();
    Ok(back.zip(traits.ok_or(WriteProblem::Changed)?).collect())
}

/// Where the note of a done change's renames stays, as long as its `backup`.
pub(super) fn kept(backup: &Path) -> PathBuf {
    let mut name = backup.as_os_str().to_owned();
    name.push(".renames");
    name.into()
}

/// How a note's file name starts, beside the proposals.
const UNFINISHED: &str = "renames-";

/// Make `renamed` in the folder of `bib` and then `write` the library, all or
/// nothing: a file that moved or a name now taken refuses the lot. `backup`
/// finds the written change's backup, beside which its undo looks for the
/// files. The caller holds the store's writer lock.
pub(super) fn rename_and<T>(
    store: &Proposals,
    bib: &Path,
    renamed: Vec<(RenamedFile, Traits)>,
    write: impl FnOnce() -> Result<T, WriteError>,
    backup: impl FnOnce(&T) -> Option<PathBuf>,
) -> Result<T, WriteError> {
    if renamed.is_empty() {
        return write();
    }
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let mut change = Unfinished {
        bib: base.join(bib.file_name().ok_or(WriteProblem::Invalid)?),
        files: renamed,
    };
    let bytes = serde_json::to_vec(&change).map_err(|_| WriteProblem::NotSaved)?;
    let note = store.dir().join(format!("{UNFINISHED}{}.json", new_id(&bytes, 0)));
    AtomicFile::new(&note, &bytes)
        .and_then(AtomicFile::create)
        .map_err(|_| WriteProblem::NotSaved)?;
    let mut done = 0;
    let moved = change.files.iter().try_for_each(|(file, traits)| {
        let (from, to) = inside(&base, &file.from)
            .zip(target(&base, &file.to))
            .filter(|(from, _)| traits.untouched(from))
            .ok_or(WriteProblem::Changed)?;
        rename_free(&from, &to).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => WriteProblem::Changed,
            std::io::ErrorKind::Unsupported => WriteProblem::NoSafeRename,
            _ => WriteProblem::NotWritten,
        })?;
        done += 1;
        Ok(())
    });
    let written = moved.map_err(|problem: WriteProblem| problem.into()).and_then(|()| {
        for (file, _) in &change.files {
            joined(&base, &file.to).iter().for_each(|to| sync_directory(to));
        }
        write()
    });
    if written.is_err() {
        change.files.truncate(done);
        let left = change.settle();
        if !left.is_empty() {
            if left.iter().all(|left| left.taken) {
                let _ = std::fs::remove_file(&note);
            }
            return Err(WriteError::naming(
                WriteProblem::NotPutBack,
                left.iter().map(|left| split(left.name).1),
            ));
        }
    }
    let backup = written.as_ref().ok().and_then(backup);
    if !backup.is_some_and(|backup| std::fs::rename(&note, kept(&backup)).is_ok()) {
        let _ = std::fs::remove_file(&note);
    }
    written
}

/// Put right every change a crash cut short.
pub(super) fn settle_all(store: &Proposals) {
    let notes = || {
        let entries = std::fs::read_dir(store.dir()).into_iter().flatten().flatten();
        entries.filter(|entry| {
            let name = entry.file_name();
            name.to_str()
                .is_some_and(|name| name.starts_with(UNFINISHED) && name.ends_with(".json"))
        })
    };
    // A change under way holds the lock, and its note is gone when it lets go.
    if notes().next().is_some()
        && let Ok(_lock) = store.lock()
    {
        notes().for_each(|note| settle(&note.path()));
    }
}

/// Put right the change `note` tells of. It stays while that can't be done,
/// and stops no other change. A file whose place someone filled stays put.
fn settle(note: &Path) {
    let Ok(bytes) = std::fs::read(note) else { return };
    let change = serde_json::from_slice::<Unfinished>(&bytes);
    if change.is_ok_and(|change| change.settle().iter().any(|left| !left.taken)) {
        ibis_os::sync::log(format_args!("Ibis could not finish renaming attached files yet"));
    } else {
        let _ = std::fs::remove_file(note);
    }
}

/// A file without the name the library has for it.
struct Left<'a> {
    name: &'a str,
    /// Another file has that name.
    taken: bool,
}

impl Unfinished {
    /// Give each file the name the library has for it: its old one, or the
    /// new one if the library names only that. Never in place of another file, nor a
    /// file that is not the one noted. One the library no longer names is
    /// left alone, and a name another reference uses by now stays: then the
    /// file is copied.
    fn settle(&self) -> Vec<Left<'_>> {
        let named: Option<BTreeSet<(String, String)>> = super::bib::read(&self.bib).ok().and_then(|text| {
            let file = BibFile::read(&text).ok()?;
            let values = tools::field_values(&file, "file");
            let names = values.into_iter().flat_map(|(key, value)| {
                let names = file_tokens(value).into_iter().filter_map(|token| token.relative);
                names.map(|name| (key.to_owned(), name))
            });
            Some(names.collect())
        });
        let base = self.bib.parent().unwrap_or(&self.bib);
        let files = self.files.iter().rev();
        files
            .filter_map(|(file, traits)| {
                let Some(named) = &named else {
                    let name = file.to.as_str();
                    return Some(Left { name, taken: false });
                };
                // By this reference, or any where its key changed meanwhile.
                let own = [&file.from, &file.to].map(|name| named.contains(&(file.key.clone(), name.clone())));
                let any = [&file.from, &file.to].map(|name| named.iter().any(|(_, other)| other == name));
                let (right, name) = match if own[0] == own[1] { any } else { own } {
                    [true, false] => (&file.from, file.to.as_str()),
                    [false, true] => (&file.to, file.from.as_str()),
                    _ => return None,
                };
                let left = |taken| Some(Left { name, taken });
                let ours = inside(base, name).filter(|path| traits.is(path));
                let give = |ours: &Path, right: &Path| {
                    if any == [true, true] {
                        copy_free(ours, right)
                    } else {
                        rename_free(ours, right)
                    }
                };
                match (ours, target(base, right)) {
                    (Some(ours), Some(right)) => match give(&ours, &right) {
                        Ok(()) => {
                            sync_directory(&right);
                            None
                        }
                        Err(error) => left(error.kind() == std::io::ErrorKind::AlreadyExists),
                    },
                    (ours, _) if inside(base, right).is_some() => ours.and_then(|_| left(true)),
                    _ => left(false),
                }
            })
            .collect()
    }
}

/// A second file like `from` at `to`, unless something is there.
fn copy_free(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut copy = AtomicFile::shared(to)?;
    std::io::copy(&mut std::fs::File::open(from)?, copy.file_mut())?;
    copy.create()
}

/// The undo token of a change that also renamed files: an undo of a text
/// change alone never renames a file.
pub(super) fn token(text_token: &Fingerprint) -> Fingerprint {
    Fingerprint::of_bytes(&[text_token.as_str().as_bytes(), b"\0renamed files"].concat())
}

pub(super) fn folder(bib: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(bib.parent()?).ok()
}

/// Each key's value, for keys one entry has.
pub(super) fn once_each<'f>(values: Vec<(&'f str, &'f str)>) -> BTreeMap<&'f str, &'f str> {
    let mut seen: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for (key, value) in values {
        seen.entry(key).and_modify(|each| *each = None).or_insert(Some(value));
    }
    seen.into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
}

pub(super) fn records(bib: &Path, text: &str) -> BTreeMap<String, Record> {
    ibis_sources::load_text(ibis_sources::library_id(bib), "library.bib", text)
        .map(|loaded| {
            loaded
                .snapshot
                .objects()
                .iter()
                .filter_map(|object| match &object.object {
                    LibraryObject::Record(record) => {
                        Some((record.citation_key().ok().flatten()?.to_owned(), record.clone()))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A plain file at `relative` under `base`, never through a link.
pub(super) fn inside(base: &Path, relative: &str) -> Option<PathBuf> {
    let full = joined(base, relative)?;
    let metadata = std::fs::symlink_metadata(&full).ok()?;
    (metadata.is_file() && std::fs::canonicalize(&full).ok()? == full).then_some(full)
}

/// The file `path` leads to, itself in full or from `base`.
fn found(base: &Path, path: &str) -> Option<PathBuf> {
    let mut full = base.to_path_buf();
    for part in Path::new(path).components() {
        match part {
            Component::CurDir => {}
            // `base` is a Windows path that takes no `..`. Elsewhere the
            // system follows a link before it.
            Component::ParentDir if cfg!(windows) => drop(full.pop()),
            part => full.push(part),
        }
    }
    std::fs::canonicalize(full).ok()
}

/// Where a file at `relative` under `base` may go: nothing there yet.
fn target(base: &Path, relative: &str) -> Option<PathBuf> {
    let full = joined(base, relative)?;
    let parent = full.parent()?.to_path_buf();
    (std::fs::canonicalize(&parent).ok()? == parent
        && std::fs::symlink_metadata(&full).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound))
    .then_some(full)
}

/// `base` with each part of `relative`, which climbs nowhere; part by part
/// so a Windows path from `canonicalize` takes `/` written in the file.
pub(super) fn joined(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut full = base.to_path_buf();
    for part in Path::new(relative).components() {
        let Component::Normal(part) = part else { return None };
        full.push(part);
    }
    (full != base).then_some(full)
}

/// `relative` as its folder, with the separator, and its file name.
pub(super) fn split(relative: &str) -> (&str, &str) {
    let at = relative.rfind(['/', '\\']).map_or(0, |at| at + 1);
    relative.split_at(at)
}

/// `name`, or `name 2` and on, where no file is, no other file goes and which
/// `names`, in lowercase, doesn't have;
/// none when the file is already so named or the name would need escaping.
pub(super) fn free_name(
    directory: &Path,
    folder: &str,
    current: Option<&str>,
    names: &str,
    name: &str,
    claimed: &mut BTreeSet<String>,
) -> Option<String> {
    if name.contains(['{', '}', '\\', ';', ':']) {
        return None;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    for n in 1..=MAX_SUFFIX {
        let candidate = if n == 1 {
            name.to_owned()
        } else {
            format!("{stem} {n}{extension}")
        };
        if current.is_some_and(|current| candidate.to_lowercase() == current.to_lowercase()) {
            return None;
        }
        let path = format!("{folder}{candidate}").to_lowercase();
        if claimed.contains(&path)
            || names.contains(&candidate.to_lowercase())
            || std::fs::symlink_metadata(directory.join(&candidate)).is_ok()
        {
            continue;
        }
        claimed.insert(path);
        return Some(candidate);
    }
    None
}

//! Files a `.bib` library attaches, renamed after their references in the
//! same change that rewrites the `file` field, and named back by its undo.
//!
//! Only a plain file inside the library's folder, written as a path from
//! that folder and attached to one entry, is renamed; it keeps its folder.
//! Files Zotero keeps are never named here: Zotero's own libraries are not
//! `.bib` files Ibis writes.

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
    let names = super::saved::names(text);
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
            let Some(name) = free_name(directory, folder, Some(current), &names, &name, &mut claimed) else {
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
    fn of(metadata: &std::fs::Metadata) -> std::io::Result<Self> {
        let modified = metadata.modified()?.duration_since(std::time::UNIX_EPOCH);
        Ok(Self {
            length: metadata.len(),
            modified_ns: modified.map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)),
            content: None,
        })
    }

    /// With its content, without making a sync service download it: all from
    /// one file, even when another takes its name meanwhile.
    fn read(path: &Path) -> std::io::Result<Self> {
        let metadata = std::fs::symlink_metadata(path)?;
        if crate::settings::backup::placeholder(&metadata) {
            return Self::of(&metadata);
        }
        let file = std::fs::File::open(path)?;
        let traits = Self::of(&file.metadata()?)?;
        let content = Some(super::saved::content(&file)?);
        Ok(Self { content, ..traits })
    }

    fn agrees(&self, now: &Self) -> bool {
        (now.length, now.modified_ns) == (self.length, self.modified_ns)
    }

    fn untouched(&self, path: &Path) -> bool {
        let now = std::fs::symlink_metadata(path).and_then(|metadata| Self::of(&metadata));
        now.is_ok_and(|now| self.agrees(&now))
    }

    /// The file at `path` as it is now, if it is the one noted. What it holds
    /// says so; its time only where that was never read, as a sync service can
    /// change it. One that can't be read now is not known to be it.
    fn again(&self, path: &Path) -> Option<Self> {
        let now = Self::read(path).ok()?;
        let same = match (&self.content, &now.content) {
            (Some(noted), Some(now)) => noted == now,
            _ => self.agrees(&now),
        };
        same.then(|| Self {
            content: self.content.clone(),
            ..now
        })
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
    let (mut back, mut other) = (Vec::new(), Vec::new());
    for (file, traits) in &change.files {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        match inside(&base, &file.to).and_then(|path| traits.again(&path)) {
            Some(now) => {
                let file = RenamedFile {
                    key: file.key.clone(),
                    from: file.to.clone(),
                    to: file.from.clone(),
                };
                back.push((file, now));
            }
            None => other.push(split(&file.to).1),
        }
    }
    if !other.is_empty() {
        return Err(WriteError::naming(WriteProblem::FilesReplaced, other.into_iter()));
    }
    Ok(back)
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
    let note = store.note(UNFINISHED, &change)?;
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
    if !store.notes(UNFINISHED).is_empty()
        && let Ok(_lock) = store.lock()
    {
        for note in store.notes(UNFINISHED) {
            settle(&note, None);
        }
    }
}

impl Proposals {
    pub(crate) fn interrupted(&self, language: ibis_core::contract::Language) -> Option<String> {
        if self.notes(UNFINISHED).is_empty() && self.notes(super::saved::ATTACHMENTS).is_empty() {
            return None;
        }
        let _lock = self.lock().ok()?;
        let mut messages = Vec::new();
        for note in self.notes(UNFINISHED) {
            messages.extend(settle(&note, Some(language)));
        }
        for note in self.notes(super::saved::ATTACHMENTS) {
            messages.extend(super::saved::settle(&note, language));
        }
        (!messages.is_empty()).then(|| messages.join("\n"))
    }
}

fn settle(note: &Path, language: Option<ibis_core::contract::Language>) -> Option<String> {
    let bytes = std::fs::read(note).ok()?;
    let change: Unfinished = serde_json::from_slice(&bytes).ok()?;
    let left = change.settle();
    if left.is_empty() {
        let _ = std::fs::remove_file(note);
        return None;
    }
    let language = language?;
    let names = left
        .iter()
        .flat_map(|file| [Some(file.name), file.conflict])
        .flatten()
        .map(super::visible)
        .collect::<Vec<_>>();
    let message = crate::catalogue::text_in(
        language,
        "rename-interrupted",
        None,
        &[("library", &super::place(&change.bib)), ("files", &names.join(", "))],
    )?;
    if left.iter().all(|file| file.taken) {
        let _ = std::fs::remove_file(note);
    }
    Some(message)
}

/// A file without the name the library has for it.
struct Left<'a> {
    name: &'a str,
    /// The library still needs both names.
    conflict: Option<&'a str>,
    /// Waiting for the drive will not free the name.
    taken: bool,
}

impl Unfinished {
    /// Give each file the name the library has for it: its old one, or the
    /// new one if the library names only that. Never in place of another file, nor a
    /// file that is not the one noted. One the library no longer names is
    /// left alone, and a name another reference uses by now stays: then the
    /// file is copied.
    fn settle(&self) -> Vec<Left<'_>> {
        self.settle_with(rename_free)
    }

    fn settle_with(&self, rename: impl Fn(&Path, &Path) -> std::io::Result<()>) -> Vec<Left<'_>> {
        let base = self.bib.parent().unwrap_or(&self.bib);
        let named = super::bib::read(&self.bib).ok().and_then(|text| {
            let file = BibFile::read(&text).ok()?;
            let paths = tools::attached_paths(&file)?;
            let all: BTreeSet<_> = paths.iter().filter_map(|path| found(base, path)).collect();
            let relative: BTreeSet<_> = tools::field_values(&file, "file")
                .into_iter()
                .flat_map(|(key, value)| {
                    file_tokens(value)
                        .into_iter()
                        .filter_map(move |token| Some((key.to_owned(), token.relative?)))
                })
                .collect();
            Some((all, relative))
        });
        self.files
            .iter()
            .rev()
            .filter_map(|(file, traits)| {
                let name = file.to.as_str();
                let Some((all, relative)) = &named else {
                    return Some(Left {
                        name,
                        conflict: None,
                        taken: false,
                    });
                };
                let names = [&file.from, &file.to];
                let any = names.map(|name| joined(base, name).is_some_and(|path| all.contains(&path)));
                let (right, name) = match any {
                    [true, false] => (&file.from, file.to.as_str()),
                    [false, true] => (&file.to, file.from.as_str()),
                    [false, false] => return None,
                    [true, true] => {
                        let conflict = || {
                            Some(Left {
                                name,
                                conflict: Some(&file.from),
                                taken: true,
                            })
                        };
                        // Only restore a copy for the original entry when both
                        // references still use the two literal relative names.
                        if !names.iter().all(|name| relative.iter().any(|(_, path)| path == *name)) {
                            return conflict();
                        }
                        match names.map(|name| relative.contains(&(file.key.clone(), name.clone()))) {
                            [true, false] => (&file.from, file.to.as_str()),
                            [false, true] => (&file.to, file.from.as_str()),
                            _ => return conflict(),
                        }
                    }
                };
                let left = |taken| {
                    Some(Left {
                        name,
                        conflict: None,
                        taken,
                    })
                };
                let ours = inside(base, name).filter(|path| traits.again(path).is_some());
                let give = |ours: &Path, right: &Path| {
                    if any == [true, true] {
                        copy_free(ours, right)
                    } else {
                        rename(ours, right)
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
    let path = crate::settings::resolve_path(path, std::env::home_dir().as_deref());
    let mut full = if path.is_absolute() {
        PathBuf::new()
    } else {
        base.to_owned()
    };
    for part in path.components() {
        match part {
            Component::CurDir => {}
            // `base` is a Windows path that takes no `..`. Elsewhere the
            // system follows a link before it.
            Component::ParentDir if cfg!(windows) => drop(full.pop()),
            part => full.push(part),
        }
    }
    // A stopped rename can leave either last component missing.
    match std::fs::canonicalize(&full) {
        Ok(path) => Some(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some(std::fs::canonicalize(full.parent()?).ok()?.join(full.file_name()?))
        }
        Err(_) => None,
    }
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

pub(super) fn candidates(name: &str) -> impl Iterator<Item = String> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (1..=MAX_SUFFIX).map(move |n| {
        if n == 1 {
            name.to_owned()
        } else {
            format!("{stem} {n}{extension}")
        }
    })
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
    for candidate in candidates(name) {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const LEE: &str = "@article{lee2026,\n  title = {An Invented Atlas},\n  author = {Lee, Ana},\n  year = 2026,\n  file = {scan.pdf},\n}\n";

    #[test]
    fn a_name_the_library_gives_a_missing_file_is_taken() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("scan.pdf"), "atlas").unwrap();
        // Another of Lee's papers, whose PDF has not synced yet.
        let root = if cfg!(windows) { "C:/" } else { "" };
        let link = format!("file:///{root}elsewhere/Lee%202026%20-%20An%20Invented%20Atlas.pdf");
        for named in ["Lee 2026 - An Invented Atlas.pdf", &link] {
            let text = format!("{LEE}\n@misc{{lee, title = {{Notes}}, file = {{{named}}}}}\n");
            let (after, renamed) = plan(&folder.path().join("refs.bib"), &text);
            assert_eq!(renamed[0].to, "Lee 2026 - An Invented Atlas 2.pdf", "{named}");
            assert!(after.contains(named));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_rename_respects_every_path_to_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let folder = base.join("papers");
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&folder, base.join("alias")).unwrap();
        let new = folder.join("New Name.pdf");
        let old = folder.join("old.pdf");
        let renamed = RenamedFile {
            key: "lee".into(),
            from: "papers/old.pdf".into(),
            to: "papers/New Name.pdf".into(),
        };
        let bib = base.join("refs.bib");
        let home = std::env::home_dir().unwrap();
        let up = "../".repeat(home.components().count() - 1);
        for path in [
            new.display().to_string(),
            format!("file://{}", new.display()).replace(' ', "%20"),
            base.join("alias/New Name.pdf").display().to_string(),
            format!("~/{up}{}", new.strip_prefix("/").unwrap().display()),
        ] {
            std::fs::write(&new, "atlas").unwrap();
            let change = Unfinished {
                bib: bib.clone(),
                files: vec![(renamed.clone(), Traits::read(&new).unwrap())],
            };
            let text = format!("@book{{lee,file={{papers/old.pdf}}}}\n@book{{vale,file={{{path}}}}}\n");
            std::fs::write(&bib, &text).unwrap();
            let store = Proposals::beside(&base.join("settings.json"));
            let lock = store.lock().unwrap();
            store.note(UNFINISHED, &change).unwrap();
            drop(lock);
            let message = store.interrupted(ibis_core::contract::Language::English).unwrap();
            assert!(new.exists() && !old.exists(), "{path}");
            assert!(
                message.contains("New Name.pdf") && message.contains("old.pdf"),
                "{message}"
            );
            assert_eq!(std::fs::read_to_string(&bib).unwrap(), text);
            assert!(store.interrupted(ibis_core::contract::Language::English).is_none());
            // Only the missing name is wanted, through the linked folder.
            std::fs::write(&bib, "@book{other,file={alias/old.pdf}}").unwrap();
            let refused = change.settle_with(|_, _| Err(std::io::ErrorKind::Unsupported.into()));
            assert_eq!(refused.len(), 1);
            assert!(!refused[0].taken && new.exists() && !old.exists());
            assert!(change.settle().is_empty());
            assert!(old.exists() && !new.exists());
            std::fs::remove_file(&old).unwrap();
        }
    }

    /// A file by each of its traits; `day` tells it from another at its name.
    #[cfg(unix)]
    fn dated(path: &Path, text: &str, day: u64) {
        std::fs::write(path, text).unwrap();
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 86_400);
        std::fs::File::options()
            .append(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_file_an_undo_checked_is_the_one_it_moves() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let folder = tempfile::tempdir().unwrap();
        let [name, next, backup] = ["new.pdf", "next", "backup"].map(|name| folder.path().join(name));
        dated(&name, "ours", 1);
        let ours = Traits::read(&name).unwrap();
        let file = RenamedFile {
            key: "lee2026".into(),
            from: "old.pdf".into(),
            to: "new.pdf".into(),
        };
        let bib = folder.path().join("refs.bib");
        let change = Unfinished {
            bib: bib.clone(),
            files: vec![(file, ours.clone())],
        };
        std::fs::write(kept(&backup), serde_json::to_vec(&change).unwrap()).unwrap();
        // A sync service swaps the file for another and back, again and again.
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    for (text, day) in [("other", 2), ("ours", 1)] {
                        dated(&next, text, day);
                        std::fs::rename(&next, &name).unwrap();
                    }
                }
            });
            let wrong = (0..3000)
                .filter_map(|_| reversed(&bib, &backup, &Cancellation::default()).ok())
                .filter(|back| !back[0].1.agrees(&ours))
                .count();
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, 0);
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_now_is_not_known_by_its_time() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new.pdf");
        std::fs::write(&path, "ours").unwrap();
        let ours = Traits::read(&path).unwrap();
        assert!(ours.again(&path).is_some());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // An administrator reads it all the same.
        if std::fs::read(&path).is_err() {
            assert!(ours.again(&path).is_none());
            assert!(Traits::read(&path).is_err());
        }
    }
}

//! Files a `.bib` library attaches, renamed after their references in the
//! same change that rewrites the `file` field, and named back by its undo.
//!
//! Only a plain file inside the library's folder, written as a path from
//! that folder and attached to one entry, is renamed; it keeps its folder.
//! Files Zotero keeps are never named here: Zotero's own libraries are not
//! `.bib` files Ibis writes.

use super::{WriteError, WriteProblem};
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
use unicode_normalization::UnicodeNormalization;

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
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    for found in named.iter().filter_map(|path| found(&base, path)) {
        *uses.entry(name_key(&found.to_string_lossy())).or_default() += 1;
    }
    let names = super::saved::names(text, &named);
    let mut claimed = BTreeSet::new();
    let mut changes = BTreeMap::new();
    let mut renamed = Vec::new();
    for (key, value) in values {
        let Some(record) = records.get(key) else { continue };
        // Edit each original token once. A new name may contain a later file's old name.
        let mut tokens = file_tokens(value);
        let before = renamed.len();
        for token in &mut tokens {
            let Some(relative) = token.relative.take() else {
                continue;
            };
            let Some(from) = inside(&base, &relative) else { continue };
            if uses.get(&name_key(&from.to_string_lossy())) != Some(&1) {
                continue;
            }
            let name = crate::service::reference_file_name(record, &from);
            let (folder, current) = split(&relative);
            let Some(directory) = from.parent() else { continue };
            let Some(name) = free_name(directory, folder, Some(current), &names, &name, &mut claimed) else {
                continue;
            };
            let to = format!("{folder}{name}");
            let Some(written) = relocated(&token.written, &relative, &to) else {
                continue;
            };
            if !matches!(file_tokens(&written).as_slice(), [new] if new.relative.as_ref() == Some(&to)) {
                continue;
            }
            token.written = written;
            renamed.push(RenamedFile {
                key: key.to_owned(),
                from: relative,
                to,
            });
        }
        if renamed.len() != before {
            changes.insert(
                key,
                tokens
                    .into_iter()
                    .map(|token| token.written)
                    .collect::<Vec<_>>()
                    .join(";"),
            );
        }
    }
    let after = tools::map_entry_fields(&file, &["file"], |key, _, _| changes.remove(key));
    (after, renamed)
}

/// What a rename leaves as it is, to know a file by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Traits {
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

    /// Whether the file at `path` is the one noted. What it holds says so; its
    /// time only where that was never read, as a sync service can change it.
    /// One that can't be read now is not known to be it.
    fn still(&self, path: &Path) -> bool {
        Self::read(path).is_ok_and(|now| match (&self.content, &now.content) {
            (Some(noted), Some(now)) => noted == now,
            _ => (now.length, now.modified_ns) == (self.length, self.modified_ns),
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

/// Refuse an Undo when one of the files a change `renamed` is another by now.
pub(crate) fn check_named(
    bib: &Path,
    renamed: &[(RenamedFile, Traits)],
    cancel: &Cancellation,
) -> Result<(), WriteError> {
    if renamed.is_empty() {
        return Ok(());
    }
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let mut other = Vec::new();
    for (file, traits) in renamed {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        if inside(&base, &file.to).is_none_or(|path| !traits.still(&path)) {
            other.push(split(&file.to).1);
        }
    }
    if other.is_empty() {
        return Ok(());
    }
    Err(WriteError::naming(WriteProblem::FilesReplaced, other.into_iter()))
}

/// Give each file its new name, or its old one `back`, until one can't: it
/// moved, or the name is taken by now. Returns how many have it.
pub(crate) fn rename(bib: &Path, renamed: &[(RenamedFile, Traits)], back: bool) -> (usize, Result<(), WriteError>) {
    if renamed.is_empty() {
        return (0, Ok(()));
    }
    let Some(base) = folder(bib) else {
        return (0, Err(WriteProblem::Changed.into()));
    };
    let users = if back {
        let Ok(text) = super::bib::read(bib) else {
            return (0, Err(WriteProblem::Changed.into()));
        };
        let Ok(file) = BibFile::read(&text) else {
            return (0, Err(WriteProblem::Changed.into()));
        };
        if tools::attached_paths(&file).is_none() {
            return (0, Err(WriteProblem::Changed.into()));
        }
        let Some(owners) = owners(&base, &file, true) else {
            return (0, Err(WriteProblem::Changed.into()));
        };
        owners
    } else {
        BTreeMap::new()
    };
    let mut done = 0;
    let moved = renamed.iter().try_for_each(|(file, traits)| {
        let (from, to) = if back {
            (&file.to, &file.from)
        } else {
            (&file.from, &file.to)
        };
        let (from, to) = inside(&base, from)
            .zip(target(&base, to))
            .filter(|(from, _)| traits.still(from))
            .ok_or(WriteProblem::Changed)?;
        if users
            .get(&from)
            .is_some_and(|keys| keys.iter().any(|key| key != &file.key))
        {
            let content = traits.content.as_ref().ok_or(WriteProblem::Changed)?;
            keep_both(&base, file, content).map_err(|_| WriteProblem::Changed)?;
            done += 1;
            return Ok(());
        }
        rename_free(&from, &to).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => WriteProblem::Changed,
            std::io::ErrorKind::Unsupported => WriteProblem::NoSafeRename,
            _ => WriteProblem::NotWritten,
        })?;
        done += 1;
        sync_directory(&to);
        Ok(())
    });
    (done, moved.map_err(|problem: WriteProblem| problem.into()))
}

/// A file without the name the library has for it.
pub(crate) struct Left<'a> {
    pub name: &'a str,
    /// The library still needs both names.
    pub conflict: Option<&'a str>,
    /// Waiting for the drive will not free the name.
    pub taken: bool,
}

/// Give each file the name the library has for it: its old one, or the
/// new one if the library names only that. Never in place of another file, nor a
/// file that is not the one noted. One the library no longer names is
/// left alone, and a name another reference uses by now stays: then the
/// file is copied.
pub(crate) fn follow<'a>(bib: &Path, files: &'a [(RenamedFile, Traits)]) -> Vec<Left<'a>> {
    if files.is_empty() {
        return Vec::new();
    }
    follow_with(bib, files, rename_free)
}

fn owners(base: &Path, file: &BibFile<'_>, resolve: bool) -> Option<BTreeMap<PathBuf, BTreeSet<String>>> {
    let mut owners = BTreeMap::<PathBuf, BTreeSet<String>>::new();
    for (key, value) in tools::field_values(file, "file") {
        for path in file_tokens(value).into_iter().filter_map(|token| token.path) {
            let full = if resolve {
                found(base, &path)?
            } else {
                let name = Path::new(&path);
                base.join(name.strip_prefix(ibis_sources::plain_path(base)).unwrap_or(name))
            };
            owners.entry(full).or_default().insert(key.to_owned());
        }
    }
    Some(owners)
}

fn follow_with<'a>(
    bib: &Path,
    files: &'a [(RenamedFile, Traits)],
    rename: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Vec<Left<'a>> {
    let base = bib.parent().unwrap_or(bib);
    let named = super::bib::read(bib).ok().and_then(|text| {
        let file = BibFile::read(&text).ok()?;
        let paths = tools::attached_paths(&file)?;
        let all: BTreeSet<_> = paths.iter().filter_map(|path| found(base, path)).collect();
        let spellings: BTreeSet<_> = all.iter().map(|path| name_key(&path.to_string_lossy())).collect();
        let direct = owners(base, &file, false)?;
        Some((all, spellings, direct))
    });
    files
        .iter()
        .rev()
        .filter_map(|(file, traits)| {
            let name = file.to.as_str();
            let Some((all, spellings, direct)) = &named else {
                return Some(Left {
                    name,
                    conflict: None,
                    taken: false,
                });
            };
            let names = [&file.from, &file.to];
            let paths = names.map(|name| joined(base, name));
            let conflict = |taken| {
                Some(Left {
                    name,
                    conflict: Some(&file.from),
                    taken,
                })
            };
            // A second spelling may use the same file on this drive.
            if paths
                .iter()
                .flatten()
                .any(|path| !all.contains(path) && spellings.contains(&name_key(&path.to_string_lossy())))
            {
                return conflict(true);
            }
            let any = paths.map(|path| path.is_some_and(|path| all.contains(&path)));
            let owners = names.map(|name| joined(base, name).and_then(|path| direct.get(&path)));
            // A direct name may now lead elsewhere or be unavailable.
            if owners.iter().zip(any).any(|(keys, found)| keys.is_some() && !found) {
                return conflict(false);
            }
            let (right, name) = match any {
                [true, false] => (&file.from, file.to.as_str()),
                [false, true] => (&file.to, file.from.as_str()),
                [false, false] => return None,
                [true, true] => {
                    // The original entry must still use exactly one of the
                    // two names and another entry must need the other.
                    let [Some(old), Some(new)] = owners else {
                        // Live Undo may already have kept both for an alias.
                        if let Some(content) = &traits.content
                            && names.iter().all(|name| inside(base, name).is_some())
                            && keep_both(base, file, content).is_ok()
                        {
                            return None;
                        }
                        return conflict(true);
                    };
                    if old.contains(&file.key) == new.contains(&file.key) {
                        return conflict(true);
                    }
                    let Some(content) = &traits.content else {
                        return conflict(false);
                    };
                    return match keep_both(base, file, content) {
                        Ok(()) => None,
                        Err(error) => conflict(matches!(
                            error.kind(),
                            std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::InvalidData
                        )),
                    };
                }
            };
            let left = |taken| {
                Some(Left {
                    name,
                    conflict: None,
                    taken,
                })
            };
            let ours = inside(base, name).filter(|path| traits.still(path));
            match (ours, target(base, right)) {
                (Some(ours), Some(right)) => match rename(&ours, &right) {
                    Ok(()) => {
                        sync_directory(&right);
                        None
                    }
                    Err(error) => left(error.kind() == std::io::ErrorKind::AlreadyExists),
                },
                (Some(_), None) => left(inside(base, right).is_some()),
                (None, _) => {
                    let Some(path) = inside(base, right) else {
                        return left(false);
                    };
                    (!traits.still(&path)).then_some(Left {
                        name: right,
                        conflict: None,
                        taken: true,
                    })
                }
            }
        })
        .collect()
}

/// Fill only a missing name. Check the source through the handle we copy
/// from and the staged bytes before they become visible at the other name.
fn keep_both(base: &Path, file: &RenamedFile, content: &Fingerprint) -> std::io::Result<()> {
    use ibis_sources::zotero_local::closed::open_resident_file;
    use std::io::{ErrorKind, Seek};

    let check = |file: &std::fs::File| -> std::io::Result<()> {
        if &super::saved::content(file)? != content {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    };
    let original = |path: &Path| -> std::io::Result<std::fs::File> {
        let file = open_resident_file(path, std::sync::Arc::new(|| false))
            .map_err(std::io::Error::other)?
            .ok_or(ErrorKind::NotFound)?;
        check(&file)?;
        Ok(file)
    };
    let (from, missing) = match (inside(base, &file.from), inside(base, &file.to)) {
        (Some(old), Some(new)) => {
            // A previous recovery may have finished the copy.
            original(&old)?;
            original(&new)?;
            return Ok(());
        }
        (Some(old), None) => (old, &file.to),
        (None, Some(new)) => (new, &file.from),
        (None, None) => return Err(ErrorKind::NotFound.into()),
    };
    let mut source = original(&from)?;
    source.rewind()?;
    let to = target(base, missing).ok_or(ErrorKind::NotFound)?;
    let mut copy = AtomicFile::shared(&to)?;
    std::io::copy(&mut source, copy.file_mut())?;
    copy.create_known(|path| check(&std::fs::File::open(path)?))
}

pub(super) fn folder(bib: &Path) -> Option<PathBuf> {
    ibis_sources::real_path(bib.parent()?).ok()
}

/// Each key's value, for keys one entry has.
fn once_each<'f>(values: Vec<(&'f str, &'f str)>) -> BTreeMap<&'f str, &'f str> {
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
    (metadata.is_file() && ibis_sources::real_path(&full).ok()? == full).then_some(full)
}

/// The file `path` leads to, itself in full or from `base`.
pub(super) fn found(base: &Path, path: &str) -> Option<PathBuf> {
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
    match ibis_sources::real_path(&full) {
        Ok(path) => Some(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some(ibis_sources::real_path(full.parent()?).ok()?.join(full.file_name()?))
        }
        Err(_) => None,
    }
}

/// Where a file at `relative` under `base` may go: nothing there yet.
fn target(base: &Path, relative: &str) -> Option<PathBuf> {
    let full = joined(base, relative)?;
    let parent = full.parent()?.to_path_buf();
    (ibis_sources::real_path(&parent).ok()? == parent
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

pub(super) fn name_key(name: &str) -> String {
    name.to_lowercase().nfc().collect()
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
        if current.is_some_and(|current| name_key(&candidate) == name_key(current)) {
            return None;
        }
        let path = name_key(&format!("{folder}{candidate}"));
        if claimed.contains(&path)
            || names.contains(&name_key(&candidate))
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
    use crate::logbook;
    use crate::write::Proposals;

    fn open(store: &Proposals, bib: &Path, names: &[(RenamedFile, Traits)]) {
        let step = logbook::bib::step(bib, Some(LEE), &LEE.replace("scan.pdf", &names[0].0.to)).unwrap();
        let mut change = logbook::Change::by_person("rename-pdfs", "Rename".into(), vec![step]).unwrap();
        change.renamed = names.to_vec();
        let book = store.logbook();
        let id = book.begin(change).unwrap();
        book.start(&id, 0).unwrap();
    }

    const LEE: &str = "@article{lee2026,\n  title = {An Invented Atlas},\n  author = {Lee, Ana},\n  year = 2026,\n  file = {scan.pdf},\n}\n";

    #[test]
    fn renaming_one_attachment_never_rewrites_another_files_new_name() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["scan.pdf", "Atlas.pdf"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let text = LEE.replace("scan.pdf", "scan.pdf;Atlas.pdf");
        let (after, files) = plan(&dir.path().join("refs.bib"), &text);
        let first = "Lee 2026 - An Invented Atlas.pdf";
        let second = "Lee 2026 - An Invented Atlas 2.pdf";
        assert_eq!(after, LEE.replace("scan.pdf", &format!("{first};{second}")));
        let moves: Vec<_> = files
            .iter()
            .map(|file| (file.from.as_str(), file.to.as_str()))
            .collect();
        assert_eq!(moves, [("scan.pdf", first), ("Atlas.pdf", second)]);
    }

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

    fn with_full_path(text: &str, pdf: &Path) -> String {
        let path = ibis_sources::plain_path(pdf).to_string_lossy().replace('\\', "/");
        let path = ibis_sources::attachments::written_path(&path);
        format!("{text}@book{{vale,file={{{path}}}}}\n")
    }

    #[test]
    fn a_stopped_rename_keeps_both_links_when_another_entry_uses_the_full_path() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        let scan = base.join("scan.pdf");
        std::fs::write(&scan, "atlas").unwrap();
        let (after, files) = plan(&bib, LEE);
        let named = base.join(&files[0].to);
        let files = noted(&bib, files, &Cancellation::default()).unwrap();
        let store = Proposals::beside(&base.join("settings.json"));
        // The library can still name the old file, or already name the new one.
        for (text, linked, missing) in [(LEE, &named, &scan), (&after, &scan, &named)] {
            std::fs::write(&bib, text).unwrap();
            let lock = store.lock().unwrap();
            open(&store, &bib, &files);
            std::fs::rename(missing, linked).unwrap();
            drop(lock);
            let text = with_full_path(text, linked);
            std::fs::write(&bib, &text).unwrap();
            store.settle();
            assert_eq!(std::fs::read(linked).unwrap(), b"atlas");
            assert_eq!(std::fs::read(missing).unwrap(), b"atlas");
            assert_eq!(std::fs::read_to_string(&bib).unwrap(), text);
            assert!(!store.logbook().is_open());
            assert!(follow(&bib, &files).is_empty());
            // The full path may itself be the missing name.
            std::fs::remove_file(linked).unwrap();
            assert!(follow(&bib, &files).is_empty());
            assert_eq!(std::fs::read(linked).unwrap(), b"atlas");
            std::fs::remove_file(missing).unwrap();
        }
    }

    #[test]
    fn a_stopped_rename_reports_both_names_when_either_pdf_changed() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        let scan = base.join("scan.pdf");
        let new = base.join("new.pdf");
        std::fs::write(&bib, with_full_path(LEE, &new)).unwrap();
        std::fs::write(&new, "atlas").unwrap();
        let file = RenamedFile {
            key: "lee2026".into(),
            from: "scan.pdf".into(),
            to: "new.pdf".into(),
        };
        let files = vec![(file, Traits::read(&new).unwrap())];
        let refused = || {
            let left = follow(&bib, &files);
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].name, "new.pdf");
            assert_eq!(left[0].conflict, Some("scan.pdf"));
        };
        std::fs::write(&new, "other").unwrap();
        refused();
        assert!(!scan.exists());
        std::fs::write(&scan, "atlas").unwrap();
        refused();
        assert_eq!(std::fs::read(&new).unwrap(), b"other");
        std::fs::write(&new, "atlas").unwrap();
        std::fs::write(&scan, "edits").unwrap();
        refused();
        assert_eq!(std::fs::read(&scan).unwrap(), b"edits");
        assert_eq!(std::fs::read(&new).unwrap(), b"atlas");

        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let pdf = outside.path().join("outside.pdf");
            std::fs::write(&pdf, "atlas").unwrap();
            std::fs::remove_file(&scan).unwrap();
            std::fs::remove_file(&new).unwrap();
            std::os::unix::fs::symlink(&pdf, &new).unwrap();
            refused();
            assert!(!scan.exists());
            assert!(new.is_symlink());
            assert_eq!(std::fs::read(&pdf).unwrap(), b"atlas");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_rename_respects_every_path_to_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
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
        for (path, direct) in [
            (new.display().to_string(), true),
            (format!("file://{}", new.display()).replace(' ', "%20"), true),
            (base.join("alias/New Name.pdf").display().to_string(), false),
            (format!("~/{up}{}", new.strip_prefix("/").unwrap().display()), false),
        ] {
            std::fs::write(&new, "atlas").unwrap();
            let files = vec![(renamed.clone(), Traits::read(&new).unwrap())];
            let text = format!("@book{{lee,file={{papers/old.pdf}}}}\n@book{{vale,file={{{path}}}}}\n");
            std::fs::write(&bib, &text).unwrap();
            let store = Proposals::beside(&base.join("settings.json"));
            let lock = store.lock().unwrap();
            open(&store, &bib, &files);
            drop(lock);
            let message = store.interrupted(ibis_core::contract::Language::English).unwrap();
            if direct {
                assert_eq!(std::fs::read(&old).unwrap(), b"atlas");
                assert_eq!(std::fs::read(&new).unwrap(), b"atlas");
                std::fs::remove_file(&old).unwrap();
            } else {
                assert!(new.exists() && !old.exists(), "{path}");
                assert!(
                    message.contains("New Name.pdf") && message.contains("old.pdf"),
                    "{message}"
                );
            }
            assert_eq!(std::fs::read_to_string(&bib).unwrap(), text);
            assert!(store.interrupted(ibis_core::contract::Language::English).is_none());
            // Only the missing name is wanted, through the linked folder.
            std::fs::write(&bib, "@book{other,file={alias/old.pdf}}").unwrap();
            let refused = follow_with(&bib, &files, |_, _| Err(std::io::ErrorKind::Unsupported.into()));
            assert_eq!(refused.len(), 1);
            assert!(!refused[0].taken && new.exists() && !old.exists());
            assert!(follow(&bib, &files).is_empty());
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
    fn a_file_that_cannot_be_read_now_is_not_known_by_its_time() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new.pdf");
        std::fs::write(&path, "ours").unwrap();
        let ours = Traits::read(&path).unwrap();
        assert!(ours.still(&path));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // An administrator reads it all the same.
        if std::fs::read(&path).is_err() {
            assert!(!ours.still(&path));
            assert!(Traits::read(&path).is_err());
        }
    }

    #[test]
    fn a_broken_note_is_reported_once_and_kept_out_of_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let lock = store.lock().unwrap();
        let path = store
            .logbook()
            .dir()
            .join(format!("open-{}", Fingerprint::of_bytes(b"broken").as_str()));
        store
            .logbook()
            .begin(logbook::Change::by_person("test", "Test".into(), vec![]).unwrap())
            .unwrap();
        std::fs::write(path, "{").unwrap();
        drop(lock);
        store.settle();
        let restart = || store.interrupted(ibis_core::contract::Language::English);
        assert!(restart().is_some());
        assert!(!store.logbook().is_open());
        assert!(restart().is_none());
    }

    #[test]
    fn a_rename_waits_quietly_for_its_drive_then_reports_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let store = Proposals::beside(&base.join("settings.json"));
        let bib = base.join("maps.bib");
        let new = base.join("new.pdf");
        std::fs::write(&new, "atlas").unwrap();
        let file = RenamedFile {
            key: "lee2026".into(),
            from: "scan.pdf".into(),
            to: "new.pdf".into(),
        };
        let files = vec![(file, Traits::read(&new).unwrap())];
        let lock = store.lock().unwrap();
        open(&store, &bib, &files);
        drop(lock);
        let restart = || store.interrupted(ibis_core::contract::Language::English);
        assert!(restart().unwrap().contains("maps.bib"));
        assert!(restart().is_none());
        std::fs::write(&bib, LEE).unwrap();
        store.settle();
        assert!(base.join("scan.pdf").exists());
        assert!(restart().unwrap().contains("maps.bib"));
        assert!(restart().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn recovery_does_not_follow_a_replacement_library_link() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        std::fs::write(base.join("other.bib"), LEE).unwrap();
        std::os::unix::fs::symlink("other.bib", &bib).unwrap();
        let new = base.join("new.pdf");
        std::fs::write(&new, "atlas").unwrap();
        let file = RenamedFile {
            key: "lee2026".into(),
            from: "scan.pdf".into(),
            to: "new.pdf".into(),
        };
        let files = vec![(file, Traits::read(&new).unwrap())];
        assert!(!follow(&bib, &files).is_empty());
        assert!(new.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_swap_with_the_same_time_and_length_stops_a_rename() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        std::fs::write(&bib, LEE).unwrap();
        let scan = base.join("scan.pdf");
        dated(&scan, "atlas", 1);
        let (_, files) = plan(&bib, LEE);
        let files = noted(&bib, files, &Cancellation::default()).unwrap();
        dated(&scan, "other", 1);
        let store = Proposals::beside(&base.join("settings.json"));
        let _lock = store.lock().unwrap();
        assert!(rename(&bib, &files, false).1.is_err());
        assert_eq!(std::fs::read_to_string(scan).unwrap(), "other");
    }

    #[test]
    fn names_reserve_both_unicode_forms_and_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut claimed = BTreeSet::new();
        let mut take = |name| free_name(dir.path(), "", None, "", name, &mut claimed).unwrap();
        assert_eq!(take("Élan.pdf"), "Élan.pdf");
        assert_eq!(take("e\u{301}LAN.pdf"), "e\u{301}LAN 2.pdf");
    }

    #[test]
    fn a_stopped_rename_never_moves_the_only_copy_away_from_an_alias() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        let new = base.join("Élan.pdf");
        std::fs::write(&new, "atlas").unwrap();
        let file = RenamedFile {
            key: "lee2026".into(),
            from: "scan.pdf".into(),
            to: "Élan.pdf".into(),
        };
        let files = vec![(file, Traits::read(&new).unwrap())];
        std::fs::write(&bib, format!("{LEE}@book{{other,file={{e\u{301}LAN.pdf}}}}")).unwrap();
        follow(&bib, &files);
        assert!(new.exists());
    }

    #[test]
    #[cfg(unix)]
    fn undo_keeps_the_name_another_entry_uses_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("library.bib");
        std::fs::write(&bib, LEE).unwrap();
        std::fs::write(base.join("scan.pdf"), "atlas").unwrap();
        let (after, names) = plan(&bib, LEE);
        let names = noted(&bib, names, &Default::default()).unwrap();
        let store = Proposals::beside(&base.join("settings.json"));
        let files = store.lock().unwrap();
        let step = crate::logbook::bib::step(&bib, Some(LEE), &after).unwrap();
        let mut change = crate::logbook::Change::by_person("rename-pdfs", "Rename".into(), vec![step]).unwrap();
        change.renamed = names.clone();
        let id = files.logbook().make(&files, change, &|| Ok(())).unwrap().change;
        std::os::unix::fs::symlink(&base, base.join("also")).unwrap();
        let alias = format!("also/{}", names[0].0.to);
        std::fs::write(&bib, format!("{after}\n@book{{other,file={{{alias}}}}}\n")).unwrap();
        files.logbook().undo(&files, &id, &Default::default()).unwrap();
        assert_eq!(std::fs::read(base.join(alias)).unwrap(), b"atlas");
        assert_eq!(std::fs::read(base.join("scan.pdf")).unwrap(), b"atlas");
    }

    #[test]
    fn a_different_pdf_at_the_expected_name_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let base = ibis_sources::real_path(dir.path()).unwrap();
        let bib = base.join("maps.bib");
        let scan = base.join("scan.pdf");
        std::fs::write(&bib, LEE).unwrap();
        std::fs::write(&scan, "atlas").unwrap();
        let (_, files) = plan(&bib, LEE);
        let files = noted(&bib, files, &Cancellation::default()).unwrap();
        let store = Proposals::beside(&base.join("settings.json"));
        let lock = store.lock().unwrap();
        open(&store, &bib, &files);
        drop(lock);
        std::fs::write(&scan, "other").unwrap();
        let message = store.interrupted(ibis_core::contract::Language::English).unwrap();
        assert!(message.contains("scan.pdf"), "{message}");
        assert_eq!(std::fs::read_to_string(scan).unwrap(), "other");
    }
}

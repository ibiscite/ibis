//! Files a `.bib` library attaches, renamed after their references in the
//! same change that rewrites the `file` field, and named back by its undo.
//!
//! Only a plain file inside the library's folder, written as a path from
//! that folder and attached to one entry, is renamed; it keeps its folder.
//! Files Zotero keeps are never named here: Zotero's own libraries are not
//! `.bib` files Ibis writes.

use super::{WriteError, WriteProblem};
use ibis_core::contract::{Fingerprint, LibraryObject, Record};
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
            let Some(name) = free_name(directory, folder, Some(current), &name, &mut claimed) else {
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
pub(super) fn differences(before: &str, after: &str) -> Vec<RenamedFile> {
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

/// Make `renamed` in the folder of `bib`, all or none: a file that moved or
/// a name now taken refuses the lot.
pub(super) fn rename(bib: &Path, renamed: &[RenamedFile]) -> Result<Vec<(PathBuf, PathBuf)>, WriteError> {
    let base = folder(bib).ok_or(WriteProblem::Changed)?;
    let mut done = Vec::new();
    for file in renamed {
        let step = inside(&base, &file.from)
            .zip(target(&base, &file.to))
            .ok_or(WriteError::from(WriteProblem::Changed))
            .and_then(|(from, to)| {
                std::fs::rename(&from, &to).map_err(|_| WriteProblem::NotWritten)?;
                Ok((from, to))
            });
        match step {
            Ok(pair) => done.push(pair),
            Err(error) => {
                undo_renames(&done);
                return Err(error);
            }
        }
    }
    Ok(done)
}

/// Put back renames already made, latest first.
pub(super) fn undo_renames(done: &[(PathBuf, PathBuf)]) {
    for (from, to) in done.iter().rev() {
        let _ = std::fs::rename(to, from);
    }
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

/// `name`, or `name 2` and on, where no file is and no other file goes;
/// none when the file is already so named or the name would need escaping.
pub(super) fn free_name(
    directory: &Path,
    folder: &str,
    current: Option<&str>,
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
        if claimed.contains(&path) || std::fs::symlink_metadata(directory.join(&candidate)).is_ok() {
            continue;
        }
        claimed.insert(path);
        return Some(candidate);
    }
    None
}

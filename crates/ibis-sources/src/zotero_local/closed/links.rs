//! Follow the links in a path a person chose, once, to the place it names.
//! Each step is judged local before anything on it is touched.
use super::ClosedError;
use ibis_os::checked_file::resident;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// What the end of the path is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Last {
    /// A folder that is there.
    #[cfg_attr(windows, expect(dead_code, reason = "Windows asks the folder's own attributes."))]
    Folder,
    /// Anything, or nothing yet. Opening it applies the rules for files.
    File,
}

/// The path's root, such as `/` or `C:\`, and the names below it.
fn split(path: &Path) -> (PathBuf, impl DoubleEndedIterator<Item = OsString>) {
    let root = path
        .components()
        .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
        .collect();
    let names = path
        .components()
        .filter(|part| !matches!(part, Component::Prefix(_) | Component::RootDir))
        .map(|part| part.as_os_str().to_owned());
    (root, names)
}

/// A [`Last::File`] path refused before any link was met is the person's own
/// spelling, so it comes back as typed and opening it applies the usual rules.
/// Past a link nothing is guessed: the refusal is the answer.
pub(super) fn walk(
    path: &Path,
    last: Last,
    local: impl Fn(&Path) -> bool,
    metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata>,
) -> Result<PathBuf, ClosedError> {
    if !path.is_absolute() {
        return Err(ClosedError::UnsafeSource);
    }
    let (mut current, names) = split(path);
    let mut remaining: VecDeque<OsString> = names.collect();
    let mut links = 0;
    let refused = |links: usize| match last {
        Last::File if links == 0 => Ok(path.to_owned()),
        _ => Err(ClosedError::UnsafeSource),
    };
    if !local(&current) {
        return refused(links);
    }
    while let Some(part) = remaining.pop_front() {
        if part == "." {
            continue;
        }
        if part == ".." {
            current.pop();
            continue;
        }
        current.push(part);
        if !local(&current) {
            return refused(links);
        }
        let seen = match metadata(&current) {
            Ok(seen) => seen,
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return refused(links),
            Err(_) if last == Last::File => {
                current.extend(remaining);
                return Ok(current);
            }
            Err(_) => return Err(ClosedError::NotFound),
        };
        let file = last == Last::File && remaining.is_empty();
        if seen.file_type().is_symlink() {
            links += 1;
            if links > 40 {
                return Err(ClosedError::UnsafeSource);
            }
            let target = std::fs::read_link(&current).map_err(|_| ClosedError::UnsafeSource)?;
            let (root, names) = split(&target);
            if target.is_absolute() {
                current = root;
            } else if root.as_os_str().is_empty() {
                current.pop();
            } else {
                // Windows only: a drive without a root, or a root without a drive.
                return Err(ClosedError::UnsafeSource);
            }
            for name in names.rev() {
                remaining.push_front(name);
            }
        } else if !file && (!seen.is_dir() || !resident(&seen)) {
            return refused(links);
        }
    }
    Ok(current)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {

    use crate::zotero_local::closed::{Chosen, ClosedError};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    fn chosen(path: PathBuf) -> PathBuf {
        Chosen::file(&path).unwrap().into()
    }

    /// `real/draft.md`, a linked folder `via` and a linked file `real/link.md`.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let root = crate::real_path(&folder.path()).unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real/draft.md"), "mine").unwrap();
        symlink("real", root.join("via")).unwrap();
        symlink(root.join("via/draft.md"), root.join("real/link.md")).unwrap();
        (folder, root)
    }

    #[test]
    fn a_link_ibis_cannot_follow_is_refused_and_never_guessed() {
        let (_folder, root) = folder();
        symlink("circle.md", root.join("circle.md")).unwrap();
        symlink("/proc/self/environ", root.join("system.md")).unwrap();
        // The person chose a manuscript, and this is none.
        std::fs::write(root.join("real/kept"), "mine").unwrap();
        symlink("real/kept", root.join("other.md")).unwrap();
        for name in ["circle.md", "system.md", "other.md"] {
            assert!(
                matches!(Chosen::file(&root.join(name)), Err(ClosedError::UnsafeSource)),
                "{name}"
            );
        }
        // Without a link the person's own spelling stands, wherever it is.
        let typed = Path::new("/proc/self/absent.bib");
        assert_eq!(chosen(typed.into()), typed);
    }
}

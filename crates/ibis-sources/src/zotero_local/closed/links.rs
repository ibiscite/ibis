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
    #[cfg_attr(windows, expect(dead_code, reason = "Windows checks a folder where it is opened."))]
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
    use crate::document::{Refusal, read_text};
    use crate::zotero_local::closed::{Chosen, ClosedError};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn text(path: &Path) -> Result<String, Refusal> {
        read_text(path, 64, Arc::new(|| false))
    }

    fn chosen(path: PathBuf) -> PathBuf {
        Chosen::file(&path).unwrap().into()
    }

    /// `real/draft.md`, a linked folder `via` and a linked file `real/link.md`.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real/draft.md"), "mine").unwrap();
        symlink("real", root.join("via")).unwrap();
        symlink(root.join("via/draft.md"), root.join("real/link.md")).unwrap();
        (folder, root)
    }

    #[test]
    fn a_link_may_spell_the_kind_of_file_another_way() {
        let (_folder, root) = folder();
        std::fs::write(root.join("real/paper.tex"), "mine").unwrap();
        for (link, to, same) in [
            ("a.markdown", "draft.md", true),
            ("b.ltx", "paper.tex", true),
            ("c.md", "paper.tex", false),
            ("d.bib", "draft.md", false),
        ] {
            symlink(root.join("real").join(to), root.join(link)).unwrap();
            assert_eq!(Chosen::file(&root.join(link)).is_ok(), same, "{link}");
        }
    }

    #[test]
    fn a_chosen_path_leads_to_the_real_file_and_any_other_stays_refused() {
        let (_folder, root) = folder();
        let real = root.join("real/draft.md");
        for path in ["real/draft.md", "via/draft.md", "real/link.md", "via/../via/link.md"] {
            assert_eq!(chosen(root.join(path)), real, "{path}");
        }
        for path in ["via/draft.md", "real/link.md"] {
            assert_eq!(text(&root.join(path)), Err(Refusal::NotLocal), "{path}");
        }
        // A missing file is missing, not somewhere Ibis can't read.
        assert_eq!(text(&chosen(root.join("via/absent.md"))), Err(Refusal::Missing));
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

    #[test]
    fn a_link_changed_after_the_choice_leads_nowhere() {
        let (_folder, root) = folder();
        std::fs::create_dir(root.join("other")).unwrap();
        std::fs::write(root.join("other/draft.md"), "not mine").unwrap();
        let chosen = Chosen::file(&root.join("via/draft.md")).unwrap();
        assert!(chosen.stands());
        std::fs::remove_file(root.join("via")).unwrap();
        symlink("other", root.join("via")).unwrap();
        assert_eq!(text(&chosen).as_deref(), Ok("mine"));
        // Even the real folder swapped for a link is refused, not followed.
        std::fs::rename(root.join("real"), root.join("moved")).unwrap();
        symlink("other", root.join("real")).unwrap();
        assert_eq!(text(&chosen), Err(Refusal::NotLocal));
        assert!(!chosen.stands());
    }

    #[test]
    fn a_new_file_goes_in_the_real_folder_and_never_through_a_link_at_its_name() {
        let (_folder, root) = folder();
        for (typed, real) in [("via/new.docx", "real/new.docx"), ("via/link.md", "real/link.md")] {
            assert_eq!(
                PathBuf::from(Chosen::destination(&root.join(typed)).unwrap()),
                root.join(real)
            );
        }
    }
}

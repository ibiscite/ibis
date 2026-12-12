//! Where Ibis finds the system programs it runs, such as Poppler's
//! `pdftoppm` and Tesseract.
//!
//! Only fixed folders count, never `PATH`: the page helper runs with no
//! environment, and the daemon that decides whether to offer it must find
//! the same programs. A package may name its own folders at build time in
//! `IBIS_TOOL_PATH` (`:`-separated, as Nix does with its store paths); those
//! come first. NixOS keeps system programs in `/run/current-system/sw/bin`.

use std::path::{Path, PathBuf};

/// The system's own program folders, after any the package named.
const SYSTEM: [&str; 4] = ["/usr/bin", "/usr/local/bin", "/bin", "/run/current-system/sw/bin"];

/// The folders searched, in order.
pub fn folders() -> impl Iterator<Item = &'static str> {
    option_env!("IBIS_TOOL_PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|folder| folder.starts_with('/'))
        .chain(SYSTEM)
}

/// The program called `name` in the first folder that has it.
pub fn find(name: &str) -> Option<PathBuf> {
    find_in(folders(), name)
}

fn find_in<'a>(folders: impl IntoIterator<Item = &'a str>, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    folders
        .into_iter()
        .map(|folder| Path::new(folder).join(name))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_folder_that_has_it_wins() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        std::fs::write(second.path().join("tesseract"), "").unwrap();
        let folders = [first.path().to_str().unwrap(), second.path().to_str().unwrap()];
        assert_eq!(find_in(folders, "tesseract"), Some(second.path().join("tesseract")));
        std::fs::write(first.path().join("tesseract"), "").unwrap();
        assert_eq!(find_in(folders, "tesseract"), Some(first.path().join("tesseract")));
    }

    #[test]
    fn a_folder_or_path_is_not_a_program() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("pdftoppm")).unwrap();
        let folders = [folder.path().to_str().unwrap()];
        assert_eq!(find_in(folders, "pdftoppm"), None);
        assert_eq!(find_in(folders, "../pdftoppm"), None);
        assert_eq!(find_in(folders, ""), None);
    }

    #[test]
    fn nixos_system_programs_are_searched() {
        assert!(folders().any(|folder| folder == "/run/current-system/sw/bin"));
    }
}

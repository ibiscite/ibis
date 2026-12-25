//! A settings backup kept in a folder the person picks, such as one iCloud
//! Drive, Dropbox or OneDrive syncs between their computers.
//!
//! Each computer writes the same file, `Ibis settings.json`, after its
//! settings change: the backup format of [`super::backup`], with the random
//! id of the computer that kept it and when. A computer that finds a copy
//! another one kept offers it for review, as a restore with its changes
//! listed, and never applies it on its own. Until the person applies it or
//! keeps their own settings, this computer does not write over that copy.
//!
//! What stays on one computer stays out of the file, as in every backup:
//! paste approvals, AI grants, per-app formats and the folder itself.

use std::io;
use std::path::{Path, PathBuf};

use ibis_core::contract::Fingerprint;

use super::Settings;
use super::backup::{self, Backup, BackupError, Origin, Plan};

/// The file's name in the backup folder.
pub const FILE: &str = "Ibis settings.json";

/// The backup file in `folder`.
pub fn file(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The backup folder these settings name, read on this computer.
pub fn folder(settings: &Settings) -> Option<PathBuf> {
    let written = settings.device.backup_folder.as_deref()?;
    Some(super::resolve_path(written, std::env::home_dir().as_deref()))
}

/// The folder as the settings file writes it: `~/…` inside the home folder.
pub fn written(folder: &Path) -> String {
    super::portable_path(folder, std::env::home_dir().as_deref()).unwrap_or_else(|| folder.display().to_string())
}

/// A new random id for this computer. It says nothing about the person or
/// the machine; it only tells this computer's copy from another's.
pub fn new_computer() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut id = String::new();
    for round in 0..2u8 {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u8(round);
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.as_nanos()),
        );
        hasher.write_u32(std::process::id());
        id.push_str(&format!("{:016x}", hasher.finish()));
    }
    id
}

/// What the backup folder holds, seen from this computer.
#[derive(Debug)]
pub enum State {
    Missing,
    /// No copy yet: this computer writes one after its next change.
    Empty,
    /// The copy is this computer's own, or holds these settings already.
    /// `same` says it holds exactly these settings.
    Current {
        origin: Option<Origin>,
        same: bool,
    },
    /// Another computer kept different settings there. Nothing changes until
    /// the person applies them or keeps their own.
    Offer {
        backup: Box<Backup>,
        plan: Box<Plan>,
        identity: Fingerprint,
    },
    /// A copy this computer cannot use, such as one not downloaded yet.
    /// This computer leaves it as it is.
    Unusable(BackupError),
}

/// What the folder copy means for `current`. The caller bounds how long a
/// synced folder may take to answer.
pub fn state(folder: &Path, current: &Settings) -> State {
    if !folder.is_dir() {
        return State::Missing;
    }
    let path = file(folder);
    match path.try_exists() {
        Ok(false) => return State::Empty,
        Err(error) => return State::Unusable(BackupError::Unreadable(error)),
        Ok(true) => {}
    }
    let backup = match backup::read(&path, false) {
        Ok(backup) => backup,
        Err(error) => return State::Unusable(error),
    };
    let mine = current.device.computer.is_some()
        && backup.origin.as_ref().map(|origin| &origin.computer) == current.device.computer.as_ref();
    let seen = current.device.backup_seen.as_ref() == Some(&backup.fingerprint);
    let plan = backup::plan(current, &backup, |library| library.try_exists().unwrap_or(false));
    if mine || seen || plan.changes.is_empty() {
        // Another computer's library is its own and never applies here, so
        // it does not make the copy differ: applying that copy must not
        // write it over under this computer's name, or Undo can't offer it again.
        let mut ours = backup::kept(current);
        if !mine {
            ours.library.clone_from(&backup.settings.library);
        }
        return State::Current {
            same: backup.settings == ours,
            origin: backup.origin,
        };
    }
    let identity = match plan.identity(&backup.fingerprint) {
        Ok(identity) => identity,
        Err(error) => return State::Unusable(error),
    };
    State::Offer {
        backup: Box::new(backup),
        plan: Box::new(plan),
        identity,
    }
}

/// Write these settings to their backup folder, unless another computer's
/// copy there waits for review or cannot be read. Returns whether it wrote.
pub fn keep(settings: &Settings, version: &str, now: u64) -> io::Result<bool> {
    let (Some(folder), Some(computer)) = (folder(settings), settings.device.computer.clone()) else {
        return Ok(false);
    };
    match state(&folder, settings) {
        State::Missing => return Err(io::ErrorKind::NotFound.into()),
        State::Empty | State::Current { same: false, .. } => {}
        // A copy that holds these settings already keeps the computer that
        // made it: applying it writes nothing back, so Undo offers it again.
        State::Current { same: true, .. } | State::Offer { .. } | State::Unusable(_) => return Ok(false),
    }
    let origin = Origin {
        computer,
        saved_at: now,
    };
    let text = backup::export_from(settings, version, Some(&origin)).map_err(io::Error::other)?;
    backup::save(&file(&folder), &text, true)?;
    Ok(true)
}

/// Seconds since 1970 now.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, TextSize};

    fn computer(id: &str, folder: &Path) -> Settings {
        let mut settings = Settings::default();
        settings.device.backup_folder = Some(written(folder));
        settings.device.computer = Some(id.into());
        settings
    }

    #[test]
    fn a_copy_from_another_computer_waits_for_review_and_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mut mac = computer("aaaa", folder);
        mac.portable.text_size = Some(TextSize::Larger);
        let mut windows = computer("bbbb", folder);

        assert!(matches!(state(folder, &mac), State::Empty));
        assert!(keep(&mac, "0.0.0", 100).unwrap());
        assert!(
            matches!(state(folder, &mac), State::Current { .. }),
            "a computer's own copy is current"
        );

        // The other computer sees the change and is offered it, listed.
        let State::Offer { backup, plan, .. } = state(folder, &windows) else {
            panic!("the other computer was not offered the copy");
        };
        assert_eq!(
            backup.origin,
            Some(Origin {
                computer: "aaaa".into(),
                saved_at: 100
            })
        );
        assert_eq!(plan.changes.len(), 1, "{:?}", plan.changes);
        assert_eq!(plan.changes[0].setting, "text_size");
        // Its own changes wait instead of writing over the copy.
        windows.portable.show_tips = Some(false);
        assert!(!keep(&windows, "0.0.0", 200).unwrap());
        assert_eq!(
            backup::read(&file(folder), false).unwrap().origin.unwrap().computer,
            "aaaa"
        );

        // Keeping its own settings marks the copy seen; the next change writes.
        windows.device.backup_seen = Some(backup.fingerprint);
        assert!(matches!(state(folder, &windows), State::Current { .. }));
        assert!(keep(&windows, "0.0.0", 300).unwrap());
        // Now the first computer is offered the second's settings.
        assert!(matches!(state(folder, &mac), State::Offer { .. }));
    }

    #[test]
    fn another_computers_copy_never_changes_this_computers_library() {
        use crate::settings::LibrarySetting;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mut first = computer("aaaa", folder);
        first.portable.text_size = Some(TextSize::Larger);
        let mut second = computer("bbbb", folder);
        let own = Some(LibrarySetting::Bibtex("/Invented/second.bib".into()));
        second.portable.library = own.clone();
        // A copy with no library, and one with another computer's library.
        for library in [None, Some(LibrarySetting::Bibtex("/Invented/first.bib".into()))] {
            first.portable.library = library;
            assert!(keep(&first, "0.0.0", 100).unwrap());
            let State::Offer { plan, .. } = state(folder, &second) else {
                panic!("the other computer was not offered the copy");
            };
            assert_eq!(plan.restored.portable.library, own);
            assert!(
                plan.changes.iter().all(|change| change.setting != "library"),
                "{:?}",
                plan.changes
            );
            assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        }
    }

    #[test]
    fn a_copy_from_another_system_leaves_this_ones_picker_keys() {
        use crate::settings::Shortcuts;
        use ibis_core::{contract::picker::PickerActionId, destination::System};
        let command = PickerActionId::Peek;
        let keys = |system, key: &str| {
            [(
                command,
                Shortcuts::from(std::collections::BTreeMap::from([(system, key.to_owned())])),
            )]
            .into()
        };
        let other = if crate::SYSTEM == System::Macos {
            System::Windows
        } else {
            System::Macos
        };
        let mut there = Settings::default();
        there.portable.text_size = Some(TextSize::Larger);
        there.portable.keys = keys(other, "Alt+Q");
        let text = |settings: &Settings, on: System| {
            let mut copy: serde_json::Value =
                serde_json::from_str(&backup::export(settings, "0.0.0").unwrap()).unwrap();
            copy["made_on"] = serde_json::json!(on);
            backup::parse(&copy.to_string()).unwrap()
        };
        let mut here = Settings::default();
        here.portable.keys = keys(crate::SYSTEM, "Alt+W");
        let restored = |copy: &Backup| {
            let plan = backup::plan(&here, copy, |_| true);
            plan.restored
                .portable
                .keys
                .get(&command)
                .map(|keys| keys.by_system().len())
        };
        assert_eq!(restored(&text(&there, other)), Some(2));
        // This system's own backup says that it had none.
        assert_eq!(restored(&text(&there, crate::SYSTEM)), Some(1));
    }

    #[test]
    fn applying_a_copy_with_another_library_keeps_it_for_undo() {
        use crate::settings::LibrarySetting;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mut first = computer("aaaa", folder);
        first.portable.text_size = Some(TextSize::Larger);
        first.portable.library = Some(LibrarySetting::Bibtex("/Invented/first.bib".into()));
        assert!(keep(&first, "0.0.0", 100).unwrap());
        let mut second = computer("bbbb", folder);
        second.portable.library = Some(LibrarySetting::Bibtex("/Invented/second.bib".into()));
        let before = second.clone();
        let State::Offer { backup, plan, .. } = state(folder, &second) else {
            panic!("the other computer was not offered the copy");
        };
        // Apply: the copy's settings with this computer's library, the copy marked seen.
        let mut applied = plan.restored.clone();
        applied.device.backup_seen = Some(backup.fingerprint);
        assert!(!keep(&applied, "0.0.0", 200).unwrap(), "applying wrote the copy over");
        assert_eq!(
            backup::read(&file(folder), false).unwrap().origin.unwrap().computer,
            "aaaa"
        );
        // Undo puts the settings back, and the copy is offered again.
        assert!(matches!(state(folder, &before), State::Offer { .. }));
        // A real change after applying is written, as before.
        applied.portable.show_tips = Some(false);
        assert!(keep(&applied, "0.0.0", 300).unwrap());
    }

    #[test]
    fn the_same_settings_from_another_computer_ask_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mac = computer("aaaa", folder);
        let windows = computer("bbbb", folder);
        assert!(keep(&mac, "0.0.0", 100).unwrap());
        assert!(matches!(state(folder, &windows), State::Current { same: true, .. }));
        assert!(
            !keep(&windows, "0.0.0", 200).unwrap(),
            "the same settings are not written again"
        );
    }

    #[test]
    fn what_stays_on_one_computer_never_reaches_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let mut mac = computer("aaaa", folder);
        mac.device.pause_ai = true;
        mac.portable.unpaywall_email = Some("reader@example.org".into());
        assert!(keep(&mac, "0.0.0", 100).unwrap());
        let text = std::fs::read_to_string(file(folder)).unwrap();
        for private in ["backup_folder", "pause_ai", "reader@example.org", "backup_seen"] {
            assert!(!text.contains(private), "{private} reached the folder: {text}");
        }
        // The copy names the computer only by its random id.
        assert!(text.contains("\"kept_by\""), "{text}");
    }

    #[test]
    fn a_copy_that_is_not_a_backup_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        std::fs::write(file(folder), "a note someone kept here").unwrap();
        let mac = computer("aaaa", folder);
        assert!(matches!(state(folder, &mac), State::Unusable(BackupError::NotABackup)));
        assert!(!keep(&mac, "0.0.0", 100).unwrap());
        assert_eq!(
            std::fs::read_to_string(file(folder)).unwrap(),
            "a note someone kept here"
        );
    }

    #[test]
    fn a_folder_copy_names_its_computer_with_a_plain_id_only() {
        let settings = Settings::default();
        let origin = Origin {
            computer: "abc123".into(),
            saved_at: 5,
        };
        let text = backup::export_from(&settings, "0.0.0", Some(&origin)).unwrap();
        assert_eq!(backup::parse(&text).unwrap().origin, Some(origin));
        let forged = text.replace("abc123", "../../etc");
        assert!(matches!(backup::parse(&forged), Err(BackupError::Invalid(_))));
        let id = new_computer();
        assert_eq!(id.len(), 32);
        assert_ne!(id, new_computer());
    }
}

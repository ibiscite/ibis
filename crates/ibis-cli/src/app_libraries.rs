//! The libraries chosen in the Ibis app, read from its settings file and never written.
//!
//! One-shot commands use them when no library is named; `--app-libraries` asks
//! for them by name, which `serve` and `mcp` need. Settings that cannot be used
//! as they are stop the command with their reason: Ibis never falls back to a
//! backup, a default or another app's settings when the chosen one is unusable.

use crate::{Failure, human::cli};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_engine::request::ZoteroLibrary;
use ibis_engine::settings::{self, LibrarySetting, PrimaryRead, SettingsError};
use std::path::{Path, PathBuf};

/// What the app chose, and where that choice was read.
#[derive(Debug)]
pub(crate) struct AppLibraries {
    pub app: &'static str,
    pub files: Vec<PathBuf>,
    pub zotero: Vec<ZoteroLibrary>,
    pub zotero_profile: Option<String>,
}

/// Nothing to read: an agent learns this, not that its call was wrong.
fn unchosen() -> EngineError {
    EngineError::because(ErrorCode::Usage, ErrorReason::NoLibraryChosen)
}

pub(crate) fn load(managed: bool) -> Result<AppLibraries, Failure> {
    let missing = || Failure::explained(unchosen(), cli("cli-app-settings-missing", &[]));
    if managed {
        let (app, path) = crate::settings_backup::assistant_settings_file()?;
        return read(app, &path)?.ok_or_else(missing);
    }
    let directory = ibis_engine::identity::config_dir().ok_or_else(missing)?;
    // The first saved profile wins, even when its settings cannot be used.
    for channel in [settings::Channel::Stable, settings::Channel::Nightly] {
        let path = directory.join(channel.profile()).join("settings.json");
        if let Some(chosen) = read(channel.app(), &path)? {
            return Ok(chosen);
        }
    }
    Err(missing())
}

pub(crate) fn picker() -> Result<AppLibraries, Failure> {
    let channel = settings::Channel::PICKER;
    let missing = || Failure::explained(unchosen(), cli("cli-app-settings-missing", &[]));
    let directory = ibis_engine::identity::config_dir().ok_or_else(missing)?;
    read(channel.app(), &directory.join(channel.profile()).join("settings.json"))?.ok_or_else(missing)
}

/// The app's settings, for the format it uses for each app (decision 0042):
/// none yet means nothing is chosen, and settings that cannot be used as they
/// are stop the command with their reason, never falling back.
pub(crate) fn format_settings(nightly: bool) -> Result<settings::Settings, Failure> {
    let (app, path) = crate::settings_backup::settings_file(nightly)?;
    let loaded = settings::load(&path);
    match loaded.cites() {
        Err(problem) => Err(Failure::new(
            problem.code(),
            cli(
                "cli-app-formats-unreadable",
                &[("app", app), ("reason", &problem_text(problem))],
            ),
        )),
        Ok(settings) => Ok(settings.clone()),
    }
}

/// `None` when this app has no settings file at all, so the next app is tried.
fn read(app: &'static str, path: &Path) -> Result<Option<AppLibraries>, Failure> {
    let loaded = settings::load(path);
    if loaded.primary_read == PrimaryRead::Missing && loaded.problem.is_none() && !loaded.from_backup {
        return Ok(None);
    }
    let settings = loaded.cites().map_err(|problem| {
        let reason = if loaded.from_backup {
            cli("cli-app-settings-backup-unused", &[("reason", &problem_text(problem))])
        } else {
            problem_text(problem)
        };
        let code = problem.code();
        let fix = if code == ErrorCode::NewerFormat {
            cli("cli-app-settings-update", &[("app", app)])
        } else {
            cli("cli-app-settings-repair", &[("app", app)])
        };
        Failure::new(
            code,
            cli(
                "cli-app-libraries-unreadable",
                &[("app", app), ("reason", &reason), ("fix", &fix)],
            ),
        )
    })?;
    let (files, zotero) = match settings.portable.library.clone() {
        None => {
            return Err(Failure::explained(
                unchosen(),
                cli("cli-app-library-unchosen", &[("app", app)]),
            ));
        }
        // A relative path would mean a different file in every folder; ask again instead.
        Some(LibrarySetting::Bibtex(file)) if !file.is_absolute() => {
            return Err(Failure::new(
                ErrorCode::BadInput,
                cli("cli-app-library-relative", &[("app", app)]),
            ));
        }
        Some(LibrarySetting::Bibtex(file)) => (vec![file], Vec::new()),
        Some(LibrarySetting::Zotero(libraries)) => (Vec::new(), libraries.libraries().to_vec()),
    };
    Ok(Some(AppLibraries {
        app,
        files,
        zotero,
        zotero_profile: settings.device.zotero_profile.clone(),
    }))
}

/// A fixed description: never the settings' own text, which may hold private values.
fn problem_text(problem: &SettingsError) -> String {
    match problem {
        SettingsError::Changed => cli("cli-app-settings-changed", &[]),
        SettingsError::Busy => ibis_engine::settings_backup::settings_message(problem),
        SettingsError::Unreadable(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            cli("cli-app-settings-permission", &[])
        }
        SettingsError::Unreadable(error) if error.kind() == std::io::ErrorKind::NotFound => {
            cli("cli-app-settings-file-missing", &[])
        }
        SettingsError::Unreadable(_) => cli("cli-app-settings-unreadable", &[]),
        SettingsError::Invalid(_) => cli("cli-app-settings-invalid", &[]),
        SettingsError::InvalidZoteroLibraryEntry { position } => cli(
            "cli-app-settings-zotero-invalid",
            &[("position", &position.to_string())],
        ),
        SettingsError::NewerVersion(version) => cli("cli-app-settings-newer", &[("version", &version.to_string())]),
        SettingsError::Backup(inner) => problem_text(inner),
    }
}

//! The libraries chosen in the Ibis app, read from its settings file and never written.
//!
//! One-shot commands use them when no library is named; `--app-libraries` asks
//! for them by name, which `serve` and `mcp` need. Settings that cannot be used
//! as they are stop the command with their reason: Ibis never falls back to a
//! backup, a default or another app's settings when the chosen one is unusable.

use crate::{Failure, human::cli};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_engine::request::{LibrariesRequest, ZoteroLibrary};
use ibis_engine::settings::{self, LibrarySetting, PrimaryRead, SettingsError, WebLibrary};
use ibis_engine::{Cancellation, Engine, LibraryView};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Only valid settings can select My Library on its own. No app selection
/// (for example, an explicit --file) doesn't open the saved library at all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum AppChoice {
    Saved,
    Linked(LibrarySetting),
}

impl AppChoice {
    pub fn source(&self) -> Option<&LibrarySetting> {
        match self {
            Self::Saved => None,
            Self::Linked(source) => Some(source),
        }
    }
}

/// What the app chose, and where that choice was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppLibraries {
    pub app: &'static str,
    pub choice: AppChoice,
    pub profile: Option<String>,
    pub better_bibtex: bool,
}

/// Source choices from a single settings read, an explicit request, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Selection {
    pub chosen: Option<AppChoice>,
    pub files: Vec<PathBuf>,
    pub adapters: Vec<String>,
    pub adapter_directory: Option<PathBuf>,
    pub zotero: Vec<ZoteroLibrary>,
    pub zotero_profile: Option<String>,
    pub zotero_web: Vec<WebLibrary>,
    pub better_bibtex: Option<bool>,
}

impl Selection {
    pub fn open(
        &self,
        engine: &Engine,
        granted: bool,
        cancel: &Cancellation,
    ) -> Result<Option<EngineError>, EngineError> {
        let Some(choice) = &self.chosen else {
            return Ok(None);
        };
        let (_, path) = crate::settings_backup::settings_file().map_err(|e| EngineError::new(e.code()))?;
        let view = LibraryView::command(granted);
        let configured = engine
            .clone()
            .with_zotero_better_bibtex(self.better_bibtex.unwrap_or(true));
        configured.open_chosen(&path, choice.source(), self.zotero_profile.as_deref(), view, cancel)
    }
}

/// An explicit RPC opening to carry over when an app choice changes. A sync,
/// reload, or credential change should only run in the original request.
pub(crate) fn explicit_open(params: &serde_json::Value) -> Option<LibrariesRequest> {
    let mut open = serde_json::from_value::<LibrariesRequest>(params.clone()).ok()?;
    match &mut open {
        LibrariesRequest::OpenFile { .. } | LibrariesRequest::OpenSource { .. } => {}
        LibrariesRequest::OpenZotero {
            libraries: Some(_),
            reload,
            ..
        }
        | LibrariesRequest::OpenZotero {
            profile: Some(_),
            reload,
            ..
        }
        | LibrariesRequest::OpenZoteroWeb {
            libraries: Some(_),
            reload,
        } => *reload = false,
        _ => return None,
    }
    Some(open)
}

/// Nothing to read: an agent learns this, not that its call was wrong.
fn unchosen() -> EngineError {
    EngineError::because(ErrorCode::Usage, ErrorReason::NoLibraryChosen)
}

fn missing() -> Failure {
    Failure::explained(unchosen(), cli("cli-app-settings-missing", &[]))
}

fn timed_out() -> Failure {
    Failure::explained(
        EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::SettingsReadTimeout),
        cli("cli-app-settings-timeout", &[]),
    )
}

pub(crate) fn load(allow_saved: bool) -> Result<AppLibraries, Failure> {
    let (app, path) = crate::settings_backup::settings_file().map_err(|_| missing())?;
    crate::bounded(move || read(app, &path, allow_saved)).unwrap_or_else(|| Err(timed_out()))
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    created: Option<SystemTime>,
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn stamp(path: &Path) -> Option<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(file) => {
            #[cfg(unix)]
            use std::os::unix::fs::MetadataExt;
            Some(Some(Stamp {
                modified: file.modified().ok()?,
                created: file.created().ok(),
                len: file.len(),
                #[cfg(unix)]
                identity: (file.dev(), file.ino(), file.ctime(), file.ctime_nsec()),
            }))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Some(None),
        Err(_) => None,
    }
}

/// Per MCP session. Remember the stamp taken before the read, so a save that
/// races it will be noticed by the next request.
pub(crate) struct Watch {
    file: Option<(&'static str, PathBuf)>,
    allow_saved: bool,
    stamp: Option<(Option<Stamp>, Option<Stamp>)>,
    pub choice: Result<AppLibraries, Failure>,
    saved: (Option<SystemTime>, Option<Stamp>),
}

impl Watch {
    pub fn new(allow_saved: bool) -> Self {
        let mut watch = Self {
            allow_saved,
            file: crate::settings_backup::settings_file().ok(),
            stamp: None,
            choice: Err(missing()),
            saved: (None, None),
        };
        watch.refresh();
        watch
    }

    pub fn refresh(&mut self) -> bool {
        let Some((app, path)) = self.file.clone() else {
            return false;
        };
        let before = self.stamp.clone();
        let allow_saved = self.allow_saved;
        let source = self.choice.as_ref().ok().and_then(|app| app.choice.source()).cloned();
        let previous = self.saved.clone();
        let update = crate::bounded(move || {
            let file = |source| match source {
                Some(LibrarySetting::Bibtex(path)) => stamp(&path).flatten(),
                _ => None,
            };
            let saved = ibis_engine::library::store::LocalLibrary::last_save();
            let now = stamp(&path).and_then(|primary| {
                // When there is no primary, the backup can affect the refusal.
                let backup = if primary.is_none() {
                    stamp(&path.with_extension("json.bak"))?
                } else {
                    None
                };
                Some((primary, backup))
            });
            if now.is_some() && now == before && previous == (saved, file(source)) {
                return None;
            }
            let choice = read(app, &path, allow_saved);
            let current = file(choice.as_ref().ok().and_then(|app| app.choice.source()).cloned());
            Some((now, (saved, current), choice))
        });
        let Some((now, saved, choice)) = update.unwrap_or_else(|| Some((None, (None, None), Err(timed_out())))) else {
            return false;
        };
        self.stamp = now;
        let edited = self.saved != saved;
        self.saved = saved;
        let changed = match (&self.choice, &choice) {
            (Ok(before), Ok(after)) => before != after,
            (Err(before), Err(after)) => before.engine_error() != after.engine_error(),
            _ => true,
        };
        self.choice = choice;
        edited || changed
    }
}

/// The app's settings, for the format it uses for each app (decision 0042):
/// none yet means nothing is chosen, and settings that cannot be used as they
/// are stop the command with their reason, never falling back.
pub(crate) fn format_settings() -> Result<settings::Settings, Failure> {
    let (app, path) = crate::settings_backup::settings_file()?;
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

/// Explicit local Zotero opens can proceed when app settings cannot be read.
pub(crate) fn better_bibtex() -> bool {
    crate::bounded(format_settings)
        .and_then(Result::ok)
        .and_then(|settings| settings.device.zotero_better_bibtex)
        .unwrap_or(true)
}

fn read(app: &'static str, path: &Path, allow_saved: bool) -> Result<AppLibraries, Failure> {
    let loaded = settings::load(path);
    if loaded.primary_read == PrimaryRead::Missing && loaded.problem.is_none() && !loaded.from_backup {
        return Err(missing());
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
    let choice = match settings.chosen() {
        Some(LibrarySetting::Bibtex(file)) if !file.is_absolute() => {
            return Err(Failure::new(
                ErrorCode::BadInput,
                cli("cli-app-library-relative", &[("app", app)]),
            ));
        }
        Some(source) => AppChoice::Linked(source.clone()),
        None if allow_saved && settings::has_saved_records(path)? => AppChoice::Saved,
        None => {
            return Err(Failure::explained(
                unchosen(),
                cli("cli-app-library-unchosen", &[("app", app)]),
            ));
        }
    };
    Ok(AppLibraries {
        app,
        choice,
        profile: settings.device.zotero_profile.clone(),
        better_bibtex: settings.device.zotero_better_bibtex.unwrap_or(true),
    })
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

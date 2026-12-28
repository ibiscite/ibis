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
use ibis_engine::{Cancellation, Engine};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What the app chose, and where that choice was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppLibraries {
    pub app: &'static str,
    pub choice: LibrarySetting,
    pub profile: Option<String>,
    pub better_bibtex: bool,
}

/// Source choices from a single settings read, an explicit request, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Selection {
    pub chosen: Option<LibrarySetting>,
    pub files: Vec<PathBuf>,
    pub adapters: Vec<String>,
    pub adapter_directory: Option<PathBuf>,
    pub zotero: Vec<ZoteroLibrary>,
    pub zotero_profile: Option<String>,
    pub zotero_web: Vec<WebLibrary>,
    /// Use kept Zotero copies only, including libraries named on the command line.
    pub kept_web: bool,
    pub better_bibtex: Option<bool>,
}

impl Selection {
    pub fn open(&self, engine: &Engine, cancel: &Cancellation) -> Result<(), EngineError> {
        let configured = engine
            .clone()
            .with_zotero_better_bibtex(self.better_bibtex.unwrap_or(true));
        if self.kept_web {
            if let Some(LibrarySetting::ZoteroWeb(web)) = &self.chosen {
                // The chosen set already includes any explicitly named groups.
                return configured.open_kept_zotero_web(web.libraries(), cancel);
            }
            if !self.zotero_web.is_empty() {
                configured.open_kept_zotero_web(&self.zotero_web, cancel)?;
            }
        }
        configured.open_chosen(self.chosen.as_ref(), self.zotero_profile.as_deref(), cancel)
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

pub(crate) fn load() -> Result<AppLibraries, Failure> {
    let (app, path) = crate::settings_backup::settings_file().map_err(|_| missing())?;
    crate::bounded(move || read(app, &path)).unwrap_or_else(|| Err(timed_out()))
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
    stamp: Option<(Option<Stamp>, Option<Stamp>)>,
    pub choice: Result<AppLibraries, Failure>,
    /// The chosen file as it was at the last request.
    chosen: Option<Stamp>,
}

impl Watch {
    pub fn new() -> Self {
        let mut watch = Self {
            file: crate::settings_backup::settings_file().ok(),
            stamp: None,
            choice: Err(missing()),
            chosen: None,
        };
        watch.refresh();
        watch
    }

    pub fn refresh(&mut self) -> bool {
        let Some((app, path)) = self.file.clone() else {
            return false;
        };
        let before = self.stamp.clone();
        let source = self.choice.as_ref().ok().map(|app| app.choice.clone());
        let previous = self.chosen.clone();
        let update = crate::bounded(move || {
            let file = |source| match source {
                Some(LibrarySetting::Bibtex(path)) => stamp(&path).flatten(),
                // Its kept copy changes when the person fetches it again.
                Some(LibrarySetting::SharedBib(bib)) => bib.kept_file().and_then(|path| stamp(&path).flatten()),
                _ => None,
            };
            let now = stamp(&path).and_then(|primary| {
                // When there is no primary, the backup can affect the refusal.
                let backup = if primary.is_none() {
                    stamp(&path.with_extension("json.bak"))?
                } else {
                    None
                };
                Some((primary, backup))
            });
            if now.is_some() && now == before && previous == file(source) {
                return None;
            }
            let choice = read(app, &path);
            let current = file(choice.as_ref().ok().map(|app| app.choice.clone()));
            Some((now, current, choice))
        });
        let Some((now, current, choice)) = update.unwrap_or_else(|| Some((None, None, Err(timed_out())))) else {
            return false;
        };
        self.stamp = now;
        let edited = self.chosen != current;
        self.chosen = current;
        let changed = match (&self.choice, &choice) {
            (Ok(before), Ok(after)) => before != after,
            (Err(before), Err(after)) => before.engine_error() != after.engine_error(),
            _ => true,
        };
        self.choice = choice;
        edited || changed
    }
}

/// The app's settings, for the format it uses for each app:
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

fn read(app: &'static str, path: &Path) -> Result<AppLibraries, Failure> {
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
        Some(source) => source.clone(),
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

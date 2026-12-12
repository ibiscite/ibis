//! Shared settings backup operations. Reads have a deadline; a requested write
//! finishes before returning. Paths and restore plans remain native.
use ibis_os::file_io::{Admission, Pool, Scope};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use crate::settings::backup;
use crate::settings::{self, PrimaryRead, SettingsError};
pub use backup::{Backup, BackupError, BackupProblem, Note, Plan, described, shown};
use ibis_core::contract::ErrorCode;

const MAX_IN_FLIGHT: usize = 8;
const DEADLINE: Duration = Duration::from_secs(2);

pub fn export_file(path: PathBuf, version: &str) -> Result<String, BackupError> {
    let loaded = within(move || settings::load(&path)).ok_or_else(settings_timeout)?;
    if let Some(problem) = loaded.problem {
        return Err(BackupError::Current(problem));
    }
    if loaded.primary_read == PrimaryRead::Missing && !loaded.from_backup {
        return Err(BackupError::MissingSettings);
    }
    backup::export(&loaded.settings, version)
}

/// Prepare without writing. The caller retains this exact plan until commit.
pub fn prepare(path: PathBuf, source: PathBuf) -> Result<(Backup, Plan), BackupError> {
    let automatic = path.with_extension("json.bak");
    let backup = within(move || {
        let recovery = source == automatic
            || std::fs::canonicalize(&source)
                .is_ok_and(|source| std::fs::canonicalize(&automatic).is_ok_and(|automatic| source == automatic));
        backup::read(&source, recovery)
    })
    .ok_or_else(|| BackupError::Unreadable(io::ErrorKind::TimedOut.into()))??;
    let mut loaded = within(move || settings::load(&path)).ok_or_else(settings_timeout)?;
    if let Some(problem) = loaded
        .problem
        .take_if(|problem| problem.code() == ErrorCode::NewerFormat)
    {
        return Err(BackupError::Current(problem));
    }
    let plan = backup::plan(&loaded.settings, &backup, |library| {
        let library = library.to_path_buf();
        within(move || library.try_exists().unwrap_or(false)).unwrap_or(false)
    })
    .repairing(backup::needs_repair(&loaded));
    Ok((backup, plan))
}

pub fn save(path: &Path, text: &str, replace: bool) -> Result<(), BackupError> {
    backup::save(path, text, replace).map_err(BackupError::NotSaved)
}

fn settings_timeout() -> BackupError {
    BackupError::Current(SettingsError::Unreadable(io::ErrorKind::TimedOut.into()))
}

/// A fixed UI classification: no setting values, file contents or OS payloads.
pub fn problem(error: &BackupError) -> BackupProblem {
    match error {
        BackupError::Current(SettingsError::Busy) | BackupError::Settings(SettingsError::Busy) => BackupProblem::Busy,
        BackupError::MissingSettings | BackupError::Current(_) => BackupProblem::SettingsUnusable,
        BackupError::NotSaved(_) => BackupProblem::NotSaved,
        BackupError::NotDownloaded => BackupProblem::NotDownloaded,
        BackupError::Unreadable(_) => BackupProblem::Unreadable,
        BackupError::NotABackup => BackupProblem::NotABackup,
        BackupError::SettingsFile => BackupProblem::SettingsFile,
        BackupError::NewerFormat(_) => BackupProblem::Newer,
        BackupError::Settings(error) if error.code() == ErrorCode::NewerFormat => BackupProblem::Newer,
        BackupError::Invalid(_) | BackupError::Settings(_) => BackupProblem::Invalid,
        BackupError::Changed => BackupProblem::Changed,
    }
}

pub fn code(error: &BackupError) -> ErrorCode {
    match error {
        BackupError::MissingSettings => ErrorCode::NotFound,
        BackupError::Unreadable(error) if error.kind() == io::ErrorKind::NotFound => ErrorCode::NotFound,
        BackupError::NotSaved(error) if error.kind() == io::ErrorKind::AlreadyExists => ErrorCode::Usage,
        BackupError::Current(error) => error.code(),
        BackupError::Invalid("the backup would be larger than 1 MiB") => ErrorCode::ResourceLimit,
        _ => match problem(error) {
            BackupProblem::Newer => ErrorCode::NewerFormat,
            BackupProblem::NotABackup | BackupProblem::SettingsFile | BackupProblem::Invalid => ErrorCode::BadInput,
            _ => ErrorCode::SourceUnavailable,
        },
    }
}

pub fn message(error: &BackupError) -> String {
    use crate::catalogue::say;
    let sentence = match error {
        BackupError::Current(SettingsError::Busy) | BackupError::Settings(SettingsError::Busy) => {
            format!("{}.", settings_message(&SettingsError::Busy))
        }
        BackupError::MissingSettings => say(None, "settings-backup-no-settings", &[]),
        BackupError::Current(error) => {
            let id = if error.code() == ErrorCode::NewerFormat {
                "settings-backup-current-newer"
            } else {
                "settings-backup-current-repair"
            };
            say(None, id, &[("reason", &settings_message(error))])
        }
        BackupError::NotSaved(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            say(None, "settings-backup-exists", &[])
        }
        BackupError::NotSaved(_) => say(None, "settings-backup-not-saved", &[]),
        BackupError::NotDownloaded => {
            let platform = serde_json::to_value(crate::SYSTEM).ok();
            let platform = platform.as_ref().and_then(serde_json::Value::as_str).unwrap_or("other");
            say(None, "settings-backup-not-downloaded", &[("platform", platform)])
        }
        BackupError::Unreadable(error) if error.kind() == io::ErrorKind::NotFound => {
            say(None, "settings-backup-no-file", &[])
        }
        BackupError::Unreadable(_) => say(None, "settings-backup-unreadable", &[]),
        BackupError::NotABackup => say(None, "settings-backup-not-a-backup", &[]),
        BackupError::SettingsFile => say(None, "settings-backup-settings-file", &[]),
        BackupError::Invalid(reason) => say(None, "settings-backup-invalid", &[("reason", reason)]),
        BackupError::Changed => say(None, "settings-backup-changed", &[]),
        _ if problem(error) == BackupProblem::Newer => say(None, "settings-backup-newer", &[]),
        BackupError::Settings(SettingsError::InvalidZoteroLibraryEntry { position }) => say(
            None,
            "settings-backup-zotero-entry",
            &[("position", &position.to_string())],
        ),
        _ => say(None, "settings-backup-settings-invalid", &[]),
    };
    format!(
        "{sentence} {}",
        crate::catalogue::say(None, "settings-backup-unchanged", &[])
    )
}

/// Settings errors can contain user-entered values or OS details. Only these
/// fixed descriptions reach diagnostics or messages about failed saves.
pub fn settings_problem(problem: &SettingsError) -> String {
    use crate::catalogue::say;
    let id = match problem {
        SettingsError::Changed => "settings-error-changed",
        SettingsError::Busy => "settings-error-busy",
        SettingsError::Unreadable(_) => "settings-error-unreadable",
        SettingsError::Invalid(_) => "settings-error-invalid",
        SettingsError::InvalidZoteroLibraryEntry { .. } => "settings-error-zotero-entry",
        SettingsError::NewerVersion(_) => "settings-error-newer",
        SettingsError::Backup(error) => match error.as_ref() {
            SettingsError::NewerVersion(_) => "settings-error-backup-newer",
            SettingsError::Invalid(_) | SettingsError::InvalidZoteroLibraryEntry { .. } => {
                "settings-error-backup-invalid"
            }
            _ => "settings-error-backup-unreadable",
        },
    };
    say(None, id, &[])
}

/// Interface and failed-save text may include a typed position, never raw
/// serde or operating-system details. Diagnostics keep the fixed description.
pub fn settings_message(problem: &SettingsError) -> String {
    use crate::catalogue::say;
    match problem {
        SettingsError::Busy => say(None, "settings-error-busy-retry", &[]),
        SettingsError::InvalidZoteroLibraryEntry { position } => say(
            None,
            "settings-error-zotero-entry-at",
            &[("position", &position.to_string())],
        ),
        SettingsError::Backup(error) => settings_message(error).replacen("settings.json", "settings.json.bak", 1),
        _ => settings_problem(problem),
    }
}

/// Run read-only file work for at most two seconds. At most eight calls run
/// at once: a stalled call keeps its place until it finishes, bounding retries.
pub fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    static POOL: OnceLock<Pool> = OnceLock::new();
    bounded(POOL.get_or_init(|| Pool::new(MAX_IN_FLIGHT, 0)), work)
}

fn bounded<T: Send + 'static>(pool: &Pool, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    pool.run(&Scope::new(&|| false, DEADLINE), Admission::Immediate, work)
        .ok()
}

//! `ibis settings export|import`: back up the Ibis app's settings and restore
//! them on this computer or another one (#1561). The rules are the engine's
//! (`ibis_engine::settings_backup`); this module only finds the app's settings
//! file and words the result. Paste approvals are never read or written.

use std::path::{Path, PathBuf};

use clap::ArgMatches;
use ibis_core::contract::ErrorCode;
use ibis_core::destination::System;
use ibis_engine::DispatchResult;
use ibis_engine::settings_backup::{self as backup, Backup, BackupError, Note};
use serde_json::{Value, json};

use crate::{Failure, human::cli};

pub(crate) fn command() -> clap::Command {
    use clap::{Arg, ArgAction, Command};
    let key = Arg::new("key")
        .required(true)
        .help("The key shown in the setting's help, such as row_year");
    Command::new("settings")
        .about("Back up the Ibis app's settings, or restore them on this or another computer")
        .subcommand_required(true)
        .subcommand(
            Command::new("get")
                .about("Read a setting by its settings-file key")
                .arg(key.clone()),
        )
        .subcommand(
            Command::new("set")
                .about("Set a preference by its settings-file key")
                .arg(key)
                .arg(
                    Arg::new("value")
                        .required(true)
                        .help("A value such as true, compact, null or a JSON list"),
                ),
        )
        .arg_required_else_help(true)
        .subcommand(
            Command::new("export")
                .about("Write a backup of the app's settings, without paste approvals or window places")
                .arg(
                    Arg::new("output")
                        .value_name("FILE")
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("The backup file to write; without one, or with -, the backup goes to stdout"),
                )
                .arg(
                    Arg::new("force")
                        .long("force")
                        .action(ArgAction::SetTrue)
                        .help("Replace FILE if it exists"),
                ),
        )
        .subcommand(
            Command::new("import")
                .about("Restore a backup into the app's settings, keeping the replaced settings as settings.json.bak")
                .arg(
                    Arg::new("backup")
                        .value_name("FILE")
                        .required(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("The backup file to restore"),
                )
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue)
                        .help("Show what would change and change nothing"),
                ),
        )
}

/// The app's settings file, and the app's name for messages.
pub(crate) fn settings_file() -> Result<(&'static str, PathBuf), Failure> {
    let directory = ibis_engine::identity::config_dir()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, cli("cli-settings-no-folder", &[])))?;
    Ok((
        ibis_engine::settings::APP,
        directory.join(ibis_engine::settings::PROFILE).join("settings.json"),
    ))
}

pub(crate) fn run(matches: &ArgMatches, backend: &crate::headless::Backend<'_>) -> Result<DispatchResult, Failure> {
    match matches.subcommand() {
        Some(("export", args)) => export(args),
        Some(("import", args)) => import(args, backend),
        Some(("get" | "set", args)) => setting_value(args),
        _ => Err(Failure::from(ibis_core::contract::EngineError::new(ErrorCode::Usage))),
    }
}

fn setting_value(args: &ArgMatches) -> Result<DispatchResult, Failure> {
    let (_, path) = settings_file()?;
    let key = args
        .get_one::<String>("key")
        .ok_or_else(|| Failure::from(ibis_core::contract::EngineError::new(ErrorCode::BadInput)))?;
    let owner = ibis_engine::settings::Owner::open(path);
    use ibis_engine::settings::native::{get_key, set_key};
    let unknown = |error| Failure::explained(error, cli("cli-settings-key-unknown", &[("key", key)]));
    if let Some(text) = args.try_get_one::<String>("value").ok().flatten() {
        let value = serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.clone()));
        // A grant key is set but never read back by key, so it is known by its shape.
        set_key(&owner, key, value).map_err(|error| {
            if key == "recent_citations" && text == "false" && get_key(&owner, key).is_ok_and(|value| value == false) {
                Failure::explained(error, ibis_engine::recents::clear_failure(true))
            } else if key == "university_domain" {
                Failure::explained(error, cli("university-help", &[]))
            } else if error.reason == Some(ibis_core::contract::ErrorReason::LabCatalogueMissing) {
                Failure::from(error)
            } else if key.starts_with("ai_grants.") || get_key(&owner, key).is_ok() {
                Failure::explained(
                    error,
                    cli("cli-settings-value-invalid", &[("key", key), ("value", text)]),
                )
            } else {
                unknown(error)
            }
        })?;
    }
    let value = get_key(&owner, key).map_err(unknown)?;
    let text = if key == "university_library" {
        let message = if value["off"] == true {
            cli("university-off", &[])
        } else if let (Some(name), Some(token)) = (value["suggestion"].as_str(), value["confirm"].as_str()) {
            if value["confirmed"] == true {
                format!("{name} · {}", cli("university-confirmed", &[]))
            } else {
                format!(
                    "{name} · {}\nibis settings set university_library {token}\nibis settings set university_library off",
                    cli("university-ask", &[])
                )
            }
        } else {
            format!(
                "{}\nibis settings set university_domain DOMAIN",
                cli("university-help", &[])
            )
        };
        format!("{message}\n")
    } else {
        format!("{}\n", value.as_str().map_or_else(|| value.to_string(), str::to_owned))
    };
    Ok(crate::success(json!({"key": key, "value": value}), Some(text)))
}

fn export(args: &ArgMatches) -> Result<DispatchResult, Failure> {
    let (app, path) = settings_file()?;
    let text = backup::export_file(path, ibis_core::VERSION).map_err(|error| backup_failure(&error))?;
    let destination = args.get_one::<PathBuf>("output").filter(|path| path.as_os_str() != "-");
    let Some(destination) = destination.cloned() else {
        let data: Value = serde_json::from_str(&text).unwrap_or_default();
        return Ok(crate::success(json!({"app": app, "backup": data}), Some(text)));
    };
    let force = args.get_flag("force");
    // A write the person asked for runs to the end, so the result reported is
    // the one on disk.
    backup::save(&destination, &text, force).map_err(|error| backup_failure(&error))?;
    let name = file_name(&destination);
    Ok(crate::success(
        json!({"app": app, "written": name}),
        Some(format!(
            "{}\n",
            cli("cli-settings-exported", &[("app", app), ("name", &name)])
        )),
    ))
}

fn import(args: &ArgMatches, backend: &crate::headless::Backend<'_>) -> Result<DispatchResult, Failure> {
    let (app, path) = settings_file()?;
    let chosen = args
        .get_one::<PathBuf>("backup")
        .cloned()
        .ok_or_else(|| Failure::from(ibis_core::contract::EngineError::new(ErrorCode::Usage)))?;
    let (backup, plan) = backup::prepare(path.clone(), chosen.clone()).map_err(|error| backup_failure(&error))?;
    let dry_run = args.get_flag("dry-run");
    let restored = !dry_run && !plan.is_empty();
    // Through the one settings owner, in turn with any other change.
    let backed_up = restored
        && match backend.restore(path.clone(), &plan) {
            // Ibis can stop after the settings are back and before it says so.
            Err(_) if backup::prepare(path.clone(), chosen).is_ok_and(|(_, left)| left.is_empty()) => {
                ibis_engine::recents::clear_disabled(&path).map_err(|_| {
                    Failure::explained(
                        ErrorCode::SourceUnavailable.into(),
                        ibis_engine::recents::clear_failure(!plan.restored.portable.recent_citations()),
                    )
                })?;
                true
            }
            answer => answer?,
        };
    let changes: Vec<_> = plan.changes.iter().map(backup::shown).collect();
    let data = json!({
        "app": app,
        "made_on": backup.made_on,
        "made_by": backup.made_by,
        "changes": changes,
        "notes": plan.notes,
        "restored": restored,
    });
    Ok(crate::success(
        data,
        Some(import_text(app, &backup, &plan, dry_run, backed_up)),
    ))
}

fn import_text(app: &str, backup: &Backup, plan: &backup::Plan, dry_run: bool, backed_up: bool) -> String {
    let made = cli(
        "cli-settings-backup-made",
        &[("system", system_label(backup.made_on)), ("version", &backup.made_by)],
    );
    if plan.is_empty() {
        return format!(
            "{}\n",
            cli("cli-settings-unchanged", &[("app", app), ("backup", &made)])
        );
    }
    let mut text = if dry_run {
        format!(
            "{}\n",
            cli("cli-settings-would-restore", &[("app", app), ("backup", &made)])
        )
    } else {
        format!("{}\n", cli("cli-settings-restored", &[("app", app), ("backup", &made)]))
    };
    for change in plan.changes.iter().map(backup::described) {
        text.push_str(&format!("  {}: {} → {}\n", change.setting, change.from, change.to));
    }
    for note in &plan.notes {
        let id = match note {
            Note::LibraryNotFound => "cli-settings-library-not-found",
            Note::ShortcutKept => "cli-settings-shortcut-kept",
            Note::RepairsSettings => "cli-settings-repairs-settings",
        };
        text.push_str(&cli(id, &[]));
        text.push('\n');
    }
    if backed_up {
        text.push_str(&cli("cli-settings-replaced-backup", &[]));
        text.push('\n');
    }
    text.push_str(&cli(
        if dry_run {
            "cli-settings-dry-run"
        } else {
            "cli-settings-restored-next"
        },
        &[],
    ));
    text.push('\n');
    text
}

/// Only the file's name: messages never carry private folders.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| "the backup".into(), |name| name.to_string_lossy().into_owned())
}

fn system_label(system: System) -> &'static str {
    match system {
        System::Macos => "macOS",
        System::Windows => "Windows",
        System::Linux => "Linux",
        System::Web => "the web",
    }
}

pub(super) fn backup_failure(error: &BackupError) -> Failure {
    Failure::new(backup::code(error), backup::message(error))
}

/// Fixed native write failures, without OS errors or settings text on the socket.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum SaveProblem {
    Changed,
    Busy,
    Unreadable,
    Invalid,
    ZoteroEntry(usize),
    Newer(u32),
    Backup(Box<Self>),
}

impl From<ibis_engine::settings::SettingsError> for SaveProblem {
    fn from(error: ibis_engine::settings::SettingsError) -> Self {
        use ibis_engine::settings::SettingsError::*;
        match error {
            Changed => Self::Changed,
            Busy => Self::Busy,
            Unreadable(_) => Self::Unreadable,
            Invalid(_) => Self::Invalid,
            InvalidZoteroLibraryEntry { position } => Self::ZoteroEntry(position),
            NewerVersion(version) => Self::Newer(version),
            Backup(problem) => Self::Backup(Box::new((*problem).into())),
        }
    }
}

impl From<SaveProblem> for ibis_engine::settings::SettingsError {
    fn from(error: SaveProblem) -> Self {
        match error {
            SaveProblem::Changed => Self::Changed,
            SaveProblem::Busy => Self::Busy,
            SaveProblem::Unreadable => Self::Unreadable(std::io::Error::from(std::io::ErrorKind::Other)),
            SaveProblem::Invalid => Self::Invalid(String::new()),
            SaveProblem::ZoteroEntry(position) => Self::InvalidZoteroLibraryEntry { position },
            SaveProblem::Newer(version) => Self::NewerVersion(version),
            SaveProblem::Backup(problem) => Self::Backup(Box::new((*problem).into())),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum RestoreProblem {
    Current(SaveProblem),
    Settings(SaveProblem),
    Changed,
}

impl From<BackupError> for RestoreProblem {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::Current(error) => Self::Current(error.into()),
            BackupError::Settings(error) => Self::Settings(error.into()),
            BackupError::Changed => Self::Changed,
            _ => Self::Settings(SaveProblem::Invalid),
        }
    }
}

impl From<RestoreProblem> for BackupError {
    fn from(error: RestoreProblem) -> Self {
        match error {
            RestoreProblem::Current(error) => Self::Current(error.into()),
            RestoreProblem::Settings(error) => Self::Settings(error.into()),
            RestoreProblem::Changed => Self::Changed,
        }
    }
}

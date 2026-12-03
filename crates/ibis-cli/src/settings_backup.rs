//! `ibis settings export|import`: back up the Ibis app's settings and restore
//! them on this computer or another one (#1561). The rules are the engine's
//! (`ibis_engine::settings_backup`); this module only finds the app's settings
//! file and words the result. Paste approvals are never read or written.

use std::fs;
use std::path::{Path, PathBuf};

use clap::ArgMatches;
use ibis_core::contract::{ErrorCode, ExitCode};
use ibis_core::destination::System;
use ibis_engine::DispatchResult;
use ibis_engine::settings_backup::{self as backup, Backup, BackupError, Note};
use serde_json::{Value, json};

use crate::{Failure, app_libraries, bounded, human::cli};

pub(crate) fn command() -> clap::Command {
    use clap::{Arg, ArgAction, Command};
    let nightly = Arg::new("nightly")
        .long("nightly")
        .action(ArgAction::SetTrue)
        .help("Use Ibis Nightly's settings instead of the stable app's");
    Command::new("settings")
        .about("Back up the Ibis app's settings, or restore them on this or another computer")
        .subcommand_required(true)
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
                )
                .arg(nightly.clone()),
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
                )
                .arg(nightly),
        )
}

/// The settings file a command uses: Nightly's when asked; otherwise the
/// stable app's, or Nightly's when only Nightly has settings here.
pub(crate) fn settings_file(nightly: bool) -> Result<(&'static str, PathBuf), Failure> {
    let stable = profile_file(false)?;
    let night = profile_file(true)?;
    if nightly {
        return Ok(night);
    }
    let present = |path: &Path| {
        fs::symlink_metadata(path).is_ok() || fs::symlink_metadata(path.with_extension("json.bak")).is_ok()
    };
    let (stable_path, night_path) = (stable.1.clone(), night.1.clone());
    // A stalled settings folder is reported after the deadline, never taken as absent.
    let only_nightly = bounded(move || !present(&stable_path) && present(&night_path))
        .ok_or_else(|| Failure::new(ErrorCode::SourceUnavailable, cli("cli-settings-folder-timeout", &[])))?;
    Ok(if only_nightly { night } else { stable })
}

pub(super) fn profile_file(nightly: bool) -> Result<(&'static str, PathBuf), Failure> {
    let directory = ibis_engine::identity::config_dir()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, cli("cli-settings-no-folder", &[])))?;
    let (identifier, app) = if nightly {
        app_libraries::NIGHTLY_PROFILE
    } else {
        app_libraries::STABLE_PROFILE
    };
    Ok((app, directory.join(identifier).join("settings.json")))
}

pub(super) fn is_nightly(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name == app_libraries::NIGHTLY_PROFILE.0)
}

pub(crate) fn run(matches: &ArgMatches, backend: &crate::headless::Backend<'_>) -> Result<DispatchResult, Failure> {
    match matches.subcommand() {
        Some(("export", args)) => export(args),
        Some(("import", args)) => import(args, backend),
        _ => Err(Failure::new(ErrorCode::Usage, cli("cli-settings-action-needed", &[]))),
    }
}

fn export(args: &ArgMatches) -> Result<DispatchResult, Failure> {
    let (app, path) = settings_file(args.get_flag("nightly"))?;
    let text = backup::export_file(path, ibis_core::VERSION).map_err(|error| backup_failure(&error))?;
    let destination = args.get_one::<PathBuf>("output").filter(|path| path.as_os_str() != "-");
    let Some(destination) = destination.cloned() else {
        let data: Value = serde_json::from_str(&text).unwrap_or_default();
        return Ok(result(json!({"app": app, "backup": data}), Some(text)));
    };
    let force = args.get_flag("force");
    // A write the person asked for runs to the end, so the result reported is
    // the one on disk.
    backup::save(&destination, &text, force).map_err(|error| backup_failure(&error))?;
    let name = file_name(&destination);
    Ok(result(
        json!({"app": app, "written": name}),
        Some(format!(
            "{}\n",
            cli("cli-settings-exported", &[("app", app), ("name", &name)])
        )),
    ))
}

fn import(args: &ArgMatches, backend: &crate::headless::Backend<'_>) -> Result<DispatchResult, Failure> {
    let nightly = args.get_flag("nightly");
    let (app, path) = settings_file(nightly)?;
    let chosen = args
        .get_one::<PathBuf>("backup")
        .cloned()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, cli("cli-settings-backup-needed", &[])))?;
    let (backup, plan) = backup::prepare(path.clone(), chosen).map_err(|error| backup_failure(&error))?;
    let dry_run = args.get_flag("dry-run");
    if !dry_run && !plan.is_empty() {
        // Through the one settings owner, in turn with any other change (decision 0040).
        backend.restore(path, &plan)?;
    }
    let restored = !dry_run && !plan.is_empty();
    let changes: Vec<_> = plan.changes.iter().map(backup::shown).collect();
    let data = json!({
        "app": app,
        "made_on": backup.made_on,
        "made_by": backup.made_by,
        "changes": changes,
        "notes": plan.notes,
        "restored": restored,
    });
    Ok(result(data, Some(import_text(app, &backup, &plan, dry_run))))
}

fn import_text(app: &str, backup: &Backup, plan: &backup::Plan, dry_run: bool) -> String {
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
    for change in plan.changes.iter().map(backup::shown) {
        text.push_str(&format!(
            "  {}: {} → {}\n",
            setting_label(&change.setting),
            value_label(&change.setting, change.from.as_ref()),
            value_label(&change.setting, change.to.as_ref())
        ));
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

fn result(data: Value, text: Option<String>) -> DispatchResult {
    DispatchResult {
        data,
        text,
        source_findings: false,
        exit_code: ExitCode::Ok,
    }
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

fn setting_label(setting: &str) -> String {
    let label = match setting {
        "library" => "Library",
        "output" => "Default format",
        "density" => "Row density",
        "larger_text" => "Larger text",
        "paste" => "Enter pastes",
        "give_back_clipboard" => "Restore the clipboard after pasting",
        "menu_bar" => "Menu bar item",
        "recent_citations" => "Recent citations",
        "small_surprises" => "Small surprises",
        "search_glyph" => {
            let id =
                ibis_engine::settings::declaration::label_id(ibis_core::contract::settings::Preference::SearchGlyph);
            return ibis_engine::catalogue::text_in(ibis_core::contract::Language::English, id, None, &[])
                .unwrap_or_else(|| id.into());
        }
        "appearance" => "Appearance",
        "accent" => "Accent colour",
        _ => {
            return match setting.strip_prefix("shortcut.") {
                Some("macos") => "Opening shortcut on macOS".into(),
                Some("windows") => "Opening shortcut on Windows".into(),
                Some("linux") => "Opening shortcut on Linux".into(),
                _ => setting.to_owned(),
            };
        }
    };
    label.into()
}

fn value_label(setting: &str, value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "default".into(),
        Some(Value::Bool(true)) => "on".into(),
        Some(Value::Bool(false)) => "off".into(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(library)) if setting == "library" => match (library.get("bibtex"), library.get("zotero")) {
            (Some(Value::String(name)), _) => name.clone(),
            (_, Some(Value::Array(libraries))) => format!("{} Zotero libraries", libraries.len()),
            (_, Some(Value::String(_))) => "Zotero, My Library".into(),
            (_, Some(group)) => format!("Zotero group {}", group.get("group").unwrap_or(&Value::Null)),
            _ => "set".into(),
        },
        Some(other) => other.to_string(),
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

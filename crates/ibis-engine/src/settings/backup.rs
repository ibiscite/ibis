//! A settings backup to restore on this computer or another one (#1561).
//!
//! The backup is the settings file without what belongs to one computer, with
//! a marker, the system it was made on and the Ibis version that made it:
//!
//! ```json
//! {
//!   "ibis_settings_backup": 1,
//!   "made_by": "0.2.8",
//!   "made_on": "macos",
//!   "settings": { "schema_version": 2, "shortcut": { "macos": "Control+Command+R" } }
//! }
//! ```
//!
//! Restoring checks the whole file before anything changes, shows what will
//! change, refuses if the settings changed since that preview and saves through
//! the same atomic write as every other change, so the settings it replaces
//! become `settings.json.bak`. Paste approvals live in `apps.json` and are never
//! read or written here, so a backup cannot grant paste.

use super::declaration::Platform;
use crate::app_context::system_name;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Map, Value};
use thiserror::Error;

use super::{
    LibrarySetting, MAX_SETTINGS_BYTES, Portable, PrimaryRead, SCHEMA_VERSION, Settings, SettingsError, Shortcuts,
};
use ibis_core::contract::Fingerprint;
use ibis_core::destination::System;

/// Version of the backup format this build reads and writes.
pub const FORMAT: u64 = 1;
const MARKER: &str = "ibis_settings_backup";

/// A backup read and checked whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    /// The system the backup was made on.
    pub made_on: System,
    /// The version of Ibis that made it, as it wrote it.
    pub made_by: String,
    /// Only choices that travel; device settings and unknown fields stay local.
    pub settings: Portable,
    /// The computer that kept this copy in a backup folder, and when.
    pub origin: Option<Origin>,
    /// The identity of the exact bytes checked by the reader.
    pub fingerprint: Fingerprint,
}

/// Which computer saved a backup folder's copy, and when. The id is a random
/// one this computer made; it names nothing about the person or the machine.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Origin {
    pub computer: String,
    /// Seconds since 1970.
    pub saved_at: u64,
}

/// Why a backup or restore did not happen; the Settings window words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BackupProblem {
    NotDownloaded,
    Unreadable,
    NotABackup,
    SettingsFile,
    Newer,
    Invalid,
    /// This computer's settings are damaged, from a newer Ibis or unreadable.
    SettingsUnusable,
    /// Another Ibis process holds the settings writer lock.
    Busy,
    /// The settings changed, or another backup was chosen, after the preview.
    Changed,
    NotSaved,
}

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("there are no settings on this computer yet")]
    MissingSettings,
    /// This computer's settings, distinct from untrusted backup contents.
    #[error(transparent)]
    Current(SettingsError),
    #[error("the backup could not be saved: {0}")]
    NotSaved(#[source] io::Error),
    /// A cloud placeholder: reading it would wait for a download.
    #[error("the backup is not downloaded to this computer yet")]
    NotDownloaded,
    #[error("the backup could not be read: {0}")]
    Unreadable(#[source] io::Error),
    #[error("this file is not an Ibis settings backup")]
    NotABackup,
    /// The live settings file was chosen in place of a backup.
    #[error("this is an Ibis settings file, not a backup")]
    SettingsFile,
    #[error("the backup was made by a newer version of Ibis (backup format {0})")]
    NewerFormat(u64),
    /// A broken backup; the reason never holds a setting's value.
    #[error("the backup is not valid: {0}")]
    Invalid(&'static str),
    /// The settings inside the backup, or this computer's, could not be used.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error("the settings changed since this restore was shown; look at the changes again")]
    Changed,
}

/// The settings a backup holds: everything portable except online choices.
pub(crate) fn kept(settings: &Settings) -> super::Portable {
    let mut portable = settings.portable.clone();
    portable.online_actions = None;
    portable.online_services = None;
    portable.unpaywall_email = None;
    portable
}

/// The backup text for `settings`, made by Ibis `version` on this system.
pub fn export(settings: &Settings, version: &str) -> Result<String, BackupError> {
    export_from(settings, version, None)
}

/// The backup text, saying which computer kept it in a backup folder.
pub fn export_from(settings: &Settings, version: &str, origin: Option<&Origin>) -> Result<String, BackupError> {
    let portable = kept(settings);
    let mut backup = serde_json::json!({
        MARKER: FORMAT,
        "made_by": version,
        "made_on": crate::SYSTEM,
        "settings": portable,
    });
    if let Some(origin) = origin {
        backup["kept_by"] = serde_json::json!(origin);
    }
    let text =
        serde_json::to_string_pretty(&backup).map_err(|_| BackupError::Invalid("the backup could not be written"))?;
    if text.len() as u64 >= MAX_SETTINGS_BYTES {
        return Err(BackupError::Invalid("the backup would be larger than 1 MiB"));
    }
    Ok(format!("{text}\n"))
}

/// Write a backup to `path`: the whole file is flushed under a temporary name
/// first, so an interrupted write never leaves half a backup under that name.
/// Without `replace`, a file already at `path`, even one that appears during
/// the write, is never replaced and the error is `AlreadyExists`. On a drive
/// without hard links that guarantee comes from creating `path` directly, and
/// a failed write there removes the file it created.
pub fn save(path: &Path, text: &str, replace: bool) -> io::Result<()> {
    if !replace && fs::symlink_metadata(path).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let file = ibis_os::atomic_file::AtomicFile::new(path, text.as_bytes())?;
    if replace { file.replace() } else { file.create() }
}

/// A change as previews show it: a bibliography by its file name only, so
/// no private folder is shown or logged.
pub fn shown(change: &Change) -> Change {
    let shown = |value: &Option<Value>| match value {
        Some(Value::Object(library)) if change.setting == "library" => match library.get("bibtex") {
            Some(Value::String(path)) => {
                let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
                Some(serde_json::json!({ "bibtex": name }))
            }
            _ => Some(Value::Object(library.clone())),
        },
        other => other.clone(),
    };
    Change {
        setting: change.setting.clone(),
        from: shown(&change.from),
        to: shown(&change.to),
    }
}

/// A change in the words Settings uses: the label of the row it belongs to,
/// and each value as that row shows it. Settings, the CLI and every app's
/// review list read these, never the file's keys or JSON.
pub fn described(change: &Change) -> ibis_core::contract::settings::SettingsFolderChange {
    let change = shown(change);
    ibis_core::contract::settings::SettingsFolderChange {
        setting: setting_words(Platform::HERE, &change.setting),
        from: value_words(&change.setting, change.from.as_ref()),
        to: value_words(&change.setting, change.to.as_ref()),
    }
}

fn say(id: &str) -> String {
    crate::catalogue::say(None, id, &[])
}

fn preference(setting: &str) -> Option<ibis_core::contract::settings::Preference> {
    ibis_core::contract::settings::Preference::ALL
        .iter()
        .copied()
        .find(|preference| preference.file_key() == setting)
}

/// `shortcut.SYSTEM` and `keys.COMMAND.SYSTEM`: the key without its system, and the system.
fn per_system(setting: &str) -> Option<(String, System)> {
    let (key, system) = setting.rsplit_once('.')?;
    let system = serde_json::from_value(Value::String(system.to_owned())).ok()?;
    (key == "shortcut" || key.starts_with("keys.")).then(|| (key.to_owned(), system))
}

fn setting_words(platform: Platform, setting: &str) -> String {
    if let Some(preference) = preference(setting) {
        return say(super::declaration::label_id(preference));
    }
    if let Some(label) = super::declaration::key_label(platform, setting) {
        return say(label);
    }
    if let Some((key, system)) = per_system(setting) {
        let here = format!("{key}.{}", platform.id());
        if let Some(label) = super::declaration::key_label(platform, &here).or_else(|| {
            serde_json::from_value(Value::String(key.strip_prefix("keys.")?.into()))
                .ok()
                .map(crate::keys::label_id)
        }) {
            return crate::catalogue::say(
                None,
                "settings-backup-on-system",
                &[("setting", &say(label)), ("system", system_name(system))],
            );
        }
    }
    setting.to_owned()
}

fn format_words(id: &str) -> String {
    crate::outputs::find(id).map_or_else(|| id.to_owned(), |entry| super::native::format_option(&entry).label)
}

fn value_words(setting: &str, value: Option<&Value>) -> String {
    let value = value.filter(|value| !value.is_null());
    if let Some(words) =
        preference(setting).and_then(|preference| super::declaration::value_words(Platform::HERE, preference, value))
    {
        return words;
    }
    let Some(value) = value else {
        return say(match setting {
            "output" | "key_output" => "settings-format-default",
            "citation_locale" => "settings-citation-style-default",
            _ => "settings-backup-default",
        });
    };
    match (setting, value) {
        ("library", Value::Object(library)) => match library.keys().next().map(String::as_str) {
            Some("bibtex") => library
                .get("bibtex")
                .and_then(Value::as_str)
                .map_or_else(String::new, str::to_owned),
            Some("zotero") => "Zotero".to_owned(),
            Some("zotero-web") => "zotero.org".to_owned(),
            Some("shared-bib") => library
                .get("shared-bib")
                .and_then(Value::as_str)
                .and_then(|address| address.parse::<super::SharedBib>().ok())
                .map_or_else(|| say("settings-shared-bib"), |bib| bib.name()),
            _ => say("settings-backup-default"),
        },
        ("output" | "key_output", Value::String(id)) => format_words(id),
        ("pinned_styles", Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(format_words)
            .collect::<Vec<_>>()
            .join(", "),
        ("citation_locale", Value::String(tag)) => ibis_csl::locales()
            .ok()
            .and_then(|locales| locales.into_iter().find(|locale| &locale.tag == tag))
            .map_or_else(|| tag.clone(), |locale| locale.native),
        (_, Value::String(text)) if per_system(setting).is_some() => {
            let system = per_system(setting).map_or(crate::SYSTEM, |(_, system)| system);
            if text.is_empty() {
                say("settings-key-none")
            } else {
                crate::keys::Binding::parse(text).map_or_else(|| text.clone(), |binding| binding.label(system))
            }
        }
        (_, Value::Bool(on)) => say(if *on {
            "settings-backup-on"
        } else {
            "settings-backup-off"
        }),
        (_, Value::String(text)) => text.clone(),
        (_, other) => other.to_string(),
    }
}

/// Read and check a whole backup file, without waiting for a cloud download.
/// Recovery also accepts raw settings, after checking for an exported envelope.
pub fn read(path: &Path, recovery: bool) -> Result<Backup, BackupError> {
    if path.extension().is_some_and(|extension| extension == "icloud") {
        return Err(BackupError::NotDownloaded);
    }
    let metadata = fs::metadata(path).map_err(BackupError::Unreadable)?;
    if placeholder(&metadata) {
        return Err(BackupError::NotDownloaded);
    }
    let bytes = super::read_regular_bytes(path).map_err(BackupError::Unreadable)?;
    let text = String::from_utf8(bytes).map_err(|_| BackupError::Invalid("the backup is not UTF-8 text"))?;
    classify(&text, recovery)
}

/// A file a sync service shows but has not downloaded: macOS marks it dataless,
/// and Windows marks it offline or to be fetched when opened or read.
pub(crate) fn placeholder(metadata: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        metadata.st_flags() & SF_DATALESS != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = metadata;
        false
    }
}

/// Check a whole exported backup's text.
pub fn parse(text: &str) -> Result<Backup, BackupError> {
    classify(text, false)
}

fn classify(text: &str, recovery: bool) -> Result<Backup, BackupError> {
    if text.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(BackupError::Invalid("it is larger than 1 MiB"));
    }
    let Ok(Value::Object(mut backup)) = serde_json::from_str::<Value>(text) else {
        return Err(BackupError::NotABackup);
    };
    let Some(format) = backup.remove(MARKER) else {
        // Any object would parse as settings with unknown fields; a settings
        // file is one that holds at least one setting this build knows.
        let fields = backup.len();
        let settings = super::parse_value(Value::Object(backup));
        if recovery {
            return Ok(Backup {
                made_on: crate::SYSTEM,
                made_by: "unknown".into(),
                settings: settings?.portable,
                origin: None,
                fingerprint: Fingerprint::of_bytes(text.as_bytes()),
            });
        }
        return Err(match settings {
            Ok(settings) if settings.unknown.len() < fields => BackupError::SettingsFile,
            _ => BackupError::NotABackup,
        });
    };
    match format.as_u64() {
        Some(FORMAT) => {}
        Some(newer) if newer > FORMAT => return Err(BackupError::NewerFormat(newer)),
        _ => return Err(BackupError::Invalid("its format is not one Ibis reads")),
    }
    let made_on = backup
        .remove("made_on")
        .and_then(|system| serde_json::from_value::<System>(system).ok())
        .ok_or(BackupError::Invalid("it does not say which system made it"))?;
    let made_by = match backup.remove("made_by") {
        Some(Value::String(version)) if version.len() <= 64 && !version.chars().any(char::is_control) => version,
        _ => return Err(BackupError::Invalid("it does not say which Ibis made it")),
    };
    let origin = match backup.remove("kept_by") {
        None => None,
        Some(origin) => Some(
            serde_json::from_value::<Origin>(origin)
                .ok()
                .filter(|origin| {
                    (1..=64).contains(&origin.computer.len())
                        && origin
                            .computer
                            .chars()
                            .all(|character| character.is_ascii_alphanumeric())
                })
                .ok_or(BackupError::Invalid("it does not say which computer kept it"))?,
        ),
    };
    let Some(Value::Object(mut settings)) = backup.remove("settings") else {
        return Err(BackupError::Invalid("it holds no settings"));
    };
    if !backup.is_empty() {
        return Err(BackupError::Invalid("it has entries Ibis does not know"));
    }
    // A shortcut written as plain text belongs to the system that made the backup.
    if let Some(Value::String(shortcut)) = settings.get("shortcut") {
        let by_system = Map::from_iter([(system_name(made_on).to_owned(), Value::String(shortcut.clone()))]);
        settings.insert("shortcut".into(), Value::Object(by_system));
    }
    // Deserialize only the portable type: local and unknown entries in an
    // imported backup cannot replace this computer's values.
    let settings = super::parse_fields(Value::Object(settings))?;
    Ok(Backup {
        made_on,
        made_by,
        settings,
        origin,
        fingerprint: Fingerprint::of_bytes(text.as_bytes()),
    })
}

/// One setting a restore changes. Values are as the settings file writes them,
/// and `None` means unset (the default). The opening shortcut is one setting
/// per system: `shortcut.macos`, `shortcut.windows` and `shortcut.linux`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub setting: String,
    pub from: Option<Value>,
    pub to: Option<Value>,
}

/// Something the person should know before restoring.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Note {
    /// The backup's bibliography file is not on this computer. It is restored
    /// anyway and found again once the file is there.
    LibraryNotFound,
    /// The backup has no opening shortcut for this system; this computer's is kept.
    ShortcutKept,
    /// This computer's settings file is damaged or missing. Restoring writes
    /// it, even with the same settings, and keeps a damaged file beside it.
    RepairsSettings,
}

/// What a restore would do, worked out from the settings as they are now.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    /// The settings the plan was made from. A restore is refused if they changed.
    pub current: Settings,
    /// The settings after restoring.
    pub restored: Settings,
    pub changes: Vec<Change>,
    pub notes: Vec<Note>,
}

impl Plan {
    /// Bind the review to the exact copy, current settings and resulting changes.
    pub(super) fn identity(&self, copy: &Fingerprint) -> Result<Fingerprint, BackupError> {
        let reviewed = serde_json::to_vec(&(copy, &self.current, &self.changes, &self.notes))
            .map_err(|_| BackupError::Invalid("the changes could not be reviewed"))?;
        Ok(Fingerprint::of_bytes(&reviewed))
    }

    /// The settings file holds the backup's settings already, undamaged.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && !self.notes.contains(&Note::RepairsSettings)
    }

    /// Mark the plan as replacing a damaged settings file.
    #[must_use]
    pub fn repairing(mut self, damaged: bool) -> Self {
        if damaged && !self.notes.contains(&Note::RepairsSettings) {
            self.notes.push(Note::RepairsSettings);
        }
        self
    }
}

/// What restoring `backup` over `current` changes. `exists` says whether a
/// file is on this computer; the caller bounds how long that may take.
pub fn plan(current: &Settings, backup: &Backup, exists: impl FnOnce(&Path) -> bool) -> Plan {
    let mut restored = Settings {
        portable: backup.settings.clone(),
        ..current.clone()
    };
    if !restored.portable.recent_citations() || !current.portable.recent_citations() {
        restored.device.document_libraries.clear();
    }
    restored.portable.schema_version = SCHEMA_VERSION;
    restored.portable.online_actions = current.portable.online_actions;
    restored.portable.online_services = current.portable.online_services.clone();
    restored.portable.unpaywall_email = current.portable.unpaywall_email.clone();
    // A library is a file on one computer. A copy another computer kept in
    // the backup folder, or one that names no library, leaves this
    // computer's library as it is; only a backup this computer can open
    // as its own moves it.
    let another_computer = backup
        .origin
        .as_ref()
        .is_some_and(|origin| current.device.computer.as_ref() != Some(&origin.computer));
    if another_computer || backup.settings.library.is_none() {
        restored.portable.library = current.portable.library.clone();
    }
    let mut notes = Vec::new();
    // Each system keeps its own shortcut unless the backup has one for it.
    let mut shortcuts: BTreeMap<System, String> = current.portable.shortcut.by_system().clone();
    if !backup.settings.shortcut.by_system().contains_key(&crate::SYSTEM) && current.portable.shortcut.here().is_some()
    {
        notes.push(Note::ShortcutKept);
    }
    shortcuts.extend(backup.settings.shortcut.by_system().clone());
    restored.portable.shortcut = Shortcuts::from(shortcuts);
    // So does each system with picker keys that the backup, made on another
    // one, says nothing about.
    let speaks_for = |system: &System| {
        let mut keys = backup.settings.keys.values();
        *system == backup.made_on || keys.any(|keys| keys.by_system().contains_key(system))
    };
    for (command, keys) in &current.portable.keys {
        let mut merged = restored
            .portable
            .keys
            .get(command)
            .cloned()
            .unwrap_or_default()
            .by_system()
            .clone();
        let kept = keys.by_system().iter().filter(|(system, _)| !speaks_for(system));
        merged.extend(kept.map(|(system, key)| (*system, key.clone())));
        if !merged.is_empty() {
            restored.portable.keys.insert(*command, Shortcuts::from(merged));
        }
    }
    if let Some(LibrarySetting::Bibtex(file)) = &restored.portable.library
        && restored.portable.library != current.portable.library
        && !exists(file)
    {
        notes.push(Note::LibraryNotFound);
    }
    let changes = changes(current, &restored);
    Plan {
        current: current.clone(),
        restored,
        changes,
        notes,
    }
}

fn changes(current: &Settings, restored: &Settings) -> Vec<Change> {
    let fields = |settings: &Settings| {
        let mut fields = match serde_json::to_value(&settings.portable) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        fields.remove("schema_version");
        fields.remove("shortcut");
        fields.remove("keys");
        for (command, shortcuts) in &settings.portable.keys {
            let Ok(Value::String(command)) = serde_json::to_value(command) else {
                continue;
            };
            for (system, shortcut) in shortcuts.by_system() {
                fields.insert(
                    format!("keys.{command}.{}", system_name(*system)),
                    Value::String(shortcut.clone()),
                );
            }
        }
        for (system, shortcut) in settings.portable.shortcut.by_system() {
            fields.insert(
                format!("shortcut.{}", system_name(*system)),
                Value::String(shortcut.clone()),
            );
        }
        fields
    };
    let (mut before, mut after) = (fields(current), fields(restored));
    let mut names: Vec<String> = before.keys().chain(after.keys()).cloned().collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .filter_map(|setting| {
            let (from, to) = (before.remove(&setting), after.remove(&setting));
            (from != to).then_some(Change { setting, from, to })
        })
        .collect()
}

/// Whether a restore must write the settings file even when the settings
/// recovered for it already match the backup: it is damaged, or missing with
/// only `settings.json.bak` left.
pub fn needs_repair(loaded: &super::Loaded) -> bool {
    is_damaged(loaded.problem.as_ref()) || (loaded.primary_read == PrimaryRead::Missing && loaded.from_backup)
}

fn is_damaged(problem: Option<&SettingsError>) -> bool {
    match problem {
        Some(SettingsError::Invalid(_) | SettingsError::InvalidZoteroLibraryEntry { .. }) => true,
        Some(SettingsError::Unreadable(error)) => error.kind() == io::ErrorKind::InvalidData,
        _ => false,
    }
}

/// Save `plan.restored`, if the settings file still holds `plan.current`. The
/// settings it replaces become `settings.json.bak`. A damaged settings file is
/// kept as `settings.json.invalid-N` and replaced, since a backup is how people
/// recover from one; a file from a newer Ibis or one that cannot be read is
/// left alone. Returns whether this restore wrote `settings.json.bak`.
pub(super) fn restore(path: &Path, plan: &Plan) -> Result<bool, BackupError> {
    let _writer = super::writer_lock(path)?;
    let before = super::snapshot(path);
    let mut loaded = super::load(path);
    let missing = loaded.primary_read == PrimaryRead::Missing;
    let repair = needs_repair(&loaded);
    let damaged = match loaded.problem.take() {
        None => false,
        Some(problem) if is_damaged(Some(&problem)) => true,
        // With no settings file, nothing is replaced; an unusable old backup is kept.
        Some(SettingsError::Unreadable(_)) if missing => false,
        Some(SettingsError::Backup(error)) if missing && !matches!(*error, SettingsError::NewerVersion(_)) => false,
        Some(problem) => return Err(problem.into()),
    };
    if loaded.settings != plan.current {
        return Err(BackupError::Changed);
    }
    if plan.restored == loaded.settings && !repair {
        return Ok(false);
    }
    // Repair can bring back an old grant, including one with no revision.
    // Start a fresh revision on every repair, even if the plan is reused.
    let mut restored = std::borrow::Cow::Borrowed(&plan.restored);
    if repair {
        restored.to_mut().device.edit_ai_access();
    }
    let backed_up =
        super::write_settings_checked(path, &restored, damaged, &before, false).map_err(|error| match error {
            SettingsError::Changed => BackupError::Changed,
            other => BackupError::Settings(other),
        })?;
    drop(_writer);
    if !plan.restored.portable.recent_citations() || !plan.restored.portable.learn_search() {
        crate::recents::clear_disabled(path).map_err(SettingsError::from)?;
    }
    Ok(backed_up)
}

#[test]
fn backup_names_foreign_shortcuts_on_linux() {
    let label = setting_words(Platform::Linux, "keys.word-refresh.macos");
    assert!(label.contains(&say("picker-word-refresh")), "{label}");
}

//! The Obsidian plugin, carried in this Ibis and installed into the vaults a
//! person chooses, as the app installs the Word add-in: no download, no
//! community directory, and a plugin that always matches this `ibis`.
//!
//! Only the plugin's three files and the vault's list of enabled plugins are
//! written. The plugin's own settings (`data.json`) are never touched, and
//! Obsidian's restricted mode is left to the person: Obsidian asks them once.
//!
//! Ibis looks inside only the vaults the person set it up in, which it
//! records in its own settings folder. Obsidian's list of vaults is read for
//! their names alone, so a vault in Documents, Desktop or iCloud Drive that
//! the person never chose is never opened and never asks for access.
use crate::settings::without_bom;
use ibis_core::contract::ErrorCode;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
}

impl Error {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The plugin's id in its manifest, its folder name and its enabled-list entry.
const ID: &str = "ibis";
/// The vaults set up from Ibis, in its settings folder: a JSON list of paths.
const CHOSEN: &str = "obsidian-vaults.json";
const FILES: [(&str, &str); 3] = [
    ("main.js", include_str!("../../../plugins/obsidian/main.js")),
    ("manifest.json", include_str!("../../../plugins/obsidian/manifest.json")),
    ("styles.css", include_str!("../../../plugins/obsidian/styles.css")),
];

/// One vault as status shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Vault {
    pub path: PathBuf,
    /// Obsidian has it open.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    pub installed: bool,
    /// Its plugin files are this Ibis's.
    pub current: bool,
    /// The vault's list of enabled plugins names Ibis.
    pub enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Absent,
    Outdated,
    Disabled,
    Enabled,
}

impl Vault {
    pub fn state(&self) -> State {
        match (self.installed, self.current, self.enabled) {
            (false, _, _) => State::Absent,
            (true, false, _) => State::Outdated,
            (true, true, false) => State::Disabled,
            (true, true, true) => State::Enabled,
        }
    }

    /// A vault Ibis was not set up in, which it does not look inside.
    fn unknown(path: &Path, open: bool) -> Self {
        Self {
            path: path.to_path_buf(),
            open,
            installed: false,
            current: false,
            enabled: false,
        }
    }
}

pub fn status(profile: Option<&Path>) -> Vec<Vault> {
    let listed = listed(profile);
    let chosen = chosen();
    // Obsidian's vaults by name; only those set up from Ibis are looked inside.
    let mut vaults: Vec<Vault> = listed
        .iter()
        .map(|(path, open)| {
            if chosen.contains(path) {
                describe(path, *open)
            } else {
                Vault::unknown(path, *open)
            }
        })
        .collect();
    for path in chosen.iter().filter(|path| !listed.iter().any(|(one, _)| one == *path)) {
        vaults.push(describe(path, false));
    }
    vaults
}

/// Keep each completed result even if a later vault or the final settings write fails.
pub fn update(profile: Option<&Path>, vaults: &mut Vec<Vault>) -> Result<(), Error> {
    let listed = listed(profile);
    let chosen = chosen();
    let is_open = |folder: &Path| listed.iter().any(|(path, open)| path == folder && *open);
    let mut taken_out = Vec::new();
    for path in &chosen {
        // A vault on a drive that is not attached stays chosen for next time.
        if !path.join(".obsidian").is_dir() {
            continue;
        }
        let mut vault = describe(path, is_open(path));
        // The person took the plugin out in Obsidian: Ibis leaves it out.
        if !vault.installed {
            taken_out.push(path);
            continue;
        }
        if !vault.current {
            bring_up_to_date(path)?;
            vault = describe(path, vault.open);
        }
        vaults.push(vault);
    }
    if !taken_out.is_empty() {
        change_chosen(|vaults| vaults.retain(|path| !taken_out.contains(&path))).map_err(|mut error| {
            for path in taken_out {
                error
                    .message
                    .push_str(&format!("\n{} has no installed Ibis plugin.", path.display()));
            }
            error
        })?;
    }
    Ok(())
}

pub fn change(profile: Option<&Path>, folder: &Path, setup: bool) -> Result<Vault, Error> {
    let folder = std::path::absolute(folder).map_err(|_| not_a_vault(folder))?;
    if !folder.join(".obsidian").is_dir() {
        return Err(not_a_vault(&folder));
    }
    if setup {
        let known = chosen().contains(&folder);
        enabled_list(&folder)?;
        let existing = has_plugin_files(&folder);
        if existing && !ours(&folder, known) {
            return Err(enabled_list_failure(&folder));
        }
        // Remembered first: a crash after this leaves files Ibis knows are its own.
        change_chosen(|vaults| {
            if !vaults.contains(&folder) {
                vaults.push(folder.clone());
            }
        })
        .map_err(|error| {
            Error::new(
                error.code,
                format!("Ibis could not record {} for setup.", folder.display()),
            )
        })?;
        if let Err(error) = change_plugin(&folder, true) {
            if !known {
                if !existing && enabled_list(&folder).is_ok() {
                    let _ = remove_files(&folder);
                }
                let _ = change_chosen(|vaults| vaults.retain(|path| path != &folder));
            }
            return Err(error);
        }
    } else {
        take_out(&folder)?;
    }

    let open = listed(profile).iter().any(|(path, open)| path == &folder && *open);
    Ok(describe(&folder, open))
}

fn not_a_vault(folder: &Path) -> Error {
    Error::new(
        ErrorCode::BadInput,
        format!(
            "{} is not an Obsidian vault: it has no .obsidian folder.",
            folder.display()
        ),
    )
}

/// Obsidian's settings folder on this system.
pub fn profile() -> Option<PathBuf> {
    let native = crate::system_actions::destinations::host_config()?.join("obsidian");
    #[cfg(target_os = "linux")]
    if !native.join("obsidian.json").is_file()
        && let Some(home) = std::env::home_dir()
    {
        for path in [
            ".var/app/md.obsidian.Obsidian/config/obsidian",
            "snap/obsidian/current/.config/obsidian",
        ] {
            let folder = home.join(path);
            if folder.join("obsidian.json").is_file() {
                return Some(folder);
            }
        }
    }
    Some(native)
}

/// The vaults Obsidian lists in `obsidian.json`, used last first, and whether
/// each is open, read from that list alone: no vault folder is touched.
fn listed(profile: Option<&Path>) -> Vec<(PathBuf, bool)> {
    let Some(text) = profile.and_then(|profile| fs::read_to_string(profile.join("obsidian.json")).ok()) else {
        return Vec::new();
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(without_bom(&text)) else {
        return Vec::new();
    };
    let Some(Value::Object(vaults)) = root.get("vaults") else {
        return Vec::new();
    };
    let mut found: Vec<(i64, PathBuf, bool)> = vaults
        .values()
        .filter_map(|vault| {
            let path = PathBuf::from(vault.get("path")?.as_str()?);
            if !path.is_absolute() {
                return None;
            }
            let open = vault.get("open").and_then(Value::as_bool).unwrap_or(false);
            Some((vault.get("ts").and_then(Value::as_i64).unwrap_or(0), path, open))
        })
        .collect();
    // The vault used last first, as Obsidian's switcher lists them.
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut seen = std::collections::HashSet::new();
    found
        .into_iter()
        .filter(|(_, path, _)| seen.insert(path.clone()))
        .map(|(_, path, open)| (path, open))
        .collect()
}

/// The vaults set up from Ibis that still hold its plugin, and whether each copy is this Ibis's.
pub fn set_up_vaults() -> Vec<(PathBuf, bool)> {
    chosen()
        .into_iter()
        .filter(|path| path.join(".obsidian").is_dir())
        .map(|path| {
            let vault = describe(&path, false);
            (path, vault)
        })
        .filter(|(_, vault)| vault.installed)
        .map(|(path, vault)| (path, vault.current))
        .collect()
}

/// Takes the plugin out of a vault and turns it off there, as `ibis obsidian remove` does.
pub fn take_out(vault: &Path) -> Result<(), Error> {
    let ids = enabled_list(vault)?;
    let known = chosen().iter().any(|path| path == vault);
    // A retry after a failed settings write need only forget this vault.
    let removed =
        known && vault.join(".obsidian").is_dir() && !has_plugin_files(vault) && !ids.iter().any(|id| id == ID);
    if !removed {
        if !ours(vault, known) {
            return Err(enabled_list_failure(vault));
        }
        change_plugin(vault, false)?;
    }
    if !known {
        return Ok(());
    }
    change_chosen(|vaults| vaults.retain(|path| path != vault)).map_err(|error| {
        Error::new(
            error.code,
            format!(
                "The plugin is off and removed from {}. Ibis could not update its vault list. Retry removal to finish.",
                vault.display()
            ),
        )
    })
}

/// Puts this Ibis's plugin files back in a vault, as `ibis obsidian update` does.
pub fn bring_up_to_date(vault: &Path) -> Result<(), Error> {
    enabled_list(vault)?;
    if !chosen().iter().any(|path| path == vault) || !ours(vault, true) {
        return Err(enabled_list_failure(vault));
    }
    write_files(vault)
}

/// Where Ibis records the vaults set up from it.
fn chosen_file() -> Option<PathBuf> {
    crate::identity::config_dir().map(|root| root.join(crate::settings::PROFILE).join(CHOSEN))
}

/// The vaults set up from Ibis, in the order they were chosen.
fn chosen() -> Vec<PathBuf> {
    chosen_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<Vec<PathBuf>>(without_bom(&text)).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.is_absolute())
        .collect()
}

/// Read, change and save that list as one step, so two Ibis processes keep each other's vaults.
fn change_chosen(change: impl FnOnce(&mut Vec<PathBuf>)) -> Result<(), Error> {
    use ibis_os::atomic_file::{FileLock, open_private};
    let failed = || {
        Error::new(
            ErrorCode::SourceUnavailable,
            "Ibis could not record the vaults it set up.",
        )
    };
    let path = chosen_file().ok_or_else(failed)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|_| failed())?;
    }
    let lock = open_private(&path.with_extension("json.lock")).map_err(|_| failed())?;
    let _lock = FileLock::acquire(lock, std::time::Duration::from_secs(5)).map_err(|_| failed())?;
    let before = chosen();
    let mut vaults = before.clone();
    change(&mut vaults);
    if vaults == before && path.is_file() {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&vaults).map_err(|_| failed())?;
    ibis_os::atomic_file::AtomicFile::new(&path, text.as_bytes())
        .and_then(ibis_os::atomic_file::AtomicFile::replace)
        .map_err(|_| failed())
}

fn plugin_folder(vault: &Path) -> PathBuf {
    vault.join(".obsidian").join("plugins").join(ID)
}

fn describe(vault: &Path, open: bool) -> Vault {
    let folder = plugin_folder(vault);
    let installed = folder.join("main.js").is_file() && folder.join("manifest.json").is_file();
    // A newer copy, which Obsidian's own updater put there, is never taken back.
    let current = installed
        && (newer(&folder)
            || FILES
                .iter()
                .all(|(name, text)| fs::read(folder.join(name)).is_ok_and(|bytes| bytes == text.as_bytes())));
    Vault {
        path: vault.to_path_buf(),
        open,
        installed,
        current,
        enabled: enabled_list(vault).is_ok_and(|list| list.iter().any(|id| id == ID)),
    }
}

/// Whether the copy in `folder` names a later version than the plugin this Ibis carries.
fn newer(folder: &Path) -> bool {
    let version = |text: &str| -> Option<Vec<u64>> {
        let Value::Object(manifest) = serde_json::from_str::<Value>(without_bom(text)).ok()? else {
            return None;
        };
        let version = manifest.get("version")?.as_str()?;
        version.split('.').map(|part| part.parse().ok()).collect()
    };
    let installed = fs::read_to_string(folder.join("manifest.json")).ok();
    match (installed.as_deref().and_then(version), version(FILES[1].1)) {
        (Some(installed), Some(carried)) => installed > carried,
        _ => false,
    }
}

fn write_files(vault: &Path) -> Result<(), Error> {
    let folder = plugin_folder(vault);
    let failed = |_: io::Error| {
        Error::new(
            ErrorCode::SourceUnavailable,
            format!("Ibis could not write its plugin into {}.", vault.display()),
        )
    };
    fs::create_dir_all(&folder).map_err(failed)?;
    for (name, text) in FILES {
        let path = folder.join(name);
        if fs::read(&path).is_ok_and(|bytes| bytes == text.as_bytes()) {
            continue;
        }
        ibis_os::atomic_file::AtomicFile::new(&path, text.as_bytes())
            .and_then(ibis_os::atomic_file::AtomicFile::replace)
            .map_err(failed)?;
    }
    Ok(())
}

/// Removes the plugin's own files; its folder goes too once nothing else is in it.
fn remove_files(vault: &Path) -> Result<(), Error> {
    let folder = plugin_folder(vault);
    // Keep the identifying script until last so a stopped removal can be retried.
    for (name, _) in FILES.into_iter().rev() {
        match fs::remove_file(folder.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(Error::new(
                    ErrorCode::SourceUnavailable,
                    format!("Ibis could not remove {name} from {}.", vault.display()),
                ));
            }
            _ => {}
        }
    }
    let _ = fs::remove_dir(&folder);
    Ok(())
}

fn enabled_list_path(vault: &Path) -> PathBuf {
    vault.join(".obsidian").join("community-plugins.json")
}

fn enabled_list_failure(vault: &Path) -> Error {
    Error::new(
        ErrorCode::SourceUnavailable,
        format!("Ibis could not change the plugins turned on in {}.", vault.display()),
    )
}

/// Reads the vault's enabled plugin IDs. A vault without a list has no enabled plugins.
fn enabled_list(vault: &Path) -> Result<Vec<String>, Error> {
    let config = vault.join(".obsidian");
    if [
        config.clone(),
        config.join("plugins"),
        plugin_folder(vault),
        enabled_list_path(vault),
        plugin_folder(vault).join("manifest.json"),
        plugin_folder(vault).join("main.js"),
        plugin_folder(vault).join("styles.css"),
    ]
    .iter()
    .any(|path| path.is_symlink())
    {
        return Err(enabled_list_failure(vault));
    }
    match fs::read_to_string(enabled_list_path(vault)) {
        Ok(text) => serde_json::from_str(without_bom(&text)).map_err(|_| enabled_list_failure(vault)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(enabled_list_failure(vault)),
    }
}

/// Whether plugin files are there already. Setting up grants access to a vault,
/// never ownership of what someone else put in it.
fn has_plugin_files(vault: &Path) -> bool {
    FILES
        .iter()
        .any(|(name, _)| plugin_folder(vault).join(name).try_exists().unwrap_or(true))
}

// A synced installation must identify itself before we replace or remove
// any files. Neither a folder name nor a previous choice proves ownership.
fn ours(vault: &Path, known: bool) -> bool {
    let folder = plugin_folder(vault);
    let plugin = || {
        fs::read_to_string(folder.join("main.js")).is_ok_and(|js| {
            js.contains("class IbisPlugin extends Plugin") && js.contains("module.exports = IbisPlugin")
        })
    };
    if !folder.join("manifest.json").try_exists().unwrap_or(true) {
        // A setup that was stopped has written only main.js, which comes first.
        return known && plugin();
    }
    let Ok(text) = fs::read_to_string(folder.join("manifest.json")) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<Value>(without_bom(&text)) else {
        return false;
    };
    manifest["id"] == ID
        && manifest["name"] == "Ibis"
        && manifest["author"] == "Ibis contributors"
        && manifest["version"].as_str().is_some_and(|v| !v.is_empty())
        && folder.join("main.js").is_file()
        // A known copy can need repair. For a new one also check the plugin
        // itself, in case only the manifest has synced into a foreign folder.
        && (known || plugin())
}

fn change_plugin(vault: &Path, on: bool) -> Result<(), Error> {
    if on {
        enabled_list(vault)?;
        if !newer(&plugin_folder(vault)) {
            write_files(vault)?;
        }
        return set_enabled(vault, true);
    }
    // A failed list write must leave a usable installation, never an enabled but missing plugin.
    set_enabled(vault, false)?;
    // Obsidian or a sync may have changed the list or the plugin folder during that write.
    if enabled_list(vault)?.iter().any(|id| id == ID) {
        return Err(enabled_list_failure(vault));
    }
    remove_files(vault).map_err(|mut error| {
        error.message.push_str(" The plugin is turned off. Some files remain.");
        error
    })
}

fn set_enabled(vault: &Path, on: bool) -> Result<(), Error> {
    // Obsidian may have written its list while the files were copied.
    let mut ids = enabled_list(vault)?;
    let had = ids.iter().any(|id| id == ID);
    if had == on {
        return Ok(());
    }
    if on {
        ids.push(ID.to_owned());
    } else {
        ids.retain(|id| id != ID);
    }
    let mut text = serde_json::to_string_pretty(&ids).map_err(|_| enabled_list_failure(vault))?;
    // Obsidian ends the list without a line break, and an editor or Git may have added one.
    if fs::read_to_string(enabled_list_path(vault)).is_ok_and(|before| before.ends_with('\n')) {
        text.push('\n');
    }
    ibis_os::atomic_file::AtomicFile::new(&enabled_list_path(vault), text.as_bytes())
        .and_then(ibis_os::atomic_file::AtomicFile::replace)
        .map_err(|_| enabled_list_failure(vault))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_does_not_replace_a_community_install_or_follow_relative_vaults() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path();
        fs::write(vault.join("obsidian.json"), r#"{"vaults":{"x":{"path":"relative"}}}"#)?;
        assert!(listed(Some(vault)).is_empty());
        let folder = plugin_folder(vault);
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("main.js"), "community")?;
        assert!(has_plugin_files(vault));
        assert_eq!(fs::read_to_string(folder.join("main.js"))?, "community");
        assert!(!enabled_list_path(vault).exists());
        Ok(())
    }

    #[test]
    fn a_byte_order_mark_hides_no_vault_or_plugin() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path();
        for mark in ["", "\u{feff}"] {
            let vaults = serde_json::json!({ "vaults": { "x": { "path": vault, "open": true } } });
            fs::write(vault.join("obsidian.json"), format!("{mark}{vaults}"))?;
            assert_eq!(listed(Some(vault)), [(vault.to_path_buf(), true)]);
            fs::create_dir_all(vault.join(".obsidian"))?;
            fs::write(enabled_list_path(vault), format!(r#"{mark}["other-plugin"]"#))?;
            change_plugin(vault, false).unwrap();
            assert_eq!(enabled_list(vault).unwrap(), ["other-plugin"]);
        }
        // Set up and taken out again, the list is as it was.
        for end in ["", "\n"] {
            let before = format!("[\n  \"other-plugin\"\n]{end}");
            fs::write(enabled_list_path(vault), &before)?;
            change_plugin(vault, true).unwrap();
            assert_eq!(enabled_list(vault).unwrap(), ["other-plugin", ID]);
            change_plugin(vault, false).unwrap();
            assert_eq!(fs::read_to_string(enabled_list_path(vault))?, before);
        }
        Ok(())
    }

    #[test]
    fn removal_keeps_the_plugin_until_disabled_and_reports_remaining_files() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path();
        change_plugin(vault, true).unwrap();
        let list = enabled_list_path(vault);
        let permissions = fs::metadata(&list)?.permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&list, locked)?;
        let failed = change_plugin(vault, false);
        fs::set_permissions(&list, permissions)?;
        assert!(failed.is_err());
        let installed = describe(vault, false);
        assert!(installed.current && installed.enabled);

        let styles = plugin_folder(vault).join("styles.css");
        fs::remove_file(&styles)?;
        fs::create_dir(&styles)?;
        let error = change_plugin(vault, false).unwrap_err();
        assert!(error.message.contains("styles.css") && error.message.contains("turned off"));
        assert!(!describe(vault, false).enabled);
        assert!(ours(vault, true));
        fs::remove_dir(&styles)?;
        change_plugin(vault, false).unwrap();
        assert!(!has_plugin_files(vault));
        Ok(())
    }

    #[test]
    fn invalid_enabled_list_leaves_plugin_files_alone() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let vault = temp.path();
        let folder = plugin_folder(vault);
        fs::create_dir_all(&folder)?;
        for (name, _) in FILES {
            fs::write(folder.join(name), name)?;
        }

        let list = enabled_list_path(vault);
        for invalid in ["[", "\u{feff}[", r#"{"ibis":true}"#, r#"["other-plugin",42]"#] {
            fs::write(&list, invalid)?;
            for result in [
                change_plugin(vault, true),
                change_plugin(vault, false),
                bring_up_to_date(vault),
            ] {
                assert_eq!(result.err().map(|error| error.code), Some(ErrorCode::SourceUnavailable));
            }
            for (name, _) in FILES {
                assert_eq!(fs::read_to_string(folder.join(name))?, name);
            }
            assert_eq!(fs::read_to_string(&list)?, invalid);
        }
        Ok(())
    }
}

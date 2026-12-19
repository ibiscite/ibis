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
use crate::Failure;
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{ErrorCode, ExitCode};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The plugin's id in its manifest, its folder name and its enabled-list entry.
const ID: &str = "ibis";
/// The vaults set up from Ibis, in its settings folder: a JSON list of paths.
const CHOSEN: &str = "obsidian-vaults.json";
const FILES: [(&str, &str); 3] = [
    ("main.js", include_str!("../../../plugins/obsidian/main.js")),
    ("manifest.json", include_str!("../../../plugins/obsidian/manifest.json")),
    ("styles.css", include_str!("../../../plugins/obsidian/styles.css")),
];

pub(super) fn command() -> Command {
    let vault = Arg::new("vault")
        .long("vault")
        .value_name("FOLDER")
        .action(ArgAction::Append)
        .required(true)
        .value_parser(clap::value_parser!(PathBuf))
        .help("An Obsidian vault's folder; repeat for several");
    // Obsidian's own settings folder, which lists its vaults. Tests name one.
    let profile = Arg::new("profile")
        .long("obsidian-profile")
        .hide(true)
        .global(true)
        .value_parser(clap::value_parser!(PathBuf));
    Command::new("obsidian")
        .about("Cite in Obsidian with the Ibis plugin, installed from this Ibis")
        .subcommand_required(true)
        .arg(profile)
        .subcommand(
            Command::new("status").about(
                "List Obsidian's vaults, and for those set up from Ibis whether the plugin is up to date and on",
            ),
        )
        .subcommand(
            Command::new("setup")
                .about("Install the Ibis plugin in a vault and turn it on, or bring it up to date")
                .arg(vault.clone()),
        )
        .subcommand(
            Command::new("remove")
                .about("Take the Ibis plugin out of a vault, keeping its settings")
                .arg(vault),
        )
        .subcommand(Command::new("update").about("Bring the Ibis plugin up to date in the vaults set up from Ibis"))
}

/// One vault as status shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
struct Vault {
    path: PathBuf,
    /// Obsidian has it open.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    open: bool,
    installed: bool,
    /// Its plugin files are this Ibis's.
    current: bool,
    /// The vault's list of enabled plugins names Ibis.
    enabled: bool,
}

impl Vault {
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

pub(super) fn run(matches: &ArgMatches, args: &ArgMatches, output: &mut impl Write) -> Result<ExitCode, Failure> {
    let json = matches.get_flag("json");
    let profile = args.get_one::<PathBuf>("profile").cloned().or_else(profile);
    let (name, action) = args
        .subcommand()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, "Name what to do."))?;
    let listed = listed(profile.as_deref());
    let is_open = |folder: &Path| listed.iter().any(|(path, open)| path == folder && *open);
    let mut chosen = chosen();
    let vaults = match name {
        "status" => {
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
        "update" => {
            let mut vaults = Vec::new();
            let mut kept = Vec::new();
            for path in &chosen {
                // A vault on a drive that is not attached stays chosen for next time.
                if !path.join(".obsidian").is_dir() {
                    kept.push(path.clone());
                    continue;
                }
                let mut vault = describe(path, is_open(path));
                // The person took the plugin out in Obsidian: Ibis leaves it out.
                if !vault.installed {
                    continue;
                }
                if !vault.current {
                    bring_up_to_date(path)?;
                    vault = describe(path, vault.open);
                }
                kept.push(path.clone());
                vaults.push(vault);
            }
            if kept != chosen {
                save_chosen(&kept)?;
            }
            vaults
        }
        "setup" | "remove" => {
            let mut vaults = Vec::new();
            for folder in action.get_many::<PathBuf>("vault").into_iter().flatten() {
                let folder = std::path::absolute(folder).map_err(|_| not_a_vault(folder))?;
                if !folder.join(".obsidian").is_dir() {
                    return Err(not_a_vault(&folder));
                }
                chosen.retain(|path| path != &folder);
                let setup = name == "setup";
                change_plugin(&folder, setup)?;
                if setup {
                    chosen.push(folder.clone());
                }
                save_chosen(&chosen)?;
                vaults.push(describe(&folder, is_open(&folder)));
            }
            vaults
        }
        _ => return Err(Failure::new(ErrorCode::Usage, "Name what to do.")),
    };
    report(name, &vaults, json, output)?;
    Ok(ExitCode::Ok)
}

fn not_a_vault(folder: &Path) -> Failure {
    Failure::new(
        ErrorCode::BadInput,
        format!(
            "{} is not an Obsidian vault: it has no .obsidian folder.",
            folder.display()
        ),
    )
}

/// Obsidian's settings folder on this system.
fn profile() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support/obsidian"))
    } else if cfg!(windows) {
        var("APPDATA").map(|root| root.join("obsidian"))
    } else {
        let home = var("HOME");
        let native = var("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| home.as_ref().map(|home| home.join(".config")))
            .map(|root| root.join("obsidian"));
        // Obsidian from Flathub or the Snap Store keeps its settings in its own folder.
        let sandboxed = home.iter().flat_map(|home| {
            [
                home.join(".var/app/md.obsidian.Obsidian/config/obsidian"),
                home.join("snap/obsidian/current/.config/obsidian"),
            ]
        });
        native
            .iter()
            .cloned()
            .chain(sandboxed)
            .find(|folder| folder.join("obsidian.json").is_file())
            .or(native)
    }
}

/// The vaults Obsidian lists in `obsidian.json`, used last first, and whether
/// each is open, read from that list alone: no vault folder is touched.
fn listed(profile: Option<&Path>) -> Vec<(PathBuf, bool)> {
    let Some(text) = profile.and_then(|profile| fs::read_to_string(profile.join("obsidian.json")).ok()) else {
        return Vec::new();
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(Value::Object(vaults)) = root.get("vaults") else {
        return Vec::new();
    };
    let mut found: Vec<(i64, PathBuf, bool)> = vaults
        .values()
        .filter_map(|vault| {
            let path = PathBuf::from(vault.get("path")?.as_str()?);
            let open = vault.get("open").and_then(Value::as_bool).unwrap_or(false);
            Some((vault.get("ts").and_then(Value::as_i64).unwrap_or(0), path, open))
        })
        .collect();
    // The vault used last first, as Obsidian's switcher lists them.
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, path, open)| (path, open)).collect()
}

/// The vaults set up from Ibis that still hold its plugin, and whether each copy is this Ibis's.
pub(crate) fn set_up_vaults() -> Vec<(PathBuf, bool)> {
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
pub(crate) fn take_out(vault: &Path) -> Result<(), Failure> {
    change_plugin(vault, false)?;
    let mut chosen = chosen();
    chosen.retain(|path| path != vault);
    save_chosen(&chosen)
}

/// Puts this Ibis's plugin files back in a vault, as `ibis obsidian update` does.
pub(crate) fn bring_up_to_date(vault: &Path) -> Result<(), Failure> {
    enabled_list(vault)?;
    write_files(vault)
}

/// Where Ibis records the vaults set up from it.
fn chosen_file() -> Option<PathBuf> {
    ibis_engine::identity::config_dir().map(|root| root.join(ibis_engine::settings::PROFILE).join(CHOSEN))
}

/// The vaults set up from Ibis, in the order they were chosen.
fn chosen() -> Vec<PathBuf> {
    chosen_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<Vec<PathBuf>>(&text).ok())
        .unwrap_or_default()
}

fn save_chosen(vaults: &[PathBuf]) -> Result<(), Failure> {
    let failed = || {
        Failure::new(
            ErrorCode::SourceUnavailable,
            "Ibis could not record the vaults it set up.",
        )
    };
    let path = chosen_file().ok_or_else(failed)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|_| failed())?;
    }
    let text = serde_json::to_string_pretty(vaults).map_err(|_| failed())?;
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
        let Value::Object(manifest) = serde_json::from_str::<Value>(text).ok()? else {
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

fn write_files(vault: &Path) -> Result<(), Failure> {
    let folder = plugin_folder(vault);
    let failed = |_: io::Error| {
        Failure::new(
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
fn remove_files(vault: &Path) -> Result<(), Failure> {
    let folder = plugin_folder(vault);
    for (name, _) in FILES {
        match fs::remove_file(folder.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(Failure::new(
                    ErrorCode::SourceUnavailable,
                    format!("Ibis could not remove its plugin from {}.", vault.display()),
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

fn enabled_list_failure(vault: &Path) -> Failure {
    Failure::new(
        ErrorCode::SourceUnavailable,
        format!("Ibis could not change the plugins turned on in {}.", vault.display()),
    )
}

/// Reads the vault's enabled plugin IDs. A vault without a list has no enabled plugins.
fn enabled_list(vault: &Path) -> Result<Vec<String>, Failure> {
    match fs::read_to_string(enabled_list_path(vault)) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| enabled_list_failure(vault)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(enabled_list_failure(vault)),
    }
}

fn change_plugin(vault: &Path, on: bool) -> Result<(), Failure> {
    let mut ids = enabled_list(vault)?;
    if on {
        write_files(vault)?;
    } else {
        remove_files(vault)?;
    }
    let had = ids.iter().any(|id| id == ID);
    if had == on {
        return Ok(());
    }
    if on {
        ids.push(ID.to_owned());
    } else {
        ids.retain(|id| id != ID);
    }
    let text = serde_json::to_string_pretty(&ids).map_err(|_| enabled_list_failure(vault))?;
    ibis_os::atomic_file::AtomicFile::new(&enabled_list_path(vault), text.as_bytes())
        .and_then(ibis_os::atomic_file::AtomicFile::replace)
        .map_err(|_| enabled_list_failure(vault))
}

fn report(name: &str, vaults: &[Vault], json: bool, output: &mut impl Write) -> Result<(), Failure> {
    let written = if json {
        writeln!(output, "{}", serde_json::json!({ "vaults": vaults }))
    } else {
        let mut text = String::new();
        if vaults.is_empty() {
            text.push_str(match name {
                "status" => "Obsidian lists no vaults on this computer.\n",
                "update" => "No vault has the Ibis plugin from this Ibis: run ibis obsidian setup --vault FOLDER.\n",
                _ => "",
            });
        }
        for vault in vaults {
            let state = match (vault.installed, vault.current, vault.enabled) {
                (false, _, _) => "Ibis plugin not set up",
                (true, false, _) => "Ibis plugin out of date: run ibis obsidian update",
                (true, true, false) => "Ibis plugin up to date, turned off",
                (true, true, true) => "Ibis plugin up to date and on",
            };
            text.push_str(&format!("{}  {state}\n", vault.path.display()));
        }
        if name == "setup" {
            text.push_str(
                "Reopen the vault in Obsidian, or turn Ibis on under Settings > Community plugins. \
                 If Obsidian asks, turn on community plugins.\n",
            );
        }
        write!(output, "{text}")
    };
    written
        .and_then(|()| output.flush())
        .map_err(|_| Failure::new(ErrorCode::SourceUnavailable, "Ibis could not write to the terminal."))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for invalid in ["[", r#"{"ibis":true}"#, r#"["other-plugin",42]"#] {
            fs::write(&list, invalid)?;
            for result in [
                change_plugin(vault, true),
                change_plugin(vault, false),
                bring_up_to_date(vault),
            ] {
                assert_eq!(
                    result.err().map(|error| error.code()),
                    Some(ErrorCode::SourceUnavailable)
                );
            }
            for (name, _) in FILES {
                assert_eq!(fs::read_to_string(folder.join(name))?, name);
            }
            assert_eq!(fs::read_to_string(&list)?, invalid);
        }
        Ok(())
    }
}

//! Terminal presentation for the engine's Obsidian plugin operations.
use crate::Failure;
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::ErrorCode;
use ibis_engine::obsidian::{self, State as VaultState};
use std::path::PathBuf;

impl From<obsidian::Error> for Failure {
    fn from(error: obsidian::Error) -> Self {
        Self::new(error.code, error.message)
    }
}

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

pub(super) fn run(args: &ArgMatches) -> Result<ibis_engine::DispatchResult, Failure> {
    let profile = args.get_one::<PathBuf>("profile").cloned().or_else(obsidian::profile);
    let (name, action) = args
        .subcommand()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, "Name what to do."))?;
    let json = args.get_flag("json");
    let invalid = || Failure::new(ErrorCode::BadInput, "A vault's folder name isn’t valid text.");
    let mut vaults = Vec::new();
    let result = match name {
        "status" => {
            vaults = obsidian::status(profile.as_deref());
            Ok(())
        }
        "update" => obsidian::update(profile.as_deref(), &mut vaults),
        "setup" | "remove" => {
            let mut folders = action.get_many::<PathBuf>("vault").into_iter().flatten();
            // A JSON report needs every absolute path as text. Check the whole batch before changing one vault.
            if json
                && folders
                    .clone()
                    .any(|path| !std::path::absolute(path).is_ok_and(|path| path.to_str().is_some()))
            {
                return Err(invalid());
            }
            folders.try_for_each(|folder| {
                vaults.push(obsidian::change(profile.as_deref(), folder, name == "setup")?);
                Ok(())
            })
        }
        _ => return Err(Failure::new(ErrorCode::Usage, "Name what to do.")),
    };
    let mut lines = Vec::new();
    let failure = match result {
        Ok(()) if json => {
            let vaults = serde_json::to_value(vaults).map_err(|_| invalid())?;
            return Ok(crate::success(serde_json::json!({"vaults": vaults}), None));
        }
        Ok(()) => None,
        Err(error) if vaults.is_empty() => return Err(error.into()),
        Err(error) => {
            lines.push(error.message);
            lines.push("Ibis already processed these vaults.".to_owned());
            Some(error.code)
        }
    };
    if vaults.is_empty() {
        lines.push(
            match name {
                "status" => "Obsidian lists no vaults on this computer.",
                "update" => "No vault has the Ibis plugin from this Ibis: run ibis obsidian setup --vault FOLDER.",
                _ => "",
            }
            .to_owned(),
        );
    }
    for vault in &vaults {
        let state = match vault.state() {
            VaultState::Absent => "Ibis plugin not set up",
            VaultState::Outdated => "Ibis plugin out of date: run ibis obsidian update",
            VaultState::Disabled => "Ibis plugin up to date, turned off",
            VaultState::Enabled => "Ibis plugin up to date and on",
        };
        lines.push(format!("{}  {state}", vault.path.display()));
    }
    if name == "setup" {
        lines.push(
            "Reopen the vault in Obsidian, or turn Ibis on under Settings > Community plugins. \
             If Obsidian asks, turn on community plugins."
                .to_owned(),
        );
    }
    let text = lines.join("\n");
    match failure {
        None => Ok(crate::success(serde_json::Value::Null, Some(text))),
        Some(code) => {
            let mut failure = Failure::new(code, text);
            if json {
                failure.recovery = serde_json::to_value(vaults).ok().map(crate::Recovery::CompletedVaults);
            }
            Err(failure)
        }
    }
}

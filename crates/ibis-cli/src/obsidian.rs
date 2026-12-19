//! Terminal presentation for the engine's Obsidian plugin operations.
use crate::Failure;
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{ErrorCode, ExitCode};
use ibis_engine::obsidian::{self, Vault};
use std::{io::Write, path::PathBuf};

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

pub(super) fn run(matches: &ArgMatches, args: &ArgMatches, output: &mut impl Write) -> Result<ExitCode, Failure> {
    let json = matches.get_flag("json");
    let profile = args.get_one::<PathBuf>("profile").cloned().or_else(obsidian::profile);
    let (name, action) = args
        .subcommand()
        .ok_or_else(|| Failure::new(ErrorCode::Usage, "Name what to do."))?;
    let vaults = match name {
        "status" => obsidian::status(profile.as_deref()),
        "update" => obsidian::update(profile.as_deref())?,
        "setup" | "remove" => action
            .get_many::<PathBuf>("vault")
            .into_iter()
            .flatten()
            .map(|folder| obsidian::change(profile.as_deref(), folder, name == "setup"))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(Failure::new(ErrorCode::Usage, "Name what to do.")),
    };
    report(name, &vaults, json, output)?;
    Ok(ExitCode::Ok)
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

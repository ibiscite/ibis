//! `ibis accounts`: the tokens for online services that need one, kept in this
//! computer's password store, the ones the Ibis app uses.

use std::io::BufRead;

use clap::{Arg, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_engine::DispatchResult;
use ibis_engine::accounts;
use serde_json::json;

use crate::Failure;
use crate::human::cli;

pub(crate) fn command() -> Command {
    Command::new("accounts")
        .about("Save, list or forget the tokens for CourtListener, Zenodo and GitHub Gist")
        .after_help(
            "A token is kept in this computer's password store and never shown again.\n\n\
             Examples:\n  ibis accounts list\n  ibis accounts save courtlistener < token.txt\n  \
             ibis accounts forget gist",
        )
        .arg(
            Arg::new("action")
                .value_name("ACTION")
                .required(true)
                .value_parser(["list", "save", "forget"])
                .help("list: which tokens are saved; save: keep the token read from stdin; forget: remove one"),
        )
        .arg(
            Arg::new("account")
                .value_name("ACCOUNT")
                .value_parser(accounts::names())
                .required_if_eq_any([("action", "save"), ("action", "forget")])
                .help("The service the token is for"),
        )
}

pub(crate) fn run(args: &ArgMatches, input: &mut impl BufRead) -> Result<DispatchResult, Failure> {
    let name = args.get_one::<String>("account").map_or("", String::as_str);
    let said = |id: &str| cli(id, &[("account", name)]);
    let text = match args.get_one::<String>("action").map(String::as_str) {
        Some("save") => {
            let mut token = String::new();
            input
                .read_line(&mut token)
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            if token.trim().is_empty() {
                return Err(Failure::new(ErrorCode::Usage, said("cli-accounts-stdin")));
            }
            accounts::save(name, &token)?;
            said("cli-accounts-saved")
        }
        Some("forget") => {
            accounts::forget(name)?;
            said("cli-accounts-forgotten")
        }
        _ => {
            let accounts = accounts::list()?;
            let lines: Vec<_> = accounts
                .iter()
                .map(|account| {
                    let id = if account.saved {
                        "cli-accounts-has"
                    } else {
                        "cli-accounts-none"
                    };
                    cli(id, &[("account", account.name), ("page", account.manage)])
                })
                .collect();
            return Ok(crate::success(json!({"accounts": accounts}), Some(lines.join("\n"))));
        }
    };
    Ok(crate::success(json!({"account": name}), Some(text)))
}

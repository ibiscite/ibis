//! Inspect the journal shared by the MCP server and Ibis.

use clap::{Arg, ArgMatches, Command};
use ibis_core::contract::{ErrorCode, Language};
use ibis_engine::write::{Proposals, ReferenceRequest};
use ibis_engine::{Cancellation, DispatchResult};
use serde_json::json;

use crate::{Failure, settings_backup};

pub(crate) fn command() -> Command {
    let id = || {
        Arg::new("id")
            .value_name("ID")
            .required(true)
            .help("The request's id, as ibis proposals list prints it")
    };
    Command::new("proposals")
        .about("Inspect AI reference requests or decline a pending request")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(Command::new("list").about("List reference requests, newest first"))
        .subcommand(
            Command::new("show")
                .about("Show a reference request or receipt")
                .arg(id()),
        )
        .subcommand(Command::new("reject").about("Decline a pending request").arg(id()))
}

pub(crate) fn run(matches: &ArgMatches) -> Result<DispatchResult, Failure> {
    let (_, settings) = settings_backup::settings_file()?;
    let store = Proposals::beside(&settings);
    let id = |args: &ArgMatches| args.get_one::<String>("id").cloned().unwrap_or_default();
    let (data, text) = match matches.subcommand() {
        Some(("list", _)) => {
            let proposals: Vec<_> = store
                .list()?
                .into_iter()
                .filter(|proposal| proposal.source.is_some())
                .collect();
            let text = if proposals.is_empty() {
                "No AI reference requests.".to_owned()
            } else {
                proposals.iter().map(line).collect::<Vec<_>>().join("\n")
            };
            (json!({"proposals": proposals}), text)
        }
        Some(("show", args)) => {
            let proposal = store.get(&id(args))?;
            let mut text = line(&proposal);
            if let Some(reason) = proposal.unverified {
                text.push('\n');
                text.push_str(&reason.message(Language::default()));
            }
            (json!(proposal), text)
        }
        Some(("reject", args)) => {
            let proposal = store.reject(&id(args), &Cancellation::default())?;
            let text = format!("Declined {}.", proposal.id);
            (json!(proposal), text)
        }
        _ => return Err(Failure::new(ErrorCode::Usage, "Name an action: list, show or reject.")),
    };
    Ok(crate::success(data, Some(text)))
}

fn line(proposal: &ReferenceRequest) -> String {
    let status = json!(proposal.status);
    let app = proposal.source.as_ref().map_or("Ibis", |source| source.name.as_str());
    let edit = proposal
        .edit
        .as_ref()
        .map(|edit| format!("{} · {} {}", edit.key, edit.change.field, edit.change.comparison));
    format!(
        "{} · {} · {} · {} · {}",
        proposal.id,
        status.as_str().unwrap_or_default(),
        edit.as_deref().unwrap_or_else(|| proposal.title()),
        app,
        proposal.target.name()
    )
}

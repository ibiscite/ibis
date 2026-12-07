//! Inspect the journal shared by the MCP server and Ibis.

use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{ErrorCode, ExitCode, Language};
use ibis_engine::write::{Proposal, Proposals};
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
        .about("Inspect AI reference additions or decline a pending request")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(
            Arg::new("nightly")
                .long("nightly")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Use Ibis Nightly's journal"),
        )
        .subcommand(Command::new("list").about("List addition requests, newest first"))
        .subcommand(
            Command::new("show")
                .about("Show an addition request or receipt")
                .arg(id()),
        )
        .subcommand(Command::new("reject").about("Decline a pending request").arg(id()))
}

pub(crate) fn run(matches: &ArgMatches) -> Result<DispatchResult, Failure> {
    let (_, settings) = settings_backup::settings_file(matches.get_flag("nightly"))?;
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
                "No AI addition requests.".to_owned()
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
    Ok(DispatchResult {
        data,
        text: Some(text),
        source_findings: false,
        exit_code: ExitCode::Ok,
    })
}

fn line(proposal: &Proposal) -> String {
    let status = json!(proposal.status);
    let app = proposal.source.as_ref().map_or("Ibis", |source| source.name.as_str());
    format!(
        "{} · {} · {} · {} · {}",
        proposal.id,
        status.as_str().unwrap_or_default(),
        proposal.title(),
        app,
        proposal.target.name()
    )
}

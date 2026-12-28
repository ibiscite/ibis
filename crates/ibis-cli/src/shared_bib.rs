//! `ibis shared-bib`: a group's `.bib` at a web address, read only. The
//! command fetches the address and keeps a copy on this computer; any command
//! reads that copy with `--shared-bib`, without going online.

use clap::{Arg, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_engine::settings::SharedBib;
use ibis_engine::{Cancellation, DispatchResult, Engine};
use serde_json::json;

use crate::Failure;

pub(crate) fn command() -> Command {
    Command::new("shared-bib")
        .about("Fetch a group's .bib from its https address, to search and cite from it, read only")
        .after_help(
            "Run it again to get the group's latest version. Online actions must be on in the Ibis app.\n  \
             ibis shared-bib https://group.example/refs.bib\n  \
             ibis search tides --shared-bib https://group.example/refs.bib",
        )
        .arg(
            Arg::new("address")
                .value_name("URL")
                .required(true)
                .value_parser(|text: &str| text.parse::<SharedBib>())
                .help("The public https address of the .bib file"),
        )
}

/// A failure to fetch or open a shared bibliography, in the app's words.
pub(crate) fn failure(error: EngineError) -> Failure {
    if error.reason == Some(ErrorReason::SharedBibUnread) {
        return Failure::explained(
            error,
            "This shared bibliography has no copy on this computer yet. Fetch it with: ibis shared-bib URL".to_owned(),
        );
    }
    let text = ibis_engine::library::LoadError::SharedBib(error).to_string();
    let mut chars = text.chars();
    let sentence = chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str().trim_end_matches('.'))
    });
    Failure::explained(error, sentence)
}

pub(crate) fn run(args: &ArgMatches) -> Result<DispatchResult, Failure> {
    let bib = args
        .get_one::<SharedBib>("address")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let (_, settings) = crate::settings_backup::settings_file()?;
    let references = Engine::new()?
        .with_online_settings(settings)
        .fetch_shared_bib(bib, &Cancellation::default())
        .map_err(failure)?;
    let text = format!(
        "Kept {references} {} from {} on this computer.\nSearch and cite from it with --shared-bib and the same address.\n",
        if references == 1 { "reference" } else { "references" },
        bib.name(),
    );
    Ok(crate::success(
        json!({"address": bib, "references": references}),
        Some(text),
    ))
}

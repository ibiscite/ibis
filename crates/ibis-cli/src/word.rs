//! Local entry point for the editable DOCX prototype.
use clap::{Arg, ArgGroup, Command, value_parser};
use ibis_engine::{Cancellation, Engine, Method, WordEdit, WordError, WordReport};
use serde_json::json;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub(crate) fn run(arguments: Vec<OsString>) -> u8 {
    let matches = Command::new("ibis __word")
        .about("Initialize or edit Ibis content controls in a disposable DOCX copy")
        .arg(Arg::new("input").required(true).value_parser(value_parser!(PathBuf)))
        .arg(Arg::new("output").required(true).value_parser(value_parser!(PathBuf)))
        .arg(Arg::new("edit").required(true).value_name("EDIT_JSON"))
        .arg(Arg::new("file").long("file").value_parser(value_parser!(PathBuf)))
        .arg(Arg::new("zotero").long("zotero").action(clap::ArgAction::SetTrue))
        .arg(
            Arg::new("zotero-port")
                .long("zotero-port")
                .value_parser(value_parser!(u16))
                .hide(true),
        )
        .group(ArgGroup::new("source").args(["file", "zotero", "zotero-port"]))
        .get_matches_from(arguments.into_iter().skip(1));
    let Some(((input, output), edit)) = matches
        .get_one::<PathBuf>("input")
        .zip(matches.get_one::<PathBuf>("output"))
        .zip(matches.get_one::<String>("edit"))
    else {
        return 2;
    };
    let Ok(edit) = serde_json::from_str(edit) else {
        eprintln!("Invalid Word edit JSON.");
        return 2;
    };
    let result = edit_document(
        input,
        output,
        edit,
        matches.get_one::<PathBuf>("file").map(PathBuf::as_path),
        matches.get_flag("zotero"),
        matches.get_one::<u16>("zotero-port").copied(),
    );
    match result {
        Ok(report) => {
            println!("{}", json!(report));
            0
        }
        Err(error) => {
            eprintln!("{}", json!(error));
            1
        }
    }
}

fn edit_document(
    input: &Path,
    output: &Path,
    edit: WordEdit,
    file: Option<&Path>,
    zotero: bool,
    zotero_port: Option<u16>,
) -> Result<WordReport, WordError> {
    let unavailable = || WordError::Document(ibis_sources::document::Refusal::Unavailable);
    let program = std::env::current_exe().map_err(|_| unavailable())?;
    if file.is_some() || zotero || zotero_port.is_some() {
        ibis_engine::identity::use_saved_key(true).map_err(|_| unavailable())?;
    }
    let engine = match zotero_port {
        Some(port) => Engine::with_zotero_port(port)?,
        None => Engine::new()?,
    }
    .without_file_watches()
    .with_document_reader(program);
    let cancel = Cancellation::default();
    if let Some(file) = file {
        engine.open_file_observed(file, &cancel)?;
    } else if zotero || zotero_port.is_some() {
        engine.dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)?;
    }
    engine.word_document(input, output, edit, &cancel)
}

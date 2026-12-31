//! Decide whether a preview names a library reference or a local PDF before
//! launching a desktop app that may have a different working directory.
use super::{
    Failure, cli, commands, explain, other_source_arguments, settings_backup, source_values, stdin_json, toggle,
};
use clap::{Arg, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_engine::preview::contract::PreviewTargetRequest;
#[cfg(any(target_os = "macos", test))]
use serde_json::json;
use std::{
    io::BufRead,
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) fn declaration() -> Command {
    Command::new("preview")
        .about("Open a PDF or library reference in the desktop Preview window")
        .arg(Arg::new("target").required_unless_present_any(["key", "evidence"]).value_name("TARGET").help("PDF path, citation key, or DOI"))
        .arg(Arg::new("key").long("key").value_name("KEY").conflicts_with_all(["target", "evidence"])
            .value_parser(clap::builder::NonEmptyStringValueParser::new())
            .help("Look up a citation key or DOI even when it looks like a file"))
        .arg(Arg::new("page").long("page").value_name("LABEL").help("Go to a printed page"))
        .arg(Arg::new("find").long("find").value_name("QUERY").help("Find text or a caption in the PDF"))
        .arg(Arg::new("evidence").long("evidence").value_name("FILE")
            .value_parser(clap::value_parser!(PathBuf)).conflicts_with_all(["target", "page", "find"])
            .help("Check a row of a saved evidence table again and open its passage; FILE holds its JSON, or - for stdin"))
        .arg(Arg::new("row").long("row").value_name("N").requires("evidence").conflicts_with("target")
            .value_parser(clap::value_parser!(u32)).help("The row to open, by its number in the table"))
        .arg(Arg::new("app").long("app").value_name("PATH")
            .value_parser(clap::value_parser!(PathBuf)).help("Use a specific Ibis app"))
}

fn preview_library(matches: &ArgMatches) -> Result<Option<String>, Failure> {
    let files = source_values::<PathBuf>(matches, "file");
    // The app accepts one file or its own libraries. Never drop a second source.
    if !other_source_arguments(matches).is_empty()
        || files.len() > 1
        || !files.is_empty() && matches.get_flag("app-libraries")
    {
        return Err(Failure::new(ErrorCode::Usage, cli("cli-preview-library", &[])));
    }
    let Some(path) = files.first() else { return Ok(None) };
    let file = std::path::absolute(path)
        .ok()
        .and_then(|file| file.into_os_string().into_string().ok());
    Ok(Some(file.ok_or(EngineError::new(ErrorCode::BadInput))?))
}

fn target(args: &ArgMatches) -> Result<PreviewTargetRequest, Failure> {
    if let Some(key) = args.get_one::<String>("key") {
        return Ok(PreviewTargetRequest::Key { key: key.clone() });
    }
    let value = args
        .get_one::<String>("target")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let path = Path::new(value);
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) || path.is_file() {
        let path = commands::real(path)?
            .into_os_string()
            .into_string()
            .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
        Ok(PreviewTargetRequest::File { path })
    } else {
        Ok(PreviewTargetRequest::Key { key: value.clone() })
    }
}

pub(super) fn open(matches: &ArgMatches, args: &ArgMatches, input: &mut impl BufRead) -> Result<(), Failure> {
    let library_file = preview_library(matches)?;
    if let Some(saved) = args.get_one::<PathBuf>("evidence") {
        return open_evidence(saved, args, library_file, input);
    }
    let target = target(args)?;
    let printed = args.get_one::<String>("page");
    let find = args.get_one::<String>("find");
    let app = args.get_one::<PathBuf>("app").map(PathBuf::as_path);
    #[cfg(target_os = "macos")]
    toggle::preview(
        app,
        &json!({
            "target":target,
            "printed":printed, "find":find,
            "library_file":library_file
        }),
    )?;
    #[cfg(not(target_os = "macos"))]
    {
        let mut arguments = match &target {
            PreviewTargetRequest::File { path } => vec!["--preview", path.as_str()],
            PreviewTargetRequest::Key { key } => vec!["--preview-key", key.as_str()],
            _ => return Err(EngineError::new(ErrorCode::BadInput).into()),
        };
        if let Some(file) = &library_file {
            arguments.extend(["--file", file]);
        }
        if let Some(printed) = printed {
            arguments.extend(["--page", printed]);
        }
        if let Some(find) = find {
            arguments.extend(["--find", find]);
        }
        toggle::launch_with(app, &arguments)?;
    }
    Ok(())
}

/// Hands a row of a saved evidence table to the desktop app, which checks it
/// against the library and the PDF. The app is told a name, never the words.
fn open_evidence(
    saved: &Path,
    args: &ArgMatches,
    library_file: Option<String>,
    input: &mut impl BufRead,
) -> Result<(), Failure> {
    let row = evidence_row(saved, args.get_one("row").copied(), input)?;
    let (_, settings) = settings_backup::settings_file()?;
    let ticket = ibis_engine::preview::EvidenceTicket::issue(&settings, row, library_file)?;
    let app = args.get_one::<PathBuf>("app").map(PathBuf::as_path);
    #[cfg(target_os = "macos")]
    toggle::preview(app, &json!({"target":{"kind":"quote","offer":ticket.offer()}}))?;
    #[cfg(not(target_os = "macos"))]
    toggle::launch_with(app, &["--evidence", ticket.offer()])?;
    if !ticket.claimed_within(Duration::from_secs(30)) {
        return Err(EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAnswer).into());
    }
    Ok(())
}

fn evidence_row(
    saved: &Path,
    row: Option<u32>,
    input: &mut impl BufRead,
) -> Result<ibis_engine::preview::EvidenceRow, Failure> {
    let saved = if saved == Path::new("-") {
        stdin_json(input)
    } else {
        let file = std::fs::File::open(commands::real(saved)?).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
        stdin_json(&mut std::io::BufReader::new(file))
    };
    let chosen = saved.and_then(|saved| ibis_engine::preview::EvidenceRow::choose(&saved, row));
    explain(chosen, |error| match error.code {
        ErrorCode::NotFound => cli("cli-evidence-row", &[]),
        ErrorCode::ResourceLimit => cli("error-resource-limit", &[]),
        _ => cli("cli-evidence-help", &[]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command;

    #[test]
    fn explicit_preview_keys_never_turn_into_files() {
        let folder = tempfile::tempdir().unwrap();
        let pdf = folder.path().join("atlas.pdf");
        std::fs::write(&pdf, "fixture").unwrap();
        let name = pdf.to_str().unwrap();
        let args = command()
            .try_get_matches_from(["ibis", "preview", "--key", name, "--page", "17"])
            .unwrap();
        assert!(
            matches!(target(args.subcommand_matches("preview").unwrap()), Ok(PreviewTargetRequest::Key { key }) if key == name)
        );
        let args = command().try_get_matches_from(["ibis", "preview", name]).unwrap();
        assert!(matches!(
            target(args.subcommand_matches("preview").unwrap()),
            Ok(PreviewTargetRequest::File { .. })
        ));
    }

    #[test]
    fn preview_never_picks_one_of_several_libraries() {
        for extra in [["--file", "next.bib"].as_slice(), &["--app-libraries"], &["--zotero"]] {
            let args = ["ibis", "--file", "first.bib", "preview", "atlas"];
            let parsed = command().try_get_matches_from(args.iter().chain(extra)).unwrap();
            assert!(preview_library(&parsed).is_err());
        }
    }

    #[test]
    fn a_saved_evidence_row_is_read_from_a_file_or_stdin() {
        for args in [
            &["ibis", "preview"][..],
            &["ibis", "preview", "atlas", "--key", "other"],
            &["ibis", "preview", "--key", "atlas", "--evidence", "rows.json"],
            &["ibis", "preview", "atlas", "--evidence", "rows.json"],
            &["ibis", "preview", "--evidence", "rows.json", "--page", "417"],
            &["ibis", "preview", "--evidence", "rows.json", "--find", "30"],
            &["ibis", "preview", "atlas", "--row", "2"],
        ] {
            assert!(command().try_get_matches_from(args).is_err(), "{args:?}");
        }
        let rows = json!([
            {"row":1,"value":"30","unit":"litres","attachment":"att:a.0.0","pdf_page":2,"cite_page":"417","quote":"30 litres"},
            {"row":2,"value":"30","unit":"percent","attachment":"att:a.0.0","pdf_page":3,"cite_page":null,"quote":"30 percent"},
        ])
        .to_string();
        let choose = |saved: &str, row| evidence_row(Path::new(saved), row, &mut rows.as_bytes());
        let piped = choose("-", Some(2)).unwrap_or_else(|_| panic!());
        assert_eq!(
            json!(piped),
            json!({"attachment":"att:a.0.0","pdf_page":3,"quote":"30 percent"})
        );
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("rows.json");
        std::fs::write(&file, &rows).unwrap();
        assert!(choose(file.to_str().unwrap(), Some(2)).is_ok_and(|kept| kept == piped));
        assert_eq!(
            choose("-", None).err().unwrap().sentence(),
            cli("cli-evidence-row", &[])
        );
        std::fs::write(&file, "| 30 | litres |").unwrap();
        assert_eq!(
            choose(file.to_str().unwrap(), None).err().unwrap().sentence(),
            cli("cli-evidence-help", &[])
        );
    }
}

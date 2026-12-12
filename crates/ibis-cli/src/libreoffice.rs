//! Live citations in LibreOffice Writer: `status` and `setup` for the Ibis
//! add-on, and `edit`, which the add-on runs to learn what to write.
//!
//! `edit` decides as `ibis word insert` does, with the same engine `fields`
//! method and the libraries chosen in the app; the add-on is its hands in the
//! open document, answering one JSON line per request on this command's
//! standard input. Ibis never installs the add-on itself: `setup` hands the
//! file to LibreOffice, which asks the person.
use crate::word::{
    Libraries,
    document::{self, Command as Edit, DocField, Document, Problem, Snapshot},
};
use crate::{Defaults, Failure};
use clap::{ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::{Engine, FieldCite, FieldsApp, FieldsResult, libreoffice, request::ItemSelector};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufRead, Write};

pub(super) fn command() -> Command {
    Command::new("libreoffice")
        .about("Cite in LibreOffice Writer with the Ibis add-on")
        .subcommand_required(true)
        .subcommand(Command::new("status").about("Say whether LibreOffice and the Ibis add-on are installed"))
        .subcommand(Command::new("setup").about("Open the Ibis add-on in LibreOffice, which asks before installing it"))
        .subcommand(
            Command::new("edit")
                .about("Change the front Writer document; the Ibis add-on runs this")
                .hide(true)
                .subcommand_required(true)
                .subcommand(Command::new("insert").about("The citation the picker sent, at the cursor"))
                .subcommand(Command::new("bibliography").about("A bibliography at the cursor"))
                .subcommand(Command::new("refresh").about("Every citation and bibliography brought up to date")),
        )
}

/// What `status` reports.
#[derive(Debug, Serialize, PartialEq, Eq)]
struct Status {
    /// `no-libreoffice`, `needed`, `outdated` or `ready`, as Settings names its states.
    state: &'static str,
    /// The add-on's version in LibreOffice, when it is there.
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<String>,
    /// The version this Ibis carries.
    version: &'static str,
}

fn status() -> Status {
    let installed = libreoffice::installed();
    let state = match (libreoffice::program(), &installed) {
        (None, None) => "no-libreoffice",
        (_, None) => "needed",
        (_, Some(version)) if version != libreoffice::version() => "outdated",
        _ => "ready",
    };
    Status {
        state,
        installed,
        version: libreoffice::version(),
    }
}

pub(super) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let json = matches.get_flag("json");
    let failed = |_| Failure::from(EngineError::new(ErrorCode::Internal));
    match args.subcommand() {
        Some(("status", _)) => {
            report(&status(), json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("setup", _)) => {
            let program = libreoffice::program()
                .ok_or_else(|| Failure::new(ErrorCode::NotFound, "LibreOffice is not installed here."))?;
            let folder = ibis_engine::identity::config_dir()
                .ok_or_else(|| Failure::new(ErrorCode::Internal, "Ibis has no settings folder."))?
                .join(ibis_engine::settings::PROFILE);
            std::fs::create_dir_all(&folder).map_err(failed)?;
            // LibreOffice names its script URLs after the file, so it keeps this name.
            let file = folder.join(libreoffice::FILE);
            std::fs::write(&file, libreoffice::extension()).map_err(failed)?;
            if !libreoffice::run(&program, &[&file.to_string_lossy()]) {
                return Err(Failure::new(
                    ErrorCode::Internal,
                    "LibreOffice did not open the Ibis add-on.",
                ));
            }
            report(&status(), json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("edit", edit)) => {
            let (name, _) = edit.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
            let answer = change(engine, matches, defaults, name, input, output);
            let line = match &answer {
                Ok(outcome) => json!({ "done": outcome }),
                Err(problem) => json!({ "failed": failure_key(problem) }),
            };
            writeln!(output, "{line}").map_err(failed)?;
            output.flush().map_err(failed)?;
            Ok(if answer.is_ok() {
                ExitCode::Ok
            } else {
                ExitCode::Internal
            })
        }
        _ => Err(EngineError::new(ErrorCode::Usage).into()),
    }
}

fn report(status: &Status, json: bool, output: &mut impl Write) -> Result<(), Failure> {
    let line = if json {
        serde_json::to_string(status).unwrap_or_default()
    } else {
        match status.state {
            "no-libreoffice" => "LibreOffice is not installed here.".to_owned(),
            "needed" => "The Ibis add-on is not in LibreOffice yet. Run `ibis libreoffice setup`.".to_owned(),
            "outdated" => "An older Ibis add-on is in LibreOffice. Run `ibis libreoffice setup`.".to_owned(),
            _ => format!("The Ibis add-on {} is in LibreOffice.", status.version),
        }
    };
    writeln!(output, "{line}").map_err(|_| Failure::from(EngineError::new(ErrorCode::Internal)))
}

/// Runs one edit with the add-on as the document.
fn change(
    engine: &Engine,
    matches: &ArgMatches,
    defaults: Defaults,
    name: &str,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<document::Outcome, Problem> {
    let mut style = None;
    let command = match name {
        "insert" => {
            // The picker left what it chose; without it there is nothing to insert.
            let citation = libreoffice::take().ok_or(Problem::Refused("no-citation".into()))?;
            // An Ibis format id, as the picker sends it, names its CSL style.
            style = Some(
                match ibis_engine::outputs::find(&citation.style).map(|format| format.into_owned().output) {
                    Some(ibis_core::contract::OutputSpec::Csl { style }) => style,
                    _ => citation.style.clone(),
                },
            );
            Edit::Insert(
                citation
                    .references
                    .into_iter()
                    .map(|reference| FieldCite {
                        item: ItemSelector::Id(reference.item),
                        record: reference.record,
                        locator: reference.locator,
                        prefix: reference.prefix,
                        suffix: reference.suffix,
                        suppress_author: reference.suppress_author,
                    })
                    .collect(),
            )
        }
        // A new document takes APA, as Word's does; one with a style keeps it.
        "bibliography" => {
            style = Some("apa".to_owned());
            Edit::Bibliography
        }
        _ => Edit::Refresh,
    };
    let libraries = Libraries::new(engine, matches, defaults);
    let mut fields = |request: &ibis_engine::FieldsRequest| {
        let data = libraries
            .call(&json!({ "method": "fields", "params": request }))
            .map_err(|_| Problem::Engine)?;
        serde_json::from_value::<FieldsResult>(data).map_err(|_| Problem::Engine)
    };
    let mut writer = Writer {
        input,
        output,
        placed: None,
    };
    document::run_in(
        &mut writer,
        FieldsApp::Libreoffice,
        command,
        style.as_deref(),
        false,
        &mut fields,
    )
}

/// The open Writer document, through the add-on on the other end of the pipes.
struct Writer<'a, R, W> {
    input: &'a mut R,
    output: &'a mut W,
    /// The empty field placed for this command, where the cursor goes after.
    placed: Option<String>,
}

impl<R: BufRead, W: Write> Writer<'_, R, W> {
    fn ask(&mut self, request: Value) -> Result<Value, Problem> {
        writeln!(self.output, "{request}").map_err(|_| Problem::Word(None))?;
        self.output.flush().map_err(|_| Problem::Word(None))?;
        let mut line = String::new();
        self.input.read_line(&mut line).map_err(|_| Problem::Word(None))?;
        let mut reply: Value = serde_json::from_str(&line).map_err(|_| Problem::Word(None))?;
        match reply.get("error").and_then(Value::as_str) {
            Some("selection") => Err(Problem::Refused("selection".into())),
            Some(_) => Err(Problem::Word(None)),
            None => Ok(reply["result"].take()),
        }
    }
}

impl<R: BufRead, W: Write> Document for Writer<'_, R, W> {
    fn read(&mut self) -> Result<Snapshot, Problem> {
        let read = self.ask(json!({ "action": "read" }))?;
        let pieces = read["properties"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|pair| Some((pair[0].as_str()?.to_owned(), pair[1].as_str()?.to_owned())))
            .collect();
        let fields = read["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, field)| DocField {
                id: field["id"].as_str().unwrap_or_default().to_owned(),
                at: i64::try_from(at).unwrap_or(i64::MAX),
                note: field["note"]
                    .as_u64()
                    .and_then(|note| u32::try_from(note).ok())
                    .unwrap_or(0),
                code: field["code"].as_str().unwrap_or_default().to_owned(),
                text: field["text"].as_str().unwrap_or_default().to_owned(),
            })
            .collect();
        // The add-on works on the one document it was started in.
        Ok(Snapshot::new("writer".to_owned(), pieces, fields))
    }

    fn placeholder(&mut self, code: &str, footnote: bool, heading: Option<&str>) -> Result<String, Problem> {
        let name = code.trim().trim_start_matches("ADDIN ");
        let placed = self.ask(json!({
            "action": "placeholder",
            "name": name,
            "bibliography": name.starts_with("ZOTERO_BIBL"),
            "footnote": footnote,
            "heading": heading,
        }))?;
        let id = placed.as_str().ok_or(Problem::Word(None))?.to_owned();
        self.placed = Some(id.clone());
        Ok(id)
    }

    fn remove(&mut self, id: &str, _code: &str) -> Result<(), Problem> {
        self.ask(json!({ "action": "remove", "id": id })).map(drop)
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[document::Edit]) -> Result<Vec<String>, Problem> {
        let changed = self.ask(json!({
            "action": "write",
            "prefs": prefs,
            "edits": edits.iter().map(|edit| &edit.source).collect::<Vec<_>>(),
        }))?;
        let changed: Vec<String> = serde_json::from_value(changed).map_err(|_| Problem::Word(None))?;
        if let Some(id) = self.placed.take().filter(|id| !changed.contains(id)) {
            // Typing goes on after the new citation; where the cursor ends is no failure.
            let _ = self.ask(json!({ "action": "after", "id": id }));
        }
        Ok(changed)
    }

    fn convert(&mut self, _notes: bool) -> Result<(), Problem> {
        Err(Problem::Refused("notes-change".into()))
    }
}

/// The catalogue key the add-on uses when an edit stops.
fn failure_key(problem: &Problem) -> &'static str {
    match problem {
        Problem::Refused(reason) if reason == "selection" => "selection",
        Problem::Refused(reason) if reason == "no-citation" => "no-citation",
        Problem::Refused(reason) if reason == "no-style" => "no-style",
        Problem::Refused(reason) if reason == "notes-change" => "notes-change",
        Problem::Refused(reason) if reason == "citation-unavailable" => "citation-unavailable",
        Problem::Changed | Problem::Switched => "document-changed",
        Problem::NoDocument => "open-document",
        _ => "change-failed",
    }
}

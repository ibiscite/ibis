//! Live citations in LibreOffice Writer: `status` and `setup` for the Ibis
//! add-on, and `edit`, which the add-on runs to learn what to write.
//!
//! `edit` decides as `ibis word insert` does, with the same engine `fields`
//! method and the libraries chosen in the app; the add-on is its hands in the
//! open document, answering bounded engine frames on this command's
//! standard input. The `setup` command hands the
//! file to LibreOffice, which asks the person.
use crate::word::{
    Libraries,
    document::{self, Command as Edit, Document, Problem, Snapshot},
};
use crate::{Defaults, Failure};
use clap::{Arg, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::libreoffice::{State, Status, status};
use ibis_engine::{CitationPlace, Engine, FieldsApp, MoveStep, WordInsertion, citation_spaces, libreoffice, protocol};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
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
                .subcommand(
                    Command::new("insert")
                        .arg(Arg::new("token").required(true).hide(true))
                        .about("The citation the picker sent, at the cursor"),
                )
                .subcommand(Command::new("bibliography").about("A bibliography at the cursor"))
                .subcommand(Command::new("entries").about("The person's own words for entries of the bibliography"))
                .subcommand(Command::new("restyle"))
                .subcommand(Command::new("change").about("The citation at the cursor, for the picker to open on"))
                .subcommand(Command::new("refresh").about("Every citation and bibliography brought up to date"))
                .subcommand(Command::new("restore").about("The same, also what the person changed by hand"))
                .subcommand(Command::new("refresh-library").about("The same, with details from the current library"))
                .subcommand(Command::new("to-word").about("Citations as Word's fields, while Writer saves a Word file"))
                .subcommand(Command::new("to-writer").about("Citations from a Word file as Writer's own marks")),
        )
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
    match args.subcommand() {
        Some(("status", _)) => {
            report(&status(), json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("setup", _)) => {
            libreoffice::setup().map_err(|(code, message)| Failure::new(code, message))?;
            report(&status(), json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("edit", edit)) => {
            let output = RefCell::new(output);
            let (name, params) = edit.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
            let mut writer = Writer {
                input,
                output: &output,
                placed: None,
                corrects: false,
            };
            let answer = change(engine, matches, defaults, name, params, &mut writer);
            let line = match &answer {
                Ok(outcome) => json!({ "done": outcome, "corrected": writer.corrects }),
                Err(problem) => json!({ "failed": sentence(problem) }),
            };
            protocol::write_frame(*output.borrow_mut(), &line).map_err(|_| EngineError::new(ErrorCode::Internal))?;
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
            State::NoLibreOffice => "LibreOffice is not installed here.".to_owned(),
            State::NeedsPython => {
                ibis_engine::catalogue::text(libreoffice::NEEDS_PYTHON_MESSAGE, None, &[]).unwrap_or_default()
            }
            State::Needed => "The Ibis add-on is not in LibreOffice yet. Run `ibis libreoffice setup`.".to_owned(),
            State::Outdated => "An older Ibis add-on is in LibreOffice. Run `ibis libreoffice setup`.".to_owned(),
            State::Ready => format!("The Ibis add-on {} is in LibreOffice.", status.version),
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
    params: &ArgMatches,
    writer: &mut Writer<impl BufRead, impl Write>,
) -> Result<document::Outcome, Problem> {
    let libraries = Libraries::new(engine, matches, defaults);
    let output = writer.output;
    let mut fields = |request: &ibis_engine::FieldsRequest| {
        let mut request = request.clone();
        if name == "restore" {
            for field in &mut request.fields {
                field.set = field.corrected().then_some(ibis_engine::FieldSet::Restore);
            }
        }
        // Nobody to hear it is no reason to stop.
        let mut moved = |done, total| {
            let _ = protocol::write_frame(&mut *output.borrow_mut(), &json!({ "moved": [done, total] }));
        };
        libraries.fields(&request, &mut moved).map_err(|_| Problem::Engine)
    };
    let mut style = None;
    let command = match name {
        "insert" => {
            // The picker left what it chose; without it there is nothing to insert.
            let (citation, corrected) = params
                .get_one::<String>("token")
                .and_then(|token| libreoffice::take(token))
                .ok_or(Problem::Refused("no-citation".into()))?;
            if let Some(corrected) = corrected {
                writer.corrects = true;
                let field = asked_field(&writer.read()?, &corrected.asked)
                    .ok_or(Problem::Refused("citation-changed".into()))?;
                Edit::Revise(
                    field,
                    ibis_engine::FieldSet::Correct {
                        cites: corrected.cites,
                        unsorted: corrected.unsorted,
                    },
                )
            } else {
                // An Ibis format id, as the picker sends it, names its CSL style.
                style = Some(
                    match ibis_engine::outputs::find(&citation.style).map(|format| format.into_owned().output) {
                        Some(ibis_core::contract::OutputSpec::Csl { style }) => style,
                        _ => citation.style.clone(),
                    },
                );
                Edit::InsertResolved(citation.references)
            }
        }
        // A new document takes APA, as Word's does; one with a style keeps it.
        "bibliography" => {
            style = Some("apa".to_owned());
            Edit::Bibliography
        }
        "restyle" => {
            let choices = document_styles();
            // The list starts on the document's own style, so Apply alone changes nothing.
            let snapshot = writer.read()?;
            let codes = snapshot.fields.iter().map(|field| field.code.as_str());
            let current = ibis_engine::Field::document_style(FieldsApp::Libreoffice, snapshot.prefs.as_deref(), codes)
                .map(|current| choices.iter().position(|(_, style)| *style == current));
            let index = writer.choose(
                "step-restyle",
                "style",
                choices.iter().map(|(name, _)| name.as_str()).collect(),
                current.unwrap_or(Some(0)),
            )?;
            style = Some(choices[index].1.clone());
            Edit::Refresh
        }
        "change" => return writer.hand_over(),
        "entries" => {
            let snapshot = writer.read()?;
            let (list, entries) = document::entries(&snapshot, FieldsApp::Libreoffice, &mut fields)?;
            let changes = writer.ask(json!({"action":"entries", "entries":entries}))?;
            let changes: BTreeMap<String, Option<String>> =
                serde_json::from_value(changes).map_err(|_| Problem::Word(None))?;
            if changes.is_empty() {
                return Err(Problem::Refused("cancelled".into()));
            }
            // The entries were shown for the document as it was then.
            if writer.read()? != snapshot {
                return Err(Problem::Changed);
            }
            Edit::Revise(list, ibis_engine::FieldSet::EditBibliography(changes))
        }
        "to-word" => return document::carry(writer, FieldsApp::Word),
        "to-writer" => return document::carry(writer, FieldsApp::Libreoffice),
        "refresh-library" => Edit::RefreshFromLibrary,
        _ => Edit::Refresh,
    };
    document::run_in(
        writer,
        FieldsApp::Libreoffice,
        command,
        style.as_deref(),
        name == "restyle",
        &mut fields,
    )
}

/// The citation the picker was opened on, where the document has it now.
/// Another one like it, or one changed since, is not it.
fn asked_field(now: &Snapshot, asked: &libreoffice::Asked) -> Option<document::DocField> {
    if now.name != asked.document {
        return None;
    }
    let same = |field: &&document::DocField| field.code == asked.code;
    if let Some(field) = now.fields.iter().filter(same).find(|field| field.id == asked.id) {
        return Some(field.clone());
    }
    let only = |found: Vec<&document::DocField>| match found[..] {
        [field] => Some(field.clone()),
        _ => None,
    };
    // Text before it moves it, and a refresh writes its numbers again.
    only(now.fields.iter().filter(same).collect()).or_else(|| {
        let alike = |field: &&document::DocField| ibis_engine::Field::same_citation(&field.code, &asked.code);
        only(now.fields.iter().filter(alike).collect())
    })
}

/// The open Writer document, through the add-on on the other end of the pipes.
struct Writer<'a, R, W> {
    input: &'a mut R,
    /// Shared with the word of how far the citations are.
    output: &'a RefCell<W>,
    /// The empty field placed for this command, where the cursor goes after.
    placed: Option<String>,
    /// The picker changed a citation that was already there.
    corrects: bool,
}

impl<R: BufRead, W: Write> Writer<'_, R, W> {
    /// `title` and `caption` name the add-on's words; `selected` is what the list starts on.
    fn choose(
        &mut self,
        title: &str,
        caption: &str,
        entries: Vec<&str>,
        selected: Option<usize>,
    ) -> Result<usize, Problem> {
        let index = self.ask(json!({
            "action":"dialog", "title":title, "caption":caption, "entries":entries, "selected":selected,
        }))?;
        index
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n < entries.len())
            .ok_or(Problem::Word(None))
    }

    /// Leaves the citation at the cursor for the picker, which the add-on opens next.
    fn hand_over(&mut self) -> Result<document::Outcome, Problem> {
        let field: document::DocField =
            serde_json::from_value(self.ask(json!({"action":"selected"}))?).map_err(|_| Problem::Changed)?;
        let snapshot = self.read()?;
        let codes = snapshot.fields.iter().map(|field| field.code.as_str());
        let style = ibis_engine::Field::document_style(FieldsApp::Libreoffice, snapshot.prefs.as_deref(), codes);
        let asked = libreoffice::Asked {
            document: snapshot.name,
            id: field.id,
            code: field.code,
            style,
        };
        libreoffice::ask(asked).map_err(|code| match code {
            ErrorCode::BadInput => Problem::Refused("unreadable-field".into()),
            _ => Problem::Engine,
        })?;
        Ok(document::Outcome::nothing())
    }

    fn ask(&mut self, request: Value) -> Result<Value, Problem> {
        protocol::write_frame(&mut *self.output.borrow_mut(), &request).map_err(|_| Problem::Word(None))?;
        let mut reply = protocol::read_response_frame(self.input)
            .ok()
            .flatten()
            .ok_or(Problem::Word(None))?;
        match reply.get("error").and_then(Value::as_str) {
            Some(
                key @ ("selection" | "not-in-citation" | "paragraph" | "field-changed" | "cancelled" | "read-only"),
            ) => Err(Problem::Refused(key.into())),
            Some(_) => Err(Problem::Word(None)),
            None => reply.get_mut("result").map(Value::take).ok_or(Problem::Word(None)),
        }
    }
}

impl<R: BufRead, W: Write> Document for Writer<'_, R, W> {
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        if self.ask(json!({"action":"confirm_zotero"}))? == true {
            Ok(())
        } else {
            Err(Problem::Refused("cancelled".into()))
        }
    }

    fn read(&mut self) -> Result<Snapshot, Problem> {
        let mut read = self.ask(json!({ "action": "read" }))?;
        let pieces = serde_json::from_value(read["properties"].take()).map_err(|_| Problem::Word(None))?;
        let fields = serde_json::from_value(read["fields"].take()).map_err(|_| Problem::Word(None))?;
        let name = read["document"].as_str().unwrap_or("writer").to_owned();
        Ok(Snapshot::new(name, pieces, fields))
    }

    fn placeholder(&mut self, insert: WordInsertion) -> Result<String, Problem> {
        let name = |code: &str| code.trim().trim_start_matches("ADDIN ").to_owned();
        let placed = match insert {
            WordInsertion::Bibliography { code, heading } => json!({
                "action": "placeholder",
                "name": name(&code),
                "bibliography": true,
                "footnote": false,
                "heading": heading,
            }),
            WordInsertion::Citation { code, footnote, raised } => {
                let before = self.ask(json!({ "action": "preceding" }))?;
                let after = self.ask(json!({ "action": "following" }))?;
                let text = |beside: &Value| beside.as_str().unwrap_or_default().to_owned();
                let (space, space_after) = citation_spaces(&text(&before), &text(&after), raised);
                json!({
                    "action": "placeholder",
                    "name": name(&code),
                    "bibliography": false,
                    "footnote": footnote,
                    "space": space,
                    "space_after": space_after,
                })
            }
        };
        let placed = self.ask(placed)?;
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

    fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
        let places = self.ask(json!({"action":"places", "notes":notes, "ids":ids}))?;
        serde_json::from_value(places).map_err(|_| Problem::Word(None))
    }

    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
        self.ask(json!({"action":"convert", "steps":steps})).map(drop)
    }
}

/// What the add-on shows when an edit stops, in Writer's terms.
fn sentence(problem: &Problem) -> String {
    match problem {
        // `no-citation` tells a late insert to exit quietly after picker fallback.
        Problem::Refused(reason)
            if matches!(
                reason.as_str(),
                "selection"
                    | "not-in-citation"
                    | "paragraph"
                    | "field-changed"
                    | "cancelled"
                    | "read-only"
                    | "no-citation"
                    | "citation-changed"
                    | "no-entries"
                    | "kept-edited"
                    | "kept-held"
            ) =>
        {
            reason.clone()
        }
        Problem::NoDocument => "open-first".to_owned(),
        Problem::Changed | Problem::Switched => "field-changed".into(),
        Problem::Refused(reason) => format!("refusal-{reason}"),
        // The add-on takes back whatever a stopped edit had changed.
        _ => "failed".into(),
    }
}

/// The styles a whole document can take, by name and CSL id. A numbered style writes only
/// entries for a single citation, but a document numbers its own.
fn document_styles() -> Vec<(String, String)> {
    ibis_engine::outputs::offered()
        .filter_map(|entry| match &entry.output {
            ibis_core::contract::OutputSpec::Csl { style } => Some((entry.name.clone(), style.clone())),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_document_can_take_author_date_numbered_and_note_styles() {
        let styles = super::document_styles();
        for style in ["apa", "ieee", "nature", "chicago-notes-bibliography"] {
            assert!(styles.iter().any(|(_, id)| id == style), "{style} is not offered");
        }
        assert!(
            !styles.iter().any(|(_, id)| id == "pandoc"),
            "a key format is no document style"
        );
    }
}

//! Live citations in LibreOffice Writer: `status` and `setup` for the Ibis
//! add-on, and `edit`, which the add-on runs to learn what to write.
//!
//! `edit` decides as `ibis word insert` does, with the same engine `fields`
//! method and the libraries chosen in the app; the add-on is its hands in the
//! open document, answering bounded engine frames on this command's
//! standard input. The `setup` command hands the
//! file to LibreOffice, which asks the person.
use crate::word::Libraries;
use crate::{Defaults, Failure};
use clap::{ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::libreoffice::{State, Status, status};
use ibis_engine::word::{self as document, Command as Edit, Document, Look, Problem, Snapshot};
use ibis_engine::{
    Cancellation, CitationPlace, DocumentOptions, Engine, FieldsApp, MoveStep, WordInsertion, citation_spaces,
    libreoffice, protocol,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};

impl<R: BufRead, W: Write> document::Dialog for Writer<'_, R, W> {
    fn ask(&mut self, request: Value) -> Result<Value, Problem> {
        Writer::ask(self, request)
    }
}

pub(super) fn command() -> Command {
    Command::new("libreoffice")
        .about("Cite in LibreOffice Writer with the Ibis add-on")
        .subcommand_required(true)
        .subcommand(Command::new("open").hide(true))
        .subcommand(Command::new("status").about("Say whether LibreOffice and the Ibis add-on are installed"))
        .subcommand(Command::new("setup").about("Open the Ibis add-on in LibreOffice, which asks before installing it"))
        .subcommand(
            Command::new("edit")
                .about("Change the front Writer document; the Ibis add-on runs this")
                .hide(true)
                // File events can still come from an open Writer while its add-on updates.
                .subcommand(Command::new("to-word").about("Write live Word fields for this save"))
                .subcommand(Command::new("to-writer").about("Read live fields from a Word file")),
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
        Some(("open", _)) => {
            let opening: libreoffice::Opening = serde_json::from_reader(input.take(ibis_os::paths::MAX_SETTINGS_BYTES))
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            opening.launch(crate::toggle::writer)?;
            Ok(ExitCode::Ok)
        }
        Some(("status", _)) => {
            report(&status(), json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("setup", _)) => {
            libreoffice::setup().map_err(|(code, message)| Failure::new(code, message))?;
            let status = status();
            if !json && status.state != State::Ready {
                // LibreOffice installs it once the person agrees there.
                writeln!(
                    output,
                    "LibreOffice asks before it adds Ibis. Answer there, then restart Writer."
                )
                .map_err(|_| Failure::from(EngineError::new(ErrorCode::Internal)))?;
                return Ok(ExitCode::Ok);
            }
            report(&status, json, output)?;
            Ok(ExitCode::Ok)
        }
        Some(("edit", edit)) => {
            let output = RefCell::new(output);
            let bad_input = || EngineError::new(ErrorCode::BadInput);
            let file_event = edit.subcommand_name();
            loop {
                let request = if let Some(command) = file_event {
                    json!({"command": command})
                } else if let Some(frame) = protocol::read_frame(input).map_err(|_| bad_input())? {
                    frame
                } else {
                    break;
                };
                let name = request["command"].as_str().ok_or_else(bad_input)?;
                let token = match (name, request.get("token")) {
                    ("insert", Some(Value::String(token))) => Some(token.as_str()),
                    ("insert", _) | (_, Some(_)) => return Err(bad_input().into()),
                    (_, None) => None,
                };
                let mut writer = Writer {
                    input: &mut *input,
                    output: &output,
                    shown: None,
                    to_notes: false,
                    corrects: false,
                    correction: None,
                    told: None,
                };
                let answer = change(engine, matches, defaults, name, token, &mut writer);
                let line = match &answer {
                    Ok(outcome) => json!({
                        "done": outcome, "corrected": writer.corrects, "told": writer.told,
                        "correction": writer.correction,
                    }),
                    Err(problem) => json!({ "failed": refusal(problem) }),
                };
                let written = protocol::write_frame(*output.borrow_mut(), &line)
                    .map_err(|_| EngineError::new(ErrorCode::Internal));
                let mut told = told(&answer);
                // The add-on can still take the whole step back, so it has the last word.
                let closed = (token.is_some() && answer.is_ok()).then(|| closed(written.is_ok(), input));
                match closed {
                    Some(Some(true)) | None => {}
                    Some(Some(false)) => told = libreoffice::Answer::Refused(libreoffice::Refusal::Failed),
                    Some(None) => told = libreoffice::Answer::Unknown,
                }
                if let Some(token) = token {
                    libreoffice::answer(token, told);
                }
                written?;
                if answer.is_err() || closed == Some(None) {
                    return Ok(ExitCode::Internal);
                }
                if file_event.is_some() {
                    break;
                }
            }
            Ok(ExitCode::Ok)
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
    token: Option<&str>,
    writer: &mut Writer<impl BufRead, impl Write>,
) -> Result<document::Outcome, Problem> {
    let output = writer.output;
    // Nobody to hear it is no reason to stop.
    let mut moved = |done, total| {
        let _ = protocol::write_frame(&mut *output.borrow_mut(), &json!({ "moved": [done, total] }));
    };
    if name == "restyle" {
        return writer.restyle(engine, &mut moved);
    }
    let libraries = Libraries::new(engine, matches, defaults);
    let mut fields = |request: &ibis_engine::FieldsRequest, options| {
        let mut request = request.clone();
        if name == "restore" {
            for field in &mut request.fields {
                field.set = field.corrected().then_some(ibis_engine::FieldSet::Restore);
            }
        }
        if name == "save" {
            // Only an ordinary, complete refresh of the document's own records is safe at Save.
            let codes = request.fields.iter().map(|field| field.code.as_str());
            let prefs = ibis_engine::Field::document_preferences(request.app, request.prefs.as_deref(), codes);
            if prefs.as_ref().is_some_and(|(_, _, options)| options.delay_updates) {
                return Err(Problem::Refused("delayed".into()));
            }
            if prefs.is_none() || request.needs_library() {
                return Err(Problem::Refused("cancelled".into()));
            }
        }
        let result = libraries.fields(&request, options, &mut moved)?;
        if name == "save"
            && !matches!(&result, ibis_engine::FieldsResult::Refreshed(answer)
            if answer.kept.is_empty() && answer.damaged.is_empty() && answer.warning.is_none()
                && answer.move_fields.is_empty() && answer.steps.is_empty()
                && Some(&answer.prefs) == request.prefs.as_ref())
        {
            return Err(Problem::Refused("cancelled".into()));
        }
        Ok(result)
    };
    let mut style = None;
    let command = match name {
        "insert" => {
            // The picker left what it chose; without it there is nothing to insert.
            let missing = || Problem::Refused("no-citation".into());
            let token = token.ok_or_else(missing)?;
            let (citation, corrected) = libreoffice::take(token).ok_or_else(missing)?;
            if let Some(corrected) = corrected {
                writer.corrects = true;
                Edit::Correct(corrected)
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
        // Existing documents keep their own style.
        "bibliography" => {
            style = Some(crate::word::document_default());
            Edit::Bibliography
        }
        "change" => return writer.hand_over(),
        "adoption" => {
            if writer.read()?.fields().any(|field| field.needs_zotero_consent()) {
                writer.confirm_zotero()?;
            }
            return Ok(document::Outcome::default());
        }
        "entries" => {
            let snapshot = writer.read()?;
            let (list, entries) = document::entries(&snapshot, FieldsApp::Libreoffice, &mut fields)?;
            let changes = writer.ask(json!({"action":"entries", "entries":entries}))?;
            let changes: BTreeMap<String, Option<String>> =
                serde_json::from_value(changes).map_err(|_| Problem::Word(None))?;
            if changes.is_empty() {
                return Err(Problem::Refused("cancelled".into()));
            }
            writer.shown = Some(snapshot);
            Edit::Revise(list, ibis_engine::FieldSet::EditBibliography(changes))
        }
        "typed" => {
            let (result, told) = document::repair(
                writer,
                &mut fields,
                crate::word::document_default(),
                libraries.none_open(),
                |params| {
                    let found = libraries
                        .call(&json!({"method":"typed-citations", "params":params}))
                        .map_err(|_| Problem::Engine)?;
                    serde_json::from_value(found).map_err(|_| Problem::Engine)
                },
            )?;
            writer.told = told;
            return Ok(result);
        }
        "to-word" => return document::carry(writer, FieldsApp::Word),
        "to-writer" => return document::carry(writer, FieldsApp::Libreoffice),
        "undo" => Edit::Undo,
        "unlink" => Edit::Unlink,
        "refresh-library" => Edit::RefreshFromLibrary,
        "refresh" | "restore" | "save" => Edit::Refresh,
        _ => return Err(Problem::Word(None)),
    };
    let look = Look::new(style.as_deref(), false);
    document::run(writer, FieldsApp::Libreoffice, command, &look, &mut fields)
}

/// Whether the add-on closed the Undo step with the citation in it, if it says.
fn closed(told: bool, input: &mut impl BufRead) -> Option<bool> {
    if !told {
        return None;
    }
    protocol::read_response_frame(input).ok().flatten()?["closed"].as_bool()
}

/// What to tell the picker about the citation it left.
fn told(result: &Result<document::Outcome, Problem>) -> libreoffice::Answer {
    use libreoffice::{Answer, Refusal};
    match result {
        Ok(_) => Answer::Arrived,
        Err(Problem::Damaged(message)) => Answer::Refused(Refusal::Damaged(message.clone())),
        Err(Problem::MissingStyle(style)) => Answer::Refused(Refusal::Damaged(libreoffice::missing_style(style))),
        Err(Problem::Changed | Problem::Switched) => Answer::Refused(Refusal::Changed),
        Err(Problem::Refused(reason)) if reason == "citation-changed" => Answer::Refused(Refusal::Changed),
        Err(Problem::Refused(reason)) if matches!(reason.as_str(), "kept-edited" | "kept-held") => {
            let said = ibis_engine::catalogue::text(&format!("word-pane-refusal-{reason}"), None, &[]);
            Answer::Refused(said.map_or(Refusal::Failed, Refusal::Damaged))
        }
        Err(Problem::Refused(_)) => Answer::Refused(Refusal::Failed),
        Err(_) => Answer::Unknown,
    }
}

/// The open Writer document, through the add-on on the other end of the pipes.
struct Writer<'a, R, W> {
    input: &'a mut R,
    /// Shared with the word of how far the citations are.
    output: &'a RefCell<W>,
    /// The next edit must start from the document the dialog showed.
    shown: Option<Snapshot>,
    to_notes: bool,
    /// The picker changed a citation that was already there.
    corrects: bool,
    /// The field for this opening, passed back to its own add-on over the private pipe.
    correction: Option<ibis_engine::Asked>,
    /// What to say once the command is done.
    told: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
struct Selection {
    style: usize,
    language: usize,
    include_url: bool,
    journal_abbreviations: bool,
    delay_updates: bool,
}

/// A document can name a style or language outside the list.
fn selected(choices: &mut Vec<(String, String)>, current: &str) -> usize {
    choices.iter().position(|(_, id)| id == current).unwrap_or_else(|| {
        let label = if ibis_engine::outputs::is_custom_style(current) {
            ibis_engine::catalogue::text("picker-missing-style", None, &[]).unwrap_or_default()
        } else {
            current.to_owned()
        };
        choices.push((label, current.to_owned()));
        choices.len() - 1
    })
}

impl<R: BufRead, W: Write> Writer<'_, R, W> {
    fn restyle(&mut self, engine: &Engine, moved: &mut dyn FnMut(u32, u32)) -> Result<document::Outcome, Problem> {
        let app = FieldsApp::Libreoffice;
        let snapshot = self.read()?;
        let codes = snapshot.fields.iter().map(|field| field.code.as_str());
        let current = ibis_engine::Field::document_preferences(app, snapshot.prefs.as_deref(), codes);
        let mut styles = document_styles();
        let mut languages: Vec<_> = engine
            .styles(&ibis_engine::request::StylesRequest::default())
            .map_err(|_| Problem::Engine)?
            .locales
            .into_iter()
            .map(|locale| (locale.english, locale.tag))
            .collect();
        languages.sort();
        languages.insert(0, (String::new(), String::new()));
        // Without preferences yet, the choices shown are new ones too.
        let new = current.is_none();
        let (style, locale, options) = current.unwrap_or_else(|| {
            let options = DocumentOptions {
                journal_abbreviations: true,
                ..DocumentOptions::default()
            };
            (crate::word::document_default(), None, options)
        });
        let shown = Selection {
            style: if style.is_empty() {
                0
            } else {
                selected(&mut styles, &style)
            },
            language: selected(&mut languages, locale.as_deref().unwrap_or_default()),
            include_url: options.include_url,
            journal_abbreviations: options.journal_abbreviations,
            delay_updates: options.delay_updates,
        };
        let answer = self.ask(json!({
            "action":"dialog", "selected":shown,
            "styles":styles.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            "languages":languages.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        }))?;
        let chosen: Selection = serde_json::from_value(answer).map_err(|_| Problem::Word(None))?;
        if chosen == shown && !new {
            return Ok(document::Outcome::default());
        }
        let (_, style) = styles.get(chosen.style).ok_or(Problem::Word(None))?;
        let (_, language) = languages.get(chosen.language).ok_or(Problem::Word(None))?;
        let look = Look {
            style: Some(style.clone()),
            restyle: true,
            locale: (chosen.language != shown.language).then(|| language.clone()),
            options: Some(document::Options {
                include_url: Some(chosen.include_url),
                journal_abbreviations: Some(chosen.journal_abbreviations),
                delay_updates: Some(chosen.delay_updates),
            }),
        };
        // Wait until Apply to turn fields pasted from Word into Writer marks.
        let pasted = snapshot
            .fields
            .iter()
            .any(|field| field.code.trim_start().starts_with("ADDIN "));
        self.shown = Some(snapshot);
        if pasted {
            document::carry(self, app)?;
        }
        self.to_notes = libreoffice::writes_notes(style);
        document::run(self, app, Edit::Refresh, &look, &mut |request, options| {
            engine
                .document_fields_with_options(request, options, &Cancellation::default(), moved)
                .map_err(|_| Problem::Engine)
        })
    }

    /// Leaves the citation at the cursor for the picker, which the add-on opens next.
    fn hand_over(&mut self) -> Result<document::Outcome, Problem> {
        let field: document::DocField =
            serde_json::from_value(self.ask(json!({"action":"selected"}))?).map_err(|_| Problem::Changed)?;
        let snapshot = self.read()?;
        let asked = snapshot.asked(FieldsApp::Libreoffice, &field).ok_or(Problem::Changed)?;
        if !libreoffice::Opening::can_correct(&asked) {
            return Err(Problem::Refused("unreadable-field".into()));
        }
        self.correction = Some(asked);
        Ok(document::Outcome::default())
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
        // Compare the untouched fields with the dialog before allowing a whole
        // deletion to travel into a note. It stays held for every in-place edit.
        let move_only: std::collections::BTreeSet<_> = read["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|f| self.to_notes && f["move_only"] == true)
            .filter_map(|f| f["id"].as_str().map(str::to_owned))
            .collect();
        let fields = serde_json::from_value(read["fields"].take()).map_err(|_| Problem::Word(None))?;
        let name = read["document"].as_str().unwrap_or("writer").to_owned();
        let mut snapshot = Snapshot::new(name, pieces, fields);
        if self.shown.take().is_some_and(|shown| shown != snapshot) {
            return Err(Problem::Changed);
        }
        for field in &mut snapshot.fields {
            if move_only.contains(&field.id) && field.note == 0 && !field.fixed {
                field.held = false;
            }
        }
        Ok(snapshot)
    }

    fn host(&self) -> Option<FieldsApp> {
        Some(FieldsApp::Libreoffice)
    }

    fn project(&mut self, before: &Snapshot, insert: WordInsertion) -> Result<(Snapshot, String), Problem> {
        let name = |code: &str| code.trim().trim_start_matches("ADDIN ").to_owned();
        let placed = match insert {
            WordInsertion::Bibliography { code, heading } => json!({
                "action": "project",
                "name": name(&code),
                "bibliography": true,
                "footnote": false,
                "heading": heading,
            }),
            WordInsertion::Citation { code, footnote, raised } => {
                let [before, after]: [String; 2] = serde_json::from_value(self.ask(json!({ "action": "beside" }))?)
                    .map_err(|_| Problem::Word(None))?;
                let (space, space_after) = citation_spaces(&before, &after, raised);
                json!({
                    "action": "project",
                    "name": name(&code),
                    "bibliography": false,
                    "footnote": footnote,
                    "space": space,
                    "space_after": space_after,
                })
            }
        };
        let mut next = before.clone();
        next.fields = serde_json::from_value(self.ask(placed)?).map_err(|_| Problem::Word(None))?;
        Ok((next, "pending".into()))
    }

    fn detach(&mut self, until: u64) -> Result<(), Problem> {
        self.ask(json!({"action":"unlink","until":until})).map(drop)
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[document::Edit]) -> Result<(), Problem> {
        let mut request = json!({
            "action": "write",
            "prefs": prefs,
            "edits": edits.iter().map(|edit| &edit.source).collect::<Vec<_>>(),
        });
        // Writer needs the Undo title before the first change, not in the final reply.
        if self.corrects {
            request["corrected"] = json!(true);
        }
        self.ask(request)?;
        Ok(())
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
fn refusal(problem: &Problem) -> Value {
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
                    | "delayed"
                    | "read-only"
                    | "no-citation"
                    | "citation-changed"
                    | "no-entries"
                    | "kept-edited"
                    | "kept-held"
                    | "nothing-to-undo"
                    | "typed-none"
                    | "typed-no-library"
                    | "typed-notes"
                    | "typed-changed"
                    | "typed-work-changed"
            ) =>
        {
            reason.as_str().into()
        }
        Problem::MissingStyle(style) => json!({"message": libreoffice::missing_style(style)}),
        Problem::Damaged(message) => json!({"message": message}),
        Problem::NoDocument => "open-first".into(),
        Problem::Changed | Problem::Switched => "field-changed".into(),
        Problem::Refused(reason) => format!("refusal-{reason}").into(),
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
    fn the_document_can_keep_a_choice_outside_the_list() {
        let mut choices = vec![("Style’s language".into(), String::new())];
        assert_eq!(super::selected(&mut choices, ""), 0);
        assert_eq!(super::selected(&mut choices, "de"), 1);
        assert_eq!(super::selected(&mut choices, "de"), 1);
        assert_eq!(choices[1].1, "de");
    }

    #[test]
    fn a_document_can_take_author_date_numbered_and_note_styles() {
        let styles = super::document_styles();
        for style in ["apa", "ieee", "nature", "chicago-notes-bibliography"] {
            assert!(styles.iter().any(|(_, id)| id == style), "{style} is not offered");
            assert_eq!(
                super::libreoffice::writes_notes(style),
                style == "chicago-notes-bibliography"
            );
        }
        assert!(
            !styles.iter().any(|(_, id)| id == "pandoc"),
            "a key format is no document style"
        );
    }
}

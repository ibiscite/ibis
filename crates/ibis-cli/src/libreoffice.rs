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
use clap::{ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::libreoffice::{State, Status, status};
use ibis_engine::{
    Cancellation, CitationPlace, DocumentOptions, Engine, FieldsApp, MoveStep, WordInsertion, citation_spaces,
    libreoffice, protocol,
};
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
                .subcommand(Command::new("insert").about("The citation the picker sent, at the cursor"))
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
            let name = edit.subcommand_name().ok_or(EngineError::new(ErrorCode::Usage))?;
            // Only the engine lasts between insertions. Each token starts a new
            // edit with its own snapshot, library choices and undo step.
            loop {
                let token = if name == "insert" {
                    let Some(frame) = protocol::read_frame(input).map_err(|_| EngineError::new(ErrorCode::BadInput))?
                    else {
                        return Ok(ExitCode::Ok);
                    };
                    Some(frame)
                } else {
                    None
                };
                let mut writer = Writer {
                    input: &mut *input,
                    output: &output,
                    placed: None,
                    shown: None,
                    corrects: false,
                };
                let answer = change(
                    engine,
                    matches,
                    defaults,
                    name,
                    token.as_ref().and_then(Value::as_str),
                    &mut writer,
                );
                let line = match &answer {
                    Ok(outcome) => json!({ "done": outcome, "corrected": writer.corrects }),
                    Err(problem) => json!({ "failed": sentence(problem) }),
                };
                protocol::write_frame(*output.borrow_mut(), &line)
                    .map_err(|_| EngineError::new(ErrorCode::Internal))?;
                if answer.is_err() {
                    return Ok(ExitCode::Internal);
                }
                if token.is_none() {
                    return Ok(ExitCode::Ok);
                }
            }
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
    let mut fields = |request: &ibis_engine::FieldsRequest| {
        let mut request = request.clone();
        if name == "restore" {
            for field in &mut request.fields {
                field.set = field.corrected().then_some(ibis_engine::FieldSet::Restore);
            }
        }
        libraries.fields(&request, &mut moved).map_err(|_| Problem::Engine)
    };
    let mut style = None;
    let command = match name {
        "insert" => {
            // The picker left what it chose; without it there is nothing to insert.
            let (citation, corrected) = token
                .and_then(libreoffice::take)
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
        // Existing documents keep their own style.
        "bibliography" => {
            style = Some(crate::word::document_default());
            Edit::Bibliography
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
            writer.shown = Some(snapshot);
            Edit::Revise(list, ibis_engine::FieldSet::EditBibliography(changes))
        }
        "to-word" => return document::carry(writer, FieldsApp::Word),
        "to-writer" => return document::carry(writer, FieldsApp::Libreoffice),
        "refresh-library" => Edit::RefreshFromLibrary,
        _ => Edit::Refresh,
    };
    let result = document::run_in(
        writer,
        FieldsApp::Libreoffice,
        command,
        style.as_deref(),
        false,
        &mut fields,
    );
    if let Some(token) = token {
        use libreoffice::{Answer, Refusal};
        let answer = match &result {
            Ok(_) => Answer::Arrived,
            Err(Problem::Damaged(message)) => Answer::Refused(Refusal::Damaged(message.clone())),
            Err(Problem::MissingStyle(style)) => Answer::Refused(Refusal::Damaged(libreoffice::missing_style(style))),
            Err(Problem::Changed | Problem::Switched) => Answer::Refused(Refusal::Changed),
            Err(Problem::Refused(_)) => Answer::Refused(Refusal::Failed),
            Err(_) => Answer::Unknown,
        };
        libreoffice::answer(token, answer);
    }
    result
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
    /// The next edit must start from the document the dialog showed.
    shown: Option<Snapshot>,
    /// The picker changed a citation that was already there.
    corrects: bool,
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
            return Ok(document::Outcome::nothing());
        }
        let (_, style) = styles.get(chosen.style).ok_or(Problem::Word(None))?;
        let (_, language) = languages.get(chosen.language).ok_or(Problem::Word(None))?;
        let options = DocumentOptions {
            include_url: chosen.include_url,
            journal_abbreviations: chosen.journal_abbreviations,
            delay_updates: chosen.delay_updates,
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
        document::run_in(self, app, Edit::Refresh, Some(style), true, &mut |request| {
            let mut request = request.clone();
            request.locale = (chosen.language != shown.language).then(|| language.clone());
            engine
                .document_fields_with_options(&request, Some(options), &Cancellation::default(), moved)
                .map_err(|_| Problem::Engine)
        })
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
        let snapshot = Snapshot::new(name, pieces, fields);
        if self.shown.take().is_some_and(|shown| shown != snapshot) {
            return Err(Problem::Changed);
        }
        Ok(snapshot)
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
                let [before, after]: [String; 2] = serde_json::from_value(self.ask(json!({ "action": "beside" }))?)
                    .map_err(|_| Problem::Word(None))?;
                let (space, space_after) = citation_spaces(&before, &after, raised);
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

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[document::Edit]) -> Result<(), Problem> {
        self.ask(json!({
            "action": "write",
            "prefs": prefs,
            "edits": edits.iter().map(|edit| &edit.source).collect::<Vec<_>>(),
        }))?;
        if let Some(id) = self.placed.take()
            && let Some(edit) = edits.iter().find(|edit| edit.id == id)
        {
            // Typing goes on after the new citation. Where the cursor ends is no failure.
            let _ = self.ask(json!({ "action": "after", "code": edit.source.code }));
        }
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
        Problem::MissingStyle(style) => format!("message:{}", libreoffice::missing_style(style)),
        Problem::Damaged(message) => format!("message:{message}"),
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
        }
        assert!(
            !styles.iter().any(|(_, id)| id == "pandoc"),
            "a key format is no document style"
        );
    }
}

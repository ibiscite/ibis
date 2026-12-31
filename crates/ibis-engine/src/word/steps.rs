use super::{BIBLIOGRAPHY, DocField, Edit, PLACEHOLDER, Problem, Snapshot, pref_pieces};
use crate::{
    CitationPlace, Field, FieldCite, FieldSet, FieldsAnswer, FieldsApp, FieldsRefusal, FieldsRequest, FieldsResult,
    KeptField, KeptReason, MoveStep, WordInsertion as Insertion,
};
use ibis_core::contract::picker::PickerWordReference;
use ibis_csl::DocumentOptions;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Asks the engine what to write.
pub type Fields<'a> = dyn FnMut(&FieldsRequest, Option<DocumentOptions>) -> Result<FieldsResult, Problem> + 'a;

/// Restore Style has already verified plain runs. Picker Undo, like the
/// command line, restores formatting from the original document.
#[derive(Clone, Copy)]
pub enum UndoTarget<'a> {
    Last,
    Picker(&'a ibis_core::contract::Fingerprint),
    Style(&'a ibis_core::contract::Fingerprint),
}

/// The front document in Word.
pub trait Document {
    /// A direct connection. The pane records its permit on the outgoing turn.
    fn host(&self) -> Option<FieldsApp>;

    fn settings(&self) -> Option<std::path::PathBuf> {
        ibis_os::paths::settings_file()
    }

    fn detach(&mut self, _until: u64) -> Result<(), Problem> {
        Err(Problem::Changed)
    }

    fn unlink(&mut self, snapshot: &Snapshot) -> Result<(), Problem> {
        let settings = self.settings().ok_or(Problem::Engine)?;
        let pending = super::record::one_way(&settings, self.host().ok_or(Problem::Engine)?, snapshot, None, None)?;
        let answer = self.detach(pending.until());
        let done = answer.is_ok()
            && self
                .read()
                .is_ok_and(|s| s.name == snapshot.name && s.fields.is_empty() && s.prefs.is_none());
        let result = pending.confirmed(done);
        answer?;
        result.map_err(|_| Problem::ChangeUnconfirmed)
    }
    fn take_back(
        &mut self,
        snapshot: &Snapshot,
        named: UndoTarget<'_>,
        fields: &mut Fields<'_>,
    ) -> Result<Outcome, Problem> {
        let app = self.host().ok_or(Problem::Changed)?;
        let settings = self.settings().ok_or(Problem::Engine)?;
        use crate::logbook::app::Reversal;
        let (pending, mut back) = match super::record::back(&settings, app, snapshot, None, named, fields)? {
            Reversal::Ready(pending, back) => (pending, back),
            Reversal::Left(claims) => return Outcome::back(claims),
        };
        match back.place(self, app, snapshot) {
            Err(Problem::Changed) => return Outcome::back(pending.left().map_err(|_| Problem::Changed)?),
            result => result?,
        }
        let reply = self.write(Some(&pref_pieces(&back.prefs)), &back.edits);
        let moved = app != FieldsApp::GoogleDocs && back.moves_citations();
        let after_move = |problem: Problem| {
            if moved && !problem.tracking_off() {
                Problem::Halfway
            } else {
                problem
            }
        };
        // A refused refill cannot leave the paper untouched once its notes
        // moved. Keep that reversal open until another read can reconcile it.
        if moved && let Err(problem) = &reply {
            return Err(after_move(problem.clone()));
        }
        let now = self.read().map_err(after_move)?;
        let seen = super::record::read(app, &now, None).map_err(after_move)?;
        let claims = pending.finish(&seen).map_err(|_| Problem::ChangeUnconfirmed)?;
        reply?;
        if now.fields.len() + back.edits.iter().filter(|e| e.code.is_empty()).count() != snapshot.fields.len() {
            return Err(Problem::ChangeUnconfirmed);
        }
        Outcome::back(claims)
    }

    fn linking(&self) -> bool {
        false
    }

    fn locate_import(&mut self) -> Result<(), Problem> {
        Err(Problem::Changed)
    }
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        Err(Problem::Refused("zotero-confirmation".into()))
    }
    fn read(&mut self) -> Result<Snapshot, Problem>;
    fn capture_placement(&mut self, _bibliography: bool) -> Result<(), Problem> {
        Ok(())
    }
    /// A citation the captured selection is inside or covers in full.
    fn selected_citation(&self, _snapshot: &Snapshot) -> Result<Option<String>, Problem> {
        Ok(None)
    }
    /// Measure the captured selection. The new field exists only in this reading.
    fn project(&mut self, before: &Snapshot, insert: Insertion) -> Result<(Snapshot, String), Problem>;
    /// Check every field's code and text before writing any edit. Write
    /// preferences last because Undo does not bring them back.
    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem>;
    /// Whether both convert and write check the entire last read themselves
    /// and places uses the field ids from that same read.
    fn checks_last_read(&self) -> bool {
        false
    }
    /// What stands around the citations `ids`, in document order: each in the
    /// text when they go into `notes`, or else by the note holding them.
    fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem>;
    /// Carries out the engine's steps in order. Each field keeps its code and
    /// text. A refusal means that none was carried out.
    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem>;
    fn move_fields(&mut self, plan: &FieldsAnswer) -> Result<(), Problem> {
        self.convert(&plan.steps)
    }

    /// Bind the measured move targets to the reading used to plan them.
    fn check_places(&self, _snapshot: &Snapshot) -> Result<(), Problem> {
        Ok(())
    }
    /// Starts (`true`) or ends one Undo step around a command's writes, where
    /// the app can group them.
    fn undo_step(&mut self, _open: bool) -> Result<(), Problem> {
        Ok(())
    }
}

/// What a command asks of the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// A citation at the selection.
    Insert(Vec<FieldCite>),
    InsertResolved(Vec<PickerWordReference>),
    /// Something for one field that is there, as long as it is still the same.
    Revise(DocField, FieldSet),
    /// What the picker made of the citation it was opened on.
    Correct(crate::Corrected),
    Bibliography,
    Unlink,
    Link(Vec<super::typed::Link>),
    Transfer {
        prefs: String,
        fields: Vec<DocField>,
    },
    Undo,
    #[serde(skip)]
    UndoOffered(ibis_core::contract::Fingerprint),
    /// From the records the document carries.
    Refresh,
    /// From the same references as the library has them now.
    RefreshFromLibrary,
}

impl Command {
    /// The preview can authorize a correction, never a place to insert.
    /// A correction needs the same field at Return. A new citation cannot
    /// silently turn into a correction of a field the cursor has moved into.
    pub fn check_picker_target(
        &self,
        preview: Option<&crate::Asked>,
        at_return: Option<&crate::Asked>,
    ) -> Result<(), Problem> {
        match self {
            Self::InsertResolved(_) if at_return.is_none() => Ok(()),
            Self::Correct(change) if preview == Some(&change.asked) && at_return == preview => Ok(()),
            _ => Err(Problem::Changed),
        }
    }
}

/// How a document is to look, as far as the command says.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    pub style: Option<String>,
    /// `style` replaces the document's own. Otherwise only a document without
    /// one takes it.
    pub restyle: bool,
    /// Empty, the style's own language.
    pub locale: Option<String>,
    pub options: Option<Options>,
}

impl Look {
    /// Only for a document that has no style yet.
    pub fn new(style: Option<&str>, restyle: bool) -> Self {
        Self {
            style: style.map(str::to_owned),
            restyle,
            ..Self::default()
        }
    }

    fn changes(&self) -> bool {
        self.restyle || self.locale.is_some() || self.options.is_some()
    }
}

/// The document's options to change; the others stay.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub include_url: Option<bool>,
    pub journal_abbreviations: Option<bool>,
    pub delay_updates: Option<bool>,
}

impl Options {
    fn over(self, app: FieldsApp, snapshot: &Snapshot) -> DocumentOptions {
        let codes = snapshot.fields.iter().map(|field| field.code.as_str());
        let now = Field::document_preferences(app, snapshot.prefs.as_deref(), codes).map_or_else(
            || DocumentOptions {
                journal_abbreviations: true,
                ..DocumentOptions::default()
            },
            |(_, _, options)| options,
        );
        DocumentOptions {
            include_url: self.include_url.unwrap_or(now.include_url),
            journal_abbreviations: self.journal_abbreviations.unwrap_or(now.journal_abbreviations),
            delay_updates: self.delay_updates.unwrap_or(now.delay_updates),
        }
    }
}

/// What a finished command did. Every write landed, apart from fields kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    #[serde(skip)]
    pub change: Option<ibis_core::contract::Fingerprint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<ibis_core::contract::write::Claim>,
    pub written: usize,
    pub kept: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style_back: Option<String>,
    /// The style leaves out pages the person entered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unprinted: bool,
    /// Those of `kept` whose text the person changed.
    #[serde(skip_serializing_if = "is_zero")]
    pub edited: usize,
    /// Those of `kept` whose text holds more than Ibis can write again.
    #[serde(skip_serializing_if = "is_zero")]
    pub held: usize,
    /// Names the edited ones that are out of date by now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// Names the references the current library does not have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
    /// The library could not be read, so the document kept its own details.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub outdated: bool,
    /// Track Changes is on, and does not show what Ibis rewrote.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tracked: bool,
    /// Which fields were kept, for an app that offers to settle them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Left>,
    /// The bibliography is among them, so it lacks the works cited since.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub list_kept: bool,
    /// What the first damaged citation shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damaged: Option<String>,
}

impl Outcome {
    pub(super) fn back(claims: Vec<ibis_core::contract::write::Claim>) -> Result<Self, Problem> {
        use ibis_core::contract::write::Became;
        let written = claims.iter().filter(|c| c.is == Became::TakenBack).count();
        if claims
            .iter()
            .any(|claim| matches!(claim.is, Became::Unknown | Became::Done))
        {
            return Err(Problem::ChangeUnconfirmed);
        }
        Ok(Self {
            written,
            kept: claims.len() - written,
            warning: crate::catalogue::left(None, &[], &claims),
            claims,
            ..Self::default()
        })
    }
}

/// A field left as it was, and what would settle it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Left {
    #[serde(flatten)]
    pub kept: KeptField,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<super::HeldBy>,
    /// The field to name when the person accepts the correction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<DocField>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes the field by reference")]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// A refusal as the problem it is.
pub fn answered(result: FieldsResult) -> Result<FieldsAnswer, Problem> {
    match result {
        FieldsResult::Refreshed(answer) => Ok(*answer),
        FieldsResult::Refused(FieldsRefusal::UnknownStyle(style)) => Err(Problem::MissingStyle(style)),
        FieldsResult::Refused(FieldsRefusal::Damaged { message, .. }) => Err(Problem::Damaged(message)),
        FieldsResult::Refused(refusal) => Err(Problem::Refused(
            serde_json::to_value(&refusal)
                .ok()
                .and_then(|value| value["reason"].as_str().map(str::to_owned))
                .unwrap_or_else(|| "unknown".to_owned()),
        )),
    }
}

/// An entry of the bibliography: its name, its text in the style, and the
/// person's words for it, which are empty when it is left out.
pub type Entry = (String, String, Option<String>);

/// The document's bibliography and the entries in it. Nothing is written.
pub fn entries(
    snapshot: &Snapshot,
    app: FieldsApp,
    fields: &mut Fields<'_>,
) -> Result<(DocField, Vec<Entry>), Problem> {
    let none = || Problem::Refused("no-entries".into());
    let list = snapshot.fields.iter().find(|field| field.code.contains("ZOTERO_BIBL "));
    let list = list.ok_or_else(none)?;
    let look = FieldSet::EditBibliography(BTreeMap::new());
    let answer = answered(fields(
        &FieldsRequest {
            // Zotero's consent is asked for once something is to be written.
            adopt_zotero: true,
            current_library: false,
            app,
            prefs: snapshot.prefs.clone(),
            style: None,
            default_style: false,
            locale: None,
            places: None,
            fields: snapshot
                .fields()
                .map(|mut field| {
                    field.set = (field.id == list.id).then(|| look.clone());
                    field
                })
                .collect(),
        },
        None,
    )?)?;
    if let Some(kept) = answer.kept.iter().find(|kept| kept.id == list.id) {
        let held = kept.reason == KeptReason::Held;
        return Err(Problem::Refused(if held { "kept-held" } else { "kept-edited" }.into()));
    }
    if answer.entries.is_empty() {
        return Err(none());
    }
    Ok((list.clone(), answer.entries))
}

/// Runs `command` on a `document` in `app`, asking `fields` what to write. In
/// Writer and Google Docs a field's code stands without Word's `ADDIN`.
pub fn run(
    document: &mut dyn Document,
    app: FieldsApp,
    command: Command,
    look: &Look,
    fields: &mut Fields<'_>,
) -> Result<Outcome, Problem> {
    run_shown(document, app, command, look, fields, None)
}

pub fn run_shown(
    document: &mut dyn Document,
    app: FieldsApp,
    command: Command,
    look: &Look,
    fields: &mut Fields<'_>,
    shown: Option<&serde_json::Value>,
) -> Result<Outcome, Problem> {
    document.undo_step(true)?;
    let outcome = Steps {
        document,
        app,
        look,
        fields,
        library: matches!(command, Command::RefreshFromLibrary),
    }
    .run(command, shown);
    let closed = document.undo_step(false);
    if outcome.is_ok() && closed.is_err() {
        return Err(Problem::ChangeUnconfirmed);
    }
    outcome
}

struct Steps<'a, 'b> {
    document: &'a mut dyn Document,
    app: FieldsApp,
    look: &'a Look,
    fields: &'a mut Fields<'b>,
    library: bool,
}

impl Steps<'_, '_> {
    fn ask(&mut self, snapshot: &Snapshot, set: Option<(&str, &FieldSet)>) -> Result<FieldsAnswer, Problem> {
        self.ask_with(snapshot, set, false, None)
    }

    fn ask_with(
        &mut self,
        snapshot: &Snapshot,
        set: Option<(&str, &FieldSet)>,
        adopt_zotero: bool,
        places: Option<Vec<CitationPlace>>,
    ) -> Result<FieldsAnswer, Problem> {
        let fields = snapshot.fields().map(|mut field| {
            field.set = set.filter(|(id, _)| *id == field.id).map(|(_, set)| set.clone());
            field
        });
        let request = FieldsRequest {
            adopt_zotero,
            current_library: self.library,
            app: self.app,
            prefs: snapshot.prefs.clone(),
            style: self.look.style.clone(),
            default_style: !self.look.restyle,
            locale: self.look.locale.clone(),
            places,
            fields: fields.collect(),
        };
        let options = self.look.options.map(|options| options.over(self.app, snapshot));
        answered((self.fields)(&request, options)?)
    }

    /// Asks once more when the document's citations are Zotero's and the person
    /// says yes. That covers this very snapshot, and nothing moves on its strength.
    fn ask_or_adopt(
        &mut self,
        snapshot: &Snapshot,
        set: Option<(&str, &FieldSet)>,
    ) -> Result<(FieldsAnswer, bool), Problem> {
        match self.ask(snapshot, set) {
            Err(Problem::Refused(reason)) if reason == "zotero-confirmation" && !self.look.restyle => {
                self.document.confirm_zotero()?;
                Ok((self.ask_with(snapshot, set, true, None)?, true))
            }
            answer => Ok((answer?, false)),
        }
    }

    fn run(mut self, command: Command, shown: Option<&serde_json::Value>) -> Result<Outcome, Problem> {
        let snapshot = self.document.read()?;
        if self.document.host() == Some(FieldsApp::Word)
            && !matches!(command, Command::Undo)
            && let Some(settings) = self.document.settings()
            && let Ok(page) = super::record::read(self.app, &snapshot, None)
            && !page.marks.is_empty()
            && crate::logbook::Logbook::beside(&settings)
                .reconnect(&page, None)
                .map_err(|_| Problem::ChangeUnconfirmed)?
        {
            return Err(Problem::Halfway);
        }
        if shown.is_some_and(|expected| serde_json::to_value(&snapshot).ok().as_ref() != Some(expected)) {
            return Err(Problem::Changed);
        }
        // The picker has already shown a style. Never silently substitute the
        // document's style for it, even after Undo changed the effective style.
        // Elsewhere the document's own style stays in force.
        if self.app == FieldsApp::Word
            && matches!(command, Command::InsertResolved(_) | Command::Correct(_))
            && let Some(preview) = &self.look.style
            && snapshot.style(self.app).is_some_and(|style| style != *preview)
        {
            return Err(Problem::Changed);
        }
        match command {
            Command::Link(links) if self.app == FieldsApp::Word => {
                let answer = super::typed::links(&snapshot, &links, self.look, self.fields)?;
                let ids: Vec<_> = links.iter().map(|row| row.id.as_str()).collect();
                save(self.document, &snapshot, &answer, &ids, None)
            }
            Command::Link(_) => Err(Problem::Changed),
            Command::Transfer { prefs, fields } => {
                let importing = self.app == FieldsApp::GoogleDocs;
                if !matches!(self.app, FieldsApp::GoogleDocs | FieldsApp::Word)
                    || fields.is_empty()
                    || fields.len() != snapshot.fields.len()
                    || fields.iter().zip(&snapshot.fields).any(|(new, old)| {
                        let spot = crate::service::document::spot;
                        new.id != old.id
                            || old.held
                            || new.note != old.note
                            || spot(&new.code).is_none()
                            || spot(&new.code) != spot(&old.code)
                            || importing && (old.text != new.text || old.code != new.code)
                    })
                {
                    return Err(Problem::Changed);
                }
                let copy = Snapshot {
                    prefs: Some(prefs),
                    fields,
                    ..snapshot.clone()
                };
                let (mut answer, _) = self.ask_or_adopt(&copy, None)?;
                if importing {
                    self.document.locate_import()?;
                }
                if answer.edits.len() != snapshot.fields.len() || !answer.steps.is_empty() {
                    return Err(Problem::Changed);
                }
                for edit in &mut answer.edits {
                    let old = snapshot
                        .fields
                        .iter()
                        .find(|f| f.id == edit.id)
                        .ok_or(Problem::Changed)?;
                    if edit.code_only && edit.text != old.text {
                        return Err(Problem::Changed);
                    }
                    edit.expect.clone_from(&old.code);
                }
                store(self.document, &snapshot, &answer, None)
            }
            Command::Unlink => {
                self.document.unlink(&snapshot)?;
                Ok(Outcome {
                    written: snapshot.fields.len(),
                    ..Outcome::default()
                })
            }
            Command::Undo => self.document.take_back(&snapshot, UndoTarget::Last, self.fields),
            Command::UndoOffered(id) => self.document.take_back(&snapshot, UndoTarget::Picker(&id), self.fields),
            Command::Refresh | Command::RefreshFromLibrary => self.refresh(&snapshot),
            Command::Correct(crate::Corrected { asked, cites, unsorted }) => {
                let field = snapshot
                    .find_asked(self.app, &asked)
                    .ok_or(Problem::Refused("citation-changed".into()))?;
                if field.text != asked.text {
                    return Err(Problem::Refused("kept-edited".into()));
                }
                let set = FieldSet::Correct { cites, unsorted };
                let (answer, _) = self.ask_or_adopt(&snapshot, Some((&field.id, &set)))?;
                store(self.document, &snapshot, &answer, None)
            }
            Command::Revise(original, set) => {
                let same = |field: &&DocField| {
                    field.id == original.id
                        && field.code == original.code
                        && field.text == original.text
                        && field.held == original.held
                };
                if !snapshot.fields.iter().any(|field| same(&field)) {
                    return Err(Problem::Changed);
                }
                let (answer, _) = self.ask_or_adopt(&snapshot, Some((&original.id, &set)))?;
                store(self.document, &snapshot, &answer, None)
            }
            Command::Insert(references) => self.insert(&snapshot, PLACEHOLDER, &FieldSet::Citation(references)),
            Command::InsertResolved(references) => {
                self.insert(&snapshot, PLACEHOLDER, &FieldSet::ResolvedCitation(references))
            }
            Command::Bibliography => self.insert(&snapshot, BIBLIOGRAPHY, &FieldSet::Bibliography),
        }
    }

    fn refresh(mut self, snapshot: &Snapshot) -> Result<Outcome, Problem> {
        if snapshot.fields.is_empty() && !self.look.changes() {
            let lost = snapshot.prefs.is_some() && self.ask(snapshot, None).is_ok_and(|answer| answer.lost);
            return Err(Problem::Refused(
                if lost { "citations-lost" } else { "no-citations" }.into(),
            ));
        }
        let (answer, adopted) = self.ask_or_adopt(snapshot, None)?;
        if adopted || answer.move_fields.is_empty() {
            return store(self.document, snapshot, &answer, None);
        }
        // Field numbers are positions. A newly inserted field must never
        // inherit a move intended for the previous occupant.
        if !self.document.checks_last_read() {
            snapshot.check(&self.document.read()?)?;
        }
        let mut places = self.document.places(answer.notes, &answer.move_fields)?;
        self.document.check_places(snapshot)?;
        // A kept result keeps all its formatting in Word. A note can
        // leave only as a whole, including every field it contains.
        let mut measured = snapshot.clone();
        if self.app == FieldsApp::Word {
            let kept: HashSet<_> = answer.kept.iter().map(|field| &field.id).collect();
            places.retain(|place| !place.ids.iter().any(|id| kept.contains(id)));
            let mut fixed: HashSet<_> = answer.move_fields.iter().collect();
            for id in places.iter().flat_map(|place| &place.ids) {
                fixed.remove(id);
            }
            for field in &mut measured.fields {
                field.fixed |= fixed.contains(&field.id);
            }
        }
        // This answer is whole: the moves, and every field as they leave the
        // document. So once the document starts to change, only the document
        // itself can stop it.
        let answer = self.ask_with(&measured, None, false, Some(places.clone()))?;
        if answer.steps.is_empty() {
            return store(self.document, snapshot, &answer, None);
        }
        save(
            self.document,
            snapshot,
            &answer,
            &[],
            (self.app == FieldsApp::Word).then_some(&places),
        )
    }

    fn insert(mut self, snapshot: &Snapshot, code: &str, set: &FieldSet) -> Result<Outcome, Problem> {
        let bibliography = matches!(set, FieldSet::Bibliography);
        if bibliography && snapshot.fields.iter().any(|field| field.code.contains("ZOTERO_BIBL")) {
            return Err(Problem::Refused("second-bibliography".into()));
        }
        self.document.capture_placement(bibliography)?;
        if matches!(set, FieldSet::ResolvedCitation(_))
            && let Some(id) = self.document.selected_citation(snapshot)?
        {
            let field = snapshot.fields.iter().find(|f| f.id == id).ok_or(Problem::Changed)?;
            if field.held {
                return Err(Problem::Refused("kept-held".into()));
            }
            if !field.code.contains("ZOTERO_ITEM ") {
                return Err(Problem::Selection);
            }
            let (answer, _) = self.ask_or_adopt(snapshot, Some((&id, set)))?;
            return store(self.document, snapshot, &answer, None);
        }
        let code = match self.app {
            FieldsApp::Word => code,
            FieldsApp::Libreoffice | FieldsApp::GoogleDocs => code.trim().trim_start_matches("ADDIN "),
        };
        // Placement needs only the style. Format the references once, in
        // their actual order, after the app has measured the selection.
        let style = self
            .look
            .style
            .clone()
            .filter(|_| self.look.restyle)
            .or_else(|| snapshot.style(self.app))
            .or_else(|| self.look.style.clone());
        let layout = style.and_then(|id| crate::settings::custom_styles::resolve(&id, None).ok());
        let insert = if bibliography {
            Insertion::Bibliography {
                code: code.into(),
                heading: self.ask(snapshot, None)?.bibliography_heading,
            }
        } else {
            let (footnote, raised) = if let Some(style) = layout {
                (style.writes_notes(), style.raises_numbers())
            } else {
                let answer = self.ask(snapshot, None)?;
                (answer.notes, answer.raised)
            };
            Insertion::Citation {
                code: code.into(),
                footnote,
                raised,
            }
        };
        let (next, id) = self.document.project(snapshot, insert.clone())?;
        let consent = self.app == FieldsApp::Libreoffice && matches!(set, FieldSet::ResolvedCitation(_));
        let existing = next.fields.iter().filter(|f| f.id != id);
        let new = next.fields.iter().find(|f| f.id == id).ok_or(Problem::Changed)?;
        // The document says whether it needs the heading.
        let headed = match &insert {
            Insertion::Bibliography { heading, .. } => Some(crate::service::document::with_heading(code, heading)),
            Insertion::Citation { .. } => None,
        };
        let placed = |code: &str| {
            new.code == code
                || self.app == FieldsApp::Libreoffice && super::snapshot::writer_suffix(&new.code, code).is_some()
        };
        if next.name != snapshot.name
            || next.prefs != snapshot.prefs
            || next.fields.len() != snapshot.fields.len() + 1
            || !new.text.is_empty()
            || new.held
            || !placed(code) && !headed.as_deref().is_some_and(placed)
            || existing.zip(&snapshot.fields).any(|(now, old)| {
                now.code != old.code
                    || now.text != old.text
                    || old.held && !now.held
                    || consent && (now.held != old.held || now.fixed != old.fixed)
            })
        {
            return Err(Problem::Changed);
        }
        let (answer, _) = if consent {
            self.ask_or_adopt(&next, Some((&id, set)))?
        } else {
            (self.ask(&next, Some((&id, set)))?, false)
        };
        if let Insertion::Citation { footnote, raised, .. } = insert
            && (answer.notes != footnote || answer.raised != raised)
        {
            return Err(Problem::Changed);
        }
        store(self.document, &next, &answer, Some(&id))
    }
}

impl Outcome {
    // Word numbers fields by position. A correction can follow only a unique field.
    pub(super) fn locate(&mut self, now: &[DocField]) {
        for left in &mut self.left {
            let Some(original) = &left.original else { continue };
            let mut same = now
                .iter()
                .filter(|field| field.code == original.code && field.text == original.text);
            left.original = match (same.next(), same.next()) {
                (Some(field), None) => {
                    left.kept.id.clone_from(&field.id);
                    Some(field.clone())
                }
                _ => None,
            };
        }
    }
}

/// What to say when a change failed after it began: `problem` while the
/// document holds nothing of it, or else that a part of the change is in it. A
/// note made for a citation that never got there counts too.
fn stopped(document: &mut dyn Document, before: &Snapshot, problem: Problem) -> Problem {
    if problem.tracking_off() {
        return problem;
    }
    match document.read() {
        Ok(now) if before.check(&now).is_ok() && before.notes == now.notes => problem,
        _ => Problem::Halfway,
    }
}

/// Stores the document's citations the way `app` does, for a file on its way
/// between Writer and Word. Nothing a person reads changes.
pub fn carry(document: &mut dyn Document, app: FieldsApp) -> Result<Outcome, Problem> {
    let snapshot = document.read()?;
    let fields: Vec<_> = snapshot.fields().collect();
    let (prefs, edits) = Field::carry(app, snapshot.prefs.as_deref(), &fields);
    let prefs = prefs.filter(|prefs| Some(prefs) != snapshot.prefs.as_ref());
    let edits: Vec<_> = edits.iter().map(|edit| Edit::new(edit, &edit.text)).collect();
    // The fields change only their form, so this is no change of the paper to
    // record. A record also refused files with a held citation while saving.
    if !edits.is_empty() || prefs.is_some() {
        document.write(prefs.as_deref().map(pref_pieces).as_deref(), &edits)?;
    }
    Ok(Outcome {
        written: edits.len(),
        tracked: snapshot.tracked,
        ..Outcome::default()
    })
}

/// Writes the answer into the document read as `snapshot`, and only if it
/// still holds exactly that.
pub fn store(
    document: &mut dyn Document,
    snapshot: &Snapshot,
    answer: &FieldsAnswer,
    inserted: Option<&str>,
) -> Result<Outcome, Problem> {
    save(document, snapshot, answer, inserted.as_slice(), None)
}

pub(super) fn save(
    document: &mut dyn Document,
    snapshot: &Snapshot,
    answer: &FieldsAnswer,
    inserted: &[&str],
    places: Option<&[CitationPlace]>,
) -> Result<Outcome, Problem> {
    let write = |document: &mut dyn Document, prefs: Option<String>| {
        let mut answer = answer.clone();
        if let Some(prefs) = prefs {
            answer.prefs = prefs;
        }
        if answer.steps.is_empty() {
            return write_fields(document, snapshot, &answer, inserted);
        }
        let moved = match document.move_fields(&answer) {
            Err(problem) if problem.refused() => return Err(problem),
            // The pane can lose the reply to a completed move. Only
            // follow it if every field and note landed as planned.
            Err(error @ (Problem::Word(_) | Problem::ChangeUnconfirmed)) if places.is_some() => read_word(document)
                .and_then(|now| {
                    if now.notes == snapshot.notes && snapshot.check(&now).is_ok() {
                        Err(error)
                    } else {
                        Ok(now)
                    }
                }),
            converted => converted.and_then(|()| read_word(document)),
        };
        moved
            .and_then(|moved| {
                let answer = snapshot.follow(&moved, answer, places)?;
                write_fields(document, &moved, &answer, &[])
            })
            .map_err(|problem| stopped(document, snapshot, problem))
    };
    if let Some(app) = document.host()
        && (!answer.steps.is_empty() || !answer.edits.is_empty() || snapshot.prefs.as_ref() != Some(&answer.prefs))
    {
        let plan = super::record::Plan::new(
            app,
            snapshot,
            None,
            inserted,
            Some(&answer.prefs),
            &answer.edits,
            &answer.steps,
        )?;
        return plan.apply(app, document, |doc, prefs, permit| {
            if app == FieldsApp::Word
                && let Some(places) = places
            {
                let mut plan = answer.clone();
                plan.prefs = prefs;
                return super::record::restyle_word(doc, snapshot, &plan, places, permit);
            }
            write(doc, Some(prefs))
        });
    }
    let mut outcome = write(document, None)?;
    if !inserted.is_empty() && outcome.left.iter().any(|left| left.original.is_some()) {
        outcome.locate(&document.read().map(|s| s.fields).unwrap_or_default());
    }
    Ok(outcome)
}

pub(super) fn read_word(doc: &mut dyn Document) -> Result<Snapshot, Problem> {
    match doc.read() {
        Err(Problem::Word(_) | Problem::ReadTimedOut) => doc.read(),
        result => result,
    }
}

pub(super) fn write_fields(
    document: &mut dyn Document,
    snapshot: &Snapshot,
    answer: &FieldsAnswer,
    inserted: &[&str],
) -> Result<Outcome, Problem> {
    let prefs = (Some(&answer.prefs) != snapshot.prefs.as_ref()).then(|| pref_pieces(&answer.prefs));
    if (!document.checks_last_read() && inserted.is_empty()) || (prefs.is_none() && answer.edits.is_empty()) {
        snapshot.check(&document.read()?)?;
    }
    let edits: Vec<Edit> = answer
        .edits
        .iter()
        .map(|edit| {
            let old = snapshot
                .fields
                .iter()
                .find(|field| field.id == edit.id)
                .map_or("", |field| field.text.as_str());
            Edit::new(edit, old)
        })
        .collect();
    if inserted.iter().any(|&id| !edits.iter().any(|edit| edit.id == id)) {
        return Err(Problem::Refused("citation-unavailable".into()));
    }
    if prefs.is_some() || !edits.is_empty() || document.linking() {
        match document.write(prefs.as_deref(), &edits) {
            // The native host still has to return every field and this
            // write's mark to Plan::apply. A lost reply alone decides nothing.
            Err(Problem::ChangeUnconfirmed) if document.host().is_some() && answer.steps.is_empty() => {}
            Err(problem) if problem.tracking_off() => return Err(problem),
            Err(problem) if problem.refused() => return Err(problem),
            Err(problem)
                if !inserted.is_empty()
                    || matches!(
                        problem,
                        Problem::ChangeUnconfirmed | Problem::Changed | Problem::Switched
                    ) =>
            {
                return Err(problem);
            }
            Err(problem) if !answer.steps.is_empty() && document.host() == Some(FieldsApp::Word) => {
                return Err(problem);
            }
            Err(problem) => return Err(stopped(document, snapshot, problem)),
            Ok(()) => {}
        }
    }
    Ok(outcome(snapshot, answer, &edits))
}

pub(super) fn outcome(snapshot: &Snapshot, answer: &FieldsAnswer, edits: &[Edit]) -> Outcome {
    let shown = |id: &str| snapshot.fields.iter().find(|field| field.id == id);
    let left: Vec<_> = answer
        .kept
        .iter()
        .map(|kept| Left {
            original: kept.correction.as_ref().and_then(|_| {
                let mut field = shown(&kept.id)?.clone();
                if let Some(edit) = edits.iter().find(|edit| edit.id == kept.id) {
                    field.code.clone_from(&edit.code);
                }
                Some(field)
            }),
            cause: shown(&kept.id).and_then(|f| f.cause),
            kept: kept.clone(),
        })
        .collect();
    let count = |reason| left.iter().filter(|left| left.kept.reason == reason).count();
    let list = |id: &str| shown(id).is_some_and(|field| field.code.contains("ZOTERO_BIBL "));
    Outcome {
        written: edits.len(),
        change: None,
        kept: left.len(),
        claims: vec![],
        style_back: answer.style_back.clone(),
        unprinted: !answer.unprinted.is_empty(),
        edited: count(KeptReason::Edited),
        held: count(KeptReason::Held),
        stale: answer.stale.clone(),
        warning: answer.warning.clone(),
        unresolved: answer.unresolved.clone(),
        outdated: answer.outdated,
        tracked: snapshot.tracked,
        list_kept: left
            .iter()
            .any(|left| left.kept.reason == KeptReason::Edited && list(&left.kept.id)),
        damaged: answer.damaged.first().and_then(|id| Some(clipped(&shown(id)?.text))),
        left,
    }
}

/// Enough of a citation to recognise it by.
pub(super) fn clipped(text: &str) -> String {
    if text.chars().count() <= 80 {
        return text.to_owned();
    }
    text.chars().take(79).chain(['…']).collect()
}

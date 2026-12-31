//! Stable names and the two readings of a writing app's fields.
use super::{DocField, Problem, Snapshot, UndoTarget};
use crate::logbook::{
    Change, Document, Edit, Logbook, Step, Text,
    app::{self, Page, Pending},
};
use crate::service::document::{spot, stamp};
use crate::{FieldEdit, FieldsApp, HeadingEdit, MoveStep};
use ibis_core::contract::Fingerprint;
use std::path::Path;

const PREFS: &str = "preferences";

fn text(value: String) -> Text {
    Text {
        bytes: None,
        print: Fingerprint::of_bytes(value.as_bytes()),
        text: Some(value),
    }
}

pub(crate) fn field(code: &str, words: &str, note: bool) -> Result<Text, Problem> {
    use unicode_normalization::UnicodeNormalization;
    let words = words.replace("\r\n", "\n").replace('\r', "\n");
    let raw = serde_json::to_string(&(code, &words, note)).map_err(|_| Problem::Engine)?;
    let mut held = text(raw);
    if let Some(body) = crate::service::document::instruction(code) {
        let same = serde_json::to_vec(&(body, words.nfc().collect::<String>(), note)).map_err(|_| Problem::Engine)?;
        held.print = Fingerprint::of_bytes(&same);
    }
    Ok(held)
}

impl DocField {
    /// The live field can supply the exact code to guard the next write.
    pub fn shows(&self, code: &str, words: &str) -> bool {
        if self.code == code && self.text == words {
            return true;
        }
        matches!((field(&self.code,&self.text,false),field(code,words,false)),
            (Ok(a),Ok(b)) if a.print==b.print)
    }
}

pub(crate) fn spot_name(edit: &Edit) -> String {
    let say = |key| crate::catalogue::say(crate::catalogue::language(), key, &[]);
    match edit.spot.as_str() {
        PREFS => return say("claim-document-settings"),
        "bibliography" => return say("claim-bibliography"),
        spot if !spot.starts_with("citation ") => return spot.into(),
        _ => {}
    }
    [&edit.after, &edit.before]
        .into_iter()
        .flatten()
        .filter_map(|side| serde_json::from_str::<(String, String, bool)>(side.text.as_ref()?).ok())
        .find(|(_, words, _)| !words.trim().is_empty())
        .map_or_else(
            || say("claim-citation"),
            |(_, words, _)| super::steps::clipped(words.trim_end().trim_end_matches('.')),
        )
}

fn parts(value: &str) -> Option<(Fingerprint, Fingerprint)> {
    let (id, mark) = value.split_once(':')?;
    let print = |s: &str| serde_json::from_value(serde_json::Value::from(s)).ok();
    Some((print(id)?, print(mark)?))
}

pub(super) fn read(app: FieldsApp, now: &Snapshot, tab: Option<&Fingerprint>) -> Result<Page, Problem> {
    let (prefs, stamp) = match &now.prefs {
        Some(xml) if !xml.is_empty() => stamp(app, xml, None).ok_or(Problem::Changed)?,
        _ => (String::new(), None),
    };
    let (id, mark) = match stamp {
        Some(value) => {
            let (id, mark) = parts(&value).ok_or(Problem::Changed)?;
            (id, Some(mark))
        }
        None => (app::mark(), None),
    };
    let name = match app {
        FieldsApp::Word => "Word",
        FieldsApp::Libreoffice => "Writer",
        FieldsApp::GoogleDocs => "Google Docs",
    };
    let mut page = Page {
        document: Document::App {
            app,
            id: tab.cloned().unwrap_or(id),
            name: name.into(),
        },
        marks: mark.into_iter().collect(),
        fields: Default::default(),
    };
    if !prefs.is_empty() {
        page.add(PREFS.into(), Some(text(prefs)));
    }
    for f in &now.fields {
        if let Some(name) = spot(&f.code) {
            page.add(
                name,
                if f.held {
                    None
                } else {
                    Some(field(&f.code, &f.text, f.note != 0)?)
                },
            );
        }
    }
    Ok(page)
}

pub(super) struct Plan {
    pub before: Page,
    pub step: Step,
    pub prefs: String,
    /// The citations this change takes out of a note, by the name they keep.
    to_text: std::collections::BTreeSet<String>,
}

impl Plan {
    pub fn new(
        app: FieldsApp,
        now: &Snapshot,
        tab: Option<&Fingerprint>,
        inserted: &[&str],
        prefs: Option<&str>,
        edits: &[FieldEdit],
        moves: &[MoveStep],
    ) -> Result<Self, Problem> {
        let mut original = now.clone();
        original.fields.retain(|f| !inserted.contains(&f.id.as_str()));
        // The renderer gives a pasted citation its own ID. Pair it with
        // the exact old field for this write only. Undo never merges IDs.
        let mut copies = std::collections::BTreeMap::new();
        for edit in edits {
            if inserted.contains(&edit.id.as_str()) {
                continue;
            }
            let Some(old) = spot(&edit.expect) else { continue };
            let name = spot(&edit.code).ok_or(Problem::Changed)?;
            if old == name {
                continue;
            }
            if !now
                .fields
                .iter()
                .any(|f| f.id != edit.id && spot(&f.code).as_ref() == Some(&old))
            {
                return Err(Problem::Changed);
            }
            let f = original
                .fields
                .iter_mut()
                .find(|f| f.id == edit.id)
                .ok_or(Problem::Changed)?;
            let mut prior = field(&f.code, &f.text, f.note != 0)?;
            prior.text = None;
            copies.insert(name.clone(), prior);
            f.code = crate::service::document::with_id(app, &f.code, &name).ok_or(Problem::Changed)?;
        }
        let mut before = read(app, &original, tab)?;
        // Only an explicit replacement can supply a new identity for a
        // truncated code. Its complete old words must still stand once.
        for e in edits {
            if !inserted.contains(&e.id.as_str()) && spot(&e.expect).is_none() {
                let old = unique(&now.fields, &e.id)?;
                if original
                    .fields
                    .iter()
                    .filter(|f| f.code == old.code && f.text == old.text)
                    .count()
                    != 1
                {
                    return Err(Problem::Changed);
                }
                before.add(
                    spot(&e.code).ok_or(Problem::Changed)?,
                    Some(field(&old.code, &old.text, old.note != 0)?),
                );
            }
        }
        let Document::App { id, .. } = &before.document else {
            return Err(Problem::Engine);
        };
        let mark = app::mark();
        let value = format!("{}:{}", id.as_str(), mark.as_str());
        let xml = prefs.or(now.prefs.as_deref()).ok_or(Problem::Changed)?;
        let (prefs, _) = stamp(app, xml, Some(&value)).ok_or(Problem::Changed)?;
        let mut changes = Vec::new();
        let had_prefs = before.fields.contains_key(PREFS);
        let mut add = |name: String, after: Option<Text>, new: bool| -> Result<(), Problem> {
            let mut prior = match before.fields.get(&name) {
                Some(Some(t)) if !new => Some(t.clone()),
                None if new => None,
                _ => return Err(Problem::Changed),
            };
            if changes.iter().any(|e: &Edit| e.spot == name) {
                return Err(Problem::Changed);
            }
            if prior.as_ref().map(|t| &t.print) == after.as_ref().map(|t| &t.print) {
                // A name alone is permanent. Verify the write but never
                // offer to put two copies back under one name.
                let Some(copy) = copies.remove(&name) else {
                    return Ok(());
                };
                before.fields.insert(name.clone(), Some(copy.clone()));
                prior = Some(copy);
            }
            changes.push(Edit {
                spot: name,
                before: prior,
                after,
                at: None,
                needs: vec![],
            });
            Ok(())
        };
        let mut moved = std::collections::BTreeMap::new();
        for step in moves {
            match step {
                MoveStep::ToNote { id, .. } => {
                    moved.insert(id, true);
                }
                MoveStep::ToText { citations } => {
                    moved.extend(citations.iter().map(|one| (&one.id, false)));
                }
            }
        }
        for edit in edits {
            let old = unique(&now.fields, &edit.id)?;
            let name = spot(&edit.code).ok_or(Problem::Changed)?;
            let new = inserted.contains(&edit.id.as_str());
            if old.held || old.code != edit.expect {
                return Err(Problem::Changed);
            }
            let rendered = super::Edit::new(edit, &old.text);
            let shown = if edit.code_only { &old.text } else { &rendered.text };
            let note = moved.remove(&edit.id).unwrap_or(old.note != 0);
            // An empty range has no identity in Google Docs.
            let gone = app == FieldsApp::GoogleDocs && name == "bibliography" && shown.is_empty();
            add(name, (!gone).then(|| field(&edit.code, shown, note)).transpose()?, new)?;
        }
        for id in inserted {
            if edits.iter().any(|e| e.id == *id) {
                continue;
            }
            let old = unique(&now.fields, id)?;
            if old.held || old.text.is_empty() {
                return Err(Problem::Changed);
            }
            add(
                spot(&old.code).ok_or(Problem::Changed)?,
                Some(field(&old.code, &old.text, old.note != 0)?),
                true,
            )?;
        }
        for (id, note) in moved {
            let old = unique(&now.fields, id)?;
            add(
                spot(&old.code).ok_or(Problem::Changed)?,
                Some(field(&old.code, &old.text, note)?),
                false,
            )?;
        }
        let (settings, _) = stamp(app, &prefs, None).ok_or(Problem::Changed)?;
        // The identity of a new document has to survive its first Undo.
        if had_prefs || edits.is_empty() && moves.is_empty() {
            add(PREFS.into(), Some(text(settings)), !had_prefs)?;
        }
        for id in inserted {
            let original = unique(&now.fields, id)?;
            // Some("") is the empty note we made. None leaves the note
            // alone even when the person cited in an empty one.
            if !original.text.is_empty() || original.new_note && original.note != 0 {
                let code = edits.iter().find(|e| e.id == *id).map_or(&original.code, |e| &e.code);
                let name = spot(code).ok_or(Problem::Changed)?;
                changes.iter_mut().find(|c| c.spot == name).ok_or(Problem::Changed)?.at = Some(original.text.clone());
            }
        }
        // A move owns only the space it added or removed. Several fields
        // cannot go back into a single note with the app's move operation.
        for movement in moves {
            let (id, space) = match movement {
                MoveStep::ToNote { id, remove } => (id, remove),
                MoveStep::ToText { citations } => {
                    let [only] = citations.as_slice() else { continue };
                    (&only.id, &only.before)
                }
            };
            let name = spot(&unique(&original.fields, id)?.code).ok_or(Problem::Changed)?;
            changes.iter_mut().find(|e| e.spot == name).ok_or(Problem::Changed)?.at = Some(space.clone());
        }
        let step = Step {
            document: before.document.clone(),
            edits: changes,
            mark,
            relies: vec![],
            created: before.marks.first().filter(|_| app == FieldsApp::Word).cloned(),
            staged: None,
        };
        let to_text = moves
            .iter()
            .filter_map(|step| match step {
                MoveStep::ToText { citations } => Some(citations),
                MoveStep::ToNote { .. } => None,
            })
            .flatten()
            .filter_map(|one| {
                let code = match edits.iter().find(|e| e.id == one.id) {
                    Some(edit) => &edit.code,
                    None => &unique(&now.fields, &one.id).ok()?.code,
                };
                spot(code)
            })
            .collect();
        Ok(Self {
            before,
            step,
            prefs,
            to_text,
        })
    }

    pub fn apply(
        self,
        app: FieldsApp,
        doc: &mut dyn super::Document,
        write: impl FnOnce(
            &mut dyn super::Document,
            String,
            &dyn Fn() -> Result<(), Problem>,
        ) -> Result<super::Outcome, Problem>,
    ) -> Result<super::Outcome, Problem> {
        let settings = doc.settings().ok_or(Problem::Engine)?;
        if self.step.edits.is_empty() {
            return Err(Problem::Changed);
        }
        use crate::write::{Proposals, WriteProblem};
        use std::cell::RefCell;

        let book = Logbook::beside(&settings);
        let files = Proposals::beside(&settings).lock().map_err(|_| Problem::Engine)?;
        if book
            .reconnect(&self.before, Some(&files))
            .map_err(|_| Problem::Changed)?
        {
            return Err(Problem::Halfway);
        }
        let change =
            Change::by_person("fields", self.step.document.place(), vec![self.step]).map_err(|_| Problem::Engine)?;
        // The connection checks the captured selection and the complete
        // reading before writing. A failed read must never reuse the old one.
        let current = RefCell::new(Some(self.before));
        let result = RefCell::new(None);
        let send = RefCell::new(Some(move |permit: &dyn Fn() -> Result<(), Problem>| {
            let mut answer = write(doc, self.prefs, permit);
            let seen = super::steps::read_word(doc).and_then(|mut now| {
                if let Ok(outcome) = &mut answer {
                    outcome.locate(&now.fields);
                    // A citation marked as deleted is held again once it leaves its
                    // note. Compare what stands there all the same.
                    for field in &mut now.fields {
                        field.held &= spot(&field.code).is_none_or(|name| !self.to_text.contains(&name));
                    }
                }
                read(app, &now, None)
            });
            (answer, seen)
        }));
        let client = |request: Option<(&Page, &crate::logbook::Order<'_>)>| {
            if let Some((page, order)) = request {
                let permit = || {
                    order
                        .moves(&page.document)
                        .map(drop)
                        .map_err(|_| Problem::ChangeUnconfirmed)
                };
                let (answer, seen) = send.borrow_mut().take().ok_or(WriteProblem::Changed)?(&permit);
                result.replace(Some(answer));
                current.replace(seen.ok());
            }
            current.borrow().clone().ok_or_else(|| WriteProblem::NotWritten.into())
        };
        let receipt = book.make_in(&files, Some(&client), change, &|| Ok(()));
        let mut outcome = result.into_inner().ok_or(Problem::Changed)??;
        let receipt = receipt.map_err(|_| Problem::ChangeUnconfirmed)?;
        if !ibis_core::contract::write::Claim::all_done(&receipt.claims) {
            return Err(Problem::Halfway);
        }
        outcome.change = Some(receipt.change);
        outcome.claims = receipt.claims;
        Ok(outcome)
    }

    pub fn send(self, settings: &Path) -> Result<(Pending, String), Problem> {
        let pending = Pending::start(settings, &self.before, self.step, "fields").map_err(|_| Problem::Changed)?;
        Ok((pending, self.prefs))
    }
}

// Unlink and file conversion have no mark of their own. Only the open
// app can reverse them. Require both its reply and the new reading.
pub(super) fn one_way(
    settings: &Path,
    app: FieldsApp,
    now: &Snapshot,
    tab: Option<&Fingerprint>,
    converted: Option<&Snapshot>,
) -> Result<Pending, Problem> {
    let mut page = read(app, now, tab)?;
    let spot = page.document.place();
    let evidence = |s: &Snapshot| -> Result<Text, Problem> {
        let bytes = serde_json::to_vec(&(&s.prefs, &s.fields)).map_err(|_| Problem::Engine)?;
        Ok(Text {
            bytes: None,
            text: None,
            print: Fingerprint::of_bytes(&bytes),
        })
    };
    let before = evidence(now)?;
    page.add(spot.clone(), Some(before.clone()));
    let step = Step {
        document: page.document.clone(),
        edits: vec![Edit {
            spot,
            before: Some(before),
            after: converted.map(evidence).transpose()?,
            at: None,
            needs: vec![],
        }],
        mark: app::mark(),
        relies: vec![],
        created: None,
        staged: None,
    };
    Pending::start(
        settings,
        &page,
        step,
        if converted.is_some() { "convert" } else { "unlink" },
    )
    .map_err(refused)
}

fn refused(error: crate::write::WriteError) -> Problem {
    match error.kind() {
        crate::write::WriteProblem::NotSaved | crate::write::WriteProblem::Busy => Problem::Engine,
        crate::write::WriteProblem::NothingToUndo => Problem::Refused("nothing-to-undo".into()),
        _ => Problem::Changed,
    }
}

fn unique<'a>(fields: &'a [DocField], id: &str) -> Result<&'a DocField, Problem> {
    let mut held = fields.iter().filter(|f| f.id == id);
    let field = held.next().ok_or(Problem::Changed)?;
    if held.next().is_some() {
        return Err(Problem::Changed);
    }
    Ok(field)
}

#[derive(Clone)]
pub(super) struct Back {
    pub prefs: String,
    pub edits: Vec<super::Edit>,
    moves: Vec<(String, bool, String)>,
}

impl Back {
    pub fn moves_citations(&self) -> bool {
        !self.moves.is_empty()
    }

    pub fn place(
        &mut self,
        doc: &mut (impl super::Document + ?Sized),
        app: FieldsApp,
        snapshot: &Snapshot,
    ) -> Result<(), Problem> {
        let Some((_, notes, _)) = self.moves.first() else {
            return Ok(());
        };
        let ids: Vec<_> = self.moves.iter().map(|(id, _, _)| id.clone()).collect();
        let places = doc.places(*notes, &ids)?;
        doc.check_places(snapshot)?;
        let mut steps = Vec::new();
        for place in places.iter().rev() {
            let [id] = place.ids.as_slice() else {
                return Err(Problem::Changed);
            };
            let (_, target, space) = self
                .moves
                .iter()
                .find(|(key, _, _)| key == id)
                .ok_or(Problem::Changed)?;
            if target != notes {
                return Err(Problem::Changed);
            }
            steps.push(if *notes {
                if !place.before.ends_with(space) {
                    return Err(Problem::Changed);
                }
                MoveStep::ToNote {
                    id: id.clone(),
                    remove: space.clone(),
                }
            } else {
                if !place
                    .outside
                    .as_ref()
                    .is_some_and(|s| s.chars().all(|c| matches!(c, ' ' | '\u{2}' | '\n' | '\r')))
                {
                    return Err(Problem::Changed);
                }
                MoveStep::ToText {
                    citations: vec![crate::service::document::SpacedCitation {
                        id: id.clone(),
                        before: space.clone(),
                    }],
                }
            });
        }
        if steps.len() != ids.len()
            || ids
                .iter()
                .any(|id| places.iter().filter(|p| p.ids.contains(id)).count() != 1)
        {
            return Err(Problem::Changed);
        }
        doc.convert(&steps)?;
        // Docs sends the moves and fields in a single batch.
        if app != FieldsApp::GoogleDocs {
            let moved = doc.read().map_err(|_| Problem::Halfway)?;
            let plan = crate::FieldsAnswer {
                steps,
                edits: self.edits.iter().map(|e| e.source.clone()).collect(),
                ..Default::default()
            };
            let answer = snapshot
                .follow(&moved, plan, (app == FieldsApp::Word).then_some(&places))
                .map_err(|_| Problem::Halfway)?;
            for (edit, source) in self.edits.iter_mut().zip(answer.edits) {
                *edit = super::Edit::new(&source, &edit.old_text);
            }
        }
        Ok(())
    }
}

impl Back {
    // The logbook keeps the exact words, but not the styled runs. Format
    // the previous document using only its embedded records. Never let a
    // new rendering change the text or code that Undo has permission to write.
    fn format(&mut self, app: FieldsApp, now: &Snapshot, fields: &mut Fields<'_>) {
        let mut changes: std::collections::HashMap<_, _> = self.edits.iter_mut().map(|e| (e.id.clone(), e)).collect();
        let mut prior = Vec::new();
        for mut field in now.fields() {
            if let Some(edit) = changes.get(&field.id) {
                if edit.code.is_empty() {
                    continue;
                }
                field.code.clone_from(&edit.code);
                if !edit.code_only {
                    field.text.clear();
                    field.set = Some(crate::FieldSet::Restore);
                }
            }
            prior.push(field);
        }
        if prior.iter().all(|f| f.set.is_none()) {
            return;
        }
        let request = FieldsRequest {
            app,
            prefs: Some(self.prefs.clone()),
            fields: prior,
            style: None,
            default_style: false,
            locale: None,
            places: None,
            adopt_zotero: false,
            current_library: false,
        };
        let Ok(answer) = fields(&request, None).and_then(answered) else {
            return;
        };
        for rendered in answer.edits {
            let Some(edit) = changes.get_mut(&rendered.id) else {
                continue;
            };
            if !edit.code_only && !rendered.code_only {
                let mut source = edit.source.clone();
                source.paragraphs = rendered.paragraphs;
                source.indent = rendered.indent;
                let formatted = super::Edit::new(&source, &edit.old_text);
                if formatted.text == edit.text {
                    **edit = formatted;
                }
            }
        }
    }
}

// Typing over a citation can erase its Docs range. Put the missing
// citations in their original order for the formatter alone. Only the
// edits approved by Undo can take runs from it, on an exact text match.
fn formatting_copy(now: &Snapshot, original: &[Edit]) -> Snapshot {
    let mut copy = now.clone();
    let mut next = copy.fields.len();
    let positions: std::collections::HashMap<_, _> = now
        .fields
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((spot(&f.code)?, i)))
        .collect();
    for edit in original.iter().rev() {
        if let Some(&index) = positions.get(&edit.spot) {
            next = index;
            continue;
        }
        if edit.spot == PREFS {
            continue;
        }
        let Some(raw) = edit.before.as_ref().and_then(|t| t.text.as_deref()) else {
            continue;
        };
        if let Ok((code, text, note)) = serde_json::from_str::<(String, String, bool)>(raw) {
            copy.fields.insert(
                next,
                DocField {
                    id: format!("missing:{}", edit.spot),
                    code,
                    text,
                    note: u32::from(note),
                    ..DocField::default()
                },
            );
        }
    }
    copy
}

impl Snapshot {
    pub fn undo_offer(&self, settings: &Path) -> Option<Fingerprint> {
        read(FieldsApp::Word, self, None).ok()?.undo_offer(settings)
    }
}

pub(super) fn back(
    settings: &Path,
    app: FieldsApp,
    now: &Snapshot,
    tab: Option<&Fingerprint>,
    target: UndoTarget<'_>,
    fields: &mut Fields<'_>,
) -> Result<app::Reversal<Back>, Problem> {
    let page = read(app, now, tab)?;
    let named = match target {
        UndoTarget::Last => None,
        UndoTarget::Style(id) | UndoTarget::Picker(id) => Some(id),
    };
    if let UndoTarget::Picker(id) = target
        && page.undo_offer(settings).as_ref() != Some(id)
    {
        return Err(Problem::Changed);
    }
    Pending::back(settings, &page, named, |step, original| {
        let Document::App { id, .. } = &step.document else {
            return None;
        };
        let mark = format!("{}:{}", id.as_str(), step.mark.as_str());
        let mut prefs = now.prefs.as_deref()?;
        let mut edits = Vec::new();
        let mut moves = Vec::new();
        for change in &step.edits {
            if change.spot == PREFS {
                prefs = change.before.as_ref()?.text.as_deref()?;
                continue;
            }
            let field = now
                .fields
                .iter()
                .find(|f| spot(&f.code).as_ref() == Some(&change.spot))?;
            let (code, text, note) = match &change.before {
                None => (String::new(), change.at.clone().unwrap_or_default(), field.note != 0),
                Some(t) => serde_json::from_str::<(String, String, bool)>(t.text.as_ref()?).ok()?,
            };
            if note != (field.note != 0) {
                moves.push((field.id.clone(), note, change.at.clone()?));
            }
            let code_only = !code.is_empty() && text == field.text.replace('\r', "\n");
            let paragraphs = if code_only || text.is_empty() {
                vec![]
            } else {
                text.split('\n')
                    .map(|line| {
                        vec![ibis_core::contract::DisplayRun {
                            text: line.to_owned(),
                            ..Default::default()
                        }]
                    })
                    .collect()
            };
            edits.push(super::Edit::new(
                &FieldEdit {
                    id: field.id.clone(),
                    heading: HeadingEdit::between(&field.code, &code),
                    remove_note: change.before.is_none() && change.at.as_deref() == Some("") && field.note != 0,
                    expect: field.code.clone(),
                    code,
                    paragraphs,
                    text,
                    indent: None,
                    code_only,
                },
                &field.text,
            ));
        }
        // Removing a field shifts later ordinals in its story.
        if edits.iter().any(|e| e.code.is_empty()) {
            edits.sort_by_key(|e| std::cmp::Reverse(now.fields.iter().position(|f| f.id == e.id)));
        }
        let (prefs, _) = stamp(app, prefs, Some(&mark))?;
        let mut back = Back { prefs, edits, moves };
        // The named Restore Style offer already checked that every run is plain.
        if !matches!(target, UndoTarget::Style(_)) {
            if app == FieldsApp::GoogleDocs && original.len() != step.edits.len() {
                back.format(app, &formatting_copy(now, original), fields);
            } else {
                back.format(app, now, fields);
            }
        }
        Some(back)
    })
    .map_err(refused)
}

use super::{Command, Fields, Look, Outcome, run, steps::answered};
use crate::{FieldsRequest, FieldsResult};

/// Only a host that can bind this same open window and guard every live
/// range through the write can offer a return.
pub trait StyleDocument: super::Document {
    /// Only after the ordinary restyle has finished.
    fn bind_style_window(&mut self, path: &Path) -> Result<(), Problem>;
    /// On the click, arm the writer with the exact preferences it must recheck.
    fn guard_style_ranges(&mut self, snapshot: &Snapshot, writing: bool) -> Result<(), Problem>;
}

impl super::Edit {
    /// A restore must never select a span, reset a font or reformat the
    /// surrounding paragraph. Only single-line, plain body citations qualify.
    pub fn plain_citation(&self, index: usize) -> bool {
        self.id == format!("b{}", index + 1)
            && !self.code_only
            && self.indent.is_none()
            && self.spans.is_empty()
            && self.expect.trim_start().starts_with("ADDIN ZOTERO_ITEM CSL_CITATION ")
            && [&self.text, &self.old_text]
                .into_iter()
                .all(|s| !s.is_empty() && !s.chars().any(char::is_control))
    }
}

/// A button is bound to the very change it offered.
pub struct StyleUndo(Fingerprint);

fn plain(request: &FieldsRequest, answer: &crate::FieldsAnswer) -> bool {
    let Some(old) = request.confirmed_word_style() else {
        return false;
    };
    let Some(new) = &request.style else { return false };
    old != *new
        && !crate::outputs::is_custom_style(&old)
        && !crate::outputs::is_custom_style(new)
        && !answer.notes
        && !answer.raised
        && answer.steps.is_empty()
        && answer.kept.is_empty()
        && answer.warning.is_none()
        && !answer.lost
        && !answer.outdated
        && answer.unprinted.is_empty()
        && answer.damaged.is_empty()
        && answer.unresolved.is_none()
        && answer.move_fields.is_empty()
        && request.fields.len() == answer.edits.len()
        && request
            .fields
            .iter()
            .zip(&answer.edits)
            .enumerate()
            .all(|(i, (field, edit))| {
                !field.held
                    && !field.fixed
                    && field.note == 0
                    && !field.endnote
                    && field.set.is_none()
                    && field.id == edit.id
                    && field.code == edit.expect
                    && super::Edit::new(edit, &field.text).plain_citation(i)
            })
}

impl StyleUndo {
    fn check(&self, doc: &mut impl StyleDocument, fields: &mut Fields<'_>, writing: bool) -> Result<Snapshot, Problem> {
        let now = doc.read()?;
        let app = FieldsApp::Word;
        let book = Logbook::beside(&doc.settings().ok_or(Problem::Engine)?);
        let record = book.record(&self.0).filter(|r| r.undoable()).ok_or(Problem::Changed)?;
        let [step] = record.change.steps.as_slice() else {
            return Err(Problem::Changed);
        };
        // A later Undo leaves its own mark. As for every other Undo,
        // check the document and the fields, then require this exact offer.
        let page = read(app, &now, None)?;
        if now.tracked
            || now.notes != 0
            || step.edits.len() != now.fields.len() + 1
            || !page
                .look(step)
                .is_ok_and(|seen| seen.now.iter().all(|n| *n == crate::logbook::Now::After))
        {
            return Err(Problem::Changed);
        }
        let prefs = step
            .edits
            .iter()
            .find(|e| e.spot == PREFS)
            .and_then(|e| e.before.as_ref()?.text.as_deref())
            .ok_or(Problem::Changed)?;
        let style = crate::Field::document_style(app, Some(prefs), std::iter::empty()).ok_or(Problem::Changed)?;
        let request = FieldsRequest {
            app,
            prefs: now.prefs.clone(),
            fields: now.fields().collect(),
            style: Some(style),
            default_style: false,
            locale: None,
            places: None,
            adopt_zotero: false,
            current_library: false,
        };
        let answer = answered(fields(&request, None)?)?;
        if !plain(&request, &answer) {
            return Err(Problem::Changed);
        }
        doc.guard_style_ranges(&now, writing)?;
        now.check(&doc.read()?)?;
        Ok(now)
    }

    pub fn apply(self, doc: &mut impl StyleDocument, fields: &mut Fields<'_>) -> Result<Outcome, Problem> {
        let now = self.check(doc, fields, true)?;
        doc.take_back(&now, UndoTarget::Style(&self.0), fields).map_err(|e| {
            if matches!(e, Problem::Word(_) | Problem::ChangeUnconfirmed) {
                Problem::Halfway
            } else {
                e
            }
        })
    }
}

pub fn restyle(
    doc: &mut impl StyleDocument,
    path: &Path,
    style: &str,
    fields: &mut Fields<'_>,
) -> Result<(Outcome, Option<StyleUndo>), Problem> {
    let mut safe = false;
    let outcome = run(
        doc,
        FieldsApp::Word,
        Command::Refresh,
        &Look::new(Some(style), true),
        &mut |request, options| {
            let result = fields(request, options)?;
            safe = matches!(&result, FieldsResult::Refreshed(a) if plain(request,a));
            Ok(result)
        },
    )?;
    let offer = outcome.change.clone().map(StyleUndo).filter(|undo| {
        safe && !outcome.tracked && doc.bind_style_window(path).is_ok() && undo.check(doc, fields, false).is_ok()
    });
    Ok((outcome, offer))
}

// A move and a refill share one permit. Never press Word's Undo: the
// top of its stack may already belong to someone else. Finish only an
// exact prefix of the approved moves, from the last place to the first.
pub(super) fn restyle_word(
    doc: &mut dyn super::Document,
    before: &Snapshot,
    answer: &crate::FieldsAnswer,
    places: &[crate::CitationPlace],
    permit: &dyn Fn() -> Result<(), Problem>,
) -> Result<super::Outcome, Problem> {
    use super::steps::{outcome, read_word, write_fields};
    let mut change = || {
        let reply = doc.move_fields(answer);
        if let Err(e) = &reply
            && (e.refused() || e.tracking_off())
        {
            return Err(e.clone());
        }
        let mut moved = read_word(doc)?;
        if let Err(e) = reply {
            let done = moved.notes.abs_diff(before.notes);
            if done == 0 || done > answer.steps.len() {
                return Err(e);
            }
            if done < answer.steps.len() {
                if e == Problem::ChangeUnconfirmed {
                    return Err(e);
                }
                let mut first = answer.clone();
                let rest = first.steps.split_off(done);
                before.follow(&moved, first, Some(places))?;
                // The earlier targets retain their numbers. Check their
                // surroundings too, including every word outside a note.
                let ids: Vec<_> = rest
                    .iter()
                    .rev()
                    .flat_map(|step| match step {
                        MoveStep::ToNote { id, .. } => vec![id.clone()],
                        MoveStep::ToText { citations } => citations.iter().map(|c| c.id.clone()).collect(),
                    })
                    .collect();
                let fresh = doc.places(answer.notes, &ids)?;
                if !fresh.iter().all(|p| places.contains(p)) || !fresh.iter().flat_map(|p| &p.ids).eq(&ids) {
                    return Err(Problem::Changed);
                }
                doc.check_places(&moved)?;
                permit()?;
                doc.convert(&rest)?;
                moved = read_word(doc)?;
            }
        }
        let refill = before.follow(&moved, answer.clone(), Some(places))?;
        permit()?;
        match write_fields(doc, &moved, &refill, &[]) {
            Ok(result) => Ok(result),
            Err(e) if e.refused() || e.tracking_off() => Err(e),
            Err(e) => {
                let now = read_word(doc)?;
                let mut expected = moved.clone();
                let mut pending = Vec::new();
                let mut edits = Vec::new();
                for source in &refill.edits {
                    let field = expected
                        .fields
                        .iter_mut()
                        .find(|f| f.id == source.id)
                        .ok_or(Problem::Changed)?;
                    let actual = now.fields.iter().find(|f| f.id == source.id).ok_or(Problem::Changed)?;
                    let edit = super::Edit::new(source, &field.text);
                    let result = if source.code_only { &field.text } else { &edit.text };
                    if pending.is_empty() && actual.shows(&source.code, result) {
                        field.code.clone_from(&actual.code);
                        field.text.clone_from(&actual.text);
                    } else {
                        pending.push(edit.clone());
                    }
                    edits.push(edit);
                }
                if now.notes != expected.notes {
                    return Err(Problem::Changed);
                }
                if now.prefs.as_ref() == Some(&refill.prefs) && pending.is_empty() {
                    expected.prefs.clone_from(&now.prefs);
                }
                expected.check(&now)?;
                if !pending.is_empty() || now.prefs.as_ref() != Some(&refill.prefs) {
                    if e == Problem::ChangeUnconfirmed {
                        return Err(e);
                    }
                    permit()?;
                    doc.write(Some(&super::pref_pieces(&refill.prefs)), &pending)?;
                }
                Ok(outcome(&moved, &refill, &edits))
            }
        }
    };
    change().map_err(|error| {
        if error.tracking_off() {
            return error;
        }
        let Ok(now) = read_word(doc) else {
            return Problem::ChangeUnconfirmed;
        };
        if now.name != before.name {
            return Problem::ChangeUnconfirmed;
        }
        if now.notes == before.notes && before.check(&now).is_ok() {
            return error;
        }
        let mut fields = [Vec::new(), Vec::new(), Vec::new()];
        for field in &now.fields {
            let state = if before.fields.iter().any(|old| old.shows(&field.code, &field.text)) {
                0
            } else if answer.edits.iter().any(|new| field.shows(&new.code, &new.text)) {
                1
            } else {
                2
            };
            fields[state].push(field.id.as_str());
        }
        let [old, new, other] = fields.map(|ids| if ids.is_empty() { "–".into() } else { ids.join(", ") });
        let prefs = if now.prefs == before.prefs {
            "before"
        } else if now.prefs.as_ref() == Some(&answer.prefs) {
            "after"
        } else {
            "unknown"
        };
        Problem::Damaged(crate::catalogue::say(
            crate::catalogue::language(),
            "claim-word-interrupted",
            &[
                ("old", &old),
                ("new", &new),
                ("other", &other),
                ("notes", &now.notes.to_string()),
                ("prefs", prefs),
            ],
        ))
    })
}

//! Stable names and the two readings of a writing app's fields.
use super::{DocField, Problem, Snapshot};
use crate::logbook::{
    Change, Document, Edit, Logbook, Step, Text,
    app::{self, Page, Pending},
};
use crate::service::document::{spot, stamp};
use crate::{FieldEdit, FieldsApp, MoveStep};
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

fn field(code: &str, words: &str, note: bool) -> Result<Text, Problem> {
    let held = (code, words.replace('\r', "\n"), note);
    serde_json::to_string(&held).map(text).map_err(|_| Problem::Engine)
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
        let mut before = read(app, &original, tab)?;
        for edit in edits {
            if let Some(name) = spot(&edit.expect)
                && before.fields.get(&name) == Some(&None)
            {
                let claim = ibis_core::contract::write::Claim {
                    spot: name,
                    is: ibis_core::contract::write::Became::Changed,
                    by: None,
                    folder_asked: false,
                };
                return Err(crate::catalogue::left(None, &[], &[claim]).map_or(Problem::Changed, Problem::Damaged));
            }
        }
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
        let mut add = |name: String, after: Option<Text>, new: bool| -> Result<(), Problem> {
            let prior = match before.fields.get(&name) {
                Some(Some(t)) if !new => Some(t.clone()),
                None if new => None,
                _ => return Err(Problem::Changed),
            };
            if changes.iter().any(|e: &Edit| e.spot == name) {
                return Err(Problem::Changed);
            }
            if prior != after {
                changes.push(Edit {
                    spot: name,
                    before: prior,
                    after,
                    at: None,
                    needs: vec![],
                });
            }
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
            if old.held || old.code != edit.expect || (!new && spot(&old.code).is_some_and(|id| id != name)) {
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
        if before.fields.contains_key(PREFS) || edits.is_empty() && moves.is_empty() {
            add(PREFS.into(), Some(text(settings)), !before.fields.contains_key(PREFS))?;
        }
        for id in inserted {
            let original = unique(&now.fields, id)?;
            if !original.text.is_empty() {
                let code = edits.iter().find(|e| e.id == *id).map_or(&original.code, |e| &e.code);
                let name = spot(code).ok_or(Problem::Changed)?;
                changes.iter_mut().find(|c| c.spot == name).ok_or(Problem::Changed)?.at = Some(original.text.clone());
            }
        }
        let step = Step {
            document: before.document.clone(),
            edits: changes,
            mark,
            relies: vec![],
            created: None,
            staged: None,
        };
        Ok(Self { before, step, prefs })
    }

    pub fn apply<T>(
        self,
        app: FieldsApp,
        doc: &mut dyn super::Document,
        write: impl FnOnce(&mut dyn super::Document, String) -> Result<T, Problem>,
    ) -> Result<(T, Fingerprint), Problem> {
        let settings = doc.settings().ok_or(Problem::Engine)?;
        if self.step.edits.is_empty() {
            return Err(Problem::Changed);
        }
        use crate::write::{Proposals, WriteProblem};
        use std::cell::RefCell;

        let book = Logbook::beside(&settings);
        let files = Proposals::beside(&settings).lock().map_err(|_| Problem::Engine)?;
        book.reconnect(&self.before).map_err(|_| Problem::Changed)?;
        let change =
            Change::by_person("fields", self.step.document.place(), vec![self.step]).map_err(|_| Problem::Engine)?;
        // The connection checks the captured selection and the complete
        // reading before writing. A failed read must never reuse the old one.
        let current = RefCell::new(Some(self.before));
        let result = RefCell::new(None);
        let send = RefCell::new(Some(move || {
            let answer = write(doc, self.prefs);
            let seen = doc.read().and_then(|now| read(app, &now, None));
            (answer, seen)
        }));
        let client = |request: Option<(&Page, &crate::logbook::Order<'_>)>| {
            if request.is_some() {
                let (answer, seen) = send.borrow_mut().take().ok_or(WriteProblem::Changed)?();
                result.replace(Some(answer));
                current.replace(seen.ok());
            }
            current.borrow().clone().ok_or_else(|| WriteProblem::NotWritten.into())
        };
        let receipt = book.make_in(&files, Some(&client), change, &|| Ok(()));
        match result.into_inner() {
            Some(answer) => Ok((answer?, receipt.map_err(|_| Problem::ChangeUnconfirmed)?.change)),
            None => Err(Problem::Changed),
        }
    }

    pub fn send(self, settings: &Path) -> Result<(Pending, String), Problem> {
        let pending = Pending::start(settings, &self.before, self.step).map_err(|_| Problem::Changed)?;
        Ok((pending, self.prefs))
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

pub(super) struct Back {
    pub prefs: String,
    pub edits: Vec<super::Edit>,
}

impl Back {
    // The logbook keeps the exact words, but not the styled runs. Format
    // the previous document using only its embedded records. Never let a
    // new rendering change the text or code that Undo has permission to write.
    fn format_bibliography(&mut self, now: &Snapshot, fields: &mut Fields<'_>) {
        let Some(index) = self
            .edits
            .iter()
            .position(|e| !e.code_only && e.code.contains("ZOTERO_BIBL "))
        else {
            return;
        };
        let list = &self.edits[index];
        let changes: std::collections::HashMap<_, _> = self.edits.iter().map(|e| (&e.id, e)).collect();
        let mut prior = Vec::new();
        for mut field in now.fields() {
            if let Some(edit) = changes.get(&field.id) {
                if edit.code.is_empty() {
                    continue;
                }
                field.code.clone_from(&edit.code);
                field.text.clone_from(&edit.source.text);
                if field.id == list.id {
                    field.set = Some(crate::FieldSet::Restore);
                }
            }
            prior.push(field);
        }
        let request = FieldsRequest {
            app: FieldsApp::Word,
            prefs: Some(self.prefs.clone()),
            fields: prior,
            style: None,
            default_style: false,
            locale: None,
            places: None,
            adopt_zotero: false,
            current_library: false,
        };
        if let Ok(answer) = fields(&request, None).and_then(answered)
            && let Some(rendered) = answer.edits.into_iter().find(|e| e.id == list.id && !e.code_only)
        {
            let mut source = list.source.clone();
            source.paragraphs = rendered.paragraphs;
            source.indent = rendered.indent;
            let formatted = super::Edit::new(&source, &list.old_text);
            if formatted.text == list.text {
                self.edits[index] = formatted;
            }
        }
    }
}

pub(super) fn back(
    settings: &Path,
    app: FieldsApp,
    now: &Snapshot,
    tab: Option<&Fingerprint>,
    fields: &mut Fields<'_>,
) -> Result<app::Reversal<Back>, Problem> {
    let page = read(app, now, tab)?;
    Pending::back(settings, &page, |step| {
        let Document::App { id, .. } = &step.document else {
            return None;
        };
        let mark = format!("{}:{}", id.as_str(), step.mark.as_str());
        let mut prefs = now.prefs.as_deref()?;
        let mut edits = Vec::new();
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
                return None;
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
        let mut back = Back { prefs, edits };
        if app == FieldsApp::Word {
            back.format_bibliography(now, fields);
        }
        Some(back)
    })
    .map_err(|_| Problem::Changed)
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
        let page = read(app, &now, None)?;
        if now.tracked
            || now.notes != 0
            || step.edits.len() != now.fields.len() + 1
            || !page.marks.contains(&step.mark)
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
        doc.take_back(&now, fields).map_err(|e| {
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

//! One return to a previous style, inside the helper that changed it.
//! Keep only the old style and a digest of the expected new fields. Prose
//! outside the fields can change without being read back into the document.
use super::steps::{answered, store};
use super::{Command, Document, Edit, Fields, Look, Outcome, Problem, Snapshot, run};
use crate::{Field, FieldsAnswer, FieldsApp, FieldsRequest, FieldsResult};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Only a host that can bind this same open window and guard every live
/// range through the write can offer a return.
pub trait StyleDocument: Document {
    /// Only after the ordinary restyle has finished.
    fn bind_style_window(&mut self, path: &Path) -> Result<(), Problem>;
    /// On the click, arm the writer with the exact preferences it must recheck.
    fn guard_style_ranges(&mut self, snapshot: &Snapshot, writing: bool) -> Result<(), Problem>;
}

pub struct RestoreStyle {
    previous: String,
    expected: [u8; 32],
}

fn fingerprint(prefs: Option<&str>, fields: &[Field]) -> Option<[u8; 32]> {
    let bytes = serde_json::to_vec(&(prefs, fields)).ok()?;
    Some(Sha256::digest(bytes).into())
}

impl Edit {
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

impl RestoreStyle {
    /// Only a complete in-place conversion of an unambiguous style. Require
    /// a checked edit for every field. Bibliographies need paragraph formatting.
    fn after(request: &FieldsRequest, answer: &FieldsAnswer) -> Option<Self> {
        if request.places.is_some()
            || request.current_library
            || request.default_style
            || answer.notes
            || answer.raised
            || !answer.move_fields.is_empty()
            || !answer.steps.is_empty()
            || !answer.kept.is_empty()
            || !answer.damaged.is_empty()
            || !answer.unprinted.is_empty()
            || answer.warning.is_some()
            || answer.unresolved.is_some()
            || answer.outdated
            || answer.lost
            || answer.edits.len() != request.fields.len()
        {
            return None;
        }
        let previous = request.confirmed_word_style()?;
        let target = request.style.as_deref()?;
        if previous == target
            || [previous.as_str(), target]
                .into_iter()
                .any(crate::outputs::is_custom_style)
        {
            return None;
        }
        let mut next = request.clone();
        next.prefs = Some(answer.prefs.clone());
        for (index, (field, edit)) in next.fields.iter_mut().zip(&answer.edits).enumerate() {
            if field.held
                || field.fixed
                || field.note != 0
                || field.endnote
                || field.set.is_some()
                || field.id != edit.id
                || field.code != edit.expect
            {
                return None;
            }
            let write = Edit::new(edit, &field.text);
            if !write.plain_citation(index) {
                return None;
            }
            field.code = write.code;
            field.text = write.text;
        }
        (next.confirmed_word_style()? == target).then_some(Self {
            previous,
            expected: fingerprint(next.prefs.as_deref(), &next.fields)?,
        })
    }

    fn plan(
        &self,
        document: &mut impl StyleDocument,
        fields: &mut Fields<'_>,
        writing: bool,
    ) -> Result<(Snapshot, FieldsAnswer, [u8; 32]), Problem> {
        let now = document.read()?;
        if now.tracked || now.notes != 0 {
            return Err(Problem::Changed);
        }
        let request = FieldsRequest {
            app: FieldsApp::Word,
            prefs: now.prefs.clone(),
            fields: now.fields().collect(),
            style: Some(self.previous.clone()),
            default_style: false,
            locale: None,
            places: None,
            adopt_zotero: false,
            current_library: false,
        };
        if fingerprint(request.prefs.as_deref(), &request.fields) != Some(self.expected) {
            return Err(Problem::Changed);
        }
        let answer = answered(fields(&request, None)?)?;
        let expected = Self::after(&request, &answer).ok_or(Problem::Changed)?.expected;
        document.guard_style_ranges(&now, writing)?;
        Ok((now, answer, expected))
    }

    /// Reformat from today's embedded records. Never replay the dry run.
    pub fn apply(self, document: &mut impl StyleDocument, fields: &mut Fields<'_>) -> Result<Outcome, Problem> {
        let (now, answer, expected) = self.plan(document, fields, true)?;
        let outcome = store(document, &now, &answer, None)?;
        // A successful host call alone does not prove every write landed.
        let after = document.read().map_err(|_| Problem::Halfway)?;
        if after.tracked
            || after.notes != 0
            || fingerprint(after.prefs.as_deref(), &after.fields().collect::<Vec<_>>()) != Some(expected)
        {
            return Err(Problem::Halfway);
        }
        Ok(outcome)
    }
}

pub fn restyle(
    document: &mut impl StyleDocument,
    path: &Path,
    style: &str,
    fields: &mut Fields<'_>,
) -> Result<(Outcome, Option<RestoreStyle>), Problem> {
    let mut candidate = None;
    let outcome = run(
        document,
        FieldsApp::Word,
        Command::Refresh,
        &Look::new(Some(style), true),
        &mut |request, options| {
            let result = fields(request, options)?;
            if let FieldsResult::Refreshed(answer) = &result {
                candidate = RestoreStyle::after(request, answer);
            }
            Ok(result)
        },
    )?;
    // A failed read after a successful change only withdraws the offer.
    let offer = candidate.filter(|intent| {
        !outcome.tracked
            && document.bind_style_window(path).is_ok()
            && intent.plan(document, fields, false).is_ok_and(|(now, _, _)| {
                // The range queries can take long enough for someone to type.
                document
                    .read()
                    .is_ok_and(|latest| !latest.tracked && latest.notes == 0 && now.check(&latest).is_ok())
            })
    });
    Ok((outcome, offer))
}

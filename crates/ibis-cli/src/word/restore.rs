//! One return to a previous style, inside the helper that changed it.
//! Keep only the old style and a digest of the expected new fields. Prose
//! outside the fields can change without being read back into the document.
use super::*;
use sha2::{Digest, Sha256};

/// Only a host that can bind this same open window and guard every live
/// range through the write can offer a return.
pub(crate) trait StyleDocument: Document {
    fn guard_style_ranges(&mut self, count: usize) -> Result<(), Problem>;
}

pub(crate) struct RestoreStyle {
    previous: String,
    expected: [u8; 32],
}

fn fingerprint(request: &FieldsRequest) -> Option<[u8; 32]> {
    let bytes = serde_json::to_vec(&(&request.prefs, &request.fields)).ok()?;
    Some(Sha256::digest(bytes).into())
}

impl RestoreStyle {
    /// Only a complete in-place conversion of an unambiguous style. Require
    /// a checked edit for every field, including any bibliography.
    fn after(request: &FieldsRequest, answer: &FieldsAnswer) -> Option<Self> {
        if request.places.is_some()
            || request.current_library
            || request.default_style
            || answer.notes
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
                .any(ibis_engine::outputs::is_custom_style)
        {
            return None;
        }
        let mut next = request.clone();
        next.prefs = Some(answer.prefs.clone());
        for (field, edit) in next.fields.iter_mut().zip(&answer.edits) {
            if field.held
                || field.fixed
                || field.note != 0
                || field.endnote
                || field.set.is_some()
                || field.id != edit.id
                || field.code != edit.expect
                || edit.code_only
            {
                return None;
            }
            field.code.clone_from(&edit.code);
            field.text = Edit::new(edit, &field.text).text;
        }
        (next.confirmed_word_style()? == target).then_some(Self {
            previous,
            expected: fingerprint(&next)?,
        })
    }

    fn plan(
        &self,
        document: &mut impl StyleDocument,
        fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
    ) -> Result<(Snapshot, FieldsAnswer), Problem> {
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
        if fingerprint(&request) != Some(self.expected) {
            return Err(Problem::Changed);
        }
        let answer = answered(fields(&request)?)?;
        Self::after(&request, &answer).ok_or(Problem::Changed)?;
        document.guard_style_ranges(now.fields.len())?;
        Ok((now, answer))
    }

    /// Reformat from today's embedded records. Never replay the dry run.
    pub(crate) fn apply(
        self,
        document: &mut impl StyleDocument,
        fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
    ) -> Result<Outcome, Problem> {
        let (now, answer) = self.plan(document, fields)?;
        store(document, &now, &answer, None)
    }
}

pub(crate) fn restyle(
    document: &mut impl StyleDocument,
    style: &str,
    fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<(Outcome, Option<RestoreStyle>), Problem> {
    let mut candidate = None;
    let outcome = run(document, Command::Refresh, Some(style), true, &mut |request| {
        let result = fields(request)?;
        if let FieldsResult::Refreshed(answer) = &result {
            candidate = RestoreStyle::after(request, answer);
        }
        Ok(result)
    })?;
    // A failed read after a successful change only withdraws the offer.
    let offer = candidate.filter(|intent| {
        matches!(outcome, Outcome::Written { tracked: false, .. })
            && intent.plan(document, fields).is_ok_and(|(now, _)| {
                // The range queries can take long enough for someone to type.
                document
                    .read()
                    .is_ok_and(|latest| !latest.tracked && latest.notes == 0 && now.check(&latest).is_ok())
            })
    });
    Ok((outcome, offer))
}

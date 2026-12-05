use super::{PickerSession, word};
use crate::picker::{citation_draft, format_scope::can_remember, output_name};
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::picker::{PickerDetails, PickerPeek, PickerPeekRequest, PickerPeekText};
use ibis_core::contract::{CitationForm, EngineError, ErrorCode, OutputSpec};

impl PickerSession {
    pub(in crate::picker) fn peek(
        &self,
        engine: &Engine,
        request: PickerPeekRequest,
    ) -> Result<PickerPeek, EngineError> {
        if self.revision != request.revision || !self.opening.ready() {
            return Err(ErrorCode::BadInput.into());
        }
        let row = self
            .rows()
            .chain(self.added.iter().map(|(row, _)| row))
            .find(|row| row.id == request.item)
            .ok_or(ErrorCode::BadInput)?;
        let lang = self.language;
        let w = |id| word(lang, id, &[]);
        let mut peek = PickerPeek {
            heading: row.kind_label.clone(),
            citation: None,
            entry: None,
            note: None,
        };
        if self.scope.as_ref().is_some_and(|scope| scope.requires_bibliography) {
            peek.note = Some(w("picker-peek-project"));
            return Ok(peek);
        }
        let Some(output) = self
            .format()
            .as_deref()
            .and_then(outputs::find)
            .filter(|output| can_remember(output))
        else {
            peek.note = Some(w("picker-peek-choose-format"));
            return Ok(peek);
        };
        peek.heading = word(lang, "picker-peek-heading", &[("format", &output_name(output, lang))]);
        let render = |form, label| {
            let mut draft = citation_draft([(row, &PickerDetails::default())], &output.id, false);
            draft.form = form;
            let request = crate::citations::draft_request(draft).ok()?;
            let result = engine.cite(&request, &Cancellation::default()).ok()?;
            result.copy_content(1)?;
            Some(PickerPeekText {
                label: w(label),
                text: result.text,
                display: result.display,
            })
        };
        let style = matches!(output.output, OutputSpec::Csl { .. });
        if !output.entries {
            peek.citation = render(CitationForm::Normal, "picker-peek-citation");
        }
        if style {
            peek.entry = render(CitationForm::BibliographyOnly, "picker-peek-entry");
        }
        let note = if (!output.entries && peek.citation.is_none()) || (style && peek.entry.is_none()) {
            Some("picker-peek-unavailable")
        } else if !style {
            Some("picker-peek-no-entry")
        } else if output.entries {
            Some("picker-peek-numbered")
        } else {
            None
        };
        peek.note = note.map(w);
        Ok(peek)
    }
}

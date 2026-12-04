//! Render the highlighted reference outside the citation session.
use super::{output_name, word};
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::picker::{PickerPeek, PickerPeekText, PickerRow};
use ibis_core::contract::*;

#[derive(Default)]
pub(super) struct PeekCache {
    rendered: Option<Rendered>,
    #[cfg(test)]
    pub(super) renders: usize,
}

struct Rendered {
    cite: Fingerprint,
    format: &'static str,
    // An unrelated reference can make a citation key ambiguous.
    library_cite: Option<Fingerprint>,
    language: Language,
    peek: PickerPeek,
}

impl PeekCache {
    pub(super) fn show(
        &mut self,
        engine: &Engine,
        row: &PickerRow,
        format: Option<&str>,
        requires_bibliography: bool,
        language: Language,
    ) -> PickerPeek {
        let output = format.and_then(outputs::find);
        let panel = |note: Option<&str>| PickerPeek {
            item: row.id.clone(),
            heading: output.map_or_else(
                || row.kind_label.clone(),
                |output| {
                    word(
                        language,
                        "picker-peek-heading",
                        &[("kind", &row.kind_label), ("format", &output_name(output, language))],
                    )
                },
            ),
            citation: None,
            entry: None,
            note: note.map(|id| word(language, id, &[])),
        };
        if requires_bibliography {
            return panel(Some("picker-peek-project"));
        }
        let Some(output) = output else {
            return panel(Some("picker-peek-choose-format"));
        };
        let key_output = matches!(output.output, OutputSpec::Key { .. });
        let Some(snapshot) = engine.snapshot().ok().filter(|snapshot| {
            snapshot
                .get(&row.id)
                .is_some_and(|item| item.fingerprints.cite == row.cite)
        }) else {
            return panel(Some("picker-peek-unavailable"));
        };
        let library_cite = key_output.then(|| snapshot.fingerprints().cite.clone());
        if let Some(rendered) = &self.rendered
            && rendered.peek.item == row.id
            && rendered.cite == row.cite
            && rendered.format == output.id
            && rendered.library_cite == library_cite
            && rendered.language == language
        {
            return rendered.peek.clone();
        }

        #[cfg(test)]
        {
            self.renders += 1;
        }
        // Prepared text has no delivery ticket and makes no change to any citation session.
        let mut request = CitationRequest {
            items: vec![CitationItem {
                item: row.id.clone(),
                expected_cite: Some(row.cite.clone()),
                form: None,
                locator: None,
                prefix: vec![],
                suffix: vec![],
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
            }],
            output: OutputSpec::Preset {
                name: output.id.clone(),
            },
            form: CitationForm::Normal,
            keep_order: false,
            strict: false,
            input_language: None,
            output_locale: None,
        };
        let mut peek = panel(None);
        // Numbered styles write an entry when cited in isolation. The document
        // supplies the actual in-text number.
        if !output.entries {
            peek.citation = render(engine, &request);
        }
        if !key_output {
            request.form = CitationForm::BibliographyOnly;
            peek.entry = render(engine, &request);
        }
        let failed = (!output.entries && peek.citation.is_none()) || (!key_output && peek.entry.is_none());
        let note = if failed {
            Some("picker-peek-unavailable")
        } else if key_output {
            Some("picker-peek-no-entry")
        } else if output.entries {
            Some("picker-peek-numbered")
        } else {
            None
        };
        peek.note = note.map(|id| word(language, id, &[]));
        if !failed {
            self.rendered = Some(Rendered {
                cite: row.cite.clone(),
                format: &output.id,
                library_cite,
                language,
                peek: peek.clone(),
            });
        }
        peek
    }
}

fn render(engine: &Engine, request: &CitationRequest) -> Option<PickerPeekText> {
    let result = engine
        .prepare_citation(request, &Cancellation::default())
        .ok()?
        .into_result();
    result.copy_content(1)?;
    Some(PickerPeekText {
        text: result.text,
        display: result.display,
    })
}

use super::{PickerSession, word};
use crate::picker::{citation_draft, format_scope::can_remember, output_name};
use crate::{
    Cancellation, Engine,
    outputs::{self, OutputInfo},
};
use ibis_core::contract::picker::{PickerDetails, PickerPeek, PickerPeekRequest, PickerPeekText};
use ibis_core::contract::{CitationForm, EngineError, ErrorCode, ItemRef, Language, OutputSpec};
use std::collections::HashMap;
use std::sync::mpsc;

type Key = (ItemRef, &'static str);

/// One in-flight render and a bounded cache for the current picker revision.
#[derive(Default)]
pub(super) struct Peeks {
    rendered: HashMap<Key, PickerPeek>,
    work: Option<Work>,
}

struct Work {
    key: Key,
    received: mpsc::Receiver<PickerPeek>,
    cancel: Cancellation,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl PickerSession {
    pub(in crate::picker) fn peek(
        &mut self,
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
            .cloned()
            .ok_or(ErrorCode::BadInput)?;
        let lang = self.language;
        let w = |id| word(lang, id, &[]);
        let mut peek = PickerPeek {
            pending: false,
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
            .map(|output| {
                if output.exports_records {
                    self.scope
                        .as_ref()
                        .and_then(|scope| scope.usual_format.as_deref())
                        .and_then(outputs::find)
                        .filter(|output| can_remember(output))
                        .unwrap_or_else(|| outputs::or_default(None))
                } else {
                    output
                }
            })
            .filter(|output| can_remember(output))
        else {
            peek.note = Some(w("picker-peek-choose-format"));
            return Ok(peek);
        };
        peek.heading = word(lang, "picker-peek-heading", &[("format", &output_name(output, lang))]);
        let key = (request.item, output.id.as_str());
        let peeks = &mut self.peeks;
        if peeks.work.as_ref().is_some_and(|work| work.key != key) {
            peeks.work = None;
        }
        if let Some(rendered) = peeks.rendered.get(&key) {
            return Ok(rendered.clone());
        }
        if let Some(work) = &peeks.work {
            match work.received.try_recv() {
                Ok(rendered) => {
                    peeks.work = None;
                    if peeks.rendered.len() >= 24 {
                        peeks.rendered.clear();
                    }
                    peeks.rendered.insert(key, rendered.clone());
                    return Ok(rendered);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    peek.pending = true;
                    return Ok(peek);
                }
                Err(mpsc::TryRecvError::Disconnected) => peeks.work = None,
            }
        } else {
            let cancel = Cancellation::default();
            let worker = cancel.clone();
            let (send, received) = mpsc::sync_channel(1);
            let engine = engine.clone();
            let initial = peek.clone();
            let locale = self.choices.citation_locale.clone();
            if std::thread::Builder::new()
                .name("ibis-picker-peek".into())
                .spawn(move || {
                    let rendered = render(&engine, lang, initial, &row, output, locale.as_deref(), &worker);
                    let _ = send.send(rendered);
                })
                .is_ok()
            {
                peeks.work = Some(Work { key, received, cancel });
                peek.pending = true;
                return Ok(peek);
            }
        }
        peek.note = Some(w("picker-peek-unavailable"));
        Ok(peek)
    }
}

fn render(
    engine: &Engine,
    lang: Language,
    mut peek: PickerPeek,
    row: &ibis_core::contract::picker::PickerRow,
    output: &OutputInfo,
    locale: Option<&str>,
    cancel: &Cancellation,
) -> PickerPeek {
    let w = |id| word(lang, id, &[]);
    let render = |form, label| {
        cancel.check().ok()?;
        let mut draft = citation_draft([(row, &PickerDetails::default())], &output.id, false);
        draft.form = form;
        draft.output_locale = locale.map(str::to_owned);
        let request = crate::citations::draft_request(draft).ok()?;
        let result = engine.cite(&request, cancel).ok()?;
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
    peek
}

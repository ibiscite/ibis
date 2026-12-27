use super::PickerSession;
use crate::picker::{citation_draft, format_scope::can_remember, output_name};
use crate::{
    Cancellation, Engine,
    outputs::{self, OutputInfo},
};
use ibis_core::contract::picker::{
    PickerDetails, PickerEntry, PickerPeek, PickerPeekRequest, PickerPeekText, PickerSentence,
};
use ibis_core::contract::{CitationForm, EngineError, ErrorCode, ItemRef, Language, OutputSpec};
use std::collections::BTreeMap;
use std::sync::mpsc;

/// The current reference has at most one render and one explicit file request.
/// Replacing the picker revision drops both receivers before any stale delivery.
#[derive(Default)]
pub(super) struct Peeks {
    rendered: BTreeMap<bool, PickerPeek>,
    work: BTreeMap<bool, Work>,
}

struct Work {
    item: ItemRef,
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
        if self.revision != request.revision {
            return Err(ErrorCode::BadInput.into());
        }
        let row = self
            .reference_target()
            .filter(|row| row.id == request.item)
            .cloned()
            .ok_or(ErrorCode::BadInput)?;
        self.early = None;
        self.passage_due = None;
        self.passages = None;
        let lang = self.language;
        let w = |id| crate::catalogue::say(lang, id, &[]);
        let origin = engine.snapshot().ok().and_then(|snapshot| {
            let record = snapshot.get(&row.id)?.object.as_record()?;
            let key = record.citation_key().ok()??;
            let sources = record
                .citation_keys
                .iter()
                .map(|claim| w(claim.source.label_id()))
                .collect::<Vec<_>>()
                .join(", ");
            Some(crate::catalogue::say(
                lang,
                "picker-key-origin",
                &[("key", key), ("sources", &sources)],
            ))
        });
        let sentence = self.peek_sentence(&row.id).cloned();
        use ibis_core::contract::picker::PickerPeekSection::*;
        let mut peek = PickerPeek {
            sentence,
            menu: vec![Key, Citation, Bibliography, Note, History],
            publication: Vec::new(),
            pending: false,
            heading: row.kind_label.clone(),
            citation: None,
            entry: None,
            note: origin,
            file_uri: None,
            history: None,
        };
        let output = self
            .format()
            .as_deref()
            .and_then(outputs::find)
            .map(|output| {
                if output.exports_records {
                    outputs::or_default(self.scope.as_ref().and_then(|scope| scope.usual_format.as_deref()))
                } else {
                    output
                }
            })
            .filter(|output| can_remember(output));
        if let Some(output) = &output {
            peek.heading =
                crate::catalogue::say(lang, "picker-peek-heading", &[("format", &output_name(output, lang))]);
        }
        let include_pdf = request.include_pdf == Some(true);
        let peeks = &mut self.peeks;
        if let Some(rendered) = peeks.rendered.get(&include_pdf) {
            return Ok(rendered.clone());
        }
        if peeks.work.contains_key(&include_pdf) {
            peek.pending = true;
            return Ok(peek);
        }
        let wake = self.wake.clone();
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        let (send, received) = mpsc::sync_channel(1);
        let engine = engine.clone();
        let initial = peek.clone();
        let locale = self.choices.citation_locale.clone();
        if std::thread::Builder::new()
            .name("ibis-picker-peek".into())
            .spawn(crate::catalogue::carried(move || {
                let mut initial = initial;
                if include_pdf {
                    initial.file_uri = engine.picker_file_uri(&row.id, &worker);
                }
                let rendered = render(
                    &engine,
                    lang,
                    initial,
                    &row,
                    output.as_deref(),
                    locale.as_deref(),
                    &worker,
                );
                if send.send(rendered).is_ok()
                    && let Some(wake) = wake
                {
                    wake();
                }
            }))
            .is_ok()
        {
            peeks.work.insert(
                include_pdf,
                Work {
                    item: request.item,
                    received,
                    cancel,
                },
            );
            peek.pending = true;
            return Ok(peek);
        }
        append_note(&mut peek, w("picker-peek-unavailable"));
        Ok(peek)
    }
    pub(in crate::picker) fn take_peek(&mut self, file: bool) -> Option<(u64, ItemRef, PickerPeek)> {
        let work = self.peeks.work.get(&file)?;
        let peek = work.received.try_recv().ok()?;
        let item = work.item.clone();
        self.peeks.work.remove(&file);
        self.peeks.rendered.insert(file, peek.clone());
        Some((self.revision, item, peek))
    }

    fn peek_sentence(&self, item: &ItemRef) -> Option<&PickerSentence> {
        if self.passage_locations.contains_key(item) || self.found.as_ref()?.evidence.pdf_sentences.contains(item) {
            return None;
        }
        self.rows().find(|row| &row.id == item)?.sentence.as_ref()
    }

    pub(crate) fn peek_location(&self, revision: u64, item: &ItemRef) -> Result<PeekLocation, EngineError> {
        if self.revision != revision || self.reference_target().map(|r| &r.id) != Some(item) {
            return Err(ErrorCode::BadInput.into());
        }
        let locator = self
            .pending()
            .into_iter()
            .rev()
            .find(|entry| entry.row.id == *item)
            .and_then(|entry| entry.details.locator);
        let suggestion = self.suggestion_card.as_ref().filter(|card| {
            card.shown.item.as_ref() == Some(item)
                && matches!(
                    card.shown.kind,
                    ibis_core::contract::picker::PickerSuggestionKind::ZoteroHighlight
                )
        });
        let printed = locator
            .or_else(|| suggestion?.entries.first()?.1.locator.clone())
            .filter(|locator| locator.term == ibis_core::contract::LocatorTerm::Page)
            .map(|locator| first_label(&locator.value).to_owned());
        let quote = suggestion
            .map(|card| card.shown.excerpt.clone())
            .filter(|quote| !quote.is_empty());
        Ok(PeekLocation {
            printed,
            quote,
            words: (suggestion.is_none() && self.peek_sentence(item).is_none())
                .then(|| self.words_for(item))
                .flatten(),
        })
    }

    pub(crate) fn shown_passage(&self, item: &ItemRef, words: &str) -> Option<ibis_core::search::Passage> {
        self.rows().find(|row| &row.id == item)?.sentence.as_ref()?;
        if self.words_for(item).as_deref() != Some(words) {
            return None;
        }
        self.passage_locations.get(item).cloned()
    }

    /// The words of the search that lists this row. None when it names a page:
    /// that is where the person wants to be. A page cited before this search is not.
    pub(super) fn words_for(&self, item: &ItemRef) -> Option<String> {
        self.rows().find(|row| &row.id == item)?;
        let named = |entry: &PickerEntry| !entry.added && &entry.row.id == item && entry.details.locator.is_some();
        if self.pending().iter().any(named) {
            return None;
        }
        let section = self
            .found
            .as_ref()?
            .sections
            .iter()
            .find(|section| section.rows.iter().any(|row| &row.id == item));
        section
            .and_then(|section| section.word.clone())
            .or_else(|| self.searched.clone().filter(|words| !words.trim().is_empty()))
    }
}

/// Where Peek opens a PDF.
pub(crate) struct PeekLocation {
    /// The page of the citation or the kept quotation.
    pub printed: Option<String>,
    pub quote: Option<String>,
    /// The search that found the reference.
    pub words: Option<String>,
}

pub(crate) fn render(
    engine: &Engine,
    lang: Language,
    mut peek: PickerPeek,
    row: &ibis_core::contract::picker::PickerRow,
    output: Option<&OutputInfo>,
    locale: Option<&str>,
    cancel: &Cancellation,
) -> PickerPeek {
    let w = |id| crate::catalogue::say(lang, id, &[]);
    if let Ok(snapshot) = engine.snapshot()
        && let Some(item) = snapshot.get(&row.id)
        && item.fingerprints.cite == row.cite
        && let Some(record) = item.object.as_record()
    {
        let text = |name| crate::picker::csl_text(&record.csl, name);
        let publication = [
            text("publisher").filter(|publisher| Some(publisher) != row.journal.as_ref()),
            crate::picker::journal_details(&record.csl, None),
            text("page"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        peek.publication.extend(text("abstract"));
        if !publication.is_empty() {
            peek.publication.push(publication);
        }
        peek.publication.extend(
            ibis_core::identifier::of_record(record)
                .into_iter()
                .map(|id| format!("{} {}", id.kind.to_uppercase(), id.value)),
        );
    }
    let Some(output) = output else {
        append_note(&mut peek, w("picker-peek-choose-format"));
        return peek;
    };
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
            html: result.html,
            rtf: result.rtf,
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
    if let Some(note) = note {
        append_note(&mut peek, w(note));
    }
    peek
}

fn append_note(peek: &mut PickerPeek, note: String) {
    peek.note = Some(
        peek.note
            .take()
            .map_or_else(|| note.clone(), |origin| format!("{origin}\n{note}")),
    );
}

fn first_label(value: &str) -> &str {
    let value = value.trim();
    let numeric = |s: &str| {
        !s.trim().is_empty()
            && s.trim()
                .chars()
                .all(|c| c.is_ascii_digit() || "ivxlcdmIVXLCDM".contains(c))
    };
    if let Some((first, _)) = value.split_once(['–', '—']) {
        first.trim()
    } else if let Some((first, last)) = value.split_once('-')
        && numeric(first)
        && numeric(last)
    {
        first.trim()
    } else {
        value
    }
}

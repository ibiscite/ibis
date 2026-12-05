use super::*;
use crate::picker::RowDetails;
use ibis_sources::zotero_local::{Highlight, LocalZotero};
use std::sync::{Arc, mpsc};

pub(super) struct HighlightRead {
    received: mpsc::Receiver<Option<HighlightCard>>,
    cancel: Cancellation,
}

impl HighlightRead {
    pub(super) fn start(
        engine: &Engine,
        format: Option<String>,
        language: Language,
        details: RowDetails,
    ) -> Option<Self> {
        let (send, received) = mpsc::sync_channel(1);
        let engine = engine.clone();
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        std::thread::Builder::new()
            .name("ibis-picker-highlight".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(3);
                let found = (|| {
                    let (reading, port) = engine.zotero_reading().ok()?;
                    let stopped = worker.clone();
                    let mut zotero = LocalZotero::on_port(port).with_deadline(Duration::from_secs(1));
                    let (library, highlight) = reading
                        .newest_highlight(
                            &mut zotero,
                            Arc::new(move || stopped.is_cancelled() || Instant::now() >= deadline),
                        )
                        .ok()
                        .flatten()?;
                    worker.check().ok()?;
                    HighlightCard::render(&engine, library, highlight, format, language, details, &worker)
                })();
                let _ = send.send(found);
            })
            .ok()?;
        Some(Self { received, cancel })
    }

    pub(super) fn poll(&self) -> Option<Option<HighlightCard>> {
        match self.received.try_recv() {
            Ok(card) => Some(card),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

impl Drop for HighlightRead {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) struct HighlightCard {
    pub(super) shown: PickerHighlight,
    pub(super) row: PickerRow,
    pub(super) locator: Option<Locator>,
    pub(super) format: Option<String>,
    modified: SystemTime,
}

impl HighlightCard {
    pub(super) fn fresh(&self) -> bool {
        fresh(self.modified)
    }

    pub(super) fn render(
        engine: &Engine,
        library: LibraryId,
        highlight: Highlight,
        format: Option<String>,
        language: Language,
        details: RowDetails,
        cancel: &Cancellation,
    ) -> Option<Self> {
        if !fresh(highlight.modified) {
            return None;
        }
        let item = ItemRef {
            library,
            key: highlight.parent_key,
        };
        let snapshot = engine.snapshot().ok()?;
        let row = super::super::row(snapshot.get(&item)?, language, details)?;
        let locator = highlight.page_label.map(|value| Locator {
            term: LocatorTerm::Page,
            value,
        });
        let citation = format.as_ref().and_then(|format| {
            let cite = CitationRequest {
                strict: false,
                items: vec![CitationItem {
                    item: item.clone(),
                    expected_cite: Some(row.cite.clone()),
                    locator: locator.clone(),
                    form: None,
                    prefix: RichText::default(),
                    suffix: RichText::default(),
                    suppress_author: false,
                    annotation: None,
                    expected_annotation_cite: None,
                }],
                form: CitationForm::Normal,
                keep_order: false,
                output: OutputSpec::Preset { name: format.clone() },
                input_language: None,
                output_locale: None,
            };
            let result = engine.cite(&cite, cancel).ok()?;
            result.copy_content(1)?;
            Some(result.text)
        });
        let short = word(language, "locator-short-page", &[]);
        Some(Self {
            shown: PickerHighlight {
                item,
                title: row.title.clone(),
                page: locator.as_ref().map(|locator| format!("{short} {}", locator.value)),
                excerpt: highlight.excerpt,
                citation,
                action_label: word(language, "picker-native-cite-highlight", &[]),
            },
            row,
            locator,
            format,
            modified: highlight.modified,
        })
    }
}

fn fresh(modified: SystemTime) -> bool {
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age < Duration::from_secs(10 * 60))
}

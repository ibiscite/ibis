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
            .spawn(crate::catalogue::carried(move || {
                let deadline = Instant::now() + Duration::from_secs(3);
                let found = (|| {
                    let (reading, port) = engine.zotero_reading().ok()?;
                    let stopped = worker.clone();
                    let zotero = LocalZotero::on_port(port).with_deadline(Duration::from_secs(1));
                    let highlight = reading
                        .newest_highlight(
                            zotero,
                            Arc::new(move || stopped.is_cancelled() || Instant::now() >= deadline),
                        )
                        .ok()
                        .flatten()?;
                    worker.check().ok()?;
                    HighlightCard::render(
                        &engine,
                        highlight,
                        SystemTime::now(),
                        format,
                        language,
                        details,
                        &worker,
                    )
                })();
                let _ = send.send(found);
            }))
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
    pub(super) locator: Locator,
    pub(super) format: Option<String>,
}

impl HighlightCard {
    fn render(
        engine: &Engine,
        (library, highlight): (LibraryId, Highlight),
        read_at: SystemTime,
        format: Option<String>,
        language: Language,
        details: RowDetails,
        cancel: &Cancellation,
    ) -> Option<Self> {
        if !read_at
            .duration_since(highlight.modified)
            .is_ok_and(|age| age < Duration::from_secs(10 * 60))
        {
            return None;
        }
        let locator = Locator {
            term: LocatorTerm::Page,
            value: highlight.page_label.filter(|label| {
                !label.trim().is_empty()
                    && label.len() <= ibis_core::locator::MAX_LOCATOR_LEN
                    && !label.chars().any(char::is_control)
            })?,
        };
        let item = ItemRef {
            library,
            key: highlight.parent_key,
        };
        let snapshot = engine.snapshot().ok()?;
        let row = super::super::row(snapshot.get(&item)?, language, details)?;
        let citation = format.as_ref().and_then(|format| {
            let cite = CitationRequest {
                strict: false,
                items: vec![CitationItem {
                    item: item.clone(),
                    expected_cite: Some(row.cite.clone()),
                    locator: Some(locator.clone()),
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
        let short = crate::catalogue::say(language, "locator-short-page", &[]);
        Some(Self {
            shown: PickerHighlight {
                item,
                title: row.title.clone(),
                page: Some(format!("{short} {}", locator.value)),
                excerpt: highlight.excerpt,
                citation,
                action_label: crate::catalogue::say(language, "picker-native-cite-highlight", &[]),
            },
            row,
            locator,
            format,
        })
    }
}

#[cfg(test)]
#[test]
fn picker_highlight_admitted_at_read_time_stays_actionable_for_the_opening() {
    let (_dir, engine) = crate::picker::tests::two_books();
    let mut session = crate::picker::tests::session(&engine, "apa");
    let snapshot = engine.snapshot().unwrap();
    let item = snapshot.objects()[0].object.id();
    let now = SystemTime::now();
    let modified = now - Duration::from_secs(11 * 60);
    let render = |read_at| {
        HighlightCard::render(
            &engine,
            (
                item.library.clone(),
                Highlight {
                    parent_key: item.key.clone(),
                    page_label: Some("42".into()),
                    excerpt: "An invented highlight".into(),
                    modified,
                },
            ),
            read_at,
            Some("apa".into()),
            Language::English,
            RowDetails::default(),
            &Cancellation::default(),
        )
    };
    assert!(render(now).is_none());
    let earlier = render(now - Duration::from_secs(2 * 60)).unwrap();
    let (send, received) = mpsc::sync_channel(1);
    send.send(Some(earlier)).unwrap();
    session.highlight_read = Some(HighlightRead {
        received,
        cancel: Cancellation::default(),
    });
    let shown = session
        .act(
            &engine,
            PickerIntent::Presentation {
                presentation: PickerPresentation::default(),
            },
        )
        .unwrap();
    assert!(shown.zotero_highlight.is_some());
    let cited = session.act(&engine, PickerIntent::CiteHighlight).unwrap();
    assert!(cited.citation[0].added);
    assert_eq!(cited.citation[0].details.locator.as_ref().unwrap().value, "42");
    assert_eq!(
        cited.screen.preview.unwrap().text,
        shown.zotero_highlight.unwrap().citation.unwrap()
    );
}

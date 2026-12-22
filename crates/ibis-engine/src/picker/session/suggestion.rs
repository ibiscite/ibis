//! The picker's one suggestion: a clue from the app in front, offered as the
//! top row when the picker opens over Zotero. A passage highlighted in
//! Zotero's reader in the last ten minutes comes first, then the references
//! selected in Zotero's window. The Word pane offers the passage only: a
//! selection outlasts the moment it was made. Typing hides it; the engine decides.
use super::*;
use crate::picker::RowDetails;
use ibis_sources::zotero_local::{Highlight, LocalZotero};
use std::sync::{Arc, mpsc};
use std::time::Duration;

pub(in crate::picker) type Completion = (std::sync::Weak<crate::events::Subscription>, u64);

pub(super) struct SuggestionRead {
    received: mpsc::Receiver<Option<SuggestionCard>>,
    cancel: Cancellation,
}

impl SuggestionRead {
    pub(super) fn start(
        engine: &Engine,
        format: Option<String>,
        language: Language,
        details: RowDetails,
        selection_titles: Option<Vec<String>>,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
        change: Option<Completion>,
    ) -> Option<Self> {
        let (send, received) = mpsc::sync_channel(1);
        let engine = engine.clone();
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        std::thread::Builder::new()
            .name("ibis-picker-suggestion".into())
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
                        .flatten();
                    worker.check().ok()?;
                    let now = SystemTime::now();
                    if let Some(card) = highlight.and_then(|highlight| {
                        SuggestionCard::highlight(&engine, highlight, now, format.clone(), language, details, &worker)
                    }) {
                        return Some(card);
                    }
                    let titles = selection_titles?;
                    // Without Better BibTeX, the titles the shell read name the selection.
                    let selected = reading
                        .selected_items(port, Duration::from_secs(1))
                        .or_else(|| titled(&engine, &reading, &titles))?;
                    worker.check().ok()?;
                    SuggestionCard::selection(&engine, selected, format, language, details, &worker)
                })();
                if send.send(found).is_ok() && !worker.is_cancelled() {
                    if let Some(wake) = wake {
                        wake();
                    }
                    if let Some((changes, opening)) = change
                        && let Some(changes) = changes.upgrade()
                    {
                        changes.view(ibis_core::contract::events::Event::WordSuggestion { opening });
                    }
                }
            }))
            .ok()?;
        Some(Self { received, cancel })
    }

    pub(super) fn take(&self) -> Option<Option<SuggestionCard>> {
        match self.received.try_recv() {
            Ok(card) => Some(card),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

impl Drop for SuggestionRead {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// The references Ibis reads from Zotero whose title is exactly one of
/// `titles`, ignoring case, spacing and a closing full stop, in the titles'
/// order. A title two references share names neither.
fn titled(
    engine: &Engine,
    reading: &ibis_sources::zotero_source::ZoteroReading,
    titles: &[String],
) -> Option<Vec<ItemRef>> {
    if titles.is_empty() {
        return None;
    }
    let plain = |title: &str| {
        title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_end_matches('.')
            .to_lowercase()
    };
    let wanted: Vec<String> = titles.iter().map(|title| plain(title)).collect();
    let mut found: Vec<Vec<ItemRef>> = vec![Vec::new(); wanted.len()];
    let snapshot = engine.snapshot().ok()?;
    for object in snapshot.objects() {
        let LibraryObject::Record(record) = &object.object else {
            continue;
        };
        if !reading.reads(&engine.manager_counterpart(&record.id).library) {
            continue;
        }
        let Some(title) = record.csl.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let title = plain(title);
        for (index, wanted) in wanted.iter().enumerate() {
            if *wanted == title {
                found[index].push(record.id.clone());
            }
        }
    }
    Some(
        found
            .into_iter()
            .filter_map(|items| match <[ItemRef; 1]>::try_from(items) {
                Ok([item]) => Some(item),
                Err(_) => None,
            })
            .collect(),
    )
}

pub(super) struct SuggestionCard {
    pub(super) shown: PickerSuggestion,
    /// What citing the suggestion puts in the citation, in order.
    pub(super) entries: Vec<(PickerRow, PickerDetails)>,
    pub(super) format: Option<String>,
}

/// The citation the suggestion would make, in the format the next paste uses.
fn citation(
    engine: &Engine,
    entries: &[(PickerRow, PickerDetails)],
    format: Option<&String>,
    cancel: &Cancellation,
) -> Option<String> {
    let format = format?;
    let cite = CitationRequest {
        strict: false,
        items: entries
            .iter()
            .map(|(row, details)| CitationItem {
                item: row.id.clone(),
                expected_cite: Some(row.cite.clone()),
                locator: details.locator.clone(),
                form: None,
                prefix: RichText::default(),
                suffix: RichText::default(),
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
            })
            .collect(),
        form: CitationForm::Normal,
        keep_order: false,
        output: OutputSpec::Preset { name: format.clone() },
        input_language: None,
        output_locale: None,
    };
    let result = engine.cite(&cite, cancel).ok()?;
    result.copy_content(entries.len())?;
    Some(result.text)
}

impl SuggestionCard {
    fn highlight(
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
        let item = engine.manager_counterpart(&ItemRef {
            library,
            key: highlight.parent_key,
        });
        let snapshot = engine.snapshot().ok()?;
        let row = super::super::row(snapshot.get(&item)?, language, details)?;
        let short = crate::catalogue::say(language, "locator-short-page", &[]);
        let page = format!("{short} {}", locator.value);
        let entries = vec![(
            row,
            PickerDetails {
                locator: Some(locator),
                ..PickerDetails::default()
            },
        )];
        Some(Self {
            shown: PickerSuggestion {
                kind: PickerSuggestionKind::ZoteroHighlight,
                item,
                title: entries[0].0.title.clone(),
                page: Some(page),
                excerpt: highlight.excerpt,
                citation: citation(engine, &entries, format.as_ref(), cancel),
                action_label: crate::catalogue::say(language, "picker-native-cite-highlight", &[]),
            },
            entries,
            format,
        })
    }

    /// The references selected in Zotero's window that Ibis reads, in
    /// Zotero's order; none is no suggestion.
    fn selection(
        engine: &Engine,
        selected: Vec<ItemRef>,
        format: Option<String>,
        language: Language,
        details: RowDetails,
        cancel: &Cancellation,
    ) -> Option<Self> {
        let snapshot = engine.snapshot().ok()?;
        let mut seen = HashSet::new();
        let entries: Vec<(PickerRow, PickerDetails)> = selected
            .iter()
            .filter(|item| seen.insert((*item).clone()))
            .filter_map(|item| {
                super::super::row(
                    snapshot
                        .get(item)
                        .or_else(|| snapshot.get(&engine.manager_counterpart(item)))?,
                    language,
                    details,
                )
            })
            .map(|row| (row, PickerDetails::default()))
            .collect();
        let (first, _) = entries.first()?;
        let (title, excerpt) = if let [(only, _)] = entries.as_slice() {
            (only.title.clone(), only.full_byline.clone())
        } else {
            let titles: Vec<&str> = entries.iter().map(|(row, _)| row.title.as_str()).collect();
            (
                crate::catalogue::count_in(language, "picker-suggestion-zotero-selection", entries.len())?,
                titles.join(" · "),
            )
        };
        Some(Self {
            shown: PickerSuggestion {
                kind: PickerSuggestionKind::ZoteroSelection,
                item: first.id.clone(),
                title,
                page: None,
                excerpt,
                citation: citation(engine, &entries, format.as_ref(), cancel),
                action_label: crate::catalogue::say(language, "picker-native-cite-selection", &[]),
            },
            entries,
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
        SuggestionCard::highlight(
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
    session.suggestion_read = Some(SuggestionRead {
        received,
        cancel: Cancellation::default(),
    });
    session.wake = Some(Arc::new(|| {}));
    let shown = session
        .act(
            &engine,
            PickerIntent::Presentation {
                presentation: PickerPresentation::default(),
            },
        )
        .unwrap();
    assert!(shown.suggestion.is_none());
    let (revision, suggestion) = session.take_suggestion().unwrap();
    assert_eq!(revision, shown.revision);
    assert!(session.take_suggestion().is_none());
    let cited = session.act(&engine, PickerIntent::CiteSuggestion).unwrap();
    assert!(cited.citation[0].added);
    assert_eq!(cited.citation[0].details.locator.as_ref().unwrap().value, "42");
    assert_eq!(
        cited.screen.preview.unwrap().text,
        suggestion.unwrap().citation.unwrap()
    );
}

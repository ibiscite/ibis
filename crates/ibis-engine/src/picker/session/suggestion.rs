//! One local library suggestion per opening. Only an explicit request reads the
//! clipboard. Browser and PDF clues come from the captured foreground window.
use super::*;
use crate::picker::RowDetails;
use crate::picker::connection::DocumentLibrary as ManuscriptOffer;
use ibis_core::identifier::BrowserPage;
use ibis_sources::zotero_local::{Highlight, LocalZotero};
use std::sync::{Arc, mpsc};
use std::time::Duration;

pub(in crate::picker) type Completion = (std::sync::Weak<crate::events::Subscription>, u64);

#[derive(PartialEq, Eq)]
enum Source {
    Zotero,
    Manuscript,
    Reader,
}

pub(super) struct SuggestionRead {
    source: Source,
    received: mpsc::Receiver<Option<SuggestionCard>>,
    cancel: Cancellation,
}

impl SuggestionRead {
    pub(super) fn start(
        engine: &Engine,
        format: Option<String>,
        session: &PickerSession,
        titles: Vec<String>,
        change: Option<Completion>,
    ) -> Option<Self> {
        let language = session.language;
        let details = session.choices.details;
        let selection_titles = (!session.word_pane()).then_some(titles);
        let engine = engine.clone();
        Self::spawn(session, Source::Zotero, change, move |worker| {
            let deadline = Instant::now() + Duration::from_secs(3);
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
                SuggestionCard::highlight(&engine, highlight, now, format.clone(), language, details, worker)
            }) {
                return Some(card);
            }
            let titles = selection_titles?;
            // Without Better BibTeX, the titles the shell read name the selection.
            let selected = reading
                .selected_items(port, Duration::from_secs(1))
                .or_else(|| titled(&engine, &reading, &titles))?;
            worker.check().ok()?;
            SuggestionCard::selection(&engine, selected, format, language, details, worker)
        })
    }

    fn spawn(
        session: &PickerSession,
        source: Source,
        change: Option<Completion>,
        read: impl FnOnce(&Cancellation) -> Option<SuggestionCard> + Send + 'static,
    ) -> Option<Self> {
        let wake = session.wake.clone();
        let (send, received) = mpsc::sync_channel(1);
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        std::thread::Builder::new()
            .name("ibis-picker-suggestion".into())
            .spawn(crate::catalogue::carried(move || {
                let found = read(&worker);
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
        Some(Self {
            source,
            received,
            cancel,
        })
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
        if !reading.reads(&record.id.library) {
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
    document: Option<ManuscriptOffer>,
    pub(super) reader: Option<PickerReaderPage>,
    pub(super) expires: Option<Instant>,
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
                expected_cite: Some(row.cite.clone()),
                locator: details.locator.clone(),
                ..CitationItem::new(row.id.clone())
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

/// A slow library opening keeps the identity and position together. Never
/// retain the tab URL, or interpret a window title as a file or a reference.
pub(super) enum LocalClue {
    Clipboard(String),
    Web {
        source: PickerSuggestionKind,
        page: BrowserPage,
        locator: Option<Locator>,
    },
    Reader(PickerReaderPage),
}

// Also guard scheme-less resolver links: parsing a bare DOI first would
// silently discard a signed query or an unrecognized fragment.
pub(super) fn looks_like_link(text: &str) -> bool {
    if text.contains("://") || text.starts_with("//") {
        return true;
    }
    let Some((host, _)) = text.split_once(['/', '?', '#']) else {
        return false;
    };
    // An address bar may omit the scheme. Slashes in a title, an absolute
    // filename or a DOI (whose suffix may include ? and #) are ordinary text.
    if host.is_empty() || text.chars().any(char::is_whitespace) || host.contains('\\') {
        return false;
    }
    if (host.starts_with("10.") || host.to_ascii_lowercase().starts_with("doi:10."))
        && ibis_core::identifier::public_doi(text).is_some()
    {
        return false;
    }
    host.rsplit_once(':')
        .is_some_and(|(name, port)| !name.is_empty() && port.parse::<u16>().is_ok())
        || text.split_once('?').is_some_and(|(_, query)| query.contains('='))
        || host.contains('.')
        || host.starts_with('[')
        || host
            .split(':')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("localhost"))
}

impl LocalClue {
    fn read(source: PickerSuggestionKind, text: &str) -> Option<Self> {
        use PickerSuggestionKind::*;
        if text.len() > 2048 {
            return None;
        }
        let text = text.trim();
        if text.chars().any(char::is_control) {
            return None;
        }
        match source {
            Browser => Some(Self::Web {
                source,
                page: BrowserPage::read(text).or_else(|| serde_json::from_str(text).ok())?,
                locator: None,
            }),
            Clipboard if looks_like_link(text) => {
                // An explicitly supplied printed locator may follow a URL.
                // The fragment itself only identifies the PDF's physical page.
                let (url, locator) = match text.split_once(", ") {
                    Some((url, place)) => {
                        let (locator, rest) = ibis_core::locator::read_leading(place)?;
                        if locator.term != LocatorTerm::Page || !rest.trim().is_empty() {
                            return None;
                        }
                        (url, Some(locator))
                    }
                    None => (text, None),
                };
                Some(Self::Web {
                    source,
                    page: BrowserPage::read(url)?,
                    locator,
                })
            }
            Clipboard => Some(Self::Clipboard(text.to_owned())),
            _ => None,
        }
    }

    fn source(&self) -> PickerSuggestionKind {
        match self {
            Self::Clipboard(_) => PickerSuggestionKind::Clipboard,
            Self::Web { source, .. } => *source,
            Self::Reader(_) => PickerSuggestionKind::Pdf,
        }
    }
}

impl PickerSession {
    pub(super) fn expire_suggestion(&mut self) -> bool {
        // A local suggestion adds a reference. If it is already staged,
        // accepting a different page would silently retain the old one.
        let expired = self.suggestion_card.as_ref().is_some_and(|card| {
            card.expires.is_some_and(|end| {
                Instant::now() >= end
                    || card
                        .shown
                        .item
                        .as_ref()
                        .is_some_and(|id| self.added_index(id, None).is_some())
            })
        });
        if expired {
            self.clear_suggestion();
        }
        expired
    }

    pub(super) fn suggest(&mut self, engine: &Engine, source: PickerSuggestionKind, text: &str) {
        if let Some(clue) = LocalClue::read(source, text) {
            self.offer_clue(engine, clue, Instant::now() + Duration::from_secs(60));
        } else if self.can_suggest()
            && matches!(source, PickerSuggestionKind::Clipboard | PickerSuggestionKind::Browser)
        {
            self.clear_suggestion();
            if source == PickerSuggestionKind::Clipboard {
                self.set_remark(catalogue::say(self.language, "picker-no-matches", &[]));
            }
        }
    }

    pub(super) fn suggest_reader(&mut self, engine: &Engine, reader: PickerReaderPage) {
        if reader.page > 0 {
            self.offer_clue(
                engine,
                LocalClue::Reader(reader),
                Instant::now() + Duration::from_secs(60),
            );
        }
    }

    fn local_picker(&self) -> bool {
        !self.practice && !self.asked_from_outside() && !self.word_pane()
    }

    /// Choosing a manuscript is also available before the first library.
    pub(super) fn can_choose_manuscript(&self) -> bool {
        // The row explicitly offers a format for this opening. A remembered
        // app format stays saved, but a project owns its bibliography too.
        self.local_picker()
            && !self.opening.explicit_library
            && (self.opening.ready() || self.opening.library.is_none())
            && !self.has_citation()
            && self.draft.held.is_none()
            && self.scope().is_some_and(|scope| scope.project.is_none())
    }

    pub(in crate::picker) fn can_reload_document(&self) -> bool {
        self.local_picker() && self.revision > self.closed_at
    }

    pub(in crate::picker) fn document_format(&self) -> Option<String> {
        self.opening.document_format.clone()
    }

    pub(in crate::picker) fn can_offer_document(&self) -> bool {
        self.can_choose_manuscript()
            && self.palette_input().is_none()
            && self.suggestion_card.is_none()
            && self.suggestion_read.is_none()
            && self.revision > self.closed_at
    }

    pub(in crate::picker) fn read_document(
        &mut self,
        read: impl FnOnce(&Cancellation) -> Option<(ManuscriptOffer, PickerSuggestion)> + Send + 'static,
    ) -> bool {
        self.suggestion_read = SuggestionRead::spawn(self, Source::Manuscript, None, move |cancel| {
            let (offer, shown) = read(cancel)?;
            Some(SuggestionCard::document(offer, shown))
        });
        self.suggestion_read.is_some()
    }

    pub(in crate::picker) fn offer_document(&mut self, document: ManuscriptOffer, shown: PickerSuggestion) {
        self.suggestion_card = Some(SuggestionCard::document(document, shown));
    }

    /// History can be cleared while the disk is answering, even in an opening
    /// without a library. Leave unrelated reader and Zotero checks alone.
    pub(super) fn forget_foreground(&mut self) -> bool {
        let pending = self
            .suggestion_read
            .as_ref()
            .is_some_and(|read| read.source == Source::Manuscript);
        let shown = self.suggestion_card.as_ref().and_then(|card| card.document.as_ref());
        if pending || shown.is_some_and(|offer| offer.foreground()) {
            self.clear_suggestion();
            return true;
        }
        false
    }

    pub(super) fn still_wanted(&self, card: &SuggestionCard) -> bool {
        card.document.is_none() || (!self.has_draft() && self.can_offer_document())
    }

    pub(in crate::picker) fn take_document(&mut self, shown: u64) -> Option<ManuscriptOffer> {
        if !(self.passive_since.unwrap_or(self.revision)..=self.revision).contains(&shown) {
            return None;
        }
        self.suggestion_card.take_if(|card| card.document.is_some())?.document
    }

    fn can_suggest(&self) -> bool {
        self.opening.searchable() && self.local_picker() && self.palette_input().is_none() && self.query.is_empty()
    }

    pub(super) fn offer_clue(&mut self, engine: &Engine, clue: LocalClue, expires: Instant) {
        if !self.can_suggest() {
            return;
        }
        self.clear_suggestion();
        if self.opening.loading() {
            self.pending_clue = Some((clue, expires));
            return;
        }
        let language = self.language;
        let details = self.choices.details;
        let offer = LocalOffer {
            source: clue.source(),
            language,
            format: self.format(),
            expires,
        };
        let mut unread = None;
        let row = move |object: &SnapshotObject| super::super::row(object, language, details);
        let (matched, physical, locator) = match clue {
            LocalClue::Clipboard(text) => (self.local_match(engine, &text, &mut unread), None, None),
            LocalClue::Web { page, locator, .. } => (
                engine.page_reference(&page).as_deref().and_then(row),
                page.physical.map(|n| n.get()),
                locator,
            ),
            LocalClue::Reader(reader) => {
                if self.added_index(&reader.item, None).is_some() {
                    return;
                }
                let engine = engine.clone();
                self.suggestion_read = SuggestionRead::spawn(self, Source::Reader, None, move |cancel| {
                    if !engine.matches_reader_page(&reader, cancel) {
                        return None;
                    }
                    let row = row(engine.snapshot().ok()?.get(&reader.item)?)?;
                    let locator = reader
                        .printed
                        .as_deref()
                        .and_then(ibis_sources::pdf::citable_label)
                        .as_deref()
                        .and_then(super::super::page_locator);
                    let mut card = offer.card(&engine, row, Some(reader.page), locator, cancel);
                    card.reader = Some(reader);
                    Some(card)
                });
                return;
            }
        };
        let Some(row) = matched else {
            if offer.source == PickerSuggestionKind::Clipboard {
                self.set_remark(unread.unwrap_or_else(|| catalogue::say(self.language, "picker-no-matches", &[])));
            }
            return;
        };
        if self.added_index(&row.id, None).is_none() {
            self.suggestion_card = Some(offer.card(engine, row, physical, locator, &Cancellation::default()));
        }
    }

    fn local_match(&self, engine: &Engine, text: &str, unread: &mut Option<String>) -> Option<PickerRow> {
        use ibis_core::identifier;
        let mut query = text.trim_start_matches('@');
        if query.to_ascii_lowercase().ends_with(".pdf") && identifier::parse_query(query).is_none() {
            query = query.rsplit(['/', '\\']).next()?;
            if query.to_ascii_lowercase().ends_with(".pdf") {
                query = &query[..query.len() - 4];
            }
        }
        if query.is_empty() {
            return None;
        }
        let id = identifier::parse_lookup(query).or_else(|| identifier::parse_query(query));
        // A copied title or filename can contain search operators such as
        // "#2". Match it as a phrase and still require exact identity below.
        let search = match &id {
            Some(id) => id.value.clone(),
            None if query.contains(char::is_whitespace) && !query.contains('"') => format!(r#""{query}""#),
            None => query.to_owned(),
        };
        // Use the local index. Reject partial lists and ambiguous exact matches.
        let (found, _) = engine
            .search_with_total(
                &crate::request::SearchRequest {
                    query: search,
                    display: None,
                    context: None,
                    limit: 50,
                    libraries: None,
                    tag: None,
                    collection: None,
                    interpret_locator: false,
                },
                &[],
                &Cancellation::default(),
            )
            .ok()?;
        *unread = crate::no_matches_unread(&found.unread, self.language);
        if !found.complete {
            return None;
        }
        let mut rows = found.hits.iter().filter_map(|hit| {
            let record = hit.item.object.as_record()?;
            let exact = record.answers_to(query)
                || record
                    .csl
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|title| title.trim().eq_ignore_ascii_case(query))
                || id.as_ref().is_some_and(|id| identifier::of_record(record).contains(id));
            exact
                .then(|| super::super::row(&hit.item, self.language, self.choices.details))
                .flatten()
        });
        let only = rows.next()?;
        rows.next().is_none().then_some(only)
    }
}

struct LocalOffer {
    source: PickerSuggestionKind,
    language: Language,
    format: Option<String>,
    expires: Instant,
}

impl LocalOffer {
    fn card(
        self,
        engine: &Engine,
        row: PickerRow,
        physical: Option<u32>,
        locator: Option<Locator>,
        cancel: &Cancellation,
    ) -> SuggestionCard {
        let physical = physical.map(|n| catalogue::say(self.language, "preview-pdf-page", &[("page", &n.to_string())]));
        let page = locator.as_ref().map(|place| {
            let short = catalogue::say(self.language, "locator-short-page", &[]);
            format!("{short} {}", place.value)
        });
        let page = match (page, physical) {
            (Some(page), Some(physical)) => Some(format!("{page} · {physical}")),
            (page, physical) => page.or(physical),
        };
        let entries = vec![(
            row,
            PickerDetails {
                locator,
                ..PickerDetails::default()
            },
        )];
        let row = &entries[0].0;
        SuggestionCard {
            expires: Some(self.expires),
            document: None,
            reader: None,
            shown: PickerSuggestion {
                offer: crate::picker::next_offer(),
                kind: self.source,
                item: Some(row.id.clone()),
                title: row.title.clone(),
                excerpt: row.title.clone(),
                citation: citation(engine, &entries, self.format.as_ref(), cancel),
                page,
                action_label: catalogue::say(self.language, "picker-details-add", &[]),
            },
            entries,
            format: None,
        }
    }
}

impl SuggestionCard {
    fn document(document: ManuscriptOffer, shown: PickerSuggestion) -> Self {
        Self {
            shown,
            document: Some(document),
            reader: None,
            expires: None,
            entries: Vec::new(),
            format: None,
        }
    }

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
        let locator = super::super::page_locator(&highlight.page_label?)?;
        let item = ItemRef {
            library,
            key: highlight.parent_key,
        };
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
            expires: None,
            document: None,
            reader: None,
            shown: PickerSuggestion {
                offer: crate::picker::next_offer(),
                kind: PickerSuggestionKind::ZoteroHighlight,
                item: Some(item),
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
            .filter_map(|item| super::super::row(snapshot.get(item)?, language, details))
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
            expires: None,
            document: None,
            reader: None,
            shown: PickerSuggestion {
                offer: crate::picker::next_offer(),
                kind: PickerSuggestionKind::ZoteroSelection,
                item: Some(first.id.clone()),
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
fn loading_keeps_the_clue_only_until_input_or_dismissal() {
    let (_dir, engine, source, revision) = crate::picker::tests::reader_library();
    let reader = source.reader_page(&revision, 17, Some("ix")).unwrap();
    for intent in [
        None,
        Some(PickerIntent::DismissSuggestion),
        Some(PickerIntent::Type { query: "fen".into() }),
    ] {
        let mut session = crate::picker::tests::session(&engine, "pandoc");
        session.opening.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
        session.wake = Some(Arc::new(|| {}));
        session.suggest_reader(&engine, reader.clone());
        let expected = intent.is_none();
        if let Some(intent) = intent {
            session.act(&engine, intent).unwrap();
        }
        let state = session.complete_library(&engine, crate::picker::tests::ready_library(), None);
        assert_eq!(state.suggestion_pending, expected);
        if expected {
            session.act(&engine, PickerIntent::DismissSuggestion).unwrap();
            assert!(session.suggestion_read.is_none());
        }
    }
}

#[cfg(test)]
#[test]
fn stale_context_cannot_be_added() {
    let (_dir, engine, source, revision) = crate::picker::tests::reader_library();
    let reader = source.reader_page(&revision, 17, Some("ix")).unwrap();
    let mut session = crate::picker::tests::session(&engine, "pandoc");
    for expire in [true, false] {
        let offer = crate::picker::tests::reader_suggestion(&mut session, &engine, &reader)
            .unwrap()
            .offer;
        if expire {
            session.suggestion_card.as_mut().unwrap().expires = Some(Instant::now());
        } else {
            session.refresh(&engine);
        }
        let state = session.act(&engine, PickerIntent::CiteSuggestion { offer }).unwrap();
        assert!(state.citation.is_empty());
        assert!(state.suggestion.is_none());
    }
}

#[cfg(test)]
#[test]
fn expired_context_is_withdrawn_once_without_picker_input() {
    let (_dir, engine, source, revision) = crate::picker::tests::reader_library();
    let reader = source.reader_page(&revision, 17, Some("ix")).unwrap();
    let mut session = crate::picker::tests::session(&engine, "pandoc");
    assert!(crate::picker::tests::reader_suggestion(&mut session, &engine, &reader).is_some());
    assert!(session.take_suggestion().is_none());
    session.suggestion_card.as_mut().unwrap().expires = Some(Instant::now());

    assert!(matches!(session.take_suggestion(), Some((_, None))));
    assert!(session.take_suggestion().is_none());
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
        source: Source::Zotero,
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
    let cited = session
        .act(
            &engine,
            PickerIntent::CiteSuggestion {
                offer: suggestion.as_ref().unwrap().offer,
            },
        )
        .unwrap();
    assert!(cited.citation[0].added);
    assert_eq!(cited.citation[0].details.locator.as_ref().unwrap().value, "42");
    assert_eq!(
        cited.screen.preview.unwrap().text,
        suggestion.unwrap().citation.unwrap()
    );
}

//! Before anything is typed, the list holds the last citations made in this document, whole and
//! with their pages. Return cites the marked one again. A document that has none starts as before,
//! with the papers cited and added last. So does an opening without a document.
use super::*;
use crate::recents::{CitationCapture, Cited, CitedItem, CitedVersion};
use crate::service::verification::ConfirmedWork;
use ibis_core::contract::LibraryId;

fn work(record: &Record) -> Option<Fingerprint> {
    let doi = ibis_core::identifier::record_doi(record);
    let authors = record.csl.get("author");
    let year = ibis_core::summary::issued_year(record.csl.get("issued"));
    let title = record.csl.get("title")?.as_str()?.trim();
    if doi.is_none() && (title.is_empty() || authors.is_none() && year.is_none()) {
        return None;
    }
    let title = (doi.is_none() || authors.is_none()).then_some(title);
    Some(Fingerprint::of_bytes(
        &serde_json::to_vec(&(doi, title, authors, year)).ok()?,
    ))
}

/// Reopen Last also has the title shown at delivery. A title alone can
/// identify an unchanged entry there, without offering it in document history.
pub(super) fn last_work(record: &Record, shown: &ConfirmedWork) -> Option<Fingerprint> {
    if let Some(title) = shown.title_only() {
        return (ConfirmedWork::read(record).title_only() == Some(title)).then(|| title_work(title));
    }
    work(record)
}

fn title_work(title: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("title:{title}").as_bytes())
}

/// A saved repeat keeps the same requirements on the shelf as in the list.
pub(in crate::picker) fn can_repeat(record: &Record, expected: &Fingerprint, details: &PickerDetails) -> bool {
    let current = work(record).or_else(|| ConfirmedWork::read(record).title_only().map(title_work));
    if current.as_ref() != Some(expected) {
        return false;
    }
    if let Some(page) = &details.locator
        && page.term == LocatorTerm::Page
        && let Some(pages) = record.csl.get("page")
    {
        return !crate::service::verification::outside(&page.value, pages);
    }
    true
}

/// A citation of this document, as the format in use writes it now.
pub(super) struct Again {
    pub(super) entries: Vec<(PickerRow, PickerDetails, Fingerprint)>,
    pub(super) keep_order: bool,
    row: PickerRow,
}

impl PickerSession {
    pub(super) fn marked_origins(&self) -> impl Iterator<Item = Origin> {
        self.marked_again()
            .into_iter()
            .flat_map(|again| &again.entries)
            .map(|(_, _, work)| Origin {
                repeat: Some(*self.opening.history_epoch),
                of: self.opening.cited_in.clone().map(RepeatOf::Document),
                work: Some(work.clone()),
                read: self.read_query,
            })
    }

    pub(in crate::picker) fn repeating(&self) -> bool {
        self.marked_again().is_some() || self.draft.added.iter().any(|entry| entry.origin.repeat.is_some())
    }

    pub(in crate::picker) fn forget_cited(&mut self, engine: &Engine) -> Option<PickerState> {
        self.has_last_citation = false;
        self.opening.cited.clear();
        self.again.clear();
        self.recent.clear();
        self.held_return = None;
        let withdrawn = self.forget_foreground();
        if !self.opening.ready() {
            return withdrawn.then(|| self.state(engine));
        }
        self.draft.added.retain(|entry| entry.origin.repeat.is_none());
        self.draft.missing.retain(|entry| entry.kept.origin.repeat.is_none());
        self.undo = None;
        self.redo = None;
        if let Some(waiting) = &mut self.waiting {
            waiting.retain(|item| item.origin.repeat.is_none());
        }
        self.forget_shown();
        self.clear_selection();
        self.forget_preview();
        engine.citations().invalidate(SessionId::PICKER);
        let state = self.refresh(engine);
        self.retire_presses(&state);
        Some(state)
    }

    pub(in crate::picker) fn capture_citation(
        &self,
        engine: &Engine,
        entries: &[PickerEntry],
    ) -> Option<CitationCapture> {
        let snapshot = engine.snapshot().ok()?;
        let at_ms = crate::service::now_ms();
        let mut items = Vec::new();
        let mut revisions = Vec::new();
        for entry in entries {
            let Some(object) = snapshot.get(&entry.row.id) else {
                continue;
            };
            if object.fingerprints.cite != entry.row.cite {
                continue;
            }
            let Some(record) = object.object.as_record() else {
                continue;
            };
            if let Some(revision) = CitedVersion::capture(record, at_ms) {
                revisions.push(revision);
            }
            if let Some(work) = work(record) {
                items.push(CitedItem {
                    item: entry.row.id.clone(),
                    work,
                    details: entry.details.clone(),
                });
            }
        }
        let repeat = (items.len() == entries.len()).then(|| Cited {
            keep_order: self.pending_order() && items.len() > 1,
            items,
            at_ms,
        });
        Some(CitationCapture { repeat, revisions })
    }

    /// Reads the citations afresh. One with a work the library no longer has, or that this format
    /// can't write, is left out: it could only be cited in part.
    pub(super) fn list_cited(&mut self, engine: &Engine) {
        self.again.clear();
        self.again_format = self.format();
        let Some(format) = self.again_format.clone().filter(|_| {
            self.query.trim().is_empty()
                && self.opening.ready()
                && !self.practice
                && !self.asked_from_outside()
                && !self.opening.corrects
                && !self.shares_references()
        }) else {
            return;
        };
        if self.opening.cited.is_empty() {
            return;
        }
        let Ok(snapshot) = engine.snapshot() else { return };
        let forms = self.forms();
        let now = crate::service::now_ms();
        for cited in &self.opening.cited {
            let entries = cited.items.iter().map(|kept| {
                let object = snapshot.get(&kept.item)?;
                let record = object.object.as_record()?;
                if !can_repeat(record, &kept.work, &kept.details) {
                    return None;
                }
                let row = crate::picker::row(object, self.language, self.choices.details)?;
                let mut details = kept.details.clone();
                details.form = details.form.filter(|form| forms.contains(form));
                Some((row, details, kept.work.clone()))
            });
            let Some(entries) = entries.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let mut draft = crate::picker::citation_draft(
                entries.iter().map(|(row, details, _)| (row, details)),
                &format,
                cited.keep_order,
            );
            draft.output_locale.clone_from(&self.choices.citation_locale);
            let Some(written) = crate::citations::draft_request(draft)
                .ok()
                .and_then(|request| {
                    let none = Cancellation::default();
                    engine.prepare_picker_citation(&request, None, &none).ok()
                })
                .map(crate::PreparedCitation::into_result)
                .filter(|written| written.copy_content(entries.len()).is_some())
            else {
                continue;
            };
            let about = about(&entries, now.saturating_sub(cited.at_ms), self.language);
            self.again.push(Again {
                row: row(written, about, cited),
                entries,
                keep_order: cited.keep_order,
            });
        }
    }

    /// A format chosen since the list was made writes the citations another way, or not at all.
    pub(super) fn keep_cited(&mut self, engine: &Engine) {
        if self.opening.cited.is_empty() || self.again_format == self.format() {
            return;
        }
        self.list_cited(engine);
        let gone = |id: &ItemRef| !self.rows().any(|row| row.id == *id);
        if self.query.trim().is_empty() && self.highlight.as_ref().is_some_and(gone) {
            let first = self.rows().next().map(|row| row.id.clone());
            self.highlight = first;
            self.chosen = None;
        }
    }

    /// They stand alone, and only while the citation being made is empty.
    pub(super) fn offers_cited(&self) -> bool {
        !self.again.is_empty() && !self.has_citation() && self.reference_query().trim().is_empty()
    }

    pub(super) fn cited_rows(&self) -> impl Iterator<Item = &PickerRow> {
        self.again
            .iter()
            .filter(|_| self.offers_cited())
            .map(|again| &again.row)
    }

    pub(super) fn cited_section(&self) -> PickerSection {
        PickerSection {
            word: None,
            more: None,
            kind: PickerSectionKind::CitedHere,
            title: Some(crate::catalogue::say(self.language, "picker-cited-heading", &[])),
            heading: true,
            rows: self.cited_rows().cloned().collect(),
        }
    }

    /// The citation that is marked to be made again.
    pub(super) fn marked_again(&self) -> Option<&Again> {
        self.again_row(self.highlight.as_ref()?)
    }

    /// The citation behind a row on screen.
    pub(super) fn again_row(&self, item: &ItemRef) -> Option<&Again> {
        self.again
            .iter()
            .find(|again| again.row.id == *item && self.offers_cited())
    }

    /// The order the citation being made keeps.
    pub(super) fn pending_order(&self) -> bool {
        self.marked_again()
            .map_or(self.draft.keep_order, |again| again.keep_order)
    }
}

fn row(written: CitationResult, about: String, cited: &crate::recents::Cited) -> PickerRow {
    let named = serde_json::to_vec(&(&cited.items, cited.keep_order)).unwrap_or_default();
    PickerRow {
        marks: Vec::new(),
        line_parts: vec![PickerLinePart {
            text: about.clone(),
            priority: 0,
        }],
        id: ItemRef {
            library: LibraryId::digest(b"picker citations"),
            key: Fingerprint::of_bytes(&named).as_str().to_owned(),
        },
        cite: Fingerprint::of_bytes(b"picker citations"),
        title: written.text,
        citation: Some(written.display),
        authors: Vec::new(),
        first_author: None,
        author_count: 0,
        year: None,
        date_text: None,
        journal: None,
        item_type: None,
        kind: PickerRowKind::Other,
        kind_label: String::new(),
        citation_key: None,
        full_byline: about.clone(),
        bylines: vec![about],
        match_reasons: Vec::new(),
        sentence: None,
        about: None,
        command: None,
        flag: None,
    }
}

/// Which works it cites and how long ago, such as "Lamps along the shore · 2 minutes ago".
fn about(entries: &[(PickerRow, PickerDetails, Fingerprint)], age_ms: u64, language: Language) -> String {
    let title = entries.first().map_or("", |(row, ..)| row.title.as_str());
    let works = match entries.len() {
        0 | 1 => title.to_owned(),
        more => {
            catalogue::count_with(language, "picker-cited-works", more - 1, &[("title", title)]).unwrap_or_default()
        }
    };
    let minutes = usize::try_from(age_ms / 60_000).unwrap_or(usize::MAX);
    let when = match minutes {
        0 => crate::catalogue::say(language, "picker-cited-now", &[]),
        1..60 => catalogue::count_in(language, "picker-cited-minutes", minutes).unwrap_or_default(),
        60..1440 => catalogue::count_in(language, "picker-cited-hours", minutes / 60).unwrap_or_default(),
        _ => catalogue::count_in(language, "picker-cited-days", minutes / 1440).unwrap_or_default(),
    };
    format!("{works} · {when}")
}

#[test]
fn reader_preview_excludes_a_highlighted_history_group_after_add() {
    use crate::picker::tests::{session, two_books};
    let (_dir, engine) = two_books();
    let mut picker = session(&engine, "apa");
    let row = |query| {
        crate::picker::tests::act(
            &mut session(&engine, "apa"),
            &engine,
            serde_json::json!({"intent":"type", "query":query}),
        )
        .citation[0]
            .row
            .clone()
    };
    let vale = row("vale");
    let fen = row("fen");
    let mut group = vale.clone();
    group.id.key = "previous group".into();
    picker.highlight = Some(group.id.clone());
    let snapshot = engine.snapshot().unwrap();
    let entry = |row: PickerRow| {
        let record = snapshot.get(&row.id).unwrap().object.as_record().unwrap();
        (row, PickerDetails::default(), work(record).unwrap())
    };
    picker.again.push(Again {
        row: group,
        keep_order: true,
        entries: vec![entry(vale.clone()), entry(fen)],
    });
    assert_eq!(picker.pending().len(), 2);
    let (request, shown) = picker.preview_citation(&engine, &vale.id, None).unwrap();
    picker
        .stage_preview(&engine, &vale.id, None, PreviewNext::Deliver)
        .unwrap();
    assert_eq!(request.items.len(), picker.pending().len());
    assert_eq!(request.items.len(), 1);
    assert!(!request.keep_order);
    assert_eq!(shown, picker.state(&engine).screen.preview.unwrap().text);
}

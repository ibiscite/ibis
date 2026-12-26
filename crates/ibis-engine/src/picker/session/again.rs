//! Before anything is typed, the list holds the last citations made in this document, whole and
//! with their pages. Return cites the marked one again. A document that has none starts as before,
//! with the papers cited and added last. Where the system doesn't say which document is open, they
//! are the last ones made in the app, and the heading says so.
use super::*;
use ibis_core::contract::LibraryId;

/// A citation of this document, as the format in use writes it now.
pub(super) struct Again {
    pub(super) entries: Vec<(PickerRow, PickerDetails)>,
    pub(super) keep_order: bool,
    row: PickerRow,
}

impl PickerSession {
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
        let forms = self.forms();
        let now = crate::service::now_ms();
        for cited in &self.opening.cited {
            let entries = cited.items.iter().map(|kept| {
                let row = kept.row(engine, self.language, self.choices.details)?;
                let mut details = kept.details.clone();
                details.form = details.form.filter(|form| forms.contains(form));
                Some((row, details))
            });
            let Some(entries) = entries.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let mut draft = crate::picker::citation_draft(
                entries.iter().map(|(row, details)| (row, details)),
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
        let place = match self.opening.history_document {
            Some(_) => "document",
            None => "app",
        };
        PickerSection {
            kind: PickerSectionKind::CitedHere,
            title: Some(crate::catalogue::say(
                self.language,
                "picker-cited-heading",
                &[("place", place)],
            )),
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
        self.marked_again().map_or(self.keep_order, |again| again.keep_order)
    }
}

fn row(written: CitationResult, about: String, cited: &crate::recents::Cited) -> PickerRow {
    let named = serde_json::to_vec(&(&cited.items, cited.keep_order)).unwrap_or_default();
    PickerRow {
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
fn about(entries: &[(PickerRow, PickerDetails)], age_ms: u64, language: Language) -> String {
    let title = entries.first().map_or("", |(row, _)| row.title.as_str());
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

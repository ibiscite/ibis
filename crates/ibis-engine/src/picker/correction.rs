//! A citation of the open document, back in the picker to be changed.
//!
//! The document's own references stay the document's: the library only shows
//! the ones it still has, and one it lacks, or has another work for, is shown
//! as the citation holds it. Return sends every reference back with what the
//! person changed about it, never with what the library says of it now.

use super::session::PickerSession;
use super::written::Found;
use crate::service::{CorrectedCite, Field};
use crate::{Engine, outputs};
use ibis_core::contract::picker::{PickerDetails, PickerEntry, PickerOver, PickerRow, PickerWordReference};
use ibis_core::contract::{ItemRef, LibraryId, LibraryObject, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A citation of the open document that the person asked to change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    /// The open document it is in.
    pub document: String,
    /// Its place among the document's citations.
    pub id: String,
    pub code: String,
    /// What the document shows for it.
    pub text: String,
    /// The document's style.
    pub style: Option<String>,
    /// Where others cite the same: all citations as they stood, which `id` counts in.
    #[serde(default)]
    pub among: Option<String>,
}

/// What a citation of the document becomes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corrected {
    pub asked: Asked,
    pub cites: Vec<crate::CorrectedCite>,
    /// In this order, whatever the style sorts by.
    pub unsorted: bool,
}

/// Where the citation stands.
pub(super) enum Source {
    /// In a field of Word or Writer.
    Field(Asked),
    /// In the text of another app, in this format.
    Text { over: PickerOver, format: String },
}

/// What the app in front has at its cursor.
pub(super) enum Here {
    Citation(Asked),
    /// The line in a text, on either side of the cursor.
    Line(String, String),
}

/// What the picker holds of the citation while it is changed.
pub(super) struct Correction {
    source: Source,
    /// Its references in the document's order, as they came.
    references: Vec<(ItemRef, PickerDetails)>,
    /// Which of them each on the shelf is.
    places: BTreeMap<u64, usize>,
    /// The words after a citation in text are a page that its format can't name.
    page_in_words: bool,
    /// The ones shown as the document holds them.
    outside: Option<Arc<Snapshot>>,
}

impl Correction {
    pub fn outside(&self) -> Option<&Arc<Snapshot>> {
        self.outside.as_ref()
    }
}

/// A correction on its way into a session: as asked, or as it was left when
/// the library was read again.
pub(super) enum Correcting {
    Asked(Source),
    Shown(Box<Correction>, Vec<(Shown, Option<usize>)>, bool),
}

/// A reference on the shelf, and whether Ibis proposed its page.
type Shown = (PickerRow, PickerDetails, bool, super::draft::Origin);

/// Whether the picker can show this citation at all.
pub(crate) fn readable(code: &str) -> bool {
    Field::cited(code).is_some_and(|cited| shown_as_held(&cited).is_some())
}

/// Each reference as the citation holds it, in a library of its own, and
/// their names there in the citation's order.
fn shown_as_held(cited: &[crate::service::CitedInField]) -> Option<(Snapshot, Vec<ItemRef>)> {
    let library = LibraryId::digest(b"citation in the open document");
    let records: Vec<_> = cited
        .iter()
        .enumerate()
        .map(|(place, cited)| {
            let mut data = cited.data.clone();
            data.insert("id".into(), Value::String(format!("reference-{place}")));
            Value::Object(data)
        })
        .collect();
    let read = ibis_sources::request_records(&library, &records).ok()?;
    if read.records.len() != cited.len() {
        return None;
    }
    let names = read.records.iter().map(|record| record.id.clone()).collect();
    let snapshot = Snapshot::new(read.records.into_iter().map(LibraryObject::Record).collect()).ok()?;
    Some((snapshot, names))
}

impl PickerSession {
    /// Whether this opening changes a citation that is already in a document.
    pub(super) fn corrects(&self) -> bool {
        self.correction.is_some()
    }

    /// Whether that citation is a field, which only Word or Writer can write.
    pub(super) fn corrects_field(&self) -> bool {
        self.correction
            .as_ref()
            .is_some_and(|correction| matches!(correction.source, Source::Field(_)))
    }

    /// The text a paste replaces.
    pub(super) fn over(&self) -> Option<&PickerOver> {
        match &self.correction.as_ref()?.source {
            Source::Text { over, .. } => Some(over),
            Source::Field(_) => None,
        }
    }

    /// What the document shows where the citation will stand, unless it stays as it is.
    pub(super) fn replaces(&self, preview: &str) -> Option<String> {
        const SHOWN: usize = 80;
        let old = match &self.correction.as_ref()?.source {
            Source::Field(asked) => &asked.text,
            Source::Text { over, .. } => &over.text,
        };
        let mut old = old.split_whitespace().collect::<Vec<_>>().join(" ");
        if old.is_empty() || old == preview {
            return None;
        }
        if let Some((end, _)) = old.char_indices().nth(SHOWN) {
            old.truncate(end);
            old.push('…');
        }
        Some(crate::catalogue::say(
            self.language(),
            "picker-replaces",
            &[("citation", &old)],
        ))
    }

    /// A paper chosen while the document's only one is untouched takes its place,
    /// with the form and the writer's words around it. Its page was the old paper's.
    /// One that the search names, or gives a page or words, stays beside the others.
    pub(super) fn stand_in(&self, entries: &mut Vec<PickerEntry>) {
        let Some(correction) = &self.correction else { return };
        let ([(item, was)], [first, chosen, ..]) = (&correction.references[..], &entries[..]) else {
            return;
        };
        let untouched = first
            .edit_target
            .occurrence
            .is_some_and(|id| correction.places.contains_key(&id))
            && first.details == *was
            && self.added().map(|(_, details)| details).eq([was]);
        if !untouched || chosen.added || self.names(item) {
            return;
        }
        entries.remove(0);
        let details = &mut entries[0].details;
        details.prefix = details.prefix.take().or_else(|| was.prefix.clone());
        details.form = details.form.or(was.form);
        if !correction.page_in_words {
            let last = entries.len() - 1;
            let details = &mut entries[last].details;
            details.suffix = details.suffix.take().or_else(|| was.suffix.clone());
        }
        for (index, entry) in entries.iter_mut().enumerate() {
            entry.edit_target.index = index;
        }
    }

    pub(super) fn correct(&mut self, engine: &Engine, correcting: Correcting) {
        let (source, left) = match correcting {
            Correcting::Asked(source) => (source, None),
            Correcting::Shown(correction, shown, keep_order) => {
                (correction.source, Some((correction.references, shown, keep_order)))
            }
        };
        let (format, unsorted) = match &source {
            Source::Field(asked) => (
                asked.style.clone().unwrap_or_else(|| outputs::DEFAULT_STYLE.into()),
                Field::unsorted(&asked.code),
            ),
            Source::Text { format, .. } => (format.clone(), false),
        };
        let Some((mut correction, rows)) = self.read_correction(engine, source) else {
            return;
        };
        let new = left.is_none();
        let (shown, places, keep_order): (_, Vec<_>, _) = match left {
            None => {
                let places = (0..rows.len()).map(Some).collect();
                (rows, places, unsorted)
            }
            Some((references, shown, keep_order)) => {
                for (reference, (_, was)) in correction.references.iter_mut().zip(references) {
                    reference.1 = was;
                }
                let (shown, places) = shown
                    .into_iter()
                    .map(|((row, details, proposed, origin), place)| {
                        // The library can have it now, or not anymore.
                        let row = place.map_or(row, |place| rows[place].0.clone());
                        ((row, details, proposed, origin), place)
                    })
                    .unzip();
                (shown, places, keep_order)
            }
        };
        self.correction = Some(correction);
        self.restored(shown, Vec::new(), keep_order, Some(format));
        let places = self.occurrences().zip(places);
        let places = places.filter_map(|(id, place)| Some((id, place?))).collect();
        if let Some(correction) = &mut self.correction {
            correction.places = places;
        }
        if new {
            // A Return kept while the library was read was not meant for this.
            self.shelf_changed();
            // A form the style does not have was never the person's change.
            let shown: Vec<_> = self.added().map(|(_, details)| details.clone()).collect();
            if let Some(correction) = &mut self.correction {
                for ((_, details), shown) in correction.references.iter_mut().zip(shown) {
                    *details = shown;
                }
            }
        }
    }

    fn read_correction(&self, engine: &Engine, source: Source) -> Option<(Correction, Vec<Shown>)> {
        let asked = match &source {
            Source::Field(asked) => asked,
            Source::Text { over, format } => {
                let (written, page_in_words) = self.read_written(engine, &over.text, format)?;
                let correction = Correction {
                    source,
                    references: (written.iter().map(|(row, details)| (row.id.clone(), details.clone()))).collect(),
                    places: BTreeMap::new(),
                    page_in_words,
                    outside: None,
                };
                let shown = written
                    .into_iter()
                    .map(|(row, details)| (row, details, false, Default::default()));
                return Some((correction, shown.collect()));
            }
        };
        let cited = Field::cited(&asked.code)?;
        let (outside, names) = shown_as_held(&cited)?;
        let library = engine.snapshot().ok();
        let mut references = Vec::with_capacity(cited.len());
        let mut shown = Vec::with_capacity(cited.len());
        for (cited, name) in cited.iter().zip(&names) {
            let here = library
                .as_ref()
                .zip(engine.cited_here(cited))
                .and_then(|(library, item)| library.get(&item));
            let row = here
                .and_then(|object| super::row(object, self.language(), self.choices().details))
                .or_else(|| self.held_row(outside.get(name)?))?;
            references.push((row.id.clone(), cited.details.clone()));
            shown.push((row, cited.details.clone(), false, Default::default()));
        }
        let correction = Correction {
            source,
            references,
            places: BTreeMap::new(),
            page_in_words: false,
            outside: Some(Arc::new(outside)),
        };
        Some((correction, shown))
    }

    /// One only the document has. The name Ibis gives it here is no citation key.
    fn held_row(&self, held: &ibis_core::contract::SnapshotObject) -> Option<PickerRow> {
        let mut row = super::row(held, self.language(), self.choices().details)?;
        let name = row.citation_key.take();
        if name.as_ref() == Some(&row.title) {
            row.title = crate::catalogue::say(self.language(), "picker-native-untitled", &[]);
        }
        Some(row)
    }

    /// Only the document has this one, so it can't be cited a second time from here.
    pub(super) fn only_in_document(&self, item: &ItemRef) -> bool {
        let outside = self.correction.as_ref().and_then(Correction::outside);
        outside.is_some_and(|outside| outside.get(item).is_some())
    }

    /// Which of the document's references this is.
    pub(super) fn place_in_document(&self, entry: &PickerEntry) -> Option<usize> {
        let correction = self.correction.as_ref()?;
        correction.places.get(&entry.edit_target.occurrence?).copied()
    }

    /// A reload keeps the shelf. A replaced copy also keeps pending entries
    /// after it, which have no place in the original document.
    pub(super) fn take_correction(&mut self, copied: Option<Vec<(Shown, Option<usize>)>>) -> Option<Correcting> {
        let correction = self.correction.take()?;
        let shown = copied.unwrap_or_else(|| {
            self.added()
                .zip(self.kept_added())
                .zip(self.occurrences())
                .map(|(((row, _), kept), id)| {
                    let shown = (row.clone(), kept.details, kept.page_proposed, kept.origin);
                    (shown, correction.places.get(&id).copied())
                })
                .collect()
        });
        Some(Correcting::Shown(Box::new(correction), shown, self.keeps_order()))
    }

    pub(super) fn cursor_at(&mut self, engine: &Engine, here: Here) {
        match here {
            Here::Citation(asked) => self.citation_here(engine, asked),
            Here::Line(before, after) => self.text_here(engine, &before, &after),
        }
    }

    /// Take up the citation at the cursor of the app in front, if a new one could go
    /// straight into that document and none is being made here.
    pub(super) fn citation_here(&mut self, engine: &Engine, asked: Asked) {
        let target = self.opening.target_app.as_ref();
        let word = self.choices().word_fields && target.is_some_and(ibis_core::destination::takes_word_fields);
        if !word || !self.can_take_up() {
            return;
        }
        if !readable(&asked.code) {
            self.set_remark(crate::catalogue::say(self.language(), "picker-citation-not-read", &[]));
            return;
        }
        self.take_up(engine, Source::Field(asked));
    }

    /// The same for a citation written as text, in the line around the cursor.
    pub(super) fn text_here(&mut self, engine: &Engine, before: &str, after: &str) {
        let target = self.opening.target_app.as_ref();
        let text = target.is_some_and(|app| ibis_core::destination::citation_host(app).is_none());
        if !text || !self.can_take_up() || !self.can_paste_text() {
            return;
        }
        match self.find_written(engine, before, after) {
            Found::Citation(over, format) => self.take_up(engine, Source::Text { over, format }),
            Found::Unread => {
                self.set_remark(crate::catalogue::say(
                    self.language(),
                    "picker-text-citation-not-read",
                    &[],
                ));
            }
            Found::Nothing => {}
        }
    }

    fn can_take_up(&self) -> bool {
        self.delivery_refusal().is_none()
            && self.paste_ready()
            && !self.word_pane()
            && !self.asked_from_outside()
            && !self.has_citation()
            && !self.practice
    }

    fn take_up(&mut self, engine: &Engine, source: Source) {
        self.correct(engine, Correcting::Asked(source));
        self.opening.corrects = true;
    }

    /// The whole citation for the document it came from. `new` holds each
    /// reference of it as a new citation would.
    pub(super) fn corrected(&self, new: Vec<PickerWordReference>) -> Option<Corrected> {
        let correction = self.correction.as_ref()?;
        let Source::Field(asked) = &correction.source else {
            return None;
        };
        let entries = self.pending();
        if entries.len() != new.len() {
            return None;
        }
        let place = |entry: &PickerEntry| self.place_in_document(entry);
        let mut used: BTreeSet<_> = entries.iter().filter_map(place).collect();
        let cites = entries
            .iter()
            .zip(new)
            .map(|(entry, new)| {
                // One removed and added again is still the document's.
                let mut again = || {
                    let mut places = correction.references.iter().enumerate();
                    let (place, _) =
                        places.find(|(place, (item, _))| *item == entry.row.id && !used.contains(place))?;
                    used.insert(place).then_some(place)
                };
                match place(entry).or_else(&mut again) {
                    Some(index) => CorrectedCite::Kept {
                        index,
                        was: correction.references[index].1.clone(),
                        now: entry.details.clone(),
                    },
                    None => CorrectedCite::New(new),
                }
            })
            .collect();
        Some(Corrected {
            asked: asked.clone(),
            cites,
            unsorted: self.keeps_order(),
        })
    }
}

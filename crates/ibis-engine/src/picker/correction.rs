//! A citation of the open Writer document, back in the picker to be changed.
//!
//! The document's own references stay the document's: the library only shows
//! the ones it still has, and one it lacks, or has another work for, is shown
//! as the citation holds it. Return sends every reference back with what the
//! person changed about it, never with what the library says of it now.

use super::session::PickerSession;
use crate::libreoffice::{Asked, Corrected};
use crate::service::{CorrectedCite, Field};
use crate::{Engine, outputs};
use ibis_core::contract::picker::{PickerDetails, PickerEntry, PickerRow, PickerWordReference};
use ibis_core::contract::{ItemRef, LibraryId, LibraryObject, OutputSpec, Snapshot};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What the picker holds of the citation while it is changed.
pub(super) struct Correction {
    asked: Asked,
    /// Its references in the document's order, as they came.
    references: Vec<(ItemRef, PickerDetails)>,
    /// Which of them each on the shelf is.
    places: BTreeMap<u64, usize>,
    /// The ones shown as the document holds them.
    outside: Arc<Snapshot>,
}

impl Correction {
    pub fn outside(&self) -> &Arc<Snapshot> {
        &self.outside
    }
}

/// A correction on its way into a session: as asked, or as it was left when
/// the library was read again.
pub(super) enum Correcting {
    Asked(Asked),
    Shown(Box<Correction>, Vec<(Shown, Option<usize>)>, bool),
}

/// A reference on the shelf, and whether Ibis proposed its page.
type Shown = (PickerRow, PickerDetails, bool);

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

    pub(super) fn correct(&mut self, engine: &Engine, correcting: Correcting) {
        let (asked, left) = match correcting {
            Correcting::Asked(asked) => (asked, None),
            Correcting::Shown(correction, shown, keep_order) => {
                (correction.asked, Some((correction.references, shown, keep_order)))
            }
        };
        let style = OutputSpec::Csl {
            style: asked.style.clone().unwrap_or_else(|| outputs::DEFAULT_STYLE.into()),
        };
        let format = outputs::named(&style).map_or_else(|| outputs::DEFAULT_STYLE.into(), |format| format.id.clone());
        let unsorted = Field::unsorted(&asked.code);
        let Some((mut correction, rows)) = self.read_correction(engine, asked) else {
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
                    .map(|((row, details, proposed), place)| {
                        // The library can have it now, or not anymore.
                        let row = place.map_or(row, |place| rows[place].0.clone());
                        ((row, details, proposed), place)
                    })
                    .unzip();
                (shown, places, keep_order)
            }
        };
        self.correction = Some(correction);
        let shown = shown.into_iter().map(|(row, details)| (row, details, false)).collect();
        self.restored(shown, Vec::new(), keep_order, Some(format));
        let places = self.occurrences().zip(places);
        let places = places.filter_map(|(id, place)| Some((id, place?))).collect();
        if let Some(correction) = &mut self.correction {
            correction.places = places;
        }
        // A form the style does not have was never the person's change.
        if new {
            let shown: Vec<_> = self.added().map(|(_, details)| details.clone()).collect();
            if let Some(correction) = &mut self.correction {
                for ((_, details), shown) in correction.references.iter_mut().zip(shown) {
                    *details = shown;
                }
            }
        }
    }

    fn read_correction(&self, engine: &Engine, asked: Asked) -> Option<(Correction, Vec<Shown>)> {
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
            shown.push((row, cited.details.clone(), false));
        }
        let correction = Correction {
            asked,
            references,
            places: BTreeMap::new(),
            outside: Arc::new(outside),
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
        let outside = self.correction.as_ref().map(Correction::outside);
        outside.is_some_and(|outside| outside.get(item).is_some())
    }

    /// The correction and what is on the shelf, for a library read again.
    pub(super) fn take_correction(&mut self) -> Option<Correcting> {
        let correction = self.correction.take()?;
        let places = self.occurrences().map(|id| correction.places.get(&id).copied());
        let proposed = self.kept_added().map(|kept| kept.page_proposed);
        let shown = self.added().zip(proposed);
        let shown = shown.map(|((row, details), proposed)| (row.clone(), details.clone(), proposed));
        let shown = shown.zip(places).collect();
        Some(Correcting::Shown(Box::new(correction), shown, self.keeps_order()))
    }

    /// The whole citation for the document it came from. `new` holds each
    /// reference of it as a new citation would.
    pub(super) fn corrected(&self, new: Vec<PickerWordReference>) -> Option<Corrected> {
        let correction = self.correction.as_ref()?;
        let entries = self.pending();
        if entries.len() != new.len() {
            return None;
        }
        let place = |entry: &PickerEntry| correction.places.get(&entry.edit_target.occurrence?).copied();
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
            asked: correction.asked.clone(),
            cites,
            unsorted: self.keeps_order(),
        })
    }
}

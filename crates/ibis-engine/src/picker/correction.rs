//! A citation of the open document, back in the picker to be changed.
//!
//! The document's own references stay the document's: the library only shows
//! the ones it still has, and one it lacks, or has another work for, is shown
//! as the citation holds it. Return sends every reference back with what the
//! person changed about it, never with what the library says of it now.

use crate::service::Field;
use ibis_core::contract::{ItemRef, LibraryId, LibraryObject, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
            // Writer's text boundary cannot carry embedded NULs without truncation.
            let details = &cited.details;
            if [
                details.prefix.as_deref(),
                details.suffix.as_deref(),
                details.locator.as_ref().map(|l| l.value.as_str()),
            ]
            .into_iter()
            .flatten()
            .any(|text| text.contains('\0'))
            {
                return None;
            }
            let mut data = cited.data.clone();
            data.insert("id".into(), Value::String(format!("reference-{place}")));
            Some(Value::Object(data))
        })
        .collect::<Option<_>>()?;
    let read = ibis_sources::request_records(&library, &records).ok()?;
    if read.records.len() != cited.len() {
        return None;
    }
    let names = read.records.iter().map(|record| record.id.clone()).collect();
    let snapshot = Snapshot::new(read.records.into_iter().map(LibraryObject::Record).collect()).ok()?;
    Some((snapshot, names))
}

use super::citing::Session;
use super::draft::{KeptItem, PickerDraft};
use super::written::Found;
use ibis_core::contract::picker::{DeliveryAction, PickerDetails, PickerDocument, PickerOver, PickerWordReference};
use std::sync::Arc;

pub(super) enum Correction {
    Field {
        asked: Asked,
        snapshot: Arc<Snapshot>,
        originals: Vec<(u64, PickerDetails)>,
    },
    Text(PickerOver),
}

impl Correction {
    pub fn text(&self) -> &str {
        match self {
            Self::Field { asked, .. } => &asked.text,
            Self::Text(over) => &over.text,
        }
    }

    pub fn permits(&self, action: DeliveryAction, live: bool) -> bool {
        action == DeliveryAction::Paste && live == matches!(self, Self::Field { .. })
    }
}

/// Why nothing can be cited in Word yet. The picker shows it with a button that asks the system.
pub(super) const NEEDS_AUTOMATION: &str = "picker-word-needs-ok";
const UNAVAILABLE: &str = "picker-document-unavailable";

impl Session {
    /// Ibis may paste now, but this opening never read Word's document.
    pub(super) fn paste_allowed(&mut self) {
        if self.unread && self.known.front.pastes {
            self.refused = Some(UNAVAILABLE);
        }
    }

    /// Bind the opening before preparing tickets. An unreadable field is never an insertion.
    pub(super) fn document(&mut self, engine: &crate::Engine, fact: PickerDocument, writer: bool) {
        if self.correction.is_some() || self.refused.is_some() {
            return;
        }
        if let Err(reason) = self.read_document(engine, fact, writer) {
            self.refused = Some(reason);
        }
    }

    fn read_document(
        &mut self,
        engine: &crate::Engine,
        fact: PickerDocument,
        writer: bool,
    ) -> Result<(), &'static str> {
        const FIELD: &str = "picker-citation-not-read";
        const TEXT: &str = "picker-text-citation-not-read";
        let front = &self.known.front;
        if front.editor || front.pane {
            return Err(UNAVAILABLE);
        }
        match fact {
            // Without the permission to paste Ibis can't read Word either. A citation is
            // copied then, as in any other app, with the way to the permission beside it.
            PickerDocument::Unavailable {}
                if !writer
                    && front.app.as_ref().is_some_and(|app| {
                        ibis_core::destination::takes_word_fields(app)
                            && super::delivery::permission_fix(app.system, front.refusal).is_some()
                    }) =>
            {
                self.unread = true;
            }
            PickerDocument::Unavailable {} => return Err(UNAVAILABLE),
            PickerDocument::NeedsAutomation {} => return Err(NEEDS_AUTOMATION),
            PickerDocument::Outside {} => return Err("word-pane-action-selection"),
            PickerDocument::Word { style, citation, undo } => {
                if !writer
                    && !front
                        .app
                        .as_ref()
                        .is_some_and(ibis_core::destination::takes_word_fields)
                {
                    return Err(UNAVAILABLE);
                }
                let asked = citation
                    .map(|text| serde_json::from_str::<Asked>(&text))
                    .transpose()
                    .map_err(|_| FIELD)?;
                let embedded = asked.as_ref().and_then(|a| a.style.clone());
                if style.is_some() && embedded.is_some() && style != embedded {
                    return Err(FIELD);
                }
                if let Some(style) = style.or(embedded) {
                    if !crate::outputs::find(&style)
                        .is_some_and(|f| matches!(f.output, ibis_core::contract::OutputSpec::Csl { .. }))
                    {
                        return Err(UNAVAILABLE);
                    }
                    self.known.front.format = Some(style);
                    self.fixed_style = true;
                }
                if !writer {
                    self.word_undo = undo;
                }
                let Some(asked) = asked else { return Ok(()) };
                if asked.id.is_empty() || asked.document.is_empty() {
                    return Err(FIELD);
                }
                let cited = Field::cited(&asked.code).ok_or(FIELD)?;
                let (snapshot, names) = shown_as_held(&cited).ok_or(FIELD)?;
                let items = names
                    .iter()
                    .zip(&cited)
                    .map(|(id, cite)| {
                        let row = super::row(snapshot.get(id)?, self.language(), self.controls.details)?;
                        Some(KeptItem::new(&row, &cite.details, false))
                    })
                    .collect::<Option<Vec<_>>>()
                    .ok_or(FIELD)?;
                self.restore_correction(PickerDraft {
                    items,
                    keep_order: Field::unsorted(&asked.code),
                    ..Default::default()
                });
                let originals = self
                    .person
                    .draft
                    .order()
                    .into_iter()
                    .zip(cited.into_iter().map(|c| c.details))
                    .collect();
                self.correction = Some(Correction::Field {
                    asked,
                    snapshot: Arc::new(snapshot),
                    originals,
                });
            }
            PickerDocument::Text {
                before,
                after,
                selected,
            } => {
                if front
                    .app
                    .as_ref()
                    .and_then(ibis_core::destination::citation_host)
                    .is_some()
                {
                    return Ok(());
                }
                let found = if let Some(text) = &selected {
                    let first = text.chars().next().map_or(0, char::len_utf8);
                    self.find_written(
                        engine,
                        &format!("{before}{}", &text[..first]),
                        &format!("{}{after}", &text[first..]),
                    )
                } else {
                    self.find_written(engine, &before, &after)
                };
                let (mut over, format) = match found {
                    Found::Nothing
                        if selected
                            .as_deref()
                            .is_some_and(|t| t.contains('@') || t.contains("\\cite")) =>
                    {
                        return Err(TEXT);
                    }
                    Found::Nothing => return Ok(()),
                    Found::Unread => return Err(TEXT),
                    Found::Citation(over, format) => (over, format),
                };
                if let Some(text) = selected {
                    if over.text != text {
                        return Err(TEXT);
                    }
                    over.before = 0;
                    over.after = 0;
                }
                let (rows, _) = self.read_written(engine, &over.text, &format).ok_or(TEXT)?;
                let items = rows.iter().map(|(row, d)| KeptItem::new(row, d, false)).collect();
                self.restore_correction(PickerDraft {
                    items,
                    ..Default::default()
                });
                self.known.front.format = Some(format);
                self.correction = Some(Correction::Text(over));
            }
        }
        self.fixed_style = true;
        self.last = None;
        self.list = None;
        Ok(())
    }

    pub(super) fn corrected(&self, new: Vec<PickerWordReference>) -> Option<Corrected> {
        let Correction::Field { asked, originals, .. } = self.correction.as_ref()? else {
            return None;
        };
        let entries = self.citation();
        if entries.len() != new.len() {
            return None;
        }
        let cites = entries
            .into_iter()
            .zip(new)
            .map(|(entry, new)| {
                match originals
                    .iter()
                    .enumerate()
                    .find(|(_, (id, _))| Some(*id) == entry.occurrence())
                {
                    Some((index, (_, was))) => crate::CorrectedCite::Kept {
                        index,
                        was: was.clone(),
                        now: entry.details,
                    },
                    None => crate::CorrectedCite::New(new),
                }
            })
            .collect();
        Some(Corrected {
            asked: asked.clone(),
            cites,
            unsorted: self.person.draft.keep_order,
        })
    }
}

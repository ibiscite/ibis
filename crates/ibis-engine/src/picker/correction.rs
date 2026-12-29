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

//! The citation being built, saved beside the picker's settings so that an
//! engine that restarts, or the private one a shell starts when the daemon is
//! out of reach, picks it up where it was.
//!
//! `picker-draft.json` holds the references added, their page, prefix,
//! suffix and form, the kept order and a format used once. Never the typed
//! search. It is removed once the citation is delivered or emptied, and is
//! ignored when older than [`KEPT_FOR`].

use super::session::PickerSession;
use crate::delivered::Deliveries;
use crate::{Engine, request};
use ibis_core::contract::picker::{PickerDetails, PickerRow};
use ibis_core::contract::{Fingerprint, ItemRef, PICKER_DRAFT_RETENTION_SECONDS};
use ibis_os::atomic_file::AtomicFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const KEPT_FOR: Duration = Duration::from_secs(PICKER_DRAFT_RETENTION_SECONDS);
const MAX_BYTES: u64 = 256 * 1024;
const VERSION: u32 = 1;

/// What a picker session keeps of its citation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickerDraft {
    pub items: Vec<(ItemRef, PickerDetails)>,
    pub keep_order: bool,
    pub held: Option<String>,
}

impl PickerDraft {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Names this citation in the journal of deliveries, which holds no citation itself.
    pub(crate) fn fingerprint(&self) -> Option<Fingerprint> {
        let json = serde_json::to_vec(self).ok().filter(|_| !self.is_empty())?;
        Some(Fingerprint::of_bytes(&json))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    at_ms: u64,
    draft: PickerDraft,
}

/// The draft file of one picker profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drafts {
    path: PathBuf,
}

impl Drafts {
    pub fn beside(settings: &Path) -> Self {
        Self {
            path: settings.with_file_name("picker-draft.json"),
        }
    }

    /// Save `draft`, or remove the file when it is empty. Only one picker
    /// is open at a time, so the last engine to write wins.
    pub fn save(&self, draft: &PickerDraft) -> io::Result<()> {
        if draft.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let json = serde_json::to_vec(&File {
            version: VERSION,
            at_ms: now_ms(),
            draft: draft.clone(),
        })?;
        if json.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(directory) = self.path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        AtomicFile::new(&self.path, &json)?.replace()
    }

    /// The saved draft that may be offered again: not one that is in a document, or may be.
    pub(super) fn unsent(&self, deliveries: &Deliveries) -> Option<(PickerDraft, Duration)> {
        self.load().filter(|(draft, age)| {
            let sent = |mark| deliveries.may_be_in_a_document(&mark, SystemTime::now() - *age);
            !draft.fingerprint().is_some_and(sent)
        })
    }

    /// The saved draft, when there is a recent one Ibis wrote.
    pub fn load(&self) -> Option<(PickerDraft, Duration)> {
        if !fs::symlink_metadata(&self.path).ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(&self.path)
            .ok()?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        let file: File = serde_json::from_slice(&bytes).ok()?;
        let age = Duration::from_millis(now_ms().checked_sub(file.at_ms)?);
        (file.version == VERSION && age < KEPT_FOR && !file.draft.is_empty()).then_some((file.draft, age))
    }
}

/// The search and selected row stay in the warm session. Only the added
/// citation is available to an engine recovering from the file.
#[derive(Default)]
pub struct PickerResume {
    pub(super) citation: PickerDraft,
    pub(super) query: String,
    /// The next key replaces the search: nobody typed it in this opening.
    pub(super) query_offered: bool,
    pub(super) highlight: Option<ItemRef>,
    pub(super) chosen: Option<ItemRef>,
    pub(super) typed: Vec<super::session::Typed>,
    pub(super) dismissed_for: Option<Duration>,
    pub(super) destination: Option<ibis_core::destination::AppId>,
}

impl PickerResume {
    /// What the search shows while the library is still being read. The rest waits for it.
    pub(super) fn while_loading(&self) -> Self {
        Self {
            query: self.query.clone(),
            typed: self.typed.clone(),
            ..Self::default()
        }
    }
}

impl From<PickerDraft> for PickerResume {
    fn from(citation: PickerDraft) -> Self {
        Self {
            citation,
            ..Self::default()
        }
    }
}

/// A reference of the kept citation that the open library doesn't have, and its place there.
#[derive(Clone)]
pub(super) struct Missing {
    place: usize,
    item: ItemRef,
    details: PickerDetails,
}

impl PickerSession {
    /// The citation as a draft to save, with what the open library doesn't have.
    pub fn draft(&self) -> PickerDraft {
        let mut items: Vec<_> = self
            .added()
            .map(|(row, details)| (row.id.clone(), details.clone()))
            .collect();
        for missing in self.missing() {
            let place = missing.place.min(items.len());
            items.insert(place, (missing.item.clone(), missing.details.clone()));
        }
        PickerDraft {
            items,
            keep_order: self.keeps_order(),
            held: self.held_format().map(str::to_owned),
        }
    }

    /// Take back a saved citation in a new opening and redraw. Each reference is
    /// read afresh, a merged one where it went. One the open library doesn't
    /// have stays in the draft, and the picker says so.
    pub(super) fn restore_citation(&mut self, engine: &Engine, draft: PickerDraft) {
        let (mut found, mut missing) = (Vec::<(PickerRow, PickerDetails)>::new(), Vec::new());
        for (place, (item, details)) in draft.items.into_iter().enumerate() {
            let row = located(engine, &item)
                .and_then(|item| {
                    let item = request::ItemSelector::Id(item);
                    engine.show(&request::ShowRequest { item }).ok()
                })
                .and_then(|item| super::row(&item, self.language(), self.choices().details));
            match row {
                // Two that became one are cited once.
                Some(row) if found.iter().any(|(kept, with)| kept.id == row.id && *with == details) => {}
                Some(row) => found.push((row, details)),
                None => missing.push(Missing { place, item, details }),
            }
        }
        self.restored(found, missing, draft.keep_order, draft.held);
    }
}

/// The reference `item` names in the open library today.
pub(super) fn located(engine: &Engine, item: &ItemRef) -> Option<ItemRef> {
    let snapshot = engine.snapshot().ok()?;
    let row = snapshot
        .resolve_record(item)
        .or_else(|| snapshot.resolve_record(&engine.linked_reference(item)))?;
    Some(row.object.id().clone())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[cfg(test)]
mod tests;

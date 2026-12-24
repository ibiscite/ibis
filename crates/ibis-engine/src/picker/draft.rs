//! The citation being built, saved beside the picker's settings so that an
//! engine that restarts, or the private one a shell starts when the daemon is
//! out of reach, picks it up where it was.
//!
//! `picker-draft.json` holds the references added, their page, prefix,
//! suffix and form, the kept order and a format used once. Never the typed
//! search. It is removed once the citation is delivered or emptied, and is
//! ignored when older than [`KEPT_FOR`].

use super::session::PickerSession;
use crate::{Engine, request};
use ibis_core::contract::picker::PickerDetails;
use ibis_core::contract::{ItemRef, PICKER_DRAFT_RETENTION_SECONDS};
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
    /// The citation that was waiting when an editor asked for this one. Undo brings it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Box<PickerDraft>>,
}

impl PickerDraft {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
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

impl PickerSession {
    /// The citation as a draft to save.
    pub fn draft(&self) -> PickerDraft {
        PickerDraft {
            items: self
                .added()
                .map(|(row, details)| (row.id.clone(), details.clone()))
                .collect(),
            keep_order: self.keeps_order(),
            held: self.held_format().map(str::to_owned),
            waiting: self.waiting().cloned().map(Box::new),
        }
    }

    /// Take back a saved citation in a new opening and redraw. A reference
    /// the open library no longer has is left out; the others are read afresh.
    pub(super) fn restore_citation(&mut self, engine: &Engine, draft: PickerDraft) {
        let items = draft
            .items
            .into_iter()
            .filter_map(|(id, details)| {
                let item = engine
                    .show(&request::ShowRequest {
                        item: request::ItemSelector::Id(id),
                    })
                    .ok()?;
                Some((super::row(&item, self.language(), self.choices().details)?, details))
            })
            .collect();
        self.restored(items, draft.keep_order, draft.held);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[cfg(test)]
mod tests;

//! The citation being built, saved beside the picker's settings so that an
//! engine that restarts, or the private one a shell starts when the daemon is
//! out of reach, picks it up where it was.
//!
//! `picker-draft.json` holds the references added, their page, prefix,
//! suffix and form, the kept order and a format used once. Never the typed
//! search. Each library has a citation of its own there, which is removed
//! once it is delivered or emptied, and ignored when older than [`KEPT_FOR`].

use super::session::PickerSession;
use crate::delivered::{Deliveries, Whereabouts};
use crate::recents::DocumentScope;
use crate::service::now_ms;
use crate::service::verification::ConfirmedWork;
use crate::settings::{LibrarySetting, writer_lock};
use crate::{Engine, request};
use ibis_core::contract::picker::{PickerDetails, PickerRow};
use ibis_core::contract::{Fingerprint, ItemRef, Language, PICKER_DRAFT_RETENTION_SECONDS, Snapshot};
use ibis_os::atomic_file::AtomicFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const KEPT_FOR: Duration = Duration::from_secs(PICKER_DRAFT_RETENTION_SECONDS);
const MAX_BYTES: u64 = 256 * 1024;
const VERSION: u32 = 3;

/// Which list a repeated citation was taken from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RepeatOf {
    /// Reopen Last, which works in any document.
    Last,
    /// The citations of one document, which stay in it.
    Document(DocumentScope),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origin {
    pub read: bool,
    /// The generation of the citation history it was repeated from.
    pub repeat: Option<u64>,
    /// A repeat that doesn't say is never offered again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<RepeatOf>,
    /// The work recorded at delivery, before a repeat became an editable draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Fingerprint>,
}

impl Origin {
    fn ordinary(&self) -> bool {
        *self == Self::default()
    }

    /// Whether an opening on `document` may take this back.
    fn returns_to(&self, generation: u64, document: Option<&DocumentScope>) -> bool {
        self.repeat.is_none_or(|old| {
            old == generation
                && match &self.of {
                    Some(RepeatOf::Last) => true,
                    Some(RepeatOf::Document(cited_in)) => Some(cited_in) == document,
                    None => false,
                }
        })
    }
}

/// One reference of a kept citation. A key in a file can move to another entry,
/// so the work itself is kept beside its address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptItem {
    pub item: ItemRef,
    pub work: ConfirmedWork,
    pub details: PickerDetails,
    /// Ibis read the page from a highlight and nobody typed one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub page_proposed: bool,
    #[serde(default, skip_serializing_if = "Origin::ordinary")]
    pub(crate) origin: Origin,
}

impl KeptItem {
    pub(super) fn new(row: &PickerRow, details: &PickerDetails, page_proposed: bool) -> Self {
        Self {
            item: row.id.clone(),
            work: ConfirmedWork::shown(row),
            details: details.clone(),
            page_proposed,
            origin: Origin::default(),
        }
    }

    /// Where the open library has this work today, a merged one where it went.
    pub(crate) fn located(&self, snapshot: &Snapshot) -> Option<ItemRef> {
        let record = snapshot.get(&self.item)?.object.as_record()?;
        self.still(record).then(|| record.id.clone())
    }

    fn still(&self, record: &ibis_core::contract::Record) -> bool {
        match &self.origin.work {
            Some(work) => super::session::again::can_repeat(record, work, &self.details),
            None => self.origin.repeat.is_none() && self.work.still(record),
        }
    }

    /// This work as the open library shows it today.
    pub(super) fn row(&self, engine: &Engine, language: Language, details: super::RowDetails) -> Option<PickerRow> {
        let snapshot = engine.snapshot().ok()?;
        let item = request::ItemSelector::Id(self.located(&snapshot)?);
        let found = engine.show(&request::ShowRequest { item }).ok()?;
        // The library can have been read again since the snapshot.
        found.object.as_record().filter(|record| self.still(record))?;
        super::row(&found, language, details)
    }
}

/// What a picker session keeps of its citation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickerDraft {
    pub items: Vec<KeptItem>,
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

    pub(super) fn retain(&mut self, keep: impl Fn(&KeptItem) -> bool + Copy) {
        self.items.retain(keep);
        if let Some(waiting) = &mut self.waiting {
            waiting.retain(keep);
        }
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
    drafts: Vec<Saved>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    /// The library it was collected in. None before one is chosen.
    library: Option<LibrarySetting>,
    at_ms: u64,
    draft: PickerDraft,
}

impl Saved {
    fn age(&self) -> Option<Duration> {
        let age = Duration::from_millis(now_ms().checked_sub(self.at_ms)?);
        (age < KEPT_FOR && !self.draft.is_empty()).then_some(age)
    }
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

    /// Save the citation collected in `library`, or forget it when it is empty.
    /// Pickers of several engines share the file, so one lock covers reading and
    /// writing it, and the citations of other libraries stay as they are.
    pub fn save(&self, library: Option<&LibrarySetting>, draft: &PickerDraft) -> io::Result<()> {
        if draft.is_empty() && !self.is_file() {
            return Ok(());
        }
        let _writer = writer_lock(&self.path).map_err(io::Error::other)?;
        let mut drafts = self.read()?;
        drafts.retain(|saved| saved.library.as_ref() != library);
        if !draft.is_empty() {
            drafts.push(Saved {
                library: library.cloned(),
                at_ms: now_ms(),
                draft: draft.clone(),
            });
        }
        self.write(drafts)
    }

    pub(crate) fn forget_repeats(&self, generation: u64) -> io::Result<()> {
        if !self.is_file() {
            return Ok(());
        }
        let _writer = writer_lock(&self.path).map_err(io::Error::other)?;
        let mut drafts = self.read()?;
        for saved in &mut drafts {
            saved.draft.retain(|item| item.origin.repeat != Some(generation));
        }
        drafts.retain(|saved| !saved.draft.is_empty());
        self.write(drafts)
    }

    fn write(&self, drafts: Vec<Saved>) -> io::Result<()> {
        if drafts.is_empty() {
            return self.remove();
        }
        let json = serde_json::to_vec(&File {
            version: VERSION,
            drafts,
        })?;
        if json.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        AtomicFile::new(&self.path, &json)?.replace()
    }

    /// The citation saved for `library` that may be offered again: not one that is in a document,
    /// or went out without an answer. The last part is true when nobody can say where it is.
    pub(super) fn unsent(
        &self,
        library: Option<&LibrarySetting>,
        deliveries: &Deliveries,
    ) -> Option<(PickerDraft, Duration, bool)> {
        let (saved, age) = self.saved(library)?;
        // Reconstructing this from the age after a pause can put it after the handover.
        let since = SystemTime::UNIX_EPOCH + Duration::from_millis(saved.at_ms);
        let mark = saved.draft.fingerprint();
        let whereabouts = mark.map_or(Whereabouts::NotSent, |mark| deliveries.whereabouts(&mark, since));
        (whereabouts != Whereabouts::Sent).then_some((saved.draft, age, whereabouts == Whereabouts::Unknown))
    }

    /// Forget every library's citation.
    pub fn clear(&self) -> io::Result<()> {
        if !self.is_file() {
            return Ok(());
        }
        let _writer = writer_lock(&self.path).map_err(io::Error::other)?;
        self.remove()
    }

    fn remove(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// The citation saved for `library`, when there is a recent one Ibis wrote.
    pub fn load(&self, library: Option<&LibrarySetting>) -> Option<(PickerDraft, Duration)> {
        self.saved(library).map(|(saved, age)| (saved.draft, age))
    }

    fn saved(&self, library: Option<&LibrarySetting>) -> Option<(Saved, Duration)> {
        let mut drafts = self.read().ok()?.into_iter();
        let saved = drafts.find(|saved| saved.library.as_ref() == library)?;
        let age = saved.age()?;
        Some((saved, age))
    }

    fn is_file(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|found| found.is_file())
    }

    /// The recent citations in the file, none when Ibis did not write it. One that
    /// cannot be read just now is an error, so that no save replaces it.
    fn read(&self) -> io::Result<Vec<Saved>> {
        if !self.is_file() {
            return Ok(Vec::new());
        }
        let mut bytes = Vec::new();
        fs::File::open(&self.path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        let file = serde_json::from_slice::<File>(&bytes).ok();
        let drafts = file.filter(|file| file.version == VERSION).map(|file| file.drafts);
        Ok(drafts
            .into_iter()
            .flatten()
            .filter(|saved| saved.age().is_some())
            .collect())
    }
}

/// The search and selected row stay in the warm session. Only the added
/// citation is available to an engine recovering from the file.
#[derive(Default)]
pub struct PickerResume {
    pub(super) not_taken: Option<ibis_core::contract::picker::PickerStatus>,
    pub(super) citation: PickerDraft,
    pub(super) query: String,
    pub(super) read_query: bool,
    /// The next key replaces the search: nobody typed it in this opening.
    pub(super) query_offered: bool,
    pub(super) highlight: Option<ItemRef>,
    pub(super) chosen: Option<ItemRef>,
    pub(super) typed: Vec<super::session::Typed>,
    pub(super) dismissed_for: Option<Duration>,
    pub(super) destination: Option<ibis_core::destination::AppId>,
    /// Instead of `citation`: one of the open document, to be changed.
    pub(super) correcting: Option<super::correction::Correcting>,
}

impl PickerResume {
    /// What the search shows while the library is still being read. The rest waits for it.
    pub(super) fn while_loading(&self) -> Self {
        Self {
            not_taken: self.not_taken.clone(),
            query: self.query.clone(),
            read_query: self.read_query,
            highlight: self.highlight.clone(),
            chosen: self.chosen.clone(),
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
    pub(super) kept: KeptItem,
}

impl PickerSession {
    pub(super) fn saved_draft(&self) -> PickerDraft {
        let mut draft = self.draft();
        draft.retain(|item| !item.origin.read || item.details == PickerDetails::default());
        draft
    }

    /// The citation as a draft to save, with what the open library doesn't have.
    pub fn draft(&self) -> PickerDraft {
        self.with_missing_and_waiting(PickerDraft {
            items: self.kept_added().collect(),
            keep_order: self.keeps_order(),
            held: self.held_format().map(str::to_owned),
            waiting: None,
        })
    }

    /// These belong to the draft even though the preview cannot cite them.
    pub(super) fn with_missing_and_waiting(&self, mut draft: PickerDraft) -> PickerDraft {
        for missing in self.missing() {
            let place = missing.place.min(draft.items.len());
            draft.items.insert(place, missing.kept.clone());
        }
        draft.waiting = self.waiting().cloned().map(Box::new);
        draft
    }

    /// Whether this opening may take back a kept reference. A repeat stays in its document.
    pub(super) fn takes_back(&self, kept: &KeptItem) -> bool {
        kept.origin
            .returns_to(*self.opening.history_epoch, self.opening.cited_in.as_ref())
    }

    /// Take back a saved citation in a new opening and redraw. Each reference is
    /// read afresh, a merged one where it went. One the open library doesn't
    /// have, or has another work for, stays in the draft, and the picker says so.
    pub(super) fn restore_citation(&mut self, engine: &Engine, draft: PickerDraft) {
        let (mut found, mut missing) = (Vec::<(PickerRow, KeptItem)>::new(), Vec::new());
        let items = draft.items.into_iter().filter(|kept| self.takes_back(kept));
        for (place, kept) in items.enumerate() {
            match kept.row(engine, self.language(), self.choices().details) {
                // Two that became one are cited once. One repeated on purpose stays.
                Some(row)
                    if found.iter().any(|(other, was)| {
                        was.item != kept.item && other.id == row.id && was.details == kept.details
                    }) => {}
                Some(row) => found.push((row, kept)),
                None => missing.push(Missing { place, kept }),
            }
        }
        let found = found
            .into_iter()
            .map(|(row, kept)| (row, kept.details, kept.page_proposed, kept.origin));
        let held = draft
            .held
            .filter(|id| crate::outputs::is_custom_style(id) || crate::outputs::find(id).is_some());
        self.restored(found, missing, draft.keep_order, held);
    }
}

#[cfg(test)]
mod tests;

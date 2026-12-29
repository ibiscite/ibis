//! The one record of what Ibis did to a person's documents.
//!
//! A change is written down whole, and on the disk, before its first step may
//! start. A step is what one document does in one go. The record needs nothing
//! from what planned it: the words, the end after a stop and Undo all come from
//! the steps.
//!
//! Each change has a file of its own. Its first line is the change, and every
//! later line says what happened since. The start of each step reaches the
//! disk before the write. Without its answer the document is asked what stands.
use crate::Cancellation;
use crate::write::{Locked, Proposals, WriteError, WriteProblem};
use ibis_core::contract::write::{Became, Claim};
use ibis_core::contract::{Fingerprint, FingerprintWriter};
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private, sync_directory};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(test)]
mod attack;
#[cfg(test)]
mod attack2;
pub(crate) mod bib;
pub(crate) mod file;
#[cfg(test)]
pub(crate) mod laws;
mod needed;
pub(crate) mod output;
pub(crate) mod requests;
#[cfg(test)]
mod tests;
pub(crate) mod text;
#[cfg(test)]
mod undo_tests;
pub(crate) mod waiting;
pub(crate) mod zotero;

/// Another number means that another version of Ibis wrote the record. This one
/// then changes nothing.
const VERSION: u32 = 1;
/// How long a step may take.
const LIMIT: Duration = Duration::from_secs(30);
/// Changes remembered, and those of them that keep their text for an Undo.
const MAX_CHANGES: usize = 300;
const MAX_UNDO: usize = 20;
/// How the name of a record starts while its change is under way.
const OPEN: &str = "open-";

pub(crate) fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(u64::MAX))
}

/// What a person agreed to, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    /// The stable name of what the person did, such as `add-reference`.
    pub action: String,
    /// The same in the words they agreed to, for its Undo. Whatever made the
    /// change can be gone by then.
    pub title: String,
    /// The app that proposed it. Only a person agrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    /// The question this is the yes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Fingerprint>,
    /// The print of `action` and what the person was shown, see [`Change::shown`].
    pub yes: Fingerprint,
    /// The files whose names have to follow this list even after a stop.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renamed: Vec<file::Rename>,
    /// In their order: a later one can count on what an earlier one put.
    pub steps: Vec<Step>,
}

/// What a change came to. It can be a part of it, as the claims say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Receipt {
    /// Its name, for Undo.
    pub change: Fingerprint,
    pub claims: Vec<Claim>,
}

/// What one document does in one go: all of its edits, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Step {
    pub document: Document,
    pub edits: Vec<Edit>,
    /// What it was planned by and doesn't write itself. When one of them reads
    /// otherwise, the step isn't made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relies: Vec<Relied>,
    /// What tells this very step from the same words of someone else. The
    /// document keeps it in the same write, or shows it: a `.bib` is a person's
    /// own and gets no mark, so it is the print of the whole file as written.
    pub mark: Fingerprint,
    /// Which file a whole-file Undo may delete.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) created: Option<Fingerprint>,
    /// Replayed from the open record until the write is settled.
    #[serde(skip)]
    pub(crate) staged: Option<Staged>,
}

/// The two identities at an exchange. A creation takes an unused name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Staged {
    file: Fingerprint,
    replaces: Option<Fingerprint>,
}

/// What stood somewhere when a step was planned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Relied {
    pub document: Document,
    /// As in an [`Edit`], or empty for the whole document.
    pub spot: String,
    /// As [`Carrier::print`] gives it. None where nothing stood.
    pub print: Option<Fingerprint>,
}

/// Where a step happens. Each kind has one [`Carrier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Document {
    /// A `.bib` on this computer, by its real place.
    Bib {
        path: PathBuf,
    },
    Text {
        path: PathBuf,
    },
    Output {
        path: PathBuf,
    },
    Upload {
        service: String,
    },
    Zotero {
        library: ibis_core::contract::LibraryId,
    },
    #[cfg(test)]
    Invented {
        path: PathBuf,
    },
}

/// One spot of a document, before and after. Undo is the same edit backwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Edit {
    /// The document's own name for the spot: a citation key, a mention. Never
    /// a position. When the name fits two, the spot counts as changed.
    pub spot: String,
    /// None where nothing stands.
    pub before: Option<Text>,
    pub after: Option<Text>,
    /// Where a new spot goes, in the document's own words, such as the text it
    /// takes the place of. Only the carrier reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Edits this one counts on, by step and place. It isn't made without
    /// them, and Undo leaves them while it stays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Text {
    /// A copy in flight. Its print alone goes into the record.
    #[serde(skip)]
    pub bytes: Option<output::Ready>,
    pub print: Fingerprint,
    /// Kept only while Undo is offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What became of an edit. The edits of a step are written together, but Undo
/// decides spot by spot. So a step has no state of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    Planned,
    Started,
    Done,
    NotDone,
    /// Look there: nobody can tell.
    Unknown,
    /// Undo is at it.
    TakingBack,
    /// Only what Ibis took back itself.
    TakenBack,
    /// Someone else took it out before Ibis could.
    Gone,
    /// Undo left it. It keeps its text, and can be taken back later.
    Left(Why),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Why {
    /// Someone changed it since.
    Changed,
    /// This, for a person, still uses it.
    Used(String),
    /// Nobody can tell whether something uses it, such as this.
    CantTell(Option<String>),
}

/// What stands at a spot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Now {
    Before,
    After,
    /// Someone else's.
    Changed,
}

/// What a carrier gets to do: all of `moves` in one go, or none.
pub(crate) struct Order<'a> {
    permit: &'a Permit,
    /// To keep in the same write, where the document has a place for it.
    pub mark: &'a Fingerprint,
    moves: Vec<Move<'a>>,
    step: &'a Step,
    created: Option<&'a Fingerprint>,
    staged: std::cell::Cell<Option<ibis_os::atomic_file::StoredFile>>,
    temporary: std::cell::OnceCell<PathBuf>,
    /// The file whose remaining users were checked.
    input: Option<bib::Input>,
}

impl<'a> Order<'a> {
    fn proof(&self) -> Result<Fingerprint, WriteError> {
        let mut print = FingerprintWriter::new(std::io::sink());
        let p = self.permit;
        // Creation learns the identity during the write. Undo already knows it.
        let created = if p.back { self.created } else { None };
        let order = (&p.change, p.step, &p.document, p.back, self.mark, created, &self.moves);
        serde_json::to_writer(&mut print, &order).map_err(|_| WriteProblem::Invalid)?;
        Ok(print.finish().0)
    }

    /// The moves, for `document` and nobody else, as long as the permit runs.
    pub fn moves(&self, document: &Document) -> Result<&[Move<'a>], WriteError> {
        if self.step.document != *document
            || self.moves.is_empty()
            || self.permit.document != *document
            || self.permit.proof != self.proof()?
        {
            return Err(WriteProblem::Changed.into());
        }
        self.permit.check()?;
        Ok(&self.moves)
    }
}

/// An edit to carry out, or to take back.
#[derive(Clone, Copy, Serialize)]
pub(crate) struct Move<'a> {
    pub edit: &'a Edit,
    pub back: bool,
}

/// What a document says of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    /// For each edit, in its order.
    pub now: Vec<Now>,
    /// The document shows the step's mark: it was this step that wrote it.
    pub marked: bool,
}

/// Leave to carry out one step, once. After `until` nobody uses it any more. A
/// request that is on its way by then can still arrive, so the step counts as
/// unknown until its document is read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Permit {
    pub change: Fingerprint,
    pub step: usize,
    pub document: Document,
    /// To take the step back.
    pub back: bool,
    pub until: u64,
    pub(crate) proof: Fingerprint,
}

impl Permit {
    /// The last look at the time, for whoever is about to write.
    pub fn check(&self) -> Result<(), WriteError> {
        if now() > self.until {
            return Err(WriteProblem::NotWritten.into());
        }
        Ok(())
    }
}

/// Both prints and the reasons to leave edits come from one reading.
pub(crate) struct Review {
    input: Option<bib::Input>,
    mark: Fingerprint,
    needed: Vec<(usize, Why)>,
}

/// What writes into one kind of document. It decides nothing: it is given
/// edits, and says what stands.
pub(crate) trait Carrier {
    /// After a stop in the middle of a write, put away what it left, before
    /// anyone looks. What someone else wrote is never deleted.
    fn settle(&self, files: &Locked) -> Result<(), WriteError>;

    /// What stands at each spot. An error when nobody can tell now.
    fn look(&self, step: &Step) -> Result<Seen, WriteError>;

    /// The print of what stands at `spot`, trimmed as a [`Text`] has it, or of the
    /// whole document as it is for an empty one. None where nothing stands, an
    /// error when nobody can tell.
    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError>;

    /// Who would still need what goes, and the mark after these moves.
    fn review(&self, files: &Proposals, moves: &[Move<'_>], skip: &[&Path]) -> Result<Review, WriteError>;

    /// Carry `order` out only while every spot still says what its move starts
    /// from, or else answer [`WriteProblem::Changed`]: nothing was written. Comparing and writing are
    /// one act: nobody's words can get lost between them. `check` is the last
    /// look at everything else, and at the permit.
    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError>;
}

impl Edit {
    fn has_way_back(&self) -> bool {
        let mut sides = self.before.iter().chain(&self.after);
        sides.all(|text| text.text.is_some())
    }

    fn drop_text(&mut self) {
        self.at = None;
        for text in self.before.iter_mut().chain(&mut self.after) {
            text.text = None;
        }
    }
}

impl Step {
    /// What `permit` allows, of the edits that are at it now.
    fn order<'a>(&'a self, permit: &'a Permit, states: &[State]) -> Order<'a> {
        let edits = self
            .edits
            .iter()
            .zip(states)
            .filter(|(_, state)| state.runs(permit.back));
        let moves = edits.map(|(edit, _)| Move {
            edit,
            back: permit.back,
        });
        Order {
            step: self,
            permit,
            mark: &self.mark,
            moves: moves.collect(),
            staged: Default::default(),
            temporary: Default::default(),
            created: self.created.as_ref(),
            input: None,
        }
    }
}

impl Change {
    pub fn by_person(action: &str, title: String, steps: Vec<Step>) -> Result<Self, WriteError> {
        Ok(Self {
            action: action.into(),
            title,
            proposed_by: None,
            answers: None,
            yes: Self::shown(action, &steps)?,
            renamed: Vec::new(),
            steps,
        })
    }

    /// The print a person says yes to: the action and every spot, before and
    /// after. The rest of a document may change meanwhile, and the language of
    /// the title too, and the yes still stands.
    fn shown(action: &str, steps: &[Step]) -> Result<Fingerprint, WriteError> {
        let side = |text: &Option<Text>| text.as_ref().map(|text| text.print.clone());
        let edits = |step: &Step| -> Vec<_> {
            let edits = step.edits.iter();
            edits
                .map(|edit| {
                    (
                        edit.spot.clone(),
                        edit.at.clone(),
                        side(&edit.before),
                        side(&edit.after),
                    )
                })
                .collect()
        };
        let all: Vec<_> = steps.iter().map(|step| (&step.document, edits(step))).collect();
        let bytes = serde_json::to_vec(&(action, &all)).map_err(|_| WriteProblem::Invalid)?;
        Ok(Fingerprint::of_bytes(&bytes))
    }
}

impl State {
    fn runs(&self, back: bool) -> bool {
        *self == if back { Self::TakingBack } else { Self::Started }
    }

    /// What a person is told of `edit` in `document`, in this state.
    fn claim(&self, document: &Document, edit: &Edit) -> Claim {
        let (is, by) = match self {
            Self::Done => (Became::Done, None),
            Self::NotDone => (Became::NotDone, None),
            Self::TakenBack => (Became::TakenBack, None),
            Self::Gone => (Became::Gone, None),
            Self::Left(Why::Changed) => (Became::Changed, None),
            Self::Left(Why::Used(by)) => (Became::Used, Some(by.clone())),
            Self::Left(Why::CantTell(by)) => (Became::CantTell, by.clone()),
            Self::Planned | Self::Started | Self::TakingBack | Self::Unknown => (Became::Unknown, None),
        };
        Claim {
            spot: edit.spot.clone(),
            is,
            by,
            folder_asked: *self == Self::TakenBack && document.asks_folder(edit),
        }
    }

    fn open(&self) -> bool {
        matches!(self, Self::Planned | Self::Started | Self::TakingBack)
    }

    /// Whether something of ours stands there, as far as the record knows.
    fn stands(&self) -> bool {
        matches!(self, Self::Done | Self::Left(_))
    }
}

impl Document {
    /// The file it is, if it is one that Ibis writes.
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::Bib { path } | Self::Text { path } | Self::Output { path } => Some(path),
            Self::Zotero { .. } | Self::Upload { .. } => None,
            #[cfg(test)]
            Self::Invented { .. } => None,
        }
    }

    /// Its name for a person. Not every document has a path.
    pub fn place(&self) -> String {
        match self {
            Self::Bib { path } | Self::Text { path } | Self::Output { path } => crate::write::place(path),
            Self::Zotero { .. } => "Zotero".into(),
            Self::Upload { service } => service.clone(),
            #[cfg(test)]
            Self::Invented { path } => crate::write::place(path),
        }
    }

    /// Whether taking `edit` back asks the texts in the document's folder.
    fn asks_folder(&self, edit: &Edit) -> bool {
        match self {
            Self::Bib { .. } => bib::adds_entry(edit),
            Self::Text { .. } | Self::Output { .. } | Self::Zotero { .. } | Self::Upload { .. } => false,
            #[cfg(test)]
            Self::Invented { .. } => false,
        }
    }

    pub fn carrier(&self) -> Result<Box<dyn Carrier + '_>, WriteError> {
        Ok(match self {
            // Only the authorized client can send.
            Self::Zotero { .. } | Self::Upload { .. } => return Err(WriteProblem::Invalid.into()),
            #[cfg(not(test))]
            Self::Bib { path } => Box::new(bib::Bib(path)),
            #[cfg(test)]
            Self::Bib { path } => laws::watched(path, Box::new(bib::Bib(path))),
            #[cfg(not(test))]
            Self::Text { path } => Box::new(text::Paper(path)),
            #[cfg(test)]
            Self::Text { path } => laws::watched(path, Box::new(text::Paper(path))),
            #[cfg(not(test))]
            Self::Output { path } => Box::new(output::Output(path)),
            #[cfg(test)]
            Self::Output { path } => laws::watched(path, Box::new(output::Output(path))),
            #[cfg(test)]
            Self::Invented { path } => laws::carrier(path),
        })
    }
}

/// A change with all that happened to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    logbook: u32,
    pub at: u64,
    pub change: Change,
    /// One for each edit of each step.
    pub states: Vec<Vec<State>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) collection: Option<crate::write::zotero::Collected>,
    /// For each step that Undo is at, the mark that proves it was taken back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    back: Vec<Option<Fingerprint>>,
    /// A replacement during a stopped Undo can contain an identical entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    originals: Vec<Option<Fingerprint>>,
    /// How often Undo was refused for what someone changed since.
    #[serde(default)]
    pub refused: u8,
    #[serde(default)]
    warned: bool,
}

/// What happened since the line before. One that a stop cut short says nothing:
/// what was open before it still is, and the documents are asked.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Line {
    Step {
        step: usize,
        is: Vec<State>,
        at: u64,
    },
    Staged {
        step: usize,
        staged: Staged,
    },
    /// Of all steps at once.
    Undo {
        states: Vec<Vec<State>>,
        marks: Vec<Option<Fingerprint>>,
        originals: Vec<Option<Fingerprint>>,
        at: u64,
    },
    Refused,
    Warned,
}

impl Record {
    fn follow(&mut self, line: Line) {
        let fits = |old: &Vec<State>, new: &Vec<State>| old.len() == new.len();
        match line {
            Line::Step { step, is, .. } => {
                if let Some(states) = self.states.get_mut(step).filter(|states| fits(states, &is)) {
                    *states = is;
                }
            }
            Line::Staged { step, staged } => {
                if let Some(step) = self.change.steps.get_mut(step) {
                    if staged.replaces.is_none() {
                        step.created = Some(staged.file.clone());
                    }
                    step.staged = Some(staged);
                }
            }
            Line::Undo {
                states,
                marks,
                originals,
                ..
            } => {
                if self.states.len() == states.len() && self.states.iter().zip(&states).all(|(old, new)| fits(old, new))
                {
                    self.states = states;
                    self.back = marks;
                    self.originals = originals;
                    for step in &mut self.change.steps {
                        step.staged = None;
                    }
                }
            }
            Line::Warned => self.warned = true,
            Line::Refused => self.refused = self.refused.saturating_add(1),
        }
    }

    fn edits(&self) -> impl Iterator<Item = (&Edit, &State)> {
        let edits = self.change.steps.iter().flat_map(|step| &step.edits);
        edits.zip(self.states.iter().flatten())
    }

    /// The step `at` with the mark that its document shows once what is under
    /// way there is done.
    fn asked(&self, at: usize) -> Step {
        let mut step = self.change.steps[at].clone();
        let back = self.states[at].contains(&State::TakingBack);
        if let Some(mark) = self.back.get(at).cloned().flatten().filter(|_| back) {
            step.mark = mark;
        }
        step
    }

    fn under_way(&self) -> bool {
        self.edits().any(|(_, state)| state.open())
    }

    /// Whether a person is offered to take it back.
    pub fn undoable(&self) -> bool {
        self.edits().any(|(edit, state)| state.stands() && edit.has_way_back())
    }

    fn forget(&mut self) {
        self.drop_text(|_| false);
        self.change.title.clear();
        self.change.renamed.clear();
    }

    /// Drop the texts, but for the edits in a state to `keep`.
    fn drop_text(&mut self, keep: impl Fn(&State) -> bool) {
        let edits = self.change.steps.iter_mut().flat_map(|step| &mut step.edits);
        let states = self.states.iter().flatten();
        let edits = edits.zip(states).filter(|(_, state)| !keep(state));
        edits.for_each(|(edit, _)| edit.drop_text());
        if !self.undoable() && self.collection.as_ref().is_some_and(|made| !made.pending) {
            self.collection = None;
        }
    }
}

enum Read {
    Known(Box<Record>),
    /// Of a newer Ibis.
    Newer,
    /// Something was here, and nobody knows what.
    Damaged,
}

/// The record in `bytes`. One whose change ended has a line that says so.
fn read(bytes: &[u8], open: bool) -> Read {
    #[derive(Deserialize)]
    struct Head {
        logbook: u32,
    }
    let mut lines = bytes.split(|byte| *byte == b'\n');
    let first = lines.next().unwrap_or_default();
    match serde_json::from_slice::<Head>(first) {
        Ok(head) if head.logbook != VERSION => return Read::Newer,
        Err(_) => return Read::Damaged,
        Ok(_) => {}
    }
    let Ok(mut record) = serde_json::from_slice::<Record>(first) else {
        return Read::Damaged;
    };
    let sizes = record.change.steps.iter().map(|step| step.edits.len());
    if !sizes.eq(record.states.iter().map(Vec::len)) {
        return Read::Damaged;
    }
    lines
        .filter_map(|line| serde_json::from_slice(line).ok())
        .for_each(|line| record.follow(line));
    if !open && record.under_way() {
        return Read::Damaged;
    }
    Read::Known(Box::new(record))
}

/// The folder of the records, beside the app's `settings.json`.
#[derive(Debug, Clone)]
pub(crate) struct Logbook {
    dir: PathBuf,
}

impl Logbook {
    pub(crate) fn waiting_files(&self) -> Vec<(Fingerprint, PathBuf)> {
        self.places()
            .into_iter()
            .filter(|(_, _, open)| *open)
            .filter_map(|(id, ..)| {
                let record = self.record(&id)?;
                let steps = &record.change.steps;
                let list = steps
                    .iter()
                    .find(|step| matches!(step.document, Document::Bib { .. }))?;
                (record.under_way() && record.warned && steps.len() > 1).then_some((id, list.document.file()?.into()))
            })
            .collect()
    }

    pub(crate) fn let_go(&self, path: &Path, named: Option<&Fingerprint>) -> Result<Vec<PathBuf>, WriteError> {
        let _turn = self.turn()?;
        self.known()?;
        let mut left = Vec::new();
        for (id, list) in self.waiting_files() {
            if path != list || named.is_some_and(|named| named != &id) {
                continue;
            }
            let record = self.record(&id).ok_or(WriteProblem::Changed)?;
            for (at, states) in record.states.iter().enumerate() {
                let states = states
                    .iter()
                    .map(|state| match state {
                        State::Planned => State::NotDone,
                        State::Started | State::TakingBack => State::Unknown,
                        other => other.clone(),
                    })
                    .collect();
                self.add(&id, &said(at, states), true)?;
            }
            self.close(&id);
            left.extend(
                record
                    .change
                    .steps
                    .into_iter()
                    .filter_map(|step| step.document.file().map(Path::to_owned)),
            );
        }
        if named.is_some() && left.is_empty() {
            return Err(WriteProblem::Changed.into());
        }
        Ok(left)
    }

    pub fn beside(settings: &Path) -> Self {
        Self {
            dir: settings.with_file_name("logbook"),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The turn to write a line. Held only that long.
    fn turn(&self) -> Result<FileLock, WriteError> {
        let failed = |_| WriteError::from(WriteProblem::NotSaved);
        let note = |path: &Path| AtomicFile::new(path, b"").and_then(AtomicFile::replace).map_err(failed);
        if self.is_lost() && !self.lost().exists() {
            note(&self.lost())?;
        }
        ibis_os::paths::private_folder(&self.dir).map_err(failed)?;
        if !self.begun().exists() {
            note(&self.begun())?;
        }
        let file = open_private(&self.dir.join(".lock")).map_err(failed)?;
        FileLock::acquire(file, Duration::from_secs(3)).map_err(failed)
    }

    /// Says that there was a logbook: without it, a lost one would read as none.
    fn begun(&self) -> PathBuf {
        self.dir.with_file_name("logbook-begun")
    }

    /// Says that one was lost, until the person knows.
    fn lost(&self) -> PathBuf {
        self.dir.with_file_name("logbook-lost")
    }

    pub fn is_lost(&self) -> bool {
        self.lost().exists() || self.begun().exists() && !self.dir.exists()
    }

    /// Tell the person of what the logbook can't say any more. Once.
    pub fn tell_losses(&self, files: &Locked) {
        if self.is_lost() && files.report(&[("recovered-no-logbook".into(), Vec::new())]).is_ok() && self.turn().is_ok()
        {
            let _ = std::fs::remove_file(self.lost());
        }
        for (_, path, open) in self.places() {
            if matches!(std::fs::read(&path).map(|bytes| read(&bytes, open)), Ok(Read::Damaged)) {
                files.damaged(&path);
            }
        }
    }

    /// Every record's name and place, and whether its change is under way.
    fn places(&self) -> Vec<(Fingerprint, PathBuf, bool)> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let places = entries.filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let open = name.strip_prefix(OPEN);
            let id = serde_json::from_value(open.unwrap_or(name).into()).ok()?;
            Some((id, entry.path(), open.is_some()))
        });
        places.collect()
    }

    fn place(&self, id: &Fingerprint) -> PathBuf {
        let open = self.dir.join(format!("{OPEN}{}", id.as_str()));
        if open.exists() {
            open
        } else {
            self.dir.join(id.as_str())
        }
    }

    /// Whether a change is under way, or was when Ibis stopped.
    pub fn is_open(&self) -> bool {
        self.places().iter().any(|(_, _, open)| *open)
    }

    pub fn record(&self, id: &Fingerprint) -> Option<Record> {
        let path = self.place(id);
        let open = path.file_name()?.to_str()?.starts_with(OPEN);
        match read(&std::fs::read(path).ok()?, open) {
            Read::Known(record) => Some(*record),
            Read::Newer | Read::Damaged => None,
        }
    }

    /// The changes that Undo can take back, the oldest first.
    pub fn undoable(&self) -> Vec<(Fingerprint, Record)> {
        let records = self.places().into_iter().filter(|(_, _, open)| !open);
        let records = records.filter_map(|(id, ..)| Some((self.record(&id)?, id)));
        let mut records: Vec<_> = records
            .filter(|(record, _)| record.undoable())
            .map(|(record, id)| (id, record))
            .collect();
        records.sort_by_key(|(_, record)| record.at);
        records
    }

    /// The other files of the change, and manuscripts corrected on their own.
    fn documents_with(&self, document: &Document) -> Vec<PathBuf> {
        let records = self.places().into_iter().filter_map(|(id, ..)| self.record(&id));
        let steps = records.map(|record| record.change.steps);
        let steps = steps.filter(|steps| {
            let text = |step: &Step| matches!(step.document, Document::Text { .. });
            steps
                .iter()
                .any(|step| step.document == *document || step.relies.iter().any(|input| input.document == *document))
                || matches!(steps.as_slice(), [step] if text(step))
        });
        let named = steps.flatten().flat_map(|step| {
            let relies = step.relies.into_iter().map(|relied| relied.document);
            std::iter::once(step.document).chain(relies).collect::<Vec<_>>()
        });
        let others = named.filter(|named| named != document && !matches!(named, Document::Output { .. }));
        others.filter_map(|named| named.file().map(Path::to_owned)).collect()
    }

    /// Refused while a record is there that only a newer Ibis can follow.
    pub fn known(&self) -> Result<(), WriteError> {
        for (_, path, open) in self.places() {
            if matches!(std::fs::read(&path).map(|bytes| read(&bytes, open)), Ok(Read::Newer)) {
                return Err(WriteProblem::NewerIbis.into());
            }
        }
        Ok(())
    }

    fn available(&self, change: &Change) -> Result<(), WriteError> {
        // One document, one change at a time.
        for (id, _, open) in self.places() {
            let Some(other) = self.record(&id).filter(|other| open && other.under_way()) else {
                continue;
            };
            let holds = |step: &Step| {
                other.change.steps.iter().any(|held| {
                    held.document == step.document
                        || held
                            .document
                            .file()
                            .is_some_and(|path| step.document.file() == Some(path))
                })
            };
            if change.steps.iter().any(holds) {
                if other.warned && other.change.action == "merge" {
                    let paths: Vec<_> = other
                        .change
                        .steps
                        .iter()
                        .zip(&other.states)
                        .filter(|(_, states)| states.iter().any(State::open))
                        .map(|(step, _)| step.document.place())
                        .collect();
                    return Err(WriteError::naming(
                        WriteProblem::MergeHalfway,
                        paths.iter().map(String::as_str),
                    ));
                }
                ibis_os::sync::log(format_args!("change {} is still under way", id.as_str()));
                return Err(WriteProblem::Busy.into());
            }
        }
        Ok(())
    }

    /// Write `change` down. When this returns, the disk has all of it, and its
    /// first step may start.
    pub fn begin(&self, change: Change) -> Result<Fingerprint, WriteError> {
        let _turn = self.turn()?;
        self.known()?;
        for (at, step) in change.steps.iter().enumerate() {
            let prior = &change.steps[..at];
            if prior.iter().any(|other| {
                other.document == step.document
                    || step
                        .document
                        .file()
                        .is_some_and(|path| other.document.file() == Some(path))
            }) || step
                .edits
                .iter()
                .flat_map(|edit| &edit.needs)
                .any(|&(on, place)| prior.get(on).and_then(|s| s.edits.get(place)).is_none())
            {
                return Err(WriteProblem::Invalid.into());
            }
        }
        self.available(&change)?;
        let id = Fingerprint::of_bytes(format!("change {}", Proposals::new_id()).as_bytes());
        let record = Record {
            logbook: VERSION,
            at: now(),
            states: change
                .steps
                .iter()
                .map(|step| vec![State::Planned; step.edits.len()])
                .collect(),
            change,
            back: Vec::new(),
            originals: Vec::new(),
            collection: None,
            refused: 0,
            warned: false,
        };
        write(&self.dir.join(format!("{OPEN}{}", id.as_str())), &record)?;
        Ok(id)
    }

    /// Inspect the documents without holding the logbook turn. Reserve the
    /// step only if the same plan is still waiting when we take the turn.
    pub fn start(&self, id: &Fingerprint, step: usize) -> Result<Permit, WriteError> {
        let record = self.record(id).ok_or(WriteProblem::Changed)?;
        let states = record.states.get(step).ok_or(WriteProblem::Changed)?;
        if !states.iter().all(|state| *state == State::Planned)
            || record.states.iter().flatten().any(|state| state.runs(false))
        {
            return Err(WriteProblem::Changed.into());
        }
        relied(&record.change.steps, step, &record.states)?;
        required(&record.change.steps, step, &record.states)?;
        let _turn = self.turn()?;
        if self.record(id).is_none_or(|current| current.states != record.states) {
            return Err(WriteProblem::Changed.into());
        }
        let mut record = record;
        record.states[step].fill(State::Started);
        let permit = permit(id, &record, step, false)?;
        self.add(id, &said(step, record.states[step].clone()), true)?;
        Ok(permit)
    }

    /// What became of all that `permit` allowed: done, not done or unknown. The
    /// steps that need it don't start without it. A late "done" leaves the
    /// step open until its document is read again. An answer
    /// without a permit that runs changes nothing.
    pub fn ended(&self, permit: &Permit, is: State) -> Result<(), WriteError> {
        let is = match (permit.back, is) {
            (_, State::Unknown) => State::Unknown,
            (false, State::Done) => State::Done,
            (false, State::NotDone) => State::NotDone,
            (true, State::Done) => State::TakenBack,
            (true, State::NotDone) => State::Done,
            _ => return Err(WriteProblem::Invalid.into()),
        };
        self.became(permit, |_| is.clone())
    }

    /// The same, with an answer for each edit by its place in the step.
    fn became(&self, permit: &Permit, is: impl Fn(usize) -> State) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let id = &permit.change;
        let mut record = self.record(id).ok_or(WriteProblem::Changed)?;
        let steps = &record.change.steps;
        let here = steps
            .get(permit.step)
            .is_some_and(|step| step.document == permit.document);
        if !here || !record.states[permit.step].iter().any(|state| state.runs(permit.back)) {
            return Err(WriteProblem::Changed.into());
        }
        if self::permit(id, &record, permit.step, permit.back)?.proof != permit.proof {
            return Err(WriteProblem::Changed.into());
        }
        let late = permit.check().is_err();
        let mut states = record.states[permit.step].clone();
        for (at, state) in states
            .iter_mut()
            .enumerate()
            .filter(|(_, state)| state.runs(permit.back))
        {
            *state = is(at);
        }
        let claims = if permit.back { State::TakenBack } else { State::Done };
        if !(late && states.contains(&claims)) {
            let remote = matches!(permit.document, Document::Zotero { .. } | Document::Upload { .. });
            self.add(id, &said(permit.step, states.clone()), remote)?;
            record.states[permit.step] = states;
        }
        for at in permit.step + 1..steps.len() {
            let missing = |(on, edit): &(usize, usize)| match record.states[*on][*edit] {
                State::Done => false,
                State::Planned | State::Started => *on == permit.step,
                _ => true,
            };
            let missing = steps[at].edits.iter().flat_map(|edit| &edit.needs).any(missing);
            if !permit.back && record.states[at].contains(&State::Planned) && missing {
                record.states[at].fill(State::NotDone);
                self.add(id, &said(at, record.states[at].clone()), false)?;
            }
        }
        self.close(id);
        Ok(())
    }

    fn history_off(&self) -> bool {
        crate::recents::disabled(&self.dir.with_file_name("settings.json"))
    }

    /// Give a change that ended its name for good, and make room.
    fn close(&self, id: &Fingerprint) {
        let Some(mut record) = self.record(id).filter(|r| !r.under_way()) else {
            return;
        };
        // Only deletion of a whole file still rests on an earlier identity.
        // Pass it on before closing, so a stop can repeat the same handover.
        let swaps = record
            .change
            .steps
            .iter()
            .filter_map(|step| {
                let staged = step.staged.as_ref()?;
                let old = staged.replaces.as_ref()?;
                (file::identity(step.document.file()?)? == staged.file).then_some((&step.document, old, &staged.file))
            })
            .collect::<Vec<_>>();
        if !swaps.is_empty() {
            for (other, mut earlier) in self.undoable() {
                let mut changed = false;
                for owner in &mut earlier.change.steps {
                    if let Some((_, _, new)) = swaps
                        .iter()
                        .find(|(doc, old, _)| **doc == owner.document && owner.created.as_ref() == Some(*old))
                    {
                        owner.created = Some((*new).clone());
                        changed = true;
                    }
                }
                if changed {
                    let _ = write(&self.place(&other), &earlier);
                }
            }
        }
        let off = self.history_off();
        if off || record.states.iter().flatten().any(|s| *s == State::NotDone) {
            if off || record.states.iter().flatten().all(|s| *s == State::NotDone) {
                record.forget();
            } else {
                record.drop_text(|s| *s != State::NotDone);
            }
            if write(&self.place(id), &record).is_err() {
                return;
            }
        }
        if record.back.is_empty()
            && let Some(request) = &record.change.answers
            && record.states.iter().flatten().any(|state| *state != State::NotDone)
        {
            let _ = self.answered(request, id);
        }
        let _ = disk::rename(
            &self.dir.join(format!("{OPEN}{}", id.as_str())),
            &self.dir.join(id.as_str()),
        );
        let undoable = self.undoable();
        let mut kept = std::collections::BTreeSet::new();
        for (id, mut record) in undoable.into_iter().rev() {
            // An import into Zotero has one offer even when it took many requests.
            let group = match record.change.steps.as_slice() {
                [
                    Step {
                        document: Document::Zotero { .. },
                        edits,
                        ..
                    },
                ] => edits.first().and_then(|edit| edit.at.as_deref()),
                _ => None,
            };
            let name = group.unwrap_or(id.as_str());
            if kept.contains(name) || kept.len() < MAX_UNDO {
                kept.insert(name.to_owned());
                continue;
            }
            if record.collection.as_ref().is_some_and(|made| made.pending) {
                continue;
            }
            record.forget();
            let _ = write(&self.dir.join(id.as_str()), &record);
        }
        let mut ended: Vec<_> = self.places().into_iter().filter(|(_, _, open)| !open).collect();
        if ended.len() > MAX_CHANGES {
            ended.sort_by_cached_key(|(id, ..)| self.record(id).map(|record| record.at));
            for (name, path, _) in &ended[..ended.len() - MAX_CHANGES] {
                if !self
                    .record(name)
                    .is_some_and(|record| record.collection.is_some_and(|made| made.pending))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    fn add(&self, id: &Fingerprint, line: &Line, flush: bool) -> Result<(), WriteError> {
        let added = || -> std::io::Result<()> {
            let mut bytes = b"\n".to_vec();
            serde_json::to_writer(&mut bytes, line)?;
            // The new line in front ends one that a stop cut short.
            bytes.push(b'\n');
            disk::add(&self.place(id), &bytes, flush)
        };
        added().map_err(|_| WriteProblem::NotSaved.into())
    }

    /// Make the change in files, which nobody else of Ibis writes to while the
    /// caller has `files`. `check` is the caller's last look. When one spot
    /// differs, nothing starts. When one differs later, what doesn't need it
    /// goes on, and the record says what became of each step. An error means
    /// that nothing was done.
    pub fn make(
        &self,
        files: &Locked,
        mut change: Change,
        check: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<Receipt, WriteError> {
        self.known()?;
        for (at, step) in change.steps.iter().enumerate() {
            relied(&change.steps, at, &[])?;
            if step
                .document
                .carrier()?
                .look(step)?
                .now
                .iter()
                .any(|now| *now != Now::Before)
            {
                return Err(WriteProblem::Changed.into());
            }
        }
        let renamed = change.renamed.clone();
        // A question can wait for days. Record what would be written now.
        for step in &mut change.steps {
            if step.document.file().is_some() {
                let moves: Vec<_> = step.edits.iter().map(|edit| Move { edit, back: false }).collect();
                let review = step.document.carrier()?.review(files, &moves, &[])?;
                if !review.needed.is_empty() {
                    return Err(WriteProblem::Changed.into());
                }
                step.mark = review.mark;
            }
        }
        let mut steps = change.steps.clone();
        let mut staged = Vec::new();
        if steps.len() > 1 {
            for step in &steps {
                staged.push(file::prepare(step)?);
            }
        }
        let id = self.begin(change)?;
        let planned = |step: &Step| vec![State::Planned; step.edits.len()];
        // What is known here, also where it can't be written down.
        let mut states: Vec<_> = steps.iter().map(planned).collect();
        for step in &steps {
            let free = |spot: &str| step.edits.iter().any(|edit| edit.spot == spot && edit.before.is_none());
            self.gone(&step.document, &free);
        }
        let mut problem = None;
        for at in 0..steps.len() {
            let step = &steps[at];
            let permit = match self.start(&id, at) {
                Ok(permit) => permit,
                Err(error) => {
                    problem.get_or_insert(error);
                    // Nothing was sent. It is so already when it needed one that didn't come.
                    let _turn = self.turn();
                    let _ = self.add(&id, &said(at, vec![State::NotDone; step.edits.len()]), false);
                    self.close(&id);
                    states[at].fill(State::NotDone);
                    continue;
                }
            };
            let carrier = step.document.carrier()?;
            let sent = std::cell::Cell::new(false);
            let identity = std::cell::Cell::new(None);
            let last = |staged: Option<Staged>| {
                permit.check()?;
                relied(&steps, at, &states)?;
                check()?;
                required(&steps, at, &states)?;
                if let Some(staged) = staged {
                    let _turn = self.turn()?;
                    if staged.replaces.is_none() {
                        identity.set(Some(staged.file.clone()));
                    }
                    self.add(&id, &Line::Staged { step: at, staged }, true)?;
                }
                permit.check()?;
                sent.set(true);
                Ok(())
            };
            let started = vec![State::Started; step.edits.len()];
            let mut order = step.order(&permit, &started);
            let ready = staged.get_mut(at).and_then(Option::take);
            let send = || {
                if order.moves.iter().any(|m| m.edit.before.is_some()) {
                    let skip = ready.as_ref().map(|file| file.staged_path());
                    let review = carrier.review(files, &order.moves, skip.as_slice())?;
                    if !review.needed.is_empty() {
                        return Err(WriteProblem::Changed.into());
                    }
                    order.input = review.input;
                }
                order.staged.set(ready);
                file::carry(carrier.as_ref(), &order, &renamed, &last)
            };
            // Not written down, the next look finds it.
            let _ = match send() {
                Ok(()) => {
                    states[at].fill(State::Done);
                    self.ended(&permit, State::Done)
                }
                Err(error) => {
                    if !renamed.is_empty() && error.kind() == WriteProblem::NotPutBack {
                        // Recovery still has names to put right.
                        return Err(error);
                    }
                    let nothing = !sent.get() || error.kind() == WriteProblem::Changed;
                    problem.get_or_insert(error);
                    if nothing {
                        // The same words there now are someone else's.
                        let _ = self.ended(&permit, State::NotDone);
                        states[at].fill(State::NotDone);
                        continue;
                    }
                    // The file can hold it although the disk complained.
                    states[at].fill(State::Unknown);
                    let Some(record) = self.record(&id) else { continue };
                    let step = &record.change.steps[at];
                    let Ok(seen) = carrier.look(step) else { continue };
                    let came = came(step, &started, &seen);
                    states[at].clone_from(&came);
                    self.became(&permit, |at| came[at].clone())
                }
            };
            drop(carrier);
            steps[at].created = identity.take();
        }
        let all = || states.iter().flatten();
        if let Some(problem) = problem.filter(|_| !all().any(|state| *state == State::Done)) {
            if all().all(|state| *state == State::NotDone) {
                let _ = std::fs::remove_file(self.place(&id));
            }
            return Err(problem);
        }
        let edits = steps.iter().zip(&states).flat_map(|(step, states)| {
            let edits = step.edits.iter().zip(states);
            edits.map(|(edit, state)| state.claim(&step.document, edit))
        });
        Ok(Receipt {
            claims: edits.collect(),
            change: id,
        })
    }

    /// What earlier changes put at a spot of `document` that is `free` stands
    /// there no more. Their Undo must not take what comes there next for it.
    pub fn gone(&self, document: &Document, free: &dyn Fn(&str) -> bool) {
        let Ok(_turn) = self.turn() else { return };
        for (id, mut record) in self.undoable() {
            let steps = record.change.steps.iter_mut().filter(|step| step.document == *document);
            let edits = steps.flat_map(|step| &mut step.edits);
            let mut edits = edits.filter(|edit| edit.has_way_back() && free(&edit.spot)).peekable();
            if edits.peek().is_some() {
                edits.for_each(Edit::drop_text);
                let _ = write(&self.place(&id), &record);
            }
        }
    }

    /// End what a stop left under way in files, by what stands there. Whoever
    /// has `files` knows that no program is still at it.
    pub fn settle(&self, files: &Locked) {
        for (id, path, _) in self.places().into_iter().filter(|(_, _, open)| *open) {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let record = match read(&bytes, true) {
                Read::Known(record) => record,
                Read::Newer => continue,
                Read::Damaged => {
                    files.damaged(&path);
                    continue;
                }
            };
            let Ok(_turn) = self.turn() else { return };
            let ended = record.change.steps.iter().enumerate().try_for_each(|(at, _)| {
                let states = &record.states[at];
                let step = &record.asked(at);
                if !states.iter().any(|state| state.open()) {
                    return Ok(());
                }
                if states.iter().all(|state| *state == State::Planned) {
                    return self.add(&id, &said(at, vec![State::NotDone; states.len()]), false);
                }
                let mut is = if matches!(step.document, Document::Zotero { .. } | Document::Upload { .. }) {
                    states
                        .iter()
                        .map(|state| match state {
                            State::Planned => State::NotDone,
                            State::Started | State::TakingBack => State::Unknown,
                            other => other.clone(),
                        })
                        .collect()
                } else {
                    let carrier = step.document.carrier()?;
                    carrier.settle(files)?;
                    if !record.change.renamed.is_empty() {
                        let path = step.document.file().ok_or(WriteProblem::Invalid)?;
                        if !file::recover_names(files, path, &record.change.renamed, record.warned)? {
                            if !record.warned {
                                self.add(&id, &Line::Warned, true)?;
                            }
                            return Err(WriteProblem::Changed.into());
                        }
                    }
                    came(step, states, &carrier.look(step)?)
                };
                if states.contains(&State::TakingBack)
                    && let Some(path) = step.document.file()
                {
                    let old = record.originals.get(at).and_then(Option::as_ref);
                    let same = old.is_some() && old == file::identity(path).as_ref();
                    for (was, now) in states.iter().zip(&mut is) {
                        // Undo swaps files. An edit in the original can still be put back.
                        if *was == State::TakingBack && !same && matches!(*now, State::Done | State::Left(Why::Changed))
                        {
                            *now = State::Unknown;
                        }
                    }
                    let moved = states.iter().zip(&is).filter(|(was, _)| **was == State::TakingBack);
                    let message = if moved.clone().all(|(_, state)| *state == State::TakenBack) {
                        "recovered-undo-done"
                    } else if moved.clone().all(|(_, state)| *state == State::Done) {
                        "recovered-undo-ready"
                    } else {
                        "recovered-undo-changed"
                    };
                    files.report(&[(message.into(), vec![("file".into(), step.document.place())])])?;
                }
                let unknown = step.edits.iter().zip(&is).filter(|(_, is)| **is == State::Unknown);
                let unknown: Vec<_> = unknown.map(|(edit, _)| edit.spot.as_str()).collect();
                if !unknown.is_empty() {
                    files.unknown(step.document.place(), &unknown)?;
                }
                self.add(&id, &said(at, is), false)
            });
            if (ended.is_ok() || !record.warned)
                && let Some(current) = self.record(&id)
                && output::copies(files, &current).unwrap_or(false)
                && ended.is_err()
            {
                let _ = self.add(&id, &Line::Warned, true);
            }
            if ended.is_err()
                && !record.warned
                && record.change.action == "merge"
                && let Some(list) = record
                    .change
                    .steps
                    .iter()
                    .find(|s| matches!(s.document, Document::Bib { .. }))
                && files
                    .report(&[("merge-interrupted".into(), vec![("file".into(), list.document.place())])])
                    .is_ok()
            {
                let _ = self.add(&id, &Line::Warned, true);
            }
            // A stop between the list and its drafts can leave a citation
            // pointing to the other work with the same key.
            if ended.is_ok() {
                if let Some(current) = self.record(&id)
                    && matches!(current.change.action.as_str(), "merge" | "carry")
                {
                    let (done, left): (Vec<_>, Vec<_>) =
                        current
                            .change
                            .steps
                            .iter()
                            .zip(&current.states)
                            .partition(|(_, states)| {
                                states.iter().all(|s| {
                                    if current.back.is_empty() {
                                        *s == State::Done
                                    } else {
                                        *s == State::TakenBack
                                    }
                                })
                            });
                    let names = |steps: Vec<(&Step, &Vec<State>)>| {
                        steps
                            .iter()
                            .map(|(s, _)| s.document.place())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    if !done.is_empty()
                        && !left.is_empty()
                        && files
                            .report(&[(
                                "recovered-merge".into(),
                                vec![("done".into(), names(done)), ("left".into(), names(left))],
                            )])
                            .is_err()
                    {
                        continue;
                    }
                }
                self.close(&id);
            }
        }
    }

    /// Take the change back, from its last step to its first, as far as it
    /// still stands and nothing needs it. Says what became of each spot that
    /// still stood, as far as the record knew.
    pub fn undo(&self, files: &Locked, id: &Fingerprint, cancel: &Cancellation) -> Result<Vec<Claim>, WriteError> {
        self.known()?;
        let undoable = |record: &Record| !record.under_way() && record.undoable();
        let record = self.record(id).filter(undoable).ok_or(WriteProblem::Changed)?;
        if !record.change.renamed.is_empty() {
            let [step] = record.change.steps.as_slice() else {
                return Err(WriteProblem::Invalid.into());
            };
            let path = step.document.file().ok_or(WriteProblem::Invalid)?;
            let seen = step.document.carrier()?.look(step)?;
            let names = record
                .change
                .renamed
                .iter()
                .filter(|(file, _)| {
                    step.edits
                        .iter()
                        .zip(&record.states[0])
                        .zip(&seen.now)
                        .any(|((edit, state), now)| {
                            state.stands() && *now == Now::After && (edit.spot.is_empty() || edit.spot == file.key)
                        })
                })
                .cloned()
                .collect::<Vec<_>>();
            if names.is_empty() {
                return Err(WriteError::naming(
                    WriteProblem::Changed,
                    record.change.renamed.iter().map(|(file, _)| file.to.as_str()),
                ));
            }
            crate::write::files::check_named(path, &names, cancel)?;
        }
        // Ask who still cites a carried paper only once its text is back.
        // A stop between the two leaves every cited paper in place.
        if matches!(record.change.action.as_str(), "carry" | "merge")
            && record.change.steps.len() > 1
            && matches!(record.change.steps[0].document, Document::Bib { .. })
        {
            let text = self.take_back(files, id, cancel, record, |doc| matches!(doc, Document::Text { .. }))?;
            let Some(list) = self.record(id).filter(undoable) else {
                return Ok(text);
            };
            let bib = |doc: &Document| matches!(doc, Document::Bib { .. });
            let remaining = list
                .change
                .steps
                .iter()
                .zip(&list.states)
                .filter(|(step, _)| bib(&step.document))
                .flat_map(|(step, states)| {
                    step.edits
                        .iter()
                        .zip(states)
                        .filter(|(edit, state)| state.stands() && edit.has_way_back())
                        .map(|(edit, _)| State::Left(Why::CantTell(None)).claim(&step.document, edit))
                })
                .collect::<Vec<_>>();
            let mut claims = match self.take_back(files, id, cancel, list, bib) {
                Ok(claims) => claims,
                Err(_) if !Claim::none_back(&text) => remaining,
                Err(error) => return Err(error),
            };
            claims.extend(text);
            return Ok(claims);
        }
        self.take_back(files, id, cancel, record, |_| true)
    }

    fn take_back(
        &self,
        files: &Locked,
        id: &Fingerprint,
        cancel: &Cancellation,
        mut record: Record,
        include: impl Fn(&Document) -> bool,
    ) -> Result<Vec<Claim>, WriteError> {
        let ours = |edit: &Edit, state: &State| state.stands() && edit.has_way_back();
        let was = record.states.clone();
        let steps = record.change.steps.clone();
        let mut marks = vec![None; steps.len()];
        let originals = steps
            .iter()
            .map(|step| step.document.file().and_then(file::identity))
            .collect();
        let mut inputs = vec![None; steps.len()];
        // Only an unchanged draft naming the original list alone is independent of the copy.
        let basis = match steps.as_slice() {
            [step] if record.change.action == "extract" && relied(&steps, 0, &[]).is_ok() => {
                match step.relies.as_slice() {
                    [
                        Relied {
                            document: Document::Bib { path: source },
                            ..
                        },
                        Relied {
                            document: Document::Text { path },
                            print,
                            ..
                        },
                    ] => {
                        let named =
                            crate::service::document::sibling_bibliography(&crate::chosen::Chosen::saved(path), cancel);
                        named
                            .filter(|(file, seen)| file == source && Some(seen) == print.as_ref())
                            .map(|_| path.as_path())
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        for (at, step) in steps.iter().enumerate().rev() {
            if !include(&step.document) || !step.edits.iter().zip(&was[at]).any(|(edit, state)| ours(edit, state)) {
                continue;
            }
            let carrier = step.document.carrier()?;
            let now = match carrier.look(step) {
                Ok(seen) => seen.now,
                Err(_) if steps.len() > 1 => {
                    for (edit, state) in step.edits.iter().zip(&mut record.states[at]) {
                        if ours(edit, state) {
                            *state = State::Left(Why::CantTell(Some(step.document.place())));
                        }
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            for (place, now) in now.into_iter().enumerate() {
                if !ours(&step.edits[place], &was[at][place]) {
                    continue;
                }
                let mut later = steps.iter().zip(&record.states).skip(at + 1);
                let needed = later.find_map(|(step, states)| {
                    let mut edits = step.edits.iter().zip(states);
                    let (_, state) = edits.find(|(edit, state)| {
                        (state.stands() || **state == State::Unknown) && edit.needs.contains(&(at, place))
                    })?;
                    let name = step.document.place();
                    Some(if *state == State::Unknown {
                        Why::CantTell(Some(name))
                    } else {
                        Why::Used(name)
                    })
                });
                record.states[at][place] = match (now, needed) {
                    (Now::Before, _) => State::Gone,
                    (Now::Changed, _) => State::Left(Why::Changed),
                    (Now::After, Some(why)) => State::Left(why),
                    (Now::After, None) => State::TakingBack,
                };
            }
            // One that stays can need another.
            loop {
                let states = record.states[at].iter().enumerate();
                let going = states.filter(|(_, state)| **state == State::TakingBack);
                let going: Vec<_> = going.map(|(place, _)| place).collect();
                if going.is_empty() {
                    break;
                }
                let moves: Vec<_> = going
                    .iter()
                    .map(|place| Move {
                        edit: &step.edits[*place],
                        back: true,
                    })
                    .collect();
                let needed = match carrier.review(files, &moves, basis.as_slice()) {
                    Ok(review) if review.needed.is_empty() => {
                        marks[at] = Some(review.mark);
                        inputs[at] = review.input;
                        break;
                    }
                    Ok(review) => review.needed,
                    Err(_) => (0..going.len()).map(|place| (place, Why::CantTell(None))).collect(),
                };
                for (place, why) in needed {
                    record.states[at][going[place]] = State::Left(why);
                }
            }
        }
        {
            let _turn = self.turn()?;
            self.available(&record.change)?;
            // Someone can have added a line meanwhile.
            if self.record(id).is_none_or(|record| record.states != was) {
                return Err(WriteProblem::Changed.into());
            }
            let open = self.dir.join(format!("{OPEN}{}", id.as_str()));
            disk::rename(&self.place(id), &open).map_err(|_| WriteProblem::NotSaved)?;
            let states = record.states.clone();
            record.back = marks.clone();
            self.add(
                id,
                &Line::Undo {
                    states,
                    marks,
                    originals,
                    at: now(),
                },
                true,
            )?;
        }
        for at in (0..steps.len()).rev() {
            let going = &record.states[at].clone();
            if !going.contains(&State::TakingBack) {
                continue;
            }
            let step = &record.asked(at);
            let carrier = step.document.carrier()?;
            let permit = permit(id, &record, at, true)?;
            let mut order = step.order(&permit, going);
            order.input = inputs[at].take();
            let used = std::cell::RefCell::new(None);
            let sent = std::cell::Cell::new(false);
            let output = std::cell::Cell::new(None);
            let check = |staged: Option<Staged>| {
                if let Some(input) = &order.input
                    && input.drafts_changed(
                        step.document.file().ok_or(WriteProblem::Invalid)?,
                        order.temporary.get(),
                    )
                {
                    let skip: Vec<_> = basis
                        .into_iter()
                        .chain(order.temporary.get().map(PathBuf::as_path))
                        .collect();
                    let review = carrier.review(files, &order.moves, &skip)?;
                    used.replace(Some(review.needed));
                    return Err(WriteProblem::Changed.into());
                }
                if basis.is_some() {
                    relied(&steps, at, &[])?;
                }
                if let Some(staged) = staged {
                    let _turn = self.turn()?;
                    output.set(Some(staged.clone()));
                    self.add(id, &Line::Staged { step: at, staged }, true)?;
                }
                permit.check()?;
                cancel.check().map_err(|_| WriteProblem::Cancelled)?;
                sent.set(true);
                Ok(())
            };
            let Err(error) = file::carry(carrier.as_ref(), &order, &record.change.renamed, &check) else {
                // Not written down, the next look finds it. The person is told now.
                let _ = self.ended(&permit, State::Done);
                let going = record.states[at].iter_mut().filter(|state| state.runs(true));
                going.for_each(|state| *state = State::TakenBack);
                continue;
            };
            if let Some(needed) = used.into_inner() {
                // Nothing in this staged file went in. Name only the actual users.
                let moving = record.states[at].iter_mut().filter(|state| state.runs(true));
                for (moving, state) in moving.enumerate() {
                    let why = needed.iter().find(|(i, _)| *i == moving).map(|(_, why)| why.clone());
                    *state = State::Left(why.unwrap_or(Why::CantTell(None)));
                }
                self.became(&permit, |i| record.states[at][i].clone())?;
                continue;
            }
            if !record.change.renamed.is_empty() && error.kind() == WriteProblem::NotPutBack {
                return Err(error);
            }
            if let Ok(seen) = carrier.look(step) {
                let mut step = step.clone();
                step.staged = output.take();
                let mut came = came(&step, going, &seen);
                if !sent.get() || error.kind() == WriteProblem::Changed {
                    for (place, state) in going.iter().enumerate() {
                        if state.runs(true) && seen.now[place] == Now::Before {
                            came[place] = State::Gone;
                        }
                    }
                }
                let _ = self.became(&permit, |at| came[at].clone());
                record.states[at] = came;
            } else {
                // Leave it open on disk for recovery. Report what we know now,
                // including any document already taken back.
                for state in record.states[at].iter_mut().filter(|s| s.runs(true)) {
                    *state = State::Unknown;
                }
            }
            // An earlier try can have taken some back.
            let news = |(is, was): (&State, &State)| *is == State::TakenBack && is != was;
            if record.states[at].iter().zip(&was[at]).any(news)
                || going
                    .iter()
                    .zip(&record.states[at])
                    .all(|(before, after)| !before.runs(true) || *after == State::Gone)
            {
                continue;
            }
            // Nothing was sent for the steps before it.
            for before in 0..at {
                let skipped = self::permit(id, &record, before, true)?;
                let left = State::Left(Why::CantTell(Some(step.document.place())));
                let _ = self.became(&skipped, |_| left.clone());
                let going = record.states[before].iter_mut().filter(|state| state.runs(true));
                going.for_each(|state| *state = left.clone());
            }
            if !record.states.iter().flatten().zip(was.iter().flatten()).any(news) {
                return Err(error);
            }
            break;
        }
        let _turn = self.turn();
        self.close(id);
        let documents = steps.iter().flat_map(|step| step.edits.iter().map(|_| &step.document));
        let edits = record.edits().zip(was.iter().flatten()).zip(documents);
        let edits = edits.filter(|(((edit, _), was), document)| include(document) && ours(edit, was));
        let claims = edits
            .map(|(((edit, state), _), document)| state.claim(document, edit))
            .collect();
        if let Some(mut ended) = self.record(id).filter(|record| !record.under_way()) {
            ended.drop_text(State::stands);
            let _ = write(&self.place(id), &ended);
        }
        Ok(claims)
    }

    /// Undo was refused for what someone changed since.
    pub fn refused(&self, id: &Fingerprint) {
        let _turn = self.turn();
        let _ = self.add(id, &Line::Refused, false);
    }
}

/// Read each earlier document once to check the exact spots needed now.
fn required(steps: &[Step], at: usize, states: &[Vec<State>]) -> Result<(), WriteError> {
    let mut seen = std::collections::BTreeMap::new();
    for &(on, place) in steps[at].edits.iter().flat_map(|edit| &edit.needs) {
        if states.get(on).and_then(|s| s.get(place)) != Some(&State::Done) || on >= at {
            return Err(WriteProblem::Changed.into());
        }
        let now = seen
            .entry(on)
            .or_insert_with(|| steps[on].document.carrier().ok()?.look(&steps[on]).ok());
        if now.as_ref().and_then(|s| s.now.get(place)) != Some(&Now::After) {
            return Err(WriteProblem::Changed.into());
        }
    }
    Ok(())
}

/// Refuse the step `at` when something it was planned by reads otherwise. What
/// an earlier step of the same change put there, by its `states`, is no one
/// else's.
fn relied(steps: &[Step], at: usize, states: &[Vec<State>]) -> Result<(), WriteError> {
    for Relied { document, spot, print } in &steps[at].relies {
        let done = steps[..at]
            .iter()
            .zip(states)
            .filter(|(step, _)| step.document == *document);
        let done = done.filter(|(_, states)| states.contains(&State::Done));
        let mut expected = print.clone();
        for (step, states) in done {
            if spot.is_empty() {
                // The print of a file is its mark. Others have to say it by spot.
                expected = document.file().map(|_| step.mark.clone());
            }
            let edits = step.edits.iter().zip(states);
            let mut own = edits.filter(|(edit, state)| edit.spot == *spot && **state == State::Done);
            if let Some((edit, _)) = own.next() {
                expected = edit.after.as_ref().map(|text| text.print.clone());
            }
        }
        if document.carrier()?.print(spot)? != expected {
            return Err(WriteProblem::Changed.into());
        }
    }
    Ok(())
}

fn permit(id: &Fingerprint, record: &Record, step: usize, back: bool) -> Result<Permit, WriteError> {
    let mut permit = Permit {
        change: id.clone(),
        step,
        document: record.change.steps[step].document.clone(),
        back,
        until: now() + LIMIT.as_nanos() as u64,
        proof: id.clone(),
    };
    let asked = record.asked(step);
    let order = asked.order(&permit, &record.states[step]);
    permit.proof = order.proof()?;
    Ok(permit)
}

fn said(step: usize, is: Vec<State>) -> Line {
    let at = now();
    Line::Step { step, is, at }
}

/// What the open edits of a step came to, from what stands now. They are one
/// write: where one of them can't have come, none of them did.
fn came(step: &Step, states: &[State], seen: &Seen) -> Vec<State> {
    let open = states.iter().zip(&seen.now).filter(|(state, _)| state.open());
    let now: Vec<_> = open.map(|(_, now)| *now).collect();
    let all = |is: Now| now.iter().all(|now| *now == is);
    // During recovery, matching words alone prove neither direction.
    // A whole-file removal has no staged output. Its mark is absence.
    let written = seen.marked
        && step.document.file().is_none_or(|path| {
            if step.mark == file::absent() {
                return true;
            }
            step.staged
                .as_ref()
                .is_some_and(|staged| file::identity(path).as_ref() == Some(&staged.file))
        });
    let each = states.iter().zip(&seen.now).map(|(state, now)| match (state, now) {
        (State::TakingBack, Now::After) => State::Done,
        (State::TakingBack, Now::Before) if all(Now::Before) && written => State::TakenBack,
        (State::TakingBack, Now::Before) => State::Unknown,
        (State::TakingBack, Now::Changed) => State::Left(Why::Changed),
        (State::Planned, _) | (State::Started, Now::Before) => State::NotDone,
        // The words alone can be someone else's.
        (State::Started, Now::After) if all(Now::After) && written => State::Done,
        (State::Started, _) => State::Unknown,
        (state, _) => state.clone(),
    });
    each.collect()
}

/// The whole record in one line, on the disk when this returns.
fn write(path: &Path, record: &Record) -> Result<(), WriteError> {
    let mut bytes = serde_json::to_vec(record).map_err(|_| WriteProblem::NotSaved)?;
    bytes.push(b'\n');
    disk::put(path, &bytes).map_err(|_| WriteProblem::NotSaved.into())
}

/// Every way the record reaches the disk. In a test the disk can forget all it
/// was not told to keep.
mod disk {
    use super::*;
    use std::io::Result;

    /// Whole and kept.
    pub fn put(path: &Path, bytes: &[u8]) -> Result<()> {
        AtomicFile::new(path, bytes)?.replace()?;
        #[cfg(test)]
        laws::disk::kept(path);
        Ok(())
    }

    /// At the end of the file. Kept only with `flush`.
    pub fn add(path: &Path, bytes: &[u8], flush: bool) -> Result<()> {
        #[cfg(test)]
        laws::disk::touched(path);
        let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
        file.write_all(bytes)?;
        if flush {
            file.sync_data()?;
            #[cfg(test)]
            laws::disk::kept(path);
        }
        Ok(())
    }

    /// Kept, with all that was added.
    pub fn rename(from: &Path, to: &Path) -> Result<()> {
        std::fs::OpenOptions::new().append(true).open(from)?.sync_data()?;
        #[cfg(test)]
        laws::disk::kept(from);
        std::fs::rename(from, to)?;
        sync_directory(to);
        #[cfg(test)]
        [from, to].iter().for_each(|path| laws::disk::kept(path));
        Ok(())
    }
}

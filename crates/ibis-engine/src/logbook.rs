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

pub(crate) mod app;
#[cfg(test)]
mod attack;
pub(crate) mod bib;
pub(crate) mod citations;
pub(crate) mod delivery;
pub(crate) mod file;
pub mod held;
#[cfg(test)]
pub(crate) mod laws;
mod making;
mod needed;
pub(crate) mod output;
pub(crate) mod requests;
mod store;
mod taking_back;
mod uploading;
pub(crate) use store::Link;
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
/// How long an upload may take: ten minutes a request, for a hundred files and
/// more. A stop is seen before, by the lock that `Uploading` holds.
const UPLOAD: Duration = Duration::from_secs(24 * 60 * 60);
/// Changes remembered, and those of them that keep their text for an Undo.
const MAX_CHANGES: usize = 300;
const MAX_UNDO: usize = 20;
/// How the name of a record starts while its change is under way.
const OPEN: &str = "open-";

/// Seconds that a test lets pass.
#[cfg(test)]
pub(crate) static LATER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    #[cfg(test)]
    let now = now.map(|now| now + Duration::from_secs(LATER.load(std::sync::atomic::Ordering::Relaxed)));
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
    pub undo: Undo,
}

/// Where Undo belongs, and what must go back before the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Undo {
    Here,
    Library(Fingerprint),
    Collection,
    Item {
        step: usize,
    },
    Picker {
        project: String,
        delivery: ibis_core::contract::picker::DeliveryId,
    },
    /// Put the texts back before asking who still needs each entry.
    List {
        file: PathBuf,
        paper: Option<PathBuf>,
    },
    /// An unchanged paper still using the source does not need this copy.
    Copy,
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
    /// Which file Ibis created, bibliography it last wrote, or Word mark it started from.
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
    App {
        app: crate::FieldsApp,
        id: Fingerprint,
        name: String,
    },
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
    /// The white space around an entry added to a `.bib`. It stands in for the
    /// text while Citation history is off: the file still has the words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<(String, String)>,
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
    /// Only one half of a Word field was written. True for the visible result.
    Interrupted(bool),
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
    /// Someone took it out since. It can come back with an older copy of the file.
    Gone,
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
    Split(bool),
    /// Someone else's.
    Changed,
    /// What Ibis wrote was taken out, and nothing is in its place.
    Gone,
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
        sides.all(|text| text.text.is_some() || text.around.is_some())
    }

    fn drop_text(&mut self) {
        self.at = None;
        for text in self.before.iter_mut().chain(&mut self.after) {
            text.text = None;
            text.around = None;
        }
    }
}

impl Step {
    pub(crate) fn changed(&self) -> Vec<Claim> {
        self.edits
            .iter()
            .map(|edit| State::Left(Why::Changed).claim(&self.document, edit))
            .collect()
    }

    fn limit(&self) -> Duration {
        match self.document {
            Document::App { .. } => LIMIT + Duration::from_secs((self.edits.len() as u64 * 5).min(270)),
            Document::Upload { .. } => UPLOAD,
            _ => LIMIT,
        }
    }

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
            undo: Undo::Here,
            steps,
        })
    }

    /// References in a `.bib`, with the texts and copies that go with them.
    fn of_references(&self) -> bool {
        self.steps.iter().all(|step| step.document.file().is_some())
            && self
                .steps
                .iter()
                .any(|step| matches!(step.document, Document::Bib { .. }))
    }

    /// Fields in a document that Word, Writer or Google Docs has open.
    fn of_app(&self) -> bool {
        self.steps
            .iter()
            .all(|step| matches!(step.document, Document::App { .. }))
    }

    /// With Citation history off, the words of these stay for Undo, in memory.
    fn leaves_words(&self) -> bool {
        self.of_references() || self.of_app()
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
            Self::Gone | Self::Left(Why::Gone) => (Became::Gone, None),
            Self::Left(Why::Changed) => (Became::Changed, None),
            Self::Left(Why::Used(by)) => (Became::Used, Some(by.clone())),
            Self::Left(Why::CantTell(by)) => (Became::CantTell, by.clone()),
            Self::Planned | Self::Started | Self::TakingBack | Self::Unknown | Self::Interrupted(_) => {
                (Became::Unknown, None)
            }
        };
        Claim {
            spot: if matches!(document, Document::App { .. }) {
                crate::word::spot_name(edit)
            } else {
                edit.spot.clone()
            },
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
        matches!(self, Self::Done | Self::Left(_) | Self::Interrupted(_))
    }
}

impl Document {
    /// The file it is, if it is one that Ibis writes.
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::Bib { path } | Self::Text { path } | Self::Output { path } => Some(path),
            Self::App { .. } | Self::Zotero { .. } | Self::Upload { .. } => None,
            #[cfg(test)]
            Self::Invented { .. } => None,
        }
    }

    /// Its name for a person. Not every document has a path.
    pub fn place(&self) -> String {
        match self {
            Self::Bib { path } | Self::Text { path } | Self::Output { path } => crate::write::place(path),
            Self::App { name, .. } => name.clone(),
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
            Self::Text { .. } | Self::Output { .. } | Self::App { .. } | Self::Zotero { .. } | Self::Upload { .. } => {
                false
            }
            #[cfg(test)]
            Self::Invented { .. } => false,
        }
    }

    pub fn carrier(&self) -> Result<Box<dyn Carrier + '_>, WriteError> {
        self.connected(None)
    }

    fn connected<'a>(&'a self, client: Option<&'a app::Client<'a>>) -> Result<Box<dyn Carrier + 'a>, WriteError> {
        Ok(match self {
            Self::App { .. } => {
                if let Some(client) = client {
                    return Ok(Box::new(app::Connected {
                        document: self,
                        client: Box::new(client),
                    }));
                }
                #[cfg(test)]
                if let Some(carrier) = laws::open_app(self) {
                    return Ok(carrier);
                }
                return Err(WriteProblem::NotOpen.into());
            }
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
    #[serde(default)]
    warned: bool,
    /// Citation history is off: the words stay in memory, never on the disk.
    #[serde(skip)]
    private: bool,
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
    Warned,
}

impl Record {
    fn follow(&mut self, line: Line) -> bool {
        let fits = |old: &Vec<State>, new: &Vec<State>| old.len() == new.len();
        match line {
            Line::Step { step, is, at } => {
                if self
                    .change
                    .steps
                    .get(step)
                    .is_some_and(|s| matches!(s.document, Document::App { .. }))
                {
                    self.at = self.at.max(at);
                }
                if let Some(states) = self.states.get_mut(step).filter(|states| fits(states, &is)) {
                    if let Some(doc) = self.change.steps.get_mut(step)
                        && matches!(doc.document, Document::Bib { .. })
                        && let Some(staged) = &doc.staged
                        && states.iter().zip(&is).any(|(old, new)| {
                            matches!(
                                (old, new),
                                (State::TakingBack, State::TakenBack) | (State::Started, State::Done)
                            )
                        })
                    {
                        doc.created = Some(staged.file.clone());
                    }
                    *states = is;
                } else {
                    return false;
                }
            }
            Line::Staged { step, staged } => {
                if let Some(step) = self.change.steps.get_mut(step) {
                    if staged.replaces.is_none() {
                        step.created = Some(staged.file.clone());
                    }
                    step.staged = Some(staged);
                } else {
                    return false;
                }
            }
            Line::Undo {
                states,
                marks,
                originals,
                ..
            } => {
                if self.states.len() == states.len()
                    && marks.len() == states.len()
                    && self.states.iter().zip(&states).all(|(old, new)| fits(old, new))
                {
                    self.states = states;
                    self.back = marks;
                    self.originals = originals;
                    for step in &mut self.change.steps {
                        step.staged = None;
                    }
                } else {
                    return false;
                }
            }
            Line::Warned => self.warned = true,
        }
        true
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

    /// Keep offering Undo while the record can take something back.
    /// A draft or a later edit can stand in the way for a while.
    pub fn undoable(&self) -> bool {
        self.edits().any(|(edit, state)| state.stands() && edit.has_way_back())
    }

    /// Citation history is off. What Undo needs of a reference, or of a
    /// citation in a writing app, stays in memory. Nothing else keeps its words.
    fn hush(&mut self) {
        self.private = self.change.leaves_words();
        if !self.private {
            self.quiet();
        }
    }

    /// What the disk may have of a private record. A stop can come while it is
    /// under way: the names to put back stay, and where each edit went.
    fn bare(&self) -> Self {
        let mut bare = self.clone();
        bare.quiet();
        if self.under_way() {
            bare.change.undo.clone_from(&self.change.undo);
            bare.change.renamed.clone_from(&self.change.renamed);
            for (bare, step) in bare.change.steps.iter_mut().zip(&self.change.steps) {
                if matches!(step.document, Document::Text { .. }) {
                    let edits = bare.edits.iter_mut().zip(&step.edits);
                    edits.for_each(|(bare, edit)| bare.at.clone_from(&edit.at));
                }
            }
        }
        bare
    }

    /// Read the words that the disk doesn't keep back from the `.bib`.
    fn find_words(&mut self) {
        for step in &mut self.change.steps {
            self.private |= bib::find_words(step);
        }
    }

    /// Keep no text. What was only added to a `.bib` can still be taken out:
    /// its key and fingerprint find it in the file.
    fn quiet(&mut self) {
        let added = |step: &Step| {
            matches!(step.document, Document::Bib { .. }) && step.edits.iter().all(|edit| edit.before.is_none())
        };
        if !self.change.renamed.is_empty() || !self.change.steps.iter().all(added) {
            return self.forget();
        }
        self.drop_text(offered);
        self.change.title.clear();
        if !matches!(self.change.undo, Undo::List { .. }) {
            self.change.undo = Undo::Here;
        }
        for edit in self.change.steps.iter_mut().flat_map(|step| &mut step.edits) {
            bib::leave_words(edit);
        }
    }

    fn forget(&mut self) {
        self.drop_text(|_, _| false);
        self.change.title.clear();
        self.change.undo = Undo::Here;
        self.change.renamed.clear();
    }

    /// Drop the texts, but for the edits in a state to `keep`.
    fn drop_text(&mut self, keep: impl Fn(&Step, &State) -> bool) {
        for (step, states) in self.change.steps.iter_mut().zip(&self.states) {
            for (at, state) in states.iter().enumerate() {
                if !keep(step, state) {
                    step.edits[at].drop_text();
                }
            }
        }
        if !self.undoable() && self.collection.as_ref().is_some_and(|made| !made.pending) {
            self.collection = None;
        }
    }
}

/// Words stay only while a change is under way or Undo is offered. Zotero can still confirm a request
/// whose answer was lost, and Undo comes with that.
fn offered(step: &Step, state: &State) -> bool {
    state.stands() || state.open() || *state == State::Unknown && matches!(step.document, Document::Zotero { .. })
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
    let mut lines = lines.peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice(line) {
            Ok(line) => {
                if !record.follow(line) {
                    return Read::Damaged;
                }
            }
            Err(error) if open && lines.peek().is_none() && error.is_eof() => break,
            Err(_) => return Read::Damaged,
        }
    }
    if !open && (record.under_way() || !bytes.ends_with(b"\n")) {
        return Read::Damaged;
    }
    Read::Known(Box::new(record))
}

/// The folder of the records, beside the app's `settings.json`.
#[derive(Debug, Clone)]
pub(crate) struct Logbook {
    dir: PathBuf,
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
        until: now().saturating_add(record.change.steps[step].limit().as_nanos() as u64),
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
        (State::TakingBack, Now::Changed | Now::Gone) => State::Left(Why::Changed),
        (State::Planned, _) | (State::Started, Now::Before) => State::NotDone,
        // The words alone can be someone else's.
        (State::Started, Now::After) if all(Now::After) && written => State::Done,
        (State::Started | State::TakingBack, Now::Split(result)) if !written => State::Interrupted(*result),
        (State::TakingBack, Now::Split(_)) => State::Left(Why::Changed),
        (State::Started, _) => State::Unknown,
        (state, _) => state.clone(),
    });
    each.collect()
}

/// The whole record in one line, on the disk when this returns.
fn write(path: &Path, record: &Record) -> Result<(), WriteError> {
    let (bytes, private) = on_disk(record)?;
    if private {
        held::keep(path, record);
    }
    disk::put(path, &bytes).map_err(|_| WriteProblem::NotSaved.into())
}

/// What the disk gets of `record`, and whether the rest stays in memory.
fn on_disk(record: &Record) -> Result<(Vec<u8>, bool), WriteError> {
    // A stop while a writing app has its order can leave a field half written.
    // Its words stay on the disk until the change ends, or nobody could tell.
    let halfway = record.under_way() && record.change.of_app();
    let bare = (record.private && !halfway).then(|| record.bare());
    let mut bytes = serde_json::to_vec(bare.as_ref().unwrap_or(record)).map_err(|_| WriteProblem::NotSaved)?;
    bytes.push(b'\n');
    Ok((bytes, bare.is_some()))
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

    /// Many at once, each whole and kept.
    pub fn put_all(files: &[(PathBuf, Vec<u8>)]) -> Result<()> {
        // Every one stays open until all are on the disk.
        for some in files.chunks(64) {
            let staged = some.iter().map(|(path, bytes)| AtomicFile::new(path, bytes));
            AtomicFile::replace_all(staged.collect::<Result<_>>()?)?;
            #[cfg(test)]
            some.iter().for_each(|(path, _)| laws::disk::kept(path));
        }
        Ok(())
    }

    /// At the end of the file. Kept only with `flush`.
    pub fn add(path: &Path, bytes: &[u8], flush: bool) -> Result<()> {
        #[cfg(test)]
        laws::disk::touched(path);
        let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
        let before = file.metadata()?.len();
        #[cfg(test)]
        let written = laws::disk::write(&mut file, bytes);
        #[cfg(not(test))]
        let written = file.write_all(bytes);
        if let Err(error) = written {
            // A full disk took a part. The next line must not come after it.
            let _ = std::fs::OpenOptions::new().write(true).open(path)?.set_len(before);
            return Err(error);
        }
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

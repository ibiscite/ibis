//! The one record of what Ibis did to a person's documents.
//!
//! A change is written down whole, and on the disk, before its first step may
//! start. A step is what one document does in one go. The record needs nothing
//! from what planned it: the words, the end after a stop and Undo all come from
//! the steps.
//!
//! Each change has a file of its own. Its first line is the change, and every
//! later line says what happened since. Only the first has to reach the disk in
//! time: without a later one, the document itself is asked what stands there.
use crate::Cancellation;
use crate::write::change::now;
use crate::write::{Locked, Proposals, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private, sync_directory};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) mod bib;
#[cfg(test)]
mod laws;
#[cfg(test)]
mod tests;

/// Another number means that a newer Ibis wrote the record. This one then
/// changes nothing.
const VERSION: u32 = 1;
/// How long a step may take.
const LIMIT: Duration = Duration::from_secs(30);
/// Changes remembered, and those of them that keep their text for an Undo.
const MAX_CHANGES: usize = 300;
const MAX_UNDO: usize = 20;
/// How the name of a record starts while its change is under way.
const OPEN: &str = "open-";

/// What a person agreed to, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    /// The app that proposed it. Only a person agrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    /// The print of what the person was shown.
    pub yes: Fingerprint,
    /// In their order: a later one can count on what an earlier one put.
    pub steps: Vec<Step>,
}

/// What one document does in one go: all of its edits, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Step {
    pub document: Document,
    pub edits: Vec<Edit>,
    /// What tells this very step from the same words of someone else. The
    /// document keeps it in the same write, or shows it: a `.bib` is a person's
    /// own and gets no mark, so it is the print of the whole file as written.
    pub mark: Fingerprint,
}

/// Where a step happens. Each kind has one [`Carrier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Document {
    /// A `.bib` on this computer, by its real place.
    Bib { path: PathBuf },
    #[cfg(test)]
    Invented { path: PathBuf },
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
    /// Edits this one counts on, by step and place. It isn't made without
    /// them, and Undo leaves them while it stays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Text {
    pub print: Fingerprint,
    /// Kept only while Undo is offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What became of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    Planned,
    Started,
    Done,
    NotDone,
    /// Look there: nobody can tell.
    Unknown,
    TakenBack,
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
    pub permit: Permit,
    /// To keep in the same write, where the document has a place for it.
    #[cfg_attr(not(test), expect(dead_code, reason = "a .bib has no place for it"))]
    pub mark: &'a Fingerprint,
    pub moves: Vec<Move<'a>>,
}

/// An edit to carry out, or to take back.
#[derive(Clone, Copy)]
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
    /// To take the step back.
    pub back: bool,
    pub until: u64,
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

/// What writes into one kind of document. It decides nothing: it is given
/// edits, and says what stands.
pub(crate) trait Carrier {
    /// After a stop in the middle of a write, put away what it left, before
    /// anyone looks. What someone else wrote is never deleted.
    fn settle(&self, files: &Locked) -> Result<(), WriteError>;

    /// What stands at each spot. An error when nobody can tell now.
    fn look(&self, step: &Step) -> Result<Seen, WriteError>;

    /// Of the spots `going` away, those that something else in the document
    /// uses, such as a citation by a co-author. An error when nobody can tell,
    /// and then all of them stay.
    fn used(&self, going: &[&str]) -> Result<Vec<String>, WriteError>;

    /// Carry `order` out only while every spot still says what its move starts
    /// from, or else answer [`WriteProblem::Changed`]. Comparing and writing are
    /// one act: nobody's words can get lost between them. `check` is the last
    /// look at everything else, and at the permit.
    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError>;
}

impl Edit {
    fn has_way_back(&self) -> bool {
        let mut sides = self.before.iter().chain(&self.after);
        sides.all(|text| text.text.is_some())
    }

    fn drop_text(&mut self) {
        for text in self.before.iter_mut().chain(&mut self.after) {
            text.text = None;
        }
    }
}

impl Step {
    fn order(&self, permit: &Permit) -> Order<'_> {
        Order {
            permit: permit.clone(),
            mark: &self.mark,
            moves: self.edits.iter().map(|edit| Move { edit, back: false }).collect(),
        }
    }
}

impl Document {
    pub fn carrier(&self) -> Box<dyn Carrier + '_> {
        match self {
            Self::Bib { path } => Box::new(bib::Bib(path)),
            #[cfg(test)]
            Self::Invented { path } => laws::carrier(path),
        }
    }
}

/// A change with all that happened to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    logbook: u32,
    pub at: u64,
    pub change: Change,
    /// One for each step, and when it began to be so.
    pub states: Vec<(State, u64)>,
    /// Undo of it began and has not ended.
    #[serde(default)]
    undoing: bool,
    /// How often Undo was refused for what someone changed since.
    #[serde(default)]
    pub refused: u8,
}

/// What happened since the line before.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Line {
    Step { step: usize, is: State, at: u64 },
    Undoing(bool),
    Refused,
}

impl Record {
    fn follow(&mut self, line: &Line) {
        match line {
            Line::Step { step, is, at } => {
                if let Some(state) = self.states.get_mut(*step) {
                    *state = (*is, *at);
                }
            }
            Line::Undoing(undoing) => self.undoing = *undoing,
            Line::Refused => self.refused = self.refused.saturating_add(1),
        }
    }

    fn under_way(&self) -> bool {
        let open = |(state, _): &(State, u64)| matches!(state, State::Planned | State::Started);
        self.undoing || self.states.iter().any(open)
    }

    /// Whether Undo can still take something back.
    pub fn undoable(&self) -> bool {
        let mut steps = self.change.steps.iter().zip(&self.states);
        steps.any(|(step, (state, _))| *state == State::Done && step.edits.iter().any(Edit::has_way_back))
    }

    fn drop_text(&mut self) {
        let edits = self.change.steps.iter_mut().flat_map(|step| &mut step.edits);
        edits.for_each(Edit::drop_text);
    }
}

enum Read {
    Known(Record),
    /// Of a newer Ibis.
    Newer,
    /// Something was here, and nobody knows what.
    Damaged,
}

fn read(bytes: &[u8]) -> Read {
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
    if record.states.len() != record.change.steps.len() {
        return Read::Damaged;
    }
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    for line in lines {
        match serde_json::from_slice(line) {
            Ok(line) => record.follow(&line),
            // What it said is lost, so ask the documents again.
            Err(_) => {
                let now = now();
                for (state, at) in record.states.iter_mut().filter(|(state, _)| *state != State::TakenBack) {
                    (*state, *at) = (State::Started, now);
                }
            }
        }
    }
    Read::Known(record)
}

/// The folder of the records, beside the app's `settings.json`.
#[derive(Debug, Clone)]
pub(crate) struct Logbook {
    dir: PathBuf,
}

impl Logbook {
    pub fn beside(settings: &Path) -> Self {
        Self {
            dir: settings.with_file_name("logbook"),
        }
    }

    /// The turn to write a line. Held only that long.
    fn turn(&self) -> Result<FileLock, WriteError> {
        let failed = |_| WriteError::from(WriteProblem::NotSaved);
        ibis_os::paths::private_folder(&self.dir).map_err(failed)?;
        let file = open_private(&self.dir.join(".lock")).map_err(failed)?;
        FileLock::acquire(file, Duration::from_secs(3)).map_err(failed)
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
        match read(&std::fs::read(self.place(id)).ok()?) {
            Read::Known(record) => Some(record),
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

    /// Refused while a record is there that only a newer Ibis can follow.
    fn known(&self) -> Result<(), WriteError> {
        for (_, path, _) in self.places() {
            if matches!(std::fs::read(&path).map(|bytes| read(&bytes)), Ok(Read::Newer)) {
                return Err(WriteProblem::NewerIbis.into());
            }
        }
        Ok(())
    }

    /// Write `change` down. When this returns, the disk has all of it, and its
    /// first step may start.
    pub fn begin(&self, change: Change) -> Result<Fingerprint, WriteError> {
        let _turn = self.turn()?;
        self.known()?;
        // One document, one change at a time.
        for (id, _, open) in self.places() {
            let Some(other) = self.record(&id).filter(|other| open && other.under_way()) else {
                continue;
            };
            let holds = |step: &Step| other.change.steps.iter().any(|held| held.document == step.document);
            if change.steps.iter().any(holds) {
                ibis_os::sync::log(format_args!("change {} is still under way", id.as_str()));
                return Err(WriteProblem::Unreadable.into());
            }
        }
        let now = now();
        let id = Fingerprint::of_bytes(format!("change {}", Proposals::new_id()).as_bytes());
        let record = Record {
            logbook: VERSION,
            at: now,
            states: vec![(State::Planned, now); change.steps.len()],
            change,
            undoing: false,
            refused: 0,
        };
        write(&self.dir.join(format!("{OPEN}{}", id.as_str())), &record)?;
        Ok(id)
    }

    /// Let `step` of the change `id` start, once. Refused while another one is
    /// at it, without what it needs, and after a doubt in the same document.
    pub fn start(&self, id: &Fingerprint, step: usize) -> Result<Permit, WriteError> {
        let _turn = self.turn()?;
        let record = self.record(id).ok_or(WriteProblem::Changed)?;
        let is = |state: State| move |(now, _): &(State, u64)| *now == state;
        let planned = record.states.get(step).is_some_and(is(State::Planned));
        let needs = record.change.steps.get(step).into_iter().flat_map(|step| &step.edits);
        let mut needs = needs.flat_map(|edit| &edit.needs);
        let has = |(on, _): &(usize, usize)| record.states.get(*on).is_some_and(is(State::Done));
        if !planned || record.states.iter().any(is(State::Started)) || !needs.all(has) {
            return Err(WriteProblem::Changed.into());
        }
        self.add(id, &said(step, State::Started), false)?;
        Ok(permit(id, step, false))
    }

    /// What became of a step. The steps that need it don't start without it,
    /// nor does one in the same document once this one is in doubt or came
    /// late. A late "done" proves nothing: the step stays open until its
    /// document is read again.
    pub fn ended(&self, permit: &Permit, is: State) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let id = &permit.change;
        let record = self.record(id).ok_or(WriteProblem::Changed)?;
        // A second answer, or one from before a stop, changes nothing.
        let open = |(state, _): &(State, u64)| matches!(state, State::Planned | State::Started);
        if !record.states.get(permit.step).is_some_and(open) {
            return Err(WriteProblem::Changed.into());
        }
        let late = permit.check().is_err();
        if !(late && is == State::Done) {
            self.add(id, &said(permit.step, is), false)?;
        }
        let steps = &record.change.steps;
        let doubt = is == State::Unknown || late;
        let mut out: Vec<usize> = if is == State::Done && !late {
            vec![]
        } else {
            vec![permit.step]
        };
        for (at, step) in steps.iter().enumerate().skip(permit.step + 1) {
            let needs = step
                .edits
                .iter()
                .flat_map(|edit| &edit.needs)
                .any(|(step, _)| out.contains(step));
            let same = doubt && step.document == steps[permit.step].document;
            if record.states[at].0 == State::Planned && (needs || same) {
                out.push(at);
                self.add(id, &said(at, State::NotDone), false)?;
            }
        }
        self.close(id);
        Ok(())
    }

    /// Give a change that ended its name for good, and make room.
    fn close(&self, id: &Fingerprint) {
        if self.record(id).is_none_or(|record| record.under_way()) {
            return;
        }
        let _ = std::fs::rename(
            self.dir.join(format!("{OPEN}{}", id.as_str())),
            self.dir.join(id.as_str()),
        );
        let undoable = self.undoable();
        for (id, mut record) in undoable.into_iter().rev().skip(MAX_UNDO) {
            record.drop_text();
            let _ = write(&self.dir.join(id.as_str()), &record);
        }
        let mut ended: Vec<_> = self.places().into_iter().filter(|(_, _, open)| !open).collect();
        if ended.len() > MAX_CHANGES {
            ended.sort_by_cached_key(|(id, ..)| self.record(id).map(|record| record.at));
            for (_, path, _) in &ended[..ended.len() - MAX_CHANGES] {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn add(&self, id: &Fingerprint, line: &Line, flush: bool) -> Result<(), WriteError> {
        let added = || -> std::io::Result<()> {
            let mut bytes = b"\n".to_vec();
            serde_json::to_writer(&mut bytes, line)?;
            // The new line in front ends one that a stop cut short.
            bytes.push(b'\n');
            let mut file = std::fs::OpenOptions::new().append(true).open(self.place(id))?;
            file.write_all(&bytes)?;
            if flush { file.sync_data() } else { Ok(()) }
        };
        added().map_err(|_| WriteProblem::NotSaved.into())
    }

    /// Make the change in files, which nobody else of Ibis writes to while the
    /// caller has `_files`. `check` is the caller's last look. When one spot
    /// differs, nothing starts. When one differs later, what doesn't need it
    /// goes on, and the record says what became of each step. An error means
    /// that nothing was done.
    pub fn make(
        &self,
        _files: &Locked,
        change: Change,
        check: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<Fingerprint, WriteError> {
        self.known()?;
        for step in &change.steps {
            if stands(&step.document.carrier().look(step)?) != State::NotDone {
                return Err(WriteProblem::Changed.into());
            }
        }
        let steps = change.steps.clone();
        let id = self.begin(change)?;
        for step in &steps {
            let free = |spot: &str| step.edits.iter().any(|edit| edit.spot == spot && edit.before.is_none());
            self.gone(&step.document, &free);
        }
        let mut problem = None;
        for (at, step) in steps.iter().enumerate() {
            let permit = match self.start(&id, at) {
                Ok(permit) => permit,
                Err(error) => {
                    problem.get_or_insert(error);
                    // It is already so when it needed one that didn't come.
                    let _ = self.ended(&permit(&id, at, false), State::NotDone);
                    continue;
                }
            };
            let carrier = step.document.carrier();
            let last = || permit.check().and_then(|()| check());
            let is = match carrier.carry_out(&step.order(&permit), &last) {
                Ok(()) => State::Done,
                Err(error) => {
                    problem.get_or_insert(error);
                    // The file can hold it although the disk complained.
                    let Ok(seen) = carrier.look(step) else { continue };
                    stands(&seen)
                }
            };
            // Not written down, the next look finds it.
            let _ = self.ended(&permit, is);
        }
        let states = self.record(&id).map(|record| record.states).unwrap_or_default();
        let Some(problem) = problem.filter(|_| states.iter().all(|(state, _)| *state != State::Done)) else {
            return Ok(id);
        };
        if states.iter().all(|(state, _)| *state == State::NotDone) {
            let _ = std::fs::remove_file(self.place(&id));
        }
        Err(problem)
    }

    /// What earlier changes put at a spot of `document` that is `free` stands
    /// there no more. Their Undo must not take what comes there next for it.
    pub fn gone(&self, document: &Document, free: &dyn Fn(&str) -> bool) {
        for (id, mut record) in self.undoable() {
            let steps = record.change.steps.iter_mut().filter(|step| step.document == *document);
            let edits = steps.flat_map(|step| &mut step.edits);
            let mut edits = edits.filter(|edit| edit.has_way_back() && free(&edit.spot)).peekable();
            if edits.peek().is_some() {
                edits.for_each(Edit::drop_text);
                let _turn = self.turn();
                let _ = write(&self.place(&id), &record);
            }
        }
    }

    /// End what a stop left under way in files, by what stands there. Whoever
    /// has `files` knows that no program is still at it.
    pub fn settle(&self, files: &Locked) {
        for (id, path, _) in self.places().into_iter().filter(|(_, _, open)| *open) {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let record = match read(&bytes) {
                Read::Known(record) => record,
                Read::Newer => continue,
                Read::Damaged => {
                    files.damaged(&path);
                    continue;
                }
            };
            let Ok(_turn) = self.turn() else { return };
            let ended = record.change.steps.iter().enumerate().try_for_each(|(at, step)| {
                let (state, _) = record.states[at];
                let undoing = record.undoing && state == State::Done;
                if !undoing && !matches!(state, State::Planned | State::Started) {
                    return Ok(());
                }
                let carrier = step.document.carrier();
                carrier.settle(files)?;
                let seen = carrier.look(step)?;
                let is = match undoing {
                    // It is one write: with one edit still there, it didn't come.
                    true if seen.now.contains(&Now::After) => State::Done,
                    true => State::TakenBack,
                    // The words alone can be someone else's.
                    false if stands(&seen) == State::Done && !seen.marked => State::Unknown,
                    false => stands(&seen),
                };
                if is == State::Unknown {
                    let path = match &step.document {
                        Document::Bib { path } => path,
                        #[cfg(test)]
                        Document::Invented { path } => path,
                    };
                    let spots: Vec<_> = step.edits.iter().map(|edit| edit.spot.as_str()).collect();
                    files.unknown(path, &spots)?;
                }
                self.add(&id, &said(at, is), false)
            });
            // A drive that is away can come back.
            if ended.is_ok() && (!record.undoing || self.add(&id, &Line::Undoing(false), false).is_ok()) {
                self.close(&id);
            }
        }
    }

    /// Take the change back, from its last step to its first, as far as it
    /// still stands. Returns the spots that stay: someone changed them, or what
    /// stays counts on them.
    pub fn undo(&self, _files: &Locked, id: &Fingerprint, cancel: &Cancellation) -> Result<Vec<String>, WriteError> {
        self.known()?;
        let record = self.record(id).filter(Record::undoable).ok_or(WriteProblem::Changed)?;
        let steps = &record.change.steps;
        let mut stay: Vec<(usize, usize)> = Vec::new();
        let mut back = Vec::new();
        for (at, step) in steps.iter().enumerate().rev() {
            if record.states[at].0 != State::Done {
                continue;
            }
            let carrier = step.document.carrier();
            let now = carrier.look(step)?.now;
            let mut going = Vec::new();
            for (place, (edit, now)) in step.edits.iter().zip(now).enumerate() {
                let needed = || {
                    stay.iter()
                        .any(|(by, edit)| steps[*by].edits[*edit].needs.contains(&(at, place)))
                };
                match now {
                    _ if !edit.has_way_back() => {}
                    Now::After if !needed() => going.push(place),
                    Now::After | Now::Changed => stay.push((at, place)),
                    Now::Before => {}
                }
            }
            // One that stays can use another.
            loop {
                let spots = going.iter().map(|place| step.edits[*place].spot.as_str());
                let spots: Vec<_> = spots.collect();
                let used = carrier.used(&spots);
                let used = used.unwrap_or_else(|_| spots.into_iter().map(str::to_owned).collect());
                let (used, rest) = going
                    .into_iter()
                    .partition(|place| used.contains(&step.edits[*place].spot));
                going = rest;
                if Vec::is_empty(&used) {
                    break;
                }
                stay.extend(used.into_iter().map(|place| (at, place)));
            }
            let moves = going.into_iter().map(|place| Move {
                edit: &step.edits[place],
                back: true,
            });
            back.push((at, moves.collect::<Vec<_>>()));
        }
        let none = back.iter().all(|(_, moves)| moves.is_empty());
        if none && !stay.is_empty() {
            return Err(WriteProblem::Changed.into());
        }
        {
            let _turn = self.turn()?;
            let open = self.dir.join(format!("{OPEN}{}", id.as_str()));
            std::fs::rename(self.place(id), &open).map_err(|_| WriteProblem::NotSaved)?;
            sync_directory(&open);
            self.add(id, &Line::Undoing(true), true)?;
        }
        for (at, moves) in back {
            let carrier = steps[at].document.carrier();
            let order = Order {
                permit: permit(id, at, true),
                mark: &steps[at].mark,
                moves,
            };
            let check = || {
                order
                    .permit
                    .check()
                    .and_then(|()| cancel.check().map_err(|_| WriteProblem::Cancelled.into()))
            };
            if !order.moves.is_empty()
                && let Err(error) = carrier.carry_out(&order, &check)
                && carrier
                    .look(&steps[at])
                    .map_or(true, |seen| seen.now.contains(&Now::After))
            {
                let _turn = self.turn();
                let _ = self.add(id, &Line::Undoing(false), false);
                self.close(id);
                return Err(error);
            }
            let _turn = self.turn();
            let _ = self.add(id, &said(at, State::TakenBack), false);
        }
        let _turn = self.turn();
        if let Some(mut record) = self.record(id) {
            record.undoing = false;
            record.drop_text();
            let _ = write(&self.place(id), &record);
        }
        self.close(id);
        stay.sort_unstable();
        Ok(stay
            .into_iter()
            .map(|(at, place)| steps[at].edits[place].spot.clone())
            .collect())
    }

    /// Undo was refused for what someone changed since.
    pub fn refused(&self, id: &Fingerprint) {
        let _turn = self.turn();
        let _ = self.add(id, &Line::Refused, false);
    }
}

fn permit(id: &Fingerprint, step: usize, back: bool) -> Permit {
    Permit {
        change: id.clone(),
        step,
        back,
        until: now() + LIMIT.as_nanos() as u64,
    }
}

fn said(step: usize, is: State) -> Line {
    let at = now();
    Line::Step { step, is, at }
}

/// What a step came to, from its spots.
fn stands(Seen { now, .. }: &Seen) -> State {
    if now.iter().all(|now| *now == Now::After) {
        State::Done
    } else if now.iter().all(|now| *now == Now::Before) {
        State::NotDone
    } else {
        State::Unknown
    }
}

/// The whole record in one line, on the disk when this returns.
fn write(path: &Path, record: &Record) -> Result<(), WriteError> {
    let mut bytes = serde_json::to_vec(record).map_err(|_| WriteProblem::NotSaved)?;
    bytes.push(b'\n');
    let written = AtomicFile::new(path, &bytes).and_then(AtomicFile::replace);
    written.map_err(|_| WriteProblem::NotSaved.into())
}

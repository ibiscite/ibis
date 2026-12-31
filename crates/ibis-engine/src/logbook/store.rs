//! Read the directory under the logbook turn. A broken record still
//! holds every document named on its first line.
use super::*;
use crate::write;
use std::fs;
use std::io;

#[derive(Default)]
pub(super) struct Inventory {
    pub open: Vec<(Fingerprint, Box<Record>)>,
    pub interrupted: Vec<Fingerprint>,
    pub blocked: Vec<Blocked>,
    /// When the last change was made, by the clock of then.
    pub latest: u64,
}

pub(super) struct Blocked {
    pub id: Fingerprint,
    pub path: PathBuf,
    pub documents: Vec<Document>,
}

impl Blocked {
    pub fn place(&self) -> PathBuf {
        self.documents
            .iter()
            .find_map(Document::file)
            .map_or_else(|| self.path.clone(), Path::to_owned)
    }
}

impl Inventory {
    pub fn waiting(&self) -> Vec<(Fingerprint, PathBuf)> {
        let stuck = self.open.iter().filter_map(|(id, record)| {
            let steps = &record.change.steps;
            let list = steps
                .iter()
                .find(|step| matches!(step.document, Document::Bib { .. }))?;
            (record.under_way() && record.warned && steps.len() > 1)
                .then_some((id.clone(), list.document.file()?.into()))
        });
        stuck
            .chain(self.blocked.iter().map(|held| {
                let path = held.place();
                (held.id.clone(), path)
            }))
            .collect()
    }

    pub fn check(&self, steps: &[Step]) -> Result<(), WriteError> {
        for held in &self.blocked {
            if held.documents.is_empty() || held.documents.iter().any(|doc| overlaps(doc, steps)) {
                return Err(WriteError::naming(
                    WriteProblem::Busy,
                    std::iter::once(write::place(&held.place()).as_str()),
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn overlaps(document: &Document, steps: &[Step]) -> bool {
    steps.iter().any(|step| {
        matches!((document, &step.document), (Document::App {app, id, ..}, Document::App {app: other, id: theirs, ..}) if app == other && id == theirs)
            || *document == step.document || document.file().is_some_and(|path| step.document.file() == Some(path))
    })
}

/// The device's answer about a loose PDF. No file name or PDF.
#[derive(Serialize, Deserialize)]
pub(crate) struct Link {
    pub attachment: String,
    pub revision: String,
    pub item: String,
}

const LINKS: &str = "reader-links";
/// The end of the name of a record that nobody can read and the person let go.
const LET_GO: &str = "acknowledged";
const LINK_LIMIT: u64 = 8 * 1024 * 1024;

impl Logbook {
    pub(crate) fn links(&self) -> io::Result<Vec<Link>> {
        self.read_data(LINKS, LINK_LIMIT)
    }

    pub(crate) fn link(&self, change: impl FnOnce(&mut Vec<Link>) -> bool) -> io::Result<()> {
        let _turn = self.turn().map_err(|_| io::ErrorKind::WouldBlock)?;
        self.known().map_err(|_| io::ErrorKind::InvalidData)?;
        let mut links = self.links()?;
        if change(&mut links) {
            self.put_data(LINKS, &links, LINK_LIMIT)?;
        }
        Ok(())
    }

    pub(super) fn read_data<T: serde::de::DeserializeOwned + Default>(&self, name: &str, limit: u64) -> io::Result<T> {
        use std::io::Read;
        let path = self.dir.join(name);
        match path.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
            Err(error) => return Err(error),
            Ok(meta) if !meta.is_file() || meta.len() > limit => return Err(io::ErrorKind::InvalidData.into()),
            Ok(_) => {}
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !bytes.ends_with(b"\n") {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub(super) fn put_data(&self, name: &str, data: &impl Serialize, limit: u64) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(data)?;
        bytes.push(b'\n');
        if bytes.len() as u64 > limit {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        disk::put(&self.dir.join(name), &bytes)
    }

    pub(super) fn place(&self, id: &Fingerprint) -> PathBuf {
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
            Read::Known(mut record) => {
                held::give(&self.place(id), &mut record);
                Some(*record)
            }
            Read::Newer | Read::Damaged => None,
        }
    }

    /// Whether the next command can still undo this change: from the disk, or
    /// because Ibis is open. An answer names an Undo only then.
    pub fn undo_lasts(&self, id: &Fingerprint) -> bool {
        let path = self.place(id);
        matches!(std::fs::read(&path).map(|bytes| read(&bytes, false)), Ok(Read::Known(record)) if record.undoable())
            || held::lasts(&path) && self.record(id).is_some_and(|record| record.undoable())
    }

    pub(super) fn places(&self) -> Vec<(Fingerprint, PathBuf, bool)> {
        let mut places = self.entries().unwrap_or_default();
        places.retain(|(_, path, _)| path.extension().is_none());
        places
    }

    /// Records nobody can read and the person let go, and those that a stop left
    /// half saved. They can hold words of references.
    pub(super) fn drop_let_go(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.dir)?.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|end| end == LET_GO) || super::requests::cut_short(&path) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn entries(&self) -> io::Result<Vec<(Fingerprint, PathBuf, bool)>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(error),
        };
        let mut places = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // Reporting a damaged record moves it aside. Only a person's
            // decision to leave the files as they stand releases the hold.
            let invalid = name.strip_suffix(".invalid");
            let name = invalid.unwrap_or(name);
            let open = name.strip_prefix(OPEN);
            let Ok(id) = serde_json::from_value(open.unwrap_or(name).into()) else {
                continue;
            };
            places.push((id, entry.path(), open.is_some()));
        }
        Ok(places)
    }

    pub(super) fn scan(&self) -> Result<Inventory, WriteError> {
        let mut inventory = Inventory::default();
        for (id, path, open) in self.entries().map_err(|_| WriteProblem::Busy)? {
            let bytes = if path.symlink_metadata().is_ok_and(|metadata| metadata.is_file()) {
                fs::read(&path).ok()
            } else {
                None
            };
            if let Some(bytes) = &bytes {
                match read(bytes, open) {
                    Read::Newer => return Err(WriteProblem::NewerIbis.into()),
                    Read::Known(record) if path.extension().is_none() => {
                        inventory.latest = inventory.latest.max(record.at);
                        if open {
                            inventory.open.push((id, record));
                        } else if record.edits().any(|(_, state)| matches!(state, State::Interrupted(_))) {
                            inventory.interrupted.push(id);
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let documents = bytes
                .as_deref()
                .and_then(|data| data.split(|b| *b == b'\n').next())
                .and_then(|head| serde_json::from_slice::<Record>(head).ok())
                .into_iter()
                .flat_map(|record| record.change.steps.into_iter().map(|step| step.document))
                .collect();
            inventory.blocked.push(Blocked { id, path, documents });
        }
        Ok(inventory)
    }

    pub(crate) fn waiting_files(&self) -> Vec<(Fingerprint, PathBuf)> {
        let Ok(inventory) = self.scan() else { return Vec::new() };
        inventory.waiting()
    }

    pub(crate) fn let_go(&self, path: &Path, named: Option<&Fingerprint>) -> Result<Vec<PathBuf>, WriteError> {
        let _turn = self.turn()?;
        let mut left = Vec::new();
        let inventory = self.scan()?;
        let waiting = inventory.waiting();
        for held in &inventory.blocked {
            if held.place() == path && named.is_none_or(|id| id == &held.id) {
                let keep = held.path.with_extension(LET_GO);
                ibis_os::atomic_file::rename_free(&held.path, &keep).map_err(|_| WriteProblem::NotSaved)?;
                if self.history_off() {
                    let _ = fs::remove_file(keep);
                }
                left.push(path.to_owned());
            }
        }
        for (id, list) in waiting {
            if inventory.blocked.iter().any(|held| held.id == id) {
                continue;
            }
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
    pub(super) fn turn(&self) -> Result<FileLock, WriteError> {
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
        if self.is_lost() && files.report(crate::catalogue::Notice::Lost).is_ok() && self.turn().is_ok() {
            let _ = std::fs::remove_file(self.lost());
        }
        if let Ok(inventory) = self.scan() {
            for held in inventory.blocked {
                if held.path.extension().is_none() {
                    files.damaged(&held.path);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<Record> {
        self.places().iter().filter_map(|(id, ..)| self.record(id)).collect()
    }

    /// The changes that Undo can take back, the oldest first.
    pub fn undoable(&self) -> Vec<(Fingerprint, Record)> {
        self.closed(Record::undoable)
    }

    /// The finished changes that are `wanted`, the oldest first.
    fn closed(&self, wanted: impl Fn(&Record) -> bool) -> Vec<(Fingerprint, Record)> {
        let records = self.places().into_iter().filter(|(_, _, open)| !open);
        let records = records.filter_map(|(id, ..)| Some((self.record(&id)?, id)));
        let mut records: Vec<_> = records
            .filter(|(record, _)| wanted(record))
            .map(|(record, id)| (id, record))
            .collect();
        records.sort_by_key(|(_, record)| record.at);
        records
    }

    /// The other files of the change, and manuscripts corrected on their own.
    pub(super) fn documents_with(&self, document: &Document) -> Vec<PathBuf> {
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
        self.scan()?.check(&[])
    }

    /// Whether nothing else is at these documents, and when the last change was.
    pub(super) fn available(&self, change: &Change) -> Result<u64, WriteError> {
        let inventory = self.scan()?;
        inventory.check(&change.steps)?;
        for (id, other) in inventory.open {
            if other
                .change
                .steps
                .iter()
                .any(|held| store::overlaps(&held.document, &change.steps))
            {
                if other.warned && matches!(other.change.undo, Undo::List { .. }) {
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
        Ok(inventory.latest)
    }

    pub(super) fn history_off(&self) -> bool {
        crate::recents::disabled(&self.dir.with_file_name("settings.json"))
    }

    /// Give a change that ended its name for good, and make room.
    pub(super) fn close(&self, id: &Fingerprint) {
        let Some(mut record) = self.record(id).filter(|r| !r.under_way()) else {
            return;
        };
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
            // Another process can still have the words of one that has none here.
            for (other, mut earlier) in self.closed(|record| record.edits().any(|(_, state)| state.stands())) {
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
        let large = record.change.steps.iter().any(|step| {
            matches!(step.document, Document::App { .. })
                && step
                    .edits
                    .iter()
                    .map(|edit| {
                        let text = |side: &Option<Text>| {
                            side.as_ref().and_then(|held| held.text.as_ref()).map_or(0, String::len)
                        };
                        text(&edit.before) + text(&edit.after) + edit.at.as_ref().map_or(0, String::len)
                    })
                    .sum::<usize>()
                    > 8 * 1024 * 1024
        });
        let off = self.history_off();
        let spent = |(step, states): (&Step, &Vec<State>)| states.iter().any(|state| !offered(step, state));
        if off || large || record.private || record.change.steps.iter().zip(&record.states).any(spent) {
            if large || record.states.iter().flatten().all(|s| *s == State::NotDone) {
                record.forget();
            } else {
                record.drop_text(offered);
                if off {
                    record.hush();
                }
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
        let mut kept = std::collections::BTreeSet::new();
        for (id, mut record) in self
            .closed(|record| record.edits().any(|(edit, _)| edit.has_way_back()))
            .into_iter()
            .rev()
        {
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
            if record.undoable() {
                record.forget();
            } else {
                record.drop_text(|_, _| false);
            }
            let _ = write(&self.dir.join(id.as_str()), &record);
        }
        self.let_requests_go();
        let mut ended: Vec<_> = self.places().into_iter().filter(|(_, _, open)| !open).collect();
        if ended.len() > MAX_CHANGES {
            ended.sort_by_cached_key(|(id, ..)| self.record(id).map(|record| record.at));
            for (name, path, _) in &ended[..ended.len() - MAX_CHANGES] {
                if self
                    .record(name)
                    .is_some_and(|record| !record.collection.is_some_and(|made| made.pending))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub(super) fn add(&self, id: &Fingerprint, line: &Line, flush: bool) -> Result<(), WriteError> {
        let added = || -> std::io::Result<()> {
            let mut bytes = b"\n".to_vec();
            serde_json::to_writer(&mut bytes, line)?;
            // The new line in front ends one that a stop cut short.
            bytes.push(b'\n');
            disk::add(&self.place(id), &bytes, flush)
        };
        added().map_err(|_| WriteProblem::NotSaved.into())
    }
}

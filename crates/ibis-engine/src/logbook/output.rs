//! Whole files that stay after Undo, such as a PDF beside a library or
//! a project's reservation of a key. Only the prints go into the logbook.
use super::{Carrier, Change, Document, Edit, Move, Now, Order, Relied, Seen, Step, Text, file};
use crate::write::{self, Locked, Proposals, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::write::Claim;
use ibis_os::atomic_file::{AtomicFile, StagedDir, StoredFile};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub(super) struct Output<'a>(pub &'a Path);

pub(crate) fn input(path: &Path, before: Option<&[u8]>) -> Relied {
    Relied {
        document: Document::Output { path: path.into() },
        spot: String::new(),
        print: before.map(Fingerprint::of_bytes),
    }
}

enum Contents {
    Bytes(Vec<u8>),
    File(StoredFile),
    Folder(StagedDir),
}

/// A prepared copy can be published once. A restart can only look at it.
#[derive(Clone)]
pub(crate) struct Ready(Arc<Mutex<Option<Contents>>>);
impl PartialEq for Ready {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Ready {}
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ready")
    }
}

pub(crate) fn step(path: &Path, before: Option<&[u8]>, bytes: &[u8], private: bool) -> Step {
    build(
        path,
        before.map(Fingerprint::of_bytes),
        Fingerprint::of_bytes(bytes),
        Contents::Bytes(bytes.into()),
        private.then(|| "private".into()),
    )
}

pub(crate) fn stored(path: &Path, before: Option<Fingerprint>, stored: StoredFile) -> Result<Step, WriteError> {
    let reader = stored.reader(path).map_err(|_| WriteProblem::Changed)?;
    let mark = Fingerprint::of_reader(reader, &|| false).map_err(|_| WriteProblem::Unreadable)?;
    Ok(build(path, before, mark, Contents::File(stored), None))
}

pub(crate) fn folder(path: &Path, staged: StagedDir, names: Vec<&str>) -> Result<Step, WriteError> {
    let names = serde_json::to_string(&names).map_err(|_| WriteProblem::Invalid)?;
    let mark = contents(staged.path(), &names)?;
    Ok(build(path, None, mark, Contents::Folder(staged), Some(names)))
}

// A pack holds the named files and at most one folder of PDFs. Never
// follow a link or open other files that someone added after publication.
fn contents(path: &Path, names: &str) -> Result<Fingerprint, WriteError> {
    use std::path::Component;
    let names: Vec<String> = serde_json::from_str(names).map_err(|_| WriteProblem::Invalid)?;
    let mut all = Vec::new();
    for name in names {
        if Path::new(&name)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(WriteProblem::Invalid.into());
        }
        let file = path.join(&name);
        if file.canonicalize().ok().as_deref() != Some(&file) {
            return Err(WriteProblem::Changed.into());
        }
        all.push((name, file::fingerprint(&file).ok_or(WriteProblem::Unreadable)?));
    }
    Ok(Fingerprint::of_bytes(
        &serde_json::to_vec(&all).map_err(|_| WriteProblem::Invalid)?,
    ))
}

fn build(path: &Path, before: Option<Fingerprint>, mark: Fingerprint, data: Contents, at: Option<String>) -> Step {
    let edit = Edit {
        spot: write::place(path),
        before: before.map(|print| Text {
            print,
            text: None,
            bytes: None,
        }),
        after: Some(Text {
            print: mark.clone(),
            text: None,
            bytes: Some(Ready(Arc::new(Mutex::new(Some(data))))),
        }),
        at,
        needs: Vec::new(),
    };
    Step {
        created: None,
        document: Document::Output { path: path.into() },
        edits: vec![edit],
        mark,
        relies: Vec::new(),
    }
}

/// Each output counts on all the inputs and everything written before it.
pub(crate) fn save(
    files: &Locked,
    action: &str,
    mut steps: Vec<Step>,
    inputs: &[Relied],
    check: &dyn Fn() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    if steps.is_empty() {
        return Ok(());
    }
    for (at, step) in steps.iter_mut().enumerate() {
        step.document.carrier()?.settle(files)?;
        step.relies.extend_from_slice(inputs);
        if at > 0 {
            step.edits[0].needs.push((at - 1, 0));
        }
    }
    let title = crate::catalogue::say(crate::catalogue::language(), "home-local-save", &[]);
    let plan = Change::by_person(action, title, steps)?;
    let made = files.logbook().make(files, plan, check)?;
    if !Claim::all_done(&made.claims) {
        return Err(WriteProblem::NotWritten.into());
    }
    Ok(())
}

impl Carrier for Output<'_> {
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        if self
            .0
            .parent()
            .is_some_and(|parent| !parent.exists() && parent.parent().is_some_and(Path::is_dir))
        {
            return Ok(());
        }
        file::settle_beside(files, self.0)
    }

    fn print(&self, _: &str) -> Result<Option<Fingerprint>, WriteError> {
        let parent = self.0.parent().ok_or(WriteProblem::Invalid)?;
        if parent.exists() && parent.canonicalize().ok().as_deref() != Some(parent) {
            return Err(WriteProblem::Changed.into());
        }
        match self.0.symlink_metadata() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Ok(meta) if meta.is_file() => (),
            _ => return Err(WriteProblem::Changed.into()),
        }
        Ok(Some(file::fingerprint(self.0).ok_or(WriteProblem::Unreadable)?))
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        let [edit] = step.edits.as_slice() else {
            return Err(WriteProblem::Invalid.into());
        };
        let held = if let Some(names) = edit.at.as_deref().filter(|s| s.starts_with('['))
            && self.0.is_dir()
        {
            Some(contents(self.0, names)?)
        } else {
            self.print("")?
        };
        let marked = held.as_ref() == Some(&step.mark);
        let now = if marked {
            Now::After
        } else if held.as_ref() == edit.before.as_ref().map(|old| &old.print) {
            Now::Before
        } else {
            Now::Changed
        };
        Ok(Seen { now: vec![now], marked })
    }

    fn review(&self, _: &Proposals, moves: &[Move<'_>], _: Option<&Path>) -> Result<super::Review, WriteError> {
        let [one] = moves else {
            return Err(WriteProblem::Invalid.into());
        };
        Ok(super::Review {
            input: None,
            mark: one.edit.after.as_ref().ok_or(WriteProblem::Invalid)?.print.clone(),
            needed: vec![],
        })
    }

    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Fingerprint>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let moves = order.moves(&Document::Output { path: self.0.into() })?;
        let [one] = moves else {
            return Err(WriteProblem::Invalid.into());
        };
        let edit = one.edit;
        let ready = edit
            .after
            .as_ref()
            .and_then(|text| text.bytes.as_ref())
            .ok_or(WriteProblem::Invalid)?;
        let before = edit.before.as_ref().map(|text| &text.print);
        let stands = || {
            if self.print("")?.as_ref() != before {
                return Err(WriteProblem::Changed.into());
            }
            Ok::<_, WriteError>(())
        };
        if one.back || edit.after.as_ref().map(|a| &a.print) != Some(order.mark) {
            return Err(WriteProblem::Invalid.into());
        }
        stands()?;
        let failed = |error: std::io::Error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => WriteProblem::Changed,
            _ => WriteProblem::NotWritten,
        };
        let data = ready
            .0
            .lock()
            .map_err(|_| WriteProblem::NotWritten)?
            .take()
            .ok_or(WriteProblem::Invalid)?;
        let bytes = match data {
            Contents::File(staged) => {
                let reader = staged.reader(self.0).map_err(failed)?;
                if Fingerprint::of_reader(reader, &|| false).map_err(failed)? != *order.mark {
                    return Err(WriteProblem::Changed.into());
                }
                check(None)?;
                stands()?;
                return match before {
                    Some(old) => file::replace(self.0, staged, old, order.mark),
                    None => Ok(staged.create().map_err(failed)?),
                };
            }
            Contents::Folder(staged) => {
                let names = edit.at.as_deref().ok_or(WriteProblem::Invalid)?;
                if contents(staged.path(), names)? != *order.mark {
                    return Err(WriteProblem::Changed.into());
                }
                check(None)?;
                return Ok(staged.create().map_err(failed)?);
            }
            Contents::Bytes(bytes) => bytes,
        };
        let bytes = bytes.as_slice();
        if let Some(old) = before {
            let staged = file::staged(self.0, bytes, old, order.mark)?;
            check(None)?;
            stands()?;
            file::replace(self.0, staged, old, order.mark)
        } else if edit.at.is_some() {
            check(None)?;
            if edit.at.as_deref() == Some("pdf") {
                let parent = self.0.parent().ok_or(WriteProblem::Invalid)?;
                if !parent.exists() {
                    let base = parent.parent().ok_or(WriteProblem::Invalid)?;
                    if base.canonicalize().ok().as_deref() != Some(base) {
                        return Err(WriteProblem::Changed.into());
                    }
                    std::fs::create_dir(parent).map_err(failed)?;
                }
                stands()?;
            }
            Ok(AtomicFile::create_backup(self.0, bytes).map_err(failed)?)
        } else {
            let staged = AtomicFile::export(self.0, bytes)
                .and_then(AtomicFile::stored)
                .map_err(failed)?;
            check(None)?;
            Ok(staged.create().map_err(failed)?)
        }
    }
}

/// A copy belongs to the person once published, even if a stop or another
/// save kept the entry from joining it.
pub(super) fn copies(files: &Locked, record: &super::Record) -> Result<bool, WriteError> {
    use super::State;
    let Some(list) = record.change.steps.last() else {
        return Ok(false);
    };
    let Document::Bib { path } = &list.document else {
        return Ok(false);
    };
    if !record.back.is_empty() {
        return Ok(false);
    }
    let base = path.parent().ok_or(WriteProblem::Invalid)?;
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for input in &list.relies {
        let Document::Output { path } = &input.document else {
            continue;
        };
        let Ok(name) = path.strip_prefix(base) else { continue };
        let expected = input.print.as_ref().or_else(|| {
            record
                .change
                .steps
                .iter()
                .find(|step| step.document == input.document)
                .map(|step| &step.mark)
        });
        let names = if expected.is_some() && Output(path).print("").ok().flatten().as_ref() == expected {
            &mut present
        } else {
            &mut missing
        };
        names.push(name.to_string_lossy().into_owned());
    }
    if present.is_empty() && missing.is_empty() {
        return Ok(false);
    }
    let states = record.states.last().ok_or(WriteProblem::Invalid)?;
    let message = if states.iter().all(|state| *state == State::Done) {
        "attachments-written"
    } else if states.iter().all(|state| *state == State::NotDone) {
        if present.is_empty() {
            return Ok(false);
        }
        "attachments-unwritten"
    } else {
        "attachments-interrupted"
    };
    let mut lines = vec![(message.into(), vec![("file".into(), write::place(path))])];
    for (id, mut names) in [("attachments-present", present), ("attachments-missing", missing)] {
        if !names.is_empty() {
            names.sort();
            lines.push((id.into(), vec![("files".into(), names.join(", "))]));
        }
    }
    files.report(&lines)?;
    Ok(true)
}

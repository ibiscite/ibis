//! The one record of a change to a person's files. Everything is decided and
//! ready on the disk first, then the record says what will change, and only
//! then the first file does. Saving, recovery after a stop and Undo all follow
//! that record, so they can't disagree: all of the change stands, or none.
use super::folder::FileIdentity;
use super::files::{self, Left, RenamedFile, Traits};
use super::{Proposals, Target, WriteError, WriteProblem, bib, saved};
use crate::Cancellation;
use ibis_core::contract::{Fingerprint, Language};
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use ibis_os::atomic_file::{AtomicFile, StoredFile, sync_directory};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// How a record's file name starts, beside the proposals, while its files are
/// being written or put back.
pub(super) const OPEN: &str = "changing-";
/// And once all are written, for its Undo.
const DONE: &str = "changed-";
/// Changes that keep their record: more than the journal keeps additions.
const MAX_CHANGES: usize = 300;

/// One file's text, `before` missing where the change creates the file.
pub(super) struct Edit {
    pub target: Target,
    pub before: Option<String>,
    pub after: String,
}

/// A PDF for a place beside the list. Without a file it is there already.
pub(super) type NewPdf = (String, Fingerprint, Option<NamedTempFile>);

/// A change, all decided and nothing written.
#[derive(Default)]
pub(super) struct Plan {
    /// In the order they are written, a list before the texts that need its keys.
    pub edits: Vec<Edit>,
    /// Files the list, the first edit, attaches.
    pub renamed: Vec<(RenamedFile, Traits)>,
    pub pdfs: Vec<NewPdf>,
    /// Keys the list gets.
    pub keys: Vec<String>,
    /// The one entry it gets, which Undo takes out also after other edits.
    pub entry: Option<Entry>,
}

/// One entry put at the end of a list.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    key: String,
    /// What was put there, with the space around the entry, and from where on.
    added: String,
    from: usize,
}

impl Entry {
    pub(super) fn new(key: &str, before: &str, after: &str) -> Self {
        Self {
            key: key.into(),
            added: after[before.len()..].into(),
            from: before.len(),
        }
    }

    /// `list` without the entry, while that is as it was put there. One whose
    /// entry is gone already is as Undo leaves it.
    fn taken_out(&self, list: &str) -> Result<String, WriteError> {
        let file = BibFile::for_adding(list).map_err(bib::problem)?;
        let place = match file.entry(&self.key) {
            // Its key still stands here, in an entry that changed since.
            Err(EditProblem::NotFound) if file.key_taken(&self.key) => return Err(WriteProblem::Changed.into()),
            Err(EditProblem::NotFound) => return Ok(list.into()),
            entry => entry.map_err(bib::problem)?.place(),
        };
        let bounds = self.from..self.from + self.added.len();
        // The same text can stand at the old place inside another entry.
        let same = place.start >= bounds.start
            && place.end <= bounds.end
            && list.get(bounds.clone()) == Some(self.added.as_str());
        if !same {
            return Err(WriteProblem::Changed.into());
        }
        // Keep the text written after the entry off the line before it.
        let joins = bounds.start > 0
            && !list[..bounds.start].ends_with('\n')
            && list[bounds.end..].starts_with(|ch| ch != '\n' && ch != '\r');
        let line = match (joins, self.added.starts_with("\r\n")) {
            (false, _) => "",
            (true, true) => "\r\n",
            (true, false) => "\n",
        };
        let mut without = list.to_owned();
        without.replace_range(bounds, line);
        Ok(without)
    }
}

impl Plan {
    pub(super) fn edit(target: &Target, before: &str, after: &str) -> Self {
        Self {
            edits: vec![Edit {
                target: target.clone(),
                before: Some(before.into()),
                after: after.into(),
            }],
            ..Self::default()
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    /// The library it belongs to, also when that stays as it is.
    list: PathBuf,
    texts: Vec<Text>,
    renamed: Vec<(RenamedFile, Traits)>,
    /// New PDFs, from the list's folder. Undo leaves them.
    pdfs: BTreeMap<String, Fingerprint>,
    entry: Option<Entry>,
    /// Earlier additions of a key this one puts in the list. Their Undo would
    /// take out what this one added, so they are over once this one stands.
    replaces: Vec<String>,
    /// Undo of it began.
    undoing: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    /// Where the file really is, whatever a link leads to later.
    path: PathBuf,
    /// Where its earlier text is kept, and which it is. None for a file the
    /// change created.
    before: Option<(PathBuf, Fingerprint)>,
    after: Fingerprint,
    /// The file as it stood when it was last about to change, or once created.
    /// Every save makes another one, so an equal text in another is not it.
    file: Option<Fingerprint>,
}

/// How far a change got.
enum Got {
    /// This many texts are written, and the others are as before.
    Written(usize),
    /// Someone changed or removed these since.
    Changed(Vec<PathBuf>),
}

/// How an open change ended.
enum End {
    Stands,
    /// This many texts were put back.
    PutBack(usize),
    /// Someone changed these texts since, so all stay as they are.
    Changed(Vec<PathBuf>),
    /// These files don't have the names the list gives them.
    Misnamed(Vec<String>),
}

fn identity(path: &Path) -> Option<Fingerprint> {
    FileIdentity::of(path, false).map(|file| file.named())
}

fn print(text: &str) -> Fingerprint {
    Fingerprint::of_bytes(text.as_bytes())
}

impl Text {
    fn target(&self) -> Target {
        Target {
            library: ibis_sources::library_id(&self.path),
            path: self.path.clone(),
            resolved: self.path.clone(),
        }
    }

    /// Its earlier text. None for a file the change created.
    fn earlier(&self) -> Result<Option<String>, WriteError> {
        let Some((backup, before)) = &self.before else {
            return Ok(None);
        };
        let text = bib::read(backup).map_err(|_| WriteProblem::Changed)?;
        if print(&text) != *before {
            return Err(WriteProblem::Changed.into());
        }
        Ok(Some(text))
    }

    /// Put `before` in place of what the change left, or remove the file.
    fn put_back(&self, before: Option<&str>) -> Result<(), WriteError> {
        let Some(before) = before else {
            return self.remove();
        };
        let staged = AtomicFile::new(&self.path, before.as_bytes())
            .and_then(AtomicFile::stored)
            .map_err(|_| WriteProblem::NotWritten)?;
        bib::check_same(&self.target(), &self.after, &Cancellation::default())?;
        Ok(staged.replace().map_err(|_| WriteProblem::NotWritten)?)
    }

    /// Remove the file the change created, only while it is that very file.
    fn remove(&self) -> Result<(), WriteError> {
        #[cfg(windows)]
        {
            let file = ibis_os::checked_file::windows_file(&self.path, true).map_err(|_| WriteProblem::NotWritten)?;
            let same = FileIdentity::opened(&file).map(|file| file.named()) == self.file
                && self.file.is_some()
                && bib::read_file(&file).is_ok_and(|text| print(&text) == self.after);
            if !same {
                return Err(WriteProblem::Changed.into());
            }
            ibis_os::checked_file::remove_opened(file).map_err(|_| WriteProblem::NotWritten)?;
        }
        #[cfg(not(windows))]
        {
            bib::check_same(&self.target(), &self.after, &Cancellation::default())?;
            if self.file.is_none() || identity(&self.path) != self.file {
                return Err(WriteProblem::Changed.into());
            }
            std::fs::remove_file(&self.path).map_err(|_| WriteProblem::NotWritten)?;
        }
        sync_directory(&self.path);
        Ok(())
    }
}

impl Change {
    /// Texts are written in order, so behind one that is as before none is.
    fn got(&self) -> Result<Got, WriteError> {
        let (mut written, mut changed) = (0, Vec::new());
        for text in &self.texts {
            let now = match bib::read(&text.path) {
                Ok(now) => print(&now),
                Err(_) if gone(&text.path) && text.before.is_none() => break,
                // One alone waits: a sync service can take it away for a moment.
                Err(_) if gone(&text.path) && self.texts.len() > 1 => {
                    changed.push(text.path.clone());
                    continue;
                }
                Err(error) => return Err(error),
            };
            if text.before.as_ref().is_some_and(|(_, before)| *before == now) {
                break;
            } else if now == text.after {
                written += 1;
            } else {
                changed.push(text.path.clone());
            }
        }
        Ok(if changed.is_empty() {
            Got::Written(written)
        } else {
            Got::Changed(changed)
        })
    }

    /// Put the first `written` texts back.
    fn put_back(&self, written: usize) -> Result<(), WriteError> {
        let texts = self.texts[..written].iter().rev();
        texts.map(|text| text.put_back(text.earlier()?.as_deref())).collect()
    }

    /// Whether a text was saved by someone since the change was about to write it.
    fn replaced(&self) -> bool {
        let another = |text: &Text| text.file.is_some() && identity(&text.path) != text.file;
        self.texts.iter().any(another)
    }

    /// End what a stop, a failed write or a failed Undo left open: whole or put
    /// back, unless someone changed a text since. Files get the names the list
    /// has for them. An error leaves it open for the next look.
    fn settle(&self, store: &Proposals, id: &str) -> Result<End, WriteError> {
        let all = self.texts.len();
        let end = match self.got()? {
            Got::Written(written) if written == all => End::Stands,
            Got::Written(written) => {
                self.put_back(written)?;
                End::PutBack(written)
            }
            Got::Changed(paths) => End::Changed(paths),
        };
        let left = files::follow(&self.list, &self.renamed);
        if left.iter().any(|left| !left.taken) {
            return Ok(End::Misnamed(names(&left)));
        }
        // An Undo that never began can be tried again; one whose text came back
        // in another file is over. So is a change that nobody can tell from none.
        let kept = match &end {
            End::Stands => !self.undoing || !self.replaced(),
            End::Changed(_) => all == 1 && self.undoing != self.replaced(),
            End::PutBack(_) | End::Misnamed(_) => false,
        };
        if kept && left.is_empty() {
            self.keep(store, id)?;
        } else {
            self.forget(store, id, matches!(end, End::PutBack(_)));
        }
        if left.is_empty() { Ok(end) } else { Ok(End::Misnamed(names(&left))) }
    }

    /// Whole: from now on its Undo is offered.
    fn keep(&self, store: &Proposals, id: &str) -> Result<(), WriteError> {
        // The record from before the Undo still says all of it.
        if !self.undoing {
            let mut done = self.clone();
            for text in done.texts.iter_mut().filter(|text| text.before.is_none()) {
                text.file = identity(&text.path);
            }
            store.put_note(DONE, id, &done)?;
            for other in &self.replaces {
                store.drop_note(DONE, other);
            }
            store.keep_newest(DONE, MAX_CHANGES);
            for (backup, _) in self.texts.iter().filter_map(|text| text.before.as_ref()) {
                super::store::prune_backups(backup);
            }
        }
        store.drop_note(OPEN, id);
        Ok(())
    }

    fn forget(&self, store: &Proposals, id: &str, backups: bool) {
        store.drop_note(DONE, id);
        store.drop_note(OPEN, id);
        for (backup, _) in self.texts.iter().filter_map(|text| text.before.as_ref()) {
            if backups {
                let _ = std::fs::remove_file(backup);
            }
        }
    }

    fn halfway(&self, changed: &[PathBuf]) -> WriteError {
        let places: Vec<_> = if changed.is_empty() {
            self.texts.iter().map(|text| super::place(&text.path)).collect()
        } else {
            changed.iter().map(|path| super::place(path)).collect()
        };
        WriteError::naming(WriteProblem::MergeHalfway, places.iter().map(String::as_str))
    }

    /// Say what became of a change that a stop cut short, before a desktop listens.
    fn report(&self, store: &Proposals, end: &End) {
        let file = super::place(&self.list);
        let say = |id: &str, more: &[(&str, &str)]| {
            let mut args = vec![("file", file.as_str())];
            args.extend(more);
            let _ = store.report(id, &args);
        };
        match end {
            End::Misnamed(names) => return say("rename-interrupted", &[("files", &names.join(", "))]),
            End::Changed(paths) if self.texts.len() > 1 => {
                let changed: Vec<_> = paths.iter().map(|path| super::place(path)).collect();
                return say("merge-changed", &[("changed", &changed.join(", "))]);
            }
            End::PutBack(_) if self.undoing => say("recovered-undo-done", &[]),
            End::PutBack(1..) if self.texts.len() > 1 => say("recovered-merge", &[]),
            _ if self.undoing && self.replaced() => say("recovered-undo-changed", &[]),
            _ if self.undoing => say("recovered-undo-ready", &[]),
            _ => {}
        }
        if !self.renamed.is_empty() {
            say("recovered-rename", &[]);
        }
        if self.pdfs.is_empty() || self.undoing {
            return;
        }
        let id = match end {
            End::Stands => "attachments-written",
            End::PutBack(_) => "attachments-unwritten",
            _ => "attachments-interrupted",
        };
        say(id, &[]);
        // Even a matching copy may belong to another entry now.
        let base = self.list.parent().unwrap_or(Path::new(""));
        let (present, missing): (Vec<_>, Vec<_>) =
            (self.pdfs.iter()).partition(|(name, pdf)| saved::holds(base, name, pdf));
        for (id, files) in [("attachments-present", present), ("attachments-missing", missing)] {
            if !files.is_empty() {
                let names: Vec<_> = files.into_iter().map(|(name, _)| super::visible(name)).collect();
                say(id, &[("files", &names.join(", "))]);
            }
        }
    }
}

fn names(left: &[Left]) -> Vec<String> {
    let names = left.iter().flat_map(|file| [Some(file.name), file.conflict]);
    names.flatten().map(super::visible).collect()
}

/// A folder that is there without the file: it was moved or deleted. Without
/// the folder, its drive can come back.
fn gone(path: &Path) -> bool {
    let path = path.to_owned();
    ibis_sources::inspect_io(move || matches!(path.try_exists(), Ok(false)) && path.parent().is_some_and(Path::is_dir))
        .unwrap_or(false)
}

/// What Undo asks for.
fn token(id: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("change {id}").as_bytes())
}

/// End a change that a crash cut short. The caller holds the writer lock.
pub(super) fn settle(store: &Proposals, id: &str) {
    let Some(change) = store.read_note::<Change>(OPEN, id) else {
        return;
    };
    // A drive can come back, or a program let go of a file.
    if let Ok(end) = change.settle(store, id)
        && store.notes(OPEN).iter().all(|open| open != id)
    {
        change.report(store, &end);
    }
}

/// What still waits for a drive or a program, by its list. Said once.
pub(super) fn waiting(store: &Proposals, language: Language) -> Vec<String> {
    let new = store.notes(OPEN).into_iter().filter_map(|id| {
        let change = store.read_note::<Change>(OPEN, &id)?;
        let left = names(&files::follow(&change.list, &change.renamed));
        let message = if !left.is_empty() {
            "rename-interrupted"
        } else if change.texts.len() > 1 {
            "merge-interrupted"
        } else if !change.pdfs.is_empty() {
            "attachments-interrupted"
        } else {
            return None;
        };
        store.first_warning(OPEN, &id).then(|| {
            let said = [("file", super::place(&change.list)), ("files", left.join(", "))];
            let said = said.each_ref().map(|(name, value)| (*name, value.as_str()));
            crate::catalogue::say(language, message, &said)
        })
    });
    new.collect()
}

/// Nothing is saved over a text that is still to be put back with others.
fn check_settled(store: &Proposals, target: &Target) -> Result<(), WriteError> {
    for id in store.notes(OPEN) {
        if let Some(change) = store.read_note::<Change>(OPEN, &id)
            && change.texts.len() > 1
            && change.texts.iter().any(|text| text.path == target.resolved)
        {
            return Err(change.halfway(&[]));
        }
    }
    Ok(())
}

/// Make the change `plan` says, all or nothing, and return what its Undo asks
/// for. `noted` gets that before the first file changes; `check` is the last
/// look before it. The caller holds the writer lock.
pub(super) fn write(
    store: &Proposals,
    plan: Plan,
    noted: impl FnOnce(&Fingerprint) -> Result<(), WriteError>,
    check: impl FnOnce() -> Result<(), WriteError>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let Plan {
        edits,
        renamed,
        pdfs,
        keys,
        entry,
    } = plan;
    let mut change = Change {
        list: edits.first().ok_or(WriteProblem::Invalid)?.target.resolved.clone(),
        texts: Vec::new(),
        renamed,
        pdfs: (pdfs.iter()).map(|(to, pdf, _)| (to.clone(), pdf.clone())).collect(),
        entry,
        replaces: Vec::new(),
        undoing: false,
    };
    change.replaces = earlier_additions(store, &change.list, &keys);
    let id = store.new_id();
    let token = token(&id);
    let ready = || -> Result<Vec<Ready>, WriteError> {
        let ready = stage(store, edits, &mut change, cancel)?;
        store.put_note(OPEN, &id, &change)?;
        noted(&token)?;
        check()?;
        for (target, before, _) in &ready {
            if let Some(before) = before {
                bib::check_write(target, before, cancel)?;
            }
        }
        Ok(ready)
    };
    let ready = match ready() {
        Ok(ready) => ready,
        Err(error) => {
            change.forget(store, &id, true);
            return Err(error);
        }
    };
    let (moved, named) = files::rename(&change.list, &change.renamed, false);
    let mut placed = Vec::new();
    let written = named
        .and_then(|()| change.place(pdfs, &mut placed))
        .and_then(|()| ready.into_iter().try_for_each(|one| publish(one, cancel)));
    let Err(error) = written else {
        // Where this can't be noted now, the next look finds it whole.
        let _ = change.keep(store, &id);
        return Ok(token);
    };
    // Files not moved yet have the names they had.
    change.renamed.truncate(moved);
    match change.settle(store, &id) {
        Ok(End::Stands) => return Ok(token),
        Ok(End::PutBack(_)) => Err(error),
        Ok(End::Misnamed(names)) => Err(WriteError::naming(
            WriteProblem::NotPutBack,
            names.iter().map(|name| files::split(name).1),
        )),
        Ok(End::Changed(paths)) => {
            change.forget(store, &id, false);
            Err(if change.texts.len() > 1 { change.halfway(&paths) } else { error })
        }
        Err(_) if change.texts.len() > 1 => Err(change.halfway(&[])),
        Err(_) => Err(error),
    }
    // They stay: another save may name them by now.
    .map_err(|error| if placed.is_empty() { error } else { error.staying(&placed) })
}

fn earlier_additions(store: &Proposals, list: &Path, keys: &[String]) -> Vec<String> {
    if keys.is_empty() {
        return Vec::new();
    }
    let mut done = store.notes(DONE);
    done.retain(|id| {
        let change = store.read_note::<Change>(DONE, id);
        change.is_some_and(|change| change.list == list && change.entry.is_some_and(|entry| keys.contains(&entry.key)))
    });
    done
}

/// A text on the disk, to take its place with one rename.
type Ready = (Target, Option<String>, StoredFile);

/// Everything `edits` write, on the disk already, with what they replace kept
/// first. Shows too that every folder can be written to.
fn stage(
    store: &Proposals,
    edits: Vec<Edit>,
    change: &mut Change,
    cancel: &Cancellation,
) -> Result<Vec<Ready>, WriteError> {
    let mut seen = BTreeSet::new();
    let mut ready = Vec::new();
    for Edit { target, before, after } in edits {
        if !seen.insert(target.resolved.clone()) {
            return Err(WriteProblem::Invalid.into());
        }
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        check_settled(store, &target)?;
        super::cancelled(cancel)?;
        if before.as_ref() == Some(&after) {
            continue;
        }
        let staged = AtomicFile::new(&target.path, after.as_bytes())
            .and_then(AtomicFile::stored)
            .map_err(|_| WriteProblem::NotWritten)?;
        let kept = before
            .as_ref()
            .map(|before| Ok::<_, WriteError>((store.back_up(&target, before)?, print(before))));
        change.texts.push(Text {
            path: target.resolved.clone(),
            before: kept.transpose()?,
            after: print(&after),
            file: identity(&target.resolved),
        });
        ready.push((target, before, staged));
    }
    Ok(ready)
}

fn publish((target, before, staged): Ready, cancel: &Cancellation) -> Result<(), WriteError> {
    let Some(before) = before else {
        super::cancelled(cancel)?;
        return staged.create().map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => WriteProblem::Changed.into(),
            _ => WriteProblem::NotWritten.into(),
        });
    };
    bib::check_write(&target, &before, cancel)?;
    Ok(staged.replace().map_err(|_| WriteProblem::NotWritten)?)
}

impl Change {
    /// Put the new PDFs beside the list, never over a file, and look once more
    /// at all it will name.
    fn place(&self, pdfs: Vec<NewPdf>, placed: &mut Vec<String>) -> Result<(), WriteError> {
        if pdfs.is_empty() {
            return Ok(());
        }
        let base = files::folder(&self.list).ok_or(WriteProblem::Changed)?;
        for (to, _, pdf) in pdfs {
            if let Some(pdf) = pdf {
                saved::place(&base, &to, pdf)?;
                placed.push(to);
            }
        }
        let other = self.pdfs.iter().filter(|(to, pdf)| !saved::holds(&base, to, pdf));
        let mut other = other.map(|(to, _)| to.as_str()).peekable();
        if other.peek().is_some() {
            return Err(WriteError::naming(WriteProblem::FilesReplaced, other));
        }
        Ok(())
    }
}

/// The change `named` that wrote the file at `path`, if its Undo is still kept.
fn done(store: &Proposals, path: &Path, named: &Fingerprint) -> Result<(String, Change), WriteError> {
    let id = store.notes(DONE).into_iter().find(|id| token(id) == *named);
    let id = id.ok_or(WriteProblem::Changed)?;
    let change: Change = store.read_note(DONE, &id).ok_or(WriteProblem::Changed)?;
    let path = std::fs::canonicalize(path).map_err(|_| WriteProblem::Unreadable)?;
    if path != change.list && change.texts.iter().all(|text| text.path != path) {
        return Err(WriteProblem::Changed.into());
    }
    Ok((id, change))
}

/// The changes that still have their record, and whether all of each is written:
/// one that waits for a drive isn't settled yet.
pub(super) fn known(store: &Proposals) -> BTreeMap<Fingerprint, bool> {
    let kinds = [(DONE, true), (OPEN, false)].into_iter();
    kinds.flat_map(|(kind, whole)| store.notes(kind).into_iter().map(move |id| (token(&id), whole))).collect()
}

impl Change {
    /// The record of its Undo, and what each text holds then, none for a file
    /// it created. Refused unless every text is as the change left it: only an
    /// added entry can be taken out of a list that got other edits.
    fn reversed(&self) -> Result<(Self, Vec<Option<String>>), WriteError> {
        let mut undo = Self {
            undoing: true,
            ..self.clone()
        };
        let mut earlier = Vec::new();
        for text in &mut undo.texts {
            let now = bib::read(&text.path)?;
            let file = identity(&text.path);
            let back = match (&self.entry, &text.before) {
                (None, None) if file.is_none() || file != text.file => return Err(WriteProblem::Changed.into()),
                (None, _) if print(&now) != text.after => return Err(WriteProblem::Changed.into()),
                (None, _) => text.earlier()?,
                (Some(entry), _) => Some(entry.taken_out(&now)?),
            };
            text.file = file;
            text.after = print(&now);
            if let (Some((_, before)), Some(back)) = (&mut text.before, &back) {
                *before = print(back);
            }
            earlier.push(back);
        }
        Ok((undo, earlier))
    }
}

/// The one Undo: put back what the change `named` replaced, or remove the file
/// it created. Returns the PDFs it attached, which stay, from the list's folder.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Vec<String>, WriteError> {
    let _lock = store.lock()?;
    undo_locked(store, path, named, cancel)
}

/// [`undo`], for a caller that holds the writer lock.
pub(super) fn undo_locked(
    store: &Proposals,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Vec<String>, WriteError> {
    let (id, change) = done(store, path, named)?;
    let (change, earlier) = change.reversed()?;
    files::check_named(&change.list, &change.renamed, cancel)?;
    super::cancelled(cancel)?;
    let left = match earlier.first() {
        Some(Some(before)) if change.renamed.is_empty() => {
            saved::left(&change.list, before, &bib::read(&change.texts[0].path)?)
        }
        _ => Vec::new(),
    };
    store.put_note(OPEN, &id, &change)?;
    let (_, named_back) = files::rename(&change.list, &change.renamed, true);
    let undone = named_back.and_then(|()| {
        let texts = change.texts.iter().zip(&earlier).rev();
        // An entry someone took out already leaves nothing to write.
        let mut texts = texts.filter(|(text, before)| before.as_deref().map(print).as_ref() != Some(&text.after));
        texts.try_for_each(|(text, before)| text.put_back(before.as_deref()))
    });
    let Err(error) = undone else {
        change.forget(store, &id, true);
        return Ok(left);
    };
    match change.settle(store, &id) {
        Ok(End::PutBack(_)) => Ok(left),
        Ok(End::Stands) => Err(error),
        Ok(End::Misnamed(names)) => Err(WriteError::naming(
            WriteProblem::NotPutBack,
            names.iter().map(|name| files::split(name).1),
        )),
        Ok(End::Changed(paths)) if change.texts.len() > 1 => Err(change.halfway(&paths)),
        Err(_) if change.texts.len() > 1 => Err(change.halfway(&[])),
        _ => Err(error),
    }
}

/// Whether [`undo`] would still take that change back.
pub(crate) fn can_undo(store: &Proposals, path: &Path, named: &Fingerprint) -> bool {
    store.lock().is_ok_and(|_lock| still_undoes(store, path, named))
}

/// [`can_undo`], for a caller that holds the writer lock.
pub(super) fn still_undoes(store: &Proposals, path: &Path, named: &Fingerprint) -> bool {
    done(store, path, named)
        .and_then(|(_, change)| change.reversed())
        .is_ok()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::chosen::Chosen;

    /// Leave `plan` as a stop does just before the first file changes.
    pub(in crate::write) fn stopped(store: &Proposals, plan: Plan) {
        let stop = std::panic::AssertUnwindSafe(|| {
            let check = || panic!("Ibis stops here");
            write(store, plan, |_| Ok(()), check, &Cancellation::default())
        });
        assert!(std::panic::catch_unwind(stop).is_err());
        assert_eq!(store.notes(OPEN).len(), 1);
    }

    /// An Undo as a stop leaves it, its own list and texts apart.
    pub(in crate::write) struct Begun {
        id: String,
        done: Change,
        undo: Change,
    }

    impl Begun {
        pub(in crate::write) fn leave(&self, store: &Proposals) {
            let _lock = store.lock().unwrap();
            store.put_note(DONE, &self.id, &self.done).unwrap();
            store.put_note(OPEN, &self.id, &self.undo).unwrap();
        }
    }

    /// Leave the Undo of `named` as a stop does just before the first file changes.
    pub(in crate::write) fn stopped_undo(store: &Proposals, path: &Path, named: &Fingerprint) -> Begun {
        let (id, done) = done(store, path, named).unwrap();
        let undo = done.reversed().unwrap().0;
        let begun = Begun { id, done, undo };
        begun.leave(store);
        begun
    }

    /// A change that only renames files, of which some moved.
    pub(in crate::write) fn open<const N: usize>(
        store: &Proposals,
        list: &Path,
        renamed: &[(RenamedFile, Traits)],
        pdfs: [(String, Fingerprint); N],
    ) {
        let change = Change {
            list: list.into(),
            texts: Vec::new(),
            renamed: renamed.to_vec(),
            pdfs: pdfs.into(),
            entry: None,
            replaces: Vec::new(),
            undoing: false,
        };
        store.put_note(OPEN, &store.new_id(), &change).unwrap();
    }


    const LIST: &str = "@book{fen,title={Clouds}}\n";
    const MERGED: &str = "@book{fen,title={Clouds}}\n@book{fena,title={Mist}}\n";
    const TEXTS: [&str; 2] = ["first.md", "second.md"];

    /// A merge into a list and two texts, stopped after some of its files.
    struct Stopped {
        dir: tempfile::TempDir,
        store: Proposals,
    }

    impl Stopped {
        fn after(written: usize) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Proposals::beside(&dir.path().join("settings.json"));
            let this = Self { dir, store };
            this.write("ours.bib", LIST);
            for text in TEXTS {
                this.write(text, "[@fen]");
            }
            let lock = this.store.lock().unwrap();
            stopped(&this.store, this.plan(&TEXTS));
            for (name, text) in [("ours.bib", MERGED), (TEXTS[0], "[@fena]"), (TEXTS[1], "[@fena]")].iter().take(written) {
                this.write(name, text);
            }
            drop(lock);
            this
        }

        fn path(&self, name: &str) -> PathBuf {
            ibis_sources::plain_path(&self.dir.path().canonicalize().unwrap().join(name))
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.path(name), text).unwrap();
        }

        fn read(&self) -> [String; 3] {
            ["ours.bib", TEXTS[0], TEXTS[1]].map(|name| std::fs::read_to_string(self.path(name)).unwrap_or_default())
        }

        fn plan(&self, texts: &[&str]) -> Plan {
            let edit = |(name, after): (&str, &str)| Edit {
                target: bib::target(Chosen::saved(&self.path(name))).unwrap(),
                before: std::fs::read_to_string(self.path(name)).ok(),
                after: after.into(),
            };
            let texts = texts.iter().map(|name| (*name, "[@fena]"));
            Plan {
                edits: std::iter::once(("ours.bib", MERGED)).chain(texts).map(edit).collect(),
                ..Plan::default()
            }
        }

        fn merge(&self, texts: &[&str]) -> Result<Fingerprint, WriteError> {
            let plan = self.plan(texts);
            let _lock = self.store.lock().unwrap();
            write(&self.store, plan, |_| Ok(()), || Ok(()), &Cancellation::default())
        }

        fn undo(&self, token: &Fingerprint) -> Result<Vec<String>, WriteError> {
            undo(&self.store, &self.path("ours.bib"), token, &Cancellation::default())
        }

        fn said(&self) -> Option<String> {
            self.store.interrupted(Language::English)
        }
    }

    #[test]
    fn a_stopped_merge_is_put_back_before_anyone_writes_again() {
        for written in 0..=3 {
            let merge = Stopped::after(written);
            merge.store.settle();
            let whole = written == 3;
            let (list, text) = if whole { (MERGED, "[@fena]") } else { (LIST, "[@fen]") };
            assert_eq!(merge.read(), [list, text, text], "{written}");
            assert_eq!(merge.said().is_some(), (1..3).contains(&written));
            assert!(merge.said().is_none());
            assert_eq!(merge.store.notes(DONE).len(), usize::from(whole));
        }
        // Also when another merge is the first to come.
        let merge = Stopped::after(2);
        assert!(merge.merge(&[]).is_err(), "it was planned on half a merge");
        assert_eq!(merge.read(), [LIST, "[@fen]", "[@fen]"]);
        merge.merge(&TEXTS).unwrap();
        assert_eq!(merge.read(), [MERGED, "[@fena]", "[@fena]"]);
    }

    #[test]
    fn recovery_never_takes_back_a_later_merge() {
        // Nothing was written, whatever became of a text since.
        let merge = Stopped::after(0);
        std::fs::remove_file(merge.path(TEXTS[0])).unwrap();
        merge.merge(&[]).unwrap();
        merge.write(TEXTS[0], "[@fen]");
        merge.store.settle();
        assert_eq!(merge.read(), [MERGED, "[@fen]", "[@fen]"]);
        assert!(merge.said().is_none());

        // The list was, and a text was moved away: all stay, and it is said.
        let merge = Stopped::after(1);
        std::fs::remove_file(merge.path(TEXTS[0])).unwrap();
        merge.write("later.md", "[@fen]");
        merge.merge(&["later.md"]).unwrap();
        merge.write(TEXTS[0], "[@fen]");
        merge.store.settle();
        assert_eq!(merge.read(), [MERGED, "[@fen]", "[@fen]"]);
        assert_eq!(std::fs::read_to_string(merge.path("later.md")).unwrap(), "[@fena]");
        assert!(merge.said().unwrap().contains(TEXTS[0]));
    }

    #[test]
    fn recovery_leaves_files_changed_since_and_names_them() {
        for (written, changed) in [(1, "ours.bib"), (2, "ours.bib"), (2, TEXTS[0]), (2, TEXTS[1])] {
            let merge = Stopped::after(written);
            merge.write(changed, "Edited since");
            let before = merge.read();
            merge.store.settle();
            assert_eq!(merge.read(), before);
            assert!(merge.said().unwrap().contains(changed), "{written} {changed}");
            assert!(merge.said().is_none());
            assert!(merge.store.notes(OPEN).is_empty());
        }
    }

    #[test]
    fn while_a_drive_is_away_nothing_is_saved_over_the_other_files() {
        let merge = Stopped::after(2);
        let folder = merge.path("drive");
        std::fs::create_dir(&folder).unwrap();
        // As if the first text had been on that drive.
        let id = merge.store.notes(OPEN).remove(0);
        let mut change: Change = merge.store.read_note(OPEN, &id).unwrap();
        change.texts[1].path = folder.join(TEXTS[0]);
        merge.store.put_note(OPEN, &id, &change).unwrap();
        std::fs::rename(merge.path(TEXTS[0]), folder.join(TEXTS[0])).unwrap();
        let away = merge.path("away");
        std::fs::rename(&folder, &away).unwrap();

        merge.write("later.md", "[@fen]");
        for texts in [&[][..], &["later.md"]] {
            assert_eq!(merge.merge(texts).unwrap_err().kind(), WriteProblem::MergeHalfway);
        }
        assert!(merge.said().unwrap().contains("ours.bib"));
        assert!(merge.said().is_none());
        std::fs::rename(&away, &folder).unwrap();
        merge.store.settle();
        assert_eq!(merge.read(), [LIST, "", "[@fen]"]);
        assert_eq!(std::fs::read_to_string(folder.join(TEXTS[0])).unwrap(), "[@fen]");
        assert!(merge.said().is_some());
    }

    #[test]
    fn a_stopped_undo_is_finished_and_one_that_no_longer_fits_changes_nothing() {
        for back in 0..=3 {
            let merge = Stopped::after(0);
            let token = merge.merge(&TEXTS).unwrap();
            let undo = || merge.undo(&token);
            for name in ["ours.bib", TEXTS[1]] {
                let text = std::fs::read_to_string(merge.path(name)).unwrap();
                merge.write(name, "Edited since");
                let before = merge.read();
                assert_eq!(undo().unwrap_err().kind(), WriteProblem::Changed);
                assert_eq!(merge.read(), before);
                merge.write(name, &text);
            }
            // Undo stops after it has put `back` files back, the last first.
            stopped_undo(&merge.store, &merge.path("ours.bib"), &token);
            for name in [TEXTS[1], TEXTS[0], "ours.bib"].iter().take(back) {
                merge.write(name, if *name == "ours.bib" { LIST } else { "[@fen]" });
            }
            merge.store.settle();
            if back == 0 {
                assert_eq!(merge.read(), [MERGED, "[@fena]", "[@fena]"]);
                undo().unwrap();
            }
            assert_eq!(merge.read(), [LIST, "[@fen]", "[@fen]"], "{back}");
            assert!(undo().is_err());
        }
    }

    #[test]
    fn only_the_newest_merges_keep_their_undo() {
        let merge = Stopped::after(0);
        let mut tokens = Vec::new();
        for _ in 0..super::super::store::MAX_BACKUPS + 1 {
            merge.write("ours.bib", LIST);
            merge.write(TEXTS[0], "[@fen]");
            tokens.push(merge.merge(&TEXTS[..1]).unwrap());
        }
        assert!(merge.undo(&tokens[0]).is_err());
        merge.undo(&tokens[tokens.len() - 1]).unwrap();
        assert_eq!(merge.read()[0], LIST);
    }
}

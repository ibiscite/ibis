//! The one record of a change to a person's files. Everything is decided and
//! ready on the disk first, then the record says what will change, and only
//! then the first file does. Saving, recovery after a stop and Undo all follow
//! that record, so they can't disagree: all of the change stands, or none.
use super::files::{self, Left, RenamedFile, Traits};
use super::folder::FileIdentity;
use super::store::Locked;
use super::{Proposals, Target, WriteError, WriteProblem, bib, saved};
use crate::Cancellation;
use crate::logbook::{self, Document};
use ibis_core::contract::write::{Became, Claim};
use ibis_core::contract::{Fingerprint, ItemRef, Language, LibraryId};
use ibis_os::atomic_file::{AtomicFile, OLD, Replaced, StoredFile, settle_aside, sync_directory};
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// How a record's file name starts, beside the proposals, while its files are
/// being written or put back.
pub(super) const OPEN: &str = "changing-";
/// And once all are written, for its Undo.
const DONE: &str = "changed-";
/// Another number means another Ibis wrote the record.
const VERSION: u32 = 1;
/// Changes that keep their record: more than the journal keeps additions.
const MAX_CHANGES: usize = 300;

/// What the person did, for the words of its Undo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Step {
    #[default]
    Change,
    Add,
    /// Several at once.
    Import,
    /// The PDF, by the name it had, now with the reference.
    Attach {
        item: ItemRef,
        pdf: String,
    },
    Merge,
    /// A citation in a document that has `key` now.
    Repair {
        key: String,
    },
    /// Copied lines in a document, and the references they brought to the list.
    Carry {
        document: PathBuf,
    },
    /// References added to Zotero, which has their changes, by journal ID.
    Zotero {
        library: LibraryId,
        ids: Vec<String>,
    },
}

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
    /// The one entry it gets, which Undo takes out also after other edits.
    pub entry: Option<Entry>,
    /// Documents the person named for it, whether or not it writes to them.
    pub read: Vec<PathBuf>,
    pub step: Step,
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
    version: u32,
    /// The library it belongs to, also when that stays as it is.
    list: PathBuf,
    texts: Vec<Text>,
    /// Files it leaves as they are but counts on, such as a list that has the
    /// keys already.
    relies: Vec<(PathBuf, Fingerprint)>,
    /// Documents the person named for it. Undo doesn't mind what they say now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    read: Vec<PathBuf>,
    renamed: Vec<(RenamedFile, Traits)>,
    /// New PDFs, from the list's folder. Undo leaves them.
    pdfs: BTreeMap<String, Fingerprint>,
    entry: Option<Entry>,
    /// Earlier additions of a key this one puts in the list. Their Undo would
    /// take out what this one added, so they are over once this one stands.
    replaces: Vec<String>,
    /// Undo of it began.
    undoing: bool,
    step: Step,
    /// When, in nanoseconds, to offer the newest first.
    made: u64,
    /// How often Undo was refused for what someone changed since.
    refused: u8,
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

/// What of the record needs no knowledge of the rest: which files it holds.
#[derive(Deserialize)]
struct Head {
    version: u32,
    list: PathBuf,
    texts: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    path: PathBuf,
}

/// How a text stands, each looked at by itself: the disk can lose one rename
/// and keep a later one, and a sync service can bring any file back.
enum Now {
    Before,
    After,
    /// Someone changed it since.
    Changed,
    /// Or moved or deleted it.
    Gone,
    /// Nobody can tell now.
    Away(WriteError),
}

/// How an open change ended.
enum End {
    Stands,
    /// This many texts were put back.
    PutBack(usize),
    /// Someone changed these texts since, so all stay as they are.
    Changed(Vec<PathBuf>),
    /// These files don't have the names the list gives them. Some `wait` for a
    /// drive or a program, and the change with them.
    Misnamed {
        names: Vec<String>,
        wait: bool,
    },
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
        let next = print(before);
        let staged = staged(&self.path, before.as_bytes(), &self.after, &next)?;
        bib::check_same(&self.target(), &self.after, &Cancellation::default())?;
        replace(&self.path, staged, &self.after, &next)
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
    fn now(&self, text: &Text) -> Now {
        match bib::read(&text.path) {
            Ok(now) => {
                let now = print(&now);
                if text.before.as_ref().is_some_and(|(_, before)| *before == now) {
                    Now::Before
                } else if now == text.after {
                    Now::After
                } else {
                    Now::Changed
                }
            }
            Err(_) if gone(&text.path) && text.before.is_none() => Now::Before,
            // One alone waits: a sync service can take it away for a moment.
            Err(_) if gone(&text.path) && self.texts.len() > 1 => Now::Gone,
            Err(error) => Now::Away(error),
        }
    }

    /// Whether a text was saved by someone since the change was about to write it.
    fn replaced(&self) -> bool {
        let another = |text: &Text| text.file.is_some() && identity(&text.path) != text.file;
        self.texts.iter().any(another)
    }

    /// End what a stop, a failed write or a failed Undo left open: whole or put
    /// back, unless someone changed a text since. Files get the names the list
    /// has for them. After an error it waits for the next look.
    fn settle(&self) -> Result<End, WriteError> {
        let (mut written, mut changed, mut lost) = (Vec::new(), Vec::new(), Vec::new());
        for text in &self.texts {
            match self.now(text) {
                Now::Before => {}
                Now::After => written.push(text),
                Now::Changed => changed.push(text.path.clone()),
                Now::Gone => lost.push(text.path.clone()),
                Now::Away(error) => return Err(error),
            }
        }
        // A missing text cites nothing, so beside files as before it says nothing.
        if !(changed.is_empty() && written.is_empty()) {
            changed.append(&mut lost);
        }
        let end = if !changed.is_empty() {
            End::Changed(changed)
        } else if written.len() == self.texts.len() {
            End::Stands
        } else {
            for text in written.iter().rev() {
                text.put_back(text.earlier()?.as_deref())?;
            }
            End::PutBack(written.len())
        };
        let left = files::follow(&self.list, &self.renamed);
        if left.is_empty() {
            return Ok(end);
        }
        Ok(End::Misnamed {
            names: names(&left),
            wait: left.iter().any(|left| !left.taken),
        })
    }

    /// The record follows its end, once that was told.
    fn close(&self, store: &Locked, id: &str, end: &End) -> Result<(), WriteError> {
        // An Undo that never began can be tried again; one whose text came back
        // in another file is over. So is a change that nobody can tell from none.
        let kept = match end {
            End::Stands => !self.undoing || !self.replaced(),
            End::Changed(_) => self.texts.len() == 1 && self.undoing != self.replaced(),
            End::Misnamed { wait: true, .. } => return Ok(()),
            End::PutBack(_) | End::Misnamed { .. } => false,
        };
        if kept {
            return self.keep(store, id);
        }
        self.forget(store, id, matches!(end, End::PutBack(_)));
        Ok(())
    }

    /// Whole: from now on its Undo is offered.
    fn keep(&self, store: &Locked, id: &str) -> Result<(), WriteError> {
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
            let kept = self.texts.iter().filter_map(|text| text.before.as_ref());
            if kept
                .map(|(backup, _)| super::store::prune_backups(backup))
                .sum::<usize>()
                > 0
            {
                forget_without_backups(store);
            }
        }
        store.drop_note(OPEN, id);
        Ok(())
    }

    fn forget(&self, store: &Locked, id: &str, backups: bool) {
        store.drop_note(DONE, id);
        store.drop_note(OPEN, id);
        for (backup, _) in self.texts.iter().filter_map(|text| text.before.as_ref()) {
            if backups {
                let _ = std::fs::remove_file(backup);
            }
        }
    }

    /// The texts that keep it from ending now.
    fn stuck(&self) -> Vec<PathBuf> {
        let stuck = self.texts.iter().filter(|text| matches!(self.now(text), Now::Away(_)));
        stuck.map(|text| text.path.clone()).collect()
    }

    fn halfway(&self, files: &[PathBuf]) -> WriteError {
        let all: Vec<_> = self.texts.iter().map(|text| text.path.clone()).collect();
        halfway(if files.is_empty() { &all } else { files })
    }

    /// Say what became of a change that a stop cut short, before a desktop listens.
    fn report(&self, store: &Locked, end: &End) -> Result<(), WriteError> {
        let file = super::place(&self.list);
        let mut lines = Vec::new();
        let mut say = |id: &str, more: &[(&str, &str)]| {
            let args = [("file", file.as_str())].into_iter().chain(more.iter().copied());
            lines.push((
                id.to_owned(),
                args.map(|(name, value)| (name.to_owned(), value.to_owned())).collect(),
            ));
        };
        let pdfs = match end {
            End::Misnamed { names, .. } => {
                say("rename-interrupted", &[("files", &names.join(", "))]);
                false
            }
            End::Changed(paths) if self.texts.len() > 1 => {
                let changed: Vec<_> = paths.iter().map(|path| super::place(path)).collect();
                say("merge-changed", &[("changed", &changed.join(", "))]);
                false
            }
            _ => {
                match end {
                    End::PutBack(_) if self.undoing => say("recovered-undo-done", &[]),
                    End::PutBack(1..) if self.texts.len() > 1 => say("recovered-merge", &[]),
                    _ if self.undoing && self.replaced() => say("recovered-undo-changed", &[]),
                    _ if self.undoing => say("recovered-undo-ready", &[]),
                    _ => {}
                }
                if !self.renamed.is_empty() {
                    say("recovered-rename", &[]);
                }
                !self.pdfs.is_empty() && !self.undoing
            }
        };
        if pdfs {
            say(
                match end {
                    End::Stands => "attachments-written",
                    End::PutBack(_) => "attachments-unwritten",
                    _ => "attachments-interrupted",
                },
                &[],
            );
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
        if lines.is_empty() { Ok(()) } else { store.report(&lines) }
    }
}

fn names(left: &[Left]) -> Vec<String> {
    let names = left.iter().flat_map(|file| [Some(file.name), file.conflict]);
    names.flatten().map(super::visible).collect()
}

/// A folder that is there without the file: it was moved or deleted. Without
/// the folder, or with an empty one, its drive can come back.
fn gone(path: &Path) -> bool {
    let path = path.to_owned();
    let look = move || {
        let others = path.parent().and_then(|folder| std::fs::read_dir(folder).ok());
        matches!(path.try_exists(), Ok(false)) && others.is_some_and(|mut others| others.next().is_some())
    };
    ibis_sources::inspect_io(look).unwrap_or(false)
}

pub(crate) fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(u64::MAX))
}

/// What Undo asks for.
fn token(id: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("change {id}").as_bytes())
}

/// A record this Ibis can follow. One of another version stays as it is.
fn read(store: &Proposals, prefix: &str, id: &str) -> Option<Change> {
    let head: Head = store.read_note(prefix, id)?;
    (head.version == VERSION).then(|| store.read_note(prefix, id))?
}

/// End a change that a crash cut short, and say so before its record goes.
pub(super) fn settle(store: &Locked, id: &str) {
    let Some(change) = read(store, OPEN, id) else {
        return;
    };
    // A drive can come back, or a program let go of a file.
    let texts = change.texts.iter().filter(|text| !gone(&text.path));
    if texts
        .map(|text| settle_beside(store, &text.path))
        .any(|settled| settled.is_err())
    {
        return;
    }
    if let Ok(end) = change.settle()
        && !matches!(end, End::Misnamed { wait: true, .. })
        && change.report(store, &end).is_ok()
    {
        let _ = change.close(store, id, &end);
    }
}

/// Whole-file Undo needs the earlier text; an entry is taken out without it.
fn forget_without_backups(store: &Locked) {
    for id in store.notes(DONE) {
        if let Some(change) = read(store, DONE, &id)
            && change.entry.is_none()
            && (change.texts.iter()).any(|text| text.before.as_ref().is_some_and(|(backup, _)| !backup.exists()))
        {
            store.drop_note(DONE, &id);
        }
    }
}

/// What still waits for a drive or a program, by its list. Said once.
pub(super) fn waiting(store: &Proposals, language: Language) -> Vec<String> {
    let new = store.notes(OPEN).into_iter().filter_map(|id| {
        let change = read(store, OPEN, &id)?;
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

/// An open change that holds the file at `path` with others, and all it holds.
/// Nothing is saved over it until that change ended or the person let it go.
fn holding(store: &Locked, path: &Path) -> Result<Option<(String, Vec<PathBuf>)>, WriteError> {
    for id in store.notes(OPEN) {
        let Some(head) = store.look_at::<Head>(OPEN, &id)? else {
            continue;
        };
        let files: Vec<_> = head.texts.into_iter().map(|text| text.path).collect();
        let holds = files.len() > 1 || head.version != VERSION;
        if holds && (head.list == path || files.iter().any(|file| file == path)) {
            return Ok(Some((id, files)));
        }
    }
    Ok(None)
}

/// Leave to write to the file at `path`, which only the lock gives.
pub(crate) fn may_write(store: &Locked, path: &Path) -> Result<(), WriteError> {
    store.logbook().known()?;
    let Some((id, files)) = holding(store, path)? else {
        return Ok(());
    };
    let change = read(store, OPEN, &id);
    let stuck = change.iter().flat_map(|change| change.stuck()).collect::<Vec<_>>();
    // It is said now, and from here on the Library offers the way out.
    store.first_warning(OPEN, &id);
    Err(halfway(if stuck.is_empty() { &files } else { &stuck }))
}

/// Let go of what holds the file at `path`, all files as they are now. Returns
/// those files.
pub(crate) fn let_go(store: &Proposals, path: &Path) -> Result<Vec<PathBuf>, WriteError> {
    let store = store.lock()?;
    // The file itself may be away.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut left = Vec::new();
    while let Some((id, files)) = holding(&store, &path)? {
        for prefix in [DONE, OPEN] {
            store.drop_note(prefix, &id);
        }
        if store.notes(OPEN).contains(&id) {
            return Err(WriteProblem::NotSaved.into());
        }
        left.extend(files);
    }
    Ok(left)
}

fn halfway(files: &[PathBuf]) -> WriteError {
    let places: Vec<_> = files.iter().map(|path| super::place(path)).collect();
    WriteError::naming(WriteProblem::MergeHalfway, places.iter().map(String::as_str))
}

/// Make the change `plan` says, all or nothing, and return what its Undo asks
/// for. `noted` gets that before the first file changes; `check` is the last
/// look before it.
pub(super) fn write(
    store: &Locked,
    plan: Plan,
    noted: impl FnOnce(&Fingerprint) -> Result<(), WriteError>,
    check: impl FnOnce() -> Result<(), WriteError>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let Plan {
        edits,
        renamed,
        pdfs,
        entry,
        read,
        step,
    } = plan;
    let mut change = Change {
        version: VERSION,
        list: edits.first().ok_or(WriteProblem::Invalid)?.target.resolved.clone(),
        texts: Vec::new(),
        relies: Vec::new(),
        read,
        renamed,
        pdfs: (pdfs.iter()).map(|(to, pdf, _)| (to.clone(), pdf.clone())).collect(),
        entry,
        replaces: earlier_additions(store, &edits[0]),
        undoing: false,
        step,
        made: now(),
        refused: 0,
    };
    let returned = returned(&edits[0]);
    let id = Proposals::new_id();
    let token = token(&id);
    let ready = || -> Result<Vec<Ready>, WriteError> {
        let ready = stage(store, edits, &mut change, cancel)?;
        store.put_note(OPEN, &id, &change)?;
        noted(&token)?;
        check()?;
        change.stands_so_far(0)?;
        for (target, before, ..) in &ready {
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
    let written = named.and_then(|()| change.place(pdfs, &mut placed)).and_then(|()| {
        ready.into_iter().enumerate().try_for_each(|(at, one)| {
            change.stands_so_far(at)?;
            publish(one, cancel)
        })
    });
    let Err(error) = written else {
        // Where this can't be noted now, the next look finds it whole.
        let _ = change.keep(store, &id);
        let list = Document::Bib { path: change.list };
        store
            .logbook()
            .gone(&list, &|key| returned.iter().any(|back| back == key));
        return Ok(token);
    };
    // Files not moved yet have the names they had.
    change.renamed.truncate(moved);
    let end = change.settle();
    if let Ok(end) = &end {
        let _ = change.close(store, &id, end);
    }
    match end {
        Ok(End::Stands) => return Ok(token),
        Ok(End::PutBack(_)) => Err(error),
        Ok(End::Misnamed { names, .. }) => Err(WriteError::naming(
            WriteProblem::NotPutBack,
            names.iter().map(|name| files::split(name).1),
        )),
        Ok(End::Changed(paths)) => {
            change.forget(store, &id, false);
            Err(if change.texts.len() > 1 {
                change.halfway(&paths)
            } else {
                error
            })
        }
        Err(_) if change.texts.len() > 1 => Err(change.halfway(&[])),
        Err(_) => Err(error),
    }
    // They stay: another save may name them by now.
    .map_err(|error| {
        if placed.is_empty() {
            error
        } else {
            error.staying(&placed)
        }
    })
}

/// `keys` were free in the list at `path` until now, so the Undo of an earlier
/// addition of one would take out what came instead.
pub(super) fn retire(store: &Locked, path: &Path, keys: &[String]) {
    for id in store.notes(DONE) {
        let change = read(store, DONE, &id).filter(|change| change.list == path);
        if change
            .and_then(|change| change.entry)
            .is_some_and(|entry| keys.contains(&entry.key))
        {
            store.drop_note(DONE, &id);
        }
    }
}

/// The keys that `edit` brings into the list.
fn returned(edit: &Edit) -> Vec<String> {
    let lists = [edit.before.as_deref().unwrap_or_default(), &edit.after].map(BibFile::for_adding);
    let [Ok(before), Ok(after)] = lists else {
        return Vec::new();
    };
    let keys = after.entries().iter().map(|entry| entry.key.clone());
    keys.filter(|key| !before.key_taken(key)).collect()
}

/// The additions whose key `edit` brings back to the list.
fn earlier_additions(store: &Proposals, edit: &Edit) -> Vec<String> {
    let mut done = store.notes(DONE).into_iter().filter_map(|id| {
        let change = read(store, DONE, &id).filter(|change| change.list == edit.target.resolved)?;
        Some((id, change.entry?.key))
    });
    let Some(first) = done.next() else {
        return Vec::new();
    };
    let lists = [edit.before.as_deref().unwrap_or_default(), &edit.after].map(BibFile::for_adding);
    let [Ok(before), Ok(after)] = lists else {
        return Vec::new();
    };
    let back = std::iter::once(first)
        .chain(done)
        .filter(|(_, key)| after.key_taken(key) && !before.key_taken(key));
    back.map(|(id, _)| id).collect()
}

/// A text on the disk, to take its place with one rename.
type Ready = (Target, Option<String>, Fingerprint, StoredFile);

/// Everything `edits` write, on the disk already, with what they replace kept
/// first. Shows too that every folder can be written to.
fn stage(
    store: &Locked,
    edits: Vec<Edit>,
    change: &mut Change,
    cancel: &Cancellation,
) -> Result<Vec<Ready>, WriteError> {
    for edit in &edits {
        if edit.before.as_ref().is_some_and(|before| before != &edit.after)
            && ibis_os::atomic_file::has_other_name(&edit.target.path).map_err(|_| WriteProblem::Unreadable)?
        {
            return Err(WriteProblem::HardLink.into());
        }
    }
    let mut seen = BTreeSet::new();
    let mut ready = Vec::new();
    for Edit { target, before, after } in edits {
        if !seen.insert(target.resolved.clone()) {
            return Err(WriteProblem::Invalid.into());
        }
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        may_write(store, &target.resolved)?;
        super::cancelled(cancel)?;
        if before.as_ref() == Some(&after) {
            change.relies.push((target.resolved, print(&after)));
            continue;
        }
        let next = print(&after);
        let previous = before.as_deref().map(print);
        let staged = if let Some(previous) = &previous {
            settle_beside(store, &target.path)?;
            staged(&target.path, after.as_bytes(), previous, &next)?
        } else {
            AtomicFile::new(&target.path, after.as_bytes())
                .and_then(AtomicFile::stored)
                .map_err(|_| WriteProblem::NotWritten)?
        };
        let kept = before
            .as_ref()
            .zip(previous)
            .map(|(before, print)| Ok::<_, WriteError>((store.back_up(&target, before)?, print)));
        change.texts.push(Text {
            path: target.resolved.clone(),
            before: kept.transpose()?,
            after: next.clone(),
            file: identity(&target.resolved),
        });
        ready.push((target, before, next, staged));
    }
    Ok(ready)
}

fn publish((target, before, after, staged): Ready, cancel: &Cancellation) -> Result<(), WriteError> {
    let Some(before) = before else {
        super::cancelled(cancel)?;
        return staged.create().map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => WriteProblem::Changed.into(),
            _ => WriteProblem::NotWritten.into(),
        });
    };
    bib::check_write(&target, &before, cancel)?;
    replace(&target.path, staged, &print(&before), &after)
}

/// `text`, on the disk already, to [`replace`] the file at `path`. A stop
/// before that leaves a record for [`settle_beside`].
pub(crate) fn staged(
    path: &Path,
    text: &[u8],
    before: &Fingerprint,
    after: &Fingerprint,
) -> Result<StoredFile, WriteError> {
    let aside = aside(path, before, after).ok_or(WriteProblem::NotWritten)?;
    let staged = AtomicFile::editing(path, text, &aside).and_then(AtomicFile::stored);
    Ok(staged.map_err(|_| WriteProblem::NotWritten)?)
}

/// Replace the file at `path` that holds `before` with `after`, and never
/// another program's save.
pub(crate) fn replace(
    path: &Path,
    staged: StoredFile,
    before: &Fingerprint,
    after: &Fingerprint,
) -> Result<(), WriteError> {
    if ibis_os::atomic_file::has_other_name(path).map_err(|_| WriteProblem::Unreadable)? {
        return Err(WriteProblem::HardLink.into());
    }
    let aside = aside(path, before, after).ok_or(WriteProblem::NotWritten)?;
    let holds = |file: &Path, text: &Fingerprint| bib::read(file).is_ok_and(|now| print(&now) == *text);
    let (seen, ours) = (|file: &Path| holds(file, before), |file: &Path| holds(file, after));
    // A disk that failed can have kept an earlier try there.
    match settle_aside(&aside, path, seen, ours) {
        Ok(Replaced::Yes | Replaced::No) => {}
        Ok(Replaced::Kept(_)) => return Err(WriteProblem::OtherSave.into()),
        Err(_) => return Err(WriteProblem::NotWritten.into()),
    }
    match staged.replace_only(&aside, seen, ours) {
        Ok(Replaced::Yes) => Ok(()),
        Ok(Replaced::No) => Err(WriteProblem::Changed.into()),
        Ok(Replaced::Kept(_)) => Err(WriteProblem::OtherSave.into()),
        Err(_) => Err(WriteProblem::NotWritten.into()),
    }
}

/// How much of a print names a text here.
const PRINT: usize = 16;

fn short(print: &Fingerprint) -> &str {
    let print = print.as_str();
    &print[print.len() - PRINT..]
}

/// Where a write to `path` waits. The name says which texts Ibis knows, so
/// after a stop it needs no other record.
pub(crate) fn aside(path: &Path, before: &Fingerprint, after: &Fingerprint) -> Option<PathBuf> {
    let name = asides(path)?;
    Some(path.with_file_name(format!("{name}{}-{}", short(before), short(after))))
}

fn asides(path: &Path) -> Option<String> {
    let name = Fingerprint::of_bytes(path.file_name()?.as_encoded_bytes());
    Some(format!(".ibis-{}-", short(&name)))
}

/// Put away what a stop left beside `path`, and tell the person of a save that
/// someone else made in that moment. For a writer, before it looks at the file.
pub(crate) fn settle_beside(store: &Locked, path: &Path) -> Result<(), WriteError> {
    use ibis_os::atomic_file::{WRITING, settle_writing};
    let failed = |_| WriteError::from(WriteProblem::Unreadable);
    let (Some(folder), Some(start)) = (path.parent(), asides(path)) else {
        return Ok(());
    };
    // Without its folder or its file there is nothing to say yet.
    for entry in std::fs::read_dir(folder).map_err(failed)?.flatten() {
        let entry = entry.file_name();
        let name = entry.to_str().map(|name| name.strip_suffix(OLD).unwrap_or(name));
        let Some((name, (before, after))) =
            name.and_then(|name| Some((name, name.strip_prefix(&start)?.split_once('-')?)))
        else {
            continue;
        };
        let holds = |file: &Path, text: &str| bib::read(file).is_ok_and(|now| short(&print(&now)) == text);
        let writing = after.split_once(WRITING);
        let after = writing.map_or(after, |(text, _)| text);
        if ![before, after]
            .iter()
            .all(|s| s.len() == PRINT && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        if writing.is_some() {
            settle_writing(&folder.join(name), path, |file| holds(file, after)).map_err(failed)?;
            continue;
        }
        let kept = settle_aside(
            &folder.join(name),
            path,
            |file| holds(file, before),
            |file| holds(file, after),
        );
        if let Replaced::Kept(kept) = kept.map_err(failed)? {
            let args = [("file", path), ("kept", &kept)].map(|(name, path)| (name.into(), super::place(path)));
            store.report(&[("recovered-other-save".into(), args.into())])?;
        }
    }
    Ok(())
}

impl Change {
    /// The first `written` texts, and what they count on, are still as the
    /// change has them: a text never cites a key that its list lost meanwhile.
    fn stands_so_far(&self, written: usize) -> Result<(), WriteError> {
        let texts = self.texts[..written].iter().map(|text| (&text.path, &text.after));
        for (path, text) in texts.chain(self.relies.iter().map(|(path, text)| (path, text))) {
            if print(&bib::read(path)?) != *text {
                return Err(WriteProblem::Changed.into());
            }
        }
        Ok(())
    }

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
    let change = read(store, DONE, &id).ok_or(WriteProblem::Changed)?;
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
    kinds
        .flat_map(|(kind, whole)| store.notes(kind).into_iter().map(move |id| (token(&id), whole)))
        .collect()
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

/// A change with an Undo, as the windows offer it.
#[derive(Debug, Clone)]
pub(crate) struct Offer {
    pub change: Fingerprint,
    pub file: PathBuf,
    pub step: Step,
    /// It can't end, and all it takes back is its hold on the files.
    pub stuck: bool,
}

/// What Undo is offered for, the newest last. A change that was refused twice
/// for what someone changed since no longer hides the one before.
pub(crate) fn offers(store: &Proposals) -> Vec<Offer> {
    let done = store.notes(DONE).into_iter().filter_map(|id| {
        let change = read(store, DONE, &id).filter(|change| change.refused < 2)?;
        let offer = Offer {
            change: token(&id),
            file: change.list,
            step: change.step,
            stuck: false,
        };
        Some((change.made, offer))
    });
    // One that was said to wait, not one being written this moment.
    let stuck = store.notes(OPEN).into_iter().filter(|id| store.waits(OPEN, id));
    let stuck = stuck.filter_map(|id| {
        let head = store.look_at::<Head>(OPEN, &id).ok()??;
        let offer = Offer {
            change: token(&id),
            file: head.list,
            step: Step::Change,
            stuck: true,
        };
        (head.texts.len() > 1 || head.version != VERSION).then_some((u64::MAX, offer))
    });
    let written = store.logbook().undoable().into_iter().filter_map(|(change, record)| {
        let offer = written(change, &record)?;
        (record.refused < 2).then_some((record.at, offer))
    });
    let mut offers: Vec<_> = done.chain(written).chain(stuck).collect();
    offers.sort_by_key(|(made, _)| *made);
    offers.into_iter().map(|(_, offer)| offer).collect()
}

fn written(change: Fingerprint, record: &logbook::Record) -> Option<Offer> {
    Some(Offer {
        change,
        file: record.change.steps.first()?.document.file()?.to_owned(),
        step: Step::Add,
        stuck: false,
    })
}

/// The change `named`, as offered. Who names one can try as often as they like.
pub(crate) fn offer(store: &Proposals, named: &Fingerprint) -> Option<Offer> {
    let record = store.logbook().record(named).filter(logbook::Record::undoable);
    match record {
        Some(record) => written(named.clone(), &record),
        None => offers(store).into_iter().find(|offer| offer.change == *named),
    }
}

/// Undo of `named` was refused for what someone changed since.
pub(super) fn refused(store: &Locked, named: &Fingerprint) {
    store.logbook().refused(named);
    if let Some(id) = store.notes(DONE).into_iter().find(|id| token(id) == *named)
        && let Some(mut change) = read(store, DONE, &id)
    {
        change.refused = change.refused.saturating_add(1);
        let _ = store.put_note(DONE, &id, &change);
    }
}

/// Keep that `ids` were added to Zotero, and return what their Undo asks for.
/// `instead` of the records that held them before.
pub(super) fn keep_zotero(
    store: &Locked,
    library: &LibraryId,
    ids: Vec<String>,
    instead: &[Fingerprint],
) -> Result<Fingerprint, WriteError> {
    let id = Proposals::new_id();
    let change = Change {
        version: VERSION,
        list: PathBuf::new(),
        texts: Vec::new(),
        relies: Vec::new(),
        read: Vec::new(),
        renamed: Vec::new(),
        pdfs: BTreeMap::new(),
        entry: None,
        replaces: Vec::new(),
        undoing: false,
        step: Step::Zotero {
            library: library.clone(),
            ids,
        },
        made: now(),
        refused: 0,
    };
    store.put_note(DONE, &id, &change)?;
    for other in store.notes(DONE).iter().filter(|id| instead.contains(&token(id))) {
        store.drop_note(DONE, other);
    }
    store.keep_newest(DONE, MAX_CHANGES);
    Ok(token(&id))
}

/// The record that holds only the addition `id`.
pub(super) fn of_zotero(store: &Proposals, id: &str) -> Option<Fingerprint> {
    let found = store.notes(DONE).into_iter().find(|note| {
        let step = read(store, DONE, note).map(|change| change.step);
        matches!(step, Some(Step::Zotero { ids, .. }) if ids == [id])
    });
    found.map(|id| token(&id))
}

/// Forget the change `named`, and leave what it did.
pub(super) fn forget(store: &Locked, named: &Fingerprint) {
    for id in store.notes(DONE).iter().filter(|id| token(id) == *named) {
        store.drop_note(DONE, id);
    }
}

/// What an Undo leaves.
#[derive(Debug, Default)]
pub(crate) struct Undone {
    /// PDFs the change attached, from the list's folder.
    pub pdfs: Vec<String>,
    /// What became of each spot. Empty when the change is taken back whole.
    pub claims: Vec<Claim>,
}

impl Undone {
    /// Whether nothing was taken back only because nobody can tell who needs it
    /// now. A draft that is away comes back.
    pub fn can_pass(&self) -> bool {
        let standing = self.claims.iter().filter(|claim| claim.is != Became::Gone);
        self.refused() && standing.into_iter().all(|claim| claim.is == Became::CantTell)
    }

    /// Whether nothing was taken back, although something still stands.
    pub fn refused(&self) -> bool {
        self.claims.iter().any(|claim| claim.is != Became::Gone) && Claim::none_back(&self.claims)
    }
}

/// The one Undo: put back what the change `named` replaced, or remove the file
/// it created.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Undone, WriteError> {
    undo_locked(&store.lock()?, path, named, cancel)
}

/// [`undo`], for a caller that holds the writer lock.
pub(super) fn undo_locked(
    store: &Locked,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Undone, WriteError> {
    let logbook = store.logbook();
    if let Some(record) = logbook.record(named) {
        let real = std::fs::canonicalize(path).map_err(|_| WriteProblem::Unreadable)?;
        if !record
            .change
            .steps
            .iter()
            .any(|step| step.document == Document::Bib { path: real.clone() })
        {
            return Err(WriteProblem::Changed.into());
        }
        let claims = logbook.undo(store, named, cancel)?;
        return Ok(Undone {
            claims,
            ..Undone::default()
        });
    }
    let (id, change) = done(store, path, named)?;
    for text in &change.texts {
        may_write(store, &text.path)?;
    }
    let written: Vec<_> = change.texts.iter().map(|text| text.path.as_path()).collect();
    if relied_on(store, &id, &written) {
        return Err(WriteProblem::Changed.into());
    }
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
        return Ok(Undone {
            pdfs: left,
            ..Undone::default()
        });
    };
    let end = change.settle();
    if let Ok(end) = &end {
        let _ = change.close(store, &id, end);
    }
    match end {
        Ok(End::PutBack(_)) => Ok(Undone {
            pdfs: left,
            ..Undone::default()
        }),
        Ok(End::Stands) => Err(error),
        Ok(End::Misnamed { names, .. }) => Err(WriteError::naming(
            WriteProblem::NotPutBack,
            names.iter().map(|name| files::split(name).1),
        )),
        Ok(End::Changed(paths)) if change.texts.len() > 1 => Err(change.halfway(&paths)),
        Err(_) if change.texts.len() > 1 => Err(change.halfway(&[])),
        _ => Err(error),
    }
}

/// The documents that a change of the list at `path` wrote to or read.
pub(crate) fn documents_of(store: &Proposals, path: &Path) -> Vec<PathBuf> {
    let changes = store.notes(DONE).into_iter().filter_map(|id| read(store, DONE, &id));
    let documents = changes.filter(|change| change.list == path).flat_map(|change| {
        let texts = change.texts.into_iter().map(|text| text.path);
        texts
            .chain(change.relies.into_iter().map(|(path, _)| path))
            .chain(change.read)
            .collect::<Vec<_>>()
    });
    documents.filter(|document| document != path).collect()
}

/// Whether a change made since counts on what the change `id` wrote. That one is
/// undone first, while it can be.
pub(crate) fn relied_on(store: &Proposals, id: &str, written: &[&Path]) -> bool {
    store.notes(DONE).iter().filter(|other| *other != id).any(|other| {
        let other = read(store, DONE, other);
        other.is_some_and(|other| {
            let shared = (other.relies.iter()).any(|(path, _)| written.contains(&path.as_path()));
            shared && other.reversed().is_ok()
        })
    })
}

/// Whether [`undo`] would still take that change back.
pub(crate) fn can_undo(store: &Proposals, path: &Path, named: &Fingerprint) -> bool {
    store.lock().is_ok_and(|store| still_undoes(&store, path, named))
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
    use crate::write::project;

    /// Leave `plan` as a stop does just before the first file changes.
    pub(in crate::write) fn stopped(store: &Locked, plan: Plan) {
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
            let store = store.lock().unwrap();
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
            version: VERSION,
            list: list.into(),
            texts: Vec::new(),
            relies: Vec::new(),
            read: Vec::new(),
            renamed: renamed.to_vec(),
            pdfs: pdfs.into(),
            entry: None,
            replaces: Vec::new(),
            undoing: false,
            step: Step::Change,
            made: 0,
            refused: 0,
        };
        store.put_note(OPEN, &Proposals::new_id(), &change).unwrap();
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
            stopped(&lock, this.plan(&TEXTS));
            for (name, text) in [("ours.bib", MERGED), (TEXTS[0], "[@fena]"), (TEXTS[1], "[@fena]")]
                .iter()
                .take(written)
            {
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
                target: match name {
                    "ours.bib" => bib::target(Chosen::saved(&self.path(name))).unwrap(),
                    _ => crate::write::manuscript::target(&self.path(name)).unwrap(),
                },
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
            let store = self.store.lock().unwrap();
            write(&store, plan, |_| Ok(()), || Ok(()), &Cancellation::default())
        }

        fn undo(&self, token: &Fingerprint) -> Result<Undone, WriteError> {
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
        // The refusal said it, so the next start doesn't.
        assert!(merge.said().is_none());
        std::fs::rename(&away, &folder).unwrap();
        merge.store.settle();
        assert_eq!(merge.read(), [LIST, "", "[@fen]"]);
        assert_eq!(std::fs::read_to_string(folder.join(TEXTS[0])).unwrap(), "[@fen]");
        assert!(merge.said().is_some());
    }

    #[test]
    fn each_file_is_judged_by_itself_whatever_the_disk_kept() {
        for kept in 0..8_usize {
            let merge = Stopped::after(0);
            let files = [("ours.bib", MERGED), (TEXTS[0], "[@fena]"), (TEXTS[1], "[@fena]")];
            for (at, (name, text)) in files.into_iter().enumerate() {
                if kept & 1 << at != 0 {
                    merge.write(name, text);
                }
            }
            merge.store.settle();
            let (list, text) = if kept == 7 {
                (MERGED, "[@fena]")
            } else {
                (LIST, "[@fen]")
            };
            assert_eq!(merge.read(), [list, text, text], "{kept:03b}");
            assert_eq!(merge.said().is_some(), !matches!(kept, 0 | 7), "{kept:03b}");
        }
    }

    #[test]
    fn a_change_that_can_never_end_is_let_go_by_the_person() {
        let merge = Stopped::after(2);
        std::fs::write(merge.path(TEXTS[1]), b"\xff[@fen]").unwrap();
        let refused = merge.merge(&[]).unwrap_err();
        assert_eq!(refused.kind(), WriteProblem::MergeHalfway);
        assert_eq!(refused.files(), [crate::write::place(&merge.path(TEXTS[1]))]);
        let offered = |merge: &Stopped| offers(&merge.store).pop();
        let offer = offered(&merge).unwrap();
        assert!(offer.stuck && offer.file == merge.path("ours.bib"));
        // Also while the list itself is away.
        std::fs::rename(merge.path("ours.bib"), merge.path("away.bib")).unwrap();
        let left = let_go(&merge.store, &offer.file).unwrap();
        std::fs::rename(merge.path("away.bib"), merge.path("ours.bib")).unwrap();
        assert_eq!(left.len(), 3);
        assert!(offered(&merge).is_none());
        assert_eq!(merge.read()[..2], [MERGED, "[@fena]"]);
        assert!(let_go(&merge.store, &merge.path("ours.bib")).unwrap().is_empty());
        merge.write("ours.bib", LIST);
        merge.merge(&[]).unwrap();
    }

    #[test]
    fn nothing_writes_to_a_file_that_an_open_change_holds() {
        let merge = Stopped::after(0);
        let first = merge.merge(&[TEXTS[1]]).unwrap();
        // A second change to the same text stops, and can't end now.
        merge.write("other.md", "[@fen]");
        let mut plan = merge.plan(&["other.md"]);
        plan.edits[0] = Edit {
            target: crate::write::manuscript::target(&merge.path(TEXTS[1])).unwrap(),
            before: Some("[@fena]".into()),
            after: "[@fenb]".into(),
        };
        stopped(&merge.store.lock().unwrap(), plan);
        std::fs::write(merge.path("other.md"), b"\xff").unwrap();
        let before = merge.read();
        assert_eq!(merge.undo(&first).unwrap_err().kind(), WriteProblem::MergeHalfway);
        let store = merge.store.lock().unwrap();
        assert!(may_write(&store, &merge.path(TEXTS[1])).is_err());
        may_write(&store, &merge.path("ours.bib")).unwrap();
        assert_eq!(merge.read(), before);
    }

    #[test]
    fn the_logbook_leaves_a_list_that_a_halfway_merge_holds() {
        let merge = Stopped::after(2);
        std::fs::write(merge.path(TEXTS[1]), b"\xff[@fen]").unwrap();
        let source = merge.path("away").join("source.bib");
        std::fs::create_dir(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "@book{cedar,title={Invented Cedar}}\n").unwrap();
        let cedar = project::keys(&source, None).record("cedar").unwrap().clone();
        let add = || {
            let file = project::fresh(&merge.path("ours.bib"), None)?;
            project::append(&merge.store, &file, &[&cedar], &|| true, &Cancellation::default())
        };
        let before = merge.read();
        assert_eq!(add().err().unwrap().kind(), WriteProblem::MergeHalfway);
        assert_eq!(merge.read(), before);
        let_go(&merge.store, &merge.path("ours.bib")).unwrap();
        let added = add().unwrap().unwrap();
        // Its Undo waits too when another merge stops on the list.
        merge.write("other.md", "[@fen]");
        let mut plan = merge.plan(&["other.md"]);
        plan.edits[0].after = format!("{}% a merge\n", plan.edits[0].before.as_ref().unwrap());
        stopped(&merge.store.lock().unwrap(), plan);
        std::fs::write(merge.path("other.md"), b"\xff").unwrap();
        let before = merge.read();
        assert_eq!(merge.undo(&added.undo).unwrap_err().kind(), WriteProblem::MergeHalfway);
        assert_eq!(merge.read(), before);
    }

    #[test]
    fn a_text_never_loses_the_list_it_counts_on() {
        let merge = Stopped::after(0);
        let first = merge.merge(&TEXTS[..1]).unwrap();
        let second = merge.merge(&TEXTS[1..]).unwrap();
        assert_eq!(merge.undo(&first).unwrap_err().kind(), WriteProblem::Changed);
        assert_eq!(merge.read(), [MERGED, "[@fena]", "[@fena]"]);
        merge.undo(&second).unwrap();
        merge.undo(&first).unwrap();
        assert_eq!(merge.read(), [LIST, "[@fen]", "[@fen]"]);
    }

    #[test]
    fn a_record_of_another_version_holds_its_files() {
        let merge = Stopped::after(1);
        let id = merge.store.notes(OPEN).remove(0);
        let mut note: serde_json::Value = merge.store.read_note(OPEN, &id).unwrap();
        note["version"] = 2.into();
        note["invented"] = true.into();
        merge.store.put_note(OPEN, &id, &note).unwrap();
        assert_eq!(merge.merge(&[]).unwrap_err().kind(), WriteProblem::MergeHalfway);
        assert_eq!(merge.read(), [MERGED, "[@fen]", "[@fen]"]);
        assert_eq!(let_go(&merge.store, &merge.path("ours.bib")).unwrap().len(), 3);
    }

    #[test]
    fn an_empty_folder_can_be_a_drive_that_left() {
        let merge = Stopped::after(2);
        let folder = merge.path("drive");
        std::fs::create_dir(&folder).unwrap();
        let id = merge.store.notes(OPEN).remove(0);
        let mut change: Change = merge.store.read_note(OPEN, &id).unwrap();
        change.texts[1].path = folder.join(TEXTS[0]);
        merge.store.put_note(OPEN, &id, &change).unwrap();
        merge.store.settle();
        assert_eq!(merge.store.notes(OPEN), [id]);
        std::fs::write(folder.join(TEXTS[0]), "[@fena]").unwrap();
        merge.store.settle();
        assert_eq!(std::fs::read_to_string(folder.join(TEXTS[0])).unwrap(), "[@fen]");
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

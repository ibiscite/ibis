//! The `.bib` Ibis keeps of the open libraries, at a file the person chose in
//! Settings, for apps that read one file instead of asking Ibis: Zettlr,
//! Typst, LaTeX editors, Pandoc, and Overleaf through a synced folder.
//!
//! After each picker turn the open library's snapshot is compared with the
//! one last written; a changed library is exported again off the turn's
//! thread, one write at a time, the newest change last. The export is
//! `export-bib` over every reference, so the file follows the same rules as
//! `ibis bib export --to`: sorted by key, untouched when already current, and
//! never written over a `.bib` that Ibis did not write or that someone changed
//! since. While the picker is used the file is looked at again every minute: a
//! write that failed is tried again, and a change someone made is noticed.
//!
//! The file may be in a synced folder where Ibis on another computer keeps it
//! too. References read before the file last changed never replace it: Ibis
//! first looks at their source again.
//!
//! Several windows of one Ibis hold references, each read at its own time. Only
//! the library in Settings is kept, and only from its newest look: a window that
//! still holds another library, or an earlier read of this one, writes nothing.
use crate::service::bibfile::{ExportBibRequest, Owner, keep_path, owner, plain, replace_exactly};
use crate::{Cancellation, Engine};
use ibis_core::contract::change::ChangeSet;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

const AGAIN: Duration = Duration::from_secs(60);

/// How the last write to a kept file went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub at: SystemTime,
    /// References in the file.
    pub references: usize,
    /// References left out: no citation key, or a key another has.
    pub left_out: usize,
    pub error: Option<EngineError>,
    /// The file as someone changed it, for review.
    pub(crate) changed: Option<Changed>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    /// From the file as it is to what Ibis would write, confirmed as one.
    pub(crate) changes: ChangeSet,
    theirs: Fingerprint,
    ours: String,
    references: usize,
    left_out: usize,
    /// The library it was compared with.
    revision: String,
}

/// The last look at the file.
struct Done {
    file: PathBuf,
    revision: String,
    /// When to look at the file again though the library is the same.
    due: Instant,
    /// The file as a finished write left it.
    left: Option<Stamp>,
    /// The file is newer than this look at the source, so a later one decides.
    outdated: Option<SystemTime>,
}

type Stamp = (u64, SystemTime);

fn stamp(file: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(file).ok()?;
    Some((file.len(), file.modified().ok()?))
}

impl Done {
    fn covers(&self, file: &Path, revision: &str, looked: SystemTime, now: Instant) -> bool {
        self.of(file, revision) && now < self.due && self.outdated.is_none_or(|outdated| looked <= outdated)
    }

    fn of(&self, file: &Path, revision: &str) -> bool {
        self.file == file && self.revision == revision
    }
}

struct Job {
    engine: Engine,
    file: PathBuf,
    revision: String,
    /// When the look at the source that these references come from began.
    looked: SystemTime,
}

impl Job {
    /// Whether something other than this process's last write changed the file
    /// after the look, or a library file changed since these references were
    /// read. A time still to come is a wrong clock and says nothing.
    fn outdated(&self, left: Option<Stamp>) -> bool {
        !self.engine.reads_current_files()
            || stamp(&self.file)
                .is_some_and(|now| left != Some(now) && now.1 > self.looked && now.1 <= SystemTime::now())
    }
}

#[derive(Default)]
struct Keeper {
    done: Option<Done>,
    running: bool,
    /// The newest change while a write runs; it replaces an older one.
    waiting: Option<Job>,
    outcomes: BTreeMap<PathBuf, Outcome>,
    /// The newest look at each library's source that any window of this Ibis
    /// had, by the kept file and the library.
    looks: BTreeMap<(PathBuf, String), SystemTime>,
}

impl Keeper {
    /// Whether no window looked at this library later. A time still to come is
    /// a wrong clock and says nothing.
    fn newest(&mut self, file: &Path, library: &str, looked: SystemTime) -> bool {
        let newest = self
            .looks
            .entry((file.to_owned(), library.to_owned()))
            .or_insert(looked);
        if *newest > looked && *newest <= SystemTime::now() {
            return false;
        }
        *newest = looked;
        true
    }
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper {
    done: None,
    running: false,
    waiting: None,
    outcomes: BTreeMap::new(),
    looks: BTreeMap::new(),
});

fn lock() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep `file` current with `engine`'s libraries: a cheap comparison when
/// nothing changed, otherwise a write in the background. `library` names the
/// one chosen in Settings, and `looked` is when its source was last looked at.
pub(crate) fn check(engine: &Engine, library: &str, file: &Path, looked: SystemTime) {
    let Ok(snapshot) = engine.snapshot() else { return };
    let revision = snapshot.fingerprints().full.as_str().to_owned();
    let mut keeper = lock();
    if !keeper.newest(file, library, looked) {
        return;
    }
    if keeper
        .done
        .as_ref()
        .is_some_and(|done| done.covers(file, &revision, looked, Instant::now()))
        || keeper
            .waiting
            .as_ref()
            .is_some_and(|job| job.file == file && job.revision == revision && job.looked >= looked)
    {
        return;
    }
    let job = Job {
        engine: engine.clone(),
        file: file.to_owned(),
        revision,
        looked,
    };
    if keeper.running {
        keeper.waiting = Some(job);
        return;
    }
    keeper.running = true;
    drop(keeper);
    let spawned = std::thread::Builder::new()
        .name("ibis-kept-bib".into())
        .spawn(move || run(job));
    if spawned.is_err() {
        lock().running = false;
    }
}

fn run(mut job: Job) {
    loop {
        let (left, same) = lock()
            .done
            .as_ref()
            .filter(|done| done.file == job.file)
            .map_or((None, false), |done| (done.left, done.revision == job.revision));
        let settled = same && left.is_some() && left == stamp(&job.file);
        let outdated = job.outdated(left);
        let fresh = (!settled && !outdated).then(|| {
            let before = outcome(&job.file).and_then(|outcome| outcome.changed);
            attempt(&job.engine, &job.file, &job.revision, before)
        });
        let left = match &fresh {
            Some(outcome) if outcome.error.is_some() => None,
            Some(_) => stamp(&job.file),
            None if outdated => None,
            None => left,
        };
        let mut keeper = lock();
        keeper.done = Some(Done {
            file: job.file.clone(),
            revision: job.revision,
            due: Instant::now() + AGAIN,
            left,
            outdated: outdated.then_some(job.looked),
        });
        if let Some(outcome) = fresh {
            keeper.outcomes.insert(job.file, outcome);
        }
        match keeper.waiting.take() {
            Some(next) => job = next,
            None => {
                keeper.running = false;
                return;
            }
        }
    }
}

/// Write every reference in the open libraries to `file` now.
pub fn write(engine: &Engine, file: &Path) -> Outcome {
    attempt(engine, file, "", None)
}

fn attempt(engine: &Engine, file: &Path, revision: &str, before: Option<Changed>) -> Outcome {
    let request = ExportBibRequest {
        items: Vec::new(),
        document: None,
        library: true,
        destination: Some(file.to_owned()),
        dialect: None,
        exporter: None,
    };
    let cancel = Cancellation::default();
    let mut outcome = Outcome {
        at: SystemTime::now(),
        references: 0,
        left_out: 0,
        error: None,
        changed: None,
    };
    let theirs = read(file).ok().filter(|bytes| owner(bytes) == Owner::Changed);
    if let Some(theirs) = theirs {
        match compare(engine, file, &theirs, revision, &request, before) {
            Ok(changed) => {
                outcome.error = Some(changed_since());
                outcome.changed = Some(changed);
            }
            // Without Ibis's own version there is nothing to choose between.
            Err(error) => outcome.error = Some(error),
        }
        return outcome;
    }
    match engine.export_bib(&request, &cancel) {
        Ok(checked) => {
            outcome.references = checked.value.keys.len();
            outcome.left_out = checked.value.left_out.len();
        }
        Err(error) => outcome.error = Some(error),
    }
    outcome
}

/// The kept file itself. What a link in its place leads to is not Ibis's to
/// replace, and the write would only swap the link for a file.
fn read(file: &Path) -> std::io::Result<Vec<u8>> {
    if std::fs::symlink_metadata(file)?.is_file() {
        std::fs::read(file)
    } else {
        Err(std::io::ErrorKind::InvalidInput.into())
    }
}

fn changed_since() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationChanged)
}

fn compare(
    engine: &Engine,
    file: &Path,
    theirs: &[u8],
    revision: &str,
    request: &ExportBibRequest,
    before: Option<Changed>,
) -> Result<Changed, EngineError> {
    let print = Fingerprint::of_bytes(theirs);
    // Nothing moved since the last look: the comparison still holds.
    if let Some(before) = before.filter(|before| before.theirs == print && before.revision == revision) {
        return Ok(before);
    }
    let ours = engine.compose_bib(request, &Cancellation::default())?.value;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let was = plain(theirs);
    let confirm = crate::write::bibtools::confirm(file, &was, &ours.bibtex);
    Ok(Changed {
        changes: crate::write::bibtools::change_set(&name, &was, &ours.bibtex, &[], confirm),
        theirs: print,
        references: ours.keys.len(),
        left_out: ours.left_out.len(),
        ours: ours.bibtex,
        revision: revision.to_owned(),
    })
}

/// Write Ibis's version over a file someone changed, exactly as compared,
/// after a copy of theirs is safe next to it. The copy's path comes back.
pub(crate) fn replace(file: &Path, confirm: &Fingerprint) -> Result<PathBuf, EngineError> {
    let unwritable = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let changed = outcome(file)
        .and_then(|outcome| outcome.changed)
        .filter(|changed| changed.changes.confirm == *confirm)
        .ok_or_else(changed_since)?;
    let theirs = read(file).map_err(|_| unwritable())?;
    if Fingerprint::of_bytes(&theirs) != changed.theirs {
        lock().done = None;
        return Err(changed_since());
    }
    let copy = copy_beside(file, &theirs).map_err(|_| unwritable())?;
    if let Err(error) = replace_exactly(file, &theirs, changed.ours.as_bytes()) {
        let _ = std::fs::remove_file(&copy);
        lock().done = None;
        return Err(error);
    }
    let mut keeper = lock();
    keeper.done = None;
    keeper.outcomes.insert(
        file.to_owned(),
        Outcome {
            at: SystemTime::now(),
            references: changed.references,
            left_out: changed.left_out,
            error: None,
            changed: None,
        },
    );
    Ok(copy)
}

/// A copy next to `file` under the first free name; never over another file.
fn copy_beside(file: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind, Write};
    let stem = file
        .file_stem()
        .ok_or(ErrorKind::InvalidInput)?
        .to_string_lossy()
        .into_owned();
    for number in 1..1000 {
        let copy = file.with_file_name(format!("{stem} (changed {number}).bib"));
        let mut new = match std::fs::File::create_new(&copy) {
            Err(failure) if failure.kind() == ErrorKind::AlreadyExists => continue,
            new => new?,
        };
        if let Err(failure) = new.write_all(bytes).and_then(|()| new.sync_all()) {
            drop(new);
            let _ = std::fs::remove_file(&copy);
            return Err(failure);
        }
        return Ok(copy);
    }
    Err(Error::from(ErrorKind::AlreadyExists))
}

/// How the last write to `file` in this process went.
pub fn outcome(file: &Path) -> Option<Outcome> {
    lock().outcomes.get(file).cloned()
}

/// When Ibis wrote `file`, as an earlier run of it may have.
pub(crate) fn written(file: &Path) -> Option<SystemTime> {
    let file = file.to_owned();
    ibis_sources::inspect_io(move || {
        let bytes = std::fs::read(&file).ok()?;
        (!bytes.is_empty() && owner(&bytes) == Owner::Ibis).then(|| file.metadata().ok()?.modified().ok())?
    })
    .flatten()
}

/// Whether Ibis may keep `file`: an absolute `.bib` path in a folder that
/// exists, either new or a file Ibis wrote. One changed since is reviewed
/// before it is written. The path comes back as kept.
pub fn accepts(file: &Path) -> Result<PathBuf, EngineError> {
    let bib = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bib"));
    if !bib {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat));
    }
    let path = keep_path(file)?;
    let candidate = path.clone();
    let ours = ibis_sources::inspect_io(move || match std::fs::read(&candidate) {
        Ok(bytes) => owner(&bytes) != Owner::Other,
        Err(failure) => failure.kind() == std::io::ErrorKind::NotFound,
    })
    .ok_or(ErrorCode::SourceUnavailable)?;
    if !ours {
        return Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::DestinationExists,
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_bib_or_one_ibis_wrote_is_accepted() {
        let folder = tempfile::tempdir().unwrap();
        let new = folder.path().join("library.bib");
        assert!(accepts(&new).is_ok());
        assert_eq!(
            accepts(&folder.path().join("library.json")).unwrap_err().reason,
            Some(ErrorReason::UnknownFormat)
        );
        assert!(accepts(Path::new("relative.bib")).is_err());
        let hand = folder.path().join("hand.bib");
        std::fs::write(&hand, "@book{invented, title={Invented}}\n").unwrap();
        assert_eq!(accepts(&hand).unwrap_err().reason, Some(ErrorReason::DestinationExists));
        let ours = folder.path().join("ours.bib");
        std::fs::write(&ours, crate::service::bibfile::BIB_MARKER).unwrap();
        assert!(accepts(&ours).is_ok());
    }

    /// The keeper belongs to the whole process, so this is one test: the person's
    /// change is noticed though the library is the same, shown, and replaced
    /// through Settings only as shown, with a copy of theirs left beside it.
    #[test]
    fn a_changed_file_is_noticed_shown_and_replaced_only_as_shown() {
        use ibis_core::contract::settings::SettingsChangeRequest;
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("refs.bib");
        std::fs::write(
            &library,
            "@book{delta,title={Invented Delta},year={2020}}\n@book{river,title={Invented River},year={2021}}\n",
        )
        .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine
            .dispatch(
                crate::Method::Libraries,
                &serde_json::json!({"action":"open-file","path":library}),
                &Cancellation::default(),
            )
            .unwrap();
        let file = accepts(&folder.path().join("kept.bib")).unwrap();
        let look_from = |looked| {
            run(Job {
                engine: engine.clone(),
                file: file.clone(),
                revision: "one".into(),
                looked,
            });
            outcome(&file).unwrap()
        };
        let look = || look_from(SystemTime::now());
        assert_eq!(look().references, 2);
        let ours = std::fs::read_to_string(&file).unwrap();
        // Ibis on another computer writes it after this one last read its library.
        let earlier = SystemTime::now() - Duration::from_secs(5);
        std::fs::write(&file, "").unwrap();
        look_from(earlier);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
        assert_eq!(look().references, 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ours);
        let theirs = format!(
            "{}\n@book{{lake,\n  title = {{Invented Lake}}\n}}\n% a note to myself\n",
            ours.replace("Invented Delta", "Corrected Delta")
        );
        std::fs::write(&file, &theirs).unwrap();
        let seen = look();
        assert_eq!(seen.error.unwrap().reason, Some(ErrorReason::DestinationChanged));
        let changes = seen.changed.unwrap().changes;
        let keys: Vec<_> = changes.entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys, ["delta", "lake"]);

        let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
        let change = |request| crate::settings::native::change_settings(request, &owner, None, |_, _| unreachable!());
        change(SettingsChangeRequest::KeepBib {
            file: Some(file.to_string_lossy().into_owned()),
        })
        .unwrap();
        let replace = || {
            change(SettingsChangeRequest::ReplaceKeptBib {
                confirm: changes.confirm.clone(),
            })
        };
        // Changed again since it was shown: nothing moves and no copy is left.
        std::fs::write(&file, format!("{theirs}\n")).unwrap();
        assert_eq!(
            replace().map(drop).unwrap_err().reason,
            Some(ErrorReason::DestinationChanged)
        );
        let first = folder.path().join("kept (changed 1).bib");
        assert!(!first.exists());
        std::fs::write(&file, &theirs).unwrap();
        std::fs::write(&first, "mine").unwrap();
        replace().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ours);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "mine");
        let copy = std::fs::read_to_string(folder.path().join("kept (changed 2).bib")).unwrap();
        assert_eq!(copy, theirs);
        let done = outcome(&file).unwrap();
        assert_eq!((done.references, done.error), (2, None));
    }

    /// Someone moved the file and left a link. Its look offers no Replace, which
    /// would swap the link and leave the file they use as it was.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_that_became_a_link_is_left_alone() {
        let folder = crate::test_support::scratch().unwrap();
        let library = folder.path().join("library.bib");
        std::fs::write(&library, "@book{delta, title = {Invented Delta}}\n").unwrap();
        let engine = Engine::new().unwrap();
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let (file, moved) = (folder.path().join("kept.bib"), folder.path().join("moved.bib"));
        write(&engine, &file);
        let theirs = std::fs::read_to_string(&file)
            .unwrap()
            .replace("Delta", "Corrected Delta");
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&moved, &theirs).unwrap();
        std::os::unix::fs::symlink(&moved, &file).unwrap();
        let seen = write(&engine, &file);
        assert_eq!(seen.error.unwrap().reason, Some(ErrorReason::DestinationExists));
        assert!(seen.changed.is_none());
        assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), theirs);
    }

    #[test]
    fn only_the_newest_look_at_a_library_may_write() {
        let mut keeper = Keeper::default();
        let file = Path::new("kept.bib");
        let second = Duration::from_secs(1);
        let now = SystemTime::now() - 10 * second;
        assert!(keeper.newest(file, "zotero", now));
        assert!(!keeper.newest(file, "zotero", now - second));
        assert!(keeper.newest(file, "zotero", now + second));
        // Another library, read earlier, and back again.
        assert!(keeper.newest(file, "other", now - second));
        assert!(!keeper.newest(file, "zotero", now));
        // A clock that was ahead must not stop every later write.
        assert!(keeper.newest(file, "zotero", now + 3600 * second));
        assert!(keeper.newest(file, "zotero", now));
    }

    #[test]
    fn references_from_a_library_file_that_changed_since_are_not_written() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("refs.bib");
        std::fs::write(&library, "@book{delta,title={Invented Delta}}\n").unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let job = Job {
            engine,
            file: folder.path().join("kept.bib"),
            revision: "one".into(),
            looked: SystemTime::now(),
        };
        assert!(!job.outdated(None));
        std::fs::write(&library, "@book{delta,title={Corrected Delta}}\n").unwrap();
        assert!(job.outdated(None));
    }
}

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
//! first looks at their source again. The same goes for a file that changes
//! while its next version is composed.
//!
//! Several windows of one Ibis hold references, each read at its own time. One
//! worker writes for all of them, and it decides at the last moment, under the
//! file's lock: only the library Settings choose then, only as its files are
//! now, and never from an earlier look at the source than the one last written.
use crate::logbook::output;
use crate::service::bibfile::{Destination, ExportBibRequest, Owner, keep_path, owner, plain};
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

impl Outcome {
    fn new() -> Self {
        Self {
            at: SystemTime::now(),
            references: 0,
            left_out: 0,
            error: None,
            changed: None,
        }
    }

    fn failed(error: EngineError) -> Self {
        Self {
            error: Some(error),
            ..Self::new()
        }
    }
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
    /// When the look at the source behind that write began.
    looked: SystemTime,
    /// The file is newer than this look at the source, so a later one decides.
    outdated: Option<SystemTime>,
}

type Stamp = (u64, SystemTime);

fn stamp(file: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(file).ok()?;
    Some((file.len(), file.modified().ok()?))
}

impl Done {
    fn covers(&self, job: &Job) -> bool {
        self.file == job.file
            && self.revision == job.revision
            && Instant::now() < self.due
            && self.outdated.is_none_or(|outdated| job.looked <= outdated)
    }

    /// Another window looked at the source later, and wrote what it found.
    fn newer_than(&self, job: &Job) -> bool {
        self.file == job.file && self.left.is_some() && self.revision != job.revision && self.looked > job.looked
    }
}

/// Whether Settings still choose the window's library and the kept file.
pub(crate) type Chosen = Box<dyn Fn() -> bool + Send>;

struct Job {
    engine: Engine,
    file: PathBuf,
    revision: String,
    /// When the look at the source that these references come from began.
    looked: SystemTime,
    chosen: Chosen,
}

/// Why nothing was written.
enum Stale {
    /// The window's references are no longer the ones to keep.
    Library,
    /// The file may be newer than the look at the source.
    File,
}

impl Job {
    /// Whether these references are the ones to keep: asked before they are
    /// composed, and again right before the file is replaced.
    fn stands(&self) -> bool {
        (self.chosen)()
            && self
                .engine
                .snapshot()
                .is_ok_and(|shown| shown.fingerprints().full.as_str() == self.revision)
            && self.engine.reads_current_files()
            && !lock().done.as_ref().is_some_and(|done| done.newer_than(self))
    }

    /// Whether the file may hold more than these references: Ibis on another
    /// computer wrote it since this one did, or it changed after the look at
    /// the source. A time still to come is a wrong clock and says nothing.
    fn outdated(&self, left: Option<Stamp>, destination: &Destination) -> bool {
        stamp(&self.file).is_some_and(|now| {
            left != Some(now)
                && (left.is_some() && destination.changed().is_none()
                    || now.1 > self.looked && now.1 <= SystemTime::now())
        })
    }
}

#[derive(Default)]
struct Keeper {
    done: Option<Done>,
    running: bool,
    /// What each window shows now, the newest last.
    waiting: Vec<Job>,
    outcomes: BTreeMap<PathBuf, Outcome>,
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper {
    done: None,
    running: false,
    waiting: Vec::new(),
    outcomes: BTreeMap::new(),
});

fn lock() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep `file` current with `engine`'s libraries, whose source was last looked
/// at then: a cheap comparison when nothing changed, otherwise a write in the
/// background, if they still are the ones to keep when it comes to that.
pub(crate) fn check(engine: &Engine, file: &Path, looked: SystemTime, chosen: Chosen) {
    let Ok(snapshot) = engine.snapshot() else { return };
    let job = Job {
        engine: engine.clone(),
        file: file.to_owned(),
        revision: snapshot.fingerprints().full.as_str().to_owned(),
        looked,
        chosen,
    };
    let mut keeper = lock();
    // While a write runs, only the worker knows what the file will hold.
    if !keeper.running && keeper.done.as_ref().is_some_and(|done| done.covers(&job)) {
        return;
    }
    keeper.waiting.retain(|other| !other.engine.is_same(engine));
    keeper.waiting.push(job);
    if std::mem::replace(&mut keeper.running, true) {
        return;
    }
    drop(keeper);
    if std::thread::Builder::new()
        .name("ibis-kept-bib".into())
        .spawn(run)
        .is_err()
    {
        lock().running = false;
    }
}

fn run() {
    loop {
        let mut keeper = lock();
        let Some(job) = keeper.waiting.pop() else {
            keeper.running = false;
            return;
        };
        let covered = keeper.done.as_ref().is_some_and(|done| done.covers(&job));
        drop(keeper);
        if !covered {
            keep(job);
        }
    }
}

fn keep(job: Job) {
    let (left, same) = lock()
        .done
        .as_ref()
        .filter(|done| done.file == job.file)
        .map_or((None, false), |done| (done.left, done.revision == job.revision));
    let settled = same && left.is_some() && left == stamp(&job.file);
    let (left, outdated, fresh) = if settled {
        (left, None, None)
    } else {
        match attempt(&job, left) {
            Ok((outcome, left)) => (left, None, Some(outcome)),
            Err(Stale::File) => (None, Some(job.looked), None),
            Err(Stale::Library) => return,
        }
    };
    let mut keeper = lock();
    keeper.done = Some(Done {
        file: job.file.clone(),
        revision: job.revision,
        due: Instant::now() + AGAIN,
        left,
        looked: job.looked,
        outdated,
    });
    if let Some(outcome) = fresh {
        keeper.outcomes.insert(job.file, outcome);
    }
}

/// Write every reference in the open libraries to `file` now.
pub fn write(engine: &Engine, file: &Path) -> Outcome {
    let written = engine.snapshot().and_then(|shown| {
        let job = Job {
            engine: engine.clone(),
            file: keep_path(file)?,
            revision: shown.fingerprints().full.as_str().to_owned(),
            looked: SystemTime::now(),
            chosen: Box::new(|| true),
        };
        attempt(&job, None).map_err(|_| changed_since())
    });
    written.map_or_else(Outcome::failed, |(outcome, _)| outcome)
}

/// Compose the libraries and replace the file, if it still is as it was before
/// that. With the outcome comes the file's time, when this write is what it holds.
fn attempt(job: &Job, left: Option<Stamp>) -> Result<(Outcome, Option<Stamp>), Stale> {
    if !job.stands() {
        return Err(Stale::Library);
    }
    let Job { engine, file, .. } = job;
    // The library a person writes in is never replaced by a copy of itself.
    if engine.reads_from(file) {
        let refused = EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists);
        return Ok((Outcome::failed(refused), None));
    }
    // The contents first: a change after this look at the time is found by the write.
    let mut destination = match Destination::read(file) {
        Ok(destination) => destination,
        Err(error) => return Ok((Outcome::failed(error), None)),
    };
    if job.outdated(left, &destination) {
        return Err(Stale::File);
    }
    let request = ExportBibRequest {
        items: Vec::new(),
        document: None,
        library: true,
        destination: Some(file.clone()),
        dialect: None,
        exporter: None,
    };
    if let Some(theirs) = destination.changed() {
        let before = outcome(file).and_then(|outcome| outcome.changed);
        // Without Ibis's own version there is nothing to choose between.
        let compared = compare(engine, file, theirs, &job.revision, &request, before);
        let outcome = compared.map_or_else(Outcome::failed, |changed| Outcome {
            changed: Some(changed),
            ..Outcome::failed(changed_since())
        });
        return Ok((outcome, None));
    }
    let stood = std::cell::Cell::new(true);
    let written = engine
        .compose_bib(&request, &Cancellation::default())
        .and_then(|composed| {
            destination.write(composed.value.bibtex.as_bytes(), engine.settings_path(), || {
                stood.set(job.stands());
                stood.get()
            })?;
            Ok(composed.value)
        });
    match written {
        Ok(composed) => {
            let outcome = Outcome {
                references: composed.keys.len(),
                left_out: composed.left_out.len(),
                ..Outcome::new()
            };
            Ok((outcome, stamp(file).filter(|_| !destination.moved_on())))
        }
        Err(_) if !stood.get() => Err(Stale::Library),
        Err(_) if destination.moved_on() => Err(Stale::File),
        Err(error) => Ok((Outcome::failed(error), None)),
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
pub(crate) fn replace(settings: &Path, file: &Path, confirm: &Fingerprint) -> Result<PathBuf, EngineError> {
    let unwritable = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let changed = outcome(file)
        .and_then(|outcome| outcome.changed)
        .filter(|changed| changed.changes.confirm == *confirm)
        .ok_or_else(changed_since)?;
    let mut destination = Destination::read(file).map_err(|_| unwritable())?;
    let theirs = destination
        .changed()
        .filter(|theirs| Fingerprint::of_bytes(theirs) == changed.theirs);
    let Some(theirs) = theirs else {
        lock().done = None;
        return Err(changed_since());
    };
    let copy = copy_beside(settings, file, theirs).map_err(|_| unwritable())?;
    // Once published, the copy may already have been edited or replaced.
    // Never remove it by name, even when the original changed too.
    if let Err(error) = place_with_copy(
        &mut destination,
        settings,
        changed.ours.as_bytes(),
        &copy,
        &changed.theirs,
    ) {
        lock().done = None;
        return Err(error);
    }
    let mut keeper = lock();
    keeper.done = None;
    keeper.outcomes.insert(
        file.to_owned(),
        Outcome {
            references: changed.references,
            left_out: changed.left_out,
            ..Outcome::new()
        },
    );
    Ok(copy)
}

/// Recheck the saved edits under the same lock as the original, after staging.
fn place_with_copy(
    destination: &mut Destination,
    settings: &Path,
    bytes: &[u8],
    copy: &Path,
    expected: &Fingerprint,
) -> Result<(), EngineError> {
    let intact = || {
        Destination::read(copy).is_ok_and(|saved| {
            saved
                .changed()
                .is_some_and(|text| &Fingerprint::of_bytes(text) == expected)
        })
    };
    destination.place(bytes, Some(settings), intact).map_err(|error| {
        if error.code == ErrorCode::Cancelled {
            changed_since()
        } else {
            error
        }
    })
}

/// A private copy next to `file` under the first free name, never over another file.
fn copy_beside(settings: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    let stem = file
        .file_stem()
        .ok_or(ErrorKind::InvalidInput)?
        .to_string_lossy()
        .into_owned();
    let files = crate::write::Proposals::beside(settings)
        .lock()
        .map_err(|_| ErrorKind::Other)?;
    for number in 1..1000 {
        let copy = file.with_file_name(format!("{stem} (changed {number}).bib"));
        // Avoid writing another full copy for each occupied name.
        if copy.symlink_metadata().is_ok() {
            continue;
        }
        let step = output::step(&copy, None, bytes, true);
        let input = output::input(file, Some(bytes));
        match output::save(&files, "copy-before-export", vec![step], &[input], &|| Ok(())) {
            Ok(()) => return Ok(copy),
            Err(_) if copy.symlink_metadata().is_ok() => continue,
            Err(_) => return Err(ErrorKind::Other.into()),
        }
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

    fn job(engine: &Engine, file: &Path, looked: SystemTime) -> Job {
        Job {
            engine: engine.clone(),
            file: file.to_owned(),
            revision: engine.snapshot().unwrap().fingerprints().full.as_str().to_owned(),
            looked,
            chosen: Box::new(|| true),
        }
    }

    #[test]
    fn the_keeper_updates_an_export_through_the_same_folder_alias() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("refs.bib");
        std::fs::create_dir(folder.path().join("drafts")).unwrap();
        let file = folder.path().join("drafts/../kept.bib");
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        let open = |text| {
            std::fs::write(&library, text).unwrap();
            engine.open_file(&library, &cancel).unwrap();
        };
        let first = "@book{lake,title={Invented Lake}}\n";
        open(first);
        engine
            .dispatch(
                crate::Method::ExportBib,
                &serde_json::json!({"library":true,"destination":file}),
                &cancel,
            )
            .unwrap();
        open(&format!("{first}@book{{river,title={{Invented River}}}}\n"));
        let kept = write(&engine, &file);
        assert_eq!((kept.references, kept.error), (2, None));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("river"));
        let new = file.with_file_name("new.bib");
        assert_eq!(write(&engine, &new).references, 2);
        assert_eq!(std::fs::read_to_string(new).unwrap(), text);
        let edited = text + "% my note\n";
        std::fs::write(&file, &edited).unwrap();
        assert_eq!(
            write(&engine, &file).error.unwrap().reason,
            Some(ErrorReason::DestinationChanged)
        );
        assert_eq!(std::fs::read_to_string(file).unwrap(), edited);
    }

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

    #[test]
    fn a_library_is_never_replaced_by_a_copy_of_itself() {
        let folder = tempfile::tempdir().unwrap();
        // One Ibis wrote once and the person now writes in, named another way.
        let library = folder.path().join("ours.bib");
        let marker = crate::service::bibfile::BIB_MARKER;
        std::fs::write(&library, format!("{marker}@book{{,title={{Invented Delta}}}}\n")).unwrap();
        let before = std::fs::read(&library).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let named = folder.path().join(".").join("ours.bib");
        let error = write(&engine, &named).error.unwrap();
        assert_eq!(error.reason, Some(ErrorReason::DestinationExists));
        assert_eq!(std::fs::read(&library).unwrap(), before);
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
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(folder.path().join("settings.json"));
        engine
            .dispatch(
                crate::Method::Libraries,
                &serde_json::json!({"action":"open-file","path":library}),
                &Cancellation::default(),
            )
            .unwrap();
        let file = accepts(&folder.path().join("kept.bib")).unwrap();
        let look_from = |looked| {
            keep(job(&engine, &file, looked));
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
        // A synced folder keeps the time the other computer wrote it at.
        std::fs::write(&file, "").unwrap();
        let synced = std::fs::File::options().write(true).open(&file).unwrap();
        synced.set_modified(earlier).unwrap();
        drop(synced);
        look();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
        look();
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
        change(SettingsChangeRequest::Enter {
            entry: ibis_core::contract::settings::SettingsEntry::KeptBib {},
            text: Some(file.to_string_lossy().into_owned()),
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

    #[cfg(unix)]
    #[test]
    fn a_long_backup_name_needs_no_room_for_a_temporary_suffix() {
        let folder = crate::test_support::scratch().unwrap();
        let stem = "a".repeat(235);
        let file = folder.path().join(format!("{stem}.bib"));
        let theirs = format!("{}% keep this note\n", crate::service::bibfile::BIB_MARKER);
        std::fs::write(&file, &theirs).unwrap();
        let copy = copy_beside(&folder.path().join("settings.json"), &file, theirs.as_bytes()).unwrap();
        assert_eq!(copy, folder.path().join(format!("{stem} (changed 1).bib")));
        place_with_copy(
            &mut Destination::read(&file).unwrap(),
            &folder.path().join("settings.json"),
            b"new",
            &copy,
            &Fingerprint::of_bytes(theirs.as_bytes()),
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), theirs);
    }

    #[test]
    fn a_changed_or_missing_copy_stops_replacement_and_keeps_both_edits() {
        let folder = crate::test_support::scratch().unwrap();
        let settings = folder.path().join("settings.json");
        let file = folder.path().join("kept.bib");
        let theirs = format!("{}% my edit\n", crate::service::bibfile::BIB_MARKER);
        let expected = Fingerprint::of_bytes(theirs.as_bytes());
        std::fs::write(&file, &theirs).unwrap();
        let mut destination = Destination::read(&file).unwrap();
        std::fs::create_dir(folder.path().join("kept (changed 1).bib")).unwrap();
        let copy = copy_beside(&folder.path().join("settings.json"), &file, theirs.as_bytes()).unwrap();
        assert_eq!(copy, folder.path().join("kept (changed 2).bib"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(copy.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        let mut attempt = || {
            let error = place_with_copy(&mut destination, &settings, b"new", &copy, &expected).unwrap_err();
            assert_eq!(error.reason, Some(ErrorReason::DestinationChanged));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        };
        std::fs::write(&copy, "a later edit").unwrap();
        attempt();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "a later edit");
        std::fs::remove_file(&copy).unwrap();
        attempt();
        assert!(!copy.exists());
    }

    /// Someone moved the file and left a link. Its look offers no Replace, which
    /// would swap the link and leave the file they use as it was.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_that_became_a_link_is_left_alone() {
        let folder = crate::test_support::scratch().unwrap();
        let library = folder.path().join("library.bib");
        std::fs::write(&library, "@book{delta, title = {Invented Delta}}\n").unwrap();
        let engine = Engine::new()
            .unwrap()
            .with_online_settings(folder.path().join("settings.json"));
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
    fn references_from_a_library_file_that_changed_since_are_not_written() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("refs.bib");
        std::fs::write(&library, "@book{delta,title={Invented Delta}}\n").unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let job = job(&engine, &folder.path().join("kept.bib"), SystemTime::now());
        assert!(job.stands());
        std::fs::write(&library, "@book{delta,title={Corrected Delta}}\n").unwrap();
        assert!(!job.stands());
    }
}

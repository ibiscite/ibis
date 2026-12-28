//! One queue owns every settings operation and every outside-edit report.
use ibis_core::contract::Fingerprint as CopyFingerprint;
use ibis_os::sync::MutexExt;
use ibis_os::sync::attempt;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Loaded, Settings, SettingsError};
use crate::settings;

type Work = Box<dyn FnOnce(&Path, u64) -> Completion + Send>;
type Reply = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct Completion {
    written: Vec<Commit>,
    publish: Option<Box<dyn FnOnce() -> Reply + Send>>,
}
struct Job {
    receipt: u64,
    work: Work,
}
struct Queue {
    sender: Option<Sender<Job>>,
    next: u64,
}
type Edited = Arc<dyn Fn(u64, Loaded) + Send + Sync>;
type Published = Arc<dyn Fn(&Loaded) + Send + Sync>;
#[derive(Default)]
struct WatchState {
    edited: Option<Edited>,
    watcher: Option<notify::RecommendedWatcher>,
    /// Looks at the files when the system can't report every change to them.
    poll: Option<crate::picker::watches::Poll>,
    /// The file as the queue last saw it; see [`Owner::view`].
    view: Option<Arc<Loaded>>,
    published: Option<Published>,
    changes: Arc<crate::picker::watches::Changes>,
    events: crate::events::Feed,
}
fn publish(path: &Path, watch: &Mutex<WatchState>) {
    let view = Arc::new(settings::load_at_once(path));
    crate::service::observe_library(path, &view);
    let published = {
        let mut state = watch.recover_lock();
        if state.view.as_ref().is_some_and(|old| {
            old.settings == view.settings
                && old.primary_read == view.primary_read
                && old.from_backup == view.from_backup
                && old.problem.as_ref().map(ToString::to_string) == view.problem.as_ref().map(ToString::to_string)
        }) {
            return;
        }
        state.changes.settings.advance();
        if state.view.as_ref().is_none_or(|old| {
            old.settings.portable.library != view.settings.portable.library
                || old.settings.device.zotero_profile != view.settings.device.zotero_profile
                || old.problem.is_some() != view.problem.is_some()
        }) {
            state.changes.libraries.advance();
        }
        state.view = Some(Arc::clone(&view));
        state.events.publish(ibis_core::contract::events::Event::Settings {
            preferences: settings::native::preferences(&view.settings.portable),
            pause_ai: view.settings.device.pause_ai,
            readable: view.problem.is_none(),
        });
        state.published.clone()
    };
    // Outside the lock: a listener may read the view again.
    if let Some(published) = published {
        published(&view);
    }
}

/// Bytes are bounded and regular-file checked, including fingerprints.
#[derive(PartialEq, Eq)]
enum Fingerprint {
    Bytes(Vec<u8>),
    Failed(std::io::ErrorKind),
}
fn fingerprint(path: &Path) -> Fingerprint {
    match settings::read_regular_bytes(path) {
        Ok(bytes) => Fingerprint::Bytes(bytes),
        Err(error) => Fingerprint::Failed(error.kind()),
    }
}

// Keep each successful write's input as well as its output: an editor may have
// changed the input after the turn's initial observation. Replay in order so
// several transactions in one turn do not report each other's writes as edits.
struct Commit {
    before: settings::Snapshot,
    bytes: Vec<u8>,
}
thread_local! { static COMMITTED: RefCell<Option<Vec<Commit>>> = const { RefCell::new(None) }; }
thread_local! { static WRITING: RefCell<Option<Arc<AtomicU64>>> = const { RefCell::new(None) }; }
pub(super) fn committed(before: settings::Snapshot, bytes: Vec<u8>) {
    COMMITTED.with(|slot| {
        if let Some(written) = slot.borrow_mut().as_mut() {
            written.push(Commit { before, bytes });
        }
    });
}
/// A durable write in this turn. Turns waiting behind it keep waiting while it
/// runs, however slow the disk is: the write is progress, not a stall.
pub(super) fn writing<T>(write: impl FnOnce() -> T) -> T {
    struct Done(Option<Arc<AtomicU64>>);
    impl Drop for Done {
        fn drop(&mut self) {
            if let Some(writes) = &self.0 {
                writes.fetch_add(1, Ordering::Release);
            }
        }
    }
    let done = Done(WRITING.with(|slot| slot.borrow().clone()));
    if let Some(writes) = &done.0 {
        writes.fetch_add(1, Ordering::Release);
    }
    write()
}
fn tracking<T>(writes: &Arc<AtomicU64>, work: impl FnOnce() -> T) -> (T, Vec<Commit>) {
    struct Restore(Option<Vec<Commit>>, Option<Arc<AtomicU64>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            COMMITTED.with(|slot| {
                slot.replace(self.0.take());
            });
            WRITING.with(|slot| {
                slot.replace(self.1.take());
            });
        }
    }
    let restore = Restore(
        COMMITTED.with(|slot| slot.replace(Some(Vec::new()))),
        WRITING.with(|slot| slot.replace(Some(Arc::clone(writes)))),
    );
    let result = work();
    let written = COMMITTED.with(|slot| slot.borrow_mut().as_mut().map(std::mem::take).unwrap_or_default());
    drop(restore);
    (result, written)
}

/// Owns one settings file. Queue receipts also order native and UI effects.
pub struct Owner {
    path: PathBuf,
    jobs: Arc<Mutex<Queue>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    watch: Arc<Mutex<WatchState>>,
    /// Durable writes' starts and ends, so odd while one runs; see [`writing`].
    writes: Arc<AtomicU64>,
    reset: Mutex<Option<Reset>>,
    /// What Welcome's Recommended switch turned on, so off puts it back.
    pub(super) recommended: Mutex<Option<Recommended>>,
    pub(crate) updates: crate::updates::Scheduler,
    pub(crate) additions: crate::additions::Additions,
    pub(crate) quotes: Mutex<crate::preview::offers::Offers>,
    /// How often each new document's own library was offered since Ibis started.
    documents_offered: Mutex<BTreeMap<CopyFingerprint, u8>>,
}

/// Someone who cites from Zotero may leave a document's own `.bib` alone, and
/// is not asked at every summon.
const DOCUMENT_OFFERS: u8 = 3;

/// How long an Undo receipt shows, as docs/patterns.md sets it for every
/// system. Each app pauses it while the pointer or focus is on it.
pub(super) const RESET_UNDO_SECONDS: u32 = 6;
/// How long Undo still works: past the receipt, so one paused on hover or
/// pressed late still undoes, while the settings are unchanged since.
const UNDO_WORKS_SECONDS: u64 = 60;

pub(super) struct Recommended {
    pub turned_on: Vec<ibis_core::contract::settings::Preference>,
    /// Open at Login before the switch.
    pub login: bool,
}

struct Reset {
    token: u64,
    /// Until when Undo works.
    until: std::time::Instant,
    /// Until when a read shows the receipt again.
    shown_until: std::time::Instant,
    change: UndoableSettings,
}

enum UndoableSettings {
    Reset(Box<Resettable>),
    Import {
        before: Box<settings::Portable>,
        after: Box<settings::Portable>,
        /// For a backup folder copy: the copy this computer had seen before
        /// applying it, so Undo offers the copy again.
        seen: Option<FolderSeen>,
    },
    Edit {
        before: Box<Settings>,
        after: Box<Settings>,
        message: &'static str,
    },
    Library {
        before: Box<LibraryChoice>,
        after: Box<LibraryChoice>,
    },
}

struct FolderSeen {
    folder: Option<String>,
    before: Option<CopyFingerprint>,
    after: CopyFingerprint,
}

impl FolderSeen {
    fn matches(&self, settings: &Settings) -> bool {
        settings.device.backup_folder == self.folder && settings.device.backup_seen.as_ref() == Some(&self.after)
    }
}

pub(crate) const LIBRARY_SWITCHED: &str = "settings-library-switched";

/// The picker's share of a library change's receipt.
#[derive(Clone, Copy)]
pub(crate) struct LibraryUndo {
    pub token: u64,
    pub shown_until: std::time::Instant,
    /// The Undo key works past the receipt, as for any receipt.
    pub until: std::time::Instant,
}

#[derive(PartialEq)]
struct LibraryChoice {
    library: Option<settings::LibrarySetting>,
    search_library: Option<bool>,
}

impl From<&settings::Portable> for LibraryChoice {
    fn from(portable: &settings::Portable) -> Self {
        Self {
            library: portable.library.clone(),
            search_library: portable.search_library,
        }
    }
}

impl Reset {
    fn new(change: UndoableSettings) -> Self {
        static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
        let now = std::time::Instant::now();
        Self {
            token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
            until: now + Duration::from_secs(UNDO_WORKS_SECONDS),
            shown_until: now + Duration::from_secs(u64::from(RESET_UNDO_SECONDS)),
            change,
        }
    }

    /// What a read of `settings` says of this change while it is shown and still the current one.
    fn receipt(&self, settings: &Settings) -> Option<(u64, u32, &'static str)> {
        let message = match &self.change {
            UndoableSettings::Import { after, seen, .. }
                if &settings.portable == after.as_ref() && seen.as_ref().is_none_or(|seen| seen.matches(settings)) =>
            {
                "settings-import-done"
            }
            UndoableSettings::Edit { after, message, .. } if settings == after.as_ref() => message,
            UndoableSettings::Library { after, .. } if &LibraryChoice::from(&settings.portable) == after.as_ref() => {
                LIBRARY_SWITCHED
            }
            _ => return None,
        };
        let left = self.shown_until.checked_duration_since(std::time::Instant::now())?;
        let seconds = u32::try_from(left.as_secs()).ok()? + u32::from(left.subsec_nanos() > 0);
        (seconds > 0).then_some((self.token, seconds, message))
    }
}

/// The choices reset in Settings. Library selection and device capabilities
/// live outside this snapshot so Undo can coexist with other engine activity.
#[derive(Clone, Default, PartialEq)]
struct Resettable {
    portable: settings::Portable,
    app_outputs: Vec<settings::AppOutput>,
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Resettable {
    fn replace(self, saved: &mut Settings) -> Self {
        let library = saved.portable.library.take();
        let prior = Self {
            portable: std::mem::replace(&mut saved.portable, self.portable),
            app_outputs: std::mem::replace(&mut saved.device.app_outputs, self.app_outputs),
            unknown: std::mem::replace(&mut saved.unknown, self.unknown),
        };
        saved.portable.library = library;
        prior
    }
}

/// Dropping this guard or closing its owner stops native watching.
pub struct Watching {
    state: Arc<Mutex<WatchState>>,
}
impl Drop for Watching {
    fn drop(&mut self) {
        let mut state = self.state.recover_lock();
        state.edited = None;
        state.watcher = None;
        state.poll = None;
    }
}
/// A queued turn's start, waited for within the limits; see [`Owner::in_turn`].
struct Turn {
    start: Receiver<()>,
    writes: Arc<AtomicU64>,
    queued_at: Instant,
    seen: u64,
}
impl Turn {
    /// Call right after queueing: the limits count from here.
    fn queued(start: Receiver<()>, writes: &Arc<AtomicU64>) -> Self {
        Turn {
            start,
            writes: Arc::clone(writes),
            queued_at: Instant::now(),
            seen: writes.load(Ordering::Acquire),
        }
    }
    /// Wait until the turn starts. One that has not started within
    /// [`TURN_LIMIT`], as behind a read that stopped responding, fails. It
    /// still waits while a turn before it is writing to a slow disk or finished
    /// a write since the last check, up to [`WAIT_LIMIT`] from queueing in all.
    fn started(&mut self) -> Result<(), SettingsError> {
        loop {
            let left = WAIT_LIMIT.saturating_sub(self.queued_at.elapsed());
            match self.start.recv_timeout(TURN_LIMIT.min(left)) {
                Ok(()) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let writes = self.writes.load(Ordering::Acquire);
                    if self.queued_at.elapsed() >= WAIT_LIMIT || (writes.is_multiple_of(2) && writes == self.seen) {
                        return Err(busy());
                    }
                    self.seen = writes;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(closed()),
            }
        }
    }
}

const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const ABANDONED: u8 = 2;

#[must_use = "a change's outcome says whether it was saved"]
pub struct Pending<T> {
    outcome: Receiver<T>,
    turn: Turn,
    claim: Arc<AtomicU8>,
}
/// What [`Pending::wait`] learned within the limit.
#[must_use = "a change still running has not been saved yet"]
pub enum Waited<T> {
    /// The change ran to the end; `T` says whether it was saved.
    Done(T),
    /// Nothing more comes of the change: settings are closing or its turn did
    /// not start within the limits every settings turn has, so it never runs,
    /// or it stopped without an outcome. Nothing it would write lands later.
    NoOutcome,
    /// The change is still running at the limit, as a write to a disk that
    /// stopped answering is. It still saves or fails on its own; wait on it
    /// again to learn which.
    Running(Pending<T>),
}
impl<T> Pending<T> {
    /// The change's outcome, within [`WAIT_LIMIT`] from queueing in all, so a
    /// caller always gets an answer even when the change's own write stalls.
    /// A change refused before its turn starts never runs. Once started, it
    /// runs to the end whether or not anyone waits, so a later wait can still
    /// learn how it ended; after the limit a wait only looks and answers at
    /// once.
    pub fn wait(mut self) -> Waited<T> {
        if self.claim.load(Ordering::Acquire) == QUEUED
            && self.turn.started().is_err()
            && self
                .claim
                .compare_exchange(QUEUED, ABANDONED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return Waited::NoOutcome;
        }
        let left = WAIT_LIMIT.saturating_sub(self.turn.queued_at.elapsed());
        let outcome = if left.is_zero() {
            self.outcome.try_recv().map_err(|error| match error {
                mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
                mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
            })
        } else {
            self.outcome.recv_timeout(left)
        };
        match outcome {
            Ok(outcome) => Waited::Done(outcome),
            Err(mpsc::RecvTimeoutError::Timeout) => Waited::Running(self),
            Err(mpsc::RecvTimeoutError::Disconnected) => Waited::NoOutcome,
        }
    }
}

fn report(path: &Path, receipt: u64, watch: &Mutex<WatchState>, primary: std::io::Result<Vec<u8>>) {
    // Windows told of an outside edit read the view, so it shows the edit first.
    publish(path, watch);
    let edited = watch.recover_lock().edited.clone();
    if let Some(edited) = edited {
        edited(receipt, settings::load_bytes(path, primary));
    }
}

fn observe(path: &Path, receipt: u64, watch: &Mutex<WatchState>, seen: &mut Fingerprint) {
    observe_read(path, receipt, watch, seen, settings::read_regular_bytes(path));
}
fn observe_read(
    path: &Path,
    receipt: u64,
    watch: &Mutex<WatchState>,
    seen: &mut Fingerprint,
    primary: std::io::Result<Vec<u8>>,
) {
    match (&*seen, &primary) {
        (Fingerprint::Bytes(previous), Ok(bytes)) if previous == bytes => return,
        (Fingerprint::Failed(previous), Err(error)) if *previous == error.kind() => return,
        _ => {}
    }
    *seen = match &primary {
        Ok(bytes) => Fingerprint::Bytes(bytes.clone()),
        Err(error) => Fingerprint::Failed(error.kind()),
    };
    let _ = attempt(|| report(path, receipt, watch, primary));
}
fn enqueue(queue: &Mutex<Queue>, work: Work) -> Option<u64> {
    let mut queue = queue.recover_lock();
    // Leave a slot before and after each job for reports found in its turn.
    let receipt = queue.next.checked_add(4).filter(|value| *value < (1 << 53) - 1)?;
    queue.sender.as_ref()?.send(Job { receipt, work }).ok()?;
    queue.next = receipt;
    Some(receipt)
}

fn signal_edit(
    event: notify::Result<notify::Event>,
    tracked: &Mutex<BTreeSet<PathBuf>>,
    signal: &mpsc::SyncSender<()>,
) {
    if event.is_ok_and(|event| {
        // Inotify reports our own reads as opens. Treating them as edits would
        // make every fingerprint schedule another fingerprint indefinitely.
        (!matches!(event.kind, notify::EventKind::Access(_))
            || matches!(
                event.kind,
                notify::EventKind::Access(notify::event::AccessKind::Close(notify::event::AccessMode::Write))
            ))
            && (event.need_rescan() || {
                let files = tracked.recover_lock();
                event.paths.iter().any(|path| files.contains(path))
            })
    }) {
        let _ = signal.try_send(());
    }
}

impl Owner {
    /// Whether a document in front for the first time may still offer its own
    /// library. Asking counts as one offer.
    pub(crate) fn offers_document(&self, document: CopyFingerprint) -> bool {
        let mut offered = self.documents_offered.recover_lock();
        let times = offered.entry(document).or_default();
        let more = *times < DOCUMENT_OFFERS;
        *times += u8::from(more);
        more
    }

    pub fn open(path: PathBuf) -> Self {
        let (sender, jobs) = mpsc::channel::<Job>();
        let file = path.clone();
        let watch = Arc::new(Mutex::new(WatchState::default()));
        // From here on, this process knows where the projects' files are.
        settings::load(&path);
        publish(&path, &watch);
        let watching = Arc::clone(&watch);
        let mut seen = fingerprint(&path);
        let worker = std::thread::Builder::new()
            .name("ibis-settings".into())
            .spawn(move || {
                // Retry a missed copy from the latest primary, never a stale snapshot.
                let mut retry = matches!(&seen, Fingerprint::Bytes(bytes) if names_folder(bytes));
                // A fixed time, so that regular turns don't put the retry off forever.
                let mut due = None;
                loop {
                    let job = if retry {
                        let delay = if cfg!(test) {
                            Duration::from_millis(100)
                        } else {
                            Duration::from_secs(30)
                        };
                        let due_at = *due.get_or_insert_with(|| Instant::now() + delay);
                        let left = due_at.saturating_duration_since(Instant::now());
                        // Once due, the retry goes before any waiting turn.
                        let job = if left.is_zero() {
                            Err(mpsc::RecvTimeoutError::Timeout)
                        } else {
                            jobs.recv_timeout(left)
                        };
                        match job {
                            Ok(job) => job,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                retry = settings::read_regular_bytes(&file).is_ok_and(keep_in_folder);
                                due = None;
                                continue;
                            }
                        }
                    } else if let Ok(job) = jobs.recv() {
                        job
                    } else {
                        break;
                    };

                    observe(&file, job.receipt - 1, &watching, &mut seen);
                    let completed = attempt(|| (job.work)(&file, job.receipt)).unwrap_or_default();
                    if let Some(commit) = completed.written.last() {
                        retry = keep_in_folder(commit.bytes.clone());
                        due = None;
                    }
                    for commit in completed.written {
                        observe_read(
                            &file,
                            job.receipt - 1,
                            &watching,
                            &mut seen,
                            commit.before.map_err(std::io::Error::from),
                        );
                        seen = Fingerprint::Bytes(commit.bytes);
                    }
                    // Effects that run with the outcome read the saved file.
                    publish(&file, &watching);
                    let reply = completed.publish.and_then(|publish| attempt(publish).ok());
                    observe(&file, job.receipt + 1, &watching, &mut seen);
                    // Finish the whole turn before returning its outcome. The
                    // caller's next edit must not race this turn's final read.
                    if let Some(reply) = reply {
                        let _ = attempt(reply);
                    }
                }
            })
            .ok();
        Owner {
            additions: crate::additions::Additions::new(path.clone()),
            path,
            jobs: Arc::new(Mutex::new(Queue {
                sender: worker.as_ref().map(|_| sender),
                next: 0,
            })),
            worker: Mutex::new(worker),
            watch,
            writes: Arc::default(),
            reset: Mutex::default(),
            recommended: Mutex::default(),
            updates: Default::default(),
            quotes: Default::default(),
            documents_offered: Default::default(),
        }
    }

    /// Reports carry a queue receipt, allocated before the snapshot is read.
    /// Watch the settings and backup names, including their symlink targets.
    /// Without a watcher the files are looked at every few seconds, so switching the citation
    /// history off outside Ibis still clears it.
    pub fn watch(&self, edited: impl Fn(u64, Loaded) + Send + Sync + 'static) -> Option<Watching> {
        self.watch_with(edited, |folder, relevant, signal| {
            use notify::Watcher;
            let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                signal_edit(event, &relevant, &signal);
            })?;
            watcher.watch(folder, notify::RecursiveMode::NonRecursive)?;
            Ok(watcher)
        })
    }
    fn watch_with(
        &self,
        edited: impl Fn(u64, Loaded) + Send + Sync + 'static,
        native: impl FnOnce(
            &Path,
            Arc<Mutex<BTreeSet<PathBuf>>>,
            mpsc::SyncSender<()>,
        ) -> notify::Result<notify::RecommendedWatcher>,
    ) -> Option<Watching> {
        let folder = self.path.parent()?.to_path_buf();
        // A new profile has no file yet. Its folder must exist before native
        // watching starts, so the first editor save is observed too.
        std::fs::create_dir_all(&folder).ok()?;
        // FSEvents reports canonical paths, including when the file is absent.
        // Resolve the directory without following the settings symlink itself.
        let folder = std::fs::canonicalize(folder).ok()?;
        let path = folder.join(self.path.file_name()?);
        let files = [settings::backup_path(&path), path];
        let tracked = Arc::new(Mutex::new(files.iter().cloned().collect()));
        let relevant = Arc::clone(&tracked);
        let (signal, events) = mpsc::sync_channel::<()>(1);
        let mut watcher = native(&folder, relevant, signal)
            .inspect_err(|error| crate::picker::watches::unwatched("settings", error))
            .ok();
        let mut target_folders = BTreeSet::new();
        let covered = watcher
            .as_mut()
            .is_some_and(|watcher| rebind(&files, &folder, &mut target_folders, watcher, &tracked));
        let watched = watcher.is_some();
        let queue = Arc::downgrade(&self.jobs);
        // An empty turn compares the file with what the queue last read.
        let start_poll = move || {
            let queue = queue.clone();
            // One at a time: a slow disk must not pile them up in front of a save.
            let waiting = Arc::new(AtomicBool::new(false));
            crate::picker::watches::regularly(move || {
                if let Some(jobs) = queue.upgrade()
                    && !waiting.swap(true, Ordering::AcqRel)
                {
                    let done = Arc::clone(&waiting);
                    let turn = move |_: &Path, _| {
                        done.store(false, Ordering::Release);
                        Completion::default()
                    };
                    enqueue(&jobs, Box::new(turn));
                }
            })
        };
        let poll = if covered { None } else { Some(start_poll()?) };
        {
            let mut state = self.watch.recover_lock();
            state.edited = Some(Arc::new(edited));
            state.watcher = watcher;
            state.poll = poll;
        }
        // Compare the opening fingerprint once after registration: an edit
        // during startup may have happened before native events were watched.
        enqueue(&self.jobs, Box::new(|_, _| Completion::default()))?;
        let watching = Watching {
            state: Arc::clone(&self.watch),
        };
        if !watched {
            return Some(watching);
        }
        let state = Arc::clone(&self.watch);
        let jobs = Arc::clone(&self.jobs);
        std::thread::Builder::new()
            .name("ibis-settings-watch".into())
            .spawn(move || {
                while events.recv().is_ok() {
                    // Drain queued hints without waiting for silence after a save.
                    while events.try_recv().is_ok() {}
                    let mut state = state.recover_lock();
                    let Some(watcher) = state.watcher.as_mut() else { return };
                    if rebind(&files, &folder, &mut target_folders, watcher, &tracked) {
                        state.poll = None;
                    } else if state.poll.is_none() {
                        state.poll = start_poll();
                    }
                    if enqueue(&jobs, Box::new(|_, _| Completion::default())).is_none() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(watching)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn subscribe(
        &self,
        resume: Option<String>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<crate::events::Subscription, ibis_core::contract::EngineError> {
        self.watch.recover_lock().events.subscribe(resume, move || wake())
    }
    pub(crate) fn changes(&self) -> Arc<crate::picker::watches::Changes> {
        self.watch.recover_lock().changes.clone()
    }
    /// Wake long reads so a draining daemon can close their connections.
    pub fn wake_picker_watches(&self) {
        let changes = self.changes();
        changes.settings.wake();
        changes.libraries.wake();
    }
    /// Call `published` when a turn or an outside edit changes the loaded view.
    /// One listener; a later call replaces it, and closing drops it.
    pub fn on_publish(&self, published: impl Fn(&Loaded) + Send + Sync + 'static) {
        self.watch.recover_lock().published = Some(Arc::new(published));
    }
    /// The settings as the last finished turn left them, without waiting for
    /// queued work. Use it wherever a caller must not stall on a write.
    pub fn view(&self) -> Arc<Loaded> {
        let view = self.watch.recover_lock().view.clone();
        view.unwrap_or_else(|| Arc::new(settings::load(&self.path)))
    }
    pub fn read(&self) -> Loaded {
        self.in_turn(|path| settings::load(path.unwrap_or(&self.path)))
    }
    /// Read and apply read effects in order, without saving or repairing a file.
    pub fn read_with<T>(&self, read: impl FnOnce(Loaded) -> T) -> Option<T> {
        self.in_turn(|path| path.ok().map(|path| read(settings::load(path))))
    }
    pub fn submit<T, E>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<T, E> + Send + 'static,
    ) -> Pending<Result<(Settings, T), E>>
    where
        T: Send + 'static,
        E: From<SettingsError> + Send + 'static,
    {
        self.submit_with_receipt(change, |_, result| result).1
    }
    /// Publish a save's effects after its input edits and before its final
    /// observation; return the outcome only once the whole turn is finished.
    pub fn submit_with_receipt<T, E, U>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<T, E> + Send + 'static,
        after: impl FnOnce(u64, Result<(Settings, T), E>) -> U + Send + 'static,
    ) -> (Option<u64>, Pending<U>)
    where
        T: Send + 'static,
        E: From<SettingsError> + Send + 'static,
        U: Send + 'static,
    {
        let (reply, outcome) = mpsc::channel();
        let (start, turn) = mpsc::channel::<()>();
        let claim = Arc::new(AtomicU8::new(QUEUED));
        let claimed = Arc::clone(&claim);
        let writes = Arc::clone(&self.writes);
        let receipt = enqueue(
            &self.jobs,
            Box::new(move |path, receipt| {
                // A waiter that gave up first owns the outcome: run nothing.
                if claimed
                    .compare_exchange(QUEUED, STARTED, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return Completion::default();
                }
                let _ = start.send(());
                let (result, written) = tracking(&writes, || settings::transaction(path, change));
                Completion {
                    written,
                    publish: Some(Box::new(move || {
                        let result = after(receipt, result);
                        Box::new(move || {
                            let _ = reply.send(result);
                        })
                    })),
                }
            }),
        );
        let turn = Turn::queued(turn, &self.writes);
        (receipt, Pending { outcome, turn, claim })
    }
    pub fn change<T, E: From<SettingsError>>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<T, E>,
    ) -> Result<(Settings, T), E> {
        self.change_with(change, |result| result)
    }
    /// Run effects of a completed edit before observing later outside changes.
    pub fn change_with<T, E: From<SettingsError>, U>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<T, E>,
        after: impl FnOnce(Result<(Settings, T), E>) -> U,
    ) -> U {
        self.in_turn(|path| {
            after(
                path.map_err(E::from)
                    .and_then(|path| settings::transaction(path, change)),
            )
        })
    }
    /// Prepare the local file and schema for the external editor.
    pub fn ensure_file(&self) -> Result<(), SettingsError> {
        self.in_turn(|path| path.and_then(settings::ensure_file))
    }

    pub(super) fn reset_all(&self) -> Result<(Settings, Option<u64>), SettingsError> {
        self.in_turn(|path| {
            let (saved, prior) = settings::transaction(path?, |saved| {
                saved.device.edit_ai_access();
                Ok::<_, SettingsError>(Resettable::default().replace(saved))
            })?;
            let reset = (prior != Resettable::default()).then(|| Reset::new(UndoableSettings::Reset(Box::new(prior))));
            let token = reset.as_ref().map(|reset| reset.token);
            *self.reset.recover_lock() = reset;
            Ok((saved, token))
        })
    }

    pub(super) fn change_with_undo(
        &self,
        message: &'static str,
        edit: impl FnOnce(&mut Settings) -> Result<(), SettingsError>,
    ) -> Result<(Settings, Option<u64>), SettingsError> {
        self.edit_with_undo(edit, |before, after| UndoableSettings::Edit {
            before: Box::new(before),
            after: Box::new(after.clone()),
            message,
        })
    }

    pub(super) fn change_library_with_undo(
        &self,
        edit: impl FnOnce(&mut Settings) -> Result<(), SettingsError>,
    ) -> Result<(Settings, Option<u64>), SettingsError> {
        self.edit_with_undo(edit, |before, after| UndoableSettings::Library {
            before: Box::new(LibraryChoice::from(&before.portable)),
            after: Box::new(LibraryChoice::from(&after.portable)),
        })
    }

    fn edit_with_undo(
        &self,
        edit: impl FnOnce(&mut Settings) -> Result<(), SettingsError>,
        undo: impl FnOnce(Settings, &Settings) -> UndoableSettings,
    ) -> Result<(Settings, Option<u64>), SettingsError> {
        self.in_turn(|path| {
            let (after, before) = settings::transaction(path?, |settings| {
                let before = settings.clone();
                edit(settings)?;
                Ok::<_, SettingsError>(before)
            })?;
            if before == after {
                return Ok((after, None));
            }
            let reset = Reset::new(undo(before, &after));
            let token = reset.token;
            *self.reset.recover_lock() = Some(reset);
            Ok((after, Some(token)))
        })
    }

    pub(crate) fn undo_reset(&self, token: u64) -> Result<Settings, SettingsError> {
        self.in_turn(|path| {
            let mut pending = self.reset.recover_lock();
            let reset = pending
                .as_ref()
                .filter(|reset| reset.token == token && std::time::Instant::now() < reset.until)
                .ok_or(SettingsError::Changed)?;
            let (saved, ()) = settings::transaction_with_backup(path?, true, |saved| {
                match &reset.change {
                    UndoableSettings::Reset(prior) => {
                        let current = Resettable::default().replace(saved);
                        if current != Resettable::default() {
                            return Err(SettingsError::Changed);
                        }
                        prior.as_ref().clone().replace(saved);
                    }
                    UndoableSettings::Import { before, after, seen } => {
                        if &saved.portable != after.as_ref() || seen.as_ref().is_some_and(|seen| !seen.matches(saved)) {
                            return Err(SettingsError::Changed);
                        }
                        saved.portable = before.as_ref().clone();
                        if let Some(seen) = seen {
                            saved.device.backup_seen.clone_from(&seen.before);
                        }
                    }
                    UndoableSettings::Edit { before, after, .. } => {
                        if saved != after.as_ref() {
                            return Err(SettingsError::Changed);
                        }
                        *saved = before.as_ref().clone();
                    }
                    UndoableSettings::Library { before, after } => {
                        if &LibraryChoice::from(&saved.portable) != after.as_ref() {
                            return Err(SettingsError::Changed);
                        }
                        saved.portable.library.clone_from(&before.library);
                        saved.portable.search_library = before.search_library;
                    }
                }
                Ok(())
            })?;
            *pending = None;
            Ok(saved)
        })
    }

    /// Restores exactly the previewed settings, preserving this device's state.
    /// Returns whether this restore wrote `settings.json.bak`.
    pub fn restore(&self, plan: &super::backup::Plan) -> Result<bool, super::backup::BackupError> {
        self.restore_with(plan, None)
    }

    /// Restores a backup folder copy. Undo also forgets that it was seen, so
    /// the copy is offered again.
    pub(super) fn restore_offer(
        &self,
        mut plan: super::backup::Plan,
        identity: CopyFingerprint,
    ) -> Result<Settings, super::backup::BackupError> {
        let seen = FolderSeen {
            folder: plan.current.device.backup_folder.clone(),
            before: plan.current.device.backup_seen.clone(),
            after: identity.clone(),
        };
        plan.restored.device.backup_seen = Some(identity);
        self.restore_with(&plan, Some(seen))?;
        Ok(plan.restored)
    }

    fn restore_with(
        &self,
        plan: &super::backup::Plan,
        seen: Option<FolderSeen>,
    ) -> Result<bool, super::backup::BackupError> {
        self.in_turn(|path| {
            let backed_up = super::backup::restore(path.map_err(super::backup::BackupError::from)?, plan)?;
            let before = &plan.current.portable;
            let after = &plan.restored.portable;
            if before != after {
                *self.reset.recover_lock() = Some(Reset::new(UndoableSettings::Import {
                    before: Box::new(before.clone()),
                    after: Box::new(after.clone()),
                    seen,
                }));
            }
            Ok(backed_up)
        })
        .map_err(|error| match error {
            super::backup::BackupError::Settings(problem) => super::backup::BackupError::Current(problem),
            other => other,
        })
    }

    /// The library change Undo can still take back, while its receipt shows.
    pub(crate) fn library_undo(&self, settings: &Settings) -> Option<LibraryUndo> {
        let pending = self.reset.recover_lock();
        let pending = pending.as_ref()?;
        pending.receipt(settings)?;
        matches!(pending.change, UndoableSettings::Library { .. }).then_some(LibraryUndo {
            token: pending.token,
            shown_until: pending.shown_until,
            until: pending.until,
        })
    }

    /// A read returns the live receipt while the choice a reversible edit wrote is current.
    pub(super) fn pending_edit_undo(&self, settings: &Settings) -> Option<(u64, u32, &'static str)> {
        self.reset.recover_lock().as_ref()?.receipt(settings)
    }

    /// Run `work` in its own turn. One that does not start within the limits
    /// of [`Turn::started`] fails instead: its work never runs, so nothing it
    /// would have written lands later, and a write that never returns cannot
    /// hold later turns forever.
    fn in_turn<T>(&self, work: impl FnOnce(Result<&Path, SettingsError>) -> T) -> T {
        let (start, turn) = mpsc::channel::<()>();
        let (finished, done) = mpsc::channel::<Vec<Commit>>();
        let (settled, completion) = mpsc::channel::<()>();
        let queued = enqueue(
            &self.jobs,
            Box::new(move |_, _| {
                let _ = start.send(());
                Completion {
                    written: done.recv().unwrap_or_default(),
                    publish: Some(Box::new(move || {
                        Box::new(move || {
                            let _ = settled.send(());
                        })
                    })),
                }
            }),
        );
        if queued.is_none() {
            return work(Err(closed()));
        }
        if let Err(error) = Turn::queued(turn, &self.writes).started() {
            return work(Err(error));
        }
        let (result, written) = tracking(&self.writes, || work(Ok(&self.path)));
        let _ = finished.send(written);
        let _ = completion.recv();
        result
    }
    pub fn close(&self) {
        self.additions.close();
        {
            let mut jobs = self.jobs.recover_lock();
            jobs.sender.take();
        }
        if let Some(worker) = self.worker.recover_lock().take() {
            let _ = worker.join();
        }
        {
            let mut state = self.watch.recover_lock();
            state.edited = None;
            state.watcher = None;
            state.poll = None;
            state.published = None;
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.close();
    }
}
fn names_folder(saved: &[u8]) -> bool {
    const NAMED: &[u8] = b"\"backup_folder\"";
    saved.windows(NAMED.len()).any(|window| window == NAMED)
}
/// Returns whether a failed write should be retried after the queue is idle.
fn keep_in_folder(saved: Vec<u8>) -> bool {
    if !names_folder(&saved) {
        return false;
    }
    let Ok(settings) = std::str::from_utf8(&saved)
        .map_err(|_| ())
        .and_then(|text| settings::parse(text).map_err(|_| ()))
    else {
        return false;
    };
    crate::settings_backup::within(move || super::folder::keep(&settings, ibis_core::VERSION, super::folder::now()))
        .is_none_or(|result| result.is_err())
}
fn closed() -> SettingsError {
    SettingsError::Unreadable(std::io::Error::other("settings are closing"))
}
/// How long a turn may wait for the ones before it while none is writing.
/// Settings reads take milliseconds; this only ends a wait that would
/// otherwise never end. A flush to a busy disk can take many seconds.
const TURN_LIMIT: Duration = Duration::from_secs(3);
/// How long a turn may wait in all, even behind a write that keeps running,
/// as one to a network folder that stopped answering does.
const WAIT_LIMIT: Duration = if cfg!(test) {
    Duration::from_secs(6)
} else {
    RELEASE_WAIT_LIMIT
};
const RELEASE_WAIT_LIMIT: Duration = Duration::from_secs(30);
fn busy() -> SettingsError {
    SettingsError::Unreadable(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        "settings did not answer in time",
    ))
}
/// False while a linked settings file can't be found, or its folder has no watcher.
fn rebind(
    files: &[PathBuf],
    folder: &Path,
    target_folders: &mut BTreeSet<PathBuf>,
    watcher: &mut notify::RecommendedWatcher,
    tracked: &Mutex<BTreeSet<PathBuf>>,
) -> bool {
    use notify::Watcher;
    let mut covered = true;
    let targets: Vec<_> = files
        .iter()
        .filter_map(|path| {
            std::fs::canonicalize(path).ok().or_else(|| {
                // Keep observing a symlink's target name while an editor replaces it.
                let linked = path.parent()?.join(std::fs::read_link(path).ok()?);
                let found = std::fs::canonicalize(linked.parent()?)
                    .ok()
                    .and_then(|parent| Some(parent.join(linked.file_name()?)));
                covered &= found.is_some();
                found
            })
        })
        .collect();
    let desired: BTreeSet<_> = targets
        .iter()
        .filter_map(|target| target.parent())
        .filter(|parent| *parent != folder)
        .map(Path::to_path_buf)
        .collect();
    // Publish the exact names before registering the watches that can report them.
    *tracked.recover_lock() = files.iter().cloned().chain(targets).collect();
    for previous in target_folders.difference(&desired) {
        let _ = watcher.unwatch(previous);
    }
    target_folders.retain(|previous| desired.contains(previous));
    for added in desired {
        if target_folders.contains(&added) {
            continue;
        }
        match watcher.watch(&added, notify::RecursiveMode::NonRecursive) {
            Ok(()) => {
                target_folders.insert(added);
            }
            Err(_) => covered = false,
        }
    }
    covered
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::settings::Density;
    use std::sync::Arc;
    use std::time::Duration;

    const CHANNEL_LIMIT: Duration = Duration::from_secs(5);

    /// Hold a turn in a durable write for `delay`, as a flush to a busy disk
    /// does, without a real save: that would hold every owner's writer lock.
    fn hold_write(owner: &Arc<Owner>, delay: Duration) -> std::thread::JoinHandle<Option<()>> {
        let (started, starting) = mpsc::channel();
        let holder = std::thread::spawn({
            let owner = Arc::clone(owner);
            move || {
                owner.read_with(|_| {
                    writing(|| {
                        let _ = started.send(());
                        std::thread::sleep(delay);
                    });
                })
            }
        });
        starting
            .recv_timeout(CHANNEL_LIMIT)
            .unwrap_or_else(|error| panic!("the write never started: {error}"));
        holder
    }

    fn owner() -> (tempfile::TempDir, Owner) {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("temporary folder: {error}"));
        let owner = Owner::open(directory.path().join("settings.json"));
        (directory, owner)
    }

    fn density(owner: &Owner, density: Density) -> Result<(Settings, ()), SettingsError> {
        owner.change(move |s| {
            s.portable.density = Some(density);
            Ok(())
        })
    }

    #[test]
    fn a_library_receipt_is_never_the_one_of_a_newer_choice() {
        let (_directory, owner) = owner();
        let library = |name: &str| LibraryChoice {
            library: Some(settings::LibrarySetting::Bibtex(name.into())),
            search_library: None,
        };
        let switch = |after: &str| {
            Reset::new(UndoableSettings::Library {
                before: Box::new(library("harbour.bib")),
                after: Box::new(library(after)),
            })
        };
        let mut chosen = Settings::default();
        chosen.portable.library = library("river.bib").library;
        let newer = Mutex::new(std::collections::BTreeSet::new());
        let done = std::sync::atomic::AtomicBool::new(false);
        let mut undos = Vec::new();
        std::thread::scope(|scope| {
            // Another window goes on choosing.
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    *owner.reset.recover_lock() = Some(switch("river.bib"));
                    let other = switch("empty.bib");
                    newer.recover_lock().insert(other.token);
                    *owner.reset.recover_lock() = Some(other);
                }
            });
            let until = std::time::Instant::now() + Duration::from_millis(500);
            while std::time::Instant::now() < until {
                undos.extend(owner.library_undo(&chosen).map(|undo| undo.token));
            }
            done.store(true, Ordering::Relaxed);
        });
        assert!(!undos.is_empty());
        let newer = newer.recover_lock();
        assert!(
            undos.iter().all(|token| !newer.contains(token)),
            "Undo of a choice this window never made"
        );
    }

    #[test]
    fn an_import_reports_its_backup_and_can_be_undone() {
        use crate::settings_backup as backup;

        let (directory, owner) = owner();
        let source = directory.path().join("import.json");
        let (after, ()) = density(&owner, Density::Small).unwrap();
        let exported = backup::export_file(owner.path().to_owned(), ibis_core::VERSION).unwrap();
        backup::save(&source, &exported, false).unwrap();
        let (before, ()) = density(&owner, Density::Large).unwrap();
        let (_, plan) = backup::prepare(owner.path().to_owned(), source).unwrap();

        assert!(owner.restore(&plan).unwrap());
        let saved = settings::load(owner.path()).settings;
        assert_eq!(saved, after);
        let (token, _, message) = owner.pending_edit_undo(&saved).unwrap();
        assert_eq!(message, "settings-import-done");

        assert_eq!(owner.undo_reset(token).unwrap(), before);
        assert_eq!(settings::load(owner.path()).settings, before);
    }

    /// A change's outcome, or `None` when nothing came of it within the limit.
    fn done<T>(pending: Pending<T>) -> Option<T> {
        match pending.wait() {
            Waited::Done(outcome) => Some(outcome),
            Waited::NoOutcome | Waited::Running(_) => None,
        }
    }

    /// The next edit the watch reports, within a bound so a lost event fails.
    fn next(edits: &mpsc::Receiver<Loaded>) -> Loaded {
        edits
            .recv_timeout(CHANNEL_LIMIT)
            .unwrap_or_else(|error| panic!("no edit reported: {error}"))
    }

    // Publish one complete editor save, without fs::write's transient truncation.
    fn replace(path: &Path, bytes: &[u8]) {
        let replacement = path.with_extension("replacement");
        std::fs::write(&replacement, bytes).unwrap_or_else(|error| panic!("{error}"));
        std::fs::rename(replacement, path).unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn a_choice_behind_a_slow_save_waits_for_it_and_lands() {
        let (directory, owner) = owner();
        let owner = Arc::new(owner);
        // A save marks its durable writes, so turns behind it can see them.
        density(&owner, settings::Density::Large).unwrap_or_else(|error| panic!("{error}"));
        let writes = owner.writes.load(Ordering::Acquire);
        assert!(writes > 0 && writes.is_multiple_of(2), "{writes}");

        // A choice made behind a write that outlasts the turn limit waits, then lands.
        let holder = hold_write(&owner, TURN_LIMIT + Duration::from_secs(1));
        density(&owner, settings::Density::Small).unwrap_or_else(|error| panic!("{error}"));
        assert!(
            holder.join().is_ok_and(|held| held.is_some()),
            "the write's turn failed"
        );
        let saved = settings::load(&directory.path().join("settings.json"));
        assert_eq!(saved.settings.portable.density, Some(settings::Density::Small));
    }

    #[test]
    fn a_submitted_choice_behind_a_write_that_never_returns_fails_in_bounded_time() {
        let (directory, owner) = owner();
        let owner = Arc::new(owner);
        // A write that outlasts every limit, as on a stuck network folder.
        let holder = hold_write(&owner, WAIT_LIMIT + Duration::from_secs(3));
        let waited = Instant::now();
        let pending = owner.submit(|s: &mut Settings| -> Result<(), SettingsError> {
            s.portable.density = Some(Density::Small);
            Ok(())
        });
        let refused = matches!(pending.wait(), Waited::NoOutcome);
        let waited = waited.elapsed();
        assert!(refused, "the choice ran behind a write that never returned");
        assert!(waited < WAIT_LIMIT + Duration::from_secs(2), "waited {waited:?}");
        assert!(holder.join().is_ok());
        // Once the queue has passed the refused choice, it has still not landed.
        assert_eq!(owner.read().settings.portable.density, None);
        let saved = settings::load(&directory.path().join("settings.json"));
        assert_eq!(saved.settings.portable.density, None);
    }

    #[test]
    fn a_save_still_running_at_the_limit_answers_and_can_be_asked_again() {
        let (directory, owner) = owner();
        // Hold the save's turn after its write, as a flush that stopped
        // answering would. A stall inside the write itself would hold the
        // process's writer lock and stall other tests' saves too.
        let (release, held) = mpsc::channel::<()>();
        let waited = Instant::now();
        let (_, pending) = owner.submit_with_receipt(
            |s: &mut Settings| -> Result<(), SettingsError> {
                s.portable.density = Some(Density::Small);
                Ok(())
            },
            move |_, saved| {
                let _ = held.recv();
                saved
            },
        );
        let Waited::Running(pending) = pending.wait() else {
            panic!("the save answered as finished while it was still running");
        };
        let waited = waited.elapsed();
        assert!(
            waited >= WAIT_LIMIT && waited < WAIT_LIMIT + Duration::from_secs(2),
            "waited {waited:?}"
        );
        // Past the limit, asking again answers at once.
        let asked = Instant::now();
        let Waited::Running(pending) = pending.wait() else {
            panic!("the save answered as finished while it was still running");
        };
        assert!(asked.elapsed() < Duration::from_secs(1), "waited {:?}", asked.elapsed());

        let _ = release.send(());
        // A read runs only once the save's whole turn has finished.
        assert_eq!(owner.read().settings.portable.density, Some(Density::Small));
        assert!(matches!(pending.wait(), Waited::Done(Ok(_))), "the saved outcome");
        let saved = settings::load(&directory.path().join("settings.json"));
        assert_eq!(saved.settings.portable.density, Some(Density::Small));
    }

    #[test]
    fn a_choice_behind_a_stalled_read_fails_in_bounded_time_and_never_lands_later() {
        let (directory, owner) = owner();
        density(&owner, Density::Small).unwrap_or_else(|error| panic!("{error}"));
        let owner = Arc::new(owner);
        // A read that stops responding holds its turn.
        let (release, released) = mpsc::channel::<()>();
        let (held, holding) = mpsc::channel();
        let stalled = std::thread::spawn({
            let owner = Arc::clone(&owner);
            move || {
                owner.read_with(|_| {
                    let _ = held.send(());
                    let _ = released.recv();
                })
            }
        });
        holding
            .recv_timeout(CHANNEL_LIMIT)
            .unwrap_or_else(|error| panic!("the read never started: {error}"));

        // A format choice made meanwhile is refused instead of waiting.
        let (answer, answered) = mpsc::channel();
        std::thread::spawn({
            let owner = Arc::clone(&owner);
            move || {
                let _ = answer.send(density(&owner, Density::Large).is_err());
            }
        });
        let refused = answered.recv_timeout(CHANNEL_LIMIT);
        let _ = release.send(());
        let _ = stalled.join();
        assert_eq!(refused, Ok(true), "the choice waited for the stalled read");

        // Released, the old turn lets later work run, and the refused choice
        // never lands over what is saved now.
        assert_eq!(owner.read().settings.portable.density, Some(Density::Small));
        let saved = settings::load(&directory.path().join("settings.json"));
        assert_eq!(saved.settings.portable.density, Some(Density::Small));
        density(&owner, Density::Large).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(owner.read().settings.portable.density, Some(Density::Large));
    }

    #[test]
    fn an_external_settings_edit_advances_the_published_watch() {
        let (_directory, owner) = owner();
        density(&owner, Density::Small).unwrap();
        let _watching = owner.watch(|_, _| {}).unwrap();
        assert_eq!(done(owner.submit(|_| Ok::<_, SettingsError>(()))).map(|_| ()), Some(()));
        let changes = owner.changes();
        let initial = changes.settings.wait(0, Duration::ZERO, None);
        let library = changes.libraries.wait(0, Duration::ZERO, None);
        let saved = Settings {
            portable: crate::settings::Portable {
                density: Some(Density::Large),
                ..Default::default()
            },
            ..Default::default()
        };
        replace(owner.path(), &serde_json::to_vec(&saved).unwrap());
        assert_ne!(changes.settings.wait(initial, CHANNEL_LIMIT, None), initial);
        assert_eq!(owner.view().settings.portable.density, Some(Density::Large));
        assert_eq!(changes.libraries.wait(0, Duration::ZERO, None), library);
    }

    #[test]
    fn an_external_settings_edit_is_noticed_when_the_system_has_no_watcher_left() {
        let (_directory, owner) = owner();
        density(&owner, Density::Small).unwrap();
        let none_left = |_: &Path, _, _| Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
        let _watching = owner.watch_with(|_, _| {}, none_left).unwrap();
        assert_eq!(done(owner.submit(|_| Ok::<_, SettingsError>(()))).map(|_| ()), Some(()));
        let changes = owner.changes();
        let initial = changes.settings.wait(0, Duration::ZERO, None);
        let mut saved = owner.read().settings;
        saved.portable.density = Some(Density::Large);
        replace(owner.path(), &serde_json::to_vec(&saved).unwrap());
        assert_ne!(changes.settings.wait(initial, Duration::from_secs(20), None), initial);
        assert_eq!(owner.view().settings.portable.density, Some(Density::Large));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_settings_file_is_noticed_when_its_missing_folder_comes_back() {
        let directory = tempfile::tempdir().unwrap();
        let away = directory.path().join("away");
        let profile = directory.path().join("profile");
        std::fs::create_dir(&profile).unwrap();
        let path = profile.join("settings.json");
        std::os::unix::fs::symlink(away.join("settings.json"), &path).unwrap();
        let owner = Owner::open(path);
        let _watching = owner.watch(|_, _| {}).unwrap();
        assert_eq!(done(owner.submit(|_| Ok::<_, SettingsError>(()))).map(|_| ()), Some(()));
        let changes = owner.changes();
        let initial = changes.settings.wait(0, Duration::ZERO, None);
        std::fs::create_dir(&away).unwrap();
        let mut saved = owner.read().settings;
        saved.portable.density = Some(Density::Large);
        std::fs::write(away.join("settings.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_ne!(changes.settings.wait(initial, Duration::from_secs(20), None), initial);
        assert_eq!(owner.view().settings.portable.density, Some(Density::Large));
    }

    #[test]
    fn an_unreadable_edit_is_reported_and_the_file_is_never_written() {
        let (directory, owner) = owner();
        let path = directory.path().join("settings.json");
        density(&owner, Density::Small).unwrap_or_else(|error| panic!("{error}"));
        let (sender, edits) = mpsc::channel();
        let _watching = owner
            .watch(move |_, loaded| {
                let _ = sender.send(loaded);
            })
            .unwrap_or_else(|| panic!("the temporary folder can be watched"));
        // Finish the opening comparison before simulating an editor's save.
        assert_eq!(done(owner.submit(|_| Ok::<_, SettingsError>(()))).map(|_| ()), Some(()));
        replace(&path, b"{ invented half-typed");
        assert!(next(&edits).problem.is_some());
        assert!(density(&owner, Density::Large).is_err());
        assert_eq!(std::fs::read(&path).unwrap_or_default(), b"{ invented half-typed");
        // Fixing the file is reported too, and changes work again.
        let fixed = Settings {
            portable: crate::settings::Portable {
                density: Some(Density::Large),
                ..Default::default()
            },
            ..Default::default()
        };
        replace(&path, &serde_json::to_vec(&fixed).unwrap_or_default());
        let reported = next(&edits);
        assert!(reported.problem.is_none());
        assert_eq!(reported.settings.portable.density, Some(Density::Large));
        owner.close();
    }

    #[test]
    fn only_changed_views_are_published_to_the_listener() {
        let (directory, owner) = owner();
        let (sender, published) = mpsc::channel();
        owner.on_publish(move |loaded| {
            let _ = sender.send(loaded.settings.portable.paste);
        });
        let seen = || {
            published
                .recv_timeout(CHANNEL_LIMIT)
                .unwrap_or_else(|error| panic!("nothing published: {error}"))
        };
        let paste = |value| {
            owner
                .change(move |s| {
                    s.portable.paste = Some(value);
                    Ok::<_, SettingsError>(())
                })
                .unwrap_or_else(|error| panic!("{error}"))
        };
        paste(false);
        assert_eq!(seen(), Some(false), "an own write");
        let _ = owner.read();
        assert!(
            published.try_recv().is_err(),
            "a read must not republish an unchanged view"
        );
        // An outside edit is observed at the start of the next turn.
        replace(&directory.path().join("settings.json"), br#"{"paste":true}"#);
        assert_eq!(owner.read().settings.portable.paste, Some(true));
        let mut views = Vec::new();
        while let Ok(view) = published.try_recv() {
            views.push(view);
        }
        assert!(views.contains(&Some(true)), "the outside edit: {views:?}");
        owner.close();
        let _ = density(&owner, Density::Small);
        assert!(published.try_recv().is_err(), "a closed owner publishes nothing");
    }

    #[test]
    fn an_outside_edit_during_a_save_is_never_overwritten() {
        for outside in [br#"{"text_size":"larger"}"#.as_slice(), b"{ still editing"] {
            let (directory, owner) = owner();
            density(&owner, Density::Small).unwrap_or_else(|error| panic!("{error}"));
            let path = directory.path().join("settings.json");
            let saved: Result<(Settings, ()), SettingsError> = owner.change(|settings| {
                std::fs::write(&path, outside).unwrap_or_else(|error| panic!("{error}"));
                settings.portable.monochrome_menu_bar = Some(false);
                Ok(())
            });
            assert!(saved.is_err());
            assert_eq!(std::fs::read(&path).unwrap_or_default(), outside);
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_file_is_live_and_rebinding_keeps_watching_its_new_target() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let first_folder = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let second_folder = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let first = first_folder.path().join("settings.json");
        let second = second_folder.path().join("settings.json");
        std::fs::write(&first, b"{}").unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(&second, b"{}").unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("settings.json");
        std::os::unix::fs::symlink(&first, &path).unwrap_or_else(|error| panic!("{error}"));
        // The pre-existing link is the baseline, rather than an outside edit.
        let owner = Owner::open(path.clone());
        let (sender, edits) = mpsc::channel();
        let _watching = owner
            .watch(move |_, loaded| {
                let _ = sender.send(loaded);
            })
            .unwrap_or_else(|| panic!("watch"));
        assert_eq!(done(owner.submit(|_| Ok::<_, SettingsError>(()))).map(|_| ()), Some(()));
        // Replacing the inode must keep observing this filename.
        replace(&first, br#"{"text_size":"larger"}"#);
        assert_eq!(
            next(&edits).settings.portable.text_size,
            Some(ibis_core::contract::settings::TextSize::Larger)
        );
        let replacement = directory.path().join("replacement");
        std::os::unix::fs::symlink(&second, &replacement).unwrap_or_else(|error| panic!("{error}"));
        std::fs::rename(&replacement, &path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(next(&edits).settings.portable.text_size, None);
        replace(&second, br#"{"monochrome_menu_bar":false}"#);
        assert_eq!(next(&edits).settings.portable.monochrome_menu_bar, Some(false));
        owner.close();
        assert!(density(&owner, Density::Small).is_err());
    }

    #[test]
    fn a_refused_save_writes_nothing_and_later_changes_still_run() {
        let (directory, owner) = owner();
        let path = directory.path().join("settings.json");
        std::fs::write(&path, r#"{"schema_version": 99, "density": "small"}"#)
            .unwrap_or_else(|error| panic!("{error}"));
        let before = std::fs::read(&path).unwrap_or_default();
        assert!(matches!(
            density(&owner, Density::Large),
            Err(SettingsError::NewerVersion(99))
        ));
        assert_eq!(
            std::fs::read(&path).unwrap_or_default(),
            before,
            "a newer file is left as it is"
        );
        std::fs::remove_file(&path).unwrap_or_else(|error| panic!("{error}"));
        assert!(density(&owner, Density::Small).is_ok(), "the owner keeps working");
    }

    #[test]
    fn the_view_answers_while_a_change_is_held_and_shows_each_save() {
        let (_directory, owner) = owner();
        density(&owner, Density::Small).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(owner.view().settings.portable.density, Some(Density::Small));
        let (started, running) = mpsc::channel();
        let (release, held) = mpsc::channel::<()>();
        let slow = owner.submit(move |s: &mut Settings| -> Result<(), SettingsError> {
            let _ = started.send(());
            let _ = held.recv_timeout(CHANNEL_LIMIT);
            s.portable.density = Some(Density::Large);
            Ok(())
        });
        running
            .recv_timeout(CHANNEL_LIMIT)
            .unwrap_or_else(|error| panic!("the slow change starts: {error}"));
        assert_eq!(
            owner.view().settings.portable.density,
            Some(Density::Small),
            "a held write never blocks the view"
        );
        let _ = release.send(());
        assert!(done(slow).is_some_and(|saved| saved.is_ok()));
        assert_eq!(owner.view().settings.portable.density, Some(Density::Large));
    }

    #[test]
    fn a_change_in_turn_waits_for_earlier_ones_and_holds_back_later_ones() {
        let (_directory, owner) = owner();
        let (release_earlier, earlier_held) = mpsc::channel();
        let earlier = owner.submit(move |s: &mut Settings| -> Result<(), SettingsError> {
            earlier_held
                .recv_timeout(CHANNEL_LIMIT)
                .unwrap_or_else(|error| panic!("the test releases the earlier choice: {error}"));
            s.portable.density = Some(Density::Small);
            Ok(())
        });
        std::thread::scope(|scope| {
            let (entered, in_turn) = mpsc::channel();
            let (release_turn, turn_held) = mpsc::channel();
            let owner = &owner;
            let turn = scope.spawn(move || {
                // Borrowed state, read in its turn: the earlier change is already saved.
                let seen = std::cell::Cell::new(None);
                let (saved, ()) = owner
                    .change(|s| {
                        seen.set(s.portable.density);
                        entered
                            .send(())
                            .unwrap_or_else(|error| panic!("the test is waiting for the turn: {error}"));
                        turn_held
                            .recv_timeout(CHANNEL_LIMIT)
                            .unwrap_or_else(|error| panic!("the test releases the turn: {error}"));
                        s.portable.density = Some(Density::Large);
                        Ok::<_, SettingsError>(())
                    })
                    .unwrap_or_else(|error| panic!("{error}"));
                (seen.get(), saved.portable.density)
            });
            release_earlier
                .send(())
                .unwrap_or_else(|error| panic!("the earlier choice is held: {error}"));
            in_turn
                .recv_timeout(CHANNEL_LIMIT)
                .unwrap_or_else(|error| panic!("the next turn starts: {error}"));
            let later = owner.submit(|settings| Ok::<_, SettingsError>(settings.portable.density));
            release_turn
                .send(())
                .unwrap_or_else(|error| panic!("the turn is held: {error}"));
            assert_eq!(
                turn.join().unwrap_or_else(|_| panic!("the turn panicked")),
                (Some(Density::Small), Some(Density::Large))
            );
            assert_eq!(
                done(later).and_then(Result::ok).and_then(|(_, density)| density),
                Some(Density::Large)
            );
        });
        assert!(done(earlier).is_some_and(|saved| saved.is_ok()));
        // A turn that panics releases the queue.
        let unwound = std::panic::catch_unwind(AssertUnwindSafe(|| owner.in_turn(|_| panic!("a broken change"))));
        assert!(unwound.is_err());
        assert!(density(&owner, Density::Small).is_ok());
    }

    #[test]
    fn closing_finishes_what_was_asked_and_refuses_the_rest() {
        let (directory, owner) = owner();
        let pending = owner.submit(|s: &mut Settings| -> Result<(), SettingsError> {
            s.portable.density = Some(Density::Small);
            Ok(())
        });
        owner.close();
        assert!(
            done(pending).is_some_and(|saved| saved.is_ok()),
            "asked before closing, so saved"
        );
        assert!(
            density(&owner, Density::Large).is_err(),
            "asked after closing, so refused"
        );
        assert_eq!(
            Owner::open(directory.path().join("settings.json"))
                .read()
                .settings
                .portable
                .density,
            Some(Density::Small)
        );
    }
}

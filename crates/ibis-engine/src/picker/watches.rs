//! Long reads use a generation and a condition variable, outside delivery turns.
use ibis_os::sync::MutexExt;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime};

/// How often settings and waiting additions are looked at when the system can't report their changes.
/// Linux gives each person 128 watchers for all apps together, so one can be missing at any time.
const POLL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Changes {
    pub settings: Arc<Generation>,
    pub libraries: Arc<Generation>,
}

pub(crate) struct Generation {
    current: Mutex<u64>,
    changed: Condvar,
}

impl Default for Generation {
    fn default() -> Self {
        Self {
            current: Mutex::new(1),
            changed: Condvar::new(),
        }
    }
}

impl Generation {
    pub fn advance(&self) {
        let mut current = self.current.recover_lock();
        *current = current.wrapping_add(1).max(1);
        self.changed.notify_all();
    }

    pub fn wake(&self) {
        let _current = self.current.recover_lock();
        self.changed.notify_all();
    }

    pub fn wait(&self, after: u64, budget: Duration, draining: Option<&AtomicBool>) -> u64 {
        let current = self.current.recover_lock();
        let (current, _) = self
            .changed
            .wait_timeout_while(current, budget, |current| {
                *current == after && draining.is_none_or(|draining| !draining.load(Ordering::Acquire))
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *current
    }
}

type Targets = Arc<Mutex<BTreeSet<PathBuf>>>;

/// The settings owner already watches settings and their backups. These
/// registrations follow the files that a dedicated watch connection reads.
pub(crate) struct Files {
    watcher: Option<RecommendedWatcher>,
    changed: Arc<dyn Fn() + Send + Sync>,
    poll: Option<Poll>,
    folders: BTreeSet<PathBuf>,
    targets: Targets,
}

impl Files {
    /// Waiting additions. Without a watcher they are polled: nobody's citation depends on one.
    pub fn additions(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self::start(Arc::new(changed), |targets, changed| native(targets, changed, true))
    }

    /// Library files. Their folders can be large or online, so they are never polled.
    pub fn libraries(changed: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let files = Self::start(Arc::new(changed), |targets, changed| native(targets, changed, false));
        files.watcher.is_some().then_some(files)
    }

    fn start(
        changed: Arc<dyn Fn() + Send + Sync>,
        native: impl FnOnce(Targets, Arc<dyn Fn() + Send + Sync>) -> notify::Result<RecommendedWatcher>,
    ) -> Self {
        let targets = Targets::default();
        let watcher = native(targets.clone(), changed.clone())
            .inspect_err(|error| unwatched("files", error))
            .ok();
        Self {
            watcher,
            changed,
            poll: None,
            folders: BTreeSet::new(),
            targets,
        }
    }

    pub fn bind(&mut self, paths: impl IntoIterator<Item = PathBuf>, proposals: bool) {
        let paths: BTreeSet<_> = paths
            .into_iter()
            .flat_map(|path| {
                let resolved = std::fs::canonicalize(&path).ok();
                // Keep the original name (atomic replacement) and the resolved
                // name (a save at the target of a symlink).
                let original = path
                    .parent()
                    .and_then(|parent| std::fs::canonicalize(parent).ok())
                    .and_then(|parent| Some(parent.join(path.file_name()?)))
                    .unwrap_or(path);
                std::iter::once(original).chain(resolved)
            })
            .collect();
        let folders: BTreeSet<_> = paths
            .iter()
            .flat_map(|path| {
                let parent = path
                    .parent()
                    .and_then(|parent| parent.ancestors().find(|ancestor| ancestor.is_dir()));
                // The profile folder also reports creation or replacement of the journal.
                let journal = (proposals && path.is_dir()).then_some(path.as_path());
                parent.into_iter().chain(journal).map(Path::to_path_buf)
            })
            .collect();
        *self.targets.recover_lock() = paths;
        for previous in self.folders.difference(&folders) {
            if let Some(watcher) = &mut self.watcher {
                let _ = watcher.unwatch(previous);
            }
        }
        self.folders.retain(|folder| folders.contains(folder));
        let mut missed = self.watcher.is_none();
        for folder in folders {
            if self.folders.contains(&folder) {
                continue;
            }
            let Some(watcher) = &mut self.watcher else { break };
            match watcher.watch(&folder, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    self.folders.insert(folder);
                }
                Err(error) => {
                    // Once: every refresh tries again.
                    if self.poll.is_none() {
                        unwatched("a folder", &error);
                    }
                    missed = true;
                }
            }
        }
        if !proposals || !missed {
            self.poll = None;
        } else if self.poll.is_none() {
            let targets = self.targets.clone();
            let changed = self.changed.clone();
            self.poll = poll(
                move || {
                    let folders = targets.recover_lock().clone();
                    folders.iter().map(|folder| additions(folder)).collect::<Vec<_>>()
                },
                move || changed(),
            );
        }
    }
}

fn native(
    targets: Targets,
    changed: Arc<dyn Fn() + Send + Sync>,
    proposals: bool,
) -> notify::Result<RecommendedWatcher> {
    notify::recommended_watcher(move |event: notify::Result<Event>| {
        let Ok(event) = event else { return };
        if matches!(event.kind, EventKind::Access(_))
            && !matches!(
                event.kind,
                EventKind::Access(notify::event::AccessKind::Close(notify::event::AccessMode::Write))
            )
        {
            return;
        }
        let targets = targets.recover_lock();
        if event.need_rescan()
            || event.paths.iter().any(|path| {
                targets.iter().any(|target| {
                    path == target
                        || target.starts_with(path)
                        || proposals
                            && path.parent() == Some(target.as_path())
                            && path.extension().is_some_and(|extension| extension == "json")
                })
            })
        {
            changed();
        }
    })
}

/// Keep the system's reason in the engine's log. Only its number: the text can name a file.
pub(crate) fn unwatched(what: &str, error: &notify::Error) {
    use std::io::Write;
    let reason = match &error.kind {
        notify::ErrorKind::Io(error) => error.raw_os_error(),
        notify::ErrorKind::MaxFilesWatch => {
            let _ = writeln!(
                std::io::stderr(),
                "ibis: no watcher for {what}: the system's limit is reached"
            );
            return;
        }
        _ => None,
    };
    let reason = reason.map_or_else(|| "unknown".into(), |code| code.to_string());
    let _ = writeln!(std::io::stderr(), "ibis: no watcher for {what}: system error {reason}");
}

/// Polling ends when this is dropped.
pub(crate) struct Poll(#[expect(dead_code, reason = "held")] Arc<()>);

/// Call `changed` whenever `look` sees something else.
fn poll<T: PartialEq + Send + 'static>(
    look: impl Fn() -> T + Send + 'static,
    changed: impl Fn() + Send + 'static,
) -> Option<Poll> {
    let mut before = look();
    regularly(move || {
        let now = look();
        if before != now {
            before = now;
            changed();
        }
    })
}

pub(crate) fn regularly(mut look: impl FnMut() + Send + 'static) -> Option<Poll> {
    let held = Arc::new(());
    let wanted = Arc::downgrade(&held);
    std::thread::Builder::new()
        .name("ibis-poll".into())
        .spawn(move || {
            loop {
                std::thread::sleep(POLL);
                if wanted.strong_count() == 0 {
                    return;
                }
                look();
            }
        })
        .ok()?;
    Some(Poll(held))
}

type Addition = (PathBuf, u64, Option<SystemTime>);

/// None while the folder can't be read, which is not the same as an empty one.
fn additions(folder: &Path) -> Option<BTreeSet<Addition>> {
    let entries = std::fs::read_dir(folder).ok()?.flatten();
    Some(
        entries
            .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "json"))
            .filter_map(|entry| {
                let about = entry.metadata().ok()?;
                Some((entry.path(), about.len(), about.modified().ok()))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::method::{Deadline, ShellMethod, Turn};
    use std::time::Instant;

    #[test]
    fn read_watches_snapshot_wake_and_time_out_outside_delivery_turns() {
        let changes = Changes::default();
        for (method, generation) in [
            (ShellMethod::SettingsWatch, changes.settings),
            (ShellMethod::LibraryWatch, changes.libraries),
        ] {
            assert_eq!(method.turn(), Turn::Read);
            assert_eq!(method.deadline(), Deadline::Watch);
            let initial = generation.wait(0, Duration::ZERO, None);
            assert_ne!(initial, 0);
            let (waiting, ready) = std::sync::mpsc::channel();
            let next = std::thread::scope(|scope| {
                let handle = scope.spawn(|| {
                    waiting.send(()).unwrap();
                    generation.wait(initial, Duration::from_secs(2), None)
                });
                ready.recv().unwrap();
                generation.advance();
                handle.join().unwrap()
            });
            assert_ne!(next, initial);
            let budget = Duration::from_millis(10);
            let started = Instant::now();
            assert_eq!(generation.wait(next, budget, None), next);
            assert!(started.elapsed() >= budget);
        }
    }

    #[test]
    fn library_and_proposal_file_events_wake_their_watch() {
        let temp = tempfile::tempdir().unwrap();
        let library = temp.path().join("invented.bib");
        let proposals = temp.path().join("proposals");
        std::fs::create_dir(&proposals).unwrap();
        for (target, file, is_journal) in [
            (library.clone(), library, false),
            (proposals.clone(), proposals.join("0123456789abcdef.json"), true),
        ] {
            let changes = Arc::new(Generation::default());
            let notify = changes.clone();
            let changed = move || notify.advance();
            let mut files = if is_journal {
                Files::additions(changed)
            } else {
                Files::libraries(changed).unwrap()
            };
            files.bind([target], is_journal);
            let after = changes.wait(0, Duration::ZERO, None);
            std::fs::write(file, "invented contents").unwrap();
            assert_ne!(changes.wait(after, Duration::from_secs(5), None), after);
        }
    }

    #[test]
    fn waiting_additions_are_noticed_when_the_system_has_no_watcher_left() {
        let temp = tempfile::tempdir().unwrap();
        let proposals = temp.path().join("proposals");
        let changes = Arc::new(Generation::default());
        let notify = changes.clone();
        let none_left = |_, _| Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
        let mut files = Files::start(Arc::new(move || notify.advance()), none_left);
        files.bind([proposals.clone()], true);
        std::fs::create_dir(&proposals).unwrap();
        let addition = proposals.join("0123456789abcdef.json");
        for contents in [Some("invented"), Some("answered"), None] {
            let after = changes.wait(0, Duration::ZERO, None);
            match contents {
                Some(contents) => std::fs::write(&addition, contents).unwrap(),
                None => std::fs::remove_file(&addition).unwrap(),
            }
            assert_ne!(changes.wait(after, Duration::from_secs(20), None), after);
        }
        // The next bind that is fully watched stops looking.
        files.watcher = native(files.targets.clone(), files.changed.clone(), true).ok();
        files.bind([proposals], true);
        assert!(files.poll.is_none());
    }
}

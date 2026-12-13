//! Long reads use a generation and a condition variable, outside delivery turns.
use ibis_os::sync::MutexExt;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Changes {
    pub settings: Arc<Generation>,
    pub libraries: Arc<Generation>,
    pub ai: Arc<Generation>,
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

/// The settings owner already watches settings and their backups. These
/// registrations follow the files that a dedicated watch connection reads.
pub(super) struct Files {
    watcher: RecommendedWatcher,
    folders: BTreeSet<PathBuf>,
    targets: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Files {
    pub fn new(changes: Arc<Generation>, proposals: bool) -> notify::Result<Self> {
        let targets = Arc::new(Mutex::new(BTreeSet::<PathBuf>::new()));
        let watched = targets.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let Ok(event) = event else { return };
            if matches!(event.kind, EventKind::Access(_))
                && !matches!(
                    event.kind,
                    EventKind::Access(notify::event::AccessKind::Close(notify::event::AccessMode::Write))
                )
            {
                return;
            }
            let targets = watched.recover_lock();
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
                changes.advance();
            }
        })?;
        Ok(Self {
            watcher,
            folders: BTreeSet::new(),
            targets,
        })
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
            let _ = self.watcher.unwatch(previous);
        }
        self.folders.retain(|folder| folders.contains(folder));
        for folder in folders {
            if !self.folders.contains(&folder) && self.watcher.watch(&folder, RecursiveMode::NonRecursive).is_ok() {
                self.folders.insert(folder);
            }
        }
    }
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
            (ShellMethod::AiAdditionsWatch, changes.ai),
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
            let mut files = Files::new(changes.clone(), is_journal).unwrap();
            files.bind([target], is_journal);
            let after = changes.wait(0, Duration::ZERO, None);
            std::fs::write(file, "invented contents").unwrap();
            assert_ne!(changes.wait(after, Duration::from_secs(5), None), after);
        }
    }
}

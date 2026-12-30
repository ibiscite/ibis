//! Files whose changes a window is told about.
use ibis_os::sync::MutexExt;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// How often settings and waiting additions are looked at when the system can't report their changes.
/// Linux gives each person 128 watchers for all apps together, so one can be missing at any time.
const POLL: Duration = Duration::from_secs(2);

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
                let resolved = ibis_sources::real_path(&path).ok();
                // Keep the original name (atomic replacement) and the resolved
                // name (a save at the target of a symlink).
                let original = path
                    .parent()
                    .and_then(|parent| ibis_sources::real_path(parent).ok())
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
            let (notify, changes) = std::sync::mpsc::channel();
            let changed = move || {
                let _ = notify.send(());
            };
            let mut files = if is_journal {
                Files::additions(changed)
            } else {
                Files::libraries(changed).unwrap()
            };
            files.bind([target], is_journal);
            std::fs::write(file, "invented contents").unwrap();
            changes.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    }

    #[test]
    fn waiting_additions_are_noticed_when_the_system_has_no_watcher_left() {
        let temp = tempfile::tempdir().unwrap();
        let proposals = temp.path().join("proposals");
        let (notify, changes) = std::sync::mpsc::channel();
        let none_left = |_, _| Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
        let mut files = Files::start(
            Arc::new(move || {
                let _ = notify.send(());
            }),
            none_left,
        );
        files.bind([proposals.clone()], true);
        std::fs::create_dir(&proposals).unwrap();
        let addition = proposals.join("0123456789abcdef.json");
        for contents in [Some("invented"), Some("answered"), None] {
            match contents {
                Some(contents) => std::fs::write(&addition, contents).unwrap(),
                None => std::fs::remove_file(&addition).unwrap(),
            }
            changes.recv_timeout(Duration::from_secs(20)).unwrap();
            changes.try_iter().for_each(drop);
        }
        // The next bind that is fully watched stops looking.
        files.watcher = native(files.targets.clone(), files.changed.clone(), true).ok();
        files.bind([proposals], true);
        assert!(files.poll.is_none());
    }
}

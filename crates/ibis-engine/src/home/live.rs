//! A checked document's list goes stale when the document or a bibliography
//! behind it is saved again, and the Library page when its file is. The window
//! hears of that once per save and reads again, offline. Ibis's own changes end
//! in a new reading, which starts over.
use crate::picker::watches::Files;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, SystemTime};

/// How long the files are quiet before they are read again. A program that
/// writes a large list in place would otherwise be read halfway.
const QUIET: Duration = Duration::from_millis(250);

type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    let about = std::fs::metadata(path).ok()?;
    Some((about.len(), about.modified().ok()))
}

/// The files a report or a page was made from, as they were before they were read.
#[derive(Clone, Default)]
pub(super) struct Sources {
    files: Vec<(PathBuf, Option<Stamp>)>,
}

impl Sources {
    pub fn new(files: impl IntoIterator<Item = PathBuf>) -> Self {
        let files = files.into_iter().map(|path| (stamp(&path), path));
        Self {
            files: files.map(|(stamp, path)| (path, stamp)).collect(),
        }
    }

    /// These files, as they were at the earlier look where that had them.
    pub fn since(mut self, earlier: &Self) -> Self {
        for (path, now) in &mut self.files {
            if let Some((_, before)) = earlier.files.iter().find(|(known, _)| known == path) {
                *now = *before;
            }
        }
        self
    }

    /// The same files as they are now.
    pub fn again(&self) -> Self {
        Self::new(self.paths().cloned())
    }

    /// The first file: for a report, the document.
    pub fn first(&self) -> Option<&Path> {
        self.paths().next().map(PathBuf::as_path)
    }

    /// Whether a file was saved since the last look. One that is gone may be
    /// between two steps of a save, so it counts only once it is back.
    pub fn saved_again(&mut self) -> bool {
        let mut saved = false;
        for (path, before) in &mut self.files {
            let now = stamp(path);
            if now.is_some() && now != *before {
                *before = now;
                saved = true;
            }
        }
        saved
    }

    fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.files.iter().map(|(path, _)| path)
    }
}

/// Watches the files of what is on screen. Without a watcher it stays as it
/// was until the person asks again.
#[derive(Default)]
pub(super) struct Watch {
    files: Option<Files>,
    bound: Vec<PathBuf>,
    dirty: Arc<AtomicBool>,
    writes: Arc<Writes>,
}

#[derive(Default)]
struct Writes {
    seen: AtomicU64,
    waiting: AtomicBool,
}

impl Writes {
    /// Something was written. `rested` is told once nothing more is.
    fn one(self: &Arc<Self>, rested: impl Fn() + Send + 'static) {
        self.seen.fetch_add(1, Ordering::AcqRel);
        if self.waiting.swap(true, Ordering::AcqRel) {
            return;
        }
        let writes = Arc::clone(self);
        std::thread::spawn(move || {
            let mut seen = writes.seen.load(Ordering::Acquire);
            loop {
                std::thread::sleep(QUIET);
                let now = writes.seen.load(Ordering::Acquire);
                if now == seen {
                    break;
                }
                seen = now;
            }
            // A write from here on starts a wait of its own.
            writes.waiting.store(false, Ordering::Release);
            rested();
        });
    }
}

impl Watch {
    /// Follow these files, and say whether something was written near one.
    pub fn stirred(&mut self, sources: Option<&Sources>, wake: impl Fn() + Send + Sync + 'static) -> bool {
        let Some(sources) = sources.filter(|sources| !sources.files.is_empty()) else {
            *self = Self::default();
            return false;
        };
        if !sources.paths().eq(&self.bound) {
            let (dirty, writes) = (self.dirty.clone(), self.writes.clone());
            let wake = Arc::new(wake);
            let written = move || {
                let (dirty, wake) = (dirty.clone(), wake.clone());
                writes.one(move || {
                    if !dirty.swap(true, Ordering::AcqRel) {
                        wake();
                    }
                });
            };
            if self.files.is_none() {
                self.files = Files::libraries(written.clone());
            }
            self.bound = sources.paths().cloned().collect();
            if let Some(files) = &mut self.files {
                files.bind(self.bound.iter().cloned(), false);
            }
            // A save during the check came before the watcher.
            written();
        }
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

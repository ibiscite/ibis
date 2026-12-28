//! A checked document's list goes stale when the document or a bibliography
//! behind it is saved again. The window hears of that once per save and checks
//! again, offline. Ibis's own changes end in a new report, which starts over.
use crate::picker::watches::Files;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::SystemTime;

type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    let about = std::fs::metadata(path).ok()?;
    Some((about.len(), about.modified().ok()))
}

/// The files a report was made from, as they were before they were read.
#[derive(Clone)]
pub(super) struct Sources {
    pub document: String,
    files: Vec<(PathBuf, Option<Stamp>)>,
}

impl Sources {
    pub fn new(document: &str, others: impl IntoIterator<Item = PathBuf>) -> Self {
        let files = std::iter::once(PathBuf::from(document)).chain(others);
        Self {
            document: document.to_owned(),
            files: files.map(|path| (path.clone(), stamp(&path))).collect(),
        }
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

/// Watches the files of the report on screen. Without a watcher the list
/// stays as it was until the person checks again.
#[derive(Default)]
pub(super) struct Watch {
    files: Option<Files>,
    bound: Vec<PathBuf>,
    dirty: Arc<AtomicBool>,
}

impl Watch {
    /// Follow these files, and say whether something was written near one.
    pub fn stirred(&mut self, sources: Option<&Sources>, wake: impl Fn() + Send + Sync + 'static) -> bool {
        let Some(sources) = sources else {
            *self = Self::default();
            return false;
        };
        if !sources.paths().eq(&self.bound) {
            if self.files.is_none() {
                let dirty = self.dirty.clone();
                self.files = Files::libraries(move || {
                    if !dirty.swap(true, Ordering::AcqRel) {
                        wake();
                    }
                });
            }
            self.bound = sources.paths().cloned().collect();
            if let Some(files) = &mut self.files {
                files.bind(self.bound.iter().cloned(), false);
            }
            // A save during the check came before the watcher.
            self.dirty.store(true, Ordering::Release);
        }
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

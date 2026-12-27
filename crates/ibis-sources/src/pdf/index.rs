//! A local queue and a private text cache, keyed by the validated PDF revision.
//! A worker owns extraction. A request only records work or reads a checkpoint.
#![allow(
    clippy::disallowed_methods,
    reason = "This module owns the engine's private queue and cache files. Original PDFs use LocalPdf's bounded source reads."
)]

use super::{LocalPdf, MAX_ANSWER_BYTES, MAX_TEXT_BYTES, PdfDocument, PdfReader, PdfRevision, PdfStamp, Refusal};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

const MAX_JOBS: usize = 64;
const MAX_JOB_BYTES: u64 = 32 * 1024;
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IndexProgress {
    pub waiting: usize,
    pub ready: usize,
    pub failed: usize,
    pub ocr_page: Option<u32>,
    pub ocr_pages: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct Job {
    file: PathBuf,
    stamp: PdfStamp,
    state: State,
}

#[derive(Serialize, Deserialize)]
enum State {
    Waiting,
    Ocr { done: u32, total: u32 },
    Ready,
    Failed(Refusal),
}

impl State {
    fn pending(&self) -> bool {
        matches!(self, Self::Waiting | Self::Ocr { .. })
    }
}

#[derive(Clone)]
pub struct PdfIndex(Arc<Queue>);

type CachedRead = (PdfStamp, Result<PdfDocument, Refusal>);

struct Queue {
    root: PathBuf,
    reader: PdfReader,
    working: AtomicBool,
}

impl PdfIndex {
    pub(super) fn new(root: PathBuf, reader: PdfReader) -> Self {
        let index = Self(Arc::new(Queue {
            root,
            reader,
            working: AtomicBool::new(false),
        }));
        if index.0.root.is_dir() {
            index.wake();
        }
        index
    }

    /// Schedule this revision, if it wasn't scheduled before.
    pub fn enqueue(&self, path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<bool, Refusal> {
        let stamp = LocalPdf::open(path, cancelled.clone())?.stamp();
        if cancelled() {
            return Err(Refusal::TimedOut);
        }
        self.0.directory().map_err(|_| Refusal::Unavailable)?;
        let lock = open_private(&self.0.root.join("queue.lock")).map_err(|_| Refusal::Unavailable)?;
        self.enqueue_revision(path, stamp, lock, false)
    }

    fn enqueue_revision(&self, path: &Path, stamp: PdfStamp, lock: File, refresh: bool) -> Result<bool, Refusal> {
        let lock = FileLock::acquire(lock, Duration::from_millis(100)).map_err(|_| Refusal::Unavailable)?;
        let entry = self.0.entry(path, stamp);
        let queued = match read::<Job>(&entry, MAX_JOB_BYTES) {
            Some(job)
                if (refresh && matches!(job.state, State::Ready))
                    || matches!(job.state, State::Failed(reason) if retryable(reason)) =>
            {
                self.0.save(
                    &entry,
                    &Job {
                        file: path.to_owned(),
                        stamp,
                        state: State::Waiting,
                    },
                )?;
                true
            }
            Some(_) => false,
            None => {
                self.0.make_room()?;
                self.0.save(
                    &entry,
                    &Job {
                        file: path.to_owned(),
                        stamp,
                        state: State::Waiting,
                    },
                )?;
                true
            }
        };
        drop(lock);
        self.wake();
        Ok(queued)
    }

    pub fn progress(&self) -> IndexProgress {
        let mut status = IndexProgress::default();
        for (_, job) in self.0.jobs() {
            match job.state {
                State::Waiting => status.waiting += 1,
                State::Ready => status.ready += 1,
                State::Failed(_) => status.failed += 1,
                State::Ocr { done, total } => {
                    status.waiting += 1;
                    status.ocr_page = Some(done);
                    status.ocr_pages = Some(total);
                }
            }
        }
        status
    }

    pub(super) fn cached(
        &self,
        path: &Path,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        expected: Option<&PdfRevision>,
    ) -> Result<Option<CachedRead>, Refusal> {
        if !self.0.root.is_dir() {
            return Ok(None);
        }
        let stamp = LocalPdf::open(path, cancelled)?.stamp();
        let entry = self.0.entry(path, stamp);
        let Some(job): Option<Job> = read(&entry, MAX_JOB_BYTES) else {
            return Ok(None);
        };
        if job.file != path || job.stamp != stamp {
            return Ok(None);
        }
        let cached = match job.state {
            State::Ready => {
                let ready = checkpoint(&entry.with_extension("text"), expected).filter(valid);
                if ready.is_none() && expected.is_some() {
                    // Identical file metadata does not identify the same words. Rebuild
                    // with the worker so scans can go through OCR again too.
                    let lock = open_private(&self.0.root.join("queue.lock")).map_err(|_| Refusal::Unavailable)?;
                    self.enqueue_revision(path, stamp, lock, true)?;
                    Some(Err(Refusal::Indexing))
                } else {
                    ready.map(Ok)
                }
            }
            State::Failed(reason) => Some(Err(reason)),
            State::Waiting | State::Ocr { .. } => Some(Err(Refusal::Indexing)),
        };
        Ok(cached.map(|answer| (stamp, answer)))
    }

    fn wake(&self) {
        if self.0.working.swap(true, Ordering::AcqRel) {
            return;
        }
        let queue = Arc::downgrade(&self.0);
        if std::thread::Builder::new()
            .name("ibis-pdf-index".into())
            .spawn(move || {
                let mut lease = None;
                while let Some(owner) = queue.upgrade() {
                    if lease.is_none()
                        && let Ok(lock) = open_private(&owner.root.join("worker.lock"))
                        && let Ok(lock) = FileLock::acquire(lock, Duration::ZERO)
                    {
                        lease = Some(lock);
                    }
                    let job = owner.next();
                    if job.is_none() {
                        owner.working.store(false, Ordering::Release);
                        if owner.next().is_none() || owner.working.swap(true, Ordering::AcqRel) {
                            return;
                        }
                    }
                    if lease.is_some()
                        && let Some((entry, mut job)) = job
                    {
                        let outcome = owner.extract(&entry, &mut job);
                        job.state = match outcome {
                            Ok(()) => State::Ready,
                            Err(refusal) => State::Failed(refusal),
                        };
                        if owner.save(&entry, &job).is_ok() {
                            if !outcome.is_err_and(retryable) {
                                let _ = fs::remove_file(entry.with_extension("partial"));
                            }
                            continue;
                        }
                    }
                    drop(owner);
                    std::thread::sleep(POLL);
                }
            })
            .is_err()
        {
            self.0.working.store(false, Ordering::Release);
        }
    }
}

impl Queue {
    fn directory(&self) -> io::Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.root)
    }

    fn entry(&self, file: &Path, stamp: PdfStamp) -> PathBuf {
        let mut identity = file.as_os_str().as_encoded_bytes().to_vec();
        identity.push(0);
        identity.extend(serde_json::to_vec(&stamp).unwrap_or_default());
        self.root
            .join(format!("{}.job", Fingerprint::of_bytes(&identity).as_str()))
    }

    fn jobs(&self) -> impl Iterator<Item = (PathBuf, Job)> {
        fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .take(MAX_JOBS * 4)
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "job"))
            .filter_map(|path| read(&path, MAX_JOB_BYTES).map(|job| (path, job)))
            .take(MAX_JOBS)
    }

    fn next(&self) -> Option<(PathBuf, Job)> {
        self.jobs()
            .filter(|(_, job)| job.state.pending())
            .min_by_key(|(path, job)| (!matches!(job.state, State::Ocr { .. }), modified(path)))
    }

    fn make_room(&self) -> Result<(), Refusal> {
        let jobs: Vec<_> = self.jobs().collect();
        if jobs.len() < MAX_JOBS {
            return Ok(());
        }
        let Some((oldest, _)) = jobs
            .iter()
            .filter(|(_, job)| !job.state.pending())
            .min_by_key(|(path, _)| modified(path))
        else {
            return Err(Refusal::Unavailable);
        };
        // Remove the text first. Until the job is removed, the read path can
        // still obtain fresh text from the file.
        for extension in ["text", "partial", "job"] {
            match fs::remove_file(oldest.with_extension(extension)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(Refusal::Unavailable),
            }
        }
        Ok(())
    }

    fn save(&self, path: &Path, data: &impl Serialize) -> Result<(), Refusal> {
        let bytes = serde_json::to_vec(data).map_err(|_| Refusal::Unavailable)?;
        AtomicFile::new(path, &bytes)
            .and_then(AtomicFile::replace)
            .map_err(|_| Refusal::Unavailable)
    }

    fn extract(&self, entry: &Path, job: &mut Job) -> Result<(), Refusal> {
        let current = || {
            let pdf = LocalPdf::open(&job.file, Arc::new(|| false))?;
            (pdf.stamp() == job.stamp).then_some(pdf).ok_or(Refusal::NotLocal)
        };
        let revision = PdfRevision::read(&job.file, Arc::new(|| false))?;
        if revision.stamp != job.stamp {
            return Err(Refusal::NotLocal);
        }
        let publish = |document: &PdfDocument| {
            let after = PdfRevision::read(&job.file, Arc::new(|| false))?;
            if !revision.matches_snapshot(after.stamp, &after.content) {
                return Err(Refusal::NotLocal);
            }
            self.save(&entry.with_extension("text"), &(&revision.content, document))
        };
        // If a process stopped after saving text but before the job receipt,
        // the finished text is already a complete checkpoint.
        if checkpoint(&entry.with_extension("text"), Some(&revision))
            .as_ref()
            .is_some_and(valid)
        {
            return Ok(());
        }
        let partial = entry.with_extension("partial");
        let mut document = match checkpoint(&partial, Some(&revision)) {
            Some(document) if self.reader.ocr.is_some() => document,
            _ => match self
                .reader
                .read_uncached(&job.file, false, Arc::new(|| false), &mut None)
            {
                Ok(document) => return publish(&document),
                Err(Refusal::NoText) if self.reader.ocr.is_some() => {
                    self.reader
                        .read_uncached(&job.file, true, Arc::new(|| false), &mut None)?
                }
                Err(refusal) => return Err(refusal),
            },
        };
        let pages = document.text.get_or_insert_with(Vec::new);
        let mut total: usize = pages.iter().map(String::len).sum();
        let done = pages.len() as u32;
        job.state = State::Ocr {
            done,
            total: document.pages,
        };
        self.save(entry, job)?;
        for page in (done + 1)..=document.pages {
            let text = self.reader.ocr_page(current()?, page)?;
            current()?;
            total = total.saturating_add(text.len());
            if total > MAX_TEXT_BYTES {
                return Err(Refusal::TooLarge);
            }
            document.text.get_or_insert_with(Vec::new).push(text);
            job.state = State::Ocr {
                done: page,
                total: document.pages,
            };
            self.save(&partial, &(&revision.content, &document))?;
            self.save(entry, job)?;
        }
        current()?;
        if !valid(&document) {
            return Err(Refusal::NoText);
        }
        document.revision = Fingerprint::of_bytes(&serde_json::to_vec(&document).map_err(|_| Refusal::Damaged)?);
        publish(&document)
    }
}

/// Keep the proof and the text in one atomic checkpoint, even across OCR restarts.
fn checkpoint(path: &Path, expected: Option<&PdfRevision>) -> Option<PdfDocument> {
    let (content, document): (Fingerprint, PdfDocument) = read(path, MAX_ANSWER_BYTES)?;
    expected.is_none_or(|pdf| pdf.content == content).then_some(document)
}

fn retryable(refusal: Refusal) -> bool {
    matches!(refusal, Refusal::TimedOut | Refusal::Unavailable)
}

fn valid(document: &PdfDocument) -> bool {
    (1..=super::MAX_PAGES).contains(&document.pages)
        && document
            .labels
            .as_ref()
            .is_none_or(|labels| labels.len() == document.pages as usize)
        && document.text.as_ref().is_some_and(|pages| {
            pages.len() == document.pages as usize
                && pages.iter().map(String::len).sum::<usize>() <= MAX_TEXT_BYTES
                && pages.iter().any(|page| crate::reading::has_searchable_text(page))
        })
}

fn read<T: DeserializeOwned>(path: &Path, limit: u64) -> Option<T> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    serde_json::from_reader(File::open(path).ok()?.take(limit)).ok()
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    path.metadata().ok()?.modified().ok()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    #[test]
    fn enqueue_unlocks_before_an_inherited_descriptor_closes() {
        check_enqueue_unlocks(false);
    }

    #[test]
    fn failed_enqueue_unlocks_before_an_inherited_descriptor_closes() {
        check_enqueue_unlocks(true);
    }

    #[allow(clippy::unwrap_used)]
    fn check_enqueue_unlocks(fail_save: bool) {
        let folder = tempfile::tempdir().unwrap();
        let scratch = folder.path().canonicalize().unwrap();
        let queue = scratch.join("index");
        let index = PdfIndex::new(queue.clone(), PdfReader::new(scratch.join("unused-extractor")));
        // Keep the worker idle so only the two enqueues touch the queue.
        index.0.working.store(true, Ordering::Release);
        index.0.directory().unwrap();
        let pdf = scratch.join("first.pdf");
        let next = scratch.join("next.pdf");
        fs::write(&pdf, b"%PDF-1.7\n").unwrap();
        fs::write(&next, b"%PDF-1.7\n").unwrap();
        let stamp = LocalPdf::open(&pdf, Arc::new(|| false)).unwrap().stamp();
        if fail_save {
            // A job file cannot replace a directory.
            fs::create_dir(index.0.entry(&pdf, stamp)).unwrap();
        }
        let lock = open_private(&queue.join("queue.lock")).unwrap();
        let inherited = lock.try_clone().unwrap();
        let expected = if fail_save { Err(Refusal::Unavailable) } else { Ok(true) };
        assert_eq!(index.enqueue_revision(&pdf, stamp, lock, false), expected);
        assert_eq!(index.enqueue(&next, Arc::new(|| false)), Ok(true));
        drop(inherited);
    }

    #[test]
    fn queued_pdf_survives_a_disconnected_request_and_a_reopened_queue() {
        let folder = tempfile::tempdir().unwrap();
        let scratch = folder.path().canonicalize().unwrap();
        let queue = scratch.join("index");
        fs::create_dir(&queue).unwrap();
        let lock = open_private(&queue.join("worker.lock")).unwrap();
        lock.try_lock().unwrap();
        let extractor = scratch.join("invented-extractor");
        fs::write(&extractor, "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":[\"7\"],\"text\":[\"Invented paper\"]}}'\n").unwrap();
        fs::set_permissions(&extractor, fs::Permissions::from_mode(0o700)).unwrap();
        let pdf = scratch.join("invented.pdf");
        fs::write(&pdf, b"%PDF-1.7\n").unwrap();

        let reader = PdfReader::new(extractor.clone()).with_index(queue.clone(), None);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        assert_eq!(
            reader
                .index()
                .unwrap()
                .enqueue(&pdf, Arc::new(move || stop.load(Ordering::Acquire))),
            Ok(true)
        );
        let stamp = LocalPdf::open(&pdf, Arc::new(|| false)).unwrap().stamp();
        let mut observed = None;
        assert_eq!(
            reader.read_stamped(&pdf, false, Arc::new(|| false), None, &mut observed),
            Err(Refusal::Indexing)
        );
        assert_eq!(observed, Some(stamp));
        cancelled.store(true, Ordering::Release);
        drop(reader);
        let reopened = PdfReader::new(extractor).with_index(queue, None);
        drop(lock);

        let deadline = Instant::now() + Duration::from_secs(5);
        while reopened.index().unwrap().progress().waiting > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(reopened.index().unwrap().progress().ready, 1);
        assert_eq!(
            reopened
                .read_stamped(&pdf, false, Arc::new(|| false), None, &mut observed)
                .unwrap()
                .text,
            Some(vec!["Invented paper".into()])
        );
        assert_eq!(observed, Some(stamp));

        // A new attachment id must never pair the previous text with a
        // different document that happens to keep the same file metadata.
        let modified = fs::metadata(&pdf).unwrap().modified().unwrap();
        let program = scratch.join("invented-extractor");
        let new_text = fs::read_to_string(&program)
            .unwrap()
            .replace("Invented paper", "Revised paper");
        fs::write(&program, new_text).unwrap();
        fs::write(&pdf, b"%PDF-1.6\n").unwrap();
        File::options()
            .write(true)
            .open(&pdf)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let revision = PdfRevision::read(&pdf, Arc::new(|| false)).unwrap();
        assert_eq!(stamp, revision.stamp);
        let explicit = || reopened.read_stamped(&pdf, false, Arc::new(|| false), Some(&revision), &mut None);
        assert_eq!(explicit(), Err(Refusal::Indexing));
        let deadline = Instant::now() + Duration::from_secs(5);
        while reopened.index().unwrap().progress().waiting > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(explicit().unwrap().text, Some(vec!["Revised paper".into()]));
    }
}

//! A connection owns its handles, pending replies and cancellation signals.
//! No child I/O is performed on the ordered request stream.
use super::*;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

const MAX_VIEWS: usize = 16;
const MAX_JOBS: usize = 32;
const WORKERS: usize = 2;
static NEXT_VIEW: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct PreviewView(u64);

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct PreviewJob {
    pub view: PreviewView,
    pub generation: u64,
    pub id: u64,
}

pub struct PreviewResponse {
    pub job: PreviewJob,
    pub result: Result<PreviewResult, PreviewError>,
}

#[derive(Default)]
struct View {
    generation: u64,
    document: Option<Installed>,
}

// Two views may share every pixel while only one belongs to a reference.
struct Installed {
    document: Arc<Document>,
    info: Arc<PreviewDocument>,
}

enum Completion {
    Opened(Installed),
    PageWork(PreviewResult),
}

struct Pending {
    cancel: Cancellation,
    deadline: Instant,
    rx: mpsc::Receiver<Result<Completion, PreviewError>>,
    _permit: Permit,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub struct PreviewSession {
    engine: Engine,
    shared: Arc<Shared>,
    queue: Queue,
    views: HashMap<PreviewView, View>,
    jobs: HashMap<PreviewJob, Pending>,
    next: u64,
}

impl PreviewSession {
    pub(super) fn new(engine: Engine, shared: Arc<Shared>, queue: Queue) -> Self {
        Self {
            engine,
            shared,
            queue,
            views: HashMap::new(),
            jobs: HashMap::new(),
            next: 0,
        }
    }

    pub(crate) fn use_engine(&mut self, engine: &Engine) {
        self.engine = engine.clone();
    }

    pub fn view(&mut self) -> Result<PreviewView, PreviewError> {
        if self.views.len() >= MAX_VIEWS {
            return Err(RenderError::Busy.into());
        }
        let view = PreviewView(NEXT_VIEW.fetch_add(1, Ordering::Relaxed));
        self.views.insert(view, View::default());
        Ok(view)
    }

    pub fn document(&self, view: PreviewView, generation: u64) -> Result<&PreviewDocument, PreviewError> {
        self.views
            .get(&view)
            .filter(|current| current.generation == generation)
            .and_then(|current| current.document.as_ref())
            .map(|installed| installed.info.as_ref())
            .ok_or(PreviewError::Stale)
    }

    /// Opening or switching takes a strictly newer generation. Page jobs
    /// belong to exactly one successful open. A late completion can never repoint it.
    pub fn start(&mut self, view: PreviewView, generation: u64, work: PreviewWork) -> Result<PreviewJob, PreviewError> {
        self.start_notifying(view, generation, work, |_| {})
    }

    pub(super) fn start_notifying(
        &mut self,
        view: PreviewView,
        generation: u64,
        work: PreviewWork,
        ready: impl FnOnce(u64) + Send + 'static,
    ) -> Result<PreviewJob, PreviewError> {
        let current = self.views.get_mut(&view).ok_or(PreviewError::Stale)?;
        let opening = matches!(work, PreviewWork::Open(_) | PreviewWork::OpenConfigured { .. });
        if opening {
            if generation <= current.generation {
                return Err(PreviewError::Stale);
            }
            self.jobs.retain(|job, _| job.view != view);
        } else if current.generation != generation || current.document.is_none() {
            return Err(PreviewError::Stale);
        }
        self.next = self.next.checked_add(1).ok_or(RenderError::Busy)?;
        let job = PreviewJob {
            view,
            generation,
            id: self.next,
        };
        let cancel = Cancellation::default();
        let deadline = Instant::now()
            + if opening
                || matches!(
                    work,
                    PreviewWork::Link { .. } | PreviewWork::Print(_) | PreviewWork::Labels | PreviewWork::ReadPage(_)
                )
            {
                OPEN_TIME
            } else {
                std::time::Duration::from_secs(5)
            };
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = Pending {
            cancel: cancel.clone(),
            deadline,
            rx,
            _permit: self.queue.reserve()?,
        };
        let engine = self.engine.clone();
        let shared = self.shared.clone();
        // Queued jobs must not keep an otherwise closed document alive.
        let document = current
            .document
            .as_ref()
            .map(|installed| Arc::downgrade(&installed.document));
        let priority = match work {
            PreviewWork::Tile { prefetch: false, .. } => 0,
            PreviewWork::Tile { prefetch: true, .. } => 2,
            _ => 1,
        };
        let task = Task {
            priority,
            // Link lookups only read the snapshot. They must not reserve the
            // renderer while the library opens or prevent visible tiles.
            revision: if opening || matches!(work, PreviewWork::Link { .. }) {
                None
            } else {
                current.document.as_ref().map(|d| d.info.revision.clone())
            },
            cancel: cancel.clone(),
            run: Box::new(move || {
                let send = |result| {
                    if tx.send(result).is_ok() {
                        ready(job.id);
                    }
                };
                if Instant::now() >= deadline {
                    send(Err(RenderError::Timeout.into()));
                    return;
                }
                let completion = match work {
                    PreviewWork::Open(_) | PreviewWork::OpenConfigured { .. } => {
                        let (target, printed, quote, library, profile) = match work {
                            PreviewWork::Open(target) => (target, None, None, None, None),
                            PreviewWork::OpenConfigured {
                                target,
                                printed,
                                quote,
                                library,
                                profile,
                            } => (target, printed, quote, library, profile),
                            _ => unreachable!(),
                        };
                        let file = matches!(target, PreviewTarget::File(_));
                        library
                            .as_ref()
                            .filter(|_| !file)
                            .map_or(Ok(()), |(path, source, view)| {
                                engine
                                    .open_chosen(path, Some(source), profile.as_deref(), *view, &cancel)
                                    .map(|_| ())
                            })
                            .map_err(PreviewError::from)
                            .and_then(|()| {
                                shared.open(&engine, target, printed.as_deref(), quote.as_deref(), &cancel, deadline)
                            })
                            .map(|(document, opened)| {
                                Completion::Opened(Installed {
                                    document,
                                    info: Arc::new(opened),
                                })
                            })
                    }
                    _ => document
                        .and_then(|doc| doc.upgrade())
                        .ok_or(PreviewError::Stale)
                        .and_then(|doc| doc.run(work, &engine, &cancel, deadline))
                        .map(Completion::PageWork),
                };
                send(if Instant::now() >= deadline {
                    Err(RenderError::Timeout.into())
                } else {
                    completion
                });
            }),
        };
        self.queue.push(task)?;
        if opening {
            current.generation = generation;
            current.document = None;
        }
        self.jobs.insert(job, pending);
        Ok(job)
    }

    /// The ordered writer calls this only after the worker signals completion.
    pub fn finish(&mut self, job: PreviewJob) -> Result<PreviewResponse, PreviewError> {
        let view = self
            .views
            .get_mut(&job.view)
            .filter(|v| v.generation == job.generation)
            .ok_or(PreviewError::Stale)?;
        let pending = self.jobs.remove(&job).ok_or(PreviewError::Stale)?;
        let result = match pending
            .rx
            .recv_timeout(pending.deadline.saturating_duration_since(Instant::now()))
        {
            Err(mpsc::RecvTimeoutError::Timeout) => Err(RenderError::Timeout.into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RenderError::Damaged.into()),
            Ok(result) => result.and_then(|done| match done {
                Completion::Opened(doc) => {
                    if !doc.info.attachment_current(&self.engine)? {
                        return Err(PreviewError::Stale);
                    }
                    let result = PreviewResult::Opened(doc.info.clone());
                    view.document = Some(doc);
                    Ok(result)
                }
                Completion::PageWork(result) => Ok(result),
            }),
        };
        Ok(PreviewResponse { job, result })
    }

    pub fn cancel(&mut self, job: PreviewJob) -> bool {
        self.jobs.remove(&job).is_some()
    }

    pub fn close(&mut self, view: PreviewView) -> bool {
        self.jobs.retain(|job, _| job.view != view);
        self.views.remove(&view).is_some()
    }
}

struct Task {
    priority: u8,
    revision: Option<Fingerprint>,
    cancel: Cancellation,
    run: Box<dyn FnOnce() + Send>,
}

#[derive(Default)]
struct Workers {
    waiting: VecDeque<Task>,
    active: usize,
    busy: Vec<Fingerprint>,
    outstanding: usize,
}

// Count undelivered completions too. A collection of idle connections cannot
// accumulate unlimited replies by taking turns filling the worker queue.
struct Permit(Arc<Mutex<Workers>>);

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.recover_lock().outstanding -= 1;
    }
}

#[derive(Default, Clone)]
pub(super) struct Queue(Arc<Mutex<Workers>>);

impl Queue {
    fn reserve(&self) -> Result<Permit, RenderError> {
        let mut workers = self.0.recover_lock();
        if workers.outstanding >= MAX_JOBS {
            return Err(RenderError::Busy);
        }
        workers.outstanding += 1;
        Ok(Permit(self.0.clone()))
    }

    fn push(&self, task: Task) -> Result<(), PreviewError> {
        let mut workers = self.0.recover_lock();
        workers.waiting.retain(|item| !item.cancel.is_cancelled());
        if workers.waiting.len() + workers.active >= MAX_JOBS {
            return Err(RenderError::Busy.into());
        }
        if workers.active < WORKERS {
            let queue = self.clone();
            thread::Builder::new()
                .name("ibis-preview".into())
                .spawn(move || queue.drain())
                .map_err(|_| RenderError::ResourceLimit)?;
            workers.active += 1;
        }
        let index = workers.waiting.partition_point(|item| item.priority <= task.priority);
        workers.waiting.insert(index, task);
        Ok(())
    }

    fn drain(&self) {
        loop {
            let task = {
                let mut workers = self.0.recover_lock();
                // Leave work for a busy document in priority order instead of
                // parking another worker behind its renderer mutex.
                let next = workers
                    .waiting
                    .iter()
                    .position(|item| item.revision.as_ref().is_none_or(|r| !workers.busy.contains(r)));
                let Some(task) = next.and_then(|index| workers.waiting.remove(index)) else {
                    workers.active -= 1;
                    return;
                };
                if let Some(revision) = &task.revision {
                    workers.busy.push(revision.clone());
                }
                task
            };
            if !task.cancel.is_cancelled() {
                (task.run)();
            }
            if let Some(revision) = task.revision {
                self.0.recover_lock().busy.retain(|r| *r != revision);
            }
        }
    }
}

#[cfg(test)]
impl PreviewSession {
    pub(super) fn install_test_document(
        &mut self,
        view: PreviewView,
        generation: u64,
        info: Arc<PreviewDocument>,
        bytes: Vec<u8>,
    ) {
        let document = Arc::new(Document {
            revision: info.revision.clone(),
            snapshot: Arc::new(bytes),
            cache: self.shared.cache.clone(),
            renderer: Mutex::default(),
        });
        let current = self.views.get_mut(&view).unwrap();
        current.generation = generation;
        current.document = Some(Installed { document, info });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_is_a_separate_job_that_does_not_reserve_the_renderer() {
        let root = crate::test_support::scratch().unwrap();
        let path = root.path().join("loose.pdf");
        std::fs::write(&path, b"%PDF-1.7\nInvented").unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let (source, revision, bytes) = engine
            .preview_snapshot(PreviewTarget::File(path), &Cancellation::default())
            .unwrap();
        let pool = PreviewPool::new(PathBuf::new()).unwrap();
        let mut session = pool.session(&engine);
        let view = session.view().unwrap();
        let info = Arc::new(PreviewDocument {
            source,
            revision: revision.clone(),
            local: false,
            pages: 1,
            first: Err(RenderError::Page),
            at: None,
            hit: None,
        });
        session.install_test_document(view, 0, info.clone(), bytes);
        // Hold the queue until after the caller can read the opened document.
        pool.queue.0.recover_lock().active = WORKERS;
        let job = session
            .start(
                view,
                0,
                PreviewWork::Link {
                    doc: info,
                    restore_only: true,
                    need_labels: false,
                    settings: root.path().join("settings.json"),
                    library: None,
                    profile: None,
                },
            )
            .unwrap();
        assert_eq!(session.document(view, 0).unwrap().revision, revision);
        assert!(pool.queue.0.recover_lock().waiting[0].revision.is_none());
        pool.queue.drain();
        assert!(matches!(session.finish(job).unwrap().result, Ok(PreviewResult::NoLink)));
    }

    #[test]
    fn bound_includes_pending_replies_and_releases_on_drop() {
        let queue = Queue::default();
        let mut held: Vec<_> = (0..MAX_JOBS).map(|_| queue.reserve().unwrap()).collect();
        assert_eq!(queue.reserve().err(), Some(RenderError::Busy));
        held.pop();
        assert!(queue.reserve().is_ok());
    }

    #[test]
    fn visible_work_overtakes_prefetch_and_cancelled_work_is_skipped() {
        let queue = Queue::default();
        let busy = Fingerprint::of_bytes(b"busy");
        // Keep drain under test control until all the requests are queued.
        {
            let mut workers = queue.0.recover_lock();
            workers.active = WORKERS;
            workers.busy.push(busy.clone());
        }
        let (tx, rx) = mpsc::channel();
        let push = |priority, name, revision| {
            let cancel = Cancellation::default();
            let send = tx.clone();
            queue
                .push(Task {
                    priority,
                    revision,
                    cancel: cancel.clone(),
                    run: Box::new(move || send.send(name).unwrap()),
                })
                .unwrap();
            cancel
        };
        push(2, "prefetch", None);
        push(0, "busy", Some(busy));
        push(1, "text", None);
        push(0, "visible", None);
        push(0, "cancelled", None).cancel();
        queue.drain();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["visible", "text", "prefetch"]);
        queue.0.recover_lock().busy.clear();
        queue.drain();
        assert_eq!(rx.try_recv().unwrap(), "busy");
    }
}

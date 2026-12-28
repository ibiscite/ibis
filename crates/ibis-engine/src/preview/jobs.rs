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
pub(super) const MAX_JOBS: usize = 32;
const WORKERS: usize = 2;
/// The first use of on-device recognition may have to prepare a language.
const READ_TIME: Duration = Duration::from_secs(60);

pub(super) fn wait_seconds(work: &PreviewWork) -> Option<u64> {
    matches!(
        work,
        PreviewWork::ReadPage(_)
            | PreviewWork::Inspect {
                recognize_inside: true,
                ..
            }
    )
    .then_some(READ_TIME.as_secs() + 5)
}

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
    pub(crate) tried: Tried,
}

#[derive(Default)]
struct View {
    generation: u64,
    document: Option<Installed>,
}

// Two views may share every pixel while only one belongs to a reference.
struct Installed {
    engine: Engine,
    document: Arc<Document>,
    info: Arc<PreviewDocument>,
}

enum Completion {
    Opened(Box<Installed>),
    PageWork(PreviewResult),
}

struct Pending {
    cancel: Cancellation,
    deadline: Instant,
    rx: mpsc::Receiver<Result<Completion, PreviewError>>,
    tried: Arc<Mutex<Tried>>,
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

    pub(super) fn next_id(&mut self) -> Result<u64, PreviewError> {
        self.next = self.next.checked_add(1).ok_or(RenderError::Busy)?;
        Ok(self.next)
    }

    pub(super) fn start_notifying(
        &mut self,
        view: PreviewView,
        generation: u64,
        work: PreviewWork,
        ready: impl FnOnce(u64) + Send + 'static,
    ) -> Result<PreviewJob, PreviewError> {
        let id = self.next_id()?;
        let current = self.views.get_mut(&view).ok_or(PreviewError::Stale)?;
        let opening = matches!(
            work,
            PreviewWork::Open(_)
                | PreviewWork::OpenConfigured { .. }
                | PreviewWork::OpenQuote { .. }
                | PreviewWork::OpenEvidence { .. }
                | PreviewWork::OpenLocation(_)
        );
        if opening {
            if generation <= current.generation {
                return Err(PreviewError::Stale);
            }
            self.jobs.retain(|job, _| job.view != view);
        } else if current.generation != generation || current.document.is_none() {
            return Err(PreviewError::Stale);
        }
        let job = PreviewJob { view, generation, id };
        let cancel = Cancellation::default();
        let deadline = Instant::now()
            + if wait_seconds(&work).is_some() {
                READ_TIME
            } else if opening
                || matches!(
                    work,
                    PreviewWork::Link(_)
                        | PreviewWork::Highlights(_)
                        | PreviewWork::Print(_)
                        | PreviewWork::Labels(_)
                        | PreviewWork::Shown
                )
            {
                OPEN_TIME
            } else {
                std::time::Duration::from_secs(5)
            };
        let (tx, rx) = mpsc::sync_channel(1);
        let tried = Arc::<Mutex<Tried>>::default();
        let pending = Pending {
            cancel: cancel.clone(),
            deadline,
            rx,
            tried: tried.clone(),
            _permit: self.queue.reserve()?,
        };
        let engine = if opening {
            self.engine.clone()
        } else {
            current.document.as_ref().ok_or(PreviewError::Stale)?.engine.clone()
        };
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
            // Across views, at most one worker may wait for a library.
            resource: match work {
                PreviewWork::Link(_) | PreviewWork::Highlights(_) => Some(Resource::Link),
                _ if opening => None,
                _ => current
                    .document
                    .as_ref()
                    .map(|d| Resource::Renderer(d.info.revision.clone())),
            },
            cancel: cancel.clone(),
            run: Box::new(crate::catalogue::carried(move || {
                let send = move |result| {
                    // A saved link is reported as saved, however late.
                    let saved = matches!(result, Ok(Completion::PageWork(PreviewResult::Restored { .. })));
                    let result = if Instant::now() >= deadline && !saved {
                        Err(RenderError::Timeout.into())
                    } else {
                        result
                    };
                    if tx.send(result).is_ok() {
                        ready(job.id);
                    }
                };
                if Instant::now() >= deadline {
                    send(Err(RenderError::Timeout.into()));
                    return None;
                }
                let work = match work {
                    PreviewWork::OpenLocation(location) => match location.reader_work(&engine, &cancel) {
                        Ok(work) => work,
                        Err(error) => {
                            send(Err(error.into()));
                            return None;
                        }
                    },
                    PreviewWork::OpenEvidence { row, library, profile } => {
                        if let Err(error) = engine.open_chosen(library.as_ref(), profile.as_deref(), &cancel) {
                            send(Err(error.into()));
                            return None;
                        }
                        PreviewWork::OpenQuote {
                            attachment: row.attachment,
                            pdf_page: row.pdf_page,
                            quote: row.quote,
                        }
                    }
                    work => work,
                };
                let inside = match work {
                    PreviewWork::Inspect {
                        start,
                        end,
                        recognize_inside: true,
                        ..
                    } => Some(start.saturating_add(1)..end),
                    _ => None,
                };
                let open = |target, at: OpenAt<'_>| {
                    shared
                        .open(&engine, target, at, &tried, &cancel, deadline)
                        .map(|(document, opened)| {
                            Completion::Opened(Box::new(Installed {
                                document,
                                engine: engine.clone(),
                                info: Arc::new(opened),
                            }))
                        })
                };
                let completion = match work {
                    PreviewWork::OpenQuote {
                        attachment,
                        pdf_page,
                        quote,
                    } => engine.preview_quote_target(&attachment, &cancel).and_then(|target| {
                        open(
                            target,
                            OpenAt {
                                pdf_page: Some(pdf_page),
                                quote: Some(&quote),
                                quote_attachment: Some(&attachment),
                                ..OpenAt::default()
                            },
                        )
                    }),
                    PreviewWork::Open(_) | PreviewWork::OpenConfigured { .. } => {
                        let (target, printed, quote, passage, library, profile) = match work {
                            PreviewWork::Open(target) => (target, None, None, None, None, None),
                            PreviewWork::OpenConfigured {
                                target,
                                printed,
                                quote,
                                passage,
                                library,
                                profile,
                            } => (target, printed, quote, passage, library, profile),
                            _ => unreachable!(),
                        };
                        let file = matches!(target, PreviewTarget::File(_));
                        library
                            .as_ref()
                            .filter(|_| !file)
                            .map_or(Ok(()), |source| {
                                engine.open_chosen(Some(source), profile.as_deref(), &cancel)
                            })
                            .map_err(PreviewError::from)
                            .and_then(|()| {
                                open(
                                    target,
                                    OpenAt {
                                        printed: printed.as_deref(),
                                        quote: quote.as_deref(),
                                        passage: passage.as_ref(),
                                        ..OpenAt::default()
                                    },
                                )
                            })
                    }
                    _ => document
                        .as_ref()
                        .and_then(Weak::upgrade)
                        .ok_or(PreviewError::Stale)
                        .and_then(|doc| doc.run(work, &engine, &cancel, deadline))
                        .map(Completion::PageWork),
                };
                let needs_scan = move |info: &PageInfo, words: &Option<PageText>| {
                    inside.as_ref().is_some_and(|range| range.contains(&info.page))
                        && words.as_ref().is_some_and(|words| {
                            !crate::service::reading::page_body(&words.text, info.label.as_deref())
                        })
                };
                let recognize = match &completion {
                    Ok(Completion::PageWork(PreviewResult::Reading(_, Some(words), _))) => words.text.trim().is_empty(),
                    Ok(Completion::PageWork(PreviewResult::Inspected(pages))) => {
                        pages.iter().any(|(p, w)| needs_scan(p, w))
                    }
                    _ => false,
                };
                if recognize {
                    // Hand back both the renderer and its queue slot before OCR.
                    return Some(Task {
                        priority,
                        resource: Some(Resource::Recognition),
                        cancel: cancel.clone(),
                        run: Box::new(move || {
                            let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
                            let scan = |page| {
                                let bytes = document.as_ref()?.upgrade()?.snapshot.clone();
                                engine
                                    .pdf_reader()?
                                    .recognize_snapshot(bytes, page, &stopped)
                                    .ok()
                                    .filter(|s| !s.trim().is_empty() && s.len() <= 256 * 1024)
                            };
                            send(match completion {
                                Ok(Completion::PageWork(PreviewResult::Reading(info, _, _))) => scan(info.page)
                                    .map(|text| Completion::PageWork(PreviewResult::Reading(info, None, text)))
                                    .ok_or(PreviewError::Scan),
                                Ok(Completion::PageWork(PreviewResult::Inspected(mut pages))) => {
                                    for (info, words) in &mut pages {
                                        if needs_scan(info, words) {
                                            let Some(text) = scan(info.page) else { break };
                                            *words = Some(PageText {
                                                chars: vec![
                                                    PreviewChar {
                                                        rect: None,
                                                        font_size: 0
                                                    };
                                                    text.chars().count()
                                                ],
                                                text,
                                                runs: Vec::new(),
                                            });
                                        }
                                    }
                                    Ok(Completion::PageWork(PreviewResult::Inspected(pages)))
                                }
                                result => result,
                            });
                            None
                        }),
                    });
                }
                send(completion);
                None
            })),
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
                Completion::Opened(mut doc) => {
                    doc.info = doc.info.current(&doc.engine).map_err(|_| PreviewError::Stale)?;
                    let result = PreviewResult::Opened(doc.info.clone());
                    view.document = Some(*doc);
                    Ok(result)
                }
                Completion::PageWork(result) => Ok(result),
            }),
        };
        let tried = pending.tried.recover_lock().clone();
        Ok(PreviewResponse { job, result, tried })
    }

    pub(super) fn pending(&self, job: PreviewJob) -> bool {
        self.jobs.contains_key(&job)
    }

    pub fn cancel(&mut self, job: PreviewJob) -> bool {
        self.jobs.remove(&job).is_some()
    }

    pub fn close(&mut self, view: PreviewView) -> bool {
        self.jobs.retain(|job, _| job.view != view);
        self.views.remove(&view).is_some()
    }
}

#[derive(Clone, PartialEq)]
enum Resource {
    Renderer(Fingerprint),
    Recognition,
    Link,
}

struct Task {
    priority: u8,
    resource: Option<Resource>,
    cancel: Cancellation,
    run: Box<dyn FnOnce() -> Option<Task> + Send>,
}

#[derive(Default)]
struct Workers {
    waiting: VecDeque<Task>,
    active: usize,
    busy: Vec<Resource>,
    outstanding: usize,
}

impl Workers {
    fn insert(&mut self, task: Task) {
        let index = self.waiting.partition_point(|item| item.priority <= task.priority);
        self.waiting.insert(index, task);
    }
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
        workers.insert(task);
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
                    .position(|item| item.resource.as_ref().is_none_or(|r| !workers.busy.contains(r)));
                let Some(task) = next.and_then(|index| workers.waiting.remove(index)) else {
                    workers.active -= 1;
                    return;
                };
                if let Some(resource) = &task.resource {
                    workers.busy.push(resource.clone());
                }
                task
            };
            let next = if task.cancel.is_cancelled() { None } else { (task.run)() };
            let mut workers = self.0.recover_lock();
            if let Some(resource) = task.resource {
                workers.busy.retain(|r| *r != resource);
            }
            if let Some(next) = next {
                workers.insert(next);
            }
        }
    }
}

#[cfg(test)]
impl PreviewSession {
    // Keep link work queued so a test can verify it leaves the renderer free.
    pub(super) fn hold_links(&self) {
        self.queue.0.recover_lock().active = WORKERS;
    }

    pub(super) fn run_links(&self) {
        let mut workers = self.queue.0.recover_lock();
        assert_eq!(workers.waiting.len(), 1);
        assert!(matches!(workers.waiting[0].resource, Some(Resource::Link)));
        workers.active = 1;
        drop(workers);
        self.queue.drain();
    }

    /// Deliver a finished renderer reply while the real worker is held.
    pub(super) fn complete_test_job(&mut self, job: PreviewJob, result: PreviewResult) {
        let (tx, rx) = mpsc::sync_channel(1);
        self.jobs.get_mut(&job).unwrap().rx = rx;
        assert!(tx.send(Ok(Completion::PageWork(result))).is_ok());
    }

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
        current.document = Some(Installed {
            engine: self.engine.clone(),
            document,
            info,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let busy = Resource::Renderer(Fingerprint::of_bytes(b"busy"));
        // Keep drain under test control until all the requests are queued.
        {
            let mut workers = queue.0.recover_lock();
            workers.active = WORKERS;
            workers.busy.push(busy.clone());
        }
        let (tx, rx) = mpsc::channel();
        let push = |priority, name, resource| {
            let cancel = Cancellation::default();
            let send = tx.clone();
            queue
                .push(Task {
                    priority,
                    resource,
                    cancel: cancel.clone(),
                    run: Box::new(move || {
                        send.send(name).unwrap();
                        None
                    }),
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

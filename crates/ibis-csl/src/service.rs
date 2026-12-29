use crate::output::Formatted;
use crate::{FormatError, input::Prepared, runtime::Session};
use ibis_core::contract::CitationResult;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(test)]
const TEST_GATE_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
    shared: Weak<Shared>,
}
impl CancellationToken {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(shared) = self.shared.upgrade() {
            let mut removed = None;
            if let Ok(mut state) = shared.state.lock() {
                if let Some(index) = state
                    .queue
                    .iter()
                    .position(|job| Arc::ptr_eq(&job.cancellation.cancelled, &self.cancelled))
                {
                    removed = state.queue.remove(index);
                    state.outstanding -= 1;
                }
                if let Some(active) = &state.active
                    && Arc::ptr_eq(&active.cancelled, &self.cancelled)
                {
                    // Release the caller without waiting for an uninterruptible
                    // native function to return to QuickJS's interrupt handler.
                    // The worker retains its capacity slot until it actually stops.
                    let _ = active.reply.send(Err(FormatError::Cancelled));
                }
            }
            shared.wake.notify_all();
            if let Some(job) = removed {
                let _ = job.reply.send(Err(FormatError::Cancelled));
            }
        }
    }
}

pub struct FormatTask {
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<Result<Formatted, FormatError>>>,
    progress: Arc<Progress>,
}
impl FormatTask {
    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.clone()
    }
    pub fn wait(self) -> Result<CitationResult, FormatError> {
        match self.formatted()? {
            Formatted::Citation(result) => Ok(*result),
            Formatted::Document(_) => Err(FormatError::Runtime),
        }
    }
    /// `moved` hears how much of the document is written, out of how much.
    pub fn wait_document(mut self, mut moved: impl FnMut(u32, u32)) -> Result<crate::DocumentAnswer, FormatError> {
        let receiver = self.receiver.take().ok_or(FormatError::Runtime)?;
        let mut told = (0, 0);
        let answer = loop {
            let answer = receiver.recv_timeout(TELL);
            let now = self.progress.now();
            if now != told {
                told = now;
                moved(now.0, now.1);
            }
            match answer {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                answer => break answer.map_err(|_| FormatError::Runtime)??,
            }
        };
        match answer {
            Formatted::Document(answer) => Ok(answer),
            Formatted::Citation(_) => Err(FormatError::Runtime),
        }
    }
    pub(crate) fn formatted(mut self) -> Result<Formatted, FormatError> {
        self.receiver
            .take()
            .ok_or(FormatError::Runtime)?
            .recv()
            .map_err(|_| FormatError::Runtime)?
    }
}
/// How often a caller hears how far its document is.
const TELL: Duration = Duration::from_millis(200);

/// How far a job is, and since when. A long document may take as long as it
/// needs; only one that stands still is stopped.
pub(crate) struct Progress(Mutex<(Instant, u32, u32)>);
impl Default for Progress {
    fn default() -> Self {
        Self(Mutex::new((Instant::now(), 0, 0)))
    }
}
impl Progress {
    fn state(&self) -> std::sync::MutexGuard<'_, (Instant, u32, u32)> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    pub(crate) fn moved(&self, done: u32, total: u32) {
        *self.state() = (Instant::now(), done, total);
    }
    fn now(&self) -> (u32, u32) {
        let (_, done, total) = *self.state();
        (done, total)
    }
}
impl Drop for FormatTask {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

pub(crate) struct Job {
    prepared: Prepared,
    cancellation: CancellationToken,
    progress: Arc<Progress>,
    reply: mpsc::Sender<Result<Formatted, FormatError>>,
}
#[derive(Default)]
struct State {
    queue: VecDeque<Job>,
    warm: Option<(String, Option<String>)>,
    outstanding: usize,
    active: Option<Active>,
}
struct Active {
    cancelled: Arc<AtomicBool>,
    reply: mpsc::Sender<Result<Formatted, FormatError>>,
}
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    stopping: Arc<AtomicBool>,
    #[cfg(test)]
    format_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}
pub(crate) struct Service {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl crate::Formatter {
    /// Prepare a bundled style when the worker is idle. This hint consumes
    /// no request slot and is superseded by a real citation.
    pub fn warm(&self, style: &str, locale: Option<&str>) {
        let shared = &self.service.shared;
        if let Ok(mut state) = shared.state.lock()
            && state.outstanding == 0
        {
            state.warm = Some((style.to_owned(), locale.map(str::to_owned)));
            shared.wake.notify_one();
        }
    }
}

impl Service {
    pub(crate) fn new() -> Result<Self, FormatError> {
        let mut service = Self {
            shared: Arc::default(),
            thread: None,
        };
        service.start_worker()?;
        Ok(service)
    }
    fn start_worker(&mut self) -> Result<(), FormatError> {
        let shared = self.shared.clone();
        self.thread = Some(
            thread::Builder::new()
                .name("ibis-csl".into())
                .stack_size(crate::WORKER_STACK_BYTES)
                .spawn(move || {
                    // A panic must also release queued callers and refuse new work.
                    let _ = std::panic::catch_unwind(|| worker(&shared));
                    let mut state = shared.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let error = if shared.stopping.swap(true, Ordering::AcqRel) {
                        FormatError::Cancelled
                    } else {
                        FormatError::Runtime
                    };
                    for job in state.queue.drain(..) {
                        let _ = job.reply.send(Err(error));
                    }
                    if let Some(active) = state.active.take() {
                        let _ = active.reply.send(Err(error));
                    }
                    state.outstanding = 0;
                })
                .map_err(|_| FormatError::Runtime)?,
        );
        Ok(())
    }
    pub(crate) fn submit(&self, prepared: Prepared) -> Result<FormatTask, FormatError> {
        let mut state = self.shared.state.lock().map_err(|_| FormatError::Runtime)?;
        self.enqueue(&mut state, prepared)
    }
    fn enqueue(&self, state: &mut State, prepared: Prepared) -> Result<FormatTask, FormatError> {
        if self.shared.stopping.load(Ordering::Acquire) {
            return Err(FormatError::Runtime);
        }
        if state.outstanding >= crate::MAX_OUTSTANDING {
            return Err(FormatError::Busy);
        }
        let cancellation = CancellationToken {
            cancelled: Arc::new(AtomicBool::new(false)),
            shared: Arc::downgrade(&self.shared),
        };
        let (reply, receiver) = mpsc::channel();
        let progress = Arc::<Progress>::default();
        state.warm = None;
        state.queue.push_back(Job {
            prepared,
            cancellation: cancellation.clone(),
            progress: progress.clone(),
            reply,
        });
        state.outstanding += 1;
        self.shared.wake.notify_all();
        Ok(FormatTask {
            cancellation,
            receiver: Some(receiver),
            progress,
        })
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        {
            // Change the condition under the same mutex as Condvar::wait;
            // otherwise an idle worker can miss the shutdown notification.
            let _state = self
                .shared
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.shared.stopping.store(true, Ordering::Release);
            self.shared.wake.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone)]
pub(crate) struct Control {
    pub cancel: Arc<AtomicBool>,
    pub stopping: Arc<AtomicBool>,
    pub progress: Arc<Progress>,
    /// The longest a job may stand still.
    pub patience: Duration,
}
impl Control {
    pub fn error(&self) -> Option<FormatError> {
        if self.cancel.load(Ordering::Acquire) || self.stopping.load(Ordering::Acquire) {
            Some(FormatError::Cancelled)
        } else if self.progress.state().0.elapsed() >= self.patience {
            Some(FormatError::TimedOut)
        } else {
            None
        }
    }
}
fn worker(shared: &Shared) {
    let mut session = None;
    'work: loop {
        let job = {
            let Ok(mut state) = shared.state.lock() else { return };
            loop {
                if shared.stopping.load(Ordering::Acquire) {
                    return;
                }
                if let Some(job) = state.queue.pop_front() {
                    state.active = Some(Active {
                        cancelled: job.cancellation.cancelled.clone(),
                        reply: job.reply.clone(),
                    });
                    break job;
                }
                if let Some((style, locale)) = state.warm.take() {
                    drop(state);
                    let control = Control {
                        cancel: Arc::default(),
                        stopping: shared.stopping.clone(),
                        progress: Arc::default(),
                        patience: crate::TIMEOUT,
                    };
                    if let Ok(output) = crate::ResolvedOutput::new(&style, locale.as_deref())
                        && Session::warm(&mut session, &output, &control).is_err()
                    {
                        session = None;
                    }
                    continue 'work;
                }
                state = match shared.wake.wait(state) {
                    Ok(state) => state,
                    Err(_) => return,
                };
            }
        };
        let control = Control {
            cancel: job.cancellation.cancelled.clone(),
            stopping: shared.stopping.clone(),
            progress: job.progress.clone(),
            patience: crate::TIMEOUT,
        };
        // Waiting behind another document is not standing still.
        control.progress.moved(0, 0);
        let result = match control.error() {
            Some(error) => Err(error),
            None if job.prepared.empty => Ok(crate::output::refused_formatted(
                &job.prepared,
                ibis_core::contract::CitationError::UnsupportedForm,
            )),
            None => {
                #[cfg(test)]
                if let Some((entered, release)) = shared.format_gate.lock().ok().and_then(|mut gate| gate.take()) {
                    let _ = entered.send(());
                    let _ = release.recv_timeout(TEST_GATE_LIMIT);
                }
                Session::format(&mut session, &job.prepared, &control)
            }
        };
        if result.is_err() {
            session = None;
        }
        let Ok(mut state) = shared.state.lock() else { return };
        state.outstanding -= 1;
        state.active = None;
        let _ = job.reply.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CitationRepresentations, input::RenderKind};
    use ibis_core::contract::{ItemOutcome, Notice};
    use serde_json::json;
    fn prepared(count: usize, bibliography: bool) -> Prepared {
        let items:Vec<_>=(0..count).map(|index|json!({"id":format!("ibis-{index}"),"type":"book","title":format!("Synthetic {index}"),"author":[{"family":format!("Invented{index}"),"given":"Avery"}],"issued":{"date-parts":[[2026]]},"publisher":"Imaginary Press"})).collect();
        let cites: Vec<_> = (0..count).map(|index| json!({"id":format!("ibis-{index}")})).collect();
        Prepared {
            json: json!({
                "style": "apa", "items": items, "cites": cites, "bibliography": bibliography,
                "keep_order": false, "locale": null
            })
            .to_string(),
            xml: crate::catalog::resolve("apa").unwrap().xml.clone(),
            language: "en-US".into(),
            outcomes: (0..count).map(|item| ItemOutcome::Rendered { item }).collect(),
            losses: vec![],
            notices: vec![Notice::YearSuffixWithheld],
            warnings: vec![],
            missing_details: false,
            empty: false,
            kind: RenderKind::Citation(CitationRepresentations::Clipboard),
        }
    }

    fn hold_next_format(service: &Service) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered, running) = mpsc::channel();
        let (release, held) = mpsc::channel();
        *service.shared.format_gate.lock().unwrap() = Some((entered, held));
        (running, release)
    }
    #[test]
    fn running_request_cancels_and_restarts_then_next_request_succeeds() {
        let service = Service::new().unwrap();
        service.submit(prepared(1, false)).unwrap().wait().unwrap();
        let (running, release) = hold_next_format(&service);
        let mut task = service.submit(prepared(1, true)).unwrap();
        running.recv_timeout(TEST_GATE_LIMIT).unwrap();
        task.cancellation().cancel();
        // Cancellation releases the caller even if the processor is still
        // returning from a native function and has not reached its interrupt.
        let cancelled = task
            .receiver
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(1));
        release.send(()).unwrap();
        assert!(matches!(cancelled.unwrap(), Err(FormatError::Cancelled)));
        assert!(
            service
                .submit(prepared(1, false))
                .unwrap()
                .wait()
                .unwrap()
                .copy_content(1)
                .is_some()
        );
    }

    #[test]
    fn queued_and_running_document_tasks_cancel_before_the_worker_is_released() {
        let document = || {
            let mut prepared = prepared(1, false);
            let mut body: serde_json::Value = serde_json::from_str(&prepared.json).unwrap();
            body["clusters"] = json!([{"items": [0], "note": 0, "unsorted": false}]);
            prepared.json = body.to_string();
            prepared.kind = RenderKind::Document;
            prepared
        };
        let service = Service::new().unwrap();
        let (running, release) = hold_next_format(&service);
        let active = service.submit(document()).unwrap();
        running.recv_timeout(TEST_GATE_LIMIT).unwrap();
        let queued = service.submit(document()).unwrap();
        let active_cancel = active.cancellation();
        let queued_cancel = queued.cancellation();
        std::thread::scope(|scope| {
            let (send, answers) = mpsc::channel();
            let other = send.clone();
            scope.spawn(move || send.send(active.wait_document(|_, _| ())).unwrap());
            scope.spawn(move || other.send(queued.wait_document(|_, _| ())).unwrap());
            active_cancel.cancel();
            queued_cancel.cancel();
            let first = answers.recv_timeout(std::time::Duration::from_secs(1));
            let second = answers.recv_timeout(std::time::Duration::from_secs(1));
            release.send(()).unwrap();
            assert_eq!(first.unwrap(), Err(FormatError::Cancelled));
            assert_eq!(second.unwrap(), Err(FormatError::Cancelled));
        });
        assert!(matches!(
            service.submit(document()).unwrap().wait_document(|_, _| ()).unwrap(),
            crate::DocumentAnswer::Formatted(_)
        ));
    }
}

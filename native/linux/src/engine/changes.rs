//! GTK wakeups and typed notifications. The link owns all transport state.
use ibis_core::contract::events::Event;
use ibis_core::contract::picking::PickerTask;
use ibis_core::contract::write::{WriteLookup, WriteStatus};
use ibis_link::{Frame, Kind, Link};
use serde_json::Value;
use std::collections::VecDeque;
use std::io;
use std::mem::discriminant;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio::sync::{broadcast, mpsc as wake, oneshot};

pub type Completion = Option<(u64, Arc<ibis_core::contract::preview::PreviewReply>)>;
static SESSIONS: Mutex<Vec<Weak<Session>>> = Mutex::new(Vec::new());

pub fn shutdown() {
    let sessions = std::mem::take(&mut *lock(&SESSIONS));
    for session in sessions.into_iter().filter_map(|weak| weak.upgrade()) {
        session.close(false);
    }
}

pub(super) struct Session {
    pub id: u64,
    link: OnceLock<Link>,
    closed: AtomicBool,
    notices: Arc<Mutex<Notices>>,
    changes: Mutex<Option<Changes>>,
}

impl Session {
    pub fn new() -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (sender, ready) = wake::channel(1);
        let notices = Arc::new(Mutex::new(Notices {
            ready: Some(sender),
            pending: VecDeque::new(),
            completions: None,
            saved: None,
            lost: None,
            delivery: None,
        }));
        let session = Arc::new(Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            link: OnceLock::new(),
            closed: AtomicBool::new(false),
            notices: notices.clone(),
            changes: Mutex::new(Some(Changes { ready, notices })),
        });
        let mut sessions = lock(&SESSIONS);
        sessions.retain(|weak| weak.strong_count() != 0);
        sessions.push(Arc::downgrade(&session));
        session
    }

    // Only the stream worker calls this. A summon on GTK never waits for a launch.
    pub fn link(&self) -> io::Result<&Link> {
        if self.closed.load(Ordering::Acquire) {
            return Err(broken());
        }
        if self.link.get().is_none() {
            let link = ibis_link::open(Kind::Adjacent).inspect_err(|_| unavailable())?;
            if self.closed.load(Ordering::Acquire) {
                link.detach();
                return Err(broken());
            }
            if link.is_private() {
                static ANNOUNCED: AtomicBool = AtomicBool::new(false);
                if !ANNOUNCED.swap(true, Ordering::Relaxed) {
                    gtk::glib::idle_add_once(|| {
                        gtk::AlertDialog::builder()
                            .message(crate::word("picker-private-engine"))
                            .build()
                            .show(None::<&gtk::Window>);
                    });
                }
            }
            let notices = self.notices.clone();
            link.on_frame(move |event| {
                let bytes = match event {
                    Frame::Reply(_) => return,
                    Frame::Closed => {
                        lock(&notices).finish(true);
                        return;
                    }
                    Frame::Change(bytes) => bytes,
                };
                if let Ok(mut frame) = serde_json::from_slice::<Value>(bytes)
                    && let Ok(change) = serde_json::from_value(frame["params"].take())
                {
                    lock(&notices).change(change);
                }
            })?;
            self.link.set(link).map_err(|_| broken())?;
            if self.closed.load(Ordering::Acquire) {
                self.close(false);
                return Err(broken());
            }
        }
        self.link.get().ok_or_else(broken)
    }

    pub fn lost(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.link.get().is_some_and(|link| !link.is_open())
    }

    pub fn when_lost(&self) -> oneshot::Receiver<()> {
        let (send, recv) = oneshot::channel();
        let mut notices = lock(&self.notices);
        if notices.ready.is_some() {
            notices.lost = Some(send);
        } else if self.lost() {
            let _ = send.send(());
        }
        recv
    }

    pub fn received(&self, id: &Value) {
        let mut notices = lock(&self.notices);
        if notices.delivery.as_deref() == id.as_str() {
            notices.delivery.take();
        }
    }

    pub fn close(&self, failed: bool) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            lock(&self.notices).finish(failed && self.link.get().is_some());
        }
        if let Some(link) = self.link.get() {
            link.cancel();
        }
    }

    pub fn changes(&self) -> io::Result<Changes> {
        lock(&self.changes).take().ok_or_else(broken)
    }

    pub fn completions(&self) -> io::Result<broadcast::Receiver<Completion>> {
        let mut notices = lock(&self.notices);
        if notices.ready.is_none() {
            return Err(broken());
        }
        Ok(notices
            .completions
            .get_or_insert_with(|| broadcast::channel(64).0)
            .subscribe())
    }

    pub fn saved_documents(&self) -> io::Result<broadcast::Receiver<Saved>> {
        let mut notices = lock(&self.notices);
        if notices.ready.is_none() {
            return Err(broken());
        }
        Ok(notices.saved.get_or_insert_with(|| broadcast::channel(4).0).subscribe())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(link) = self.link.take() {
            link.detach();
        }
    }
}

pub struct Changes {
    ready: wake::Receiver<()>,
    notices: Arc<Mutex<Notices>>,
}

/// What the window shows and something else wrote.
#[derive(Clone, Debug)]
pub enum Saved {
    Document(String),
    Library,
}

struct Notices {
    lost: Option<oneshot::Sender<()>>,
    delivery: Option<String>,
    ready: Option<wake::Sender<()>>,
    pending: VecDeque<Event>,
    completions: Option<broadcast::Sender<Completion>>,
    saved: Option<broadcast::Sender<Saved>>,
}

impl Changes {
    pub async fn recv(&mut self) -> Option<VecDeque<Event>> {
        self.ready.recv().await?;
        Some(std::mem::take(&mut lock(&self.notices).pending))
    }
}

impl Notices {
    fn finish(&mut self, failed: bool) {
        if let Some(lost) = self.lost.take()
            && failed
        {
            let _ = lost.send(());
        }
        if let Some(operation) = self.delivery.take()
            && failed
        {
            gtk::glib::idle_add_once(move || check_delivery(operation));
        }
        self.ready.take();
        self.completions.take();
        self.saved.take();
        self.pending.clear();
    }

    /// Keep picker news in order, including tasks and one-shot announcements.
    fn change(&mut self, event: Event) {
        if self.ready.is_none() {
            return;
        }
        if let Event::Task { task } = &event
            && matches!(task.task, PickerTask::Deliver { .. })
        {
            self.delivery = Some(task.id.clone().into());
        }
        if let Event::Preview { job, reply } = event {
            if let Some(done) = &self.completions {
                let _ = done.send(Some((job, reply)));
            }
            return;
        }
        let written = match &event {
            Event::Document { path } => Some(Saved::Document(path.clone())),
            Event::Library {} => Some(Saved::Library),
            _ => None,
        };
        if let Some(written) = written {
            if let Some(saved) = &self.saved {
                let _ = saved.send(written);
            }
            return;
        }
        self.pending.retain(|old| {
            matches!(old, Event::Task { .. } | Event::Scene { .. })
                || matches!(old, Event::Job { job } if !job.running)
                || discriminant(old) != discriminant(&event)
        });
        self.pending.push_back(event);
        if let Some(ready) = &self.ready {
            let _ = ready.try_send(());
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// A granted delivery may already have reached the document. The operation
// id can ask the logbook for its state, never for another grant.
fn check_delivery(operation: String) {
    gtk::glib::spawn_future_local(async move {
        let answer = super::system_call(move |stream| stream.request_write_lookup(&WriteLookup { operation })).await;
        if let Ok(resolution) = answer
            && resolution.outcome.status != WriteStatus::Unknown
        {
            return;
        }
        if !UNAVAILABLE.load(Ordering::Acquire) {
            crate::notify("delivery", &crate::word("picker-native-delivery-unknown"));
        }
    });
}

static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

pub(super) fn unavailable() {
    if !UNAVAILABLE.swap(true, Ordering::AcqRel) {
        gtk::glib::idle_add_once(|| {
            if UNAVAILABLE.load(Ordering::Acquire) {
                crate::notify("engine", &crate::word("picker-native-engine-unavailable"));
            }
        });
    }
}

pub(super) fn answered() {
    UNAVAILABLE.store(false, Ordering::Release);
}

fn broken() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

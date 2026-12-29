//! GTK wakeups and typed notifications. The link owns all transport state.
use ibis_core::contract::events::Event;
use ibis_link::{Frame, Kind, Link};
use serde_json::Value;
use std::collections::VecDeque;
use std::io;
use std::mem::discriminant;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio::sync::{broadcast, mpsc as wake};

pub type Completion = Option<(u64, Arc<ibis_core::contract::preview::PreviewReply>)>;
static SESSIONS: Mutex<Vec<Weak<Session>>> = Mutex::new(Vec::new());

pub fn shutdown() {
    for session in std::mem::take(&mut *lock(&SESSIONS))
        .into_iter()
        .filter_map(|weak| weak.upgrade())
    {
        session.close();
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
            let program = std::env::current_exe()?.with_file_name("ibis");
            let link = ibis_link::open(Kind::Picker { program, config: None })?;
            if link.is_private() {
                static ANNOUNCED: AtomicBool = AtomicBool::new(false);
                if !ANNOUNCED.swap(true, Ordering::Relaxed) {
                    gtk::glib::idle_add_once(|| {
                        gtk::AlertDialog::builder()
                            .message("Ibis is using a private engine.")
                            .detail("The background engine couldn’t start. You can keep working in this window.")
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
                        lock(&notices).finish();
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
                self.close();
                return Err(broken());
            }
        }
        self.link.get().ok_or_else(broken)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        if let Some(link) = self.link.get() {
            link.cancel();
        }
        lock(&self.notices).finish();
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

    pub fn saved_documents(&self) -> io::Result<broadcast::Receiver<String>> {
        let mut notices = lock(&self.notices);
        if notices.ready.is_none() {
            return Err(broken());
        }
        Ok(notices.saved.get_or_insert_with(|| broadcast::channel(4).0).subscribe())
    }
}

pub struct Changes {
    ready: wake::Receiver<()>,
    notices: Arc<Mutex<Notices>>,
}

struct Notices {
    ready: Option<wake::Sender<()>>,
    pending: VecDeque<Event>,
    completions: Option<broadcast::Sender<Completion>>,
    saved: Option<broadcast::Sender<String>>,
}

impl Changes {
    pub async fn recv(&mut self) -> Option<VecDeque<Event>> {
        self.ready.recv().await?;
        Some(std::mem::take(&mut lock(&self.notices).pending))
    }
}

impl Notices {
    fn finish(&mut self) {
        self.ready.take();
        self.completions.take();
        self.saved.take();
        self.pending.clear();
    }

    /// Keep picker news in order, including tasks and one-shot announcements.
    fn change(&mut self, event: Event) {
        if let Event::Preview { job, reply } = event {
            if let Some(done) = &self.completions {
                let _ = done.send(Some((job, reply)));
            }
            return;
        }
        if let Event::Document { path } = event {
            if let Some(saved) = &self.saved {
                let _ = saved.send(path);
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

fn broken() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

use ibis_core::contract::events::{Change, ChangeSnapshot, Event};
use ibis_engine::protocol;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;
use tokio::sync::{broadcast, mpsc as wake};

pub type Completion = Option<(u64, Arc<ibis_core::contract::preview::PreviewReply>)>;

const CHANNELS: usize = 16;
static APP: Mutex<App> = Mutex::new(App {
    relay: None,
    quitting: false,
});
static NEXT_CHANNEL: AtomicU64 = AtomicU64::new(1);

struct App {
    relay: Option<Arc<Relay>>,
    quitting: bool,
}

pub fn shutdown() {
    let mut app = lock(&APP);
    app.quitting = true;
    if let Some(relay) = app.relay.take() {
        relay.stop();
        let _ = lock(&relay.child).wait();
    }
}

pub struct Channel {
    relay: Arc<Relay>,
    number: u64,
}

struct Relay {
    child: Mutex<Child>,
    router: Mutex<Router>,
}

#[derive(Default)]
struct Router {
    closed: bool,
    channels: HashMap<u64, Route>,
    writer: Option<mpsc::SyncSender<Write>>,
    writing: Option<u64>,
}

#[derive(Default)]
struct Route {
    started: bool,
    pending: Option<Pending>,
    notices: Option<Arc<Mutex<Notices>>>,
}

struct Pending {
    id: u64,
    subscribe: bool,
    answer: mpsc::SyncSender<io::Result<Value>>,
}

struct Write {
    channel: u64,
    frame: Option<Value>,
    until: Option<Instant>,
    done: Option<mpsc::SyncSender<io::Result<()>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    channel: u64,
    frame: Option<Value>,
}

pub enum Notice {
    Settings,
    Job(Arc<ibis_core::contract::home::HomeJobState>),
    Opened(Box<ibis_core::contract::picker::PickerOpenResult>),
    Worker(Box<Change>),
    Resync,
}

pub struct Changes {
    ready: wake::Receiver<()>,
    notices: Arc<Mutex<Notices>>,
}

struct Notices {
    ready: Option<wake::Sender<()>>,
    pending: VecDeque<Notice>,
    cursor: Option<Cursor>,
    completions: Option<broadcast::Sender<Completion>>,
}

struct Cursor {
    epoch: u64,
    sequence: u64,
    session: Option<String>,
}

impl Changes {
    pub async fn recv(&mut self) -> Option<VecDeque<Notice>> {
        self.ready.recv().await?;
        Some(std::mem::take(&mut lock(&self.notices).pending))
    }
}

impl Route {
    fn changes(&mut self) -> Changes {
        let (sender, ready) = wake::channel(1);
        let notices = Arc::new(Mutex::new(Notices {
            ready: Some(sender),
            pending: VecDeque::new(),
            cursor: None,
            completions: None,
        }));
        self.notices = Some(notices.clone());
        Changes { ready, notices }
    }

    fn receive(&mut self, mut frame: Value) {
        if frame.get("id").is_none() {
            if frame["jsonrpc"] == "2.0"
                && frame["method"] == "ibis/changed"
                && let (Some(notices), Ok(change)) = (&self.notices, serde_json::from_value(frame["params"].take()))
            {
                lock(notices).change(change);
            }
            return;
        }
        let Some(pending) = self.pending.take() else { return };
        let result = if frame["jsonrpc"] == "2.0" && frame["id"] == pending.id {
            if pending.subscribe
                && let Some(notices) = &self.notices
                && let Some(snapshot) = frame.get("result")
            {
                match ChangeSnapshot::deserialize(snapshot) {
                    Ok(snapshot) => lock(notices).snapshot(snapshot),
                    Err(_) => {
                        let _ = pending.answer.try_send(Err(io::ErrorKind::InvalidData.into()));
                        return;
                    }
                }
            }
            Ok(frame)
        } else {
            Err(io::ErrorKind::InvalidData.into())
        };
        let _ = pending.answer.try_send(result);
    }
}

impl Drop for Route {
    fn drop(&mut self) {
        if let Some(notices) = &self.notices {
            let mut notices = lock(notices);
            notices.ready.take();
            notices.completions.take();
            notices.pending.clear();
        }
    }
}

impl Notices {
    fn snapshot(&mut self, snapshot: ChangeSnapshot) {
        self.pending.clear();
        self.cursor = Some(Cursor {
            epoch: snapshot.epoch,
            sequence: 0,
            session: snapshot.session,
        });
        for change in snapshot.changes {
            if change.sequence <= snapshot.sequence && !matches!(change.event, Event::QuoteOffer { .. }) {
                self.change(change);
            }
        }
        if let Some(cursor) = self.cursor.as_mut() {
            cursor.sequence = snapshot.sequence;
        }
    }

    fn change(&mut self, change: Change) {
        let Some(cursor) = self.cursor.as_mut() else { return };
        if change.epoch != cursor.epoch || change.sequence <= cursor.sequence {
            return;
        }
        let scoped = change.session.is_some() && change.session == cursor.session;
        let sequence = change.sequence;
        let notice = match change.event {
            Event::Preview { job, ref reply } if scoped && job == change.revision => {
                cursor.sequence = sequence;
                if let Some(done) = &self.completions {
                    let _ = done.send(Some((job, reply.clone())));
                }
                return;
            }
            Event::Peek { .. } | Event::Suggestion { .. } | Event::Picker { .. } if scoped => {
                Notice::Worker(Box::new(change))
            }
            Event::Job { job } if scoped && job.id == change.revision => Notice::Job(job),
            Event::Opened { opening } if scoped && opening.revision == change.revision => {
                let Ok(opening) = Arc::try_unwrap(opening) else { return };
                Notice::Opened(Box::new(opening))
            }
            Event::Library { .. } | Event::Settings { .. } if change.session.is_none() => Notice::Settings,
            Event::Resync {} if change.session.is_none() || scoped => Notice::Resync,
            Event::Delivery { .. } if scoped => {
                // Delivery's live grant and final receipt have their own reply IDs.
                cursor.sequence = sequence;
                return;
            }
            Event::QuoteOffer { .. }
            | Event::Editor { .. }
            | Event::AiAdditions { .. }
            | Event::ProjectAdditions { .. }
            | Event::Update { .. }
                if scoped =>
            {
                Notice::Worker(Box::new(change))
            }
            Event::QuoteOffer { .. }
            | Event::Editor { .. }
            | Event::AiAdditions { .. }
            | Event::ProjectAdditions { .. }
            | Event::Update { .. }
            | Event::WordSuggestion { .. }
            | Event::Job { .. }
            | Event::Opened { .. }
            | Event::Library { .. }
            | Event::Settings { .. }
            | Event::Resync {}
            | Event::Delivery { .. }
            | Event::Document { .. }
            | Event::Preview { .. }
            | Event::Peek { .. }
            | Event::Suggestion { .. }
            | Event::Picker { .. } => return,
        };
        cursor.sequence = sequence;
        if !matches!(notice, Notice::Worker(_)) {
            let kind = std::mem::discriminant(&notice);
            self.pending.retain(|old| std::mem::discriminant(old) != kind);
        }
        if matches!(notice, Notice::Resync) || self.pending.len() >= 64 {
            if let Some(done) = &self.completions {
                let _ = done.send(None);
            }
            self.pending.clear();
            self.cursor = None;
            self.pending.push_back(Notice::Resync);
        } else {
            self.pending.push_back(notice);
        }
        if let Some(ready) = &self.ready {
            let _ = ready.try_send(());
        }
    }
}

impl Relay {
    fn start(mut child: Child) -> io::Result<Arc<Self>> {
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(broken());
        };
        let (writer, work) = mpsc::sync_channel::<Write>(CHANNELS * 2);
        let relay = Arc::new(Self {
            child: Mutex::new(child),
            router: Mutex::new(Router {
                writer: Some(writer),
                ..Router::default()
            }),
        });
        let writing = Arc::downgrade(&relay);
        let write_worker = std::thread::Builder::new()
            .name("ibis-gtk-write".into())
            .spawn(move || {
                for Write {
                    channel,
                    frame,
                    until,
                    done,
                } in work
                {
                    let Some(relay) = writing.upgrade() else { break };
                    let mut router = lock(&relay.router);
                    if router.closed {
                        break;
                    }
                    let expired = until.is_some_and(|until| Instant::now() >= until);
                    let active = if !expired
                        && frame.is_some()
                        && let Some(route) = router.channels.get_mut(&channel)
                    {
                        route.started = true;
                        router.writing = Some(channel);
                        true
                    } else {
                        false
                    };
                    drop(router);
                    let result = if expired {
                        Err(io::ErrorKind::TimedOut.into())
                    } else if let Some(frame) = frame {
                        if active {
                            write_request(&mut input, channel, frame)
                        } else {
                            Err(broken())
                        }
                    } else {
                        protocol::write_frame(&mut input, &json!({"channel": channel})).map_err(frame_error)
                    };
                    if active {
                        lock(&relay.router).writing.take();
                    }
                    let pipe_broken = result
                        .as_ref()
                        .is_err_and(|error| error.kind() == io::ErrorKind::BrokenPipe)
                        && (active || done.is_none());
                    if let Some(done) = done {
                        let _ = done.try_send(result);
                    }
                    if pipe_broken {
                        relay.stop();
                        break;
                    }
                }
            });
        if let Err(error) = write_worker {
            relay.stop();
            let _ = lock(&relay.child).wait();
            return Err(error);
        }
        let reading = relay.clone();
        let read_worker = std::thread::Builder::new().name("ibis-gtk-read".into()).spawn(move || {
            let mut output = BufReader::new(output);
            while let Ok(Some(message)) = protocol::read_response_frame(&mut output) {
                let Ok(Envelope { channel, frame }) = serde_json::from_value(message) else {
                    break;
                };
                if channel == 0 {
                    break;
                }
                let mut router = lock(&reading.router);
                if router.receive(channel, frame) && !router.queue_close(channel) {
                    break;
                }
            }
            reading.stop();
            let _ = lock(&reading.child).wait();
        });
        if let Err(error) = read_worker {
            relay.stop();
            let _ = lock(&relay.child).wait();
            return Err(error);
        }
        Ok(relay)
    }

    fn stop(&self) {
        let mut router = lock(&self.router);
        if router.closed {
            return;
        }
        router.closed = true;
        router.channels.clear();
        router.writer.take();
        // SIGTERM lets the child stop and reap its own workers.
        let mut child = lock(&self.child);
        if let Ok(None) = child.try_wait()
            && let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
    }
}

impl Router {
    fn receive(&mut self, channel: u64, frame: Option<Value>) -> bool {
        if let Some(frame) = frame {
            if let Some(route) = self.channels.get_mut(&channel) {
                route.receive(frame);
            }
            false
        } else {
            self.channels.remove(&channel).is_some()
        }
    }

    fn queue_close(&self, channel: u64) -> bool {
        self.writer.as_ref().is_some_and(|writer| {
            writer
                .try_send(Write {
                    channel,
                    frame: None,
                    until: None,
                    done: None,
                })
                .is_ok()
        })
    }
}

impl Channel {
    pub fn open() -> io::Result<Arc<Self>> {
        let mut app = lock(&APP);
        if app.quitting {
            return Err(broken());
        }
        if app.relay.as_ref().is_none_or(|relay| lock(&relay.router).closed) {
            if let Some(previous) = app.relay.take() {
                let _ = lock(&previous.child).wait();
            }
            let binary = std::env::current_exe()?.with_file_name("ibis");
            let child = Command::new(binary)
                .args(["__picker_daemon", "--app"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            app.relay = Some(Relay::start(child)?);
        }
        let relay = app.relay.as_ref().ok_or_else(broken)?.clone();
        let mut router = lock(&relay.router);
        if router.closed {
            return Err(broken());
        }
        if router.channels.len() == CHANNELS {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let number = NEXT_CHANNEL.fetch_add(1, Ordering::Relaxed);
        router.channels.insert(number, Route::default());
        drop(router);
        Ok(Arc::new(Self { relay, number }))
    }

    pub fn id(&self) -> u64 {
        self.number
    }

    pub fn changes(&self) -> io::Result<Changes> {
        Ok(lock(&self.relay.router)
            .channels
            .get_mut(&self.number)
            .ok_or_else(broken)?
            .changes())
    }

    pub fn completions(&self) -> io::Result<broadcast::Receiver<Completion>> {
        let router = lock(&self.relay.router);
        let route = router.channels.get(&self.number).ok_or_else(broken)?;
        let mut notices = lock(route.notices.as_ref().ok_or_else(broken)?);
        Ok(notices
            .completions
            .get_or_insert_with(|| broadcast::channel(64).0)
            .subscribe())
    }

    pub fn turn(&self, id: Option<u64>, frame: Value, until: Instant) -> io::Result<Value> {
        let (answer, response) = mpsc::sync_channel(1);
        let (done, written) = mpsc::sync_channel(1);
        {
            let mut router = lock(&self.relay.router);
            let writer = router.writer.as_ref().ok_or_else(broken)?.clone();
            let route = router.channels.get_mut(&self.number).ok_or_else(broken)?;
            if route.pending.is_some() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            route.pending = id.map(|id| Pending {
                id,
                subscribe: frame["method"] == "changes/subscribe",
                answer,
            });
            if writer
                .try_send(Write {
                    channel: self.number,
                    frame: Some(frame),
                    until: Some(until),
                    done: Some(done),
                })
                .is_err()
            {
                route.pending.take();
                return Err(io::ErrorKind::WouldBlock.into());
            }
        }
        match receive(written, until) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                self.relay.stop();
                return Err(error);
            }
            result => result?,
        }
        if id.is_some() {
            receive(response, until)
        } else {
            Ok(Value::Null)
        }
    }

    pub fn close(&self) {
        let mut router = lock(&self.relay.router);
        let Some(route) = router.channels.remove(&self.number) else {
            return;
        };
        if router.writing == Some(self.number) {
            // A close message cannot get past this channel's partial frame.
            drop(router);
            self.relay.stop();
        } else if route.started && !router.queue_close(self.number) {
            drop(router);
            self.relay.stop();
        }
    }
}

fn write_request(output: &mut impl io::Write, channel: u64, frame: Value) -> io::Result<()> {
    let packet = json!({"channel": channel, "frame": frame});
    ibis_engine::wire::serialized_size(&packet, protocol::MAX_REQUEST_BYTES).map_err(frame_error)?;
    protocol::write_frame(output, &packet).map_err(frame_error)
}

fn frame_error(error: protocol::FrameError) -> io::Error {
    io::Error::new(
        match error {
            protocol::FrameError::Io | protocol::FrameError::UnexpectedEof => io::ErrorKind::BrokenPipe,
            _ => io::ErrorKind::InvalidData,
        },
        error,
    )
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn broken() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

fn receive<T>(rx: mpsc::Receiver<io::Result<T>>, until: Instant) -> io::Result<T> {
    let result = rx.recv_timeout(until.saturating_duration_since(Instant::now()));
    if Instant::now() >= until {
        return Err(io::ErrorKind::TimedOut.into());
    }
    result.map_err(|error| match error {
        mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
        mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn pending(route: &mut Route, id: u64, subscribe: bool) -> mpsc::Receiver<io::Result<Value>> {
        let (answer, response) = mpsc::sync_channel(1);
        route.pending = Some(Pending { id, subscribe, answer });
        response
    }

    fn library(sequence: u64, epoch: u64, session: Option<&str>) -> Value {
        json!({"jsonrpc": "2.0", "method": "ibis/changed", "params": {
            "epoch": epoch, "sequence": sequence, "session": session, "revision": sequence,
            "event": {"kind": "library", "libraries": 1, "objects": 42},
        }})
    }

    #[test]
    fn quote_offers_only_reach_the_live_desktop_session() {
        let mut route = Route::default();
        let changes = route.changes();
        let offer = |sequence: u64, session: Option<&str>, id: Option<&str>| {
            let mut frame = library(sequence, 3, session);
            frame["params"]["revision"] = json!(0);
            frame["params"]["event"] = json!({"kind":"quote-offer", "offer":id, "label":"Read quotation"});
            frame
        };
        let snapshot = pending(&mut route, 1, true);
        route.receive(json!({"jsonrpc":"2.0","id":1,"result":{
            "epoch":3,"sequence":4,"session":"desktop",
            "changes":[offer(4, Some("desktop"), Some("old"))["params"]]
        }}));
        assert!(snapshot.try_recv().unwrap().is_ok());
        route.receive(offer(5, None, Some("public")));
        route.receive(offer(6, Some("other"), Some("foreign")));
        route.receive(offer(4, Some("desktop"), Some("stale")));
        assert!(lock(&changes.notices).pending.is_empty());
        for (sequence, id) in [(7, Some("first")), (8, Some("second")), (9, None)] {
            route.receive(offer(sequence, Some("desktop"), id));
            let Some(Notice::Worker(change)) = lock(&changes.notices).pending.pop_front() else {
                panic!("missing quote event");
            };
            assert!(matches!(change.event, Event::QuoteOffer { offer, label }
                if offer.as_deref() == id && label == "Read quotation"));
        }
        route.receive(offer(10, Some("desktop"), Some("last")));
        drop(route);
        assert!(lock(&changes.notices).pending.is_empty());
    }

    #[test]
    fn interleaved_changes_and_replies_stay_with_their_live_channel() {
        let mut picker = Route::default();
        let changes = picker.changes();
        let snapshot = pending(&mut picker, 1, true);
        let mut editor = Route::default();
        let wait = pending(&mut editor, 1, false);
        let mut router = Router {
            channels: HashMap::from([(1, picker), (2, editor)]),
            ..Router::default()
        };
        router.receive(
            1,
            Some(json!({"jsonrpc":"2.0","id":1,"result":{
                "epoch":3,"sequence":4,"session":"picker","changes":[]
            }})),
        );
        assert!(snapshot.try_recv().unwrap().is_ok());

        let read = pending(router.channels.get_mut(&1).unwrap(), 2, false);
        router.receive(1, Some(library(5, 2, None)));
        router.receive(1, Some(library(5, 3, Some("other"))));
        router.receive(1, Some(library(4, 3, None)));
        assert!(lock(&changes.notices).pending.is_empty());

        assert!(router.receive(2, None));
        router.receive(2, Some(json!({"jsonrpc":"2.0","id":1,"result":true})));
        assert!(!router.receive(2, None));
        assert_eq!(wait.try_recv().unwrap_err(), mpsc::TryRecvError::Disconnected);

        router.receive(1, Some(library(6, 3, None)));
        router.receive(1, Some(json!({"jsonrpc":"2.0","id":2,"result":true})));
        assert_eq!(read.try_recv().unwrap().unwrap()["result"], true);
        assert!(matches!(
            lock(&changes.notices).pending.pop_front(),
            Some(Notice::Settings)
        ));
        router.receive(1, Some(library(6, 3, None)));
        assert!(lock(&changes.notices).pending.is_empty());

        let read = pending(router.channels.get_mut(&1).unwrap(), 3, false);
        router.receive(1, Some(json!({"jsonrpc":"2.0","id":2,"result":false})));
        assert_eq!(read.try_recv().unwrap().unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn oversized_request_leaves_the_shared_pipe_untouched() {
        let mut pipe = Vec::new();
        let frame = json!({"data":"x".repeat(protocol::MAX_REQUEST_BYTES - 16)});
        assert!(write_request(&mut pipe, 1, frame).is_err());
        assert!(pipe.is_empty());
    }

    #[test]
    fn a_stopped_child_times_out_and_reaps() {
        let child = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let relay = Relay::start(child).unwrap();
        lock(&relay.router).channels.insert(1, Route::default());
        let channel = Channel {
            relay: relay.clone(),
            number: 1,
        };
        let until = Instant::now() + Duration::from_millis(50);
        let error = channel
            .turn(Some(1), json!({"data":"x".repeat(512 * 1024)}), until)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let error = channel.turn(Some(2), Value::Null, until).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        lock(&relay.child).wait().unwrap();
    }

    #[test]
    fn cancelling_a_channel_unblocks_its_incomplete_pipe_write() {
        let child = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let relay = Relay::start(child).unwrap();
        lock(&relay.router).channels.insert(1, Route::default());
        let channel = Channel {
            relay: relay.clone(),
            number: 1,
        };
        let until = Instant::now() + Duration::from_secs(5);
        std::thread::scope(|scope| {
            let request = scope.spawn(|| channel.turn(Some(1), json!({"data":"x".repeat(512 * 1024)}), until));
            while lock(&relay.router).writing != Some(1) {
                assert!(Instant::now() < until, "the writer never reached the pipe");
                std::thread::yield_now();
            }
            channel.close();
            let error = request.join().unwrap().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        });
        lock(&relay.child).wait().unwrap();
    }
}

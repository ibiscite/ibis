use ibis_core::contract::events::Event;
use ibis_engine::protocol;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufReader};
use std::mem::discriminant;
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

impl Route {
    fn changes(&mut self) -> Changes {
        let (sender, ready) = wake::channel(1);
        let notices = Arc::new(Mutex::new(Notices {
            ready: Some(sender),
            pending: VecDeque::new(),
            completions: None,
            saved: None,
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
            notices.saved.take();
            notices.pending.clear();
        }
    }
}

impl Notices {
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

    /// The checked document, each time it or a bibliography behind it was saved again.
    pub fn saved_documents(&self) -> io::Result<broadcast::Receiver<String>> {
        let router = lock(&self.relay.router);
        let route = router.channels.get(&self.number).ok_or_else(broken)?;
        let mut notices = lock(route.notices.as_ref().ok_or_else(broken)?);
        Ok(notices.saved.get_or_insert_with(|| broadcast::channel(4).0).subscribe())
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
            route.pending = id.map(|id| Pending { id, answer });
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

    fn pending(route: &mut Route, id: u64) -> mpsc::Receiver<io::Result<Value>> {
        let (answer, response) = mpsc::sync_channel(1);
        route.pending = Some(Pending { id, answer });
        response
    }

    fn offer(id: Option<&str>) -> Value {
        json!({"jsonrpc": "2.0", "method": "ibis/changed", "params": {
            "kind": "quote-offer", "offer": id, "label": "Read quotation",
        }})
    }

    fn waiting(changes: &Changes) -> Vec<Option<String>> {
        let pending = std::mem::take(&mut lock(&changes.notices).pending);
        let offers = pending.into_iter().map(|event| match event {
            Event::QuoteOffer { offer, .. } => offer,
            _ => panic!("another kind of news"),
        });
        offers.collect()
    }

    #[test]
    fn news_and_replies_stay_with_their_live_channel() {
        let mut picker = Route::default();
        let changes = picker.changes();
        let mut editor = Route::default();
        let wait = pending(&mut editor, 1);
        let mut router = Router {
            channels: HashMap::from([(1, picker), (2, editor)]),
            ..Router::default()
        };
        let read = pending(router.channels.get_mut(&1).unwrap(), 2);
        assert!(router.receive(2, None));
        router.receive(2, Some(json!({"jsonrpc":"2.0","id":1,"result":true})));
        assert!(!router.receive(2, None));
        assert_eq!(wait.try_recv().unwrap_err(), mpsc::TryRecvError::Disconnected);

        // The newest of a kind is enough, and it can come before a reply.
        router.receive(1, Some(offer(Some("first"))));
        router.receive(1, Some(offer(None)));
        router.receive(1, Some(json!({"jsonrpc":"2.0","id":2,"result":true})));
        assert_eq!(read.try_recv().unwrap().unwrap()["result"], true);
        assert_eq!(waiting(&changes), [None]);

        let read = pending(router.channels.get_mut(&1).unwrap(), 3);
        router.receive(1, Some(json!({"jsonrpc":"2.0","id":2,"result":false})));
        assert_eq!(read.try_recv().unwrap().unwrap_err().kind(), io::ErrorKind::InvalidData);

        // A saved document goes to the window that shows it, not to what a job waits for.
        let mut saved = {
            let mut notices = lock(router.channels[&1].notices.as_ref().unwrap());
            notices.saved.get_or_insert_with(|| broadcast::channel(4).0).subscribe()
        };
        let news =
            json!({"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"document","path":"/invented/draft.md"}});
        router.receive(1, Some(news));
        assert_eq!(saved.try_recv().unwrap(), "/invented/draft.md");
        assert!(waiting(&changes).is_empty());

        // What waits about a closed channel is gone with it.
        router.receive(1, Some(offer(Some("last"))));
        assert!(router.receive(1, None));
        assert!(waiting(&changes).is_empty());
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

#[cfg(test)]
mod picker {
    use super::*;

    #[test]
    fn two_tasks_before_gtk_wakes_arrive_in_order() {
        let mut route = Route::default();
        let mut changes = route.changes();
        for id in ["1".repeat(32), "2".repeat(32)] {
            route.receive(json!({"jsonrpc":"2.0","method":"ibis/changed","params":{
                "kind":"task","task":{"opening":1,"id":id,"task":{"task":"close"}}
            }}));
        }
        let ids: Vec<String> = futures_util::FutureExt::now_or_never(changes.recv())
            .unwrap()
            .unwrap()
            .into_iter()
            .map(|event| match event {
                Event::Task { task } => task.id.clone().into(),
                _ => panic!("expected task"),
            })
            .collect();
        assert_eq!(ids, ["1".repeat(32), "2".repeat(32)]);
    }
}

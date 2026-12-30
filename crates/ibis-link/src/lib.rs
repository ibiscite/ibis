//! One ordered shell session per handle. A broken session is terminal. Open
//! again for a new generation, never forward an old press or receipt to it.
mod deadline;
pub use deadline::Deadline;
#[doc(hidden)]
pub mod protocol;
#[doc(hidden)]
pub mod transport;
#[doc(hidden)]
pub mod wire;

use serde_json::Value;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;
use transport::{Endpoint, Framed, Stream, frame_error, read_started, remaining, send_value_by};

/// A persistent observer waits between failed attempts. Never queue an
/// action for the successor while the current connection is down.
pub const RECONNECT_DELAY: std::time::Duration = std::time::Duration::from_secs(2);

pub enum Kind {
    /// The installed engine executable and, for isolated shells, a profile root.
    Picker { program: PathBuf, config: Option<PathBuf> },
    /// GTK installs the command and the window executable together.
    Adjacent,
    /// A pane hosted in the command itself.
    Pane,
    /// A local program using the public method table over this same link.
    Rpc {
        app_libraries: bool,
        budget: fn(&str) -> Deadline,
    },
}

pub enum Frame<'a> {
    Reply(&'a [u8]),
    Change(&'a [u8]),
    Closed,
}

type Callback = Box<dyn FnMut(Frame<'_>) + Send>;
struct Pending {
    id: Value,
    reply: mpsc::SyncSender<io::Result<Vec<u8>>>,
}

#[derive(Default)]
struct State {
    closed: bool,
    pending: Option<Pending>,
    callback: Option<Arc<Mutex<Callback>>>,
    control: Option<Stream>,
}

/// The socket is never shared between sessions, even if two callers use
/// the same request id. Dropping a handle cancels its outstanding work.
pub struct Link {
    state: Arc<Mutex<State>>,
    writer: Mutex<Option<Stream>>,
    reader: Mutex<Option<JoinHandle<()>>>,
    private: bool,
    budget: fn(&str) -> Deadline,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn picker_budget(method: &str) -> Deadline {
    deadline::for_method(method).unwrap_or(Deadline::Read)
}

pub fn open(kind: Kind) -> io::Result<Link> {
    use transport::Mode;
    let (program, config, mode, budget): (_, _, _, fn(&str) -> Deadline) = match kind {
        Kind::Picker { program, config } => (program, config, Mode::Picker, picker_budget),
        Kind::Adjacent => (
            std::env::current_exe()?.with_file_name("ibis"),
            None,
            Mode::Picker,
            picker_budget,
        ),
        Kind::Pane => (std::env::current_exe()?, None, Mode::Picker, picker_budget),
        Kind::Rpc { app_libraries, budget } => (
            std::env::current_exe()?,
            None,
            if app_libraries { Mode::AppRpc } else { Mode::Rpc },
            budget,
        ),
    };
    let config = config.as_deref();
    match Endpoint::for_program(&program, config, false) {
        Ok(endpoint) => endpoint.link(mode, budget),
        Err(error) if absent(&error) => Endpoint::for_program(&program, config, true)?.link(mode, budget),
        Err(error) => Err(error),
    }
}

fn absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ReadOnlyFilesystem
    )
}

impl Link {
    pub(crate) fn new(framed: Framed, private: bool, budget: fn(&str) -> Deadline) -> io::Result<Self> {
        let Framed { mut reader, writer } = framed;
        let control = writer.try_clone()?;
        let state = Arc::new(Mutex::new(State {
            control: Some(control),
            ..State::default()
        }));
        let shared = state.clone();
        let worker = std::thread::Builder::new().name("ibis-link".into()).spawn(move || {
            let result = ibis_os::panic_guard::attempt(|| -> io::Result<()> {
                while let Some(frame) = read_started::<Value>(&mut reader)? {
                    route(&shared, frame)?;
                }
                Ok(())
            });
            let reason = match result {
                Ok(Err(error)) => error,
                _ => io::ErrorKind::BrokenPipe.into(),
            };
            finish(&shared, reason);
        })?;
        Ok(Self {
            state,
            writer: Mutex::new(Some(writer)),
            reader: Mutex::new(Some(worker)),
            private,
            budget,
        })
    }

    /// Register before sending. Frames run in wire order on the
    /// reader thread. Closed ends the session. Copy borrowed bytes before
    /// returning. Do not block the reader or call send/close from here.
    pub fn on_frame(&self, callback: impl FnMut(Frame<'_>) + Send + 'static) -> io::Result<()> {
        let mut state = lock(&self.state);
        if state.closed || state.callback.is_some() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        state.callback = Some(Arc::new(Mutex::new(Box::new(callback))));
        Ok(())
    }

    pub fn is_private(&self) -> bool {
        self.private
    }
    pub fn is_open(&self) -> bool {
        !lock(&self.state).closed
    }

    /// One request and its matching reply. The same absolute deadline
    /// bounds both directions, even while changes arrive. Never retry bytes
    /// after a write, since the engine may already have committed them.
    pub fn send(&self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let start = Instant::now();
        let frame = protocol::parse_json(bytes).map_err(frame_error)?;
        let method = frame["method"].as_str().ok_or(io::ErrorKind::InvalidInput)?;
        let until = start + (self.budget)(method).duration();
        let id = &frame["id"];
        if frame["jsonrpc"] != "2.0" || !(id.is_number() || id.is_string()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut writer = self.writer.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
        let (reply, response) = mpsc::sync_channel(1);
        {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(io::ErrorKind::NotConnected.into());
            }
            state.pending = Some(Pending { id: id.clone(), reply });
        }
        let result = (|| {
            send_value_by(writer.as_mut().ok_or(io::ErrorKind::NotConnected)?, &frame, until)?;
            let bytes = response.recv_timeout(remaining(until)?).map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
                mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
            })?;
            remaining(until)?;
            bytes
        })();
        if result.is_err() {
            self.cancel();
        }
        drop(writer);
        result
    }

    /// May race a send. Closing the read half wakes the worker and
    /// disconnects the reply waiter, including on a completely idle peer.
    pub fn cancel(&self) {
        lock(&self.state).stop(io::ErrorKind::Interrupted.into());
    }

    /// Release an owned Rust callback without joining its thread on the UI
    /// thread. Foreign callbacks must use close and keep their context alive.
    pub fn detach(self) {
        self.cancel();
        lock(&self.reader).take();
    }

    /// No callback can be in flight on return.
    pub fn close(&self) {
        self.cancel();
        let mut reader = lock(&self.reader);
        if let Some(worker) = reader.take()
            && worker.thread().id() != std::thread::current().id()
        {
            let _ = worker.join();
        }
        lock(&self.writer).take();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close();
    }
}

fn route(state: &Mutex<State>, frame: Value) -> io::Result<()> {
    if frame["jsonrpc"] != "2.0" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = wire::encode(&frame, protocol::MAX_RESPONSE_BYTES).map_err(frame_error)?;
    let session = lock(state);
    if session.closed {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let reply = if let Some(id) = frame.get("id") {
        let pending = session.pending.as_ref().ok_or(io::ErrorKind::InvalidData)?;
        if *id != pending.id
            || frame.get("method").is_some()
            || frame.get("result").is_some() == frame.get("error").is_some()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        true
    } else if frame["method"] == "ibis/changed" {
        false
    } else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let callback = session.callback.clone();
    drop(session);
    // No session lock across foreign code. Cancellation still wakes the
    // sender even when a callback is already in progress.
    if let Some(callback) = callback {
        lock(&callback)(if reply {
            Frame::Reply(&bytes)
        } else {
            Frame::Change(&bytes)
        });
    }
    if reply {
        let pending = lock(state).pending.take().ok_or(io::ErrorKind::BrokenPipe)?;
        pending
            .reply
            .try_send(Ok(bytes))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
    }
    Ok(())
}

impl State {
    fn stop(&mut self, reason: io::Error) {
        self.closed = true;
        if let Some(pending) = self.pending.take() {
            let _ = pending.reply.try_send(Err(reason));
        }
        if let Some(control) = self.control.take() {
            control.stop_reading();
            control.stop_writing();
        }
    }
}

fn finish(state: &Mutex<State>, reason: io::Error) {
    let mut session = lock(state);
    session.stop(reason);
    let callback = session.callback.take();
    drop(session);
    if let Some(callback) = callback {
        let _ = ibis_os::panic_guard::attempt(|| lock(&callback)(Frame::Closed));
    }
}

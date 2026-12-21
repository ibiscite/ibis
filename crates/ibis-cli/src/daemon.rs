//! Same-user connections to the warm engine. The handshake precedes all RPC.
use ibis_core::contract::{Fingerprint, Language};
use ibis_engine::{Cancellation, Deadline, protocol};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub(crate) mod mcp;
pub(crate) mod picker;
mod reading;

#[cfg(unix)]
#[path = "daemon/unix.rs"]
mod native;
#[cfg(windows)]
#[path = "daemon/windows.rs"]
mod native;

#[cfg(windows)]
pub(crate) use native::create_user_file;
use native::{Address, Stream};

const PROTOCOL: u32 = 1;
const START_TIMEOUT: Duration = Deadline::Startup.duration();
const HELLO_TIMEOUT: Duration = Duration::from_secs(2);
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_secs(60);
const ACCEPT_WAIT: Duration = Duration::from_secs(2);
const ACCEPT_RETRY: Duration = Duration::from_millis(100);
const MAX_CONNECTIONS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Build {
    protocol: u32,
    version: String,
    modified_ns: u64,
    bytes: u64,
}

#[test]
fn daemon_replacement_orders_protocol_semver_and_build_identity() {
    let build = |version: &str| Build {
        protocol: 1,
        version: version.into(),
        modified_ns: 1,
        bytes: 1,
    };
    for (new, old) in [
        ("1.0.0-rc.10", "1.0.0-rc.2"),
        ("1.0.0", "1.0.0-rc.10"),
        ("0.0.0", "999.0"),
        ("broken-b", "broken-a"),
    ] {
        assert!(build(new).newer_than(&build(old)), "{new} > {old}");
        assert!(!build(old).newer_than(&build(new)));
    }
    let old = build("1.0.0+z");
    let mut new = build("1.0.0+a");
    assert!(!old.newer_than(&new));
    new.bytes += 1;
    assert!(new.newer_than(&old));
    new.protocol = 0;
    assert!(old.newer_than(&new));
}

impl Build {
    fn here() -> &'static Self {
        static BUILD: OnceLock<Build> = OnceLock::new();
        BUILD.get_or_init(|| Self::of(std::env::current_exe().ok().as_deref()))
    }

    fn of(program: Option<&Path>) -> Self {
        let file = program.and_then(|program| std::fs::metadata(program).ok());
        let modified_ns = file
            .as_ref()
            .and_then(|file| file.modified().ok())
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
            .unwrap_or_default();
        Build {
            protocol: PROTOCOL,
            version: ibis_core::VERSION.to_owned(),
            modified_ns,
            bytes: file.map_or(0, |file| file.len()),
        }
    }

    fn newer_than(&self, other: &Self) -> bool {
        self.protocol
            .cmp(&other.protocol)
            .then_with(|| {
                // Valid releases outrank malformed peers. Order two malformed
                // versions literally so replacement stays deterministic.
                match (
                    semver::Version::parse(&self.version),
                    semver::Version::parse(&other.version),
                ) {
                    (Ok(a), Ok(b)) => a.cmp_precedence(&b),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Less,
                    (Err(_), Err(_)) => self.version.cmp(&other.version),
                }
            })
            .then_with(|| self.modified_ns.cmp(&other.modified_ns))
            .then_with(|| self.bytes.cmp(&other.bytes))
            .is_gt()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    Rpc,
    Cli,
    /// A picker: search through Copy, and a paste while holding the delivery fence.
    Picker,
    Reading(reading::Selection),
}

/// The daemon reads the mode only once the builds match, so a client that
/// names a mode this build lacks still gets the build reply and can drain it.
#[derive(Serialize, Deserialize)]
struct Hello<M = Mode> {
    build: Build,
    mode: M,
}

/// Identifies the running engine and counts file parses for diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    pub pid: u32,
    pub library_loads: u64,
    pub cli_connections: u64,
    pub mcp_sessions: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Welcome {
    Ready(Status),
    DifferentBuild(Build),
    Draining,
    Busy,
}

/// Each installed Ibis keeps its own warm engine: the instance is chosen by the
/// configuration and by the folder the program lives in, so the Nightly's
/// command and the native app never refuse each other, while an upgrade in
/// place still drains the older build. Every instance shares the same files.
#[derive(Clone)]
pub struct Endpoint(Address);

impl Endpoint {
    pub fn new(config: &Path, program: &Path, runtime_root: Option<&Path>) -> io::Result<Self> {
        let config = std::path::absolute(config)?;
        Address::new(&Self::namespace(&config, &Self::installation(program)), runtime_root).map(Self)
    }

    /// The installation a program belongs to: the resolved folder it lives in,
    /// so a command linked elsewhere, such as `~/.local/bin/ibis`, joins the
    /// installation it points at.
    pub fn installation(program: &Path) -> PathBuf {
        // Resolve the program itself so a link joins its target; a program that
        // cannot be resolved still names its folder in the same resolved form.
        if let Some(folder) = std::fs::canonicalize(program)
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
        {
            return folder;
        }
        program.parent().map_or_else(
            || program.to_path_buf(),
            |folder| std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()),
        )
    }

    /// Sixteen hex digits of the configuration and the installation, so a
    /// socket path stays short and a pipe name stays valid.
    pub fn namespace(config: &Path, installation: &Path) -> String {
        let mut key = config.as_os_str().as_encoded_bytes().to_vec();
        key.push(0);
        key.extend_from_slice(installation.as_os_str().as_encoded_bytes());
        Fingerprint::of_bytes(&key).as_str()[..16].to_owned()
    }

    pub fn current() -> io::Result<Self> {
        let config = ibis_engine::identity::config_dir().ok_or(io::ErrorKind::NotFound)?;
        let program = std::env::current_exe()?;
        let root = if cfg!(target_os = "linux") {
            std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        } else if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            None
        };
        Self::new(&config, &program, root.as_deref())
    }

    /// Connect to an existing daemon's public method-table transport.
    pub fn connect(&self, program: &Path) -> io::Result<Connection> {
        self.0.prepare()?;
        self.open(&Mode::Rpc, &Build::of(Some(program)))
    }

    /// Open the same reading session as the native adapter in cross-platform tests.
    #[doc(hidden)]
    pub fn connect_reading(&self, program: &Path, language: Language, file: Option<PathBuf>) -> io::Result<Connection> {
        self.0.prepare()?;
        self.open(
            &Mode::Reading(reading::Selection { language, file }),
            &Build::of(Some(program)),
        )
    }

    pub(super) fn client() -> io::Result<Connection> {
        Self::current()?.connect_or_start(Mode::Cli)
    }

    fn open(&self, mode: &Mode, build: &Build) -> io::Result<Connection> {
        let until = Instant::now() + HELLO_TIMEOUT;
        Self::handshake(self.0.connect()?, mode, build, until)
    }

    fn handshake(stream: Stream, mode: &Mode, build: &Build, until: Instant) -> io::Result<Connection> {
        let mut framed = Framed::new(stream)?;
        let hello = Hello {
            build: build.clone(),
            mode,
        };
        send_frame_by(&mut framed.writer, &hello, until)?;
        match framed.response_by(until)? {
            Welcome::Ready(status) => {
                framed.session()?;
                Ok(Connection { framed, status })
            }
            Welcome::DifferentBuild(server) if build.newer_than(&server) => {
                send_frame_by(&mut framed.writer, &Value::from("drain"), until)?;
                if !matches!(framed.response_by(until)?, Welcome::Draining) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Err(io::ErrorKind::WouldBlock.into())
            }
            Welcome::DifferentBuild(_) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a newer Ibis engine is running",
            )),
            Welcome::Draining => Err(io::ErrorKind::WouldBlock.into()),
            Welcome::Busy => Err(io::ErrorKind::ResourceBusy.into()),
        }
    }

    fn connect_or_start(&self, mode: Mode) -> io::Result<Connection> {
        self.0.prepare()?;
        let build = Build::here();
        // Only an active delivery needs the longer startup window. A
        // nonresponsive listener still gets the ordinary startup grace.
        let mut delivering = self.0.lock("delivery")?.is_none();
        if delivering && matches!(mode, Mode::Cli) {
            // A starter (or a concurrent probe) can hold the delivery fence
            // briefly. Give it time to clear before falling back. During an
            // actual delivery Word still needs a local answer if there is no
            // live daemon, since the successor is waiting for Word to finish.
            let until = Instant::now() + HELLO_TIMEOUT;
            loop {
                let connection = self
                    .0
                    .connect()
                    .and_then(|stream| Self::handshake(stream, &mode, build, until));
                match connection {
                    Err(error) if unavailable(&error) && Instant::now() < until => {}
                    result => return result,
                }
                if self.0.lock("delivery")?.is_some() {
                    delivering = false;
                    break;
                }
                std::thread::sleep(ACCEPT_RETRY.min(until.saturating_duration_since(Instant::now())));
            }
        }
        let deadline = Instant::now()
            + if delivering {
                START_TIMEOUT
            } else {
                START_TIMEOUT - Deadline::HeldWrite.duration() - Deadline::Delivery.duration()
            };
        let mut pause = Duration::from_millis(10);
        let mut launch: Option<native::Process> = None;
        let mut starter = None;
        let mut launches = 0;
        let result = (|| {
            loop {
                remaining(deadline)?;
                let until = deadline.min(Instant::now() + HELLO_TIMEOUT);
                match self.0.connect() {
                    Ok(stream) => match Self::handshake(stream, &mode, build, until) {
                        Ok(connection) => return Ok(connection),
                        Err(error) if unavailable(&error) => {}
                        Err(error) => return Err(error),
                    },
                    Err(error)
                        if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) =>
                    {
                        if starter.is_none() {
                            starter = self.0.lock("start")?;
                            if starter.is_some() {
                                // Another starter may have just published its listener.
                                continue;
                            }
                        } else {
                            if let Some(child) = launch.as_mut()
                                && child.has_exited()?
                            {
                                launch = None;
                            }
                            // A predecessor can remove its socket before releasing its
                            // lifetime lease. Probe the lease before spending a launch.
                            if launch.is_none() && self.0.lock("engine")?.is_some() {
                                if launches == 2 {
                                    return Err(io::ErrorKind::ConnectionRefused.into());
                                }
                                launch = Some(native::Process::spawn(&std::env::current_exe()?)?);
                                launches += 1;
                            }
                        }
                    }
                    Err(error) if unavailable(&error) => {}
                    Err(error) => return Err(error),
                }
                std::thread::sleep(pause.min(deadline.saturating_duration_since(Instant::now())));
                pause = (pause * 2).min(Duration::from_millis(160));
            }
        })();
        if let Some(child) = launch {
            child.reap();
        }
        result
    }
}

fn unavailable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
    )
}

/// A handshaken daemon connection with the same framing as `ibis serve`.
pub struct Connection {
    framed: Framed,
    status: Status,
}

impl Connection {
    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn send(&mut self, message: &Value) -> io::Result<()> {
        self.framed.send(message)
    }

    pub fn receive(&mut self) -> io::Result<Value> {
        self.framed.receive()
    }

    pub(super) fn exchange<T: DeserializeOwned>(&mut self, request: impl Serialize, budget: Deadline) -> io::Result<T> {
        let until = Instant::now() + budget.duration();
        #[cfg(unix)]
        let _operation = self.framed.writer.settle_on_interrupt()?;
        send_frame_by(&mut self.framed.writer, &request, until)?;
        self.framed.response_by(until)
    }
}

struct Framed {
    reader: BufReader<Stream>,
    writer: Stream,
}

impl Framed {
    fn new(stream: Stream) -> io::Result<Self> {
        Ok(Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        })
    }

    /// A session can sit idle between turns (and MCP notifications). Picker
    /// request budgets start at the first frame byte.
    fn session(&mut self) -> io::Result<()> {
        self.reader.get_mut().set_read_timeout(None)?;
        self.writer.set_write_timeout(WRITE_TIMEOUT)
    }

    fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        send_frame(&mut self.writer, message)
    }

    fn receive<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        read_started(&mut self.reader)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn response_by<T: DeserializeOwned>(&mut self, until: Instant) -> io::Result<T> {
        read_frame_by(&mut self.reader, FrameSize::Response, until)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn request_by<T: DeserializeOwned>(&mut self, until: Instant) -> io::Result<Option<T>> {
        read_frame_by(&mut self.reader, FrameSize::Request, until)
    }
}

fn remaining(until: Instant) -> io::Result<Duration> {
    until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

enum FrameSize {
    Request,
    Response,
}

fn first_frame_byte(reader: &mut BufReader<Stream>) -> io::Result<bool> {
    if reader.buffer().is_empty() {
        reader.get_mut().set_read_timeout(None)?;
    }
    Ok(!reader.fill_buf()?.is_empty())
}

/// Idle sessions can wait indefinitely for the next frame. The first byte
/// starts the deadline for completing its header and body.
fn read_started<T: DeserializeOwned>(reader: &mut BufReader<Stream>) -> io::Result<Option<T>> {
    if !first_frame_byte(reader)? {
        return Ok(None);
    }
    read_frame_by(reader, FrameSize::Response, Instant::now() + Deadline::Read.duration())
}

fn read_frame_by<T: DeserializeOwned>(
    reader: &mut BufReader<Stream>,
    size: FrameSize,
    until: Instant,
) -> io::Result<Option<T>> {
    let mut reader = ReadBy {
        reader,
        until,
        error: None,
    };
    let frame = match size {
        FrameSize::Request => protocol::read_frame(&mut reader),
        FrameSize::Response => protocol::read_response_frame(&mut reader),
    };
    remaining(until)?;
    if let Some(error) = reader.error {
        return Err(error.into());
    }
    let frame = decode(frame)?;
    remaining(until)?;
    Ok(frame)
}

struct ReadBy<'a> {
    reader: &'a mut BufReader<Stream>,
    until: Instant,
    error: Option<io::ErrorKind>,
}

impl Read for ReadBy<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(bytes)?;
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for ReadBy<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let left = remaining(self.until)?;
        if self.reader.buffer().is_empty() {
            self.reader
                .get_mut()
                .set_read_timeout(Some(left))
                .map_err(|error| remember(&mut self.error, error))?;
        }
        self.reader.fill_buf().map_err(|error| remember(&mut self.error, error))
    }

    fn consume(&mut self, count: usize) {
        self.reader.consume(count);
    }
}

fn send_frame(writer: &mut Stream, message: &impl Serialize) -> io::Result<()> {
    send_frame_by(writer, message, Instant::now() + WRITE_TIMEOUT)
}

fn send_frame_by(writer: &mut Stream, message: &impl Serialize, until: Instant) -> io::Result<()> {
    remaining(until)?;
    let message = serde_json::to_value(message).map_err(io::Error::other)?;
    send_value_by(writer, &message, until)
}

fn send_value_by(writer: &mut Stream, message: &Value, until: Instant) -> io::Result<()> {
    remaining(until)?;
    let mut writer = WriteBy {
        writer,
        until,
        error: None,
    };
    let result = protocol::write_frame(&mut writer, message);
    remaining(until)?;
    if let Some(error) = writer.error {
        return Err(error.into());
    }
    result.map_err(frame_error)
}

struct WriteBy<'a> {
    writer: &'a mut Stream,
    until: Instant,
    error: Option<io::ErrorKind>,
}

impl Write for WriteBy<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = remaining(self.until)?;
        self.writer
            .set_write_timeout(left)
            .and_then(|()| self.writer.write(bytes))
            .map_err(|error| remember(&mut self.error, error))
    }

    fn flush(&mut self) -> io::Result<()> {
        remaining(self.until)?;
        self.writer.flush().map_err(|error| remember(&mut self.error, error))
    }
}

/// Framing errors omit transport details. Keep the underlying error kind for
/// fallback decisions without retaining the peer's data in diagnostics.
fn remember(stored: &mut Option<io::ErrorKind>, error: io::Error) -> io::Error {
    let kind = match error.kind() {
        io::ErrorKind::WouldBlock => io::ErrorKind::TimedOut,
        // The standard library retries Interrupted in read_exact/write_all.
        kind => kind,
    };
    if kind != io::ErrorKind::Interrupted {
        *stored = Some(kind);
    }
    kind.into()
}

fn decode<T: DeserializeOwned>(frame: Result<Option<Value>, protocol::FrameError>) -> io::Result<Option<T>> {
    frame
        .map_err(frame_error)?
        .map(|value| serde_json::from_value(value).map_err(io::Error::other))
        .transpose()
}

fn frame_error(error: protocol::FrameError) -> io::Error {
    let kind = match error {
        protocol::FrameError::UnexpectedEof => io::ErrorKind::UnexpectedEof,
        protocol::FrameError::Io => io::ErrorKind::ConnectionReset,
        _ => io::ErrorKind::InvalidData,
    };
    io::Error::new(kind, error)
}

#[derive(Default)]
struct Connections {
    draining: AtomicBool,
    cli_connections: AtomicU64,
    mcp_sessions: AtomicU64,
    active: Mutex<Active>,
    closed: Condvar,
}

struct Active {
    streams: BTreeMap<u64, ActiveStream>,
    idle_since: Instant,
}

struct ActiveStream {
    stream: Stream,
    /// A granted native clipboard write must end before closing its reader.
    delivery: Arc<Mutex<()>>,
}

impl Default for Active {
    fn default() -> Self {
        Self {
            streams: BTreeMap::new(),
            idle_since: Instant::now(),
        }
    }
}

impl Connections {
    fn active(&self) -> std::sync::MutexGuard<'_, Active> {
        self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn drain(&self) {
        self.draining.store(true, Ordering::Release);
        let active = self.active();
        for link in active.streams.values() {
            if let Ok(_turn) = link.delivery.try_lock() {
                link.stream.stop_reading();
            }
        }
    }
}

struct Connected(Arc<Connections>, u64);
impl Drop for Connected {
    fn drop(&mut self) {
        let mut active = self.0.active();
        active.streams.remove(&self.1);
        if active.streams.is_empty() {
            active.idle_since = Instant::now();
        }
        self.0.closed.notify_all();
    }
}

pub(super) fn run() -> io::Result<()> {
    let _ = Build::here();
    let endpoint = Endpoint::current()?;
    endpoint.0.prepare()?;
    std::env::set_current_dir(endpoint.0.runtime_dir())?;
    let _lifetime = endpoint.0.lock("engine")?.ok_or(io::ErrorKind::AlreadyExists)?;
    // A relay mid-delivery holds the fence; the successor waits for its
    // paste to end before it takes over the engine's files.
    let delivery_fence = {
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(fence) = endpoint.0.lock("delivery")? {
                break fence;
            }
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(ACCEPT_RETRY);
        }
    };
    let mut listener = endpoint.0.listen()?;
    drop(delivery_fence);
    ibis_engine::identity::use_saved_key(true).map_err(io::Error::other)?;
    #[cfg(unix)]
    ibis_sources::adapter::guard_daemon_children(std::env::current_exe()?);
    let host = Arc::new(crate::headless::Host::new().map_err(|_| io::Error::other("engine unavailable"))?);
    let clients = Arc::new(Connections::default());
    let mut serial = 0;
    while !clients.draining.load(Ordering::Acquire) {
        let timeout = {
            let active = clients.active();
            if active.streams.is_empty() {
                ACCEPT_WAIT.min(IDLE.saturating_sub(active.idle_since.elapsed()))
            } else {
                ACCEPT_WAIT
            }
        };
        if timeout.is_zero() {
            break;
        }
        let stream = match listener.accept(timeout) {
            Ok(Some(stream)) => stream,
            Ok(None) => continue,
            Err(error) => {
                accept_failure("accept", &error);
                continue;
            }
        };
        let mut active = clients.active();
        if active.streams.len() >= MAX_CONNECTIONS {
            drop(active);
            let _ = reject_busy(stream);
            continue;
        }
        let control = match stream.try_clone() {
            Ok(control) => control,
            Err(error) => {
                drop(active);
                accept_failure("clone connection", &error);
                continue;
            }
        };
        serial += 1;
        let delivery = Arc::new(Mutex::new(()));
        active.streams.insert(
            serial,
            ActiveStream {
                stream: control,
                delivery: delivery.clone(),
            },
        );
        drop(active);
        let established = Connected(clients.clone(), serial);
        let host = host.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("ibis-connection".into())
            .spawn(move || {
                let established = established;
                let _ = serve(stream, &host, &established.0, &delivery);
            })
        {
            accept_failure("spawn connection handler", &error);
        }
    }
    clients.drain();
    host.wake_picker_watches();
    drop(
        clients
            .closed
            .wait_while(clients.active(), |active| !active.streams.is_empty()),
    );
    Ok(())
}

fn accept_failure(operation: &str, error: &io::Error) {
    let _ = writeln!(io::stderr(), "ibis daemon: {operation}: {error}");
    std::thread::sleep(ACCEPT_RETRY);
}

fn reject_busy(stream: Stream) -> io::Result<()> {
    let until = Instant::now() + HELLO_TIMEOUT;
    let mut framed = Framed::new(stream)?;
    if framed.request_by::<Hello>(until)?.is_some() {
        send_frame_by(&mut framed.writer, &Welcome::Busy, until)?;
        // On Windows closing the server end can discard unread pipe bytes.
        let _ = framed.request_by::<Value>(until);
    }
    Ok(())
}

fn serve(
    stream: Stream,
    host: &crate::headless::Host,
    connections: &Connections,
    delivery: &Mutex<()>,
) -> io::Result<()> {
    let until = Instant::now() + HELLO_TIMEOUT;
    let mut framed = Framed::new(stream)?;
    let Some(hello): Option<Hello<Value>> = framed.request_by(until)? else {
        return Ok(());
    };
    let local = Build::here();
    if connections.draining.load(Ordering::Acquire) {
        return send_frame_by(&mut framed.writer, &Welcome::Draining, until);
    }
    if hello.build != *local {
        send_frame_by(&mut framed.writer, &Welcome::DifferentBuild(local.clone()), until)?;
        // Keep the pipe alive while either client reads the mismatch reply.
        let next = framed.request_by::<String>(until)?;
        if hello.build.newer_than(local) && next.as_deref() == Some("drain") {
            send_frame_by(&mut framed.writer, &Welcome::Draining, until)?;
            connections.drain();
        }
        return Ok(());
    }
    let mode: Mode = serde_json::from_value(hello.mode).map_err(|_| io::ErrorKind::InvalidData)?;
    let ready = Welcome::Ready(Status {
        pid: std::process::id(),
        library_loads: host.library_loads(),
        cli_connections: connections.cli_connections.load(Ordering::Relaxed),
        mcp_sessions: connections.mcp_sessions.load(Ordering::Relaxed),
    });
    send_frame_by(&mut framed.writer, &ready, until)?;
    framed.session()?;
    match mode {
        Mode::Rpc => {
            let engine = host.rpc_engine().map_err(|_| io::Error::other("engine unavailable"))?;
            crate::server::serve(engine, framed.reader, framed.writer).map_err(frame_error)
        }
        Mode::Reading(selection) => reading::serve(
            host.cli_engine(),
            selection,
            &host.picker_checks,
            framed.reader,
            framed.writer,
        )
        .map_err(frame_error),
        Mode::Cli => {
            connections.cli_connections.fetch_add(1, Ordering::Relaxed);
            serve_cli(framed, host, connections)
        }
        Mode::Picker => {
            let endpoint = Endpoint::current()?;
            picker::warm(
                framed,
                host,
                &connections.draining,
                picker::Access::Warm {
                    turn: delivery,
                    paste: Some(&endpoint),
                },
            )
        }
    }
}

/// The warm engine's identity and counters, starting it if none runs: for
/// people and tests that need to see which engine answers.
pub fn status() -> io::Result<Status> {
    Ok(Endpoint::current()?.connect_or_start(Mode::Rpc)?.status)
}

/// The same Library session on private streams when the daemon is unavailable.
pub fn reading_stdio(
    language: Language,
    file: Option<PathBuf>,
    reader: impl io::BufRead,
    writer: impl Write + Send,
) -> io::Result<()> {
    ibis_engine::identity::use_saved_key(true).map_err(io::Error::other)?;
    reading::serve(
        crate::headless::engine(),
        reading::Selection { language, file },
        &ibis_engine::picker::connection::Checks::default(),
        reader,
        writer,
    )
    .map_err(frame_error)
}

/// A Library view's stream relayed byte for byte to the warm daemon. `Ok(false)`
/// means no daemon could be reached, so the caller serves the view itself.
pub fn library_relay(language: Language, file: Option<PathBuf>) -> io::Result<bool> {
    let selection = reading::Selection { language, file };
    let connection = Endpoint::current().and_then(|endpoint| {
        drop(endpoint.connect_or_start(Mode::Rpc)?);
        endpoint.open(&Mode::Reading(selection), Build::here())
    });
    let Connection {
        framed: Framed { mut reader, mut writer },
        ..
    } = match connection {
        Ok(connection) => connection,
        // No daemon, a full one, or another build's: the caller opens its own engine.
        Err(_) => return Ok(false),
    };
    std::thread::Builder::new()
        .name("ibis-library-relay".into())
        .spawn(move || {
            // The view closing its end ends the relay; nothing it asked is still owed.
            let _ = io::copy(&mut io::stdin().lock(), &mut writer);
            std::process::exit(0);
        })?;
    let mut stdout = io::stdout().lock();
    loop {
        let chunk = io::BufRead::fill_buf(&mut reader)?;
        if chunk.is_empty() {
            return Ok(true);
        }
        stdout.write_all(chunk)?;
        stdout.flush()?;
        let read = chunk.len();
        io::BufRead::consume(&mut reader, read);
    }
}

/// A picker shell's engine on its standard streams: the warm daemon over its
/// authenticated socket, holding one picker session from search through Copy,
/// or, when no daemon of this build can be used, an engine of the shell's own.
///
/// WinUI and GTK perform the desktop write. Their relay holds the delivery
/// fence until they acknowledge that the write has finished.
pub fn picker_app() -> io::Result<()> {
    picker::app()
}

fn picker_connection() -> io::Result<(Connection, Endpoint)> {
    let endpoint = Endpoint::current()?;
    // A second, single-attempt pipe open can race another channel for the
    // listener. Keep the authenticated connection that handled startup.
    Ok((endpoint.connect_or_start(Mode::Picker)?, endpoint))
}

/// Word owns a single ordered connection, without app channel framing.
pub fn picker_daemon() -> io::Result<()> {
    match picker_connection() {
        Ok((connection, endpoint)) => relay_picker(
            picker::Relay::new(connection.framed, BufReader::new(io::stdin()), io::stdout()),
            endpoint,
        ),
        // No daemon, a full one, or another build's that will not drain: the
        // shell still gets a working picker on an engine of its own.
        Err(_) => private_picker(picker::PRIVATE_PROFILE, true),
    }
}

/// The endpoint fence belongs to the relay, independent of daemon lifetime.
/// Even a lost Held acknowledgement must not release it during a Word write.
fn relay_picker(mut relay: picker::Relay, endpoint: Endpoint) -> io::Result<()> {
    use crate::rpc::{self, Message, Request};
    use ibis_core::contract::{ErrorCode, picker::DeliveryAck};
    use ibis_engine::ShellMethod;

    let mut lease = picker::Lease::default();
    while let Some((start, frame)) = relay.request(lease.limit())? {
        let (id, method, params) = match rpc::parse_message_for(&frame, ShellMethod::parse) {
            Message::Request(Request {
                id: Some(id),
                method,
                params,
            }) => (id, method, params),
            Message::Reply(_) => {
                let until = lease.deadline(start, Deadline::Read);
                relay.forward(&frame, until)?;
                let reply = relay.reply(until)?;
                relay.send(&reply, until)?;
                continue;
            }
            _ => continue,
        };
        let until = lease.deadline(start, method.deadline());
        let refusal = |code: ErrorCode| {
            let error = ibis_engine::picker::connection::refusal(ibis_engine::catalogue::language(), code.into());
            rpc::shell_failure(Some(&id), &error)
        };
        let held = method.turn() == ibis_engine::Turn::Held;
        let lock = if held {
            let Some(lock) = endpoint.0.lock("delivery")? else {
                relay.send(&refusal(ErrorCode::Cancelled), until)?;
                continue;
            };
            Some(lock)
        } else {
            None
        };
        let receipt = lease.matches(method, params);
        let response = |relay: &mut picker::Relay| -> io::Result<Value> {
            let reply = relay.reply(until)?;
            if reply["jsonrpc"] != "2.0"
                || rpc::RequestId::parse(&reply["id"]).as_ref() != Some(&id)
                || reply.get("result").is_some() == reply.get("error").is_some()
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(reply)
        };
        let reply = relay.forward(&frame, until).and_then(|()| response(&mut relay));
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                let code = match error.kind() {
                    io::ErrorKind::InvalidData => ErrorCode::BadInput,
                    io::ErrorKind::TimedOut => ErrorCode::TimedOut,
                    _ => ErrorCode::SourceUnavailable,
                };
                if let Some(limit) = lease.limit()
                    && !receipt
                {
                    // The upstream turn is over. Keep the Word fence while the
                    // shell finishes its native write and sends the receipt.
                    relay.lost = true;
                    relay.send(&refusal(code), limit.min(Instant::now() + WRITE_TIMEOUT))?;
                    continue;
                }
                if code != ErrorCode::SourceUnavailable || receipt {
                    relay.send(&refusal(code), until)?;
                }
                return Err(error);
            }
        };
        relay.send(&reply, until)?;
        if receipt && reply.get("result").is_some() {
            lease.finish();
        }
        if held && reply.get("result").is_some() {
            let ack = relay.acknowledgement(until)?;
            if ack == DeliveryAck::Held {
                if reply["result"]["editor"].is_object() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                lease.hold(params["delivery"].clone(), reply["result"]["word"].is_object(), lock);
                relay.lost = relay.forward(&serde_json::to_value(ack)?, until).is_err();
            } else {
                relay.forward(&serde_json::to_value(ack)?, until)?;
                if reply["result"]["editor"].is_object() {
                    let reply = response(&mut relay)?;
                    relay.send(&reply, until)?;
                }
            }
        }
    }
    Ok(())
}

/// A picker engine of the shell's own over its standard streams, for when the
/// daemon cannot be reached: the same turns and files, without the socket.
pub fn picker_stdio() -> io::Result<()> {
    private_picker(picker::PRIVATE_PROFILE, true)
}

fn private_picker(profile: &str, paste: bool) -> io::Result<()> {
    ibis_engine::identity::use_saved_key(true).map_err(io::Error::other)?;
    let host = crate::headless::Host::new().map_err(|_| io::Error::other("engine unavailable"))?;
    picker::private(&host, profile, paste)
}

fn serve_cli(framed: Framed, host: &crate::headless::Host, connections: &Connections) -> io::Result<()> {
    use crate::headless::Intent;
    let mut engine = host.cli_engine().map_err(|_| io::Error::other("engine unavailable"))?;
    let Framed { mut reader, mut writer } = framed;
    let cancel = Cancellation::default();
    let switch = std::thread::scope(|scope| {
        let (requests, work) = mpsc::sync_channel(1);
        let control = writer.try_clone()?;
        let (engine, writer, cancelled) = (&mut engine, &mut writer, &cancel);
        let working = std::thread::Builder::new()
            .name("ibis-cli-request".into())
            .spawn_scoped(scope, move || {
                for request in work {
                    let reply = host.answer(engine, request, cancelled);
                    if let Err(error) = send_frame(writer, &reply) {
                        control.stop_reading();
                        return Err(error);
                    }
                }
                Ok(())
            })?;
        let input = loop {
            match read_started(&mut reader) {
                Ok(Some(Intent::StartMcp(options))) => break Ok(Some(options)),
                Ok(Some(request)) => {
                    if requests.try_send(request).is_err() {
                        break Err(io::ErrorKind::InvalidData.into());
                    }
                }
                Ok(None) => break Ok(None),
                Err(error) => break Err(error),
            }
        };
        if !matches!(input, Ok(Some(_))) && !connections.draining.load(Ordering::Acquire) {
            cancel.cancel();
        }
        drop(requests);
        working.join().map_err(|_| io::ErrorKind::BrokenPipe)??;
        input
    })?;
    if let Some(options) = switch {
        connections.mcp_sessions.fetch_add(1, Ordering::Relaxed);
        let mut framed = Framed { reader, writer };
        framed.session()?;
        mcp::serve(engine, framed, options, &connections.draining)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Build;

    #[test]
    fn drain_order_uses_protocol_then_semver_then_file_identity() {
        let build = |version: &str| Build {
            protocol: 1,
            version: version.into(),
            modified_ns: 1,
            bytes: 10,
        };
        for (old, new) in [
            ("1.0.0-rc.2", "1.0.0-rc.10"),
            ("1.0.0-rc.10", "1.0.0"),
            ("999", "0.1.0"),
            ("broken-a", "broken-b"),
        ] {
            assert!(build(new).newer_than(&build(old)), "{old} < {new}");
            assert!(!build(old).newer_than(&build(new)));
        }
        let current = build("1.0.0+z");
        let same = build("1.0.0+a");
        assert!(!current.newer_than(&same));
        assert!(Build { bytes: 11, ..same }.newer_than(&current));
        assert!(
            Build {
                protocol: 2,
                ..build("0.1.0")
            }
            .newer_than(&current)
        );
    }
}

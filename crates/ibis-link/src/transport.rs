//! Same-user connections to the warm engine. The handshake precedes all RPC.
use crate::{Deadline, protocol};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::FileLock;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

#[cfg(unix)]
#[path = "unix.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;

use native::Address;
#[cfg(windows)]
pub use native::create_user_file;
pub use native::{Listener, Stream};

#[path = "packets.rs"]
pub mod packets;

const PROTOCOL: u32 = 2;

/// Both directions check the OS-supplied identity before any frame.
pub fn same_user<T: Eq>(expected: T, peer: T) -> io::Result<()> {
    if expected == peer {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}
pub const START_TIMEOUT: Duration = Deadline::Startup.duration();
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(2);
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub const ACCEPT_RETRY: Duration = Duration::from_millis(100);
pub const MAX_CONNECTIONS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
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
    pub fn here() -> &'static Self {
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

    pub fn newer_than(&self, other: &Self) -> bool {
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Rpc,
    AppRpc,
    Cli,
    /// A picker: search through Copy, and a paste while holding the delivery fence.
    Picker,
    /// The words Undo needs while Citation history is off. See the engine's `held`.
    Words,
}

/// The daemon reads the mode only once the builds match, so a client that
/// names a mode this build lacks still gets the build reply and can drain it.
#[derive(Serialize, Deserialize)]
pub struct Hello<M = Mode> {
    pub build: Build,
    pub mode: M,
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
pub enum Welcome {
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
pub struct Endpoint {
    address: Address,
    program: PathBuf,
    config: PathBuf,
    #[cfg(unix)]
    root: Option<PathBuf>,
    explicit: bool,
    private: bool,
}

impl Endpoint {
    pub fn new(config: &Path, program: &Path, runtime_root: Option<&Path>) -> io::Result<Self> {
        let config = std::path::absolute(config)?;
        let namespace = Self::namespace(&config, &Self::installation(program));
        Ok(Self {
            address: Address::new(&namespace, runtime_root)?,
            config,
            program: program.into(),
            #[cfg(unix)]
            root: runtime_root.map(Path::to_owned),
            explicit: true,
            private: false,
        })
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
        Self::for_program(&std::env::current_exe()?, None, false)
    }

    pub fn for_program(program: &Path, config: Option<&Path>, private: bool) -> io::Result<Self> {
        let explicit = config.is_some();
        let config = config
            .map(Path::to_owned)
            .or_else(ibis_os::paths::config_dir)
            .ok_or(io::ErrorKind::NotFound)?;
        let config = std::path::absolute(config)?;
        let root = if cfg!(target_os = "linux") {
            std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        } else if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            None
        };
        if private {
            let name = format!("private-{}", Self::namespace(&config, &Self::installation(program)));
            let base = if cfg!(windows) {
                config.as_path()
            } else {
                Path::new("/tmp")
            };
            return Ok(Self {
                address: Address::new(&name, Some(base))?,
                config,
                program: program.into(),
                #[cfg(unix)]
                root,
                explicit,
                private,
            });
        }
        let mut endpoint = Self::new(&config, program, root.as_deref())?;
        endpoint.explicit = explicit;
        Ok(endpoint)
    }

    pub fn prepare(&self) -> io::Result<()> {
        self.address.prepare()
    }

    pub fn listen(&self) -> io::Result<Listener> {
        self.address.listen()
    }

    pub fn runtime_dir(&self) -> &Path {
        self.address.runtime_dir()
    }

    // Different runtime roots, including a missing XDG_RUNTIME_DIR, must
    // never let two processes acquire the same installation's files.
    pub fn lease(&self) -> io::Result<Option<FileLock>> {
        let dir = self.config.join(ibis_os::paths::PROFILE);
        std::fs::create_dir_all(&dir)?;
        let name = Self::namespace(&self.config, &Self::installation(&self.program));
        try_lock(ibis_os::atomic_file::open_private(&dir.join(format!("{name}.engine")))?)
    }

    pub fn lock(&self, kind: &str) -> io::Result<Option<FileLock>> {
        self.address.lock(kind)
    }

    /// Connect to an existing daemon's public method-table transport.
    pub fn connect(&self, program: &Path) -> io::Result<Connection> {
        self.address.prepare()?;
        self.open(&Mode::Rpc, &Build::of(Some(program)))
    }

    pub fn picker(&self) -> io::Result<crate::Link> {
        self.link(Mode::Picker, crate::picker_budget)
    }

    pub(crate) fn link(&self, mode: Mode, budget: fn(&str) -> Deadline) -> io::Result<crate::Link> {
        match self.connect_or_start(mode) {
            Ok(connection) => crate::Link::new(connection.framed, self.private || connection.private, budget),
            // Never bypass a stalled, full, untrusted or newer peer.
            Err(error) if !self.private && crate::absent(&error) => {
                Self::for_program(&self.program, Some(&self.config), true)?.link(mode, budget)
            }
            Err(error) => Err(error),
        }
    }

    pub fn client() -> io::Result<Connection> {
        match Self::current().and_then(|endpoint| endpoint.connect_or_start(Mode::Cli)) {
            // A terminal without a runtime directory can still join the
            // app's private listener. Never start another one for a command.
            Err(error) if crate::absent(&error) => Self::running(Mode::Cli),
            other => other,
        }
    }

    /// The engine that runs now. A command that ends at once never starts one.
    pub fn running(mode: Mode) -> io::Result<Connection> {
        let program = std::env::current_exe()?;
        let open = |private| {
            let endpoint = Self::for_program(&program, None, private)?;
            endpoint.prepare()?;
            endpoint.open(&mode, Build::here())
        };
        open(false).or_else(|error| if crate::absent(&error) { open(true) } else { Err(error) })
    }

    fn open(&self, mode: &Mode, build: &Build) -> io::Result<Connection> {
        let until = Instant::now() + HELLO_TIMEOUT;
        Self::handshake(self.address.connect()?, mode, build, until)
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
                Ok(Connection {
                    framed,
                    status,
                    private: false,
                })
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

    pub(crate) fn connect_or_start(&self, mode: Mode) -> io::Result<Connection> {
        self.address.prepare()?;
        let build = &Build::of(Some(&self.program));
        // Only an active delivery needs the longer startup window. A
        // nonresponsive listener still gets the ordinary startup grace.
        let mut delivering = self.address.lock("delivery")?.is_none();
        if delivering && matches!(mode, Mode::Cli) {
            // A starter (or a concurrent probe) can hold the delivery fence
            // briefly. Give it time to clear before falling back. During an
            // actual delivery Word still needs a local answer if there is no
            // live daemon, since the successor is waiting for Word to finish.
            let until = Instant::now() + HELLO_TIMEOUT;
            loop {
                let connection = self
                    .address
                    .connect()
                    .and_then(|stream| Self::handshake(stream, &mode, build, until));
                match connection {
                    Err(error) if unavailable(&error) && Instant::now() < until => {}
                    result => return result,
                }
                if self.address.lock("delivery")?.is_some() {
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
                START_TIMEOUT
                    - Deadline::HeldWrite.duration()
                    - Deadline::Ack.duration()
                    - Deadline::Delivery.duration()
            };
        let mut pause = Duration::from_millis(10);
        let mut launch: Option<native::Process> = None;
        let mut starter = None;
        let mut launches = 0;
        let result = (|| {
            loop {
                remaining(deadline)?;
                let until = deadline.min(Instant::now() + HELLO_TIMEOUT);
                match self.address.connect() {
                    Ok(stream) => match Self::handshake(stream, &mode, build, until) {
                        Ok(connection) => return Ok(connection),
                        Err(error) if unavailable(&error) => {}
                        Err(error) => return Err(error),
                    },
                    Err(error)
                        if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) =>
                    {
                        if starter.is_none() {
                            starter = self.address.lock("start")?;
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
                            if launch.is_none() && self.address.lock("engine")?.is_some() {
                                if self.lease()?.is_none() {
                                    // The warm address may have vanished. Join an existing
                                    // private listener, but never launch beside an owner.
                                    if !self.private {
                                        let alternate = Self::for_program(&self.program, Some(&self.config), true)?;
                                        if let Ok(stream) = alternate.address.connect() {
                                            return Self::handshake(stream, &mode, build, until).map(
                                                |mut connection| {
                                                    connection.private = true;
                                                    connection
                                                },
                                            );
                                        }
                                    }
                                    std::thread::sleep(ACCEPT_RETRY.min(remaining(deadline)?));
                                    continue;
                                }
                                if launches == 2 {
                                    return Err(io::ErrorKind::ConnectionRefused.into());
                                }
                                let mode = if self.private {
                                    "__private_engine"
                                } else if matches!(mode, Mode::Picker) {
                                    "__app_engine"
                                } else {
                                    "daemon"
                                };
                                launch = Some(native::Process::spawn(self, mode)?);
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
    )
}

/// A handshaken daemon connection with the same framing as `ibis serve`.
pub struct Connection {
    pub framed: Framed,
    status: Status,
    private: bool,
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

    pub fn exchange<T: DeserializeOwned>(&mut self, request: impl Serialize, budget: Deadline) -> io::Result<T> {
        let until = Instant::now() + budget.duration();
        send_frame_by(&mut self.framed.writer, &request, until)?;
        self.framed.response_by(until)
    }
}

pub struct Framed {
    pub reader: BufReader<Stream>,
    pub writer: Stream,
}

impl Framed {
    pub fn new(stream: Stream) -> io::Result<Self> {
        Ok(Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        })
    }

    /// A session can sit idle between turns (and MCP notifications). Picker
    /// request budgets start at the first frame byte.
    pub fn session(&mut self) -> io::Result<()> {
        self.reader.get_mut().set_read_timeout(None)?;
        self.writer.set_write_timeout(WRITE_TIMEOUT)
    }

    pub fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        send_frame(&mut self.writer, message)
    }

    fn receive<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        read_started(&mut self.reader)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn response_by<T: DeserializeOwned>(&mut self, until: Instant) -> io::Result<T> {
        read_frame_by(&mut self.reader, FrameSize::Response, until)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    pub fn request_by<T: DeserializeOwned>(&mut self, until: Instant) -> io::Result<Option<T>> {
        read_frame_by(&mut self.reader, FrameSize::Request, until)
    }
}

pub fn remaining(until: Instant) -> io::Result<Duration> {
    until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

pub enum FrameSize {
    Request,
    Response,
}

pub fn first_frame_byte(reader: &mut BufReader<Stream>) -> io::Result<bool> {
    if reader.buffer().is_empty() {
        reader.get_mut().set_read_timeout(None)?;
    }
    Ok(!reader.fill_buf()?.is_empty())
}

/// Idle sessions can wait indefinitely for the next frame. The first byte
/// starts the deadline for completing its header and body.
pub fn read_started<T: DeserializeOwned>(reader: &mut BufReader<Stream>) -> io::Result<Option<T>> {
    if !first_frame_byte(reader)? {
        return Ok(None);
    }
    read_frame_by(reader, FrameSize::Response, Instant::now() + Deadline::Read.duration())
}

pub fn read_frame_by<T: DeserializeOwned>(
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

pub fn send_frame(writer: &mut Stream, message: &impl Serialize) -> io::Result<()> {
    send_frame_by(writer, message, Instant::now() + WRITE_TIMEOUT)
}

pub fn send_frame_by(writer: &mut Stream, message: &impl Serialize, until: Instant) -> io::Result<()> {
    remaining(until)?;
    let message = serde_json::to_value(message).map_err(io::Error::other)?;
    send_value_by(writer, &message, until)
}

pub fn send_value_by(writer: &mut Stream, message: &Value, until: Instant) -> io::Result<()> {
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

pub fn decode<T: DeserializeOwned>(frame: Result<Option<Value>, protocol::FrameError>) -> io::Result<Option<T>> {
    frame
        .map_err(frame_error)?
        .map(|value| serde_json::from_value(value).map_err(io::Error::other))
        .transpose()
}

pub fn frame_error(error: protocol::FrameError) -> io::Error {
    let kind = match error {
        protocol::FrameError::UnexpectedEof => io::ErrorKind::UnexpectedEof,
        protocol::FrameError::Io => io::ErrorKind::ConnectionReset,
        _ => io::ErrorKind::InvalidData,
    };
    io::Error::new(kind, error)
}

/// The warm engine's identity and counters, starting it if none runs: for
/// people and tests that need to see which engine answers.
pub fn status() -> io::Result<Status> {
    Ok(Endpoint::current()?.connect_or_start(Mode::Rpc)?.status)
}

/// A concurrent fork can keep a descriptor alive after the client exits.
/// FileLock explicitly unlocks at the end of the turn, even on daemon loss.
fn try_lock(file: std::fs::File) -> io::Result<Option<FileLock>> {
    match FileLock::acquire(file, Duration::ZERO) {
        Ok(lock) => Ok(Some(lock)),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error),
    }
}

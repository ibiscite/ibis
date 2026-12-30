//! Engine sessions. ibis-link owns the connection, handshake and frame budgets.
use ibis_engine::Cancellation;
#[cfg(windows)]
pub(crate) use ibis_link::transport::create_user_file;
use ibis_link::transport::*;
pub use ibis_link::transport::{Connection, Endpoint, status};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

pub(crate) mod mcp;
mod picker;
pub(crate) mod words;

const IDLE: Duration = Duration::from_secs(60);
/// Tests leave daemons behind, and Linux allows 128 file watchers at once.
const TEST_IDLE: Duration = Duration::from_secs(10);
const ACCEPT_WAIT: Duration = Duration::from_secs(2);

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
    let mode = std::env::args_os().nth(1).unwrap_or_default();
    let app = mode == "__app_engine" || mode == "__private_engine";
    let endpoint = Endpoint::for_program(&std::env::current_exe()?, None, mode == "__private_engine")?;
    endpoint.prepare()?;
    std::env::set_current_dir(endpoint.runtime_dir())?;
    let _lifetime = endpoint.lock("engine")?.ok_or(io::ErrorKind::AlreadyExists)?;
    let _profile = endpoint.lease()?.ok_or(io::ErrorKind::AlreadyExists)?;
    // A client mid-delivery holds the fence; the successor waits for its
    // paste to end before it takes over the engine's files.
    let delivery_fence = {
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(fence) = endpoint.lock("delivery")? {
                break fence;
            }
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(ACCEPT_RETRY);
        }
    };
    let mut listener = endpoint.listen()?;
    drop(delivery_fence);
    ibis_engine::identity::use_saved_key(true).map_err(io::Error::other)?;
    #[cfg(unix)]
    ibis_sources::adapter::guard_daemon_children(std::env::current_exe()?);
    let host = Arc::new(crate::headless::Host::new().map_err(|_| io::Error::other("engine unavailable"))?);
    let clients = Arc::new(Connections::default());
    let idle = if ibis_os::paths::test_profile() {
        TEST_IDLE
    } else {
        IDLE
    };
    let mut serial = 0;
    let wait = if app { Duration::from_millis(200) } else { ACCEPT_WAIT };
    while !clients.draining.load(Ordering::Acquire) {
        let timeout = {
            let active = clients.active();
            if active.streams.is_empty() {
                // Without its folder, no one can reach this daemon again.
                if !endpoint.runtime_dir().exists() {
                    break;
                }
                let idle = if app && serial != 0 { wait } else { idle };
                wait.min(idle.saturating_sub(active.idle_since.elapsed()))
            } else {
                wait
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
        let endpoint = endpoint.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("ibis-connection".into())
            .spawn(move || {
                let established = established;
                let _ = serve(stream, &host, &established.0, &delivery, &endpoint);
            })
        {
            accept_failure("spawn connection handler", &error);
        }
    }
    clients.drain();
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
    endpoint: &Endpoint,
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
    // A command or an AI app's chat can go on without this process. The picker
    // and the writing apps cannot, so they always find a place.
    if matches!(mode, Mode::Cli) && connections.active().streams.len() > MAX_CONNECTIONS / 2 {
        send_frame_by(&mut framed.writer, &Welcome::Busy, until)?;
        // On Windows closing the server end can discard unread pipe bytes.
        let _ = framed.request_by::<Value>(until);
        return Ok(());
    }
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
        Mode::AppRpc => {
            // Watch the app choice in the owner process, just as serve
            // --app-libraries does. Never publish a failed partial read.
            let mut app = crate::app_libraries::Watch::new();
            let mut retry = true;
            let empty = host.rpc_engine().map_err(|_| io::Error::other("engine unavailable"))?;
            let refresh = || {
                if !app.refresh() && !retry {
                    return None;
                }
                let mut engine = match host.rpc_engine() {
                    Ok(engine) => engine,
                    Err(error) => {
                        retry = true;
                        return Some((empty.clone(), Some(error)));
                    }
                };
                let opened = match &app.choice {
                    Ok(app) => {
                        engine = engine.with_zotero_better_bibtex(app.better_bibtex);
                        engine.open_chosen(Some(&app.choice), app.profile.as_deref(), &Cancellation::default())
                    }
                    Err(error) => Err(error.engine_error()),
                };
                retry = opened.is_err();
                Some((engine, opened.err()))
            };
            crate::server::serve_refreshing(empty.clone(), framed.reader, framed.writer, refresh).map_err(frame_error)
        }
        Mode::Cli => {
            connections.cli_connections.fetch_add(1, Ordering::Relaxed);
            serve_cli(framed, host, connections)
        }
        Mode::Picker => picker::warm(framed, host, &connections.draining, delivery, endpoint),
        Mode::Words => words::serve(framed),
    }
}

/// Isolated test tools exchange picker turns on standard streams.
pub fn picker_stdio() -> io::Result<()> {
    ibis_engine::identity::use_saved_key(true).map_err(io::Error::other)?;
    let host = crate::headless::Host::new().map_err(|_| io::Error::other("engine unavailable"))?;
    picker::private(&host)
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
        mcp::serve(host, engine, framed, options, &connections.draining)?;
    }
    Ok(())
}

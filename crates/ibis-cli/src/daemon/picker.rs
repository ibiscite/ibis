//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends with the shell's acknowledgment, or with its
//! connection closing.
use super::{Endpoint, Framed, decode as decode_frame};
use crate::rpc;
use ibis_core::contract::ErrorCode;
use ibis_core::destination::PASTE_DEADLINE_MS;
use ibis_engine::picker::connection::{self, Connection, LibraryCompletion, Services, Turned};
use ibis_engine::{ShellMethod, protocol};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

// Allow for the native post and the acknowledgement after the last possible paste.
const ACK_GRACE: Duration = Duration::from_millis(500);

fn deadline() -> Instant {
    Instant::now() + Duration::from_millis(PASTE_DEADLINE_MS) + ACK_GRACE
}

enum Event {
    Frame(io::Result<Option<Value>>),
    Library(Box<LibraryCompletion>),
}

// Read whole frames independently. A slow or partial frame cannot keep a
// completion off the stream, or extend the acknowledgement deadline.
fn input(mut reader: impl BufRead, sender: mpsc::SyncSender<Event>) {
    loop {
        let frame = decode_frame(protocol::read_frame(&mut reader));
        let end = !matches!(frame, Ok(Some(_)));
        if sender.send(Event::Frame(frame)).is_err() || end {
            break;
        }
    }
}

fn send(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    protocol::write_frame(writer, message).map_err(super::frame_error)
}

pub(super) fn warm(
    framed: Framed,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
) -> io::Result<()> {
    let (sender, events) = mpsc::sync_channel(2);
    let control = framed.writer.try_clone()?;
    std::thread::scope(|scope| {
        let frames = sender.clone();
        scope.spawn(move || input(framed.reader, frames));
        let result = serve(framed.writer, sender, events, host, draining, access, PRIVATE_PROFILE);
        control.stop_reading();
        result
    })
}

pub(super) fn private(host: &crate::headless::Host, profile: &str, paste: bool) -> io::Result<()> {
    let (sender, events) = mpsc::sync_channel(2);
    let frames = sender.clone();
    std::thread::spawn(move || input(BufReader::new(io::stdin()), frames));
    serve(
        io::stdout(),
        sender,
        events,
        host,
        &AtomicBool::new(false),
        Access::Private { paste },
        profile,
    )
}

/// Who answers a picker connection, and whether its delivery may paste.
pub(crate) enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { paste: bool },
    /// The warm daemon. A delivery turn holds its connection's `turn` lock,
    /// so a drain waits for the shell's acknowledgement. Only a shell that
    /// holds the endpoint's `delivery` fence through the turn may be granted
    /// a paste; with no fence the connection copies only.
    Warm {
        turn: &'a Mutex<()>,
        paste: Option<&'a Endpoint>,
    },
}

/// The settings every native picker reads and writes: the app's, the
/// same file `--app-libraries` reads.
pub(super) const PRIVATE_PROFILE: &str = ibis_engine::settings::PROFILE;

/// Carry one shell's turns to the engine's picker connection until the shell
/// closes or the engine drains.
fn serve(
    mut writer: impl Write,
    sender: mpsc::SyncSender<Event>,
    events: mpsc::Receiver<Event>,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
    profile: &str,
) -> io::Result<()> {
    let engine = || host.cli_engine();
    let settings = |path| host.settings_for(path, |_| {});
    let services = Services {
        engine: &engine,
        settings: &settings,
        histories: &host.picker_histories,
        problems: &host.problems,
        checks: &host.picker_checks,
        library_changed: Arc::new(move |completion| {
            let _ = sender.send(Event::Library(Box::new(completion)));
        }),
    };
    let unfenced = match &access {
        Access::Warm {
            paste: Some(endpoint), ..
        } => Some(move || endpoint.0.lock("delivery").map(|lock| lock.is_some())),
        _ => None,
    };
    let access = match access {
        Access::Private { paste } => connection::Access::Private { paste },
        Access::Warm { turn, .. } => connection::Access::Warm {
            turn,
            draining,
            editors: &host.editors,
            unfenced: unfenced
                .as_ref()
                .map(|check| check as &(dyn Fn() -> io::Result<bool> + Sync)),
        },
    };
    let config = ibis_engine::identity::config_dir().ok_or(io::ErrorKind::NotFound)?;
    let settings = config.join(profile).join("settings.json");
    let mut picker = Connection::new(services, access, settings).map_err(|_| io::Error::other("engine unavailable"))?;
    let mut deferred = None;
    while !draining.load(Ordering::Acquire) {
        let event = deferred.take().or_else(|| events.recv().ok());
        let frame = match event {
            Some(Event::Library(completion)) => {
                if let Some(opened) = picker.complete_library(*completion) {
                    send(
                        &mut writer,
                        &crate::server::library_changed(serde_json::to_value(opened)?),
                    )?;
                }
                continue;
            }
            Some(Event::Frame(frame)) => match frame? {
                Some(frame) => frame,
                None => break,
            },
            None => break,
        };
        let request = match rpc::parse_message_for(&frame, ShellMethod::parse) {
            rpc::Message::Request(request) => request,
            // A frame the table cannot answer is refused in the shell's words too.
            rpc::Message::Reply(mut reply) => {
                let code =
                    serde_json::from_value(reply["error"]["data"]["code"].clone()).unwrap_or(ErrorCode::BadInput);
                reply["error"]["data"] = serde_json::to_value(picker.refusal(code.into()))?;
                send(&mut writer, &reply)?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        let turned = picker.answer(request.method, request.params, |grant| {
            send(&mut writer, &rpc::success(&id, serde_json::to_value(grant)?))?;
            // The client keeps the restart fence until its last native effect.
            let until = deadline();
            loop {
                match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(Event::Frame(frame)) => {
                        return serde_json::from_value(frame?.ok_or(io::ErrorKind::UnexpectedEof)?)
                            .map_err(io::Error::other);
                    }
                    // Never change the session while a delivery is held.
                    Ok(event @ Event::Library(_)) => deferred = Some(event),
                    Err(_) => return Err(io::ErrorKind::TimedOut.into()),
                }
            }
        })?;
        match turned {
            Turned::Reply(Ok(value)) => send(&mut writer, &rpc::success(&id, value))?,
            Turned::Reply(Err(error)) => send(&mut writer, &rpc::shell_failure(Some(&id), &error))?,
            Turned::Delivered => {}
            Turned::Draining => return Ok(()),
        }
    }
    Ok(())
}

/// One ordered output stream, even when a notification arrives while the
/// shell is idle. Neither input reader writes to stdout.
enum Incoming {
    Shell(io::Result<Option<Value>>),
    Engine(io::Result<Option<Value>>),
}

pub(super) struct Relay {
    incoming: mpsc::Receiver<Incoming>,
    queued: Option<io::Result<Option<Value>>>,
}

impl Relay {
    pub(super) fn new(mut reader: BufReader<super::Stream>) -> Self {
        let (sender, incoming) = mpsc::sync_channel(2);
        let shell = sender.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(io::stdin());
            loop {
                let frame = decode_frame(protocol::read_frame(&mut reader));
                let end = !matches!(frame, Ok(Some(_)));
                if shell.send(Incoming::Shell(frame)).is_err() || end {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            loop {
                let frame = decode_frame(protocol::read_response_frame(&mut reader));
                let end = !matches!(frame, Ok(Some(_)));
                if sender.send(Incoming::Engine(frame)).is_err() || end {
                    break;
                }
            }
        });
        Self { incoming, queued: None }
    }

    pub(super) fn send(&self, message: &Value) -> io::Result<()> {
        send(&mut io::stdout().lock(), message)
    }

    fn next(&self) -> io::Result<Incoming> {
        loop {
            match self.incoming.recv().map_err(|_| io::ErrorKind::BrokenPipe)? {
                Incoming::Engine(Ok(Some(frame)))
                    if frame.get("id").is_none() && frame["method"] == "ibis/libraryChanged" =>
                {
                    self.send(&frame)?;
                }
                event => return Ok(event),
            }
        }
    }

    pub(super) fn request(&mut self) -> io::Result<Option<Value>> {
        if let Some(frame) = self.queued.take() {
            return frame;
        }
        match self.next()? {
            Incoming::Shell(frame) => frame,
            Incoming::Engine(Ok(None)) => Ok(None),
            Incoming::Engine(_) => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub(super) fn reply(&mut self) -> io::Result<Value> {
        loop {
            match self.next()? {
                Incoming::Engine(frame) => return frame?.ok_or(io::ErrorKind::UnexpectedEof.into()),
                Incoming::Shell(frame) if self.queued.is_none() => self.queued = Some(frame),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }

    /// Bound the grant write as well as the acknowledgement. If the daemon
    /// disappears during a grant, exit while still holding the delivery fence.
    pub(super) fn grant(&mut self, reply: &Value) -> io::Result<bool> {
        let until = deadline();
        let (done, written) = mpsc::sync_channel(1);
        let reply = reply.clone();
        std::thread::spawn(move || {
            let _ = done.send(send(&mut io::stdout().lock(), &reply));
        });
        written
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .map_err(|_| io::ErrorKind::TimedOut)??;
        let frame = match self.queued.take() {
            Some(frame) => frame,
            None => match self
                .incoming
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(Incoming::Shell(frame)) => frame,
                Ok(Incoming::Engine(_)) => std::process::exit(1),
                Err(_) => return Err(io::ErrorKind::TimedOut.into()),
            },
        };
        serde_json::from_value(frame?.ok_or(io::ErrorKind::UnexpectedEof)?).map_err(io::Error::other)
    }
}

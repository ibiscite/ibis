//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. Each reply precedes its changes. A native task owns the delivery
//! fence until its receipt, expiry or disconnect.
use super::{Endpoint, FrameSize, Framed, decode as decode_frame, read_frame_by, remaining, send_value_by};
use crate::rpc;
use ibis_core::contract::{ErrorCode, events as changes};
use ibis_engine::picker::connection::{self, Connection, LibraryCompletion, Services, Turned};
use ibis_engine::{Deadline, ShellMethod, protocol};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

fn frame_limit(start: Instant) -> Instant {
    start + Deadline::Read.duration()
}

enum Event {
    Start(Instant),
    Shell(io::Result<Option<Value>>),
    Library(Box<LibraryCompletion>),
    Changes,
}

// Report the first byte independently so a stalled frame spends its budget
// while the event loop can still deliver library changes.
fn requests<R: BufRead>(
    mut reader: R,
    events: mpsc::SyncSender<Event>,
    mut first_byte: impl FnMut(&mut R) -> io::Result<bool>,
    mut read_frame: impl FnMut(&mut R, Instant) -> io::Result<Option<Value>>,
) {
    loop {
        let frame = match first_byte(&mut reader) {
            Ok(false) => Ok(None),
            Err(error) => Err(error),
            Ok(true) => {
                let start = Instant::now();
                if events.send(Event::Start(start)).is_err() {
                    break;
                }
                read_frame(&mut reader, start)
            }
        };
        let end = !matches!(frame, Ok(Some(_)));
        if events.send(Event::Shell(frame)).is_err() || end {
            break;
        }
    }
}

fn next(events: &mpsc::Receiver<Event>, limit: Option<Instant>) -> io::Result<Event> {
    match limit {
        Some(until) => receive(events, until),
        None => events.recv().map_err(|_| io::ErrorKind::BrokenPipe.into()),
    }
}

fn receive<T>(rx: &mpsc::Receiver<T>, until: Instant) -> io::Result<T> {
    let result = rx.recv_timeout(remaining(until)?);
    remaining(until)?;
    result.map_err(|e| match e {
        mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut.into(),
        mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe.into(),
    })
}

/// A writer worker keeps the turn deadline even when stdout is full.
struct WriteRequest {
    message: Value,
    until: Instant,
    done: mpsc::SyncSender<io::Result<()>>,
}

#[derive(Clone)]
pub(super) struct Pipes {
    writes: mpsc::SyncSender<WriteRequest>,
}

impl Pipes {
    fn start(
        reader: impl BufRead + Send + 'static,
        writer: impl Write + Send + 'static,
        events: mpsc::SyncSender<Event>,
    ) -> Self {
        std::thread::spawn(move || {
            requests(
                reader,
                events,
                |reader| Ok(!reader.fill_buf()?.is_empty()),
                |reader, _| decode_frame(protocol::read_frame(reader)),
            )
        });
        Self::writer(writer)
    }

    pub(super) fn writer(mut writer: impl Write + Send + 'static) -> Self {
        let (writes, messages) = mpsc::sync_channel::<WriteRequest>(super::MAX_CONNECTIONS);
        std::thread::spawn(move || {
            for WriteRequest { message, until, done } in messages {
                let result = remaining(until)
                    .and_then(|_| protocol::write_frame(&mut writer, &message).map_err(super::frame_error));
                let _ = done.send(result);
            }
        });
        Self { writes }
    }

    pub(super) fn send(&self, message: &Value, until: Instant) -> io::Result<()> {
        remaining(until)?;
        let message = message.clone();
        let (done, written) = mpsc::sync_channel(1);
        self.writes
            .try_send(WriteRequest { message, until, done })
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        receive(&written, until)?
    }
}

pub(super) fn warm(
    framed: Framed,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
) -> io::Result<()> {
    let (sender, events) = mpsc::sync_channel(2);
    let Framed { reader, mut writer } = framed;
    let control = writer.try_clone()?;
    std::thread::scope(|scope| {
        let frames = sender.clone();
        scope.spawn(move || {
            requests(reader, frames, super::first_frame_byte, |reader, start| {
                read_frame_by(reader, FrameSize::Request, frame_limit(start))
            })
        });
        let result = serve(
            |message, until| send_value_by(&mut writer, message, until),
            sender,
            events,
            host,
            draining,
            access,
            PRIVATE_PROFILE,
        );
        control.stop_reading();
        result
    })
}

pub(super) fn private(host: &crate::headless::Host, files: &[&std::path::Path]) -> io::Result<()> {
    let (sender, events) = mpsc::sync_channel(2);
    let pipes = Pipes::start(BufReader::new(io::stdin()), io::stdout(), sender.clone());
    serve(
        |message, until| pipes.send(message, until),
        sender,
        events,
        host,
        &AtomicBool::new(false),
        Access::Private { files },
        PRIVATE_PROFILE,
    )
}

/// Who answers a picker connection, and whether its delivery may paste.
pub(crate) enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { files: &'a [&'a std::path::Path] },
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
    mut send: impl FnMut(&Value, Instant) -> io::Result<()>,
    sender: mpsc::SyncSender<Event>,
    events: mpsc::Receiver<Event>,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
    profile: &str,
) -> io::Result<()> {
    let files = match &access {
        Access::Private { files } => *files,
        Access::Warm { .. } => &[],
    };
    let engine = || {
        let engine = host.cli_engine()?;
        for path in files {
            engine.open_file_id(path, &ibis_engine::Cancellation::default())?;
        }
        Ok(engine)
    };
    let settings = |path| host.settings_for(path);
    let wake = sender.clone();
    let services = Services {
        engine: &engine,
        settings: &settings,
        histories: &host.picker_histories,
        problems: &host.problems,
        checks: &host.picker_checks,
        wake_changes: Arc::new(move || {
            // A full channel already wakes the loop. Every turn drains changes.
            let _ = wake.try_send(Event::Changes);
        }),
        library_changed: Arc::new(move |completion| {
            let _ = sender.send(Event::Library(Box::new(completion)));
        }),
    };
    let endpoint = if matches!(access, Access::Private { .. }) {
        let endpoint = Endpoint::current()?;
        endpoint.prepare()?;
        Some(endpoint)
    } else {
        None
    };
    let lock_at = match &access {
        Access::Warm { paste, .. } => *paste,
        Access::Private { .. } => endpoint.as_ref(),
    };
    let lock = lock_at.map(|at| move || at.lock("delivery"));
    let access = match access {
        Access::Private { .. } => connection::Access::Private { paste: true },
        Access::Warm { turn, .. } => connection::Access::Warm {
            turn,
            draining,
            editors: &host.editors,
            paste: lock_at.is_some(),
        },
    };
    let config = ibis_engine::identity::config_dir().ok_or(io::ErrorKind::NotFound)?;
    let settings = config.join(profile).join("settings.json");
    let mut picker = Connection::new(services, access, settings).map_err(|_| io::Error::other("engine unavailable"))?;
    if let Some(lock) = &lock {
        picker.delivery_fence = Some(lock);
    }
    let mut deferred = Vec::new();
    let mut start = None;
    while !draining.load(Ordering::Acquire) {
        for completion in deferred.drain(..) {
            // Even while Word still writes: another library can be opened then.
            if let Some(opening) = picker.complete_library(completion) {
                let opened = changes::Event::Opened {
                    opening: Arc::new(opening),
                };
                send(
                    &crate::server::changed(&opened),
                    Instant::now() + Deadline::Read.duration(),
                )?;
            }
        }
        let free = start.is_none();
        if free {
            for change in picker.drain_changes() {
                send(
                    &crate::server::changed(&change),
                    Instant::now() + Deadline::Read.duration(),
                )?;
            }
        }
        let event = if free && let Some(due) = picker.suggestion_deadline() {
            match events.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    continue;
                }
                event => event.map_err(|_| io::ErrorKind::BrokenPipe)?,
            }
        } else {
            next(&events, start.map(frame_limit))?
        };
        let frame = match event {
            Event::Changes => continue,
            Event::Start(begin) => {
                start = Some(begin);
                continue;
            }
            Event::Shell(frame) => {
                let Some(frame) = frame? else { break };
                frame
            }
            Event::Library(completion) => {
                deferred.push(*completion);
                continue;
            }
        };
        let start = start.take().ok_or(io::ErrorKind::InvalidData)?;
        remaining(frame_limit(start))?;
        let request = match rpc::parse_message(&frame, ShellMethod::parse) {
            rpc::Message::Request(request) => request,
            // A frame the table cannot answer is refused in the shell's words too.
            rpc::Message::Reply(mut reply) => {
                let code =
                    serde_json::from_value(reply["error"]["data"]["code"].clone()).unwrap_or(ErrorCode::BadInput);
                reply["error"]["data"] = serde_json::to_value(picker.refusal(code.into()))?;
                send(&reply, start + Deadline::Read.duration())?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        let until = start + request.method.deadline().duration();
        remaining(until)?;
        match picker.answer(request.method, request.params, until)? {
            Turned::Reply(Ok(value)) => {
                send(&rpc::success(&id, value), until)?;
            }
            Turned::Reply(Err(error)) => send(&rpc::shell_failure(Some(&id), &error), until)?,

            Turned::Draining => return Ok(()),
        }
    }
    Ok(())
}

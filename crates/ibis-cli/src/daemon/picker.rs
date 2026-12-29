//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends at the acknowledgement. A Held Word write
//! keeps its restart fence until its receipt, expiry or disconnect.
use super::{
    Endpoint, FrameSize, Framed, Stream, decode as decode_frame, read_frame_by, read_started, remaining, send_value_by,
};
use crate::rpc;
use ibis_core::contract::{ErrorCode, events as changes, picker::DeliveryAck};
use ibis_engine::picker::connection::{self, Connection, LibraryCompletion, Services, Turned};
use ibis_engine::{Deadline, ShellMethod, Turn, protocol};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// How long a shell sends nothing before its pending citation is formatted. A
/// key waiting in the shell arrives sooner, so fast typing never waits on one.
const PREVIEW_QUIET: Duration = Duration::from_millis(15);

fn frame_limit(start: Instant, limit: Option<Instant>) -> Instant {
    let until = start + Deadline::Read.duration();
    limit.map_or(until, |end| end.min(until))
}

enum Event {
    Start(Instant),
    Shell(io::Result<Option<Value>>),
    Library(Box<LibraryCompletion>),
    Changes,
    Engine(io::Result<Option<Value>>),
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

fn started_by(start: Option<Instant>, limit: Option<Instant>) -> Option<Instant> {
    start.map(|begin| frame_limit(begin, limit)).or(limit)
}

fn decode_ack(frame: Option<Value>) -> io::Result<DeliveryAck> {
    let frame = frame.ok_or(io::ErrorKind::UnexpectedEof)?;
    serde_json::from_value(frame).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// A writer worker keeps the turn deadline even when stdout is full.
struct WriteRequest {
    message: Value,
    until: Instant,
    done: mpsc::SyncSender<io::Result<()>>,
}

#[derive(Clone)]
struct Pipes {
    writes: mpsc::SyncSender<WriteRequest>,
    channel: Option<u64>,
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

    fn writer(mut writer: impl Write + Send + 'static) -> Self {
        let (writes, messages) = mpsc::sync_channel::<WriteRequest>(super::MAX_CONNECTIONS);
        std::thread::spawn(move || {
            for WriteRequest { message, until, done } in messages {
                let result = remaining(until)
                    .and_then(|_| protocol::write_frame(&mut writer, &message).map_err(super::frame_error));
                let _ = done.send(result);
            }
        });
        Self { writes, channel: None }
    }

    fn incoming(&self, events: &mpsc::Receiver<Event>, lost: bool, limit: Option<Instant>) -> io::Result<Event> {
        loop {
            match next(events, limit)? {
                Event::Engine(_) if lost => {}
                Event::Engine(Ok(Some(frame))) if frame.get("id").is_none() && frame["method"] == "ibis/changed" => {
                    self.send(&frame, frame_limit(Instant::now(), limit))?;
                }
                event => return Ok(event),
            }
        }
    }

    fn send(&self, message: &Value, until: Instant) -> io::Result<()> {
        remaining(until)?;
        let message = match self.channel {
            Some(channel) => serde_json::json!({"channel":channel, "frame":message}),
            None => message.clone(),
        };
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
                read_frame_by(reader, FrameSize::Request, frame_limit(start, None))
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

pub(super) fn private(host: &crate::headless::Host, profile: &str, paste: bool) -> io::Result<()> {
    let (sender, events) = mpsc::sync_channel(2);
    let pipes = Pipes::start(BufReader::new(io::stdin()), io::stdout(), sender.clone());
    serve(
        |message, until| pipes.send(message, until),
        sender,
        events,
        host,
        &AtomicBool::new(false),
        Access::Private { paste },
        profile,
    )
}

/// An RPC turn can finish while the native write is still outstanding.
/// Both the warm relay and a private picker own the same endpoint fence.
#[derive(Default)]
pub(super) struct Lease {
    pending: Option<(Value, Instant, bool, Option<super::FileLock>)>,
}

impl Lease {
    pub(super) fn limit(&self) -> Option<Instant> {
        self.pending.as_ref().map(|(_, until, ..)| *until)
    }

    pub(super) fn deadline(&self, start: Instant, class: Deadline) -> Instant {
        let until = start + class.duration();
        self.limit().map_or(until, |limit| limit.min(until))
    }

    pub(super) fn hold(&mut self, id: Value, field: bool, lock: Option<super::FileLock>) {
        let until = Instant::now() + ShellMethod::DeliveryReceipt.deadline().duration();
        self.pending = Some((id, until, field, lock));
    }

    pub(super) fn matches(&self, method: ShellMethod, params: &Value) -> bool {
        method == ShellMethod::DeliveryReceipt
            && self.pending.as_ref().is_some_and(|(id, _, field, _)| {
                *id == params["delivery"]
                    && serde_json::from_value::<ibis_core::contract::picker::PickerDeliveryReceiptRequest>(
                        params.clone(),
                    )
                    .is_ok_and(|request| connection::held_effect(*field, request.effect))
            })
    }

    pub(super) fn finish(&mut self) {
        self.pending = None;
    }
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
    mut send: impl FnMut(&Value, Instant) -> io::Result<()>,
    sender: mpsc::SyncSender<Event>,
    events: mpsc::Receiver<Event>,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
    profile: &str,
) -> io::Result<()> {
    let engine = || host.cli_engine();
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
        endpoint.0.prepare()?;
        Some(endpoint)
    } else {
        None
    };
    let mut lease = Lease::default();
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
                    lease.deadline(Instant::now(), Deadline::Read),
                )?;
            }
        }
        // Never put notifications between a grant and its acknowledgement
        // or spend a held write's receipt budget on them.
        let free = lease.limit().is_none() && start.is_none();
        if free {
            for change in picker.drain_changes() {
                send(
                    &crate::server::changed(&change),
                    lease.deadline(Instant::now(), Deadline::Read),
                )?;
            }
        }
        let preview = picker.owes_preview().then(|| Instant::now() + PREVIEW_QUIET);
        let event = if free && let Some(due) = preview.into_iter().chain(picker.suggestion_deadline()).min() {
            match events.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if preview == Some(due) {
                        picker.send_preview();
                    }
                    continue;
                }
                event => event.map_err(|_| io::ErrorKind::BrokenPipe)?,
            }
        } else {
            next(&events, started_by(start, lease.limit()))?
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
            Event::Engine(_) => unreachable!(),
        };
        let start = start.take().ok_or(io::ErrorKind::InvalidData)?;
        remaining(frame_limit(start, lease.limit()))?;
        let request = match rpc::parse_message(&frame, ShellMethod::parse) {
            rpc::Message::Request(request) => request,
            // A frame the table cannot answer is refused in the shell's words too.
            rpc::Message::Reply(mut reply) => {
                let code =
                    serde_json::from_value(reply["error"]["data"]["code"].clone()).unwrap_or(ErrorCode::BadInput);
                reply["error"]["data"] = serde_json::to_value(picker.refusal(code.into()))?;
                send(&reply, lease.deadline(start, Deadline::Read))?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        let mut until = lease.deadline(start, request.method.deadline());
        remaining(until)?;
        let mut fence = None;
        if request.method.turn() == Turn::Held
            && let Some(endpoint) = &endpoint
        {
            fence = endpoint.0.lock("delivery")?;
            if fence.is_none() {
                send(
                    &rpc::shell_failure(Some(&id), &picker.refusal(ErrorCode::Cancelled.into())),
                    until,
                )?;
                continue;
            }
        }
        let receipt = lease.matches(request.method, request.params);
        let turned = picker.answer(request.method, request.params, until, |grant| {
            send(&rpc::success(&id, serde_json::to_value(grant)?), until)?;
            let ack_until = Instant::now() + Deadline::Ack.duration();
            if !grant.authorize_send {
                until = ack_until;
            }
            let ack = loop {
                match next(&events, Some(ack_until.min(until)))? {
                    Event::Changes | Event::Start(_) => continue,
                    Event::Shell(frame) => break decode_ack(frame?)?,
                    // Applying a completion would change the session during the grant.
                    Event::Library(completion) => deferred.push(*completion),
                    Event::Engine(_) => unreachable!(),
                }
            };
            if ack == DeliveryAck::Held && !grant.authorize_send {
                lease.hold(request.params["delivery"].clone(), grant.word.is_some(), fence.take());
            }
            Ok(ack)
        })?;
        match turned {
            Turned::Reply(Ok(value)) => {
                send(&rpc::success(&id, value), until)?;
                if receipt {
                    lease.finish();
                }
            }
            Turned::Reply(Err(error)) => send(&rpc::shell_failure(Some(&id), &error), until)?,
            Turned::Delivered => {}
            Turned::Draining => return Ok(()),
        }
    }
    Ok(())
}

/// Only the app's own stdio carries channel numbers. Each channel owns
/// its authenticated picker connection, including the untagged delivery
/// acknowledgement. A blocked editor wait cannot hold another window's turn.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    channel: std::num::NonZeroU64,
    frame: Option<Value>,
}

pub(super) fn app() -> io::Result<()> {
    let mut reader = BufReader::new(io::stdin());
    let output = Pipes::writer(io::stdout());
    let mut channels = std::collections::BTreeMap::<u64, mpsc::SyncSender<Event>>::new();
    let mut workers = Vec::<std::thread::JoinHandle<()>>::new();
    let private = Arc::new(std::sync::OnceLock::new());
    while let Some(packet) = decode_frame::<Packet>(protocol::read_frame(&mut reader))? {
        let id = packet.channel.get();
        let Some(frame) = packet.frame else {
            if let Some(input) = channels.remove(&id)
                && let Err(mpsc::TrySendError::Full(_)) = input.try_send(Event::Shell(Ok(None)))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            continue;
        };
        let started = Instant::now();
        // A remote close stays retired until the shell acknowledges it. This
        // also bounds the table if the peer never sends those acknowledgements.
        if channels.len() >= super::MAX_CONNECTIONS && !channels.contains_key(&id) {
            output.send(&serde_json::json!({"channel":id}), started + super::WRITE_TIMEOUT)?;
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(slot) = channels.entry(id) {
            workers.retain(|worker| !worker.is_finished());
            if workers.len() >= super::MAX_CONNECTIONS {
                output.send(&serde_json::json!({"channel":id}), started + super::WRITE_TIMEOUT)?;
                continue;
            }
            let (sender, events) = mpsc::sync_channel(8);
            slot.insert(sender.clone());
            let writer = output.clone();
            let private = private.clone();
            workers.push(std::thread::Builder::new().spawn(move || {
                let shell = Pipes {
                    channel: Some(id),
                    ..writer.clone()
                };
                let started = crate::mcp::operation_start();
                if app_session(shell, sender, events, &private).is_err() {
                    crate::mcp::operation_status(started, "picker-session", "disconnected");
                }
                let _ = writer.send(
                    &serde_json::json!({"channel":id}),
                    Instant::now() + super::WRITE_TIMEOUT,
                );
            })?);
        }
        let input = &channels[&id];
        // One turn at a time per channel, with room for a simultaneous engine
        // notification. Never wait behind a stalled session on the app reader.
        if let Err(mpsc::TrySendError::Full(_)) = input
            .try_send(Event::Start(started))
            .and_then(|()| input.try_send(Event::Shell(Ok(Some(frame)))))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

fn app_session(
    shell: Pipes,
    sender: mpsc::SyncSender<Event>,
    events: mpsc::Receiver<Event>,
    private: &std::sync::OnceLock<Option<crate::headless::Host>>,
) -> io::Result<()> {
    if let Ok((connection, endpoint)) = super::picker_connection() {
        return super::relay_picker(Relay::attach(connection.framed, shell, sender, events), endpoint);
    }
    let host = private
        .get_or_init(|| {
            ibis_engine::identity::use_saved_key(true).ok()?;
            crate::headless::Host::new().ok()
        })
        .as_ref()
        .ok_or_else(|| io::Error::other("engine unavailable"))?;
    serve(
        |message, until| shell.send(message, until),
        sender,
        events,
        host,
        &AtomicBool::new(false),
        Access::Private { paste: true },
        PRIVATE_PROFILE,
    )
}

/// The relay has one ordered shell writer, including for idle notifications.
pub(super) struct Relay {
    events: mpsc::Receiver<Event>,
    queued: VecDeque<Event>,
    shell: Pipes,
    engine: Stream,
    pub(super) lost: bool,
}

impl Relay {
    pub(super) fn new(
        framed: Framed,
        shell_reader: impl BufRead + Send + 'static,
        shell_writer: impl Write + Send + 'static,
    ) -> Self {
        let (sender, events) = mpsc::sync_channel(2);
        let shell = Pipes::start(shell_reader, shell_writer, sender.clone());
        Self::attach(framed, shell, sender, events)
    }

    fn attach(framed: Framed, shell: Pipes, sender: mpsc::SyncSender<Event>, events: mpsc::Receiver<Event>) -> Self {
        let Framed { mut reader, writer } = framed;
        std::thread::spawn(move || {
            loop {
                let frame = read_started(&mut reader);
                let end = !matches!(frame, Ok(Some(_)));
                if sender.send(Event::Engine(frame)).is_err() || end {
                    break;
                }
            }
        });
        Self {
            events,
            queued: VecDeque::new(),
            shell,
            engine: writer,
            lost: false,
        }
    }

    pub(super) fn send(&self, message: &Value, until: Instant) -> io::Result<()> {
        self.shell.send(message, until)
    }

    pub(super) fn forward(&mut self, message: &Value, until: Instant) -> io::Result<()> {
        if self.lost {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        send_value_by(&mut self.engine, message, until)
    }

    pub(super) fn request(&mut self, limit: Option<Instant>) -> io::Result<Option<(Instant, Value)>> {
        let mut start = None;
        loop {
            let event = match self.queued.pop_front() {
                Some(event) => event,
                None => self.shell.incoming(&self.events, self.lost, started_by(start, limit))?,
            };
            match event {
                Event::Start(begin) => start = Some(begin),
                Event::Shell(frame) => {
                    let Some(frame) = frame? else { return Ok(None) };
                    let start = start.ok_or(io::ErrorKind::InvalidData)?;
                    remaining(frame_limit(start, limit))?;
                    return Ok(Some((start, frame)));
                }
                Event::Engine(Ok(Some(_))) => return Err(io::ErrorKind::InvalidData.into()),
                Event::Engine(_) if limit.is_some() => self.lost = true,
                Event::Engine(frame) => return frame.map(|_| None),
                Event::Changes | Event::Library(_) => unreachable!(),
            }
        }
    }

    pub(super) fn reply(&mut self, until: Instant) -> io::Result<Value> {
        loop {
            match self.shell.incoming(&self.events, self.lost, Some(until))? {
                Event::Engine(frame) => return frame?.ok_or(io::ErrorKind::UnexpectedEof.into()),
                Event::Shell(Ok(None)) if self.shell.channel.is_some() => return Err(io::ErrorKind::BrokenPipe.into()),
                event if self.queued.len() < 2 => self.queued.push_back(event),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }

    pub(super) fn acknowledgement(&mut self, until: Instant) -> io::Result<DeliveryAck> {
        decode_ack(self.request(Some(until))?.map(|(_, frame)| frame))
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.engine.stop_reading();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_disconnected_relay_keeps_the_original_limit_until_a_complete_receipt() {
        let mut lease = Lease::default();
        let id = json!("a".repeat(32));
        lease.hold(id.clone(), true, None);
        let until = lease.limit().unwrap();
        let receipt = json!({"delivery":id,
                             "effect":{"outcome":"word-inserted"}});
        for invalid in [
            json!({"delivery":id}),
            json!({"delivery":id,"effect":{"outcome":"paste-sent"}}),
        ] {
            assert!(!lease.matches(ShellMethod::DeliveryReceipt, &invalid));
            assert_eq!(lease.deadline(until, Deadline::Read), until);
        }
        assert!(lease.matches(ShellMethod::DeliveryReceipt, &receipt));
    }

    #[test]
    fn relay_preserves_changes_during_a_request_and_while_idle() {
        let (sender, events) = mpsc::sync_channel(4);
        let (reader, _input) = io::pipe().unwrap();
        let (output, writer) = io::pipe().unwrap();
        let pipes = Pipes::start(BufReader::new(reader), writer, sender.clone());
        let mut shell = BufReader::new(output);
        let notice = |n| json!({"jsonrpc":"2.0","method":"ibis/changed","params":{"sequence":n}});
        let reply = json!({"jsonrpc":"2.0","id":7,"result":true});
        for frame in [Some(notice(1)), Some(reply.clone()), Some(notice(2)), None] {
            sender.send(Event::Engine(Ok(frame))).unwrap();
        }
        let until = Instant::now() + Deadline::Read.duration();
        let Event::Engine(Ok(Some(response))) = pipes.incoming(&events, false, Some(until)).unwrap() else {
            panic!("missing reply");
        };
        pipes.send(&response, until).unwrap();
        assert!(matches!(
            pipes.incoming(&events, false, None).unwrap(),
            Event::Engine(Ok(None))
        ));
        drop(pipes);
        for expected in [notice(1), reply, notice(2)] {
            assert_eq!(protocol::read_response_frame(&mut shell).unwrap(), Some(expected));
        }
    }
}

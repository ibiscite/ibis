//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends with the shell's acknowledgment, or with its
//! connection closing.
use super::{Endpoint, Framed, Stream, WRITE_TIMEOUT, decode as decode_frame};
use crate::rpc;
use ibis_core::contract::{ErrorCode, picker::DeliveryAck};
use ibis_engine::picker::connection::{self, Connection, Services, Turned};
use ibis_engine::{Deadline, ShellMethod, Turn, protocol};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

fn remaining(until: Instant) -> io::Result<Duration> {
    until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

/// Idle connections cost no turn. Start timing at the first byte, before
/// the method is known, then charge that time to the method's budget too.
pub(super) trait Wire {
    fn request(&mut self, limit: Option<Instant>) -> io::Result<Option<(Instant, Value)>>;
    fn send(&mut self, message: &Value, until: Instant) -> io::Result<()>;

    fn acknowledgement(&mut self, until: Instant) -> io::Result<DeliveryAck> {
        let (_, frame) = self.request(Some(until))?.ok_or(io::ErrorKind::UnexpectedEof)?;
        serde_json::from_value(frame).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

struct Reader<'a> {
    reader: &'a mut BufReader<Stream>,
    until: Instant,
}
impl Read for Reader<'_> {
    fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(destination)?;
        self.consume(n);
        Ok(n)
    }
}
impl BufRead for Reader<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let left = remaining(self.until)?;
        if self.reader.buffer().is_empty() {
            self.reader.get_mut().set_timeouts(Some(left), WRITE_TIMEOUT)?;
        }
        self.reader.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.reader.consume(n);
    }
}

struct Writer<'a> {
    writer: &'a mut Stream,
    until: Instant,
}
impl Write for Writer<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let left = remaining(self.until)?;
        self.writer.set_timeouts(Some(left), left)?;
        self.writer.write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        remaining(self.until)?;
        self.writer.flush()
    }
}

impl Framed {
    pub(super) fn response_by(&mut self, until: Instant) -> io::Result<Value> {
        let mut reader = Reader {
            reader: &mut self.reader,
            until,
        };
        let reply = decode_frame(protocol::read_response_frame(&mut reader));
        remaining(until)?;
        reply?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }
}

fn frame_limit(start: Instant, limit: Option<Instant>) -> Instant {
    let until = start + Deadline::Read.duration();
    limit.map_or(until, |end| end.min(until))
}

impl Wire for Framed {
    fn request(&mut self, limit: Option<Instant>) -> io::Result<Option<(Instant, Value)>> {
        self.reader
            .get_mut()
            .set_timeouts(limit.map(remaining).transpose()?, WRITE_TIMEOUT)?;
        if self.reader.fill_buf()?.is_empty() {
            return Ok(None);
        }
        let start = Instant::now();
        let until = frame_limit(start, limit);
        let mut reader = Reader {
            reader: &mut self.reader,
            until,
        };
        let frame = decode_frame(protocol::read_frame(&mut reader));
        remaining(until)?;
        Ok(frame?.map(|body| (start, body)))
    }

    fn send(&mut self, message: &Value, until: Instant) -> io::Result<()> {
        let mut writer = Writer {
            writer: &mut self.writer,
            until,
        };
        let sent = protocol::write_frame(&mut writer, message).map_err(super::frame_error);
        remaining(until)?;
        sent
    }
}

/// Standard streams can block in either direction. Only these two workers
/// touch them, and the relay never waits past the same absolute deadline.
pub(super) struct Pipes {
    starts: mpsc::Receiver<io::Result<Instant>>,
    frames: mpsc::Receiver<io::Result<Option<Value>>>,
    writes: mpsc::Sender<Value>,
    written: mpsc::Receiver<io::Result<()>>,
}

fn receive<T>(rx: &mpsc::Receiver<io::Result<T>>, until: Instant) -> io::Result<T> {
    let result = rx.recv_timeout(remaining(until)?);
    remaining(until)?;
    result.map_err(|e| match e {
        mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
        mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
    })?
}

impl Pipes {
    pub(super) fn standard() -> Self {
        let (begin, starts) = mpsc::sync_channel(1);
        let (sender, frames) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut input = BufReader::new(io::stdin());
            loop {
                match input.fill_buf() {
                    Ok([]) => break,
                    Err(error) => {
                        let _ = begin.send(Err(error));
                        break;
                    }
                    Ok(_) => {}
                }
                if begin.send(Ok(Instant::now())).is_err() {
                    break;
                }
                let frame = decode_frame(protocol::read_frame(&mut input));
                let end = !matches!(frame, Ok(Some(_)));
                if sender.send(frame).is_err() || end {
                    break;
                }
            }
        });
        let (writes, messages) = mpsc::channel();
        let (done, written) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            for message in messages {
                let result = protocol::write_frame(&mut io::stdout().lock(), &message).map_err(super::frame_error);
                if done.send(result).is_err() {
                    break;
                }
            }
        });
        Self {
            starts,
            frames,
            writes,
            written,
        }
    }
}

impl Wire for Pipes {
    fn request(&mut self, limit: Option<Instant>) -> io::Result<Option<(Instant, Value)>> {
        let start = match limit {
            Some(until) => match receive(&self.starts, until) {
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(None),
                result => result?,
            },
            None => match self.starts.recv() {
                Ok(start) => start?,
                Err(_) => return Ok(None),
            },
        };
        Ok(receive(&self.frames, frame_limit(start, limit))?.map(|frame| (start, frame)))
    }

    fn send(&mut self, message: &Value, until: Instant) -> io::Result<()> {
        remaining(until)?;
        self.writes
            .send(message.clone())
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        receive(&self.written, until)
    }
}

/// An RPC turn can finish while the native write is still outstanding.
/// Both the warm relay and a private picker own the same endpoint fence.
#[derive(Default)]
pub(super) struct Lease {
    pending: Option<(Value, Instant, Option<std::fs::File>)>,
}

impl Lease {
    pub(super) fn limit(&self) -> Option<Instant> {
        self.pending.as_ref().map(|(_, until, _)| *until)
    }

    pub(super) fn deadline(&self, start: Instant, class: Deadline) -> Instant {
        let until = start + class.duration();
        self.limit().map_or(until, |limit| limit.min(until))
    }

    pub(super) fn hold(&mut self, id: Value, lock: Option<std::fs::File>) {
        let until = Instant::now() + ShellMethod::DeliveryReceipt.deadline().duration();
        self.pending = Some((id, until, lock));
    }

    pub(super) fn matches(&self, method: ShellMethod, params: &Value) -> bool {
        method == ShellMethod::DeliveryReceipt
            && self
                .pending
                .as_ref()
                .is_some_and(|(id, _, _)| *id == params["delivery"])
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
pub(super) fn serve(
    wire: &mut impl Wire,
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
    while !draining.load(Ordering::Acquire) {
        let Some((start, frame)) = wire.request(lease.limit())? else {
            break;
        };
        let request = match rpc::parse_message_for(&frame, ShellMethod::parse) {
            rpc::Message::Request(request) => request,
            // A frame the table cannot answer is refused in the shell's words too.
            rpc::Message::Reply(mut reply) => {
                let code =
                    serde_json::from_value(reply["error"]["data"]["code"].clone()).unwrap_or(ErrorCode::BadInput);
                reply["error"]["data"] = serde_json::to_value(picker.refusal(code.into()))?;
                wire.send(&reply, lease.deadline(start, Deadline::Read))?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        let until = lease.deadline(start, request.method.deadline());
        remaining(until)?;
        let mut fence = None;
        if request.method.turn() == Turn::Held
            && let Some(endpoint) = &endpoint
        {
            fence = endpoint.0.lock("delivery")?;
            if fence.is_none() {
                wire.send(
                    &rpc::shell_failure(Some(&id), &picker.refusal(ErrorCode::Cancelled.into())),
                    until,
                )?;
                continue;
            }
        }
        let receipt = lease.matches(request.method, request.params);
        let turned = picker.answer(request.method, request.params, |grant| {
            wire.send(&rpc::success(&id, serde_json::to_value(grant)?), until)?;
            let ack = wire.acknowledgement(until)?;
            if ack == DeliveryAck::Held {
                lease.hold(request.params["delivery"].clone(), fence.take());
            }
            Ok(ack)
        })?;
        match turned {
            Turned::Reply(Ok(value)) => {
                wire.send(&rpc::success(&id, value), until)?;
                if receipt {
                    lease.finish();
                }
            }
            Turned::Reply(Err(error)) => wire.send(&rpc::shell_failure(Some(&id), &error), until)?,
            Turned::Delivered => {}
            Turned::Draining => return Ok(()),
        }
    }
    Ok(())
}

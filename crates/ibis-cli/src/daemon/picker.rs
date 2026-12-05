//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends with the shell's acknowledgment, or with its
//! connection closing.
use super::{Endpoint, Framed, Stream, WRITE_TIMEOUT, decode as decode_frame};
use crate::rpc;
use ibis_core::contract::ErrorCode;
use ibis_core::destination::PASTE_DEADLINE_MS;
use ibis_engine::picker::connection::{self, Connection, Services, Turned};
use ibis_engine::{ShellMethod, protocol};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

// Allow for the native post and the acknowledgement after the last possible paste.
const ACK_GRACE: Duration = Duration::from_millis(500);

/// How picker turns travel: frames in and out, and the shell's word, within
/// the paste deadline, that its native write ended.
pub(crate) trait Wire {
    fn request(&mut self) -> io::Result<Option<Value>>;
    fn send(&mut self, message: &Value) -> io::Result<()>;
    fn acknowledgement(&mut self) -> io::Result<bool>;
}

pub(super) fn deadline() -> Instant {
    Instant::now() + Duration::from_millis(PASTE_DEADLINE_MS) + ACK_GRACE
}

impl Wire for Framed {
    fn request(&mut self) -> io::Result<Option<Value>> {
        Framed::request(self)
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        Framed::send(self, message)
    }

    fn acknowledgement(&mut self) -> io::Result<bool> {
        let framed = self;
        // A stalled or partial frame closes the turn. A deadline bounds the
        // entire frame even if the peer makes intermittent progress.
        struct Until<'a> {
            reader: &'a mut BufReader<Stream>,
            deadline: Instant,
        }
        impl Read for Until<'_> {
            fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> {
                let n = self.fill_buf()?.read(destination)?;
                self.consume(n);
                Ok(n)
            }
        }
        impl BufRead for Until<'_> {
            fn fill_buf(&mut self) -> io::Result<&[u8]> {
                let left = self.deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                self.reader.get_mut().set_timeouts(Some(left), WRITE_TIMEOUT)?;
                self.reader.fill_buf()
            }
            fn consume(&mut self, n: usize) {
                self.reader.consume(n);
            }
        }
        let mut reader = Until {
            reader: &mut framed.reader,
            deadline: deadline(),
        };
        let copied = decode_frame(protocol::read_frame(&mut reader))?.ok_or(io::ErrorKind::UnexpectedEof)?;
        framed.session()?;
        Ok(copied)
    }
}

/// A private engine's standard streams. One thread reads frames so that the
/// acknowledgement can wait with a deadline, as the socket does.
pub(crate) struct Pipes {
    frames: mpsc::Receiver<io::Result<Option<Value>>>,
    out: io::Stdout,
}

impl Pipes {
    pub(crate) fn standard() -> Self {
        let (sender, frames) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut input = BufReader::new(io::stdin());
            loop {
                let frame = decode_frame(protocol::read_frame(&mut input));
                let end = !matches!(frame, Ok(Some(_)));
                if sender.send(frame).is_err() || end {
                    break;
                }
            }
        });
        Self {
            frames,
            out: io::stdout(),
        }
    }
}

impl Pipes {
    /// The shell's word on its clipboard write, waiting at most `slice`:
    /// `None` while it has not come and `until` has not passed.
    pub(crate) fn acknowledgement_by(&mut self, until: Instant, slice: Duration) -> io::Result<Option<bool>> {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match self.frames.recv_timeout(left.min(slice)) {
            Ok(frame) => serde_json::from_value(frame?.ok_or(io::ErrorKind::UnexpectedEof)?)
                .map(Some)
                .map_err(io::Error::other),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }

    /// Send a delivery's grant. The shell must take it before the engine
    /// stops waiting for its acknowledgement: a shell that stops reading
    /// cannot keep the relay, and the delivery fence it holds, waiting.
    pub(crate) fn send_in_time(&mut self, message: &Value) -> io::Result<()> {
        let (done, written) = mpsc::sync_channel(1);
        let message = message.clone();
        std::thread::spawn(move || {
            let written = protocol::write_frame(&mut io::stdout().lock(), &message).map_err(super::frame_error);
            let _ = done.send(written);
        });
        match written.recv_timeout(deadline().saturating_duration_since(Instant::now())) {
            Ok(written) => written,
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

impl Wire for Pipes {
    fn request(&mut self) -> io::Result<Option<Value>> {
        self.frames.recv().unwrap_or(Ok(None))
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        protocol::write_frame(&mut self.out.lock(), message).map_err(super::frame_error)
    }

    fn acknowledgement(&mut self) -> io::Result<bool> {
        let left = deadline().saturating_duration_since(Instant::now());
        match self.frames.recv_timeout(left) {
            Ok(frame) => serde_json::from_value(frame?.ok_or(io::ErrorKind::UnexpectedEof)?).map_err(io::Error::other),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::ErrorKind::UnexpectedEof.into()),
        }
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

/// The settings every native picker reads and writes: the Nightly app's, the
/// same file `--app-libraries` reads.
pub(super) const PRIVATE_PROFILE: &str = ibis_engine::settings::Channel::PICKER.profile();

/// Carry one shell's turns to the engine's picker connection until the shell
/// closes or the engine drains.
pub(crate) fn serve(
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
            unfenced: unfenced
                .as_ref()
                .map(|check| check as &(dyn Fn() -> io::Result<bool> + Sync)),
            editors: &host.editors,
        },
    };
    let config = ibis_engine::identity::config_dir().ok_or(io::ErrorKind::NotFound)?;
    let settings = config.join(profile).join("settings.json");
    let mut picker = Connection::new(services, access, settings).map_err(|_| io::Error::other("engine unavailable"))?;
    while !draining.load(Ordering::Acquire) {
        let Some(frame) = wire.request()? else {
            break;
        };
        let request = match rpc::parse_message_for(&frame, ShellMethod::parse) {
            rpc::Message::Request(request) => request,
            // A frame the table cannot answer is refused in the shell's words too.
            rpc::Message::Reply(mut reply) => {
                let code =
                    serde_json::from_value(reply["error"]["data"]["code"].clone()).unwrap_or(ErrorCode::BadInput);
                reply["error"]["data"] = serde_json::to_value(picker.refusal(code.into()))?;
                wire.send(&reply)?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        let turned = picker.answer(request.method, request.params, |grant| {
            wire.send(&rpc::success(&id, serde_json::to_value(grant)?))?;
            // The client keeps the restart fence until its last native effect.
            wire.acknowledgement()
        })?;
        match turned {
            Turned::Reply(Ok(value)) => wire.send(&rpc::success(&id, value))?,
            Turned::Reply(Err(error)) => wire.send(&rpc::shell_failure(Some(&id), &error))?,
            Turned::Delivered => {}
            Turned::Draining => return Ok(()),
        }
    }
    Ok(())
}

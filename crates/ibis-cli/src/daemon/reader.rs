//! A native reader turn on the authenticated daemon socket. The public RPC
//! framing stays JSON-only. A page reply is followed by its exact raw bytes.
use super::{Framed, Stream, WRITE_TIMEOUT, decode, send_frame};
use crate::headless::Host;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint};
use ibis_engine::{Cancellation, FindInResult, ReaderPage, ReaderPageRequest, protocol};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const PAGE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_TRANSFERS: usize = 2;
static ACTIVE_TRANSFERS: Mutex<usize> = Mutex::new(0);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    file: PathBuf,
    command: Command,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind", deny_unknown_fields)]
enum Command {
    Find { attachment: String, query: String },
    Page { page: ReaderPageRequest },
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
enum Reply {
    Matches {
        generation: Fingerprint,
        found: FindInResult,
    },
    Page(ReaderPage),
}

struct Permit;

impl Permit {
    fn take() -> Result<Self, EngineError> {
        let mut active = ACTIVE_TRANSFERS.lock().unwrap_or_else(PoisonError::into_inner);
        if *active >= MAX_TRANSFERS {
            return Err(EngineError::new(ErrorCode::ResourceLimit));
        }
        *active += 1;
        Ok(Self)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        *ACTIVE_TRANSFERS.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
    }
}

pub(super) fn serve(mut framed: Framed, host: &Host) -> io::Result<()> {
    let mut input = RequestInput {
        reader: &mut framed.reader,
        deadline: Instant::now() + WRITE_TIMEOUT,
    };
    let Some(request): Option<Request> = decode(protocol::read_frame(&mut input))? else {
        return Ok(());
    };
    framed
        .reader
        .get_mut()
        .set_timeouts(Some(PAGE_TIMEOUT), WRITE_TIMEOUT)?;
    let permit = match Permit::take() {
        Ok(permit) => permit,
        Err(error) => {
            send_frame(&mut framed.writer, &Err::<Reply, _>(error))?;
            return Ok(());
        }
    };
    let deadline = Instant::now() + PAGE_TIMEOUT;
    thread::scope(|scope| {
        let cancel = Cancellation::default();
        let close = cancel.clone();
        let reader = &mut framed.reader;
        let writer = framed.writer.try_clone()?;
        let closed = thread::Builder::new()
            .name("ibis-reader-close".into())
            .spawn_scoped(scope, move || {
                let _ = reader.read(&mut [0]);
                close.cancel();
                writer.stop_writing();
            })?;
        let result = send(&mut framed.writer, answer(host, request, &cancel), &cancel, deadline);
        framed.writer.stop_reading();
        let _ = closed.join();
        drop(permit);
        result
    })
}

struct RequestInput<'a> {
    reader: &'a mut BufReader<Stream>,
    deadline: Instant,
}

impl Read for RequestInput<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let length = self.fill_buf()?.read(output)?;
        self.consume(length);
        Ok(length)
    }
}

impl BufRead for RequestInput<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.reader.get_mut().set_timeouts(Some(remaining), WRITE_TIMEOUT)?;
        self.reader.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.reader.consume(amount);
    }
}

fn answer(host: &Host, request: Request, cancel: &Cancellation) -> Result<(Reply, Vec<u8>), EngineError> {
    if !request.file.is_absolute() {
        return Err(EngineError::new(ErrorCode::BadInput));
    }
    let engine = host.cli_engine()?.without_file_watches();
    let library = engine.open_file_id(&request.file, cancel)?;
    let generation = engine.reader_generation(&library)?;
    match request.command {
        Command::Find { attachment, query } => {
            let found = engine.reader_matches(&attachment, &generation, &query, cancel)?;
            Ok((Reply::Matches { generation, found }, Vec::new()))
        }
        Command::Page { page } => {
            if page.generation != generation {
                return Err(EngineError::new(ErrorCode::NotFound));
            }
            let (page, bytes) = engine.reader_page(&page, cancel)?;
            Ok((Reply::Page(page), bytes))
        }
    }
}

fn send(
    writer: &mut Stream,
    result: Result<(Reply, Vec<u8>), EngineError>,
    cancel: &Cancellation,
    deadline: Instant,
) -> io::Result<()> {
    check(cancel, deadline)?;
    match result {
        Ok((reply, bytes)) => {
            send_frame(writer, &Ok::<_, EngineError>(reply))?;
            for chunk in bytes.chunks(128 * 1024) {
                let mut remaining = chunk;
                while !remaining.is_empty() {
                    check(cancel, deadline)?;
                    let remaining_time = deadline.saturating_duration_since(Instant::now());
                    writer.set_write_timeout(WRITE_TIMEOUT.min(remaining_time.max(Duration::from_millis(1))))?;
                    match writer.write(remaining) {
                        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                        Ok(count) => remaining = &remaining[count..],
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(error) => return Err(error),
                    }
                }
            }
            writer.flush()
        }
        Err(error) => send_frame(writer, &Err::<Reply, _>(error)),
    }
}

fn check(cancel: &Cancellation, deadline: Instant) -> io::Result<()> {
    if cancel.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}

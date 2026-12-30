//! An executable's stdout can fail while stdin remains open. The process can
//! leave an OS stdin read behind after the framed server has shut down.
use ibis_core::contract::ExitCode;
use std::{
    ffi::OsString,
    io::{self, BufReader, Cursor, Read, Write},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

const CHUNK_BYTES: usize = 8 * 1024;
type Chunk = io::Result<Vec<u8>>;

pub fn run(arguments: Vec<OsString>, stdout: impl Write + Send, mode: ibis::OutputMode) -> u8 {
    with_streams(stdout, |reader, writer| {
        ibis::run(arguments, reader, writer, io::stderr(), mode)
    })
}

fn with_streams<W: Write + Send>(stdout: W, run: impl FnOnce(BufReader<Input>, Output<W>) -> u8) -> u8 {
    let (request_read, read_requests) = mpsc::sync_channel(1);
    // Stdin sends one chunk per request. A second slot lets the writer
    // report an output failure even with a chunk already waiting.
    let (sender, chunks) = mpsc::sync_channel(2);
    let input = sender.clone();
    if thread::Builder::new()
        .name("ibis-stdio-input".into())
        .spawn(move || copy_stdin(read_requests, input))
        .is_err()
    {
        return ExitCode::Internal.value();
    }
    let reader = BufReader::new(Input {
        request_read,
        chunks,
        current: Cursor::new(Vec::new()),
        finished: false,
    });
    let output = Output { stdout, sender };
    run(reader, output)
}

fn copy_stdin(requests: Receiver<()>, sender: SyncSender<Chunk>) {
    let mut stdin = io::stdin().lock();
    for () in requests {
        let mut chunk = vec![0; CHUNK_BYTES];
        let next = loop {
            match stdin.read(&mut chunk) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => {
                    break result.map(|count| {
                        chunk.truncate(count);
                        chunk
                    });
                }
            }
        };
        let done = next.as_ref().map_or(true, Vec::is_empty);
        if sender.send(next).is_err() || done {
            return;
        }
    }
}

struct Input {
    request_read: SyncSender<()>,
    chunks: Receiver<Chunk>,
    current: Cursor<Vec<u8>>,
    finished: bool,
}

impl Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.finished || buffer.is_empty() {
            return Ok(0);
        }
        let count = self.current.read(buffer)?;
        if count > 0 {
            return Ok(count);
        }
        self.request_read.try_send(()).map_err(io::Error::other)?;
        let next = self.chunks.recv().map_err(io::Error::other).flatten();
        self.finished = next.as_ref().map_or(true, Vec::is_empty);
        self.current = Cursor::new(next?);
        self.current.read(buffer)
    }
}

struct Output<W> {
    stdout: W,
    sender: SyncSender<Chunk>,
}

impl<W> Output<W> {
    fn observe<T>(&self, result: io::Result<T>) -> io::Result<T> {
        if result
            .as_ref()
            .is_err_and(|error| error.kind() != io::ErrorKind::Interrupted)
        {
            let _ = self.sender.try_send(Err(io::ErrorKind::BrokenPipe.into()));
        }
        result
    }
}

impl<W: Write> Write for Output<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.stdout.write(bytes);
        self.observe(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = self.stdout.flush();
        self.observe(result)
    }
}

pub fn rpc(app_libraries: bool) -> io::Result<()> {
    relay(ibis_link::Kind::Rpc {
        app_libraries,
        budget: |name| {
            ibis_engine::Method::parse(name)
                .map(ibis_engine::Method::deadline)
                .unwrap_or(ibis_link::Deadline::Read)
        },
    })
}

/// For hosts without a Rust binding. The link alone chooses the peer and
/// orders replies with changes. Losing either pipe ends this generation.
pub fn relay(kind: ibis_link::Kind) -> io::Result<()> {
    use ibis_link::{Frame, protocol};
    use std::sync::Arc;
    let link = Arc::new(ibis_link::open(kind)?);
    let (send, output) = mpsc::sync_channel(64);
    let mut sending = Some(send);
    link.on_frame(move |frame| {
        let Some(tx) = &sending else { return };
        if let Frame::Reply(bytes) | Frame::Change(bytes) = frame
            && tx.try_send(bytes.to_owned()).is_ok()
        {
            return;
        }
        // Never block the link reader on a slow or vanished parent.
        sending = None;
    })?;
    let (requests, input) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader = link.clone();
    thread::Builder::new().name("ibis-link-input".into()).spawn(move || {
        let mut stdin = io::stdin().lock();
        while let Ok(Some(request)) = protocol::read_frame(&mut stdin) {
            let Ok(bytes) = serde_json::to_vec(&request) else { break };
            if requests.try_send(bytes).is_err() {
                break;
            }
        }
        // EOF also interrupts a turn still waiting on its reply.
        reader.cancel();
    })?;
    let sender = link.clone();
    thread::Builder::new().name("ibis-link-turns".into()).spawn(move || {
        for request in input {
            if sender.send(&request).is_err() {
                sender.cancel();
                break;
            }
        }
    })?;
    let mut stdout = io::stdout().lock();
    for bytes in output {
        write!(stdout, "Content-Length: {}\r\n\r\n", bytes.len())?;
        stdout.write_all(&bytes)?;
        stdout.flush()?;
    }
    link.close();
    Ok(())
}

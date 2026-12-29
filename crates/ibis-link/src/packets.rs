//! MCP's byte stream, with an explicit half-close on sockets and pipes.
//! Idle sessions have no timeout. A started packet has one elapsed budget.
use super::{Deadline, HELLO_TIMEOUT, ReadBy, Stream, WRITE_TIMEOUT, WriteBy, remaining};
use std::io::{self, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const CHUNK: usize = 8192;

pub struct Input<'a> {
    stream: BufReader<Stream>,
    remaining: usize,
    until: Option<Instant>,
    initializing: Option<Instant>,
    pub ended: bool,
    draining: Option<&'a AtomicBool>,
}

impl<'a> Input<'a> {
    pub fn new(stream: BufReader<Stream>, draining: Option<&'a AtomicBool>) -> Self {
        Self {
            stream,
            remaining: 0,
            until: None,
            initializing: None,
            ended: false,
            draining,
        }
    }

    pub fn initializing(&mut self, active: bool) {
        self.initializing = active.then(|| Instant::now() + HELLO_TIMEOUT);
    }

    pub fn await_ack(&mut self) -> io::Result<()> {
        self.stream.get_mut().set_timeouts(Some(HELLO_TIMEOUT), WRITE_TIMEOUT)?;
        self.stream.read_exact(&mut [0])
    }

    fn read_by(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        let until = self.until.ok_or(io::ErrorKind::InvalidData)?;
        ReadBy {
            reader: &mut self.stream,
            until,
            error: None,
        }
        .read_exact(bytes)?;
        remaining(until).map(|_| ())
    }
}

impl Read for Input<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.ended || bytes.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let mut header = [0; 4];
            self.stream
                .get_mut()
                .set_read_timeout(self.initializing.map(remaining).transpose()?)?;
            if self.stream.read(&mut header[..1])? == 0 {
                return if self.draining.is_some_and(|draining| draining.load(Ordering::Acquire)) {
                    Ok(0)
                } else {
                    Err(io::ErrorKind::UnexpectedEof.into())
                };
            }
            self.until = Some(
                self.initializing
                    .unwrap_or_else(|| Instant::now() + Deadline::Read.duration()),
            );
            self.read_by(&mut header[1..])?;
            self.remaining = u32::from_be_bytes(header) as usize;
            if self.remaining > CHUNK {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if self.remaining == 0 {
                self.ended = true;
                return Ok(0);
            }
        }
        let count = bytes.len().min(self.remaining);
        self.read_by(&mut bytes[..count])?;
        self.remaining -= count;
        Ok(count)
    }
}

pub struct Output(pub Stream);

impl Output {
    pub fn end(&mut self) -> io::Result<()> {
        self.0.set_write_timeout(WRITE_TIMEOUT)?;
        self.0.write_all(&0u32.to_be_bytes())
    }
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let until = Instant::now() + WRITE_TIMEOUT;
        let mut output = WriteBy {
            writer: &mut self.0,
            until,
            error: None,
        };
        for chunk in bytes.chunks(CHUNK) {
            output.write_all(&(chunk.len() as u32).to_be_bytes())?;
            output.write_all(chunk)?;
        }
        remaining(until)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

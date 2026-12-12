//! One ordered worker per child pipe. Killing the child on expiry unblocks
//! even a write to a full pipe. Never put the next turn on a broken stream.
use super::{FrameError, read_response_frame, write_frame};
use serde_json::Value;
use std::io::{self, BufReader};
use std::process::Child;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

pub struct PipeClient {
    child: Arc<Mutex<Child>>,
    requests: mpsc::Sender<(Value, bool)>,
    responses: mpsc::Receiver<io::Result<Value>>,
    closed: bool,
}

impl PipeClient {
    pub fn new(child: Arc<Mutex<Child>>) -> io::Result<Self> {
        let (mut input, mut output) = {
            let mut process = child.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
            let input = process.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let output = process.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
            (input, BufReader::new(output))
        };
        let (requests, work) = mpsc::channel();
        let (send, responses) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("ibis-pipe".into()).spawn(move || {
            for (frame, answered) in work {
                let reply = write_frame(&mut input, &frame).and_then(|()| {
                    if answered {
                        read_response_frame(&mut output)?.ok_or(FrameError::UnexpectedEof)
                    } else {
                        Ok(Value::Null)
                    }
                });
                let failed = reply.is_err();
                let reply = reply.map_err(|error| {
                    io::Error::new(
                        match error {
                            FrameError::Io | FrameError::UnexpectedEof => io::ErrorKind::BrokenPipe,
                            _ => io::ErrorKind::InvalidData,
                        },
                        error,
                    )
                });
                if send.send(reply).is_err() || failed {
                    break;
                }
            }
        })?;
        Ok(Self {
            child,
            requests,
            responses,
            closed: false,
        })
    }

    pub fn close(&mut self) {
        self.closed = true;
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }

    /// One absolute deadline covers queuing, writing, and every reply byte.
    pub fn turn(&mut self, frame: Value, answered: bool, until: Instant) -> io::Result<Value> {
        if self.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let result = (|| {
            if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.requests
                .send((frame, answered))
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            let response = self
                .responses
                .recv_timeout(until.saturating_duration_since(Instant::now()));
            if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            response.map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
                mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
            })?
        })();
        if result.is_err() {
            self.close();
        }
        result
    }
}

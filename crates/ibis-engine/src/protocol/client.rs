//! Ordered child pipes with a reader that also runs between turns. Killing
//! the child on expiry unblocks either pipe.
use super::{FrameError, read_response_frame, write_frame};
use serde_json::Value;
use std::io::{self, BufReader};
use std::process::Child;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

pub struct PipeClient {
    child: Arc<Mutex<Child>>,
    requests: mpsc::Sender<Value>,
    written: mpsc::Receiver<io::Result<()>>,
    responses: mpsc::Receiver<io::Result<Value>>,
    closed: bool,
}

impl PipeClient {
    pub fn new(child: Arc<Mutex<Child>>) -> io::Result<Self> {
        Self::observing(child, Some)
    }

    /// Inspect frames in wire order, consuming notifications before they can
    /// be mistaken for a response. Opening replies can register subscriptions here.
    pub fn observing(
        child: Arc<Mutex<Child>>,
        mut observe: impl FnMut(Value) -> Option<Value> + Send + 'static,
    ) -> io::Result<Self> {
        let (mut input, mut output) = {
            let mut process = child.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
            let input = process.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let output = process.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
            (input, BufReader::new(output))
        };
        let (requests, work) = mpsc::channel();
        let (done, written) = mpsc::sync_channel(1);
        let (send, responses) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("ibis-pipe-write".into())
            .spawn(move || {
                for frame in work {
                    let result = write_frame(&mut input, &frame).map_err(pipe_error);
                    let failed = result.is_err();
                    if done.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("ibis-pipe-read".into())
            .spawn(move || {
                loop {
                    match read_response_frame(&mut output) {
                        Ok(Some(frame)) => {
                            if let Some(reply) = observe(frame)
                                && send.send(Ok(reply)).is_err()
                            {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let _ = send.send(Err(pipe_error(error)));
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            child,
            requests,
            written,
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
            self.requests.send(frame).map_err(|_| io::ErrorKind::BrokenPipe)?;
            receive(&self.written, until)?;
            if answered {
                receive(&self.responses, until)
            } else {
                Ok(Value::Null)
            }
        })();
        if result.is_err() {
            self.close();
        }
        result
    }
}

fn receive<T>(rx: &mpsc::Receiver<io::Result<T>>, until: Instant) -> io::Result<T> {
    let response = rx.recv_timeout(until.saturating_duration_since(Instant::now()));
    if Instant::now() >= until {
        return Err(io::ErrorKind::TimedOut.into());
    }
    response.map_err(|error| match error {
        mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
        mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
    })?
}

fn pipe_error(error: FrameError) -> io::Error {
    io::Error::new(
        match error {
            FrameError::Io | FrameError::UnexpectedEof => io::ErrorKind::BrokenPipe,
            _ => io::ErrorKind::InvalidData,
        },
        error,
    )
}

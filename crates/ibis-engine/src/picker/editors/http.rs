//! Bounded HTTP framing for the loopback editor endpoint.

use super::Editors;
use crate::cayw::{self, CaywRequest, Refusal};
use crate::settings::EditorEndpoint;
use ibis_os::sync::MutexExt;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const HEAD_DEADLINE: Duration = Duration::from_secs(5);
pub(super) const WRITE_DEADLINE: Duration = Duration::from_secs(5);
const ANSWER_DEADLINE: Duration = Duration::from_secs(30 * 60);
const MAX_CLIENTS: usize = 8;
type Clients = Mutex<[Option<TcpStream>; MAX_CLIENTS]>;

pub(super) struct Listener {
    stopped: Arc<AtomicBool>,
    clients: Arc<Clients>,
    accepting: Option<JoinHandle<()>>,
}

pub(super) struct Answer {
    pub(super) text: String,
    pub(super) written: mpsc::SyncSender<bool>,
}

impl Listener {
    pub(super) fn bind(endpoint: &EditorEndpoint, editors: Weak<Editors>) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, endpoint.port))?;
        socket.set_nonblocking(true)?;
        let clients = Arc::new(Clients::default());
        let stopped = Arc::new(AtomicBool::new(false));
        let (open, stop) = (clients.clone(), stopped.clone());
        let port = socket.local_addr()?.port();
        let token = Arc::<str>::from(endpoint.token.as_str());
        let accepting = thread::Builder::new()
            .name("ibis-editor-endpoint".into())
            .spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let stream = match socket.accept() {
                        Ok((stream, _)) => stream,
                        Err(error) => {
                            if error.kind() != io::ErrorKind::Interrupted {
                                thread::park_timeout(Duration::from_millis(20));
                            }
                            continue;
                        }
                    };
                    // Some systems inherit the listener's nonblocking mode.
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    let Some(slot) = Slot::register(&open, &stop, &stream) else {
                        continue;
                    };
                    let (editors, token, stop) = (editors.clone(), token.clone(), stop.clone());
                    let _ = thread::Builder::new()
                        .name("ibis-editor-request".into())
                        .spawn(move || {
                            let _slot = slot;
                            serve(stream, port, &token, &editors, &stop);
                        });
                }
            })?;
        Ok(Self {
            stopped,
            clients,
            accepting: Some(accepting),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        for client in self.clients.recover_lock().iter().flatten() {
            let _ = client.shutdown(Shutdown::Both);
        }
        if let Some(accepting) = self.accepting.take() {
            accepting.thread().unpark();
            let _ = accepting.join();
        }
    }
}

struct Slot {
    clients: Arc<Clients>,
    index: usize,
}

impl Slot {
    fn register(clients: &Arc<Clients>, stopped: &AtomicBool, stream: &TcpStream) -> Option<Self> {
        let mut open = clients.recover_lock();
        if stopped.load(Ordering::Acquire) {
            return None;
        }
        let index = open.iter().position(Option::is_none)?;
        open[index] = Some(stream.try_clone().ok()?);
        Some(Self {
            clients: clients.clone(),
            index,
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.clients.recover_lock()[self.index] = None;
    }
}

fn read_head(stream: &mut TcpStream) -> Result<Vec<u8>, Refusal> {
    let deadline = Instant::now() + HEAD_DEADLINE;
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Refusal::Malformed);
        }
        stream.set_read_timeout(Some(left)).map_err(|_| Refusal::Malformed)?;
        let count = stream.read(&mut chunk).map_err(|_| Refusal::Malformed)?;
        if count == 0 {
            return Err(Refusal::Malformed);
        }
        head.extend_from_slice(&chunk[..count]);
        if head.len() > cayw::MAX_HEAD_BYTES {
            return Err(Refusal::TooLarge);
        }
        if let Some(end) = cayw::head_end(&head) {
            return if end == head.len() {
                Ok(head)
            } else {
                Err(Refusal::Malformed)
            };
        }
    }
}

fn serve(mut stream: TcpStream, port: u16, token: &str, editors: &Weak<Editors>, stopped: &AtomicBool) {
    let mut written = None;
    let response = read_head(&mut stream)
        .and_then(|head| cayw::parse(&head, port, token))
        .and_then(|request| {
            let editors = editors.upgrade().ok_or(Refusal::Unavailable)?;
            match request {
                CaywRequest::Probe => Ok(if editors.ready() { "ready" } else { "No" }.to_owned()),
                CaywRequest::Pick(pick) => {
                    let mut watched = stream.try_clone().map_err(|_| Refusal::Unavailable)?;
                    watched.set_read_timeout(None).map_err(|_| Refusal::Unavailable)?;
                    let (id, answer) = editors.begin(pick, stopped)?;
                    let watched_id = id.clone();
                    let peer = Arc::downgrade(&editors);
                    // EOF is legal after a GET: the reader may have only shut
                    // down its write half. A reset or extra bytes still cancel.
                    let disconnect = thread::Builder::new().name("ibis-editor-client".into()).spawn(move || {
                        let mut byte = [0];
                        let read = loop {
                            match watched.read(&mut byte) {
                                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                                read => break read,
                            }
                        };
                        if !matches!(read, Ok(0))
                            && let Some(editors) = peer.upgrade()
                        {
                            editors.cancel(&watched_id);
                        }
                    });
                    if disconnect.is_err() {
                        editors.cancel(&id);
                        return Err(Refusal::Unavailable);
                    }
                    let text = answer.recv_timeout(ANSWER_DEADLINE).or_else(|_| {
                        editors.cancel(&id);
                        // A reply that won the lock at the deadline is already queued.
                        answer.try_recv()
                    });
                    Ok(text.map_or_else(
                        |_| String::new(),
                        |answer| {
                            written = Some(answer.written);
                            answer.text
                        },
                    ))
                }
            }
        });
    let bytes = match response {
        Ok(text) => cayw::response((200, "OK"), &text),
        Err(error) => cayw::response(error.status(), error.message()),
    };
    let sent = !stopped.load(Ordering::Acquire)
        && stream.set_write_timeout(Some(WRITE_DEADLINE)).is_ok()
        && stream.write_all(&bytes).is_ok()
        && stream.take_error().is_ok_and(|error| error.is_none());
    let _ = stream.shutdown(Shutdown::Both);
    if let Some(written) = written {
        let _ = written.send(sent);
    }
}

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
const WRITE_DEADLINE: Duration = Duration::from_secs(5);
const ANSWER_DEADLINE: Duration = Duration::from_secs(30 * 60);
const MAX_CLIENTS: usize = 8;
type Clients = Mutex<[Option<TcpStream>; MAX_CLIENTS]>;

pub(super) struct Listener {
    stopped: Arc<AtomicBool>,
    clients: Arc<Clients>,
    accepting: Option<JoinHandle<()>>,
}

pub(super) struct Answer {
    pub(super) delivery: ibis_core::contract::picker::DeliveryId,
    pub(super) text: String,
    /// The same citation with its records, as a document's field holds it.
    pub(super) live: Option<ibis_core::contract::picker::PickerWordCitation>,
    pub(super) until: Instant,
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

fn disconnected(peer: &mut (impl Read + Write), answering: &Mutex<bool>) -> bool {
    loop {
        match peer.read(&mut [0]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Ok(0) => break,
            _ => return true,
        }
    }
    // A FIN alone also means a reader waiting for the reply. An interim
    // HTTP response elicits a reset from a fully closed socket. Serialize
    // these probes with the final response and never send citation data.
    loop {
        let sending = answering.recover_lock();
        if *sending {
            return false;
        }
        if peer.write_all(b"HTTP/1.1 102 Processing\r\n\r\n").is_err() {
            return true;
        }
        drop(sending);
        thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
#[test]
fn abandoned_editor_after_eof() {
    // No more input, and the editor is no longer reading either.
    let mut closed = io::Cursor::new(&mut [][..]);
    assert!(disconnected(&mut closed, &Mutex::new(false)));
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
                    watched
                        .set_write_timeout(Some(WRITE_DEADLINE))
                        .map_err(|_| Refusal::Unavailable)?;
                    let until = Instant::now() + ANSWER_DEADLINE;
                    let (id, answer) = editors.begin(pick, stopped, until)?;
                    let watched_id = id.clone();
                    let peer = Arc::downgrade(&editors);
                    let answering = Arc::new(Mutex::new(false));
                    let sending = answering.clone();
                    let disconnect = thread::Builder::new().name("ibis-editor-client".into()).spawn(move || {
                        if disconnected(&mut watched, &sending)
                            && let Some(editors) = peer.upgrade()
                        {
                            editors.cancel(&watched_id);
                        }
                    });
                    if disconnect.is_err() {
                        editors.cancel(&id);
                        return Err(Refusal::Unavailable);
                    }
                    let result = answer.recv_timeout(until.saturating_duration_since(Instant::now()));
                    *answering.recover_lock() = true;
                    match result {
                        Ok(answer) => {
                            written = Some((editors, id, answer.delivery, answer.until, answer.written));
                            Ok(answer.text)
                        }
                        Err(_) => {
                            editors.cancel(&id);
                            Ok(String::new())
                        }
                    }
                }
            }
        });
    let bytes = match response {
        Ok(text) => cayw::response((200, "OK"), &text),
        Err(error) => cayw::response(error.status(), error.message()),
    };
    // Queueing is not a send. Recheck the live request at the socket and
    // spend one budget across all short writes, including the HTTP header.
    let write = |rest: &[u8], left| {
        stream.set_write_timeout(Some(left))?;
        stream.write(rest)
    };
    let running = || !stopped.load(Ordering::Acquire);
    let sent = if let Some((editors, id, delivery, until, _)) = &written {
        cayw::reply(
            editors.owner.path(),
            delivery,
            &bytes,
            *until,
            || running() && editors.waiting(id),
            write,
        )
    } else {
        // Probes, refusals and cancellation carry no citation.
        cayw::write_by(&bytes, Instant::now() + WRITE_DEADLINE, running, write)
    } && stream.take_error().is_ok_and(|error| error.is_none());
    let _ = stream.shutdown(Shutdown::Both);
    if let Some((.., written)) = written {
        let _ = written.send(sent);
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn an_outside_revocation_blocks_an_answer_before_the_settings_watch_fires() {
        let dir = tempfile::tempdir().unwrap();
        crate::test_support::mark_test_profile(dir.path()).unwrap();
        let path = dir.path().join("settings.json");
        let port = 43210;
        let saved = serde_json::json!({"schema_version":2, "editor_endpoint":{"port":port,"token":"a".repeat(32)}});
        std::fs::write(&path, saved.to_string()).unwrap();
        let owner = Arc::new(Owner::open(path.clone()));
        let editors = Editors::new(owner);
        let endpoint = editors.configured().unwrap();
        let listener = Listener {
            stopped: Arc::default(),
            clients: Arc::default(),
            accepting: None,
        };
        editors.state.recover_lock().listener = Some((endpoint, listener, tempfile::tempfile().unwrap()));
        let pick = CaywPick {
            output: CaywOutput::Style,
            form: CitationForm::Normal,
            clipboard: false,
            has_context: false,
            csl: None,
        };
        let stopped = AtomicBool::new(false);
        let (expired, _) = editors.begin(pick.clone(), &stopped, Instant::now()).unwrap();
        assert!(editors.claim(&expired, false).is_none());
        editors.cancel(&expired);
        let (id, answers) = editors
            .begin(pick, &stopped, Instant::now() + std::time::Duration::from_secs(30))
            .unwrap();
        assert!(!editors.waiting(&id));
        assert!(editors.claim(&id, false).is_some());
        assert!(editors.claim(&id, false).is_none());
        assert!(editors.claim(&id, true).is_some());
        let until = Instant::now() + WRITE_DEADLINE;
        let delivery = cayw::invented::claim(&path);
        thread::scope(|scope| {
            let sending = scope.spawn(|| editors.answer(&id, &delivery, "invented".to_owned(), None, until));
            let answer = answers.recv_timeout(WRITE_DEADLINE).unwrap();
            std::fs::write(&path, r#"{"schema_version":2}"#).unwrap();
            let sent = cayw::reply(
                &path,
                &answer.delivery,
                answer.text.as_bytes(),
                answer.until,
                || editors.waiting(&id),
                |_, _| panic!("revoked"),
            );
            answer.written.send(sent).unwrap();
            assert_eq!(sending.join().unwrap(), Some(false));
            assert!(editors.answer(&id, &delivery, "again".into(), None, until).is_none());
        });
        cayw::invented::check(&path, &delivery, crate::logbook::State::NotDone);
    }

    #[test]
    fn no_late_or_repeated_editor_bytes_after_expiry_or_disconnect() {
        let mut written = Vec::new();
        assert!(!cayw::write_by(
            b"text",
            Instant::now(),
            || true,
            |_, _| panic!("expired")
        ));
        assert!(!cayw::write_by(
            b"text",
            Instant::now() + WRITE_DEADLINE,
            || true,
            |bytes, _| {
                if written.is_empty() {
                    written.push(bytes[0]);
                    Ok(1)
                } else {
                    Err(io::ErrorKind::ConnectionReset.into())
                }
            }
        ));
        assert_eq!(written, b"t");
    }
}

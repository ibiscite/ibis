//! The editor endpoint's listener: Better BibTeX's Cite as You Write on
//! `127.0.0.1`, so an editor can open the picker and receive the citation the
//! person chooses (decisions 0008 and 0065).
//!
//! Off until switched on in Settings. [`crate::cayw`] decides what a request
//! means; this module owns the sockets and the one request that may be
//! waiting. It knows nothing of the program it runs in: a [`Host`] says what
//! the person's style is and whether a picker can show. A request's identity
//! follows it from request to answer, so nothing late can answer for a newer
//! one. Nothing here polls: threads block on `accept`, on a read or on the
//! answer.

use crate::cayw::{self, CaywPick, CaywRequest, Refusal};
use crate::settings::EditorEndpoint;
use ibis_core::contract::{CitationForm, OutputSpec};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Zotero's own port is 23119; this one is Ibis's alone.
pub const DEFAULT_PORT: u16 = 23_124;
const ZOTERO_PORT: u16 = 23_119;
/// A client gets this long to send its request.
const HEAD_DEADLINE: Duration = Duration::from_secs(5);
const WRITE_DEADLINE: Duration = Duration::from_secs(5);
/// A person may take a while, but a forgotten request must end. The longest
/// wait the VS Code picker offers is 30 minutes.
pub const ANSWER_DEADLINE: Duration = Duration::from_secs(30 * 60);
/// Connections at once; the rest are closed unread.
const MAX_CONNECTIONS: usize = 8;
const BUSY: &str = "Ibis is already waiting for a citation.";

/// The request a picker is answering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorRequest {
    pub id: u64,
    pub output: OutputSpec,
    pub form: CitationForm,
    /// Also put the citation on the clipboard.
    pub clipboard: bool,
    /// The output's id in the engine's list, which the picker formats with.
    pub format: String,
    /// The output's one name, for the picker to say who is waiting for what.
    pub label: String,
}

type Waiting = Option<(EditorRequest, SyncSender<Option<String>>)>;
/// A request begun: its id and where its answer arrives.
type Begun = (u64, Receiver<Option<String>>);

/// One request at a time. An answer counts only for the request it names.
pub struct Pending {
    next: AtomicU64,
    active: Mutex<Waiting>,
}

impl Default for Pending {
    /// Numbering starts at random, so a picker still holding a request from
    /// an engine that restarted never names one of this engine's. It stays
    /// below 2^52, a whole number in any JSON reader.
    fn default() -> Self {
        let start = getrandom::u64().unwrap_or_default() >> 12;
        Self {
            next: AtomicU64::new(start),
            active: Mutex::new(None),
        }
    }
}

impl Pending {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Begin a request for `output`, unless one is waiting or the endpoint is
    /// closing. `stopped` is read under the lock: closing sets it before it
    /// ends any request here, so a request still reading the person's style
    /// cannot begin after that.
    fn begin(&self, pick: &CaywPick, output: OutputSpec, stopped: &AtomicBool) -> Result<Option<Begun>, Refusal> {
        let output = crate::outputs::resolve(&output).map_err(|_| Refusal::Format)?;
        // The picker formats with an output from the engine's list.
        let entry = crate::outputs::named(&output).ok_or(Refusal::Format)?;
        if !entry.forms.contains(&pick.form) {
            return Err(Refusal::Format);
        }
        let mut active = self.lock();
        if active.is_some() || stopped.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let (send, receive) = mpsc::sync_channel(1);
        *active = Some((
            EditorRequest {
                id,
                output,
                form: pick.form,
                clipboard: pick.clipboard,
                format: entry.id.clone(),
                label: entry.name.clone(),
            },
            send,
        ));
        Ok(Some((id, receive)))
    }

    pub fn current(&self) -> Option<EditorRequest> {
        self.lock().as_ref().map(|(request, _)| request.clone())
    }

    /// Give `id` its citation. False when that request has ended, so the
    /// caller writes nothing.
    pub fn answer(&self, id: u64, text: &str) -> bool {
        let mut active = self.lock();
        match active.take() {
            Some((request, send)) if request.id == id => send.try_send(Some(text.to_owned())).is_ok(),
            other => {
                *active = other;
                false
            }
        }
    }

    /// End `id` with no citation, which is how a client hears it was
    /// cancelled. False when it had already ended.
    pub fn cancel(&self, id: u64) -> bool {
        let mut active = self.lock();
        if active.as_ref().is_some_and(|(request, _)| request.id == id) {
            if let Some((_, send)) = active.take() {
                let _ = send.try_send(None);
            }
            true
        } else {
            false
        }
    }

    /// End whatever is waiting. False when nothing was.
    pub fn cancel_any(&self) -> bool {
        let id = self.lock().as_ref().map(|(request, _)| request.id);
        id.is_some_and(|id| self.cancel(id))
    }
}

/// What the listener needs from the program it runs in.
pub trait Host: Send + Sync + 'static {
    fn pending(&self) -> &Pending;
    /// Whether a picker can answer now, for a client's probe.
    fn ready(&self) -> bool;
    /// The output a pick is written in: the one it names, or the person's.
    fn output(&self, pick: &CaywPick) -> Result<OutputSpec, Refusal>;
    /// A request began or ended. False when no picker can show it, which
    /// ends the request.
    fn changed(&self) -> bool;
}

fn read_head(stream: &mut TcpStream) -> Result<Vec<u8>, Refusal> {
    let started = Instant::now();
    let mut head = vec![];
    let mut chunk = [0; 1024];
    loop {
        let left = HEAD_DEADLINE
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or(Refusal::Malformed)?;
        stream.set_read_timeout(Some(left)).map_err(|_| Refusal::Malformed)?;
        let count = stream.read(&mut chunk).map_err(|_| Refusal::Malformed)?;
        if count == 0 {
            return Err(Refusal::Malformed);
        }
        head.extend_from_slice(&chunk[..count]);
        if let Some(end) = cayw::head_end(&head) {
            head.truncate(end);
            return Ok(head);
        }
        if head.len() > cayw::MAX_HEAD_BYTES {
            return Err(Refusal::TooLarge);
        }
    }
}

fn reply(stream: &mut TcpStream, status: (u16, &str), body: &str) {
    let _ = stream
        .set_write_timeout(Some(WRITE_DEADLINE))
        .and_then(|()| stream.write_all(&cayw::response(status, body)))
        .and_then(|()| stream.flush());
}

/// A client that gives up closes its connection. Nothing more is expected
/// from it, so this read blocks until that happens or the answer closes the
/// socket.
fn cancel_when_closed<H: Host>(mut stream: TcpStream, id: u64, host: Arc<H>) {
    let _ = std::thread::Builder::new()
        .name("ibis-editor-client".into())
        .spawn(move || {
            let _ = stream.set_read_timeout(None);
            let mut byte = [0; 1];
            while matches!(stream.read(&mut byte), Ok(1)) {}
            if host.pending().cancel(id) {
                host.changed();
            }
        });
}

fn serve<H: Host>(mut stream: TcpStream, port: u16, token: &str, host: Arc<H>, stop: &AtomicBool) {
    let request = read_head(&mut stream).and_then(|head| cayw::parse(&head, port, token));
    // A connection accepted before the endpoint closed gets nothing after.
    if stop.load(Ordering::SeqCst) {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }
    match request {
        Err(refusal) => reply(&mut stream, refusal.status(), refusal.message()),
        Ok(CaywRequest::Probe) => reply(&mut stream, (200, "OK"), if host.ready() { "ready" } else { "No" }),
        Ok(CaywRequest::Pick(pick)) => {
            let begun = host
                .output(&pick)
                .and_then(|output| host.pending().begin(&pick, output, stop));
            let (id, answer) = match begun {
                Ok(Some(begun)) => begun,
                Ok(None) if stop.load(Ordering::SeqCst) => {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                Ok(None) => return reply(&mut stream, (409, "Conflict"), BUSY),
                Err(refusal) => return reply(&mut stream, refusal.status(), refusal.message()),
            };
            match stream.try_clone() {
                Ok(watched) => cancel_when_closed(watched, id, Arc::clone(&host)),
                Err(_) => {
                    host.pending().cancel(id);
                    return reply(&mut stream, (500, "Internal Server Error"), "");
                }
            }
            if host.changed() {
                let mut text = answer.recv_timeout(ANSWER_DEADLINE).ok().flatten();
                if host.pending().cancel(id) {
                    host.changed();
                } else if text.is_none() {
                    // An answer that won the race with the deadline was sent
                    // under the lock before this cancel, so it is here.
                    text = answer.try_recv().ok().flatten();
                }
                reply(&mut stream, (200, "OK"), text.as_deref().unwrap_or_default());
            } else {
                host.pending().cancel(id);
                let refusal = Refusal::Unavailable;
                reply(&mut stream, refusal.status(), refusal.message());
            }
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// One counted connection, returned when dropped, a panic included.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The listening socket, on loopback only. Dropping it closes the port and
/// ends the waiting request.
pub struct Listening<H: Host> {
    port: u16,
    stop: Arc<AtomicBool>,
    host: Arc<H>,
    accepting: Option<std::thread::JoinHandle<()>>,
}

impl<H: Host> Listening<H> {
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl<H: Host> Drop for Listening<H> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // `accept` has no timeout, so one connection wakes it to see the flag.
        // The port is free once its thread has returned, so an endpoint
        // opened next binds it rather than finding it taken. A wake that
        // could not connect would leave it blocked: then it is not awaited.
        let woken = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok();
        if let Some(accepting) = self.accepting.take()
            && woken
        {
            let _ = accepting.join();
        }
        if self.host.pending().cancel_any() {
            self.host.changed();
        }
    }
}

/// Listen on `127.0.0.1:port` for requests that carry `token`.
pub fn listen<H: Host>(port: u16, token: String, host: Arc<H>) -> std::io::Result<Listening<H>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&stop);
    let token: Arc<str> = token.into();
    let serving = Arc::clone(&host);
    let accepting = std::thread::Builder::new()
        .name("ibis-editor-endpoint".into())
        .spawn(move || {
            let open = Arc::new(AtomicUsize::new(0));
            for stream in listener.incoming() {
                if stopping.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                // Counted first and handed back by the guard on every path, so no
                // connection, however it fails, can move the count the wrong way.
                let slot = Slot(Arc::clone(&open));
                if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS
                    || !stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback())
                {
                    continue;
                }
                let (token, host, stop) = (Arc::clone(&token), Arc::clone(&serving), Arc::clone(&stopping));
                let _ = std::thread::Builder::new()
                    .name("ibis-editor-request".into())
                    .spawn(move || {
                        let _slot = slot;
                        serve(stream, port, &token, host, &stop);
                    });
            }
        })?;
    Ok(Listening {
        port,
        stop,
        host,
        accepting: Some(accepting),
    })
}

/// Whether a saved endpoint can be opened as it is.
pub fn usable(endpoint: &EditorEndpoint) -> bool {
    endpoint.port >= 1024
        && endpoint.port != ZOTERO_PORT
        && endpoint.token.len() == 32
        && endpoint.token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A new endpoint on Ibis's port with a new token. Each time it is switched
/// on, an old copy of the address stops working.
pub fn new_endpoint() -> Option<EditorEndpoint> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(EditorEndpoint {
        port: DEFAULT_PORT,
        token: bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
    })
}

/// The address an editor's Cite as You Write setting takes. It holds the
/// token: anyone who has it can open the picker, so it stays on this computer.
pub fn address(endpoint: &EditorEndpoint) -> String {
    format!(
        "http://127.0.0.1:{}/{}/better-bibtex/cayw?format=pandoc",
        endpoint.port, endpoint.token
    )
}

#[cfg(test)]
#[path = "editors_tests.rs"]
mod tests;

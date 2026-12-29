//! The Word pane as a picker shell: each pane holds one picker session on an
//! `ibis __picker_daemon` of its own, the same way in as the desktop apps, so
//! its Cite tab shows the picker's rows, preview, keys and actions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use ibis_core::contract::picker::{DeliveryAck, PickerPickRequest, PickerPickResult};
use ibis_engine::{ShellMethod, protocol::PipeClient};
use serde_json::{Value, json};

/// Panes open at once; the one quiet longest makes way for a new one.
pub(super) const MOST: usize = 8;
/// A pane that is gone lets its engine go this long after its last turn.
pub(super) const IDLE: Duration = Duration::from_secs(10 * 60);
/// How often a quiet stream looks whether its pane is still there.
const LOOK: Duration = Duration::from_secs(30);

struct Shell {
    child: Arc<Mutex<Child>>,
    pipe: PipeClient,
    grant: Option<Instant>,
    changes: Option<mpsc::Receiver<Value>>,
    /// Held by the stream of a pane that is still open.
    followed: Weak<()>,
    used: Instant,
}

/// What a pane follows. Its session stays while this does, however quiet the person is.
pub struct Changes {
    next: mpsc::Receiver<Value>,
    _open: Arc<()>,
}

impl Changes {
    pub fn recv(&self) -> Result<Value, mpsc::RecvError> {
        self.next.recv()
    }
}

/// Close-delimited NDJSON. A space before a change means nothing to its
/// reader, and writing one shows whether the pane is gone.
pub(super) fn stream(
    output: &mut impl std::io::Write,
    changes: Changes,
    cors: &str,
    allowed: impl Fn() -> bool,
) -> std::io::Result<()> {
    write!(
        output,
        "HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: application/x-ndjson\r\nX-Content-Type-Options: nosniff\r\n{cors}\r\n"
    )?;
    output.flush()?;
    loop {
        let change = match changes.next.recv_timeout(LOOK) {
            Ok(change) => format!("{change}\n"),
            Err(mpsc::RecvTimeoutError::Timeout) => " ".to_owned(),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if !allowed() {
            break;
        }
        output.write_all(change.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

impl Shell {
    fn start(mut command: Command) -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // The pane server may run without a console; its engines must not open one.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command
            .arg("__picker_daemon")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let child = Arc::new(Mutex::new(child));
        let (send, changes) = mpsc::sync_channel(8);
        let mut notify = Some(send);
        let pipe = PipeClient::observing(child.clone(), move |mut frame| {
            if frame.get("id").is_some() {
                return Some(frame);
            }
            // Only forward the pane's own view, never preferences, grants,
            // receipts, or the resume capability of its underlying relay.
            if frame["method"] == "ibis/changed" {
                let change = &mut frame["params"];
                match change["event"]["kind"].as_str() {
                    Some("opened" | "picker" | "word-suggestion") if change["session"].is_string() => {
                        change.as_object_mut()?.remove("session");
                        if notify.as_ref().is_some_and(|tx| tx.try_send(change.take()).is_err()) {
                            notify = None;
                        }
                    }
                    Some("resync") => notify = None,
                    _ => {}
                }
            }
            None
        })?;
        let mut shell = Self {
            pipe,
            child,
            changes: Some(changes),
            followed: Weak::new(),
            used: Instant::now(),
            grant: None,
        };
        let request = serde_json::json!({"jsonrpc":"2.0","id":0,"method":"changes/subscribe","params":{}});
        if !shell
            .turn(request, true)
            .is_some_and(|reply| reply["result"]["session"].is_string())
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(shell)
    }

    fn turn(&mut self, frame: Value, answered: bool) -> Option<Value> {
        self.used = Instant::now();
        let method = frame.get("method").and_then(Value::as_str).and_then(ShellMethod::parse);
        let until = match method {
            Some(method) => self.used + method.deadline().duration(),
            None => self.grant.take()?,
        };
        let id = frame["id"].clone();
        let reply = self.pipe.turn(frame, answered, until).ok()?;
        if answered && method.is_some() && (reply["id"] != id || reply["jsonrpc"] != "2.0") {
            return None;
        }
        if method == Some(ShellMethod::Deliver) && reply.get("result").is_some() {
            self.grant = Some(until);
        }
        Some(reply)
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.pipe.close();
        if let Ok(mut child) = self.child.lock() {
            let _ = child.wait();
        }
    }
}

/// The panes' picker sessions, by the id each pane made for itself.
pub struct Shells {
    command: Box<dyn Fn() -> Command + Send + Sync>,
    open: Mutex<HashMap<String, Arc<Mutex<Shell>>>>,
}

impl Shells {
    pub(crate) fn new(program: PathBuf) -> Self {
        Self::with_command(move || Command::new(&program))
    }

    pub fn with_command(command: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        Self {
            command: Box::new(command),
            open: Mutex::new(HashMap::new()),
        }
    }

    /// A pane only operates its own picker and holds a grant for Office.
    /// The engine rechecks the highlighted item and offered row command.
    /// A `frame` receives a reply. A Held acknowledgement keeps the restart
    /// fence for the later Word receipt. `None` tells the pane to open again.
    pub fn call(&self, params: &Value) -> Option<Value> {
        let session = params.get("session").and_then(Value::as_str).filter(|id| valid(id))?;
        let (frame, answered) = match (params.get("frame"), params.get("acknowledge")) {
            (Some(frame), None) if allowed(frame) => (frame.clone(), true),
            (None, Some(ack)) if *ack == json!(DeliveryAck::Held) => (ack.clone(), false),
            _ => return None,
        };
        let opening = frame["method"] == "library/open";
        let open_pdf = frame["params"]["intent"] == "row-action" && frame["params"]["action"] == "open-pdf";
        let shell = self.shell(session, opening)?;
        let started = crate::mcp::operation_start();
        let mut reply = shell.lock().ok()?.turn(frame, answered);
        // The webview never supplies a path or receives a file URI. Launch
        // only the local PDF returned by this session for this explicit turn.
        if open_pdf
            && let Some(effect) = reply.as_mut().and_then(|reply| reply.pointer_mut("/result/effect"))
            && effect["effect"] == "open"
        {
            let opened = effect["uri"].as_str().and_then(pdf_path).is_some_and(launch_pdf);
            *effect = if opened { json!({"effect":"open"}) } else { Value::Null };
        }
        crate::mcp::operation_status(
            started,
            "picker",
            match &reply {
                None => "disconnected",
                Some(frame) if frame.get("error").is_some() => "refused",
                Some(_) => "ok",
            },
        );
        if reply.is_none() {
            // The engine ended: the pane's next opening starts another.
            self.lock().remove(session);
        }
        reply
    }

    pub fn follow(&self, params: &Value) -> Result<Changes, super::Refusal> {
        let changes = || {
            let session = params.get("session")?.as_str()?;
            let shell = self.shell(session, false)?;
            let mut shell = shell.lock().ok()?;
            let (next, open) = (shell.changes.take()?, Arc::new(()));
            shell.followed = Arc::downgrade(&open);
            Some(Changes { next, _open: open })
        };
        changes().ok_or_else(|| super::refuse(super::FORBIDDEN, "picker"))
    }

    pub fn revoke(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Mutex<Shell>>>> {
        self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn shell(&self, session: &str, opening: bool) -> Option<Arc<Mutex<Shell>>> {
        let mut open = self.lock();
        if let Some(shell) = open.get(session) {
            return Some(Arc::clone(shell));
        }
        if !opening {
            return None;
        }
        if open.len() >= MOST {
            let quietest = open
                .iter()
                .min_by_key(|(_, shell)| shell.try_lock().map_or(Instant::now(), |shell| shell.used))
                .map(|(id, _)| id.clone())?;
            open.remove(&quietest);
        }
        let shell = Arc::new(Mutex::new(Shell::start((self.command)()).ok()?));
        open.insert(session.to_owned(), Arc::clone(&shell));
        Some(shell)
    }

    /// Ends the sessions quiet this long whose pane is gone.
    pub fn release_idle(&self, idle: Duration) {
        self.lock().retain(|_, shell| {
            shell.try_lock().map_or(true, |shell| {
                shell.followed.strong_count() > 0 || shell.used.elapsed() < idle
            })
        });
    }
}

// The daemon also serves desktop settings, native file writes and editors.
// A pane cannot opt into those, change its presentation, or supply a library.
fn allowed(frame: &Value) -> bool {
    let p = &frame["params"];
    match frame["method"].as_str().and_then(ShellMethod::parse) {
        Some(ShellMethod::Open) => {
            p["presentation"] == json!({"word_pane":true})
                && [
                    "file",
                    "editor",
                    "site",
                    "identity",
                    "history_document",
                    "writer_token",
                    "app_run",
                ]
                .iter()
                .all(|key| p[*key].is_null())
        }
        Some(ShellMethod::Act) => match p["intent"].as_str() {
            Some("presentation") => p["presentation"] == json!({"word_pane":true}),
            Some("enter") => p["run_action"] == false,
            Some(
                "type"
                | "move"
                | "highlight"
                | "clear-search"
                | "start-over"
                | "add"
                | "remove"
                | "details"
                | "use-format"
                | "row-action"
                | "cite-suggestion"
                | "online"
                | "confirm-lookup"
                | "cancel-lookup-preview",
            ) => true,
            _ => false,
        },
        Some(ShellMethod::Deliver) => p["intent"]["action"] == "return",
        Some(ShellMethod::DeliveryReceipt) => {
            p["word"].is_null()
                && serde_json::from_value(p["effect"].clone()).is_ok_and(|effect| {
                    [false, true]
                        .into_iter()
                        .any(|field| ibis_engine::picker::connection::held_effect(field, effect))
                })
        }
        _ => false,
    }
}

fn pdf_path(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "file" || url.host().is_some() || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.to_file_path().ok()?;
    path.extension()?.eq_ignore_ascii_case("pdf").then_some(path)
}

#[cfg(windows)]
fn launch_pdf(path: PathBuf) -> bool {
    use windows::{Storage::StorageFile, System::Launcher, core::HSTRING};
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .and_then(|load| load.join())
        .and_then(|file| Launcher::LaunchFileAsync(&file))
        .and_then(|launch| launch.join())
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn launch_pdf(path: PathBuf) -> bool {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut gio = Command::new("gio");
        gio.arg("open");
        gio
    };
    command
        .arg(path)
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// A pane's own random id: letters, digits and dashes, 16 to 64 of them.
/// The citation a Google document asks for. The person picks it in Ibis's own
/// window, so the document's script never sees a search or its results.
pub(super) struct Picks {
    command: Box<dyn Fn() -> Command + Send + Sync>,
    open: Mutex<Option<(String, Shell)>>,
}

/// A sidebar that is gone gives up its request this long after its last turn.
const ABANDONED: Duration = Duration::from_secs(10);

impl Picks {
    pub(super) fn new(program: PathBuf) -> Self {
        Self {
            command: Box::new(move || Command::new(&program)),
            open: Mutex::default(),
        }
    }

    /// One turn of the request `session` names. None says that Ibis is gone.
    pub(super) fn turn(&self, session: &str, ask: &PickerPickRequest) -> Option<PickerPickResult> {
        let mut open = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let own = open.as_ref().is_some_and(|(owner, _)| owner == session);
        if matches!(ask, PickerPickRequest::Begin { .. }) {
            if !own && open.as_ref().is_some_and(|(_, shell)| shell.used.elapsed() < ABANDONED) {
                return Some(PickerPickResult::Busy {});
            }
            // The one before ends first, or it would be in the way.
            *open = None;
            *open = Some((session.to_owned(), Shell::start((self.command)()).ok()?));
        } else if !own {
            return Some(PickerPickResult::Ended {});
        }
        let frame = json!({"jsonrpc":"2.0", "id":1, "method":ShellMethod::Pick.as_str(), "params":ask});
        let result = open.as_mut().and_then(|(_, shell)| {
            let mut reply = shell.turn(frame, true)?;
            serde_json::from_value(reply["result"].take()).ok()
        });
        if result != Some(PickerPickResult::Waiting {}) {
            *open = None;
        }
        result
    }

    pub(super) fn revoke(&self) {
        *self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    pub(super) fn release_abandoned(&self) {
        if let Ok(mut open) = self.open.try_lock() {
            open.take_if(|(_, shell)| shell.used.elapsed() >= ABANDONED);
        }
    }
}

fn valid(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_pdf_results_can_launch() {
        for uri in [
            "https://example.org/a.pdf",
            "file://remote/a.pdf",
            "file:///a.exe",
            "file:///a.pdf?x",
        ] {
            assert!(pdf_path(uri).is_none());
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("An invented + atlas.PDF");
        let uri = url::Url::from_file_path(&path).unwrap();
        assert_eq!(pdf_path(uri.as_str()), Some(path));
    }

    #[test]
    fn revocation_after_enqueue_blocks_dispatch_only_for_the_revoked_grant() {
        for allowed in [false, true] {
            let (send, changes) = mpsc::channel();
            send.send(json!({"sequence":1, "event":{"kind":"opened"}})).unwrap();
            drop(send);
            let changes = Changes {
                next: changes,
                _open: Arc::new(()),
            };
            let mut output = Vec::new();
            stream(&mut output, changes, "", || allowed).unwrap();
            assert_eq!(String::from_utf8(output).unwrap().contains("opened"), allowed);
        }
    }
}

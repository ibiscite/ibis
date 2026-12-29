//! The Word pane as a picker shell: each pane holds one picker session on an
//! `ibis __picker_daemon` of its own, the same way in as the desktop apps, so
//! its Cite tab shows the picker's rows, preview, keys and actions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use ibis_core::contract::picker::{PickerPickRequest, PickerPickResult};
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
        let (send, changes) = mpsc::sync_channel(64);
        let mut notify = Some(send);
        let pipe = PipeClient::observing(child.clone(), move |mut frame| {
            if frame.get("id").is_some() {
                return Some(frame);
            }
            // Only forward the pane's own view, never preferences.
            if frame["method"] == "ibis/changed" {
                let change = &mut frame["params"];
                if matches!(change["kind"].as_str(), Some("opened" | "scene" | "task"))
                    && notify.as_ref().is_some_and(|tx| tx.try_send(change.take()).is_err())
                {
                    notify = None;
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
        };
        let request = serde_json::json!({"jsonrpc":"2.0","id":0,"method":"changes/subscribe","params":{}});
        if !shell.turn(request).is_some_and(|reply| reply["result"].is_object()) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(shell)
    }

    fn turn(&mut self, frame: Value) -> Option<Value> {
        self.used = Instant::now();
        let method = frame.get("method").and_then(Value::as_str).and_then(ShellMethod::parse);
        let until = self.used + method?.deadline().duration();
        let id = frame["id"].clone();
        let reply = self.pipe.turn(frame, true, until).ok()?;
        if reply["id"] != id || reply["jsonrpc"] != "2.0" {
            return None;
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

    pub fn call(&self, params: &Value) -> Option<Value> {
        let session = params.get("session").and_then(Value::as_str).filter(|id| valid(id))?;
        let frame = params.get("frame").filter(|frame| allowed(frame))?.clone();
        let shell = self.shell(session, frame["method"] == "library/open")?;
        let started = crate::mcp::operation_start();
        let reply = shell.lock().ok()?.turn(frame);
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
                    "practice",
                ]
                .iter()
                .all(|key| p[*key].is_null())
        }
        Some(ShellMethod::Type) => true,
        Some(ShellMethod::Press) => matches!(
            p["what"]["touch"].as_str(),
            Some(
                "document-style"
                    | "pause-notice"
                    | "passage"
                    | "button"
                    | "mark"
                    | "filter"
                    | "move"
                    | "row"
                    | "backspace"
                    | "reorder"
                    | "details"
                    | "leave"
                    | "composing"
            )
        ),
        Some(ShellMethod::Done) => {
            p["outcome"]["word"].is_null()
                && (matches!(p["outcome"]["outcome"].as_str(), Some("done" | "failed"))
                    || p["outcome"]["outcome"] == "delivered"
                        && serde_json::from_value::<ibis_core::contract::picker::DeliveryEffect>(
                            p["outcome"]["effect"].clone(),
                        )
                        .is_ok_and(|effect| {
                            matches!(
                                effect,
                                ibis_core::contract::picker::DeliveryEffect::WordInserted {}
                                    | ibis_core::contract::picker::DeliveryEffect::PasteSent {}
                                    | ibis_core::contract::picker::DeliveryEffect::Stopped {}
                                    | ibis_core::contract::picker::DeliveryEffect::WriteFailed {}
                                    | ibis_core::contract::picker::DeliveryEffect::Unknown { .. }
                            )
                        }))
        }
        _ => false,
    }
}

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
            let mut reply = shell.turn(frame)?;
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
    fn pane_receipts_and_refusals_cannot_supply_native_task_results() {
        let touch = |kind| allowed(&json!({"method":"picker/press","params":{"what":{"touch":kind}}}));
        assert!(touch("pause-notice"));
        assert!(!touch("manager"));
        let answer = |outcome| allowed(&json!({"method":"picker/done","params":{"outcome":outcome}}));
        assert!(answer(json!({"outcome":"failed"})));
        assert!(!answer(json!({"outcome":"chosen","path":"private"})));
        assert!(!answer(json!({"outcome":"failed","word":{}})));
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

//! The Word pane as a picker shell: each pane holds one picker session on an
//! `ibis __picker_daemon` of its own, the same way in as the desktop apps, so
//! its Cite tab shows the picker's rows, preview, keys and actions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use ibis_core::contract::picker::DeliveryAck;
use ibis_engine::{ShellMethod, protocol::PipeClient};
use serde_json::Value;

/// Panes open at once; the one quiet longest makes way for a new one.
pub(super) const MOST: usize = 8;
/// A pane quiet this long lets its engine go; its next turn opens again.
const IDLE: Duration = Duration::from_secs(10 * 60);

struct Shell {
    child: Arc<Mutex<Child>>,
    pipe: PipeClient,
    grant: Option<Instant>,
    changes: Option<Changes>,
    used: Instant,
}

pub(super) type Changes = mpsc::Receiver<Value>;

/// Close-delimited NDJSON. No keepalives and no deadline between changes.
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
    for change in changes {
        if !allowed() {
            break;
        }
        writeln!(output, "{change}")?;
        output.flush()?;
    }
    Ok(())
}

impl Shell {
    fn start(program: &PathBuf, config: Option<&PathBuf>) -> std::io::Result<Self> {
        let mut command = Command::new(program);
        if let Some(config) = config {
            command.env("IBIS_CONFIG_DIR", config);
        }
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
                    Some("opened" | "suggestion") if change["session"].is_string() => {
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
pub(crate) struct Shells {
    program: PathBuf,
    /// Another settings folder, for tests.
    config: Option<PathBuf>,
    open: Mutex<HashMap<String, Arc<Mutex<Shell>>>>,
}

impl Shells {
    pub(crate) fn new(program: PathBuf) -> Self {
        Self {
            program,
            config: None,
            open: Mutex::new(HashMap::new()),
        }
    }

    /// `{"session", "frame"}`: a picker request, answered with its reply.
    /// `{"session", "acknowledge"}`: ends the grant turn. Held keeps the
    /// restart fence for the later Word receipt. A grant with an `editor`
    /// then answers whether the editor took it.
    /// `None` when the pane's session cannot go on; the pane opens again.
    pub(crate) fn call(&self, params: &Value) -> Option<Value> {
        let session = params.get("session").and_then(Value::as_str).filter(|id| valid(id))?;
        let (mut frame, answered) = match (params.get("frame"), params.get("acknowledge")) {
            (Some(frame), None) if frame.is_object() => (frame.clone(), true),
            (None, Some(ack)) => {
                serde_json::from_value::<DeliveryAck>(ack.clone()).ok()?;
                (ack.clone(), params.get("editor") == Some(&Value::Bool(true)))
            }
            _ => return None,
        };
        // Only an opening starts an engine: a turn for one that ended, or let
        // go while idle, is refused so the pane opens again.
        let opening = frame.get("method").and_then(Value::as_str) == Some("library/open");
        if opening && let Some(params) = frame["params"].as_object_mut() {
            let presentation = params.entry("presentation").or_insert(Value::Null);
            if presentation.is_null() {
                *presentation = serde_json::json!({"word_pane": true});
            } else if let Some(presentation) = presentation.as_object_mut() {
                presentation.insert("word_pane".into(), Value::Bool(true));
            }
        }
        // Native capabilities and write receipts stay with the owning relay.
        if matches!(frame["method"].as_str(), Some("changes/subscribe" | "write/lookup")) {
            return None;
        }
        let shell = self.shell(session, opening)?;
        let started = crate::mcp::operation_start();
        let reply = shell.lock().ok()?.turn(frame, answered);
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

    pub(super) fn follow(&self, params: &Value) -> Result<Changes, super::Refusal> {
        let changes = || {
            let session = params.get("session")?.as_str()?;
            self.shell(session, false)?.lock().ok()?.changes.take()
        };
        changes().ok_or_else(|| super::refuse(super::FORBIDDEN, "picker"))
    }

    pub(super) fn revoke(&self) {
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
        let shell = Arc::new(Mutex::new(Shell::start(&self.program, self.config.as_ref()).ok()?));
        open.insert(session.to_owned(), Arc::clone(&shell));
        Some(shell)
    }

    pub(crate) fn release_idle(&self) {
        self.lock()
            .retain(|_, shell| shell.try_lock().map_or(true, |shell| shell.used.elapsed() < IDLE));
    }
}

/// A pane's own random id: letters, digits and dashes, 16 to 64 of them.
fn valid(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The `ibis` binary this test run built beside the library.
    fn program() -> PathBuf {
        let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"),
            PathBuf::from,
        );
        target
            .join("debug")
            .join(format!("ibis{}", std::env::consts::EXE_SUFFIX))
    }

    #[test]
    fn revocation_after_enqueue_blocks_dispatch_only_for_the_revoked_grant() {
        for allowed in [false, true] {
            let (send, changes) = mpsc::channel();
            send.send(json!({"sequence":1, "event":{"kind":"opened"}})).unwrap();
            drop(send);
            let mut output = Vec::new();
            stream(&mut output, changes, "", || allowed).unwrap();
            assert_eq!(String::from_utf8(output).unwrap().contains("opened"), allowed);
        }
    }

    #[test]
    fn a_pane_holds_one_picker_session_by_its_own_id() {
        let program = program();
        assert!(program.exists(), "build the ibis binary first: {}", program.display());
        let home = tempfile::tempdir().unwrap();
        let library = home.path().join("invented.bib");
        std::fs::write(
            &library,
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n",
        )
        .unwrap();
        let mut shells = Shells::new(program);
        shells.config = Some(home.path().join("config"));
        let session = "invented-pane-0001";
        let call = |id: u64, method: &str, params: Value| {
            shells
                .call(&json!({"session":session,"frame":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}))
                .unwrap()
        };
        let opened = call(1, "library/open", json!({"app":null,"file":library,"language":"en-US"}));
        assert!(opened["result"]["state"].is_object(), "{opened}");
        for method in ["changes/subscribe", "write/lookup"] {
            assert!(
                shells
                    .call(&json!({"session":session,"frame":{"method":method,"params":{}}}))
                    .is_none()
            );
        }
        let changes = shells.follow(&json!({"session":session})).ok().unwrap();
        assert!(shells.follow(&json!({"session":session})).is_err());
        assert!(shells.follow(&json!({"session":"invented-pane-0002"})).is_err());
        if opened["result"]["libraries"][0]["condition"] == "loading" {
            let changed = changes.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(changed["event"]["opening"]["revision"], opened["result"]["revision"]);
            assert!(changed.get("session").is_none());
        }
        assert!(matches!(changes.try_recv(), Err(mpsc::TryRecvError::Empty)));
        let typed = call(2, "picker/act", json!({"intent":"type","query":"lantern"}));
        assert!(typed["result"]["screen"]["preview"]["ticket"].is_string(), "{typed}");
        assert!(shells.call(&json!({"session":"short","frame":{}})).is_none());
        // A turn for a session with no engine asks the pane to open again.
        assert!(
            shells
                .call(&json!({"session":"invented-pane-0002","frame":{"jsonrpc":"2.0","id":1,"method":"picker/act","params":{"intent":"type","query":"x"}}}))
                .is_none()
        );
        assert!(shells.call(&json!({"session":session,"acknowledge":"yes"})).is_none());
        assert_eq!(shells.lock().len(), 1);
        shells.release_idle();
        assert_eq!(shells.lock().len(), 1);
        shells.revoke();
        assert!(shells.follow(&json!({"session":session, "sequence":1})).is_err());
        assert!(
            shells
                .call(&json!({"session":session, "frame":{"method":"changes/subscribe","params":{"sequence":1}}}))
                .is_none()
        );
    }
}

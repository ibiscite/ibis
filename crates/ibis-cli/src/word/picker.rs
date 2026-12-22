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
use serde_json::{Value, json};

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

    /// A pane only operates its own picker and holds a grant for Office.
    /// The engine rechecks the highlighted item and offered row command.
    pub(crate) fn call(&self, params: &Value) -> Option<Value> {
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

// The daemon also serves desktop settings, native file writes and editors.
// A pane cannot opt into those, change its presentation, or supply a library.
fn allowed(frame: &Value) -> bool {
    let p = &frame["params"];
    match frame["method"].as_str().and_then(ShellMethod::parse) {
        Some(ShellMethod::Open) => {
            p["presentation"] == json!({"word_pane":true})
                && ["file", "editor", "site", "identity", "history_document", "app_run"]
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
                | "toggle-highlighted"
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
        Some(ShellMethod::DeliveryReceipt) => p["attempted_paste"] == false,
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
fn valid(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let config = home.path().join("config");
        let profile = config.join(ibis_engine::settings::PROFILE);
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(
            profile.join("settings.json"),
            json!({"schema_version":2,"library":{"bibtex":library}}).to_string(),
        )
        .unwrap();
        shells.config = Some(config);
        let session = "invented-pane-0001";
        let call = |id: u64, method: &str, params: Value| {
            shells
                .call(&json!({"session":session,"frame":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}))
                .unwrap()
        };
        let opened = call(
            1,
            "library/open",
            json!({"app":null,"language":"en-US","rows_first":true,"presentation":{"word_pane":true}}),
        );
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
        assert_eq!(typed["result"]["screen"]["preview_pending"], true, "{typed}");
        let cited = changes.recv_timeout(Duration::from_secs(10)).unwrap();
        let ticket = &cited["event"]["state"]["screen"]["preview"]["ticket"];
        assert!(ticket.is_string(), "{cited}");
        assert!(shells.call(&json!({"session":"short","frame":{}})).is_none());
        // A turn for a session with no engine asks the pane to open again.
        assert!(
            shells
                .call(&json!({"session":"invented-pane-0002","frame":{"jsonrpc":"2.0","id":1,"method":"picker/act","params":{"intent":"type","query":"x"}}}))
                .is_none()
        );
        assert!(shells.call(&json!({"session":session,"acknowledge":"yes"})).is_none());
        for frame in [
            json!({"method":"library/open","params":{"file":library,"language":"en-US","presentation":{"word_pane":true}}}),
            json!({"method":"settings/read","params":{}}),
            json!({"method":"picker/act","params":{"intent":"presentation","presentation":{}}}),
            json!({"method":"picker/act","params":{"intent":"undo"}}),
            json!({"method":"picker/act","params":{"intent":"save-pdf-copy"}}),
        ] {
            assert!(
                shells
                    .call(&json!({"session":session,"frame":{"jsonrpc":"2.0","id":3,
                "method":frame["method"],"params":frame["params"]}}))
                    .is_none(),
                "{frame}"
            );
        }
        let added = call(4, "picker/act", json!({"intent":"add"}));
        assert_eq!(added["result"]["citation"][0]["added"], true);
        let other = "invented-pane-0002";
        let opened = shells
            .call(&json!({"session":other,"frame":{"jsonrpc":"2.0","id":1,
            "method":"library/open","params":{"language":"en-US","resume":true,"presentation":{"word_pane":true}}}}))
            .unwrap();
        let changes = shells.follow(&json!({"session":other})).ok().unwrap();
        let state = if opened["result"]["libraries"][0]["condition"] == "loading" {
            changes.recv_timeout(Duration::from_secs(10)).unwrap()["event"]["opening"]["state"].clone()
        } else {
            opened["result"]["state"].clone()
        };
        assert_eq!(state["citation"], json!([]));
        assert_eq!(
            call(5, "picker/act", json!({"intent":"type","query":"lantern"}))["result"]["citation"][0]["added"],
            true
        );
        assert!(!profile.join("picker-draft.json").exists());
        assert_eq!(shells.lock().len(), 2);
        shells.release_idle();
        assert_eq!(shells.lock().len(), 2);
        shells.revoke();
        assert!(shells.follow(&json!({"session":session, "sequence":1})).is_err());
        assert!(
            shells
                .call(&json!({"session":session, "frame":{"method":"changes/subscribe","params":{"sequence":1}}}))
                .is_none()
        );
    }
}

//! The on-demand engine is a separate process and shares its method contract with stdio.
#![cfg(test)]

mod agreement;
mod maintenance_home;
mod private_home;
#[path = "private_home/project_ability.rs"]
mod project_ability;
use project_ability::changes_a_project;
mod readiness;
mod shell_replies;
#[cfg(target_os = "linux")]
mod stopped;
mod together;

use ibis::daemon::{Connection, Endpoint};
use ibis_engine::Method;
use ibis_engine::actions::{ActionId, Route};
use ibis_engine::protocol::{read_response_frame, write_frame};
use ibis_engine::test_support::choose_delivery;
use readiness::{READINESS_TIMEOUT, wait_for};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const IBIS: &str = env!("CARGO_BIN_EXE_ibis");
/// The settings every native picker reads and writes.
const PICKER_PROFILE: &str = ibis_engine::settings::PROFILE;

// Key checks happen before Word is contacted, including with a missing import.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn word_checks_ibis_keys_even_when_the_import_file_is_gone() {
    let home = Home::new();
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    let settings = json!({"schema_version":2,"library":{"bibtex":profile.join("missing.bib")}});
    std::fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    let output = home
        .command()
        .args(["--json", "word", "insert", "absentkey"])
        .output()
        .unwrap();
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["error"]["code"], "not-found", "{reply}");
}

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(private_home::private_home(Path::new(env!("CARGO_TARGET_TMPDIR"))));
        let root = home.0.path();
        let mark = ibis_engine::test_support::mark_test_profile;
        mark(&home.config()).unwrap();
        if cfg!(target_os = "macos") {
            mark(&root.join("Library/Caches")).unwrap();
        } else if cfg!(windows) {
            mark(&root.join("cache")).unwrap();
        } else {
            mark(&root.join(".cache")).unwrap();
            mark(&root.join("data")).unwrap();
        }
        home
    }

    fn command(&self) -> Command {
        self.program(Path::new(IBIS))
    }

    fn program(&self, program: &Path) -> Command {
        let root = self.0.path();
        let mut command = Command::new(program);
        command
            .env_remove("IBIS_CONFIG_DIR")
            .env("HOME", root)
            // Windows finds no folder of its own in here: Ibis uses the two below.
            .env("USERPROFILE", root)
            .env("APPDATA", root.join("config"))
            .env("LOCALAPPDATA", root.join("cache"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_CACHE_HOME", root.join(".cache"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_RUNTIME_DIR", root)
            // A test home never reaches a real server.
            .env("IBIS_TEST_PROFILE", "1")
            .stdin(Stdio::null());
        command
    }

    fn config(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.0.path().join("Library/Application Support")
        } else {
            self.0.path().join("config")
        }
    }

    fn endpoint(&self) -> Endpoint {
        let root = if cfg!(target_os = "linux") {
            Some(self.0.path().to_path_buf())
        } else if cfg!(windows) {
            Some(self.0.path().join("cache"))
        } else {
            None
        };
        Endpoint::new(&self.config(), Path::new(IBIS), root.as_deref()).unwrap()
    }

    #[cfg(unix)]
    fn socket_path(&self) -> PathBuf {
        let name = format!(
            "{}.sock",
            Endpoint::namespace(&self.config(), &Endpoint::installation(Path::new(IBIS)))
        );
        if cfg!(target_os = "linux") {
            return self.0.path().join("ibis").join(name);
        }
        let dir = format!("ibis-{}", nix::unistd::geteuid());
        let socket = std::env::temp_dir().join(&dir).join(&name);
        if nix::sys::socket::UnixAddr::new(&socket).is_ok() {
            socket
        } else {
            Path::new("/tmp").join(dir).join(name)
        }
    }

    #[track_caller]
    fn connect(&self, program: &Path) -> Connection {
        let endpoint = self.endpoint();
        wait_for("the daemon socket to accept a connection", READINESS_TIMEOUT, || {
            endpoint.connect(program)
        })
        .unwrap()
    }

    fn daemon(&self) -> Process {
        let daemon = Process(spawn_copy(self.command().arg("daemon")));
        self.connect(Path::new(IBIS));
        daemon
    }

    fn library(&self) -> PathBuf {
        let path = self.0.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n",
        )
        .unwrap();
        path
    }

    /// An older build beside the program, as an update in place leaves it.
    fn older_build(&self) -> PathBuf {
        let name = self.0.path().file_name().unwrap().to_string_lossy();
        let older = Path::new(IBIS).with_file_name(format!("older-ibis-{name}.exe"));
        std::fs::copy(IBIS, &older).unwrap();
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.access_mode(0x100); // FILE_WRITE_ATTRIBUTES, with no data write access
        }
        options
            .open(&older)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100))
            .unwrap();
        // The system checks a new program on its first launch, which can take
        // seconds under load; do it here, before the timed daemon start.
        let checked = spawn_copy(self.program(&older).arg("--version").stdout(Stdio::null()))
            .wait()
            .unwrap();
        assert!(checked.success());
        older
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let name = self.0.path().file_name().unwrap().to_string_lossy().into_owned();
        let _ = std::fs::remove_file(Path::new(IBIS).with_file_name(format!("older-ibis-{name}.exe")));
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn rpc(connection: &mut Connection, method: Method, params: &Value) -> Value {
    connection
        .send(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
        .unwrap();
    loop {
        let response = connection.receive().unwrap();
        if response["id"] == 1 {
            return response;
        }
    }
}

fn request(writer: &mut impl Write, method: Method, params: &Value) {
    write_frame(writer, &json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap();
}

fn search(child: Child) -> Value {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["data"].clone()
}

fn search_cli(home: &Home, path: &Path) -> Child {
    home.command()
        .args(["search", "lantern", "--json", "--file"])
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn daemon_search_reads_a_fresh_pdf() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, "@book{vale,title={Imaginary coast},file={:birds.pdf:PDF}}").unwrap();
    let pdf = ibis_sources::pdf::invented::invented_pdf(&["A cobalt lantern."], None);
    std::fs::write(home.0.path().join("birds.pdf"), pdf).unwrap();
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    let connection = home.connect(Path::new(IBIS));
    let answer = search(search_cli(&home, &library));
    assert_eq!(answer["hits"].as_array().unwrap().len(), 1, "{answer}");
    // The publication is still warm when the next CLI command reaches
    // the daemon. The old passage must not survive a file replacement.
    let birds = home.0.path().join("birds.pdf");
    let original = birds.metadata().unwrap();
    let replacement = ibis_sources::pdf::invented::invented_pdf(&["A winter glacier."], None);
    assert_eq!(original.len(), replacement.len() as u64);
    std::fs::write(&birds, replacement).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&birds)
        .unwrap()
        .set_modified(original.modified().unwrap())
        .unwrap();
    let changed = search(search_cli(&home, &library));
    assert!(changed["hits"].as_array().unwrap().is_empty(), "{changed}");
    assert!(!changed.to_string().contains("cobalt"), "{changed}");
    assert_eq!(home.connect(Path::new(IBIS)).status().pid, connection.status().pid);
    assert_eq!(home.connect(Path::new(IBIS)).status().library_loads, 1);
}

#[test]
fn a_daemon_at_capacity_refuses_the_connection_and_the_cli_runs_locally() {
    let home = Home::new();
    let path = home.library();
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    let mut held = (0..32).map(|_| home.connect(Path::new(IBIS))).collect::<Vec<_>>();
    let busy = home.endpoint().connect(Path::new(IBIS)).err().unwrap();
    assert_eq!(busy.kind(), std::io::ErrorKind::ResourceBusy);
    assert_eq!(search(search_cli(&home, &path))["hits"].as_array().unwrap().len(), 1);
    drop(held.pop());
    let available = home.connect(Path::new(IBIS));
    assert_eq!(available.status().pid, held[0].status().pid);
    assert_eq!(available.status().library_loads, 0);
}

/// Every open chat of an AI app keeps a connection for as long as it lasts.
#[test]
fn many_ai_chats_leave_room_for_the_picker() {
    let home = Home::new();
    let library = home.library();
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    drop(home.connect(Path::new(IBIS)));
    let mut chats = Vec::new();
    for _ in 0..33 {
        let mut chat = Process(
            home.command()
                .args(["mcp", "--file"])
                .arg(&library)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let hello = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18",
            "capabilities":{},"clientInfo":{"name":"invented","version":"1"}}});
        writeln!(chat.0.stdin.as_mut().unwrap(), "{hello}").unwrap();
        let mut reply = String::new();
        BufReader::new(chat.0.stdout.as_mut().unwrap())
            .read_line(&mut reply)
            .unwrap();
        assert!(reply.contains("serverInfo"), "{reply}");
        chats.push(chat);
    }
    assert!(home.endpoint().picker().is_ok());
}

#[cfg(unix)]
#[test]
fn a_listening_daemon_in_transition_is_not_replaced_at_the_connection_deadline() {
    use std::os::unix::{fs::MetadataExt, net::UnixListener};

    let home = Home::new();
    let path = home.library();
    // Prepare the private runtime. An unresponsive listener with no lease
    // simulates the window where the socket and the lease disagree.
    assert!(home.endpoint().connect(Path::new(IBIS)).is_err());
    let socket = home.socket_path();
    let listener = UnixListener::bind(&socket).unwrap();
    let inode = std::fs::metadata(&socket).unwrap().ino();
    let started = std::time::Instant::now();
    let output = search(search_cli(&home, &path));
    let after = std::fs::metadata(&socket).unwrap().ino();
    drop(listener);
    std::fs::remove_file(socket).unwrap();
    assert_eq!(after, inode, "the client must not replace a listening socket");
    assert_eq!(output["hits"].as_array().unwrap().len(), 1);
    assert!(started.elapsed() < Duration::from_secs(12));
}

#[test]
fn the_daemon_does_not_use_the_first_clients_working_directory() {
    let home = Home::new();
    let path = home.library();
    let name = path.file_name().unwrap();
    let search_from_library_folder = home
        .command()
        .current_dir(path.parent().unwrap())
        .args(["search", "lantern", "--json", "--file"])
        .arg(name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert_eq!(search(search_from_library_folder)["hits"].as_array().unwrap().len(), 1);
    let mut daemon = home.connect(Path::new(IBIS));
    let relative = rpc(
        &mut daemon,
        Method::Libraries,
        &json!({"action":"open-file","path":Path::new(name)}),
    );
    assert_eq!(relative["error"]["data"]["reason"], "missing-file", "{relative}");
    let absolute = rpc(
        &mut daemon,
        Method::Libraries,
        &json!({"action":"open-file","path":path}),
    );
    assert_eq!(absolute["result"]["libraries"][0]["objects"], 1);
}

#[cfg(windows)]
#[test]
fn a_single_windows_sharing_violation_keeps_the_last_successful_library_check() {
    use std::os::windows::fs::OpenOptionsExt;
    let home = Home::new();
    let path = home.library();
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    let mut daemon = home.connect(Path::new(IBIS));
    let opened = rpc(
        &mut daemon,
        Method::Libraries,
        &json!({"action":"open-file","path":path}),
    );
    assert_eq!(opened["result"]["libraries"][0]["objects"], 1);
    let locked = std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
    // The first watch check starts after 250 ms and retries sharing violations
    // for 100 ms. Release before the independent recheck.
    std::thread::sleep(Duration::from_millis(425));
    let while_locked = rpc(&mut daemon, Method::Libraries, &Value::Null);
    drop(locked);
    assert_eq!(
        while_locked["result"]["source_health"]["status"], "ok",
        "{while_locked}"
    );
}

fn linked_call(link: &ibis_link::Link, id: u64, method: &str, params: Value) -> Value {
    let frame = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
    let bytes = link.send(&serde_json::to_vec(&frame).unwrap()).unwrap();
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(reply["id"], id);
    reply
}

#[cfg(unix)]
#[test]
fn link_refuses_a_runtime_another_user_can_replace() {
    use nix::unistd::Uid;
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        ibis_link::transport::same_user(Uid::from_raw(501), Uid::from_raw(502))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let home = Home::new();
    let root = tempfile::tempdir_in("/tmp").unwrap();
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o777)).unwrap();
    let endpoint = Endpoint::new(&home.config(), Path::new(IBIS), Some(root.path())).unwrap();
    assert_eq!(
        endpoint.picker().err().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(endpoint.lease().unwrap().is_some());
}

fn picker_peer(listener: &mut ibis_link::transport::Listener) -> ibis_link::transport::Framed {
    use ibis_link::transport::{Framed, Status, Welcome};
    let stream = listener.accept(READINESS_TIMEOUT).unwrap().unwrap();
    let mut peer = Framed::new(stream).unwrap();
    let hello: Value = peer
        .request_by(std::time::Instant::now() + READINESS_TIMEOUT)
        .unwrap()
        .unwrap();
    assert_eq!(hello["mode"], "picker");
    peer.send(&Welcome::Ready(Status {
        pid: std::process::id(),
        library_loads: 0,
        cli_connections: 0,
        mcp_sessions: 0,
    }))
    .unwrap();
    peer.session().unwrap();
    peer
}

// The parent kills this engine after it has read the whole turn but before it answers.
#[test]
#[ignore = "child of link_never_replays_an_unanswered_turn"]
fn hold_picker_reply() {
    let folder = PathBuf::from(std::env::var_os("IBIS_TEST_PEER").unwrap());
    let endpoint = Endpoint::for_program(Path::new(IBIS), None, false).unwrap();
    endpoint.prepare().unwrap();
    let mut listener = endpoint.listen().unwrap();
    std::fs::write(folder.join("ready"), []).unwrap();
    let mut peer = picker_peer(&mut listener);
    let turn: Value = peer
        .request_by(std::time::Instant::now() + READINESS_TIMEOUT)
        .unwrap()
        .unwrap();
    std::fs::write(folder.join("received"), turn.to_string()).unwrap();
    std::thread::sleep(READINESS_TIMEOUT);
}

#[test]
fn link_never_replays_an_unanswered_turn() {
    for method in ["picker/press", "picker/done"] {
        let home = Home::new();
        let folder = home.0.path();
        let mut peer = Process(spawn_copy(
            home.program(&std::env::current_exe().unwrap())
                .env("IBIS_TEST_PEER", folder)
                .args(["--ignored", "--exact", "hold_picker_reply"])
                .stdout(Stdio::null()),
        ));
        wait_for("the test peer", READINESS_TIMEOUT, || {
            std::fs::metadata(folder.join("ready"))
        })
        .unwrap();
        let endpoint = home.endpoint();
        let link = endpoint.picker().unwrap();
        let request = json!({"jsonrpc":"2.0","id":7,"method":method,"params":{}});
        std::thread::scope(|scope| {
            let send = scope.spawn(|| link.send(&serde_json::to_vec(&request).unwrap()));
            let received = wait_for("a complete request", READINESS_TIMEOUT, || {
                let text = std::fs::read(folder.join("received")).unwrap_or_default();
                serde_json::from_slice::<Value>(&text)
            })
            .unwrap();
            assert_eq!(received, request);
            peer.0.kill().unwrap();
            peer.0.wait().unwrap();
            assert!(send.join().unwrap().is_err());
        });
        assert!(!link.is_open());
        let mut listener = endpoint.listen().unwrap();
        let replacement = std::thread::spawn(move || {
            let mut peer = picker_peer(&mut listener);
            let first: Value = peer
                .request_by(std::time::Instant::now() + READINESS_TIMEOUT)
                .unwrap()
                .unwrap();
            assert_eq!(first["method"], "changes/subscribe");
            peer.send(&json!({"jsonrpc":"2.0","id":first["id"],"result":{}}))
                .unwrap();
            // Closed at once, it could take its own reply with it.
            peer
        });
        let fresh = endpoint.picker().unwrap();
        linked_call(&fresh, 1, "changes/subscribe", json!({}));
        drop(replacement.join().unwrap());
    }
}

#[test]
fn link_stalled_after_hello_ends_at_the_turn_deadline() {
    stalled_turn(false);
}

#[test]
fn link_quit_interrupts_a_stalled_turn_within_five_seconds() {
    stalled_turn(true);
}

fn stalled_turn(quit: bool) {
    let home = Home::new();
    let endpoint = home.endpoint();
    endpoint.prepare().unwrap();
    let mut listener = endpoint.listen().unwrap();
    let (stalled, waiting) = std::sync::mpsc::channel();
    let peer = std::thread::spawn(move || {
        let mut peer = picker_peer(&mut listener);
        let message: Value = peer
            .request_by(std::time::Instant::now() + READINESS_TIMEOUT)
            .unwrap()
            .unwrap();
        assert_eq!(message["id"], 7);
        peer.writer.write_all(b"Content-Length: 200\r\n").unwrap();
        stalled.send(()).unwrap();
        peer.reader.get_mut().set_read_timeout(Some(READINESS_TIMEOUT)).unwrap();
        assert_eq!(peer.reader.read(&mut [0]).unwrap(), 0);
    });
    let link = endpoint.picker().unwrap();
    std::thread::scope(|scope| {
        let start = std::time::Instant::now();
        let turn = scope.spawn(|| link.send(br#"{"jsonrpc":"2.0","id":7,"method":"changes/subscribe","params":{}}"#));
        waiting.recv_timeout(READINESS_TIMEOUT).unwrap();
        if quit {
            let closing = std::time::Instant::now();
            link.close();
            assert!(turn.join().unwrap().is_err());
            assert!(closing.elapsed() < Duration::from_secs(5));
        } else {
            let error = turn.join().unwrap().unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
            assert!(start.elapsed() < ibis_link::Deadline::Read.duration() + Duration::from_secs(2));
        }
        assert!(!link.is_open());
    });
    // Windows lets go of the pipe only here.
    link.close();
    peer.join().unwrap();
}

#[cfg(unix)]
#[test]
fn link_without_a_runtime_shares_one_private_engine_and_releases_it() {
    let home = Home::new();
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let missing = root.path().join("missing");
    let endpoint = Endpoint::new(&home.config(), Path::new(IBIS), Some(&missing)).unwrap();
    let first = endpoint.picker().unwrap();
    let second = endpoint.picker().unwrap();
    assert!(first.is_private() && second.is_private());
    assert!(endpoint.lease().unwrap().is_none());
    #[cfg(target_os = "linux")]
    {
        let command = home
            .command()
            .env_remove("XDG_RUNTIME_DIR")
            .args(["search", "lantern", "--json", "--file"])
            .arg(home.library())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        assert_eq!(search(command)["hits"].as_array().unwrap().len(), 1);
        let private = Endpoint::for_program(Path::new(IBIS), Some(&home.config()), true).unwrap();
        assert_eq!(private.connect(Path::new(IBIS)).unwrap().status().cli_connections, 1);
    }
    first.close();
    assert!(linked_call(&second, 1, "changes/subscribe", json!({}))["result"].is_object());
    second.close();
    wait_for(
        "the last private session to release the engine",
        READINESS_TIMEOUT,
        || endpoint.lease().unwrap().ok_or("still running"),
    )
    .map(drop)
    .unwrap();
}

#[test]
fn link_lost_before_receipt_never_replays_a_delivery_on_the_replacement() {
    use ibis_link::Frame;
    let home = Home::new();
    let mut daemon = Process(home.command().arg("daemon").spawn().unwrap());
    drop(home.connect(Path::new(IBIS)));
    let endpoint = home.endpoint();
    let link = endpoint.picker().unwrap();
    let (publish, events) = std::sync::mpsc::channel();
    link.on_frame(move |frame| {
        if let Frame::Change(bytes) = frame {
            let mut event: Value = serde_json::from_slice(bytes).unwrap();
            let _ = publish.send(event["params"].take());
        }
    })
    .unwrap();
    let next = |kind: &str| loop {
        let event = events.recv_timeout(READINESS_TIMEOUT).unwrap();
        if event["kind"] == kind {
            break event;
        }
    };
    linked_call(&link, 1, "changes/subscribe", json!({}));
    let opened = linked_call(
        &link,
        2,
        "library/open",
        json!({"language":"en-US","file":home.library()}),
    );
    let open = &opened["result"];
    if open["libraries"][0]["condition"] == "loading" {
        next("opened");
    }
    linked_call(
        &link,
        3,
        "picker/typed",
        json!({"opening":open["revision"],"number":1,"text":"lantern"}),
    );
    let scene = loop {
        let scene = next("scene")["scene"].take();
        if scene["field"]["typed"] == 1 && scene["main"].is_string() {
            break scene;
        }
    };
    linked_call(&link, 4, "picker/press", press_button(&scene, "copy"));
    let task = next("task")["task"].take();
    assert_eq!(task["task"]["delivery"]["action"], "copy");
    let lookup = |client: &ibis_link::Link| {
        let reply = linked_call(client, 8, "write/lookup", json!({"operation":task["id"]}));
        let outcome = &reply["result"]["outcome"];
        assert_eq!(outcome["operation"], task["id"], "{reply}");
        assert_eq!(outcome["status"], "unknown", "{reply}");
    };
    lookup(&endpoint.picker().unwrap());
    daemon.0.kill().unwrap();
    daemon.0.wait().unwrap();
    let done = json!({"jsonrpc":"2.0","id":5,"method":"picker/done","params":receipt(&task,"copied")});
    assert!(link.send(&serde_json::to_vec(&done).unwrap()).is_err());
    link.close();
    let fresh = endpoint.picker().unwrap();
    assert!(!fresh.is_private());
    let (tasks, repeated) = std::sync::mpsc::channel();
    fresh
        .on_frame(move |frame| {
            if let Frame::Change(bytes) = frame
                && serde_json::from_slice::<Value>(bytes).unwrap()["params"]["kind"] == "task"
            {
                tasks.send(()).unwrap();
            }
        })
        .unwrap();
    assert!(linked_call(&fresh, 6, "changes/subscribe", json!({}))["result"].is_object());
    lookup(&fresh);
    // An old scene cannot issue a second grant on the new session.
    assert!(linked_call(&fresh, 4, "picker/press", press_button(&scene, "copy"))["error"].is_object());
    fresh.close();
    assert!(repeated.try_iter().next().is_none());
    assert!(events.try_iter().all(|event| event["kind"] != "task"));
}

#[test]
fn link_drains_the_older_build_and_starts_one_replacement() {
    let home = Home::new();
    let path = home.library();
    let older = home.older_build();
    let mut process = Process(spawn_copy(home.program(&older).arg("daemon")));
    let connection = home.connect(&older);
    assert_eq!(connection.status().pid, process.0.id());
    let replacement = home.endpoint().picker().unwrap();
    assert!(!replacement.is_private());
    assert!(linked_call(&replacement, 1, "changes/subscribe", json!({}))["result"].is_object());
    let found = search(search_cli(&home, &path));
    assert!(!found["hits"].as_array().unwrap().is_empty());
    let new = home.connect(Path::new(IBIS));
    assert_ne!(new.status().pid, process.0.id());
    assert_eq!(new.status().library_loads, 1);
    assert!(process.0.try_wait().unwrap().unwrap().success());
}

fn spawn_copy(command: &mut Command) -> Child {
    wait_for("the copied build to be executable", READINESS_TIMEOUT, || {
        match command.spawn() {
            Ok(child) => Ok(child),
            // A simultaneous fork can still hold the fd from copying the binary.
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => Err(error),
            Err(error) => panic!("couldn’t run the copied build: {error}"),
        }
    })
    .unwrap()
}

#[test]
fn a_connected_mcp_client_recovers_its_session_after_a_crash() {
    check_mcp_reconnect(false);
}

#[test]
fn an_older_mcp_and_cli_keep_working_after_a_newer_client_replaces_the_daemon() {
    check_mcp_reconnect(true);
}

#[test]
fn local_mcp_stdio_replay() {
    mcp_stdio_replay(true);
}

#[test]
fn daemon_mcp_stdio_replay() {
    mcp_stdio_replay(false);
}

#[test]
fn a_saved_evidence_row_opens_after_the_assistant_and_the_daemon_have_gone() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = Home::new();
    let library = home.0.path().join("atlas.bib");
    let pdf = home.0.path().join("atlas.pdf");
    std::fs::write(&library, "@book{atlas,title={Invented atlas},file={atlas.pdf}}").unwrap();
    let pages = ["Cover", "The tank held 30 litres.\nThe level fell 30 percent."];
    std::fs::write(&pdf, ibis_sources::pdf::invented::invented_pdf(&pages, None)).unwrap();
    let row = {
        let _daemon = Process(spawn_copy(home.command().arg("daemon")));
        let mut connection = home.connect(Path::new(IBIS));
        rpc(
            &mut connection,
            Method::Libraries,
            &json!({"action":"open-file","path":library}),
        );
        let item = json!({"item":{"by":"key","value":"atlas"}});
        let listed = rpc(&mut connection, Method::Outline, &item);
        let attachment = &listed["result"]["attachments"][0]["id"];
        let quote = json!({"attachment":attachment,"quote":"The level fell 30 percent.","pdf_page":2});
        let quoted = rpc(&mut connection, Method::Quote, &quote);
        assert_eq!(quoted["result"]["pdf_page"], 2, "{quoted}");
        quote.to_string()
    };

    let _daemon = Process(spawn_copy(home.command().arg("daemon")));
    drop(home.connect(Path::new(IBIS)));
    let mut reader = Linked::open(&home).unwrap();
    reader.call("settings/change", json!({"operation":"choose-file","file":library}));
    reader.call("library/open", json!({"language":"en-US"}));
    reader.call("changes/subscribe", json!({}));
    let settings = home.config().join(PICKER_PROFILE).join("settings.json");
    let saved: Value = serde_json::from_str(&row).unwrap();
    let issue = || {
        let row = ibis_engine::preview::EvidenceRow::choose(&saved, None).unwrap();
        let library = Some(library.to_str().unwrap().to_owned());
        ibis_engine::preview::EvidenceTicket::issue(&settings, row, library).unwrap()
    };
    let target = |ticket: &ibis_engine::preview::EvidenceTicket| json!({"kind":"quote","offer":ticket.offer()});
    let mut open = |target: Value| {
        let started = reader.call("preview/open", json!({"target":target}));
        let opened = desktop_event(&mut reader, "preview");
        assert_eq!(opened["job"], started["job"]);
        opened["reply"].clone()
    };
    let used = issue();
    let opened = open(target(&used));
    assert_eq!(opened["kind"], "open", "{opened}");
    let anchor = &opened["value"]["anchor"];
    assert_eq!(anchor["place"]["page"], 2);
    assert_eq!(anchor["hit"]["snippet"], "The level fell 30 percent.");
    assert!(used.claimed_within(Duration::ZERO));

    // The picker already has this library loaded. Without --file the
    // Reader must still read the current selection again, even before the
    // picker's file watcher has published an edit.
    let selected = || {
        let row = ibis_engine::preview::EvidenceRow::choose(&saved, None).unwrap();
        ibis_engine::preview::EvidenceTicket::issue(&settings, row, None).unwrap()
    };
    let current = open(target(&selected()));
    assert_eq!(current["kind"], "open", "{current}");
    let original = std::fs::read(&library).unwrap();
    std::fs::write(&library, "@book{other,title={Another book}}").unwrap();
    let missing = open(target(&selected()));
    assert_eq!(missing["kind"], "failure", "{missing}");
    assert_eq!(missing["retry"], false);
    std::fs::write(&library, original).unwrap();

    // The same words in place of a citation key are only an unknown key.
    let unknown = open(json!({"kind":"key","key":row}));
    assert_eq!(unknown["kind"], "failure", "{unknown}");
    assert!(!unknown["message"].as_str().unwrap().contains("no longer matches"));

    std::fs::write(
        &pdf,
        ibis_sources::pdf::invented::invented_pdf(&["New cover", pages[1]], None),
    )
    .unwrap();
    let refused = open(target(&issue()));
    assert_eq!(refused["kind"], "failure", "{refused}");
    assert_eq!(refused["retry"], false);
    assert!(refused["message"].as_str().unwrap().contains("no longer matches"));

    let ticket = issue();
    for request in [
        json!({"target":target(&used)}),
        json!({"target":target(&ticket),"printed":"2"}),
        json!({"target":target(&ticket),"words":"30"}),
        json!({"target":target(&ticket),"library_file":library}),
    ] {
        let refused = reader.reply("preview/open", request);
        assert!(refused.get("error").is_some(), "{refused}");
        assert!(!refused.to_string().contains("30 percent"));
    }
    drop(ticket);
    let folder = settings.with_file_name("evidence-tickets");
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    reader.link.close();
}

#[test]
fn the_evidence_command_never_puts_the_words_on_a_command_line() {
    let home = Home::new();
    let root = home.0.path();
    let rows = root.join("rows.json");
    std::fs::write(
        &rows,
        json!({"attachment":"att:a.0.0","pdf_page":2,"quote":"Invented brass lantern"}).to_string(),
    )
    .unwrap();
    let folder = home.config().join(PICKER_PROFILE).join("evidence-tickets");
    let left = || std::fs::read_dir(&folder).map_or(0, |files| files.flatten().count());
    let run = |app: &Path| {
        let mut command = home.command();
        command.args(["preview", "--evidence"]).arg(&rows).arg("--app").arg(app);
        command.output().unwrap()
    };
    // Without an app to open it, the ticket goes again.
    let missing = run(&root.join("no-such-app"));
    assert!(!missing.status.success());
    assert!(!String::from_utf8_lossy(&missing.stderr).contains("lantern"));
    assert_eq!(left(), 0);

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let (app, given) = (root.join("invented-app"), root.join("given"));
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nrm '{}'/*\n",
            given.display(),
            folder.display()
        );
        std::fs::write(&app, script).unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o700)).unwrap();
        let opened = run(&app);
        assert!(opened.status.success(), "{opened:?}");
        assert!(!String::from_utf8_lossy(&opened.stdout).contains("lantern"));
        let given = std::fs::read_to_string(given).unwrap();
        let given: Vec<_> = given.lines().collect();
        assert!(matches!(given[..], ["--evidence", ticket] if ticket.len() == "evidence-".len() + 32));
        assert_eq!(left(), 0);
    }
}

fn mcp_stdio_replay(local: bool) {
    let home = Home::new();
    let library = home.library();
    let settings = home.config().join(PICKER_PROFILE).join("settings.json");
    let store = ibis_engine::write::Proposals::beside(&settings);
    std::fs::create_dir_all(store.dir()).unwrap();
    // Replace an existing settings file. Creating it during a permission
    // read can deliberately fail closed before the adding grant is checked.
    std::fs::write(&settings, r#"{"schema_version":2}"#).unwrap();
    // Linux without a runtime directory serves in process. Elsewhere an
    // older client cannot replace the current daemon and falls back locally.
    let standalone = local && cfg!(target_os = "linux");
    let daemon = (!standalone).then(|| Process(spawn_copy(home.command().arg("daemon"))));
    let status = || home.connect(Path::new(IBIS)).status().mcp_sessions;
    if daemon.is_some() {
        assert_eq!(status(), 0);
    }
    let older = (local && !standalone).then(|| home.older_build());
    let mut command = home.program(older.as_deref().unwrap_or(Path::new(IBIS)));
    if standalone {
        command.env_remove("XDG_RUNTIME_DIR");
    }
    let mut client = Process(spawn_copy(
        command
            .args(["mcp", "--settings-client", "codex", "--file"])
            .arg(&library)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    ));
    let mut input = client.0.stdin.take().unwrap();
    let (reader, replies) = mcp_replies(client.0.stdout.take().unwrap());
    let next = || replies.recv_timeout(READINESS_TIMEOUT).unwrap();
    writeln!(input, "{{").unwrap();
    writeln!(input, r#"{{"jsonrpc":"2.0","id":0,"id":1,"method":"ping"}}"#).unwrap();
    writeln!(input, "{}", "x".repeat(ibis_engine::protocol::MAX_REQUEST_BYTES + 10)).unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"invented","version":"1"}
        }})
    )
    .unwrap();
    for code in [-32700, -32700, -32600] {
        let reply = next();
        assert_eq!(reply["id"], Value::Null);
        assert_eq!(reply["error"]["code"], code, "{reply}");
    }
    assert_eq!(next()["result"]["protocolVersion"], "2025-11-25");
    if daemon.is_some() {
        assert_eq!(status(), u64::from(!local));
    }

    // Hold the journal writer until the inline ping proves stdin has
    // processed the entire queue. No dependency on formatter speed.
    let lock = std::fs::File::create(store.dir().join(".lock")).unwrap();
    lock.lock().unwrap();
    let call = |id, name, arguments| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{ "name":name, "arguments":arguments }});
    let add = |id| {
        call(
            id,
            "add_reference",
            json!({"fields":{"type":"book","title":"Invented skies"}}),
        )
    };
    let search = call("reuse", "search", json!({"query":"lantern"}));
    for message in [
        add("first"),
        add("first"),
        json!({"jsonrpc":"2.0","id":"first","method":"ping"}),
        add("reuse"),
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"reuse"}}),
        search,
        add("last"),
        json!({"jsonrpc":"2.0","id":"ready","method":"ping"}),
    ] {
        writeln!(input, "{message}").unwrap();
    }
    for _ in 0..2 {
        let duplicate = next();
        assert_eq!(duplicate["id"], "first");
        assert_eq!(duplicate["error"]["code"], -32600, "{duplicate}");
    }
    assert_eq!(next()["id"], "ready");
    // In one step, as Ibis saves it: half a file would pause the app.
    let changed = settings.with_extension("new");
    std::fs::write(
        &changed,
        r#"{"schema_version":2,"ai_grants":{"codex":{"adding_denied":true}}}"#,
    )
    .unwrap();
    std::fs::rename(&changed, &settings).unwrap();
    drop(lock);
    drop(input);
    for id in ["first", "reuse", "last"] {
        let reply = next();
        assert_eq!(reply["id"], id, "{reply}");
        let data = &reply["result"]["structuredContent"];
        if id == "reuse" {
            assert_eq!(data["hits"][0]["title"], "Invented Lantern", "{reply}");
        } else {
            assert_eq!(data["error"]["code"], "adding-disabled", "{reply}");
        }
    }
    assert!(client.0.wait().unwrap().success());
    reader.join().unwrap();
    assert!(replies.try_recv().is_err());
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn a_warm_mcp_session_follows_the_app_library() {
    check_mcp_app_library(false);
}

#[test]
fn a_local_mcp_session_follows_the_app_library() {
    check_mcp_app_library(true);
}

fn check_mcp_app_library(local: bool) {
    let home = Home::new();
    let config = home.config();
    let settings = config.join(PICKER_PROFILE).join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let select = |path: &Path| {
        std::fs::write(
            &settings,
            json!({"schema_version":2,"library":{"bibtex":path}}).to_string(),
        )
        .unwrap();
    };
    select(&fixtures.join("manuscripts/lanterns.bib"));

    let _daemon = Process(spawn_copy(home.command().env("IBIS_CONFIG_DIR", &config).arg("daemon")));
    let status = || home.connect(Path::new(IBIS)).status().mcp_sessions;
    assert_eq!(status(), 0);
    // An older client cannot take over a newer daemon and serves in-process.
    let older = local.then(|| home.older_build());
    let program = older.as_deref().unwrap_or(Path::new(IBIS));
    let command = || {
        let mut command = home.program(program);
        command
            .env("IBIS_CONFIG_DIR", &config)
            .args(["mcp", "--app-libraries", "--settings-client", "claude-code"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        command
    };
    let mut client = Process(spawn_copy(&mut command()));
    let mut input = client.0.stdin.take().unwrap();
    let (reader, replies) = mcp_replies(client.0.stdout.take().unwrap());
    let mut call = |id, method, params| {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let reply = replies.recv_timeout(READINESS_TIMEOUT).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].clone()
    };
    assert!(call(1, "initialize", json!({
        "protocolVersion":ibis::mcp::INITIALIZE_VERSIONS[0],"capabilities":{},"clientInfo":{"name":"invented","version":"1"}
    }))["serverInfo"].is_object());
    let search = || json!({"name":"search","arguments":{"query":"cloud"}});
    let assert_hit = |result: Value, expected| {
        let hits = result["structuredContent"]["hits"]
            .as_array()
            .unwrap_or_else(|| panic!("{result}"));
        assert_eq!(hits.len(), 1, "{result}");
        assert_eq!(hits[0]["title"], expected);
    };
    assert_hit(call(2, "tools/call", search()), "An Invented Cloud Survey");
    assert_eq!(status(), u64::from(!local));

    let same_choice = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, format!("{same_choice}\n")).unwrap();
    assert_hit(call(3, "tools/call", search()), "An Invented Cloud Survey");
    assert_eq!(status(), u64::from(!local));

    select(&fixtures.join("website/sample.bib"));
    assert_hit(call(4, "tools/call", search()), "Clockwork clouds");
    assert_eq!(status(), 2 * u64::from(!local));

    let missing = home.0.path().join("unavailable-library.bib");
    select(&missing);
    let failed = call(5, "tools/call", search());
    assert_eq!(failed["isError"], true, "{failed}");
    assert!(failed["structuredContent"].get("hits").is_none(), "{failed}");
    assert_eq!(status(), 3 * u64::from(!local));

    let mut fresh = Process(spawn_copy(&mut command()));
    let mut params = search();
    params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
        "io.modelcontextprotocol/clientCapabilities":{}});
    writeln!(
        fresh.0.stdin.take().unwrap(),
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params})
    )
    .unwrap();
    let (fresh_reader, fresh_replies) = mcp_replies(fresh.0.stdout.take().unwrap());
    let fresh_reply = fresh_replies.recv_timeout(READINESS_TIMEOUT).unwrap();
    assert_eq!(failed["structuredContent"], fresh_reply["result"]["structuredContent"]);
    assert_eq!(failed["content"], fresh_reply["result"]["content"]);
    assert!(fresh.0.wait().unwrap().success());
    fresh_reader.join().unwrap();

    std::fs::copy(fixtures.join("website/sample.bib"), missing).unwrap();
    assert_hit(call(6, "tools/call", search()), "Clockwork clouds");
    drop(input);
    assert!(client.0.wait().unwrap().success());
    reader.join().unwrap();
}

#[test]
fn a_served_connection_follows_the_app_library() {
    let home = Home::new();
    let config = home.config();
    let settings = config.join(PICKER_PROFILE).join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let select = |path: &Path| {
        std::fs::write(
            &settings,
            json!({"schema_version":2,"library":{"bibtex":path}}).to_string(),
        )
        .unwrap();
    };
    select(&fixtures.join("manuscripts/lanterns.bib"));
    let mut server = Process(spawn_copy(
        home.command()
            .env("IBIS_CONFIG_DIR", &config)
            .args(["serve", "--stdio", "--app-libraries"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    ));
    let mut input = server.0.stdin.take().unwrap();
    let mut output = BufReader::new(server.0.stdout.take().unwrap());
    let mut ask = |method, params: Value| {
        request(&mut input, method, &params);
        let frame = read_response_frame(&mut output).unwrap().unwrap();
        assert_eq!(frame["id"], 1, "{frame}");
        frame
    };
    // A file the client opened itself stays open through a switch.
    let own = home.0.path().join("own.bib");
    std::fs::write(&own, "@book{atlas, title = {An Invented Cloud Atlas}, year = {2024}}\n").unwrap();
    let opened = ask(Method::Libraries, json!({"action":"open-file","path":own}));
    assert!(opened["result"].is_object(), "{opened}");
    // The titles found or the error code.
    let mut search = || {
        let frame = ask(Method::Search, json!({"query":"cloud"}));
        match frame["result"]["hits"].as_array() {
            Some(hits) => Ok(hits
                .iter()
                .filter_map(|hit| hit["item"]["object"]["data"]["csl"]["title"].as_str())
                .map(str::to_owned)
                .collect::<std::collections::BTreeSet<_>>()),
            None => Err(frame["error"]["data"]["code"].clone()),
        }
    };
    let lanterns = Ok(["An Invented Cloud Atlas", "An Invented Cloud Survey"]
        .map(String::from)
        .into());
    assert_eq!(search(), lanterns);
    let same_choice = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, format!("{same_choice}\n")).unwrap();
    assert_eq!(search(), lanterns);

    let clockwork = Ok(["An Invented Cloud Atlas", "Clockwork clouds"].map(String::from).into());
    select(&fixtures.join("website/sample.bib"));
    assert_eq!(search(), clockwork);

    // A library that cannot open fails the request, and a later one retries.
    let missing = home.0.path().join("unavailable-library.bib");
    select(&missing);
    assert_eq!(search(), Err(json!("source-unavailable")));
    std::fs::copy(fixtures.join("website/sample.bib"), missing).unwrap();
    assert_eq!(search(), clockwork);
    drop(input);
    assert!(server.0.wait().unwrap().success());
}

fn mcp_replies(output: std::process::ChildStdout) -> (std::thread::JoinHandle<()>, std::sync::mpsc::Receiver<Value>) {
    let (send, receive) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if send.send(serde_json::from_str::<Value>(&line).unwrap()).is_err() {
                break;
            }
        }
    });
    (reader, receive)
}

fn check_mcp_reconnect(upgrade: bool) {
    let home = Home::new();
    let path = home.library();
    let older = upgrade.then(|| home.older_build());
    let program = older.as_deref().unwrap_or(Path::new(IBIS));
    let mut daemon = Process(spawn_copy(home.program(program).arg("daemon")));
    let before = home.connect(program);
    let mut mcp = Process(spawn_copy(
        home.program(program)
            .args(["mcp", "--file"])
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    ));
    let mut input = mcp.0.stdin.take().unwrap();
    let (reader, receive) = mcp_replies(mcp.0.stdout.take().unwrap());
    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":ibis::mcp::INITIALIZE_VERSIONS[0],"capabilities":{},"clientInfo":{"name":"invented","version":"1"}
    }})).unwrap();
    let receive_reply = |condition| {
        receive
            .recv_timeout(READINESS_TIMEOUT)
            .unwrap_or_else(|error| panic!("waiting up to {READINESS_TIMEOUT:?} for {condition}: {error}"))
    };
    let initialized = receive_reply("the MCP initialize reply");
    assert!(initialized.get("result").is_some());
    let tool = |id| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"search","arguments":{"query":"lantern"}}});
    writeln!(input, "{}", tool(2)).unwrap();
    let first = receive_reply("the first MCP search reply");
    assert!(
        first["result"]["structuredContent"]
            .to_string()
            .contains("Invented Lantern"),
        "{first}"
    );
    if upgrade {
        assert_eq!(search(search_cli(&home, &path))["hits"].as_array().unwrap().len(), 1);
        assert!(daemon.0.wait().unwrap().success());
        assert_ne!(home.connect(Path::new(IBIS)).status().pid, before.status().pid);
    } else {
        daemon.0.kill().unwrap();
        daemon.0.wait().unwrap();
    }
    writeln!(input, "{}", tool(3)).unwrap();
    let mut after = receive_reply("the MCP search reply after reconnect");
    if after.get("error").is_some() {
        // A write racing the disconnect has an uncertain outcome. A fresh
        // request reconnects without replaying that write.
        writeln!(input, "{}", tool(4)).unwrap();
        after = receive_reply("the retried MCP search reply after reconnect");
    }
    assert_eq!(after["result"], first["result"], "{after}");
    assert_ne!(home.connect(Path::new(IBIS)).status().pid, before.status().pid);
    if upgrade {
        writeln!(input, "{}", tool(5)).unwrap();
        assert_eq!(
            receive_reply("the older MCP client's final search reply")["result"],
            first["result"]
        );
        let output = home
            .program(program)
            .args(["search", "lantern", "--json", "--file"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["data"]["hits"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(home.connect(Path::new(IBIS)).status().mcp_sessions, 0);
    }
    drop(input);
    assert!(mcp.0.wait().unwrap().success());
    reader.join().unwrap();
}

#[test]
fn an_empty_service_selection_survives_cli_writes_and_restart() {
    let home = Home::new();
    let cli = |args: &[&str]| {
        let output = home.command().arg("settings").args(args).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(cli(&["get", "online_services"]), "null");
    assert_eq!(cli(&["set", "online_services", "[]"]), "[]");
    for on in ["true", "false", "true"] {
        assert_eq!(cli(&["set", "online_actions", on]), on);
        assert_eq!(cli(&["get", "online_services"]), "[]");
    }
    let export = cli(&["export"]);
    assert!(!export.contains("online_services") && !export.contains("online_actions"));

    let mut picker = PrivateEngine::start(&home);
    let saved = picker.call("settings/read", json!({"operation":"read"}));
    assert_eq!(saved["online_services"], json!([]));
    picker.close();
    assert_eq!(cli(&["get", "online_services"]), "[]");
}

/// An engine a shell started for itself, answering picker turns on its
/// standard streams as when no daemon can be reached.
struct PrivateEngine {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl PrivateEngine {
    fn start(home: &Home) -> Self {
        Self::spawn(home.command().arg("__picker_stdio"))
    }

    fn start_for_maintenance(home: &Home) -> Self {
        let mut command = home.command();
        maintenance_home::isolate(&mut command, home.0.path());
        Self::spawn(command.arg("__picker_stdio"))
    }

    fn spawn(command: &mut Command) -> Self {
        let mut child = spawn_copy(command.stdin(Stdio::piped()).stdout(Stdio::piped()));
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            next: 1,
        }
    }

    fn close(self) {
        let Self { mut child, input, .. } = self;
        drop(input);
        assert!(child.wait().unwrap().success());
    }
}

struct Linked {
    link: ibis_link::Link,
    changes: std::sync::mpsc::Receiver<Value>,
    next: u64,
}

impl Linked {
    fn open(home: &Home) -> std::io::Result<Self> {
        let link = home.endpoint().picker()?;
        let (publish, changes) = std::sync::mpsc::channel();
        link.on_frame(move |frame| {
            if let ibis_link::Frame::Change(bytes) = frame {
                let _ = publish.send(serde_json::from_slice(bytes).unwrap());
            }
        })?;
        Ok(Self { link, changes, next: 1 })
    }
}

fn window(home: &Home, warm: bool) -> std::io::Result<Box<dyn PickerSession>> {
    if warm {
        Ok(Box::new(Linked::open(home)?))
    } else {
        Ok(Box::new(PrivateEngine::start(home)))
    }
}

impl PickerSession for Linked {
    fn ask(&mut self, method: &str, params: &Value) -> Option<Value> {
        let id = self.next;
        self.next += 1;
        let frame = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let bytes = self.link.send(&serde_json::to_vec(&frame).unwrap()).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }

    fn notice(&mut self) -> Option<Value> {
        self.changes.recv_timeout(READINESS_TIMEOUT).ok()
    }

    fn finish(self: Box<Self>) {
        self.link.close();
    }
}

impl PickerSession for PrivateEngine {
    fn ask(&mut self, method: &str, params: &Value) -> Option<Value> {
        let id = self.next;
        self.next += 1;
        let ask = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        write_frame(&mut self.input, &ask).ok()?;
        loop {
            let frame = read_response_frame(&mut self.output).ok()??;
            if frame["method"] != "ibis/changed" {
                assert_eq!(frame["id"], id, "{frame}");
                return Some(frame);
            }
        }
    }

    fn notice(&mut self) -> Option<Value> {
        let Self { child, output, .. } = self;
        std::thread::scope(|scope| {
            let (_found, waiting) = std::sync::mpsc::channel::<()>();
            scope.spawn(move || {
                if waiting.recv_timeout(READINESS_TIMEOUT) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    let _ = child.kill();
                }
            });
            read_response_frame(output).ok().flatten()
        })
    }

    fn finish(self: Box<Self>) {
        self.close();
    }
}

trait PickerSession {
    fn ask(&mut self, method: &str, params: &Value) -> Option<Value>;
    fn notice(&mut self) -> Option<Value>;
    fn finish(self: Box<Self>);

    fn call(&mut self, method: &str, params: Value) -> Value {
        let response = self.reply(method, params);
        assert!(response["result"].is_object(), "{response}");
        response["result"].clone()
    }

    fn reply(&mut self, method: &str, params: Value) -> Value {
        let mut response = self
            .ask(method, &params)
            .unwrap_or_else(|| panic!("the engine ended during {method}"));
        if method == "library/open" && response["result"]["libraries"][0]["condition"] == "loading" {
            let opening = desktop_event(self, "opened")["opening"].take();
            assert_eq!(opening["revision"], response["result"]["revision"]);
            response["result"] = opening;
        }
        response
    }

    fn drawing(&mut self, opening: &Value, number: u64, offer: bool) -> Value {
        loop {
            let scene = desktop_event(self, "scene")["scene"].take();
            if scene["opening"] == *opening
                && scene["field"]["typed"] == number
                && scene["searching"] != true
                && (!offer || scene["main"].is_string())
            {
                return scene;
            }
        }
    }

    fn search(&mut self, opening: &Value, number: u64, text: &str) -> Value {
        self.call("picker/typed", json!({"opening":opening,"number":number,"text":text}));
        self.drawing(opening, number, true)
    }

    fn press(&mut self, scene: &Value, id: &str) {
        self.call("picker/press", press_button(scene, id));
    }

    fn done(&mut self, task: &Value, effect: &str) {
        self.call("picker/done", receipt(task, effect));
    }
}

fn press_button(scene: &Value, id: &str) -> Value {
    json!({"opening":scene["opening"],"scene":scene["number"],"what":{"touch":"button","id":id}})
}

fn receipt(task: &Value, effect: &str) -> Value {
    json!({"id":task["id"],"outcome":{"outcome":"delivered","effect":{"outcome":effect}}})
}

/// The invented library the shell turns run on.
const LANTERN: &str = "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n";
const BRIDGE: &str = concat!(
    "@article{bridge,title={Invented Bridge},author={Fen, Mira and Oro, Teo},",
    "journal={Invented Review},year={2024},pages={4--9}}\n",
);

#[test]
fn a_loaded_custom_style_can_be_pinned_and_used() {
    let home = Home::new();
    let file = home.0.path().join("invented.csl");
    std::fs::write(
        &file,
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text">
      <info><title>Invented Title Style</title><id>urn:example:invented-title</id></info>
      <citation><layout prefix="Test: "><text variable="title"/></layout></citation>
    </style>"#,
    )
    .unwrap();
    let mut picker = PrivateEngine::start(&home);
    picker.call(
        "settings/change",
        json!({"operation":"enter","entry":{"kind":"style"},"text":file}),
    );
    let page = settings_page(
        &mut picker,
        json!({"kind":"pinned-styles"}),
        Some("invented title style"),
    );
    let row = &settings_rows(&page)[0];
    let style = row["id"].as_str().unwrap().rsplit('/').next().unwrap();
    assert!(style.starts_with("custom-"));
    let changed = picker.call(
        "settings/change",
        json!({"operation":"set-pinned-style","pinned":true,"style":style}),
    );
    assert_eq!(changed["pinned_styles"][0]["id"], style);
    let result = home
        .command()
        .args(["cite", "lantern", "--style", style])
        .arg("--file")
        .arg(home.library())
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(
        String::from_utf8(result.stdout).unwrap().trim(),
        "Test: Invented Lantern"
    );
    picker.close();
}

/// Drive the same registered action as the native method bindings.
fn shell_action(id: ActionId) -> &'static str {
    let spec = id.spec();
    spec.eligible(ibis_core::contract::actions::Surface::Shell).unwrap();
    let Route::Shell(method) = spec.route else {
        panic!("{id:?} requires a shell handler")
    };
    method.as_str()
}

/// A Settings page as the window shows it, with only the rows that match `query`.
fn settings_page(engine: &mut PrivateEngine, target: Value, query: Option<&str>) -> Value {
    let page = settings_act(engine, json!({"act":"show","page":"citing","detail":target}));
    match query {
        Some(query) => settings_act(engine, json!({"act":"filter","query":query})),
        None => page,
    }
}

fn settings_act(engine: &mut PrivateEngine, input: Value) -> Value {
    engine.call("settings/read", json!({"operation":"act","input":input}))["screen"].clone()
}

/// Uses a control the page shows and makes the change it asks for, as every window does.
fn settings_change(engine: &mut PrivateEngine, input: Value) -> Value {
    let screen = settings_act(engine, input);
    assert_eq!(screen["effect"]["kind"], "change", "{screen}");
    let changed = engine.call("settings/change", screen["effect"]["request"].clone());
    settings_act(
        engine,
        json!({"act":"finished","screen":screen["number"],"success":true}),
    );
    changed
}

fn settings_rows(page: &Value) -> Vec<Value> {
    let sections = page["body"].as_array().unwrap_or_else(|| panic!("{page}"));
    let rows = sections.iter().flat_map(|section| section["rows"].as_array().unwrap());
    rows.cloned().collect()
}

/// The end of a row's id is the id of what it stands for.
fn settings_row<'a>(rows: &'a [Value], id: &str) -> &'a Value {
    let named = |row: &&Value| row["id"].as_str().unwrap().rsplit('/').next() == Some(id);
    rows.iter().find(named).unwrap_or_else(|| panic!("{id}: {rows:?}"))
}

/// One request and its reply, as transcript entries.
fn shell_turn(engine: &mut PrivateEngine, method: &str, params: Value) -> Vec<Value> {
    let id = engine.next;
    let reply = engine.reply(method, params.clone());
    vec![
        json!({"shell":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}),
        json!({"engine":reply}),
    ]
}

/// Every write of the kept file waits three seconds for its disk, ready but
/// not yet in place.
#[test]
fn a_library_chosen_again_while_another_is_written_stays_the_kept_one() {
    let home = Home::new();
    let kept = home.0.path().join("kept.bib");
    let ready = home.0.path().join(".ibis-export-1");
    let mut command = home.command();
    command.arg("__picker_stdio").env("IBIS_TEST_SLOW_DISK", "kept.bib");
    let mut engine = PrivateEngine::spawn(&mut command);
    let until = |what: &str, holds: &mut dyn FnMut() -> bool| {
        let started = std::time::Instant::now();
        while !holds() {
            assert!(started.elapsed() < Duration::from_secs(15), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    engine.call("changes/subscribe", json!({}));
    let mut choose = |key: &str| {
        let file = home.0.path().join(format!("{key}.bib"));
        std::fs::write(&file, format!("@book{{{key},title={{Invented {key}}}}}\n")).unwrap();
        engine.call("settings/change", json!({"operation":"choose-file","file":file}));
        engine.call(
            "settings/change",
            json!({"operation":"enter","entry":{"kind":"kept-bib"},"text":kept}),
        );
        let opened = engine.call("library/open", json!({"language":"en-US"}));
        let scene = engine.search(&opened["revision"], 1, key);
        assert!(scene["sections"].to_string().contains(&format!("Invented {key}")));
    };
    let read = || std::fs::read_to_string(&kept).unwrap_or_default();

    choose("lantern");
    until("the first write", &mut || read().contains("@book{lantern,"));
    choose("harbour");
    until("the second write", &mut || ready.exists());
    choose("lantern");
    assert!(ready.exists(), "the second write was over before the choice");
    until("its end", &mut || !ready.exists());
    let now = read();
    assert!(now.contains("@book{lantern,") && !now.contains("harbour"), "{now}");
    engine.close();
}

/// A picker whose app cites for "Invented atlas", with that project's `.bib`.
struct ProjectPicker {
    home: Home,
    bib: PathBuf,
    engine: PrivateEngine,
    app: ibis_core::destination::AppId,
    library: PathBuf,
    cited: u64,
    opening: Value,
    task: Value,
    /// What a new subscription already knew.
    news: Option<Value>,
}

impl ProjectPicker {
    fn new(bib: &str, library: &str, slow: bool) -> Self {
        let home = Home::new();
        let file = home.0.path().join("project.bib");
        std::fs::write(&file, bib).unwrap();
        let source = home.library();
        std::fs::write(&source, library).unwrap();
        let profile = home.config().join(PICKER_PROFILE);
        std::fs::create_dir_all(&profile).unwrap();
        let app = ibis_core::destination::AppId::named("com.invented.writer", ibis_engine::SYSTEM);
        let settings = json!({
            "schema_version":2,
            "writings":[{"name":"Invented atlas","format":"pandoc","bibliography":file}],
            "writing_apps":{(ibis_engine::app_context::app_key(&app)):"Invented atlas"},
        });
        std::fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
        let engine = Self::engine(&home, slow.then_some("project.bib"));
        let mut picker = Self {
            home,
            bib: file,
            engine,
            app,
            library: source,
            cited: 0,
            task: Value::Null,
            opening: Value::Null,
            news: None,
        };
        picker.open();
        picker
    }

    /// `slow` is a file on a slow disk.
    fn engine(home: &Home, slow: Option<&str>) -> PrivateEngine {
        let mut command = home.command();
        command.arg("__picker_stdio");
        if let Some(slow) = slow {
            command.env("IBIS_TEST_SLOW_DISK", slow);
        }
        PrivateEngine::spawn(&mut command)
    }

    fn open(&mut self) {
        self.engine.call("changes/subscribe", json!({"desktop":true}));
        self.news = Some(desktop_event(&mut self.engine, "project-additions"));
        let opened = self.engine.call(
            "library/open",
            json!({"app":self.app.id,"file":self.library,"language":"en-US"}),
        );
        self.opening = opened["revision"].clone();
        self.cited = 0;
    }

    /// One Copy up to its grant, which is held for the shell's answer.
    fn cite(&mut self) -> Value {
        self.cite_key("lantern")
    }

    fn cite_key(&mut self, key: &str) -> Value {
        self.cited += 1;
        let scene = self.engine.search(&self.opening, self.cited, key);
        assert_eq!(scene["citation"]["text"], format!("[@{key}]"));
        self.engine.press(&scene, "copy");
        self.task = desktop_event(&mut self.engine, "task")["task"].take();
        self.task["task"]["delivery"].clone()
    }

    fn answer(&mut self, effect: &str) {
        self.engine.done(&self.task, effect);
    }

    fn close(self) -> String {
        self.engine.close();
        std::fs::read_to_string(&self.bib).unwrap()
    }

    /// The engine dies as in a crash, and a new one meets the same app.
    fn crash(&mut self, slow: bool) {
        self.engine.child.kill().unwrap();
        self.engine.child.wait().unwrap();
        self.engine = Self::engine(&self.home, slow.then_some("project.bib"));
        self.open();
    }

    /// The engine dies, and a new one meets other settings.
    fn restart(&mut self, slow: Option<&str>, change: impl FnOnce(&mut Value)) {
        self.engine.child.kill().unwrap();
        self.engine.child.wait().unwrap();
        self.settings(change);
        self.engine = Self::engine(&self.home, slow);
        self.open();
    }

    fn settings(&self, change: impl FnOnce(&mut Value)) {
        let settings = self.home.config().join(PICKER_PROFILE).join("settings.json");
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
        change(&mut saved);
        std::fs::write(&settings, saved.to_string()).unwrap();
    }

    fn bib(&self) -> String {
        std::fs::read_to_string(&self.bib).unwrap()
    }

    /// The references waiting on disk for their `.bib`.
    fn rows(&self) -> Vec<Value> {
        let file = self.home.config().join(PICKER_PROFILE).join("logbook/deliveries");
        let saved = std::fs::read(file).unwrap_or_else(|_| br#"{"rows":[]}"#.to_vec());
        let mut saved: Value = serde_json::from_slice(&saved).unwrap();
        serde_json::from_value(saved["rows"].take()).unwrap()
    }

    /// The file holds everything cited. Undo is only offered for a last, single citation.
    fn all_added(&self) {
        let done = || self.rows().is_empty().then_some(()).ok_or("still waiting");
        wait_for("what was cited to reach the bibliography", READINESS_TIMEOUT, done).unwrap();
    }

    /// The first news of additions that `done` accepts.
    fn additions(&mut self, done: impl Fn(&Value) -> bool) -> Value {
        loop {
            let news = self.news.take();
            let news = news.unwrap_or_else(|| desktop_event(&mut self.engine, "project-additions"));
            if done(&news) {
                return news;
            }
        }
    }

    /// The one open reference, once it is there.
    fn open_reference(&mut self) -> Value {
        let news = self.additions(|news| news["open"][0].is_object());
        assert_eq!(news["open"].as_array().unwrap().len(), 1, "{news}");
        assert_eq!(news["notice"]["text"], news["open"][0]["text"], "{news}");
        news["open"][0].clone()
    }

    fn decide(&mut self, open: &Value, decision: &str) -> Value {
        self.engine.call(
            shell_action(ActionId::ProjectDecide),
            json!({"id":open["id"],"decision":decision}),
        )
    }
}

fn decisions(open: &Value) -> Vec<&str> {
    let actions = open["actions"].as_array().unwrap().iter();
    actions.map(|action| action["decision"].as_str().unwrap()).collect()
}

fn names(open: &Value, named: &[&str]) {
    let text = open["text"].as_str().unwrap();
    assert!(named.iter().all(|name| text.contains(name)), "{text}");
}

const NEVER_CLOSED: &str = "@article{broken,title={Never closed\n";

const LANTERN_WITH_DOI: &str =
    "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},doi={10.5555/lantern}}\n";

const OTHER_OWNER: &str = "@book{harbor,ids={lantern},title={Invented Harbor},doi={10.5555/harbor}}\n";

/// A press belongs to the project file in the preview. No task or deferred
/// addition can escape if a key is ambiguous or the destination changes.
fn project_refuses(bib: &str, change: impl FnOnce(&ProjectPicker)) {
    let mut picker = ProjectPicker::new(bib, LANTERN_WITH_DOI, false);
    let scene = picker.engine.search(&picker.opening, 1, "lantern");
    assert_eq!(scene["citation"]["text"], "[@lantern]");
    change(&picker);
    let before = picker.bib();
    picker.engine.press(&scene, "cite");
    desktop_event(&mut picker.engine, "refusal");
    assert!(picker.rows().is_empty());
    assert_eq!(picker.close(), before);
}

#[test]
fn project_refuses_a_key_claimed_as_an_alias() {
    project_refuses(OTHER_OWNER, |_| {});
}

#[test]
fn project_refuses_an_alias_even_beside_the_right_primary_key() {
    project_refuses(&format!("{LANTERN_WITH_DOI}{OTHER_OWNER}"), |_| {});
}

#[test]
fn project_refuses_a_key_taken_after_the_preview() {
    project_refuses("% Invented\n", |picker| {
        std::fs::write(&picker.bib, OTHER_OWNER.replace("harbor,ids={lantern}", "lantern")).unwrap();
    });
}

#[test]
fn project_refuses_a_different_file_under_the_same_name() {
    project_refuses("% Invented\n", |picker| {
        let next = picker.home.0.path().join("other.bib");
        std::fs::write(&next, "% Next\n").unwrap();
        picker.settings(|settings| settings["writings"][0]["bibliography"] = json!(next));
    });
}

/// Reading and flushing the `.bib` take three seconds each here, more than a
/// Return has, though it holds only fifteen entries.
#[test]
fn a_citation_arrives_in_time_while_a_small_bib_is_slow_to_save() {
    let entries: String = (0..15)
        .map(|number| format!("@book{{invented{number},title={{Invented {number}}}}}\n"))
        .collect();
    let mut picker = ProjectPicker::new(&entries, LANTERN, true);
    // Let the opening read publish its keys. Both presses must check that
    // file without waiting for the second slow read or the pending save.
    desktop_event(&mut picker.engine, "project-additions");
    // The second one comes while the first is still being saved.
    for _ in 0..2 {
        let started = std::time::Instant::now();
        let grant = picker.cite();
        assert_eq!(grant["text"], "[@lantern]", "{grant}");
        picker.answer("copied");
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(picker.bib(), entries);
    }
    picker.all_added();
    assert_eq!(picker.close().matches("@book{").count(), 16);
}

#[test]
fn a_citation_that_did_not_arrive_leaves_the_projects_bib_alone() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite().is_object());
    assert_eq!(picker.rows().len(), 1);
    picker.answer("stopped");
    // The next citation shows that nothing of the first one was waiting.
    assert!(picker.cite().is_object());
    assert_eq!(picker.rows().len(), 1);
    picker.answer("stopped");
    assert_eq!(picker.close(), "% Invented\n");
}

#[test]
fn a_failed_addition_names_the_paper_and_one_press_tries_again() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite().is_object());
    // Its drive is gone.
    std::fs::remove_file(&picker.bib).unwrap();
    picker.answer("copied");
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented atlas", "project.bib"]);
    assert!(!open["text"].as_str().unwrap().contains("library file"), "{open}");
    assert_eq!(decisions(&open), ["try-again", "dismiss"]);
    assert!(!picker.bib.exists());
    std::fs::write(&picker.bib, "% Back\n").unwrap();
    picker.decide(&open, "try-again");
    let added = picker.additions(|news| news["undo"].is_object());
    assert_eq!(added["open"], json!([]));
    assert_eq!(added["undo"]["label"], "Undo Bibliography Append for Invented atlas");
    assert!(added["notice"]["text"].as_str().unwrap().contains("Invented Lantern"));
    assert!(picker.bib().contains("@book{lantern,") && picker.rows().is_empty());
    picker.engine.close();
}

#[test]
fn dismissing_a_message_keeps_the_papers_it_only_counts() {
    let mut picker = ProjectPicker::new("% Invented\n", &format!("{LANTERN}{BRIDGE}"), false);
    for key in ["lantern", "bridge"] {
        std::fs::write(&picker.bib, "% Invented\n").unwrap();
        assert!(picker.cite_key(key).is_object());
        // Lose the drive after the citation left, before its acknowledgement.
        std::fs::remove_file(&picker.bib).unwrap();
        picker.answer("copied");
        if key == "lantern" {
            picker.open_reference();
        }
    }
    let text = |news: &Value| news["open"][0]["text"].as_str().unwrap_or_default().to_owned();
    let both = |news: &Value| text(news).contains("Invented Lantern") && text(news).contains("more reference");
    let open = picker.additions(both)["open"][0].clone();
    picker.decide(&open, "dismiss");
    let left = picker.additions(|news| !text(news).contains("Invented Lantern"));
    names(&left["open"][0], &["Invented Bridge"]);
    assert_eq!(picker.rows().len(), 1);
    picker.engine.close();
}

#[test]
fn a_late_dismiss_leaves_the_next_message_alone() {
    let mut picker = ProjectPicker::new("% Invented\n", &format!("{LANTERN}{BRIDGE}"), false);
    for key in ["lantern", "bridge"] {
        std::fs::write(&picker.bib, "% Invented\n").unwrap();
        assert!(picker.cite_key(key).is_object());
        std::fs::write(&picker.bib, NEVER_CLOSED).unwrap();
        picker.answer("copied");
        if key == "lantern" {
            picker.open_reference();
        }
    }
    let text = |news: &Value| news["open"][0]["text"].as_str().unwrap_or_default().to_owned();
    let both = |news: &Value| text(news).contains("Invented Lantern") && text(news).contains("more reference");
    let open = picker.additions(both)["open"][0].clone();
    picker.decide(&open, "dismiss");
    let next = picker.open_reference();
    names(&next, &["Invented Bridge"]);
    picker.decide(&open, "dismiss");
    assert_eq!(picker.rows().len(), 1);
    picker.decide(&next, "dismiss");
    picker.engine.close();
}

#[test]
fn a_later_citation_adds_what_an_earlier_one_could_not() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite().is_object());
    std::fs::write(&picker.bib, NEVER_CLOSED).unwrap();
    picker.answer("copied");
    let open = picker.open_reference();
    assert_eq!(decisions(&open), ["dismiss"], "trying again cannot repair the file");
    std::fs::write(&picker.bib, "% Repaired\n").unwrap();
    assert!(picker.cite().is_object());
    picker.answer("copied");
    picker.all_added();
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn a_key_that_names_another_work_in_the_bib_is_never_written_or_changed() {
    let other = "@book{lantern,title={Invented Harbor},author={Fen, Mira},year={2019},doi={10.5555/harbor}}\n";
    // Another program claims the key after the citation left.
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN_WITH_DOI, false);
    assert!(picker.cite().is_object());
    std::fs::write(&picker.bib, other).unwrap();
    picker.answer("copied");
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented Harbor", "lantern"]);
    assert_eq!(decisions(&open), ["open-reference", "dismiss"]);
    assert_eq!(picker.decide(&open, "open-reference")["query"], "lantern");
    assert_eq!(picker.bib(), other);
    // Once it knows the file, the same key is refused before it is cited.
    picker.cited += 1;
    let scene = picker.engine.search(&picker.opening, picker.cited, "lantern");
    picker.engine.press(&scene, "copy");
    let refused = desktop_event(&mut picker.engine, "refusal");
    assert!(refused.to_string().contains("conflicting"), "{refused}");
    // The warning stays until the person dismisses it.
    assert_eq!(picker.rows().len(), 1);
    picker.decide(&open, "dismiss");
    assert!(picker.rows().is_empty());
    assert_eq!(picker.bib(), other);
    picker.engine.close();
}

/// Nothing is added here, but the person still cited the wrong paper.
#[test]
fn a_project_that_adds_nothing_still_warns_about_a_key_of_another_work() {
    let harbor = "@book{lantern,title={Quiet Harbor},author={Fen, Mira},year={2019},doi={10.5555/harbor}}\n";
    let alias = harbor.replace("{lantern,", "{harbor,ids={lantern},");
    for bib in [harbor, &alias, "% Invented\n"] {
        let mut picker = ProjectPicker::new("% Invented\n", LANTERN_WITH_DOI, false);
        picker.restart(None, |saved| {
            saved["writings"][0]["append_to_bibliography"] = json!(false);
        });
        let grant = picker.cite();
        assert_eq!(grant["text"], "[@lantern]", "{grant}");
        std::fs::write(&picker.bib, bib).unwrap();
        picker.answer("copied");
        if bib.contains("Harbor") {
            let open = picker.open_reference();
            names(
                &open,
                &["lantern", "Invented Lantern", "Quiet Harbor", "Invented atlas"],
            );
            assert_eq!(decisions(&open), ["open-reference", "dismiss"]);
        } else {
            picker.engine.call("settings/read", json!({"operation":"read"}));
            while !picker.rows().is_empty() {
                picker.additions(|_| true);
            }
        }
        assert_eq!(picker.close(), bib);
    }
}

#[test]
fn a_crash_loses_no_sent_citation_and_adds_none_that_may_not_have_arrived() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, true);
    assert!(picker.cite().is_object());
    picker.answer("copied");
    // The answer to a later turn shows that the engine took the acknowledgement.
    picker.engine.call("settings/read", json!({"operation":"read"}));
    picker.crash(false);
    picker.additions(|news| news["undo"].is_object());
    assert_eq!(picker.bib().matches("@book{lantern,").count(), 1);

    std::fs::write(&picker.bib, "% Emptied\n").unwrap();
    assert!(picker.cite().is_object());
    picker.crash(false);
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented atlas"]);
    assert_eq!(decisions(&open), ["add", "dismiss"]);
    assert_eq!(picker.bib(), "% Emptied\n");
    picker.decide(&open, "add");
    picker.additions(|news| news["undo"].is_object());
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn a_project_that_now_has_another_bib_is_asked_about_first() {
    another_bib(None);
}

#[test]
fn a_project_given_another_bib_while_its_old_one_is_read_is_asked_about_first() {
    another_bib(Some(true));
}

#[test]
fn a_project_whose_settings_cannot_be_read_while_its_old_bib_is_read_is_asked_about_first() {
    another_bib(Some(false));
}

/// While the old file is read, the settings name the next one, or cannot be read until afterwards.
fn another_bib(while_reading: Option<bool>) {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, true);
    assert!(picker.cite().is_object());
    picker.answer("copied");
    picker.engine.call("settings/read", json!({"operation":"read"}));
    let next = picker.home.0.path().join("next.bib");
    std::fs::write(&next, "% Next\n").unwrap();
    let map = invented_map(&picker.bib);
    // Now, or only while its first file is being read, which takes six seconds
    // until it is written. Another project still uses that one.
    let give = |saved: &mut Value| saved["writings"][0]["bibliography"] = json!(next);
    if let Some(readable) = while_reading {
        picker.restart(Some("project.bib"), |saved| add_project(saved, map));
        std::thread::sleep(Duration::from_secs(1));
        if !readable {
            let settings = picker.home.config().join(PICKER_PROFILE).join("settings.json");
            let saved = std::fs::read(&settings).unwrap();
            std::fs::write(&settings, "{").unwrap();
            std::thread::sleep(Duration::from_secs(8));
            assert_eq!(picker.bib(), "% Invented\n");
            std::fs::write(&settings, saved).unwrap();
        }
        picker.settings(give);
    } else {
        picker.restart(None, |saved| {
            add_project(saved, map);
            give(saved);
        });
    }
    let open = picker.open_reference();
    assert_eq!(decisions(&open), ["add", "dismiss"], "{open}");
    assert_eq!(std::fs::read_to_string(&next).unwrap(), "% Next\n");
    picker.decide(&open, "add");
    picker.additions(|news| news["undo"].is_object());
    assert!(std::fs::read_to_string(&next).unwrap().contains("@book{lantern,"));
    assert_eq!(picker.close(), "% Invented\n");
}

fn invented_map(bib: &Path) -> Value {
    json!({"name":"Invented map","format":"pandoc","bibliography":bib})
}

fn add_project(saved: &mut Value, project: Value) {
    saved["writings"].as_array_mut().unwrap().push(project);
}

#[test]
fn undo_takes_back_only_what_its_own_project_added() {
    let mut picker = ProjectPicker::new("% Invented\n", &format!("{LANTERN}{BRIDGE}"), true);
    let map = invented_map(&picker.bib);
    for (key, slow) in [("lantern", Some("project.bib")), ("bridge", None)] {
        assert!(picker.cite_key(key).is_object());
        picker.answer("copied");
        picker.engine.call("settings/read", json!({"operation":"read"}));
        // The file is not written yet. The next paper is for the other project.
        picker.restart(slow, |saved| {
            if slow.is_some() {
                add_project(saved, map.clone());
            }
            for app in saved["writing_apps"].as_object_mut().unwrap().values_mut() {
                *app = json!("Invented map");
            }
        });
    }
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    assert_eq!(undo["label"], "Undo Bibliography Append for Invented map");
    let both = picker.bib();
    assert!(
        both.contains("@book{lantern,") && both.contains("@article{bridge,"),
        "{both}"
    );
    let request = json!({"undo":undo["change"],"language":"en-US"});
    let undone = picker.engine.call(shell_action(ActionId::ProjectUndo), request);
    assert_eq!(undone["undone"], true, "{undone}");
    let left = picker.close();
    assert!(
        left.contains("@book{lantern,") && !left.contains("@article{bridge,"),
        "{left}"
    );
}

#[test]
fn a_project_append_still_offers_the_same_undo_after_restart() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite().is_object());
    picker.answer("copied");
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    picker.crash(false);
    assert_eq!(picker.news.as_ref().unwrap()["undo"], undo);
    let request = json!({"undo":undo["change"],"language":"en-US"});
    let undone = picker.engine.call(shell_action(ActionId::ProjectUndo), request);
    assert_eq!(undone["undone"], true, "{undone}");
    assert_eq!(picker.close(), "% Invented\n");
}

/// Two projects, or two documents, can rest on one entry: Undo for the first
/// citation would take it from the second.
#[test]
fn citing_again_from_the_same_file_ends_the_undo_of_the_reference_it_added() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite().is_object());
    picker.answer("copied");
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    assert!(picker.cite().is_object());
    picker.answer("copied");
    picker.additions(|news| news["undo"].is_null());
    picker.engine.call("settings/read", json!({"operation":"read"}));
    picker.crash(false);
    assert!(picker.news.as_ref().unwrap()["undo"].is_null());
    let request = json!({"undo":undo["change"],"language":"en-US"});
    let undone = picker.engine.call(shell_action(ActionId::ProjectUndo), request);
    assert_eq!(undone["undone"], false, "{undone}");
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

/// A Return checks only its own project's bibliography.
#[test]
fn a_citation_does_not_wait_for_another_projects_share() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    let stalled = picker.home.0.path().join("stalled.bib");
    std::fs::write(&stalled, "% Invented\n").unwrap();
    let map = invented_map(&stalled);
    picker.restart(Some("stalled.bib"), |saved| add_project(saved, map));
    for _ in 0..2 {
        // Asking the share would take longer than a Return has.
        let grant = picker.cite();
        assert_eq!(grant["text"], "[@lantern]", "{grant}");
        picker.answer("copied");
    }
    picker.all_added();
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn quitting_waits_briefly_for_a_stuck_bib_and_the_next_start_adds_the_paper() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, true);
    assert!(picker.cite().is_object());
    picker.answer("copied");
    picker.engine.call("settings/read", json!({"operation":"read"}));
    let started = std::time::Instant::now();
    let next = ProjectPicker::engine(&picker.home, None);
    std::mem::replace(&mut picker.engine, next).close();
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(picker.bib(), "% Invented\n");
    picker.open();
    picker.additions(|news| news["undo"].is_object());
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

fn project_transcript() -> Vec<Value> {
    let before = "% Bibliography for the invented project\r\n";
    let mut picker = ProjectPicker::new(before, LANTERN, false);
    picker.cite();
    picker.answer("copied");
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    assert_eq!(undo["label"], "Undo Bibliography Append for Invented atlas", "{undo}");
    let appended = picker.bib();
    assert!(appended.starts_with(before) && appended.contains("@book{lantern,"));
    // It undoes the addition itself, whatever the project is called or uses now.
    for change in [
        json!({"operation":"enter","entry":{"kind":"project-file","name":"Invented atlas"},"text":null}),
        json!({"operation":"enter","entry":{"kind":"project-name","existing":"Invented atlas"},"text":"Atlas of islands"}),
    ] {
        picker.engine.call("settings/change", change);
    }
    let request = json!({"undo":undo["change"],"language":"en-US"});
    let undone = shell_turn(&mut picker.engine, shell_action(ActionId::ProjectUndo), request.clone());
    assert_eq!(undone[1]["engine"]["result"]["undone"], true);
    assert_eq!(picker.bib(), before);
    let spent = shell_turn(&mut picker.engine, shell_action(ActionId::ProjectUndo), request);
    assert_eq!(spent[1]["engine"]["result"]["undone"], false);
    let settled = shell_turn(
        &mut picker.engine,
        shell_action(ActionId::ProjectDecide),
        json!({"id":undo["change"],"decision":"dismiss"}),
    );
    picker.engine.close();
    let mut turns = undone;
    turns.extend(spent);
    turns.extend(settled);
    turns
}

/// The next change of this kind. One that never comes fails the test.
fn desktop_event(listener: &mut (impl PickerSession + ?Sized), kind: &str) -> Value {
    loop {
        let frame = listener.notice();
        let frame = frame.unwrap_or_else(|| panic!("no {kind} change came"));
        assert_eq!(frame["method"], "ibis/changed");
        assert!(frame.get("id").is_none());
        if kind == "refusal" {
            let event = &frame["params"];
            assert_ne!(event["kind"], "task", "a conflicting key was sent");
            if event["scene"]["says"][0].is_object() {
                return event["scene"]["says"].clone();
            }
        } else if frame["params"]["kind"] == kind {
            return frame["params"].clone();
        }
    }
}

fn intake_job(engine: &mut PrivateEngine, frames: &mut Vec<Value>, work: Value) -> Value {
    let page = engine.call("home/overview", json!({"language":"en-US"}));
    let request = json!({"language":"en-US","basis":page["basis"],"work":work});
    let start = shell_turn(engine, "home/start", request);
    let id = start[1]["engine"]["result"]["id"].clone();
    assert!(!id.is_null(), "{start:?}");
    frames.extend(start);
    loop {
        let event = read_response_frame(&mut engine.output).unwrap().unwrap();
        let job = &event["params"]["job"];
        if job["id"] == id && job["running"] == false {
            let answer = shell_turn(engine, "home/cancel", json!({"id":id}));
            let finished = answer[1]["engine"]["result"].clone();
            frames.extend(answer);
            assert!(!finished["result"].is_null(), "{finished}");
            return finished["result"].clone();
        }
    }
}

/// An engine that has `library` chosen, as its windows leave it.
fn intake_engine(home: &Home, library: &Path) -> PrivateEngine {
    let mut engine = PrivateEngine::start(home);
    let chosen = json!({"operation":"choose-file","file":library});
    engine.call("settings/change", chosen);
    engine
}

fn intake_change(change: Value) -> Value {
    json!({"action":"library-change","change":change})
}

fn read_intake(paths: Value, text: &str) -> Value {
    intake_change(json!({"action":"read-intake","paths":paths,"text":text}))
}

/// Press the card's main button at once.
fn save_ticked(card: &Value) -> Value {
    card_act(card, json!({"act":"press","button":"main"}))
}

fn card_act(card: &Value, act: Value) -> Value {
    json!({"action":"card","revision":card["card"]["revision"],"act":act,"typed":[]})
}

#[test]
fn a_folder_is_reviewed_added_to_the_chosen_file_and_taken_out_by_undo() {
    let home = Home::new();
    let library = home.library();
    let before = std::fs::read_to_string(&library).unwrap();
    let folder = home.0.path().join("invented intake");
    std::fs::create_dir(&folder).unwrap();
    let paper = |title: &str| {
        ibis_sources::pdf::invented::invented_pdf_with_details(&["Invented water levels"], &[("Title", title)], None)
    };
    let lake = folder.join("lake.pdf");
    let river = folder.join("river.pdf");
    std::fs::write(&river, paper("River")).unwrap();
    std::fs::write(&lake, paper("Lake")).unwrap();
    std::fs::write(folder.join("bad.pdf"), b"%PDF-1.4\nBroken").unwrap();
    std::fs::write(folder.join("data.bib"), "@book{river,title={River},file={river.pdf}}").unwrap();
    let mut engine = intake_engine(&home, &library);
    let mut transcript = shell_turn(&mut engine, "changes/subscribe", json!({}));
    let review = intake_job(&mut engine, &mut transcript, read_intake(json!([folder]), ""));
    assert_eq!(review["card"]["rows"].as_array().unwrap().len(), 3, "{review}");
    assert_eq!(
        std::fs::read_to_string(&library).unwrap(),
        before,
        "a review writes nothing"
    );
    std::fs::write(&lake, paper("Lake revised")).unwrap();
    let refreshed = intake_job(&mut engine, &mut transcript, save_ticked(&review));
    assert!(refreshed["card"]["message"].is_string(), "{refreshed}");
    let rows = refreshed["card"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row = |title: &str| rows.iter().find(|row| row["title"] == title).unwrap();
    assert_eq!(row("River")["tick"]["on"], true);
    assert!(rows.iter().any(|row| row["tick"]["enabled"] == false));
    let revised = row("Lake revised");
    assert_eq!(revised["tick"], json!({"on":false,"enabled":true}));
    // Choose the replacement explicitly, as a person reviewing it would.
    let act = card_act(&refreshed, json!({"act":"set","row":revised["id"],"on":true}));
    let refreshed = intake_job(&mut engine, &mut transcript, act);
    let saved = intake_job(&mut engine, &mut transcript, save_ticked(&refreshed));
    assert!(saved["message"].as_str().unwrap().contains('2'), "{saved}");
    // The person's own files can go: the library has its copies.
    std::fs::remove_dir_all(&folder).unwrap();

    engine.call("home/overview", json!({"language":"en-US"}));
    let query = json!({"language":"en-US","query":{"query":"","offset":0,"pdf":"with"}});
    let page = engine.call("home/browse", query.clone());
    assert_eq!(page["total"], 2, "{page}");
    let mut titles: Vec<_> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["title"])
        .collect();
    titles.sort_by_key(ToString::to_string);
    assert_eq!(titles, ["Lake revised", "River"]);
    let undo = page["undo"]["change"].clone();
    intake_job(
        &mut engine,
        &mut transcript,
        intake_change(json!({"action":"undo","change":undo})),
    );
    engine.call("home/overview", json!({"language":"en-US"}));
    assert_eq!(engine.call("home/browse", query)["total"], 0);
    assert_eq!(std::fs::read_to_string(&library).unwrap(), before);
    engine.close();
}

#[test]
fn shell_replies_are_captured_for_the_shells() {
    let home = Home::new();
    let library = home.0.path().join("invented.bib");
    std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
    let mut private = PrivateEngine::start_for_maintenance(&home);
    let engine = &mut private;
    let mut transcripts: Vec<(&str, Vec<Value>)> = Vec::new();
    let reply = |frames: &[Value]| frames[1]["engine"].clone();
    transcripts.push((
        "settings-read",
        shell_turn(engine, "settings/read", json!({"operation":"read"})),
    ));
    assert_eq!(reply(&transcripts[0].1)["result"]["editor_endpoint"]["on"], false);
    assert_eq!(
        reply(&transcripts[0].1)["result"]["about_links"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    let chosen = json!({"operation":"choose-file","file":library});
    transcripts.push((
        "settings-change.choose-file",
        shell_turn(engine, "settings/change", chosen),
    ));
    let missing_file = home.0.path().join("missing.bib");
    let missing = json!({"operation":"choose-file","file":missing_file});
    transcripts.push((
        "settings-change.refused",
        shell_turn(engine, "settings/change", missing),
    ));
    let notes = home.0.path().join("notes.txt");
    std::fs::write(&notes, "just some invented words\n").unwrap();
    let not_a_library = json!({"operation":"choose-file","file":notes});
    transcripts.push((
        "settings-change.not-a-library",
        shell_turn(engine, "settings/change", not_a_library),
    ));
    let dark = json!({"operation":"set","key":"appearance","value":"dark"});
    transcripts.push(("settings-change", shell_turn(engine, "settings/change", dark)));
    let peek = json!({"operation":"set","key":"preview_panel","value":true});
    let saved = shell_turn(engine, "settings/change", peek);
    assert_eq!(reply(&saved)["result"]["preferences"]["preview_panel"], true);
    let key = json!({"operation":"set-key","row":"key-peek","binding":"F8"});
    transcripts.push(("settings-change.set-key", shell_turn(engine, "settings/change", key)));
    transcripts.push((
        "picker-hello",
        shell_turn(engine, "picker/hello", json!({"language":"en-US"})),
    ));
    transcripts.push((
        "settings-file",
        shell_turn(engine, shell_action(ActionId::SettingsFile), json!({})),
    ));
    // Reading the updater never goes online; a local build is never offered one.
    transcripts.push((
        "app-updates",
        shell_turn(engine, shell_action(ActionId::Updates), json!({"kind": "read"})),
    ));
    // A blocked settings path must refuse policy reads and writes. After
    // repair, the same connection can reconcile without starting a check.
    {
        let failed = Home::new();
        let path = failed.config().join(PICKER_PROFILE).join("settings.json");
        std::fs::create_dir_all(&path).unwrap();
        let mut updater = PrivateEngine::start(&failed);
        for (name, request) in [
            ("app-updates.read-failed", json!({"kind":"read"})),
            ("app-updates.write-failed", json!({"kind":"set-checks","on":true})),
        ] {
            let turn = shell_turn(&mut updater, "app/updates", request);
            assert!(reply(&turn)["error"]["data"]["text"].is_string(), "{turn:?}");
            transcripts.push((name, turn));
        }
        std::fs::remove_dir(path).unwrap();
        updater.call("app/updates", json!({"kind":"set-checks","on":true}));
        let recovered = shell_turn(&mut updater, "app/updates", json!({"kind":"read"}));
        assert_eq!(reply(&recovered)["result"]["checks"], true);
        transcripts.push(("app-updates.recovered", recovered));
        updater.close();
    }
    // A preview of what the overview offers: one change set for the Review Changes view, nothing written.
    let entries = std::fs::read_to_string(&library).unwrap();
    std::fs::write(&library, entries.replace("Invented Lantern", "Invented DNA Lantern")).unwrap();
    let (tidying, offer) = tidy(engine, &library);
    assert_eq!(tidying["changes"]["entries"].as_array().unwrap().len(), 1, "{tidying}");
    transcripts.push((
        "bib-run",
        shell_turn(engine, "bib/run", json!({"action":"offered","offer":offer})),
    ));
    std::fs::write(&library, entries).unwrap();
    let formats = shell_turn(engine, "settings/catalogue", json!({"catalogue":"styles"}));
    assert!(
        reply(&formats)["result"]["options"]
            .as_array()
            .is_some_and(|options| options.iter().any(|style| style["id"] == "apa")),
        "{formats:?}"
    );
    transcripts.push(("settings-catalogue", formats));
    let backup_file = home.0.path().join("invented-backup.json");
    let export = shell_turn(
        engine,
        "settings/change",
        json!({"operation":"enter","entry":{"kind":"export-settings","replace":false},"text":backup_file}),
    );
    assert!(backup_file.is_file());
    transcripts.push(("settings-change.export", export));
    transcripts.push((
        "settings-change.import",
        shell_turn(
            engine,
            "settings/change",
            json!({"operation":"enter","entry":{"kind":"import-settings"},"text":backup_file}),
        ),
    ));
    // Each form from the declared menu opens the same template offline and online.
    use ibis_engine::settings::declaration::{HelpCommand, Platform, help};
    for item in help(Platform::HERE) {
        if let HelpCommand::Feedback { form, fallback } = item.command {
            let feedback = shell_turn(
                engine,
                shell_action(ActionId::Feedback),
                json!({"kind":form,"os_version":"10.0.26100.0"}),
            );
            let url = feedback[1]["engine"]["result"]["url"].as_str().unwrap();
            assert!(url.starts_with(&format!("{fallback}&version=Ibis+")), "{url}");
            assert!(!url.contains(&*home.0.path().to_string_lossy()), "{url}");
            if form == ibis_core::contract::diagnostics::FeedbackKind::Problem {
                transcripts.push(("app-feedback", feedback));
            }
        }
    }
    let reset = json!({"operation":"reset-all"});
    let turn = shell_turn(engine, "settings/change", reset);
    assert_eq!(
        reply(&turn)["result"]["preferences"]["appearance"],
        "system",
        "{turn:?}"
    );
    assert!(
        reply(&turn)["result"]["libraries"][0].is_object(),
        "the library stays: {turn:?}"
    );
    assert_eq!(reply(&turn)["result"]["preferences"]["preview_panel"], false);
    let undo = reply(&turn)["result"]["reset_undo"].clone();
    assert_eq!(undo["seconds"], 6);
    let file = reply(&turn)["result"]["file"]["path"].as_str().unwrap().to_owned();
    let backup = Path::new(&file).with_extension("json.bak");
    let before_reset = std::fs::read(&backup).unwrap();
    let former: Value = serde_json::from_slice(&before_reset).unwrap();
    assert_eq!(former["appearance"], "dark");
    transcripts.push(("settings-change.reset-all", turn));
    let restore = shell_turn(
        engine,
        "settings/change",
        json!({"operation":"undo-reset","token":undo["token"]}),
    );
    assert_eq!(reply(&restore)["result"]["preferences"]["appearance"], "dark");
    assert_eq!(reply(&restore)["result"]["preferences"]["preview_panel"], true);
    assert_eq!(std::fs::read(&backup).unwrap(), before_reset);
    transcripts.push(("settings-change.undo-reset", restore));
    transcripts.push((
        "settings-search",
        shell_turn(engine, "settings/search", json!({"query":"library"})),
    ));
    let app = json!({"app":"com.example.writer"});
    transcripts.push((
        "picker-capture-policy",
        shell_turn(engine, "picker/capture-policy", app),
    ));
    engine.call("changes/subscribe", json!({}));
    let open = json!({"app":"com.example.writer","language":"en-US"});
    let opened = shell_turn(engine, "library/open", open);
    let revision = reply(&opened)["result"]["revision"].clone();
    transcripts.push(("library-open", opened));
    let typed = shell_turn(
        engine,
        "picker/typed",
        json!({"opening":revision,"number":1,"text":"lantern"}),
    );
    transcripts.push(("picker-typed", typed));
    let first = engine.drawing(&revision, 1, true);
    assert_eq!(first["citation"]["references"][0]["label"], "Invented Lantern");
    transcripts.push((
        "picker-press.add",
        shell_turn(engine, "picker/press", press_button(&first, "add")),
    ));
    let both = engine.search(&revision, 2, "bridge");
    assert_eq!(both["citation"]["references"].as_array().unwrap().len(), 2);
    transcripts.push((
        "picker-press",
        shell_turn(engine, "picker/press", press_button(&both, "copy")),
    ));
    let task = desktop_event(engine, "task")["task"].take();
    assert_eq!(task["task"]["delivery"]["action"], "copy");
    assert_eq!(task["task"]["delivery"]["text"], "[@lantern; @bridge]");
    transcripts.push((
        "picker-done",
        shell_turn(engine, "picker/done", receipt(&task, "copied")),
    ));
    // Valid messages on a connection which never opened this picker.
    let mut unopened = PrivateEngine::start(&home);
    for (name, method, params) in [
        (
            "picker-typed.refused",
            "picker/typed",
            json!({"opening":revision,"number":2,"text":"atlas"}),
        ),
        ("picker-press.refused", "picker/press", press_button(&both, "copy")),
        ("picker-done.refused", "picker/done", receipt(&task, "copied")),
    ] {
        transcripts.push((name, shell_turn(&mut unopened, method, params)));
    }
    unopened.close();
    let place = json!({
        "placement":"sentence", "size":"standard",
        "area":{"x":0,"y":0,"width":1440,"height":900},
        "sentence":{"x":300,"y":400,"width":2,"height":18}
    });
    let placed = shell_turn(engine, "picker/place", place);
    assert_eq!(reply(&placed)["result"]["placement"], "sentence");
    transcripts.push(("picker-place", placed));

    transcripts.push((
        "write-lookup",
        shell_turn(
            engine,
            "write/lookup",
            json!({
                "operation":task["id"]
            }),
        ),
    ));

    let manuscript = home.0.path().join("invented.md");
    std::fs::write(&manuscript, "Read [@lantern] and [@missing].\n").unwrap();
    let mut window = shell_turn(engine, "home/model", json!({"language":"en-US"}));
    let overview = shell_turn(
        engine,
        "home/overview",
        json!({"language":"en-US", "library_file":library}),
    );
    let result = reply(&overview);
    assert_eq!(result["result"]["path"], json!(library));
    let actions = result["result"]["actions"].as_array().expect("Home overview actions");
    assert!(
        actions
            .iter()
            .any(|action| action["label_id"] == "home-tidy-file" && action["target"]["command"] == "change"),
        "{result}"
    );
    window.extend(overview);
    let browse = shell_turn(
        engine,
        "home/browse",
        json!({"language":"en-US","select_all":true,
        "query":{"query":"lantern","offset":0}}),
    );
    let page = reply(&browse);
    assert_eq!(page["result"]["total"], 1, "{page}");
    let selected = &page["result"]["selection"][0];
    assert_eq!(*selected, page["result"]["rows"][0]["item"]);
    window.extend(browse);
    let record = shell_turn(engine, "home/record", json!({"language":"en-US"}));
    assert!(reply(&record)["result"]["fields"].is_array(), "{}", reply(&record));
    window.extend(record);
    window.extend(shell_turn(
        engine,
        "home/browse",
        json!({"language":"en-US",
        "query":{"query":"","offset":0,"selected":selected}}),
    ));
    let mut window_engine = PrivateEngine::start(&home);
    let subscription = shell_turn(&mut window_engine, "changes/subscribe", json!({}));
    window.extend(subscription);
    let started = shell_turn(
        &mut window_engine,
        "home/start",
        json!({
            "language":"en-US", "library_file":library, "work":{"action":"open-document","path":manuscript}
        }),
    );
    let job = json!({"id":reply(&started)["result"]["id"]});
    window.extend(started);
    let finished = loop {
        let change = desktop_event(&mut window_engine, "job");
        let state = &change["job"];
        assert_eq!(state["id"], job["id"]);
        if state["running"] == false {
            break state.clone();
        }
    };
    assert_eq!(finished["opened_document"]["path"], json!(manuscript));
    assert_eq!(finished["opened_document"]["name"], "invented.md");
    assert_eq!(finished["result"]["report"]["findings"][0]["place"]["line"], 1);
    let cancelled = shell_turn(&mut window_engine, "home/cancel", job);
    assert_eq!(reply(&cancelled)["result"], finished);
    window.extend(cancelled);
    window.extend(shell_turn(&mut window_engine, "home/cancel", json!({"id":0})));
    // A file the Share sheet did not make is never saved anywhere.
    let copy = home.0.path().join("copy.bib");
    let refused = shell_turn(
        &mut window_engine,
        "home/save-share",
        json!({"language":"en-US","path":library,"destination":copy,"replace":true}),
    );
    assert!(refused[1]["engine"]["result"]["problem"].is_string());
    assert!(!copy.exists());
    window.extend(refused);
    let proposal = intake_job(
        &mut window_engine,
        &mut window,
        read_intake(json!([]), "@book{reed,title={Invented Reed}}"),
    );
    assert_eq!(proposal["card"]["rows"][0]["tick"]["on"], true, "{proposal}");
    let saved = intake_job(&mut window_engine, &mut window, save_ticked(&proposal));
    assert_eq!(saved["outcome"], "library-changed");
    window_engine.close();
    transcripts.push(("home-model.document", window));

    let libraries = engine.call(
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"spotlight-libraries"})),
    );
    assert_eq!(libraries["libraries"][0]["enabled"], false);
    let library_id = &libraries["libraries"][0]["id"];
    let grant = shell_turn(
        engine,
        "system/spotlight-change",
        json!({"library":library_id,"enabled":true}),
    );
    assert_eq!(reply(&grant)["result"]["enabled"], true);
    transcripts.push(("system-spotlight-change", grant));
    assert_eq!(libraries["libraries"][0]["shortcuts"], false);
    let allowed = shell_turn(
        engine,
        "system/shortcuts-change",
        json!({"library":library_id,"enabled":true}),
    );
    assert_eq!(reply(&allowed)["result"]["enabled"], true);
    transcripts.push(("system-shortcuts-change", allowed));
    let search = shell_turn(
        engine,
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"search","query":"lantern"})),
    );
    assert_eq!(reply(&search)["result"]["references"][0]["title"], "Invented Lantern");
    transcripts.push(("system-action", search));
    let checked = shell_turn(
        engine,
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"verify-citations", "text":"Read [@lantern] and [@missing]."})),
    );
    assert_eq!(reply(&checked)["result"]["review"]["rows"][0]["status"], "in-library");
    transcripts.push(("system-action.verify-citations", checked));
    let additions = shell_turn(
        engine,
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"ai-additions"})),
    );
    assert_eq!(reply(&additions)["result"]["state"]["unreviewed"], json!([]));
    transcripts.push(("system-action.ai-additions", additions));
    let keep = shell_turn(
        engine,
        "system/reference-change",
        json!({"action":"review-ai-addition", "decision":{"choice":"keep-all","ids":[]}}),
    );
    assert_eq!(reply(&keep)["result"]["completed"], true);
    transcripts.push(("system-reference-change", keep));
    let integrations = shell_turn(
        engine,
        shell_action(ActionId::Integration),
        json!({"language":"en-US","action":{"action":"obsidian-status"}}),
    );
    assert_eq!(reply(&integrations)["result"]["vaults"], json!([]));
    transcripts.push(("system-integration", integrations));
    let repair = shell_turn(engine, shell_action(ActionId::Maintenance), json!({"action":"repair"}));
    assert_eq!(reply(&repair)["result"]["applied"], false);
    transcripts.push(("system-maintenance", repair));

    let mut reader = PrivateEngine::start(&home);
    reader.call("changes/subscribe", json!({}));
    let missing = home.0.path().join("invented-missing.pdf");
    let open = shell_turn(
        &mut reader,
        "preview/open",
        json!({"target":{"kind":"file","path":missing}}),
    );
    let job = reply(&open)["result"]["job"].as_u64().unwrap();
    transcripts.push(("preview-open", open));
    let event = desktop_event(&mut reader, "preview");
    assert_eq!(event["job"], job);
    assert_eq!(event["reply"]["kind"], "failure");
    assert_eq!(event["reply"]["message"], "Can’t find this PDF");
    let doc = 0;
    reader.close();
    for (name, method, params) in [
        ("preview-keys", "preview/keys", json!({})),
        ("preview-words", "preview/words", json!({})),
        ("preview-close", "preview/close", json!({"doc":doc})),
        ("preview-cancel", "preview/cancel", json!({"job":job})),
        ("preview-page", "preview/page", json!({"doc":doc,"page":1})),
        ("preview-outline", "preview/outline", json!({"doc":doc})),
        ("preview-tile", "preview/tile", json!({"doc":doc,"page":1,"scale":1000})),
        ("preview-release", "preview/release", json!({"doc":doc,"lease":1})),
        ("preview-text", "preview/text", json!({"doc":doc,"page":1})),
        ("preview-find", "preview/find", json!({"doc":doc,"question":1})),
        ("preview-go-to", "preview/go-to", json!({"doc":doc,"printed":"xiv"})),
        ("preview-highlights", "preview/highlights", json!({"doc":doc})),
        (
            "preview-select",
            "preview/select",
            json!({"doc":doc,"from":{"page":1,"x":0,"y":0},
            "to":{"page":1,"x":300,"y":300},"mode":"text"}),
        ),
        (
            "preview-act",
            "preview/act",
            json!({"doc":doc,"action":"cite","page":1,"screen":0}),
        ),
        (
            "preview-link",
            "preview/link",
            json!({"doc":doc,"turn":1,"command":{"kind":"confirm"}}),
        ),
        (
            "preview-place",
            "preview/place",
            json!({"doc":doc,"input":{"kind":"show"}}),
        ),
    ] {
        transcripts.push((name, shell_turn(engine, method, params)));
    }

    let practice = engine.call(
        "library/open",
        json!({"language":"en-US","practice":{"language":"en-US"}}),
    );
    let sample = engine.search(&practice["revision"], 1, "shannon");
    let paper = json!({"citations":[[{"item":sample["citation"]["references"][0]["item"]}]],"output":"ieee"});
    transcripts.push((
        "picker-practice-paper",
        shell_turn(engine, "picker/practice-paper", paper),
    ));
    let start = json!({"action":{"kind":"start","first_run":true,"question":true}});
    transcripts.push(("welcome-step", shell_turn(engine, "welcome/step", start)));
    private.close();

    // The report on an engine of its own, before any library or refusal.
    let report_home = Home::new();
    let mut reporting = PrivateEngine::start(&report_home);
    let shell = json!({
        "system":"macos","app_version":"0.0.1-invented","app_build":"1.1-invented","os_version":"26.1",
        "last_connection_error":"no-engine","paste_permission":true,"secure_input":false,"shortcut_registered":true,
        "updates":{"staged":false,"last_grant_check":{
            "from_build":"1.0-invented","to_build":"1.1-invented","before":true,"after":true,"at_ms":1_764_000_000_000_u64
        }},
        "deliveries":[
            {"app":"com.example.writer","app_version":"14.2","effect":{"outcome":"paste-sent"}},
            {"app":"com.example.notes","effect":{"outcome":"copied","reason":"secure-input"}}
        ]
    });
    transcripts.push((
        "diagnostics-report",
        shell_turn(
            &mut reporting,
            shell_action(ActionId::Diagnostics),
            json!({"shell":shell}),
        ),
    ));
    reporting.close();

    let mut desktop = PrivateEngine::start(&home);
    let waiting = shell_turn(&mut desktop, "changes/subscribe", json!({"desktop": true}));
    desktop_event(&mut desktop, "ai-additions");
    desktop.close();
    transcripts.push(("changes-subscribe.desktop", waiting));
    transcripts.push(("picker-project-undo.append", project_transcript()));
    transcripts.push(("settings-ai.connections", ai_settings_turns()));
    let mut subscriber = PrivateEngine::start(&home);
    transcripts.push((
        "changes-subscribe",
        shell_turn(&mut subscriber, "changes/subscribe", json!({})),
    ));
    subscriber.close();
    shell_replies::check_and_write(&transcripts);
}

fn system_action(action: Value) -> Value {
    json!({"language":"en-US","action":action})
}

fn ai_settings_turns() -> Vec<Value> {
    let home = Home::new();
    let root = home.0.path();
    let codex = root.join("invented-codex");
    let bin = root.join("empty-bin");
    std::fs::create_dir(&codex).unwrap();
    std::fs::create_dir(&bin).unwrap();
    let config = codex.join("config.toml");
    let original = "# invented settings\nmcp_servers = { other = { command = \"invented\" } }\n";
    std::fs::write(&config, original).unwrap();
    let mut engine = PrivateEngine::spawn(
        home.command()
            .arg("__picker_stdio")
            .env("USERPROFILE", root)
            .env("CODEX_HOME", &codex)
            .env("COPILOT_HOME", root.join("invented-copilot"))
            .env("PATH", bin),
    );
    let codex_row = |result: &Value| {
        result["apps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|app| app["id"] == "codex")
            .unwrap()
            .clone()
    };
    let read = shell_turn(&mut engine, "settings/ai", json!({}));
    let shown = &read[1]["engine"]["result"];
    let first = codex_row(shown);
    let request = &first["action"]["request"];
    assert_eq!(first["status"], "Not connected");
    assert_eq!(request["operation"], "connect");
    let setup: Value = serde_json::from_str(shown["setup"].as_str().unwrap()).unwrap();
    let command = setup["mcpServers"]["ibis"]["command"].as_str().unwrap();
    assert!(Path::new(command).is_absolute());
    assert_eq!(setup["mcpServers"]["ibis"]["args"], json!(["mcp", "--app-libraries"]));

    let edited = original.replace(
        " } }",
        " }, ibis = { command = \"another\", env = { TOKEN = \"invented-value\" } } }",
    );
    std::fs::write(&config, &edited).unwrap();
    let stale = shell_turn(&mut engine, "settings/ai-change", request.clone());
    let refreshed = &stale[1]["engine"]["result"];
    assert!(refreshed["outcome"].as_str().unwrap().contains("settings changed"));
    assert!(!refreshed.to_string().contains("invented-value"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), edited);

    let replace = codex_row(refreshed)["action"]["request"].clone();
    let connected = shell_turn(&mut engine, "settings/ai-change", replace);
    let remove = codex_row(&connected[1]["engine"]["result"])["action"]["request"].clone();
    assert_eq!(remove["operation"], "remove");
    let saved = std::fs::read_to_string(&config).unwrap();
    // TOML writes a Windows path as a literal string, elsewhere as a basic one.
    assert!(
        saved.contains(&format!("command = {}", json!(command))) || saved.contains(&format!("command = '{command}'")),
        "{saved}"
    );
    assert_eq!(
        std::fs::read_to_string(codex.join("config.toml.ibis-backup-1")).unwrap(),
        edited
    );

    let removed = shell_turn(&mut engine, "settings/ai-change", remove);
    assert_eq!(codex_row(&removed[1]["engine"]["result"])["status"], "Not connected");
    let left = std::fs::read_to_string(&config).unwrap();
    assert!(left.starts_with("# invented settings\nmcp_servers = { other = { command = \"invented\" }"));
    assert!(!left.contains("ibis"));
    engine.close();
    [read, stale, connected, removed].concat()
}

/// The hand-written wire examples, each on a private engine of its own: the
/// refusals and the held delivery the shells rely on.
#[test]
fn shell_wire_examples_hold_on_a_private_engine() {
    for (name, frames) in shell_replies::examples() {
        let home = Home::new();
        let library = home.0.path().join("invented.bib");
        std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
        let mut aliases = std::collections::BTreeMap::from([
            ("$library".to_owned(), json!(library)),
            ("$missing".to_owned(), json!(home.0.path().join("missing.bib"))),
        ]);
        let mut engine = PrivateEngine::start(&home);
        for (index, frame) in frames.iter().enumerate() {
            let at = format!("{name} frame {index}");
            if let Some(shell) = frame.get("shell") {
                write_frame(&mut engine.input, &shell_replies::fill(shell, &aliases, &at)).unwrap();
            } else {
                let reply = read_response_frame(&mut engine.output).unwrap().unwrap();
                shell_replies::expect(&frame["engine"], &reply, &mut aliases, &at);
            }
        }
        engine.close();
    }
}

fn picker_references(scene: &Value) -> impl Iterator<Item = &Value> {
    scene["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|section| section["rows"].as_array().into_iter().flatten())
        .filter(|row| row["command"].is_null() && row["citation"].is_null())
}

#[test]
fn a_warm_picker_copies_as_the_private_engine_does() {
    for warm in [false, true] {
        let home = Home::new();
        let _daemon = warm.then(|| home.daemon());
        let mut shell = window(&home, warm).unwrap();
        shell.call("changes/subscribe", json!({}));
        let open = shell.call("library/open", json!({"language":"en-US","file":home.library()}));
        assert!(open.get("state").is_none());
        let scene = shell.search(&open["revision"], 1, "lantern, p. 14");
        shell.press(&scene, "copy");
        let task = desktop_event(&mut *shell, "task")["task"].take();
        let delivery = &task["task"]["delivery"];
        assert_eq!(delivery["action"], "copy");
        assert_eq!(delivery["text"], scene["citation"]["text"]);
        assert!(delivery["text"].as_str().unwrap().contains("14"));
        shell.done(&task, "copied");
        shell.done(&task, "copied");
        shell.press(&scene, "copy");
        let after = shell.drawing(&open["revision"], 1, false);
        assert!(after["citation"].is_null());
        shell.finish();
    }
}

#[test]
fn a_pane_holds_one_picker_session_by_its_own_id() {
    let home = std::sync::Arc::new(Home::new());
    let library = home.library().canonicalize().unwrap();
    let config = home.config();
    let profile = config.join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("settings.json"),
        json!({"schema_version":2,"library":{"bibtex":library}}).to_string(),
    )
    .unwrap();
    let _daemon = Process(
        home.command()
            .env("IBIS_CONFIG_DIR", &config)
            .arg("daemon")
            .spawn()
            .unwrap(),
    );
    drop(home.connect(Path::new(IBIS)));
    let shells = ibis::PaneShells::new(Some(home.endpoint()));
    let session = "invented-pane-0001";
    let call = |id: u64, method: &str, params: Value| {
        shells
            .call(&json!({"session":session,"frame":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}))
            .unwrap_or_else(|| panic!("pane disconnected during {method}"))
    };
    let open = call(
        1,
        "library/open",
        json!({"language":"en-US","presentation":{"word_pane":true}}),
    );
    let opening = &open["result"]["revision"];
    assert!(opening.is_number());
    let changes = shells.follow(&json!({"session":session})).ok().unwrap();
    let next = |kind: &str| loop {
        let news = changes.recv().unwrap();
        if news["kind"] == kind {
            break news[kind].clone();
        }
    };
    let initial = next("scene");
    shells.release_idle(Duration::ZERO);
    call(
        2,
        "picker/press",
        json!({"opening":opening,"scene":initial["number"],"what":{"touch":"document-style","id":"apa"}}),
    );
    call(
        3,
        "picker/typed",
        json!({"opening":opening,"number":1,"text":"lantern, p. 14"}),
    );
    let offer = loop {
        let scene = next("scene");
        if scene["field"]["typed"] == 1 && scene["main"].is_string() {
            break scene;
        }
    };
    call(4, "picker/press", press_button(&offer, "cite"));
    let task = next("task");
    assert_eq!(task["task"]["delivery"]["word"]["style"], "apa");
    assert!(task["task"]["delivery"]["text"].as_str().unwrap().contains("14"));
    let done = call(5, "picker/done", receipt(&task, "word-inserted"));
    assert!(done["result"].is_object());
    assert!(shells.call(&json!({"session":"short","frame":{}})).is_none());
    assert!(
        shells
            .call(&json!({"session":session,"frame":{"method":"settings/read","params":{}}}))
            .is_none()
    );
    shells.revoke();
    assert!(shells.follow(&json!({"session":session})).is_err());
}

#[test]
fn news_follows_what_stands_on_private_and_linked_pickers() {
    for warm in [false, true] {
        let home = Home::new();
        let _daemon = warm.then(|| home.daemon());
        let mut engine = window(&home, warm).unwrap();
        engine.call("changes/subscribe", json!({}));
        let paste = desktop_event(&mut *engine, "settings")["preferences"]["paste"]
            .as_bool()
            .unwrap();
        let set = (!paste).to_string();
        let edit = home
            .command()
            .args(["settings", "set", "paste", &set])
            .output()
            .unwrap();
        assert!(edit.status.success(), "{edit:?}");
        assert_eq!(desktop_event(&mut *engine, "settings")["preferences"]["paste"], !paste);
        engine.finish();
    }
}

/// Which methods a picker connection answers: every shell method and nothing
/// else, on its own engine and on the warm one; while practising, only an
/// opening or the practice.
#[test]
fn picker_connections_answer_the_shell_methods_and_refuse_the_rest() {
    use ibis_engine::ShellMethod;
    const UNKNOWN: i64 = -32601;
    for warm in [false, true] {
        let home = Home::new();
        let _daemon = warm.then(|| home.daemon());
        let mut engine = window(&home, warm).unwrap();
        let mut code = |method: &str| engine.reply(method, json!({"invented":true}))["error"]["code"].clone();
        for method in ShellMethod::ALL {
            assert_ne!(code(method.as_str()), UNKNOWN, "warm={warm} {}", method.as_str());
        }
        for method in ["search", "cite", "schema", "picker/unknown"] {
            assert_eq!(code(method), UNKNOWN, "warm={warm} {method}");
        }
        engine.finish();
    }
}

/// The overview's offer to tidy this library, and its preview.
fn tidy(engine: &mut PrivateEngine, library: &Path) -> (Value, Value) {
    let overview = engine.call("home/overview", json!({"language":"en-US", "library_file":library}));
    let actions = overview["actions"].as_array().unwrap();
    let action = actions.iter().find(|action| action["label_id"] == "home-tidy-file");
    let offer = action.unwrap()["target"]["offer"].clone();
    let preview = engine.call("bib/run", json!({"action":"offered","offer":offer}));
    (preview, offer)
}

#[test]
fn lost_bib_reply_recovers_its_exact_undo_after_restart() {
    let home = Home::new();
    let path = home.library();
    std::fs::write(&path, LANTERN.replace("Invented Lantern", "Invented DNA Lantern")).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut writer = PrivateEngine::start(&home);
    let (preview, _) = tidy(&mut writer, &path);
    let operation = &preview["changes"]["confirm"];
    assert!(operation.is_string(), "{preview}");
    let params = &preview["apply"];
    write_frame(
        &mut writer.input,
        &json!({"jsonrpc":"2.0", "id":writer.next, "method":"bib/run", "params":params}),
    )
    .unwrap();
    // The private engine exits with the reply still unread.
    writer.close();
    let applied = std::fs::read(&path).unwrap();
    assert_ne!(applied, before);

    let mut reader = PrivateEngine::start(&home);
    let wrong = reader.reply("write/lookup", json!({"operation":"e".repeat(32)}));
    assert_eq!(wrong["error"]["data"]["code"], "not-found");
    let recovered = reader.call("write/lookup", json!({"operation":operation}));
    let outcome = &recovered["outcome"];
    assert_eq!(outcome["target"], "bibtex");
    assert_eq!(outcome["status"], "committed");
    assert_eq!(std::fs::read(&path).unwrap(), applied);
    let undo = json!({"action":"undo", "path":path, "token":outcome["undo"]});
    assert_eq!(reader.call("bib/run", undo.clone())["outcome"], "undone");
    assert_eq!(reader.call("bib/run", undo)["outcome"], "refused");
    let last = reader.call("write/lookup", json!({"operation":outcome["undo"]}));
    assert_eq!(last["outcome"]["status"], "undone");
    assert_eq!(std::fs::read(path).unwrap(), before);
    reader.close();
}

#[test]
fn native_picker_practice_keeps_the_sample_out_of_delivery_and_saved_state() {
    let home = Home::new();
    let mut shell = PrivateEngine::start(&home);
    shell.call("changes/subscribe", json!({}));
    let open = shell.call(
        "library/open",
        json!({"language":"en-US","practice":{"language":"en-US","output":"apa"}}),
    );
    let scene = shell.search(&open["revision"], 1, "shannon");
    shell.press(&scene, "cite");
    let task = desktop_event(&mut shell, "task")["task"].take();
    assert_eq!(task["task"]["task"], "practice-complete");
    assert_eq!(task["task"]["citation"], scene["citation"]["text"]);
    assert_eq!(task["task"]["items"].as_array().unwrap().len(), 1);
    shell.call("picker/done", json!({"id":task["id"],"outcome":{"outcome":"done"}}));
    shell.close();
    assert!(!home.config().join(PICKER_PROFILE).join("picker-draft.json").exists());
}

#[test]
fn a_project_is_made_and_changed_from_its_settings_page() {
    let home = Home::new();
    let bib = home.0.path().join("refs.bib");
    std::fs::write(&bib, "").unwrap();
    let mut engine = PrivateEngine::start(&home);
    let page = |engine: &mut PrivateEngine, target: Value| {
        let page = settings_page(engine, target, None);
        (page["number"].clone(), settings_rows(&page))
    };
    let list = json!({"kind":"projects"});
    let atlas = json!({"kind":"project","name":"Atlas"});
    let name = |name: &str, existing: Value| json!({"operation":"enter","entry":{"kind":"project-name","existing":existing},"text":name});

    let (_, empty) = page(&mut engine, list.clone());
    assert_eq!(empty.len(), 1, "a project can be made: {empty:?}");
    let new = &empty[0]["parts"][0]["id"];
    settings_change(&mut engine, json!({"act":"enter","id":new,"text":" Atlas "}));
    let taken = engine.reply("settings/change", name("atlas", Value::Null));
    assert_eq!(taken["error"]["data"]["reason"], "project-name", "{taken}");
    let (screen, rows) = page(&mut engine, list.clone());
    let open = settings_act(
        &mut engine,
        json!({"act":"press","screen":screen,"id":rows[0]["parts"][0]["id"]}),
    );
    assert_eq!(open["detail"], atlas);

    let (screen, formats) = page(&mut engine, json!({"kind":"project-format","name":"Atlas"}));
    let pandoc = settings_row(&formats, "pandoc");
    settings_change(
        &mut engine,
        json!({"act":"press","screen":screen,"id":pandoc["parts"][0]["id"]}),
    );
    assert_eq!(page(&mut engine, atlas.clone()).1.len(), 4, "nothing to add to yet");
    let file = json!({"operation":"enter","entry":{"kind":"project-file","name":"Atlas"},"text":bib});
    engine.call("settings/change", file);
    let (_, rows) = page(&mut engine, atlas.clone());
    let append = &rows[3]["parts"][0];
    assert_eq!(append["on"], true, "a chosen file takes the cited references: {rows:?}");
    settings_change(&mut engine, json!({"act":"set","id":append["id"],"on":false}));
    let (_, rows) = page(&mut engine, atlas);
    let says = |row: &Value, value: &str| row["description"].as_str().unwrap().lines().any(|line| line == value);
    assert!(says(&rows[1], pandoc["label"].as_str().unwrap()), "{rows:?}");
    assert!(says(&rows[2], "refs.bib"), "{rows:?}");
    assert_eq!(rows[3]["parts"][0]["on"], false);

    engine.call("settings/change", name("Quay", json!("Atlas")));
    let (screen, rows) = page(&mut engine, json!({"kind":"project","name":"Quay"}));
    assert_eq!(rows[3]["parts"][0]["on"], false, "a new name changes nothing else");
    settings_change(
        &mut engine,
        json!({"act":"press","screen":screen,"id":rows[4]["parts"][0]["id"]}),
    );
    assert_eq!(page(&mut engine, list).1.len(), 1);
    engine.close();
}

#[test]
fn the_default_key_format_is_saved_separately_from_the_document_style() {
    let home = Home::new();
    let file = home.library();
    let mut engine = PrivateEngine::start(&home);
    let key_format = |engine: &mut PrivateEngine, query| {
        let page = settings_page(engine, json!({"kind":"default-key-format"}), Some(query));
        (page["number"].clone(), settings_rows(&page))
    };
    engine.call(
        "settings/change",
        json!({"operation":"set-default-format","format":"ieee"}),
    );
    let (screen, rows) = key_format(&mut engine, "typst");
    let row = settings_row(&rows, "typst");
    let changed = settings_change(
        &mut engine,
        json!({"act":"press","screen":screen,"id":row["parts"][0]["id"]}),
    );
    assert_eq!(changed["default_key_format"], "typst");
    assert_eq!(changed["default_format"], "ieee");
    let (_, no_style) = key_format(&mut engine, "chicago");
    settings_row(&no_style, "empty");
    let refused = engine.reply(
        "settings/change",
        json!({"operation":"set-default-key-format","format":"apa"}),
    );
    assert_eq!(refused["error"]["data"]["code"], "bad-input", "{refused}");
    engine.close();

    // An independent process uses the saved choice for a key-based destination.
    let citation = home
        .command()
        .arg("--file")
        .arg(&file)
        .args(["cite", "lantern", "--for-app", "obsidian.exe"])
        .output()
        .unwrap();
    assert!(citation.status.success(), "{citation:?}");
    assert_eq!(String::from_utf8_lossy(&citation.stdout).trim(), "@lantern");

    let mut reopened = PrivateEngine::start(&home);
    let (_, saved) = key_format(&mut reopened, "typst");
    assert_eq!(settings_row(&saved, "typst")["selected"], true);
    let reset = reopened.call(
        "settings/change",
        json!({"operation":"reset-row","row":"default-key-format"}),
    );
    assert!(reset["default_key_format"].is_null());
    assert_eq!(reset["default_format"], "ieee");
    reopened.close();
}

#[test]
fn picker_capture_policy_reads_current_settings_and_the_bound_app_grant() {
    use ibis_core::destination::{AppId, AppPaste, System};
    use ibis_engine::grants::Grants;
    use std::fs;

    let home = Home::new();
    let profile = home.config().join(PICKER_PROFILE);
    fs::create_dir_all(&profile).unwrap();
    let settings = profile.join("settings.json");
    let save = |paste| fs::write(&settings, json!({"schema_version": 2, "paste": paste}).to_string()).unwrap();
    save(true);
    let grants = Grants::beside(&settings);
    let app = |id: &str| AppId {
        system: ibis_engine::SYSTEM,
        id: id.into(),
    };
    let editor = app(match ibis_engine::SYSTEM {
        System::Macos => "com.apple.TextEdit",
        System::Windows => "winword.exe",
        _ => "org.example.OtherEditor",
    });
    let unlisted = app("org.example.InventedEditor");
    let identity = "1".repeat(64);
    let other_identity = "2".repeat(64);
    let mut engine = PrivateEngine::start(&home);
    let mut policy = |app: &AppId, identity: Option<&str>| {
        engine.call("picker/capture-policy", json!({"app":app.id,"identity":identity}))
    };

    assert_eq!(policy(&editor, None), json!({"enabled":true,"preference":null}));
    choose_delivery(&grants, &editor, AppPaste::CopyOnly, None).unwrap();
    assert_eq!(policy(&editor, None), json!({"enabled":true,"preference":"copy-only"}));
    // Linux paste permission is desktop-wide: no single program is approved.
    if ibis_engine::SYSTEM == System::Linux {
        assert!(choose_delivery(&grants, &unlisted, AppPaste::Paste, Some(&identity)).is_err());
        save(false);
    } else {
        choose_delivery(&grants, &unlisted, AppPaste::Paste, Some(&identity)).unwrap();
        assert_eq!(
            policy(&unlisted, Some(&identity)),
            json!({"enabled":true,"preference":"paste"})
        );
        assert_eq!(
            policy(&unlisted, Some(&other_identity)),
            json!({"enabled":true,"preference":null})
        );
        save(false);
        assert_eq!(
            policy(&unlisted, Some(&identity)),
            json!({"enabled":false,"preference":"paste"})
        );
    }

    fs::write(
        settings.with_extension("json.bak"),
        r#"{"schema_version":2,"paste":true}"#,
    )
    .unwrap();
    fs::write(&settings, b"broken settings").unwrap();
    let result = engine.reply("picker/capture-policy", json!({"app":unlisted.id,"identity":identity}));
    assert!(result["error"].is_object(), "{result}");
    save(true);
    fs::write(profile.join("apps.json"), b"broken grants").unwrap();
    let result = engine.reply("picker/capture-policy", json!({"app":editor.id}));
    assert!(result["error"].is_object(), "{result}");
    engine.close();
}

#[test]
fn pdf_scan_find_reports_missing_text_only_after_the_last_batch() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = Home::new();
    let mut reader = PrivateEngine::start(&home);
    reader.call("changes/subscribe", json!({}));
    let mut run = |method, params| {
        let reply = reader.call(method, params);
        let Some(job) = reply["job"].as_u64() else {
            return reply["value"].clone();
        };
        loop {
            let notice = read_response_frame(&mut reader.output).unwrap().unwrap();
            let event = &notice["params"];
            if event["job"] == job {
                break event["reply"]["value"].clone();
            }
        }
    };
    for (name, first, expected) in [
        ("scan.pdf", "", "Couldn’t search 3 PDF pages (1–3)"),
        ("mixed.pdf", "Lantern", "Couldn’t search 2 PDF pages (2–3)"),
    ] {
        let file = home.0.path().join(name);
        std::fs::write(&file, ibis_sources::pdf::invented::invented_pdf(&[first, "", ""], None)).unwrap();
        let doc = run("preview/open", json!({"target":{"kind":"file","path":file}}))["doc"]
            .as_u64()
            .unwrap();
        for query in ["harbour", "lantern"] {
            let start = run(
                "preview/place",
                json!({"doc":doc,"input":{"kind":"find","query":query,"anchored":false}}),
            );
            let batch = run("preview/find", json!({"doc":doc,"question":start["more"]}));
            assert!(batch["notice"].is_null());
            let next = run("preview/place", json!({"doc":doc,"input":{"kind":"show"}}));
            let last = run("preview/find", json!({"doc":doc,"question":next["more"]}));
            assert_eq!(last["done"], true);
            if first.is_empty() {
                assert_eq!(last["notice"], format!("This PDF has no text to search. {expected}"));
            } else if query == "harbour" {
                assert_eq!(last["notice"], format!("No matches. {expected}"));
            } else {
                assert_eq!(batch["hits"].as_array().unwrap().len(), 1);
                assert_eq!(last["notice"], expected);
            }
        }
    }
    reader.close();
}

#[test]
fn an_app_asks_to_change_a_project_and_only_a_person_can_say_yes() {
    let Some(ability) = crate::changes_a_project() else {
        return;
    };
    let tool = ability.id.replace('-', "_");
    let home = Home::new();
    let library = home.library();
    // The person picked the file through a link where the system has them.
    let real = home.0.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let destination = real.join("kept.bib");
    std::fs::write(&destination, "").unwrap();
    #[cfg(unix)]
    let picked = {
        std::os::unix::fs::symlink("real", home.0.path().join("via")).unwrap();
        std::os::unix::fs::symlink("kept.bib", real.join("project.bib")).unwrap();
        home.0.path().join("via/project.bib")
    };
    #[cfg(not(unix))]
    let picked = destination.clone();

    let cursor = home.0.path().join(".cursor");
    std::fs::create_dir(&cursor).unwrap();
    std::fs::write(cursor.join("mcp.json"), json!({
        "mcpServers":{"ibis":{"command":IBIS,"args":["mcp","--app-libraries","--settings-client","cursor"],"type":"stdio"}}
    }).to_string()).unwrap();

    let mut shell = PrivateEngine::start(&home);
    shell.call("settings/change", json!({"operation":"choose-file","file":library}));
    let named = json!({"operation":"enter","entry":{"kind":"project-name","existing":null},"text":"Invented project"});
    shell.call("settings/change", named);
    let chosen = json!({"operation":"enter","entry":{"kind":"project-file","name":"Invented project"},"text":picked});
    shell.call("settings/change", chosen);
    // All an app is ever told, its error output included.
    let told = std::cell::RefCell::new(String::new());
    let ask = |tool: &str, arguments: Value| {
        let mut process = home
            .command()
            .args(["mcp", "--app-libraries", "--settings-client", "cursor"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(process.stdin.take().unwrap(), "{}", json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":tool,
                "arguments":arguments,
                "_meta":{"io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,"io.modelcontextprotocol/clientCapabilities":{}}
            }
        })).unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success());
        for said in [&output.stdout, &output.stderr] {
            told.borrow_mut().push_str(&String::from_utf8_lossy(said));
        }
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let propose = || ask(&tool, json!({"refs":["lantern"],"project":"Invented project"}));
    let checked = ask("bib_check", json!({"path":picked}));
    assert_eq!(
        checked["result"]["structuredContent"]["findings"],
        json!([]),
        "{checked}"
    );
    // The project's one switch stops an app's additions as well as Ibis's own.
    let mut turn = |enabled: bool| {
        shell.call(
            "settings/change",
            json!({"operation":"set-project-append","name":"Invented project","enabled":enabled}),
        );
    };
    turn(false);
    let switched_off = propose();
    assert_eq!(switched_off["result"]["isError"], true, "{switched_off}");
    turn(true);
    shell.call(
        "settings/change",
        json!({"operation":"set-ai-adding","app":"cursor","enabled":false}),
    );
    assert_eq!(
        propose()["result"]["structuredContent"]["error"]["code"],
        "adding-disabled"
    );
    shell.call(
        "settings/change",
        json!({"operation":"set-ai-adding","app":"cursor","enabled":true}),
    );
    let mut desktop = PrivateEngine::start(&home);
    desktop.call("changes/subscribe", json!({"desktop":true}));
    let outcome = propose();
    let id = outcome["result"]["structuredContent"]["addition"]
        .as_str()
        .unwrap_or_else(|| panic!("{outcome}"));
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "");
    let read = json!({"language":"en-US","action":{"action":"ai-additions"}});
    // The proposal is made by another process. No timer or refresh request
    // should be needed even when it creates the journal directory.
    let pending = loop {
        let event = desktop_event(&mut desktop, "ai-additions");
        if !event["state"]["confirmations"][0].is_null() {
            break event;
        }
    };
    desktop.close();
    assert_eq!(pending["state"]["confirmations"][0]["id"], id);
    let explanation = pending["state"]["confirmations"][0]["explanation"].as_str().unwrap();
    for text in ["Invented project", "~/real/kept.bib"] {
        assert!(explanation.contains(text), "{explanation}");
    }
    let listed = |status: &str| {
        let answer = ask("additions", json!({}));
        let additions = answer["result"]["structuredContent"]["additions"].as_array().unwrap();
        let mine = additions.iter().find(|addition| addition["addition"] == id);
        assert_eq!(mine.unwrap()["status"], status, "{answer}");
    };
    listed("pending");
    let added = ask(
        "add_reference",
        json!({"fields":{"type":"book","title":"Invented Harbour"}}),
    );
    assert_eq!(added["result"]["structuredContent"]["status"], "pending", "{added}");
    ask("libraries", json!({}));
    // The link pointed elsewhere takes neither the project nor its permission.
    #[cfg(unix)]
    {
        let other = Home::new();
        std::fs::write(other.0.path().join("project.bib"), "").unwrap();
        std::fs::remove_file(home.0.path().join("via")).unwrap();
        std::os::unix::fs::symlink(other.0.path(), home.0.path().join("via")).unwrap();
        let moved = ask("bib_check", json!({"path":picked}));
        assert_eq!(moved["result"]["isError"], true, "{moved}");
    }

    let decide = |choice| json!({"action":"review-ai-addition","decision":{"choice":choice,"id":id}});
    assert_eq!(shell.call("system/reference-change", decide("add"))["completed"], true);
    listed("applied");
    let added = std::fs::read_to_string(&destination).unwrap();
    assert!(
        added.contains("@book{lantern,") && added.contains("Added by AI"),
        "{added}"
    );
    let status = shell.call("system/action", read.clone());
    assert_eq!(status["state"]["unreviewed"][0]["id"], id);
    assert_eq!(
        shell.call("system/reference-change", decide("remove"))["completed"],
        true
    );
    assert_eq!(shell.call("system/action", read)["state"]["unreviewed"], json!([]));
    listed("undone");
    assert!(std::fs::read_to_string(&destination).unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(&library).unwrap(), LANTERN);
    // The saved place is now reached through a link to another folder, or
    // gone: neither an open question nor a new one writes there.
    let open = propose();
    let open = open["result"]["structuredContent"]["addition"].as_str().unwrap();
    let before = home.0.path().join("before");
    std::fs::rename(&real, &before).unwrap();
    #[cfg(unix)]
    {
        let other = home.0.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("kept.bib"), "").unwrap();
        std::os::unix::fs::symlink("other", &real).unwrap();
    }
    let answer = shell.reply(
        "system/reference-change",
        json!({"action":"review-ai-addition","decision":{"choice":"add","id":open}}),
    );
    let said = answer["error"]["data"]["text"].as_str().unwrap();
    let advice = if cfg!(unix) {
        "Choose the file again"
    } else {
        "still in place"
    };
    assert!(said.contains(advice), "{answer}");
    let refused = propose();
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    // Nor does a project saved again, its .bib left as it is.
    shell.call(
        "settings/change",
        json!({"operation":"set-project-format","name":"Invented project","format":"apa"}),
    );
    for enabled in [false, true] {
        shell.call(
            "settings/change",
            json!({"operation":"set-project-append","name":"Invented project","enabled":enabled}),
        );
    }
    let refused = propose();
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    for file in [before.join("kept.bib"), destination.clone()] {
        assert_eq!(std::fs::read_to_string(file).unwrap_or_default(), "");
    }
    // The review shows the person the whole place. The app never learns it.
    let told = told.take();
    let folder = home.0.path().file_name().unwrap().to_str().unwrap();
    for place in ["kept.bib", "invented.bib", folder] {
        assert!(!told.contains(place), "{place}: {told}");
    }
    shell.close();
}

/// Each shell draws the settings page the engine describes and sends back the
/// change its switch carries, so this is what a person does in all three.
#[test]
fn an_app_that_reads_files_reads_highlights_only_after_its_own_switch() {
    let home = Home::new();
    let library = home.library();
    let cursor = home.0.path().join(".cursor");
    std::fs::create_dir(&cursor).unwrap();
    std::fs::write(cursor.join("mcp.json"), json!({
        "mcpServers":{"ibis":{"command":IBIS,"args":["mcp","--app-libraries","--settings-client","cursor"],"type":"stdio"}}
    }).to_string()).unwrap();
    let mut shell = PrivateEngine::start(&home);
    shell.call("settings/change", json!({"operation":"choose-file","file":library}));
    let ask = |method: &str, mut params: Value| {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
            "io.modelcontextprotocol/clientCapabilities":{}
        });
        let mut process = home
            .command()
            .args(["mcp", "--app-libraries", "--settings-client", "cursor"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        writeln!(process.stdin.take().unwrap(), "{request}").unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
    };
    let tool = |name: &str| ask("tools/call", json!({"name":name,"arguments":{"ref":"lantern"}}));
    let listed = || {
        ask("tools/list", json!({}))
            .to_string()
            .contains(r#""name":"highlights""#)
    };
    let page = |shell: &mut PrivateEngine| {
        settings_rows(&settings_page(shell, json!({"kind":"assistant","id":"cursor"}), None))
    };
    let set = |shell: &mut PrivateEngine, rows: &[Value], on: bool| {
        let id = &settings_row(rows, "highlights")["parts"][0]["id"];
        settings_change(shell, json!({"act":"set","id":id,"on":on}));
    };

    let rows = page(&mut shell);
    let files = rows.iter().find(|row| row["label"] == "Read files").unwrap();
    settings_change(
        &mut shell,
        json!({"act":"choose","id":files["parts"][0]["id"],"option":"remember"}),
    );
    let read = tool("attachments");
    assert_eq!(read["isError"], false, "{read}");
    let rows = page(&mut shell);
    assert_eq!(settings_row(&rows, "highlights")["parts"][0]["on"], false);
    assert!(!listed());
    let refused = tool("highlights");
    assert_eq!(
        refused["structuredContent"]["error"]["code"], "invalid-highlights",
        "{refused}"
    );

    set(&mut shell, &rows, true);
    let rows = page(&mut shell);
    assert_eq!(settings_row(&rows, "highlights")["parts"][0]["on"], true);
    assert!(listed());
    let read = tool("highlights");
    assert_eq!(read["structuredContent"]["total"], 0, "{read}");

    set(&mut shell, &rows, false);
    assert!(!listed() && tool("highlights")["isError"] == true);
    assert_eq!(tool("attachments")["isError"], false);
    shell.close();
}

#[test]
fn integration_vault_switches_are_localized_validated_and_refreshed() {
    let home = Home::new();
    let profile = home.config().join("obsidian");
    let vault = home.0.path().join("Field notes");
    let other = home.0.path().join("Unlisted");
    let plugin = vault.join(".obsidian/plugins/ibis/main.js");
    for path in [&vault, &other] {
        std::fs::create_dir_all(path.join(".obsidian")).unwrap();
    }
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("obsidian.json"),
        json!({"vaults":{"one":{"path":vault}}}).to_string(),
    )
    .unwrap();
    let mut engine = PrivateEngine::start(&home);
    let method = "system/integration";
    let ask = |action: Value| json!({"language":"es","action":action});
    let status = ask(json!({"action":"obsidian-status"}));
    let off = engine.call(method, status.clone());
    let row = &off["vaults"][0];
    assert_eq!(row["name"], "Field notes");
    assert_eq!(row["status"], "Sin instalar");
    let forged = engine.reply(method, ask(json!({"action":"set-up-vault","path":other})));
    assert!(forged["error"].is_object());
    assert!(!other.join(".obsidian/plugins").exists());
    let setup = ask(row["toggle"].clone());
    let on = engine.call(method, setup.clone());
    assert!(on["vaults"][0]["status"].as_str().unwrap().contains('\n'));
    assert!(plugin.is_file());
    assert!(engine.reply(method, setup)["error"].is_object());
    std::fs::write(&plugin, "old").unwrap();
    let old = engine.call(method, status.clone());
    let update = &old["vaults"][0]["update"];
    assert_eq!(update["label"], "Actualizar");
    assert_eq!(update["action"], json!({"action": "update-vault", "path": vault}));
    let update = ask(update["action"].clone());
    let updated = engine.call(method, update.clone());
    assert!(updated["vaults"][0]["update"].is_null());
    assert!(engine.reply(method, update)["error"].is_object());
    assert!(engine.reply(method, ask(json!({"action":"update-vault","path":other})))["error"].is_object());
    let remove = ask(updated["vaults"][0]["toggle"].clone());
    let enabled = vault.join(".obsidian/community-plugins.json");
    std::fs::write(&enabled, "[").unwrap();
    let failed = engine.call(method, remove.clone());
    assert_eq!(
        failed["problem"],
        ibis_engine::catalogue::say(
            ibis_core::contract::Language::Spanish,
            "settings-obsidian-failed",
            &[("vault", &vault.file_name().unwrap().to_string_lossy())]
        )
    );
    assert_eq!(failed["vaults"][0]["installed"], true);
    assert_eq!(failed["vaults"][0]["toggle"], remove["action"]);
    std::fs::write(&enabled, "[]").unwrap();
    assert_eq!(engine.call(method, remove), off);
    assert!(!plugin.exists());
    engine.close();
}

/// The version of the Writer add-on this Ibis carries.
fn writer_addon_version(home: &Home) -> String {
    let status = home
        .command()
        .args(["--json", "libreoffice", "status"])
        .output()
        .unwrap();
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    status["data"]["version"].as_str().unwrap().to_owned()
}

fn unpack_writer_addon(profile: &Path, version: &str) {
    let unpacked = profile.join("uno_packages/cache/uno_packages/example/ibis.oxt");
    let description =
        format!(r#"<description><identifier value="org.ibiscite.ibis"/><version value="{version}"/></description>"#);
    for (name, text) in [
        ("description.xml", description.as_str()),
        ("python/ibis.py", "invented"),
        ("python/pythonpath/ibis_writer.py", "invented"),
        ("python/pythonpath/ibis_build.py", "invented"),
    ] {
        let path = unpacked.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn register_writer_addon(profile: &Path, revoked: bool) {
    let registry =
        profile.join("uno_packages/cache/registry/com.sun.star.comp.deployment.bundle.PackageRegistryBackend");
    std::fs::create_dir_all(&registry).unwrap();
    std::fs::write(
        registry.join("backenddb.xml"),
        format!(r#"<extension-backend-db><extension url="vnd.sun.star.expand:$UNO_USER_PACKAGES_CACHE/uno_packages/example/ibis.oxt" revoked="{revoked}"/></extension-backend-db>"#),
    )
    .unwrap();
}

#[test]
fn integration_writer_recovers_from_a_refused_launch_and_checks_again_after_consent() {
    let home = Home::new();
    let profile = home.0.path().join("writer");
    let program = home.0.path().join("invented-soffice");
    let mut engine = PrivateEngine::spawn(
        home.command()
            .env("IBIS_LIBREOFFICE_PROFILE", &profile)
            .env("IBIS_LIBREOFFICE_PROGRAM", &program)
            .arg("__picker_stdio"),
    );
    let method = "system/integration";
    let ask = |action: Value| json!({"language":"es","action":action});
    let status = ask(json!({"action":"libre-office-status"}));
    assert!(engine.call(method, status.clone())["button"].is_null());
    // This file exists but cannot be run, so setup must return localized recovery.
    std::fs::write(&program, "").unwrap();
    let offered = engine.call(method, status.clone());
    let setup = ask(offered["button"]["action"].clone());
    let failed = engine.call(method, setup.clone());
    assert_eq!(
        failed["problem"],
        ibis_engine::catalogue::say(ibis_core::contract::Language::Spanish, "libreoffice-addon-failed", &[])
    );
    assert_eq!(failed["button"], offered["button"]);
    let file = std::fs::File::open(home.config().join(PICKER_PROFILE).join("ibis.oxt")).unwrap();
    let mut archive = zip::ZipArchive::new(file).unwrap();
    let mut menu = String::new();
    archive
        .by_name("Addons.xcu")
        .unwrap()
        .read_to_string(&mut menu)
        .unwrap();
    assert!(menu.contains("Añadir cita"));
    let install = |version: &str| unpack_writer_addon(&profile, version);
    // Revision 14 passed commands on the command line. It needs an update within the same release.
    let current = writer_addon_version(&home);
    let (release, _) = current.rsplit_once('.').unwrap();
    install(&format!("{release}.14"));
    assert_eq!(
        engine.call(method, status.clone()),
        offered,
        "an unpacked cache is not consent"
    );
    register_writer_addon(&profile, true);
    assert_eq!(engine.call(method, status.clone()), offered);
    register_writer_addon(&profile, false);
    let update = engine.call(method, status.clone());
    assert_eq!(update["button"]["action"], offered["button"]["action"]);
    assert_ne!(update["button"]["label"], offered["button"]["label"]);
    install(&current);
    let ready = engine.call(method, status.clone());
    assert!(ready["button"].is_null());
    assert_eq!(
        engine.call(method, setup),
        ready,
        "a stale action cannot reopen the installer"
    );
    std::fs::remove_file(program).unwrap();
    install("0.0.1");
    assert!(
        engine.call(method, status)["button"].is_null(),
        "a leftover profile cannot launch Writer"
    );
    engine.close();
}

#[test]
fn settings_repair_shows_the_plan_and_carries_out_only_that_plan() {
    let home = Home::new();
    let mut engine = PrivateEngine::start_for_maintenance(&home);
    let plan = engine.call("system/maintenance", json!({"action":"repair","apply":null}));
    assert_eq!(plan["applied"], false, "{plan}");
    // A fresh home has nothing to repair: the dialog says so with one button.
    assert_eq!(plan["steps"], json!([]), "{plan}");
    assert_eq!(plan["title"], "Nothing needs repair", "{plan}");
    assert!(plan.get("confirm").is_none_or(Value::is_null), "{plan}");
    // A plan that is not the one shown is refused, and nothing runs.
    let stale = engine.reply("system/maintenance", json!({"action":"repair","apply":"0".repeat(64)}));
    assert!(stale.get("error").is_some(), "{stale}");
    let done = engine.call("system/maintenance", json!({"action":"repair","apply":plan["plan"]}));
    assert_eq!(done["applied"], true, "{done}");
    engine.close();
}

#[test]
fn custom_style_round_trips_and_refuses_without_the_file() {
    let home = Home::new();
    let mut engine = PrivateEngine::start(&home);
    engine.call("changes/subscribe", json!({}));
    let edit = |request: Value| {
        let mut child = home
            .command()
            .args(["call", "fields", "--stdin", "--json", "--file"])
            .arg(home.library())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(child.stdin.take().unwrap(), &request).unwrap();
        let output = child.wait_with_output().unwrap();
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(reply["data"].is_object(), "{reply}");
        reply["data"].clone()
    };
    for (app, url) in [
        ("word", "http://www.zotero.org/styles/apa"),
        ("libreoffice", "urn:example:lab"),
    ] {
        let file = home.0.path().join("lab.csl");
        let title = format!("Lab Notes {app}");
        std::fs::write(
            &file,
            format!(
                r#"<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text">
          <info><title>{title}</title><id>{url}</id></info>
          <citation><layout prefix="Lab: "><text variable="title"/></layout></citation>
          <bibliography><layout prefix="List: "><text variable="title"/></layout></bibliography>
        </style>"#
            ),
        )
        .unwrap();
        engine.call(
            "settings/change",
            json!({"operation":"enter","entry":{"kind":"style"},"text":file}),
        );
        let page = settings_page(&mut engine, json!({"kind":"pinned-styles"}), Some(&title));
        let row = &settings_rows(&page)[0];
        let style = row["id"].as_str().unwrap().rsplit('/').next().unwrap();
        engine.call(
            "settings/change",
            json!({"operation":"set-default-format","format":style}),
        );
        let opened = engine.call("library/open", json!({"file":home.library(),"language":"en-US"}));
        let shown = engine.search(&opened["revision"], 1, "lantern");
        assert_eq!(shown["citation"]["text"], "Lab: Invented Lantern");
        let inserted = edit(json!({"app":app,"style":style,"fields":[
            {"id":"one","set":{"citation":[{"item":{"by":"key","value":"lantern"}}]}},
            {"id":"bib","set":"bibliography"}]}));
        assert_eq!(inserted["outcome"], "refreshed", "{inserted}");
        let prefs = inserted["prefs"].as_str().unwrap();
        let expected = if app == "word" {
            url.to_owned()
        } else {
            format!("https://ibiscite.org/styles/{style}")
        };
        assert!(prefs.contains(&format!(r#"<style id="{expected}""#)));
        let edits = inserted["edits"].as_array().unwrap();
        assert_eq!(edits[0]["text"], "Lab: Invented Lantern");
        assert!(edits[1]["text"].as_str().unwrap().contains("List: Invented Lantern"));
        let fields: Vec<_> = edits
            .iter()
            .map(|edit| json!({"id":edit["id"],"code":edit["code"],"text":edit["text"]}))
            .collect();
        let mut refresh = json!({"app":app,"prefs":prefs,"fields":fields});
        assert_eq!(edit(refresh.clone())["outcome"], "refreshed");
        let installed = home.config().join("styles").join(format!("{style}.csl"));
        if app == "word" {
            std::fs::remove_file(installed).unwrap();
        } else {
            std::fs::write(installed, "unreadable").unwrap();
        }
        let missing = engine.call("library/open", json!({"file":home.library(),"language":"en-US"}));
        engine.call(
            "picker/typed",
            json!({"opening":missing["revision"],"number":1,"text":"lantern"}),
        );
        let lost = engine.drawing(&missing["revision"], 1, false);
        assert!(lost["main"].is_null());
        let copy = home
            .command()
            .args(["cite", "lantern", "--style", style, "--file"])
            .arg(home.library())
            .output()
            .unwrap();
        assert!(!copy.status.success() && copy.stdout.is_empty());
        let message = String::from_utf8_lossy(&copy.stderr);
        assert!(message.contains("Settings") && !message.contains(style), "{message}");
        let missing = edit(refresh.clone());
        assert_eq!(missing["reason"], "unknown-style", "{missing}");
        assert_eq!(missing["detail"], title);
        assert!(missing.get("edits").is_none());
        refresh["style"] = json!("apa");
        let changed = edit(refresh);
        assert_eq!(changed["outcome"], "refreshed", "{changed}");
        assert!(!changed["prefs"].as_str().unwrap().contains(style));
    }
    engine.close();
}

#[test]
fn a_page_number_no_page_carries_opens_the_page_at_that_count_and_says_so() {
    let home = Home::new();
    let pdf = home.0.path().join("plain.pdf");
    let pages = ["Invented cover", "Invented lantern", "Invented end\n3"];
    std::fs::write(&pdf, ibis_sources::pdf::invented::invented_pdf(&pages, None)).unwrap();
    let _daemon = Process(spawn_copy(home.command().arg("daemon")));
    drop(home.connect(Path::new(IBIS)));
    let mut reader = Linked::open(&home).unwrap();
    reader.call("changes/subscribe", json!({}));
    let mut open = |printed: &str| {
        let target = json!({"target":{"kind":"file","path":pdf},"printed":printed});
        reader.call("preview/open", target);
        desktop_event(&mut reader, "preview")["reply"]["value"].clone()
    };
    let opened = open("2");
    assert_eq!(opened["anchor"]["place"]["page"], 2, "{opened}");
    let said = opened["choose"]["message"].as_str().unwrap();
    assert!(said.contains("numbered 2") && said.contains("PDF page 2"), "{said}");
    assert_eq!(opened["choose"]["choices"], json!([]));

    // The page's own footer says the number: nothing to add, and it can be cited.
    let read = open("3");
    assert_eq!(read["anchor"]["place"]["page"], 3, "{read}");
    assert_eq!(read["choose"], Value::Null, "{read}");

    let beyond = open("40");
    assert_eq!(beyond["anchor"]["place"]["page"], 1, "{beyond}");
    let said = beyond["choose"]["message"].as_str().unwrap();
    assert!(
        said.contains("No page printed 40") && !said.contains("PDF page"),
        "{said}"
    );

    reader.call("preview/page", json!({"doc":read["doc"],"page":3}));
    let page = desktop_event(&mut reader, "preview")["reply"]["value"].clone();
    assert_eq!(page["label"], "3", "{page}");
}

//! The on-demand engine is a separate process and shares its method contract with stdio.
#![cfg(test)]

mod agreement;
mod maintenance_home;
mod private_home;
mod readiness;
mod shell_replies;
#[cfg(target_os = "linux")]
mod stopped;
mod together;

use ibis::daemon::{Connection, Endpoint};
use ibis_engine::actions::{ActionId, Route};
use ibis_engine::protocol::{read_response_frame, write_frame};
use ibis_engine::test_support::choose_delivery;
use ibis_engine::{Cancellation, Engine, Method};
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

    fn library(&self) -> PathBuf {
        let path = self.0.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n",
        )
        .unwrap();
        path
    }

    /// A complete offline Web copy with no pending item or collection pages.
    fn cache_web(&self, kind: &str, id: u64, title: &str) {
        let cache = if cfg!(target_os = "macos") {
            self.0.path().join("Library/Caches")
        } else if cfg!(windows) {
            self.0.path().join("cache")
        } else {
            self.0.path().join(".cache")
        };
        let web = cache.join("com.ibiscite.ibis/zotero-web");
        std::fs::create_dir_all(&web).unwrap();
        let library = json!({(kind): id});
        let copy = json!({
            "format":2, "library":library, "version":1, "versions":{"BOOK0001":1},
            "collections":{}, "synced_at_ms":1, "pending":{}, "pages":null,
            "items":{"BOOK0001":{"key":"BOOK0001","version":1,"library":library,"data":{
                "key":"BOOK0001","version":1,"itemType":"book","title":title,
                "creators":[{"creatorType":"author","firstName":"Ada","lastName":"Vale"}],
                "date":"2026","dateModified":"2026-01-01T00:00:00Z"
            }}}
        });
        std::fs::write(web.join(format!("{kind}-{id}.json")), copy.to_string()).unwrap();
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

fn reply(reader: &mut impl std::io::BufRead) -> Value {
    loop {
        let frame = read_response_frame(reader).unwrap().unwrap();
        if frame["id"] == 1 {
            return frame;
        }
    }
}

fn run_stdio(home: &Home, file: &Path, method: Method, params: &Value) -> Value {
    let mut child = home
        .command()
        .args(["serve", "--stdio", "--file"])
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    request(&mut child.stdin.take().unwrap(), method, params);
    reply(&mut BufReader::new(child.wait_with_output().unwrap().stdout.as_slice()))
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
fn simultaneous_cli_and_mcp_clients_share_a_warm_library() {
    let home = Home::new();
    let path = home.library();
    let first = search_cli(&home, &path);
    let second = search_cli(&home, &path);
    let mut mcp = home
        .command()
        .args(["mcp", "--file"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        mcp.stdin.take().unwrap(),
        "{}",
        json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"search","arguments":{"query":"lantern"},"_meta":{
                    "io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities":{}
                }
            }
        })
    )
    .unwrap();
    let first = search(first);
    assert_eq!(first, search(second));
    let mut output = String::new();
    mcp.stdout.take().unwrap().read_to_string(&mut output).unwrap();
    assert!(mcp.wait().unwrap().success());
    let response: Value = serde_json::from_str(output.trim()).unwrap();
    assert!(
        response["result"]["structuredContent"]
            .to_string()
            .contains("Invented Lantern"),
        "{response}"
    );
    let daemon = home.connect(Path::new(IBIS));
    assert_eq!(daemon.status().library_loads, 1);
    assert_eq!(daemon.status().cli_connections, 3);
    assert_eq!(daemon.status().mcp_sessions, 1);
    let other = home.0.path().join("other.bib");
    std::fs::write(&other, "@book{other,title={Another Lantern}}").unwrap();
    let other_search = search(search_cli(&home, &other));
    assert!(other_search["hits"].to_string().contains("Another Lantern"));
    assert!(!other_search["hits"].to_string().contains("Invented Lantern"));
    assert_eq!(search(search_cli(&home, &path)), first);
    let after = home.connect(Path::new(IBIS));
    assert_eq!(daemon.status().pid, after.status().pid);
    assert_eq!(after.status().library_loads, 2);
}

#[test]
fn simultaneous_headless_clients_keep_web_selections_separate() {
    let home = Home::new();
    let path = home.library();
    home.cache_web("user", 42, "Invented Personal Lantern");
    home.cache_web("group", 42, "Invented Group Lantern");

    let web_choices = [None, Some("user/42"), Some("group/42")];
    let command_for = |name, web: Option<&str>| {
        let mut command = home.command();
        command.args([name, "--file"]).arg(&path);
        if let Some(web) = web {
            command.args(["--zotero-web", web]);
        }
        command
    };
    let list = |web| {
        command_for("libraries", web)
            .arg("--json")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let assert_libraries = |child: Child, expected: Option<Value>| {
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let libraries = result["data"]["libraries"]
            .as_array()
            .unwrap_or_else(|| panic!("{result}"));
        let ids = libraries
            .iter()
            .filter_map(|library| library.get("zotero_web"))
            .collect::<Vec<_>>();
        assert_eq!(ids, expected.iter().collect::<Vec<_>>(), "{result}");
        assert_eq!(libraries.len(), 1 + ids.len(), "{result}");
    };
    let one_shots = web_choices.map(list);
    for (child, expected) in one_shots
        .into_iter()
        .zip([None, Some(json!({"user":42})), Some(json!({"group":42}))])
    {
        assert_libraries(child, expected);
    }
    // The warm file-only selection must still be file-only afterwards.
    assert_libraries(list(None), None);

    let mut clients = web_choices.map(|web| {
        let mut command = command_for("mcp", web);
        let mut child = Process(command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
        let mut input = child.0.stdin.take().unwrap();
        let (reader, replies) = mcp_replies(child.0.stdout.take().unwrap());
        writeln!(
            input,
            "{}",
            json!({
                "jsonrpc":"2.0","id":1,"method":"initialize","params":{
                    "protocolVersion":ibis::mcp::INITIALIZE_VERSIONS[0],
                    "capabilities":{},"clientInfo":{"name":"invented","version":"1"}
                }
            })
        )
        .unwrap();
        let ready = replies.recv_timeout(READINESS_TIMEOUT).unwrap();
        assert!(ready["result"].is_object(), "{ready}");
        (child, input, reader, replies)
    });

    // Search all titles after opening the three selections. "lantern" is
    // the file's exact citation key and would jump straight to that record.
    for ((_, input, _, replies), expected) in clients.iter_mut().zip([
        &["Invented Lantern"][..],
        &["Invented Lantern", "Invented Personal Lantern"][..],
        &["Invented Group Lantern", "Invented Lantern"][..],
    ]) {
        writeln!(
            input,
            "{}",
            json!({
                "jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                    "name":"search","arguments":{"query":"invented"}
                }
            })
        )
        .unwrap();
        let result = replies.recv_timeout(READINESS_TIMEOUT).unwrap();
        let hits = result["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap_or_else(|| panic!("{result}"));
        let mut titles = hits
            .iter()
            .map(|hit| hit["title"].as_str().unwrap())
            .collect::<Vec<_>>();
        titles.sort_unstable();
        assert_eq!(titles, expected, "{result}");
    }
    let connection = home.connect(Path::new(IBIS));
    let status = connection.status();
    assert_eq!(status.mcp_sessions, 3);
    assert_eq!(status.library_loads, 1);
    for (mut child, input, reader, _) in clients {
        drop(input);
        assert!(child.0.wait().unwrap().success());
        reader.join().unwrap();
    }
}

#[test]
fn warm_rpc_connections_own_their_libraries_and_share_file_parses() {
    let home = Home::new();
    let file = home.library();
    home.cache_web("group", 42, "Invented Group Lantern");
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    let mut first = home.connect(Path::new(IBIS));
    let mut second = home.connect(Path::new(IBIS));
    let list = json!({"action":"list"});
    let open_file = json!({"action":"open-file","path":file});
    let open_web = |libraries| json!({"action":"open-zotero-web","libraries":libraries});
    let count = |response: Value| response["result"]["libraries"].as_array().unwrap().len();
    assert_eq!(count(rpc(&mut first, Method::Libraries, &open_file)), 1);
    assert_eq!(count(rpc(&mut second, Method::Libraries, &list)), 0);
    assert_eq!(count(rpc(&mut second, Method::Libraries, &open_file)), 1);

    let missing = open_web(json!([{"group":42},{"group":99}]));
    assert!(rpc(&mut first, Method::Libraries, &missing)["error"].is_object());
    assert_eq!(count(rpc(&mut first, Method::Libraries, &list)), 1);
    let web = open_web(json!([{"group":42}]));
    assert_eq!(count(rpc(&mut first, Method::Libraries, &web)), 2);
    assert!(rpc(&mut first, Method::Libraries, &missing)["error"].is_object());
    assert_eq!(count(rpc(&mut first, Method::Libraries, &list)), 2);
    assert_eq!(count(rpc(&mut second, Method::Libraries, &list)), 1);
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

/// A test home's daemon ends with it, rather than a while later.
// The Mac's folder is shared by every test, and Windows keeps one that is in use.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_whose_folder_is_gone_ends() {
    let home = Home::new();
    let mut process = Process(home.command().arg("daemon").spawn().unwrap());
    drop(home.connect(Path::new(IBIS)));
    std::fs::rename(home.socket_path().parent().unwrap(), home.0.path().join("away")).unwrap();
    let gone = std::time::Instant::now();
    assert!(process.0.wait().unwrap().success());
    assert!(gone.elapsed() < Duration::from_secs(9), "it ended for being idle");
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

#[cfg(unix)]
#[test]
fn a_client_waits_for_a_retiring_engine_to_release_its_lease() {
    let home = Home::new();
    let path = home.library();
    let error = home.endpoint().connect(Path::new(IBIS)).err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    let lease = ibis_os::atomic_file::open_private(&home.socket_path().with_extension("engine")).unwrap();
    lease.lock().unwrap();

    let mut client = search_cli(&home, &path);
    let start = home.socket_path().with_extension("start");
    wait_for("the client to start a successor", READINESS_TIMEOUT, || {
        let file = std::fs::File::open(&start)?;
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => Ok(()),
            Err(std::fs::TryLockError::Error(error)) => Err(error),
            Ok(()) => Err(std::io::ErrorKind::WouldBlock.into()),
        }
    })
    .unwrap();
    let fell_back = client.try_wait().unwrap().is_some();
    drop(lease);

    assert_eq!(search(client)["hits"].as_array().unwrap().len(), 1);
    assert!(
        !fell_back,
        "the caller fell back while the retiring engine held the lease"
    );
    assert_eq!(home.connect(Path::new(IBIS)).status().library_loads, 1);
}

#[cfg(unix)]
#[test]
fn the_daemon_recovers_after_running_out_of_connection_descriptors() {
    // Each existing connection holds three descriptors. Exercise each
    // remaining-budget case so both accept and the initial clone are covered.
    for limit in [24, 25, 26] {
        check_descriptor_limit(limit);
    }
}

#[cfg(unix)]
fn check_descriptor_limit(limit: u32) {
    let home = Home::new();
    let _process = Process(
        home.program(Path::new("/bin/sh"))
            .args([
                "-c",
                r#"ulimit -n "$1" && shift && exec "$@""#,
                "ibis-test",
                &limit.to_string(),
                IBIS,
                "daemon",
            ])
            .spawn()
            .unwrap(),
    );
    let mut held = vec![home.connect(Path::new(IBIS))];
    let pid = held[0].status().pid;
    let endpoint = home.endpoint();
    let error = loop {
        assert!(held.len() < 12, "the descriptor limit should be reached first");
        match endpoint.connect(Path::new(IBIS)) {
            Ok(connection) => held.push(connection),
            Err(error) => break error,
        }
    };
    assert_ne!(error.kind(), std::io::ErrorKind::ResourceBusy);
    drop(held);
    assert_eq!(
        home.connect(Path::new(IBIS)).status().pid,
        pid,
        "descriptor limit {limit}"
    );
}

#[cfg(unix)]
#[test]
#[expect(unsafe_code, reason = "the fixture gives the client one inheritable descriptor")]
fn the_detached_daemon_releases_descriptors_inherited_by_the_client() {
    use nix::poll::{PollFd, PollFlags, poll};
    use std::os::fd::{AsFd, AsRawFd};
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt;

    let home = Home::new();
    let (mut reader, writer) = UnixStream::pair().unwrap();
    let fd = writer.as_raw_fd();
    let mut client = home.command();
    client
        .args(["search", "lantern", "--file"])
        .arg(home.library())
        .stdout(Stdio::null());
    // SAFETY: only the child's descriptor flags change before exec.
    unsafe {
        client.pre_exec(move || {
            if nix::libc::fcntl(fd, nix::libc::F_SETFD, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    assert!(client.status().unwrap().success());
    let _connection = home.connect(Path::new(IBIS));
    drop(writer);
    assert_eq!(
        poll(&mut [PollFd::new(reader.as_fd(), PollFlags::POLLIN)], 2_000u16).unwrap(),
        1
    );
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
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

#[test]
fn the_socket_and_stdio_return_the_generated_methods() {
    let home = Home::new();
    let file = home.library();
    ibis_engine::identity::use_key_file(home.config().join("com.ibiscite.ibis/library-ids.key"), true).unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&file, &Cancellation::default()).unwrap();
    let _process = Process(home.command().arg("daemon").spawn().unwrap());
    let mut daemon = home.connect(Path::new(IBIS));
    let opened = rpc(
        &mut daemon,
        Method::Libraries,
        &json!({"action":"open-file","path":file}),
    );
    assert_eq!(opened["result"]["libraries"].as_array().unwrap().len(), 1);
    let item = engine
        .show(&ibis_engine::request::ShowRequest {
            item: ibis_engine::request::ItemSelector::Key("lantern".into()),
        })
        .unwrap()
        .object
        .id()
        .clone();
    let output = json!({"kind":"preset", "name":"pandoc"});
    for method in Method::ALL {
        let params = match method {
            Method::Search => json!({"query":"lantern"}),
            Method::Show | Method::Entry | Method::Outline => json!({"item":{"by":"key","value":"lantern"}}),
            Method::ZoteroLink => json!({"item":{"by":"key","value":"lantern"},"target":{"kind":"reveal"}}),
            Method::Cite => json!({"items":[{"item":item}], "output":output}),
            Method::Records => {
                json!({"records":[{"id":"invented","type":"book","title":"Invented"}],"output":{"kind":"preset","name":"apa"}})
            }
            Method::Project => json!({"path":file,"keys":["lantern"]}),
            Method::Bib => json!({"action":"check","path":file}),
            Method::Share => json!({"items":[{"by":"key","value":"lantern"}]}),
            Method::Read => json!({"attachment":"absent"}),
            Method::FindIn => json!({"attachment":"absent","query":"nothing"}),
            Method::Quote => json!({"attachment":"absent","quote":"nothing"}),
            Method::Call => json!({"method":"outputs"}),
            _ => Value::Null,
        };
        let expected = match engine.dispatch(method, &params, &Cancellation::default()) {
            Ok(result) => ibis::rpc::success(&ibis::rpc::RequestId::Number(1.into()), result.data),
            Err(error) => ibis::rpc::failure(Some(&ibis::rpc::RequestId::Number(1.into())), error),
        };
        assert_eq!(
            comparable(expected.clone()),
            comparable(run_stdio(&home, &file, method, &params)),
            "{method:?} via stdio"
        );
        assert_eq!(
            comparable(expected),
            comparable(rpc(&mut daemon, method, &params)),
            "{method:?} via socket"
        );
    }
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

fn comparable(mut reply: Value) -> Value {
    if let Some(libraries) = reply.pointer_mut("/result/libraries").and_then(Value::as_array_mut) {
        for library in libraries.iter_mut().filter_map(Value::as_object_mut) {
            library.remove("updated_at_ms");
        }
    }
    if let Some(sources) = reply
        .pointer_mut("/result/receipt/sources")
        .and_then(Value::as_array_mut)
    {
        for source in sources {
            source.as_object_mut().unwrap().remove("last_successful_read_ms");
        }
    }
    reply
}

#[test]
fn a_newer_client_drains_the_older_build_and_starts_one_replacement() {
    let home = Home::new();
    let path = home.library();
    let older = home.older_build();
    let mut process = Process(spawn_copy(home.program(&older).arg("daemon")));
    let connection = home.connect(&older);
    assert_eq!(connection.status().pid, process.0.id());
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
fn a_verified_mcp_quote_opens_once_on_the_live_desktop() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = Home::new();
    let library = home.0.path().join("atlas.bib");
    std::fs::write(
        &library,
        "@book{atlas,title={Invented atlas},author={Vale, Ada},year={2026},file={atlas.pdf}}",
    )
    .unwrap();
    std::fs::write(
        home.0.path().join("atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&["Cover", "An invented brass lantern."], None),
    )
    .unwrap();
    // Library IDs belong to the profile, so ask the daemon that will check the grant.
    let _daemon = Process(spawn_copy(home.command().arg("daemon")));
    let opened = rpc(
        &mut home.connect(Path::new(IBIS)),
        Method::Libraries,
        &json!({"action":"open-file","path":library}),
    );
    let id = opened["result"]["libraries"][0]["id"].as_str().unwrap();
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    let settings = profile.join("settings.json");
    std::fs::write(
        &settings,
        json!({"schema_version":2,"attachment_text_once":[id]}).to_string(),
    )
    .unwrap();

    let mut desktop = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    desktop.call("changes/subscribe", json!({"desktop":true}));
    let mut reader = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    reader.call("changes/subscribe", json!({}));
    let mut client = Process(spawn_copy(
        home.command()
            .args(["mcp", "--settings-client", "codex", "--file"])
            .arg(&library)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    ));
    let mut input = client.0.stdin.take().unwrap();
    let (pump, replies) = mcp_replies(client.0.stdout.take().unwrap());
    let mut ask = |id: u64, name: &str, arguments: Value| {
        let message = json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
            "name":name,"arguments":arguments,"_meta":{
                "io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
                "io.modelcontextprotocol/clientCapabilities":{}
            }
        }});
        writeln!(input, "{message}").unwrap();
        replies.recv_timeout(READINESS_TIMEOUT).unwrap()["result"].clone()
    };
    let outline = ask(1, "attachments", json!({"ref":"atlas"}));
    let attachment = &outline["structuredContent"]["attachments"][0]["id"];
    assert!(attachment.is_string(), "{outline}");
    let quote = json!({"attachment":attachment,"quote":"brass lantern","pdf_page":2});
    let answer = ask(2, "quote", quote.clone());
    assert_eq!(answer["isError"], false, "{answer}");
    let event = desktop_event(&mut desktop, "quote-offer");
    let offer = event["offer"].as_str().unwrap();
    let label = event["label"].as_str().unwrap();
    assert!(label.contains("Codex") && label.contains("PDF page") && label.contains('2'));
    assert!(!event.to_string().contains("brass lantern"));
    assert!(!event.to_string().contains("atlas.pdf"));
    assert!(!answer.to_string().contains(offer));
    let snapshot = desktop.call("changes/subscribe", json!({"desktop":true}));
    assert!(!snapshot.to_string().contains(offer));
    assert_eq!(ask(3, "quote", quote.clone())["isError"], true);

    let target = json!({"kind":"quote","offer":offer});
    let mut private = PrivateEngine::start(&home);
    private.call("changes/subscribe", json!({}));
    assert!(
        private
            .reply("preview/open", json!({"target":target}))
            .get("error")
            .is_some()
    );
    private.close();
    assert!(
        reader
            .reply("preview/open", json!({"target":target,"printed":"7"}))
            .get("error")
            .is_some()
    );
    let started = reader.call("preview/open", json!({"target":target}));
    let opened = desktop_event(&mut reader, "preview");
    assert_eq!(opened["job"], started["job"]);
    assert_eq!(opened["reply"]["kind"], "open", "{opened}");
    let anchor = &opened["reply"]["value"]["anchor"];
    assert_eq!(anchor["place"]["page"], 2);
    assert_eq!(anchor["hit"]["snippet"], "brass lantern");
    assert!(
        reader
            .reply("preview/open", json!({"target":target}))
            .get("error")
            .is_some()
    );
    assert!(desktop_event(&mut desktop, "quote-offer")["offer"].is_null());

    let owner = ibis_engine::settings::Owner::open(settings);
    ibis_engine::settings::native::set_key(&owner, "attachment_text_once", json!([id])).unwrap();
    assert_eq!(ask(4, "quote", quote.clone())["isError"], false);
    let revoked = desktop_event(&mut desktop, "quote-offer");
    assert!(revoked["offer"].is_string());
    // Explicitly switching off even a spent grant cancels the pending click.
    ibis_engine::settings::native::set_key(&owner, "attachment_text_once", json!([])).unwrap();
    let stale = json!({"target":{"kind":"quote","offer":revoked["offer"]}});
    assert!(reader.reply("preview/open", stale).get("error").is_some());
    assert!(desktop_event(&mut desktop, "quote-offer")["offer"].is_null());

    ibis_engine::settings::native::set_key(&owner, "attachment_text_once", json!([id])).unwrap();
    assert_eq!(ask(5, "quote", quote)["isError"], false);
    let pending = desktop_event(&mut desktop, "quote-offer");
    assert!(pending["offer"].is_string());
    drop(input);
    assert!(client.0.wait().unwrap().success());
    pump.join().unwrap();
    assert!(desktop_event(&mut desktop, "quote-offer")["offer"].is_null());
    let stale = json!({"target":{"kind":"quote","offer":pending["offer"]}});
    assert!(reader.reply("preview/open", stale).get("error").is_some());
    reader.close();
    desktop.close();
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
    let mut reader = PrivateEngine::start_with_mode(&home, "__picker_daemon");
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
    reader.close();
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
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":0,"method":"changes/subscribe"}),
    )
    .unwrap();
    let initial = read_response_frame(&mut output).unwrap().unwrap();
    assert_eq!(initial["id"], 0);
    assert_eq!(initial["result"]["changes"][0]["event"]["kind"], "library");
    // A reply, and whether the client first heard that libraries changed.
    let mut ask = |method, params: Value| {
        request(&mut input, method, &params);
        let mut changed = false;
        loop {
            let frame = read_response_frame(&mut output).unwrap().unwrap();
            if frame["method"] == "ibis/changed" {
                changed = true;
                continue;
            }
            assert_eq!(frame["id"], 1, "{frame}");
            return (frame, changed);
        }
    };
    // A file the client opened itself stays open through a switch.
    let own = home.0.path().join("own.bib");
    std::fs::write(&own, "@book{atlas, title = {An Invented Cloud Atlas}, year = {2024}}\n").unwrap();
    let (opened, _) = ask(Method::Libraries, json!({"action":"open-file","path":own}));
    assert!(opened["result"].is_object(), "{opened}");
    // The titles found or the error code.
    let mut search = || {
        let (frame, changed) = ask(Method::Search, json!({"query":"cloud"}));
        let found = match frame["result"]["hits"].as_array() {
            Some(hits) => Ok(hits
                .iter()
                .filter_map(|hit| hit["item"]["object"]["data"]["csl"]["title"].as_str())
                .map(str::to_owned)
                .collect::<std::collections::BTreeSet<_>>()),
            None => Err(frame["error"]["data"]["code"].clone()),
        };
        (found, changed)
    };
    let lanterns = Ok(["An Invented Cloud Atlas", "An Invented Cloud Survey"]
        .map(String::from)
        .into());
    assert_eq!(search().0, lanterns);
    let same_choice = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, format!("{same_choice}\n")).unwrap();
    assert_eq!(search().0, lanterns);

    let clockwork = Ok(["An Invented Cloud Atlas", "Clockwork clouds"].map(String::from).into());
    select(&fixtures.join("website/sample.bib"));
    assert_eq!(search(), (clockwork.clone(), true));

    // A library that cannot open fails the request, and a later one retries.
    let missing = home.0.path().join("unavailable-library.bib");
    select(&missing);
    assert_eq!(search(), (Err(json!("source-unavailable")), true));
    std::fs::copy(fixtures.join("website/sample.bib"), missing).unwrap();
    assert_eq!(search(), (clockwork, true));
    drop(input);
    assert!(server.0.wait().unwrap().success());
}

#[test]
fn a_served_connection_replays_explicit_web_after_the_app_changes() {
    let home = Home::new();
    let settings = home.config().join(PICKER_PROFILE).join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    home.cache_web("user", 42, "Invented Personal Lantern");
    home.cache_web("group", 42, "Invented Group Lantern");
    std::fs::write(
        &settings,
        json!({
            "schema_version":2,"library":{"zotero-web":[{"user":42}]}
        })
        .to_string(),
    )
    .unwrap();
    let mut child = Process(
        home.command()
            .args(["serve", "--stdio", "--app-libraries"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut input = child.0.stdin.take().unwrap();
    let mut output = BufReader::new(child.0.stdout.take().unwrap());
    let mut ask = |params: Value| {
        request(&mut input, Method::Libraries, &params);
        reply(&mut output)
    };
    let assert_web = |reply: Value, expected: Value| {
        let libraries = reply["result"]["libraries"]
            .as_array()
            .unwrap_or_else(|| panic!("{reply}"));
        let ids = libraries
            .iter()
            .filter_map(|library| library.get("zotero_web"))
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![&expected], "{reply}");
        libraries.len()
    };
    assert_eq!(assert_web(ask(json!({"action":"list"})), json!({"user":42})), 1);
    let explicit = ask(json!({"action":"open-zotero-web","libraries":[{"group":42}]}));
    assert_eq!(assert_web(explicit, json!({"group":42})), 1);

    let file = home.library();
    std::fs::write(
        &settings,
        json!({
            "schema_version":2,"library":{"bibtex":file}
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(assert_web(ask(json!({"action":"list"})), json!({"group":42})), 2);
    drop(input);
    assert!(child.0.wait().unwrap().success());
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
fn disabled_empty_history_stays_untouched_during_settings_writes() {
    let home = Home::new();
    let profile = home.config().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    let history = profile.join("recents.json");
    std::fs::write(
        profile.join("settings.json"),
        r#"{"schema_version":2,"recent_citations":false}"#,
    )
    .unwrap();
    std::fs::write(&history, r#"{"groups":[],"search":[]}"#).unwrap();
    let before = std::fs::metadata(&history).unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let connection = home.connect(Path::new(IBIS));
    let saves = ["Invented A", "Invented B", "Invented C"].map(|name| {
        home.command()
            .args(["projects", "create", name, "--format", "apa", "--json"])
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for save in saves {
        let saved = save.wait_with_output().unwrap();
        assert!(saved.status.success(), "{}", String::from_utf8_lossy(&saved.stderr));
    }
    let after_writes = home.connect(Path::new(IBIS));
    assert_eq!(after_writes.status().pid, connection.status().pid);
    assert_eq!(after_writes.status().cli_connections, 3);
    // Each project command replies after the settings owner has published
    // the change and synchronously cleared disabled history.
    let after = std::fs::metadata(&history).unwrap();
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(after.ino(), before.ino());
    }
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

#[test]
fn a_picker_opening_a_fresh_profile_enables_history_cleanup_on_external_edits() {
    let home = Home::new();
    let profile = home.config().join(PICKER_PROFILE);
    let settings = profile.join("settings.json");
    let history = profile.join("recents.json");
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let _connection = home.connect(Path::new(IBIS));
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    assert_eq!(picker.call("diagnostics/report", json!({}))["engine"], "daemon");
    picker.call("settings/read", json!({"operation":"read"}));
    assert!(!settings.exists());
    std::fs::write(
        &history,
        r#"{"groups":[{"app":"invented-app","document":null,"items":[]}],"search":[]}"#,
    )
    .unwrap();
    std::fs::write(&settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
    wait_for(
        "the daemon to clear history after the first external settings save",
        READINESS_TIMEOUT,
        || {
            let history = std::fs::read_to_string(&history).unwrap();
            if history == r#"{"generation":1,"groups":[],"search":[]}"# {
                Ok(())
            } else {
                Err(history)
            }
        },
    )
    .unwrap();
    picker.close();
}

#[test]
fn restoring_settings_honors_the_apps_writer_lock_and_clears_disabled_history() {
    let home = Home::new();
    let profile = home.config().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    let settings = profile.join("settings.json");
    let history = profile.join("recents.json");
    let original = json!({"schema_version":2, "recent_citations":true});
    std::fs::write(&settings, original.to_string()).unwrap();
    std::fs::write(
        &history,
        r#"{"groups":[{"app":"invented-app","document":null,"items":[]}],"search":[]}"#,
    )
    .unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let daemon = home.connect(Path::new(IBIS));
    std::fs::write(&settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
    wait_for(
        "the daemon to clear history after the settings edit",
        READINESS_TIMEOUT,
        || {
            let history = std::fs::read_to_string(&history).unwrap();
            if history == r#"{"generation":1,"groups":[],"search":[]}"# {
                Ok(())
            } else {
                Err(history)
            }
        },
    )
    .unwrap();
    std::fs::write(&settings, original.to_string()).unwrap();
    std::fs::write(
        &history,
        r#"{"groups":[{"app":"invented-app","document":null,"items":[]}],"search":[]}"#,
    )
    .unwrap();
    let backup = home.0.path().join("invented-backup.json");
    std::fs::write(
        &backup,
        json!({
            "ibis_settings_backup":1, "made_by":"0.3.13", "made_on":"macos",
            "settings":{"schema_version":2,"recent_citations":false}
        })
        .to_string(),
    )
    .unwrap();
    let file = ibis_os::atomic_file::open_private(&settings.with_extension("json.lock")).unwrap();
    wait_for(
        "the settings writer lock to be acquired",
        READINESS_TIMEOUT,
        || match file.try_lock() {
            Ok(()) => Ok(()),
            Err(error @ std::fs::TryLockError::WouldBlock) => Err(error),
            Err(error) => panic!("couldn’t acquire the settings writer lock: {error}"),
        },
    )
    .unwrap();
    let restore = || {
        home.command()
            .args(["settings", "import", "--json"])
            .arg(&backup)
            .output()
            .unwrap()
    };
    let held = restore();
    assert_eq!(held.status.code(), Some(5));
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(&settings).unwrap()).unwrap(),
        original
    );
    file.unlock().unwrap();
    let saved = restore();
    assert!(saved.status.success(), "{}", String::from_utf8_lossy(&saved.stderr));
    assert_eq!(
        serde_json::from_slice::<Value>(&saved.stdout).unwrap()["data"]["restored"],
        true
    );
    assert_eq!(
        std::fs::read_to_string(&history).unwrap(),
        r#"{"generation":1,"groups":[],"search":[]}"#
    );
    assert_eq!(daemon.status().pid, home.connect(Path::new(IBIS)).status().pid);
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
        Self::start_with_mode(home, "__picker_stdio")
    }

    fn start_with_mode(home: &Home, mode: &str) -> Self {
        Self::spawn(home.command().arg(mode))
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

    fn call(&mut self, method: &str, params: Value) -> Value {
        let response = self.reply(method, params);
        assert!(response["result"].is_object(), "{response}");
        response["result"].clone()
    }

    fn reply(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        write_frame(
            &mut self.input,
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        )
        .unwrap();
        // A change can be sent before the reply.
        let mut response = loop {
            let Some(frame) = read_response_frame(&mut self.output).unwrap() else {
                panic!("the engine ended during {method}: {:?}", self.child.wait());
            };
            if frame["method"] != "ibis/changed" {
                break frame;
            }
        };
        assert_eq!(response["id"], id, "{response}");
        if method == "library/open" && response["result"]["libraries"][0]["condition"] == "loading" {
            let changed = read_response_frame(&mut self.output).unwrap().unwrap();
            assert_eq!(changed["method"], "ibis/libraryChanged");
            assert_eq!(changed["params"]["revision"], response["result"]["revision"]);
            response["result"] = changed["params"].clone();
        }
        response
    }

    fn finish_editor_delivery(&mut self) -> Value {
        write_frame(&mut self.input, &json!("written")).unwrap();
        let reply = read_response_frame(&mut self.output).unwrap().unwrap();
        assert_eq!(reply["id"], self.next - 1, "{reply}");
        reply
    }

    fn close(self) {
        let Self { mut child, input, .. } = self;
        drop(input);
        assert!(child.wait().unwrap().success());
    }
}

/// The invented library the shell turns run on.
const LANTERN: &str = "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n";
const BRIDGE: &str = concat!(
    "@article{bridge,title={Invented Bridge},author={Fen, Mira and Oro, Teo},",
    "journal={Invented Review},year={2024},pages={4--9}}\n",
);

#[test]
fn the_picker_reviews_assistant_output_before_insert_or_export() {
    let home = Home::new();
    let library = home.library();
    // Chosen in an engine of its own: Undo of a switch comes before what an assistant offers.
    let mut chooser = PrivateEngine::start(&home);
    chooser.call("settings/change", json!({"operation":"choose-file","file":library}));
    chooser.close();
    let mut picker = PrivateEngine::start(&home);
    let mcp = |method, mut params: Value| {
        let mut child = home
            .command()
            .args(["mcp", "--app-libraries", "--settings-client", "codex"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
            "io.modelcontextprotocol/clientCapabilities":{}
        });
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let tools = mcp("tools/list", json!({}));
    assert!(
        !tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "lookup")
    );
    let propose = |name| {
        let reply = mcp("tools/call", json!({"name":name,"arguments":{"refs":["lantern"]}}));
        reply["result"]["structuredContent"]["proposal"]
            .as_str()
            .unwrap_or_else(|| panic!("{reply}"))
            .to_owned()
    };
    propose("propose_insert");
    propose("propose_export");
    let destination = home.0.path().join("invented-pack.zip");
    let opened = picker.call("library/open", json!({"app":null,"language":"en-US"}));
    let shown = |state: &Value| {
        let output = &state["screen"]["notice"]["assistant_output"];
        (output["id"].clone(), output["kind"].clone())
    };
    let (insert, kind) = shown(&opened["state"]);
    assert_eq!(kind, "insert");
    assert_eq!(opened["state"]["citation"], json!([]));
    assert!(!destination.exists());
    let reviewed = picker.call(
        "picker/act",
        json!({
            "intent":"assistant-output","decision":"review","id":insert
        }),
    );
    assert_eq!(reviewed["citation"][0]["row"]["title"], "Invented Lantern");
    let (export, kind) = shown(&reviewed);
    assert_eq!(kind, "export");
    assert!(!destination.exists());
    picker.call(
        "picker/act",
        json!({
            "intent":"assistant-output","decision":"review","id":export,"file":destination
        }),
    );
    assert!(std::fs::read(&destination).unwrap().starts_with(b"PK"));
    picker.close();
}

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
    picker.call("settings/change", json!({"operation":"import-style", "file":file}));
    let page = picker.call(
        "settings/detail",
        json!({"target":{"kind":"pinned-styles"},"query":"invented title style"}),
    );
    let style = page["groups"][0]["rows"][0]["id"].as_str().unwrap();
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

#[test]
fn peek_finishes_on_its_own_subscription_without_another_turn() {
    let home = Home::new();
    let mut shell = PrivateEngine::start(&home);
    shell.call("library/open", json!({"file":home.library(),"language":"en-US"}));
    let state = shell.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let snapshot = shell.call("changes/subscribe", json!({}));
    let initial = shell.call(
        "picker/peek",
        json!({"item":state["highlight"],"revision":state["revision"]}),
    );
    assert_eq!(initial["pending"], true);
    let frame = read_response_frame(&mut shell.output).unwrap().unwrap();
    let change = &frame["params"];
    assert_eq!(change["session"], snapshot["session"]);
    assert_eq!(change["revision"], state["revision"]);
    assert_eq!(change["event"]["item"], state["highlight"]);
    assert_eq!(change["event"]["peek"]["pending"], false);
    assert_eq!(
        change["event"]["peek"]["citation"]["text"],
        state["screen"]["preview"]["text"]
    );
    shell.close();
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

#[test]
fn a_dropped_pdf_is_reviewed_saved_citable_and_undone_in_one_picker_connection() {
    let home = Home::new();
    let file = home.library();
    let original = std::fs::read(&file).unwrap();
    let pdf = home.0.path().join("invented.pdf");
    let mut contents = String::from("%PDF-1.4\n");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 144 144] /Contents 4 0 R >>",
        "<< /Length 0 >>\nstream\nendstream",
        "<< /Title (Invented Atlas from a PDF) /Author (Bo Vale) >>",
    ];
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(contents.len());
        contents.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let xref = contents.len();
    contents.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        contents.push_str(&format!("{offset:010} 00000 n \n"));
    }
    contents.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    std::fs::write(&pdf, contents).unwrap();

    let mut engine = PrivateEngine::start(&home);
    engine.call("settings/change", json!({"operation":"choose-file","file":file}));
    engine.call("library/open", json!({"file":file,"language":"en-US"}));
    let looked_up = engine.call("picker/act", json!({"intent":"lookup-pdf","path":pdf}));
    assert_ne!(looked_up["screen"]["notice"]["command"], "enable-online-lookup");
    assert!(
        looked_up["screen"]["addition"]["citation"]
            .as_str()
            .unwrap()
            .contains("Invented Atlas from a PDF")
    );
    let preview = engine.call("picker/act", json!({"intent":"online","command":"add-lookup-bibtex"}));
    let review = &preview["screen"]["addition"]["review"];
    assert!(
        review["contents"]
            .as_str()
            .unwrap()
            .contains("Invented Atlas from a PDF")
    );
    assert_eq!(std::fs::read(&file).unwrap(), original);
    let saved = engine.call(
        "picker/act",
        json!({"intent":"confirm-lookup","confirm":review["confirm"]}),
    );
    assert_eq!(saved["screen"]["notice"]["command"], "undo-lookup");
    assert_eq!(saved["screen"]["notice"]["text"], "Reference and PDF saved to BibTeX.");
    let written = std::fs::read_to_string(&file).unwrap();
    let copy = std::fs::read_dir(home.0.path().join("PDFs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert!(
        written.contains(&format!("PDFs/{}", copy.file_name().to_str().unwrap())),
        "{written}"
    );
    assert_eq!(std::fs::read(copy.path()).unwrap(), std::fs::read(&pdf).unwrap());
    assert!(saved["screen"]["preview"]["text"].as_str().unwrap().contains("Vale"));
    assert_ne!(saved["highlight"]["library"], looked_up["highlight"]["library"]);
    assert_eq!(saved["highlight"], saved["screen"]["sections"][0]["rows"][0]["id"]);
    // The Library offers to take it back as well, until the picker has.
    let offered = |engine: &mut PrivateEngine| {
        engine.call("home/overview", json!({"language":"en-US"}));
        engine.call(
            "home/browse",
            json!({"language":"en-US","query":{"query":"","offset":0}}),
        )["undo"]
            .clone()
    };
    assert!(offered(&mut engine)["label"].is_string());
    let undone = engine.call("picker/act", json!({"intent":"online","command":"undo-lookup"}));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    assert!(offered(&mut engine).is_null());
    // Something else may name the copy by now, so it stays, and Undo says where.
    let text = undone["screen"]["notice"]["text"].as_str().unwrap();
    assert!(text.contains(copy.file_name().to_str().unwrap()), "{text}");
    assert!(copy.path().exists() && pdf.exists());

    // Choosing the folder keeps its PDF. Dropping the same file again selects the kept reference.
    engine.call(
        "settings/change",
        json!({"operation":"choose-file","file":home.0.path()}),
    );
    assert!(home.0.path().join("ibis-references.bib").is_file());
    engine.call("library/open", json!({"language":"en-US"}));
    let kept = engine.call("picker/act", json!({"intent":"lookup-pdf","path":pdf}));
    assert!(kept["screen"]["addition"]["existing"].is_object(), "{kept}");
    assert_ne!(kept["screen"]["notice"]["command"], "enable-online-lookup");

    let unmatched = home.0.path().join("unmatched.pdf");
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:prism="http://prismstandard.org/namespaces/basic/2.0/" prism:doi="10.5555/synthetic.pdf"/></rdf:RDF></x:xmpmeta>"#;
    std::fs::write(
        &unmatched,
        ibis_sources::pdf::invented::invented_pdf_with_details(
            &["Invented DOI fixture"],
            &[("Title", "Unmatched invented PDF")],
            Some(xmp),
        ),
    )
    .unwrap();
    let requested = engine.call("picker/act", json!({"intent":"lookup-pdf","path":unmatched}));
    assert_eq!(
        requested["screen"]["notice"]["command"], "enable-online-lookup",
        "{requested}"
    );
    let notice = requested["screen"]["notice"]["text"].as_str().unwrap();
    assert!(notice.contains("10.5555/synthetic.pdf") && !notice.contains("unmatched.pdf"));

    // The question for one text stood when another took its place: the press answers the
    // first, so it sends nothing and leaves lookups off.
    let ask = |text: &str| json!({"intent":"lookup-text","text":text});
    let enable = |state: &Value| {
        let mut actions = state["screen"]["actions"].as_array().unwrap().iter();
        let action = actions.find(|action| action["id"] == "enable-online-lookup").unwrap();
        action["intent"].clone()
    };
    let package = enable(&engine.call("picker/act", ask("pypi:lamp")));
    let other = engine.call("picker/act", ask("npm:lamp"));
    let held = engine.call("picker/act", package);
    assert_eq!(held["screen"]["notice"], other["screen"]["notice"]);
    let older = enable(&engine.call("picker/act", ask("invented marsh lanterns")));
    assert!(older["sends"].as_str().unwrap().contains("invented marsh lanterns"));
    let private = engine.call("picker/act", ask("a private diary"));
    let kept = engine.call("picker/act", older);
    assert_eq!(kept["screen"]["notice"], private["screen"]["notice"]);
    let still = engine.call("picker/act", ask("invented marsh lanterns"));
    assert_eq!(still["screen"]["notice"]["command"], "enable-online-lookup");

    let ris = "TY  - BOOK\r\nTI  - Invented Observatory\r\nAU  - Vale, Ada\r\nER  -";
    engine.call("picker/act", json!({"intent":"type","query":ris}));
    let asks = engine.call("picker/act", json!({"intent":"online","command":"lookup-online"}));
    assert_eq!(asks["screen"]["notice"]["command"], "enable-online-lookup");
    // Give consent on locally parsed text. This enables the setting without making a request.
    let pasted = engine.call(
        "picker/act",
        json!({"intent":"online","command":"enable-online-lookup"}),
    );
    assert!(
        pasted["screen"]["addition"]["citation"]
            .as_str()
            .is_some_and(|text| text.contains("Invented Observatory")),
        "{pasted}"
    );
    let asks_again = engine.call("picker/act", json!({"intent":"lookup-pdf","path":unmatched}));
    assert_eq!(asks_again["screen"]["notice"]["command"], "enable-online-lookup");
    engine.close();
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
    let mut choose = |key: &str| {
        let file = home.0.path().join(format!("{key}.bib"));
        std::fs::write(&file, format!("@book{{{key},title={{Invented {key}}}}}\n")).unwrap();
        engine.call("settings/change", json!({"operation":"choose-file","file":file}));
        engine.call("settings/change", json!({"operation":"keep-bib","file":kept}));
        engine.call("library/open", json!({"language":"en-US"}));
        until("the library opens", &mut || {
            let state = engine.call("picker/act", json!({"intent":"type","query":key}));
            state["screen"]["sections"]
                .to_string()
                .contains(&format!("Invented {key}"))
        });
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
    cited: u32,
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
        self.engine.call(
            "library/open",
            json!({"app":self.app.id,"file":self.library,"language":"en-US"}),
        );
        let mut known = self.engine.call("changes/subscribe", json!({"desktop":true}));
        let changes = known["changes"].as_array_mut().unwrap().iter_mut();
        self.news = changes
            .map(|change| change["event"].take())
            .rfind(|event| event["kind"] == "project-additions");
    }

    /// One Copy up to its grant, which is held for the shell's answer.
    fn cite(&mut self) -> Value {
        self.cite_key("lantern")
    }

    fn cite_key(&mut self, key: &str) -> Value {
        self.cited += 1;
        let state = self.engine.call("picker/act", json!({"intent":"type","query":key}));
        let preview = &state["screen"]["preview"];
        assert_eq!(preview["text"], format!("[@{key}]"), "{preview}");
        self.engine.reply(
            "picker/deliver",
            json!({
                "ticket":preview["ticket"], "content_hash":preview["content_hash"],
                "intent":{"action":"copy"}, "delivery":format!("{:032x}", self.cited),
            }),
        )
    }

    fn answer(&mut self, ack: &str) {
        write_frame(&mut self.engine.input, &json!(ack)).unwrap();
    }

    /// End the engine, which finishes its additions first; the `.bib` it leaves.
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
        let file = self.home.config().join(PICKER_PROFILE).join("cited-references.json");
        let saved = std::fs::read(file).unwrap_or_else(|_| br#"{"entries":[]}"#.to_vec());
        let mut saved: Value = serde_json::from_slice(&saved).unwrap();
        serde_json::from_value(saved["entries"].take()).unwrap()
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

    /// Answer the notice that the picker showed in `state`.
    fn answer_notice(&mut self, state: &Value, feedback: &str) -> Value {
        let notice = &state["screen"]["notice"];
        let (opening, prompt) = (&notice["opening"], &notice["prompt"]);
        self.engine.call(
            "picker/act",
            json!({"intent":"notice-feedback","opening":opening,"prompt":prompt,"feedback":feedback}),
        )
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

/// Reading and flushing the `.bib` take three seconds each here, more than a
/// Return has, though it holds only fifteen entries.
#[test]
fn a_citation_arrives_in_time_while_a_small_bib_is_slow_to_save() {
    let entries: String = (0..15)
        .map(|number| format!("@book{{invented{number},title={{Invented {number}}}}}\n"))
        .collect();
    let mut picker = ProjectPicker::new(&entries, LANTERN, true);
    // The second one comes while the first is still being saved.
    for _ in 0..2 {
        let started = std::time::Instant::now();
        let grant = picker.cite();
        assert_eq!(grant["result"]["text"], "[@lantern]", "{grant}");
        picker.answer("written");
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(picker.bib(), entries);
    }
    picker.all_added();
    assert_eq!(picker.close().matches("@book{").count(), 16);
}

/// Every Return writes down what it owes, so saving that list must not make the
/// next one wait either.
#[test]
fn a_citation_arrives_in_time_while_the_list_of_additions_is_slow_to_save() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    let slow = ProjectPicker::engine(&picker.home, Some("cited-references.json"));
    std::mem::replace(&mut picker.engine, slow).close();
    picker.open();
    for _ in 0..4 {
        let started = std::time::Instant::now();
        let grant = picker.cite();
        assert_eq!(grant["result"]["text"], "[@lantern]", "{grant}");
        picker.answer("written");
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        // The next one meets the list while it is being saved.
        std::thread::sleep(Duration::from_millis(700));
    }
    picker.all_added();
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn a_citation_that_did_not_arrive_leaves_the_projects_bib_alone() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite()["result"].is_object());
    assert_eq!(picker.rows().len(), 1);
    picker.answer("declined");
    // The next citation shows that nothing of the first one was waiting.
    assert!(picker.cite()["result"].is_object());
    assert_eq!(picker.rows().len(), 1);
    picker.answer("declined");
    assert_eq!(picker.close(), "% Invented\n");
}

#[test]
fn a_failed_addition_names_the_paper_and_one_press_tries_again() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite()["result"].is_object());
    // Its drive is gone.
    std::fs::remove_file(&picker.bib).unwrap();
    picker.answer("written");
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented atlas", "project.bib"]);
    assert!(!open["text"].as_str().unwrap().contains("library file"), "{open}");
    assert_eq!(decisions(&open), ["try-again", "dismiss"]);
    assert!(!picker.bib.exists());
    // The picker shows it too.
    let state = picker
        .engine
        .call("picker/act", json!({"intent":"type","query":"lantern"}));
    assert_eq!(state["screen"]["notice"]["text"], open["text"], "{state}");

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
    // Its drive is gone.
    std::fs::remove_file(&picker.bib).unwrap();
    for key in ["lantern", "bridge"] {
        assert!(picker.cite_key(key)["result"].is_object());
        picker.answer("written");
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

/// Two libraries can give one key to two papers.
#[test]
fn dismissing_a_message_keeps_another_paper_with_the_same_key() {
    let mut picker = ProjectPicker::new(NEVER_CLOSED, LANTERN, false);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    picker.open_reference();
    std::fs::write(&picker.library, LANTERN.replace("Invented Lantern", "Quiet Harbor")).unwrap();
    picker.crash(false);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    while picker.rows().iter().any(|row| row["trouble"].is_null()) {
        picker.additions(|_| true);
    }
    let state = picker.engine.call("picker/act", json!({"intent":"type","query":""}));
    picker.answer_notice(&state, "dismissed");
    let left = picker.rows();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["fields"]["title"], "Quiet Harbor");
    picker.engine.close();
}

#[test]
fn a_late_dismiss_leaves_the_next_message_alone() {
    let mut picker = ProjectPicker::new(NEVER_CLOSED, &format!("{LANTERN}{BRIDGE}"), false);
    for key in ["lantern", "bridge"] {
        assert!(picker.cite_key(key)["result"].is_object());
        picker.answer("written");
    }
    let text = |news: &Value| news["open"][0]["text"].as_str().unwrap_or_default().to_owned();
    let both = |news: &Value| text(news).contains("Invented Lantern") && text(news).contains("more reference");
    let open = picker.additions(both)["open"][0].clone();
    let search = json!({"intent":"type","query":""});
    let first = picker.engine.call("picker/act", search.clone());
    assert_eq!(first["screen"]["notice"]["text"], open["text"]);
    // Dismissed in the menu bar meanwhile.
    picker.decide(&open, "dismiss");
    let next = picker.engine.call("picker/act", search);
    names(&next["screen"]["notice"], &["Invented Bridge"]);
    let state = picker.answer_notice(&first, "dismissed");
    assert_eq!(state["screen"]["notice"], next["screen"]["notice"]);
    assert_eq!(picker.rows().len(), 1);
    picker.answer_notice(&state, "dismissed");
    assert!(picker.rows().is_empty());
    picker.engine.close();
}

#[test]
fn a_later_citation_adds_what_an_earlier_one_could_not() {
    let mut picker = ProjectPicker::new(NEVER_CLOSED, LANTERN, false);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    let open = picker.open_reference();
    assert_eq!(decisions(&open), ["dismiss"], "trying again cannot repair the file");
    std::fs::write(&picker.bib, "% Repaired\n").unwrap();
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    picker.all_added();
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn a_key_that_names_another_work_in_the_bib_is_never_written_or_changed() {
    let other = "@book{lantern,title={Invented Harbor},author={Fen, Mira},year={2019},doi={10.5555/harbor}}\n";
    // Before the engine knows the file, the citation goes ahead and both works are named.
    let mut picker = ProjectPicker::new(other, LANTERN_WITH_DOI, true);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented Harbor", "lantern"]);
    assert_eq!(decisions(&open), ["open-reference", "dismiss"]);
    assert_eq!(picker.decide(&open, "open-reference")["query"], "lantern");
    assert_eq!(picker.bib(), other);
    // Once it knows the file, the same key is refused before it is cited.
    let refused = picker.cite();
    assert!(refused["error"].to_string().contains("conflicting"), "{refused}");
    // The warning stays until the person dismisses it.
    assert_eq!(picker.rows().len(), 1);
    picker.decide(&open, "dismiss");
    assert!(picker.rows().is_empty());
    assert_eq!(picker.bib(), other);
    picker.engine.close();
}

/// A translated title can belong to the same paper, so it only warns.
#[test]
fn a_key_with_another_title_is_cited_and_then_warned_about() {
    // A like title does not hide other authors in another year.
    for title in ["The Invented Lantern", "Quiet Harbor"] {
        let other = format!("@book{{lantern,title={{{title}}},author={{Fen, Mira}},year={{2019}}}}\n");
        let mut picker = ProjectPicker::new(&other, LANTERN, false);
        // The second time, the engine knows the file before the citation.
        for _ in 0..2 {
            let grant = picker.cite();
            assert_eq!(grant["result"]["text"], "[@lantern]", "{grant}");
            picker.answer("written");
            let open = picker.open_reference();
            names(&open, &["lantern", "Invented Lantern", title, "Invented atlas"]);
            names(&open, &["project.bib", "replace the citation in your text"]);
            picker.decide(&open, "dismiss");
            picker.additions(|news| news["open"] == json!([]));
        }
        assert_eq!(picker.close(), other);
    }
}

/// Nothing is added here, but the person still cited the wrong paper.
#[test]
fn a_project_that_adds_nothing_still_warns_about_a_key_of_another_work() {
    let harbor = "@book{lantern,title={Quiet Harbor},author={Fen, Mira},year={2019},doi={10.5555/harbor}}\n";
    let alias = harbor.replace("{lantern,", "{harbor,ids={lantern},");
    for bib in [harbor, &alias, "% Invented\n"] {
        let mut picker = ProjectPicker::new(bib, LANTERN_WITH_DOI, false);
        picker.restart(Some("project.bib"), |saved| {
            saved["writings"][0]["append_to_bibliography"] = json!(false);
        });
        // The file is still being read for the first time.
        let grant = picker.cite();
        assert_eq!(grant["result"]["text"], "[@lantern]", "{grant}");
        picker.answer("written");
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
fn an_open_row_keeps_its_key_from_another_work() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN_WITH_DOI, true);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    let harbor = LANTERN_WITH_DOI.replace("Invented Lantern", "Quiet Harbor");
    let harbor = harbor.replace("5555/lantern", "5555/harbor");
    std::fs::write(&picker.library, harbor).unwrap();
    picker.crash(true);
    let refused = picker.cite();
    assert!(refused["error"].to_string().contains("conflicting"), "{refused}");
    picker.engine.close();
}

#[test]
fn a_crash_loses_no_sent_citation_and_adds_none_that_may_not_have_arrived() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, true);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    // The answer to a later turn shows that the engine took the acknowledgement.
    picker.engine.call("settings/read", json!({"operation":"read"}));
    picker.crash(false);
    picker.additions(|news| news["undo"].is_object());
    assert_eq!(picker.bib().matches("@book{lantern,").count(), 1);

    std::fs::write(&picker.bib, "% Emptied\n").unwrap();
    assert!(picker.cite()["result"].is_object());
    picker.crash(false);
    let open = picker.open_reference();
    names(&open, &["Invented Lantern", "Invented atlas"]);
    assert_eq!(decisions(&open), ["add", "dismiss"]);
    assert_eq!(picker.bib(), "% Emptied\n");
    // Pressed in the picker this time.
    let state = picker
        .engine
        .call("picker/act", json!({"intent":"type","query":"lantern"}));
    assert_eq!(state["screen"]["notice"]["text"], open["text"], "{state}");
    picker.answer_notice(&state, "answered");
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
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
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
    assert_eq!(decisions(&open), ["add", "dismiss"]);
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
        assert!(picker.cite_key(key)["result"].is_object());
        picker.answer("written");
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

/// Two projects, or two documents, can rest on one entry: Undo for the first
/// citation would take it from the second.
#[test]
fn citing_again_from_the_same_file_ends_the_undo_of_the_reference_it_added() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, false);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
    picker.additions(|news| news["undo"].is_null());
    let request = json!({"undo":undo["change"],"language":"en-US"});
    let undone = picker.engine.call(shell_action(ActionId::ProjectUndo), request);
    assert_eq!(undone["undone"], false, "{undone}");
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

/// A Return does not even ask whether a project's file is there.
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
        assert_eq!(grant["result"]["text"], "[@lantern]", "{grant}");
        picker.answer("written");
    }
    picker.all_added();
    assert_eq!(picker.close().matches("@book{lantern,").count(), 1);
}

#[test]
fn quitting_waits_briefly_for_a_stuck_bib_and_the_next_start_adds_the_paper() {
    let mut picker = ProjectPicker::new("% Invented\n", LANTERN, true);
    assert!(picker.cite()["result"].is_object());
    picker.answer("written");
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
    let query = json!({"intent":"type","query":"lantern"});
    let typed = shell_turn(&mut picker.engine, "picker/act", query);
    let preview = &typed[1]["engine"]["result"]["screen"]["preview"];
    assert_eq!(preview["text"], "[@lantern]", "{preview}");
    let delivered = shell_turn(
        &mut picker.engine,
        "picker/deliver",
        json!({
            "ticket":preview["ticket"], "content_hash":preview["content_hash"],
            "intent":{"action":"copy"}, "delivery":"0123456789abcdef0123456789abcdef",
        }),
    );
    picker.answer("written");
    let undo = picker.additions(|news| news["undo"].is_object())["undo"].clone();
    assert_eq!(undo["label"], "Undo Bibliography Append for Invented atlas", "{undo}");
    let appended = picker.bib();
    assert!(appended.starts_with(before) && appended.contains("@book{lantern,"));
    // It undoes the addition itself, whatever the project is called or uses now.
    for change in [
        json!({"operation":"set-project-file","name":"Invented atlas","file":null}),
        json!({"operation":"name-project","existing":"Invented atlas","name":"Atlas of islands"}),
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
    let mut turns = typed;
    turns.extend(delivered);
    turns.push(json!({"shell":"written"}));
    turns.extend(undone);
    turns.extend(spent);
    turns.extend(settled);
    turns
}

const INVENTED_EDITOR_TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn editor_settings(home: &Home, port: u16) -> PathBuf {
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    let path = profile.join("settings.json");
    let settings = json!({
        "schema_version": 2,
        "library": {"bibtex": home.library()},
        "editor_endpoint": {"port":port, "token":INVENTED_EDITOR_TOKEN}
    });
    std::fs::write(&path, settings.to_string()).unwrap();
    path
}

fn editor_http(port: u16, query: &str, headers: &str) -> std::net::TcpStream {
    let mut socket = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        socket,
        "GET /{INVENTED_EDITOR_TOKEN}/better-bibtex/cayw?{query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}\r\n"
    )
    .unwrap();
    socket
}

fn http_reply(mut socket: std::net::TcpStream) -> String {
    let mut reply = String::new();
    socket.read_to_string(&mut reply).unwrap();
    reply
}

/// The next change of this kind. One that never comes fails the test.
fn desktop_event(listener: &mut PrivateEngine, kind: &str) -> Value {
    let PrivateEngine { child, output, .. } = listener;
    std::thread::scope(|scope| {
        let (_found, waiting) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            if waiting.recv_timeout(Duration::from_secs(30)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                let _ = child.kill();
            }
        });
        loop {
            let frame = read_response_frame(output).ok().flatten();
            let frame = frame.unwrap_or_else(|| panic!("no {kind} change came"));
            assert_eq!(frame["method"], "ibis/changed");
            assert!(frame.get("id").is_none());
            if frame["params"]["event"]["kind"] == kind {
                return frame["params"]["event"].clone();
            }
        }
    })
}

#[test]
fn private_and_warm_desktops_cannot_displace_an_editor_owner() {
    for (first, second) in [
        ("__picker_stdio", "__picker_daemon"),
        ("__picker_daemon", "__picker_stdio"),
    ] {
        let home = Home::new();
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let settings = editor_settings(&home, port);
        let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
        home.connect(Path::new(IBIS));
        let mut owner = PrivateEngine::start_with_mode(&home, first);
        let mut rival = PrivateEngine::start_with_mode(&home, second);
        owner.call("library/open", json!({"language":"en-US"}));
        owner.call("changes/subscribe", json!({"desktop":true}));
        assert!(owner.call("settings/read", json!({"operation":"read"}))["editor_endpoint"]["address"].is_string());
        let editor = editor_http(port, "format=citet", "");
        let request = desktop_event(&mut owner, "editor");
        rival.call("changes/subscribe", json!({"desktop":true}));
        let state = rival.call("settings/read", json!({"operation":"read"}));
        assert!(state["editor_endpoint"]["address"].is_null());
        assert!(
            std::fs::read_to_string(&settings)
                .unwrap()
                .contains(INVENTED_EDITOR_TOKEN)
        );
        let open = json!({"language":"en-US","editor":request["request"]});
        assert_eq!(
            rival.reply("library/open", open.clone())["error"]["data"]["code"],
            "not-found"
        );
        owner.call("library/open", open.clone());
        owner.call("library/open", open);
        let state = owner.call("picker/act", json!({"intent":"type","query":"lantern"}));
        let preview = &state["screen"]["preview"];
        owner.call(
            "picker/deliver",
            json!({
                "ticket":preview["ticket"], "content_hash":preview["content_hash"],
                "intent":{"action":"return","shown":"send-to-editor"}, "delivery":"c".repeat(32)
            }),
        );
        assert_eq!(owner.finish_editor_delivery()["result"], true);
        assert!(http_reply(editor).ends_with(r"\citet{lantern}"));
        owner.close();
        wait_for("editor ownership handoff", READINESS_TIMEOUT, || {
            let state = rival.call("settings/read", json!({"operation":"read"}));
            state["editor_endpoint"]["address"]
                .is_string()
                .then_some(())
                .ok_or("still owned")
        })
        .unwrap();
        assert!(http_reply(editor_http(port, "probe=true", "")).ends_with("\r\n\r\nready"));
        rival.close();
    }
}

/// Capture desktop changes while driving the actual HTTP listener and held
/// picker turn. The editor cannot see a response before the shell's copy.
#[test]
fn desktop_editor_delivery_obeys_claims_disconnects_and_revocation() {
    let home = Home::new();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let settings = editor_settings(&home, port);
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let mut wait = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let snapshot = wait.call("changes/subscribe", json!({"desktop":true}));
    let initial = snapshot["changes"].as_array().unwrap();
    assert!(
        initial
            .iter()
            .any(|c| c["event"]["kind"] == "editor" && c["event"]["request"].is_null())
    );
    let state = picker.call("settings/read", json!({"operation":"read"}));
    assert_eq!(state["editor_endpoint"]["on"], true);
    assert_eq!(
        state["editor_endpoint"]["address"],
        format!("http://127.0.0.1:{port}/{INVENTED_EDITOR_TOKEN}/better-bibtex/cayw")
    );
    let unchanged = picker.call("settings/change", json!({"operation":"set-editor-endpoint","on":true}));
    assert_eq!(unchanged["editor_endpoint"], state["editor_endpoint"]);
    assert!(http_reply(editor_http(port, "probe=true", "")).ends_with("\r\n\r\nready"));
    let browser = http_reply(editor_http(
        port,
        "format=pandoc",
        "Origin: https://invented.example\r\n",
    ));
    assert!(browser.starts_with("HTTP/1.1 403 "));
    assert!(!browser.contains(INVENTED_EDITOR_TOKEN));

    picker.call("library/open", json!({"language":"en-US"}));
    picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    picker.call("picker/act", json!({"intent":"add"}));
    let abandoned = editor_http(port, "format=pandoc", "");
    assert!(desktop_event(&mut wait, "editor")["request"].is_string());
    drop(abandoned);
    assert!(desktop_event(&mut wait, "editor")["request"].is_null());
    let mut editor = editor_http(port, "format=citet&clipboard=1", "");
    editor.shutdown(std::net::Shutdown::Write).unwrap();
    let mut interim = [0; b"HTTP/1.1 102 Processing\r\n\r\n".len()];
    editor.read_exact(&mut interim).unwrap();
    assert_eq!(&interim, b"HTTP/1.1 102 Processing\r\n\r\n");
    let request = desktop_event(&mut wait, "editor");
    assert!(request["request"].is_string(), "{request}");
    assert!(http_reply(editor_http(port, "format=pandoc", "")).starts_with("HTTP/1.1 409 "));
    let open = json!({"language":"en-US","editor":request["request"]});
    let mut private = PrivateEngine::start_with_mode(&home, "__picker_stdio");
    let wrong_daemon = private.reply("library/open", open.clone());
    assert_eq!(wrong_daemon["error"]["data"]["code"], "not-found");
    let opened = picker.call("library/open", open.clone());
    let plan = &opened["state"]["screen"]["delivery_plan"];
    assert_eq!(plan["action"], "send-to-editor");
    assert_eq!(plan["title"], "Send to Editor");
    let scope = &opened["state"]["format_scope"];
    assert_eq!(scope["from"], "editor");
    assert_eq!(scope["kind"], "keys");
    assert_eq!(scope["usual_suggested"], false);
    assert_eq!(opened["paste_enabled"], false);
    let mut other = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let wrong_connection = other.reply("library/open", open);
    assert_eq!(wrong_connection["error"]["data"]["code"], "not-found");
    other.close();
    let refused = picker.reply("picker/act", json!({"intent":"use-format","id":"apa"}));
    assert!(refused["error"].is_object());

    let state = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let refused = picker.reply("picker/why-format", json!({"revision":state["revision"]}));
    assert_eq!(refused["error"]["data"]["code"], "usage");
    let preview = &state["screen"]["preview"];
    let delivery = json!({
        "ticket":preview["ticket"], "content_hash":preview["content_hash"],
        "intent":{"action":"return","shown":"paste"}, "delivery":"0123456789abcdef0123456789abcdef"
    });
    let mut stale = delivery.clone();
    stale["ticket"] = json!("old-ticket");
    assert!(picker.reply("picker/deliver", stale)["error"].is_object());
    let grant = picker.call("picker/deliver", delivery);
    assert_eq!(grant["text"], r"\citet{lantern}");
    assert_eq!(grant["editor"]["copy"], true);
    assert_eq!(grant["plan"]["action"], "send-to-editor");
    assert_eq!(grant["give_back"], false);
    editor.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    // Only interim responses may arrive before the shell acknowledges the copy.
    loop {
        match editor.peek(&mut [0]) {
            Ok(1) => {
                editor.read_exact(&mut interim).unwrap();
                assert_eq!(&interim, b"HTTP/1.1 102 Processing\r\n\r\n");
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                break;
            }
            other => panic!("unexpected editor read: {other:?}"),
        }
    }
    editor.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(picker.finish_editor_delivery()["result"], true);
    assert!(http_reply(editor).ends_with("\r\n\r\n\\citet{lantern}"));

    let ended = desktop_event(&mut wait, "editor");
    assert!(ended["request"].is_null());
    for action in ["copy", "return"] {
        let socket = editor_http(port, "format=citet", "");
        let pending = desktop_event(&mut wait, "editor");
        picker.call("library/open", json!({"language":"en-US", "editor":pending["request"]}));
        let state = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
        let preview = &state["screen"]["preview"];
        let grant = picker.call("picker/deliver", json!({
            "ticket":preview["ticket"], "content_hash":preview["content_hash"],
            "intent":if action == "copy" { json!({"action":"copy"}) } else { json!({"action":"return","shown":"send-to-editor"}) },
            "delivery":if action == "copy" { "a".repeat(32) } else { "b".repeat(32) }
        }));
        if action == "copy" {
            assert_eq!(grant["plan"]["action"], "copy");
            assert_eq!(grant["editor"]["copy"], true);
            assert_eq!(grant["text"], r"\citet{lantern}");
            assert_eq!(picker.finish_editor_delivery()["result"], true);
            assert!(http_reply(socket).ends_with("\r\n\r\n"));
        } else {
            socket2::SockRef::from(&socket)
                .set_linger(Some(Duration::ZERO))
                .unwrap();
            drop(socket);
            // Wait for the editor's disconnect watcher before acknowledging the grant.
            let disconnected = desktop_event(&mut wait, "editor");
            assert!(disconnected["request"].is_null());
            assert_eq!(picker.finish_editor_delivery()["error"]["data"]["code"], "cancelled");
        }
        let state = picker.call("picker/format", json!({}));
        assert_ne!(state["format_scope"]["from"], "editor");
        assert_ne!(state["screen"]["delivery_plan"]["action"], "send-to-editor");
        if action == "copy" {
            assert!(desktop_event(&mut wait, "editor")["request"].is_null());
        } else {
            assert_eq!(state["query"], "lantern");
            assert_ne!(state["screen"]["preview"]["ticket"], preview["ticket"]);
        }
    }
    picker.call("picker/act", json!({"intent":"dismiss"}));
    let resumed = picker.call("library/open", json!({"language":"en-US","resume":true}));
    assert_eq!(resumed["state"]["citation"][0]["row"]["title"], "Invented Lantern");

    let cancelled = editor_http(port, "format=pandoc", "");
    let pending = desktop_event(&mut wait, "editor");
    picker.call("library/open", json!({"language":"en-US", "editor":pending["request"]}));
    picker.call("picker/act", json!({"intent":"dismiss"}));
    assert!(http_reply(cancelled).ends_with("\r\n\r\n"));

    assert!(desktop_event(&mut wait, "editor")["request"].is_null());
    let mut revoked = editor_http(port, "format=pandoc", "");
    let pending = desktop_event(&mut wait, "editor");
    assert!(pending["request"].is_string());
    let saved = picker.call("settings/change", json!({"operation":"set-editor-endpoint","on":false}));
    assert_eq!(saved["editor_endpoint"]["on"], false);
    assert!(saved["editor_endpoint"]["address"].is_null());
    assert!(
        !std::fs::read_to_string(settings)
            .unwrap()
            .contains(INVENTED_EDITOR_TOKEN)
    );
    let mut data = Vec::new();
    let closed = revoked.read_to_end(&mut data);
    assert!(matches!(&closed, Ok(0)) || closed.is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionReset));
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
    wait.close();
    picker.close();
}

#[test]
fn the_citation_that_waited_for_an_editor_stays_in_its_library() {
    let home = Home::new();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    editor_settings(&home, port);
    let lanterns = home.library();
    std::fs::write(&lanterns, format!("{LANTERN}{BRIDGE}")).unwrap();
    let rivers = home.0.path().join("rivers.bib");
    std::fs::write(
        &rivers,
        "@book{delta,title={River Delta},author={Fen, Bo},year={2026}}\n",
    )
    .unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let mut wait = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    wait.call("changes/subscribe", json!({"desktop":true}));
    let cited = |state: &Value| -> Vec<Value> {
        let entries = state["citation"].as_array().unwrap().iter();
        let added = entries.filter(|entry| entry["added"] == true);
        added
            .map(|entry| json!([entry["row"]["title"], entry["details"]]))
            .collect()
    };
    let add = |picker: &mut PrivateEngine, query: &str| {
        picker.call("picker/act", json!({"intent":"type","query":query}));
        cited(&picker.call("picker/act", json!({"intent":"add"})))
    };
    let press = |picker: &mut PrivateEngine, app: &str| {
        picker.call("picker/act", json!({"intent":"dismiss"}));
        let request = json!({"language":"en-US","resume":true,"summoned":true,"app":app});
        cited(&picker.call("library/open", request)["state"])
    };
    let choose = |picker: &mut PrivateEngine, file: &Path| {
        picker.call("settings/change", json!({"operation":"choose-file","file":file}));
        let request = json!({"language":"en-US","resume":true,"summoned":false,"reload":true});
        cited(&picker.call("library/open", request)["state"])
    };
    let nothing = Vec::<Value>::new();

    // One citation waits when an editor asks for another, and the shortcut is pressed elsewhere.
    picker.call("library/open", json!({"language":"en-US","resume":true}));
    let waited = add(&mut picker, "lantern p. 31");
    let socket = editor_http(port, "format=pandoc", "");
    let mut request = desktop_event(&mut wait, "editor");
    while request["request"].is_null() {
        request = desktop_event(&mut wait, "editor");
    }
    picker.call("library/open", json!({"language":"en-US","editor":request["request"]}));
    let collected = add(&mut picker, "bridge p. 52");
    assert_eq!((waited.len(), collected.len()), (1, 1));
    assert_eq!(press(&mut picker, "invented-one.exe"), collected);
    assert!(http_reply(socket).ends_with("\r\n\r\n"));

    // Another library shows neither of them, and Undo comes back to both.
    assert_eq!(choose(&mut picker, &rivers), nothing);
    picker.call("picker/act", json!({"intent":"undo"}));
    assert_eq!(press(&mut picker, "invented-two.exe"), collected);
    assert_eq!(choose(&mut picker, &rivers), nothing);
    let river = add(&mut picker, "delta");
    assert_eq!(river.len(), 1);
    assert_eq!(choose(&mut picker, &lanterns), collected);

    // So does an engine that starts anew. Undo takes the last library choice back first.
    assert_eq!(choose(&mut picker, &rivers), river);
    picker.call("picker/act", json!({"intent":"undo"}));
    assert_eq!(press(&mut picker, "invented-three.exe"), collected);
    picker.close();
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    assert_eq!(press(&mut picker, "invented-four.exe"), collected);
    let undone = picker.call("picker/act", json!({"intent":"undo"}));
    assert_eq!(cited(&undone), waited);
    assert_eq!(choose(&mut picker, &rivers), river);
    wait.close();
    picker.close();
}

#[test]
fn what_was_collected_for_an_editor_comes_along_to_another_app() {
    let home = Home::new();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    editor_settings(&home, port);
    std::fs::write(home.library(), format!("{LANTERN}{BRIDGE}")).unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let mut wait = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    wait.call("changes/subscribe", json!({"desktop":true}));
    let cited = |state: &Value| -> Vec<Value> {
        let entries = state["citation"].as_array().unwrap().iter();
        entries
            .filter(|entry| entry["added"] == true)
            .map(|entry| json!([entry["row"]["title"], entry["details"]]))
            .collect()
    };
    let add = |picker: &mut PrivateEngine, query: &str| {
        picker.call("picker/act", json!({"intent":"type","query":query}));
        picker.call("picker/act", json!({"intent":"add"}))
    };
    // The Mac and Windows close the picker first, GNOME opens it anew at once.
    for closes in [true, false] {
        // One citation was waiting already when the editor asked.
        picker.call("library/open", json!({"language":"en-US","resume":true}));
        picker.call("picker/act", json!({"intent":"start-over"}));
        let waiting = cited(&add(&mut picker, "lantern p. 3"));
        let socket = editor_http(port, "format=pandoc", "");
        let mut request = desktop_event(&mut wait, "editor");
        while request["request"].is_null() {
            request = desktop_event(&mut wait, "editor");
        }
        picker.call("library/open", json!({"language":"en-US","editor":request["request"]}));
        add(&mut picker, "lantern p. 417");
        let state = add(&mut picker, "bridge");
        let first = state["citation"][0]["row"]["id"].clone();
        let state = picker.call("picker/act", json!({"intent":"reorder","item":first,"step":1}));
        let collected = cited(&state);
        assert_eq!(collected.len(), 2, "{state}");

        // The opening shortcut in another app.
        if closes {
            picker.call("picker/act", json!({"intent":"dismiss"}));
        }
        let opened = picker.call("library/open", json!({"language":"en-US","resume":true}));
        assert!(http_reply(socket).ends_with("\r\n\r\n"), "the editor gets nothing");
        assert_eq!(cited(&opened["state"]), collected, "closes: {closes}");
        assert_ne!(opened["state"]["screen"]["delivery_plan"]["action"], "send-to-editor");
        let undone = picker.call("picker/act", json!({"intent":"undo"}));
        assert_eq!(cited(&undone), waiting, "the one that waited is an Undo away");
        let again = picker.call("picker/act", json!({"intent":"redo"}));
        assert_eq!(cited(&again), collected);
    }

    // Another request in between and a new engine lose neither of the two.
    picker.call("picker/act", json!({"intent":"start-over"}));
    let waiting = cited(&add(&mut picker, "lantern p. 3"));
    let mut collected = Vec::new();
    for query in ["bridge p. 5", ""] {
        let socket = editor_http(port, "format=pandoc", "");
        let mut request = desktop_event(&mut wait, "editor");
        while request["request"].is_null() {
            request = desktop_event(&mut wait, "editor");
        }
        picker.call("library/open", json!({"language":"en-US","editor":request["request"]}));
        if !query.is_empty() {
            collected = cited(&add(&mut picker, query));
        }
        picker.call("picker/act", json!({"intent":"dismiss"}));
        assert!(http_reply(socket).ends_with("\r\n\r\n"));
    }
    picker.close();
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let opened = picker.call("library/open", json!({"language":"en-US","resume":true}));
    assert_eq!(cited(&opened["state"]), collected);
    let undone = picker.call("picker/act", json!({"intent":"undo"}));
    assert_eq!(cited(&undone), waiting);

    // What the editor has got is never offered again, also when Ibis can't record it.
    picker.call("picker/act", json!({"intent":"start-over"}));
    let socket = editor_http(port, "format=pandoc", "");
    let mut request = desktop_event(&mut wait, "editor");
    while request["request"].is_null() {
        request = desktop_event(&mut wait, "editor");
    }
    picker.call("library/open", json!({"language":"en-US","editor":request["request"]}));
    let state = add(&mut picker, "bridge");
    let preview = &state["screen"]["preview"];
    picker.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"], "content_hash":preview["content_hash"],
            "intent":{"action":"return","shown":"send-to-editor"}, "delivery":"c".repeat(32)
        }),
    );
    let record = home.config().join(PICKER_PROFILE).join("deliveries.json");
    std::fs::remove_file(&record).unwrap();
    std::fs::create_dir(&record).unwrap();
    let unrecorded = picker.finish_editor_delivery();
    std::fs::remove_dir(&record).unwrap();
    assert!(unrecorded["error"].is_object(), "{unrecorded}");
    assert!(http_reply(socket).contains("bridge"));
    picker.call("picker/act", json!({"intent":"dismiss"}));
    let opened = picker.call("library/open", json!({"language":"en-US","resume":true}));
    assert_eq!(cited(&opened["state"]), Vec::<Value>::new());
    wait.close();
    picker.close();
}

#[test]
fn an_older_picker_beside_a_newer_daemon_opens_its_own_engine() {
    let home = Home::new();
    let older = home.older_build();
    let mut daemon = Process(spawn_copy(home.command().arg("daemon")));
    let newer = home.connect(Path::new(IBIS)).status().pid;
    let mut picker = PrivateEngine::spawn(home.program(&older).arg("__picker_daemon"));
    let state = picker.call("settings/read", json!({"operation":"read"}));
    assert!(state.is_object());
    picker.close();
    assert!(daemon.0.try_wait().unwrap().is_none(), "the newer daemon keeps running");
    let status = home.command().arg("__daemon_status").output().unwrap();
    assert!(status.status.success());
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["pid"], newer);
}

#[test]
fn editor_endpoint_forgets_an_address_when_the_port_is_taken() {
    let home = Home::new();
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let path = editor_settings(&home, occupied.local_addr().unwrap().port());
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let mut picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let mut listener = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    listener.call("changes/subscribe", json!({"desktop":true}));
    let state = picker.call("settings/read", json!({"operation":"read"}));
    assert_eq!(state["editor_endpoint"]["on"], false);
    assert!(state["editor_endpoint"]["address"].is_null());
    assert!(state["editor_endpoint"]["note"].as_str().unwrap().contains("port"));
    assert!(!std::fs::read_to_string(path).unwrap().contains(INVENTED_EDITOR_TOKEN));
    let saved = picker.call("settings/change", json!({"operation":"set-editor-endpoint","on":false}));
    assert!(saved["editor_endpoint"]["note"].is_null());
    picker.close();
}

#[test]
fn picker_open_shows_and_grants_paste_for_a_ready_resumed_citation() {
    use ibis_core::destination::System;

    let home = Home::new();
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("settings.json"), r#"{"paste":true}"#).unwrap();
    let app = match ibis_engine::SYSTEM {
        System::Macos => Some("com.apple.TextEdit"),
        System::Windows => Some("winword.exe"),
        _ => None,
    };
    let mut picker = PrivateEngine::start(&home);
    let mut opening = json!({
        "app": app, "file":home.library(), "language":"en-US",
        "presentation":{"target_name":"Invented Writer","paste_ready":true}
    });
    picker.call("library/open", opening.clone());
    picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    opening["resume"] = json!(true);
    let reopened = picker.call("library/open", opening);
    let state = &reopened["state"];
    assert_eq!(state["screen"]["delivery_plan"]["action"], "paste");
    assert_eq!(state["screen"]["delivery_plan"]["target_label"], "Invented Writer");
    let preview = &state["screen"]["preview"];
    let grant = picker.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"], "content_hash":preview["content_hash"],
            "intent":{"action":"return","shown":"paste"}, "delivery":"0123456789abcdef0123456789abcdef"
        }),
    );
    assert_eq!(grant["plan"]["action"], "paste");
    write_frame(&mut picker.input, &json!("written")).unwrap();
    picker.close();
}

/// Every shell turn a native app sends, and one refusal per method family,
/// captured from a private engine on an invented library, checked against the
/// engine's types and written to `target/shell-replies` for the shells'
/// decoders. Nothing is committed: each run makes its own.
// Capture the final job through home/cancel, which returns a finished job
// unchanged. The native decoders get the same review and save replies.
fn intake_job(engine: &mut PrivateEngine, frames: &mut Vec<Value>, work: Value) -> Value {
    let start = shell_turn(engine, "home/start", json!({"language":"en-US","work":work}));
    let id = start[1]["engine"]["result"]["id"].clone();
    assert!(!id.is_null(), "{start:?}");
    frames.extend(start);
    loop {
        let event = read_response_frame(&mut engine.output).unwrap().unwrap();
        let job = &event["params"]["event"]["job"];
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

/// Save everything the review starts with ticked, as pressing Save at once does.
fn save_ticked(review: &Value) -> Value {
    let rows = review["review"]["rows"].as_array().unwrap().iter().enumerate();
    let picks: Vec<usize> = rows
        .filter(|(_, row)| row["state"] == "selected")
        .map(|(index, _)| index)
        .collect();
    intake_change(json!({"action":"save-intake","revision":review["review"]["revision"],"picks":picks}))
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
    assert_eq!(review["review"]["rows"].as_array().unwrap().len(), 3, "{review}");
    assert_eq!(
        std::fs::read_to_string(&library).unwrap(),
        before,
        "a review writes nothing"
    );
    std::fs::write(&lake, paper("Lake revised")).unwrap();
    let mut refreshed = intake_job(&mut engine, &mut transcript, save_ticked(&review));
    assert!(refreshed["review"]["message"].is_string(), "{refreshed}");
    let rows = refreshed["review"]["rows"].as_array_mut().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .any(|row| row["title"] == "River" && row["state"] == "selected")
    );
    assert!(rows.iter().any(|row| row["state"] == "blocked"));
    let revised = rows.iter_mut().find(|row| row["title"] == "Lake revised").unwrap();
    assert_eq!(revised["state"], "available");
    // Choose the replacement explicitly, as a person reviewing it would.
    revised["state"] = json!("selected");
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
fn intake_ignores_the_doi_of_a_cited_work_and_never_adds_a_paper_twice() {
    let home = Home::new();
    let mut engine = intake_engine(&home, &home.library());
    engine.call(
        "settings/change",
        json!({"operation":"set","key":"online_actions","value":false}),
    );
    let mut frames = shell_turn(&mut engine, "changes/subscribe", json!({}));
    let mut run = |change| intake_job(&mut engine, &mut frames, change);
    let state = |review: &Value, row: usize| review["review"]["rows"][row]["state"].clone();
    let paper = home.0.path().join("harbor.pdf");
    std::fs::write(
        &paper,
        ibis_sources::pdf::invented::invented_pdf_with_details(
            &["Invented harbors", "Compare doi:10.5555/cited.work"],
            &[("Title", "Invented harbors")],
            None,
        ),
    )
    .unwrap();

    let cited = "@book{cited,title={A different invented work},doi={10.5555/cited.work}}";
    let review = run(read_intake(json!([]), cited));
    run(save_ticked(&review));
    let review = run(read_intake(json!([paper]), ""));
    assert_eq!(state(&review, 0), "selected", "{review}");
    run(save_ticked(&review));
    // Here already with this very title: nothing is ticked for the person.
    let review = run(read_intake(json!([paper]), ""));
    assert_ne!(state(&review, 0), "selected", "{review}");

    // The name of a PDF that states no title is shown, but says nothing about
    // which paper it is.
    let unnamed = home.0.path().join("Invented harbors.pdf");
    let pdf = ibis_sources::pdf::invented::invented_pdf_with_details(&["Another text"], &[], None);
    std::fs::write(&unnamed, pdf).unwrap();
    let review = run(read_intake(json!([unnamed]), ""));
    assert_eq!(review["review"]["rows"][0]["title"], "Invented harbors", "{review}");
    assert_eq!(state(&review, 0), "selected", "{review}");

    // Two papers that fit one saved reference: only a person knows which it is.
    let vague = "@article{vague,title={Invented tides},author={Reed, Ana},year={2026}}";
    let review = run(read_intake(json!([]), vague));
    run(save_ticked(&review));
    let two = "@article{a,title={Invented tides},author={Reed, Ana},year={2026},doi={10.5555/tides.one}}\n\
               @article{b,title={Invented tides},author={Reed, Ana},year={2026},doi={10.5555/tides.two}}";
    let review = run(read_intake(json!([]), two));
    assert_eq!(
        [state(&review, 0), state(&review, 1)],
        ["available", "available"],
        "{review}"
    );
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
    let deliver = |preview: &Value| {
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"copy"},
            "delivery":"0123456789abcdef0123456789abcdef"
        })
    };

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
    let detail = shell_turn(
        engine,
        shell_action(ActionId::SettingsDetail),
        json!({"target":{"kind":"pinned-styles"},"query":"apa"}),
    );
    let detail_reply = reply(&detail);
    let rows = detail_reply["result"]["groups"][0]["rows"].as_array().unwrap();
    let apa = rows.iter().find(|row| row["id"] == "apa").unwrap();
    assert_eq!(apa["settings_key"], "pinned_styles");
    assert_eq!(
        apa["controls"][0]["action"]["request"],
        json!({"operation":"set-pinned-style","pinned":true,"style":"apa"})
    );
    transcripts.push(("settings-detail", detail));
    let key_format = shell_turn(
        engine,
        shell_action(ActionId::SettingsDetail),
        json!({"target":{"kind":"default-key-format"},"query":"typst"}),
    );
    assert_eq!(
        reply(&key_format)["result"]["groups"][0]["rows"][0]["controls"][0]["action"]["request"],
        json!({"operation":"set-default-key-format","format":"typst"})
    );
    transcripts.push(("settings-detail.key-format", key_format));
    let licences = shell_turn(
        engine,
        shell_action(ActionId::SettingsLicences),
        json!({"operation":"list"}),
    );
    assert!(
        reply(&licences)["result"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|component| component["name"] == "serde")
    );
    transcripts.push(("settings-licences", licences));
    let backup_file = home.0.path().join("invented-backup.json");
    let export = shell_turn(
        engine,
        shell_action(ActionId::SettingsExport),
        json!({"file":backup_file}),
    );
    assert!(backup_file.is_file());
    transcripts.push(("settings-export", export));
    transcripts.push((
        "settings-import",
        shell_turn(
            engine,
            shell_action(ActionId::SettingsImport),
            json!({"file":backup_file}),
        ),
    ));
    let lookup = shell_turn(
        engine,
        shell_action(ActionId::WelcomeLookup),
        json!({"doi":"10.9999/invented"}),
    );
    assert_eq!(reply(&lookup)["error"]["data"]["reason"], "online-actions-off");
    transcripts.push(("welcome-lookup", lookup));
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
    let open = json!({"app":"com.example.writer","language":"en-US"});
    let opened = shell_turn(engine, "library/open", open);
    transcripts.push(("library-open", opened));
    let suggestions = shell_turn(engine, "picker/act", json!({"intent":"type","query":"a:"}));
    let hint = reply(&suggestions);
    assert!(
        hint["result"]["reads_as"]
            .as_str()
            .is_some_and(|text| text.contains("Vale"))
    );
    transcripts.push(("picker-act.suggestions", suggestions));
    shell_turn(engine, "picker/act", json!({"intent":"open-palette"}));
    let mut palette = shell_turn(engine, "picker/act", json!({"intent":"type","query":"clear search"}));
    assert_eq!(reply(&palette)["result"]["palette"]["action"], "clear-search");
    let run = shell_turn(engine, "picker/act", json!({"intent":"enter","run_action":true}));
    assert_eq!(reply(&run)["result"]["query"], "");
    assert_eq!(reply(&run)["result"]["reads_as"], "Search cleared.");
    palette.extend(run);
    transcripts.push(("picker-act.palette", palette));
    engine.call(
        "picker/change-format",
        json!({"action":"pin","format":"chicago-author-date","pinned":true}),
    );
    let settings = engine.call("settings/read", json!({"operation":"read"}));
    assert_eq!(settings["pinned_styles"][0]["id"], "chicago-author-date");
    let typed = shell_turn(engine, "picker/act", json!({"intent":"type","query":"lantern"}));
    let preview = reply(&typed)["result"]["screen"]["preview"].clone();
    assert!(preview["ticket"].is_string(), "{typed:?}");
    let revision = reply(&typed)["result"]["revision"].clone();
    transcripts.push(("picker-act", typed));
    let menu = shell_turn(
        engine,
        "picker/format-menu",
        json!({"query":"chicago","revision":revision}),
    );
    assert!(
        reply(&menu)["result"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|group| group["formats"].as_array().unwrap())
            .any(|format| format["id"] == "chicago-author-date" && format["pinned"] == true)
    );
    assert_eq!(reply(&menu)["result"]["preferred_selection"], "chicago-author-date");
    transcripts.push(("picker-format-menu", menu));
    for (query, selection, preferred) in [
        (
            "chicago",
            "chicago-notes-bibliography",
            Some("chicago-notes-bibliography"),
        ),
        ("chicago", "ieee", Some("chicago-author-date")),
        ("zzqxvnoformat", "chicago-author-date", None),
    ] {
        let filtered = engine.call(
            "picker/format-menu",
            json!({"query":query,"revision":revision,"selection":selection}),
        );
        assert_eq!(
            filtered["preferred_selection"],
            json!(preferred),
            "{query}: {filtered:?}"
        );
    }
    let alternate = shell_turn(
        engine,
        "picker/format-preview",
        json!({"id":"bibtex","revision":revision}),
    );
    assert!(
        reply(&alternate)["result"]["citation"]["text"]
            .as_str()
            .unwrap()
            .contains("@book{lantern,")
    );
    transcripts.push(("picker-format-preview", alternate));
    let forms = json!({"ticket":preview["ticket"],"content_hash":preview["content_hash"],"item":0});
    transcripts.push(("picker-forms", shell_turn(engine, "picker/forms", forms)));
    let unknown = json!({"ticket":"unknown","content_hash":preview["content_hash"],"item":0});
    transcripts.push(("picker-forms.refused", shell_turn(engine, "picker/forms", unknown)));
    // An app no table lists takes keys; the held format is the other one.
    let (usual, other, usual_text) = ("pandoc", "apa", "[@lantern]");
    for format in [
        "ieee",
        other,
        "chicago-author-date",
        "modern-language-association",
        usual,
    ] {
        let turn = shell_turn(engine, "picker/act", json!({"intent":"use-format","id":format}));
        assert_eq!(reply(&turn)["result"]["format"], format);
    }
    let held = shell_turn(engine, "picker/act", json!({"intent":"use-format","id":other}));
    let state = &reply(&held)["result"];
    let ranked_menu = shell_turn(
        engine,
        "picker/format-menu",
        json!({"query":"","revision":state["revision"]}),
    );
    let menu = reply(&ranked_menu);
    assert_eq!(menu["result"]["preferred_selection"], other);
    let groups = menu["result"]["groups"].as_array().unwrap();
    let ids = |group: usize| {
        groups[group]["formats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option["id"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(0), [other]);
    assert_eq!(ids(1), ["chicago-author-date"]);
    assert_eq!(groups[1]["formats"][0]["pinned"], true);
    assert_eq!(ids(2), ["modern-language-association"]);
    assert_eq!(ids(3), [usual]);
    let why = shell_turn(engine, "picker/why-format", json!({"revision":state["revision"]}));
    let explanation = &reply(&why)["result"];
    let options = explanation["options"].as_array().unwrap();
    assert!(explanation["reason"].as_str().unwrap().contains("for this citation"));
    assert_eq!(options.len(), 2);
    assert_eq!(options[0]["text"], state["screen"]["preview"]["text"]);
    assert_eq!(options[0]["make_default"]["action"], "remember");
    assert_eq!(options[1]["text"], usual_text);
    assert_eq!(options[1]["use_once"], json!({"id":null}));
    transcripts.push(("picker-why-format", why));
    let request = json!({"item":state["highlight"],"revision":state["revision"]});
    let peek = shell_turn(engine, "picker/peek", request);
    assert_eq!(reply(&peek)["result"]["pending"], true);
    transcripts.push(("picker-peek", peek));
    let format = shell_turn(engine, "picker/format", json!({}));
    let expected = reply(&format)["result"]["format_scope"].clone();
    assert!(expected["remembers_for"].is_string(), "{format:?}");
    transcripts.push(("picker-format", format));
    // Remembering the format in use keeps later turns' text as it was.
    let remember = json!({"action":"remember","format":expected["format"],"expected":expected});
    transcripts.push((
        "picker-change-format",
        shell_turn(engine, "picker/change-format", remember),
    ));
    transcripts.push((
        "picker-act.add",
        shell_turn(engine, "picker/act", json!({"intent":"add"})),
    ));
    let typed = shell_turn(engine, "picker/act", json!({"intent":"type","query":"bridge"}));
    let typed_reply = reply(&typed);
    let tokens = typed_reply["result"]["screen"]["tokens"].as_array().unwrap();
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0]["label"], "Vale 2026");
    assert_eq!(tokens[0]["added"], true);
    // Each name keeps its own direction in the label.
    assert_eq!(tokens[1]["label"], "\u{2068}Fen\u{2069} & \u{2068}Oro\u{2069} 2024");
    assert_eq!(tokens[1]["added"], false);
    let preview = typed_reply["result"]["screen"]["preview"].clone();
    let state = &typed_reply["result"];
    let row = shell_turn(
        engine,
        "picker/drag",
        json!({"item":state["highlight"],"revision":state["revision"]}),
    );
    let shelf = shell_turn(engine, "picker/drag", json!({"revision":state["revision"]}));
    assert_eq!(reply(&shelf)["result"]["text"], preview["text"]);
    assert_ne!(reply(&row)["result"]["text"], preview["text"]);
    assert!(reply(&row)["result"]["text"].is_string());
    transcripts.push(("picker-drag.row", row));
    transcripts.push(("picker-drag.shelf", shelf));
    let place = json!({
        "placement":"sentence", "size":"standard",
        "area":{"x":0,"y":0,"width":1440,"height":900},
        "sentence":{"x":300,"y":400,"width":2,"height":18}
    });
    let placed = shell_turn(engine, "picker/place", place);
    assert_eq!(reply(&placed)["result"]["placement"], "sentence");
    transcripts.push(("picker-place", placed));
    transcripts.push(("picker-act.type-more", typed));

    // The held turn: the grant, the shell's acknowledgement once its write is
    // done, and the next turn, which finds the citation delivered.
    let mut held = shell_turn(engine, "picker/deliver", deliver(&preview));
    assert!(reply(&held)["result"]["text"].is_string(), "{held:?}");
    write_frame(&mut engine.input, &json!("written")).unwrap();
    held.push(json!({"shell":"written"}));
    held.extend(shell_turn(
        engine,
        "picker/act",
        json!({"intent":"type","query":"lantern"}),
    ));
    let preview = held[4]["engine"]["result"]["screen"]["preview"].clone();
    let copied = engine.call("settings/read", json!({"operation":"read"}));
    let copies = copied["recent_copies"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0]["action"]["bibliography"], false);
    assert_eq!(copies[1]["action"]["bibliography"], true);
    assert_eq!(copies[0]["action"]["id"], copies[1]["action"]["id"]);
    assert!(copies[0].get("text").is_none());
    assert!(
        copies[1]["label"]
            .as_str()
            .unwrap()
            .contains(copies[0]["label"].as_str().unwrap())
    );
    let recopy = engine.call(
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"recent","copy":copies[0]["action"]})),
    );
    assert_eq!(recopy["citation"]["rtf"], reply(&held)["result"]["rtf"]);
    assert_eq!(recopy["citation"]["text"], reply(&held)["result"]["text"]);
    let bibliography = engine.call(
        shell_action(ActionId::SystemAction),
        system_action(json!({"action":"recent","copy":copies[1]["action"]})),
    );
    let bibliography = bibliography["citation"]["text"].as_str().unwrap();
    assert!(bibliography.contains("Invented Lantern") && bibliography.contains("Invented Bridge"));
    transcripts.push(("picker-deliver", held));
    transcripts.push((
        "picker-delivery-receipt",
        shell_turn(
            engine,
            "picker/delivery-receipt",
            json!({
                "delivery":"0123456789abcdef0123456789abcdef", "effect":{"outcome":"copied","reason":null}
            }),
        ),
    ));

    // Google Docs is off, so its request for the picker is turned away.
    let docs = json!({"ask":"begin","style":"apa"});
    transcripts.push(("picker-pick", shell_turn(engine, "picker/pick", docs)));

    transcripts.push((
        "write-lookup",
        shell_turn(
            engine,
            "write/lookup",
            json!({
                "operation":"0123456789abcdef0123456789abcdef"
            }),
        ),
    ));

    // The library changes on disk after the preview was made.
    std::fs::write(&library, format!("{}{BRIDGE}", LANTERN.replace("2026", "2027"))).unwrap();
    transcripts.push((
        "picker-deliver.refused",
        shell_turn(engine, "picker/deliver", {
            let mut request = deliver(&preview);
            request["delivery"] = json!("b".repeat(32));
            request
        }),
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
    let session = reply(&subscription)["result"]["session"].clone();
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
        let notice = read_response_frame(&mut window_engine.output).unwrap().unwrap();
        assert_eq!(notice["method"], "ibis/changed");
        let change = &notice["params"];
        assert_eq!(change["session"], session);
        assert_eq!(change["revision"], job["id"]);
        assert_eq!(change["event"]["kind"], "job");
        let state = &change["event"]["job"];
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
    assert_eq!(proposal["review"]["rows"][0]["state"], "selected", "{proposal}");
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

    for (name, method) in [("settings-watch", "settings/watch"), ("library-watch", "library/watch")] {
        let frames = shell_turn(engine, method, json!({"after":0}));
        let result = &reply(&frames)["result"];
        assert!(result["generation"].as_u64().is_some_and(|generation| generation > 0));
        assert!(result["snapshot"].is_object());
        transcripts.push((name, frames));
    }

    let mut reader = PrivateEngine::start(&home);
    let subscription = reader.call("changes/subscribe", json!({}));
    let missing = home.0.path().join("invented-missing.pdf");
    let open = shell_turn(
        &mut reader,
        "preview/open",
        json!({"target":{"kind":"file","path":missing}}),
    );
    let job = reply(&open)["result"]["job"].as_u64().unwrap();
    transcripts.push(("preview-open", open));
    let notification = read_response_frame(&mut reader.output).unwrap().unwrap();
    assert_eq!(notification["method"], "ibis/changed");
    assert_eq!(notification["params"]["session"], subscription["session"]);
    let event = &notification["params"]["event"];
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
        ("preview-find", "preview/find", json!({"doc":doc,"query":"herons"})),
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
            json!({"doc":doc,"action":"cite","page":1}),
        ),
        (
            "preview-link",
            "preview/link",
            json!({"doc":doc,"turn":1,"command":{"kind":"confirm"}}),
        ),
        ("preview-place", "preview/place", json!({"doc":doc,"page":1})),
    ] {
        transcripts.push((name, shell_turn(engine, method, params)));
    }

    let complete = json!({"action":"complete"});
    transcripts.push((
        "picker-practice.refused",
        shell_turn(engine, "picker/practice", complete.clone()),
    ));
    let practice = json!({"language":"en-US"});
    transcripts.push((
        "picker-practice-open",
        shell_turn(engine, "picker/practice-open", practice),
    ));
    let dismiss = json!({"intent":"dismiss"});
    transcripts.push((
        "picker-act.refused-in-practice",
        shell_turn(engine, "picker/act", dismiss),
    ));
    let query = json!({"action":"type","query":"shannon"});
    transcripts.push(("picker-practice.type", shell_turn(engine, "picker/practice", query)));
    let landed = shell_turn(engine, "picker/practice", complete);
    let paper = json!({"citations":[reply(&landed)["result"]["cited"]],"output":"ieee"});
    transcripts.push(("picker-practice.complete", landed));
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
            {"app":"com.example.writer","app_version":"14.2","outcome":"pasted"},
            {"app":"com.example.notes","outcome":"secure-input"}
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

    let tips_home = Home::new();
    let mut tips = PrivateEngine::start(&tips_home);
    let open = json!({"file":library,"language":"en-US"});
    // The day's catalogue tip takes the first opening; dismissed, it leaves
    // later openings free to teach a shortcut.
    let daily = tips.call("library/open", open.clone())["state"]["screen"]["notice"].clone();
    assert_eq!(daily["kind"], "tip");
    let dismissed =
        json!({"intent":"notice-feedback","feedback":"dismissed","opening":daily["opening"],"prompt":daily["prompt"]});
    tips.call("picker/act", dismissed);
    for opening in 1..=3 {
        let opened = tips.call("library/open", open.clone());
        assert!(opened["state"]["screen"]["notice"]["prompt"].is_null());
        assert_eq!(
            opened["state"]["screen"]["empty"]["title"],
            "Try an author, title or DOI"
        );
        let mouse = json!({"intent":"input-used","mouse":true,"action":"actions"});
        let turn = shell_turn(&mut tips, "picker/act", mouse);
        let notice = reply(&turn)["result"]["screen"]["notice"].clone();
        assert_eq!(notice["prompt"], "actions-tip");
        let shown = json!({"intent":"notice-feedback","feedback":"shown","opening":notice["opening"],"prompt":notice["prompt"]});
        let feedback = shell_turn(&mut tips, "picker/act", shown);
        if opening == 1 {
            transcripts.push(("picker-act.input-used", turn));
            transcripts.push(("picker-act.notice-shown", feedback));
        } else if opening == 2 {
            transcripts.push(("picker-act.input-used-again", turn));
        }
    }
    let opened = tips.call("library/open", open);
    assert!(opened["state"]["screen"]["notice"]["prompt"].is_null());
    tips.close();

    let mut desktop = PrivateEngine::start(&home);
    let waiting = shell_turn(&mut desktop, "changes/subscribe", json!({"desktop": true}));
    let initial = waiting[1]["engine"]["result"]["changes"].as_array().unwrap();
    assert!(initial.iter().any(|c| c["event"]["kind"] == "ai-additions"));
    desktop.close();
    transcripts.push(("changes-subscribe.desktop", waiting));
    transcripts.push(("picker-act.project-append", project_transcript()));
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

fn picker_references(state: &Value) -> impl Iterator<Item = &Value> {
    state["screen"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|section| section["rows"].as_array().unwrap())
        .filter(|row| row["command"].is_null() && row["citation"].is_null())
}

#[test]
fn picker_announcements_follow_the_visible_reply_and_cancel_stale_results() {
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
    let mut engine = PrivateEngine::start(&home);
    engine.call(
        "library/open",
        json!({"file":library,"language":"en-US","rows_first":true}),
    );
    let mut act = |intent| engine.call("picker/act", intent);
    let found = act(json!({"intent":"type","query":"invented"}));
    let speech = &found["announcement"]["results"];
    assert_eq!(speech["count"], found["count_label"]);
    assert_eq!(speech["delay_ms"], 500);
    assert!(!speech["keep_count"].as_bool().unwrap());
    assert!(speech["selection"].as_str().unwrap().contains("Invented"));
    assert!(act(json!({"intent":"preview"})).get("announcement").is_none());

    let moved = act(json!({"intent":"move","step":1}));
    let selection = &moved["announcement"]["results"];
    assert_ne!(selection["selection"], speech["selection"]);
    assert_eq!(selection["delay_ms"], 120);
    assert_eq!(selection["keep_count"], true);
    assert!(selection["count"].is_null());

    let empty = act(json!({"intent":"type","query":"xyzzy-unmatched"}));
    let replacement = &empty["announcement"]["results"];
    assert_eq!(replacement["keep_count"], false);
    assert!(replacement["selection"].is_null());
    assert_eq!(replacement["count"], "0 results");
    let disclosure = empty["screen"]["lookup_line"].as_str().unwrap();
    assert!(empty["announcement"]["hint"].as_str().unwrap().contains(disclosure));
    // Return starts the offered lookup, and the question it asks first is said.
    let asked = act(json!({"intent":"enter","shown":empty["revision"],"run_action":true}));
    assert!(asked["announcement"]["notice"].is_string(), "{asked}");
    assert_eq!(asked["announcement"]["notice"], asked["screen"]["notice"]["text"]);

    act(json!({"intent":"open-palette"}));
    act(json!({"intent":"type","query":"clear search"}));
    let command = act(json!({"intent":"enter","run_action":true}));
    assert_eq!(command["announcement"]["hint"], "Search cleared.");
    assert!(act(json!({"intent":"preview"})).get("announcement").is_none());
    engine.close();
}

/// The next citation pushed to a subscribed shell.
fn pushed_picker(engine: &mut PrivateEngine) -> Value {
    loop {
        let frame = read_response_frame(&mut engine.output).unwrap().unwrap();
        assert_eq!(frame["method"], "ibis/changed", "{frame}");
        let change = &frame["params"];
        if change["event"]["kind"] == "picker" {
            let state = &change["event"]["state"];
            assert_eq!(change["revision"], state["revision"]);
            return state.clone();
        }
    }
}

#[test]
fn a_pending_citation_follows_the_rows_and_never_an_older_search() {
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
    let mut engine = PrivateEngine::start(&home);
    let open = json!({"file":library,"language":"en-US","rows_first":true,"app":"com.apple.TextEdit"});
    engine.call("library/open", open);
    engine.call("changes/subscribe", json!({}));
    let rows = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
    assert_eq!(rows["screen"]["preview_pending"], true);
    assert!(rows["screen"]["preview"].is_null());
    let first = pushed_picker(&mut engine);
    assert_eq!(first["screen"]["preview_pending"], false);
    assert_eq!(first["query"], "lantern");
    assert!(first["revision"].as_u64() > rows["revision"].as_u64());
    let stale = first["screen"]["preview"].clone();
    assert!(!stale["text"].as_str().unwrap().is_empty());

    // Input already waiting comes first: one citation, for the newest search.
    for query in ["bridg", "bridge"] {
        write_frame(
            &mut engine.input,
            &json!({"jsonrpc":"2.0","id":engine.next,"method":"picker/act","params":{"intent":"type","query":query}}),
        )
        .unwrap();
        engine.next += 1;
    }
    let mut replies = 0;
    while replies < 2 {
        let frame = read_response_frame(&mut engine.output).unwrap().unwrap();
        assert_ne!(frame["params"]["event"]["kind"], "picker", "{frame}");
        replies += usize::from(frame.get("id").is_some());
    }
    assert_eq!(pushed_picker(&mut engine)["query"], "bridge");

    // Return on fresh rows formats its own citation, so nothing is left to send.
    let rows = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let entered = engine.call(
        "picker/act",
        json!({"intent":"enter","seen":rows["highlight"],"run_action":false}),
    );
    assert!(entered["deliver"].is_object());
    assert_eq!(entered["screen"]["preview"]["text"], stale["text"]);
    assert_ne!(entered["screen"]["preview"]["ticket"], stale["ticket"]);
    std::thread::sleep(Duration::from_millis(100));
    write_frame(
        &mut engine.input,
        &json!({"jsonrpc":"2.0","id":engine.next,"method":"picker/act","params":{"intent":"preview"}}),
    )
    .unwrap();
    loop {
        let frame = read_response_frame(&mut engine.output).unwrap().unwrap();
        assert_ne!(frame["params"]["event"]["kind"], "picker", "{frame}");
        if frame["id"] == engine.next {
            break;
        }
    }
    engine.close();
}

#[test]
fn a_return_typed_ahead_of_a_refused_search_delivers_nothing() {
    let home = Home::new();
    let mut picker = PrivateEngine::start(&home);
    picker.call("library/open", json!({"file":home.library(),"language":"en-US"}));
    let shown = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let enter = |revision: &Value| json!({"intent":"enter","press":1,"shown":revision,"run_action":true});
    let too_long = json!({"intent":"type","query":"lantern ".repeat(8193)});
    assert!(picker.reply("picker/act", too_long)["error"].is_object());
    assert!(
        picker.reply("picker/act", enter(&shown["revision"]))["error"].is_object(),
        "typed ahead of the refusal"
    );
    let kept = picker.call("picker/format", json!({}));
    assert_eq!(kept["query"], "lantern");
    assert!(
        picker.call("picker/act", enter(&shown["revision"]))["deliver"].is_null(),
        "pressed before the kept search was on screen"
    );
    assert!(picker.call("picker/act", enter(&kept["revision"]))["deliver"].is_object());
    picker.close();
}

#[test]
fn picker_announcements_name_citation_edits_once_per_occurrence() {
    let home = Home::new();
    let mut engine = PrivateEngine::start(&home);
    let open = json!({"file":home.library(),"language":"en-US","resume":true});
    engine.call("library/open", open.clone());
    let mut act = |intent| engine.call("picker/act", intent);
    let found = act(json!({"intent":"type","query":"lantern"}));
    let item = &found["highlight"];
    assert_eq!(
        found["announcement"]["results"]["selection"],
        "Invented Lantern, Ada Vale, 2026"
    );
    let added = act(json!({"intent":"add"}));
    let cited = json!(["Invented Lantern, In citation"]);
    assert_eq!(added["announcement"]["citation"], cited);
    let reset = &added["announcement"]["results"];
    assert_eq!(reset["keep_count"], false);
    assert!(reset["count"].is_null() && reset["selection"].is_null());

    let repeated = act(json!({"intent":"repeat","occurrence":added["citation"][0]["edit_target"]["occurrence"]}));
    assert_eq!(repeated["announcement"]["citation"], cited);
    let remove =
        json!({"intent":"remove","item":item,"occurrence":repeated["citation"][1]["edit_target"]["occurrence"]});
    let removed = act(remove);
    let notice = &removed["screen"]["notice"];
    assert_eq!(notice["kind"], "undo");
    assert_eq!(removed["announcement"]["notice"], notice["text"]);
    assert_eq!(removed["announcement"]["citation"], json!([]));
    assert!(act(json!({"intent":"refresh-notice"})).get("announcement").is_none());
    assert_eq!(act(json!({"intent":"undo"}))["announcement"]["citation"], cited);
    let redo = act(json!({"intent":"redo"}));
    assert_eq!(redo["announcement"]["notice"], notice["text"]);
    assert_eq!(redo["announcement"]["citation"], json!([]));

    act(json!({"intent":"dismiss"}));
    let resumed = engine.call("library/open", open);
    assert_eq!(resumed["state"]["citation"].as_array().unwrap().len(), 1);
    assert!(
        resumed["state"]["announcement"]["citation"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    let cleared = engine.call("picker/act", json!({"intent":"start-over"}));
    assert_eq!(cleared["announcement"]["notice"], "Citation cleared.");
    engine.close();
}

#[test]
fn picker_announcements_restore_a_group_edit_and_read_order_changes() {
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
    let mut engine = PrivateEngine::start(&home);
    engine.call("library/open", json!({"file":library,"language":"en-US"}));
    let mut act = |intent| engine.call("picker/act", intent);
    act(json!({"intent":"use-format","id":"keys"}));
    let query = "lantern; bridge";
    act(json!({"intent":"type","query":query}));
    let added = act(json!({"intent":"add"}));
    assert_eq!(added["query"], "");
    assert_eq!(
        added["announcement"]["citation"],
        json!(["Invented Lantern, In citation", "Invented Bridge, In citation"])
    );
    assert_eq!(
        act(json!({"intent":"undo"}))["announcement"]["citation"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        act(json!({"intent":"redo"}))["announcement"]["citation"],
        added["announcement"]["citation"]
    );

    act(json!({"intent":"clear-search"}));
    let first = &added["citation"][0]["row"]["id"];
    act(json!({"intent":"reorder","item":first,"step":1}));
    for (intent, text) in [("undo", "lantern, bridge"), ("redo", "bridge, lantern")] {
        let state = act(json!({"intent":intent}));
        assert_eq!(state["screen"]["preview"]["text"], text);
        assert_eq!(state["announcement"]["citation"], json!([text]));
    }
    engine.close();
}

#[test]
fn selection_template_copies_only_the_highlight_and_leaves_the_draft_alone() {
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, format!("{LANTERN_WITH_DOI}{BRIDGE}")).unwrap();
    let templates = home.config().join("com.ibiscite.ibis/templates");
    std::fs::create_dir_all(&templates).unwrap();
    std::fs::write(
        templates.join("selection.txt"),
        "name: Reading note\nescape: plain\nrequire: link\n\n${title} (${year})${?locator-p} p. ${locator-p}${/}",
    )
    .unwrap();
    let mut engine = PrivateEngine::start(&home);
    engine.call("library/open", json!({"file":library,"language":"en-US"}));
    let copy = |state: &Value| json!({"intent":"row-action","item":state["highlight"],"action":"copy-selection"});
    let found = engine.call("picker/act", json!({"intent":"type","query":"invented"}));
    let menus = found["screen"]["row_menus"].as_array().unwrap();
    let mut offered = 0;
    for menu in menus {
        for group in menu["groups"].as_array().unwrap() {
            for command in group["commands"].as_array().unwrap() {
                if command["id"] == "copy-selection" {
                    offered += 1;
                    assert_eq!(menu["items"], json!([found["highlight"]]));
                    assert_eq!(group["label"], "Copy");
                    let label = ibis_engine::catalogue::unmarked(command["label"].as_str().unwrap());
                    assert_eq!(label, "Copy as Reading note");
                }
            }
        }
    }
    assert_eq!(offered, 1);
    let moved = engine.call("picker/act", json!({"intent":"move","step":1}));
    assert_ne!(found["highlight"], moved["highlight"]);
    assert!(engine.reply("picker/act", copy(&found))["error"].is_object());

    let bridge = engine.call("picker/act", json!({"intent":"type","query":"bridge"}));
    let refused = engine.call("picker/act", copy(&bridge));
    assert!(refused["effect"].is_null() && refused["deliver"].is_null());
    assert!(
        refused["screen"]["notice"]["text"]
            .as_str()
            .unwrap()
            .contains("template")
    );
    engine.call("picker/act", json!({"intent":"add"}));
    let draft = engine.call("picker/act", json!({"intent":"type","query":"lantern, 12"}));
    assert_eq!(draft["citation"].as_array().unwrap().len(), 2);
    let copied = engine.call("picker/act", copy(&draft));
    let expected = "Invented Lantern (2026)";
    assert_eq!(copied["effect"], json!({"effect":"copy","text":expected}));
    assert!(copied["deliver"].is_null());
    for key in [
        "query",
        "highlight",
        "format",
        "format_scope",
        "format_held",
        "keep_order",
    ] {
        assert_eq!(copied[key], draft[key], "{key}");
    }
    for index in 0..2 {
        for key in ["row", "details", "added"] {
            assert_eq!(copied["citation"][index][key], draft["citation"][index][key]);
        }
    }
    assert_eq!(copied["screen"]["preview"]["text"], draft["screen"]["preview"]["text"]);
    engine.close();

    let result = home
        .command()
        .args(["cite", "lantern", "--format", "selection", "--file"])
        .arg(library)
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), expected);
}

#[test]
fn selection_template_requires_a_valid_opt_in() {
    let home = Home::new();
    let templates = home.config().join("com.ibiscite.ibis/templates");
    std::fs::create_dir_all(&templates).unwrap();
    std::fs::write(templates.join("other.txt"), "name: Other\nescape: plain\n\n${title}").unwrap();
    for source in [
        None,
        Some("name: Broken\nescape: plain\n\n${?title}"),
        Some("name: Hidden\u{202e}name\nescape: plain\n\n${title}"),
    ] {
        if let Some(source) = source {
            std::fs::write(templates.join("selection.txt"), source).unwrap();
        }
        let mut engine = PrivateEngine::start(&home);
        engine.call("library/open", json!({"file":home.library(),"language":"en-US"}));
        let state = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
        assert!(!state["screen"]["row_menus"].to_string().contains("copy-selection"));
        let intent = json!({"intent":"row-action","item":state["highlight"],"action":"copy-selection"});
        assert!(engine.reply("picker/act", intent)["error"].is_object());
        engine.close();
    }
}

#[test]
fn picker_reopens_a_confirmed_citation_and_names_reference_actions() {
    let home = Home::new();
    let library = home.library();
    let mut engine = PrivateEngine::start(&home);
    engine.call("library/open", json!({"file":library,"language":"en-US"}));
    let typed = engine.call("picker/act", json!({"intent":"type","query":"lantern, 12"}));
    let item = &typed["highlight"];
    let copied = engine.call(
        "picker/act",
        json!({"intent":"row-action","item":item,"action":"copy-key"}),
    );
    assert_eq!(copied["effect"], json!({"effect":"copy","text":"lantern"}));
    let preview = &copied["screen"]["preview"];
    let grant = engine.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],
            "intent":{"action":"copy"},"delivery":"0123456789abcdef0123456789abcdef"
        }),
    );
    write_frame(&mut engine.input, &json!("written")).unwrap();
    let reopened = engine.call("picker/act", json!({"intent":"reopen-last"}));
    assert_eq!(reopened["query"], "");
    assert_eq!(reopened["screen"]["tokens"][0]["locator"], "p. 12");
    assert_eq!(reopened["screen"]["preview"]["text"], grant["text"]);
    let missing = engine.call("picker/act", json!({"intent":"type","query":"10.12345/invented"}));
    assert_eq!(missing["screen"]["empty"]["primary"]["id"], "lookup-online");
    let cleared = engine.call("settings/change", json!({"operation":"clear-history"}));
    assert!(cleared["recent_copies"].is_null());
    let refused = shell_turn(&mut engine, "picker/act", json!({"intent":"reopen-last"}));
    assert!(refused[1]["engine"]["error"].is_object());
    engine.close();
}

#[test]
fn tray_copies_follow_the_delivered_citation_across_reordering_and_expire_on_clear() {
    let home = Home::new();
    let library = home.library();
    std::fs::write(&library, format!("{LANTERN}{BRIDGE}")).unwrap();
    let mut engine = PrivateEngine::start(&home);
    let deliver = |engine: &mut PrivateEngine, query: &str, delivery: &str| {
        engine.call("library/open", json!({"file":library,"language":"en-US"}));
        engine.call("picker/act", json!({"intent":"use-format","id":"pandoc"}));
        let typed = engine.call("picker/act", json!({"intent":"type","query":query}));
        let preview = &typed["screen"]["preview"];
        let grant = engine.call(
            "picker/deliver",
            json!({
                "ticket":preview["ticket"],"content_hash":preview["content_hash"],
                "intent":{"action":"copy"},"delivery":delivery
            }),
        );
        write_frame(&mut engine.input, &json!("written")).unwrap();
        grant
    };
    let lantern = deliver(&mut engine, "lantern", &"a".repeat(32));
    let settings = engine.call(shell_action(ActionId::SettingsRead), json!({"operation":"read"}));
    let copies = settings["recent_copies"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    deliver(&mut engine, "bridge", &"b".repeat(32));
    let newer = engine.call(shell_action(ActionId::SettingsRead), json!({"operation":"read"}));
    assert_eq!(&newer["recent_copies"].as_array().unwrap()[2..], copies);
    let request = |copy: &Value| {
        json!({"file":library,"language":"en-US",
        "action":{"action":"recent", "copy":copy["action"]}})
    };
    let citation = engine.call(shell_action(ActionId::SystemAction), request(&copies[0]));
    assert_eq!(citation["citation"]["text"], lantern["text"]);
    let entry = engine.call(shell_action(ActionId::SystemAction), request(&copies[1]));
    assert!(entry["citation"]["text"].as_str().unwrap().contains("Invented Lantern"));
    engine.call(
        shell_action(ActionId::SettingsChange),
        json!({"operation":"clear-history"}),
    );
    for copy in copies {
        let reply = engine.reply(shell_action(ActionId::SystemAction), request(copy));
        assert!(reply["error"].is_object(), "{reply}");
    }
    engine.close();
}

/// A library chosen in a native picker is the one the command line and MCP
/// read with `--app-libraries`: both name the same settings file.
#[test]
fn a_library_chosen_in_the_picker_is_the_apps_library() {
    let home = Home::new();
    let library = home.0.path().join("invented.bib");
    std::fs::write(&library, "@book{lantern,title={Invented Lantern},year={2026}}\n").unwrap();
    let mut engine = PrivateEngine::start(&home);
    let chosen = engine.reply("settings/change", json!({"operation":"choose-file","file":library}));
    assert!(chosen.get("result").is_some(), "{chosen}");
    engine.close();
    assert!(home.config().join(PICKER_PROFILE).join("settings.json").is_file());

    let output = home
        .command()
        .args(["search", "lantern", "--app-libraries", "--keys"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "lantern");
}

/// A refusal reaches the diagnostics report as its method and `Problem` code,
/// before the turn flattens it, and the open library only by kind and counts.
#[test]
fn the_diagnostics_report_keeps_refusals_and_never_library_text() {
    let home = Home::new();
    let library = home.0.path().join("Wombat Secret.bib");
    let entry = "@book{zzqLantern,title={Zephyrine Lantern},author={Quokka, Ada},year={2026}}\n";
    std::fs::write(&library, entry).unwrap();
    let mut engine = PrivateEngine::start(&home);
    let chosen = engine.reply("settings/change", json!({"operation":"choose-file","file":library}));
    assert!(chosen.get("result").is_some(), "{chosen}");
    engine.reply("library/open", json!({"app":"com.example.writer","language":"en-US"}));
    let typed = engine.reply("picker/act", json!({"intent":"type","query":"lantern"}));
    let hash = typed["result"]["screen"]["preview"]["content_hash"].clone();
    assert!(hash.is_string(), "{typed}");
    let unknown = json!({"ticket":"unknown","content_hash":hash,"item":0});
    let refused = engine.reply("picker/forms", unknown);
    assert_eq!(refused["error"]["data"]["code"], "cancelled", "{refused}");
    let report = engine.reply("diagnostics/report", json!({}));
    engine.close();

    let result = &report["result"];
    assert_eq!(result["engine"], "private", "{report}");
    // The chosen file, and nothing of Ibis's own.
    let kinds = result["sources"].as_array().unwrap().iter().map(|source| {
        assert_eq!(source["references"], 1, "{report}");
        source["kind"].as_str().unwrap()
    });
    assert_eq!(kinds.collect::<Vec<_>>(), ["file"], "{report}");
    assert_eq!(result["problems"][0]["method"], "picker/forms", "{report}");
    assert_ne!(result["problems"][0]["code"], "cancelled", "{report}");
    let raw = report.to_string();
    let folder = serde_json::to_string(&home.0.path()).unwrap();
    for secret in ["zzq", "Zephyrine", "Quokka", "Wombat", folder.trim_matches('"')] {
        assert!(!raw.contains(secret), "{secret:?} reached the report: {raw}");
    }
}

/// The same picker turns, from search through Copy, on an engine of the
/// shell's own and through the relay: the same citation, refusals and
/// outcomes. Outside Windows the relay copies only, even when it falls back to
/// a private engine; on Windows it pastes, holding the delivery fence.
#[test]
fn a_warm_picker_copies_as_the_private_engine_does() {
    use ibis_core::destination::{AppId, AppPaste, System};
    use ibis_engine::grants::Grants;

    let system = ibis_engine::SYSTEM;
    let id = match system {
        System::Macos => "com.apple.TextEdit",
        System::Windows => "winword.exe",
        _ => "org.example.InventedEditor",
    };
    let identity = "1".repeat(64);
    let deliver = |preview: &Value, delivery: char| {
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"return","shown":"paste"},
            "delivery":delivery.to_string().repeat(32)
        })
    };
    let refusal = |reply: &Value| reply["error"]["data"]["code"].clone();
    let mut outcomes = Vec::new();
    for (mode, warm) in [
        ("__picker_stdio", false),
        ("__picker_daemon", true),
        ("__picker_daemon", false),
    ] {
        let relay = mode == "__picker_daemon";
        let home = Home::new();
        let library = home.0.path().join("invented.bib");
        std::fs::write(
            &library,
            concat!(
                "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n",
                "@book{bridge,title={Invented Bridge},author={Fen, Mira},year={2024}}\n",
                "@book{harbor,title={Invented Harbor},author={Oro, Teo},year={2025}}\n",
            ),
        )
        .unwrap();
        let profile = home.config().join(PICKER_PROFILE);
        std::fs::create_dir_all(&profile).unwrap();
        let settings = profile.join("settings.json");
        std::fs::write(
            &settings,
            json!({"schema_version":2,"paste":true,"recent_citations":true}).to_string(),
        )
        .unwrap();
        let app = AppId { system, id: id.into() };
        choose_delivery(
            &Grants::beside(&settings),
            &app,
            if system == System::Linux {
                AppPaste::CopyOnly
            } else {
                AppPaste::Paste
            },
            Some(&identity),
        )
        .unwrap();
        let paste_lock = profile.join("apps.json.delivery.lock");
        std::fs::remove_file(&paste_lock).unwrap();
        let _daemon = relay.then(|| Process(home.command().arg("daemon").spawn().unwrap()));
        let _held = if relay && !warm {
            (0..32).map(|_| home.connect(Path::new(IBIS))).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let pid = warm.then(|| home.connect(Path::new(IBIS)).status().pid);
        let open = json!({"app":id,"identity":identity,"file":library,"language":"en-US"});
        let search = |query: &str| json!({"intent":"type","query":query});

        let mut engine = PrivateEngine::start_with_mode(&home, mode);
        let report = engine.call("diagnostics/report", json!({}));
        assert_eq!(report["engine"], if warm { "daemon" } else { "private" });
        engine.call("library/open", open.clone());
        report_paste_ready(&mut engine);
        let lantern = engine.call("picker/act", search("lantern"))["screen"]["preview"].clone();
        let bridge = engine.call("picker/act", search("bridge"))["screen"]["preview"].clone();
        // A preview the search has moved past is refused before any grant.
        let stale = refusal(&engine.reply("picker/deliver", deliver(&lantern, '1')));
        // The shell's write fails: nothing is recorded and the ticket is spent.
        let refused = engine.call("picker/deliver", deliver(&bridge, '2'));
        assert_eq!(refused["text"], bridge["text"]);
        write_frame(&mut engine.input, &json!("declined")).unwrap();
        let spent = refusal(&engine.reply("picker/deliver", deliver(&bridge, '3')));
        let after_refusal = recorded(&profile);
        let renewed = engine.call("picker/act", search("bridge"))["screen"]["preview"].clone();
        assert_ne!(renewed["ticket"], bridge["ticket"]);
        let copied = engine.call("picker/deliver", deliver(&renewed, '4'));
        assert_eq!(copied["text"], renewed["text"]);
        write_frame(&mut engine.input, &json!("written")).unwrap();
        let after_copy = engine.call("picker/act", search("lantern"));
        assert!(after_copy["screen"]["preview"]["ticket"].is_string(), "{after_copy}");
        let after_copy = recorded(&profile);
        engine.close();

        // The shell goes away between the grant and its word on the write.
        let mut engine = PrivateEngine::start_with_mode(&home, mode);
        engine.call("library/open", open.clone());
        report_paste_ready(&mut engine);
        let preview = engine.call("picker/act", search("lantern"))["screen"]["preview"].clone();
        let unanswered = engine.call("picker/deliver", deliver(&preview, '5'));
        assert_eq!(unanswered["text"], preview["text"]);
        let PrivateEngine { mut child, .. } = engine;
        child.kill().unwrap();
        child.wait().unwrap();
        let after_disconnect = recorded(&profile);

        // The next connection finds the same engine and copies afresh. The
        // reference left unanswered above must still be missing at the end.
        let mut engine = PrivateEngine::start_with_mode(&home, mode);
        engine.call("library/open", open);
        report_paste_ready(&mut engine);
        let preview = engine.call("picker/act", search("harbor"))["screen"]["preview"].clone();
        if warm && system == System::Windows {
            // Someone else holds the delivery fence: the relay refuses the turn
            // itself rather than lend the engine their fence for it.
            let fence = std::fs::read_dir(home.0.path().join("cache").join("ibis"))
                .unwrap()
                .map(|entry| entry.unwrap().path().join("delivery"))
                .find(|path| path.exists())
                .expect("the relay's delivery fence");
            let holder = std::fs::OpenOptions::new().read(true).write(true).open(&fence).unwrap();
            holder.try_lock().unwrap();
            let busy = engine.reply("picker/deliver", deliver(&preview, '7'));
            assert_eq!(refusal(&busy), "cancelled", "{busy}");
            drop(holder);
        }
        let fresh = engine.call("picker/deliver", deliver(&preview, '6'));
        write_frame(&mut engine.input, &json!("written")).unwrap();
        engine.call("picker/act", search("bridge"));
        engine.close();
        if let Some(pid) = pid {
            assert_eq!(home.connect(Path::new(IBIS)).status().pid, pid);
        }

        let pasted = [&refused, &copied, &unanswered, &fresh].map(|grant| grant["plan"]["action"] == "paste");
        // The same requests paste on the private engine wherever the
        // system can, so the warm refusal above is not vacuous.
        // Linux pastes desktop-wide, whatever app the opening names.
        assert!(pasted.contains(&true), "{pasted:?}");
        outcomes.push(json!({
            "lantern":lantern["text"],"bridge":bridge["text"],"harbor":fresh["text"],
            "stale":stale,"spent":spent,
            "recorded":[after_refusal, after_copy, after_disconnect, recorded(&profile)],
        }));
    }
    assert_eq!(outcomes[0], outcomes[1]);
    assert_eq!(outcomes[0], outcomes[2]);
    assert_eq!(outcomes[0]["recorded"], json!([0, 1, 1, 2]), "{}", outcomes[0]);
    assert!(outcomes[0]["stale"].is_string(), "{}", outcomes[0]);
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
    let command = {
        let home = home.clone();
        move || {
            let mut command = home.command();
            command.env("IBIS_CONFIG_DIR", &config);
            command
        }
    };
    let _daemon = Process(command().arg("daemon").spawn().unwrap());
    // Wait for the daemon handshake before starting the pane's first turn.
    drop(home.connect(Path::new(IBIS)));
    let shells = ibis::PaneShells::with_command(command);
    let session = "invented-pane-0001";
    let call = |id: u64, method: &str, params: Value| {
        shells
            .call(&json!({"session":session,"frame":{"jsonrpc":"2.0","id":id,"method":method,"params":params}}))
            .unwrap_or_else(|| panic!("pane disconnected during {method}"))
    };
    let presentation = json!({"word_pane":true});
    let opened = call(
        1,
        "library/open",
        json!({"language":"en-US","rows_first":true,"presentation":presentation}),
    );
    assert!(opened["result"]["state"].is_object(), "{opened}");
    let changes = shells.follow(&json!({"session":session})).ok().unwrap();
    assert!(shells.follow(&json!({"session":session})).is_err());
    assert!(shells.follow(&json!({"session":"invented-pane-0002"})).is_err());
    if opened["result"]["libraries"][0]["condition"] == "loading" {
        let changed = changes.recv().expect("pane disconnected before the library opened");
        assert_eq!(changed["event"]["kind"], "opened", "{changed}");
        assert_eq!(changed["event"]["opening"]["revision"], opened["result"]["revision"]);
        assert!(changed.get("session").is_none());
        let library = &changed["event"]["opening"]["libraries"][0];
        assert_eq!(library["condition"], "ready", "{library}");
    }
    // However long the person writes, the open pane keeps its citation.
    shells.release_idle(std::time::Duration::ZERO);
    let typed = call(2, "picker/act", json!({"intent":"type","query":"lantern"}));
    assert_eq!(typed["result"]["screen"]["preview_pending"], true, "{typed}");
    let cited = changes.recv().expect("pane disconnected before its citation");
    let preview = &cited["event"]["state"]["screen"]["preview"];
    assert!(preview["ticket"].is_string(), "missing preview ticket in {cited}");
    assert!(shells.call(&json!({"session":"short","frame":{}})).is_none());
    // A turn for a session with no engine asks the pane to open again.
    assert!(
        shells
            .call(&json!({"session":"invented-pane-0002","frame":{"jsonrpc":"2.0","id":1,"method":"picker/act","params":{"intent":"type","query":"x"}}}))
            .is_none()
    );
    assert!(shells.call(&json!({"session":session,"acknowledge":"yes"})).is_none());
    for frame in [
        json!({"method":"library/open","params":{"file":library,"language":"en-US","presentation":presentation}}),
        json!({"method":"changes/subscribe","params":{}}),
        json!({"method":"write/lookup","params":{}}),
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
            "method":"library/open","params":{"language":"en-US","resume":true,"presentation":presentation}}}))
        .unwrap();
    let other_changes = shells.follow(&json!({"session":other})).ok().unwrap();
    let state = if opened["result"]["libraries"][0]["condition"] == "loading" {
        other_changes
            .recv()
            .expect("second pane disconnected before the library opened")["event"]["opening"]["state"]
            .clone()
    } else {
        opened["result"]["state"].clone()
    };
    assert_eq!(state["citation"], json!([]));
    assert_eq!(
        call(5, "picker/act", json!({"intent":"clear-search"}))["result"]["citation"][0]["added"],
        true
    );
    assert!(!profile.join("picker-draft.json").exists());
    // A pane that closed lets its session go, and only its own.
    drop(other_changes);
    shells.release_idle(std::time::Duration::ZERO);
    assert!(shells.follow(&json!({"session":other})).is_err());
    call(6, "picker/act", json!({"intent":"clear-search"}));
    assert!(
        shells
            .call(&json!({"session":other,"frame":{"jsonrpc":"2.0","id":7,"method":"picker/act","params":{"intent":"clear-search"}}}))
            .is_none()
    );
    shells.revoke();
    assert!(changes.recv().is_err(), "unexpected additional pane change");
    assert!(shells.follow(&json!({"session":session,"sequence":1})).is_err());
}

#[test]
fn app_channels_isolate_equal_request_ids_changes_and_cancellation() {
    let home = Home::new();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let mut app = PrivateEngine::spawn(home.command().args(["__picker_daemon", "--app"]));
    let request = |channel, id| {
        json!({"channel":channel,"frame":{
            "jsonrpc":"2.0","id":id,"method":"changes/subscribe","params":{}
        }})
    };
    for channel in [1, 2] {
        write_frame(&mut app.input, &request(channel, 1)).unwrap();
    }
    let read = |app: &mut PrivateEngine| read_response_frame(&mut app.output).unwrap().unwrap();
    let mut replies = [read(&mut app), read(&mut app)];
    replies.sort_by_key(|reply| reply["channel"].as_u64());
    for (index, reply) in replies.iter().enumerate() {
        assert_eq!(reply["channel"], index + 1);
        assert_eq!(reply["frame"]["id"], 1);
        assert!(reply["frame"]["result"]["session"].is_string());
    }
    let snapshot = &replies[0]["frame"]["result"];
    assert_ne!(snapshot["session"], replies[1]["frame"]["result"]["session"]);
    // Cancel a live long read, not just an idle connection.
    let wait = |after: Value| {
        json!({"channel":2,"frame":{
            "jsonrpc":"2.0","id":3,"method":"library/watch","params":{"after":after}
        }})
    };
    write_frame(&mut app.input, &wait(json!(0))).unwrap();
    let libraries = read(&mut app);
    assert_eq!(libraries["channel"], 2, "{libraries}");
    let generation = libraries["frame"]["result"]["generation"].clone();
    assert!(
        generation.as_u64().is_some_and(|generation| generation > 0),
        "{libraries}"
    );
    assert!(libraries["frame"]["result"]["snapshot"].is_object(), "{libraries}");
    write_frame(&mut app.input, &wait(generation)).unwrap();
    write_frame(&mut app.input, &json!({"channel":2})).unwrap();
    assert_eq!(read(&mut app), json!({"channel":2}));
    let paste = snapshot["changes"][0]["event"]["preferences"]["paste"]
        .as_bool()
        .unwrap();
    let edit = home
        .command()
        .args(["settings", "set", "paste", &(!paste).to_string()])
        .output()
        .unwrap();
    assert!(edit.status.success(), "{edit:?}");
    let change = read(&mut app);
    assert_eq!(change["channel"], 1);
    assert_eq!(change["frame"]["method"], "ibis/changed");
    assert_eq!(change["frame"]["params"]["event"]["preferences"]["paste"], !paste);
    write_frame(&mut app.input, &request(1, 2)).unwrap();
    let reply = read(&mut app);
    assert_eq!(reply["frame"]["id"], 2);
    assert_eq!(reply["frame"]["result"]["session"], snapshot["session"]);
    app.close();
}

#[test]
fn changes_follow_the_snapshot_on_private_and_relayed_pickers() {
    for mode in ["__picker_stdio", "__picker_daemon"] {
        let home = Home::new();
        let _daemon = (mode == "__picker_daemon").then(|| Process(home.command().arg("daemon").spawn().unwrap()));
        let mut engine = PrivateEngine::start_with_mode(&home, mode);
        let snapshot = engine.call("changes/subscribe", json!({}));
        let paste = snapshot["changes"][0]["event"]["preferences"]["paste"]
            .as_bool()
            .unwrap();
        let edit = home
            .command()
            .args(["settings", "set", "paste", &(!paste).to_string()])
            .output()
            .unwrap();
        assert!(edit.status.success(), "{edit:?}");
        let notice = read_response_frame(&mut engine.output).unwrap().unwrap();
        assert_eq!(notice["method"], "ibis/changed");
        assert!(notice.get("id").is_none());
        let change = &notice["params"];
        assert_eq!(change["epoch"], snapshot["epoch"]);
        assert!(change["sequence"].as_u64() > snapshot["sequence"].as_u64());
        assert_eq!(change["event"]["preferences"]["paste"], !paste);
        engine.close();
    }
}

/// Which methods a picker connection answers: every shell method and nothing
/// else, on its own engine and on the warm one; while practising, only an
/// opening or the practice.
#[test]
fn picker_connections_answer_the_shell_methods_and_refuse_the_rest() {
    use ibis_engine::ShellMethod;
    const UNKNOWN: i64 = -32601;
    for mode in ["__picker_stdio", "__picker_daemon"] {
        let home = Home::new();
        let _daemon = (mode == "__picker_daemon").then(|| Process(home.command().arg("daemon").spawn().unwrap()));
        let mut engine = PrivateEngine::start_with_mode(&home, mode);
        let code = |engine: &mut PrivateEngine, method: &str| {
            engine.reply(method, json!({"invented":true}))["error"]["code"].clone()
        };
        for method in ShellMethod::ALL {
            assert_ne!(
                code(&mut engine, method.as_str()),
                UNKNOWN,
                "{mode} {}",
                method.as_str()
            );
        }
        for method in ["search", "cite", "schema", "picker/unknown"] {
            assert_eq!(code(&mut engine, method), UNKNOWN, "{mode} {method}");
        }
        engine.call("picker/practice-open", json!({"language":"en-US"}));
        for method in ShellMethod::ALL {
            let answered = matches!(
                method,
                ShellMethod::Hello
                    | ShellMethod::Open
                    | ShellMethod::PracticeOpen
                    | ShellMethod::Practice
                    | ShellMethod::PracticePaper
                    | ShellMethod::WelcomeStep
            );
            assert_eq!(
                code(&mut engine, method.as_str()) != UNKNOWN,
                answered,
                "{mode} {} while practising",
                method.as_str()
            );
        }
        engine.close();
    }
}

#[cfg(unix)]
#[test]
fn a_picker_drains_an_older_daemon() {
    use std::os::unix::net::UnixListener;

    let home = Home::new();
    assert!(home.endpoint().connect(Path::new(IBIS)).is_err());
    let socket = home.socket_path();
    let listener = UnixListener::bind(&socket).unwrap();
    let older = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(READINESS_TIMEOUT)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let hello = read_response_frame(&mut reader).unwrap().unwrap();
        assert_eq!(hello["mode"], "picker");
        write_frame(
            &mut stream,
            &json!({"different-build":{"protocol":1,"version":ibis_core::VERSION,"modified_ns":0,"bytes":0}}),
        )
        .unwrap();
        assert_eq!(read_response_frame(&mut reader).unwrap(), Some(json!("drain")));
        drop(listener);
        std::fs::remove_file(socket).unwrap();
        write_frame(&mut stream, &json!("draining")).unwrap();
    });

    let mut engine = PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let report = engine.call("diagnostics/report", json!({}));
    engine.close();
    older.join().unwrap();
    assert_eq!(report["engine"], "daemon", "{report}");
}

#[cfg(unix)]
#[test]
fn a_broken_reply_closes_the_relay_without_replaying_a_change() {
    use std::os::unix::net::UnixListener;
    for oversized in [false, true] {
        let home = Home::new();
        assert!(home.endpoint().connect(Path::new(IBIS)).is_err());
        let listener = UnixListener::bind(home.socket_path()).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(READINESS_TIMEOUT)).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let hello = read_response_frame(&mut reader).unwrap().unwrap();
            assert_eq!(hello["mode"], "picker");
            write_frame(
                &mut stream,
                &json!({"ready":{"pid":1,"library_loads":0,"cli_connections":0,"mcp_sessions":0}}),
            )
            .unwrap();
            let request = read_response_frame(&mut reader).unwrap().unwrap();
            assert_eq!(request["method"], "picker/act");
            if oversized {
                stream.write_all(&[b'x'; 8193]).unwrap();
            } else {
                write_frame(&mut stream, &json!({"jsonrpc":"2.0","id":999,"result":{}})).unwrap();
            }
            // The relay closes without sending the change again, here or on a new connection.
            assert!(reader.fill_buf().is_ok_and(<[u8]>::is_empty));
            listener.set_nonblocking(true).unwrap();
            listener
        });
        let mut shell = PrivateEngine::start_with_mode(&home, "__picker_daemon");
        let refused = shell.reply("picker/act", json!({"intent":"add"}));
        assert_eq!(refused["error"]["data"]["code"], "bad-input");
        assert!(read_response_frame(&mut shell.output).unwrap().is_none());
        shell.child.wait().unwrap();
        assert!(server.join().unwrap().accept().is_err());
    }
}

#[test]
fn welcome_and_picker_agree_that_nothing_is_chosen_yet() {
    let home = Home::new();
    let mut shell = PrivateEngine::start(&home);
    let settings = shell.call("settings/read", json!({"operation":"read"}));
    let opened = shell.call("library/open", json!({"language":"en-US"}));
    assert_eq!(settings["first_run"], true);
    assert_eq!(opened["first_run"], settings["first_run"]);
    // Nothing is chosen for the person.
    assert_eq!(opened["libraries"], json!([]));
    assert_eq!(settings["tray_library"]["summary"], "No library chosen");
    let file = home.library();
    let chosen = shell.call("settings/change", json!({"operation":"choose-file","file":file}));
    assert_eq!(chosen["first_run"], false);
    let opened = shell.call("library/open", json!({"language":"en-US"}));
    assert_eq!(opened["first_run"], false);
    shell.close();
}

#[test]
fn finishing_without_a_library_does_not_repeat_welcome_on_the_next_launch() {
    let home = Home::new();
    let mut shell = PrivateEngine::start(&home);
    let done = shell.call(
        "settings/change",
        json!({"operation":"finish-welcome","place":"word","practiced":false}),
    );
    assert_eq!(done["first_run"], false);
    shell.close();
    let mut shell = PrivateEngine::start(&home);
    let opened = shell.call("library/open", json!({"language":"en-US"}));
    assert_eq!(opened["libraries"], json!([]));
    assert_eq!(opened["first_run"], false);
    shell.close();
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
fn lost_bib_reply_recovers_only_the_owners_exact_undo_after_restart() {
    let home = Home::new();
    let path = home.library();
    std::fs::write(&path, LANTERN.replace("Invented Lantern", "Invented DNA Lantern")).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut writer = PrivateEngine::start(&home);
    let snapshot = writer.call("changes/subscribe", json!({}));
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
    let wrong = reader.reply("write/lookup", json!({"operation":operation, "session":"other"}));
    assert_eq!(wrong["error"]["data"]["code"], "not-found");
    let recovered = reader.call(
        "write/lookup",
        json!({"operation":operation, "session":snapshot["session"]}),
    );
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

const WORD_ID: &str = "1234567890abcdef1234567890abcdef";

fn word_turn(home: &Home, mode: &str) -> (PrivateEngine, Value) {
    let mut shell = PrivateEngine::start_with_mode(home, mode);
    let opened = shell.call(
        "library/open",
        json!({
            "language":"en-US", "file":home.0.path().join("invented.bib"),
            "presentation":{"word_pane":true}
        }),
    );
    assert_eq!(opened["libraries"][0]["condition"], "ready");
    shell.call("picker/act", json!({"intent":"use-format","id":"apa"}));
    let state = shell.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let preview = &state["screen"]["preview"];
    assert!(preview["ticket"].is_string(), "{state}");
    let request = json!({"delivery":WORD_ID,"ticket":preview["ticket"],"content_hash":preview["content_hash"],
                          "intent":{"action":"return","shown":"copy"}});
    (shell, request)
}

fn word_fields(home: &Home) {
    // The pane formats the field over a separate engine connection.
    let start = std::time::Instant::now();
    let mut fields = home
        .command()
        .args(["call", "fields", "--stdin", "--json", "--file"])
        .arg(home.0.path().join("invented.bib"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"app":"word","prefs":null,"style":"apa","fields":[]});
    serde_json::to_writer(fields.stdin.take().unwrap(), &request).unwrap();
    let output = fields.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["data"]["outcome"], "refreshed", "{reply}");
    assert!(
        start.elapsed() < Method::Fields.deadline().duration(),
        "fields waited for the fence"
    );
}

fn word_receipt(id: &str) -> Value {
    json!({"delivery":id,"effect":{"outcome":"word-inserted"}})
}

fn word_outcome(home: &Home) -> Value {
    let bytes = std::fs::read(home.config().join(PICKER_PROFILE).join("deliveries.json")).unwrap();
    let log: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(log["entries"].as_array().unwrap().len(), 1);
    let outcome = &log["entries"][0]["outcome"];
    assert_eq!(outcome["operation"], WORD_ID);
    outcome.clone()
}

fn assert_no_second_grant(home: &Home, mode: &str) {
    let (mut retry, request) = word_turn(home, mode);
    let reply = retry.reply("picker/deliver", request);
    assert_eq!(reply["error"]["data"]["code"], "already-delivered", "{reply}");
    retry.close();
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Phase {
    BeforeGrant,
    BeforeAck,
    DuringInsert,
    AfterReceipt,
}

fn interrupt_word(mode: &str, restart: bool) {
    use Phase::*;
    for phase in [BeforeGrant, BeforeAck, DuringInsert, AfterReceipt] {
        let home = Home::new();
        home.library();
        let mut daemon = (mode == "__picker_daemon").then(|| {
            let process = Process(home.command().arg("daemon").spawn().unwrap());
            home.connect(Path::new(IBIS));
            process
        });
        let (mut shell, request) = word_turn(&home, mode);
        // Queue the request, but leave the grant unread at the first cut.
        write_frame(
            &mut shell.input,
            &json!({"jsonrpc":"2.0","id":shell.next,"method":"picker/deliver","params":request}),
        )
        .unwrap();
        shell.next += 1;
        let log = home.config().join(PICKER_PROFILE).join("deliveries.json");
        wait_for("the claim", READINESS_TIMEOUT, || std::fs::metadata(&log)).unwrap();
        let mut unread = None;
        if phase == BeforeGrant {
            unread = Some(shell.output);
        } else {
            let reply = read_response_frame(&mut shell.output).unwrap().unwrap();
            assert!(reply["result"]["word"].is_object(), "{reply}");
            if phase != BeforeAck {
                write_frame(&mut shell.input, &json!("held")).unwrap();
                // Word can call the engine again while the native write is fenced.
                let reentered = shell.call("settings/read", json!({"operation":"read"}));
                assert!(reentered.is_object());
                if phase == DuringInsert {
                    word_fields(&home);
                }
                if phase == AfterReceipt {
                    // Lose the final reply after the engine commits the outcome.
                    write_frame(
                        &mut shell.input,
                        &json!({"jsonrpc":"2.0","id":shell.next,"method":"picker/delivery-receipt",
                                "params":word_receipt(WORD_ID)}),
                    )
                    .unwrap();
                    wait_for("committed Word outcome", READINESS_TIMEOUT, || {
                        (word_outcome(&home)["status"] == "committed")
                            .then_some(())
                            .ok_or("still unknown")
                    })
                    .unwrap();
                    drop(shell.output);
                }
            }
        }
        let _successor = if restart {
            let daemon = daemon.as_mut().unwrap();
            daemon.0.kill().unwrap();
            daemon.0.wait().unwrap();
            let mut next = Process(home.command().arg("daemon").spawn().unwrap());
            if phase != AfterReceipt {
                std::thread::sleep(Duration::from_millis(100));
                assert!(next.0.try_wait().unwrap().is_none());
                if home.endpoint().connect(Path::new(IBIS)).is_ok() {
                    // The daemon can die between its claim and its reply. Then
                    // nothing fences the successor, and Word must hold no grant.
                    let mut output = unread.take().expect("only an unread grant can be lost");
                    let reply = read_response_frame(&mut output).ok().flatten();
                    assert!(
                        reply.as_ref().is_none_or(|reply| reply["error"].is_object()),
                        "{reply:?}"
                    );
                }
            }
            Some(next)
        } else {
            None
        };
        drop(shell.input);
        shell.child.wait().unwrap();
        if daemon.is_some() {
            home.connect(Path::new(IBIS));
        }
        assert_no_second_grant(&home, mode);
        let mut fresh = PrivateEngine::start_with_mode(&home, mode);
        let recovered = fresh.call("write/lookup", json!({"operation":WORD_ID}));
        assert_eq!(recovered["outcome"], word_outcome(&home));
        if phase == AfterReceipt {
            assert_eq!(recovered["receipt"]["effect"]["outcome"], "word-inserted");
        } else {
            assert_eq!(recovered["outcome"]["status"], "unknown");
            assert!(recovered["receipt"].is_null());
        }
        fresh.close();
    }
}

#[test]
fn word_disconnect_at_each_phase_never_replays() {
    interrupt_word("__picker_daemon", false);
}

#[test]
fn subscribed_word_commit_survives_a_dropped_reply_with_one_write_and_one_receipt() {
    let home = Home::new();
    home.library();
    let (mut writer, request) = word_turn(&home, "__picker_stdio");
    let session = writer.call("changes/subscribe", json!({}))["session"].clone();
    assert!(session.is_string());
    let grant = writer.call("picker/deliver", request);
    write_frame(&mut writer.input, &json!("held")).unwrap();
    let mut document = vec![grant["text"].clone()];
    write_frame(
        &mut writer.input,
        &json!({"jsonrpc":"2.0","id":writer.next,"method":"picker/delivery-receipt","params":word_receipt(WORD_ID)}),
    )
    .unwrap();
    wait_for("committed receipt", READINESS_TIMEOUT, || {
        (word_outcome(&home)["status"] == "committed")
            .then_some(())
            .ok_or("still unknown")
    })
    .unwrap();
    drop(writer.output);
    drop(writer.input);
    writer.child.wait().unwrap();

    let (mut reader, retry) = word_turn(&home, "__picker_stdio");
    let lookup = json!({"operation":WORD_ID, "session":session});
    assert_eq!(
        reader.reply("write/lookup", json!({"operation":WORD_ID}))["error"]["data"]["code"],
        "not-found"
    );
    let recovered = reader.call("write/lookup", lookup.clone());
    assert_eq!(recovered["receipt"]["effect"]["outcome"], "word-inserted");
    assert_eq!(recovered["receipt"]["counts_for_login"], false);
    let refused = reader.reply("picker/deliver", retry);
    if let Some(second) = refused.get("result") {
        document.push(second["text"].clone());
    }
    assert_eq!(document.len(), 1);
    assert_eq!(refused["error"]["data"]["code"], "already-delivered");
    assert_eq!(reader.call("write/lookup", lookup), recovered);
    assert_eq!(word_outcome(&home), recovered["outcome"]);
    reader.close();
}

#[test]
fn private_word_disconnect_at_each_phase_never_replays() {
    interrupt_word("__picker_stdio", false);
}

#[test]
fn word_restart_at_each_phase_waits_and_never_replays() {
    interrupt_word("__picker_daemon", true);
}

#[test]
fn held_word_reenters_and_only_its_own_receipt_releases_the_fence() {
    let home = Home::new();
    home.library();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    home.connect(Path::new(IBIS));
    reenter_word(&home, "__picker_daemon");
}

#[test]
fn a_refused_word_write_keeps_the_draft_with_a_fresh_ticket() {
    let home = Home::new();
    home.library();
    let (mut shell, request) = word_turn(&home, "__picker_stdio");
    shell.call("picker/deliver", request.clone());
    write_frame(&mut shell.input, &json!("held")).unwrap();
    let mut receipt = word_receipt(WORD_ID);
    receipt["effect"] = json!({"outcome":"write-failed"});
    shell.call("picker/delivery-receipt", receipt);
    let state = shell.call("picker/format", json!({}));
    assert_eq!(state["query"], "lantern");
    let ticket = &state["screen"]["preview"]["ticket"];
    assert!(ticket.is_string() && ticket != &request["ticket"]);
    assert_eq!(word_outcome(&home)["effect"]["outcome"], "write-failed");
}

#[test]
fn a_late_word_receipt_ends_the_citation_of_its_own_library_alone() {
    for (outcome, left) in [("word-inserted", 0), ("write-failed", 1)] {
        let home = Home::new();
        let lanterns = home.library();
        let rivers = home.0.path().join("rivers.bib");
        std::fs::write(
            &rivers,
            "@book{delta,title={River Delta},author={Fen, Bo},year={2026}}\n",
        )
        .unwrap();
        let (mut shell, mut request) = word_turn(&home, "__picker_stdio");
        let added = shell.call("picker/act", json!({"intent":"add"}));
        for proof in ["ticket", "content_hash"] {
            request[proof] = added["screen"]["preview"][proof].clone();
        }
        let grant = shell.call("picker/deliver", request);
        assert!(grant["word"].is_object(), "{grant}");
        write_frame(&mut shell.input, &json!("held")).unwrap();

        // Word is still inserting when another library is opened and cited from.
        let open = |shell: &mut PrivateEngine, file: &Path| {
            let request = json!({"language":"en-US","file":file,"resume":true,"presentation":{"word_pane":true}});
            shell.call("library/open", request)["state"].clone()
        };
        let titles = |state: &Value| -> Vec<Value> {
            let citation = state["citation"].as_array().unwrap().iter();
            let added = citation.filter(|entry| entry["added"] == true);
            added.map(|entry| entry["row"]["title"].clone()).collect()
        };
        assert_eq!(titles(&open(&mut shell, &rivers)), Vec::<Value>::new());
        shell.call("picker/act", json!({"intent":"type","query":"delta"}));
        shell.call("picker/act", json!({"intent":"add"}));
        let mut receipt = word_receipt(WORD_ID);
        receipt["effect"] = json!({"outcome":outcome});
        shell.call("picker/delivery-receipt", receipt);

        assert_eq!(
            titles(&shell.call("picker/format", json!({}))),
            ["River Delta"],
            "{outcome}"
        );
        // What is in the document isn't offered again. What isn't there is.
        assert_eq!(titles(&open(&mut shell, &lanterns)).len(), left, "{outcome}");
        assert_eq!(titles(&open(&mut shell, &rivers)), ["River Delta"], "{outcome}");
        shell.close();
    }
}

#[test]
fn private_word_reenters_and_keeps_its_fence_against_a_second_engine() {
    let home = Home::new();
    home.library();
    reenter_word(&home, "__picker_stdio");
}

fn reenter_word(home: &Home, mode: &str) {
    let (mut shell, request) = word_turn(home, mode);
    let snapshot = shell.call("changes/subscribe", json!({}));
    let grant = shell.call("picker/deliver", request.clone());
    write_frame(&mut shell.input, &json!("held")).unwrap();
    let other = shell.reply("picker/delivery-receipt", word_receipt(&"e".repeat(32)));
    assert_eq!(other["error"]["data"]["code"], "bad-input");
    let mut unrelated = word_receipt(WORD_ID);
    unrelated["effect"] = json!({"outcome":"paste-sent"});
    let invalid = shell.reply("picker/delivery-receipt", unrelated);
    assert_eq!(invalid["error"]["data"]["code"], "bad-input", "{invalid}");
    assert_eq!(word_outcome(home)["status"], "unknown");
    let (mut rival, mut another) = word_turn(home, "__picker_stdio");
    another["delivery"] = json!("f".repeat(32));
    assert_eq!(
        rival.reply("picker/deliver", another.clone())["error"]["data"]["code"],
        "cancelled"
    );
    word_fields(home);
    // Previews can still use the original connection as well.
    shell.call("picker/format", json!({}));
    let document = [grant["text"].clone()];
    let receipt = shell.call("picker/delivery-receipt", word_receipt(WORD_ID));
    assert_eq!(receipt["effect"], word_outcome(home)["effect"]);
    assert_eq!(receipt["effect"]["outcome"], "word-inserted");
    // Both acknowledgements wait behind the fenced write and its reply.
    // Saving the delivered citation can also update the settings view.
    write_frame(
        &mut shell.input,
        &json!({"jsonrpc":"2.0","id":shell.next,"method":"picker/deliver","params":request}),
    )
    .unwrap();
    let mut effects = vec![];
    loop {
        let frame = read_response_frame(&mut shell.output).unwrap().unwrap();
        if frame.get("id").is_some() {
            assert_eq!(frame["id"], shell.next);
            assert_eq!(frame["error"]["data"]["code"], "already-delivered");
            break;
        }
        assert_eq!(frame["method"], "ibis/changed");
        let change = &frame["params"];
        if change["event"]["kind"] == "settings" {
            continue;
        }
        assert_eq!(change["session"], snapshot["session"]);
        assert_eq!(change["event"]["outcome"]["operation"], WORD_ID);
        assert_eq!(change["event"]["ack"], "held");
        effects.push(change["event"]["outcome"]["effect"].clone());
    }
    assert_eq!(effects, [Value::Null, receipt["effect"].clone()]);
    assert_no_second_grant(home, mode);
    assert_eq!(document, [json!("(Vale, 2026)")]);
    rival.call("picker/deliver", another);
    write_frame(&mut rival.input, &json!("declined")).unwrap();
    rival.close();
    shell.close();
}

/// By itself and through a daemon, side by side: each waits out the whole deadline.
#[test]
fn a_stalled_word_write_expires_unknown_without_a_second_grant() {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let home = Home::new();
            home.library();
            stalled_word(&home, "__picker_stdio");
        });
        let home = Home::new();
        home.library();
        let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
        home.connect(Path::new(IBIS));
        stalled_word(&home, "__picker_daemon");
    });
}

fn stalled_word(home: &Home, mode: &str) {
    let (mut shell, request) = word_turn(home, mode);
    shell.call("picker/deliver", request);
    let start = std::time::Instant::now();
    write_frame(&mut shell.input, &json!("held")).unwrap();
    let budget = ibis_engine::ShellMethod::DeliveryReceipt.deadline().duration();
    wait_for("held write deadline", budget + Duration::from_secs(5), || {
        shell.child.try_wait().unwrap().ok_or("still fenced")
    })
    .unwrap();
    assert!(start.elapsed() >= budget);
    assert_eq!(word_outcome(home)["status"], "unknown");
    assert_no_second_grant(home, mode);
}

#[test]
fn a_partial_or_dripping_ack_cannot_extend_the_grant() {
    for drip in [false, true] {
        let home = Home::new();
        home.library();
        let (mut shell, request) = word_turn(&home, "__picker_stdio");
        let start = std::time::Instant::now();
        shell.call("picker/deliver", request);
        shell.input.write_all(b"Content-Length: 10000\r\n\r\n").unwrap();
        let budget = ibis_engine::Deadline::Ack.duration();
        wait_for("grant deadline", budget + Duration::from_secs(2), || {
            if drip {
                let _ = shell.input.write_all(b" ");
            }
            shell.child.try_wait().unwrap().ok_or("still waiting")
        })
        .unwrap();
        assert!(start.elapsed() >= budget);
        assert_eq!(word_outcome(&home)["status"], "unknown");
        assert_no_second_grant(&home, "__picker_stdio");
    }
}

/// A drain from a newer build waits for a delivery's acknowledgement: the
/// write the shell reports is recorded, and only then does the connection end.
#[test]
fn a_warm_picker_delivery_finishes_before_a_drain() {
    let home = Home::new();
    let library = home.library();
    let older = home.older_build();
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("settings.json"),
        json!({"schema_version":2,"recent_citations":true}).to_string(),
    )
    .unwrap();
    let _daemon = Process(spawn_copy(home.program(&older).arg("daemon")));
    home.connect(&older);
    let mut engine = PrivateEngine::spawn(home.program(&older).arg("__picker_daemon"));
    engine.call(
        "library/open",
        json!({"app":"org.example.InventedEditor","file":library,"language":"en-US"}),
    );
    let preview = engine.call("picker/act", json!({"intent":"type","query":"lantern"}))["screen"]["preview"].clone();
    let grant = engine.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"copy"},
            "delivery":"0123456789abcdef0123456789abcdef"
        }),
    );
    assert_eq!(grant["text"], preview["text"]);
    let drained = home.endpoint().connect(Path::new(IBIS));
    assert_eq!(
        drained.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::WouldBlock)
    );
    write_frame(&mut engine.input, &json!("written")).unwrap();
    // The drained engine ends the connection after the turn, so the relay
    // has nowhere to send the next one.
    let next = json!({"jsonrpc":"2.0","id":9,"method":"picker/act","params":{"intent":"type","query":"bridge"}});
    write_frame(&mut engine.input, &next).unwrap();
    assert!(read_response_frame(&mut engine.output).unwrap().is_none());
    assert_eq!(recorded(&profile), 1);
}

#[test]
fn reference_list_uses_acknowledged_citations_in_this_app_run() {
    let home = Home::new();
    let profile = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("settings.json"),
        json!({
            "schema_version":2,
            "app_outputs":[
                {"app":{"system":ibis_engine::SYSTEM,"id":"org.example.inventedwriter"},"output":"apa"},
                {"app":{"system":ibis_engine::SYSTEM,"id":"org.example.inventededitor"},"output":"apa"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let library = home.0.path().join("invented.bib");
    std::fs::write(
        &library,
        concat!(
            "@book{vale,author={Vale, Ada},title={Imaginary lanterns},year={2026},publisher={Invented Press}}\n",
            "@book{fen,author={Fen, Jun},title={Invented bridges},year={2025},publisher={Invented Press}}\n",
            "@book{quill,author={Quill, Bea},title={Fictional observatories},year={2024},publisher={Invented Press}}\n",
            "@book{oro,author={Oro, Teo},title={Unwritten Islands},year={2024}}\n",
            "@book{ivy,author={Ivy, Sol},title={Imaginary Orchards},year={2023}}\n",
        ),
    )
    .unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let pid = home.connect(Path::new(IBIS)).status().pid;
    let start = || PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let open = |client: &mut PrivateEngine, app: Option<&str>, run: char| {
        client.call(
            "library/open",
            json!({"app":app,"app_run":run.to_string().repeat(32),"file":library,"language":"en-US"}),
        )["state"]
            .clone()
    };
    let act = |client: &mut PrivateEngine, intent: Value| client.call("picker/act", intent);
    let prepare = |client: &mut PrivateEngine, search: &str| {
        act(client, json!({"intent":"type","query":search}))["screen"]["preview"].clone()
    };
    let deliver = |preview: &Value, id: char| {
        json!({
            "ticket":preview["ticket"], "content_hash":preview["content_hash"],
            "intent":{"action":"return","shown":"copy"}, "delivery":id.to_string().repeat(32)
        })
    };
    let grant = |client: &mut PrivateEngine, preview: &Value, id: char| {
        let result = client.call("picker/deliver", deliver(preview, id));
        assert_eq!(result["text"], preview["text"]);
        assert_eq!(result["plan"]["action"], "copy");
        result
    };
    let ack = |client: &mut PrivateEngine, wrote| {
        write_frame(&mut client.input, &json!(if wrote { "written" } else { "declined" })).unwrap()
    };
    let action_label = |state: &Value| {
        state["screen"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|action| action["id"] == "reference-list")
            .map_or(Value::Null, |action| action["label"].clone())
    };
    let writer = Some("org.example.InventedWriter");
    let editor = Some("org.example.InventedEditor");
    let mut client = start();
    assert_eq!(client.call("diagnostics/report", json!({}))["engine"], "daemon");
    assert!(action_label(&open(&mut client, writer, '1')).is_null());
    act(&mut client, json!({"intent":"use-format","id":"bibtex"}));
    let preview = prepare(&mut client, "orchards");
    let shared = grant(&mut client, &preview, '9');
    assert!(shared["text"].as_str().unwrap().starts_with("@book"));
    ack(&mut client, true);
    act(&mut client, json!({"intent":"use-format","id":"apa"}));
    assert!(action_label(&act(&mut client, json!({"intent":"clear-search"}))).is_null());
    for (search, delivery, wrote) in [
        ("oro", '1', false),
        ("vale", '2', true),
        ("fen", '3', true),
        ("vale", '8', true),
    ] {
        let preview = prepare(&mut client, search);
        grant(&mut client, &preview, delivery);
        ack(&mut client, wrote);
    }
    act(&mut client, json!({"intent":"dismiss"}));
    open(&mut client, editor, '1');
    assert!(action_label(&act(&mut client, json!({"intent":"use-format","id":"apa"}))).is_null());
    let preview = prepare(&mut client, "quill");
    grant(&mut client, &preview, '4');
    ack(&mut client, true);
    let preview = prepare(&mut client, "oro");
    grant(&mut client, &preview, '5');
    // The socket closes with this grant unanswered.
    let PrivateEngine { mut child, .. } = client;
    child.kill().unwrap();
    child.wait().unwrap();

    let mut client = start();
    for (app, id, expected) in [
        (
            // App identifiers are normalized before recording and lookup.
            Some("org.example.inventedwriter"),
            '6',
            "Fen, J. (2025). Invented bridges. Invented Press.\nVale, A. (2026). Imaginary lanterns. Invented Press.",
        ),
        (
            editor,
            '7',
            "Quill, B. (2024). Fictional observatories. Invented Press.",
        ),
    ] {
        assert_eq!(action_label(&open(&mut client, app, '1')), "Copy Reference List");
        let keys = act(&mut client, json!({"intent":"use-format","id":"pandoc"}));
        assert_eq!(action_label(&keys), "Copy BibTeX of Cited References");
        let state = act(&mut client, json!({"intent":"use-format","id":"apa"}));
        assert_eq!(action_label(&state), "Copy Reference List");
        assert!(state["screen"]["reference_list"]["detail"].is_string());
        let fallback = act(
            &mut client,
            json!({"intent":"presentation","presentation":{"target_name":"Invented App","copy":"copy-only"}}),
        );
        assert_eq!(action_label(&fallback), "Copy Reference List");
        assert_eq!(fallback["screen"]["reference_list"]["plan"]["action"], "copy");
        assert!(
            act(&mut client, json!({"intent":"type","query":"vale"}))["screen"]["reference_list"]["detail"].is_null()
        );
        act(&mut client, json!({"intent":"keep-order","on":true}));
        let state = act(
            &mut client,
            json!({"intent":"enter","variant":"reference-list","run_action":false}),
        );
        assert_eq!(state["query"], "");
        let preview = &state["screen"]["preview"];
        assert_eq!(preview["text"], expected);
        let result = grant(&mut client, preview, id);
        assert!(result["html"].as_str().unwrap().contains("Invented Press"));
        assert!(result["rtf"].as_str().unwrap().contains("Invented Press"));
        ack(&mut client, true);
    }
    // Citation keys get the BibTeX of what was cited, for the project's .bib.
    open(&mut client, editor, '1');
    act(&mut client, json!({"intent":"use-format","id":"pandoc"}));
    let state = act(
        &mut client,
        json!({"intent":"enter","variant":"reference-list","run_action":false}),
    );
    let text = state["screen"]["preview"]["text"].as_str().unwrap();
    assert!(text.starts_with("@book{quill"), "{text}");
    assert!(!text.contains("vale"), "{text}");
    let undone = act(&mut client, json!({"intent":"undo"}));
    assert_eq!(action_label(&undone), "Copy BibTeX of Cited References");
    assert!(undone["screen"]["preview"].is_null(), "{undone}");
    open(&mut client, None, '1');
    assert!(action_label(&act(&mut client, json!({"intent":"use-format","id":"apa"}))).is_null());
    client.close();

    let mut relaunched = start();
    for app in [writer, editor] {
        let state = open(&mut relaunched, app, '2');
        assert!(
            state["screen"]["sections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|section| section["kind"] == "cited-here")
        );
        assert!(action_label(&act(&mut relaunched, json!({"intent":"use-format","id":"apa"}))).is_null());
        assert!(
            relaunched.reply(
                "picker/act",
                json!({"intent":"enter","variant":"reference-list","run_action":false})
            )["error"]
                .is_object()
        );
    }
    open(&mut relaunched, writer, '2');
    act(&mut relaunched, json!({"intent":"use-format","id":"apa"}));
    let preview = prepare(&mut relaunched, "lanterns");
    grant(&mut relaunched, &preview, 'a');
    ack(&mut relaunched, true);
    act(&mut relaunched, json!({"intent":"use-format","id":"apa"}));
    let stale = act(
        &mut relaunched,
        json!({"intent":"enter","variant":"reference-list","run_action":false}),
    )["screen"]["preview"]
        .clone();
    relaunched.call("settings/change", json!({"operation":"clear-history"}));
    assert!(relaunched.reply("picker/deliver", deliver(&stale, 'b'))["error"].is_object());
    assert!(action_label(&act(&mut relaunched, json!({"intent":"clear-search"}))).is_null());

    let preview = prepare(&mut relaunched, "bridges");
    grant(&mut relaunched, &preview, 'c');
    ack(&mut relaunched, true);
    act(&mut relaunched, json!({"intent":"use-format","id":"apa"}));
    assert_eq!(
        action_label(&act(&mut relaunched, json!({"intent":"clear-search"}))),
        "Copy Reference List"
    );
    relaunched.call(
        "settings/change",
        json!({"operation":"set","key":"recent_citations","value":false}),
    );
    assert!(action_label(&act(&mut relaunched, json!({"intent":"clear-search"}))).is_null());
    assert!(
        relaunched.reply(
            "picker/act",
            json!({"intent":"enter","variant":"reference-list","run_action":false})
        )["error"]
            .is_object()
    );
    let preview = prepare(&mut relaunched, "oro");
    grant(&mut relaunched, &preview, 'd');
    ack(&mut relaunched, true);
    relaunched.call(
        "settings/change",
        json!({"operation":"set","key":"recent_citations","value":true}),
    );
    act(&mut relaunched, json!({"intent":"use-format","id":"apa"}));
    assert!(action_label(&act(&mut relaunched, json!({"intent":"clear-search"}))).is_null());
    relaunched.close();
    assert_eq!(home.connect(Path::new(IBIS)).status().pid, pid);
}

/// How many references the picker has recorded as cited, in every app.
fn recorded(profile: &Path) -> usize {
    match std::fs::read(profile.join("recents.json")) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).unwrap()["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["items"].as_array().unwrap().len())
            .sum(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => panic!("{error}"),
    }
}

#[cfg(target_os = "linux")]
#[test]
fn an_open_picker_updates_why_it_copies_when_paste_is_enabled() {
    let home = Home::new();
    let library = home.library();
    let mut picker = PrivateEngine::start(&home);
    let set_paste = |picker: &mut PrivateEngine, on: bool| {
        picker.call("settings/change", json!({"operation":"set","key":"paste","value":on}));
    };
    set_paste(&mut picker, false);
    picker.call(
        "library/open",
        json!({
            "file":library,"language":"en-US",
            "presentation":{"copy":"paste-unavailable","paste_ready":false}
        }),
    );
    let search =
        |picker: &mut PrivateEngine, query: &str| picker.call("picker/act", json!({"intent":"type","query":query}));
    let original = search(&mut picker, "lantern");
    let shown = &original["screen"]["delivery_plan"];
    assert_eq!(shown["action"], "copy");
    assert_eq!(shown["reason"], "paste-off");

    set_paste(&mut picker, true);
    let updated = search(&mut picker, "invented");
    assert_eq!(updated["screen"]["delivery_plan"]["action"], "copy");
    assert_eq!(updated["screen"]["delivery_plan"]["reason"], "paste-unavailable");

    // Return can carry the reason that was visible before the picker redrew.
    let preview = &updated["screen"]["preview"];
    let grant = picker.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],
            "delivery":"0123456789abcdef0123456789abcdef",
            "intent":{"action":"return","shown":shown["action"],"shown_reason":shown["reason"]},
            "refusal":"paste-unavailable"
        }),
    );
    assert_eq!(grant["plan"]["action"], "copy");
    assert_eq!(grant["plan"]["reason"], "paste-unavailable");
    assert_eq!(grant["text"], preview["text"]);
    write_frame(&mut picker.input, &json!("written")).unwrap();
    let receipt = picker.call(
        "picker/delivery-receipt",
        json!({
            "delivery":"0123456789abcdef0123456789abcdef",
            "effect":{"outcome":"copied","reason":grant["plan"]["reason"]}
        }),
    );
    let text = receipt["text"].as_str().unwrap();
    assert!(text.contains("Ctrl+V") && !text.contains("off in Settings"), "{text}");
    assert!(home.config().join(PICKER_PROFILE).join("deliveries.json").exists());
    picker.close();
}

/// Flushing the claim used to outlast the delivery's deadline on a busy disk,
/// and the engine ended without handing over the citation.
#[test]
fn a_busy_disk_does_not_hold_up_the_claim_of_a_citation() {
    let home = Home::new();
    let library = home.library();
    let mut picker = PrivateEngine::spawn(
        home.command()
            .arg("__picker_stdio")
            .env("IBIS_TEST_SLOW_DISK", "deliveries.json"),
    );
    picker.call("library/open", json!({"file":library,"language":"en-US"}));
    let state = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let citation = &state["screen"]["preview"];
    let id = "a".repeat(32);
    let request = json!({
        "ticket":citation["ticket"],"content_hash":citation["content_hash"],
        "intent":{"action":"copy"},"delivery":id
    });
    let started = std::time::Instant::now();
    let grant = picker.call("picker/deliver", request.clone());
    // The disk takes three seconds, so an answer before that did not wait for it.
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    assert_eq!(grant["text"], citation["text"]);
    write_frame(&mut picker.input, &json!("written")).unwrap();
    let receipt = picker.call(
        "picker/delivery-receipt",
        json!({"delivery":id,"effect":{"outcome":"copied","reason":null}}),
    );
    assert_eq!(receipt["effect"]["outcome"], "copied");
    let repeated = picker.reply("picker/deliver", request);
    assert_eq!(repeated["error"]["data"]["code"], "already-delivered", "{repeated}");
    picker.close();
}

#[test]
fn explicit_copies_only_preview_the_matching_delivery_when_permitted() {
    let home = Home::new();
    let file = home.library();
    let mut picker = PrivateEngine::start(&home);
    for (show, preview) in [(true, true), (true, false), (false, true), (false, false)] {
        for (key, value) in [("show_copy_receipt", show), ("show_copied_text", preview)] {
            picker.call("settings/change", json!({"operation":"set","key":key,"value":value}));
        }
        picker.call("library/open", json!({"file":file,"language":"en-US"}));
        let state = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
        let citation = &state["screen"]["preview"];
        let id = format!("{:032x}", picker.next);
        let grant = picker.call(
            "picker/deliver",
            json!({
                "ticket":citation["ticket"],"content_hash":citation["content_hash"],
                "intent":{"action":"copy"},"delivery":id
            }),
        );
        assert_eq!(grant["text"], citation["text"]);
        write_frame(&mut picker.input, &json!("written")).unwrap();
        let receipt = |delivery: &str| {
            json!({
                "delivery":delivery,"effect":{"outcome":"copied","reason":null}
            })
        };
        let mut forged = receipt(&id);
        forged["attempted_paste"] = json!(false);
        assert_eq!(
            picker.reply("picker/delivery-receipt", forged)["error"]["data"]["code"],
            "bad-input"
        );
        let mut wrong = receipt(&id);
        wrong["effect"] = json!({"outcome":"paste-sent"});
        assert_eq!(
            picker.reply("picker/delivery-receipt", wrong)["error"]["data"]["code"],
            "bad-input"
        );
        let other = picker.reply("picker/delivery-receipt", receipt(&"f".repeat(32)));
        assert_eq!(other["error"]["data"]["code"], "bad-input");
        // A shell cannot replace the grant's copy reason, even on recovery.
        let mut copied = receipt(&id);
        copied["effect"]["reason"] = json!("prior-paste");
        let result = picker.call("picker/delivery-receipt", copied);
        let restored = picker.call("write/lookup", json!({"operation":id}));
        assert_eq!(restored["receipt"]["effect"], result["effect"]);
        assert_eq!(result["effect"]["reason"], grant["plan"]["reason"]);
        assert_eq!(result["show"], show);
        assert_eq!(
            result["copied_text"],
            if show && preview {
                grant["text"].clone()
            } else {
                Value::Null
            }
        );
        let repeated = picker.reply("picker/delivery-receipt", receipt(&id));
        assert_eq!(repeated["error"]["data"]["code"], "bad-input");
    }
    picker.close();
}

#[test]
fn native_picker_practice_keeps_the_sample_out_of_delivery_and_saved_state() {
    for saved_library in [false, true] {
        let home = Home::new();
        let file = home.library();
        let profile = home.config().join(PICKER_PROFILE);
        let paths = ["settings.json", "recents.json", "picker-draft.json", "deliveries.json"];
        let saved_files = || {
            paths.map(|name| match std::fs::read(profile.join(name)) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => panic!("{name}: {error}"),
            })
        };
        let mut engine = PrivateEngine::start(&home);
        let open = || json!({"language":"en-US"});
        let search = || json!({"intent":"type","query":"lantern"});
        let deliver = |preview: &Value| {
            json!({
                "ticket": preview["ticket"], "content_hash": preview["content_hash"],
                "intent":{"action":"copy"}, "delivery":"0123456789abcdef0123456789abcdef"
            })
        };
        let normal_preview = if saved_library {
            engine.call("settings/change", json!({"operation":"choose-file","file":file}));
            engine.call("library/open", open());
            let state = engine.call("picker/act", search());
            let preview = &state["screen"]["preview"];
            assert_eq!(preview["text"], "(Vale, 2026)");
            let grant = engine.call("picker/deliver", deliver(preview));
            assert_eq!(grant["text"], "(Vale, 2026)");
            write_frame(&mut engine.input, &json!("written")).unwrap();
            engine.call("picker/act", search());
            engine.call("picker/act", json!({"intent":"add"}))["screen"]["preview"].clone()
        } else {
            Value::Null
        };
        // Recent citations are kept per app; with no app the delivery saves none,
        // so no background write races the pre-practice snapshot.
        let before = saved_files();
        for at in [0, 2] {
            let (name, contents) = (paths[at], &before[at]);
            assert_eq!(
                contents.is_some(),
                saved_library,
                "{name} existence before opening picker practice (saved_library={saved_library})"
            );
        }

        let refused = engine.reply("picker/practice", json!({"action":"complete"}));
        assert_eq!(refused["error"]["data"]["code"], "bad-input", "{refused}");
        let refused = engine.reply("picker/practice-open", json!({"language":"en-US","file":file}));
        assert_eq!(refused["error"]["data"]["code"], "bad-input", "{refused}");
        let opened = engine.call("picker/practice-open", json!({"language":"en-US"}));
        assert!(opened["preview"].is_null());
        let refused = engine.reply("picker/practice", json!({"action":"complete"}));
        assert_eq!(refused["error"]["data"]["code"], "bad-input", "{refused}");

        let typed = engine.call("picker/practice", json!({"action":"type","query":"shannon"}));
        let selected = &typed["state"]["citation"][0]["row"];
        assert_eq!(selected["title"], "A Mathematical Theory of Communication");
        assert_eq!(selected["id"], typed["state"]["highlight"]);
        assert!(typed["state"]["screen"]["preview"].is_null());
        let preview = &typed["preview"];
        assert_eq!(preview["text"], "(Shannon, 1948)");
        assert_eq!(preview.as_object().unwrap().len(), 2);
        let completed = engine.call("picker/practice", json!({"action":"complete"}));
        assert_eq!(completed["completed"], preview["text"]);
        assert_eq!(completed["preview"], *preview);

        let shorthand = engine.call("picker/practice", json!({"action":"type","query":"shannon, 417"}));
        let entry = &shorthand["state"]["citation"][0];
        assert!(shorthand["state"]["reads_as"].as_str().unwrap().contains("417"));
        assert_eq!(entry["details"]["locator"]["value"], "417");
        assert_eq!(shorthand["preview"]["text"], "(Shannon, 1948, p. 417)");
        let cited = engine.call("picker/practice", json!({"action":"complete"}));
        assert_eq!(cited["completed"], shorthand["preview"]["text"]);
        assert_eq!(cited["cited"][0]["locator"]["value"], "417");
        assert_eq!(typed["state"]["screen"]["can_add"], true);
        assert_eq!(
            typed["state"]["screen"]["add_key"],
            json!({"modifiers":["shift"],"key":"Return"})
        );
        let staged = engine.call("picker/practice", json!({"action":"add"}));
        assert_eq!(staged["state"]["query"], "");
        assert_eq!(staged["state"]["citation"][0]["added"], true);
        let grouped = engine.call("picker/practice", json!({"action":"type","query":"darwin"}));
        let entries = grouped["state"]["citation"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1]["row"]["id"], grouped["state"]["highlight"]);
        let completed = engine.call("picker/practice", json!({"action":"complete"}));
        assert_eq!(completed["completed"], grouped["preview"]["text"]);
        let text = completed["completed"].as_str().unwrap();
        assert!(text.contains("Shannon") && text.contains("Darwin"));
        assert!(completed["state"]["screen"]["preview"].is_null());

        let mut external = deliver(&normal_preview);
        external["intent"] = json!({"action":"return","shown":"paste"});
        for (method, params) in [
            ("picker/deliver", external),
            ("picker/capture-policy", json!({"app":"org.example.InventedEditor"})),
            ("picker/act", search()),
            ("settings/change", json!({"operation":"choose-file","file":file})),
        ] {
            let refused = engine.reply(method, params);
            assert_eq!(refused["error"]["data"]["code"], "usage", "{refused}");
        }
        assert_eq!(saved_files(), before);

        let ordinary = engine.call("library/open", open());
        assert_eq!(ordinary["libraries"][0]["file"].is_string(), saved_library);
        let closed = engine.reply("picker/practice", json!({"action":"type","query":"shannon"}));
        assert_eq!(closed["error"]["data"]["code"], "bad-input", "{closed}");
        engine.close();

        let mut reopened = PrivateEngine::start(&home);
        let opened = reopened.call("library/open", open());
        assert_eq!(opened["libraries"][0]["file"].is_string(), saved_library);
        if saved_library {
            let ordinary = reopened.call("picker/act", search());
            let preview = &ordinary["screen"]["preview"];
            let mut request = deliver(preview);
            request["delivery"] = json!("b".repeat(32));
            let grant = reopened.call("picker/deliver", request);
            assert_eq!(grant["text"], "(Vale, 2026)");
            assert_eq!(grant["plan"]["action"], "copy");
            write_frame(&mut reopened.input, &json!("written")).unwrap();
        }
        reopened.close();
    }
}

#[test]
fn a_project_is_made_and_changed_from_its_settings_page() {
    let home = Home::new();
    let bib = home.0.path().join("refs.bib");
    std::fs::write(&bib, "").unwrap();
    let mut engine = PrivateEngine::start(&home);
    let page = |engine: &mut PrivateEngine, target: Value| {
        let page = engine.call("settings/detail", json!({"target":target,"query":null}));
        page["groups"][0]["rows"].as_array().unwrap().clone()
    };
    let list = json!({"kind":"projects"});
    let atlas = json!({"kind":"project","name":"Atlas"});
    let name = |name: &str, existing: Value| json!({"operation":"name-project","existing":existing,"name":name});

    let empty = page(&mut engine, list.clone());
    assert_eq!(empty.len(), 1, "a project can be made: {empty:?}");
    assert_eq!(empty[0]["controls"][0]["kind"], "project-name");
    engine.call("settings/change", name(" Atlas ", Value::Null));
    let taken = engine.reply("settings/change", name("atlas", Value::Null));
    assert_eq!(taken["error"]["data"]["reason"], "project-name", "{taken}");
    let rows = page(&mut engine, list.clone());
    assert_eq!(rows[0]["controls"][0]["action"]["target"], atlas);

    let formats = page(&mut engine, json!({"kind":"project-format","name":"Atlas"}));
    let pandoc = formats.iter().find(|row| row["id"] == "pandoc").unwrap();
    engine.call("settings/change", pandoc["controls"][0]["action"]["request"].clone());
    assert_eq!(page(&mut engine, atlas.clone()).len(), 4, "nothing to add to yet");
    let file = json!({"operation":"set-project-file","name":"Atlas","file":bib});
    engine.call("settings/change", file);
    let rows = page(&mut engine, atlas.clone());
    let append = &rows[3]["controls"][0];
    assert_eq!(append["on"], true, "a chosen file takes the cited references: {rows:?}");
    engine.call("settings/change", append["action"]["request"].clone());
    let rows = page(&mut engine, atlas);
    assert_eq!(rows[1]["value"], pandoc["label"]);
    assert_eq!(rows[2]["value"], "refs.bib");
    assert_eq!(rows[3]["controls"][0]["on"], false);

    engine.call("settings/change", name("Quay", json!("Atlas")));
    let rows = page(&mut engine, json!({"kind":"project","name":"Quay"}));
    assert_eq!(rows[3]["controls"][0]["on"], false, "a new name changes nothing else");
    engine.call("settings/change", rows[4]["controls"][0]["action"]["request"].clone());
    assert_eq!(page(&mut engine, list).len(), 1);
    engine.close();
}

#[test]
fn the_default_key_format_is_saved_separately_from_the_document_style() {
    let home = Home::new();
    let file = home.library();
    let mut engine = PrivateEngine::start(&home);
    let key_format = |query| json!({"target":{"kind":"default-key-format"},"query":query});
    engine.call(
        "settings/change",
        json!({"operation":"set-default-format","format":"ieee"}),
    );
    let search = engine.call("settings/detail", key_format("typst"));
    let row = &search["groups"][0]["rows"][0];
    assert_eq!(row["id"], "typst");
    let request = row["controls"][0]["action"]["request"].clone();
    let changed = engine.call("settings/change", request);
    assert_eq!(changed["default_key_format"], "typst");
    assert_eq!(changed["default_format"], "ieee");
    let no_style = engine.call("settings/detail", key_format("chicago"));
    assert_eq!(no_style["groups"][0]["rows"][0]["id"], "empty");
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
    let saved = reopened.call("settings/detail", key_format("typst"));
    assert_eq!(saved["groups"][0]["rows"][0]["value"], "Selected");
    let reset = reopened.call(
        "settings/change",
        json!({"operation":"reset-row","row":"default-key-format"}),
    );
    assert!(reset["default_key_format"].is_null());
    assert_eq!(reset["default_format"], "ieee");
    reopened.close();
}

#[test]
fn settings_changes_reach_the_open_picker_and_practice() {
    let home = Home::new();
    let file = home.library();
    let mut engine = PrivateEngine::start(&home);
    let set = |key: &str, value: Value| json!({"operation":"set","key":key,"value":value});
    let size_actions = |state: &Value| {
        let actions = state["screen"]["actions"].as_array().unwrap();
        ["larger-text", "smaller-text", "reset-text-size"].map(|id| {
            actions
                .iter()
                .find(|action| action["id"] == id)
                .map(|action| action["enabled"].clone())
        })
    };
    engine.call("settings/change", json!({"operation":"choose-file","file":file}));
    engine.call("settings/change", set("text_size", json!("larger")));
    let ordinary = engine.call("library/open", json!({"language":"en-US"}));
    let practice = engine.call("picker/practice-open", json!({"language":"en-US"}));
    assert_eq!(size_actions(&practice["state"]), size_actions(&ordinary["state"]));
    assert_eq!(
        size_actions(&practice["state"])[0],
        Some(json!(false)),
        "Larger is already chosen"
    );

    // A row detail turned off reaches the rows already found.
    engine.call("library/open", json!({"language":"en-US"}));
    let search = json!({"intent":"type","query":"lantern"});
    let found = engine.call("picker/act", search.clone());
    let row = |state: &Value| state["screen"]["sections"][0]["rows"][0].clone();
    let before = row(&found);
    assert!(!before["bylines"].as_array().unwrap().is_empty());
    engine.call("settings/change", set("row_authors", json!(false)));
    // Inspect the open search before successful delivery clears it.
    let moved = engine.call("picker/act", json!({"intent":"move","step":0}));
    let after = row(&moved);
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["bylines"], json!([]));

    // The preview already shown still delivers.
    let shown = &found["screen"]["preview"];
    let grant = engine.call(
        "picker/deliver",
        json!({
            "ticket": shown["ticket"], "content_hash": shown["content_hash"],
            "intent":{"action":"copy"}, "delivery":"0123456789abcdef0123456789abcdee"
        }),
    );
    assert_eq!(grant["text"], shown["text"]);
    write_frame(&mut engine.input, &json!("written")).unwrap();
    let delivered = engine.call("picker/act", json!({"intent":"move","step":0}));
    assert_eq!(delivered["query"], "");

    engine.close();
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
fn picker_capture_and_delivery_use_the_native_destination() {
    use ibis_core::destination::{AppId, AppPaste, System};
    use ibis_engine::grants::Grants;
    use ibis_engine::settings::{Owner, SettingsError};

    let home = Home::new();
    let library = home.library();
    let system = ibis_engine::SYSTEM;
    let id = match system {
        System::Macos => "com.apple.TextEdit",
        System::Windows => "winword.exe",
        _ => "org.example.InventedEditor",
    };
    let app = AppId { system, id: id.into() };
    let identity = "1".repeat(64);
    let settings = home.config().join(PICKER_PROFILE).join("settings.json");
    let grants = Grants::beside(&settings);
    Owner::open(settings)
        .change(|saved| {
            saved.remember_app_output(&app, "apa".into());
            Ok::<_, SettingsError>(())
        })
        .unwrap();
    let mut engine = PrivateEngine::start(&home);
    for (choice, paste, delivery) in [
        (
            AppPaste::Paste,
            system != System::Linux,
            "0123456789abcdef0123456789abcdef",
        ),
        (AppPaste::CopyOnly, false, "fedcba9876543210fedcba9876543210"),
    ] {
        let choice = if system == System::Linux {
            AppPaste::CopyOnly
        } else {
            choice
        };
        choose_delivery(&grants, &app, choice, Some(&identity)).unwrap();
        let policy = engine.call("picker/capture-policy", json!({"app":id,"identity":identity}));
        // Linux leaves paste off until the person turns it on.
        assert_eq!(policy, json!({"enabled":system != System::Linux,"preference":choice}));
        let opening = engine.call(
            "library/open",
            json!({"app":id,"identity":identity,"file":library,"language":"en-US"}),
        );
        assert_eq!(opening["format_scope"]["from"], "app");
        report_paste_ready(&mut engine);
        let state = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
        let preview = &state["screen"]["preview"];
        let grant = engine.call(
            "picker/deliver",
            json!({
                "ticket":preview["ticket"],"content_hash":preview["content_hash"],
                "intent":{"action":"return","shown":"paste"},"delivery":delivery,
            }),
        );
        assert_eq!(grant["text"], "(Vale, 2026)");
        assert_eq!(grant["plan"]["action"] == "paste", paste, "{system:?}: {choice:?}");
        write_frame(&mut engine.input, &json!("written")).unwrap();
    }
    engine.close();
}

#[test]
fn a_private_picker_refuses_a_citation_from_an_edited_file() {
    for (filename, before, after, atomic) in [
        (
            "invented.bib",
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}",
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2027}}",
            false,
        ),
        (
            "invented.csljson",
            r#"[{"id":"lantern","type":"book","title":"Invented Lantern","author":[{"family":"Vale","given":"Ada"}],"issued":{"date-parts":[[2026]]}}]"#,
            r#"[{"id":"lantern","type":"book","title":"Invented Lantern","author":[{"family":"Vale","given":"Ada"}],"issued":{"date-parts":[[2027]]}}]"#,
            true,
        ),
    ] {
        let home = Home::new();
        let library = home.0.path().join(filename);
        std::fs::write(&library, before).unwrap();
        let mut engine = PrivateEngine::start(&home);
        let open = |reload| {
            json!({
                "file":library,"language":"en-US","reload":reload,
            })
        };
        let search = || json!({"intent":"type","query":"lantern"});
        let delivery = |preview: &Value| {
            json!({
                "ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"copy"},
                "delivery":"0123456789abcdef0123456789abcdef",
            })
        };

        engine.call("library/open", open(false));
        let clean = engine.call("picker/act", search());
        let mut first = delivery(&clean["screen"]["preview"]);
        first["delivery"] = json!("c".repeat(32));
        let result = engine.call("picker/deliver", first);
        assert_eq!(result["text"], "(Vale, 2026)");
        write_frame(&mut engine.input, &json!("written")).unwrap();

        engine.call("library/open", open(false));
        let old = engine.call("picker/act", search());
        assert_eq!(old["screen"]["preview"]["text"], "(Vale, 2026)");
        if atomic {
            let replacement = library.with_extension("new");
            std::fs::write(&replacement, after).unwrap();
            std::fs::rename(replacement, &library).unwrap();
        } else {
            std::fs::write(&library, after).unwrap();
        }
        let denied = engine.reply("picker/deliver", delivery(&old["screen"]["preview"]));
        assert!(
            denied["error"].is_object(),
            "{filename} granted a stale citation: {denied}"
        );

        let reloaded = engine.call("library/open", open(true));
        assert_eq!(reloaded["state"]["screen"]["notice"]["kind"], "remark");
        // The remark names the library as people know it, without its extension.
        let remark = ibis_engine::catalogue::unmarked(reloaded["state"]["screen"]["notice"]["text"].as_str().unwrap());
        let remark = remark.as_str();
        assert!(
            remark.contains("Reloaded invented") && !remark.contains(filename),
            "{remark}"
        );
        let fresh = engine.call("picker/act", search());
        assert_eq!(fresh["screen"]["preview"]["text"], "(Vale, 2027)");
        let denied = engine.reply("picker/deliver", delivery(&old["screen"]["preview"]));
        assert!(
            denied["error"].is_object(),
            "{filename} reauthorized the old ticket: {denied}"
        );
        let result = engine.call("picker/deliver", delivery(&fresh["screen"]["preview"]));
        assert_eq!(result["text"], "(Vale, 2027)");
        write_frame(&mut engine.input, &json!("written")).unwrap();
        if filename.ends_with(".csljson") {
            std::fs::write(&library, "invalid CSL JSON").unwrap();
            let degraded = engine.call("library/open", open(true));
            assert_eq!(degraded["libraries"][0]["condition"], "ready");
            let no_matches = engine.call("picker/act", json!({"intent":"type","query":"zzqxv"}));
            assert_eq!(picker_references(&no_matches).count(), 0);
            assert!(no_matches["screen"]["lookup_line"].is_string());
            assert!(no_matches["screen"]["preview"].is_null());
            assert_eq!(no_matches["screen"]["notice"]["kind"], "problem");
            assert_eq!(
                no_matches["screen"]["notice"]["status"]["cause"],
                "library-refresh-failed"
            );
        }
        std::fs::remove_file(&library).unwrap();
        let missing = engine.call("library/open", open(true));
        assert_eq!(missing["libraries"][0]["condition"], "missing");
        assert_ne!(missing["state"]["screen"]["notice"]["kind"], "remark");
        engine.close();
    }
}

/// One picker opening in a private engine: open, type, then deliver with
/// `delivery` and report the write as done.
#[cfg(any(target_os = "macos", windows))]
fn deliver_from_a_private_engine(home: &Home, library: &Path, delivery: &str, before_return: impl FnOnce()) -> Value {
    let mut engine = PrivateEngine::start(home);
    engine.call(
        "library/open",
        json!({"app":PASTE_TARGET,"file":library,"language":"en-US"}),
    );
    report_paste_ready(&mut engine);
    let state = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let preview = state["screen"]["preview"].clone();
    assert!(preview["ticket"].is_string(), "{state}");
    before_return();
    let reply = engine.reply(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],
            "intent":{"action":"return","shown":"paste"},"delivery":delivery
        }),
    );
    if reply.get("error").is_some() {
        engine.close();
        return reply;
    }
    let grant = reply["result"].clone();
    assert_eq!(grant["text"], preview["text"]);
    write_frame(&mut engine.input, &json!("written")).unwrap();
    engine.close();
    grant
}

#[cfg(target_os = "macos")]
const PASTE_TARGET: &str = "com.apple.TextEdit";
#[cfg(windows)]
const PASTE_TARGET: &str = "winword.exe";

/// The citation being built outlives the engine holding it: the next engine
/// takes it back when the shell reopens soon after, and a new opening, or a
/// delivery, leaves nothing behind.
#[test]
fn a_citation_being_built_survives_its_engine() {
    let home = Home::new();
    let library = home.library();
    let open = |resume: bool| json!({"app":null,"file":library,"language":"en-US","resume":resume});
    let added = |state: &Value| {
        state["citation"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["added"] == true)
            .count()
    };
    let mut first = PrivateEngine::start(&home);
    first.call("library/open", open(false));
    first.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let state = first.call("picker/act", json!({"intent":"add"}));
    assert_eq!(added(&state), 1, "{state}");
    first.call("picker/act", json!({"intent":"type","query":"imaginary"}));
    first.call("picker/act", json!({"intent":"dismiss"}));
    let reopened = first.call("library/open", open(false));
    assert_eq!(reopened["state"]["query"], "imaginary");
    assert_eq!(reopened["state"]["resumed"], "Where you left off, just now");
    assert_eq!(added(&reopened["state"]), 1, "{reopened}");
    first.close();

    // A reconnecting shell replays its opening, then opens again.
    let mut second = PrivateEngine::start(&home);
    let replayed = second.call("library/open", open(true));
    assert_eq!(added(&replayed["state"]), 1, "{replayed}");
    assert_eq!(replayed["state"]["query"], "", "the search stays in memory");
    assert_eq!(replayed["state"]["resumed"], Value::Null);
    let reopened = second.call("library/open", open(true));
    assert_eq!(added(&reopened["state"]), 1, "{reopened}");
    let preview = reopened["state"]["screen"]["preview"].clone();
    let grant = second.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],
            "intent":{"action":"copy"},"delivery":"abcdef0123456789abcdef0123456789"
        }),
    );
    assert_eq!(grant["text"], preview["text"]);
    write_frame(&mut second.input, &json!("written")).unwrap();
    second.close();

    let mut third = PrivateEngine::start(&home);
    let after = third.call("library/open", open(true));
    assert_eq!(added(&after["state"]), 0, "a delivered citation isn’t kept: {after}");
    third.close();
}

#[test]
fn picker_parity_over_the_daemon() {
    let home = Home::new();
    let library = home.0.path().join("invented.bib");
    std::fs::write(
        &library,
        format!("{LANTERN}{BRIDGE}").replace("year={2026}", "year={2026},doi={10.5555/invented}"),
    )
    .unwrap();
    let _daemon = Process(home.command().arg("daemon").spawn().unwrap());
    let _connection = home.connect(Path::new(IBIS));
    let start = || PrivateEngine::start_with_mode(&home, "__picker_daemon");
    let open = json!({"file":library,"language":"en-US","resume":true,"summoned":true});
    let mut picker = start();
    assert_eq!(picker.call("diagnostics/report", json!({}))["engine"], "daemon");
    let opened = picker.call("library/open", open.clone());
    let formats = opened["formats"].as_array().unwrap();
    let shares: Vec<_> = formats.iter().filter(|format| format["once_only"] == true).collect();
    assert!(shares.iter().all(|format| format["group"] == "Share references"));
    let ids: Vec<_> = shares.iter().map(|format| format["id"].as_str().unwrap()).collect();
    for id in ["doi-links", "reading-list", "bibtex"] {
        assert!(ids.contains(&id));
    }
    picker.call("picker/act", json!({"intent":"type","query":"lantern 12"}));
    picker.call("picker/act", json!({"intent":"add"}));
    let undone = picker.call("picker/act", json!({"intent":"undo"}));
    assert_eq!(undone["can_redo"], true);
    let redone = picker.call("picker/act", json!({"intent":"redo"}));
    assert_eq!(redone["citation"][0]["note"], "p. 12");
    assert_eq!(redone["can_redo"], false);
    let warm = picker.call("library/open", open.clone());
    assert_eq!(warm["state"]["citation"][0]["note"], "p. 12");
    picker.close();

    let mut picker = start();
    let cold = picker.call("library/open", open);
    let state = &cold["state"];
    assert_eq!(state["resumed"], "Where you left off, just now");
    assert_eq!(state["citation"][0]["note"], "p. 12");
    assert_eq!(state["query"], "");
    for (id, expected) in [
        ("doi-links", "https://doi.org/10.5555/invented"),
        ("reading-list", "Invented Lantern"),
        ("bibtex", "@book{lantern,"),
    ] {
        let alternate = picker.call("picker/format-preview", json!({"id":id,"revision":state["revision"]}));
        assert!(
            alternate["citation"]["text"]
                .as_str()
                .is_some_and(|text| text.contains(expected)),
            "{alternate}"
        );
    }
    let apa = picker.call("picker/act", json!({"intent":"use-format","id":"apa"}));
    let preview = &apa["screen"]["preview"];
    let bibliography = picker.call(
        "picker/deliver",
        json!({"ticket":preview["ticket"],"content_hash":preview["content_hash"],
        "intent":{"action":"copy-bibliography"},"delivery":"b".repeat(32)}),
    );
    assert_eq!(bibliography["text"], preview["entry"]["text"]);
    assert!(
        bibliography["text"]
            .as_str()
            .is_some_and(|text| text.contains("Invented Lantern"))
    );
    assert_eq!(bibliography["plan"]["action"], "copy");
    write_frame(&mut picker.input, &json!("written")).unwrap();
    picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let state = picker.call("picker/act", json!({"intent":"use-format","id":"doi-links"}));
    assert_eq!(state["screen"]["delivery_plan"]["title"], "Copy References");
    let preview = &state["screen"]["preview"];
    let grant = picker.call(
        "picker/deliver",
        json!({"ticket":preview["ticket"],"content_hash":preview["content_hash"],
        "intent":{"action":"return","shown":"paste"},"delivery":"abcdef0123456789abcdef0123456789"}),
    );
    assert_eq!(grant["text"], "https://doi.org/10.5555/invented");
    assert_eq!(grant["plan"]["action"], "copy");
    write_frame(&mut picker.input, &json!("written")).unwrap();
    let next = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    assert_eq!(next["format"], cold["format_scope"]["format"]);
    picker.close();
}

#[test]
fn an_unavailable_library_does_not_discard_a_saved_picker_draft_on_retry() {
    let home = Home::new();
    let library = home.library();
    let open = json!({"file":library,"language":"en-US","resume":true,"summoned":true});
    let mut picker = PrivateEngine::start(&home);
    picker.call("library/open", open.clone());
    picker.call("picker/act", json!({"intent":"type","query":"lantern 12"}));
    picker.call("picker/act", json!({"intent":"add"}));
    picker.close();

    let moved = library.with_extension("unavailable");
    std::fs::rename(&library, &moved).unwrap();
    let mut picker = PrivateEngine::start(&home);
    let unavailable = picker.call("library/open", open.clone());
    assert_eq!(unavailable["libraries"][0]["condition"], "missing");
    std::fs::rename(&moved, &library).unwrap();
    let restored = picker.call("library/open", open);
    assert_eq!(restored["state"]["citation"][0]["added"], true);
    assert_eq!(restored["state"]["citation"][0]["note"], "p. 12");
    picker.close();
}

#[test]
fn a_citation_that_could_not_be_saved_is_saved_at_the_next_turn() {
    let home = Home::new();
    let library = home.library();
    let draft = home.config().join(PICKER_PROFILE).join("picker-draft.json");
    let mut picker = PrivateEngine::start(&home);
    picker.call(
        "library/open",
        json!({"file":library,"language":"en-US","resume":true,"summoned":true}),
    );
    std::fs::create_dir_all(draft.join("in-the-way")).unwrap();
    picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    picker.call("picker/act", json!({"intent":"add"}));
    std::fs::remove_dir_all(&draft).unwrap();
    picker.call("picker/act", json!({"intent":"refresh-notice"}));
    assert!(draft.is_file());
    picker.close();
}

#[test]
fn word_pane_drafts_stay_in_their_own_sessions() {
    let home = Home::new();
    let library = home.library();
    let open = json!({"file":library,"language":"en-US","resume":true});
    let mut desktop = PrivateEngine::start(&home);
    desktop.call("library/open", open.clone());
    desktop.call("picker/act", json!({"intent":"type","query":"lantern 12"}));
    desktop.call("picker/act", json!({"intent":"add"}));
    desktop.close();

    let path = home.config().join(PICKER_PROFILE).join("picker-draft.json");
    let saved = std::fs::read(&path).unwrap();
    let mut pane_open = open.clone();
    pane_open["presentation"] = json!({"word_pane":true});
    let mut cite = PrivateEngine::start(&home);
    let initial = cite.call("library/open", pane_open.clone());
    assert!(
        initial["state"]["citation"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["added"] == false)
    );
    cite.call("picker/act", json!({"intent":"type","query":"lantern 27"}));
    cite.call("picker/act", json!({"intent":"add"}));
    let warm = cite.call("library/open", pane_open.clone());
    assert_eq!(warm["state"]["citation"][0]["note"], "p. 27");

    let mut swap = PrivateEngine::start(&home);
    pane_open["resume"] = json!(false);
    let initial = swap.call("library/open", pane_open);
    assert!(
        initial["state"]["citation"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["added"] == false)
    );
    swap.call("picker/act", json!({"intent":"type","query":"lantern 31"}));
    swap.call("picker/act", json!({"intent":"add"}));
    swap.call("picker/act", json!({"intent":"start-over"}));
    swap.close();
    cite.close();
    assert_eq!(std::fs::read(path).unwrap(), saved);

    let mut desktop = PrivateEngine::start(&home);
    let restored = desktop.call("library/open", open);
    assert_eq!(restored["state"]["citation"][0]["note"], "p. 12");
    desktop.close();
}

#[test]
fn picker_fresh_resume_requires_recent_citations_and_an_unexpired_draft() {
    for expired in [false, true] {
        let home = Home::new();
        let library = home.library();
        let open = json!({"file":library,"language":"en-US","resume":true,"summoned":true});
        let settings = home.config().join(PICKER_PROFILE).join("settings.json");
        let path = settings.with_file_name("picker-draft.json");
        let mut picker = PrivateEngine::start(&home);
        picker.call("library/open", open.clone());
        picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
        picker.call("picker/act", json!({"intent":"add"}));
        picker.close();
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        if expired {
            saved["drafts"][0]["at_ms"] = json!(1);
            std::fs::write(&path, saved.to_string()).unwrap();
        } else {
            std::fs::write(&settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
        }
        let mut picker = PrivateEngine::start(&home);
        let fresh = picker.call("library/open", open);
        assert!(fresh["state"]["resumed"].is_null(), "{fresh}");
        assert!(
            fresh["state"]["citation"]
                .as_array()
                .unwrap()
                .iter()
                .all(|entry| entry["added"] == false)
        );
        picker.close();
    }
}

fn report_paste_ready(engine: &mut PrivateEngine) {
    engine.call(
        "picker/act",
        json!({"intent":"presentation","presentation":{"paste_ready":true}}),
    );
}

/// A Return pastes at most once whichever engine answers it. A shell that lost
/// the reply and asks again of another engine, as after a crash or with no
/// daemon, gets a typed refusal, even for a copy.
#[test]
#[cfg(any(target_os = "macos", windows))]
fn a_delivery_asked_for_again_of_another_engine_never_pastes_twice() {
    let home = Home::new();
    let library = home.library();
    let once = "0123456789abcdef0123456789abcdef";
    assert_eq!(
        deliver_from_a_private_engine(&home, &library, once, || {})["plan"]["action"],
        "paste"
    );
    assert_eq!(
        deliver_from_a_private_engine(&home, &library, once, || {})["error"]["data"]["code"],
        "already-delivered"
    );
    let next = "fedcba9876543210fedcba9876543210";
    assert_eq!(
        deliver_from_a_private_engine(&home, &library, next, || {})["plan"]["action"],
        "paste"
    );
}

#[test]
#[cfg(any(target_os = "macos", windows))]
fn app_delivery_settings_change_the_plan_and_forget_the_rule() {
    let home = Home::new();
    let library = home.library();
    // Start unlisted with a captured program identity. Learning the app does
    // not approve it, and Settings never sees the binding.
    let app = if cfg!(windows) {
        "invented-writer.exe"
    } else {
        "org.example.invented-writer"
    };
    let name = "Invented Drafting";
    let identity = "1".repeat(64);
    let mut engine = PrivateEngine::start(&home);
    let open = |engine: &mut PrivateEngine| {
        engine.call(
            "library/open",
            json!({
                "app":app, "file":library, "identity":identity, "language":"en-US",
                "presentation":{"paste_ready":true,"target_name":name}
            }),
        );
        engine.call("picker/act", json!({"intent":"type","query":"lantern"}))
    };
    let edit = |engine: &mut PrivateEngine, choice: Value| {
        engine.call(
            "settings/change",
            json!({"operation":"set-app-delivery","app":app,"choice":choice}),
        )
    };
    let deliver = |engine: &mut PrivateEngine, state: &Value| {
        let preview = &state["screen"]["preview"];
        let shown = &state["screen"]["delivery_plan"];
        let grant = engine.call(
            "picker/deliver",
            json!({
                "ticket":preview["ticket"],"content_hash":preview["content_hash"],
                "intent":{"action":"return","shown":shown["action"],"shown_reason":shown["reason"]},
                "delivery":format!("{:032x}", engine.next)
            }),
        );
        assert_eq!(grant["text"], preview["text"]);
        write_frame(&mut engine.input, &json!("written")).unwrap();
        grant
    };
    let first = open(&mut engine);
    assert_eq!(first["screen"]["delivery_plan"]["action"], "paste");
    deliver(&mut engine, &first);
    let learned = engine.call("settings/read", json!({"operation":"read"}));
    assert_eq!(
        learned["app_deliveries"],
        json!([{
            "app":app,"name":name,"choice":"copy-only","can_paste":true
        }])
    );

    assert_eq!(
        edit(&mut engine, json!("paste"))["app_deliveries"][0]["choice"],
        "paste"
    );
    let about_to_paste = open(&mut engine);
    assert_eq!(about_to_paste["screen"]["delivery_plan"]["action"], "paste");
    edit(&mut engine, json!("copy-only"));
    let copied = deliver(&mut engine, &about_to_paste);
    assert_eq!(copied["plan"]["reason"], "copy-only");
    let about_to_copy = open(&mut engine);
    assert_eq!(about_to_copy["screen"]["delivery_plan"]["action"], "copy");
    edit(&mut engine, json!("paste"));
    assert_eq!(deliver(&mut engine, &about_to_copy)["plan"]["action"], "copy");

    assert_eq!(edit(&mut engine, Value::Null)["app_deliveries"], json!([]));
    assert_eq!(open(&mut engine)["screen"]["delivery_plan"]["action"], "paste");
    engine.close();
}

#[test]
#[cfg(any(target_os = "macos", windows))]
fn first_run_paste_holds_app_policy_until_the_native_acknowledgement() {
    use ibis_core::destination::{AppId, AppPaste};
    use ibis_engine::grants::Grants;

    let home = Home::new();
    let library = home.library();
    let profile = home.config().join(PICKER_PROFILE);
    let settings = profile.join("settings.json");
    let app = AppId {
        system: ibis_engine::SYSTEM,
        id: PASTE_TARGET.into(),
    };
    let grants = Grants::beside(&settings);
    let mut engine = PrivateEngine::start(&home);
    engine.call("library/open", json!({"app":app.id,"file":library,"language":"en-US"}));
    report_paste_ready(&mut engine);
    let state = engine.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let preview = &state["screen"]["preview"];
    let grant = engine.call(
        "picker/deliver",
        json!({
            "ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"return","shown":"paste"},
            "delivery":"00000000000000000000000000000001"
        }),
    );
    assert_eq!(grant["plan"]["action"], "paste");
    assert_eq!(grants.paste_for(&app, None), Ok(None));
    assert!(
        !profile.join("apps.json.lock").exists(),
        "an unopened grants store is still fresh"
    );
    let competing = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(profile.join("apps.json.delivery.lock"))
        .unwrap();
    assert!(matches!(competing.try_lock(), Err(std::fs::TryLockError::WouldBlock)));

    let (started, running) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        started.send(()).unwrap();
        choose_delivery(&grants, &app, AppPaste::CopyOnly, None).unwrap();
    });
    running
        .recv_timeout(READINESS_TIMEOUT)
        .expect("the app grants writer should signal startup");
    assert!(
        !writer.is_finished(),
        "the writer can’t commit ahead of the native effect"
    );
    write_frame(&mut engine.input, &json!("written")).unwrap();
    writer.join().unwrap();
    engine.close();
}

#[test]
fn each_installation_keeps_its_own_engine_and_an_update_in_place_shares_one() {
    let home = Home::new();
    let config = home.config();
    let at = |program: &Path| Endpoint::namespace(&config, &Endpoint::installation(program));
    let here = at(Path::new(IBIS));
    assert_eq!(here.len(), 16, "a short name keeps socket paths and pipe names valid");
    // Another build in the same folder is an update in place: the same engine.
    assert_eq!(here, at(&Path::new(IBIS).with_file_name("ibis-updated")));
    // Another installation gets its own engine over the same files.
    let elsewhere = home.0.path().join("Other Ibis.app/Contents/MacOS/ibis");
    assert_ne!(here, at(&elsewhere));
    assert_ne!(
        here,
        Endpoint::namespace(
            &home.0.path().join("isolated"),
            &Endpoint::installation(Path::new(IBIS))
        )
    );
}

/// Settings refuses a file that is not a library with a reason the shell can word.
#[test]
fn choosing_a_file_that_is_not_a_library_says_why() {
    let home = Home::new();
    let mut engine = PrivateEngine::start(&home);
    let cases: [(&str, &[u8]); 3] = [
        ("notes.txt", b"just some invented words\n"),
        ("data.json", b"{\"not\":\"csl\"}"),
        ("picture.png", &[0x89, 0x50, 0x4e, 0x47, 0, 0, 0xff, 0xfe]),
    ];
    for (name, bytes) in cases {
        let file = home.0.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        let reply = engine.reply("settings/change", json!({"operation":"choose-file","file":file}));
        let error = &reply["error"]["data"];
        assert_eq!(error["reason"], "unknown-format", "{name}: {reply}");
        assert!(
            error["text"]
                .as_str()
                .is_some_and(|text| text.contains("Choose another file")),
            "{name}: {reply}"
        );
    }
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
        let job = reader.call(method, params)["job"].as_u64().unwrap();
        loop {
            let notice = read_response_frame(&mut reader.output).unwrap().unwrap();
            let event = &notice["params"]["event"];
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
            let batch = run("preview/find", json!({"doc":doc,"query":query}));
            assert!(batch["notice"].is_null());
            let last = run(
                "preview/find",
                json!({"doc":doc,"query":query,"from":batch["searched_pages"]}),
            );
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

#[cfg(unix)]
#[test]
fn a_pdf_picked_through_a_link_is_the_real_file() {
    let home = Home::new();
    let _library = home.library();
    let real = home.0.path().canonicalize().unwrap().join("invented.pdf");
    std::fs::write(&real, "%PDF-invented").unwrap();
    let link = real.with_file_name("link.pdf");
    std::os::unix::fs::symlink("invented.pdf", &link).unwrap();
    let mut reader = PrivateEngine::start(&home);
    reader.call("changes/subscribe", json!({}));
    let mut error = |path: &std::path::Path| {
        shell_turn(
            &mut reader,
            "preview/open",
            json!({"target":{"kind":"file","path":path}}),
        );
        let answer = read_response_frame(&mut reader.output).unwrap().unwrap();
        answer["params"]["event"]["reply"]["message"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let opened = error(&real);
    assert_eq!(error(&link), opened);
    std::fs::remove_file(&real).unwrap();
    assert_ne!(error(&link), opened);
    reader.close();
}

/// The picker keeps the library it read until it opens again.
#[test]
fn the_reader_knows_a_reference_that_was_added_while_the_picker_was_open() {
    let home = Home::new();
    let library = home.library();
    let mut engine = intake_engine(&home, &library);
    let mut frames = shell_turn(&mut engine, "changes/subscribe", json!({}));
    let mut picker = PrivateEngine::start(&home);
    picker.call("library/open", json!({"language":"en-US"}));
    picker.call("changes/subscribe", json!({}));
    let review = intake_job(
        &mut engine,
        &mut frames,
        read_intake(json!([]), "@book{reed,title={Invented Reed}}"),
    );
    let item = intake_job(&mut engine, &mut frames, save_ticked(&review))["items"][0].clone();
    assert!(item.is_object(), "{item}");
    let open = |picker: &mut PrivateEngine| {
        let open = json!({"target":{"kind":"item","item":{"by":"id","value":item}}});
        let job = picker.call("preview/open", open)["job"].clone();
        loop {
            let notice = read_response_frame(&mut picker.output).unwrap().unwrap();
            if notice["params"]["event"]["job"] == job {
                break notice["params"]["event"]["reply"].clone();
            }
        }
    };
    let answer = open(&mut picker);
    assert_eq!(answer["no_pdf"], true, "{answer}");
    // Opened again, the picker has the reference. Then the file names a PDF for it.
    picker.call("library/open", json!({"language":"en-US"}));
    assert_eq!(open(&mut picker)["no_pdf"], true);
    let bytes = ibis_sources::pdf::invented::invented_pdf_with_details(&["Invented"], &[("Title", "Reed")], None);
    std::fs::write(home.0.path().join("reed.pdf"), bytes).unwrap();
    let text = std::fs::read_to_string(&library).unwrap();
    let named = text.replace("@book{reed,", "@book{reed, file={reed.pdf},");
    assert_ne!(named, text);
    std::fs::write(&library, named).unwrap();
    // The system reports the changed file a moment later, longer on a busy computer.
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while open(&mut picker)["no_pdf"] == true {
        assert!(
            std::time::Instant::now() < until,
            "The picker never noticed the PDF the file names"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    picker.close();
    engine.close();
}

#[test]
fn managed_project_append_uses_the_app_switch_and_native_confirmation() {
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
    let named = json!({"operation":"name-project","existing":null,"name":"Invented project"});
    shell.call("settings/change", named);
    let chosen = json!({"operation":"set-project-file","name":"Invented project","file":picked});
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
    let propose = || ask("project_append", json!({"ref":"lantern","project":"Invented project"}));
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
    let receipt = shell.call("write/lookup", json!({"operation":id}));
    assert_eq!(receipt["outcome"]["target"], "project");
    assert_eq!(receipt["outcome"]["undo"], id);
    let added = std::fs::read_to_string(&destination).unwrap();
    assert!(
        added.contains("@book{lantern,") && added.contains("Added by AI"),
        "{added}"
    );
    let status = shell.call("system/action", read.clone());
    assert_eq!(status["state"]["unreviewed"][0]["id"], id);
    assert_eq!(status["state"]["receipt"]["id"], id);
    assert_eq!(
        shell.call("system/reference-change", decide("remove"))["completed"],
        true
    );
    assert_eq!(shell.call("system/action", read)["state"]["unreviewed"], json!([]));
    assert_eq!(
        shell.call("write/lookup", json!({"operation":id}))["outcome"]["status"],
        "undone"
    );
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
        let page = shell.call("settings/detail", json!({"target":{"kind":"assistant","id":"cursor"}}));
        let rows: Vec<Value> = page["groups"]
            .as_array()
            .unwrap_or_else(|| panic!("{page}"))
            .iter()
            .flat_map(|group| group["rows"].as_array().unwrap().clone())
            .collect();
        rows
    };
    // Send the change a row's own control holds, as every shell does.
    let press = |shell: &mut PrivateEngine, action: &Value| {
        assert_eq!(action["kind"], "change", "{action}");
        shell.call("settings/change", action["request"].clone());
    };
    let toggle = |rows: &[Value]| {
        let row = rows.iter().find(|row| row["id"] == "highlights").unwrap();
        row["controls"][0].clone()
    };

    let rows = page(&mut shell);
    let files = rows.iter().find(|row| row["label"] == "Read files").unwrap();
    let remember = files["controls"][0]["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["id"] == "remember")
        .unwrap();
    press(&mut shell, &remember["action"]);
    let read = tool("attachments");
    assert_eq!(read["isError"], false, "{read}");
    let rows = page(&mut shell);
    assert_eq!(toggle(&rows)["on"], false);
    assert!(!listed());
    let refused = tool("highlights");
    assert_eq!(
        refused["structuredContent"]["error"]["code"], "invalid-highlights",
        "{refused}"
    );

    press(&mut shell, &toggle(&rows)["action"]);
    let rows = page(&mut shell);
    assert_eq!(toggle(&rows)["on"], true);
    assert!(listed());
    let read = tool("highlights");
    assert_eq!(read["structuredContent"]["total"], 0, "{read}");

    press(&mut shell, &toggle(&rows)["action"]);
    assert!(!listed() && tool("highlights")["isError"] == true);
    assert_eq!(tool("attachments")["isError"], false);
    shell.close();
}

#[test]
fn each_connection_speaks_the_language_its_shell_names() {
    let home = Home::new();
    let services = json!({"target":{"kind":"online-services"}});
    let mut chinese = PrivateEngine::start(&home);
    assert_eq!(
        chinese.call("picker/hello", json!({"language":"zh-Hans"}))["language"],
        "zh-Hans"
    );
    let page = chinese.call("settings/detail", services.clone());
    assert_eq!(page["groups"][0]["rows"][0]["label"], "Crossref 和 DataCite");
    // The greeting holds: a shell that asks for another language is refused,
    // in the language it greeted with, and its later turns stay Chinese.
    for (method, params) in [
        ("picker/hello", json!({"language":"ar"})),
        ("picker/practice-open", json!({"language":"ar"})),
    ] {
        let refused = chinese.reply(method, params);
        assert!(refused["error"].is_object(), "{method}: {refused}");
    }
    let page = chinese.call("settings/detail", services.clone());
    assert_eq!(page["groups"][0]["rows"][0]["label"], "Crossref 和 DataCite");
    let mut english = PrivateEngine::start(&home);
    let page = english.call("settings/detail", services);
    assert_eq!(page["groups"][0]["rows"][0]["label"], "Crossref and DataCite");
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
        ibis_engine::catalogue::say(ibis_core::contract::Language::Spanish, "settings-obsidian-failed", &[])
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
    status["version"].as_str().unwrap().to_owned()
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

/// An engine opened over a Writer whose stand-in runs `taking`, with `$taken`
/// as the file that marks a citation as taken, as the add-on does.
#[cfg(target_os = "linux")]
fn engine_over_writer(home: &Home, settings: &str, taking: &str) -> (PrivateEngine, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let own = home.config().join(PICKER_PROFILE);
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("settings.json"), settings).unwrap();
    let profile = home.0.path().join("writer");
    unpack_writer_addon(&profile, &writer_addon_version(home));
    register_writer_addon(&profile, false);
    let program = home.0.path().join("invented-soffice");
    let warmed = home.0.path().join("warmed");
    let requests = own.join("libreoffice");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in *'insert()'*) touch '{}'; exit;; esac\ntoken=${{1#*insert\\(}}\ntaken='{}'/${{token%%,*}}.taken\n{taking}\n",
        warmed.display(),
        requests.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut picker = PrivateEngine::spawn(
        home.command()
            .env("IBIS_LIBREOFFICE_PROFILE", &profile)
            .env("IBIS_LIBREOFFICE_PROGRAM", &program)
            .arg("__picker_stdio"),
    );
    picker.call(
        "library/open",
        json!({
            "app":"soffice.bin", "file":home.library(), "language":"en-US",
            "presentation":{"copy":"paste-unavailable","paste_ready":false}
        }),
    );
    (picker, requests, warmed)
}

#[cfg(target_os = "linux")]
fn writer_request(screen: &Value, shown: &str, delivery: &str) -> Value {
    json!({
        "ticket":screen["preview"]["ticket"], "content_hash":screen["preview"]["content_hash"],
        "intent":{"action":"return","shown":shown}, "refusal":"paste-unavailable", "delivery":delivery
    })
}

#[cfg(target_os = "linux")]
fn deliver_to_writer(picker: &mut PrivateEngine, request: Value) -> Option<Value> {
    let first = picker.reply("picker/deliver", request);
    if first["result"]["authorize_send"] != true {
        return Some(first);
    }
    write_frame(&mut picker.input, &json!("held")).unwrap();
    let reply = read_response_frame(&mut picker.output).unwrap()?;
    assert_eq!(reply["id"], first["id"], "{reply}");
    Some(reply)
}

/// Writer has the citation and the engine is gone: the next one can say that
/// nobody knows, so no app offers to cite again.
#[cfg(target_os = "linux")]
#[test]
fn an_engine_lost_while_writer_takes_a_citation_leaves_the_doubt_on_record() {
    let home = Home::new();
    // The engine started the stand-in, so it is the parent.
    let (mut picker, ..) = engine_over_writer(&home, "{}", ": > \"$taken\"; kill -9 $PPID");
    picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
    let state = picker.call("picker/act", json!({"intent":"add"}));
    let draft = home.config().join(PICKER_PROFILE).join("picker-draft.json");
    assert!(draft.is_file());
    let delivery = "0123456789abcdef0123456789abcdef";
    let request = writer_request(&state["screen"], "paste", delivery);
    assert_eq!(deliver_to_writer(&mut picker, request), None);
    assert!(!picker.child.wait().unwrap().success());
    let mut next = PrivateEngine::start(&home);
    let found = next.call("write/lookup", json!({"operation":delivery,"session":null}));
    assert_eq!(found["receipt"]["effect"]["uncertainty"], "no-answer", "{found}");
    assert_eq!(found["receipt"]["say_outside"], true, "{found}");
    // The collected citation is not offered again, which would cite it twice.
    let opened = next.call(
        "library/open",
        json!({"file":home.library(),"language":"en-US","resume":true}),
    );
    assert_eq!(opened["state"]["citation"], json!([]), "{opened}");
    next.close();
}

/// Writer's add-on inserts the citation itself, so a desktop that has not let
/// Ibis send keys still gets a live citation, not a copy.
#[cfg(target_os = "linux")]
#[test]
fn writer_takes_a_citation_without_permission_to_paste() {
    for (settings, taking, shown, sent) in [
        ("{}", ": > \"$taken\"", "paste", true),
        // A busy computer: Writer takes three seconds.
        ("{}", "sleep 3; : > \"$taken\"", "paste", true),
        // Someone who turned paste off keeps a copy.
        (r#"{"paste":false}"#, ": > \"$taken\"", "copy", false),
        // Plain-text citations are pasted, never inserted as fields.
        (r#"{"word_fields":false}"#, ": > \"$taken\"", "copy", false),
    ] {
        let home = Home::new();
        let (mut picker, requests, warmed) = engine_over_writer(&home, settings, taking);
        let state = picker.call("picker/act", json!({"intent":"type","query":"lantern"}));
        let screen = &state["screen"];
        assert_eq!(screen["delivery_plan"]["action"], shown, "{settings}");
        assert_eq!(
            screen["delivery_plan"]["title"] == "Paste into \u{2068}LibreOffice\u{2069}",
            shown == "paste",
            "{settings}"
        );
        let request = writer_request(screen, shown, "0123456789abcdef0123456789abcdef");
        let reply = deliver_to_writer(&mut picker, request).unwrap();
        let grant = &reply["result"];
        assert_eq!(
            grant["destination_send"].is_string(),
            sent,
            "{settings} {taking}: {grant}"
        );
        // Ibis never asks this desktop to send keys.
        assert_eq!(grant["plan"]["action"], "copy", "{grant}");
        write_frame(&mut picker.input, &json!("written")).unwrap();
        // What Ibis took back is gone. What Writer took is Writer's to remove.
        let waiting = std::fs::read_dir(&requests).into_iter().flatten().flatten();
        assert_eq!(
            waiting
                .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "json"))
                .count(),
            usize::from(sent),
            "{settings} {taking}"
        );
        // Opening over Writer loads the add-on ahead of Return, unless paste is off.
        assert_eq!(warmed.exists(), settings != r#"{"paste":false}"#, "{settings}");
        picker.close();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn stopping_before_writer_takes_a_citation_keeps_it_for_another_try() {
    let home = Home::new();
    let (mut picker, requests, _) = engine_over_writer(&home, "{}", ": > \"$taken\"");
    picker.call("picker/act", json!({"intent":"type","query":"lantern p. 4"}));
    let state = picker.call("picker/act", json!({"intent":"add"}));
    let request = writer_request(&state["screen"], "paste", &"a".repeat(32));
    let grant = picker.call("picker/deliver", request);
    assert_eq!(grant["authorize_send"], true, "{grant}");
    write_frame(&mut picker.input, &json!("stopped")).unwrap();

    let kept = picker.call("picker/format", json!({}));
    assert!(std::fs::read_dir(&requests).unwrap().next().is_none());
    assert_eq!(kept["citation"][0]["row"]["title"], "Invented Lantern");
    assert_eq!(kept["citation"][0]["note"], "p. 4");
    let retry = writer_request(&kept["screen"], "paste", &"b".repeat(32));
    let reply = deliver_to_writer(&mut picker, retry).unwrap();
    assert_eq!(reply["result"]["destination_send"], "unconfirmed", "{reply}");
    write_frame(&mut picker.input, &json!("written")).unwrap();
    picker.close();
}

/// The button promised an editable citation. When Writer never takes it, nothing goes
/// in: not into the document, not onto the clipboard, and the picker keeps it.
#[cfg(target_os = "linux")]
#[test]
fn a_silent_writer_leaves_the_citation_in_the_picker_to_try_again() {
    let home = Home::new();
    let answers = home.0.path().join("answers");
    let taking = format!("[ -e '{}' ] && : > \"$taken\"", answers.display());
    let (mut picker, requests, _) = engine_over_writer(&home, "{}", &taking);
    picker.call("picker/act", json!({"intent":"type","query":"lantern p. 4"}));
    let state = picker.call("picker/act", json!({"intent":"add"}));
    let cited = |state: &Value| {
        let entry = &state["citation"][0];
        json!([entry["row"]["title"], entry["note"], entry["added"]])
    };
    let citation = cited(&state);
    assert_eq!(citation, json!(["Invented Lantern", "p. 4", true]));
    // The setting went off after the button was drawn: no plain text either.
    let settings = home.config().join(PICKER_PROFILE).join("settings.json");
    let before = std::fs::read(&settings).unwrap();
    std::fs::write(&settings, r#"{"word_fields":false}"#).unwrap();
    // Even with the button drawn anew since, the press on the old one counts.
    let redrawn = picker.call("picker/format", json!({}));
    assert_ne!(redrawn["revision"], state["revision"]);
    let pressed = picker.call(
        "picker/act",
        json!({"intent":"enter","press":1,"shown":state["revision"],"run_action":true}),
    );
    let mut request = writer_request(&pressed["screen"], "paste", &"c".repeat(32));
    request["intent"] = pressed["deliver"]["intent"].clone();
    request["refusal"] = Value::Null;
    let stale = picker.reply("picker/deliver", request);
    assert!(stale["error"].is_object(), "{stale}");
    std::fs::write(&settings, before).unwrap();
    let state = picker.call("picker/format", json!({}));
    let request = writer_request(&state["screen"], "paste", &"a".repeat(32));
    let refused = deliver_to_writer(&mut picker, request).unwrap();
    assert_eq!(refused["error"]["data"]["reason"], "not-taken", "{refused}");
    let waiting = std::fs::read_dir(&requests).into_iter().flatten().flatten();
    assert_eq!(
        waiting
            .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "json"))
            .count(),
        0,
        "Writer can't take it any more"
    );
    let kept = picker.call("picker/format", json!({}));
    assert_eq!(cited(&kept), citation);
    let notice = &kept["screen"]["notice"];
    // The app's name keeps its own direction, between two marks nobody sees.
    let said = notice["text"].as_str().unwrap().replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(
        said,
        "Not inserted. LibreOffice didn’t answer. The citation is still in the picker."
    );
    assert_eq!(notice["action_label"], "Try Again");
    assert_eq!(notice["command"], "deliver");
    std::fs::write(&answers, "").unwrap();
    let retry = writer_request(&kept["screen"], "paste", &"b".repeat(32));
    let reply = deliver_to_writer(&mut picker, retry).unwrap();
    assert_eq!(reply["result"]["destination_send"], "unconfirmed", "{reply}");
    write_frame(&mut picker.input, &json!("written")).unwrap();
    picker.close();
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
        engine.call("settings/change", json!({"operation":"import-style","file":file}));
        let page = engine.call(
            "settings/detail",
            json!({"target":{"kind":"pinned-styles"},"query":title}),
        );
        let style = page["groups"][0]["rows"][0]["id"].as_str().unwrap();
        engine.call(
            "settings/change",
            json!({"operation":"set-default-format","format":style}),
        );
        engine.call("library/open", json!({"file":home.library(),"language":"en-US"}));
        let query = json!({"intent":"type","query":"lantern"});
        let shown = engine.call("picker/act", query.clone());
        assert_eq!(shown["screen"]["preview"]["text"], "Lab: Invented Lantern");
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
        let lost = engine.call("picker/act", query);
        assert_eq!(lost["screen"]["format_name"], "Style missing");
        assert!(
            lost["screen"]["notice"]["text"]
                .as_str()
                .unwrap()
                .contains("Settings › Citing")
        );
        assert!(lost["screen"]["preview"].is_null());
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

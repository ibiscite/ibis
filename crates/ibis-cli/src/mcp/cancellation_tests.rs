use super::*;
use std::sync::mpsc;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(2);

struct Input {
    receiver: mpsc::Receiver<Vec<u8>>,
    current: io::Cursor<Vec<u8>>,
}
impl Input {
    fn new(receiver: mpsc::Receiver<Vec<u8>>) -> Self {
        Self {
            receiver,
            current: io::Cursor::new(Vec::new()),
        }
    }
}
impl Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.current.read(buffer)?;
        if read != 0 {
            return Ok(read);
        }
        match self.receiver.recv_timeout(Duration::from_secs(5)) {
            Ok(bytes) => {
                self.current = io::Cursor::new(bytes);
                self.current.read(buffer)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(0),
            Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "synthetic client stalled")),
        }
    }
}

struct Output(mpsc::Sender<Value>);
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.send(serde_json::from_slice(bytes).unwrap()).unwrap();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn finishing_search_does_not_discover_a_projects_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let bib = dir.path().join("project.bib");
    let mut session = Session::default().with_formats(path.clone());
    session
        .search
        .set(Box::new(SearchAccess {
            before: settings::Settings::default(),
            libraries: Default::default(),
        }))
        .unwrap();
    std::fs::write(
        &path,
        json!({"schema_version":2,"writings":[{"name":"Atlas","format":"pandoc","bibliography":bib}]}).to_string(),
    )
    .unwrap();
    assert!(session.finish_search(&Engine::new().unwrap(), &mut json!({})));
    // A failed lookup would cache the missing path before the file arrives.
    std::fs::write(&bib, "").unwrap();
    assert!(settings::load(&path).cites().unwrap().device.writings[0].followed);
}

#[test]
fn search_rechecks_all_grants_at_the_writer_even_on_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let engine = Engine::new().unwrap().without_file_watches();
    let mut libraries = Vec::new();
    for key in ["atlas", "birds"] {
        let bib = dir.path().join(format!("{key}.bib"));
        std::fs::write(&bib, format!("@book{{{key},title={{An atlas}}}}")).unwrap();
        libraries.push(engine.open_file_id(&bib, &Cancellation::default()).unwrap());
    }
    let grant = |ids: &[ibis_core::contract::LibraryId]| {
        std::fs::write(&path, json!({"schema_version":2,"attachment_text":ids}).to_string()).unwrap();
    };
    grant(&libraries);
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"search","arguments":{"query":"quartz"},
        "_meta":{VERSION_KEY:PROTOCOL_VERSION, CAPABILITIES_KEY:{}}
    }})
    .to_string();
    let (output, replies) = mpsc::channel();
    serve_with(
        &engine,
        Session::default()
            .with_formats(path.clone())
            .with_settings_client(Some("codex")),
        request.as_bytes(),
        Output(output),
        || Ok(None),
        |engine, session, message, cancel| {
            let ready = handle_with_cancellation(engine, session, message, cancel)?;
            assert_eq!(ready["result"]["isError"], false, "{ready}");
            grant(&libraries[1..]);
            Some(ready)
        },
    )
    .unwrap();
    let reply = replies.recv().unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(reply["result"]["structuredContent"].get("complete").is_none());
}

#[test]
fn search_and_cite_overflow_is_a_retryable_tool_error() {
    for (queued, tool) in [(20, "search"), (65, "search"), (65, "cite")] {
        let (send, input) = mpsc::channel();
        let (output, replies) = mpsc::channel();
        let (entered, running) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let blocked = Mutex::new(blocked);
        let server = std::thread::spawn(move || {
            let case: ibis_core::contract::GoldenCase =
                serde_json::from_str(include_str!("../../../../fixtures/cases/02-pandoc.json")).unwrap();
            serve_with(
                &Engine::from_snapshot(Arc::new(case.library)),
                Session::default(),
                io::BufReader::new(Input::new(input)),
                Output(output),
                || Ok(None),
                |engine, session, message, cancel| {
                    if message["id"] == 0 {
                        entered.send(()).unwrap();
                        blocked.recover_lock().recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                    handle_with_cancellation(engine, session, message, cancel)
                },
            )
        });
        let request = |id| {
            json!({"jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{
                "name":if id == 0 {"search"} else {tool}, "arguments":{"query":"example"},
                "_meta":{VERSION_KEY:PROTOCOL_VERSION, CAPABILITIES_KEY:{}}
            }})
        };
        send.send(format!("{}\n", request(0)).into_bytes()).unwrap();
        running.recv_timeout(LIMIT).unwrap();
        for id in 1..=queued {
            send.send(format!("{}\n", request(id)).into_bytes()).unwrap();
        }
        // The ping is answered inline, proving every preceding call was queued.
        send.send(b"{\"jsonrpc\":\"2.0\",\"id\":1000,\"method\":\"ping\"}\n".to_vec())
            .unwrap();
        if queued > 64 {
            let busy = replies.recv_timeout(LIMIT).unwrap();
            assert_eq!(busy["id"], 65);
            assert!(busy.get("error").is_none(), "{busy}");
            assert_eq!(busy["result"]["isError"], true);
            assert_eq!(busy["result"]["resultType"], "complete");
            let text = busy["result"]["content"][0]["text"].as_str().unwrap();
            assert!(
                text.starts_with("error: ") && text.contains("Ibis is busy") && text.contains("Retry"),
                "{text}"
            );
            assert_eq!(
                busy["result"]["structuredContent"]["error"]["recovery"]["action"],
                "retry"
            );
        }
        assert_eq!(replies.recv_timeout(LIMIT).unwrap()["id"], 1000);
        release.send(()).unwrap();
        for id in 0..=queued.min(64) {
            let reply = replies.recv_timeout(LIMIT).unwrap();
            assert_eq!(reply["id"], id);
            if tool == "search" || id == 0 {
                assert_eq!(reply["result"]["isError"], false, "{reply}");
            }
        }
        drop(send);
        server.join().unwrap().unwrap();
        assert!(replies.try_recv().is_err());
    }
}

#[test]
fn a_client_cancels_a_running_tool_then_gets_the_next_answer_without_a_late_result() {
    for id in [json!(7), json!("running")] {
        let (send, input) = mpsc::channel();
        let (output, replies) = mpsc::channel();
        let (entered, running) = mpsc::channel();
        let (stopped, cancelled) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let engine = Engine::new().unwrap();
            serve_with(
                &engine,
                Session::default(),
                io::BufReader::new(Input::new(input)),
                Output(output),
                || Ok(None),
                |_, _, message, cancel| {
                    if message["params"]["name"] == "slow" {
                        entered.send(()).unwrap();
                        let deadline = std::time::Instant::now() + Duration::from_secs(5);
                        while !cancel.is_cancelled() && std::time::Instant::now() < deadline {
                            std::thread::park_timeout(Duration::from_millis(1));
                        }
                        stopped.send(cancel.is_cancelled()).unwrap();
                    }
                    Some(json!({"jsonrpc":"2.0", "id":message["id"], "result":{"text":message["params"]["name"]}}))
                },
            )
        });
        let send_message = |message: Value| send.send(format!("{message}\n").into_bytes()).unwrap();
        send_message(json!({"jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{"name":"slow"}}));
        running.recv_timeout(LIMIT).unwrap();
        send_message(json!({"jsonrpc":"2.0", "method":"notifications/cancelled", "params":{"requestId":id}}));
        send_message(json!({"jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{"name":"next"}}));
        let reply = replies.recv_timeout(LIMIT);
        let stopped_promptly = cancelled.recv_timeout(LIMIT);
        drop(send);
        server.join().unwrap().unwrap();
        assert!(stopped_promptly.unwrap(), "the running tool must observe cancellation");
        let reply = reply.unwrap();
        assert_eq!(reply["id"], id);
        assert_eq!(reply["result"]["text"], "next");
        assert!(replies.try_recv().is_err(), "cancelled requests send no late response");
    }
}

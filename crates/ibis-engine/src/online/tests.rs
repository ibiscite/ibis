use super::*;
use crate::Method;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug)]
struct Request {
    line: String,
    headers: String,
    body: Vec<u8>,
}

struct Server {
    url: Url,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let stored = requests.clone();
        let stopped = stop.clone();
        let worker = thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((socket, _)) => {
                        stored.lock().unwrap().push(serve(socket));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(error) => panic!("{error}"),
                }
            }
        });
        Self {
            url,
            requests,
            stop,
            worker: Some(worker),
        }
    }

    fn engine(&self, folder: &std::path::Path, enabled: bool) -> Engine {
        let settings = folder.join("settings.json");
        if enabled {
            std::fs::write(&settings, r#"{"online_actions":true}"#).unwrap();
        }
        let mut engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_documents_in_process()
            .with_online_settings(settings);
        engine.online_test_http = Some(Arc::new(Http::local(self.url.clone())));
        engine
    }

    fn url(&self, path: &str) -> String {
        self.url.join(path).unwrap().into()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}

fn serve(mut socket: TcpStream) -> Request {
    socket.set_nonblocking(false).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut read = BufReader::new(&mut socket);
    let mut line = String::new();
    assert_ne!(read.read_line(&mut line).unwrap(), 0);
    let mut headers = String::new();
    let mut length = 0;
    loop {
        let mut header = String::new();
        assert_ne!(read.read_line(&mut header).unwrap(), 0);
        if header == "\r\n" {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        headers.push_str(&lower);
    }
    let mut body = vec![0; length];
    read.read_exact(&mut body).unwrap();
    let target = line.split_whitespace().nth(1).unwrap();
    let path = target.split('?').next().unwrap();
    let (status, extra, reply) = match path {
        "/10.5555/lanterns" | "/10.48550/arxiv.2601.00001" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["The invented lantern trial"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"container-title":"Invented Signals","DOI":"10.5555/lanterns"}"#,
        ),
        "/lit/ctxp/v1/pubmed/" if target.contains("id=7654321") => ("503 Unavailable", "", ""),
        "/lit/ctxp/v1/pubmed/" if headers.contains("accept: application/json") => (
            "200 OK",
            "",
            r#"{"type":"article-journal","title":"Invented lantern use","PMID":"1234567"}"#,
        ),
        "/lit/ctxp/v1/pubmed/" => ("406 Not Acceptable", "", ""),
        "/entrez/eutils/esummary.fcgi" => (
            "200 OK",
            "",
            r#"{"result":{"uids":["7654321"],"7654321":{"uid":"7654321","title":"Invented beacon study","pubdate":"2025 Jan 2","fulljournalname":"Invented Signals","authors":[{"name":"Vale A","authtype":"Author"}]}}}"#,
        ),
        "/works/10.5555/lanterns" => (
            "200 OK",
            "",
            r#"{"message":{"updated-by":[{"type":"retraction","DOI":"10.5555/notice"},{"type":"retraction","DOI":"10.5555/lanterns"},{"type":"correction","DOI":"10.5555/change"},{"type":"expression_of_concern"}]}}"#,
        ),
        "/works/10.5555/notice" => (
            "200 OK",
            "",
            r#"{"message":{"update-to":[{"type":"retraction","updated":{"DOI":"10.5555/lanterns"}}]}}"#,
        ),
        "/works/10.5555/rate" => ("429 Too Many Requests", "", ""),
        "/works/10.5555/okay" => ("200 OK", "", r#"{"message":{"type":"journal-article"}}"#),
        "/redirect" => ("302 Found", "Location: /alive\r\n", ""),
        "/alive" | "/get-only" if line.starts_with("GET ") => ("200 OK", "", ""),
        "/alive" => ("204 No Content", "", ""),
        "/get-only" => ("405 Method Not Allowed", "", ""),
        "/denied" => ("403 Forbidden", "", ""),
        "/wayback/available" if target.contains("existing") => (
            "200 OK",
            "",
            r#"{"archived_snapshots":{"closest":{"available":true,"url":"http://web.archive.org/web/20250102030405/https://example.invalid/existing"}}}"#,
        ),
        "/wayback/available" => ("200 OK", "", r#"{"archived_snapshots":{}}"#),
        "/connector/saveItems" if headers.contains("x-zotero-connector-api-version: 3") => {
            let payload: Value = serde_json::from_slice(&body).unwrap();
            if payload["sessionID"].as_str().is_some() && payload["uri"].as_str().is_some() {
                ("201 Created", "", "{}")
            } else {
                ("400 Bad Request", "", "")
            }
        }
        "/connector/saveItems" => ("400 Bad Request", "", ""),
        path if path.starts_with("/save/") => (
            "302 Found",
            "Content-Location: https://web.archive.org/web/20250102030405/https://example.invalid/new\r\n",
            "",
        ),
        _ => ("404 Not Found", "", ""),
    };
    // The client never reads a response body for HEAD.
    let reply = if line.starts_with("HEAD ") { "" } else { reply };
    write!(
        socket,
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    )
    .unwrap();
    Request { line, headers, body }
}

fn dispatch(engine: &Engine, method: Method, params: Value) -> Value {
    engine.dispatch(method, &params, &Cancellation::default()).unwrap().data
}

#[test]
fn every_online_action_refuses_before_contacting_a_server_by_default() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let receipt = json!({"key":"x","file":"0".repeat(64),"offset":0,"length":0,"appended":"0".repeat(64)});
    for (method, params) in [
        (Method::Lookup, json!({"identifier":"10.5555/lanterns"})),
        (
            Method::RetractionCheck,
            json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
        ),
        (
            Method::DeadLinkCheck,
            json!({"target":{"scope":"one","value":server.url("alive")}}),
        ),
        (Method::ArchiveLink, json!({"url":server.url("new"),"save":true})),
        (Method::AddLookup, json!({"destination":{"kind":"zotero"},"record":{}})),
        (Method::UndoLookup, json!({"path":"invented.bib","undo":receipt})),
    ] {
        let error = engine.dispatch(method, &params, &Cancellation::default()).unwrap_err();
        assert_eq!(error.reason, Some(ErrorReason::OnlineActionsOff), "{method:?}");
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn lookup_returns_a_citation_and_only_sends_the_identifier_then_can_add_locally() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "% Invented library\r\n@book{elsewhere, title={Another lantern}}\r\n";
    std::fs::write(&path, before).unwrap();
    let doi = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://doi.org/10.5555/lanterns?discard=invented"}),
    );
    assert!(doi["citation"].as_str().unwrap().contains("The invented lantern trial"));
    assert_eq!(doi["record"]["id"], "10.5555/lanterns");
    let pmid = dispatch(&engine, Method::Lookup, json!({"identifier":"pmid:1234567"}));
    assert_eq!(pmid["record"]["id"], "pmid:1234567");
    let arxiv = dispatch(&engine, Method::Lookup, json!({"identifier":"arxiv:2601.00001"}));
    assert_eq!(arxiv["record"]["id"], "10.48550/arxiv.2601.00001");
    let added = dispatch(
        &engine,
        Method::AddLookup,
        json!({"destination":{"kind":"bibtex","path":path},"record":doi["record"]}),
    );
    let after = std::fs::read_to_string(&path).unwrap();
    assert!(after.starts_with(before));
    assert!(after.contains(&format!("@article{{{},\r\n", added["key"].as_str().unwrap())));
    dispatch(&engine, Method::UndoLookup, json!({"path":path,"undo":added["undo"]}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert_eq!(
        dispatch(
            &engine,
            Method::AddLookup,
            json!({"destination":{"kind":"zotero"},"record":doi["record"]})
        )["destination"],
        "zotero"
    );

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0].line, "GET /10.5555/lanterns HTTP/1.1\r\n");
    assert!(
        requests[0]
            .headers
            .contains("accept: application/vnd.citationstyles.csl+json")
    );
    assert_eq!(
        requests[1].line,
        "GET /lit/ctxp/v1/pubmed/?id=1234567&format=csl HTTP/1.1\r\n"
    );
    for request in &requests[..3] {
        assert!(request.headers.contains("user-agent: ibis\r\n"));
        assert!(!request.headers.contains("referer:"));
        assert!(!request.headers.contains("cookie:"));
        assert!(request.body.is_empty());
    }
    assert_eq!(requests[3].line, "POST /connector/saveItems HTTP/1.1\r\n");
    let sent: Value = serde_json::from_slice(&requests[3].body).unwrap();
    assert_eq!(sent["items"][0]["itemType"], "journalArticle");
    assert_eq!(sent["items"][0]["creators"][0]["lastName"], "Fen");
    assert!(sent["items"][0].get("attachments").is_none());
}

#[test]
fn checks_local_batches_and_archives_only_on_request() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = folder.path().canonicalize().unwrap().join("invented.md");
    std::fs::write(
        &document,
        format!(
            "(doi:10.5555/lanterns) 10.5555/notice. [Lamp]({}) {} {} <{}>",
            server.url("redirect"),
            server.url("missing"),
            server.url("get-only"),
            server.url("denied")
        ),
    )
    .unwrap();
    let params = json!({"target":{"scope":"manuscript","document":document}});
    let checks = dispatch(&engine, Method::RetractionCheck, params.clone());
    assert_eq!(checks["checks"][0]["updates"][0]["kind"], "retracted");
    assert_eq!(checks["checks"][0]["updates"][1]["kind"], "corrected");
    assert_eq!(checks["checks"][0]["updates"][2]["kind"], "concern");
    assert_eq!(checks["checks"][0]["updates"].as_array().unwrap().len(), 3);
    assert_eq!(checks["checks"][1]["updates"][0]["is_notice"], true);

    let checks = dispatch(&engine, Method::DeadLinkCheck, params);
    let checks = checks["checks"].as_array().unwrap();
    assert_eq!(checks[0]["status"], "could-not-check");
    assert_eq!(checks[1]["status"], "alive");
    assert_eq!(checks[2]["status"], "dead");
    assert_eq!(checks[3]["status"], "redirected");
    assert_eq!(checks[3]["final_url"], server.url("alive"));

    let existing = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":server.url("existing"), "save":true}),
    );
    assert_eq!(
        existing["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/existing"
    );
    let missing = dispatch(&engine, Method::ArchiveLink, json!({"url":server.url("new")}));
    assert_eq!(missing["status"], "no-snapshot");
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.line.contains("/save/"))
    );

    let saved = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":server.url("new"), "save":true}),
    );
    assert_eq!(saved["status"], "saved");
    assert_eq!(
        saved["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/new"
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.line.contains("/save/"))
            .count(),
        1
    );
}

#[test]
fn a_wayback_check_never_sends_private_hostnames() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for url in ["https://invented.home.arpa/draft", "https://invented.local/draft"] {
        let reply = engine.dispatch(Method::ArchiveLink, &json!({"url":url}), &Cancellation::default());
        assert_eq!(reply.unwrap_err().reason, Some(ErrorReason::OnlineInput));
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn refuses_local_links_and_stops_sending_dois_when_crossref_rate_limits() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = folder.path().canonicalize().unwrap().join("invented.md");
    std::fs::write(&document, "10.5555/rate 10.5555/z").unwrap();
    let checks = dispatch(
        &engine,
        Method::RetractionCheck,
        json!({"target":{"scope":"manuscript","document":document}}),
    );
    assert_eq!(checks["checks"][0]["status"], "could-not-check");
    assert_eq!(checks["checks"][1]["status"], "could-not-check");
    let checks = dispatch(
        &engine,
        Method::DeadLinkCheck,
        json!({"target":{"scope":"one","value":"http://127.0.0.1:23119/connector/saveItems"}}),
    );
    assert_eq!(checks["checks"][0]["status"], "invalid-url");
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn the_picker_palette_keeps_the_online_input_and_result_until_search_resumes() {
    use ibis_core::contract::picker::{
        PickerActionId, PickerIntent, PickerLibrary, PickerLibraryCondition, PickerNoticeKind,
    };
    use ibis_core::contract::{Language, LibraryKind};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let mut picker = crate::picker::PickerSession::default();
    let file = folder.path().join("invented.bib");
    std::fs::write(&file, "@book{coast, title={Invented Coast}}").unwrap();
    engine.open_file_id(&file, &Cancellation::default()).unwrap();
    let mut opening = crate::picker::PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented Library".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: None,
    });
    picker.open(
        &engine,
        opening,
        crate::picker::read_format(
            &crate::settings::Owner::open(folder.path().join("settings.json")),
            None,
            None,
        )
        .unwrap(),
        Vec::new(),
        Language::English,
        None,
    );
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "10.5555/lanterns".into(),
            },
        )
        .unwrap();
    assert!(
        state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::LookupOnline && action.enabled)
    );
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: ">lookup".into(),
            },
        )
        .unwrap();
    assert_eq!(state.palette.unwrap().action, Some(PickerActionId::LookupOnline));
    assert!(server.requests.lock().unwrap().is_empty());
    let state = picker.act(&engine, PickerIntent::RunPalette { item: None }).unwrap();
    assert_eq!(state.query, "10.5555/lanterns");
    assert!(state.palette.is_none() && state.palette_effect.is_none());
    let notice = state.screen.notice.unwrap();
    assert!(matches!(notice.kind, PickerNoticeKind::OnlineResult));
    assert!(notice.text.contains("The invented lantern trial"), "{}", notice.text);
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: ">copy online result".into(),
            },
        )
        .unwrap();
    assert_eq!(state.palette.unwrap().action, Some(PickerActionId::CopyOnlineResult));
    assert!(state.screen.notice.is_none());
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "lantern".into(),
            },
        )
        .unwrap();
    assert!(state.screen.notice.is_none());
    assert!(
        !state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::CopyOnlineResult)
    );
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn a_pubmed_exporter_failure_can_use_the_same_pmid_with_ncbi_summary() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let found = dispatch(&engine, Method::Lookup, json!({"identifier":"pmid:7654321"}));
    assert!(found["citation"].as_str().unwrap().contains("Invented beacon study"));
    assert_eq!(found["record"]["issued"]["date-parts"], json!([[2025, 1, 2]]));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].line,
        "GET /entrez/eutils/esummary.fcgi?db=pubmed&id=7654321&retmode=json HTTP/1.1\r\n"
    );
}

//! The real CLI parser/engine/transport, against an ephemeral synthetic server.
#![cfg(test)]
use ibis_engine::Engine;
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new((1_u64, String::from("Invented atlas"), false)));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopping) = (state.clone(), stop.clone());
        let worker = thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let (version, title, fail) = shared.lock().unwrap().clone();
                if fail {
                    continue;
                }
                let request = String::from_utf8(request).unwrap();
                crate::zotero_support::app::assert_known(&request);
                let group = request.contains("groups/7/");
                let root = if group { "GROUP001" } else { "ROOT0001" };
                let child = "COLL0001";
                let collections = request.contains("/collections?");
                // SYNTH001 has one file, which Zotero indexed in three pages.
                let attachment = json!({"key":"PDFA0001","data":{"key":"PDFA0001","itemType":"attachment",
                    "parentItem":"SYNTH001","title":"Invented atlas PDF","contentType":"application/pdf",
                    "linkMode":"imported_file"}});
                let body = if collections {
                    json!([
                        {"key":root,"data":{"name":if group {"Fieldwork"} else {"Projects"},"parentCollection":false}},
                        {"key":child,"data":{"name":"Reading","parentCollection":root}}
                    ])
                } else if request.contains("/items?itemType=attachment")
                    || request.contains("/items/SYNTH001/children?")
                {
                    json!([attachment])
                } else if request.contains("/items?itemType=note") {
                    json!([{"key":"NOTEA001","data":{"key":"NOTEA001","itemType":"note",
                        "parentItem":"SYNTH001","note":"Invented note contents"}}])
                } else if request.contains("/items/PDFA0001/fulltext") {
                    json!({"content":"Invented page one about maps.\u{c}Invented page two holds a brass lantern.\u{c}Invented page three.",
                        "indexedPages":3,"totalPages":3})
                } else if request.contains("format=versions") {
                    json!({"SYNTH001":version})
                } else {
                    json!([{"key":"SYNTH001","version":version,"data":{"key":"SYNTH001","version":version,"itemType":"book",
                "title":title,"date":"2026","citationKey":"Synthetic2026","extra":"ordinary raw Extra marker",
                "tags":[{"tag":if group {"field notes"} else {"maps"}}],"collections":[child],
                "creators":[{"creatorType":"author","firstName":"Ada","lastName":"Example"}],"dateModified":"2026-10-26T12:00:00Z"}}])
                };
                let total = if collections { 2 } else { 1 };
                let body = serde_json::to_vec(&body).unwrap();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\nX-Zotero-Version: 10.0.6\r\nZotero-Server-ID: invented-http\r\nLast-Modified-Version: {version}\r\nTotal-Results: {total}\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        Self {
            port,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}
fn run(engine: &Engine, args: &[&str]) -> (u8, String) {
    let mut output = vec![];
    let mut errors = vec![];
    let code = ibis::run_with(
        engine.clone(),
        args.iter().map(Into::into).collect(),
        Cursor::new(vec![]),
        &mut output,
        &mut errors,
        ibis::OutputMode::Plain,
    );
    assert!(
        errors.is_empty() || errors == b"ibis: year suffixes require the whole document\n",
        "{}",
        String::from_utf8_lossy(&errors)
    );
    (code, String::from_utf8(output).unwrap())
}
#[test]
fn explicit_zotero_search_show_apa_and_call_use_the_shared_engine() {
    let server = Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let (code, output) = run(&engine, &["ibis", "--zotero", "search", "atlas", "--json"]);
    assert_eq!(code, 0);
    let response: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(response["data"]["hits"].as_array().unwrap().len(), 1);
    assert_eq!(
        run(
            &engine,
            &["ibis", "--zotero", "cite", "Synthetic2026", "--style", "apa"]
        )
        .1,
        "(Example, 2026)\n"
    );
    assert_eq!(run(&engine, &["ibis", "show", "Synthetic2026", "--json"]).0, 0);
    let (code, output) = run(
        &engine,
        &["ibis", "call", "search", "--params", r#"{"query":"atlas"}"#, "--json"],
    );
    assert_eq!(code, 0);
    assert!(output.contains("Invented atlas"));
    assert!(!output.contains("invented-http"));
    assert!(!output.contains("dateModified"));
}

#[test]
fn search_filters_and_zotero_links_work_through_cli_and_mcp() {
    let server = Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let (wake, changes) = std::sync::mpsc::sync_channel(1);
    let subscription = engine
        .subscribe(move || {
            let _ = wake.try_send(());
        })
        .unwrap();
    let (code, output) = run(
        &engine,
        &[
            "ibis",
            "--zotero",
            "--zotero-group",
            "7",
            "search",
            "atlas",
            "--collection",
            "Reading",
            "--limit",
            "1",
            "--json",
        ],
    );
    assert_eq!(code, 0);
    let answer: Value = serde_json::from_str(&output).unwrap();
    let data = &answer["data"];
    let choices = data["collections"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    assert!(
        choices
            .iter()
            .any(|c| c["library_name"] == "My Library" && c["parent"] == "Projects")
    );
    assert!(
        choices
            .iter()
            .any(|c| c["library_name"] == "Zotero group 7" && c["parent"] == "Fieldwork")
    );
    assert_eq!(data["complete"], false);
    let (code, human) = run(&engine, &["ibis", "search", "--collection", "Reading"]);
    assert_eq!(code, 0);
    // Both libraries have the same name and key for Reading.
    let filter = |parent: &str| {
        let choice = choices.iter().find(|c| c["parent"] == parent).unwrap();
        format!(
            "{}/{}",
            choice["library"].as_str().unwrap(),
            choice["key"].as_str().unwrap()
        )
    };
    let personal = filter("Projects");
    let group = filter("Fieldwork");
    assert!(human.contains(&format!("My Library / Projects / Reading ({personal})")));
    assert!(human.contains(&format!("Zotero group 7 / Fieldwork / Reading ({group})")));

    let search = |arguments| {
        ibis::mcp::handle(
            &engine,
            &mut ibis::mcp::Session::default(),
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"search","arguments":arguments,"_meta":{
                    "io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities":{}
                }
            }}),
        )
        .unwrap()
    };
    let answer = search(json!({"collection":"reading"}));
    let data = &answer["result"]["structuredContent"];
    assert_eq!(data["collections"].as_array().map(Vec::len), Some(2), "{answer}");
    let answer = search(json!({"tag":"maps","collection":personal,"limit":1}));
    let data = &answer["result"]["structuredContent"];
    assert_eq!(data["hits"].as_array().map(Vec::len), Some(1), "{answer}");
    assert_eq!(data["complete"], true);
    let answer = search(json!({"query":"atlas","tag":"maps","collection":group}));
    assert_eq!(answer["result"]["structuredContent"]["hits"], json!([]));

    let power_query =
        r#"a:example in:Reading #maps type:book y:>2020 has:pdf has:notes -lib:"Zotero group 7" sort:-year"#;
    // The main library is searchable before Zotero's holdings are published.
    let deadline = Instant::now() + Duration::from_secs(5);
    let answer: Value = loop {
        let (code, output) = run(&engine, &["ibis", "search", power_query, "--json"]);
        assert_eq!(code, 0);
        let answer: Value = serde_json::from_str(&output).unwrap();
        if !answer["data"]["hits"].as_array().unwrap().is_empty() {
            break answer;
        }
        changes
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| panic!("Zotero holdings did not become searchable: {error}: {output}"));
        subscription.drain();
    };
    let hits = answer["data"]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{answer}");
    assert_eq!(hits[0]["item"]["object"]["data"]["csl"]["title"], "Invented atlas");
    let answer = search(json!({"query":power_query}));
    let hits = answer["result"]["structuredContent"]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{answer}");
    assert_eq!(hits[0]["title"], "Invented atlas");
    let answer = search(json!({"query":"atlas:invented sort:sideways"}));
    assert_eq!(
        answer["result"]["structuredContent"]["ignored"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let (code, output) = run(&engine, &["ibis", "search", "--collection", &group, "--json"]);
    assert_eq!(code, 0);
    let answer: Value = serde_json::from_str(&output).unwrap();
    let id = answer["data"]["hits"][0]["item"]["object"]["data"]["id"].to_string();
    assert_eq!(
        run(&engine, &["ibis", "zotero-link", "--id", &id]),
        (0, "zotero://select/groups/7/items/SYNTH001\n".into())
    );
    assert_eq!(
        run(&engine, &["ibis", "zotero-link", "--id", &id, "--pdf", "--page", "2"]),
        (0, "zotero://open-pdf/groups/7/items/PDFA0001?page=2\n".into())
    );
    assert_eq!(
        run(&engine, &["ibis", "zotero-link", "--id", &id, "--pdf"]),
        (0, "zotero://open-pdf/groups/7/items/PDFA0001\n".into())
    );
}

/// The members of a group see what is added to it, so it is only ever named.
#[test]
fn an_addition_never_goes_to_a_group_unasked() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = Engine::with_zotero_port(server.port)
        .unwrap()
        .with_online_settings(folder.path().join("settings.json"));
    assert_eq!(run(&engine, &["ibis", "--zotero-group", "7", "libraries"]).0, 0);
    let atlas = "@book{x, title={Brass Atlas}, author={Fen, Rui}, year={2022}}";
    let mut errors = vec![];
    let code = ibis::run_with(
        engine.clone(),
        ["ibis", "add", atlas, "--to-zotero", "--yes"]
            .iter()
            .map(Into::into)
            .collect(),
        Cursor::new(vec![]),
        vec![],
        &mut errors,
        ibis::OutputMode::Plain,
    );
    let errors = String::from_utf8(errors).unwrap();
    assert_eq!(code, 2, "{errors}");
    let group = &engine.libraries().unwrap().libraries[0];
    assert!(!group.is_own_zotero());
    assert!(errors.contains(group.id.as_str()), "{errors}");
    let refused = engine
        .dispatch(
            ibis_engine::Method::AddLookup,
            &serde_json::json!({"record":{"type":"book","title":"Brass Atlas"},"destination":{"kind":"zotero"}}),
            &ibis_engine::Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(refused.refusal, Some(ibis_engine::write::WriteProblem::NoTarget));
}

#[test]
fn zotero_group_flags_choose_the_libraries_read() {
    let server = Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    assert_eq!(
        run(
            &engine,
            &[
                "ibis",
                "--zotero-group",
                "7",
                "cite",
                "Synthetic2026",
                "--format",
                "pandoc"
            ]
        )
        .1,
        "[@Synthetic2026]\n"
    );
    let (code, output) = run(
        &engine,
        &["ibis", "--zotero", "--zotero-group", "7", "libraries", "--json"],
    );
    assert_eq!(code, 0);
    let response: Value = serde_json::from_str(&output).unwrap();
    let mut chosen: Vec<_> = response["data"]["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|library| library["zotero"].to_string())
        .collect();
    chosen.sort();
    assert_eq!(chosen, [r#""user""#, r#"{"group":7}"#]);
    // Both libraries hold the fixture's key, so it names neither.
    let mut errors = vec![];
    let code = ibis::run_with(
        engine.clone(),
        ["ibis", "cite", "Synthetic2026", "--format", "pandoc"]
            .iter()
            .map(Into::into)
            .collect(),
        Cursor::new(vec![]),
        vec![],
        &mut errors,
        ibis::OutputMode::Plain,
    );
    assert_ne!(code, 0);
    assert!(!errors.is_empty());
}

#[test]
fn outline_omits_private_attachment_metadata_in_plain_and_json_output() {
    use ibis_core::contract::{Attachment, Availability, GoldenCase, ItemRef, LibraryObject, Snapshot};
    let case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    let parent = case.library.objects()[0].object.id().clone();
    let mut objects: Vec<_> = case
        .library
        .objects()
        .iter()
        .map(|object| object.object.clone())
        .collect();
    objects.push(LibraryObject::Attachment(Attachment {
        id: ItemRef {
            library: parent.library.clone(),
            key: "invented-attachment".into(),
        },
        parent: Some(parent),
        title: "file:///synthetic/private/letter.pdf".into(),
        media_type: "/synthetic/private/letter.pdf".into(),
        availability: Availability::OnDisk,
        content_hash: None,
    }));
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()));
    for json in [false, true] {
        let mut args = vec!["ibis", "attachments", "Example2026"];
        if json {
            args.push("--json");
        }
        let (code, output) = run(&engine, &args);
        assert_eq!(code, 0, "{output}");
        assert!(!output.contains("synthetic/private"), "{output}");
        if json {
            let value: Value = serde_json::from_str(&output).unwrap();
            assert!(value["data"]["attachments"][0].get("title").is_none());
            assert!(value["data"]["attachments"][0].get("media_type").is_none());
        } else {
            assert_eq!(
                output.split('\t').count(),
                4,
                "the omitted fields keep their columns: {output}"
            );
        }
    }
}

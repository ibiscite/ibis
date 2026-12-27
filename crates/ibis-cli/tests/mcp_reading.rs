//! The attachment tools are offered only for libraries the person named in
//! settings, and every answer labels the text it copies as data.
#![cfg(test)]
use ibis::mcp;
use ibis_engine::{Cancellation, Engine, Method};
use serde_json::{Value, json};

fn modern(id: u64, method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": mcp::PROTOCOL_VERSION,
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn call(engine: &Engine, session: &mut mcp::Session, name: &str, arguments: Value) -> Value {
    mcp::handle(
        engine,
        session,
        &modern(2, "tools/call", json!({"name": name, "arguments": arguments})),
    )
    .unwrap()
}

fn settings(directory: &std::path::Path, chosen: Value) -> std::path::PathBuf {
    let path = directory.join("settings.json");
    std::fs::write(
        &path,
        json!({"schema_version": 2, "attachment_text": chosen}).to_string(),
    )
    .unwrap();
    path
}

#[test]
fn exact_evidence_reopens_the_quoted_attachment_and_physical_page() {
    use ibis_engine::preview::{PreviewError, PreviewPool, PreviewResult, PreviewTarget, PreviewWork};
    use ibis_sources::pdf::invented::invented_pdf;

    let directory = ibis_engine::test_support::scratch().unwrap();
    let root = directory.path();
    let claim = "Reed beds cut peak flow by half";
    let contrary = "Reed beds did not cut peak flow by half";
    std::fs::write(root.join("south.pdf"), invented_pdf(&[contrary], None)).unwrap();
    std::fs::write(
        root.join("north.pdf"),
        invented_pdf(
            &["East: flow rose. West: flow rose. Counts: ten ten ten.", claim],
            Some(&[(0, Some("D"), "", 416)]),
        ),
    )
    .unwrap();
    std::fs::write(root.join("sealed.pdf"), invented_pdf(&["Unshared observations"], None)).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let open = |name: &str, bib: &str| {
        let path = root.join(name);
        std::fs::write(&path, bib).unwrap();
        engine.open_file_id(&path, &Cancellation::default()).unwrap()
    };
    let allowed = open(
        "trials.bib",
        concat!(
            "@book{south, title={Marsh trial south}, author={Fox, Ada}, year={2025}, file={south.pdf}}\n",
            "@book{north, title={Marsh trial north}, author={Lee, Ada}, year={2026}, file={Comparison:south.pdf:PDF;Results:north.pdf:PDF}}",
        ),
    );
    open("other.bib", "@book{other, title={Marsh trial west}, file={sealed.pdf}}");
    let mut session = mcp::Session::default().with_formats(settings(root, json!([allowed])));
    let list = mcp::handle(&engine, &mut session, &modern(1, "tools/list", json!({}))).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    let find = tools.iter().find(|tool| tool["name"] == "find").unwrap();
    assert!(find["description"].as_str().unwrap().contains("attachments"));
    let fields = &find["outputSchema"]["oneOf"][0]["properties"]["passages"]["items"]["properties"];
    assert_eq!(fields["pdf_page"]["minimum"], 1);
    assert_eq!(fields["pdf_page_index"]["minimum"], 0);
    let mut ask = |name, arguments| {
        let reply = call(&engine, &mut session, name, arguments);
        let wire = reply.to_string();
        for private in [
            "Unshared observations",
            "sealed.pdf",
            "north.pdf",
            "south.pdf",
            "file://",
        ] {
            assert!(!wire.contains(private), "{wire}");
        }
        reply["result"]["structuredContent"].clone()
    };
    let search = ask("search", json!({"query":"Marsh trial"}));
    let attachments = |title: &str| {
        let hit = search["hits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|hit| hit["title"] == title)
            .unwrap();
        json!({"ref":hit["ref"]})
    };
    let denied = ask("attachments", attachments("Marsh trial west"));
    assert_eq!(denied["error"]["code"], "invalid-attachment-text");
    assert!(denied.get("attachments").is_none());

    // A text match can also occur in a sentence that contradicts the claim.
    let south = ask("attachments", attachments("Marsh trial south"));
    let id = &south["attachments"][0]["id"];
    let candidate = ask("find", json!({"attachment":id, "query":"cut peak flow by half"}));
    assert_eq!(candidate["passages"][0]["text"], contrary);
    assert_eq!(candidate["passages"][0]["cite_page"], Value::Null);
    let missed = ask("find", json!({"attachment":id, "query":claim}));
    assert_eq!(missed["passages"], json!([]));

    let north = ask("attachments", attachments("Marsh trial north"));
    let id = &north["attachments"][1]["id"];
    let found = ask("find", json!({"attachment":id, "query":claim}));
    let hit = &found["passages"][0];
    assert_eq!(hit["pdf_page"], 2);
    assert_eq!(hit["pdf_page_index"], 1);
    assert_eq!(hit["cite_page"], "417");
    let quoted = ask(
        "quote",
        json!({"attachment":found["attachment"], "pdf_page":hit["pdf_page"], "quote":hit["quote"]}),
    );
    assert_eq!(quoted["attachment"], *id);
    assert_eq!(quoted["citekey"], "north");
    assert_eq!(quoted["quote"], claim);
    assert_eq!(quoted["pdf_page"], 2);
    assert_eq!(quoted["cite_page"], "417");
    assert_eq!(quoted["text"], format!("“{claim}” (Lee, 2026, p. 417)"));
    let page = ask(
        "read",
        json!({"attachment":quoted["attachment"], "first_page":quoted["pdf_page"], "last_page":quoted["pdf_page"]}),
    );
    assert_eq!(page["pages"].as_array().unwrap().len(), 1);
    assert_eq!(page["pages"][0]["text"].as_str().unwrap().trim(), claim);
    assert!(page.get("quote_range").is_none());
    let mut inspect = |page, quote: &str| {
        ask(
            "read",
            json!({"attachment":id, "first_page":page, "last_page":page, "quote":quote}),
        )
    };
    let marked = inspect(2, claim);
    assert_eq!(marked["pages"], page["pages"]);
    assert_eq!(marked["quote_range"], json!({"start":0,"end":claim.chars().count()}));
    for (page, quote) in [(1, claim), (1, "flow rose"), (1, "ten ten"), (2, "reed beds")] {
        let unmarked = inspect(page, quote);
        assert_eq!(unmarked["pages"][0]["pdf_page"], page);
        assert!(unmarked.get("quote_range").is_none());
    }

    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let pool = PreviewPool::new(env!("CARGO_BIN_EXE_ibis").into()).unwrap();
    let mut reader = pool.session(&engine);
    let view = reader.view().unwrap();
    let mut open = |generation, work| {
        let job = reader.start(view, generation, work).unwrap();
        reader.finish(job).unwrap().result
    };
    let reopen = |pdf_page, quote: &str| PreviewWork::OpenQuote {
        attachment: quoted["attachment"].as_str().unwrap().to_owned(),
        pdf_page,
        quote: quote.to_owned(),
    };
    let physical = serde_json::from_value(quoted["pdf_page"].clone()).unwrap();
    let words = quoted["quote"].as_str().unwrap();
    let PreviewResult::Opened(doc) = open(1, reopen(physical, words)).unwrap() else {
        panic!()
    };
    assert_eq!(doc.source.selected.as_ref(), Some(&doc.source.attachments[1].id));
    assert_eq!(doc.at, Some(2));
    let marked = doc.hit.as_ref().unwrap();
    assert_eq!(marked.place.page, 2);
    assert_eq!(marked.snippet, claim);
    assert_eq!(open(2, reopen(1, words)).err(), Some(PreviewError::Stale));

    // Both experiments contain the same words. Only the longer quote selects one.
    let repeated = ask("quote", json!({"attachment":id, "pdf_page":1, "quote":"flow rose"}));
    let short = repeated["quote"].as_str().unwrap();
    assert_eq!(open(3, reopen(1, short)).err(), Some(PreviewError::Stale));
    assert_eq!(open(4, reopen(1, "ten ten")).err(), Some(PreviewError::Stale));
    let PreviewResult::Opened(west) = open(5, reopen(1, "West: flow rose")).unwrap() else {
        panic!()
    };
    assert_eq!(west.hit.as_ref().unwrap().snippet, "West: flow rose");

    // The existing printed-page jump still marks the first occurrence.
    let jump = PreviewWork::OpenConfigured {
        target: PreviewTarget::File(root.join("north.pdf")),
        printed: Some("416".into()),
        quote: Some(short.into()),
        passage: None,
        library: None,
        profile: None,
    };
    let PreviewResult::Opened(first) = open(6, jump).unwrap() else {
        panic!()
    };
    assert_eq!(first.hit.as_ref().unwrap().snippet, short);
    assert!(first.hit.as_ref().unwrap().rects[0].left < west.hit.as_ref().unwrap().rects[0].left);
    std::fs::write(root.join("north.pdf"), invented_pdf(&["A changed trial", claim], None)).unwrap();
    assert_eq!(open(7, reopen(physical, words)).err(), Some(PreviewError::Stale));
}

#[test]
fn quote_returns_the_match_and_cites_a_confirmed_printed_page_with_permission() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(
        root.join("atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&["Chapter cover", "An invented brass lantern."], None),
    )
    .unwrap();
    let library = root.join("refs.bib");
    std::fs::write(
        &library,
        "@book{atlas2026, author={Lee, Ada}, year={2026}, title={Invented atlas}, file={atlas.pdf}}",
    )
    .unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file", "path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    // Without permission the file is still named, with the switch that opens it.
    let mut closed = mcp::Session::default().with_formats(settings(root, json!([])));
    let shown = call(&engine, &mut closed, "show", json!({"ref":"atlas2026"}))["result"].take();
    assert_eq!(shown["structuredContent"]["files"], 1, "{shown}");
    assert_eq!(shown["structuredContent"]["files_readable"], false);
    assert!(shown["content"].to_string().contains("AI Apps › Read files"), "{shown}");
    assert!(!shown.to_string().contains("atlas.pdf"));
    let chosen = json!([engine.libraries().unwrap().libraries[0].id]);
    let path = settings(root, chosen);
    let mut session = mcp::Session::default().with_formats(path);
    let shown = call(&engine, &mut session, "show", json!({"ref":"atlas2026"}));
    assert_eq!(shown["result"]["structuredContent"]["files_readable"], true, "{shown}");
    let outlined = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachment = &outlined["result"]["structuredContent"]["attachments"][0]["id"];
    assert!(attachment.is_string(), "{outlined}");
    let found = call(
        &engine,
        &mut session,
        "find",
        json!({"attachment":attachment, "query":"brass lantern"}),
    );
    let passage = &found["result"]["structuredContent"]["passages"][0];
    let mut arguments = json!({"attachment":attachment, "quote":passage["quote"], "pdf_page":passage["pdf_page"]});
    let unknown = call(&engine, &mut session, "quote", arguments.clone());
    assert_eq!(unknown["result"]["isError"], false, "{unknown}");
    let data = &unknown["result"]["structuredContent"];
    assert_eq!(data["citekey"], "atlas2026");
    assert_eq!(data["quote"], "brass lantern");
    assert_eq!(data["pdf_page"], 2);
    assert_eq!(
        data["notice"],
        "Found on PDF page 2. The PDF doesn’t say which printed page that is, so add it by hand."
    );
    assert!(data["text"].is_null());

    arguments["page"] = json!("417");
    let quoted = call(&engine, &mut session, "quote", arguments.clone());
    assert_eq!(quoted["result"]["isError"], false, "{quoted}");
    let data = &quoted["result"]["structuredContent"];
    assert_eq!(data["text"], "“brass lantern” (Lee, 2026, p. 417)");
    assert!(data["cite_page"].is_null());
    assert!(data["provenance"].is_string());
    assert!(
        quoted["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("“brass lantern” (Lee, 2026, p. 417)")
    );

    // The CLI changes a remembered library to Allow Once while MCP stays open.
    let owner = ibis_engine::settings::Owner::open(root.join("settings.json"));
    ibis_engine::settings::native::set_key(
        &owner,
        "attachment_text_once",
        json!([engine.libraries().unwrap().libraries[0].id]),
    )
    .unwrap();
    let once = call(&engine, &mut session, "quote", arguments.clone());
    assert_eq!(once["result"]["structuredContent"]["text"], data["text"]);
    let refused = call(&engine, &mut session, "quote", arguments);
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let error = &refused["result"]["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid-attachment-text");
    assert_eq!(error["recovery"]["action"], "review-settings");
    assert!(!refused.to_string().contains("brass lantern"));
    let log = ibis_engine::settings::agent_access::activity(owner.path(), "manual");
    assert!(!log[0].succeeded && log[1].succeeded);
    assert!(log.iter().all(|event| event.query.is_none()));
    assert!(!serde_json::to_string(&log).unwrap().contains("brass lantern"));
}

#[cfg(unix)]
#[test]
fn revocation_during_extraction_discards_the_entire_quote_reply() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let library = root.join("refs.bib");
    std::fs::write(root.join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(&library, "@book{atlas2026, title={Invented atlas}, file={atlas.pdf}}").unwrap();
    let program = root.join("invented-reader");
    std::fs::write(
        &program,
        r#"#!/bin/sh
cat >/dev/null
[ -f "${0%/*}/revoke" ] && printf '{}' > "${0%/*}/settings.json"
printf '{"read":{"pages":1,"labels":null,"text":["Invented lantern."]}}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let path = settings(root, json!([engine.libraries().unwrap().libraries[0].id]));
    let mut session = mcp::Session::default().with_formats(path);
    let outline = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachment = &outline["result"]["structuredContent"]["attachments"][0]["id"];
    assert!(attachment.is_string(), "{outline}");
    std::fs::write(root.join("revoke"), "").unwrap();
    let reply = call(
        &engine,
        &mut session,
        "quote",
        json!({"attachment":attachment,"quote":"lantern"}),
    );
    assert_eq!(std::fs::read_to_string(root.join("settings.json")).unwrap(), "{}");
    assert_eq!(
        reply["result"]["structuredContent"]["error"]["code"], "invalid-attachment-text",
        "{reply}"
    );
    for private in ["lantern", "atlas", root.to_str().unwrap()] {
        assert!(!reply.to_string().contains(private), "{reply}");
    }
}

#[cfg(unix)]
#[test]
fn outside_library_permission_is_checked_on_every_attachment_tool_call() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir(root.join("library")).unwrap();
    std::fs::write(root.join("outside.pdf"), b"%PDF-1.7\n").unwrap();
    let library = root.join("library/refs.bib");
    std::fs::write(
        &library,
        "@book{atlas2026, title={Invented atlas}, file={../outside.pdf}}",
    )
    .unwrap();
    let program = root.join("invented-ibis");
    std::fs::write(&program, "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":null,\"text\":[\"Invented lantern.\"]}}'\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file", "path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    let chosen = json!([engine.libraries().unwrap().libraries[0].id]);
    let path = settings(root, chosen.clone());
    let engine = engine.with_online_settings(path.clone());
    let mut session = mcp::Session::default().with_formats(path.clone());
    let refused = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    assert_eq!(
        refused["result"]["structuredContent"]["attachments"][0]["text"], "outside-library",
        "{refused}"
    );
    assert!(refused.to_string().contains("Settings › Libraries"));
    assert!(!refused.to_string().contains("outside.pdf"));
    std::fs::write(
        &path,
        json!({"schema_version":2, "attachment_text":chosen, "attachment_text_outside_library":true}).to_string(),
    )
    .unwrap();
    let outlined = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachment = outlined["result"]["structuredContent"]["attachments"][0]["id"].clone();
    assert!(attachment.is_string(), "{outlined}");
    for (tool, arguments) in [
        ("read", json!({"attachment":attachment})),
        ("find", json!({"attachment":attachment, "query":"lantern"})),
        ("quote", json!({"attachment":attachment, "quote":"lantern"})),
    ] {
        assert_eq!(call(&engine, &mut session, tool, arguments)["result"]["isError"], false);
    }
    settings(root, chosen);
    let listed = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    assert_eq!(
        listed["result"]["structuredContent"]["attachments"][0]["text"],
        "outside-library"
    );
    for (tool, arguments) in [
        ("read", json!({"attachment":attachment})),
        ("find", json!({"attachment":attachment, "query":"lantern"})),
        ("quote", json!({"attachment":attachment, "quote":"lantern"})),
    ] {
        let refused = call(&engine, &mut session, tool, arguments);
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        assert!(refused.to_string().contains("attachment-outside-library"));
        assert!(!refused.to_string().contains("outside.pdf"));
    }
}

#[test]
fn each_answer_comes_only_from_a_library_the_person_named() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let engine = Engine::new().unwrap().without_file_watches();
    let open = |key: &str| {
        let path = root.join(format!("{key}.bib"));
        std::fs::write(
            &path,
            format!("@book{{{key}, title={{Atlas {key}}}, file={{/synthetic/private/letter.pdf:letter.pdf:PDF}}}}"),
        )
        .unwrap();
        engine.open_file_id(&path, &Cancellation::default()).unwrap()
    };
    let granted = open("north");
    open("south");
    let mut session = mcp::Session::default().with_formats(settings(root, json!([granted])));
    let allowed = call(&engine, &mut session, "attachments", json!({"ref":"north"}));
    let attachment = &allowed["result"]["structuredContent"]["attachments"][0];
    assert!(attachment["id"].is_string(), "{allowed}");
    assert!(!allowed.to_string().contains("synthetic/private"));
    let denied = call(&engine, &mut session, "attachments", json!({"ref":"south"}));
    assert_eq!(
        denied["result"]["structuredContent"]["error"]["code"], "invalid-attachment-text",
        "{denied}"
    );
    assert!(!denied.to_string().contains("letter.pdf"));
}

/// An app the person set up by hand has the same second choice. A refusal
/// comes before the read, so it leaves Allow Once for the files unused.
#[test]
fn highlights_need_their_own_choice_as_well_as_the_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let library = root.join("refs.bib");
    std::fs::write(&library, "@book{atlas2026, title={Invented atlas}}").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let id = engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let path = root.join("settings.json");
    let allow = |files: Value, highlights: bool| {
        let mut saved = json!({"schema_version": 2, "attachment_text_once": files});
        if highlights {
            saved["ai_grants"] = json!({"manual":{"highlights":{"by":"settings","time":1}}});
        }
        std::fs::write(&path, saved.to_string()).unwrap();
    };
    let mut session = mcp::Session::default().with_formats(path.clone());
    let mut ask = || {
        let reply = call(&engine, &mut session, "highlights", json!({"ref":"atlas2026"}));
        reply["result"]["structuredContent"].clone()
    };
    allow(json!([id]), false);
    assert_eq!(ask()["error"]["code"], "invalid-highlights");
    assert!(
        std::fs::read_to_string(&path).unwrap().contains(id.as_str()),
        "Allow Once was spent"
    );
    allow(json!([]), true);
    assert_eq!(ask()["error"]["code"], "invalid-attachment-text");
    allow(json!([id]), true);
    assert_eq!(ask()["total"], 0);
    assert_eq!(ask()["error"]["code"], "invalid-attachment-text");
}

/// With the same choice as text, an AI app gets an attachment's whole file,
/// PDF or not, as an embedded resource with no path; without it, nothing.
#[test]
fn attachment_file_sends_the_file_itself_only_with_permission() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let pdf = ibis_sources::pdf::invented::invented_pdf(&["An invented brass lantern."], None);
    std::fs::write(root.join("atlas.pdf"), &pdf).unwrap();
    std::fs::write(root.join("notes.txt"), "Invented field notes.").unwrap();
    let library = root.join("refs.bib");
    std::fs::write(
        &library,
        "@book{atlas2026, author={Lee, Ada}, year={2026}, title={Invented atlas}, file={Atlas:atlas.pdf:PDF;Field notes:notes.txt:txt}}",
    )
    .unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file", "path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    let chosen = json!([engine.libraries().unwrap().libraries[0].id]);
    let path = settings(root, chosen);
    let mut session = mcp::Session::default().with_formats(path);
    let listed = mcp::handle(&engine, &mut session, &modern(1, "tools/list", json!({}))).unwrap();
    let names: Vec<_> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.iter().any(|name| name == "attachment_file"), "{names:?}");
    // Pages are drawn only where the system has a page helper.
    assert_eq!(names.iter().any(|name| name == "page_image"), engine.renders_pages());

    let outlined = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachments = outlined["result"]["structuredContent"]["attachments"].clone();
    for (index, (bytes, media_type, name)) in [
        (pdf.clone(), "application/pdf", "Atlas.pdf"),
        (b"Invented field notes.".to_vec(), "text/plain", "Field notes.txt"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = attachments[index]["id"].clone();
        let sent = call(&engine, &mut session, "attachment_file", json!({"attachment":id}));
        assert_eq!(sent["result"]["isError"], false, "{sent}");
        let data = &sent["result"]["structuredContent"];
        assert_eq!(
            (data["name"].as_str(), data["media_type"].as_str()),
            (Some(name), Some(media_type))
        );
        assert_eq!(data["bytes"], bytes.len());
        assert!(data.get("data_base64").is_none());
        let resource = &sent["result"]["content"][1]["resource"];
        assert_eq!(resource["mimeType"], media_type);
        assert!(resource["uri"].as_str().unwrap().starts_with("ibis://attachment/att"));
        let blob = resource["blob"].as_str().unwrap();
        assert_eq!(STANDARD.decode(blob).unwrap(), bytes);
        assert!(!sent.to_string().contains(root.to_str().unwrap()));
    }

    settings(root, json!([]));
    let refused = call(
        &engine,
        &mut session,
        "attachment_file",
        json!({"attachment":attachments[0]["id"]}),
    );
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert_eq!(
        refused["result"]["structuredContent"]["error"]["code"],
        "invalid-attachment-text"
    );
}

#[test]
#[cfg(unix)]
fn a_missing_pdf_part_is_named_and_no_attachment_counts_as_a_reference() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    let library = root.join("refs.bib");
    std::fs::write(&library, "@book{atlas2026, title={Invented atlas}, file={atlas.pdf}}").unwrap();
    let program = root.join("invented-ibis");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"refused\":\"unavailable\"}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file", "path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    let chosen = json!([engine.libraries().unwrap().libraries[0].id]);
    let mut session = mcp::Session::default().with_formats(settings(root, chosen));
    let listed = call(&engine, &mut session, "libraries", json!({}));
    assert_eq!(
        listed["result"]["structuredContent"]["libraries"][0]["references"], 1,
        "{listed}"
    );
    let outlined = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachment = &outlined["result"]["structuredContent"]["attachments"][0];
    assert_eq!(attachment["text"], "no-reader", "{outlined}");
    let refused = call(&engine, &mut session, "read", json!({"attachment":attachment["id"]}));
    assert!(
        refused.to_string().contains("lacks the part that reads PDFs"),
        "{refused}"
    );
}

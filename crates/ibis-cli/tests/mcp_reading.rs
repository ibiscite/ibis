//! The attachment tools are offered only for libraries the person named in
//! settings, and every answer labels the text it copies as data.
#![cfg(test)]
use ibis::mcp;
use ibis_engine::test_support::QuoteDesktop;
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
    let path = settings(root, json!([allowed]));
    let local = QuoteDesktop::new(path.clone()).unwrap();
    let mut session = mcp::Session::default()
        .with_formats(path)
        .with_desktop(local.owner.clone());
    let list = mcp::handle(&engine, &mut session, &modern(1, "tools/list", json!({}))).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    let find = tools.iter().find(|tool| tool["name"] == "find").unwrap();
    assert!(find["description"].as_str().unwrap().contains("attachments"));
    assert!(find["inputSchema"]["properties"].get("quotation").is_none());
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
    assert!(local.pending_quote().is_none());
    let quoted = ask(
        "quote",
        json!({"attachment":found["attachment"], "pdf_page":hit["pdf_page"], "quote":hit["quote"]}),
    );
    assert!(quoted.get("location").is_none());
    let offer = local.pending_quote().unwrap();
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

    let location = local.open_quote(&offer).unwrap();
    assert!(local.open_quote(&offer).is_none());
    let work = location.reader_work(&engine, &Cancellation::default()).unwrap();
    // An ambiguous quote must retire a pending action with the very same
    // app and page label. Otherwise that action opens the wrong passage.
    let previous = ask(
        "quote",
        json!({"attachment":id, "pdf_page":1, "quote":"West: flow rose"}),
    );
    assert_eq!(previous["quote"], "West: flow rose");
    let previous_offer = local.pending_quote().unwrap();
    let repeated = ask("quote", json!({"attachment":id, "pdf_page":1, "quote":"flow rose"}));
    let short = repeated["quote"].as_str().unwrap();
    assert!(local.open_quote(&previous_offer).is_none());
    assert!(local.pending_quote().is_none());
    let overlap = ask("quote", json!({"attachment":id, "pdf_page":1, "quote":"ten ten"}));
    assert_eq!(overlap["quote"], "ten ten");
    assert!(local.pending_quote().is_none());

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
    let PreviewResult::Opened(doc) = open(1, work).unwrap() else {
        panic!()
    };
    assert_eq!(doc.source.selected.as_ref(), Some(&doc.source.attachments[1].id));
    assert_eq!(doc.at, Some(2));
    let marked = doc.hit.as_ref().unwrap();
    assert_eq!(marked.place.page, 2);
    assert_eq!(marked.snippet, claim);
    assert_eq!(open(2, reopen(1, words)).err(), Some(PreviewError::Stale));

    // Both experiments contain the same words. Only the longer quote selects one.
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
    let again = ask("quote", json!({"attachment":id, "pdf_page":2, "quote":claim}));
    assert_eq!(again["quote"], claim);
    let pending = local.pending_quote().unwrap();
    std::fs::write(root.join("north.pdf"), invented_pdf(&["A changed trial", claim], None)).unwrap();
    // Matching words on the same page of a replacement file are not sufficient.
    if let Some(location) = local.open_quote(&pending) {
        assert!(location.reader_work(&engine, &Cancellation::default()).is_err());
    }
    assert_eq!(open(7, reopen(physical, words)).err(), Some(PreviewError::Stale));
}

/// Opens one saved row as a desktop started later does: another engine, with no
/// library read yet and nothing left of the assistant's connection.
fn reopen_row(
    engine: Engine,
    library: &std::path::Path,
    saved: &Value,
    row: u32,
) -> Result<std::sync::Arc<ibis_engine::preview::PreviewDocument>, ibis_engine::preview::PreviewError> {
    use ibis_engine::preview::{EvidenceRow, PreviewPool, PreviewResult, PreviewWork};

    let engine = engine
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let pool = PreviewPool::new(env!("CARGO_BIN_EXE_ibis").into()).unwrap();
    let mut reader = pool.session(&engine);
    let view = reader.view().unwrap();
    let work = PreviewWork::OpenEvidence {
        row: EvidenceRow::choose(saved, Some(row)).unwrap(),
        library: Some(ibis_engine::settings::LibrarySetting::Bibtex(library.to_owned())),
        profile: None,
    };
    let job = reader.start(view, 1, work).unwrap();
    match reader.finish(job).unwrap().result? {
        PreviewResult::Opened(document) => Ok(document),
        _ => panic!("the row opened nothing"),
    }
}

#[test]
fn saved_rows_reopen_their_own_units_and_pages_after_the_assistant_has_gone() {
    use ibis_engine::preview::PreviewError;
    use ibis_sources::pdf::invented::invented_pdf;

    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    const LITRES: &str = "The tank held 30 litres at dawn.";
    const PERCENT: &str = "The level fell 30 percent by dusk.";
    const TWICE: &str = "The flow stayed level.";
    let directory = ibis_engine::test_support::scratch().unwrap();
    let root = directory.path();
    let pdf = root.join("tides.pdf");
    let first = format!("{LITRES}\n{PERCENT}\n{TWICE}\n{TWICE}");
    // The second page repeats a whole passage. Printed pages start at 416.
    let pages = [first.as_str(), LITRES];
    std::fs::write(&pdf, invented_pdf(&pages, Some(&[(0, Some("D"), "", 416)]))).unwrap();
    let library = root.join("trials.bib");
    let entry = "@book{tides, title={Invented tides}, author={Lee, Ada}, year={2026}, file={tides.pdf}}";
    std::fs::write(&library, entry).unwrap();

    let saved = {
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
        let id = engine.open_file_id(&library, &Cancellation::default()).unwrap();
        let mut session = mcp::Session::default().with_formats(settings(root, json!([id])));
        let mut ask = |name, arguments| {
            let reply = call(&engine, &mut session, name, arguments);
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            reply["result"]["structuredContent"].clone()
        };
        let attachment = ask("attachments", json!({"ref":"tides"}))["attachments"][0]["id"].clone();
        let mut rows = Vec::new();
        for (page, value, unit, conditions, quote) in [
            (1, "30", "litres", "at dawn", LITRES),
            (1, "30", "percent", "by dusk", PERCENT),
            (2, "30", "litres", "at dawn", LITRES),
            // Checked words can still occur twice on their page.
            (1, "", "", "", TWICE),
            (1, "30", "", "", "30"),
        ] {
            let checked = ask(
                "quote",
                json!({"attachment":attachment, "pdf_page":page, "quote":quote}),
            );
            assert_eq!(checked["quote"], quote);
            assert_eq!(checked["cite_page"], (415 + page).to_string());
            rows.push(json!({
                "row":rows.len() + 1, "source":"Invented tides", "citekey":checked["citekey"],
                "value":value, "unit":unit, "conditions":conditions,
                "attachment":checked["attachment"], "pdf_page":checked["pdf_page"],
                "cite_page":checked["cite_page"], "quote":checked["quote"],
            }));
        }
        Value::Array(rows).to_string()
    };
    // The connection, its engine and every offer are gone. Only text remains,
    // and AI apps may no longer read the library the person opens it from.
    let settings_file = settings(root, json!([]));
    let saved: Value = serde_json::from_str(&saved).unwrap();
    let engine = || Engine::new().unwrap().with_online_settings(settings_file.clone());
    let open = |saved: &Value, row| reopen_row(engine(), &library, saved, row);

    let mut tops = Vec::new();
    for (row, page, quote) in [(1, 1, LITRES), (2, 1, PERCENT), (3, 2, LITRES)] {
        let opened = open(&saved, row).unwrap();
        assert_eq!(opened.at, Some(page));
        let hit = opened.hit.as_ref().unwrap();
        assert_eq!((hit.place.page, hit.snippet.as_str()), (page, quote));
        tops.push(hit.rects[0].top);
    }
    // The same number with another unit is marked on its own line.
    assert!(tops[0] < tops[1]);
    // Neither repeated words nor a repeated number names one passage.
    for row in [4, 5] {
        assert_eq!(open(&saved, row).err(), Some(PreviewError::Stale));
    }
    // Another row's page, or the printed page in place of the PDF's own.
    for page in [2, 416] {
        let mut wrong = saved.clone();
        wrong[1]["pdf_page"] = json!(page);
        assert_eq!(open(&wrong, 2).err(), Some(PreviewError::Stale));
    }
    // Another library does not have the row.
    let other = root.join("other.bib");
    std::fs::write(&other, entry).unwrap();
    assert!(matches!(
        reopen_row(engine(), &other, &saved, 1),
        Err(PreviewError::Source(error)) if error.code == ibis_core::contract::ErrorCode::NotFound
    ));
    // A replacement keeps the words and pages but is not the PDF that was read.
    std::fs::write(&pdf, invented_pdf(&[pages[0], pages[1], "Afterword"], None)).unwrap();
    for row in [1, 2, 3] {
        assert_eq!(open(&saved, row).err(), Some(PreviewError::Stale));
    }
}

#[test]
fn a_saved_row_asks_again_whether_ibis_may_read_outside_the_library() {
    use ibis_engine::preview::PreviewError;

    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let directory = ibis_engine::test_support::scratch().unwrap();
    let root = directory.path();
    std::fs::create_dir(root.join("library")).unwrap();
    std::fs::write(
        root.join("outside.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&["The tank held 30 litres."], None),
    )
    .unwrap();
    let library = root.join("library/refs.bib");
    std::fs::write(&library, "@book{tides, title={Invented tides}, file={../outside.pdf}}").unwrap();
    let path = root.join("settings.json");
    let allow = |outside: bool| {
        let saved = json!({"schema_version":2, "attachment_text_outside_library":outside});
        std::fs::write(&path, saved.to_string()).unwrap();
    };
    allow(true);
    let engine = || Engine::new().unwrap().with_online_settings(path.clone());
    let reading = engine()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    reading.open_file_id(&library, &Cancellation::default()).unwrap();
    let request = serde_json::from_value(json!({"item":{"by":"key","value":"tides"}})).unwrap();
    let listed = reading.outline(&request, &Cancellation::default()).unwrap();
    let saved = json!({
        "row":1, "attachment":listed.value.attachments[0].id, "pdf_page":1, "quote":"The tank held 30 litres.",
    });
    assert_eq!(reopen_row(engine(), &library, &saved, 1).unwrap().at, Some(1));
    allow(false);
    assert!(matches!(
        reopen_row(engine(), &library, &saved, 1),
        Err(PreviewError::Source(error))
            if error.reason == Some(ibis_core::contract::ErrorReason::AttachmentOutsideLibrary)
    ));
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
    // Without permission only the presence of attachments and the switch are shared.
    let mut closed = mcp::Session::default().with_formats(settings(root, json!([])));
    let shown = call(&engine, &mut closed, "show", json!({"ref":"atlas2026"}))["result"].take();
    assert!(shown["structuredContent"].get("files").is_none(), "{shown}");
    assert_eq!(shown["structuredContent"]["files_readable"], false);
    assert!(shown["content"].to_string().contains("AI Apps › Read files"), "{shown}");
    assert!(!shown.to_string().contains("atlas.pdf"));
    let chosen = json!([engine.libraries().unwrap().libraries[0].id]);
    let path = settings(root, chosen);
    let local = QuoteDesktop::new(path.clone()).unwrap();
    let mut session = mcp::Session::default()
        .with_formats(path)
        .with_desktop(local.owner.clone());
    let shown = call(&engine, &mut session, "show", json!({"ref":"atlas2026"}));
    assert_eq!(shown["result"]["structuredContent"]["files_readable"], true, "{shown}");
    assert_eq!(shown["result"]["structuredContent"]["files"], 1);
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
    assert!(passage.get("exact").is_none());
    let changed = call(
        &engine,
        &mut session,
        "find",
        json!({"attachment":attachment, "query":"An invented bronze lantern"}),
    );
    assert_eq!(changed["result"]["structuredContent"]["passages"], json!([]));
    let refused = call(
        &engine,
        &mut session,
        "quote",
        json!({"attachment":attachment, "pdf_page":2, "quote":"An invented bronze lantern"}),
    );
    assert_eq!(refused["result"]["isError"], true);
    assert!(local.pending_quote().is_none());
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
    let old = local.pending_quote().unwrap();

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

    let current = local.pending_quote().unwrap();
    assert!(local.open_quote(&old).is_none());
    let other = QuoteDesktop::new(root.join("other-settings.json")).unwrap();
    assert!(other.open_quote(&current).is_none());
    assert!(local.open_quote(&current).is_some());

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
    let click = local.pending_quote().unwrap();
    let refused = call(&engine, &mut session, "quote", arguments.clone());
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let error = &refused["result"]["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid-attachment-text");
    assert_eq!(error["recovery"]["action"], "review-settings");
    assert!(!refused.to_string().contains("brass lantern"));
    let log = ibis_engine::settings::agent_access::activity(owner.path(), "manual");
    assert!(!log[0].succeeded && log[1].succeeded);
    assert!(log.iter().all(|event| event.query.is_none()));
    assert!(!serde_json::to_string(&log).unwrap().contains("brass lantern"));
    let location = local.open_quote(&click).unwrap();
    assert!(local.open_quote(&click).is_none());
    assert!(matches!(
        location.reader_work(&engine, &Cancellation::default()).unwrap(),
        ibis_engine::preview::PreviewWork::OpenQuote { pdf_page: 2, quote, .. } if quote == "brass lantern"
    ));
    assert!(!std::fs::read_to_string(owner.path()).unwrap().contains("brass lantern"));

    let allow_once = || {
        ibis_engine::settings::native::set_key(
            &owner,
            "attachment_text_once",
            json!([engine.libraries().unwrap().libraries[0].id]),
        )
        .unwrap()
    };
    for (tool, input) in [
        ("quote", json!({"attachment":attachment, "quote":"missing words"})),
        ("read", json!({"attachment":attachment, "first_page":2})),
    ] {
        allow_once();
        let answer = call(&engine, &mut session, tool, input);
        assert_eq!(answer["result"]["isError"], tool == "quote");
        assert!(local.pending_quote().is_none());
        let refused = call(&engine, &mut session, "quote", arguments.clone());
        assert_eq!(
            refused["result"]["structuredContent"]["error"]["code"],
            "invalid-attachment-text"
        );
    }
    allow_once();
    call(&engine, &mut session, "quote", arguments.clone());
    let cancelled = local.pending_quote().unwrap();
    ibis_engine::settings::native::set_key(&owner, "attachment_text_once", json!([])).unwrap();
    assert!(local.open_quote(&cancelled).is_none());

    // A clean EOF drains requests, but even a late answer cannot leave a
    // pending offer behind in a surviving copy of the connection.
    allow_once();
    let request = modern(9, "tools/call", json!({"name":"quote","arguments":arguments})).to_string();
    let mut output = Vec::new();
    mcp::serve(&engine, session.clone(), request.as_bytes(), &mut output).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap()["result"]["isError"],
        false
    );
    assert!(local.pending_quote().is_none());
}

#[test]
fn pdf_indexing_reports_only_the_requested_reference_to_ai_apps() {
    let directory = ibis_engine::test_support::scratch().unwrap();
    let root = directory.path();
    // Keep both jobs waiting, independent of the PDF reader installed here.
    let queue = root.join("index");
    std::fs::create_dir(&queue).unwrap();
    let worker = ibis_os::atomic_file::open_private(&queue.join("worker.lock")).unwrap();
    worker.try_lock().unwrap();
    let reader = ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()).with_index(queue, None);
    let engine = Engine::new().unwrap().without_file_watches().with_pdf_reader(reader);
    let cancel = Cancellation::default();
    let open = |key: &str| {
        let path = root.join(format!("{key}.bib"));
        std::fs::write(
            &path,
            format!("@book{{{key},title={{Invented {key}}},file={{{key}.pdf}}}}"),
        )
        .unwrap();
        std::fs::write(root.join(format!("{key}.pdf")), b"%PDF-1.7\n").unwrap();
        engine.open_file_id(&path, &cancel).unwrap()
    };
    open("private");
    let allowed = open("shared");
    let mut session = mcp::Session::default().with_formats(settings(root, json!([allowed])));
    let personal = engine
        .dispatch(
            Method::IndexPdfs,
            &json!({"item":{"by":"key","value":"private"}}),
            &cancel,
        )
        .unwrap();
    assert_eq!(personal.data["progress"]["waiting"], 1);
    let status = call(&engine, &mut session, "index_status", json!({}));
    assert_eq!(status["error"]["code"], -32602, "{status}");
    let list = mcp::handle(&engine, &mut session, &modern(1, "tools/list", json!({}))).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(!tools.iter().any(|tool| tool["name"] == "index_status"));
    let index = tools.iter().find(|tool| tool["name"] == "index_pdfs").unwrap();
    let schema = &index["outputSchema"]["oneOf"][0];
    assert!(schema["properties"].get("progress").is_none());
    assert_eq!(
        schema["required"],
        json!(["queued", "already_queued_or_indexed", "unavailable", "message"])
    );

    let denied = call(&engine, &mut session, "index_pdfs", json!({"ref":"private"}));
    assert!(
        denied["result"]["content"].to_string().contains("AI Apps › Read files"),
        "{denied}"
    );
    let reply = call(&engine, &mut session, "index_pdfs", json!({"ref":"shared"}));
    let message = "PDFs · 1 queued, 0 already queued or indexed, 0 unavailable.";
    assert_eq!(reply["result"]["content"][0]["text"], message, "{reply}");
    assert_eq!(
        reply["result"]["structuredContent"],
        json!({"queued":1, "already_queued_or_indexed":0, "unavailable":0, "message":message})
    );
    let files = call(&engine, &mut session, "attachments", json!({"ref":"shared"}));
    assert_eq!(
        files["result"]["structuredContent"]["attachments"][0]["text"],
        "indexing"
    );
    assert!(
        files["result"]["content"]
            .to_string()
            .contains("Try attachments again later")
    );
    let status = engine.dispatch(Method::IndexStatus, &json!({}), &cancel).unwrap();
    assert_eq!(status.data["waiting"], 2);
}

#[test]
fn switched_off_pdfs_give_the_same_notice_for_one_or_many_on_hits_and_misses() {
    let notices = |files: &str, count: usize| {
        let home = ibis_engine::test_support::scratch().unwrap();
        let library = home.path().join("refs.bib");
        std::fs::write(
            &library,
            format!("@book{{atlas,title={{Northern coast}},file={{{files}}}}}\n@book{{sea,title={{Northern sea}}}}"),
        )
        .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file_id(&library, &cancel).unwrap();
        let request = serde_json::from_value(json!({"query":"coast"})).unwrap();
        assert_eq!(engine.search(&request, &cancel).unwrap().unread[0].count, Some(count));
        let mut session = mcp::Session::default().with_formats(settings(home.path(), json!([])));
        let mut notices = Vec::new();
        for (query, field, hits) in [("coast", "guidance", 1), ("unmatchedword", "empty_message", 0)] {
            let reply = call(&engine, &mut session, "search", json!({"query":query}));
            let result = &reply["result"];
            let data = &result["structuredContent"];
            assert_eq!(data["hits"].as_array().unwrap().len(), hits);
            assert_eq!(data["complete"], true);
            assert_eq!(data["unread"], json!([{"reason":"switched-off"}]));
            let notice = data[field].as_str().unwrap();
            assert!(notice.contains("skips PDFs") && notice.contains("Settings › AI Apps › Read files"));
            assert!(result["content"][0]["text"].as_str().unwrap().contains(notice));
            notices.push(notice.to_owned());
        }
        let limited = call(&engine, &mut session, "search", json!({"query":"Northern","limit":1}));
        let data = &limited["result"]["structuredContent"];
        assert_eq!(data["complete"], false);
        assert_eq!(data["more_matches"], true);
        assert_eq!(data["unread"], json!([{"reason":"switched-off"}]));
        let text = limited["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("more match") && text.contains("skips PDFs"), "{text}");
        let shown = call(&engine, &mut session, "show", json!({"ref":"atlas"}));
        let data = &shown["result"]["structuredContent"];
        assert_eq!(data["files_readable"], false);
        assert!(data.get("files").is_none());
        notices.push(data["guidance"].as_str().unwrap().to_owned());
        notices
    };
    assert_eq!(notices(":a.pdf:PDF", 1), notices(":a.pdf:PDF;:b.pdf:PDF;:c.pdf:PDF", 3));
}

#[test]
fn search_rejected_file_cannot_change_completeness_or_the_last_visible_row() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = ibis_engine::test_support::scratch().unwrap();
    let library = home.path().join("refs.bib");
    let file = home.path().join("atlas.pdf");
    std::fs::write(
        &file,
        ibis_sources::pdf::invented::invented_pdf(&["Amber lantern."], None),
    )
    .unwrap();
    std::fs::write(
        &library,
        "@book{atlas,title={Atlas},file={atlas.pdf}}\n@book{map,title={Amber map}}",
    )
    .unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let cancel = Cancellation::default();
    engine.open_file_id(&library, &cancel).unwrap();
    let id = engine.libraries().unwrap().libraries[0].id.clone();
    let path = settings(home.path(), json!([id]));
    let mut session = mcp::Session::default().with_formats(path);
    let mut search = |query: &str| {
        call(&engine, &mut session, "search", json!({"query":query,"limit":1}))["result"]["structuredContent"].take()
    };
    assert_eq!(search("lantern")["hits"].as_array().unwrap().len(), 1);
    std::fs::remove_file(file).unwrap();
    assert_eq!(search("lantern"), search("telescope"));
    let visible = search("amber");
    assert_eq!(visible["complete"], true, "{visible}");
    assert_eq!(visible["hits"].as_array().unwrap().len(), 1);
}

#[test]
fn a_suggestion_cannot_hide_a_new_exact_match_in_another_pdf() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = ibis_engine::test_support::scratch().unwrap();
    let root = home.path();
    let library = root.join("birds.bib");
    std::fs::write(
        &library,
        "@book{a,title={Atlas},file={a.pdf}}\n@book{b,title={Journal},file={b.pdf}}",
    )
    .unwrap();
    let write = |file: &str, text: &str| {
        let bytes = ibis_sources::pdf::invented::invented_pdf(&[text], None);
        std::fs::write(root.join(file), bytes).unwrap();
    };
    write("a.pdf", "Nesting gulls shelter from winter storms.");
    write("b.pdf", "Amber lantern.");
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let cancel = Cancellation::default();
    engine.open_file_id(&library, &cancel).unwrap();
    let granted = std::collections::BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
    let words = "The gull nests were sheltered during the winter gales";
    let query = serde_json::from_value(json!({"query":words})).unwrap();
    let search = || engine.search_for_mcp(&query, &granted, &cancel).unwrap();
    let near = search();
    assert!(near.complete && near.hits.is_empty());
    assert_eq!(near.closest_passages.len(), 1);
    write("b.pdf", words);
    let changed = search();
    assert!(!changed.complete && !changed.unread.is_empty());
    let fresh = search();
    assert!(fresh.complete && fresh.unread.is_empty());
    assert_eq!(fresh.hits.len(), 1);
}

#[test]
fn agent_search_rechecks_bytes_even_if_the_file_stamp_is_restored() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = ibis_engine::test_support::scratch().unwrap();
    let library = home.path().join("refs.bib");
    let file = home.path().join("atlas.pdf");
    let bytes = ibis_sources::pdf::invented::invented_pdf(&["Amber lantern."], None);
    std::fs::write(&file, &bytes).unwrap();
    let modified = file.metadata().unwrap().modified().unwrap();
    std::fs::write(&library, "@book{atlas,title={Atlas},file={atlas.pdf}}").unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let cancel = Cancellation::default();
    engine.open_file_id(&library, &cancel).unwrap();
    let granted = std::collections::BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
    let request = serde_json::from_value(json!({"query":"lantern"})).unwrap();
    assert_eq!(
        engine.search_for_mcp(&request, &granted, &cancel).unwrap().hits.len(),
        1
    );
    let changed = ibis_sources::pdf::invented::invented_pdf(&["Azure glacier."], None);
    let replace = |replacement: &[u8]| {
        assert_eq!(replacement.len(), bytes.len());
        std::fs::write(&file, replacement).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    };
    replace(&changed);
    let rejected = engine.search_for_mcp(&request, &granted, &cancel).unwrap();
    assert!(rejected.hits.is_empty());
    assert!(!rejected.complete && !rejected.unread.is_empty());
    let query = serde_json::from_value(json!({"query":"glacier"})).unwrap();
    let fresh = engine.search_for_mcp(&query, &granted, &cancel).unwrap();
    assert_eq!(fresh.hits.len(), 1);
    assert!(fresh.complete && fresh.unread.is_empty());

    // A miss also depends on the old index. Don't report it as definitive.
    replace(&ibis_sources::pdf::invented::invented_pdf(&["Ocean seabird."], None));
    let query = serde_json::from_value(json!({"query":"seabird"})).unwrap();
    let changed = engine.search_for_mcp(&query, &granted, &cancel).unwrap();
    assert!(changed.hits.is_empty() && !changed.complete && !changed.unread.is_empty());
    assert_eq!(engine.search_for_mcp(&query, &granted, &cancel).unwrap().hits.len(), 1);
}

#[cfg(unix)]
fn revoking_reader(root: &std::path::Path) -> (Engine, mcp::Session) {
    use std::os::unix::fs::PermissionsExt;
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
    (engine, mcp::Session::default().with_formats(path))
}

#[cfg(unix)]
#[test]
fn two_connections_from_the_same_app_keep_separate_reader_offers() {
    let directory = tempfile::tempdir().unwrap();
    let (engine, session) = revoking_reader(directory.path());
    let local = QuoteDesktop::new(directory.path().join("settings.json")).unwrap();
    let mut first = session.with_desktop(local.owner.clone());
    let mut second = mcp::Session::default()
        .with_formats(local.owner.path().to_owned())
        .with_desktop(local.owner.clone());
    let outline = call(&engine, &mut first, "attachments", json!({"ref":"atlas2026"}));
    let attachment = &outline["result"]["structuredContent"]["attachments"][0]["id"];
    let offer = |session: &mut mcp::Session| {
        let reply = call(
            &engine,
            session,
            "quote",
            json!({"attachment":attachment,"quote":"lantern"}),
        );
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        local.pending_quote().unwrap()
    };
    let older = offer(&mut first);
    let newer = offer(&mut second);
    assert_ne!(older, newer);
    assert!(local.open_quote(&older).is_none());
    drop(second);
    assert_eq!(local.pending_quote().as_deref(), Some(older.as_str()));
    assert!(local.open_quote(&newer).is_none());
    assert!(local.open_quote(&older).is_some());
}

#[cfg(unix)]
#[test]
fn closing_the_mcp_stream_withdraws_a_delivered_quote_from_every_session_copy() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let directory = tempfile::tempdir().unwrap();
    let (engine, mut session) = revoking_reader(directory.path());
    let outline = call(&engine, &mut session, "attachments", json!({"ref":"atlas2026"}));
    let attachment = &outline["result"]["structuredContent"]["attachments"][0]["id"];
    let owner = ibis_engine::settings::Owner::open(directory.path().join("settings.json"));
    ibis_engine::settings::native::set_key(
        &owner,
        "attachment_text_once",
        json!([engine.libraries().unwrap().libraries[0].id]),
    )
    .unwrap();
    let (mut client, peer) = UnixStream::pair().unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let local = QuoteDesktop::new(directory.path().join("settings.json")).unwrap();
    let session = session.with_desktop(local.owner.clone());
    let server = std::thread::spawn(move || mcp::serve(&engine, session, BufReader::new(&peer), &peer));
    // The second reply proves the worker has finished publishing the first.
    for id in [1, 2] {
        let request = modern(
            id,
            "tools/call",
            json!({"name":"quote","arguments":{"attachment":attachment,"quote":"lantern"}}),
        );
        writeln!(client, "{request}").unwrap();
    }
    let mut replies = BufReader::new(&client).lines();
    for refused in [false, true] {
        let answer: Value = serde_json::from_str(&replies.next().unwrap().unwrap()).unwrap();
        assert_eq!(answer["result"]["isError"], refused, "{answer}");
    }
    let offer = local.pending_quote().unwrap();
    drop(client);
    server.join().unwrap().unwrap();
    assert!(local.pending_quote().is_none());
    assert!(local.open_quote(&offer).is_none());
}

#[cfg(unix)]
#[test]
fn search_refuses_a_withdrawn_grant_even_for_a_miss() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (engine, mut session) = revoking_reader(root);
    std::fs::write(root.join("revoke"), "").unwrap();
    let reply = call(&engine, &mut session, "search", json!({"query":"absent"}));
    assert_eq!(
        reply["result"]["structuredContent"]["error"]["code"], "invalid-attachment-text",
        "{reply}"
    );
}

#[cfg(unix)]
#[test]
fn revocation_during_extraction_discards_the_entire_quote_reply() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (engine, session) = revoking_reader(root);
    let local = QuoteDesktop::new(root.join("settings.json")).unwrap();
    let mut session = session.with_desktop(local.owner.clone());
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
    assert!(local.pending_quote().is_none());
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

#[test]
fn linked_zotero_text_needs_the_same_permission_in_hits_and_passages() {
    let directory = tempfile::tempdir().unwrap();
    let linked = directory.path().join("outside.pdf");
    std::fs::write(&linked, b"%PDF-1.7\n").unwrap();
    let server = crate::zotero_support::Server::new();
    {
        let mut file = server.attachment.lock().unwrap();
        file["data"]["linkMode"] = json!("linked_file");
        file["data"]["path"] = json!(linked);
    }
    let sentence = "Nesting gulls shelter from winter storms.";
    server.fulltext.lock().unwrap()["content"] = json!(sentence);
    let cancel = Cancellation::default();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let id = engine.libraries().unwrap().libraries[0].id.clone();
    let path = settings(directory.path(), json!([id]));
    let engine = engine.with_online_settings(path.clone());
    let exact = "nesting gulls shelter";
    let memory = "The gull nests were sheltered during the winter gales";
    for outside in [false, true, false] {
        std::fs::write(
            &path,
            json!({"schema_version":2,"attachment_text":[id],
            "attachment_text_outside_library":outside})
            .to_string(),
        )
        .unwrap();
        let mut session = mcp::Session::default().with_formats(path.clone());
        for (query, list) in [(memory, "closest_passages"), (exact, "hits")] {
            let reply = call(&engine, &mut session, "search", json!({"query":query}));
            let result = &reply["result"];
            assert_eq!(result["isError"], false, "{reply}");
            let data = &result["structuredContent"];
            assert_eq!(data[list].as_array().unwrap().len(), usize::from(outside), "{reply}");
            if !outside {
                assert_eq!(data["hits"], json!([]));
                assert_eq!(data["closest_passages"], json!([]));
                assert!(!reply.to_string().contains(sentence));
            } else if query == memory {
                assert_eq!(data[list][0]["sentence"], sentence);
                assert!(result["content"].to_string().contains(sentence));
            }
        }
        if outside {
            // The same grant and parent no longer name the file we read.
            server.attachment.lock().unwrap()["data"]["linkMode"] = json!("linked_url");
            server.requests.lock().unwrap().clear();
            for (query, count) in [("Invented atlas", 1), ("zirconium", 0)] {
                let answer = call(&engine, &mut session, "search", json!({"query":query}));
                let result = &answer["result"];
                assert_eq!(result["isError"], false, "{answer}");
                assert_eq!(result["structuredContent"]["hits"].as_array().unwrap().len(), count);
            }
            assert!(
                !server
                    .requests
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|line| line.contains("/children") || line.contains("/fulltext"))
            );
            for query in [exact, memory] {
                let stale = call(&engine, &mut session, "search", json!({"query":query}));
                assert_eq!(stale["result"]["isError"], false, "{stale}");
                assert_eq!(stale["result"]["structuredContent"]["hits"], json!([]));
                assert_eq!(stale["result"]["structuredContent"]["closest_passages"], json!([]));
                assert!(!stale.to_string().contains(sentence));
            }
            server.attachment.lock().unwrap()["data"]["linkMode"] = json!("linked_file");
        }
    }
}

#[cfg(unix)]
#[test]
fn search_revocation_stops_the_queue_and_cache_but_not_personal_reading() {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let home = ibis_engine::test_support::scratch().unwrap();
    if std::env::var_os("IBIS_REVOKE_TEST").is_none() {
        let profile = ibis_engine::test_support::TestHome::new().unwrap();
        let status = profile
            .command(std::env::current_exe().unwrap())
            .env("IBIS_REVOKE_TEST", "1")
            .args([
                "--exact",
                "mcp_reading::search_revocation_stops_the_queue_and_cache_but_not_personal_reading",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let root = home.path();
    let library = root.join("books.bib");
    fs::write(
        &library,
        "@book{atlas,title={Atlas},file={:first.pdf:PDF;:second.pdf:PDF}}",
    )
    .unwrap();
    for file in ["first.pdf", "second.pdf"] {
        fs::write(root.join(file), format!("%PDF-1.7\n{file}")).unwrap();
    }
    let reader = |name: &str, script: &str| {
        let file = root.join(name);
        fs::write(&file,format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n{script}\nprintf '{{\"read\":{{\"pages\":1,\"labels\":null,\"text\":[\"Brass lantern.\"]}}}}'\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
        ibis_sources::pdf::PdfReader::new(file)
    };
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(reader("agent", "cat >> attempts\nprintf '{}' > settings.json"));
    let personal = engine.clone().with_pdf_reader(reader(
        "person",
        // A failed test can remove its scratch directory without ever writing resume.
        "cat >/dev/null
touch started || exit 1
left=1000
while [ ! -f resume ]; do
    [ -f started ] && [ \"$left\" -gt 0 ] || exit 1
    left=$((left - 1))
    sleep 0.02
done
echo read >> personal",
    ));
    let cancel = Cancellation::default();
    engine.open_file_id(&library, &cancel).unwrap();
    let path = settings(root, json!([engine.libraries().unwrap().libraries[0].id]));
    let mut session = mcp::Session::default().with_formats(path);
    let query = serde_json::from_value(json!({"query":"lantern"})).unwrap();
    personal.search(&query, &cancel).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while !root.join("started").exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    let reply = call(&engine, &mut session, "search", json!({"query":"lantern"}));
    let cache = ibis_sources::identity::cache_dir().unwrap().join("pdf-words");
    let writes = fs::read_dir(cache).unwrap().count();
    fs::write(root.join("resume"), "").unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(
        fs::read_to_string(root.join("attempts"))
            .unwrap()
            .matches("%PDF")
            .count(),
        1
    );
    assert_eq!(writes, 0);
    while personal.search(&query, &cancel).unwrap().hits.is_empty() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read_to_string(root.join("personal")).unwrap().lines().count(), 2);
}

fn changed_pdf_search(agent: bool) {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = ibis_engine::test_support::scratch().unwrap();
    let root = home.path();
    let library = root.join("birds.bib");
    fs::write(
        &library,
        "@book{atlas,title={Atlas},file={:atlas.pdf:PDF;:later.pdf:PDF}}",
    )
    .unwrap();
    let pdf = |file: &str, text: &str| {
        fs::write(
            root.join(file),
            ibis_sources::pdf::invented::invented_pdf(&[text], None),
        )
        .unwrap()
    };
    pdf("atlas.pdf", "Amber lantern.");
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let cancel = Cancellation::default();
    engine.open_file_id(&library, &cancel).unwrap();
    let path = settings(root, json!([engine.libraries().unwrap().libraries[0].id]));
    let mut session = mcp::Session::default().with_formats(path);
    let mut found = |word: &str| {
        let args = json!({"query":word});
        if agent {
            let result = call(&engine, &mut session, "search", args);
            !result["result"]["structuredContent"]["hits"]
                .as_array()
                .unwrap()
                .is_empty()
        } else {
            !engine
                .search(&serde_json::from_value(args).unwrap(), &cancel)
                .unwrap()
                .hits
                .is_empty()
        }
    };
    let mut wait = |word: &str| {
        let end = Instant::now() + Duration::from_secs(12);
        while !found(word) {
            assert!(Instant::now() < end, "missing {word}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait("lantern");
    pdf("atlas.pdf", "Winter glacier on the ridge.");
    wait("glacier");
    pdf("later.pdf", "Coastal telescope.");
    wait("telescope");
    assert!(!found("lantern"));
    assert!(found("glacier"));
}

#[test]
fn search_refreshes_changed_pdfs_for_the_person() {
    changed_pdf_search(false);
}
#[test]
fn search_refreshes_changed_pdfs_for_an_agent() {
    changed_pdf_search(true);
}

#[test]
fn live_zotero_search_stops_before_the_next_attachment_when_outside_access_is_withdrawn() {
    use std::{
        fs,
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };
    let home = tempfile::tempdir().unwrap();
    let server = crate::zotero_support::Server::with_pdfs(2);
    let linked = home.path().join("linked.pdf");
    fs::write(&linked, b"%PDF-1.7\n").unwrap();
    {
        let mut file = server.attachment.lock().unwrap();
        file["data"]["linkMode"] = json!("linked_file");
        file["data"]["path"] = json!(linked);
    }
    server.pause_fulltext.store(true, Ordering::Release);
    let engine = Engine::with_zotero_port(server.port).unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-zotero"}),
            &Cancellation::default(),
        )
        .unwrap();
    let id = engine.libraries().unwrap().libraries[0].id.clone();
    let path = home.path().join("settings.json");
    let grant = |outside: bool| {
        fs::write(
            &path,
            json!({"schema_version":2,"attachment_text":[id],"attachment_text_outside_library":outside}).to_string(),
        )
        .unwrap()
    };
    grant(true);
    let engine = engine.with_online_settings(path.clone());
    let calls = || {
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.contains("/fulltext "))
            .count()
    };
    let settings = path.clone();
    let search = std::thread::spawn(move || {
        let mut session = mcp::Session::default().with_formats(settings);
        call(&engine, &mut session, "search", json!({"query":"lantern"}))
    });
    let end = Instant::now() + Duration::from_secs(5);
    while calls() == 0 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    grant(false);
    server.pause_fulltext.store(false, Ordering::Release);
    let reply = search.join().unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(calls(), 1);
}

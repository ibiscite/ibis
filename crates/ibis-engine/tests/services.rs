#![cfg(test)]
use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, Method, request::*};
use serde_json::json;
use std::sync::Arc;

fn case() -> GoldenCase {
    serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap()
}
#[test]
fn typed_methods_and_dispatch_share_one_snapshot() {
    let case = case();
    let engine = Engine::from_snapshot(Arc::new(case.library.clone()));
    let cancel = Cancellation::default();
    let search = SearchRequest {
        display: None,
        context: None,
        tag: None,
        collection: None,
        interpret_locator: false,
        query: "signals".into(),
        limit: 10,
        libraries: None,
    };
    let typed = engine.search(&search, &cancel).unwrap();
    let dispatched = engine
        .dispatch(Method::Search, &serde_json::to_value(search).unwrap(), &cancel)
        .unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), dispatched.data);
    let shown = engine
        .show(&ShowRequest {
            item: ItemSelector::Key("Example2026".into()),
        })
        .unwrap();
    assert_eq!(shown, *case.library.objects()[0]);
    let mut cited = engine.cite(&case.request, &cancel).unwrap();
    cited.receipt = None; // Formatting seeds predate request-specific evidence.
    assert_eq!(cited, *case.expected.data().unwrap());
    assert_eq!(engine.libraries().unwrap().libraries.len(), 1);
    assert_eq!(
        engine
            .dispatch(Method::Call, &json!({"method":"call","params":null}), &cancel)
            .unwrap_err()
            .code,
        ErrorCode::BadInput
    );
    assert_eq!(
        engine
            .dispatch(Method::Search, &json!({"query":"x","private":"payload"}), &cancel)
            .unwrap_err()
            .code,
        ErrorCode::BadInput
    );
    cancel.cancel();
    assert_eq!(
        engine
            .search(
                &SearchRequest {
                    display: None,
                    context: None,
                    tag: None,
                    collection: None,
                    interpret_locator: false,
                    query: "x".into(),
                    limit: 1,
                    libraries: None
                },
                &cancel
            )
            .unwrap_err()
            .code,
        ErrorCode::Cancelled
    );
}

#[test]
fn pasted_search_is_ordered_unlimited_and_reports_missing_keys() {
    let case = case();
    let LibraryObject::Record(base) = case.library.objects()[0].object.clone() else {
        panic!("record")
    };
    let objects = (0..205)
        .map(|n| {
            let mut record = base.clone();
            record.id.key = format!("key{n}");
            record.citation_keys[0].value = record.id.key.clone();
            LibraryObject::Record(record)
        })
        .collect();
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()));
    let query = (0..205).rev().map(|n| format!("@key{n}")).collect::<Vec<_>>().join(" ");
    let request = SearchRequest {
        display: None,
        context: None,
        query: format!("{query} @absent"),
        limit: 1,
        libraries: None,
        tag: None,
        collection: None,
        interpret_locator: true,
    };
    let cancel = Cancellation::default();
    let reply = engine.search(&request, &cancel).unwrap();
    assert!(reply.complete);
    assert_eq!(reply.hits.len(), 205);
    assert_eq!(reply.hits[0].item.object.id().key, "key204");
    assert_eq!(reply.hits[204].item.object.id().key, "key0");
    assert_eq!(reply.list.as_ref().unwrap().missing, ["absent"]);
    assert_eq!(
        serde_json::to_value(reply).unwrap(),
        engine
            .dispatch(Method::Search, &serde_json::to_value(&request).unwrap(), &cancel)
            .unwrap()
            .data
    );
    let empty = engine
        .search(
            &SearchRequest {
                display: None,
                context: None,
                libraries: Some(vec![]),
                ..request
            },
            &cancel,
        )
        .unwrap();
    assert!(empty.hits.is_empty());
    assert_eq!(empty.list.unwrap().missing.len(), 206);
}

#[test]
fn refresh_keeps_old_snapshots_and_refuses_ambiguous_keys() {
    let case = case();
    let engine = Engine::from_snapshot(Arc::new(case.library.clone()));
    let old = engine.snapshot().unwrap();
    let LibraryObject::Record(mut record) = old.objects()[0].object.clone() else {
        panic!("record")
    };
    let library = LibraryId::digest(b"another synthetic library");
    record.id.library = library.clone();
    let second = Arc::new(Snapshot::new(vec![LibraryObject::Record(record)]).unwrap());
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            library.clone(),
            ibis_core::contract::LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            (*second).clone(),
        ))
        .unwrap();
    assert_eq!(old.objects().len(), 1);
    assert_eq!(engine.snapshot().unwrap().objects().len(), 2);
    assert_eq!(
        engine
            .show(&ShowRequest {
                item: ItemSelector::Key("Example2026".into())
            })
            .unwrap_err()
            .code,
        ErrorCode::BadInput
    );
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            library,
            ibis_core::contract::LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            Snapshot::new(vec![]).unwrap(),
        ))
        .unwrap();
    assert!(
        engine
            .show(&ShowRequest {
                item: ItemSelector::Key("Example2026".into())
            })
            .is_ok()
    );
}

#[test]
fn a_named_missing_library_is_not_silently_an_empty_search() {
    let engine = Engine::new().unwrap();
    let mut request = SearchRequest {
        display: None,
        context: None,
        tag: None,
        collection: None,
        interpret_locator: false,
        query: "synthetic".into(),
        limit: 10,
        libraries: Some(vec![LibraryId::digest(b"missing synthetic scope")]),
    };
    assert_eq!(
        engine.search(&request, &Cancellation::default()).unwrap_err().code,
        ErrorCode::NotFound
    );
    request.libraries = Some(vec![]);
    assert!(
        engine
            .search(&request, &Cancellation::default())
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn a_slow_subscriber_wakes_to_current_state_without_blocking_publications() {
    let engine = Engine::new().unwrap();
    let events = engine.subscribe(|| {}).unwrap();
    let newest = Arc::new(case().library);
    let library = newest.objects()[0].object.id().library.clone();
    let publishing = engine.clone();
    let latest = newest.clone();
    let (completed, done) = std::sync::mpsc::channel();
    let publisher = std::thread::spawn(move || {
        for _ in 0..40 {
            publishing
                .publish_library(&ibis_sources::LoadedLibrary::new(
                    library.clone(),
                    ibis_core::contract::LibraryKind::Snapshot,
                    ibis_engine::SourceCapability::SNAPSHOT,
                    Snapshot::new(vec![]).unwrap(),
                ))
                .unwrap();
        }
        publishing
            .publish_library(&ibis_sources::LoadedLibrary::new(
                library,
                ibis_core::contract::LibraryKind::Snapshot,
                ibis_engine::SourceCapability::SNAPSHOT,
                (*latest).clone(),
            ))
            .unwrap();
        completed.send(()).unwrap();
    });
    // The publisher must finish while the subscriber leaves its single wake queued.
    done.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    publisher.join().unwrap();
    let changes = events.drain();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].sequence, 42);
    assert_eq!(engine.snapshot().unwrap().fingerprints(), newest.fingerprints());

    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            newest.objects()[0].object.id().library.clone(),
            ibis_core::contract::LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            Snapshot::new(vec![]).unwrap(),
        ))
        .unwrap();
    assert_eq!(events.drain().len(), 1);
    assert!(engine.snapshot().unwrap().objects().is_empty());
}

#[test]
fn library_subscriptions_are_limited_and_drop_releases_a_slot() {
    let engine = Engine::new().unwrap();
    let mut events: Vec<_> = (0..64).map(|_| engine.subscribe(|| {}).unwrap()).collect();
    assert!(matches!(engine.subscribe(|| {}), Err(error) if error.code == ErrorCode::ResourceLimit));
    drop(events.pop());
    events.push(engine.subscribe(|| {}).unwrap());
    assert!(matches!(engine.subscribe(|| {}), Err(error) if error.code == ErrorCode::ResourceLimit));
}

#[test]
fn bundled_styles_are_available_and_unknown_styles_or_locales_refuse_the_request() {
    let mut case = case();
    let engine = Engine::from_snapshot(Arc::new(case.library));
    let cancel = Cancellation::default();
    let catalog = engine.dispatch(Method::Styles, &json!({}), &cancel).unwrap().data;
    assert_eq!(catalog["styles"][0]["id"], "apa");
    assert!(catalog["total"].as_u64().unwrap() > 10_000);
    case.request.output = OutputSpec::Csl {
        style: "unknown-style".into(),
    };
    // The request is wrong, not its item: refused whole, before formatting.
    let refused = engine
        .dispatch(Method::Cite, &serde_json::to_value(&case.request).unwrap(), &cancel)
        .unwrap_err();
    assert_eq!(
        refused,
        EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownStyle)
    );
    case.request.output = OutputSpec::Csl { style: "apa".into() };
    case.request.output_locale = Some("xx-synthetic".into());
    let refused = engine
        .dispatch(Method::Cite, &serde_json::to_value(&case.request).unwrap(), &cancel)
        .unwrap_err();
    assert_eq!(
        refused,
        EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownLocale)
    );
}

#[test]
fn search_reads_shorthand_only_when_asked() {
    let case = case();
    let engine = Engine::from_snapshot(Arc::new(case.library.clone()));
    let cancel = Cancellation::default();
    let read = engine
        .dispatch(
            Method::Search,
            &json!({"query":"see signals chap. 3","interpret_locator":true}),
            &cancel,
        )
        .unwrap();
    assert_eq!(
        read.data["shorthand"],
        json!({"search":"signals","prefix":"see","locator":{"search":"signals","locator":{"term":"chapter","value":"3"},"typed":"chap. 3"}})
    );
    let plain = engine
        .dispatch(Method::Search, &json!({"query":"signals"}), &cancel)
        .unwrap();
    assert_eq!(read.data["hits"], plain.data["hits"]);
    assert!(!plain.data["hits"].as_array().unwrap().is_empty());
    // Without the flag the whole query is searched and nothing is read.
    let literal = engine
        .dispatch(Method::Search, &json!({"query":"see signals chap. 3"}), &cancel)
        .unwrap();
    assert!(literal.data.get("shorthand").is_none());
}

#[test]
fn words_that_name_a_title_stay_search_text_and_a_comma_asks_for_the_page() {
    // Invented titles: a title's number never becomes a page, nor its "See" a signal.
    let records = [
        json!({"type":"book","title":"Room 22","author":[{"family":"Aster","given":"Ada"}],"issued":{"date-parts":[[2020]]}}),
        json!({"type":"book","title":"See You Later","author":[{"family":"Okafor","given":"Tobi"}],"issued":{"date-parts":[[2021]]}}),
        json!({"type":"book","title":"Nineteen Eighty-Four","author":[{"family":"Vale","given":"Bo"}],"issued":{"date-parts":[[1984]]}}),
    ];
    let snapshot = Snapshot::new(
        records
            .iter()
            .enumerate()
            .map(|(index, csl)| {
                LibraryObject::Record(Record {
                    added_at: None,
                    id: ItemRef {
                        library: LibraryId::digest(b"invented-shorthand"),
                        key: format!("work-{index}"),
                    },
                    csl: serde_json::from_value(csl.clone()).unwrap(),
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                })
            })
            .collect(),
    )
    .unwrap();
    let engine = Engine::from_snapshot(Arc::new(snapshot));
    let cancel = Cancellation::default();
    let search = |query: &str| {
        engine
            .dispatch(
                Method::Search,
                &json!({"query": query, "interpret_locator": true}),
                &cancel,
            )
            .unwrap()
            .data
    };
    let title = |data: &serde_json::Value| data["hits"][0]["item"]["object"]["data"]["csl"]["title"].clone();
    for (query, expected) in [
        ("room 22", "Room 22"),
        ("see you later", "See You Later"),
        ("Nineteen Eighty-Four 1984", "Nineteen Eighty-Four"),
    ] {
        let data = search(query);
        assert!(data.get("shorthand").is_none(), "{query}: {data}");
        assert_eq!(title(&data), expected, "{query}: {data}");
    }
    assert_eq!(search("room 22")["kept_words"], true);
    assert_eq!(search("see you later")["kept_words"], true);
    // A comma asks for the page; words that name nothing are read as before.
    let asked = search("room, 22");
    assert_eq!(asked["shorthand"]["locator"]["locator"]["value"], "22");
    assert!(asked.get("kept_words").is_none());
    let read = search("see aster 417");
    assert_eq!(read["shorthand"]["prefix"], "see");
    assert_eq!(read["shorthand"]["locator"]["locator"]["value"], "417");
    assert_eq!(title(&read), "Room 22");
}

#[test]
fn unread_pdfs_do_not_imply_more_results() {
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("refs.bib");
    let pdf = dir.path().join("paper.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\n").unwrap();
    std::fs::write(
        &bib,
        "@article{vale2024,title={Northern Quay},author={Vale, Ada},year={2024},file={paper.pdf}}\n",
    )
    .unwrap();
    let cancel = Cancellation::default();
    let request = |query: &str| SearchRequest {
        display: None,
        context: None,
        query: query.into(),
        limit: 10,
        libraries: None,
        tag: None,
        collection: None,
        interpret_locator: false,
    };

    // A library with no reader still knows how many PDFs it names.
    let switched_off = Engine::new().unwrap().without_file_watches();
    switched_off.open_file_id(&bib, &cancel).unwrap();
    let reply = switched_off.search(&request("unmatchedword"), &cancel).unwrap();
    assert!(reply.complete);
    assert_eq!(
        reply.unread,
        vec![ibis_engine::UnreadPdfs {
            reason: ibis_engine::UnreadReason::SwitchedOff,
            count: 1,
        }]
    );
    let pasted = switched_off.search(&request("@vale2024 @unmatched"), &cancel).unwrap();
    assert_eq!(pasted.unread, reply.unread);
    let line = ibis_engine::unread_summary(&reply.unread, Language::English).unwrap();
    assert!(line.contains("1 PDF (reading switched off)"), "{line}");
    assert_eq!(reply.hint.as_deref(), Some(line.as_str()));
    let empty = ibis_engine::no_matches_unread(&reply.unread, Language::English).unwrap();
    assert!(
        empty.contains(&line) && !empty.eq_ignore_ascii_case("No matches"),
        "{empty}"
    );

    let other = dir.path().join("other.bib");
    std::fs::write(&other, "@article{another,title={Another Paper}}").unwrap();
    let only = switched_off.open_file_id(&other, &cancel).unwrap();
    let mut scoped = request("another");
    scoped.libraries = Some(vec![only]);
    let scoped = switched_off.search(&scoped, &cancel).unwrap();
    assert!(scoped.complete && scoped.unread.is_empty());

    // The attachment grant also applies to the coverage report.
    let denied = std::collections::BTreeSet::new();
    let agent = switched_off
        .search_for_agent(&request("unmatchedword"), &denied, &cancel)
        .unwrap();
    assert!(agent.complete);
    assert_eq!(agent.unread[0].reason, ibis_engine::UnreadReason::SwitchedOff);
    assert_eq!(agent.unread[0].count, 1);
}

#[cfg(unix)]
#[test]
fn pdf_word_cache_survives_restart_and_reports_failures() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    if std::env::var_os("IBIS_WORD_TEST").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("IBIS_WORD_TEST", "1")
            .env("IBIS_CONFIG_DIR", dir.path())
            .args([
                "--exact",
                "services::pdf_word_cache_survives_restart_and_reports_failures",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let cache = ibis_os::paths::cache_dir().unwrap().join("com.ibiscite.ibis");
    let settings = ibis_os::paths::settings_file().unwrap();
    let owner = ibis_engine::settings::Owner::open(settings.clone());
    let outside = tempfile::tempdir().unwrap();
    let outside_pdf = outside.path().join("outside.pdf");
    std::fs::write(&outside_pdf, b"%PDF-1.7\n").unwrap();

    let count_file = dir.path().join("extract.count");
    let extractor = dir.path().join("fake-ibis");
    std::fs::write(
        &extractor,
        format!(
            "#!/bin/sh\n\
             body=$(cat)\n\
             printf x >> {}\n\
             case \"$body\" in\n\
               *TAILWORD*) printf '{{\"read\":{{\"pages\":1,\"labels\":null,\"text\":[\"tailquartz beacon\"]}}}}' ;;\n\
               *TOOLARGE*) printf '{{\"refused\":\"too-large\"}}' ;;\n\
               *DAMAGED*) printf '{{\"refused\":\"damaged\"}}' ;;\n\
               *) printf '{{\"read\":{{\"pages\":1,\"labels\":null,\"text\":[\"common filler\"]}}}}' ;;\n\
             esac\n",
            count_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&extractor, std::fs::Permissions::from_mode(0o700)).unwrap();

    // 4 PDFs + 1 outside-library + 1 too-large + 1 damaged.
    let mut bib_text = String::new();
    for i in 0..4 {
        let name = format!("p{i:03}.pdf");
        let marker = if i == 3 { "%PDF-1.7\n%TAILWORD\n" } else { "%PDF-1.7\n" };
        std::fs::write(dir.path().join(&name), marker).unwrap();
        bib_text.push_str(&format!(
            "@article{{k{i:03},title={{Paper {i}}},year={{2024}},file={{{name}}}}}\n"
        ));
    }
    std::fs::write(dir.path().join("big.pdf"), "%PDF-1.7\n%TOOLARGE\n").unwrap();
    std::fs::write(dir.path().join("bad.pdf"), "%PDF-1.7\n%DAMAGED\n").unwrap();
    bib_text.push_str("@article{kbig,title={Big},year={2024},file={big.pdf}}\n");
    bib_text.push_str("@article{kbad,title={Bad},year={2024},file={bad.pdf}}\n");
    bib_text.push_str(&format!(
        "@article{{kout,title={{Out}},year={{2024}},file={{{}}}}}\n",
        outside_pdf.display()
    ));
    let bib = dir.path().join("many.bib");
    std::fs::write(&bib, bib_text).unwrap();

    let make_engine = || {
        Engine::new()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(extractor.clone()))
            .with_online_settings(settings.clone())
    };
    let cancel = Cancellation::default();
    let req = SearchRequest {
        display: None,
        context: None,
        query: "tailquartz".into(),
        limit: 10,
        libraries: None,
        tag: None,
        collection: None,
        interpret_locator: false,
    };

    let finish = |engine: &Engine| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let reply = engine.search(&req, &cancel).unwrap();
            if !reply
                .unread
                .iter()
                .any(|u| u.reason == ibis_engine::UnreadReason::StillReading)
            {
                break reply;
            }
            assert!(reply.complete);
            assert!(Instant::now() < deadline, "indexing did not finish");
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    let choose = |library| {
        owner
            .change(|saved| {
                saved.portable.library = library;
                Ok::<_, ibis_engine::settings::SettingsError>(())
            })
            .unwrap()
    };
    choose(Some(ibis_engine::settings::LibrarySetting::Bibtex(bib.clone())));
    let engine = make_engine();
    engine.open_file_id(&bib, &cancel).unwrap();
    let pending = engine.search(&req, &cancel).unwrap();
    assert_eq!(
        pending.unread,
        vec![ibis_engine::UnreadPdfs {
            reason: ibis_engine::UnreadReason::StillReading,
            count: 7
        }]
    );
    let finished = finish(&engine);
    assert_eq!(finished.hits.len(), 1);
    assert_eq!(finished.hits[0].item.object.id().key, "record:k003");
    assert!(finished.complete);
    assert!(finished.hint.is_none());
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::OutsideLibrary,
        count: 1,
    }));
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::TooLarge,
        count: 1,
    }));
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::CouldNotOpen,
        count: 1,
    }));
    let denied = engine.search_for_agent(&req, &Default::default(), &cancel).unwrap();
    assert!(denied.hits.is_empty());
    assert_eq!(
        denied.unread,
        vec![ibis_engine::UnreadPdfs {
            reason: ibis_engine::UnreadReason::SwitchedOff,
            count: 7
        }]
    );
    let words = cache.join("pdf-words");
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&words), 0o700);
    let files: Vec<_> = std::fs::read_dir(&words).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(files.len(), 4);
    for file in &files {
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(mode(file), 0o600);
    }
    assert!(!dir.path().join("pdf-words").exists());
    let private = "tailquartz beacon";
    let cached = files
        .iter()
        .find(|p| std::fs::read_to_string(p).unwrap().contains(private))
        .unwrap();
    let backup = ibis_engine::settings_backup::export_file(settings.clone(), "1.0.0").unwrap();
    assert!(!backup.contains(private));
    // A numbered pack can include arbitrary files. Even a library explicitly
    // naming a cache entry must not be able to export it.
    let linked = dir.path().join("linked.bib");
    std::fs::write(
        &linked,
        format!(
            "@article{{linked,title={{Linked files}},file={{{}}}}}",
            cached.display()
        ),
    )
    .unwrap();
    ibis_engine::settings::native::set_key(&owner, "attachment_text_outside_library", json!(true)).unwrap();
    engine.open_file_id(&linked, &cancel).unwrap();
    let pack = dir.path().join("pack.zip");
    engine
        .dispatch(
            Method::Share,
            &json!({"items":[{"by":"key","value":"k003"},{"by":"key","value":"linked"}],"pdfs":true,"numbered":true,"destination":pack}),
            &cancel,
        )
        .unwrap();
    for (_, bytes) in crate::share::unzip(&pack) {
        assert!(!String::from_utf8_lossy(&bytes).contains(private));
    }
    use ibis_engine::diagnostics;
    let report = diagnostics::report(diagnostics::Facts {
        engine: ibis_core::contract::diagnostics::AnsweringEngine::InProcess,
        sources: engine
            .libraries()
            .unwrap()
            .libraries
            .iter()
            .map(diagnostics::source)
            .collect(),
        checks: vec![],
        problems: vec![],
        shell: None,
    });
    assert!(!serde_json::to_string(&report).unwrap().contains(private));

    let restart = || {
        std::fs::write(&count_file, []).unwrap();
        let engine = make_engine();
        engine.open_file_id(&bib, &cancel).unwrap();
        assert_eq!(finish(&engine).hits.len(), 1);
        (engine, std::fs::metadata(&count_file).unwrap().len())
    };
    // Even a warm start retries the two refusals.
    assert_eq!(restart().1, 2);
    let valid = std::fs::read_to_string(cached).unwrap();
    std::fs::write(cached, valid.replace(private, "damaged contents")).unwrap();
    assert_eq!(restart().1, 3);
    std::fs::write(cached, valid.replace("page-words-1", "page-words-0")).unwrap();
    let (restarted, n) = restart();
    assert_eq!(n, 3);
    std::fs::write(dir.path().join("p003.pdf"), b"%PDF-1.7\n%NEXTWORD\n").unwrap();
    let reload = restarted.prepare_file_reload(&bib, &cancel).unwrap();
    restarted.accept_file_reload(reload).unwrap();
    assert!(finish(&restarted).hits.is_empty());
    choose(None);
    assert!(!words.exists());
    choose(Some(ibis_engine::settings::LibrarySetting::Bibtex(bib.clone())));
    assert!(finish(&restarted).hits.is_empty());
    assert!(words.exists());
    // The CLI replaces the saved file through settings set.
    ibis_engine::settings::native::set_key(&owner, "library.zotero", json!("user")).unwrap();
    assert!(!words.exists());
    choose(Some(ibis_engine::settings::LibrarySetting::Bibtex(bib.clone())));
    finish(&restarted);
    assert!(words.exists());
    drop(owner);
    std::fs::write(&settings, r#"{"schema_version":2}"#).unwrap();
    let _next = ibis_engine::settings::Owner::open(settings);
    assert!(!words.exists());
}

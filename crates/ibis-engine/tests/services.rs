#![cfg(test)]
use ibis_core::contract::*;
#[cfg(unix)]
use ibis_engine::request::*;
use ibis_engine::{Cancellation, Engine, Method};
use serde_json::json;
use std::sync::Arc;

fn case() -> GoldenCase {
    serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap()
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

#[cfg(unix)]
#[test]
fn pdf_word_cache_survives_restart_and_reports_failures() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    if std::env::var_os("IBIS_WORD_TEST").is_none() {
        ibis_engine::test_support::mark_test_profile(dir.path()).unwrap();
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
            count: Some(7)
        }]
    );
    let finished = finish(&engine);
    assert_eq!(finished.hits.len(), 1);
    assert_eq!(finished.hits[0].item.object.id().key, "record:k003");
    assert!(finished.complete);
    assert!(finished.hint.is_none());
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::OutsideLibrary,
        count: Some(1),
    }));
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::TooLarge,
        count: Some(1),
    }));
    assert!(finished.unread.contains(&ibis_engine::UnreadPdfs {
        reason: ibis_engine::UnreadReason::CouldNotOpen,
        count: Some(1),
    }));
    let denied = engine.search_for_mcp(&req, &Default::default(), &cancel).unwrap();
    assert!(denied.hits.is_empty());
    assert_eq!(
        denied.unread,
        vec![ibis_engine::UnreadPdfs {
            reason: ibis_engine::UnreadReason::SwitchedOff,
            count: None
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
    let export = engine
        .dispatch(
            Method::ExportBib,
            &json!({"items":[{"by":"key","value":"k003"}]}),
            &cancel,
        )
        .unwrap();
    assert!(export.data["bibtex"].as_str().unwrap().contains("k003"));
    assert!(!export.data.to_string().contains(private));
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
    std::fs::write(cached, valid.replace("page-lines-2", "page-words-1")).unwrap();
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

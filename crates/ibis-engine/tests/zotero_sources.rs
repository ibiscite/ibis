#[path = "support/zotero.rs"]
mod fixture;
use ibis_core::contract::{ErrorCode, ErrorReason, GoldenCase};
use ibis_engine::{Cancellation, Engine, Method, request::ZoteroLibrary};
use serde_json::json;
use std::sync::atomic::Ordering;

#[test]
fn unaccepted_zotero_reload_keeps_search_and_health_private() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let before = engine.snapshot().unwrap();
    let health = serde_json::to_value(engine.libraries().unwrap()).unwrap();
    for fails in [false, true] {
        let cancel = Cancellation::default();
        *server.title.lock().unwrap() = "Obsolete atlas".into();
        server.sharing_off.store(fails, Ordering::SeqCst);
        let prepared = engine.prepare_zotero_reload(true, None, None, &cancel).unwrap();
        assert_eq!(engine.snapshot().unwrap().fingerprints(), before.fingerprints());
        assert_eq!(serde_json::to_value(engine.libraries().unwrap()).unwrap(), health);
        // The newer choice cancels the operation whose candidate arrives late.
        let directory = tempfile::tempdir().unwrap();
        assert!(
            engine
                .open_file_observed(&directory.path().join("unreadable.bib"), &cancel)
                .is_err()
        );
        cancel.cancel();
        assert_eq!(
            engine.accept_zotero_reload(prepared).unwrap_err().code,
            ErrorCode::Cancelled
        );
        assert_eq!(engine.snapshot().unwrap().fingerprints(), before.fingerprints());
        assert_eq!(serde_json::to_value(engine.libraries().unwrap()).unwrap(), health);
    }
    server.sharing_off.store(false, Ordering::SeqCst);
    let prepared = engine.prepare_zotero_reload(true, None, None, &cancel).unwrap();
    engine.accept_zotero_reload(prepared).unwrap();
    assert_ne!(engine.snapshot().unwrap().fingerprints(), before.fingerprints());
    assert!(
        engine
            .libraries()
            .unwrap()
            .libraries
            .iter()
            .all(|info| info.refresh_error.is_none())
    );
}

#[test]
fn private_zotero_failure_retires_copy_without_publishing_health_and_a_retry_recovers() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let snapshot = engine.snapshot().unwrap();
    let health = serde_json::to_value(engine.libraries().unwrap()).unwrap();
    let mut case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    case.request.items[0].item = snapshot.objects()[0].object.id().clone();
    let citation = engine.prepare_citation(&case.request, &cancel).unwrap();
    server.sharing_off.store(true, Ordering::SeqCst);
    let reload = engine.prepare_zotero_reload(false, None, None, &cancel).unwrap();
    assert!(
        engine.recite(&citation, &cancel).is_err(),
        "a failed read cannot keep a copy ready"
    );
    assert_eq!(serde_json::to_value(engine.libraries().unwrap()).unwrap(), health);
    assert_eq!(
        engine.accept_zotero_reload(reload).unwrap_err().reason,
        Some(ErrorReason::ZoteroSharingOff)
    );
    server.sharing_off.store(false, Ordering::SeqCst);
    let reload = engine.prepare_zotero_reload(false, None, None, &cancel).unwrap();
    engine.accept_zotero_reload(reload).unwrap();
    let current = engine.prepare_citation(&case.request, &cancel).unwrap();
    assert_eq!(engine.recite(&current, &cancel).unwrap().text, "[@Synthetic2026]");
    assert!(
        engine.recite(&citation, &cancel).is_err(),
        "the earlier receipt stays retired"
    );
}

#[test]
fn chosen_group_libraries_publish_separately_and_a_new_choice_replaces_the_old() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    let open = |libraries: serde_json::Value| {
        engine.dispatch(
            Method::Libraries,
            &json!({"action":"open-zotero","libraries":libraries}),
            &cancel,
        )
    };
    let chosen = || {
        let mut chosen: Vec<_> = engine
            .libraries()
            .unwrap()
            .libraries
            .into_iter()
            .map(|library| library.zotero)
            .collect();
        chosen.sort_by_key(|library| format!("{library:?}"));
        chosen
    };
    open(json!(["user", {"group": 7}])).unwrap();
    assert_eq!(chosen(), vec![Some(ZoteroLibrary::Group(7)), Some(ZoteroLibrary::User)]);
    // The fixture serves the same item and key in both libraries: two
    // references, and the shared key names neither rather than guessing.
    let snapshot = engine.snapshot().unwrap();
    assert_eq!(snapshot.objects().len(), 2);
    assert_ne!(snapshot.objects()[0].object.id(), snapshot.objects()[1].object.id());
    assert_eq!(
        engine
            .dispatch(
                Method::Show,
                &json!({"item":{"by":"key","value":"Synthetic2026"}}),
                &cancel
            )
            .unwrap_err()
            .code,
        ErrorCode::BadInput
    );
    let mut case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    let mut cite = |object: &ibis_core::contract::SnapshotObject| {
        case.request.items[0].item = object.object.id().clone();
        case.request.items[0].expected_cite = Some(object.fingerprints.cite.clone());
        engine.cite(&case.request, &cancel).unwrap().text
    };
    assert_eq!(cite(&snapshot.objects()[1]), "", "a conflicting key is refused");

    open(json!([{"group": 7}])).unwrap();
    assert_eq!(chosen(), vec![Some(ZoteroLibrary::Group(7))]);
    let only = engine.snapshot().unwrap();
    assert_eq!(only.objects().len(), 1);
    assert_eq!(cite(&only.objects()[0]), "[@Synthetic2026]");
    let group = engine.snapshot().unwrap().fingerprints().clone();

    for invalid in [json!([]), json!([{"group": 0}]), json!(["user", "user"])] {
        assert_eq!(open(invalid).unwrap_err().code, ErrorCode::BadInput);
    }
    // A group that does not exist is reported, never read as another library,
    // and the previous choice stays published until it is read again.
    assert_eq!(open(json!([{"group": 99}])).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(chosen(), vec![Some(ZoteroLibrary::Group(7))]);
    assert_eq!(engine.snapshot().unwrap().fingerprints(), &group);
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    assert_eq!(chosen(), vec![Some(ZoteroLibrary::Group(7))]);
    assert_eq!(engine.snapshot().unwrap().fingerprints(), &group);
}

#[test]
fn turning_sharing_off_later_keeps_the_last_read_and_says_why() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    server.sharing_off.store(true, Ordering::Relaxed);
    // Reloading everything reports each library's own health, not one failure.
    engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &cancel)
        .unwrap();
    let info = engine.libraries().unwrap();
    assert_eq!(info.libraries[0].objects, 1, "the last good references stay");
    assert_eq!(info.libraries[0].refresh_error, Some(ErrorCode::SourceUnavailable));
    assert_eq!(info.libraries[0].refresh_reason, Some(ErrorReason::ZoteroSharingOff));

    server.sharing_off.store(false, Ordering::Relaxed);
    engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &cancel)
        .unwrap();
    let info = engine.libraries().unwrap();
    assert_eq!(info.libraries[0].refresh_error, None);
    assert_eq!(info.libraries[0].refresh_reason, None, "recovery leaves no old reason");
}

#[test]
fn group_names_come_from_a_running_zotero_and_a_refusal_says_why() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    let ask = json!({"action":"zotero-groups"});
    server.sharing_off.store(true, Ordering::Relaxed);
    assert_eq!(
        engine.dispatch(Method::Libraries, &ask, &cancel).unwrap_err().reason,
        Some(ErrorReason::ZoteroSharingOff)
    );
}

#[test]
fn a_running_zoteros_indexed_text_is_outlined_read_and_searched_by_page() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let outline = engine
        .dispatch(
            Method::Outline,
            &json!({"item":{"by":"key","value":"Synthetic2026"}}),
            &cancel,
        )
        .unwrap()
        .data;
    let attachments = outline["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0]["title"], "Invented atlas PDF");
    assert_eq!(attachments[0]["media_type"], "application/pdf");
    assert_eq!(attachments[0]["text"], "available");
    assert_eq!(attachments[0]["pages"], 3);
    assert_eq!(attachments[0]["pages_known"], true);
    assert_eq!(attachments[0]["cite_pages_known"], false);
    assert_eq!(attachments[1]["text"], "no-file");
    assert!(!outline.to_string().contains("PDFA0001"));
    let file = attachments[0]["id"].clone();
    let read = engine
        .dispatch(Method::Read, &json!({"attachment":file,"first_page":2}), &cancel)
        .unwrap()
        .data;
    assert_eq!(read["pages"].as_array().unwrap().len(), 2);
    assert_eq!(read["pages"][0]["pdf_page"], 2);
    assert_eq!(read["pages"][0]["cite_page"], serde_json::Value::Null);
    assert_eq!(read["pages"][0]["text"], "Invented page two holds a brass lantern.");
    assert!(read.get("next").is_none());
    let found = engine
        .dispatch(
            Method::FindIn,
            &json!({"attachment":file,"query":"Brass Lantern"}),
            &cancel,
        )
        .unwrap()
        .data;
    assert_eq!(found["complete"], true);
    assert_eq!(found["passages"][0]["pdf_page"], 2);
    assert_eq!(found["passages"][0]["text"], "Invented page two holds a brass lantern.");
    let refused = engine
        .dispatch(Method::Read, &json!({"attachment":attachments[1]["id"]}), &cancel)
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::SourceUnavailable);
    assert_eq!(refused.reason, Some(ErrorReason::NoAttachmentText));
}

#[test]
fn attachment_reading_ids_survive_equal_reload_and_expire_after_content_changes() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let current_id = || {
        engine
            .dispatch(
                Method::Outline,
                &json!({"item":{"by":"key","value":"Synthetic2026"}}),
                &cancel,
            )
            .unwrap()
            .data["attachments"][0]["id"]
            .clone()
    };
    let before_reload = current_id();
    engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &cancel)
        .unwrap();
    assert_eq!(current_id(), before_reload);
    engine
        .dispatch(Method::Read, &json!({"attachment":before_reload}), &cancel)
        .unwrap();

    for change in ["version", "modified", "index", "text"] {
        let old = current_id();
        match change {
            "version" => {
                let mut attachment = server.attachment.lock().unwrap();
                attachment["version"] = json!(2);
                attachment["data"]["version"] = json!(2);
            }
            "modified" => server.attachment.lock().unwrap()["data"]["dateModified"] = json!("2026-11-15T13:00:00Z"),
            "index" => server.fulltext.lock().unwrap()["indexedPages"] = json!(2),
            "text" => server.fulltext.lock().unwrap()["content"] = json!("Invented replacement text."),
            _ => unreachable!(),
        }
        let refused = engine
            .dispatch(Method::Read, &json!({"attachment":old}), &cancel)
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound, "{change}");
        assert_ne!(current_id(), old, "{change}");
        // A fresh id always resolves the current text.
        engine
            .dispatch(Method::Read, &json!({"attachment":current_id()}), &cancel)
            .unwrap();
    }
}

#[test]
fn doi_rows_choose_the_source_for_the_requested_citation() {
    use ibis_core::contract::{
        CandidateKeyStatus, CitationAlternative, CitationError, CitationRow, OutputSpec, RowSelection,
    };
    use ibis_engine::{
        RowResolution,
        request::{KeyCitationRequest, SearchRequest},
        settings::writings::Writing,
    };
    let server = fixture::Server::with_item(json!({
        "itemType": "journalArticle", "title": "Lanterns on the marsh",
        "date": "2021", "citationKey": "vale2021", "DOI": "10.1234/VALE.2021",
        "creators": [{"creatorType": "author", "firstName": "Mira", "lastName": "Vale"}]
    }));
    let engine = Engine::with_zotero_port(server.port).unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action": "open-zotero"}), &cancel)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Marsh.bib");
    let project = dir.path().join("project.bib");
    let bib = |key: &str, doi: &str| {
        format!("@article{{{key}, title={{Lanterns on the marsh}}, author={{Vale, Mira}}, year={{2021}}, {doi}}}\n")
    };
    let doi = "doi={10.1234/vale.2021}";
    std::fs::write(
        &file,
        [
            bib("ValeMarsh21", doi),
            bib("different", "doi={10.1234/other}"),
            bib("unidentifiedA", ""),
            bib("unidentifiedB", ""),
        ]
        .join(""),
    )
    .unwrap();
    let file_id = engine.open_file_id(&file, &cancel).unwrap();
    let search = |query: &str, limit, libraries| {
        engine
            .search(
                &SearchRequest {
                    query: query.into(),
                    limit,
                    libraries,
                    interpret_locator: false,
                },
                &cancel,
            )
            .unwrap()
    };
    let found = search("ValeMarsh21", 1, None);
    let hit = &found.hits[0];
    assert!(found.complete);
    assert_eq!(hit.row.doi.as_deref(), Some("10.1234/vale.2021"));
    assert_eq!(hit.row.candidates.len(), 2);
    assert_eq!(hit.row.representative, hit.row.candidates[0].record_id);
    assert_eq!(hit.row.candidates[0].key.as_deref(), Some("ValeMarsh21"));
    assert_eq!(hit.row.candidates[0].source_label, "Marsh.bib");
    assert_eq!(hit.row.candidates[1].key.as_deref(), Some("vale2021"));
    assert_eq!(hit.row.candidates[1].source_label, "Zotero");
    assert_eq!(search("10.1234/vale.2021", 1, None).hits[0].row.id, hit.row.id);
    assert_eq!(
        search("10.1234/vale.2021", 1, Some(vec![file_id])).hits[0]
            .row
            .candidates
            .len(),
        1
    );
    let same_title = search("Lanterns on the marsh", 4, None);
    assert!(same_title.complete, "the four-row limit applies after grouping");
    assert_eq!(same_title.hits.len(), 4);
    assert_eq!(same_title.hits.iter().filter(|hit| hit.row.doi.is_none()).count(), 2);

    let row = CitationRow {
        item: 0,
        reference: hit.row.reference.clone(),
        selection: None,
        choose: false,
    };
    let pandoc = OutputSpec::Preset { name: "pandoc".into() };
    let request = |row: &CitationRow, output| {
        engine
            .key_request_for_rows(
                &KeyCitationRequest {
                    strict: false,
                    keys: vec![row.reference.clone().into()],
                    output,
                    form: Default::default(),
                    keep_order: false,
                    output_locale: None,
                },
                std::slice::from_ref(row),
                &cancel,
            )
            .unwrap()
    };
    let alternatives = |request, row: &CitationRow, writing| {
        let RowResolution::Choose(CitationAlternative { choices, .. }) = engine
            .resolve_rows(request, std::slice::from_ref(row), writing, &cancel)
            .unwrap()
        else {
            panic!("expected a library choice")
        };
        choices.into_iter().next().unwrap()
    };
    let render = |request, row: &CitationRow, writing| {
        let RowResolution::Cite(resolved) = engine
            .resolve_rows(request, std::slice::from_ref(row), writing, &cancel)
            .unwrap()
        else {
            panic!("expected a record to cite")
        };
        engine
            .prepare_citation(&resolved.request, &cancel)
            .unwrap()
            .result()
            .text
            .clone()
    };
    let keys = request(&row, pandoc.clone());
    let choices = alternatives(&keys, &row, None);
    assert_eq!(choices.candidates[0].text.as_deref(), Some("[@ValeMarsh21]"));
    assert_eq!(choices.candidates[1].text.as_deref(), Some("[@vale2021]"));
    assert_eq!(
        choices.candidates[1].check.as_ref().unwrap().status,
        CandidateKeyStatus::CouldNotCheck
    );
    let apa = request(&row, OutputSpec::Csl { style: "apa".into() });
    assert_eq!(render(&apa, &row, None), "(Vale, 2021)");

    let writing = Writing {
        name: "Marsh article".into(),
        format: pandoc.clone(),
        bibliography: Some(project.clone()),
    };
    std::fs::write(&project, bib("ValeMarsh21", "doi={10.1234/other}")).unwrap();
    let conflict = alternatives(&keys, &row, Some(&writing));
    assert_eq!(conflict.candidates[0].refusal, Some(CitationError::ConflictingKey));
    assert!(conflict.candidates[0].text.is_none());
    std::fs::write(&project, bib("vale2021", doi)).unwrap();
    assert_eq!(render(&keys, &row, Some(&writing)), "[@vale2021]");
    std::fs::write(&project, [bib("vale2021", doi), bib("ValeMarsh21", doi)].join("")).unwrap();
    let checked = alternatives(&keys, &row, Some(&writing));
    assert!(checked.candidates.iter().all(|candidate| candidate.confirmed));
    let selected = CitationRow {
        selection: Some(RowSelection {
            record_id: checked.candidates[0].candidate.record_id.clone(),
            revision: checked.revision,
        }),
        ..row.clone()
    };
    assert_eq!(render(&keys, &selected, Some(&writing)), "[@ValeMarsh21]");
    assert!(
        engine
            .resolve_rows(&keys, std::slice::from_ref(&selected), None, &cancel)
            .is_err()
    );
    std::fs::write(&project, bib("vale2021", "")).unwrap();
    let changed = engine.resolve_rows(&keys, &[selected], Some(&writing), &cancel);
    assert_eq!(
        changed.err(),
        Some(ibis_core::contract::EngineError::citation(CitationError::ChangedItem))
    );
    assert!(
        alternatives(&keys, &row, Some(&writing))
            .candidates
            .iter()
            .all(|candidate| !candidate.confirmed)
    );

    std::fs::write(&file, bib("vale2021", doi)).unwrap();
    engine.open_file_id(&file, &cancel).unwrap();
    assert!(engine.resolve_rows(&keys, &[row], None, &cancel).is_err());
    let shared = search("10.1234/vale.2021", 1, None);
    assert_eq!(shared.hits[0].row.candidates.len(), 2);
    let row = CitationRow {
        item: 0,
        reference: shared.hits[0].row.reference.clone(),
        selection: None,
        choose: false,
    };
    assert_eq!(render(&request(&row, pandoc), &row, None), "[@vale2021]");
}

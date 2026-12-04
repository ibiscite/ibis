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

/// A warm picker connection over the fake Zotero, as the daemon serves it.
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod picker {
    use super::fixture;
    use ibis_core::contract::picker::{PickerIntent, PickerLibraryCondition, PickerOpenResult, PickerState};
    use ibis_engine::picker::connection::{self, Turned};
    use ibis_engine::{Engine, ShellMethod, request::ZoteroLibrary, settings};
    use serde_json::{Value, json};
    use std::path::PathBuf;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    pub struct Shared {
        pub server: fixture::Server,
        pub engines: AtomicUsize,
        histories: connection::Histories,
        problems: ibis_engine::diagnostics::Problems,
        checks: connection::Checks,
        directory: tempfile::TempDir,
    }

    impl Shared {
        pub fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            settings::Owner::open(directory.path().join("settings.json"))
                .change(|saved| {
                    saved.portable.library = Some(settings::LibrarySetting::Zotero(ZoteroLibrary::User.into()));
                    Ok::<_, settings::SettingsError>(())
                })
                .unwrap();
            Self {
                server: fixture::Server::new(),
                engines: AtomicUsize::new(0),
                histories: connection::Histories::default(),
                problems: Default::default(),
                checks: connection::Checks::default(),
                directory,
            }
        }

        /// Run `body` with a connection whose engines count themselves.
        pub fn connect<T>(&self, body: impl FnOnce(&mut Picker<'_>) -> T) -> T {
            let engine = || {
                self.engines.fetch_add(1, Ordering::SeqCst);
                Engine::with_zotero_port(self.server.port)
            };
            let owner = |path: PathBuf| Arc::new(settings::Owner::open(path));
            let services = connection::Services {
                engine: &engine,
                settings: &owner,
                histories: &self.histories,
                problems: &self.problems,
                checks: &self.checks,
            };
            let access = connection::Access::Private { paste: false };
            let inner = connection::Connection::new(services, access, self.directory.path().join("settings.json"));
            body(&mut Picker {
                inner: inner.unwrap(),
                deliveries: 0,
            })
        }
    }

    pub struct Picker<'s> {
        pub inner: connection::Connection<'s>,
        deliveries: u64,
    }

    impl Picker<'_> {
        fn call(&mut self, method: ShellMethod, params: Value) -> Value {
            match self
                .inner
                .answer(method, &params, |_| unreachable!("only a delivery is held"))
            {
                Ok(Turned::Reply(Ok(value))) => value,
                _ => panic!("the picker answers {method:?}"),
            }
        }

        /// `picker/open`, and whether its library is ready.
        pub fn open(&mut self, resume: bool) -> (bool, PickerState) {
            self.open_with(json!({"language": "en-US", "resume": resume}))
        }

        /// `picker/open` with Reload.
        pub fn reload(&mut self) -> (bool, PickerState) {
            self.open_with(json!({"language": "en-US", "resume": false, "reload": true}))
        }

        fn open_with(&mut self, request: Value) -> (bool, PickerState) {
            let opened: PickerOpenResult = serde_json::from_value(self.call(ShellMethod::Open, request)).unwrap();
            let ready = opened.libraries[0].condition == PickerLibraryCondition::Ready;
            (ready, opened.state)
        }

        pub fn act(&mut self, intent: PickerIntent) -> PickerState {
            serde_json::from_value(self.call(ShellMethod::Act, serde_json::to_value(intent).unwrap())).unwrap()
        }

        /// The titles a search shows.
        pub fn search(&mut self, query: &str) -> Vec<String> {
            let state = self.act(PickerIntent::Type { query: query.into() });
            state
                .sections
                .iter()
                .flat_map(|section| &section.rows)
                .map(|row| row.title.clone())
                .collect()
        }

        /// `picker/deliver` of the state's citation, copying: whether it was written.
        pub fn deliver(&mut self, state: &PickerState) -> bool {
            let preview = state.preview.as_ref().expect("a citation to deliver");
            self.deliveries += 1;
            let request = json!({"ticket": preview.ticket, "content_hash": preview.content_hash,
                "paste": false, "delivery": format!("{:032x}", self.deliveries)});
            matches!(
                self.inner.answer(ShellMethod::Deliver, &request, |_| Ok(true)),
                Ok(Turned::Delivered)
            )
        }
    }
}

fn harbour() -> serde_json::Value {
    json!({"itemType":"book","date":"2026","citationKey":"Harbour2026","title":"Invented harbour charts","creators":[]})
}

#[test]
fn a_picker_opening_finds_what_was_added_in_zotero_since_the_last() {
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        assert!(picker.search("harbour").is_empty());
        let engines = shared.engines.load(Ordering::SeqCst);
        // Someone adds a reference in Zotero while Ibis keeps running.
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.server.requests.lock().unwrap().clear();
        assert!(picker.open(false).0);
        picker.inner.finish_check();
        assert_eq!(
            picker.search("harbour"),
            ["Invented harbour charts"],
            "the next opening finds it"
        );
        // On the connection's own engine, asking Zotero only for what changed.
        assert_eq!(shared.engines.load(Ordering::SeqCst), engines);
        let payloads: Vec<_> = shared
            .server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.contains("itemKey="))
            .cloned()
            .collect();
        assert!(
            !payloads.is_empty() && payloads.iter().all(|line| line.contains("itemKey=SYNTH567&")),
            "{payloads:?}"
        );
    });
}

#[test]
fn a_stalled_or_refusing_zotero_never_delays_or_empties_the_opening() {
    use ibis_core::contract::picker::PickerIntent;
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);
        let cited = picker.act(PickerIntent::Add);
        assert_eq!(cited.citation.len(), 1);

        // Zotero answers the inventory and then stalls on the new item.
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.server.pause.store(true, Ordering::SeqCst);
        let started = std::time::Instant::now();
        let (ready, reopened) = picker.open(true);
        assert!(ready && started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(reopened.citation.len(), 1, "the citation waits for its picker");
        shared.server.wait_for_payload();
        assert!(picker.search("harbour").is_empty(), "typed while the check waits");
        shared.server.pause.store(false, Ordering::SeqCst);
        picker.inner.finish_check();
        // Moving acts on the rows shown; the next search finds what the check found.
        let moved = picker.act(PickerIntent::Move { step: 1 });
        assert!(moved.sections.iter().all(|section| section.rows.is_empty()));
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);

        // A check that finds nothing new leaves the opening's citation deliverable.
        let (_, reopened) = picker.open(true);
        picker.inner.finish_check();
        assert!(picker.deliver(&reopened));

        // A check that would read everything again, because Zotero refuses or
        // restarted, stops before it starts: what was read stays citable.
        for change in ["refusing", "restarted"] {
            match change {
                "refusing" => shared.server.sharing_off.store(true, Ordering::SeqCst),
                _ => shared.server.instance.store(2, Ordering::SeqCst),
            }
            assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
            assert!(picker.act(PickerIntent::Add).preview.is_some());
            shared.server.requests.lock().unwrap().clear();
            let (ready, reopened) = picker.open(true);
            assert!(ready);
            picker.inner.finish_check();
            let payloads = shared
                .server
                .requests
                .lock()
                .unwrap()
                .iter()
                .filter(|line| line.contains("itemKey="))
                .count();
            assert_eq!(payloads, 0, "{change}: nothing read again");
            assert!(picker.deliver(&reopened), "{change}: still citable");
            shared.server.sharing_off.store(false, Ordering::SeqCst);
        }
    });
}

#[test]
fn a_check_never_changes_the_rows_a_turn_acts_on() {
    use ibis_core::contract::picker::PickerIntent;
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        assert_eq!(picker.search("a"), ["Invented atlas"]);
        // Atlas is deleted in Zotero and Harbour added.
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.server.gone.store(true, Ordering::SeqCst);
        let (_, reopened) = picker.open(true);
        picker.inner.finish_check();
        let shown: Vec<_> = reopened.sections.iter().flat_map(|section| &section.rows).collect();
        assert_eq!(shown.first().map(|row| row.title.as_str()), Some("Invented atlas"));
        // Neither a refused search nor Add takes up what the check found:
        // Add cites the highlighted row the shell showed.
        let long = "a".repeat(64 * 1024 + 1);
        assert!(matches!(
            picker.inner.answer(
                ibis_engine::ShellMethod::Act,
                &serde_json::json!({"intent": "type", "query": long}),
                |_| unreachable!()
            ),
            Ok(ibis_engine::picker::connection::Turned::Reply(Err(_)))
        ));
        let added = picker.act(PickerIntent::Add);
        assert_eq!(added.citation.len(), 1);
        assert!(added.citation[0].row.id == shown[0].id);
        assert!(picker.deliver(&added), "copies what was shown");
        // The next search shows what Zotero holds now.
        assert!(picker.search("atlas").is_empty());
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
    });
}

#[test]
fn a_failed_reload_reads_again_at_the_next_opening() {
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        shared.server.sharing_off.store(true, Ordering::SeqCst);
        assert!(!picker.reload().0);
        shared.server.sharing_off.store(false, Ordering::SeqCst);
        shared.server.requests.lock().unwrap().clear();
        assert!(picker.open(false).0);
        assert!(!shared.server.requests.lock().unwrap().is_empty(), "read again");
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);
        let added = picker.act(ibis_core::contract::picker::PickerIntent::Add);
        assert!(picker.deliver(&added));
    });
}

#[test]
fn an_opening_while_another_picker_checks_runs_its_check_after() {
    let shared = picker::Shared::new();
    shared.connect(|first| {
        assert!(first.open(false).0);
        shared.connect(|second| {
            assert!(second.open(false).0);
            *shared.server.added.lock().unwrap() = Some(harbour());
            shared.server.pause.store(true, Ordering::SeqCst);
            first.open(false);
            shared.server.wait_for_payload();
            // The second picker's check waits for the first's to end.
            second.open(false);
            shared.server.pause.store(false, Ordering::SeqCst);
            first.inner.finish_check();
            assert_eq!(first.search("harbour"), ["Invented harbour charts"]);
            // Its next turn starts the check it was owed.
            second.act(ibis_core::contract::picker::PickerIntent::Move { step: 1 });
            second.inner.finish_check();
            assert_eq!(second.search("harbour"), ["Invented harbour charts"]);
        });
    });
}

#[test]
fn a_restarted_zotero_is_read_again_beside_the_picker_and_taken_up_without_a_citation() {
    use ibis_core::contract::picker::PickerIntent;
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        picker.search("atlas");
        assert!(picker.act(PickerIntent::Add).preview.is_some());
        // Zotero restarted with a reference added meanwhile: only a whole read finds it.
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.server.instance.store(2, Ordering::SeqCst);
        let (ready, reopened) = picker.open(true);
        assert!(ready);
        picker.inner.finish_check();
        // The citation in progress keeps the copy it was made from.
        let (_, resumed) = picker.open(true);
        assert!(picker.search("harbour").is_empty());
        assert!(picker.deliver(&reopened) || picker.deliver(&resumed));
        // The whole read runs beside the picker; an opening with no citation takes it up.
        picker.inner.finish_check();
        assert!(picker.open(false).0);
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
    });
}

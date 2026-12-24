#![cfg(test)]
use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, Method, request::*};
use serde_json::json;

#[test]
fn file_to_search_to_citation_uses_one_private_source_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@article{demo,title={Synthetic research},author={Researcher, Synthetic},year={2026}}\n",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let opened = engine
        .dispatch(Method::Libraries, &json!({"action":"open-file","path":path}), &cancel)
        .unwrap();
    assert_eq!(opened.exit_code, ExitCode::Ok);
    assert!(!opened.data.to_string().contains(dir.path().to_str().unwrap()));
    let hits = engine
        .search(
            &SearchRequest {
                display: None,
                context: None,
                tag: None,
                collection: None,
                interpret_locator: false,
                query: "research".into(),
                limit: 10,
                libraries: None,
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(hits.hits.len(), 1);
    let result = engine
        .cite_keys_checked(
            &KeyCitationRequest {
                keys: vec!["demo".into()],
                output: OutputSpec::Key {
                    syntax: "pandoc".into(),
                    command: None,
                },
                form: CitationForm::Normal,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &cancel,
        )
        .unwrap()
        .value;
    assert_eq!(result.copy_content(1).unwrap().text, "[@demo]");
    assert_eq!(engine.libraries().unwrap().libraries.len(), 1);
}

fn open(engine: &Engine, path: &std::path::Path) -> LibraryId {
    let result = engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":path}),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(result.exit_code, ExitCode::Ok);
    engine.libraries().unwrap().libraries.last().unwrap().id.clone()
}
fn write_record(path: &std::path::Path, key: &str, title: &str) {
    std::fs::write(path, format!("@article{{{key},title={{{title}}},year={{2026}}}}\n")).unwrap();
}

#[test]
fn a_moved_file_keeps_the_cached_reference_and_tells_clients_to_locate_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    write_record(&path, "lantern2026", "Invented lantern");
    let engine = Engine::new().unwrap().without_file_watches();
    let id = open(&engine, &path);
    std::fs::rename(&path, dir.path().join("renamed.bib")).unwrap();
    let error = engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":id}),
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::MissingFile));
    let shown = engine
        .show_checked(&ShowRequest {
            item: ItemSelector::Key("lantern2026".into()),
        })
        .unwrap();
    let health = serde_json::to_value(shown.source_health).unwrap();
    assert_eq!(health["findings"][0]["reason"], "missing-file");
    assert_eq!(health["findings"][0]["recovery"]["action"], "locate-file");
    assert_eq!(health["findings"][0]["focus"], "library-picker");
}
fn wait_for(mut predicate: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !predicate() {
        assert!(
            std::time::Instant::now() < deadline,
            "synthetic source update timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
#[test]
fn damaged_refresh_keeps_last_good_data_and_exposes_fixed_status() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.bib");
    write_record(&path, "demo", "Original synthetic");
    let engine = Engine::new().unwrap();
    let id = open(&engine, &path);
    let old = engine.snapshot().unwrap();
    let updated = engine.libraries().unwrap().libraries[0].updated_at_ms;
    // Not UTF-8: the refresh fails as an open would, so the old data stays.
    std::fs::write(&path, b"@article{demo,title={\xff}}").unwrap();
    let failure = engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":id}),
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::BadInput);
    assert_eq!(engine.snapshot().unwrap().fingerprints(), old.fingerprints());
    let status = engine.libraries().unwrap();
    assert_eq!(status.libraries[0].refresh_error, Some(ErrorCode::BadInput));
    assert_eq!(status.libraries[0].updated_at_ms, updated);
    let listed = engine
        .dispatch(Method::Libraries, &json!({"action":"list"}), &Cancellation::default())
        .unwrap();
    assert_eq!(listed.exit_code, ExitCode::Findings);
    assert!(listed.source_findings);
    assert!(!listed.data.to_string().contains(dir.path().to_str().unwrap()));
    write_record(&path, "demo", "Repaired synthetic");
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":id}),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(engine.libraries().unwrap().libraries[0].refresh_error, None);
    assert_ne!(engine.snapshot().unwrap().fingerprints(), old.fingerprints());
    assert!(
        serde_json::to_string(old.as_ref())
            .unwrap()
            .contains("Original synthetic")
    );
}
#[test]
fn watcher_refreshes_search_and_notifies_without_mutating_prior_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.json");
    let write = |title: &str| {
        std::fs::write(
            &path,
            serde_json::to_vec(
                &json!([{"id":"json-record","citation-key":"demo","type":"article-journal","title":title}]),
            )
            .unwrap(),
        )
        .unwrap()
    };
    write("Original synthetic");
    let engine = Engine::new().unwrap();
    open(&engine, &path);
    let old = engine.snapshot().unwrap();
    let (wake, ready) = std::sync::mpsc::sync_channel(1);
    let subscription = engine
        .subscribe(move || {
            let _ = wake.try_send(());
        })
        .unwrap();
    write("تجربة multilingual replacement");
    wait_for(|| engine.snapshot().unwrap().fingerprints() != old.fingerprints());
    let result = engine
        .search(
            &SearchRequest {
                display: None,
                context: None,
                tag: None,
                collection: None,
                interpret_locator: false,
                query: "تجربة".into(),
                limit: 10,
                libraries: None,
            },
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(result.hits.len(), 1);
    assert!(
        serde_json::to_string(old.as_ref())
            .unwrap()
            .contains("Original synthetic")
    );
    ready.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    assert!(!subscription.drain().is_empty());
    assert_eq!(&result.snapshot, engine.snapshot().unwrap().fingerprints());
    assert_eq!(engine.libraries().unwrap().libraries[0].refresh_error, None);
}

#[test]
fn a_repeated_key_is_named_and_selects_the_first_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.bib");
    let engine = Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    let show = |key: &str| {
        engine.show(&ShowRequest {
            item: ItemSelector::Key(key.into()),
        })
    };
    let cite = |key: &str| {
        engine.cite_keys_checked(
            &KeyCitationRequest {
                keys: vec![key.into()],
                output: OutputSpec::Key {
                    syntax: "pandoc".into(),
                    command: None,
                },
                form: CitationForm::Normal,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &cancel,
        )
    };
    for copies in [2, 3] {
        let key = if copies == 2 { "twin".into() } else { "twin".repeat(80) };
        let label = if copies == 2 {
            key.clone()
        } else {
            format!("{}…", &key[..256])
        };
        let mut text = "@article{kept,title={Kept synthetic}}\n".to_owned();
        for copy in 0..copies {
            text.push_str(&format!("@article{{{key},title={{Synthetic copy {copy}}}}}\n"));
        }
        std::fs::write(&path, text).unwrap();
        let action = if copies == 2 {
            json!({"action":"open-file","path":path})
        } else {
            json!({"action":"reload"})
        };
        let loaded = engine.dispatch(Method::Libraries, &action, &cancel).unwrap();
        assert_eq!(loaded.exit_code, ExitCode::Findings);
        let warnings = &engine.libraries().unwrap().libraries[0].warnings;
        let lines: Vec<_> = warnings
            .iter()
            .filter(|warning| warning.key.as_deref() == Some(&label))
            .filter_map(|warning| warning.line)
            .collect();
        // Every entry that is left out is named.
        assert_eq!(lines, (3..2 + copies).collect::<Vec<_>>(), "{copies} copies");
        let shown = serde_json::to_value(show(&key).unwrap()).unwrap().to_string();
        assert!(shown.contains("Synthetic copy 0"));
        assert_eq!(
            cite(&key).unwrap().value.copy_content(1).unwrap().text,
            format!("[@{key}]")
        );
        assert!(show("kept").is_ok());
        // A key nobody wrote is still simply missing.
        assert_eq!(show("absent").unwrap_err(), EngineError::new(ErrorCode::NotFound));
    }
    // The same entry twice, word for word, is one entry.
    let twin = "@article{twin,title={Synthetic copy}}\n";
    std::fs::write(&path, twin.repeat(2)).unwrap();
    engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &cancel)
        .unwrap();
    assert!(engine.libraries().unwrap().libraries[0].warnings.is_empty());
    assert!(show("twin").is_ok());
    assert_eq!(cite("twin").unwrap().value.copy_content(1).unwrap().text, "[@twin]");
}

#[test]
fn clients_can_identify_available_missing_and_unchecked_attachments() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("available.pdf"), b"invented attachment").unwrap();
    let path = dir.path().join("invented.json");
    let records: Vec<_> = (0..500)
        .map(|index| {
            json!({
                "id": format!("item{index:03}"), "type": "book",
                "file": if index == 1 { "missing.pdf" } else { "available.pdf" }
            })
        })
        .collect();
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let library = open(&engine, &path);
    for (index, expected) in [
        (0, Availability::OnDisk),
        (1, Availability::BrokenLink),
        (499, Availability::Unknown),
    ] {
        let shown = engine
            .show(&ShowRequest {
                item: ItemSelector::Id(ItemRef {
                    library: library.clone(),
                    key: format!("attachment:record:item{index:03}:0"),
                }),
            })
            .unwrap();
        let LibraryObject::Attachment(attachment) = shown.object else {
            panic!("attachment")
        };
        assert_eq!(attachment.availability, expected);
    }
}

#[test]
fn jabref_groups_are_searchable_collections_even_after_a_membership_only_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("jabref.bib");
    let bib = include_str!("../../../fixtures/bibtex/jabref.bib");
    std::fs::write(&path, bib).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let library = open(&engine, &path);
    let cancel = Cancellation::default();
    let search = |query: &str| {
        engine
            .search(&serde_json::from_value(json!({"query":query})).unwrap(), &cancel)
            .unwrap()
            .hits
    };
    let results = search(r#"in:"Estuary maps""#);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].item.object.id().key, "record:reed2026");
    assert_eq!(search(r#"in:"To read""#).len(), 2);
    let snapshot = engine.snapshot().unwrap();
    let group = |name: &str| {
        snapshot
            .objects()
            .iter()
            .find_map(|item| match &item.object {
                LibraryObject::Collection(group) if group.name == name => Some(group),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(group("Estuary maps").parent.as_ref(), Some(&group("Fieldwork").id));

    std::fs::write(&path, bib.replace("Estuary maps, To read", "Estuary maps")).unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":library}),
            &cancel,
        )
        .unwrap();
    let results = search(r#"in:"To read""#);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].item.object.id().key, "record:loam2025");
}

#[test]
fn an_endnote_xml_export_opens_and_searches_as_a_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("My EndNote Library.xml");
    std::fs::write(&path, include_str!("../../../fixtures/endnote/library.xml")).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    open(&engine, &path);
    let request = serde_json::from_value(json!({"query":"lanterns"})).unwrap();
    let results = engine.search(&request, &Cancellation::default()).unwrap();
    assert_eq!(results.hits.len(), 1);
    let LibraryObject::Record(book) = &results.hits[0].item.object else {
        panic!("a book")
    };
    assert_eq!(book.csl["title"], "Lanterns of the invented coast");
    assert_eq!(book.csl["publisher"], "Imaginary Press");
}

#[test]
fn imported_file_survives_refresh_key_change_move_detach_and_reimport() {
    use ibis_core::contract::picker::PickerIntent;
    use ibis_core::contract::picker::{PickerOpenResult, PickerState};
    use ibis_engine::settings::{LibrarySetting, SettingsError};
    use ibis_engine::{
        ShellMethod,
        picker::connection::{Access, Checks, Connection, Histories, Services, Turned},
    };
    use std::sync::{Arc, mpsc};
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let owner = Arc::new(ibis_engine::settings::Owner::open(settings.clone()));
    let path = dir.path().join("source.bib");
    let moved = path.with_file_name("moved.bib");
    let write = |key: &str, title: &str| {
        std::fs::write(
            &path,
            format!("@book{{{key},title={{{title} Tides}},doi={{10.1234/reef}}}}"),
        )
        .unwrap();
    };
    let open = |path: Option<&std::path::Path>, title: &str, key: &str| {
        owner
            .change(|saved| {
                saved.portable.library = path.map(|p| LibrarySetting::Bibtex(p.to_owned()));
                Ok::<_, SettingsError>(())
            })
            .unwrap();
        let (send, loaded) = mpsc::channel();
        let services = Services {
            engine: &|| Ok(Engine::new()?.without_file_watches()),
            settings: &|_| owner.clone(),
            histories: &Histories::default(),
            problems: &ibis_engine::diagnostics::Problems::default(),
            checks: &Checks::default(),
            wake_changes: Arc::new(|| {}),
            library_changed: Arc::new(move |completion| send.send(completion).unwrap()),
        };
        let mut picker = Connection::new(services, Access::Private { paste: false }, settings.clone()).unwrap();
        let call = |picker: &mut Connection, method, args| match picker
            .answer(method, &args, std::time::Instant::now(), |_| unreachable!())
            .unwrap()
        {
            Turned::Reply(reply) => reply.unwrap(),
            _ => unreachable!(),
        };
        let opened: PickerOpenResult =
            serde_json::from_value(call(&mut picker, ShellMethod::Open, json!({"language":"en-US"}))).unwrap();
        if opened
            .libraries
            .first()
            .is_some_and(|l| l.condition == ibis_core::contract::picker::PickerLibraryCondition::Loading)
        {
            picker
                .complete_library(loaded.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
                .unwrap();
        }
        let state: PickerState = serde_json::from_value(call(
            &mut picker,
            ShellMethod::Act,
            json!(PickerIntent::Type { query: "tides".into() }),
        ))
        .unwrap();
        let rows: Vec<_> = state.screen.sections.iter().flat_map(|s| &s.rows).collect();
        assert_eq!(rows.len(), usize::from(path.is_some()));
        rows.first().map(|row| {
            assert_eq!(row.title, title);
            assert_eq!(row.citation_key.as_deref(), Some(key));
            row.id.clone()
        })
    };
    write("reef", "Invented");
    let first = open(Some(&path), "Invented Tides", "reef");
    write("waves", "Revised");
    assert_eq!(open(Some(&path), "Revised Tides", "waves"), first);
    std::fs::rename(&path, &moved).unwrap();
    assert_eq!(open(Some(&path), "Revised Tides", "waves"), first);
    assert_eq!(open(Some(&moved), "Revised Tides", "waves"), first);
    assert_eq!(open(None, "Revised Tides", "waves"), None);
    assert_eq!(open(Some(&moved), "Revised Tides", "waves"), first);
}

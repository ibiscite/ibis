use crate::support::zotero as fixture;
use ibis_core::contract::{ErrorCode, ErrorReason, GoldenCase};
use ibis_engine::{Cancellation, Engine, Method, request::ZoteroLibrary};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[test]
fn tag_filter_scopes_pasted_keys_and_keeps_citation_fingerprints() {
    use ibis_core::contract::{ItemRef, LibraryObject, Snapshot, Tag};
    use std::sync::Arc;

    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let original = engine.snapshot().unwrap();
    let first = original.objects()[0].object.clone();
    let id = first.id().clone();
    let LibraryObject::Record(mut second) = first.clone() else {
        panic!("reference")
    };
    second.id.key = "SYNTH567".into();
    second.citation_keys[0].value = "Unsorted2026".into();
    let records = vec![first, LibraryObject::Record(second)];
    let before = Snapshot::new(records.clone()).unwrap();
    let mut objects = records;
    objects.push(LibraryObject::Tag(Tag {
        id: ItemRef {
            library: id.library.clone(),
            key: "tag:maps".into(),
        },
        name: "Maps".into(),
        items: vec![id.clone()],
    }));
    let filtered = Snapshot::new(objects).unwrap();
    assert_eq!(before.fingerprints().cite, filtered.fingerprints().cite);
    assert_ne!(before.fingerprints().full, filtered.fingerprints().full);
    let engine = Engine::from_snapshot(Arc::new(filtered));
    let result = engine
        .dispatch(
            Method::Search,
            &json!({
                "query":"@Unsorted2026 @Synthetic2026","tag":"maps","limit":1,
            }),
            &cancel,
        )
        .unwrap();
    assert_eq!(result.data["hits"].as_array().unwrap().len(), 1);
    assert_eq!(result.data["hits"][0]["item"]["object"]["data"]["id"], json!(id));
    assert_eq!(result.data["list"]["missing"], json!(["Unsorted2026"]));
}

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
                .open_file_id(&directory.path().join("unreadable.bib"), &cancel)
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
        "a failed read can’t keep a copy ready"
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
    let read_at = engine.libraries().unwrap().libraries[0].updated_at_ms;
    let mut case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    case.request.items[0].item = engine.snapshot().unwrap().objects()[0].object.id().clone();
    server.sharing_off.store(true, Ordering::Relaxed);
    // Reloading everything reports each library's own health, not one failure.
    engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &cancel)
        .unwrap();
    let info = engine.libraries().unwrap();
    assert_eq!(info.libraries[0].objects, 1, "the last good references stay");
    assert_eq!(info.libraries[0].refresh_error, Some(ErrorCode::SourceUnavailable));
    assert_eq!(info.libraries[0].refresh_reason, Some(ErrorReason::ZoteroSharingOff));
    assert_eq!(
        info.libraries[0].updated_at_ms, read_at,
        "the age is the last good read's"
    );
    // Citing never waits for Zotero: it cites from the last good read.
    let citation = engine.prepare_citation(&case.request, &cancel).unwrap();
    assert_eq!(engine.recite(&citation, &cancel).unwrap().text, "[@Synthetic2026]");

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
fn a_running_zoteros_highlights_load_on_request_with_a_citation_at_their_page() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    *server.highlight.lock().unwrap() = Some(json!({
        "key":"ANNO0001","itemType":"annotation","parentItem":"PDFA0001","annotationType":"highlight",
        "annotationText":"Invented brass lantern.","annotationComment":"Key claim","annotationPageLabel":"12",
        "annotationColor":"#ffd400","annotationSortIndex":"00001|000100|00100"
    }));
    // Ibis reads them all once in the background. Search never asks for them itself.
    let asked = || {
        let asked = server.requests.lock().unwrap();
        let asked = asked.iter().filter(|line| line.contains("itemType=annotation"));
        asked
            .filter(|line| !line.contains("/users/0/items?"))
            .cloned()
            .collect::<Vec<_>>()
    };
    engine
        .dispatch(Method::Search, &json!({"query":"lantern"}), &cancel)
        .unwrap();
    assert!(asked().is_empty());
    let listed = engine
        .dispatch(
            Method::Highlights,
            &json!({"item":{"by":"key","value":"Synthetic2026"}}),
            &cancel,
        )
        .unwrap()
        .data;
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["next"], serde_json::Value::Null);
    let highlight = &listed["highlights"][0];
    assert_eq!(highlight["kind"], "highlight");
    assert_eq!(highlight["text"], "Invented brass lantern.");
    assert_eq!(highlight["comment"], "Key claim");
    assert_eq!(highlight["page"], "12");
    let citation = highlight["citation"].as_str().unwrap();
    assert!(citation.starts_with("“Invented brass lantern.” ("), "{citation}");
    assert!(citation.contains("p. 12"), "{citation}");
    assert_eq!(
        highlight["zotero_uri"],
        "zotero://open-pdf/library/items/PDFA0001?annotation=ANNO0001"
    );
    // Only the linked page's attachment was asked; a link holds no highlights.
    let asked = asked();
    assert!(
        asked.len() == 1 && asked[0].contains("/items/PDFA0001/children?"),
        "{asked:?}"
    );
    let past_the_end = engine
        .dispatch(
            Method::Highlights,
            &json!({"item":{"by":"key","value":"Synthetic2026"},"from":2}),
            &cancel,
        )
        .unwrap_err();
    assert_eq!(past_the_end.code, ErrorCode::BadInput);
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

#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod picker {
    use super::fixture;
    use ibis_core::contract::picker::{
        PickerEntry, PickerIntent, PickerLibraryCondition, PickerOpenResult, PickerPresentation, PickerState,
    };
    use ibis_engine::picker::connection::{self, Turned};
    use ibis_engine::{Engine, ShellMethod, request::ZoteroLibrary, settings};
    use serde_json::{Value, json};
    use std::path::PathBuf;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::{Duration, Instant, SystemTime};

    fn assert_restored(state: &PickerState, mut expected: Vec<PickerEntry>) {
        // Undo and redo restore the rows, but issue fresh edit targets.
        for entry in &mut expected {
            entry.edit_target.revision = state.revision;
        }
        assert!(state.citation == expected);
    }

    #[test]
    fn picker_carries_a_recent_pdf_highlight_without_persisting_its_text() {
        use ibis_core::destination::{AppId, System};
        const EXCERPT: &str = "An invented brass lantern guides the crossing.";
        let shared = Shared::new();
        let zotero = match ibis_engine::SYSTEM {
            System::Macos => "org.zotero.zotero",
            System::Windows => "zotero.exe",
            _ => "zotero",
        };
        let editor = AppId {
            system: ibis_engine::SYSTEM,
            id: "invented-editor".into(),
        };
        let settings_path = shared.directory.path().join("settings.json");
        let settings = settings::Owner::open(settings_path);
        settings
            .change(|saved| {
                saved.portable.output = Some("mla".into());
                saved.remember_app_output(&editor, "apa".into());
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap();
        let annotation = |minutes_ago: u64, page: Option<&str>| {
            let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap()
                - Duration::from_secs(60 * minutes_ago);
            let minute = ibis_core::contract::utc_minute(time.as_millis().try_into().unwrap());
            json!({
                "itemType":"annotation", "annotationType":"highlight", "parentItem":"PDFA0001",
                "annotationPageLabel":page, "annotationText":EXCERPT,
                "dateModified":format!("{}:00Z", minute.trim_end_matches('Z')),
            })
        };
        let annotate = |minutes_ago, page| {
            *shared.server.highlight.lock().unwrap() = Some(annotation(minutes_ago, page));
        };
        annotate(1, Some("42"));
        *shared.server.group_highlight.lock().unwrap() = Some(annotation(0, Some("99")));
        *shared.server.added.lock().unwrap() = Some(super::harbour());

        shared.connect(|picker| {
            let (_, opened) = picker.open_with(json!({"language":"en-US", "app":editor.id}));
            assert!(opened.suggestion.is_none() && !opened.suggestion_pending);
            let typed = picker.act(PickerIntent::Type { query: "atlas".into() });
            assert!(picker.deliver(&typed));
            let open_zotero = |picker: &mut Picker<'_>| {
                let (ready, opened) = picker.open_with(json!({"language":"en-US", "app":zotero}));
                assert!(ready && opened.suggestion_pending && opened.suggestion.is_none());
                opened
            };
            let await_highlight = |picker: &mut Picker<'_>, mut state: PickerState| {
                let started = Instant::now();
                while state.suggestion_pending {
                    assert!(started.elapsed() < Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(5));
                    state = picker.act(PickerIntent::Presentation {
                        presentation: PickerPresentation::default(),
                    });
                }
                state
            };

            let _ = open_zotero(picker);
            picker.act(PickerIntent::Type {
                query: "harbour".into(),
            });
            let draft = picker.act(PickerIntent::Add {
                shown: None,
                details: None,
            });
            let previous = draft.citation[0].row.id.clone();
            let previous_details = ibis_core::contract::picker::PickerDetails {
                locator: Some(ibis_core::contract::Locator {
                    term: ibis_core::contract::LocatorTerm::Page,
                    value: "17".into(),
                }),
                ..Default::default()
            };
            picker.act(PickerIntent::Details {
                target: draft.citation[0].edit_target.clone(),
                details: previous_details.clone(),
                keep_search: None,
            });
            picker.act(PickerIntent::UseFormat {
                id: Some("pandoc".into()),
            });
            picker.act(PickerIntent::Dismiss);
            let (ready, resumed) = picker.open_with(json!({"language":"en-US", "app":zotero, "resume":true}));
            assert!(ready && resumed.suggestion_pending);
            assert_eq!(resumed.citation[0].row.id, previous);
            let state = await_highlight(picker, resumed);
            let card = state.suggestion.unwrap();
            assert_eq!(card.title, "Invented atlas");
            assert_eq!(card.excerpt, EXCERPT);
            assert_eq!(card.page.as_deref(), Some("p. 42"));
            assert_eq!(card.action_label, "Cite This Page");
            assert!(shared.server.requests.lock().unwrap().iter().all(|request| {
                !request.contains("/groups/7/items?itemType=annotation") && !request.contains("/users/0/groups?")
            }));
            let added = picker.act(PickerIntent::CiteSuggestion { offer: card.offer });
            assert_eq!(added.format.as_deref(), Some("apa"));
            assert!(added.format_held && added.can_undo);
            assert_eq!(added.citation.len(), 1);
            assert!(added.citation[0].added);
            assert_eq!(added.citation[0].row.id, card.item.unwrap());
            assert_eq!(added.citation[0].details.locator.as_ref().unwrap().value, "42");
            assert_eq!(
                added.screen.preview.as_ref().map(|preview| &preview.text),
                card.citation.as_ref()
            );
            let undone = picker.act(PickerIntent::Undo);
            assert_eq!(undone.format.as_deref(), Some("pandoc"));
            assert!(undone.format_held);
            assert_eq!(undone.citation.len(), 1);
            assert_eq!(undone.citation[0].row.id, previous);
            assert_eq!(undone.citation[0].details, previous_details);
            assert!(undone.can_redo);
            let redone = picker.act(PickerIntent::Redo);
            assert_eq!(redone.format, added.format);
            assert!(redone.format_held && redone.can_undo);
            assert_restored(&redone, added.citation);
            let undone_again = picker.act(PickerIntent::Undo);
            assert_eq!(undone_again.format, undone.format);
            assert_restored(&undone_again, undone.citation);
            let added = picker.act(PickerIntent::Redo);
            let draft = std::fs::read_to_string(shared.directory.path().join("picker-draft.json")).unwrap();
            assert!(!draft.contains(EXCERPT));
            assert!(picker.deliver(&added));
            for file in ["recents.json", "settings.json"] {
                let text = std::fs::read_to_string(shared.directory.path().join(file)).unwrap();
                assert!(!text.contains(EXCERPT));
            }
            let report = picker.call(ShellMethod::Diagnostics, json!({}));
            assert!(!report.to_string().contains(EXCERPT));

            annotate(11, Some("42"));
            let opened = open_zotero(picker);
            assert!(await_highlight(picker, opened).suggestion.is_none());
            for page in [None, Some("   "), Some("4\n2")] {
                annotate(0, page);
                let opened = open_zotero(picker);
                assert!(await_highlight(picker, opened).suggestion.is_none());
                assert!(
                    picker
                        .act(PickerIntent::CiteSuggestion { offer: 0 })
                        .citation
                        .iter()
                        .all(|entry| !entry.added)
                );
            }
            annotate(0, Some("42"));
            let query = "Invented atlas";
            for intent in [
                PickerIntent::Type { query: query.into() },
                PickerIntent::ScreenText {
                    lines: vec![query.into()],
                },
            ] {
                let _ = open_zotero(picker);
                let searched = picker.act(intent);
                assert_eq!(searched.query, query);
                assert!(searched.suggestion.is_none() && !searched.suggestion_pending);
                assert!(picker.act(PickerIntent::ClearSearch).suggestion.is_none());
            }
            picker.act(PickerIntent::Dismiss);
            *shared.server.group_highlight.lock().unwrap() = None;

            settings
                .change(|saved| {
                    saved.portable.library = Some(settings::LibrarySetting::Zotero(ZoteroLibrary::Group(7).into()));
                    Ok::<_, settings::SettingsError>(())
                })
                .unwrap();
            // The group has the same item key as the personal library.
            let opened = open_zotero(picker);
            assert!(await_highlight(picker, opened).suggestion.is_none());
        });
    }

    #[test]
    fn words_marked_in_zotero_find_the_paper_and_cite_their_page() {
        const EXCERPT: &str = "An invented brass lantern guides the crossing.";
        let shared = Shared::new();
        // The first answer is cut short: the next opening asks again.
        *shared.server.highlight.lock().unwrap() = Some(json!({"key":"ANNO0001", "itemType":"annotation"}));
        let whole = Some(json!({
            "key":"ANNO0001", "version":1, "itemType":"annotation", "annotationType":"highlight",
            "parentItem":"PDFA0001", "annotationPageLabel":"xxiv", "annotationText":EXCERPT, "annotationComment":"Key claim",
            "annotationSortIndex":"00049|000100|00100", "dateModified":"2026-01-02T03:04:00Z",
        }));
        shared.connect(|picker| {
            let page = |state: &PickerState| {
                let entry = state.citation.first()?;
                Some(entry.details.locator.as_ref()?.value.clone())
            };
            assert!(picker.open(false).0);
            let started = Instant::now();
            let read = || {
                shared
                    .server
                    .requests
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|line| line.contains("annotation"))
            };
            while !read() {
                assert!(started.elapsed() < Duration::from_secs(5), "highlights were never read");
                std::thread::sleep(Duration::from_millis(10));
            }
            *shared.server.highlight.lock().unwrap() = whole;
            picker.act(PickerIntent::Dismiss);
            assert!(picker.open(false).0);
            // The highlights are read beside the picker.
            // Words of its PDF can find the paper sooner, so wait for the highlight itself.
            let mut highlighted = || {
                let query = "brass crossing".into();
                let found = picker.act(PickerIntent::Type { query });
                let mut reasons = found.screen.references().flat_map(|row| &row.match_reasons);
                reasons.any(|reason| reason.starts_with("Highlight"))
            };
            while !highlighted() {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "highlights never became searchable"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            let asked = || {
                let asked = shared.server.requests.lock().unwrap();
                asked.iter().filter(|line| line.contains("annotation")).count()
            };
            let before = asked();
            let mut typed = |query: &str| picker.act(PickerIntent::Type { query: query.into() });
            let found = typed("lantern claim");
            let row = &found.screen.sections[0].rows[0];
            assert_eq!(row.title, "Invented atlas");
            // The marks keep a page's direction apart from the words around it.
            assert_eq!(row.match_reasons, ["Highlight, p. \u{2068}xxiv\u{2069}"]);
            assert_eq!(page(&found).as_deref(), Some("xxiv"));
            assert!(found.screen.preview.as_ref().unwrap().text.contains("xxiv"));
            assert_eq!(page(&typed("lantern claim, p. 40")).as_deref(), Some("40"));
            // Found by its title, it has no page.
            assert_eq!(page(&typed("invented atlas")), None);
            assert_eq!(asked(), before, "typing asked Zotero");

            let found = typed("lantern claim");
            let press = PickerIntent::Type {
                query: "lantern claim".into(),
            };
            assert!(picker.deliver(&found));
            picker.act(press);
            let added = picker.act(PickerIntent::Add {
                shown: None,
                details: None,
            });
            assert_eq!(page(&added).as_deref(), Some("xxiv"));
            picker.act(PickerIntent::Dismiss);
            for file in std::fs::read_dir(shared.directory.path()).unwrap().flatten() {
                if let Ok(text) = std::fs::read_to_string(file.path()) {
                    assert!(!text.contains(EXCERPT), "{:?}", file.file_name());
                }
            }
            let report = picker.call(ShellMethod::Diagnostics, json!({}));
            assert!(!report.to_string().contains(EXCERPT));
        });
    }

    fn with_marked_atlas(rows_first: bool, body: impl FnOnce(&mut Picker<'_>)) {
        let shared = Shared::new();
        let text = if rows_first {
            "Invented roads and a brass lantern"
        } else {
            *shared.server.added.lock().unwrap() = Some(super::harbour());
            "An invented atlas and a brass lantern"
        };
        *shared.server.highlight.lock().unwrap() = Some(json!({
            "key":"ANNO0001", "version":1, "itemType":"annotation", "annotationType":"highlight",
            "parentItem":"PDFA0001", "annotationPageLabel":"42", "annotationText":text, "annotationComment":"",
            "annotationSortIndex":"00042|000100|00100", "dateModified":"2026-01-02T03:04:00Z",
        }));
        shared.connect(|picker| {
            assert!(picker.open_with(json!({"language":"en-US","rows_first":rows_first})).0);
            let started = Instant::now();
            while picker.search("brass lantern").is_empty() {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "highlights never became searchable"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            body(picker);
        });
    }

    fn press_return(picker: &mut Picker<'_>, shown: &PickerState) -> PickerState {
        picker.act(
            serde_json::from_value(json!({
                "intent":"enter", "shown":shown.revision, "run_action":true
            }))
            .unwrap(),
        )
    }

    #[test]
    fn rows_first_keeps_the_visible_previews_page_until_the_new_preview_arrives() {
        with_marked_atlas(true, |picker| {
            let type_words =
                |picker: &mut Picker<'_>, words: &str| picker.act(PickerIntent::Type { query: words.into() });
            type_words(picker, "brass lantern");
            let shown = picker.act(PickerIntent::Preview);
            assert!(shown.screen.preview.as_ref().unwrap().text.contains("42"));
            let rows = type_words(picker, "invented atlas");
            assert!(rows.screen.shown_preview.as_ref().unwrap().text.contains("42"));
            assert!(rows.citation[0].details.locator.is_none());
            let changed = press_return(picker, &rows);
            assert!(changed.deliver.is_none());
            assert!(!changed.screen.preview.as_ref().unwrap().text.contains("42"));
            assert!(press_return(picker, &changed).deliver.is_some());

            // The reverse change also waits, but typing a page takes effect right away.
            let rows = type_words(picker, "brass lantern");
            assert!(rows.screen.shown_preview.is_some());
            let changed = press_return(picker, &rows);
            assert!(changed.deliver.is_none());
            assert!(changed.screen.preview.as_ref().unwrap().text.contains("42"));
            let rows = type_words(picker, "brass lantern, p. 63");
            let sent = press_return(picker, &rows);
            assert!(sent.deliver.is_some());
            assert_eq!(sent.citation[0].details.locator.as_ref().unwrap().value, "63");
        });
    }

    #[test]
    fn a_semicolon_keeps_the_page_of_the_best_or_chosen_row() {
        with_marked_atlas(false, |picker| {
            for (words, choose, page) in [
                ("invented atlas", false, Some("42")),
                ("atlas invented", false, None),
                ("brass lantern", true, Some("42")),
                ("invented atlas, p. 63", false, Some("63")),
                ("brass lantern, p. 63", true, Some("63")),
            ] {
                let first = picker.act(PickerIntent::Type { query: words.into() });
                if choose {
                    picker.act(PickerIntent::Highlight {
                        item: first.highlight.unwrap(),
                    });
                }
                let shown = picker.act(PickerIntent::Type {
                    query: format!("{words}; harbour charts"),
                });
                assert_eq!(shown.citation.len(), 2, "{words}");
                let first_page =
                    |state: &PickerState| state.citation[0].details.locator.as_ref().map(|p| p.value.clone());
                assert_eq!(first_page(&shown).as_deref(), page);
                assert!(shown.citation[1].details.locator.is_none());
                let preview = &shown.screen.preview.as_ref().unwrap().text;
                match page {
                    Some(label) => assert!(preview.contains(label)),
                    None => assert!(!preview.contains("42")),
                }
                if page == Some("42") {
                    let blind =
                        picker.act(serde_json::from_value(json!({"intent":"enter","run_action":true})).unwrap());
                    assert!(blind.deliver.is_none());
                }
                let sent = press_return(picker, &shown);
                assert!(sent.deliver.is_some());
                assert_eq!(first_page(&sent).as_deref(), page);
            }
        });
    }

    #[test]
    fn a_repeated_title_takes_the_typed_page_over_a_proposal() {
        with_marked_atlas(false, |picker| {
            let check = |state: &PickerState, page: &str| {
                assert_eq!(state.citation.len(), 1);
                assert_eq!(state.citation[0].details.locator.as_ref().unwrap().value, page);
                assert!(state.screen.preview.as_ref().unwrap().text.contains(page));
            };
            for (query, page) in [
                ("invented atlas; invented atlas, p. 63", "63"),
                ("atlas invented; invented atlas, p. 63", "63"),
                ("invented atlas; invented atlas, p. 63;", "63"),
                ("invented atlas, p. 17; invented atlas, p. 63", "17"),
                ("invented atlas; invented atlas, p. 42", "42"),
            ] {
                let shown = picker.act(PickerIntent::Type { query: query.into() });
                check(&shown, page);
                // Even a typed 42 is the person's own page.
                let sent = picker.act(serde_json::from_value(json!({"intent":"enter","run_action":true})).unwrap());
                assert!(sent.deliver.is_some(), "{query}");
                check(&sent, page);
            }
            picker.act(PickerIntent::Type {
                query: "invented atlas, p. 17".into(),
            });
            picker.act(PickerIntent::Add {
                shown: None,
                details: None,
            });
            let held = picker.act(PickerIntent::Type {
                query: "invented atlas; invented atlas, p. 63".into(),
            });
            check(&held, "17");
        });
    }

    #[test]
    fn return_delivers_the_previewed_highlight_page_or_the_page_typed() {
        let mark = |key: &str, page: &str, text: &str, comment: &str| {
            json!({
                "key":key, "version":1, "itemType":"annotation", "annotationType":"highlight",
                "parentItem":"PDFA0001", "annotationPageLabel":page, "annotationText":text, "annotationComment":comment,
                "annotationSortIndex":key, "dateModified":"2026-01-02T03:04:00Z",
            })
        };
        for second in [false, true] {
            let shared = Shared::new();
            let mut marks = vec![
                mark("ANNO0001", "42", "The invented atlas", ""),
                mark("ANNO0002", "xii", "A brass lantern", ""),
                mark("ANNO0003", "S12", "A map", "Check the crossing"),
                mark("ANNO0004", "1204-05", "A copper kettle", ""),
            ];
            if second {
                marks.push(mark("ANNO0005", "57", "The invented atlas", ""));
            }
            *shared.server.highlight.lock().unwrap() = Some(Value::Array(marks));
            shared.connect(|picker| {
                assert!(picker.open(false).0);
                let started = Instant::now();
                while picker.search("brass lantern").is_empty() {
                    assert!(
                        started.elapsed() < Duration::from_secs(5),
                        "highlights never became searchable"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
                for (words, expected) in [
                    ("invented atlas", (!second).then_some("42")),
                    ("invented atla", None),
                    ("atlas invented", None),
                    ("invented atlas, p. 63", Some("63")),
                    ("brass lantern", Some("xii")),
                    ("check the crossing", Some("S12")),
                    ("copper kettle", Some("1204-05")),
                ] {
                    let shown = picker.act(PickerIntent::Type { query: words.into() });
                    let page =
                        |state: &PickerState| state.citation[0].details.locator.as_ref().map(|p| p.value.clone());
                    assert_eq!(page(&shown).as_deref(), expected, "{words}");
                    let reasons = &shown.screen.sections[0].rows[0].match_reasons;
                    if words == "invented atlas" {
                        assert!(reasons.iter().any(|reason| reason.contains("42")));
                        assert_eq!(reasons.iter().any(|reason| reason.contains("57")), second);
                    }
                    let preview = shown.screen.preview.as_ref().unwrap();
                    match expected {
                        // A citation style can expand a range or change its dash.
                        Some("1204-05") => assert!(preview.text.contains("1204") && preview.text.contains("05")),
                        Some(page) => assert!(preview.text.contains(page), "{}", preview.text),
                        None => assert!(!preview.text.contains("42") && !preview.text.contains("57")),
                    }
                    let sent = picker.act(
                        serde_json::from_value(json!({
                            "intent":"enter", "shown":shown.revision, "run_action":true, "copy":true
                        }))
                        .unwrap(),
                    );
                    assert_eq!(page(&sent), page(&shown));
                    let grant = sent.deliver.as_ref().unwrap();
                    let ready = sent.screen.preview.as_ref().unwrap();
                    assert_eq!(ready.text, preview.text);
                    assert_eq!(grant.ticket, ready.ticket);
                    assert_eq!(grant.content_hash, ready.content_hash);
                    // The copy callback checks the actual text against this preview.
                    assert!(picker.deliver(&sent));
                }
            });
        }
    }

    #[test]
    fn picker_offers_the_references_selected_in_zotero() {
        use ibis_core::contract::picker::PickerSuggestionKind;
        let zotero = match ibis_engine::SYSTEM {
            ibis_core::destination::System::Macos => "org.zotero.zotero",
            ibis_core::destination::System::Windows => "zotero.exe",
            _ => "zotero",
        };
        let pick = |key: &str| json!({"uri": format!("http://zotero.org/users/local/abcd1234/items/{key}"), "itemType":"book"});
        let shared = Shared::new();
        *shared.server.added.lock().unwrap() = Some(super::harbour());
        shared.connect(|picker| {
            let open_zotero = |picker: &mut Picker<'_>| {
                let (ready, mut state) = picker.open_with(json!({"language":"en-US", "app":zotero}));
                assert!(ready);
                let started = Instant::now();
                while state.suggestion_pending {
                    assert!(started.elapsed() < Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(5));
                    state = picker.act(PickerIntent::Presentation {
                        presentation: PickerPresentation::default(),
                    });
                }
                state
            };

            // Without Better BibTeX, nothing is suggested until the shell
            // reads the selected rows' titles; an unknown title names nothing.
            assert!(open_zotero(picker).suggestion.is_none());
            let mut state = picker.act(PickerIntent::ZoteroRows {
                titles: vec!["  invented   ATLAS. ".into(), "Not in the library".into()],
            });
            let started = Instant::now();
            while state.suggestion_pending {
                assert!(started.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(5));
                state = picker.act(PickerIntent::Presentation {
                    presentation: PickerPresentation::default(),
                });
            }
            let card = state.suggestion.unwrap();
            assert_eq!(card.kind, PickerSuggestionKind::ZoteroSelection);
            assert_eq!(card.title, "Invented atlas");
            picker.act(PickerIntent::Dismiss);
            assert!(open_zotero(picker).suggestion.is_none());
            picker.act(PickerIntent::Dismiss);

            *shared.server.better_bibtex_selection.lock().unwrap() = Some(json!([pick("SYNTH234")]));
            let card = open_zotero(picker).suggestion.unwrap();
            assert_eq!(card.kind, PickerSuggestionKind::ZoteroSelection);
            assert_eq!(card.title, "Invented atlas");
            assert_eq!(card.page, None);
            assert_eq!(card.action_label, "Cite Selection");
            let cited = picker.act(PickerIntent::CiteSuggestion { offer: card.offer });
            assert_eq!(cited.citation.len(), 1);
            assert_eq!(cited.citation[0].row.id, card.item.unwrap());
            assert_eq!(cited.citation[0].details.locator, None);
            picker.act(PickerIntent::Dismiss);

            // Notes, unknown libraries and repeats are left out; the card keeps Zotero's order.
            *shared.server.better_bibtex_selection.lock().unwrap() = Some(json!([
                pick("SYNTH567"),
                {"uri":"http://zotero.org/users/local/abcd1234/items/NOTE0001","itemType":"note"},
                {"uri":"http://zotero.org/groups/4242/items/SYNTH234","itemType":"book"},
                pick("SYNTH234"),
                pick("SYNTH567"),
            ]));
            let state = open_zotero(picker);
            let card = state.suggestion.unwrap();
            assert_eq!(card.title, "2 references selected in Zotero");
            assert_eq!(card.excerpt, "Invented harbour charts · Invented atlas");
            let cited = picker.act(PickerIntent::CiteSuggestion { offer: card.offer });
            // The style sorts the citation, and the rows follow it.
            let titles: Vec<_> = cited.citation.iter().map(|entry| entry.row.title.as_str()).collect();
            assert_eq!(titles, ["Invented atlas", "Invented harbour charts"]);
            assert!(cited.can_undo);
            assert_restored(&picker.act(PickerIntent::Undo), state.citation);

            // Typing hides the suggestion.
            let searched = picker.act(PickerIntent::Type { query: "atlas".into() });
            assert!(searched.suggestion.is_none() && !searched.suggestion_pending);
            picker.act(PickerIntent::StartOver);
            picker.act(PickerIntent::Dismiss);

            // A recent highlight comes before the selection.
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
            let minute = ibis_core::contract::utc_minute(now.as_millis().try_into().unwrap());
            *shared.server.highlight.lock().unwrap() = Some(json!({
                "itemType":"annotation", "annotationType":"highlight", "parentItem":"PDFA0001",
                "annotationPageLabel":"7", "annotationText":"Invented passage.",
                "dateModified":format!("{}:00Z", minute.trim_end_matches('Z')),
            }));
            let card = open_zotero(picker).suggestion.unwrap();
            assert_eq!(card.kind, PickerSuggestionKind::ZoteroHighlight);
        });
    }

    #[test]
    fn the_word_pane_offers_a_recent_highlight_but_not_zoteros_selection() {
        use ibis_core::contract::picker::PickerSuggestionKind;
        let word = match ibis_engine::SYSTEM {
            ibis_core::destination::System::Macos => "com.microsoft.Word",
            _ => "winword.exe",
        };
        let shared = Shared::new();
        *shared.server.added.lock().unwrap() = Some(super::harbour());
        *shared.server.better_bibtex_selection.lock().unwrap() = Some(json!([
            {"uri":"http://zotero.org/users/local/abcd1234/items/SYNTH234", "itemType":"book"}
        ]));
        let pane = PickerPresentation {
            word_pane: true,
            ..Default::default()
        };
        shared.connect(|picker| {
            let open_pane = |picker: &mut Picker<'_>| {
                let (ready, mut state) = picker.open_with(
                    json!({"language":"en-US", "app":word, "rows_first":true, "presentation":{"word_pane":true}}),
                );
                assert!(ready);
                let started = Instant::now();
                while state.suggestion_pending {
                    assert!(started.elapsed() < Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(5));
                    state = picker.act(PickerIntent::Presentation {
                        presentation: pane.clone(),
                    });
                }
                state
            };
            // A selection outlasts the moment it was made, so the pane leaves it out.
            assert!(open_pane(picker).suggestion.is_none());
            picker.act(PickerIntent::Dismiss);

            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
            let minute = ibis_core::contract::utc_minute(now.as_millis().try_into().unwrap());
            *shared.server.highlight.lock().unwrap() = Some(json!({
                "itemType":"annotation", "annotationType":"highlight", "parentItem":"PDFA0001",
                "annotationPageLabel":"7", "annotationText":"Invented passage.",
                "dateModified":format!("{}:00Z", minute.trim_end_matches('Z')),
            }));
            let card = open_pane(picker).suggestion.unwrap();
            assert_eq!(card.kind, PickerSuggestionKind::ZoteroHighlight);
            assert_eq!(card.page.as_deref(), Some("p. 7"));
            assert_eq!(card.title, "Invented atlas");
            // The document's style, not a remembered one, formats the citation.
            assert!(card.citation.is_none());
            let mut state = picker.act(PickerIntent::UseFormat {
                id: Some("pandoc".into()),
            });
            assert!(state.suggestion.is_some());
            state = picker.act(PickerIntent::CiteSuggestion { offer: card.offer });
            assert_eq!(state.format.as_deref(), Some("pandoc"));
            assert_eq!(state.citation.len(), 1);
            assert_eq!(state.citation[0].details.locator.as_ref().unwrap().value, "7");
        });
    }

    pub struct Shared {
        pub server: fixture::Server,
        pub engines: AtomicUsize,
        histories: connection::Histories,
        problems: ibis_engine::diagnostics::Problems,
        checks: connection::Checks,
        pub directory: tempfile::TempDir,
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

        pub fn restart(&mut self) {
            let path = self.directory.path().join("settings.json");
            let start = Instant::now();
            while !path.with_file_name("zotero-local.json").is_file() {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
            self.checks = connection::Checks::default();
            let preload = self
                .checks
                .preload_zotero(Engine::with_zotero_port(self.server.port).unwrap(), path);
            preload.unwrap().join().unwrap();
        }

        pub fn settings(&self) -> settings::Owner {
            settings::Owner::open(self.directory.path().join("settings.json"))
        }

        /// Keep a `.bib` of the open library, as chosen in Settings.
        pub fn keep_bib(&self) -> PathBuf {
            let path = self.directory.path().join("kept.bib");
            let file = ibis_engine::kept::accepts(&path).unwrap();
            self.settings()
                .change(|saved| {
                    saved.device.kept_bib = Some(file);
                    Ok::<_, settings::SettingsError>(())
                })
                .unwrap();
            path
        }

        /// Run `body` with a connection whose engines count themselves.
        pub fn connect<T>(&self, body: impl FnOnce(&mut Picker<'_>) -> T) -> T {
            self.connect_to(&self.server, body)
        }

        pub fn connect_to<T>(&self, server: &fixture::Server, body: impl FnOnce(&mut Picker<'_>) -> T) -> T {
            self.connect_with(server, std::convert::identity, body)
        }

        pub fn connect_with<T>(
            &self,
            server: &fixture::Server,
            configure: fn(Engine) -> Engine,
            body: impl FnOnce(&mut Picker<'_>) -> T,
        ) -> T {
            let engine = || {
                self.engines.fetch_add(1, Ordering::SeqCst);
                Engine::with_zotero_port(server.port).map(configure)
            };
            let owner = |path: PathBuf| Arc::new(settings::Owner::open(path));
            let (notify, changes) = std::sync::mpsc::channel();
            let services = connection::Services {
                engine: &engine,
                settings: &owner,
                histories: &self.histories,
                problems: &self.problems,
                checks: &self.checks,
                wake_changes: Arc::new(|| {}),
                library_changed: Arc::new(move |completion| {
                    let _ = notify.send(completion);
                }),
            };
            let access = connection::Access::Private { paste: false };
            let inner = connection::Connection::new(services, access, self.directory.path().join("settings.json"));
            body(&mut Picker {
                inner: inner.unwrap(),
                changes,
                deliveries: 0,
                said: String::new(),
            })
        }
    }

    pub struct Picker<'s> {
        pub inner: connection::Connection<'s>,
        pub changes: std::sync::mpsc::Receiver<connection::LibraryCompletion>,
        deliveries: u64,
        pub said: String,
    }

    impl Picker<'_> {
        pub fn call(&mut self, method: ShellMethod, params: Value) -> Value {
            match self.inner.answer(
                method,
                &params,
                std::time::Instant::now() + method.deadline().duration(),
                |_| unreachable!("only a delivery is held"),
            ) {
                Ok(Turned::Reply(Ok(value))) => value,
                _ => panic!("the picker answers {method:?}"),
            }
        }

        /// `library/open`, and whether its library is ready.
        pub fn open(&mut self, resume: bool) -> (bool, PickerState) {
            self.open_with(json!({"language": "en-US", "resume": resume}))
        }

        /// `library/open` with Reload.
        pub fn reload(&mut self) -> (bool, PickerState) {
            self.open_with(json!({"language": "en-US", "resume": false, "reload": true}))
        }

        fn open_with(&mut self, request: Value) -> (bool, PickerState) {
            let opened = self.opening(request);
            let opened = self.wait_until_read(opened);
            let ready = opened.libraries[0].condition == PickerLibraryCondition::Ready;
            (ready, opened.state)
        }

        /// `library/open`, the whole reply.
        pub fn opening(&mut self, request: Value) -> PickerOpenResult {
            serde_json::from_value(self.call(ShellMethod::Open, request)).unwrap()
        }

        pub fn wait_until_read(&mut self, opened: PickerOpenResult) -> PickerOpenResult {
            if opened.libraries[0].condition != PickerLibraryCondition::Loading {
                return opened;
            }
            let completion = self
                .changes
                .recv_timeout(Duration::from_secs(10))
                .expect("a pushed completion");
            let ready = self.inner.complete_library(completion).expect("the current opening");
            assert_eq!(ready.revision, opened.revision);
            assert!(ready.state.revision > opened.state.revision);
            ready
        }

        pub fn act(&mut self, intent: PickerIntent) -> PickerState {
            serde_json::from_value(self.call(ShellMethod::Act, serde_json::to_value(intent).unwrap())).unwrap()
        }

        /// What the engine kept after it refused an intent, as every shell reads it.
        pub fn kept(&mut self) -> PickerState {
            serde_json::from_value(self.call(ShellMethod::Format, json!({}))).unwrap()
        }

        /// The titles a search shows.
        pub fn search(&mut self, query: &str) -> Vec<String> {
            let state = self.act(PickerIntent::Type { query: query.into() });
            state.screen.references().map(|row| row.title.clone()).collect()
        }

        /// What the Library window shows: when it asks again, whether its rows
        /// may have changed, why Zotero can't be read, and the titles.
        /// What it says over its rows is kept in `said`.
        pub fn window(&mut self, again: bool) -> (bool, bool, Option<String>, Vec<String>) {
            while let Ok(completion) = self.changes.try_recv() {
                assert!(self.inner.complete_library(completion).is_none());
            }
            let overview = self.call(ShellMethod::HomeOverview, json!({"language": "en-US", "again": again}));
            let browse = json!({"language": "en-US", "query": {"query": "", "offset": 0}});
            let view = self.call(ShellMethod::HomeBrowse, browse);
            assert!(
                view["sources"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|source| { source["problem"] == overview["problem"] })
            );
            self.said = view["matches"].as_str().unwrap().to_owned();
            let titles = view["rows"].as_array().unwrap().iter();
            (
                overview["read_again_ms"].is_u64(),
                overview["rows_changed"] == true,
                overview["problem"].as_str().map(str::to_owned),
                titles.map(|row| row["title"].as_str().unwrap().to_owned()).collect(),
            )
        }

        /// The window once it has nothing more to ask for, and whether its rows changed on the way.
        pub fn settled_window(&mut self) -> (bool, Option<String>, Vec<String>) {
            let (start, mut changed) = (Instant::now(), false);
            loop {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(20));
                let (again, rows_changed, problem, titles) = self.window(true);
                changed |= rows_changed;
                if !again {
                    return (changed, problem, titles);
                }
            }
        }

        pub fn browse_only(&mut self) {
            let browse = json!({"language": "en-US", "query": {"query": "", "offset": 0}});
            self.call(ShellMethod::HomeBrowse, browse);
        }

        /// `picker/deliver` of the state's citation, copying: whether it was written.
        /// A failing test shows why it was not.
        pub fn deliver(&mut self, state: &PickerState) -> bool {
            let preview = state.screen.preview.as_ref().expect("a citation to deliver");
            self.deliveries += 1;
            let request = json!({"ticket": preview.ticket, "content_hash": preview.content_hash,
                "intent": {"action": "copy"}, "delivery": format!("{:032x}", self.deliveries)});
            let started = std::time::Instant::now();
            let turned = self.inner.answer(
                ShellMethod::Deliver,
                &request,
                started + ShellMethod::Deliver.deadline().duration(),
                |grant| {
                    assert_eq!(grant.text, preview.text);
                    Ok(ibis_core::contract::picker::DeliveryAck::Written)
                },
            );
            if let Ok(Turned::Reply(Err(refusal))) = &turned {
                eprintln!("refused after {:?}: {refusal:?}", started.elapsed());
            }
            matches!(turned, Ok(Turned::Delivered))
        }
    }
}

fn harbour() -> serde_json::Value {
    json!({"itemType":"book","date":"2026","citationKey":"Harbour2026","title":"Invented harbour charts","creators":[]})
}

/// The file sits in a synced folder and Ibis on another computer keeps it too.
#[test]
fn a_kept_bib_is_not_rewritten_from_references_read_before_it_changed() {
    let mut shared = picker::Shared::new();
    shared.connect(|picker| assert!(picker.open(false).0));
    shared.restart();
    let folder = shared.directory.path().to_owned();
    let read = || std::fs::read_to_string(folder.join("kept.bib")).unwrap();
    // The other computer already has the reference this one still has to read.
    let source = folder.join("elsewhere.bib");
    let entries = "@book{atlas,title={Invented atlas}}\n@book{harbour,title={Invented harbour charts}}\n";
    std::fs::write(&source, entries).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let open = json!({"action": "open-file", "path": source});
    engine
        .dispatch(Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    let outcome = ibis_engine::kept::write(&engine, &folder.join("kept.bib"));
    assert_eq!((outcome.references, outcome.error), (2, None));
    let file = ibis_engine::kept::accepts(&folder.join("kept.bib")).unwrap();
    shared
        .settings()
        .change(|saved| {
            saved.device.kept_bib = Some(file);
            Ok::<_, ibis_engine::settings::SettingsError>(())
        })
        .unwrap();
    *shared.server.added.lock().unwrap() = Some(harbour());
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        let theirs = read();
        assert!(picker.open(false).0);
        shared.server.wait_for_payload();
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(read(), theirs, "only the last copy of Zotero is open");
        shared.server.pause.store(false, Ordering::SeqCst);
        picker.inner.finish_check();
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
        let start = Instant::now();
        while !read().contains("Harbour2026") {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", read());
            std::thread::sleep(Duration::from_millis(20));
        }
    });
}

#[test]
fn a_saved_picker_shows_the_zotero_update_notice_until_the_next_successful_check() {
    let mut shared = picker::Shared::new();
    shared.connect(|picker| assert!(picker.open(false).0));
    shared.restart();
    shared.server.major.store(9, Ordering::SeqCst);
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        picker.inner.finish_check();
        use ibis_core::contract::picker::PickerIntent;
        let stale = picker.act(PickerIntent::Type { query: "atlas".into() });
        let notice = stale.screen.notice.unwrap();
        assert_eq!(notice.text, "Update to Zotero 10 to use your library in Ibis.");
        assert_eq!(notice.action_label.as_deref(), Some("Open Zotero"));
        assert!(notice.remaining_ms.is_some());
        assert_eq!(stale.screen.sections[0].rows[0].title, "Invented atlas");

        shared.server.major.store(10, Ordering::SeqCst);
        picker.act(PickerIntent::RefreshNotice {});
        picker.inner.finish_check();
        let fresh = picker.act(PickerIntent::RefreshNotice {});
        assert!(fresh.screen.notice.and_then(|notice| notice.status).is_none());
        assert_eq!(fresh.screen.sections[0].rows[0].title, "Invented atlas");
    });
}

#[test]
fn two_pickers_share_the_last_read_and_check_zotero_without_a_spare() {
    let shared = picker::Shared::new();
    shared.connect(|first| {
        assert!(first.open(false).0);
        shared.server.requests.lock().unwrap().clear();
        shared.connect(|second| {
            assert!(second.open(false).0);
            second.inner.finish_check();
            assert_eq!(second.search("atlas"), ["Invented atlas"]);
            let engines = shared.engines.load(Ordering::SeqCst);
            for _ in 0..2 {
                assert!(first.open(false).0);
                first.inner.finish_check();
                assert_eq!(first.search("atlas"), ["Invented atlas"]);
            }
            assert_eq!(shared.engines.load(Ordering::SeqCst), engines);
            let requests = shared.server.requests.lock().unwrap().clone();
            assert_eq!(requests.iter().filter(|r| r.contains("format=versions")).count(), 3);
            assert!(!requests.iter().any(|r| r.contains("itemKey=")));
            *shared.server.added.lock().unwrap() = Some(harbour());
            shared.server.gone.store(true, Ordering::SeqCst);
            first.open(false);
            first.inner.finish_check();
            assert_eq!(first.search("harbour"), ["Invented harbour charts"]);
            assert!(first.search("atlas").is_empty());
            assert_eq!(
                second.search("atlas"),
                ["Invented atlas"],
                "its earlier turn stays intact"
            );
        });
    });
}

#[test]
fn the_library_window_says_that_a_first_read_is_going_on() {
    let shared = picker::Shared::new();
    *shared.server.added.lock().unwrap() = Some(harbour());
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|window| {
        assert_eq!(window.window(false), (true, true, None, vec![]));
        assert!(window.said.starts_with("Opening "), "{}", window.said);
        shared.server.pause.store(false, Ordering::SeqCst);
        let (changed, problem, titles) = window.settled_window();
        assert!(changed && problem.is_none() && titles.contains(&"Invented atlas".to_owned()));
        assert!(window.said.ends_with("references"), "{}", window.said);
    });
}

#[test]
fn an_open_library_window_notices_that_zotero_is_back() {
    let shared = picker::Shared::new();
    shared.server.sharing_off.store(true, Ordering::SeqCst);
    let looked = || shared.server.requests.lock().unwrap().len();
    let atlas = "Invented atlas".to_owned();
    shared.connect(|window| {
        window.window(false);
        let start = Instant::now();
        while window.window(true).2.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20));
        }
        let said = window.said.clone();
        let before = looked();
        while looked() == before {
            assert!(start.elapsed() < Duration::from_secs(10), "the window looks again");
            let (again, changed, problem, titles) = window.window(true);
            assert!(again && !changed && problem.is_some() && titles.is_empty());
            assert_eq!(window.said, said, "nothing flickers meanwhile");
            std::thread::sleep(Duration::from_millis(20));
        }
        shared.server.sharing_off.store(false, Ordering::SeqCst);
        let (changed, problem, titles) = window.settled_window();
        assert!(changed && problem.is_none() && titles.contains(&atlas), "{titles:?}");
    });
}

#[test]
fn the_library_window_hears_of_references_another_opening_saved() {
    let shared = picker::Shared::new();
    shared.connect(|window| {
        window.window(false);
        window.settled_window();
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.connect(|picker| {
            assert!(picker.open(false).0);
            picker.inner.finish_check();
        });
        let (_, changed, problem, titles) = window.window(true);
        assert!(
            problem.is_none() && titles.contains(&"Invented harbour charts".to_owned()),
            "{titles:?}"
        );
        assert!(changed);
        assert!(!window.window(true).1);
    });
}

#[test]
fn the_library_window_never_waits_for_a_read() {
    use ibis_engine::settings::{LibrarySetting, SettingsError};
    let mut shared = picker::Shared::new();
    shared.connect(|picker| assert!(picker.open(false).0));
    shared.restart();
    let harbour_title = "Invented harbour charts".to_owned();
    *shared.server.added.lock().unwrap() = Some(harbour());
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|window| {
        let start = Instant::now();
        let (again, _, problem, known) = window.window(false);
        assert!(again && problem.is_none());
        assert!(
            known.contains(&"Invented atlas".to_owned()) && !known.contains(&harbour_title),
            "{known:?}"
        );
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(100));
            let (again, _, _, titles) = window.window(true);
            assert!(again);
            assert_eq!(titles, known);
        }
        shared.server.wait_for_payload();
        assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
        shared.server.pause.store(false, Ordering::SeqCst);
        let (changed, problem, titles) = window.settled_window();
        assert!(changed && problem.is_none());
        assert_eq!(titles.len(), known.len() + 1);
        assert!(titles.contains(&harbour_title));

        // A visit with nothing new in Zotero leaves the rows alone.
        assert!(window.window(false).0);
        assert_eq!(window.settled_window(), (false, None, titles.clone()));

        // Another source and back again.
        let file = shared.directory.path().join("invented.bib");
        std::fs::write(&file, "@book{lamp,title={Invented lamp}}").unwrap();
        let choose = |library| {
            shared
                .settings()
                .change(|saved| {
                    saved.portable.library = Some(library);
                    Ok::<_, SettingsError>(())
                })
                .unwrap()
        };
        choose(LibrarySetting::Bibtex(file));
        let (again, _, _, lamp) = window.window(false);
        assert!(!again);
        assert_eq!(lamp, ["Invented lamp"]);
        choose(LibrarySetting::Zotero(ZoteroLibrary::User.into()));
        assert_eq!(window.window(false).3, titles);
    });
}

/// The save makes the read that is going on out of date, so Ibis reads again.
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
        let cited = picker.act(PickerIntent::Add {
            shown: None,
            details: None,
        });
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
        let moved = picker.act(PickerIntent::Move { step: 1, shown: None });
        assert!(moved.screen.references().next().is_none());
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
            assert!(
                picker
                    .act(PickerIntent::Add {
                        shown: None,
                        details: None
                    })
                    .screen
                    .preview
                    .is_some()
            );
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
        let shown: Vec<_> = reopened.screen.references().collect();
        assert_eq!(shown.first().map(|row| row.title.as_str()), Some("Invented atlas"));
        // Neither a refused search nor Add takes up what the check found:
        // Add cites the highlighted row the shell showed.
        let long = "a".repeat(64 * 1024 + 1);
        assert!(matches!(
            picker.inner.answer(
                ibis_engine::ShellMethod::Act,
                &serde_json::json!({"intent": "type", "query": long}),
                std::time::Instant::now() + ibis_engine::ShellMethod::Act.deadline().duration(),
                |_| unreachable!()
            ),
            Ok(ibis_engine::picker::connection::Turned::Reply(Err(_)))
        ));
        let kept = picker.kept();
        let rows = kept.screen.references();
        assert_eq!(
            rows.map(|row| &row.id).collect::<Vec<_>>(),
            [&shown[0].id],
            "the same rows"
        );
        let added = picker.act(PickerIntent::Add {
            shown: None,
            details: None,
        });
        assert_eq!(added.citation.len(), 1);
        assert!(added.citation[0].row.id == shown[0].id);
        assert!(picker.deliver(&added), "copies what was shown");
        // The next search shows what Zotero holds now.
        assert!(picker.search("atlas").is_empty());
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
    });
}

#[test]
fn a_failed_reload_keeps_the_last_read_until_zotero_recovers() {
    use ibis_core::contract::picker::{PickerIntent, PickerProblemKind};

    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        shared.server.sharing_off.store(true, Ordering::SeqCst);
        let (ready, failed) = picker.reload();
        assert!(ready);
        assert_eq!(
            failed
                .screen
                .notice
                .and_then(|notice| notice.status)
                .map(|status| status.cause),
            Some(PickerProblemKind::LibraryRefreshFailed)
        );
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);

        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.server.sharing_off.store(false, Ordering::SeqCst);
        picker.open(false);
        picker.inner.finish_check();

        // The first check asks for a whole read. Later openings start it and take up its result.
        picker.open(false);
        picker.inner.finish_check();
        assert!(picker.open(false).0);
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
        let added = picker.act(PickerIntent::Add {
            shown: None,
            details: None,
        });
        assert!(picker.deliver(&added));
    });
}

#[test]
fn a_stalled_selection_does_not_hold_another_pickers_check() {
    let shared = picker::Shared::new();
    let other = fixture::Server::new();
    shared.connect(|first| {
        assert!(first.open(false).0);
        shared.connect_to(&other, |second| {
            assert!(second.open(false).0);
            // The check of this opening is over before the paper is added.
            second.inner.finish_check();
            *shared.server.added.lock().unwrap() = Some(harbour());
            shared.server.pause.store(true, Ordering::SeqCst);
            first.open(false);
            shared.server.wait_for_payload();

            *other.added.lock().unwrap() = Some(harbour());
            second.open(false);
            second.inner.finish_check();
            assert_eq!(second.search("harbour"), ["Invented harbour charts"]);
            assert!(first.search("harbour").is_empty());
            shared.server.pause.store(false, Ordering::SeqCst);
            first.inner.finish_check();
            assert_eq!(first.search("harbour"), ["Invented harbour charts"]);
        });
    });
}

#[test]
fn failed_checks_after_restart_keep_the_copy_with_a_warning_until_recovery() {
    use ibis_core::contract::picker::{PickerFix, PickerIntent};
    let mut shared = picker::Shared::new();
    shared.connect(|picker| assert!(picker.open(false).0));
    shared.restart();
    shared.server.sharing_off.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        picker.inner.finish_check();
        let stale = picker.act(PickerIntent::Type { query: "atlas".into() });
        assert_eq!(stale.screen.sections[0].rows[0].title, "Invented atlas");
        assert!(stale.screen.notice.unwrap().status.unwrap().fix == Some(PickerFix::ReloadLibrary));
        shared.server.sharing_off.store(false, Ordering::SeqCst);
        *shared.server.added.lock().unwrap() = Some(harbour());
        assert!(picker.open(true).0);
        picker.inner.finish_check();
        let recovered = picker.act(PickerIntent::Type {
            query: "harbour".into(),
        });
        assert_eq!(recovered.screen.sections[0].rows[0].title, "Invented harbour charts");
        assert!(recovered.screen.notice.and_then(|notice| notice.status).is_none());
    });
}

#[test]
fn a_restarted_zotero_is_read_again_beside_the_picker_and_taken_up_without_a_citation() {
    use ibis_core::contract::picker::PickerIntent;
    let shared = picker::Shared::new();
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        picker.search("atlas");
        assert!(
            picker
                .act(PickerIntent::Add {
                    shown: None,
                    details: None
                })
                .screen
                .preview
                .is_some()
        );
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
        // An opening with no pending citation permits the full read.
        assert!(picker.open(false).0);
        picker.inner.finish_check();
        assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
    });
}

#[test]
fn palette_opens_the_selected_zotero_reference_or_pdf_page() {
    use ibis_core::contract::picker::{PickerActionId, PickerIntent};

    let shared = picker::Shared::new();
    *shared.server.added.lock().unwrap() = Some(harbour());
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        assert_eq!(picker.search("atlas 42"), ["Invented atlas"]);
        for (query, action, uri) in [
            (
                "reveal",
                PickerActionId::RevealInZotero,
                "zotero://select/library/items/SYNTH234",
            ),
            (
                "open reference",
                PickerActionId::OpenReference,
                "zotero://open-pdf/library/items/PDFA0001",
            ),
            (
                "open at page 2",
                PickerActionId::OpenAtPage,
                "zotero://open-pdf/library/items/PDFA0001?page=2",
            ),
        ] {
            picker.act(PickerIntent::OpenPalette { target: None });
            let state = picker.act(PickerIntent::Type { query: query.into() });
            let palette = state.palette.unwrap();
            assert_eq!(palette.action, Some(action), "{query}");
            let state =
                picker.act(serde_json::from_value(serde_json::json!({"intent":"enter","run_action":true})).unwrap());
            assert_eq!(state.query, "atlas 42");
            let Some(ibis_core::contract::picker::PickerEffect::Open { uri: opened, .. }) = state.effect else {
                panic!("{query} opens no link");
            };
            assert_eq!(opened, uri, "{query}");
            assert_eq!(state.citation[0].row.title, "Invented atlas");
        }
        for (query, title, printed_page) in [
            ("atlas 42", "Invented atlas", "42"),
            ("harbour 17", "Invented harbour charts", "17"),
        ] {
            assert_eq!(picker.search(query), [title]);
            picker.act(PickerIntent::Add {
                shown: None,
                details: None,
            });
            assert_eq!(picker.search("atlas"), ["Invented atlas"]);
            picker.act(PickerIntent::OpenPalette { target: None });
            let state = picker.act(PickerIntent::Type {
                query: "open at page".into(),
            });
            let entry = state.citation.last().unwrap();
            assert_eq!(entry.row.title, title);
            assert_eq!(entry.details.locator.as_ref().unwrap().value, printed_page);
            assert_eq!(state.palette.unwrap().action, None, "{title}");
            picker.act(PickerIntent::ClosePalette);
        }
    });
}

#[test]
fn a_slow_first_read_answers_at_once_and_the_opening_arrives_once_read() {
    use ibis_core::contract::picker::{PickerEmptyKind, PickerIntent, PickerLibraryCondition, PickerPresentation};
    use std::time::{Duration, Instant};
    let shared = picker::Shared::new();
    // A citation in progress, kept for the next connection.
    shared.connect(|picker| {
        assert!(picker.open(false).0);
        picker.search("atlas");
        assert_eq!(
            picker
                .act(PickerIntent::Add {
                    shown: None,
                    details: None
                })
                .citation
                .len(),
            1
        );
        picker.act(PickerIntent::Dismiss);
    });
    // Reload keeps the shared snapshot searchable while Zotero stalls.
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        let started = Instant::now();
        let opened = picker.opening(json!({"language": "en-US", "resume": true, "reload": true}));
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the opening answers at once"
        );
        assert!(opened.libraries[0].condition == PickerLibraryCondition::Loading);
        assert!(opened.status.is_empty(), "a library still loading is no problem");
        let empty = opened.state.screen.empty.as_ref().expect("the loading screen");
        assert!(matches!(empty.kind, PickerEmptyKind::Loading));
        assert!(empty.title.starts_with("Opening "), "{}", empty.title);
        assert!(opened.state.citation.is_empty(), "the draft waits for its library");

        // Other turns answer while it loads.
        let started = Instant::now();
        picker.act(PickerIntent::Presentation {
            presentation: PickerPresentation::default(),
        });
        assert!(started.elapsed() < Duration::from_secs(1));
        // The shared snapshot is already searchable, even on a fresh connection.
        let typed = picker.act(PickerIntent::Type { query: "atlas".into() });
        assert_eq!(typed.screen.sections[0].rows[0].title, "Invented atlas");
        assert!(typed.screen.empty.is_none());
        assert!(typed.screen.notice.is_some());
        assert!(picker.changes.try_recv().is_err());
        // Replacing a stalled reload keeps both the live query and the draft
        // that is still waiting to be checked against the new snapshot.
        let next = picker.opening(json!({"language":"en-US", "resume":true, "reload":true}));
        assert!(next.revision > opened.revision);
        assert_eq!(next.state.query, "atlas");
        shared.server.pause.store(false, Ordering::SeqCst);
        let ready = picker.wait_until_read(next);
        assert_eq!(ready.state.query, "atlas");
        assert!(ready.libraries[0].condition == PickerLibraryCondition::Ready);
        assert_eq!(ready.state.citation.len(), 1, "the draft resumes once read");
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);
    });
}

#[test]
fn a_file_reload_searches_the_last_snapshot_then_repeats_the_live_search() {
    use ibis_core::contract::picker::{PickerIntent, PickerLibraryCondition};
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("invented.bib");
    std::fs::write(&file, "@book{tides, title={Invented Tides}, year={2026}}").unwrap();
    let shared = picker::Shared::new();
    // Only the explicit reload should publish a new snapshot during this test.
    shared.connect_with(&shared.server, Engine::without_file_watches, |picker| {
        let first = picker.opening(json!({"language":"en-US", "file":file}));
        let ready = picker.wait_until_read(first);
        assert!(ready.libraries[0].condition == PickerLibraryCondition::Ready);
        std::fs::write(&file, "@book{tides, title={Revised Invented Tides}, year={2026}}").unwrap();
        let reload = picker.opening(json!({"language":"en-US", "file":file, "reload":true}));
        assert!(reload.libraries[0].condition == PickerLibraryCondition::Loading);
        let typed = picker.act(PickerIntent::Type { query: "tides".into() });
        assert_eq!(typed.screen.sections[0].rows[0].title, "Invented Tides");
        assert!(typed.screen.notice.is_some());
        let ready = picker.wait_until_read(reload);
        assert_eq!(ready.state.query, "tides");
        assert_eq!(ready.state.screen.sections[0].rows[0].title, "Revised Invented Tides");
    });
}

#[test]
fn a_matching_pending_read_completes_the_latest_opening_once() {
    use ibis_core::contract::picker::PickerLibraryCondition;
    let shared = picker::Shared::new();
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        let request = json!({"language": "en-US", "resume": true});
        let first = picker.opening(request.clone());
        shared.server.wait_for_payload();
        let engines = shared.engines.load(Ordering::SeqCst);
        let second = picker.opening(request);
        assert!(second.revision > first.revision);
        assert!(second.libraries[0].condition == PickerLibraryCondition::Loading);
        assert_eq!(shared.engines.load(Ordering::SeqCst), engines);
        shared.server.pause.store(false, Ordering::SeqCst);
        let ready = picker.wait_until_read(second);
        assert!(ready.libraries[0].condition == PickerLibraryCondition::Ready);
        assert!(picker.changes.try_recv().is_err());
    });
}

#[test]
fn a_profile_change_bbt_change_and_reload_each_retire_the_pending_read() {
    use ibis_core::contract::picker::{PickerIntent, PickerLibraryCondition};
    use std::time::Duration;
    let shared = picker::Shared::new();
    let settings = shared.settings();
    shared.connect(|picker| {
        let normal = json!({"language":"en-US", "resume":true});
        let first = picker.opening(normal.clone());
        let stale = picker.changes.recv_timeout(Duration::from_secs(5)).unwrap();
        settings
            .change(|saved| {
                saved.device.zotero_profile = Some("Invented second profile".into());
                Ok::<_, ibis_engine::settings::SettingsError>(())
            })
            .unwrap();

        shared.server.pause.store(true, Ordering::SeqCst);
        let profile = picker.opening(normal.clone());
        assert!(profile.libraries[0].condition == PickerLibraryCondition::Loading);
        assert!(profile.revision > first.revision);
        assert!(picker.inner.complete_library(stale).is_none());
        shared.server.wait_for_payload();

        settings
            .change(|saved| {
                saved.device.zotero_better_bibtex = Some(false);
                Ok::<_, ibis_engine::settings::SettingsError>(())
            })
            .unwrap();
        let keys = picker.opening(normal);
        assert!(keys.libraries[0].condition == PickerLibraryCondition::Loading);
        picker.act(PickerIntent::Type { query: "atlas".into() });
        picker.act(PickerIntent::Type { query: String::new() });
        let reload = picker.opening(json!({"language":"en-US", "resume":true, "reload":true}));
        assert!(reload.revision > keys.revision);
        shared.server.pause.store(false, Ordering::SeqCst);

        let ready = picker.wait_until_read(reload);
        assert!(ready.libraries[0].condition == PickerLibraryCondition::Ready);
        assert!(ready.state.query.is_empty());
        assert_eq!(picker.search("atlas"), ["Invented atlas"]);
    });
}

#[test]
fn a_slow_read_that_fails_arrives_as_the_sources_own_problem() {
    use ibis_core::contract::picker::{PickerEmptyKind, PickerFix, PickerLibraryCondition, PickerProblemKind};
    let shared = picker::Shared::new();
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        let opened = picker.opening(json!({"language": "en-US"}));
        assert!(opened.libraries[0].condition == PickerLibraryCondition::Loading);
        // Zotero stops sharing before it answers.
        shared.server.sharing_off.store(true, Ordering::SeqCst);
        shared.server.pause.store(false, Ordering::SeqCst);
        let failed = picker.wait_until_read(opened);
        assert!(failed.libraries[0].condition == PickerLibraryCondition::Unreadable);
        let [problem] = failed.status.as_slice() else {
            panic!("one problem")
        };
        assert!(problem.cause == PickerProblemKind::LibraryUnreadable);
        assert!(problem.fix == Some(PickerFix::OpenZotero));
        let empty = failed.state.screen.empty.expect("the problem screen");
        assert!(matches!(empty.kind, PickerEmptyKind::Unreadable));
    });
}

#[test]
fn choosing_another_library_or_closing_discards_a_read_still_loading() {
    use ibis_core::contract::LibraryKind;
    use ibis_core::contract::picker::PickerLibraryCondition;
    use std::time::{Duration, Instant};
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("invented.csljson");
    let lighthouse = json!([{"id": "lighthouse", "type": "book", "title": "Invented lighthouse",
        "author": [{"family": "Vale", "given": "Mira"}], "issued": {"date-parts": [[2025]]}}]);
    std::fs::write(&library, serde_json::to_vec(&lighthouse).unwrap()).unwrap();
    let shared = picker::Shared::new();
    shared.server.pause.store(true, Ordering::SeqCst);
    shared.connect(|picker| {
        let opened = picker.opening(json!({"language": "en-US"}));
        assert!(opened.libraries[0].condition == PickerLibraryCondition::Loading);
        // The file must finish opening even while Zotero still stalls.
        let chosen = picker.opening(json!({"language": "en-US", "file": library}));
        let chosen = picker.wait_until_read(chosen);
        assert!(chosen.libraries[0].condition == PickerLibraryCondition::Ready);
        assert!(chosen.libraries[0].kind != LibraryKind::Zotero);
        shared.server.pause.store(false, Ordering::SeqCst);
        assert_eq!(picker.search("lighthouse"), ["Invented lighthouse"]);
        assert!(picker.search("atlas").is_empty());
    });
    // Closing the picker while its library loads never waits for the read.
    shared.server.pause.store(true, Ordering::SeqCst);
    let started = Instant::now();
    shared.connect(|picker| {
        let opened = picker.opening(json!({"language": "en-US"}));
        assert!(opened.libraries[0].condition == PickerLibraryCondition::Loading);
    });
    assert!(started.elapsed() < Duration::from_secs(3));
    shared.server.pause.store(false, Ordering::SeqCst);
}

/// Ibis on another computer writes the shared file while this one composes.
#[test]
fn a_kept_bib_that_changes_while_it_is_composed_is_left_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("elsewhere.bib");
    let entries = "@book{Synthetic2026,title={Invented atlas}}\n@book{lake,title={Invented lake}}\n";
    std::fs::write(&source, entries).unwrap();
    let other = Engine::new().unwrap().without_file_watches();
    let open = json!({"action":"open-file","path":source});
    other
        .dispatch(Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    let theirs = folder.path().join("theirs.bib");
    assert_eq!(ibis_engine::kept::write(&other, &theirs).error, None);

    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let open = json!({"action":"open-zotero"});
    engine
        .dispatch(Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    for before in [Some(""), None] {
        let kept = folder.path().join(format!("kept {}.bib", before.is_some()));
        if let Some(before) = before {
            std::fs::write(&kept, before).unwrap();
        }
        server.requests.lock().unwrap().clear();
        // Composing waits for Better BibTeX, which answers once this is let go.
        let answer = server.better_bibtex_export.lock().unwrap();
        let outcome = std::thread::scope(|scope| {
            let writing = scope.spawn(|| ibis_engine::kept::write(&engine, &kept));
            wait_for_export(&server);
            std::fs::copy(&theirs, &kept).unwrap();
            drop(answer);
            writing.join().unwrap()
        });
        assert!(
            std::fs::read_to_string(&kept).unwrap().contains("@book{lake,"),
            "{before:?}"
        );
        assert_eq!(outcome.error.unwrap().reason, Some(ErrorReason::DestinationChanged));
    }
}

#[test]
fn a_kept_bib_takes_better_bibtexs_own_entries_while_it_answers_and_never_flips_back_silently() {
    let server = fixture::Server::new();
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("refs.bib");
    let export = |params: serde_json::Value| engine.dispatch(Method::ExportBib, &params, &cancel);
    let item = json!([{"by":"key","value":"Synthetic2026"}]);
    // Without Better BibTeX, Zotero answers 404 and Ibis writes the entry.
    let own = export(json!({"items":item})).unwrap().data;
    assert_eq!(own["better_bibtex"], false);
    assert!(own["bibtex"].as_str().unwrap().contains("Synthetic2026"));
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|line| line == "better-bibtex item.export")
    );
    // An answer that does not hold exactly the keys asked is left to Ibis.
    *server.better_bibtex_export.lock().unwrap() = Some("@book{Other2026,\n  title = {Elsewhere},\n}\n".into());
    assert_eq!(export(json!({"items":item})).unwrap().data["better_bibtex"], false);
    *server.better_bibtex_export.lock().unwrap() =
        Some("@book{Synthetic2026,\n  title = {Written by Better BibTeX},\n}\n".into());
    let bbt = export(json!({"items":item,"destination":kept})).unwrap().data;
    assert_eq!(bbt["better_bibtex"], true);
    assert_eq!(bbt["keys"], json!(["Synthetic2026"]));
    let text = std::fs::read_to_string(&kept).unwrap();
    assert!(text.starts_with(
        "% Kept by Ibis. Rewritten from your library; edit the library instead.\n\
         % Zotero entries written by Better BibTeX, with its settings.\n% "
    ));
    assert!(text.ends_with("\n\n@book{Synthetic2026,\n  title = {Written by Better BibTeX},\n}\n"));
    // Better BibTeX away: the kept file waits rather than change style.
    *server.better_bibtex_export.lock().unwrap() = None;
    let waiting = export(json!({"items":item,"destination":kept})).unwrap_err();
    assert_eq!(waiting.code, ErrorCode::SourceUnavailable);
    assert_eq!(waiting.reason, Some(ErrorReason::ZoteroNeedsOpening));
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
    // Asking for Ibis's own entries rewrites it.
    let ibis = export(json!({"items":item,"destination":kept,"exporter":"ibis"}))
        .unwrap()
        .data;
    assert_eq!(
        (ibis["better_bibtex"].clone(), ibis["written"].clone()),
        (json!(false), json!(true))
    );
}

fn until(path: &std::path::Path, what: &str) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if std::fs::read_to_string(path).unwrap_or_default().contains(what) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// The Library window stays open while the picker takes in a newer reference.
#[test]
fn a_window_with_an_earlier_read_never_writes_the_kept_bib() {
    let shared = picker::Shared::new();
    let path = shared.keep_bib();
    shared.connect(|window| {
        window.window(false);
        window.settled_window();
        assert!(until(&path, "atlas"), "first write");
        *shared.server.added.lock().unwrap() = Some(harbour());
        shared.connect(|picker| {
            assert!(picker.open(false).0);
            picker.inner.finish_check();
            assert_eq!(picker.search("harbour"), ["Invented harbour charts"]);
            assert!(until(&path, "Harbour2026"), "picker keeps it");
            window.browse_only();
            std::thread::sleep(Duration::from_millis(1500));
            let now = std::fs::read_to_string(&path).unwrap();
            assert!(now.contains("Harbour2026"), "a click in the Library window: {now}");
        });
    });
}

/// Composing waits for Better BibTeX's answer, which a test holds back.
fn wait_for_export(server: &fixture::Server) {
    let start = Instant::now();
    let asked = || {
        let requests = server.requests.lock();
        requests.is_ok_and(|lines| lines.iter().any(|line| line.ends_with("item.export")))
    };
    while !asked() {
        assert!(start.elapsed() < Duration::from_secs(10), "nothing was composed");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_window_that_held_another_library_never_writes_the_kept_bib() {
    use ibis_engine::settings::{LibrarySetting, SettingsError};
    let shared = picker::Shared::new();
    let path = shared.keep_bib();
    shared.connect(|window| {
        window.window(false);
        window.settled_window();
        assert!(until(&path, "atlas"), "first write");
        let file = shared.directory.path().join("invented.bib");
        std::fs::write(&file, "@book{lamp,title={Invented lamp}}").unwrap();
        shared
            .settings()
            .change(|saved| {
                saved.portable.library = Some(LibrarySetting::Bibtex(file));
                Ok::<_, SettingsError>(())
            })
            .unwrap();
        shared.connect(|picker| {
            assert!(picker.open(false).0);
            assert_eq!(picker.search("lamp"), ["Invented lamp"]);
            assert!(until(&path, "lamp"), "picker keeps the new library");
            assert_eq!(
                window.window(false).3,
                ["Invented lamp"],
                "the window shows the new library"
            );
            std::thread::sleep(Duration::from_millis(1500));
            let now = std::fs::read_to_string(&path).unwrap();
            assert!(
                now.contains("lamp") && !now.contains("atlas"),
                "the library before: {now}"
            );
        });
    });
}

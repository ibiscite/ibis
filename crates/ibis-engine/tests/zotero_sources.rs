use crate::support::zotero as fixture;
use ibis_core::contract::{ErrorCode, ErrorReason, GoldenCase};
use ibis_engine::{Cancellation, Engine, Method, request::ZoteroLibrary};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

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
fn a_restarted_zotero_is_read_again_beside_a_citation_that_was_started() {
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
        assert!(reopened.screen.preview.is_some());
        // The new reference can be added to it, and the citation still delivers.
        assert!(picker.open(true).0);
        let found = picker.act(PickerIntent::Type {
            query: "harbour".into(),
        });
        assert_eq!(found.screen.sections[0].rows[0].title, "Invented harbour charts");
        assert!(picker.deliver(&found));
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

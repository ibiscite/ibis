use super::*;
use crate::request::LibrariesRequest;
use ibis_core::contract::LibraryId;

const GROUPS: [WebLibrary; 2] = [WebLibrary::Group(42), WebLibrary::Group(73)];
const FIRST: &str = "groups/42/items/top?format=versions";
const SECOND: &str = "groups/73/items/top?format=versions";

#[derive(Default)]
struct Groups {
    answers: InMemory,
    requests: Vec<String>,
    missing_second: bool,
    emptied_first: bool,
    added_first: bool,
    delay: Option<&'static str>,
}

impl WebTransport for Groups {
    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
        self.requests.push(path.to_owned());
        if self.emptied_first && path.starts_with("groups/42/") {
            let listing = path == FIRST;
            let mut headers = vec![("Last-Modified-Version".into(), "8".into())];
            if !listing {
                assert!(path.contains("/collections?"));
                headers.push(("Total-Results".into(), "0".into()));
            }
            return Ok(Response {
                status: 200,
                headers,
                body: if listing { b"{}" } else { b"[]" }.to_vec(),
            });
        }
        if self.added_first && path.starts_with("groups/42/") {
            let body = if path == FIRST {
                json!({"ITEM0001": 3, "ITEM0002": 3, "ITEM0003": 8})
            } else if path.contains("/items?itemKey=ITEM0003&") {
                json!([{"key": "ITEM0003", "version": 8, "data": {"key": "ITEM0003", "version": 8,
                    "itemType": "book", "title": "Invented saved addition",
                    "creators": [{"creatorType": "author", "lastName": "Vale", "firstName": "Tomas"}],
                    "date": "2024", "dateModified": "2024-01-02T03:04:05Z"}}])
            } else {
                assert!(path.contains("/collections?"), "{path}");
                json!([])
            };
            return Ok(Response {
                status: 200,
                headers: vec![
                    ("Last-Modified-Version".into(), "8".into()),
                    ("Total-Results".into(), "0".into()),
                ],
                body: body.to_string().into_bytes(),
            });
        }
        if path == SECOND && self.missing_second {
            return Ok(Response {
                status: 404,
                headers: vec![],
                body: vec![],
            });
        }
        let suffix = path
            .strip_prefix("groups/42/")
            .or_else(|| path.strip_prefix("groups/73/"))
            .unwrap();
        let mut response = self.answers.get(&format!("users/475/{suffix}"), known)?;
        if known == Some(7) {
            assert_eq!(response.status, 304);
            if let Some(header) = self.delay.take() {
                if header == "Retry-After" {
                    response.status = 429;
                }
                response.headers.push((header.into(), "120".into()));
            }
        }
        Ok(response)
    }
}

fn groups_engine(place: &std::path::Path) -> (Engine, Arc<Mutex<Groups>>) {
    let mut engine = engine_at(url::Url::parse("http://127.0.0.1:0/").unwrap(), place, Some(KEY));
    let fake = Arc::new(Mutex::new(Groups::default()));
    let owners = Arc::get_mut(&mut engine.resources).unwrap();
    owners.web.get_mut().unwrap().test.as_mut().unwrap().transport = Some(fake.clone());
    (engine, fake)
}

fn open_groups(place: &std::path::Path) -> (Engine, Arc<Mutex<Groups>>) {
    let (engine, fake) = groups_engine(place);
    engine
        .open_zotero_web(Some(&GROUPS), false, &Cancellation::default())
        .unwrap();
    fake.lock().unwrap().requests.clear();
    (engine, fake)
}

fn reload(engine: &Engine, library: Option<LibraryId>) -> [LibraryInfo; 2] {
    let request = LibrariesRequest::Reload { library };
    let mut listed = crate::service::answers::libraries(engine, request, &Cancellation::default())
        .unwrap()
        .data
        .value
        .libraries;
    listed.sort_by_key(|info| info.zotero_web);
    let pair: [LibraryInfo; 2] = listed.try_into().unwrap();
    assert_eq!(pair.each_ref().map(|info| info.zotero_web.unwrap()), GROUPS);
    assert!(pair.iter().all(|info| info.objects == 2));
    pair
}

#[test]
fn reload_checks_one_group_or_all_and_keeps_both_after_304() {
    let place = tempfile::tempdir().unwrap();
    let (engine, fake) = open_groups(place.path());
    let listed = engine.libraries().unwrap().libraries;
    let second = listed.iter().find(|info| info.zotero_web == Some(GROUPS[1])).unwrap();
    let pair = reload(&engine, Some(second.id.clone()));
    assert_eq!(fake.lock().unwrap().requests, [SECOND]);
    assert_eq!(pair[1].revision, second.revision);
    fake.lock().unwrap().requests.clear();
    let both = reload(&engine, None);
    assert_eq!(fake.lock().unwrap().requests, [FIRST, SECOND]);
    assert!(both.iter().all(|info| info.refresh_reason.is_none()));
}

#[test]
fn reload_all_reads_files_and_web_while_single_reload_stays_scoped() {
    let place = tempfile::tempdir().unwrap();
    let (engine, fake) = open_groups(place.path());
    let cancel = Cancellation::default();
    let path = place.path().join("harbour.bib");
    std::fs::write(&path, "@book{harbour, title={Invented harbour lights}}").unwrap();
    engine.open_file(&path, &cancel).unwrap();
    let file = engine
        .libraries()
        .unwrap()
        .libraries
        .into_iter()
        .find(|info| info.zotero_web.is_none())
        .unwrap();
    let reload = |library| {
        crate::service::answers::libraries(&engine, LibrariesRequest::Reload { library }, &cancel).unwrap();
    };
    reload(Some(file.id));
    assert!(fake.lock().unwrap().requests.is_empty());
    std::fs::write(&path, "@book{harbour, title={Invented river signals}}").unwrap();
    reload(Some(zotero_web::library_id(GROUPS[0])));
    assert_eq!(fake.lock().unwrap().requests, [FIRST]);
    assert!(titles(&engine).iter().any(|title| title == "Invented harbour lights"));
    reload(None);
    assert_eq!(fake.lock().unwrap().requests, [FIRST, FIRST, SECOND]);
    assert!(titles(&engine).iter().any(|title| title == "Invented river signals"));
}

#[test]
fn a_server_delay_stops_the_next_group_and_manual_reloads_until_expiry() {
    for header in ["Retry-After", "Backoff"] {
        let place = tempfile::tempdir().unwrap();
        let (engine, fake) = open_groups(place.path());
        fake.lock().unwrap().delay = Some(header);
        let [first, second] = reload(&engine, None);
        assert_eq!(fake.lock().unwrap().requests, [FIRST]);
        let limited = Some(ErrorReason::OnlineLimited);
        assert_eq!(
            first.refresh_reason,
            if header == "Retry-After" { limited } else { None }
        );
        assert_eq!(second.refresh_reason, limited);

        // Only the server's delay remains, independent of the local sync interval.
        engine.resources.web.recover_lock().pace(|pace| pace.tried.clear());
        reload(&engine, Some(second.id));
        let cancel = Cancellation::default();
        assert_eq!(engine.zotero_web_account(&cancel).unwrap_err().reason, limited);
        assert_eq!(fake.lock().unwrap().requests, [FIRST]);

        engine
            .resources
            .web
            .recover_lock()
            .pace(|pace| pace.wait_until = Some(Instant::now()));
        let both = reload(&engine, None);
        assert_eq!(fake.lock().unwrap().requests, [FIRST, FIRST, SECOND]);
        assert!(both.iter().all(|info| info.refresh_reason.is_none()));
    }
}

#[test]
fn an_old_complete_copy_is_rebuilt_online_even_at_the_same_library_version() {
    let place = tempfile::tempdir().unwrap();
    let fake = InMemory::default();
    let cancel = Cancellation::default();
    fake.engine(place.path())
        .open_zotero_web(Some(&[USER]), false, &cancel)
        .unwrap();
    let path = place.path().join("cache/user-475.json");
    let mut old: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    old["format"] = json!(1);
    old["items"]["ITEM0001"]["data"]["title"] = json!("Invented obsolete title");
    std::fs::write(&path, old.to_string()).unwrap();

    fake.asked();
    let engine = fake.engine(place.path());
    engine.forget_zotero_web(&[], true).unwrap();
    let failure = engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap_err();
    assert_eq!(failure.reason, Some(ErrorReason::ZoteroWebKeyNeeded));
    assert!(titles(&engine).is_empty());
    assert!(fake.asked().is_empty());
    engine.save_zotero_web_key(KEY, &cancel).unwrap();
    assert_eq!(
        fake.asked(),
        ["/keys/current", "/users/475/groups?format=json&limit=100&start=0"]
    );
    engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
    assert_eq!(fake.asked().len(), 3);
    assert_eq!(titles(&engine), ["Invented harbour tides", "Invented lantern signals"]);
    assert!(
        WebCopy::from_bytes(&std::fs::read(path).unwrap(), USER)
            .unwrap()
            .complete()
    );
}

#[test]
fn a_missing_group_never_publishes_a_partial_selection() {
    let place = tempfile::tempdir().unwrap();
    let (engine, fake) = groups_engine(place.path());
    let cancel = Cancellation::default();
    fake.lock().unwrap().missing_second = true;
    let failure = engine.open_zotero_web(Some(&GROUPS), false, &cancel).unwrap_err();
    assert_eq!(failure.reason, Some(ErrorReason::SourceLibraryNotFound));
    assert!(engine.libraries().unwrap().libraries.is_empty());
    assert!(titles(&engine).is_empty());

    fake.lock().unwrap().missing_second = false;
    engine.open_zotero_web(None, true, &cancel).unwrap();
    let complete = engine.snapshot().unwrap();
    let path = place.path().join("cache/group-42.json");
    let cached = std::fs::read(&path).unwrap();
    {
        let mut groups = fake.lock().unwrap();
        groups.emptied_first = true;
        groups.missing_second = true;
    }
    let [first, second] = reload(&engine, None);
    assert_eq!(first.refresh_error, None);
    assert_eq!(second.refresh_reason, Some(ErrorReason::SourceLibraryNotFound));
    assert!(Arc::ptr_eq(&complete, &engine.snapshot().unwrap()));
    assert_eq!(std::fs::read(path).unwrap(), cached);
    fake.lock().unwrap().missing_second = false;
    let [_, recovered] = reload(&engine, Some(second.id));
    assert_eq!(recovered.refresh_error, None);
    engine.open_zotero_web(None, true, &cancel).unwrap();
    assert_eq!(engine.snapshot().unwrap().objects().len(), 2);
}

#[test]
fn an_addition_and_its_undo_show_at_once_in_a_picker_on_zotero_org() {
    let place = tempfile::tempdir().unwrap();
    let settings = place.path().join("settings.json");
    let (engine, fake) = open_groups(place.path());
    let engine = engine.with_online_settings(settings.clone());
    let before = engine.snapshot().unwrap();
    let count = |engine: &Engine| engine.snapshot().unwrap().objects().len();
    assert_eq!(count(&engine), 4);

    // The other group is gone meanwhile, and stays as it was last read.
    let target = zotero_web::library_id(GROUPS[0]);
    fake.lock().unwrap().missing_second = true;
    let _ = engine.reload_libraries(None, &Cancellation::default());
    fake.lock().unwrap().added_first = true;
    engine
        .reload_libraries(Some(&target), &Cancellation::default())
        .unwrap();
    assert!(titles(&engine).iter().any(|title| title == "Invented saved addition"));
    assert_eq!(count(&engine), 5, "no reference is offered twice");
    let known = before.objects()[0].object.id();
    assert!(engine.snapshot().unwrap().get(known).is_some());

    {
        let mut groups = fake.lock().unwrap();
        (groups.added_first, groups.emptied_first) = (false, true);
    }
    engine
        .reload_libraries(Some(&target), &Cancellation::default())
        .unwrap();
    assert!(!titles(&engine).iter().any(|title| title == "Invented saved addition"));
    assert_eq!(count(&engine), 2);
}

#[test]
fn a_document_keeps_its_details_when_zotero_org_cannot_be_read_now() {
    use crate::{FieldsRequest, FieldsResult};
    let place = tempfile::tempdir().unwrap();
    let cancel = Cancellation::default();
    let settings = place.path().join("settings.json");
    let chosen = json!({"schema_version": 2, "library": {"zotero-web": GROUPS}});
    std::fs::write(&settings, chosen.to_string()).unwrap();
    let (engine, _) = open_groups(place.path());
    let item = zotero_web::library_id(GROUPS[1]);
    let snapshot = engine.snapshot().unwrap();
    let item = snapshot.objects().iter().find(|row| row.object.id().library == item);
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app": "word", "style": "apa",
        "fields": [{"id": "one", "set": {"citation": [{"item": {"by": "id", "value": item.unwrap().object.id()}}]}}]
    }))
    .unwrap();
    let refresh = |engine: &Engine, request: &FieldsRequest| match engine.document_fields(request, &cancel).unwrap() {
        FieldsResult::Refreshed(answer) => *answer,
        refused => panic!("{refused:?}"),
    };
    let written = refresh(&engine, &request).edits.remove(0);
    let field = &mut request.fields[0];
    // The document holds a correction that the copy here has not read yet.
    field.code = written.code.replace("Invented", "Corrected");
    assert_ne!(field.code, written.code);
    (field.text, field.set) = (written.text, None);
    request.current_library = true;

    let current = |missing| {
        let (engine, fake) = groups_engine(place.path());
        fake.lock().unwrap().missing_second = missing;
        crate::picker::connection::current_library(engine, &settings, &cancel).unwrap()
    };
    let kept = refresh(&current(true), &request);
    assert!(kept.outdated && kept.edits.is_empty(), "{:?}", kept.edits);
    let updated = refresh(&current(false), &request);
    assert!(!updated.outdated && updated.edits[0].code.contains("Invented"));
}

#[test]
fn a_shortcut_reads_and_syncs_only_the_web_library_that_is_on() {
    use crate::settings::{LibrarySetting, Owner, SettingsError, WebLibraries};
    use crate::system_actions::{Spotlight, perform};
    use ibis_core::contract::Language;
    use ibis_core::contract::system_actions::{SystemAction, SystemActionRequest, SystemActionResult};

    let place = tempfile::tempdir().unwrap();
    let (host, fake) = groups_engine(place.path());
    let settings = Owner::open(place.path().join("settings.json"));
    let [on, off] = GROUPS.map(zotero_web::library_id);
    let allow = |shortcuts: &[&LibraryId]| {
        settings
            .change(|saved| {
                saved.portable.library = WebLibraries::new(GROUPS.to_vec()).map(LibrarySetting::ZoteroWeb);
                saved.portable.online_actions = Some(false);
                saved.device.spotlight_libraries = [on.clone(), off.clone()].into();
                saved.device.shortcuts_libraries = shortcuts.iter().copied().cloned().collect();
                Ok::<_, SettingsError>(())
            })
            .unwrap();
    };
    let run = |action| {
        let request = SystemActionRequest {
            language: Language::English,
            file: None,
            action,
        };
        perform(request, settings.path(), || Ok(host.clone()), &mut Spotlight::default())
    };
    let search = || match run(SystemAction::Search {
        query: "harbour".into(),
    }) {
        Ok(SystemActionResult::References { references }) => Ok(references.len()),
        Err(error) => Err(error.reason),
        _ => panic!("expected references"),
    };
    let only_first = || {
        let requests = std::mem::take(&mut fake.lock().unwrap().requests);
        assert!(
            requests.iter().all(|path| path.starts_with("groups/42/")),
            "{requests:?}"
        );
        requests.len()
    };

    // Spotlight has both, which starts nothing for a shortcut.
    allow(&[]);
    assert_eq!(search(), Err(Some(ErrorReason::ShortcutsPermission)));
    assert_eq!(only_first(), 0);

    // The other group is gone from zotero.org. That stops only what uses it.
    fake.lock().unwrap().missing_second = true;
    allow(&[&on]);
    assert_eq!(search(), Ok(1));
    assert!(only_first() > 0);
    let lookup = run(SystemAction::Lookup {
        identifier: "10.98765/missing".into(),
    });
    assert_eq!(lookup.err().unwrap().reason, Some(ErrorReason::OnlineActionsOff));
    only_first();
    let kept = |name: &str| place.path().join("cache").join(name).exists();
    assert!(kept("group-42.json") && !kept("group-73.json"));

    // The app's own session still opens both, and a shortcut leaves it as it is.
    assert!(host.libraries().unwrap().libraries.is_empty());
    fake.lock().unwrap().missing_second = false;
    host.open_zotero_web(Some(&GROUPS), false, &Cancellation::default())
        .unwrap();
    assert!(fake.lock().unwrap().requests.iter().any(|path| path == SECOND));
    fake.lock().unwrap().requests.clear();
    let before = host.state().unwrap();
    assert_eq!(search(), Ok(1));
    only_first();
    assert!(before.same_publication(&host.state().unwrap()));
    assert_eq!(host.resources.web.recover_lock().current.chosen, GROUPS);
}

#[test]
fn a_sync_of_one_library_does_not_put_off_the_others() {
    let place = tempfile::tempdir().unwrap();
    let (first, _) = open_groups(place.path());
    drop(first);
    for (synced, due) in [(&GROUPS[..], false), (&GROUPS[..1], true)] {
        let (engine, fake) = groups_engine(place.path());
        let now = Instant::now();
        engine
            .resources
            .web
            .recover_lock()
            .pace(|pace| pace.tried.extend(synced.iter().map(|library| (*library, now))));
        engine
            .open_zotero_web(Some(&GROUPS), false, &Cancellation::default())
            .unwrap();
        engine.wait_for_web();
        assert_eq!(fake.lock().unwrap().requests.iter().any(|path| path == SECOND), due);
    }
}

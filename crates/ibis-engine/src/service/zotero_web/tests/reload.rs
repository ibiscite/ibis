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
    delay: Option<&'static str>,
}

impl WebTransport for Groups {
    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
        self.requests.push(path.to_owned());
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
        engine.resources.web.recover_lock().pace(|pace| pace.tried = None);
        reload(&engine, Some(second.id));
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
    fake.lock().unwrap().missing_second = true;
    let [first, second] = reload(&engine, None);
    assert_eq!(first.refresh_error, None);
    assert_eq!(second.refresh_reason, Some(ErrorReason::SourceLibraryNotFound));
    assert!(Arc::ptr_eq(&complete, &engine.snapshot().unwrap()));
    fake.lock().unwrap().missing_second = false;
    let [_, recovered] = reload(&engine, Some(second.id));
    assert_eq!(recovered.refresh_error, None);
}

use super::*;
use crate::citations::SessionId;
use std::sync::mpsc;

/// Version 8 removes both references. Hold its first response until the
/// picker is delivering a citation from the complete version 7 copy.
struct StalledRefresh {
    started: mpsc::Sender<()>,
    resume: mpsc::Receiver<()>,
}

impl WebTransport for StalledRefresh {
    fn get(&mut self, path: &str, known: Option<u64>) -> Result<Response, TransportError> {
        let mut headers = vec![("Last-Modified-Version".into(), "8".into())];
        let body = match path {
            "users/475/items/top?format=versions" => {
                assert_eq!(known, Some(7));
                self.started.send(()).unwrap();
                self.resume.recv_timeout(Duration::from_secs(10)).unwrap();
                b"{}"
            }
            "users/475/collections?format=json&include=data&limit=100&start=0" => {
                headers.push(("Total-Results".into(), "0".into()));
                b"[]"
            }
            _ => panic!("unexpected Web request {path}"),
        };
        Ok(Response {
            status: 200,
            headers,
            body: body.to_vec(),
        })
    }
}

#[test]
fn cached_search_and_delivery_continue_while_web_refreshes() {
    let place = tempfile::tempdir().unwrap();
    let cancel = Cancellation::default();
    let fake = InMemory::default();
    let first = fake.engine(place.path());
    first.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
    assert_eq!(web_info(&first).objects, 2);
    drop(first);

    let (started, request) = mpsc::channel();
    let (resume, gate) = mpsc::channel();
    let mut engine = fake.engine(place.path());
    let owners = Arc::get_mut(&mut engine.resources).unwrap();
    owners.web.get_mut().unwrap().test.as_mut().unwrap().transport =
        Some(Arc::new(Mutex::new(StalledRefresh { started, resume: gate })));

    engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
    request.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(engine.zotero_web_sync(&[USER]), WebSync::Running);
    engine.open_zotero_web(None, false, &cancel).unwrap();
    assert_eq!(titles(&engine), ["Invented harbour tides", "Invented lantern signals"]);
    let snapshot = engine.snapshot().unwrap();
    let record = &snapshot.objects()[0];
    let item = record.object.id();
    let draft = serde_json::from_value(json!({
        "items": [{"id": item, "cite": record.fingerprints.cite}],
        "output": {"kind": "preset", "name": "apa"}
    }))
    .unwrap();
    let citations = engine.citations();
    let shown = citations
        .preview(SessionId::PICKER, draft, cancel)
        .unwrap()
        .run()
        .unwrap();
    let checked = citations
        .commit(SessionId::PICKER, &shown.ticket, &shown.content_hash)
        .unwrap();
    {
        let _publication = engine.lock_picker_delivery(std::slice::from_ref(item)).unwrap();
        let guard = checked.check(&engine).unwrap();
        resume.send(()).unwrap();
        engine.wait_for_web();
        assert_eq!(titles(&engine).len(), 2);
        assert_eq!(guard.content().text, shown.text);
        assert!(guard.content().text.contains("Vale"));
    }
    assert_eq!(checked.check(&engine).unwrap().content().text, shown.text);
    assert!(titles(&engine).is_empty());
    assert!(checked.check(&engine).is_err());
}

#[test]
fn forgetting_a_copy_retires_an_in_flight_check_before_it_can_write_or_publish() {
    let place = tempfile::tempdir().unwrap();
    let engine = InMemory::default().engine(place.path());
    let cancel = Cancellation::default();
    engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
    let (started, request) = mpsc::channel();
    let (resume, gate) = mpsc::channel();
    engine.resources.web.recover_lock().test.as_mut().unwrap().transport =
        Some(Arc::new(Mutex::new(StalledRefresh { started, resume: gate })));
    engine.owner_pace_reset();
    std::thread::scope(|scope| {
        let check = scope.spawn(|| engine.check_zotero_web(&[USER], &cancel));
        request.recv_timeout(Duration::from_secs(10)).unwrap();
        engine.forget_zotero_web(&[USER], false).unwrap();
        resume.send(()).unwrap();
        assert_eq!(check.join().unwrap().unwrap_err().code, ErrorCode::Cancelled);
    });
    assert!(!place.path().join("cache/user-475.json").exists());
    assert_eq!(titles(&engine).len(), 2);
}

#[test]
fn a_staged_web_check_cannot_replace_a_newer_file_publication() {
    let place = tempfile::tempdir().unwrap();
    let fake = InMemory::default();
    let engine = fake.engine(place.path());
    let cancel = Cancellation::default();
    fake.empty.store(true, Ordering::Relaxed);
    engine.open_zotero_web(Some(&[USER]), false, &cancel).unwrap();
    engine.owner_pace_reset();
    fake.empty.store(false, Ordering::Relaxed);
    engine.check_zotero_web(&[USER], &cancel).unwrap();
    assert_eq!(web_info(&engine).objects, 0);

    let path = place.path().join("harbour.bib");
    std::fs::write(&path, "@book{harbour, title={Invented harbour lights}}").unwrap();
    engine.open_file(&path, &cancel).unwrap();
    assert_eq!(titles(&engine), ["Invented harbour lights"]);
    // A fresh opening can take up the kept copy against the new publication.
    engine.open_zotero_web(None, false, &cancel).unwrap();
    assert_eq!(
        titles(&engine),
        [
            "Invented harbour lights",
            "Invented harbour tides",
            "Invented lantern signals"
        ]
    );
}

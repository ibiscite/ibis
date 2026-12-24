use super::*;
use crate::{Cancellation, test_support::TestHome};
use ibis_core::contract::{Annotation, CitationRequest, Csl, LibraryKind, Snapshot};
use ibis_sources::{LoadedLibrary, SourceCapability, pdf::invented::invented_pdf};
use serde_json::{Value, json};
use std::fs;

const DOI: &str = "10.1234/tides";
const OTHER: &str = "ABCD2345";
const PERSONAL: WebLibrary = WebLibrary::User(475);
const GROUP: WebLibrary = WebLibrary::Group(42);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Device {
    Local,
    Web,
    Offline,
}
use Device::*;

fn route(d: Device) -> Route {
    match d {
        Local => Route::Local {
            server: "InventedServer".into(),
            profile: LibraryId::new("invented").unwrap(),
        },
        Web => Route::Web { account: 475 },
        Offline => panic!("no writer"),
    }
}

fn paper(title: &str) -> Csl {
    serde_json::from_value(json!({"type":"book","title":title,"DOI":DOI,"author":[{"family":"Tern"}]})).unwrap()
}

fn send(db: &LocalLibrary, intent: &Intent, token: &str, client: &Client) -> Result<State> {
    db.run(
        intent,
        None,
        |_| Ok(Some(token.into())),
        |route| {
            assert_eq!(route, &client.route);
            Ok(client.clone())
        },
    )
}

fn assign(db: &LocalLibrary, target: WebLibrary, device: &str, route: Option<Route>) -> String {
    let mut secret = String::new();
    db.assign(target, device, route, |_, token| {
        secret = token.to_owned();
        Ok(())
    })
    .unwrap();
    secret
}

fn remote(key: &str, doi: &str) -> Value {
    json!({"key":key,"version":27,"data":{"itemType":"book","title":"Private Zotero title","DOI":doi,"extra":"Private Zotero note"}})
}

fn api(kind: Device, intent: &Intent, existing: Option<&str>, status: &'static str) -> (Client, impl FnOnce()) {
    let key = intent.key.clone();
    let existing = existing.map(str::to_owned);
    let scope = match (kind, intent.target) {
        (_, GROUP) => "groups/42",
        (Web, _) => "users/475",
        (Local, _) => "users/0",
        _ => unreachable!(),
    };
    let version = if kind == Local { 31 } else { 250 };
    let steps = if existing.is_some() { 3 } else { 6 };
    zotero::tests::script(route(kind), steps, move |step, request, _| {
        let read = |path: String, value: Value| (format!("GET /api/{path}"), "200 OK", version, value);
        match step {
            0 => read(format!("{scope}/items?format=versions&limit=1"), json!({})),
            1 if existing.as_ref() == Some(&key) => read(format!("{scope}/items/{key}"), remote(&key, DOI)),
            1 => (
                format!("GET /api/{scope}/items/{key}"),
                "404 Not Found",
                version,
                Value::Null,
            ),
            2 => read(
                format!("{scope}/items/top?q=10.1234%2Ftides&qmode=everything&limit=100&start=0"),
                Value::Array(
                    existing
                        .iter()
                        .map(|key| remote(key, "https://doi.org/10.1234/TIDES"))
                        .collect(),
                ),
            ),
            3 => read(
                "items/new?itemType=book".into(),
                json!({"itemType":"book","title":"","DOI":"","creators":[]}),
            ),
            4 => read(
                "itemTypeCreatorTypes?itemType=book".into(),
                json!([{"creatorType":"author"}]),
            ),
            _ => {
                assert_eq!(request.headers["if-unmodified-since-version"], version.to_string());
                assert_eq!(request.json()[0]["key"], key);
                assert_eq!(request.json()[0]["DOI"], DOI);
                (
                    format!("POST /api/{scope}/items"),
                    status,
                    version + 1,
                    json!({"successful":{"0":{"key":key}}}),
                )
            }
        }
    })
}

fn cite(db: &LocalLibrary, item: &ItemRef) {
    let view = db.engine().snapshot().unwrap();
    let row = view.get(item).unwrap();
    assert_eq!(row.object.as_record().unwrap().citation_key(), Ok(Some("Tides")));
    let mut request: CitationRequest = serde_json::from_value(json!({
        "items":[{"item":item,"expected_cite":row.fingerprints.cite}],
        "output":{"kind":"key","syntax":"pandoc"}
    }))
    .unwrap();
    assert_eq!(
        db.engine().cite(&request, &Cancellation::default()).unwrap().text,
        "[@Tides]"
    );
    request.output = ibis_core::syntax::BibDialect::Bibtex.output();
    assert!(
        db.engine()
            .cite(&request, &Cancellation::default())
            .unwrap()
            .text
            .contains("Tides")
    );
}

fn pair(a: Device, b: Device) {
    let home = TestHome::new().unwrap();
    let open = |name: &str| LocalLibrary::open_in(&home.path().join(name)).unwrap();
    let mut left = open("a");
    let bytes = invented_pdf(&["An invented sea"], None);
    let target = if (a, b) == (Offline, Web) { GROUP } else { PERSONAL };
    let mut right = open("b");
    let writer = if b == Offline { a } else { b };
    let device = if b == Offline {
        left.zotero_device()
    } else {
        right.zotero_device()
    }
    .unwrap();
    let mut token = String::new();
    if writer != Offline {
        for local in [&left, &right] {
            let mine = local.zotero_device().unwrap() == device;
            let secret = assign(local, target, &device, mine.then(|| route(writer)));
            if mine {
                token = secret;
            }
        }
    }
    let saved = if writer == Offline {
        left.add(paper("Tides"), Some("Tides"), Some(&bytes))
    } else {
        left.add_for_zotero(paper("Tides"), Some("Tides"), Some(&bytes), target)
    }
    .unwrap();
    saved.published.unwrap();
    let item = saved.item;
    let attachment = left
        .engine()
        .snapshot()
        .unwrap()
        .objects()
        .iter()
        .find_map(|row| match &row.object {
            LibraryObject::Attachment(file) => Some(file.id.clone()),
            _ => None,
        })
        .unwrap();
    let intent = if writer == Offline {
        let view = left.engine().snapshot().unwrap();
        left.edit(
            &item,
            &view.get(&item).unwrap().fingerprints.full,
            paper("Tides revised"),
            None,
        )
        .unwrap()
        .published
        .unwrap();
        merge::save(
            &left.db,
            &LibraryObject::Annotation(Annotation {
                id: ItemRef {
                    library: left.id.clone(),
                    key: random_id().unwrap(),
                },
                parent: attachment.clone(),
                page_label: Some("1".into()),
                page_index: Some(0),
                text: "Sea".into(),
                comment: "An invented note".into(),
            }),
        )
        .unwrap();
        left.refresh().unwrap();
        cite(&left, &item);
        None
    } else {
        Some(left.queue_zotero(&item, target).unwrap())
    };
    // S5 histories plus the only S7 wire data. A fresh peer has its own
    // device ID and never imports the writer's authority.
    right.db.execute("UPDATE library SET id=?", [left.id.as_str()]).unwrap();
    right.id = left.id.clone();
    let folder = home.path().join("exchange");
    fs::create_dir(&folder).unwrap();
    let log = folder.join("a.json");
    fs::write(&log, encode(&(left.histories().unwrap(), &intent)).unwrap()).unwrap();
    let pdf = folder.join("paper.pdf");
    fs::write(&pdf, left.pdf(&attachment).unwrap()).unwrap();
    for pass in 0..2 {
        let (history, job): (Vec<merge::History>, Option<Intent>) =
            serde_json::from_slice(&fs::read(&log).unwrap()).unwrap();
        if let Some(job) = job {
            // Out of order, then repeated. Nothing can send the local
            // projection, or an item that hasn't arrived yet.
            right.receive_zotero(&job).unwrap();
            if pass == 0 {
                assert!(right.fields(&job).is_err());
            }
        }
        right.replay(&history).unwrap();
        if pass == 0 {
            assert!(right.pdf(&attachment).is_err());
        }
        crate::library::store::install_pdf(&right.root, &fs::read(&pdf).unwrap()).unwrap();
    }
    drop((left, right));
    let mut left = open("a");
    let right = open("b");
    for db in [&left, &right] {
        cite(db, &item);
        assert_eq!(db.pdf(&attachment).unwrap(), bytes);
        assert_eq!(db.zotero_jobs(target).unwrap().len(), usize::from(intent.is_some()));
    }
    let Some(intent) = intent else {
        assert_eq!(left.histories().unwrap(), right.histories().unwrap());
        return;
    };
    let (owner, other) = if b == Offline { (&left, &right) } else { (&right, &left) };
    assert!(other.run(&intent, None, |_| panic!(), |_| panic!()).is_err());
    assert_eq!(owner.state_for(&intent).unwrap(), State::Waiting);
    if b == Offline || a == Offline {
        let problem = match (a, b) {
            (Web, Offline) => WriteProblem::LookupOff,
            (Offline, Web) => WriteProblem::ZoteroReadOnly,
            _ => WriteProblem::NotOpen,
        };
        assert_eq!(
            owner
                .run(&intent, None, |_| Ok(Some(token.clone())), |_| Err(problem.into()))
                .unwrap_err()
                .kind(),
            problem
        );
        assert_eq!(owner.state_for(&intent).unwrap(), State::Waiting);
    }
    let found = match (a, b) {
        (Local, Web) => Some(intent.key.as_str()),
        (Web, Local) => Some(OTHER),
        _ => None,
    };
    let lost = (a, b) == (Web, Web);
    let (client, worker) = api(writer, &intent, found, if lost { "drop" } else { "200 OK" });
    let result = send(owner, &intent, &token, &client);
    worker();
    let state = if lost {
        assert!(result.is_err());
        let restarted = open("b");
        assert_eq!(restarted.state_for(&intent).unwrap(), State::Uncertain);
        let (read, worker) = api(writer, &intent, Some(&intent.key), "200 OK");
        let state = send(&restarted, &intent, &token, &read).unwrap();
        worker();
        state
    } else {
        result.unwrap()
    };
    let State::Linked { key, .. } = &state else {
        panic!("missing receipt")
    };
    assert_eq!(key, found.unwrap_or(&intent.key));
    for _ in 0..2 {
        other.receive_zotero_link(&device, &intent, key).unwrap();
        owner.receive_zotero(&intent).unwrap();
        assert_eq!(send(owner, &intent, &token, &client).unwrap(), state);
        assert_eq!(other.state_for(&intent).unwrap(), state);
    }
    if (a, b) == (Local, Local) {
        let profile = LibraryId::new("invented").unwrap();
        left.bind_scope(&profile, target).unwrap();
        let mut record = left
            .engine()
            .snapshot()
            .unwrap()
            .get(&item)
            .unwrap()
            .object
            .as_record()
            .unwrap()
            .clone();
        record.id = ItemRef {
            library: profile.clone(),
            key: key.clone(),
        };
        record.csl = paper("Private Zotero title");
        let source = LoadedLibrary::new(
            profile,
            LibraryKind::Zotero,
            SourceCapability::SNAPSHOT,
            Snapshot::new(vec![LibraryObject::Record(record)]).unwrap(),
        );
        left.import(&source, &Cancellation::default()).unwrap();
        cite(&left, &item);
        assert_eq!(left.histories().unwrap(), right.histories().unwrap());
    }
    let wire = encode(&(left.histories().unwrap(), &intent, key)).unwrap();
    for forbidden in [
        "Private Zotero",
        "InventedServer",
        "version",
        "profile",
        "account",
        &token,
    ] {
        assert!(!wire.contains(forbidden));
    }
}

macro_rules! cases {
    ($($name:ident: $a:ident => $b:ident),*) => {$(#[test]fn $name(){pair($a,$b);})*};
}
cases!(local_local:Local=>Local,local_web:Local=>Web,local_offline:Local=>Offline,
    web_local:Web=>Local,web_web:Web=>Web,web_offline:Web=>Offline,
    offline_local:Offline=>Local,offline_web:Offline=>Web,offline_offline:Offline=>Offline);

#[test]
fn lost_writer_and_locked_store_require_readback_or_explicit_quarantine() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let device = local.zotero_device().unwrap();
    let token = assign(&local, PERSONAL, &device, Some(route(Web)));
    let saved = local.add(paper("Tides"), None, None).unwrap();
    saved.published.unwrap();
    let job = local.queue_zotero(&saved.item, PERSONAL).unwrap();
    assert_eq!(
        local
            .run(&job, None, |_| Ok(Some("clone".into())), |_| panic!())
            .unwrap_err()
            .kind(),
        WriteProblem::ZoteroAuthorization
    );
    let (client, worker) = api(Web, &job, None, "drop");
    assert!(send(&local, &job, &token, &client).is_err());
    worker();
    drop(local);
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    assert_eq!(
        local
            .run(&job, None, |_| Err(secrets::SecretError::Locked), |_| panic!())
            .unwrap_err()
            .credential,
        Some(secrets::SecretError::Locked)
    );
    assert_eq!(local.state_for(&job).unwrap(), State::Uncertain);
    let next = random_id().unwrap();
    assert!(local.assign_zotero(PERSONAL, &next, None).is_err());
    local.stop_zotero(PERSONAL, &device, true).unwrap();
    assert!(local.assign_zotero(PERSONAL, &next, None).is_err());
    local.review_unresolved(&job).unwrap();
    local.assign_zotero(PERSONAL, &next, None).unwrap();
    local.receive_zotero(&job).unwrap();
    assert_eq!(local.queue_zotero(&saved.item, PERSONAL).unwrap(), job);
    assert_eq!(local.state_for(&job).unwrap(), State::Unresolved);
    assert!(send(&local, &job, &token, &client).is_err());
}

#[test]
fn an_interrupted_upload_resumes_only_the_approved_child_after_restart() {
    interrupted_upload(false);
}

#[test]
fn a_lost_writer_with_a_locked_store_cannot_hand_off_a_partial_upload_without_review() {
    interrupted_upload(true);
}

fn interrupted_upload(lost: bool) {
    let home = TestHome::new().unwrap();
    let open = || LocalLibrary::open_in(&home.config_dir()).unwrap();
    let mut db = open();
    let device = db.zotero_device().unwrap();
    let token = assign(&db, PERSONAL, &device, Some(route(Local)));
    let bytes = invented_pdf(&["Invented sea"], None);
    let saved = db.add(paper("Tides"), None, Some(&bytes)).unwrap();
    saved.published.unwrap();
    let job = db.queue_zotero(&saved.item, PERSONAL).unwrap();
    let (client, worker) = api(Local, &job, None, "200 OK");
    send(&db, &job, &token, &client).unwrap();
    worker();
    let id = db
        .engine()
        .snapshot()
        .unwrap()
        .objects()
        .iter()
        .find(|row| matches!(row.object, LibraryObject::Attachment(_)))
        .unwrap()
        .object
        .id()
        .clone();
    let hash = Fingerprint::of_bytes(&bytes);
    let parent = job.key.clone();
    let mut child = String::new();
    let (client, worker) = zotero::tests::script(route(Local), if lost { 4 } else { 7 }, move |step, r, _| {
        let items = "/api/users/0/items";
        match step {
            0 | 4 => (format!("GET {items}?format=versions&limit=1"), "200 OK", 32, json!({})),
            1 => {
                child = zotero::tests::drawn_key(r);
                (format!("GET {items}/{child}"), "404 Not Found", 32, Value::Null)
            }
            2 => {
                assert_eq!(r.json()[0]["parentItem"], parent);
                assert_eq!(r.json()[0]["key"], child);
                (
                    format!("POST {items}"),
                    "200 OK",
                    33,
                    json!({"successful":{"0":{"key":child}}}),
                )
            }
            3 => (format!("POST {items}/{child}/file"), "503 Unavailable", 33, Value::Null),
            5 => (
                format!("GET {items}/{child}"),
                "200 OK",
                33,
                json!({"key":child,"version":33,"data":{"itemType":"attachment","parentItem":parent,"linkMode":"imported_file","filename":"document.pdf","contentType":"application/pdf"}}),
            ),
            _ => (format!("POST {items}/{child}/file"), "200 OK", 33, json!({"exists":1})),
        }
    });
    let upload = |db: &LocalLibrary| {
        db.run(
            &job,
            Some((&id, &hash)),
            |_| Ok(Some(token.clone())),
            |_| Ok(client.clone()),
        )
    };
    assert!(upload(&db).is_err());
    drop(db);
    let mut db = open();
    let partial = db.state_for(&job).unwrap();
    assert!(matches!(&partial,State::Linked{key,upload:Some(u)} if key==&job.key && u.result==UploadResult::Pending));
    assert_eq!(send(&db, &job, &token, &client).unwrap(), partial);
    assert!(
        db.run(
            &job,
            Some((&id, &hash)),
            |_| Err(secrets::SecretError::Locked),
            |_| panic!()
        )
        .is_err()
    );
    assert_eq!(db.state_for(&job).unwrap(), partial);
    if lost {
        let next = random_id().unwrap();
        db.stop_zotero(PERSONAL, &device, true).unwrap();
        assert_eq!(
            db.assign_zotero(PERSONAL, &next, None).unwrap_err().kind(),
            WriteProblem::Changed
        );
        db.review_unresolved(&job).unwrap();
        db.assign_zotero(PERSONAL, &next, None).unwrap();
        db.receive_zotero(&job).unwrap();
        assert!(matches!(db.state_for(&job).unwrap(),
            State::Linked { key, upload: Some(u) } if key == job.key && u.result == UploadResult::Unresolved));
        worker();
        return;
    }
    assert!(
        matches!(upload(&db).unwrap(),State::Linked{key,upload:Some(u)} if key==job.key && u.result==UploadResult::Saved(33))
    );
    worker();
}

#[test]
fn conflicting_keys_and_multiple_exact_dois_require_review() {
    for collision in [true, false] {
        let (client, worker) = zotero::tests::script(route(Local), if collision { 1 } else { 2 }, move |step, _, _| {
            if step == 0 {
                (
                    "GET /api/users/0/items/ABCD2345".into(),
                    "200 OK",
                    9,
                    remote(OTHER, if collision { "10.1234/else" } else { DOI }),
                )
            } else {
                (
                    "GET /api/users/0/items/top?q=10.1234%2Ftides&qmode=everything&limit=100&start=0".into(),
                    "200 OK",
                    9,
                    json!([remote(OTHER, DOI), remote("ZXYW2345", DOI)]),
                )
            }
        });
        assert!(matches!(
            client
                .lookup(ibis_core::zotero::Library::User, Some(OTHER), &paper("Tides").to_map())
                .unwrap_err()
                .kind(),
            WriteProblem::KeyTaken | WriteProblem::Repeated
        ));
        worker();
    }
}

#[test]
fn a_changed_revision_or_a_revoked_grant_cannot_start_a_create() {
    let home = TestHome::new().unwrap();
    let mut local = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let device = local.zotero_device().unwrap();
    let token = assign(&local, PERSONAL, &device, Some(route(Web)));
    let saved = local.add(paper("Tides"), None, None).unwrap();
    saved.published.unwrap();
    let job = local.queue_zotero(&saved.item, PERSONAL).unwrap();
    let mut forged = job.clone();
    forged.key = if forged.key == OTHER { "PQRS2345" } else { OTHER }.into();
    assert!(local.receive_zotero(&forged).is_err());
    let view = local.engine().snapshot().unwrap();
    let row = view.get(&saved.item).unwrap();
    local
        .edit(&saved.item, &row.fingerprints.full, paper("Different"), None)
        .unwrap()
        .published
        .unwrap();
    assert_eq!(
        local
            .run(
                &job,
                None,
                |_| Ok(Some(token.clone())),
                |_| Err(WriteProblem::ZoteroReadOnly.into())
            )
            .unwrap_err()
            .kind(),
        WriteProblem::ZoteroReadOnly
    );
    assert!(local.fields(&job).is_err());
    assert_eq!(local.state_for(&job).unwrap(), State::Waiting);
}

#[test]
fn an_unassigned_target_cannot_leave_a_half_saved_item() {
    let home = TestHome::new().unwrap();
    let mut db = LocalLibrary::open_in(&home.config_dir()).unwrap();
    assert!(db.add_for_zotero(paper("Tides"), None, None, PERSONAL).is_err());
    assert!(db.histories().unwrap().is_empty());
    assert!(db.zotero_jobs(PERSONAL).unwrap().is_empty());
}

#[test]
fn a_lost_peer_cannot_leave_an_apparently_waiting_job_ready_to_resend() {
    let home = TestHome::new().unwrap();
    let mut db = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let peer = random_id().unwrap();
    db.assign_zotero(PERSONAL, &peer, None).unwrap();
    let saved = db.add_for_zotero(paper("Tides"), None, None, PERSONAL).unwrap();
    saved.published.unwrap();
    let intent = db.queue_zotero(&saved.item, PERSONAL).unwrap();
    db.stop_zotero(PERSONAL, &peer, true).unwrap();
    let local = db.zotero_device().unwrap();
    assert_eq!(
        db.assign_zotero(PERSONAL, &local, Some(route(Web))).unwrap_err().kind(),
        WriteProblem::Changed
    );
    db.receive_zotero(&intent).unwrap();
    assert_eq!(db.state_for(&intent).unwrap(), State::Uncertain);
    assert!(db.receive_zotero_link(&peer, &intent, &intent.key).is_err());
    assert_eq!(db.state_for(&intent).unwrap(), State::Uncertain);
    let key = intent.key.clone();
    let (read, done) = zotero::tests::script(route(Web), 2, move |step, _, _| {
        if step == 0 {
            (
                format!("GET /api/users/475/items/{key}"),
                "200 OK",
                27,
                remote(&key, DOI),
            )
        } else {
            (
                "GET /api/users/475/items/top?q=10.1234%2Ftides&qmode=everything&limit=100&start=0".into(),
                "200 OK",
                27,
                json!([remote(&key, DOI)]),
            )
        }
    });
    let linked = db.read_back(&intent, read).unwrap();
    done();
    assert!(matches!(&linked, State::Linked { key, .. } if key == &intent.key));
    let token = assign(&db, PERSONAL, &local, Some(route(Web)));
    let state = db
        .run(&intent, None, |_| Ok(Some(token)), |_| panic!("no repeat POST"))
        .unwrap();
    assert_eq!(state, linked);
}

#[test]
fn stale_library_version_requires_a_fresh_lookup_before_retry() {
    let home = TestHome::new().unwrap();
    let mut db = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let token = assign(&db, PERSONAL, &db.zotero_device().unwrap(), Some(route(Web)));
    let saved = db.add_for_zotero(paper("Tides"), None, None, PERSONAL).unwrap();
    saved.published.unwrap();
    let job = db.queue_zotero(&saved.item, PERSONAL).unwrap();
    let (client, done) = api(Web, &job, None, "412 Precondition Failed");
    assert_eq!(
        send(&db, &job, &token, &client).unwrap_err().kind(),
        WriteProblem::Changed
    );
    done();
    assert_eq!(db.state_for(&job).unwrap(), State::Waiting);
    let (client, done) = api(Web, &job, Some(OTHER), "200 OK");
    assert!(matches!(send(&db,&job,&token,&client).unwrap(),State::Linked{key,..} if key==OTHER));
    done();
}

#[test]
fn an_unbound_profile_cannot_claim_the_personal_web_scope() {
    let (client, done) = zotero::tests::script(route(Local), 1, |_, _, _| {
        (
            "GET /api/users/475/items?format=versions&limit=1".into(),
            "400 Bad Request",
            0,
            Value::Null,
        )
    });
    assert!(client.verify_scope(PERSONAL).is_err());
    done();
}

#[test]
fn a_proposal_delivered_after_retirement_may_already_have_been_sent() {
    let home = TestHome::new().unwrap();
    let mut db = LocalLibrary::open_in(&home.config_dir()).unwrap();
    let old = random_id().unwrap();
    db.assign_zotero(PERSONAL, &old, None).unwrap();
    let saved = db.add_for_zotero(paper("Tides"), None, None, PERSONAL).unwrap();
    saved.published.unwrap();
    let intent = db.queue_zotero(&saved.item, PERSONAL).unwrap();
    // Simulate a peer that had the paper but had not seen its proposal.
    db.db.execute("DELETE FROM zotero_jobs", []).unwrap();
    db.stop_zotero(PERSONAL, &old, true).unwrap();
    assign(&db, PERSONAL, &db.zotero_device().unwrap(), Some(route(Web)));
    db.receive_zotero(&intent).unwrap();
    assert_eq!(db.state_for(&intent).unwrap(), State::Uncertain);
}

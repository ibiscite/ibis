//! A group's `.bib` at a web address: fetched when asked, otherwise read from its copy.
use super::*;
use crate::settings::{LibrarySetting, Owner, SharedBib};
use ibis_core::contract::LibraryKind;
use ibis_core::contract::settings::{SettingsChangeRequest, SettingsEntryPurpose};

const ADDRESS: &str = "https://group.example/shared/refs.bib?token=quiet";
const BIB: &str = "@book{vale2020, title={Invented Tides}, author={Vale, Ana}, year={2020}, file={/etc/tides.pdf}}\n\
                   @article{fen2021, title={Dune Maps}, author={Fen, Rui}, journal={Sand}, year={2021}}";

pub(super) fn reply(path: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match path {
        "/shared/refs.bib" => ("200 OK", "Content-Type: text/plain\r\n", BIB),
        "/shared/moved.bib" => ("302 Found", "Location: https://files.example/shared/refs.bib\r\n", ""),
        "/shared/insecure.bib" => ("302 Found", "Location: http://files.example/shared/refs.bib\r\n", ""),
        "/shared/sign-in.bib" => ("200 OK", "", "<!doctype html><p>Sign in to see @book{a, title={B}}</p>"),
        "/shared/empty.bib" => ("200 OK", "", "% nothing here yet"),
        "/shared/private.bib" => ("403 Forbidden", "", ""),
        _ => return None,
    })
}

fn bib(address: &str) -> SharedBib {
    address.parse().unwrap()
}

fn lines(server: &Server) -> Vec<String> {
    server
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request.line.clone())
        .collect()
}

#[test]
fn a_chosen_address_is_fetched_once_then_searched_and_cited_from_its_copy() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    assert_eq!(engine.fetch_shared_bib(&bib(ADDRESS), &cancel).unwrap(), 2);

    // Another opening, such as after a restart, reads the copy.
    let later = server.engine(folder.path(), false);
    later.open_shared_bib(&bib(ADDRESS), false, &cancel).unwrap();
    let found = dispatch(&later, Method::Search, json!({"query":"invented tides"}));
    assert!(found.to_string().contains("Invented Tides"), "{found}");
    let cited = dispatch(
        &later,
        Method::Cite,
        json!({"items":[{"item":found["hits"][0]["item"]["object"]["data"]["id"]}], "output":{"kind":"csl","style":"apa"}}),
    );
    assert!(cited["text"].as_str().unwrap().contains("Vale"), "{cited}");

    let sent = lines(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("GET /shared/refs.bib?token=quiet "), "{sent:?}");
    let headers = server.requests.lock().unwrap()[0].headers.clone();
    assert!(
        !headers.contains("authorization") && !headers.contains("cookie") && !headers.contains("reader@example.org"),
        "{headers}"
    );
}

#[test]
fn a_copied_citation_does_not_fetch_the_shared_bibliography() {
    use crate::system_actions::{Spotlight, perform};
    use ibis_core::contract::{Language, system_actions::*};

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("settings.json");
    let check = || {
        let engine = server.engine(folder.path(), true);
        Owner::open(settings.clone())
            .change(|saved| {
                saved.portable.library = Some(LibrarySetting::SharedBib(bib(ADDRESS)));
                Ok::<_, crate::settings::SettingsError>(())
            })
            .unwrap();
        let request = SystemActionRequest {
            language: Language::English,
            file: None,
            action: SystemAction::CheckCopiedCitation {
                text: "[@vale2020]".into(),
            },
        };
        let result = perform(request, &settings, || Ok(engine), &mut Spotlight::default());
        assert!(lines(&server).is_empty());
        result
    };
    assert_eq!(check().err().unwrap().reason, Some(ErrorReason::SharedBibUnread));
    server
        .engine(folder.path(), true)
        .fetch_shared_bib(&bib(ADDRESS), &Cancellation::default())
        .unwrap();
    assert_eq!(std::mem::take(&mut *server.requests.lock().unwrap()).len(), 1);
    let SystemActionResult::CitationReview { review } = check().unwrap() else {
        panic!("expected a review")
    };
    assert_eq!(review.rows.len(), 1);
    assert!(matches!(review.rows[0].status, CitationReviewStatus::InLibrary));
}

#[test]
fn a_shared_bibliography_can_never_be_written_or_name_a_file() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    engine
        .fetch_shared_bib(&bib(ADDRESS), &Cancellation::default())
        .unwrap();
    let libraries = engine.libraries().unwrap().libraries;
    let [info] = libraries.as_slice() else {
        panic!("one library")
    };
    assert_eq!(info.kind, LibraryKind::SharedBib);
    assert!(!info.capabilities.contains(&ibis_sources::SourceCapability::Proposals));
    assert!(
        !info
            .capabilities
            .contains(&ibis_sources::SourceCapability::AttachmentText)
    );
    assert!(
        !info
            .capabilities
            .contains(&ibis_sources::SourceCapability::OriginalEntries)
    );
    assert!(!engine.takes_entries(&info.id));
    assert_eq!(engine.snapshot().unwrap().objects().len(), 2, "no attachments");
}

#[test]
fn opening_without_a_copy_says_so_and_stays_offline() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let error = engine
        .open_shared_bib(&bib(ADDRESS), false, &Cancellation::default())
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::SharedBibUnread));
    assert!(lines(&server).is_empty());
    assert!(engine.libraries().unwrap().libraries.is_empty());
}

#[test]
fn an_address_that_holds_no_bibliography_opens_nothing_and_keeps_nothing() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for (name, reason) in [
        ("sign-in", ErrorReason::UnknownFormat),
        ("empty", ErrorReason::UnknownFormat),
        ("private", ErrorReason::SharedBibNotFound),
        ("insecure", ErrorReason::OnlineService),
    ] {
        let bib = bib(&format!("https://group.example/shared/{name}.bib"));
        let error = engine.fetch_shared_bib(&bib, &Cancellation::default()).unwrap_err();
        assert_eq!(error.reason, Some(reason), "{name}");
    }
    assert!(engine.libraries().unwrap().libraries.is_empty());
    assert!(!folder.path().join("shared-bib").exists());
    let moved = bib("https://group.example/shared/moved.bib");
    assert_eq!(engine.fetch_shared_bib(&moved, &Cancellation::default()).unwrap(), 2);
}

#[test]
fn a_failed_reload_keeps_the_copy_and_says_why() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    engine.fetch_shared_bib(&bib(ADDRESS), &cancel).unwrap();
    // Reads Ibis repeats by itself, and an AI app's reload, stay offline.
    let _ = engine.reload_libraries(None, &cancel);
    engine.for_ai_app().reload_requested(None, &cancel).unwrap();
    assert_eq!(lines(&server).len(), 1);
    engine.reload_requested(None, &cancel).unwrap();
    assert_eq!(lines(&server).len(), 2);

    std::fs::write(folder.path().join("settings.json"), r#"{"online_actions":false}"#).unwrap();
    engine.reload_requested(None, &cancel).unwrap();
    assert_eq!(lines(&server).len(), 2, "nothing is sent while online actions are off");
    let libraries = engine.libraries().unwrap().libraries;
    assert_eq!(libraries.len(), 1);
    assert_eq!(libraries[0].objects, 2);
    assert_eq!(libraries[0].refresh_reason, Some(ErrorReason::OnlineActionsOff));
}

#[test]
fn settings_save_an_address_only_after_it_reads() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let choose = |address: &str| {
        let owner = Owner::open(folder.path().join("settings.json"));
        crate::settings::native::change_settings(
            SettingsChangeRequest::Enter {
                purpose: SettingsEntryPurpose::SharedBib,
                text: address.to_owned(),
            },
            &owner,
            None,
            |library, _| {
                let LibrarySetting::SharedBib(bib) = library else {
                    panic!("a shared bibliography")
                };
                let mut engine = Engine::new()?.with_online_settings(folder.path().join("settings.json"));
                engine.online_test_http = Some(Arc::new(server.http()));
                engine.fetch_shared_bib(bib, &Cancellation::default())
            },
        )
        .map(drop)
    };
    let chosen = || {
        crate::settings::load(&folder.path().join("settings.json"))
            .cites()
            .unwrap()
            .portable
            .library
            .clone()
    };
    drop(server.engine(folder.path(), false));
    assert_eq!(choose(ADDRESS).unwrap_err().reason, Some(ErrorReason::OnlineActionsOff));
    assert_eq!(chosen(), None);
    drop(server.engine(folder.path(), true));
    let refused = choose("http://group.example/refs.bib").unwrap_err();
    assert_eq!(refused.reason, Some(ErrorReason::SharedBibAddress));
    let private = choose("https://group.example/shared/private.bib").unwrap_err();
    assert_eq!(private.reason, Some(ErrorReason::SharedBibNotFound));
    assert_eq!(chosen(), None);
    choose(ADDRESS).unwrap();
    assert_eq!(chosen(), Some(LibrarySetting::SharedBib(bib(ADDRESS))));
}

#[test]
fn an_address_is_public_https_and_shown_without_its_private_parts() {
    for wrong in [
        "",
        "refs.bib",
        "http://group.example/refs.bib",
        "https://reader:secret@group.example/refs.bib",
        "https://127.0.0.1/refs.bib",
        "https://localhost/refs.bib",
        "file:///tmp/refs.bib",
    ] {
        assert!(wrong.parse::<SharedBib>().is_err(), "{wrong}");
        assert!(serde_json::from_value::<LibrarySetting>(json!({"shared-bib": wrong})).is_err());
    }
    assert_eq!(bib(ADDRESS).name(), "refs.bib (group.example)");
    assert_eq!(bib("https://group.example/s/private-token").name(), "group.example");
    let saved = serde_json::to_value(LibrarySetting::SharedBib(bib(ADDRESS))).unwrap();
    assert_eq!(saved, json!({"shared-bib": ADDRESS}));
    assert_eq!(
        serde_json::from_value::<LibrarySetting>(saved).unwrap(),
        LibrarySetting::SharedBib(bib(ADDRESS))
    );
}

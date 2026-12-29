//! A group's `.bib` at a web address: fetched when asked, otherwise read from its copy.
use super::*;
use crate::settings::{LibrarySetting, SharedBib};
use ibis_core::contract::LibraryKind;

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

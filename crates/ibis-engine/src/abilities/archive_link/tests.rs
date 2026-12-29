use super::*;
use crate::online::tests::{Server, dispatch};
use crate::{Cancellation, Method};
use ibis_core::contract::ErrorReason;
use serde_json::json;

#[test]
fn archive_link_only_publishes_on_request() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let existing = dispatch(
        &engine,
        Method::Ability,
        json!({"id":ABILITY.id, "url":"https://example.invalid/existing", "publish":true}),
    );
    assert_eq!(
        existing["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/existing"
    );
    assert_eq!(existing["snapshot_date"], "2025-01-02");
    let missing = dispatch(
        &engine,
        Method::Ability,
        json!({"id":ABILITY.id, "url":"https://example.invalid/new"}),
    );
    assert_eq!(missing["status"], "no-snapshot");
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.line.contains("/save/"))
    );

    let saved = dispatch(
        &engine,
        Method::Ability,
        json!({"id":ABILITY.id, "url":"https://example.invalid/new", "publish":true}),
    );
    assert_eq!(saved["status"], "saved");
    assert_eq!(
        saved["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/new"
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.line.contains("/save/"))
            .count(),
        1
    );
}

#[test]
fn wayback_never_attributes_another_page_or_an_impossible_capture_to_a_link() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for path in ["existing?edition=2", "invalid-day"] {
        let url = format!("https://example.invalid/{path}");
        let result = engine.dispatch(
            Method::Ability,
            &json!({"id":ABILITY.id, "url":url,"publish":true}),
            &Cancellation::default(),
        );
        assert!(result.is_err(), "{url}");
        assert!(engine.online_status().unwrap().links.is_empty());
    }
    // Asked for, and answered with nothing usable or not at all: a copy may be public.
    for path in ["wrong-save", "unsafe", "lost"] {
        let url = format!("https://example.invalid/{path}");
        let unknown = dispatch(
            &engine,
            Method::Ability,
            json!({"id":ABILITY.id, "url":url,"publish":true}),
        );
        assert_eq!(unknown["status"], "unknown", "{url}");
        assert!(unknown["snapshot_url"].is_null());
        assert!(engine.online_status().unwrap().links.is_empty());
    }
    let pending = dispatch(
        &engine,
        Method::Ability,
        json!({"id":ABILITY.id, "url":"https://example.invalid/pending","publish":true}),
    );
    assert_eq!(pending["status"], "requested");
    assert!(engine.online_status().unwrap().links.is_empty());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.iter().filter(|r| r.line.contains("/save/")).count(), 4);
}

#[test]
fn a_wayback_check_never_sends_private_hostnames() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for url in ["https://invented.home.arpa/draft", "https://invented.local/draft"] {
        let reply = engine.dispatch(
            Method::Ability,
            &json!({"id":ABILITY.id, "url":url}),
            &Cancellation::default(),
        );
        assert_eq!(reply.unwrap_err().reason, Some(ErrorReason::OnlineInput));
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

/// A copy at the Wayback Machine is public, and an address can hold a key of its own.
#[test]
fn a_public_copy_is_requested_only_for_the_address_that_was_shown() {
    use ibis_core::contract::{
        Language,
        picker::{PickerActionId, PickerIntent},
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let mut picker = crate::picker::PickerSession::default();
    let format = crate::picker::read_format(&owner, None, None).unwrap();
    let opening = crate::picker::PickerOpening::default();
    picker.open(&engine, opening, format, Vec::new(), Language::English, None);
    let mut act = |intent| picker.act(&engine, intent).unwrap().screen.notice;
    let command = PickerActionId::SaveArchiveLink;
    let save = || PickerIntent::Online { command, sends: None };
    let saves = || {
        let requests = server.requests.lock().unwrap();
        requests
            .iter()
            .filter(|request| request.line.contains("/save/"))
            .count()
    };
    let (first, second) = ("https://example.invalid/new?key=vale", "https://example.invalid/new");
    for url in [first, second] {
        act(PickerIntent::Type { query: url.into() });
        let asked = act(save()).unwrap();
        assert!(asked.text.contains(url), "{}", asked.text);
        assert_eq!(asked.command, Some(command));
        assert_eq!(saves(), 0);
    }
    assert!(act(save()).is_some());
    assert_eq!(saves(), 1);
    // The next copy is asked about again.
    act(save());
    assert_eq!(saves(), 1);
}

#[test]
fn archive_link_never_publishes_for_an_app_or_contacts_a_disabled_service() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let url = "https://example.invalid/new";
    let cancel = Cancellation::default();
    let mut request = crate::request::AbilityRequest::link(&ABILITY, url.to_owned());
    request.publish = true;
    for (saved, reason) in [
        (r#"{"online_actions":false}"#, ErrorReason::OnlineActionsOff),
        (
            r#"{"online_actions":true,"online_services":["crossref"]}"#,
            ErrorReason::OnlineServiceOff,
        ),
    ] {
        std::fs::write(folder.path().join("settings.json"), saved).unwrap();
        let error = engine.dispatch(Method::Ability, &json!(request), &cancel).unwrap_err();
        assert_eq!(error.reason, Some(reason));
    }
    assert!(server.requests.lock().unwrap().is_empty());
    let engine = server.engine(folder.path(), true);
    let app = engine.for_ai_app();
    assert!(app.dispatch(Method::Ability, &json!(request), &cancel).is_err());
    let result = app.lookup_link(&ABILITY, url, &cancel).unwrap();
    assert_eq!(result.0["status"], "no-snapshot");
    assert_eq!(result.0.as_object().unwrap().len(), 3);
    assert!(
        engine
            .run_ability(&request, Default::default(), super::super::Origin::App, &cancel)
            .is_err()
    );
    assert!(
        engine
            .run_ability(
                &request,
                Default::default(),
                super::super::Origin::Window(None),
                &cancel
            )
            .is_err()
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(!requests[0].line.contains("/save/"));
}

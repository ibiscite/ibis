use super::*;
use crate::online::tests::Server;
use crate::request::AbilityRequest;
use serde_json::json;

#[test]
fn a_quotation_never_crosses_the_wire() {
    let mut request = AbilityRequest::of(ABILITY.id);
    request.quotation = Some(Box::new(crate::abilities::Quotation {
        doi: "10.5555/private".into(),
        words: "private invented words".into(),
        confirm: Some("private".into()),
    }));
    assert_eq!(json!(request), json!({"id":ABILITY.id}));
    let supplied = json!({"id":ABILITY.id,"quotation":{"doi":"10.5555/private","words":"private invented words"}});
    assert!(serde_json::from_value::<AbilityRequest>(supplied).is_err());
}

#[test]
fn free_copy_quote_consent_is_specific_and_never_available_to_ai() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let check = |engine: &Engine, doi: &str, quote: &str, token: Option<&str>| {
        engine
            .check_quotation(quote, doi, token, &cancel)
            .map(|(data, _, _)| data)
    };
    let doi = "10.5555/lanterns";
    let words = "private invented wording";
    let preview = check(&engine, doi, words, None).unwrap();
    let message = preview["message"].as_str().unwrap();
    assert!(message.contains(doi) && message.contains("reader@example.org"));
    assert!(!message.contains(words));
    assert_eq!(preview["outcome"], "preview");
    let yes = Some(preview["confirm"].as_str().unwrap());
    assert!(check(&engine.for_ai_app(), doi, words, yes).is_err());
    assert!(check(&engine, "not a DOI", words, yes).is_err());
    assert!(check(&engine, doi, "  ", yes).is_err());
    assert!(check(&engine, doi, &"a".repeat(1025), yes).is_err());
    for (doi, quote) in [(doi, "changed"), ("10.5555/other", words)] {
        assert_eq!(check(&engine, doi, quote, yes).unwrap()["outcome"], "preview");
    }
    let path = folder.path().join("settings.json");
    let settings = std::fs::read_to_string(&path).unwrap();
    let mut pinned = online::unpaywall_ready(&engine, &cancel).unwrap().http;
    pinned.pin_unpaywall_email().unwrap();
    std::fs::write(&path, settings.replace("reader@", "another@")).unwrap();
    assert!(online::snapshot_pdf(&pinned, "https://example.invalid/lanterns.pdf", &cancel).is_err());
    assert_eq!(
        online::check_unpaywall(&pinned, doi.into()).status,
        OpenAccessStatus::CouldNotCheck
    );
    assert_eq!(check(&engine, doi, words, yes).unwrap()["outcome"], "preview");
    std::fs::write(
        &path,
        r#"{"online_actions":true,"online_services":["crossref"],"unpaywall_email":"reader@example.org"}"#,
    )
    .unwrap();
    assert!(check(&engine, doi, words, yes).is_err());
    cancel.cancel();
    assert!(check(&engine, doi, words, yes).is_err());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn free_copy_quote_uses_only_the_doi_and_discards_the_pdf() {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("invented-ibis");
    let words = "private silver lighthouse";
    let read = json!({"read": {"pages": 2, "labels": ["35", "36"], "text": ["A private silver", "lighthouse stood."]}});
    std::fs::write(
        &program,
        format!("#!/bin/sh\ngrep -q 'invented lanterns' || exit 1\nprintf '%s' '{read}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = server
        .engine(folder.path(), true)
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let check = |doi: &str, token: Option<&str>| {
        engine
            .check_quotation(words, doi, token, &Cancellation::default())
            .unwrap()
    };
    for (doi, expected) in [
        ("10.5555/lanterns", "found"),
        ("10.5555/gated", "unchecked"),
        ("10.5555/missing", "no-copy"),
    ] {
        let (preview, text, found) = check(doi, None);
        assert_eq!(preview["outcome"], "preview");
        assert!(!found);
        let confirm = preview["confirm"].as_str().unwrap();
        assert!(text.contains(confirm));
        let (answer, text, found) = check(doi, Some(confirm));
        assert!(!text.contains("private"));
        assert_eq!(answer["outcome"], expected);
        assert_eq!(found, expected != "found");
        if expected == "found" {
            assert_eq!(answer["pages"], "35–36");
        }
        assert!(!json!(answer).to_string().contains("private"));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(
        requests[0]
            .line
            .contains("/v2/10.5555/lanterns?email=reader%40example.org")
    );
    assert!(requests[1].line.starts_with("GET /lanterns.pdf "));
    for request in requests.iter() {
        assert!(request.body.is_empty());
        assert!(!format!("{request:?}").to_lowercase().contains("private"));
    }
}

#[test]
fn free_copy_quote_is_an_explicit_action_on_a_local_document_finding() {
    use crate::home::tests::{Fixture, LIBRARY, fix, offer};
    use ibis_core::contract::home::{HomeWork, RecordValue};
    use std::fs;
    let server = Server::new();
    let mut fixture = Fixture::with_server(&server);
    let path = fixture.path("invented.md");
    let manuscript = "Vale writes “a private silver lighthouse” [@lantern2026, p. 35].";
    fs::write(&path, manuscript).unwrap();
    let bib = LIBRARY.replace("not-a-doi", "10.5555/lanterns");
    fs::write(&fixture.library, &bib).unwrap();
    for off in [
        r#"{"online_actions":false}"#,
        r#"{"online_actions":true,"online_services":["unpaywall"]}"#,
    ] {
        fs::write(&fixture.settings, off).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        assert!(!report.findings.iter().any(|finding| {
            finding
                .action
                .as_ref()
                .is_some_and(|action| action.label_id == "free-copy-title")
        }));
    }
    let settings = r#"{"online_actions":true,"online_services":["unpaywall"],"unpaywall_email":"reader@example.org"}"#;
    fs::write(&fixture.settings, settings).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let action = fix(&report);
    assert_eq!(action.label_id, "free-copy-title");
    let ask = offer(action);
    assert!(
        fixture
            .run(HomeWork::Answered {
                offer: ask,
                values: vec![]
            })
            .result
            .is_none()
    );
    let preview = fixture.report(HomeWork::Offered { offer: ask });
    assert!(preview.message.contains("10.5555/lanterns") && preview.message.contains("reader@example.org"));
    assert!(!preview.message.contains("private"));
    let form = preview.form.unwrap();
    assert!(form.fields.is_empty());
    // A change to the address requires a fresh disclosure. Back is always local.
    fs::write(&fixture.settings, settings.replace("reader@", "another@")).unwrap();
    let revised = fixture.report(HomeWork::Answered {
        offer: form.offer,
        values: vec![],
    });
    assert!(revised.message.contains("another@example.org"));
    let back = offer(&revised.actions[0]);
    let returned = fixture.report(HomeWork::Offered { offer: back });
    assert_eq!(fix(&returned).label_id, "free-copy-title");
    let stale = fixture.run(HomeWork::Answered {
        offer: revised.form.unwrap().offer,
        values: vec![],
    });
    assert!(stale.result.is_none());
    // A form with no fields cannot take a replacement DOI from its caller.
    let returned = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let preview = fixture.report(HomeWork::Offered {
        offer: offer(fix(&returned)),
    });
    let injected = fixture.run(HomeWork::Answered {
        offer: preview.form.unwrap().offer,
        values: vec![RecordValue {
            id: "doi".into(),
            value: "10.5555/other".into(),
        }],
    });
    assert!(injected.result.is_none());
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(path).unwrap(), manuscript);
    assert_eq!(fs::read_to_string(fixture.library).unwrap(), bib);
}

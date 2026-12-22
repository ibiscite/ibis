use super::{Method, Server, lookup_snapshot};
use crate::{Cancellation, Engine};
use ibis_core::contract::{CitationRequest, ErrorReason};
use serde_json::json;
use std::collections::BTreeMap;

pub(super) fn reply(path: &str, target: &str) -> Option<&'static str> {
    if path != "/w/api.php" {
        return None;
    }
    let query: BTreeMap<_, _> = url::form_urlencoded::parse(target.split_once('?')?.1.as_bytes()).collect();
    assert_eq!(
        query.len(),
        4,
        "only the canonical QID and Wikibase API parameters are sent"
    );
    assert_eq!(query["action"], "wbgetentities");
    assert_eq!(query["format"], "json");
    match (query["ids"].as_ref(), query["props"].as_ref()) {
        ("Q999900002", "info|claims|labels") => Some(include_str!("wikidata.json")),
        ("Q999900003", "labels") => Some(
            r#"{"entities":{"Q999900003":{"id":"Q999900004","type":"item","redirects":{"from":"Q999900003","to":"Q999900004"},"labels":{"en":{"value":"Invented Mapping Bureau"}}}}}"#,
        ),
        _ => None,
    }
}

#[test]
fn wikidata_lookup_cites_the_resolved_item_with_dated_archive_evidence() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let settings = folder.path().join("settings.json");
    let cancel = Cancellation::default();
    let lookup = |identifier| engine.dispatch(Method::Lookup, &json!({"identifier": identifier}), &cancel);
    let identifiers = [
        "q999900002",
        "Wikidata:Q999900002",
        "https://www.wikidata.org/entity/Q999900002?private=1#private",
    ];
    std::fs::write(&settings, r#"{"online_actions":true,"online_services":["openalex"]}"#).unwrap();
    for identifier in identifiers {
        assert_eq!(
            lookup(identifier).unwrap_err().reason,
            Some(ErrorReason::OnlineServiceOff)
        );
    }
    assert!(server.requests.lock().unwrap().is_empty());

    std::fs::write(settings, r#"{"online_actions":true,"online_services":["wikidata"]}"#).unwrap();
    let expected = concat!(
        "{{cite web |author1=Tide Survey |author2=Invented Mapping Bureau ",
        "|title=The invented tide atlas |date=2024-02 |url=https://maps.example/tide |access-date=2025-03-17 ",
        "|archive-url=https://archive.example/tide |archive-date=2025-02-08}}"
    );
    for identifier in identifiers {
        let preview = lookup(identifier).unwrap().data;
        assert_eq!(preview["record"]["id"], "Q999900001");
        let citation_engine = Engine::from_snapshot(lookup_snapshot(&preview["record"]).unwrap());
        for (name, expected) in [
            ("wikipedia", expected.to_owned()),
            (
                "wikipedia-ref",
                format!("<ref name=\"Tide Survey2024\">{expected}</ref>"),
            ),
        ] {
            let request: CitationRequest = serde_json::from_value(json!({
                "items":[{"item":preview["id"]}], "output":{"kind":"preset","name":name}
            }))
            .unwrap();
            assert_eq!(citation_engine.cite(&request, &cancel).unwrap().text, expected);
        }
    }
}

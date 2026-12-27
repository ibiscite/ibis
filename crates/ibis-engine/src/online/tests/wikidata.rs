use super::{Method, Server, lookup_snapshot};
use crate::{Cancellation, Engine};
use ibis_core::contract::{CitationRequest, ErrorReason};
use serde_json::json;
use std::collections::BTreeMap;

pub(super) fn reply(path: &str, target: &str) -> Option<String> {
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
        ("Q90001", "info|claims|labels") => Some(r#"{"entities":{"Q90001":{"type":"item","id":"Q90001","labels":{"en":{"value":"Dunes"}},"claims":{"P31":[{"rank":"normal","mainsnak":{"datavalue":{"value":{"id":"Q3331189"}}}}]}}}}"#),
        ("Q90002", "info|claims|labels") => Some(r#"{"entities":{"Q90002":{"type":"item","id":"Q90002","labels":{"en":{"value":"Dunes"}},"claims":{"P212":[{"rank":"normal","mainsnak":{"datavalue":{"value":"9780000000422"}}}]}}}}"#),

        ("Q999900002", "info|claims|labels") => Some(include_str!("wikidata.json")),
        ("Q999900003", "labels") => Some(
            r#"{"entities":{"Q999900003":{"id":"Q999900004","type":"item","redirects":{"from":"Q999900003","to":"Q999900004"},"labels":{"en":{"value":"Invented Mapping Bureau"}}}}}"#,
        ),
        (id @ ("Q90003" | "Q90004" | "Q90005"), "info|claims|labels") => {
            let ids = match id {
                "Q90003" => 91000..=91050,
                "Q90004" => 98000..=98000,
                _ => 97000..=97000,
            };
            let authors: Vec<_> = ids.map(|qid| {
                json!({"rank":"normal","mainsnak":{"datavalue":{"value":{"id":format!("Q{qid}")}}}})
            }).collect();
            return Some(json!({"entities":{id:{"type":"item","id":id,"labels":{"en":{"value":"Dunes"}},"claims":{"P50":authors}}}}).to_string());
        }
        (ids, "labels") if ids.starts_with("Q91") => {
            let mut entities = json!({});
            assert!(ids.split('|').count() <= 50);
            for id in ids.split('|') {
                entities[id] = json!({"labels":{"en":{"value":format!("Vale {id}")}}});
            }
            return Some(json!({"entities":entities}).to_string());
        }
        ("Q97000", "labels") => Some(r#"{"entities":{}}"#),
        _ => None,
    }.map(str::to_owned)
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
        assert_eq!(preview["record"]["wikidata"], "Q999900001");
        let citation_engine = Engine::from_snapshot(lookup_snapshot(&preview["record"]).unwrap());
        for (name, expected) in [
            ("wikipedia", expected.to_owned()),
            ("wikipedia-cite-q", "{{Cite Q|Q999900001}}".to_owned()),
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

fn wikidata_lookup(id: &str) -> Result<serde_json::Value, ibis_core::contract::EngineError> {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["wikidata"]}"#,
    )
    .unwrap();
    Ok(engine
        .dispatch(Method::Lookup, &json!({"identifier":id}), &Cancellation::default())?
        .data["record"]
        .clone())
}

#[test]
fn wikidata_editions_and_unclassified_books() {
    for id in ["Q90001", "Q90002"] {
        assert_eq!(wikidata_lookup(id).unwrap()["type"], "book");
    }
}

#[test]
fn wikidata_authors_span_batches() {
    let book = wikidata_lookup("Q90003").unwrap();
    assert_eq!(book["author"].as_array().unwrap().len(), 51);
}

#[test]
fn wikidata_authors_require_a_successful_reply() {
    assert_eq!(
        wikidata_lookup("Q90004").unwrap_err().reason,
        Some(ErrorReason::OnlineLimited)
    );
}

#[test]
fn wikidata_missing_author_label_stops_lookup() {
    assert_eq!(
        wikidata_lookup("Q90005").unwrap_err().reason,
        Some(ErrorReason::OnlineService)
    );
}

use super::*;
use crate::online::{lookup_snapshot, preview_lookup};
use crate::{Engine, Method};
use ibis_core::contract::{CitationRequest, ErrorReason};

#[test]
fn a_wikidata_id_uses_its_own_service_switch() {
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("settings.json");
    std::fs::write(&settings, r#"{"online_actions":true,"online_services":["openalex"]}"#).unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_online_settings(settings);
    for identifier in [
        "q999900001",
        "Wikidata:Q999900001",
        "https://www.wikidata.org/entity/Q999900001",
    ] {
        let refused = engine
            .dispatch(
                Method::Lookup,
                &json!({"identifier": identifier}),
                &Cancellation::default(),
            )
            .unwrap_err();
        assert_eq!(refused.reason, Some(ErrorReason::OnlineServiceOff), "{identifier}");
    }
}

#[test]
fn a_wikidata_item_is_citable_with_its_archived_web_source() {
    let data = serde_json::from_str(include_str!("wikidata.json")).unwrap();
    let record = project(&data, |ids| {
        assert_eq!(ids, "Q999900003");
        Ok(json!({"entities": {
            "Q999900003": {"labels": {"en": {"value": "Invented Mapping Bureau"}}}
        }}))
    })
    .unwrap();
    assert_eq!(record["id"], "Q999900001");
    let cancel = Cancellation::default();
    let preview = preview_lookup(&Engine::new().unwrap(), record, None, None, &cancel).unwrap();
    let snapshot = lookup_snapshot(&preview.record).unwrap();
    let request: CitationRequest = serde_json::from_value(json!({
        "items":[{"item":preview.id}], "output":{"kind":"preset","name":"wikipedia-ref"}
    }))
    .unwrap();
    let citation = Engine::from_snapshot(snapshot).cite(&request, &cancel).unwrap();
    assert_eq!(
        citation.text,
        concat!(
            "<ref name=\"Tide Survey2024\">{{cite web |author1=Tide Survey |author2=Invented Mapping Bureau ",
            "|title=The invented tide atlas |date=2024-02 |url=https://maps.example/tide |access-date=2025-03-17 ",
            "|archive-url=https://archive.example/tide |archive-date=2025-02-08}}</ref>"
        )
    );
}

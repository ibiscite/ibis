//! Citing CSL-JSON records a caller sends, with no library (#1539). The
//! records are untrusted input: nothing they name is opened or followed.
use ibis_engine::{Cancellation, DispatchResult, Engine, Method};
use serde_json::{Value, json};

fn records(engine: &Engine, params: Value) -> Result<DispatchResult, ibis_core::contract::EngineError> {
    engine.dispatch(Method::Records, &params, &Cancellation::default())
}

#[test]
fn a_file_field_is_never_followed_and_private_links_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("invented-secret.pdf");
    std::fs::write(&secret, b"invented").unwrap();
    let engine = Engine::new().unwrap();
    let sent = json!([{"id": "r1", "type": "book", "title": "Invented", "citation-key": "one",
        "file": secret.to_string_lossy(), "URL": "https://person:secret@example.com/invented"},
        {"id": "r2", "type": "book", "title": "Invented Two", "citation-key": "two",
        "file": format!("file://{}", secret.to_string_lossy()), "URL": "file:///invented/private.pdf"}]);
    let exported = records(
        &engine,
        json!({"records": sent, "output": {"kind": "preset", "name": "csl-json"}}),
    )
    .unwrap();
    let text = exported.text.unwrap();
    assert!(!text.contains("invented-secret"), "{text}");
    assert!(!text.contains("secret@") && !text.contains("file:"), "{text}");
    let exported: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(exported[0]["title"], "Invented");
    assert!(exported[0].get("file").is_none() && exported[0].get("URL").is_none());
}

/// Bibliographic fields survive record sharing and APA formatting; notes stay
/// private through the caller-supplied records path too.
#[test]
fn bibliographic_fields_survive_rendering_and_notes_stay_private() {
    let engine = Engine::new().unwrap();
    let record = json!({
        "id": "r1", "type": "article-journal", "citation-key": "vale2024",
        "title": "Invented Lanterns", "title-short": "Lanterns",
        "author": [{"family": "Vale", "given": "Ada"}], "editor": [{"family": "Fen", "given": "Ola"}],
        "container-title": "Journal of Invented Light", "container-title-short": "J. Inv. Light",
        "collection-title": "Invented Series", "publisher": "Imaginary Press", "publisher-place": "Nowhere",
        "volume": "7", "issue": "3", "page": "101-119", "number": "e1234", "edition": "2",
        "issued": {"date-parts": [[2024, 5, 2]]}, "accessed": {"date-parts": [[2026, 1, 1]]},
        "DOI": "10.5555/invented.1234", "ISSN": "1234-5678", "URL": "https://example.com/invented",
        "language": "en", "genre": "Research article", "abstract": "Invented abstract.", "note": "Invented note."
    });
    let exported = records(
        &engine,
        json!({"records": [record.clone()], "output": {"kind": "preset", "name": "csl-json"}}),
    )
    .unwrap();
    let back: Value = serde_json::from_str(exported.text.as_deref().unwrap()).unwrap();
    for (field, value) in record
        .as_object()
        .unwrap()
        .iter()
        .filter(|(field, _)| !matches!(field.as_str(), "id" | "note"))
    {
        assert_eq!(&back[0][field], value, "{field}");
    }
    // A record leaves under its key, as a reference set requires.
    assert_eq!(back[0]["id"], "vale2024");
    assert!(back[0].get("note").is_none());
    let entry = records(
        &engine,
        json!({"records": [record], "output": {"kind": "preset", "name": "apa"},
        "form": "bibliography-only"}),
    )
    .unwrap();
    let text = entry.text.unwrap();
    for printed in [
        "Vale, A.",
        "(2024)",
        "Invented Lanterns",
        "Journal of Invented Light",
        "7",
        "(3)",
        "Article e1234",
        "https://doi.org/10.5555/invented.1234",
    ] {
        assert!(text.contains(printed), "{printed} in {text}");
    }
}

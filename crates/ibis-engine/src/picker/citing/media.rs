//! An explicit clipboard question carries just one work's shareable identity.
use ibis_core::citable::CitableFields;
use ibis_core::contract::{Language, Record};
use ibis_core::summary::RecordSummary;

pub(in crate::picker) fn question(record: &Record, language: Language) -> Option<String> {
    let fields = CitableFields::for_shared_file(
        ["title", "author", "issued", "container-title", "publisher"]
            .into_iter()
            .filter_map(|field| Some((field.to_owned(), record.csl.get(field)?.clone())))
            .collect(),
    );
    let summary = RecordSummary::citable(&fields);
    let doi = ibis_core::identifier::record_doi(record).filter(|doi| !doi.chars().any(ibis_core::model::is_hidden));
    let key = record
        .citation_key()
        .ok()
        .flatten()
        .filter(|key| key.chars().all(|c| c.is_alphanumeric() || "-_.:+".contains(c)));
    if summary.title.is_none() && doi.is_none() && key.is_none() {
        return None;
    }
    let mut reference = serde_json::Map::new();
    for (name, value) in [
        ("title", summary.title),
        ("year", summary.year),
        ("venue", summary.container),
        ("doi", doi),
        ("citekey", key.map(str::to_owned)),
    ] {
        if let Some(value) = value {
            reference.insert(name.into(), value.into());
        }
    }
    if !summary.authors.is_empty() {
        reference.insert(
            "authors".into(),
            summary.authors.into_iter().map(|author| author.name).collect(),
        );
    }
    let data = serde_json::to_string(&reference).ok()?;
    crate::catalogue::text_in(language, "picker-ai-question", None, &[("reference", &data)])
}

#[test]
fn the_question_carries_no_notes_paths_or_private_identifiers() {
    use serde_json::json;
    let record: Record = serde_json::from_value(json!({
        "id":{"library":"private-library","key":"private-id"},
        "citation_keys":[{"value":"C:\\private\\draft.pdf","source":"bibtex"}],
        "csl":{
            "type":"article-journal", "title":"Lanterns and \"light\"",
            "author":[{"family":"Vale","given":"Mira"}],
            "issued":{"date-parts":[[2024]]}, "DOI":"10.5555/lanterns",
            "container-title":"Invented Journal", "URL":"https://example.org/private-link",
            "abstract":"private abstract", "note":"private note", "annote":"private annotation"
        }
    }))
    .unwrap();
    let text = question(&record, Language::English).unwrap();
    assert!(!text.contains("private"));
    let data = text.lines().find(|line| line.starts_with('{')).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data).unwrap(),
        json!({"title":"Lanterns and \"light\"", "authors":["Mira Vale"], "year":"2024",
               "venue":"Invented Journal", "doi":"10.5555/lanterns"})
    );
    let unnamed = serde_json::from_value(json!({
        "id":{"library":"invented","key":"private-id"},
        "csl":{"type":"book","title":"/Users/Invented/Private.pdf"}
    }))
    .unwrap();
    assert!(question(&unnamed, Language::English).is_none());
}

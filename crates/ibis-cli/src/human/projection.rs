//! Convert engine data to identity-free presentation before rendering.
use super::record::{Key, Row};
use ibis_core::contract::{LibraryObject, ModelError, Record};
use ibis_core::{model::strip_markup, summary::RecordSummary};
use serde_json::Value;
pub(super) fn row(record: &Record, partial: bool, typo: bool) -> Row {
    let csl = &record.csl;
    let key = match record.citation_key() {
        Ok(None) => Key::Missing,
        Ok(Some(key)) => Key::Present(key.into()),
        Err(ModelError::ConflictingCitationKeys) => Key::Conflicting,
        Err(_) => Key::Invalid,
    };
    let text = |name| csl.get(name).and_then(Value::as_str).map(strip_markup);
    let number = |name| {
        csl.get(name)
            .map(|value| value.as_str().map_or_else(|| value.to_string(), str::to_owned))
    };
    Row {
        summary: RecordSummary::of(|name| csl.get(name)),
        key,
        partial,
        typo,
        details: vec![
            ("Published in", text("container-title")),
            ("Publisher", text("publisher")),
            ("Volume", number("volume")),
            ("Issue", number("issue")),
            ("Pages", number("page")),
            ("DOI", text("DOI")),
            ("URL", text("URL")),
            (
                "Citation key source",
                (!record.citation_keys.is_empty()).then(|| {
                    record
                        .citation_keys
                        .iter()
                        .filter_map(|claim| ibis_engine::catalogue::text(claim.source.label_id(), None, &[]))
                        .collect::<Vec<_>>()
                        .join(", ")
                }),
            ),
        ],
    }
}
pub(super) fn hit(hit: &ibis_engine::SearchHit) -> Option<Row> {
    match &hit.item.object {
        LibraryObject::Record(record) => {
            let mut row = row(record, hit.partial, hit.typo);
            let updates = hit
                .updates
                .iter()
                .map(|update| {
                    let id = ibis_engine::online::update_word(update.kind);
                    ibis_engine::catalogue::text(id, None, &[]).unwrap_or_else(|| id.to_owned())
                })
                .collect::<Vec<_>>();
            if !updates.is_empty() {
                row.details.push(("Crossref lists", Some(updates.join(", "))));
            }
            if hit.dead_link {
                row.details.push(("Link", Some("dead at the last check".into())));
            }
            Some(row)
        }
        _ => None,
    }
}

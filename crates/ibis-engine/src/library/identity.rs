//! Stable identity and shareable metadata for citations.
use crate::error;
use ibis_core::{
    citable::CitableFields,
    contract::{
        CitationKey, CitationKeySource, Csl, EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, LibraryId,
        LibraryObject, Record, SnapshotObject, usable_citation_key,
    },
};
use serde_json::{Map, Value};

/// The same identity and projection for key-based and granted citations.
pub(crate) fn field_record(record: &Record) -> Result<(String, Map<String, Value>), EngineError> {
    let uri = format!("urn:ibis:{}", record.id.identity_digest().as_str());
    let mut data = match serde_json::to_value(CitableFields::for_shared_file(record.csl.to_map())) {
        Ok(Value::Object(data)) => data,
        _ => return Err(error(ErrorCode::Internal)),
    };
    data.insert("id".into(), Value::String(uri.clone()));
    Ok((uri, data))
}

/// No fallback to a path, external identifier or citation key if entropy fails.
pub(crate) fn random_id() -> Result<String, EngineError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Internal)?;
    Ok(ibis_core::contract::hex(&bytes))
}

pub(super) fn saved_record(
    library: &LibraryId,
    objects: &mut Vec<LibraryObject>,
    edit: Option<(&ItemRef, &Fingerprint)>,
    mut fields: Csl,
    key: Option<&str>,
    key_only: bool,
) -> Result<Record, EngineError> {
    // An input record's external ID and file locator have no authority here.
    const RESERVED: &[&str] = &["id", "citation-key", "file"];
    if !key_only {
        for &field in RESERVED {
            fields.remove(field);
        }
    }
    let citable = CitableFields::new(fields.to_map());
    if !key_only
        && ["type", "title"].iter().any(|field| {
            citable
                .plain()
                .get(*field)
                .and_then(Value::as_str)
                .is_none_or(|value| value.trim().is_empty())
        })
    {
        return Err(ErrorCode::BadInput.into());
    }
    let mut record = if let Some((id, expected)) = edit {
        let position = objects.iter().position(|o| o.id() == id).ok_or(ErrorCode::NotFound)?;
        let prior = SnapshotObject::new(objects.swap_remove(position)).map_err(|_| ErrorCode::SourceUnavailable)?;
        if &prior.fingerprints.full != expected {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged));
        }
        let LibraryObject::Record(mut record) = prior.object else {
            return Err(ErrorCode::BadInput.into());
        };
        // A key edit must work even if the provider omitted the title.
        if key_only && record.csl != fields {
            return Err(ErrorCode::BadInput.into());
        }
        // Input can never supply these, but editing another field must not
        // strip them from an imported record.
        for &key in RESERVED {
            if let Some(v) = record.csl.get(key) {
                fields.insert(key.into(), v.clone());
            }
        }
        record.csl = fields;
        record
    } else {
        Record {
            id: ItemRef {
                library: library.clone(),
                key: random_id()?,
            },
            csl: fields,
            citation_keys: vec![],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
            added_at: Some(jiff::Timestamp::now().to_string()),
        }
    };
    let used: std::collections::HashSet<_> = objects
        .iter()
        .filter_map(LibraryObject::as_record)
        .flat_map(Record::lookup_keys)
        .map(str::to_ascii_lowercase)
        .collect();
    let taken = |value: &str| used.contains(&value.to_ascii_lowercase());
    let old = record.citation_key().map_err(|_| ErrorCode::BadInput)?;
    let value = match key.or(old) {
        Some(value) if !usable_citation_key(value) => return Err(ErrorCode::BadInput.into()),
        Some(value) if taken(value) => {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DuplicateKey));
        }
        Some(value) => value.to_owned(),
        None => crate::write::citation_key(&citable, taken).ok_or(ErrorCode::ResourceLimit)?,
    };
    if old == Some(value.as_str()) {
        return Ok(record);
    }
    if let Some(previous) = old {
        record.aliases.push(previous.to_owned());
        record.aliases.retain(|alias| alias != &value);
    }
    record.citation_keys = vec![CitationKey {
        value,
        source: CitationKeySource::Ibis,
    }];
    Ok(record)
}

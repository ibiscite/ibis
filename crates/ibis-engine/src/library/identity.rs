//! Stable identity and shareable metadata for citations.
use crate::error;
use ibis_core::{
    citable::CitableFields,
    contract::{EngineError, ErrorCode, Record},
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

//! Document identities are derived from immutable Ibis IDs. Only an exact,
//! unambiguous match may replace the embedded share-safe snapshot.
use super::*;
use crate::library::store::Library;
use ibis_core::contract::{ItemRef, Record};

fn uri(id: &ItemRef) -> String {
    format!("urn:ibis:{}", id.opaque_reference())
}

pub(super) struct Resolver<'a> {
    snapshot: std::sync::Arc<ibis_core::contract::Snapshot>,
    library: Option<&'a Library>,
    retired: BTreeMap<String, &'a ItemRef>,
}

impl<'a> Resolver<'a> {
    pub fn new(engine: &Engine, library: Option<&'a Library>) -> Result<Self, EngineError> {
        let snapshot = match library {
            Some(local) => local.snapshot()?.into(),
            None => engine.snapshot()?,
        };
        let retired = library
            .into_iter()
            .flat_map(|l| l.items.values())
            .filter(|i| i.redirect.is_some())
            .map(|i| (i.record.id.opaque_reference(), &i.record.id))
            .collect();
        Ok(Self {
            snapshot,
            library,
            retired,
        })
    }

    pub fn select(&self, selector: &ItemSelector) -> Result<&Record, KeyProblem> {
        let id = match selector {
            ItemSelector::Id(id) => id,
            ItemSelector::Key(key) => self.snapshot.unique_key_owner(key).ok_or_else(|| {
                if self.snapshot.has_key(key) {
                    KeyProblem::Ambiguous
                } else {
                    KeyProblem::Missing
                }
            })?,
        };
        self.resolve(id).ok_or(KeyProblem::Missing)
    }

    fn resolve(&self, id: &ItemRef) -> Option<&Record> {
        match self.library {
            Some(library) => library.resolve(id),
            None => self.snapshot.get(id)?.object.as_record(),
        }
    }

    fn by_uri(&self, uri: &str) -> Option<&Record> {
        let token = uri.strip_prefix("urn:ibis:")?;
        let id = self
            .snapshot
            .resolve_opaque(token)
            .or_else(|| self.retired.get(token).copied())?;
        self.resolve(id)
    }

    pub fn refresh(&self, entry: &mut Value) -> Result<(), EngineError> {
        if self.library.is_none() {
            return Ok(());
        }
        let Some(uris) = entry.get("uris").and_then(Value::as_array) else {
            return Ok(());
        };
        let mut resolved = None;
        for uri in uris {
            let Some(record) = uri.as_str().and_then(|u| self.by_uri(u)) else {
                return Ok(());
            };
            if resolved.is_some_and(|prior: &Record| prior.id != record.id) {
                return Ok(());
            }
            resolved = Some(record);
        }
        if let Some(record) = resolved {
            let (id, data) = field_record(record)?;
            entry["id"] = json!(id);
            entry["uris"] = json!([id]);
            entry["itemData"] = Value::Object(data);
        }
        Ok(())
    }
}

/// The same identity and projection for key-based and granted citations.
pub(crate) fn field_record(record: &ibis_core::contract::Record) -> Result<(String, Map<String, Value>), EngineError> {
    let uri = uri(&record.id);
    let mut data = match serde_json::to_value(CitableFields::for_shared_file(record.csl.to_map())) {
        Ok(Value::Object(data)) => data,
        _ => return Err(error(ErrorCode::Internal)),
    };
    data.insert("id".into(), Value::String(uri.clone()));
    Ok((uri, data))
}

use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Record};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, EngineError>;

fn stale() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

/// The observation stored with a source link is local to this device. Exclude
/// the provider key so a rename can still match an unchanged import.
#[derive(Serialize, Deserialize)]
pub(crate) struct Base {
    csl: ibis_core::contract::Csl,
    warnings: Vec<ibis_core::contract::CitationWarningCode>,
    identifiers: Vec<ibis_core::identifier::Identifier>,
    added_at: Option<String>,
}

impl Base {
    pub(crate) fn of(record: &Record) -> Self {
        let mut csl = record.csl.clone();
        for field in ["id", "citation-key", "file"] {
            csl.remove(field);
        }
        Self {
            csl,
            warnings: record.warnings.clone(),
            identifiers: record.identifiers.clone(),
            added_at: record.added_at.clone(),
        }
    }

    pub(crate) fn apply(self, record: &mut Record, base: Option<&Self>) -> Result<()> {
        fn merge<T: PartialEq>(local: &mut T, base: &T, incoming: T) -> Result<()> {
            if base != &incoming && local != &incoming {
                if local != base {
                    return Err(stale());
                }
                *local = incoming;
            }
            Ok(())
        }
        let Some(base) = base else {
            record.csl = self.csl;
            return Ok(());
        };
        merge(&mut record.warnings, &base.warnings, self.warnings)?;
        merge(&mut record.identifiers, &base.identifiers, self.identifiers)?;
        merge(&mut record.added_at, &base.added_at, self.added_at)?;
        for key in base.csl.keys().chain(self.csl.keys()) {
            let (before, after) = (base.csl.get(key), self.csl.get(key));
            if before == after || record.csl.get(key) == after {
                continue;
            }
            if record.csl.get(key) != before {
                return Err(stale());
            }
            if let Some(value) = after {
                record.csl.insert(key.clone(), value.clone());
            } else {
                record.csl.remove(key);
            }
        }
        Ok(())
    }
}

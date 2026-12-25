//! Generated vocabulary for front ends; method schemas are added by the engine.
use super::{CitationRequest, CitationResult, Envelope, ExitCode, Snapshot};
use schemars::{JsonSchema, Schema, schema_for};
use serde::{Deserialize, Serialize};

/// Shared fixture format, replayed by each front end as it adopts the contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoldenCase {
    pub name: String,
    pub library: Snapshot,
    pub request: CitationRequest,
    pub expected: Envelope<CitationResult>,
}

#[derive(JsonSchema)]
#[allow(dead_code)]
struct EngineContract {
    case: GoldenCase,
    exit_code: ExitCode,
    /// The source adapter protocol: what Ibis sends and what it accepts.
    source_adapter: (super::adapter::AdapterRequest, super::adapter::AdapterResponse),
}

/// The exact JSON Schema checked into `fixtures/engine-contract.schema.json`.
pub fn schema() -> Schema {
    schema_for!(EngineContract)
}

#[cfg(test)]
mod tests {
    use crate::contract::picker::PickerState;

    /// The Word pane is JavaScript: only this sees that it reads a field the engine no longer sends.
    #[test]
    fn the_word_pane_reads_only_what_the_picker_sends() {
        let schema = serde_json::to_value(schemars::schema_for!(PickerState)).unwrap();
        let fields = |of: &serde_json::Value| of["properties"].as_object().unwrap().clone();
        let page = concat!(
            include_str!("../../../../plugins/word/taskpane.mjs"),
            include_str!("../../../../plugins/word/session.mjs")
        );
        for (name, sent, least) in [
            ("state", fields(&schema), 6),
            ("screen", fields(&schema["$defs"]["PickerScreen"]), 6),
        ] {
            let chains = page.split(|char: char| !(char.is_alphanumeric() || "_.?".contains(char)));
            let read: std::collections::BTreeSet<_> = chains
                .flat_map(|chain| chain.split('.').zip(chain.split('.').skip(1)))
                .filter(|(object, _)| object.trim_end_matches('?') == name)
                .map(|(_, field)| field.trim_end_matches('?'))
                .collect();
            assert!(read.len() >= least, "{name}: {read:?}");
            let gone: Vec<_> = read.into_iter().filter(|field| !sent.contains_key(*field)).collect();
            assert_eq!(gone, Vec::<&str>::new(), "the pane reads these from {name}");
        }
    }
}

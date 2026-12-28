//! Which revision of a dataset, protocol or other work a reference set saved,
//! beside the one the library holds now. Ibis shows both and claims nothing
//! about which is newer.
use ibis_core::summary::full_date_text;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a record says about its revision. A field it lacks stays absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Revision {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The publication date, as precise as the record gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RevisionChange {
    /// As the reference set saved it.
    pub saved: Revision,
    /// As the library has it now.
    pub current: Revision,
}

impl Revision {
    fn of(record: &Value) -> Self {
        let text = |name: &str| match record.get(name)? {
            Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        };
        Self {
            version: text("version"),
            issued: full_date_text(record.get("issued")),
            doi: text("DOI"),
        }
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        [&self.version, &self.issued, &self.doi]
            .into_iter()
            .filter_map(|text| text.as_deref())
    }
}

impl RevisionChange {
    /// `None` when version, date and DOI are the same: something else changed.
    pub(super) fn between(saved: &Value, current: &Value) -> Option<Self> {
        let (saved, current) = (Revision::of(saved), Revision::of(current));
        // Letter case does not make another DOI.
        let same_doi = match (&saved.doi, &current.doi) {
            (Some(one), Some(other)) => one.eq_ignore_ascii_case(other),
            (one, other) => one == other,
        };
        (!same_doi || saved.version != current.version || saved.issued != current.issued)
            .then_some(Self { saved, current })
    }

    /// Both revisions in words. A field only one side has is named as absent on the other.
    pub fn message(&self, display: impl Fn(&str) -> String, say: impl Fn(&str, &[(&str, &str)]) -> String) -> String {
        let side = |mine: &Revision, other: &Revision| {
            [
                (&mine.version, &other.version, "revision-version", "revision-no-version"),
                (&mine.issued, &other.issued, "revision-date", "revision-no-date"),
                (&mine.doi, &other.doi, "revision-doi", "revision-no-doi"),
            ]
            .into_iter()
            .filter_map(|(mine, other, with, without)| match (mine, other) {
                (Some(value), _) => Some(say(with, &[("value", &display(value))])),
                (None, Some(_)) => Some(say(without, &[])),
                (None, None) => None,
            })
            .collect::<Vec<_>>()
            .join(", ")
        };
        say(
            "revision-changed",
            &[
                ("saved", &side(&self.saved, &self.current)),
                ("current", &side(&self.current, &self.saved)),
            ],
        )
    }
}

//! Which revision of a dataset, protocol or other work a reference set saved,
//! beside the one the library holds now. Ibis shows both and claims nothing
//! about which is newer.
use super::reference_set::normalize;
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
    /// A reused citation key alone cannot identify two revisions of the same work.
    pub(super) fn between(saved: &Value, current: &Value) -> Option<Self> {
        let title = |record: &Value| record.get("title").and_then(Value::as_str).map(normalize);
        let author = |record: &Value| {
            record.pointer("/author/0").map(|first| {
                ["family", "given", "literal"].map(|part| first.get(part).and_then(Value::as_str).map(normalize))
            })
        };
        let name = title(saved)?;
        if name.is_empty() || Some(name) != title(current) || author(saved) != author(current) {
            return None;
        }
        let (saved, current) = (Revision::of(saved), Revision::of(current));
        // Omit the entire detail rather than describing a suppressed value as absent.
        if saved.texts().chain(current.texts()).any(|text| {
            text.chars().count() > 200 || text.chars().any(|c| c.is_control() || ibis_core::model::is_hidden(c))
        }) {
            return None;
        }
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

#[test]
fn revision_details_require_the_same_work_and_readable_values() {
    let work = |author: &str, version: &str| {
        serde_json::json!({
            "title": "Tides", "author": [{"literal": author}], "version": version
        })
    };
    let saved = work("River Group", "1");
    assert!(RevisionChange::between(&saved, &work("river   group", "2")).is_some());
    assert!(RevisionChange::between(&saved, &work("Other Group", "2")).is_none());
    for version in ["2\u{202e}1", "1\n2", &"9".repeat(201)] {
        assert!(RevisionChange::between(&saved, &work("River Group", version)).is_none());
    }
}

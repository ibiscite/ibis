//! Which revision of a dataset, protocol or other work a reference set saved,
//! beside the one the library holds now. Ibis shows both and claims nothing
//! about which is newer.
use super::reference_set::normalize;
use ibis_core::contract::{Manuscript, Place};
use ibis_core::summary::full_date_text;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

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

/// A literal key can occur more than once, including inside groups. The
/// saved record stands on its own even when the library no longer has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CitedRevision {
    pub places: Vec<Place>,
    pub saved: Option<Revision>,
    /// Only when a same-work comparison found a difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Revision>,
}

pub(super) fn cited(
    manuscript: &Manuscript,
    selected: Option<&str>,
    records: &[Value],
) -> BTreeMap<String, CitedRevision> {
    let mut entries = BTreeMap::<String, CitedRevision>::new();
    if let Some(key) = selected {
        entries.insert(key.to_owned(), CitedRevision::default());
    }
    // Office fields and Scan IDs have generated labels, not saved keys.
    for group in &manuscript.citations {
        if group.live.is_some() || group.scan {
            continue;
        }
        for cite in &group.cites {
            if selected.is_none_or(|key| key == cite.key) {
                entries.entry(cite.key.clone()).or_default().places.push(group.place);
            }
        }
    }
    // Both names must identify this one record. Check before the export
    // rewrites ids or collapses duplicates, including a conflicting id alone.
    let mut seen = HashSet::new();
    for record in records {
        let key = super::reference_set::key(record);
        let id = record.get("id").and_then(Value::as_str);
        for name in key.into_iter().chain(id.filter(|_| id != key)) {
            if let Some(entry) = entries.get_mut(name) {
                entry.saved = (seen.insert(name) && key == id && !entry.places.is_empty())
                    .then(|| Revision::of(record))
                    .filter(Revision::readable);
            }
        }
    }
    entries
}

impl CitedRevision {
    pub fn message(&self, display: impl Fn(&str) -> String, say: impl Fn(&str, &[(&str, &str)]) -> String) -> String {
        if self.places.is_empty() {
            return say("revision-not-cited", &[]);
        }
        let Some(saved) = &self.saved else {
            return say("revision-unavailable", &[]);
        };
        if let Some(current) = &self.current {
            return RevisionChange {
                saved: saved.clone(),
                current: current.clone(),
            }
            .message(display, say);
        }
        if saved.texts().next().is_none() {
            return say("revision-empty", &[]);
        }
        say("revision-saved", &[("saved", &saved.describe(saved, display, &say))])
    }
}

impl Revision {
    pub(super) fn of(record: &Value) -> Self {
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

    fn readable(&self) -> bool {
        self.texts().all(|text| {
            text.chars().count() <= 200 && !text.chars().any(|c| c.is_control() || ibis_core::model::is_hidden(c))
        })
    }

    fn describe(
        &self,
        other: &Revision,
        display: impl Fn(&str) -> String,
        say: impl Fn(&str, &[(&str, &str)]) -> String,
    ) -> String {
        [
            (&self.version, &other.version, "revision-version", "revision-no-version"),
            (&self.issued, &other.issued, "revision-date", "revision-no-date"),
            (&self.doi, &other.doi, "revision-doi", "revision-no-doi"),
        ]
        .into_iter()
        .filter_map(|(mine, other, with, without)| match (mine, other) {
            (Some(value), _) => Some(say(with, &[("value", &display(value))])),
            (None, Some(_)) => Some(say(without, &[])),
            (None, None) => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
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
        if !saved.readable() || !current.readable() {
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
        say(
            "revision-changed",
            &[
                ("saved", &self.saved.describe(&self.current, &display, &say)),
                ("current", &self.current.describe(&self.saved, &display, &say)),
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

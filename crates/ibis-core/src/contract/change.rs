//! A change to a library file, shown before it is made: entry by entry,
//! field by field, and as a unified diff. One shape for every add, edit and
//! removal, so each front end draws one review.
use super::Fingerprint;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeSet {
    /// The file's name, as the diff headers give it.
    pub file: String,
    /// One line, such as “3 entries changed, 1 entry removed”.
    pub summary: String,
    /// The words of the button that makes the change, such as “Apply 3 Changes”.
    pub apply: String,
    /// Each entry added, removed, changed or moved, in the new file's order,
    /// then the removed ones.
    pub entries: Vec<EntryChange>,
    /// The whole change as `diff -u` writes it; empty when nothing changes.
    pub diff: String,
    /// Send this back to make exactly this change; a file that changed since
    /// is refused.
    pub confirm: Fingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EntryChange {
    pub change: EntryChangeKind,
    /// The entry's key before the change; for an added entry, its key.
    pub key: String,
    /// The key after the change, when it was renamed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_key: Option<String>,
    /// The entry's title, so people can tell which work the change touches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Each field that differs, as the file writes its value.
    pub fields: Vec<FieldChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EntryChangeKind {
    Added,
    Removed,
    Changed,
    /// The same text in another place, as sorting does.
    Moved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldChange {
    pub field: String,
    /// Absent for a field the change adds.
    pub before: Option<String>,
    /// Absent for a field the change removes.
    pub after: Option<String>,
}

/// One entry's new values, named as in CSL-JSON. A list of names replaces
/// the whole list, yet each name that is unchanged keeps how the file
/// writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryFields {
    pub key: String,
    #[serde(default, rename = "DOI", skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    #[serde(default, rename = "ISBN", skip_serializing_if = "Option::is_none")]
    pub isbn: Option<String>,
    #[serde(default, rename = "URL", skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Vec<PersonName>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<Vec<PersonName>>,
}

/// A CSL-JSON name: its parts, or `literal` for an organisation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct PersonName {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropping_particle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_dropping_particle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub literal: Option<String>,
}

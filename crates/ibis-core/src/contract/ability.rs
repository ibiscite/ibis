//! What an ability shows. Every window draws these rows the same way, the command
//! line prints them, and `--json` gives them whole. No ability has a type of its own here.
use super::ItemRef;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One ability a menu offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AbilityOffer {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownRows {
    pub title: String,
    /// Said when no row is shown.
    pub empty: String,
    /// Said above the rows, such as that some were left out.
    pub notice: Option<String>,
    /// The label of a choice to see only rows with a note.
    pub only_notes: Option<String>,
    pub rows: Vec<ShownRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownRow {
    pub heading: String,
    /// Copied from a library or a document. May be empty.
    pub text: String,
    /// What the person wrote beside it.
    pub note: Option<String>,
    /// The link the heading opens.
    pub opens: Option<String>,
    /// The reference the row is about.
    pub item: Option<ItemRef>,
    /// The same facts by name, for scripts.
    pub facts: Vec<ShownFact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownFact {
    pub name: String,
    pub value: String,
}

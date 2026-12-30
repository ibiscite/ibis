//! What an ability answers: rows, a report, a change to say yes to, or files to send. Every window draws these the same way, the command
//! line prints them, and `--json` gives them whole. No ability has a type of its own here.
use super::write::Claim;
use super::{Fingerprint, ItemRef};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "shows", rename_all = "kebab-case")]
pub enum AbilityAnswer {
    Rows(ShownRows),
    /// What it found, under the ability's own names.
    Report(serde_json::Map<String, serde_json::Value>),
    Change(ShownChange),
    Send(ShownSend),
}

/// A change to a person's documents, made from nothing but its steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownChange {
    pub title: String,
    /// What it leaves alone, such as a reference that is there already.
    pub notices: Vec<String>,
    /// Send it back to say yes to exactly this. None when there is nothing to do, or it is done.
    pub yes: Option<Fingerprint>,
    /// Once it is made: what `undo` takes.
    pub made: Option<Fingerprint>,
    /// Whether the next command can undo it.
    #[serde(default)]
    pub can_undo: bool,
    /// Once it is made: what became of each place. It can be a part of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<Claim>,
    pub documents: Vec<ShownDocument>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownDocument {
    pub name: String,
    pub edits: Vec<ShownEdit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownEdit {
    /// The document's own name for the place, such as a citation key.
    pub spot: String,
    /// None where nothing stands.
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What would be sent. Reading this sends nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShownSend {
    /// Who would receive which files, or why nothing can be sent.
    pub message: String,
    /// An account is ready to receive them. Only a person can then say yes, in the app or at a terminal.
    pub ready: bool,
    pub files: Vec<PackFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackFile {
    pub path: String,
    pub bytes: u64,
}

//! Shared client drafts and citation presentation.
use super::*;
use serde::{Deserialize, Serialize};

/// A dismissed picker draft belongs to a different moment of writing at this age.
pub const PICKER_DRAFT_RETENTION_SECONDS: u64 = 10 * 60;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftItem {
    pub id: ItemRef,
    #[schemars(with = "String")]
    pub cite: Fingerprint,
    /// A canonical locator captured from search; its value is never parsed again.
    pub locator: Option<super::Locator>,
    pub form: Option<CitationForm>,
    /// Literal text; only the engine escapes and formats it.
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}
/// What a citation cannot say in full, as the catalogue's message, and the
/// reference it is about, so each front end shows it with that reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CitedWarning {
    /// The zero-based request item it is about; none for the whole citation.
    pub item: Option<usize>,
    pub message: Message,
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FormOption {
    pub form: CitationForm,
    pub example: Option<String>,
    /// Why this form is left out; absent when it can be chosen.
    pub reason: Option<FormUnavailable>,
}
/// Why a citation form cannot be chosen. Each front end words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FormUnavailable {
    /// Reference entries have no name forms; another style has.
    Entries,
    /// Keys only has no name forms; another output has.
    KeysOnly,
    /// `\textcite` names the author already.
    Textcite,
    /// Refused in this group; the reference cited alone takes it.
    CitedAlone,
    /// This output cannot write the form.
    Output,
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FormDetails {
    pub forms: Vec<FormOption>,
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Preview {
    pub ticket: String,
    pub content_hash: String,
    pub text: String,
    pub warnings: Vec<CitedWarning>,
    pub display: DisplayTree,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<crate::contract::Problem>,
}

/// A citation submitted by a client.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub items: Vec<DraftItem>,
    pub output: OutputSpec,
    #[serde(default)]
    pub form: CitationForm,
    #[serde(default)]
    pub keep_order: bool,
    #[serde(default)]
    pub input_language: Option<String>,
    #[serde(default)]
    pub output_locale: Option<String>,
}

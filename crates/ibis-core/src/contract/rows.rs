//! Search-row citation decisions shared by the transports.
use super::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Why a key that is written in the file may not be the intended reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Doubt {
    /// The entry and the library disagree on DOI, title or year.
    Fields,
    /// A key differs only by letter case; BibTeX treats them as one.
    LetterCase,
    /// The key is written as another entry's `ids` alias.
    Alias,
    /// The key belongs to an `@xdata` entry, which cannot be cited.
    Helper,
    /// The key is inside `@comment`. Biber skips it; classic BibTeX reads it.
    Commented,
}

/// A choice is valid for the request and project revision that showed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RowSelection {
    pub record_id: String,
    pub revision: Fingerprint,
}

/// The row reference and optional explicit choice for an item in a citation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CitationRow {
    pub item: usize,
    pub reference: String,
    pub selection: Option<RowSelection>,
    #[serde(default)]
    pub choose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CandidateOutput {
    pub candidate: SearchCandidate,
    pub text: Option<String>,
    pub check: Option<CandidateKeyCheck>,
    pub confirmed: bool,
    pub refusal: Option<CitationError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryChoice {
    pub item: usize,
    pub row_id: String,
    pub reference: String,
    pub revision: Fingerprint,
    pub candidates: Vec<CandidateOutput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CitationAlternative {
    pub outcome: CitationAlternativeKind,
    pub choices: Vec<LibraryChoice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CitationAlternativeKind {
    ChooseLibrary,
}

/// A candidate's check against the project's current bibliography.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CandidateKeyCheck {
    pub status: CandidateKeyStatus,
    pub lines: Vec<usize>,
    pub doubt: Option<Doubt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateKeyStatus {
    In,
    Missing,
    CouldNotCheck,
    Repeated,
    MayNameAnother,
}

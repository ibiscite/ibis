//! What reading a manuscript returns. The readers run only
//! in the document child; these are the answers the engine checks and uses.

use super::Locator;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The largest manuscript read, in bytes.
pub const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// The longest quotation read before a citation, in characters.
pub const MAX_QUOTE_CHARS: usize = 1000;

/// How a manuscript writes its citations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextKind {
    /// Markdown and R Markdown with Pandoc citation markers.
    Markdown,
    /// Quarto citations and document cross-references.
    Quarto,
    /// LaTeX with BibTeX, natbib or BibLaTeX commands.
    Latex,
    /// Typst's `@key` and `#cite(<key>)`.
    Typst,
}

impl TextKind {
    pub const ALL: [Self; 4] = [Self::Markdown, Self::Quarto, Self::Latex, Self::Typst];

    /// The name used by clients that send manuscript text.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name)).ok()
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Markdown => &["md", "markdown", "rmd"],
            Self::Quarto => &["qmd"],
            Self::Latex => &["tex", "ltx"],
            Self::Typst => &["typ"],
        }
    }

    /// The kind a file's extension names.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        Self::ALL
            .into_iter()
            .find(|kind| kind.extensions().iter().any(|ext| ext.eq_ignore_ascii_case(extension)))
    }
}

/// Where something is, as a person finds it in an editor: line and
/// character, both from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// In a note or a text box of a Word or OpenDocument file, after its body:
    /// nobody can count lines there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aside: bool,
    pub line: usize,
    pub column: usize,
}

/// One reference in a citation, with what the document wrote around it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cite {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<Locator>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    /// The document writes a comma before `suffix`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comma: bool,
    /// `-@key`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_author: bool,
}

/// One citation, with its references in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cited {
    pub place: Place,
    /// Just after the citation's last character, so `place` to `end` is the
    /// whole citation. None where places count paragraphs (Word, OpenDocument).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Place>,
    /// The key fields identify Zotero records in an office Scan marker.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scan: bool,
    /// The text it shows, for a citation Word or Writer keeps up to date. Each
    /// key is then the reference's own, or its title when no library has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<String>,
    /// The author is part of the sentence (`@key`, `\textcite`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub narrative: bool,
    pub cites: Vec<Cite>,
    /// The words of a quotation that ends just before the citation, as the
    /// manuscript writes them without markup: `"…" [@key, p. 4]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// A quotation is near, but it is not certain that the citation is for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quote_unclear: bool,
}

/// Why text that starts a citation is not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ScanProblem {
    /// `[@key` with no closing bracket; the rest of its paragraph is unread.
    Unclosed,
    /// A part between semicolons, or an `@`, with no key.
    WithoutKey,
    /// Two keys without a semicolon between them.
    TwoKeys,
    /// A braced locator that is not one, such as `{about here}`.
    Locator,
    InvalidScan,
    /// A TeX conditional may change which citations are active.
    UncertainBranch,
    /// A citation Word or Writer keeps up to date, with damaged details.
    DamagedField,
    /// More text than one reading may spend; nothing after it was read.
    TooLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// A citation that could not be read, where it starts.
pub struct ScanFinding {
    pub place: Place,
    pub kind: ScanProblem,
}

/// `[cite: Rivera, marsh maps, p. 42]`: a citation to fill in later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeftMark {
    pub place: Place,
    /// What stands after `cite:`, trimmed.
    pub words: String,
}

/// A manuscript's citations and problems, in document order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Manuscript {
    pub citations: Vec<Cited>,
    pub problems: Vec<ScanFinding>,
    /// Marks left for a citation. Only text files list them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<LeftMark>,
    /// `\nocite{*}`: every entry of the bibliography counts as cited.
    #[serde(default)]
    pub cites_everything: bool,
    /// Keys whose reference the manuscript holds itself, so no library needs it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_keys: Vec<String>,
    /// Files the manuscript includes that were not read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_files: Vec<String>,
    /// At least one include could not be reduced to a literal file name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unresolved_includes: bool,
}

impl Manuscript {
    /// Whether the scan covered the whole document without losing track of active branches.
    pub fn complete(&self) -> bool {
        !self
            .problems
            .iter()
            .any(|problem| matches!(problem.kind, ScanProblem::TooLong | ScanProblem::UncertainBranch))
    }
}

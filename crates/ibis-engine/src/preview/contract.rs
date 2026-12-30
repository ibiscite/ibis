//! Native-only wire records. Each turn uses the fields named in its method row.
use crate::request::ItemSelector;
use ibis_core::contract::Fingerprint;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::PixelRect;
pub use ibis_core::contract::preview::*;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireTargetRequest")]
pub enum PreviewTargetRequest {
    Item {
        item: ItemSelector,
        attachment: Option<Fingerprint>,
    },
    Key {
        key: String,
    },
    Quote {
        offer: String,
    },
    File {
        path: String,
    },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireOpenRequest")]
pub struct PreviewOpenRequest {
    pub target: PreviewTargetRequest,
    pub peek: Option<u64>,
    pub handoff: Option<PreviewAnchor>,
    pub printed: Option<String>,
    /// The search that found the reference, to open at its words when only the PDF has them.
    /// The printed page is then one cited before, kept if it has the words.
    pub words: Option<String>,
    pub library_file: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireDocRequest")]
pub struct PreviewDocRequest {
    pub doc: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireJobRequest")]
pub struct PreviewJobRequest {
    pub job: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePageRequest")]
pub struct PreviewPageRequest {
    pub doc: u64,
    pub page: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireTileRequest")]
pub struct PreviewTileRequest {
    pub doc: u64,
    pub page: u32,
    pub scale: u32,
    pub clip: Option<PixelRect>,
    pub prefetch: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireReleaseRequest")]
pub struct PreviewReleaseRequest {
    pub doc: u64,
    pub lease: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireFindRequest")]
pub struct PreviewFindRequest {
    pub doc: u64,
    pub question: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireGoToRequest")]
pub struct PreviewGoToRequest {
    pub doc: u64,
    /// The page number a person typed, as printed on the page.
    pub printed: String,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePoint")]
pub struct PreviewPoint {
    pub page: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireSelectionMode")]
pub enum PreviewSelectionMode {
    Text,
    /// Whole words, or whole lines, at both ends. A click names one point twice.
    Word,
    Line,
    Region,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireSelectRequest")]
pub struct PreviewSelectRequest {
    pub doc: u64,
    pub from: PreviewPoint,
    pub to: PreviewPoint,
    pub mode: PreviewSelectionMode,
    /// A selection in the accessible transcript must resolve to exactly these words.
    /// An empty string means the selected range had no usable glyphs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireActRequest")]
pub struct PreviewActRequest {
    pub screen: u64,
    pub doc: u64,
    pub action: PreviewAction,
    pub page: Option<u32>,
    pub print_pages: Option<Vec<u32>>,
    /// Format the citation without adding it, copying it or learning a page.
    pub preview: Option<bool>,
    /// The proposal visible when the person pressed Cite.
    pub revision: Option<String>,
    #[serde(skip)]
    pub(crate) pages: Option<String>,
    pub selection: Option<u64>,
    /// For CompareTranslation, the content revision of the chosen original PDF.
    pub original: Option<Fingerprint>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireLinkRequest")]
pub struct PreviewLinkRequest {
    pub doc: u64,
    pub turn: u64,
    pub command: PreviewLinkCommand,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireLinkCommand")]
pub enum PreviewLinkCommand {
    Search { query: String },
    Choose { row: u32 },
    Previous {},
    Next {},
    Create {},
    Confirm {},
    Cancel {},
}

impl PreviewActRequest {
    pub fn new(doc: u64, action: PreviewAction) -> Self {
        Self {
            doc,
            screen: 0,
            action,
            page: None,
            pages: None,
            print_pages: None,
            preview: None,
            revision: None,
            selection: None,
            original: None,
        }
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePlaceRequest")]
pub struct PreviewPlaceRequest {
    pub doc: u64,
    pub input: PreviewInput,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireCatalogueRequest")]
pub struct PreviewCatalogueRequest {}

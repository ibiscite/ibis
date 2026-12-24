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
    pub query: String,
    pub from: Option<u32>,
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
}

/// What the page field says, and what it was filled with. The core decides what that means.
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePageField")]
pub struct PreviewPageField {
    pub text: String,
    /// Left out until the page has loaded.
    pub filled: Option<String>,
}

impl PreviewPageField {
    /// What a person asked for: `None` is whatever number the page has, and empty is no page.
    pub(crate) fn typed(&self) -> Option<&str> {
        let text = self.text.trim();
        let untouched = match self.filled.as_deref() {
            None => text.is_empty(),
            Some(filled) => !text.is_empty() && text == filled,
        };
        (!untouched).then_some(text)
    }
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireActRequest")]
pub struct PreviewActRequest {
    pub doc: u64,
    pub action: PreviewAction,
    pub page: Option<u32>,
    pub print_pages: Option<Vec<u32>>,
    /// The page field beside Cite, as it stands. A window without one leaves it out.
    pub pages: Option<PreviewPageField>,
    pub selection: Option<u64>,
    pub note: Option<String>,
    pub review: Option<PreviewReview>,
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
            action,
            page: None,
            pages: None,
            print_pages: None,
            selection: None,
            note: None,
            review: None,
        }
    }
}

/// Half-open UTF-16 positions from native text controls. Only OCR can be edited.
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireReview")]
pub struct PreviewReview {
    pub start: u32,
    pub end: u32,
    pub correction: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePlaceRequest")]
pub struct PreviewPlaceRequest {
    pub doc: u64,
    pub page: u32,
    pub y: Option<i32>,
}

/// The highlights of an open PDF, after `change` if there is one.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireHighlightsRequest")]
pub struct PreviewHighlightsRequest {
    pub doc: u64,
    pub change: Option<PreviewHighlightChange>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireHighlightChange")]
/// `seen` is the note as the window shows it. A change is refused once
/// another window or app wrote a different one.
pub enum PreviewHighlightChange {
    EditNote { id: String, note: String, seen: String },
    Delete { id: String, seen: String },
    Undo {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireCatalogueRequest")]
pub struct PreviewCatalogueRequest {}

//! Native-only wire records. Each turn uses the fields named in its method row.
use crate::request::ItemSelector;
use ibis_core::contract::{Fingerprint, ItemRef, picker::PickerKeyChord};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Bookmark, PixelRect, PreviewPlace, PreviewRect};

#[derive(Deserialize, Serialize, JsonSchema)]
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
#[schemars(rename = "PreviewWirePoint")]
pub struct PreviewPoint {
    pub page: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireSelectionMode")]
pub enum PreviewSelectionMode {
    Text,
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

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireAction")]
pub enum PreviewAction {
    Cite,
    Copy,
    CopyWithCitation,
    CiteSelection,
    Share,
    Open,
    Zotero,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireActRequest")]
pub struct PreviewActRequest {
    pub doc: u64,
    pub action: PreviewAction,
    pub page: Option<u32>,
    pub from_page: Option<u32>,
    pub selection: Option<u64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePlaceRequest")]
pub struct PreviewPlaceRequest {
    pub doc: u64,
    pub page: u32,
    pub y: Option<i32>,
    pub printed: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireCatalogueRequest")]
pub struct PreviewCatalogueRequest {}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireCatalogueWord")]
pub struct PreviewCatalogueWord {
    pub id: String,
    pub text: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireShortcut")]
pub struct PreviewShortcut {
    pub id: String,
    pub title: String,
    pub key: PickerKeyChord,
    pub label: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWirePageReply")]
pub struct PreviewPageReply {
    pub page: u32,
    pub width: i32,
    pub height: i32,
    pub rotation: u16,
    pub label: Option<String>,
    pub indicator: String,
    pub description: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireHit")]
pub struct PreviewHit {
    pub place: PreviewPlace,
    pub rects: Vec<PreviewRect>,
    pub snippet: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireSelectionPage")]
pub struct PreviewSelectionPage {
    pub page: u32,
    pub rects: Vec<PreviewRect>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireEffect")]
pub enum PreviewEffect {
    Copy,
    Added,
    File,
    Uri,
    Ask,
    None,
}

/// An initial turn may return a pending job, whose terminal fields arrive
/// through the same reply schema on preview/poll.
#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireReply")]
pub struct PreviewReply {
    pub pending: Option<u64>,
    pub doc: Option<u64>,
    pub identity: Option<Fingerprint>,
    pub title: Option<String>,
    pub authors: Option<String>,
    pub year: Option<String>,
    pub reference: Option<ItemRef>,
    pub pages: Option<u32>,
    pub first: Option<PreviewPageReply>,
    pub open_at: Option<PreviewPlace>,
    pub error: Option<String>,
    pub recovery_uri: Option<String>,
    pub requested_missing: Option<String>,
    pub page: Option<u32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub rotation: Option<u16>,
    pub label: Option<String>,
    pub indicator: Option<String>,
    pub description: Option<String>,
    pub entries: Option<Vec<Bookmark>>,
    pub inferred: Option<bool>,
    pub path: Option<String>,
    pub x: Option<u32>,
    pub y: Option<u32>,
    pub lease: Option<u64>,
    pub text: Option<String>,
    pub chars: Option<Vec<super::PreviewChar>>,
    pub runs: Option<Vec<super::PreviewRun>>,
    pub hits: Option<Vec<PreviewHit>>,
    pub searched_pages: Option<u32>,
    pub done: Option<bool>,
    pub id: Option<u64>,
    pub rects_by_page: Option<Vec<PreviewSelectionPage>>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub unknown_page: Option<u32>,
    pub kind: Option<PreviewEffect>,
    pub html: Option<String>,
    pub rtf: Option<String>,
    pub uri: Option<String>,
    pub name: Option<String>,
    pub shortcuts: Option<Vec<PreviewShortcut>>,
    pub words: Option<Vec<PreviewCatalogueWord>>,
}

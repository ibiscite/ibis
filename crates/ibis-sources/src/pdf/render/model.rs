//! Physical pages are one-based. Coordinates are thousandths of a point from
//! the top left of the visible, cropped and rotated page, with y increasing down.
use super::{Deserialize, RenderError, Serialize};
use schemars::JsonSchema;

pub const MAX_CHARS: usize = 50_000;
pub const MAX_OBJECTS: usize = 20_000;
pub const MAX_OUTLINE: usize = 4096;
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u32 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewPlace")]
pub struct PreviewPlace {
    pub page: u32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewRect")]
pub struct PreviewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PreviewRect {
    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub(super) fn valid(self) -> bool {
        0 <= self.left
            && self.left < self.right
            && self.right <= 100_000_000
            && 0 <= self.top
            && self.top < self.bottom
            && self.bottom <= 100_000_000
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPageInfo")]
pub struct PageInfo {
    pub page: u32,
    pub width: i32,
    pub height: i32,
    pub rotation: u16,
    /// Display only, including duplicates. No citation evidence is implied.
    pub label: Option<String>,
}

impl PageInfo {
    pub fn valid(&self) -> bool {
        (1..=100_000_000).contains(&self.width)
            && (1..=100_000_000).contains(&self.height)
            && matches!(self.rotation, 0 | 90 | 180 | 270)
            && self
                .label
                .as_ref()
                .is_none_or(|s| !s.is_empty() && s.len() <= 1024 && !s.contains(char::is_control))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderBookmark")]
pub struct Bookmark {
    pub title: String,
    pub level: u32,
    pub place: PreviewPlace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPageText")]
pub struct PageText {
    pub text: String,
    /// Same order as Unicode scalars in text. Generated whitespace and
    /// line breaks need not have drawable geometry.
    pub chars: Vec<PreviewChar>,
    pub runs: Vec<PreviewRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewChar")]
pub struct PreviewChar {
    pub rect: Option<PreviewRect>,
    pub font_size: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewRun")]
pub struct PreviewRun {
    /// Half-open Unicode scalar offsets into PageText, never byte offsets.
    pub start: u32,
    pub end: u32,
    pub rect: PreviewRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ObjectKind {
    Image,
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjectBounds {
    pub kind: ObjectKind,
    pub rect: PreviewRect,
}

/// The clip is already in device pixels, so adjacent tiles share exact edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPixelRect")]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    pub fn byte_len(self) -> Option<usize> {
        let pixels = self.width.checked_mul(self.height)?;
        (pixels != 0 && pixels <= MAX_PIXELS && self.width <= MAX_SIDE && self.height <= MAX_SIDE)
            .then(|| pixels as usize * 4)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub page: u32,
    /// Thousandths of a pixel per point.
    pub scale: u32,
    pub clip: Option<PixelRect>,
}

impl Tile {
    /// Both ends check the full transform and the actual bitmap allocation.
    pub fn layout(self, page: &PageInfo) -> Result<(PixelRect, PixelRect), RenderError> {
        if !(1..=16_000).contains(&self.scale) || !page.valid() || page.page != self.page {
            return Err(RenderError::Page);
        }
        let px = |n| ((n as u64 * self.scale as u64 + 500_000) / 1_000_000).max(1) as u32;
        let full = PixelRect {
            x: 0,
            y: 0,
            width: px(page.width),
            height: px(page.height),
        };
        let tile = self.clip.unwrap_or(full);
        if tile.x.checked_add(tile.width).is_none_or(|x| x > full.width)
            || tile.y.checked_add(tile.height).is_none_or(|y| y > full.height)
        {
            return Err(RenderError::Page);
        }
        tile.byte_len().ok_or(RenderError::ImageTooLarge)?;
        Ok((full, tile))
    }
}

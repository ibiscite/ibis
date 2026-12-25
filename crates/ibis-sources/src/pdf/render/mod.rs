//! Private engine ↔ renderer protocol. No paths, library identifiers or settings.
mod model;
mod process;
pub use model::*;
pub(super) use process::library;
pub use process::{OPEN_TIME, Output, Renderer};

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const CHILD_ARGUMENT: &str = "__render";
const VERSION: u32 = 1;
pub const REQUEST_LIMIT: usize = 1024 * 1024;
pub const REPLY_LIMIT: usize = 16 * 1024 * 1024;
/// The most pages whose words one request reads.
pub const MAX_WORDS_PAGES: u32 = 16;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderError {
    Unavailable,
    Password,
    Damaged,
    TooLarge,
    ResourceLimit,
    Timeout,
    Cancelled,
    Page,
    ImageTooLarge,
    Busy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Open,
    Page(u32),
    /// The label of every page, as `Page` gives it.
    Labels,
    Outline,
    Text(u32),
    /// The words alone of pages from the first through the last, to look through a whole PDF.
    Words(u32, u32),
    Objects(u32),
    /// Where these left, bottom, right and top corners are drawn. They are in
    /// thousandths of a point, in the page's own unrotated coordinates.
    Places(u32, Vec<[i32; 4]>),
    Tile(Tile),
    Export(Vec<u32>),
}

impl Request {
    pub fn valid(&self, count: u32) -> bool {
        let valid = |n: &u32| (1..=count).contains(n);
        match self {
            Self::Open => count == 0,
            Self::Outline | Self::Labels => count != 0,
            Self::Page(n) | Self::Objects(n) | Self::Text(n) => valid(n),
            Self::Words(first, last) => valid(first) && valid(last) && first <= last && last - first < MAX_WORDS_PAGES,
            Self::Places(n, rects) => valid(n) && !rects.is_empty() && rects.len() <= MAX_OBJECTS,
            Self::Tile(tile) => {
                valid(&tile.page)
                    && (1..=16000).contains(&tile.scale)
                    && tile.clip.is_none_or(|clip| clip.byte_len().is_some())
            }
            Self::Export(pages) => {
                !pages.is_empty() && pages.len() <= super::MAX_PAGES as usize && pages.iter().all(valid)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Reply {
    Opened {
        pages: u32,
    },
    Page(PageInfo),
    Labels(Vec<Option<String>>),
    Outline(Vec<Bookmark>),
    Text(PageText),
    /// As `Text` gives them. A page that cannot be read is `None`.
    Words(Vec<Option<String>>),
    Objects(Vec<ObjectBounds>),
    Places(Vec<PreviewRect>),
    Pixels(PixelRect),
    Exported,
    Failed(RenderError),
}

/// Big-endian header length, UTF-8 JSON, then exactly `bytes` unencoded bytes.
/// Validate the operation and expected payload size before reading the payload.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header<T> {
    version: u32,
    pub id: u64,
    pub body: T,
    pub bytes: usize,
}

pub fn write_frame<T: Serialize>(
    out: &mut impl Write,
    id: u64,
    body: &T,
    bytes: &[u8],
    limit: usize,
) -> io::Result<()> {
    let header = serde_json::to_vec(&Header {
        version: VERSION,
        id,
        body,
        bytes: bytes.len(),
    })?;
    if header.len() > limit || bytes.len() as u64 > super::MAX_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    out.write_all(&(header.len() as u32).to_be_bytes())?;
    out.write_all(&header)?;
    out.write_all(bytes)?;
    out.flush()
}

pub fn read_header<T: serde::de::DeserializeOwned>(input: &mut impl Read, limit: usize) -> io::Result<Header<T>> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size) as usize;
    if len == 0 || len > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    let header: Header<T> = serde_json::from_slice(&bytes)?;
    if header.version != VERSION || header.id == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(header)
}

pub fn read_bytes(input: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
    if len as u64 > super::MAX_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(io::Error::other)?;
    bytes.resize(len, 0);
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

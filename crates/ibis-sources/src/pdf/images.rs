//! One PDF page as a PNG, drawn by the platform's page helper from a copy of
//! the file's bytes. The PDF is only read. Images are kept in a private cache,
//! keyed by the bytes' check, the page and the width.
#![allow(
    clippy::disallowed_methods,
    reason = "This module owns the page image cache. Original PDFs use the reader's bounded source reads."
)]

use super::{Ask, PdfInput, PdfReader, Refusal, whole};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::AtomicFile;
use std::fs;
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Widths a page image may have, in pixels; others are brought within.
pub const PAGE_IMAGE_WIDTHS: RangeInclusive<u32> = 200..=1600;
/// The width when none is asked for.
pub const DEFAULT_PAGE_IMAGE_WIDTH: u32 = 800;
/// The most bytes one page image may have.
pub const MAX_PAGE_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// A page is at most this many times as tall as it is wide.
const MAX_ASPECT: u32 = 8;
/// Images kept at most; the oldest go first.
const MAX_KEPT: usize = 256;
const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A page drawn as a PNG.
#[derive(Clone, PartialEq, Eq)]
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}
impl std::fmt::Debug for PageImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PageImage {{ {} x {}, private }}", self.width, self.height)
    }
}

impl PdfReader {
    /// Page `page`, from 1, of the PDF at `path`, `width` pixels wide.
    pub fn page_image(
        &self,
        path: &Path,
        page: u32,
        width: u32,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<PageImage, Refusal> {
        use crate::zotero_local::closed::{ClosedError, with_local_file};
        if self.ocr.is_none() {
            return Err(Refusal::Unavailable);
        }
        if page == 0 || page > super::MAX_PAGES {
            return Err(Refusal::Damaged);
        }
        let width = width.clamp(*PAGE_IMAGE_WIDTHS.start(), *PAGE_IMAGE_WIDTHS.end());
        let started = Instant::now();
        let deadline = self.deadline;
        let stop = cancelled.clone();
        let bytes = with_local_file(path, cancelled.clone(), self.deadline, move |mut file| {
            whole(&mut file, &|| stop() || started.elapsed() >= deadline).map(|(_, bytes)| bytes)
        })
        .map_err(|error| match error {
            ClosedError::NotFound => Refusal::Missing,
            ClosedError::CloudOnly => Refusal::CloudOnly,
            ClosedError::TimedOut | ClosedError::Cancelled => Refusal::TimedOut,
            _ => Refusal::NotLocal,
        })?
        .ok_or(Refusal::Missing)??;
        let kept = self.images.as_ref().map(|root| {
            let content = Fingerprint::of_bytes(&bytes);
            root.join(format!("{}-{page}-{width}.png", content.as_str()))
        });
        if let Some(image) = kept.as_deref().and_then(|kept| cached(kept, width)) {
            return Ok(image);
        }
        let png = self.run_raw(
            PdfInput::Snapshot(Arc::new(bytes)),
            Ask::Image { page, width },
            Instant::now(),
            &*cancelled,
        )?;
        let image = checked(png, width)?;
        if let Some(kept) = kept {
            keep(&kept, &image.png);
        }
        Ok(image)
    }
}

/// The helper's answer once it is a PNG of the asked width within bounds.
fn checked(png: Vec<u8>, width: u32) -> Result<PageImage, Refusal> {
    if png.len() > MAX_PAGE_IMAGE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let number = |at: usize| {
        png.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
    };
    // The signature, then the IHDR chunk: its length, name, width and height.
    let (Some(13), Some(found), Some(height)) = (number(8), number(16), number(20)) else {
        return Err(Refusal::Damaged);
    };
    if !png.starts_with(SIGNATURE)
        || png.get(12..16) != Some(b"IHDR".as_slice())
        || found != width
        || !(1..=width * MAX_ASPECT).contains(&height)
    {
        return Err(Refusal::Damaged);
    }
    Ok(PageImage { width, height, png })
}

fn cached(path: &Path, width: u32) -> Option<PageImage> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PAGE_IMAGE_BYTES as u64 {
        return None;
    }
    let mut png = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_PAGE_IMAGE_BYTES as u64)
        .read_to_end(&mut png)
        .ok()?;
    checked(png, width).ok()
}

/// Keep an image; a cache that cannot be written only costs a redraw.
fn keep(path: &Path, png: &[u8]) {
    let Some(root) = path.parent() else { return };
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if builder.create(root).is_err() {
        return;
    }
    let mut kept: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .map(|path| (path.metadata().and_then(|metadata| metadata.modified()).ok(), path))
        .collect();
    if kept.len() >= MAX_KEPT {
        kept.sort();
        for (_, old) in &kept[..=kept.len() - MAX_KEPT] {
            let _ = fs::remove_file(old);
        }
    }
    let _ = AtomicFile::new(path, png).and_then(AtomicFile::replace);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A PNG's signature and IHDR chunk, enough for the checks.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = SIGNATURE.to_vec();
        png.extend(13u32.to_be_bytes());
        png.extend(b"IHDR");
        png.extend(width.to_be_bytes());
        png.extend(height.to_be_bytes());
        png.extend([8, 2, 0, 0, 0]);
        png
    }

    #[test]
    fn a_page_image_is_clamped_checked_and_kept() {
        let folder = tempfile::tempdir().unwrap();
        let scratch = folder.path().canonicalize().unwrap();
        let pdf = scratch.join("invented.pdf");
        fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
        let helper = scratch.join("invented-helper");
        let image = png(1600, 2070);
        let escaped: String = image.iter().map(|byte| format!("\\{byte:03o}")).collect();
        // The helper must be asked for the clamped width.
        fs::write(
            &helper,
            format!("#!/bin/sh\ncat >/dev/null\n[ \"$1 $2\" = \"3 1600\" ] || exit 1\nprintf '{escaped}'\n"),
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        let images = scratch.join("images");
        let reader = PdfReader::new(scratch.join("unused"))
            .with_index(scratch.join("index"), Some(helper.clone()))
            .with_page_images(images.clone());

        let drawn = reader.page_image(&pdf, 3, 9000, Arc::new(|| false)).unwrap();
        assert_eq!((drawn.width, drawn.height, &drawn.png), (1600, 2070, &image));
        assert_eq!(fs::read_dir(&images).unwrap().count(), 1);
        // A second ask is answered from the cache, without the helper.
        fs::remove_file(&helper).unwrap();
        assert_eq!(reader.page_image(&pdf, 3, 1600, Arc::new(|| false)), Ok(drawn));
        assert_eq!(
            reader.page_image(&pdf, 4, 1600, Arc::new(|| false)),
            Err(Refusal::Unavailable)
        );
        assert_eq!(checked(png(800, 1), 1600), Err(Refusal::Damaged));
        assert_eq!(checked(b"not a png".to_vec(), 800), Err(Refusal::Damaged));
        assert_eq!(
            PdfReader::new(scratch.join("unused")).page_image(&pdf, 1, 800, Arc::new(|| false)),
            Err(Refusal::Unavailable)
        );
    }
}

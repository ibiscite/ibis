//! One PDF page as a PNG, drawn by the platform's page helper from a copy of
//! the file's bytes. The PDF is only read. Images are kept in a private cache,
//! keyed by the bytes' check, the page and the width.
#![allow(
    clippy::disallowed_methods,
    reason = "This module owns the page image cache. Original PDFs use the reader's bounded source reads."
)]

use super::{Ask, PdfInput, PdfReader, PdfRevision, Refusal};
use ibis_os::atomic_file::AtomicFile;
use std::fs;
use std::io::{Cursor, Read};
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
    /// Return none if the snapshot is no longer the PDF the reader verified.
    pub fn page_image(
        &self,
        path: &Path,
        expected: &PdfRevision,
        page: u32,
        width: u32,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Option<PageImage>, Refusal> {
        if self.ocr.is_none() {
            return Err(Refusal::Unavailable);
        }
        if page == 0 || page > super::MAX_PAGES {
            return Err(Refusal::Damaged);
        }
        let width = width.clamp(*PAGE_IMAGE_WIDTHS.start(), *PAGE_IMAGE_WIDTHS.end());
        let Some(bytes) = expected.verified_bytes(path, super::MAX_FILE_BYTES, cancelled.clone(), self.deadline)?
        else {
            return Ok(None);
        };
        let kept = self
            .images
            .as_ref()
            .map(|root| root.join(format!("{}-{page}-{width}.png", expected.content.as_str())));
        if let Some(image) = kept.as_deref().and_then(|kept| cached(kept, width, &*cancelled)) {
            return Ok(Some(image));
        }
        let png = self.run_raw(
            PdfInput::Snapshot(Arc::new(bytes)),
            Ask::Image { page, width },
            Instant::now(),
            &*cancelled,
        )?;
        let image = checked(png, width, &*cancelled)?;
        if let Some(kept) = kept {
            keep(&kept, &image.png);
        }
        Ok(Some(image))
    }
}

/// The helper's answer once it is a PNG of the asked width within bounds.
fn checked(png: Vec<u8>, width: u32, cancelled: &dyn Fn() -> bool) -> Result<PageImage, Refusal> {
    if png.len() > MAX_PAGE_IMAGE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let mut decoder = png::Decoder::new(Cursor::new(&png));
    decoder.set_limits(png::Limits {
        bytes: MAX_PAGE_IMAGE_BYTES,
    });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let header = decoder.read_header_info().map_err(|_| Refusal::Damaged)?;
    let height = header.height;
    if header.width != width || !(1..=width * MAX_ASPECT).contains(&height) {
        return Err(Refusal::Damaged);
    }
    let mut reader = decoder.read_info().map_err(|_| Refusal::Damaged)?;
    if reader.info().animation_control.is_some() {
        return Err(Refusal::Damaged);
    }
    // Validate the image data and end chunk without allocating a pixel canvas.
    loop {
        if cancelled() {
            return Err(Refusal::TimedOut);
        }
        if reader.next_interlaced_row().map_err(|_| Refusal::Damaged)?.is_none() {
            break;
        }
    }
    reader.finish().map_err(|_| Refusal::Damaged)?;
    Ok(PageImage { width, height, png })
}

fn cached(path: &Path, width: u32, cancelled: &dyn Fn() -> bool) -> Option<PageImage> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PAGE_IMAGE_BYTES as u64 {
        return None;
    }
    let mut png = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_PAGE_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut png)
        .ok()?;
    checked(png, width, cancelled).ok()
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

    fn png(width: u32, height: u32) -> Result<Vec<u8>, png::EncodingError> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&vec![0; (width * height) as usize])?;
        writer.finish()?;
        Ok(png)
    }

    #[test]
    fn a_page_image_is_clamped_checked_and_kept() {
        let folder = tempfile::tempdir().unwrap();
        let scratch = crate::real_path(&folder.path()).unwrap();
        let pdf = scratch.join("invented.pdf");
        fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
        let helper = scratch.join("invented-helper");
        let image = png(1600, 2070).unwrap();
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

        // Zotero has complete text. The label extractor cannot start, but
        // the validated local file can still be drawn by the page helper.
        use crate::reading::{DocumentText, PdfRead, TextState, text_of};
        let indexed = DocumentText::from_zotero("One\x0cTwo\x0cThree".into(), Some(3), Some(3));
        let (text, revision) = text_of(
            Some(indexed.clone()),
            Some((PdfRead::Attachment(Some(&reader)), &pdf)),
            Arc::new(|| false),
        );
        assert_eq!(text, TextState::Text(indexed));
        let revision = revision.unwrap();
        let drawn = reader
            .page_image(&pdf, &revision, 3, 9000, Arc::new(|| false))
            .unwrap()
            .unwrap();
        assert_eq!((drawn.width, drawn.height, &drawn.png), (1600, 2070, &image));
        assert_eq!(fs::read_dir(&images).unwrap().count(), 1);
        // A second ask is answered from the cache, without the helper.
        fs::remove_file(&helper).unwrap();
        assert_eq!(
            reader.page_image(&pdf, &revision, 3, 1600, Arc::new(|| false)),
            Ok(Some(drawn))
        );
        assert_eq!(
            reader.page_image(&pdf, &revision, 4, 1600, Arc::new(|| false)),
            Err(Refusal::Unavailable)
        );
        // The same stamp cannot authorize new bytes, even when the helper
        // is gone. The mismatch is caught before consulting the cache.
        let modified = fs::metadata(&pdf).unwrap().modified().unwrap();
        fs::write(&pdf, b"%PDF-1.7\nreplaced\n").unwrap();
        fs::File::open(&pdf).unwrap().set_modified(modified).unwrap();
        assert_eq!(
            PdfRevision::read(&pdf, Arc::new(|| false)).unwrap().stamp(),
            revision.stamp()
        );
        assert_eq!(
            reader.page_image(&pdf, &revision, 3, 1600, Arc::new(|| false)),
            Ok(None)
        );
        // Even identical bytes (a cache hit) cannot stand in for the selected file.
        fs::rename(&pdf, scratch.join("original.pdf")).unwrap();
        fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
        assert_eq!(
            reader.page_image(&pdf, &revision, 3, 1600, Arc::new(|| false)),
            Ok(None)
        );
        let small = png(800, 1).unwrap();
        assert_eq!(checked(small.clone(), 1600, &|| false), Err(Refusal::Damaged));
        assert_eq!(checked(b"not a png".to_vec(), 800, &|| false), Err(Refusal::Damaged));
        assert_eq!(checked(small[..33].to_vec(), 800, &|| false), Err(Refusal::Damaged));
        assert_eq!(checked(small, 800, &|| true), Err(Refusal::TimedOut));
        assert_eq!(
            PdfReader::new(scratch.join("unused")).page_image(&pdf, &revision, 1, 800, Arc::new(|| false)),
            Err(Refusal::Unavailable)
        );
    }
}

//! One page of a PDF attachment as a PNG, for previews. The attachment is
//! resolved as `read` resolves it; the platform's page helper draws the page.
use super::*;
use crate::request::PageImageRequest;
use ibis_sources::pdf::{DEFAULT_PAGE_IMAGE_WIDTH, PAGE_IMAGE_WIDTHS};

/// One PDF page drawn as a PNG.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageImageResult {
    pub attachment: String,
    /// The file's own page number, from 1.
    pub pdf_page: u32,
    /// The image's size in pixels.
    pub width: u32,
    pub height: u32,
    /// The PNG's bytes in base64.
    pub png_base64: String,
}

impl Engine {
    pub fn page_image(
        &self,
        request: &PageImageRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<PageImageResult>, EngineError> {
        if request.pdf_page == 0 {
            return Err(error(ErrorCode::BadInput));
        }
        let width = request
            .width
            .unwrap_or(DEFAULT_PAGE_IMAGE_WIDTH)
            .clamp(*PAGE_IMAGE_WIDTHS.start(), *PAGE_IMAGE_WIDTHS.end());
        let found = self.attachment_state(&request.attachment, false, cancel)?;
        if !found.listed.is_pdf() {
            return Err(error(ErrorCode::BadInput));
        }
        let pages = match found.text {
            TextState::Text(text) if found.current => text.total_pages,
            // A scan is drawn as any other PDF.
            TextState::Refused(Refusal::NoText | Refusal::Indexing) if found.current => None,
            TextState::Text(_) => return Err(error(ErrorCode::NotFound)),
            text => return Err(unreadable(text)),
        };
        if pages.is_some_and(|pages| request.pdf_page > pages) {
            return Err(error(ErrorCode::BadInput));
        }
        let reader = self
            .pdf
            .as_ref()
            .filter(|reader| reader.renders_pages())
            .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::PageImagesUnavailable))?;
        let path = match &found.owner {
            Owner::File(library) => file_attachment(
                library,
                &found.parent,
                &found.listed,
                self.attachment_text_outside_library,
                cancel,
            )?,
            Owner::Zotero(reading, port) => reading
                .file(
                    &mut ibis_sources::zotero_source::LocalZotero::on_port(*port),
                    found.parent.object.id(),
                    &found.listed,
                    self.attachment_text_outside_library,
                )
                .map_err(sources::zotero_error)?,
            Owner::Snapshot => None,
        }
        .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText))?;
        let cancelled = cancel.clone();
        let image = reader
            .page_image(
                &path,
                request.pdf_page,
                width,
                Arc::new(move || cancelled.is_cancelled()),
            )
            .map_err(|refusal| {
                error(if refusal == Refusal::TooLarge {
                    ErrorCode::ResourceLimit
                } else {
                    ErrorCode::SourceUnavailable
                })
            })?;
        cancel.check()?;
        let result = PageImageResult {
            attachment: request.attachment.clone(),
            pdf_page: request.pdf_page,
            width: image.width,
            height: image.height,
            png_base64: base64(&image.png),
        };
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: own_health(&found.state, &found.parent),
            value: result,
        })
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |word, (index, byte)| word | u32::from(*byte) << (16 - 8 * index));
        for index in 0..4 {
            out.push(if index <= chunk.len() {
                char::from(ALPHABET[(word >> (18 - 6 * index) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

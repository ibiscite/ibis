//! One page of a PDF attachment as a PNG, for previews. The attachment is
//! resolved as `read` resolves it; the platform's page helper draws the page.
use super::*;
use crate::request::PageImageRequest;
use base64::{Engine as _, engine::general_purpose::STANDARD};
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
        let pages = match &found.text {
            TextState::Text(text) => text.total_pages,
            // A scan is drawn as any other PDF.
            TextState::Refused(Refusal::NoText | Refusal::Indexing) => None,
            text => return Err(unreadable(text.clone())),
        };
        if !found.current {
            return Err(error(ErrorCode::NotFound));
        }
        if pages.is_some_and(|pages| request.pdf_page > pages) {
            return Err(error(ErrorCode::BadInput));
        }
        let reader = self
            .pdf
            .as_ref()
            .filter(|reader| reader.renders_pages())
            .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::PageImagesUnavailable))?;
        // Zotero's indexed words alone cannot identify a PDF.
        let unavailable = || EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText);
        let pdf = found.pdf.as_ref().ok_or_else(unavailable)?;
        let path = self.found_file(&found, cancel)?.ok_or_else(unavailable)?;
        let cancelled = cancel.clone();
        let image = reader
            .page_image(
                &path,
                pdf,
                request.pdf_page,
                width,
                Arc::new(move || cancelled.is_cancelled()),
            )
            .map_err(|refusal| match refusal {
                Refusal::TooLarge => error(ErrorCode::ResourceLimit),
                Refusal::CloudOnly => unreadable(TextState::Refused(refusal)),
                _ => error(ErrorCode::SourceUnavailable),
            })?
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        cancel.check()?;
        let result = PageImageResult {
            attachment: request.attachment.clone(),
            pdf_page: request.pdf_page,
            width: image.width,
            height: image.height,
            png_base64: STANDARD.encode(&image.png),
        };
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: own_health(&found.state, &found.parent),
            value: result,
        })
    }
}

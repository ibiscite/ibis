//! Only a library reader's eligible attachments can enter the PDF queue.
//! The receipts never carry the file paths.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IndexReceipt {
    pub queued: usize,
    pub already_queued_or_indexed: usize,
    pub unavailable: usize,
    pub progress: IndexProgress,
}

impl Engine {
    pub fn index_pdfs(&self, request: &OutlineRequest, cancel: &Cancellation) -> Result<IndexReceipt, EngineError> {
        let index = self
            .pdf
            .as_ref()
            .and_then(PdfReader::index)
            .ok_or(ErrorCode::SourceUnavailable)?;
        let state = self.state()?;
        let parent = select(state.index.snapshot(), &state.libraries, &request.item)?;
        let owner = self.owner(&state, parent)?;
        let mut receipt = IndexReceipt {
            queued: 0,
            already_queued_or_indexed: 0,
            unavailable: 0,
            progress: IndexProgress::default(),
        };
        for attachment in self.listed(&state, &owner, parent)? {
            cancel.check()?;
            if attachment.link_only || !attachment.is_pdf() {
                continue;
            }
            let path = match &owner {
                Owner::File(library) => file_attachment(
                    library,
                    parent,
                    &attachment,
                    self.attachment_text_outside_library,
                    cancel,
                ),
                Owner::Zotero(reading, port) => reading
                    .file(
                        &mut ibis_sources::zotero_source::LocalZotero::on_port(*port),
                        parent.object.id(),
                        &attachment,
                        self.attachment_text_outside_library,
                    )
                    .map_err(sources::zotero_error),
                Owner::Snapshot => Ok(None),
            };
            let outcome = path.ok().flatten().map(|path| {
                let cancel = cancel.clone();
                index.enqueue(&path, Arc::new(move || cancel.is_cancelled()))
            });
            match outcome {
                Some(Ok(true)) => receipt.queued += 1,
                Some(Ok(false)) => receipt.already_queued_or_indexed += 1,
                _ => receipt.unavailable += 1,
            }
        }
        cancel.check()?;
        receipt.progress = index.progress();
        Ok(receipt)
    }

    pub fn pdf_index_status(&self) -> IndexProgress {
        self.pdf
            .as_ref()
            .and_then(PdfReader::index)
            .map_or_else(IndexProgress::default, |index| index.progress())
    }
}

pub(crate) fn index_answer(
    engine: &Engine,
    request: OutlineRequest,
    cancel: &Cancellation,
) -> Result<DispatchResult<IndexReceipt>, EngineError> {
    let data = engine.index_pdfs(&request, cancel)?;
    let text = crate::catalogue::text(
        "pdf-index-queued",
        None,
        &[
            ("queued", &data.queued.to_string()),
            ("known", &data.already_queued_or_indexed.to_string()),
            ("unavailable", &data.unavailable.to_string()),
        ],
    );
    DispatchResult {
        data,
        text,
        exit_code: ExitCode::Ok,
        source_findings: false,
    }
    .bounded()
}

pub(crate) fn index_status_answer(
    engine: &Engine,
    _: crate::request::OutputsRequest,
    _: &Cancellation,
) -> Result<DispatchResult<IndexProgress>, EngineError> {
    let data = engine.pdf_index_status();
    let text = Some(index_progress_text(&data, Language::default()));
    DispatchResult {
        data,
        text,
        exit_code: ExitCode::Ok,
        source_findings: false,
    }
    .bounded()
}

pub(crate) fn index_progress_text(progress: &IndexProgress, language: Language) -> String {
    let summary = crate::catalogue::text_in(
        language,
        "pdf-index-status",
        None,
        &[
            ("waiting", &progress.waiting.to_string()),
            ("ready", &progress.ready.to_string()),
            ("failed", &progress.failed.to_string()),
        ],
    )
    .unwrap_or_default();
    match progress.ocr_page.zip(progress.ocr_pages) {
        Some((page, total)) => format!(
            "{summary}\n{}",
            crate::catalogue::text_in(
                language,
                "pdf-index-ocr",
                None,
                &[("page", &page.to_string()), ("total", &total.to_string())]
            )
            .unwrap_or_default()
        ),
        None => summary,
    }
}

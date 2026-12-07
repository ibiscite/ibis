//! Exact-page bytes for the native reader. The public RPC method table has no byte method.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReaderPageRequest {
    pub attachment: String,
    pub generation: Fingerprint,
    pub load: u64,
    pub page: u32,
}

#[derive(Serialize)]
pub struct ReaderPage {
    pub generation: Fingerprint,
    pub load: u64,
    pub page: u32,
    pub total_pages: u32,
    pub cite_page: Option<String>,
    pub byte_count: usize,
}

type ReaderDocument = (LibraryId, DocumentText, Vec<u8>, Option<String>);

impl Engine {
    /// The current library generation for the native reader.
    pub fn reader_generation(&self, library: &LibraryId) -> Result<Fingerprint, EngineError> {
        library_revision(&*self.state()?, library)
    }

    /// Bind the reader's matches to the same immutable bytes the extractor saw.
    pub fn reader_matches(
        &self,
        attachment: &str,
        generation: &Fingerprint,
        query: &str,
        cancel: &Cancellation,
    ) -> Result<FindInResult, EngineError> {
        let query = passage_query(query)?;
        let (library, text, bytes, citekey) = self.reader_document(attachment, generation, cancel)?;
        let attachment = reader_attachment_id(attachment, &bytes);
        let (passages, complete) = find_passages(&text, &query, cancel)?;
        let result = FindInResult {
            attachment,
            citekey,
            passages,
            complete,
            pages_known: true,
        };
        ensure_budget(&result)?;
        self.check_reader_generation(&library, generation, cancel)?;
        Ok(result)
    }

    /// Resolve one explicit file-backed page without publishing its path.
    pub fn reader_page(
        &self,
        request: &ReaderPageRequest,
        cancel: &Cancellation,
    ) -> Result<(ReaderPage, Vec<u8>), EngineError> {
        cancel.check()?;
        if request.load > (1 << 53) - 1 || request.page == 0 {
            return Err(error(ErrorCode::BadInput));
        }
        let (attachment, _) = request
            .attachment
            .rsplit_once('.')
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        let (library, text, bytes, _) = self.reader_document(attachment, &request.generation, cancel)?;
        if reader_attachment_id(attachment, &bytes) != request.attachment {
            return Err(error(ErrorCode::NotFound));
        }
        self.check_reader_generation(&library, &request.generation, cancel)?;
        let total_pages = text.total_pages.ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
        if request.page > total_pages {
            return Err(error(ErrorCode::BadInput));
        }
        Ok((
            ReaderPage {
                generation: request.generation.clone(),
                load: request.load,
                page: request.page,
                total_pages,
                cite_page: text.cite_page(request.page),
                byte_count: bytes.len(),
            },
            bytes,
        ))
    }

    fn check_reader_generation(
        &self,
        library: &LibraryId,
        generation: &Fingerprint,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        cancel.check()?;
        if self.reader_generation(library)? != *generation {
            return Err(error(ErrorCode::NotFound));
        }
        Ok(())
    }

    fn reader_document(
        &self,
        id: &str,
        generation: &Fingerprint,
        cancel: &Cancellation,
    ) -> Result<ReaderDocument, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let (parent, check) = parse_id(&state, id)?;
        let library = &parent.object.id().library;
        let revision = library_revision(&state, library)?;
        if &revision != generation {
            return Err(error(ErrorCode::NotFound));
        }
        let slot = check
            .split_once('.')
            .map(|(slot, _)| slot)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        let owner = self.owner(&state, &parent)?;
        let Owner::File(ref source) = owner else {
            return Err(error(ErrorCode::SourceUnavailable));
        };
        let attachment = self
            .listed(&state, &owner, &parent)?
            .into_iter()
            .find(|attachment| {
                attachment.is_pdf() && !attachment.link_only && attachment_slot(&parent, attachment, &revision) == slot
            })
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        let path =
            file_attachment(source, &parent, &attachment, false, cancel)?.ok_or_else(|| error(ErrorCode::NotFound))?;
        let reader = self.pdf.as_ref().ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
        let cancellation = cancel.clone();
        let snapshot = reader.read_snapshot(&path, Arc::new(move || cancellation.is_cancelled()));
        cancel.check()?;
        let (document, bytes) = snapshot.map_err(|refusal| {
            error(if refusal == Refusal::TooLarge {
                ErrorCode::ResourceLimit
            } else {
                ErrorCode::SourceUnavailable
            })
        })?;
        let mut text = DocumentText::from_pdf(document);
        restrict_printed_pages(&parent, &mut text);
        let content = TextState::Text(text);
        if attachment_id(&parent, &attachment, &revision, Some(&content)) != id {
            return Err(error(ErrorCode::NotFound));
        }
        let TextState::Text(text) = content else { unreachable!() };
        Ok((library.clone(), text, bytes, passage_key(&state, &parent)))
    }
}

fn reader_attachment_id(attachment: &str, bytes: &[u8]) -> String {
    let content = Fingerprint::of_bytes(bytes);
    let bound = Fingerprint::of_bytes(format!("{attachment}{}", content.as_str()).as_bytes());
    format!("{attachment}.{}", bound.as_str())
}

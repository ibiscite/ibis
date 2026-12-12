//! Reading a reference's attachments (decision 0055): what they are, a few of
//! their pages, and short passages that hold some words.
//!
//! Text comes from the source, held in memory for one call; nothing is written.
//! Zotero's index gives it where it has one; a PDF is otherwise read by the
//! extractor's child process, an `ibis` executable this engine was given, and
//! without one PDFs stay unread. An attachment id names one attachment of one
//! reference while its library's content, attachment, index and PDF stay
//! unchanged, so rereading an unchanged library keeps it; it never holds a
//! path or file URL. A page number is the file's
//! own page, and only when its
//! breaks were verified; `cite_page` comes only from the PDF's `/PageLabels`,
//! never from the file's page number.
use super::*;
use crate::request::{FindInRequest, OutlineRequest, ReadRequest};
use ibis_sources::pdf::{PdfReader, Refusal};
use ibis_sources::reading::{Body, DocumentText, SourceAttachment, TextState};
use unicode_normalization::UnicodeNormalization;

impl Engine {
    /// A kept folder reference whose attachment is the exact dropped file.
    pub(crate) fn kept_pdf(
        &self,
        pdf: &std::path::Path,
        cancel: &Cancellation,
    ) -> Result<Option<ibis_core::contract::Record>, EngineError> {
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let mut matched = None;
        for library in state
            .libraries
            .values()
            .filter(|library| library.kind == LibraryKind::Folder)
        {
            cancel.check()?;
            let Some(path) = self.file_path(&library.id)? else {
                continue;
            };
            let parent = path.parent().map(std::path::Path::to_path_buf);
            if !ibis_sources::inspect_io(move || parent.and_then(|parent| parent.canonicalize().ok()))
                .flatten()
                .is_some_and(|parent| pdf.starts_with(parent))
            {
                continue;
            }
            let records: Vec<_> = snapshot
                .objects()
                .iter()
                .filter_map(|object| match &object.object {
                    LibraryObject::Record(record) if record.id.library == library.id => {
                        Some((record, &object.fingerprints.full))
                    }
                    _ => None,
                })
                .collect();
            let parents: Vec<_> = records.iter().map(|(record, stamp)| (&record.id, *stamp)).collect();
            let Ok(attachments) =
                ibis_sources::attachment_files(&path, &parents, self.outside_library(), &|| cancel.is_cancelled())
            else {
                continue;
            };
            for ((record, _), attachments) in records.into_iter().zip(attachments) {
                if attachments
                    .into_iter()
                    .any(|(_, path)| path.is_ok_and(|path| path.as_deref() == Some(pdf)))
                {
                    if matched.is_some() {
                        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
                    }
                    matched = Some(record.clone());
                }
            }
        }
        cancel.check()?;
        Ok(matched)
    }
}

mod preview;
mod reader;
pub use reader::{ReaderPage, ReaderPageRequest};
mod quote;
pub use quote::QuoteResult;
mod image;
pub use image::PageImageResult;
mod file;
pub use file::AttachmentFile;
mod highlights;
pub use highlights::{HighlightEntry, HighlightKind, HighlightsResult, MAX_HIGHLIGHTS};
mod index;
pub(crate) use index::{IndexReceipt, index_answer, index_progress_text, index_status_answer};

/// Pages one `read` returns at most.
pub const MAX_READ_PAGES: u32 = 5;
/// Bytes of text one `read` returns at most.
pub const MAX_READ_BYTES: usize = 32 * 1024;
/// Passages one `find` returns at most.
pub const MAX_PASSAGES: usize = 10;
/// Characters in one passage, about.
pub const PASSAGE_CHARS: usize = 400;
const MAX_QUERY_CHARS: usize = 200;
const ID_MARK: &str = "att:";
const SLOT_LENGTH: usize = 16;

/// A reference's attachments, in its library's order.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OutlineResult {
    pub attachments: Vec<AttachmentOutline>,
}

/// One attachment, without its text.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AttachmentOutline {
    /// Pass to `read`, `find` or `quote` while the library's content, attachment
    /// revision and indexed text remain unchanged.
    pub id: String,
    /// The attachment's title as safe bibliographic text, omitting private locations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    pub text: TextAvailability,
    /// Pages the file has, as its source recorded them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    /// Pages that have text, from the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages_with_text: Option<u32>,
    /// The text's page breaks were verified, so each page has its number.
    pub pages_known: bool,
    /// Printed page labels are known, so pages have a `cite_page`.
    pub cite_pages_known: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextAvailability {
    /// Its text can be read.
    Available,
    /// The library holds no text for it: Zotero has not indexed it.
    NotIndexed,
    /// A link, with no file.
    NoFile,
    /// A file Ibis does not read: not a PDF, or a PDF where no PDF reader runs
    /// (only `ibis` reads PDFs, never the desktop app).
    NotYet,
    /// Text larger than Ibis reads at once, or a PDF over 256 MiB or 10,000
    /// pages or needing more than 2 GiB of memory to read.
    TooLarge,
    /// No file is where the library says it is.
    Missing,
    /// Not a plain file on this computer: a link, a network or online-only
    /// file, or one Ibis may not open.
    NotLocal,
    /// A cloud placeholder (iCloud, OneDrive, Dropbox) whose bytes are not
    /// on this computer yet.
    CloudOnly,
    /// Zotero lists the file but has not downloaded it to this computer, as
    /// it does with "download files as needed".
    NotDownloaded,
    /// The file is not a PDF.
    NotPdf,
    /// The PDF is damaged or could not be parsed.
    Damaged,
    /// The PDF needs a password to open.
    Locked,
    /// The PDF has no searchable text.
    NoText,
    Indexing,
    /// Reading the PDF took longer than ten seconds.
    TimedOut,
    /// The file is outside the library's folders, and Settings does not
    /// allow reading files there.
    OutsideLibrary,
}

impl From<Refusal> for TextAvailability {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Missing => Self::Missing,
            Refusal::NotLocal => Self::NotLocal,
            Refusal::CloudOnly => Self::CloudOnly,
            Refusal::NotPdf => Self::NotPdf,
            Refusal::TooLarge => Self::TooLarge,
            Refusal::Damaged => Self::Damaged,
            Refusal::Locked => Self::Locked,
            Refusal::NoText => Self::NoText,
            Refusal::Indexing => Self::Indexing,
            Refusal::TimedOut => Self::TimedOut,
            Refusal::Unavailable => Self::NotYet,
        }
    }
}

/// Some of an attachment's text, page by page.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReadResult {
    pub attachment: String,
    pub pages: Vec<PageText>,
    pub pages_known: bool,
    /// The arguments for the next `read`, while text remains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<ReadNext>,
}

/// One page's text, or the text read when pages are not known.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageText {
    /// The file's own page number, from 1; null when pages are not known.
    pub pdf_page: Option<u32>,
    /// The printed page to cite, only from verified labels; null otherwise.
    pub cite_page: Option<String>,
    pub text: String,
    /// The page holds more than one read returns; `next` goes on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadNext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

/// Passages that hold the words, in the order they appear.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FindInResult {
    pub attachment: String,
    /// The parent reference's unique citation key, when the library provides one.
    pub citekey: Option<String>,
    pub passages: Vec<Passage>,
    /// False when more passages hold the words than one answer gives.
    pub complete: bool,
    pub pages_known: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Passage {
    /// The file's own page number, from 1; null when pages are not known.
    pub pdf_page: Option<u32>,
    /// The zero-based page index in the PDF; null when pages are not known.
    pub pdf_page_index: Option<u32>,
    /// The printed page to cite, only from verified labels; null otherwise.
    pub cite_page: Option<String>,
    /// About 400 characters around the words, on one line.
    pub text: String,
    /// The words that matched, normalized for quoting, without the surrounding text.
    pub quote: String,
}

/// Where a reference's attachments come from.
pub(super) enum Owner {
    Zotero(ibis_sources::zotero_source::ZoteroReading, u16),
    /// A library file, whose attachments are found from its folder.
    File(std::path::PathBuf),
    Snapshot,
}

impl Engine {
    /// The file page, from 1, that printed page `printed` is on in the PDF the
    /// person opens from `item`: from the PDF's own page labels, or, when it
    /// has none, from the offset `places` learned while it was previewed.
    /// `None` when neither knows; the caller then opens the typed number.
    pub(crate) fn printed_page(
        &self,
        item: &ItemRef,
        printed: &str,
        places: Option<&crate::picker::PdfPlaces>,
        cancel: &Cancellation,
    ) -> Option<std::num::NonZeroU32> {
        let printed = printed.trim();
        let path = self
            .reference_pdf_paths(item, crate::service::Reach::Open, cancel)
            .ok()?
            .into_iter()
            .next()?;
        let reader = self.pdf.as_ref()?;
        let labels = {
            let cancel = cancel.clone();
            reader
                .read(&path, true, Arc::new(move || cancel.is_cancelled()))
                .ok()
                .and_then(|document| document.labels)
                .filter(|labels| labels.iter().any(Option::is_some))
        };
        let page = match labels {
            Some(labels) => {
                let index = labels.iter().position(|label| {
                    label
                        .as_deref()
                        .is_some_and(|label| label.trim().eq_ignore_ascii_case(printed))
                })?;
                i64::try_from(index).ok()? + 1
            }
            None => {
                // The offset belongs to the PDF a preview showed, so only that file uses it.
                let shown = self.reference_pdf_files(item, cancel).ok()?.into_iter().next()?;
                if ibis_sources::openable_file(&shown.path).as_deref() != Some(path.as_path()) {
                    return None;
                }
                let offset = places?
                    .place(&crate::picker::pdf_places::key(item, &shown.key), false)
                    .offset?;
                i64::from(printed.parse::<u32>().ok()?) - i64::from(offset)
            }
        };
        std::num::NonZeroU32::new(u32::try_from(page).ok()?)
    }

    /// The native picker may display the first local PDF authorized for Quick Look.
    /// Bind quotation and labels to that exact child, including when there are several.
    pub(crate) fn picker_pdf(
        &self,
        item: &ItemRef,
        cancel: &Cancellation,
    ) -> Option<ibis_core::contract::picker::PickerPeekPdf> {
        let pdf = self.reference_pdf_files(item, cancel).ok()?.into_iter().next()?;
        let uri = url::Url::from_file_path(pdf.path).ok()?.into();
        let mut view = ibis_core::contract::picker::PickerPeekPdf {
            uri,
            attachment: None,
            page_labels: None,
            quote_style: None,
            // The connection fills in the page and offset it keeps for this key.
            place: Some(ibis_core::contract::picker::PickerPdfPlace {
                key: crate::picker::pdf_places::key(item, &pdf.key),
                page: None,
                offset: None,
            }),
            zotero_attachment: None,
        };
        let mut zotero = None;
        let verified = (|| {
            let state = self.state().ok()?;
            let parent = state.index.snapshot().get(item)?;
            let owner = self.owner(&state, parent).ok()?;
            let listed = self
                .listed(&state, &owner, parent)
                .ok()?
                .into_iter()
                .find(|child| child.key == pdf.key)?;
            // A Zotero reference's own PDF, as `zotero_link` opens it, whether or not its text reads.
            let in_zotero = state
                .libraries
                .get(&item.library)
                .is_some_and(|info| info.zotero.is_some())
                && matches!(parent.object, LibraryObject::Record(_))
                && !listed.link_only
                && listed.media_type.eq_ignore_ascii_case("application/pdf");
            zotero = in_zotero.then(|| listed.key.clone());
            let revision = library_revision(&state, &item.library).ok()?;
            let text = self.text(&owner, parent, &listed, cancel).ok()?;
            let id = attachment_id(parent, &listed, &revision, Some(&text));
            if let TextState::Text(text) = text
                && revision == self.reader_generation(&item.library).ok()?
            {
                Some((id, text.cite_pages))
            } else {
                None
            }
        })();
        if let Some((id, labels)) = verified {
            view.attachment = Some(id);
            view.page_labels = labels;
        }
        view.zotero_attachment = zotero;
        (!cancel.is_cancelled()).then_some(view)
    }

    pub fn zotero_link(
        &self,
        request: &ZoteroLinkRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ZoteroLinkResult>, EngineError> {
        self.zotero_link_choosing(request, false, cancel)
    }

    /// [`Self::zotero_link`]; with `first`, a reference with several PDFs
    /// opens its first, as a double-click in Zotero opens one of them.
    pub(crate) fn zotero_link_choosing(
        &self,
        request: &ZoteroLinkRequest,
        first: bool,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ZoteroLinkResult>, EngineError> {
        use ibis_sources::zotero_local::open::{item_uri, pdf_uri};
        cancel.check()?;
        let state = self.state()?;
        let parent = select(state.index.snapshot(), &state.libraries, &request.item)?;
        let id = parent.object.id();
        let library = state
            .libraries
            .get(&id.library)
            .filter(|_| matches!(parent.object, LibraryObject::Record(_)))
            .and_then(|info| info.zotero)
            .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::ZoteroReferenceNeeded))?;
        let uri = match &request.target {
            ZoteroLinkTarget::Reveal {} => item_uri(library, &id.key),
            ZoteroLinkTarget::Pdf { attachment, page } => {
                let owner = self.owner(&state, parent)?;
                let found = self.listed(&state, &owner, parent)?;
                let mut pdfs = found.iter().filter(|pdf| {
                    !pdf.link_only
                        && pdf.media_type.eq_ignore_ascii_case("application/pdf")
                        && attachment.as_ref().is_none_or(|key| pdf.key == *key)
                });
                let pdf = pdfs
                    .next()
                    .ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::ZoteroPdfMissing))?;
                if !first && pdfs.next().is_some() {
                    return Err(EngineError::because(
                        ErrorCode::BadInput,
                        ErrorReason::ZoteroPdfChoiceNeeded,
                    ));
                }
                pdf_uri(library, &pdf.key, *page)
            }
        }
        .ok_or_else(|| error(ErrorCode::NotFound))?;
        cancel.check()?;
        Ok(health::Checked {
            source_health: consulted(&state, &request.item, &id.library),
            value: ZoteroLinkResult { uri },
        })
    }

    /// The attachments of one reference, and whether their text can be read.
    pub fn outline(
        &self,
        request: &OutlineRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<OutlineResult>, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let parent = select(state.index.snapshot(), &state.libraries, &request.item)?.clone();
        if !matches!(parent.object, LibraryObject::Record(_)) {
            return Err(error(ErrorCode::NotFound));
        }
        let owner = self.owner(&state, &parent)?;
        let library = &parent.object.id().library;
        let revision = library_revision(&state, library)?;
        let mut attachments = Vec::new();
        for attachment in self.listed(&state, &owner, &parent)? {
            cancel.check()?;
            // One text too large to read, or one file outside the library's
            // folders, leaves the others to list.
            let mut outside = false;
            let text = match self.text(&owner, &parent, &attachment, cancel) {
                Err(failure) if failure.code == ErrorCode::ResourceLimit => None,
                Err(failure) if failure.reason == Some(ErrorReason::AttachmentOutsideLibrary) => {
                    outside = true;
                    None
                }
                text => Some(text?),
            };
            let cite_pages_known = matches!(&text, Some(TextState::Text(text)) if text.cite_pages.is_some());
            let id = attachment_id(&parent, &attachment, &revision, text.as_ref());
            let (availability, pages, pages_with_text, pages_known) = match &text {
                None if outside => (TextAvailability::OutsideLibrary, None, None, false),
                None => (TextAvailability::TooLarge, None, None, false),
                Some(TextState::Text(text)) => (
                    TextAvailability::Available,
                    text.total_pages,
                    match &text.body {
                        Body::Pages(pages) => u32::try_from(pages.len()).ok(),
                        Body::Whole(_) => text.indexed_pages,
                    },
                    matches!(text.body, Body::Pages(_)),
                ),
                Some(TextState::NotIndexed) => (TextAvailability::NotIndexed, None, None, false),
                Some(TextState::NoFile) => (TextAvailability::NoFile, None, None, false),
                Some(TextState::NotYet) => (TextAvailability::NotYet, None, None, false),
                // Zotero syncing "as needed" lists files it has yet to download.
                Some(TextState::Refused(Refusal::Missing)) if matches!(owner, Owner::Zotero(..)) => {
                    (TextAvailability::NotDownloaded, None, None, false)
                }
                Some(TextState::Refused(refusal)) => ((*refusal).into(), None, None, false),
            };
            let title = attachment_title(&attachment.title);
            attachments.push(AttachmentOutline {
                id,
                title,
                media_type: ibis_core::model::is_media_type(&attachment.media_type).then_some(attachment.media_type),
                text: availability,
                pages,
                pages_with_text,
                pages_known,
                cite_pages_known,
            });
        }
        let result = OutlineResult { attachments };
        cancel.check()?;
        // A republish of the same content keeps every id this outline gave.
        if revision != library_revision(&*self.state()?, library)? {
            return Err(error(ErrorCode::NotFound));
        }
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: consulted(&state, &request.item, &parent.object.id().library),
            value: result,
        })
    }

    /// At most five pages or 32 KiB of an attachment's text.
    pub fn read_attachment(
        &self,
        request: &ReadRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ReadResult>, EngineError> {
        let (state, parent, text) = self.attachment_text(&request.attachment, false, cancel)?;
        let (pages, next) = read_pages(&text, request)?;
        let result = ReadResult {
            attachment: request.attachment.clone(),
            pages_known: matches!(text.body, Body::Pages(_)),
            pages,
            next,
        };
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: own_health(&state, &parent),
            value: result,
        })
    }

    /// At most ten short passages of an attachment that hold `query`.
    pub fn find_in(
        &self,
        request: &FindInRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<FindInResult>, EngineError> {
        let query = passage_query(&request.query)?;
        let (state, parent, text) = self.attachment_text(&request.attachment, false, cancel)?;
        let (passages, complete) = find_passages(&text, &query, cancel)?;
        let result = FindInResult {
            attachment: request.attachment.clone(),
            citekey: passage_key(&state, &parent),
            passages,
            complete,
            pages_known: matches!(text.body, Body::Pages(_)),
        };
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: own_health(&state, &parent),
            value: result,
        })
    }

    /// Where a manuscript's quotation of `parent` is in its attachments' text.
    pub(super) fn find_quote(
        &self,
        parent: &SnapshotObject,
        quote: &str,
        cancel: &Cancellation,
    ) -> Result<QuoteFound, EngineError> {
        let state = self.state()?;
        let owner = self.owner(&state, parent)?;
        let mut read = false;
        let mut pages = Vec::new();
        for listed in self.listed(&state, &owner, parent)? {
            cancel.check()?;
            let text = match self.text(&owner, parent, &listed, cancel) {
                Err(failure) if failure.code == ErrorCode::ResourceLimit => continue,
                text => text?,
            };
            if let TextState::Text(text) = text {
                read = true;
                pages.extend(quote_pages(&text, quote, cancel)?);
            }
        }
        Ok(match (read, pages.is_empty()) {
            (false, _) => QuoteFound::Unread,
            (true, true) => QuoteFound::NotFound,
            (true, false) => QuoteFound::Found(pages),
        })
    }

    /// The library of the reference an attachment id belongs to.
    pub fn attachment_library(&self, attachment: &str) -> Result<LibraryId, EngineError> {
        let state = self.state()?;
        let (parent, _) = parse_id(&state, attachment)?;
        Ok(parent.object.id().library.clone())
    }

    /// Whether the person let AI apps read `library`'s attachment text.
    pub fn attachment_text_allowed(
        &self,
        settings: &crate::settings::Settings,
        app: Option<&str>,
        library: &LibraryId,
    ) -> Result<bool, EngineError> {
        let state = self.state()?;
        Ok(state
            .libraries
            .get(library)
            .is_some_and(|info| info.capabilities.contains(&SourceCapability::AttachmentText))
            && crate::settings::agent_access::attachment(settings, app, library).grant
                != ibis_core::contract::settings::SettingsAttachmentGrant::Off)
    }

    pub(super) fn owner(&self, state: &State, parent: &SnapshotObject) -> Result<Owner, EngineError> {
        let kind = state
            .libraries
            .get(&parent.object.id().library)
            .map(|info| info.kind)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        Ok(match kind {
            LibraryKind::Zotero => {
                let (reading, port) = self.zotero_reading()?;
                Owner::Zotero(reading, port)
            }
            LibraryKind::File | LibraryKind::Folder => match self.file_path(&parent.object.id().library)? {
                Some(path) => Owner::File(path),
                None => Owner::Snapshot,
            },
            // Adapters hand Ibis records only.
            // A zotero.org copy holds records only; its files stay with Zotero.
            LibraryKind::Snapshot | LibraryKind::Adapter | LibraryKind::Endnote | LibraryKind::ZoteroWeb => {
                Owner::Snapshot
            }
        })
    }

    pub(super) fn listed(
        &self,
        state: &State,
        owner: &Owner,
        parent: &SnapshotObject,
    ) -> Result<Vec<SourceAttachment>, EngineError> {
        let id = parent.object.id();
        let found = match owner {
            Owner::Zotero(reading, port) => reading
                .attachments(&mut ibis_sources::zotero_source::LocalZotero::on_port(*port), id)
                .map_err(sources::zotero_error)?,
            Owner::File(_) | Owner::Snapshot => state
                .index
                .snapshot()
                .objects()
                .iter()
                .filter_map(|item| match &item.object {
                    LibraryObject::Attachment(attachment) if attachment.parent.as_ref() == Some(id) => {
                        Some(SourceAttachment::new(
                            attachment.id.key.clone(),
                            item.fingerprints.full.clone(),
                            attachment.title.clone(),
                            attachment.media_type.clone(),
                            attachment.availability == Availability::Online,
                        ))
                    }
                    _ => None,
                })
                .take(ibis_sources::reading::MAX_ATTACHMENTS)
                .collect(),
        };
        Ok(found)
    }

    fn text(
        &self,
        owner: &Owner,
        parent: &SnapshotObject,
        attachment: &SourceAttachment,
        cancel: &Cancellation,
    ) -> Result<TextState, EngineError> {
        let mut text = match owner {
            Owner::Zotero(reading, port) => reading
                .text(
                    &mut ibis_sources::zotero_source::LocalZotero::on_port(*port),
                    parent.object.id(),
                    attachment,
                    self.pdf.as_ref(),
                    self.outside_library(),
                    {
                        let cancel = cancel.clone();
                        Arc::new(move || cancel.is_cancelled())
                    },
                )
                .map_err(sources::zotero_error),
            _ if attachment.link_only => Ok(TextState::NoFile),
            Owner::File(library) => match self.pdf.as_ref().filter(|_| attachment.is_pdf()) {
                Some(reader) => file_text(reader, library, parent, attachment, self.outside_library(), cancel),
                None => match ReadableKind::of(&attachment.media_type) {
                    Some(kind) => self.other_file_text(kind, library, parent, attachment, cancel),
                    None => Ok(TextState::NotYet),
                },
            },
            Owner::Snapshot => Ok(TextState::NotYet),
        }?;
        if let TextState::Text(text) = &mut text {
            restrict_printed_pages(parent, text);
        }
        Ok(text)
    }

    /// The text of the attachment an id names, refused when there is none.
    fn attachment_text(
        &self,
        attachment: &str,
        pdf_only: bool,
        cancel: &Cancellation,
    ) -> Result<(Arc<State>, SnapshotObject, DocumentText), EngineError> {
        let found = self.attachment_state(attachment, pdf_only, cancel)?;
        match found.text {
            TextState::Text(text) if found.current => {
                cancel.check()?;
                Ok((found.state, found.parent, text))
            }
            // Other text than the outline saw, such as a replaced PDF.
            TextState::Text(_) => Err(error(ErrorCode::NotFound)),
            text => Err(unreadable(text)),
        }
    }

    /// The attachment an id names and its text as read now.
    fn attachment_state(
        &self,
        attachment: &str,
        pdf_only: bool,
        cancel: &Cancellation,
    ) -> Result<FoundAttachment, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let (parent, check) = parse_id(&state, attachment)?;
        let library = &parent.object.id().library;
        let revision = library_revision(&state, library)?;
        let (slot, _) = check.split_once('.').ok_or_else(|| error(ErrorCode::NotFound))?;
        let owner = self.owner(&state, &parent)?;
        let listed = self
            .listed(&state, &owner, &parent)?
            .into_iter()
            .find(|listed| attachment_slot(&parent, listed, &revision) == slot)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        if pdf_only && !listed.is_pdf() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::QuoteNeedsPdf));
        }
        cancel.check()?;
        let text = self.text(&owner, &parent, &listed, cancel)?;
        // The library changed while this read ran: the id is stale.
        if revision != library_revision(&*self.state()?, library)? {
            return Err(error(ErrorCode::NotFound));
        }
        let current = attachment_id(&parent, &listed, &revision, Some(&text)) == attachment;
        Ok(FoundAttachment {
            state,
            parent,
            owner,
            listed,
            text,
            current,
        })
    }
}

impl Engine {
    /// Where the attachment `found` names is, under the same rules as its text.
    pub(super) fn found_file(
        &self,
        found: &FoundAttachment,
        cancel: &Cancellation,
    ) -> Result<Option<std::path::PathBuf>, EngineError> {
        let files = self.attachment_resolver(&found.owner, &found.parent, Reach::Read, cancel)?;
        files(&found.listed)
    }

    // Resolve one or more listed files against one read of the library. Keep
    // refusals per attachment so an inaccessible sibling cannot hide a PDF.
    fn attachment_resolver<'a>(
        &self,
        owner: &'a Owner,
        parent: &'a SnapshotObject,
        reach: Reach,
        cancel: &Cancellation,
    ) -> Result<impl Fn(&SourceAttachment) -> Result<Option<std::path::PathBuf>, EngineError> + 'a, EngineError> {
        let outside = reach == Reach::Open || self.outside_library();
        let mut locations = std::collections::HashMap::new();
        if let Owner::File(library) = owner {
            let parents = [(parent.object.id(), &parent.fingerprints.full)];
            for (key, path) in ibis_sources::attachment_files(library, &parents, outside, &|| cancel.is_cancelled())
                .map_err(attachment_error)?
                .into_iter()
                .flatten()
            {
                locations.insert(key, path.map_err(attachment_error));
            }
        }
        Ok(move |listed: &SourceAttachment| {
            if listed.link_only {
                return Ok(None);
            }
            match owner {
                Owner::File(_) => locations.get(&listed.key).cloned().unwrap_or(Ok(None)),
                Owner::Zotero(reading, port) => reading
                    .file(
                        &mut ibis_sources::zotero_source::LocalZotero::on_port(*port),
                        parent.object.id(),
                        listed,
                        outside,
                    )
                    .map_err(sources::zotero_error),
                Owner::Snapshot => Ok(None),
            }
        })
    }

    /// Whether this engine can draw PDF pages as images.
    pub fn renders_pages(&self) -> bool {
        self.pdf.as_ref().is_some_and(PdfReader::renders_pages)
    }
}

/// An attachment an id names, and whether the id still binds its text.
pub(super) struct FoundAttachment {
    state: Arc<State>,
    parent: SnapshotObject,
    owner: Owner,
    listed: SourceAttachment,
    text: TextState,
    current: bool,
}

/// Why an attachment's text cannot be given. A file that cannot be read now
/// says so, even under an id given while it could: a timeout is not a stale id.
fn unreadable(text: TextState) -> EngineError {
    match text {
        TextState::Refused(Refusal::NoText) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoPdfText)
        }
        TextState::Refused(Refusal::Indexing) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::PdfIndexing)
        }
        TextState::Refused(Refusal::CloudOnly) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineOnlyFile)
        }
        _ => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText),
    }
}

fn passage_key(state: &State, parent: &SnapshotObject) -> Option<String> {
    let record = parent.object.as_record()?;
    let key = record.citation_key().ok()??;
    state.index.snapshot().unique_key_owner(key)?;
    Some(key.to_owned())
}

fn passage_query(query: &str) -> Result<String, EngineError> {
    let folded = fold(&quote::normalize(query)).0;
    if folded.trim().is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(error(ErrorCode::BadInput));
    }
    Ok(folded)
}

fn restrict_printed_pages(parent: &SnapshotObject, text: &mut DocumentText) {
    if let LibraryObject::Record(record) = &parent.object
        && let Some(pages) = record.csl.get("page")
        && !pages.as_str().is_some_and(|pages| pages.trim().is_empty())
    {
        // All three methods see the same filtered labels. Unconfirmed or
        // unrecognized ranges cannot authorize a citation (0036).
        text.cite_pages = text.cite_pages.take().and_then(|mut labels| {
            for label in &mut labels {
                if label
                    .as_ref()
                    .is_some_and(|label| !label_in_reference_pages(label, pages))
                {
                    *label = None;
                }
            }
            labels.iter().any(Option::is_some).then_some(labels)
        });
    }
}

/// Only prove membership: exact labels or fully written decimal ranges.
/// Abbreviated, Roman or prefixed ranges stay unknown pending confirmation.
fn label_in_reference_pages(label: &str, pages: &Value) -> bool {
    if let Some(page) = pages.as_u64() {
        return label.parse::<u64>() == Ok(page);
    }
    let Some(pages) = pages.as_str().filter(|pages| pages.len() <= 1024) else {
        return false;
    };
    pages.split(',').any(|range| {
        let range = range.trim();
        if range == label {
            return true;
        }
        let range = range.replace("--", "-");
        let Some((first, last)) = range.split_once(['-', '–', '—']) else {
            return false;
        };
        match (
            first.trim().parse::<u64>(),
            last.trim().parse::<u64>(),
            label.parse::<u64>(),
        ) {
            (Ok(first), Ok(last), Ok(page)) => (first..=last).contains(&page),
            _ => false,
        }
    })
}

/// The text of a library file's PDF attachment, found from the file's folder
/// while the file still holds the reference as the library read it.
fn file_text(
    reader: &PdfReader,
    library: &std::path::Path,
    parent: &SnapshotObject,
    attachment: &SourceAttachment,
    outside_library: bool,
    cancel: &Cancellation,
) -> Result<TextState, EngineError> {
    let file = file_attachment(library, parent, attachment, outside_library, cancel)?;
    cancel.check()?;
    let cancelled = cancel.clone();
    let text = match file {
        Some(file) => {
            ibis_sources::reading::text_of(None, Some((reader, &file)), Arc::new(move || cancelled.is_cancelled()))
        }
        None => TextState::Refused(Refusal::Missing),
    };
    cancel.check()?;
    Ok(text)
}

/// A kind of file other than a PDF whose words Ibis reads in a file library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadableKind {
    Plain,
    Office,
    Markup(ibis_sources::document::Markup),
}

impl ReadableKind {
    fn of(media_type: &str) -> Option<Self> {
        use ibis_sources::document::Markup;
        Some(match media_type.trim().to_ascii_lowercase().as_str() {
            "text/plain" | "text/markdown" => Self::Plain,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.oasis.opendocument.text" => Self::Office,
            "text/html" | "application/xhtml+xml" => Self::Markup(Markup::Html),
            "application/epub+zip" => Self::Markup(Markup::Epub),
            _ => return None,
        })
    }
}

impl Engine {
    /// The words of a plain text, Word, OpenDocument, web page or e-book
    /// attachment of a file library. Only the document child parses; plain
    /// text is read as it is. Without the child those wait, as before.
    fn other_file_text(
        &self,
        kind: ReadableKind,
        library: &std::path::Path,
        parent: &SnapshotObject,
        attachment: &SourceAttachment,
        cancel: &Cancellation,
    ) -> Result<TextState, EngineError> {
        use ibis_sources::document::{self, MAX_OFFICE_BYTES, Refusal as Why};
        let reader = self.documents.as_ref();
        if reader.is_none() && kind != ReadableKind::Plain {
            return Ok(TextState::NotYet);
        }
        let Some(path) = file_attachment(library, parent, attachment, self.outside_library(), cancel)? else {
            return Ok(TextState::Refused(Refusal::Missing));
        };
        let refused = |why: Why| {
            TextState::Refused(match why {
                Why::Missing => Refusal::Missing,
                Why::NotLocal => Refusal::NotLocal,
                Why::TimedOut => Refusal::TimedOut,
                Why::TooLarge => Refusal::TooLarge,
                Why::Unavailable => Refusal::Unavailable,
                _ => Refusal::Damaged,
            })
        };
        let cancelled = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled())
        };
        let bytes = match document::read_attachment(&path, MAX_OFFICE_BYTES, cancelled.clone()) {
            Ok(bytes) => bytes,
            Err(why) => return Ok(TextState::Refused(why)),
        };
        cancel.check()?;
        let words = match (kind, reader) {
            (ReadableKind::Plain, _) => String::from_utf8(bytes.clone())
                .map(|text| text.trim_start_matches('\u{feff}').to_owned())
                .map_err(|_| Why::NotText),
            (ReadableKind::Office, Some(reader)) => reader.office_text(&bytes, &*cancelled).map(|text| {
                text.paragraphs
                    .into_iter()
                    .map(|paragraph| paragraph.text)
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
            (ReadableKind::Markup(markup), Some(reader)) => reader
                .markup_text(&bytes, markup, &*cancelled)
                .map(|sections| sections.join("\n\n")),
            (_, None) => return Ok(TextState::NotYet),
        };
        cancel.check()?;
        Ok(match words {
            Ok(words) if words.trim().is_empty() => TextState::Refused(Refusal::NoText),
            Ok(words) => TextState::Text(DocumentText {
                revision: ibis_core::contract::Fingerprint::of_bytes(&bytes),
                body: Body::Whole(words),
                indexed_pages: None,
                total_pages: None,
                cite_pages: None,
            }),
            Err(why) => refused(why),
        })
    }
}

fn attachment_title(title: &str) -> Option<String> {
    let projected =
        ibis_core::citable::CitableFields::new(serde_json::Map::from_iter([("title".into(), json!(title))]));
    projected
        .plain()
        .get("title")
        .and_then(Value::as_str)
        .map(|title| title.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|title| !title.is_empty())
}

fn file_attachment(
    library: &std::path::Path,
    parent: &SnapshotObject,
    attachment: &SourceAttachment,
    outside_library: bool,
    cancel: &Cancellation,
) -> Result<Option<std::path::PathBuf>, EngineError> {
    ibis_sources::attachment_file(
        library,
        parent.object.id(),
        &parent.fingerprints.full,
        &attachment.key,
        outside_library,
        &|| cancel.is_cancelled(),
    )
    .map_err(attachment_error)
}

fn attachment_error(failure: ibis_sources::SourceError) -> EngineError {
    match failure {
        // The reference changed since the library was read: the id is stale.
        ibis_sources::SourceError::Changing => error(ErrorCode::NotFound),
        failure => sources::source_error(failure),
    }
}

/// The health of the one library an attachment came from.
fn own_health(state: &State, parent: &SnapshotObject) -> health::SourceHealth {
    consulted(
        state,
        &ItemSelector::Id(parent.object.id().clone()),
        &parent.object.id().library,
    )
}

/// The content revision an attachment id binds: equal content republished
/// keeps it, and any change to the library retires its ids.
fn library_revision(state: &State, library: &LibraryId) -> Result<Fingerprint, EngineError> {
    state
        .libraries
        .get(library)
        .map(|info| info.revision.clone())
        .ok_or_else(|| error(ErrorCode::NotFound))
}

/// One check selects the current attachment metadata and library content;
/// another binds the indexed text. Reading verifies both before publishing.
fn attachment_id(
    parent: &SnapshotObject,
    attachment: &SourceAttachment,
    revision: &Fingerprint,
    text: Option<&TextState>,
) -> String {
    let reference = parent.object.id().opaque_reference();
    let slot = attachment_slot(parent, attachment, revision);
    let check = match text {
        Some(TextState::Text(text)) => text.revision.clone(),
        None => Fingerprint::of_bytes(b"too-large"),
        Some(TextState::NoFile) => Fingerprint::of_bytes(b"no-file"),
        Some(TextState::NotIndexed) => Fingerprint::of_bytes(b"not-indexed"),
        Some(TextState::NotYet) => Fingerprint::of_bytes(b"not-yet"),
        Some(TextState::Refused(refusal)) => Fingerprint::of_bytes(format!("refused:{refusal:?}").as_bytes()),
    };
    format!(
        "{ID_MARK}{}.{slot}.{}",
        reference.strip_prefix("id:").unwrap_or(&reference),
        &check.as_str()[..SLOT_LENGTH]
    )
}

fn attachment_slot(parent: &SnapshotObject, attachment: &SourceAttachment, revision: &Fingerprint) -> String {
    let slot = Fingerprint::of_bytes(
        format!(
            "ibis attachment\0{}\0{}\0{:?}\0{}\0{:?}\0{:?}\0{}",
            parent.fingerprints.full.as_str(),
            revision.as_str(),
            attachment.key,
            attachment.revision.as_str(),
            attachment.title,
            attachment.media_type,
            attachment.link_only
        )
        .as_bytes(),
    );
    slot.as_str()[..SLOT_LENGTH].into()
}

/// The reference an id names, and its check, or not found.
fn parse_id<'a>(state: &State, id: &'a str) -> Result<(SnapshotObject, &'a str), EngineError> {
    let not_found = || error(ErrorCode::NotFound);
    let (reference, slot) = id
        .strip_prefix(ID_MARK)
        .and_then(|rest| rest.split_once('.'))
        .filter(|(_, check)| {
            check.split_once('.').is_some_and(|(slot, text)| {
                [slot, text]
                    .iter()
                    .all(|part| part.len() == SLOT_LENGTH && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
            })
        })
        .ok_or_else(not_found)?;
    if reference.len() > 128 {
        return Err(not_found());
    }
    let snapshot = state.index.snapshot();
    let parent = snapshot
        .resolve_opaque(&format!("id:{reference}"))
        .and_then(|item| snapshot.get(item))
        .ok_or_else(not_found)?;
    Ok((parent.clone(), slot))
}

/// Text an agent or a terminal may be shown: no hidden or control characters
/// but line breaks and tabs.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .map(|character| match character {
            '\r' => '\n',
            '\u{c}' => ' ',
            other => other,
        })
        .filter(|character| !ibis_core::model::is_hidden(*character))
        .collect()
}

/// The largest char boundary of `text` at or before `at`.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn no_such_pages() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::NoSuchPages)
}

/// The pages a read asks for, within both bounds, and where the next read starts.
fn read_pages(text: &DocumentText, request: &ReadRequest) -> Result<(Vec<PageText>, Option<ReadNext>), EngineError> {
    let offset = request.offset.unwrap_or(0);
    let pages = match &text.body {
        Body::Whole(whole) => {
            if request.first_page.is_some() || request.last_page.is_some() || offset > whole.len() {
                return Err(no_such_pages());
            }
            let start = floor(whole, offset);
            let end = floor(whole, start.saturating_add(MAX_READ_BYTES));
            let page = PageText {
                pdf_page: None,
                cite_page: None,
                text: clean(&whole[start..end]),
                cut: false,
            };
            let next = (end < whole.len()).then_some(ReadNext {
                first_page: None,
                offset: Some(end),
            });
            return Ok((vec![page], next));
        }
        Body::Pages(pages) => pages,
    };
    let count = u32::try_from(pages.len()).map_err(|_| error(ErrorCode::ResourceLimit))?;
    let first = request.first_page.unwrap_or(1);
    let last = request
        .last_page
        .unwrap_or(u32::MAX)
        .min(first.saturating_add(MAX_READ_PAGES - 1))
        .min(count);
    if first == 0 || first > count || request.last_page.is_some_and(|asked| asked < first) {
        return Err(no_such_pages());
    }
    let mut read = Vec::new();
    let mut left = MAX_READ_BYTES;
    let mut next = None;
    for number in first..=last {
        let page = &pages[(number - 1) as usize];
        let start = if number == first {
            if offset > page.len() {
                return Err(no_such_pages());
            }
            floor(page, offset)
        } else {
            0
        };
        let rest = &page[start..];
        if rest.len() <= left {
            left -= rest.len();
            read.push(PageText {
                pdf_page: Some(number),
                cite_page: text.cite_page(number),
                text: clean(rest),
                cut: false,
            });
            continue;
        }
        if read.is_empty() {
            // A page longer than one read holds: its start, then the rest.
            let end = start + floor(rest, left);
            read.push(PageText {
                pdf_page: Some(number),
                cite_page: text.cite_page(number),
                text: clean(&page[start..end]),
                cut: true,
            });
            next = Some(ReadNext {
                first_page: Some(number),
                offset: Some(end),
            });
        } else {
            next = Some(ReadNext {
                first_page: Some(number),
                offset: None,
            });
        }
        break;
    }
    if next.is_none() && last < count {
        next = Some(ReadNext {
            first_page: Some(last + 1),
            offset: None,
        });
    }
    Ok((read, next))
}

/// The first passages of `text` that hold `query`, already folded, and
/// whether they are all there are.
fn find_passages(text: &DocumentText, query: &str, cancel: &Cancellation) -> Result<(Vec<Passage>, bool), EngineError> {
    let pages: Vec<(Option<u32>, &str)> = match &text.body {
        Body::Pages(pages) => pages
            .iter()
            .enumerate()
            .map(|(index, page)| (u32::try_from(index + 1).ok(), page.as_str()))
            .collect(),
        Body::Whole(whole) => vec![(None, whole.as_str())],
    };
    let mut passages = Vec::new();
    for (page, body) in pages {
        cancel.check()?;
        let body = quote::normalize(body);
        for (start, end) in matches(&body, query) {
            if passages.len() == MAX_PASSAGES {
                return Ok((passages, false));
            }
            passages.push(Passage {
                pdf_page: page,
                pdf_page_index: page.map(|page| page - 1),
                cite_page: page.and_then(|page| text.cite_page(page)),
                text: passage(&body, start, end),
                quote: body[start..end].to_owned(),
            });
        }
    }
    Ok((passages, true))
}

/// Where a quotation is in a reference's attachments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum QuoteFound {
    /// No attachment's text could be read.
    Unread,
    NotFound,
    /// Each place it starts: its printed page, or `None` where the file's
    /// printed pages are not known.
    Found(Vec<Option<String>>),
}

/// The printed pages a quotation starts on in `text`. The words match as
/// `find` matches them, and also across typographic quotes, apostrophes,
/// dashes and a word hyphenated at a line break; an ellipsis (`…`, `...`,
/// `[…]`) stands for words left out, so the parts around it must follow in
/// order.
fn quote_pages(text: &DocumentText, quote: &str, cancel: &Cancellation) -> Result<Vec<Option<String>>, EngineError> {
    let parts: Vec<String> = typographic(quote)
        .replace("[...]", "\u{1}")
        .replace("...", "\u{1}")
        .split('\u{1}')
        .map(|part| fold(part.trim().trim_start_matches(['[', '(']).trim_end_matches([']', ')'])).0)
        .map(|part| part.trim().to_owned())
        .filter(|part| part.chars().any(char::is_alphanumeric))
        .collect();
    let Some((first, rest)) = parts.split_first() else {
        return Ok(Vec::new());
    };
    let pages: Vec<(Option<u32>, &str)> = match &text.body {
        Body::Pages(pages) => pages
            .iter()
            .enumerate()
            .map(|(index, page)| (u32::try_from(index + 1).ok(), page.as_str()))
            .collect(),
        Body::Whole(whole) => vec![(None, whole.as_str())],
    };
    let mut found = Vec::new();
    for joined in [false, true] {
        cancel.check()?;
        // Each page normalized, then the pages as one text, so a quotation
        // may run across a page break.
        let mut whole = String::new();
        let mut starts = Vec::new();
        for (page, body) in &pages {
            starts.push((whole.len(), *page));
            let body = typographic(body);
            whole.push_str(&if joined { dehyphenated(&body) } else { body });
            whole.push('\n');
        }
        let (folded, origins) = fold(&whole);
        for (at, _) in folded.match_indices(first.as_str()) {
            let mut after = at + first.len();
            let follows = rest.iter().all(|part| {
                folded[after..]
                    .find(part.as_str())
                    .inspect(|found| after += found + part.len())
                    .is_some()
            });
            if !follows {
                continue;
            }
            let origin = origins[at] as usize;
            let page = starts
                .iter()
                .rev()
                .find(|(start, _)| *start <= origin)
                .and_then(|(_, page)| *page);
            let label = page.and_then(|page| text.cite_page(page));
            if !found.contains(&label) {
                found.push(label);
            }
        }
    }
    Ok(found)
}

/// Typographic quotes, apostrophes and dashes as their plain forms, and an
/// ellipsis as three dots.
fn typographic(text: &str) -> String {
    text.chars()
        .flat_map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' | '\u{02bc}' => vec!['\''],
            '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{2033}' | '\u{ab}' | '\u{bb}' => vec!['"'],
            '\u{2010}'..='\u{2015}' | '\u{2212}' => vec!['-'],
            '\u{2026}' => vec!['.', '.', '.'],
            c => vec![c],
        })
        .collect()
}

/// A word hyphenated at a line break, as one word.
fn dehyphenated(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.split('\n').peekable();
    let mut joined = false;
    while let Some(line) = lines.next() {
        out.push_str(if joined {
            line.trim_start_matches([' ', '\t'])
        } else {
            line
        });
        let Some(next) = lines.peek() else { break };
        let stem = out
            .trim_end_matches([' ', '\t', '\r'])
            .strip_suffix(['-', '\u{2010}', '\u{ad}']);
        joined = stem.is_some_and(|stem| stem.chars().next_back().is_some_and(char::is_alphabetic))
            && next
                .trim_start_matches([' ', '\t'])
                .chars()
                .next()
                .is_some_and(char::is_lowercase);
        if let Some(stem) = stem.filter(|_| joined) {
            out.truncate(stem.len());
        } else {
            out.push('\n');
        }
    }
    out
}

/// Compatibility-normalized lowercase text with each run of white space one
/// space, and for each byte of that the byte of `text` it came from.
fn fold(text: &str) -> (String, Vec<u32>) {
    let mut folded = String::with_capacity(text.len());
    let mut origins = Vec::with_capacity(text.len());
    let mut space = false;
    for (at, character) in text.char_indices() {
        let at = u32::try_from(at).unwrap_or(u32::MAX);
        if character.is_whitespace() || ibis_core::model::is_hidden(character) {
            if !space && character.is_whitespace() {
                folded.push(' ');
                origins.push(at);
                space = true;
            }
            continue;
        }
        space = false;
        for lower in std::iter::once(character).nfkc().flat_map(char::to_lowercase) {
            let before = folded.len();
            folded.push(lower);
            origins.extend(std::iter::repeat_n(at, folded.len() - before));
        }
    }
    (folded, origins)
}

/// Where `query`, already folded, appears in `text`, without overlapping
/// passages: byte ranges of `text`.
fn matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let (folded, origins) = fold(text);
    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut covered = 0;
    for (start, end) in matched_ranges(text, query, &folded, &origins) {
        if start < covered {
            continue;
        }
        covered = passage_bounds(text, start, end).1;
        found.push((start, end));
        if found.len() > MAX_PASSAGES {
            break;
        }
    }
    found
}

/// Source ranges of matches, keeping complete characters across case folding.
fn matched_ranges<'a>(
    text: &'a str,
    query: &'a str,
    folded: &'a str,
    origins: &'a [u32],
) -> impl Iterator<Item = (usize, usize)> + 'a {
    folded.match_indices(query).filter_map(move |(at, _)| {
        let last = at + query.len() - 1;
        if (at > 0 && origins[at - 1] == origins[at]) || origins.get(last + 1) == origins.get(last) {
            return None;
        }
        let start = origins[at] as usize;
        let last = origins[last] as usize;
        Some((start, last + text[last..].chars().next()?.len_utf8()))
    })
}

/// About [`PASSAGE_CHARS`] characters of `text` around `start..end`.
fn passage_bounds(text: &str, start: usize, end: usize) -> (usize, usize) {
    let length = text[start..end].chars().count();
    let before = PASSAGE_CHARS.saturating_sub(length) / 2;
    let from = text[..start]
        .char_indices()
        .rev()
        .nth(before.saturating_sub(1))
        .map_or(0, |(at, _)| at);
    let from = if before == 0 { start } else { from };
    let to = text[from..]
        .char_indices()
        .nth(PASSAGE_CHARS)
        .map_or(text.len(), |(at, _)| from + at);
    (from, to.max(end))
}

fn passage(text: &str, start: usize, end: usize) -> String {
    let (from, to) = passage_bounds(text, start, end);
    let words = text[from..to].trim();
    format!(
        "{}{words}{}",
        if from > 0 { "…" } else { "" },
        if to < text.len() { "…" } else { "" }
    )
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;

//! Reading a reference's attachments: what they are, a few of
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
use ibis_core::search::PageWords;
use ibis_sources::pdf::{PdfReader, PdfRevision, Refusal};
use ibis_sources::reading::{Body, DocumentText, PdfRead, SourceAttachment, TextState};

mod owner;
mod preview;
mod staged_files;
pub(crate) use owner::{Because, Said};
pub(crate) use preview::pdf_changed;
pub(crate) use staged_files::{recover_shares, stage_export, stage_share};
mod quote;
pub use quote::{QuoteLocation, QuoteResult};
mod image;
pub use image::PageImageResult;
mod file;
pub use file::AttachmentFile;
pub(crate) use file::FileChoice;
mod marks;
pub use marks::Marked;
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZoteroLinkResult {
    pub uri: String,
}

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
    /// This copy of Ibis lacks the part that reads PDFs.
    NoReader,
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
            Refusal::Unavailable => Self::NoReader,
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

impl ReadResult {
    /// Half-open Unicode scalar range in the physical lines returned by this read.
    /// Neither chunk of a split page can establish uniqueness on its own.
    pub fn quote_range(&self, request: &ReadRequest, quote: &str) -> Option<std::ops::Range<usize>> {
        let [page] = self.pages.as_slice() else { return None };
        let number = request.first_page?;
        if !self.pages_known
            || self.attachment != request.attachment
            || request.last_page != Some(number)
            || request.offset.unwrap_or(0) != 0
            || page.pdf_page != Some(number)
            || page.cut
            || self
                .next
                .as_ref()
                .is_some_and(|next| next.offset.is_some() || next.first_page != number.checked_add(1))
        {
            return None;
        }
        Some(PageWords::new(&page.text).unique_quote(quote)?.chars)
    }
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

/// Passages in reading order. Quotation review puts exact occurrences first.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FindInResult {
    pub attachment: String,
    /// The parent reference's unique citation key, when the library provides one.
    pub citekey: Option<String>,
    pub passages: Vec<Passage>,
    /// Which pages could not be searched, even when other pages matched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// False if the reply is full or a quotation search could not check every page.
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
    /// End of a quotation crossing a page break, also one-based.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_pdf_page: Option<u32>,
    /// The verified printed label of the second page, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_cite_page: Option<String>,
    /// About 400 characters around the words, on one line.
    pub text: String,
    /// When reviewing a quotation, whether this occurrence keeps the original wording and case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<bool>,
    /// The words that matched, normalized for quoting, without the surrounding text.
    pub quote: String,
}

/// Where a reference's attachments come from.
pub(super) enum Owner {
    Zotero(ibis_sources::zotero_source::ZoteroReading, u16, ItemRef),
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
                let places = places?;
                let (shown, revision, _) = self
                    .preview_snapshot(
                        crate::preview::PreviewTarget::Item {
                            item: ItemSelector::Id(item.clone()),
                            attachment: None,
                        },
                        cancel,
                    )
                    .ok()?;
                if ibis_sources::openable_file(&shown.path).as_deref() != Some(path.as_path()) {
                    return None;
                }
                let (_, offset) = places.reader_place(&shown.place_key(), &revision)?;
                let offset = offset?;
                i64::from(printed.parse::<u32>().ok()?) - i64::from(offset)
            }
        };
        std::num::NonZeroU32::new(u32::try_from(page).ok()?)
    }

    pub fn zotero_link(
        &self,
        request: &ZoteroLinkRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ZoteroLinkResult>, EngineError> {
        self.zotero_link_choosing(request, false, cancel)
    }

    /// A link that selects all of `items` in Zotero. They come from one library.
    pub(crate) fn zotero_links<'a>(
        &self,
        items: impl Iterator<Item = &'a ItemRef>,
        cancel: &Cancellation,
    ) -> Option<String> {
        let mut link = String::new();
        for item in items {
            let request = ZoteroLinkRequest {
                item: ItemSelector::Id(item.clone()),
                target: ZoteroLinkTarget::Reveal {},
            };
            let one = self.zotero_link(&request, cancel).ok()?.value.uri;
            let (folder, key) = one.rsplit_once('/')?;
            if link.is_empty() {
                link = format!("{folder}?itemKey={key}");
            } else {
                link.push(',');
                link.push_str(key);
            }
        }
        (!link.is_empty()).then_some(link)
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
        let (attachment, page) = match &request.target {
            ZoteroLinkTarget::Reveal {} => (None, None),
            ZoteroLinkTarget::Pdf { attachment, page } => (attachment.as_ref(), *page),
            ZoteroLinkTarget::Printed { printed } => {
                let places = self
                    .settings_path()
                    .filter(|path| {
                        crate::settings::load(path)
                            .cites()
                            .is_ok_and(|s| s.portable.recent_citations())
                    })
                    .map(crate::picker::PdfPlaces::beside);
                let page = self
                    .printed_page(id, printed, places.as_ref(), cancel)
                    .or_else(|| printed.parse().ok());
                (None, page)
            }
        };
        let uri = if matches!(request.target, ZoteroLinkTarget::Reveal {}) {
            item_uri(library, &id.key)
        } else {
            let owner = self.owner(&state, parent)?;
            let found = self.listed(&state, &owner, parent)?;
            let mut pdfs = found.iter().filter(|pdf| {
                !pdf.link_only
                    && pdf.media_type.eq_ignore_ascii_case("application/pdf")
                    && attachment.is_none_or(|key| pdf.key == *key)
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
            pdf_uri(library, &pdf.key, page)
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
            let (text, pdf) = match self.text(
                &owner,
                &parent,
                &attachment,
                Some(PdfRead::Attachment(self.pdf.as_ref())),
                cancel,
            ) {
                Err(failure) if failure.code == ErrorCode::ResourceLimit => (None, None),
                Err(failure) if failure.reason == Some(ErrorReason::AttachmentOutsideLibrary) => {
                    outside = true;
                    (None, None)
                }
                result => {
                    let (text, pdf) = result?;
                    (Some(text), pdf)
                }
            };
            let cite_pages_known = matches!(&text, Some(TextState::Text(text)) if text.cite_pages.is_some());
            let id = attachment_id(&parent, &attachment, &revision, text.as_ref(), pdf.as_ref());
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

    /// At most ten passages from one current attachment.
    pub fn find_in(
        &self,
        request: &FindInRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<FindInResult>, EngineError> {
        let query = if request.quotation {
            if request.query.chars().count() > 1024 || PageWords::query(&request.query).is_empty() {
                return Err(error(ErrorCode::BadInput));
            }
            request.query.clone()
        } else {
            passage_query(&request.query)?
        };
        let (state, parent, text) = self.attachment_text(&request.attachment, false, cancel)?;
        let (passages, complete, coverage) = find_passages(&text, &query, request.quotation, cancel)?;
        cancel.check()?;
        let partial = request.quotation && !coverage.complete();
        let notice = coverage.notice().or_else(|| {
            if request.quotation && passages.is_empty() {
                crate::catalogue::text("quote-missing", None, &[])
            } else {
                None
            }
        });
        let result = FindInResult {
            notice,
            attachment: request.attachment.clone(),
            citekey: passage_key(&state, &parent),
            passages,
            complete: complete && !partial,
            pages_known: matches!(text.body, Body::Pages(_)),
        };
        ensure_budget(&result)?;
        Ok(health::Checked {
            source_health: own_health(&state, &parent),
            value: result,
        })
    }

    /// One reference from this check's snapshot. Read each of its files once
    /// and drop its index before reading the next, even for a long manuscript.
    pub(super) fn find_quotes(
        &self,
        state: &State,
        parent: &SnapshotObject,
        quotes: &[&str],
        for_correction: bool,
        cancel: &Cancellation,
    ) -> Result<Vec<QuoteFound>, EngineError> {
        cancel.check()?;
        let owner = self.owner(state, parent)?;
        let files = self.listed(state, &owner, parent)?;
        let mut incomplete = files.is_empty();
        let mut unread = Vec::new();
        let mut results = vec![(Vec::new(), Vec::new(), Vec::new()); quotes.len()];
        for listed in files {
            cancel.check()?;
            let access = if for_correction {
                let Some(reader) = self.pdf.as_ref().filter(|_| listed.is_pdf()) else {
                    incomplete = true;
                    continue;
                };
                Some(PdfRead::Current(reader))
            } else {
                self.pdf.as_ref().map(PdfRead::Search)
            };
            let (text, _) = match self.text(&owner, parent, &listed, access, cancel) {
                Err(failure)
                    if failure.code == ErrorCode::ResourceLimit
                        || failure.reason == Some(ErrorReason::AttachmentOutsideLibrary) =>
                {
                    incomplete = true;
                    continue;
                }
                text => text?,
            };
            cancel.check()?;
            let TextState::Text(text) = text else {
                incomplete = true;
                continue;
            };
            let book = PreparedText::new(&text, cancel)?;
            if book.coverage.skipped > 0 {
                incomplete = true;
                if matches!(text.body, Body::Pages(_)) {
                    unread.extend(book.coverage.ranges());
                }
            }
            if let Some(total) = text.total_pages {
                let read = match &text.body {
                    Body::Pages(pages) => pages.len() as u32,
                    Body::Whole(_) => text.indexed_pages.unwrap_or(0),
                };
                incomplete |= read < total;
            } else if text.indexed_pages.is_some() {
                // The index does not say whether it reached the end of the file.
                incomplete = true;
            }
            for (&quote, (matches, beginnings, similar)) in quotes.iter().zip(&mut results) {
                cancel.check()?;
                let spans = quote_matches(&book, quote, cancel)?;
                if !spans.is_empty() {
                    matches.push(QuotedIn {
                        file: listed.title.clone(),
                        doubt: (!book.names_one_place(&spans)).then_some(QuoteDoubt::Repeated),
                        spans,
                    });
                } else if matches.is_empty() && !incomplete {
                    if let Some(page) = beginning(&book, quote, cancel)? {
                        beginnings.push(text.cite_page(page));
                    } else if beginnings.is_empty()
                        && let Some(pages) = book.similar_pages(quote, cancel)
                    {
                        similar.push(QuotedFile {
                            title: listed.title.clone(),
                            pages,
                        });
                    }
                }
            }
        }
        cancel.check()?;
        Ok(results
            .into_iter()
            .map(|(mut matches, beginnings, similar)| {
                if !matches.is_empty() {
                    if incomplete {
                        // The unread part may hold the same words again.
                        matches
                            .iter_mut()
                            .for_each(|found| found.doubt = Some(QuoteDoubt::Unread));
                    }
                    QuoteFound::Found(matches)
                } else if incomplete {
                    QuoteFound::Unread(unread.clone())
                } else if !beginnings.is_empty() {
                    QuoteFound::Beginning(beginnings.into_iter().flatten().collect())
                } else if !similar.is_empty() {
                    QuoteFound::Similar(similar)
                } else {
                    QuoteFound::NotFound
                }
            })
            .collect())
    }

    /// The library of the reference an attachment id belongs to.
    pub fn attachment_library(&self, attachment: &str) -> Result<LibraryId, EngineError> {
        let state = self.state()?;
        let (parent, _) = parse_id(&state, attachment)?;
        Ok(parent.object.id().library.clone())
    }

    /// Which of the cited `items` have no PDF. Empty when none has one, for
    /// then the person keeps no PDFs here, and when a library can't tell
    /// within a few seconds. An AI app only learns that some PDFs weren't
    /// searched, so it is never told.
    pub(super) fn without_pdf(
        &self,
        state: &State,
        items: &[&ItemRef],
        cancel: &Cancellation,
    ) -> Result<BTreeSet<ItemRef>, EngineError> {
        const WAIT: std::time::Duration = std::time::Duration::from_secs(3);
        let mut missing = BTreeSet::new();
        if self.for_ai_app || self.limited_to_granted() {
            return Ok(missing);
        }
        let end = std::time::Instant::now() + WAIT;
        let snapshot = state.index.snapshot();
        for item in items {
            cancel.check()?;
            let Some(parent) = snapshot.get(item) else { continue };
            let Ok(owner) = self.owner(state, parent) else {
                return Ok(BTreeSet::new());
            };
            // Only a file's folder and Zotero itself know every PDF.
            if matches!(owner, Owner::Snapshot) {
                continue;
            }
            let files = match self.listed_until(state, &owner, parent, Some(end)) {
                Ok(files) if std::time::Instant::now() < end => files,
                _ => return Ok(BTreeSet::new()),
            };
            let pdf = |file: &SourceAttachment| file.media_type == "application/pdf" && !file.link_only;
            if !files.iter().any(pdf) {
                missing.insert((*item).clone());
            }
        }
        if missing.len() == items.len() {
            missing.clear();
        }
        Ok(missing)
    }

    /// How many files are attached to `item`, without opening any.
    pub fn attached(&self, item: &ibis_core::contract::ItemRef) -> Result<usize, EngineError> {
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let parent = snapshot.get(item).ok_or_else(|| error(ErrorCode::NotFound))?.clone();
        Ok(self.listed(&state, &self.owner(&state, &parent)?, &parent)?.len())
    }

    /// Whether the person let AI apps read `library`'s attachment text.
    pub fn attachment_text_allowed(
        &self,
        settings: &crate::settings::Settings,
        app: Option<&str>,
        library: &LibraryId,
    ) -> Result<bool, EngineError> {
        let state = self.state()?;
        use crate::settings::agent_access;
        Ok(agent_access::active(settings, app)
            && state
                .libraries
                .get(library)
                .is_some_and(|info| info.capabilities.contains(&SourceCapability::AttachmentText))
            && agent_access::attachment(settings, app, library).grant
                != ibis_core::contract::settings::SettingsAttachmentGrant::Off)
    }

    pub(super) fn owner(&self, state: &State, parent: &SnapshotObject) -> Result<Owner, EngineError> {
        let source = parent.object.id();
        let kind = state
            .libraries
            .get(&source.library)
            .map(|info| info.kind)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        Ok(match kind {
            LibraryKind::Zotero => {
                let (reading, port) = self.zotero_reading()?;
                Owner::Zotero(reading, port, source.clone())
            }
            LibraryKind::File | LibraryKind::Folder => match self.file_path(&parent.object.id().library)? {
                Some(path) => Owner::File(path),
                None => Owner::Snapshot,
            },
            // Adapters hand Ibis records only.
            // A zotero.org copy holds records only; its files stay with Zotero.
            // A shared bibliography's paths are on someone else's computer.
            LibraryKind::Snapshot
            | LibraryKind::Adapter
            | LibraryKind::Endnote
            | LibraryKind::ZoteroWeb
            | LibraryKind::SharedBib => Owner::Snapshot,
        })
    }

    pub(super) fn listed(
        &self,
        state: &State,
        owner: &Owner,
        parent: &SnapshotObject,
    ) -> Result<Vec<SourceAttachment>, EngineError> {
        self.listed_until(state, owner, parent, None)
    }

    /// [`Self::listed`], with every request to Zotero over by `end`.
    fn listed_until(
        &self,
        state: &State,
        owner: &Owner,
        parent: &SnapshotObject,
        end: Option<std::time::Instant>,
    ) -> Result<Vec<SourceAttachment>, EngineError> {
        let id = parent.object.id();
        Ok(match owner {
            Owner::Zotero(reading, port, source) => reading
                .attachments(&mut zotero_until(*port, end), source)
                .map_err(sources::zotero_error)?,
            Owner::File(_) | Owner::Snapshot => Self::listed_files(state, Some(id))
                .take(ibis_sources::reading::MAX_ATTACHMENTS)
                .map(|(file, revision)| {
                    SourceAttachment::new(
                        file.id.key.clone(),
                        revision.clone(),
                        file.title.clone(),
                        file.media_type.clone(),
                        file.availability == Availability::Online,
                    )
                })
                .collect(),
        })
    }

    /// Apply the reader's per-reference limit in snapshot order, also for a whole-library search.
    pub(super) fn listed_files<'a>(
        state: &'a State,
        only: Option<&'a ItemRef>,
    ) -> impl Iterator<Item = (&'a Attachment, &'a Fingerprint)> {
        let mut counts = BTreeMap::<&ItemRef, usize>::new();
        state.index.snapshot().objects().iter().filter_map(move |item| {
            let LibraryObject::Attachment(file) = &item.object else {
                return None;
            };
            let parent = file.parent.as_ref()?;
            if only.is_some_and(|id| id != parent) {
                return None;
            }
            let count = counts.entry(parent).or_default();
            *count += 1;
            (*count <= ibis_sources::reading::MAX_ATTACHMENTS).then_some((file, &item.fingerprints.full))
        })
    }

    fn text(
        &self,
        owner: &Owner,
        parent: &SnapshotObject,
        attachment: &SourceAttachment,
        pdf: Option<PdfRead<'_>>,
        cancel: &Cancellation,
    ) -> Result<(TextState, Option<PdfRevision>), EngineError> {
        let (mut text, pdf) = match owner {
            Owner::Zotero(reading, port, source) => reading
                .text(
                    &mut ibis_sources::zotero_source::LocalZotero::on_port(*port),
                    source,
                    attachment,
                    pdf,
                    self.outside_library(),
                    {
                        let cancel = cancel.clone();
                        Arc::new(move || cancel.is_cancelled())
                    },
                )
                .map_err(sources::zotero_error),
            _ if attachment.link_only => Ok((TextState::NoFile, None)),
            Owner::File(library) => match pdf.filter(|_| attachment.is_pdf()) {
                Some(reader) => file_text(reader, library, parent, attachment, self.outside_library(), cancel),
                None => match ReadableKind::of(&attachment.media_type) {
                    Some(kind) => self
                        .other_file_text(kind, library, parent, attachment, cancel)
                        .map(|text| (text, None)),
                    None => Ok((TextState::NotYet, None)),
                },
            },
            Owner::Snapshot => Ok((TextState::NotYet, None)),
        }?;
        if let TextState::Text(text) = &mut text {
            restrict_printed_pages(parent, text);
        }
        Ok((text, pdf))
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

    /// Select the listed attachment without yet checking its text revision.
    fn attachment_metadata(
        &self,
        state: &State,
        attachment: &str,
        pdf_only: bool,
    ) -> Result<(SnapshotObject, Owner, SourceAttachment), EngineError> {
        let (parent, check) = parse_id(state, attachment)?;
        let revision = library_revision(state, &parent.object.id().library)?;
        let (slot, _) = check.split_once('.').ok_or_else(|| error(ErrorCode::NotFound))?;
        let owner = self.owner(state, &parent)?;
        let listed = self
            .listed(state, &owner, &parent)?
            .into_iter()
            .find(|listed| attachment_slot(&parent, listed, &revision) == slot)
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        if pdf_only && !listed.is_pdf() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::QuoteNeedsPdf));
        }
        Ok((parent, owner, listed))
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
        let (parent, owner, listed) = self.attachment_metadata(&state, attachment, pdf_only)?;
        let library = &parent.object.id().library;
        let revision = library_revision(&state, library)?;
        cancel.check()?;
        let (text, pdf) = self.text(
            &owner,
            &parent,
            &listed,
            Some(PdfRead::Attachment(self.pdf.as_ref())),
            cancel,
        )?;
        // The library changed while this read ran: the id is stale.
        if revision != library_revision(&*self.state()?, library)? {
            return Err(error(ErrorCode::NotFound));
        }
        let named = |text: &TextState, pdf| attachment_id(&parent, &listed, &revision, Some(text), pdf) == attachment;
        // An id given before the file could be read binds no words, so it still names it once it can.
        let current = named(&text, pdf.as_ref())
            || UNREAD
                .iter()
                .any(|unread| named(unread, pdf.as_ref()) || named(unread, None));
        Ok(FoundAttachment {
            state,
            parent,
            owner,
            listed,
            text,
            pdf,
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
        let end = cancel.deadline();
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
                Owner::Zotero(reading, port, source) => reading
                    .file(&mut zotero_until(*port, end), source, listed, outside)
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

/// Zotero on this computer, with every request over by `end` when there is one.
fn zotero_until(port: u16, end: Option<std::time::Instant>) -> ibis_sources::zotero_source::LocalZotero {
    let zotero = ibis_sources::zotero_source::LocalZotero::on_port(port);
    match end {
        Some(end) => zotero.until(end),
        None => zotero,
    }
}

/// An attachment an id names, and whether the id still binds its text.
pub(super) struct FoundAttachment {
    state: Arc<State>,
    parent: SnapshotObject,
    owner: Owner,
    listed: SourceAttachment,
    text: TextState,
    pdf: Option<PdfRevision>,
    current: bool,
}

/// What an outline says of a file it could not read at that moment, as when the
/// computer is busy or another program holds the file.
const UNREAD: [TextState; 8] = [
    TextState::NotIndexed,
    TextState::NotYet,
    TextState::Refused(Refusal::Missing),
    TextState::Refused(Refusal::NotLocal),
    TextState::Refused(Refusal::CloudOnly),
    TextState::Refused(Refusal::Indexing),
    TextState::Refused(Refusal::TimedOut),
    TextState::Refused(Refusal::Unavailable),
];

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
        TextState::Refused(Refusal::Unavailable) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoPdfReader)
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
    let folded = PageWords::query(query);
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
        // unrecognized ranges cannot authorize a citation.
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
    reader: PdfRead<'_>,
    library: &std::path::Path,
    parent: &SnapshotObject,
    attachment: &SourceAttachment,
    outside_library: bool,
    cancel: &Cancellation,
) -> Result<(TextState, Option<PdfRevision>), EngineError> {
    let file = file_attachment(library, parent, attachment, outside_library, cancel)?;
    cancel.check()?;
    let cancelled = cancel.clone();
    let (text, pdf) = match file {
        Some(file) => {
            ibis_sources::reading::text_of(None, Some((reader, &file)), Arc::new(move || cancelled.is_cancelled()))
        }
        None => (TextState::Refused(Refusal::Missing), None),
    };
    cancel.check()?;
    // A bibliography has no index of its own to consult without a reader.
    let text = if text == TextState::NotIndexed {
        TextState::NotYet
    } else {
        text
    };
    Ok((text, pdf))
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
    /// The words in `bytes`, which only the document child parses unless they are
    /// plain text. `None` without the child.
    fn words_of(
        &self,
        kind: ReadableKind,
        bytes: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Result<String, ibis_sources::document::Refusal>> {
        Some(match (kind, self.documents.as_ref()) {
            (ReadableKind::Plain, _) => std::str::from_utf8(bytes)
                .map(|text| text.trim_start_matches('\u{feff}').to_owned())
                .map_err(|_| ibis_sources::document::Refusal::NotText),
            (ReadableKind::Office, Some(reader)) => reader.office_text(bytes, cancelled).map(|text| {
                text.paragraphs
                    .into_iter()
                    .map(|paragraph| paragraph.text)
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
            (ReadableKind::Markup(markup), Some(reader)) => reader
                .markup_text(bytes, markup, cancelled)
                .map(|sections| sections.join("\n\n")),
            (_, None) => return None,
        })
    }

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
        if self.documents.is_none() && kind != ReadableKind::Plain {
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
        let Some(words) = self.words_of(kind, &bytes, &*cancelled) else {
            return Ok(TextState::NotYet);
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
    pdf: Option<&PdfRevision>,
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
    // Scans can have identical refusals and Zotero can supply text alone.
    // Bind the id to the PDF whenever we observed one.
    let check = match pdf {
        Some(pdf) => Fingerprint::of_bytes(format!("{}:{}", check.as_str(), pdf.fingerprint().as_str()).as_bytes()),
        None => check,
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
                text: PageWords::lines(whole[start..end].chars()),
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
                text: PageWords::lines(rest.chars()),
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
                text: PageWords::lines(page[start..end].chars()),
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

fn bodies(text: &DocumentText) -> Vec<(Option<u32>, &str)> {
    match &text.body {
        Body::Pages(pages) => pages
            .iter()
            .enumerate()
            .map(|(index, page)| (u32::try_from(index + 1).ok(), page.as_str()))
            .collect(),
        Body::Whole(whole) => vec![(None, whole.as_str())],
    }
}

/// Across the whole search, including all batches in the PDF window.
#[derive(Default)]
pub(crate) struct SearchCoverage {
    pub(crate) pages: u32,
    pub(crate) matched: bool,
    skipped: u32,
    uncertain: bool,
    blank: u32,
    missing: Vec<(u32, u32)>,
}

impl SearchCoverage {
    pub(crate) fn searchable(&mut self, text: Option<&str>, page: u32, count: u32, label: Option<&str>) -> bool {
        let usable = text.is_some_and(|body| {
            if page > 1 && page < count {
                page_body(body, label)
            } else {
                ibis_sources::reading::has_searchable_text(body)
            }
        });
        self.record(usable, text.is_some());
        usable
    }

    fn record(&mut self, usable: bool, read: bool) {
        self.pages += 1;
        if usable {
            return;
        }
        self.skipped += 1;
        if read {
            self.blank += 1;
        }
        if let Some((_, end)) = self.missing.last_mut()
            && *end + 1 == self.pages
        {
            *end = self.pages;
        } else if self.missing.len() <= 5 {
            // Keep a sixth run only to know the list is too long.
            self.missing.push((self.pages, self.pages));
        }
    }

    fn ranges(&self) -> Vec<String> {
        if self.missing.len() > 5 {
            return Vec::new();
        }
        self.missing
            .iter()
            .map(|(first, last)| {
                if first == last {
                    first.to_string()
                } else {
                    format!("{first}–{last}")
                }
            })
            .collect()
    }

    fn complete(&self) -> bool {
        self.skipped == 0 && !self.uncertain
    }

    pub(crate) fn notice(&self) -> Option<String> {
        if self.uncertain && self.skipped == 0 {
            return crate::catalogue::text("preview-find-incomplete", None, &[]);
        }
        if self.skipped == 0 {
            return None;
        }
        let pages = self.ranges().join(", ");
        let key = match (self.skipped, !pages.is_empty()) {
            (1, true) => "preview-find-one-skipped",
            (1, false) => "preview-find-one-unknown",
            (_, true) => "preview-find-few-skipped",
            (_, false) => "preview-find-skipped",
        };
        let notice = crate::catalogue::text(key, None, &[("count", &self.skipped.to_string()), ("pages", &pages)])?;
        if self.matched {
            return Some(notice);
        }
        let key = if self.pages > 0 && self.blank == self.pages {
            "preview-find-no-text"
        } else {
            "preview-find-none-skipped"
        };
        crate::catalogue::text(key, None, &[("notice", &notice)])
    }
}

/// A Reader search result points at the start of the quotation. Geometry
/// belongs to that page alone, including when the words continue on the next.
pub(crate) struct QuotationHit {
    pub(crate) across: bool,
    pub(crate) chars: std::ops::Range<usize>,
    pub(crate) exact: bool,
    pub(crate) quote: String,
    pub(crate) context: String,
}

/// Search the current page and its seam with its immediate predecessor.
/// Keep raw character offsets for the Reader, including after a printed
/// number was removed. Never pass a missing or unread page as a neighbour.
pub(crate) fn quotation_hits<E>(
    query: &str,
    previous: Option<(&str, Option<&str>)>,
    current: (&str, Option<&str>),
    limit: usize,
    check: impl Fn() -> Result<(), E>,
) -> Result<Vec<QuotationHit>, E> {
    fn body<'a>((raw, label): (&'a str, Option<&str>)) -> (usize, &'a str) {
        let (start, end) = printed_number(raw, label);
        let byte = |i| raw.char_indices().nth(i).map_or(raw.len(), |(at, _)| at);
        let part = &raw[byte(start)..byte(end.max(start))];
        (
            start + part.chars().take_while(|c| c.is_whitespace()).count(),
            part.trim(),
        )
    }
    let (offset, current) = body(current);
    let (before, previous) = previous.map(body).unwrap_or_default();
    let boundary = previous.chars().count();
    let start = if boundary == 0 { 0 } else { boundary + 1 };
    let joined;
    let raw = if previous.is_empty() {
        current
    } else {
        joined = format!("{previous}\n{current}");
        &joined
    };
    let words = PageWords::try_new(raw, &check)?;
    let candidates = words.quote_candidates_after(query, start, limit, &|| check().is_err());
    check()?;
    Ok(candidates
        .into_iter()
        .map(|candidate| {
            let span = &candidate.chars;
            let across = span.start < boundary;
            let chars = if across {
                before + span.start..before + boundary
            } else {
                offset + span.start.saturating_sub(start)..offset + span.end - start
            };
            QuotationHit {
                across,
                chars,
                exact: candidate.exact,
                context: candidate.context(&words),
                quote: candidate.quote,
            }
        })
        .collect())
}

/// An ordinary query is already folded. Quotation review needs the original wording.
fn find_passages(
    text: &DocumentText,
    query: &str,
    quotation: bool,
    cancel: &Cancellation,
) -> Result<(Vec<Passage>, bool, SearchCoverage), EngineError> {
    let mut passages = Vec::new();
    let mut complete = true;
    let mut coverage = SearchCoverage::default();
    let pages = bodies(text);
    let count = pages.len() as u32;
    if quotation {
        // An index with no known end cannot rule out other occurrences.
        let read = if matches!(text.body, Body::Pages(_)) {
            Some(count)
        } else {
            text.indexed_pages
        };
        coverage.uncertain = match text.total_pages {
            Some(total) => read != Some(total),
            None => text.indexed_pages.is_some(),
        };
    }
    let mut previous = None;
    for (page, body) in pages {
        cancel.check()?;
        if let Some(page) = page {
            if !coverage.searchable(Some(body), page, count, text.cite_page(page).as_deref()) {
                previous = None;
                continue;
            }
        } else if let (Some(indexed), Some(total)) = (text.indexed_pages, text.total_pages) {
            // A partial index gives a count, but no verified page breaks.
            coverage.skipped = total.saturating_sub(indexed);
        }
        // Even when the reply is full, count any unread pages left in the PDF.
        if !complete && (!quotation || passages.iter().all(|hit: &Passage| hit.exact == Some(true))) {
            continue;
        }
        if quotation {
            // Keep later exact hits ahead of early approximations, without
            // losing separate occurrences that share the same surroundings.
            let label = page.and_then(|n| text.cite_page(n));
            let prior_label = page.filter(|&n| n > 1).and_then(|n| text.cite_page(n - 1));
            let candidates = quotation_hits(
                query,
                previous.map(|body| (body, prior_label.as_deref())),
                (body, label.as_deref()),
                MAX_PASSAGES + 1,
                || cancel.check(),
            )?;
            previous = Some(body);
            for hit in candidates {
                let first = page.map(|n| if hit.across { n - 1 } else { n });
                passages.push(Passage {
                    pdf_page: first,
                    pdf_page_index: first.map(|n| n - 1),
                    cite_page: first.and_then(|n| text.cite_page(n)),
                    last_pdf_page: page.filter(|_| hit.across),
                    last_cite_page: label.clone().filter(|_| hit.across),
                    text: hit.context,
                    exact: Some(hit.exact),
                    quote: hit.quote,
                });
            }
            passages.sort_by_key(|hit| hit.exact != Some(true));
            if passages.len() > MAX_PASSAGES {
                complete = false;
                passages.truncate(MAX_PASSAGES);
            }
            continue;
        }
        let words = PageWords::try_new(body, || cancel.check())?;
        let mut covered = 0;
        for hit in words.matches(query) {
            let (start, end) = (hit.bytes.start, hit.bytes.end);
            if start < covered {
                continue;
            }
            let (from, to) = passage_bounds(&words.text, start, end);
            covered = to;
            if passages.len() == MAX_PASSAGES {
                complete = false;
                break;
            }
            passages.push(Passage {
                pdf_page: page,
                pdf_page_index: page.map(|page| page - 1),
                cite_page: page.and_then(|page| text.cite_page(page)),
                text: passage(&words.text, from, to).replace("\n\n", " ").replace('\n', " "),
                last_pdf_page: None,
                last_cite_page: None,
                exact: None,
                quote: hit.quote,
            });
        }
    }
    coverage.matched = !passages.is_empty();
    Ok((passages, complete, coverage))
}

/// Where a quotation is in a reference's attachments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum QuoteFound {
    /// At least one necessary attachment could not be checked.
    Unread(Vec<String>),
    NotFound,
    /// Only the opening words could be checked near a page break.
    Beginning(Vec<String>),
    /// Review only, even if a candidate is on the cited page.
    Similar(Vec<QuotedFile>),
    /// The files that hold it. Their pages are never put together: two
    /// editions of one work number the same words differently.
    Found(Vec<QuotedIn>),
}

/// Where a quotation is in one attached file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct QuotedIn {
    /// The attachment's title, never its path.
    pub file: String,
    pub spans: Vec<QuoteSpan>,
    /// Why its page is not certain enough to write into a manuscript.
    pub doubt: Option<QuoteDoubt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum QuoteDoubt {
    /// The words, or the printed number of their page, are in the file more than once.
    Repeated,
    /// A page or an attachment could not be read.
    Unread,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct QuoteSpan {
    /// The first and last page in file order, from zero. Two pages can print the same number.
    pub at: (usize, usize),
    pub first: Option<String>,
    pub last: Option<String>,
}

/// An isolated page number is not a body of text. A sign, equation,
/// caption or more than one number can be part of the author's work.
pub(crate) fn page_body(text: &str, label: Option<&str>) -> bool {
    let trimmed = text.trim();
    let dash = ['-', '–', '—'];
    let inside = trimmed
        .strip_prefix(dash)
        .and_then(|t| t.strip_suffix(dash))
        .unwrap_or(trimmed)
        .trim();
    if inside.chars().all(char::is_numeric) {
        return false;
    }
    let (from, to) = printed_number(text, label);
    text.chars()
        .skip(from)
        .take(to.saturating_sub(from))
        .any(char::is_alphanumeric)
}

/// Where a page's words begin and end without its printed number, `label`, alone
/// on the first or the last line. A dash on both sides is decoration; one sign
/// before a number, or brackets as around an equation's, may be the text's own.
pub(crate) fn printed_number(text: &str, label: Option<&str>) -> (usize, usize) {
    let count = text.chars().count();
    let Some(label) = label else {
        return (0, count);
    };
    let dash = ['-', '–', '—'];
    let alone = |line: &str| {
        let line = line.trim();
        let inside = line.strip_prefix(dash).and_then(|line| line.strip_suffix(dash));
        !label.is_empty() && inside.unwrap_or(line).trim() == label
    };
    let trimmed = text.trim_start();
    let first = trimmed.split(['\r', '\n']).next().unwrap_or_default();
    let above = if alone(first) {
        count - trimmed[first.len()..].trim_start().chars().count()
    } else {
        0
    };
    let trimmed = text.trim_end();
    let last = trimmed.rsplit(['\r', '\n']).next().unwrap_or_default();
    let below = if alone(last) {
        trimmed[..trimmed.len() - last.len()].trim_end().chars().count()
    } else {
        count
    };
    (above, below)
}

struct PreparedText {
    words: PageWords,
    // Source character offset, printed label and gaps through this page.
    starts: Vec<(usize, Option<String>, u32)>,
    edges: Vec<(String, String)>,
    coverage: SearchCoverage,
}

impl PreparedText {
    /// One physical place, on pages whose printed numbers no other page has.
    fn names_one_place(&self, spans: &[QuoteSpan]) -> bool {
        let once = |label: &Option<String>| {
            label.is_some() && self.starts.iter().filter(|(_, other, _)| other == label).count() == 1
        };
        matches!(spans, [span] if once(&span.first) && once(&span.last))
    }

    /// Only after the complete comparison failed. Never pass a suggestion
    /// back as a verified span or print the attachment's words in a report.
    fn similar_pages(&self, quote: &str, cancel: &Cancellation) -> Option<Vec<String>> {
        if quote.contains(['[', '…']) || quote.contains("...") || quote.split_whitespace().count() < 4 {
            return None;
        }
        let mut labels = Vec::new();
        let mut found = false;
        for hit in self
            .words
            .quote_candidates(quote, MAX_PASSAGES, &|| cancel.is_cancelled())
        {
            let first = self.starts.partition_point(|(start, _, _)| *start <= hit.chars.start);
            let last = self.starts.partition_point(|(start, _, _)| *start < hit.chars.end);
            // Reader compares at most two consecutive, readable pages.
            if first == 0 || last > first + 1 || self.starts[first - 1].2 != self.starts[last - 1].2 {
                continue;
            }
            found = true;
            for (_, label, _) in &self.starts[first - 1..last] {
                if let Some(label) = label
                    && !labels.contains(label)
                {
                    labels.push(label.clone());
                }
            }
        }
        found.then_some(labels)
    }

    fn new(text: &DocumentText, cancel: &Cancellation) -> Result<Self, EngineError> {
        let mut whole = String::new();
        let mut starts = Vec::new();
        let mut edges = Vec::new();
        let mut at = 0;
        let mut coverage = SearchCoverage::default();
        let pages = bodies(text);
        let count = pages.len();
        for (index, (page, body)) in pages.into_iter().enumerate() {
            cancel.check()?;
            let label = page.and_then(|page| text.cite_page(page));
            let (from, to) = printed_number(body, label.as_deref());
            let start = whole.len();
            if index == 0 || index + 1 == count || page_body(body, label.as_deref()) {
                whole.extend(body.chars().skip(from).take(to.saturating_sub(from)));
            }
            // One physical break, including when the source already ended a line.
            whole.truncate(start + whole[start..].trim_end().len());
            let part = &whole[start..];
            coverage.record(ibis_sources::reading::has_searchable_text(part), true);
            starts.push((at, label, coverage.skipped));
            at += part.chars().count() + 1;
            if count > 1 {
                let head = part.char_indices().nth(512).map_or(part.len(), |(byte, _)| byte);
                let tail = part.char_indices().rev().nth(512).map_or(0, |(byte, _)| byte);
                edges.push((PageWords::query(&part[..head]), PageWords::query(&part[tail..])));
            }
            whole.push('\n');
        }
        let words = PageWords::try_new(&whole, || cancel.check())?;
        Ok(Self {
            words,
            starts,
            edges,
            coverage,
        })
    }
}

/// A head or footnote can interrupt the words. Report only a beginning,
/// never a range inferred by deleting the intervening text.
fn beginning(book: &PreparedText, quote: &str, cancel: &Cancellation) -> Result<Option<u32>, EngineError> {
    let query = PageWords::query(quote);
    let query = query.trim_end_matches(['.', ',', ';', ':']);
    let Some((first, _)) = query.split_once(' ') else {
        return Ok(None);
    };
    // Look for a break between whole words, with the rest of the quotation
    // on the next page. Never treat two stray words as the whole passage.
    let holds = |text: &str, part: &str| {
        text.match_indices(part).any(|(at, _)| {
            !text[..at].ends_with(char::is_alphanumeric) && !text[at + part.len()..].starts_with(char::is_alphanumeric)
        })
    };
    for (index, pair) in book.edges.windows(2).enumerate() {
        cancel.check()?;
        let before = &pair[0].1;
        let after = &pair[1].0;
        if !holds(before, first) {
            continue;
        }
        for (at, _) in query.match_indices(' ').take_while(|(at, _)| *at <= before.len()) {
            let opening = &query[..at];
            if !holds(before, opening) {
                break;
            }
            if holds(after, &query[at + 1..]) || (opening.contains(' ') && before.ends_with(opening)) {
                return Ok(u32::try_from(index + 1).ok());
            }
        }
    }
    Ok(None)
}

/// The result of looking for a quotation in a single PDF.
#[allow(dead_code, reason = "an ability may be removed")]
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub(crate) enum PassageVerdict {
    Unchecked,
    Inconclusive,
    NotFound,
    /// Only printed labels, never a PDF's physical page numbers.
    Found {
        pages: Option<String>,
    },
    Multiple,
}

/// Use the manuscript check's normalization, omissions and page boundaries.
/// Missing text rules out a negative verdict, even if other pages were readable.
#[allow(dead_code, reason = "an ability may be removed")]
pub(crate) fn check_passage(
    text: &DocumentText,
    quote: &str,
    cancel: &Cancellation,
) -> Result<PassageVerdict, EngineError> {
    use PassageVerdict::*;
    let book = PreparedText::new(text, cancel)?;
    let matches = quote_matches(&book, quote, cancel)?;
    Ok(match matches.as_slice() {
        [] if book.coverage.skipped > 0 || book.starts.is_empty() => Unchecked,
        [] => {
            // A running header can split a passage. The local check treats such
            // fragments and close matches as leads, never as exact quotations.
            let partial = beginning(&book, quote, cancel)?.is_some() || book.similar_pages(quote, cancel).is_some();
            cancel.check()?;
            if partial { Inconclusive } else { NotFound }
        }
        [span] => Found {
            pages: span.first.as_ref().zip(span.last.as_ref()).map(|(first, last)| {
                if first == last {
                    first.clone()
                } else {
                    format!("{first}–{last}")
                }
            }),
        },
        _ => Multiple,
    })
}

/// Both ends of each complete match, including the final phrase after an ellipsis.
fn quote_matches(book: &PreparedText, quote: &str, cancel: &Cancellation) -> Result<Vec<QuoteSpan>, EngineError> {
    const MAX_INSERTION_GAP: usize = 120;
    let mut query = PageWords::query(quote).replace("[...]", "...");
    // “…the coefficients.” closes the writer's sentence, not always the source's.
    if query
        .strip_suffix(['.', ',', ';', ':'])
        .is_some_and(|said| !said.ends_with('.'))
    {
        query.pop();
    }
    let words = &book.words;
    let starts = &book.starts;
    let stop = || cancel.is_cancelled();
    let mut found = Vec::new();
    // A bracket printed in the source is evidence too. Try it literally first.
    let edited = quote::without_insertions(&query);
    let literal = [query];
    for (phrases, editorial) in std::iter::once((literal.as_slice(), false)).chain(edited.as_deref().map(|q| (q, true)))
    {
        let parts: Vec<_> = phrases
            .iter()
            .flat_map(|phrase| phrase.split("...").enumerate())
            .map(|(i, part)| {
                (
                    i == 0 && editorial,
                    part.trim().trim_start_matches('(').trim_end_matches(')').trim(),
                )
            })
            .filter(|(_, part)| part.chars().any(char::is_alphanumeric))
            .collect();
        let Some(((_, first), rest)) = parts.split_first() else {
            continue;
        };
        let fits = |range: &std::ops::Range<usize>, first: bool, last: bool| {
            !((first || editorial) && words.inside_word(range.start)
                || (last || editorial) && words.inside_word(range.end))
        };
        for hit in words
            .matches_until(first, 0..usize::MAX, &stop)
            .filter(|hit| fits(&hit.bytes, true, rest.is_empty()))
        {
            cancel.check()?;
            let mut after = hit.chars.end;
            if rest.iter().enumerate().all(|(i, &(bounded, part))| {
                // A clarification can replace a short phrase. An ellipsis can span pages.
                let limit = if bounded {
                    after.saturating_add(MAX_INSERTION_GAP + 1)
                } else {
                    usize::MAX
                };
                words
                    .matches_until(part, after..limit, &stop)
                    .find(|m| fits(&m.bytes, false, i + 1 == rest.len()))
                    .inspect(|m| after = m.chars.end)
                    .is_some()
            }) {
                let page_at = |at| starts.partition_point(|(start, _, _)| *start <= at) - 1;
                let at = (page_at(hit.chars.start), page_at(after - 1));
                let (first, last) = (&starts[at.0], &starts[at.1]);
                if first.2 != last.2 {
                    continue;
                }
                let span = QuoteSpan {
                    at,
                    first: first.1.clone(),
                    last: last.1.clone(),
                };
                // Keep a second occurrence even on the same page, so the
                // locator cannot be rewritten as if the words were unique.
                if found.len() < 2 || !found.contains(&span) {
                    found.push(span);
                }
            }
        }
        cancel.check()?;
        if !found.is_empty() {
            break;
        }
    }
    Ok(found)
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

fn passage(text: &str, from: usize, to: usize) -> String {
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

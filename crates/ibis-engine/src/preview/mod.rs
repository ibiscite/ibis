//! Engine-side preview state. A host shares one pool across connections and
//! gives each connection its own session. Only a completed open may install a new view.
//! No methods here are exposed through public RPC, MCP, Word or shell dispatch.
mod cache;
mod comparison;
pub mod contract;
mod evidence;
mod jobs;
mod links;
pub(crate) mod offers;
pub(crate) mod reader;

use crate::{Cancellation, Engine, TextAvailability, request::ItemSelector};
use ibis_core::contract::{EngineError, Fingerprint, ItemRef};
use ibis_core::search::{Passage, PassageSearch};
use ibis_os::sync::MutexExt;
use ibis_sources::pdf::render::{MAX_WORDS_PAGES, OPEN_TIME, Renderer, Reply, Request};
use ibis_sources::zotero_local::{AnnotationPlace, ItemAnnotation};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

pub use cache::TileLease;
pub use evidence::{EvidenceRow, EvidenceTicket};
pub use ibis_sources::pdf::render::{
    Bookmark, ObjectBounds, PageInfo, PageText, PixelRect, PreviewChar, PreviewPlace, PreviewRect, PreviewRun,
    RenderError, Tile,
};
pub use jobs::{PreviewJob, PreviewResponse, PreviewSession, PreviewView};
pub(crate) use links::told;
pub use offers::QuoteSession;
pub(crate) use reader::{opening, said};

/// A native text selection, in the same reading order and coordinates as a PDF drag.
pub struct TranscriptSelection {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub text: String,
}

fn glyph_center(rect: PreviewRect) -> (i32, i32) {
    (rect.left.midpoint(rect.right), rect.top.midpoint(rect.bottom))
}

impl TranscriptSelection {
    /// Offsets count Unicode scalars. Generated spaces and line breaks may have no boxes.
    pub fn new(page: &PageText, range: std::ops::Range<usize>) -> Option<Self> {
        let chars = page.chars.get(range.clone())?;
        let mut bounds = chars.iter().filter_map(|c| c.rect.filter(|r| r.valid()));
        let first = bounds.next()?;
        let last = bounds.next_back().unwrap_or(first);
        let text = ibis_core::search::PageWords::selection(&page.text, range);
        (!text.is_empty()).then(|| Self {
            from: glyph_center(first),
            to: glyph_center(last),
            text,
        })
    }
}

/// Manual widths are in logical points. A fitted page can already be outside
/// the manual range, so reaching a limit must never reverse a zoom command.
pub fn zoom_width(width: i32, page_millipoints: i32, factor: f64) -> i32 {
    let page = f64::from(page_millipoints) / 1000.0;
    let next = (f64::from(width) * factor).clamp(page * 0.5, page * 4.0).round() as i32;
    if factor > 1.0 { next.max(width) } else { next.min(width) }
}

#[derive(Clone)]
pub enum PreviewTarget {
    File(PathBuf),
    Item {
        item: ItemSelector,
        attachment: Option<Fingerprint>,
    },
}

#[derive(Debug, Clone)]
pub struct PreviewAttachment {
    pub id: Fingerprint,
    pub title: Option<String>,
    pub availability: TextAvailability,
}

/// The attachment is stable across edits. The content digest identifies the
/// bytes in the child. Neither is an attachment ID suitable for quoting.
#[derive(Debug, Clone)]
pub struct PreviewSource {
    /// Attachment identity for finding an already open Reader window.
    pub identity: Fingerprint,
    /// Switcher token for this library revision. A standalone file has none.
    pub selected: Option<Fingerprint>,
    pub reference: Option<ItemRef>,
    pub library_revision: Option<Fingerprint>,
    pub title: Option<String>,
    pub cite: Option<Fingerprint>,
    pub authors: Option<String>,
    pub year: Option<String>,
    pub path: PathBuf,
    pub stamp: Option<ibis_sources::pdf::PdfStamp>,
    pub attachments: Vec<PreviewAttachment>,
}

impl PreviewSource {
    pub(crate) fn place_key(&self) -> Fingerprint {
        if self.selected.is_none() {
            // The place store scopes this key to the revision, even when the file moves.
            Fingerprint::of_bytes(b"ibis standalone pdf")
        } else {
            self.identity.clone()
        }
    }
}

#[derive(Clone)]
pub struct PreviewDocument {
    pub source: PreviewSource,
    pub revision: Fingerprint,
    pub pages: u32,
    // A failed first page should not prevent viewing the remaining pages.
    pub first: Result<PageInfo, RenderError>,
    pub at: Option<u32>,
    pub hit: Option<contract::PreviewHit>,
    /// How the look for a search's words went, when it was for them.
    pub sought: Option<Sought>,
    /// The number each page shows, read when a printed page was asked for.
    pub shown: Option<Vec<Option<String>>>,
    /// The page at the count asked for, when only its own text carries that number.
    pub counted: Option<(u32, String)>,
}

/// How the look for a search's words in a PDF went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sought {
    /// How many pages answer the search equally well.
    pub pages: u32,
    /// Whether every page could be read in time.
    pub whole: bool,
}

/// How long opening a PDF may look for a search's words. The first page waits for it.
const PASSAGE_TIME: Duration = Duration::from_secs(4);

/// The pages that show the number `printed`, whether or not a citation can carry it.
pub(super) fn pages_shown<'a>(shown: &'a [Option<String>], printed: &str) -> impl Iterator<Item = u32> + 'a {
    let printed = printed.trim().to_lowercase();
    (1..)
        .zip(shown)
        .filter(move |(_, label)| label.as_ref().is_some_and(|label| label.to_lowercase() == printed))
        .map(|(page, _)| page)
}

impl PreviewDocument {
    /// This document with what its reference says now. It looks again only
    /// after the library changed.
    fn current(self: &Arc<Self>, engine: &Engine) -> Result<Arc<Self>, EngineError> {
        if self.source.selected.is_some() && self.source.library_revision != Some(engine.reader_revision()?) {
            let mut next = Self::clone(self);
            next.source = engine.current_source(&self.source)?;
            return Ok(Arc::new(next));
        }
        Ok(self.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewError {
    Source(EngineError),
    File(TextAvailability),
    NoPdf,
    Renderer(RenderError),
    Stale,
    Cache,
    Scan,
}

/// What opening a PDF had found when it stopped. A failure is told from this
/// alone, so it speaks of the reference and the file that were really tried,
/// also when the drive stopped answering halfway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Tried {
    pub title: Option<String>,
    pub zotero: Option<String>,
    pub web: Option<String>,
    pub library_file: Option<std::path::PathBuf>,
    pub file: Option<std::path::PathBuf>,
}

impl From<RenderError> for PreviewError {
    fn from(error: RenderError) -> Self {
        Self::Renderer(error)
    }
}
impl From<EngineError> for PreviewError {
    fn from(error: EngineError) -> Self {
        Self::Source(error)
    }
}

/// The pages without text to recognize. Recognition has no geometry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scans {
    Leave,
    /// Only whole pages inside a text selection.
    Inside,
    All,
}

pub enum PreviewWork {
    Open(PreviewTarget),
    OpenLocation(crate::QuoteLocation),
    /// Recheck a single-page quotation against the Reader's own snapshot.
    /// It must identify one passage. Use a longer quotation if the words repeat.
    OpenQuote {
        attachment: String,
        pdf_page: u32,
        quote: String,
    },
    /// Read the library again, then recheck a saved row like any quotation.
    OpenEvidence {
        row: EvidenceRow,
        library: Option<crate::settings::LibrarySetting>,
        profile: Option<String>,
    },
    OpenConfigured {
        target: PreviewTarget,
        printed: Option<String>,
        quote: Option<String>,
        /// The words of the search that found this PDF.
        passage: Option<Passage>,
        library: Option<crate::settings::LibrarySetting>,
        profile: Option<String>,
    },
    Link(Box<reader::link::Task>),
    /// What was marked in this PDF where its reference is kept.
    Highlights(Box<PreviewSource>),
    Contents,
    ReadPage(u32),
    /// The printed page numbers of a PDF with this many pages.
    Labels(u32),
    /// The label of every page, whether or not a citation can carry it.
    Shown,
    Inspect {
        start: u32,
        end: u32,
        text: bool,
        scans: Scans,
    },
    Page(u32),
    Outline,
    Text(u32),
    Objects(u32),
    Print(Option<Vec<u32>>),
    Tile {
        tile: Tile,
        prefetch: bool,
    },
}

pub enum PreviewResult {
    Opened(Arc<PreviewDocument>),
    NoLink,
    Restored {
        doc: Arc<PreviewDocument>,
        binding: reader::link::Binding,
    },
    Link(Box<reader::link::Dialog>),
    Highlights(Vec<(ItemAnnotation, Vec<contract::PreviewSelectionPage>)>),
    /// The citation, and the page it began on.
    Cited(Box<contract::PreviewReply>, reader::Made),
    Page(PageInfo),
    Outline(Vec<Bookmark>),
    Contents {
        entries: Vec<Bookmark>,
        inferred: bool,
    },
    Text(PageText),
    Objects(Vec<ObjectBounds>),
    /// Closed, because Windows refuses to print a file that is still open for writing.
    Print(ibis_os::scratch::Scratch),
    Tile(TileLease),
    Reading(PageInfo, Option<PageText>, String),
    Labels(Vec<Option<String>>),
    Shown(Vec<Option<String>>),
    Inspected(Vec<(PageInfo, Option<PageText>)>),
}

pub struct PreviewPool {
    shared: Arc<Shared>,
    queue: jobs::Queue,
}

struct Shared {
    program: PathBuf,
    documents: Mutex<HashMap<String, Weak<Document>>>,
    cache: Arc<Mutex<cache::Cache>>,
}

struct Document {
    revision: Fingerprint,
    snapshot: Arc<Vec<u8>>,
    cache: Arc<Mutex<cache::Cache>>,
    renderer: Mutex<Option<Renderer>>,
}

impl Drop for Document {
    fn drop(&mut self) {
        self.cache.recover_lock().release(&self.revision);
    }
}

impl PreviewPool {
    /// `program` is the trusted Ibis executable, selected by the host.
    pub fn new(program: PathBuf) -> std::io::Result<Self> {
        Ok(Self {
            shared: Arc::new(Shared {
                program,
                documents: Mutex::default(),
                cache: Arc::new(Mutex::new(cache::Cache::new(cache::CAP)?)),
            }),
            queue: jobs::Queue::default(),
        })
    }

    pub fn session(&self, engine: &Engine) -> PreviewSession {
        PreviewSession::new(engine.clone(), self.shared.clone(), self.queue.clone())
    }
}

#[derive(Default)]
struct OpenAt<'a> {
    printed: Option<&'a str>,
    quote: Option<&'a str>,
    quote_attachment: Option<&'a str>,
    passage: Option<&'a Passage>,
    /// Only a quote requires a match on this specific physical page.
    pdf_page: Option<u32>,
}

impl Shared {
    fn open(
        &self,
        engine: &Engine,
        target: PreviewTarget,
        OpenAt {
            printed,
            quote,
            quote_attachment,
            passage,
            pdf_page,
        }: OpenAt<'_>,
        tried: &Mutex<Tried>,
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<(Arc<Document>, PreviewDocument), PreviewError> {
        let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
        let (source, revision, bytes) = engine.preview_snapshot_noting(target, quote_attachment, tried, cancel)?;
        let bytes = Arc::new(bytes);
        if stopped() {
            cancel.check()?;
            return Err(RenderError::Timeout.into());
        }
        let document = {
            let mut docs = self.documents.recover_lock();
            docs.retain(|_, doc| doc.strong_count() > 0);
            // A cancelled exchange can leave a snapshot with no live child.
            // Bound the retained PDF bytes even in that state.
            if docs.len() >= 4 && !docs.contains_key(revision.as_str()) {
                return Err(RenderError::Busy.into());
            }
            let slot = docs.entry(revision.as_str().to_owned()).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let doc = Arc::new(Document {
                    revision: revision.clone(),
                    snapshot: bytes.clone(),
                    cache: self.cache.clone(),
                    renderer: Mutex::default(),
                });
                *slot = Arc::downgrade(&doc);
                doc
            })
        };
        let mut guard = document.renderer.recover_lock();
        if guard.is_none() {
            *guard = Some(Renderer::open(&self.program, document.snapshot.clone(), &stopped)?);
        }
        let renderer = guard.as_mut().ok_or(PreviewError::Stale)?;
        let pages = renderer.pages();
        let first = page(renderer, 1, &stopped);
        let shown = printed.and_then(|_| match renderer.call(Request::Labels, &stopped).ok()?.reply {
            Reply::Labels(labels) => Some(labels),
            _ => None,
        });
        cancel.check()?;
        let at = pdf_page.or_else(|| {
            printed.zip(shown.as_ref()).and_then(|(printed, shown)| {
                let mut pages = pages_shown(shown, printed);
                pages.next().filter(|_| pages.next().is_none())
            })
        });
        let counted = printed.filter(|_| at.is_none()).and_then(|printed| {
            let printed = printed.trim();
            let page = printed.parse().ok().filter(|page| (1..=pages).contains(page))?;
            let Reply::Text(words) = renderer.call(Request::Text(page), &stopped).ok()?.reply else {
                return None;
            };
            let all = (0, words.text.chars().count());
            let carries = crate::service::reading::printed_number(&words.text, Some(printed)) != all;
            carries.then(|| (page, printed.to_owned()))
        });
        if pdf_page.is_some_and(|page| !(1..=pages).contains(&page)) {
            return Err(PreviewError::Stale);
        }
        let hit = quote.zip(at).and_then(|(quote, n)| {
            let Reply::Text(text) = renderer.call(Request::Text(n), &stopped).ok()?.reply else {
                return None;
            };
            reader::quote_hit(n, &text, quote, pdf_page.is_some())
        });
        if pdf_page.is_some() && hit.is_none() {
            return Err(PreviewError::Stale);
        }
        let found = passage.map(|passage| {
            // The page already cited is the one, if it has the words.
            let preferred = passage
                .source
                .as_ref()
                .and_then(|(_, n)| *n)
                .filter(|&n| n > 0 && n <= pages)
                .or(at);
            let on = preferred.and_then(|n| match renderer.call(Request::Text(n), &stopped).ok()?.reply {
                Reply::Text(text) => reader::passage_hit(n, &text, passage),
                _ => None,
            });
            if on.is_some() {
                return (Sought { pages: 1, whole: true }, on);
            }
            let until = deadline.min(Instant::now() + PASSAGE_TIME);
            seek(renderer, passage, &stopped, until)
        });
        let (sought, hit) = found.map_or((None, hit), |(sought, hit)| (Some(sought), hit));
        drop(guard);
        cancel.check()?;
        Ok((
            document,
            PreviewDocument {
                source,
                revision,
                pages,
                first,
                at,
                hit,
                sought,
                shown,
                counted,
            },
        ))
    }
}

/// Reads the pages in order for the best place that has the words. Of places
/// that answer the search equally well it takes the first.
fn seek(
    renderer: &mut Renderer,
    passage: &Passage,
    stopped: &dyn Fn() -> bool,
    until: Instant,
) -> (Sought, Option<contract::PreviewHit>) {
    let mut search = PassageSearch::new(passage);
    let last = renderer.pages();
    for from in (1..=last).step_by(MAX_WORDS_PAGES as usize) {
        let pages = Request::Words(from, last.min(from + MAX_WORDS_PAGES - 1));
        let reply = (!stopped() && Instant::now() < until).then(|| renderer.call(pages, stopped));
        let Some(Ok(Reply::Words(pages))) = reply.map(|reply| reply.map(|output| output.reply)) else {
            search.miss();
            break;
        };
        for (n, text) in (from..).zip(pages) {
            match text {
                Some(text) => search.read(n, &text),
                None => search.miss(),
            }
        }
    }
    let (best, pages, whole) = search.end();
    let hit = best.and_then(|n| match renderer.call(Request::Text(n), stopped).ok()?.reply {
        Reply::Text(text) => reader::passage_hit(n, &text, passage),
        _ => None,
    });
    let pages = if hit.is_some() { pages } else { 0 };
    (Sought { pages, whole }, hit)
}

fn page(renderer: &mut Renderer, n: u32, stopped: &dyn Fn() -> bool) -> Result<PageInfo, RenderError> {
    match renderer.call(Request::Page(n), stopped)?.reply {
        Reply::Page(info) => Ok(info),
        _ => Err(RenderError::Damaged),
    }
}

impl Document {
    /// Where a mark is drawn in this PDF. A page it no longer has draws nothing.
    fn places(&self, mark: &ItemAnnotation, stopped: &dyn Fn() -> bool) -> Vec<contract::PreviewSelectionPage> {
        let drawn = |place: &AnnotationPlace| {
            // One page at a time, so reading the PDF goes on between them.
            let mut renderer = self.renderer.recover_lock();
            let request = Request::Places(place.page, place.rects.clone());
            match renderer.as_mut()?.call(request, stopped).ok()?.reply {
                Reply::Places(rects) if !rects.is_empty() => Some(contract::PreviewSelectionPage {
                    page: place.page,
                    rects,
                }),
                _ => None,
            }
        };
        mark.places.iter().filter_map(drawn).collect()
    }

    fn labels(&self, engine: &Engine, pages: u32, stopped: &dyn Fn() -> bool) -> Vec<Option<String>> {
        engine
            .pdf_reader()
            .and_then(|reader| reader.snapshot_labels(self.snapshot.clone(), stopped).ok())
            .filter(|pdf| pdf.pages == pages)
            .and_then(|pdf| pdf.labels)
            .unwrap_or_default()
    }

    fn run(
        &self,
        task: PreviewWork,
        engine: &Engine,
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<PreviewResult, PreviewError> {
        cancel.check()?;
        if matches!(task, PreviewWork::Print(None)) {
            return stage_print(&self.snapshot, cancel);
        }
        if let PreviewWork::Link(job) = task {
            let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
            let result = job.run(engine, cancel, deadline, || {
                engine
                    .pdf_reader()?
                    .snapshot_details(self.snapshot.clone(), &stopped)
                    .ok()
            })?;
            return Ok(result);
        }
        if let PreviewWork::Highlights(source) = task {
            let marked = engine.marked(&source, cancel)?;
            let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
            let found = marked.into_iter().map(|mark| {
                let places = self.places(&mark, &stopped);
                (mark, places)
            });
            return Ok(PreviewResult::Highlights(found.collect()));
        }
        if let PreviewWork::Labels(pages) = task {
            let labels = self.labels(engine, pages, &|| cancel.is_cancelled() || Instant::now() >= deadline);
            cancel.check()?;
            return Ok(PreviewResult::Labels(labels));
        }
        let mut guard = self.renderer.recover_lock();
        let renderer = guard.as_mut().ok_or(PreviewError::Stale)?;
        cancel.check()?;
        let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
        let request = match task {
            PreviewWork::Link(_)
            | PreviewWork::Highlights(_)
            | PreviewWork::Labels(_)
            | PreviewWork::Open(_)
            | PreviewWork::OpenQuote { .. }
            | PreviewWork::OpenEvidence { .. }
            | PreviewWork::OpenLocation(_)
            | PreviewWork::OpenConfigured { .. }
            | PreviewWork::Print(None) => {
                return Err(PreviewError::Stale);
            }
            PreviewWork::Print(Some(pages)) => {
                let output = renderer.call(Request::Export(pages), &stopped)?;
                return stage_print(&output.bytes, cancel);
            }
            PreviewWork::ReadPage(n) => {
                let info = page(renderer, n, &stopped)?;
                let Reply::Text(words) = renderer.call(Request::Text(n), &stopped)?.reply else {
                    return Err(RenderError::Page.into());
                };
                return Ok(PreviewResult::Reading(info, Some(words), String::new()));
            }
            PreviewWork::Contents => {
                let Reply::Outline(entries) = renderer.call(Request::Outline, &stopped)?.reply else {
                    return Err(RenderError::Damaged.into());
                };
                if !entries.is_empty() {
                    return Ok(PreviewResult::Contents {
                        entries,
                        inferred: false,
                    });
                }
                // Keep inferred contents responsive on a long document. The
                // native window can still jump and search throughout the PDF.
                let mut entries = Vec::new();
                let mut first_lines = Vec::new();
                let mut sampled = 0;
                let until = Instant::now() + Duration::from_millis(450);
                let running = || stopped() || Instant::now() >= until;
                for n in 1..=renderer.pages() {
                    if running() || entries.len() >= 256 {
                        break;
                    }
                    sampled = n;
                    if let Ok(output) = renderer.call(Request::Text(n), &stopped)
                        && let Reply::Text(words) = output.reply
                    {
                        inferred_headings(n, &words, &mut entries, &mut first_lines);
                    }
                }
                trim_running_heads(&mut entries, &first_lines, sampled);
                return Ok(PreviewResult::Contents {
                    entries,
                    inferred: true,
                });
            }
            PreviewWork::Inspect { start, end, text, .. } => {
                let mut pages = Vec::new();
                for n in start..=end {
                    cancel.check()?;
                    let Ok(info) = page(renderer, n, &stopped) else {
                        continue;
                    };
                    let words = if text {
                        match renderer.call(Request::Text(n), &stopped) {
                            Ok(output) => match output.reply {
                                Reply::Text(words) => Some(words),
                                _ => None,
                            },
                            Err(RenderError::Page | RenderError::ImageTooLarge | RenderError::ResourceLimit) => None,
                            Err(error) => return Err(error.into()),
                        }
                    } else {
                        None
                    };
                    pages.push((info, words));
                }
                return Ok(PreviewResult::Inspected(pages));
            }
            PreviewWork::Page(n) => Request::Page(n),
            PreviewWork::Shown => Request::Labels,
            PreviewWork::Outline => Request::Outline,
            PreviewWork::Text(n) => Request::Text(n),
            PreviewWork::Objects(n) => Request::Objects(n),
            PreviewWork::Tile { tile, .. } => {
                let info = page(renderer, tile.page, &stopped)?;
                let (_, clip) = tile.layout(&info)?;
                let key = cache::Key {
                    revision: self.revision.clone(),
                    renderer: "pdfium-8206-bgra-v1",
                    tile: Tile {
                        clip: Some(clip),
                        ..tile
                    },
                    rotation: info.rotation,
                };
                if let Some(hit) = self.cache.recover_lock().get(&key) {
                    return Ok(PreviewResult::Tile(hit));
                }
                let out = renderer.call(Request::Tile(key.tile), &stopped)?;
                cancel.check()?;
                let lease = self.cache.recover_lock().put(key, clip, &out.bytes)?;
                return Ok(PreviewResult::Tile(lease));
            }
        };
        Ok(match renderer.call(request, &stopped)?.reply {
            Reply::Page(info) => PreviewResult::Page(info),
            Reply::Labels(labels) => PreviewResult::Shown(labels),
            Reply::Outline(outline) => PreviewResult::Outline(outline),
            Reply::Text(text) => PreviewResult::Text(text),
            Reply::Objects(objects) => PreviewResult::Objects(objects),
            _ => return Err(RenderError::Damaged.into()),
        })
    }
}

const PRINTS: ibis_os::scratch::Area = ibis_os::scratch::Area::files("ibis-print-", |name| name == PRINT_FILE);
const PRINT_FILE: &str = "print.pdf";

pub(crate) fn recover() {
    cache::TILES.recover(&cache::root());
    PRINTS.recover(&std::env::temp_dir());
}

fn stage_print(bytes: &[u8], cancel: &Cancellation) -> Result<PreviewResult, PreviewError> {
    use std::io::Write as _;
    let owner = PRINTS.create(&std::env::temp_dir()).map_err(|_| PreviewError::Cache)?;
    let mut file =
        ibis_os::atomic_file::create_private(&owner.path().join(PRINT_FILE)).map_err(|_| PreviewError::Cache)?;
    for chunk in bytes.chunks(64 * 1024) {
        cancel.check()?;
        file.write_all(chunk).map_err(|_| PreviewError::Cache)?;
    }
    drop(file);
    Ok(PreviewResult::Print(owner))
}

// Only the first line can be a running head. Keep a chapter of the same name.
fn trim_running_heads(entries: &mut Vec<Bookmark>, first_lines: &[(usize, i32)], pages: u32) {
    if pages < 3 {
        return;
    }
    let mut counts = HashMap::new();
    for &(index, size) in first_lines {
        let entry = &entries[index];
        let key = (entry.title.as_str(), entry.place.y, size);
        let (_, sides) = counts.entry(key).or_insert((index, [0u32; 2]));
        sides[(entry.place.page % 2) as usize] += 1;
    }
    // Two occurrences alone could be chapters. Look for a complete alternating
    // pattern with a separate heading under each head in a short sample.
    let alternating = first_lines.len() == pages as usize
        && first_lines.iter().enumerate().all(|(n, &(index, size))| {
            let entry = &entries[index];
            let other = &entries[first_lines[n % 2].0];
            entry.title == other.title
                && entry.place.y == entries[first_lines[0].0].place.y
                && size == first_lines[0].1
                && entries.get(index + 1).is_some_and(|next| {
                    next.place.page == entry.place.page && next.place.y > entry.place.y && next.title != entry.title
                })
        });
    let mut remove = vec![false; entries.len()];
    for &(index, size) in first_lines {
        let entry = &entries[index];
        let (first, sides) = counts[&(entry.title.as_str(), entry.place.y, size)];
        let total = sides[0] + sides[1];
        let side = entry.place.page % 2;
        let on_side = sides[side as usize];
        remove[index] = index != first
            && (alternating || total >= 3 && total * 2 > pages || on_side >= 3 && on_side * 2 > (pages + side) / 2);
    }
    let mut remove = remove.into_iter();
    entries.retain(|_| remove.next() != Some(true));
}

fn inferred_headings(page: u32, words: &PageText, entries: &mut Vec<Bookmark>, first_lines: &mut Vec<(usize, i32)>) {
    let mut fonts: Vec<_> = words
        .chars
        .iter()
        .map(|ch| ch.font_size)
        .filter(|size| *size > 0)
        .collect();
    if fonts.is_empty() {
        return;
    }
    let middle = fonts.len() / 2;
    let (_, median, _) = fonts.select_nth_unstable(middle);
    let threshold = i64::from(*median) * 6 / 5;
    let text: Vec<_> = words.text.chars().collect();
    for run in &words.runs {
        let start = run.start as usize;
        let end = run.end as usize;
        if words
            .chars
            .get(start)
            .is_some_and(|ch| i64::from(ch.font_size) >= threshold)
            && let Some(line) = text.get(start..end)
        {
            let title: String = line.iter().collect::<String>().trim().to_owned();
            if (3..=120).contains(&title.len()) && title.chars().any(char::is_alphabetic) {
                if text[..start].iter().all(|ch| ch.is_whitespace()) {
                    first_lines.push((entries.len(), words.chars[start].font_size));
                }
                entries.push(Bookmark {
                    title,
                    level: 1,
                    place: PreviewPlace { page, y: run.rect.top },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;

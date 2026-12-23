//! Engine-side preview state. A host shares one pool across connections and
//! gives each connection its own session. Only a completed open may install a new view.
//! No methods here are exposed through public RPC, MCP, Word or shell dispatch.
mod cache;
pub mod contract;
mod jobs;
mod links;
pub(crate) mod passages;
pub(crate) mod shell;

use crate::{Cancellation, Engine, TextAvailability, request::ItemSelector};
use ibis_core::contract::{EngineError, Fingerprint, ItemRef};
use ibis_os::sync::MutexExt;
use ibis_sources::pdf::render::{OPEN_TIME, Renderer, Reply, Request};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Instant,
};

pub use cache::TileLease;
pub use ibis_sources::pdf::render::{
    Bookmark, ObjectBounds, PageInfo, PageText, PixelRect, PreviewChar, PreviewPlace, PreviewRect, PreviewRun,
    RenderError, Tile,
};
pub use jobs::{PreviewJob, PreviewResponse, PreviewSession, PreviewView};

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
    /// Read already when a printed page was asked for.
    pub labels: Option<PageLabels>,
}

/// The page labels of the whole PDF, one entry for each page or none at all.
#[derive(Clone, Default)]
pub struct PageLabels {
    /// Those a citation can carry: each names one page.
    pub citable: Vec<Option<String>>,
    /// As the file has them.
    pub all: Vec<Option<String>>,
}

#[cfg(test)]
impl From<Vec<Option<String>>> for PageLabels {
    fn from(labels: Vec<Option<String>>) -> Self {
        Self {
            citable: labels.clone(),
            all: labels,
        }
    }
}

impl From<ibis_sources::pdf::PdfDocument> for PageLabels {
    fn from(pdf: ibis_sources::pdf::PdfDocument) -> Self {
        Self {
            citable: pdf.labels.unwrap_or_default(),
            all: pdf.all_labels.unwrap_or_default(),
        }
    }
}

impl PreviewDocument {
    fn attachment_current(&self, engine: &Engine) -> Result<bool, EngineError> {
        let (Some(_), Some(item)) = (&self.source.selected, &self.source.reference) else {
            return Ok(true);
        };
        Ok(self.source.library_revision.as_ref() == Some(&engine.reader_generation(&item.library)?))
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

pub enum PreviewWork {
    Open(PreviewTarget),
    OpenConfigured {
        target: PreviewTarget,
        printed: Option<String>,
        quote: Option<String>,
        library: Option<(
            std::path::PathBuf,
            Option<crate::settings::LibrarySetting>,
            crate::LibraryView,
        )>,
        profile: Option<String>,
    },
    Link(Box<shell::link::Task>),
    Contents,
    ReadPage(u32),
    /// The printed page numbers of a PDF with this many pages.
    Labels(u32),
    Inspect {
        start: u32,
        end: u32,
        text: bool,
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
        binding: shell::link::Binding,
    },
    Link(Box<shell::link::Dialog>),
    /// The citation, and the page it began on.
    Cited(Box<contract::PreviewReply>, Option<u32>),
    Page(PageInfo),
    Outline(Vec<Bookmark>),
    Contents {
        entries: Vec<Bookmark>,
        inferred: bool,
    },
    Text(PageText),
    Objects(Vec<ObjectBounds>),
    /// Closed, because Windows refuses to print a file that is still open for writing.
    Print(tempfile::TempPath),
    Tile(TileLease),
    Reading(PageInfo, Option<PageText>, String),
    Labels(PageLabels),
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

impl Shared {
    fn open(
        &self,
        engine: &Engine,
        target: PreviewTarget,
        printed: Option<&str>,
        quote: Option<&str>,
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<(Arc<Document>, PreviewDocument), PreviewError> {
        let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
        let (source, revision, bytes) = engine.preview_snapshot(target, cancel)?;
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
        // The bounded labels-only child checks the entire number tree,
        // including duplicates beyond the pages the user has seen.
        let labels = printed.and_then(|_| {
            ibis_sources::pdf::PdfReader::new(self.program.clone())
                .snapshot_labels(document.snapshot.clone(), &stopped)
                .ok()
                .filter(|pdf| pdf.pages == pages)
                .map(PageLabels::from)
        });
        let at = printed.zip(labels.as_ref()).and_then(|(printed, labels)| {
            let mut matches = labels
                .citable
                .iter()
                .enumerate()
                .filter(|(_, v)| v.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(printed)));
            let n = matches.next()?.0 as u32 + 1;
            if matches.next().is_some() {
                return None;
            }
            let display = page(renderer, n, &stopped).ok()?.label?;
            display.eq_ignore_ascii_case(printed).then_some(n)
        });
        let hit = quote.zip(at).and_then(|(quote, n)| {
            let Reply::Text(text) = renderer.call(Request::Text(n), &stopped).ok()?.reply else {
                return None;
            };
            shell::quote_hit(n, &text, quote)
        });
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
                labels,
            },
        ))
    }
}

fn page(renderer: &mut Renderer, n: u32, stopped: &dyn Fn() -> bool) -> Result<PageInfo, RenderError> {
    match renderer.call(Request::Page(n), stopped)?.reply {
        Reply::Page(info) => Ok(info),
        _ => Err(RenderError::Damaged),
    }
}

impl Document {
    fn labels(&self, engine: &Engine, pages: u32, stopped: &dyn Fn() -> bool) -> PageLabels {
        engine
            .pdf_reader()
            .and_then(|reader| reader.snapshot_labels(self.snapshot.clone(), stopped).ok())
            .filter(|pdf| pdf.pages == pages)
            .map(PageLabels::from)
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
            | PreviewWork::Labels(_)
            | PreviewWork::Open(_)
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
                if !words.text.trim().is_empty() {
                    return Ok(PreviewResult::Reading(info, Some(words), String::new()));
                }
                let scan = engine
                    .pdf_reader()
                    .and_then(|reader| reader.recognize_snapshot(self.snapshot.clone(), n, &stopped).ok())
                    .filter(|s| !s.trim().is_empty() && s.len() <= 256 * 1024)
                    .ok_or(PreviewError::Scan)?;
                cancel.check()?;
                return Ok(PreviewResult::Reading(info, None, scan));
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
                let until = Instant::now() + std::time::Duration::from_millis(450);
                let running = || stopped() || Instant::now() >= until;
                for n in 1..=renderer.pages() {
                    if running() || entries.len() >= 256 {
                        break;
                    }
                    if let Ok(output) = renderer.call(Request::Text(n), &stopped)
                        && let Reply::Text(words) = output.reply
                    {
                        inferred_headings(n, &words, &mut entries);
                    }
                }
                return Ok(PreviewResult::Contents {
                    entries,
                    inferred: true,
                });
            }
            PreviewWork::Inspect { start, end, text } => {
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
            Reply::Outline(outline) => PreviewResult::Outline(outline),
            Reply::Text(text) => PreviewResult::Text(text),
            Reply::Objects(objects) => PreviewResult::Objects(objects),
            _ => return Err(RenderError::Damaged.into()),
        })
    }
}

fn stage_print(bytes: &[u8], cancel: &Cancellation) -> Result<PreviewResult, PreviewError> {
    use std::io::Write as _;
    let mut file = tempfile::Builder::new()
        .prefix("ibis-print-")
        .suffix(".pdf")
        .tempfile()
        .map_err(|_| PreviewError::Cache)?;
    for chunk in bytes.chunks(64 * 1024) {
        cancel.check()?;
        file.write_all(chunk).map_err(|_| PreviewError::Cache)?;
    }
    Ok(PreviewResult::Print(file.into_temp_path()))
}

fn inferred_headings(page: u32, words: &PageText, entries: &mut Vec<Bookmark>) {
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

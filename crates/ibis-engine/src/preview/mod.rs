//! Engine-side preview state. A host shares one pool across connections and
//! gives each connection its own session. Only a poll may install a new view.
//! No methods here are exposed through public RPC, MCP, Word or shell dispatch.
mod cache;
mod jobs;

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
    Bookmark, ObjectBounds, PageInfo, PageText, PixelRect, PreviewPlace, PreviewRect, RenderError, Tile,
};
pub use jobs::{PreviewJob, PreviewResponse, PreviewSession, PreviewView};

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

/// Identity stays stable across edits. The content digest below identifies the
/// bytes in the child. Neither is an attachment ID suitable for quoting.
#[derive(Debug, Clone)]
pub struct PreviewSource {
    pub identity: Fingerprint,
    /// Switcher token for this library revision. A standalone file has none.
    pub selected: Option<Fingerprint>,
    pub reference: Option<ItemRef>,
    pub library_revision: Option<Fingerprint>,
    pub title: Option<String>,
    pub attachments: Vec<PreviewAttachment>,
}

pub struct PreviewDocument {
    pub source: PreviewSource,
    pub revision: Fingerprint,
    pub pages: u32,
    // A failed first page should not prevent viewing the remaining pages.
    pub first: Result<PageInfo, RenderError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewError {
    Source(EngineError),
    File(TextAvailability),
    NoPdf,
    Renderer(RenderError),
    Stale,
    Cache,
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
    Page(u32),
    Outline,
    Text(u32),
    Objects(u32),
    Tile { tile: Tile, prefetch: bool },
}

pub enum PreviewResult {
    Opened(Arc<PreviewDocument>),
    Page(PageInfo),
    Outline(Vec<Bookmark>),
    Text(PageText),
    Objects(Vec<ObjectBounds>),
    Tile(TileLease),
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
        cancel: &Cancellation,
        deadline: Instant,
    ) -> Result<(Arc<Document>, PreviewDocument), PreviewError> {
        let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
        let (source, bytes) = engine.preview_snapshot(target, cancel)?;
        let revision = Fingerprint::of_bytes(&bytes);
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
                    cache: self.cache.clone(),
                    renderer: Mutex::default(),
                });
                *slot = Arc::downgrade(&doc);
                doc
            })
        };
        let mut guard = document.renderer.recover_lock();
        if guard.is_none() {
            *guard = Some(Renderer::open(&self.program, Arc::new(bytes), &stopped)?);
        }
        let renderer = guard.as_mut().ok_or(PreviewError::Stale)?;
        let pages = renderer.pages();
        let first = page(renderer, 1, &stopped);
        drop(guard);
        cancel.check()?;
        Ok((
            document,
            PreviewDocument {
                source,
                revision,
                pages,
                first,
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
    fn run(&self, task: PreviewWork, cancel: &Cancellation) -> Result<PreviewResult, PreviewError> {
        let mut guard = self.renderer.recover_lock();
        let renderer = guard.as_mut().ok_or(PreviewError::Stale)?;
        cancel.check()?;
        let stopped = || cancel.is_cancelled();
        let request = match task {
            PreviewWork::Open(_) => return Err(PreviewError::Stale),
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

#[cfg(test)]
mod tests;

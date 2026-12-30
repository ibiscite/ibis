//! A cache entry owns its private file. A decoder's lease pins that entry
//! through eviction, closing the view and even dropping the session.
use super::*;
use ibis_os::scratch::{Area, Scratch};
use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};
use tempfile::TempPath;

pub(super) const CAP: usize = 256 * 1024 * 1024;
const MAX_FILES: usize = 4096;
pub(super) const TILES: Area = Area::files("ibis-tiles-", |name| {
    Path::new(name).extension().is_some_and(|ext| ext == "bgra")
});

pub(super) fn root() -> PathBuf {
    crate::identity::cache_dir()
        .filter(|_| !cfg!(test) && !crate::settings::test_profile())
        .map_or_else(std::env::temp_dir, |base| base.join("preview-tiles"))
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub revision: Fingerprint,
    pub renderer: &'static str,
    pub tile: Tile,
    pub rotation: u16,
}

struct File {
    path: TempPath,
    _directory: Arc<Scratch>,
    used: Arc<AtomicUsize>,
    size: usize,
}

impl Drop for File {
    fn drop(&mut self) {
        self.used.fetch_sub(self.size, Ordering::Release);
    }
}

/// Raw opaque BGRA, top-down, exactly width * 4 bytes per row. Drop only
/// after the consumer has finished reading the file.
#[derive(Clone)]
pub struct TileLease {
    file: Arc<File>,
    pub clip: PixelRect,
}

impl TileLease {
    pub fn path(&self) -> &Path {
        &self.file.path
    }
}

pub(super) struct Cache {
    dir: Arc<Scratch>,
    entries: VecDeque<(Key, TileLease)>,
    used: Arc<AtomicUsize>,
    cap: usize,
}

impl Cache {
    pub fn new(cap: usize) -> std::io::Result<Self> {
        Self::new_in(cap, &root())
    }

    pub(super) fn new_in(cap: usize, root: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(root)?;
        TILES.recover(root);
        Ok(Self {
            dir: Arc::new(TILES.create(root)?),
            entries: VecDeque::new(),
            used: Arc::default(),
            cap,
        })
    }

    pub fn get(&mut self, key: &Key) -> Option<TileLease> {
        let index = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(index)?;
        let lease = entry.1.clone();
        self.entries.push_back(entry);
        Some(lease)
    }

    pub fn put(&mut self, key: Key, clip: PixelRect, bytes: &[u8]) -> Result<TileLease, PreviewError> {
        if clip.byte_len() != Some(bytes.len()) || bytes.len() > self.cap {
            return Err(RenderError::ImageTooLarge.into());
        }
        if let Some(hit) = self.get(&key) {
            return Ok(hit);
        }
        while self.used.load(Ordering::Acquire) > self.cap - bytes.len() || self.entries.len() >= MAX_FILES {
            let victim = self
                .entries
                .iter()
                .position(|(_, tile)| Arc::strong_count(&tile.file) == 1)
                .ok_or(RenderError::Busy)?;
            self.entries.remove(victim);
        }
        let mut temp = tempfile::Builder::new()
            .suffix(".bgra")
            .tempfile_in(self.dir.path())
            .map_err(|_| PreviewError::Cache)?;
        temp.write_all(bytes).map_err(|_| PreviewError::Cache)?;
        let path = temp.into_temp_path();
        self.used.fetch_add(bytes.len(), Ordering::Release);
        let lease = TileLease {
            file: Arc::new(File {
                path,
                _directory: self.dir.clone(),
                used: self.used.clone(),
                size: bytes.len(),
            }),
            clip,
        };
        self.entries.push_back((key, lease.clone()));
        Ok(lease)
    }

    pub fn release(&mut self, revision: &Fingerprint) {
        self.entries.retain(|(key, _)| &key.revision != revision);
    }
}

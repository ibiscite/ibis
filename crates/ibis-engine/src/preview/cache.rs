//! A cache entry owns its private file. A decoder's lease pins that entry
//! through eviction, closing the view and even dropping the session.
use super::*;
use ibis_os::atomic_file::FileLock;
use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};
use tempfile::{TempDir, TempPath};

pub(super) const CAP: usize = 256 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const PREFIX: &str = "ibis-tiles-";

// Keep the lock alive through the last decoder lease, even after the pool
// goes away. A process exit releases it without relying on Rust destructors.
struct Directory {
    _owner: FileLock,
    temp: TempDir,
}

fn retire_abandoned(root: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(root)?.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX)
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let marker = entry.path().join("owner");
        if fs::symlink_metadata(&marker).is_ok_and(|meta| meta.is_file())
            && let Ok(owner) = fs::File::open(marker)
            && let Ok(_owner) = FileLock::acquire(owner, std::time::Duration::ZERO)
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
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
    _directory: Arc<Directory>,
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
    dir: Arc<Directory>,
    entries: VecDeque<(Key, TileLease)>,
    used: Arc<AtomicUsize>,
    cap: usize,
}

impl Cache {
    pub fn new(cap: usize) -> std::io::Result<Self> {
        let root = crate::identity::cache_dir()
            .filter(|_| !cfg!(test) && !crate::settings::test_profile())
            .map(|base| base.join("preview-tiles"));
        Self::new_in(cap, root.as_deref())
    }

    pub(super) fn new_in(cap: usize, root: Option<&Path>) -> std::io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let temp = if let Some(root) = root {
            fs::create_dir_all(root)?;
            if !fs::symlink_metadata(root)?.is_dir() {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            retire_abandoned(root)?;
            builder.tempdir_in(root)?
        } else {
            // A program that ends without its destructors leaves its folder.
            let _ = retire_abandoned(&std::env::temp_dir());
            builder.tempdir()?
        };
        // Acquire the lock before publishing the marker. Other pools skip
        // a new directory until this succeeds.
        let (file, marker) = tempfile::NamedTempFile::new_in(temp.path())?.into_parts();
        let owner = FileLock::acquire(file, std::time::Duration::ZERO)?;
        marker.persist_noclobber(temp.path().join("owner"))?;
        Ok(Self {
            dir: Arc::new(Directory { _owner: owner, temp }),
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
        let mut temp = tempfile::NamedTempFile::new_in(self.dir.temp.path()).map_err(|_| PreviewError::Cache)?;
        temp.write_all(bytes).map_err(|_| PreviewError::Cache)?;
        let name = temp.path().with_extension("bgra");
        temp.into_temp_path()
            .persist_noclobber(&name)
            .map_err(|_| PreviewError::Cache)?;
        let path = TempPath::try_from_path(name).map_err(|_| PreviewError::Cache)?;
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

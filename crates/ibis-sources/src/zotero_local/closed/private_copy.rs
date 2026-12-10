//! Byte-only acquisition and one persistent private cache. SQLite never sees a source path.
use super::{ClosedError, ClosedSnapshot, ClosedWarning, CommittedCopy, Control, FileLease, database, keys, platform};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::{create_numbered, create_private, sync_directory};
use ibis_os::checked_file::resident;
use serde::{Deserialize, Serialize};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(super) const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const CHUNK: usize = 1024 * 1024;
const ROOT: &str = "ibis-zotero-closed";
const STAMP: &str = "stamp";
const STAMP_VERSION: u8 = 2;
const MAX_STAMP: u64 = 16 * 1024;
/// Only the main database must exist. Better BibTeX is acquired at the same
/// quiet moment; SHM is activity evidence, never copied.
const FILES: [&str; 8] = [
    "zotero.sqlite",
    "zotero.sqlite-wal",
    "zotero.sqlite-journal",
    "zotero.sqlite-shm",
    "better-bibtex.sqlite",
    "better-bibtex.sqlite-wal",
    "better-bibtex.sqlite-journal",
    "better-bibtex/read-only.json",
];
const BBT: usize = 4;
const MAX_BBT_FILE: u64 = 256 * 1024 * 1024;
const COPY_ORDER: [usize; 7] = [1, 2, 0, 5, 6, 4, 7];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stamp {
    version: u8,
    read_at_ms: u64,
    capture: Capture,
}

#[derive(Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    profile: Fingerprint,
    files: [StampedFile; FILES.len()],
}

#[derive(Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
enum StampedFile {
    Missing,
    Skipped,
    Present {
        size: u64,
        mtime: (bool, u64, u32),
        fingerprint: Fingerprint,
    },
}

fn profile(data: &Path) -> Fingerprint {
    Fingerprint::of_bytes(data.as_os_str().as_encoded_bytes())
}

fn source_path(data: &Path, name: &str) -> PathBuf {
    name.split('/').fold(data.to_owned(), |path, part| path.join(part))
}

pub(super) fn private_name(name: &str) -> String {
    name.replace('/', "-")
}

pub(super) struct Store {
    root: PathBuf,
    _lock: FileLease,
}
impl Store {
    pub(super) fn open(cache: &Path, control: &Control) -> Result<Self, ClosedError> {
        control.check()?;
        let parent = cache_directory(cache, control).map_err(|e| e.context(ClosedError::PrivateStorage))?;
        let root = parent.join(ROOT);
        match std::fs::symlink_metadata(&root) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => platform::create_private(&root, control)?,
            Err(_) => return Err(ClosedError::PrivateStorage),
        }
        let store = Self::lease(root, control)?;
        let root = &store.root;
        platform::exclude_backups(root, control)?;
        // Stale numbered temp files are never queried. Remove only ordinary
        // files with our exact staging names while holding the cache lease.
        for entry in std::fs::read_dir(root).map_err(|_| ClosedError::PrivateStorage)? {
            control.check()?;
            let entry = entry.map_err(|_| ClosedError::PrivateStorage)?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let temporary = FILES
                .iter()
                .map(|name| private_name(name))
                .chain([STAMP.to_owned()])
                .any(|base| {
                    name.strip_prefix(&format!("{base}.tmp-"))
                        .is_some_and(|suffix| suffix.parse::<u16>().is_ok_and(|n| (1..=1000).contains(&n)))
                });
            if temporary && entry.file_type().is_ok_and(|t| t.is_file() && !t.is_symlink()) {
                std::fs::remove_file(entry.path()).map_err(|_| ClosedError::PrivateStorage)?;
            }
        }
        control.check()?;
        Ok(store)
    }

    fn lease(root: PathBuf, control: &Control) -> Result<Self, ClosedError> {
        platform::secure(&root, control)?;
        let lock = platform::private_lock(&root.join(".lock"), control)?;
        Ok(Self { root, _lock: lock })
    }

    pub(super) fn read_committed(cache: &Path, data: &Path, control: &Control) -> Result<CommittedCopy, ClosedError> {
        let (store, stamp) = Self::committed(cache, control)?;
        if !store.matches_profile(data, &stamp.capture, control)? || !store.matches_copy(&stamp.capture, control)? {
            return Err(ClosedError::NotFound);
        }
        let snapshot = store.query(&stamp.capture, control)?;
        Ok(CommittedCopy {
            snapshot,
            read_at_ms: stamp.read_at_ms,
        })
    }

    pub(super) fn newest_highlight(
        cache: &Path,
        data: &Path,
        libraries: &[ibis_core::zotero::Library],
        control: &Control,
    ) -> Result<Option<(ibis_core::zotero::Library, crate::zotero_local::Highlight)>, ClosedError> {
        platform::closed(control)?;
        let (store, stamp) = Self::committed(cache, control)?;
        if !store.matches_profile(data, &stamp.capture, control)? || !store.matches_copy(&stamp.capture, control)? {
            return Err(ClosedError::NotFound);
        }
        let source = Sources::open(data)?.capture(data)?;
        if source.files[..BBT] != stamp.capture.files[..BBT] {
            return Err(ClosedError::Changing);
        }
        platform::closed(control)?;
        let copy = store.prepare_query(&stamp.capture, control, &[(0, 1)])?;
        database::newest_highlight(&copy, libraries, control)
    }

    pub(super) fn annotations(
        cache: &Path,
        data: &Path,
        library: ibis_core::zotero::Library,
        parent: &str,
        control: &Control,
    ) -> Result<Vec<crate::zotero_local::ItemAnnotation>, ClosedError> {
        platform::closed(control)?;
        let (store, stamp) = Self::committed(cache, control)?;
        if !store.matches_profile(data, &stamp.capture, control)? || !store.matches_copy(&stamp.capture, control)? {
            return Err(ClosedError::NotFound);
        }
        let source = Sources::open(data)?.capture(data)?;
        if source.files[..BBT] != stamp.capture.files[..BBT] {
            return Err(ClosedError::Changing);
        }
        platform::closed(control)?;
        let copy = store.prepare_query(&stamp.capture, control, &[(0, 1)])?;
        database::annotations(&copy, library, parent, control)
    }

    pub(super) fn committed_profiles(
        cache: &Path,
        directories: &[crate::zotero_local::discovery::DataDirectory],
        control: &Control,
    ) -> Result<Vec<String>, ClosedError> {
        let (store, stamp) = Self::committed(cache, control)?;
        let mut names = Vec::new();
        for directory in directories {
            match store.matches_profile(directory.path(), &stamp.capture, control) {
                Ok(true) => names.push(directory.name().to_owned()),
                Err(error @ (ClosedError::Cancelled | ClosedError::TimedOut)) => return Err(error),
                _ => (),
            }
        }
        if !names.is_empty() && !store.matches_copy(&stamp.capture, control)? {
            names.clear();
        }
        Ok(names)
    }

    fn committed(cache: &Path, control: &Control) -> Result<(Self, Stamp), ClosedError> {
        let root = platform::directory(cache, control)?.join(ROOT);
        let store = Self::lease(root, control)?;
        let stamp = store.stamp()?.ok_or(ClosedError::NotFound)?;
        Ok((store, stamp))
    }

    fn matches_profile(&self, data: &Path, capture: &Capture, control: &Control) -> Result<bool, ClosedError> {
        // Resolve the directory as acquisition did, without opening its files.
        let data = platform::directory(data, control)?;
        if overlapping(&data, &self.root)? {
            return Err(ClosedError::UnsafeSource);
        }
        Ok(capture.profile == profile(&data))
    }

    pub(super) fn read(&self, data: &Path, control: &Control) -> Result<ClosedSnapshot, ClosedError> {
        self.read_with(data, control, &mut || Ok(()), &mut || platform::closed(control))
    }

    // Synthetic tests force exact race points; the copy hook never runs on a hit.
    pub(super) fn read_with(
        &self,
        data: &Path,
        control: &Control,
        after_copy: &mut dyn FnMut() -> Result<(), ClosedError>,
        check_closed: &mut dyn FnMut() -> Result<(), ClosedError>,
    ) -> Result<ClosedSnapshot, ClosedError> {
        control.check()?;
        check_closed()?;
        let directory = platform::directory(data, control)?;
        if overlapping(&directory, &self.root)? {
            return Err(ClosedError::UnsafeSource);
        }
        let mut left = (MAX_BYTES + MAX_BBT_FILE * (FILES.len() - BBT) as u64).saturating_mul(3);
        let mut last = ClosedError::Changing;
        for _ in 0..3 {
            control.check()?;
            check_closed()?;
            match self.attempt(data, &directory, control, &mut left, after_copy, check_closed) {
                Ok(mut snapshot) => {
                    if super::cloud_synced(data) || super::cloud_synced(&directory) {
                        snapshot.warnings.push(ClosedWarning::CloudSyncedDirectory);
                    }
                    return Ok(snapshot);
                }
                Err(error @ (ClosedError::Changing | ClosedError::Damaged)) => {
                    if error == ClosedError::Damaged {
                        remove(&self.root.join(STAMP))?;
                    }
                    last = error;
                }
                Err(error) => return Err(error),
            }
        }
        Err(last)
    }

    fn attempt(
        &self,
        input: &Path,
        data: &Path,
        control: &Control,
        left: &mut u64,
        after_copy: &mut dyn FnMut() -> Result<(), ClosedError>,
        check_closed: &mut dyn FnMut() -> Result<(), ClosedError>,
    ) -> Result<ClosedSnapshot, ClosedError> {
        let mut sources = Sources::open(data)?;
        let size = |files: &[Option<Source>]| {
            files
                .iter()
                .flatten()
                .try_fold(0u64, |sum, f| sum.checked_add(f.metadata.len()))
        };
        size(&sources.files[..BBT])
            .filter(|sum| *sum <= MAX_BYTES)
            .ok_or(ClosedError::TooLarge)?;
        let capture = sources.capture(data)?;
        let copy = Copy {
            path: self.root.clone(),
        };
        let hit =
            self.stamp()?.is_some_and(|stamp| stamp.capture == capture) && self.matches_copy(&capture, control)?;
        if hit {
            sources.validate(input, data, None, control)?;
            check_closed()?;
        } else {
            let total = size(&sources.files).ok_or(ClosedError::TooLarge)?;
            let needed = total
                .checked_mul(2)
                .and_then(|n| n.checked_add(64 * 1024 * 1024))
                .ok_or(ClosedError::TooLarge)?;
            platform::space(&self.root, needed, control)?;
            let mut staged = Staged {
                files: vec![None; FILES.len()],
            };
            for index in COPY_ORDER {
                if let Some(source) = &mut sources.files[index] {
                    let (path, mut target) =
                        create_numbered(&copy.file(FILES[index]), ".tmp").map_err(|_| ClosedError::PrivateStorage)?;
                    staged.files[index] = Some(path);
                    source.file.rewind().map_err(|_| ClosedError::Unreadable)?;
                    let mut remaining = source.metadata.len();
                    let mut buffer = vec![0; CHUNK];
                    while remaining > 0 {
                        control.check()?;
                        platform::passive(&source.file)?;
                        let n = remaining.min(CHUNK as u64) as usize;
                        source
                            .file
                            .read_exact(&mut buffer[..n])
                            .map_err(|_| ClosedError::Changing)?;
                        *left = left.checked_sub(n as u64).ok_or(ClosedError::TooLarge)?;
                        target.write_all(&buffer[..n]).map_err(|_| ClosedError::NoSpace)?;
                        remaining -= n as u64;
                    }
                    if source.file.read(&mut buffer[..1]).map_err(|_| ClosedError::Changing)? != 0 {
                        return Err(ClosedError::Changing);
                    }
                    target.sync_all().map_err(|_| ClosedError::PrivateStorage)?;
                }
            }
            after_copy()?;
            control.check()?;
            sources.validate(input, data, Some(&staged), control)?;
            check_closed()?;
            // No committed stamp can describe a partially installed set. A
            // crash from here until stamp publication leaves no usable cache.
            remove(&self.root.join(STAMP))?;
            sync_directory(&self.root.join(STAMP));
            for (index, temporary) in staged.files.iter_mut().enumerate() {
                let destination = copy.file(FILES[index]);
                if let Some(path) = temporary {
                    std::fs::rename(&*path, destination).map_err(|_| ClosedError::PrivateStorage)?;
                    *temporary = None;
                } else {
                    remove(&destination)?;
                }
            }
            sync_directory(&self.root.join(STAMP));
        }
        // Drop every source handle before querying the cache.
        drop(sources);
        let snapshot = self.query(&capture, control)?;
        let read_at_ms = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()
            .and_then(|time| u64::try_from(time.as_millis()).ok())
            .filter(|time| *time > 0)
            .ok_or(ClosedError::PrivateStorage)?;
        self.write_stamp(Stamp {
            version: STAMP_VERSION,
            read_at_ms,
            capture,
        })?;
        Ok(snapshot)
    }

    fn stamp(&self) -> Result<Option<Stamp>, ClosedError> {
        let Some(file) = open_private_file(&self.root.join(STAMP))? else {
            return Ok(None);
        };
        let mut saved = Vec::new();
        file.take(MAX_STAMP + 1)
            .read_to_end(&mut saved)
            .map_err(|_| ClosedError::PrivateStorage)?;
        if saved.len() as u64 > MAX_STAMP {
            return Ok(None);
        }
        Ok(serde_json::from_slice::<Stamp>(&saved)
            .ok()
            .filter(|stamp| stamp.version == STAMP_VERSION && stamp.read_at_ms > 0 && stamp.capture.valid()))
    }

    fn write_stamp(&self, stamp: Stamp) -> Result<(), ClosedError> {
        let bytes = serde_json::to_vec(&stamp).map_err(|_| ClosedError::PrivateStorage)?;
        let path = self.root.join(STAMP);
        let (temporary, mut file) = create_numbered(&path, ".tmp").map_err(|_| ClosedError::PrivateStorage)?;
        let _staged = Staged {
            files: vec![Some(temporary.clone())],
        };
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| ClosedError::PrivateStorage)?;
        drop(file);
        std::fs::rename(temporary, &path).map_err(|_| ClosedError::PrivateStorage)?;
        sync_directory(&path);
        Ok(())
    }

    fn matches_copy(&self, capture: &Capture, control: &Control) -> Result<bool, ClosedError> {
        for (index, (name, expected)) in FILES.iter().zip(&capture.files).enumerate() {
            if index == 3 {
                continue;
            }
            control.check()?;
            let cached = open_private_file(&self.root.join(private_name(name)))?;
            match (expected, cached) {
                (
                    StampedFile::Present {
                        size,
                        fingerprint: hash,
                        ..
                    },
                    Some(mut cached),
                ) if cached.metadata().is_ok_and(|m| m.len() == *size) => {
                    if fingerprint(&mut cached, *size)? != *hash {
                        return Ok(false);
                    }
                }
                (StampedFile::Missing | StampedFile::Skipped, None) => (),
                // SQLite can need an empty WAL even when Zotero removed its own.
                (StampedFile::Missing, Some(cached))
                    if matches!(index, 1 | 5) && cached.metadata().is_ok_and(|m| m.len() == 0) => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    fn query(&self, capture: &Capture, control: &Control) -> Result<ClosedSnapshot, ClosedError> {
        let skipped = capture.files[BBT..].contains(&StampedFile::Skipped);
        let copy = self.prepare_query(capture, control, &[(0, 1), (4, 5)])?;
        let (mut snapshot, zotero) = database::read(&copy, control)?;
        keys::attach(&copy, zotero, skipped, &mut snapshot, control)?;
        control.check()?;
        Ok(snapshot)
    }

    fn prepare_query(
        &self,
        capture: &Capture,
        control: &Control,
        databases: &[(usize, usize)],
    ) -> Result<Copy, ClosedError> {
        let copy = Copy {
            path: self.root.clone(),
        };
        for &(main, wal) in databases {
            control.check()?;
            // SHM is SQLite's scratch index, never part of the committed
            // files. Rebuild it from the validated WAL under the lease.
            let shm = copy.file(&format!("{}-shm", FILES[main]));
            remove(&shm)?;
            if main == BBT && capture.files[BBT..].contains(&StampedFile::Skipped) {
                continue;
            }
            let Some(mut database) = open_private_file(&copy.file(FILES[main]))? else {
                continue;
            };
            if header(&mut database)?.get(19) == Some(&2) || matches!(capture.files[wal], StampedFile::Present { .. }) {
                for path in [copy.file(FILES[wal]), shm] {
                    if open_private_file(&path)?.is_none() {
                        create_private(&path)
                            .and_then(|f| f.sync_all())
                            .map_err(|_| ClosedError::PrivateStorage)?;
                    }
                }
            }
        }
        Ok(copy)
    }
}

impl Capture {
    fn valid(&self) -> bool {
        let mut zotero_bytes = 0u64;
        if !matches!(self.files[0], StampedFile::Present { size: 1.., .. }) {
            return false;
        }
        for (index, file) in self.files.iter().enumerate() {
            match file {
                StampedFile::Present {
                    size,
                    mtime: (_, _, nanos),
                    ..
                } => {
                    if *nanos >= 1_000_000_000 || (index >= BBT && *size > MAX_BBT_FILE) {
                        return false;
                    }
                    if index < BBT {
                        zotero_bytes = zotero_bytes.saturating_add(*size);
                    }
                }
                StampedFile::Skipped if index < BBT => return false,
                _ => (),
            }
        }
        zotero_bytes <= MAX_BYTES
    }
}

fn open_private_file(path: &Path) -> Result<Option<File>, ClosedError> {
    let Some(file) = platform::open_regular(path).map_err(|_| ClosedError::PrivateStorage)? else {
        return Ok(None);
    };
    let metadata = file.metadata().map_err(|_| ClosedError::PrivateStorage)?;
    // A hard link could lead SQLite back to a live file.
    super::unlinked_file_identity(&file, &metadata).ok_or(ClosedError::PrivateStorage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != nix::unistd::geteuid().as_raw() || metadata.mode() & 0o777 != 0o600 {
            return Err(ClosedError::PrivateStorage);
        }
    }
    Ok(Some(file))
}

fn overlapping(data: &Path, cache: &Path) -> Result<bool, ClosedError> {
    #[cfg(windows)]
    {
        use crate::zotero_local::discovery::{Platform, path_identity};
        // Both directories have passed locality/reparse checks. Normalize only
        // for comparison: Windows' case and 8.3 aliases must not let a refresh
        // replace the source with its own cache. Keep original paths for opens.
        let identity = |path: &Path| {
            std::fs::canonicalize(path)
                .map(|path| path_identity(&path, Platform::Windows))
                .map_err(|_| ClosedError::UnsafeSource)
        };
        let data = identity(data)?;
        let cache = identity(cache)?;
        let data: Vec<_> = data.split(|byte| *byte == b'/').collect();
        let cache: Vec<_> = cache.split(|byte| *byte == b'/').collect();
        Ok(data.starts_with(&cache) || cache.starts_with(&data))
    }
    #[cfg(not(windows))]
    Ok(data.starts_with(cache) || cache.starts_with(data))
}

fn cache_directory(path: &Path, control: &Control) -> Result<PathBuf, ClosedError> {
    match platform::directory(path, control) {
        Ok(directory) => return Ok(directory),
        Err(ClosedError::NotFound) => (),
        // Windows' attribute boundary deliberately groups missing entries with
        // unsafe paths. Validate the parent before checking a missing child.
        Err(ClosedError::UnsafeSource) if cfg!(windows) => (),
        Err(error) => return Err(error),
    }
    let parent = path.parent().ok_or(ClosedError::PrivateStorage)?;
    let parent = cache_directory(parent, control)?;
    let path = parent.join(path.file_name().ok_or(ClosedError::PrivateStorage)?);
    control.check()?;
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => platform::create_private(&path, control)?,
        _ => return Err(ClosedError::PrivateStorage),
    }
    platform::directory(&path, control)
}

fn remove(path: &Path) -> Result<(), ClosedError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ClosedError::PrivateStorage),
    }
}

struct Staged {
    files: Vec<Option<PathBuf>>,
}
impl Drop for Staged {
    fn drop(&mut self) {
        for path in self.files.iter().flatten() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(super) struct Copy {
    path: PathBuf,
}
impl Copy {
    pub(super) fn database_path(&self) -> PathBuf {
        self.file("zotero.sqlite")
    }
    pub(super) fn file(&self, name: &str) -> PathBuf {
        self.path.join(private_name(name))
    }
}

struct Source {
    file: File,
    metadata: Metadata,
    fingerprint: Fingerprint,
}
impl Source {
    fn open(path: &Path, seen: &Metadata) -> Result<Self, ClosedError> {
        let mut file = platform::open_source(path)?;
        let metadata = file.metadata().map_err(|_| ClosedError::Unreadable)?;
        if !platform::same(seen, &metadata) {
            return Err(ClosedError::Changing);
        }
        let fingerprint = fingerprint(&mut file, metadata.len())?;
        Ok(Self {
            file,
            metadata,
            fingerprint,
        })
    }
}
struct Sources {
    files: Vec<Option<Source>>,
    /// Better BibTeX files present but not copied.
    skipped: Vec<bool>,
}
impl Sources {
    fn open(data: &Path) -> Result<Self, ClosedError> {
        let mut files = Vec::new();
        let mut skipped = vec![false; FILES.len()];
        for (i, name) in FILES.iter().enumerate() {
            let path = source_path(data, name);
            let source = match std::fs::symlink_metadata(&path) {
                Ok(m)
                    if m.is_file()
                        && !m.file_type().is_symlink()
                        && resident(&m)
                        && (i < BBT || m.len() <= MAX_BBT_FILE) =>
                {
                    Source::open(&path, &m).map(Some)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && i != 0 => Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ClosedError::NotFound),
                _ => Err(ClosedError::UnsafeSource),
            };
            match source {
                Ok(source) => files.push(source),
                Err(ClosedError::Changing) => return Err(ClosedError::Changing),
                Err(_) if i >= BBT => {
                    skipped[i] = true;
                    files.push(None);
                }
                Err(error) => return Err(error),
            }
        }
        Ok(Self { files, skipped })
    }

    fn capture(&self, data: &Path) -> Result<Capture, ClosedError> {
        let mut files = [const { StampedFile::Missing }; FILES.len()];
        for (index, (source, skipped)) in self.files.iter().zip(&self.skipped).enumerate() {
            files[index] = match source {
                Some(source) => {
                    let modified = source.metadata.modified().map_err(|_| ClosedError::Unreadable)?;
                    let (before_epoch, time) = match modified.duration_since(SystemTime::UNIX_EPOCH) {
                        Ok(time) => (false, time),
                        Err(error) => (true, error.duration()),
                    };
                    StampedFile::Present {
                        size: source.metadata.len(),
                        mtime: (before_epoch, time.as_secs(), time.subsec_nanos()),
                        fingerprint: source.fingerprint.clone(),
                    }
                }
                None if *skipped => StampedFile::Skipped,
                None => StampedFile::Missing,
            };
        }
        Ok(Capture {
            profile: profile(data),
            files,
        })
    }

    fn validate(
        &mut self,
        input: &Path,
        data: &Path,
        staged: Option<&Staged>,
        control: &Control,
    ) -> Result<(), ClosedError> {
        if platform::directory(input, control)? != data {
            return Err(ClosedError::Changing);
        }
        for (i, source) in self.files.iter_mut().enumerate() {
            control.check()?;
            let current = std::fs::symlink_metadata(source_path(data, FILES[i]));
            match (source, current) {
                (None, _) if self.skipped[i] => (),
                (None, Err(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
                (Some(source), Ok(m)) if !m.file_type().is_symlink() && platform::same(&source.metadata, &m) => {
                    platform::passive(&source.file)?;
                    if !platform::same(
                        &source.metadata,
                        &source.file.metadata().map_err(|_| ClosedError::Changing)?,
                    ) || source.fingerprint != fingerprint(&mut source.file, source.metadata.len())?
                    {
                        return Err(ClosedError::Changing);
                    }
                    // Cache hits need only the quiet-moment recheck. During
                    // refresh retain the full source/staged byte comparison.
                    let Some(staged) = staged.filter(|_| i != 3) else {
                        continue;
                    };
                    // Full byte comparison defeats coarse/restored mtimes and
                    // detects source WAL changes through the recorded EOF.
                    let mut private = File::open(staged.files[i].as_ref().ok_or(ClosedError::PrivateStorage)?)
                        .map_err(|_| ClosedError::PrivateStorage)?;
                    source.file.rewind().map_err(|_| ClosedError::Changing)?;
                    let mut a = vec![0; CHUNK];
                    let mut b = vec![0; CHUNK];
                    let mut left = source.metadata.len();
                    while left > 0 {
                        control.check()?;
                        let n = left.min(CHUNK as u64) as usize;
                        source.file.read_exact(&mut a[..n]).map_err(|_| ClosedError::Changing)?;
                        private
                            .read_exact(&mut b[..n])
                            .map_err(|_| ClosedError::PrivateStorage)?;
                        if a[..n] != b[..n] {
                            return Err(ClosedError::Changing);
                        }
                        left -= n as u64;
                    }
                    if source.file.read(&mut a[..1]).map_err(|_| ClosedError::Changing)? != 0 {
                        return Err(ClosedError::Changing);
                    }
                    if !platform::same(
                        &source.metadata,
                        &source.file.metadata().map_err(|_| ClosedError::Changing)?,
                    ) {
                        return Err(ClosedError::Changing);
                    }
                }
                _ => return Err(ClosedError::Changing),
            }
        }
        // A sidecar could appear while another was being compared.
        for (i, (name, source)) in FILES.iter().zip(&self.files).enumerate() {
            match (source, std::fs::symlink_metadata(source_path(data, name))) {
                (None, _) if self.skipped[i] => (),
                (None, Err(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
                (Some(s), Ok(m)) if !m.file_type().is_symlink() && platform::same(&s.metadata, &m) => (),
                _ => return Err(ClosedError::Changing),
            }
        }
        Ok(())
    }
}

/// Hash the first and last 64 KiB, including all bytes of smaller files.
fn fingerprint(file: &mut File, size: u64) -> Result<Fingerprint, ClosedError> {
    const SAMPLE: u64 = 64 * 1024;
    let first = size.min(SAMPLE);
    let last = (size - first).min(SAMPLE);
    let mut bytes = vec![0; (first + last) as usize];
    file.rewind().map_err(|_| ClosedError::Unreadable)?;
    file.read_exact(&mut bytes[..first as usize])
        .map_err(|_| ClosedError::Changing)?;
    file.seek(SeekFrom::Start(size - last))
        .map_err(|_| ClosedError::Unreadable)?;
    file.read_exact(&mut bytes[first as usize..])
        .map_err(|_| ClosedError::Changing)?;
    Ok(Fingerprint::of_bytes(&bytes))
}

fn header(file: &mut File) -> Result<Vec<u8>, ClosedError> {
    file.seek(SeekFrom::Start(0)).map_err(|_| ClosedError::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(100)
        .read_to_end(&mut bytes)
        .map_err(|_| ClosedError::Unreadable)?;
    Ok(bytes)
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;

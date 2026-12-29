//! A small private JSON list in the data folder, changed by every Ibis process
//! under one lock.
use ibis_os::atomic_file::{AtomicFile, FileLock, open_private};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

/// A change waits this long for another process's, then fails.
const LOCK_WAIT: Duration = Duration::from_secs(2);

pub(crate) struct PrivateList {
    pub version: u32,
    pub max_bytes: u64,
    pub max_entries: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T> {
    version: u32,
    entries: Vec<T>,
}

impl PrivateList {
    /// `change` returns whether to save. Saving never waits for the disk: a
    /// person may be waiting for the change, or for another one behind the
    /// lock, and on a busy disk a flush can outlast a whole delivery. Who has
    /// the time calls `atomic_file::store` afterwards.
    pub fn update<T: Serialize + DeserializeOwned>(
        &self,
        path: &Path,
        change: impl FnOnce(&mut Vec<T>) -> bool,
    ) -> io::Result<bool> {
        self.replace(path, |entries, _| change(entries), AtomicFile::replace_unflushed)
    }

    /// `change` also learns whether the file was cut short, so that a new one begins with it.
    pub fn replace<T: Serialize + DeserializeOwned>(
        &self,
        path: &Path,
        change: impl FnOnce(&mut Vec<T>, bool) -> bool,
        save: impl FnOnce(AtomicFile) -> io::Result<()>,
    ) -> io::Result<bool> {
        if let Some(directory) = path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        let lock = open_private(&path.with_extension("json.lock"))?;
        let _lock = FileLock::acquire(lock, LOCK_WAIT)?;
        // Never erase what cannot be read.
        let whole = self.read_whole(path)?;
        let cut_short = whole.is_none();
        let mut entries = whole.unwrap_or_default();
        if !change(&mut entries, cut_short) {
            return Ok(false);
        }
        let json = serde_json::to_string(&File {
            version: self.version,
            entries,
        })?;
        if json.len() as u64 >= self.max_bytes {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        save(AtomicFile::new(path, format!("{json}\n").as_bytes())?)?;
        Ok(true)
    }

    pub fn read<T: DeserializeOwned>(&self, path: &Path) -> io::Result<Vec<T>> {
        Ok(self.read_whole(path)?.unwrap_or_default())
    }

    /// No file yet is an empty list. `None` is a file that a power cut damaged.
    pub fn read_whole<T: DeserializeOwned>(&self, path: &Path) -> io::Result<Option<Vec<T>>> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Some(Vec::new())),
            Err(error) => return Err(error),
            Ok(found) if !found.is_file() => return Err(invalid()),
            Ok(_) => {}
        }
        let mut text = String::new();
        fs::File::open(path)?
            .take(self.max_bytes + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > self.max_bytes {
            return Err(invalid());
        }
        // A complete file ends its line. A power cut can leave it blank, zeroed or
        // cut short, and the next change then starts a new one.
        if !text.ends_with('\n') || text.contains('\0') {
            return Ok(None);
        }
        let file: File<T> = serde_json::from_str(&text).map_err(|_| invalid())?;
        if file.version != self.version || file.entries.len() > self.max_entries {
            return Err(invalid());
        }
        Ok(Some(file.entries))
    }
}

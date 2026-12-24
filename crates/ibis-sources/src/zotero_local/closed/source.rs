//! Zotero's database, read where it is. Ibis takes no lock on it and writes
//! nothing beside it, so Zotero can start, write and quit at any moment.
//!
//! Zotero keeps recent changes in a `-wal` log until SQLite moves them into the
//! database. An empty log means the database is whole: SQLite reads it as an
//! immutable file. Otherwise Zotero is running or did not quit cleanly, and
//! SQLite reads a copy of both in a private temporary folder, removed after the
//! read. Moving logged pages into the database does not change the log, and the
//! log's pages win over the database's, so a log that is the same before and
//! after the database is copied makes a consistent pair.
use super::{ClosedError, ClosedWarning, Control, platform};
use rusqlite::{Connection, OpenFlags};
use std::fs::{File, Metadata};
use std::hash::{DefaultHasher, Hasher};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const CHUNK: usize = 1024 * 1024;
const DATABASE: &str = "zotero.sqlite";
const LOG: &str = "zotero.sqlite-wal";
const JOURNAL: &str = "zotero.sqlite-journal";
/// Better BibTeX's keys of read-only group items.
const KEYS: &str = "better-bibtex/read-only.json";

pub(super) struct Source {
    folder: PathBuf,
    copy: Option<tempfile::TempDir>,
}

/// What tells one state of Zotero's files from the next. The log keeps its
/// size while Zotero writes it again from the start, so its bytes count.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    database: (u64, SystemTime, Header),
    log: u64,
    keys: Option<(u64, SystemTime)>,
}

impl Stamp {
    pub(super) fn of(data: &Path, control: &Control) -> Result<Self, ClosedError> {
        let folder = platform::directory(data, control)?;
        let modified = |seen: &Metadata| seen.modified().map_err(|_| ClosedError::Unreadable);
        let (mut database, seen) = open(&folder, DATABASE)?.ok_or(ClosedError::NotFound)?;
        let mut log = DefaultHasher::new();
        if let Some((file, _)) = open(&folder, LOG)? {
            chunks(&file, control, |bytes| {
                log.write(bytes);
                Ok(())
            })?;
        }
        Ok(Self {
            database: (seen.len(), modified(&seen)?, header(&mut database)?),
            log: log.finish(),
            keys: open(&folder, KEYS)?
                .map(|(_, seen)| Ok((seen.len(), modified(&seen)?)))
                .transpose()?,
        })
    }
}

/// The start of a database, where SQLite counts changes. Windows may report a
/// file's time late while Zotero holds it open.
type Header = [u8; 100];

fn header(database: &mut File) -> Result<Header, ClosedError> {
    let mut header = [0; 100];
    database.read_exact(&mut header).map_err(|_| ClosedError::Damaged)?;
    database.seek(SeekFrom::Start(0)).map_err(|_| ClosedError::Unreadable)?;
    Ok(header)
}

fn chunks(
    mut file: &File,
    control: &Control,
    mut each: impl FnMut(&[u8]) -> Result<(), ClosedError>,
) -> Result<(), ClosedError> {
    let mut bytes = vec![0; CHUNK];
    loop {
        control.check()?;
        match file.read(&mut bytes).map_err(|_| ClosedError::Unreadable)? {
            0 => return Ok(()),
            count => each(&bytes[..count])?,
        }
    }
}

/// Answer `query` from one consistent state of the database in `data`.
pub(super) fn read<T>(
    data: &Path,
    control: &Control,
    query: impl Fn(&Source) -> Result<T, ClosedError>,
) -> Result<T, ClosedError> {
    let folder = platform::directory(data, control)?;
    let mut last = ClosedError::Changing;
    for wait in [0, 100, 400] {
        // Zotero saves often while it starts.
        std::thread::sleep(Duration::from_millis(wait));
        control.check()?;
        match attempt(&folder, control, &query) {
            Err(error @ (ClosedError::Changing | ClosedError::Damaged)) => last = error,
            result => return result,
        }
    }
    Err(last)
}

fn attempt<T>(
    folder: &Path,
    control: &Control,
    query: &impl Fn(&Source) -> Result<T, ClosedError>,
) -> Result<T, ClosedError> {
    let (mut database, seen) = open(folder, DATABASE)?.ok_or(ClosedError::NotFound)?;
    let log = open(folder, LOG)?.filter(|(_, seen)| seen.len() > 0);
    if seen
        .len()
        .saturating_add(log.as_ref().map_or(0, |(_, seen)| seen.len()))
        > MAX_BYTES
    {
        return Err(ClosedError::TooLarge);
    }
    refuse_hot_journal(folder)?;
    let mut source = Source {
        folder: folder.to_owned(),
        copy: None,
    };
    if let Some((log, _)) = log {
        let copy = tempfile::Builder::new()
            .prefix("ibis-zotero-")
            .tempdir()
            .map_err(copying)?;
        copy_to(&log, &copy.path().join(LOG), control)?;
        copy_to(&database, &copy.path().join(DATABASE), control)?;
        let (log, _) = open(folder, LOG)?.ok_or(ClosedError::Changing)?;
        let copied = File::open(copy.path().join(LOG)).map_err(|_| ClosedError::Unreadable)?;
        if !same_bytes(log, copied, control)? {
            return Err(ClosedError::Changing);
        }
        source.copy = Some(copy);
        return query(&source);
    }
    let start = header(&mut database)?;
    let found = query(&source);
    // Anything Zotero wrote meanwhile makes the answer, or its failure, void.
    let (mut current, now) = open(folder, DATABASE)?.ok_or(ClosedError::Changing)?;
    if !platform::same(&seen, &now)
        || header(&mut current)? != start
        || open(folder, LOG)?.is_some_and(|(_, seen)| seen.len() > 0)
    {
        return Err(ClosedError::Changing);
    }
    refuse_hot_journal(folder)?;
    found
}

fn open(folder: &Path, name: &str) -> Result<Option<(File, Metadata)>, ClosedError> {
    platform::open_regular(&folder.join(name))?
        .map(|file| {
            let seen = file.metadata().map_err(|_| ClosedError::Unreadable)?;
            Ok((file, seen))
        })
        .transpose()
}

/// Zotero 10 keeps a rollback journal only where SQLite cannot use a log. One
/// that starts with a zero byte is spent; any other needs Zotero to undo it.
fn refuse_hot_journal(folder: &Path) -> Result<(), ClosedError> {
    let Some((mut journal, _)) = open(folder, JOURNAL)? else {
        return Ok(());
    };
    let mut first = [0];
    let count = journal.read(&mut first).map_err(|_| ClosedError::Unreadable)?;
    if count != 0 && first[0] != 0 {
        return Err(ClosedError::NeedsRecovery);
    }
    Ok(())
}

fn copying(error: std::io::Error) -> ClosedError {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => ClosedError::NoSpace,
        _ => ClosedError::Unreadable,
    }
}

fn copy_to(source: &File, path: &Path, control: &Control) -> Result<(), ClosedError> {
    let mut target = File::create_new(path).map_err(copying)?;
    chunks(source, control, |bytes| target.write_all(bytes).map_err(copying))
}

fn same_bytes(a: File, b: File, control: &Control) -> Result<bool, ClosedError> {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let next = |file: &File, bytes: &mut Vec<u8>| {
        bytes.clear();
        file.take(CHUNK as u64)
            .read_to_end(bytes)
            .map_err(|_| ClosedError::Unreadable)
    };
    loop {
        control.check()?;
        next(&a, &mut left)?;
        next(&b, &mut right)?;
        if left != right {
            return Ok(false);
        }
        if left.is_empty() {
            return Ok(true);
        }
    }
}

impl Source {
    pub(super) fn connect(&self) -> rusqlite::Result<Connection> {
        let flags = OpenFlags::SQLITE_OPEN_NO_MUTEX;
        match &self.copy {
            // Reading a log needs its index file, which SQLite writes.
            Some(copy) => {
                Connection::open_with_flags(copy.path().join(DATABASE), flags | OpenFlags::SQLITE_OPEN_READ_WRITE)
            }
            None => Connection::open_with_flags(
                format!("{}?mode=ro&immutable=1", file_uri(&self.folder.join(DATABASE))),
                flags | OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
            ),
        }
    }

    /// Better BibTeX's stored keys, at most `limit` bytes.
    pub(super) fn keys(&self, limit: u64) -> Result<Option<Vec<u8>>, ClosedError> {
        let Some((file, seen)) = open(&self.folder, KEYS)? else {
            return Ok(None);
        };
        if seen.len() > limit {
            return Err(ClosedError::TooLarge);
        }
        let mut bytes = Vec::new();
        file.take(limit)
            .read_to_end(&mut bytes)
            .map_err(|_| ClosedError::Unreadable)?;
        Ok(Some(bytes))
    }

    pub(super) fn warnings(&self) -> Option<ClosedWarning> {
        super::cloud_synced(&self.folder).then_some(ClosedWarning::CloudSyncedDirectory)
    }
}

/// A local path as SQLite's `file:` address.
fn file_uri(path: &Path) -> String {
    let path = path.as_os_str().as_encoded_bytes();
    // Windows' long form of a drive path.
    let path = path.strip_prefix(br"\\?\").unwrap_or(path);
    let mut uri = String::from(if path.starts_with(b"/") { "file://" } else { "file:///" });
    for &byte in path {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => uri.push(byte as char),
            b'\\' if cfg!(windows) => uri.push('/'),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;

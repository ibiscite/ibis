//! Zotero's database, read from a copy. Ibis takes no lock on Zotero's files,
//! writes nothing beside them and lets go of them before SQLite starts, so
//! Zotero can start, write, compact and quit at any moment.
//!
//! Zotero keeps recent changes in a `-wal` log until SQLite moves them into the
//! database, and writes the database at no other time. That gives two ways to
//! know that a copy is one state of the library:
//!
//! - The log holds changes, and is the same before and after the database is
//!   copied. The log's pages win over the database's, so pages that moved
//!   meanwhile do no harm.
//! - The log is empty once the database is copied, and the database then reads
//!   the same a second time. The copy is what the file held in between, when no
//!   page was on its way into it.
//!
//! The copy lies in a private temporary folder, removed after the read.
use super::{ClosedError, ClosedWarning, Control, platform};
use ibis_os::atomic_file::{FileLock, create_private};
use ibis_os::checked_file::resident;
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, File, Metadata};
use std::hash::{DefaultHasher, Hasher};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const CHUNK: usize = 1024 * 1024;
const DATABASE: &str = "zotero.sqlite";
const LOG: &str = "zotero.sqlite-wal";
const JOURNAL: &str = "zotero.sqlite-journal";
/// Better BibTeX's keys of read-only group items.
const KEYS: &str = "better-bibtex/read-only.json";

/// The start of the temporary folder's name.
const COPY: &str = "ibis-zotero-";
const OWNER: &str = ".ibis-zotero-copy";
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

pub(super) struct Source {
    folder: PathBuf,
    _owner: FileLock,
    copy: tempfile::TempDir,
}

/// What tells one state of Zotero's files from the next. The log keeps its
/// size while Zotero writes it again from the start, so its bytes count.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    files: Files,
    log: u64,
    /// `Err` when the keys cannot be read, which costs the keys alone.
    keys: Result<Option<(u64, SystemTime)>, ()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Files {
    database: ([u64; 2], u64, SystemTime, Header),
    log: Option<([u64; 2], u64, SystemTime)>,
}

impl Files {
    fn open(folder: &Path) -> Result<(Self, Option<File>), ClosedError> {
        let modified = |seen: &Metadata| seen.modified().map_err(|_| ClosedError::Unreadable);
        let (mut database, seen) = open(folder, DATABASE)?.ok_or(ClosedError::NotFound)?;
        let log = open(folder, LOG)?;
        let files = Self {
            database: (
                identity(&database, &seen)?,
                seen.len(),
                modified(&seen)?,
                header(&mut database)?,
            ),
            log: match &log {
                Some((file, seen)) => Some((identity(file, seen)?, seen.len(), modified(seen)?)),
                None => None,
            },
        };
        Ok((files, log.map(|(file, _)| file)))
    }
}

impl Stamp {
    /// Only the final attachment check needs to scan an unchanged-looking log.
    pub(super) fn current(&self, data: &Path, control: &Control, verify_log: bool) -> Result<bool, ClosedError> {
        let folder = platform::directory(data, control)?;
        let (files, wal) = Files::open(&folder)?;
        Ok(files == self.files && (!verify_log || Self::log(wal, control)? == self.log))
    }

    fn log(wal: Option<File>, control: &Control) -> Result<u64, ClosedError> {
        let mut log = DefaultHasher::new();
        if let Some(file) = wal {
            chunks(&file, control, |bytes| {
                log.write(bytes);
                Ok(())
            })?;
        }
        Ok(log.finish())
    }

    pub(super) fn of(data: &Path, control: &Control) -> Result<Self, ClosedError> {
        let folder = platform::directory(data, control)?;
        let modified = |seen: &Metadata| seen.modified().map_err(|_| ClosedError::Unreadable);
        let (files, wal) = Files::open(&folder)?;
        Ok(Self {
            files,
            log: Self::log(wal, control)?,
            keys: open(&folder, KEYS)
                .and_then(|found| found.map(|(_, seen)| Ok((seen.len(), modified(&seen)?))).transpose())
                .map_err(|_| ()),
        })
    }
}

/// The start of a database, where SQLite counts changes. Windows may report a
/// file's time late while Zotero holds it open.
type Header = [u8; 100];

fn header(database: &mut File) -> Result<Header, ClosedError> {
    let mut header = [0; 100];
    database.read_exact(&mut header).map_err(|_| ClosedError::Damaged)?;
    Ok(header)
}

/// Tells a database from the compacted one that takes its place.
fn identity(file: &File, seen: &Metadata) -> Result<[u64; 2], ClosedError> {
    platform::file_identity(file, seen)
        .map(|(identity, _)| identity)
        .ok_or(ClosedError::Unreadable)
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
    query: impl FnOnce(&Source) -> Result<T, ClosedError>,
) -> Result<T, ClosedError> {
    read_in(data, &std::env::temp_dir(), control, query)
}

fn read_in<T>(
    data: &Path,
    root: &Path,
    control: &Control,
    query: impl FnOnce(&Source) -> Result<T, ClosedError>,
) -> Result<T, ClosedError> {
    let folder = platform::directory(data, control)?;
    for wait in [0, 100, 400] {
        // Zotero saves often while it starts.
        std::thread::sleep(Duration::from_millis(wait));
        control.check()?;
        match copied(&folder, root, control) {
            Err(ClosedError::Changing) => {}
            source => return query(&source?),
        }
    }
    Err(ClosedError::Changing)
}

/// One state of the library, copied, with Zotero's files closed again.
fn copied(folder: &Path, root: &Path, control: &Control) -> Result<Source, ClosedError> {
    let (database, seen) = open(folder, DATABASE)?.ok_or(ClosedError::NotFound)?;
    control.check()?;
    let log = open(folder, LOG)?;
    if seen
        .len()
        .saturating_add(log.as_ref().map_or(0, |(_, seen)| seen.len()))
        > MAX_BYTES
    {
        return Err(ClosedError::TooLarge);
    }
    refuse_hot_journal(folder)?;
    remove_left_behind(root, SystemTime::now());
    let (copy, owner) = new_copy(root).map_err(copying)?;
    let (database_copy, log_copy) = (copy.path().join(DATABASE), copy.path().join(LOG));
    if let Some((log, _)) = &log {
        copy_to(log, &log_copy, control)?;
    }
    copy_to(&database, &database_copy, control)?;

    let log = open(folder, LOG)?.filter(|(_, seen)| seen.len() > 0);
    let logged = std::fs::metadata(&log_copy).is_ok_and(|copy| copy.len() > 0);
    refuse_hot_journal(folder)?;
    let whole = match log {
        Some((log, _)) => logged && same_bytes(&log, &log_copy, control)?,
        None => !logged && same_bytes(&database, &database_copy, control)?,
    };
    // Zotero swaps in a compacted database, whose log is not this one's.
    let (now, current) = open(folder, DATABASE)?.ok_or(ClosedError::Changing)?;
    if !whole || identity(&now, &current)? != identity(&database, &seen)? {
        return Err(ClosedError::Changing);
    }
    Ok(Source {
        folder: folder.to_owned(),
        _owner: owner,
        copy,
    })
}

/// The lock lasts through the query, even if the computer sleeps for hours.
fn new_copy(root: &Path) -> std::io::Result<(tempfile::TempDir, FileLock)> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(COPY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let copy = builder.tempdir_in(root)?;
    let owner = FileLock::acquire(create_private(&copy.path().join(OWNER))?, Duration::ZERO)?;
    let name = copy.path().file_name().ok_or(ErrorKind::InvalidInput)?;
    owner.file().write_all(name.as_encoded_bytes())?;
    Ok((copy, owner))
}

/// Removes the copies of reads that never ended, as when Ibis was killed.
fn remove_left_behind(root: &Path, now: SystemTime) {
    let Ok(folder) = fs::read_dir(root) else {
        return;
    };
    for entry in folder.flatten() {
        if entry.file_name().to_string_lossy().starts_with(COPY) {
            let _ = remove_abandoned(&entry, now);
        }
    }
}

fn copy_file(path: &Path) -> Option<File> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = platform::open_regular(path).ok()??;
    let (_, links) = platform::file_identity(&file, &file.metadata().ok()?)?;
    (links == 1).then_some(file)
}

fn remove_abandoned(entry: &fs::DirEntry, now: SystemTime) -> std::io::Result<()> {
    let seen = entry.metadata()?;
    if !seen.is_dir() || !resident(&seen) || now.duration_since(seen.modified()?).unwrap_or_default() <= LEFT_BEHIND {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if seen.uid() != nix::unistd::geteuid().as_raw() || seen.mode() & 0o077 != 0 {
            return Ok(());
        }
    }
    let path = entry.path();
    let Some(marker) = copy_file(&path.join(OWNER)) else {
        return Ok(());
    };
    let owner = FileLock::acquire(marker, Duration::ZERO)?;
    let name = entry.file_name();
    let mut bytes = Vec::new();
    owner.file().take(name.len() as u64 + 1).read_to_end(&mut bytes)?;
    if bytes != name.as_encoded_bytes() {
        return Ok(());
    }

    // Check the whole folder before removing anything. Never recurse.
    let mut files = Vec::new();
    for item in fs::read_dir(&path)? {
        let item = item?;
        let name = item.file_name();
        if name == OWNER {
            continue;
        }
        if !matches!(name.to_str(), Some(DATABASE | LOG | JOURNAL | "zotero.sqlite-shm"))
            || copy_file(&item.path()).is_none()
        {
            return Ok(());
        }
        files.push(item.path());
    }
    for file in files {
        fs::remove_file(file)?;
    }
    fs::remove_file(path.join(OWNER))?;
    drop(owner); // Windows finishes deleting the marker when its handle closes.
    fs::remove_dir(path)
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

/// Whether `file` holds what was copied from it to `path`.
fn same_bytes(mut file: &File, path: &Path, control: &Control) -> Result<bool, ClosedError> {
    let unreadable = |_| ClosedError::Unreadable;
    file.rewind().map_err(unreadable)?;
    let copy = File::open(path).map_err(unreadable)?;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    loop {
        control.check()?;
        for (mut file, bytes) in [(file, &mut left), (&copy, &mut right)] {
            bytes.clear();
            (&mut file).take(CHUNK as u64).read_to_end(bytes).map_err(unreadable)?;
        }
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
        // Reading a log needs its index file, which SQLite writes.
        Connection::open_with_flags(
            self.copy.path().join(DATABASE),
            OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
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

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;

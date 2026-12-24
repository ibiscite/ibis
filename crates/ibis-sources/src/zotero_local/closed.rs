//! Zotero's own files, read without Zotero: the database (see [`source`]) and
//! what lies in its storage folder. Nothing there is locked or changed. Errors
//! and Debug output never include paths or item text.
// This module owns I/O on Zotero's data folder, as `file::io` does for library files.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use ibis_core::contract::ZoteroTable;
use ibis_core::contract::document::TextKind;
use ibis_core::zotero::Library;
use thiserror::Error;

mod database;
mod keys;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod links;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod mounts;
mod platform;
#[cfg(windows)]
pub(crate) use platform::windows::{canonicalize_without_recall, path_attributes};
mod source;
pub(crate) use source::Stamp;

/// Fixed reasons suitable for diagnostics. Native errors are deliberately lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ClosedError {
    #[error("Zotero's database was not found")]
    NotFound,
    #[error("this directory cannot be read safely as a local Zotero database")]
    UnsafeSource,
    #[error("Zotero's database could not be read")]
    Unreadable,
    #[error("there is not enough free space to read Zotero's database")]
    NoSpace,
    #[error("Zotero's database kept changing during three attempts")]
    Changing,
    #[error("Zotero's database is damaged; open Zotero to repair it")]
    Damaged,
    #[error("Ibis requires Zotero 10")]
    TooOld,
    #[error("this Zotero database is newer than Ibis knows; update Ibis or open Zotero")]
    TooNew { table: ZoteroTable },
    #[error("Zotero's database exceeds the closed-reader limit")]
    TooLarge,
    #[error("Zotero's database needs journal recovery; open Zotero first")]
    NeedsRecovery,
    #[error("reading the closed Zotero database took too long")]
    TimedOut,
    #[error("reading the closed Zotero database was cancelled")]
    Cancelled,
    /// A cloud placeholder (iCloud, OneDrive, Dropbox) whose bytes are not
    /// on this computer.
    #[error("the file is kept online only")]
    CloudOnly,
}

/// Neutral bibliographic data accepted by the single Zotero mapper (#1195).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RawItem {
    pub key: String,
    pub item_type: String,
    pub creators: Vec<RawCreator>,
    pub fields: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    /// Keys Better BibTeX keeps outside Zotero's own fields (see [`crate::zotero_local::bbt`]).
    pub better_bibtex_keys: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct RawCreator {
    pub creator_type: String,
    pub first_name: String,
    pub last_name: String,
    pub name: String,
    pub field_mode: u8,
}

/// Engine-private provenance; deliberately has no serialization implementation.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceMetadata {
    pub item_id: i64,
    pub library_id: i64,
    pub version: i64,
    pub date_added: String,
    pub date_modified: String,
    /// Original text only where multipart decoding changed it. Unchanged text
    /// remains in RawItem.fields; combine both to reconstruct stored strings.
    pub stored_fields: BTreeMap<String, String>,
    /// Exact non-text SQLite storage values, before JavaScript string coercion.
    pub stored_values: BTreeMap<String, StoredValue>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum StoredValue {
    Null,
    Integer(i64),
    RealBits(u64),
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClosedItem {
    pub data: RawItem,
    pub metadata: SourceMetadata,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClosedLibrary {
    pub library_id: i64,
    /// None denotes the personal library. Group IDs are Zotero's public IDs.
    pub group_id: Option<i64>,
    /// The group's name as Zotero stored it; untrusted, and empty for the
    /// personal library or a name past the size limit.
    pub name: String,
    pub items: Vec<ClosedItem>,
    pub collections: BTreeMap<String, super::CollectionData>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClosedSnapshot {
    pub schema_version: i64,
    pub libraries: Vec<ClosedLibrary>,
    pub warnings: Vec<ClosedWarning>,
    /// An unreadable Better BibTeX key file makes key output uncertain.
    pub better_bibtex_unknown: bool,
    /// The personal library's owner as Zotero's local API names it: the
    /// account's user ID, or 0 when none is signed in or when the personal
    /// library holds no top-level item (the API reads it from the first one).
    pub owner: u64,
    /// Attachments of the items read, or `None` when this database's
    /// attachment or full-text tables could not be read. Never fails a read.
    pub attachments: Option<Vec<ClosedAttachment>>,
    pub notes: Vec<ClosedNote>,
    /// Items Zotero's own retraction check marked retracted, as (library ID,
    /// key). Empty when the table is missing or unreadable.
    pub retracted: Vec<(i64, String)>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClosedNote {
    pub library_id: i64,
    pub parent: String,
    pub text: String,
}

/// One attachment of an item, with the page counts Zotero recorded when it
/// indexed the file. Its title is library text.
#[derive(Clone, PartialEq, Eq)]
pub struct ClosedAttachment {
    /// Check of Zotero's item revision and full-text index metadata.
    pub revision: ibis_core::contract::Fingerprint,
    pub library_id: i64,
    /// The key of the item it belongs to.
    pub parent: String,
    pub key: String,
    pub title: String,
    pub content_type: String,
    /// A link to a web page, with no file and no text.
    pub link_only: bool,
    /// Zotero's record of what it indexed, when it indexed the file.
    pub indexed: Option<IndexedCounts>,
    /// Where Zotero keeps the file: `storage:NAME` in the attachment's
    /// storage folder, or the path of a linked file. Empty when unknown.
    pub path: String,
    /// When Zotero last showed it in its reader, in seconds since 1970.
    pub last_read: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IndexedCounts {
    pub indexed_pages: Option<u32>,
    pub total_pages: Option<u32>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum ClosedWarning {
    NewerThanTested,
    CloudSyncedDirectory,
    /// The bounded source key identifies an omitted item without its contents.
    ItemTooLarge {
        library_id: i64,
        key: String,
    },
}

// A panic or a diagnostic must not dump library content/provenance.
macro_rules! private_debug {
    ($($t:ty),+ $(,)?) => {$ (
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($t), " { private }") )
            }
        }
    )+};
}
private_debug!(
    RawItem,
    RawCreator,
    SourceMetadata,
    StoredValue,
    ClosedItem,
    ClosedLibrary,
    ClosedSnapshot,
    ClosedWarning,
    ClosedAttachment,
    IndexedCounts
);

/// Read the chosen libraries of the database in `data`.
pub(crate) fn read_selected(
    data: &Path,
    selection: Vec<Library>,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<ClosedSnapshot, ClosedError> {
    query(data, Duration::from_secs(60), cancelled, move |source, control| {
        read(source, Some(&selection), control)
    })
}

/// Read every library of the database in `data`.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn read_all(data: &Path) -> Result<ClosedSnapshot, ClosedError> {
    query(data, Duration::from_secs(60), Arc::new(|| false), |source, control| {
        read(source, None, control)
    })
}

/// What tells the present state of the database in `data` from the next.
pub(crate) fn stamp(data: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Stamp, ClosedError> {
    let data = data.to_owned();
    Control::within(cancelled, LOCAL_FILE_BUDGET).local_io(move |control| Stamp::of(&data, control))
}

pub(crate) fn newest_highlight(
    data: &Path,
    libraries: Vec<Library>,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Option<(Library, super::Highlight)>, ClosedError> {
    query(data, LOCAL_FILE_BUDGET, cancelled, move |source, control| {
        database::newest_highlight(source, &libraries, control)
    })
}

/// The reader annotations on item `parent`'s attachments.
pub(crate) fn annotations(
    data: &Path,
    library: Library,
    parent: &str,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Vec<super::ItemAnnotation>, ClosedError> {
    let parent = parent.to_owned();
    query(data, LOCAL_FILE_BUDGET, cancelled, move |source, control| {
        database::annotations(source, library, &parent, control)
    })
}

fn query<T: Send + 'static>(
    data: &Path,
    budget: Duration,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ask: impl Fn(&source::Source, &Control) -> Result<T, ClosedError> + Send + 'static,
) -> Result<T, ClosedError> {
    let data = data.to_owned();
    Control::within(cancelled, budget)
        .local_io(move |control| source::read(&data, control, |source| ask(source, control)))
}

fn read(
    source: &source::Source,
    selection: Option<&[Library]>,
    control: &Control,
) -> Result<ClosedSnapshot, ClosedError> {
    let mut snapshot = database::read(source, control, selection)?;
    snapshot.warnings.extend(source.warnings());
    keys::attach(source, &mut snapshot);
    control.check()?;
    Ok(snapshot)
}

/// The folder Zotero or the person chose, with links in its own path resolved
/// once: only what lies below it is opened without following any link. Windows
/// keeps the path as given and refuses reparse points when opening it.
pub fn trusted_folder(path: &Path) -> PathBuf {
    // Classify every component and symlink target against the cached mounts
    // before probing it; plain canonicalize could touch a remote root first.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Ok(resolved) = platform::directory(path, &Control::within(Arc::new(|| false), LOCAL_FILE_BUDGET)) {
        return resolved;
    }
    path.to_owned()
}

/// The real place of a file a person chose or typed. Links in the path, the
/// file's own name included, are followed once, here, and every later step
/// uses the real place, so a link changed afterwards leads nowhere.
///
/// Only code that has the person's own choice makes one: a typed argument, a
/// window's file panel, or a place saved from such a choice. A path from an AI
/// app, a document or a library never does. It is never read from a request,
/// so no request can claim to be the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen(PathBuf);

impl Chosen {
    /// A file, there or not yet. A path that leaves this computer's disks
    /// without a link stays as typed. A link that leads off them, in a circle
    /// or to another kind of file is an error.
    pub fn file(path: &Path) -> Result<Self, ClosedError> {
        let real = Self::folder(path)?;
        let named = |path: &Path| path.extension().map(std::ffi::OsStr::to_ascii_lowercase);
        let same = match TextKind::of(path) {
            Some(kind) => TextKind::of(&real.0) == Some(kind),
            None => path.extension().is_none() || named(&real.0) == named(path),
        };
        if !same {
            return Err(ClosedError::UnsafeSource);
        }
        Ok(real)
    }

    /// The place for a new file: its folder's links are followed, and a link
    /// already at its name stays there and counts as a file in the way.
    pub fn destination(path: &Path) -> Result<Self, ClosedError> {
        match (path.parent(), path.file_name()) {
            (Some(folder), Some(name)) => Ok(Self(Self::folder(folder)?.0.join(name))),
            _ => Ok(Self(path.to_owned())),
        }
    }

    /// A place saved when the person chose it. Nothing is followed again; see
    /// [`Self::stands`] before it is used. Windows spells a resolved path
    /// `\\?\C:\`, which is the same place, not one behind a link.
    pub fn saved(path: &Path) -> Self {
        Self(crate::file::plain_disk(path))
    }

    /// Whether the place is still itself, and not now reached through a link.
    pub fn stands(&self) -> bool {
        Self::folder(&self.0).is_ok_and(|now| now == *self)
    }

    fn folder(path: &Path) -> Result<Self, ClosedError> {
        let given = path.to_owned();
        Control::within(Arc::new(|| false), LOCAL_FILE_BUDGET)
            .local_io(move |control| platform::chosen(&given, control))
            .map(Self)
    }
}

impl std::ops::Deref for Chosen {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl From<Chosen> for PathBuf {
    fn from(chosen: Chosen) -> Self {
        chosen.0
    }
}

/// A path an AI app named. It opens nothing by itself and never becomes
/// [`Chosen`]: it is read where it says, refusing every link, or where the
/// person's own choice already reaches.
#[derive(Clone, Debug)]
pub struct NamedByApp(PathBuf);

impl NamedByApp {
    pub fn new(path: &str) -> Option<Self> {
        Some(Self(path.into())).filter(|named| named.0.is_absolute())
    }

    /// The path as it was named, for a reader that refuses every link.
    pub fn as_named(&self) -> &Path {
        &self.0
    }

    /// The real place this leads to, when that is one of the files the person
    /// chose or is in its folder. The app could name that place directly, so a
    /// link to it gives nothing more.
    pub fn beside(&self, chosen: &[Chosen]) -> Option<PathBuf> {
        let real = Chosen::file(&self.0).ok()?;
        chosen
            .iter()
            .any(|file| real == *file || file.parent().is_some_and(|folder| real.starts_with(folder)))
            .then_some(real.0)
    }
}

/// Resolve a folder only after the platform has established local residency.
pub fn resident_folder(path: &Path) -> Result<PathBuf, ClosedError> {
    let control = Control::within(Arc::new(|| false), LOCAL_FILE_BUDGET);
    let path = path.to_owned();
    control.local_io(move |control| {
        let folder = platform::directory(&path, control)?;
        #[cfg(windows)]
        let folder = canonicalize_without_recall(&folder).map_err(|_| ClosedError::UnsafeSource)?;
        Ok(folder)
    })
}

/// The text Zotero cached for attachment `key` of the data directory `data`,
/// or `None` when Zotero cached none. Only a regular local file is read, in
/// at most ten seconds, and the text stays in memory.
pub fn read_text_cache(
    data: &Path,
    key: &str,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Option<String>, ClosedError> {
    if !super::valid_key(key) {
        return Err(ClosedError::UnsafeSource);
    }
    use std::io::Read;
    let path = trusted_folder(data).join("storage").join(key).join(".zotero-ft-cache");
    let limit = crate::zotero_local::fulltext::MAX_TEXT_BYTES as u64;
    let read = with_local_file(&path, cancelled, LOCAL_FILE_BUDGET, move |file| {
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes).map(|_| bytes)
    })?;
    let Some(bytes) = read else { return Ok(None) };
    let bytes = bytes.map_err(|_| ClosedError::Unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(ClosedError::TooLarge);
    }
    String::from_utf8(bytes).map(Some).map_err(|_| ClosedError::Unreadable)
}

const LOCAL_FILE_BUDGET: Duration = Duration::from_secs(10);

/// Use an opened regular, resident local file without following any link in
/// its path. Opening and the operation share a bounded I/O slot and one
/// deadline; cancelled or late results are dropped, never published. On macOS
/// dataless materialization is disabled for the worker that opens the file
/// and runs the operation.
pub fn with_local_file<T: Send + 'static>(
    path: &Path,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    budget: Duration,
    operation: impl FnOnce(std::fs::File) -> T + Send + 'static,
) -> Result<Option<T>, ClosedError> {
    let control = Control::within(cancelled, budget.min(LOCAL_FILE_BUDGET));
    let path = path.to_owned();
    control.local_io(move |control| {
        let file = platform::local_file(&path, control)?;
        control.check()?;
        Ok(file.map(operation))
    })
}

/// Open a resolved file the person explicitly asked to copy. Its location
/// may be remote, but its data must already be present in that filesystem.
pub fn open_resident_file(
    path: &Path,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Option<std::fs::File>, ClosedError> {
    let control = Control::within(cancelled, LOCAL_FILE_BUDGET);
    let path = path.to_owned();
    control.local_io(move |control| {
        control.check()?;
        platform::open_regular(&path)
    })
}

/// Compare two regular local files through no-follow handles, within one I/O
/// slot and deadline. The first must exist; `None` means the second is missing.
/// Links, remote files and unavailable identities are errors, never a match.
pub fn same_local_file(
    first: &Path,
    second: &Path,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    budget: Duration,
) -> Result<Option<bool>, ClosedError> {
    let control = Control::within(cancelled, budget.min(LOCAL_FILE_BUDGET));
    let first = first.to_owned();
    let second = second.to_owned();
    control.local_io(move |control| {
        let first = platform::local_file(&first, control)?.ok_or(ClosedError::NotFound)?;
        let Some(second) = platform::local_file(&second, control)? else {
            return Ok(None);
        };
        let identity = |file: &std::fs::File| {
            let metadata = file.metadata().map_err(|_| ClosedError::Unreadable)?;
            platform::file_identity(file, &metadata)
                .map(|(identity, _)| identity)
                .ok_or(ClosedError::Unreadable)
        };
        let same = identity(&first)? == identity(&second)?;
        control.check()?;
        Ok(Some(same))
    })
}

/// Identify a local file by its open handle, refusing multiply linked files.
pub(crate) fn unlinked_file_identity(file: &std::fs::File, metadata: &std::fs::Metadata) -> Option<[u64; 2]> {
    let (identity, links) = platform::file_identity(file, metadata)?;
    (links == 1).then_some(identity)
}

#[derive(Clone)]
struct Control {
    deadline: Instant,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
}
impl Control {
    fn local_io<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Control) -> Result<T, ClosedError> + Send + 'static,
    ) -> Result<T, ClosedError> {
        self.io(move |control| {
            // The pool starts a fresh thread for each operation. Its policy
            // covers path traversal and reads and ends with that worker.
            #[cfg(target_os = "macos")]
            crate::dataless::disable().map_err(|_| ClosedError::UnsafeSource)?;
            operation(control)
        })
    }

    /// Filesystem calls may stall in the kernel. Bound both the caller's wait
    /// and detached jobs; a late result can only be dropped, never published.
    fn io<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Control) -> Result<T, ClosedError> + Send + 'static,
    ) -> Result<T, ClosedError> {
        use ibis_os::file_io::{Admission, Pool, Scope};
        static POOL: std::sync::OnceLock<Pool> = std::sync::OnceLock::new();
        let check = || (self.cancelled)();
        // One absolute deadline for the whole closed read: nothing here
        // reports progress, so the budget is whatever is left of it.
        let scope = Scope::new(&check, self.deadline.saturating_duration_since(Instant::now()));
        let worker = self.clone();
        POOL.get_or_init(|| Pool::new(8, 0))
            .run(&scope, Admission::Wait, move || {
                worker.check().and_then(|()| operation(&worker))
            })
            .map_err(|error| match error {
                ibis_os::file_io::Error::Cancelled => ClosedError::Cancelled,
                ibis_os::file_io::Error::TimedOut => ClosedError::TimedOut,
                _ => ClosedError::Unreadable,
            })?
    }

    fn within(cancelled: Arc<dyn Fn() -> bool + Send + Sync>, budget: Duration) -> Self {
        Self {
            deadline: Instant::now() + budget,
            cancelled,
        }
    }

    fn check(&self) -> Result<(), ClosedError> {
        if (self.cancelled)() {
            Err(ClosedError::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(ClosedError::TimedOut)
        } else {
            Ok(())
        }
    }
}

/// A path heuristic warning, not a claim to detect every sync client.
pub fn cloud_synced(data: &Path) -> bool {
    let parts: Vec<_> = data
        .components()
        .map(|p| p.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    parts.iter().enumerate().any(|(i, p)| {
        [
            "dropbox",
            "onedrive",
            "google drive",
            "googledrive",
            "my drive",
            "icloud drive",
            "iclouddrive",
            "box",
            "box sync",
            "pcloud drive",
            "nextcloud",
            "owncloud",
            "sync",
            "syncthing",
        ]
        .contains(&p.as_str())
            || p.starts_with("dropbox (")
            || p.starts_with("onedrive -")
            || (i > 0 && parts[i - 1] == "library" && ["cloudstorage", "mobile documents"].contains(&p.as_str()))
    })
}

#[cfg(test)]
mod tests;

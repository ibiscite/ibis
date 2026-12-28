//! Bounded, read-only file loading and platform notifications. A failed reload
//! never produces an empty candidate: callers keep their last good snapshot.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, TryLockError, Weak};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use thiserror::Error;

use crate::{LoadedLibrary, attachments, bibtex, csl_json, exported};
use ibis_core::contract::{Availability, Fingerprint, LibraryObject, Snapshot};

mod io;
mod watch;

pub use io::is_file;
pub(crate) use io::read_library_file_sync;

pub const MAX_LIBRARY_BYTES: u64 = 64 * 1024 * 1024;
const SETTLE: Duration = Duration::from_millis(250);

/// Native discovery and health share file reads' eight-call limit and two-second wait,
/// which, without progress to report, runs from the call's start.
pub fn inspect_io<T: Send + 'static>(operation: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    io::bounded(move || Ok(operation())).ok()
}

/// Allowlisted diagnostics: never expose paths, contents or operating system errors.
/// Front ends add any context about their installed references.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SourceError {
    #[error("the library load was cancelled")]
    Cancelled,
    #[error("the library file was moved, renamed or removed")]
    Missing,
    /// The file's own metadata says its data is in the cloud: the only
    /// error that asks for a download.
    #[error("the library file is online-only; download it to this computer first")]
    OnlineOnly,
    #[error("Ibis is not allowed to open the library file; check its permissions")]
    PermissionDenied,
    #[error("the library file could not be read")]
    Unavailable,
    #[error("the library file did not finish reading in time; try again")]
    TimedOut,
    #[error("the library must be a regular file")]
    NotRegular,
    #[error("the library file is larger than 64 MiB")]
    TooLarge,
    #[error("the library file is not UTF-8 text; save it as UTF-8")]
    Unreadable,
    #[error("the library file contains an unfinished entry")]
    Incomplete,
    #[error("the library file is still being saved; try again once it is saved")]
    Changing,
    #[error("automatic library updates are unavailable; use Reload to try again")]
    WatchUnavailable,
    #[error("the library file does not contain valid reference data")]
    InvalidData,
    #[error("the CSV file's first row does not name the template's columns")]
    CsvTemplate,
    #[error("the file is not in a format Ibis reads")]
    UnknownFormat,
    #[error("the attachment file is outside the library's folder; Settings › Libraries can allow it")]
    AttachmentOutsideLibrary,
}

impl SourceError {
    /// A failure that can pass by itself, such as a brief I/O failure, a
    /// sharing lock or a read that stalled, so one more read may succeed.
    /// An online-only file or a refused permission stays so until the
    /// person acts, and a watch sees that change by itself.
    pub(crate) fn is_transient(self) -> bool {
        matches!(self, Self::Unavailable | Self::TimedOut)
    }
}

/// A watch read that failed transiently is read once more before its error
/// is reported, since one interrupted observation cannot overturn an open.
#[derive(Default)]
struct TransientRetry {
    retried: bool,
}

impl TransientRetry {
    /// Whether to read again rather than report `error`. Never twice in a
    /// row, and never for the error that is already reported.
    fn retry(&mut self, error: Option<SourceError>, reported: Option<SourceError>) -> bool {
        let transient = error.is_some_and(SourceError::is_transient);
        let retry = transient && !self.retried && error != reported;
        self.retried = transient;
        retry
    }
}

fn file_io_error(error: std::io::Error) -> SourceError {
    match error.kind() {
        std::io::ErrorKind::NotFound => SourceError::Missing,
        std::io::ErrorKind::PermissionDenied => SourceError::PermissionDenied,
        _ => SourceError::Unavailable,
    }
}

/// What a library file holds, from its name or reference entry structure.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Bibtex,
    CslJson,
    Ris,
    Csv,
    Endnote,
    Tagged,
}

/// Each format with the file names it goes by: the one place a format is named.
/// Front ends take their chooser and drop lists from here. EndNote online saves
/// RIS as `.txt`, but that name alone does not say a file is a library.
const NAMES: [(Format, &[&str]); 6] = [
    (Format::Bibtex, &["bib", "bibtex", "biblatex"]),
    (Format::CslJson, &["json", "csljson"]),
    (Format::Ris, &["ris", "txt"]),
    (Format::Csv, &["csv"]),
    (Format::Endnote, &["xml"]),
    (Format::Tagged, &["enw"]),
];

impl Format {
    fn parse(
        self,
        library: &ibis_core::contract::LibraryId,
        text: &str,
        budget: bibtex::Budget,
        previous: Option<&Snapshot>,
    ) -> Result<crate::ParsedLibrary, SourceError> {
        Ok(match self {
            Self::CslJson => csl_json::load_str(library, text)?,
            Self::Tagged => exported::ris::tagged(library, text, previous)?,
            Self::Ris => exported::ris::load(library, text, previous)?,
            Self::Csv => exported::csv::load(library, text, previous)?,
            Self::Endnote => crate::endnote::load_xml(library, text)?,
            Self::Bibtex => bibtex::load_with_budget(library, text, budget, previous),
        })
    }

    /// By name first: BibTeX comments may start with a JSON-looking bracket.
    /// An unknown name needs a RIS opening or a BibTeX entry block.
    pub(crate) fn of(path: &Path, text: &str) -> Result<Self, SourceError> {
        match Self::named(path) {
            Some(format) => Ok(format),
            None if crate::exported::ris::looks_like_ris(text) => Ok(Self::Ris),
            None if bibtex::has_entry_block(text) => Ok(Self::Bibtex),
            None => Err(SourceError::UnknownFormat),
        }
    }

    /// Read-only capabilities follow the canonical file's detected format.
    /// A proposal rewrites the file at the path the caller named, so that name
    /// must say BibTeX too: never a file recognised only by its text, or a link
    /// whose own name says another format.
    fn capabilities(self, asked: &Path) -> &'static [crate::SourceCapability] {
        use crate::SourceCapability::*;
        match self {
            Self::Bibtex if Self::named(asked) == Some(Self::Bibtex) => &[
                BibliographicRecords,
                NativeCitationKeys,
                AttachmentText,
                Proposals,
                OriginalEntries,
            ],
            Self::Bibtex => &[
                BibliographicRecords,
                NativeCitationKeys,
                AttachmentText,
                OriginalEntries,
            ],
            Self::CslJson => &[BibliographicRecords, NativeCitationKeys, AttachmentText],
            // No citation keys and no attachments.
            Self::Tagged | Self::Ris | Self::Csv | Self::Endnote => &[BibliographicRecords],
        }
    }

    pub(crate) fn named(path: &Path) -> Option<Self> {
        NAMES.iter().find_map(|(format, names)| {
            path.extension()
                .is_some_and(|extension| names.iter().any(|name| extension.eq_ignore_ascii_case(name)))
                .then_some(*format)
        })
    }
}

/// Every file name ending a library file chooser offers.
pub fn library_file_extensions() -> impl Iterator<Item = &'static str> {
    NAMES.iter().flat_map(|(_, names)| names.iter().copied())
}

/// Whether a file's name alone says it is a library, as a dropped file's must.
pub fn names_a_library(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        !extension.eq_ignore_ascii_case("txt")
            && library_file_extensions().any(|name| extension.eq_ignore_ascii_case(name))
    })
}

fn retry_io<T>(mut operation: impl FnMut() -> std::io::Result<T>, mut pause: impl FnMut()) -> std::io::Result<T> {
    let mut remaining = 2;
    loop {
        match operation() {
            Err(error)
                if remaining > 0
                    && (matches!(error.kind(), std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock)
                    // Windows sharing/lock violations, not permanent access denial.
                    || cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))) =>
            {
                remaining -= 1;
                pause();
            }
            result => return result,
        }
    }
}

/// `expected` is the size the file reported; reading into exactly that much
/// keeps a large library from briefly costing twice its size.
fn read_text(file: impl Read, expected: u64, advance: &dyn Fn()) -> Result<String, SourceError> {
    let mut bytes = Vec::with_capacity(usize::try_from(expected.min(MAX_LIBRARY_BYTES)).unwrap_or(0));
    let file = io::Reporting::new(file, advance);
    file.take(MAX_LIBRARY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(file_io_error)?;
    if bytes.len() as u64 > MAX_LIBRARY_BYTES {
        return Err(SourceError::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| SourceError::Unreadable)
}

fn canonical_path(path: &Path, scope: &io::Scope<'_>) -> Result<PathBuf, SourceError> {
    let path = path.to_path_buf();
    scope.run(move || canonical_path_sync(&path).map_err(file_io_error))
}

// Only call directly from a job already protected by the filesystem deadline.
fn canonical_path_sync(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

fn canonical_attachment_path(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(windows)]
    {
        use crate::zotero_local::closed::{canonicalize_without_recall, path_attributes};
        use ibis_os::checked_file::windows_needs_download;
        if windows_needs_download(path_attributes(path)?) {
            // Check containment without opening the placeholder, even for metadata.
            // The shared file opener will return CloudOnly when asked to read it.
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(std::io::ErrorKind::InvalidInput.into());
            };
            return Ok(canonicalize_without_recall(parent)?.join(name));
        }
        canonicalize_without_recall(path)
    }
    #[cfg(not(windows))]
    canonical_path_sync(path)
}

// Canonicalize only the directory: editor replacement must keep selecting the
// filename. Preserve explicit verbatim semantics until the whole leaf is known;
// simplifying just its parent can make `library.bib.` select `library.bib`.
fn watched_path(path: &Path) -> std::io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let parent = canonical_path(parent, &io::Scope::new(&|| false)).or_else(|_| std::path::absolute(parent))?;
    #[cfg(windows)]
    if matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if prefix.kind().is_verbatim()) {
        return Ok(parent.join(path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?));
    }
    Ok(parent.join(path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?))
}

/// The exact bytes and source identity seen by a completed load. Pass this to
/// `SourceWatch::with_library` to avoid parsing an unchanged source again.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceSnapshot {
    source: PathBuf,
    // Shares the buffer that was read; `Arc<str>` would copy all of it.
    text: Arc<String>,
}

impl SourceSnapshot {
    pub(crate) fn text(&self) -> Arc<String> {
        self.text.clone()
    }

    /// The bytes read.
    pub fn size(&self) -> usize {
        self.text.len()
    }

    /// What two observations compare, without keeping the text alive.
    pub fn revision(&self) -> SourceRevision {
        SourceRevision {
            digest: Fingerprint::of_bytes(self.text.as_bytes()),
            source: self.source.clone(),
        }
    }
}

/// An earlier observation, remembered only to compare with a later one: a
/// full copy of a large library per observation would multiply its cost.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceRevision {
    source: PathBuf,
    digest: Fingerprint,
}

impl SourceRevision {
    /// What the file held.
    pub fn digest(&self) -> &Fingerprint {
        &self.digest
    }

    /// Check a selected path against the bytes and canonical identity it supplied.
    pub fn is_current(&self, path: &Path) -> bool {
        self.check_current(path, &|| false).unwrap_or(false)
    }

    pub fn check_current(&self, path: &Path, cancelled: &dyn Fn() -> bool) -> Result<bool, SourceError> {
        SourceSnapshot::read_with(path, || {}, &io::Scope::new(cancelled)).map(|current| current.revision() == *self)
    }
}

/// Reuse parsing across warm connections while reading the bytes that exist
/// now. The spelling of a source path still controls its write capabilities.
#[derive(Default)]
pub struct FileLoads {
    recent: Mutex<Vec<Arc<Kept>>>,
    opening: Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>,
    parses: AtomicU64,
}

struct Kept {
    revision: SourceRevision,
    bibtex: bool,
    loaded: LoadedLibrary,
    /// What each attachment probe answered, for a library that has attachments.
    probed: Option<Vec<(String, Availability)>>,
}

impl FileLoads {
    pub fn parses(&self) -> u64 {
        self.parses.load(Ordering::Relaxed)
    }

    fn source_gate(&self, source: &Path) -> Arc<Mutex<()>> {
        let mut opening = self.opening.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(gate) = opening.get(source).and_then(Weak::upgrade) {
            return gate;
        }
        opening.retain(|_, gate| gate.strong_count() > 0);
        let gate = Arc::new(Mutex::new(()));
        opening.insert(source.to_path_buf(), Arc::downgrade(&gate));
        gate
    }

    /// The revision is None when the library depends on more than its bytes,
    /// so an engine installs it again rather than trusting what it has.
    pub fn open(
        &self,
        path: &Path,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(LoadedLibrary, SourceSnapshot, Option<SourceRevision>), SourceError> {
        let scope = io::Scope::new(cancelled);
        let observation = SourceSnapshot::read_with(path, || {}, &scope)?;
        let revision = observation.revision();
        let bibtex = Format::named(path) == Some(Format::Bibtex);
        let base = observation.source.parent().ok_or(SourceError::Unavailable)?;
        // Serialize opens for one canonical source so its aliases and revisions
        // can reuse the preceding snapshot. Other files need neither this gate
        // nor the shared cache lock while parsing or probing.
        let gate = self.source_gate(&revision.source);
        let _open = loop {
            if cancelled() {
                return Err(SourceError::Cancelled);
            }
            match gate.try_lock() {
                Ok(guard) => break guard,
                Err(TryLockError::Poisoned(error)) => break error.into_inner(),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let (hit, previous) = {
            let mut recent = self.recent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let hit = recent
                .iter()
                .position(|kept| kept.revision == revision && kept.bibtex == bibtex)
                .map(|index| {
                    let kept = recent.remove(index);
                    recent.push(Arc::clone(&kept));
                    kept
                });
            let previous = recent
                .iter()
                .rev()
                .find(|kept| kept.revision.source == revision.source)
                .cloned();
            (hit, previous)
        };
        if let Some(kept) = hit {
            // Attachment availability can change without the source's bytes.
            let current = match &kept.probed {
                Some(probed) => scope.unchanged(base, probed),
                None => Ok(true),
            };
            if current? {
                let kept_revision = kept.probed.is_none().then(|| revision.clone());
                return Ok((kept.loaded.clone(), observation, kept_revision));
            }
        }
        self.parses.fetch_add(1, Ordering::Relaxed);
        let mut probed = Vec::new();
        let loaded = parse(
            path,
            &observation,
            previous.as_ref().map(|kept| &kept.loaded.snapshot),
            &scope,
            Some(&mut probed),
        )?;
        // A folder listing can change without the source's bytes.
        if loaded.kind == ibis_core::contract::LibraryKind::Folder {
            return Ok((loaded, observation, None));
        }
        let probed = loaded
            .snapshot
            .objects()
            .iter()
            .any(|item| matches!(item.object, LibraryObject::Attachment(_)))
            .then_some(probed);
        let returned = probed.is_none().then(|| revision.clone());
        let entry = Arc::new(Kept {
            revision,
            bibtex,
            loaded: loaded.clone(),
            probed,
        });
        let mut recent = self.recent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        recent.retain(|kept| {
            kept.revision.source != entry.revision.source || (kept.revision == entry.revision && kept.bibtex != bibtex)
        });
        // A large library can occupy the cache by itself. The engine that
        // opened it keeps its snapshot alive independently of eviction.
        while recent.len() >= 8
            || (!recent.is_empty()
                && recent
                    .iter()
                    .map(|kept| kept.loaded.snapshot.objects().len())
                    .sum::<usize>()
                    + loaded.snapshot.objects().len()
                    > 100_000)
        {
            recent.remove(0);
        }
        recent.push(entry);
        Ok((loaded, observation, returned))
    }
}

/// Load once and retain an observation for the watch-registration gap check.
/// This compares contents, so same-size edits with preserved timestamps remain
/// visible. Clones share the bounded source text rather than copying it.
pub fn load_file_snapshot(
    path: &Path,
    cancelled: &impl Fn() -> bool,
) -> Result<(LoadedLibrary, SourceSnapshot), SourceError> {
    load_file_snapshot_with(path, || {}, &io::Scope::new(cancelled))
}

/// Parse a proposed import without probing attachments, publishing a source,
/// or opening a watcher.
pub fn inspect_import(path: &Path, cancelled: &impl Fn() -> bool) -> Result<LoadedLibrary, SourceError> {
    let observation = SourceSnapshot::read_with(path, || {}, &io::Scope::new(cancelled))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(SourceError::UnknownFormat)?;
    load_text(
        ibis_core::contract::LibraryId::digest(b"import preflight"),
        name,
        &observation.text,
    )
}

fn load_file_snapshot_with(
    path: &Path,
    after_read: impl FnOnce(),
    scope: &io::Scope<'_>,
) -> Result<(LoadedLibrary, SourceSnapshot), SourceError> {
    let observation = SourceSnapshot::read_with(path, after_read, scope)?;
    let loaded = parse(path, &observation, None, scope, None)?;
    Ok((loaded, observation))
}

impl SourceSnapshot {
    /// Private canonical identity of the same observation that supplied the bytes.
    pub fn source_path(&self) -> &Path {
        &self.source
    }

    fn read_with(path: &Path, after_read: impl FnOnce(), scope: &io::Scope<'_>) -> Result<Self, SourceError> {
        let source = canonical_path(path, scope)?;
        let text = scope.read(source.clone())?;
        after_read();
        // A second look that ran out of time says so, as the first would:
        // a stalled disk is not a file still being saved.
        match canonical_path(path, scope) {
            Err(error @ (SourceError::Cancelled | SourceError::TimedOut)) => return Err(error),
            Ok(current) if current == source => {}
            _ => return Err(SourceError::Changing),
        }
        Ok(Self {
            source,
            text: Arc::new(text),
        })
    }
}

/// Strict Reload carries the second of two identical source observations.
pub fn reload_file_snapshot(
    path: &Path,
    previous: Option<&Snapshot>,
    cancelled: &impl Fn() -> bool,
) -> Result<(LoadedLibrary, SourceSnapshot), SourceError> {
    reload_file_snapshot_with(path, previous, &io::Scope::new(cancelled))
}

fn reload_file_snapshot_with(
    path: &Path,
    previous: Option<&Snapshot>,
    scope: &io::Scope<'_>,
) -> Result<(LoadedLibrary, SourceSnapshot), SourceError> {
    let observation = stable_observation_with(path, || std::thread::sleep(SETTLE), scope)?;
    let loaded = parse(path, &observation, previous, scope, None)?;
    Ok((loaded, observation))
}

/// Two identical reads, so a file an editor is still writing is never trusted.
pub(crate) fn stable_observation(path: &Path) -> Result<SourceSnapshot, SourceError> {
    stable_observation_with(path, || std::thread::sleep(SETTLE), &io::Scope::new(&|| false))
}

/// A file read as a library without becoming one, tolerating damaged entries.
pub(crate) fn parse_for_project(path: &Path, text: &str) -> Result<LoadedLibrary, SourceError> {
    parse_with_budget(
        path,
        path,
        text,
        bibtex::Budget::for_input(text.len()),
        None,
        None,
        None,
    )
}

/// `key`'s original entry in the file `item` came from, when the file still
/// holds exactly what the library read, by `cite` fingerprint.
pub fn original_entry(
    path: &Path,
    item: &ibis_core::contract::ItemRef,
    key: &str,
    cite: &ibis_core::contract::Fingerprint,
) -> Result<String, crate::project::EntryRefusal> {
    use crate::project::EntryRefusal;
    let observation = stable_observation(path).map_err(|_| EntryRefusal::Changed)?;
    // Share loading's canonical format and capability rule, retaining the
    // caller's path just as loading does, without probing attachments.
    let loaded = parse_with_budget(
        &observation.source,
        path,
        &observation.text,
        bibtex::Budget::for_input(observation.text.len()),
        None,
        None,
        None,
    )
    .map_err(|_| EntryRefusal::Changed)?;
    if !loaded.capabilities.contains(&crate::SourceCapability::OriginalEntries) {
        return Err(EntryRefusal::NoOriginal);
    }
    let current = loaded.snapshot.get(item).ok_or(EntryRefusal::Changed)?;
    if current.fingerprints.cite != *cite {
        return Err(EntryRefusal::Changed);
    }
    crate::project::entry_in(&observation.text, key)
}

fn stable_observation_with(
    path: &Path,
    settle: impl FnOnce(),
    scope: &io::Scope<'_>,
) -> Result<SourceSnapshot, SourceError> {
    let before = SourceSnapshot::read_with(path, || {}, scope)?.revision();
    settle();
    let after = SourceSnapshot::read_with(path, || {}, scope)?;
    if before != after.revision() {
        return Err(SourceError::Changing);
    }
    Ok(after)
}

/// One read policy: the same bytes give the same library whether opened or
/// reloaded. Damaged entries and work limits warn while the rest loads; a
/// stable read has already ruled out a file still being written. `asked` is
/// the path the caller named, which is the one any write goes to.
fn parse(
    asked: &Path,
    observation: &SourceSnapshot,
    previous: Option<&Snapshot>,
    scope: &io::Scope<'_>,
    probed: Option<&mut Vec<(String, Availability)>>,
) -> Result<LoadedLibrary, SourceError> {
    let text = &observation.text;
    let budget = bibtex::Budget::for_input(text.len());
    parse_with_budget(&observation.source, asked, text, budget, previous, Some(scope), probed)
}

fn parse_with_budget(
    path: &Path,
    asked: &Path,
    text: &str,
    budget: bibtex::Budget,
    previous: Option<&Snapshot>,
    scope: Option<&io::Scope<'_>>,
    probed: Option<&mut Vec<(String, Availability)>>,
) -> Result<LoadedLibrary, SourceError> {
    let (source, library, format, parsed) = parse_format(path, text, budget, previous)?;
    let parsed_cut_short = parsed.cut_short;
    let mut objects: Vec<_> = parsed.records.into_iter().map(LibraryObject::Record).collect();
    objects.extend(parsed.collections.into_iter().map(LibraryObject::Collection));
    let mut warnings = parsed.warnings;
    let folder = crate::folder::is_folder_library(&source);
    if let Some(scope) = scope {
        let references = attachments::append(parsed.attachments, &mut objects, &mut warnings);
        // A folder library says when its folder holds PDFs it has not kept.
        if folder && let Some(dir) = source.parent() {
            let kept = crate::folder::named(references.iter().map(|(_, location)| location.clone()));
            let dir = dir.to_path_buf();
            let listing = io::bounded(move || crate::folder::list(&dir, &|| false)).ok();
            if listing.is_some_and(|listing| !crate::folder::unkept(&listing, &kept).is_empty()) {
                warnings.push(crate::SourceWarning::at(crate::WarningCode::PdfsNotKept, None));
            }
        }
        let asked: Vec<_> = match probed {
            Some(_) => references.iter().take(io::MAX_ATTACHMENT_PROBES).cloned().collect(),
            None => Vec::new(),
        };
        scope.attachments(
            &mut objects,
            source.parent().ok_or(SourceError::Unavailable)?,
            references,
        )?;
        // What each probe answered, so a cached load can ask again.
        if let Some(probed) = probed {
            *probed = asked
                .into_iter()
                .filter_map(|(index, location)| match &objects[index] {
                    LibraryObject::Attachment(attachment) => Some((location, attachment.availability)),
                    _ => None,
                })
                .collect();
        }
    }
    let mut snapshot = match previous {
        Some(previous) => Snapshot::new_reusing(objects, previous, &parsed.reused),
        None => Snapshot::new(objects),
    }
    .map_err(|_| SourceError::InvalidData)?;
    if let Some(previous) = previous {
        snapshot.reuse_unchanged(previous);
    }
    let (kind, capabilities) = if folder {
        (
            ibis_core::contract::LibraryKind::Folder,
            crate::SourceCapability::FOLDER,
        )
    } else {
        (file_kind(&source), format.capabilities(asked))
    };
    Ok(LoadedLibrary {
        library,
        kind,
        capabilities,
        snapshot,
        warnings,
        duplicate_keys: parsed.duplicate_keys,
        cut_short: parsed_cut_short,
        damaged_keys: parsed.damaged_keys,
        repeats: parsed.repeats,
        entries: parsed.entries,
    })
}

/// The file's own records and attachments, before anything is probed.
fn parse_format(
    path: &Path,
    text: &str,
    budget: bibtex::Budget,
    previous: Option<&Snapshot>,
) -> Result<(PathBuf, ibis_core::contract::LibraryId, Format, crate::ParsedLibrary), SourceError> {
    let source = std::path::absolute(path).map_err(|_| SourceError::Unavailable)?;
    let library = library_id(&source);
    let text = text.trim_start_matches('\u{feff}');
    let format = Format::of(&source, text)?;
    let parsed = format.parse(&library, text, budget, previous)?;
    Ok((source, library, format, parsed))
}

/// Identity for an absolute, native library file path. This is also used to
/// show and edit its permissions before the picker has read the library.
pub fn library_id(absolute: &Path) -> ibis_core::contract::LibraryId {
    if crate::folder::is_folder_library(absolute) {
        crate::folder::library_id(absolute)
    } else {
        crate::identity::library_id(file_kind(absolute), &[absolute.as_os_str().as_encoded_bytes()])
    }
}

/// The id of the library a person named by `path`, a file or a folder, before
/// it is read: the one its reader gives it, from its real place on the disk.
#[allow(
    clippy::disallowed_methods,
    reason = "Callers run this on the bounded source I/O worker (inspect_io)."
)]
pub fn named_library_id(path: &Path) -> ibis_core::contract::LibraryId {
    let path = crate::folder::library_file(path);
    // A file that is gone keeps its name: its folder may be a link, as `/tmp` is on a Mac.
    let gone = || {
        let mut folders = path.ancestors().skip(1);
        folders.find_map(|folder| Some(folder.canonicalize().ok()?.join(path.strip_prefix(folder).ok()?)))
    };
    library_id(&path.canonicalize().ok().or_else(gone).unwrap_or(path.clone()))
}

/// The id of the shared bibliography at `address`, before its copy is read.
pub fn shared_bib_id(address: &str) -> ibis_core::contract::LibraryId {
    crate::identity::library_id(ibis_core::contract::LibraryKind::SharedBib, &[address.as_bytes()])
}

/// The library kind a file name can identify before the first read.
pub fn file_kind(path: &Path) -> ibis_core::contract::LibraryKind {
    use ibis_core::contract::LibraryKind;
    if Format::named(path) == Some(Format::Endnote) {
        LibraryKind::Endnote
    } else {
        LibraryKind::File
    }
}

/// Read library text a caller already holds, such as one piped in, with the
/// same parsers, limits and warnings as a file. `name`, such as `refs.bib`,
/// chooses the format as a file's name would, and `library` is the caller's
/// identity for it. With no file behind it, it has no attachments, original
/// entries or proposals: it declares records and the format's own keys.
pub fn load_text(
    library: ibis_core::contract::LibraryId,
    name: &str,
    text: &str,
) -> Result<LoadedLibrary, SourceError> {
    if text.len() as u64 > MAX_LIBRARY_BYTES {
        return Err(SourceError::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}');
    let format = Format::of(Path::new(name), text)?;
    let parsed = format.parse(&library, text, bibtex::Budget::for_input(text.len()), None)?;
    let objects = parsed.records.into_iter().map(LibraryObject::Record).collect();
    Ok(LoadedLibrary {
        library,
        kind: ibis_core::contract::LibraryKind::Snapshot,
        capabilities: match format {
            Format::Bibtex | Format::CslJson => &[
                crate::SourceCapability::BibliographicRecords,
                crate::SourceCapability::NativeCitationKeys,
            ],
            Format::Tagged | Format::Ris | Format::Csv | Format::Endnote => crate::SourceCapability::SNAPSHOT,
        },
        snapshot: Snapshot::new(objects).map_err(|_| SourceError::InvalidData)?,
        warnings: parsed.warnings,
        cut_short: parsed.cut_short,
        duplicate_keys: parsed.duplicate_keys,
        damaged_keys: parsed.damaged_keys,
        repeats: parsed.repeats,
        entries: parsed.entries,
    })
}

/// Read a group's `.bib` as it was fetched from `address`, which is also its
/// identity. Like any text with no file behind it, it has no attachments,
/// original entries or proposals, so nothing can be written back. A page that
/// is not a bibliography, such as a sign-in page, is refused, not read as an
/// empty library.
pub fn load_shared_bib(address: &str, text: &str) -> Result<LoadedLibrary, SourceError> {
    use ibis_core::contract::LibraryKind;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with('<') || !bibtex::has_entry_block(text) {
        return Err(SourceError::UnknownFormat);
    }
    let library = shared_bib_id(address);
    let loaded = LoadedLibrary {
        kind: LibraryKind::SharedBib,
        ..load_text(library, "shared.bib", text)?
    };
    if loaded.snapshot.objects().is_empty() {
        return Err(SourceError::UnknownFormat);
    }
    Ok(loaded)
}

/// Where the attachment `key` of `parent` is, when the library file at
/// `path` still holds that reference as the library read it (`full` is its
/// fingerprint). Links are resolved to check the library-folder boundary;
/// `outside_library` explicitly allows files beyond it. `None` when the file
/// has no such attachment or its location is missing or not a local file.
pub fn attachment_file(
    path: &Path,
    parent: &ibis_core::contract::ItemRef,
    full: &Fingerprint,
    key: &str,
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<PathBuf>, SourceError> {
    attachment_files(path, &[(parent, full)], outside_library, cancelled)?
        .pop()
        .into_iter()
        .flatten()
        .find(|(found, _)| found == key)
        .map_or(Ok(None), |(_, file)| file)
}

/// [`attachment_file`] for every attachment of each of `parents`, reading
/// the library file once: for each parent, in order, its attachments' keys
/// and where each is, or why it is refused.
pub fn attachment_files(
    path: &Path,
    parents: &[(&ibis_core::contract::ItemRef, &Fingerprint)],
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<AttachmentFiles>, SourceError> {
    attachment_files_named(path, parents, outside_library, cancelled, |_, _, _| {})
}

type AttachmentFiles = Vec<(String, Result<Option<PathBuf>, SourceError>)>;

/// Also tell the local review the parent, key and leaf name, even if the
/// attachment cannot be opened. Names never stand in for a resolved path.
pub fn attachment_files_named(
    path: &Path,
    parents: &[(&ibis_core::contract::ItemRef, &Fingerprint)],
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
    named: impl FnMut(&ibis_core::contract::ItemRef, &str, &str),
) -> Result<Vec<AttachmentFiles>, SourceError> {
    let (source, locations) = attachment_locations(path, parents, cancelled, named)?;
    let resolve = attachment_resolver(&source.source, outside_library);
    Ok(locations
        .into_iter()
        .map(|files| {
            files
                .into_iter()
                .map(|(key, location)| (key, resolve(&location, cancelled)))
                .collect()
        })
        .collect())
}

/// Read the file fields once. A search can keep their spelling and validate
/// just the files in an answer while this library revision remains current.
#[allow(
    clippy::type_complexity,
    reason = "One list of keys and locations per requested parent."
)]
pub fn attachment_locations(
    path: &Path,
    parents: &[(&ibis_core::contract::ItemRef, &Fingerprint)],
    cancelled: &dyn Fn() -> bool,
    named: impl FnMut(&ibis_core::contract::ItemRef, &str, &str),
) -> Result<(SourceSnapshot, Vec<Vec<(String, String)>>), SourceError> {
    let (source, library, objects, located) = located(path, cancelled, named)?;
    if parents.iter().any(|(parent, _)| library != parent.library) {
        return Err(SourceError::Changing);
    }
    let snapshot = Snapshot::new(objects).map_err(|_| SourceError::InvalidData)?;
    if parents.iter().any(|(parent, full)| {
        snapshot
            .get(parent)
            .is_none_or(|current| current.fingerprints.full != **full)
    }) {
        return Err(SourceError::Changing);
    }
    Ok((
        source,
        parents
            .iter()
            .map(|(parent, _)| located.get(parent).cloned().unwrap_or_default())
            .collect(),
    ))
}

impl SourceRevision {
    /// Resolve only the file fields needed by one search or permission check.
    pub fn attachment_resolver(
        &self,
        outside: bool,
    ) -> impl Fn(&str, &dyn Fn() -> bool) -> Result<Option<PathBuf>, SourceError> + '_ {
        attachment_resolver(&self.source, outside)
    }
}

fn attachment_resolver(
    source: &Path,
    outside: bool,
) -> impl Fn(&str, &dyn Fn() -> bool) -> Result<Option<PathBuf>, SourceError> + '_ {
    let storage = std::cell::OnceCell::new();
    move |location, cancelled| {
        let base = source.parent().ok_or(SourceError::Unavailable)?;
        within(base, Path::new(location), outside, cancelled, || {
            storage.get_or_init(crate::zotero_source::storage_folders)
        })
    }
}

/// The library file at `path` as it is now: its own path, its library, what it
/// holds, and for each reference its attachments' keys and locations.
#[allow(clippy::type_complexity, reason = "Read by its two callers right here.")]
fn located(
    path: &Path,
    cancelled: &dyn Fn() -> bool,
    named: impl FnMut(&ibis_core::contract::ItemRef, &str, &str),
) -> Result<
    (
        SourceSnapshot,
        ibis_core::contract::LibraryId,
        Vec<LibraryObject>,
        HashMap<ibis_core::contract::ItemRef, Vec<(String, String)>>,
    ),
    SourceError,
> {
    let observation = SourceSnapshot::read_with(path, || {}, &io::Scope::new(cancelled))?;
    let (_, library, _, parsed) = parse_format(
        &observation.source,
        &observation.text,
        bibtex::Budget::for_input(observation.text.len()),
        None,
    )?;
    if cancelled() {
        return Err(SourceError::Cancelled);
    }
    let records = parsed.records.into_iter().chain(parsed.repeats);
    let mut objects: Vec<_> = records.map(LibraryObject::Record).collect();
    let mut located = HashMap::<_, Vec<_>>::new();
    let files = parsed.attachments.into_iter().chain(parsed.repeat_files).collect();
    for (index, location) in attachments::append_named(files, &mut objects, &mut Vec::new(), named) {
        if cancelled() {
            return Err(SourceError::Cancelled);
        }
        if let LibraryObject::Attachment(attachment) = &objects[index]
            && let Some(parent) = &attachment.parent
        {
            let found = (attachment.id.key.clone(), location);
            located.entry(parent.clone()).or_default().push(found);
        }
    }
    Ok((observation, library, objects, located))
}

fn file_name(path: &Path) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    Some(path.file_name()?.to_str()?.nfc().collect::<String>().to_lowercase())
}

/// The references in the library file at `path` that have `file` attached,
/// each with its full fingerprint in the file as it is now.
/// Only an attachment with the file's own name is looked for on the disk.
pub fn attachment_parents(
    path: &Path,
    file: &Path,
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(ibis_core::contract::ItemRef, Fingerprint)>, SourceError> {
    let (source, _, objects, located) = located(path, cancelled, |_, _, _| {})?;
    let base = source.source.parent().ok_or(SourceError::Unavailable)?;
    let real = |path: PathBuf| io::bounded(move || canonical_attachment_path(&path).map_err(file_io_error));
    let (wanted, wanted_name) = (real(file.to_path_buf())?, file_name(file));
    let storage = std::cell::OnceCell::new();
    let mut parents: Vec<_> = located
        .into_iter()
        .filter(|(_, files)| {
            files.iter().any(|(_, location)| {
                let location = Path::new(location);
                file_name(location) == wanted_name
                    && within(base, location, outside_library, cancelled, || {
                        storage.get_or_init(crate::zotero_source::storage_folders)
                    })
                    .ok()
                    .flatten()
                    .is_some_and(|found| real(found).is_ok_and(|found| found == wanted))
            })
        })
        .map(|(parent, _)| parent)
        .collect();
    parents.sort();
    let snapshot = Snapshot::new(objects).map_err(|_| SourceError::InvalidData)?;
    Ok(parents
        .into_iter()
        .filter_map(|parent| {
            let full = snapshot.get(&parent)?.fingerprints.full.clone();
            Some((parent, full))
        })
        .collect())
}

/// [`attachment_path`], also accepting a file named by its full path inside
/// one of `storage`'s folders: Zotero's storage, where Better BibTeX's
/// exports point. `storage` is asked only for a file outside `base`.
fn within<'a>(
    base: &Path,
    location: &Path,
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
    storage: impl FnOnce() -> &'a Vec<PathBuf>,
) -> Result<Option<PathBuf>, SourceError> {
    match attachment_path_until(base, location, outside_library, cancelled) {
        Err(SourceError::AttachmentOutsideLibrary) if location.is_absolute() => storage()
            .iter()
            .find_map(|folder| attachment_path_until(folder, location, false, cancelled).ok())
            .ok_or(SourceError::AttachmentOutsideLibrary),
        found => found,
    }
}

/// A file field's location beside its library. On Windows the canonical
/// library folder is a `\\?\C:\` path, where `/` is no separator, so it
/// becomes the plain `C:\` form before resolving attachment fields.
pub(crate) fn attachment_path(
    base: &Path,
    location: &Path,
    outside_library: bool,
) -> Result<Option<PathBuf>, SourceError> {
    attachment_path_until(base, location, outside_library, &|| false)
}

fn attachment_path_until(
    base: &Path,
    location: &Path,
    outside_library: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<PathBuf>, SourceError> {
    let path = if location.is_absolute() {
        location.to_path_buf()
    } else {
        let mut path = plain_disk(base);
        for part in location.components() {
            // A folder's entries read `./name.pdf`; `.` names nothing, and the
            // Windows local-file checks refuse it as a component.
            if part == std::path::Component::CurDir {
                continue;
            }
            // Windows resolves `..` by name before the file system sees it;
            // the local-file checks refuse ambiguous parent components.
            #[cfg(windows)]
            if part == std::path::Component::ParentDir {
                path.pop();
                continue;
            }
            path.push(part);
        }
        path
    };
    if outside_library {
        return Ok(Some(path));
    }
    let base = base.to_path_buf();
    io::Scope::new(cancelled).run(move || {
        // Darwin can materialize intermediate directories during realpath.
        // Keep the containment check under the same policy as the file read.
        #[cfg(target_os = "macos")]
        crate::dataless::disable().map_err(|_| SourceError::Unavailable)?;
        let (path, resolved) = match canonical_attachment_path(&path) {
            Ok(resolved) => (path, resolved),
            // A name typed on one system can reach another composed
            // differently: `é` as one character or as `e` and an accent.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(other) = other_composition(&path) else {
                    return Ok(None);
                };
                match canonical_attachment_path(&other) {
                    Ok(resolved) => (other, resolved),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                    Err(_) => return Err(SourceError::Unavailable),
                }
            }
            // The attachment's own failure: never worded as the library file's.
            Err(_) => return Err(SourceError::Unavailable),
        };
        if !resolved.starts_with(canonical_attachment_path(&base).map_err(file_io_error)?) {
            return Err(SourceError::AttachmentOutsideLibrary);
        }
        // Keep the original path: the PDF opener still refuses links and
        // checks every component without following them.
        Ok(Some(path))
    })
}

/// Resolve both names just as when opening an attachment. Only a confirmed
/// absence here or an identical file makes the relative link safe to copy.
pub(crate) fn can_copy_link(ours: &Path, theirs: &Path, relative: &str) -> bool {
    let at = |base: &Path| attachment_path(base, Path::new(relative), false);
    let here = match at(ours) {
        Ok(None) => return true,
        Ok(Some(path)) => path,
        Err(_) => return false,
    };
    let Ok(Some(there)) = at(theirs) else { return false };
    matches!(
        crate::zotero_local::closed::same_local_file(&here, &there, Arc::new(|| false), crate::document::READ_BUDGET),
        Ok(Some(true))
    )
}

/// `path` composed the other way (NFD when it is NFC, otherwise NFC), when
/// that differs.
fn other_composition(path: &Path) -> Option<PathBuf> {
    use unicode_normalization::{UnicodeNormalization, is_nfc};
    let text = path.to_str()?;
    let other: String = if is_nfc(text) {
        text.nfd().collect()
    } else {
        text.nfc().collect()
    };
    (other != text).then(|| PathBuf::from(other))
}

/// Kinds of document the person may open or reveal from a reference. A
/// library names its files, so a field that calls an app, script or shortcut
/// a PDF must not make Ibis launch it.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "epub", "djvu", "djv", "ps", "xps", "oxps", "mobi", "azw3", "fb2", "cbz", "html", "htm", "xhtml", "mht",
    "mhtml", "txt", "md", "rtf", "doc", "docx", "odt", "pages", "ppt", "pptx", "odp", "key", "xls", "xlsx", "ods",
    "csv", "tex", "bib", "png", "jpg", "jpeg", "gif", "tif", "tiff", "webp", "heic", "svg", "mp3", "m4a", "wav", "mp4",
    "m4v", "mov", "webm",
];

pub(crate) fn document_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| DOCUMENT_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Where a file the person asked to open or reveal really is, when it is a
/// document file that exists: links are followed, and the file may be
/// anywhere, including a network folder or an online-only placeholder that
/// the system downloads as it opens. Only for the person's own actions:
/// reading text, packs and AI apps keep [`attachment_file`]'s rules.
#[allow(
    clippy::disallowed_methods,
    reason = "The system opens the file, not Ibis: only its kind is checked."
)]
pub fn openable_file(path: &Path) -> Option<PathBuf> {
    let path = path.to_path_buf();
    io::bounded(move || {
        let resolved = canonical_attachment_path(&path).map_err(|_| SourceError::Missing)?;
        #[cfg(windows)]
        let file = crate::zotero_local::closed::path_attributes(&resolved).is_ok_and(|attributes| {
            attributes & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY == 0
        });
        #[cfg(not(windows))]
        let file = std::fs::metadata(&resolved).is_ok_and(|found| found.is_file());
        let document = file && document_extension(&resolved);
        Ok(document.then(|| plain_path(&resolved)))
    })
    .ok()
    .flatten()
}

/// A resolved path in the form other apps take: on Windows, `\\?\C:\` becomes
/// `C:\` and `\\?\UNC\server\share` becomes `\\server\share`.
#[cfg(windows)]
pub fn plain_path(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    if let Some(Component::Prefix(prefix)) = parts.next()
        && let Prefix::VerbatimUNC(server, share) = prefix.kind()
    {
        let mut plain = PathBuf::from(format!(r"\\{}\{}\", server.to_string_lossy(), share.to_string_lossy()));
        for part in parts.filter(|part| !matches!(part, std::path::Component::RootDir)) {
            plain.push(part);
        }
        return plain;
    }
    plain_disk(path)
}

#[cfg(not(windows))]
pub fn plain_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(windows)]
pub fn plain_disk(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    if let Some(Component::Prefix(prefix)) = parts.next()
        && let Prefix::VerbatimDisk(letter) = prefix.kind()
    {
        let mut plain = PathBuf::from(format!("{}:\\", char::from(letter)));
        for part in parts.filter(|part| !matches!(part, Component::RootDir)) {
            plain.push(part);
        }
        return plain;
    }
    path.to_path_buf()
}

#[cfg(not(windows))]
pub fn plain_disk(path: &Path) -> PathBuf {
    path.to_path_buf()
}

/// One read: damaged entries warn while complete entries load.
pub fn load_file(path: &Path) -> Result<LoadedLibrary, SourceError> {
    load_file_snapshot(path, &|| false).map(|(loaded, _)| loaded)
}

/// Explicit refresh obeys the same two-identical-observations rule as watches.
pub fn reload_file(path: &Path) -> Result<LoadedLibrary, SourceError> {
    reload_file_snapshot(path, None, &|| false).map(|(loaded, _)| loaded)
}

/// Watches the containing directory so editor rename-replacements keep working.
/// Dropping stops the worker; a callback already running must still be guarded
/// by the caller's source-selection generation before installing its candidate.
pub struct SourceWatch {
    stopped: Arc<AtomicBool>,
    signal: SyncSender<()>,
}

impl SourceWatch {
    pub fn new(
        path: &Path,
        mut changed: impl FnMut(Result<LoadedLibrary, SourceError>) + Send + 'static,
    ) -> Result<Self, SourceError> {
        Self::start(path, None, None, move |candidate| {
            changed(candidate.map(|(loaded, _)| loaded));
            None
        })
    }

    /// Check once after registration, but publish only if the source differs from
    /// `observation`. Seed parsing with the already loaded model. The callback gets its exact
    /// source revision and returns the installed model, or None on rejection.
    pub fn with_library(
        path: &Path,
        observation: Option<SourceSnapshot>,
        model: Snapshot,
        changed: impl FnMut(Result<(LoadedLibrary, SourceRevision), SourceError>) -> Option<Snapshot> + Send + 'static,
    ) -> Result<Self, SourceError> {
        Self::start(path, observation, Some(model), changed)
    }

    fn start(
        path: &Path,
        snapshot: Option<SourceSnapshot>,
        model: Option<Snapshot>,
        changed: impl FnMut(Result<(LoadedLibrary, SourceRevision), SourceError>) -> Option<Snapshot> + Send + 'static,
    ) -> Result<Self, SourceError> {
        Self::start_with_policy(path, snapshot, model, changed, io::supports_notifications)
    }

    fn start_with_policy(
        path: &Path,
        snapshot: Option<SourceSnapshot>,
        mut model: Option<Snapshot>,
        mut changed: impl FnMut(Result<(LoadedLibrary, SourceRevision), SourceError>) -> Option<Snapshot> + Send + 'static,
        supports_notifications: impl FnOnce(&Path) -> bool,
    ) -> Result<Self, SourceError> {
        if !supports_notifications(path) {
            return Err(SourceError::WatchUnavailable);
        }
        // Keep the selected filename, rather than canonicalizing the file inode.
        let path = watched_path(path).map_err(|_| SourceError::WatchUnavailable)?;
        let (signal, events) = mpsc::sync_channel(1);
        let failed = Arc::new(AtomicBool::new(false));
        let notify_failed = Arc::clone(&failed);
        let dirty = Arc::new(AtomicBool::new(false));
        let notify_dirty = Arc::clone(&dirty);
        let event_signal = signal.clone();
        let selected = path.clone();
        let target = Arc::new(Mutex::new(None::<PathBuf>));
        let event_target = Arc::clone(&target);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let relevant = match event {
                Ok(event) => {
                    let Ok(target) = event_target.lock() else {
                        notify_failed.store(true, Ordering::SeqCst);
                        notify_dirty.store(true, Ordering::SeqCst);
                        let _ = event_signal.try_send(());
                        return;
                    };
                    let (relevant, reset) = watch::invalidation(&event, &selected, target.as_deref());
                    if reset {
                        notify_dirty.store(true, Ordering::SeqCst);
                    }
                    relevant
                }
                Err(_) => {
                    notify_failed.store(true, Ordering::SeqCst);
                    notify_dirty.store(true, Ordering::SeqCst);
                    true
                }
            };
            if relevant {
                let _ = event_signal.try_send(());
            }
        })
        .map_err(|_| SourceError::WatchUnavailable)?;
        let mut directories = Default::default();
        watch::rearm(&mut watcher, &path, &target, &mut directories, true)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopped);
        let retry = signal.clone();
        std::thread::Builder::new()
            .name("ibis-library-watch".into())
            .spawn(move || {
                // Hashed here, not on the opening thread; the text it frees is
                // a whole library that the gap check below does not need.
                let mut snapshot = snapshot.as_ref().map(SourceSnapshot::revision);
                // Also check once after registration to close the load/watch gap.
                let mut error_reported = false;
                // Windows reports one delete as several directory events: the
                // same failure is one report until a read succeeds again.
                let mut reported = None;
                let mut transient = TransientRetry::default();
                while events.recv().is_ok() && !stop.load(Ordering::SeqCst) {
                    loop {
                        if stop.load(Ordering::SeqCst) {
                            return;
                        }
                        match events.recv_timeout(SETTLE) {
                            Ok(()) => continue,
                            Err(RecvTimeoutError::Disconnected) => return,
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    if failed.swap(false, Ordering::SeqCst) {
                        error_reported = true;
                        let _ = changed(Err(SourceError::WatchUnavailable));
                        continue;
                    }
                    // A selected symlink may now point into a different directory.
                    let candidate = if !io::supports_notifications(&path) {
                        Err(SourceError::WatchUnavailable)
                    } else {
                        watch::rearm(
                            &mut watcher,
                            &path,
                            &target,
                            &mut directories,
                            dirty.swap(false, Ordering::SeqCst),
                        )
                        .and_then(|()| {
                            stable_read(&path, &events, &stop, &mut snapshot, error_reported, model.as_ref())
                        })
                    };
                    if matches!(candidate, Err(SourceError::WatchUnavailable)) {
                        // A later leaf event must retry uncertain registrations,
                        // rather than trusting their cached path membership.
                        dirty.store(true, Ordering::SeqCst);
                    }
                    if !stop.load(Ordering::SeqCst) {
                        // Retry even if the OS sends no event when a Windows
                        // sharing lock, a brief I/O failure or a stall ends.
                        let confirm = transient.retry(candidate.as_ref().err().copied(), reported);
                        if confirm || matches!(candidate, Err(SourceError::Changing)) {
                            let _ = retry.try_send(());
                            continue;
                        }
                        match candidate {
                            Ok(Some(loaded)) => {
                                error_reported = false;
                                reported = None;
                                publish_candidate(&mut model, loaded, &mut changed);
                            }
                            Ok(None) => {}
                            Err(error) => {
                                error_reported = true;
                                if reported != Some(error) {
                                    reported = Some(error);
                                    let _ = changed(Err(error));
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|_| SourceError::WatchUnavailable)?;
        let _ = signal.try_send(());
        Ok(Self { stopped, signal })
    }
}

fn publish_candidate(
    model: &mut Option<Snapshot>,
    loaded: (LoadedLibrary, SourceRevision),
    changed: &mut impl FnMut(Result<(LoadedLibrary, SourceRevision), SourceError>) -> Option<Snapshot>,
) {
    if let Some(installed) = changed(Ok(loaded)) {
        *model = Some(installed);
    }
}

fn stable_read(
    path: &Path,
    events: &Receiver<()>,
    stopped: &AtomicBool,
    snapshot: &mut Option<SourceRevision>,
    error_reported: bool,
    previous: Option<&Snapshot>,
) -> Result<Option<(LoadedLibrary, SourceRevision)>, SourceError> {
    let cancelled = || stopped.load(Ordering::SeqCst);
    let scope = &io::Scope::new(&cancelled);
    let before = SourceSnapshot::read_with(path, || {}, scope)?.revision();
    // A zero-length file and a valid prefix can both occur during a save.
    // Require identical observations separated by another quiet interval.
    match events.recv_timeout(SETTLE) {
        Ok(()) => return Err(SourceError::Changing),
        Err(RecvTimeoutError::Disconnected) => return Err(SourceError::WatchUnavailable),
        Err(RecvTimeoutError::Timeout) => {}
    }
    if stopped.load(Ordering::SeqCst) {
        return Err(SourceError::Changing);
    }
    let after = SourceSnapshot::read_with(path, || {}, scope)?;
    let seen = after.revision();
    if before != seen {
        return Err(SourceError::Changing);
    }
    // An earlier gap error must clear even if the file returns unchanged.
    if snapshot.take().is_some_and(|previous| previous == seen) && !error_reported {
        return Ok(None);
    }
    parse(path, &after, previous, scope, None).map(|loaded| Some((loaded, seen)))
}

impl Drop for SourceWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.signal.try_send(());
    }
}

fn open_readonly(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A regular file can become a FIFO between path metadata and open.
        // Nonblocking open plus descriptor metadata prevents hanging on it.
        options.custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Avoid implicitly recalling remote-storage data if the provider state
        // changes between the path check and open. Check handle metadata too.
        options.custom_flags(0x0010_0000); // FILE_FLAG_OPEN_NO_RECALL
    }
    options.open(path)
}
#[allow(clippy::disallowed_methods)]
fn read_open_file(file: std::fs::File, advance: &dyn Fn()) -> Result<String, SourceError> {
    let metadata = file.metadata().map_err(file_io_error)?;
    if !metadata.is_file() {
        return Err(SourceError::NotRegular);
    }
    if metadata.len() > MAX_LIBRARY_BYTES {
        return Err(SourceError::TooLarge);
    }
    io::read_if_downloaded(io::needs_download(&metadata), || {
        read_text(file, metadata.len(), advance)
    })
}

#[cfg(test)]
#[cfg(unix)]
#[path = "../tests/support/subprocess_watchdog.rs"]
mod subprocess_watchdog;

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn identical_file_opens_share_a_parse_without_blocking_another_file() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("atlas.bib");
        let other = directory.path().join("tides.bib");
        std::fs::write(&first, "@book{atlas, title={Invented atlas}}").unwrap();
        std::fs::write(&other, "@book{tides, title={Invented tides}}").unwrap();
        let loads = FileLoads::default();
        let gate = loads.source_gate(&std::fs::canonicalize(&first).unwrap());

        std::thread::scope(|threads| {
            let held = gate.lock().unwrap();
            let first_open = threads.spawn(|| loads.open(&first, &|| false).unwrap());
            let second_open = threads.spawn(|| loads.open(&first, &|| false).unwrap());
            let (send, received) = mpsc::channel();
            let loads = &loads;
            threads.spawn(move || send.send(loads.open(&other, &|| false).is_ok()).unwrap());
            let result = received.recv_timeout(Duration::from_secs(5));
            let while_held = loads.parses();
            drop(held);
            assert_eq!(result, Ok(true));
            assert_eq!(while_held, 1);
            let (_, _, first_revision) = first_open.join().unwrap();
            let (_, _, second_revision) = second_open.join().unwrap();
            assert!(first_revision.is_some());
            assert!(first_revision == second_revision);
            assert_eq!(loads.parses(), 2);
        });
    }

    #[test]
    fn attachment_probes_do_not_hold_the_shared_cache_lock() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("atlas.bib");
        std::fs::write(&path, "@book{atlas, title={Invented atlas}, file={atlas.pdf}}").unwrap();
        let loads = FileLoads::default();
        // The I/O scope consults cancellation during both initial and repeat
        // probes. Neither path should hold the shared cache lock at that point.
        let cancelled = || {
            assert!(loads.recent.try_lock().is_ok());
            false
        };
        for _ in 0..2 {
            let (_, _, revision) = loads.open(&path, &cancelled).unwrap();
            assert!(revision.is_none());
        }
        assert_eq!(loads.parses(), 1);
    }

    /// A permission is kept under this id, so a file has it before it is read
    /// and while it is away, however its path is written.
    #[test]
    fn a_library_has_the_id_its_reader_gives_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("atlas.bib");
        std::fs::write(&path, "@book{atlas, title={Invented atlas}}").unwrap();
        let (loaded, ..) = FileLoads::default().open(&path, &|| false).unwrap();
        assert_eq!(named_library_id(&path), loaded.library);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(named_library_id(&path), loaded.library);
    }

    /// Better BibTeX writes each file's full path in Zotero's storage; such
    /// a file is inside the library, and nothing else outside the folder is.
    #[test]
    fn a_bib_file_may_name_a_pdf_in_zoteros_storage_and_nowhere_else() {
        let root = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(root.path()).unwrap();
        let (thesis, storage) = (root.join("thesis"), root.join("Zotero/storage"));
        std::fs::create_dir_all(storage.join("ABCD2345")).unwrap();
        std::fs::create_dir_all(&thesis).unwrap();
        let stored = storage.join("ABCD2345/Invented atlas.pdf");
        let elsewhere = root.join("Invented private.pdf");
        for file in [&stored, &elsewhere] {
            std::fs::write(file, b"%PDF-1.7\n").unwrap();
        }
        let folders = vec![storage.clone()];
        let find = |location: &Path| super::within(&thesis, location, false, &|| false, || &folders);
        assert_eq!(find(&stored), Ok(Some(stored.clone())));
        assert_eq!(find(&elsewhere), Err(SourceError::AttachmentOutsideLibrary));
        // A relative path out of the folder is never matched against storage.
        assert_eq!(
            find(Path::new("../Zotero/storage/ABCD2345/Invented atlas.pdf")),
            Err(SourceError::AttachmentOutsideLibrary)
        );
        #[cfg(unix)]
        {
            let link = storage.join("ABCD2345/escape.pdf");
            std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
            assert_eq!(find(&link), Err(SourceError::AttachmentOutsideLibrary));
        }
    }

    #[test]
    fn a_watch_reads_once_more_after_a_transient_failure_before_reporting_it() {
        let mut retry = TransientRetry::default();
        // A read that ran out of time gets the same one retry as an I/O failure.
        for error in [SourceError::TimedOut, SourceError::Unavailable] {
            assert!(retry.retry(Some(error), None), "{error:?}");
            assert!(!retry.retry(Some(error), None), "{error:?} retried twice");
            assert!(!retry.retry(None, None));
        }
        // An error already on screen is not retried again; a different one is.
        assert!(!retry.retry(Some(SourceError::TimedOut), Some(SourceError::TimedOut)));
        assert!(!retry.retry(None, Some(SourceError::TimedOut)));
        assert!(retry.retry(Some(SourceError::Unavailable), Some(SourceError::TimedOut)));
        // Failures that will not pass by themselves are reported at once.
        assert!(!retry.retry(None, None));
        for error in [
            SourceError::Missing,
            SourceError::OnlineOnly,
            SourceError::PermissionDenied,
            SourceError::Unreadable,
            SourceError::TooLarge,
        ] {
            assert!(!error.is_transient());
            assert!(!retry.retry(Some(error), None), "{error:?}");
        }
    }

    #[test]
    fn each_read_failure_keeps_its_own_cause_and_only_an_online_only_file_asks_for_a_download() {
        use std::io::{Error, ErrorKind};
        assert_eq!(file_io_error(Error::from(ErrorKind::NotFound)), SourceError::Missing);
        assert_eq!(
            file_io_error(Error::from(ErrorKind::PermissionDenied)),
            SourceError::PermissionDenied
        );
        for kind in [ErrorKind::Other, ErrorKind::InvalidData, ErrorKind::UnexpectedEof] {
            assert_eq!(file_io_error(Error::from(kind)), SourceError::Unavailable);
        }
        for error in [
            SourceError::Cancelled,
            SourceError::Missing,
            SourceError::OnlineOnly,
            SourceError::PermissionDenied,
            SourceError::Unavailable,
            SourceError::TimedOut,
            SourceError::NotRegular,
            SourceError::TooLarge,
            SourceError::Unreadable,
            SourceError::Incomplete,
            SourceError::Changing,
            SourceError::WatchUnavailable,
            SourceError::InvalidData,
            SourceError::CsvTemplate,
            SourceError::UnknownFormat,
            SourceError::AttachmentOutsideLibrary,
        ] {
            let said = error.to_string();
            assert_eq!(
                said.contains("download") || said.contains("online-only"),
                error == SourceError::OnlineOnly,
                "{error:?}: {said}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_library_file_ibis_may_not_open_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|_| panic!("invented library folder"));
        let path = dir.path().join("invented.bib");
        assert!(std::fs::write(&path, "@book{invented, title={Invented}}\n").is_ok());
        assert!(std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).is_ok());
        // A superuser reads it anyway, so there is no refusal to name.
        if std::fs::File::open(&path).is_err() {
            assert_eq!(load_file(&path).err(), Some(SourceError::PermissionDenied));
        }
    }

    /// The size boundary is exact for both a load and a reload. The clock is
    /// frozen, so the result never depends on how fast this computer reads.
    #[test]
    fn exactly_sixty_four_mib_loads_and_one_more_byte_is_rejected() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("参考文献 synthetic.bib");
        let first = b"@misc{first,title={Synthetic first}}\n";
        let last = b"@misc{last,title={Synthetic last}}\n";
        let padding = MAX_LIBRARY_BYTES - (first.len() + last.len()) as u64;
        {
            let mut file = std::fs::File::create(&path).unwrap();
            file.write_all(first).unwrap();
            std::io::copy(&mut std::io::repeat(b' ').take(padding), &mut file).unwrap();
            file.write_all(last).unwrap();
        }
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 64 * 1024 * 1024);
        let load = |reload: bool| {
            let scope = io::Scope::frozen();
            if reload {
                reload_file_snapshot_with(&path, None, &scope)
            } else {
                load_file_snapshot_with(&path, || {}, &scope)
            }
            .map(|(loaded, _)| loaded)
        };
        for reload in [false, true] {
            let loaded = load(reload).unwrap();
            let keys: Vec<_> = loaded
                .snapshot
                .objects()
                .iter()
                .filter_map(|item| match &item.object {
                    LibraryObject::Record(record) => Some(record.citation_keys.first()?.value.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(keys, ["first", "last"]);
            assert!(loaded.warnings.is_empty());
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b" ")
            .unwrap();
        assert_eq!(load(false).err(), Some(SourceError::TooLarge));
        assert_eq!(load(true).err(), Some(SourceError::TooLarge));
    }

    #[test]
    fn a_folder_entry_resolves_without_a_dot_component() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("older")).unwrap();
        std::fs::write(directory.path().join("older/tides.pdf"), b"%PDF").unwrap();
        let path = attachment_path(directory.path(), Path::new("./older/tides.pdf"), false)
            .unwrap()
            .unwrap();
        assert!(
            !path.components().any(|part| part == std::path::Component::CurDir),
            "{path:?}"
        );
        assert!(!path.to_string_lossy().contains("/./") && !path.to_string_lossy().contains("\\.\\"));
        assert!(path.ends_with("older/tides.pdf"));
    }

    #[test]
    fn a_name_composed_the_other_way_still_finds_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let base = directory.path().to_path_buf();
        std::fs::write(base.join("cafe\u{301}.pdf"), b"%PDF-1.7\n").unwrap();
        let found = attachment_path(&base, Path::new("caf\u{e9}.pdf"), false).unwrap();
        assert!(found.is_some_and(|path| path.is_file()));
    }

    #[test]
    fn attachment_files_stay_inside_the_library_folder_unless_allowed() {
        let directory = tempfile::tempdir().unwrap();
        let base = directory.path().join("library");
        std::fs::create_dir_all(base.join("papers")).unwrap();
        std::fs::write(base.join("papers/atlas.pdf"), b"%PDF-1.7\n").unwrap();
        let outside = directory.path().join("outside.pdf");
        std::fs::write(&outside, b"%PDF-1.7\n").unwrap();
        let library = base.join("refs.bib");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, base.join("escape.pdf")).unwrap();
        let locations = [
            ("papers/atlas.pdf".into(), false),
            (
                base.join("papers/atlas.pdf").to_string_lossy().replace('\\', "/"),
                false,
            ),
            ("../outside.pdf".into(), true),
            (outside.to_string_lossy().replace('\\', "/"), true),
            #[cfg(unix)]
            ("escape.pdf".into(), true),
        ];
        for (location, escapes) in locations {
            std::fs::write(
                &library,
                format!("@book{{atlas, title={{Invented atlas}}, file={{{location}}}}}"),
            )
            .unwrap();
            let loaded = reload_file(&library).unwrap();
            let parent = loaded
                .snapshot
                .objects()
                .iter()
                .find(|object| matches!(object.object, LibraryObject::Record(_)))
                .unwrap();
            let key = loaded
                .snapshot
                .objects()
                .iter()
                .find(|object| matches!(object.object, LibraryObject::Attachment(_)))
                .unwrap()
                .object
                .id()
                .key
                .clone();
            let find = |allowed| {
                attachment_file(
                    &library,
                    parent.object.id(),
                    &parent.fingerprints.full,
                    &key,
                    allowed,
                    &|| false,
                )
            };
            if escapes {
                assert_eq!(find(false), Err(SourceError::AttachmentOutsideLibrary));
                assert!(find(true).unwrap().is_some());
            } else {
                assert!(find(false).unwrap().is_some());
            }
        }
    }
    #[test]
    fn manual_sources_report_live_refresh_off_without_starting_a_worker() {
        let directory = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = directory.path().join("synthetic-network.bib");
        std::fs::write(&path, "@misc{before}").unwrap_or_else(|e| panic!("{e}"));
        let (send, events) = mpsc::channel();
        let result = SourceWatch::start_with_policy(
            &path,
            None,
            None,
            move |candidate| {
                let _ = send.send(candidate);
                None
            },
            |_| false,
        ); // Event-less filesystem, regardless of native registration success.
        assert_eq!(result.err(), Some(SourceError::WatchUnavailable));
        assert!(
            matches!(events.try_recv(), Err(mpsc::TryRecvError::Disconnected)),
            "manual sources do no background work"
        );
        std::fs::write(&path, "@misc{after}").unwrap_or_else(|e| panic!("{e}"));
        let refreshed = reload_file(&path).unwrap_or_else(|e| panic!("{e}"));
        let LibraryObject::Record(record) = &refreshed.snapshot.objects()[0].object else {
            panic!("reference")
        };
        assert_eq!(record.citation_key(), Ok(Some("after")));
    }

    #[cfg(unix)]
    #[test]
    fn completed_file_observation_refuses_a_symlink_retarget_during_read() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let selected = dir.path().join("selected.bib");
        let a = dir.path().join("a.bib");
        let b = dir.path().join("b.bib");
        std::fs::write(&a, "@book{a}").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&b, "@book{b}").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&a, &selected).unwrap_or_else(|e| panic!("{e}"));
        let result = load_file_snapshot_with(
            &selected,
            || {
                std::fs::remove_file(&selected).unwrap_or_else(|e| panic!("{e}"));
                std::os::unix::fs::symlink(&b, &selected).unwrap_or_else(|e| panic!("{e}"));
            },
            &io::Scope::new(&|| false),
        );
        assert!(
            matches!(result, Err(SourceError::Changing)),
            "retargeted bytes must never acquire the other source identity"
        );
    }

    #[test]
    fn a_reload_refuses_bytes_that_differ_between_its_two_reads() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("synthetic.bib");
        std::fs::write(&path, "@misc{done}\n@misc{half, title={Half").unwrap_or_else(|e| panic!("{e}"));
        // A save still being written: the second read sees different bytes.
        let result = stable_observation_with(
            &path,
            || {
                std::fs::write(&path, "@misc{done}\n@misc{half, title={Half written}}")
                    .unwrap_or_else(|e| panic!("{e}"));
            },
            &io::Scope::new(&|| false),
        );
        assert!(matches!(result, Err(SourceError::Changing)));
        // Once it settles, the finished save loads whole.
        let settled = reload_file(&path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(settled.snapshot.objects().len(), 2);
        assert!(settled.warnings.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_replaced_by_a_fifo_after_metadata_cannot_block() {
        const CHILD: &str = "IBIS_SOURCE_FIFO_CHILD";
        if std::env::var_os(CHILD).is_none() {
            subprocess_watchdog::assert_finishes(
                "file::tests::a_file_replaced_by_a_fifo_after_metadata_cannot_block",
                CHILD,
                "nonregular replacement blocked the source loader",
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = dir.path().join("synthetic.bib");
        std::fs::write(&path, "@book{synthetic}").unwrap_or_else(|error| panic!("{error}"));
        assert!(
            std::fs::metadata(&path)
                .unwrap_or_else(|error| panic!("{error}"))
                .is_file()
        );
        std::fs::remove_file(&path).unwrap_or_else(|error| panic!("{error}"));
        nix::unistd::mkfifo(&path, nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR)
            .unwrap_or_else(|error| panic!("{error}"));
        let file = open_readonly(&path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(read_open_file(file, &|| {}), Err(SourceError::NotRegular));
    }
}

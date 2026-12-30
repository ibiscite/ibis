//! Readers: every library Ibis can read (BibTeX, CSL-JSON, RIS, CSV, a folder
//! of PDFs, Zotero on this computer, outside source adapters) turned into one
//! [`LoadedLibrary`] holding a core [`Snapshot`] and what the library declares
//! it offers.
//!
//! The [layer](https://github.com/ibiscite/ibis/blob/main/docs/architecture.md#layers)
//! above core: it uses only `ibis-core` and `ibis-os`, talks to no network but
//! Zotero's local API on `127.0.0.1`, and changes a library only through an
//! edit a person confirmed ([`bibtex_edit`]). The Rust API may change before 1.0.
//!
//! Reading BibTeX without the engine, from text a caller already holds
//! ([`load_file`] reads a file the same way):
//!
//! ```
//! use ibis_core::contract::LibraryId;
//!
//! let text = "@book{Taylor2026, title = {Synthetic signals}, year = {2026}}\n@book{Broken, title = {No end}";
//! let loaded = ibis_sources::load_text(LibraryId::digest(b"piped in"), "refs.bib", text)
//!     .map_err(|error| format!("{error:?}"))?;
//! assert_eq!(loaded.snapshot.objects().len(), 1);
//! // The damaged entry is reported, by key, rather than dropped silently.
//! assert!(loaded.damaged_keys.contains_key("Broken"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
/// Libraries an outside program reads for Ibis.
pub mod adapter;
pub mod attachments;
mod bibdesk;
mod bibtex;
/// Edits to a `.bib` file that keep every byte they do not change.
pub use bibtex::edit as bibtex_edit;
pub use bibtex::tools as bibtex_tools;
pub mod bookmarks;
mod candidates;
mod child;
mod csl_json;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod dataless;
pub mod document;
pub mod endnote;
mod exported;
mod file;
pub mod folder;
pub mod identity;
pub mod managers;
pub mod pdf;
pub mod project;
pub mod reading;
mod urls;
pub mod zotero;
/// Zotero on this computer: its local API, closed database and Better BibTeX.
pub mod zotero_local;
pub use zotero_local::closed::{disk_path, real_path};

use std::collections::{BTreeMap, HashMap};

use ibis_core::contract::{Fingerprint, ItemRef, LibraryId, LibraryKind, Record, Snapshot};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use csl_json::{RequestRecords, request_records};
pub use file::{
    FileLoads, MAX_LIBRARY_BYTES, SourceError, SourceRevision, SourceSnapshot, SourceWatch, attachment_file,
    attachment_files, attachment_files_named, attachment_locations, attachment_parents, file_kind, inspect_import,
    inspect_io, is_file, library_file_extensions, library_id, load_file, load_file_snapshot, load_shared_bib,
    load_text, named_library_id, names_a_library, openable_file, original_entry, plain_disk, plain_path, reload_file,
    reload_file_snapshot, shared_bib_id,
};

// Real bibliographies reach 100,000 entries (#1251). Memory follows file size
// more than record count: a release build loaded 200,000 small records in
// about 0.85 GiB, and a 58 MiB file of 200,000 records in about 2.6 GiB. The
// 64 MiB file cap is the real bound.
pub const MAX_LIBRARY_RECORDS: usize = 200_000;

/// The largest record any reader keeps, measured as its CSL data; a larger
/// one is skipped with a work-limit warning. One bound for every format.
pub(crate) const MAX_RECORD_BYTES: usize = 1024 * 1024;

/// Days in a month of the proleptic Gregorian calendar; months outside 1–12 have 31.
pub(crate) fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Safe source diagnostics contain a location and fixed code, never payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WarningCode {
    /// Validated newer Zotero layout; a source status, not a record problem.
    ZoteroNewerThanTested,
    CloudSyncedDirectory,
    /// Better BibTeX keeps keys this read could not get, so items without a
    /// key of their own have none rather than a guessed one.
    CitationKeysUnavailable,
    Syntax,
    /// Several records share an id, so none of them is read.
    DuplicateKey,
    /// An earlier entry of a `.bib` has this key and is the one that is read.
    RepeatedKey,
    /// Both spellings remain independently citable.
    KeyCase,
    Field,
    WorkLimit,
    InvalidAttachment,
    /// A folder library's folder holds PDFs no entry names yet.
    PdfsNotKept,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceWarning {
    pub code: WarningCode,
    pub line: Option<usize>,
    /// The repeated citation key or CSL `id`, including a case-only collision. It is the person's
    /// own data and is shown only in their library diagnostics. Display text
    /// is bounded to 256 characters plus a truncation marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The entry's citation key, or its title when no key is available. Like
    /// `key`, this is source text: a search answer never holds it, and the
    /// library list gives it to an AI app as library text, with its marks.
    /// Display labels are bounded to 256 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Why the record was skipped or needs checking, as a fixed code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<WarningCause>,
    /// The field to fix, named from the source format's vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl SourceWarning {
    pub fn at(code: WarningCode, line: Option<usize>) -> Self {
        Self {
            code,
            line,
            key: None,
            entry: None,
            cause: None,
            field: None,
        }
    }

    pub fn for_entry(mut self, label: Option<&str>) -> Self {
        self.entry = label.filter(|label| !label.trim().is_empty()).map(diagnostic_label);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_key(mut self, key: &str) -> Self {
        self.key = Some(diagnostic_label(key));
        self
    }

    /// Supply a field only after recognizing it in the format's vocabulary.
    /// Omit names the format does not define, even if they have valid syntax.
    pub fn because(mut self, cause: WarningCause, field: Option<&str>) -> Self {
        self.cause = Some(cause);
        self.field = field
            .map(str::trim)
            .filter(|name| {
                !name.is_empty()
                    && name.len() <= 64
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
            .map(str::to_ascii_lowercase);
        self
    }
}

fn diagnostic_label(label: &str) -> String {
    match label.char_indices().nth(256) {
        Some((end, _)) => format!("{}…", &label[..end]),
        None => label.into(),
    }
}

/// Why a record was skipped (the first group) or a field needs checking (the
/// second). Each has one sentence in `locales/en-US.ftl` (`cause-…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WarningCause {
    /// The entry or record never ends.
    NotClosed,
    /// A BibTeX entry has no citation key.
    NoKey,
    /// A field has no `=` or no value.
    MissingValue,
    /// A field's braces or quotes do not pair up.
    Unbalanced,
    /// Text the format does not allow, where an entry's parts belong.
    UnexpectedText,
    /// A type Ibis does not know.
    UnknownType,
    /// Repeated values or values that disagree.
    Conflicting,
    /// A CSV row with more or fewer cells than its header.
    WrongCells,
    /// A required field is empty.
    MissingField,
    /// RIS fields before any `TY` line.
    NoStart,
    /// An `@string` definition could not be read.
    StringDefinition,
    /// The entry could not be read at all.
    Unreadable,
    /// A field uses an abbreviation (`@string`) that is not defined.
    Abbreviation,
    /// A date could not be read in full.
    Date,
    /// A list of names could not be read.
    Names,
    /// A role CSL has no word for.
    Role,
    /// A link that is private or not a web address.
    Link,
    /// A cross-reference or inherited entry that is missing or loops.
    Inheritance,
    /// A chain of linked entries reached the resolver's work limit.
    InheritanceLimit,
    /// A field too large to read.
    TooLarge,
    /// An identifier (DOI, ISBN, ISSN) that is not valid.
    Identifier,
    /// A language Ibis does not recognise.
    Language,
    /// A TeX command Ibis does not understand, kept as written.
    TexCommand,
    /// A field the format does not have.
    UnknownField,
    /// A value that could not be read as its field expects.
    Value,
}

/// What a library offers, declared by the reader that loaded it. Zotero's two
/// read paths declare one list, so running and closed Zotero cannot differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SourceCapability {
    BibliographicRecords,
    NativeCitationKeys,
    ExtraCitationKeys,
    KeyAliases,
    KeyConflicts,
    /// Attachments whose text an AI app may read once the person allows it
    /// for this library.
    AttachmentText,
    /// Changes an AI app proposes and the person confirms in Ibis.
    Proposals,
    /// Each record's original entry as the file wrote it, which `entry` copies.
    OriginalEntries,
}

impl SourceCapability {
    /// Whether serving this takes the source itself, not only the records
    /// read from it, so a library handed over without its source cannot
    /// offer it.
    pub fn needs_source(self) -> bool {
        matches!(self, Self::AttachmentText | Self::Proposals | Self::OriginalEntries)
    }
    /// Records handed to the engine whole, with no source behind them.
    pub const SNAPSHOT: &'static [Self] = &[Self::BibliographicRecords];
    /// A folder's kept `.bib`: BibTeX's, except proposals, since Ibis is that
    /// file's only automatic writer.
    pub const FOLDER: &'static [Self] = &[
        Self::BibliographicRecords,
        Self::NativeCitationKeys,
        Self::AttachmentText,
        Self::OriginalEntries,
    ];
    const ZOTERO: &'static [Self] = &[
        Self::BibliographicRecords,
        Self::NativeCitationKeys,
        Self::ExtraCitationKeys,
        Self::KeyAliases,
        Self::KeyConflicts,
        Self::AttachmentText,
    ];

    /// A zotero.org library: Zotero's keys, without attachments, which
    /// zotero.org keeps online.
    pub const ZOTERO_WEB: &'static [Self] = &[
        Self::BibliographicRecords,
        Self::NativeCitationKeys,
        Self::ExtraCitationKeys,
        Self::KeyAliases,
        Self::KeyConflicts,
    ];
}

/// One immutable library plus private source ownership. Paths never serialize.
#[derive(Clone)]
pub struct LoadedLibrary {
    pub library: LibraryId,
    pub kind: LibraryKind,
    pub capabilities: &'static [SourceCapability],
    pub snapshot: Snapshot,
    pub warnings: Vec<SourceWarning>,
    /// The read stopped at a limit and left later records unread, so a key
    /// that is not found may be among them. A limit that only skipped one
    /// record or its attachments does not count.
    pub cut_short: bool,
    /// Full repeated identities with their bounded diagnostics, for lookup.
    pub duplicate_keys: BTreeMap<String, Vec<SourceWarning>>,
    /// Each skipped entry whose header names a citation key, with its warning,
    /// so a lookup can say why the key selects nothing. Warnings themselves
    /// carry no source text beyond duplicate keys; this never serializes.
    pub damaged_keys: BTreeMap<String, SourceWarning>,
    /// Later entries under a key an earlier one has. The library never shows
    /// them, but a person can add one, and then it gets a key of its own.
    pub repeats: Vec<Record>,
    /// What each `.bib` entry says in all of its fields, also those Ibis does
    /// not use, but not its key. By the key of its record's ID.
    pub entries: HashMap<String, Fingerprint>,
}
impl LoadedLibrary {
    /// A library read in full with nothing to report, such as one built in memory.
    pub fn new(
        library: LibraryId,
        kind: LibraryKind,
        capabilities: &'static [SourceCapability],
        snapshot: Snapshot,
    ) -> Self {
        Self {
            library,
            kind,
            capabilities,
            snapshot,
            warnings: vec![],
            cut_short: false,
            duplicate_keys: BTreeMap::new(),
            damaged_keys: BTreeMap::new(),
            repeats: vec![],
            entries: HashMap::new(),
        }
    }
}
impl std::fmt::Debug for LoadedLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedLibrary")
            .field("library", &self.library)
            .field("objects", &self.snapshot.objects().len())
            .field("warnings", &self.warnings)
            .finish_non_exhaustive()
    }
}
#[derive(Default)]
struct ParsedLibrary {
    records: Vec<Record>,
    reused: Vec<usize>,
    warnings: Vec<SourceWarning>,
    attachments: Vec<(ItemRef, String, Option<usize>)>,
    collections: Vec<ibis_core::contract::Collection>,
    /// Records after a limit were left unread: `LoadedLibrary::cut_short`.
    cut_short: bool,
    duplicate_keys: BTreeMap<String, Vec<SourceWarning>>,
    /// `LoadedLibrary::damaged_keys`.
    damaged_keys: BTreeMap<String, SourceWarning>,
    /// `LoadedLibrary::repeats`, and what their file fields name.
    repeats: Vec<Record>,
    repeat_files: Vec<(ItemRef, String, Option<usize>)>,
    /// `LoadedLibrary::entries`.
    entries: HashMap<String, Fingerprint>,
}

impl ParsedLibrary {
    /// Warn that an entry was skipped, remembering the key its header names.
    fn skip(&mut self, key: Option<&str>, warning: SourceWarning) {
        self.skip_keys(key, warning);
    }
    fn skip_keys<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>, warning: SourceWarning) {
        // A header without its comma can run on; real keys are short.
        for key in keys.into_iter().filter(|key| key.len() <= 1024) {
            self.damaged_keys
                .entry(key.to_owned())
                .or_insert_with(|| warning.clone());
        }
        self.warnings.push(warning);
    }
    fn push_record(&mut self, record: Record, previous: Option<&Snapshot>) {
        if let Some(position) = previous.and_then(|snapshot| snapshot.matching_record(&record)) {
            self.reused.push(position);
        } else {
            self.records.push(record);
        }
    }
}

#[cfg(test)]
mod shared_library_tests;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../ibis-engine/tests/support/zotero_app.rs"]
mod zotero_app;
pub mod zotero_source;
pub mod zotero_web;

#[cfg(any(target_os = "macos", feature = "documents"))]
fn xml_character(reference: &quick_xml::events::BytesRef<'_>) -> Option<char> {
    if reference.is_char_ref() {
        return reference.resolve_char_ref().ok().flatten();
    }
    let name = std::str::from_utf8(reference.as_bytes()).ok()?;
    quick_xml::escape::resolve_xml_entity(name)?.chars().next()
}

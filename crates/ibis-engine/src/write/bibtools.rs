//! `.bib` tools a person runs on their own file: check it, and fix, replace,
//! merge or extract with the change shown first ([`ChangeSet`]), made only
//! when its `confirm` comes back, and undone byte for byte.
//!
//! Every in-place change keeps each `@comment`, `@string` and `@preamble`
//! block, so BibDesk and JabRef groups survive, and refuses to write a file
//! the reader could not read back.

pub(super) mod merge;
pub use super::files::RenamedFile;
pub use super::saved::FreePdf;
use super::{KeyStyle, Proposals, WriteError, WriteProblem, bib, files, saved, undo};
use crate::chosen::Chosen;
use crate::request::{BibRequest, EntryFields, PersonName};
use crate::{Cancellation, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::{ChangePresentation, ChangeSet, EntryChange, EntryChangeKind, FieldChange};
use ibis_core::contract::write::Claim;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, LibraryObject};
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use ibis_sources::bibtex_tools::{self as tools, Finding, FindingCode};
use merge::Text;
pub use merge::{LineKind, MergeLine, MergeReview, OnlyYours, TextChange, TextLine};
pub(crate) use merge::{ReviewNote, field_name};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The longest regular expression `replace` compiles, in bytes of its program.
const MAX_PATTERN: usize = 1 << 20;
/// References added in one write.
const MAX_ADDED: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum BibResult {
    /// What `check` found; empty when nothing.
    Checked { findings: Vec<Finding> },
    /// The change, not yet made. Send `changes.confirm` as `apply` to make it.
    Preview(BibChange),
    /// The change, made. `undo` restores the earlier bytes while the file is
    /// as the change left it.
    Applied(BibChange),
    /// A merge that stopped halfway is ended, and these files are as they were.
    Kept { files: Vec<String> },
    Undone {
        /// PDFs the change saved, from the file's folder. They stay there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pdfs: Vec<String>,
        /// What became of each entry. Empty when the change is taken back whole.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        claims: Vec<Claim>,
    },
    /// Nothing was written, and why.
    Refused {
        refusal: WriteProblem,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// A fresh preview with the defaults when a merge input changed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refreshed: Option<Box<BibChange>>,
        /// The choice that could not be made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        take: Option<String>,
        /// A key with more than one owner.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// A further choice needed for a date or a link.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        also_take: Option<String>,
        /// For a damaged file, the line where the first entry that cannot be read starts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<usize>,
        /// The files that are in the way.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        /// PDFs saved for the change, from the file's folder. They stay there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pdfs: Vec<String>,
    },
}

impl BibResult {
    pub(crate) fn outcome(&self, request: &BibRequest) -> Option<super::WriteOutcome> {
        use super::{WriteOutcome, WriteStatus, WriteTarget};
        let operation = match request {
            BibRequest::Check { .. } | BibRequest::Keep { .. } => return None,
            BibRequest::Undo { token, .. } => token,
            BibRequest::Fix { apply, .. }
            | BibRequest::Replace { apply, .. }
            | BibRequest::Add { apply, .. }
            | BibRequest::Merge { apply, .. }
            | BibRequest::Extract { apply, .. } => apply.as_ref()?,
        };
        let (status, undo) = match self {
            Self::Checked { .. } | Self::Preview(_) | Self::Kept { .. } => return None,
            Self::Applied(change) => (
                WriteStatus::Committed,
                change.undo.as_ref().map(|token| token.as_str().to_owned()),
            ),
            Self::Undone { claims, .. } if Claim::none_back(claims) => (WriteStatus::Refused, None),
            Self::Undone { .. } => (WriteStatus::Undone, None),
            Self::Refused { .. } => (WriteStatus::Refused, None),
        };
        Some(WriteOutcome {
            operation: operation.as_str().into(),
            target: WriteTarget::Bibtex,
            status,
            effect: None,
            undo,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibChange {
    pub changes: ChangeSet,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<Fingerprint>,
    /// Each key renamed, and the named manuscripts that cite it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renamed: Vec<RenamedKey>,
    /// Keys left as they were because a group in a `@comment` lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// Entries a merge left out as works already in the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicates: Vec<Duplicate>,
    /// Groups kept apart because a partial description fits incompatible works.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub separate: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<MergeReview>,
    /// Keys the manuscript cites that the file has no entry for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Entries of the file read from that cannot be read, so were left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<Skipped>,
    /// Attached files renamed with the change, and named back by its undo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<RenamedFile>,
    /// Free PDFs the change saves and attaches. Its undo leaves them there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_pdfs: Vec<FreePdf>,
    /// Keys whose free PDF could not be downloaded, so were left as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_saved: Vec<String>,
}

impl BibChange {
    /// It is in the file, so it is told as done.
    fn made(mut self, undo: Option<Fingerprint>) -> BibResult {
        if !self.changes.entries.is_empty() {
            self.changes.summary = summary(&self.changes.entries, false, true);
        }
        self.undo = undo;
        BibResult::Applied(self)
    }
    pub fn changes_text(&self) -> bool {
        self.review
            .as_ref()
            .and_then(|review| review.text.as_ref())
            .is_some_and(|text| text.taken)
    }

    pub fn has_changes(&self) -> bool {
        !self.changes.diff.is_empty() || self.changes_text()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Skipped {
    /// The file name.
    pub file: String,
    /// The line where the entry starts.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RenamedKey {
    pub key: String,
    pub new_key: String,
    /// The works that share this key in a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<Clash>,
    /// An entry already pointing to this missing key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referenced_by: Option<String>,
    /// Texts that cite the old key, with line numbers for a merge.
    pub cited_in: Vec<String>,
    #[serde(default)]
    pub citations: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Clash {
    pub ours: String,
    pub theirs: String,
    pub ours_at: String,
    pub theirs_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Duplicate {
    /// The entry's key in the other file.
    pub key: String,
    /// The entry already in the file for the same work.
    pub existing: String,
    /// Places to cite the existing key instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited_in: Vec<String>,
}

fn clash_label(label: tools::Label) -> String {
    let mut parts = vec![label.text];
    for (name, value) in label.details {
        let id = match name.as_str() {
            "volume" => Some("locator-short-volume"),
            "number" | "issue" => Some("locator-short-issue"),
            "pages" => Some("preview-pages"),
            _ => None,
        };
        let word = id.and_then(|id| crate::catalogue::text(id, None, &[])).unwrap_or(name);
        parts.push(format!("{word} {value}"));
    }
    parts.retain(|part| !part.is_empty());
    parts.join(", ")
}

/// What a change would write, and what to say about it.
#[derive(Default)]
struct Plan {
    /// THEIRS followed by each checked manuscript, in request order.
    inputs: Vec<(PathBuf, Fingerprint)>,
    after: String,
    renamed: Vec<RenamedKey>,
    kept: Vec<String>,
    duplicates: Vec<Duplicate>,
    separate: Vec<Vec<String>>,
    review: Option<MergeReview>,
    texts: Vec<Text>,
    missing: Vec<String>,
    skipped: Vec<Skipped>,
    files: Vec<RenamedFile>,
    free_pdfs: Vec<FreePdf>,
    /// The text before `free_pdfs` were attached.
    without_pdfs: String,
    /// Only additions or field edits, with the existing keys in their order.
    entries: Option<(&'static str, &'static str)>,
    /// `renamed` names keys of entries already in the file.
    in_place: bool,
}

fn bad_input() -> EngineError {
    EngineError::new(ErrorCode::BadInput)
}

fn absolute(path: &Path) -> Result<PathBuf, EngineError> {
    std::path::absolute(path)
        .map(|path| ibis_sources::disk_path(&path))
        .map_err(|_| bad_input())
}

fn bib_path(path: &Path) -> Result<PathBuf, EngineError> {
    let path = absolute(path)?;
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
        return Err(bad_input());
    }
    Ok(path)
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "references.bib".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Names exactly this change to this file.
pub(crate) fn confirm(path: &Path, before: &str, after: &str) -> Fingerprint {
    bib::token(path, before, after)
}

/// An entry's title as people read it, without BibTeX's protective braces.
fn title(entry: &ibis_sources::bibtex_edit::Entry<'_>) -> Option<String> {
    entry
        .fields()
        .find(|(name, _)| name.eq_ignore_ascii_case("title"))
        .map(|(_, value)| {
            value
                .chars()
                .filter(|c| !matches!(c, '{' | '}' | '"'))
                .collect::<String>()
        })
        .map(|title| title.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|title| !title.is_empty())
}

/// The change from `before` to `after`, entry by entry and as a diff.
pub(crate) fn change_set(
    file: &str,
    before: &str,
    after: &str,
    renamed: &[RenamedKey],
    confirm: Fingerprint,
) -> ChangeSet {
    let mut entries = Vec::new();
    // An addition also goes into a file with damaged entries.
    if let (Ok(old), Ok(new)) = (BibFile::for_adding(before), BibFile::for_adding(after)) {
        // Entries under one key: each is compared with the one that has its text, or else the first left.
        let mut index = BTreeMap::<String, Vec<usize>>::new();
        for (at, entry) in old.entries().iter().enumerate() {
            index.entry(entry.key.to_lowercase()).or_default().push(at);
        }
        let original = |key: &str| {
            renamed
                .iter()
                .find(|renamed| renamed.new_key == key)
                .map_or(key, |renamed| renamed.key.as_str())
                .to_lowercase()
        };
        let matched: Vec<Option<usize>> = new
            .entries()
            .iter()
            .map(|entry| {
                let left = index.get_mut(&original(&entry.key)).filter(|left| !left.is_empty())?;
                let same = left.iter().position(|at| old.entries()[*at].text() == entry.text());
                Some(left.remove(same.unwrap_or(0)))
            })
            .collect();
        // The most entries that kept their order stay; the rest moved.
        let stayed = in_order(&matched.iter().flatten().copied().collect::<Vec<_>>());
        for (entry, found) in new.entries().iter().zip(&matched) {
            let Some(at) = *found else {
                // One that only got its key was in the file before, unread.
                let keyless = entry.rekeyed(entry.text(), "");
                let was = [&keyless, &keyless.replacen("{,", "{", 1)];
                if was.into_iter().any(|text| before.contains(text.as_str())) {
                    entries.push(EntryChange::new(
                        EntryChangeKind::Changed,
                        entry.key.clone(),
                        None,
                        title(entry),
                        Vec::new(),
                    ));
                    continue;
                }
                entries.push(EntryChange::new(
                    EntryChangeKind::Added,
                    entry.key.clone(),
                    None,
                    title(entry),
                    entry
                        .fields()
                        .map(|(name, value)| FieldChange::new(name.to_owned(), None, Some(value.to_owned())))
                        .collect(),
                ));
                continue;
            };
            let previous = &old.entries()[at];
            let moved = !stayed.contains(&at);
            let fields = field_changes(previous, entry);
            let rekeyed = previous.key != entry.key;
            let change = if !fields.is_empty() || rekeyed || previous.text() != entry.text() {
                EntryChangeKind::Changed
            } else if moved {
                EntryChangeKind::Moved
            } else {
                continue;
            };
            entries.push(EntryChange::new(
                change,
                previous.key.clone(),
                rekeyed.then(|| entry.key.clone()),
                title(entry),
                fields,
            ));
        }
        let found: BTreeSet<usize> = matched.into_iter().flatten().collect();
        for (at, entry) in old.entries().iter().enumerate() {
            if !found.contains(&at) {
                entries.push(EntryChange::new(
                    EntryChangeKind::Removed,
                    entry.key.clone(),
                    None,
                    title(entry),
                    Vec::new(),
                ));
            }
        }
    }
    let diff = ibis_core::diff::unified(file, before, after);
    let count = entries.len().max(usize::from(!diff.is_empty()));
    ChangeSet {
        presentation: ChangePresentation::for_file(entries.len(), !diff.is_empty()),
        file: file.to_owned(),
        summary: summary(&entries, diff.is_empty(), false),
        apply: crate::catalogue::counted("bib-change-apply", &[], &[("count", count)]).unwrap_or_default(),
        destructive: entries.iter().any(|entry| entry.change == EntryChangeKind::Removed),
        entries,
        diff,
        confirm,
    }
}

/// The longest run of `indices` that keeps increasing, as a set.
fn in_order(indices: &[usize]) -> BTreeSet<usize> {
    // Patience sorting: each pile's top, and where each index came from.
    let mut tops: Vec<usize> = Vec::new();
    let mut from: Vec<Option<usize>> = vec![None; indices.len()];
    for (at, &index) in indices.iter().enumerate() {
        let pile = tops.partition_point(|&top| indices[top] < index);
        from[at] = pile.checked_sub(1).map(|below| tops[below]);
        if pile == tops.len() {
            tops.push(at);
        } else {
            tops[pile] = at;
        }
    }
    let mut kept = BTreeSet::new();
    let mut at = tops.last().copied();
    while let Some(here) = at {
        kept.insert(indices[here]);
        at = from[here];
    }
    kept
}

pub(super) fn field_changes(
    before: &ibis_sources::bibtex_edit::Entry<'_>,
    after: &ibis_sources::bibtex_edit::Entry<'_>,
) -> Vec<FieldChange> {
    let old: BTreeMap<&str, &str> = before.fields().collect();
    let new: BTreeMap<&str, &str> = after.fields().collect();
    let mut changes: Vec<FieldChange> = after
        .fields()
        .filter(|(name, value)| old.get(name) != Some(value))
        .map(|(name, value)| {
            FieldChange::new(
                name.to_owned(),
                old.get(name).map(|value| (*value).to_owned()),
                Some(value.to_owned()),
            )
        })
        .collect();
    changes.extend(
        before
            .fields()
            .filter(|(name, _)| !new.contains_key(name))
            .map(|(name, value)| FieldChange::new(name.to_owned(), Some(value.to_owned()), None)),
    );
    changes
}

/// What a change does to a file, or once it is `made`, what it did.
fn summary(entries: &[EntryChange], same: bool, made: bool) -> String {
    let parts: Vec<String> = [
        (EntryChangeKind::Changed, "bib-change-to-change", "bib-change-changed"),
        (EntryChangeKind::Added, "bib-change-to-add", "bib-change-added"),
        (EntryChangeKind::Removed, "bib-change-to-remove", "bib-change-removed"),
        (EntryChangeKind::Moved, "bib-change-to-move", "bib-change-moved"),
    ]
    .into_iter()
    .filter_map(|(kind, before, after)| {
        let id = if made { after } else { before };
        let count = entries.iter().filter(|entry| entry.change == kind).count();
        (count > 0).then(|| crate::catalogue::counted(id, &[], &[("count", count)]))?
    })
    .collect();
    let id = match (same, parts.is_empty()) {
        (true, _) => "bib-change-none",
        (false, true) => "bib-change-outside",
        (false, false) => return parts.join(", "),
    };
    crate::catalogue::text(id, None, &[]).unwrap_or_default()
}

/// Read raw bytes for `check`, which reports what is wrong with them.
fn read_bytes(path: &Path) -> Result<Vec<u8>, EngineError> {
    if std::fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        return Err(EngineError::because(
            ErrorCode::NotFound,
            ibis_core::contract::ErrorReason::MissingFile,
        ));
    }
    let path = path.to_path_buf();
    ibis_sources::inspect_io(move || {
        let metadata = std::fs::metadata(&path).ok()?;
        (metadata.is_file() && metadata.len() <= ibis_sources::MAX_LIBRARY_BYTES)
            .then(|| std::fs::read(&path).ok())
            .flatten()
    })
    .flatten()
    .ok_or_else(|| EngineError::new(ErrorCode::SourceUnavailable))
}

/// Each record's key and fields, as the reader reads the file.
fn records(path: &Path) -> Result<Vec<(String, CitableFields)>, EngineError> {
    let loaded = ibis_sources::load_file(path).map_err(|_| EngineError::new(ErrorCode::SourceUnavailable))?;
    Ok(keyed(&loaded))
}

fn keyed(loaded: &ibis_sources::LoadedLibrary) -> Vec<(String, CitableFields)> {
    loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|object| {
            let LibraryObject::Record(record) = &object.object else {
                return None;
            };
            let key = record.citation_key().ok().flatten()?.to_owned();
            Some((key, CitableFields::new(record.csl.to_map())))
        })
        .collect()
}

/// Everything wrong with the `.bib` file that holds `bytes`.
fn findings(path: &Path, bytes: &[u8]) -> Vec<Finding> {
    let mut findings = tools::check(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        findings.extend(key_findings(path, text));
    }
    findings
}

fn key_findings(path: &Path, text: &str) -> Vec<Finding> {
    let Ok(loaded) = ibis_sources::load_text(ibis_sources::library_id(path), "library.bib", text) else {
        return Vec::new();
    };
    let Some(style) = KeyStyle::majority(loaded.snapshot.objects()) else {
        return Vec::new();
    };
    let mut keyed = keyed(&loaded);
    keyed.retain(|(_, fields)| KeyStyle::applies(fields));
    let all = keyed.len();
    keyed.retain(|(key, fields)| !style.matches(fields, key));
    // The commonest pattern is only the file's own when most keys follow it.
    if keyed.len() * 2 >= all {
        return Vec::new();
    }
    keyed
        .into_iter()
        .map(|(key, fields)| Finding {
            code: FindingCode::KeyPattern,
            line: None,
            with: vec![style.key(&fields, |_| false)],
            key: Some(key),
            field: None,
        })
        .collect()
}

type Renames = (Vec<(String, String)>, Vec<String>);

/// New keys for every entry that does not follow `style`, never one a group
/// lists or another entry has now: a manuscript citing the old key would then
/// cite another work. Also returns the keys kept because a group or an
/// indirect link names them.
fn renames(path: &Path, file: &BibFile<'_>, style: KeyStyle) -> Result<Renames, EngineError> {
    let records: BTreeMap<String, CitableFields> = records(path)?.into_iter().collect();
    let protected = tools::protected_keys(file);
    let mut taken: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for entry in file.entries() {
        taken.entry(entry.key.to_lowercase()).or_default().insert(&entry.key);
    }
    let mut entries: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in file.entries() {
        *entries.entry(&entry.key).or_default() += 1;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut pending = Vec::new();
    for entry in file.entries() {
        // Nothing tells which of them a citation means, so a new key could change it.
        if entries[entry.key.as_str()] > 1 {
            if !kept.contains(&entry.key) {
                kept.push(entry.key.clone());
            }
            continue;
        }
        match records.get(&entry.key) {
            Some(fields) if KeyStyle::applies(fields) && !style.matches(fields, &entry.key) => {
                if protected(&entry.key) {
                    kept.push(entry.key.clone());
                } else {
                    pending.push((entry.key.clone(), fields));
                }
            }
            _ => {}
        }
    }
    let mut renames = Vec::new();
    let mut given = BTreeSet::new();
    for (key, fields) in pending {
        let old = key.to_lowercase();
        let new = style.key(fields, |candidate| {
            let lower = candidate.to_lowercase();
            given.contains(&lower)
                || taken
                    .get(&lower)
                    .is_some_and(|keys| keys.iter().any(|other| *other != key))
                || (lower != old && !file.key_unused(candidate))
                || protected(candidate)
        });
        given.insert(new.to_lowercase());
        if new != key {
            renames.push((key, new));
        }
    }
    Ok((renames, kept))
}

/// `edits` made to the entries they name, each key after any rename. A value
/// is written in braces; in a list of names, a name whose value is unchanged
/// keeps how the file writes it. Keys the file lacks, or has twice, are
/// returned, and their edits left out. An entry that no longer says what the
/// edit was made for belongs to another change of the file: nothing is edited.
fn set_fields(
    path: &Path,
    file: &BibFile<'_>,
    edits: &[EntryFields],
    renamed: &BTreeMap<&str, &str>,
) -> Result<Result<(String, Vec<String>), WriteError>, EngineError> {
    let loaded = ibis_sources::load_text(ibis_sources::library_id(path), "reference.bib", file.text()).ok();
    let said = |key: &str| loaded.as_ref()?.entries.get(&format!("record:{key}"));
    // Each entry's names as the reader reads them, to tell which change.
    let now: BTreeMap<String, Map<String, Value>> = loaded
        .iter()
        .flat_map(|loaded| loaded.snapshot.objects())
        .filter_map(|object| match &object.object {
            LibraryObject::Record(record) => {
                Some((record.citation_key().ok().flatten()?.to_owned(), record.csl.to_map()))
            }
            _ => None,
        })
        .collect();
    let mut replaced = FieldEdits::new();
    let mut missing = Vec::new();
    for edit in edits {
        let key = renamed.get(edit.key.as_str()).copied().unwrap_or(&edit.key);
        if edit.said.is_some() && edit.said.as_ref() != said(key) {
            return Ok(Err(WriteProblem::Changed.into()));
        }
        let Ok(entry) = file.entry(key) else {
            missing.push(key.to_owned());
            continue;
        };
        let index = file
            .entries()
            .iter()
            .position(|each| std::ptr::eq(each, entry))
            .ok_or_else(bad_input)?;
        let changes = replaced.entry(index).or_default();
        for (field, value) in [("doi", &edit.doi), ("isbn", &edit.isbn), ("url", &edit.url)] {
            if let Some(value) = value {
                changes.push((field, Some(braced(value)?)));
            }
        }
        for (field, names) in [("author", &edit.author), ("editor", &edit.editor)] {
            let Some(names) = names else { continue };
            let before: Vec<PersonName> = now
                .get(key)
                .and_then(|csl| csl.get(field))
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
            let written = match entry.literal(field) {
                Some(Ok(inner)) => tools::name_parts(inner),
                _ => Vec::new(),
            };
            let same = written.len() == names.len() && before.len() == names.len();
            let names = names
                .iter()
                .enumerate()
                .map(|(index, name)| match same && before[index] == *name {
                    true => Ok(written[index].to_owned()),
                    false => bib_name(name),
                })
                .collect::<Result<Vec<_>, _>>()?;
            changes.push((field, Some(braced(&names.join(" and "))?)));
        }
    }
    Ok(Ok((with_fields(file, replaced), missing)))
}

type FieldEdits<'a> = BTreeMap<usize, Vec<(&'a str, Option<String>)>>;

fn with_fields(file: &BibFile<'_>, replaced: FieldEdits<'_>) -> String {
    let replaced: Vec<(usize, String)> = replaced
        .into_iter()
        .map(|(index, changes)| (index, file.entries()[index].edited_text(&changes)))
        .collect();
    file.with_entries(&replaced)
}

/// A value in braces, refused when its own braces do not pair.
fn braced(text: &str) -> Result<String, EngineError> {
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1).ok_or_else(bad_input)?,
            _ => {}
        }
    }
    (depth == 0).then(|| format!("{{{text}}}")).ok_or_else(bad_input)
}

/// One CSL-JSON name as BibTeX writes it: `von Family, Jr, Given`, or an
/// organisation in braces.
fn bib_name(name: &PersonName) -> Result<String, EngineError> {
    fn part(part: &Option<String>) -> Option<&str> {
        part.as_deref().map(str::trim).filter(|part| !part.is_empty())
    }
    if let Some(literal) = part(&name.literal) {
        return Ok(format!("{{{literal}}}"));
    }
    let family = [&name.dropping_particle, &name.non_dropping_particle, &name.family]
        .into_iter()
        .filter_map(part)
        .collect::<Vec<_>>()
        .join(" ");
    if family.is_empty() {
        return Err(bad_input());
    }
    Ok([Some(family.as_str()), part(&name.suffix), part(&name.given)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", "))
}

fn refused(error: WriteError) -> BibResult {
    BibResult::Refused {
        refusal: error.kind(),
        message: None,
        refreshed: None,
        take: None,
        key: None,
        also_take: None,
        line: None,
        files: error.files().to_vec(),
        pdfs: error.pdfs().to_vec(),
    }
}

/// Refuse to change `text`, naming the line of its first entry that cannot be read.
fn refused_in(text: &str, error: WriteError) -> BibResult {
    BibResult::Refused {
        refusal: error.kind(),
        message: None,
        refreshed: None,
        take: None,
        key: None,
        also_take: None,
        line: (error.kind() == WriteProblem::Damaged)
            .then(|| {
                error
                    .line
                    .map(|n| n.get() as usize)
                    .or_else(|| tools::malformed_lines(text).first().copied())
            })
            .flatten(),
        files: error.files().to_vec(),
        pdfs: error.pdfs().to_vec(),
    }
}

/// A file only read from, without the entries that cannot be read, each named
/// in `skipped`. Its other entries are still read as the reader reads them.
fn readable<'t>(path: &Path, text: &'t str, skipped: &mut Vec<Skipped>) -> std::borrow::Cow<'t, str> {
    let (kept, lines) = tools::readable(text);
    skipped.extend(lines.into_iter().map(|line| Skipped { file: name(path), line }));
    kept
}

impl Engine {
    /// The bytes of the `.bib` a request names, and where they were read.
    pub(crate) fn asked_bib(&self, path: &Path, cancel: &Cancellation) -> Result<(PathBuf, Vec<u8>), EngineError> {
        cancel.check()?;
        let (path, chosen) = self.asked(path)?;
        let path = bib_path(&path)?;
        let bytes = if chosen {
            read_bytes(&path)?
        } else {
            let stop = cancel.clone();
            ibis_sources::document::read(
                &path,
                ibis_sources::MAX_LIBRARY_BYTES,
                std::sync::Arc::new(move || stop.is_cancelled()),
            )
            .map_err(|why| match why {
                ibis_sources::document::Refusal::Missing => {
                    EngineError::because(ErrorCode::NotFound, ibis_core::contract::ErrorReason::MissingFile)
                }
                _ => EngineError::new(ErrorCode::SourceUnavailable),
            })?
        };
        cancel.check()?;
        Ok((path, bytes))
    }

    /// Check the two input byte strings without parsing or opening the library.
    pub(crate) fn merge_unchanged(path: &Path, other: &Path, expected: &Fingerprint) -> bool {
        let (Ok(before), Ok(text)) = (bib::read(path), bib::read(other)) else {
            return false;
        };
        let input = (other.to_owned(), Fingerprint::of_bytes(text.as_bytes()));
        merge::with_inputs(confirm(path, &before, ""), &[input]) == *expected
    }

    /// Ask the same copier for just this addition. Reservations and relinking
    /// precede omissions, so this also shows what an unticked row would add.
    pub(crate) fn addition_details(
        path: &Path,
        other: &Path,
        expected: &Fingerprint,
        id: usize,
    ) -> Option<Vec<String>> {
        let before = bib::read(path).ok()?;
        let text = bib::read(other).ok()?;
        let input = (other.to_owned(), Fingerprint::of_bytes(text.as_bytes()));
        if merge::with_inputs(confirm(path, &before, ""), &[input]) != *expected {
            return None;
        }
        let source = readable(other, &text, &mut Vec::new());
        let into = BibFile::read(&before).ok()?;
        let theirs = BibFile::read(&source).ok()?;
        let merged = tools::merge(&into, &theirs, path.parent().zip(other.parent()), |all| {
            all.added
                .iter()
                .enumerate()
                .filter(|(index, _)| index + 1 != id)
                .map(|(_, entry)| entry.key.clone())
                .collect()
        })
        .ok()?;
        let added = merged.text.strip_prefix(&before)?.trim();
        let file = BibFile::read(added).ok()?;
        let [entry] = file.entries() else { return None };
        let mut details = Vec::new();
        for (name, value) in entry.fields() {
            details.push(merge::words(
                "home-merge-field",
                &[
                    ("name", &merge::field_name(name)),
                    ("value", tools::inner(value).unwrap_or(value)),
                ],
            ));
        }
        let definitions = added.strip_suffix(entry.text())?.trim();
        if !definitions.is_empty() {
            details.push(merge::words("home-merge-definitions", &[]));
            details.extend(definitions.lines().map(str::to_owned));
        }
        if details.is_empty() {
            details.push(entry.text().to_owned())
        }
        Some(details)
    }

    /// Bind line ids from the two-file review to one more input. The plan
    /// checks this again before it interprets any of those ids.
    pub(crate) fn with_merge_document(
        &self,
        revision: Fingerprint,
        path: &Path,
        cancel: &Cancellation,
    ) -> Result<Fingerprint, EngineError> {
        let path = std::path::absolute(path).map_err(|_| bad_input())?;
        let text = self.manuscript_citations(&path, cancel)?;
        Ok(merge::with_inputs(revision, &[(path, text.fingerprint)]))
    }

    /// One receipt, whether returned alone or as part of a merge.
    pub(crate) fn undo_bib_file(
        &self,
        path: &Path,
        token: &Fingerprint,
        cancel: &Cancellation,
    ) -> Result<undo::Undone, WriteError> {
        undo::undo(&self.project_store()?, path, token, cancel)
    }

    /// Answer one [`BibRequest`].
    pub fn bib(&self, request: &BibRequest, cancel: &Cancellation) -> Result<BibResult, EngineError> {
        let mut result = self.bib_request(request, cancel)?;
        if let BibRequest::Merge {
            path, other, documents, ..
        } = request
            && let BibResult::Refused {
                refusal: WriteProblem::Changed,
                refreshed,
                ..
            } = &mut result
            && let Ok(BibResult::Preview(change)) = self.bib_request(
                &BibRequest::Merge {
                    path: path.clone(),
                    other: other.clone(),
                    documents: documents.clone(),
                    take: vec![],
                    leave: vec![],
                    change_text: false,
                    revision: None,
                    apply: None,
                },
                cancel,
            )
        {
            *refreshed = Some(Box::new(change));
        }
        // Never name an Undo that the next command can't find.
        if let BibResult::Applied(change) = &mut result
            && let Some(id) = &change.undo
            && self.project_store().is_ok_and(|store| !store.logbook().undo_lasts(id))
        {
            change.undo = None;
        }
        Ok(result)
    }

    fn bib_request(&self, request: &BibRequest, cancel: &Cancellation) -> Result<BibResult, EngineError> {
        cancel.check()?;
        if let Ok(store) = self.project_store() {
            store.settle();
        }
        match request {
            BibRequest::Check { path } => {
                let (path, bytes) = self.asked_bib(path, cancel)?;
                Ok(BibResult::Checked {
                    findings: findings(&path, &bytes),
                })
            }
            BibRequest::Undo { path, token } => {
                let path = std::path::absolute(path).map_err(|_| bad_input())?;
                if ibis_core::contract::TextKind::of(&path).is_none() {
                    bib_path(&path)?;
                }
                Ok(match self.undo_bib_file(&path, token, cancel) {
                    Ok(undo::Undone { pdfs, claims }) => BibResult::Undone { pdfs, claims },
                    Err(error) => refused(error),
                })
            }
            BibRequest::Keep { path } => {
                let path = std::path::absolute(path).map_err(|_| bad_input())?;
                Ok(
                    match self.project_store().and_then(|store| undo::let_go(&store, &path)) {
                        Ok(files) => BibResult::Kept {
                            files: files.iter().map(|path| super::place(path)).collect(),
                        },
                        Err(error) => refused(error),
                    },
                )
            }
            BibRequest::Extract {
                path,
                document,
                to,
                apply,
            } => {
                let path = bib_path(path)?;
                let to = bib_path(to)?;
                // The cited entries alone must never take the library's place.
                if crate::service::same_file(&path, &to) {
                    return Err(bad_input());
                }
                let text = match bib::read(&path) {
                    Ok(text) => text,
                    Err(error) => return Ok(refused(error)),
                };
                let mut skipped = Vec::new();
                let source = readable(&path, &text, &mut skipped);
                let file = match BibFile::read(&source) {
                    Ok(file) => file,
                    Err(problem) => return Ok(refused_in(&text, bib::problem(problem))),
                };
                let document = absolute(document)?;
                let cited = self.manuscript_citations(&document, cancel)?;
                let mut seen = BTreeSet::new();
                let keys: Vec<_> = cited
                    .places
                    .into_iter()
                    .filter_map(|(key, _)| seen.insert(key.clone()).then_some(key))
                    .collect();
                let (after, missing) = match tools::extract(&file, &keys) {
                    Ok(extracted) => extracted,
                    Err(problem) => return Ok(refused_in(&text, bib::problem(problem))),
                };
                let exists = to.exists();
                let before = if exists {
                    match bib::read(&to) {
                        Ok(before) => before,
                        Err(error) => return Ok(refused(error)),
                    }
                } else {
                    String::new()
                };
                let plan = Plan {
                    entries: Some(("extract", "home-local-save")),
                    inputs: vec![
                        (path, Fingerprint::of_bytes(text.as_bytes())),
                        (document, cited.fingerprint),
                    ],
                    after,
                    missing,
                    skipped,
                    ..Plan::default()
                };
                self.finish(&to, &before, plan, apply.as_ref(), !exists, cancel)
            }
            BibRequest::Fix { path, apply, .. }
            | BibRequest::Replace { path, apply, .. }
            | BibRequest::Merge { path, apply, .. }
            | BibRequest::Add { path, apply, .. } => {
                let path = bib_path(path)?;
                let before = match bib::read(&path) {
                    Ok(text) => text,
                    Err(error) => return Ok(refused(error)),
                };
                let plan = match self.plan(&path, &before, request, cancel)? {
                    Ok(plan) => plan,
                    Err(result) => return Ok(result),
                };
                if plan.after != before
                    && (BibFile::read(&plan.after).is_err() || !tools::keeps_directives(&before, &plan.after))
                {
                    return Ok(refused(WriteProblem::Damaged.into()));
                }
                self.finish(&path, &before, plan, apply.as_ref(), false, cancel)
            }
        }
    }

    fn plan(
        &self,
        path: &Path,
        before: &str,
        request: &BibRequest,
        cancel: &Cancellation,
    ) -> Result<Result<Plan, BibResult>, EngineError> {
        let keyed = match request {
            BibRequest::Fix {
                missing_keys: true,
                keys,
                ..
            } => {
                if keys.is_some() {
                    return Err(bad_input());
                }
                Some(self.keys_given(path, before)?)
            }
            _ => None,
        };
        // An entry without a key can't be read, so the rest starts from the file that has them.
        let before = keyed.as_deref().unwrap_or(before);
        let refuse = |error| Ok(Err(refused_in(before, error)));
        let read = |text: &str| {
            let file = BibFile::read(text).map_err(bib::problem)?;
            if matches!(request, BibRequest::Fix { keys: Some(_), .. } | BibRequest::Add { .. }) {
                bib::check_links(&file)?;
            }
            Ok(())
        };
        if let Err(error) = read(before) {
            return refuse(error);
        }
        let mut plan = Plan {
            after: before.to_owned(),
            ..Plan::default()
        };
        // Each step reads what the last one wrote; every step keeps that readable.
        let step = |text: &str, change: &dyn Fn(&BibFile<'_>) -> String| {
            BibFile::read(text).map(|file| change(&file)).map_err(bib::problem)
        };
        match request {
            BibRequest::Fix {
                keys,
                documents,
                journals,
                capitals,
                sort,
                set,
                files,
                pdfs,
                ..
            } => {
                // Files are matched to entries by key, so keys stay as they are.
                if ((*files || *pdfs) && keys.is_some()) || (*files && *pdfs) {
                    return Err(bad_input());
                }
                if !files && !pdfs {
                    let action = if keys.is_some() {
                        "rekey"
                    } else if *sort {
                        "sort"
                    } else {
                        "fix-entries"
                    };
                    plan.entries = Some((action, "home-review-changes"));
                }
                if let Some(pattern) = keys {
                    let file = BibFile::read(before).map_err(|_| bad_input())?;
                    let (renames, mut kept) = renames(path, &file, *pattern)?;
                    let (after, more_kept) = tools::rekey(&file, &renames);
                    for key in more_kept {
                        if !kept.contains(&key) {
                            kept.push(key);
                        }
                    }
                    plan.after = after;
                    plan.kept = kept;
                    plan.in_place = true;
                    let mut cited: Vec<(String, Vec<String>)> = Vec::new();
                    for document in documents {
                        let document = absolute(document)?;
                        cited.push((name(&document), self.manuscript_keys(&document, cancel)?));
                    }
                    plan.renamed = renames
                        .into_iter()
                        .filter(|(old, _)| !plan.kept.contains(old))
                        .map(|(key, new_key)| RenamedKey {
                            citations: 0,
                            clash: None,
                            referenced_by: None,
                            cited_in: cited
                                .iter()
                                .filter(|(_, keys)| keys.contains(&key))
                                .map(|(document, _)| document.clone())
                                .collect(),
                            key,
                            new_key,
                        })
                        .collect();
                }
                if !set.is_empty() {
                    let file = match BibFile::read(&plan.after) {
                        Ok(file) => file,
                        Err(problem) => return refuse(bib::problem(problem)),
                    };
                    let renamed: BTreeMap<&str, &str> = plan
                        .renamed
                        .iter()
                        .map(|rename| (rename.key.as_str(), rename.new_key.as_str()))
                        .collect();
                    (plan.after, plan.missing) = match set_fields(path, &file, set, &renamed)? {
                        Ok(edited) => edited,
                        Err(error) => return refuse(error),
                    };
                }
                for (wanted, change) in [
                    (*journals, tools::normalize_journals as fn(&BibFile<'_>) -> String),
                    (*capitals, tools::protect_capitals),
                    (*sort, tools::sorted),
                ] {
                    if wanted {
                        plan.after = match step(&plan.after, &change) {
                            Ok(after) => after,
                            Err(error) => return refuse(error),
                        };
                    }
                }
                if *files {
                    (plan.after, plan.files) = files::plan(path, &plan.after);
                }
                if *pdfs {
                    let wanted = saved::wanted(path, &plan.after);
                    let ready = crate::online::unpaywall_ready(self, cancel)?;
                    let dois = wanted.iter().map(|(_, doi)| doi.clone()).collect();
                    let checks = crate::online::open_access_checks(self, ready, dois, cancel)?;
                    let found = wanted
                        .into_iter()
                        .zip(checks)
                        .filter_map(|((key, _), check)| Some((key, check.open_access?)))
                        .collect();
                    plan.without_pdfs.clone_from(&plan.after);
                    (plan.after, plan.free_pdfs) = saved::plan(path, &plan.after, &found);
                }
            }
            BibRequest::Replace {
                find, replace, fields, ..
            } => {
                plan.entries = Some(("replace-fields", "home-review-changes"));
                let pattern = regex::RegexBuilder::new(find)
                    .size_limit(MAX_PATTERN)
                    .build()
                    .map_err(|_| bad_input())?;
                let fields: Vec<String> = fields.iter().map(|field| field.to_lowercase()).collect();
                let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
                let replaced = step(&plan.after, &|file| {
                    tools::map_fields(file, &fields, |_, value| {
                        let new = pattern.replace_all(value, replace.as_str());
                        (new != value).then(|| new.into_owned())
                    })
                });
                plan.after = match replaced {
                    Ok(after) => after,
                    Err(error) => return refuse(error),
                };
                if read(&plan.after).is_err() {
                    return refuse(WriteError::about("replace"));
                }
            }
            BibRequest::Merge { .. } => return merge::plan(self, path, before, request, cancel),
            BibRequest::Add { entries, .. } => {
                let Ok(file) = BibFile::read(before) else {
                    return refuse(WriteProblem::Damaged.into());
                };
                if entries.is_empty() || entries.len() > MAX_ADDED {
                    return Err(bad_input());
                }
                let mut seen = BTreeSet::new();
                let mut texts = Vec::new();
                for cited in entries {
                    cancel.check()?;
                    let key = cited.key.trim();
                    if key.is_empty() || !seen.insert(key.to_lowercase()) {
                        return Err(bad_input());
                    }
                    if !file.key_unused(key) {
                        return refuse(WriteProblem::KeyTaken.into());
                    }
                    let record = self.library_record(&cited.item)?;
                    if record.parent_missing {
                        return refuse(WriteProblem::WouldChange.into());
                    }
                    texts.push(match bib::entry(&file, key, &record.csl.to_map()) {
                        Ok(text) => text,
                        Err(error) => return refuse(error),
                    });
                }
                let keys: Vec<_> = entries.iter().map(|cited| cited.key.trim()).collect();
                plan.after = match bib::appended(&file, &texts.join("\n\n"), &keys) {
                    Ok(after) => after,
                    Err(error) => return refuse(error),
                };
                plan.entries = Some(("add-missing", "home-add-reference"));
            }
            BibRequest::Check { .. }
            | BibRequest::Undo { .. }
            | BibRequest::Keep { .. }
            | BibRequest::Extract { .. } => {
                return Err(bad_input());
            }
        }
        Ok(Ok(plan))
    }

    /// `text` with a key for each entry that has none: in the pattern the file
    /// uses, and never one that another reference has, here or in an open library.
    fn keys_given(&self, path: &Path, text: &str) -> Result<String, EngineError> {
        let load = |text: &str| {
            ibis_sources::load_text(
                ibis_core::contract::LibraryId::digest(path.as_os_str().as_encoded_bytes()),
                "library.bib",
                text,
            )
            .map_err(|_| bad_input())
        };
        let mut taken: BTreeSet<String> = BTreeSet::new();
        if let Ok(snapshot) = self.snapshot() {
            let records = snapshot.objects().iter().filter_map(|object| object.object.as_record());
            taken.extend(records.flat_map(|record| record.lookup_keys().map(str::to_lowercase).collect::<Vec<_>>()));
        }
        let style = KeyStyle::infer(load(text)?.snapshot.objects());
        // Under names nobody writes, the entries can be read, and keys made from them.
        let stand_in = |index: usize| format!("ibis-keyless-{index}");
        let named = tools::with_keys(text, stand_in);
        let fields: BTreeMap<String, CitableFields> = keyed(&load(&named)?).into_iter().collect();
        let file = BibFile::read(&named);
        if let Ok(file) = &file {
            bib::check_links(file)?;
        }
        Ok(tools::with_keys(text, |index| {
            let empty = CitableFields::new(Default::default());
            let fields = fields.get(&stand_in(index)).unwrap_or(&empty);
            let key = style.key(fields, |key| {
                taken.contains(&key.to_lowercase()) || file.as_ref().is_ok_and(|file| !file.key_unused(key))
            });
            taken.insert(key.to_lowercase());
            key
        }))
    }

    /// Show the change, or make it when `apply` names exactly this change.
    fn finish(
        &self,
        path: &Path,
        before: &str,
        plan: Plan,
        apply: Option<&Fingerprint>,
        create: bool,
        cancel: &Cancellation,
    ) -> Result<BibResult, EngineError> {
        let confirm = if create {
            // An absent file is a different revision from an empty file.
            Fingerprint::of_bytes(confirm(path, before, &plan.after).as_str().as_bytes())
        } else {
            confirm(path, before, &plan.after)
        };
        let confirm = merge::with_inputs(confirm, &plan.inputs);
        let confirm = plan.texts.iter().fold(confirm, |token, edit| {
            bib::token(&edit.path, token.as_str(), &edit.after)
        });
        // A merge's renamed keys are new entries, not renames of old ones.
        let renamed: &[RenamedKey] = if plan.in_place { &plan.renamed } else { &[] };
        // The person sees the whole place; the diff names the file alone.
        let mut changes = ChangeSet {
            file: super::place(path),
            ..change_set(&name(path), before, &plan.after, renamed, confirm.clone())
        };
        if plan
            .review
            .as_ref()
            .is_some_and(|review| !review.lines.is_empty() || review.text.is_some())
        {
            changes.presentation = ChangePresentation::Batch;
        }
        if changes.diff.is_empty() && !plan.texts.is_empty() {
            changes.summary = crate::catalogue::text("bib-merge-text-only", None, &[]).unwrap_or_default();
            changes.apply = crate::catalogue::text("bib-merge-change-text", None, &[]).unwrap_or_default();
        } else if changes.diff.is_empty() && plan.review.as_ref().is_some_and(|r| !r.lines.is_empty()) {
            changes.summary = crate::catalogue::text("bib-change-differences", None, &[]).unwrap_or_default();
        }
        let mut change = BibChange {
            changes,
            undo: None,
            renamed: plan.renamed,
            kept: plan.kept,
            duplicates: plan.duplicates,
            separate: plan.separate,
            review: plan.review,
            missing: plan.missing,
            skipped: plan.skipped,
            files: plan.files,
            free_pdfs: plan.free_pdfs,
            not_saved: Vec::new(),
        };
        let Some(apply) = apply else {
            return Ok(BibResult::Preview(change));
        };
        if *apply != confirm {
            return Ok(refused(WriteProblem::Changed.into()));
        }
        if before == plan.after && !create && plan.texts.is_empty() {
            return Ok(BibResult::Preview(change));
        }
        if plan.entries.is_none() && !plan.inputs.is_empty() {
            let merged = merge::Merged {
                after: plan.after,
                texts: plan.texts,
                inputs: plan.inputs,
            };
            let written = self
                .project_store()
                .and_then(|store| merge::write(&store, path, before, merged, cancel));
            return Ok(written.map_or_else(refused, |undo| change.made(Some(undo))));
        }
        if let Some(action) = plan.entries {
            let written = self.project_store().and_then(|store| {
                use crate::logbook::{self, Document, Relied};
                let target = if create {
                    bib::new_target(path)?
                } else {
                    bib::target(Chosen::saved(path))?
                };
                let mut step = logbook::bib::step(&target.resolved, (!create).then_some(before), &plan.after)?;
                if let [(source, list), (draft, text)] = plan.inputs.as_slice() {
                    step.relies = vec![
                        Relied {
                            document: Document::Bib { path: source.clone() },
                            spot: String::new(),
                            print: Some(list.clone()),
                        },
                        Relied {
                            document: Document::Text { path: draft.clone() },
                            spot: String::new(),
                            print: Some(text.clone()),
                        },
                    ];
                }
                let mut change = bib::plan(action, vec![step])?;
                if !plan.inputs.is_empty() {
                    change.undo = logbook::Undo::Copy;
                }
                let plan = change;
                let store = store.lock()?;
                if create {
                    bib::create_plan(&store, &target.resolved, plan, || {
                        super::cancelled(cancel)?;
                        if bib::new_target(path)? != target {
                            return Err(WriteProblem::LinkMoved.into());
                        }
                        Ok(())
                    })
                } else {
                    bib::publish(&store, &target, before, plan, cancel, || Ok(()))
                }
            });
            return Ok(written.map_or_else(refused, |undo| change.made(Some(undo))));
        }
        let mut after = plan.after;
        let alongside = if !change.free_pdfs.is_empty() {
            let downloaded = self.download_free_pdfs(path, &change.free_pdfs, cancel)?;
            change.not_saved = change
                .free_pdfs
                .iter()
                .filter(|pdf| !downloaded.iter().any(|(saved, _)| saved.key == pdf.key))
                .map(|pdf| pdf.key.clone())
                .collect();
            if downloaded.is_empty() {
                return Ok(refused(WriteProblem::NotDownloaded.into()));
            }
            if !change.not_saved.is_empty() {
                let file = BibFile::read(&plan.without_pdfs).map_err(|_| bad_input())?;
                let saved: Vec<FreePdf> = downloaded.iter().map(|(pdf, _)| pdf.clone()).collect();
                after = saved::attach(&file, &saved::places(&saved));
                change.free_pdfs = saved;
            }
            Alongside::Saved(downloaded)
        } else {
            Alongside::Renamed(&change.files)
        };
        let written = self
            .project_store()
            .and_then(|store| write(&store, path, before, &after, alongside, cancel));
        match written {
            Ok(undo) => Ok(change.made(undo)),
            Err(error) => Ok(refused(error)),
        }
    }
}

impl Engine {
    /// Each free PDF downloaded beside `bib`; one that cannot be is left out.
    fn download_free_pdfs(
        &self,
        bib: &Path,
        pdfs: &[FreePdf],
        cancel: &Cancellation,
    ) -> Result<Vec<(FreePdf, tempfile::NamedTempFile)>, EngineError> {
        let http = self.online_http(cancel)?;
        let base = files::folder(bib).ok_or_else(bad_input)?;
        let mut downloaded = Vec::new();
        for pdf in pdfs {
            cancel.check()?;
            if let Ok(file) = crate::online::download_pdf(&http, &pdf.url, &base, cancel) {
                downloaded.push((pdf.clone(), file));
            }
        }
        Ok(downloaded)
    }
}

/// Keys a change adds or files it moves or saves with the library.
enum Alongside<'a> {
    Renamed(&'a [RenamedFile]),
    Saved(Vec<(FreePdf, tempfile::NamedTempFile)>),
}

/// Write `after` in place of `before`, or create the file, with what goes
/// `alongside`. None where nothing could tell which file Undo would delete.
fn write(
    store: &Proposals,
    path: &Path,
    before: &str,
    after: &str,
    alongside: Alongside<'_>,
    cancel: &Cancellation,
) -> Result<Option<Fingerprint>, WriteError> {
    let target = bib::target(Chosen::saved(path))?;
    // Before the lock: reading many PDFs must not hold up another save.
    match alongside {
        Alongside::Renamed(renamed) if !renamed.is_empty() => {
            let names = files::noted(path, renamed.to_vec(), cancel)?;
            let step = crate::logbook::bib::step(&target.resolved, Some(before), after)?;
            let mut change = bib::plan(("rename-pdfs", "home-review-changes"), vec![step])?;
            change.renamed = names;
            return bib::publish(&store.lock()?, &target, before, change, cancel, || Ok(())).map(Some);
        }
        Alongside::Renamed(_) => {}
        Alongside::Saved(downloaded) => {
            let copies = downloaded
                .into_iter()
                .map(|(pdf, file)| {
                    let bytes = std::fs::read(file.path()).map_err(|_| WriteProblem::NotWritten)?;
                    Ok((pdf.to, Fingerprint::of_bytes(&bytes), Some(bytes)))
                })
                .collect::<Result<Vec<_>, WriteError>>()?;
            let steps = saved::steps(&target, before, after, copies)?;
            let change = bib::plan(("save-pdfs", "home-attach-pdf"), steps)?;
            return bib::publish(&store.lock()?, &target, before, change, cancel, || Ok(())).map(Some);
        }
    }
    bib::save(
        &store.lock()?,
        &target,
        before,
        after,
        ("tidy", "home-review-changes"),
        cancel,
        || Ok(()),
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "@comment{jabref-meta: grouping:\n1 StaticGroup:Lamps\\;0\\;vale2024\\;;\n}\n\n\
        @article{vale2024,\n  title = {Paper lanterns and DNA},\n  author = {Vale, Mira},\n  journal = {Invented Studies},\n  year = 2024,\n}\n\n\
        @article{fen2023,\n  title = {Bridges},\n  author = {Fen, Tavi},\n  journal = {Invented Studies},\n  year = 2023,\n}\n";

    /// A Mac's temporary folder is itself behind a link, and callers name the real place.
    fn real(dir: &tempfile::TempDir) -> PathBuf {
        ibis_sources::real_path(dir.path()).unwrap_or_else(|error| panic!("{error}"))
    }

    fn engine(dir: &Path) -> Engine {
        Engine::new()
            .unwrap_or_else(|error| panic!("{error:?}"))
            .with_online_settings(dir.join("settings.json"))
            .with_documents_in_process()
    }

    fn change(result: BibResult) -> BibChange {
        match result {
            BibResult::Preview(change) | BibResult::Applied(change) => change,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn review_shows_the_whole_file_change_in_one_place() {
        let before = "@book{old, title={Lanterns}, year=2021}\n";
        let review = |after: &str, renamed: &[RenamedKey]| {
            change_set(
                "refs.bib",
                before,
                after,
                renamed,
                confirm(Path::new("refs.bib"), before, after),
            )
        };
        assert_eq!(review(before, &[]).presentation, ChangePresentation::Unchanged);
        let outside = review(&format!("% A note\n{before}"), &[]);
        assert_eq!(outside.presentation, ChangePresentation::Diff);
        assert!(outside.diff.contains("+% A note"));

        let renamed = RenamedKey {
            key: "old".into(),
            new_key: "new".into(),
            citations: 0,
            clash: None,
            referenced_by: None,
            cited_in: vec![],
        };
        let single = review("@book{new, title={Lamps}, author={Fen}}\n", &[renamed]);
        assert_eq!(single.presentation, ChangePresentation::Inline);
        assert!(!single.destructive);
        assert_eq!(single.entries[0].display_key, "old → new");
        let comparisons: Vec<_> = single.entries[0]
            .fields
            .iter()
            .map(|field| field.comparison.as_str())
            .collect();
        assert_eq!(comparisons, ["{Lanterns} → {Lamps}", "+ {Fen}", "− 2021"]);

        let batch = review("@book{second, title={Wicks}}\n", &[]);
        assert_eq!(batch.presentation, ChangePresentation::Batch);
        assert!(batch.destructive);
        assert_eq!(batch.entries[0].change, EntryChangeKind::Added);
        assert_eq!(batch.entries[1].change, EntryChangeKind::Removed);
        assert_eq!(batch.file, "refs.bib");
    }

    #[test]
    fn suggested_dois_and_names_change_only_what_differs_and_undo_exactly() {
        const NAMED: &str = "@article{vale2024,\n  title = {Paper lanterns},\n  author = {M{\\\"u}ller, J. and Vale, M. and {Lantern Society}},\n  doi = {https://doi.org/10.5555/LANTERNS},\n  year = 2024,\n}\n\n\
            @article{fen2023,\n  title = {Bridges},\n  author = {Fen, Tavi},\n  year = 2023\n}\n";
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = real(&dir).join("refs.bib");
        std::fs::write(&path, NAMED).unwrap_or_else(|error| panic!("{error}"));
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        let name = |family: &str, given: Option<&str>| PersonName {
            family: Some(family.into()),
            given: given.map(Into::into),
            ..PersonName::default()
        };
        let set = vec![
            EntryFields {
                key: "vale2024".into(),
                doi: Some("10.5555/LANTERNS".into()),
                author: Some(vec![
                    name("Müller", Some("J.")),
                    name("Vale", Some("Mira")),
                    PersonName {
                        literal: Some("Lantern Society".into()),
                        ..PersonName::default()
                    },
                ]),
                ..EntryFields::default()
            },
            EntryFields {
                key: "fen2023".into(),
                doi: Some("10.5555/bridges".into()),
                ..EntryFields::default()
            },
            EntryFields {
                key: "ghost2020".into(),
                doi: Some("10.5555/ghost".into()),
                ..EntryFields::default()
            },
        ];
        let fix = |set: Vec<EntryFields>, apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: false,
            files: false,
            pdfs: false,
            missing_keys: false,
            set,
            apply,
        };
        let preview = change(
            engine
                .bib(&fix(set.clone(), None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let diff = &preview.changes.diff;
        assert!(
            diff.contains("+  author = {M{\\\"u}ller, J. and Vale, Mira and {Lantern Society}},\n"),
            "{diff}"
        );
        assert!(diff.contains("+  doi = {10.5555/LANTERNS},\n"), "{diff}");
        assert!(diff.contains("+  year = 2023,\n+  doi = {10.5555/bridges}\n"), "{diff}");
        assert_eq!(preview.missing, ["ghost2020"]);

        let applied = change(
            engine
                .bib(&fix(set.clone(), Some(preview.changes.confirm.clone())), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let undo = applied.undo.unwrap_or_else(|| panic!("no undo"));
        let written = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{error}"));
        assert!(written.contains("Vale, Mira"));
        engine
            .bib(
                &BibRequest::Undo {
                    path: path.clone(),
                    token: undo,
                },
                &cancel,
            )
            .unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), NAMED);

        // Braces that do not pair would break the file.
        let broken = vec![EntryFields {
            key: "fen2023".into(),
            doi: Some("10.5555/{bridges".into()),
            ..EntryFields::default()
        }];
        assert!(engine.bib(&fix(broken, None), &cancel).is_err());
    }

    #[test]
    fn a_renaming_that_breaks_off_leaves_every_link_whole_and_replaces_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = real(&dir);
        let path = folder.join("refs.bib");
        let store = Proposals::beside(&folder.join("settings.json"));
        let _ = store.lock().unwrap();
        let entry = |name: &str| format!("@book{{lee2026,\n  title = {{Atlas}},\n  file = {{{name}}},\n}}\n");
        let (old, new) = (folder.join("scan.pdf"), folder.join("Lee.pdf"));
        let notes = || usize::from(store.logbook().is_open());
        let start = || {
            let _ = std::fs::remove_file(&new);
            std::fs::write(&old, "atlas").unwrap();
            std::fs::write(&path, entry("scan.pdf")).unwrap();
        };
        let crash = |written: bool| {
            start();
            let renamed = RenamedFile {
                key: "lee2026".into(),
                from: "scan.pdf".into(),
                to: "Lee.pdf".into(),
            };
            let step = crate::logbook::bib::step(&path, Some(&entry("scan.pdf")), &entry("Lee.pdf")).unwrap();
            let mut change = bib::plan(("rename-pdfs", "home-review-changes"), vec![step]).unwrap();
            change.renamed = files::noted(&path, vec![renamed], &Cancellation::default()).unwrap();
            let book = store.logbook();
            let id = book.begin(change).unwrap();
            book.start(&id, 0).unwrap();
            std::fs::rename(&old, &new).unwrap();
            if written {
                std::fs::write(&path, entry("Lee.pdf")).unwrap();
            }
        };

        // Before the library was written, the file gets its old name back.
        crash(false);
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (true, false, 0));
        // After it, the file keeps its new one, also when the disk lost that.
        crash(true);
        std::fs::rename(&new, &old).unwrap();
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (false, true, 0));
        // Another reference now needs the old name as well. Restoring
        // that link must leave the original entry and both PDFs intact.
        crash(true);
        let other = entry("scan.pdf").replace("lee2026", "vale2024");
        let both = entry("Lee.pdf") + &other;
        std::fs::write(&path, &both).unwrap();
        store.settle();
        assert_eq!(std::fs::read(&old).unwrap(), b"atlas");
        assert_eq!(std::fs::read(&new).unwrap(), b"atlas");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), both);
        assert_eq!(notes(), 0);
        // One that names the new name keeps it, and the first gets a copy.
        crash(false);
        let other = entry("Lee.pdf").replace("lee2026", "vale2024");
        std::fs::write(&path, entry("scan.pdf") + &other).unwrap();
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (true, true, 0));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "atlas");
        // While the library can't be read, nothing moves.
        crash(false);
        let away = folder.join("away.bib");
        std::fs::rename(&path, &away).unwrap();
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (false, true, 1));
        std::fs::rename(&away, &path).unwrap();
        // Nor while the file is away, and never a file that is not the one noted.
        std::fs::rename(&new, &away).unwrap();
        for found in [false, true] {
            if found {
                std::fs::write(&new, "another atlas").unwrap();
            }
            store.settle();
            assert_eq!((old.exists(), new.exists(), notes()), (false, found, 1));
        }
        std::fs::rename(&away, &new).unwrap();
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (true, false, 0));
        // A library that names neither any more has nothing to put right.
        crash(false);
        std::fs::write(&path, entry("other.pdf")).unwrap();
        store.settle();
        assert_eq!((old.exists(), new.exists(), notes()), (false, true, 0));
    }

    #[test]
    fn attached_files_take_their_references_names_never_replacing_one_and_undo_names_them_back() {
        const LINKED: &str = "@article{lee2026,\n  title = {An Invented Atlas},\n  author = {Lee, Ana},\n  year = 2026,\n  file = {:papers/scan_001.pdf:PDF},\n}\n\n\
            @article{vale2024,\n  title = {Lanterns},\n  author = {Vale, Mira},\n  year = 2024,\n  file = {papers/shared.pdf},\n}\n\n\
            @article{fen2023,\n  title = {Bridges},\n  author = {Fen, Tavi},\n  year = 2023,\n  file = {papers/shared.pdf},\n}\n\n\
            @article{ora2025,\n  title = {Gone},\n  author = {Ora, Lin},\n  year = 2025,\n  file = {papers/missing.pdf},\n}\n\n\
            @article{kai2021,\n  title = {Already},\n  author = {Kai, Rho},\n  year = 2021,\n  file = {Kai 2021 - Already.pdf},\n}\n";
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = real(&dir).join("refs.bib");
        let papers = dir.path().join("papers");
        std::fs::create_dir(&papers).unwrap_or_else(|error| panic!("{error}"));
        for (name, bytes) in [
            ("papers/scan_001.pdf", "atlas"),
            ("papers/shared.pdf", "shared"),
            ("papers/Lee 2026 - An Invented Atlas.pdf", "someone else's"),
            ("Kai 2021 - Already.pdf", "already"),
            ("refs.bib", LINKED),
        ] {
            std::fs::write(dir.path().join(name), bytes).unwrap_or_else(|error| panic!("{error}"));
        }
        // One reference names a shared file from the library's folder, the other in full.
        let full = std::fs::read_to_string(&path).unwrap().replacen(
            "file = {papers/shared.pdf}",
            &format!(
                "file = {{{}}}",
                papers.join("shared.pdf").display().to_string().replace('\\', "/")
            ),
            1,
        );
        let second = |written: &str| {
            let (first, last) = LINKED.rsplit_once("file = {papers/shared.pdf}").unwrap();
            format!("{first}{written}{last}")
        };
        let bibdesk = "bdsk-file-1 = {YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoXxARcGFwZXJzL3NoYXJlZC5wZGYICxgAAAAAAAABAQAAAAAAAAADAAAAAAAAAAAAAAAAAAAALA==}";
        let many = format!("file = {{{}papers/shared.pdf}}", "none.pdf;".repeat(256));
        let parts = "file = \"papers/\" # \"shared.pdf\"";
        for (name, text, renamed) in [
            ("full.bib", full, 1),
            ("dotted.bib", second("file = {./papers/shared.pdf}"), 1),
            ("bibdesk.bib", second(bibdesk), 1),
            // Which files it names can't all be told, so none is renamed.
            ("many.bib", second(&many), 0),
            ("parts.bib", second(parts), 0),
        ] {
            let path = path.with_file_name(name);
            std::fs::write(&path, &text).unwrap();
            let named: Vec<_> = files::plan(&path, &text).1.into_iter().map(|file| file.key).collect();
            assert_eq!(named, ["lee2026"][..renamed], "{name}");
        }
        #[cfg(unix)]
        {
            std::fs::create_dir(papers.join("sub")).unwrap();
            std::os::unix::fs::symlink(papers.join("sub"), dir.path().join("alias")).unwrap();
            let named = files::plan(&path, &second("file = {alias/../shared.pdf}")).1;
            assert_eq!(named.len(), 1, "{named:?}");
        }
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        let fix = |keys, apply| BibRequest::Fix {
            path: path.clone(),
            keys,
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: false,
            files: true,
            pdfs: false,
            missing_keys: false,
            set: Vec::new(),
            apply,
        };
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).ok();
        let preview = change(
            engine
                .bib(&fix(None, None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(
            preview.files,
            [RenamedFile {
                key: "lee2026".into(),
                from: "papers/scan_001.pdf".into(),
                to: "papers/Lee 2026 - An Invented Atlas 2.pdf".into(),
            }]
        );
        assert!(
            preview
                .changes
                .diff
                .contains("+  file = {:papers/Lee 2026 - An Invented Atlas 2.pdf:PDF},\n"),
            "{}",
            preview.changes.diff
        );
        assert_eq!(read("papers/scan_001.pdf").as_deref(), Some("atlas"));
        assert!(engine.bib(&fix(Some(KeyStyle::AuthorYear), None), &cancel).is_err());

        let applied = change(
            engine
                .bib(&fix(None, Some(preview.changes.confirm.clone())), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(read("papers/scan_001.pdf"), None);
        assert_eq!(
            read("papers/Lee 2026 - An Invented Atlas 2.pdf").as_deref(),
            Some("atlas")
        );
        assert_eq!(
            read("papers/Lee 2026 - An Invented Atlas.pdf").as_deref(),
            Some("someone else's")
        );
        assert_eq!(read("papers/shared.pdf").as_deref(), Some("shared"));

        // Another paper took the name meanwhile, as long as the first. It is not Ibis's to move.
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: applied.undo.unwrap_or_else(|| panic!("no undo")),
        };
        let renamed = dir.path().join("papers/Lee 2026 - An Invented Atlas 2.pdf");
        let written = std::fs::metadata(&renamed).unwrap().modified().unwrap();
        std::fs::write(&renamed, "other").unwrap();
        std::fs::File::options()
            .append(true)
            .open(&renamed)
            .unwrap()
            .set_modified(written)
            .unwrap();
        let library = read("refs.bib");
        match engine.bib(&undo, &cancel) {
            Ok(BibResult::Refused { refusal, files, .. }) => {
                assert_eq!(refusal, WriteProblem::FilesReplaced);
                assert_eq!(files, ["Lee 2026 - An Invented Atlas 2.pdf"]);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(read("refs.bib"), library);
        assert_eq!(read("papers/scan_001.pdf"), None);
        assert_eq!(std::fs::read_to_string(&renamed).unwrap(), "other");

        // The same paper put back, by a sync service say, is the one.
        std::fs::write(&renamed, "atlas").unwrap();
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { .. })));
        assert_eq!(read("refs.bib").as_deref(), Some(LINKED));
        assert_eq!(read("papers/scan_001.pdf").as_deref(), Some("atlas"));
        assert_eq!(read("papers/Lee 2026 - An Invented Atlas 2.pdf"), None);
    }

    #[test]
    fn several_changes_are_undone_one_after_another() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let dir = real(&dir);
        let path = dir.join("refs.bib");
        let entry = |file: &str| format!("@article{{lee2026,\n  title = {{Atlas}},\n  file = {{{file}}},\n}}\n");
        let texts = [
            entry("scan.pdf"),
            format!("% first\n{}", entry("scan.pdf")),
            format!("% first\n{}", entry("Atlas.pdf")),
            format!("% first\n{}", entry("Atlas.pdf;free.pdf")),
            format!("% first, fourth\n{}", entry("Atlas.pdf;free.pdf")),
            format!("% first, fourth, last\n{}", entry("Atlas.pdf;free.pdf")),
        ];
        std::fs::write(&path, &texts[0]).unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(dir.join("scan.pdf"), "atlas").unwrap_or_else(|error| panic!("{error}"));
        let free = tempfile::NamedTempFile::new_in(&dir).unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(free.path(), "free").unwrap_or_else(|error| panic!("{error}"));
        let renamed = [RenamedFile {
            key: "lee2026".into(),
            from: "scan.pdf".into(),
            to: "Atlas.pdf".into(),
        }];
        let saved = FreePdf {
            key: "lee2026".into(),
            url: String::new(),
            to: "free.pdf".into(),
            version: None,
            license: None,
        };
        let store = Proposals::beside(&dir.join("settings.json"));
        let cancel = Cancellation::default();
        let alongside = [
            Alongside::Renamed(&[]),
            Alongside::Renamed(&renamed),
            Alongside::Saved(vec![(saved, free)]),
            Alongside::Renamed(&[]),
            Alongside::Renamed(&[]),
        ];
        let undos: Vec<_> = texts
            .windows(2)
            .zip(alongside)
            .map(|(pair, alongside)| {
                write(&store, &path, &pair[0], &pair[1], alongside, &cancel)
                    .unwrap_or_else(|error| panic!("{error:?}"))
                    .expect("a replacement has a backup")
            })
            .collect();
        for (at, undo) in undos.iter().enumerate().rev() {
            // An earlier change waits for the later one to be undone.
            if let Some(earlier) = at.checked_sub(1) {
                assert!(undo::undo(&store, &path, &undos[earlier], &cancel).is_err());
            }
            let left = undo::undo(&store, &path, undo, &cancel).unwrap_or_else(|error| panic!("{at}: {error:?}"));
            assert_eq!(left.pdfs, if at == 2 { vec!["free.pdf"] } else { vec![] });
            assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), texts[at]);
            assert!(dir.join("free.pdf").exists());
            assert_eq!(dir.join("Atlas.pdf").exists(), at > 1);
            assert_eq!(dir.join("scan.pdf").exists(), at <= 1);
            assert!(undo::undo(&store, &path, undo, &cancel).is_err());
        }
    }

    #[test]
    fn line_ids_select_a_field_and_a_colon_key_independently() {
        let dir = tempfile::tempdir().unwrap();
        let path = real(&dir).join("ours.bib");
        let other = real(&dir).join("theirs.bib");
        std::fs::write(&path, "@article{x,doi={10.5555/x}}").unwrap();
        std::fs::write(
            &other,
            "@article{x,doi={10.5555/x},note={Suggested}}\n@book{x:note,title={Mist}}",
        )
        .unwrap();
        let engine = engine(dir.path());
        let ask = |leave: Vec<usize>, revision: Option<Fingerprint>| {
            let request = serde_json::from_value::<BibRequest>(serde_json::json!({
                "action":"merge","path":path,"other":other,"leave":leave,"revision":revision
            }))
            .unwrap();
            change(engine.bib(&request, &Cancellation::default()).unwrap())
        };
        let review = ask(vec![], None).review.unwrap();
        let [field, book] = review.lines.as_slice() else {
            panic!("two choices")
        };
        assert_eq!(field.choice, book.choice);
        assert_ne!(field.id, book.id);
        let just_book = ask(vec![field.id], Some(review.revision.clone())).changes.diff;
        assert!(just_book.contains("Mist") && !just_book.contains("Suggested"));
        let just_note = ask(vec![book.id], Some(review.revision)).changes.diff;
        assert!(just_note.contains("Suggested") && !just_note.contains("Mist"));
    }

    #[test]
    fn entries_without_a_key_get_one_nothing_else_has_and_undo_takes_it_back() {
        let dir = crate::test_support::scratch().unwrap();
        let path = ibis_sources::real_path(dir.path()).unwrap().join("refs.bib");
        let text = "@book{vale2024,title={Harbour lanterns},author={Vale, Ada},year={2024}}\n\
                    @book{fen2023,title={Cloud ladders},author={Fen, Mira},year={2023},crossref={vale2024a}}\n\n\
                    @article{, title={Quiet orchards}, author={Vale, Bo}, year={2024}}\n\
                    @article{\n  title = {Tide songs},\n  author = {Moss, Lee},\n  year = 2020\n}\n\
                    @comment{kept, title={As it was}}\n";
        std::fs::write(&path, text).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(dir.path().join("settings.json"));
        // Another open library has the next key already.
        let other = dir.path().join("other.bib");
        std::fs::write(
            &other,
            "@book{moss2020,title={Another},author={Moss, Kai},year={2020}}\n",
        )
        .unwrap();
        engine.open_file(&other, &Cancellation::default()).unwrap();
        let fix = |apply| {
            let request = BibRequest::Fix {
                path: path.clone(),
                keys: None,
                documents: Vec::new(),
                journals: false,
                capitals: false,
                sort: false,
                files: false,
                pdfs: false,
                missing_keys: true,
                set: Vec::new(),
                apply,
            };
            engine.bib(&request, &Cancellation::default()).unwrap()
        };
        let BibResult::Preview(shown) = fix(None) else { panic!() };
        assert!(
            shown.changes.diff.contains("-@article{, title={Quiet orchards}"),
            "{}",
            shown.changes.diff
        );
        let added = shown
            .changes
            .entries
            .iter()
            .filter(|entry| entry.change == EntryChangeKind::Added);
        assert_eq!(added.count(), 0, "{}", shown.changes.summary);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let BibResult::Applied(done) = fix(Some(shown.changes.confirm)) else {
            panic!()
        };
        let after = std::fs::read_to_string(&path).unwrap();
        let file = BibFile::read(&after).unwrap();
        let keys: Vec<_> = file.entries().iter().map(|entry| entry.key.to_lowercase()).collect();
        assert_eq!(keys.len(), 4, "{after}");
        assert_eq!(keys[2], "vale2024b", "{after}");
        assert!(keys[3].starts_with("moss2020") && keys[3] != "moss2020", "{after}");
        assert!(after.contains("\n  title = {Tide songs},\n"), "{after}");
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: done.undo.unwrap(),
        };
        engine.bib(&undo, &Cancellation::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn two_entries_that_read_the_same_each_get_a_key() {
        let dir = crate::test_support::scratch().unwrap();
        let path = ibis_sources::real_path(dir.path()).unwrap().join("refs.bib");
        let twin = "@book{, title={Tide songs}, author={Moss, Lee}, year={2020}}\n";
        let text = twin.repeat(2);
        std::fs::write(&path, &text).unwrap();
        let engine = engine(dir.path());
        let fix = |apply| {
            let mut request = serde_json::json!({"action": "fix", "path": path, "missing_keys": true});
            request["apply"] = serde_json::to_value(apply).unwrap();
            let request = serde_json::from_value(request).unwrap();
            change(engine.bib(&request, &Cancellation::default()).unwrap())
        };
        let done = fix(Some(fix(None::<Fingerprint>).changes.confirm));
        let after = std::fs::read_to_string(&path).unwrap();
        let keys: Vec<_> = BibFile::read(&after)
            .unwrap()
            .entries()
            .iter()
            .map(|entry| entry.key.clone())
            .collect();
        assert!(keys.len() == 2 && keys[0] != keys[1], "{after}");
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: done.undo.unwrap(),
        };
        engine.bib(&undo, &Cancellation::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn merge_confirmation_tracks_unselected_fields_and_every_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = real(&dir).join("refs.bib");
        let other = real(&dir).join("other.bib");
        let documents = [real(&dir).join("draft.md"), real(&dir).join("paper.tex")];
        let before = "@article{a,doi={10.5555/shore}}";
        let source = "@article{a,doi={10.5555/shore},note={old}}\n@book{b,title={Clouds}}";
        std::fs::write(&path, before).unwrap();
        std::fs::write(&other, source).unwrap();
        for document in &documents {
            std::fs::write(document, "Draft").unwrap();
        }
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        let request = |apply| BibRequest::Merge {
            path: path.clone(),
            other: other.clone(),
            leave: vec![],
            revision: None,
            change_text: false,
            documents: documents.to_vec(),
            take: vec![],
            apply,
        };
        let token = change(engine.bib(&request(None), &cancel).unwrap()).changes.confirm;
        for input in [&other, &documents[0], &documents[1]] {
            let plan = engine.plan(&path, before, &request(None), &cancel).unwrap().unwrap();
            let original = std::fs::read_to_string(input).unwrap();
            std::fs::write(input, original.replace("old", "new").replace("Draft", "Final")).unwrap();
            // An edit before planning invalidates the token. One after planning
            // must also stop the staged replacement under the writer lock.
            let refused = |result| {
                assert!(
                    matches!(
                        result,
                        BibResult::Refused {
                            refusal: WriteProblem::Changed,
                            ..
                        }
                    ),
                    "{input:?}"
                )
            };
            refused(engine.bib(&request(Some(token.clone())), &cancel).unwrap());
            refused(
                engine
                    .finish(&path, before, plan, Some(&token), false, &cancel)
                    .unwrap(),
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
            std::fs::write(input, original).unwrap();
        }
    }

    #[test]
    fn merge_confirms_the_chosen_fields_and_additions_together() {
        let dir = tempfile::tempdir().unwrap();
        let path = real(&dir).join("refs.bib");
        let other = real(&dir).join("other.bib");
        let before = "@article{a,doi={10.5555/shore},pages={1--3}}";
        std::fs::write(&path, before).unwrap();
        std::fs::write(
            &other,
            "@article{a,doi={10.5555/shore},pages={1--5},volume=4}\n@book{b,title={Clouds}}",
        )
        .unwrap();
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        let merge = |field: &str, apply| {
            engine
                .bib(
                    &BibRequest::Merge {
                        path: path.clone(),
                        other: other.clone(),
                        leave: vec![],
                        revision: None,
                        change_text: false,
                        documents: Vec::new(),
                        take: vec![crate::request::MergeChoice::Name(format!("a:{field}"))],
                        apply,
                    },
                    &cancel,
                )
                .unwrap()
        };
        let token = change(merge("pages", None)).changes.confirm;
        let refused = |result| {
            assert!(matches!(
                result,
                BibResult::Refused {
                    refusal: WriteProblem::Changed,
                    ..
                }
            ))
        };
        refused(merge("volume", Some(token.clone())));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let edited = format!("% changed\n{before}");
        std::fs::write(&path, &edited).unwrap();
        refused(merge("pages", Some(token.clone())));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
        std::fs::write(&path, before).unwrap();
        let applied = change(merge("pages", Some(token)));
        assert_eq!(applied.changes.entries.len(), 2);
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: applied.undo.unwrap(),
        };
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { pdfs, .. }) if pdfs.is_empty()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn a_save_that_fails_says_why_and_which_pdfs_stay() {
        let dir = tempfile::tempdir().unwrap();
        let bib = real(&dir).join("refs.bib");
        std::fs::write(&bib, "").unwrap();
        let names: Vec<_> = (1..=6).map(|n| format!("PDFs/Atlas {n}.pdf")).collect();
        let error = WriteError::from(WriteProblem::Changed).staying(&names);
        assert_eq!(error.kind(), WriteProblem::Changed);
        let BibResult::Refused {
            refusal, files, pdfs, ..
        } = refused(error)
        else {
            panic!()
        };
        assert_eq!((refusal, &pdfs), (WriteProblem::Changed, &names));
        let said = crate::catalogue::problem(&refusal.told(&files, &pdfs), crate::catalogue::Audience::App);
        let why = crate::catalogue::problem(&WriteProblem::Changed.problem(), crate::catalogue::Audience::App);
        assert!(said.starts_with(&why), "{said}");
        assert!(
            said.contains("PDFs/Atlas 5.pdf, …") && !said.contains("Atlas 6"),
            "{said}"
        );
    }

    #[test]
    fn a_fix_with_a_repeated_key_writes_what_it_showed() {
        const TWICE: &str = "@book{two2002,\n  title = {Tides},\n  author = {Fen, Tavi},\n  year = 2002,\n}\n\n\
            @book{lamps,\n  title = {Lamps and DNA},\n  author = {Vale, Mira},\n  year = 2001,\n}\n\n\
            @book{lamps,\n  title = {Kites and DNA},\n  author = {Reed, Ana},\n  year = 2003,\n}\n";
        let cancel = Cancellation::default();
        for (keys, sort, capitals, kept) in [
            (None, true, false, 0),
            (Some(KeyStyle::AuthorYear), false, false, 1),
            (Some(KeyStyle::AuthorYear), true, true, 1),
            (None, false, true, 0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = real(&dir).join("refs.bib");
            std::fs::write(&path, TWICE).unwrap();
            let engine = engine(dir.path());
            let fix = |apply| BibRequest::Fix {
                path: path.clone(),
                keys,
                documents: Vec::new(),
                journals: false,
                capitals,
                sort,
                files: false,
                pdfs: false,
                missing_keys: false,
                set: Vec::new(),
                apply,
            };
            let shown = change(engine.bib(&fix(None), &cancel).unwrap());
            assert_eq!(shown.kept.len(), kept);
            assert!(shown.renamed.iter().all(|rename| rename.key == "two2002"));
            assert_eq!(shown.renamed.len(), kept);
            let made = change(engine.bib(&fix(Some(shown.changes.confirm.clone())), &cancel).unwrap());
            assert_eq!(made.changes.diff, shown.changes.diff);
            let after = std::fs::read_to_string(&path).unwrap();
            assert_ne!(after, TWICE);
            // The first of them stays the one that is cited.
            assert!(after.find("Lamps and").unwrap() < after.find("Kites and").unwrap());
            let undo = BibRequest::Undo {
                path: path.clone(),
                token: made.undo.unwrap(),
            };
            assert!(matches!(engine.bib(&undo, &cancel).unwrap(), BibResult::Undone { .. }));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), TWICE);
        }
    }

    #[test]
    fn a_fix_is_previewed_applied_only_as_confirmed_and_undone_exactly() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = real(&dir).join("refs.bib");
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        let fix = |apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: true,
            sort: true,
            files: false,
            pdfs: false,
            missing_keys: false,
            set: Vec::new(),
            apply,
        };
        let preview = change(
            engine
                .bib(&fix(None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let changes = &preview.changes;
        assert_eq!(changes.summary, "1 entry to change, 1 entry to move");
        assert!(changes.diff.starts_with("--- a/refs.bib\n+++ b/refs.bib\n@@ "));
        assert!(changes.diff.contains("+  title = {Paper lanterns and {DNA}},\n"));
        assert_eq!(
            changes.entries[1].fields,
            [FieldChange {
                field: "title".into(),
                comparison: "{Paper lanterns and DNA} → {Paper lanterns and {DNA}}".into(),
                before: Some("{Paper lanterns and DNA}".into()),
                after: Some("{Paper lanterns and {DNA}}".into()),
            }]
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), FILE);
        let stale = Fingerprint::of_bytes(b"another change");
        assert!(matches!(
            engine.bib(&fix(Some(stale)), &cancel),
            Ok(BibResult::Refused { .. })
        ));
        let applied = change(
            engine
                .bib(&fix(Some(changes.confirm.clone())), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(written.starts_with(
            "@comment{jabref-meta: grouping:\n1 StaticGroup:Lamps\\;0\\;vale2024\\;;\n}\n\n@article{fen2023,"
        ));
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: applied.undo.unwrap_or_else(|| panic!("no undo")),
        };
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { .. })));
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), FILE);
    }

    #[test]
    fn undoing_an_edit_then_an_extraction_restores_the_previous_list() {
        let folder = tempfile::tempdir().unwrap();
        let dir = real(&folder);
        let path = dir.join("library.bib");
        let document = dir.join("draft.tex");
        let to = dir.join("references.bib");
        let original = "@book{fen,title={Invented Beacon}}\n";
        std::fs::write(&path, FILE).unwrap();
        std::fs::write(&document, "\\cite{vale2024}\n\\bibliography{library}\n").unwrap();
        std::fs::write(&to, original).unwrap();
        let engine = engine(&dir);
        let cancel = Cancellation::default();
        let apply = |request: &dyn Fn(Option<Fingerprint>) -> BibRequest| {
            let preview = change(engine.bib(&request(None), &cancel).unwrap());
            let applied = change(engine.bib(&request(Some(preview.changes.confirm)), &cancel).unwrap());
            BibRequest::Undo {
                path: to.clone(),
                token: applied.undo.unwrap(),
            }
        };
        let extract = apply(&|apply| BibRequest::Extract {
            path: path.clone(),
            document: document.clone(),
            to: to.clone(),
            apply,
        });
        let extracted = std::fs::read_to_string(&to).unwrap();
        let edit = apply(&|apply| BibRequest::Fix {
            path: to.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: true,
            sort: false,
            files: false,
            pdfs: false,
            missing_keys: false,
            set: Vec::new(),
            apply,
        });
        assert_ne!(std::fs::read_to_string(&to).unwrap(), extracted);
        assert!(matches!(engine.bib(&edit, &cancel), Ok(BibResult::Undone { .. })));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), extracted);
        assert!(matches!(engine.bib(&extract, &cancel), Ok(BibResult::Undone { .. })));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), original);
    }

    #[test]
    fn an_extracted_list_named_by_its_draft_stays() {
        let folder = tempfile::tempdir().unwrap();
        let dir = real(&folder);
        let path = dir.join("library.bib");
        let document = dir.join("draft.tex");
        let to = dir.join("references.bib");
        std::fs::write(&path, FILE).unwrap();
        std::fs::write(&document, r"\cite{vale2024}\bibliography{references}").unwrap();
        let engine = engine(&dir);
        let cancel = Cancellation::default();
        let extract = |apply| BibRequest::Extract {
            path: path.clone(),
            document: document.clone(),
            to: to.clone(),
            apply,
        };
        let preview = change(engine.bib(&extract(None), &cancel).unwrap());
        let made = change(engine.bib(&extract(Some(preview.changes.confirm)), &cancel).unwrap());
        let undo = BibRequest::Undo {
            path: to.clone(),
            token: made.undo.unwrap(),
        };
        assert!(
            matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { claims, .. }) if Claim::none_back(&claims))
        );
        assert!(std::fs::read_to_string(to).unwrap().contains("vale2024"));
    }

    #[test]
    fn extract_writes_the_same_cited_file_each_time_and_undo_removes_it() {
        let folder = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        // macOS reaches its temporary folder through a link; documents are read without following one.
        let dir = ibis_sources::real_path(folder.path()).unwrap_or_else(|error| panic!("{error}"));
        let path = dir.join("library.bib");
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        let document = dir.join("thesis.tex");
        std::fs::write(
            &document,
            "As \\cite{vale2024} and \\cite{absent2020} show.\n\\bibliography{library}\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let to = dir.join("references.bib");
        let engine = engine(&dir);
        let cancel = Cancellation::default();
        let extract = |apply| BibRequest::Extract {
            path: path.clone(),
            document: document.clone(),
            to: to.clone(),
            apply,
        };
        let preview = change(
            engine
                .bib(&extract(None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(preview.missing, ["absent2020"]);
        assert_eq!(preview.changes.summary, "1 entry to add");
        // Empty and absent have different ownership even though both read as zero bytes.
        std::fs::write(&to, "").unwrap();
        assert!(matches!(
            engine.bib(&extract(Some(preview.changes.confirm.clone())), &cancel),
            Ok(BibResult::Refused {
                refusal: WriteProblem::Changed,
                ..
            })
        ));
        assert_eq!(std::fs::read(&to).unwrap(), b"");
        std::fs::remove_file(&to).unwrap();
        let applied = change(
            engine
                .bib(&extract(Some(preview.changes.confirm.clone())), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let written = std::fs::read_to_string(&to).unwrap_or_default();
        assert!(written.starts_with("@article{vale2024,") && !written.contains("fen2023"));
        let again = change(
            engine
                .bib(&extract(None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(
            (again.changes.summary.as_str(), again.changes.diff.as_str()),
            ("No changes.", "")
        );
        let undo = BibRequest::Undo {
            path: to.clone(),
            token: applied.undo.unwrap_or_else(|| panic!("no undo")),
        };
        let original = to.with_extension("original");
        std::fs::rename(&to, &original).unwrap();
        std::fs::copy(&original, &to).unwrap();
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Refused { .. })));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), written);
        std::fs::remove_file(&to).unwrap();
        std::fs::rename(original, &to).unwrap();
        let later = dir.join("later.md");
        std::fs::write(&later, "[@vale2024]").unwrap();
        assert!(
            matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { claims, .. }) if Claim::none_back(&claims))
        );
        assert_eq!(std::fs::read_to_string(&to).unwrap(), written);
        std::fs::remove_file(later).unwrap();
        // Exercise a changed creation time even when NTFS tunnelling is off.
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            let writer = std::fs::File::options().write(true).open(&to).unwrap();
            assert!(matches!(
                engine.bib(&undo, &cancel),
                Ok(BibResult::Refused {
                    refusal: WriteProblem::OpenElsewhere,
                    ..
                })
            ));
            assert_eq!(std::fs::read_to_string(&to).unwrap(), written);
            drop(writer);
            let times = std::fs::FileTimes::new().set_created(std::time::UNIX_EPOCH);
            std::fs::File::options()
                .write(true)
                .open(&to)
                .unwrap()
                .set_times(times)
                .unwrap();
        }
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { .. })));
        assert!(!to.exists());
    }

    #[test]
    fn a_damaged_entry_is_named_by_line_and_left_out_of_a_file_only_read() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let damaged = "@article{lamp2022, title={Lamps}, year={2022}}\n\
            @article{broken2021, title={Unclosed}, year={2021}\n\
            @article{wick2020, title={Wicks}, year={2020}}\n";
        let path = real(&dir).join("refs.bib");
        let other = dir.path().join("other.bib");
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(&other, damaged).unwrap_or_else(|error| panic!("{error}"));
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        // The file to change is refused, naming the line.
        let fix = BibRequest::Fix {
            path: other.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: true,
            files: false,
            pdfs: false,
            missing_keys: false,
            set: Vec::new(),
            apply: None,
        };
        assert_eq!(
            engine.bib(&fix, &cancel).ok(),
            Some(BibResult::Refused {
                refusal: WriteProblem::Damaged,
                line: Some(2),
                take: None,
                key: None,
                message: None,
                refreshed: None,
                also_take: None,
                files: Vec::new(),
                pdfs: Vec::new(),
            })
        );
        // A file only merged from keeps its readable entries.
        let merge = BibRequest::Merge {
            path: path.clone(),
            other: other.clone(),
            leave: vec![],
            revision: None,
            change_text: false,
            take: Vec::new(),
            documents: Vec::new(),
            apply: None,
        };
        let merged = change(engine.bib(&merge, &cancel).unwrap_or_else(|error| panic!("{error:?}")));
        assert_eq!(
            merged.skipped,
            [Skipped {
                file: "other.bib".into(),
                line: 2
            }]
        );
        assert!(
            merged.changes.diff.contains("+@article{lamp2022") && merged.changes.diff.contains("+@article{wick2020")
        );
        assert!(!merged.changes.diff.contains("broken2021"));
    }

    #[test]
    fn a_library_reference_is_added_under_the_cited_key_shown_first_with_one_undo() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let library = dir.path().join("library.bib");
        let path = real(&dir).join("refs.bib");
        std::fs::write(
            &library,
            "@article{lin-lanterns, title={Lantern Patterns of the Coast}, author={Lin, Mei}, year={2021}}\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        let engine = engine(dir.path());
        let cancel = Cancellation::default();
        engine
            .open_file(&library, &cancel)
            .unwrap_or_else(|error| panic!("{error:?}"));
        let add = |key: &str, apply: Option<Fingerprint>| BibRequest::Add {
            path: path.clone(),
            entries: vec![crate::request::CitedAs {
                key: key.into(),
                item: crate::request::ItemSelector::Key("lin-lanterns".into()),
            }],
            apply,
        };
        let preview = change(
            engine
                .bib(&add("lin2021lantern", None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(preview.changes.presentation, ChangePresentation::Inline);
        assert_eq!(preview.changes.entries[0].display_key, "lin2021lantern");
        assert!(preview.changes.diff.contains("+@article{lin2021lantern,"));
        assert!(preview.changes.diff.contains("Lantern Patterns of the Coast"));
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), FILE);
        // An edit after review invalidates Apply, even when the key is still free.
        let edited = format!("{FILE}% edited\n");
        std::fs::write(&path, &edited).unwrap_or_else(|error| panic!("{error}"));
        let apply = add("lin2021lantern", Some(preview.changes.confirm));
        assert!(matches!(
            engine.bib(&apply, &cancel),
            Ok(BibResult::Refused {
                refusal: WriteProblem::Changed,
                ..
            })
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), edited);
        let linked = format!("{FILE}@inbook{{leaf,title={{Leaves}},crossref={{lin2021lantern}}}}\n");
        std::fs::write(&path, &linked).unwrap();
        assert!(matches!(
            engine.bib(&apply, &cancel),
            Ok(BibResult::Refused {
                refusal: WriteProblem::KeyTaken,
                ..
            })
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), linked);
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        let applied = change(engine.bib(&apply, &cancel).unwrap_or_else(|error| panic!("{error:?}")));
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(written.starts_with(FILE) && written.contains("@article{lin2021lantern,"));
        // A key the file has is never given a second entry.
        assert_eq!(
            engine.bib(&add("lin2021lantern", None), &cancel).ok(),
            Some(BibResult::Refused {
                refusal: WriteProblem::KeyTaken,
                take: None,
                key: None,
                message: None,
                refreshed: None,
                also_take: None,
                line: None,
                files: Vec::new(),
                pdfs: Vec::new(),
            })
        );
        let undo = BibRequest::Undo {
            path: path.clone(),
            token: applied.undo.unwrap_or_else(|| panic!("no undo")),
        };
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { .. })));
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), FILE);
    }

    #[test]
    fn renaming_keys_never_gives_a_work_the_old_key_of_another() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = real(&dir).join("refs.bib");
        let text = "@article{vale2024, title = {Bridges}, author = {Sedge, Ana}, year = 2022}\n\
            @article{other, title = {Lanterns}, author = {Vale, Mira}, year = 2024}\n\
            @article{Fen2023, title = {Clouds}, author = {Fen, Tavi}, year = 2023}\n";
        std::fs::write(&path, text).unwrap_or_else(|error| panic!("{error}"));
        let file = BibFile::read(text).unwrap_or_else(|error| panic!("{error:?}"));
        let (renamed, _) = renames(&path, &file, KeyStyle::AuthorYear).unwrap_or_else(|error| panic!("{error:?}"));
        let new = |key: &str| renamed.iter().find(|(old, _)| old == key).map(|(_, new)| new.as_str());
        assert_eq!(new("vale2024"), Some("sedge2022"));
        assert_eq!(new("other"), Some("vale2024a"));
        assert!(new("Fen2023").is_none_or(|key| key == "fen2023"));
    }

    #[test]
    fn renaming_keys_never_gives_another_entry_a_group_kept_key() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let dir = real(&dir);
        let path = dir.join("refs.bib");
        let before = "@comment{jabref-meta: grouping:\n0 AllEntriesGroup:;\n1 StaticGroup:Lamps\\;0\\;vale2024\\;;\n}\n\
            @comment{BibDesk Static Groups{\n<string>fen2023</string>\n}}\n\
            @article{vale2024, title = {Bridges}, author = {Sedge, Ana}, year = 2022}\n\
            @article{other1, title = {Lanterns}, author = {Vale, Mira}, year = 2024}\n\
            @article{other2, title = {Clouds}, author = {Fen, Tavi}, year = 2023}\n";
        std::fs::write(&path, before).unwrap_or_else(|error| panic!("{error}"));
        let engine = engine(&dir);
        let cancel = Cancellation::default();
        let fix = |apply| BibRequest::Fix {
            path: path.clone(),
            keys: Some(KeyStyle::AuthorYear),
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: false,
            files: false,
            pdfs: false,
            missing_keys: false,
            set: Vec::new(),
            apply,
        };
        let preview = change(
            engine
                .bib(&fix(None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        assert_eq!(preview.kept, ["vale2024"]);
        let renamed: Vec<(&str, &str)> = preview
            .renamed
            .iter()
            .map(|rename| (rename.key.as_str(), rename.new_key.as_str()))
            .collect();
        assert_eq!(renamed, [("other1", "vale2024a"), ("other2", "fen2023a")]);
        change(
            engine
                .bib(&fix(Some(preview.changes.confirm)), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(written.contains("@article{vale2024,"), "{written}");
        assert!(written.contains("@article{vale2024a,"), "{written}");
        assert!(written.contains("@article{fen2023a,"), "{written}");
        assert!(
            !tools::check(written.as_bytes())
                .iter()
                .any(|finding| finding.code == FindingCode::DuplicateKey)
        );
    }
}

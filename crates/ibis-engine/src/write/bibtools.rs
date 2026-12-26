//! `.bib` tools a person runs on their own file: check it, and fix, replace,
//! merge or extract with the change shown first ([`ChangeSet`]), made only
//! when its `confirm` comes back, and undone byte for byte.
//!
//! Every in-place change keeps each `@comment`, `@string` and `@preamble`
//! block, so BibDesk and JabRef groups survive, and refuses to write a file
//! the reader could not read back.

pub use super::files::RenamedFile;
pub use super::saved::FreePdf;
use super::{KeyStyle, Proposals, Target, WriteError, WriteProblem, bib, files, saved};
use crate::chosen::Chosen;
use crate::request::{BibRequest, EntryFields, PersonName};
use crate::{Cancellation, Engine};
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::{ChangePresentation, ChangeSet, EntryChange, EntryChangeKind, FieldChange};
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, LibraryObject};
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use ibis_sources::bibtex_tools::{self as tools, Finding, FindingCode};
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
    Undone {
        /// PDFs the change saved, from the file's folder. They stay there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pdfs: Vec<String>,
    },
    /// Nothing was written, and why.
    Refused {
        refusal: WriteProblem,
        /// The choice that could not be made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        take: Option<String>,
        /// A key with more than one owner.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// A further choice needed to make a valid date.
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
            BibRequest::Check { .. } => return None,
            BibRequest::Undo { token, .. } => token,
            BibRequest::Fix { apply, .. }
            | BibRequest::Replace { apply, .. }
            | BibRequest::Add { apply, .. }
            | BibRequest::Merge { apply, .. }
            | BibRequest::Extract { apply, .. } => apply.as_ref()?,
        };
        let (status, undo) = match self {
            Self::Checked { .. } | Self::Preview(_) => return None,
            Self::Applied(change) => (
                WriteStatus::Committed,
                change.undo.as_ref().map(|token| token.as_str().to_owned()),
            ),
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differences: Vec<tools::Difference>,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Clash {
    pub ours: String,
    pub theirs: String,
    pub checked_documents: bool,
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
    differences: Vec<tools::Difference>,
    missing: Vec<String>,
    skipped: Vec<Skipped>,
    files: Vec<RenamedFile>,
    free_pdfs: Vec<FreePdf>,
    /// The text before `free_pdfs` were attached.
    without_pdfs: String,
    /// `renamed` names keys of entries already in the file.
    in_place: bool,
}

fn bad_input() -> EngineError {
    EngineError::new(ErrorCode::BadInput)
}

fn bib_path(path: &Path) -> Result<PathBuf, EngineError> {
    let path = std::path::absolute(path).map_err(|_| bad_input())?;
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
        summary: summary(&entries, diff.is_empty()),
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

fn field_changes(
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

fn summary(entries: &[EntryChange], same: bool) -> String {
    let parts: Vec<String> = [
        (EntryChangeKind::Changed, "bib-change-changed"),
        (EntryChangeKind::Added, "bib-change-added"),
        (EntryChangeKind::Removed, "bib-change-removed"),
        (EntryChangeKind::Moved, "bib-change-moved"),
    ]
    .into_iter()
    .filter_map(|(kind, id)| {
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
    let old: BTreeSet<&str> = file.entries().iter().map(|entry| entry.key.as_str()).collect();
    let mut taken: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for key in old {
        taken.entry(key.to_lowercase()).or_default().insert(key);
    }
    let mut kept = Vec::new();
    let mut pending = Vec::new();
    for entry in file.entries() {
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
        let new = style.key(fields, |candidate| {
            let lower = candidate.to_lowercase();
            given.contains(&lower)
                || taken
                    .get(&lower)
                    .is_some_and(|keys| keys.iter().any(|other| *other != key))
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

struct BadChoice {
    choice: String,
    key: Option<String>,
    also_take: Option<String>,
}

impl From<String> for BadChoice {
    fn from(choice: String) -> Self {
        Self {
            choice,
            key: None,
            also_take: None,
        }
    }
}

/// Resolve every choice before making one edit. Two offers for one field
/// must agree, since KEY:FIELD cannot say which of them the person meant.
fn take_fields(
    file: &BibFile<'_>,
    differences: &mut [tools::Difference],
    take: &[String],
) -> Result<String, BadChoice> {
    let mut edits = FieldEdits::new();
    let mut dates = BTreeMap::new();
    for choice in take {
        let (key, field) = choice.rsplit_once(':').ok_or_else(|| choice.clone())?;
        let entry = file.entry(key).map_err(|problem| BadChoice {
            choice: choice.clone(),
            key: (problem == EditProblem::Repeated).then(|| key.into()),
            also_take: None,
        })?;
        let index = file
            .entries()
            .iter()
            .position(|e| std::ptr::eq(e, entry))
            .ok_or_else(|| choice.clone())?;
        let mut offers = differences
            .iter()
            .filter(|d| d.key == key && d.field.eq_ignore_ascii_case(field));
        let offer = offers.next().ok_or_else(|| choice.clone())?;
        if !offer.resolved || offers.any(|d| !d.resolved || d.theirs != offer.theirs) {
            return Err(choice.clone().into());
        }
        if offer.field == "ids" {
            for alias in offer.theirs.split(',').map(str::trim).filter(|a| !a.is_empty()) {
                let own = offer
                    .ours
                    .iter()
                    .flat_map(|ids| ids.split(','))
                    .any(|old| old.trim().eq_ignore_ascii_case(alias));
                if !own && !file.key_unused(alias) {
                    return Err(BadChoice {
                        choice: choice.clone(),
                        key: Some(alias.into()),
                        also_take: None,
                    });
                }
            }
        }
        if matches!(offer.field.as_str(), "year" | "month" | "day") {
            let previous = if entry.has("date") { offer.ours.as_deref() } else { None };
            dates.insert(index, (previous, choice));
        }
        let fields = edits.entry(index).or_default();
        if !fields.iter().any(|(name, _)| *name == offer.field) {
            let mut value = offer.theirs.replace("\r\n", "\n");
            if file.text().contains("\r\n") {
                value = value.replace('\n', "\r\n");
            }
            let value = if offer.field == "month" {
                entry.month_value(&value)
            } else {
                format!("{{{value}}}")
            };
            fields.push((&offer.field, Some(value)));
        }
    }
    let mut replaced = Vec::new();
    for (index, changes) in edits {
        let entry = &file.entries()[index];
        let date = dates.get(&index);
        if let Some((_, choice)) = date
            && changes.iter().any(|(field, _)| *field == "date")
        {
            return Err((*choice).clone().into());
        }
        let text = entry
            .merged_text(&changes, date.and_then(|(value, _)| *value))
            .map_err(|_| date.map_or_else(|| entry.key.clone(), |(_, choice)| (*choice).clone()))?;
        replaced.push((index, text));
    }
    let text = file.with_entries(&replaced);
    if let Some((_, choice)) = dates.values().next() {
        let after = BibFile::read(&text).map_err(|_| (*choice).clone())?;
        if let Some(index) = tools::invalid_day(&after, dates.keys().copied()).map_err(|_| (*choice).clone())? {
            let key = &file.entries()[index].key;
            let needed = ["day", "month", "year"]
                .into_iter()
                .find(|&field| {
                    differences
                        .iter()
                        .any(|d| d.key == *key && d.field == field && d.resolved)
                        && !take.iter().any(|c| c.eq_ignore_ascii_case(&format!("{key}:{field}")))
                })
                .map(|field| format!("{key}:{field}"));
            return Err(BadChoice {
                choice: dates[&index].1.clone(),
                key: None,
                also_take: needed,
            });
        }
    }
    for d in differences {
        d.taken = take.iter().any(|choice| {
            choice
                .rsplit_once(':')
                .is_some_and(|(key, field)| d.key == key && d.field.eq_ignore_ascii_case(field))
        });
    }
    Ok(text)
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
        take: None,
        key: None,
        also_take: None,
        line: (error.kind() == WriteProblem::Damaged)
            .then(|| tools::malformed_lines(text).first().copied())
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

    /// Answer one [`BibRequest`].
    pub fn bib(&self, request: &BibRequest, cancel: &Cancellation) -> Result<BibResult, EngineError> {
        cancel.check()?;
        if let Ok(store) = self.project_store() {
            files::settle_all(&store);
        }
        match request {
            BibRequest::Check { path } => {
                let (path, bytes) = self.asked_bib(path, cancel)?;
                Ok(BibResult::Checked {
                    findings: findings(&path, &bytes),
                })
            }
            BibRequest::Undo { path, token } => {
                let path = bib_path(path)?;
                Ok(
                    match self
                        .project_store()
                        .and_then(|store| bib::undo(&store, &path, token, cancel))
                    {
                        Ok(pdfs) => BibResult::Undone { pdfs },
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
                let document = std::path::absolute(document).map_err(|_| bad_input())?;
                let keys = self.manuscript_keys(&document, cancel)?;
                let (after, missing) = tools::extract(&file, &keys);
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
                let mut plan = match self.plan(&path, &before, request, cancel)? {
                    Ok(plan) => plan,
                    Err(result) => return Ok(result),
                };
                if let BibRequest::Merge { take, .. } = request
                    && !take.is_empty()
                {
                    let Ok(file) = BibFile::read(&plan.after) else {
                        return Ok(refused(WriteProblem::Damaged.into()));
                    };
                    plan.after = match take_fields(&file, &mut plan.differences, take) {
                        Ok(text) => text,
                        Err(error) => {
                            return Ok(BibResult::Refused {
                                refusal: WriteProblem::Invalid,
                                line: None,
                                key: error.key,
                                also_take: error.also_take,
                                take: Some(error.choice),
                                files: Vec::new(),
                                pdfs: Vec::new(),
                            });
                        }
                    };
                    // A chosen alias still points to its work in the merged file.
                    plan.renamed.retain(|rename| {
                        !plan.differences.iter().any(|d| {
                            d.taken
                                && d.field == "ids"
                                && d.key == rename.new_key
                                && d.theirs
                                    .split(',')
                                    .any(|alias| alias.trim().eq_ignore_ascii_case(&rename.key))
                        })
                    });
                }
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
        let refuse = |error| Ok(Err(refused_in(before, error)));
        let read = |text: &str| BibFile::read(text).map(|_| ()).map_err(bib::problem);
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
                        let document = std::path::absolute(document).map_err(|_| bad_input())?;
                        cited.push((name(&document), self.manuscript_keys(&document, cancel)?));
                    }
                    plan.renamed = renames
                        .into_iter()
                        .filter(|(old, _)| !plan.kept.contains(old))
                        .map(|(key, new_key)| RenamedKey {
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
            BibRequest::Merge {
                other, documents, take, ..
            } => {
                let other = bib_path(other)?;
                let text = match bib::read(&other) {
                    Ok(text) => text,
                    Err(error) => return refuse(error),
                };
                let other_text = readable(&other, &text, &mut plan.skipped);
                plan.inputs.push((other, Fingerprint::of_bytes(text.as_bytes())));
                let (Ok(into), Ok(other)) = (BibFile::read(before), BibFile::read(&other_text)) else {
                    return refuse(WriteProblem::Damaged.into());
                };
                let merged = match tools::merge(&into, &other) {
                    Ok(merged) => merged,
                    Err(tools::MergeProblem::Repeated(key)) => {
                        let choice = take
                            .iter()
                            .find(|c| c.rsplit_once(':').is_some_and(|(k, _)| k.eq_ignore_ascii_case(&key)));
                        return Ok(Err(BibResult::Refused {
                            refusal: WriteProblem::Repeated,
                            key: Some(key),
                            take: choice.cloned(),
                            line: None,
                            also_take: None,
                            files: Vec::new(),
                            pdfs: Vec::new(),
                        }));
                    }
                    Err(tools::MergeProblem::Unreadable) => return refuse(WriteProblem::Damaged.into()),
                    Err(tools::MergeProblem::StringConflict(_)) => return refuse(WriteProblem::StringConflict.into()),
                };
                plan.after = merged.text;
                plan.separate = merged.separate;
                plan.differences = merged.differences;
                let mut cited = BTreeMap::<String, Vec<String>>::new();
                for document in documents {
                    let document = std::path::absolute(document).map_err(|_| bad_input())?;
                    let file = name(&document);
                    let citations = self.manuscript_citations(&document, cancel)?;
                    plan.inputs.push((document, citations.fingerprint));
                    for (key, line) in citations.places {
                        let places = cited.entry(key.to_lowercase()).or_default();
                        let place = format!("{file}:{line}");
                        if places.last() != Some(&place) {
                            places.push(place);
                        }
                    }
                }
                for rename in merged.renamed {
                    let mut renamed = RenamedKey {
                        cited_in: cited.get(&rename.key.to_lowercase()).cloned().unwrap_or_default(),
                        key: rename.key,
                        new_key: rename.new_key,
                        clash: None,
                        referenced_by: None,
                    };
                    match rename.reason {
                        tools::RenameReason::Clash(ours, theirs) => {
                            renamed.clash = Some(Clash {
                                ours: clash_label(ours),
                                theirs: clash_label(theirs),
                                checked_documents: !documents.is_empty(),
                            });
                        }
                        tools::RenameReason::MissingTarget(key) => renamed.referenced_by = Some(key),
                        tools::RenameReason::Reserved => (),
                    }
                    plan.renamed.push(renamed);
                }
                // A clash already lists the places to change, including on
                // the next merge when both works are in the destination.
                for rename in &plan.renamed {
                    cited.remove(&rename.key.to_lowercase());
                }
                for (key, existing) in merged.duplicates {
                    let cited_in = if key == existing || merged.retained_aliases.contains(&key) {
                        Vec::new()
                    } else {
                        cited.remove(&key.to_lowercase()).unwrap_or_default()
                    };
                    plan.duplicates.push(Duplicate {
                        key,
                        existing,
                        cited_in,
                    });
                }
            }
            BibRequest::Add { entries, .. } => {
                let Ok(file) = BibFile::read(before) else {
                    return refuse(WriteProblem::Damaged.into());
                };
                if entries.is_empty() || entries.len() > MAX_ADDED {
                    return Err(bad_input());
                }
                let mut added: Vec<String> = Vec::new();
                let mut texts = Vec::new();
                for cited in entries {
                    cancel.check()?;
                    let key = cited.key.trim();
                    let lower = key.to_lowercase();
                    if key.is_empty() || added.contains(&lower) {
                        return Err(bad_input());
                    }
                    // Never a second entry under a key the file already has.
                    if file.key_taken(key) {
                        return refuse(WriteProblem::KeyTaken.into());
                    }
                    let record = self.library_record(&cited.item)?;
                    texts.push(match bib::entry(&file, key, &record.csl.to_map()) {
                        Ok(text) => text,
                        Err(error) => return refuse(error),
                    });
                    added.push(lower);
                }
                plan.after = file.append(&texts.join("\n\n"));
            }
            BibRequest::Check { .. } | BibRequest::Undo { .. } | BibRequest::Extract { .. } => {
                return Err(bad_input());
            }
        }
        Ok(Ok(plan))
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
        let confirm = plan.inputs.iter().fold(confirm, |token, (input, revision)| {
            bib::token(input, token.as_str(), revision.as_str())
        });
        // A merge's renamed keys are new entries, not renames of old ones.
        let renamed: &[RenamedKey] = if plan.in_place { &plan.renamed } else { &[] };
        // The person sees the whole place; the diff names the file alone.
        let mut changes = ChangeSet {
            file: super::place(path),
            ..change_set(&name(path), before, &plan.after, renamed, confirm.clone())
        };
        if changes.diff.is_empty() && !plan.differences.is_empty() {
            changes.summary = crate::catalogue::text("bib-change-differences", None, &[]).unwrap_or_default();
        }
        let mut change = BibChange {
            changes,
            undo: None,
            renamed: plan.renamed,
            kept: plan.kept,
            duplicates: plan.duplicates,
            separate: plan.separate,
            differences: plan.differences,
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
        if before == plan.after && !create {
            return Ok(BibResult::Preview(change));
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
        } else if !plan.inputs.is_empty() {
            Alongside::Merge(&plan.inputs)
        } else {
            Alongside::Renamed(&change.files)
        };
        let written = self
            .project_store()
            .and_then(|store| write(&store, path, before, &after, create, alongside, cancel));
        match written {
            Ok(undo) => {
                change.undo = Some(undo);
                Ok(BibResult::Applied(change))
            }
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
            let Some(directory) = files::joined(&base, &pdf.to).and_then(|to| to.parent().map(Path::to_path_buf))
            else {
                continue;
            };
            if std::fs::create_dir_all(&directory).is_err() {
                continue;
            }
            if let Ok(file) = crate::online::download_pdf(&http, &pdf.url, &directory, cancel) {
                downloaded.push((pdf.clone(), file));
            }
        }
        Ok(downloaded)
    }
}

/// Files a change moves or adds with the `.bib` it writes.
enum Alongside<'a> {
    Merge(&'a [(PathBuf, Fingerprint)]),
    Renamed(&'a [RenamedFile]),
    Saved(Vec<(FreePdf, tempfile::NamedTempFile)>),
}

fn new_target(path: &Path) -> Result<Target, WriteError> {
    let parent = path.parent().ok_or(WriteProblem::Invalid)?;
    let resolved = std::fs::canonicalize(parent)
        .map_err(|_| WriteProblem::Unreadable)?
        .join(path.file_name().ok_or(WriteProblem::Invalid)?);
    // A new file can be one Better BibTeX is yet to write.
    bib::ours(&resolved)?;
    Ok(Target {
        library: ibis_sources::library_id(&resolved),
        path: path.to_owned(),
        resolved,
    })
}

/// Write `after` in place of `before`, keeping a backup, or create the file;
/// rename `renamed` first, and name them back if the file is not written.
fn write(
    store: &Proposals,
    path: &Path,
    before: &str,
    after: &str,
    create: bool,
    alongside: Alongside<'_>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    // Before the lock: reading many PDFs must not hold up another save.
    let renamed = match &alongside {
        Alongside::Renamed(renamed) => files::noted(path, renamed.to_vec(), cancel)?,
        Alongside::Merge(_) | Alongside::Saved(_) => Vec::new(),
    };
    let _lock = store.lock()?;
    cancel.check().map_err(|_| WriteProblem::Cancelled)?;
    if create {
        new_target(path)?;
        let staged =
            ibis_os::atomic_file::AtomicFile::new(path, after.as_bytes()).map_err(|_| WriteProblem::NotWritten)?;
        let known = |object: &Path| {
            bib::created(path, object, after).map_err(|_| std::io::Error::from(std::io::ErrorKind::NotFound))
        };
        return Ok(staged.create_known(known).map_err(|_| WriteProblem::NotWritten)?);
    }
    let target = bib::target(Chosen::saved(path))?;
    match alongside {
        Alongside::Merge(inputs) => {
            let check = || {
                for (i, (input, expected)) in inputs.iter().enumerate() {
                    cancel.check().map_err(|_| WriteProblem::Cancelled)?;
                    let current = if i == 0 {
                        bib::read(input).ok().map(|text| Fingerprint::of_bytes(text.as_bytes()))
                    } else {
                        let stop = cancel.clone();
                        ibis_sources::document::read(
                            input,
                            ibis_sources::document::MAX_OFFICE_BYTES,
                            std::sync::Arc::new(move || stop.is_cancelled()),
                        )
                        .ok()
                        .map(|bytes| Fingerprint::of_bytes(&bytes))
                    };
                    if current.as_ref() != Some(expected) {
                        return Err(WriteProblem::Changed.into());
                    }
                }
                Ok(())
            };
            bib::replace_while(store, &target, before, after, check, cancel)
        }
        Alongside::Renamed([]) => bib::replace(store, &target, before, after, cancel),
        Alongside::Renamed(_) => {
            bib::check_write(&target, before, cancel)?;
            let write = || bib::replace(store, &target, before, after, cancel);
            files::rename_and(store, path, renamed, write, |token| {
                bib::backup_of(store, &target, after, token)
            })
            .map(|token| files::token(&token))
        }
        Alongside::Saved(downloaded) => {
            bib::check_write(&target, before, cancel)?;
            saved::save(path, downloaded.into_iter().map(|(pdf, file)| (pdf.to, file)), || {
                bib::replace(store, &target, before, after, cancel)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "@comment{jabref-meta: grouping:\n1 StaticGroup:Lamps\\;0\\;vale2024\\;;\n}\n\n\
        @article{vale2024,\n  title = {Paper lanterns and DNA},\n  author = {Vale, Mira},\n  journal = {Invented Studies},\n  year = 2024,\n}\n\n\
        @article{fen2023,\n  title = {Bridges},\n  author = {Fen, Tavi},\n  journal = {Invented Studies},\n  year = 2023,\n}\n";

    /// A Mac's temporary folder is itself behind a link, and callers name the real place.
    fn real(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().canonicalize().unwrap_or_else(|error| panic!("{error}"))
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
        let rename = |bib: &dyn Fn() -> Result<(), WriteError>| {
            let renamed = RenamedFile {
                key: "lee2026".into(),
                from: "scan.pdf".into(),
                to: "Lee.pdf".into(),
            };
            let renamed = files::noted(&path, vec![renamed], &Cancellation::default())?;
            files::rename_and(&store, &path, renamed, bib, |()| None)
        };
        let notes = || {
            std::fs::read_dir(store.dir())
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_str().unwrap().starts_with("renames-"))
        };
        let start = || {
            let _ = std::fs::remove_file(&new);
            std::fs::write(&old, "atlas").unwrap();
            std::fs::write(&path, entry("scan.pdf")).unwrap();
        };
        let crash = |written: bool| {
            start();
            let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rename(&|| {
                    if written {
                        std::fs::write(&path, entry("Lee.pdf")).unwrap();
                    }
                    panic!("Ibis stops here")
                })
            }));
            assert!(stopped.is_err() && new.exists() && !old.exists());
            assert_eq!(notes().count(), 1);
        };

        // Before the library was written, the file gets its old name back.
        crash(false);
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (true, false, 0));
        // After it, the file keeps its new one, also when the disk lost that.
        crash(true);
        std::fs::rename(&new, &old).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (false, true, 0));
        // Also when another reference wants the old name by now.
        crash(true);
        let other = entry("scan.pdf").replace("lee2026", "vale2024");
        std::fs::write(&path, entry("Lee.pdf") + &other).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (false, true, 0));
        // One that names the new name keeps it, and the first gets a copy.
        crash(false);
        let other = entry("Lee.pdf").replace("lee2026", "vale2024");
        std::fs::write(&path, entry("scan.pdf") + &other).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (true, true, 0));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "atlas");
        // While the library can't be read, nothing moves.
        crash(false);
        let away = folder.join("away.bib");
        std::fs::rename(&path, &away).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (false, true, 1));
        std::fs::rename(&away, &path).unwrap();
        // Nor while the file is away, and never a file that is not the one noted.
        std::fs::rename(&new, &away).unwrap();
        for found in [false, true] {
            if found {
                std::fs::write(&new, "another atlas").unwrap();
            }
            files::settle_all(&store);
            assert_eq!((old.exists(), new.exists(), notes().count()), (false, found, 1));
        }
        std::fs::rename(&away, &new).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (true, false, 0));
        // A library that names neither any more has nothing to put right.
        crash(false);
        std::fs::write(&path, entry("other.pdf")).unwrap();
        files::settle_all(&store);
        assert_eq!((old.exists(), new.exists(), notes().count()), (false, true, 0));

        // A refused change names the file back, and says so when it can't:
        // another file came to its place, and stays.
        start();
        let refused = rename(&|| Err(WriteProblem::NotWritten.into())).unwrap_err();
        assert_eq!(refused.kind(), WriteProblem::NotWritten);
        assert!(old.exists() && !new.exists());
        let refused = rename(&|| {
            std::fs::write(&old, "restored").unwrap();
            Err(WriteProblem::NotWritten.into())
        })
        .unwrap_err();
        assert_eq!(refused.kind(), WriteProblem::NotPutBack);
        assert_eq!(refused.problem().info.message.args["files"], "Lee.pdf");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "restored");
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "atlas");
        assert_eq!(notes().count(), 0);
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
                write(&store, &path, &pair[0], &pair[1], false, alongside, &cancel)
                    .unwrap_or_else(|error| panic!("{error:?}"))
            })
            .collect();
        for (at, undo) in undos.iter().enumerate().rev() {
            // An earlier change waits for the later one to be undone.
            if let Some(earlier) = at.checked_sub(1) {
                assert!(bib::undo(&store, &path, &undos[earlier], &cancel).is_err());
            }
            let left = bib::undo(&store, &path, undo, &cancel).unwrap_or_else(|error| panic!("{at}: {error:?}"));
            assert_eq!(left, if at == 2 { vec!["free.pdf"] } else { vec![] });
            assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), texts[at]);
            assert!(dir.join("free.pdf").exists());
            assert_eq!(dir.join("Atlas.pdf").exists(), at > 1);
            assert_eq!(dir.join("scan.pdf").exists(), at <= 1);
            assert!(bib::undo(&store, &path, undo, &cancel).is_err());
        }
    }

    #[test]
    fn a_save_that_fails_says_why_and_which_pdfs_stay() {
        let dir = tempfile::tempdir().unwrap();
        let bib = real(&dir).join("refs.bib");
        std::fs::write(&bib, "").unwrap();
        let names: Vec<_> = (1..=6).map(|n| format!("PDFs/Atlas {n}.pdf")).collect();
        let staged = names.iter().map(|name| {
            let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            (name.clone(), file)
        });
        // The library changed after the PDFs came: it is read again, as for any change.
        let changed: Result<(), _> = saved::save(&bib, staged, || Err(WriteProblem::Changed.into()));
        let error = changed.unwrap_err();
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
                        documents: Vec::new(),
                        take: vec![format!("a:{field}")],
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
        assert!(matches!(engine.bib(&undo, &cancel), Ok(BibResult::Undone { pdfs }) if pdfs.is_empty()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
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
            set: Vec::new(),
            apply,
        };
        let preview = change(
            engine
                .bib(&fix(None), &cancel)
                .unwrap_or_else(|error| panic!("{error:?}")),
        );
        let changes = &preview.changes;
        assert_eq!(changes.summary, "1 entry changed, 1 entry moved");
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
    fn extract_writes_the_same_cited_file_each_time_and_undo_removes_it() {
        let folder = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        // macOS reaches its temporary folder through a link; documents are read without following one.
        let dir = folder.path().canonicalize().unwrap_or_else(|error| panic!("{error}"));
        let path = dir.join("library.bib");
        std::fs::write(&path, FILE).unwrap_or_else(|error| panic!("{error}"));
        let document = dir.join("thesis.tex");
        std::fs::write(&document, "As \\cite{vale2024} and \\cite{absent2020} show.\n")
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
        assert_eq!(preview.changes.summary, "1 entry added");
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
        // Exercise a changed creation time even when NTFS tunnelling is off.
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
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
            set: Vec::new(),
            apply: None,
        };
        assert_eq!(
            engine.bib(&fix, &cancel).ok(),
            Some(BibResult::Refused {
                refusal: WriteProblem::Damaged,
                line: Some(2),
                files: Vec::new(),
                pdfs: Vec::new(),
                take: None,
                key: None,
                also_take: None,
            })
        );
        // A file only merged from keeps its readable entries.
        let merge = BibRequest::Merge {
            path: path.clone(),
            other: other.clone(),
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

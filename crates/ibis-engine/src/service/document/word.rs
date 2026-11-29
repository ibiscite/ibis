//! The editable document holds stable occurrence IDs and portable reference data.
//! The formatter still sees one ordered manuscript.
use super::super::{Cancellation, Engine, error, formatting::formatter_error, select};
use super::{format::office_request, stop};
use crate::request::ItemSelector;
use ibis_core::contract::{
    CitationError, CitationItem, EngineError, ErrorCode, Fingerprint, ItemRef, LibraryObject, Locator, Record,
    Snapshot, SnapshotObject,
};
use ibis_sources::document::{self, Kind, Refusal, WordCitation, WordRefusal, WordState, WordWrite};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WordEdit {
    Start {
        style: String,
        citations: BTreeMap<String, WordSelection>,
    },
    Edit {
        occurrence: String,
        locator: Option<Locator>,
        item: Option<ItemSelector>,
    },
    Refresh,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordSelection {
    pub item: ItemSelector,
    pub locator: Option<Locator>,
}

#[derive(Debug, Serialize)]
pub struct WordReport {
    pub citations: Vec<(String, Option<Locator>)>,
    pub references: usize,
    pub changed_occurrences: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "reason", content = "detail", rename_all = "kebab-case")]
pub enum WordError {
    Document(Refusal),
    Engine(EngineError),
    AmbiguousControl,
    ChangedControl,
    AlreadyInitialized,
    NotInitialized,
    MissingOccurrence,
    NoteStyle,
    StyleCannotWrite,
    LocatorNotPrinted(String),
    SameFile,
    OutputExists,
    OutputUnwritable,
}

impl From<Refusal> for WordError {
    fn from(reason: Refusal) -> Self {
        Self::Document(reason)
    }
}

impl From<WordRefusal> for WordError {
    fn from(reason: WordRefusal) -> Self {
        match reason {
            WordRefusal::Document(reason) => Self::Document(reason),
            WordRefusal::AmbiguousControl => Self::AmbiguousControl,
            WordRefusal::ChangedControl => Self::ChangedControl,
        }
    }
}

impl From<EngineError> for WordError {
    fn from(reason: EngineError) -> Self {
        Self::Engine(reason)
    }
}

impl Engine {
    /// Initialize, edit, or refresh a disposable DOCX. Always create a new
    /// copy. The parser sees the bytes in the document child, as for format.
    pub fn word_document(
        &self,
        input: &Path,
        output: &Path,
        edit: WordEdit,
        cancel: &Cancellation,
    ) -> Result<WordReport, WordError> {
        cancel.check()?;
        if Kind::of(input) != Some(Kind::Docx) || Kind::of(output) != Some(Kind::Docx) {
            return Err(Refusal::Unsupported.into());
        }
        let reader = self.documents.as_ref().ok_or(Refusal::Unavailable)?;
        let input = std::path::absolute(input).map_err(|_| error(ErrorCode::BadInput))?;
        let output = std::path::absolute(output).map_err(|_| error(ErrorCode::BadInput))?;
        let stopped = stop(cancel);
        let document = document::read(&input, document::MAX_OFFICE_BYTES, stopped.clone())?;
        match ibis_sources::zotero_local::closed::same_local_file(
            &input,
            &output,
            stopped.clone(),
            document::READ_BUDGET,
        ) {
            Ok(Some(true)) => return Err(WordError::SameFile),
            Ok(Some(false)) => return Err(WordError::OutputExists),
            Ok(None) => {}
            Err(_) => {
                cancel.check()?;
                return Err(WordError::OutputUnwritable);
            }
        }
        let scan = reader.scan_word(&document, &*stopped)?;
        let previous = scan.state;
        let mut state = match edit {
            WordEdit::Start { style, mut citations } => {
                if previous.is_some() {
                    return Err(WordError::AlreadyInitialized);
                }
                if citations.len() != scan.ids.len() {
                    return Err(Refusal::Mismatch.into());
                }
                let source = self.state()?;
                let snapshot = source.index.snapshot();
                let mut state = WordState::new(style)?;
                for id in &scan.ids {
                    cancel.check()?;
                    let selection = citations.remove(id).ok_or(Refusal::Mismatch)?;
                    let selected = select(snapshot, &source.libraries, &selection.item)?;
                    let reference = embed(&mut state, selected)?;
                    state.citations.insert(
                        id.clone(),
                        WordCitation {
                            reference,
                            locator: selection.locator,
                            rendered: Fingerprint::of_bytes(b""),
                            visible: Fingerprint::of_bytes(b""),
                        },
                    );
                }
                state
            }
            WordEdit::Edit {
                occurrence,
                locator,
                item,
            } => {
                let mut state = previous.clone().ok_or(WordError::NotInitialized)?;
                if !state.citations.contains_key(&occurrence) {
                    return Err(WordError::MissingOccurrence);
                }
                let reference = if let Some(item) = item {
                    let source = self.state()?;
                    let selected = select(source.index.snapshot(), &source.libraries, &item)?;
                    Some(embed(&mut state, selected)?)
                } else {
                    None
                };
                let citation = state
                    .citations
                    .get_mut(&occurrence)
                    .ok_or(WordError::MissingOccurrence)?;
                if let Some(reference) = reference {
                    citation.reference = reference;
                }
                citation.locator = locator;
                let cited: BTreeSet<_> = state
                    .citations
                    .values()
                    .map(|citation| citation.reference.as_str())
                    .collect();
                state.references.retain(|id, _| cited.contains(id.as_str()));
                state
            }
            WordEdit::Refresh => previous.clone().ok_or(WordError::NotInitialized)?,
        };
        if ibis_csl::Formatter::style_writes_notes(&state.style).map_err(formatter_error)? {
            return Err(WordError::NoteStyle);
        }
        let output_style = ibis_csl::ResolvedOutput::new(&state.style, None).map_err(formatter_error)?;
        let snapshot = embedded_snapshot(&state, cancel)?;
        let items = scan
            .ids
            .iter()
            .map(|id| citation_item(&state, &state.citations[id]))
            .collect();
        let clusters: Vec<_> = (0..scan.ids.len()).map(|index| vec![index]).collect();
        let formatted = match self.render_office(
            &snapshot,
            &output_style,
            office_request(&state.style, None, items),
            &clusters,
            cancel,
        )? {
            ibis_csl::DocumentAnswer::Formatted(formatted) => formatted,
            ibis_csl::DocumentAnswer::Refused(problems) => {
                return Err(problems.first().map_or(WordError::StyleCannotWrite, |(_, problem)| {
                    EngineError::citation(*problem).into()
                }));
            }
            ibis_csl::DocumentAnswer::UnprintedLocators(indices) => {
                let id = indices
                    .first()
                    .and_then(|index| scan.ids.get(*index))
                    .ok_or_else(|| error(ErrorCode::Internal))?;
                return Err(WordError::LocatorNotPrinted(id.clone()));
            }
        };
        if formatted.citations.len() != scan.ids.len() {
            return Err(error(ErrorCode::Internal).into());
        }

        let mut citations = BTreeMap::new();
        let mut changed_occurrences = Vec::new();
        let mut occurrences = Vec::new();
        for (id, runs) in scan.ids.into_iter().zip(formatted.citations) {
            let occurrence = state.citations.get_mut(&id).ok_or(Refusal::Mismatch)?;
            occurrence.rendered = document::word_rendered(&runs)?;
            occurrence.visible = document::word_visible(&runs);
            let prior = previous.as_ref().and_then(|state| state.citations.get(&id));
            if prior != Some(occurrence) {
                changed_occurrences.push(id.clone());
                citations.insert(id.clone(), runs);
            }
            occurrences.push((id, occurrence.locator.clone()));
        }
        let references = formatted.entries.len();
        let update = WordWrite {
            state,
            citations,
            entries: formatted.entries,
            hanging_indent: formatted.hanging_indent,
        };
        let written = reader.write_word(&document, update, &*stopped)?;
        cancel.check()?;
        ibis_os::atomic_file::AtomicFile::new(&output, &written)
            .and_then(|file| file.create())
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::AlreadyExists => WordError::OutputExists,
                _ => WordError::OutputUnwritable,
            })?;
        Ok(WordReport {
            citations: occurrences,
            references,
            changed_occurrences,
        })
    }
}

fn embed(state: &mut WordState, selected: &SnapshotObject) -> Result<Fingerprint, WordError> {
    let LibraryObject::Record(record) = &selected.object else {
        return Err(EngineError::citation(CitationError::NotCitable).into());
    };
    let fields = document::word_fields(&record.csl)?;
    // Keep separate selections distinct even if all their printable fields
    // agree. Only a document-scoped digest of their source identities travels.
    let identity = serde_json::to_vec(&(&state.scope, &record.id)).map_err(|_| error(ErrorCode::Internal))?;
    let id = Fingerprint::of_bytes(&identity);
    state.references.insert(id.as_str().into(), fields);
    Ok(id)
}

fn embedded_snapshot(state: &WordState, cancel: &Cancellation) -> Result<Snapshot, WordError> {
    let mut records = Vec::with_capacity(state.references.len());
    for (id, fields) in &state.references {
        cancel.check()?;
        // Treat record data from the document as untrusted. Keep using the
        // shared egress projection and refuse an entry it would change.
        if document::word_fields(fields)? != *fields {
            return Err(Refusal::Damaged.into());
        }
        records.push(LibraryObject::Record(Record {
            id: document_item(state, id),
            csl: fields.clone(),
            citation_keys: vec![],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
            added_at: None,
        }));
    }
    Snapshot::new(records).map_err(|_| Refusal::Damaged.into())
}

fn document_item(state: &WordState, id: &str) -> ItemRef {
    ItemRef {
        library: state.scope.clone(),
        key: id.into(),
    }
}

fn citation_item(state: &WordState, citation: &WordCitation) -> CitationItem {
    CitationItem {
        item: document_item(state, citation.reference.as_str()),
        expected_cite: None,
        locator: citation.locator.clone(),
        form: None,
        prefix: vec![],
        suffix: vec![],
        suppress_author: false,
        annotation: None,
        expected_annotation_cite: None,
    }
}

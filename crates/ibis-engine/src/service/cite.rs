//! Resolve requested items and render them against the snapshot they came from.
use super::{
    Cancellation, DispatchResult, Engine, PreparedCitation, SourceWarning, bibfile, ensure_budget, error, health,
    receipt, select,
};
use crate::request::{ItemSelector, KeyCitationRequest, RecordItem, RecordsRequest};
use ibis_core::{
    citable::{CitableFields, FieldProjection},
    contract::*,
};
use ibis_csl::CitationRepresentations;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

impl DispatchResult<health::Checked<CitationResult>> {
    pub fn citation(
        result: health::Checked<CitationResult>,
        expected_items: usize,
        output: &OutputSpec,
    ) -> Result<Self, EngineError> {
        let health::Checked {
            value: result,
            source_health,
        } = result;
        // A cited reference with a field that could not be read never passes as clean.
        let unread = result
            .warnings
            .iter()
            .any(|warning| warning.code == CitationWarningCode::SourceField);
        let stale = source_health.is_stale() || result.receipt.as_ref().is_some_and(receipt::stale);
        let text = result
            .copy_content(expected_items)
            .map(|content| content.text.to_owned())
            .or_else(|| {
                // Sharing can keep usable records while naming those refused.
                // A citation still requires the canonical completeness gate.
                (crate::outputs::named(output).is_some_and(|output| output.exports_records)
                    && result.outcomes.len() == expected_items
                    && result
                        .outcomes
                        .iter()
                        .enumerate()
                        .all(|(index, outcome)| match outcome {
                            ItemOutcome::Rendered { item } => *item == index,
                            ItemOutcome::Refused { item, error } => *item == index && *error != CitationError::Unknown,
                            ItemOutcome::Unknown => false,
                        })
                    && result
                        .outcomes
                        .iter()
                        .any(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                    && result.html.is_none()
                    && result.rtf.is_none()
                    && !result.text.trim().is_empty()
                    && !result.text.contains('\0')
                    && result.content_matches_hash())
                .then(|| result.text.clone())
            });
        let exit_code = if result.is_complete() && result.losses.is_empty() && text.is_some() && !unread && !stale {
            ExitCode::Ok
        } else {
            ExitCode::Findings
        };
        Self {
            source_findings: stale || (exit_code != ExitCode::Ok && !source_health.is_ok()),
            data: health::Checked {
                value: result,
                source_health,
            },
            exit_code,
            text,
        }
        .bounded()
    }
}

/// The deepest a record sent with a request may nest: CSL names and dates
/// need four levels.
const MAX_RECORD_DEPTH: usize = 16;
/// The most JSON the records of one request may take.
const MAX_RECORDS_BYTES: usize = 512 * 1024;
fn depth(value: &Value) -> usize {
    let mut deepest = 0;
    let mut pending = vec![(value, 1)];
    while let Some((value, level)) = pending.pop() {
        deepest = deepest.max(level);
        match value {
            Value::Array(values) => pending.extend(values.iter().map(|value| (value, level + 1))),
            Value::Object(values) => pending.extend(values.values().map(|value| (value, level + 1))),
            _ => {}
        }
    }
    deepest
}

impl Engine {
    /// The citation, with the health of every library: finding a key reads them all.
    pub fn cite_keys_checked(
        &self,
        request: &KeyCitationRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CitationResult>, EngineError> {
        Ok(self
            .prepare_consulting(&self.key_citation_request(request, cancel)?, true, cancel)?
            .into_checked())
    }
    pub(super) fn key_citation_request(
        &self,
        request: &KeyCitationRequest,
        cancel: &Cancellation,
    ) -> Result<CitationRequest, EngineError> {
        cancel.check()?;
        if request.keys.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        ibis_core::citation::check_item_limit(request.keys.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyKeys))?;
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let output = crate::outputs::resolve(&request.output)?;
        let items = request
            .keys
            .iter()
            .map(|key| {
                cancel.check()?;
                let selected = select(snapshot, &state.libraries, &ItemSelector::Key(key.key.clone()))?;
                Ok(CitationItem {
                    expected_cite: Some(selected.fingerprints.cite.clone()),
                    locator: key.locator.clone(),
                    prefix: key.prefix.clone(),
                    suffix: key.suffix.clone(),
                    suppress_author: key.suppress_author,
                    ..CitationItem::new(selected.object.id().clone())
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        Ok(CitationRequest {
            strict: request.strict,
            items,
            keep_order: request.keep_order || matches!(output, OutputSpec::Key { .. } | OutputSpec::Template { .. }),
            output,
            form: request.form,
            input_language: None,
            output_locale: request.output_locale.clone(),
        })
    }
    /// Cite or export records sent with the request (#1539). No library is
    /// opened or changed: the records live only for this call.
    pub fn cite_records(&self, request: &RecordsRequest, cancel: &Cancellation) -> Result<CitationResult, EngineError> {
        self.cite_records_within(request, MAX_RECORDS_BYTES, cancel)
    }
    /// [`Self::cite_records`] with records of up to `max_bytes` in all: a
    /// reference set read from a file is bounded as a file, not a request.
    pub(crate) fn cite_records_within(
        &self,
        request: &RecordsRequest,
        max_bytes: usize,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        cancel.check()?;
        if request.records.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        // Records are far shallower than any transport limit allows, so the
        // same records meet the same limits however they arrive.
        ibis_core::citation::check_item_limit(request.records.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyRecords))?;
        if request.records.iter().any(|record| depth(record) > MAX_RECORD_DEPTH)
            || crate::wire::serialized_size(&request.records, max_bytes).is_err()
        {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let library = LibraryId::digest(b"records sent with a request");
        let read = ibis_sources::request_records(&library, &request.records)
            .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::RejectedRecord))?;
        if read
            .warnings
            .iter()
            .any(|warning| warning.code == ibis_sources::WarningCode::DuplicateKey)
        {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DuplicateRecord));
        }
        // Clean output never leaves a record out without saying so.
        if read.records.len() != request.records.len() {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::RejectedRecord));
        }
        cancel.check()?;
        let item = |id: &str| ItemRef {
            library: library.clone(),
            key: format!("record:{id}"),
        };
        let picks: Vec<RecordItem> = match &request.items {
            Some(items) => items.clone(),
            None => read
                .records
                .iter()
                .map(|record| RecordItem {
                    // Exactly one prefix: an id may itself start with `record:`.
                    id: record
                        .id
                        .key
                        .strip_prefix("record:")
                        .unwrap_or(&record.id.key)
                        .to_owned(),
                    ..RecordItem::default()
                })
                .collect(),
        };
        if picks.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        ibis_core::citation::check_item_limit(picks.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyRecordItems))?;
        let snapshot = Arc::new(
            Snapshot::new(read.records.into_iter().map(LibraryObject::Record).collect())
                .map_err(|_| error(ErrorCode::BadInput))?,
        );
        let items = picks
            .into_iter()
            .map(|pick| {
                let id = item(&pick.id);
                let expected_cite = snapshot
                    .get(&id)
                    .ok_or_else(|| error(ErrorCode::NotFound))?
                    .fingerprints
                    .cite
                    .clone();
                Ok(CitationItem {
                    expected_cite: Some(expected_cite),
                    locator: pick.locator,
                    prefix: pick.prefix,
                    suffix: pick.suffix,
                    suppress_author: pick.suppress_author,
                    ..CitationItem::new(id)
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        let output = crate::outputs::resolve(&request.output)?;
        let citation = CitationRequest {
            strict: request.strict,
            items,
            keep_order: matches!(output, OutputSpec::Key { .. } | OutputSpec::Template { .. }),
            output,
            form: request.form,
            input_language: None,
            output_locale: request.output_locale.clone(),
        };
        self.cite_snapshot(
            &receipt::CitationContext {
                source_failure: None,
                snapshot,
                sources: Vec::new(),
                zotero: BTreeMap::new(),
            },
            &citation,
            cancel,
        )
    }
    /// Why records sent with a request would not all be cited: each warning's
    /// `line` is a record's place in the list, from one. Nothing is opened.
    pub fn record_problems(records: &[Value]) -> Vec<SourceWarning> {
        ibis_sources::request_records(&LibraryId::digest(b"records sent with a request"), records).map_or_else(
            |_| vec![SourceWarning::at(ibis_sources::WarningCode::Syntax, None)],
            |read| read.warnings,
        )
    }
    pub fn cite(&self, request: &CitationRequest, cancel: &Cancellation) -> Result<CitationResult, EngineError> {
        self.prepare_citation(request, cancel)
            .map(PreparedCitation::into_result)
    }
    pub(super) fn cite_snapshot(
        &self,
        context: &receipt::CitationContext,
        request: &CitationRequest,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let resolved = crate::outputs::resolve_request(request)?;
        self.cite_resolved(
            context,
            &resolved,
            CitableFields::new,
            CitationRepresentations::Clipboard,
            cancel,
        )
    }
    pub(super) fn cite_resolved(
        &self,
        context: &receipt::CitationContext,
        resolved: &crate::outputs::ResolvedRequest,
        project_fields: FieldProjection,
        representations: CitationRepresentations,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let request = &resolved.request;
        let snapshot = &context.snapshot;
        crate::wire::serialized_size(request, crate::protocol::MAX_REQUEST_BYTES)
            .map_err(|_| error(ErrorCode::ResourceLimit))?;
        let key_error = EngineError::citation;
        let is_timestamp = |item: &CitationItem| {
            item.locator
                .as_ref()
                .is_some_and(|locator| locator.term == LocatorTerm::Timestamp)
        };
        // Both marker formats accept only their own fixed locator vocabulary.
        if matches!(
            &request.output,
            OutputSpec::Key {
                syntax, ..
            } if matches!(syntax.as_str(), "ascii-doc" | "scannable-cite")
        ) && request.items.iter().any(is_timestamp)
        {
            return Err(key_error(CitationError::UnsupportedTimestamp));
        }
        let mut result = match &request.output {
            OutputSpec::Key { syntax, .. } if syntax == "scannable-cite" => {
                // Which Zotero library each reference came from is the engine's
                // own record of what it read; an id names one library for good.
                ibis_core::syntax::scannable::cite(snapshot, request, |library| context.zotero.get(library).copied())
                    .map_err(key_error)?
            }
            OutputSpec::Key { .. } => {
                // A .bib that names no dialect is written in the project's.
                let mut named = std::borrow::Cow::Borrowed(request);
                if matches!(&request.output, OutputSpec::Key { syntax, command: None } if syntax == "bibtex") {
                    let libraries: Vec<_> = request.items.iter().map(|pick| &pick.item.library).collect();
                    bibfile::name_dialect(&mut named.to_mut().output, || {
                        self.bib_dialect(None, None, None, libraries.iter().copied())
                    });
                }
                let project_fields: FieldProjection = match &named.output {
                    OutputSpec::Key { syntax, .. } if syntax == "csv" => match representations {
                        CitationRepresentations::Clipboard => CitableFields::for_csv,
                        CitationRepresentations::ReadingList => CitableFields::for_shared_csv,
                    },
                    _ => project_fields,
                };
                ibis_core::syntax::cite_with_fields(snapshot, &named, project_fields).map_err(key_error)?
            }
            OutputSpec::Template { name } => crate::outputs::template(name)
                .ok_or_else(|| error(ErrorCode::Internal))?
                .cite(snapshot, request, project_fields)
                .map_err(key_error)?,
            OutputSpec::Csl { .. } => self.formatted(
                snapshot,
                request,
                cancel,
                resolved.formatted.as_ref().ok_or_else(|| error(ErrorCode::Internal))?,
                project_fields,
                representations,
            )?,
            OutputSpec::Preset { name } if name == crate::outputs::READING_LIST => self
                .formatted(
                    snapshot,
                    request,
                    cancel,
                    resolved.formatted.as_ref().ok_or_else(|| error(ErrorCode::Internal))?,
                    CitableFields::for_shared_file,
                    CitationRepresentations::ReadingList,
                )?
                .plain_only(),
            OutputSpec::Preset { .. } => return Err(error(ErrorCode::Internal)),
        };
        cancel.check()?;
        // A locator loss normally leaves the rest of the citation available.
        // A playback position is required to cite the requested moment.
        if result.losses.iter().any(|loss| {
            loss.field == LossField::Locator
                && loss
                    .item
                    .and_then(|index| request.items.get(index))
                    .is_some_and(is_timestamp)
        }) {
            return Err(key_error(CitationError::UnsupportedTimestamp));
        }
        if representations == CitationRepresentations::Clipboard {
            receipt::attach(&mut result, request, context)?;
        }
        ensure_budget(&result)?;
        Ok(result)
    }
}

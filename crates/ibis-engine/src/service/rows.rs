use super::*;
use crate::settings::writings::Writing;
use ibis_core::{citable::points_to_device, identifier::record_doi, search::RecordHit};
use std::collections::BTreeSet;

const ROW_PREFIX: &str = "row:";

pub fn is_row_reference(reference: &str) -> bool {
    reference.starts_with("row:id:") && reference.contains('@')
}

/// The row's libraries hold different citation keys, so no one key names it.
pub fn row_keys_differ(row: &SearchRow) -> bool {
    row.candidates
        .iter()
        .any(|candidate| candidate.key != row.candidates[0].key)
}

fn record(item: &SnapshotObject) -> &Record {
    let LibraryObject::Record(record) = &item.object else {
        unreachable!("only records belong to search rows")
    };
    record
}

fn key(item: &SnapshotObject) -> Option<&str> {
    record(item).citation_key().ok().flatten()
}

fn row_id(doi: Option<&str>, representative: &str) -> String {
    doi.map_or_else(
        || representative.to_owned(),
        |doi| format!("doi:{}", Fingerprint::of_bytes(doi.as_bytes()).as_str()),
    )
}

/// Pasted lists keep the position of the first occurrence of a work.
pub(super) fn group_pasted(hits: Vec<RecordHit<'_>>) -> Vec<RecordHit<'_>> {
    let mut position = BTreeMap::new();
    let mut rows: Vec<RecordHit<'_>> = Vec::new();
    for hit in hits {
        let key = record_doi(record(hit.item)).ok_or(hit.item.object.id());
        match position.entry(key) {
            std::collections::btree_map::Entry::Vacant(first) => {
                first.insert(rows.len());
                rows.push(hit);
            }
            std::collections::btree_map::Entry::Occupied(first) => {
                let previous = &mut rows[*first.get()];
                if hit.score > previous.score
                    || hit.score == previous.score && hit.item.object.id() < previous.item.object.id()
                {
                    *previous = hit;
                }
            }
        }
    }
    rows
}

fn members<'a>(
    state: &'a State,
    representative: &'a SnapshotObject,
    doi: Option<&str>,
    scope: Option<&[LibraryId]>,
) -> Vec<&'a SnapshotObject> {
    let Some(doi) = doi else {
        return vec![representative];
    };
    let id = representative.object.id();
    std::iter::once(representative)
        .chain(state.index.records_with_doi(doi).filter(|member| {
            let member = member.object.id();
            member != id && scope.is_none_or(|scope| scope.contains(&member.library))
        }))
        .collect()
}

fn source_label(info: &LibraryInfo, path: Option<&std::path::Path>) -> String {
    let fallback = match info.kind {
        LibraryKind::File => "Bibliography file",
        LibraryKind::Zotero => "Zotero",
        LibraryKind::Snapshot => "Library",
        LibraryKind::Adapter => "Reference manager",
        LibraryKind::Folder => "PDF folder",
    };
    if let Some(ZoteroLibrary::Group(id)) = info.zotero {
        return format!("Zotero group {id}");
    }
    let label = path
        .and_then(std::path::Path::file_name)
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let label: String = label
        .chars()
        .filter(|&ch| !ibis_core::model::is_hidden(ch) && !ch.is_control())
        .take(120)
        .collect();
    if label.trim().is_empty() || points_to_device(&label) {
        fallback.to_owned()
    } else {
        label
    }
}

fn candidate_check(check: KeyCheck) -> CandidateKeyCheck {
    use CandidateKeyStatus as Status;
    let (status, lines, doubt) = match check {
        KeyCheck::In { line } => (Status::In, vec![line], None),
        KeyCheck::Missing => (Status::Missing, vec![], None),
        KeyCheck::CouldNotCheck => (Status::CouldNotCheck, vec![], None),
        KeyCheck::Repeated { lines } => (Status::Repeated, lines, None),
        KeyCheck::MayNameAnother { line, doubt } => (Status::MayNameAnother, vec![line], Some(doubt)),
    };
    CandidateKeyCheck { status, lines, doubt }
}

fn candidate(item: &SnapshotObject, labels: &BTreeMap<LibraryId, String>) -> SearchCandidate {
    let record = record(item);
    SearchCandidate {
        record_id: record.id.opaque_reference(),
        library_id: record.id.library.clone(),
        source_label: labels[&record.id.library].clone(),
        key: record
            .citation_key()
            .ok()
            .flatten()
            .filter(|key| !points_to_device(key))
            .map(str::to_owned),
        fingerprint: item.fingerprints.cite.clone(),
    }
}

fn search_row(
    state: &State,
    item: &SnapshotObject,
    doi: Option<String>,
    scope: &str,
    members: Vec<&SnapshotObject>,
    labels: &BTreeMap<LibraryId, String>,
) -> SearchRow {
    let representative = item.object.id().opaque_reference();
    let revision = state.index.snapshot().fingerprints().full.as_str();
    SearchRow {
        id: row_id(doi.as_deref(), &representative),
        reference: format!("{ROW_PREFIX}{representative}@{revision}@{scope}"),
        doi,
        representative,
        candidates: members.into_iter().map(|item| candidate(item, labels)).collect(),
    }
}

impl Engine {
    fn source_labels(&self, state: &State) -> BTreeMap<LibraryId, String> {
        let sources = self.shared.sources.recover_lock();
        state
            .libraries
            .iter()
            .map(|(id, info)| (id.clone(), source_label(info, sources.file_path(id).as_deref())))
            .collect()
    }

    /// The libraries, by the name a search row shows, whose references answer to this key.
    pub fn key_sources(&self, key: &str) -> Result<Vec<String>, EngineError> {
        let state = self.state()?;
        let labels = self.source_labels(&state);
        let mut sources: Vec<String> = Vec::new();
        for item in state.index.snapshot().objects() {
            if let LibraryObject::Record(record) = &item.object
                && record.answers_to(key)
                && let Some(label) = labels.get(&record.id.library)
                && !sources.contains(label)
            {
                sources.push(label.clone());
            }
        }
        sources.sort();
        Ok(sources)
    }

    pub(crate) fn picker_groups(&self, ids: &[ItemRef]) -> Result<Vec<Option<SearchRow>>, EngineError> {
        let state = self.state()?;
        let labels = self.source_labels(&state);
        Ok(ids
            .iter()
            .map(|id| {
                let item = state.index.snapshot().get(id)?;
                let LibraryObject::Record(record) = &item.object else {
                    return None;
                };
                let doi = record_doi(record)?;
                let members = members(&state, item, Some(&doi), None);
                (members.len() > 1).then(|| search_row(&state, item, Some(doi), "", members, &labels))
            })
            .collect())
    }

    pub(super) fn search_hits(
        &self,
        state: &State,
        hits: Vec<RecordHit<'_>>,
        scope: Option<&[LibraryId]>,
        cancel: &Cancellation,
    ) -> Result<Vec<SearchHit>, EngineError> {
        let scope_ids = scope
            .into_iter()
            .flatten()
            .map(LibraryId::as_str)
            .collect::<BTreeSet<_>>();
        let scope_text = scope_ids.into_iter().collect::<Vec<_>>().join(",");
        let labels = self.source_labels(state);
        hits.into_iter()
            .map(|hit| {
                cancel.check()?;
                let record = record(hit.item);
                let doi = record_doi(record);
                let members = members(state, hit.item, doi.as_deref(), scope);
                let stable = members
                    .iter()
                    .min_by_key(|item| item.object.id())
                    .copied()
                    .unwrap_or(hit.item);
                let fields = CitableFields::new(self::record(stable).csl.to_map());
                let summary = ibis_core::summary::RecordSummary::citable(&fields);
                let row = search_row(state, hit.item, doi, &scope_text, members, &labels);
                Ok(SearchHit {
                    row,
                    summary,
                    item: hit.item.clone(),
                    score: hit.score,
                    matched: hit.matched,
                    typo: hit.typo,
                    partial: hit.partial,
                })
            })
            .collect()
    }
}

pub enum RowResolution {
    Cite(ResolvedRows),
    Choose(CitationAlternative),
}

/// The request and evidence that were resolved together. Validate at the
/// output boundary, after formatting, instead of checking before formatting.
pub struct ResolvedRows {
    pub request: CitationRequest,
    context: RowContext,
}

#[derive(Default)]
pub(super) struct RowContext {
    revision: Option<Fingerprint>,
    bibliography: Option<(std::path::PathBuf, ProjectRead)>,
}

impl RowContext {
    pub(super) fn check_library(&self, engine: &Engine) -> Result<(), EngineError> {
        if let Some(revision) = &self.revision
            && &engine.snapshot()?.fingerprints().full != revision
        {
            return Err(stale());
        }
        Ok(())
    }

    pub(super) fn bibliography_changed(&self) -> bool {
        self.bibliography
            .as_ref()
            .is_some_and(|(path, read)| !read.same_answers(&ProjectRead::read(path, Some(read))))
    }
}

impl ResolvedRows {
    pub fn check(&self, engine: &Engine) -> Result<(), EngineError> {
        self.context.check_library(engine)?;
        if self.context.bibliography_changed() {
            return Err(stale());
        }
        Ok(())
    }

    pub(crate) fn bind(self, prepared: &mut PreparedCitation) {
        prepared.bind_rows(self.context);
    }

    pub fn project_citation(
        &self,
        engine: &Engine,
        writing: &Writing,
        prepared: &PreparedCitation,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        let Some((_, read)) = &self.context.bibliography else {
            return engine.writing_prepared(writing, &self.request, prepared, cancel);
        };
        engine.writing_prepared_with_read(writing, &self.request, prepared, Some(read))
    }
}

fn stale() -> EngineError {
    EngineError::citation(CitationError::ChangedItem)
}

pub(super) fn parse_row<'a>(
    state: &'a State,
    reference: &str,
) -> Result<(&'a SnapshotObject, Option<Vec<LibraryId>>), EngineError> {
    let mut parts = reference
        .strip_prefix(ROW_PREFIX)
        .ok_or_else(|| error(ErrorCode::BadInput))?
        .split('@');
    let (Some(id), Some(revision), Some(scope), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(error(ErrorCode::BadInput));
    };
    let snapshot = state.index.snapshot();
    if revision != snapshot.fingerprints().full.as_str() {
        return Err(stale());
    }
    let representative = snapshot
        .resolve_opaque(id)
        .and_then(|item| snapshot.get(item))
        .ok_or_else(stale)?;
    if !matches!(&representative.object, LibraryObject::Record(_)) {
        return Err(error(ErrorCode::BadInput));
    }
    let scope = (!scope.is_empty())
        .then(|| scope.split(',').map(LibraryId::new).collect::<Result<Vec<_>, _>>())
        .transpose()
        .map_err(|_| error(ErrorCode::BadInput))?;
    if scope
        .as_ref()
        .is_some_and(|scope| !scope.contains(&representative.object.id().library))
    {
        return Err(error(ErrorCode::BadInput));
    }
    Ok((representative, scope))
}

fn set_record(item: &mut CitationItem, chosen: &SnapshotObject) {
    item.item = chosen.object.id().clone();
    item.expected_cite = Some(chosen.fingerprints.cite.clone());
}

impl Engine {
    /// The record for showing a row or assembling its citation request.
    pub fn row_representative(&self, reference: &str) -> Result<SnapshotObject, EngineError> {
        let state = self.state()?;
        Ok(parse_row(&state, reference)?.0.clone())
    }

    /// Resolve all row selections against a single library snapshot and project read.
    pub fn resolve_rows(
        &self,
        request: &CitationRequest,
        rows: &[CitationRow],
        writing: Option<&Writing>,
        cancel: &Cancellation,
    ) -> Result<RowResolution, EngineError> {
        self.resolve_rows_at(request, rows, writing, None, None, cancel)
    }

    pub(crate) fn resolve_rows_at(
        &self,
        request: &CitationRequest,
        rows: &[CitationRow],
        writing: Option<&Writing>,
        opening: Option<u64>,
        bibliography: Option<&ProjectRead>,
        cancel: &Cancellation,
    ) -> Result<RowResolution, EngineError> {
        let mut resolved = ResolvedRows {
            request: request.clone(),
            context: RowContext::default(),
        };
        if rows.is_empty() && writing.is_none() {
            return Ok(RowResolution::Cite(resolved));
        }
        cancel.check()?;
        if let Some(writing) = writing {
            crate::settings::writings::validate(std::slice::from_ref(writing))
                .map_err(|_| error(ErrorCode::BadInput))?;
        }
        let state = self.state()?;
        let library_revision = &state.index.snapshot().fingerprints().full;
        resolved.context.revision = Some(library_revision.clone());
        let output = crate::outputs::resolve(&request.output)?;
        if uses_citation_keys(&output)
            && let Some(path) = writing.and_then(|writing| writing.bibliography.as_ref())
        {
            let read = bibliography.cloned().unwrap_or_else(|| ProjectRead::read(path, None));
            resolved.context.bibliography = Some((path.clone(), read));
        }
        let read = resolved.context.bibliography.as_ref().map(|(_, read)| read);
        let file_revision = read.map(|read| (read.fingerprint(), read.problem()));
        // A picker choice survives edits within the current composition.
        // Every rendered delivery still binds the complete citation request.
        let binding = if let Some(opening) = opening {
            serde_json::to_vec(&(&output, writing, file_revision, opening))
        } else {
            serde_json::to_vec(&(request, writing, file_revision))
        }
        .map_err(|_| error(ErrorCode::Internal))?;
        let binding = Fingerprint::of_bytes(&binding);
        let labels = self.source_labels(&state);
        let mut choices = Vec::new();
        let mut remaining = crate::protocol::MAX_RESULT_BYTES;
        let mut preview = CitationRequest {
            items: Vec::with_capacity(1),
            keep_order: request.keep_order,
            output: request.output.clone(),
            form: request.form,
            input_language: request.input_language.clone(),
            strict: false,
            output_locale: request.output_locale.clone(),
        };
        for row in rows {
            cancel.check()?;
            let (representative, scope) = parse_row(&state, &row.reference)?;
            let item = resolved
                .request
                .items
                .get_mut(row.item)
                .ok_or_else(|| error(ErrorCode::BadInput))?;
            if &item.item != representative.object.id()
                || item
                    .expected_cite
                    .as_ref()
                    .is_some_and(|expected| expected != &representative.fingerprints.cite)
            {
                return Err(stale());
            }
            let doi = record_doi(record(representative));
            let members = members(&state, representative, doi.as_deref(), scope.as_deref());
            let choice_context = serde_json::to_vec(&(opening.is_none().then_some(row.item), &row.reference, &binding))
                .map_err(|_| error(ErrorCode::Internal))?;
            let revision = Fingerprint::of_bytes(&choice_context);
            let chosen = if let Some(selection) = &row.selection {
                if selection.revision != revision {
                    return Err(stale());
                }
                let id = state
                    .index
                    .snapshot()
                    .resolve_opaque(&selection.record_id)
                    .ok_or_else(stale)?;
                Some(
                    *members
                        .iter()
                        .find(|member| member.object.id() == id)
                        .ok_or_else(stale)?,
                )
            } else if row.choose {
                None
            } else if !uses_citation_keys(&output) || members.iter().all(|member| key(member) == key(representative)) {
                Some(representative)
            } else {
                let mut confirmed = BTreeMap::new();
                if let Some((doi, read)) = doi.as_deref().zip(read) {
                    for member in &members {
                        if let Some(key) = key(member)
                            && read.confirms_doi(key, doi)
                        {
                            confirmed.entry(key).or_insert(*member);
                        }
                    }
                }
                if confirmed.len() == 1 {
                    confirmed.into_values().next()
                } else {
                    None
                }
            };
            if let Some(chosen) = chosen {
                set_record(item, chosen);
            } else {
                let representative = representative.object.id().opaque_reference();
                let mut previews = Vec::with_capacity(members.len());
                for member in members {
                    cancel.check()?;
                    let mut pick = item.clone();
                    set_record(&mut pick, member);
                    preview.items.clear();
                    preview.items.push(pick);
                    let prepared = self.prepare_in_state(&state, &preview, false, CitableFields::new, cancel)?;
                    let result = prepared.result();
                    let candidate = candidate(member, &labels);
                    let check = candidate
                        .key
                        .as_ref()
                        .map(|key| read.map_or(KeyCheck::CouldNotCheck, |read| read.check(key, Some(record(member)))));
                    let conflict = candidate
                        .key
                        .as_deref()
                        .zip(read)
                        .is_some_and(|(key, read)| read.conflicts(key, record(member)));
                    let output = CandidateOutput {
                        confirmed: doi
                            .as_deref()
                            .zip(read)
                            .zip(candidate.key.as_deref())
                            .is_some_and(|((doi, read), key)| read.confirms_doi(key, doi)),
                        candidate,
                        text: if conflict {
                            None
                        } else {
                            result.copy_content(1).map(|content| content.text.to_owned())
                        },
                        check: check.map(candidate_check),
                        refusal: if conflict {
                            Some(CitationError::ConflictingKey)
                        } else {
                            result.outcomes.iter().find_map(|outcome| match outcome {
                                ItemOutcome::Refused { error, .. } => Some(*error),
                                _ => None,
                            })
                        },
                    };
                    remaining -= crate::wire::serialized_size(&output, remaining)
                        .map_err(|_| error(ErrorCode::ResourceLimit))?;
                    previews.push(output);
                }
                choices.push(LibraryChoice {
                    item: row.item,
                    row_id: row_id(doi.as_deref(), &representative),
                    reference: row.reference.clone(),
                    revision,
                    candidates: previews,
                });
            }
        }
        resolved.check(self)?;
        if choices.is_empty() {
            Ok(RowResolution::Cite(resolved))
        } else {
            let choice = CitationAlternative {
                outcome: CitationAlternativeKind::ChooseLibrary,
                choices,
            };
            ensure_budget(&choice)?;
            Ok(RowResolution::Choose(choice))
        }
    }
}

pub(crate) fn uses_citation_keys(output: &OutputSpec) -> bool {
    ibis_core::syntax::capabilities(output)
        .is_ok_and(|capabilities| !capabilities.exports_records && !capabilities.zotero_items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn grouping_keeps_every_record_once(dois in prop::collection::vec(prop::option::of(0_u8..8), 1..64)) {
            let library = LibraryId::new("invented").unwrap();
            let objects = dois.iter().enumerate().map(|(index, doi)| {
                LibraryObject::Record(Record {
                    id: ItemRef { library: library.clone(), key: index.to_string() },
                    csl: serde_json::from_value(json!({
                        "type": "book",
                        "title": "Invented almanac",
                        "DOI": doi.map(|bucket| format!("10.1234/ibis-{bucket}")),
                    })).unwrap(),
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                    added_at: None,
                })
            }).collect::<Vec<_>>();
            let expected = objects.iter().map(|object| object.id().opaque_reference()).collect::<BTreeSet<_>>();
            let engine = Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()));
            let result = engine.search(&SearchRequest {
                query: "almanac".into(), limit: 64, libraries: None, interpret_locator: false,
            }, &Cancellation::default()).unwrap();
            let seen = result.hits.iter().flat_map(|hit| hit.row.candidates.iter().map(|candidate| candidate.record_id.clone()))
                .collect::<Vec<_>>();
            let distinct = dois.iter().flatten().collect::<BTreeSet<_>>().len();
            prop_assert_eq!(result.hits.len(), distinct + dois.iter().filter(|doi| doi.is_none()).count());
            prop_assert!(result.complete);
            prop_assert_eq!(seen.len(), expected.len());
            prop_assert_eq!(seen.into_iter().collect::<BTreeSet<_>>(), expected);
        }
    }
}

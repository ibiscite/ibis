//! Native-only preparation/commit; the serialized method surface has no clipboard operation.
use super::{Cancellation, Engine, ProjectAssessment, ProjectAssessmentState, ProjectKey, ProjectRead, error};
use ibis_core::citable::{CitableFields, FieldProjection};
use ibis_core::contract::*;
use ibis_csl::CitationRepresentations;
use std::sync::Arc;

pub struct PreparedCitation {
    context: super::receipt::CitationContext,
    zotero_generation: Option<u64>,
    request: CitationRequest,
    result: CitationResult,
    sample: bool,
    source_health: super::health::SourceHealth,
    /// A looked-up reference belongs to the picker turn, outside the library.
    lookup: Option<(Arc<Snapshot>, Fingerprint)>,
}
impl PreparedCitation {
    /// Caller owns the selected bibliography and binds it to this task's
    /// immutable context. Rechecking never consumes or changes the preview.
    /// A check is advice: only a key known to name a different work withholds the citation.
    pub(crate) fn project_evidence(
        &self,
        read: &ProjectRead,
        mut observe: impl FnMut(usize, &ProjectKey),
    ) -> ProjectAssessment {
        let mut checks = Vec::new();
        let mut conflicts = Vec::new();
        if self.uses_citation_keys() {
            for (item, pick) in self.request.items.iter().enumerate() {
                let Some(LibraryObject::Record(record)) =
                    self.context.snapshot.get(&pick.item).map(|value| &value.object)
                else {
                    continue;
                };
                let Some(key) = record.citation_key().ok().flatten() else {
                    continue;
                };
                if read.conflicts(key, record) {
                    conflicts.push(key.to_owned());
                }
                let checked = ProjectKey {
                    key: key.to_owned(),
                    check: read.check(key, Some(record)),
                };
                observe(item, &checked);
                checks.push(checked);
            }
        }
        let name = read.name();
        let (state, message) = if !conflicts.is_empty() {
            (
                ProjectAssessmentState::Conflict,
                Some(format!(
                    "A key in {name} identifies a different work. Resolve the conflict before citing it."
                )),
            )
        } else {
            (ProjectAssessmentState::Ready, None)
        };
        ProjectAssessment {
            state,
            name,
            checks,
            message,
            conflicts,
        }
    }
    /// Record exports and Zotero's markers emit no citation keys even though
    /// they share the key-output request family; their target needs no
    /// project bibliography.
    pub fn uses_citation_keys(&self) -> bool {
        ibis_core::syntax::capabilities(&self.request.output)
            .is_ok_and(|capabilities| !capabilities.exports_records && !capabilities.zotero_items)
    }
    pub fn result(&self) -> &CitationResult {
        &self.result
    }
    /// The health of the libraries this citation was made from, as they were
    /// when it was made.
    pub fn source_health(&self) -> &super::health::SourceHealth {
        &self.source_health
    }
    /// The citation with that health.
    pub fn into_checked(self) -> super::health::Checked<CitationResult> {
        super::health::Checked {
            value: self.result,
            source_health: self.source_health,
        }
    }
    pub fn into_result(self) -> CitationResult {
        self.result
    }
    /// This citation as Word's citation fields hold it: a formatted style,
    /// every reference rendered, each in the normal or year form.
    pub fn word_citation(&self) -> Option<ibis_core::contract::picker::PickerWordCitation> {
        let OutputSpec::Csl { style } = crate::outputs::resolve(&self.request.output).ok()? else {
            return None;
        };
        if self
            .result
            .outcomes
            .iter()
            .any(|outcome| !matches!(outcome, ItemOutcome::Rendered { .. }))
        {
            return None;
        }
        let plain = |text: &RichText| text.iter().map(|run| run.text.as_str()).collect::<String>();
        let references = self
            .request
            .items
            .iter()
            .map(|pick| {
                let year_only = match pick.form.unwrap_or(self.request.form) {
                    CitationForm::Normal => false,
                    CitationForm::YearOnly => true,
                    _ => return None,
                };
                Some(ibis_core::contract::picker::PickerWordReference {
                    item: pick.item.clone(),
                    record: self.lookup.as_ref().and_then(|(snapshot, _)| {
                        let LibraryObject::Record(record) = &snapshot.get(&pick.item)?.object else {
                            return None;
                        };
                        let mut fields =
                            serde_json::to_value(CitableFields::for_shared_file(record.csl.to_map())).ok()?;
                        fields["id"] = pick.item.key.strip_prefix("record:")?.into();
                        serde_json::to_string(&fields).ok()
                    }),
                    locator: pick.locator.clone(),
                    prefix: plain(&pick.prefix),
                    suffix: plain(&pick.suffix),
                    suppress_author: pick.suppress_author || year_only,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (!references.is_empty()).then_some(ibis_core::contract::picker::PickerWordCitation { style, references })
    }
    pub fn request_output(&self) -> &OutputSpec {
        &self.request.output
    }
    pub fn request_form(&self) -> CitationForm {
        self.request.form
    }
    /// The records this citation cites, in its order.
    pub fn items(&self) -> Vec<ItemRef> {
        self.request.items.iter().map(|pick| pick.item.clone()).collect()
    }

    pub(crate) fn records(&self) -> impl Iterator<Item = &ibis_core::contract::Record> {
        self.request
            .items
            .iter()
            .filter_map(|item| match &self.context.snapshot.get(&item.item)?.object {
                LibraryObject::Record(record) => Some(record),
                _ => None,
            })
    }
    pub fn item_form(&self, item: usize) -> Option<CitationForm> {
        self.request
            .items
            .get(item)
            .map(|pick| pick.form.unwrap_or(self.request.form))
    }
    /// A short diagnostic name from this receipt's immutable source, never a
    /// later library snapshot. It is presentation text, not citation markup.
    pub fn item_label(&self, item: usize) -> Option<String> {
        let LibraryObject::Record(record) = &self.context.snapshot.get(&self.request.items.get(item)?.item)?.object
        else {
            return None;
        };
        let value = record
            .citation_key()
            .ok()
            .flatten()
            .map(str::to_owned)
            .or_else(|| record.csl.get("title")?.as_str().map(ibis_core::model::strip_markup))?;
        Some(if value.chars().count() > 120 {
            format!("{}…", value.chars().take(119).collect::<String>())
        } else {
            value
        })
    }

    /// Read-only alternatives against the exact snapshot and group that made
    /// this receipt. No preview is published and no clipboard ticket changes.
    pub fn form_example(
        &self,
        engine: &Engine,
        original_output: &OutputSpec,
        item: usize,
        form: CitationForm,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let mut request = self.request.clone();
        request.output = original_output.clone();
        let pick = request.items.get_mut(item).ok_or_else(|| error(ErrorCode::BadInput))?;
        pick.form = (form != CitationForm::Normal).then_some(form);
        pick.suppress_author = false;
        engine.cite_snapshot(&self.context, &request, cancel)
    }

    /// Whether `item` can take `form` when it is the only reference cited, so a
    /// form refused in a group can say "only when cited alone" truthfully.
    pub fn form_alone(
        &self,
        engine: &Engine,
        original_output: &OutputSpec,
        item: usize,
        form: CitationForm,
        cancel: &Cancellation,
    ) -> Result<bool, EngineError> {
        let mut request = self.request.clone();
        request.output = original_output.clone();
        let mut pick = request
            .items
            .get(item)
            .cloned()
            .ok_or_else(|| error(ErrorCode::BadInput))?;
        pick.form = (form != CitationForm::Normal).then_some(form);
        pick.suppress_author = false;
        request.items = vec![pick];
        let result = engine.cite_snapshot(&self.context, &request, cancel)?;
        Ok(result.outcomes.contains(&ItemOutcome::Rendered { item: 0 }))
    }

    /// Bind sample provenance to every representation before preview or commit.
    /// The marker is fixed text, never source-provided markup. The original
    /// request and source validation stay attached to the marked result.
    pub fn mark_sample(mut self) -> Result<Self, EngineError> {
        if self.sample {
            return Ok(self);
        }
        self.result = sample_marked(self.result, self.request.items.len())?;
        self.sample = true;
        Ok(self)
    }

    /// This citation in another output, against the exact snapshot and group
    /// that made this receipt, and marked as it is: what choosing that output
    /// would show and copy. No preview is published and no ticket changes.
    pub fn in_output(
        &self,
        engine: &Engine,
        output: &OutputSpec,
        cancel: &Cancellation,
    ) -> Result<CitationResult, EngineError> {
        let request = CitationRequest {
            output: output.clone(),
            ..self.request.clone()
        };
        let result = engine.cite_resolved(
            &self.context,
            &resolve(&request)?,
            CitableFields::new,
            CitationRepresentations::Clipboard,
            cancel,
        )?;
        if self.sample && result.copy_content(request.items.len()).is_some() {
            sample_marked(result, request.items.len())
        } else {
            Ok(result)
        }
    }
}
/// The sample marker on every representation, as [`PreparedCitation::mark_sample`] binds it.
fn sample_marked(result: CitationResult, items: usize) -> Result<CitationResult, EngineError> {
    if result.copy_content(items).is_none() {
        return Err(error(ErrorCode::BadInput));
    }
    let CitationResult {
        text,
        html,
        rtf,
        mut display,
        outcomes,
        losses,
        notices,
        warnings,
        language,
        destination,
        receipt,
        ..
    } = result;
    let rtf = rtf
        .map(|rtf| {
            // The formatter owns the RTF document. Keep its header and content,
            // and put a plain, visible marker inside its final root brace.
            let rtf = rtf.trim_end();
            let body = rtf
                .strip_suffix('}')
                .filter(|_| rtf.starts_with("{\\rtf1"))
                .ok_or_else(|| error(ErrorCode::Internal))?;
            Ok::<_, EngineError>(format!("{body} {{\\plain [Sample]}}}}"))
        })
        .transpose()?;
    display.nodes.push(DisplayNode {
        blocks: vec![],
        item: None,
        content: vec![DisplayRun {
            text: " [Sample]".into(),
            ..DisplayRun::default()
        }],
    });
    let mut marked = CitationResult::new(
        format!("{text} [Sample]"),
        html.map(|html| format!("{html}<span> [Sample]</span>")),
        rtf,
        display,
        outcomes,
        losses,
        notices,
    )
    .with_warnings(warnings);
    marked.language = language;
    marked.destination = destination;
    marked.receipt = receipt.map(|mut receipt| {
        receipt.content_hash = marked.content_hash.clone();
        receipt.sample = true;
        receipt
    });
    Ok(marked)
}

/// Resolution plus what every citation of a request shares: a key output keeps
/// the order it was given.
fn resolve(request: &CitationRequest) -> Result<crate::outputs::ResolvedRequest, EngineError> {
    let mut resolved = crate::outputs::resolve_request(request)?;
    resolved.request.keep_order |= matches!(
        resolved.request.output,
        OutputSpec::Key { .. } | OutputSpec::Template { .. }
    );
    Ok(resolved)
}
#[derive(Debug, thiserror::Error)]
pub enum CitationCommitError {
    #[error("citation preview changed")]
    PreviewChanged,
    #[error("citation item refused")]
    Refused { item: usize, error: CitationError },
    #[error("citation commit unavailable")]
    Engine(EngineError),
}
impl From<EngineError> for CitationCommitError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}
impl Engine {
    pub fn prepare_citation(
        &self,
        request: &CitationRequest,
        cancel: &Cancellation,
    ) -> Result<PreparedCitation, EngineError> {
        self.prepare_consulting(request, false, cancel)
    }

    pub(crate) fn prepare_picker_citation(
        &self,
        request: &CitationRequest,
        lookup: Option<&Arc<Snapshot>>,
        cancel: &Cancellation,
    ) -> Result<PreparedCitation, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        self.prepare_projected_in_state(
            &state,
            request,
            false,
            (CitableFields::new, CitationRepresentations::Clipboard),
            lookup,
            cancel,
        )
    }
    /// `every_library` when the items were found by key: a lookup by key reads
    /// every library, so each one's health bears on the answer.
    pub fn prepare_consulting(
        &self,
        request: &CitationRequest,
        every_library: bool,
        cancel: &Cancellation,
    ) -> Result<PreparedCitation, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        self.prepare_in_state(&state, request, every_library, CitableFields::new, cancel)
    }

    /// Render a request whose items were resolved against this immutable state.
    pub(super) fn prepare_in_state(
        &self,
        state: &super::State,
        request: &CitationRequest,
        every_library: bool,
        project_fields: FieldProjection,
        cancel: &Cancellation,
    ) -> Result<PreparedCitation, EngineError> {
        self.prepare_projected_in_state(
            state,
            request,
            every_library,
            (project_fields, CitationRepresentations::Clipboard),
            None,
            cancel,
        )
    }

    /// Format the projected fields for a reference pack's reading list or BibTeX.
    pub(super) fn prepare_pack_in_state(
        &self,
        state: &super::State,
        request: &CitationRequest,
        every_library: bool,
        cancel: &Cancellation,
    ) -> Result<super::health::Checked<CitationResult>, EngineError> {
        self.prepare_projected_in_state(
            state,
            request,
            every_library,
            (CitableFields::for_shared_file, CitationRepresentations::ReadingList),
            None,
            cancel,
        )
        .map(PreparedCitation::into_checked)
    }

    fn prepare_projected_in_state(
        &self,
        state: &super::State,
        request: &CitationRequest,
        every_library: bool,
        (project_fields, representations): (FieldProjection, CitationRepresentations),
        lookup: Option<&Arc<Snapshot>>,
        cancel: &Cancellation,
    ) -> Result<PreparedCitation, EngineError> {
        let mut context = super::receipt::CitationContext::capture(state, request);
        let lookup = lookup.filter(|snapshot| request.items.iter().any(|pick| snapshot.get(&pick.item).is_some()));
        let mut held_lookup = None;
        if let Some(lookup) = lookup {
            let revision = context.snapshot.fingerprints().full.clone();
            context.snapshot = Arc::new(
                context
                    .snapshot
                    .merged(lookup, |_| true)
                    .map_err(|_| error(ErrorCode::BadInput))?,
            );
            held_lookup = Some((Arc::clone(lookup), revision));
        }
        let source_health = super::health::SourceHealth::of(
            state
                .libraries
                .values()
                .filter(|library| every_library || context.sources.iter().any(|source| source.library == library.id)),
        );
        let uses_zotero = request.items.iter().any(|pick| {
            state
                .libraries
                .get(&pick.item.library)
                .is_some_and(|library| library.kind == ibis_core::contract::LibraryKind::Zotero)
        });
        if uses_zotero && !state.zotero_ready {
            return Err(error(ErrorCode::SourceUnavailable));
        }
        let snapshot = &context.snapshot;
        // The receipt keeps the output the preset means, and the exact objects
        // it cites: citing it again refuses a changed reference even when its
        // text would come out alike.
        let mut resolved = resolve(request)?;
        let request = &mut resolved.request;
        let libraries: Vec<_> = request.items.iter().map(|pick| pick.item.library.clone()).collect();
        super::bibfile::name_dialect(&mut request.output, || self.bib_dialect(None, None, None, &libraries));
        for pick in &mut request.items {
            let held = |id: &ItemRef| snapshot.get(id).map(|object| object.fingerprints.cite.clone());
            pick.expected_cite = pick.expected_cite.take().or_else(|| held(&pick.item));
            pick.expected_annotation_cite = pick
                .expected_annotation_cite
                .take()
                .or_else(|| pick.annotation.as_ref().and_then(held));
        }
        let result = self.cite_resolved(&context, &resolved, project_fields, representations, cancel)?;
        let prepared = PreparedCitation {
            context,
            zotero_generation: uses_zotero.then_some(state.zotero_generation),
            request: resolved.request,
            result,
            sample: false,
            source_health,
            lookup: held_lookup,
        };
        // Formatting takes time, and a Zotero read can begin or finish during it.
        prepared
            .check_zotero(self.state()?.as_ref())
            .map_err(|_| error(ErrorCode::SourceUnavailable))?;
        Ok(prepared)
    }

    /// What a copy may write now, or why not: the stored request is cited again
    /// against the current library and must give exactly the content that was
    /// shown. A changed or removed reference, a key another record now shares
    /// or a different Zotero shows up as a refusal or a different hash, so no
    /// separate check can drift from what citing does. A publication after
    /// this returns cannot change what was true when it was checked.
    pub fn recite(
        &self,
        prepared: &PreparedCitation,
        cancel: &Cancellation,
    ) -> Result<CitationResult, CitationCommitError> {
        let items = prepared.request.items.len();
        if prepared.result.copy_content(items).is_none() {
            return Err(refusal(&prepared.result));
        }
        let fresh = self.prepare_picker_citation(
            &prepared.request,
            prepared.lookup.as_ref().map(|(snapshot, _)| snapshot),
            cancel,
        )?;
        // Zotero may have become another library with the same contents.
        if fresh.zotero_generation != prepared.zotero_generation {
            return Err(CitationCommitError::PreviewChanged);
        }
        // Check the shown identities and annotation files before any later
        // locator or form refusal from the fresh rendering.
        let checked = ibis_core::citation::check(
            &fresh.context.snapshot,
            Some(&prepared.context.snapshot),
            &prepared.request,
            |_| ibis_core::citation::ItemSupport::ALL,
        )
        .map_err(EngineError::citation)?;
        for (item, (checked, rendered)) in checked.into_iter().zip(&fresh.result.outcomes).enumerate() {
            if let Err(error) = checked {
                return Err(CitationCommitError::Refused { item, error });
            }
            if let ItemOutcome::Refused { item, error } = *rendered {
                return Err(CitationCommitError::Refused { item, error });
            }
        }
        if fresh.result.copy_content(items).is_none() {
            return Err(refusal(&fresh.result));
        }
        let fresh = if prepared.sample { fresh.mark_sample()? } else { fresh };
        if fresh.result.content_hash != prepared.result.content_hash {
            return Err(CitationCommitError::PreviewChanged);
        }
        Ok(fresh.result)
    }
}
impl Engine {
    /// Whether a citation `recite` confirmed still comes from the same ready
    /// Zotero read. Cheap, with no formatting: a copy checks it right before
    /// it writes, because a full read can begin while the copy waits.
    pub fn still_current(&self, prepared: &PreparedCitation) -> Result<(), CitationCommitError> {
        let state = self.state()?;
        prepared.check_zotero(state.as_ref())?;
        let mut snapshot = state.index.snapshot();
        if let Some((_, revision)) = &prepared.lookup {
            if snapshot.fingerprints().full != *revision {
                return Err(CitationCommitError::PreviewChanged);
            }
            snapshot = &prepared.context.snapshot;
        }
        let checks = ibis_core::citation::check(snapshot, Some(&prepared.context.snapshot), &prepared.request, |_| {
            ibis_core::citation::ItemSupport::ALL
        })
        .map_err(EngineError::citation)?;
        for (item, checked) in checks.into_iter().enumerate() {
            if let Err(error) = checked {
                return Err(CitationCommitError::Refused { item, error });
            }
        }
        Ok(())
    }
}
impl PreparedCitation {
    fn check_zotero(&self, state: &super::State) -> Result<(), CitationCommitError> {
        if let Some(expected) = self.zotero_generation {
            if !state.zotero_ready {
                return Err(error(ErrorCode::SourceUnavailable).into());
            }
            if state.zotero_generation != expected {
                return Err(CitationCommitError::PreviewChanged);
            }
        }
        Ok(())
    }
}

fn refusal(result: &CitationResult) -> CitationCommitError {
    result
        .outcomes
        .iter()
        .find_map(|outcome| match outcome {
            ItemOutcome::Refused { item, error } => Some(CitationCommitError::Refused {
                item: *item,
                error: *error,
            }),
            _ => None,
        })
        .unwrap_or(CitationCommitError::PreviewChanged)
}

impl std::fmt::Debug for PreparedCitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedCitation").finish_non_exhaustive()
    }
}

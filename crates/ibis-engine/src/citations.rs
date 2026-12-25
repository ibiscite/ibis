//! Sessions own citation ordering, cancellation, examples and commit validation.
use crate::{Cancellation, Engine, PreparedCitation};
use ibis_core::contract::*;
use ibis_os::sync::MutexExt;
use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Engine(EngineError),
    WriterRefused(crate::libreoffice::Refusal),
    Presented(Problem),
    SharedCitationKey { key: String },
    SnapshotChanged,
    Cancelled,
    CitationTooLarge,
    NotPrepared,
}
impl From<ErrorCode> for SessionError {
    fn from(value: ErrorCode) -> Self {
        Self::Engine(value.into())
    }
}
impl From<EngineError> for SessionError {
    fn from(value: EngineError) -> Self {
        Self::Engine(value)
    }
}
impl From<CitationError> for SessionError {
    fn from(value: CitationError) -> Self {
        Self::Presented(value.problem())
    }
}
impl SessionError {
    pub fn problem(&self) -> Problem {
        match self {
            Self::Engine(error) => (*error).into(),
            Self::WriterRefused(_) => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken).into(),
            Self::Presented(problem) => problem.clone(),
            Self::SharedCitationKey { key } => {
                let mut problem = CitationError::AmbiguousKey.problem();
                problem.info.message.id = "app-command-shared-citation-key".into();
                problem.info = problem.info.argument("key", key.clone());
                problem
            }
            Self::SnapshotChanged | Self::NotPrepared => CitationError::ChangedItem.problem(),
            Self::Cancelled => EngineError::new(ErrorCode::Cancelled).into(),
            Self::CitationTooLarge => {
                let mut problem = CitationError::TooManyItems.problem();
                problem.info.message.id = "app-command-citation-too-large".into();
                problem
            }
        }
    }
}
impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::catalogue::problem(
            &self.problem(),
            crate::catalogue::Audience::App,
        ))
    }
}
impl std::error::Error for SessionError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(u64);
impl SessionId {
    pub const PICKER: Self = Self(0);
}
const MAX_SESSIONS: usize = 65;
#[derive(Default)]
pub(crate) struct Registry {
    sessions: Mutex<BTreeMap<SessionId, Arc<SessionState>>>,
    next: AtomicU64,
}
type PreparedSlot = Option<(String, Arc<PreparedCitation>, OutputSpec)>;

#[derive(Default)]
struct SessionState {
    closed: AtomicBool,
    pending: Mutex<BTreeMap<u64, Cancellation>>,
    prepared: Mutex<PreparedSlot>,
    latest_preview: Mutex<(u64, Cancellation)>,
    latest_details: Mutex<Cancellation>,
}
struct Worker {
    engine: Engine,
    state: Arc<SessionState>,
}
impl std::ops::Deref for Worker {
    type Target = SessionState;
    fn deref(&self) -> &SessionState {
        &self.state
    }
}
static TICKETS: AtomicU64 = AtomicU64::new(1);
pub(crate) fn draft_request(draft: Draft) -> Result<CitationRequest, SessionError> {
    let Draft {
        items,
        output,
        keep_order,
        form,
        input_language,
        output_locale,
    } = draft;
    ibis_core::citation::check_item_limit(items.len())?;
    // Bound raw native field input before constructing rich text.
    // The engine owns its own rich-text accounting and validation.
    let bytes = items
        .iter()
        .flat_map(|item| {
            [
                item.locator.as_ref().map(|locator| locator.value.as_str()),
                item.prefix.as_deref(),
                item.suffix.as_deref(),
            ]
        })
        .flatten()
        .fold(0_usize, |sum, text| sum.saturating_add(text.len()));
    if bytes > ibis_core::syntax::MAX_CITATION_BYTES {
        return Err(SessionError::CitationTooLarge);
    }
    let literal = |text: Option<String>| {
        text.filter(|text| !text.is_empty())
            .into_iter()
            .map(|text| TextRun {
                text,
                ..TextRun::default()
            })
            .collect()
    };
    // The engine writes each form in the output's own way, a narrative
    // BibLaTeX citation as \textcite included; the picker only asks.
    let items: Vec<_> = items
        .into_iter()
        .map(|item| CitationItem {
            expected_cite: Some(item.cite),
            form: item.form.filter(|form| *form != CitationForm::Normal),
            locator: item.locator,
            prefix: literal(item.prefix),
            suffix: literal(item.suffix),
            ..CitationItem::new(item.id)
        })
        .collect();
    Ok(CitationRequest {
        items,
        keep_order: keep_order || matches!(&output, OutputSpec::Key { .. } | OutputSpec::Template { .. }),
        output,
        form,
        input_language,
        strict: false,
        output_locale,
    })
}

pub struct Citations<'a> {
    engine: &'a Engine,
}
/// A place in a session's queue for one citation, taken when a transport
/// accepts the request and before its worker reads it, so the session's order
/// is the order requests arrived. Dropping it cancels the citation.
pub struct ReservedCitation {
    worker: Worker,
    reserved: u64,
}
impl std::fmt::Debug for ReservedCitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReservedCitation").finish_non_exhaustive()
    }
}
impl ReservedCitation {
    /// Prepare the reserved citation, unless the session closed or the
    /// reservation was cancelled first.
    pub fn prepare(
        &self,
        request: &CitationRequest,
        every_library: bool,
    ) -> Result<Arc<PreparedCitation>, EngineError> {
        let cancel = self
            .worker
            .pending
            .recover_lock()
            .get(&self.reserved)
            .cloned()
            .ok_or_else(|| EngineError::new(ErrorCode::Cancelled))?;
        cancel.check()?;
        if self.worker.closed.load(Ordering::Acquire) {
            return Err(EngineError::new(ErrorCode::Cancelled));
        }
        let citation = Arc::new(self.worker.engine.prepare_consulting(request, every_library, &cancel)?);
        cancel.check()?;
        if self.worker.closed.load(Ordering::Acquire) {
            return Err(EngineError::new(ErrorCode::Cancelled));
        }
        Ok(citation)
    }
}
impl Drop for ReservedCitation {
    fn drop(&mut self) {
        if let Some(cancel) = self.worker.pending.recover_lock().remove(&self.reserved) {
            cancel.cancel();
        }
    }
}
pub struct CitationTask<T>(Box<dyn FnOnce() -> Result<T, SessionError> + Send>);
impl<T> CitationTask<T> {
    pub fn run(self) -> Result<T, SessionError> {
        (self.0)()
    }
}
impl Engine {
    pub fn citations(&self) -> Citations<'_> {
        Citations { engine: self }
    }
}
impl Citations<'_> {
    fn worker(&self, id: SessionId) -> Result<Worker, SessionError> {
        let mut sessions = self.engine.shared.citations.sessions.recover_lock();
        let state = if id == SessionId::PICKER {
            sessions.entry(id).or_default().clone()
        } else {
            sessions.get(&id).cloned().ok_or(SessionError::SnapshotChanged)?
        };
        if state.closed.load(Ordering::Acquire) {
            return Err(SessionError::Cancelled);
        }
        Ok(Worker {
            engine: self.engine.clone(),
            state,
        })
    }
    pub fn open(&self) -> Result<SessionId, SessionError> {
        let mut sessions = self.engine.shared.citations.sessions.recover_lock();
        // Reserve one registry slot for the picker, even before its first use.
        if sessions.keys().filter(|id| **id != SessionId::PICKER).count() >= MAX_SESSIONS - 1 {
            return Err(ErrorCode::ResourceLimit.into());
        }
        let id = SessionId(self.engine.shared.citations.next.fetch_add(1, Ordering::Relaxed) + 1);
        sessions.insert(id, Arc::default());
        Ok(id)
    }
    pub fn close(&self, id: SessionId) {
        if let Some(state) = self.engine.shared.citations.sessions.recover_lock().remove(&id) {
            state.closed.store(true, Ordering::Release);
            for cancel in state.pending.recover_lock().values() {
                cancel.cancel();
            }
            state.latest_preview.recover_lock().1.cancel();
            state.latest_details.recover_lock().cancel();
            Worker {
                engine: self.engine.clone(),
                state,
            }
            .invalidate();
        }
    }
    pub fn invalidate(&self, id: SessionId) {
        if let Ok(worker) = self.worker(id) {
            worker.invalidate();
        }
    }
    /// Reserve a citation in session `id`. One-shot cite requests finish
    /// independently; only previews supersede previews.
    pub fn reserve(&self, id: SessionId, cancel: Cancellation) -> Result<ReservedCitation, SessionError> {
        let worker = self.worker(id)?;
        let reserved = TICKETS.fetch_add(1, Ordering::Relaxed);
        {
            let mut pending = worker.pending.recover_lock();
            if worker.closed.load(Ordering::Acquire) {
                return Err(SessionError::Cancelled);
            }
            if pending.len() >= 64 {
                return Err(ErrorCode::ResourceLimit.into());
            }
            pending.insert(reserved, cancel.child());
        }
        Ok(ReservedCitation { worker, reserved })
    }
    pub fn preview(
        &self,
        id: SessionId,
        draft: Draft,
        cancel: Cancellation,
    ) -> Result<CitationTask<Preview>, SessionError> {
        self.preview_with_lookup(id, draft, None, cancel)
    }

    pub(crate) fn preview_with_lookup(
        &self,
        id: SessionId,
        draft: Draft,
        lookup: Option<Arc<Snapshot>>,
        cancel: Cancellation,
    ) -> Result<CitationTask<Preview>, SessionError> {
        let worker = self.worker(id)?;
        let reserved = worker.reserve_preview_with(cancel);
        Ok(CitationTask(Box::new(move || {
            worker.preview_for(reserved, draft, lookup.as_ref())
        })))
    }
    pub fn forms(
        &self,
        id: SessionId,
        ticket: &str,
        hash: &str,
        item: usize,
        cancel: Cancellation,
    ) -> Result<CitationTask<FormDetails>, SessionError> {
        let worker = self.worker(id)?;
        worker.admit_example(ticket, hash, &cancel)?;
        let (ticket, hash) = (ticket.to_owned(), hash.to_owned());
        Ok(CitationTask(Box::new(move || {
            worker.details(&ticket, &hash, item, &cancel)
        })))
    }
    pub fn commit(&self, id: SessionId, ticket: &str, hash: &str) -> Result<CheckedCitation, SessionError> {
        self.worker(id)?.recite(ticket, hash)
    }
    pub fn prepared(&self, id: SessionId, ticket: &str, hash: &str) -> Result<Arc<PreparedCitation>, SessionError> {
        let worker = self.worker(id)?;
        let slot = worker.prepared.recover_lock();
        let (current, citation, _) = slot.as_ref().ok_or(SessionError::SnapshotChanged)?;
        if current != ticket || citation.result().content_hash.as_str() != hash {
            return Err(SessionError::SnapshotChanged);
        }
        worker
            .preview_cancellation(ticket.parse().map_err(|_| SessionError::SnapshotChanged)?)?
            .check()?;
        Ok(citation.clone())
    }
}
impl Worker {
    fn reserve_preview(&self) -> u64 {
        self.reserve_preview_with(Cancellation::default())
    }
    fn reserve_preview_with(&self, cancel: Cancellation) -> u64 {
        let mut latest = self.latest_preview.recover_lock();
        let request = TICKETS.fetch_add(1, Ordering::Relaxed);
        let cancel = cancel.child();
        // A superseded command can acquire the library after its replacement.
        // Give it an unpublished ticket without cancelling the current worker.
        if cancel.is_cancelled() || self.closed.load(Ordering::Acquire) {
            return request;
        }
        latest.1.cancel();
        self.latest_details.recover_lock().cancel();
        *latest = (request, cancel);
        request
    }
    fn preview_cancellation(&self, reservation: u64) -> Result<Cancellation, SessionError> {
        let latest = self.latest_preview.recover_lock();
        if latest.0 != reservation || self.closed.load(Ordering::Acquire) {
            return Err(SessionError::Cancelled);
        }
        Ok(latest.1.clone())
    }

    fn preview_for(
        &self,
        reservation: u64,
        draft: Draft,
        lookup: Option<&Arc<Snapshot>>,
    ) -> Result<Preview, SessionError> {
        // The worker shares this token with the engine and QuickJS interrupt handler.
        let cancel = self.preview_cancellation(reservation)?;
        let request = draft_request(draft)?;
        let citation = self
            .engine
            .prepare_picker_citation(&request, lookup, &cancel)
            .map_err(SessionError::from)?;
        let original_output = citation.request_output().clone();
        let result = citation.result();
        if result.copy_content(request.items.len()).is_none() {
            let refused = |wanted: CitationError| {
                result.outcomes.iter().find_map(|outcome| match outcome {
                    ItemOutcome::Refused { item, error } if *error == wanted => Some(*item),
                    _ => None,
                })
            };
            // A key another record also has is named, so the picker can say what to rename.
            if let Some(key) = refused(CitationError::AmbiguousKey).and_then(|item| self.citation_key(&request, item)) {
                return Err(SessionError::SharedCitationKey { key });
            }
            if let Some(item) = refused(CitationError::UnsupportedForm) {
                let mut failure = CitationError::UnsupportedForm.problem();
                let form = request.items[item].form.unwrap_or(request.form);
                let label = crate::catalogue::text(&crate::catalogue::id("form", form), None, &[]).unwrap_or_default();
                failure.info = failure
                    .info
                    .for_citation_item(item, request.items[item].item.clone())
                    .argument("form", label)
                    .argument(
                        "reference",
                        crate::catalogue::text("app-reference-number", None, &[("number", &(item + 1).to_string())])
                            .unwrap_or_default(),
                    )
                    .argument(
                        "output",
                        crate::outputs::named(&request.output).map_or_else(
                            || crate::catalogue::text("mcp-output-name", None, &[]).unwrap_or_default(),
                            |output| output.name.clone(),
                        ),
                    );
                let mut preview = self.publish_preview(reservation, citation, original_output)?;
                preview.failure = Some(failure);
                return Ok(preview);
            }
            return Err(result
                .outcomes
                .iter()
                .find_map(|outcome| match outcome {
                    ItemOutcome::Refused { item, error } => {
                        let mut problem = error.problem();
                        if let Some(entry) = request.items.get(*item) {
                            problem.info = problem.info.for_citation_item(*item, entry.item.clone());
                        }
                        Some(SessionError::Presented(problem))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| SessionError::from(CitationError::FormatterUnavailable)));
        }
        self.publish_preview(reservation, citation, original_output)
    }
    fn citation_key(&self, request: &CitationRequest, item: usize) -> Option<String> {
        let snapshot = self.engine.snapshot().ok()?;
        let LibraryObject::Record(record) = &snapshot.get(&request.items.get(item)?.item)?.object else {
            return None;
        };
        record.citation_key().ok().flatten().map(str::to_owned)
    }
    fn publish_preview(
        &self,
        reservation: u64,
        citation: PreparedCitation,
        original_output: OutputSpec,
    ) -> Result<Preview, SessionError> {
        let mut slot = self.prepared.recover_lock();
        self.preview_cancellation(reservation)?
            .check()
            .map_err(SessionError::from)?;
        let result = citation.result();
        let preview = Preview {
            ticket: reservation.to_string(),
            content_hash: result.content_hash.as_str().to_owned(),
            text: result.text.clone(),
            warnings: citation_warnings_named(&citation),
            display: result.display.clone(),
            failure: None,
        };
        *slot = Some((preview.ticket.clone(), Arc::new(citation), original_output));
        Ok(preview)
    }
    fn replace_formatting(slot: &Mutex<Cancellation>, cancel: &Cancellation) -> Result<(), SessionError> {
        let mut current = slot.recover_lock();
        cancel.check().map_err(SessionError::from)?;
        current.cancel();
        *current = cancel.clone();
        Ok(())
    }

    /// Admit read-only work on the latest prepared preview. It replaces the
    /// examples still running, and a newer preview stops it.
    fn admit_example(&self, ticket: &str, hash: &str, cancel: &Cancellation) -> Result<(), SessionError> {
        let prepared = self.prepared.recover_lock();
        let latest = self.latest_preview.recover_lock();
        if latest.0.to_string() != ticket
            || !prepared
                .as_ref()
                .is_some_and(|(id, citation, _)| id == ticket && citation.result().content_hash.as_str() == hash)
        {
            return Err(SessionError::SnapshotChanged);
        }
        latest.1.check()?;
        Self::replace_formatting(&self.latest_details, cancel)
    }
    /// The prepared preview `ticket` names, while it is still the latest one,
    /// checked under the preview's identity lock so a replacement cannot pass
    /// between this check and the examples' start.
    fn held(
        &self,
        ticket: &str,
        hash: &str,
        cancel: &Cancellation,
    ) -> Result<(u64, Arc<PreparedCitation>, OutputSpec), SessionError> {
        let (reservation, citation, original_output): (u64, _, _) = {
            let slot = self.prepared.recover_lock();
            let (current, citation, output) = slot.as_ref().ok_or(SessionError::SnapshotChanged)?;
            if current != ticket || citation.result().content_hash.as_str() != hash {
                return Err(SessionError::SnapshotChanged);
            }
            (
                ticket.parse().map_err(|_| SessionError::SnapshotChanged)?,
                Arc::clone(citation),
                output.clone(),
            )
        };
        let latest = self.latest_preview.recover_lock();
        if latest.0 != reservation || self.closed.load(Ordering::Acquire) {
            return Err(SessionError::Cancelled);
        }
        latest.1.check().map_err(SessionError::from)?;
        cancel.check()?;
        Ok((reservation, citation, original_output))
    }
    fn details(
        &self,
        ticket: &str,
        hash: &str,
        item: usize,
        cancel: &Cancellation,
    ) -> Result<FormDetails, SessionError> {
        let (reservation, citation, original_output) = self.held(ticket, hash, cancel)?;
        // A numbered style writes reference entries, which have no name forms.
        let entry = citation.result().notices.contains(&Notice::ReferenceEntry);
        let bare_keys = matches!(
            &original_output,
            OutputSpec::Key {
                syntax, ..
            } if syntax == "keys"
        );
        let textcite = matches!(&original_output, OutputSpec::Key { syntax, command } if syntax == "biblatex" && command.as_deref() == Some("textcite"));
        let mut forms = Vec::new();
        for (wire, form) in CitationForm::ALL.into_iter().map(|form| (form, form)) {
            cancel.check().map_err(SessionError::from)?;
            let semantic_reason = if entry {
                Some(FormUnavailable::Entries)
            } else if bare_keys {
                Some(FormUnavailable::KeysOnly)
            } else if textcite && form == CitationForm::Normal {
                Some(FormUnavailable::Textcite)
            } else {
                None
            };
            if let Some(reason) = semantic_reason {
                forms.push(FormOption {
                    form: wire,
                    example: None,
                    reason: Some(reason),
                });
                continue;
            }
            let result = citation
                .form_example(&self.engine, &original_output, item, form, cancel)
                .map_err(SessionError::from)?;
            let supported = result.outcomes.contains(&ItemOutcome::Rendered { item });
            // Refused in a group, a form may still work for this reference alone.
            let alone = !supported
                && result.outcomes.len() > 1
                && citation
                    .form_alone(&self.engine, &original_output, item, form, cancel)
                    .map_err(SessionError::from)?;
            forms.push(FormOption {
                form: wire,
                example: supported.then(|| {
                    let example = if result.outcomes.len() == 1 {
                        result.text
                    } else {
                        result
                            .display
                            .nodes
                            .iter()
                            .filter(|node| node.item == Some(item))
                            .flat_map(|node| &node.content)
                            .map(|run| run.text.as_str())
                            .collect()
                    };
                    if example.chars().count() > 256 {
                        format!("{}…", example.chars().take(255).collect::<String>())
                    } else {
                        example
                    }
                }),
                reason: (!supported).then_some(if alone {
                    FormUnavailable::CitedAlone
                } else {
                    FormUnavailable::Output
                }),
            });
        }
        self.preview_cancellation(reservation)?
            .check()
            .map_err(SessionError::from)?;
        cancel.check().map_err(SessionError::from)?;
        Ok(FormDetails { forms })
    }
    fn invalidate(&self) {
        self.reserve_preview();
        *self.prepared.recover_lock() = None;
    }
    /// Cite the shown citation again for a copy. This can wait for the
    /// formatter, so it holds no lock and its caller keeps it off the main thread.
    fn recite(&self, ticket: &str, hash: &str) -> Result<CheckedCitation, SessionError> {
        let citation = {
            let prepared = self.prepared.recover_lock();
            let (current, citation, _) = prepared.as_ref().ok_or(SessionError::SnapshotChanged)?;
            if current != ticket || citation.result().content_hash.as_str() != hash {
                return Err(SessionError::SnapshotChanged);
            }
            Arc::clone(citation)
        };
        // A newer preview cancels this one's work, a copy's included.
        let cancel = self.preview_cancellation(ticket.parse().map_err(|_| SessionError::SnapshotChanged)?)?;
        let snapshot = self.engine.snapshot()?.fingerprints().cite.clone();
        let result = self.engine.recite(&citation, &cancel).map_err(|error| match error {
            crate::CitationCommitError::Engine(error) => SessionError::from(error),
            _ => SessionError::SnapshotChanged,
        })?;
        if self.engine.snapshot()?.fingerprints().cite != snapshot {
            return Err(SessionError::SnapshotChanged);
        }
        Ok(CheckedCitation {
            ticket: ticket.to_owned(),
            citation,
            result,
            session: self.state.clone(),
            owner: Arc::downgrade(&self.engine.shared),
            snapshot,
            cancel,
        })
    }
}
/// What the citation could not say in full, each with the reference it is
/// about, named in its words by key or title.
fn citation_warnings_named(citation: &PreparedCitation) -> Vec<CitedWarning> {
    let labels: Vec<_> = (0..citation.items().len())
        .map(|item| citation.item_label(item))
        .collect();
    citation_warnings(citation.result(), &labels)
}
/// `labels` names each cited reference by key or title. Two references can
/// share a key across libraries, so a shared name also says which one it is.
fn citation_warnings(result: &CitationResult, labels: &[Option<String>]) -> Vec<CitedWarning> {
    use crate::catalogue;
    let name = |item: usize| match labels.get(item).cloned().flatten() {
        Some(label) if labels.iter().filter(|other| other.as_ref() == Some(&label)).count() > 1 => {
            format!("{label} (reference {})", item + 1)
        }
        Some(label) => label,
        None => format!("Reference {}", item + 1),
    };
    let warning = |item: Option<usize>, id: String, args: &[(&str, String)]| CitedWarning {
        item,
        message: Message {
            id,
            args: args
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
            context: None,
        },
    };
    let mut warnings = vec![];
    for each in &result.warnings {
        warnings.push(warning(
            Some(each.item),
            catalogue::id("warning", each.code),
            &[("reference", name(each.item))],
        ));
    }
    if result.notices.contains(&Notice::YearSuffixWithheld) {
        warnings.push(warning(None, catalogue::id("notice", Notice::YearSuffixWithheld), &[]));
    }
    for loss in &result.losses {
        let what = catalogue::text(&catalogue::id("loss", loss.field), None, &[]).unwrap_or_default();
        // `.named` says which reference, in the catalogue's own words.
        let reference = loss.item.map(|item| ("reference", name(item)));
        let args: Vec<_> = [("what", what)].into_iter().chain(reference).collect();
        warnings.push(warning(loss.item, "app-loss".into(), &args));
    }
    warnings
}

/// Checked content retains both immutable receipt identity and the owning session.
pub struct CheckedCitation {
    snapshot: Fingerprint,
    cancel: Cancellation,
    ticket: String,
    citation: Arc<PreparedCitation>,
    result: CitationResult,
    session: Arc<SessionState>,
    owner: std::sync::Weak<crate::service::Shared>,
}
impl CheckedCitation {
    pub fn result(&self) -> &CitationResult {
        &self.result
    }
    pub fn citation(&self) -> &PreparedCitation {
        &self.citation
    }
    /// Hold this guard on the main thread through writing. Reservation cannot pass it.
    pub fn check<'a>(&'a self, engine: &Engine) -> Result<CheckedContent<'a>, SessionError> {
        if !self
            .owner
            .upgrade()
            .is_some_and(|owner| Arc::ptr_eq(&owner, &engine.shared))
        {
            return Err(SessionError::SnapshotChanged);
        }
        self.cancel.check()?;
        if self.session.closed.load(Ordering::Acquire) {
            return Err(SessionError::SnapshotChanged);
        }
        let held = self.session.prepared.recover_lock();
        let current = self.session.latest_preview.recover_lock();
        if current.0.to_string() != self.ticket
            || !held
                .as_ref()
                .is_some_and(|(id, citation, _)| id == &self.ticket && Arc::ptr_eq(citation, &self.citation))
        {
            return Err(SessionError::SnapshotChanged);
        }
        current.1.check()?;
        self.cancel.check()?;
        engine
            .still_current(&self.citation)
            .map_err(|_| SessionError::SnapshotChanged)?;
        if self.session.closed.load(Ordering::Acquire) || engine.snapshot()?.fingerprints().cite != self.snapshot {
            return Err(SessionError::SnapshotChanged);
        }
        Ok(CheckedContent {
            checked: self,
            _prepared: held,
            _latest: current,
        })
    }
}
pub struct CheckedContent<'a> {
    checked: &'a CheckedCitation,
    _prepared: MutexGuard<'a, PreparedSlot>,
    _latest: MutexGuard<'a, (u64, Cancellation)>,
}
impl CheckedContent<'_> {
    pub fn content(&self) -> ClipboardContent<'_> {
        let result = &self.checked.result;
        ClipboardContent::new(&result.text, result.html.as_deref(), result.rtf.as_deref())
    }
}

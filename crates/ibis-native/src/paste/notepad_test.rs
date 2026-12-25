//! Notepad lifecycle and activation for the Windows paste test run by hand.

use std::process::Child;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use super::queries::{QueryFailure, QueryWorker};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum QueryStep {
    #[default]
    Scheduled,
    Automation,
    ElementFromHandle,
    EditorCondition,
    FindEditors,
    ClassifyEditors,
    SetFocus,
    FocusedElement,
    CompareFocus,
    ValidateClassic,
    Identity,
    Password,
    ReadDocument,
}

/// Retain progress on the query's own worker, including after its caller times
/// out. Busy readiness probes must not erase the stalled call's last sub-step.
#[derive(Default)]
pub(crate) struct Query {
    worker: QueryWorker,
    step: Arc<Mutex<QueryStep>>,
}

impl Query {
    pub fn run<T: Send + 'static>(
        &self,
        limit: Duration,
        query: impl FnOnce(&dyn Fn(QueryStep)) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let progress = self.step.clone();
        let started = Arc::new(AtomicBool::new(false));
        let query_started = started.clone();
        self.worker
            .run_result(limit, move || {
                let step = |step| *progress.lock().unwrap_or_else(|error| error.into_inner()) = step;
                step(QueryStep::Scheduled);
                query_started.store(true, Ordering::Release);
                query(&step).map_err(|failure| Failure {
                    query_step: Some(*progress.lock().unwrap_or_else(|error| error.into_inner())),
                    ..failure
                })
            })
            .unwrap_or_else(|error| {
                Err(Failure {
                    code: match error {
                        QueryFailure::Spawn(code) => code,
                        _ => None,
                    },
                    query_step: Some(if error != QueryFailure::Busy && !started.load(Ordering::Acquire) {
                        // No call on this attempt began. A previous completed
                        // query's sub-step would misidentify a spawn/scheduling failure.
                        QueryStep::Scheduled
                    } else {
                        *self.step.lock().unwrap_or_else(|error| error.into_inner())
                    }),
                    query_error: Some(error),
                    ..Failure::new(Stage::Query)
                })
            })
    }
}

/// Only portable values cross UI Automation query threads. An absent or
/// implausible provider identity can never identify the synthetic editor.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct EditorIdentity {
    pub process: u32,
    runtime: Vec<i32>,
}

impl EditorIdentity {
    pub fn new(process: u32, runtime: Vec<i32>) -> Option<Self> {
        (process != 0 && !runtime.is_empty() && runtime.len() <= 128).then_some(Self { process, runtime })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorKind {
    ModernDocument,
    ClassicRootEdit,
}

/// Retain the positive classification selected with this immutable identity.
/// Neither the descriptor nor the identity is included in diagnostics.
#[derive(Clone)]
pub(crate) struct CapturedEditor {
    pub identity: EditorIdentity,
    pub kind: EditorKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QualificationPhase {
    InitialEmpty,
    BeforeSend,
    Readback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Query,
    Automation,
    Window,
    Document,
    Foreground,
    Editor,
    Identity,
    Focus,
    Password,
    Pattern,
    Range,
    Read,
    NotEmpty,
    Input,
    Readback,
}

/// Fixed classifications only: never retain provider messages or text here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    pub stage: Stage,
    pub code: Option<i32>,
    pub query_step: Option<QueryStep>,
    pub query_error: Option<QueryFailure>,
    pub owned: Option<bool>,
    pub focused: Option<bool>,
    pub editor_kind: Option<EditorKind>,
    pub phase: Option<QualificationPhase>,
    pub text_pattern_available: Option<bool>,
    pub native_handle_present: Option<bool>,
    pub legacy_pattern_available: Option<bool>,
}

impl Failure {
    pub const fn new(stage: Stage) -> Self {
        Self {
            stage,
            code: None,
            query_step: None,
            query_error: None,
            owned: None,
            focused: None,
            editor_kind: None,
            phase: None,
            text_pattern_available: None,
            native_handle_present: None,
            legacy_pattern_available: None,
        }
    }

    fn context(self, kind: EditorKind, phase: QualificationPhase) -> Self {
        Self {
            editor_kind: Some(kind),
            phase: Some(phase),
            ..self
        }
    }

    /// An unavailable or timed-out diagnostic query cannot replace the error.
    pub fn with_capabilities(self, values: Option<(Option<bool>, Option<bool>)>) -> Self {
        let Some((text_pattern_available, native_handle_present)) = values else {
            return self;
        };
        Self {
            text_pattern_available,
            native_handle_present,
            ..self
        }
    }

    pub fn with_legacy(self, available: Option<bool>) -> Self {
        Self {
            legacy_pattern_available: available,
            ..self
        }
    }
}

pub(crate) struct Reading {
    pub editor: EditorIdentity,
    pub text: String,
}

pub(crate) fn read_document(
    kind: EditorKind,
    modern: impl FnOnce() -> Result<String, Failure>,
    classic: impl FnOnce() -> Result<String, Failure>,
) -> Result<String, Failure> {
    match kind {
        EditorKind::ModernDocument => modern(),
        EditorKind::ClassicRootEdit => classic(),
    }
}

/// UIA can substitute an empty default for an unsupported raw property. The
/// actual, positively supported MSAA getter must agree before it is accepted.
pub(crate) fn legacy_value(
    available: Option<bool>,
    text_role: bool,
    protected: bool,
    raw: impl FnOnce() -> Result<String, Failure>,
    actual: impl FnOnce() -> Result<String, Failure>,
) -> Result<String, Failure> {
    (|| {
        if available != Some(true) {
            return Err(Failure::new(Stage::Pattern));
        }
        if protected {
            return Err(Failure::new(Stage::Password));
        }
        if !text_role {
            return Err(Failure::new(Stage::Editor));
        }
        let raw = raw()?;
        if raw != actual()? {
            return Err(Failure::new(Stage::Read));
        }
        Ok(raw)
    })()
    .map_err(|failure| failure.with_legacy(available))
}

#[derive(Clone, Copy)]
pub(crate) enum CandidateKind {
    ModernDocument,
    ClassicRootEdit,
    Other,
}

pub(crate) struct Candidate {
    pub kind: Option<CandidateKind>,
    pub editor: Option<EditorIdentity>,
}

/// Native discovery supplies positive semantic/structural evidence. A first
/// text-field match is not itself a document identity.
pub(crate) fn select_document(candidates: &[Candidate]) -> Result<CapturedEditor, Failure> {
    let mut selected = None;
    for candidate in candidates {
        let kind = match candidate.kind {
            Some(CandidateKind::Other) => continue,
            None => return Err(Failure::new(Stage::Editor)),
            Some(CandidateKind::ModernDocument) => EditorKind::ModernDocument,
            Some(CandidateKind::ClassicRootEdit) => EditorKind::ClassicRootEdit,
        };
        let editor = candidate.editor.as_ref().ok_or(Failure::new(Stage::Identity))?;
        if selected
            .replace(CapturedEditor {
                identity: editor.clone(),
                kind,
            })
            .is_some()
        {
            return Err(Failure::new(Stage::Editor));
        }
    }
    selected.ok_or(Failure::new(Stage::Editor))
}

/// Readbacks are never inferred from successful input injection.
pub(crate) fn qualify_paste(
    editor: &CapturedEditor,
    expected: &str,
    limit: Duration,
    read: impl Fn(&EditorIdentity) -> Result<Reading, Failure>,
    prepare: impl FnOnce() -> Result<(), Failure>,
    paste: impl FnOnce(&dyn Fn() -> bool) -> bool,
) -> Result<(), Failure> {
    let checked = |phase| {
        let reading = read(&editor.identity).map_err(|failure| failure.context(editor.kind, phase))?;
        if reading.editor != editor.identity {
            return Err(Failure {
                focused: Some(false),
                ..Failure::new(Stage::Identity)
            }
            .context(editor.kind, phase));
        }
        Ok(reading.text)
    };
    let await_text = |wanted: &str, stage, phase| {
        let mut last = Failure::new(stage).context(editor.kind, phase);
        wait_for(limit, || match checked(phase) {
            Ok(text) if text == wanted => Some(()),
            Ok(_) => {
                last = Failure {
                    owned: Some(true),
                    focused: Some(true),
                    ..Failure::new(stage)
                }
                .context(editor.kind, phase);
                None
            }
            Err(failure) => {
                last = failure;
                None
            }
        })
        .ok_or(last)
    };
    await_text("", Stage::NotEmpty, QualificationPhase::InitialEmpty)?;
    prepare().map_err(|failure| failure.context(editor.kind, QualificationPhase::BeforeSend))?;
    let refused = std::cell::Cell::new(None);
    if !paste(&|| match checked(QualificationPhase::BeforeSend) {
        Ok(text) if text.is_empty() => true,
        Ok(_) => {
            refused.set(Some(
                Failure {
                    owned: Some(true),
                    focused: Some(true),
                    ..Failure::new(Stage::NotEmpty)
                }
                .context(editor.kind, QualificationPhase::BeforeSend),
            ));
            false
        }
        Err(failure) => {
            refused.set(Some(failure));
            false
        }
    }) {
        return Err(refused
            .get()
            .unwrap_or(Failure::new(Stage::Input).context(editor.kind, QualificationPhase::BeforeSend)));
    }
    await_text(expected, Stage::Readback, QualificationPhase::Readback)
}

pub(crate) fn wait_for<T>(limit: Duration, mut condition: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(value) = condition() {
            return Some(value);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
}

/// Keep stable process handles, never infer ownership from a PID or HWND.
/// Even the launcher may restore unrelated documents, so neither process is
/// known to be exclusive to this test. Dropping a Child does not terminate it.
pub(crate) struct Session<P> {
    pub launcher: Child,
    pub process: Option<P>,
}

impl<P> Drop for Session<P> {
    fn drop(&mut self) {
        let _ = self.launcher.try_wait();
    }
}

/// Each attempt must wait for activation to complete before trying ALT.
/// Focus recovery runs after activation, including when ALT entered menu mode.
pub(crate) fn activate(
    limit: Duration,
    mut request: impl FnMut(),
    in_front: impl Fn() -> bool,
    tap_alt: impl FnOnce(),
    focus_document: impl FnOnce(bool),
) -> bool {
    request();
    let used_alt = wait_for(limit, || in_front().then_some(())).is_none();
    if used_alt {
        tap_alt();
        request();
        if wait_for(limit, || in_front().then_some(())).is_none() {
            return false;
        }
    }
    focus_document(used_alt);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_readiness_queries_keep_the_timed_out_calls_progress() {
        let worker = Query::default();
        let (started, observed) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (finished, done) = std::sync::mpsc::channel();
        let failure = worker
            .run(Duration::ZERO, move |progress| {
                progress(QueryStep::FindEditors);
                started.send(()).unwrap();
                let _ = held.recv();
                let _ = finished.send(());
                Ok(())
            })
            .expect_err("a blocked provider cannot complete within the caller deadline");
        assert_eq!(failure.stage, Stage::Query);
        assert_eq!(failure.query_error, Some(QueryFailure::Timeout));
        observed.recv_timeout(Duration::from_secs(30)).unwrap();
        let busy = worker
            .run(Duration::ZERO, |_| -> Result<(), Failure> {
                panic!("a busy probe must not start or replace progress")
            })
            .expect_err("the timed-out call still holds the permit");
        assert_eq!(busy.stage, Stage::Query);
        assert_eq!(busy.query_error, Some(QueryFailure::Busy));
        assert_eq!(busy.query_step, Some(QueryStep::FindEditors));
        drop(release);
        done.recv_timeout(Duration::from_secs(30)).unwrap();

        let disconnected = Query::default()
            .run(Duration::from_secs(30), |progress| -> Result<(), Failure> {
                progress(QueryStep::FocusedElement);
                panic!("synthetic provider panic")
            })
            .expect_err("a panicking query disconnects its receiver");
        assert_eq!(disconnected.query_error, Some(QueryFailure::Disconnected));
        assert_eq!(disconnected.query_step, Some(QueryStep::FocusedElement));
    }
}

//! Test-only Notepad lifecycle and activation, also exercised without Windows.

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

/// The adapter and consumer scenarios use the same per-kind dispatch.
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

/// The real Windows test and portable consumer regressions share this exact
/// sequence. Readbacks are never inferred from successful input injection.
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
    use std::cell::Cell;
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    fn editor(id: i32) -> EditorIdentity {
        EditorIdentity::new(7, vec![42, id]).unwrap_or_else(|| panic!("synthetic editor identity"))
    }

    fn captured(id: i32) -> CapturedEditor {
        CapturedEditor {
            identity: editor(id),
            kind: EditorKind::ModernDocument,
        }
    }

    #[test]
    fn one_paste_must_change_the_owned_document_not_a_same_process_search_field() {
        use std::cell::RefCell;
        let owner = captured(1);
        let focus = Cell::new(1);
        let document = RefCell::new(String::new());
        let search = RefCell::new(String::new());
        let sends = Cell::new(0);
        let outcome = qualify_paste(
            &owner,
            "synthetic citation",
            Duration::ZERO,
            |_| {
                Ok(Reading {
                    editor: editor(focus.get()),
                    text: if focus.get() == 1 {
                        document.borrow().clone()
                    } else {
                        search.borrow().clone()
                    },
                })
            },
            || Ok(()),
            |ready| {
                if !ready() {
                    return false;
                }
                // Focus changes after the final guard. The actual document is
                // unchanged even though another field receives the citation.
                focus.set(2);
                *search.borrow_mut() = "synthetic citation".into();
                sends.set(sends.get() + 1);
                true
            },
        );
        assert!(
            outcome.is_err(),
            "a search-field readback must not qualify a document paste"
        );
        assert!(document.borrow().is_empty());
        assert_eq!(&*search.borrow(), "synthetic citation");
        assert_eq!(sends.get(), 1);
    }

    #[test]
    fn replacing_focus_before_send_refuses_input_and_an_old_editor_cannot_own_a_fresh_attempt() {
        for replaced_before_send in [false, true] {
            let owner = captured(2);
            let focus = Cell::new(if replaced_before_send { 2 } else { 1 });
            let sends = Cell::new(0);
            let outcome = qualify_paste(
                &owner,
                "synthetic citation",
                Duration::ZERO,
                |_| {
                    Ok(Reading {
                        editor: editor(focus.get()),
                        text: String::new(),
                    })
                },
                || {
                    focus.set(1);
                    Ok(())
                },
                |ready| {
                    if ready() {
                        sends.set(sends.get() + 1);
                        true
                    } else {
                        false
                    }
                },
            );
            assert_eq!(outcome.map_err(|failure| failure.stage), Err(Stage::Identity));
            assert_eq!(sends.get(), 0);
        }
    }

    #[test]
    fn successful_qualification_reads_actual_document_after_exactly_one_send() {
        let document = std::cell::RefCell::new(String::new());
        let sends = Cell::new(0);
        let outcome = qualify_paste(
            &captured(1),
            "synthetic citation",
            Duration::ZERO,
            |owner| {
                Ok(Reading {
                    editor: owner.clone(),
                    text: document.borrow().clone(),
                })
            },
            || Ok(()),
            |ready| {
                if !ready() {
                    return false;
                }
                sends.set(sends.get() + 1);
                *document.borrow_mut() = "synthetic citation".into();
                true
            },
        );
        assert_eq!(outcome, Ok(()));
        assert_eq!(&*document.borrow(), "synthetic citation");
        assert_eq!(sends.get(), 1);
    }

    #[test]
    fn provider_failure_and_safety_refusal_never_send_or_disclose_provider_payloads() {
        let failure = Failure {
            code: Some(-2147467259),
            ..Failure::new(Stage::Read)
        };
        let outcome = qualify_paste(
            &captured(1),
            "synthetic citation",
            Duration::ZERO,
            |_| Err(failure),
            || Ok(()),
            |_| panic!("failed I/O must not send"),
        );
        assert_eq!(
            outcome,
            Err(failure.context(EditorKind::ModernDocument, QualificationPhase::InitialEmpty))
        );
        let outcome = qualify_paste(
            &captured(1),
            "synthetic citation",
            Duration::ZERO,
            |owner| {
                Ok(Reading {
                    editor: owner.clone(),
                    text: String::new(),
                })
            },
            || Err(Failure::new(Stage::Password)),
            |_| panic!("refusal must not send"),
        );
        assert_eq!(outcome.map_err(|failure| failure.stage), Err(Stage::Password));
        for stage in [
            Stage::Query,
            Stage::Automation,
            Stage::Window,
            Stage::Document,
            Stage::Foreground,
            Stage::Editor,
            Stage::Identity,
            Stage::Focus,
            Stage::Password,
            Stage::Pattern,
            Stage::Range,
            Stage::Read,
            Stage::NotEmpty,
            Stage::Input,
            Stage::Readback,
        ] {
            let diagnostic = format!("{:?}", Failure::new(stage));
            assert!(diagnostic.len() < 320);
            assert!(!diagnostic.contains("synthetic citation"));
            assert!(diagnostic.contains("owned: None") && diagnostic.contains("focused: None"));
        }
    }

    #[test]
    fn unknown_or_unbounded_editor_identity_never_qualifies() {
        assert!(EditorIdentity::new(0, vec![1]).is_none());
        assert!(EditorIdentity::new(7, Vec::new()).is_none());
        assert!(EditorIdentity::new(7, vec![1; 129]).is_none());
    }

    #[test]
    fn failed_final_readback_cannot_turn_successful_input_into_a_pass() {
        let document = std::cell::RefCell::new(String::new());
        let sends = Cell::new(0);
        let failure = Failure {
            code: Some(-2147467259),
            owned: Some(true),
            ..Failure::new(Stage::Read)
        };
        let outcome = qualify_paste(
            &captured(1),
            "synthetic citation",
            Duration::ZERO,
            |owner| {
                if sends.get() > 0 {
                    return Err(failure);
                }
                Ok(Reading {
                    editor: owner.clone(),
                    text: document.borrow().clone(),
                })
            },
            || Ok(()),
            |ready| {
                if !ready() {
                    return false;
                }
                sends.set(sends.get() + 1);
                *document.borrow_mut() = "synthetic citation".into();
                true
            },
        );
        assert_eq!(
            outcome,
            Err(failure.context(EditorKind::ModernDocument, QualificationPhase::Readback))
        );
        assert_eq!(&*document.borrow(), "synthetic citation");
        assert_eq!(sends.get(), 1);
    }

    #[test]
    fn qualification_refuses_preexisting_or_added_whitespace_instead_of_trimming_it() {
        for (before, after, expected_sends) in [
            (" ", " synthetic citation", 0),
            ("", " synthetic citation", 1),
            ("", "synthetic citation\n", 1),
        ] {
            let document = std::cell::RefCell::new(before.to_owned());
            let sends = Cell::new(0);
            let outcome = qualify_paste(
                &captured(1),
                "synthetic citation",
                Duration::ZERO,
                |owner| {
                    Ok(Reading {
                        editor: owner.clone(),
                        text: document.borrow().clone(),
                    })
                },
                || Ok(()),
                |ready| {
                    if !ready() {
                        return false;
                    }
                    sends.set(sends.get() + 1);
                    *document.borrow_mut() = after.into();
                    true
                },
            );
            assert!(outcome.is_err(), "whitespace changed the actual document bytes");
            assert_eq!(sends.get(), expected_sends);
        }
    }

    #[test]
    fn capture_uses_unique_document_semantics_not_first_same_process_text_field() {
        for kind in [CandidateKind::ModernDocument, CandidateKind::ClassicRootEdit] {
            let candidates = [
                Candidate {
                    kind: Some(CandidateKind::Other),
                    editor: Some(editor(2)),
                },
                Candidate {
                    kind: Some(kind),
                    editor: Some(editor(1)),
                },
            ];
            let captured = select_document(&candidates).unwrap_or_else(|_| panic!("positive synthetic document"));
            assert!(
                captured.identity == editor(1),
                "same-process search field captured as document"
            );
            let document = std::cell::RefCell::new(String::new());
            let outcome = qualify_paste(
                &captured,
                "synthetic citation",
                Duration::ZERO,
                |_| {
                    Ok(Reading {
                        editor: editor(1),
                        text: document.borrow().clone(),
                    })
                },
                || Ok(()),
                |ready| {
                    if !ready() {
                        return false;
                    }
                    *document.borrow_mut() = "synthetic citation".into();
                    true
                },
            );
            assert_eq!(outcome, Ok(()));
            assert_eq!(&*document.borrow(), "synthetic citation");
        }
    }

    #[test]
    fn ambiguous_unknown_or_unidentified_document_candidates_never_reach_input() {
        for candidates in [
            vec![
                Candidate {
                    kind: Some(CandidateKind::ModernDocument),
                    editor: Some(editor(1)),
                },
                Candidate {
                    kind: Some(CandidateKind::ModernDocument),
                    editor: Some(editor(2)),
                },
            ],
            vec![Candidate {
                kind: None,
                editor: Some(editor(1)),
            }],
            vec![Candidate {
                kind: Some(CandidateKind::ModernDocument),
                editor: None,
            }],
            vec![Candidate {
                kind: Some(CandidateKind::Other),
                editor: Some(editor(1)),
            }],
            vec![],
        ] {
            let sends = Cell::new(0);
            let outcome = select_document(&candidates).and_then(|owner| {
                qualify_paste(
                    &owner,
                    "synthetic citation",
                    Duration::ZERO,
                    |identity| {
                        Ok(Reading {
                            editor: identity.clone(),
                            text: String::new(),
                        })
                    },
                    || Ok(()),
                    |ready| {
                        if ready() {
                            sends.set(sends.get() + 1);
                            true
                        } else {
                            false
                        }
                    },
                )
            });
            assert!(outcome.is_err());
            assert_eq!(sends.get(), 0);
        }
    }

    #[test]
    fn pattern_failure_names_the_captured_kind_and_actual_qualification_phase() {
        for (kind, name) in [
            (CandidateKind::ModernDocument, "ModernDocument"),
            (CandidateKind::ClassicRootEdit, "ClassicRootEdit"),
        ] {
            for (failed_read, phase) in [(0, "InitialEmpty"), (1, "BeforeSend"), (2, "Readback")] {
                let owner = select_document(&[Candidate {
                    kind: Some(kind),
                    editor: Some(editor(1)),
                }])
                .unwrap_or_else(|_| panic!("positive synthetic document"));
                let reads = Cell::new(0);
                let sends = Cell::new(0);
                let failure = qualify_paste(
                    &owner,
                    "synthetic citation",
                    Duration::ZERO,
                    |_| {
                        let read = reads.get();
                        reads.set(read + 1);
                        if read == failed_read {
                            return Err(Failure {
                                code: Some(0),
                                owned: Some(true),
                                ..Failure::new(Stage::Pattern)
                            });
                        }
                        Ok(Reading {
                            editor: editor(1),
                            text: String::new(),
                        })
                    },
                    || Ok(()),
                    |ready| {
                        if !ready() {
                            return false;
                        }
                        sends.set(sends.get() + 1);
                        true
                    },
                )
                .err()
                .unwrap_or_else(|| panic!("failed provider must not qualify"));
                assert_eq!(failure.stage, Stage::Pattern);
                assert_eq!(failure.code, Some(0));
                assert_eq!(sends.get(), usize::from(failed_read == 2));
                let diagnostic = format!("{failure:?}");
                assert!(
                    diagnostic.contains(&format!("editor_kind: Some({name})")),
                    "{diagnostic}"
                );
                assert!(diagnostic.contains(&format!("phase: Some({phase})")), "{diagnostic}");
                assert!(diagnostic.contains("text_pattern_available: None"), "{diagnostic}");
                assert!(diagnostic.contains("native_handle_present: None"), "{diagnostic}");
                assert!(!diagnostic.contains("synthetic citation"));
            }
        }
    }

    #[test]
    fn replacement_failure_keeps_positive_capture_metadata_without_reading_new_text() {
        let owner = select_document(&[Candidate {
            kind: Some(CandidateKind::ClassicRootEdit),
            editor: Some(editor(1)),
        }])
        .unwrap_or_else(|_| panic!("positive synthetic document"));
        let failure = qualify_paste(
            &owner,
            "synthetic citation",
            Duration::ZERO,
            |_| {
                Ok(Reading {
                    editor: editor(2),
                    text: "synthetic private replacement".into(),
                })
            },
            || panic!("replacement must refuse before preparation"),
            |_| panic!("replacement must refuse before input"),
        )
        .err()
        .unwrap_or_else(|| panic!("replacement must refuse"));
        let diagnostic = format!("{failure:?}");
        assert_eq!(failure.stage, Stage::Identity);
        assert!(
            diagnostic.contains("editor_kind: Some(ClassicRootEdit)"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("phase: Some(InitialEmpty)"), "{diagnostic}");
        assert!(!diagnostic.contains("synthetic private replacement"));
    }

    #[test]
    fn optional_capability_observations_never_replace_the_primary_failure_or_consumer_phase() {
        for values in [
            None,
            Some((None, None)),
            Some((Some(false), Some(true))),
            Some((Some(true), Some(false))),
        ] {
            let owner = select_document(&[Candidate {
                kind: Some(CandidateKind::ClassicRootEdit),
                editor: Some(editor(1)),
            }])
            .unwrap_or_else(|_| panic!("positive synthetic document"));
            let primary = Failure {
                code: Some(0),
                owned: Some(true),
                focused: Some(true),
                ..Failure::new(Stage::Pattern)
            };
            assert_eq!(
                primary.with_capabilities(None),
                primary,
                "failed or timed-out probe preserves the primary error"
            );
            let failure = qualify_paste(
                &owner,
                "synthetic citation",
                Duration::ZERO,
                |_| Err(primary.with_capabilities(values)),
                || panic!("pattern failure must refuse"),
                |_| panic!("pattern failure must not send"),
            )
            .err()
            .unwrap_or_else(|| panic!("pattern failure must not qualify"));
            let (pattern, handle) = values.unwrap_or((None, None));
            assert_eq!(failure.text_pattern_available, pattern);
            assert_eq!(failure.native_handle_present, handle);
            assert_eq!(failure.editor_kind, Some(EditorKind::ClassicRootEdit));
            assert_eq!(failure.phase, Some(QualificationPhase::InitialEmpty));
            assert_eq!(failure.stage, primary.stage);
            assert_eq!(failure.code, primary.code);
            assert_eq!(failure.owned, primary.owned);
            assert_eq!(failure.focused, primary.focused);
            assert!(format!("{failure:?}").len() < 320);
        }
    }

    #[test]
    fn query_failures_keep_the_native_code_and_the_active_substep() {
        for step in [
            QueryStep::Scheduled,
            QueryStep::Automation,
            QueryStep::ElementFromHandle,
            QueryStep::EditorCondition,
            QueryStep::FindEditors,
            QueryStep::ClassifyEditors,
            QueryStep::SetFocus,
            QueryStep::FocusedElement,
            QueryStep::CompareFocus,
            QueryStep::ValidateClassic,
            QueryStep::Identity,
            QueryStep::Password,
            QueryStep::ReadDocument,
        ] {
            let failure = Query::default()
                .run(Duration::from_secs(1), move |progress| {
                    progress(step);
                    Err::<(), _>(Failure {
                        // Synthetic HRESULT, without any provider message.
                        code: Some(0x80004005_u32 as i32),
                        ..Failure::new(Stage::Automation)
                    })
                })
                .expect_err("a native error cannot qualify the editor");
            assert_eq!(failure.stage, Stage::Automation);
            assert_eq!(failure.code, Some(0x80004005_u32 as i32));
            assert_eq!(failure.query_step, Some(step));
            assert_eq!(failure.query_error, None);
        }
    }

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

    #[test]
    fn timed_out_optional_probe_cannot_consume_the_primary_worker_or_error() {
        let primary_worker = crate::paste::QueryWorker::default();
        let diagnostic_worker = crate::paste::QueryWorker::default();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (finished, done) = std::sync::mpsc::channel();
        let probe = diagnostic_worker.run(Duration::ZERO, move || {
            let _ = held.recv();
            let _ = finished.send(());
            Some((Some(false), Some(true)))
        });
        assert!(probe.is_none(), "a blocked probe stays within its caller deadline");
        let primary = Failure {
            code: Some(0),
            ..Failure::new(Stage::Pattern)
        }
        .context(EditorKind::ClassicRootEdit, QualificationPhase::BeforeSend);
        let observed = primary_worker
            .run(Duration::from_secs(1), move || primary)
            .unwrap_or_else(|| panic!("an optional probe must not own the primary read permit"));
        let unavailable = diagnostic_worker
            .run(Duration::ZERO, || panic!("a timed-out probe retains its own permit"))
            .flatten();
        assert_eq!(observed.with_capabilities(unavailable), primary);
        drop(release);
        done.recv_timeout(Duration::from_secs(1))
            .unwrap_or_else(|_| panic!("synthetic diagnostic query must finish"));
    }

    #[test]
    fn classic_reader_changes_the_actual_document_and_never_asks_for_modern_text() {
        let owner = select_document(&[Candidate {
            kind: Some(CandidateKind::ClassicRootEdit),
            editor: Some(editor(1)),
        }])
        .unwrap_or_else(|_| panic!("positive synthetic document"));
        let document = std::cell::RefCell::new(String::new());
        let sends = Cell::new(0);
        let outcome = qualify_paste(
            &owner,
            "synthetic citation",
            Duration::ZERO,
            |identity| {
                let text = read_document(
                    owner.kind,
                    || Err(Failure::new(Stage::Pattern)),
                    || {
                        legacy_value(
                            Some(true),
                            true,
                            false,
                            || Ok(document.borrow().clone()),
                            || Ok(document.borrow().clone()),
                        )
                    },
                )?;
                Ok(Reading {
                    editor: identity.clone(),
                    text,
                })
            },
            || Ok(()),
            |ready| {
                if !ready() {
                    return false;
                }
                sends.set(sends.get() + 1);
                *document.borrow_mut() = "synthetic citation".into();
                true
            },
        );
        assert_eq!(outcome, Ok(()));
        assert_eq!(&*document.borrow(), "synthetic citation");
        assert_eq!(sends.get(), 1);
    }

    #[test]
    fn a_reader_error_never_changes_the_captured_reader() {
        let failure = Failure::new(Stage::Read);
        assert_eq!(
            read_document(
                EditorKind::ModernDocument,
                || Err(failure),
                || panic!("no Legacy fallback")
            ),
            Err(failure)
        );
        assert_eq!(
            read_document(
                EditorKind::ClassicRootEdit,
                || panic!("no modern fallback"),
                || Err(failure)
            ),
            Err(failure)
        );
    }

    #[test]
    fn legacy_support_and_actual_getter_must_corroborate_the_exact_property() {
        for (available, text_role, protected) in [
            (None, true, false),
            (Some(false), true, false),
            (Some(true), false, false),
            (Some(true), true, true),
        ] {
            let failure = legacy_value(
                available,
                text_role,
                protected,
                || panic!("unsupported value must not be read"),
                || panic!("unsupported getter must not be read"),
            )
            .err()
            .unwrap_or_else(|| panic!("uncertain support must refuse without reading text"));
            assert_eq!(failure.legacy_pattern_available, available);
        }
        for value in ["", " ", "synthetic\r\nnext ", "é 🪶", "a\0b"] {
            assert_eq!(
                legacy_value(Some(true), true, false, || Ok(value.into()), || Ok(value.into())),
                Ok(value.into())
            );
        }
        let failure = Failure {
            code: Some(5),
            ..Failure::new(Stage::Read)
        };
        assert_eq!(
            legacy_value(
                Some(true),
                true,
                false,
                || Err(failure),
                || panic!("failed property must refuse")
            ),
            Err(failure.with_legacy(Some(true)))
        );
        assert_eq!(
            legacy_value(Some(true), true, false, || Ok(String::new()), || Err(failure)),
            Err(failure.with_legacy(Some(true)))
        );
        assert!(
            legacy_value(
                Some(true),
                true,
                false,
                || Ok(String::new()),
                || Ok("synthetic nonempty document".into())
            )
            .is_err(),
            "a default empty property cannot stand in for actual text"
        );
    }

    #[test]
    fn classic_reader_failures_keep_phase_and_actual_zero_zero_one_send_outcomes() {
        #[derive(Clone, Copy)]
        enum Fault {
            Capability,
            Acquisition,
            Property,
            Getter,
            Mismatch,
            Replacement,
        }
        for fault in [
            Fault::Capability,
            Fault::Acquisition,
            Fault::Property,
            Fault::Getter,
            Fault::Mismatch,
            Fault::Replacement,
        ] {
            for fail_at in 0..3 {
                let owner = CapturedEditor {
                    identity: editor(1),
                    kind: EditorKind::ClassicRootEdit,
                };
                let document = std::cell::RefCell::new(String::new());
                let reads = Cell::new(0);
                let sends = Cell::new(0);
                let outcome = qualify_paste(
                    &owner,
                    "synthetic citation",
                    Duration::ZERO,
                    |identity| {
                        let failing = reads.get() == fail_at;
                        reads.set(reads.get() + 1);
                        let text = read_document(
                            owner.kind,
                            || panic!("classic errors never choose another reader"),
                            || {
                                if failing && matches!(fault, Fault::Acquisition) {
                                    return Err(Failure::new(Stage::Pattern).with_legacy(Some(true)));
                                }
                                legacy_value(
                                    if failing && matches!(fault, Fault::Capability) {
                                        None
                                    } else {
                                        Some(true)
                                    },
                                    true,
                                    false,
                                    || {
                                        if failing && matches!(fault, Fault::Property) {
                                            Err(Failure::new(Stage::Read))
                                        } else {
                                            Ok(document.borrow().clone())
                                        }
                                    },
                                    || {
                                        if failing && matches!(fault, Fault::Getter) {
                                            Err(Failure::new(Stage::Read))
                                        } else if failing && matches!(fault, Fault::Mismatch) {
                                            Ok("synthetic different value".into())
                                        } else {
                                            Ok(document.borrow().clone())
                                        }
                                    },
                                )
                            },
                        )?;
                        Ok(Reading {
                            editor: if failing && matches!(fault, Fault::Replacement) {
                                editor(2)
                            } else {
                                identity.clone()
                            },
                            text,
                        })
                    },
                    || Ok(()),
                    |ready| {
                        if !ready() {
                            return false;
                        }
                        sends.set(sends.get() + 1);
                        *document.borrow_mut() = "synthetic citation".into();
                        true
                    },
                );
                let failure = outcome
                    .err()
                    .unwrap_or_else(|| panic!("a failed reader cannot qualify input"));
                assert_eq!(
                    failure.stage,
                    if matches!(fault, Fault::Capability | Fault::Acquisition) {
                        Stage::Pattern
                    } else if matches!(fault, Fault::Replacement) {
                        Stage::Identity
                    } else {
                        Stage::Read
                    }
                );
                assert_eq!(
                    failure.legacy_pattern_available,
                    if matches!(
                        fault,
                        Fault::Acquisition | Fault::Property | Fault::Getter | Fault::Mismatch
                    ) {
                        Some(true)
                    } else {
                        None
                    }
                );
                assert_eq!(failure.editor_kind, Some(EditorKind::ClassicRootEdit));
                assert_eq!(
                    failure.phase,
                    Some(
                        [
                            QualificationPhase::InitialEmpty,
                            QualificationPhase::BeforeSend,
                            QualificationPhase::Readback
                        ][fail_at]
                    )
                );
                assert_eq!(sends.get(), usize::from(fail_at == 2));
                assert_eq!(
                    &*document.borrow(),
                    if fail_at == 2 { "synthetic citation" } else { "" }
                );
            }
        }
    }

    #[test]
    fn reopening_classic_document_cannot_accept_a_late_read_from_the_old_capture() {
        let owner = CapturedEditor {
            identity: editor(2),
            kind: EditorKind::ClassicRootEdit,
        };
        let current_document = std::cell::RefCell::new("synthetic new document".to_owned());
        let sends = Cell::new(0);
        let outcome = qualify_paste(
            &owner,
            "synthetic citation",
            Duration::ZERO,
            |_| {
                Ok(Reading {
                    editor: editor(1),
                    text: read_document(
                        owner.kind,
                        || panic!("no modern fallback"),
                        || legacy_value(Some(true), true, false, || Ok(String::new()), || Ok(String::new())),
                    )?,
                })
            },
            || Ok(()),
            |ready| {
                if !ready() {
                    return false;
                }
                sends.set(sends.get() + 1);
                *current_document.borrow_mut() = "synthetic citation".into();
                true
            },
        );
        assert_eq!(outcome.map_err(|failure| failure.stage), Err(Stage::Identity));
        assert_eq!(&*current_document.borrow(), "synthetic new document");
        assert_eq!(sends.get(), 0);
    }

    #[test]
    fn delayed_activation_finishes_without_alt() {
        let checks = Cell::new(0);
        let focused = Cell::new(false);
        assert!(activate(
            Duration::from_millis(1),
            || {},
            || {
                // The request returned before the target input queue handled it.
                checks.set(checks.get() + 1);
                checks.get() > 1
            },
            || panic!("ALT must not race an activation that is still completing"),
            |used_alt| {
                assert!(!used_alt);
                assert!(checks.get() > 1);
                focused.set(true);
            }
        ));
        assert!(focused.get());
    }

    #[test]
    fn alt_menu_mode_is_recovered_after_activation() {
        let attempts = Cell::new(0);
        let menu = Cell::new(false);
        let foreground = Cell::new(false);
        let focused = Cell::new(false);
        assert!(activate(
            Duration::ZERO,
            || {
                attempts.set(attempts.get() + 1);
                foreground.set(attempts.get() == 2);
            },
            || foreground.get(),
            || {
                assert_eq!(attempts.get(), 1);
                menu.set(true);
            },
            |used_alt| {
                assert!(used_alt);
                assert_eq!(attempts.get(), 2);
                assert!(menu.replace(false));
                focused.set(true);
            }
        ));
        assert!(!menu.get());
        assert!(focused.get());
    }

    #[test]
    fn denied_activation_does_not_focus_another_app() {
        let tapped = Cell::new(false);
        assert!(!activate(
            Duration::ZERO,
            || {},
            || false,
            || tapped.set(true),
            |_| panic!("must not focus or dismiss menus in another app")
        ));
        assert!(tapped.get());
    }

    #[test]
    fn cleanup_leaves_launcher_and_handed_off_process_alive() {
        let spawn = || {
            Command::new(std::env::current_exe().unwrap_or_else(|error| panic!("test executable: {error}")))
                .args(["notepad_process_child", "--ignored", "--nocapture"])
                .env("IBIS_NOTEPAD_TEST_CHILD", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap_or_else(|error| panic!("test child: {error}"))
        };
        let mut launcher = spawn();
        let mut shared = spawn();
        let pipes = [&mut launcher, &mut shared].map(|child| (child.stdin.take(), child.stdout.take()));
        let session = Session {
            launcher,
            process: Some(shared),
        };
        assert!(session.process.is_some());
        drop(session);
        for (input, output) in pipes {
            let mut input = input.unwrap_or_else(|| panic!("child stdin"));
            writeln!(input, "synthetic-document-still-open")
                .unwrap_or_else(|error| panic!("child was killed: {error}"));
            drop(input);
            let mut reply = String::new();
            output
                .unwrap_or_else(|| panic!("child stdout"))
                .read_to_string(&mut reply)
                .unwrap_or_else(|error| panic!("child reply: {error}"));
            assert!(reply.contains("preserved: synthetic-document-still-open"));
        }
    }

    #[test]
    #[ignore = "subprocess fixture for the lifecycle regression test"]
    fn notepad_process_child() {
        if std::env::var("IBIS_NOTEPAD_TEST_CHILD").as_deref() != Ok("1") {
            return;
        }
        let mut message = String::new();
        std::io::stdin()
            .read_line(&mut message)
            .unwrap_or_else(|error| panic!("child input: {error}"));
        println!("preserved: {}", message.trim());
    }
}

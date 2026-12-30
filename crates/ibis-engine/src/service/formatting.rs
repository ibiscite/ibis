//! Formatting and cancellation stay behind the same typed engine boundary.
use super::{Engine, StylesResult, error};
use crate::request::StylesRequest;
use ibis_core::citable::FieldProjection;
use ibis_core::contract::*;
use ibis_csl::{CancellationToken, CitationRepresentations, FormatError};
use ibis_os::sync::MutexExt;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<CancelState>);
#[derive(Default)]
struct CancelState {
    cancelled: AtomicBool,
    handlers: Mutex<Handlers>,
    parent: Option<Cancellation>,
    deadline: Option<Instant>,
}
#[derive(Default)]
struct Handlers {
    next: u64,
    tasks: BTreeMap<u64, Arc<dyn Fn() + Send + Sync>>,
}
pub(super) struct Registration {
    parents: Vec<Registration>,
    cancel: Cancellation,
    id: u64,
}

/// A lazy formatter owner, shareable by libraries in one desktop session.
/// Key citations leave its worker unstarted.
#[derive(Clone, Default)]
pub struct Formatting(Arc<Mutex<Option<ibis_csl::Formatter>>>);
impl Formatting {
    pub(super) fn formatter(&self) -> Result<ibis_csl::Formatter, EngineError> {
        let mut current = self.0.recover_lock();
        if let Some(formatter) = current.as_ref() {
            return Ok(formatter.clone());
        }
        // Construction only spawns the worker. A transient OS resource failure
        // must not permanently disable formatting for this owner.
        let formatter = ibis_csl::Formatter::new().map_err(|_| error(ErrorCode::ResourceLimit))?;
        *current = Some(formatter.clone());
        Ok(formatter)
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.cancel.0.handlers.recover_lock().tasks.remove(&self.id);
    }
}
impl Cancellation {
    /// Native inspection can expire without cancelling its caller's request.
    pub(crate) fn child(&self) -> Self {
        Self(Arc::new(CancelState {
            parent: Some(self.clone()),
            ..CancelState::default()
        }))
    }
    /// A child that also counts as cancelled once `budget` has passed. Only work
    /// that keeps asking notices: the time running out wakes no handler.
    pub(crate) fn within(&self, budget: std::time::Duration) -> Self {
        Self(Arc::new(CancelState {
            parent: Some(self.clone()),
            deadline: Some(Instant::now() + budget),
            ..CancelState::default()
        }))
    }
    /// The nearest deadline here or in a parent.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        let parent = self.0.parent.as_ref().and_then(Self::deadline);
        self.0.deadline.into_iter().chain(parent).min()
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
        let tasks: Vec<_> = self.0.handlers.recover_lock().tasks.values().cloned().collect();
        // Never hold the registration lock while entering the formatter scheduler.
        for task in tasks {
            task();
        }
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
            || self.0.deadline.is_some_and(|end| Instant::now() >= end)
            || self.0.parent.as_ref().is_some_and(Self::is_cancelled)
    }
    pub fn check(&self) -> Result<(), EngineError> {
        if self.is_cancelled() {
            Err(error(ErrorCode::Cancelled))
        } else {
            Ok(())
        }
    }
    pub(super) fn track(&self, token: CancellationToken) -> Result<Registration, EngineError> {
        self.on_cancel(Arc::new(move || token.cancel()))
    }

    pub(super) fn on_cancel(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Registration, EngineError> {
        let mut handlers = self.0.handlers.recover_lock();
        if handlers.tasks.len() >= 64 {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let id = handlers.next;
        handlers.next = id.checked_add(1).ok_or_else(|| error(ErrorCode::ResourceLimit))?;
        handlers.tasks.insert(id, wake.clone());
        drop(handlers);
        // Covers cancellation before registration and races with cancel's snapshot.
        if self.is_cancelled() {
            wake();
        }
        let mut registration = Registration {
            cancel: self.clone(),
            id,
            parents: vec![],
        };
        if let Some(parent) = &self.0.parent {
            registration.parents.push(parent.on_cancel(wake)?);
        }
        Ok(registration)
    }
}
impl Engine {
    pub(crate) fn warm_style(&self, style: &str, locale: Option<&str>) {
        if let Ok(formatter) = self.formatting.formatter() {
            formatter.warm(style, locale);
        }
    }

    pub fn styles(&self, request: &StylesRequest) -> Result<StylesResult, EngineError> {
        if !(1..=20_000).contains(&request.limit) || request.query.as_ref().is_some_and(|query| query.len() > 1024) {
            return Err(error(ErrorCode::BadInput));
        }
        ibis_csl::styles(request.query.as_deref().unwrap_or(""), request.limit, request.offset).map_err(formatter_error)
    }
    pub(super) fn formatted(
        &self,
        snapshot: &Arc<Snapshot>,
        request: &CitationRequest,
        cancel: &Cancellation,
        output: &ibis_csl::ResolvedOutput,
        project_fields: FieldProjection,
        representations: CitationRepresentations,
    ) -> Result<CitationResult, EngineError> {
        cancel.check()?;
        let formatter = self.formatting.formatter()?;
        let task = formatter
            .submit_resolved(
                snapshot.clone(),
                request.clone(),
                output,
                project_fields,
                representations,
            )
            .map_err(formatter_error)?;
        let _registration = cancel.track(task.cancellation())?;
        let result = task.wait();
        cancel.check()?;
        result.map_err(formatter_error)
    }
}
pub(crate) fn formatter_error(failure: FormatError) -> EngineError {
    match failure {
        FormatError::Citation(error) => EngineError::citation(error),
        FormatError::Busy | FormatError::ResourceLimit => error(ErrorCode::ResourceLimit),
        FormatError::TimedOut => error(ErrorCode::TimedOut),
        FormatError::Cancelled => error(ErrorCode::Cancelled),
        FormatError::InvalidRequest => error(ErrorCode::BadInput),
        FormatError::UnsupportedStyle => EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownStyle),
        FormatError::InvalidLocale => EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownLocale),
        FormatError::Runtime => error(ErrorCode::Internal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn case() -> GoldenCase {
        serde_json::from_str(include_str!("../../../../fixtures/cases/02-pandoc.json")).unwrap()
    }
    #[test]
    fn a_deadline_ends_its_children_and_not_its_parent() {
        let parent = Cancellation::default();
        assert!(parent.deadline().is_none());
        let open = parent.within(Duration::from_secs(3600));
        assert!(open.check().is_ok());
        let spent = open.within(Duration::ZERO);
        assert!(spent.child().is_cancelled() && !open.is_cancelled() && !parent.is_cancelled());
        // A longer limit inside a shorter one cannot extend it.
        let nested = spent.within(Duration::from_secs(3600));
        assert_eq!(nested.deadline(), spent.deadline());
        assert!(nested.is_cancelled());
        parent.cancel();
        assert!(open.is_cancelled());
    }
    #[test]
    fn a_parent_cancel_wakes_a_waiting_search() {
        let parent = Cancellation::default();
        let child = parent.child();
        let (send, ready) = std::sync::mpsc::channel();
        let _registration = child
            .on_cancel(Arc::new(move || {
                let _ = send.send(());
            }))
            .unwrap();
        parent.cancel();
        ready.try_recv().unwrap();
        assert!(child.is_cancelled());
    }

    #[test]
    fn shared_formatter_produces_copy_content() {
        let formatting = Formatting::default();
        let engine = Engine::from_snapshot(Arc::new(case().library)).with_formatting(formatting);
        let mut request = case().request;
        request.output = OutputSpec::Csl { style: "apa".into() };
        let preview = engine.cite(&request, &Cancellation::default()).unwrap();
        assert!(!preview.text.is_empty());
        assert!(preview.copy_content(request.items.len()).is_some());
    }

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "Synchronizes cancellation with the formatter task registration."
    )]
    fn document_cancellation_releases_the_formatter_without_writing_a_copy() {
        use std::io::{Cursor, Write};
        use std::time::Instant;

        let folder = tempfile::tempdir().unwrap();
        let root = ibis_sources::real_path(folder.path()).unwrap();
        let document = root.join("draft.docx");
        let output = root.join("final.docx");
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file("[Content_Types].xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(
                b"<Types>application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml</Types>",
            )
            .unwrap();
        archive
            .start_file("word/document.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        let citations = "<w:p><w:r><w:t>[@vale2024]</w:t></w:r></w:p>".repeat(1000);
        let namespace = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let xml = format!(r#"<w:document xmlns:w="{namespace}"><w:body>{citations}</w:body></w:document>"#);
        archive.write_all(xml.as_bytes()).unwrap();
        std::fs::write(&document, archive.finish().unwrap().into_inner()).unwrap();
        let library = root.join("refs.bib");
        std::fs::write(
            &library,
            "@book{vale2024, author={Vale, Avery}, title={Invented Lanterns}, year={2024}}",
        )
        .unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_documents_in_process();
        engine.open_file(&library, &Cancellation::default()).unwrap();
        let cancel = Cancellation::default();
        let request = super::super::FormatRequest {
            document,
            output: output.clone(),
            style: "apa".into(),
            output_locale: None,
        };
        std::thread::scope(|scope| {
            let (send, answer) = std::sync::mpsc::channel();
            let (engine, request, task_cancel) = (&engine, &request, &cancel);
            scope.spawn(move || send.send(engine.format_document(request, task_cancel)).unwrap());
            let deadline = Instant::now() + Duration::from_secs(5);
            while cancel.0.handlers.recover_lock().tasks.is_empty() && Instant::now() < deadline {
                if let Ok(finished) = answer.try_recv() {
                    panic!("document formatting completed without cancellable CSL work: {finished:?}");
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            cancel.cancel();
            assert_eq!(
                answer.recv_timeout(Duration::from_secs(1)).unwrap(),
                Err(error(ErrorCode::Cancelled))
            );
        });
        assert!(!output.exists());
    }
}

//! The formatter: Zotero's own citeproc-js running in QuickJS, with the bundled
//! CSL styles and locales, bounded in time and memory. The pinned processor
//! has no filesystem, network or native-input API.
//!
//! It sits beside the readers in the [layers](https://github.com/ibiscite/ibis/blob/main/docs/architecture.md#layers)
//! and uses only `ibis-core`: it formats a core snapshot, wherever it came
//! from. The Rust API may change before 1.0.
//!
//! An APA citation of a one-record library:
//!
//! ```
//! use ibis_core::contract::{CitationRequest, ItemRef, LibraryId, LibraryObject, Record, Snapshot};
//! use serde_json::json;
//!
//! let id = ItemRef { library: LibraryId::digest(b"example library"), key: "work-1".into() };
//! let csl = json!({"type": "book", "title": "Synthetic signals", "issued": {"date-parts": [[2026]]},
//!     "author": [{"family": "Taylor", "given": "Avery"}]});
//! let record = Record {
//!     id: id.clone(),
//!     csl: serde_json::from_value(csl)?,
//!     citation_keys: vec![],
//!     aliases: vec![],
//!     warnings: vec![],
//!     identifiers: vec![],
//!     added_at: None,
//! };
//! let snapshot = Snapshot::new(vec![LibraryObject::Record(record)]).map_err(|error| format!("{error:?}"))?;
//! let request: CitationRequest = serde_json::from_value(json!({
//!     "items": [{"item": id}],
//!     "output": {"kind": "csl", "style": "apa"},
//! }))?;
//! let formatter = ibis_csl::Formatter::new()?;
//! let formatted = formatter.format(&snapshot, &request)?;
//! // Insert a citation only when every item rendered; `text` alone may be partial.
//! let content = formatted.copy_content(request.items.len()).ok_or("not every item rendered")?;
//! assert_eq!(content.text, "(Taylor, 2026)");
//!
//! // A reference the library does not hold is refused, not guessed.
//! let mut missing = request.clone();
//! missing.items[0].item.key = "not-in-library".into();
//! let refused = formatter.format(&snapshot, &missing)?;
//! assert!(refused.copy_content(missing.items.len()).is_none());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod catalog;
#[cfg(test)]
mod conformance;
mod input;
mod journals;
mod locale;
mod output;
mod runtime;
mod service;

pub use catalog::{Curated, LocaleEntry, Release, StyleEntry, StylePage, curated, files, locales, style_title, styles};
use ibis_core::citable::FieldProjection;
use ibis_core::contract::{CitationForm, CitationRequest, CitationResult, Snapshot};
pub use input::CitationRepresentations;
pub use service::{CancellationToken, FormatTask};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

/// Identify the exact shipped formatting material, without unpacking the catalogue.
pub fn provenance() -> ibis_core::contract::FormattingProvenance {
    use ibis_core::contract::{Fingerprint, FormattingProvenance};
    static PROVENANCE: std::sync::OnceLock<FormattingProvenance> = std::sync::OnceLock::new();
    PROVENANCE
        .get_or_init(|| FormattingProvenance {
            processor: Fingerprint::of_bytes(include_bytes!("../vendor/citeproc.mjs")),
            bundle: Fingerprint::of_bytes(include_bytes!("../vendor/csl-bundle.bin")),
        })
        .clone()
}

/// Fixed diagnostics never include reference content or JavaScript exceptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FormatError {
    #[error("citation request refused")]
    Citation(ibis_core::contract::CitationError),
    #[error("invalid citation request")]
    InvalidRequest,
    #[error("unsupported citation style")]
    UnsupportedStyle,
    #[error("unsupported output locale")]
    InvalidLocale,
    #[error("formatting canceled")]
    Cancelled,
    #[error("formatting time limit exceeded")]
    TimedOut,
    #[error("formatting resource limit exceeded")]
    ResourceLimit,
    #[error("formatter queue is full")]
    Busy,
    #[error("formatter unavailable")]
    Runtime,
}

// The native stack is four times the maximum QuickJS software budget.
pub(crate) const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;
const MAX_JS_STACK_BYTES: usize = WORKER_STACK_BYTES / 4;

/// Bounds are independent of library size. Chicago notes with 3,000 citations use about 200 MB on the first run.
const MAX_MEMORY_BYTES: usize = 512 * 1024 * 1024;
const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// Includes the running request.
const MAX_OUTSTANDING: usize = 8;
/// Each citation written in a document restarts the timeout.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The styles checked most closely, each against a pinned Zotero result. All
/// the others come from the bundle: see [`styles`]. No runtime downloads.
pub const STYLES: [(&str, &str); 5] = [
    ("apa", "APA (7th edition)"),
    ("chicago-author-date", "Chicago (author-date)"),
    ("harvard-cite-them-right", "Harvard (Cite Them Right)"),
    ("ieee", "IEEE"),
    ("modern-language-association", "MLA (9th edition)"),
];

/// One citation of a document, as Zotero keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Cluster {
    /// The indices of the request's items it cites.
    pub items: Vec<usize>,
    /// The note it is in, 0 in the text: Zotero's `noteIndex`.
    pub note: u32,
    /// Its items stay in the order given rather than the style's.
    pub unsorted: bool,
}

/// The forms one reference can be cited in with the style `id`.
pub fn style_forms(id: &str) -> Result<Vec<CitationForm>, FormatError> {
    Ok(input::forms(catalog::resolve(id)?.as_ref()))
}

/// `style_forms` and `style_writes_entries` for many styles at once; `None`
/// for a style that cannot be read.
pub fn describe_styles(ids: &[&str]) -> Vec<Option<(Vec<CitationForm>, bool)>> {
    input::describe_styles(ids)
}

/// Whether the style `id` writes reference entries, never in-text citations.
/// A numbered style cannot number one citation without the document.
pub fn style_writes_entries(id: &str) -> Result<bool, FormatError> {
    Ok(catalog::resolve(id)?.traits.numeric)
}

/// The full reference in this style, including for styles that only cite in notes or inline.
pub fn reference_form(id: &str) -> Result<CitationForm, FormatError> {
    Ok(if catalog::resolve(id)?.traits.bibliography {
        CitationForm::BibliographyOnly
    } else {
        CitationForm::Normal
    })
}

#[derive(Clone)]
pub struct Formatter {
    service: Arc<service::Service>,
}
pub use input::{DocumentOptions, ResolvedOutput};
pub use output::DocumentAnswer;

impl Formatter {
    pub fn new() -> Result<Self, FormatError> {
        Ok(Self {
            service: Arc::new(service::Service::new()?),
        })
    }
    /// Requests share one bounded FIFO worker.
    pub fn format(&self, snapshot: &Snapshot, request: &CitationRequest) -> Result<CitationResult, FormatError> {
        self.service.submit(input::prepare(snapshot, request)?)?.wait()
    }
    /// Format an engine request with validated output and locale, projecting the
    /// bibliographic metadata before it reaches the processor.
    pub fn submit_resolved(
        &self,
        snapshot: Arc<Snapshot>,
        request: CitationRequest,
        output: &ResolvedOutput,
        project_fields: FieldProjection,
        representations: CitationRepresentations,
    ) -> Result<FormatTask, FormatError> {
        self.service.submit(input::prepare_with(
            &snapshot,
            &request,
            output,
            project_fields,
            representations,
            None,
        )?)
    }
    pub fn submit(&self, snapshot: Arc<Snapshot>, request: CitationRequest) -> Result<FormatTask, FormatError> {
        self.service.submit(input::prepare(&snapshot, &request)?)
    }
    /// One document's citations as one sequence, with its reference list:
    /// `clusters` in document order, every item of `request` in exactly one.
    /// The returned task shares the citation scheduler's cancellation and limits.
    pub fn submit_document(
        &self,
        snapshot: &Snapshot,
        request: &CitationRequest,
        output: &ResolvedOutput,
        clusters: &[Cluster],
    ) -> Result<FormatTask, FormatError> {
        let prepared = input::prepare_document(snapshot, request, output, clusters)?;
        self.service.submit(prepared)
    }
    /// Whether the style `id` writes its citations as notes.
    pub fn style_writes_notes(id: &str) -> Result<bool, FormatError> {
        Ok(catalog::resolve(id)?.traits.note)
    }
    /// Whether the style `id` cites with raised numbers, which stand right
    /// after their word.
    pub fn style_raises_numbers(id: &str) -> Result<bool, FormatError> {
        Ok(catalog::resolve(id)?.traits.raised)
    }
    /// Whether the style `id` sets its bibliography with a hanging indent.
    pub fn style_hangs_entries(id: &str) -> Result<bool, FormatError> {
        Ok(catalog::resolve(id)?.traits.hanging_indent)
    }
    /// Best-effort startup work. Call off the UI thread; no library is read and
    /// no citation is published. A foreground request retires late warm-ups.
    pub fn warm(&self, style: &str, locale: Option<&str>) -> Result<(), FormatError> {
        if let Some(task) = self.service.warm(input::warm(style, locale)?)? {
            task.wait()?;
        }
        Ok(())
    }
}

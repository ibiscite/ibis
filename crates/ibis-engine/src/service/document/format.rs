//! `ibis format`: a finished copy of a Word or OpenDocument
//! file whose citation markers (`[@key, p. 12]`) become citations in one
//! style, with its reference list. Every key is resolved in the open
//! libraries and every problem named before anything is written; one
//! formatting pass gives the whole document its numbers, year letters and
//! first citations. Only the document child reads or writes the file's
//! contents. The original never changes. Only Save As can authorize
//! replacement of an existing output.

use super::super::formatting::formatter_error;
use super::super::{Cancellation, Engine, error};
use super::copy::{CopyError, CopyPaths};
use super::{Problem as KeyProblem, key_problem, select_cited, stop};
use ibis_core::contract::picker::PickerPracticePaper;
use ibis_core::contract::{
    CitationError, CitationForm, CitationItem, CitationRequest, EngineError, ErrorCode, OutputSpec, RichText, Script,
    TextRun,
};
use ibis_sources::document::{Kind, OfficeIssue, OfficePlace, Refusal};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Make `output` from `document` with its markers cited in `style`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormatRequest {
    /// A Word (`.docx`) or OpenDocument (`.odt`) file.
    pub document: PathBuf,
    /// A new file of the same kind; nothing already there is replaced.
    pub output: PathBuf,
    /// A CSL style id from `styles`.
    pub style: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_locale: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum FormatResult {
    Written(FormatReport),
    Refused(FormatRefusal),
}

impl FormatResult {
    pub(crate) fn summary(&self, language: ibis_core::contract::Language) -> String {
        let word = |id| crate::catalogue::text_in(language, id, None, &[]).unwrap_or_else(|| id.to_owned());
        match self {
            Self::Written(report) => {
                let mut text = report.summary(language);
                if !report.left.is_empty() {
                    text.push('\n');
                    text.push_str(&word("home-finish-left"));
                }
                text
            }
            Self::Refused(refused) => match refused {
                FormatRefusal::Document(reason) => crate::home::Words(language).document_refusal(*reason),
                FormatRefusal::Markers(issues) => {
                    let mut text = word("home-finish-markers");
                    for problem in issues {
                        let place = &problem.place;
                        let detail = match &problem.issue {
                            Issue::Document(_) => word("home-check-marker"),
                            Issue::Key { key, problem } => {
                                crate::home::Words(language).finding(*problem, key, None, None)
                            }
                            Issue::Citation { key, .. } | Issue::LocatorNotPrinted { key } => {
                                crate::catalogue::text_in(language, "home-check-review", None, &[("key", key)])
                                    .unwrap_or_default()
                            }
                        };
                        text.push_str(&format!("\n{}:{}  {detail}", place.paragraph, place.column));
                    }
                    text
                }
                FormatRefusal::LiveCitations => word("home-finish-live"),
                FormatRefusal::NoMarkers => word("home-finish-no-markers"),
                FormatRefusal::NoteStyle | FormatRefusal::StyleCannotWrite => word("home-finish-style"),
                _ => word("home-finish-destination"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FormatReport {
    pub kind: Kind,
    /// Citations written.
    pub citations: usize,
    /// Entries in the reference list.
    pub references: usize,
    /// Whether the list replaced a `[bibliography]` paragraph.
    pub placed: bool,
    /// Markers left as they are, outside the body.
    pub left: Vec<OfficePlace>,
    /// The style and locale the copy was written in, to make it again.
    pub style: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_locale: Option<String>,
}

impl FormatReport {
    pub(crate) fn summary(&self, language: ibis_core::contract::Language) -> String {
        crate::catalogue::counted_in(
            language,
            "home-finished",
            &[],
            &[("citations", self.citations), ("references", self.references)],
        )
        .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reason", content = "detail", rename_all = "kebab-case")]
pub enum FormatRefusal {
    /// The document could not be read or written.
    Document(Refusal),
    /// Every marker and key problem, in document order.
    Markers(Vec<FormatIssue>),
    /// The body has no citation marker.
    NoMarkers,
    /// Word or Writer keeps citations of this document up to date.
    LiveCitations,
    /// The style writes notes; this version writes in-text citations.
    NoteStyle,
    /// The style could not write these citations as a whole.
    StyleCannotWrite,
    /// Something is already at the output path.
    OutputExists,
    /// The output path is the document itself.
    SameFile,
    /// The output's extension is not the document's kind.
    OutputKind,
    /// The output could not be written there.
    OutputUnwritable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FormatIssue {
    pub place: OfficePlace,
    pub issue: Issue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Issue {
    /// Text that starts a citation but is not one, or a second `[bibliography]`.
    Document(OfficeIssue),
    /// A reference the libraries cannot give.
    Key { key: String, problem: KeyProblem },
    /// The style cannot cite this reference this way.
    Citation { key: String, problem: CitationError },
    /// The style printed the citation without its locator.
    LocatorNotPrinted { key: String },
}

impl Engine {
    /// `ibis format`: write `request.output`, a copy of `request.document`
    /// with its markers cited and its reference list, or refuse with every reason.
    pub fn format_document(&self, request: &FormatRequest, cancel: &Cancellation) -> Result<FormatResult, EngineError> {
        self.format_document_to(request, cancel, None)
    }

    pub(crate) fn format_document_to(
        &self,
        request: &FormatRequest,
        cancel: &Cancellation,
        there: Option<crate::service::SeenFile>,
    ) -> Result<FormatResult, EngineError> {
        cancel.check()?;
        let refused = |refusal| Ok(FormatResult::Refused(refusal));
        let Some(reader) = &self.documents else {
            return refused(FormatRefusal::Document(Refusal::Unavailable));
        };
        let paths = CopyPaths::new(&request.document, &request.output)?;
        let Some(kind) = Kind::of(&paths.input) else {
            return refused(FormatRefusal::Document(Refusal::Unsupported));
        };
        if Kind::of(&paths.output) != Some(kind) {
            return refused(FormatRefusal::OutputKind);
        }
        // The style is checked before the document is read.
        let resolved = crate::settings::custom_styles::resolve(&request.style, request.output_locale.as_deref())
            .map_err(formatter_error)?;
        if resolved.writes_notes() {
            return refused(FormatRefusal::NoteStyle);
        }
        let (document, output) = match paths.read_for_save(cancel, there) {
            Ok(copy) => copy,
            Err(reason) => return copy_refusal(reason, cancel),
        };
        let cancelled = stop(cancel);
        let scanned = match reader.scan_office(&document, &*cancelled) {
            Ok(scanned) if scanned.kind == kind => scanned,
            Ok(_) => return refused(FormatRefusal::Document(Refusal::Unsupported)),
            Err(refusal) => {
                cancel.check()?;
                return refused(FormatRefusal::Document(refusal));
            }
        };
        cancel.check()?;
        // A list made from the typed markers alone would leave the others out.
        if !scanned.live.is_empty() {
            return refused(FormatRefusal::LiveCitations);
        }
        if scanned.citations.is_empty() && scanned.problems.is_empty() {
            return refused(FormatRefusal::NoMarkers);
        }
        let count: usize = scanned.citations.iter().map(|cited| cited.cites.len()).sum();
        within_document(count)?;
        // Every problem at once: the document's, then the keys the libraries lack.
        let mut issues: Vec<FormatIssue> = scanned
            .problems
            .iter()
            .map(|problem| FormatIssue {
                place: problem.place.clone(),
                issue: Issue::Document(problem.issue),
            })
            .collect();
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let mut items = Vec::with_capacity(count);
        let mut clusters = Vec::with_capacity(scanned.citations.len());
        let mut places = Vec::with_capacity(count);
        for (index, cited) in scanned.citations.iter().enumerate() {
            let mut cluster = ibis_csl::Cluster {
                items: Vec::with_capacity(cited.cites.len()),
                note: 0,
                unsorted: false,
            };
            for (item, cite) in cited.cites.iter().enumerate() {
                cancel.check()?;
                match select_cited(&state, cite, cited.scan) {
                    Ok(selected) => {
                        cluster.items.push(items.len());
                        places.push((index, item));
                        items.push(CitationItem {
                            expected_cite: Some(selected.fingerprints.cite.clone()),
                            form: cited.narrative.then_some(CitationForm::Narrative),
                            locator: cite.locator.clone(),
                            prefix: affix(&cite.prefix, cited.scan)?,
                            suffix: suffix(cite, cited.scan)?,
                            suppress_author: cite.suppress_author,
                            ..CitationItem::new(selected.object.id().clone())
                        });
                    }
                    Err(failure) => issues.push(FormatIssue {
                        place: cited.place.clone(),
                        issue: Issue::Key {
                            key: cite.key.clone(),
                            problem: key_problem(&failure),
                        },
                    }),
                }
            }
            clusters.push(cluster);
        }
        if !issues.is_empty() {
            issues.sort_by_key(|issue| (issue.place.part, issue.place.paragraph, issue.place.column));
            return refused(FormatRefusal::Markers(issues));
        }
        let answer = self.render_office(
            snapshot,
            &resolved,
            office_request(&request.style, request.output_locale.as_deref(), items),
            &clusters,
            cancel,
            &mut |_, _| (),
        )?;
        let formatted = match answer {
            ibis_csl::DocumentAnswer::Formatted(formatted) if formatted.unprinted_locators.is_empty() => formatted,
            ibis_csl::DocumentAnswer::Formatted(formatted) => {
                let issues = formatted
                    .unprinted_locators
                    .into_iter()
                    .map(|index| {
                        let &(citation, item) = places.get(index).ok_or_else(|| error(ErrorCode::Internal))?;
                        let cited = &scanned.citations[citation];
                        Ok(FormatIssue {
                            place: cited.place.clone(),
                            issue: Issue::LocatorNotPrinted {
                                key: cited.cites[item].key.clone(),
                            },
                        })
                    })
                    .collect::<Result<_, EngineError>>()?;
                return refused(FormatRefusal::Markers(issues));
            }
            ibis_csl::DocumentAnswer::Refused(refused_items) if refused_items.is_empty() => {
                return refused(FormatRefusal::StyleCannotWrite);
            }
            ibis_csl::DocumentAnswer::Refused(refused_items) => {
                let issues = refused_items
                    .into_iter()
                    .filter_map(|(index, problem)| {
                        let &(citation, item) = places.get(index)?;
                        let cited = &scanned.citations[citation];
                        Some(FormatIssue {
                            place: cited.place.clone(),
                            issue: Issue::Citation {
                                key: cited.cites[item].key.clone(),
                                problem,
                            },
                        })
                    })
                    .collect();
                return refused(FormatRefusal::Markers(issues));
            }
        };
        if formatted.citations.len() != scanned.citations.len() {
            return Err(error(ErrorCode::Internal));
        }
        let references = formatted.entries.len();
        let written = match reader.write_office(
            &document,
            formatted.citations,
            formatted.entries,
            formatted.hanging_indent,
            &*cancelled,
        ) {
            Ok(written) => written,
            Err(refusal) => {
                cancel.check()?;
                return refused(FormatRefusal::Document(refusal));
            }
        };
        if let Err(reason) = output.create(self.settings_path(), "format-document", &written, cancel) {
            return copy_refusal(reason, cancel);
        }
        Ok(FormatResult::Written(FormatReport {
            kind,
            citations: scanned.citations.len(),
            references,
            placed: scanned.placed,
            left: scanned.left,
            style: request.style.clone(),
            output_locale: request.output_locale.clone(),
        }))
    }
    /// Welcome's practice sheet: each citation in turn, then the reference list.
    pub(crate) fn sample_document(
        &self,
        style: &str,
        citations: Vec<Vec<CitationItem>>,
        cancel: &Cancellation,
    ) -> Result<PickerPracticePaper, EngineError> {
        let state = self.state()?;
        let resolved = crate::settings::custom_styles::resolve(style, None).map_err(formatter_error)?;
        let mut items = Vec::new();
        let clusters: Vec<_> = citations
            .into_iter()
            .map(|cited| {
                let start = items.len();
                items.extend(cited);
                ibis_csl::Cluster {
                    items: (start..items.len()).collect(),
                    note: 0,
                    unsorted: false,
                }
            })
            .collect();
        within_document(items.len())?;
        let request = office_request(style, None, items);
        match self.render_office(
            state.index.snapshot(),
            &resolved,
            request,
            &clusters,
            cancel,
            &mut |_, _| (),
        )? {
            ibis_csl::DocumentAnswer::Formatted(written) => Ok(PickerPracticePaper {
                citations: written
                    .citations
                    .iter()
                    .map(|runs| runs.iter().map(|run| run.text.as_str()).collect())
                    .collect(),
                references: written.entries,
            }),
            ibis_csl::DocumentAnswer::Refused(_) => Err(error(ErrorCode::BadInput)),
        }
    }

    /// Compare typed entries with the same processor and preferences as Word.
    /// An unavailable style or an unrenderable item supplies no extra evidence.
    pub(in crate::service) fn typed_entries(
        &self,
        snapshot: &ibis_core::contract::Snapshot,
        prefs: Option<&str>,
        style: Option<&str>,
        items: Vec<CitationItem>,
        cancel: &Cancellation,
    ) -> Result<Vec<(usize, String)>, EngineError> {
        if items.is_empty() || within_document(items.len()).is_err() {
            return Ok(Vec::new());
        }
        let (style, locale, options) =
            super::Field::document_preferences(super::FieldsApp::Word, prefs, std::iter::empty())
                .unwrap_or_else(|| (style.unwrap_or("apa").to_owned(), None, Default::default()));
        let Ok(resolved) = crate::settings::custom_styles::resolve(&style, locale.as_deref()) else {
            return Ok(Vec::new());
        };
        let clusters: Vec<_> = (0..items.len())
            .map(|i| ibis_csl::Cluster {
                items: vec![i],
                note: 0,
                unsorted: false,
            })
            .collect();
        let result = self.render_office(
            snapshot,
            &resolved.with_document_options(options),
            office_request(&style, locale.as_deref(), items),
            &clusters,
            cancel,
            &mut |_, _| (),
        );
        cancel.check()?;
        let Ok(ibis_csl::DocumentAnswer::Formatted(doc)) = result else {
            return Ok(Vec::new());
        };
        Ok(doc
            .entries
            .iter()
            .zip(&doc.entry_items)
            .filter_map(|(entry, &item)| Some((item?, entry.content.iter().map(|run| run.text.as_str()).collect())))
            .collect())
    }

    pub(super) fn render_office(
        &self,
        snapshot: &ibis_core::contract::Snapshot,
        resolved: &ibis_csl::ResolvedOutput,
        request: CitationRequest,
        clusters: &[ibis_csl::Cluster],
        cancel: &Cancellation,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<ibis_csl::DocumentAnswer, EngineError> {
        let formatter = self.formatting.formatter()?;
        cancel.check()?;
        let task = formatter
            .submit_document(snapshot, &request, resolved, clusters)
            .map_err(|failure| match failure {
                // Too much other work says nothing about this document's size.
                ibis_csl::FormatError::Busy => error(ErrorCode::Internal),
                failure => formatter_error(failure),
            })?;
        let _registration = cancel.track(task.cancellation())?;
        let answer = task.wait_document(moved);
        cancel.check()?;
        answer.map_err(formatter_error)
    }
}

/// Whether Ibis writes a document with this many cited references.
pub(super) fn within_document(count: usize) -> Result<(), EngineError> {
    if count > ibis_core::syntax::MAX_DOCUMENT_ITEMS {
        return Err(error(ErrorCode::ResourceLimit));
    }
    Ok(())
}

fn copy_refusal(reason: CopyError, cancel: &Cancellation) -> Result<FormatResult, EngineError> {
    let refusal = match reason {
        CopyError::Document(reason) => {
            cancel.check()?;
            FormatRefusal::Document(reason)
        }
        CopyError::Engine(reason) => return Err(reason),
        CopyError::SameFile => FormatRefusal::SameFile,
        CopyError::OutputExists => FormatRefusal::OutputExists,
        CopyError::OutputUnwritable => FormatRefusal::OutputUnwritable,
    };
    Ok(FormatResult::Refused(refusal))
}

pub(super) fn office_request(style: &str, locale: Option<&str>, items: Vec<CitationItem>) -> CitationRequest {
    CitationRequest {
        strict: true,
        items,
        form: CitationForm::Normal,
        keep_order: false,
        output: OutputSpec::Csl { style: style.into() },
        input_language: None,
        output_locale: locale.map(str::to_owned),
    }
}

pub(super) fn affix(text: &str, scan: bool) -> Result<RichText, EngineError> {
    if scan {
        return ibis_core::syntax::scannable::affix_runs(text)
            .ok_or_else(|| EngineError::citation(CitationError::InvalidRichText));
    }
    Ok(plain(text))
}

/// The words after a citation, with the comma the document writes before them.
pub(super) fn suffix(cite: &ibis_core::contract::Cite, scan: bool) -> Result<RichText, EngineError> {
    if cite.comma {
        return Ok(plain(&format!(", {}", cite.suffix)));
    }
    affix(&cite.suffix, scan)
}

pub(super) fn plain(text: &str) -> RichText {
    if text.is_empty() {
        return Vec::new();
    }
    vec![TextRun {
        text: text.to_owned(),
        italic: false,
        bold: false,
        script: Script::Normal,
    }]
}

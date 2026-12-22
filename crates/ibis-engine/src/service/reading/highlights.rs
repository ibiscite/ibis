//! The person's own highlights and notes from Zotero's reader, read only when
//! asked: never part of search, so a library with thousands of them costs
//! nothing until one reference's list is opened.
use super::*;
use crate::request::HighlightsRequest;
use ibis_sources::zotero_local::{AnnotationKind, ItemAnnotation};

/// Highlights one answer lists at most; `next` goes on.
pub const MAX_HIGHLIGHTS: usize = 100;

/// What the person marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HighlightKind {
    Highlight,
    Underline,
    /// A sticky note: a comment only.
    Note,
    /// Words typed on the page: a comment only.
    Text,
}

/// One highlight, underline or note, in reading order.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HighlightEntry {
    pub kind: HighlightKind,
    /// The marked words; null for a note or typed text.
    pub text: Option<String>,
    /// The person's own comment.
    pub comment: Option<String>,
    /// The page as Zotero shows it, usually the printed page.
    pub page: Option<String>,
    /// The colour, as `#rrggbb`.
    pub color: Option<String>,
    /// The marked words and their citation with the page, ready to paste.
    /// Null for a note, or without a page.
    pub citation: Option<String>,
    /// Opens the PDF in Zotero at this highlight.
    pub zotero_uri: Option<String>,
}

/// A Zotero reference's highlights and notes, from Zotero's reader.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HighlightsResult {
    pub highlights: Vec<HighlightEntry>,
    /// How many the reference has in all.
    pub total: u32,
    /// `from` for the rest, when more are left.
    pub next: Option<u32>,
}

impl Engine {
    pub fn highlights(
        &self,
        request: &HighlightsRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<HighlightsResult>, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let parent = select(state.index.snapshot(), &state.libraries, &request.item)?;
        let id = state.counterpart(parent.object.id());
        let library = state
            .libraries
            .get(&id.library)
            .filter(|_| matches!(parent.object, LibraryObject::Record(_)))
            .and_then(|info| info.zotero)
            .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::ZoteroReferenceNeeded))?;
        let (reading, port) = self.zotero_reading()?;
        let found = reading
            .annotations(&mut ibis_sources::zotero_source::LocalZotero::on_port(port), id, {
                let cancel = cancel.clone();
                Arc::new(move || cancel.is_cancelled())
            })
            .map_err(sources::zotero_error)?;
        cancel.check()?;
        let total = found.len();
        let from = request.from.unwrap_or_default() as usize;
        if from > total {
            return Err(error(ErrorCode::BadInput));
        }
        let window = &found[from..total.min(from + MAX_HIGHLIGHTS)];
        // One citation per page, so a page with many highlights formats once.
        let mut cited: BTreeMap<&str, String> = BTreeMap::new();
        for page in window
            .iter()
            .filter(|found| !found.text.is_empty())
            .filter_map(|found| found.page_label.as_deref())
        {
            if cited.contains_key(page) {
                continue;
            }
            cancel.check()?;
            cited.insert(
                page,
                self.page_citation(&state, parent.object.id(), page, request.style.as_deref(), cancel)?,
            );
        }
        let highlights = window.iter().map(|found| entry(found, library, &cited)).collect();
        let shown = from + window.len();
        let value = HighlightsResult {
            highlights,
            total: u32::try_from(total).unwrap_or(u32::MAX),
            next: (shown < total).then(|| u32::try_from(shown).unwrap_or(u32::MAX)),
        };
        ensure_budget(&value)?;
        Ok(health::Checked {
            source_health: consulted(&state, &request.item, &id.library),
            value,
        })
    }

    /// The reference cited at one page, in `style`.
    fn page_citation(
        &self,
        state: &State,
        item: &ItemRef,
        page: &str,
        style: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<String, EngineError> {
        let citation = CitationRequest {
            items: vec![CitationItem {
                item: item.clone(),
                expected_cite: None,
                locator: Some(Locator {
                    term: LocatorTerm::Page,
                    value: page.to_owned(),
                }),
                form: None,
                prefix: vec![],
                suffix: vec![],
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
            }],
            output: OutputSpec::Csl {
                style: style.unwrap_or("apa").to_owned(),
            },
            strict: true,
            form: CitationForm::Normal,
            keep_order: false,
            input_language: None,
            output_locale: None,
        };
        let context = receipt::CitationContext::capture(state, &citation);
        let cited = self.cite_snapshot(&context, &citation, cancel)?;
        Ok(cited
            .copy_content(1)
            .ok_or_else(|| error(ErrorCode::Internal))?
            .text
            .to_owned())
    }
}

fn entry(
    found: &ItemAnnotation,
    library: ibis_core::zotero::Library,
    cited: &BTreeMap<&str, String>,
) -> HighlightEntry {
    let words = Some(found.text.clone()).filter(|text| !text.is_empty());
    HighlightEntry {
        kind: match found.kind {
            AnnotationKind::Highlight => HighlightKind::Highlight,
            AnnotationKind::Underline => HighlightKind::Underline,
            AnnotationKind::Note => HighlightKind::Note,
            AnnotationKind::Text => HighlightKind::Text,
        },
        citation: words
            .as_ref()
            .zip(found.page_label.as_deref().and_then(|page| cited.get(page)))
            .map(|(words, citation)| format!("“{words}” {citation}")),
        text: words,
        comment: Some(found.comment.clone()).filter(|comment| !comment.is_empty()),
        page: found.page_label.clone(),
        color: found.color.clone(),
        zotero_uri: ibis_sources::zotero_local::open::annotation_uri(library, &found.attachment, &found.key),
    }
}

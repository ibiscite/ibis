//! The person's own highlights and notes from Ibis and Zotero, read only when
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
    /// The printed label, when known.
    pub page: Option<String>,
    /// The colour, as `#rrggbb`.
    pub color: Option<String>,
    /// The marked words and their citation with the page, ready to paste.
    /// Null for a note, or without a page.
    pub citation: Option<String>,
    /// Opens the PDF in Zotero at this highlight.
    pub zotero_uri: Option<String>,
}

/// The highlights and notes on a reference.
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
        let id = parent.object.id();
        if !matches!(parent.object, LibraryObject::Record(_)) {
            return Err(ErrorCode::BadInput.into());
        }
        let mut found = Vec::new();
        // Resolve through the same attachment grant as Preview. Never look
        // up private annotations by an item key or a bare content hash.
        if let Some(settings) = &self.online_settings
            && crate::settings::library_root(settings)?
                .join(ibis_os::paths::PROFILE)
                .join("library.sqlite")
                .try_exists()
                .map_err(crate::library::store::unavailable)?
        {
            let target = crate::preview::PreviewTarget::Item {
                item: ItemSelector::Id(id.clone()),
                attachment: None,
            };
            if let Ok((source, revision, _)) = self.preview_snapshot(target, cancel) {
                let paper = crate::preview::marks::Paper {
                    reference: source.reference.as_ref().or(Some(id)),
                    unowned: false,
                    slot: &source.identity,
                    revision: &revision,
                    pages: ibis_sources::pdf::MAX_PAGES,
                };
                for found_mark in crate::preview::marks::read(settings, &paper)? {
                    let mark = found_mark.mark;
                    let text = Some(mark.quote).filter(|s| !s.is_empty());
                    found.push(HighlightEntry {
                        kind: if text.is_some() {
                            HighlightKind::Highlight
                        } else {
                            HighlightKind::Note
                        },
                        text,
                        comment: Some(mark.note).filter(|s| !s.is_empty()),
                        page: found_mark.anchor.and_then(|anchor| anchor.printed),
                        color: None,
                        citation: None,
                        zotero_uri: None,
                    });
                }
            }
        }
        let provider = state.counterpart(id);
        if let Some(library) = state.libraries.get(&provider.library).and_then(|info| info.zotero) {
            let (reading, port) = self.zotero_reading()?;
            let annotations = reading
                .annotations(
                    &mut ibis_sources::zotero_source::LocalZotero::on_port(port),
                    provider,
                    {
                        let cancel = cancel.clone();
                        Arc::new(move || cancel.is_cancelled())
                    },
                )
                .map_err(sources::zotero_error)?;
            found.extend(annotations.iter().map(|mark| entry(mark, library)));
        }
        cancel.check()?;
        let total = found.len();
        let from = request.from.unwrap_or_default() as usize;
        if from > total {
            return Err(error(ErrorCode::BadInput));
        }
        let mut highlights: Vec<_> = found.into_iter().skip(from).take(MAX_HIGHLIGHTS).collect();
        let mut cited = BTreeMap::new();
        for mark in &mut highlights {
            let (Some(words), Some(page)) = (&mark.text, &mark.page) else {
                continue;
            };
            cancel.check()?;
            if !cited.contains_key(page) {
                cited.insert(
                    page.clone(),
                    self.page_citation(&state, id, page, request.style.as_deref(), cancel)?,
                );
            }
            mark.citation = Some(format!("“{words}” {}", cited[page]));
        }
        let shown = from + highlights.len();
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

fn entry(found: &ItemAnnotation, library: ibis_core::zotero::Library) -> HighlightEntry {
    let words = Some(found.text.clone()).filter(|text| !text.is_empty());
    HighlightEntry {
        kind: match found.kind {
            AnnotationKind::Highlight => HighlightKind::Highlight,
            AnnotationKind::Underline => HighlightKind::Underline,
            AnnotationKind::Note => HighlightKind::Note,
            AnnotationKind::Text => HighlightKind::Text,
        },
        citation: None,
        text: words,
        comment: Some(found.comment.clone()).filter(|comment| !comment.is_empty()),
        page: found.page_label.clone(),
        color: found.color.clone(),
        zotero_uri: ibis_sources::zotero_local::open::annotation_uri(library, &found.attachment, &found.key),
    }
}

//! The person's own highlights and notes from Zotero, read only when
//! asked: never part of search, so a library with thousands of them costs
//! nothing until one reference's list is opened.
use super::*;
use crate::request::HighlightsRequest;
use ibis_core::contract::picker::{PickerHighlight, PickerHighlights, PickerRow};
use ibis_sources::zotero_local::{AnnotationKind, ItemAnnotation};
use ibis_sources::zotero_source::LocalZotero;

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
        let library = state.libraries.get(&id.library).and_then(|info| info.zotero);
        let found: Vec<_> = match library {
            Some(library) => {
                let marks = self.annotations(id, cancel)?;
                marks.iter().map(|mark| entry(mark, library)).collect()
            }
            None => Vec::new(),
        };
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
                match self.page_citation(&state, id, page.clone(), request.style.as_deref(), None, cancel) {
                    Ok(citation) => {
                        cited.insert(page.clone(), citation);
                    }
                    Err(e) if e.reason == Some(ErrorReason::AttachmentOutsideLibrary) => continue,
                    Err(e) => return Err(e),
                }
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

    fn annotations(&self, item: &ItemRef, cancel: &Cancellation) -> Result<Vec<ItemAnnotation>, EngineError> {
        let (reading, port) = self.zotero_reading()?;
        let cancel = cancel.clone();
        let stopped = Arc::new(move || cancel.is_cancelled());
        reading
            .annotations(&mut LocalZotero::on_port(port), item, stopped)
            .map_err(sources::zotero_error)
    }

    /// Unlike the Reader overlay, the row covers all this reference's attachments.
    /// Read only on demand, and don't show a result for a replaced record.
    pub(crate) fn picker_highlights(
        &self,
        row: &PickerRow,
        language: Language,
        cancel: &Cancellation,
    ) -> PickerHighlights {
        let current = || -> Result<(), EngineError> {
            let state = self.state()?;
            let info = state.libraries.get(&row.id.library).ok_or(ErrorCode::NotFound)?;
            let snapshot = state.index.snapshot();
            let item = snapshot.get(&row.id).ok_or(ErrorCode::NotFound)?;
            if info.zotero.is_none()
                || info.refresh_error.is_some()
                || !matches!(item.object, LibraryObject::Record(_))
                || item.fingerprints.cite != row.cite
            {
                return Err(ErrorCode::NotFound.into());
            }
            Ok(())
        };
        let read = || -> Result<Vec<PickerHighlight>, EngineError> {
            current()?;
            let found = self.annotations(&row.id, cancel)?;
            current()?;
            let marks = found
                .into_iter()
                .filter(|mark| matches!(mark.kind, AnnotationKind::Highlight | AnnotationKind::Underline))
                .filter_map(|mark| {
                    let quote = PageWords::new(&mark.text).text;
                    (!quote.is_empty()).then(|| PickerHighlight {
                        page: mark
                            .page_label
                            .map(|page| crate::catalogue::say(language, "word-pane-printed-page", &[("page", &page)])),
                        quote,
                        comment: Some(mark.comment).filter(|comment| !comment.is_empty()),
                    })
                })
                .collect::<Vec<_>>();
            // Leave room for the rest of the picker reply.
            crate::wire::serialized_size(&marks, crate::protocol::MAX_RESULT_BYTES / 2)
                .map_err(|_| ErrorCode::ResourceLimit)?;
            Ok(marks)
        };
        let (marks, message) = match read() {
            Ok(marks) if !marks.is_empty() => (marks, None),
            Ok(_) => (vec![], Some("picker-highlights-empty")),
            Err(_) => (vec![], Some("picker-highlights-unavailable")),
        };
        PickerHighlights {
            title: crate::catalogue::say(language, "picker-row-highlights", &[]),
            reference: row.title.clone(),
            marks,
            message: message.map(|key| crate::catalogue::say(language, key, &[])),
        }
    }

    /// What the person marked in one open PDF, and in none of its reference's others.
    pub(crate) fn marked(
        &self,
        source: &crate::preview::PreviewSource,
        cancel: &Cancellation,
    ) -> Result<Vec<ItemAnnotation>, EngineError> {
        let (Some(item), Some(_)) = (&source.reference, &source.selected) else {
            return Ok(Vec::new());
        };
        let state = self.state()?;
        let library = state.libraries.get(&item.library);
        if library.and_then(|info| info.zotero).is_none() {
            return Ok(Vec::new());
        }
        let here = |mark: &ItemAnnotation| crate::picker::pdf_places::key(item, &mark.attachment) == source.identity;
        let mut found = self.annotations(item, cancel)?;
        found.retain(here);
        Ok(found)
    }

    /// The reference cited at one page, in `style`. A fault in another entry of
    /// the library does not stop it; one in this reference, a library that could
    /// not be read again or a style that leaves something out does.
    pub(super) fn page_citation(
        &self,
        state: &State,
        item: &ItemRef,
        page: String,
        style: Option<&str>,
        expected_cite: Option<Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<String, EngineError> {
        let mut citation = CitationRequest {
            items: vec![CitationItem {
                expected_cite,
                locator: Some(Locator {
                    term: LocatorTerm::Page,
                    value: page,
                }),
                ..CitationItem::new(item.clone())
            }],
            output: OutputSpec::Csl {
                style: style.unwrap_or("apa").to_owned(),
            },
            strict: false,
            form: CitationForm::Normal,
            keep_order: false,
            input_language: None,
            output_locale: None,
        };
        let context = receipt::CitationContext::capture(state, &citation);
        let cited = self.cite_snapshot(&context, &citation, cancel)?;
        if let Some(copy) = cited.copy_content(1)
            && context.source_failure.is_none()
            && cited.losses.is_empty()
            && cited
                .warnings
                .iter()
                .all(|warning| warning.code != CitationWarningCode::SourceField)
        {
            return Ok(copy.text.to_owned());
        }
        // The strict answer says which of them it was.
        citation.strict = true;
        self.cite_snapshot(&context, &citation, cancel)?;
        Err(error(ErrorCode::Internal))
    }
}

fn entry(found: &ItemAnnotation, library: ibis_core::zotero::Library) -> HighlightEntry {
    let words = Some(PageWords::new(&found.text).text).filter(|text| !text.is_empty());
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

#[cfg(test)]
mod tests {
    use super::sources::zotero_fixture::Server;
    use super::*;
    use crate::preview::PreviewTarget;

    #[test]
    fn the_reader_shows_what_was_marked_in_the_open_pdf_only() {
        let folder = crate::test_support::scratch().unwrap();
        let storage = folder.path().join("storage/PDFA0001");
        std::fs::create_dir_all(&storage).unwrap();
        let file = storage.join("Invented atlas.pdf");
        std::fs::write(&file, b"%PDF-1.4\ninvented").unwrap();
        let server = Server::new();
        server.attachment.lock().unwrap()["data"]["filename"] = json!("Invented atlas.pdf");
        *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(&file).unwrap().into());
        *server.highlight.lock().unwrap() = Some(json!({
            "key":"ANNO0001","itemType":"annotation","parentItem":"PDFA0001","annotationType":"highlight",
            "annotationText":"Invented brass lantern.","annotationComment":"Key claim","annotationPageLabel":"12"
        }));
        let engine = Engine::with_zotero_port(server.port).unwrap();
        let cancel = Cancellation::default();
        engine
            .dispatch(crate::Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
            .unwrap();
        let open = |target| engine.preview_snapshot(target, &cancel).unwrap().0;
        let item = serde_json::from_value(json!({"by":"key","value":"Synthetic2026"})).unwrap();
        let mut source = open(PreviewTarget::Item { item, attachment: None });
        let marks = engine.marked(&source, &cancel).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(
            (marks[0].text.as_str(), marks[0].comment.as_str()),
            ("Invented brass lantern.", "Key claim")
        );
        assert_eq!(marks[0].page_label.as_deref(), Some("12"));

        // Another PDF of the same reference has none of them, and neither has a loose file.
        source.identity = Fingerprint::of_bytes(b"another PDF");
        assert!(engine.marked(&source, &cancel).unwrap().is_empty());
        let loose = open(PreviewTarget::File(file));
        assert!(engine.marked(&loose, &cancel).unwrap().is_empty());
    }
}

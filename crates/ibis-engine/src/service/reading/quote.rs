use super::*;

/// A quotation found on one verified physical page of the reference's PDF.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteResult {
    /// The PDF's wording and case, with whitespace, ligatures and line-end hyphenation normalized.
    pub quote: String,
    /// The physical page, from 1.
    #[schemars(range(min = 1))]
    pub pdf_page: u32,
    /// The PDF's verified printed label, if available.
    pub cite_page: Option<String>,
    /// The quotation and formatted citation, ready to paste. Null without a printed page to cite.
    pub text: Option<String>,
    /// Where the quotation was found and whether the printed page needs checking.
    pub notice: String,
}

impl Engine {
    pub fn quote(
        &self,
        request: &QuoteRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<QuoteResult>, EngineError> {
        let words = normalize(&request.quote);
        if words.is_empty() || request.quote.chars().count() > 1024 {
            return Err(error(ErrorCode::BadInput));
        }
        let supplied_page = request.page.as_deref().map(str::trim);
        if supplied_page == Some("") {
            return Err(error(ErrorCode::BadInput));
        }
        let (state, parent, document) = self.attachment_text(&request.attachment, true, cancel)?;
        let (pdf_page, quote) = locate(&document, &words, request.pdf_page, cancel)?;
        let cite_page = document.cite_page(pdf_page);
        let text = if let Some(page) = cite_page.as_deref().or(supplied_page) {
            let citation = CitationRequest {
                items: vec![CitationItem {
                    item: parent.object.id().clone(),
                    expected_cite: request.expected_cite.clone(),
                    locator: Some(Locator {
                        term: LocatorTerm::Page,
                        value: page.into(),
                    }),
                    form: None,
                    prefix: vec![],
                    suffix: vec![],
                    suppress_author: false,
                    annotation: None,
                    expected_annotation_cite: None,
                }],
                output: OutputSpec::Csl {
                    style: request.style.clone().unwrap_or_else(|| "apa".into()),
                },
                strict: true,
                form: CitationForm::Normal,
                keep_order: false,
                input_language: None,
                output_locale: None,
            };
            // Match and cite against the same library snapshot.
            let context = receipt::CitationContext::capture(&state, &citation);
            let cited = self.cite_snapshot(&context, &citation, cancel)?;
            let copy = cited.copy_content(1).ok_or_else(|| error(ErrorCode::Internal))?;
            Some(format!("“{quote}” {}", copy.text))
        } else {
            None
        };
        let page = pdf_page.to_string();
        let (message, args) = match (cite_page.as_deref(), supplied_page) {
            (Some(label), _) => (
                "quote-found-printed-page",
                vec![("page", page.as_str()), ("label", label)],
            ),
            (None, Some(label)) => (
                "quote-found-supplied-page",
                vec![("page", page.as_str()), ("label", label)],
            ),
            (None, None) => ("quote-found-unknown-page", vec![("page", page.as_str())]),
        };
        let notice = crate::catalogue::text(message, None, &args).ok_or_else(|| error(ErrorCode::Internal))?;
        let value = QuoteResult {
            quote,
            pdf_page,
            cite_page,
            text,
            notice,
        };
        ensure_budget(&value)?;
        Ok(health::Checked {
            value,
            source_health: own_health(&state, &parent),
        })
    }
}

fn locate(
    document: &DocumentText,
    words: &str,
    requested_page: Option<u32>,
    cancel: &Cancellation,
) -> Result<(u32, String), EngineError> {
    let Body::Pages(pages) = &document.body else {
        return Err(no_such_pages());
    };
    let start = requested_page.map_or(Ok(0), |page| page.checked_sub(1).ok_or_else(no_such_pages))? as usize;
    if start >= pages.len() {
        return Err(no_such_pages());
    }
    let end = if requested_page.is_some() {
        start + 1
    } else {
        pages.len()
    };
    let query = fold(words).0;
    let mut found = None;
    for (index, body) in pages.iter().enumerate().take(end).skip(start) {
        cancel.check()?;
        let body = normalize(body);
        let (folded, origins) = fold(&body);
        let mut matches = matched_ranges(&body, &query, &folded, &origins).map(|(start, end)| &body[start..end]);
        let Some(first) = matches.next() else { continue };
        if found.is_some() {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::QuoteMultiplePages,
            ));
        }
        let quote = if first == words {
            first
        } else {
            matches.find(|text| *text == words).unwrap_or(first)
        };
        let page = u32::try_from(index + 1).map_err(|_| error(ErrorCode::ResourceLimit))?;
        found = Some((page, quote.to_owned()));
    }
    found.ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::QuoteNotFound))
}

/// Normalize line wrapping and presentation ligatures while keeping the source's case and punctuation.
pub(super) fn normalize(text: &str) -> String {
    let text = clean(text);
    let mut normalized = String::with_capacity(text.len());
    for (index, word) in dehyphenated(&text).split_whitespace().enumerate() {
        if index != 0 {
            normalized.push(' ');
        }
        for character in word.chars() {
            if ('\u{fb00}'..='\u{fb06}').contains(&character) {
                normalized.extend(std::iter::once(character).nfkc());
            } else {
                normalized.push(character);
            }
        }
    }
    normalized
}

use super::*;

/// A quotation found on one verified physical page of the reference's PDF.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteResult {
    /// The same work as Find, even when the printed page is unknown.
    pub citekey: Option<String>,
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
        let supplied_last = request.last_page.as_deref().map(str::trim);
        if supplied_page == Some("") || supplied_last == Some("") {
            return Err(error(ErrorCode::BadInput));
        }
        // Words that run on to the next page name both pages.
        let next = match (request.pdf_page, request.last_pdf_page) {
            (_, None) if supplied_last.is_some() => return Err(error(ErrorCode::BadInput)),
            (_, None) => None,
            (Some(first), Some(last)) if first.checked_add(1) == Some(last) => Some(last),
            _ => return Err(error(ErrorCode::BadInput)),
        };
        let (state, parent, document) = self.attachment_text(&request.attachment, true, cancel)?;
        let (pdf_page, quote, across) = match (request.pdf_page, next) {
            (Some(first), Some(_)) => locate_across(&document, &words, first, cancel)?,
            _ => {
                let (page, quote) = locate(&document, &words, request.pdf_page, cancel)?;
                (page, quote, false)
            }
        };
        // A page the reader numbered, when the PDF has no label for it.
        let supplied = |page: u32| match next {
            None => supplied_page,
            Some(last) if page == last => supplied_last,
            Some(_) => supplied_page.filter(|_| Some(page) == request.pdf_page),
        };
        let cite_page = document.cite_page(pdf_page);
        let first = cite_page.as_deref().or(supplied(pdf_page));
        // Both pages need a number to cite the range; otherwise the first page is cited alone.
        let next_page = pdf_page.saturating_add(1);
        let last = document.cite_page(next_page);
        let last = across.then(|| last.as_deref().or(supplied(next_page))).flatten();
        let range = first.zip(last).filter(|(first, last)| first != last);
        // The style formats the range and its dash.
        let locator = range.map_or_else(
            || first.map(str::to_owned),
            |(first, last)| Some(format!("{first}-{last}")),
        );
        let text = if let Some(page) = locator {
            let citation = CitationRequest {
                items: vec![CitationItem {
                    item: parent.object.id().clone(),
                    expected_cite: request.expected_cite.clone(),
                    locator: Some(Locator {
                        term: LocatorTerm::Page,
                        value: page,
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
        let following = next_page.to_string();
        let pages = range.map(|(first, last)| format!("{first}\u{2013}{last}"));
        let (message, args) = match (pages.as_deref(), cite_page.as_deref(), supplied(pdf_page)) {
            (Some(pages), _, _) => (
                "quote-found-across-pages",
                vec![("page", page.as_str()), ("next", following.as_str()), ("label", pages)],
            ),
            (None, Some(label), _) => (
                "quote-found-printed-page",
                vec![("page", page.as_str()), ("label", label)],
            ),
            (None, None, Some(label)) => (
                "quote-found-supplied-page",
                vec![("page", page.as_str()), ("label", label)],
            ),
            (None, None, None) => ("quote-found-unknown-page", vec![("page", page.as_str())]),
        };
        let notice = crate::catalogue::text(message, None, &args).ok_or_else(|| error(ErrorCode::Internal))?;
        let value = QuoteResult {
            citekey: passage_key(&state, &parent),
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

/// Words that run from the end of page `first` onto the next, with whether they
/// do. Words that lie within one of the two pages are found as on that page.
fn locate_across(
    document: &DocumentText,
    words: &str,
    first: u32,
    cancel: &Cancellation,
) -> Result<(u32, String, bool), EngineError> {
    let Body::Pages(pages) = &document.body else {
        return Err(no_such_pages());
    };
    let index = first.checked_sub(1).ok_or_else(no_such_pages)? as usize;
    let (Some(before), Some(after)) = (pages.get(index), pages.get(index + 1)) else {
        return Err(no_such_pages());
    };
    cancel.check()?;
    let before = normalize(before);
    // One text, so a word hyphenated across the page break is joined again.
    let joined = normalize(&format!("{before}\n{}", normalize(after)));
    // Where the first page's text ends: at the space between pages, or before the hyphen that went.
    let boundary = if joined.starts_with(before.as_str()) {
        before.len()
    } else {
        before.char_indices().next_back().map_or(0, |(at, _)| at)
    };
    let query = fold(words).0;
    let (folded, origins) = fold(&joined);
    let mut crossing = matched_ranges(&joined, &query, &folded, &origins)
        .filter(|&(start, end)| start < boundary && end > boundary)
        .map(|(start, end)| &joined[start..end]);
    if let Some(found) = crossing.next() {
        let quote = if found == words {
            found
        } else {
            crossing.find(|text| *text == words).unwrap_or(found)
        };
        return Ok((first, quote.to_owned(), true));
    }
    let next = first.checked_add(1).ok_or_else(no_such_pages)?;
    let (page, quote) =
        locate(document, words, Some(first), cancel).or_else(|_| locate(document, words, Some(next), cancel))?;
    Ok((page, quote, false))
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

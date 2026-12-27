use super::*;

/// A quotation found on one verified physical page of the reference's PDF.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteResult {
    /// Reopen this version of the attachment at `pdf_page` with `read` or `page_image`.
    pub attachment: String,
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
        let words = PageWords::new(&request.quote).text;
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
            let cited = self.page_citation(
                &state,
                &parent.object.id().clone(),
                page,
                request.style.as_deref(),
                request.expected_cite.clone(),
                cancel,
            )?;
            Some(format!("“{quote}” {cited}"))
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
            attachment: request.attachment.clone(),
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
    let boundary = before.chars().count();
    let joined = PageWords::new(&format!("{before}\n{after}"));
    let query = PageWords::query(words);
    if let Some(found) = joined
        .matches(&query)
        .filter(|m| m.chars.start < boundary && m.chars.end > boundary + 1)
        .min_by_key(|m| m.quote != words)
    {
        return Ok((first, found.quote, true));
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
    let query = PageWords::query(words);
    let mut found = None;
    for (index, body) in pages.iter().enumerate().take(end).skip(start) {
        cancel.check()?;
        let page = PageWords::new(body);
        let Some(hit) = page.matches(&query).min_by_key(|m| m.quote != words) else {
            continue;
        };
        if found.is_some() {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::QuoteMultiplePages,
            ));
        }
        let page = u32::try_from(index + 1).map_err(|_| error(ErrorCode::ResourceLimit))?;
        found = Some((page, hit.quote));
    }
    found.ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::QuoteNotFound))
}

/// Keep a changed initial, drop an added ending or [sic], and compare the
/// phrases on either side of each replacement across a short gap.
pub(super) fn without_insertions(mut query: &str) -> Option<Vec<String>> {
    if !query.contains('[') {
        return None;
    }
    let mut out = String::new();
    let mut phrases = Vec::new();
    while let Some((before, rest)) = query.split_once('[') {
        let (insert, after) = rest.split_once(']')?;
        if insert.is_empty() || insert.contains('[') || before.contains(']') {
            return None;
        }
        out.push_str(before);
        let letter = insert.chars().count() == 1 && insert.starts_with(char::is_alphabetic);
        if letter && after.starts_with(char::is_alphabetic) {
            out.push_str(insert);
        } else if insert == "sic" || (letter && before.ends_with(char::is_alphabetic)) {
            if after.starts_with(['.', ',', ':', ';', '!', '?']) {
                out.truncate(out.trim_end().len());
            }
        } else {
            phrases.push(std::mem::take(&mut out));
        }
        query = after;
    }
    out.push_str(query);
    phrases.push(out);
    for phrase in &mut phrases {
        *phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    // A free omission needs more evidence than a corrected initial or suffix.
    if query.contains(']')
        || (phrases.len() > 1
            && phrases
                .iter()
                .flat_map(|phrase| phrase.split("..."))
                .flat_map(str::split_whitespace)
                .filter(|word| word.chars().any(char::is_alphanumeric))
                .count()
                < 3)
    {
        return None;
    }
    Some(phrases)
}

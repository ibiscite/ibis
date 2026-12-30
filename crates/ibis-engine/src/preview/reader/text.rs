use super::*;

/// Where to open a page to read these words: an inch above them, in thousandths
/// of a point, so the lines before them are in view.
pub(super) fn before(page: u32, words: &[PreviewRect]) -> PreviewPlace {
    PreviewPlace {
        page,
        y: words.first().map_or(0, |line| line.top.saturating_sub(72_000).max(0)),
    }
}

pub(in crate::preview) fn quote_hit(
    page: u32,
    text: &PageText,
    quote: &str,
    require_unique: bool,
) -> Option<PreviewHit> {
    let (range, snippet) = if require_unique {
        (PageWords::quote_on_pdf(&text.text, quote)?, quote.to_owned())
    } else {
        let words = PageWords::new(&text.text);
        let hit = words.matches(&PageWords::query(quote)).next()?;
        (hit.chars, hit.quote)
    };
    let rects = text_rects(text, range.start, range.end);
    rects.first()?;
    Some(PreviewHit {
        place: before(page, &rects),
        rects,
        snippet,
        sentence: None,
    })
}

/// Where a search's words are on a page, to mark them there.
pub(in crate::preview) fn passage_hit(page: u32, text: &PageText, passage: &Passage) -> Option<PreviewHit> {
    let place = passage.place(&text.text)?;
    let rects: Vec<_> = place
        .found
        .iter()
        .flat_map(|found| text_rects(text, found.start, found.end))
        .collect();
    let snippet = |range: &std::ops::Range<usize>| PageWords::selection(&text.text, range.clone());
    let words = sentence(&text.text, &place.found, &passage.mentions(&text.text));
    Some(PreviewHit {
        place: before(page, &rects),
        rects,
        snippet: place.found.iter().map(snippet).collect::<Vec<String>>().join(" … "),
        sentence: Some(words).filter(|words| !words.is_empty()),
    })
}

/// The most characters of one sentence to show, and how many of them come before the found words
/// when it is longer.
pub(super) const SENTENCE: usize = 240;
const LEAD: usize = 80;

/// Words that end with a full stop in the middle of a sentence, as papers use them.
const SHORT: [&str; 16] = [
    "al", "ca", "cf", "ch", "dr", "ed", "eq", "eqs", "fig", "figs", "no", "pp", "prof", "st", "vol", "vs",
];

/// Where the sentences of a page are. "Vale et al. The", "Fig. 3A" and "J. Marsh" end none.
fn sentences(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut sentences: Vec<std::ops::Range<usize>> = Vec::new();
    for (start, piece) in text.split_sentence_bound_indices() {
        let end = start + piece.trim_end().len();
        match sentences.last_mut() {
            Some(last) if goes_on(&text[last.clone()]) && !text[last.end..start].contains('\n') => last.end = end,
            _ => sentences.push(start..end),
        }
    }
    sentences
}

fn goes_on(piece: &str) -> bool {
    let Some(word) = piece
        .strip_suffix('.')
        .and_then(|piece| piece.rsplit(|c: char| !c.is_alphabetic()).next())
    else {
        return false;
    };
    // "e.g. Norway" and "i.e. Norway"
    let latin = ["e.g.", "i.e."].iter().any(|short| piece.ends_with(short));
    let mut letters = word.chars();
    let initial = letters.next().is_some_and(char::is_uppercase) && letters.next().is_none();
    latin || initial || SHORT.contains(&word.to_lowercase().as_str())
}

/// The sentences the found words are in, as they read, with every searched word in them marked. Two
/// at the most; a long one is cut between words.
pub(super) fn sentence(
    raw: &str,
    found: &[std::ops::Range<usize>],
    mentions: &[std::ops::Range<usize>],
) -> Vec<PreviewWords> {
    let page = PageWords::new(raw);
    let text = page.text.as_str();
    let bytes = |chars: &[std::ops::Range<usize>]| -> Vec<std::ops::Range<usize>> {
        let places = chars.iter().map(|chars| page.bytes(chars));
        places.filter(|at| !at.is_empty()).collect()
    };
    let (found, mentions) = (bytes(found), bytes(mentions));
    let back = |from: usize, count: usize| text[..from].char_indices().rev().nth(count).map_or(0, |(at, _)| at);
    let ahead = |from: usize, count: usize| {
        text[from..]
            .char_indices()
            .nth(count)
            .map_or(text.len(), |(at, _)| from + at)
    };
    let mut words: Vec<PreviewWords> = Vec::new();
    let mut add = |text: &str, found: bool| match words.last_mut() {
        _ if text.is_empty() => (),
        Some(last) if last.found == found => last.text.push_str(&text.replace('\n', " ")),
        _ => words.push(PreviewWords {
            text: text.replace('\n', " "),
            found,
        }),
    };
    let mut shown = 0;
    for whole in sentences(text) {
        let inside: Vec<_> = found
            .iter()
            .map(|at| at.start.max(whole.start)..at.end.min(whole.end))
            .filter(|at| at.start < at.end)
            .collect();
        let Some(first) = inside.first().cloned() else { continue };
        if shown == 2 {
            break;
        }
        let long = text[whole.clone()].chars().count() > SENTENCE;
        let mut cut = whole.clone();
        if long {
            let lead = back(first.start, LEAD).max(whole.start);
            if lead > whole.start {
                cut.start = text[lead..first.start]
                    .find(' ')
                    .map_or(first.start, |at| lead + at + 1);
            }
            let end = ahead(cut.start, SENTENCE).min(whole.end);
            if end < whole.end {
                cut.end = text[first.end.min(end)..end]
                    .rfind(' ')
                    .map_or(end, |at| first.end.min(end) + at);
            }
        }
        if shown > 0 {
            add(" ", false);
        }
        if cut.start > whole.start {
            add("… ", false);
        }
        let mut at = cut.start;
        let mut marks = inside;
        marks.extend(mentions.iter().cloned());
        marks.sort_by_key(|mark| mark.start);
        for found in marks
            .iter()
            .filter(|found| found.end <= cut.end && found.start >= cut.start)
        {
            if found.end <= at {
                continue;
            }
            add(&text[at.min(found.start)..found.start], false);
            add(&text[found.start.max(at)..found.end], true);
            at = found.end.max(at);
        }
        add(&text[at..cut.end], false);
        if cut.end < whole.end {
            add(" …", false);
        }
        shown += 1;
    }
    words
}

/// The sentence a match is in, so that two matches of one word can be told apart.
pub(super) fn around(raw: &str, found: std::ops::Range<usize>) -> String {
    let words = sentence(raw, &[found], &[]);
    words.into_iter().map(|part| part.text).collect()
}

/// The sentence that a search found a reference by.
pub(crate) fn said(said: &Said) -> Vec<PreviewWords> {
    sentence(&said.text, &said.place.found, &said.mentions)
}

/// The first sentence of an abstract.
pub(crate) fn opening(text: &str) -> Option<String> {
    let text = ibis_core::model::reading_text(text);
    let heading = "abstract";
    let body = match text.get(..heading.len()) {
        Some(first) if first.eq_ignore_ascii_case(heading) => text[heading.len()..]
            .strip_prefix(|c: char| !c.is_alphanumeric())
            .map_or(&text[..], str::trim_start),
        _ => &text[..],
    };
    // Enough for one sentence: the rest of a long abstract is not read.
    let start = body
        .char_indices()
        .nth(4 * SENTENCE)
        .map_or(body, |(end, _)| &body[..end]);
    let first = start
        .split(char::is_whitespace)
        .next()
        .filter(|word| !word.is_empty())?;
    let words = sentence(start, std::slice::from_ref(&(0..first.chars().count())), &[]);
    Some(words.into_iter().map(|words| words.text).collect()).filter(|text: &String| !text.is_empty())
}

/// What to say about the page a search's words opened. Nothing when it is the only one.
pub(super) fn passage_notice(sought: Sought) -> Option<String> {
    Some(match sought {
        Sought { pages: 0, .. } => word("preview-passage-missing", &[]),
        Sought { whole: false, .. } => word("preview-passage-partly", &[]),
        Sought { pages: 1, .. } => return None,
        Sought { pages, .. } => word("preview-passage-several", &[("count", &pages.to_string())]),
    })
}

/// Keep disjoint lines in PDFium's reading order, including rotated columns.
pub(super) fn text_rects(words: &PageText, lo: usize, hi: usize) -> Vec<PreviewRect> {
    let bounds = |start: usize, end: usize| {
        words
            .chars
            .get(start..end)?
            .iter()
            .filter_map(|c| c.rect)
            .reduce(PreviewRect::union)
    };
    if words.runs.is_empty() {
        return bounds(lo, hi).into_iter().collect();
    }
    words
        .runs
        .iter()
        .filter_map(|run| bounds(lo.max(run.start as usize), hi.min(run.end as usize)))
        .collect()
}

/// Enter review mode from the opening mark so typing a quotation never
/// jumps the Reader to a partial match.
pub(super) fn quotation(query: &str) -> Option<&str> {
    let (open, close) = [('"', '"'), ('“', '”'), ('«', '»')]
        .into_iter()
        .find(|(open, _)| query.starts_with(*open))?;
    let words = query.strip_prefix(open)?;
    Some(words.strip_suffix(close).unwrap_or(words).trim())
}

/// Report any limit that kept candidates out of the sidebar.
pub(super) fn find_quotation(
    original: &str,
    previous: Option<(&PageText, &PageInfo)>,
    (info, text): (&PageInfo, &PageText),
    hits: &mut Vec<PreviewHit>,
    approximate: &mut Vec<PreviewHit>,
) -> Option<&'static str> {
    const LIMIT: usize = 100;
    let Ok(candidates) = crate::service::reading::quotation_hits(
        original,
        previous.map(|(text, info)| (text.text.as_str(), info.label.as_deref())),
        (&text.text, info.label.as_deref()),
        LIMIT + 1,
        || Ok::<(), std::convert::Infallible>(()),
    );
    let mut limited = (candidates.len() > LIMIT).then_some("preview-quote-limited");
    for candidate in candidates.into_iter().take(LIMIT) {
        // Bound retained geometry across a whole book, without displacing
        // any exact hit on a later page.
        if !candidate.exact && approximate.len() >= LIMIT {
            limited = Some("preview-find-incomplete");
            continue;
        }
        let (start, page) = previous.filter(|_| candidate.across).unwrap_or((text, info));
        let rects = text_rects(start, candidate.chars.start, candidate.chars.end);
        let label = if candidate.exact {
            "quote-exact"
        } else {
            "quote-approximate"
        };
        let number = page.page.to_string();
        let mark = if candidate.across {
            word(
                "preview-quote-across",
                &[("page", &number), ("next", &info.page.to_string())],
            )
        } else {
            word("preview-pdf-page", &[("page", &number)])
        };
        let output = if candidate.exact { &mut *hits } else { &mut *approximate };
        output.push(PreviewHit {
            place: before(page.page, &rects),
            rects,
            snippet: format!("{mark} · {} · {}", word(label, &[]), candidate.context),
            sentence: None,
        });
    }
    limited
}

pub(super) fn find_page(query: &str, page: u32, words: &PageText, hits: &mut Vec<PreviewHit>) {
    let reading = PageWords::new(&words.text);
    let prefixes = ["fig ", "fig. ", "figure "];
    let number = prefixes
        .iter()
        .find_map(|prefix| query.strip_prefix(prefix))
        .filter(|n| {
            let digits = n.strip_prefix(|c: char| c.is_ascii_alphabetic()).unwrap_or(n);
            !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) || ibis_core::locator::is_roman(n)
        });
    let aliases = number
        .into_iter()
        .flat_map(|n| prefixes.map(|p| format!("{p}{n}")))
        .filter(|q| q != query);
    let first = hits.len();
    for q in std::iter::once(query.to_owned()).chain(aliases) {
        for hit in reading.matches(&q) {
            if hits.len() >= 500 {
                return;
            }
            if q != query
                && (reading.text[..hit.bytes.start].ends_with(char::is_alphanumeric)
                    || reading.text[hit.bytes.end..].starts_with(char::is_alphanumeric))
            {
                continue;
            }
            let rects = text_rects(words, hit.chars.start, hit.chars.end);
            hits.push(PreviewHit {
                place: before(page, &rects),
                rects,
                snippet: around(&words.text, hit.chars),
                sentence: None,
            });
        }
    }
    if number.is_some() {
        hits[first..].sort_by_key(|h| h.place.y);
    }
}

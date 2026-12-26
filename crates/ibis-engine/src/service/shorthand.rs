//! What a search typed with shorthand (`see vale 417`) means, decided against
//! the library. A misread is a citation that is silently wrong, so the words
//! win wherever they are a reference's own (maintainer, 2026-11-18):
//!
//! - words that, as typed, match the library whole stay words (`room 22`);
//! - a locator never starts inside a title's words (`Room p53, 22` is page 22
//!   of "Room p53") nor takes a title's own comma as the one that asks for a
//!   page (`Essays, 2`);
//! - a title's opening word is never a signal (`See You Later 22`).
//!
//! A comma asks for the page: `room, 22`.

use super::{EngineError, ErrorCode, State, error};
use crate::{Cancellation, request::SearchRequest};
use ibis_core::search::SearchScope;
use ibis_core::{
    contract::{LibraryObject, LocatorTerm},
    locator::TrailingLocator,
    search::{MatchField, RecordHit, SearchOptions, TextAccess, normalize, query::ParsedQuery},
    shorthand::{self, Shorthand},
    summary::RecordSummary,
};

/// How a search was read.
#[derive(Default)]
pub(super) struct Reading<'a> {
    pub shorthand: Option<Shorthand>,
    /// The audio and video found for a time read off the end.
    pub media_hits: Option<(Vec<RecordHit<'a>>, usize)>,
    /// Something could have been read but the words were kept, and nothing was.
    pub kept_words: bool,
}

pub(super) fn read<'a>(
    state: &'a State,
    request: &SearchRequest,
    scope: SearchScope<'a>,
    labels: &[(String, LocatorTerm)],
    access: TextAccess<'_>,
    cancel: &Cancellation,
) -> Result<Reading<'a>, EngineError> {
    let library = Library {
        state,
        request,
        scope,
        access,
        cancel,
    };
    let query = request.query.as_str();
    let (mut read, mut declined) =
        library.locate(|from| shorthand::read_with_labels_from(query, labels, from, true))?;
    if let Some(signal) = read.as_ref().and_then(|read| read.prefix.clone()) {
        let (plain, _) = library.locate(|from| shorthand::read_with_labels_from(query, labels, from, false))?;
        let locator = plain.and_then(|plain| plain.locator);
        if library.opens(
            locator.as_ref().map_or(query, |locator| locator.search.as_str()),
            &signal,
        )? {
            declined = true;
            read = locator.map(|locator| Shorthand {
                search: locator.search.clone(),
                prefix: None,
                locator: Some(locator),
            });
        }
    }
    let mut media = read
        .as_ref()
        .is_none_or(|read| read.locator.is_none())
        .then(|| shorthand::read_media(query))
        .flatten();
    if let Some(Shorthand {
        prefix,
        locator: Some(locator),
        ..
    }) = media.as_mut()
    {
        // A time kept as words raises no notice, whose comma would not help.
        if library.owns(locator)?.is_some() {
            media = None;
        } else if let Some(signal) = prefix.as_deref()
            && library.opens(words_before(query, locator).0, signal)?
        {
            declined = true;
            let search = words_before(query, locator).0.to_owned();
            locator.search.clone_from(&search);
            *prefix = None;
            media = media.map(|media| Shorthand { search, ..media });
        }
    }
    let asked_for_page = read
        .as_ref()
        .and_then(|read| read.locator.as_ref())
        .is_some_and(|locator| words_before(query, locator).1);
    let locator = read.as_ref().or(media.as_ref()).and_then(|read| read.locator.as_ref());
    let words = locator.map(|locator| words_before(query, locator).0);
    let literal = (read.is_some() || media.is_some()) && !asked_for_page && library.matches_whole(query, words)?;
    let mut reading = Reading {
        kept_words: declined || literal && read.is_some(),
        shorthand: read.filter(|_| !literal),
        media_hits: None,
    };
    if let Some(media) = media.filter(|_| !literal) {
        let (hits, total) = state
            .index
            .search_media(&media.search, request.limit, scope, access, &|| cancel.is_cancelled())
            .ok_or_else(|| error(ErrorCode::Cancelled))?;
        if hits.first().is_some_and(|hit| !hit.partial && !hit.typo) {
            reading.shorthand = Some(media);
            reading.media_hits = Some((hits, total));
        }
    }
    // The notice that words were kept stands alone; what was read shows itself.
    reading.kept_words &= reading.shorthand.is_none();
    Ok(reading)
}

struct Library<'a> {
    state: &'a State,
    request: &'a SearchRequest,
    scope: SearchScope<'a>,
    access: TextAccess<'a>,
    cancel: &'a Cancellation,
}

impl Library<'_> {
    fn search(&self, text: &str, limit: usize) -> Result<Vec<RecordHit<'_>>, EngineError> {
        let stop = || self.cancel.is_cancelled();
        let query = ParsedQuery::parse(text, &stop).ok_or_else(|| error(ErrorCode::Cancelled))?;
        self.state
            .index
            .search_parsed(
                &query,
                limit,
                self.scope,
                SearchOptions {
                    access: self.access,
                    ..SearchOptions::default()
                },
                &stop,
            )
            .map(|(hits, _)| hits)
            .ok_or_else(|| error(ErrorCode::Cancelled))
    }

    /// Whether `text`, as typed, matches a reference with every word. A number
    /// after `words` that only an identifier holds (`vale 10`, DOI 10.5555/12)
    /// is no word of the reference, unless `words` are the identifier's too.
    fn matches_whole(&self, text: &str, words: Option<&str>) -> Result<bool, EngineError> {
        let named = |hit: &RecordHit<'_>| {
            !hit.matched
                .iter()
                .any(|field| matches!(field, MatchField::Doi | MatchField::Identifier))
        };
        let hits = self.search(text, 20)?;
        let mut whole = hits.iter().filter(|hit| !hit.partial && !hit.typo).peekable();
        if whole.peek().is_none() {
            return Ok(false);
        }
        let Some(words) = words.filter(|words| !words.is_empty()) else {
            return Ok(true);
        };
        Ok(whole.any(named)
            || !self
                .search(words, 20)?
                .iter()
                .any(|hit| !hit.partial && !hit.typo && named(hit)))
    }

    /// The references `text` matches with every word, as summarised for people.
    fn summaries(&self, text: &str) -> Result<Vec<RecordSummary>, EngineError> {
        Ok(self
            .search(text, 20)?
            .iter()
            .filter(|hit| !hit.partial && !hit.typo)
            .filter_map(|hit| match &hit.item.object {
                LibraryObject::Record(record) => Some(record.summary()),
                _ => None,
            })
            .collect())
    }

    /// Whether `words` open with a title, signal and the word after it
    /// (`See You Later`, `Contra`), or with an author named as the signal is,
    /// of a reference they find.
    fn opens(&self, words: &str, signal: &str) -> Result<bool, EngineError> {
        let signal = tokens(signal);
        let opening = tokens(words).into_iter().take(signal.len() + 1).collect::<Vec<_>>();
        Ok(self.summaries(&opening.join(" "))?.iter().any(|summary| {
            summary
                .title
                .as_deref()
                .is_some_and(|title| tokens(title).starts_with(&opening))
                || summary.authors.iter().any(|author| tokens(&author.short) == signal)
        }))
    }

    /// The first reading whose locator no title owns, and whether one was passed over.
    fn locate(&self, read_from: impl Fn(usize) -> Option<Shorthand>) -> Result<(Option<Shorthand>, bool), EngineError> {
        let mut read = read_from(0);
        let mut declined = false;
        while let Some(locator) = read.as_ref().and_then(|read| read.locator.as_ref()) {
            let Some(after) = self.owns(locator)? else { break };
            declined = true;
            read = read_from(after);
        }
        Ok((read, declined))
    }

    /// Where reading resumes when `locator` opens with words of a title the
    /// words before it find (`Room p53, 22`, `Room Part 3, 22`), or when its
    /// comma is the title's own (`Essays, 2`); `None` when the locator stands.
    fn owns(&self, locator: &TrailingLocator) -> Result<Option<usize>, EngineError> {
        let query = self.request.query.as_str();
        let (words, comma) = words_before(query, locator);
        let typed = locator.typed.as_str();
        // The locator's lead: a word holding a number, else its label and value.
        let ends: Vec<usize> = typed
            .char_indices()
            .filter(|&(i, c)| !separates(c) && typed[i + c.len_utf8()..].chars().next().is_none_or(separates))
            .map(|(i, c)| i + c.len_utf8())
            .take(2)
            .collect();
        let lead = match ends[..] {
            [first, ..] if typed[..first].contains(char::is_numeric) => first,
            [_, second, ..] => second,
            [first] if comma => first,
            _ => return Ok(None),
        };
        // The lead still being typed may be the start of a title's word.
        let open = lead == typed.len();
        let mut wanted = tokens(&typed[..lead]);
        if comma {
            // The title's own comma follows the word typed before it.
            wanted.insert(0, ",".to_owned());
            wanted.splice(0..0, tokens(words).pop());
        }
        let Some((want, before)) = wanted.split_last() else {
            return Ok(None);
        };
        let owned = self
            .summaries(&format!("{words} {}", &typed[..lead]))?
            .iter()
            .filter_map(|summary| summary.title.as_deref())
            .any(|title| {
                tokens(title).windows(wanted.len()).any(|window| {
                    window.split_last().is_some_and(|(last, same)| {
                        same == before && (last == want || open && last.starts_with(want.as_str()))
                    })
                })
            });
        Ok(owned.then(|| query.trim_end().len() - typed.len() + lead))
    }
}

fn separates(c: char) -> bool {
    c.is_whitespace() || c == ','
}

/// Words as compared with a title, folded as the index folds them, with each
/// comma a word of its own.
fn tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for (n, part) in text.split(',').enumerate() {
        if n > 0 {
            tokens.push(",".to_owned());
        }
        tokens.extend(
            normalize(part)
                .split(' ')
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
    tokens
}

/// The words typed before a trailing locator, signal included, and whether a
/// comma asked for the locator (`room, 22`).
fn words_before<'a>(query: &'a str, locator: &TrailingLocator) -> (&'a str, bool) {
    let query = query.trim();
    let before = query.strip_suffix(locator.typed.as_str()).unwrap_or(query).trim_end();
    let words = before.trim_end_matches(',').trim_end();
    (words, words.len() < before.len())
}

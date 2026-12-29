//! What a person types around a reference in one search, read by the engine so
//! every front end means the same thing: a leading signal (`see`, `cf.`) that
//! becomes the reference's prefix, and a trailing locator (`417`, `ch 2`).
//!
//! Only these forms are read, so a plain search is never changed by guesswork:
//! - a signal from a short fixed list, followed by at least one more word;
//! - a locator using the [`crate::locator`] grammar.
//!
//! The caller shows what was read so the person can undo it.

use crate::{
    contract::LocatorTerm,
    locator::{TrailingLocator, parse_typed, trailing_time},
};

/// Signals that open a citation, longest first so `see also` wins over `see`.
const SIGNALS: [&str; 11] = [
    "see, e.g.,",
    "see also",
    "but see",
    "but cf.",
    "e.g.,",
    "e.g.",
    "compare",
    "contra",
    "see",
    "cf.",
    "cf",
];

/// A search with its typed signal and locator split off.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shorthand {
    /// What remains to search for.
    pub search: String,
    /// The signal exactly as typed, to become the reference's prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<TrailingLocator>,
}

/// Read a locator only at byte `from` of `query` or later, and a signal only
/// when `signal` is set. Callers can try again when the words before `from`
/// or the opening word turn out to belong to a title.
pub fn read_with_labels_from(
    query: &str,
    labels: &[(String, LocatorTerm)],
    from: usize,
    signal: bool,
) -> Option<Shorthand> {
    read_query(query, signal, |rest| {
        parse_typed(rest, labels, from.saturating_sub(query.len() - rest.len()))
    })
}

/// Read a candidate for a search limited to audio and video references.
pub fn read_media(query: &str) -> Option<Shorthand> {
    read_query(query, true, trailing_time).filter(|read| read.locator.is_some())
}

/// The signal that opens `text`, exactly as typed, and what follows it.
pub fn split_signal(text: &str) -> (Option<&str>, &str) {
    let text = text.trim_start();
    let signal = SIGNALS.iter().find_map(|signal| {
        let (start, rest) = text.split_at_checked(signal.len())?;
        // A signal is whole words, then a space and more to search for.
        (start.eq_ignore_ascii_case(signal) && rest.starts_with(char::is_whitespace) && !rest.trim().is_empty())
            .then(|| (start, rest.trim_start()))
    });
    signal.map_or((None, text), |(signal, rest)| (Some(signal), rest))
}

fn read_query(
    query: &str,
    signals: bool,
    read_locator: impl FnOnce(&str) -> Option<TrailingLocator>,
) -> Option<Shorthand> {
    let trimmed = query.trim_start();
    let (signal, rest) = if signals {
        split_signal(trimmed)
    } else {
        (None, trimmed)
    };
    let prefix = signal.map(str::to_owned);
    let locator = read_locator(rest);
    if prefix.is_none() && locator.is_none() {
        return None;
    }
    let search = locator
        .as_ref()
        .map_or_else(|| rest.trim_end().to_string(), |read| read.search.clone());
    Some(Shorthand {
        search,
        prefix,
        locator,
    })
}

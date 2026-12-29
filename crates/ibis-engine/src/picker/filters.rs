//! Filters in the person's own words, and the way out when one hides every match.
use crate::service::FilterName;
use crate::{Engine, catalogue};
use ibis_core::contract::{EngineError, Language};
use ibis_core::search::query::{FilterMeaning, FilterToken, Holding, filter_tokens, without_filters};

/// References that the filters hide: the same words find them without these filters.
#[derive(Clone, PartialEq)]
pub(crate) struct Hidden {
    /// The whole search without them.
    pub query: String,
    pub title: String,
    pub detail: String,
    /// The button that searches again.
    pub label: String,
}

/// A filter as a chip shows it: "Chapter 2", "since 2020", "not by Vale".
pub(super) fn label(engine: &Engine, language: Language, token: &FilterToken<'_>) -> String {
    let named = |id, value: &str| catalogue::say(language, id, &[("value", value)]);
    let year = |year: i32| year.to_string();
    let text = match &token.meaning {
        FilterMeaning::Author(name) => named("picker-filter-author", name),
        FilterMeaning::Journal(name) => named("picker-filter-journal", name),
        FilterMeaning::Tag(name) => format!("#{name}"),
        FilterMeaning::Years(Some(from), Some(to)) if from == to => year(*from),
        FilterMeaning::Years(Some(from), Some(to)) => format!("{from}–{to}"),
        FilterMeaning::Years(Some(from), None) => named("picker-filter-since", &year(*from)),
        FilterMeaning::Years(None, Some(to)) => named("picker-filter-until", &year(*to)),
        FilterMeaning::Years(None, None) => token.text.to_owned(),
        FilterMeaning::YearStart(start) => format!("{start}…"),
        FilterMeaning::Type(types) => types
            .iter()
            .map(|kind| {
                let name = catalogue::say(language, "row-item-type", &[("type", kind)]);
                if name.is_empty() { kind.clone() } else { name }
            })
            .collect::<Vec<_>>()
            .join(", "),
        FilterMeaning::Collection(value) => engine.collection_name(value).shown(value),
        FilterMeaning::Library(value) => engine.library_filter_name(value).shown(value),
        FilterMeaning::Has(Holding::Pdf) => catalogue::say(language, "picker-filter-pdf", &[]),
        FilterMeaning::Has(Holding::Doi) => catalogue::say(language, "picker-filter-doi", &[]),
        FilterMeaning::Has(Holding::Notes) => catalogue::say(language, "picker-filter-notes", &[]),
    };
    if token.negated {
        named("picker-filter-not", &text)
    } else {
        text
    }
}

/// Which filters of this reference to try without, the likeliest first: the place, then
/// what narrows the kind of reference, then who wrote it. Last, all of them.
fn attempts<'a, 'q>(tokens: &'a [FilterToken<'q>]) -> Vec<Vec<&'a FilterToken<'q>>> {
    let rank = |token: &FilterToken<'_>| match token.meaning {
        FilterMeaning::Collection(_) | FilterMeaning::Library(_) => 0,
        FilterMeaning::Author(_) => 2,
        _ => 1,
    };
    let mut order: Vec<_> = tokens.iter().collect();
    order.sort_by_key(|token| rank(token));
    let mut tries: Vec<_> = order.iter().take(3).map(|token| vec![*token]).collect();
    if tokens.len() > 1 {
        tries.push(tokens.iter().collect());
    }
    tries
}

/// What the filters of the last reference hide. `piece` starts at `start` in the `typed`
/// search, and `count` says how many references match a text in full.
pub(super) fn hidden(
    engine: &Engine,
    language: Language,
    typed: &str,
    start: usize,
    piece: &str,
    count: impl Fn(&str) -> Result<usize, EngineError>,
) -> Result<Option<Hidden>, EngineError> {
    let tokens: Vec<_> = filter_tokens(piece).collect();
    for lifted in attempts(&tokens) {
        let starts = |offset| lifted.iter().map(|token| token.start + offset).collect::<Vec<_>>();
        let words = without_filters(piece, &starts(0));
        // Without a space at its end, the last word still finds what it only begins.
        let words = words.trim();
        if words.is_empty() {
            continue;
        }
        let found = count(words)?;
        if found == 0 {
            continue;
        }
        let missing = match lifted.as_slice() {
            [token] if !token.negated => match &token.meaning {
                FilterMeaning::Collection(value) if engine.collection_name(value) == FilterName::Unknown => {
                    Some(("picker-filter-no-collection", value))
                }
                FilterMeaning::Library(value) if engine.library_filter_name(value) == FilterName::Unknown => {
                    Some(("picker-filter-no-library", value))
                }
                _ => None,
            },
            _ => None,
        };
        let title = match missing {
            Some((id, value)) => catalogue::say(language, id, &[("name", value)]),
            None => {
                let names: Vec<_> = lifted.iter().map(|token| label(engine, language, token)).collect();
                let id = if lifted.len() == 1 {
                    "picker-filter-nothing"
                } else {
                    "picker-filters-nothing"
                };
                catalogue::say(language, id, &[("filters", &names.join(", "))])
            }
        };
        let (detail, button) = if lifted.len() == 1 {
            ("picker-filter-outside", "picker-filter-lift")
        } else {
            ("picker-filters-outside", "picker-filters-lift")
        };
        return Ok(Some(Hidden {
            query: without_filters(typed, &starts(start)).trim().to_owned(),
            title,
            detail: catalogue::count_in(language, detail, found).unwrap_or_default(),
            label: catalogue::say(language, button, &[]),
        }));
    }
    Ok(None)
}

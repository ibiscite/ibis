//! Filters in the person's own words, and the way out when one hides every match.
use crate::service::FilterName;
use crate::{Engine, catalogue};
use ibis_core::contract::{EngineError, Language};
use ibis_core::search::query::{FilterMeaning, FilterToken, Holding, filter_tokens, without_filters};

/// References that the filters hide: the same words find them without these filters.
#[derive(Clone)]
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

/// The search as an online lookup should read it: who, where published and which year as
/// plain words, and nothing about the person's own collections, tags and files.
pub(super) fn for_lookup(query: &str) -> String {
    let mut words = query.to_owned();
    let tokens: Vec<_> = filter_tokens(query).collect();
    for token in tokens.iter().rev() {
        let plain = match &token.meaning {
            _ if token.negated => "",
            FilterMeaning::Author(name) | FilterMeaning::Journal(name) => name,
            FilterMeaning::Years(Some(from), Some(to)) if from == to => &from.to_string(),
            _ => "",
        };
        words.replace_range(token.start..token.start + token.text.len(), plain);
    }
    if tokens.is_empty() {
        words
    } else {
        words.split_whitespace().collect::<Vec<_>>().join(" ")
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

#[cfg(test)]
mod tests {
    use crate::Engine;
    use crate::catalogue::unmarked;
    use crate::picker::tests::{act, session};
    use ibis_core::contract::picker::*;
    use ibis_core::contract::*;
    use serde_json::json;

    /// Three books, two of them in a chapter's collection, and a collection name used twice.
    fn chapters() -> Engine {
        let item = |key: &str| ItemRef {
            library: LibraryId::new("invented").unwrap(),
            key: key.into(),
        };
        let book = |key: &str, title: &str, family: &str, year: i32| {
            LibraryObject::Record(
                serde_json::from_value(json!({"id": item(key), "csl": {"id":key, "type":"book", "title":title,
                    "author":[{"family":family,"given":"Mira"}], "issued":{"date-parts":[[year]]}},
                    "citation_keys":[], "aliases":[], "warnings":[], "identifiers":[]}))
                .unwrap(),
            )
        };
        let collection = |key: &str, name: &str, items: &[&str]| {
            LibraryObject::Collection(Collection {
                id: item(key),
                parent: None,
                name: name.into(),
                items: items.iter().map(|key| item(key)).collect(),
            })
        };
        let snapshot = Snapshot::new(vec![
            book("record:tide", "Tides and Lanterns", "Okafor", 2021),
            book("record:salt", "Salt Lanterns", "Lee", 2019),
            book("record:shore", "A Moving Tide", "Vale", 2018),
            collection("collection:CHAP0002", "Chapter 2", &["record:tide", "record:salt"]),
            collection("collection:NOTE0001", "Drafts", &["record:tide"]),
            collection("collection:NOTE0002", "Drafts", &["record:salt"]),
        ])
        .unwrap();
        Engine::from_snapshot(std::sync::Arc::new(snapshot)).without_file_watches()
    }

    fn typed(query: &str) -> PickerState {
        let engine = chapters();
        act(
            &mut session(&engine, "apa"),
            &engine,
            json!({"intent":"type","query":query}),
        )
    }

    fn chips(query: &str) -> Vec<String> {
        let filters = typed(query).screen.filters;
        filters.iter().map(|filter| unmarked(&filter.label)).collect()
    }

    /// The card's title, its line and the search its button starts.
    fn card(query: &str) -> Option<(String, String, String)> {
        let empty = typed(query).screen.empty?;
        let search = match empty.primary?.intent.as_deref() {
            Some(PickerIntent::Type { query }) => query.clone(),
            _ => return None,
        };
        Some((unmarked(&empty.title), unmarked(&empty.detail?), search))
    }

    #[test]
    fn chips_say_a_finished_filter_in_words() {
        assert_eq!(chips(r#"lantern in:"Chapter 2""#), ["Chapter 2"]);
        assert_eq!(chips("in:invented/CHAP0002 "), ["Chapter 2"]);
        assert_eq!(chips("in:drafts "), ["drafts"], "two have this name");
        assert_eq!(
            chips("a:vale -y:2019 y:>2018 y:..2020 y:2018-2020 type:book has:pdf #tide x"),
            [
                "by vale",
                "not 2019",
                "since 2019",
                "until 2020",
                "2018–2020",
                "Book",
                "with a PDF",
                "#tide"
            ]
        );
        // The last one is still being typed.
        assert_eq!(chips("a:vale y:20"), ["by vale"]);
        let shown = typed("a:vale ").screen.filters.remove(0);
        assert_eq!(unmarked(&shown.remove), "Remove by vale");
    }

    #[test]
    fn a_lookup_never_sends_the_persons_own_places() {
        let sent =
            super::for_lookup(r#"a:"Mira Vale" moving in:"Secret Project" #mine lib:work -y:2019 y:2018 has:pdf"#);
        assert_eq!(sent, "Mira Vale moving 2018");
        for whole in ["10.5555/in:x", "https://example.org/a?in:b", " Two  spaces: a title "] {
            assert_eq!(super::for_lookup(whole), whole);
        }
        let empty = typed(r#"zzqxv unknown words in:"Chapter 2" "#).screen.empty.unwrap();
        assert!(!empty.primary.unwrap().label.contains("Chapter"));
    }

    #[test]
    fn a_filter_that_hides_every_match_says_so_and_offers_the_way_out() {
        let line = "1 reference matches without that filter.";
        let expected = |title: &str, line: &str, query: &str| Some((title.into(), line.into(), query.into()));
        assert_eq!(
            card(r#"moving in:"Chapter 2" "#),
            expected("Nothing with the filter “Chapter 2”", line, "moving")
        );
        // The filter to blame is the one that helps, not the last one typed.
        assert_eq!(
            card("lantern in:drafts a:okafor y:2018"),
            expected("Nothing with the filter “2018”", line, "lantern in:drafts a:okafor")
        );
        assert_eq!(
            card("moving in:drafts y:2021"),
            expected(
                "Nothing with the filters “drafts, 2021”",
                "1 reference matches without those filters.",
                "moving"
            )
        );
        assert_eq!(
            card("lantern in:Chaptr"),
            expected(
                "No collection is called “Chaptr”",
                "2 references match without that filter.",
                "lantern"
            )
        );
        // A full match outside beats a part of one inside.
        assert_eq!(
            card("salt; moving tide in:drafts "),
            expected("Nothing with the filter “drafts”", line, "salt; moving tide")
        );
        // The filters aren't to blame, or something matches.
        assert_eq!(card("zzqxv in:drafts"), None);
        assert_eq!(card("zzqxv"), None);
        assert!(typed("lantern in:drafts").screen.empty.is_none());
    }

    #[test]
    fn return_lifts_only_the_filter_the_card_named_and_the_next_one_cites() {
        let engine = chapters();
        let mut picker = session(&engine, "apa");
        let shown = act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":"moving in:drafts "}),
        );
        assert!(matches!(shown.screen.enter_action, Some(PickerEnterAction::Recovery)));
        let enter = json!({"intent":"enter","run_action":true,"shown":shown.revision});
        let lifted = act(&mut picker, &engine, enter.clone());
        assert_eq!((lifted.query.as_str(), lifted.query_set), ("moving", true));
        assert!(lifted.deliver.is_none() && lifted.highlight.is_some());
        // A second press on the old screen does nothing.
        assert!(act(&mut picker, &engine, enter).deliver.is_none());
        let next = json!({"intent":"enter","run_action":true,"shown":lifted.revision});
        assert!(act(&mut picker, &engine, next).deliver.is_some());
        // Typed on since the press: the new card is shown first.
        let before = act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":"moving in:drafts "}),
        );
        act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":"moving in:drafts y:2018 "}),
        );
        let late = act(
            &mut picker,
            &engine,
            json!({"intent":"enter","run_action":true,"shown":before.revision}),
        );
        assert_eq!(late.query, "moving in:drafts y:2018 ");
    }
}

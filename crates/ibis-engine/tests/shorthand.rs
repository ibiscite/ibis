//! Typed shorthand must never misread a reference's own words: a title's number
//! read as a page, or its opening "See" read as a signal, is a citation that is
//! silently wrong. Every entry here is invented.
#![cfg(test)]
use crate::support::properties;
use ibis_core::{contract::*, search::normalize};
use ibis_engine::{Cancellation, Engine, SearchResult, request::SearchRequest};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// Title words that look like shorthand: numbers, years, ranges, locator
/// labels, signals and Roman numerals, with plain and non-Latin words.
const WORDS: &[&str] = &[
    "Room",
    "Studies",
    "Field",
    "Notes",
    "Letters",
    "History",
    "of",
    "the",
    "in",
    "1984",
    "2021",
    "22",
    "2",
    "3",
    "417",
    "12-14",
    "iv",
    "IV",
    "Part",
    "Chapter",
    "Volume",
    "vol.",
    "p.",
    "pp.",
    "Book",
    "Act",
    "Line",
    "Note",
    "Time",
    "See",
    "see",
    "also",
    "cf.",
    "Compare",
    "e.g.",
    "p53",
    "v2",
    "ch4",
    "l2",
    "fig1",
    "p53:",
    "(2nd",
    "ed.)",
    "“Room”",
    "No.",
    "Vol.",
    "Études",
    "Ørsted",
    "naïve",
    "Nguyễn",
    "東京",
    "١٢",
    "Ⅻ",
    "§",
    "12:34",
];
const FAMILIES: &[&str] = &[
    "Okafor",
    "Vale",
    "Aster",
    "Ørsted",
    "Nguyễn",
    "See",
    "Page",
    "Part",
    "Lin",
    "Ödegaard",
];

#[derive(Debug, Clone)]
struct Entry {
    title: String,
    family: String,
    year: i32,
    key: String,
    kind: &'static str,
}

fn entry() -> impl Strategy<Value = Entry> {
    let word = (prop::sample::select(WORDS), prop::bool::weighted(0.15))
        .prop_map(|(word, comma)| if comma { format!("{word},") } else { word.to_owned() });
    (
        prop::collection::vec(word, 1..6),
        prop::sample::select(FAMILIES),
        1900..2030i32,
        prop::sample::select(&["book", "motion_picture", "song"][..]),
    )
        .prop_map(|(words, family, year, kind)| {
            let title = words.join(" ").trim_end_matches(',').to_owned();
            let key = format!(
                "{}{year}{}",
                family.to_lowercase(),
                normalize(&words[0]).replace(' ', "")
            );
            Entry {
                title,
                family: family.to_owned(),
                year,
                key,
                kind,
            }
        })
}

fn engine(entry: &Entry) -> Engine {
    let record = |key: &str, csl: Value| {
        LibraryObject::Record(Record {
            added_at: None,
            id: ItemRef {
                library: LibraryId::digest(b"invented-shorthand-property"),
                key: key.to_owned(),
            },
            csl: serde_json::from_value(csl).unwrap(),
            citation_keys: vec![CitationKey {
                value: key.to_owned(),
                source: CitationKeySource::Bibtex,
            }],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
        })
    };
    let snapshot = Snapshot::new(vec![
        record(
            &entry.key,
            json!({"type":entry.kind,"title":entry.title,"author":[{"family":entry.family,"given":"Ada"}],"issued":{"date-parts":[[entry.year]]}}),
        ),
        record(
            "ferreira2011lanterns",
            json!({"type":"book","title":"Lanterns on the Coast","author":[{"family":"Ferreira","given":"Rui"}],"issued":{"date-parts":[[2011]]}}),
        ),
    ])
    .unwrap();
    Engine::from_snapshot(Arc::new(snapshot))
}

fn read(engine: &Engine, query: &str) -> SearchResult {
    engine
        .search(
            &SearchRequest {
                query: query.into(),
                limit: 10,
                libraries: None,
                tag: None,
                collection: None,
                display: None,
                context: None,
                interpret_locator: true,
            },
            &Cancellation::default(),
        )
        .unwrap()
}

/// Every nonempty prefix a person passes through before finishing `text`.
fn typing(text: &str) -> impl Iterator<Item = &str> {
    text.char_indices()
        .map(|(i, _)| &text[..i])
        .filter(|typed| !typed.trim().is_empty())
}

proptest! {
    #![proptest_config(properties::config(256))]

    #[test]
    fn typing_a_reference_never_reads_its_words_as_shorthand(entry in entry()) {
        let engine = engine(&entry);
        let author_year = format!("{} {}", entry.family, entry.year);
        // A year is matched only whole, so a year still being typed ("Okafor 19")
        // reads as the page it also is; only the name and the whole year are typed.
        let name = entry.family.len();
        // Typed as stored, and as a person types it: lower case, no accents or punctuation.
        let folded = normalize(&entry.title);
        for whole in [entry.title.as_str(), &folded, &author_year, &entry.key] {
            for typed in typing(whole).filter(|typed| whole != author_year || typed.len() <= name + 1).chain([whole]) {
                if typed.trim().is_empty() {
                    continue;
                }
                let answer = read(&engine, typed);
                prop_assert!(answer.shorthand.is_none(), "{typed:?} in {entry:?}: {:?}", answer.shorthand);
                if typed == whole && typed.contains(char::is_alphanumeric) {
                    let keys: Vec<_> = answer.hits.iter().map(|hit| hit.item.object.id().key.as_str()).collect();
                    prop_assert!(keys.contains(&entry.key.as_str()), "{whole:?} in {entry:?}: {keys:?}");
                }
            }
        }
    }

    #[test]
    fn a_page_after_a_title_is_only_a_page(entry in entry()) {
        let engine = engine(&entry);
        let author_year = format!("{} {}", entry.family, entry.year);
        let typed = [entry.title.as_str(), &author_year, &entry.key]
            .into_iter()
            .flat_map(|whole| [(format!("{whole} 22"), false), (format!("{whole}, 22"), true)]);
        for (typed, asked) in typed {
            let answer = read(&engine, &typed);
            let shorthand = answer.shorthand.as_ref();
            prop_assert!(shorthand.and_then(|parsed| parsed.prefix.as_ref()).is_none(), "{typed:?} in {entry:?}: {shorthand:?}");
            let value = shorthand.and_then(|parsed| parsed.locator.as_ref()).map(|locator| locator.locator.value.as_str());
            prop_assert!(value.is_none_or(|value| value == "22"), "{typed:?} in {entry:?}: {shorthand:?}");
            // A title holding ", 22" or a locator of its own ("§ 22") keeps the comma: no page,
            // shown as typed.
            if asked && !entry.title.contains(", 22") && !entry.title.contains("§ 22") {
                prop_assert_eq!(value, Some("22"), "{:?} in {:?}: {:?}", typed, entry, shorthand);
            }
        }
    }
}

#[test]
fn a_numeric_title_stays_searchable_when_its_words_form_an_unheld_isbn() {
    let entry = Entry {
        title: "417 12:34 417".into(),
        family: "Vale".into(),
        year: 2000,
        key: "vale2000numbers".into(),
        kind: "book",
    };
    let engine = engine(&entry);
    let query = "417 12 34 417";
    let answer = read(&engine, query);
    assert_eq!(answer.hits[0].item.object.id().key, entry.key);
    assert!(answer.list.is_none());
    assert!(answer.shorthand.is_none());

    for isbn in ["ISBN: 417 12 34 417", "4171234417"] {
        let answer = read(&engine, isbn);
        assert!(answer.hits.is_empty());
        assert_eq!(answer.list.unwrap().missing, [isbn]);
    }
}

#[test]
fn each_misreading_found_reads_as_the_person_meant() {
    let snapshot = |records: &[(&str, &str, &str)]| {
        let objects = records
            .iter()
            .enumerate()
            .map(|(n, (kind, title, family))| {
                LibraryObject::Record(Record {
                    added_at: None,
                    id: ItemRef {
                        library: LibraryId::digest(b"invented-shorthand-cases"),
                        key: format!("work-{n}"),
                    },
                    csl: serde_json::from_value(json!({"type":kind,"title":title,"author":[{"family":family,"given":"Ada"}],"issued":{"date-parts":[[2020]]}})).unwrap(),
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                })
            })
            .collect();
        Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()))
    };
    let engine = snapshot(&[
        ("book", "See You Later", "Okafor"),
        ("book", "Contra", "Lin"),
        ("article-journal", "Tumour Suppressor p53", "Vale"),
        ("book", "Essays, 2", "Ferreira"),
        ("book", "Room Part 3", "Aster"),
        ("book", "A Note on Time", "Nguyễn"),
        ("song", "See the Tide", "Ørsted"),
        ("article-journal", "Regulation of p53: A Review", "Okafor"),
        ("book", "Lanterns", "See"),
    ]);
    let parts = |query: &str| {
        read(&engine, query).shorthand.map_or((None, None, None), |parsed| {
            (
                parsed.prefix,
                Some(parsed.search),
                parsed.locator.map(|locator| locator.locator.value),
            )
        })
    };
    let some = |text: &str| Some(text.to_owned());
    for (query, prefix, search, locator) in [
        // A title's opening word is never a signal.
        ("See You Later 22", None, some("See You Later"), some("22")),
        ("See You Later, 22", None, some("See You Later"), some("22")),
        ("Contra 22", None, some("Contra"), some("22")),
        ("See the Tide 1:02", None, some("See the Tide"), some("1:02")),
        // A locator never starts inside a title's words or at its own comma.
        (
            "Tumour Suppressor p53, 22",
            None,
            some("Tumour Suppressor p53"),
            some("22"),
        ),
        ("vale p53, 22", None, some("vale p53"), some("22")),
        ("Room Part 3, 22", None, some("Room Part 3"), some("22")),
        ("Essays, 2", None, None, None),
        ("okafor p53, 22", None, some("okafor p53"), some("22")),
        (
            "see etudes de l'aube 22",
            some("see"),
            some("etudes de l'aube"),
            some("22"),
        ),
        // An author named as a signal is: "See 2020, 22".
        ("See 2020, 22", None, some("See 2020"), some("22")),
        // What the person asked for is still read.
        ("see okafor 22", some("see"), some("okafor"), some("22")),
        ("see you later, 22", None, some("see you later"), some("22")),
        ("vale p. 53", None, some("vale"), some("53")),
        ("essays, 2, 14", None, some("essays, 2"), some("14")),
        ("nguyễn note 3", None, some("nguyễn"), some("3")),
    ] {
        assert_eq!(parts(query), (prefix, search, locator), "{query}");
    }
}

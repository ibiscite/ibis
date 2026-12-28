//! Find a work by a few words, wherever the answers come from.
//!
//! A source takes the words and gives back works, in whatever order it likes. Which
//! words leave, which works fit and what comes first is decided here, once, for all.
use super::not_found;
use ibis_core::contract::EngineError;
use ibis_core::search::normalize;
use serde_json::Value;
use std::collections::HashSet;
use unicode_normalization::char::is_combining_mark;

/// The most works a search by words offers.
pub(super) const OFFERED: usize = 5;
/// The most words a source is asked for.
const ASKED: usize = 6;
/// Words that say nothing about which work is meant.
const SMALL: [&str; 20] = [
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "is", "its", "of", "on", "or", "that", "the", "their",
    "to", "v", "with",
];

/// One work a source answered with.
pub(crate) struct Work {
    /// CSL-JSON.
    pub record: Value,
    pub open_pdf: Option<String>,
    /// How many works cite it, where the source knows.
    pub cited: u64,
}

/// The words of `text` that are sent, as typed. Small words say little about a title, a
/// year only helps beside one or two words, and a long text is known by its longest
/// words. All of them still count in [`best`].
pub(crate) fn asked(text: &str) -> Vec<&str> {
    let all: Vec<&str> = text
        // A mark belongs to the letter before it.
        .split(|c: char| !c.is_alphanumeric() && !is_combining_mark(c))
        .filter(|word| !word.is_empty())
        .collect();
    let mut seen = HashSet::new();
    let mut asked: Vec<&str> = all
        .iter()
        .copied()
        .filter(|word| {
            let lower = word.to_lowercase();
            let small = lower.len() == 1 || SMALL.contains(&&*lower) || year(word).is_some();
            !small && seen.insert(lower)
        })
        .collect();
    if asked.is_empty() {
        asked.clone_from(&all);
    }
    let mut longest: Vec<usize> = (0..asked.len()).collect();
    longest.sort_by_key(|&at| std::cmp::Reverse(asked[at].chars().count()));
    longest.truncate(ASKED);
    longest.sort_unstable();
    let mut asked: Vec<&str> = longest.into_iter().map(|at| asked[at]).collect();
    if asked.len() < 3 && !asked.iter().any(|word| year(word).is_some()) {
        asked.extend(all.into_iter().find(|word| year(word).is_some()));
    }
    asked
}

/// The works that fit `text` best, the best first. Nobody has confirmed any of them.
pub(crate) fn best(text: &str, works: Vec<Work>) -> Result<Vec<Work>, EngineError> {
    let text = normalize(text);
    let mut typed: Vec<&str> = text.split_whitespace().filter(|word| !SMALL.contains(word)).collect();
    if typed.is_empty() {
        typed = text.split_whitespace().collect();
    }
    // A wrong year only moves a work down. Of one or two words, none may be missing.
    let mut words: Vec<&str> = typed.iter().copied().filter(|word| year(word).is_none()).collect();
    if words.is_empty() {
        words.clone_from(&typed);
    }
    let enough = if words.len() < 3 { 0.75 } else { 0.5 };
    let mut ranked: Vec<(f64, Work)> = works
        .into_iter()
        .filter_map(|work| {
            // Of two that fit alike, the one more people cite is more often meant.
            let known = 0.09 * (1.0 + work.cited as f64).log10();
            // The whole title as it stands is more than its words.
            let whole = if normalize(said(&work.record, "title")) == text {
                0.5
            } else {
                0.0
            };
            (fit(&words, &work.record) >= enough).then(|| (fit(&typed, &work.record) + known + whole, work))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    // A preprint and its article, or two copies in archives, are one work to choose.
    let mut seen = HashSet::new();
    let found: Vec<Work> = ranked
        .into_iter()
        .map(|(_, work)| work)
        .filter(|work| {
            let title = normalize(said(&work.record, "title"));
            let first = authors(&work.record).next().map(|author| {
                let family = author.get("family").or_else(|| author.get("literal"));
                normalize(family.and_then(Value::as_str).unwrap_or_default())
            });
            !title.is_empty() && seen.insert((title, first))
        })
        .take(OFFERED)
        .collect();
    if found.is_empty() { Err(not_found()) } else { Ok(found) }
}

/// How well a work fits the typed words, from 0 to 1.
fn fit(typed: &[&str], record: &Value) -> f64 {
    let title = normalize(said(record, "title"));
    // A paper of a thousand authors is known by its first ones.
    let names: Vec<String> = authors(record)
        .take(12)
        .flat_map(|author| ["given", "family", "literal"].map(|part| normalize(said(author, part))))
        .collect();
    let journal = normalize(said(record, "container-title"));
    let published = record["issued"]["date-parts"][0][0].as_i64();
    let within = |word: &str, text: &str| text.split(' ').map(|other| near(word, other)).fold(0.0, f64::max);
    let fits = typed.iter().map(|word| {
        let dated = year(word)
            .zip(published)
            .map_or(0.0, |(typed, published)| match typed.abs_diff(published) {
                0 => 1.0,
                1 => 0.5,
                _ => 0.0,
            });
        let names = names.iter().map(|name| within(word, name));
        names
            .chain([within(word, &title), 0.3 * within(word, &journal), dated])
            .fold(0.0, f64::max)
    });
    fits.sum::<f64>() / typed.len().max(1) as f64
}

/// Whether two words are the same, one begins the other, or typing slipped.
fn near(typed: &str, other: &str) -> f64 {
    let length = typed.chars().count();
    if singular(typed) == singular(other) || length > 2 && other.starts_with(typed) {
        return 1.0;
    }
    let slips = match length {
        0..=4 => return 0.0,
        5..=7 => 1,
        _ => 2,
    };
    let close = other.chars().count().abs_diff(length) <= slips && strsim::osa_distance(typed, other) <= slips;
    if close { 0.8 } else { 0.0 }
}

fn singular(word: &str) -> (&str, bool) {
    match word.strip_suffix("ies") {
        Some(start) if start.len() > 1 => (start, true),
        _ => match word.strip_suffix('y') {
            Some(start) if start.len() > 1 => (start, true),
            _ => (
                word.strip_suffix('s').filter(|start| start.len() > 2).unwrap_or(word),
                false,
            ),
        },
    }
}

fn authors(record: &Value) -> impl Iterator<Item = &Value> {
    record["author"].as_array().into_iter().flatten()
}

fn said<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn year(word: &str) -> Option<i64> {
    let year = word.parse().ok().filter(|_| word.len() == 4)?;
    (1800..2100).contains(&year).then_some(year)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_words_that_name_a_work_are_sent() {
        for (typed, sent) in [
            ("The structure of a lantern", "structure lantern"),
            ("Codd relational 1970", "Codd relational 1970"),
            ("Codd relational model 1970", "Codd relational model"),
            ("O’Brien tides", "Brien tides"),
            ("to be or not to be", "be not"),
            ("the of", "the of"),
            ("माया सभ्यता", "माया सभ्यता"),
            (
                "Slow return of the invented quiet herds to the northern marshes",
                "return invented quiet herds northern marshes",
            ),
        ] {
            assert_eq!(asked(typed).join(" "), sent, "{typed}");
        }
    }

    /// How people half remember a paper, on invented ones. The same kinds were measured
    /// with 44 searches for well-known papers.
    #[test]
    fn the_work_someone_half_remembers_comes_first() {
        let work = |title: &str, family: &str, year: u16, cited: u64| Work {
            record: json!({"title": title, "author": [{"given": "Rui", "family": family}],
                "container-title": "Journal of Harbour Studies", "issued": {"date-parts": [[year]]}}),
            open_pdf: None,
            cited,
        };
        let known = || {
            vec![
                work("Lanterns", "Moss", 2011, 4),
                work("A relational theory of lantern signals", "Okafor", 1970, 9_000),
                work("A relational theory of lantern signals", "Okafor", 1983, 40),
                work("Relational signals revisited: after Okafor", "Vale", 1999, 12),
                work("The magical number of quiet harbours", "Müller", 1956, 20_000),
                work("Harbour noise", "Müller", 1956, 3),
                work("Ten studies of tides", "Quill", 2001, 700),
            ]
        };
        for (typed, title, year) in [
            ("okafor relational", "A relational theory of lantern signals", 1970),
            ("okafor relational 1971", "A relational theory of lantern signals", 1970),
            (
                "Relatinal theory lantern",
                "A relational theory of lantern signals",
                1970,
            ),
            (
                "lantern signals okafor 1999",
                "A relational theory of lantern signals",
                1970,
            ),
            ("muller magical number", "The magical number of quiet harbours", 1956),
            ("harbour noise", "Harbour noise", 1956),
            ("lanterns", "Lanterns", 2011),
            ("tide studies", "Ten studies of tides", 2001),
        ] {
            let found = best(typed, known()).unwrap();
            let first = &found[0].record;
            assert_eq!(first["title"], title, "{typed}");
            assert_eq!(first["issued"]["date-parts"][0][0], year, "{typed}");
            assert!(found.len() <= OFFERED);
            // Two versions of one work are one to choose.
            assert!(
                found.iter().filter(|work| work.record["title"] == title).count() == 1,
                "{typed}"
            );
        }
        // Too short to begin a longer word: only the word itself will do.
        for unrelated in ["zebra", "okafor zebra", "zebra marsh herds", "AI", "ha", "潮"] {
            assert!(best(unrelated, known()).is_err(), "{unrelated}");
        }
    }
}

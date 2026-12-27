//! Help for a cited key no open library holds: the keys a letter or two
//! away, which is usually a typo, and the references the key's own words
//! (an author, a year, a title word) point to. Local only, so a check stays
//! fast and offline; adding a reference under the cited key is a separate,
//! reviewed step.

use super::super::clues::{ClueCandidate, match_reference};
use super::super::{Cancellation, State};
use super::{Finding, Problem};
use ibis_core::contract::{Cite, EngineError, LibraryObject};
use ibis_core::search::year_letter;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Different keys helped in one check; the rest keep the plain finding.
const MAX_KEYS: usize = 50;
const MAX_NEAR: usize = 3;
const MAX_CANDIDATES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MissingHelp {
    /// Library keys within a letter or two, closest first: the likely typo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub near_keys: Vec<String>,
    /// References that match the key's words, best first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<ClueCandidate>,
    /// The first candidate clearly outranks the rest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decided: bool,
}

pub(super) fn help(
    state: &State,
    library: Option<&State>,
    findings: &mut [Finding],
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    if !findings.iter().any(|finding| finding.problem == Problem::Missing) {
        return Ok(());
    }
    let snapshot = state.index.snapshot();
    let keys: Vec<String> = snapshot
        .objects()
        .iter()
        .filter_map(|object| match &object.object {
            LibraryObject::Record(record) => record.citation_key().ok().flatten().map(str::to_owned),
            _ => None,
        })
        .collect();
    let mut helped: HashMap<String, Option<MissingHelp>> = HashMap::new();
    for finding in findings
        .iter_mut()
        .filter(|finding| finding.problem == Problem::Missing)
    {
        // A live citation without a key goes by its quoted title: there is no
        // key to correct, or to add a reference under.
        let Some(key) = finding.key.clone().filter(|key| !key.starts_with('“')) else {
            continue;
        };
        if !helped.contains_key(&key) {
            if helped.len() >= MAX_KEYS {
                continue;
            }
            cancel.check()?;
            let mut near_keys = near_keys(&keys, &key);
            let mut choices = Vec::new();
            near_keys.retain(|near| {
                if unique(state, near).is_some() {
                    return true;
                }
                let indexed = snapshot.objects().iter().filter_map(|item| match &item.object {
                    LibraryObject::Record(record) if record.answers_to(near) => Some(ClueCandidate::of(record, None)),
                    _ => None,
                });
                let repeated = state
                    .libraries
                    .values()
                    .flat_map(|info| &info.repeats)
                    .filter(|work| work.key.as_ref() == Some(near))
                    .cloned();
                choices.extend(indexed.chain(repeated).take(MAX_CANDIDATES));
                false
            });
            let (candidates, decided) = match library {
                _ if !choices.is_empty() => (choices, false),
                Some(open) => match unique(open, &key) {
                    Some(record) => (vec![ClueCandidate::of(record, None)], true),
                    None => {
                        let found = candidates(open, &key, cancel)?;
                        if !found.0.is_empty() {
                            found
                        } else {
                            candidates(state, &key, cancel)?
                        }
                    }
                },
                None => candidates(state, &key, cancel)?,
            };
            let help = MissingHelp {
                near_keys,
                candidates,
                decided,
            };
            let help = (!help.near_keys.is_empty() || !help.candidates.is_empty()).then_some(help);
            helped.insert(key.clone(), help);
        }
        finding.help = helped.get(&key).cloned().flatten();
    }
    Ok(())
}

fn unique<'a>(state: &'a State, key: &str) -> Option<&'a ibis_core::contract::Record> {
    let cite = Cite {
        key: key.to_owned(),
        ..Cite::default()
    };
    let selected = super::select_cited(state, &cite, false).ok()?;
    let LibraryObject::Record(record) = &selected.object else {
        return None;
    };
    Some(record)
}

/// A suggested work in a line: "Okafor (2019), Tidal Gardens".
pub fn missing_work(candidate: &ClueCandidate) -> String {
    let mut work = candidate.authors.first().cloned().unwrap_or_default();
    if let Some(year) = &candidate.year {
        work = if work.is_empty() {
            year.clone()
        } else {
            format!("{work} ({year})")
        };
    }
    if let Some(title) = &candidate.title {
        work = if work.is_empty() {
            title.clone()
        } else {
            format!("{work}, {title}")
        };
    }
    work
}

/// Keys a letter or two from `key`, ignoring case: one edit for short keys,
/// two for keys of eight characters or more.
fn near_keys(keys: &[String], key: &str) -> Vec<String> {
    let wanted = key.to_lowercase();
    let length = wanted.chars().count();
    let most = if length >= 8 { 2 } else { 1 };
    let mut near: Vec<(usize, &String)> = keys
        .iter()
        .filter(|candidate| candidate.as_str() != key)
        .filter_map(|candidate| {
            let other = candidate.to_lowercase();
            (other.chars().count().abs_diff(length) <= most)
                .then(|| strsim::osa_distance(&wanted, &other))
                .filter(|edits| *edits <= most)
                .map(|edits| (edits, candidate))
        })
        .collect();
    near.sort();
    near.dedup_by(|a, b| a.1 == b.1);
    near.into_iter().take(MAX_NEAR).map(|(_, key)| key.clone()).collect()
}

/// References the key's words point to: all its words first, then its first
/// word (usually the author) with its year.
fn candidates(state: &State, key: &str, cancel: &Cancellation) -> Result<(Vec<ClueCandidate>, bool), EngineError> {
    let words = words(key);
    let has_letters = |word: &String| word.chars().any(char::is_alphabetic);
    if words.len() < 2 || !words.iter().any(has_letters) {
        return Ok((Vec::new(), false));
    }
    // `moss2020a` is one of two papers, and its words don't say which.
    let lettered = key
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| year_letter(word.trim_start_matches(char::is_alphabetic)).is_some());
    let mut tries = vec![words.join(" ")];
    let year = words.iter().find(|word| !has_letters(word));
    if let (Some(first), Some(year)) = (words.iter().find(|word| has_letters(word)), year)
        && words.len() > 2
    {
        tries.push(format!("{first} {year}"));
    }
    for query in tries {
        let found = match_reference(state, &query, cancel)?;
        if !found.candidates.is_empty() {
            return Ok((
                found.candidates.into_iter().take(MAX_CANDIDATES).collect(),
                found.decided && !lettered,
            ));
        }
    }
    Ok((Vec::new(), false))
}

/// The words in a key such as `smith2020deep`, `Smith:2020:Deep`,
/// `smith_deep_2020` or `SmithJones2020`: runs of letters (split where a
/// capital follows a small letter) of two or more, and four-digit years.
fn words(key: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut previous: Option<char> = None;
    for character in key.chars() {
        let boundary = previous.is_some_and(|previous| {
            !character.is_alphanumeric()
                || !previous.is_alphanumeric()
                || previous.is_alphabetic() != character.is_alphabetic()
                || (previous.is_lowercase() && character.is_uppercase())
        });
        if boundary && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if character.is_alphanumeric() {
            word.push(character);
        }
        previous = Some(character);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
        .into_iter()
        .filter(|word| {
            let digits = word.chars().all(|c| c.is_ascii_digit());
            if digits {
                word.len() == 4
            } else {
                word.chars().count() >= 2
            }
        })
        .map(|word| word.to_lowercase())
        .take(6)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_splits_into_its_author_year_and_words() {
        assert_eq!(words("smith2020deep"), ["smith", "2020", "deep"]);
        assert_eq!(words("Smith:2020:Deep"), ["smith", "2020", "deep"]);
        assert_eq!(words("smith_deep_2020"), ["smith", "deep", "2020"]);
        assert_eq!(words("SmithJones2020"), ["smith", "jones", "2020"]);
        assert_eq!(words("a1b2"), Vec::<String>::new());
    }

    #[test]
    fn near_keys_are_a_letter_or_two_away_closest_first() {
        let keys: Vec<String> = [
            "smith2020deeplearning",
            "smith2020dep",
            "smith2021deep",
            "jones2020deep",
            "Smith2020Deep",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(
            near_keys(&keys, "smith2020deep"),
            ["Smith2020Deep", "smith2020dep", "smith2021deep"]
        );
        assert!(near_keys(&keys, "vale").is_empty());
        let candidates = ["Été2026a", "été2062", "été2062", "Été2027", "été2062b"].map(String::from);
        assert_eq!(near_keys(&candidates, "été2026"), ["Été2026a", "Été2027", "été2062"]);
        assert_eq!(near_keys(&["été2062b".into()], "ÉTÉ2026a"), ["été2062b"]);
        let tied = ["é月山", "é月山", "É山川", "é川月", "é海月"].map(String::from);
        assert_eq!(near_keys(&tied, "É山月"), ["É山川", "é川月", "é月山"]);
    }
}

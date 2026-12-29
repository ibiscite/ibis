//! The English each translation was made from.
//!
//! `from.json` beside the words holds a fingerprint of the English for each
//! message: one for all languages, or one for each where they differ. When English changes, the fingerprints no
//! longer match, and `node scripts/translations.mjs stale` lists the message
//! for redrafting or review. Registered machine previews must be current.
//! Comments and the attributes only English carries do not count.
use super::parity::ENGLISH_ONLY;
use fluent_syntax::ast::{Entry, Resource};
use fluent_syntax::{parser, serializer};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The fingerprint of the English each message follows, by id.
pub type Record = BTreeMap<String, String>;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Follows {
    All(String),
    Each(BTreeMap<String, String>),
}

/// The record of the language `tag` in the text of a `from.json`.
pub fn read(text: &str, tag: &str) -> Record {
    let kept: BTreeMap<String, Follows> = serde_json::from_str(text).unwrap();
    kept.into_iter()
        .filter_map(|(id, follows)| match follows {
            Follows::All(english) => Some((id, english)),
            Follows::Each(mut each) => Some((id, each.remove(tag)?)),
        })
        .collect()
}

/// The text of a `from.json` with the record of each language, by tag.
pub fn write(records: &BTreeMap<String, Record>) -> String {
    let ids: BTreeSet<&String> = records.values().flat_map(BTreeMap::keys).collect();
    let kept: BTreeMap<&String, Follows> = ids
        .into_iter()
        .map(|id| {
            let each = records
                .iter()
                .filter_map(|(tag, record)| Some((tag.clone(), record.get(id)?.clone())));
            let each: BTreeMap<_, _> = each.collect();
            let different: BTreeSet<&String> = each.values().collect();
            let follows = match different.first() {
                Some(&english) if different.len() == 1 && each.len() == records.len() => Follows::All(english.clone()),
                _ => Follows::Each(each),
            };
            (id, follows)
        })
        .collect();
    serde_json::to_string_pretty(&kept).unwrap() + "\n"
}

/// Each message's and term's English as a fingerprint, by id (a term's with
/// its `-`).
pub fn fingerprints(source: &str) -> Record {
    let resource = parser::parse(source).unwrap_or_else(|(resource, _)| resource);
    resource
        .body
        .into_iter()
        .filter_map(|entry| {
            let (id, entry) = match entry {
                Entry::Message(mut message) => {
                    message.comment = None;
                    message
                        .attributes
                        .retain(|attribute| !ENGLISH_ONLY.contains(&attribute.id.name));
                    (message.id.name.to_owned(), Entry::Message(message))
                }
                Entry::Term(mut term) => {
                    term.comment = None;
                    term.attributes
                        .retain(|attribute| !ENGLISH_ONLY.contains(&attribute.id.name));
                    (format!("-{}", term.id.name), Entry::Term(term))
                }
                _ => return None,
            };
            let text = serializer::serialize(&Resource { body: vec![entry] });
            Some((id, fingerprint(&text)))
        })
        .collect()
}

/// FNV-1a, 64 bits, as hex: stable across Rust versions and platforms.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The ids a translation defines, messages and terms.
pub fn ids(translation: &str) -> Vec<String> {
    fingerprints(translation).into_keys().collect()
}

/// The translation's messages whose English has changed since it was
/// recorded, or that it has but the record lacks.
pub fn stale(english: &str, translation: &str, record: &Record) -> Vec<String> {
    let now = fingerprints(english);
    ids(translation)
        .into_iter()
        .filter(|id| now.get(id).is_some_and(|english| record.get(id) != Some(english)))
        .collect()
}

/// `record` with `ids` set to the English they follow now, and every id the
/// translation no longer has left out.
pub fn recorded(english: &str, translation: &str, record: &Record, ids: &[String]) -> Record {
    let now = fingerprints(english);
    self::ids(translation)
        .into_iter()
        .filter_map(|id| {
            let kept = if ids.contains(&id) {
                now.get(&id)
            } else {
                record.get(&id)
            };
            kept.map(|fingerprint| (id, fingerprint.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "\
# A comment.
greeting = Hello, { $name }.
    .cli = Run ibis hello.
farewell = Goodbye.
";

    #[test]
    fn a_change_of_wording_is_stale_and_a_comment_or_cli_line_is_not() {
        let translation = "greeting = Bonjour, { $name }.\nfarewell = Au revoir.\n";
        let record = recorded(ENGLISH, translation, &BTreeMap::new(), &ids(translation));
        assert_eq!(stale(ENGLISH, translation, &record), Vec::<String>::new());
        let reworded = ENGLISH.replace("Goodbye.", "See you.");
        assert_eq!(stale(&reworded, translation, &record), ["farewell"]);
        let recommented = ENGLISH
            .replace("# A comment.", "# Another comment.")
            .replace("Run ibis hello.", "Run ibis hi.");
        assert_eq!(stale(&recommented, translation, &record), Vec::<String>::new());
    }

    #[test]
    fn recording_keeps_the_rest_and_forgets_what_the_translation_dropped() {
        let translation = "greeting = Bonjour, { $name }.\nfarewell = Au revoir.\n";
        let old = recorded(ENGLISH, translation, &BTreeMap::new(), &ids(translation));
        let reworded = ENGLISH.replace("Goodbye.", "See you.");
        let redrafted = recorded(&reworded, "farewell = À bientôt.\n", &old, &["farewell".to_owned()]);
        assert_eq!(redrafted.len(), 1);
        assert_eq!(
            stale(&reworded, "farewell = À bientôt.\n", &redrafted),
            Vec::<String>::new()
        );
    }

    #[test]
    fn recording_one_language_leaves_the_others_stale() {
        let translation = "greeting = Bonjour, { $name }.\nfarewell = Au revoir.\n";
        let old = recorded(ENGLISH, translation, &BTreeMap::new(), &ids(translation));
        let mut records: BTreeMap<_, _> = ["es", "fr"].map(|tag| (tag.to_owned(), old.clone())).into();
        let together = write(&records);
        assert!(!together.contains("fr"), "{together}");
        assert_eq!(
            [read(&together, "es"), read(&together, "fr")],
            [old.clone(), old.clone()]
        );

        let reworded = ENGLISH.replace("Goodbye.", "See you.");
        let redrafted = recorded(&reworded, translation, &old, &["farewell".to_owned()]);
        records.insert("fr".to_owned(), redrafted);
        let apart = write(&records);
        assert_eq!(stale(&reworded, translation, &read(&apart, "fr")), Vec::<String>::new());
        assert_eq!(stale(&reworded, translation, &read(&apart, "es")), ["farewell"]);

        // A message only one language has is not counted as recorded in the other.
        records.get_mut("es").unwrap().remove("greeting");
        assert_eq!(read(&write(&records), "es").len(), 1);
    }
}

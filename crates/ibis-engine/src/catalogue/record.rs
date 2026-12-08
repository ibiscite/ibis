//! The English each translation was made from (decision 0080).
//!
//! `locales/<tag>.from.json` holds a fingerprint of the English for each
//! message the translation has. When English changes, the fingerprints no
//! longer match, and `node scripts/translations.mjs stale` lists the message
//! for redrafting or review. A stale message is never an error: English
//! changes freely, and a translation lags without breaking a screen.
//! Comments and the attributes only English carries do not count.
use super::parity::ENGLISH_ONLY;
use fluent_syntax::ast::{Entry, Resource};
use fluent_syntax::{parser, serializer};
use std::collections::BTreeMap;

/// Each message's and term's English as a fingerprint, by id (a term's with
/// its `-`).
pub fn fingerprints(source: &str) -> BTreeMap<String, String> {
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
pub fn stale(english: &str, translation: &str, record: &BTreeMap<String, String>) -> Vec<String> {
    let now = fingerprints(english);
    ids(translation)
        .into_iter()
        .filter(|id| now.get(id).is_some_and(|english| record.get(id) != Some(english)))
        .collect()
}

/// `record` with `ids` set to the English they follow now, and every id the
/// translation no longer has left out.
pub fn recorded(
    english: &str,
    translation: &str,
    record: &BTreeMap<String, String>,
    ids: &[String],
) -> BTreeMap<String, String> {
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
}

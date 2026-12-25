//! Citation keys for Ibis records and new `.bib` entries: the first author's family name, the
//! year and the first word of the title that is not a short function word,
//! as `taylor2026signals`. Letters are folded to ASCII and lowercased; parts
//! a reference lacks are left out. A key a file already uses, in any letter
//! case, gets a free suffix: `a` to `z`, then `aa`, `ab` and on, as long as it takes.
use ibis_core::citable::CitableFields;
use ibis_core::contract::LibraryObject;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// Letters kept of the name and of the title word.
const PART: usize = 20;

const SHORT_WORDS: [&str; 32] = [
    "a", "an", "the", "and", "or", "but", "nor", "of", "on", "in", "into", "at", "to", "for", "from", "by", "with",
    "as", "is", "are", "was", "be", "it", "its", "this", "that", "der", "die", "das", "le", "la", "les",
];

/// The key a new entry with `fields` takes, never one `taken` says is used.
pub fn citation_key(fields: &CitableFields, taken: impl Fn(&str) -> bool) -> String {
    KeyStyle::default().key(fields, taken)
}

#[derive(Clone, Copy, Default)]
pub(crate) enum KeyStyle {
    #[default]
    LowerTitle,
    AuthorYearTitle,
    AuthorTitleYear,
    AuthorYear,
    ColonYear,
}

impl KeyStyle {
    /// In a mixed library, require a majority of the recognized keys before
    /// adopting a pattern. Unknown custom formulae do not teach a pattern.
    pub(crate) fn infer(records: &[std::sync::Arc<ibis_core::contract::SnapshotObject>]) -> Self {
        Self::majority(records).unwrap_or_default()
    }

    /// The pattern most recognized keys follow, if more than half follow one.
    pub(crate) fn majority(records: &[std::sync::Arc<ibis_core::contract::SnapshotObject>]) -> Option<Self> {
        let styles = [
            Self::LowerTitle,
            Self::AuthorYearTitle,
            Self::AuthorTitleYear,
            Self::AuthorYear,
            Self::ColonYear,
        ];
        let mut matches = [0; 5];
        for object in records.iter().take(256) {
            let LibraryObject::Record(record) = &object.object else {
                continue;
            };
            let Ok(Some(key)) = record.citation_key() else { continue };
            let fields = CitableFields::new(record.csl.to_map());
            let parts = Parts::of(&fields);
            if parts.author.is_empty() || parts.year.is_empty() {
                continue;
            }
            if let Some(index) = styles.iter().position(|style| style.follows(&parts, key)) {
                matches[index] += 1;
            }
        }
        let votes = matches.iter().sum::<usize>();
        styles
            .into_iter()
            .zip(matches)
            .find_map(|(style, count)| (count > votes / 2).then_some(style))
    }

    /// Whether `fields` give the name and year every pattern starts from.
    pub(crate) fn applies(fields: &CitableFields) -> bool {
        let parts = Parts::of(fields);
        !parts.author.is_empty() && !parts.year.is_empty()
    }

    /// Whether `key` is this pattern's key for `fields`, with any suffix it may take.
    pub(crate) fn matches(self, fields: &CitableFields, key: &str) -> bool {
        self.follows(&Parts::of(fields), key)
    }

    fn follows(self, parts: &Parts, key: &str) -> bool {
        key.strip_prefix(&parts.base(self))
            .is_some_and(|suffix| suffix.len() <= 2 && suffix.bytes().all(|byte| byte.is_ascii_lowercase()))
    }

    pub(crate) fn key(self, fields: &CitableFields, taken: impl Fn(&str) -> bool) -> String {
        available(Parts::of(fields).base(self), taken)
    }
}

fn available(base: String, taken: impl Fn(&str) -> bool) -> String {
    if !taken(&base) {
        return base;
    }
    let key = |number| format!("{base}{}", suffix(number));
    if let Some(key) = (0..26).map(key).find(|key| !taken(key)) {
        return key;
    }
    // Thousands of references can share a base, as with no author and no
    // year, so go on in growing steps and then halve back to a free one.
    let (mut used, mut free) = (25, 26);
    while taken(&key(free)) {
        (used, free) = (free, free * 2);
    }
    while free - used > 1 {
        let middle = used + (free - used) / 2;
        if taken(&key(middle)) {
            used = middle;
        } else {
            free = middle;
        }
    }
    key(free)
}

/// `a` to `z`, then `aa`, `ab` and on.
fn suffix(mut number: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'a' + (number % 26) as u8));
        if number < 26 {
            return letters.iter().rev().collect();
        }
        number = number / 26 - 1;
    }
}

struct Parts {
    author: String,
    year: String,
    words: Vec<String>,
}

impl Parts {
    fn of(fields: &CitableFields) -> Self {
        let author = ["author", "editor", "translator"]
            .iter()
            .find_map(|role| fields.names(role).first())
            .and_then(|name| name.family.as_deref().or(name.literal.as_deref()))
            .map(folded)
            .unwrap_or_default();
        let plain = fields.plain();
        let year = plain
            .get("issued")
            .and_then(|issued| {
                issued
                    .pointer("/date-parts/0/0")
                    .and_then(Value::as_i64)
                    .map(|year| year.to_string())
                    .or_else(|| {
                        let text = issued.get("literal").or_else(|| issued.get("raw"))?.as_str()?;
                        ibis_core::citable::literal_year(text).map(|(year, _)| year.to_string())
                    })
            })
            .filter(|year| year.len() == 4)
            .unwrap_or_default();
        let words = plain
            .get("title")
            .and_then(Value::as_str)
            .map(|title| {
                title
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|word| {
                        let folded = folded(word);
                        !folded.is_empty() && !SHORT_WORDS.contains(&folded.as_str())
                    })
                    .take(3)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self { author, year, words }
    }

    fn base(&self, style: KeyStyle) -> String {
        let Self { author, year, words } = self;
        let word = words.first().map_or_else(String::new, |word| folded(word));
        let title_word = |word: &str| {
            if word.is_ascii() && word.bytes().any(|byte| byte.is_ascii_uppercase()) {
                return word.chars().take(PART).collect();
            }
            let word = folded(word);
            let mut chars = word.chars();
            chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .chain(chars)
                .collect::<String>()
        };
        let key = match style {
            KeyStyle::LowerTitle => format!("{author}{year}{word}"),
            KeyStyle::AuthorYearTitle => format!(
                "{author}{year}{}",
                words.first().map_or_else(String::new, |word| title_word(word))
            ),
            KeyStyle::AuthorTitleYear => {
                let title = words.iter().map(|word| title_word(word)).collect::<String>();
                format!("{author}{title}{year}")
            }
            KeyStyle::AuthorYear => format!("{author}{year}"),
            KeyStyle::ColonYear if !author.is_empty() && !year.is_empty() => format!("{author}:{year}"),
            KeyStyle::ColonYear => format!("{author}{year}"),
        };
        if key.is_empty() { "ref".to_owned() } else { key }
    }
}

/// Lowercase ASCII letters and digits only, with accents and ligatures folded.
fn folded(text: &str) -> String {
    let mut out = String::new();
    for c in text.nfkd().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            'đ' | 'ð' => out.push('d'),
            'þ' => out.push_str("th"),
            'ı' => out.push('i'),
            _ => {}
        }
        if out.len() >= PART {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::usable_citation_key;
    use std::collections::HashSet;

    #[test]
    fn a_free_key_is_found_among_thousands_that_share_a_base() {
        let mut keys = HashSet::new();
        for _ in 0..20_000 {
            let key = available("untitled".to_owned(), |key| keys.contains(key));
            assert!(usable_citation_key(&key) && keys.insert(key));
        }
        let first = ["", "a", "z", "aa", "zz", "aaa"];
        assert!(first.iter().all(|suffix| keys.contains(&format!("untitled{suffix}"))));
    }
}

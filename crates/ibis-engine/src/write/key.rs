//! Citation keys for Ibis records and new `.bib` entries: the first author's family name, the
//! year and the first word of the title that is not a short function word,
//! as `taylor2026signals`. Letters are folded to ASCII and lowercased; parts
//! a reference lacks are left out. A key a file already uses, in any letter
//! case, gets the first free suffix `a` to `z`, then `aa` to `zz`.
use ibis_core::citable::CitableFields;
use ibis_core::contract::{
    CitationKey, CitationKeySource, EngineError, ErrorCode, ErrorReason, LibraryObject, Record, usable_citation_key,
};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// Letters kept of the name and of the title word.
const PART: usize = 20;

const SHORT_WORDS: [&str; 32] = [
    "a", "an", "the", "and", "or", "but", "nor", "of", "on", "in", "into", "at", "to", "for", "from", "by", "with",
    "as", "is", "are", "was", "be", "it", "its", "this", "that", "der", "die", "das", "le", "la", "les",
];

/// The key a new entry with `fields` takes, never one `taken` says is used.
/// `None` only when every suffix is taken.
pub fn citation_key(fields: &CitableFields, taken: impl Fn(&str) -> bool) -> Option<String> {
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

    pub(crate) fn key(self, fields: &CitableFields, taken: impl Fn(&str) -> bool) -> Option<String> {
        available(Parts::of(fields).base(self), taken)
    }
}

fn available(base: String, taken: impl Fn(&str) -> bool) -> Option<String> {
    if !taken(&base) {
        return Some(base);
    }
    let base = base.as_str();
    let letters = || (b'a'..=b'z').map(char::from);
    letters()
        .map(|letter| format!("{base}{letter}"))
        .chain(letters().flat_map(|first| letters().map(move |second| format!("{base}{first}{second}"))))
        .find(|key| !taken(key))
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

/// Reserve all old names before assigning any new ones in an import.
#[derive(Default)]
pub(crate) struct ImportKeys(std::collections::HashSet<String>);

impl ImportKeys {
    pub(crate) fn reserve(&mut self, record: &Record) {
        self.0.extend(record.lookup_keys().map(str::to_ascii_lowercase));
    }

    /// In a file the key is the entry's name, so a second owner is refused.
    /// In Zotero (`shared`) copies of a work often carry one key, as in a
    /// group: the first keeps it and the next gets its own.
    pub(crate) fn assign(&mut self, record: &mut Record, observed: &Record, shared: bool) -> Result<(), EngineError> {
        let taken = |key: &str| self.0.contains(&key.to_ascii_lowercase());
        if record.citation_keys.is_empty() {
            let value = match observed.citation_key() {
                Ok(Some(key)) if !shared || !taken(key) => key.to_owned(),
                _ => citation_key(&CitableFields::new(record.csl.to_map()), taken).ok_or(ErrorCode::ResourceLimit)?,
            };
            if taken(&value) {
                return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DuplicateKey));
            }
            record.citation_keys.push(CitationKey {
                value,
                source: CitationKeySource::Ibis,
            });
        }
        for claim in observed.lookup_keys().filter(|key| usable_citation_key(key)) {
            if !record.answers_to(claim) {
                if taken(claim) {
                    if shared {
                        continue;
                    }
                    return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
                }
                record.aliases.push(claim.to_owned());
            }
        }
        self.reserve(record);
        Ok(())
    }
}

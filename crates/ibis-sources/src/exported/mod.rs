//! Libraries other programs export without citation keys: RIS and Ibis's CSV
//! template. Each record becomes CSL data whose identity is a
//! versioned hash of that data, so it lasts across refreshes and fresh exports.
use std::collections::{BTreeMap, HashSet};

use crate::candidates::Candidates;
use ibis_core::contract::{CitationWarningCode, Fingerprint, ItemRef, LibraryId, Record, Snapshot};
use serde_json::{Value, json};

use crate::{ParsedLibrary, SourceWarning, WarningCause, WarningCode};

pub(crate) mod csv;
pub(crate) mod ris;

/// A skipped row or record, with a fixed format field when one can be named.
type RecordProblem = (WarningCause, Option<&'static str>);

/// `A. B. Vale` or `J.-P. van der Vale`, as IEEE writes its authors: initials,
/// then one family name. `U. S. Example Survey` has two words and stays whole.
fn initials_first(text: &str) -> Option<(&str, &str)> {
    if ibis_core::model::names_a_group(text) {
        return None;
    }
    let initial = |word: &str| {
        word.ends_with('.')
            && word.split_terminator('.').all(|part| {
                let mut letters = part.trim_start_matches('-').chars();
                letters.next().is_some_and(char::is_uppercase) && letters.next().is_none()
            })
    };
    let mut at = 0;
    for word in text.split_inclusive(' ') {
        if !initial(word.trim_end()) {
            break;
        }
        at += word.len();
    }
    let (initials, family) = (text[..at].trim_end(), text[at..].trim_start());
    let words: Vec<_> = family.split_whitespace().collect();
    let (last, before) = words.split_last()?;
    let small = |word: &&str| word.starts_with(char::is_lowercase);
    (!initials.is_empty() && last.starts_with(char::is_uppercase) && before.iter().all(small) && !text.contains(','))
        .then_some((initials, family))
}

/// One person as written: `Family, Given` (or `Family, Given, Suffix`) when
/// that is clear, otherwise the whole name as a literal. An explicit separator
/// from a structured name export also gives the parts of a CJK name.
pub(crate) fn person(text: &str, explicit_separator: bool) -> Option<Value> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let unsplit_cjk = !explicit_separator && text.chars().any(|c| {
        matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
    });
    let parts: Vec<_> = text.split(',').map(str::trim).collect();
    let given = match parts[..] {
        [family, given] if !unsplit_cjk && !family.is_empty() && !given.is_empty() => given.to_owned(),
        [family, given, suffix] if !unsplit_cjk && !family.is_empty() && !given.is_empty() && !suffix.is_empty() => {
            format!("{given}, {suffix}")
        }
        // RIS ends an organisation's name with a comma.
        [name, ""] => return Some(json!({"literal": name})),
        _ => return Some(json!({"literal": text})),
    };
    // Particles split as Zotero splits them: `van Example, Ada` is Ada van Example.
    let mut name = BTreeMap::new();
    crate::zotero::particles(&mut name, parts[0], &given);
    Some(json!(name))
}

/// A date's parts, never invented: a year, then a month and a day only when given.
pub(crate) fn date_parts(year: &str, month: Option<&str>, day: Option<&str>) -> Option<Value> {
    let number = |text: &str, range: std::ops::RangeInclusive<i64>| {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<i64>().ok())
            .flatten()
            .filter(|value| range.contains(value))
    };
    let year = number(year, 1..=9999).filter(|_| year.len() == 4)?;
    let mut parts = vec![year];
    if let Some(month) = month {
        parts.push(number(month, 1..=12)?);
        if let Some(day) = day {
            parts.push(number(day, 1..=31)?);
        }
    } else if day.is_some() {
        return None;
    }
    Some(json!({"date-parts": [parts]}))
}

/// The DOI as written when it is one; `None` drops it with a warning.
pub(crate) fn doi(text: &str) -> Option<String> {
    match ibis_core::identifier::parse_query(text)? {
        identifier if identifier.kind == "doi" => Some(if text.trim().starts_with("10.") {
            text.trim().to_owned()
        } else {
            identifier.value
        }),
        _ => None,
    }
}

/// The ISBNs or ISSNs a cell gives, as written, and whether it held anything
/// else; text such as `(Print)` beside a valid one is not a loss.
pub(crate) fn serials(kind: Serial, values: &[&str]) -> (Option<String>, bool) {
    // First-seen order, each once; the set keeps a long list linear.
    let mut found: Vec<&str> = vec![];
    let mut seen = HashSet::new();
    let mut lost = false;
    for value in values {
        let mut valid = vec![];
        // A whole part first, so `978 0 00 000000 2` keeps its grouping spaces.
        for part in value.split([',', ';', '(', ')']).map(str::trim) {
            if kind.valid(part) {
                valid.push(part);
            } else {
                valid.extend(part.split_whitespace().filter(|word| kind.valid(word)));
            }
        }
        lost |= valid.is_empty();
        found.extend(valid.into_iter().filter(|serial| seen.insert(*serial)));
    }
    ((!found.is_empty()).then(|| found.join(", ")), lost)
}

#[derive(Clone, Copy)]
pub(crate) enum Serial {
    Isbn,
    Issn,
}

impl Serial {
    pub(crate) fn field(self) -> &'static str {
        match self {
            Self::Isbn => "ISBN",
            Self::Issn => "ISSN",
        }
    }

    fn valid(self, token: &str) -> bool {
        match self {
            Self::Isbn => matches!(
                ibis_core::identifier::parse_query(token),
                Some(id) if id.kind == "isbn"
            ),
            // Seven digits and a check digit (or X), weighted 8 down to 1, mod 11.
            Self::Issn => {
                let compact: Vec<char> = token.chars().filter(|c| *c != '-').collect();
                compact.len() == 8
                    && token.len() <= 9
                    && compact
                        .iter()
                        .enumerate()
                        .try_fold(0, |sum, (index, c)| {
                            let digit = match c {
                                'X' | 'x' if index == 7 => 10,
                                c => c.to_digit(10)?,
                            };
                            Some(sum + digit * (8 - index as u32))
                        })
                        .is_some_and(|sum| sum % 11 == 0)
            }
        }
    }
}

/// Collects content-addressed records in the shape the file loader expects.
pub(crate) struct Records<'a> {
    library: &'a LibraryId,
    previous: Option<&'a Snapshot>,
    prefix: &'static str,
    candidates: Candidates<(String, BTreeMap<String, Value>, bool)>,
    /// Records the file holds, read or not: the record limit counts these.
    started: usize,
    pub(crate) parsed: ParsedLibrary,
}

impl<'a> Records<'a> {
    pub(crate) fn new(library: &'a LibraryId, previous: Option<&'a Snapshot>, prefix: &'static str) -> Self {
        Self {
            library,
            previous,
            prefix,
            candidates: Candidates::default(),
            started: 0,
            parsed: ParsedLibrary::default(),
        }
    }

    pub(crate) fn finish(mut self) -> ParsedLibrary {
        for (key, mut csl, uncertain) in self
            .candidates
            .finish(&mut self.parsed.duplicate_keys, &mut self.parsed.warnings)
        {
            csl.insert("id".into(), Value::String(key.clone()));
            let record = Record {
                id: ItemRef {
                    library: self.library.clone(),
                    key,
                },
                added_at: None,
                csl: csl.into(),
                citation_keys: vec![],
                aliases: vec![],
                warnings: if uncertain {
                    vec![CitationWarningCode::SourceField]
                } else {
                    vec![]
                },
                identifiers: vec![],
                parent_missing: false,
            };
            self.parsed.push_record(record, self.previous);
        }
        self.parsed
    }

    /// Counts a record that starts at `line`; past the record limit it warns
    /// once and says to stop reading.
    pub(crate) fn start(&mut self, line: usize) -> bool {
        self.started += 1;
        if self.started > crate::MAX_LIBRARY_RECORDS {
            self.warn(WarningCode::WorkLimit, line);
            self.parsed.cut_short = true;
            return false;
        }
        true
    }

    pub(crate) fn warn(&mut self, code: WarningCode, line: usize) {
        self.parsed.warnings.push(SourceWarning::at(code, Some(line)));
    }

    fn skip(&mut self, line: usize, (cause, field): RecordProblem) {
        self.parsed
            .warnings
            .push(SourceWarning::at(WarningCode::Syntax, Some(line)).because(cause, field));
    }

    /// Claims the content identity before building its record. These formats
    /// have no independent native ID. `uncertain` marks a lost field.
    pub(crate) fn push(&mut self, mut csl: BTreeMap<String, Value>, line: usize, mut uncertain: bool) {
        if crate::urls::remove_private_urls(&mut csl) {
            self.warn(WarningCode::Field, line);
            uncertain = true;
        }
        let title = csl.get("title").and_then(Value::as_str);
        for warning in self
            .parsed
            .warnings
            .iter_mut()
            .rev()
            .take_while(|warning| warning.line == Some(line))
        {
            if warning.entry.is_none() {
                *warning = warning.clone().for_entry(title);
            }
        }
        // Serialising the sorted map gives the same bytes for the same fields.
        let fields = serde_json::to_vec(&csl).unwrap_or_default();
        // The record also carries its generated `id`, `"id":"<prefix>:<32 hex>",`.
        let id_bytes = self.prefix.len() + 41;
        if fields.len() + id_bytes > crate::MAX_RECORD_BYTES {
            self.warn(WarningCode::WorkLimit, line);
            return;
        }
        self.candidates.push(csl, |csl| {
            // Databases reword these between exports of the same reference.
            let cited = if csl.contains_key("abstract") || csl.contains_key("keyword") {
                let cited: BTreeMap<_, _> = csl
                    .iter()
                    .filter(|(field, _)| !matches!(field.as_str(), "abstract" | "keyword"))
                    .collect();
                serde_json::to_vec(&cited).unwrap_or_default()
            } else {
                fields
            };
            let digest = Fingerprint::of_bytes(&[self.prefix.as_bytes(), b":v1\0", &cited].concat());
            let key = format!("{}:{}", self.prefix, &digest.as_str()[..32]);
            (vec![(key.clone(), Some(line))], (key, csl, uncertain))
        });
    }
}

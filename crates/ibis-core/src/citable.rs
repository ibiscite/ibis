//! What any output may use of a record: its bibliographic fields, never its
//! notes, annotations or private links.
//!
//! Every formatted citation, and every record shown to an AI agent, goes
//! through [`CitableFields`] first. The CSL `note` field holds Zotero's Extra
//! field or a file's `note`; `annote` holds annotations. Neither reaches a
//! formatter or an agent. Field overrides written in a note the way citeproc-js
//! reads them (`original-title: …` lines, or `{:title: …}`) are bibliographic
//! data the user wrote to be printed, so they become ordinary fields first,
//! filling only fields the record lacks, as Zotero's citations do.
use crate::contract::{Loss, LossField, LossReason};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(crate) mod text;
mod values;
use text::Projection;
pub use text::TextPart;
pub use values::{DoiLink, ExportName, PublicUrl, Verbatim, is_global_address};

/// Projects the bibliographic fields for a particular output.
pub type FieldProjection = fn(Map<String, Value>) -> CitableFields;

/// Bibliographic metadata allowed to leave a record. Construction applies the
/// privacy filter once; callers can read or serialize it, never mutate it.
#[derive(Debug, serde::Serialize)]
#[serde(transparent)]
pub struct CitableFields {
    #[serde(skip)]
    withheld: Vec<LossField>,
    fields: Map<String, Value>,
    #[serde(skip)]
    plain: Map<String, Value>,
    #[serde(skip)]
    rich: BTreeMap<String, Vec<TextPart>>,
    #[serde(skip)]
    doi: Option<DoiLink>,
    #[serde(skip)]
    identifiers: BTreeMap<String, Verbatim>,
    #[serde(skip)]
    names: BTreeMap<String, Vec<ExportName>>,
}

impl CitableFields {
    /// Apply note overrides and withhold private fields, links and device locations.
    pub fn new(fields: Map<String, Value>) -> Self {
        Self::with_path_filter(fields, |_| false)
    }

    /// What a note adds to a shared file, by field: the person's own words, which the
    /// library shows only as a note.
    pub fn shared_from_note(fields: &Map<String, Value>) -> Map<String, Value> {
        let mut bare = fields.clone();
        if bare.remove("note").is_none() {
            return Map::new();
        }
        let bare = Self::for_shared_file(bare);
        let mut all = Self::for_shared_file(fields.clone()).plain;
        all.retain(|name, value| bare.plain.get(name) != Some(value));
        all
    }

    /// Project multiline bibliographic text for quoted CSV cells.
    pub fn for_csv(fields: Map<String, Value>) -> Self {
        Self::with_projection(fields, true, |_| false)
    }

    /// A reference stored in a file that can travel to another installation.
    pub fn for_shared_file(fields: Map<String, Value>) -> Self {
        Self::with_projection(fields, false, named_home)
    }

    /// Project multiline bibliographic text for a share pack's CSV.
    pub fn for_shared_csv(fields: Map<String, Value>) -> Self {
        Self::with_projection(fields, true, named_home)
    }

    /// Apply an output's extra path check to decoded metadata as it is projected.
    pub fn with_path_filter(fields: Map<String, Value>, is_private_path: fn(&str) -> bool) -> Self {
        Self::with_projection(fields, false, is_private_path)
    }

    fn with_projection(
        mut fields: Map<String, Value>,
        preserve_line_breaks: bool,
        is_private_path: fn(&str) -> bool,
    ) -> Self {
        let project = |value: &mut Value, keep_markup| {
            project_scalar(value, keep_markup, preserve_line_breaks, is_private_path, false)
        };
        // A record's own id never leaves: an export's id is its key.
        fields.remove("id");
        fields.remove("annote");
        // Preserve source precedence, with a note fallback for a private URL.
        // Both candidates enter the projection exactly once.
        let source_url = fields.remove("URL");
        if let Some(Value::String(note)) = fields.remove("note") {
            apply_overrides(&mut fields, &note);
        }
        let fallback_url = fields.remove("URL");
        let archive_url = fields.remove("archive-url");
        // Zotero's names for the short titles, which citeproc copies in when the
        // CSL ones are missing.
        for (alias, canonical) in [
            ("shortTitle", "title-short"),
            ("journalAbbreviation", "container-title-short"),
        ] {
            if let Some(value) = fields.remove(alias)
                && !fields.get(canonical).is_some_and(truthy)
            {
                fields.insert(canonical.into(), value);
            }
        }
        let mut withheld = Vec::new();
        let mut prose = |value: &mut Value, field| {
            let parts = project_scalar(value, true, preserve_line_breaks, is_private_path, true);
            if parts.is_none() && !withheld.contains(&field) {
                withheld.push(field);
            }
            parts
        };
        let mut rich = BTreeMap::new();
        let mut export_names = BTreeMap::new();
        let scalar = |value: &mut Value| project(value, false).is_some();
        fields.retain(|name, value| {
            if name == "wikidata" {
                // Check the original identifier before any markup or entity decoding.
                value.as_str().and_then(crate::identifier::wikidata_qid).is_some()
            } else if !is_variable(name) {
                false
            } else if NAMES.contains(&name.as_str()) {
                let Value::Array(names) = value else { return false };
                names.retain_mut(|name| {
                    let Value::Object(parts) = name else { return false };
                    parts.retain(|name, value| {
                        NAME_PARTS.contains(&name.as_str()) && prose(value, LossField::Name).is_some()
                    });
                    !parts.is_empty()
                });
                export_names.insert(
                    name.to_owned(),
                    names
                        .iter()
                        .filter_map(|name| Some(ExportName::new(name.as_object()?.clone())))
                        .collect::<Vec<_>>(),
                );
                *names = export_names[name].iter().map(|name| json!(name)).collect();
                !names.is_empty()
            } else if name == "archive-date" || DATES.contains(&name.as_str()) {
                let Value::Object(parts) = value else { return false };
                normalize_date(parts, normalize_date_parts, scalar)
            } else if matches!(value, Value::String(_) | Value::Number(_)) {
                let parts = match name.as_str() {
                    "publisher" => prose(value, LossField::Publisher),
                    "original-publisher" => prose(value, LossField::OriginalPublisher),
                    "event" => prose(value, LossField::Event),
                    name if name.contains("title") => prose(value, LossField::Title),
                    _ => project(value, true),
                };
                let Some(projected) = parts else {
                    return false;
                };
                if value.is_string() && RICH_TEXT.contains(&name.as_str()) {
                    rich.insert(name.to_owned(), projected);
                }
                true
            } else {
                false
            }
        });
        let checked_url = |mut value: Value| {
            project(&mut value, false)?;
            PublicUrl::new(value.as_str()?)
        };
        if let Some(url) = source_url
            .and_then(checked_url)
            .or_else(|| fallback_url.and_then(checked_url))
        {
            fields.insert("URL".into(), json!(url.as_str()));
        }
        if let Some(mut value) = archive_url
            && project(&mut value, false).is_some()
            && let Some(url) = value.as_str().and_then(crate::identifier::public_url)
        {
            fields.insert("archive-url".into(), json!(url));
        }
        let doi = fields.remove("DOI").and_then(|value| DoiLink::new(value.as_str()?));
        if let Some(doi) = &doi {
            fields.insert("DOI".into(), json!(doi.identifier()));
        }
        let identifiers = ["URL", "DOI", "ISBN", "ISSN", "PMID", "PMCID", "wikidata"]
            .into_iter()
            .filter_map(|name| {
                let text = fields.get(name)?.as_str()?;
                let text = if name == "URL" {
                    text.replace('{', "%7B").replace('}', "%7D")
                } else {
                    text.into()
                };
                Some((name.into(), Verbatim::new(&text)?))
            })
            .collect();
        let plain = fields;
        let mut fields = plain.clone();
        encode_values(fields.values_mut());
        for (name, parts) in &rich {
            fields.insert(name.clone(), json!(text::encode(parts)));
        }
        Self {
            fields,
            plain,
            rich,
            doi,
            identifiers,
            names: export_names,
            withheld,
        }
    }

    /// Report withheld fields without copying private text into a diagnostic.
    pub fn losses(&self, item: usize) -> impl Iterator<Item = Loss> + '_ {
        self.withheld.iter().map(move |&field| Loss {
            item: Some(item),
            field,
            reason: LossReason::Unsupported,
        })
    }

    /// Decoded inline text already checked by the privacy projection. Consumers
    /// must escape it for their representation, never interpret entities again.
    pub fn plain(&self) -> &Map<String, Value> {
        &self.plain
    }

    /// Checked literal text and supported markup, without downstream decoding.
    pub fn rich_text(&self) -> &BTreeMap<String, Vec<TextPart>> {
        &self.rich
    }

    pub fn doi(&self) -> Option<&DoiLink> {
        self.doi.as_ref()
    }

    pub fn identifiers(&self) -> &BTreeMap<String, Verbatim> {
        &self.identifiers
    }

    pub fn names(&self, role: &str) -> &[ExportName] {
        self.names.get(role).map_or(&[], Vec::as_slice)
    }
}

const RICH_TEXT: [&str; 6] = [
    "title",
    "title-short",
    "container-title",
    "container-title-short",
    "volume-title",
    "volume-title-short",
];

fn project_scalar(
    value: &mut Value,
    keep_markup: bool,
    preserve_line_breaks: bool,
    is_private_path: fn(&str) -> bool,
    prose: bool,
) -> Option<Vec<TextPart>> {
    match value {
        Value::String(source) => {
            let projected = Projection::new(source, preserve_line_breaks);
            if points_to_device_with(&projected.plain, is_private_path, prose)
                || points_to_device_with(&projected.attributes, is_private_path, false)
            {
                return None;
            }
            *source = projected.plain;
            Some(if keep_markup { projected.parts } else { Vec::new() })
        }
        Value::Number(_) | Value::Bool(_) => Some(Vec::new()),
        _ => None,
    }
}

fn encode_values<'a>(values: impl Iterator<Item = &'a mut Value>) {
    for value in values {
        match value {
            Value::String(text) => *text = text::encode_literal(text),
            Value::Object(fields) => encode_values(fields.values_mut()),
            Value::Array(values) => encode_values(values.iter_mut()),
            _ => {}
        }
    }
}

const NAME_PARTS: [&str; 9] = [
    "family",
    "given",
    "literal",
    "suffix",
    "dropping-particle",
    "non-dropping-particle",
    "comma-suffix",
    "static-ordering",
    "parse-names",
];
const DATE_PARTS: [&str; 5] = ["date-parts", "season", "circa", "literal", "raw"];

fn normalize_date(
    parts: &mut Map<String, Value>,
    normalize_parts: impl Fn(&mut Value) -> bool,
    scalar: impl Fn(&mut Value) -> bool,
) -> bool {
    let has_raw = parts
        .get("raw")
        .and_then(Value::as_str)
        .is_some_and(|raw| !raw.is_empty());
    parts.retain(|name, value| match name.as_str() {
        "date-parts" => normalize_parts(value),
        name => DATE_PARTS.contains(&name) && scalar(value),
    });
    normalize_raw_date(parts, has_raw);
    if let Some(circa) = parts.get_mut("circa") {
        *circa = Value::Bool(truthy(circa));
    }
    !parts.is_empty()
}

/// Apply the CSL date rules while preserving each endpoint's display precision.
pub(crate) fn date_for_display(date: &Value) -> Map<String, Value> {
    let mut parts = DATE_PARTS
        .into_iter()
        .filter_map(|name| Some((name.to_owned(), date.get(name)?.clone())))
        .collect();
    normalize_date(
        &mut parts,
        |value| valid_date_parts(value).is_some(),
        |value| project_scalar(value, false, false, |_| false, false).is_some(),
    );
    parts
}

fn normalize_date_parts(value: &mut Value) -> bool {
    let Some(dates) = valid_date_parts(value) else {
        return false;
    };
    // CSL ranges need both endpoints at the same precision.
    if let [Value::Array(start), Value::Array(end)] = dates.as_mut_slice() {
        let precision = start.len().min(end.len());
        start.truncate(precision);
        end.truncate(precision);
    }
    true
}

fn valid_date_parts(value: &mut Value) -> Option<&mut Vec<Value>> {
    let dates = value.as_array_mut()?;
    dates.truncate(2);
    dates.retain_mut(|date| {
        let Some(parts) = date.as_array_mut() else {
            return false;
        };
        let precision = date_precision(parts);
        parts.truncate(precision);
        precision > 0
    });
    (!dates.is_empty()).then_some(dates)
}

fn date_precision(parts: &mut [Value]) -> usize {
    let Some(year) = parts.first_mut().and_then(integer_date_part) else {
        return 0;
    };
    let Some(month) = parts
        .get_mut(1)
        .and_then(integer_date_part)
        .filter(|month| (1..=24).contains(month))
    else {
        return 1;
    };
    let last_day = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        // Citeproc uses 13–24 for seasons, which have no day of month.
        _ => return 2,
    };
    if parts
        .get_mut(2)
        .and_then(integer_date_part)
        .is_some_and(|day| (1..=last_day).contains(&day))
    {
        3
    } else {
        2
    }
}

fn integer_date_part(part: &mut Value) -> Option<i64> {
    if let Some(number) = part.as_i64() {
        return Some(number);
    }
    // Only a whole number survives, so an output's extra path check has nothing to add.
    project_scalar(part, false, false, |_| false, false)?;
    let number = part.as_str()?.trim().parse().ok()?;
    *part = json!(number);
    Some(number)
}

/// The numeric year and optional source letters of an already literal year.
/// Every alphabetic suffix is data here, including calendar and era names.
pub fn literal_year(value: &str) -> Option<(i32, &str)> {
    let (year, suffix) = value.trim().split_at_checked(4)?;
    let suffix = suffix.trim();
    if !(year.bytes().all(|byte| byte.is_ascii_digit()) && suffix.bytes().all(|byte| byte.is_ascii_alphabetic())) {
        return None;
    }
    Some((year.parse().ok()?, suffix))
}

/// Dates with source-supplied year letters or publication status must not go
/// through a permissive parser that silently keeps only their numeric year.
/// Shared by source dates and note/Extra date overrides; this does not generate
/// document-level disambiguation letters.
pub fn literal_date(value: &str) -> bool {
    let text = value.trim().to_ascii_lowercase();
    let suffix = literal_year(&text).is_some_and(|(_, suffix)| {
        // Unclassified source dates still leave calendar and era names to the
        // date parser; explicitly literal dates have already made that choice.
        !suffix.is_empty()
            && !matches!(
                suffix.to_ascii_lowercase().as_str(),
                "ad" | "bc"
                    | "bce"
                    | "ce"
                    | "jan"
                    | "january"
                    | "feb"
                    | "february"
                    | "mar"
                    | "march"
                    | "apr"
                    | "april"
                    | "may"
                    | "jun"
                    | "june"
                    | "jul"
                    | "july"
                    | "aug"
                    | "august"
                    | "sep"
                    | "sept"
                    | "september"
                    | "oct"
                    | "october"
                    | "nov"
                    | "november"
                    | "dec"
                    | "december"
                    | "spring"
                    | "summer"
                    | "autumn"
                    | "fall"
                    | "winter"
            )
    });
    let mut previous = "";
    suffix
        || text
            .split(|ch: char| !ch.is_ascii_alphabetic())
            .filter(|word| !word.is_empty())
            .any(|word| {
                let status = matches!(word, "forthcoming" | "unpublished" | "submitted" | "accepted")
                    || matches!((previous, word), ("in", "press") | ("to", "appear"));
                previous = word;
                status
            })
}

// Raw parsing replaces the whole date when structured parts are absent/empty.
// Resolve that priority once for note overrides and CSL dates, before projecting
// sort data. Curly delimiters need explicit normalization; ASCII stays native.
fn normalize_raw_date(date: &mut Map<String, Value>, has_raw: bool) {
    if !has_raw || date.contains_key("date-parts") {
        return;
    }
    // Source raw wins even if normalizing its line breaks left it empty.
    let literal = date
        .get("raw")
        .and_then(Value::as_str)
        .and_then(|raw| raw.trim().strip_prefix('“').and_then(|raw| raw.strip_suffix('”')))
        .map(|text| Value::String(text.into()));
    if let Some(literal) = literal {
        date.clear();
        date.insert("literal".into(), literal);
    } else {
        // Keep the exact raw string for native parsing, discarding only fields
        // that processor would replace (literal, circa and season).
        date.retain(|part, _| part == "raw");
    }
}

/// Fields allowed in the bibliographic projection. Ibis also accepts an
/// archive date beside its public archive URL for Wikipedia citations.
fn is_variable(name: &str) -> bool {
    matches!(name, "type" | "archive-date") || TEXT.contains(&name) || NAMES.contains(&name) || DATES.contains(&name)
}

/// Inspect the fully decoded projection, refusing values beyond the decoding bound.
pub(crate) fn points_to_device(value: &str) -> bool {
    points_to_device_with(value, |_| false, false)
}

fn named_home(word: &str) -> bool {
    let Some(rest) = word.strip_prefix('~') else {
        return false;
    };
    if !rest.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        return false;
    }
    rest.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .strip_prefix('/')
        .is_some_and(|tail| !tail.is_empty())
}

/// Places every computer has and that name nobody. Exact words only: a pattern
/// such as "any file in /etc" would let someone's own file name out.
const PUBLIC_PLACES: [&str; 30] = [
    "/bin",
    "/bin/bash",
    "/bin/sh",
    "/dev",
    "/dev/null",
    "/dev/random",
    "/dev/urandom",
    "/dev/zero",
    "/e/OS",
    "/etc",
    "/etc/fstab",
    "/etc/group",
    "/etc/hosts",
    "/etc/passwd",
    "/etc/shadow",
    "/proc",
    "/sbin",
    "/sys",
    "/usr",
    "/usr/bin",
    "/usr/bin/env",
    "/usr/lib",
    "/usr/local",
    "/usr/local/bin",
    "/usr/share",
    "~/.bashrc",
    "~/.gitconfig",
    "~/.profile",
    "~/.vimrc",
    "~/.zshrc",
];

/// Whether a value may keep its public places: no other word looks like a file
/// or a folder, so none of them can be the start of a private name with spaces.
fn only_public(value: &str) -> bool {
    value.split_whitespace().all(|word| {
        let around = |c: char| "\"'“”‘’()[],:;!?".contains(c);
        // A dot in front begins a file name; one at the end ends a sentence.
        let word = word
            .trim_start_matches(around)
            .trim_end_matches(|c| c == '.' || around(c));
        public_word(word) || !word.contains(['/', '\\', '.', '~'])
    })
}

fn public_word(word: &str) -> bool {
    PUBLIC_PLACES.contains(&word.trim_end_matches([':', ';']))
}

fn points_to_device_with(value: &str, is_private_path: fn(&str) -> bool, prose: bool) -> bool {
    let Some(value) = text::decode_for_privacy(value) else {
        return true;
    };
    let public = prose && only_public(&value);
    let path = |word: &str, next: Option<&str>, continued: bool| {
        if is_private_path(word) {
            return true;
        }
        // A continuation can make a public-looking word part of a private path.
        if public && !continued && public_word(word) {
            return false;
        }
        let bytes = word.as_bytes();
        (word.starts_with('/') && !slashed(word, next, continued) || word.starts_with("~/")) && word.len() > 2
            || word.starts_with("\\\\")
            || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && matches!(&bytes[1..3], b":\\" | b":/"))
            || word
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:/"))
            || word
                .get(..8)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("zotero:/"))
    };
    // Any other mark (a typographic quote, a dash, an invisible space) can open
    // an absolute path too. There it needs two segments and a named first one,
    // so prose such as `€/kWh`, `°/s/s`, `C#/F#` or `Fe(II)/Fe(III)` stays.
    // A mark opens a path at the start of a word or after another mark (`--/`);
    // after a letter or digit it closes that word (`Na⁺/K⁺/2Cl⁻`, `“yes”/“no”/…`),
    // unless it is a dash (`file—/Users/…`). Unit signs never open one.
    let opens = |previous: Option<char>, c: char| {
        !c.is_alphanumeric()
            && !matches!(c, '/' | '$' | '%' | '°' | '‰' | '¢'..='¥' | '\u{20a0}'..='\u{20cf}')
            && (previous.is_none_or(|previous| !previous.is_alphanumeric())
                || matches!(
                    c,
                    '\u{2010}'..='\u{2015}' | '\u{2e3a}' | '\u{2e3b}' | '\u{fe58}' | '\u{fe63}' | '\u{ff0d}'
                ))
    };
    let nested = |word: &str, next: Option<&str>, continued| {
        path(word, next, continued)
            && word.strip_prefix('/').is_none_or(|rest| {
                let mut segments = rest.split('/').filter(|segment| !segment.is_empty());
                segments
                    .next()
                    .is_some_and(|first| first.chars().any(char::is_alphabetic))
                    && (continued || segments.next().is_some() || word.ends_with('/') && next.is_some())
            })
    };
    // A space can belong to a folder or file name, as in /r/My Papers/notes.
    let mut following_path = false;
    let mut following_word = None;
    value.split_whitespace().rev().any(|word| {
        let continued = following_path;
        let word = word.trim_matches(|c: char| "()[]{},.\"'".contains(c));
        let next = following_word.replace(word);
        if let Some((before, _)) = word.split_once('/') {
            following_path = !before.is_empty() && !before.ends_with('<');
        } else if document(word) {
            following_path = true;
        }
        let url = word.contains("://")
            || word.split_once(':').is_some_and(|(scheme, rest)| {
                !rest.is_empty() && ["http", "https", "ftp"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
            });
        path(word, next, continued)
            || prose && word.contains("~/") && !(public && public_word(word))
            || word.char_indices().any(|(index, c)| {
                let rest = &word[index + c.len_utf8()..];
                // Escaped tags remain literal text in this projection.
                // Reuse the markup grammar to distinguish them from paths
                // in angle brackets; attributes are still checked below.
                if c == '<' && crate::model::markup_tag(&word[index..]).is_some_and(|(_, tail)| tail.starts_with('>')) {
                    return false;
                }
                // A scheme separator is not the beginning of a device path.
                matches!(c, '=' | ':' | '\"' | '\'' | '(' | '[' | '{' | ',' | ';' | '<' | '>')
                    && !(c == ':' && rest.starts_with("//"))
                    && path(rest, next, continued)
                    // The second sound in /ba/–/pa/ ends the pair.
                    || !url
                        && opens(word[..index].chars().next_back(), c)
                        && nested(rest, next.filter(|_| !word[..index].ends_with('/')), continued)
            })
            || (url && PublicUrl::new(word.trim_matches(['<', '>'])).is_none())
    })
}

/// Allow a lone folder, a Reddit name or a sound between slashes.
fn slashed(word: &str, next: Option<&str>, continued: bool) -> bool {
    let Some((first, rest)) = word.strip_prefix('/').and_then(|rest| rest.split_once('/')) else {
        return false;
    };
    if first.is_empty() || continued {
        return false;
    }
    if next.is_none() {
        if rest.is_empty() {
            return true;
        }
        if matches!(first, "r" | "u") && rest.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            return rest
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'));
        }
    }
    let sound = |s: &str| !s.is_empty() && s.chars().count() <= 2 && s.chars().all(char::is_alphabetic);
    if rest.is_empty() {
        return (sound(first)
            || first
                .strip_prefix('-')
                .is_some_and(|s| !s.is_empty() && s.chars().all(char::is_alphabetic)))
            && next.is_some_and(|s| {
                // Only a file name has a dot inside it.
                s.starts_with('/') || !s.contains(['/', '\\', '.'])
            });
    }
    sound(first)
        && (matches!(rest, "-initial" | "-retraction")
            || rest
                .strip_prefix("-/")
                .or_else(|| rest.strip_prefix("–/"))
                .and_then(|s| s.strip_suffix('/'))
                .is_some_and(sound))
}

fn document(word: &str) -> bool {
    word.rsplit_once('.').is_some_and(|(_, suffix)| {
        DOCUMENT_SUFFIXES
            .iter()
            .any(|document| document.eq_ignore_ascii_case(suffix))
    })
}

const DOCUMENT_SUFFIXES: &[&str] = &[
    "pdf", "epub", "djvu", "doc", "docx", "odt", "rtf", "txt", "md", "tex", "bib", "ris", "json", "sqlite", "html",
    "htm", "png", "jpg", "jpeg", "gif", "svg", "webp", "mp3", "mp4", "zip",
];

const NAMES: &[&str] = &[
    "author",
    "chair",
    "collection-editor",
    "compiler",
    "composer",
    "container-author",
    "contributor",
    "curator",
    "director",
    "editor",
    "editor-translator",
    "editorial-director",
    "executive-producer",
    "guest",
    "host",
    "illustrator",
    "interviewer",
    "narrator",
    "organizer",
    "original-author",
    "performer",
    "producer",
    "recipient",
    "reviewed-author",
    "script-writer",
    "series-creator",
    "translator",
    "commenter",
];

const DATES: &[&str] = &[
    "issued",
    "event-date",
    "accessed",
    "original-date",
    "publication-date",
    "available-date",
    "submitted",
    "container",
];

/// CSL 1.0.2 text and number variables a note may set. Processor-managed
/// variables (locator, citation-number, year-suffix, …) and the note itself
/// are not on the list.
const TEXT: &[&str] = &[
    "abstract",
    "archive",
    "archive_collection",
    "archive_location",
    "archive-place",
    "authority",
    "call-number",
    "chapter-number",
    "citation-label",
    "collection-number",
    "collection-title",
    "container-title",
    "container-title-short",
    "dimensions",
    "division",
    "DOI",
    "edition",
    "event",
    "event-place",
    "event-title",
    "genre",
    "ISBN",
    "ISSN",
    "issue",
    "jurisdiction",
    "keyword",
    "language",
    "license",
    "medium",
    "number",
    "number-of-pages",
    "number-of-volumes",
    "original-publisher",
    "original-publisher-place",
    "original-title",
    "page",
    "part-number",
    "part-title",
    "PMCID",
    "PMID",
    "printing-number",
    "publisher",
    "publisher-place",
    "references",
    "reviewed-genre",
    "reviewed-title",
    "scale",
    "section",
    "source",
    "status",
    "supplement-number",
    "title",
    "title-short",
    "URL",
    "version",
    "volume",
    "volume-title",
    "volume-title-short",
    "collection-title-short",
];

/// citeproc splits only at `\n`, so a CR or Unicode separator after an
/// override would carry the following prose into the field. Every line break
/// ends a field here.
const LINE_BREAKS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

/// citeproc-js `parseNoteFieldHacks` with dates allowed to override, as the
/// bundled processor runs it, limited to CSL variables.
fn apply_overrides(fields: &mut Map<String, Value>, note: &str) {
    let mut lines = Vec::new();
    for (index, line) in note.split(LINE_BREAKS).enumerate() {
        lines.push(inline_fields(line, index == 0));
    }
    let lines = lines.join("\n");
    let mut names = Map::new();
    for (index, line) in lines.split(LINE_BREAKS).enumerate() {
        if js_trim(line).is_empty() {
            continue;
        }
        let Some((key, value)) = field_line(line) else {
            if index == 0 {
                continue;
            }
            break;
        };
        let value = js_trim(value);
        if value.is_empty() {
            continue;
        }
        if key == "type" {
            fields.insert(key.into(), json!(value));
        } else if DATES.contains(&key) {
            // ASCII quotes use native raw-date parsing; curly delimiters are
            // normalized with all other date fields below.
            let quoted = value.len() > 1
                && ((value.starts_with('"') && value.ends_with('"'))
                    || (value.starts_with('“') && value.ends_with('”')));
            fields.insert(
                key.into(),
                if !quoted && literal_date(value) {
                    json!({"literal":value})
                } else {
                    json!({"raw":value})
                },
            );
        } else if fields.get(key).is_some_and(truthy) {
            // A note fills gaps; it never replaces the record's own data.
        } else if NAMES.contains(&key) {
            let name = match value.split("||").map(js_trim).collect::<Vec<_>>()[..] {
                [literal] => json!({"literal": literal}),
                [family, given] => json!({"family": family, "given": given}),
                _ => continue,
            };
            match names.get_mut(key) {
                Some(Value::Array(list)) => list.push(name),
                _ => {
                    names.insert(key.into(), json!([name]));
                }
            }
        } else if TEXT.contains(&key) {
            fields.insert(key.into(), json!(value));
        }
    }
    fields.extend(names);
}

/// citeproc's first pass: `{:key: value}` becomes a line of its own, unless
/// prose that is not itself a field comes before it (the very first one on the
/// note's first line may follow prose).
fn inline_fields(line: &str, first_line: bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut first = true;
    while let Some((start, end)) = next_inline(rest) {
        let before = &rest[..start];
        if !js_trim(before).is_empty() && (!first_line || !first) && field_line(before).is_none() {
            break;
        }
        out.push_str(before);
        out.push('\n');
        out.push_str(js_trim(&rest[start + 2..end - 1]));
        out.push('\n');
        rest = &rest[end..];
        first = false;
    }
    out.push_str(rest);
    out
}

/// The next match of `\{:(?:[\-_a-z]+|[A-Z]+):[^\}]+\}`, as byte offsets.
fn next_inline(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(offset) = text[from..].find("{:") {
        let start = from + offset;
        let body = &text[start + 2..];
        let key = key_length(body);
        if key > 0 && body[key..].starts_with(':') {
            // No later candidate can close either: stop rather than rescan.
            let close = body[key + 1..].find('}')?;
            if close > 0 {
                return Some((start, start + 2 + key + 1 + close + 1));
            }
        }
        from = start + 1;
    }
    None
}

/// `^([\-_a-z]+|[A-Z]+):\s*([^\}]+)$`
fn field_line(line: &str) -> Option<(&str, &str)> {
    let key = key_length(line);
    let value = line[key..].strip_prefix(':')?;
    (key > 0 && !value.is_empty() && !value.contains('}')).then(|| (&line[..key], value))
}

fn key_length(text: &str) -> usize {
    let lower = text
        .bytes()
        .take_while(|b| b.is_ascii_lowercase() || matches!(b, b'-' | b'_'))
        .count();
    if lower > 0 {
        lower
    } else {
        text.bytes().take_while(u8::is_ascii_uppercase).count()
    }
}

/// JavaScript's `\s`, which `String.prototype.trim` also uses.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
    })
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn citable(fields: Value) -> Value {
        let Value::Object(fields) = fields else { unreachable!() };
        serde_json::to_value(CitableFields::new(fields)).unwrap()
    }

    #[test]
    fn a_sound_between_slashes_is_no_device_path() {
        for title in [
            "The perception of /r/ and /l/ by listeners",
            "Voicing of [/t/], \"/d/\" and /ph/-initial words",
            "A /ba/-/da/ and a /ba/–/pa/ continuum",
            "Learning /-ing/ and /s/-retraction, (/ʃ/, /θ/)",
            "Writing every day on /r/WriteStreakEN",
            "<span class=\"nocase\">Climate</span> in <span class=\"nocase\">Japan</span> and/or <i>Germany</i>",
            "Sounds /r/ in <i>Germany</i>",
            "The /ph/ sound in speech",
            "English /r/ production by learners in U.S. schools",
            "/u/invented",
            "/home/",
        ] {
            assert_eq!(citable(json!({"title": title})), json!({"title": title}));
        }
        for title in [
            "/Users/-draft/notes",
            "/home/ secret",
            "/home/“invented”/draft",
            "/tmp/\"draft\"/notes/",
            "see:/tmp/]draft/notes",
            "/home/\u{301}draft/notes",
            "/Volumes/–資料/notes",
            "/r/My Papers/notes",
            "/r/invented/",
            "/u/-draft",
            "/r/ secret.pdf",
            "/r/ private notes.pdf",
            "%2Fr%2F%20private%20notes%2Epdf",
            "/r/ private notes.pdf and /u/ Jane draft.docx",
            "/r/ My Papers/notes",
            "see—/u/invented/notes",
            "see—/r/ private/notes",
            "see /r/name and /u/-secret/data",
            "see /r/ and /tmp/!draft/notes",
            "%2Fhome%2F%20private%2Fnotes",
            "/mnt/c/Users/Invented",
            r"C:\ Invented\notes",
            r"\\server\share\notes",
            "file:///home/-draft/notes",
            "/Users/invented/secret.pdf",
            "/Users/invented",
            "/Volumes/Invented Drive/thesis",
            "/Invented Drive/thesis",
            "/r/invented/secret",
            "/r/secret.pdf",
            "/c/Users/invented",
            "/u/.ssh",
            "/tmp/-/secret.pdf",
            "/secret.pdf",
            "see /home/invented/",
            "~/invented",
        ] {
            assert_eq!(citable(json!({"title": title})), json!({}), "{title}");
        }
    }

    #[test]
    fn public_words_in_bibliographic_prose() {
        for title in [
            "Why /etc/passwd is world-readable",
            "Writing to /dev/null: a memoir",
            "/proc /sys /bin /sbin /usr/bin /usr/lib /usr/share explained.",
            "~/.bashrc explained",
            "Why %2Fetc%2Fpasswd is world-readable",
            "The perception of /r/ and /l/",
            "/r/–/l/",
            "/e/OS",
            "Reading r/Science daily",
            "and/or 1/2 TCP/IP",
        ] {
            let fields = json!({"title":title,"container-title":title,"author":[{"literal":title}],"publisher":title,"event":title,"collection-title":title});
            assert_eq!(citable(fields.clone()), fields);
        }
    }

    #[test]
    fn private_words_are_withheld_and_reported() {
        for title in [
            r"Draft C:\Clients\Smith\case.pdf",
            r"Draft D:\OneDrive\Payroll.xlsx",
            "Draft D:/Dropbox/Clients/Smith.pdf",
            "Notes [/mnt/team/Smith.pdf]",
            r#"Notes "/media/USB/Smith.pdf""#,
            "Notes <i>/srv/clients/Smith.pdf</i>",
            "Notes %2Ftmp%2FSmith.pdf",
            "Notes /root/clients/Smith.pdf",
            "Notes /private/var/folders/Smith.pdf",
            "Notes zotero://select/library/items/ABC123",
            "Draft from /Users//ada/Clients/Smith.pdf",
            "~/.Acme Merger.xlsx",
            "~/.client-Smith-HIV.pdf",
            "%7E%2F.client-Smith-HIV.pdf",
            "~/.netrc",
            "~/.gitconfig Acme Payroll.xlsx",
            "~/.gitconfig My Clients/Smith",
            "~/.gitconfig ~Acme-Payroll.xlsx",
            "~/.gitconfig Acme Payroll .xlsx",
            "/etc/hosts /Acme.xlsx",
            r"/etc My Own Clients\Smith",
            "/dev/null (Acme) Payroll.xlsx",
            "~/.bashrc/private",
            "/etc/Acme Payroll.conf",
            "/etc/Smith-oncology.conf",
            "/etc Payroll.xlsx",
            r"/etc Holdings\Payroll",
            "/etc/passwd,/Users/ada/a",
            "/etc/passwd—~/Clients/a",
            r"/r/Acme Holdings\Payroll.xlsx",
            "Notes from ~/Clients/Smith.pdf",
            "Notes from %7E%2FClients%2FSmith.pdf",
            "/dev/null and /tmp/private",
            "中文 /目录/文件",
            "path=C:/private",
            "كتاب /home/ جديد",
            "Mounting /home on NFS",
            "The /home/ of the brave",
            r"C:\Windows and other places",
            "/usr/group Journal",
            "/etc/team/private",
            "/r/ private notes.pdf",
            "/r/My Papers/notes",
            "/etc/My Papers/notes",
            "Notes about~/Clients/Smith.pdf",
            r"Microsoft Word - C:\Users\ada\Clients\Smith\letter.docx",
            "/Users/ada/My Papers",
            "/Volumes/Work Drive",
            "Notes /mnt/c/Users/ada/doc",
            "中文 %2FUs<i>ers</i>%2Fada%2Fnotes",
            "كتاب fi<i>le</i>:%2Ftmp%2Fprivate",
            "文件file:///tmp/notes.pdf",
            r"C:\Users\ada\a b.docx",
            "~/资料/草稿",
            "/Users",
            "/tmp/a",
            "/secret.pdf",
            "file:///tmp/report",
            "zotero://select/items/A",
            "<i>/home/مجلد</i>",
            "%2Ftmp%2Fa.pdf",
        ] {
            let data = json!({"title":title,"author":[{"family":title}]});
            let fields = CitableFields::new(data.as_object().unwrap().clone());
            assert!(fields.plain().is_empty(), "{title}");
            assert_eq!(fields.losses(0).count(), 2, "{title}");
        }
        assert_eq!(
            citable(json!({"archive":"see /tmp/private","source":"see ~/secret"})),
            json!({})
        );
    }

    #[test]
    fn prose_preserves_parent_path_refusals() {
        for root in [
            "/Users/ada",
            "/Volumes/Work",
            "/home/ada",
            "/mnt/team",
            "/tmp",
            "/private/var",
            r"C:\Clients",
            "D:/Payroll",
            r"\\host\share",
            "~/Files",
        ] {
            let path = format!("{root}/draft.pdf");
            for word in [
                path.clone(),
                format!("[{path}]"),
                format!("'{path}'"),
                format!("<i>{path}</i>"),
                path.replace('/', "%2F").replace('\\', "%5C"),
            ] {
                for before in ["", "Draft ", "/etc/passwd "] {
                    for after in ["", " today", " /dev/null"] {
                        let title = format!("{before}{word}{after}");
                        if points_to_device(&Projection::new(&title, false).plain) {
                            assert_eq!(citable(json!({"title":title})), json!({}), "{title}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn withheld_publication_fields_are_named() {
        for field in ["publisher", "original-publisher", "event"] {
            let fields = CitableFields::new(json!({field:"/Users/ada/Private Press"}).as_object().unwrap().clone());
            assert!(fields.plain().is_empty());
            assert_eq!(json!(fields.losses(0).collect::<Vec<_>>())[0]["field"], field);
        }
    }

    #[test]
    fn overrides_fill_only_missing_fields() {
        let note = "Invented prose first\noriginal-title: Invented earlier title\ntitle: Ignored title\n{:publisher-place: Invented City}\nauthor: Doe || Jane\nauthor: Invented Group\nissued: 1859\nMore invented prose\ngenre: after prose is ignored";
        assert_eq!(
            citable(json!({"title": "Invented title", "note": note})),
            json!({
                "title": "Invented title",
                "original-title": "Invented earlier title",
                "publisher-place": "Invented City",
                "author": [{"family": "Doe", "given": "Jane"}, {"literal": "Invented Group"}],
                "issued": {"raw": "1859"},
            })
        );
    }

    #[test]
    fn only_csl_variables_and_public_urls_are_lifted() {
        assert_eq!(
            citable(
                json!({"note": "todo: invented private task\nnote: invented\nannote: invented\nURL: zotero://select/library/items/INVENTED"})
            ),
            json!({})
        );
        assert_eq!(
            citable(
                json!({"URL": "zotero://open-pdf/library/items/INVENTED", "note": "URL: https://example.invalid/work"})
            ),
            json!({"URL": "https://example.invalid/work"})
        );
    }

    #[test]
    fn private_and_application_urls_are_not_public() {
        for url in [
            "zotero://open-pdf/library/items/INVENTED",
            "file:///home/invented/private.pdf",
            "x-devonthink-item://INVENTED",
            "C:\\invented\\private.pdf",
            "/home/invented/private.pdf",
            "private.pdf",
            "papers.zip",
            "https://example.invalid /home/invented",
        ] {
            assert!(PublicUrl::new(url).is_none(), "{url}");
        }
        for url in [
            "https://example.invalid/work",
            "example.invalid/work",
            "doi:10.1000/invented",
        ] {
            assert!(PublicUrl::new(url).is_some(), "{url}");
        }
    }

    #[test]
    fn shared_files_omit_named_home_paths_in_bibliographic_fields() {
        let fields = json!({
            "type": "book",
            "title": "Notes at ~invented/confidential-source",
            "author": [{"literal":"Notes—%7Einv<i>ented</i>%2Fprivate"}],
            "abstract": "Invented memo ~invented/confidential-source"
        });
        let shared = CitableFields::for_shared_file(fields.as_object().unwrap().clone());
        assert_eq!(serde_json::to_value(shared).unwrap(), json!({"type":"book"}));
    }

    #[test]
    fn unclosed_inline_fields_take_linear_time() {
        let started = std::time::Instant::now();
        assert_eq!(citable(json!({"note": "{:a:".repeat(1 << 18)})), json!({}));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}

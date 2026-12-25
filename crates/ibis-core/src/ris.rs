//! RIS transfer of share-safe references. The caller owns selection and can
//! report references the writer cannot represent without changing their meaning.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::citable::{CitableFields, ExportName};

/// One written RIS record and whether the publication date lost detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    pub date_shortened: bool,
}

/// A reference the pack must leave out of its RIS file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExportError {
    #[error("RIS would split the contributor's name at a comma")]
    AmbiguousName,
}

#[derive(Clone, Copy)]
enum Group {
    Article,
    Book,
    Part,
    ConferencePaper,
    Web,
    Other,
}

fn kind(csl: &Map<String, Value>) -> (&'static str, Group) {
    use Group::*;
    match csl.get("type").and_then(Value::as_str) {
        Some("article-journal") => ("JOUR", Article),
        Some("article-magazine") => ("MGZN", Article),
        Some("article-newspaper") => ("NEWS", Article),
        Some("book") => ("BOOK", Book),
        Some("chapter") => ("CHAP", Part),
        Some("entry-encyclopedia") => ("ENCYC", Part),
        Some("entry-dictionary") => ("DICT", Part),
        // CONF can mean a whole proceedings volume in some readers.
        Some("paper-conference") => ("CPAPER", ConferencePaper),
        Some("webpage") => ("ELEC", Web),
        Some("post-weblog") => ("BLOG", Web),
        Some("software") => ("COMP", Other),
        Some("dataset") => ("DATA", Other),
        Some("patent") => ("PAT", Other),
        Some("motion_picture") => ("VIDEO", Other),
        Some("broadcast") if csl.get("medium").and_then(Value::as_str) == Some("Video") => ("VIDEO", Other),
        Some("broadcast" | "song") => ("SOUND", Other),
        Some("legal_case") => ("CASE", Other),
        Some("legislation" | "regulation" | "treaty") => ("STAT", Other),
        Some("bill") => ("BILL", Other),
        Some("hearing") => ("HEAR", Other),
        Some("manuscript") => ("UNPB", Other),
        Some("report") => ("RPRT", Other),
        Some("thesis") => ("THES", Other),
        Some("map") => ("MAP", Other),
        Some("standard") => ("STAND", Other),
        Some("graphic") => ("ART", Other),
        Some("figure") => ("FIGURE", Other),
        Some("personal_communication") => ("PCOMM", Other),
        Some("pamphlet") => ("PAMP", Other),
        Some("musical_score") => ("MUSIC", Other),
        Some("classic") => ("CLSWK", Other),
        _ => ("GEN", Other),
    }
}

/// Write one UTF-8 RIS record, including its terminating CRLF. An error lets
/// the caller report the omission while including the reference elsewhere.
pub fn record(fields: &CitableFields) -> Result<Written, ExportError> {
    let csl = fields.plain();
    let (tag, group) = kind(csl);
    let mut output = String::new();
    line(&mut output, "TY", tag);
    scalar(&mut output, csl, "title", "TI");
    for (role, tag) in [("author", "AU"), ("editor", "ED")] {
        for name in fields.names(role) {
            field(&mut output, tag, &person(name)?);
        }
    }
    match group {
        Group::Article => {
            scalar(&mut output, csl, "container-title", "T2");
            scalar(&mut output, csl, "container-title-short", "J2");
            scalar(&mut output, csl, "ISSN", "SN");
        }
        Group::Book => {
            scalar(&mut output, csl, "collection-title", "T2");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Group::Part => {
            scalar(&mut output, csl, "container-title", "T2");
            scalar(&mut output, csl, "collection-title", "T3");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Group::ConferencePaper => {
            // Zotero distinguishes the event from the published proceedings.
            scalar(&mut output, csl, "event-title", "T2");
            scalar(&mut output, csl, "container-title", "C3");
            scalar(&mut output, csl, "collection-title", "T3");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Group::Web => scalar(&mut output, csl, "container-title", "T2"),
        Group::Other => {
            scalar(&mut output, csl, "container-title", "T2");
            scalar(&mut output, csl, "genre", "M3");
            scalar(&mut output, csl, "number", "AN");
        }
    }
    for (name, tag) in [
        ("title-short", "ST"),
        ("volume", "VL"),
        ("issue", "IS"),
        ("publisher", "PB"),
        ("publisher-place", "CY"),
        ("edition", "ET"),
        ("language", "LA"),
        ("DOI", "DO"),
        ("URL", "UR"),
    ] {
        scalar(&mut output, csl, name, tag);
    }
    if matches!(group, Group::Book) {
        scalar(&mut output, csl, "number-of-pages", "SP");
    } else if let Some(page) = csl.get("page") {
        match page.as_str().and_then(page_range) {
            Some((start, end)) => {
                field(&mut output, "SP", start);
                field(&mut output, "EP", end);
            }
            None => scalar(&mut output, csl, "page", "SP"),
        }
    }
    let mut date_shortened = false;
    if let Some(issued) = csl.get("issued") {
        if let Some(date) = exact_date(issued, false) {
            // EndNote takes the year from its own tag.
            field(&mut output, "PY", &date[..4]);
            field(&mut output, "DA", &date);
        } else {
            date_shortened = true;
            if let Some(year) = first_year(issued) {
                field(&mut output, "PY", &format!("{year:04}"));
            }
        }
    }
    // An incomplete access date would invent January or day one on import.
    if let Some(date) = csl.get("accessed").and_then(|value| exact_date(value, true)) {
        field(&mut output, "Y2", &date);
    }
    line(&mut output, "ER", "");
    Ok(Written {
        text: output,
        date_shortened,
    })
}

fn scalar(output: &mut String, fields: &Map<String, Value>, name: &str, tag: &str) {
    match fields.get(name) {
        Some(Value::String(value)) => field(output, tag, value),
        Some(Value::Number(value)) => field(output, tag, &value.to_string()),
        _ => {}
    }
}

fn person(name: &ExportName) -> Result<String, ExportError> {
    // RIS readers including Zotero split names at the first comma.
    if let Some(literal) = &name.literal {
        return if literal.contains(',') {
            Err(ExportError::AmbiguousName)
        } else {
            Ok(literal.clone())
        };
    }
    let family = name.family.as_deref().unwrap_or_default();
    let family = match name.non_dropping.as_deref() {
        Some(prefix) if prefix.ends_with(['\'', '’', '-']) => format!("{prefix}{family}"),
        prefix => words([prefix, Some(family)]),
    };
    if family.contains(',') {
        return Err(ExportError::AmbiguousName);
    }
    let given = words([name.given.as_deref(), name.dropping.as_deref()]);
    Ok([Some(family.as_str()), Some(given.as_str()), name.suffix.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", "))
}

fn words(parts: [Option<&str>; 2]) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn page_range(value: &str) -> Option<(&str, &str)> {
    let (start, end) = value.split_once("--").or_else(|| value.split_once(['-', '–', '—']))?;
    let page = |part: &str| {
        part.bytes().all(|byte| byte.is_ascii_alphanumeric()) && part.bytes().any(|byte| byte.is_ascii_digit())
    };
    let (start, end) = (start.trim(), end.trim());
    (page(start) && page(end)).then_some((start, end))
}

/// One exact calendar date in RIS's `YYYY[/MM[/DD]]` form.
/// Ranges, approximate dates and seasons fall back to `first_year` / `date_text`.
fn exact_date(value: &Value, complete: bool) -> Option<String> {
    if value.get("circa").is_some_and(|v| v != false && v != 0)
        || value.get("season").is_some()
        || date_text(value).is_some()
    {
        return None;
    }
    let [parts] = value.get("date-parts")?.as_array()?.as_slice() else {
        return None;
    };
    let parts = parts.as_array()?;
    let year = parts.first()?.as_i64().filter(|year| (1..=9999).contains(year))?;
    let mut result = format!("{year:04}");
    if let Some(month) = parts.get(1) {
        let month = month.as_i64().filter(|month| (1..=12).contains(month))?;
        let _ = write!(result, "/{month:02}");
    }
    if let Some(day) = parts.get(2) {
        let day = day.as_i64().filter(|day| (1..=31).contains(day))?;
        let _ = write!(result, "/{day:02}");
    } else if complete {
        return None;
    }
    Some(result)
}

fn first_year(value: &Value) -> Option<i64> {
    if let Some(year) = value
        .get("date-parts")
        .and_then(Value::as_array)
        .and_then(|dates| dates.first())
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
        .and_then(Value::as_i64)
        .filter(|year| (1..=9999).contains(year))
    {
        return Some(year);
    }
    if let Some(year) = crate::summary::issued_year(Some(value))
        .map(i64::from)
        .filter(|year| (1..=9999).contains(year))
    {
        return Some(year);
    }
    text_year(&date_text(value)?)
}

fn text_year(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let negative = start > 0 && bytes[start - 1] == b'-';
            if !negative
                && i - start == 4
                && let Ok(year) = text[start..i].parse::<i64>()
                && (1..=9999).contains(&year)
            {
                return Some(year);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn date_text(value: &Value) -> Option<String> {
    ["literal", "raw"]
        .into_iter()
        .filter_map(|key| value.get(key).and_then(Value::as_str))
        .map(flatten)
        .find(|text| !text.is_empty())
}

fn flatten(value: &str) -> String {
    value
        .split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// RIS has no escaping for a field separator inside a value. Flatten it here
/// so data can never create another tag or terminate the record.
fn field(output: &mut String, tag: &str, value: &str) {
    let value = flatten(value);
    if !value.is_empty() {
        line(output, tag, &value);
    }
}

fn line(output: &mut String, tag: &str, value: &str) {
    let _ = write!(output, "{tag}  - {value}\r\n");
}

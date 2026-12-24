//! RIS transfer of share-safe references. The caller owns selection and can
//! report references the writer cannot represent without changing their meaning.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::citable::{CitableFields, ExportName};

/// A reference the pack must leave out of its RIS file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExportError {
    #[error("the reference type is unsupported in RIS")]
    UnsupportedType,
    #[error("RIS would split the contributor's name at a comma")]
    AmbiguousName,
}

#[derive(Clone, Copy)]
enum Kind {
    Journal,
    Magazine,
    Newspaper,
    Book,
    Chapter,
    ConferencePaper,
    Webpage,
    Generic,
    Manuscript,
    Report,
    Thesis,
}

impl Kind {
    fn from_csl(csl: Option<&Value>) -> Result<Self, ExportError> {
        Ok(match csl.and_then(Value::as_str) {
            Some("article-journal") => Self::Journal,
            Some("article-magazine") => Self::Magazine,
            Some("article-newspaper") => Self::Newspaper,
            Some("book") => Self::Book,
            Some("chapter") => Self::Chapter,
            Some("paper-conference") => Self::ConferencePaper,
            Some("webpage") => Self::Webpage,
            // Zotero's preprint is an unclassified article in CSL.
            Some("article" | "document") => Self::Generic,
            Some("manuscript") => Self::Manuscript,
            Some("report") => Self::Report,
            Some("thesis") => Self::Thesis,
            _ => return Err(ExportError::UnsupportedType),
        })
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Journal => "JOUR",
            Self::Magazine => "MGZN",
            Self::Newspaper => "NEWS",
            Self::Book => "BOOK",
            Self::Chapter => "CHAP",
            // CONF can mean a whole proceedings volume in some readers.
            Self::ConferencePaper => "CPAPER",
            Self::Webpage => "ELEC",
            Self::Generic => "GEN",
            Self::Manuscript => "UNPB",
            Self::Report => "RPRT",
            Self::Thesis => "THES",
        }
    }
}

/// Write one UTF-8 RIS record, including its terminating CRLF. An error lets
/// the caller report the omission while including the reference elsewhere.
pub fn record(fields: &CitableFields) -> Result<String, ExportError> {
    let csl = fields.plain();
    let kind = Kind::from_csl(csl.get("type"))?;
    let mut output = String::new();
    line(&mut output, "TY", kind.tag());
    scalar(&mut output, csl, "title", "TI");
    for (role, tag) in [("author", "AU"), ("editor", "ED")] {
        for name in fields.names(role) {
            field(&mut output, tag, &person(name)?);
        }
    }
    match kind {
        Kind::Journal | Kind::Magazine | Kind::Newspaper => {
            scalar(&mut output, csl, "container-title", "T2");
            scalar(&mut output, csl, "container-title-short", "J2");
            scalar(&mut output, csl, "ISSN", "SN");
        }
        Kind::Book => {
            scalar(&mut output, csl, "collection-title", "T2");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Kind::Chapter => {
            scalar(&mut output, csl, "container-title", "T2");
            scalar(&mut output, csl, "collection-title", "T3");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Kind::ConferencePaper => {
            // Zotero distinguishes the event from the published proceedings.
            scalar(&mut output, csl, "event-title", "T2");
            scalar(&mut output, csl, "container-title", "C3");
            scalar(&mut output, csl, "collection-title", "T3");
            scalar(&mut output, csl, "ISBN", "SN");
        }
        Kind::Webpage => scalar(&mut output, csl, "container-title", "T2"),
        Kind::Generic | Kind::Manuscript | Kind::Report | Kind::Thesis => {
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
    if matches!(kind, Kind::Book) {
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
    // Zotero fills absent access-date parts with January or day one on import.
    for (name, tag, complete) in [("issued", "DA", false), ("accessed", "Y2", true)] {
        if let Some(date) = csl.get(name).and_then(|value| date(value, complete)) {
            // EndNote takes the year from its own tag.
            if tag == "DA" {
                field(&mut output, "PY", &date[..4]);
            }
            field(&mut output, tag, &date);
        }
    }
    line(&mut output, "ER", "");
    Ok(output)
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

/// RIS holds one calendar date. Ranges, approximate dates and seasons could
/// be mistaken for a single exact publication or access date, so skip them.
fn date(value: &Value, complete: bool) -> Option<String> {
    if value.get("circa").and_then(Value::as_bool) == Some(true) || value.get("season").is_some() {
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
        let day = day.as_i64()?;
        let _ = write!(result, "/{day:02}");
    } else if complete {
        return None;
    }
    Some(result)
}

/// RIS has no escaping for a field separator inside a value. Flatten it here
/// so data can never create another tag or terminate the record.
fn field(output: &mut String, tag: &str, value: &str) {
    let value = value
        .split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !value.is_empty() {
        line(output, tag, &value);
    }
}

fn line(output: &mut String, tag: &str, value: &str) {
    let _ = write!(output, "{tag}  - {value}\r\n");
}

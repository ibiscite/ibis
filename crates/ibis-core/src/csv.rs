//! Ibis's CSV template, written. The reader in `ibis-sources` reads the same
//! columns back; docs/compatibility.md › CSV template lists them.

use serde_json::Value;

use crate::citable::{CitableFields, ExportName};

/// The template's columns, each a CSL variable. `type` and `title` are required.
pub const COLUMNS: [&str; 19] = [
    "type",
    "title",
    "author",
    "editor",
    "issued",
    "container-title",
    "collection-title",
    "volume",
    "issue",
    "page",
    "number",
    "edition",
    "publisher",
    "publisher-place",
    "DOI",
    "ISBN",
    "ISSN",
    "URL",
    "accessed",
];

/// One RFC 4180 row, ending in CRLF.
pub fn row<S: AsRef<str>>(cells: &[S]) -> String {
    let mut line = cells
        .iter()
        .map(|cell| cell_text(cell.as_ref()))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str("\r\n");
    line
}

/// The header row of the template.
pub fn header() -> String {
    row(&COLUMNS)
}

/// One reference as a template row. `None` without a type or title, which
/// the template requires.
pub fn record(fields: &CitableFields) -> Option<String> {
    let csl = fields.plain();
    let mut cells = Vec::with_capacity(COLUMNS.len());
    for column in COLUMNS {
        cells.push(match column {
            "author" | "editor" => fields.names(column).iter().map(person).collect::<Vec<_>>().join("; "),
            "issued" | "accessed" => csl.get(column).map(date).unwrap_or_default(),
            _ => match csl.get(column) {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Number(number)) => number.to_string(),
                _ => String::new(),
            },
        });
    }
    (!cells[0].trim().is_empty() && !cells[1].trim().is_empty()).then(|| row(&cells))
}

// Escape a real apostrophe before a formula marker as well, so reading
// removes exactly the one the writer added.
fn needs_guard(text: &str) -> bool {
    text.trim_start_matches('\'')
        .trim_start_matches(['\r', '\n'])
        .starts_with(['=', '+', '-', '@'])
}

pub fn unguard(text: &str) -> &str {
    text.strip_prefix('\'').filter(|rest| needs_guard(rest)).unwrap_or(text)
}

/// A cell, quoted when it holds a separator, quote or line break. A leading
/// formula character is kept as text by a spreadsheet only behind a quote.
fn cell_text(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| {
            if c.is_control() && !matches!(c, '\r' | '\n') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let formula = needs_guard(&flat);
    if formula || flat.contains([',', ';', '"', '\r', '\n']) {
        let prefix = if formula { "'" } else { "" };
        format!("\"{prefix}{}\"", flat.replace('"', "\"\""))
    } else {
        flat
    }
}

fn person(name: &ExportName) -> String {
    if let Some(literal) = &name.literal {
        // Quote a literal inside the list so its commas never introduce given names.
        return if literal.contains([',', ';', '"']) {
            serde_json::to_string(literal)
                .unwrap_or_default()
                .replace(';', r"\u003b")
        } else {
            literal.clone()
        };
    }
    let family = name.family.as_deref().unwrap_or_default();
    let family = match name.non_dropping.as_deref() {
        Some(prefix) if prefix.ends_with(['\'', '’', '-', ' ']) => format!("{prefix}{family}"),
        Some(prefix) => format!("{prefix} {family}"),
        None => family.to_owned(),
    };
    let given = [name.given.as_deref(), name.dropping.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    [family, given, name.suffix.clone().unwrap_or_default()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn date(value: &Value) -> String {
    let prefix = if value["circa"] == true { "~" } else { "" };
    let text = if let Some(dates) = value["date-parts"].as_array() {
        dates
            .iter()
            .filter_map(Value::as_array)
            .map(|parts| endpoint(parts))
            .collect::<Vec<_>>()
            .join("/")
    } else {
        value["literal"]
            .as_str()
            .or_else(|| value["raw"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    format!("{prefix}{text}")
}

fn endpoint(parts: &[Value]) -> String {
    parts
        .iter()
        .filter_map(Value::as_i64)
        .enumerate()
        .map(|(i, n)| if i == 0 { format!("{n:04}") } else { format!("{n:02}") })
        .collect::<Vec<_>>()
        .join("-")
}

#[test]
fn formulas_stay_text() {
    for formula in ["=1+1", "+2", "-2", "@reef"] {
        assert_eq!(row(&[formula]), format!("\"'{formula}\"\r\n"));
    }
}

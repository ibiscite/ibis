//! Ibis's CSV template, written. The reader in `ibis-sources` reads the same
//! columns back; docs/compatibility.md › CSV template lists them.

use serde_json::Value;

use crate::citable::{CitableFields, ExportName};

/// The template's CSL variables and an optional marker for Ibis-encoded rows.
/// Only `type` and `title` are required on import.
pub const COLUMNS: [&str; 20] = [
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
    "ibis",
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
            "ibis" => "1".to_owned(),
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
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/")
    } else {
        value["literal"]
            .as_str()
            .or_else(|| value["raw"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    if text.is_empty() {
        String::new()
    } else {
        format!("{prefix}{text}")
    }
}

fn endpoint(parts: &[Value]) -> String {
    let Some(year) = parts.first().and_then(Value::as_i64) else {
        return String::new();
    };
    // CSL uses 13–24 in the month slot for seasons; they are not calendar months.
    let month = parts
        .get(1)
        .and_then(Value::as_i64)
        .filter(|month| (1..=12).contains(month));
    let day = month.and_then(|_| parts.get(2).and_then(Value::as_i64));
    match (month, day) {
        (Some(month), Some(day)) => format!("{year:04}-{month:02}-{day:02}"),
        (Some(month), None) => format!("{year:04}-{month:02}"),
        _ => format!("{year:04}"),
    }
}

#[test]
fn season_numbers_are_not_written_as_months() {
    for season in 21..=24 {
        let fields = CitableFields::new(
            serde_json::json!({
                "type": "article-journal",
                "title": "Invented seasons",
                "issued": {"date-parts": [[2020, season]]}
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        let written = record(&fields).unwrap();
        assert!(written.contains(",2020,"), "{written}");
        assert!(!written.contains(&format!("2020-{season}")), "{written}");
    }
    assert_eq!(
        date(&serde_json::json!({"date-parts": [[2019, 21], [2021, 24]]})),
        "2019/2021"
    );
    assert_eq!(
        date(&serde_json::json!({"date-parts": [[2020, 22]], "circa": true})),
        "~2020"
    );
}

#[test]
fn formulas_stay_text() {
    for formula in ["=1+1", "+2", "-2", "@reef"] {
        assert_eq!(row(&[formula]), format!("\"'{formula}\"\r\n"));
    }
}

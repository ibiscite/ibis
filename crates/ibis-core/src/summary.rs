//! One reading of a record for every front end (#1675). The picker's rows, the
//! command line's search and show, MCP's results and the search index all read
//! a record's title, people, year and container here, so the same record shows
//! the same year and the same names everywhere. Wording ("No date",
//! "[untitled]") stays with each front end; what the record says does not.
use crate::model::{Name, strip_markup};
use serde_json::{Map, Value};

/// The longest date text a summary keeps; longer text ends with "…".
pub const DATE_TEXT_LIMIT: usize = 20;
/// The longest container a summary keeps; longer text ends with "…".
const CONTAINER_LIMIT: usize = 120;

/// What every front end shows of a record. Missing parts are `None` or empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordSummary {
    /// The title without markup.
    pub title: Option<String>,
    /// The authors in their order, each named once.
    pub authors: Vec<Author>,
    /// The year as digits when the date has one, otherwise the source's own
    /// date text ("circa spring 1890s"), cut to [`DATE_TEXT_LIMIT`].
    pub year: Option<String>,
    /// The journal, book or other container, else the publisher.
    pub container: Option<String>,
    /// The CSL item type, such as `article-journal`.
    pub item_type: Option<String>,
}

/// One author, as a reading line and as a short name for compact rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// In reading order: "Ana García", "国立研究所", or "et al." for a list
    /// the source truncated.
    pub name: String,
    /// The family name, or the whole name when it has no family part.
    pub short: String,
    /// The source supplied a marker in place of the remaining names.
    pub others: bool,
}

impl RecordSummary {
    /// The summary of a record's CSL fields, read through `field`.
    pub fn of<'a>(field: impl Fn(&str) -> Option<&'a Value>) -> Self {
        Self::with_text(field, strip_markup, crate::model::display_title, false)
    }

    /// The summary of already checked, decoded text. No further entity or
    /// markup interpretation may change a citable field after its privacy check.
    pub fn citable(fields: &crate::citable::CitableFields) -> Self {
        Self::with_text(|name| fields.plain().get(name), str::to_owned, str::to_owned, false)
    }

    fn with_text<'a>(
        field: impl Fn(&str) -> Option<&'a Value>,
        plain: fn(&str) -> String,
        title: fn(&str) -> String,
        full: bool,
    ) -> Self {
        let text = |name: &str| {
            field(name)
                .and_then(Value::as_str)
                .map(if name == "title" { title } else { plain })
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
        };
        let authors = field("author")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|value| author_named(Name::from_csl(value), plain))
            .collect();
        Self {
            title: text("title"),
            authors,
            year: date_text(field("issued"), plain),
            container: text("container-title")
                .or_else(|| text("publisher"))
                .map(|text| if full { text } else { capped(&text, CONTAINER_LIMIT) }),
            item_type: text("type"),
        }
    }
}

fn author_named(name: Name, plain: fn(&str) -> String) -> Option<Author> {
    let display = plain(&name.display()).trim().to_owned();
    if display.is_empty() {
        return None;
    }
    let short = if name.is_others() {
        None
    } else {
        name.literal.as_deref().or(name.family.as_deref()).map(plain)
    }
    .map(|short| short.trim().to_owned())
    .filter(|short| !short.is_empty())
    .unwrap_or_else(|| display.clone());
    Some(Author {
        name: display,
        short,
        others: name.is_others(),
    })
}

/// The year of a date as a number, for everything that compares, filters or
/// names by year: "2016a" is of 2016, and "circa spring 1890s" has none.
pub fn issued_year(issued: Option<&Value>) -> Option<i32> {
    numeric_year(issued).or_else(|| {
        ["raw", "literal"]
            .into_iter()
            .filter_map(|part| issued?.get(part)?.as_str())
            .find_map(|text| crate::citable::literal_year(text).map(|(year, _)| year))
    })
}

/// The year of a date that says no more than numbers: CSL `date-parts` (a number
/// or digits), else an ISO-like `raw` or `literal` date ("2016", "2016-05-01").
fn numeric_year(issued: Option<&Value>) -> Option<i32> {
    let issued = issued?;
    if let Some(year) = issued.pointer("/date-parts/0/0") {
        return match year {
            Value::Number(number) => number.as_i64().and_then(|year| i32::try_from(year).ok()),
            Value::String(text) => digits_year(text.trim()),
            _ => None,
        };
    }
    ["raw", "literal"]
        .into_iter()
        .filter_map(|part| issued.get(part).and_then(Value::as_str))
        .find_map(iso_year)
}

/// What a summary says for a date: its year, else its own text.
fn date_text(issued: Option<&Value>, plain: fn(&str) -> String) -> Option<String> {
    if let Some(year) = numeric_year(issued) {
        return Some(year.to_string());
    }
    literal_date_text(issued?.as_object()?, plain).map(|text| capped(&text, DATE_TEXT_LIMIT))
}

fn literal_date_text(issued: &Map<String, Value>, plain: fn(&str) -> String) -> Option<String> {
    ["literal", "raw"]
        .into_iter()
        .filter_map(|part| issued.get(part).and_then(Value::as_str))
        .map(|text| plain(text).split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|text| !text.is_empty())
}

/// A source date at its stated precision. Structured calendar dates use year,
/// month and day only when given; a literal date keeps the source's wording.
pub fn full_date_text(date: Option<&Value>) -> Option<String> {
    let date = crate::citable::date_for_display(date?);
    let parts = date.get("date-parts").and_then(Value::as_array);
    let text = if let Some(start) = parts.and_then(|parts| calendar_date_text(parts.first()?)) {
        match parts.and_then(|parts| parts.get(1)).and_then(calendar_date_text) {
            Some(end) => format!("{start}–{end}"),
            None => start,
        }
    } else {
        literal_date_text(&date, str::to_owned)?
    };
    if date.get("circa").and_then(Value::as_bool) == Some(true) {
        return Some(format!("~{text}"));
    }
    Some(text)
}

fn calendar_date_text(parts: &Value) -> Option<String> {
    let parts = parts.as_array()?;
    let year = parts.first()?.as_i64()?;
    // CSL also uses the month position for seasons. They are not calendar months.
    let month = parts.get(1).and_then(Value::as_i64).filter(|month| *month <= 12);
    let day = parts.get(2).and_then(Value::as_i64);
    Some(match (month, day) {
        (Some(month), Some(day)) => format!("{year}-{month:02}-{day:02}"),
        (Some(month), None) => format!("{year}-{month:02}"),
        _ => year.to_string(),
    })
}

/// The host of a web reference, without its path, credentials or other URL parts.
pub fn website_host(address: &str) -> Option<String> {
    let url = url::Url::parse(address.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let url::Host::Domain(host) = url.host()? else {
        return None;
    };
    Some(host.trim_end_matches('.').to_owned())
}

fn digits_year(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    (!digits.is_empty() && digits.len() <= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// "2016", "2016-05" or "2016-05-01" (also with `/`): the year.
fn iso_year(text: &str) -> Option<i32> {
    let numeric = |part: &str, lengths: std::ops::RangeInclusive<usize>| {
        lengths.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let mut parts = text.trim().split(['-', '/']);
    let year = parts.next()?;
    let rest: Vec<_> = parts.collect();
    (numeric(year, 4..=4) && rest.len() <= 2 && rest.iter().all(|part| numeric(part, 1..=2)))
        .then(|| year.parse().ok())
        .flatten()
}

/// `text` cut to at most `limit` characters, ending with an ellipsis.
pub fn capped(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

impl crate::contract::Record {
    /// What every front end shows of this record.
    pub fn summary(&self) -> RecordSummary {
        self.summary_with_container(false)
    }

    /// The same summary with the complete container for a detail view or tooltip.
    pub fn full_summary(&self) -> RecordSummary {
        self.summary_with_container(true)
    }

    fn summary_with_container(&self, full: bool) -> RecordSummary {
        // Compact names are read as they are held, building no JSON.
        let compact = self.csl.names("author");
        let mut summary = RecordSummary::with_text(
            |field| {
                if field == "author" && compact.is_some() {
                    None
                } else {
                    self.csl.get(field)
                }
            },
            strip_markup,
            crate::model::display_title,
            full,
        );
        if let Some(names) = compact {
            summary.authors = names
                .iter()
                .map(|name| name.to_name())
                .filter_map(|name| author_named(name, strip_markup))
                .collect();
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn summary(csl: Value) -> RecordSummary {
        RecordSummary::of(|field| csl.get(field))
    }

    #[test]
    fn scientific_titles_are_plain_even_when_tags_are_escaped() {
        for title in ["<i>Avis</i>", "&lt;i&gt;Avis&lt;/i&gt;"] {
            let record = json!({"title": format!("{title} &amp;amp; p < 0.05")});
            assert_eq!(summary(record.clone()).title.as_deref(), Some("Avis &amp; p < 0.05"));
            assert!(record["title"].as_str().unwrap().starts_with(title));
        }
    }

    #[test]
    fn full_dates_keep_their_calendar_precision_and_source_text() {
        for (date, expected) in [
            (json!({"date-parts":[[2025]]}), Some("2025")),
            (json!({"date-parts":[[2025,"3"]]}), Some("2025-03")),
            (json!({"date-parts":[[2024,2,29]]}), Some("2024-02-29")),
            (json!({"date-parts":[[2025,2,29]]}), Some("2025-02")),
            (json!({"date-parts":[[2025,13]]}), Some("2025")),
            (json!({"date-parts":[[2025,3],[2025,4,2]]}), Some("2025-03–2025-04-02")),
            (json!({"date-parts":[[2025,3]],"circa":true}), Some("~2025-03")),
            (json!({"literal":"<i>Spring</i>   2025"}), Some("Spring 2025")),
            (json!({"raw":"2025/03/04"}), Some("2025/03/04")),
            (json!({"date-parts":[[]]}), None),
        ] {
            assert_eq!(full_date_text(Some(&date)).as_deref(), expected, "{date}");
        }
        assert_eq!(full_date_text(None), None);
    }

    #[test]
    fn a_year_reads_the_same_however_the_source_wrote_it() {
        for (issued, year) in [
            (json!({"date-parts": [[2016]]}), Some("2016")),
            (json!({"date-parts": [["2016"]]}), Some("2016")),
            (json!({"date-parts": [[2016, 5, 1]], "circa": true}), Some("2016")),
            (json!({"raw": "2016-05-01"}), Some("2016")),
            (json!({"literal": "2016"}), Some("2016")),
            (json!({"literal": "2016a"}), Some("2016a")),
            (json!({"raw": "circa spring 1890s"}), Some("circa spring 1890s")),
            (json!({"literal": "<i>n.d.</i>  forthcoming"}), Some("n.d. forthcoming")),
            (
                json!({"raw": "in the reign of an invented monarch"}),
                Some("in the reign of an…"),
            ),
            (json!({"date-parts": [[]]}), None),
            (json!({"raw": "   "}), None),
            (json!({}), None),
        ] {
            assert_eq!(summary(json!({"issued": issued})).year.as_deref(), year, "{issued}");
        }
        assert_eq!(summary(json!({})).year, None);
    }

    #[test]
    fn a_year_with_a_letter_compares_and_filters_as_that_year() {
        for (issued, year) in [
            (json!({"date-parts": [["2016"]]}), Some(2016)),
            (json!({"literal": "2016a"}), Some(2016)),
            (json!({"raw": "2016/05"}), Some(2016)),
            (json!({"raw": "circa spring 1890s"}), None),
            (json!({"literal": "in press"}), None),
        ] {
            assert_eq!(issued_year(Some(&issued)), year, "{issued}");
        }
    }

    #[test]
    fn people_are_named_once_in_reading_order_with_a_short_form() {
        let found = summary(json!({"author": [
            {"family": "García", "given": "Ana"},
            {"literal": "Invented <i>Group</i>"},
            {"given": "Mononym"},
            {"family": "国立", "given": "研究所"},
            {},
            {"literal": "others"},
        ]}));
        let names: Vec<_> = found
            .authors
            .iter()
            .map(|a| (a.name.as_str(), a.short.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Ana García", "García"),
                ("Invented Group", "Invented Group"),
                ("Mononym", "Mononym"),
                ("国立研究所", "国立"),
                ("et al.", "et al."),
            ]
        );
    }
}

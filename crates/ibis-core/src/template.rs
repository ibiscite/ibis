//! Small text templates over the same share-safe fields as CSL outputs.
use crate::citable::{CitableFields, DoiLink, FieldProjection, PublicUrl};
use crate::citation::{self, ItemSupport};
use crate::contract::*;
use crate::syntax::{MAX_OUTPUT_BYTES, escape};
use serde_json::Value;

pub const MAX_TEMPLATE_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy)]
enum Escaping {
    Plain,
    Markdown,
    Html,
    Wikitext,
    Latex,
}

pub struct Template {
    pub name: String,
    escape: Escaping,
    required: Vec<String>,
    body: Vec<Part>,
    /// The body writes the cited place, so a locator is not lost.
    locators: [bool; 3],
}

enum Part {
    Text(String),
    Field(String),
    If {
        field: String,
        equals: Option<String>,
        yes: Vec<Part>,
        no: Vec<Part>,
    },
    /// Once for each name of a name list, at most `limit` of them.
    Each {
        field: String,
        limit: Option<usize>,
        body: Vec<Part>,
    },
}

/// Fields a template can use for the cited place: `locator-p` for one page,
/// `locator-pp` for a page range and `locator-loc` for anything else, the
/// way Wikipedia's short footnotes take them.
const LOCATOR_FIELDS: [&str; 3] = ["locator-p", "locator-pp", "locator-loc"];

impl Template {
    /// Header with name, escaping and optional required fields, then the body.
    pub fn parse(source: &str) -> Option<Self> {
        if source.len() > MAX_TEMPLATE_BYTES {
            return None;
        }
        let normalized = source.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let (header, body) = normalized.split_once("\n\n")?;
        let mut lines = header.lines();
        let name = lines.next()?.strip_prefix("name: ")?.trim();
        if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
            return None;
        }
        let escape = match lines.next()?.strip_prefix("escape: ")? {
            "plain" => Escaping::Plain,
            "markdown" => Escaping::Markdown,
            "html" => Escaping::Html,
            "wikitext" => Escaping::Wikitext,
            "latex" => Escaping::Latex,
            _ => return None,
        };
        let required = match lines.next() {
            Some(line) => line
                .strip_prefix("require: ")?
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            None => Vec::new(),
        };
        if lines.next().is_some() || !required.iter().all(|name| field_name(name)) {
            return None;
        }
        let locators = LOCATOR_FIELDS.map(|field| body.contains(&format!("${{{field}}}")));
        let (body, end) = parse_parts(&mut body.trim_end_matches('\n'), 0)?;
        (end.is_empty() && !body.is_empty()).then(|| Self {
            name: name.into(),
            escape,
            required,
            body,
            locators,
        })
    }

    pub fn cite(
        &self,
        snapshot: &Snapshot,
        request: &CitationRequest,
        project_fields: FieldProjection,
    ) -> Result<CitationResult, CitationError> {
        let checked = citation::check(snapshot, None, request, |item| ItemSupport {
            form: item.form.unwrap_or(request.form) == CitationForm::Normal,
            ..ItemSupport::ALL
        })?;
        let mut display = DisplayTree::default();
        let mut outcomes = Vec::new();
        let mut losses = Vec::new();
        let mut warnings = Vec::new();
        let mut text = String::new();
        for (index, (item, record)) in request.items.iter().zip(checked).enumerate() {
            let rendered = record.and_then(|record| {
                let fields = project_fields(record.csl.to_map());
                losses.extend(fields.losses(index));
                let value = |name: &str| match name {
                    "locator-p" | "locator-pp" | "locator-loc" => locator(item.locator.as_ref(), name),
                    _ => field(&fields, name),
                };
                if self.required.iter().any(|name| value(name).is_empty()) {
                    return Err(CitationError::MissingDetails);
                }
                let mut rendered = String::new();
                render(&self.body, &value, &fields, self.escape, &mut rendered)?;
                if rendered.trim().is_empty() {
                    return Err(CitationError::MissingDetails);
                }
                warnings.extend(record.warnings.iter().map(|code| CitationWarning {
                    item: index,
                    code: *code,
                }));
                Ok(rendered)
            });
            let rendered = match rendered {
                Ok(rendered) => rendered,
                Err(CitationError::OutputTooLarge) => return Err(CitationError::OutputTooLarge),
                Err(error) => {
                    outcomes.push(ItemOutcome::Refused { item: index, error });
                    continue;
                }
            };
            for (field, present) in [
                (
                    LossField::Locator,
                    item.locator.is_some()
                        && !LOCATOR_FIELDS
                            .iter()
                            .zip(self.locators)
                            .any(|(field, used)| used && !locator(item.locator.as_ref(), field).is_empty()),
                ),
                (LossField::Prefix, !item.prefix.is_empty()),
                (LossField::Suffix, !item.suffix.is_empty()),
                (LossField::AuthorSuppression, item.suppress_author),
            ] {
                if present {
                    losses.push(Loss {
                        item: Some(index),
                        field,
                        reason: LossReason::Unsupported,
                    });
                }
            }
            if !text.is_empty() {
                text.push('\n');
                display.nodes.push(node(None, "\n".into()));
            }
            text.push_str(&rendered);
            if text.len() > MAX_OUTPUT_BYTES {
                return Err(CitationError::OutputTooLarge);
            }
            display.nodes.push(node(Some(index), rendered));
            outcomes.push(ItemOutcome::Rendered { item: index });
        }
        Ok(CitationResult::new(text, None, None, display, outcomes, losses, vec![]).with_warnings(warnings))
    }
}

fn node(item: Option<usize>, text: String) -> DisplayNode {
    DisplayNode {
        blocks: vec![],
        item,
        content: vec![DisplayRun {
            text,
            ..DisplayRun::default()
        }],
    }
}

fn field_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// Read a section and return the token that closed it.
fn parse_parts(source: &mut &str, depth: usize) -> Option<(Vec<Part>, &'static str)> {
    if depth > 16 {
        return None;
    }
    let mut parts = Vec::new();
    while let Some((literal, tail)) = source.split_once("${") {
        if !literal.is_empty() {
            parts.push(Part::Text(literal.into()));
        }
        let (token, rest) = tail.split_once('}')?;
        *source = rest;
        match token {
            ":" => return Some((parts, ":")),
            "/" => return Some((parts, "/")),
            _ if token.starts_with('#') => {
                let (name, limit) = match token[1..].split_once(':') {
                    Some((name, limit)) => (name, Some(limit.parse::<usize>().ok().filter(|limit| *limit > 0)?)),
                    None => (&token[1..], None),
                };
                if !field_name(name) {
                    return None;
                }
                let (body, end) = parse_parts(source, depth + 1)?;
                if end != "/" {
                    return None;
                }
                parts.push(Part::Each {
                    field: name.into(),
                    limit,
                    body,
                });
            }
            _ if token.starts_with('?') => {
                let test = &token[1..];
                let (name, equals) = test
                    .split_once('=')
                    .map_or((test, None), |(name, value)| (name, Some(value.into())));
                if !field_name(name) {
                    return None;
                }
                let (yes, end) = parse_parts(source, depth + 1)?;
                let (no, end) = if end == ":" {
                    parse_parts(source, depth + 1)?
                } else {
                    (vec![], end)
                };
                if end != "/" {
                    return None;
                }
                parts.push(Part::If {
                    field: name.into(),
                    equals,
                    yes,
                    no,
                });
            }
            _ if field_name(token) => parts.push(Part::Field(token.into())),
            _ => return None,
        }
    }
    if !source.is_empty() {
        parts.push(Part::Text((*source).into()));
    }
    *source = "";
    Some((parts, ""))
}

fn field(fields: &CitableFields, name: &str) -> String {
    let map = fields.plain();
    let url = || {
        let value = map.get("URL")?.as_str()?;
        if let Some((scheme, _)) = value.split_once(':')
            && scheme.eq_ignore_ascii_case("doi")
        {
            return DoiLink::new(value).map(|doi| doi.as_str().to_owned());
        }
        crate::identifier::public_url(value).or_else(|| PublicUrl::new(value).map(|url| url.as_str().to_owned()))
    };
    let value = match name {
        "link" => {
            return fields
                .doi()
                .map(|doi| doi.as_str().to_owned())
                .or_else(url)
                .unwrap_or_default();
        }
        "URL" => return url().unwrap_or_default(),
        "year" => {
            return map
                .get("issued")
                .and_then(|date| date.get("date-parts"))
                .and_then(|parts| parts.get(0)?.get(0)?.as_i64())
                .map(|year| year.to_string())
                .unwrap_or_default();
        }
        _ => map.get(name),
    };
    match value {
        Some(Value::String(text)) => text.trim().into(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(|name| {
                let parts = name.as_object()?;
                let get = |key| parts.get(key).and_then(Value::as_str);
                Some(get("literal").map(str::to_owned).unwrap_or_else(|| {
                    [
                        "given",
                        "dropping-particle",
                        "non-dropping-particle",
                        "family",
                        "suffix",
                    ]
                    .into_iter()
                    .filter_map(get)
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
                }))
            })
            .collect::<Vec<_>>()
            .join("; "),
        Some(Value::Object(date)) => {
            if let Some(literal) = date.get("literal").and_then(Value::as_str) {
                return literal.to_owned();
            }
            date.get("date-parts")
                .and_then(|dates| dates.get(0)?.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .enumerate()
                        .filter_map(|(index, part)| {
                            let number = part.as_i64()?;
                            Some(if index == 0 {
                                format!("{number:04}")
                            } else {
                                format!("{number:02}")
                            })
                        })
                        .collect::<Vec<_>>()
                        .join("-")
                })
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn render(
    parts: &[Part],
    value: &dyn Fn(&str) -> String,
    fields: &CitableFields,
    escape: Escaping,
    output: &mut String,
) -> Result<(), CitationError> {
    for part in parts {
        match part {
            Part::Text(text) => output.push_str(text),
            Part::Field(name) => output.push_str(&escaped(escape, name, &value(name))),
            Part::If { field, equals, yes, no } => {
                let text = value(field);
                let condition = equals.as_ref().map_or(!text.is_empty(), |expected| text == *expected);
                render(if condition { yes } else { no }, value, fields, escape, output)?;
            }
            Part::Each { field, limit, body } => {
                let names = fields.plain().get(field.as_str()).and_then(Value::as_array);
                let names = names.into_iter().flatten().filter_map(Value::as_object);
                for (index, name) in names.take(limit.unwrap_or(usize::MAX)).enumerate() {
                    let scoped = |part: &str| name_part(name, index, part).unwrap_or_else(|| value(part));
                    render(body, &scoped, fields, escape, output)?;
                }
            }
        }
        if output.len() > MAX_OUTPUT_BYTES {
            return Err(CitationError::OutputTooLarge);
        }
    }
    Ok(())
}

/// Inside `${#author}`: `n` counts names from 1; `family` has its particle,
/// `given` its suffix; `literal` is an organization's name; `name` is the
/// whole name. Other fields are the record's.
fn name_part(name: &serde_json::Map<String, Value>, index: usize, part: &str) -> Option<String> {
    let get = |key: &str| name.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("");
    let join = |parts: &[&str], separator: &str| {
        parts
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(separator)
    };
    Some(match part {
        "n" => (index + 1).to_string(),
        "literal" => get("literal").to_owned(),
        "family" => join(&[get("non-dropping-particle"), get("family")], " "),
        "given" => join(
            &[&join(&[get("given"), get("dropping-particle")], " "), get("suffix")],
            ", ",
        ),
        "name" if !get("literal").is_empty() => get("literal").to_owned(),
        "name" => join(
            &[
                get("given"),
                get("dropping-particle"),
                get("non-dropping-particle"),
                get("family"),
                get("suffix"),
            ],
            " ",
        ),
        _ => return None,
    })
}

/// The cited place in the field `name` asks for: one page, a page range,
/// or any other locator with its label.
fn locator(locator: Option<&Locator>, name: &str) -> String {
    let Some(locator) = locator else {
        return String::new();
    };
    let value = locator.value.trim();
    let range = escape::is_range(value);
    match (name, locator.term) {
        ("locator-p", LocatorTerm::Page) if !range => value.to_owned(),
        ("locator-pp", LocatorTerm::Page) if range => value.to_owned(),
        ("locator-loc", LocatorTerm::Page) => String::new(),
        ("locator-loc", term) => {
            let label = crate::locator::short_label(term);
            if label.is_empty() {
                value.to_owned()
            } else {
                format!("{label} {value}")
            }
        }
        _ => String::new(),
    }
}

fn escaped(escaping: Escaping, field: &str, value: &str) -> String {
    match escaping {
        Escaping::Plain => value.into(),
        Escaping::Html => escape::html_escape(value),
        Escaping::Latex => escape::latex_affix_escape(value),
        Escaping::Markdown if matches!(field, "URL" | "link" | "archive-url") => value
            .replace('(', "%28")
            .replace(')', "%29")
            .replace('<', "%3C")
            .replace('>', "%3E")
            .replace(' ', "%20"),
        Escaping::Markdown => {
            let mut escaped = String::new();
            for ch in value.chars() {
                if "\\\u{60}*_{}[]<>&#|~!".contains(ch) {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            escaped
        }
        // A link stays a link: only what would end it or the template is encoded.
        Escaping::Wikitext if matches!(field, "URL" | "link" | "archive-url") => {
            let mut escaped = String::new();
            for ch in value.chars() {
                match ch {
                    ' ' => escaped.push_str("%20"),
                    '|' => escaped.push_str("%7C"),
                    '[' => escaped.push_str("%5B"),
                    ']' => escaped.push_str("%5D"),
                    '{' => escaped.push_str("%7B"),
                    '}' => escaped.push_str("%7D"),
                    '<' => escaped.push_str("%3C"),
                    '>' => escaped.push_str("%3E"),
                    '"' => escaped.push_str("%22"),
                    '\r' | '\n' => {}
                    _ => escaped.push(ch),
                }
            }
            escaped
        }
        // Only what wikitext would read as markup is written as an entity, so
        // "Women's health" and "R&D" stay as editors type them.
        Escaping::Wikitext => {
            let chars: Vec<char> = value.chars().collect();
            let signature = value.contains("~~~");
            let mut escaped = String::new();
            for (index, &ch) in chars.iter().enumerate() {
                let previous = index.checked_sub(1).map(|before| chars[before]);
                let entity = || {
                    let rest: String = chars[index + 1..].iter().take(12).collect();
                    rest.split_once(';').is_some_and(|(name, _)| {
                        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
                    })
                };
                escaped.push_str(match ch {
                    '<' => "&lt;",
                    '>' => "&gt;",
                    '[' => "&#91;",
                    ']' => "&#93;",
                    '{' => "&#123;",
                    '}' => "&#125;",
                    '|' => "&#124;",
                    '&' if entity() => "&amp;",
                    '\'' if previous == Some('\'') => "&#39;",
                    '_' if previous == Some('_') => "&#95;",
                    '~' if signature => "&#126;",
                    '\r' | '\n' => " ",
                    _ => {
                        escaped.push(ch);
                        continue;
                    }
                });
            }
            escaped
        }
    }
}

#[test]
fn author_skips_empty_parts() {
    for family in [
        "Reed",
        "de Vale",
        "高橋",
        "<i>Reed</i>",
        r#"<span class="nocase">X</span>"#,
    ] {
        let author = |name: Value| {
            field(
                &CitableFields::new(serde_json::json!({"author":[name]}).as_object().unwrap().clone()),
                "author",
            )
        };
        assert_eq!(
            author(serde_json::json!({"family":family,"given":""})),
            author(serde_json::json!({"family":family}))
        );
    }
}

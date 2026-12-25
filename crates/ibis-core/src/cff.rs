//! CITATION.cff (Citation File Format 1.2.0) from share-safe references.
//!
//! The first reference is the work the file describes: its title and authors
//! are the file's own and it is the `preferred-citation`. Any further
//! references are listed under `references`. Every string is written as a
//! JSON string, which YAML reads as a double-quoted scalar, so no value can
//! change the file's structure.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::citable::{CitableFields, ExportName};
use crate::contract::CitationError;

/// Whether `fields` has the title and authors a CITATION.cff reference requires.
pub fn writable(fields: &CitableFields) -> bool {
    !authors(fields).is_empty()
        && fields
            .plain()
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| !title.trim().is_empty())
}

/// The whole file for `references`, the first being the work it describes.
pub fn document(references: &[CitableFields]) -> Result<String, CitationError> {
    let Some((first, rest)) = references.split_first() else {
        return Ok(String::new());
    };
    if !references.iter().all(writable) {
        return Err(CitationError::MissingDetails);
    }
    let mut out = String::new();
    out.push_str("cff-version: 1.2.0\n");
    out.push_str("message: \"If you use this work, please cite it as below.\"\n");
    let csl = first.plain();
    if let Some(kind @ ("software" | "dataset")) = cff_type(csl) {
        let _ = writeln!(out, "type: {kind}");
    }
    scalar(&mut out, "", "title", csl.get("title"));
    people(&mut out, "", "authors", authors(first))?;
    if let Some(doi) = first.doi() {
        scalar(&mut out, "", "doi", Some(&Value::String(doi.identifier().to_owned())));
    }
    scalar(&mut out, "", "url", csl.get("URL"));
    out.push_str("preferred-citation:\n");
    reference(&mut out, "  ", first)?;
    if !rest.is_empty() {
        out.push_str("references:\n");
        for fields in rest {
            reference(&mut out, "  - ", fields)?;
        }
    }
    Ok(out)
}

/// One reference object. `lead` starts its first line; later lines are
/// indented to match.
fn reference(out: &mut String, lead: &str, fields: &CitableFields) -> Result<(), CitationError> {
    let indent = " ".repeat(lead.len());
    let csl = fields.plain();
    let _ = writeln!(out, "{lead}type: {}", cff_type(csl).unwrap_or("generic"));
    scalar(out, &indent, "title", csl.get("title"));
    people(out, &indent, "authors", authors(fields))?;
    if !fields.names("author").is_empty() && !fields.names("editor").is_empty() {
        people(out, &indent, "editors", fields.names("editor"))?;
    }
    let container = if csl.get("type").and_then(Value::as_str) == Some("article-journal") {
        "journal"
    } else {
        "collection-title"
    };
    scalar(out, &indent, container, csl.get("container-title"));
    for (csl_name, cff_name) in [
        ("volume", "volume"),
        ("issue", "issue"),
        ("edition", "edition"),
        ("number", "number"),
        ("ISBN", "isbn"),
        ("ISSN", "issn"),
        ("URL", "url"),
    ] {
        scalar(out, &indent, cff_name, csl.get(csl_name));
    }
    if let Some(code) = csl
        .get("language")
        .and_then(Value::as_str)
        .and_then(|s| s.trim().split(['-', '_']).next())
        && matches!(code.len(), 2 | 3)
        && code.bytes().all(|b| b.is_ascii_alphabetic())
    {
        let _ = writeln!(out, "{indent}languages: [{}]", quoted(&code.to_ascii_lowercase()));
    }
    if let Some(doi) = fields.doi() {
        scalar(out, &indent, "doi", Some(&Value::String(doi.identifier().to_owned())));
    }
    if let Some(page) = csl.get("page").and_then(Value::as_str) {
        match page.split_once(['-', '–', '—']) {
            Some((start, end)) => {
                scalar(out, &indent, "start", Some(&Value::String(start.trim().to_owned())));
                scalar(out, &indent, "end", Some(&Value::String(end.trim().to_owned())));
            }
            None => scalar(out, &indent, "start", Some(&Value::String(page.trim().to_owned()))),
        }
    }
    if let Some(publisher) = csl.get("publisher").and_then(Value::as_str) {
        let _ = writeln!(out, "{indent}publisher:");
        scalar(
            out,
            &format!("{indent}  "),
            "name",
            Some(&Value::String(publisher.to_owned())),
        );
    }
    let year = csl.get("issued").and_then(|date| {
        // An ISO date that was kept as written: `2020-05-04`, `2019/2021`.
        let raw = || date.get("raw")?.as_str()?.split(['-', '/']).next().map(str::to_owned);
        let written = || raw()?.trim().parse().ok();
        crate::summary::issued_year(Some(date)).or_else(written)
    });
    if let Some(year @ 1..=9999) = year {
        let _ = writeln!(out, "{indent}year: {year}");
    }
    if let Some(&[year, month, day]) = date_parts(csl.get("issued")).as_deref() {
        let _ = writeln!(out, "{indent}date-published: \"{year:04}-{month:02}-{day:02}\"");
    }
    if let Some(&[year, month, day]) = date_parts(csl.get("accessed")).as_deref() {
        let _ = writeln!(out, "{indent}date-accessed: \"{year:04}-{month:02}-{day:02}\"");
    }
    Ok(())
}

fn authors(fields: &CitableFields) -> &[ExportName] {
    match fields.names("author") {
        [] => fields.names("editor"),
        authors => authors,
    }
}

fn people(out: &mut String, indent: &str, key: &str, names: &[ExportName]) -> Result<(), CitationError> {
    if names.is_empty() {
        return if key == "authors" {
            Err(CitationError::MissingDetails)
        } else {
            Ok(())
        };
    }
    let _ = writeln!(out, "{indent}{key}:");
    let item = format!("{indent}  - ");
    let rest = format!("{indent}    ");
    for name in names {
        let mut lead = item.as_str();
        let mut entry = |key: &str, value: Option<&str>| {
            if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
                let _ = writeln!(out, "{lead}{key}: {}", quoted(value));
                lead = rest.as_str();
            }
        };
        if let Some(literal) = &name.literal {
            entry("name", Some(literal));
            continue;
        }
        let particles: Vec<_> = [&name.dropping, &name.non_dropping]
            .into_iter()
            .flatten()
            .map(|particle| particle.trim())
            .filter(|particle| !particle.is_empty())
            .collect();
        entry("family-names", name.family.as_deref());
        entry("given-names", name.given.as_deref());
        entry("name-particle", Some(&particles.join(" ")));
        entry("name-suffix", name.suffix.as_deref());
    }
    Ok(())
}

fn scalar(out: &mut String, indent: &str, key: &str, value: Option<&Value>) {
    let text = match value {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        _ => return,
    };
    if !text.is_empty() {
        let _ = writeln!(out, "{indent}{key}: {}", quoted(&text));
    }
}

fn quoted(text: &str) -> String {
    // Line breaks and other controls become spaces; a JSON string is a YAML
    // double-quoted scalar.
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".into())
}

fn date_parts(value: Option<&Value>) -> Option<Vec<i64>> {
    let [parts] = value?.get("date-parts")?.as_array()?.as_slice() else {
        return None;
    };
    let parts: Vec<i64> = parts.as_array()?.iter().map(Value::as_i64).collect::<Option<_>>()?;
    let valid = parts.first().is_some_and(|year| (1..=9999).contains(year))
        && parts.get(1).is_none_or(|month| (1..=12).contains(month))
        && parts.get(2).is_none_or(|day| (1..=31).contains(day));
    (valid && !parts.is_empty() && parts.len() <= 3).then_some(parts)
}

fn cff_type(csl: &Map<String, Value>) -> Option<&'static str> {
    Some(match csl.get("type")?.as_str()? {
        "article-journal" => "article",
        "article-magazine" => "magazine-article",
        "article-newspaper" => "newspaper-article",
        "book" => "book",
        "paper-conference" => "conference-paper",
        "dataset" => "dataset",
        "software" => "software",
        "report" => "report",
        "thesis" => "thesis",
        "webpage" | "post-weblog" => "website",
        "manuscript" => "unpublished",
        "patent" => "patent",
        "standard" => "standard",
        "motion_picture" | "broadcast" => "video",
        "map" => "map",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(value: Value) -> CitableFields {
        let Value::Object(map) = value else { unreachable!() };
        CitableFields::new(map)
    }

    #[test]
    fn cff_requires_titles_and_lists_language_codes() {
        assert!(!writable(&fields(json!({"author":[{"family":"Vale"}]}))));
        for title in ["Two lamps", "海", "<i>Vale</i>", r#"<span class="nocase">X</span>"#] {
            for (language, code) in [("en-US", "en"), ("fra", "fra"), ("zh-Hans", "zh")] {
                let record = fields(json!({"title":title,"author":[{"family":"Vale"}],"language":language}));
                let text = document(&[record]).unwrap();
                assert!(text.contains(&format!("languages: [\"{code}\"]")), "{text}");
            }
        }
        for title in [Value::Null, json!("  ")] {
            let record = fields(json!({"title":title,"author":[{"family":"Vale"}]}));
            assert!(!writable(&record));
            assert!(document(&[record]).is_err());
        }
    }

    #[test]
    fn a_name_keeps_its_particle_and_a_range_or_season_its_first_year() {
        for (issued, year) in [
            (json!({"date-parts": [[2019], [2021]]}), "2019"),
            (json!({"date-parts": [[2020, 21]]}), "2020"),
            (json!({"raw": "2020-05-04"}), "2020"),
        ] {
            let text = document(&[fields(json!({
                "type": "book",
                "title": "Invented tides",
                "author": [
                    {"family": "Berg", "given": "Ada", "non-dropping-particle": "van der"},
                    {"family": "Beethoven", "given": "Ludwig", "dropping-particle": "van"}
                ],
                "issued": issued
            }))])
            .unwrap();
            assert!(text.contains(&format!("\n  year: {year}\n")), "{text}");
            assert!(!text.contains("date-published"), "{text}");
            assert!(text.contains(
                "  - family-names: \"Berg\"\n    given-names: \"Ada\"\n    name-particle: \"van der\"\n  - family-names: \"Beethoven\"\n    given-names: \"Ludwig\"\n    name-particle: \"van\"\n"
            ), "{text}");
        }
    }

    #[test]
    fn a_reference_is_the_work_and_its_preferred_citation_and_others_are_references() {
        let first = fields(json!({
            "type": "article-journal",
            "title": "Invented tides: a \"study\"",
            "author": [{"family": "Doe", "given": "Jane"}, {"literal": "Example Collective"}],
            "container-title": "Journal of Invented Studies",
            "volume": "12",
            "page": "101-118",
            "DOI": "10.5555/invented.1",
            "issued": {"date-parts": [[2026, 3, 14]]}
        }));
        let second = fields(
            json!({"type": "book", "title": "A book of seasons", "editor": [{"family": "Roe", "given": "Rafael"}], "issued": {"date-parts": [[2025]]}}),
        );
        let text = document(&[first, second]).unwrap();
        assert_eq!(
            text,
            "cff-version: 1.2.0\n\
             message: \"If you use this work, please cite it as below.\"\n\
             title: \"Invented tides: a \\\"study\\\"\"\n\
             authors:\n  - family-names: \"Doe\"\n    given-names: \"Jane\"\n  - name: \"Example Collective\"\n\
             doi: \"10.5555/invented.1\"\n\
             preferred-citation:\n  type: article\n  title: \"Invented tides: a \\\"study\\\"\"\n\
             \x20 authors:\n    - family-names: \"Doe\"\n      given-names: \"Jane\"\n    - name: \"Example Collective\"\n\
             \x20 journal: \"Journal of Invented Studies\"\n  volume: \"12\"\n  doi: \"10.5555/invented.1\"\n\
             \x20 start: \"101\"\n  end: \"118\"\n  year: 2026\n  date-published: \"2026-03-14\"\n\
             references:\n  - type: book\n    title: \"A book of seasons\"\n\
             \x20   authors:\n      - family-names: \"Roe\"\n        given-names: \"Rafael\"\n    year: 2025\n"
        );
        assert_eq!(
            document(&[fields(json!({"type": "book", "title": "Nobody"}))]),
            Err(CitationError::MissingDetails)
        );
    }
}

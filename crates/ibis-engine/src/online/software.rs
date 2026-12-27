//! Citing software: a `CITATION.cff` file, or a PyPI, CRAN, npm, GitHub or
//! Zenodo record. Each source becomes one CSL item of type `software` (or
//! `dataset`, when a CFF file or a Zenodo record says so). The readers of what a
//! registry answers are pure functions of its text, so they are tested without
//! a network. Only the package name or repository goes to the registry it names,
//! and only through the online actions' transport; a local CFF file is read
//! without any request.
use super::{Access, CATALOGUES};
use super::{Http, Value, input, json, normalize_record, not_found, service};
use ibis_core::contract::EngineError;
use std::path::Path;
use url::Url;
use yaml_rust2::{Yaml, YamlLoader};

const MAX_TEXT: u64 = 1024 * 1024;
const MAX_NAME: usize = 214;

pub(super) struct Package {
    pub name: String,
    pub hosts: &'static [&'static str],
    pub read: fn(&Http, &str) -> Result<Value, EngineError>,
}

/// The package a text names. A text never names a file, so nothing a document or an AI app sends opens one.
pub(super) fn parse(text: &str) -> Option<Package> {
    let text = text.trim();
    if text.is_empty() || text.len() > 512 {
        return None;
    }
    for source in CATALOGUES {
        if let Access::Software { parse, read } = source.access
            && let Some(name) = parse(text)
        {
            return Some(Package {
                name,
                hosts: source.hosts,
                read,
            });
        }
    }
    None
}

pub(super) fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())?
        .eq_ignore_ascii_case(prefix)
        .then(|| text[prefix.len()..].trim())
}

pub(super) fn package(text: &str, prefix: &str) -> Option<String> {
    let name = after(text, prefix)?;
    name_ok(name).then(|| name.to_owned())
}

pub(super) fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub(super) fn endpoint(http: &Http, base: &str, segments: &[&str]) -> Result<Url, EngineError> {
    let mut url = http.endpoint(base)?;
    url.path_segments_mut()
        .map_err(|_| service())?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

pub(super) fn cff_file(path: &Path) -> Result<Value, EngineError> {
    let file = std::fs::File::open(path).map_err(|_| not_found())?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_TEXT + 1), &mut text).map_err(|_| input())?;
    if text.len() as u64 > MAX_TEXT {
        return Err(input());
    }
    // Never the path: it can name a private folder.
    normalize_record(cff_record(&text)?, "cff:CITATION.cff")
}

pub(super) fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// One person: `Family, Given`, or exactly two words as `Given Family`;
/// anything else is kept as written so no part is guessed.
pub(crate) fn person(name: &str) -> Option<Value> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if let Some((family, given)) = name.split_once(',') {
        let (family, given) = (family.trim(), given.trim());
        if !family.is_empty() && !given.is_empty() && !given.contains(',') {
            return Some(json!({"family": family, "given": given}));
        }
    } else if let Some((given, family)) = name.split_once(' ')
        && !family.contains(' ')
    {
        return Some(json!({"family": family, "given": given}));
    }
    Some(json!({"literal": name}))
}

/// `2026-03-04...` as CSL date parts; the part after the date is ignored.
pub(super) fn issued(text: &str) -> Option<Value> {
    let mut parts = Vec::new();
    for (at, part) in text.trim().get(..10.min(text.trim().len()))?.split('-').enumerate() {
        let number: u16 = part.parse().ok()?;
        let valid = match at {
            0 => part.len() == 4,
            1 => (1..=12).contains(&number),
            _ => (1..=31).contains(&number),
        };
        if !valid {
            break;
        }
        parts.push(number);
    }
    (!parts.is_empty()).then(|| json!({"date-parts": [parts]}))
}

pub(super) fn software(title: &str) -> Value {
    json!({"type": "software", "title": title})
}

pub(super) fn put(record: &mut Value, field: &str, text: Option<String>) {
    if let Some(text) = text {
        record[field] = json!(text);
    }
}

pub(super) fn doi_in(urls: impl Iterator<Item = String>) -> Option<String> {
    urls.filter_map(|url| ibis_core::identifier::dois_in(&url).into_iter().next())
        .next()
}

// --- CITATION.cff -----------------------------------------------------------

fn scalar(yaml: &Yaml) -> Option<String> {
    match yaml {
        Yaml::String(text) | Yaml::Real(text) => Some(text.trim().to_owned()),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

fn cff_person(entry: &Yaml) -> Option<Value> {
    let get = |key: &str| scalar(&entry[key]);
    if let Some(family) = get("family-names") {
        let mut author = json!({"family": family});
        put(&mut author, "given", get("given-names"));
        put(&mut author, "non-dropping-particle", get("name-particle"));
        put(&mut author, "suffix", get("name-suffix"));
        return Some(author);
    }
    get("given-names")
        .or_else(|| get("name"))
        .map(|name| json!({"literal": name}))
}

/// A CSL item from the text of a `CITATION.cff`. The file's own top-level
/// reference is the software; a `preferred-citation` is left to the file's reader.
pub(super) fn cff_record(text: &str) -> Result<Value, EngineError> {
    let documents = YamlLoader::load_from_str(text).map_err(|_| input())?;
    let cff = documents.first().ok_or_else(input)?;
    let title = scalar(&cff["title"]).ok_or_else(input)?;
    let mut record = software(&title);
    if scalar(&cff["type"]).as_deref() == Some("dataset") {
        record["type"] = json!("dataset");
    }
    put(&mut record, "version", scalar(&cff["version"]));
    put(&mut record, "abstract", scalar(&cff["abstract"]));
    let doi = scalar(&cff["doi"])
        .and_then(|doi| ibis_core::identifier::public_doi(&doi))
        .or_else(|| {
            cff["identifiers"].as_vec().into_iter().flatten().find_map(|entry| {
                (scalar(&entry["type"]).as_deref() == Some("doi"))
                    .then(|| scalar(&entry["value"]).and_then(|doi| ibis_core::identifier::public_doi(&doi)))
                    .flatten()
            })
        });
    put(&mut record, "DOI", doi);
    put(
        &mut record,
        "URL",
        scalar(&cff["url"]).or_else(|| scalar(&cff["repository-code"])),
    );
    let license = match &cff["license"] {
        Yaml::Array(items) => items.first().and_then(scalar),
        other => scalar(other),
    };
    put(&mut record, "license", license);
    let authors: Vec<Value> = cff["authors"]
        .as_vec()
        .into_iter()
        .flatten()
        .filter_map(cff_person)
        .collect();
    if !authors.is_empty() {
        record["author"] = json!(authors);
    }
    if let Some(date) = scalar(&cff["date-released"]).as_deref().and_then(issued) {
        record["issued"] = date;
    }
    Ok(record)
}

#[cfg(test)]
#[path = "software_tests.rs"]
mod tests;

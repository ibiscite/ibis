//! Read a Netscape bookmark export through the source adapter protocol.
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use ibis_core::citable::PublicUrl;
use ibis_core::contract::adapter::{AdapterRead, AdapterRefusal};
use ibis_core::contract::{Fingerprint, utc_minute};
use ibis_core::model::strip_markup;
use serde_json::json;

pub fn serve(input: impl Read, output: impl Write) -> u8 {
    crate::adapter::serve(input, output, |library| {
        let path = Path::new(library.ok_or(AdapterRefusal::LibraryNeeded)?);
        let text = crate::file::read_library_file_sync(path, &|| {}).map_err(|error| match error {
            crate::SourceError::Missing => AdapterRefusal::LibraryNotFound,
            _ => AdapterRefusal::Unreadable,
        })?;
        let path = crate::real_path(path).map_err(|_| AdapterRefusal::LibraryNotFound)?;
        let scope = Fingerprint::of_bytes(&[b"bookmarks\0", path.as_os_str().as_encoded_bytes()].concat());
        read(&text, scope)
    })
}

fn read(text: &str, scope: Fingerprint) -> Result<AdapterRead, AdapterRefusal> {
    let mut text = text.trim_start_matches('\u{feff}').trim_start();
    let declaration = "<!doctype netscape-bookmark-file-1";
    if !text
        .get(..declaration.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(declaration))
    {
        return Err(AdapterRefusal::Unreadable);
    }
    let mut occurrences = BTreeMap::new();
    let mut records = Vec::new();
    let mut bytes = 0;
    let mut folders: Vec<Option<String>> = Vec::new();
    let mut folder = None;
    while let Some((body, attrs, following)) = tag(text) {
        text = following;
        if body.eq_ignore_ascii_case("dl") {
            if folders.len() >= 128 {
                return Err(AdapterRefusal::Unreadable);
            }
            folders.push(folder.take());
        } else if body.eq_ignore_ascii_case("/dl") {
            folders.pop();
        } else if body.eq_ignore_ascii_case("h3") {
            let title = text.split('<').next().unwrap_or_default();
            folder = Some(strip_markup(title).trim().to_owned());
        } else if body.eq_ignore_ascii_case("a") {
            let Some(url) = attribute(attrs, "href").map(strip_markup).filter(|url| {
                url.split_once("://").is_some_and(|(scheme, _)| {
                    scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
                }) && PublicUrl::new(url).is_some()
            }) else {
                continue;
            };
            let date = attribute(attrs, "add_date").and_then(added);
            let title = text.split('<').next().unwrap_or_default();
            if title.len() > 64 * 1024 {
                return Err(AdapterRefusal::Unreadable);
            }
            let mut record = json!({"type": "webpage", "title": title.trim(), "URL": url});
            if let Some(date) = date {
                record["date-added"] = json!(date);
            }
            let path = folders
                .iter()
                .filter_map(Option::as_deref)
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>();
            if !path.is_empty() {
                record["keyword"] = json!(path.join(" / "));
            }
            // Exports have no bookmark ids. Derive them from the record, giving
            // repeated identical bookmarks a separate occurrence.
            let id = Fingerprint::of_bytes(record.to_string().as_bytes());
            let occurrence = occurrences.entry(id.as_str().to_owned()).or_insert(0);
            record["id"] = json!(format!("{}-{occurrence}", id.as_str()));
            bytes += record.to_string().len() + 1;
            if records.len() >= crate::MAX_LIBRARY_RECORDS || bytes as u64 >= crate::MAX_LIBRARY_BYTES - 1024 {
                return Err(AdapterRefusal::Unreadable);
            }
            *occurrence += 1;
            records.push(record);
        }
    }
    records.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
    let revision = Fingerprint::of_bytes(&serde_json::to_vec(&records).map_err(|_| AdapterRefusal::Unreadable)?);
    Ok(AdapterRead {
        scope: scope.as_str().into(),
        revision: revision.as_str().into(),
        keys: false,
        records,
        skipped: vec![],
    })
}

/// Netscape exports omit several HTML closing tags. Read tags independently,
/// honoring quotes in attributes and skipping comments with embedded tags.
fn tag(mut text: &str) -> Option<(&str, &str, &str)> {
    loop {
        let (_, tail) = text.split_once('<')?;
        if let Some(comment) = tail.strip_prefix("!--") {
            text = comment.split_once("-->")?.1;
            continue;
        }
        let mut quote = None;
        for (end, ch) in tail.char_indices() {
            match (quote, ch) {
                (Some(open), ch) if open == ch => quote = None,
                (None, '\'' | '"') => quote = Some(ch),
                (None, '>') => {
                    let body = tail[..end].trim();
                    let split = body.find(char::is_whitespace).unwrap_or(body.len());
                    return Some((&body[..split], &body[split..], &tail[end + 1..]));
                }
                _ => {}
            }
        }
        return None;
    }
}

fn attribute<'a>(mut attrs: &'a str, name: &str) -> Option<&'a str> {
    loop {
        attrs = attrs.trim_start();
        if attrs.is_empty() {
            return None;
        }
        let end = attrs
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(attrs.len());
        let key = &attrs[..end];
        attrs = attrs[end..].trim_start();
        let Some(value) = attrs.strip_prefix('=') else { continue };
        let value = value.trim_start();
        let (value, rest) = if let Some(quote @ ('"' | '\'')) = value.chars().next() {
            value[1..].split_once(quote)?
        } else {
            let end = value.find(char::is_whitespace).unwrap_or(value.len());
            value.split_at(end)
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value);
        }
        attrs = rest;
    }
}

fn added(value: &str) -> Option<String> {
    let seconds = value.parse::<u64>().ok()?;
    let minute = utc_minute(seconds.checked_mul(1000)?);
    let time = minute.strip_suffix('Z')?;
    (time.len() == 16).then(|| format!("{time}:{:02}Z", seconds % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_keeps_nested_folders_and_dates_without_creating_keys() {
        let input = include_str!("../../../fixtures/bookmarks/invented.html");
        let scope = Fingerprint::of_bytes(b"invented bookmarks");
        let data = read(input, scope.clone()).unwrap();
        assert!(!data.keys);
        assert_eq!(data.records.len(), 2);
        let atlas = data
            .records
            .iter()
            .find(|record| record["keyword"] == "Fieldwork / Observatories")
            .unwrap();
        assert_eq!(atlas["title"], "Aurora &amp; Cloud Atlas");
        assert_eq!(atlas["URL"], "https://example.org/aurora?view=map&zone=north");
        assert_eq!(atlas["date-added"], "2026-01-01T00:00:07Z");
        assert_eq!(data, read(input, scope).unwrap());
    }
}

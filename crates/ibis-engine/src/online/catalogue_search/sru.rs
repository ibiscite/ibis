//! The three SRU profiles all offer unqualified Dublin Core. Fields can repeat
//! out of order, including identifiers on either side of the title in BnF.
use super::{EngineError, Records, Value, date, json, public_doi, service};
use ibis_core::{citable::PublicUrl, identifier::isbn13};
use quick_xml::{
    events::Event,
    name::{Namespace, ResolveResult::Bound},
    reader::NsReader,
};
use std::collections::{BTreeMap, BTreeSet};

const SRU: &str = "http://www.loc.gov/zing/srw/";
const DC: &str = "http://purl.org/dc/elements/1.1/";

enum Node {
    Response,
    Count,
    Records,
    Record,
    Data,
    Dc,
    Field(String),
    Other,
}

type Fields = BTreeMap<String, Vec<String>>;

pub(super) fn read(body: &[u8], limit: usize, catalogue_host: &str) -> Result<(u64, Records), EngineError> {
    use Node::*;
    let mut xml = NsReader::from_str(std::str::from_utf8(body).map_err(|_| service())?);
    xml.config_mut().expand_empty_elements = true;
    let mut stack = Vec::new();
    let mut value = String::new();
    let mut fields = Fields::new();
    let mut started = false;
    let mut count = None;
    let mut rows = Vec::new();
    let mut returned = 0;
    loop {
        let (ns, event) = xml.read_resolved_event().map_err(|_| service())?;
        match event {
            Event::Start(e) => {
                value.clear();
                let node = match (stack.last(), ns, e.local_name().as_ref()) {
                    (None, Bound(Namespace(SRU)), "searchRetrieveResponse") if !started => {
                        started = true;
                        Response
                    }
                    (None, _, _) | (Some(Response), _, "diagnostics") => return Err(service()),
                    (Some(Response), Bound(Namespace(SRU)), "numberOfRecords") => Count,
                    (Some(Response), Bound(Namespace(SRU)), "records") => Records,
                    (Some(Records), Bound(Namespace(SRU)), "record") => Record,
                    (Some(Record), Bound(Namespace(SRU)), "recordIdentifier") => Field("recordIdentifier".into()),
                    (Some(Record), Bound(Namespace(SRU)), "recordData") => Data,
                    (Some(Data), _, "dc" | "record") => Dc,
                    (Some(Dc), Bound(Namespace(DC)), "identifier")
                        if e.try_get_attribute("xsi:type")
                            .map_err(|_| service())?
                            .is_some_and(|a| a.value == "dnb:IDN") =>
                    {
                        Field("dnb:IDN".into())
                    }
                    (Some(Dc), Bound(Namespace(DC)), key) => Field(key.into()),
                    (Some(Count | Field(_)), _, _) => return Err(service()),
                    _ => Other,
                };
                if stack.len() >= 32 {
                    return Err(service());
                }
                stack.push(node);
            }
            Event::Text(t) if stack.is_empty() && !t.trim().is_empty() => return Err(service()),
            Event::Text(t) => value.push_str(&t),
            Event::CData(t) => value.push_str(&t),
            Event::GeneralRef(r) => {
                if let Some(c) = r.resolve_char_ref().map_err(|_| service())? {
                    value.push(c);
                } else {
                    value.push_str(quick_xml::escape::resolve_xml_entity(&r).ok_or_else(service)?);
                }
            }
            Event::End(_) => match stack.pop().ok_or_else(service)? {
                Count if count.is_some() => return Err(service()),
                Count => count = Some(value.trim().parse::<u64>().map_err(|_| service())?),
                Field(key) if !value.trim().is_empty() => {
                    // Keep the IDN in its original place for selection. Its check digit can also pass as an ISBN-10.
                    if key == "dnb:IDN" {
                        fields.entry("identifier".into()).or_default().push(value.trim().into());
                    }
                    fields.entry(key).or_default().push(value.trim().into());
                }
                Record => {
                    returned += 1;
                    if returned <= limit
                        && let Some(row) = record(&fields, catalogue_host)
                    {
                        rows.push(row);
                    }
                    fields.clear();
                }
                _ => {}
            },
            Event::DocType(_) => return Err(service()),
            Event::Eof => break,
            _ => {}
        }
    }
    let count = count.ok_or_else(service)?;
    if !stack.is_empty() || count < returned as u64 {
        return Err(service());
    }
    Ok((count, rows))
}

fn record(fields: &Fields, catalogue_host: &str) -> Option<(String, Value)> {
    let first = |key: &str| fields.get(key)?.first().map(String::as_str);
    let ids = fields.get("identifier").map_or(&[][..], Vec::as_slice);
    let url = ids
        .iter()
        .find(|s| (s.starts_with("https://") || s.starts_with("http://")) && PublicUrl::new(s).is_some());
    // Alma puts its own MMS identifier alongside identifiers of editions.
    let key = first("recordIdentifier")
        .or_else(|| ids.iter().find(|s| s.starts_with("alma:")).map(String::as_str))
        .or_else(|| url.map(String::as_str))
        .or_else(|| first("identifier"))?;
    let local: BTreeSet<_> = fields.get("dnb:IDN").into_iter().flatten().collect();
    let mut isbns = ids
        .iter()
        .filter(|id| !local.contains(id))
        .filter_map(|s| edition_isbn(s))
        .peekable();
    let kind = work_type(fields, isbns.peek().is_some());
    let isbn = unique(isbns);
    let mut item = json!({"type":kind});
    for field in ["creator", "contributor"] {
        for name in fields.get(field).into_iter().flatten() {
            if let Some((role, name)) = credit(name, field == "creator") {
                if let Some(names) = item[role].as_array_mut() {
                    names.push(name);
                } else {
                    item[role] = json!([name]);
                }
            }
        }
    }
    item["title"] = json!(title(first("title")?, &item));
    if let Some(issued) = unique(fields.get("date").into_iter().flatten().filter_map(|v| issued(v))) {
        item["issued"] = issued;
    }
    for (key, value) in [
        ("publisher", first("publisher")),
        ("language", first("language")),
        ("ISBN", isbn.as_deref()),
    ] {
        if let Some(text) = value {
            item[key] = json!(text);
        }
    }
    // Catalogue links identify the result. They are not links to the work.
    if kind != "book"
        && let Some(url) = url
        && let Ok(parsed) = url::Url::parse(url)
        && let Some(host) = parsed.host_str().map(|host| host.trim_end_matches('.'))
        && host != catalogue_host
        && !matches!(
            host,
            "catalogue.bnf.fr" | "d-nb.info" | "portal.dnb.de" | "swisscovery.slsp.ch"
        )
    {
        item["URL"] = json!(url);
    }
    if let Some(doi) = ids.iter().find_map(|s| public_doi(s)) {
        item["DOI"] = json!(doi);
    }
    Some((key.into(), item))
}

fn unique<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

/// Keep binding and price notes out of the checksum. Never search arbitrary prose for a number.
fn edition_isbn(value: &str) -> Option<String> {
    let value = ["ISBN-13", "ISBN-10", "ISBN"]
        .into_iter()
        .find_map(|prefix| value.strip_prefix(prefix))
        .map_or(value, |s| s.trim_start_matches([' ', ':']));
    let end = value
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, 'x' | 'X' | '-' | ' '))
        .unwrap_or(value.len());
    let (number, note) = value.split_at(end);
    if !note.is_empty() && !number.ends_with(' ') && !note.starts_with(['(', '[', ':', ';']) {
        return None;
    }
    isbn13(number)
}

fn issued(value: &str) -> Option<Value> {
    let value = value
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(value);
    let value = value
        .strip_prefix("cop. ")
        .or_else(|| value.strip_prefix('©'))
        .unwrap_or(value)
        .trim();
    if value.contains(char::is_whitespace) {
        return None;
    }
    date(value)
}

fn work_type(fields: &Fields, isbn: bool) -> &'static str {
    let mut printed = false;
    let mut kind = None;
    for value in fields.get("type").into_iter().flatten() {
        let explicit = match value.to_lowercase().as_str() {
            "book" | "books" | "buch" | "livre" | "monograph" | "monographie" => "book",
            "dataset" => "dataset",
            "map" | "carte" | "karte" => "map",
            "periodical" | "périodique" | "serial" => return "document",
            "printed text" | "texte imprimé" => {
                printed = true;
                continue;
            }
            _ => continue,
        };
        if kind.replace(explicit).is_some_and(|previous| previous != explicit) {
            return "document";
        }
    }
    if let Some(kind) = kind {
        return kind;
    }
    // BnF's printed text also includes periodicals. A single volume is stronger evidence.
    let volume = fields
        .get("format")
        .into_iter()
        .flatten()
        .any(|s| s.starts_with("1 vol."));
    if isbn || printed && volume { "book" } else { "document" }
}

fn role(label: &str) -> Option<&'static str> {
    match label.trim_end_matches('.').to_lowercase().as_str() {
        "verfasser" | "verfasserin" | "auteur du texte" | "author" => Some("author"),
        "herausgeber" | "herausgeberin" | "éditeur scientifique" | "editor" => Some("editor"),
        "übersetzer" | "übersetzerin" | "traducteur" | "translator" => Some("translator"),
        "illustrator" | "illustrateur" => Some("illustrator"),
        _ => None,
    }
}

/// Contributors need an explicit role. Dates in authority headings identify people, not their given names.
fn credit(value: &str, creator: bool) -> Option<(&'static str, Value)> {
    let (name, role) = if let Some((name, label)) = value.strip_suffix(']').and_then(|s| s.rsplit_once(" [")) {
        (name, role(label)?)
    } else if let Some((name, role)) = [". ", ", "].into_iter().find_map(|sep| {
        let (name, label) = value.rsplit_once(sep)?;
        role(label).map(|role| (name, role))
    }) {
        (name, role)
    } else if creator {
        // A qualified BnF heading may carry a role we cannot cite. Do not
        // append it to a given name. Preserve initials such as "J. Paul".
        if let Some((_, given)) = value.split_once(", ")
            && let Some((before, _)) = given.rsplit_once(". ")
            && before.split_whitespace().next_back()?.chars().count() > 1
        {
            return None;
        }
        (value, "author")
    } else {
        return None;
    };
    let name = name.trim_end_matches(',').trim_end();
    let heading = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .or_else(|| name.rsplit_once(", "));
    let mut clean = name;
    if let Some((person, dates)) = heading
        && let Some((from, to)) = dates.split_once(['-', '–'])
    {
        let year = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_digit() || c == '.');
        let to = to.strip_suffix('.').filter(|s| s.len() == 4).unwrap_or(to);
        if year(from) && (to.is_empty() || year(to)) {
            clean = person;
        }
    }
    if clean.is_empty() || clean.contains(['[', ']', '(', ')']) || clean.matches(',').count() > 1 {
        return None;
    }
    // These catalogues invert personal headings. An undivided heading
    // can be an institution, so do not invent a family name.
    let author = if clean.contains(',') {
        super::super::person(clean)
    } else {
        json!({"literal": clean})
    };
    Some((role, author))
}

/// A slash can be part of the title. Only remove a byline confirmed by a credit.
fn title<'a>(value: &'a str, item: &Value) -> &'a str {
    let Some((title, byline)) = value.rsplit_once(" / ") else {
        return value;
    };
    let byline = format!(" {} ", ibis_core::search::normalize(byline));
    for role in ["author", "editor"] {
        for name in item[role].as_array().into_iter().flatten() {
            let Some(family) = name["family"].as_str().or_else(|| name["literal"].as_str()) else {
                continue;
            };
            let given = name["given"].as_str().unwrap_or_default();
            let credit = ibis_core::search::normalize(&format!("{given} {family}"));
            if !title.trim().is_empty() && !credit.is_empty() && byline.contains(&format!(" {credit} ")) {
                return title.trim();
            }
        }
    }
    value
}

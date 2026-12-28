//! The three SRU profiles all offer unqualified Dublin Core. Fields can repeat
//! out of order, including identifiers on either side of the title in BnF.
use super::{EngineError, Records, Value, date, json, public_doi, service};
use ibis_core::{citable::PublicUrl, identifier::isbn13};
use quick_xml::{
    events::Event,
    name::{Namespace, ResolveResult::Bound},
    reader::NsReader,
};
use std::collections::BTreeMap;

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

pub(super) fn read(body: &[u8], limit: usize) -> Result<(u64, Records), EngineError> {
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
                Field(key) if !value.trim().is_empty() => fields.entry(key).or_default().push(value.trim().into()),
                Record => {
                    returned += 1;
                    if returned <= limit
                        && let Some(row) = record(&fields)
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

fn record(fields: &Fields) -> Option<(String, Value)> {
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
    let isbn = ids
        .iter()
        .find_map(|s| isbn13(s.trim_start_matches("ISBN").trim_start_matches([' ', ':'])));
    let kind = match first("type").unwrap_or_default().to_ascii_lowercase().as_str() {
        "book" | "monograph" => "book",
        "dataset" => "dataset",
        "map" => "map",
        _ if isbn.is_some() => "book",
        _ => "document",
    };
    let mut item = json!({"type":kind, "title":first("title")?});
    if let Some(names) = fields.get("creator") {
        item["author"] = names.iter().map(|name| super::super::person(name)).collect();
    }
    if let Some(issued) = first("date").and_then(date) {
        item["issued"] = issued;
    }
    for (key, value) in [
        ("publisher", first("publisher")),
        ("language", first("language")),
        ("URL", url.map(String::as_str)),
        ("ISBN", isbn.as_deref()),
    ] {
        if let Some(text) = value {
            item[key] = json!(text);
        }
    }
    if let Some(doi) = ids.iter().find_map(|s| public_doi(s)) {
        item["DOI"] = json!(doi);
    }
    Some((key.into(), item))
}

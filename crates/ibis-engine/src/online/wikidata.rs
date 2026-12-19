//! Read the bibliographic claims of one explicitly requested Wikidata item.
use super::{Http, JSON, array, http, metadata, normalize_record, not_found};
use crate::Cancellation;
use ibis_core::citable::PublicUrl;
use ibis_core::contract::EngineError;
use jiff::civil::Date;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const ITEM: &str = "https://www.wikidata.org/wiki/";

pub(super) fn parse(text: &str) -> Option<String> {
    if let Some(id) = text.strip_prefix(['Q', 'q']).and_then(digits) {
        return Some(format!("Q{id}"));
    }
    if let Some((prefix, id)) = text.split_once(':')
        && prefix.eq_ignore_ascii_case("wikidata")
    {
        let id = digits(id.trim().strip_prefix(['Q', 'q'])?)?;
        return Some(format!("Q{id}"));
    }
    let url = http::link(text).ok()?;
    if !matches!(url.host_str(), Some("www.wikidata.org" | "wikidata.org")) || url.port().is_some() {
        return None;
    }
    let path = url.path();
    let id = path.strip_prefix("/entity/").or_else(|| path.strip_prefix("/wiki/"))?;
    let id = digits(id.strip_prefix(['Q', 'q'])?)?;
    Some(format!("Q{id}"))
}

fn digits(id: &str) -> Option<&str> {
    (!id.starts_with('0') && id.parse::<u64>().is_ok() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

pub(super) fn record(http: &Http, id: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let data = entities(http, id, "info|claims|labels")?;
    cancel.check()?;
    project(&data, |ids| {
        let reply = entities(http, ids, "labels");
        cancel.check()?;
        // The item is still citable if names from linked items are unavailable.
        Ok(reply.unwrap_or_default())
    })
}

fn entities(http: &Http, ids: &str, props: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://www.wikidata.org/w/api.php")?;
    endpoint.query_pairs_mut().extend_pairs([
        ("action", "wbgetentities"),
        ("props", props),
        ("format", "json"),
        ("ids", ids),
    ]);
    metadata(http, &endpoint, JSON)
}

fn project(data: &Value, read_labels: impl FnOnce(&str) -> Result<Value, EngineError>) -> Result<Value, EngineError> {
    // wbgetentities resolves redirects, so use the returned item's canonical QID.
    let item = data["entities"]
        .as_object()
        .filter(|entities| entities.len() == 1)
        .and_then(|entities| entities.values().next())
        .filter(|item| item["type"] == "item")
        .ok_or_else(not_found)?;
    let id = entity_id(item).ok_or_else(not_found)?;
    let claims = &item["claims"];
    let title = statements(claims, "P1476")
        .filter_map(|claim| {
            let title = value(&claim["mainsnak"]);
            Some((title["language"].as_str() == Some("en"), text(&title["text"])?))
        })
        .min_by_key(|(english, _)| !english)
        .map(|(_, title)| title)
        .or_else(|| label(item))
        .ok_or_else(not_found)?;
    let kind = statements(claims, "P31")
        .find_map(|claim| match value(&claim["mainsnak"])["id"].as_str()? {
            "Q13442814" | "Q18918145" => Some("article-journal"),
            "Q571" => Some("book"),
            "Q5707594" => Some("article-newspaper"),
            "Q1266946" => Some("thesis"),
            _ => None,
        })
        .unwrap_or("webpage");
    let mut record = json!({"title": title, "type": kind, "URL": format!("{ITEM}{id}")});
    for (property, field) in [
        ("P356", "DOI"),
        ("P698", "PMID"),
        ("P212", "ISBN"),
        ("P478", "volume"),
        ("P433", "issue"),
        ("P304", "page"),
    ] {
        if let Some(value) = values(claims, property).find_map(text) {
            record[field] = json!(value);
        }
    }
    if let Some(issued) = values(claims, "P577").find_map(date) {
        record["issued"] = issued;
    }

    let mut author_claims: Vec<_> = ["P50", "P2093"]
        .into_iter()
        .flat_map(|property| statements(claims, property))
        .collect();
    author_claims.sort_by_key(|claim| {
        snak_values(&claim["qualifiers"], "P1545")
            .find_map(|value| value.as_str()?.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    });
    let author_values = author_claims.into_iter().map(|claim| value(&claim["mainsnak"]));

    let related: Vec<_> = [("P1433", "container-title"), ("P123", "publisher")]
        .into_iter()
        .filter_map(|(prop, field)| Some((field, values(claims, prop).find_map(entity_id)?)))
        .collect();
    let ids: BTreeSet<_> = related
        .iter()
        .map(|(_, id)| *id)
        .chain(author_values.clone().filter_map(entity_id))
        .collect();
    let labels = if ids.is_empty() {
        Value::Null
    } else {
        read_labels(&ids.into_iter().take(50).collect::<Vec<_>>().join("|"))?
    };
    for (field, id) in related {
        if let Some(name) = label(&labels["entities"][id]) {
            record[field] = json!(name);
        }
    }
    let authors: Vec<_> = author_values
        .filter_map(|author| text(author).or_else(|| label(&labels["entities"][entity_id(author)?])))
        .map(|name| json!({"literal": name}))
        .collect();
    if !authors.is_empty() {
        record["author"] = json!(authors);
    }

    if let Some((claim, url)) = ["P953", "P2699", "P856"].into_iter().find_map(|property| {
        statements(claims, property).find_map(|claim| Some((claim, public_link(value(&claim["mainsnak"]))?)))
    }) {
        record["URL"] = json!(url);
        archive_metadata(&mut record, claim, url);
    }
    normalize_record(record, id)
}

fn archive_metadata(record: &mut Value, claim: &Value, url: &str) {
    let groups = || {
        let evidence = array(&claim["references"])
            .map(|reference| &reference["snaks"])
            .filter(|snaks| {
                snak_values(snaks, "P854")
                    .filter_map(public_link)
                    .any(|link| link == url)
            });
        std::iter::once(&claim["qualifiers"]).chain(evidence)
    };
    // Keep the archive's URL and capture date from the same set of snaks.
    let archived = groups().find_map(|snaks| {
        let url = snak_values(snaks, "P1065").find_map(public_link)?;
        Some((url, snak_values(snaks, "P2960").find_map(date)))
    });
    if let Some((url, archived)) = archived {
        record["archive-url"] = json!(url);
        if let Some(archived) = archived {
            record["archive-date"] = archived;
        }
    }
    if let Some(accessed) = groups().flat_map(|snaks| snak_values(snaks, "P813")).find_map(date) {
        record["accessed"] = accessed;
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty())
}

fn entity_id(value: &Value) -> Option<&str> {
    let id = value["id"].as_str()?;
    digits(id.strip_prefix('Q')?)?;
    Some(id)
}

fn label(item: &Value) -> Option<&str> {
    let labels = &item["labels"];
    text(&labels["en"]["value"])
        .or_else(|| text(&labels["mul"]["value"]))
        .or_else(|| labels.as_object()?.values().find_map(|label| text(&label["value"])))
}

fn statements<'a>(claims: &'a Value, property: &str) -> impl Iterator<Item = &'a Value> {
    let claims = &claims[property];
    let rank = if array(claims).any(|claim| claim["rank"] == "preferred") {
        "preferred"
    } else {
        "normal"
    };
    array(claims).filter(move |claim| claim["rank"] == rank)
}

fn values<'a>(claims: &'a Value, property: &str) -> impl Iterator<Item = &'a Value> {
    statements(claims, property).map(|claim| value(&claim["mainsnak"]))
}

fn snak_values<'a>(snaks: &'a Value, property: &str) -> impl Iterator<Item = &'a Value> {
    array(&snaks[property]).map(value)
}

fn value(snak: &Value) -> &Value {
    &snak["datavalue"]["value"]
}

fn public_link(value: &Value) -> Option<&str> {
    let text = text(value)?;
    http::link(text).ok()?;
    PublicUrl::new(text)?;
    Some(text)
}

fn date(value: &Value) -> Option<Value> {
    if value["calendarmodel"] != "http://www.wikidata.org/entity/Q1985727" {
        return None;
    }
    let precision = value["precision"].as_u64()?;
    if precision < 9 {
        return None;
    }
    let (day, _) = value["time"].as_str()?.strip_prefix('+')?.split_once('T')?;
    let mut parts = day.split('-');
    let year = parts.next()?.parse::<i16>().ok()?;
    let month = if precision >= 10 {
        parts.next()?.parse::<i8>().ok()?
    } else {
        1
    };
    let day = if precision >= 11 {
        parts.next()?.parse::<i8>().ok()?
    } else {
        1
    };
    Date::new(year, month, day).ok()?;
    let parts = [i64::from(year), i64::from(month), i64::from(day)];
    Some(json!({"date-parts": [&parts[..(precision.min(11) as usize - 8)]]}))
}

#[cfg(test)]
#[path = "tests/wikidata.rs"]
mod tests;

//! Parse reporter and legislative citations from their printed fields.
use super::{input, normalize_record};
use ibis_core::contract::{Csl, EngineError, Fingerprint};
use serde_json::{Value, json};

/// A recognized legal input stays local even when its citation is incomplete.
pub(crate) fn parse(text: &str) -> Option<Result<Value, EngineError>> {
    let parse = if text.contains(" v. ") {
        case
    } else if text.contains('§') || text.contains("Pub. L. No.") {
        statute
    } else if text.split(',').any(|part| bill_number(part.trim()).is_some()) {
        bill
    } else {
        return None;
    };
    let parsed = parse(text);
    // A case name or section sign can also be part of an article title.
    if parsed.is_none() && (text.contains(" v. ") || text.contains('§')) {
        let incomplete = text.rsplit_once(',').is_some_and(|(_, cite)| reporter(cite).is_some())
            || text.starts_with('§')
            || text.contains("U.S.C.")
            || text.contains("Pub. L. No.");
        if !incomplete || crate::service::verification::is_reference(text) {
            return None;
        }
    }
    let record = parsed.ok_or_else(input).and_then(|record| {
        let id = Fingerprint::of_bytes(text.as_bytes());
        normalize_record(record, id.as_str())
    });
    Some(record)
}

/// The printed identities of cases and legislation survive a save and reread.
pub(crate) fn identity(csl: &Csl) -> Option<String> {
    let kind = csl["type"].as_str()?;
    let fields: &[&str] = match kind {
        "legal_case" => &["container-title", "volume", "page"],
        "legislation" if !csl["number"].is_null() => &["number"],
        "legislation" => &["container-title", "volume", "section"],
        "bill" => &["number", "authority"],
        _ => return None,
    };
    let mut parts = vec![kind.to_owned()];
    for field in fields {
        let value = &csl[field];
        let text = match value {
            Value::String(text) if !text.trim().is_empty() => {
                text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
            }
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        parts.push(text);
    }
    if kind == "legislation" {
        parts.push(csl["issued"].pointer("/date-parts/0/0")?.as_i64()?.to_string());
    }
    serde_json::to_string(&parts).ok()
}

fn case(text: &str) -> Option<Value> {
    let (body, court, year) = parenthetical(text)?;
    let (title, citation) = body.rsplit_once(',')?;
    let (plaintiff, defendant) = title.split_once(" v. ")?;
    if plaintiff.trim().is_empty() || defendant.trim().is_empty() {
        return None;
    }
    let (volume, reporter, page) = reporter(citation)?;
    let mut record = json!({
        "type": "legal_case", "title": title.trim(), "container-title": reporter,
        "volume": volume, "page": page, "issued": {"date-parts": [[year]]},
    });
    if !court.is_empty() {
        record["authority"] = json!(court);
    }
    if let Some(circuit) = court.strip_suffix(" Cir.").and_then(|ordinal| {
        let number = ordinal.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
        number.parse::<u8>().ok().filter(|number| (1..=11).contains(number))
    }) {
        record["jurisdiction"] = json!(format!("us:c{circuit}"));
    } else if court == "D.C. Cir." {
        record["jurisdiction"] = json!("us:dc");
    } else if court == "Fed. Cir." || reporter.starts_with("F.") || matches!(reporter, "U.S." | "S. Ct.") {
        record["jurisdiction"] = json!("us");
    }
    Some(record)
}

fn statute(text: &str) -> Option<Value> {
    let (body, court, year) = parenthetical(text)?;
    if !court.is_empty() {
        return None;
    }
    if let Some((code, sections)) = body.split_once('§') {
        let sections = sections.trim_start_matches('§').trim();
        let (title, code) = code
            .rsplit_once(',')
            .map_or((None, code), |(title, code)| (Some(title), code));
        let (volume, code) = code.trim().split_once(char::is_whitespace)?;
        if !digits(volume)
            || !matches!(code.trim(), "U.S.C." | "U.S.C.A." | "U.S.C.S.")
            || !sections.starts_with(|ch: char| ch.is_ascii_digit())
            || !sections
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "-–(),. ".contains(ch))
        {
            return None;
        }
        return Some(json!({
            "type": "legislation", "title": title.map(str::trim),
            "container-title": code.trim(), "volume": volume, "section": sections,
            "jurisdiction": "us", "issued": {"date-parts": [[year]]},
        }));
    }
    let (title, law) = body.split_once(", Pub. L. No. ")?;
    let (number, citation) = law.split_once(',')?;
    let (volume, series, page) = reporter(citation)?;
    let (congress, serial) = number.split_once('-')?;
    (digits(congress) && digits(serial) && series == "Stat.").then(|| {
        json!({
            "type": "legislation", "title": title.trim(), "genre": "Pub. L.", "number": number,
            "container-title": series, "volume": volume, "page": page,
            "jurisdiction": "us", "issued": {"date-parts": [[year]]},
        })
    })
}

fn bill(text: &str) -> Option<Value> {
    let (body, trailing, year) = parenthetical(text)?;
    if !trailing.is_empty() {
        return None;
    }
    let (body, congress) = body.rsplit_once(',')?;
    let congress = congress.trim();
    let session = congress.strip_suffix(" Cong.")?;
    if !session.starts_with(|ch: char| ch.is_ascii_digit()) || !session.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return None;
    }
    let (title, number) = body
        .rsplit_once(',')
        .map_or((None, body), |(title, number)| (Some(title), number));
    let number = bill_number(number.trim())?;
    Some(json!({
        "type": "bill", "title": title.map(str::trim), "number": number,
        "authority": congress, "jurisdiction": "us", "issued": {"date-parts": [[year]]},
    }))
}

fn bill_number(text: &str) -> Option<&str> {
    let (house, number) = text.split_once(' ')?;
    (matches!(house, "H.R." | "S.") && digits(number)).then_some(text)
}

fn parenthetical(text: &str) -> Option<(&str, &str, u16)> {
    let (body, date) = text.trim_end_matches('.').strip_suffix(')')?.rsplit_once('(')?;
    let (label, year) = date
        .trim()
        .rsplit_once(char::is_whitespace)
        .unwrap_or(("", date.trim()));
    if year.len() != 4 || !digits(year) {
        return None;
    }
    Some((
        body.trim(),
        label.trim(),
        year.parse::<u16>().ok().filter(|year| *year > 0)?,
    ))
}

fn reporter(text: &str) -> Option<(&str, &str, &str)> {
    let (volume, rest) = text.trim().split_once(char::is_whitespace)?;
    let (reporter, page) = rest.trim().rsplit_once(char::is_whitespace)?;
    let reporter = reporter.trim();
    (digits(volume) && digits(page) && reporter.chars().any(char::is_alphabetic)).then_some((volume, reporter, page))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A Federal Register document number, independent of the page it appeared on.
pub(super) fn federal_register(http: &super::Http, number: &str) -> Result<Value, EngineError> {
    let (year, serial) = number.split_once('-').ok_or_else(input)?;
    if year.len() != 4 || serial.len() != 5 || !digits(year) || !digits(serial) {
        return Err(input());
    }
    let url = http.endpoint(&format!(
        "https://www.federalregister.gov/api/v1/documents/{number}.json"
    ))?;
    let document = super::metadata(http, &url, super::JSON)?;
    if document["document_number"] != number {
        return Err(super::not_found());
    }
    let issued = document["publication_date"]
        .as_str()
        .and_then(super::lookup_websites::date)
        .ok_or_else(super::service)?;
    normalize_record(
        json!({
            "type":"article-journal", "container-title":"Federal Register", "title":document["title"],
            "number":number, "volume":document["volume"].as_u64().map(|v|v.to_string()),
            "page":document["start_page"].as_u64().map(|v|v.to_string()), "issued":issued,
            "URL":format!("https://www.federalregister.gov/d/{number}")
        }),
        &format!("fr:{number}"),
    )
}

/// Volume, reporter and page alone, as in 347 U.S. 483 or 89 FR 6968: too
/// little to save a record from, and a phrase search finds unrelated works.
pub(super) fn is_bare(text: &str) -> bool {
    reported_case(text).is_some_and(|(_, name, _)| name.is_none())
        || reporter(text).is_some_and(|(_, series, _)| matches!(series, "FR" | "Fed. Reg."))
}

/// Only known reporter abbreviations can cross the network boundary. The
/// local import parser also accepts unfamiliar reporters and longer labels.
pub(crate) fn reported_case(text: &str) -> Option<(String, Option<&str>, Option<u16>)> {
    let (body, year) = parenthetical(text).map_or((text, None), |(body, _, year)| (body, Some(year)));
    let (name, citation) = match body.rsplit_once(',') {
        Some((name, cite)) if name.contains(" v. ") => (Some(name.trim()), cite),
        Some(_) => return None,
        None => (None, body),
    };
    let (volume, series, page) = reporter(citation)?;
    Some((reporter_id(volume, series, page)?, name, year))
}

fn reporter_id(volume: &str, series: &str, page: &str) -> Option<String> {
    if !digits(volume)
        || !digits(page)
        || volume.len() > 4
        || page.len() > 6
        || !matches!(
            series,
            "U.S."
                | "S. Ct."
                | "L. Ed."
                | "L. Ed. 2d"
                | "F."
                | "F.2d"
                | "F.3d"
                | "F.4th"
                | "F. Supp."
                | "F. Supp. 2d"
                | "F. Supp. 3d"
        )
    {
        return None;
    }
    Some(format!("{volume} {series} {page}"))
}

/// Build a browser destination locally. Only the printed reporter citation
/// belongs in the search, never the parties, court or surrounding text.
pub(crate) fn case_link(text: &str) -> Option<String> {
    let (citation, name, _) = reported_case(text)?;
    if text.contains("://") || super::may_leave(text).is_err() {
        return None;
    }
    if let Some(name) = name {
        let (left, right) = name.split_once(" v. ")?;
        if left.trim().is_empty() || right.trim().is_empty() || right.contains(" v. ") {
            return None;
        }
    }
    opinion_search(&citation)
}

pub(crate) fn record_case_link(csl: &Csl) -> Option<String> {
    if csl["type"] != "legal_case" {
        return None;
    }
    let citation = reporter_id(
        &number(&csl["volume"])?,
        csl["container-title"].as_str()?,
        &number(&csl["page"])?,
    )?;
    opinion_search(&citation)
}

fn opinion_search(citation: &str) -> Option<String> {
    if citation.starts_with('0') || citation.rsplit_once(' ')?.1.starts_with('0') {
        return None;
    }
    let mut url = url::Url::parse("https://www.courtlistener.com/").ok()?;
    url.query_pairs_mut()
        .append_pair("type", "o")
        .append_pair("q", &format!("\"{citation}\""));
    Some(url.into())
}

fn number(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

pub(crate) fn matches_reporter(id: Option<&str>, volume: &Value, series: &Value, page: &Value) -> bool {
    let Some(series) = series.as_str() else { return false };
    let (Some(volume), Some(page)) = (number(volume), number(page)) else {
        return false;
    };
    id.is_some_and(|id| id == format!("{volume} {series} {page}"))
}

pub(crate) fn court_listener(
    http: &super::Http,
    citations: &str,
    cancel: &crate::Cancellation,
) -> Result<Option<Value>, EngineError> {
    #[cfg(test)]
    let token = String::from("invented");
    #[cfg(not(test))]
    let Some(token) = std::env::var("COURTLISTENER_API_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
    else {
        return Ok(None);
    };
    let response = http.court_listener(citations, &token, cancel)?;
    cancel.check()?;
    super::metadata_response(response).map(Some)
}

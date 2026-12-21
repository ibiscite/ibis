//! Metadata from public catalogues, projected into the same CSL record as DOI lookup.
use super::{Http, JSON, array, doi_record, metadata, normalize_record, not_found, service};
use crate::Cancellation;
use ibis_core::citable::PublicUrl;
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_core::identifier::{arxiv_doi, parse_lookup, public_doi};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn open_library(http: &Http, isbn: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://openlibrary.org/api/books")?;
    let key = format!("ISBN:{isbn}");
    endpoint
        .query_pairs_mut()
        .append_pair("bibkeys", &key)
        .append_pair("jscmd", "data")
        .append_pair("format", "json");
    let reply = metadata(http, &endpoint, JSON)?;
    let book = reply.get(&key).ok_or_else(not_found)?;
    let mut record = json!({"type":"book", "title":book["title"], "ISBN":isbn});
    record["author"] = json!(
        array(&book["authors"])
            .filter_map(|author| author["name"].as_str().map(person))
            .collect::<Vec<_>>()
    );
    if let Some(publisher) = array(&book["publishers"]).find_map(|publisher| publisher["name"].as_str()) {
        record["publisher"] = json!(publisher);
    }
    if let Some(date) = book["publish_date"].as_str() {
        record["issued"] = json!({"literal":date});
    }
    normalize_record(record, &format!("isbn:{isbn}"))
}

pub(super) fn arxiv(http: &Http, id: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    match arxiv_atom(http, id) {
        Ok(record) => Ok(record),
        Err(_) => {
            cancel.check()?;
            doi_record(http, &arxiv_doi(id), cancel)
        }
    }
}

fn arxiv_atom(http: &Http, id: &str) -> Result<Value, EngineError> {
    #[derive(Deserialize)]
    struct Feed {
        #[serde(default)]
        entry: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
        title: String,
        published: Option<String>,
        #[serde(default)]
        author: Vec<Author>,
    }
    #[derive(Deserialize)]
    struct Author {
        name: String,
    }
    let mut endpoint = http.endpoint("https://export.arxiv.org/api/query")?;
    endpoint.query_pairs_mut().append_pair("id_list", id);
    let response = http.get(&endpoint, "application/atom+xml")?;
    if !response.status().is_success() {
        return Err(service());
    }
    let bytes = super::http::body(response)?;
    let feed: Feed = quick_xml::de::from_reader(bytes.as_slice()).map_err(|_| service())?;
    let entry = feed
        .entry
        .into_iter()
        .find(|entry| parse_lookup(&entry.id).is_some_and(|entry| entry.kind == "arxiv" && entry.value == id))
        .ok_or_else(not_found)?;
    let mut record = json!({
        "type":"article",
        "title":entry.title.split_whitespace().collect::<Vec<_>>().join(" "),
        "author":entry.author.iter().map(|author| person(&author.name)).collect::<Vec<_>>(),
        "URL":format!("https://arxiv.org/abs/{id}")
    });
    if let Some(parts) = entry.published.as_deref().and_then(|date| date.get(..10)) {
        let parts = parts
            .split('-')
            .map(str::parse::<u16>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| service())?;
        record["issued"] = json!({"date-parts":[parts]});
    }
    normalize_record(record, &arxiv_doi(id))
}

const OPENALEX_FIELDS: &str = "id,doi,title,type,publication_date,authorships,primary_location,best_oa_location,biblio";

pub(super) fn openalex(http: &Http, text: &str) -> Result<(Value, Option<String>), EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("search", text)
        .append_pair("per_page", "1")
        .append_pair("select", OPENALEX_FIELDS);
    let reply = metadata(http, &endpoint, JSON)?;
    let top = array(&reply["results"]).next().ok_or_else(not_found)?;
    // Searched words a work's title and authors leave out are most often an
    // author's name, which full-text search weighs weakly: "Attention is all
    // you need Vaswani". Ask again for those words as an author.
    let missing = unexplained(text, top);
    if !missing.is_empty() && missing.len() <= 2 {
        let title: Vec<&str> = words(text).filter(|word| !missing.contains(word)).collect();
        let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
        endpoint
            .query_pairs_mut()
            .append_pair(
                "filter",
                &format!(
                    "title.search:{},raw_author_name.search:{}",
                    title.join(" "),
                    missing.join(" ")
                ),
            )
            .append_pair("sort", "cited_by_count:desc")
            .append_pair("per_page", "1")
            .append_pair("select", OPENALEX_FIELDS);
        if !title.is_empty()
            && let Ok(reply) = metadata(http, &endpoint, JSON)
            && let Some(work) = array(&reply["results"]).next()
        {
            return openalex_work(work);
        }
    }
    openalex_work(top)
}

/// A search's words, for matching: letters and digits only, lowercase.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// The searched words of three or more letters that neither the work's title
/// nor its authors' names hold, lowercase compared.
fn unexplained<'a>(text: &'a str, work: &Value) -> Vec<&'a str> {
    let mut known = work["title"].as_str().unwrap_or_default().to_lowercase();
    for author in array(&work["authorships"]) {
        for name in [&author["raw_author_name"], &author["author"]["display_name"]] {
            known.push(' ');
            known.push_str(&name.as_str().unwrap_or_default().to_lowercase());
        }
    }
    let known: Vec<String> = words(&known).map(str::to_owned).collect();
    words(text)
        .filter(|word| word.chars().count() >= 3 && !known.contains(&word.to_lowercase()))
        .collect()
}

/// The works `accept` takes, from the first switched-on service that has
/// any `prefer` also takes: Crossref's bibliographic search, then OpenAlex's.
/// Failing that, the first service's that `accept` takes. Each is a CSL
/// record. `Ok(None)` when every service asked answered without one. Each
/// service asked is added to `asked`.
pub(crate) fn search_works(
    http: &Http,
    query: &str,
    accept: impl Fn(&Value) -> bool,
    prefer: impl Fn(&Value) -> bool,
    asked: &mut Vec<OnlineService>,
    cancel: &Cancellation,
) -> Result<Option<(Vec<Value>, OnlineService)>, EngineError> {
    let mut unreached = None;
    let mut fallback = None;
    for service in [OnlineService::Crossref, OnlineService::Openalex] {
        if !http.allows(service) {
            continue;
        }
        cancel.check()?;
        asked.push(service);
        let found = match service {
            OnlineService::Crossref => crossref_search(http, query),
            _ => openalex_search(http, query),
        };
        match found {
            Ok(records) => {
                let accepted: Vec<_> = records.into_iter().filter(|record| accept(record)).collect();
                if accepted.iter().any(&prefer) {
                    return Ok(Some((accepted, service)));
                }
                if !accepted.is_empty() && fallback.is_none() {
                    fallback = Some((accepted, service));
                }
            }
            Err(error) => unreached = Some(error),
        }
    }
    match unreached {
        _ if fallback.is_some() => Ok(fallback),
        _ if asked.is_empty() => Err(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::OnlineServiceOff,
        )),
        Some(error) => Err(error),
        None => Ok(None),
    }
}

/// Crossref answers searches from apps that send no email once a second,
/// and refuses the rest with 429, so searches wait their turn, and one
/// refused anyway (another Ibis asked just before) waits and asks again once.
fn crossref_search(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    match crossref_search_now(http, query) {
        Err(error) if error.reason == Some(ErrorReason::OnlineLimited) => crossref_search_now(http, query),
        found => found,
    }
}

#[cfg_attr(test, allow(dead_code))]
fn crossref_turn() {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(wait) = last.and_then(|last| Duration::from_millis(1100).checked_sub(last.elapsed())) {
        std::thread::sleep(wait);
    }
    *last = Some(Instant::now());
}

fn crossref_search_now(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    #[cfg(not(test))]
    crossref_turn();
    let mut endpoint = http.endpoint("https://api.crossref.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("query.bibliographic", query)
        .append_pair("rows", "5")
        .append_pair("select", "DOI,title,author,issued,page");
    let reply = metadata(http, &endpoint, JSON)?;
    Ok(array(&reply["message"]["items"])
        .filter_map(|item| {
            let doi = item["DOI"].as_str().and_then(public_doi)?;
            let title = array(&item["title"]).find_map(Value::as_str)?;
            let mut record = json!({"title":title, "DOI":doi});
            for field in ["author", "issued", "page"] {
                if !item[field].is_null() {
                    record[field] = item[field].clone();
                }
            }
            Some(record)
        })
        .collect())
}

fn openalex_search(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("search", query)
        .append_pair("per_page", "5")
        .append_pair("select", OPENALEX_FIELDS);
    let reply = metadata(http, &endpoint, JSON)?;
    Ok(array(&reply["results"])
        .filter_map(|work| openalex_work(work).ok().map(|(record, _)| record))
        .collect())
}

/// An OpenAlex work ID, `W` and digits, alone or as its openalex.org link.
pub(super) fn openalex_id(text: &str) -> Option<&str> {
    let id = text
        .strip_prefix("https://openalex.org/")
        .or_else(|| text.strip_prefix("https://api.openalex.org/works/"))
        .unwrap_or(text);
    let digits = id.strip_prefix('W').or_else(|| id.strip_prefix('w'))?;
    (!digits.is_empty() && digits.len() <= 12 && digits.bytes().all(|byte| byte.is_ascii_digit())).then_some(digits)
}

/// The work with this OpenAlex ID's digits.
pub(super) fn openalex_by_id(http: &Http, digits: &str) -> Result<(Value, Option<String>), EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works/")?;
    endpoint
        .path_segments_mut()
        .map_err(|_| service())?
        .pop()
        .push(&format!("W{digits}"));
    endpoint.query_pairs_mut().append_pair("select", OPENALEX_FIELDS);
    openalex_work(&metadata(http, &endpoint, JSON)?)
}

/// One bounded page, from a validated work ID only. OpenAlex names its
/// filters from the perspective of the returned works.
pub(super) fn related(
    http: &Http,
    digits: &str,
    direction: super::Relation,
) -> Result<super::RelatedWorks, EngineError> {
    let endpoint = related_endpoint(http, digits, direction)?;
    related_page(&metadata(http, &endpoint, JSON)?, digits, direction)
}

fn related_endpoint(http: &Http, digits: &str, direction: super::Relation) -> Result<url::Url, EngineError> {
    let filter = match direction {
        super::Relation::References => "cited_by",
        super::Relation::CitedBy => "cites",
    };
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("filter", &format!("{filter}:W{digits}"))
        .append_pair("per_page", "5")
        .append_pair("select", OPENALEX_FIELDS);
    Ok(endpoint)
}

fn related_page(reply: &Value, digits: &str, direction: super::Relation) -> Result<super::RelatedWorks, EngineError> {
    let mut seen = std::collections::HashSet::new();
    let records = reply["results"]
        .as_array()
        .ok_or_else(service)?
        .iter()
        .take(5)
        .filter_map(|work| openalex_work(work).ok().map(|(record, _)| record))
        .filter(|record| seen.insert(record["id"].to_string()))
        .collect();
    Ok(super::RelatedWorks {
        source: OnlineService::Openalex,
        work: format!("W{digits}"),
        direction,
        records,
    })
}

#[test]
fn related_pages_label_both_directions_and_deduplicate_identical_works() {
    use super::Relation;
    let http = Http::shared().allowing([OnlineService::Openalex].into(), None);
    let work = json!({"id":"https://openalex.org/W88","title":"Imaginary Harbours"});
    let reply = json!({"results":[work,work]});
    for (direction, filter) in [(Relation::References, "cited_by"), (Relation::CitedBy, "cites")] {
        let url = related_endpoint(&http, "42", direction).unwrap();
        assert!(
            url.query_pairs()
                .any(|(name, value)| name == "filter" && value == format!("{filter}:W42"))
        );
        let page = related_page(&reply, "42", direction).unwrap();
        assert_eq!(page.source, OnlineService::Openalex);
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0]["title"], "Imaginary Harbours");
    }
}

fn openalex_work(work: &Value) -> Result<(Value, Option<String>), EngineError> {
    let location = &work["primary_location"];
    let kind = match work["type"].as_str() {
        Some("book") => "book",
        Some("book-chapter") => "chapter",
        Some("preprint") => "article",
        Some("dissertation") => "thesis",
        Some("report") => "report",
        Some("article" | "review") if location["source"]["type"] == "conference" => "paper-conference",
        Some("article" | "review") if location["source"]["type"] == "journal" => "article-journal",
        _ => "document",
    };
    let mut record = json!({"type":kind,"title":work["title"]});
    let doi = work["doi"].as_str().and_then(public_doi);
    if let Some(doi) = &doi {
        record["DOI"] = json!(doi);
    }
    if let Some(url) = location["landing_page_url"]
        .as_str()
        .filter(|url| PublicUrl::new(url).is_some())
    {
        record["URL"] = json!(url);
    }
    if let Some(title) = location["source"]["display_name"].as_str() {
        record[if kind == "article" {
            "publisher"
        } else {
            "container-title"
        }] = json!(title);
    }
    if let Some(date) = work["publication_date"].as_str() {
        let parts = date
            .split('-')
            .map(str::parse::<u16>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| service())?;
        record["issued"] = json!({"date-parts":[parts]});
    }
    let biblio = &work["biblio"];
    for field in ["volume", "issue"] {
        if let Some(text) = biblio[field].as_str() {
            record[field] = json!(text);
        }
    }
    if let Some(first) = biblio["first_page"].as_str() {
        let pages = match biblio["last_page"].as_str() {
            Some(last) if last != first => format!("{first}-{last}"),
            _ => first.to_owned(),
        };
        record["page"] = json!(pages);
    }
    record["author"] = json!(
        array(&work["authorships"])
            .filter_map(|author| author["raw_author_name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .or_else(|| author["author"]["display_name"].as_str())
                .map(person))
            .collect::<Vec<_>>()
    );
    let open_pdf = work["best_oa_location"]["pdf_url"]
        .as_str()
        .filter(|url| PublicUrl::new(url).is_some())
        .map(str::to_owned);
    let id = doi.as_deref().or_else(|| work["id"].as_str()).ok_or_else(service)?;
    Ok((normalize_record(record, id)?, open_pdf))
}

fn person(name: &str) -> Value {
    let name = name.trim();
    if let Some((family, given)) = name.split_once(',') {
        json!({"family":family.trim(), "given":given.trim()})
    } else if let Some((given, family)) = name.rsplit_once(' ') {
        // A byline that runs an initial into the family name: "Aidan N.Gomez".
        if let Some((initial, rest)) = family.rsplit_once('.')
            && rest.chars().next().is_some_and(char::is_uppercase)
        {
            return json!({"family":rest, "given":format!("{given} {initial}.")});
        }
        json!({"family":family, "given":given})
    } else {
        json!({"literal":name})
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_initial_run_into_the_family_name_joins_the_given_names() {
        assert_eq!(
            super::person("Aidan N.Gomez"),
            serde_json::json!({"family":"Gomez","given":"Aidan N."})
        );
        assert_eq!(
            super::person("Ada Fen"),
            serde_json::json!({"family":"Fen","given":"Ada"})
        );
        assert_eq!(
            super::person("Ada St.john"),
            serde_json::json!({"family":"St.john","given":"Ada"})
        );
    }
}

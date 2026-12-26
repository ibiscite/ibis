use super::*;
use ibis_core::citable::PublicUrl;
use ibis_core::search::normalize;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    access: Access::Search(OnlineService::Openalex, search),
    hosts: &["api.openalex.org"],
};

const OPENALEX_FIELDS: &str = "id,doi,title,type,publication_date,authorships,primary_location,best_oa_location,biblio";

pub(super) fn first(http: &Http, text: &str) -> Result<(Value, Option<String>), EngineError> {
    let reply = works(http, text, "1")?;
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
            && names(work, text)
        {
            return project(work);
        }
    }
    if names(top, text) {
        project(top)
    } else {
        Err(not_found())
    }
}

/// Whether a work's title, authors, journal and date hold at least half of the
/// searched words. A search always has a first hit, and an unrelated one is no
/// answer to a lookup.
fn names(work: &Value, text: &str) -> bool {
    let authors =
        array(&work["authorships"]).flat_map(|author| [&author["raw_author_name"], &author["author"]["display_name"]]);
    let rest = [
        &work["title"],
        &work["primary_location"]["source"]["display_name"],
        &work["publication_date"],
    ];
    let known: Vec<_> = authors.chain(rest).filter_map(Value::as_str).collect();
    let known = normalize(&known.join(" "));
    let text = normalize(text);
    let long: Vec<_> = words(&text).filter(|word| word.chars().count() >= 3).collect();
    let held = long.iter().filter(|word| known.contains(**word)).count();
    held * 2 >= long.len()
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

fn works(http: &Http, text: &str, count: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("search", text)
        .append_pair("per_page", count)
        .append_pair("select", OPENALEX_FIELDS);
    metadata(http, &endpoint, JSON)
}

fn search(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    let reply = works(http, query, "5")?;
    Ok(array(&reply["results"])
        .filter_map(|work| project(work).ok().map(|(record, _)| record))
        .collect())
}

/// An OpenAlex work ID, `W` and digits, alone or as its openalex.org link.
pub(super) fn id(text: &str) -> Option<&str> {
    let id = text
        .strip_prefix("https://openalex.org/")
        .or_else(|| text.strip_prefix("https://api.openalex.org/works/"))
        .unwrap_or(text);
    let digits = id.strip_prefix('W').or_else(|| id.strip_prefix('w'))?;
    (!digits.is_empty() && digits.len() <= 12 && digits.bytes().all(|byte| byte.is_ascii_digit())).then_some(digits)
}

/// The work OpenAlex has under this DOI.
pub(super) fn by_doi(http: &Http, doi: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works/https://doi.org/")?;
    doi_path(&mut endpoint, doi)?;
    let work = metadata(http, &endpoint, JSON)?;
    if work["doi"].as_str().and_then(public_doi).as_deref() != Some(doi) {
        return Err(not_found());
    }
    project(&work).map(|(record, _)| record)
}

/// The work with this OpenAlex ID's digits.
pub(super) fn by_id(http: &Http, digits: &str) -> Result<(Value, Option<String>), EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works/")?;
    endpoint
        .path_segments_mut()
        .map_err(|_| service())?
        .pop()
        .push(&format!("W{digits}"));
    endpoint.query_pairs_mut().append_pair("select", OPENALEX_FIELDS);
    project(&metadata(http, &endpoint, JSON)?)
}

impl Http {
    /// One named work, at most one page of incoming citations. Never walk
    /// returned links or use an unvalidated identifier as a filter.
    pub(crate) fn related_works(
        &self,
        doi: &str,
        direction: RelatedDirection,
    ) -> Result<(Vec<String>, bool), EngineError> {
        const LIMIT: usize = 25;
        let mut endpoint = self.endpoint("https://api.openalex.org/works/https://doi.org/")?;
        doi_path(&mut endpoint, doi)?;
        let fields = match direction {
            RelatedDirection::References => "id,doi,referenced_works",
            RelatedDirection::CitedBy => "id,doi",
        };
        endpoint.query_pairs_mut().append_pair("select", fields);
        let seed = metadata(self, &endpoint, JSON)?;
        if seed["doi"].as_str().and_then(public_doi).as_deref() != Some(doi) {
            return Err(service());
        }
        let seed_id = seed["id"].as_str().and_then(id).ok_or_else(service)?;
        let page;
        let (items, more) = match direction {
            RelatedDirection::References => (seed["referenced_works"].as_array(), false),
            RelatedDirection::CitedBy => {
                let mut endpoint = self.endpoint("https://api.openalex.org/works")?;
                endpoint
                    .query_pairs_mut()
                    .append_pair("filter", &format!("referenced_works:W{seed_id}"))
                    .append_pair("select", "id")
                    .append_pair("per_page", &LIMIT.to_string());
                page = metadata(self, &endpoint, JSON)?;
                (
                    page["results"].as_array(),
                    page["meta"]["count"].as_u64().is_some_and(|count| count > LIMIT as u64),
                )
            }
        };
        let mut works = Vec::new();
        for item in items.ok_or_else(service)? {
            if let Some(digits) = item.get("id").unwrap_or(item).as_str().and_then(id)
                && digits != seed_id
            {
                let link = format!("https://openalex.org/W{digits}");
                if !works.contains(&link) {
                    if works.len() == LIMIT {
                        return Ok((works, true));
                    }
                    works.push(link);
                }
            }
        }
        Ok((works, more))
    }
}

fn project(work: &Value) -> Result<(Value, Option<String>), EngineError> {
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

/// One bounded page, from a validated work ID only. OpenAlex names its
/// filters from the perspective of the returned works.
pub(super) fn related(
    http: &Http,
    digits: &str,
    direction: RelatedDirection,
) -> Result<LookupRelatedWorks, EngineError> {
    let endpoint = related_endpoint(http, digits, direction)?;
    related_page(&metadata(http, &endpoint, JSON)?, digits, direction)
}

fn related_endpoint(http: &Http, digits: &str, direction: RelatedDirection) -> Result<url::Url, EngineError> {
    let filter = match direction {
        RelatedDirection::References => "cited_by",
        RelatedDirection::CitedBy => "cites",
    };
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("filter", &format!("{filter}:W{digits}"))
        .append_pair("per_page", "5")
        .append_pair("select", OPENALEX_FIELDS);
    Ok(endpoint)
}

fn related_page(reply: &Value, digits: &str, direction: RelatedDirection) -> Result<LookupRelatedWorks, EngineError> {
    let mut seen = std::collections::HashSet::new();
    let records = reply["results"]
        .as_array()
        .ok_or_else(service)?
        .iter()
        .take(5)
        .filter_map(|work| project(work).ok().map(|(record, _)| record))
        .filter(|record| seen.insert(record["id"].to_string()))
        .collect();
    Ok(LookupRelatedWorks {
        source: OnlineService::Openalex,
        work: format!("W{digits}"),
        direction,
        records,
    })
}

#[test]
fn related_pages_label_both_directions_and_deduplicate_identical_works() {
    let http = Http::shared().allowing(&Cancellation::default(), [OnlineService::Openalex].into(), None);
    let work = json!({"id":"https://openalex.org/W88","title":"Imaginary Harbours"});
    let reply = json!({"results":[work,work]});
    for (direction, filter) in [
        (RelatedDirection::References, "cited_by"),
        (RelatedDirection::CitedBy, "cites"),
    ] {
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

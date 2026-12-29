use super::*;
use crate::online::find::{self, Work};
use ibis_core::citable::PublicUrl;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    access: Access::Search(OnlineService::Openalex, search),
    hosts: &["api.openalex.org"],
};

const OPENALEX_FIELDS: &str = "id,doi,title,type,publication_date,authorships,primary_location,best_oa_location,biblio";

/// The works OpenAlex knows by these words, for [`find`](crate::online::find) to put in order.
///
/// Its plain search reads titles and abstracts but weighs authors' names weakly, and
/// one misspelt word loses the work. So each word may stand in the title or among the
/// authors, and one of three or more words may be wrong.
pub(super) fn having(http: &Http, asked: &[&str]) -> Result<Vec<Work>, EngineError> {
    let (years, words): (Vec<&str>, Vec<&str>) = asked.iter().partition(|word| find::year(word).is_some());
    let parts: Vec<String> = words.iter().map(|word| part(word)).collect();
    let all = parts.join(" and ");
    if parts.len() > 2 {
        let without = |left_out: usize| {
            let rest = parts.iter().enumerate().filter(|(at, _)| *at != left_out);
            format!("({})", rest.map(|(_, part)| &**part).collect::<Vec<_>>().join(" and "))
        };
        let any = (0..parts.len()).map(without).collect::<Vec<_>>().join(" or ");
        return page(http, &any, false);
    }
    let dated = years.first().and_then(|year| Some((year, find::year(year)?)));
    let query = match dated {
        // People are often a year off, and a title can name a year.
        Some((typed, year)) => {
            let near = format!("(year >= {} and year <= {}) or title has {typed}", year - 1, year + 1);
            if all.is_empty() {
                near
            } else {
                format!("{all} and ({near})")
            }
        }
        None => all.clone(),
    };
    let mut works = page(http, &query, false)?;
    // Hardly any work has it all, so the year is wrong or a word misspelt. Of the many
    // that have less, only those everybody cites are worth a look.
    if works.len() < 5 && (parts.len() == 2 || dated.is_some() && !parts.is_empty()) {
        works.extend(page(http, &parts.join(" or "), true)?);
    }
    Ok(works)
}

/// One word, in the title or an author's name.
fn part(word: &str) -> String {
    // The query language's own words are only words when quoted.
    const OWN: [&str; 12] = [
        "all", "any", "are", "has", "have", "not", "sort", "under", "where", "which", "within", "works",
    ];
    let word = if OWN.contains(&&*word.to_lowercase()) {
        format!("\"{word}\"")
    } else {
        word.to_owned()
    };
    format!("(byline has {word} or title has {word})")
}

fn page(http: &Http, query: &str, most_cited: bool) -> Result<Vec<Work>, EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("oql", &format!("get works where {query}"))
        .append_pair("per_page", "50")
        .append_pair("select", &format!("{OPENALEX_FIELDS},cited_by_count"));
    if most_cited {
        endpoint.query_pairs_mut().append_pair("sort", "cited_by_count:desc");
    }
    let reply = metadata(http, &endpoint, JSON)?;
    let work = |found: &Value| {
        let (record, open_pdf) = project(found).ok()?;
        let cited = found["cited_by_count"].as_u64().unwrap_or_default();
        Some(Work {
            record,
            open_pdf,
            cited,
        })
    };
    Ok(array(&reply["results"]).filter_map(work).collect())
}

fn works(http: &Http, text: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("search", text)
        .append_pair("per_page", "5")
        .append_pair("select", OPENALEX_FIELDS);
    metadata(http, &endpoint, JSON)
}

fn search(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    let reply = works(http, query)?;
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

/// Searches over a batch of cited works.
#[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
pub(crate) mod overlap {
    use super::*;
    use jiff::civil::Date;

    /// A reference of the draft that a newer work cites too.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
    pub struct SharedReference {
        pub doi: String,
        /// The title OpenAlex lists.
        pub title: Option<String>,
    }

    /// The works OpenAlex has under these DOIs, each as its digits, DOI and title,
    /// and whether it has more than one reply holds.
    /// The caller bounds the batch and leaves out DOIs with filter syntax in them.
    pub(crate) fn by_dois(http: &Http, dois: &[&str]) -> Result<(Vec<(String, SharedReference)>, bool), EngineError> {
        let links: Vec<_> = dois.iter().map(|doi| format!("https://doi.org/{doi}")).collect();
        let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
        endpoint
            .query_pairs_mut()
            .append_pair("filter", &format!("doi:{}", links.join("|")))
            .append_pair("per_page", &PAGE.to_string())
            .append_pair("select", "id,doi,title");
        let reply = metadata(http, &endpoint, JSON)?;
        let works = reply["results"].as_array().ok_or_else(service)?;
        let more = more(&reply, works.len(), 1);
        let found = works
            .iter()
            .filter_map(|work| {
                let doi = work["doi"].as_str().and_then(public_doi)?;
                let title = work["title"].as_str().map(str::to_owned);
                let digits = work["id"].as_str().and_then(id)?;
                dois.contains(&doi.as_str())
                    .then(|| (digits.to_owned(), SharedReference { doi, title }))
            })
            .collect();
        Ok((found, more))
    }

    /// The most works OpenAlex puts in one reply.
    const PAGE: usize = 100;

    /// Whether OpenAlex has works after this page of `listed`.
    fn more(reply: &Value, listed: usize, page: usize) -> bool {
        reply["meta"]["count"]
            .as_u64()
            .map_or(listed >= PAGE, |count| count > (page * PAGE) as u64)
    }

    /// A work that cites one of those asked about, with everything it cites.
    pub(crate) struct Citing {
        pub digits: String,
        pub doi: Option<String>,
        pub title: String,
        pub container: Option<String>,
        pub date: Date,
        /// The digits of each work it cites.
        pub references: Vec<String>,
    }

    /// One page of the works published in these days that cite any of `digits`, the
    /// newest first, and whether there are more pages.
    pub(crate) fn citing(
        http: &Http,
        digits: &[&str],
        (since, until): (Date, Date),
        page: usize,
    ) -> Result<(Vec<Citing>, bool), EngineError> {
        let ids: Vec<_> = digits.iter().map(|digits| format!("W{digits}")).collect();
        let filter = format!(
            "cites:{},from_publication_date:{since},to_publication_date:{until}",
            ids.join("|")
        );
        let mut endpoint = http.endpoint("https://api.openalex.org/works")?;
        endpoint
            .query_pairs_mut()
            .append_pair("filter", &filter)
            .append_pair("sort", "publication_date:desc")
            .append_pair("per_page", &PAGE.to_string())
            .append_pair("page", &page.to_string())
            .append_pair(
                "select",
                "id,doi,title,publication_date,primary_location,referenced_works",
            );
        let reply = metadata(http, &endpoint, JSON)?;
        let works = reply["results"].as_array().ok_or_else(service)?;
        let more = more(&reply, works.len(), page);
        let read = |work: &Value| {
            Some(Citing {
                digits: work["id"].as_str().and_then(id)?.to_owned(),
                doi: work["doi"].as_str().and_then(public_doi),
                title: work["title"].as_str()?.to_owned(),
                container: work["primary_location"]["source"]["display_name"]
                    .as_str()
                    .map(str::to_owned),
                date: work["publication_date"].as_str()?.parse().ok()?,
                references: array(&work["referenced_works"])
                    .filter_map(|cited| cited.as_str().and_then(id).map(str::to_owned))
                    .collect(),
            })
        };
        Ok((works.iter().filter_map(read).collect(), more))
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

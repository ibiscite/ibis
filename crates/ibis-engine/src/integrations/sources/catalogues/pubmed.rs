use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(
    ID,
    OnlineService::Pubmed,
    &["api.ncbi.nlm.nih.gov", "eutils.ncbi.nlm.nih.gov"],
);

pub(super) fn record(http: &Http, pmid: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.ncbi.nlm.nih.gov/lit/ctxp/v1/pubmed/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("id", pmid)
        .append_pair("format", "csl");
    let id = format!("pmid:{pmid}");
    // NCBI answers 406 to a bare `application/json`; it needs a wildcard too.
    if let Ok(response) = http.get(&endpoint, "application/json, */*;q=0.1") {
        // Both interfaces belong to NCBI. Don't try the other one to work around a limit.
        if response.status().as_u16() == 429 {
            return Err(limited());
        }
        match metadata_response(response).and_then(|record| normalize_record(record, &id)) {
            Ok(record) => return Ok(record),
            Err(error) if error.code == ErrorCode::NotFound => return Err(error),
            Err(_) => {}
        }
    }
    cancel.check()?;
    summary(http, "pubmed", pmid)
}

pub(super) fn summary(http: &Http, db: &str, uid: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi")?;
    endpoint
        .query_pairs_mut()
        .append_pair("db", db)
        .append_pair("id", uid)
        .append_pair("retmode", "json");
    let summary = metadata(http, &endpoint, JSON)?;
    from_summary(&summary, db, uid)
}

fn from_summary(summary: &Value, db: &str, uid: &str) -> Result<Value, EngineError> {
    let result = summary["result"].as_object().ok_or_else(service)?;
    let record = result
        .get(uid)
        .filter(|record| record["uid"].as_str() == Some(uid))
        .ok_or_else(not_found)?;
    let mut item = json!({"type": "article-journal", "title": record["title"]});
    if db == "pmc" {
        item["PMCID"] = json!(format!("PMC{uid}"));
        item["URL"] = json!(format!("https://pmc.ncbi.nlm.nih.gov/articles/PMC{uid}/"));
    } else {
        item["PMID"] = json!(uid);
    }
    for (from, to) in [
        ("fulljournalname", "container-title"),
        ("source", "container-title-short"),
        ("volume", "volume"),
        ("issue", "issue"),
        ("pages", "page"),
        ("issn", "ISSN"),
    ] {
        if let Some(text) = record[from].as_str().filter(|text| !text.is_empty()) {
            item[to] = json!(text);
        }
    }
    if let Some(date) = record["pubdate"].as_str().or_else(|| record["epubdate"].as_str()) {
        let mut words = date.split_whitespace();
        if let Some(year) = words.next().and_then(|word| word.parse::<u16>().ok()) {
            let mut parts = vec![year];
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            if let Some(month) = words
                .next()
                .and_then(|word| months.iter().position(|month| *month == word))
            {
                parts.push(month as u16 + 1);
                parts.extend(
                    words
                        .next()
                        .and_then(|word| word.parse::<u16>().ok())
                        .filter(|day| (1..=31).contains(day)),
                );
            }
            item["issued"] = json!({"date-parts":[parts]});
        } else {
            item["issued"] = json!({"literal":date});
        }
    }
    let authors = array(&record["authors"])
        .filter_map(|author| {
            let name = author["name"].as_str()?;
            Some(if author["authtype"] == "CollectiveName" {
                json!({"literal": name})
            } else {
                summary_name(name)
            })
        })
        .collect::<Vec<_>>();
    if !authors.is_empty() {
        item["author"] = json!(authors);
    }
    if let Some(doi) = array(&record["articleids"])
        .find(|id| id["idtype"] == "doi")
        .and_then(|id| doi_value(&id["value"]))
    {
        item["DOI"] = json!(doi);
    }
    normalize_record(item, &format!("{}:{uid}", if db == "pmc" { "pmcid" } else { "pmid" }))
}

/// A PubMed summary name, "Family Initials" with an optional suffix such as
/// "de Azevedo WF Jr".
fn summary_name(name: &str) -> Value {
    let (rest, suffix) = match name.rsplit_once(' ') {
        Some((rest, last)) if matches!(last, "Jr" | "Sr" | "2nd" | "3rd" | "4th" | "II" | "III" | "IV") => {
            (rest, Some(last))
        }
        _ => (name, None),
    };
    let mut person = match rest.rsplit_once(' ') {
        Some((family, given)) => json!({"family": family, "given": given}),
        None => json!({"family": rest}),
    };
    if let Some(suffix) = suffix {
        person["suffix"] = json!(suffix);
    }
    person
}

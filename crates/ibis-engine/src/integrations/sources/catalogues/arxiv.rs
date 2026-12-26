use super::*;
use ibis_core::identifier::{Identifier, arxiv_doi, parse_asked, parse_lookup};

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::Arxiv, &["export.arxiv.org"]);

/// The record of `id`, of the version it names or else the latest.
pub(super) fn record(http: &Http, id: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://export.arxiv.org/api/query")?;
    endpoint.query_pairs_mut().append_pair("id_list", id);
    let response = http.get(&endpoint, "application/atom+xml")?;
    if !response.status().is_success() {
        return Err(service());
    }
    let bytes = super::http::body(response)?;
    project(&bytes, id)
}

fn project(bytes: &[u8], id: &str) -> Result<Value, EngineError> {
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
    let feed: Feed = quick_xml::de::from_reader(bytes).map_err(|_| service())?;
    let entry = feed
        .entry
        .into_iter()
        .find(|entry| {
            let asked = Some(Identifier::new("arxiv", id.to_owned()));
            parse_lookup(&entry.id) == asked || parse_asked(&entry.id) == asked
        })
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
    let work = parse_lookup(id).ok_or_else(not_found)?.value;
    let mut record = normalize_record(record, &arxiv_doi(&work))?;
    record["number"] = json!(format!("arXiv:{id}"));
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_matching_entry_becomes_a_citation() {
        let feed = br#"<feed><entry><id>https://arxiv.org/abs/2601.00001v3</id>
        <title>Lanterns &amp;   signals</title></entry></feed>"#;
        assert_eq!(project(feed, "2601.00001").unwrap()["title"], "Lanterns & signals");
        assert_eq!(project(feed, "2601.00002").unwrap_err().code, ErrorCode::NotFound);
        let asked = project(feed, "2601.00001v3").unwrap();
        assert_eq!(asked["number"], "arXiv:2601.00001v3");
        assert_eq!(asked["DOI"], "10.48550/arxiv.2601.00001");
        assert_eq!(project(feed, "2601.00001v1").unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            project(&feed[..feed.len() - 10], "2601.00001").unwrap_err().reason,
            Some(ErrorReason::OnlineService)
        );
    }
}

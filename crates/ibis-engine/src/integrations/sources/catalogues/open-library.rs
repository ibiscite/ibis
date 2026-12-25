use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::OpenLibrary, &["openlibrary.org"]);

pub(super) fn record(http: &Http, isbn: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://openlibrary.org/api/books")?;
    let key = format!("ISBN:{isbn}");
    endpoint
        .query_pairs_mut()
        .append_pair("bibkeys", &key)
        .append_pair("jscmd", "data")
        .append_pair("format", "json");
    let reply = metadata(http, &endpoint, JSON)?;
    project(&reply, isbn)
}

fn project(reply: &Value, isbn: &str) -> Result<Value, EngineError> {
    let book = reply.get(format!("ISBN:{isbn}")).ok_or_else(not_found)?;
    let mut record = json!({"type":"book", "title":book["title"], "ISBN":isbn});
    if let (Some(title), Some(subtitle)) = (book["title"].as_str(), book["subtitle"].as_str())
        && !subtitle.trim().is_empty()
    {
        record["title"] = json!(format!(
            "{}: {}",
            title.trim_end().trim_end_matches(':'),
            subtitle.trim()
        ));
    }

    record["author"] = json!(
        array(&book["authors"])
            .filter_map(|author| author["name"].as_str().map(person))
            .collect::<Vec<_>>()
    );
    if let Some(publisher) = array(&book["publishers"]).find_map(|publisher| publisher["name"].as_str()) {
        record["publisher"] = json!(publisher);
    }
    if let Some(date) = book["publish_date"].as_str() {
        record["issued"] = json!({"raw":date});
    }
    normalize_record(record, &format!("isbn:{isbn}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_subtitles_follow_the_book_title() {
        let reply = json!({"ISBN:123":{"title":"Dunes","subtitle":" A Field Guide "}});
        assert_eq!(project(&reply, "123").unwrap()["title"], "Dunes: A Field Guide");
    }

    #[test]
    fn full_publication_dates_are_parsed() {
        let reply = json!({"ISBN:123":{"title":"Dunes","publish_date":"October 27, 2009"}});
        let record = project(&reply, "123").unwrap();
        assert_eq!(record["issued"], json!({"raw":"October 27, 2009"}));
    }
}

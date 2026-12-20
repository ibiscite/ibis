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
    let book = reply.get(&format!("ISBN:{isbn}")).ok_or_else(not_found)?;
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

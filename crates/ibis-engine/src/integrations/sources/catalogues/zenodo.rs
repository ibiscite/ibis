use super::software::{after, endpoint, issued, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["zenodo.org"],
    access: Access::Software { parse, read },
};

fn parse(text: &str) -> Option<String> {
    if let Some(id) = after(text, "zenodo:") {
        return digits(id).then(|| id.to_owned());
    }
    for prefix in ["https://zenodo.org/records/", "https://zenodo.org/record/"] {
        if let Some(rest) = after(text, prefix) {
            let id = rest.split(['/', '?', '#']).next()?;
            return digits(id).then(|| id.to_owned());
        }
    }
    if let Some(id) = ibis_core::identifier::parse_lookup(text)
        .filter(|identifier| identifier.kind == "doi")
        .and_then(|identifier| {
            identifier
                .value
                .to_ascii_lowercase()
                .strip_prefix("10.5281/zenodo.")
                .map(str::to_owned)
        })
    {
        return digits(&id).then_some(id);
    }
    None
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn read(http: &Http, name: &str) -> Result<Value, EngineError> {
    let url = endpoint(http, "https://zenodo.org/api/records/", &[name])?;
    let response = http.get(&url, JSON)?;
    // The number that stands for every version leads to the newest one, which
    // has a DOI of its own. The registry holds the record of the DOI asked for.
    if response.status().is_redirection() {
        let doi = format!("10.5281/zenodo.{name}");
        return lookup_crossref::doi_record(http, &doi, &crate::Cancellation::default());
    }
    project(&metadata_response(response)?, name)
}

/// A CSL item from `https://zenodo.org/api/records/ID`.
fn project(json: &Value, id: &str) -> Result<Value, EngineError> {
    let meta = &json["metadata"];
    let title = text(&meta["title"]).ok_or_else(service)?;
    let mut record = software(&title);
    record["type"] = json!(match meta["resource_type"]["type"].as_str() {
        Some("software") => "software",
        Some("dataset") => "dataset",
        _ => "document",
    });
    put(&mut record, "version", text(&meta["version"]));
    put(&mut record, "publisher", Some("Zenodo".into()));
    put(
        &mut record,
        "abstract",
        text(&meta["description"]).filter(|description| !description.contains('<')),
    );
    let doi = doi_value(&json["doi"]).or_else(|| doi_value(&meta["doi"]));
    put(&mut record, "DOI", doi);
    put(
        &mut record,
        "URL",
        text(&json["links"]["self_html"])
            .or_else(|| text(&json["links"]["html"]))
            .or_else(|| Some(format!("https://zenodo.org/records/{id}"))),
    );
    let authors: Vec<Value> = array(&meta["creators"])
        .filter_map(|creator| text(&creator["name"]))
        .filter_map(|name| person(&name))
        .collect();
    if !authors.is_empty() {
        record["author"] = json!(authors);
    }
    if let Some(date) = text(&meta["publication_date"]).as_deref().and_then(issued) {
        record["issued"] = date;
    }
    put(&mut record, "license", text(&meta["license"]["id"]));
    normalize_record(record, &format!("zenodo:{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_zenodo() {
        let json = json!({"doi":"10.5281/zenodo.1234567","links":{"self_html":"https://zenodo.org/records/1234567"},
        "metadata":{"title":"Lantern Kit","version":"v2","publication_date":"2026-03-04",
        "resource_type":{"type":"software"},"creators":[{"name":"Vale, Tomas"}]}});
        let record = project(&json, "1234567").unwrap();
        assert_eq!(record["type"], "software");
        assert_eq!(record["DOI"], "10.5281/zenodo.1234567");
        assert_eq!(record["author"][0], json!({"family":"Vale","given":"Tomas"}));
        assert_eq!(record["publisher"], "Zenodo");
    }
}

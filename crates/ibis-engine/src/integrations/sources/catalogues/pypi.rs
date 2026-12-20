use super::software::{doi_in, endpoint, issued, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["pypi.org"],
    access: Access::Software { parse, read },
};

fn parse(text: &str) -> Option<String> {
    super::software::package(text, "pypi:")
}

fn read(http: &Http, name: &str) -> Result<Value, EngineError> {
    let url = endpoint(http, "https://pypi.org/pypi/", &[name, "json"])?;
    project(&metadata(http, &url, JSON)?, name)
}

/// A CSL item from `https://pypi.org/pypi/NAME/json`.
fn project(json: &Value, name: &str) -> Result<Value, EngineError> {
    let info = &json["info"];
    let title = text(&info["name"]).ok_or_else(service)?;
    let mut record = software(&title);
    let version = text(&info["version"]);
    put(&mut record, "version", version.clone());
    put(&mut record, "abstract", text(&info["summary"]));
    put(&mut record, "publisher", Some("Python Package Index (PyPI)".into()));
    let page = match &version {
        Some(version) => format!("https://pypi.org/project/{title}/{version}/"),
        None => format!("https://pypi.org/project/{title}/"),
    };
    record["URL"] = value!(page);
    let mut names: Vec<String> = text(&info["author"])
        .map(|author| author.split(',').map(str::trim).map(str::to_owned).collect())
        .unwrap_or_default();
    if names.is_empty()
        && let Some(email) = text(&info["author_email"])
    {
        names = email
            .split(',')
            .filter_map(|entry| entry.split('<').next())
            .map(|entry| entry.trim().trim_matches('"').to_owned())
            .collect();
    }
    let authors: Vec<Value> = names
        .iter()
        .filter(|name| !name.contains('@'))
        .filter_map(|name| person(name))
        .collect();
    if !authors.is_empty() {
        record["author"] = value!(authors);
    }
    if let Some(upload) = array(&json["urls"]).find_map(|file| text(&file["upload_time_iso_8601"]))
        && let Some(date) = issued(&upload)
    {
        record["issued"] = date;
    }
    if let Some(license) =
        text(&info["license_expression"]).or_else(|| text(&info["license"]).filter(|l| l.len() <= 64))
    {
        record["license"] = value!(license);
    }
    let doi = doi_in(
        info["project_urls"]
            .as_object()
            .into_iter()
            .flat_map(|urls| urls.values())
            .filter_map(text),
    );
    put(&mut record, "DOI", doi);
    normalize_record(record, &format!("pypi:{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pypi() {
        let json = json!({"info":{"name":"lantern-kit","version":"1.4.2","summary":"Invented lamps",
        "author":"Mira Aster, Tomas Vale","license_expression":"MIT"},
        "urls":[{"upload_time_iso_8601":"2026-02-01T10:00:00Z"}]});
        let record = project(&json, "lantern-kit").unwrap();
        assert_eq!(record["type"], "software");
        assert_eq!(record["version"], "1.4.2");
        assert_eq!(record["publisher"], "Python Package Index (PyPI)");
        assert_eq!(record["URL"], "https://pypi.org/project/lantern-kit/1.4.2/");
        assert_eq!(record["author"][1], json!({"family":"Vale","given":"Tomas"}));
        assert_eq!(record["issued"], json!({"date-parts":[[2026,2,1]]}));
        assert_eq!(record["id"], "pypi:lantern-kit");
    }
}

use super::software::{doi_in, endpoint, issued, name_ok, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["pypi.org"],
    access: Access::Software { parse, read },
};

/// `pypi:NAME`, or `pypi:NAME==VERSION` as a requirements file pins it.
fn parse(text: &str) -> Option<String> {
    let asked = super::software::after(text, "pypi:")?;
    let (name, version) = asked.split_once("==").unwrap_or((asked, "1"));
    (name_ok(name) && version_ok(version)).then(|| asked.to_owned())
}

/// Letters, digits and what [PEP 440](https://peps.python.org/pep-0440/) puts between them.
fn version_ok(version: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '!' | '+' | '-' | '_');
    version.len() <= 64 && version.starts_with(|c: char| c.is_ascii_alphanumeric()) && version.chars().all(known)
}

fn read(http: &Http, asked: &str) -> Result<Value, EngineError> {
    let of = |name: &str, version: &str| {
        let url = endpoint(http, "https://pypi.org/pypi/", &[name, version, "json"])?;
        project(&metadata(http, &url, JSON)?, asked)
    };
    if let Some((name, version)) = asked.split_once("==") {
        return of(name, version);
    }
    let url = endpoint(http, "https://pypi.org/pypi/", &[asked, "json"])?;
    match metadata(http, &url, JSON) {
        // Every file of every release, megabytes for a package such as NumPy.
        Err(error) if error.code == ErrorCode::ResourceLimit => of(asked, &latest(http, asked)?),
        all => project(&all?, asked),
    }
}

/// The newest version in the package's feed of releases, a final one if any is.
fn latest(http: &Http, name: &str) -> Result<String, EngineError> {
    #[derive(Deserialize)]
    struct Feed {
        channel: Channel,
    }
    #[derive(Deserialize)]
    struct Channel {
        #[serde(default)]
        item: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        title: String,
    }
    let url = endpoint(http, "https://pypi.org/rss/project/", &[name, "releases.xml"])?;
    let response = http.get(&url, "application/rss+xml, text/xml;q=0.9, */*;q=0.1")?;
    if !response.status().is_success() {
        return Err(service());
    }
    let feed: Feed = quick_xml::de::from_reader(&*super::http::body(response)?).map_err(|_| service())?;
    let versions = feed.channel.item.into_iter().map(|item| item.title);
    newest(versions.filter(|version| version_ok(version)).collect()).ok_or_else(service)
}

/// The highest final version: a repair of an older one can be out later. With
/// none in the list, the last one out, which the feed names first.
fn newest(versions: Vec<String>) -> Option<String> {
    let numbers = |version: &String| -> Option<Vec<u32>> {
        let (release, post) = version.split_once(".post").unwrap_or((version, "0"));
        let mut numbers: Vec<u32> = release
            .split('.')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        numbers.resize(8, 0);
        numbers.push(post.parse().ok()?);
        Some(numbers)
    };
    let last = versions.first().cloned();
    let finals = versions
        .into_iter()
        .filter_map(|version| Some((numbers(&version)?, version)));
    finals.max().map(|(_, version)| version).or(last)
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
    record["URL"] = json!(page);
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
        record["author"] = json!(authors);
    }
    if let Some(upload) = array(&json["urls"]).find_map(|file| text(&file["upload_time_iso_8601"]))
        && let Some(date) = issued(&upload)
    {
        record["issued"] = date;
    }
    if let Some(license) =
        text(&info["license_expression"]).or_else(|| text(&info["license"]).filter(|l| l.len() <= 64))
    {
        record["license"] = json!(license);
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
    fn the_newest_final_version_wins_over_a_later_repair_of_an_old_one() {
        let of = |versions: &[&str]| newest(versions.iter().map(|&version| version.to_owned()).collect());
        assert_eq!(of(&["3.0rc1", "1.26.5", "2.10.0", "2.9.1"]).as_deref(), Some("2.10.0"));
        assert_eq!(of(&["1.0.post1", "1.0"]).as_deref(), Some("1.0.post1"));
        assert_eq!(of(&["0.2b1", "0.1b1"]).as_deref(), Some("0.2b1"));
        assert_eq!(parse("pypi:lantern-kit==1.4.2").as_deref(), Some("lantern-kit==1.4.2"));
        for text in ["pypi:lantern-kit==", "pypi:lantern-kit==../x", "pypi:lantern-kit>=1"] {
            assert!(parse(text).is_none(), "{text}");
        }
    }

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

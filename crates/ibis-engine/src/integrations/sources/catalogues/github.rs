use super::software::{after, cff_record, endpoint, issued, name_ok, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["api.github.com", "raw.githubusercontent.com"],
    access: Access::Software { parse, read },
};

fn parse(text: &str) -> Option<String> {
    if let Some(rest) = after(text, "github:").or_else(|| after(text, "https://github.com/")) {
        let mut parts = rest.split('/');
        let owner = parts.next()?;
        let repo = parts.next()?.trim_end_matches(".git");
        let more = parts.next();
        let plain = after(text, "github:").is_some();
        return (name_ok(owner) && name_ok(repo) && (!plain || more.is_none())).then(|| format!("{owner}/{repo}"));
    }
    None
}

fn read(http: &Http, name: &str) -> Result<Value, EngineError> {
    let (owner, repo) = name.split_once('/').ok_or_else(input)?;
    let id = format!("github:{owner}/{repo}");
    let raw = endpoint(
        http,
        "https://raw.githubusercontent.com/",
        &[owner, repo, "HEAD", "CITATION.cff"],
    )?;
    let response = http.get(&raw, "text/plain")?;
    match response.status().as_u16() {
        200..=299 => {
            // A repository's own CITATION.cff says how its authors want it cited.
            if let Ok(mut record) =
                http::body(response).and_then(|bytes| cff_record(std::str::from_utf8(&bytes).map_err(|_| input())?))
            {
                if record.get("URL").is_none() {
                    record["URL"] = json!(format!("https://github.com/{owner}/{repo}"));
                }
                return normalize_record(record, &id);
            }
        }
        404 => {}
        403 | 429 => return Err(limited()),
        _ => return Err(service()),
    }
    let repository = endpoint(http, "https://api.github.com/repos/", &[owner, repo])?;
    let repository = api(http, &repository)?;
    let release = endpoint(
        http,
        "https://api.github.com/repos/",
        &[owner, repo, "releases", "latest"],
    )?;
    let release = match api(http, &release) {
        Ok(release) => Some(release),
        Err(error) if error.code == ErrorCode::NotFound => None,
        Err(error) => return Err(error),
    };
    let owner = text(&repository["owner"]["login"])
        .and_then(|login| endpoint(http, "https://api.github.com/users/", &[&login]).ok())
        .and_then(|url| api(http, &url).ok());
    project(&repository, release.as_ref(), owner.as_ref(), &id)
}

/// GitHub asks to slow down with 403 as well as 429.
fn api(http: &Http, url: &Url) -> Result<Value, EngineError> {
    let response = http.get(url, "application/vnd.github+json")?;
    if response.status().as_u16() == 403 {
        return Err(limited());
    }
    metadata_response(response)
}

/// A CSL item from a repository and, when it has one, its latest release,
/// for a repository without a `CITATION.cff`.
fn project(repository: &Value, release: Option<&Value>, owner: Option<&Value>, id: &str) -> Result<Value, EngineError> {
    let title = text(&repository["name"]).ok_or_else(service)?;
    let mut record = software(&title);
    put(&mut record, "abstract", text(&repository["description"]));
    put(&mut record, "publisher", Some("GitHub".into()));
    put(&mut record, "URL", text(&repository["html_url"]));
    if let Some(release) = release {
        put(
            &mut record,
            "version",
            text(&release["tag_name"]).map(|tag| tag.strip_prefix('v').map_or(tag.clone(), str::to_owned)),
        );
    }
    let date = release
        .and_then(|release| text(&release["published_at"]))
        .or_else(|| text(&repository["created_at"]));
    if let Some(date) = date.as_deref().and_then(issued) {
        record["issued"] = date;
    }
    let named = owner.and_then(|owner| Some((text(&owner["name"])?, owner["type"] == "Organization")));
    if let Some((name, organization)) = named {
        record["author"] = json!([if organization {
            json!({"literal": name})
        } else {
            person(&name).unwrap_or_else(|| json!({"literal": name}))
        }]);
    } else if let Some(login) = text(&repository["owner"]["login"]) {
        record["author"] = json!([{"literal": login}]);
    }
    put(
        &mut record,
        "license",
        text(&repository["license"]["spdx_id"]).filter(|spdx| spdx != "NOASSERTION"),
    );
    normalize_record(record, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_github_without_cff() {
        let repository = json!({"name":"lantern","description":"Lamps","html_url":"https://github.com/invented/lantern",
        "created_at":"2024-05-06T00:00:00Z","owner":{"login":"invented"},"license":{"spdx_id":"MIT"}});
        let release = json!({"tag_name":"v1.2.0","published_at":"2025-07-08T00:00:00Z"});
        let record = project(&repository, Some(&release), None, "github:invented/lantern").unwrap();
        assert_eq!(record["version"], "1.2.0");
        assert_eq!(record["author"], json!([{"literal":"invented"}]));
        // The owner's display name: an organization as written, a person as family and given.
        let organization = json!({"login":"invented","type":"Organization","name":"Invented Lamp Foundation"});
        let named = project(&repository, None, Some(&organization), "github:invented/lantern").unwrap();
        assert_eq!(named["author"], json!([{"literal":"Invented Lamp Foundation"}]));
        let user = json!({"login":"invented","type":"User","name":"Mira Aster"});
        let named = project(&repository, None, Some(&user), "github:invented/lantern").unwrap();
        assert_eq!(named["author"], json!([{"family":"Aster","given":"Mira"}]));
        assert_eq!(record["issued"], json!({"date-parts":[[2025,7,8]]}));
        assert_eq!(record["publisher"], "GitHub");
    }
}

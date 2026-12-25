use super::software::{after, endpoint, name_ok, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["registry.npmjs.org"],
    access: Access::Software { parse, read },
};

fn parse(text: &str) -> Option<String> {
    let name = after(text, "npm:")?;
    npm_ok(name).then(|| name.to_owned())
}

fn npm_ok(name: &str) -> bool {
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, package)| name_ok(scope) && name_ok(package)),
        None => name_ok(name),
    }
}

fn read(http: &Http, name: &str) -> Result<Value, EngineError> {
    let url = endpoint(http, "https://registry.npmjs.org/", &[name, "latest"])?;
    project(&metadata(http, &url, JSON)?, name)
}

fn npm_person(entry: &Value) -> Option<Value> {
    let name = match entry {
        Value::String(text) => text.split(['<', '(']).next().unwrap_or_default().to_owned(),
        other => text(&other["name"])?,
    };
    person(&name)
}

/// A CSL item from `https://registry.npmjs.org/NAME/latest`.
fn project(json: &Value, name: &str) -> Result<Value, EngineError> {
    let title = text(&json["name"]).ok_or_else(service)?;
    let mut record = software(&title);
    put(&mut record, "version", text(&json["version"]));
    put(&mut record, "abstract", text(&json["description"]));
    put(&mut record, "publisher", Some("npm".into()));
    put(
        &mut record,
        "URL",
        text(&json["homepage"])
            .filter(|url| url.starts_with("https://"))
            .or_else(|| Some(format!("https://www.npmjs.com/package/{title}"))),
    );
    put(
        &mut record,
        "license",
        text(&json["license"]).or_else(|| text(&json["license"]["type"])),
    );
    let mut seen = std::collections::HashSet::new();
    let mut authors = Vec::new();
    for author in std::iter::once(&json["author"])
        .chain(array(&json["contributors"]))
        .filter(|entry| !entry.is_null())
        .filter_map(npm_person)
    {
        if seen.insert(author.clone()) {
            authors.push(author);
        }
    }
    if !authors.is_empty() {
        record["author"] = json!(authors);
    }
    normalize_record(record, &format!("npm:{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npm_contributors_do_not_repeat_the_author() {
        let package = json!({"name":"dunes","author":{"name":"Mira Aster"},
            "contributors":["Tomas Vale","Mira Aster <mira@example.org>"]});
        assert_eq!(
            project(&package, "dunes").unwrap()["author"],
            json!([
                {"family":"Aster","given":"Mira"}, {"family":"Vale","given":"Tomas"}
            ])
        );
    }

    #[test]
    fn reads_npm() {
        let json = json!({"name":"@invented/lamp","version":"3.0.0","description":"A lamp","license":"ISC",
        "author":"Mira Aster <m@example.org> (https://example.org)"});
        let record = project(&json, "@invented/lamp").unwrap();
        assert_eq!(record["publisher"], "npm");
        assert_eq!(record["author"][0], json!({"family":"Aster","given":"Mira"}));
        assert_eq!(record["URL"], "https://www.npmjs.com/package/@invented/lamp");
    }
}

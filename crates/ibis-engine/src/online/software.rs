//! Citing software: a `CITATION.cff` file, or a PyPI, CRAN, npm, GitHub or
//! Zenodo record. Each source becomes one CSL item of type `software` (or
//! `dataset`, when a CFF file or a Zenodo record says so). The readers of what a
//! registry answers are pure functions of its text, so they are tested without
//! a network. Only the package name or repository goes to the registry it names,
//! and only through the online actions' transport; a local CFF file is read
//! without any request.
use super::{Http, Value, array, doi_value, input, metadata, normalize_record, not_found, service, value};
use crate::{Cancellation, Engine};
use ibis_core::contract::EngineError;
use std::path::{Path, PathBuf};
use url::Url;
use yaml_rust2::{Yaml, YamlLoader};

const MAX_TEXT: u64 = 1024 * 1024;
const JSON: &str = "application/json";
const MAX_NAME: usize = 214;

/// What a lookup text names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Source {
    Cff(PathBuf),
    Pypi(String),
    Cran(String),
    Npm(String),
    Github(String, String),
    Zenodo(String),
}

/// A software source named by `pypi:NAME`, `cran:NAME`, `npm:NAME`,
/// `github:OWNER/REPO` (or a github.com link), `zenodo:ID` (or a Zenodo record
/// link or DOI), or a path ending in `.cff`. Anything else is not software.
pub(super) fn parse(text: &str) -> Option<Source> {
    let text = text.trim();
    if text.is_empty() || text.len() > 512 {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let after = |prefix: &str| lower.starts_with(prefix).then(|| text[prefix.len()..].trim());
    if let Some(name) = after("pypi:") {
        return name_ok(name).then(|| Source::Pypi(name.to_owned()));
    }
    if let Some(name) = after("cran:") {
        return name_ok(name).then(|| Source::Cran(name.to_owned()));
    }
    if let Some(name) = after("npm:") {
        return npm_ok(name).then(|| Source::Npm(name.to_owned()));
    }
    if let Some(rest) = after("github:").or_else(|| after("https://github.com/")) {
        let mut parts = rest.split('/');
        let owner = parts.next()?;
        let repo = parts.next()?.trim_end_matches(".git");
        let more = parts.next();
        let plain = after("github:").is_some();
        return (name_ok(owner) && name_ok(repo) && (!plain || more.is_none()))
            .then(|| Source::Github(owner.to_owned(), repo.to_owned()));
    }
    if let Some(id) = after("zenodo:") {
        return digits(id).then(|| Source::Zenodo(id.to_owned()));
    }
    for prefix in ["https://zenodo.org/records/", "https://zenodo.org/record/"] {
        if let Some(rest) = after(prefix) {
            let id = rest.split(['/', '?', '#']).next()?;
            return digits(id).then(|| Source::Zenodo(id.to_owned()));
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
        return digits(&id).then_some(Source::Zenodo(id));
    }
    (lower.ends_with(".cff") && !lower.contains("://")).then(|| Source::Cff(PathBuf::from(text)))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn npm_ok(name: &str) -> bool {
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, package)| name_ok(scope) && name_ok(package)),
        None => name_ok(name),
    }
}

/// The CSL record for a software source. Only a local file avoids the online
/// actions switch.
pub(super) fn record(engine: &Engine, source: Source, cancel: &Cancellation) -> Result<Value, EngineError> {
    if let Source::Cff(path) = &source {
        return cff_file(path);
    }
    let http = &engine.online_http(cancel)?;
    match source {
        Source::Cff(_) => Err(input()),
        Source::Pypi(name) => {
            let url = endpoint(http, "https://pypi.org/pypi/", &[&name, "json"])?;
            pypi_record(&metadata(http, &url, JSON)?, &name)
        }
        Source::Cran(name) => {
            let url = endpoint(http, "https://crandb.r-pkg.org/", &[&name])?;
            cran_record(&metadata(http, &url, JSON)?, &name)
        }
        Source::Npm(name) => {
            // A scoped name keeps its `@`, with the slash encoded as one segment.
            let url = endpoint(http, "https://registry.npmjs.org/", &[&name, "latest"])?;
            npm_record(&metadata(http, &url, JSON)?, &name)
        }
        Source::Zenodo(id) => {
            let url = endpoint(http, "https://zenodo.org/api/records/", &[&id])?;
            zenodo_record(&metadata(http, &url, JSON)?, &id)
        }
        Source::Github(owner, repo) => github(http, &owner, &repo, cancel),
    }
}

fn endpoint(http: &Http, base: &str, segments: &[&str]) -> Result<Url, EngineError> {
    let mut url = Url::parse(base).map_err(|_| service())?;
    url.path_segments_mut()
        .map_err(|_| service())?
        .pop_if_empty()
        .extend(segments);
    http.endpoint(url.as_str())
}

fn cff_file(path: &Path) -> Result<Value, EngineError> {
    let file = std::fs::File::open(path).map_err(|_| not_found())?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_TEXT + 1), &mut text).map_err(|_| input())?;
    if text.len() as u64 > MAX_TEXT {
        return Err(input());
    }
    // Never the path: it can name a private folder.
    normalize_record(cff_record(&text)?, "cff:CITATION.cff")
}

fn github(http: &Http, owner: &str, repo: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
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
            if let Ok(mut record) = text_of(response).and_then(|text| cff_record(&text)) {
                if record.get("URL").is_none() {
                    record["URL"] = value!(format!("https://github.com/{owner}/{repo}"));
                }
                return normalize_record(record, &id);
            }
        }
        404 => {}
        _ => return Err(service()),
    }
    cancel.check()?;
    let repository = endpoint(http, "https://api.github.com/repos/", &[owner, repo])?;
    let repository = metadata(http, &repository, "application/vnd.github+json")?;
    cancel.check()?;
    let release = endpoint(
        http,
        "https://api.github.com/repos/",
        &[owner, repo, "releases", "latest"],
    )?;
    let release = http
        .get(&release, "application/vnd.github+json")
        .ok()
        .filter(|response| response.status().is_success())
        .and_then(|response| super::json::<Value>(response).ok());
    // The owner's display name, "Python Software Foundation" rather than "psf".
    let owner = text(&repository["owner"]["login"])
        .and_then(|login| endpoint(http, "https://api.github.com/users/", &[&login]).ok())
        .and_then(|url| http.get(&url, "application/vnd.github+json").ok())
        .filter(|response| response.status().is_success())
        .and_then(|response| super::json::<Value>(response).ok());
    github_record(&repository, release.as_ref(), owner.as_ref(), &id)
}

fn text_of(mut response: ureq::http::Response<ureq::Body>) -> Result<String, EngineError> {
    response
        .body_mut()
        .with_config()
        .limit(MAX_TEXT)
        .read_to_string()
        .map_err(|_| service())
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// One person: `Family, Given`, or exactly two words as `Given Family`;
/// anything else is kept as written so no part is guessed.
fn person(name: &str) -> Option<Value> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if let Some((family, given)) = name.split_once(',') {
        let (family, given) = (family.trim(), given.trim());
        if !family.is_empty() && !given.is_empty() && !given.contains(',') {
            return Some(value!({"family": family, "given": given}));
        }
    } else if let Some((given, family)) = name.split_once(' ')
        && !family.contains(' ')
    {
        return Some(value!({"family": family, "given": given}));
    }
    Some(value!({"literal": name}))
}

/// `2026-03-04...` as CSL date parts; the part after the date is ignored.
fn issued(text: &str) -> Option<Value> {
    let mut parts = Vec::new();
    for (at, part) in text.trim().get(..10.min(text.trim().len()))?.split('-').enumerate() {
        let number: u16 = part.parse().ok()?;
        let valid = match at {
            0 => part.len() == 4,
            1 => (1..=12).contains(&number),
            _ => (1..=31).contains(&number),
        };
        if !valid {
            break;
        }
        parts.push(number);
    }
    (!parts.is_empty()).then(|| value!({"date-parts": [parts]}))
}

fn software(title: &str) -> Value {
    value!({"type": "software", "title": title})
}

fn put(record: &mut Value, field: &str, text: Option<String>) {
    if let Some(text) = text {
        record[field] = value!(text);
    }
}

fn doi_in(urls: impl Iterator<Item = String>) -> Option<String> {
    urls.filter_map(|url| ibis_core::identifier::dois_in(&url).into_iter().next())
        .next()
}

// --- CITATION.cff -----------------------------------------------------------

fn scalar(yaml: &Yaml) -> Option<String> {
    match yaml {
        Yaml::String(text) | Yaml::Real(text) => Some(text.trim().to_owned()),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

fn cff_person(entry: &Yaml) -> Option<Value> {
    let get = |key: &str| scalar(&entry[key]);
    if let Some(family) = get("family-names") {
        let mut author = value!({"family": family});
        put(&mut author, "given", get("given-names"));
        put(&mut author, "non-dropping-particle", get("name-particle"));
        put(&mut author, "suffix", get("name-suffix"));
        return Some(author);
    }
    get("given-names")
        .or_else(|| get("name"))
        .map(|name| value!({"literal": name}))
}

/// A CSL item from the text of a `CITATION.cff`. The file's own top-level
/// reference is the software; a `preferred-citation` is left to the file's reader.
pub(super) fn cff_record(text: &str) -> Result<Value, EngineError> {
    let documents = YamlLoader::load_from_str(text).map_err(|_| input())?;
    let cff = documents.first().ok_or_else(input)?;
    let title = scalar(&cff["title"]).ok_or_else(input)?;
    let mut record = software(&title);
    if scalar(&cff["type"]).as_deref() == Some("dataset") {
        record["type"] = value!("dataset");
    }
    put(&mut record, "version", scalar(&cff["version"]));
    put(&mut record, "abstract", scalar(&cff["abstract"]));
    let doi = scalar(&cff["doi"])
        .and_then(|doi| ibis_core::identifier::public_doi(&doi))
        .or_else(|| {
            cff["identifiers"].as_vec().into_iter().flatten().find_map(|entry| {
                (scalar(&entry["type"]).as_deref() == Some("doi"))
                    .then(|| scalar(&entry["value"]).and_then(|doi| ibis_core::identifier::public_doi(&doi)))
                    .flatten()
            })
        });
    put(&mut record, "DOI", doi);
    put(
        &mut record,
        "URL",
        scalar(&cff["url"]).or_else(|| scalar(&cff["repository-code"])),
    );
    let license = match &cff["license"] {
        Yaml::Array(items) => items.first().and_then(scalar),
        other => scalar(other),
    };
    put(&mut record, "license", license);
    let authors: Vec<Value> = cff["authors"]
        .as_vec()
        .into_iter()
        .flatten()
        .filter_map(cff_person)
        .collect();
    if !authors.is_empty() {
        record["author"] = value!(authors);
    }
    if let Some(date) = scalar(&cff["date-released"]).as_deref().and_then(issued) {
        record["issued"] = date;
    }
    Ok(record)
}

// --- PyPI -------------------------------------------------------------------

/// A CSL item from `https://pypi.org/pypi/NAME/json`.
pub(super) fn pypi_record(json: &Value, name: &str) -> Result<Value, EngineError> {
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

// --- CRAN -------------------------------------------------------------------

/// The authors named `Name [aut, cre]`: those who wrote or maintain the
/// package, or everyone when no roles are given.
fn cran_authors(text: &str) -> Vec<Value> {
    // Drop `(ORCID or comment)` and `<email>` parts and line breaks.
    let mut clean = String::new();
    let mut depth = 0_u32;
    for c in text.chars() {
        match c {
            '(' | '<' => depth += 1,
            ')' | '>' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '\n' | '\r' => clean.push(' '),
            _ => clean.push(c),
        }
    }
    let mut people = Vec::new();
    let mut rest = clean.as_str();
    while !rest.is_empty() {
        let (names, roles, next) = match (rest.find('['), rest.find(']')) {
            (Some(open), Some(close)) if open < close => {
                (&rest[..open], Some(&rest[open + 1..close]), &rest[close + 1..])
            }
            _ => (rest, None, ""),
        };
        let wrote = roles.is_none_or(|roles| roles.split(',').any(|role| matches!(role.trim(), "aut" | "cre")));
        // Without roles, a comma or "and" can separate several names.
        let names: Vec<&str> = if roles.is_some() {
            vec![names.trim().trim_start_matches([',', ' ']).trim_start_matches("and ")]
        } else {
            names.split([',', '&']).collect()
        };
        if wrote {
            people.extend(names.into_iter().filter_map(person));
        }
        rest = next.trim_start_matches([',', ' ']);
    }
    people
}

/// The authors and maintainer an R `Authors@R` field lists:
/// `c(person("Given", "Family", role = c("aut", "cre")), ...)`. A person
/// with no role is an author, as R reads it.
fn authors_r(text: &str) -> Vec<Value> {
    let mut people = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("person(") {
        rest = &rest[start + "person(".len()..];
        let (arguments, after) = call_arguments(rest);
        rest = after;
        let mut given = None;
        let mut family = None;
        let mut roles = None;
        for (index, argument) in arguments.iter().enumerate() {
            let (name, value) = match argument.split_once('=') {
                Some((name, value)) if !name.contains('"') => (Some(name.trim()), value.trim()),
                _ => (None, argument.trim()),
            };
            let strings = r_strings(value);
            match name.or(match index {
                0 => Some("given"),
                1 => Some("family"),
                4 => Some("role"),
                _ => None,
            }) {
                Some("given" | "first") => given = Some(strings.join(" ")),
                Some("family" | "last") => family = Some(strings.join(" ")),
                Some("role") => roles = Some(strings),
                _ => {}
            }
        }
        if !roles.is_none_or(|roles| roles.iter().any(|role| role == "aut" || role == "cre")) {
            continue;
        }
        let given = given.filter(|given| !given.is_empty());
        let family = family.filter(|family| !family.is_empty());
        people.extend(match (family, given) {
            (Some(family), Some(given)) => Some(value!({"family": family, "given": given})),
            (Some(name), None) | (None, Some(name)) => Some(value!({"literal": name})),
            (None, None) => None,
        });
    }
    people
}

/// The top-level arguments of a call whose `(` was just read, and the text after its `)`.
fn call_arguments(text: &str) -> (Vec<&str>, &str) {
    let mut arguments = Vec::new();
    let (mut depth, mut quoted, mut start) = (0_u32, false, 0);
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' => depth += 1,
            ')' if depth == 0 => {
                arguments.push(&text[start..at]);
                return (arguments, &text[at + 1..]);
            }
            ')' => depth -= 1,
            ',' if depth == 0 => {
                arguments.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    (arguments, "")
}

/// The quoted strings in an R value: `"aut"` or `c("aut", "cre")`.
fn r_strings(value: &str) -> Vec<String> {
    value
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// A CSL item from `https://crandb.r-pkg.org/NAME`. Every CRAN package has a DOI
/// of the form `10.32614/CRAN.package.NAME`.
pub(super) fn cran_record(json: &Value, name: &str) -> Result<Value, EngineError> {
    let title = text(&json["Package"]).ok_or_else(service)?;
    let mut record = software(&text(&json["Title"]).unwrap_or_else(|| title.clone()));
    put(&mut record, "version", text(&json["Version"]));
    put(
        &mut record,
        "abstract",
        text(&json["Description"]).map(|d| d.split_whitespace().collect::<Vec<_>>().join(" ")),
    );
    put(
        &mut record,
        "publisher",
        Some("Comprehensive R Archive Network (CRAN)".into()),
    );
    record["URL"] = value!(format!("https://CRAN.R-project.org/package={title}"));
    record["DOI"] = value!(format!("10.32614/CRAN.package.{title}"));
    // `Authors@R` names each part of each name; `Author` is free text.
    let authors = text(&json["Authors@R"])
        .map(|text| authors_r(&text))
        .filter(|authors| !authors.is_empty())
        .unwrap_or_else(|| cran_authors(&text(&json["Author"]).unwrap_or_default()));
    if !authors.is_empty() {
        record["author"] = value!(authors);
    }
    if let Some(date) = text(&json["Date/Publication"])
        .or_else(|| text(&json["Packaged"]))
        .as_deref()
        .and_then(issued)
    {
        record["issued"] = date;
    }
    normalize_record(record, &format!("cran:{name}"))
}

// --- npm --------------------------------------------------------------------

fn npm_person(entry: &Value) -> Option<Value> {
    let name = match entry {
        Value::String(text) => text.split(['<', '(']).next().unwrap_or_default().to_owned(),
        other => text(&other["name"])?,
    };
    person(&name)
}

/// A CSL item from `https://registry.npmjs.org/NAME/latest`.
pub(super) fn npm_record(json: &Value, name: &str) -> Result<Value, EngineError> {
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
    let authors: Vec<Value> = std::iter::once(&json["author"])
        .chain(array(&json["contributors"]))
        .filter(|entry| !entry.is_null())
        .filter_map(npm_person)
        .collect();
    if !authors.is_empty() {
        record["author"] = value!(authors);
    }
    normalize_record(record, &format!("npm:{name}"))
}

// --- GitHub -----------------------------------------------------------------

/// A CSL item from a repository and, when it has one, its latest release,
/// for a repository without a `CITATION.cff`.
pub(super) fn github_record(
    repository: &Value,
    release: Option<&Value>,
    owner: Option<&Value>,
    id: &str,
) -> Result<Value, EngineError> {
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
        record["author"] = value!([if organization {
            value!({"literal": name})
        } else {
            person(&name).unwrap_or_else(|| value!({"literal": name}))
        }]);
    } else if let Some(login) = text(&repository["owner"]["login"]) {
        record["author"] = value!([{"literal": login}]);
    }
    put(
        &mut record,
        "license",
        text(&repository["license"]["spdx_id"]).filter(|spdx| spdx != "NOASSERTION"),
    );
    normalize_record(record, id)
}

// --- Zenodo -----------------------------------------------------------------

/// A CSL item from `https://zenodo.org/api/records/ID`.
pub(super) fn zenodo_record(json: &Value, id: &str) -> Result<Value, EngineError> {
    let meta = &json["metadata"];
    let title = text(&meta["title"]).ok_or_else(service)?;
    let mut record = software(&title);
    record["type"] = value!(match meta["resource_type"]["type"].as_str() {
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
        record["author"] = value!(authors);
    }
    if let Some(date) = text(&meta["publication_date"]).as_deref().and_then(issued) {
        record["issued"] = date;
    }
    put(&mut record, "license", text(&meta["license"]["id"]));
    normalize_record(record, &format!("zenodo:{id}"))
}

#[cfg(test)]
#[path = "software_tests.rs"]
mod tests;

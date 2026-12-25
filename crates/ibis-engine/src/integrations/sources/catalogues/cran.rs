use super::software::{endpoint, issued, person, put, software, text};
use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    hosts: &["crandb.r-pkg.org"],
    access: Access::Software { parse, read },
};

fn parse(text: &str) -> Option<String> {
    super::software::package(text, "cran:")
}

fn read(http: &Http, name: &str) -> Result<Value, EngineError> {
    let url = endpoint(http, "https://crandb.r-pkg.org/", &[name])?;
    project(&metadata(http, &url, JSON)?, name)
}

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
            names.split(" and ").flat_map(|part| part.split([',', '&'])).collect()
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
            (Some(family), Some(given)) => Some(json!({"family": family, "given": given})),
            (Some(name), None) | (None, Some(name)) => Some(json!({"literal": name})),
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
fn project(json: &Value, name: &str) -> Result<Value, EngineError> {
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
    record["URL"] = json!(format!("https://CRAN.R-project.org/package={title}"));
    record["DOI"] = json!(format!("10.32614/CRAN.package.{title}"));
    // `Authors@R` names each part of each name; `Author` is free text.
    let authors = text(&json["Authors@R"])
        .map(|text| authors_r(&text))
        .filter(|authors| !authors.is_empty())
        .unwrap_or_else(|| cran_authors(&text(&json["Author"]).unwrap_or_default()));
    if !authors.is_empty() {
        record["author"] = json!(authors);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cran_and_separates_authors_without_roles() {
        assert_eq!(
            json!(cran_authors("Mira Aster, Tomas Vale and Ada Fen")),
            json!([
                {"family":"Aster","given":"Mira"}, {"family":"Vale","given":"Tomas"}, {"family":"Fen","given":"Ada"}
            ])
        );
    }

    #[test]
    fn reads_cran() {
        let json = json!({"Package":"glowplot","Title":"Plot Glows","Version":"0.3.1",
        "Author":"Mira Aster [aut, cre] (ORCID), Tomas Vale [aut], Invented Co [cph, fnd]",
        "Date/Publication":"2026-01-09 08:30:03 UTC"});
        let record = project(&json, "glowplot").unwrap();
        assert_eq!(record["DOI"], "10.32614/CRAN.package.glowplot");
        assert_eq!(record["author"].as_array().unwrap().len(), 2);
        assert_eq!(record["author"][0], json!({"family":"Aster","given":"Mira"}));
        assert_eq!(record["issued"], json!({"date-parts":[[2026,1,9]]}));
        assert_eq!(record["title"], "Plot Glows");
    }

    #[test]
    fn reads_cran_authors_r_with_every_part_of_each_name() {
        let json = json!({"Package":"glowplot","Title":"Plot Glows","Author":"ignored [aut]",
        "Authors@R":"c(\nperson(\"Mira Lin\", \"Aster\", , \"m@example.org\", role = c(\"aut\", \"cre\"),\ncomment = c(ORCID = \"0000-0000-0000-0000\")),\nperson(\"Teun\", \"van den Vale\", role = \"aut\"),\nperson(c(\"Ada\", \"M.\"), \"Fen\"),\nperson(\"Rui\", \"Lan\", role = \"ctb\"),\nperson(\"Invented, Co\", role = c(\"cph\", \"fnd\")))"});
        let record = project(&json, "glowplot").unwrap();
        assert_eq!(
            record["author"],
            json!([
                {"family":"Aster","given":"Mira Lin"},
                {"family":"van den Vale","given":"Teun"},
                {"family":"Fen","given":"Ada M."}
            ])
        );
    }
}

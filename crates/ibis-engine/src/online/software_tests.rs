use super::*;
use serde_json::json;

#[test]
fn names_a_source() {
    assert_eq!(parse("pypi:lantern-kit"), Some(Source::Pypi("lantern-kit".into())));
    assert_eq!(parse("cran:glowplot"), Some(Source::Cran("glowplot".into())));
    assert_eq!(parse("npm:@invented/lamp"), Some(Source::Npm("@invented/lamp".into())));
    assert_eq!(
        parse("github:invented/lantern"),
        Some(Source::Github("invented".into(), "lantern".into()))
    );
    assert_eq!(
        parse("https://github.com/invented/lantern.git"),
        Some(Source::Github("invented".into(), "lantern".into()))
    );
    assert_eq!(parse("zenodo:1234567"), Some(Source::Zenodo("1234567".into())));
    assert_eq!(
        parse("https://zenodo.org/records/1234567"),
        Some(Source::Zenodo("1234567".into()))
    );
    assert_eq!(parse("10.5281/zenodo.1234567"), Some(Source::Zenodo("1234567".into())));
    assert_eq!(parse("CITATION.cff"), Some(Source::Cff("CITATION.cff".into())));
    assert_eq!(parse("10.5555/invented"), None);
    assert_eq!(parse("pypi:../x"), None);
    assert_eq!(parse("npm:@scope"), None);
}

#[test]
fn reads_cff() {
    let record = cff_record(
        "cff-version: 1.2.0\ntitle: Lantern Kit\nversion: 2.0\ndoi: 10.5555/lantern.7\n\
         date-released: 2026-03-04\nrepository-code: https://example.org/lantern\n\
         license: MIT\nauthors:\n  - family-names: Vale\n    given-names: Tomas\n  - name: Invented Lab\n",
    )
    .unwrap();
    assert_eq!(record["type"], "software");
    assert_eq!(record["version"], "2.0");
    assert_eq!(record["DOI"], "10.5555/lantern.7");
    assert_eq!(record["URL"], "https://example.org/lantern");
    assert_eq!(record["issued"], json!({"date-parts":[[2026,3,4]]}));
    assert_eq!(record["author"][0], json!({"family":"Vale","given":"Tomas"}));
    assert_eq!(record["author"][1], json!({"literal":"Invented Lab"}));
    let by_identifier = cff_record("title: T\nidentifiers:\n  - type: doi\n    value: 10.5555/x.1\n").unwrap();
    assert_eq!(by_identifier["DOI"], "10.5555/x.1");
    assert!(cff_record("version: 1\n").is_err());
}

#[test]
fn reads_pypi() {
    let json = json!({"info":{"name":"lantern-kit","version":"1.4.2","summary":"Invented lamps",
        "author":"Mira Aster, Tomas Vale","license_expression":"MIT"},
        "urls":[{"upload_time_iso_8601":"2026-02-01T10:00:00Z"}]});
    let record = pypi_record(&json, "lantern-kit").unwrap();
    assert_eq!(record["type"], "software");
    assert_eq!(record["version"], "1.4.2");
    assert_eq!(record["publisher"], "Python Package Index (PyPI)");
    assert_eq!(record["URL"], "https://pypi.org/project/lantern-kit/1.4.2/");
    assert_eq!(record["author"][1], json!({"family":"Vale","given":"Tomas"}));
    assert_eq!(record["issued"], json!({"date-parts":[[2026,2,1]]}));
    assert_eq!(record["id"], "pypi:lantern-kit");
}

#[test]
fn reads_cran() {
    let json = json!({"Package":"glowplot","Title":"Plot Glows","Version":"0.3.1",
        "Author":"Mira Aster [aut, cre] (ORCID), Tomas Vale [aut], Invented Co [cph, fnd]",
        "Date/Publication":"2026-01-09 08:30:03 UTC"});
    let record = cran_record(&json, "glowplot").unwrap();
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
    let record = cran_record(&json, "glowplot").unwrap();
    assert_eq!(
        record["author"],
        json!([
            {"family":"Aster","given":"Mira Lin"},
            {"family":"van den Vale","given":"Teun"},
            {"family":"Fen","given":"Ada M."}
        ])
    );
}

#[test]
fn reads_npm() {
    let json = json!({"name":"@invented/lamp","version":"3.0.0","description":"A lamp","license":"ISC",
        "author":"Mira Aster <m@example.org> (https://example.org)"});
    let record = npm_record(&json, "@invented/lamp").unwrap();
    assert_eq!(record["publisher"], "npm");
    assert_eq!(record["author"][0], json!({"family":"Aster","given":"Mira"}));
    assert_eq!(record["URL"], "https://www.npmjs.com/package/@invented/lamp");
}

#[test]
fn reads_github_without_cff() {
    let repository = json!({"name":"lantern","description":"Lamps","html_url":"https://github.com/invented/lantern",
        "created_at":"2024-05-06T00:00:00Z","owner":{"login":"invented"},"license":{"spdx_id":"MIT"}});
    let release = json!({"tag_name":"v1.2.0","published_at":"2025-07-08T00:00:00Z"});
    let record = github_record(&repository, Some(&release), None, "github:invented/lantern").unwrap();
    assert_eq!(record["version"], "1.2.0");
    assert_eq!(record["author"], json!([{"literal":"invented"}]));
    // The owner's display name: an organization as written, a person as family and given.
    let organization = json!({"login":"invented","type":"Organization","name":"Invented Lamp Foundation"});
    let named = github_record(&repository, None, Some(&organization), "github:invented/lantern").unwrap();
    assert_eq!(named["author"], json!([{"literal":"Invented Lamp Foundation"}]));
    let user = json!({"login":"invented","type":"User","name":"Mira Aster"});
    let named = github_record(&repository, None, Some(&user), "github:invented/lantern").unwrap();
    assert_eq!(named["author"], json!([{"family":"Aster","given":"Mira"}]));
    assert_eq!(record["issued"], json!({"date-parts":[[2025,7,8]]}));
    assert_eq!(record["publisher"], "GitHub");
}

#[test]
fn reads_zenodo() {
    let json = json!({"doi":"10.5281/zenodo.1234567","links":{"self_html":"https://zenodo.org/records/1234567"},
        "metadata":{"title":"Lantern Kit","version":"v2","publication_date":"2026-03-04",
        "resource_type":{"type":"software"},"creators":[{"name":"Vale, Tomas"}]}});
    let record = zenodo_record(&json, "1234567").unwrap();
    assert_eq!(record["type"], "software");
    assert_eq!(record["DOI"], "10.5281/zenodo.1234567");
    assert_eq!(record["author"][0], json!({"family":"Vale","given":"Tomas"}));
    assert_eq!(record["publisher"], "Zenodo");
}

#[test]
fn a_cff_file_is_read_without_the_network() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("CITATION.cff");
    std::fs::write(&path, "title: Lantern Kit\nversion: 1\n").unwrap();
    let record = cff_file(&path).unwrap();
    assert_eq!(record["id"], "cff:CITATION.cff");
    assert!(cff_file(&dir.path().join("none.cff")).is_err());
}

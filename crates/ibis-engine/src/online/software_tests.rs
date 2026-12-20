use super::*;
use serde_json::json;

#[test]
fn rejects_invalid_names() {
    for text in ["pypi:../x", "npm:@scope", "10.5555/invented", "github:owner/repo/extra"] {
        assert!(parse(text).is_none(), "{text}");
    }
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
fn a_cff_file_is_read_without_the_network() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("CITATION.cff");
    std::fs::write(&path, "title: Lantern Kit\nversion: 1\n").unwrap();
    let record = cff_file(&path).unwrap();
    assert_eq!(record["id"], "cff:CITATION.cff");
    assert!(cff_file(&dir.path().join("none.cff")).is_err());
}

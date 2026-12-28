use super::*;

/// `later-citing` came out in 2020 and lists `later-withdrawn`, withdrawn in 2018.
pub(super) fn reply(path: &str) -> Option<String> {
    let message = match path.strip_prefix("/works/10.5555/later-")? {
        "citing" => json!({
            "DOI": "10.5555/later-citing", "published": {"date-parts": [[2020, 3, 5]]},
            "reference": [{"key": "one", "DOI": "10.5555/later-withdrawn", "doi-asserted-by": "publisher"}],
        }),
        "withdrawn" => json!({
            "DOI": "10.5555/later-withdrawn", "published": {"date-parts": [[2015]]},
            "updated-by": [{
                "type": "retraction", "source": "retraction-watch", "DOI": "10.5555/later-notice",
                "updated": {"date-parts": [[2018, 1, 2]]},
            }],
        }),
        _ => return None,
    };
    Some(json!({ "message": message }).to_string())
}

#[test]
fn a_later_citation_is_found_without_asking_about_any_other_work() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = folder.path().canonicalize().unwrap().join("invented.md");
    let check = |text: &str| {
        std::fs::write(&document, text).unwrap();
        let from = server.requests.lock().unwrap().len();
        let params = json!({"target":{"scope":"manuscript","document":document}});
        let found = dispatch(&engine, Method::RetractionCheck, params);
        let asked: Vec<_> = server.requests.lock().unwrap()[from..]
            .iter()
            .map(|request| request.line.split(' ').nth(1).unwrap().to_owned())
            .collect();
        (found, asked)
    };
    let citing = "/works/10.5555/later-citing";
    let withdrawn = "/works/10.5555/later-withdrawn";

    // Nobody has asked about the withdrawn work, so nothing is claimed.
    let (found, asked) = check("See 10.5555/later-citing.");
    assert!(found.get("later_citations").is_none(), "{found}");
    assert_eq!(asked, [citing]);

    let (found, asked) = check("See 10.5555/later-citing and 10.5555/later-withdrawn.");
    let later = |direct: bool| {
        json!([{
            "doi": "10.5555/later-citing", "published": "2020-03-05",
            "cites": "10.5555/later-withdrawn", "withdrawn": "2018-01-02", "cited_directly": direct,
        }])
    };
    assert_eq!(found["later_citations"], later(true));
    assert_eq!(asked, [citing, withdrawn]);

    // The check just kept names it once the document cites it only through the paper.
    let (found, asked) = check("See 10.5555/later-citing.");
    assert_eq!(found["later_citations"], later(false));
    assert_eq!(asked, [citing]);
}

use super::*;
use crate::online::new_works::{baseline, find, today};

/// Two known references, `nw-bulk-N`, which is work 8000 + N, and `nw-many`, which 101 works have.
pub(super) fn reply(path: &str, target: &str) -> Option<(&'static str, String)> {
    if path != "/works" {
        return None;
    }
    let query = Url::parse(&format!("https://api.openalex.org{target}")).unwrap();
    let filter = query
        .query_pairs()
        .find_map(|(name, value)| (name == "filter").then(|| value.into_owned()))?;
    if let Some(dois) = filter.strip_prefix("doi:") {
        let known = |link: &str| {
            let doi = link.strip_prefix("https://doi.org/").unwrap();
            let (id, title) = match doi {
                "10.5555/nw-one" => (901, "Invented tides"),
                "10.5555/nw-two" => (902, "Invented lamps"),
                _ => (
                    8000 + doi.strip_prefix("10.5555/nw-bulk-")?.parse::<usize>().ok()?,
                    "Invented bulk",
                ),
            };
            Some(json!({"id":format!("https://openalex.org/W{id}"),"doi":link,"title":title}))
        };
        let mut results: Vec<_> = dois.split('|').filter_map(known).collect();
        let many = "https://doi.org/10.5555/nw-many";
        if dois.split('|').any(|link| link == many) {
            let copy = |id| json!({"id":format!("https://openalex.org/W{id}"),"doi":many,"title":"Invented copies"});
            results.extend((7000..7101).map(copy));
        }
        return Some(("200 OK", json!({ "results": results }).to_string()));
    }
    if !filter.starts_with("cites:") || !filter.contains(",from_publication_date:") {
        return None;
    }
    if filter.contains("W8055") {
        return Some(("429 Too Many Requests", String::new()));
    }
    let work = |id: usize, doi: Option<&str>, date: &str, cites: &[usize]| {
        json!({
            "id": format!("https://openalex.org/W{id}"),
            "doi": doi.map(|doi| format!("https://doi.org/{doi}")),
            "title": format!("Invented work {id}"),
            "publication_date": date,
            "primary_location": {"source": {"display_name": "Invented Letters"}},
            "referenced_works": cites.iter().map(|id| format!("https://openalex.org/W{id}")).collect::<Vec<_>>(),
        })
    };
    let tomorrow = today().tomorrow().unwrap().to_string();
    let results = [
        work(911, None, "2026-05-01", &[901]),
        work(912, Some("10.5555/nw-both"), "2026-03-01", &[901, 902, 901]),
        work(913, None, "2026-06-01", &[902, 8001]),
        // Too old, though it shares both.
        work(914, None, "2019-01-01", &[901, 902]),
        // Shares nothing Ibis asked about.
        work(915, None, "2026-05-02", &[999]),
        // The draft cites it already.
        work(902, Some("10.5555/nw-two"), "2026-04-01", &[901]),
        // Not published yet.
        work(916, None, "9999-01-01", &[901]),
        work(917, None, &tomorrow, &[901]),
    ];
    let count = if filter.contains("W8000") || filter.contains("W7") {
        1000
    } else {
        results.len()
    };
    Some(("200 OK", json!({"meta":{"count":count},"results":results}).to_string()))
}

fn allowed(server: &Server) -> Http {
    let services = [OnlineService::Openalex].into();
    server.http().allowing(&Cancellation::default(), services, None)
}

#[test]
fn new_works_rank_by_shared_references_and_send_only_public_identifiers() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("invented.bib");
    std::fs::write(
        &library,
        "@article{private-key, title={Private title}, doi={10.5555/nw-one}}\n",
    )
    .unwrap();
    engine.open_file(&library, &Cancellation::default()).unwrap();
    let document = folder.path().canonicalize().unwrap().join("private-draft.md");
    std::fs::write(
        &document,
        "Private words [@private-key].\n\nhttps://doi.org/10.5555/nw-two\n\nhttps://doi.org/10.5555/nw-unknown\n",
    )
    .unwrap();
    let result = dispatch(
        &engine,
        Method::NewWorks,
        json!({"document":document,"since":"2026-01-01","label":"  Private label "}),
    );
    let ids: Vec<_> = result["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|work| work["id"].as_str().unwrap().rsplit('/').next().unwrap())
        .collect();
    assert_eq!(ids, ["W912", "W913", "W911"]);
    assert_eq!(
        result["works"][0]["shared"],
        json!([
            {"doi":"10.5555/nw-one","title":"Invented tides"},
            {"doi":"10.5555/nw-two","title":"Invented lamps"}
        ])
    );
    assert_eq!(result["label"], "Private label");
    assert_eq!(result["compared"], 2);
    assert_eq!(result["unknown"], json!(["10.5555/nw-unknown"]));
    assert_eq!(result["complete"], true);

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        let sent = format!("{}{}", request.line, request.headers).to_lowercase();
        assert!(!sent.contains("private"), "{sent}");
        assert!(request.body.is_empty());
    }
}

#[test]
fn new_works_refuse_a_bad_date_and_need_no_request_without_a_doi() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("invented.bib");
    std::fs::write(&library, "@book{lamp, title={Invented lamp}}\n").unwrap();
    engine.open_file(&library, &Cancellation::default()).unwrap();
    let document = folder.path().canonicalize().unwrap().join("draft.md");
    std::fs::write(&document, "Read [@lamp].\n").unwrap();
    assert_eq!(baseline(&today().to_string()), Some(today().to_string()));
    let tomorrow = today().tomorrow().unwrap().to_string();
    for since in ["", "soon", "2026-02-30", "9999-01-01", tomorrow.as_str()] {
        let params = json!({"document":document,"since":since});
        let refused = engine.dispatch(Method::NewWorks, &params, &Cancellation::default());
        assert_eq!(refused.unwrap_err().code, ErrorCode::BadInput, "{since}");
    }
    let result = dispatch(
        &engine,
        Method::NewWorks,
        json!({"document":document,"since":"2026-01-01"}),
    );
    assert_eq!(result["label"], "draft.md");
    assert_eq!(result["compared"], 0);
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn new_works_keep_partial_results_within_a_bounded_number_of_requests() {
    let since = "2026-01-01".parse().unwrap();
    let cancel = Cancellation::default();
    let bulk = |count: usize| -> Vec<String> { (0..count).map(|at| format!("10.5555/nw-bulk-{at}")).collect() };

    // 130 DOIs: 100 are asked about, in two requests. The first batch of works has more than
    // two pages, and OpenAlex then asks to slow down.
    let server = Server::new();
    let mut dois = bulk(130);
    dois.insert(0, "10.5555/nw|odd".into());
    let found = find(&allowed(&server), &dois, since, &cancel).unwrap();
    let found =
        json!({"works":found.works.len(),"compared":found.compared,"left":found.not_checked,"all":found.complete});
    assert_eq!(found, json!({"works":1,"compared":100,"left":31,"all":false}));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests.iter().all(|request| !request.line.contains("odd")));
    drop(requests);

    // With no answer at all there is nothing to show, so the reason is said.
    let server = Server::new();
    let refused = find(&allowed(&server), &bulk(60)[55..56], since, &cancel);
    assert_eq!(refused.err().unwrap().reason, Some(ErrorReason::OnlineLimited));
}

#[test]
fn new_works_stay_within_six_requests_when_openalex_has_one_doi_many_times() {
    let server = Server::new();
    let mut dois = vec!["10.5555/nw-many".to_owned(), "10.5555/nw-one".to_owned()];
    dois.extend((0..49).map(|at| format!("10.5555/nw-none-{at}")));
    let since = "2026-01-01".parse().unwrap();
    let found = find(&allowed(&server), &dois, since, &Cancellation::default()).unwrap();
    // The first reply was cut off, so the 48 DOIs it didn't have may still be known.
    let said = json!({"compared":found.compared,"left":found.not_checked,"all":found.complete});
    assert_eq!(said, json!({"compared":2,"left":48,"all":false}));
    // The copies don't crowd out the other reference.
    assert_eq!(found.works.len(), 3);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 6);
    assert!(requests.iter().any(|request| request.line.contains("W901")));
}

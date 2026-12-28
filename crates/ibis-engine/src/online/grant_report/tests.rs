use super::*;
use crate::online::grant_report::Report;

fn report(text: &str) -> Report {
    Report::of(&text.lines().map(str::to_owned).collect::<Vec<_>>())
}

fn paper(title: &str, family: &str) -> ibis_core::contract::Csl {
    serde_json::from_value(json!({"title":title,"author":[{"family":family}],"DOI":"10.5555/tide"})).unwrap()
}

#[test]
fn a_paper_is_in_a_report_by_its_doi_or_its_title_and_not_by_words_that_only_look_alike() {
    let long = paper("Tide clocks of an invented harbour", "Vale");
    for (text, there) in [
        ("https://doi.org/10.5555/TIDE.", true),
        ("doi = {10.5555/tide},", true),
        ("10.5555/tide-pools and 10.5555/tide.2", false),
        ("Tide clocks of an\ninvented harbour.", true),
        ("title = {{T}ide Clocks of an {I}nvented Harbour}", true),
        ("Tide clocks of an old harbour", false),
    ] {
        assert_eq!(report(text).has("10.5555/tide", &long), there, "{text}");
    }
    let short = paper("Tides", "Vale");
    for (text, there) in [
        ("The tides rose.", false),
        ("Vale M. Tides. Invented Waters, 2024.", true),
    ] {
        assert_eq!(report(text).has("10.5555/tide", &short), there, "{text}");
    }
}

#[test]
fn a_paper_left_out_of_a_grant_report_is_named() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("private.bib");
    let quay = "@article{quay, author={Fen, Rui}, title={The invented quay}, year={2024}, doi={10.5555/QUAY}}\n";
    std::fs::write(&library, quay).unwrap();
    engine.open_file(&library, &Cancellation::default()).unwrap();
    let document = folder.path().canonicalize().unwrap().join("private-report.md");
    let ask = |text: &str, grant: &str| {
        std::fs::write(&document, text).unwrap();
        let params = json!({"document":document,"grant":grant});
        dispatch(&engine, Method::GrantReport, params)
    };
    let text =
        "Private results [@quay] and [@unknown].\n\n1. Moss A. An invented\n   tide. 2025.\n2. doi:10.5555/mist\n";
    let found = ask(text, "AB-42");
    assert_eq!(found["listed"], 4);
    assert_eq!(found["missing"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found["missing"][0]["doi"], "10.5555/unnamed");
    assert_eq!(found["missing"][0]["title"], "Tide readings");
    assert_eq!(found["unresolved_citations"], 1);
    assert_eq!(found["complete"], true);
    assert_eq!(std::fs::read_to_string(&document).unwrap(), text);

    let all = ask(&format!("{text}3. https://doi.org/10.5555/unnamed\n"), "grant:AB-42");
    assert_eq!(all["missing"], json!([]));
    let funder = ask("Nothing yet.\n", "AB-42 funder:10.13039/999992");
    assert_eq!(funder["missing"].as_array().unwrap().len(), 1);
    assert_eq!(funder["missing"][0]["grants"][0]["funder"], "Mist Fund");
    // A number no paper names is an answer, not a failure.
    assert_eq!(ask(text, "AB-042")["listed"], 0);

    for request in server.requests.lock().unwrap().iter() {
        let sent = format!("{}{}", request.line, request.headers).to_lowercase();
        assert!(sent.contains("award.number") && !sent.contains("private"), "{sent}");
        assert!(request.body.is_empty());
    }
}

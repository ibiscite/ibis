use super::*;
use crate::Method;
use crate::home::tests::{Fixture, offer};
use crate::online::tests::{Server, dispatch};
use ibis_core::contract::home::*;
use serde_json::json;
use std::fs;
use url::Url;

fn openalex() -> Server {
    Server::answering(|target, _, _| reply(target).map(Some))
}

/// Two known references, `nw-bulk-N`, which is work 8000 + N, and `nw-many`, which 101 works have.
fn reply(target: &str) -> Option<(&'static str, String)> {
    if !target.starts_with("/works?") {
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
    let server = openalex();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("invented.bib");
    std::fs::write(
        &library,
        "@article{private-key, title={Private title}, doi={10.5555/nw-one}}\n",
    )
    .unwrap();
    engine.open_file(&library, &Cancellation::default()).unwrap();
    let document = ibis_sources::real_path(folder.path()).unwrap().join("private-draft.md");
    std::fs::write(
        &document,
        "Private words [@private-key].\n\nhttps://doi.org/10.5555/nw-two\n\nhttps://doi.org/10.5555/nw-unknown\n",
    )
    .unwrap();
    let result = dispatch(
        &engine,
        Method::Ability,
        json!({"id":ABILITY.id,"document":document,"answers":{"since":"2026-01-01","label":"  Private label "}}),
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
fn new_works_keep_partial_results_within_a_bounded_number_of_requests() {
    let since = "2026-01-01".parse().unwrap();
    let cancel = Cancellation::default();
    let bulk = |count: usize| -> Vec<String> { (0..count).map(|at| format!("10.5555/nw-bulk-{at}")).collect() };

    // 130 DOIs: 100 are asked about, in two requests. The first batch of works has more than
    // two pages, and OpenAlex then asks to slow down.
    let server = openalex();
    let mut dois = bulk(130);
    dois.insert(0, "10.5555/nw|odd".into());
    let found = find(&allowed(&server), &dois, &asked(&dois), since, &cancel).unwrap();
    let found =
        json!({"works":found.works.len(),"compared":found.compared,"left":found.not_checked,"all":found.complete});
    assert_eq!(found, json!({"works":1,"compared":100,"left":31,"all":false}));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests.iter().all(|request| !request.line.contains("odd")));
    assert!(requests.iter().all(|request| !request.line.contains("nw-bulk-100")));
    drop(requests);

    // With no answer at all there is nothing to show, so the reason is said.
    let server = openalex();
    let dois = &bulk(60)[55..56];
    let refused = find(&allowed(&server), dois, &asked(dois), since, &cancel);
    assert_eq!(refused.err().unwrap().reason, Some(ErrorReason::OnlineLimited));
}

#[test]
fn no_request_when_the_service_or_all_online_actions_are_off() {
    let server = openalex();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let document = ibis_sources::real_path(folder.path()).unwrap().join("private.md");
    fs::write(&document, "https://doi.org/10.5555/nw-one").unwrap();
    let params = json!({"id":ABILITY.id,"document":document,"answers":{"since":"2026-01-31"}});
    for (settings, reason) in [
        (r#"{"online_actions":false}"#, ErrorReason::OnlineActionsOff),
        (
            r#"{"online_actions":true,"online_services":["crossref"]}"#,
            ErrorReason::OnlineServiceOff,
        ),
    ] {
        fs::write(folder.path().join("settings.json"), settings).unwrap();
        let error = engine
            .dispatch(Method::Ability, &params, &Cancellation::default())
            .unwrap_err();
        assert_eq!(error.reason, Some(reason));
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn a_document_report_shows_what_leaves_before_it_looks_for_new_works() {
    let server = openalex();
    let mut fixture = Fixture::with_server(&server);
    let path = fixture.path("private-draft.md");
    fs::write(&path, "See https://doi.org/10.5555/nw-one and [@lantern2026].\n").unwrap();
    let offered = |report: &HomeReport| {
        let mut actions = report.actions.iter();
        actions.find(|action| action.label_id == "new-works-title").cloned()
    };
    for off in [
        r#"{"online_actions":false}"#,
        r#"{"online_actions":true,"online_services":["crossref"]}"#,
    ] {
        fs::write(&fixture.settings, off).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        assert!(offered(&report).is_none(), "{off}");
    }
    let on = r#"{"online_actions":true,"online_services":["openalex"]}"#;
    fs::write(&fixture.settings, on).unwrap();
    let empty = fixture.path("without-dois.md");
    fs::write(&empty, "An invented draft without identifiers.").unwrap();
    assert!(offered(&fixture.report(HomeWork::CheckDocumentLocal { path: empty })).is_none());
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let values = |label: &str, since: &str| {
        [("label", label), ("since", since)]
            .map(|(id, value)| RecordValue {
                id: id.into(),
                value: value.into(),
            })
            .to_vec()
    };
    // Nothing is searched for before the DOIs have been shown.
    let early = fixture.run(HomeWork::Answered {
        offer: offer(&offered(&report).unwrap()),
        values: values("", "2026-01-01"),
    });
    assert!(early.result.is_none());
    let ask = fixture.report(HomeWork::Offered {
        offer: offer(&offered(&report).unwrap()),
    });
    let sent: Vec<_> = ask.citations.iter().map(|sent| sent.text.as_str()).collect();
    assert_eq!(sent, ["10.5555/nw-one"]);
    let form = ask.form.unwrap();
    assert_eq!(form.fields[0].value, "private-draft.md");
    assert!(form.fields[1].control == RecordControl::Date);
    assert!(past_date(&form.fields[1].value).is_some());

    // A date still to come gives the form back as it was filled in.
    let again = fixture.report(HomeWork::Answered {
        offer: form.offer,
        values: values("Private label", "9999-01-01"),
    });
    let form = again.form.unwrap();
    let filled: Vec<_> = form.fields.iter().map(|field| field.value.as_str()).collect();
    assert_eq!(filled, ["Private label", "9999-01-01"]);
    assert!(form.fields[1].problem.is_some());
    assert_eq!(again.citations.len(), 1);

    // Same number of DOIs, but a different one. The old form cannot authorize it.
    fs::write(&path, "Private draft https://doi.org/10.5555/nw-two\n").unwrap();
    let submit = |offer| HomeWork::Answered {
        offer,
        values: values(" Private label ", "2026-01-01"),
    };
    let changed = fixture.report(submit(form.offer));
    assert!(changed.message.contains("Nothing was sent"));
    assert_eq!(changed.citations.len(), 1);
    assert_eq!(changed.citations[0].text, "10.5555/nw-two");
    let fresh = changed.form.unwrap();
    assert_eq!(fresh.fields[0].value, " Private label ");
    assert_eq!(fresh.fields[1].value, "2026-01-01");
    assert!(fresh.fields[1].problem.is_none());
    assert!(fixture.run(submit(form.offer)).result.is_none());

    // A new citation needs its own review too. No request until that review is answered.
    fs::write(
        &path,
        "Private draft https://doi.org/10.5555/nw-one and https://doi.org/10.5555/nw-two\n",
    )
    .unwrap();
    let changed = fixture.report(submit(fresh.offer));
    let sent: Vec<_> = changed.citations.iter().map(|sent| sent.text.as_str()).collect();
    assert_eq!(sent, ["10.5555/nw-one", "10.5555/nw-two"]);
    assert!(server.requests.lock().unwrap().is_empty());
    let reviewed = changed.form.unwrap().offer;
    let report = fixture.report(submit(reviewed));
    assert!(fixture.run(submit(reviewed)).result.is_none());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let target = requests[0].line.split_whitespace().nth(1).unwrap();
    let url = Url::parse(&format!("https://api.openalex.org{target}")).unwrap();
    let filter = url.query_pairs().find(|(key, _)| key == "filter").unwrap().1;
    let shown = sent
        .iter()
        .map(|doi| format!("https://doi.org/{doi}"))
        .collect::<Vec<_>>();
    assert_eq!(filter, format!("doi:{}", shown.join("|")));
    assert!(report.message.contains("Private label"), "{}", report.message);
    assert!(report.message.contains("2026-01-01"), "{}", report.message);
    for request in requests.iter() {
        let sent = format!("{}{}", request.line, request.headers).to_lowercase();
        assert!(!sent.contains("private"), "{sent}");
    }
    assert_eq!(report.findings.len(), 3);
    let first = &report.findings[0];
    assert!(matches!(first.kind, HomeFindingKind::NewWork));
    assert!(
        crate::catalogue::unmarked(&first.text).contains("Shares 2 references: Invented tides; Invented lamps"),
        "{:?}",
        first.text
    );
    assert!(matches!(
        &first.action.as_ref().unwrap().target,
        HomeTarget::OpenLink { url } if url == "https://doi.org/10.5555/nw-both"
    ));
}

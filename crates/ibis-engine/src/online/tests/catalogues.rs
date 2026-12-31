use super::*;
use crate::service::verification::{VerificationProblem as Problem, VerificationStatus as Status};

const CASE: &str = "Vale v. Northwind, 123 F.3d 456 (9th Cir. 1999)";
const SERVICES: &str = r#"{"online_actions":true,"online_services":["clinical-trials","pubmed","crossref","federal-register","court-listener","openalex","websites"]}"#;

pub(super) fn reply(path: &str, target: &str) -> Option<&'static str> {
    Some(match path {
        "/works" if target.contains("award.number%3ANONE-1&") => r#"{"message":{"total-results":0,"items":[]}}"#,
        "/works" if target.contains("award.number%3ABLANK-1&") => "",
        "/works" if target.contains("award.number%3AUNCOUNTED-1&") => r#"{"message":{"items":[]}}"#,
        "/works" if target.contains("filter=award.number%3A") => {
            // Deliberately return the near matches even with a funder filter.
            r#"{"message":{"total-results":6,"items":[
                {"DOI":"10.5555/quay","type":"journal-article","title":["The invented quay"],
                 "author":[{"family":"Fen"}],"issued":{"date-parts":[[2024]]},
                 "funder":[{"name":"Vale Trust","DOI":"10.13039/999991","award":["AB-420","AB-42"]}]},
                {"DOI":"10.5555/tide","type":"journal-article","title":["An invented tide"],
                 "author":[{"family":"Moss"}],"issued":{"date-parts":[[2025]]},
                 "funder":[{"name":"Mist Fund","DOI":"10.13039/999992","award":["AB-4"]},
                           {"name":"Vale Trust","DOI":"10.13039/999991","award":["AB-42"]}]},
                {"DOI":"10.5555/mist","type":"book","title":["Mist study"],
                 "editor":[{"family":"Quill"}],"translator":[{"family":"Reed"}],"ISBN":["9780306406157"],
                 "funder":[{"name":"Vale Trust","DOI":"10.13039/999991","award":["AB-420"]},
                           {"name":"Mist Fund","DOI":"10.13039/999992","award":["AB-42"]}]},
                {"DOI":"10.5555/unnamed","type":"dataset","title":["Tide readings"],
                 "funder":[{"award":["AB-42"]}]},
                {"DOI":"10.5555/near","type":"book","title":["AB-42"],
                 "funder":[{"name":"Vale Trust","DOI":"10.13039/999991","award":["AB42","AB-420","ab-42"]}]},
                {"DOI":"10.5555/none","type":"book","title":["AB-42"],
                 "funder":[{"name":"AB-42","DOI":"10.13039/999991"}]}
            ]}}"#
        }
        "/sru/dnb" if target.contains("nohits") => {
            r#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/"><numberOfRecords>0</numberOfRecords></searchRetrieveResponse>"#
        }
        "/sru/dnb" | "/lab/sru" => include_str!("../catalogue_search/dnb.xml"),
        "/api/SRU" | "/alternate/SRU" => include_str!("../catalogue_search/bnf.xml"),
        "/view/sru/41SLSP_NETWORK" => include_str!("../catalogue_search/swisscovery.xml"),
        "/data/en/api/3/action/package_search" => include_str!("../catalogue_search/canada.json"),
        "/tides/api/3/action/package_search" => include_str!("../catalogue_search/lab.json"),
        "/api/v2/studies/NCT01234567" if target.contains("?fields=NCTId") => {
            r#"{"protocolSection":{"identificationModule":{"nctId":"NCT01234567","briefTitle":"Invented lantern study","organization":{"fullName":"Vale Institute"}},"statusModule":{"studyFirstPostDateStruct":{"date":"2025-01-06"}}}}"#
        }
        "/api/v2/studies/NCT01234568" => {
            r#"{"protocolSection":{"identificationModule":{"nctId":"NCT01234567","briefTitle":"Wrong study"}}}"#
        }
        "/works/10.1186/ISRCTN12345678" => {
            r#"{"message":{"DOI":"10.1186/isrctn12345678","title":["Invented beacon trial"],"type":"dataset"}}"#
        }
        "/entrez/eutils/esummary.fcgi" if target.contains("db=pmc&") => {
            r#"{"result":{"7123456":{"uid":"7123456","title":"Invented mist","pubdate":"2025 Jan 2"}}}"#
        }
        "/api/v1/documents/2025-12345.json" => {
            r#"{"document_number":"2025-12345","title":"Invented signal rule","publication_date":"2025-03-04","volume":90,"start_page":1234}"#
        }
        "/api/rest/v4/citation-lookup/" => {
            r#"[
        {"citation":"123 F.3d 456","status":200,"clusters":[{"id":42,"case_name":"Vale v. Northwind","date_filed":"1999-03-01","citations":[{"volume":123,"reporter":"F.3d","page":"456"}]}]},
        {"citation":"123 F.3d 457","status":404,"clusters":[]},
        {"citation":"123 F.3d 458","status":300,"clusters":[{"id":43},{"id":44}]}]"#
        }
        _ => return None,
    })
}

#[test]
fn catalogue_lookup_only_sends_the_canonical_identifier() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    std::fs::write(folder.path().join("settings.json"), SERVICES).unwrap();
    for (identifier, field, expected) in [
        (
            "https://clinicaltrials.gov/study/%4ECT01234567?private=1#private",
            "number",
            "NCT01234567",
        ),
        ("ISRCTN 12345678", "DOI", "10.1186/isrctn12345678"),
        ("PMC7123456", "PMCID", "PMC7123456"),
        (
            "https://pmc.ncbi.nlm.nih.gov/articles/PMC7123456/pdf/private.pdf",
            "PMCID",
            "PMC7123456",
        ),
        ("FR Doc. 2025-12345", "title", "Invented signal rule"),
    ] {
        let result = engine
            .dispatch(
                Method::Lookup,
                &json!({"identifier":identifier}),
                &Cancellation::default(),
            )
            .unwrap_or_else(|err| panic!("{identifier}: {err:?}, {:?}", server.requests.lock().unwrap()))
            .data;
        assert_eq!(result["record"][field], expected, "{result}");
        assert!(!result["citation"].as_str().unwrap().is_empty());
    }
    let wrong = engine.dispatch(
        Method::Lookup,
        &json!({"identifier":"NCT01234568"}),
        &Cancellation::default(),
    );
    assert_eq!(wrong.unwrap_err().reason, Some(ErrorReason::OnlineNotFound));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 6);
    assert!(requests.iter().all(|request| !request.line.contains("private")));
}

#[test]
fn courtlistener_checks_only_reporter_citations_once_and_keeps_conflicts_visible() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    std::fs::write(folder.path().join("settings.json"), SERVICES).unwrap();
    let text = format!("[1] {CASE}\nPrivate v. Other, 123 F.3d 456 (1998)\n123 F.3d 457\n123 F.3d 458\n123 F.3d 459");
    let verify = |online| {
        engine
            .verify(
                &crate::VerifyRequest {
                    text: text.clone(),
                    online,
                    search: online,
                    related: None,
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value
            .citations
    };
    assert_eq!(verify(false).len(), 5);
    assert!(server.requests.lock().unwrap().is_empty());
    let rows = verify(true);
    assert_eq!(rows[0].status, Status::FoundOnline);
    assert_eq!(json!(rows[0].source), "court-listener");
    assert_eq!(rows[1].problems, [Problem::YearMismatch, Problem::TitleMismatch]);
    assert_ne!(rows[1].status, Status::FoundOnline);
    assert_eq!(rows[2].status, Status::NotFound);
    assert_eq!(rows[3].status, Status::Ambiguous);
    assert_eq!(rows[3].candidates.len(), 2);
    assert_eq!(rows[4].status, Status::NotChecked);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let form = url::form_urlencoded::parse(&requests[0].body).collect::<Vec<_>>();
    assert_eq!(form.len(), 1);
    assert_eq!(form[0].0, "text");
    assert_eq!(form[0].1, "123 F.3d 456\n123 F.3d 457\n123 F.3d 458\n123 F.3d 459");
}

/// Checking a document asks about each case it cites once, and sends no party's name.
#[test]
fn a_document_check_asks_about_the_cases_it_cites() {
    use crate::online::cases::{Holds, Parties};
    let server = Server::new();
    let folder = crate::test_support::scratch().unwrap();
    let engine = server.engine(folder.path(), true);
    let case = |id: &str, title: &str, page: &str, year: u16| {
        json!({"id":id,"citation-key":id,"type":"legal_case","title":title,"volume":"123","container-title":"F.3d",
            "page":page,"issued":{"date-parts":[[year]]}})
    };
    let library = folder.path().join("cases.json");
    std::fs::write(
        &library,
        json!([
            case("right", "Vale v. Northwind Trading Co.", "456", 1999),
            case("year", "Vale v. Northwind", "456", 1998),
            case("other", "Fen v. Eastwind", "456", 1999),
            case("missing", "Fen v. Eastwind", "457", 1999),
            case("several", "Fen v. Eastwind", "458", 1999),
            case("silent", "Fen v. Eastwind", "459", 1999),
            case("uncited", "Fen v. Eastwind", "999", 1999),
        ])
        .to_string(),
    )
    .unwrap();
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let draft = folder.path().join("brief.md");
    std::fs::write(&draft, "See [@right; @year; @other; @missing; @several; @silent].").unwrap();
    let cancel = Cancellation::default();
    let check = |services: &str| {
        std::fs::write(folder.path().join("settings.json"), services).unwrap();
        let document = engine.online_manuscript(&draft, &cancel).unwrap();
        let send = crate::online::Outgoing::of(&engine, &document, &cancel).unwrap();
        crate::online::check_document_links(&engine, &document, &send, &cancel).unwrap()
    };
    assert!(
        check(r#"{"online_actions":true,"online_services":["websites"]}"#)
            .cases
            .is_empty()
    );
    assert!(server.requests.lock().unwrap().is_empty());
    let mut checks = check(r#"{"online_actions":true,"online_services":["court-listener"]}"#).cases;
    checks.sort_by(|a, b| a.item.key.cmp(&b.item.key));
    let found: Vec<_> = checks.iter().map(|check| &check.holds).collect();
    let [missing, other, right, several, silent, year] = found.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(**missing, Holds::Nothing);
    assert!(matches!(other, Holds::Another { name, .. } if name == "Vale v. Northwind"));
    assert_eq!(**right, Holds::Case { decided: None });
    assert_eq!(**silent, Holds::Unanswered);
    assert!(matches!(several, Holds::Several { parties: Parties::Unknown, links, .. } if links.len() == 2));
    assert_eq!(**year, Holds::Case { decided: Some(1999) });
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let form: Vec<_> = url::form_urlencoded::parse(&requests[0].body).collect();
    assert_eq!(form[0].1, "123 F.3d 456\n123 F.3d 457\n123 F.3d 458\n123 F.3d 459");
}

#[test]
fn grant_lookup_finds_the_work_left_out_of_a_report_without_crossing_funders() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |query| engine.dispatch(Method::Lookup, &json!({"identifier":query}), &Cancellation::default());
    let found = lookup("grant:AB-42 funder:10.13039/999991 in:Private").unwrap();
    let report = ["10.5555/quay"];
    let choices = found.data["choices"].as_array().unwrap();
    assert!(found.data.get("record").is_none());
    assert_eq!(choices.len(), 2);
    let omitted: Vec<_> = choices
        .iter()
        .filter_map(|choice| {
            let doi = choice["record"]["DOI"].as_str()?;
            (!report.contains(&doi)).then_some(doi)
        })
        .collect();
    assert_eq!(omitted, ["10.5555/tide"]);
    for choice in choices {
        assert_eq!(
            choice["grants"],
            json!([{
                "source":"crossref", "number":"AB-42", "funder":"Vale Trust", "funder_doi":"10.13039/999991"
            }])
        );
        assert!(choice["record"].get("funder").is_none());
    }
    let text = crate::catalogue::unmarked(&found.text.unwrap());
    assert!(text.contains("An invented tide (Moss, 2025) 10.5555/tide"), "{text}");
    assert!(
        text.contains("Crossref · AB-42 · Vale Trust · 10.13039/999991"),
        "{text}"
    );
    let asked = std::mem::take(&mut *server.requests.lock().unwrap());
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0]
            .line
            .starts_with("GET /works?filter=award.number%3AAB-42%2Caward.funder%3A10.13039%2F999991&")
    );
    assert!(!asked[0].line.contains("Private"));
    assert_eq!(
        lookup("grant:AB-042").unwrap_err().reason,
        Some(ErrorReason::OnlineNotFound)
    );
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    let one = lookup("grant:AB-42 funder:10.13039/999992").unwrap().data;
    assert!(one.get("record").is_none());
    assert_eq!(one["choices"].as_array().unwrap().len(), 1);
    let book = &one["choices"][0]["record"];
    assert_eq!(book["DOI"], "10.5555/mist");
    assert_eq!(book["editor"][0]["family"], "Quill");
    assert_eq!(book["translator"][0]["family"], "Reed");
    assert_eq!(book["ISBN"], "9780306406157");
}

#[test]
fn grant_lookup_reduces_the_page_size_only_for_oversized_metadata() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let result = engine
        .dispatch(
            Method::Lookup,
            &json!({"identifier":"grant:AB-420"}),
            &Cancellation::default(),
        )
        .unwrap();
    let dois: Vec<_> = result.data["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| choice["record"]["DOI"].as_str().unwrap())
        .collect();
    assert_eq!(dois, ["10.5555/quay", "10.5555/mist", "10.5555/near"]);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].line.contains("rows=100&"));
    assert_eq!(requests[0].line.replace("rows=100&", "rows=20&"), requests[1].line);
    assert!(requests[1].line.contains("editor%2Ctranslator%2CISBN"));
}

#[test]
fn configured_catalogues_require_separate_consent_and_only_send_public_words() {
    use crate::settings::{
        Owner,
        native::{get_key, set_key},
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = Owner::open(folder.path().join("settings.json"));
    let cancel = Cancellation::default();
    let lookup = |engine: &Engine, text: &str| engine.dispatch(Method::Lookup, &json!({"identifier":text}), &cancel);
    let lab = json!({"name":"Tide Survey","standard":"ckan","address":"https://data.example.org/tides/api/3/action/package_search"});
    let bnf = json!("https://invented.bnf.fr/alternate/SRU");
    set_key(&owner, "lab_catalogue", lab.clone()).unwrap();
    set_key(&owner, "bnf_endpoint", bnf.clone()).unwrap();
    assert_eq!(get_key(&owner, "lab_catalogue").unwrap(), lab);
    assert_eq!(get_key(&owner, "bnf_endpoint").unwrap(), bnf);
    let backup = crate::settings::backup::export(&owner.read().settings, "0.0.0").unwrap();
    assert!(!backup.contains("example.org") && !backup.contains("Tide Survey"));
    let text = "lab:in:Secret Copper tides #Private k:Hidden";
    for query in [text, "bnf: Copper tides"] {
        assert_eq!(
            lookup(&engine, query).unwrap_err().reason,
            Some(ErrorReason::OnlineServiceOff)
        );
    }
    set_key(&owner, "online_services", json!(["lab", "bnf", "unpaywall"])).unwrap();
    set_key(&owner, "online_actions", json!(false)).unwrap();
    assert_eq!(
        lookup(&engine, text).unwrap_err().reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    set_key(&owner, "online_actions", json!(true)).unwrap();
    assert!(
        engine
            .online_http(&cancel)
            .unwrap()
            .endpoint("https://data.example.org/anything")
            .is_err()
    );
    assert!(lookup(&engine.for_ai_app(), text).is_err());
    assert!(lookup(&engine, "lab: /Users/example/private.pdf").is_err());
    assert!(lookup(&engine, "lab: https://example.org").is_err());
    assert!(lookup(&engine, "lab: in:Secret").is_err());
    assert!(server.requests.lock().unwrap().is_empty());
    let response = lookup(&engine, text).unwrap();
    let data: LookupResult = serde_json::from_value(response.data).unwrap();
    let id = "lab:https://data.example.org/tides/api/3/action/package_search:invented-coves";
    let chosen = catalogue_search::select(&data, id).unwrap();
    assert_eq!(chosen["title"], "Coves of Lantern Bay");
    assert_eq!(chosen["author"][0]["literal"], "Vale Research Group");
    assert_eq!(chosen["issued"]["date-parts"][0], json!([2022, 5, 16]));
    let first = &data.choices[0].record;
    assert!(first.get("issued").is_none());
    assert_eq!(first["author"][0]["literal"], "Tide Survey Office");
    assert_eq!(chosen["source"], "Tide Survey");
    assert_eq!(chosen["URL"], "https://data.example.org/tides/dataset/invented-coves");
    assert!(chosen["accessed"]["date-parts"][0].is_array());
    assert!(catalogue_search::select(&data, "canada:invented-coves").is_err());
    lookup_snapshot(chosen).unwrap();
    let response = lookup(&engine, "bnf: Copper tides").unwrap();
    assert!(
        response.data["choices"][0]["record"]["id"]
            .as_str()
            .unwrap()
            .starts_with("bnf:https://invented.bnf.fr/alternate/SRU:")
    );
    let requests = std::mem::take(&mut *server.requests.lock().unwrap());
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0]
            .line
            .starts_with("GET /tides/api/3/action/package_search?q=%22Copper+tides%22&rows=5 ")
    );
    assert!(requests[1].line.starts_with("GET /alternate/SRU?"));
    assert!(requests[1].line.contains("bib.anywhere") && requests[1].line.contains("recordSchema=dublincore"));
    for request in requests {
        for private in ["Secret", "Private", "Hidden", "reader", "Tide Survey"] {
            assert!(!request.line.contains(private));
        }
        assert!(request.body.is_empty());
        assert!(!request.headers.contains("authorization") && !request.headers.contains("cookie"));
    }
    set_key(&owner, "lab_catalogue", Value::Null).unwrap();
    set_key(&owner, "bnf_endpoint", Value::Null).unwrap();
    assert_eq!(get_key(&owner, "online_services").unwrap(), json!(["unpaywall"]));
    assert_eq!(
        set_key(&owner, "online_services", json!(["lab"])).unwrap_err().reason,
        Some(ErrorReason::LabCatalogueMissing)
    );
    assert_eq!(get_key(&owner, "online_services").unwrap(), json!(["unpaywall"]));
    assert_eq!(
        lookup(&engine, text).unwrap_err().reason,
        Some(ErrorReason::LabCatalogueMissing)
    );
    assert!(!lookup_input::offers_row(&engine, text));
    assert!(Disclosure::new(&engine, text).is_none());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn catalogue_settings_reject_credentials_private_hosts_and_other_services() {
    use crate::settings::{Owner, native::set_key};
    let folder = tempfile::tempdir().unwrap();
    let owner = Owner::open(folder.path().join("settings.json"));
    for address in [
        "http://data.example.org/sru",
        "https://user:secret@data.example.org/sru",
        "https://data.example.org/sru?key=secret",
        "https://data.example.org/sru#secret",
        "https://data.example.org:8080/sru",
        "https://data.example.org/a%2Fb",
        "https://library.local/sru",
        "https://127.0.0.1/sru",
        "https://[::1]/sru",
        "https://10.0.0.8/sru",
        "https://api.crossref.org/works",
    ] {
        assert!(set_key(&owner, "bnf_endpoint", json!(address)).is_err(), "{address}");
        let lab = json!({"name":"Tides","standard":"sru","address":address});
        assert!(set_key(&owner, "lab_catalogue", lab).is_err(), "{address}");
    }
    for (name, standard) in [
        ("", "sru"),
        ("Tides\nLab", "sru"),
        ("Tides", "other"),
        ("Tides", "ckan"),
    ] {
        let lab = json!({"name":name,"standard":standard,"address":"https://data.example.org/sru"});
        assert!(set_key(&owner, "lab_catalogue", lab).is_err());
    }
    assert!(!owner.path().exists());
}

#[test]
fn a_saved_bnf_override_is_revalidated_and_never_redirected_or_retried_at_the_default() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |address: &str| {
        std::fs::write(
            folder.path().join("settings.json"),
            json!({"online_actions":true, "online_services":["bnf"], "bnf_endpoint":address}).to_string(),
        )
        .unwrap();
        engine.dispatch(
            Method::Lookup,
            &json!({"identifier":"bnf: Lanterns"}),
            &Cancellation::default(),
        )
    };
    for address in [
        "https://reader:secret@invented.bnf.fr/SRU",
        "https://library.example.org/SRU",
        "https://bnf.fr.example.org/SRU",
        "https://notbnf.fr/SRU",
        "https://invented.bnf.fr/SRU?token=secret",
    ] {
        assert!(lookup(address).is_err(), "{address}");
    }
    assert!(server.requests.lock().unwrap().is_empty());
    // This fixture replies with a 302 to another host.
    assert!(lookup("https://invented.bnf.fr/10.5555/other-registry").is_err());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].line.starts_with("GET /10.5555/other-registry?"));
}

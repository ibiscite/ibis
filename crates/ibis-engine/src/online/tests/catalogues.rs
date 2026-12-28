use super::*;
use crate::service::verification::{VerificationProblem as Problem, VerificationStatus as Status};

const CASE: &str = "Vale v. Northwind, 123 F.3d 456 (9th Cir. 1999)";
const SERVICES: &str = r#"{"online_actions":true,"online_services":["clinical-trials","pubmed","crossref","federal-register","court-listener","openalex","websites"]}"#;

pub(super) fn reply(path: &str, target: &str) -> Option<&'static str> {
    Some(match path {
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
        "/sru/dnb" => include_str!("../catalogue_search/dnb.xml"),
        "/api/SRU" => include_str!("../catalogue_search/bnf.xml"),
        "/view/sru/41SLSP_NETWORK" => include_str!("../catalogue_search/swisscovery.xml"),
        "/data/en/api/3/action/package_search" => include_str!("../catalogue_search/canada.json"),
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
fn malformed_cancelled_and_denied_identifiers_never_reach_search_or_the_web() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let settings = folder.path().join("settings.json");
    let lookup = |id, cancel| engine.dispatch(Method::Lookup, &json!({"identifier":id}), cancel);
    let cancel = Cancellation::default();
    for actions in [false, true] {
        std::fs::write(
            &settings,
            json!({"online_actions":actions,"online_services":["openalex","websites"]}).to_string(),
        )
        .unwrap();
        for id in ["NCT01234567", "ISRCTN12345678", "PMC7123456", "FR Doc. 2025-12345"] {
            let error = lookup(id, &cancel).unwrap_err();
            assert_eq!(
                error.reason,
                Some(if actions {
                    ErrorReason::OnlineServiceOff
                } else {
                    ErrorReason::OnlineActionsOff
                })
            );
        }
        let request = crate::VerifyRequest {
            text: CASE.into(),
            online: actions,
            search: actions,
            related: None,
        };
        let result = engine.verify(&request, &cancel).unwrap();
        assert_eq!(result.value.citations[0].status, Status::NotChecked);
    }
    std::fs::write(settings, SERVICES).unwrap();
    for id in [
        "347 U.S. 483",
        "89 FR 6968",
        "NCT1234",
        "NCTO1234567",
        "jRCT1234567890",
        "DRKS01234567",
        "CTRI/2020/01/012345",
        "https://www.federalregister.gov/d/2025-12%2B45",
        "ISRCTN12345678+",
        "NCT01234567 private",
        "FR Doc. 2025-12%zz",
        "PMC123+4",
        "https://clinicaltrials.gov/study/NCT0123456%FF",
        "https://clinicaltrials.gov/study/NCT0123456%2537",
        "https://clinicaltrials.gov/study/NCT0123456+7",
        "https://clinicaltrials.gov/study/NCT01234567%2Fprivate",
    ] {
        assert_eq!(lookup(id, &cancel).unwrap_err().code, ErrorCode::BadInput, "{id}");
    }
    cancel.cancel();
    assert_eq!(lookup("NCT01234567", &cancel).unwrap_err().code, ErrorCode::Cancelled);
    assert!(server.requests.lock().unwrap().is_empty());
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

#[test]
fn picker_keeps_case_import_local_with_online_actions_off() {
    use crate::picker::{PickerOpening, PickerSession, read_format};
    use ibis_core::contract::{Language, picker::PickerIntent};
    let folder = tempfile::tempdir().unwrap();
    let server = Server::new();
    let engine = server.engine(folder.path(), false);
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let mut session = PickerSession::default();
    session.open(
        &engine,
        PickerOpening::default(),
        read_format(&owner, None, None).unwrap(),
        Vec::new(),
        Language::English,
        None,
    );
    for intent in [
        PickerIntent::LookupText { text: CASE.into() },
        PickerIntent::AddReference {
            sends: None,
            text: CASE.into(),
        },
    ] {
        let result = session.act(&engine, intent).unwrap();
        assert!(result.screen.addition.is_some());
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn a_review_caps_the_unique_reporters_and_reuses_duplicate_results() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    std::fs::write(folder.path().join("settings.json"), SERVICES).unwrap();
    let mut text = (456..486).map(|page| format!("123 F.3d {page}")).collect::<Vec<_>>();
    text.push(CASE.to_owned());
    let result = engine
        .verify(
            &crate::VerifyRequest {
                text: text.join("\n"),
                online: true,
                search: false,
                related: None,
            },
            &Cancellation::default(),
        )
        .unwrap();
    let rows = result.value.citations;
    assert_eq!(rows[29].problems, [Problem::LimitReached]);
    assert_eq!(rows[30].status, Status::FoundOnline);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(!String::from_utf8_lossy(&requests[0].body).contains("485"));
}

#[test]
fn explicit_catalogues_send_only_disclosed_words_and_offer_even_a_single_hit() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let settings = folder.path().join("settings.json");
    for (id, path, count) in [
        ("dnb", "/sru/dnb", 1),
        ("bnf", "/api/SRU", 2),
        ("swisscovery", "/view/sru/41SLSP_NETWORK", 1),
        ("canada", "/data/en/api/3/action/package_search", 2),
    ] {
        std::fs::write(
            &settings,
            json!({"online_actions":true, "online_services":[id]}).to_string(),
        )
        .unwrap();
        let text = format!("{id}:in:Secret Wellen & Licht #Private k:Hidden");
        assert!(shows_first(&text));
        assert!(!lookup_input::by_word(&text));
        let (sent, destinations) = lookup_input::leaves(&text).unwrap();
        assert_eq!(sent, "Wellen & Licht");
        assert!(matches!(destinations.as_slice(), [lookup_input::To::Service(name)] if *name == id));
        let reply = engine
            .dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default())
            .unwrap();
        assert!(reply.data["record"].is_null());
        let choices = reply.data["choices"].as_array().unwrap();
        assert_eq!(choices.len(), count);
        for choice in choices {
            let record = &choice["record"];
            let key = record["id"].as_str().unwrap();
            assert!(key.starts_with(&format!("{id}:")));
            assert!(reply.text.as_ref().unwrap().contains(key));
            assert!(record["accessed"]["date-parts"][0].is_array());
            assert!(record["source"].is_string());
            let (item, read) = through_zotero(record);
            assert_eq!(item["libraryCatalog"], record["source"]);
            assert_eq!(read["source"], record["source"]);
            lookup_snapshot(record).unwrap();
        }
        let requests = std::mem::take(&mut *server.requests.lock().unwrap());
        assert_eq!(requests.len(), 1);
        let line = &requests[0].line;
        assert!(line.starts_with(&format!("GET {path}?")), "{line}");
        let query = line.split_whitespace().nth(1).unwrap().split_once('?').unwrap().1;
        let pairs = url::form_urlencoded::parse(query.as_bytes()).collect::<std::collections::HashMap<_, _>>();
        assert!(pairs[if id == "canada" { "q" } else { "query" }].ends_with("\"Wellen & Licht\""));
        assert_eq!(pairs[if id == "canada" { "rows" } else { "maximumRecords" }], "5");
        for private in ["Secret", "Private", "Hidden"] {
            assert!(!line.contains(private), "{line}");
        }
    }
}

#[test]
fn titles_are_not_instructions_to_search_a_catalogue_or_grant() {
    for title in [
        "Grant: A Biography",
        "Canada: A History of Imagined Islands",
        "Canada : une histoire des îles",
    ] {
        assert!(lookup_input::requested_search(title).is_none());
        assert!(lookup_input::by_word(title));
        let (_, services) = lookup_input::leaves(title).unwrap();
        assert!(matches!(services.as_slice(), [lookup_input::To::Service("openalex")]));
    }
    assert!(
        lookup_input::requested_search("canada: imagined islands")
            .unwrap()
            .is_ok()
    );
}

#[test]
fn a_refused_catalogue_search_never_falls_back_to_a_general_lookup() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let lookup = |engine: &Engine, text: &str| engine.dispatch(Method::Lookup, &json!({"identifier": text}), &cancel);
    for source in catalogue_search::SOURCES {
        let id = source.id();
        assert!(!OnlineService::LOOKUP.iter().any(|s| s.id() == id));
        let text = format!("{id}: 10.1234/invented");
        assert_eq!(
            lookup(&engine, &text).unwrap_err().reason,
            Some(ErrorReason::OnlineServiceOff)
        );
        assert!(!lookup_input::offers_row(&engine, &text));
    }
    let settings = folder.path().join("settings.json");
    std::fs::write(
        &settings,
        r#"{"online_actions":true,"online_services":["openalex","crossref","dnb"]}"#,
    )
    .unwrap();
    for text in [
        "DNB:",
        "dnb:in:Secret",
        "dnb::light",
        "dnb: /Users/example/test.pdf",
        "dnb: https://example.org",
        "dnb: bnf: light",
        "dnb: light\n10.1234/test",
        "in:hidden dnb: light",
        "dnb : light",
    ] {
        assert!(lookup(&engine, text).is_err(), "{text}");
        assert!(sent(text).is_none(), "{text}");
    }
    assert!(lookup(&engine.for_ai_app(), "dnb: Wellen").is_err());
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(
        lookup(&engine, "DNB:nohits").unwrap_err().reason,
        Some(ErrorReason::OnlineNotFound)
    );
    let http = engine.online_http(&cancel).unwrap();
    let query = catalogue_search::DNB.search("Wellen", 5).unwrap();
    std::fs::write(&settings, r#"{"online_actions":true,"online_services":["openalex"]}"#).unwrap();
    assert_eq!(
        http.search(&query).unwrap_err().reason,
        Some(ErrorReason::OnlineServiceOff)
    );
    std::fs::write(&settings, r#"{"online_actions":false,"online_services":["dnb"]}"#).unwrap();
    assert_eq!(
        lookup(&engine, "dnb: Wellen").unwrap_err().reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn the_picker_discloses_a_catalogue_before_sending_and_waits_for_a_choice() {
    use ibis_core::contract::picker::PickerIntent;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["canada"]}"#,
    )
    .unwrap();
    let path = folder.path().join("invented.bib");
    let contents = "@book{mirrors, title={Invented mirrors}}\n";
    std::fs::write(&path, contents).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut picker = over_a_file(&path, |_| {}, &engine);
    let shown = picker
        .act(
            &engine,
            PickerIntent::LookupText {
                text: "canada: Copper tides in:Secret".into(),
            },
        )
        .unwrap();
    let line = crate::catalogue::unmarked(shown.screen.lookup_line.as_ref().unwrap());
    assert!(line.contains("Copper tides") && line.contains("Open Government Canada") && !line.contains("Secret"));
    assert!(server.requests.lock().unwrap().is_empty());
    let result = picker.act(&engine, press_lookup(&shown)).unwrap();
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    assert!(result.deliver.is_none());
    assert_eq!(result.screen.sections[0].rows.len(), 2);
    assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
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
fn grant_picker_shows_the_destination_then_the_funder_even_when_one_is_missing() {
    use ibis_core::contract::picker::PickerIntent;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "@book{elsewhere, title={Invented Place}}\n";
    std::fs::write(&path, before).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let query = "grant:AB-42";
    assert!(shows_first(query));
    assert!(!lookup_input::by_word(query));
    let shown = session
        .act(&engine, PickerIntent::LookupText { text: query.into() })
        .unwrap();
    let detail = shown
        .screen
        .lookup_line
        .as_ref()
        .or_else(|| shown.screen.empty.as_ref()?.detail.as_ref())
        .unwrap();
    let detail = crate::catalogue::unmarked(detail);
    assert!(
        detail.contains("award.number:AB-42") && detail.contains("api.crossref.org"),
        "{detail}"
    );
    assert!(server.requests.lock().unwrap().is_empty());
    let found = session.act(&engine, press_lookup(&shown)).unwrap();
    let rows = &found.screen.sections[0].rows;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].title, "An invented tide");
    assert!(rows[1].match_reasons[0].contains("Vale Trust"));
    assert!(rows[2].match_reasons[0].contains("Mist Fund"));
    assert_eq!(rows[3].match_reasons, ["Crossref · AB-42 · Funder unknown"]);
    assert!(found.screen.addition.is_none() && found.screen.preview.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn grant_lookup_never_sends_invalid_input_or_tries_another_service() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let lookup = |query| engine.dispatch(Method::Lookup, &json!({"identifier":query}), &Cancellation::default());
    assert_eq!(
        lookup("grant:AB-42").unwrap_err().reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["openalex"]}"#,
    )
    .unwrap();
    assert_eq!(
        lookup("grant:AB-42").unwrap_err().reason,
        Some(ErrorReason::OnlineServiceOff)
    );
    for invalid in [
        "grant:",
        "grant:in:Hidden",
        "grant:AB-42 year:2024",
        "grant:AB-42 author:Fen",
        "grant:AB-42 title:Bridge",
        "in:Hidden grant:AB-42",
        "dnb: grant:AB-42",
        "grant:10.13039/999991",
        "grant:AB-42 funder:10.5555/tide",
        "grant:AB-42,award.funder:10.13039/999991",
        "grant:/Users/Private/draft.pdf",
        "grant:AB-42\nPrivate",
    ] {
        assert!(sent(invalid).is_none(), "{invalid}");
        assert_eq!(lookup(invalid).unwrap_err().code, ErrorCode::BadInput, "{invalid}");
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

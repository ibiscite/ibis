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
        crate::online::check_document_links(&engine, &document, &cancel).unwrap()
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
        "Lab: A Memoir",
        "LAB: A History of the Institute",
        "Lab : une histoire des sciences",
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
        let reason = if id == "lab" {
            ErrorReason::LabCatalogueMissing
        } else {
            ErrorReason::OnlineServiceOff
        };
        assert_eq!(lookup(&engine, &text).unwrap_err().reason, Some(reason));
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
fn lab_picker_binds_the_displayed_destination_even_if_the_service_is_enabled_again() {
    use crate::settings::{Owner, native::set_key};
    use ibis_core::contract::picker::PickerIntent;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = Owner::open(folder.path().join("settings.json"));
    let configure = |address: &str| {
        set_key(
            &owner,
            "lab_catalogue",
            json!({"name":"Lantern Lab","standard":"sru","address":address}),
        )
        .unwrap();
        assert!(!owner.read().settings.portable.online_service(OnlineService::Lab));
        set_key(&owner, "online_services", json!(["lab"])).unwrap();
    };
    let path = folder.path().join("invented.bib");
    let contents = "@book{mirrors, title={Invented mirrors}}\n";
    std::fs::write(&path, contents).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut picker = over_a_file(&path, |_| {}, &engine);
    let missing = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "lab: Copper tides".into(),
            },
        )
        .unwrap();
    assert!(missing.screen.lookup_line.is_none() && missing.screen.lookup_sends.is_none());
    assert!(
        !missing
            .screen
            .actions
            .iter()
            .any(|action| action.id == ibis_core::contract::picker::PickerActionId::LookupOnline && action.enabled)
    );
    configure("https://first.example.org/lab/sru");
    let shown = picker
        .act(
            &engine,
            PickerIntent::LookupText {
                text: "lab: Copper tides in:Secret".into(),
            },
        )
        .unwrap();
    let line = crate::catalogue::unmarked(shown.screen.lookup_line.as_ref().unwrap());
    assert!(line.contains("Lantern Lab") && line.contains("first.example.org") && !line.contains("Secret"));
    let http = engine.online_http(&Cancellation::default()).unwrap();
    let source = catalogue_search::LAB;
    let old = source
        .search_at("Copper tides", 5, source.destination(&engine).unwrap())
        .unwrap();
    configure("https://second.example.org/lab/sru");
    assert!(http.search(&old).is_err());
    let next = picker.act(&engine, press_lookup(&shown)).unwrap();
    assert!(server.requests.lock().unwrap().is_empty());
    assert!(next.screen.lookup_line.as_ref().unwrap().contains("second.example.org"));
    let result = picker.act(&engine, press_lookup(&next)).unwrap();
    assert!(result.deliver.is_none());
    assert_eq!(result.screen.sections[0].rows.len(), 1);
    assert!(result.screen.addition.is_none());
    let choose = json!({"intent":"enter","run_action":false,"shown":result.revision,"clicked":result.screen.sections[0].rows[0].id});
    let selected = picker.act(&engine, serde_json::from_value(choose).unwrap()).unwrap();
    let preview = selected.screen.addition.unwrap().review.unwrap();
    assert!(preview.contents.contains("Lantern Lab") && preview.contents.contains("Wellen"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].line.starts_with("GET /lab/sru?version=1.2"));
    assert!(requests[0].line.contains("cql.serverChoice") && requests[0].line.contains("recordSchema=dc&"));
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

#[test]
fn configured_catalogue_requests_share_deadlines_and_host_backoff() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("settings.json");
    let ask = |host: &str, endpoint: &str| {
        std::fs::write(
            &path,
            json!({
                "online_actions":true, "online_services":["lab"],
                "lab_catalogue":{"name":"Tides", "standard":"sru", "address":format!("https://{host}{endpoint}")}
            })
            .to_string(),
        )
        .unwrap();
        let source = catalogue_search::LAB;
        source
            .search_at("Tides", 1, source.destination(&engine).unwrap())
            .unwrap()
    };
    let http = engine.online_http(&Cancellation::default()).unwrap();
    assert!(!http.allows(OnlineService::Lab));
    let busy = ask("books.example.org", "/10.5555/busy");
    let http = engine.online_http(&Cancellation::default()).unwrap();
    assert_eq!(
        http.clone().until(Instant::now()).search(&busy).unwrap_err().code,
        ErrorCode::TimedOut
    );
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(http.search(&busy).unwrap_err(), limited());
    assert_eq!(
        http.search(&ask("books.example.org", "/lab/sru")).unwrap_err(),
        limited()
    );
    assert!(http.search(&ask("other.example.org", "/lab/sru")).is_ok());
    let paused = ask("paused.example.org", "/lab/paused");
    assert_eq!(http.search(&paused).unwrap_err(), service());
    assert_eq!(http.search(&paused).unwrap_err(), limited());
    assert_eq!(server.requests.lock().unwrap().len(), 3);
}

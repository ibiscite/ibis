use super::*;

const DAY: &str = "2026-02-28";
const FRANCE: &[u8] = include_bytes!("bnf.xml");
const DATASETS: &[u8] = include_bytes!("canada.json");

#[test]
fn choices_keep_attribution_and_require_an_explicit_id() -> Result<(), EngineError> {
    let reply = BNF.search("marées", 1)?.read(FRANCE, DAY)?;
    assert!(reply.found.is_none());
    assert_eq!(reply.choices.len(), 1);
    let first = select(&reply, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-invented")?;
    assert_eq!(first["title"], "Îles & marées");
    assert_eq!(first["source"], BNF.name);
    assert_eq!(first["accessed"]["date-parts"][0], json!([2026, 2, 28]));
    assert_eq!(first["issued"]["date-parts"][0], json!([2021]));
    assert_eq!(first["author"][0]["family"], "Vale");
    assert_eq!(first["author"][0]["given"], "Camille");
    assert_eq!(first["author"][1], json!({"literal": "Comité du Phare"}));
    assert_eq!(first["author"].as_array().unwrap().len(), 2);
    assert_eq!(first["editor"], json!([{"family":"Rive", "given":"Luc"}]));
    assert_eq!(first["ISBN"], "9780000000002");
    assert_eq!(first["type"], "book");
    assert!(first.get("URL").is_none());
    assert!(select(&reply, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-invented2").is_err());
    assert!(select(&reply, "dnb:https://catalogue.bnf.fr/ark:/12148/cb-invented").is_err());
    let full = BNF.search("marées", 2)?.read(FRANCE, DAY)?;
    let second = select(&full, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-invented2")?;
    assert_eq!(second["title"], "Marées de cuivre");
    assert!(second.get("author").is_none());
    assert_eq!(second["type"], "book");
    assert!(second.get("ISBN").is_none() && second.get("URL").is_none());
    Ok(())
}

#[test]
fn german_authority_roles_and_control_numbers_stay_out_of_book_fields() -> Result<(), EngineError> {
    let feed = include_bytes!("dnb.xml");
    let reply = DNB.search("Wellen", 2)?.read(feed, DAY)?;
    let record = select(&reply, "dnb:https://d-nb.info/invented")?;
    assert_eq!(record["title"], "Wellen & Licht");
    assert_eq!(record["type"], "book");
    assert_eq!(record["issued"]["date-parts"][0], json!([2021]));
    assert_eq!(record["author"][0]["given"], "Pat");
    assert_eq!(record["author"][1]["family"], "Brook");
    assert_eq!(record["author"][2], json!({"literal": "Institut für Mondwellen"}));
    assert_eq!(record["editor"], json!([{"family":"Moos", "given":"Jule"}]));
    assert!(record.get("URL").is_none() && record.get("ISBN").is_none());
    Ok(())
}

#[test]
fn ambiguous_fields_are_not_citation_evidence() -> Result<(), EngineError> {
    let xml = r#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/">
      <numberOfRecords>1</numberOfRecords><records><record><recordData>
        <dc xmlns="http://purl.org/dc/elements/1.1/">
          <title>Marées / Courants</title><creator>Vale, Pat</creator>
          <contributor>Brook, Jo</contributor>
          <date>1880 - 1889</date><type>texte imprimé</type><type>printed text</type>
          <identifier>https://catalogue.bnf.fr/ark:/12148/cb-serial</identifier>
          <identifier>ISBN 978-0-000-00000-9 (rel.)</identifier>
        </dc>
      </recordData></record></records></searchRetrieveResponse>"#;
    let reply = BNF.search("Courants", 1)?.read(xml.as_bytes(), DAY)?;
    let item = select(&reply, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-serial")?;
    assert_eq!(item["title"], "Marées / Courants");
    assert_eq!(item["type"], "document");
    for field in ["editor", "issued", "ISBN", "URL"] {
        assert!(item.get(field).is_none(), "{field}");
    }
    Ok(())
}

#[test]
fn a_saved_lookup_must_have_one_unambiguous_choice() -> Result<(), EngineError> {
    let mut saved = CANADA.search("ice", 2)?.read(DATASETS, DAY)?;
    assert!(super::super::offered(&saved.choices).contains("canada:invented-tides"));
    saved.choices[0].record["id"] = json!("  ");
    assert!(select(&saved, "  ").is_err());
    saved.choices[0].record["id"] = json!("");
    assert!(select(&saved, "").is_err());
    saved.choices[0].record["id"] = json!("canada:invented-coves");
    assert!(select(&saved, "canada:invented-coves").is_err());
    Ok(())
}

#[test]
fn each_standard_search_has_one_owner_and_requires_its_own_opt_in() {
    for source in SOURCES {
        assert!(!OnlineService::LOOKUP.contains(&source.service));
        assert_eq!(serde_json::to_value(source.service).unwrap(), source.id());
        if source.endpoint.is_empty() {
            assert_eq!(source.service, OnlineService::Lab);
            continue;
        }
        let query = format!("{}: marsh", source.id());
        let (chosen, words) = super::super::lookup_input::requested_search(&query).unwrap().unwrap();
        let search = chosen.search(&words, 1).unwrap();
        assert_eq!(search.service(), source.service);
        let host = search.url().host_str().unwrap();
        let owners: Vec<_> = super::super::catalogues().filter(|c| c.hosts.contains(&host)).collect();
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].switch(), Some(source.service));
    }
}

#[test]
fn a_catalogue_endpoint_is_no_grant_even_when_both_services_are_on() {
    let server = crate::online::tests::Server::new();
    let http = server.http().allowing(
        &crate::Cancellation::default(),
        [OnlineService::Dnb, OnlineService::Crossref].into(),
        None,
    );
    let mut search = DNB.search("marsh", 1).unwrap();
    search.url.set_host(Some("api.crossref.org")).unwrap();
    assert!(http.search(&search).is_err());
    assert!(server.requests.lock().unwrap().is_empty());
}

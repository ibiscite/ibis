use super::*;

const DAY: &str = "2026-02-28";
const FRANCE: &[u8] = include_bytes!("bnf.xml");
const DATASETS: &[u8] = include_bytes!("canada.json");

#[test]
fn service_descriptions_drive_literal_queries() -> Result<(), EngineError> {
    for (source, host, version, index, schema) in [
        (DNB, "services.dnb.de", "1.1", "dnb.woe", "oai_dc"),
        (BNF, "catalogue.bnf.fr", "1.2", "bib.anywhere", "dublincore"),
        (SWISSCOVERY, "swisscovery.slsp.ch", "1.2", "alma.all_for_ui", "dc"),
    ] {
        let search = source.search("Îles \"bleues\" + ?*^&x=1", 3)?;
        assert_eq!(search.url().host_str(), Some(host));
        let params = search.url().query_pairs().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(params.len(), 6);
        assert_eq!(params["version"], version);
        assert_eq!(params["operation"], "searchRetrieve");
        assert_eq!(params["recordSchema"], schema);
        assert_eq!(params["recordPacking"], "xml");
        assert_eq!(
            params["query"],
            format!("{index} all \"Îles \\\"bleues\\\" + \\?\\*\\^&x=1\"")
        );
        assert_eq!(params["maximumRecords"], "3");
        assert!(!search.url().as_str().contains('+'));
    }
    let search = CANADA.search("ice\" OR *:*&rows=90", 2)?;
    assert_eq!(search.url().path(), "/data/en/api/3/action/package_search");
    let params = search.url().query_pairs().collect::<std::collections::HashMap<_, _>>();
    assert_eq!(params.len(), 3);
    assert_eq!(params["q"], "\"ice\\\" OR *:*&rows=90\"");
    assert_eq!(params["rows"], "2");
    assert_eq!(params["fq"], "dataset_type:dataset");
    Ok(())
}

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
fn alma_keeps_the_mms_id_and_the_slash_in_the_title() -> Result<(), EngineError> {
    let alma = include_bytes!("swisscovery.xml");
    let reply = SWISSCOVERY.search("Wellen", 1)?.read(alma, DAY)?;
    let work = select(&reply, "swisscovery:alma:41SLSP_NETWORK/bibs/123")?;
    assert_eq!(work["source"], SWISSCOVERY.name);
    assert_eq!(work["title"], "Wellen / Licht");
    assert_eq!(
        work["author"],
        json!([{"family":"Vale", "given":"Nino"}, {"literal":"Schweiz. Büro für Mondlicht"}])
    );
    assert_eq!(work["editor"], json!([{"family":"Brook", "given":"Zoé"}]));
    assert_eq!(work["issued"]["date-parts"][0], json!([2019]));
    assert_eq!(work["ISBN"], "9780000000422");
    assert_eq!(work["type"], "book");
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
fn canada_uses_the_dataset_page_and_publication_date() -> Result<(), EngineError> {
    let reply = CANADA.search("tides", 2)?.read(DATASETS, DAY)?;
    let first = select(&reply, "canada:invented-tides")?;
    assert_eq!(first["type"], "dataset");
    assert_eq!(first["title"], "Copper tides");
    assert_eq!(first["publisher"], "Example Ocean Office");
    assert_eq!(first["issued"]["date-parts"][0], json!([2024, 7, 25]));
    assert_eq!(first["URL"], "https://open.canada.ca/data/en/dataset/invented-tides");
    assert_eq!(first["DOI"], "10.1234/invented.tides");
    let second = select(&reply, "canada:invented-coves")?;
    assert_eq!(second["title"], "Les criques");
    assert!(second.get("issued").is_none());
    assert_eq!(CANADA.search("tides", 1)?.read(DATASETS, DAY)?.choices.len(), 1);
    Ok(())
}

#[test]
fn untrusted_input_and_unusable_replies_are_not_empty_results() -> Result<(), EngineError> {
    for source in SOURCES {
        for text in [" ", "ice\n", "/Users/test/notes.pdf", &"a".repeat(513)] {
            assert!(source.search(text, 1).is_err());
        }
        assert!(source.search("ice", 0).is_err());
        assert!(source.search("ice", 6).is_err());
    }
    let sru = BNF.search("ice", 3)?;
    assert_eq!(sru.read(FRANCE, "2026-02-29").err(), Some(input()));
    let oversized = vec![b' '; super::super::http::MAX_BODY as usize + 1];
    assert_eq!(sru.read(&oversized, DAY).err(), Some(service()));
    for inner in [
        "<diagnostics><diagnostic/></diagnostics>",
        "<records/>",
        "<records>",
        "<numberOfRecords>0</numberOfRecords>",
    ] {
        let xml = format!(
            r#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/"><numberOfRecords>1</numberOfRecords>{inner}</searchRetrieveResponse>"#
        );
        assert_eq!(sru.read(xml.as_bytes(), DAY).err(), Some(service()));
    }
    let empty = br#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/"><numberOfRecords>0</numberOfRecords></searchRetrieveResponse>"#;
    assert_eq!(sru.read(empty, DAY).err(), Some(not_found()));
    let search = CANADA.search("ice", 1)?;
    let duplicate =
        br#"{"success":true,"result":{"count":2,"results":[{"id":"a","title":"Ice"},{"id":"a","title":"Ice"}]}}"#;
    assert_eq!(CANADA.search("ice", 2)?.read(duplicate, DAY)?.choices.len(), 1);
    for json in [
        r#"{"success":false}"#,
        r#"{"success":true,"result":{"count":1,"results":[{}]}}"#,
        "{",
    ] {
        assert_eq!(search.read(json.as_bytes(), DAY).err(), Some(service()));
    }
    assert_eq!(
        search
            .read(br#"{"success":true,"result":{"count":0,"results":[]}}"#, DAY)
            .err(),
        Some(not_found())
    );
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
fn configured_sru_pages_identify_the_record_but_are_not_the_work_url() -> Result<(), EngineError> {
    for (source, host) in [(LAB, "books.example.org"), (BNF, "invented.bnf.fr")] {
        let config = LabCatalogue {
            name: source.name.into(),
            standard: Standard::Sru,
            address: format!("https://{host}/sru"),
        };
        let search = source.search_at("map", 1, Some(config))?;
        for (target, external) in [(host, false), ("maps.example.org", true)] {
            let url = format!("https://{target}/chart/45");
            let xml = format!(
                r#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/">
              <numberOfRecords>1</numberOfRecords><records><record><recordData>
                <dc xmlns="http://purl.org/dc/elements/1.1/">
                  <title>Lantern Bay</title><type>map</type><identifier>{url}</identifier>
                </dc>
              </recordData></record></records></searchRetrieveResponse>"#
            );
            let reply = search.read(xml.as_bytes(), DAY)?;
            let record = &reply.choices[0].record;
            assert!(record["id"].as_str().unwrap().ends_with(&url));
            assert_eq!(record["URL"].as_str(), external.then_some(url.as_str()));
        }
    }
    Ok(())
}

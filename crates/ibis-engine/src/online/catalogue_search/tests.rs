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
    assert_eq!(first["ISBN"], "9780000000002");
    assert_eq!(first["type"], "book");
    assert!(select(&reply, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-invented2").is_err());
    assert!(select(&reply, "dnb:https://catalogue.bnf.fr/ark:/12148/cb-invented").is_err());
    let full = BNF.search("marées", 2)?.read(FRANCE, DAY)?;
    let second = select(&full, "bnf:https://catalogue.bnf.fr/ark:/12148/cb-invented2")?;
    assert_eq!(second["title"], "Marées de cuivre");
    assert!(second.get("author").is_none());
    Ok(())
}

#[test]
fn default_namespace_and_dc_prefixes_are_interchangeable() -> Result<(), EngineError> {
    let feed =
        br#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/" xmlns:d="http://purl.org/dc/elements/1.1/">
      <numberOfRecords>1</numberOfRecords><records><record><recordData>
      <dc xmlns="http://www.openarchives.org/OAI/2.0/oai_dc/"><d:title>Wellen &#38; Licht</d:title>
      <d:creator>Vale, Pat</d:creator><d:creator>Brook, Jo</d:creator>
      <d:identifier>https://d-nb.info/invented</d:identifier></dc>
      </recordData></record></records></searchRetrieveResponse>"#;
    let reply = DNB.search("Wellen", 2)?.read(feed, DAY)?;
    let record = select(&reply, "dnb:https://d-nb.info/invented")?;
    assert_eq!(record["title"], "Wellen & Licht");
    assert_eq!(record["author"][1]["family"], "Brook");
    let alma = br#"<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/">
      <numberOfRecords>1</numberOfRecords><records><record><recordData>
      <srw_dc:dc xmlns:srw_dc="info:srw/schema/1/dc-schema" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <dc:identifier>edition</dc:identifier><dc:title>Wellen</dc:title>
      <dc:identifier>alma:41SLSP_NETWORK/bibs/123</dc:identifier></srw_dc:dc>
      </recordData></record></records></searchRetrieveResponse>"#;
    let reply = SWISSCOVERY.search("Wellen", 1)?.read(alma, DAY)?;
    assert_eq!(
        select(&reply, "swisscovery:alma:41SLSP_NETWORK/bibs/123")?["source"],
        SWISSCOVERY.name
    );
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

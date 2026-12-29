//! Search identifiers found in every source field, never printed as CSL.
#![cfg(test)]

use ibis_core::contract::{LibraryId, LibraryObject, Record};
use ibis_core::identifier::{Identifier, of_record};
use ibis_sources::zotero::{self, ZoteroItem};
use serde_json::json;

/// Records of a synthetic `.bib` text, by citation key.
fn bib(text: &str) -> Vec<Record> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.bib");
    std::fs::write(&path, text).unwrap();
    let loaded = ibis_sources::load_file(&path).unwrap();
    let mut records: Vec<Record> = loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record.clone()),
            _ => None,
        })
        .collect();
    records.sort_by_key(|record| record.citation_key().unwrap().map(str::to_string));
    records
}

#[test]
fn records_expose_identifiers_from_every_field() {
    let records = bib("@book{a, title={T}, doi={https://doi.org/10.48550/arXiv.2101.00001},
          url={https://pubmed.ncbi.nlm.nih.gov/0012345/}, isbn={0-306-40615-2, 9780306406157},
          number={arXiv:2101.00001}}");
    let ids = of_record(&records[0]);
    for id in [
        Identifier::new("doi", "10.48550/arxiv.2101.00001".into()),
        Identifier::new("isbn", "9780306406157".into()),
        Identifier::new("arxiv", "2101.00001".into()),
        Identifier::new("pmid", "12345".into()),
    ] {
        assert!(ids.contains(&id), "{id:?} in {ids:?}");
    }
}

#[test]
fn extra_identifiers_require_explicit_valid_labels_and_deduplicate() {
    let item: ZoteroItem = serde_json::from_value(json!({
        "key": "SYN00001", "itemType": "book", "title": "Synthetic identifiers",
        "extra": "PMID: 000000555\npmid: 555\nNot PMID: 999\nPMID: 000\nPMID: 1234567890\nPMID: invalid\narXiv: 2101.00001v2"
    })).unwrap();
    let record = zotero::map_item(LibraryId::digest(b"invented"), &item).unwrap().record;
    assert_eq!(
        of_record(&record),
        [
            Identifier::new("doi", "10.48550/arxiv.2101.00001".into()),
            Identifier::new("arxiv", "2101.00001".into()),
            Identifier::new("pmid", "555".into())
        ]
    );
}

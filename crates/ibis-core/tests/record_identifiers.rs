//! Search identifiers stay out of printed CSL fields and citation fingerprints.
#![cfg(test)]
use ibis_core::contract::*;
use serde_json::json;

fn seed() -> GoldenCase {
    serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap()
}
fn changed(case: &GoldenCase, change: impl FnOnce(&mut Record)) -> Snapshot {
    let mut objects: Vec<_> = case.library.objects().iter().map(|item| item.object.clone()).collect();
    let LibraryObject::Record(record) = &mut objects[0] else {
        panic!("synthetic seed");
    };
    change(record);
    Snapshot::new(objects).unwrap()
}

#[test]
fn search_only_identifiers_round_trip_without_invalidating_citation_intent() {
    use ibis_core::identifier::Identifier;
    let case = seed();
    let snapshot = changed(&case, |record| {
        record.identifiers = vec![Identifier::new("arxiv", "2101.00001".into())]
    });
    assert_eq!(
        snapshot.objects()[0].fingerprints.cite,
        case.library.objects()[0].fingerprints.cite
    );
    assert_ne!(
        snapshot.objects()[0].fingerprints.full,
        case.library.objects()[0].fingerprints.full
    );
    let wire = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        wire["objects"][0]["object"]["data"]["identifiers"],
        json!([{"kind":"arxiv","value":"2101.00001"}])
    );
    assert_eq!(serde_json::from_value::<Snapshot>(wire).unwrap(), snapshot);
    let LibraryObject::Record(record) = &snapshot.objects()[0].object else {
        panic!("seed");
    };
    assert_eq!(
        ibis_core::identifier::of_record(record),
        [
            Identifier::new("doi", "10.48550/arxiv.2101.00001".into()),
            Identifier::new("arxiv", "2101.00001".into())
        ]
    );
}

#[test]
fn explicit_identifiers_are_normalized_and_malformed_values_are_ignored() {
    use ibis_core::identifier::{Identifier, of_record};
    let case = seed();
    let snapshot = changed(&case, |record| {
        record.identifiers = vec![
            Identifier::new("doi", " HTTPS://doi.org/10.1000/XYZ ".into()),
            Identifier::new("doi", "not a DOI".into()),
            Identifier::new("doi", "2101.00001".into()),
            Identifier::new("isbn", "ISBN 0-306-40615-2".into()),
            Identifier::new("isbn", "9780306406158".into()),
            Identifier::new("arxiv", " arXiv:2101.00001v2 ".into()),
            Identifier::new("arxiv", "junk".into()),
            Identifier::new("arxiv", "x".repeat(100_000)),
            Identifier::new("pmid", "PMID:0012345".into()),
            Identifier::new("pmid", "000".into()),
        ]
    });
    let LibraryObject::Record(record) = &snapshot.objects()[0].object else {
        panic!("seed");
    };
    assert_eq!(
        of_record(record),
        [
            Identifier::new("doi", "10.1000/xyz".into()),
            Identifier::new("doi", "10.48550/arxiv.2101.00001".into()),
            Identifier::new("isbn", "9780306406157".into()),
            Identifier::new("arxiv", "2101.00001".into()),
            Identifier::new("pmid", "12345".into()),
        ]
    );
}

#[test]
fn a_reference_gives_every_identifier_it_is_written_with() {
    use ibis_core::identifier::{Identifier, identifiers_in, parse_asked, parse_lookup};

    for (text, expected) in [
        ("Preprint. arXiv:2101.00001v2 [cs.CL].", vec![("arxiv", "2101.00001v2")]),
        ("arXiv preprint arXiv: 2101.00001.", vec![("arxiv", "2101.00001")]),
        ("CoRR, abs/2101.00001, 2021.", vec![("arxiv", "2101.00001")]),
        (
            "(https://arxiv.org/abs/math.AG/0601001).",
            vec![("arxiv", "math/0601001")],
        ),
        (
            "Invented. ISBN 978 0 0000 0042 2. PMID: 12345; doi:10.1000/invented.",
            vec![
                ("doi", "10.1000/invented"),
                ("isbn", "9780000000422"),
                ("pmid", "12345"),
            ],
        ),
        (
            "Invented. PMCID: PMC12345. RFC 9110.",
            vec![("pmcid", "PMC12345"), ("rfc", "9110")],
        ),
        // Pages, years and words that only look like a mark.
        ("Invented absolutes, 2101.00001, patented 12345, 2021.", vec![]),
    ] {
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(kind, value)| Identifier::new(kind, value.into()))
            .collect();
        assert_eq!(identifiers_in(text), expected, "{text}");
    }
    let asked = parse_asked("https://arxiv.org/pdf/2101.00001v2.pdf").unwrap();
    assert_eq!(asked.value, "2101.00001v2");
    assert_eq!(asked.of_work(), parse_lookup("arXiv:2101.00001").unwrap());
}

#[test]
fn online_lookup_uses_the_shared_normalizers_and_only_public_lookup_schemes() {
    use ibis_core::identifier::{Identifier, parse_lookup, parse_query};

    for (text, kind, value) in [
        (
            "https://doi.org/10.1000/Invented%3Fpart?discard=invented#section",
            "doi",
            "10.1000/invented?part",
        ),
        ("https://arxiv.org/pdf/2101.00001v2.pdf", "arxiv", "2101.00001"),
        ("PMID:0012345", "pmid", "12345"),
        ("ISBN 978-0-0000-0042-2", "isbn", "9780000000422"),
    ] {
        let expected = Some(Identifier::new(kind, value.into()));
        assert_eq!(parse_query(text), expected);
        assert_eq!(parse_lookup(text), expected);
    }
    assert_eq!(parse_lookup("0012345"), parse_query("PMID:12345"));
    assert!(parse_query("0012345").is_none());
    for text in [
        "978-0-0000-0042-3",
        "https://example.invalid/invented",
        "https://invented@doi.org/10.1000/invented",
        "https://doi.org/10.1000/%2E%2E/invented",
    ] {
        assert!(parse_lookup(text).is_none(), "{text}");
    }
}

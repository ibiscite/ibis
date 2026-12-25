#![cfg(test)]
use ibis_core::{
    contract::*,
    identifier::Identifier,
    search::{SearchScope, SnapshotIndex},
    syntax,
};
use std::sync::Arc;

const ALL_LIBRARIES: SearchScope<'_> = SearchScope {
    libraries: None,
    items: None,
};

fn index() -> SnapshotIndex {
    index_with_keys(&["a", "b", "日本🌙", "any key", "doi"])
}

fn index_with_keys(keys: &[&str]) -> SnapshotIndex {
    let case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    let LibraryObject::Record(base) = case.library.objects()[0].object.clone() else {
        panic!("record")
    };
    let records = keys
        .iter()
        .copied()
        .enumerate()
        .map(|(n, key)| {
            let mut record = base.clone();
            record.id.key = key.into();
            record.citation_keys[0].value = key.into();
            record.aliases = if n == 0 { vec!["old-a".into()] } else { vec![] };
            record.identifiers = vec![Identifier::new(
                "doi",
                if key == "doi" {
                    "10.1000/x-@a".into()
                } else {
                    format!("10.1000/synthetic{n}")
                },
            )];
            record.csl.remove("DOI");
            LibraryObject::Record(record)
        })
        .collect();
    SnapshotIndex::new(Arc::new(Snapshot::new(records).unwrap()))
}

#[test]
fn raw_lists_resolve_marker_keys_before_citation_syntax() {
    let index = index_with_keys(&["a", "b", "c", "[a]", "@a"]);
    for (query, expected) in [
        ("[a], b, c", vec!["[a]", "b", "c"]),
        ("@a, b", vec!["@a", "b"]),
        ("@a; b", vec!["@a", "b"]),
        ("@a\nb", vec!["@a", "b"]),
        ("[A], B, c", vec!["[a]", "b", "c"]),
    ] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            expected,
            "{query}"
        );
        assert!(list.missing.is_empty(), "{query}");
    }
    let list = index
        .pasted_list_within("[a], @a, b PMID:999", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(
        list.hits
            .iter()
            .map(|hit| hit.item.object.id().key.as_str())
            .collect::<Vec<_>>(),
        ["[a]", "@a", "b"]
    );
    assert_eq!(list.missing, ["PMID:999"]);
    // A bracket without a citation is still a literal token. It cannot vanish
    // and turn an incomplete raw-key list into a successful partial list.
    for query in ["[absent], b", "[absent], b, c"] {
        assert!(
            index
                .pasted_list_within(query, ALL_LIBRARIES, &|| false)
                .unwrap()
                .is_none(),
            "{query}"
        );
    }
}

#[test]
fn json_metadata_is_not_read_as_citation_syntax() {
    let index = index();
    for field in ["citation-key", "citationKey"] {
        let query = serde_json::json!([{field: "a", "title": "}][#b]", "note": "[@absent] #cite(<b>)"}]).to_string();
        let list = index
            .pasted_list_within(&query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            ["a"],
            "{query}"
        );
        assert!(list.missing.is_empty(), "{query}");
        let followed = format!("{query} @b");
        let list = index
            .pasted_list_within(&followed, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
    }
    for query in [r#"@a [{"title": "}][#b]",}] @日本🌙"#, r#"@a ["}][#b]",] @日本🌙"#] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            ["a", "日本🌙"],
            "{query}"
        );
        assert!(list.missing.is_empty(), "{query}");
    }
}

#[test]
fn citation_syntaxes_ignore_locators_and_preserve_paste_order() {
    let index = index();
    for query in [
        "[@b; -@a, p. 4; @b]",
        "\\cite{b,a,b}",
        "\\parencite[see][pp. 4–8]{b,a,b}",
        "#cite(<b>, <a>, supplement: [p. 4])",
        "@b @a",
        "[@b; @a",
        "[[see @b]; @a]",
        "\\cite{b,a",
    ] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        let keys: Vec<_> = list.hits.iter().map(|hit| hit.item.object.id().key.as_str()).collect();
        assert_eq!(keys, ["b", "a"], "{query}");
        assert!(list.missing.is_empty(), "{query}");
        assert!(
            list.hits
                .iter()
                .all(|hit| hit.score == 3000 && !hit.typo && !hit.partial)
        );
    }
    let list = index
        .pasted_list_within("@{any key} @日本🌙", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(list.hits.len(), 2);
    assert_eq!(list.hits[0].item.object.id().key, "any key");
}

#[test]
fn a_key_written_exactly_names_no_other_spelling() {
    let index = index_with_keys(&["vale2020", "Vale2020", "b"]);
    for (query, expected) in [
        ("@vale2020 @b", vec!["vale2020", "b"]),
        ("Vale2020, b", vec!["Vale2020", "b"]),
        ("@Vale2020 @vale2020", vec!["Vale2020", "vale2020"]),
        ("@VALE2020", vec!["Vale2020", "vale2020"]),
    ] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        let keys: Vec<_> = list.hits.iter().map(|hit| hit.item.object.id().key.as_str()).collect();
        assert_eq!(keys, expected, "{query}");
        assert!(list.missing.is_empty(), "{query}");
    }
}

#[test]
fn plain_keys_and_identifiers_require_every_entry_to_match() {
    let index = index();
    for query in [
        "b\na",
        "b,a",
        "b; a",
        "b\ta",
        "b a",
        "B,OLD-A",
        "10.1000/synthetic1 https://doi.org/10.1000/synthetic0",
    ] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"],
            "{query}"
        );
    }
    for query in ["", "a", "a missing", "a, missing", "sleep, memory", "a@example.invalid"] {
        assert!(
            index
                .pasted_list_within(query, ALL_LIBRARIES, &|| false)
                .unwrap()
                .is_none(),
            "{query}"
        );
    }
    let list = index
        .pasted_list_within("@missing @a @missing", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(list.missing, ["missing"]);
    assert_eq!(list.hits.len(), 1);
    // Explicit citation syntax denotes keys, never a guessed DOI.
    let list = index
        .pasted_list_within("@{10.1000/synthetic0}", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert!(list.hits.is_empty());
    assert_eq!(list.missing, ["10.1000/synthetic0"]);
}

#[test]
fn lists_keep_scope_cancellation_and_work_limits() {
    let index = index();
    let list = index
        .pasted_list_within(
            "@a @b",
            SearchScope {
                libraries: Some(&[]),
                items: None,
            },
            &|| false,
        )
        .unwrap()
        .unwrap();
    assert!(list.hits.is_empty());
    assert_eq!(list.missing, ["a", "b"]);
    assert!(index.pasted_list_within("@a @b", ALL_LIBRARIES, &|| true).is_none());
    // Overflow must never turn into a silently truncated list.
    assert!(
        index
            .pasted_list_within(&"@a ".repeat(1001), ALL_LIBRARIES, &|| false)
            .unwrap()
            .is_none()
    );
    assert!(
        index
            .pasted_list_within(&format!("@{{{}}}", "z".repeat(65_537)), ALL_LIBRARIES, &|| false)
            .unwrap()
            .is_none()
    );
}

#[test]
fn hostile_syntax_and_duplicate_aliases_remain_bounded() {
    let index = index();
    let list = index
        .pasted_list_within("a,OLD-A,a", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(list.hits.len(), 1);
    let list = index
        .pasted_list_within(&"@a ".repeat(1000), ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(list.hits.len(), 1);
    for query in [
        "\\cite[".repeat(8000),
        "👩🏽‍💻 @a \\cite{日本🌙".into(),
        "\\cite".repeat(10_000),
    ] {
        let _ = index.pasted_list_within(&query, ALL_LIBRARIES, &|| false).unwrap();
    }
    let checks = std::cell::Cell::new(0);
    assert!(
        index
            .pasted_list_within("@a @b", ALL_LIBRARIES, &|| {
                checks.set(checks.get() + 1);
                checks.get() > 1
            })
            .is_none()
    );
}

#[test]
fn complete_identifiers_win_over_internal_citation_markers() {
    let case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    let LibraryObject::Record(base) = case.library.objects()[0].object.clone() else {
        panic!("record")
    };
    let records = ["a", "b", "punctuation"]
        .into_iter()
        .map(|key| {
            let mut record = base.clone();
            record.id.key = key.into();
            record.citation_keys[0].value = key.into();
            record.csl.remove("DOI");
            record.identifiers = if key == "punctuation" {
                vec![Identifier::new("doi", "10.1000/x;@b".into())]
            } else {
                vec![]
            };
            LibraryObject::Record(record)
        })
        .collect();
    let index = SnapshotIndex::new(Arc::new(Snapshot::new(records).unwrap()));
    for query in [
        "https://doi.org/10.1000/x;@b",
        "https://doi.org/10.1000/x%3B%40b",
        "doi:10.1000/x;@b",
        "doi: 10.1000/x;@b",
        "doi 10.1000/x;@b",
        "DOI:\t10.1000/x;@b",
        "10.1000/x;@b",
    ] {
        let list = index
            .pasted_list_within(query, ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            list.hits
                .iter()
                .map(|hit| hit.item.object.id().key.as_str())
                .collect::<Vec<_>>(),
            ["punctuation"],
            "{query}"
        );
        assert!(list.missing.is_empty());
    }
    let list = index
        .pasted_list_within("doi: 10.1000/x;@b @a", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(
        list.hits
            .iter()
            .map(|hit| hit.item.object.id().key.as_str())
            .collect::<Vec<_>>(),
        ["punctuation", "a"]
    );
    assert!(list.missing.is_empty());
    for token in ["https://doi.org/10.1000/absent;@b", "doi: 10.1000/absent;@b"] {
        let list = index
            .pasted_list_within(&format!("@a {token}"), ALL_LIBRARIES, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(list.hits.len(), 1, "{token}");
        assert_eq!(list.missing, [token]);
    }
}

#[test]
fn mixed_keys_and_identifiers_keep_order_and_report_every_missing_item() {
    let index = index();
    let list = index
        .pasted_list_within(
            "@a; 10.1000/synthetic1; @日本🌙; https://doi.org/10.1000/synthetic0",
            ALL_LIBRARIES,
            &|| false,
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        list.hits
            .iter()
            .map(|hit| hit.item.object.id().key.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "日本🌙"]
    );
    assert!(list.missing.is_empty());
    let list = index
        .pasted_list_within(
            "PMID: 999; @b; doi: 10.1000/absent; @absent; pmid:0999; 10.1000/absent",
            ALL_LIBRARIES,
            &|| false,
        )
        .unwrap()
        .unwrap();
    assert_eq!(list.hits.len(), 1);
    assert_eq!(list.missing, ["PMID: 999", "doi: 10.1000/absent", "absent"]);
    let list = index
        .pasted_list_within("PMID:999 10.1000/absent", ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap();
    assert!(list.hits.is_empty());
    assert_eq!(list.missing, ["PMID:999", "10.1000/absent"]);
}

fn round_trip(caps: &syntax::SyntaxCapabilities, keys: &[String], form: CitationForm, noted: bool, title: &str) {
    // Markers name Zotero items. BibTeX, DOI links and RIS share metadata.
    if matches!(
        caps.syntax,
        "scannable-cite" | "bibtex" | "doi-links" | "ris" | "citation-cff" | "csv"
    ) {
        return;
    }
    let case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap();
    let LibraryObject::Record(base) = case.library.objects()[0].object.clone() else {
        panic!("record")
    };
    let mut request = case.request.clone();
    request.output = OutputSpec::Key {
        syntax: caps.syntax.into(),
        command: caps.command.map(str::to_owned),
    };
    request.keep_order = true;
    request.form = form;
    let records: Vec<_> = keys
        .iter()
        .map(|key| {
            let mut record = base.clone();
            record.id.key = key.clone();
            record.citation_keys[0].value = key.clone();
            record.csl.insert("title".into(), title.into());
            LibraryObject::Record(record)
        })
        .collect();
    let snapshot = Arc::new(Snapshot::new(records).unwrap());
    // Each format has its documented key restrictions. Only keys the writer
    // accepts are round-trippable; every format must still render a real list.
    let items: Vec<_> = keys
        .iter()
        .map(|key| CitationItem {
            item: ItemRef {
                library: base.id.library.clone(),
                key: key.clone(),
            },
            expected_cite: None,
            prefix: if noted {
                vec![TextRun {
                    text: "see".into(),
                    ..TextRun::default()
                }]
            } else {
                vec![]
            },
            suffix: if noted {
                vec![TextRun {
                    text: "note".into(),
                    ..TextRun::default()
                }]
            } else {
                vec![]
            },
            locator: noted.then(|| Locator {
                term: LocatorTerm::Page,
                value: "4–8".into(),
            }),
            ..case.request.items[0].clone()
        })
        .filter(|item| {
            request.items = vec![item.clone()];
            syntax::cite(&snapshot, &request).unwrap().copy_content(1).is_some()
        })
        .collect();
    assert!(items.len() >= 2, "{caps:?}");
    let expected: Vec<_> = items.iter().map(|item| item.item.key.clone()).collect();
    request.items = items;
    let written = syntax::cite(&snapshot, &request).unwrap();
    assert!(
        written.copy_content(request.items.len()).is_some(),
        "{caps:?}: {:?}",
        written.outcomes
    );
    let index = SnapshotIndex::new(snapshot);
    let read = index
        .pasted_list_within(&written.text, ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap_or_else(|| panic!("not a list: {caps:?}: {}", written.text));
    assert!(
        read.missing.is_empty(),
        "{caps:?}: {}: {:?}",
        written.text,
        read.missing
    );
    assert_eq!(
        read.hits
            .iter()
            .map(|hit| hit.item.object.id().key.clone())
            .collect::<Vec<_>>(),
        expected,
        "{caps:?}: {}",
        written.text
    );
    let followed = format!("{} PMID:999", written.text);
    let read = index
        .pasted_list_within(&followed, ALL_LIBRARIES, &|| false)
        .unwrap()
        .unwrap_or_else(|| panic!("not a list: {caps:?}: {followed}"));
    assert_eq!(read.missing, ["PMID:999"], "{caps:?}: {followed}");
    assert_eq!(
        read.hits
            .iter()
            .map(|hit| hit.item.object.id().key.clone())
            .collect::<Vec<_>>(),
        expected,
        "{caps:?}: {followed}"
    );
}

#[test]
fn every_writer_syntax_round_trips_unicode_and_punctuation_keys() {
    let keys = [
        "b",
        "a",
        "日本🌙",
        "a:b",
        "quote\"key",
        "slash\\key",
        "semi;key",
        "x@y",
        "x[bracket]",
        "x<angle>",
        "x&entity",
        "x`tick",
        "x#hash",
        "x'quote",
        "x%mark",
        "tail.",
        "backslash\\",
        "[a]",
        "@a",
    ];
    for caps in &syntax::CAPABILITIES {
        round_trip(caps, &keys.map(str::to_owned), CitationForm::Normal, false, "}][#b]");
    }
}

#[test]
fn writer_multikey_forms_and_notes_round_trip_without_becoming_keys() {
    for caps in &syntax::CAPABILITIES {
        for &form in caps.forms.iter().filter(|form| !caps.single_item_forms.contains(form)) {
            round_trip(
                caps,
                &["b".into(), "a".into(), "日本🌙".into()],
                form,
                true,
                "Synthetic title",
            );
        }
    }
}

#![cfg(test)]
use ibis_core::contract::*;
use ibis_csl::{FormatError, Formatter};
use serde_json::json;

// Isolate wall-clock measurements from unrelated formatter instances in this binary.
static FORMAT_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn sample() -> (Snapshot, CitationRequest) {
    let id = ItemRef {
        library: LibraryId::digest(b"synthetic-format-library"),
        key: "example".into(),
    };
    let csl=serde_json::from_value(json!({"type":"book","title":"Synthetic signals","author":[{"family":"Taylor","given":"Avery"}],"issued":{"date-parts":[[2026]]},"publisher":"Imaginary Press"})).unwrap();
    let snapshot = Snapshot::new(vec![LibraryObject::Record(Record {
        added_at: None,
        id: id.clone(),
        csl,
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
    })])
    .unwrap();
    let request = CitationRequest {
        items: vec![CitationItem::new(id)],
        form: CitationForm::Normal,
        keep_order: false,
        output: OutputSpec::Csl { style: "apa".into() },
        input_language: None,
        strict: false,
        output_locale: None,
    };
    (snapshot, request)
}

/// A document's one citation, of its first item, in the text.
fn first_cluster() -> ibis_csl::Cluster {
    ibis_csl::Cluster {
        items: vec![0],
        note: 0,
        unsorted: false,
    }
}

#[test]
fn document_citations_require_processor_evidence_of_a_locator() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (snapshot, mut request) = sample();
    request.output = OutputSpec::Csl { style: "nature".into() };
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "1".into(),
    });
    let formatter = Formatter::new().unwrap();
    let output = ibis_csl::ResolvedOutput::new("nature", None).unwrap();
    let answer = formatter
        .submit_document(&snapshot, &request, &output, &[first_cluster()])
        .unwrap()
        .wait_document(|_, _| ())
        .unwrap();
    let ibis_csl::DocumentAnswer::Formatted(formatted) = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(formatted.unprinted_locators, vec![0]);
}

#[test]
fn a_page_that_ibid_stands_for_counts_as_printed() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (snapshot, mut request) = sample();
    request.output = OutputSpec::Csl {
        style: "civilta-italiana".into(),
    };
    request.items.push(request.items[0].clone());
    let clusters = [0, 1].map(|index| ibis_csl::Cluster {
        items: vec![index],
        note: index as u32 + 1,
        unsorted: false,
    });
    let formatter = Formatter::new().unwrap();
    // The second has no next digit or letter to compare with.
    for page in ["7", "\u{667}"] {
        for item in &mut request.items {
            item.locator = Some(Locator {
                term: LocatorTerm::Page,
                value: page.into(),
            });
        }
        let answer = formatter
            .submit_document(
                &snapshot,
                &request,
                &ibis_csl::ResolvedOutput::new("civilta-italiana", None).unwrap(),
                &clusters,
            )
            .unwrap()
            .wait_document(|_, _| ())
            .unwrap();
        let ibis_csl::DocumentAnswer::Formatted(formatted) = answer else {
            panic!("{answer:?}")
        };
        let second: String = formatted.citations[1].iter().map(|run| run.text.as_str()).collect();
        assert_eq!(
            (second.as_str(), formatted.unprinted_locators.as_slice()),
            ("Ibid.", [].as_slice())
        );
    }
}

#[test]
fn a_citation_in_the_text_between_two_notes_does_not_hide_the_page_ibid_stands_for() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (snapshot, mut request) = sample();
    let output = ibis_csl::ResolvedOutput::new("civilta-italiana", None).unwrap();
    request.output = OutputSpec::Csl {
        style: "civilta-italiana".into(),
    };
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "7".into(),
    });
    request.items = vec![request.items[0].clone(); 3];
    let clusters = [(0, 1), (1, 0), (2, 2)].map(|(index, note)| ibis_csl::Cluster {
        items: vec![index],
        note,
        unsorted: false,
    });
    let answer = Formatter::new()
        .unwrap()
        .submit_document(&snapshot, &request, &output, &clusters)
        .unwrap()
        .wait_document(|_, _| ())
        .unwrap();
    let ibis_csl::DocumentAnswer::Formatted(formatted) = answer else {
        panic!("{answer:?}")
    };
    let last: String = formatted.citations[2].iter().map(|run| run.text.as_str()).collect();
    assert_eq!(
        (last.as_str(), formatted.unprinted_locators.as_slice()),
        ("Ibid.", [].as_slice())
    );
}

#[test]
fn document_bibliographies_validate_editor_lists_as_well_as_authors() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = library(&[json!({
        "type": "chapter", "title": "Invented Lanterns", "container-title": "Invented Volume",
        "author": [{"family": "Vale", "given": "Avery"}],
        "editor": [{"family": "Fen", "given": "Robin"}, {"literal": "others"}],
        "issued": {"date-parts": [[2024]]}, "page": "1-20", "publisher": "Imaginary Press"
    })]);
    let request = selection(&snapshot, "apa", false);
    let formatter = Formatter::new().unwrap();
    let output = ibis_csl::ResolvedOutput::new("apa", None).unwrap();
    assert_eq!(
        formatter
            .submit_document(&snapshot, &request, &output, &[first_cluster()])
            .unwrap()
            .wait_document(|_, _| ())
            .unwrap(),
        ibis_csl::DocumentAnswer::Refused(vec![(0, CitationError::UnsupportedForm)])
    );
}

#[test]
fn a_document_citing_only_a_sparse_record_is_refused_for_missing_details() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = library(&[json!({"type": "book", "publisher": "Invented Press"})]);
    let request = selection(&snapshot, "apa", false);
    let formatter = Formatter::new().unwrap();
    let output = ibis_csl::ResolvedOutput::new("apa", None).unwrap();
    assert_eq!(
        formatter
            .submit_document(&snapshot, &request, &output, &[first_cluster()])
            .unwrap()
            .wait_document(|_, _| ())
            .unwrap(),
        ibis_csl::DocumentAnswer::Refused(vec![(0, CitationError::MissingDetails)])
    );
}

#[test]
fn document_narrative_authors_allow_complete_bibliography_editor_lists() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = library(&[json!({
        "type": "chapter", "title": "Invented Lanterns", "container-title": "Invented Volume",
        "author": [{"family": "Vale", "given": "Avery"}],
        "editor": [{"family": "Fen", "given": "Robin"}, {"family": "Reed", "given": "Alex"}],
        "issued": {"date-parts": [[2024]]}, "page": "1-20", "publisher": "Imaginary Press"
    })]);
    let mut request = selection(&snapshot, "apa", false);
    request.form = CitationForm::Narrative;
    let output = ibis_csl::ResolvedOutput::new("apa", None).unwrap();
    let answer = Formatter::new()
        .unwrap()
        .submit_document(&snapshot, &request, &output, &[first_cluster()])
        .unwrap()
        .wait_document(|_, _| ())
        .unwrap();
    let ibis_csl::DocumentAnswer::Formatted(formatted) = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(
        formatted.citations[0]
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>(),
        "Vale (2024)"
    );
    let entry: String = formatted.entries[0]
        .content
        .iter()
        .map(|run| run.text.as_str())
        .collect();
    assert!(entry.contains("R. Fen & A. Reed"), "{entry}");
}

#[test]
fn failed_startup_warmup_leaves_the_first_citation_available() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    assert_eq!(
        formatter.warm("invented-missing-style", None),
        Err(FormatError::UnsupportedStyle)
    );
    assert_eq!(
        formatter.warm("apa", Some("invented-missing-locale")),
        Err(FormatError::InvalidLocale)
    );
    let (snapshot, request) = sample();
    let preview = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(preview.text, "(Taylor, 2026)");
    assert!(preview.copy_content(1).is_some());
}

#[test]
fn shelf_spans_follow_processor_order_without_changing_citation_meaning() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = library(&[
        json!({"type":"book","title":"Synthetic Z","author":[{"family":"Zulu"}],"issued":{"date-parts":[[2024]]}}),
        json!({"type":"book","title":"Synthetic A","author":[{"family":"Alpha"}],"issued":{"date-parts":[[2021]]}}),
    ]);
    let formatter = Formatter::new().unwrap();
    for (style, _) in ibis_csl::STYLES {
        let request = selection(&snapshot, style, false);
        let result = formatter.format(&snapshot, &request).unwrap();
        let plain: String = result
            .display
            .nodes
            .iter()
            .flat_map(|node| &node.content)
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(plain, result.text, "{style}: every character belongs to the display");
        for (item, requested) in request.items.iter().enumerate().take(2) {
            let owned: String = result
                .display
                .nodes
                .iter()
                .filter(|node| node.item == Some(item))
                .flat_map(|node| &node.content)
                .map(|run| run.text.as_str())
                .collect();
            let id = &requested.item;
            let LibraryObject::Record(record) = &snapshot.get(id).unwrap().object else {
                panic!("record")
            };
            let family = record.csl["author"][0]["family"].as_str().unwrap();
            assert!(owned.contains(family), "{style}: item {item} owns its rendered name");
        }
        assert!(result.copy_content(2).is_some());
    }
}

#[test]
fn formats_canonical_text_html_rtf_and_numeric_fallback() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.text, "(Taylor, 2026)");
    assert!(result.html.as_ref().unwrap().contains("Taylor"));
    assert!(result.rtf.as_ref().unwrap().starts_with("{\\rtf1"));
    assert!(result.copy_content(1).is_some());
    request.form = CitationForm::BibliographyOnly;
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.text, "Taylor, A. (2026). Synthetic signals. Imaginary Press.");
    assert!(
        result
            .display
            .nodes
            .iter()
            .flat_map(|node| &node.content)
            .any(|run| run.italic && run.text == "Synthetic signals")
    );
    request.form = CitationForm::Normal;
    request.output = OutputSpec::Csl { style: "ieee".into() };
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.text, "A. Taylor, Synthetic signals. Imaginary Press, 2026.");
    assert!(result.notices.contains(&Notice::ReferenceEntry));
    assert!(!result.text.contains("[1]"));
}

#[test]
fn a_style_without_inline_locators_reports_what_the_citation_leaves_out() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (snapshot, mut request) = sample();
    let formatter = Formatter::new().unwrap();
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "777".into(),
    });
    for (style, text, loses_locator) in [
        ("ecology", "(Taylor 2026 p. 777)", false),
        ("ecology-letters", "(Taylor 2026)", true),
        ("ieee", "A. Taylor, Synthetic signals. Imaginary Press, 2026.", true),
        // Prints a locator for legal references only, not for this book.
        ("apa-cv", "Taylor, A. (2026). Synthetic signals. Imaginary Press.", true),
    ] {
        request.output = OutputSpec::Csl { style: style.into() };
        let result = formatter.format(&snapshot, &request).unwrap();
        assert_eq!(result.text, text, "{style}");
        assert!(result.copy_content(1).is_some(), "{style}");
        let losses: Vec<_> = result
            .losses
            .iter()
            .filter(|loss| loss.field == LossField::Locator)
            .collect();
        let expected = Loss {
            item: Some(0),
            field: LossField::Locator,
            reason: LossReason::Unsupported,
        };
        assert_eq!(
            losses.as_slice(),
            loses_locator.then_some(&expected).as_slice(),
            "{style}"
        );
    }
    request.output = OutputSpec::Csl {
        style: "ecology-letters".into(),
    };
    request.items[0].locator.as_mut().unwrap().value.clear();
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(
        result.outcomes,
        [ItemOutcome::Refused {
            item: 0,
            error: CitationError::InvalidLocator
        }]
    );
    assert!(result.copy_content(1).is_none());
    assert!(result.losses.is_empty());
    // A locator can change only the punctuation between grouped cites. The
    // first work's own text still shows that its page was left out.
    let snapshot = library(&[
        json!({"type":"book","title":"Synthetic orbit","author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}}),
        json!({"type":"book","title":"Synthetic tide","author":[{"family":"Vale"}],"issued":{"date-parts":[[2025]]}}),
    ]);
    let mut request = selection(&snapshot, "annual-review-of-astronomy-and-astrophysics", false);
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "777".into(),
    });
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.text, "(Vale 2024; 2025)");
    assert_eq!(
        result.losses,
        [Loss {
            item: Some(0),
            field: LossField::Locator,
            reason: LossReason::Unsupported,
        }]
    );

    // A style that prints the record's own page when there is no locator
    // still prints the locator: that page is not a loss.
    let snapshot = library(&[
        json!({"type":"article-journal","title":"Synthetic tides","author":[{"family":"Vale"}],
        "container-title":"Journal of Tests","page":"417","issued":{"date-parts":[[2024]]}}),
    ]);
    let mut request = selection(&snapshot, "chicago-notes-bibliography", false);
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "417".into(),
    });
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(result.text.contains("417"), "{}", result.text);
    assert!(
        result.losses.iter().all(|loss| loss.field != LossField::Locator),
        "{:?}",
        result.losses
    );
}

#[test]
fn malformed_and_empty_requests_refuse_without_source_details() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.output = OutputSpec::Csl {
        style: "untrusted/path".into(),
    };
    assert_eq!(
        formatter.format(&snapshot, &request),
        Err(FormatError::UnsupportedStyle)
    );
    request.output = OutputSpec::Csl { style: "apa".into() };
    request.items.clear();
    assert_eq!(
        formatter.format(&snapshot, &request),
        Err(FormatError::Citation(CitationError::EmptySelection))
    );
}

fn library(items: &[serde_json::Value]) -> Snapshot {
    Snapshot::new(
        items
            .iter()
            .enumerate()
            .map(|(index, csl)| {
                LibraryObject::Record(Record {
                    added_at: None,
                    id: ItemRef {
                        library: LibraryId::digest(b"synthetic-format-library"),
                        // Snapshot sorts identities; preserve fixture order beyond ten records.
                        key: format!("work-{index:04}"),
                    },
                    csl: serde_json::from_value(csl.clone()).unwrap(),
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                })
            })
            .collect(),
    )
    .unwrap()
}
fn selection(snapshot: &Snapshot, style: &str, bibliography: bool) -> CitationRequest {
    let (_, mut request) = sample();
    request.output = OutputSpec::Csl { style: style.into() };
    request.form = if bibliography {
        CitationForm::BibliographyOnly
    } else {
        CitationForm::Normal
    };
    request.items = snapshot
        .objects()
        .iter()
        .map(|object| CitationItem {
            item: object.object.id().clone(),
            ..request.items[0].clone()
        })
        .collect();
    request
}

#[test]
fn apa_keeps_prose_and_reports_withheld_fields() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[
        json!({"type":"book","title":"Why /etc/passwd is world-readable","author":[{"family":"Fen","given":"Ada"}],"issued":{"date-parts":[[2001]]}}),
    ]);
    let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
    assert!(result.text.contains("/etc/passwd"), "{}", result.text);
    assert!(result.losses.is_empty());
    let snapshot = library(&[
        json!({"type":"book","title":"/home/ada/draft.pdf","author":[{"family":"Fen","given":"~/private"}],"issued":{"date-parts":[[2001]]}}),
    ]);
    for bibliography in [false, true] {
        let result = formatter
            .format(&snapshot, &selection(&snapshot, "apa", bibliography))
            .unwrap();
        for field in [LossField::Name, LossField::Title] {
            assert!(
                result
                    .losses
                    .iter()
                    .any(|loss| loss.item == Some(0) && loss.field == field),
                "{result:?}"
            );
        }
    }
}

#[test]
fn formatted_outputs_drop_entity_encoded_device_paths() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let mut leaks = Vec::new();
    for title in [
        "&#x66;ile:&#x2f;&#x2f;&#x2f;home/invented/secret.pdf",
        "&#67;&#58;&#92;invented&#92;secret.pdf",
        "&#102;ile:&#47;&#x2f;&#47;home/invented/secret.pdf",
    ] {
        let snapshot = library(&[json!({
            "type":"book", "title":title, "publisher":"Invented Press",
            "author":[{"family":"Taylor"}], "issued":{"date-parts":[[2026]]}
        })]);
        let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
        assert!(
            result.text.contains("Taylor") && result.text.contains("Invented Press"),
            "{}",
            result.text
        );
        assert!(result.copy_content(1).is_some());
        for text in [Some(result.text), result.html, result.rtf].into_iter().flatten() {
            if text.contains("secret") {
                leaks.push(text);
            }
        }
    }
    assert!(leaks.is_empty(), "{leaks:?}");
}

#[test]
fn formatted_outputs_keep_decoded_literal_text_and_rich_markup() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = library(&[json!({
        "type":"book", "title":"<i>Invented</i>&#10;atlas &lt;b&gt;e&#x301;&lt;/b&gt; &amp;lt;i&amp;gt;",
        "author":[{"family":"D&#111;e"}], "issued":{"date-parts":[[2026]]},
        "publisher":r"C:&lt;i&gt;&lt;/i&gt;\invented\literal.pdf"
    })]);
    let result = Formatter::new()
        .unwrap()
        .format(&snapshot, &selection(&snapshot, "apa", true))
        .unwrap();
    assert!(result.text.contains("Doe."), "{}", result.text);
    assert!(
        result.text.contains("Invented atlas <b>é</b> &lt;i&gt;"),
        "{}",
        result.text
    );
    assert!(
        result.text.contains(r"C:<i></i>\invented\literal.pdf"),
        "{}",
        result.text
    );
    assert!(!result.text.contains(r"C:\invented"), "{}", result.text);
    assert!(
        result.html.as_deref().unwrap().contains("&#60;b&#62;é&#60;/b&#62;"),
        "{:?}",
        result.html
    );
    assert!(result.copy_content(1).is_some());
}

#[test]
fn formatted_dois_use_checked_text_before_url_encoding_and_markup() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let mut failures = Vec::new();
    for (doi, expected) in [
        ("https://doi.org/&#47;home/invented/secret.pdf", None),
        ("&#100;oi:&#47;home/invented/secret.pdf", None),
        ("10.1000/<invented>", Some("https://doi.org/10.1000/%3Cinvented%3E")),
    ] {
        let snapshot = library(&[json!({"type":"book", "title":"Invented atlas", "DOI":doi})]);
        let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
        assert!(result.copy_content(1).is_some());
        for text in [Some(result.text), result.html, result.rtf].into_iter().flatten() {
            if text.contains("secret") || expected.is_some_and(|expected| !text.contains(expected)) {
                failures.push(text);
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_doi_links_the_same_whatever_was_cited_before_it() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let work = |title: &str, doi: &str| json!({"type":"book", "title":title, "DOI":doi});
    let after = work("Invented second atlas", "10.1000/%3Cinvented%3E");
    let mut links = vec![];
    for items in [
        vec![after.clone()],
        vec![work("Invented atlas", "10.1000/<invented>"), after],
    ] {
        let snapshot = library(&items);
        let html = formatter
            .format(&snapshot, &selection(&snapshot, "apa", true))
            .unwrap()
            .html
            .unwrap();
        let second = html.rsplit("Invented second atlas").next().unwrap().to_owned();
        links.push(second);
    }
    // The DOI holds a percent sign, which its address encodes.
    assert!(
        links[0].contains("https://doi.org/10.1000/%253Cinvented%253E"),
        "{}",
        links[0]
    );
    assert_eq!(links[0], links[1]);
}

#[test]
fn links_take_their_address_from_the_record_however_the_style_prints_it() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let long = format!("https://example.org/lanterns?signature={}", "a".repeat(400));
    for (style, field, value, href) in [
        (
            "apa",
            "URL",
            "HTTPS://example.org/lanterns",
            "HTTPS://example.org/lanterns".to_owned(),
        ),
        (
            "ieee",
            "DOI",
            "10.1234/synthetic&part",
            "https://doi.org/10.1234/synthetic&#38;part".to_owned(),
        ),
        ("apa", "URL", long.as_str(), long.clone()),
    ] {
        let snapshot = library(&[json!({"type":"article-journal", "title":"Invented atlas", field: value})]);
        let html = formatter
            .format(&snapshot, &selection(&snapshot, style, true))
            .unwrap()
            .html
            .unwrap();
        assert!(html.contains(&format!("<a href=\"{href}\">")), "{style}: {html}");
    }
}

#[test]
fn a_year_range_takes_its_own_dates_formatting() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[json!({
        "type":"book", "title":"Invented atlas", "author":[{"family":"Noor", "given":"Ada"}],
        "issued":{"date-parts":[[2021], [2024]]}
    })]);
    for (bibliography, expected) in [(false, "(Noor, 2021–2024)"), (true, "<b>2021–2024</b>")] {
        let html = formatter
            .format(&snapshot, &selection(&snapshot, "new-phytologist", bibliography))
            .unwrap()
            .html
            .unwrap();
        assert!(html.contains(expected), "{html}");
    }
}

#[test]
fn apa_prints_rich_text_titles_with_whitespace_before_closing_tags() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[json!({
        "type":"article-journal", "title":"Invented <span class=\"nocase\">DNA </span> study",
        "author":[{"family":"Taylor"}], "issued":{"date-parts":[[2026]]}
    })]);
    let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
    assert_eq!(result.text, "Taylor. (2026). Invented DNA  study.");
    assert!(result.copy_content(1).is_some());
}

#[test]
fn apa_prints_years_from_whitespace_padded_numeric_date_parts() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for year in [" 2026 ", "2026\n"] {
        let snapshot = library(&[json!({
            "type":"article-journal", "title":"Invented study",
            "author":[{"family":"Taylor"}], "issued":{"date-parts":[[year, " 5 ", "1\n"]]}
        })]);
        let mut request = selection(&snapshot, "apa", false);
        request.form = CitationForm::YearOnly;
        let result = formatter.format(&snapshot, &request).unwrap();
        assert_eq!(result.text, "(2026)", "{year:?}");
        assert!(result.copy_content(1).is_some());
    }
}

#[test]
fn all_styles_match_node_for_multilingual_text_html_and_rtf() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    use std::io::Write;
    use std::process::{Command, Stdio};
    let items: Vec<serde_json::Value> = serde_json::from_str(include_str!("reference-cases.json")).unwrap();
    let snapshot = library(&items);
    let formatter = Formatter::new().unwrap();
    let mut oracle_inputs = Vec::new();
    let mut actual = Vec::new();
    for (style, _) in ibis_csl::STYLES {
        for bibliography in [false, true] {
            let request = selection(&snapshot, style, bibliography);
            actual.push(formatter.format(&snapshot, &request).unwrap());
            let oracle_items: Vec<_> = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let mut item = item.clone();
                    item["id"] = json!(format!("ibis-{index}"));
                    item
                })
                .collect();
            let cites:Vec<_>=(0..items.len()).map(|index|json!({"id":format!("ibis-{index}"),"prefix":"","suffix":"","suppress-author":false,"author-only":false})).collect();
            oracle_inputs.push(json!({"style":style,"items":oracle_items,"cites":cites,"bibliography":bibliography||style=="ieee","keep_order":false,"locale":null}));
        }
        if !matches!(style, "ieee" | "modern-language-association") {
            for issued in [
                Some(json!({"date-parts":[[2026]]})),
                None,
                Some(json!({"date-parts":[[0]]})),
            ] {
                let mut item = json!({"type":"book","title":"Synthetic signals","author":[{"family":"Taylor"}]});
                if let Some(issued) = issued {
                    item["issued"] = issued;
                }
                let snapshot = library(&[item.clone()]);
                let mut request = selection(&snapshot, style, false);
                request.form = CitationForm::YearOnly;
                actual.push(formatter.format(&snapshot, &request).unwrap());
                item["id"] = json!("ibis-0");
                oracle_inputs.push(json!({"style":style,"items":[item],"cites":[{"id":"ibis-0","suppress-author":true,"year-only":true}],"bibliography":false,"keep_order":false,"locale":null}));
            }
        }
    }
    let mut node = Command::new(std::env::var("IBIS_NODE").unwrap_or_else(|_| "node".into()))
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/node-oracle.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    node.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&oracle_inputs).unwrap())
        .unwrap();
    let expected = node.wait_with_output().unwrap();
    assert!(
        expected.status.success(),
        "Node oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    let expected: Vec<serde_json::Value> = serde_json::from_slice(&expected.stdout).unwrap();
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual.text, expected["text"].as_str().unwrap(), "text case {index}");
        assert_eq!(actual.html.as_deref(), expected["html"].as_str(), "HTML case {index}");
        assert_eq!(actual.rtf.as_deref(), expected["rtf"].as_str(), "RTF case {index}");
        assert!(actual.copy_content(actual.outcomes.len()).is_some());
    }
}

#[test]
fn hostile_huge_stale_and_duplicate_inputs_never_copy_wrong_output() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.items[0].prefix = vec![TextRun {
        text: "<img src=x onerror=bad()> & \\input{bad}".into(),
        italic: true,
        ..TextRun::default()
    }];
    let result = formatter.format(&snapshot, &request).unwrap();
    let html = result.html.as_deref().unwrap();
    assert!(!html.contains("<img"));
    assert!(html.contains("<i>&#60;img src=x onerror=bad()&#62; &#38; \\input{bad}</i>"));
    assert!(!result.rtf.as_deref().unwrap().contains("\\input{bad}"));
    assert_eq!(result.text, "(<img src=x onerror=bad()> & \\input{bad}Taylor, 2026)");
    assert!(result.losses.is_empty());
    assert!(result.copy_content(1).is_some());
    request.items[0].expected_cite = Some(Fingerprint::of_bytes(b"different synthetic snapshot"));
    let stale = formatter.format(&snapshot, &request).unwrap();
    assert!(stale.copy_content(1).is_none());
    assert!(matches!(
        stale.outcomes[0],
        ItemOutcome::Refused {
            error: CitationError::ChangedItem,
            ..
        }
    ));
    let (_, mut request) = sample();
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "12".into(),
    });
    let mut second = request.items[0].clone();
    second.locator.as_mut().unwrap().value = "30".into();
    request.items.push(second);
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(result.text.contains("12"));
    assert!(result.text.contains("30"));
    assert!(result.copy_content(2).is_some());
    let huge = library(&[json!({"type":"book","title":"合成".repeat(1024*1024)})]);
    assert_eq!(
        formatter.format(&huge, &selection(&huge, "apa", true)),
        Err(FormatError::ResourceLimit)
    );
    let bad = library(&[json!({"type":"book","title":"Synthetic","author":[{"family":5}]})]);
    // The processor cannot run on this record: a refusal, never partial text.
    let refused = formatter.format(&bad, &selection(&bad, "apa", true)).unwrap();
    assert!(refused.copy_content(1).is_none());
    assert_eq!(
        refused.outcomes,
        [ItemOutcome::Refused {
            item: 0,
            error: CitationError::UnsupportedForm
        }]
    );
    let (_, request) = sample();
    assert!(formatter.format(&snapshot, &request).unwrap().copy_content(1).is_some());
}

#[test]
fn citation_never_invents_document_year_suffixes_or_keeps_cached_metadata() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let item = json!({"type":"book","title":"First synthetic book","author":[{"family":"Taylor","given":"Avery"}],"issued":{"date-parts":[[2026]]},"publisher":"Imaginary Press"});
    let mut second = item.clone();
    second["title"] = json!("Second synthetic book");
    let snapshot = library(&[item.clone(), second]);
    let request = selection(&snapshot, "apa", false);
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(!result.text.contains("2026a"));
    assert!(!result.text.contains("2026b"));
    assert!(result.notices.contains(&Notice::YearSuffixWithheld));
    let original = library(std::slice::from_ref(&item));
    let mut edited = item;
    edited["title"] = json!("Edited synthetic book");
    edited["author"] = json!([{"family":"Morgan","given":"Ann"}]);
    let snapshot = library(&[edited]);
    for (style, _) in ibis_csl::STYLES {
        for bibliography in [false, true] {
            let request = selection(&original, style, bibliography);
            assert!(formatter.format(&original, &request).unwrap().text.contains("Taylor"));
            let result = formatter.format(&snapshot, &request).unwrap();
            assert!(result.text.contains("Morgan"));
            assert!(!result.text.contains("Taylor"));
            if bibliography || style == "ieee" {
                assert!(result.text.to_lowercase().contains("edited synthetic book"));
                assert!(!result.text.to_lowercase().contains("first synthetic book"));
            }
        }
    }
}

#[test]
fn document_disambiguation_uses_bibliography_order_across_separate_citations() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let records = library(&["Zebra maps", "Amber maps"].map(|title| {
        json!({
            "type":"book", "title":title, "author":[{"family":"Vale","given":"Robin"}],
            "issued":{"date-parts":[[2019]]}, "publisher":"Invented Press"
        })
    }));
    let mut request = selection(&records, "apa", false);
    request.items.push(request.items[0].clone());
    let clusters = [0, 1, 2].map(|index| ibis_csl::Cluster {
        items: vec![index],
        ..first_cluster()
    });
    let mut told = Vec::new();
    let formatted = Formatter::new()
        .unwrap()
        .submit_document(
            &records,
            &request,
            &ibis_csl::ResolvedOutput::new("apa", None).unwrap(),
            &clusters,
        )
        .unwrap()
        .wait_document(|done, total| told.push((done, total)))
        .unwrap();
    assert_eq!(told.last(), Some(&(5, 5)), "three citations and two entries");
    let ibis_csl::DocumentAnswer::Formatted(formatted) = formatted else {
        panic!("{formatted:?}")
    };
    let citations = formatted
        .citations
        .iter()
        .map(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>())
        .collect::<Vec<_>>();
    assert_eq!(citations, ["(Vale, 2019b)", "(Vale, 2019a)", "(Vale, 2019b)"]);
    for (entry, (suffix, title)) in formatted
        .entries
        .iter()
        .zip([("2019a", "Amber maps"), ("2019b", "Zebra maps")])
    {
        let text = entry.content.iter().map(|run| run.text.as_str()).collect::<String>();
        assert!(text.contains(suffix) && text.contains(title), "{text}");
    }
}

#[test]
fn apa_applies_its_citation_and_bibliography_rules_to_a_long_byline() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let authors = (0..22)
        .map(|index| json!({"family":format!("Invented{index:02}"), "given":"Rui"}))
        .collect::<Vec<_>>();
    let records =
        library(&[json!({"type":"book", "title":"Many maps", "author":authors, "issued":{"date-parts":[[2019]]}})]);
    let formatter = Formatter::new().unwrap();
    assert_eq!(
        formatter
            .format(&records, &selection(&records, "apa", false))
            .unwrap()
            .text,
        "(Invented00 et al., 2019)"
    );
    let entry = formatter
        .format(&records, &selection(&records, "apa", true))
        .unwrap()
        .text;
    assert!(
        entry.contains("Invented18") && entry.contains("Invented21") && entry.contains('…'),
        "{entry}"
    );
    assert!(
        !entry.contains("Invented19") && !entry.contains("Invented20"),
        "{entry}"
    );
}

#[test]
fn apa_credits_an_editor_and_the_translator_of_a_reprint() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let edited = library(&[
        json!({"type":"book", "title":"Invented map collection", "editor":[{"family":"Vale","given":"Rui"}],
        "publisher":"Invented Press", "issued":{"date-parts":[[2018]]}}),
    ]);
    let short = formatter
        .format(&edited, &selection(&edited, "apa", false))
        .unwrap()
        .text;
    let entry = formatter
        .format(&edited, &selection(&edited, "apa", true))
        .unwrap()
        .text;
    assert_eq!(short, "(Vale, 2018)");
    assert!(entry.contains("Vale, R. (Ed.)."), "{entry}");

    let translated = library(&[
        json!({"type":"book", "title":"Invented tides", "author":[{"family":"Fen","given":"Rui"}],
        "translator":[{"family":"Noor","given":"Ada"}], "issued":{"date-parts":[[2019]]},
        "original-date":{"date-parts":[[1903]]}, "publisher":"Invented Press"}),
    ]);
    let short = formatter
        .format(&translated, &selection(&translated, "apa", false))
        .unwrap()
        .text;
    let entry = formatter
        .format(&translated, &selection(&translated, "apa", true))
        .unwrap()
        .text;
    assert_eq!(short, "(Fen, 1903/2019)");
    assert!(
        entry.contains("A. Noor, Trans.") && entry.contains("Original work published 1903"),
        "{entry}"
    );
}

#[test]
fn formatted_pinpoints_keep_the_locator_label_and_value() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for (kind, input, expected) in [
        ("book", "pp. 12-15", "pp. 12–15"),
        ("webpage", "para. 7", "para. 7"),
        ("book", "§ 3", "Section 3"),
        ("legal_case", "§ 3", "§ 3"),
        ("motion_picture", "12:34", "12:34"),
    ] {
        let records = library(&[
            json!({"type":kind, "title":"Invented survey", "author":[{"family":"Vale"}], "issued":{"date-parts":[[2019]]}}),
        ]);
        let mut request = selection(&records, "apa", false);
        request.items[0].locator =
            ibis_core::locator::read_given(input).or_else(|| ibis_core::locator::read_time(input));
        assert!(request.items[0].locator.is_some(), "{input}");
        let result = formatter.format(&records, &request).unwrap();
        assert!(result.text.contains(expected), "{input}: {}", result.text);
        assert!(result.losses.is_empty(), "{input}: {:?}", result.losses);
    }
}

#[test]
fn explicitly_literal_year_suffixes_keep_era_names_in_date_order() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for date_kind in ["literal", "quoted-raw", "curly-quoted-raw"] {
        let items: Vec<_> = [
            ("2020ae", "Invented first"),
            ("2020ad", "Invented second"),
            ("2020ac", "Invented third"),
        ]
        .into_iter()
        .map(|(year, title)| {
            let issued = match date_kind {
                "literal" => json!({"literal": year}),
                "quoted-raw" => json!({"raw": format!("\"{year}\"")}),
                _ => json!({"raw": format!("“{year}”")}),
            };
            json!({"type":"article-journal","title":title,
                "author":[{"family":"Okafor","given":"Ada"}],
                "container-title":"Invented Journal","issued":issued})
        })
        .collect();
        let snapshot = library(&items);
        for bibliography in [false, true] {
            let result = formatter
                .format(&snapshot, &selection(&snapshot, "apa", bibliography))
                .unwrap();
            let (text, html, rtf) = if bibliography {
                (
                    "Okafor, A. (2020ac). Invented third. Invented Journal.\nOkafor, A. (2020ad). Invented second. Invented Journal.\nOkafor, A. (2020ae). Invented first. Invented Journal.",
                    // APA's hanging indent on each entry, which Word keeps, and double spacing.
                    "<div class=\"csl-bib-body\" style=\"line-height: 2; \"><p class=\"csl-entry\" style=\"margin: 0 0 0em 0.5in; text-indent: -0.5in; \">Okafor, A. (2020ac). Invented third. <i>Invented Journal</i>.</p>\n<p class=\"csl-entry\" style=\"margin: 0 0 0em 0.5in; text-indent: -0.5in; \">Okafor, A. (2020ad). Invented second. <i>Invented Journal</i>.</p>\n<p class=\"csl-entry\" style=\"margin: 0 0 0em 0.5in; text-indent: -0.5in; \">Okafor, A. (2020ae). Invented first. <i>Invented Journal</i>.</p></div>",
                    " \\li720 \\fi-720 \\sl480 \\slmult1 \\sa0 \nOkafor, A. (2020ac). Invented third. {\\i{}Invented Journal}.\\par\nOkafor, A. (2020ad). Invented second. {\\i{}Invented Journal}.\\par\nOkafor, A. (2020ae). Invented first. {\\i{}Invented Journal}.\\par",
                )
            } else {
                (
                    "(Okafor, 2020ac, 2020ad, 2020ae)",
                    "(Okafor, 2020ac, 2020ad, 2020ae)",
                    "\n(Okafor, 2020ac, 2020ad, 2020ae)",
                )
            };
            assert_eq!(result.text, text, "{date_kind}, bibliography={bibliography}");
            assert_eq!(result.html.as_deref(), Some(html));
            assert_eq!(
                result.rtf,
                Some(format!(
                    "{{\\rtf1\\ansi\\deff0{{\\fonttbl{{\\f0 Times New Roman;}}}}\\f0{rtf}\n}}"
                ))
            );
            assert!(result.copy_content(3).is_some());
        }
    }
}

/// How slow the formatter is, counted in a fixed piece of other work timed right beside it. A slow
/// or busy computer slows both, so only a slower formatter goes over a limit.
#[test]
fn formatter_measurement_gate() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    use std::io::Write;
    use std::time::{Duration, Instant};
    fn timed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
        let started = Instant::now();
        let done = work();
        (done, started.elapsed())
    }
    let cases = include_str!("reference-cases.json");
    let yardstick = || {
        for _ in 0..850 {
            std::hint::black_box(serde_json::from_str::<serde_json::Value>(cases).unwrap());
        }
    };
    let bases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
    let items: Vec<_> = (0..100)
        .map(|index| {
            let mut item = bases[index % bases.len()].clone();
            item["title"] = json!(format!("Synthetic measurement {index}"));
            item
        })
        .collect();
    let bibliography = library(&items);
    let everything = selection(&bibliography, "apa", true);
    let (snapshot, one) = sample();
    // The first preview, a later one, and a bibliography of 100, each with its limit.
    let limits = [12.0, 1.5, 75.0];
    let mut best = [f64::MAX; 3];
    // The best of up to five rounds: other work can still slow one half of a round.
    for _ in 0..5 {
        let before = timed(yardstick).1;
        let formatter = Formatter::new().unwrap();
        let cold = timed(|| formatter.format(&snapshot, &one).unwrap()).1;
        let warm = (0..10)
            .map(|_| timed(|| formatter.format(&snapshot, &one).unwrap()).1)
            .max()
            .unwrap();
        let (result, batch) = timed(|| formatter.format(&bibliography, &everything).unwrap());
        assert!(result.copy_content(100).is_some());
        let unit = before.max(timed(yardstick).1).as_secs_f64();
        // Direct stdout makes the measurement visible in existing Cargo CI logs.
        writeln!(
            std::io::stdout(),
            "CSL measurement {}: yardstick={:.0}ms cold={}ms warm-one-slowest={}ms bibliography-100={}ms",
            std::env::consts::OS,
            unit * 1000.0,
            cold.as_millis(),
            warm.as_millis(),
            batch.as_millis()
        )
        .unwrap();
        for (best, took) in best.iter_mut().zip([cold, warm, batch]) {
            *best = best.min(took.as_secs_f64() / unit);
        }
        if best.iter().zip(limits).all(|(best, limit)| *best <= limit) {
            return;
        }
    }
    panic!("the formatter took {best:.1?} times the yardstick, over {limits:?}");
}

#[test]
fn numeric_style_refuses_forms_its_reference_fallback_cannot_carry() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.output = OutputSpec::Csl { style: "ieee".into() };
    request.form = CitationForm::YearOnly;
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(matches!(
        result.outcomes[0],
        ItemOutcome::Refused {
            error: CitationError::UnsupportedForm,
            ..
        }
    ));
    assert!(result.copy_content(1).is_none());
}

#[test]
fn year_only_preserves_bundled_support_for_dated_undated_and_zero_year_items() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for (issued, dated) in [
        (Some(json!({"date-parts":[[2026]]})), true),
        (None, false),
        (Some(json!({"date-parts":[[0]]})), false),
    ] {
        let mut item = json!({"type":"book","title":"Synthetic signals","author":[{"family":"Taylor"}]});
        if let Some(issued) = &issued {
            item["issued"] = issued.clone();
        }
        let snapshot = library(&[item]);
        for (style, _) in ibis_csl::STYLES {
            let mut request = selection(&snapshot, style, false);
            request.form = CitationForm::YearOnly;
            let result = formatter.format(&snapshot, &request).unwrap();
            // Match main's supported forms: IEEE's fallback and MLA have no year-only form.
            if matches!(style, "ieee" | "modern-language-association") {
                assert!(result.copy_content(1).is_none(), "{style}");
                assert_eq!(
                    result.outcomes,
                    vec![ItemOutcome::Refused {
                        item: 0,
                        error: CitationError::UnsupportedForm,
                    }]
                );
            } else {
                let expected = if dated {
                    "2026"
                } else if style == "harvard-cite-them-right" {
                    "no date"
                } else {
                    "n.d."
                };
                assert_eq!(result.text, format!("({expected})"), "{style}");
                assert!(result.copy_content(1).is_some(), "{style}");
            }
        }
    }
}

#[test]
fn year_only_undated_titles_and_locators_do_not_prove_no_date_output() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for (title, locator) in [
        ("Synthetic n.d. observations", "42"),
        ("Synthetic observations", "n.d."),
        ("Synthetic observations", "42"),
    ] {
        let snapshot = library(&[json!({"type":"classic","title":title,"author":[{"family":"Taylor"}]})]);
        let mut request = selection(&snapshot, "chicago-author-date", false);
        request.form = CitationForm::YearOnly;
        request.items[0].locator = Some(Locator {
            term: LocatorTerm::Page,
            value: locator.into(),
        });
        let result = formatter.format(&snapshot, &request).unwrap();
        assert_eq!(
            result.outcomes,
            vec![ItemOutcome::Refused {
                item: 0,
                error: CitationError::UnsupportedForm,
            }],
            "title={title}, locator={locator}"
        );
        assert!(result.text.is_empty());
        assert!(result.html.is_none());
        assert!(result.rtf.is_none());
        assert!(result.copy_content(1).is_none());
    }
}

#[test]
fn presentation_equivalent_titles_are_valid_without_rewriting_canonical_output() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for title in [
        "Synthetic area in m²",
        "Synthetic  area",
        "Synthetic\u{a0}area",
        "Synthetic H₂O",
        "Synthetic CO<sub>2</sub>",
        "Synthetic paragraphs\u{2028}one\u{2029}two",
    ] {
        let snapshot = library(&[
            json!({"type":"book","title":title,"author":[{"family":"Taylor","given":"Avery"}],"issued":{"date-parts":[[2026]]}}),
        ]);
        let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
        assert!(result.copy_content(1).is_some());
        if title == "Synthetic area in m²" {
            assert!(result.text.contains("m²"));
            assert!(result.html.as_ref().unwrap().contains("<sup>2</sup>"));
        }
        if title == "Synthetic  area" {
            assert!(result.text.contains("Synthetic  area"));
            assert!(result.html.as_ref().unwrap().contains("\u{a0}"));
        }
    }
}

#[test]
fn contradictory_and_missing_author_forms_never_copy_processor_sentinels() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.form = CitationForm::AuthorOnly;
    request.items[0].suppress_author = true;
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(matches!(
        result.outcomes[0],
        ItemOutcome::Refused {
            error: CitationError::UnsupportedForm,
            ..
        }
    ));
    assert!(result.copy_content(1).is_none());
    let authorless = library(&[json!({"type":"book","title":"Synthetic title","issued":{"date-parts":[[2026]]}})]);
    let mut request = selection(&authorless, "apa", false);
    request.form = CitationForm::AuthorOnly;
    let result = formatter.format(&authorless, &request).unwrap();
    assert!(result.copy_content(1).is_none());
    let legitimate = library(&[
        json!({"type":"book","title":"Synthetic [NO_PRINTED_FORM] and [CSL STYLE ERROR: reference with no printed form.] title","author":[{"family":"Taylor","given":"Avery"}],"issued":{"date-parts":[[2026]]}}),
    ]);
    let result = formatter
        .format(&legitimate, &selection(&legitimate, "apa", true))
        .unwrap();
    assert!(result.copy_content(1).is_some());
    assert!(result.text.contains("[NO_PRINTED_FORM]"));
}

#[test]
fn record_controls_do_not_discard_valid_items() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for bad in [
        json!({"type":"book","title":"Synthetic\u{0}title"}),
        json!({"type":"book","title":"Synthetic title","author":[{"family":"Taylor\u{0}bad"}]}),
        json!({"type":"book","title":"Synthetic\u{1b}title"}),
    ] {
        let snapshot = library(&[
            bad,
            json!({"type":"book","title":"Other valid work","abstract":"unused\u{b}\u{c}abstract"}),
        ]);
        let result = formatter.format(&snapshot, &selection(&snapshot, "apa", true)).unwrap();
        assert!(result.copy_content(2).is_some());
        assert!(result.text.contains("Other valid work"));
        assert!(!result.text.chars().any(|ch| ch.is_control() && ch != '\n'));
    }
}

#[test]
fn line_breaks_preserve_every_title_word_in_all_representations() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for style in ["chicago-author-date", "modern-language-association"] {
        for separator in [
            "\n",
            "\r",
            "\u{85}",
            "\u{2028}",
            "\u{2029}",
            "\r\n\u{85}\u{2028}\u{2029}",
        ] {
            let snapshot = library(&[
                json!({"type":"book", "title":format!("alpha{separator}beta"), "author":[{"family":"Zeta","given":"Ann"}], "issued":{"date-parts":[[2020]]}}),
            ]);
            let request = selection(&snapshot, style, true);
            let result = formatter.format(&snapshot, &request).unwrap();
            for output in [
                &result.text,
                result.html.as_ref().unwrap(),
                result.rtf.as_ref().unwrap(),
            ] {
                assert!(output.contains("Alpha Beta"), "{style}: {output:?}");
            }
            assert!(result.copy_content(1).is_some());
        }
    }
}

#[test]
fn ieee_lowercase_given_name_preserves_processor_bytes() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[
        json!({"type":"book","title":"Synthetic signals","author":[{"family":"Taylor","given":"avery"}],"issued":{"date-parts":[[2026]]},"publisher":"Imaginary Press"}),
    ]);
    for bibliography in [false, true] {
        let result = formatter
            .format(&snapshot, &selection(&snapshot, "ieee", bibliography))
            .unwrap();
        assert_eq!(result.text, "avery Taylor, Synthetic signals. Imaginary Press, 2026.");
        assert!(
            result
                .html
                .as_ref()
                .unwrap()
                .contains("<div class=\"csl-entry\"> avery Taylor")
        );
        assert!(result.rtf.as_ref().unwrap().contains("avery Taylor"));
        assert!(result.copy_content(1).is_some());
    }
}

#[test]
fn multiple_effective_author_only_items_are_explicitly_refused() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[
        json!({"type":"book","title":"Synthetic first","author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}}),
        json!({"type":"book","title":"Synthetic second","author":[{"family":"Morgan"}],"issued":{"date-parts":[[2026]]}}),
    ]);
    for (style, _) in ibis_csl::STYLES {
        for forms in [
            [CitationForm::AuthorOnly; 2],
            [CitationForm::AuthorOnly, CitationForm::Normal],
            [CitationForm::Normal, CitationForm::AuthorOnly],
        ] {
            let mut request = selection(&snapshot, style, false);
            request.form = forms[0];
            request.items[1].form = Some(forms[1]);
            request.keep_order = true;
            let result = formatter.format(&snapshot, &request).unwrap();
            assert!(result.copy_content(2).is_none());
            for (index, form) in forms.into_iter().enumerate() {
                if form == CitationForm::AuthorOnly {
                    assert_eq!(
                        result.outcomes[index],
                        ItemOutcome::Refused {
                            item: index,
                            error: CitationError::UnsupportedForm
                        }
                    );
                }
            }
        }
        let mut overridden = selection(&snapshot, style, false);
        overridden.form = CitationForm::AuthorOnly;
        for item in &mut overridden.items {
            item.form = Some(CitationForm::Normal);
        }
        assert!(
            formatter
                .format(&snapshot, &overridden)
                .unwrap()
                .copy_content(2)
                .is_some()
        );
    }
}

#[test]
fn suppression_and_year_only_capabilities_keep_each_printed_item_explicit() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[
        json!({"type":"book","title":"Synthetic first","author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}}),
        json!({"type":"book","title":"Synthetic second","author":[{"family":"Morgan"}],"issued":{"date-parts":[[2026]]}}),
    ]);
    for (style, _) in ibis_csl::STYLES {
        for year_only in [false, true] {
            for located in [false, true] {
                let mut request = selection(&snapshot, style, false);
                request.keep_order = true;
                if year_only {
                    request.items[1].form = Some(CitationForm::YearOnly);
                } else {
                    request.items[1].suppress_author = true;
                }
                if located {
                    request.items[1].locator = Some(Locator {
                        term: LocatorTerm::Page,
                        value: "42".into(),
                    });
                }
                let result = formatter.format(&snapshot, &request).unwrap();
                let unsupported = (style == "modern-language-association" && (year_only || !located))
                    || (style == "ieee" && year_only);
                if style == "modern-language-association" && !year_only && !located {
                    assert!(result.text.is_empty());
                    assert!(
                        result
                            .outcomes
                            .iter()
                            .all(|outcome| matches!(outcome, ItemOutcome::Refused { .. }))
                    );
                } else {
                    assert_eq!(result.outcomes[0], ItemOutcome::Rendered { item: 0 });
                    assert!(result.text.contains("Taylor"));
                }
                if unsupported {
                    assert_eq!(
                        result.outcomes[1],
                        ItemOutcome::Refused {
                            item: 1,
                            error: CitationError::UnsupportedForm
                        }
                    );
                    assert!(result.copy_content(2).is_none());
                } else {
                    assert_eq!(result.outcomes[1], ItemOutcome::Rendered { item: 1 });
                    assert!(result.copy_content(2).is_some());
                    if style == "ieee" {
                        assert!(result.text.contains("Morgan"));
                        assert!(result.losses.contains(&Loss {
                            item: Some(1),
                            field: LossField::AuthorSuppression,
                            reason: LossReason::Unsupported
                        }));
                    } else {
                        assert!(!result.text.contains("Morgan"));
                        if style != "modern-language-association" {
                            assert_eq!(result.text.matches("2026").count(), 2);
                        }
                        if located {
                            assert!(result.text.contains("42"));
                        }
                    }
                }
            }
        }
        let mut bibliography = selection(&snapshot, style, true);
        bibliography.items[1].suppress_author = true;
        let result = formatter.format(&snapshot, &bibliography).unwrap();
        assert!(result.copy_content(2).is_some());
        assert!(result.losses.contains(&Loss {
            item: Some(1),
            field: LossField::AuthorSuppression,
            reason: LossReason::Unsupported
        }));
    }
    let single = library(&[
        json!({"type":"book","title":"Synthetic single","author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}}),
    ]);
    let mut request = selection(&single, "modern-language-association", false);
    request.items[0].suppress_author = true;
    assert!(formatter.format(&single, &request).unwrap().copy_content(1).is_none());
    request.items[0].suppress_author = false;
    request.form = CitationForm::YearOnly;
    assert!(formatter.format(&single, &request).unwrap().copy_content(1).is_none());
}

#[test]
fn sparse_members_never_become_copyable_cluster_placeholders_or_omissions() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let complete = json!({"type":"book","title":"Synthetic complete","author":[{"family":"Taylor"}],"issued":{"date-parts":[[2026]]}});
    let sparse = json!({"type":"book"});
    let printable = library(std::slice::from_ref(&complete));
    let mut printable_request = selection(&printable, "modern-language-association", false);
    printable_request.keep_order = true;
    for (sparse_index, items) in [[sparse.clone(), complete.clone()], [complete, sparse]]
        .into_iter()
        .enumerate()
    {
        let snapshot = library(&items);
        let mut request = selection(&snapshot, "modern-language-association", false);
        request.keep_order = true;
        let result = formatter.format(&snapshot, &request).unwrap();
        assert!(result.copy_content(2).is_none());
        assert_eq!(result.text, "(Taylor)");
        // The sparse record is refused before CSL formatting.
        // The complete record can be previewed, but the selection cannot be copied.
        assert_eq!(result.outcomes.len(), 2);
        assert_eq!(
            result.outcomes[sparse_index],
            ItemOutcome::Refused {
                item: sparse_index,
                error: CitationError::MissingDetails,
            }
        );
        assert_eq!(
            result.outcomes[1 - sparse_index],
            ItemOutcome::Rendered { item: 1 - sparse_index }
        );
        assert!(result.display.nodes.iter().all(|node| node.item != Some(sparse_index)));
        let recovered = formatter.format(&printable, &printable_request).unwrap();
        assert_eq!(recovered.text, "(Taylor)");
        assert!(recovered.copy_content(1).is_some());
    }
}

fn run(text: &str, italic: bool) -> TextRun {
    TextRun {
        text: text.into(),
        italic,
        bold: false,
        script: Script::Normal,
    }
}
#[test]
fn affixes_keep_their_text_and_styling_in_every_representation() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "12".into(),
    });
    request.items[0].prefix = vec![run("cf. ", false), run("passim", true), run(" ", false)];
    request.items[0].suffix = vec![run(", emphasis added", false)];
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.text, "(cf. passim Taylor, 2026, p. 12, emphasis added)");
    assert_eq!(
        result.html.as_deref(),
        Some("(cf. <i>passim</i> Taylor, 2026, p. 12, emphasis added)")
    );
    assert!(result.rtf.as_deref().unwrap().contains("{\\i{}passim}"));
    assert!(result.losses.is_empty());
    assert!(result.copy_content(1).is_some());
    // A prefix without a trailing space gets one, as citeproc-js gives it.
    request.items[0].prefix = vec![run("see", false)];
    request.items[0].suffix = vec![];
    assert_eq!(
        formatter.format(&snapshot, &request).unwrap().text,
        "(see Taylor, 2026, p. 12)"
    );
}
#[test]
fn affix_text_is_literal_never_markup_or_typography() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.items[0].prefix = vec![run("say \"it\" & <b>x</b> it's &#38; ", false)];
    request.items[0].suffix = vec![run(" -- 'q' {\\b}", false)];
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(
        result.text,
        "(say \"it\" & <b>x</b> it's &#38; Taylor, 2026 -- 'q' {\\b})"
    );
    assert_eq!(
        result.html.as_deref(),
        Some("(say \"it\" &#38; &#60;b&#62;x&#60;/b&#62; it's &#38;#38; Taylor, 2026 -- 'q' {\\b})")
    );
    assert!(result.rtf.as_deref().unwrap().contains("-- 'q' \\{\\\\b\\})"));
    // The placeholder sentinel is refused wherever it appears.
    for sentinel in ['\u{E000}', '\u{E001}'] {
        request.items[0].suffix = vec![run(&format!("x{sentinel}"), false)];
        assert_eq!(formatter.format(&snapshot, &request), Err(FormatError::InvalidRequest));
    }
}
#[test]
fn affixes_in_a_bibliography_are_reported_as_losses() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.form = CitationForm::BibliographyOnly;
    request.items[0].prefix = vec![run("see ", false)];
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(!result.text.contains("see"));
    assert!(result.losses.iter().any(|loss| loss.field == LossField::Prefix));
}
#[test]
fn narrative_citations_name_the_author_then_cite_the_rest() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (snapshot, mut request) = sample();
    request.form = CitationForm::Narrative;
    request.items[0].locator = Some(Locator {
        term: LocatorTerm::Page,
        value: "12".into(),
    });
    for (style, expected) in [
        ("apa", "Taylor (2026, p. 12)"),
        ("chicago-author-date", "Taylor (2026, 12)"),
        ("modern-language-association", "Taylor (12)"),
    ] {
        request.output = OutputSpec::Csl { style: style.into() };
        let result = formatter.format(&snapshot, &request).unwrap();
        assert_eq!(result.text, expected, "{style}");
        assert!(result.copy_content(1).is_some());
    }
    request.output = OutputSpec::Csl { style: "ieee".into() };
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(result.copy_content(1).is_none());
    // One citation can have only one sentence subject.
    request.output = OutputSpec::Csl { style: "apa".into() };
    request.items.push(request.items[0].clone());
    let result = formatter.format(&snapshot, &request).unwrap();
    assert!(result.copy_content(2).is_none());
}

#[test]
fn narrative_articles_use_the_styles_author_only_names_and_optional_tail() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    for kind in ["article-journal", "article"] {
        for (authors, apa, mla) in [
            (
                json!([{"family":"Taylor"},{"family":"Dale"}]),
                "Taylor and Dale (2017)",
                "Taylor and Dale",
            ),
            (
                json!([{"family":"Taylor"},{"family":"Dale"},{"family":"Fen"}]),
                "Taylor et al. (2017)",
                "Taylor et al.",
            ),
        ] {
            let snapshot = library(&[
                json!({"type":kind,"title":"Synthetic signals","author":authors,"issued":{"date-parts":[[2017]]}}),
            ]);
            for (style, expected) in [("apa", apa), ("modern-language-association", mla)] {
                let mut request = selection(&snapshot, style, false);
                request.form = CitationForm::Narrative;
                let result = formatter.format(&snapshot, &request).unwrap();
                assert_eq!(result.copy_content(1).unwrap().text, expected, "{kind}: {style}");
            }
        }
    }
    let snapshot = library(&[
        json!({"type":"article","title":"Synthetic signals","author":[{"family":"Taylor"},{"family":"Dale"}],"issued":{"date-parts":[[2017]]}}),
    ]);
    let request = selection(&snapshot, "apa", false);
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(result.copy_content(1).unwrap().text, "(Taylor & Dale, 2017)");
}

#[test]
fn every_reference_asking_for_its_entry_writes_a_reference_list() {
    // Paste Reference List: each reference carries the form, the request does not.
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let snapshot = library(&[
        serde_json::json!({"type": "book", "title": "Synthetic signals", "author": [{"family": "Taylor", "given": "Ada"}], "issued": {"date-parts": [[2026]]}, "publisher": "Imaginary Press"}),
        serde_json::json!({"type": "book", "title": "Invented noise", "author": [{"family": "Morgan", "given": "Bo"}], "issued": {"date-parts": [[2025]]}, "publisher": "Imaginary Press"}),
    ]);
    let mut request = selection(&snapshot, "apa", false);
    for item in &mut request.items {
        item.form = Some(CitationForm::BibliographyOnly);
    }
    let result = formatter.format(&snapshot, &request).unwrap();
    assert_eq!(
        result.text,
        "Morgan, B. (2025). Invented noise. Imaginary Press.\nTaylor, A. (2026). Synthetic signals. Imaginary Press."
    );
}

#[test]
fn styles_that_abbreviate_journals_use_the_medline_abbreviation_a_record_lacks() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let (_, mut request) = sample();
    let article = |extra: serde_json::Value| {
        let mut csl = json!({"type":"article-journal","title":"Invented lantern trial","author":[{"family":"Taylor","given":"Avery"}],"issued":{"date-parts":[[2026]]},"container-title":"The New England Journal of Medicine","volume":"394","page":"10-19"});
        csl.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        Snapshot::new(vec![LibraryObject::Record(Record {
            added_at: None,
            id: request.items[0].item.clone(),
            csl: serde_json::from_value(csl).unwrap(),
            citation_keys: vec![],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
        })])
        .unwrap()
    };
    request.form = CitationForm::BibliographyOnly;
    request.output = OutputSpec::Csl {
        style: "vancouver".into(),
    };
    let text = formatter.format(&article(json!({})), &request).unwrap().text;
    assert!(text.contains("N Engl J Med"), "{text}");
    // The record's own abbreviation wins.
    let own = formatter
        .format(&article(json!({"container-title-short":"NEJM"})), &request)
        .unwrap()
        .text;
    assert!(own.contains("NEJM") && !own.contains("N Engl J Med"), "{own}");
    // A style that prints full journal titles keeps them.
    request.output = OutputSpec::Csl { style: "apa".into() };
    let full = formatter.format(&article(json!({})), &request).unwrap().text;
    assert!(full.contains("New England Journal of Medicine"), "{full}");
}

#[test]
fn year_letters_ignore_attribute_quoting() {
    let _guard = FORMAT_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let formatter = Formatter::new().unwrap();
    let records = library(&["Lamp", "Tide"].map(
        |title| json!({"type":"book","title":title,"author":[{"family":"Fen"}],"issued":{"date-parts":[[2023]]}}),
    ));
    let xml = r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0"><info><title>Invented</title><id>invented</id><updated>2026-01-01T00:00:00+00:00</updated></info>
    <citation disambiguate-add-year-suffix='true'><layout delimiter="; "><names variable="author"><name/></names><date variable="issued" prefix=" "><date-part name="year"/></date></layout></citation></style>"#;
    let style = ibis_csl::ResolvedOutput::custom("invented", xml.into(), None, None).unwrap();
    let request = selection(&records, "invented", false);
    let result = formatter
        .submit_resolved(
            std::sync::Arc::new(records),
            request,
            &style,
            ibis_core::citable::CitableFields::new,
            ibis_csl::CitationRepresentations::Clipboard,
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.text, "Fen 2023; Fen 2023");
    assert!(result.notices.contains(&Notice::YearSuffixWithheld));
}

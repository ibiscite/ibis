//! One list of outputs (#1260): each has one id and one name, says what it
//! writes, and lists exactly the forms the engine writes for it.
#![cfg(test)]
use crate::support::properties;
use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, SearchResult, outputs, request::SearchRequest};
use proptest::{prelude::*, test_runner::TestRunner};
use serde_json::json;
use std::sync::Arc;

/// The invented article each example is written for, under the key `key`.
fn engine() -> (Engine, ItemRef) {
    sample(&[])
}

fn engine_with_doi() -> (Engine, ItemRef) {
    sample(&[
        ("DOI", "10.1000/invented"),
        ("PMID", "999001234"),
        ("URL", "https://example.org/study"),
    ])
}

fn sample(identifiers: &[(&str, &str)]) -> (Engine, ItemRef) {
    let id = ItemRef {
        library: LibraryId::digest(b"synthetic-outputs"),
        key: "key".into(),
    };
    let mut csl: Csl = serde_json::from_value(json!({
        "type": "article-journal", "title": "Synthetic sleep study", "container-title": "Journal of Tests",
        "volume": "4", "author": [{"family": "García", "given": "Ana"}], "issued": {"date-parts": [[2021]]}
    }))
    .unwrap();
    for &(field, value) in identifiers {
        csl.insert(field.into(), json!(value));
    }
    let snapshot = Snapshot::new(vec![LibraryObject::Record(Record {
        added_at: None,
        id: id.clone(),
        csl,
        citation_keys: vec![CitationKey {
            value: "key".into(),
            source: CitationKeySource::Bibtex,
        }],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
        parent_missing: false,
    })])
    .unwrap();
    (Engine::from_snapshot(Arc::new(snapshot)), id)
}

fn request(items: &[(ItemRef, Option<CitationForm>)], form: CitationForm, output: OutputSpec) -> CitationRequest {
    CitationRequest {
        items: items
            .iter()
            .map(|(item, form)| CitationItem {
                form: *form,
                ..CitationItem::new(item.clone())
            })
            .collect(),
        form,
        keep_order: true,
        output,
        input_language: None,
        strict: false,
        output_locale: None,
    }
}

fn preset(id: &str) -> OutputSpec {
    OutputSpec::Preset { name: id.into() }
}

#[test]
fn each_example_is_what_the_engine_writes() {
    let (engine, id) = engine();
    let (template_engine, template_id) = sample(&[("URL", "https://example.org/study"), ("wikidata", "Q999900001")]);
    let mut wrong = vec![];
    for output in outputs::outputs() {
        let (engine, id) = if matches!(output.output, OutputSpec::Template { .. }) {
            (&template_engine, &template_id)
        } else {
            (&engine, &id)
        };
        let result = engine
            .cite(
                &request(&[(id.clone(), None)], CitationForm::Normal, preset(&output.id)),
                &Cancellation::default(),
            )
            .unwrap();
        // Zotero's markers name Zotero items: this library is not Zotero's,
        // so they refuse, saying why (written from Zotero in zotero_sources.rs).
        if output.zotero_items {
            assert_eq!(
                result.outcomes,
                [ItemOutcome::Refused {
                    item: 0,
                    error: CitationError::NotFromZotero
                }],
                "{}",
                output.id
            );
            assert_eq!(result.text, "");
            continue;
        }
        // Only a numbered style writes reference entries, and says so.
        assert_eq!(
            result.notices.contains(&Notice::ReferenceEntry),
            output.entries,
            "{}",
            output.id
        );
        match &output.example {
            Some(example) if *example != result.text => wrong.push((output.id.as_str(), result.text.clone())),
            Some(_) => {}
            None => assert!(output.exports_records, "{} has an example", output.id),
        }
        // The preset writes exactly what its own output writes.
        let direct = engine
            .cite(
                &request(&[(id.clone(), None)], CitationForm::Normal, output.output.clone()),
                &Cancellation::default(),
            )
            .unwrap();
        assert_eq!(result, direct, "{}", output.id);
    }
    assert!(wrong.is_empty(), "these outputs write something else: {wrong:#?}");
}

#[test]
fn template_prefers_doi_and_uses_the_same_output_for_app_and_site_preferences() {
    use ibis_core::destination::{AppId, System};
    use ibis_engine::settings::Settings;

    let (engine, id) = engine_with_doi();
    let mut settings = Settings::default();
    let browser = AppId {
        system: System::Macos,
        id: "com.apple.safari".into(),
    };
    let site = ibis_core::destination::site("https://overleaf.com/").unwrap();
    settings.remember_app_output(&browser, "developer".into());
    settings.remember_app_output(&site, "markdown-link".into());
    assert_eq!(
        ibis_engine::format::choose(&settings, Some(&browser)).id.as_deref(),
        Some("developer")
    );
    let output = ibis_engine::format::choose_at(&settings, Some(&browser), Some(&site), None).output;
    let cite = engine
        .cite(
            &request(&[(id, None)], CitationForm::Normal, output),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(cite.text, "[Synthetic sleep study](https://doi.org/10.1000/invented)");
}

fn search(engine: &Engine, query: &str) -> SearchResult {
    engine
        .search(
            &SearchRequest {
                display: None,
                context: None,
                query: query.into(),
                limit: 5,
                libraries: None,
                tag: None,
                collection: None,
                interpret_locator: false,
            },
            &Cancellation::default(),
        )
        .unwrap()
}

proptest! {
    #![proptest_config(properties::config(16))]
}

#[test]
fn unheld_public_identifiers_offer_resolver_links() {
    let (engine, _) = engine();
    for (identifier, link) in [
        ("RFC 999999", "https://www.rfc-editor.org/rfc/rfc999999.html"),
        (
            "US 9999000000 A1",
            "https://worldwide.espacenet.com/patent/search?q=pn%3DUS9999000000A1",
        ),
        (
            "EP9999000B1",
            "https://worldwide.espacenet.com/patent/search?q=pn%3DEP9999000B1",
        ),
        (
            "WO 2099/999999 A1",
            "https://worldwide.espacenet.com/patent/search?q=pn%3DWO2099999999A1",
        ),
        ("PMC99990001", "https://pmc.ncbi.nlm.nih.gov/articles/PMC99990001/"),
        ("arXiv:9912.99999v3", "https://arxiv.org/abs/9912.99999"),
        ("ISBN 978-0-000-00000-2", "https://openlibrary.org/isbn/9780000000002"),
        ("https://example.org/invented", "https://example.org/invented"),
    ] {
        let result = search(&engine, identifier);
        assert!(result.hits.is_empty(), "{identifier}");
        assert_eq!(result.list.unwrap().public_links, [link], "{identifier}");
    }
    assert!(search(&engine, "http://localhost/private").list.is_none());
    assert!(search(&engine, "https://name@example.org/hidden").list.is_none());
}

#[test]
fn wikipedia_writes_cs1_authors_named_refs_and_short_footnotes() {
    let (_, id) = engine();
    let record = Record {
        added_at: None,
        id: id.clone(),
        csl: serde_json::from_value(json!({
            "type": "chapter",
            "title": "Women's ''field'' notes",
            "container-title": "An invented companion",
            "author": [
                {"family": "Gogh", "non-dropping-particle": "van", "given": "Ana", "suffix": "Jr."},
                {"literal": "Invented Survey Group"},
                {"family": "Lin", "given": "Bo"}
            ],
            "editor": [{"family": "Okafor", "given": "Chi"}],
            "issued": {"date-parts": [[2021, 4, 5]]},
            "publisher": "R&D Press",
            "page": "10-19",
            "URL": "https://example.org/a_b?x=1&y=2",
            "accessed": {"date-parts": [[2026, 1, 2]]}
        }))
        .unwrap(),
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
        parent_missing: false,
    };
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(vec![LibraryObject::Record(record)]).unwrap()));
    let cite = |format: &str, locator: Option<Locator>| {
        let mut request = request(&[(id.clone(), None)], CitationForm::Normal, preset(format));
        request.items[0].locator = locator;
        engine.cite(&request, &Cancellation::default()).unwrap()
    };
    let full = "{{cite book |last1=van Gogh |first1=Ana, Jr. |author2=Invented Survey Group |last3=Lin |first3=Bo \
                |chapter=Women's '&#39;field'&#39; notes |title=An invented companion |editor-last1=Okafor |editor-first1=Chi \
                |date=2021-04-05 |pages=10-19 |publisher=R&D Press |url=https://example.org/a_b?x=1&y=2 |access-date=2026-01-02}}";
    assert_eq!(cite("wikipedia", None).text, full);
    assert_eq!(
        cite("wikipedia-ref", None).text,
        format!("<ref name=\"van Gogh2021\">{full}</ref>")
    );
    TestRunner::new(properties::config(12))
        .run(
            &(1u16..1000, 1u16..20, prop::sample::select(&['-', '–', ',', '&'][..])),
            |(first, length, separator)| {
                let pages = format!("{first}{separator}{}", first + length);
                for (term, value, field) in [
                    (LocatorTerm::Page, first.to_string(), format!("p={first}")),
                    (LocatorTerm::Page, pages.clone(), format!("pp={pages}")),
                    (LocatorTerm::Chapter, length.to_string(), format!("loc=ch. {length}")),
                ] {
                    let sfn = cite("wikipedia-sfn", Some(Locator { term, value }));
                    prop_assert_eq!(
                        sfn.text,
                        format!("{{{{sfn|van Gogh|Invented Survey Group|Lin|2021|{field}}}}}")
                    );
                    prop_assert!(sfn.losses.is_empty(), "{:?}", sfn.losses);
                }
                Ok(())
            },
        )
        .unwrap();
}

//! One list of outputs (#1260): each has one id and one name, says what it
//! writes, and lists exactly the forms the engine writes for it.
#![cfg(test)]
use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, outputs};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The invented article each example is written for, under the key `key`.
fn engine() -> (Engine, ItemRef) {
    sample(false, false)
}

fn engine_with_doi(doi: bool) -> (Engine, ItemRef) {
    sample(doi, true)
}

fn sample(doi: bool, url: bool) -> (Engine, ItemRef) {
    let id = ItemRef {
        library: LibraryId::digest(b"synthetic-outputs"),
        key: "key".into(),
    };
    let mut csl: Csl = serde_json::from_value(json!({
        "type": "article-journal", "title": "Synthetic sleep study", "container-title": "Journal of Tests",
        "volume": "4", "author": [{"family": "García", "given": "Ana"}], "issued": {"date-parts": [[2021]]}
    }))
    .unwrap();
    if url {
        csl.insert("URL".into(), json!("https://example.org/study"));
    }
    if doi {
        csl.insert("DOI".into(), json!("10.1000/invented"));
        csl.insert("PMID".into(), json!("999001234"));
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
    })])
    .unwrap();
    (Engine::from_snapshot(Arc::new(snapshot)), id)
}

fn request(items: &[(ItemRef, Option<CitationForm>)], form: CitationForm, output: OutputSpec) -> CitationRequest {
    CitationRequest {
        items: items
            .iter()
            .map(|(item, form)| CitationItem {
                item: item.clone(),
                expected_cite: None,
                form: *form,
                locator: None,
                prefix: vec![],
                suffix: vec![],
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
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
fn every_output_has_one_id_and_one_name() {
    let list = outputs::outputs();
    let ids: BTreeSet<_> = list.iter().map(|output| output.id.as_str()).collect();
    let names: BTreeSet<_> = list.iter().map(|output| output.name.as_str()).collect();
    assert_eq!(ids.len(), list.len(), "ids are unique");
    assert_eq!(names.len(), list.len(), "names are unique");
    // `--format` checks the same list without reading every style.
    let listed: Vec<_> = list
        .iter()
        .map(|output| (output.id.clone(), output.name.clone()))
        .collect();
    assert_eq!(outputs::choices(), listed);
    // Every key output the engine writes is listed, and every common style.
    assert_eq!(
        list.iter()
            .filter(|output| matches!(output.output, OutputSpec::Key { .. }))
            .count(),
        ibis_core::syntax::CAPABILITIES.len()
    );
    // A common style's one name is its short name; its full title is the quiet detail.
    for style in ibis_csl::curated().unwrap() {
        let listed = outputs::find(style.id()).unwrap();
        assert_eq!(listed.name, style.name());
        assert_eq!(
            listed.output,
            OutputSpec::Csl {
                style: style.id().into()
            }
        );
        let detail = (style.title() != style.name()).then_some(style.title());
        assert_eq!(listed.description.as_deref(), detail);
    }
    // The defaults are listed, and the default style is a style.
    let listed = outputs::list();
    assert!(outputs::find(&listed.default).is_some());
    assert!(matches!(
        outputs::find(&listed.default).unwrap().output,
        OutputSpec::Csl { .. }
    ));
}

#[test]
fn each_example_is_what_the_engine_writes() {
    let (engine, id) = engine();
    let (template_engine, template_id) = sample(false, true);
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
fn an_unknown_id_is_refused_and_a_stored_one_fails_closed() {
    let (engine, id) = engine();
    for name in ["", "no-such-output", "Pandoc", "style:apa"] {
        assert_eq!(
            engine.cite(
                &request(&[(id.clone(), None)], CitationForm::Normal, preset(name)),
                &Cancellation::default()
            ),
            Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownOutput)),
            "{name:?}"
        );
        // A settings file naming an id this Ibis does not have uses the default.
        assert_eq!(outputs::or_default(Some(name)).id, outputs::DEFAULT_STYLE);
    }
    assert_eq!(outputs::or_default(None).id, outputs::DEFAULT_STYLE);
    assert_eq!(outputs::or_default(Some("typst")).id, "typst");
    assert_eq!(outputs::or_default(Some("ieee")).id, "ieee");
}

#[test]
fn partial_record_shares_keep_checked_text_but_never_bypass_representation_checks() {
    use ibis_engine::DispatchResult;
    let (engine, id) = engine_with_doi(true);
    let mut missing = id.clone();
    missing.key = "absent".into();
    let output = preset("doi-links");
    let result = engine
        .cite(
            &request(&[(id, None), (missing, None)], CitationForm::Normal, output.clone()),
            &Cancellation::default(),
        )
        .unwrap();
    let checked = |value| ibis_engine::health::Checked {
        value,
        source_health: ibis_engine::health::SourceHealth::of(std::iter::empty()),
    };
    let dispatched = DispatchResult::citation(checked(result.clone()), 2, &output).unwrap();
    assert_eq!(dispatched.text.as_deref(), Some("https://doi.org/10.1000/invented"));
    assert_eq!(dispatched.exit_code, ExitCode::Findings);
    assert!(
        DispatchResult::citation(checked(result.clone()), 3, &output)
            .unwrap()
            .text
            .is_none()
    );
    let mut changed = result.clone();
    changed.text.push_str("tampered");
    assert!(
        DispatchResult::citation(checked(changed), 2, &output)
            .unwrap()
            .text
            .is_none()
    );
    for (html, rtf) in [(Some("\0".into()), None), (None, Some("\0".into()))] {
        let poisoned = CitationResult::new(
            result.text.clone(),
            html,
            rtf,
            result.display.clone(),
            result.outcomes.clone(),
            vec![],
            vec![],
        );
        assert!(poisoned.content_matches_hash());
        assert!(
            DispatchResult::citation(checked(poisoned), 2, &output)
                .unwrap()
                .text
                .is_none()
        );
    }
}

#[test]
fn template_prefers_doi_and_uses_the_same_output_for_app_and_site_preferences() {
    use ibis_core::destination::{AppId, System};
    use ibis_engine::settings::Settings;

    let (engine, id) = engine_with_doi(true);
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
    let output = ibis_engine::format::choose_at(&settings, Some(&browser), Some(&site)).output;
    let cite = engine
        .cite(
            &request(&[(id, None)], CitationForm::Normal, output),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(cite.text, "[Synthetic sleep study](https://doi.org/10.1000/invented)");
}

#[test]
fn pasted_identifiers_jump_to_held_records_or_offer_public_links() {
    use ibis_engine::request::SearchRequest;

    let (engine, id) = engine_with_doi(true);
    let search = |query: &str| {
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
    };
    for identifier in [
        "PMID:999001234",
        "https://example.org/study",
        "HTTPS://EXAMPLE.ORG/study",
        "doi:10.1000/INVENTED",
        "https://doi.org/10.1000/INVENTED",
    ] {
        let result = search(identifier);
        assert_eq!(result.hits.len(), 1, "{identifier}");
        assert_eq!(result.hits[0].item.object.id(), &id);
        let list = result.list.unwrap();
        assert!(list.missing.is_empty());
        assert!(list.public_links.is_empty());
    }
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
        let result = search(identifier);
        assert!(result.hits.is_empty(), "{identifier}");
        assert_eq!(result.list.unwrap().public_links, [link], "{identifier}");
    }
    assert!(search("http://localhost/private").list.is_none());
    assert!(search("https://name@example.org/hidden").list.is_none());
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
    let page = |value: &str| {
        Some(Locator {
            term: LocatorTerm::Page,
            value: value.into(),
        })
    };
    let sfn = cite("wikipedia-sfn", page("12"));
    assert_eq!(sfn.text, "{{sfn|van Gogh|Invented Survey Group|Lin|2021|p=12}}");
    assert!(sfn.losses.is_empty(), "{:?}", sfn.losses);
    assert_eq!(
        cite("wikipedia-sfn", page("12-14")).text,
        "{{sfn|van Gogh|Invented Survey Group|Lin|2021|pp=12-14}}"
    );
    assert_eq!(
        cite(
            "wikipedia-sfn",
            Some(Locator {
                term: LocatorTerm::Chapter,
                value: "3".into()
            })
        )
        .text,
        "{{sfn|van Gogh|Invented Survey Group|Lin|2021|loc=ch. 3}}"
    );
}

#[test]
fn wikipedia_selects_web_and_book_templates_and_escapes_record_text() {
    let (engine, id) = engine();
    let snapshot = engine.snapshot().unwrap();
    let LibraryObject::Record(article) = &snapshot.get(&id).unwrap().object else {
        panic!("invented article")
    };
    for (kind, expected) in [
        (
            "webpage",
            "{{cite web |title=Atlas &#124; &#123;&#123;Test&#125;&#125; |publisher=Invented Press |url=https://example.org/atlas}}",
        ),
        (
            "book",
            "{{cite book |title=Atlas &#124; &#123;&#123;Test&#125;&#125; |publisher=Invented Press}}",
        ),
        (
            "article-journal",
            "{{cite journal |title=Atlas &#124; &#123;&#123;Test&#125;&#125; |publisher=Invented Press |doi=10.5555/atlas |url=https://example.org/atlas |access-date=2025-04-09 |archive-url=https://archive.example/atlas?part=a%7Cb |archive-date=2025-03-19}}",
        ),
    ] {
        let mut record = article.clone();
        record.csl = serde_json::from_value(json!({
            "type": kind,
            "title": "Atlas | {{Test}}",
            "URL": if kind == "book" { "file:///invented/private" } else { "https://example.org/atlas" },
            "publisher": "Invented Press",
        }))
        .unwrap();
        if kind == "webpage" {
            record
                .csl
                .insert("archive-url".into(), json!("http://localhost/hidden-copy"));
            record
                .csl
                .insert("archive-date".into(), json!({"date-parts":[[2025, 3, 19]]}));
        }
        if kind == "article-journal" {
            record.csl.insert("DOI".into(), json!("10.5555/atlas"));
            record
                .csl
                .insert("accessed".into(), json!({"date-parts":[[2025, 4, 9]]}));
            record
                .csl
                .insert("archive-url".into(), json!("https://archive.example/atlas?part=a|b"));
            record
                .csl
                .insert("archive-date".into(), json!({"date-parts":[[2025, 3, 19]]}));
        }
        let snapshot = Snapshot::new(vec![LibraryObject::Record(record)]).unwrap();
        let engine = Engine::from_snapshot(Arc::new(snapshot));
        let cite = |format| {
            engine
                .cite(
                    &request(&[(id.clone(), None)], CitationForm::Normal, preset(format)),
                    &Cancellation::default(),
                )
                .unwrap()
                .text
        };
        assert_eq!(cite("wikipedia"), expected);
        assert_eq!(cite("wikipedia-ref"), format!("<ref>{expected}</ref>"));
    }
}

use crate::support::citation;
use ibis_core::contract::*;
use ibis_engine::Engine;
use serde_json::json;

#[test]
fn bibtex_truncated_authors_never_become_a_copyable_author_named_others() {
    let (_directory, engine) = citation::engine(
        "synthetic.bib",
        "@book{truncated,title={Synthetic signals},author={Taylor, Avery and others},year={2026},publisher={Imaginary Press}}\n@book{complete,title={Other synthetic work},author={Morgan, Ann},year={2025},publisher={Imaginary Press}}\n",
    );
    for (style, _) in ibis_csl::STYLES {
        for form in [CitationForm::Normal, CitationForm::BibliographyOnly] {
            let result = citation::cite(&engine, &["truncated"], OutputSpec::Csl { style: style.into() }, form);
            assert!(
                !result.text.to_lowercase().contains("others"),
                "{style}: {}",
                result.text
            );
            assert_eq!(
                result.outcomes,
                vec![ItemOutcome::Refused {
                    item: 0,
                    error: CitationError::IncompleteNames
                }]
            );
            assert!(result.copy_content(1).is_none());
            let mixed = citation::cite(
                &engine,
                &["truncated", "complete"],
                OutputSpec::Csl { style: style.into() },
                form,
            );
            assert_eq!(
                mixed.outcomes,
                vec![
                    ItemOutcome::Refused {
                        item: 0,
                        error: CitationError::IncompleteNames
                    },
                    ItemOutcome::Rendered { item: 1 }
                ]
            );
            assert!(mixed.text.contains("Morgan"));
            assert!(!mixed.text.contains("others"));
            assert!(mixed.copy_content(2).is_none());
        }
    }
    let keys = citation::cite(
        &engine,
        &["truncated"],
        OutputSpec::Key {
            syntax: "pandoc".into(),
            command: None,
        },
        CitationForm::Normal,
    );
    assert_eq!(keys.copy_content(1).unwrap().text, "[@truncated]");

    // Unknown metadata arrays are not creator lists, even if their payload
    // resembles the marker. They must not suppress a valid citation.
    let original = engine.snapshot().unwrap();
    let mut object = original
        .objects()
        .iter()
        .find_map(|object| match &object.object {
            LibraryObject::Record(record) if record.citation_keys.iter().any(|key| key.value == "complete") => {
                Some(record.clone())
            }
            _ => None,
        })
        .unwrap();
    object
        .csl
        .insert("unrelated-metadata".into(), json!([{"literal":"others"}]));
    let complete = Engine::from_snapshot(std::sync::Arc::new(
        Snapshot::new(vec![LibraryObject::Record(object)]).unwrap(),
    ));
    let result = citation::cite(
        &complete,
        &["complete"],
        OutputSpec::Csl { style: "apa".into() },
        CitationForm::Normal,
    );
    assert!(result.copy_content(1).is_some());
}

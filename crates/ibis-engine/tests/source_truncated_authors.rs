use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, Method, request::KeyCitationRequest};
use serde_json::json;

#[test]
fn bibtex_truncated_authors_never_become_a_copyable_author_named_others() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@book{truncated,title={Synthetic signals},author={Taylor, Avery and others},year={2026},publisher={Imaginary Press}}\n@book{complete,title={Other synthetic work},author={Morgan, Ann},year={2025},publisher={Imaginary Press}}\n",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-file","path":path}), &cancel)
        .unwrap();
    for (style, _) in ibis_csl::STYLES {
        for form in [CitationForm::Normal, CitationForm::BibliographyOnly] {
            let result = engine
                .cite_keys_checked(
                    &KeyCitationRequest {
                        keys: vec!["truncated".into()],
                        output: OutputSpec::Csl { style: style.into() },
                        form,
                        strict: false,
                        output_locale: None,
                        keep_order: false,
                    },
                    &cancel,
                )
                .unwrap()
                .value;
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
            let mixed = engine
                .cite_keys_checked(
                    &KeyCitationRequest {
                        keys: vec!["truncated".into(), "complete".into()],
                        output: OutputSpec::Csl { style: style.into() },
                        form,
                        strict: false,
                        output_locale: None,
                        keep_order: false,
                    },
                    &cancel,
                )
                .unwrap()
                .value;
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
    let keys = engine
        .cite_keys_checked(
            &KeyCitationRequest {
                keys: vec!["truncated".into()],
                output: OutputSpec::Key {
                    syntax: "pandoc".into(),
                    command: None,
                },
                form: CitationForm::Normal,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &cancel,
        )
        .unwrap()
        .value;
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
    let result = complete
        .cite_keys_checked(
            &KeyCitationRequest {
                keys: vec!["complete".into()],
                output: OutputSpec::Csl { style: "apa".into() },
                form: CitationForm::Normal,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &cancel,
        )
        .unwrap()
        .value;
    assert!(result.copy_content(1).is_some());
}

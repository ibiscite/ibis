//! Post-merge review regressions for formatted citations from source files.
#![cfg(test)]
use crate::support::citation::{cite, engine};
use ibis_core::contract::*;

#[test]
fn a_truncated_editor_list_refuses_entries_but_not_author_citations() {
    let (_directory, engine) = engine(
        "synthetic.bib",
        "@book{k1, title={Synthetic signals}, author={Taylor, Avery}, editor={Example, Blake and others}, year={2026}, publisher={Imaginary Press}}\n",
    );
    let citation = cite(
        &engine,
        &["k1"],
        OutputSpec::Csl { style: "apa".into() },
        CitationForm::Normal,
    );
    assert_eq!(citation.text, "(Taylor, 2026)");
    assert!(citation.copy_content(1).is_some());
    for (style, form) in [("apa", CitationForm::BibliographyOnly), ("ieee", CitationForm::Normal)] {
        let entry = cite(&engine, &["k1"], OutputSpec::Csl { style: style.into() }, form);
        assert_eq!(
            entry.outcomes,
            vec![ItemOutcome::Refused {
                item: 0,
                error: CitationError::IncompleteNames
            }],
            "{style}"
        );
    }
}

//! The wire form of a single share-safe record, independent of pack layout.
#![allow(clippy::unwrap_used)]

use ibis_core::{citable::CitableFields, ris};
use serde_json::{Value, json};

fn fields(csl: Value) -> CitableFields {
    CitableFields::with_path_filter(csl.as_object().unwrap().clone(), |word| word.starts_with("~synthetic/"))
}

#[test]
fn a_keyless_article_writes_only_approved_fields_to_a_single_crlf_record() {
    let article = fields(json!({
        "type": "article-journal",
        "title": "Invented <i>café</i> observations\r\nER  - fake\u{2028}TY  - BOOK",
        "title-short": "Café",
        "author": [
            {"family": "Vale", "given": "Ivo"},
            {"literal": "Invented Research Group"}
        ],
        "container-title": "Journal of Invented Tides",
        "container-title-short": "J. Invent. Tides",
        "volume": 12,
        "issue": 3,
        "page": "101–118",
        "issued": {"date-parts": [[2024, 2, 29]]},
        "DOI": "https://doi.org/10.0000/invented.2024.1",
        "ISSN": "1234-5679",
        "URL": "https://example.org/tides",
        "id": "private-source-id",
        "citation-key": "private-cite-key",
        "annote": "private annotation",
        "note": "private note",
        "publisher": "~synthetic/private.pdf"
    }));
    let written = ris::record(&article).unwrap();
    assert!(!written.date_shortened);
    assert_eq!(
        written.text,
        concat!(
            "TY  - JOUR\r\n",
            "TI  - Invented café observations ER  - fake TY  - BOOK\r\n",
            "AU  - Vale, Ivo\r\n",
            "AU  - Invented Research Group\r\n",
            "T2  - Journal of Invented Tides\r\n",
            "J2  - J. Invent. Tides\r\n",
            "SN  - 1234-5679\r\n",
            "ST  - Café\r\n",
            "VL  - 12\r\n",
            "IS  - 3\r\n",
            "DO  - 10.0000/invented.2024.1\r\n",
            "UR  - https://example.org/tides\r\n",
            "SP  - 101\r\n",
            "EP  - 118\r\n",
            "PY  - 2024\r\n",
            "DA  - 2024/02/29\r\n",
            "ER  - \r\n",
        )
    );
}

#[test]
fn the_kind_controls_the_container_tags_and_named_roles_stay_distinct() {
    let chapter = fields(json!({
        "type": "chapter",
        "title": "Tides of the invented lake",
        "author": [{"family": "Quill", "given": "Ada"}],
        "editor": [{
            "family": "Étang",
            "non-dropping-particle": "d’",
            "given": "Ena",
            "suffix": "Jr."
        }],
        "container-title": "The Invented Handbook",
        "collection-title": "Invented Field Guides",
        "ISBN": "978-0-00-000000-2",
        "issued": {"date-parts": [[2025]]},
    }));
    let section = ris::record(&chapter).unwrap().text;
    for line in [
        "TY  - CHAP",
        "AU  - Quill, Ada",
        "ED  - d’Étang, Ena, Jr.",
        "T2  - The Invented Handbook",
        "T3  - Invented Field Guides",
        "SN  - 978-0-00-000000-2",
        "PY  - 2025",
        "DA  - 2025",
    ] {
        assert!(section.lines().any(|candidate| candidate == line), "{line}");
    }

    let conference = fields(json!({
        "type": "paper-conference",
        "title": "Invented currents",
        "event-title": "Imaginary Hydrology Meeting",
        "container-title": "Proceedings of Imaginary Hydrology",
    }));
    let paper = ris::record(&conference).unwrap().text;
    assert!(paper.starts_with("TY  - CPAPER\r\n"));
    assert!(paper.contains("\r\nT2  - Imaginary Hydrology Meeting\r\n"));
    assert!(paper.contains("\r\nC3  - Proceedings of Imaginary Hydrology\r\n"));

    let book = fields(json!({
        "type": "book",
        "collection-title": "Invented Maps",
        "number-of-pages": 320
    }));
    let book = ris::record(&book).unwrap().text;
    assert_eq!(book, "TY  - BOOK\r\nT2  - Invented Maps\r\nSP  - 320\r\nER  - \r\n");

    for (kind, tag) in [("article-magazine", "MGZN"), ("article-newspaper", "NEWS")] {
        let article = ris::record(&fields(json!({"type":kind}))).unwrap().text;
        assert!(article.starts_with(&format!("TY  - {tag}\r\n")));
    }
}

#[test]
fn dates_keep_their_roles_and_only_state_known_precision() {
    let complete = fields(json!({
        "type": "webpage",
        "title": "Invented monitoring station",
        "container-title": "Imaginary Water Service",
        "issued": {"date-parts": [[2024, 11]]},
        "accessed": {"date-parts": [[2026, 1, 5]]}
    }));
    let page = ris::record(&complete).unwrap();
    assert!(!page.date_shortened);
    assert_eq!(
        page.text,
        concat!(
            "TY  - ELEC\r\n",
            "TI  - Invented monitoring station\r\n",
            "T2  - Imaginary Water Service\r\n",
            "PY  - 2024\r\n",
            "DA  - 2024/11\r\n",
            "Y2  - 2026/01/05\r\n",
            "ER  - \r\n",
        )
    );
}

#[test]
fn ranged_seasonal_approximate_and_text_dates_keep_what_ris_allows_and_report_omissions() {
    for issued in [
        json!({"date-parts": [[2023], [2024]]}),
        json!({"date-parts": [[2023]], "circa": true}),
        json!({"date-parts": [[2023, 21]]}),
        json!({"date-parts": [[2023]], "season": "Spring"}),
    ] {
        let written = ris::record(&fields(json!({"type": "webpage", "issued": issued}))).unwrap();
        assert_eq!(written.text, "TY  - ELEC\r\nPY  - 2023\r\nER  - \r\n");
        assert!(written.date_shortened);
    }

    let text_with_year = ris::record(&fields(json!({
        "type": "webpage",
        "issued": {"literal": "Spring 2023"}
    })))
    .unwrap();
    assert_eq!(
        text_with_year.text,
        "TY  - ELEC\r\nPY  - 2023\r\nER  - \r\n"
    );
    assert!(text_with_year.date_shortened);

    let text_only = ris::record(&fields(json!({
        "type": "webpage",
        "issued": {"literal": "forthcoming"}
    })))
    .unwrap();
    assert_eq!(text_only.text, "TY  - ELEC\r\nER  - \r\n");
    assert!(text_only.date_shortened);

    for record in [
        json!({"type": "webpage", "issued": {"date-parts": [[-44]]}}),
        json!({"type": "webpage", "accessed": {"date-parts": [[2026, 1]]}}),
    ] {
        let issued = record.get("issued").is_some();
        let omitted = ris::record(&fields(record)).unwrap();
        assert_eq!(omitted.text, "TY  - ELEC\r\nER  - \r\n");
        assert_eq!(omitted.date_shortened, issued);
    }
}

#[test]
fn an_ambiguous_comma_in_a_contributors_name_reports_an_omission() {
    for name in [
        json!({"literal":"Hall, Cove Institute"}),
        json!({"family":"Cove, Vale","given":"Ivo"}),
    ] {
        let record = fields(json!({
            "type":"article-journal",
            "title":"Invented observations",
            "editor":[name]
        }));
        assert_eq!(ris::record(&record), Err(ris::ExportError::AmbiguousName));
    }
}

#[test]
fn standard_types_use_their_ris_tags_and_unknown_types_fall_back_to_gen() {
    for (record, tag) in [
        (json!({"type": "software"}), "COMP"),
        (json!({"type": "dataset"}), "DATA"),
        (json!({"type": "patent"}), "PAT"),
        (json!({"type": "post-weblog"}), "BLOG"),
        (json!({"type": "motion_picture"}), "VIDEO"),
        (json!({"type": "broadcast", "medium": "Video"}), "VIDEO"),
        (json!({"type": "broadcast"}), "SOUND"),
        (json!({"type": "song"}), "SOUND"),
        (json!({"type": "legal_case"}), "CASE"),
        (json!({"type": "legislation"}), "STAT"),
        (json!({"type": "regulation"}), "STAT"),
        (json!({"type": "treaty"}), "STAT"),
        (json!({"type": "bill"}), "BILL"),
        (json!({"type": "hearing"}), "HEAR"),
        (json!({"type": "entry-encyclopedia"}), "ENCYC"),
        (json!({"type": "entry-dictionary"}), "DICT"),
        (json!({"type": "presentation"}), "GEN"),
        (json!({"type": "unrecognized"}), "GEN"),
        (json!({"type": Value::Null}), "GEN"),
    ] {
        let written = ris::record(&fields(record)).unwrap();
        assert!(
            written.text.starts_with(&format!("TY  - {tag}\r\n")),
            "expected {tag}, got {}",
            written.text
        );
    }
}

#[test]
fn a_preprint_exports_as_generic_ris_with_its_repository_and_identifier() {
    let preprint = fields(json!({
        "type":"article", "title":"Invented preprint", "author":[{"family":"Vale","given":"Ada"}],
        "container-title":"Invented Archive", "publisher":"arXiv", "number":"arXiv:9999.12345", "DOI":"10.48550/arXiv.9999.12345"
    }));
    let text = ris::record(&preprint).unwrap().text;
    assert_eq!(
        text,
        concat!(
            "TY  - GEN\r\nTI  - Invented preprint\r\nAU  - Vale, Ada\r\nT2  - Invented Archive\r\nAN  - arXiv:9999.12345\r\n",
            "PB  - arXiv\r\nDO  - 10.48550/arXiv.9999.12345\r\nER  - \r\n"
        )
    );
}

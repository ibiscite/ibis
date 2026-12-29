use crate::home::{
    Words,
    tests::{Fixture, offer},
};
use ibis_core::contract::{Language, home::*};
use std::fs;

#[test]
fn a_check_offers_to_compare_each_distinct_set_even_with_identical_bytes() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let saved = r#"[{"citation-key":"lantern2026","type":"book","title":"An Invented Lantern"}]"#;
    for name in ["draft.json", "References.json"] {
        fs::write(fixture.path(name), saved).unwrap();
    }
    for text in ["No citations.", "See [@lantern2026]."] {
        fs::write(&path, text).unwrap();
        let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let actions: Vec<_> = report
            .actions
            .iter()
            .filter(|action| action.label_id == "compare-set-title")
            .map(|action| crate::catalogue::unmarked(&action.label).to_string())
            .collect();
        if text.starts_with("No") {
            assert!(actions.is_empty());
        } else {
            assert_eq!(actions, ["Compare with draft.json", "Compare with References.json"]);
        }
    }
}

#[test]
fn lab_note_citations_show_only_the_chosen_sets_revision_at_every_mention() {
    let mut fixture = Fixture::new();
    let path = fixture.path("lab.md");
    fs::write(&path, "[@lantern2026; @wash]. Again [@wash].").unwrap();
    for (file, version) in [("lab.json", "1"), ("references.json", "3")] {
        let saved = serde_json::json!([
            {"id":"wash","citation-key":"wash","type":"report","title":"Invented rinse protocol",
             "version":version, "DOI":format!("10.5555/rinse.v{version}")},
            {"id":"lantern2026","citation-key":"lantern2026","type":"book",
             "title":"An Invented Lantern","author":[{"family":"Vale","given":"Ada"}],
             "version":"2","issued":{"date-parts":[[2025,3,4]]}}
        ]);
        fs::write(fixture.path(file), saved.to_string()).unwrap();
    }
    let mut report = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert!(report.citations.iter().all(|row| row.revisions.is_empty()));
    for (file, version) in [("references.json", "3"), ("lab.json", "1")] {
        let compare = report
            .actions
            .iter()
            .find(|action| {
                action.label_id == "compare-set-title" && crate::catalogue::unmarked(&action.label).ends_with(file)
            })
            .unwrap();
        report = fixture.report(HomeWork::Offered { offer: offer(compare) });
        let [first, second] = report.citations.as_slice() else {
            panic!()
        };
        assert_eq!(first.revisions.len(), 2);
        assert!(
            crate::catalogue::unmarked(&first.revisions[0]).contains("In your library now: no version, dated 2026")
        );
        assert_eq!(second.revisions, first.revisions[1..]);
        assert_eq!(
            crate::catalogue::unmarked(&second.revisions[0]),
            format!("wash · Saved: version {version}, DOI 10.5555/rinse.v{version}.")
        );
        assert!(second.items.is_empty());
    }
}

#[test]
fn a_check_offers_to_compare_with_the_references_saved_beside_the_document() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@lantern2026].\n").unwrap();
    let compares = |report: &HomeReport| -> Vec<HomeAction> {
        report
            .actions
            .iter()
            .filter(|action| action.label_id == "compare-set-title")
            .cloned()
            .collect()
    };
    // Another JSON file of that name is not a set, and offers nothing.
    let set = fixture.path("references.json");
    fs::write(&set, r#"{"name": "invented"}"#).unwrap();
    fs::write(fixture.path("draft.json"), "[]").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert!(compares(&report).is_empty());

    let saved = r#"[{"id": "lantern2026", "citation-key": "lantern2026", "type": "book",
        "title": "An Invented Lantern", "author":[{"family":"Vale","given":"Ada"}], "version": "1", "issued": {"date-parts": [[2025, 3, 4]]}}]"#;
    fs::write(&set, saved).unwrap();
    let library = fs::read_to_string(&fixture.library).unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    // Until asked, the check says nothing about the set.
    assert!(report.findings.iter().all(|finding| !finding.text.contains("saved")));
    let offers = compares(&report);
    let [compare] = offers.as_slice() else {
        panic!("{offers:?}")
    };
    assert_eq!(
        crate::catalogue::unmarked(&compare.label),
        "Compare with references.json"
    );

    assert!(crate::catalogue::unmarked(&compare.help).contains("references.json"));
    let compared = fixture.report(HomeWork::Offered { offer: offer(compare) });
    let texts: Vec<_> = compared
        .findings
        .iter()
        .map(|finding| crate::catalogue::unmarked(&finding.text).to_string())
        .collect();
    assert!(
        texts.iter().any(|text| {
            text.starts_with("lantern2026 changed since the references were saved. Saved: version 1, dated 2025-03-04")
                && text.contains("In your library now: no version, dated 2026")
        }),
        "{texts:?}"
    );
    let note = compared.note.as_deref().map(crate::catalogue::unmarked).unwrap();
    assert!(note.contains("Compared with references.json."), "{note}");
    assert_eq!(fs::read_to_string(&set).unwrap(), saved);
    assert_eq!(fs::read_to_string(&fixture.library).unwrap(), library);
    assert_eq!(fs::read_to_string(&path).unwrap(), "See [@lantern2026].\n");

    // The set was damaged after it was offered.
    let again = compares(&compared);
    fs::write(&set, "{").unwrap();
    let job = fixture.run(HomeWork::Offered {
        offer: offer(&again[0]),
    });
    assert!(job.result.is_none());
    assert_eq!(job.status, Words(Language::default()).get("compare-set-unreadable"));
}

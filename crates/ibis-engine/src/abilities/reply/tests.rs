use super::*;

fn rows(paper: &str, reply: &str) -> Vec<Finding> {
    check(paper, reply, Language::English, &Cancellation::default())
        .unwrap()
        .findings
}

#[test]
fn unchanged_words_can_move_and_rewrap_onto_different_lines() {
    let paper = "# Invented study\r\n\r\nThe brass lanterns\r\n  lit the quay.";
    let reply = "Thank you.\nLines 2–3: “The brass lanterns lit\nthe quay.”";
    let found = rows(paper, reply);
    assert_eq!(found[0].reply_line, 2);
    assert_eq!(found[0].status, Status::Moved);
    assert_eq!(
        found[0].replacement.as_deref(),
        Some("“The brass lanterns lit the quay.” (Lines 3–4)")
    );
    let checked = rows(paper, found[0].replacement.as_deref().unwrap());
    assert_eq!(checked[0].status, Status::Current);
    assert_eq!(checked[0].stale_lines, Some(false));
}

#[test]
fn a_quotation_that_was_not_compared_is_never_called_checked() {
    let paper = "The brass lanterns lit the quay.";
    let good = "Line 1: “The brass lanterns lit the quay.”\n\n";
    for bad in [
        "Line 9: “A sentence that went.\n\nMore.",
        "«Otra frase.»",
        "„Ein Satz.“",
        "第9行「別の文」",
        "Line 9: ‘Another sentence.’",
        "Line 9: 'Another sentence.'",
        "Line 9:'Another sentence.'",
        "Line 9.'Seen from the quay.'",
        "Line 9: “   ”",
    ] {
        let report = check(
            paper,
            &format!("{good}{bad}"),
            Language::English,
            &Cancellation::default(),
        )
        .unwrap();
        assert_eq!(report.findings[0].status, Status::Current);
        assert_eq!(
            (report.findings[1].reply_line, report.findings[1].status),
            (3, Status::Unread),
            "{bad}"
        );
        assert!(!report.settled());
    }
}

#[test]
fn an_apostrophe_or_a_quotation_within_one_starts_none() {
    let paper = "The keeper’s ‘brass’ lanterns lit the quay.";
    let reply = "The authors' view and the reviewers’ notes, as in the '90s.\nVale et al.'s claim meets the editors' own.\nLine 1: “The keeper’s ‘brass’ lanterns lit the quay.”";
    assert_eq!(
        rows(paper, reply).iter().map(|row| row.status).collect::<Vec<_>>(),
        [Status::Current]
    );
}

#[test]
fn copied_line_ranges_work_across_languages() {
    for language in Language::ALL {
        for paper in [
            "\nThe brass lanterns lit the quay.",
            "\nThe brass lanterns\nlit the quay.",
        ] {
            let result = check(
                paper,
                "Line 1: “The brass lanterns lit the quay.”",
                language,
                &Cancellation::default(),
            )
            .unwrap();
            let copy = result.findings[0].replacement.as_ref().unwrap();
            assert!(!copy.chars().any(ibis_core::model::is_hidden), "{copy}");
            let again = rows(paper, copy);
            assert_eq!(again[0].stale_lines, Some(false), "{copy}");
        }
    }
}

#[test]
fn edits_keep_the_actual_sentence_and_check_the_old_range_independently() {
    let paper = "We counted seven gulls. The birds did not\nreturn in June.";
    let reply = "\"We counted six gulls.\" (line 1) “The birds did return in June.” (lines 1-3)";
    let found = rows(paper, reply);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].status, Status::Edited);
    assert_eq!(found[0].stale_lines, Some(false));
    assert_eq!(
        found[0].replacement.as_deref(),
        Some("“We counted seven gulls.” (Line 1)")
    );
    assert_eq!(found[1].status, Status::Edited);
    assert_eq!(found[1].stale_lines, Some(true));
    assert_eq!(
        found[1].replacement.as_deref(),
        Some("“The birds did not return in June.” (Lines 1–2)")
    );
}

#[test]
fn neither_old_line_numbers_nor_similar_wording_break_a_tie() {
    for paper in [
        "We counted six gulls.\nWe counted six gulls.",
        "We counted two gulls.\nWe counted seven gulls.",
    ] {
        let found = rows(paper, "Line 1: “We counted six gulls.”");
        assert_eq!(found[0].status, Status::Ambiguous);
        assert_eq!(found[0].current, None);
        assert_eq!(found[0].replacement, None);
    }
}

#[test]
fn adjacent_references_can_wrap_but_never_borrow_another_sentences_line() {
    for reply in ["Line 12:\n“A.”", "“A.”\n(line 12)", "Lines 12 to 14: “A.”"] {
        assert_eq!(rows("A.", reply)[0].status, Status::Moved, "{reply}");
    }
    for reply in [
        "An L2 penalty: “A.”",
        "“A.” We also fixed a typo on line 90.",
        "“A.” (lines 1, 9)",
        "Line 999999999999999999999999: “A.”",
        "“A.”\n\n(line 3)",
    ] {
        let row = &rows("A.", reply)[0];
        assert_eq!(row.status, Status::UnverifiedLines, "{reply}");
        assert!(row.replacement.is_none());
    }
    let pair = rows("A.\nB.", "“A.” On line 2, “B.”");
    assert_eq!(pair[0].status, Status::UnverifiedLines);
    assert_eq!(pair[1].status, Status::Current);
}

#[test]
fn simple_markdown_and_apostrophes_do_not_change_wording() {
    let paper = "> We **don't** need\n> more lanterns.";
    let reply = "Lines 1 and 2: “We don’t need\n> more lanterns.”";
    assert_eq!(rows(paper, reply)[0].status, Status::Current);
    let nested = rows("We called it \"the lantern\".", "Line 1: “We called it the light.”");
    assert_eq!(nested[0].status, Status::Edited);
    assert!(nested[0].replacement.is_none());
}

#[test]
fn incomplete_reviews_never_report_a_clean_result() {
    let cancel = Cancellation::default();
    let repeated = "“The lamps lit the quay.”\n".repeat(129);
    assert_eq!(
        check("The lamps lit the quay.", &repeated, Language::English, &cancel)
            .unwrap_err()
            .code,
        ErrorCode::ResourceLimit
    );
    cancel.cancel();
    assert_eq!(
        check("", "", Language::English, &cancel).unwrap_err().code,
        ErrorCode::Cancelled
    );
}

#[test]
fn an_unrelated_sentence_on_the_cited_line_is_not_a_replacement() {
    let found = rows("No boats remained in port.", "L. 1 “The cranes flew north.”");
    assert_eq!(found[0].status, Status::Missing);
    assert_eq!(found[0].stale_lines, None);
    assert_eq!(found[0].replacement, None);
    assert!(
        !check(
            "",
            "Line 1, no quoted text.",
            Language::English,
            &Cancellation::default()
        )
        .unwrap()
        .settled()
    );
}

use crate::home::tests::Fixture;
use crate::online::tests::Server;
use ibis_core::contract::home::{HomeDocument, HomeOffer, HomeWork, RecordValue};
use std::fs;

fn button(document: &HomeDocument, path: &str) -> HomeOffer {
    document
        .actions
        .iter()
        .find_map(|action| match &action.target {
            HomeTarget::WithFile {
                offer,
                path: selected,
                extensions,
            } if action.label_id == "reply-title" && selected == path && extensions.iter().any(|ext| ext == "md") => {
                Some(*offer)
            }
            _ => None,
        })
        .unwrap()
}

fn compare_file(offer: HomeOffer, file: &str) -> HomeWork {
    HomeWork::Answered {
        offer,
        values: vec![RecordValue {
            id: "file".into(),
            value: file.to_owned(),
        }],
    }
}

#[test]
fn reviewer_reply_offers_only_a_local_copy_of_a_unique_revision() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.txt");
    let reply = fixture.path("response.md");
    let draft = "We found six lanterns by the river.\n";
    let response = "Line 1: “We found four lanterns by the river.”\n“Unrelated words.”";
    fs::write(&path, draft).unwrap();
    fs::write(&reply, response).unwrap();
    fs::remove_file(&fixture.library).unwrap();
    let opened = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    let document = opened.opened_document.unwrap();
    let button = button(&document, &path);
    let report = fixture.report(compare_file(button, &reply));
    assert!(report.tools.is_none() && report.saved.is_none());
    assert!(matches!(
        &report.findings[0].action.as_ref().unwrap().target,
        HomeTarget::CopyText { text, .. } if text == "“We found six lanterns by the river.” (Line 1)"
    ));
    assert!(report.findings[1].action.is_none());
    assert!(matches!(&report.actions[0].target,HomeTarget::Reveal{path} if path == &reply));
    let again = fixture.report(compare_file(button, &reply));
    assert_eq!(again.message, report.message);
    assert_eq!(fs::read_to_string(path).unwrap(), draft);
    assert_eq!(fs::read_to_string(reply).unwrap(), response);
}

#[test]
fn the_file_button_belongs_to_the_selected_document_and_sends_nothing() {
    let server = Server::new();
    let mut fixture = Fixture::with_server(&server);
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    let path = fixture.path("paper.md");
    let other = fixture.path("other.md");
    let reply = fixture.path("letter.txt");
    let text = "We found six lanterns by the river.";
    fs::write(&path, text).unwrap();
    fs::write(&other, text).unwrap();
    fs::write(&reply, "Line 1: “We found six lanterns by the river.”").unwrap();
    let opened = fixture.run(HomeWork::OpenDocument { path: path.clone() });
    let offer = button(&opened.opened_document.unwrap(), &path);
    assert!(fixture.run(HomeWork::Offered { offer }).result.is_none());
    for values in [
        vec![],
        vec![RecordValue {
            id: "path".into(),
            value: reply.clone(),
        }],
        vec![
            RecordValue {
                id: "file".into(),
                value: reply.clone()
            };
            2
        ],
    ] {
        assert!(fixture.run(HomeWork::Answered { offer, values }).result.is_none());
    }
    fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    let report = fixture.report(compare_file(offer, &reply));
    assert!(report.findings.is_empty());
    let chosen = fixture.run(HomeWork::ChooseDocument { path: other.clone() });
    let Some(HomeResult::Document { document }) = chosen.result else {
        panic!("{}", chosen.status)
    };
    assert!(fixture.run(compare_file(offer, &reply)).result.is_none());
    fixture.report(compare_file(button(&document, &other), &reply));
    assert!(server.requests.lock().unwrap().is_empty());
}

use super::*;
use crate::online::tests::Server;
use crate::request::AbilityRequest;
use ibis_core::contract::ErrorCode;
use serde_json::json;

fn ran(engine: &Engine, document: &Path, grant: &str) -> Result<crate::DispatchResult, EngineError> {
    let mut request = AbilityRequest::of(ABILITY.id);
    request.document = Some(document.to_owned());
    request.answers.insert("grant".into(), grant.into());
    engine.dispatch(crate::Method::Ability, &json!(request), &Cancellation::default())
}

fn report(text: &str) -> Report {
    Report::of(&text.lines().map(str::to_owned).collect::<Vec<_>>())
}

fn paper(title: &str, family: &str) -> ibis_core::contract::Csl {
    serde_json::from_value(json!({"title":title,"author":[{"family":family}],"DOI":"10.5555/tide"})).unwrap()
}

#[test]
fn a_paper_is_in_a_report_by_its_doi_or_its_title_and_not_by_words_that_only_look_alike() {
    let long = paper("Tide clocks of an invented harbour", "Vale");
    for (text, there) in [
        ("https://doi.org/10.5555/TIDE.", true),
        ("doi = {10.5555/tide},", true),
        ("10.5555/tide-pools and 10.5555/tide.2", false),
        ("10.5555/tide:2 and 10.5555/tide(2)", false),
        ("(10.5555/tide): clocks", true),
        ("Tide clocks of an\ninvented harbour.", true),
        ("title = {{T}ide Clocks of an {I}nvented Harbour}", true),
        ("Tide clocks of an old harbour", false),
    ] {
        assert_eq!(report(text).has("10.5555/tide", &long), there, "{text}");
    }
    let short = paper("Tides", "Vale");
    for (text, there) in [
        ("The tides rose.", false),
        ("Vale M. Tides. Invented Waters, 2024.", true),
    ] {
        assert_eq!(report(text).has("10.5555/tide", &short), there, "{text}");
    }
}

#[test]
fn a_paper_left_out_of_a_grant_report_is_named() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("private.bib");
    let quay = "@article{quay, author={Fen, Rui}, title={The invented quay}, year={2024}, doi={10.5555/QUAY}}\n";
    std::fs::write(&library, quay).unwrap();
    engine.open_file(&library, &Cancellation::default()).unwrap();
    let document = ibis_sources::real_path(folder.path())
        .unwrap()
        .join("private-report.md");
    // A yes from a change is never an instruction to contact Crossref.
    std::fs::write(&document, "Private results").unwrap();
    let mut invalid = AbilityRequest::of(ABILITY.id);
    invalid.document = Some(document.clone());
    invalid.answers.insert("grant".into(), "AB-42".into());
    invalid.yes = Some(ibis_core::contract::Fingerprint::of_bytes(b"change"));
    let error = engine
        .dispatch(crate::Method::Ability, &json!(invalid), &Cancellation::default())
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BadInput);
    assert!(server.requests.lock().unwrap().is_empty());

    let ask = |text: &str, grant: &str| {
        std::fs::write(&document, text).unwrap();
        ran(&engine, &document, grant).unwrap().data
    };
    let text =
        "Private results [@quay] and [@unknown].\n\n1. Moss A. An invented\n   tide. 2025.\n2. doi:10.5555/mist\n";
    let found = ask(text, "AB-42");
    assert_eq!(found["listed"], 4);
    assert_eq!(found["missing"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found["missing"][0]["doi"], "10.5555/unnamed");
    assert_eq!(found["missing"][0]["title"], "Tide readings");
    assert_eq!(found["unresolved_citations"], 1);
    assert_eq!(found["complete"], true);
    assert_eq!(found["references_read"], true);
    // "ab-42" and a paper without a number came back too, and are not passed over.
    assert_eq!(found["unmatched"], 2);
    assert_eq!(std::fs::read_to_string(&document).unwrap(), text);

    let all = ask(&format!("{text}3. https://doi.org/10.5555/unnamed\n"), "grant:AB-42");
    assert_eq!(all["missing"], json!([]));
    let funder = ask("Nothing yet.\n", "AB-42 funder:10.13039/999992");
    assert_eq!(funder["missing"].as_array().unwrap().len(), 1);
    assert_eq!(funder["missing"][0]["grants"][0]["funder"], "Mist Fund");
    // A number no paper names is an answer, not a failure.
    let none = ask(text, "NONE-1");
    assert_eq!((&none["listed"], &none["unmatched"]), (&json!(0), &json!(0)));
    let other = ask(text, "AB-042");
    assert_eq!((&other["listed"], &other["unmatched"]), (&json!(0), &json!(6)));

    for request in server.requests.lock().unwrap().iter() {
        let sent = format!("{}{}", request.line, request.headers).to_lowercase();
        assert!(sent.contains("award.number") && !sent.contains("private"), "{sent}");
        assert!(request.body.is_empty());
    }
}

#[test]
fn a_grant_report_never_takes_a_failed_answer_for_no_paper() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = ibis_sources::real_path(folder.path()).unwrap().join("report.md");
    std::fs::write(&document, "Nothing yet.\n").unwrap();
    // A 404, an empty body, and an answer that doesn't say how many there are.
    for grant in ["LOST-1", "BLANK-1", "UNCOUNTED-1"] {
        let error = ran(&engine, &document, grant).unwrap_err();
        assert_ne!(error.code, ErrorCode::NotFound, "{grant}");
    }
}

#[test]
fn a_grant_report_says_what_it_could_not_compare() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = ibis_sources::real_path(folder.path()).unwrap().join("report.tex");
    let ask = |text: &str| {
        std::fs::write(&document, text).unwrap();
        ran(&engine, &document, "AB-42").unwrap()
    };
    let unread = ask("\\input{chapter-that-is-gone}\nNothing yet.\n");
    assert_eq!(unread.data["references_read"], false);
    let text = unread.text.unwrap();
    assert!(text.contains("couldn’t read all references"), "{text}");

    let all = ask("10.5555/quay 10.5555/tide 10.5555/mist 10.5555/unnamed\n");
    assert_eq!(all.data["missing"], json!([]));
    let text = crate::catalogue::unmarked(&all.text.unwrap());
    assert!(text.contains("4 papers Ibis could match"), "{text}");
    assert!(text.contains("2 more papers"), "{text}");
    assert_eq!(all.exit_code, ibis_core::contract::ExitCode::Findings);
}

#[test]
fn a_paper_named_only_in_a_footnote_or_a_text_box_is_in_the_report() {
    use std::io::Write;
    const WORD: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true).with_documents_in_process();
    let document = ibis_sources::real_path(folder.path()).unwrap().join("report.docx");
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let body = format!(
        "<w:document {WORD}><w:body><w:p><w:r><w:t>Our work.</w:t></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r>\
         <w:r><w:txbxContent>{}</w:txbxContent></w:r></w:p></w:body></w:document>",
        paragraph("Rui Fen, The invented quay, 2024")
    );
    let note = format!(
        "<w:footnotes {WORD}><w:footnote w:id=\"1\">{}</w:footnote></w:footnotes>",
        paragraph("A. Moss, ‘An invented tide’ (2025) 12.")
    );
    let comment = format!(
        "<w:comments {WORD}><w:comment w:id=\"1\">{}</w:comment></w:comments>",
        paragraph("Still missing: 10.5555/mist")
    );
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&document).unwrap());
    for (name, xml) in [
        (
            "[Content_Types].xml",
            "<Types>application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml</Types>",
        ),
        ("word/document.xml", &body),
        ("word/footnotes.xml", &note),
        ("word/comments.xml", &comment),
    ] {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(xml.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
    let found = ran(&engine, &document, "AB-42").unwrap().data;
    let missing: Vec<_> = (found["missing"].as_array().unwrap().iter())
        .map(|paper| paper["doi"].as_str().unwrap())
        .collect();
    assert_eq!(missing, ["10.5555/mist", "10.5555/unnamed"]);
}

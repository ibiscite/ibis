//! `format` end to end through the engine and the real `ibis __document`
//! child (decision 0060). Every document and reference is invented here.
#![cfg(test)]
use crate::zotero_support as zotero;
use ibis_engine::test_support::TestHome;
use ibis_engine::{Cancellation, Engine, FormatRefusal, FormatRequest, FormatResult};
use ibis_sources::document::Refusal;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

use crate::office_support as office_fixture;
use office_fixture::{archive, docx, odt};

const LIBRARY: &str = "\
@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@book{vale2024tides, author = {Vale, Avery}, title = {Tides of the South}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
";

struct Folder {
    folder: TestHome,
    engine: Engine,
}

impl Folder {
    fn new() -> Self {
        let folder = TestHome::new().unwrap();
        // macOS reaches its temporary folder through a link; documents are read without following one.
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("refs.bib"), LIBRARY).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_document_reader(env!("CARGO_BIN_EXE_ibis").into());
        engine
            .open_file_observed(&root.join("refs.bib"), &Cancellation::default())
            .unwrap();
        Self { folder, engine }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join(name)
    }
    fn format(&self, input: &str, output: &str, style: &str) -> FormatResult {
        self.engine
            .format_document(
                &FormatRequest {
                    document: self.path(input),
                    output: self.path(output),
                    style: style.into(),
                    output_locale: None,
                },
                &Cancellation::default(),
            )
            .unwrap()
    }
}

/// Each paragraph's text, tabs kept, from a written DOCX or ODT.
fn text_of(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let (name, end) = if archive.by_name("content.xml").is_ok() {
        ("content.xml", "</text:p>")
    } else {
        ("word/document.xml", "</w:p>")
    };
    let mut xml = String::new();
    archive.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml.split(end)
        .map(|paragraph| {
            let paragraph = paragraph.replace("<w:tab/>", "\t").replace("<text:tab/>", "\t");
            let mut text = String::new();
            let mut inside = false;
            for c in paragraph.chars() {
                match c {
                    '<' => inside = true,
                    '>' => inside = false,
                    c if !inside => text.push(c),
                    _ => {}
                }
            }
            text.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
        })
        .filter(|text| !text.is_empty())
        .collect()
}

const DRAFT: &str = concat!(
    r#"<w:p><w:r><w:t xml:space="preserve">Lanterns guide ships [@va</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">le2024, p. 12]</w:t></w:r>"#,
    r#"<w:r><w:t xml:space="preserve">, and tides follow clouds [@vale2024tides; @fen2023].</w:t></w:r></w:p>"#,
    r#"<w:p><w:r><w:t xml:space="preserve">Again [@vale2024], while [@fen2023, ch. 3] disagrees.</w:t></w:r></w:p>"#,
    r#"<w:p><w:r><w:t>[bibliography]</w:t></w:r></w:p>"#,
);

#[test]
fn a_word_draft_is_cited_in_apa_then_restyled_in_ieee_from_the_same_original() {
    let folder = Folder::new();
    std::fs::write(folder.path("draft.docx"), docx(DRAFT)).unwrap();
    let before = std::fs::read(folder.path("draft.docx")).unwrap();

    let FormatResult::Written(report) = folder.format("draft.docx", "apa.docx", "apa") else {
        panic!()
    };
    assert_eq!((report.citations, report.references, report.placed), (4, 3, true));
    let apa = text_of(&folder.path("apa.docx"));
    // Two works by one author in one year get their letters from the whole document.
    assert_eq!(
        apa[..2],
        [
            "Lanterns guide ships (Vale, 2024a, p. 12), and tides follow clouds (Fen, 2023; Vale, 2024b).",
            "Again (Vale, 2024a), while (Fen, 2023, Chapter 3) disagrees.",
        ]
    );
    assert!(
        apa[2].starts_with("Fen, R. (2023). Clouds over invented hills."),
        "{apa:?}"
    );
    assert!(
        apa[3].starts_with("Vale, A. (2024a). Lanterns of the North."),
        "{apa:?}"
    );
    assert!(apa[4].starts_with("Vale, A. (2024b). Tides of the South."), "{apa:?}");

    let FormatResult::Written(_) = folder.format("draft.docx", "ieee.docx", "ieee") else {
        panic!()
    };
    let ieee = text_of(&folder.path("ieee.docx"));
    // Numbers follow first citation, and so does the list.
    assert_eq!(
        ieee[0],
        "Lanterns guide ships [1, p. 12], and tides follow clouds [2], [3]."
    );
    assert!(ieee[2].starts_with("[1]\tA. Vale, Lanterns of the North"), "{ieee:?}");
    assert!(ieee[4].starts_with("[3]\tR. Fen,"), "{ieee:?}");

    // The original is untouched, and no copy is ever replaced.
    assert_eq!(std::fs::read(folder.path("draft.docx")).unwrap(), before);
    let apa_bytes = std::fs::read(folder.path("apa.docx")).unwrap();
    assert_eq!(
        folder.format("draft.docx", "apa.docx", "ieee"),
        FormatResult::Refused(FormatRefusal::OutputExists)
    );
    assert_eq!(std::fs::read(folder.path("apa.docx")).unwrap(), apa_bytes);
    assert_eq!(
        folder.format("draft.docx", "draft.docx", "apa"),
        FormatResult::Refused(FormatRefusal::SameFile)
    );
    assert_eq!(
        folder.format("draft.docx", "final.odt", "apa"),
        FormatResult::Refused(FormatRefusal::OutputKind)
    );
}

#[test]
fn an_opendocument_draft_gets_its_reference_list_at_the_end() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("draft.odt"),
        odt(concat!(
            r#"<text:p>Clouds <text:span text:style-name="T1">[@fen</text:span>2023, pp. 3-4] gather.</text:p>"#,
            r#"<text:p>As @vale2024 [p. 2] says, and later [-@vale2024].</text:p>"#,
        )),
    )
    .unwrap();
    let FormatResult::Written(report) = folder.format("draft.odt", "final.odt", "apa") else {
        panic!()
    };
    assert!(!report.placed);
    let text = text_of(&folder.path("final.odt"));
    assert_eq!(text[0], "Clouds (Fen, 2023, pp. 3–4) gather.");
    assert_eq!(text[1], "As Vale (2024, p. 2) says, and later (2024).");
    assert!(text[2].starts_with("Fen, R. (2023)."), "{text:?}");
    // A numeric style has no author to name in a sentence: refused, not guessed.
    let FormatResult::Refused(FormatRefusal::Markers(issues)) = folder.format("draft.odt", "ieee.odt", "ieee") else {
        panic!()
    };
    assert!(!issues.is_empty());
    assert!(!folder.path("ieee.odt").exists());
}

#[test]
fn the_cli_formats_its_zotero_scan_markers_in_word_and_open_document() {
    let home = TestHome::new().unwrap();
    let root = home.path().canonicalize().unwrap();
    let server = zotero::Server::new();
    let engine = Engine::with_zotero_port(server.port)
        .unwrap()
        .with_document_reader(env!("CARGO_BIN_EXE_ibis").into());
    let run = |args: &[&str]| {
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let code = ibis::run_with(
            engine.clone(),
            std::iter::once("ibis")
                .chain(args.iter().copied())
                .map(Into::into)
                .collect(),
            Cursor::new(Vec::new()),
            &mut output,
            &mut errors,
            ibis::OutputMode::Plain,
        );
        (
            code,
            String::from_utf8(output).unwrap(),
            String::from_utf8(errors).unwrap(),
        )
    };
    let (code, marker, errors) = run(&[
        "cite",
        "Synthetic2026",
        "--locator",
        "p. 12",
        "--format",
        "scannable-cite",
        "--zotero",
    ]);
    assert_eq!(code, 0, "{errors}");
    assert!(
        marker.contains("p. 12 |") && marker.contains("zu:0:SYNTH234"),
        "{marker}"
    );
    for (ext, bytes) in [
        (
            "docx",
            docx(&format!(
                "<w:p><w:r><w:t>Synthetic fieldwork {}.</w:t></w:r></w:p>",
                marker.trim()
            )),
        ),
        (
            "odt",
            odt(&format!("<text:p>Synthetic fieldwork {}.</text:p>", marker.trim())),
        ),
    ] {
        let input = root.join(format!("scan.{ext}"));
        let output = root.join(format!("finished.{ext}"));
        std::fs::write(&input, &bytes).unwrap();
        let (code, json, errors) = run(&[
            "format",
            input.to_str().unwrap(),
            "--to",
            output.to_str().unwrap(),
            "--zotero",
            "--json",
        ]);
        assert_eq!(code, 0, "{json} {errors}");
        let answer: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(answer["data"]["outcome"], "written", "{answer}");
        assert_eq!(answer["data"]["references"], 1, "{answer}");
        let parts = text_of(&output);
        assert!(
            parts[0].contains("2026, p. 12") && !parts[0].contains("zu:0:"),
            "{parts:?}"
        );
        assert!(parts[1].to_lowercase().contains("invented atlas"), "{parts:?}");
        assert_eq!(std::fs::read(input).unwrap(), bytes);
    }
}

#[test]
fn every_missing_key_and_damaged_marker_is_named_and_nothing_is_written() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("draft.docx"),
        docx(concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">First [@nobody2020], then [@vale2024 @fen2023].</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">Last [@fen2023; @ghost1999, p. 2</w:t></w:r></w:p>"#,
        )),
    )
    .unwrap();
    let FormatResult::Refused(FormatRefusal::Markers(issues)) = folder.format("draft.docx", "final.docx", "apa") else {
        panic!()
    };
    let places: Vec<(usize, usize)> = issues
        .iter()
        .map(|issue| (issue.place.paragraph, issue.place.column))
        .collect();
    assert_eq!(places, [(1, 7), (1, 27), (2, 6)]);
    assert_eq!(issues[0].place.text, "[@nobody2020]");
    assert!(!folder.path("final.docx").exists());
    std::fs::write(
        folder.path("plain.docx"),
        docx(r#"<w:p><w:r><w:t>See [@fen2023].</w:t></w:r></w:p>"#),
    )
    .unwrap();
    assert_eq!(
        folder.format("plain.docx", "notes.docx", "chicago-notes-bibliography"),
        FormatResult::Refused(FormatRefusal::NoteStyle)
    );
}

#[test]
fn a_hostile_document_is_refused_by_the_child() {
    let folder = Folder::new();
    let entries = [
        ("word/document.xml", b"<w:document/>".as_slice()),
        ("../../escape.xml", b"x".as_slice()),
    ];
    std::fs::write(folder.path("draft.docx"), archive(&entries)).unwrap();
    assert_eq!(
        folder.format("draft.docx", "final.docx", "apa"),
        FormatResult::Refused(FormatRefusal::Document(Refusal::Unsafe))
    );
    assert!(!folder.folder.path().parent().unwrap().join("escape.xml").exists());
}

#[test]
fn citation_numbers_do_not_count_as_printed_locators() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("draft.docx"),
        docx(r#"<w:p><w:r><w:t>[@vale2024, p. 1; @fen2023, p. 2]</w:t></w:r></w:p>"#),
    )
    .unwrap();
    let result = folder.format("draft.docx", "nature.docx", "nature");
    let FormatResult::Refused(FormatRefusal::Markers(issues)) = result else {
        panic!("{result:?}")
    };
    let keys: Vec<_> = issues
        .iter()
        .map(|issue| match &issue.issue {
            ibis_engine::FormatIssueKind::LocatorNotPrinted { key } => key.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(keys, ["vale2024", "fen2023"]);
    assert!(!folder.path("nature.docx").exists());

    // A processor-rendered page with the same value as a citation number is valid.
    assert!(matches!(
        folder.format("draft.docx", "ieee.docx", "ieee"),
        FormatResult::Written(_)
    ));
    assert_eq!(text_of(&folder.path("ieee.docx"))[0], "[1, p. 1], [2, p. 2]");

    // Range shortening and Roman page presentation remain valid locators.
    for (index, locator) in ["321-328", "xii"].into_iter().enumerate() {
        std::fs::write(
            folder.path("range.docx"),
            docx(&format!(
                r#"<w:p><w:r><w:t>[@vale2024, p. {locator}]</w:t></w:r></w:p>"#
            )),
        )
        .unwrap();
        let result = folder.format("range.docx", &format!("range-{index}.docx"), "apa");
        assert!(matches!(result, FormatResult::Written(_)), "{locator}: {result:?}");
    }
}

#[test]
fn a_document_bibliography_keeps_authors_before_a_year_margin() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("draft.odt"),
        odt("<text:p>[@vale2024]</text:p><text:p>[bibliography]</text:p>"),
    )
    .unwrap();
    let result = folder.format("draft.odt", "final.odt", "administrative-science-quarterly");
    assert!(matches!(result, FormatResult::Written(_)), "{result:?}");
    let text = text_of(&folder.path("final.odt"));
    assert_eq!(text.len(), 2);
    let entry = &text[1];
    assert!(entry.contains("Vale"), "{entry}");
    assert!(entry.find("Vale") < entry.find("2024"), "{entry}");
    assert!(entry.contains("Lanterns"), "{entry}");
}

#[test]
fn incomplete_bibliography_editors_refuse_the_document_even_with_complete_authors() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("chapter.bib"),
        "@incollection{chapter, author={Vale, Avery}, editor={Fen, Robin and others}, title={Invented Lanterns}, booktitle={Invented Volume}, year={2024}, pages={1--20}, publisher={Imaginary Press}}",
    )
    .unwrap();
    folder
        .engine
        .open_file_observed(&folder.path("chapter.bib"), &Cancellation::default())
        .unwrap();
    std::fs::write(
        folder.path("draft.docx"),
        docx(r#"<w:p><w:r><w:t>[@chapter]</w:t></w:r></w:p>"#),
    )
    .unwrap();
    let result = folder.format("draft.docx", "final.docx", "apa");
    let FormatResult::Refused(FormatRefusal::Markers(issues)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(issues.len(), 1);
    assert!(matches!(
        &issues[0].issue,
        ibis_engine::FormatIssueKind::Citation { key, problem: ibis_core::contract::CitationError::UnsupportedForm }
            if key == "chapter"
    ));
    assert!(!folder.path("final.docx").exists());
}

#[test]
fn a_word_or_opendocument_draft_is_checked_like_a_text_manuscript() {
    use ibis_engine::{CheckRequest, CheckResult, DocumentProblem, ManuscriptKind};
    let folder = Folder::new();
    let draft = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Lanterns guide ships [@vale2024, p. 12].</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Clouds gather [@ghost2020] and [@fen2023.</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">They wrote “lanterns guide ships” [@vale2024].</w:t></w:r></w:p>"#,
    );
    std::fs::write(folder.path("draft.docx"), docx(draft)).unwrap();
    std::fs::write(
        folder.path("draft.odt"),
        odt(concat!(
            r#"<text:p>Clouds gather [@ghost2020] and [@fen2023.</text:p>"#,
            r#"<text:p>They wrote “lanterns guide ships” [@vale2024].</text:p>"#,
        )),
    )
    .unwrap();
    for (name, kind, line) in [
        ("draft.docx", ManuscriptKind::Docx, 2),
        ("draft.odt", ManuscriptKind::Odt, 1),
    ] {
        let request = CheckRequest {
            document: Some(folder.path(name)),
            ..CheckRequest::default()
        };
        let checked = folder
            .engine
            .check_document(&request, &Cancellation::default())
            .unwrap();
        let CheckResult::Checked(checked) = checked.value else {
            panic!("{name} was not read: {:?}", checked.value)
        };
        assert_eq!(checked.read.kind, kind);
        let found: Vec<_> = checked
            .read
            .findings
            .iter()
            .map(|finding| {
                (
                    finding.place.map(|place| place.line),
                    finding.key.clone(),
                    finding.problem,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (Some(line), Some("ghost2020".to_owned()), DocumentProblem::Missing),
                (Some(line), None, DocumentProblem::Unclosed),
                (
                    Some(line + 1),
                    Some("vale2024".to_owned()),
                    DocumentProblem::QuoteWithoutLocator
                ),
            ],
            "{name}"
        );
    }
}

#[test]
fn a_word_brief_gets_words_own_table_of_authorities_fields_in_a_copy() {
    let folder = Folder::new();
    let brief = docx(concat!(
        r#"<w:p><w:r><w:t>Table of Authorities</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>[table of authorities]</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Vale v. Harbor Lantern Co.</w:t></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">, 512 U.S. 100, 104 (1994). Id. at 105.</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Under 42 U.S.C. § 1983 the claim stands. 99 F.4th at 3.</w:t></w:r></w:p>"#,
    ));
    std::fs::write(folder.path("brief.docx"), &brief).unwrap();
    let ask = |output: Option<&str>| {
        let mut params = serde_json::json!({ "document": folder.path("brief.docx") });
        if let Some(output) = output {
            params["output"] = serde_json::json!(folder.path(output));
        }
        folder
            .engine
            .dispatch(ibis_engine::Method::Authorities, &params, &Cancellation::default())
            .unwrap()
    };
    let read = ask(None);
    let data = &read.data;
    assert_eq!(data["paragraphs"], true);
    assert_eq!(
        data["authorities"][0]["text"],
        "Vale v. Harbor Lantern Co., 512 U.S. 100 (1994)"
    );
    assert_eq!(data["authorities"][0]["places"], serde_json::json!([3]));
    assert_eq!(data["authorities"][1]["text"], "42 U.S.C. § 1983");
    assert_eq!(data["untraced"][0]["text"], "99 F.4th at 3");
    assert_eq!(data["untraced"][0]["place"], 4);

    let marked = ask(Some("marked.docx"));
    assert_eq!(
        marked.data["copy"],
        serde_json::json!({"outcome": "written", "marks": 3, "table": true})
    );
    // The brief is unchanged; the copy reads the same, with hidden fields.
    assert_eq!(std::fs::read(folder.path("brief.docx")).unwrap(), brief);
    let mut xml = String::new();
    ZipArchive::new(Cursor::new(std::fs::read(folder.path("marked.docx")).unwrap()))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert_eq!(xml.matches(" TA \\l ").count(), 2, "{xml}");
    assert_eq!(xml.matches(" TA \\s ").count(), 1, "{xml}");
    assert!(xml.contains(r#" TOA \h \c "1" \p "#), "{xml}");
    assert!(xml.contains(r#" TOA \h \c "2" \p "#), "{xml}");
    assert!(
        xml.find(r#"\c "1""#) < xml.find(r#"\c "2""#),
        "cases come before statutes: {xml}"
    );
    // Nothing is replaced and nothing is marked twice.
    assert_eq!(
        ask(Some("marked.docx")).data["copy"],
        serde_json::json!({"outcome": "refused", "reason": "output-exists"})
    );
    std::fs::copy(folder.path("marked.docx"), folder.path("again.docx")).unwrap();
    let again = folder
        .engine
        .dispatch(
            ibis_engine::Method::Authorities,
            &serde_json::json!({ "document": folder.path("again.docx"), "output": folder.path("twice.docx") }),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(
        again.data["copy"],
        serde_json::json!({"outcome": "refused", "reason": "already-marked"})
    );
    assert!(!folder.path("twice.docx").exists());
}

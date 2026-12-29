//! `format` end to end through the engine and the real `ibis __document`
//! child. Every document and reference is invented here.
#![cfg(test)]
use crate::zotero_support as zotero;
use ibis_engine::test_support::TestHome;
use ibis_engine::{Cancellation, Engine, FormatRefusal, FormatRequest, FormatResult};
use ibis_sources::document::Refusal;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

use crate::office_support as office_fixture;
use office_fixture::{archive, docx, docx_with_notes, odt};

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
            .with_document_reader(env!("CARGO_BIN_EXE_ibis").into())
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
        engine
            .open_file_id(&root.join("refs.bib"), &Cancellation::default())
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

fn cli(engine: &Engine, args: &[&str]) -> (u8, String, String) {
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
}

#[test]
fn the_cli_formats_its_zotero_scan_markers_in_word_and_open_document() {
    let home = TestHome::new().unwrap();
    let root = home.path().canonicalize().unwrap();
    let server = zotero::Server::new();
    let engine = Engine::with_zotero_port(server.port)
        .unwrap()
        .with_document_reader(env!("CARGO_BIN_EXE_ibis").into());
    let run = |args: &[&str]| cli(&engine, args);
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
        .open_file_id(&folder.path("chapter.bib"), &Cancellation::default())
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
        ibis_engine::FormatIssueKind::Citation { key, problem: ibis_core::contract::CitationError::IncompleteNames }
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
    let note = r#"<w:footnote w:id="1"><w:p><w:r><w:t>See [@noted2020].</w:t></w:r></w:p></w:footnote>"#;
    std::fs::write(folder.path("draft.docx"), docx_with_notes(draft, note)).unwrap();
    std::fs::write(
        folder.path("draft.odt"),
        odt(concat!(
            r#"<text:p>Clouds gather [@ghost2020] and [@fen2023.</text:p>"#,
            r#"<text:p>They wrote “lanterns guide ships” [@vale2024].<text:note><text:note-body>"#,
            r#"<text:p>See [@noted2020].</text:p></text:note-body></text:note></text:p>"#,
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
            panic!("{name} wasn’t read: {:?}", checked.value)
        };
        assert_eq!(checked.read.kind, kind);
        let found: Vec<_> = checked
            .read
            .findings
            .iter()
            .map(|finding| {
                (
                    finding.place.map(|place| (place.aside, place.line)),
                    finding.key.clone(),
                    finding.problem,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (
                    Some((false, line)),
                    Some("ghost2020".to_owned()),
                    DocumentProblem::Missing
                ),
                (Some((false, line)), None, DocumentProblem::Unclosed),
                (
                    Some((false, line + 1)),
                    Some("vale2024".to_owned()),
                    DocumentProblem::QuoteWithoutLocator
                ),
                (Some((true, 1)), Some("noted2020".to_owned()), DocumentProblem::Missing),
            ],
            "{name}"
        );
    }
}

/// The citations Ibis and Zotero keep up to date, in the text and in a note,
/// beside a typed marker. Of two works cited, a library has one.
#[test]
fn a_check_reads_the_citations_word_and_writer_keep_up_to_date() {
    use ibis_engine::{
        CheckRequest, CheckResult, DocumentProblem, Field, FieldCite, FieldSet, FieldsApp, FieldsRequest, FieldsResult,
    };
    let folder = Folder::new();
    let cite = |app| {
        let fields = FieldsRequest {
            app,
            places: None,
            adopt_zotero: false,
            current_library: false,
            prefs: None,
            style: Some("apa".into()),
            default_style: false,
            locale: None,
            fields: vec![Field {
                id: "one".into(),
                code: String::new(),
                text: String::new(),
                note: 0,
                endnote: false,
                fixed: false,
                held: false,
                set: Some(FieldSet::Citation(vec![FieldCite {
                    item: ibis_engine::request::ItemSelector::Key("vale2024".into()),
                    record: None,
                    locator: serde_json::from_str(r#"{"term":"page","value":"7"}"#).unwrap(),
                    prefix: String::new(),
                    suffix: String::new(),
                    suppress_author: false,
                }])),
            }],
        };
        let answer = folder
            .engine
            .document_fields(&fields, &Cancellation::default())
            .unwrap();
        let FieldsResult::Refreshed(answer) = answer else {
            panic!("{answer:?}")
        };
        let code = answer.edits[0].code.clone();
        code.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
    };
    let away = r#"ZOTERO_ITEM CSL_CITATION {"citationItems":[{"uris":["http://zotero.org/groups/12/items/ABCD2345"],"itemData":{"title":"A Lost Harbor"}}]}"#
        .replace('"', "&quot;");
    let word = |code: &str, shown: &str| {
        // Word splits a long code over several runs.
        let (start, end) = code.split_at(code.find("CSL").unwrap());
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{start}</w:instrText></w:r><w:r><w:instrText xml:space="preserve">{end}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{shown}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    };
    let body = format!(
        r#"<w:p><w:r><w:t>Notes</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Lamps </w:t></w:r>{}<w:r><w:t xml:space="preserve"> and [@fen2023]</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p>"#,
        word(&cite(FieldsApp::Word), "(Vale, 2024, p. 7)")
    );
    let note = format!(
        r#"<w:footnote w:id="2"><w:p>{}</w:p></w:footnote>"#,
        word(&format!(" ADDIN {away} "), "Lost Harbor")
    );
    std::fs::write(folder.path("live.docx"), docx_with_notes(&body, &note)).unwrap();
    let mark = |code: &str, shown: &str| {
        format!(
            r#"<text:reference-mark-start text:name="{code}"/>{shown}<text:reference-mark-end text:name="{code}"/>"#
        )
    };
    let body = format!(
        r#"<text:p>Notes</text:p><text:p>Lamps {} and [@fen2023]<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>{}</text:p></text:note-body></text:note></text:p>"#,
        mark(&cite(FieldsApp::Libreoffice), "(Vale, 2024, p. 7)"),
        mark(&format!("{away} RND1a2b"), "Lost Harbor")
    );
    std::fs::write(folder.path("live.odt"), odt(&body)).unwrap();
    for name in ["live.docx", "live.odt"] {
        let request = CheckRequest {
            document: Some(folder.path(name)),
            cited: true,
            ..CheckRequest::default()
        };
        let checked = folder
            .engine
            .check_document(&request, &Cancellation::default())
            .unwrap();
        let CheckResult::Checked(checked) = checked.value else {
            panic!("{name} wasn’t read: {:?}", checked.value)
        };
        let cited: Vec<_> = checked
            .cited
            .iter()
            .map(|cited| {
                (
                    cited.place.line,
                    cited.place.column,
                    cited.live.as_deref(),
                    cited.cites[0].key.as_str(),
                )
            })
            .collect();
        assert_eq!(
            cited,
            [
                (2, 7, Some("(Vale, 2024, p. 7)"), "vale2024"),
                (2, 30, None, "fen2023"),
                (2, 40, Some("Lost Harbor"), "“A Lost Harbor”"),
            ],
            "{name}"
        );
        assert_eq!(checked.cited[0].cites[0].locator.as_ref().unwrap().value, "7");
        assert_eq!((checked.read.citations, checked.read.live), (3, 2), "{name}");
        let found: Vec<_> = checked
            .read
            .findings
            .iter()
            .map(|found| (found.key.as_deref(), found.problem))
            .collect();
        assert_eq!(found, [(Some("“A Lost Harbor”"), DocumentProblem::Missing)], "{name}");
    }
}

/// Zotero's own citations name its items by address, whoever's account wrote
/// them. A damaged citation is reported where it stands, and no static copy
/// leaves out what Word keeps up to date.
#[test]
fn zoteros_own_citations_are_found_and_damaged_ones_named() {
    let home = TestHome::new().unwrap();
    let root = home.path().canonicalize().unwrap();
    let server = zotero::Server::new();
    let engine = Engine::with_zotero_port(server.port)
        .unwrap()
        .with_document_reader(env!("CARGO_BIN_EXE_ibis").into());
    let live = |items: &str| {
        let code = format!(r#"ADDIN ZOTERO_ITEM CSL_CITATION {{"citationItems":{items}}}"#).replace('"', "&quot;");
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>{code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>(Shown)</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let item = |uris: &str| format!(r#"[{{"id":7,"uris":{uris},"itemData":{{"title":"Invented atlas"}}}}]"#);
    let body = [
        live(&item(r#"["http://zotero.org/users/475/items/SYNTH234"]"#)),
        // Dragged between libraries: its first address is not one Ibis reads.
        live(&item(
            r#"["http://zotero.org/groups/12/items/ABCD2345","http://zotero.org/users/local/Invented/items/SYNTH234"]"#,
        )),
        live(&item(r#"["http://zotero.org/groups/12/items/ABCD2345"]"#)),
        live(&item(r#"["http://zotero.org/groups/12/items/EFGH2345"]"#)),
        live("[]"),
        live("[{"),
    ]
    .concat();
    let input = root.join("live.docx");
    std::fs::write(&input, docx(&body)).unwrap();
    let (_, json, errors) = cli(&engine, &["check", input.to_str().unwrap(), "--zotero", "--json"]);
    let answer: serde_json::Value = serde_json::from_str(&json).unwrap_or_else(|_| panic!("{json} {errors}"));
    let found: Vec<_> = answer["data"]["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"))
        .iter()
        .map(|finding| {
            (
                finding["place"]["line"].as_u64().unwrap(),
                finding["problem"].as_str().unwrap(),
            )
        })
        .collect();
    // Two works of one title stay two.
    assert_eq!(
        found,
        [
            (3, "missing"),
            (4, "missing"),
            (5, "damaged-field"),
            (6, "damaged-field")
        ],
        "{answer}"
    );

    let folder = Folder::new();
    let typed = "<w:p><w:r><w:t>See [@fen2023].</w:t></w:r></w:p>";
    let mixed = live(&item(r#"["http://zotero.org/users/475/items/SYNTH234"]"#)) + typed;
    std::fs::write(folder.path("mixed.docx"), docx(&mixed)).unwrap();
    assert_eq!(
        folder.format("mixed.docx", "final.docx", "apa"),
        FormatResult::Refused(FormatRefusal::LiveCitations)
    );
    assert!(!folder.path("final.docx").exists());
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

/// A replaced exhibit moves pages in Word and OpenDocument too: in typed
/// markers and in what Word or Writer keeps up to date, in the text and in
/// notes. The original stays, and a later refresh finds nothing to change.
#[test]
fn a_moved_page_is_corrected_in_a_word_or_opendocument_copy() {
    use ibis_engine::{
        DocumentProblem, Field, FieldCite, FieldSet, FieldsApp, FieldsRequest, FieldsResult, PagesRequest, PagesResult,
        UnresolvedReason,
    };
    let folder = Folder::new();
    let pdf = ibis_sources::pdf::invented::invented_pdf(
        &[
            "Invented cover.",
            "Inserted map.",
            "Inserted key.",
            "The tide turns at dawn by the wall.",
            "Lamps burn blue all night here.",
            "Gulls sleep under the old",
            "harbor bridge in spring.",
        ],
        Some(&[(0, Some("D"), "", 1)]),
    );
    std::fs::write(folder.path("atlas.pdf"), pdf).unwrap();
    let library = "@book{atlas2026, author = {Lee, Ada}, title = {An Invented Atlas}, year = {2026}, \
                   file = {Invented atlas:atlas.pdf:application/pdf}}\n";
    std::fs::write(folder.path("exhibits.bib"), library).unwrap();
    folder
        .engine
        .open_file_id(&folder.path("exhibits.bib"), &Cancellation::default())
        .unwrap();
    let fields = |app, style: &str, code: String, text: String, set| {
        let request = FieldsRequest {
            app,
            places: None,
            adopt_zotero: false,
            current_library: false,
            prefs: None,
            style: Some(style.into()),
            default_style: false,
            locale: None,
            fields: vec![Field {
                id: "one".into(),
                code,
                text,
                note: 0,
                endnote: false,
                fixed: false,
                held: false,
                set,
            }],
        };
        match folder
            .engine
            .document_fields(&request, &Cancellation::default())
            .unwrap()
        {
            FieldsResult::Refreshed(answer) => answer.edits,
            other => panic!("{other:?}"),
        }
    };
    let cite = |app, style: &str, page: &str| {
        let set = FieldSet::Citation(vec![FieldCite {
            item: ibis_engine::request::ItemSelector::Key("atlas2026".into()),
            record: None,
            locator: serde_json::from_value(serde_json::json!({"term": "page", "value": page})).unwrap(),
            prefix: String::new(),
            suffix: String::new(),
            suppress_author: false,
        }]);
        let edit = fields(app, style, String::new(), String::new(), Some(set)).remove(0);
        (edit.code, edit.text)
    };
    let escaped = |code: &str| code.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let word = |(code, shown): &(String, String)| {
        let code = escaped(code);
        // Word splits a long code, and what it shows, over several runs.
        let (start, end) = code.split_at(code.find("citationItems").unwrap());
        let (author, rest) = shown.split_at(4);
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{start}</w:instrText></w:r><w:r><w:instrText xml:space="preserve">{end}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{author}</w:t></w:r><w:r><w:t xml:space="preserve">{rest}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    };
    let mark = |(code, shown): &(String, String)| {
        let code = escaped(code);
        format!(
            r#"<text:reference-mark-start text:name="{code}"/><text:span text:style-name="T1">{shown}</text:span><text:reference-mark-end text:name="{code}"/>"#
        )
    };
    let (tide, lamps, gulls) = (
        "“The tide turns at dawn” ",
        "“Lamps burn blue all night” ",
        "“Gulls sleep under the old harbor bridge” ",
    );
    let text = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    for (app, name) in [(FieldsApp::Word, "docx"), (FieldsApp::Libreoffice, "odt")] {
        for style in ["apa", "ieee"] {
            let one = cite(app, style, "2");
            let range = cite(app, style, "4–5");
            let mut own = cite(app, style, "2");
            own.1 = own.1.replace("p. 2", "see p. 2");
            let document = folder.path(&format!("{style}.{name}"));
            let bytes = if name == "docx" {
                let body = format!(
                    r#"<w:p>{}{}{}</w:p><w:p>{}<w:r><w:footnoteReference w:id="2"/></w:r></w:p><w:p>{}{}</w:p><w:p>{}{}</w:p>"#,
                    text(tide),
                    word(&one),
                    text(&format!(
                        " &amp; {tide}[see @atlas2026, p. 2] and {lamps}[@atlas2026, p. 3]."
                    )),
                    text("A note"),
                    text(gulls),
                    word(&range),
                    text(tide),
                    word(&own),
                );
                let note = format!(
                    r#"<w:footnote w:id="2"><w:p>{}</w:p></w:footnote>"#,
                    text(&format!("{lamps}[@atlas2026, p. 3]"))
                );
                docx_with_notes(&body, &note)
            } else {
                odt(&format!(
                    r#"<text:p>{tide}{} &amp; {tide}[see @atlas2026, p. 2] and {lamps}[@atlas2026, p. 3].</text:p><text:p>A note<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>{lamps}[@atlas2026, p. 3]</text:p></text:note-body></text:note></text:p><text:p>{gulls}{}</text:p><text:p>{tide}{}</text:p>"#,
                    mark(&one),
                    mark(&range),
                    mark(&own)
                ))
            };
            std::fs::write(&document, &bytes).unwrap();
            let ask = |apply: Vec<String>, output: Option<PathBuf>| {
                let request = PagesRequest {
                    document: document.clone(),
                    apply,
                    output,
                };
                let answer = folder.engine.correct_pages(&request, &Cancellation::default());
                answer.unwrap().value
            };
            let PagesResult::Review(review) = ask(Vec::new(), None) else {
                panic!()
            };
            let moved: Vec<_> = (review.corrections.iter())
                .map(|page| (page.from.as_str(), page.to.as_str(), page.after.as_str()))
                .collect();
            let (first, last) = if style == "apa" {
                ("(Lee, 2026, p. 4)", "(Lee, 2026, pp. 6–7)")
            } else {
                ("[1, p. 4]", "[1, pp. 6–7]")
            };
            assert_eq!(
                moved,
                [
                    ("2", "4", first),
                    ("2", "4", "[see @atlas2026, p. 4]"),
                    ("3", "5", "[@atlas2026, p. 5]"),
                    ("4–5", "6–7", last),
                    ("3", "5", "[@atlas2026, p. 5]"),
                ],
                "{name} {style} {:?}",
                review.unresolved
            );
            // The words the person changed are theirs.
            let left: Vec<_> = review.unresolved.iter().map(|page| page.reason).collect();
            assert_eq!(left, [UnresolvedReason::Unwritable], "{name} {style}");

            // All but the third.
            let chosen: Vec<_> = [0, 1, 3, 4].map(|at: usize| review.corrections[at].id.clone()).into();
            let output = folder.path(&format!("{style}-pages.{name}"));
            let PagesResult::Written(copy) = ask(chosen, Some(output.clone())) else {
                panic!("{name} {style}")
            };
            assert_eq!((copy.applied.len(), copy.left), (4, 1));
            assert_eq!(std::fs::read(&document).unwrap(), bytes);
            let parts = |path: &Path| {
                let mut archive = ZipArchive::new(Cursor::new(std::fs::read(path).unwrap())).unwrap();
                (0..archive.len())
                    .map(|index| {
                        let mut part = String::new();
                        archive.by_index(index).unwrap().read_to_string(&mut part).unwrap();
                        part
                    })
                    .collect::<String>()
            };
            // Apart from the code's split, only the pages differ from what
            // citing those pages would have written.
            let fresh = |page: &str, old: &(String, String)| {
                let (code, shown) = cite(app, style, page);
                let same = |code: &str| {
                    let json = code[code.find('{').unwrap()..].to_owned();
                    let mut json = serde_json::Deserializer::from_str(&json)
                        .into_iter::<serde_json::Value>()
                        .next()
                        .unwrap()
                        .unwrap();
                    json.as_object_mut().unwrap().remove("citationID");
                    // Each answer names its own session.
                    json["ibisStyle"]["session"].take();
                    json
                };
                let new = parts(&output).replace("&quot;", "\"").replace("&amp;", "&");
                // Join what Word split.
                let new = new.replace("</w:instrText></w:r><w:r><w:instrText xml:space=\"preserve\">", "");
                let id = own_name(&old.0);
                let at = new.find(&id).unwrap();
                let start = new[..at].rfind("CSL_CITATION").unwrap();
                assert_eq!(same(&new[start..]), same(&code), "{name} {style}");
                let changed = &new[start..new[start..].find("<").unwrap() + start];
                let changed = changed.split("\"/>").next().unwrap();
                let whole = format!("{}{changed}", &old.0[..old.0.find("CSL_CITATION").unwrap()]);
                let edits = fields(app, style, whole, shown, None);
                assert!(edits.is_empty(), "{edits:?}");
            };
            fresh("4", &one);
            fresh("6–7", &range);
            let shown = text_of(&output).join("\n");
            assert!(shown.contains("[see @atlas2026, p. 4] and “Lamps burn blue all night” [@atlas2026, p. 3]."));
            assert!(shown.contains(&own.1), "{shown}");
        }
    }

    // A note's citation is for the quotation beside it in the note, else for
    // the one the note's number follows. In doubt Ibis says so.
    for kind in ["footnote", "endnote", "odt"] {
        let app = if kind == "odt" {
            FieldsApp::Libreoffice
        } else {
            FieldsApp::Word
        };
        let write = |name: &str, live: Option<&str>, note: &[(&str, &str)]| {
            let one = |page: &str| cite(app, "apa", page);
            // The text's quotation, with a citation of its own or not.
            let live = live.map(one);
            let bytes = if kind == "odt" {
                let note: String = note
                    .iter()
                    .map(|(words, page)| format!("{words}{}", mark(&one(page))))
                    .collect();
                odt(&format!(
                    r#"<text:p>{tide}{}<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>{note}</text:p></text:note-body></text:note></text:p>"#,
                    live.as_ref().map(mark).unwrap_or_default()
                ))
            } else {
                let note: String = (note.iter())
                    .map(|(words, page)| format!("{}{}", text(words), word(&one(page))))
                    .collect();
                docx_with_notes(
                    &format!(
                        r#"<w:p>{}{}<w:r><w:{kind}Reference w:id="2"/></w:r></w:p>"#,
                        text(tide),
                        live.as_ref().map(word).unwrap_or_default()
                    ),
                    &format!(r#"<w:{kind} w:id="2"><w:p>{note}</w:p></w:{kind}>"#),
                )
            };
            let document = folder.path(&format!("{name}-{kind}.{}", if kind == "odt" { "odt" } else { "docx" }));
            std::fs::write(&document, bytes).unwrap();
            document
        };
        let both = |document: PathBuf| {
            let request = PagesRequest {
                document: document.clone(),
                apply: Vec::new(),
                output: None,
            };
            let answer = folder.engine.correct_pages(&request, &Cancellation::default());
            let PagesResult::Review(review) = answer.unwrap().value else {
                panic!()
            };
            let request = ibis_engine::CheckRequest {
                document: Some(document),
                quotes: true,
                ..Default::default()
            };
            let answer = folder.engine.check_document(&request, &Cancellation::default());
            let ibis_engine::CheckResult::Checked(checked) = answer.unwrap().value else {
                panic!()
            };
            let findings: Vec<_> = (checked.read.findings.into_iter())
                .map(|finding| (finding.problem, finding.pages.join(" ")))
                .collect();
            let moved: Vec<_> = review
                .corrections
                .into_iter()
                .map(|page| (page.from, page.to))
                .collect();
            let left: Vec<_> = review.unresolved.iter().map(|page| page.reason).collect();
            (moved, left, findings)
        };
        let moved = |from: &str, to: &str| (from.to_owned(), to.to_owned());
        let elsewhere = |page: &str| (DocumentProblem::QuoteOnOtherPage, page.to_owned());
        let unclear = || (DocumentProblem::QuoteUnclear, String::new());

        let own = both(write("own", None, &[(lamps, "3")]));
        assert_eq!(own, (vec![moved("3", "5")], vec![], vec![elsewhere("5")]), "{kind}");
        // The page of the text's quotation is wrong for the note's.
        let wrong = both(write("wrong", None, &[(lamps, "4")]));
        assert_eq!(wrong, (vec![moved("4", "5")], vec![], vec![elsewhere("5")]), "{kind}");
        let right = both(write("right", None, &[(lamps, "5")]));
        assert_eq!(right, (vec![], vec![], vec![]), "{kind}");
        let plain = both(write("plain", None, &[("See ", "2")]));
        assert_eq!(plain, (vec![moved("2", "4")], vec![], vec![elsewhere("4")]), "{kind}");
        let same = both(write("same", Some("2"), &[(tide, "2")]));
        let twice = |one: (String, String)| vec![one.clone(), one];
        assert_eq!(same.0, twice(moved("2", "4")), "{kind}");
        assert_eq!(
            (same.1.len(), same.2),
            (0, vec![elsewhere("4"), elsewhere("4")]),
            "{kind}"
        );
        let apart = both(write("apart", None, &[("“Lamps burn blue all night”, as in ", "4")]));
        assert_eq!(
            apart,
            (vec![], vec![UnresolvedReason::QuotationUnclear], vec![unclear()]),
            "{kind}"
        );
        let second = both(write("second", None, &[("", "4"), ("; also ", "4")]));
        assert_eq!(
            second,
            (vec![], vec![UnresolvedReason::QuotationUnclear], vec![unclear()]),
            "{kind}"
        );
    }
}

/// The citation's own name, as its instruction writes it.
fn own_name(code: &str) -> String {
    let at = code.find("\"citationID\"").unwrap();
    code[at..].split_inclusive('"').take(4).collect()
}

//! The office reader and writer on their own, in the child. Every document and
//! reference is invented here.
use super::*;
use crate::document::DocumentReader;
use ibis_core::contract::DocumentEntry;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[path = "../../tests/support/office.rs"]
mod office_fixture;
use office_fixture::{WORD_NAMESPACE, archive, docx, odt};

fn run(text: &str) -> DisplayRun {
    DisplayRun {
        text: text.into(),
        ..DisplayRun::default()
    }
}

fn italic(text: &str) -> DisplayRun {
    DisplayRun {
        italic: true,
        ..run(text)
    }
}

fn read_paragraphs(bytes: &[u8]) -> Result<(Kind, Vec<Paragraph>), Refusal> {
    paragraphs(&mut archive::Archive::open(bytes)?)
}

fn body(bytes: &[u8]) -> Vec<String> {
    read_paragraphs(bytes)
        .unwrap()
        .1
        .into_iter()
        .filter(|paragraph| paragraph.part == Part::Body)
        .map(|paragraph| paragraph.text)
        .collect()
}

fn edits(citations: Vec<Edit>, at: Option<usize>, entries: Vec<DocumentEntry>) -> Edits {
    Edits {
        citations,
        bibliography: Bibliography {
            at,
            entries,
            hanging_indent: true,
            table: None,
        },
        marks: vec![],
    }
}

fn entry(text: &str) -> DocumentEntry {
    DocumentEntry {
        margin: vec![],
        content: vec![run("Vale, A. (2024). "), italic(text), run(".")],
    }
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    archive.by_name(name).unwrap().read_to_string(&mut text).unwrap();
    text
}

/// Resolve attributes as well as element names: an ordinary XML reader does
/// not reject unbound prefixes, including the `r:id` on a section's header.
fn assert_namespaces(xml: &str) {
    use quick_xml::events::Event;
    use quick_xml::name::ResolveResult;
    let mut reader = quick_xml::NsReader::from_str(xml);
    loop {
        let event = reader.read_event().unwrap();
        match event {
            Event::Start(element) | Event::Empty(element) => {
                assert!(
                    !matches!(
                        reader.resolver().resolve_element(element.name()).0,
                        ResolveResult::Unknown(_)
                    ),
                    "unbound element {:?}",
                    element.name()
                );
                for attribute in element.attributes() {
                    let attribute = attribute.unwrap();
                    assert!(
                        !matches!(
                            reader.resolver().resolve_attribute(attribute.key).0,
                            ResolveResult::Unknown(_)
                        ),
                        "unbound attribute {:?}",
                        attribute.key
                    );
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
}

#[test]
fn opendocument_generated_styles_declare_their_namespaces() {
    // Only the prefixes used by the original content are declared. Styles
    // can be absent, empty, or already populated without style:/fo: bindings.
    for automatic in [
        "",
        "<office:automatic-styles/>",
        "<office:automatic-styles></office:automatic-styles>",
    ] {
        let xml = format!(
            r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.3">{automatic}<office:body><office:text><text:p>[@vale2024]</text:p><text:p>[bibliography]</text:p></office:text></office:body></office:document-content>"#
        );
        assert_namespaces(&xml);
        let original = archive(&[
            ("mimetype", b"application/vnd.oasis.opendocument.text"),
            ("content.xml", xml.as_bytes()),
        ]);
        let written = write(&original, &[vec![italic("(Vale, 2024)")]], &[entry("Lanterns")], true).unwrap();
        assert_namespaces(&part(&written, "content.xml"));
        assert_eq!(body(&written), ["(Vale, 2024)", "Vale, A. (2024). Lanterns."]);
    }
}

#[test]
fn word_bibliography_properties_keep_inherited_namespace_bindings() {
    const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let seed = docx("");
    let types = part(&seed, "[Content_Types].xml").replace(
        "</Types>",
        r#"<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/></Types>"#,
    );
    let rels = part(&seed, "_rels/.rels");
    let document_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdHeader" Type="{RELATIONSHIPS}/header" Target="header1.xml"/></Relationships>"#
    );
    let header = format!(r#"<w:hdr {WORD_NAMESPACE}><w:p><w:r><w:t>Invented header.</w:t></w:r></w:p></w:hdr>"#);
    // Bindings on either discarded ancestor must reach the preserved section.
    // Equivalent escaped bindings must not rebind r:id to a different URI,
    // even when a usable binding already surrounds the replacement.
    for (root, paragraph, properties) in [
        (String::new(), format!(r#" xmlns:r="{RELATIONSHIPS}""#), String::new()),
        (String::new(), String::new(), format!(r#" xmlns:r="{RELATIONSHIPS}""#)),
        (
            format!(r#" xmlns:r="{RELATIONSHIPS}""#),
            String::new(),
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationship&#115;""#.into(),
        ),
        (
            String::new(),
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationship&#x73;""#.into(),
            String::new(),
        ),
    ] {
        let draft = docx(&format!(
            r#"<w:p><w:r><w:t>[@vale2024]</w:t></w:r></w:p><w:p{paragraph}><w:pPr{properties}><w:sectPr><w:headerReference w:type="default" r:id="rIdHeader"/></w:sectPr></w:pPr><w:r><w:t>[bibliography]</w:t></w:r></w:p><w:p><w:r><w:t>Next section.</w:t></w:r></w:p>"#
        ));
        let document = part(&draft, "word/document.xml").replacen("<w:document ", &format!("<w:document{root} "), 1);
        let original = archive(&[
            ("[Content_Types].xml", types.as_bytes()),
            ("_rels/.rels", rels.as_bytes()),
            ("word/document.xml", document.as_bytes()),
            ("word/_rels/document.xml.rels", document_rels.as_bytes()),
            ("word/header1.xml", header.as_bytes()),
        ]);
        assert_namespaces(&part(&original, "word/document.xml"));
        for entries in [vec![entry("Lanterns"), entry("Tides")], vec![]] {
            let written = write(&original, &[vec![run("(Vale, 2024)")]], &entries, true).unwrap();
            let xml = part(&written, "word/document.xml");
            assert_namespaces(&xml);
            let mut reader = quick_xml::NsReader::from_str(&xml);
            let mut headers = 0;
            let mut header_id = String::new();
            loop {
                match reader.read_event().unwrap() {
                    quick_xml::events::Event::Empty(element) if element.name().into_inner() == "w:headerReference" => {
                        headers += 1;
                        let id = element
                            .attributes()
                            .map(Result::unwrap)
                            .find(|attr| attr.key.into_inner() == "r:id")
                            .unwrap();
                        header_id = id
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .unwrap()
                            .into_owned();
                        assert_eq!(header_id, "rIdHeader");
                        assert_eq!(
                            reader.resolver().resolve_attribute(id.key).0,
                            quick_xml::name::ResolveResult::Bound(quick_xml::name::Namespace(RELATIONSHIPS))
                        );
                    }
                    quick_xml::events::Event::Eof => break,
                    _ => {}
                }
            }
            assert_eq!(headers, 1);
            // Follow the preserved relationship to the header part, rather
            // than merely checking that an r:id string survived.
            let relationships = part(&written, "word/_rels/document.xml.rels");
            assert_namespaces(&relationships);
            let mut reader = quick_xml::Reader::from_str(&relationships);
            let mut target = None;
            loop {
                match reader.read_event().unwrap() {
                    quick_xml::events::Event::Empty(element) if element.name().into_inner() == "Relationship" => {
                        let value = |name| {
                            element
                                .try_get_attribute(name)
                                .unwrap()
                                .unwrap()
                                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .unwrap()
                                .into_owned()
                        };
                        if value("Id") == header_id {
                            assert_eq!(value("Type"), format!("{RELATIONSHIPS}/header"));
                            target = Some(value("Target"));
                        }
                    }
                    quick_xml::events::Event::Eof => break,
                    _ => {}
                }
            }
            assert_eq!(part(&written, &format!("word/{}", target.unwrap())), header);
            assert_eq!(body(&written).last().unwrap(), "Next section.");
        }
    }
}

#[test]
fn the_office_child_refuses_invalid_xml_output_without_returning_a_copy() {
    let command = super::super::Command::WriteOffice {
        citations: vec![vec![run("(Vale, 2024)")]],
        entries: vec![entry("Lanterns")],
        hanging_indent: false,
    };
    for original in [
        docx(r#"<w:p r:id="unbound"><w:r><w:t>[@vale2024]</w:t></w:r></w:p>"#),
        odt(r#"<text:p xlink:href="unbound">[@vale2024]</text:p>"#),
        docx(r#"<w:p><w:r><w:t>[@vale2024]</w:t></w:r><unbound:element/></w:p>"#),
        docx(r#"<w:p w:rsidR="a" w:rsidR="b"><w:r><w:t>[@vale2024]</w:t></w:r></w:p>"#),
        docx(r#"<w:p extra="&undeclared;"><w:r><w:t>[@vale2024]</w:t></w:r></w:p>"#),
        // This source is valid: text: is scoped to its original paragraph.
        // A generated bibliography paragraph outside that scope is invalid.
        archive(&[
            ("mimetype", b"application/vnd.oasis.opendocument.text"),
            (
                "content.xml",
                br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"><office:body><office:text><text:p xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">[@vale2024]</text:p></office:text></office:body></office:document-content>"#,
            ),
        ]),
    ] {
        // Reading markers succeeds; validating the rewritten XML must fail.
        assert_eq!(scan(&original).unwrap().citations.len(), 1);
        let request = super::super::frame(&command, &original).unwrap();
        let mut answer = Vec::new();
        assert_eq!(super::super::child::serve(&request[..], &mut answer), 0);
        assert!(matches!(
            super::super::split(answer).unwrap(),
            (super::super::Answer::Refused(Refusal::Damaged), bytes) if bytes.is_empty()
        ));
    }
}

#[test]
fn office_scan_reads_aliased_namespaces_and_the_writer_refuses_them() {
    let source = docx(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t><w:t>[@vale</w:t></w:r>"#,
        r#"<w:r><w:t>2024]</w:t></w:r></w:p>"#,
    ));
    let types = part(&source, "[Content_Types].xml");
    let rels = part(&source, "_rels/.rels");
    let word = part(&source, "word/document.xml")
        .replace("xmlns:w=", "xmlns:word=")
        .replace("<w:", "<word:")
        .replace("</w:", "</word:")
        .replace(" w:", " word:");
    let word_archive = |xml: &str| {
        archive(&[
            ("[Content_Types].xml", types.as_bytes()),
            ("_rels/.rels", rels.as_bytes()),
            ("word/document.xml", xml.as_bytes()),
        ])
    };
    let strict = word.replace(
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "http://purl.oclc.org/ooxml/wordprocessingml/main",
    );
    let source = odt(r#"<text:p>See<text:s text:c="2"/>[@vale<text:span>2024]</text:span></text:p>"#);
    let manifest = part(&source, "META-INF/manifest.xml");
    let content = part(&source, "content.xml")
        .replace("xmlns:text=", "xmlns:t=")
        .replace("<text:", "<t:")
        .replace("</text:", "</t:")
        .replace(" text:", " t:");
    let opendocument = archive(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        ("META-INF/manifest.xml", manifest.as_bytes()),
        ("content.xml", content.as_bytes()),
    ]);

    for (document, column) in [(word_archive(&word), 5), (word_archive(&strict), 5), (opendocument, 6)] {
        let scanned = scan(&document).unwrap();
        assert_eq!(scanned.citations.len(), 1);
        let citation = &scanned.citations[0];
        assert_eq!(citation.place.paragraph, 1);
        assert_eq!(citation.place.column, column);
        assert_eq!(citation.cites[0].key, "vale2024");
        assert!(matches!(
            write(&document, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true),
            Err(Refusal::Unsupported)
        ));
    }
}

#[test]
fn a_word_marker_split_across_runs_becomes_one_citation_in_its_run_formatting() {
    // Word splits "[@vale2024, p. 12]" where formatting or editing changed.
    let original = docx(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>[@va</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">le2024, p. 12]</w:t></w:r><w:r><w:t xml:space="preserve"> now.</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>[bibliography]</w:t></w:r></w:p>"#,
    ));
    assert_eq!(body(&original), ["See [@vale2024, p. 12] now.", "[bibliography]"]);
    let written = write_edits(
        &original,
        &edits(
            vec![Edit {
                paragraph: 0,
                start: 4,
                end: 22,
                runs: vec![run("(Vale, 2024, p. 12)")],
            }],
            Some(1),
            vec![entry("Lanterns of the north")],
        ),
    )
    .unwrap();
    assert_eq!(
        body(&written),
        [
            "See (Vale, 2024, p. 12) now.",
            "Vale, A. (2024). Lanterns of the north."
        ]
    );
    let xml = part(&written, "word/document.xml");
    // The citation keeps the bold of the run it started in; the entry is italic where the style says.
    assert!(
        xml.contains(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">(Vale, 2024, p. 12)</w:t></w:r>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:rPr><w:i/><w:iCs/></w:rPr><w:t xml:space="preserve">Lanterns of the north</w:t>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<w:ind w:left="720" w:hanging="720"/>"#));
    // Everything else is the original's.
    assert_eq!(part(&written, "_rels/.rels"), part(&original, "_rels/.rels"));
}

#[test]
fn without_a_bibliography_paragraph_the_entries_end_the_word_body() {
    let original = docx(r#"<w:p><w:r><w:t>As [@fen2023] wrote.</w:t></w:r></w:p>"#);
    let written = write_edits(
        &original,
        &edits(
            vec![Edit {
                paragraph: 0,
                start: 3,
                end: 13,
                runs: vec![run("[1]")],
            }],
            None,
            vec![DocumentEntry {
                margin: vec![run("[1]")],
                content: vec![run("A. Fen, Clouds, 2023.")],
            }],
        ),
    )
    .unwrap();
    assert_eq!(body(&written), ["As [1] wrote.", "[1]\tA. Fen, Clouds, 2023."]);
    let xml = part(&written, "word/document.xml");
    assert!(xml.find("A. Fen") < xml.find("<w:sectPr>"), "{xml}");
}

#[test]
fn an_opendocument_marker_across_spans_keeps_the_span_it_starts_in() {
    let original = odt(concat!(
        r#"<text:p>See <text:span text:style-name="T1">[@vale</text:span>2024; @fen2023]<text:s text:c="2"/>now.</text:p>"#,
        r#"<text:p text:style-name="Standard">[bibliography]</text:p>"#,
    ));
    assert_eq!(body(&original), ["See [@vale2024; @fen2023]  now.", "[bibliography]"]);
    let written = write_edits(
        &original,
        &edits(
            vec![Edit {
                paragraph: 0,
                start: 4,
                end: 25,
                runs: vec![run("(Fen, 2023; "), italic("Vale"), run(", 2024)")],
            }],
            Some(1),
            vec![entry("Lanterns")],
        ),
    )
    .unwrap();
    assert_eq!(
        body(&written),
        ["See (Fen, 2023; Vale, 2024)  now.", "Vale, A. (2024). Lanterns."]
    );
    let xml = part(&written, "content.xml");
    assert!(
        xml.contains(r#"<text:span text:style-name="T1">(Fen, 2023; <text:span text:style-name="IbisFormatI">Vale</text:span>, 2024)</text:span>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"style:parent-style-name="Standard""#), "{xml}");
    assert_eq!(part(&written, "mimetype"), "application/vnd.oasis.opendocument.text");
}

#[test]
fn hostile_archives_are_refused_before_their_xml_is_read() {
    // A part that inflates past its bound.
    let bomb = archive(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        ("content.xml", &vec![b' '; 64 * 1024 * 1024 + 1]),
    ]);
    assert!(bomb.len() < 1024 * 1024);
    assert_eq!(read_paragraphs(&bomb), Err(Refusal::TooLarge));
    for name in ["../escape.xml", "/absolute.xml", "word\\back.xml"] {
        let mut entries = vec![("word/document.xml", b"<w:document/>".as_slice())];
        entries.push((name, b"x"));
        assert_eq!(read_paragraphs(&archive(&entries)), Err(Refusal::Unsafe), "{name}");
    }
    let entity = archive(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        (
            "content.xml",
            br#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY e SYSTEM "file:///etc/hosts">]><office:document-content><office:body><office:text><text:p>&e;</text:p></office:text></office:body></office:document-content>"#,
        ),
    ]);
    assert_eq!(read_paragraphs(&entity), Err(Refusal::Unsafe));
    assert_eq!(read_paragraphs(b"not a zip"), Err(Refusal::Unsupported));
    let deep = format!("{}{}", "<text:span>".repeat(300), "</text:span>".repeat(300));
    assert_eq!(
        read_paragraphs(&odt(&format!("<text:p>{deep}</text:p>"))),
        Err(Refusal::TooLarge)
    );
}

#[test]
fn replacements_that_do_not_fit_the_text_are_refused() {
    let original = docx(r#"<w:p><w:r><w:t>[@a]</w:t></w:r></w:p>"#);
    for (start, end) in [(0, 9), (2, 1), (0, 0)] {
        let edit = Edit {
            paragraph: 0,
            start,
            end,
            runs: vec![run("x")],
        };
        assert_eq!(
            write_edits(&original, &edits(vec![edit], None, vec![])),
            Err(Refusal::Mismatch)
        );
    }
    // `at` must name a body paragraph that reads `[bibliography]`.
    assert_eq!(
        write_edits(&original, &edits(vec![], Some(0), vec![])),
        Err(Refusal::Mismatch)
    );
}

#[test]
fn the_office_child_bounds_one_paragraph_references_and_diagnostics() {
    let limit = super::super::MAX_CITATIONS;
    // The same counts bound a note, where no citation looks back for its quotation.
    let note = |text: String| format!("<text:note-body><text:p>{text}</text:p></text:note-body>");
    let at_limit = odt(&note("[@a]".repeat(limit)));
    assert_eq!(scan(&at_limit).unwrap().left.len(), limit);
    for body in [
        note("[@a]".repeat(limit + 1)),
        note("[@a; @b]".repeat(limit / 2 + 1)),
        format!("<text:p>{}</text:p>", "[@a @b]".repeat(limit + 1)),
    ] {
        assert!(matches!(scan(&odt(&body)), Err(Refusal::TooLarge)));
    }
}

#[test]
fn opendocument_cdata_counts_as_text_and_can_hold_part_of_a_marker() {
    let original = odt(concat!(
        "<text:p><![CDATA[KEEP<&]]>[bibliography]</text:p>",
        "<text:p><![CDATA[É [@va]]><![CDATA[le2024]]]>&#x20;now.</text:p>",
    ));
    let scanned = scan(&original).unwrap();
    assert!(!scanned.placed, "CDATA before the placeholder is ordinary text");
    assert_eq!(scanned.citations.len(), 1);
    assert_eq!(scanned.citations[0].place.column, 3);
    let written = write(&original, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true).unwrap();
    assert_eq!(
        body(&written),
        [
            "KEEP<&[bibliography]",
            "É (Vale, 2024) now.",
            "Vale, A. (2024). Lanterns."
        ]
    );
    assert!(part(&written, "content.xml").contains("<![CDATA[KEEP<&]]>"));
}

#[test]
fn replacing_a_word_bibliography_keeps_its_section_break_once_after_the_entries() {
    let section = r#"<w:sectPr xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:headerReference w:type="default" r:id="rId2"/><w:type w:val="nextPage"/><w:pgSz w:w="15840" w:h="12240"/></w:sectPr>"#;
    let original = docx(&format!(
        r#"<w:p><w:r><w:t>[@vale2024]</w:t></w:r></w:p><w:p><w:pPr><w:keepNext/>{section}</w:pPr><w:r><w:t>[bibliography]</w:t></w:r></w:p><w:p><w:r><w:t>Next section.</w:t></w:r></w:p>"#
    ));
    for entries in [vec![entry("Lanterns"), entry("Tides")], vec![]] {
        let written = write(&original, &[vec![run("(Vale, 2024)")]], &entries, true).unwrap();
        let xml = part(&written, "word/document.xml");
        assert_eq!(xml.matches(section).count(), 1, "{xml}");
        let paragraphs: Vec<_> = xml.split("</w:p>").collect();
        let last = entries.len().max(1);
        assert!(paragraphs[last].contains(section), "{xml}");
        assert!(paragraphs[last + 1].contains("Next section."), "{xml}");
    }
}

#[test]
fn word_bibliography_keeps_the_style_where_the_marker_starts() {
    let original = docx(concat!(
        "<w:p><w:r><w:t>[@vale2024]</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>[bibli</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>ography]</w:t></w:r></w:p>",
    ));
    let written = write(&original, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true).unwrap();
    assert_eq!(body(&written)[1], "Vale, A. (2024). Lanterns.");
    assert!(!part(&written, "word/document.xml").contains("<w:b/>"));
}

#[test]
fn word_bibliography_never_discards_other_content_anchored_to_the_marker() {
    for anchored in [
        r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#,
        r#"<w:r><w:drawing/></w:r>"#,
        r#"<w:r><w:rPr><w:vanish/></w:rPr><w:t>Private note</w:t></w:r>"#,
        r#"<w:bookmarkStart w:id="3" w:name="sources"/><w:bookmarkEnd w:id="3"/>"#,
    ] {
        let original = docx(&format!(
            "<w:p><w:r><w:t>[@vale2024]</w:t></w:r></w:p><w:p><w:r><w:t>[bibliography]</w:t></w:r>{anchored}</w:p>"
        ));
        assert_eq!(
            write(&original, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true),
            Err(Refusal::Unsupported),
            "{anchored}"
        );
    }
}

#[test]
fn hidden_word_runs_neither_add_citations_nor_change_visible_marker_offsets() {
    for vanish in [
        "<w:vanish/>",
        "<w:vanish w:val=\"true\"></w:vanish>",
        "<w:vanish w:val=\"1\"/>",
    ] {
        let original = docx(&format!(
            r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:rPr>{vanish}</w:rPr><w:t>[@hidden]</w:t></w:r><w:r><w:t>[@vale2024]</w:t></w:r></w:p>"#
        ));
        let scanned = scan(&original).unwrap();
        assert_eq!(scanned.citations.len(), 1, "{vanish}");
        assert_eq!(scanned.citations[0].cites[0].key, "vale2024");
        assert_eq!(scanned.citations[0].place.column, 5);
        let written = write(&original, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true).unwrap();
        assert_eq!(body(&written)[0], "See (Vale, 2024)");
        assert!(part(&written, "word/document.xml").contains("<w:t>[@hidden]</w:t>"));
    }
    for value in ["false", "0", "off"] {
        let original = docx(&format!(
            r#"<w:p><w:r><w:rPr><w:vanish w:val="{value}"/></w:rPr><w:t>[@vale2024]</w:t></w:r></w:p>"#
        ));
        assert_eq!(scan(&original).unwrap().citations.len(), 1, "{value}");
    }
}

#[test]
fn a_text_box_in_a_header_is_not_the_works_own_text() {
    let seed = docx("");
    let header = format!(
        r#"<w:hdr {WORD_NAMESPACE}><w:p><w:r><w:txbxContent><w:p><w:r><w:t>[@banner]</w:t></w:r></w:p></w:txbxContent></w:r></w:p></w:hdr>"#
    );
    let scanned = scan(&archive(&[
        ("[Content_Types].xml", part(&seed, "[Content_Types].xml").as_bytes()),
        ("word/document.xml", part(&seed, "word/document.xml").as_bytes()),
        ("word/header1.xml", header.as_bytes()),
    ]))
    .unwrap();
    assert_eq!(scanned.left.len(), 1);
    assert!(scanned.aside.citations.is_empty());
}

#[test]
fn moved_word_text_and_fallback_text_boxes_are_not_counted() {
    let original = docx(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>"#,
        r#"<w:moveFrom w:id="1" w:author="Ada"><w:r><w:t>[@moved]</w:t></w:r></w:moveFrom>"#,
        r#"<w:r><w:t>[@vale2024]</w:t></w:r>"#,
        r#"<w:r><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
        r#"<mc:Choice Requires="wps"><w:txbxContent><w:p><w:r><w:t>[@box]</w:t></w:r></w:p></w:txbxContent></mc:Choice>"#,
        r#"<mc:Fallback><w:txbxContent><w:p><w:r><w:t>[@box]</w:t></w:r></w:p></w:txbxContent></mc:Fallback>"#,
        r#"</mc:AlternateContent></w:r></w:p>"#,
    ));
    let scanned = scan(&original).unwrap();
    assert_eq!(scanned.citations.len(), 1);
    assert_eq!(scanned.citations[0].cites[0].key, "vale2024");
    assert_eq!(scanned.citations[0].place.column, 5);
    assert_eq!(scanned.left.len(), 1, "{:?}", scanned.left);
    assert_eq!(scanned.left[0].text, "[@box]");
    // A check reads the box; formatting leaves it.
    assert_eq!(scanned.aside.citations.len(), 1);
    assert_eq!(scanned.aside.citations[0].cites[0].key, "box");
    let written = write(&original, &[vec![run("(Vale, 2024)")]], &[entry("Lanterns")], true).unwrap();
    assert_eq!(body(&written)[0], "See (Vale, 2024)");
    assert!(part(&written, "word/document.xml").contains("<w:t>[@moved]</w:t>"));
}

#[test]
fn online_links_read_visible_dois_and_hyperlink_targets_locally() {
    let body = r#"<text:p>10.5555/invented <text:a xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="https://example.invalid/lamp?a=1&amp;b=2">a lamp</text:a></text:p>"#;
    let reader = DocumentReader::in_process();
    let odt = odt(body);
    let offline = reader.scan_office(&odt, &|| false).unwrap();
    assert!(offline.links.is_empty());
    let online = reader.scan_office_links(&odt, &|| false).unwrap();
    assert!(online.links.dois.contains("10.5555/invented"));
    assert!(online.links.urls.contains("https://example.invalid/lamp?a=1&b=2"));

    let word = docx(
        r#"<w:p><w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId2"><w:r><w:t>a lantern</w:t></w:r></w:hyperlink></w:p>"#,
    );
    let relationships = br#"<Relationships><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" TargetMode="External" Target="https://example.invalid/linked"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" TargetMode="External" Target="https://example.invalid/unused"/></Relationships>"#;
    let mut archive = ZipWriter::new_append(Cursor::new(word)).unwrap();
    archive
        .start_file("word/_rels/document.xml.rels", SimpleFileOptions::default())
        .unwrap();
    archive.write_all(relationships).unwrap();
    let word = archive.finish().unwrap().into_inner();
    let online = reader.scan_office_links(&word, &|| false).unwrap();
    assert_eq!(
        online.links.urls.into_iter().collect::<Vec<_>>(),
        ["https://example.invalid/linked"]
    );
}

#[test]
fn word_table_of_authorities_fields_follow_each_cited_authority() {
    // An invented brief: the case name is italic and split across runs.
    let original = docx(concat!(
        r#"<w:p><w:r><w:t>[table of authorities]</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Vale v. Fen</w:t></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">, 12 F.3d 340 (2d Cir. 1994). Id. at 341.</w:t></w:r></w:p>"#,
    ));
    let text = text(&original).unwrap();
    assert!(!text.marked);
    let cited = &text.paragraphs[1];
    assert_eq!(cited.text, "See Vale v. Fen, 12 F.3d 340 (2d Cir. 1994). Id. at 341.");
    let full = "Vale v. Fen, 12 F.3d 340 (2d Cir. 1994)";
    let mark = |at, first| AuthorityMark {
        paragraph: cited.index,
        at,
        text: full.into(),
        category: 1,
        first,
    };
    let written = mark_authorities(&original, &[mark(44, true), mark(48, false)], &[1]).unwrap();
    // The visible words do not change; the fields are hidden.
    let reread = super::text(&written).unwrap();
    assert!(reread.marked);
    assert_eq!(reread.paragraphs[1].text, cited.text);
    let xml = part(&written, "word/document.xml");
    assert!(
        xml.contains(r#"<w:instrText xml:space="preserve"> TA \l "Vale v. Fen, 12 F.3d 340 (2d Cir. 1994)" \s "Vale v. Fen, 12 F.3d 340 (2d Cir. 1994)" \c 1 </w:instrText>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"> TA \s "Vale v. Fen, 12 F.3d 340 (2d Cir. 1994)" <"#),
        "{xml}"
    );
    assert!(xml.contains(r#"> TOA \h \c "1" \p <"#), "{xml}");
    assert!(!xml.contains("[table of authorities]"), "{xml}");
    // The first mark sits after "(2d Cir. 1994)", the second after "Id.".
    assert!(xml.find("1994)") < xml.find(r#"\c 1"#), "{xml}");
    assert!(xml.find(r#"\c 1"#) < xml.find(" at 341."), "{xml}");
    // A brief already marked is not marked twice; nor is an OpenDocument one.
    assert_eq!(
        mark_authorities(&written, &[mark(44, true)], &[]),
        Err(Refusal::Mismatch)
    );
    assert_eq!(
        mark_authorities(&odt("<text:p>Vale v. Fen</text:p>"), &[mark(4, true)], &[]),
        Err(Refusal::Unsupported)
    );
    // A mark beyond its paragraph or out of order is refused.
    assert_eq!(
        mark_authorities(&original, &[mark(400, true)], &[]),
        Err(Refusal::Mismatch)
    );
    assert_eq!(
        mark_authorities(&original, &[mark(48, true), mark(44, false)], &[]),
        Err(Refusal::Mismatch)
    );
}

/// A style that prints no page may still print its number elsewhere.
#[test]
fn a_number_that_is_not_the_page_is_left_alone() {
    let plan = |shown: &str, title: &str, plain: &str, froze: bool| {
        let code = serde_json::json!({
            "citationItems": [{
                "uris": ["urn:invented"],
                "locator": "12",
                "label": "page",
                "itemData": {"title": title},
            }],
            "properties": {"plainCitation": plain, "dontUpdate": froze},
        });
        let code = xml::escape(&code.to_string()).into_owned();
        let body = format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>ADDIN ZOTERO_ITEM CSL_CITATION {code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{shown}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        );
        let change = crate::document::PageChange {
            citation: crate::document::OfficeCitation::Live(0),
            first: "14".into(),
            last: None,
        };
        let bytes = docx(&body);
        pages::review(&bytes, &[change])
            .unwrap()
            .remove(0)
            .map(|page| page.after)
    };
    let ordinary = plan("(Vale, p. 12)", "Lamps", "(Vale, p. 12)", false);
    assert_eq!(ordinary.as_deref(), Some("(Vale, p. 14)"));
    assert_eq!(plan("[12]", "Lamps", "[12]", false), None);
    assert_eq!(plan("Vale, Lamp 12", "Lamp 12", "Vale, Lamp 12", false), None);
    assert_eq!(plan("(12, Vale)", "Lamps", "(12, Vale)", false), None);
    assert_eq!(plan("(Vale at 12)", "Lamps", "(Vale, p. 12)", false), None);
    assert_eq!(plan("(Vale, p. 12)", "Lamps", "(Vale, p. 12)", true), None);
}

#[test]
fn plain_text_keeps_notes_and_text_boxes_beside_the_body() {
    let note = r#"<text:p>Body<text:note text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>In a note.</text:p></text:note-body></text:note> goes on.</text:p>"#;
    let found = super::text(&odt(note)).unwrap();
    assert_eq!(found.paragraphs.len(), 1);
    assert!(!found.paragraphs[0].text.contains("In a note"));
    assert_eq!(found.aside, ["In a note."]);
}

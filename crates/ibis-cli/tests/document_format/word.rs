use super::{Folder, LIBRARY, archive, docx};
use serde_json::{Value, json};
use std::io::{Cursor, Read};
use std::process::{Command, Output};
use zip::ZipArchive;

const PROSE: &str = r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">The invented voyage </w:t></w:r>"#;
const ZOTERO: &str = concat!(
    r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
    r#"<w:r><w:instrText xml:space="preserve"> ADDIN ZOTERO_ITEM CSL_CITATION {"citationID":"foreign-fixture"} </w:instrText></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
    r#"<w:r><w:t>(Fable, 2019)</w:t></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
);

fn citation(id: &str, number: i32) -> String {
    format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="{number}"/><w:tag w:val="ibis:cite:{id}"/></w:sdtPr><w:sdtContent><w:r><w:t>Citation</w:t></w:r></w:sdtContent></w:sdt>"#
    )
}

fn docx_xml(doc: &[u8]) -> String {
    part(doc, "word/document.xml")
}

fn part(doc: &[u8], name: &str) -> String {
    let mut zip = ZipArchive::new(Cursor::new(doc)).unwrap();
    let mut xml = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml
}

fn with_document_xml(doc: &[u8], xml: &str) -> Vec<u8> {
    let mut zip = ZipArchive::new(Cursor::new(doc)).unwrap();
    let mut parts = vec![];
    for index in 0..zip.len() {
        let mut file = zip.by_index(index).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut content = Vec::new();
        if name == "word/document.xml" {
            content.extend_from_slice(xml.as_bytes());
        } else {
            file.read_to_end(&mut content).unwrap();
        }
        parts.push((name, content));
    }
    let parts: Vec<_> = parts
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    archive(&parts)
}

fn tagged<'a>(xml: &'a str, tag: &str) -> &'a str {
    let tag = format!(r#"w:val="{tag}""#);
    let (from_start, rest) = xml.split_once(&tag).unwrap();
    let (_, before) = from_start.rsplit_once("<w:sdt>").unwrap();
    let (inside, _) = rest.split_once("</w:sdt>").unwrap();
    let start = from_start.len() - before.len() - "<w:sdt>".len();
    let end = from_start.len() + tag.len() + inside.len() + "</w:sdt>".len();
    &xml[start..end]
}

fn run(folder: &Folder, input: &str, output: &str, edit: Value) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ibis"))
        .env("IBIS_CONFIG_DIR", folder.path("config"))
        .arg("__word")
        .arg(folder.path(input))
        .arg(folder.path(output))
        .arg(edit.to_string())
        .arg("--file")
        .arg(folder.path("refs.bib"))
        .output()
        .unwrap()
}

fn report(output: Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn editable_word_copy_keeps_occurrence_identity_and_only_one_bibliography() {
    let folder = Folder::new();
    std::fs::write(folder.path("refs.bib"), LIBRARY).unwrap();
    let body = format!(
        r#"<w:p>{PROSE}{}<w:r><w:t xml:space="preserve">, then </w:t></w:r>{}{ZOTERO}</w:p><w:sdt><w:sdtPr><w:id w:val="3"/><w:tag w:val="ibis:bibliography"/></w:sdtPr><w:sdtContent><w:p/></w:sdtContent></w:sdt>"#,
        citation("first", 1),
        citation("second", 2),
    );
    let draft = docx(&body);
    std::fs::write(folder.path("draft.docx"), &draft).unwrap();
    let initialized = report(run(
        &folder,
        "draft.docx",
        "started.docx",
        json!({
            "action":"start","style":"apa","citations":{
                "first":{"item":{"by":"key","value":"vale2024"},"locator":{"term":"page","value":"12"}},
                "second":{"item":{"by":"key","value":"vale2024"},"locator":{"term":"page","value":"29"}}
            }
        }),
    ));
    assert_eq!(
        initialized["citations"],
        json!([
            ["first", {"term":"page","value":"12"}],
            ["second", {"term":"page","value":"29"}]
        ])
    );
    assert_eq!(initialized["references"], 1);
    let before = std::fs::read(folder.path("started.docx")).unwrap();
    let before_xml = docx_xml(&before);
    assert!(tagged(&before_xml, "ibis:cite:first").contains("(Vale, 2024, p. 12)"));
    assert!(tagged(&before_xml, "ibis:cite:second").contains("(Vale, 2024, p. 29)"));
    assert!(tagged(&before_xml, "ibis:bibliography").contains("Lanterns of the North"));

    let edited = report(run(
        &folder,
        "started.docx",
        "edited.docx",
        json!({
            "action":"edit","occurrence":"first",
            "item":{"by":"key","value":"fen2023"},"locator":{"term":"page","value":"7"}
        }),
    ));
    assert_eq!(edited["changed_occurrences"], json!(["first"]));
    assert_eq!(edited["references"], 2);
    assert_eq!(
        edited["citations"],
        json!([["first", {"term":"page","value":"7"}], ["second", {"term":"page","value":"29"}]])
    );
    let after = std::fs::read(folder.path("edited.docx")).unwrap();
    let after_xml = docx_xml(&after);
    assert!(tagged(&after_xml, "ibis:cite:first").contains("(Fen, 2023, p. 7)"));
    assert_eq!(
        tagged(&after_xml, "ibis:cite:second"),
        tagged(&before_xml, "ibis:cite:second")
    );
    let bibliography = tagged(&after_xml, "ibis:bibliography");
    assert_eq!(after_xml.matches(r#"w:val="ibis:bibliography""#).count(), 1);
    assert_eq!(bibliography.matches("Lanterns of the North").count(), 1);
    assert_eq!(bibliography.matches("Clouds over invented hills").count(), 1);
    for unowned in [PROSE, ZOTERO] {
        assert!(before_xml.contains(unowned));
        assert!(after_xml.contains(unowned));
    }
    for (name, expected) in [("draft.docx", &draft), ("started.docx", &before)] {
        assert_eq!(&std::fs::read(folder.path(name)).unwrap(), expected);
    }

    let copied = tagged(&after_xml, "ibis:cite:second").replace(r#"w:val="2""#, r#"w:val="4""#);
    let copied_xml = after_xml.replacen("</w:p>", &format!("{copied}</w:p>"), 1);
    let changed_xml = after_xml.replacen("(Vale, 2024, p. 29)", "(Vale, 2024, p. 99)", 1);
    let mapped_xml = after_xml.replacen(r#"<w:tag w:val="ibis:cite:second"/>"#,
        r#"<w:tag w:val="ibis:cite:second"/><w:dataBinding w:xpath="/x" w:storeItemID="{12345678-1234-1234-1234-123456789012}"/>"#, 1);
    let second = tagged(&after_xml, "ibis:cite:second");
    let overlapped = after_xml.replacen(
        second,
        &format!(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>{second}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#),
        1,
    );
    let tabbed = after_xml.replacen(
        second,
        &second.replacen("(Vale, 2024, p. 29)", "(Vale, 2024, p. 29)</w:t><w:tab/><w:t>", 1),
        1,
    );
    for (xml, reason) in [
        (copied_xml, "ambiguous-control"),
        (changed_xml, "changed-control"),
        (mapped_xml, "ambiguous-control"),
        (overlapped, "ambiguous-control"),
        (tabbed, "changed-control"),
    ] {
        let input = with_document_xml(&after, &xml);
        std::fs::write(folder.path("unsafe.docx"), &input).unwrap();
        let error = run(&folder, "unsafe.docx", "refused.docx", json!({"action":"refresh"}));
        assert!(!error.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&error.stderr).unwrap(),
            json!({"reason":reason})
        );
        assert!(!folder.path("refused.docx").exists());
        assert_eq!(std::fs::read(folder.path("unsafe.docx")).unwrap(), input);
    }

    #[cfg(unix)]
    {
        std::fs::create_dir(folder.path("actual")).unwrap();
        std::os::unix::fs::symlink(folder.path("actual"), folder.path("alias")).unwrap();
        let error = run(
            &folder,
            "edited.docx",
            "alias/escaped.docx",
            json!({"action":"refresh"}),
        );
        assert!(!error.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&error.stderr).unwrap(),
            json!({"reason":"output-unwritable"})
        );
        assert!(!folder.path("actual/escaped.docx").exists());
    }
}

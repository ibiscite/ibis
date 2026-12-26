//! The extractor as the engine runs it: `ibis __extract-pdf` on invented PDFs.

use ibis_engine::test_support::{has_pdfium, scratch};
use ibis_sources::pdf::{
    PdfDocument, PdfReader, Refusal,
    invented::{invented_pdf, invented_scan},
};
use lopdf::{
    Document, Object, dictionary,
    encryption::{EncryptionState, EncryptionVersion, Permissions},
};
use std::sync::Arc;

fn read(bytes: &[u8], labels_only: bool) -> Result<PdfDocument, Refusal> {
    let root = scratch().unwrap();
    let file = root.path().join("invented.pdf");
    std::fs::write(&file, bytes).unwrap();
    PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()).read(&file, labels_only, Arc::new(|| false))
}

fn text(bytes: &[u8]) -> Vec<String> {
    read(bytes, false).unwrap().text.unwrap()
}

fn saved(mut document: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn pages_keep_their_own_text_in_order() {
    if !has_pdfium() {
        return;
    }
    let pages = ["Invented first page.", "Invented second page\nholds a brass lantern."];
    let pdf = invented_pdf(&pages, None);
    let read_text = read(&pdf, false).unwrap();
    assert_eq!(read_text.text.unwrap(), pages);
    // No label tree: no labels, never the file's own page numbers.
    assert_eq!(read_text.labels, None);
    let labels = read(&pdf, true).unwrap();
    assert_eq!((labels.pages, labels.labels, labels.text), (2, None, None));
}

#[test]
fn a_turned_page_outside_the_usual_corner_keeps_all_its_text() {
    if !has_pdfium() {
        return;
    }
    let words = ["Invented tides", "fill the whole wide page"];
    for turn in [0, 90, 180, 270] {
        let mut document = Document::load_mem(&invented_pdf(&[&words.join("\n")], None)).unwrap();
        let page = document.get_pages()[&1];
        let page = document.get_dictionary_mut(page).unwrap();
        page.set("Rotate", turn);
        page.set("CropBox", vec![50.into(), 60.into(), 612.into(), 792.into()]);
        // PDFium may read lines that show sideways from the last to the first.
        let text = text(&saved(document));
        let mut lines = text[0].lines().collect::<Vec<_>>();
        lines.sort_unstable();
        assert_eq!(lines, words, "turned by {turn}");
    }
}

#[test]
fn page_labels_follow_the_label_tree_until_a_printed_number_differs() {
    if !has_pdfium() {
        return;
    }
    let tree = [(0, None, "Cover", 1), (1, Some("r"), "", 1), (3, Some("D"), "", 1)];
    let mut pages = ["Cover", "Preface", "Preface\nii", "Tides\n1", "Tides\n2"];
    let labels = |pages: &[&str]| read(&invented_pdf(pages, Some(&tree)), true).unwrap().labels;
    let expected = ["Cover", "i", "ii", "1", "2"].map(|label| Some(label.to_owned()));
    assert_eq!(labels(&pages).unwrap(), expected);
    pages[4] = "Tides\n12";
    assert_eq!(labels(&pages), None);
}

#[test]
fn a_form_drawn_on_the_page_is_read_with_it() {
    if !has_pdfium() {
        return;
    }
    let mut document = Document::load_mem(&invented_pdf(&["Invented tides"], None)).unwrap();
    let page = document.get_pages()[&1];
    let font = document.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let form = document.add_object(lopdf::Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Form",
            "BBox"=>vec![0.into(), 0.into(), 300.into(), 50.into()],
            "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>font}},
        },
        b"BT /F 12 Tf 10 20 Td (A form holds a sounding) Tj ET".to_vec(),
    ));
    let drawing = document.add_object(lopdf::Stream::new(
        dictionary! {},
        b"q 1 0 0 1 60 560 cm /Panel Do Q".to_vec(),
    ));
    let page = document.get_dictionary_mut(page).unwrap();
    page.set("Contents", drawing);
    page.set("Resources", dictionary! {"XObject"=>dictionary!{"Panel"=>form}});
    assert_eq!(text(&saved(document)), ["A form holds a sounding"]);
}

#[test]
fn a_pdf_that_cannot_be_read_says_why() {
    let refused = |bytes: &[u8]| read(bytes, false).err();
    assert_eq!(refused(b"Invented notes, not a PDF."), Some(Refusal::NotPdf));
    if !has_pdfium() {
        return;
    }
    assert_eq!(refused(b"%PDF-1.7\n%%EOF\n"), Some(Refusal::Damaged));
    assert_eq!(refused(&invented_scan()), Some(Refusal::NoText));
    assert_eq!(read(&invented_scan(), true).unwrap().pages, 1);
    let protect = |user_password: &str| {
        let mut document = Document::load_mem(&invented_pdf(&["Invented lantern."], None)).unwrap();
        let id = Object::string_literal("invented-id");
        document.trailer.set("ID", vec![id.clone(), id]);
        let state = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &document,
            owner_password: "invented-owner",
            user_password,
            key_length: 128,
            permissions: Permissions::all(),
        })
        .unwrap();
        document.encrypt(&state).unwrap();
        saved(document)
    };
    assert_eq!(refused(&protect("invented-user")), Some(Refusal::Locked));
    // An owner's password only limits printing and copying.
    assert_eq!(text(&protect("")), ["Invented lantern."]);
}

#[test]
fn search_finds_a_word_divided_across_pdf_lines() {
    use ibis_engine::{Cancellation, Engine, UnreadReason};
    use std::time::{Duration, Instant};

    if !has_pdfium() {
        return;
    }
    let root = scratch().unwrap();
    let bib = root.path().join("coast.bib");
    std::fs::write(&bib, "@book{coast,title={Coast},file={coast.pdf}}").unwrap();
    std::fs::write(
        root.path().join("coast.pdf"),
        invented_pdf(&["A light-\nhouse on the shore."], None),
    )
    .unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()));
    let cancel = Cancellation::default();
    engine.open_file_id(&bib, &cancel).unwrap();
    let request = serde_json::from_value(serde_json::json!({"query":"lighthouse"})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let result = engine.search(&request, &cancel).unwrap();
        if result.unread.is_empty() {
            assert_eq!(result.hits.len(), 1);
            break;
        }
        assert_eq!(result.unread[0].reason, UnreadReason::StillReading);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

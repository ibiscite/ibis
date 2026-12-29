//! The extractor as the engine runs it: `ibis __extract-pdf` on invented PDFs.

use ibis_engine::test_support::{has_pdfium, scratch};
use ibis_sources::pdf::{PdfDocument, PdfReader, Refusal, invented::invented_pdf};
use std::sync::Arc;

fn read(bytes: &[u8], labels_only: bool) -> Result<PdfDocument, Refusal> {
    let root = scratch().unwrap();
    let file = root.path().join("invented.pdf");
    std::fs::write(&file, bytes).unwrap();
    PdfReader::new(env!("CARGO_BIN_EXE_ibis").into()).read(&file, labels_only, Arc::new(|| false))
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

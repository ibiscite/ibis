mod binding;
mod fixtures;
mod render;
mod session;

use fixtures::*;
use ibis_engine::test_support::has_pdfium;
use ibis_sources::pdf::PdfReader;

#[test]
fn invented_preview_examples_have_known_text_and_labels() {
    if !has_pdfium() {
        return;
    }
    let root = ibis_engine::test_support::scratch().unwrap();
    library(root.path());
    let survey = root.path().join("survey.pdf");
    let reader = PdfReader::new(env!("CARGO_BIN_EXE_ibis").into());
    let read = reader.read(&survey, false, std::sync::Arc::new(|| false)).unwrap();
    assert_eq!(read.pages, 5);
    let bytes = std::fs::read(survey).unwrap();
    let inspect = |bytes: Vec<u8>| reader.snapshot_labels(bytes.into(), &|| false).unwrap();
    let labels = inspect(bytes).labels.unwrap();
    assert_eq!(labels.iter().map(Option::as_deref).collect::<Vec<_>>(), LABELS);
    let pages = read.text.unwrap();
    let hits = pages.iter().enumerate().flat_map(|(index, text)| {
        text.lines()
            .filter(|line| line.contains("tide"))
            .map(move |line| (index as u32 + 1, line))
    });
    assert_eq!(hits.collect::<Vec<_>>(), TIDE_HITS);
    assert!(pages[1].contains("Figure 1. Coral") && pages[1].contains("Table 1. Depth"));
    // The ligature is spelled out, and Hebrew reads in the order it is spoken.
    assert!(pages[1].ends_with("fi\nשלום"), "{pages:?}");
    assert!(inspect(duplicate()).labels.is_none());
    assert_eq!(inspect(book()).pages, 500);
}

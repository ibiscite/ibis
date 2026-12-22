mod binding;
mod fixtures;
mod render;
mod session;
mod text_trial;

use fixtures::*;
use ibis_sources::pdf::{
    Refusal,
    read::{extract, invented_scan},
};

#[test]
fn invented_preview_examples_have_known_text_and_labels() {
    let root = tempfile::tempdir().unwrap();
    library(root.path());
    let bytes = std::fs::read(root.path().join("survey.pdf")).unwrap();
    let read = extract(&bytes, false).unwrap();
    assert_eq!(read.pages, 5);
    // The low-level reader retains the explicit empty prefix.
    let labels = read.labels.unwrap();
    assert_eq!(
        labels
            .iter()
            .map(|label| label.as_deref().filter(|s| !s.is_empty()))
            .collect::<Vec<_>>(),
        LABELS
    );
    let pages = read.text.unwrap();
    let hits = pages.iter().enumerate().flat_map(|(index, text)| {
        text.lines()
            .filter(|line| line.contains("tide"))
            .map(move |line| (index as u32 + 1, line))
    });
    assert_eq!(hits.collect::<Vec<_>>(), TIDE_HITS);
    assert!(pages[1].contains("Figure 1. Coral") && pages[1].contains("Table 1. Depth"));
    // The existing reader expands the ligature and leaves Hebrew in visual order.
    assert!(pages[1].ends_with("fi\nםולש"), "{pages:?}");
    assert_eq!(
        extract(&duplicate(), false).unwrap().labels.unwrap(),
        [Some("17".into()), Some("17".into())]
    );
    assert_eq!(extract(&book(), true).unwrap().pages, 500);
    assert_eq!(extract(&invented_scan(), false), Err(Refusal::NoText));
    assert_eq!(extract(&locked(), false), Err(Refusal::Locked));
}

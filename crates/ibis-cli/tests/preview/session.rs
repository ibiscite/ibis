//! Through the actual engine job API and the real child executable.
use super::fixtures::*;
use ibis_engine::{Cancellation, Engine, preview::*, request::ItemSelector};
use std::path::PathBuf;

fn finish(session: &mut PreviewSession, job: PreviewJob) -> Result<PreviewResult, PreviewError> {
    session.finish(job)?.result
}

fn tile(session: &mut PreviewSession, view: PreviewView, generation: u64) -> TileLease {
    let tile = Tile {
        page: 2,
        scale: 1000,
        clip: Some(PixelRect {
            x: 75,
            y: 160,
            width: 60,
            height: 40,
        }),
    };
    let job = session
        .start(view, generation, PreviewWork::Tile { tile, prefetch: false })
        .unwrap();
    let PreviewResult::Tile(lease) = finish(session, job).unwrap() else {
        panic!()
    };
    lease
}

#[test]
fn session_shares_a_revision_until_last_close_and_disconnect() {
    let root = ibis_engine::test_support::scratch().unwrap();
    library(root.path());
    let file = root.path().join("survey.pdf");
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .open_file_id(&root.path().join("tides.bib"), &Cancellation::default())
        .unwrap();
    let pool = PreviewPool::new(PathBuf::from(env!("CARGO_BIN_EXE_ibis"))).unwrap();
    let mut peek = pool.session(&engine);
    let mut window = pool.session(&Engine::new().unwrap());
    let a = peek.view().unwrap();
    let b = window.view().unwrap();
    let item = |attachment| {
        PreviewWork::Open(PreviewTarget::Item {
            item: ItemSelector::Key("tides".into()),
            attachment,
        })
    };
    let standalone = || PreviewWork::Open(PreviewTarget::File(file.clone()));
    let pa = peek.start(a, 1, item(None)).unwrap();
    let pb = window
        .start(
            b,
            1,
            PreviewWork::OpenConfigured {
                target: PreviewTarget::File(file.clone()),
                printed: Some("A-3".into()),
                quote: Some("Turning east".into()),
                library: None,
                profile: None,
                settings: None,
            },
        )
        .unwrap();
    if std::env::var_os("IBIS_PDFIUM").is_none() {
        for result in [finish(&mut peek, pa), finish(&mut window, pb)] {
            assert_eq!(result.err(), Some(PreviewError::Renderer(RenderError::Unavailable)));
        }
        eprintln!("PDFium Unavailable");
        return;
    }
    let PreviewResult::Opened(first) = finish(&mut peek, pa).unwrap() else {
        panic!()
    };
    let PreviewResult::Opened(detached) = finish(&mut window, pb).unwrap() else {
        panic!()
    };
    let hit = detached.hit.as_ref().unwrap();
    assert_eq!(detached.at, Some(5));
    assert_eq!(hit.place.page, 5);
    assert_eq!(hit.snippet, "Turning east");
    assert_eq!(hit.place.y, hit.rects[0].top);
    assert!(hit.place.y.abs_diff(60_000) < 2_000);
    assert_eq!(first.revision, detached.revision);
    assert_ne!(first.source.identity, detached.source.identity);
    assert!(first.source.reference.is_some() && detached.source.reference.is_none());
    assert_eq!(first.pages, 5);
    assert_eq!(first.first.as_ref().unwrap().label.as_deref(), Some("i"));
    assert!(peek.document(a, 1).unwrap().source.reference.is_some());
    assert!(window.document(b, 1).unwrap().source.reference.is_none());
    assert_eq!(peek.document(b, 1).err(), Some(PreviewError::Stale));
    assert_eq!(first.source.attachments.len(), 2);
    let lease = tile(&mut peek, a, 1);
    let path = lease.path().to_owned();
    assert_eq!(std::fs::read(&path).unwrap().len(), 60 * 40 * 4);
    assert_eq!(tile(&mut window, b, 1).path(), path);
    drop(lease);
    let switch = peek
        .start(a, 2, item(Some(first.source.attachments[1].id.clone())))
        .unwrap();
    let PreviewResult::Opened(appendix) = finish(&mut peek, switch).unwrap() else {
        panic!()
    };
    assert_eq!(appendix.pages, 2);
    assert_eq!(peek.document(a, 1).err(), Some(PreviewError::Stale));
    assert_eq!(
        peek.document(a, 2).unwrap().source.selected.as_ref(),
        Some(&first.source.attachments[1].id)
    );
    assert_eq!(peek.start(a, 1, PreviewWork::Text(1)).err(), Some(PreviewError::Stale));
    assert!(peek.close(a));
    assert!(path.exists());
    std::fs::write(&file, duplicate()).unwrap();
    let old = window.start(b, 1, PreviewWork::Text(2)).unwrap();
    let PreviewResult::Text(text) = finish(&mut window, old).unwrap() else {
        panic!()
    };
    assert!(text.text.contains("Coral"));
    let print = window.start(b, 1, PreviewWork::Print(None)).unwrap();
    let PreviewResult::Print(staged) = finish(&mut window, print).unwrap() else {
        panic!("expected the open revision for Print");
    };
    let staged_bytes = std::fs::read(staged.path()).unwrap();
    assert_eq!(staged_bytes, paper());
    let staged_pdf = lopdf::Document::load_mem(&staged_bytes).unwrap();
    assert_eq!(staged_pdf.get_pages().len(), 5);
    let rotated = staged_pdf.get_dictionary(staged_pdf.get_pages()[&5]).unwrap();
    assert_eq!(rotated.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    let staged_path = staged.path().to_owned();
    drop(staged);
    assert!(!staged_path.exists());
    let range = window.start(b, 1, PreviewWork::Print(Some(vec![2, 5]))).unwrap();
    let PreviewResult::Print(range) = finish(&mut window, range).unwrap() else {
        panic!("expected physical pages 2 and 5");
    };
    let range_pdf = lopdf::Document::load(range.path()).unwrap();
    let pages = range_pdf.get_pages();
    assert_eq!(pages.len(), 2);
    assert!(range_pdf.extract_text(&[1]).unwrap().contains("Left tide"));
    assert!(range_pdf.extract_text(&[2]).unwrap().contains("Turning east"));
    let rotated = range_pdf.get_dictionary(pages[&2]).unwrap();
    assert_eq!(rotated.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    let reopen = window.start(b, 2, standalone()).unwrap();
    let PreviewResult::Opened(next) = finish(&mut window, reopen).unwrap() else {
        panic!()
    };
    assert_eq!(next.source.identity, detached.source.identity);
    assert_ne!(next.revision, detached.revision);
    assert!(!path.exists());
    let lease = tile(&mut window, b, 2);
    let path = lease.path().to_owned();
    drop(lease);
    drop(window);
    assert!(!path.exists());
}

#[test]
fn reader_link_reads_identifiers_from_the_frozen_pdf() {
    let bytes = ibis_sources::pdf::read_details::invented_pdf_with_details(
        &["Invented winds"],
        &[("Title", "The Red Kite"), ("doi", "10.5555/Kite")],
        None,
    );
    let reader = ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into());
    let details = reader.snapshot_details(bytes.into(), &|| false).unwrap();
    assert_eq!(details.title.as_deref(), Some("The Red Kite"));
    assert_eq!(details.doi.as_deref(), Some("10.5555/kite"));
}

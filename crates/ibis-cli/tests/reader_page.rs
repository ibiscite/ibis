//! The native reader receives the same file bytes the real extractor verifies.
#![cfg(test)]
use ibis_core::contract::{ErrorCode, Fingerprint};
use ibis_engine::request::{ItemSelector, OutlineRequest};
use ibis_engine::{Cancellation, Engine, ReaderPageRequest};
use ibis_sources::pdf::read::invented_pdf;
use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};

struct ReaderFixture {
    _directory: tempfile::TempDir,
    pdf: PathBuf,
    engine: Engine,
    generation: Fingerprint,
    attachment: String,
}

impl ReaderFixture {
    fn new(printed: bool) -> Self {
        let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let pdf = directory.path().join("invented-atlas.pdf");
        let labels = [(0, Some("r"), "", 1), (1, Some("D"), "", 1)];
        let bytes = invented_pdf(
            &[
                "Invented preface.",
                "North Pier: a brass lantern.",
                "South Quay: a brass lantern.",
            ],
            printed.then_some(labels.as_slice()),
        );
        fs::write(&pdf, bytes).unwrap();
        let bib = directory.path().join("invented.bib");
        fs::write(
            &bib,
            "@book{atlas, author={Lee, Ada}, title={Invented Atlas}, year={2026}, file={invented-atlas.pdf}}",
        )
        .unwrap();
        let cancel = Cancellation::default();
        let engine = Engine::new()
            .ok()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(PathBuf::from(env!("CARGO_BIN_EXE_ibis")));
        let library = engine.open_file_id(&bib, &cancel).ok().unwrap();
        let outline = engine
            .outline(
                &OutlineRequest {
                    item: ItemSelector::Key("atlas".into()),
                },
                &cancel,
            )
            .ok()
            .unwrap();
        let generation = engine.reader_generation(&library).ok().unwrap();
        let attachment = outline.value.attachments[0].id.clone();
        Self {
            _directory: directory,
            pdf,
            engine,
            generation,
            attachment,
        }
    }

    fn prepare_page(&self) -> ReaderPageRequest {
        let found = self
            .engine
            .reader_matches(
                &self.attachment,
                &self.generation,
                "brass lantern",
                &Cancellation::default(),
            )
            .ok()
            .unwrap();
        assert_eq!(
            found
                .passages
                .iter()
                .map(|passage| passage.pdf_page)
                .collect::<Vec<_>>(),
            [Some(2), Some(3)]
        );
        ReaderPageRequest {
            attachment: found.attachment,
            generation: self.generation.clone(),
            load: 4,
            page: 3,
        }
    }
}

#[test]
fn the_verified_label_and_physical_page_travel_with_the_exact_pdf_bytes() {
    for printed in [true, false] {
        let fixture = ReaderFixture::new(printed);
        let request = fixture.prepare_page();
        let (page, bytes) = fixture
            .engine
            .reader_page(&request, &Cancellation::default())
            .ok()
            .unwrap();
        assert_eq!((page.page, page.total_pages, page.load), (3, 3, 4));
        assert_eq!(page.cite_page.as_deref(), printed.then_some("2"));
        assert_eq!(page.byte_count, bytes.len());
        assert_eq!(bytes, fs::read(&fixture.pdf).unwrap());
        let header = serde_json::to_string(&page).unwrap();
        assert!(!header.contains("invented-atlas.pdf"));
        assert!(!header.contains("South Quay"));
    }
}

#[test]
fn stale_bytes_stale_generation_and_cancellation_publish_nothing() {
    let fixture = ReaderFixture::new(true);
    let mut request = fixture.prepare_page();
    let cancel = Cancellation::default();
    cancel.cancel();
    assert_eq!(
        fixture.engine.reader_page(&request, &cancel).err().unwrap().code,
        ErrorCode::Cancelled
    );

    let valid_generation = std::mem::replace(&mut request.generation, Fingerprint::of_bytes(b"other generator"));
    let current = Cancellation::default();
    assert_eq!(
        fixture.engine.reader_page(&request, &current).err().unwrap().code,
        ErrorCode::NotFound
    );
    request.generation = valid_generation;

    move_printed_text(&fixture.pdf);
    let current_request = fixture.prepare_page();
    assert_ne!(current_request.attachment, request.attachment);
    assert_eq!(
        fixture.engine.reader_page(&request, &current).err().unwrap().code,
        ErrorCode::NotFound
    );
    assert!(fixture.engine.reader_page(&current_request, &current).is_ok());
}

fn move_printed_text(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    let position = bytes
        .windows(b"72 720 Td".len())
        .rposition(|part| part == b"72 720 Td")
        .unwrap();
    bytes[position] = b'8';
    fs::write(path, bytes).unwrap();
    let file = File::options().write(true).open(path).unwrap();
    file.set_times(FileTimes::new().set_modified(modified)).unwrap();
}

use super::fixtures::*;
use ibis_sources::pdf::render::*;
use std::{path::Path, process::Stdio};

fn probe(bytes: &[u8], library: Option<&Path>) -> Reply {
    let home = ibis_engine::test_support::TestHome::new().unwrap();
    let mut cmd = home.command(env!("CARGO_BIN_EXE_ibis"));
    if let Some(path) = library {
        cmd.env("IBIS_PDFIUM", path);
    } else {
        cmd.env_remove("IBIS_PDFIUM");
    }
    let mut child = cmd
        .arg(CHILD_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write_frame(
        &mut child.stdin.take().unwrap(),
        1,
        &Request::Open,
        bytes,
        REQUEST_LIMIT,
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let header = read_header::<Reply>(&mut output.stdout.as_slice(), REPLY_LIMIT).unwrap();
    assert_eq!((header.id, header.bytes), (1, 0));
    header.body
}

#[test]
fn renderer_binding_and_refusals() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("missing");
    let unavailable = Reply::Failed(RenderError::Unavailable);
    assert_eq!(probe(&paper(), Some(&path)), unavailable);
    std::fs::write(&path, "not a shared library").unwrap();
    assert_eq!(probe(&paper(), Some(&path)), unavailable);
    let lib = std::env::var_os("IBIS_PDFIUM").map(std::path::PathBuf::from);
    let Some(lib) = lib.as_deref() else {
        ibis_engine::test_support::has_pdfium();
        assert_eq!(probe(&paper(), None), unavailable);
        return;
    };
    assert_eq!(probe(&paper(), Some(lib)), Reply::Opened { pages: 5 });
    assert_eq!(probe(&locked(), Some(lib)), Reply::Failed(RenderError::Password));
    assert_eq!(probe(b"%PDF-invalid", Some(lib)), Reply::Failed(RenderError::Damaged));
}

#[test]
fn a_turned_page_reads_its_lines_in_order_and_stays_turned() {
    let Some(lib) = std::env::var_os("IBIS_PDFIUM") else {
        ibis_engine::test_support::has_pdfium();
        return;
    };
    let home = ibis_engine::test_support::TestHome::new().unwrap();
    let mut child = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .env("IBIS_PDFIUM", lib)
        .arg(CHILD_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    write_frame(&mut input, 1, &Request::Open, &turned(), REQUEST_LIMIT).unwrap();
    let asks = [1, 2, 3, 4].map(|page| [Request::Text(page), Request::Words(page, page), Request::Page(page)]);
    for (id, ask) in (2..).zip(asks.iter().flatten()) {
        write_frame(&mut input, id, ask, &[], REQUEST_LIMIT).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap().stdout;
    let mut output = output.as_slice();
    let mut next = || read_header::<Reply>(&mut output, REPLY_LIMIT).unwrap().body;
    assert_eq!(next(), Reply::Opened { pages: 4 });
    for (page, turn) in [(1, 0), (2, 90), (3, 0), (4, 90)] {
        let (Reply::Text(text), Reply::Words(words), Reply::Page(info)) = (next(), next(), next()) else {
            panic!("page {page}");
        };
        let lines: Vec<_> = text.text.lines().map(str::trim).collect();
        assert_eq!(lines, TURNED, "page {page}");
        assert_eq!(words, [Some(text.text)], "page {page}");
        // A line is marked as one piece, not letter by letter.
        assert_eq!(text.runs.len(), TURNED.len(), "page {page}");
        assert_eq!(info.rotation, turn, "page {page}");
    }
}

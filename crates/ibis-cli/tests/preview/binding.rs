use super::fixtures::*;
use ibis_sources::pdf::render::*;
use std::{
    path::Path,
    process::{Command, Stdio},
};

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
        assert_eq!(probe(&paper(), None), unavailable);
        eprintln!("PDFium Unavailable");
        return;
    };
    assert_eq!(probe(&paper(), Some(lib)), Reply::Opened { pages: 5 });
    assert_eq!(probe(&locked(), Some(lib)), Reply::Failed(RenderError::Password));
    assert_eq!(probe(b"%PDF-invalid", Some(lib)), Reply::Failed(RenderError::Damaged));
}

#[test]
fn oversized_open_is_refused_before_reading_the_snapshot() {
    use std::io::Write;
    let home = ibis_engine::test_support::TestHome::new().unwrap();
    let mut child = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .arg(CHILD_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Send only the header. The helper must refuse the length without waiting for data.
    let header = serde_json::to_vec(&serde_json::json!({
        "version": 1, "id": 1, "body": "Open", "bytes": ibis_sources::pdf::MAX_FILE_BYTES + 1
    }))
    .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(&(header.len() as u32).to_be_bytes()).unwrap();
    input.write_all(&header).unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let reply = read_header::<Reply>(&mut output.stdout.as_slice(), REPLY_LIMIT).unwrap();
    assert_eq!(reply.body, Reply::Failed(RenderError::TooLarge));
}

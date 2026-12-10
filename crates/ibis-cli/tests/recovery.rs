//! Incomplete entries must not make the CLI rescan the remaining file repeatedly.

use crate::readiness;

use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn many_incomplete_entries_finish_before_the_deadline() {
    let text = "@article{broken,\n".repeat(40_000) + "@article{kept,title={Retained}}\n";
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-linear-recovery");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let file = dir.join("synthetic.bib");
    std::fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ibis"))
        .arg("libraries")
        .arg("--file")
        .arg(file)
        // Thousands of warnings must not fill a pipe while we wait for exit.
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    let status = readiness::wait_for(
        "ibis libraries to finish recovering damaged entries",
        Duration::from_secs(10),
        || {
            child
                .try_wait()
                .unwrap_or_else(|e| panic!("{e}"))
                .ok_or("Ibis is still running")
        },
    )
    .unwrap_or_else(|error| {
        child.kill().unwrap_or_else(|e| panic!("{e}"));
        child.wait().unwrap_or_else(|e| panic!("{e}"));
        panic!("{error}");
    });
    assert_eq!(status.code(), Some(1), "damaged entries must be reported");
}

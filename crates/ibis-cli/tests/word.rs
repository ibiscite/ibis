//! The shared client against the built command, with stand-ins for Office.js
//! and Apps Script. Skipped when Node is not installed.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use std::path::Path;
use std::process::Command;

#[test]
fn word_clients_cite_edit_and_refresh_in_zotero_fields() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node not found; Word client test skipped");
        return;
    }
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    // A home with no Ibis settings, so no library of its own is opened.
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let out = home
        .command("node")
        .env("IBIS", env!("CARGO_BIN_EXE_ibis"))
        .arg("--test")
        .arg("--test-reporter=tap")
        .arg(plugins.join("word/office.test.mjs"))
        .arg(plugins.join("google-docs/gdocs.test.mjs"))
        .output()
        .unwrap_or_else(|e| panic!("can’t run node: {e}"));
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{report}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Every test ran and passed, however many the file holds.
    let count = |name: &str| {
        report
            .lines()
            .find_map(|line| line.strip_prefix(&format!("# {name} "))?.parse::<u32>().ok())
    };
    assert!(
        count("pass").is_some_and(|pass| pass > 0) && count("fail") == Some(0),
        "{report}"
    );
}

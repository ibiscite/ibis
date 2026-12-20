//! Run the headless plugin suites against Cargo's CLI in an invented home.

use ibis_engine::test_support::TestHome;
use std::path::Path;

#[test]
fn word() {
    node_tests("word", "*.test.mjs", false);
}

#[test]
fn google_docs() {
    node_tests("google-docs", "*.test.mjs", false);
}

#[test]
fn obsidian() {
    node_tests("obsidian", "*.test.mjs", false);
}

#[test]
fn libreoffice() {
    // The add-on suite needs a visible Writer window. The headless suite can
    // skip its document round trips when Writer with Python is unavailable.
    node_tests("libreoffice", "writer.test.mjs", true);
}

fn node_tests(plugin: &str, files: &str, allow_skips: bool) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins").join(plugin);
    let home = TestHome::new().unwrap();
    let out = home
        .command("node")
        .current_dir(folder)
        .env("IBIS", env!("CARGO_BIN_EXE_ibis"))
        .args(["--test", "--test-isolation=none", "--test-reporter=tap", files])
        .output()
        .unwrap_or_else(|error| panic!("cannot run Node tests for {plugin}: {error}"));
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{report}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let count = |name| {
        report
            .lines()
            .find_map(|line| line.strip_prefix(&format!("# {name} "))?.parse::<u32>().ok())
    };
    assert!(count("pass").is_some_and(|pass| pass > 0), "{report}");
    assert_eq!(count("todo"), Some(0), "{report}");
    if !allow_skips {
        assert_eq!(count("skipped"), Some(0), "{report}");
    }
}

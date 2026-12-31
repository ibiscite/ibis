//! Runs a plugin's Node tests against Cargo's CLI in an invented home.

use ibis_engine::test_support::TestHome;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn plugin(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins").join(name)
}

pub fn node_tests(plugin: &str, files: &str, only: &[&str]) {
    let home = TestHome::new().unwrap();
    run_node_tests(&mut home.command("node"), plugin, files, only);
}

/// A Node test that skips itself is a failure here: nothing else would say so.
pub fn run_node_tests(node: &mut Command, name: &str, files: &str, only: &[&str]) {
    let out = node
        .current_dir(plugin(name))
        .env("IBIS", env!("CARGO_BIN_EXE_ibis"))
        .args(["--test", "--test-isolation=none", "--test-reporter=tap"])
        .args(only)
        .arg(files)
        .output()
        .unwrap_or_else(|error| panic!("cannot run Node tests for {name}: {error}"));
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
    assert!(count("pass") > Some(0), "{report}");
    assert_eq!(count("todo"), Some(0), "{report}");
    assert_eq!(count("skipped"), Some(0), "{report}");
}

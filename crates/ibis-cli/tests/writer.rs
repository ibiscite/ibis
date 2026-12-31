//! The plugin tests that start LibreOffice Writer. Where a computer lacks what
//! one needs, it is listed as ignored, so a run counts it as skipped and never
//! as passed. It has its own `main`, because Rust's own harness decides that
//! when it compiles.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod node_tests;

use ibis_engine::test_support::TestHome;
use libtest_mimic::{Arguments, Trial};
use node_tests::{node_tests, plugin, run_node_tests};
use std::process::Command;

fn main() {
    let missing = missing();
    let test = |name: &str, needs: &str, run: Box<dyn FnOnce() + Send>| {
        Trial::test(format!("plugins::{name}"), move || {
            run();
            Ok(())
        })
        .with_ignored_flag(missing[needs].is_string())
    };
    // Each document is a test of its own: Writer is slow to start, and
    // together they can outlast the time a busy computer gives one test.
    let document = |name: &str, needs: &str, file: &'static str, pattern: &'static str| {
        let run = move || node_tests("libreoffice", file, &[&format!("--test-name-pattern={pattern}")]);
        test(name, needs, Box::new(run))
    };
    let trip = |name: &str, pattern| document(name, "writer", "writer.test.mjs", pattern);
    let word = |name: &str, pattern| document(name, "wordFiles", "word_files.test.mjs", pattern);
    let live = |name: &str, group: &'static str| {
        let run = move || {
            let home = TestHome::new().unwrap();
            let mut node = home.command("node");
            node.env("IBIS_WRITER_TEST_GROUP", group);
            run_node_tests(&mut node, "libreoffice", "writer_live.test.mjs", &[]);
        };
        test(name, "live", Box::new(run))
    };
    let tests = vec![
        trip("libreoffice_stopped_edit", "side of a stopped edit$"),
        trip("libreoffice_round_trip_in_the_text", "round trip with apa$"),
        trip(
            "libreoffice_round_trip_in_notes",
            "round trip with chicago-notes-bibliography$",
        ),
        trip(
            "libreoffice_round_trip_between_in_text_and_notes",
            "round trip between in-text citations and notes$",
        ),
        trip(
            "libreoffice_round_trip_keeps_neighbouring_citations_apart",
            "round trip keeps neighbouring citations apart$",
        ),
        word("libreoffice_and_word_files_in_the_text", "Writer: apa$"),
        word("libreoffice_and_word_files_in_notes", "Writer: notes$"),
        word("libreoffice_and_word_files_in_the_text_by_ibis", "Writer: ibis-apa$"),
        word("libreoffice_and_word_files_in_notes_by_ibis", "Writer: ibis-notes$"),
        live("writer_leaves_what_a_person_wrote_alone", "1"),
        live("writer_leaves_what_a_person_wrote_alone_second_group", "2"),
        live("writer_leaves_what_a_person_wrote_alone_third_group", "3"),
        live("writer_leaves_what_a_person_wrote_alone_fourth_group", "4"),
        live("writer_leaves_what_a_person_wrote_alone_fifth_group", "5"),
    ];
    libtest_mimic::run(&Arguments::from_args(), tests).exit();
}

/// Why a test can't run here, by what it needs. GitHub's Linux has everything,
/// so there a test runs and fails, and so it does without Node.
fn missing() -> serde_json::Value {
    if cfg!(target_os = "linux") && std::env::var_os("CI").is_some() {
        return serde_json::Value::Null;
    }
    let asked = Command::new("node")
        .arg(plugin("libreoffice").join("needs.mjs"))
        .output();
    let missing: serde_json::Value = asked
        .ok()
        .and_then(|out| serde_json::from_slice(&out.stdout).ok())
        .unwrap_or_default();
    // Nextest reads the list from the other stream and shows this one only for a failure.
    for (needs, why) in missing.as_object().into_iter().flatten() {
        if let Some(why) = why.as_str() {
            eprintln!("Writer tests skipped ({needs}): {why}");
        }
    }
    missing
}

//! The core crate's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own gets its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
mod added_dates;
mod engine_contract;
mod key_syntaxes;
mod name_unicode_order;
mod record_identifiers;
mod recovery_contract;
mod ris;
mod search_pasted;
mod search_readings;
mod search_spelling;
mod share_outputs;
mod snapshot_search;
mod syntax_contract;
mod syntax_rules;

/// A new test file runs only once it is listed here or in Cargo.toml.
#[test]
fn every_test_file_is_built() {
    let manifest = include_str!("../Cargo.toml");
    let modules = include_str!("all.rs");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|e| e != "rs") || stem == "all" {
            continue;
        }
        assert!(
            modules.contains(&format!("\nmod {stem};")) || manifest.contains(&format!("path = \"tests/{stem}.rs\"")),
            "add `mod {stem};` to tests/all.rs"
        );
    }
}

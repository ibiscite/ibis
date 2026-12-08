//! The sources crate's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own (a process-wide identity key, a live Zotero) has its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
mod bibtex_damage;
mod bibtex_limits;
mod bibtex_rules;
mod break_foundation;
mod exported_libraries;
mod file_sources;
mod fixtures;
mod identifiers;
mod project_evidence;
mod recent_added;
mod source_watch;
mod zotero_discovery;
mod zotero_live;
mod zotero_mapping;
mod zotero_rules;

mod support {
    pub mod bib;
    pub mod subprocess_watchdog;
}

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

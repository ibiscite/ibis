//! The engine's integration tests, built and linked as one program. Each file
//! in this folder is a module here; a file that needs a process of its own
//! (a counting allocator, a process-wide identity key, release-only timing,
//! gen.mjs inputs) has its own
//! `[[test]]` in Cargo.toml instead.
mod bibtex_fidelity;
mod cayw_clients;
mod citation_correctness;
mod citation_validation;
mod citations;
mod discovery_scenarios;
mod engine_boundary;
mod export_bib;
mod file_sources;
mod framing;
mod health_scenarios;
mod latex_postnotes;
mod methods;
mod natbib_sources;
mod outputs;
mod persistence_settings_backup;
mod prepared;
mod records;
mod requests;
mod search_quality;
mod services;
mod session_model;
mod settings_backup;
mod settings_round_trip;
mod settings_special_files;
mod share;
mod shorthand;
mod source_formatter_performance;
mod source_formatting_review;
mod source_truncated_authors;
mod source_url_privacy;
mod styles;
mod wire;
mod writing_context;
mod writings;
mod writings_settings;
mod zotero_sources;
mod support {
    pub mod settings;
    pub mod zotero;
}

/// A new test file runs only once it is listed here or in Cargo.toml.
#[test]
fn every_test_file_is_built() {
    let manifest = include_str!("../Cargo.toml");
    let modules = include_str!("engine.rs");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|e| e != "rs") || stem == "engine" {
            continue;
        }
        assert!(
            modules.contains(&format!("\nmod {stem};")) || manifest.contains(&format!("path = \"tests/{stem}.rs\"")),
            "add `mod {stem};` to tests/engine.rs"
        );
    }
}

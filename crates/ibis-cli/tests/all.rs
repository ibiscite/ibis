//! The command line's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own (its own main, a process-wide identity key, a release-only filter) has
//! its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
#[path = "private_home/project_ability.rs"]
mod project_ability;
use project_ability::changes_a_project;

#[cfg(unix)]
mod accounts;
mod app_libraries;
mod better_bibtex_exports;
mod bib_merge;
mod check;
mod citation_input;
mod citation_review;
mod cite_options;
mod cli;
mod cli_features;
mod completions;
mod document_child;
mod document_format;
mod engine_cli;
mod exported_libraries;
mod fidelity;
mod for_app;
mod formatted;
mod import_preflight;
mod latex_manuscripts;
#[cfg(unix)]
mod linked_files;
mod mcp;
mod mcp_reading;
mod obsidian;
mod own_ibis;
mod pdf_attachments;
mod pdf_folder;
mod pdf_text;
mod people;
mod plugins;
mod preview;
mod project;
mod proposals;
mod receipts;
mod record_summary;
mod records;
mod reference_set;
mod rpc;
mod server;
mod share_outputs;
mod writings;
mod zotero;

mod corpus;
mod maintenance_home;
#[path = "../../ibis-sources/tests/support/office.rs"]
mod office_support;
mod readiness;
#[allow(dead_code)]
#[path = "../../ibis-engine/tests/support/zotero.rs"]
mod zotero_support;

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

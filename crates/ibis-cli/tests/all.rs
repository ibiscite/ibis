//! The command line's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own (its own main, a process-wide identity key, a release-only filter) has
//! its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
mod app_libraries;
mod better_bibtex_exports;
mod break_foundation;
mod check;
mod citation_input;
mod citation_limits;
mod citation_review;
mod cite_options;
mod cli;
mod cli_features;
mod docs_surface;
mod document_child;
mod document_format;
mod egress_values;
mod encoded_egress;
mod engine_cli;
mod exported_libraries;
mod fidelity;
mod flow_matrix;
mod for_app;
mod formatted;
mod front_end_parity;
mod human_output;
mod import_preflight;
mod latex_manuscripts;
mod library_identity;
mod mcp;
mod mcp_answers;
mod mcp_goldens;
mod mcp_proposals;
mod mcp_reading;
mod media_time;
mod obsidian;
mod outputs;
mod pdf_attachments;
mod pdf_details;
mod pdf_folder;
mod people;
mod project;
mod proposals;
mod reader_page;
mod receipts;
mod record_summary;
mod records;
mod records_egress;
mod recovery;
mod reference_set;
mod result_limits;
mod rpc;
mod script_surface;
mod server;
mod settings_backup;
mod setup_matrix;
mod share_outputs;
mod source_formatted_goldens;
mod terminal_kit;
mod value_structure;
mod word;
mod writings;
mod zotero;
mod zotero_formatted_goldens;

mod corpus;
mod matrix;
#[path = "../../ibis-sources/tests/support/office.rs"]
mod office_support;
mod readiness;
mod zotero_port;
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

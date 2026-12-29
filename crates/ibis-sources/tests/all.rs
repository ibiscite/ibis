//! The sources crate's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own (a process-wide identity key, a live Zotero) has its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
mod bibtex_rules;
mod exported_libraries;
mod file_sources;
mod fixtures;
mod identifiers;
mod source_watch;
mod zotero_discovery;
mod zotero_mapping;
mod zotero_rules;

mod support {
    pub mod bib;
    pub mod mapping;
}

include!("../../test_files.rs");

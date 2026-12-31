//! The engine's integration tests, built and linked as one program. Each file
//! in this folder is a module here; a file that needs a process of its own
//! (a counting allocator, a process-wide identity key, release-only timing)
//! has its own `[[test]]` in Cargo.toml instead.
mod bibtex_fidelity;
mod cayw_clients;
mod citation_correctness;
mod citation_validation;
mod citations;
mod design_scale;
mod export_bib;
mod file_sources;
mod latex_postnotes;
mod methods;
mod natbib_sources;
mod outputs;
mod parity;
mod prepared;
mod privacy;
mod records;
mod resting;
mod saves;
mod search_quality;
mod services;
mod settings_backup;
mod settings_round_trip;
mod settings_special_files;
mod share;
mod shorthand;
mod source_formatting_review;
mod source_truncated_authors;
mod source_url_privacy;
mod styles;
mod writings;
mod writings_settings;
mod zotero_sources;
mod support {
    pub mod citation;
    pub mod properties;
    pub mod settings;
    pub mod zotero;
}

include!("../../test_files.rs");

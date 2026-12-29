//! The core crate's integration tests, built and linked as one program. Each
//! file in this folder is a module here; a file that needs a process of its
//! own gets its own `[[test]]` in Cargo.toml instead.
#![cfg(test)]
mod added_dates;
mod engine_contract;
mod key_syntaxes;
mod record_identifiers;
mod ris;
mod search_pasted;
mod search_readings;
mod search_spelling;
mod share_outputs;
mod snapshot_search;
mod syntax_rules;

include!("../../test_files.rs");

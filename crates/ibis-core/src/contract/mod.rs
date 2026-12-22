//! Shared engine contract (ADR 0028). Front ends consume these same types.

pub mod actions;
pub mod adapter;
pub mod change;
pub mod citation;
pub mod document;
pub use document::{
    Cite, Cited, MAX_QUOTE_CHARS, MAX_TEXT_BYTES, Manuscript, Place, ScanFinding, ScanProblem, TextKind,
};
mod csl;
pub use csl::{CompactName, Csl, CslRef};
pub mod diagnostics;
pub mod envelope;
pub mod events;
pub mod home;
pub mod integration;
mod language;
pub mod model;
#[macro_use]
mod picker_commands;

pub mod picker;
pub mod preview;
pub mod settings;
pub mod system_actions;
pub mod write;
pub use language::{Direction, Language, Review};

pub use citation::*;
pub use envelope::*;
pub use model::*;
mod recovery;
pub use recovery::*;
mod added;
pub use added::{added_date, utc_minute};

pub(crate) mod response;
mod schema;
pub use schema::{GoldenCase, schema};

mod draft;
pub use draft::*;

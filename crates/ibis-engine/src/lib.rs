//! The engine: one [`Engine`] owns the libraries, settings, citation sessions
//! and recents, and answers every operation through one method table
//! ([`methods`]), so the command line, MCP, the daemon and every app ask it the
//! same way.
//!
//! The [layer](https://github.com/ibiscite/ibis/blob/main/docs/architecture.md#layers)
//! above the readers and the formatter. Hosts and apps use it; it uses none of
//! them. The methods' JSON is the versioned contract (`ibis schema`); the Rust
//! API may change before 1.0.
//!
//! Searching a library held in memory, through the same table every client uses:
//!
//! ```
//! use ibis_core::contract::{ItemRef, LibraryId, LibraryObject, Record, Snapshot};
//! use ibis_engine::{Cancellation, Engine, Method};
//! use serde_json::json;
//! use std::sync::Arc;
//!
//! let record = Record {
//!     id: ItemRef { library: LibraryId::digest(b"example library"), key: "work-1".into() },
//!     csl: serde_json::from_value(json!({"type": "book", "title": "Synthetic signals"}))?,
//!     citation_keys: vec![],
//!     aliases: vec![],
//!     warnings: vec![],
//!     identifiers: vec![],
//!     added_at: None,
//! };
//! let snapshot = Snapshot::new(vec![LibraryObject::Record(record)]).map_err(|error| format!("{error:?}"))?;
//! let engine = Engine::from_snapshot(Arc::new(snapshot));
//! let search = Method::parse("search").map_err(|error| format!("{error:?}"))?;
//! let reply = engine
//!     .dispatch(search, &json!({"query": "signals"}), &Cancellation::default())
//!     .map_err(|error| format!("{error:?}"))?;
//! assert_eq!(reply.data["hits"].as_array().map(Vec::len), Some(1));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
pub mod abilities;
pub mod accounts;
pub mod actions;
pub mod agent_apps;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

use ibis_core::destination::System;
/// The system this build runs on; other Unix desktops count as Linux.
pub const SYSTEM: System = if cfg!(target_os = "macos") {
    System::Macos
} else if cfg!(windows) {
    System::Windows
} else {
    System::Linux
};
pub mod events;
mod method;
pub use method::{Deadline, ShellMethod, ShellRow, ShellVisitor, Turn, shell_methods};
pub use method::{Method, Needs, Network, Row, Selection, methods};

pub mod authorities;
pub mod cayw;
pub mod google_docs;
pub mod kept;
pub mod libreoffice;
pub mod lyx;
pub mod obsidian;
pub mod reviewer_reply;
pub mod trials;

pub mod catalogue;
pub use service::{IndexProgress, MAX_VERIFY_BYTES, Verification, VerifyRequest};

/// Which format a citation uses.
pub mod format;
pub mod online;
pub mod outputs;
mod private_list;
mod resting;

pub mod about;
/// Each delivery pastes at most once, across processes and restarts.
pub mod delivered;
pub mod demo;
pub mod diagnostics;
/// Per-app paste choices in `apps.json`, shared by every delivering process.
pub mod grants;
pub mod home;
mod integrations;
/// Keyboard bindings for the opening shortcut and picker commands.
pub mod keys;

pub mod settings;
pub mod settings_backup;
mod system_actions;
pub use system_actions::{WordReport, WordState, WordStatus, picker_link};
pub mod updates;
/// Open an item's PDF in Zotero rather than the item, when it has one.
pub use ibis_sources::zotero_local::open as zotero_open;

pub mod chosen;
pub mod preview;
pub mod protocol;

pub mod request;

mod service;
pub use ibis_sources::identity;
/// The file names a library chooser offers, and whether a dropped file is one.
pub use ibis_sources::{library_file_extensions, names_a_library};
pub use picker::correction::{Asked, Corrected};
pub use service::*;

/// The most references one citation or bibliography can hold.
pub use ibis_core::syntax::MAX_CITATION_ITEMS;

pub mod wire;

/// Citations in a document that is open in Word, Writer or Google Docs.
pub mod word;

pub mod recents;

pub mod citations;
pub mod library;
mod logbook;
pub mod picker;

/// Library changes agents propose and the person confirms.
pub mod write;

mod additions;
/// Context for the app receiving a citation.
pub mod app_context;

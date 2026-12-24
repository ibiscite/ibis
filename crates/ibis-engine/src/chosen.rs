//! Where a file the person chose or typed is turned into its real place, once.

use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
pub use ibis_sources::zotero_local::closed::Chosen;
use ibis_sources::zotero_local::closed::ClosedError;
pub(crate) use ibis_sources::zotero_local::closed::NamedByApp;
use std::path::Path;

/// The file itself, there or not yet.
pub fn file(path: &Path) -> Result<Chosen, EngineError> {
    Chosen::file(path).map_err(refused)
}

/// The place for a new file.
pub fn destination(path: &Path) -> Result<Chosen, EngineError> {
    Chosen::destination(path).map_err(refused)
}

fn refused(why: ClosedError) -> EngineError {
    match why {
        ClosedError::TimedOut => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FileReadTimeout),
        ClosedError::Cancelled => ErrorCode::Cancelled.into(),
        _ => EngineError::because(ErrorCode::BadInput, ErrorReason::LinkRefused),
    }
}

//! Library opening errors and bounded picker reads.
mod error;
pub(crate) mod identity;

pub use error::LoadError;

use std::time::Duration;

use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::file_io::{Admission, Error, Pool, Scope};

use crate::{Cancellation, settings::LibrarySetting};

#[derive(Clone)]
pub(crate) struct Reads {
    file: Pool,
    local: Pool,
    web: Pool,
    deadline: Duration,
}

impl Default for Reads {
    fn default() -> Self {
        Self {
            file: Pool::new(4, 3),
            local: Pool::new(4, 3),
            web: Pool::new(4, 3),
            deadline: Duration::from_secs(120),
        }
    }
}

impl Reads {
    /// A shorter-lived request shares the same worker limits.
    pub(crate) fn limit_to(&mut self, remaining: Duration) {
        self.deadline = self.deadline.min(remaining);
    }

    /// A blocked driver keeps its slot until it returns. Background checks
    /// leave room for an opening, and a stalled access mode cannot fill
    /// the worker slots of another one.
    pub(crate) fn run<T: Send + 'static>(
        &self,
        source: &LibrarySetting,
        cancel: &Cancellation,
        admission: Admission,
        operation: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        let pool = match source {
            LibrarySetting::Bibtex(_) => &self.file,
            LibrarySetting::Zotero(_) => &self.local,
            LibrarySetting::ZoteroWeb(_) | LibrarySetting::SharedBib(_) => &self.web,
        };
        let result = pool.run(
            &Scope::new(&|| cancel.is_cancelled(), self.deadline),
            admission,
            operation,
        );
        if matches!(result, Err(Error::TimedOut)) {
            cancel.cancel();
        }
        result
    }
}

pub(crate) fn worker_error(source: &LibrarySetting, error: Error) -> EngineError {
    match (source, error) {
        (_, Error::Cancelled) => ErrorCode::Cancelled.into(),
        (_, Error::Capacity) => ErrorCode::SourceUnavailable.into(),
        (LibrarySetting::Bibtex(_), Error::TimedOut) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FileReadTimeout)
        }
        (LibrarySetting::ZoteroWeb(_), Error::TimedOut) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroWebUnfinished)
        }
        (LibrarySetting::Zotero(_), Error::TimedOut) => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroSilent)
        }
        _ => ErrorCode::SourceUnavailable.into(),
    }
}

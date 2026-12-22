//! The library generation the native reader holds a page against.
use super::*;

impl Engine {
    /// The current library generation for the native reader.
    pub fn reader_generation(&self, library: &LibraryId) -> Result<Fingerprint, EngineError> {
        library_revision(&*self.state()?, library)
    }
}

//! Exact-page bytes for the native reader. The public RPC method table has no byte method.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReaderPageRequest {
    pub attachment: String,
    pub generation: Fingerprint,
    pub load: u64,
    pub page: u32,
}

#[derive(Serialize)]
pub struct ReaderPage {
    pub generation: Fingerprint,
    pub load: u64,
    pub page: u32,
    pub total_pages: u32,
    pub cite_page: Option<String>,
    pub byte_count: usize,
}

impl Engine {
    /// The current library generation for the native reader.
    pub fn reader_generation(&self, library: &LibraryId) -> Result<Fingerprint, EngineError> {
        library_revision(&*self.state()?, library)
    }
}

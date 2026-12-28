//! A PDF's text and printed page labels, read by a short-lived child process.
//!
//! The parent opens the file under the reader's rules: a regular file on a
//! local disk, never a link, network or cloud placeholder file, at most
//! 256 MiB, with `%PDF-` in its first 1,024 bytes. The opened file becomes the
//! child's standard input; the child gets no other handle, no path and no
//! environment but where to find PDFium, parses the bytes and answers with JSON on standard output. It is
//! stopped at its time or memory limit. Its answer is untrusted: page counts,
//! text size and every label are checked again here. The background index
//! can keep the checked answer in a private cache.
//!
//! Only `ibis` runs the child (`ibis __extract-pdf`), never the desktop app,
//! so PDF parsing stays away from the app's library, clipboard and paste
//! permissions.

use crate::child::ceiling;
use crate::zotero_local::closed::ClosedError;
use ibis_core::contract::Fingerprint;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod index;
pub use index::{IndexProgress, PdfIndex};
mod images;
pub mod render;
pub use images::{DEFAULT_PAGE_IMAGE_WIDTH, MAX_PAGE_IMAGE_BYTES, PAGE_IMAGE_WIDTHS, PageImage};
// SAFETY: only the post-fork descriptor boundary needs unsafe calls.
#[cfg(unix)]
#[allow(unsafe_code)]
#[path = "pdf/inheritance.rs"]
pub(crate) mod inheritance;

#[path = "pdf/details.rs"]
mod details;
#[cfg(feature = "pdf-reader")]
#[doc(hidden)]
#[path = "pdf/invented.rs"]
pub mod invented;
/// The child's side: what a PDF's own metadata says. Only the `pdf-reader`
/// feature builds it.
#[cfg(feature = "pdf-reader")]
#[path = "pdf/read_details.rs"]
pub mod read_details;
pub use details::{
    DETAIL_PAGES, MAX_LIST, MAX_PAGE_TEXT_BYTES, MAX_VALUE_CHARS, PdfDetails, Said, Stated, checked_details,
};

/// The argument that makes `ibis` the extractor's child process.
pub const CHILD_ARGUMENT: &str = "__extract-pdf";
/// After [`CHILD_ARGUMENT`]: give page labels and the page count, not text.
pub const LABELS_ONLY: &str = "--labels-only";
/// After [`CHILD_ARGUMENT`]: give what the file says about itself and the
/// text of its first pages.
pub const DETAILS: &str = "--details";
/// The largest file read.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// The most pages a file read may have.
pub const MAX_PAGES: u32 = 10_000;
/// The most text, in bytes, one file may give.
pub const MAX_TEXT_BYTES: usize = crate::zotero_local::fulltext::MAX_TEXT_BYTES;
/// How long one extraction may take.
pub const DEADLINE: Duration = Duration::from_secs(10);
/// Background recognition can spend time loading Vision's models before it reads a page.
const OCR_DEADLINE: Duration = Duration::from_secs(180);
/// The most memory one extraction may use: committed memory on Windows,
/// the physical footprint on macOS, resident memory on Linux.
pub const MAX_MEMORY_BYTES: u64 = crate::child::MAX_MEMORY_BYTES;
/// `%PDF-` must start within this many bytes.
pub const MARK_WITHIN: usize = 1024;
/// The most characters in a citable page label.
const MAX_LABEL_CHARS: usize = 16;
// Text JSON-escaped, at most twice its size once control characters are gone,
// and room for labels.
const MAX_ANSWER_BYTES: u64 = 2 * MAX_TEXT_BYTES as u64 + 4 * 1024 * 1024;

/// The child's answer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Answer {
    Read(Extracted),
    Details(Box<Said>),
    Refused(Refusal),
}

/// What a PDF holds, page by page from the first.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extracted {
    pub pages: u32,
    /// Each page's label as the file's `/PageLabels` give it, or `None` when
    /// the file has no label tree. A page the tree leaves out is `None`.
    pub labels: Option<Vec<Option<String>>>,
    /// Each page's text, or `None` when only labels were asked for.
    pub text: Option<Vec<String>>,
}
impl std::fmt::Debug for Extracted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extracted {{ pages: {}, private }}", self.pages)
    }
}

/// Why a file's text was not read: fixed reasons, never a path or text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// Nothing is at the attachment's location.
    Missing,
    /// Not a plain file on this computer: a link, a folder or device, a file
    /// on a network or FUSE mount, an online-only placeholder, or one this
    /// account cannot open.
    NotLocal,
    /// A cloud placeholder whose bytes are not on this computer yet.
    CloudOnly,
    /// The file does not start as a PDF does.
    NotPdf,
    /// Over 256 MiB, over 10,000 pages, over 16 MiB of text, or more
    /// memory to read than the reader may use.
    TooLarge,
    /// The PDF could not be parsed.
    Damaged,
    /// The PDF needs a password to open.
    Locked,
    /// The PDF has no searchable text.
    NoText,
    /// The background reader is preparing text.
    Indexing,
    /// Reading exceeded its deadline.
    TimedOut,
    /// Ibis could not start its PDF reader, or the part it reads PDFs with is
    /// not beside it.
    Unavailable,
}

impl From<ClosedError> for Refusal {
    fn from(error: ClosedError) -> Self {
        match error {
            ClosedError::NotFound => Self::Missing,
            ClosedError::CloudOnly => Self::CloudOnly,
            ClosedError::TimedOut | ClosedError::Cancelled => Self::TimedOut,
            _ => Self::NotLocal,
        }
    }
}

/// A PDF's pages, checked: text and labels have one entry per page, and each
/// label is citable or `None`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfDocument {
    /// Check of the verified answer and, for a file read, its bytes.
    pub revision: Fingerprint,
    pub pages: u32,
    /// Printed labels, when the file has a label tree.
    pub labels: Option<Vec<Option<String>>>,
    pub text: Option<Vec<String>>,
}
impl std::fmt::Debug for PdfDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PdfDocument {{ pages: {}, private }}", self.pages)
    }
}

/// What the parent asks the child for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Text,
    Labels,
    Details,
    Ocr(u32),
    /// One page drawn as a PNG this many pixels wide.
    Image {
        page: u32,
        width: u32,
    },
}

enum PdfInput {
    File(std::fs::File),
    Snapshot(Arc<Vec<u8>>),
}

/// A refusal the child sent. Those that belong to the parent, never the
/// child, mean its answer cannot be trusted.
fn child_refusal(refusal: Refusal) -> Refusal {
    match refusal {
        Refusal::Missing | Refusal::NotLocal | Refusal::CloudOnly | Refusal::TimedOut | Refusal::Indexing => {
            Refusal::Damaged
        }
        refusal => refusal,
    }
}

/// Starts the extractor: `program` is an `ibis` executable.
#[derive(Clone)]
pub struct PdfReader {
    program: PathBuf,
    /// Another PDFium than the one beside `program`, for a build without one.
    library: Option<std::ffi::OsString>,
    deadline: Duration,
    memory: u64,
    index: Option<PdfIndex>,
    /// The platform's page helper: on-device text recognition and page images.
    ocr: Option<PathBuf>,
    #[cfg(target_os = "linux")]
    ocr_language: String,
    /// Where page images are kept.
    images: Option<PathBuf>,
    /// Tests only: the child's arguments in place of the extractor's.
    #[cfg(test)]
    arguments: Option<Vec<std::ffi::OsString>>,
}
impl std::fmt::Debug for PdfReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfReader { private }")
    }
}

impl PdfReader {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            library: render::library(),
            deadline: DEADLINE,
            memory: MAX_MEMORY_BYTES,
            index: None,
            ocr: None,
            #[cfg(target_os = "linux")]
            ocr_language: String::new(),
            images: None,
            #[cfg(test)]
            arguments: None,
        }
    }

    pub fn with_index(mut self, root: PathBuf, ocr: Option<PathBuf>) -> Self {
        self.ocr = ocr;
        self.index = Some(PdfIndex::new(root, self.clone()));
        self
    }

    #[cfg(target_os = "linux")]
    pub fn with_ocr_language(mut self, language: String) -> Self {
        self.ocr_language = language;
        self
    }

    pub fn index(&self) -> Option<&PdfIndex> {
        self.index.as_ref()
    }

    /// Keep page images in `root`, a private cache folder.
    pub fn with_page_images(mut self, root: PathBuf) -> Self {
        self.images = Some(root);
        self
    }

    /// Whether this platform's helper can draw pages.
    pub fn renders_pages(&self) -> bool {
        self.ocr.is_some()
    }

    /// Whether the words of a scanned page can be read. Linux needs Tesseract for it.
    pub fn recognizes_pages(&self) -> bool {
        self.renders_pages() && (!cfg!(target_os = "linux") || ibis_os::tools::find("tesseract").is_some())
    }

    /// The same reader running another child under a lower ceiling, for tests.
    #[cfg(test)]
    fn with_child(mut self, arguments: &[&str], memory: u64) -> Self {
        self.arguments = Some(arguments.iter().map(Into::into).collect());
        self.memory = memory.min(MAX_MEMORY_BYTES);
        self
    }

    /// The same reader with another deadline, for tests.
    #[cfg(all(test, unix))]
    fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    /// The PDF at `path`, with its text unless `labels_only`.
    pub fn read(
        &self,
        path: &Path,
        labels_only: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<PdfDocument, Refusal> {
        self.read_stamped(path, labels_only, cancelled, None, &mut None)
    }

    /// Keep the stamp from the same handle or index entry as the answer,
    /// including a scan for which there is no text yet.
    pub(crate) fn read_stamped(
        &self,
        path: &Path,
        labels_only: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        expected: Option<&PdfRevision>,
        observed: &mut Option<PdfStamp>,
    ) -> Result<PdfDocument, Refusal> {
        *observed = None;
        if let Some(index) = &self.index {
            if let Some((stamp, cached)) = index.cached(path, cancelled.clone(), expected)? {
                match cached {
                    Ok(mut ready) => {
                        if labels_only {
                            ready.text = None;
                        }
                        *observed = Some(stamp);
                        return Ok(ready);
                    }
                    Err(refusal) if !labels_only || refusal == Refusal::Indexing => {
                        *observed = Some(stamp);
                        return Err(refusal);
                    }
                    Err(_) => {}
                }
            }
            let result = self.read_uncached(path, labels_only, cancelled.clone(), observed);
            if result == Err(Refusal::NoText) && self.ocr.is_some() {
                index.enqueue(path, cancelled)?;
                return Err(Refusal::Indexing);
            }
            return result;
        }
        self.read_uncached(path, labels_only, cancelled, observed)
    }

    fn read_uncached(
        &self,
        path: &Path,
        labels_only: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        observed: &mut Option<PdfStamp>,
    ) -> Result<PdfDocument, Refusal> {
        let ask = if labels_only { Ask::Labels } else { Ask::Text };
        let (answer, before, stamp) = self.exchange(path, ask, cancelled)?;
        *observed = stamp;
        Self::checked_read(answer, &before, labels_only)
    }

    fn ocr_page(&self, pdf: LocalPdf, page: u32) -> Result<String, Refusal> {
        self.recognize(PdfInput::File(pdf.file), page, &|| false)
    }

    /// Reader jobs use the same immutable bytes and cancellation as the renderer.
    pub fn recognize_snapshot(
        &self,
        bytes: Arc<Vec<u8>>,
        page: u32,
        stop: &dyn Fn() -> bool,
    ) -> Result<String, Refusal> {
        self.recognize(PdfInput::Snapshot(bytes), page, stop)
    }

    pub fn snapshot_details(&self, bytes: Arc<Vec<u8>>, stop: &dyn Fn() -> bool) -> Result<PdfDetails, Refusal> {
        match self.run(PdfInput::Snapshot(bytes), Ask::Details, Instant::now(), stop)? {
            Answer::Details(said) => checked_details(*said),
            Answer::Read(_) => Err(Refusal::Damaged),
            Answer::Refused(refusal) => Err(child_refusal(refusal)),
        }
    }

    /// Extract exactly the bytes whose fingerprint search checked.
    pub fn snapshot_text(&self, bytes: Arc<Vec<u8>>, stop: &dyn Fn() -> bool) -> Result<Vec<String>, Refusal> {
        self.snapshot_document(bytes, stop)?.text.ok_or(Refusal::NoText)
    }

    /// Read text and printed labels together, without consulting or populating the index.
    pub fn snapshot_document(&self, bytes: Arc<Vec<u8>>, stop: &dyn Fn() -> bool) -> Result<PdfDocument, Refusal> {
        let reply = self.run(PdfInput::Snapshot(bytes), Ask::Text, Instant::now(), stop)?;
        Self::checked_read(reply, "", false)
    }

    pub fn snapshot_labels(&self, bytes: Arc<Vec<u8>>, stop: &dyn Fn() -> bool) -> Result<PdfDocument, Refusal> {
        let reply = self.run(PdfInput::Snapshot(bytes), Ask::Labels, Instant::now(), stop)?;
        Self::checked_read(reply, "", true)
    }

    fn recognize(&self, input: PdfInput, page: u32, stop: &dyn Fn() -> bool) -> Result<String, Refusal> {
        match self.run(input, Ask::Ocr(page), Instant::now(), stop)? {
            Answer::Read(found) if found.pages == 1 && found.labels.is_none() => {
                let [text]: [String; 1] = found
                    .text
                    .ok_or(Refusal::Damaged)?
                    .try_into()
                    .map_err(|_| Refusal::Damaged)?;
                Ok(text)
            }
            Answer::Refused(Refusal::NoText) => Ok(String::new()),
            Answer::Refused(Refusal::Unavailable) => Err(Refusal::Unavailable),
            _ => Err(Refusal::Damaged),
        }
    }

    fn checked_read(answer: Answer, before: &str, labels_only: bool) -> Result<PdfDocument, Refusal> {
        let mut document = match answer {
            Answer::Read(extracted) => checked(extracted, labels_only)?,
            Answer::Details(_) => return Err(Refusal::Damaged),
            Answer::Refused(refusal) => return Err(child_refusal(refusal)),
        };
        document.revision = Fingerprint::of_bytes(format!("{before}:{}", document.revision.as_str()).as_bytes());
        Ok(document)
    }

    /// Freeze the bounded PDF bytes for an explicitly requested local attachment.
    pub fn attachment_bytes(path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Vec<u8>, Refusal> {
        Self::attachment_snapshot(path, cancelled).map(|(_, bytes)| bytes)
    }

    /// The stamp lets a preview bind the snapshot to the exact file it selected.
    pub fn attachment_snapshot(
        path: &Path,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<(PdfStamp, Vec<u8>), Refusal> {
        Self::bounded_snapshot(path, MAX_FILE_BYTES, cancelled, DEADLINE)
    }

    fn bounded_snapshot(
        path: &Path,
        max_bytes: u64,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        deadline: Duration,
    ) -> Result<(PdfStamp, Vec<u8>), Refusal> {
        use crate::zotero_local::closed::with_local_file;
        let stop = cancelled.clone();
        let started = Instant::now();
        with_local_file(path, cancelled, deadline, move |mut file| {
            whole(&mut file, max_bytes, &|| stop() || started.elapsed() >= deadline)
        })?
        .ok_or(Refusal::Missing)?
    }

    /// Freeze the bytes of an explicitly requested local attachment of any
    /// type: a regular local file, never a link, of at most `max_bytes`.
    #[allow(
        clippy::disallowed_methods,
        reason = "Opened-handle checks run inside the bounded local-file I/O owner."
    )]
    pub fn any_attachment_bytes(
        path: &Path,
        max_bytes: u64,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<u8>, Refusal> {
        use crate::zotero_local::closed::{unlinked_file_identity, with_local_file};
        let stop = cancelled.clone();
        let started = Instant::now();
        with_local_file(path, cancelled, DEADLINE, move |mut file| {
            let metadata = file.metadata().map_err(|_| Refusal::NotLocal)?;
            if metadata.len() > max_bytes.min(MAX_FILE_BYTES) {
                return Err(Refusal::TooLarge);
            }
            unlinked_file_identity(&file, &metadata).ok_or(Refusal::NotLocal)?;
            read_exact_size(&mut file, metadata.len(), &|| stop() || started.elapsed() >= DEADLINE)
        })?
        .ok_or(Refusal::Missing)?
    }

    /// What the PDF at `path` says about itself.
    pub fn details(&self, path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<PdfDetails, Refusal> {
        let (answer, before, _) = self.exchange(path, Ask::Details, cancelled)?;
        let mut details = match answer {
            Answer::Details(said) => checked_details(*said)?,
            Answer::Read(_) => return Err(Refusal::Damaged),
            Answer::Refused(refusal) => return Err(child_refusal(refusal)),
        };
        details.revision = Fingerprint::of_bytes(format!("{before}:{}", details.revision.as_str()).as_bytes());
        Ok(details)
    }

    /// The child's answer about the file at `path`, opened under the reader's
    /// rules, and the file's stamp, which held while the child read it.
    fn exchange(
        &self,
        path: &Path,
        ask: Ask,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<(Answer, String, Option<PdfStamp>), Refusal> {
        use crate::zotero_local::closed::with_local_file;
        let started = Instant::now();
        let reader = self.clone();
        let stop = cancelled.clone();
        with_local_file(path, cancelled, self.deadline, move |mut file| {
            let metadata = checked_metadata(&mut file)?;
            let before = version(&metadata);
            let stamp = handle_stamp(&file, &metadata);
            let answer = reader.run(
                PdfInput::File(file.try_clone().map_err(|_| Refusal::NotLocal)?),
                ask,
                started,
                &*stop,
            )?;
            // A file changed while parsing cannot publish what was read.
            if version(&checked_metadata(&mut file)?) != before {
                return Err(Refusal::NotLocal);
            }
            Ok((answer, format!("{before:?}"), stamp))
        })?
        .ok_or(Refusal::Missing)?
    }

    fn run(
        &self,
        input: PdfInput,
        ask: Ask,
        started: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Answer, Refusal> {
        let bytes = self.run_raw(input, ask, started, cancelled)?;
        serde_json::from_slice(&bytes).map_err(|_| Refusal::Damaged)
    }

    /// The child's standard output, unread.
    fn run_raw(
        &self,
        input: PdfInput,
        ask: Ask,
        started: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, Refusal> {
        let budget = match ask {
            Ask::Ocr(_) => OCR_DEADLINE,
            _ => self.deadline,
        };
        let deadline = started + budget;
        if cancelled() || Instant::now() >= deadline {
            return Err(Refusal::TimedOut);
        }
        let mut command = if matches!(ask, Ask::Ocr(_) | Ask::Image { .. }) {
            Command::new(self.ocr.as_ref().ok_or(Refusal::Unavailable)?)
        } else {
            let mut command = Command::new(&self.program);
            command.arg(CHILD_ARGUMENT);
            command
        };
        match ask {
            Ask::Text => {}
            Ask::Labels => {
                command.arg(LABELS_ONLY);
            }
            Ask::Details => {
                command.arg(DETAILS);
            }
            Ask::Ocr(page) => {
                command.arg(page.to_string());
            }
            Ask::Image { page, width } => {
                command.arg(page.to_string()).arg(width.to_string());
            }
        }
        #[cfg(test)]
        if let Some(arguments) = &self.arguments {
            command = Command::new(&self.program);
            command.args(arguments);
        }
        // No environment: the child needs none of the person's settings,
        // tokens or paths. Windows needs its system folder to start a process.
        command.env_clear();
        if let Some(library) = &self.library {
            command.env("IBIS_PDFIUM", library);
        }
        #[cfg(target_os = "linux")]
        if matches!(ask, Ask::Ocr(_)) {
            command.env("IBIS_OCR_LANGUAGE", &self.ocr_language);
        }
        #[cfg(windows)]
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        // Also close descriptors a native caller left inheritable. On Windows
        // std::process uses PROC_THREAD_ATTRIBUTE_HANDLE_LIST for stdio, so
        // other inheritable handles are excluded by CreateProcess itself.
        #[cfg(unix)]
        inheritance::restrict(&mut command).map_err(|_| Refusal::Unavailable)?;
        ceiling::Ceiling::prepare(&mut command);
        let (stdin, snapshot) = match input {
            PdfInput::File(file) => (Stdio::from(file), None),
            PdfInput::Snapshot(bytes) => (Stdio::piped(), Some(bytes)),
        };
        let mut child = command
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Refusal::Unavailable)?;
        let ceiling = match ceiling::Ceiling::start(&child, Some(self.memory)) {
            Ok(ceiling) => ceiling,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Refusal::Unavailable);
            }
        };
        let writer = if let Some(bytes) = snapshot {
            use std::io::Write;
            let writer = child.stdin.take().and_then(|mut stdin| {
                std::thread::Builder::new()
                    .name("ibis-pdf-input".into())
                    .spawn(move || stdin.write_all(&bytes))
                    .ok()
            });
            if writer.is_none() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Refusal::Unavailable);
            }
            writer
        } else {
            None
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            return Err(Refusal::Unavailable);
        };
        // Read while waiting, so a full pipe cannot stall the child.
        let reader = std::thread::Builder::new()
            .name("ibis-pdf-answer".into())
            .spawn(move || {
                let mut bytes = Vec::new();
                stdout.take(MAX_ANSWER_BYTES + 1).read_to_end(&mut bytes).map(|_| bytes)
            });
        let Ok(reader) = reader else {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            return Err(Refusal::Unavailable);
        };
        let status = loop {
            if cancelled() || Instant::now() >= deadline {
                break Err(Refusal::TimedOut);
            }
            if ceiling.exceeded(&child) {
                break Err(Refusal::TooLarge);
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break Err(Refusal::Damaged),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // The child has exited, so its pipe is closed and the reader ends.
        let bytes = reader.join().ok().and_then(Result::ok);
        let write_ok = writer.is_none_or(|writer| writer.join().is_ok_and(|result| result.is_ok()));
        if !status?.success() {
            // On Windows a refused commit ends the child before a sample.
            return Err(if ceiling.was_exceeded() {
                Refusal::TooLarge
            } else {
                Refusal::Damaged
            });
        }
        if !write_ok {
            return Err(Refusal::Damaged);
        }
        let bytes = bytes.ok_or(Refusal::Damaged)?;
        if bytes.len() as u64 > MAX_ANSWER_BYTES {
            return Err(Refusal::TooLarge);
        }
        Ok(bytes)
    }
}

/// A PDF opened under the reader's rules, to be copied whole: a regular,
/// resident local file reached without following a link, at most 256 MiB,
/// starting as a PDF does. [`LocalPdf::open_any`] takes a file of any type
/// under the same rules.
pub struct LocalPdf {
    file: std::fs::File,
    stamp: PdfStamp,
    pdf: bool,
    document: bool,
}
impl std::fmt::Debug for LocalPdf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LocalPdf {{ bytes: {}, private }}", self.stamp.bytes)
    }
}

impl LocalPdf {
    /// Open the PDF at `path` as [`PdfReader::read`] opens it.
    pub fn open(path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Self, Refusal> {
        Self::opened(path, cancelled, true)
    }

    /// Open the attachment file at `path`, of any type, as [`Self::open`]
    /// opens a PDF.
    pub fn open_any(path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Self, Refusal> {
        Self::opened(path, cancelled, false)
    }

    fn opened(path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>, pdf: bool) -> Result<Self, Refusal> {
        use crate::zotero_local::closed::with_local_file;
        let document = crate::file::document_extension(path);
        with_local_file(path, cancelled, DEADLINE, move |mut file| {
            let metadata = if pdf {
                checked_metadata(&mut file)?
            } else {
                sized_metadata(&file)?
            };
            let stamp = handle_stamp(&file, &metadata).ok_or(Refusal::NotLocal)?;
            #[cfg(unix)]
            let document = {
                use std::os::unix::fs::PermissionsExt;
                document && metadata.permissions().mode() & 0o111 == 0
            };
            Ok(Self {
                file,
                stamp,
                pdf,
                document,
            })
        })?
        .ok_or(Refusal::Missing)?
    }

    /// Only a document, never an executable marked as one, may be handed
    /// to the system for opening from the attachment chooser.
    pub fn can_open_as_document(&self) -> bool {
        self.document
    }

    /// Identity and version to compare if the path is reopened.
    pub fn stamp(&self) -> PdfStamp {
        self.stamp
    }

    /// The bytes of the file at `path` while it is still the one `expected`
    /// names, else [`Refusal::Missing`]. Checking and reading share the bounded
    /// worker that opens it, so they never fetch a cloud file.
    pub fn bytes_at(
        path: &Path,
        expected: PdfStamp,
        max_bytes: u64,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<u8>, Refusal> {
        use crate::zotero_local::closed::with_local_file;
        if expected.bytes > max_bytes {
            return Err(Refusal::TooLarge);
        }
        let stop = cancelled.clone();
        let started = Instant::now();
        with_local_file(path, cancelled, DEADLINE, move |mut file| {
            if stamp_of(&mut file, false)? != expected {
                return Err(Refusal::Missing);
            }
            let bytes = read_exact_size(&mut file, expected.bytes, &|| stop() || started.elapsed() >= DEADLINE)?;
            if stamp_of(&mut file, false)? != expected {
                return Err(Refusal::Missing);
            }
            Ok(bytes)
        })?
        .ok_or(Refusal::Missing)?
    }

    /// Copy the bytes it held when opened to `out`; a file that changed
    /// meanwhile is refused, and `out` may then hold part of it.
    pub fn copy_to(mut self, out: &mut impl std::io::Write) -> Result<u64, Refusal> {
        self.file.rewind().map_err(|_| Refusal::NotLocal)?;
        let copied = std::io::copy(&mut (&mut self.file).take(self.stamp.bytes), out).map_err(|_| Refusal::NotLocal)?;
        if copied != self.stamp.bytes || stamp_of(&mut self.file, self.pdf)? != self.stamp {
            return Err(Refusal::NotLocal);
        }
        Ok(copied)
    }
}

/// All of an open PDF's bytes, and its stamp, which held while they were read.
fn whole(file: &mut std::fs::File, max_bytes: u64, stop: &dyn Fn() -> bool) -> Result<(PdfStamp, Vec<u8>), Refusal> {
    let before = stamp_of(file, true)?;
    if before.bytes > max_bytes {
        return Err(Refusal::TooLarge);
    }
    let bytes = read_exact_size(file, before.bytes, stop)?;
    if stamp_of(file, true)? != before {
        return Err(Refusal::NotLocal);
    }
    Ok((before, bytes))
}

/// Read exactly the observed size, checking cancellation between chunks.
fn read_exact_size(file: &mut std::fs::File, size: u64, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, Refusal> {
    let capacity = usize::try_from(size).map_err(|_| Refusal::TooLarge)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).map_err(|_| Refusal::TooLarge)?;
    let mut remaining = file.take(size);
    let mut chunk = [0; 64 * 1024];
    loop {
        if stop() {
            return Err(Refusal::TimedOut);
        }
        let count = remaining.read(&mut chunk).map_err(|_| Refusal::NotLocal)?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    if bytes.len() as u64 != size {
        return Err(Refusal::NotLocal);
    }
    Ok(bytes)
}

/// A selected attachment must still be the same file with the same contents.
/// A stamp alone cannot detect edits that restore the modification time.
#[derive(PartialEq, Eq)]
pub struct PdfRevision {
    stamp: PdfStamp,
    content: Fingerprint,
}

impl std::fmt::Debug for PdfRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfRevision { private }")
    }
}

impl PdfRevision {
    /// Stream the file once for an explicit attachment id, independently of
    /// whether a text or label extractor is available.
    pub(crate) fn read(path: &Path, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Self, Refusal> {
        use crate::zotero_local::closed::with_local_file;
        let stop = cancelled.clone();
        let started = Instant::now();
        with_local_file(path, cancelled, DEADLINE, move |mut file| {
            let stamp = stamp_of(&mut file, true)?;
            let mut input = (&mut file).take(stamp.bytes);
            let content = Self::digest(&mut input, &|| stop() || started.elapsed() >= DEADLINE)?;
            if input.limit() != 0 || stamp_of(&mut file, true)? != stamp {
                return Err(Refusal::NotLocal);
            }
            Ok(Self { stamp, content })
        })?
        .ok_or(Refusal::Missing)?
    }

    fn digest(input: impl Read, stop: &dyn Fn() -> bool) -> Result<Fingerprint, Refusal> {
        Fingerprint::of_reader(input, stop).map_err(|error| match error.kind() {
            std::io::ErrorKind::Interrupted => Refusal::TimedOut,
            _ => Refusal::NotLocal,
        })
    }

    pub(crate) fn stamp(&self) -> PdfStamp {
        self.stamp
    }

    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::of_bytes(format!("{}:{}", self.stamp.fingerprint().as_str(), self.content.as_str()).as_bytes())
    }

    /// Check a Reader snapshot without hashing the displayed bytes twice.
    pub fn matches_snapshot(&self, stamp: PdfStamp, content: &Fingerprint) -> bool {
        self.stamp == stamp && &self.content == content
    }

    /// Freeze and verify the exact bytes for a page or whole-file response.
    /// None means the selected attachment has since changed.
    pub fn bytes(
        &self,
        path: &Path,
        max_bytes: u64,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Option<Vec<u8>>, Refusal> {
        self.verified_bytes(path, max_bytes, cancelled, DEADLINE)
    }

    fn verified_bytes(
        &self,
        path: &Path,
        max_bytes: u64,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        deadline: Duration,
    ) -> Result<Option<Vec<u8>>, Refusal> {
        let started = Instant::now();
        let (stamp, bytes) = PdfReader::bounded_snapshot(path, max_bytes, cancelled.clone(), deadline)?;
        if stamp != self.stamp {
            return Ok(None);
        }
        let content = Self::digest(bytes.as_slice(), &|| cancelled() || started.elapsed() >= deadline)?;
        Ok((content == self.content).then_some(bytes))
    }
}

/// Identity, size and modification time from a validated PDF handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfStamp {
    identity: [u64; 2],
    bytes: u64,
    modified: std::time::SystemTime,
}

impl PdfStamp {
    /// The PDF's byte length when opened.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Includes the full modification time, even for files older than the Unix epoch.
    pub fn fingerprint(&self) -> Fingerprint {
        let [volume, file] = self.identity;
        let (sign, offset) = match self.modified.duration_since(std::time::UNIX_EPOCH) {
            Ok(after) => ("", after),
            Err(before) => ("-", before.duration()),
        };
        Fingerprint::of_bytes(format!("{volume}:{file}:{}:{sign}{}", self.bytes, offset.as_nanos()).as_bytes())
    }
}

/// The open reader's size and modification time, preserving the revision
/// used by the reader's attachment IDs.
fn version(metadata: &std::fs::Metadata) -> (u64, Option<std::time::SystemTime>) {
    (metadata.len(), metadata.modified().ok())
}

fn stamp_of(file: &mut std::fs::File, pdf: bool) -> Result<PdfStamp, Refusal> {
    let metadata = if pdf {
        checked_metadata(file)?
    } else {
        sized_metadata(file)?
    };
    handle_stamp(file, &metadata).ok_or(Refusal::NotLocal)
}

fn handle_stamp(file: &std::fs::File, metadata: &std::fs::Metadata) -> Option<PdfStamp> {
    Some(PdfStamp {
        identity: crate::zotero_local::closed::unlinked_file_identity(file, metadata)?,
        bytes: metadata.len(),
        modified: metadata.modified().ok()?,
    })
}

/// The open file's metadata, within the size bound.
#[allow(
    clippy::disallowed_methods,
    reason = "Opened-handle checks run inside the bounded local-file I/O owner."
)]
fn sized_metadata(file: &std::fs::File) -> Result<std::fs::Metadata, Refusal> {
    let metadata = file.metadata().map_err(|_| Refusal::NotLocal)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    Ok(metadata)
}

/// Verify the open file as a PDF within the size bound.
fn checked_metadata(file: &mut std::fs::File) -> Result<std::fs::Metadata, Refusal> {
    let metadata = sized_metadata(file)?;
    let mut start = Vec::with_capacity(MARK_WITHIN);
    file.rewind().map_err(|_| Refusal::NotLocal)?;
    (&mut *file)
        .take(MARK_WITHIN as u64)
        .read_to_end(&mut start)
        .map_err(|_| Refusal::NotLocal)?;
    file.rewind().map_err(|_| Refusal::NotLocal)?;
    if !has_mark(&start) {
        return Err(Refusal::NotPdf);
    }
    Ok(metadata)
}

/// Whether `%PDF-` starts within the first [`MARK_WITHIN`] bytes.
pub fn has_mark(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(MARK_WITHIN)]
        .windows(5)
        .any(|window| window == b"%PDF-")
}

/// The child's answer once it holds what was asked, within every bound.
pub fn checked(extracted: Extracted, labels_only: bool) -> Result<PdfDocument, Refusal> {
    let pages = extracted.pages;
    let count = usize::try_from(pages).map_err(|_| Refusal::TooLarge)?;
    if pages > MAX_PAGES {
        return Err(Refusal::TooLarge);
    }
    if pages == 0
        || extracted.labels.as_ref().is_some_and(|labels| labels.len() != count)
        || extracted.text.as_ref().is_some_and(|text| text.len() != count)
        || extracted.text.is_some() == labels_only
    {
        return Err(Refusal::Damaged);
    }
    if extracted
        .text
        .iter()
        .flatten()
        .try_fold(0usize, |total, page| total.checked_add(page.len()))
        .is_none_or(|total| total > MAX_TEXT_BYTES)
    {
        return Err(Refusal::TooLarge);
    }
    let revision = Fingerprint::of_bytes(&serde_json::to_vec(&extracted).map_err(|_| Refusal::Damaged)?);
    Ok(PdfDocument {
        revision,
        pages,
        // A tree with no citable label says nothing a citation can use.
        labels: extracted
            .labels
            .map(citable_labels)
            .filter(|labels| labels.iter().any(Option::is_some)),
        text: extracted.text,
    })
}

/// Labels a citation may carry: each must be citable, and a label two pages
/// share names neither (Ibis asks rather than chooses).
fn citable_labels(labels: Vec<Option<String>>) -> Vec<Option<String>> {
    let labels: Vec<Option<String>> = labels
        .into_iter()
        .map(|label| label.and_then(|label| citable_label(&label)))
        .collect();
    let mut seen = std::collections::BTreeMap::<&str, usize>::new();
    for label in labels.iter().flatten() {
        *seen.entry(label).or_default() += 1;
    }
    let repeated: std::collections::BTreeSet<String> = seen
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(label, _)| label.to_owned())
        .collect();
    labels
        .into_iter()
        .map(|label| label.filter(|label| !repeated.contains(label)))
        .collect()
}

/// `label` in NFC when a citation may carry it: 1 to 16 letters, digits,
/// `-` or `.`. Anything else is unknown.
pub fn citable_label(label: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let label: String = label.nfc().collect();
    let count = label.chars().count();
    ((1..=MAX_LABEL_CHARS).contains(&count)
        && label
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '.')))
    .then_some(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_handle_stamp_preserves_both_sides_of_the_epoch() {
        let epoch = std::time::UNIX_EPOCH;
        let tick = Duration::from_nanos(100);
        let stamp = PdfStamp {
            identity: [1, 2],
            bytes: 42,
            modified: epoch - tick,
        };
        for modified in [epoch - tick * 2, epoch, epoch + tick] {
            assert_ne!(stamp.fingerprint(), PdfStamp { modified, ..stamp }.fingerprint());
        }
    }

    #[test]
    fn bytes_are_read_only_from_the_file_that_was_opened() {
        let folder = tempfile::tempdir().unwrap();
        let path = crate::plain_path(&folder.path().canonicalize().unwrap()).join("notes.txt");
        std::fs::write(&path, "Invented tides.").unwrap();
        let go: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(|| false);
        let stamp = LocalPdf::open_any(&path, go.clone()).unwrap().stamp();
        let read = |max, stop| LocalPdf::bytes_at(&path, stamp, max, stop);
        assert_eq!(read(15, go.clone()).unwrap(), b"Invented tides.");
        assert_eq!(read(14, go.clone()).err(), Some(Refusal::TooLarge));
        assert_eq!(read(15, Arc::new(|| true)).err(), Some(Refusal::TimedOut));
        std::fs::write(&path, "Another edition of the tides.").unwrap();
        assert_eq!(read(100, go.clone()).err(), Some(Refusal::Missing));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read(100, go).err(), Some(Refusal::Missing));
    }

    fn extracted(pages: u32, labels: Option<Vec<Option<&str>>>, text: Option<Vec<&str>>) -> Extracted {
        Extracted {
            pages,
            labels: labels.map(|labels| labels.into_iter().map(|label| label.map(str::to_owned)).collect()),
            text: text.map(|text| text.into_iter().map(str::to_owned).collect()),
        }
    }

    #[test]
    fn an_answer_that_breaks_a_bound_is_refused() {
        assert_eq!(checked(extracted(0, None, Some(vec![])), false), Err(Refusal::Damaged));
        assert_eq!(
            checked(extracted(MAX_PAGES + 1, None, None), true),
            Err(Refusal::TooLarge)
        );
        assert_eq!(
            checked(extracted(2, None, Some(vec!["one"])), false),
            Err(Refusal::Damaged)
        );
        assert_eq!(
            checked(extracted(2, Some(vec![Some("1")]), None), true),
            Err(Refusal::Damaged)
        );
        // Text where only labels were asked for, or none where text was.
        assert_eq!(
            checked(extracted(1, None, Some(vec!["one"])), true),
            Err(Refusal::Damaged)
        );
        assert_eq!(checked(extracted(1, None, None), false), Err(Refusal::Damaged));
        let large = "x".repeat(MAX_TEXT_BYTES / 2 + 1);
        assert_eq!(
            checked(extracted(2, None, Some(vec![&large, &large])), false),
            Err(Refusal::TooLarge)
        );
        assert!(checked(extracted(1, None, Some(vec!["one"])), false).is_ok());
    }

    #[test]
    fn files_that_are_not_plain_local_pdfs_are_refused_before_any_child_starts() {
        let reader = PdfReader::new(PathBuf::from("/invented/no-such-ibis"));
        let folder = tempfile::tempdir().unwrap();
        // The test's own folder may sit under a system link (macOS /var).
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        let path = |name: &str| root.join(name);
        assert_eq!(
            reader.read(&path("absent.pdf"), false, Arc::new(|| false)),
            Err(Refusal::Missing)
        );
        std::fs::write(path("notes.pdf"), "Invented plain text, not a PDF.").unwrap();
        assert_eq!(
            reader.read(&path("notes.pdf"), false, Arc::new(|| false)),
            Err(Refusal::NotPdf)
        );
        std::fs::create_dir(path("folder.pdf")).unwrap();
        assert_eq!(
            reader.read(&path("folder.pdf"), false, Arc::new(|| false)),
            Err(Refusal::NotLocal)
        );
        let large = std::fs::File::create(path("large.pdf")).unwrap();
        large.set_len(MAX_FILE_BYTES + 1).unwrap();
        assert_eq!(
            reader.read(&path("large.pdf"), false, Arc::new(|| false)),
            Err(Refusal::TooLarge)
        );
        #[cfg(unix)]
        {
            std::fs::write(path("real.pdf"), "%PDF-1.7\n").unwrap();
            std::os::unix::fs::symlink(path("real.pdf"), path("link.pdf")).unwrap();
            assert_eq!(
                reader.read(&path("link.pdf"), false, Arc::new(|| false)),
                Err(Refusal::NotLocal)
            );
        }
        #[cfg(unix)]
        {
            let directory = path("nested");
            std::fs::create_dir(&directory).unwrap();
            std::fs::write(directory.join("real.pdf"), "%PDF-1.7\n").unwrap();
            let link = path("linked-directory");
            std::os::unix::fs::symlink(directory, &link).unwrap();
            assert_eq!(
                reader.read(&link.join("real.pdf"), false, Arc::new(|| false)),
                Err(Refusal::NotLocal)
            );
            // A real parent-directory component remains usable.
            assert_eq!(
                reader.read(&path("nested/../real.pdf"), false, Arc::new(|| false)),
                Err(Refusal::Unavailable)
            );
            // No link may be hidden by a following parent component.
            assert_eq!(
                reader.read(&link.join("../real.pdf"), false, Arc::new(|| false)),
                Err(Refusal::NotLocal)
            );
        }
        // A real PDF start reaches the child, which is missing here.
        std::fs::write(path("start.pdf"), "%PDF-1.7\n").unwrap();
        assert_eq!(
            reader.read(&path("start.pdf"), false, Arc::new(|| false)),
            Err(Refusal::Unavailable)
        );
    }

    /// Returns once the child that wrote its process id to `file` is gone. The
    /// caller is released a moment earlier; nextest ends a wait for one that stays.
    #[cfg(unix)]
    fn gone(file: &Path) {
        let pid = std::fs::read_to_string(file).unwrap().trim().parse().unwrap();
        while nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(unix)]
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "Polls only the invented child fixture's ready marker."
    )]
    fn cancelling_a_running_pdf_child_releases_the_caller_and_stops_it() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        let program = root.join("cancelled-ibis");
        // The child signals entry, then stays busy until cancellation kills it.
        std::fs::write(
            &program,
            "#!/bin/sh\necho $$ > \"$0.pid\"\n: > \"$0.ready\"\nexec sleep 600\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = root.join("invented.pdf");
        std::fs::write(&file, "%PDF-1.7\n").unwrap();
        let ready = program.with_file_name("cancelled-ibis.ready");
        let pid = program.with_file_name("cancelled-ibis.pid");
        let started = Instant::now();
        let reader = PdfReader::new(program);
        let stop = Arc::new(move || ready.exists());
        assert_eq!(reader.read(&file, false, stop), Err(Refusal::TimedOut));
        assert!(started.elapsed() < DEADLINE, "ended by the deadline, not by cancelling");
        gone(&pid);
    }

    #[cfg(unix)]
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "Polls only the invented child fixture's ready marker."
    )]
    fn cancelling_a_stalled_snapshot_input_releases_the_bytes() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        let program = root.join("stalled-ibis");
        // No read from stdin. Exec keeps one child rather than leaving a shell
        // descendant holding the pipes.
        std::fs::write(&program, "#!/bin/sh\n: > \"$0.ready\"\nexec /bin/sleep 600\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let ready = program.with_extension("ready");
        let reader = PdfReader::new(program).with_deadline(Duration::from_secs(3600));
        let bytes = Arc::new(vec![0; 4 * 1024 * 1024]);
        let started = Instant::now();
        let stop = || ready.exists() && started.elapsed() >= Duration::from_millis(100);
        let result = reader.run(PdfInput::Snapshot(bytes.clone()), Ask::Text, started, &stop);
        assert!(matches!(result, Err(Refusal::TimedOut)));
        assert_eq!(Arc::strong_count(&bytes), 1);
    }

    /// Stands in for the extractor: past a test-sized ceiling unless stopped.
    #[test]
    #[ignore = "subprocess helper; run only as a PDF reader's child"]
    fn synthetic_growing_child() {
        let mut start = Vec::new();
        let _ = std::io::stdin().take(64).read_to_end(&mut start);
        if start != b"%PDF-1.7\n%grow\n" {
            return;
        }
        // Written, so each block is resident and committed.
        let blocks: Vec<Vec<u8>> = (0..64).map(|_| vec![1u8; 16 * 1024 * 1024]).collect();
        // Longer than nextest lets a test run: only being stopped ends it in time.
        std::thread::sleep(Duration::from_secs(600));
        drop(blocks);
    }

    #[test]
    fn a_child_past_its_memory_ceiling_is_stopped_and_the_file_is_too_large() {
        let folder = tempfile::tempdir().unwrap();
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        let file = root.join("invented.pdf");
        std::fs::write(&file, "%PDF-1.7\n%grow\n").unwrap();
        let reader = PdfReader::new(std::env::current_exe().unwrap()).with_child(
            &["--exact", "pdf::tests::synthetic_growing_child", "--ignored", "--quiet"],
            128 * 1024 * 1024,
        );
        assert_eq!(reader.read(&file, false, Arc::new(|| false)), Err(Refusal::TooLarge));
    }

    #[cfg(unix)]
    #[test]
    fn a_child_past_its_deadline_is_stopped() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        let program = root.join("slow-ibis");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 600\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = root.join("invented.pdf");
        std::fs::write(&file, "%PDF-1.7\n").unwrap();
        let reader = PdfReader::new(program).with_deadline(Duration::from_millis(300));
        // `run` waits for the child, so it answers this soon only by stopping it.
        let input = PdfInput::File(std::fs::File::open(&file).unwrap());
        let result = reader.run(input, Ask::Text, Instant::now(), &|| false);
        assert!(matches!(result, Err(Refusal::TimedOut)));
    }

    #[cfg(unix)]
    #[test]
    fn a_pdf_child_cannot_read_an_inheritable_descriptor_from_the_caller() {
        use nix::fcntl::{FcntlArg, fcntl};
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let root = crate::zotero_local::closed::trusted_folder(folder.path());
        // Simulate a descriptor a native caller opened without close-on-exec.
        // Its high number is never the one sh reads its own script from.
        let private = fcntl(tempfile::tempfile().unwrap(), FcntlArg::F_DUPFD(100)).unwrap();
        let program = root.join("isolated-ibis");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nif [ -r /dev/fd/{} ]; then text=leaked; else text=isolated; fi\n\
                 printf '{{\"read\":{{\"pages\":1,\"labels\":null,\"text\":[\"%s\"]}}}}' \"$text\"\n",
                private
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = root.join("invented.pdf");
        std::fs::write(&file, "%PDF-1.7\n").unwrap();
        let document = PdfReader::new(program).read(&file, false, Arc::new(|| false)).unwrap();
        assert_eq!(document.text, Some(vec!["isolated".into()]));
        nix::unistd::close(private).unwrap();
    }
}

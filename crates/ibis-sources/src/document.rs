//! A person's document for the document pipeline. The parent
//! reads the file once under the local-file rules (a regular local file,
//! never a link, network or placeholder file, within a size bound) and hands
//! its bytes to `ibis __document`, a short-lived child started through the
//! shared runner, with no path or environment. Only the child parses: its
//! readers exist only where the `documents` feature is on, which only the
//! command line enables. Answers are untrusted and checked here again.
//! The shared runner enforces the parser memory ceiling as well as the
//! deadline; Office marker and reference counts are bounded inside the child.

use crate::zotero_local::closed::with_local_file;
use ibis_core::contract::{
    Cite, DisplayRun, DocumentEntry, Locator, MAX_QUOTE_CHARS, MAX_TEXT_BYTES, Manuscript, ScanProblem, TextKind,
};
use ibis_core::syntax::manuscript::comments::Source;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The argument that makes `ibis` the document child.
pub const CHILD_ARGUMENT: &str = "__document";
/// How long opening and reading a document may take.
pub const READ_BUDGET: Duration = Duration::from_secs(10);
/// How long one request to the child may take.
pub const DEADLINE: Duration = Duration::from_secs(30);
/// The most citations, and of references in one citation, an answer may hold.
pub const MAX_CITATIONS: usize = 100_000;
const MAX_KEY_BYTES: usize = 64 * 1024;
#[cfg(feature = "documents")]
const MAX_COMMAND_BYTES: u64 = MAX_OFFICE_BYTES;
/// The largest office file read.
pub const MAX_OFFICE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ANSWER_BYTES: u64 = 2 * MAX_OFFICE_BYTES + 4 * MAX_TEXT_BYTES as u64;
const MAX_SHOWN_BYTES: usize = 4 * 80 + 3;

/// Why a document was not read: fixed reasons, never its text or path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// Nothing is at the path.
    Missing,
    /// Not a plain file on this computer.
    NotLocal,
    /// Reading did not finish in time, or was cancelled.
    TimedOut,
    /// A kind of document Ibis does not read.
    Unsupported,
    /// Over a size or count bound.
    TooLarge,
    /// Text that is not UTF-8.
    NotText,
    /// Not a valid file of its kind.
    Damaged,
    /// The document reader could not be started.
    Unavailable,
    /// Entry names that leave the archive's folder, repeated names, or a
    /// document type declaration.
    Unsafe,
    /// The replacements do not fit the document as the child read it again.
    Mismatch,
}

/// An office document's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Docx,
    Odt,
}

impl Kind {
    /// The kind a file's extension names.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "docx" => Some(Self::Docx),
            "odt" => Some(Self::Odt),
            _ => None,
        }
    }
}

/// A web page or e-book, read for its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Markup {
    Html,
    Epub,
}

/// Where a paragraph is. Only the body, tables included, is formatted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Body,
    /// A footnote or endnote.
    Note,
    /// A header or footer.
    Header,
    Comment,
    /// A text box, frame or shape.
    TextBox,
    /// Text the document does not show, such as tracked deletions.
    Hidden,
}

/// Where a marker is, as a person finds it: the part's paragraphs counted
/// from 1, the character in it from 1, and the marker as written, shortened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfficePlace {
    pub part: Part,
    pub paragraph: usize,
    pub column: usize,
    pub text: String,
}

/// One body citation of an office document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfficeCited {
    pub place: OfficePlace,
    pub narrative: bool,
    pub scan: bool,
    pub cites: Vec<Cite>,
    /// The words of a quotation just before the marker, in its paragraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OfficeIssue {
    /// Text that starts a citation but is not one.
    Marker { problem: ScanProblem },
    /// A second `[bibliography]` paragraph.
    SecondBibliography,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfficeProblem {
    pub place: OfficePlace,
    pub issue: OfficeIssue,
}

/// One citation Word or Writer keeps up to date, as Zotero and Ibis write it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCitation {
    /// In the body: of a citation in a note, where the note's number is.
    /// `text` is what the citation shows.
    pub place: OfficePlace,
    pub works: Vec<LiveWork>,
    /// The words of a quotation just before it, in its own paragraph. Of the
    /// first citation in a note that quotes nothing itself, the words just
    /// before the note's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// The words before the note's number may or may not be the ones it cites.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quote_unclear: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveWork {
    /// The addresses the document knows the reference by, its own first.
    pub uris: Vec<String>,
    pub title: String,
    /// What the document holds of the work that tells it from another.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub fields: serde_json::Map<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<Locator>,
}

/// What the child read of an office document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeScan {
    #[serde(default, skip_serializing_if = "DirectLinks::is_empty")]
    pub links: DirectLinks,
    pub kind: Kind,
    /// The body's citations, in document order.
    pub citations: Vec<OfficeCited>,
    /// The citations a word processor keeps up to date, in document order.
    pub live: Vec<LiveCitation>,
    /// What stops formatting, in document order.
    pub problems: Vec<OfficeProblem>,
    /// Markers left as they are, outside the body.
    pub left: Vec<OfficePlace>,
    /// What notes and text boxes cite, which a check reads and formatting leaves.
    #[serde(default)]
    pub aside: OfficeAside,
    /// A `[bibliography]` paragraph will hold the reference list.
    pub placed: bool,
}

/// The markers in notes and text boxes, and what is wrong with any. A live
/// citation in a note is among the body's, where the text refers to the note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeAside {
    pub citations: Vec<OfficeCited>,
    pub problems: Vec<OfficeProblem>,
}

/// A citation of an [`OfficeScan`], by its place in the scan's own lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum OfficeCitation {
    Body(usize),
    Aside(usize),
    Live(usize),
}

/// New pages for a citation's only reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageChange {
    pub citation: OfficeCitation,
    pub first: String,
    /// The last page of a range.
    pub last: Option<String>,
}

/// The whole citation as shown before and after, and the pages it then cites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedPage {
    pub before: String,
    pub after: String,
    pub locator: Locator,
}

impl OfficeScan {
    /// This scan with new locators, and without the exact words and columns a
    /// new page moves: two such scans are equal when nothing else changed.
    pub fn with_pages(mut self, changes: &[(OfficeCitation, Locator)]) -> Option<Self> {
        for (citation, locator) in changes {
            let old = match *citation {
                OfficeCitation::Body(at) => &mut self.citations.get_mut(at)?.cites.first_mut()?.locator,
                OfficeCitation::Aside(at) => &mut self.aside.citations.get_mut(at)?.cites.first_mut()?.locator,
                OfficeCitation::Live(at) => &mut self.live.get_mut(at)?.works.first_mut()?.locator,
            };
            *old = Some(locator.clone());
        }
        let places = (self.citations.iter_mut().chain(&mut self.aside.citations))
            .map(|cited| &mut cited.place)
            .chain(self.live.iter_mut().map(|cited| &mut cited.place))
            .chain((self.problems.iter_mut().chain(&mut self.aside.problems)).map(|problem| &mut problem.place))
            .chain(&mut self.left);
        for place in places {
            place.column = 0;
            place.text.clear();
        }
        Some(self)
    }
}

/// One body paragraph of an office document, as plain text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyParagraph {
    /// Its number among all the document's paragraphs, for [`AuthorityMark`].
    pub index: usize,
    pub text: String,
}

/// An office document's own words as plain text, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeText {
    pub kind: Kind,
    pub paragraphs: Vec<BodyParagraph>,
    /// Those of footnotes, endnotes and text boxes.
    pub aside: Vec<String>,
    /// Word table of authorities fields are already in the body.
    pub marked: bool,
}

/// Where a Word table of authorities entry field goes: after byte `at` of
/// paragraph `paragraph` (a [`BodyParagraph::index`]), for the authority
/// whose full citation is `text`, in Word category `category` (1 to 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorityMark {
    pub paragraph: usize,
    pub at: usize,
    pub text: String,
    pub category: u8,
    /// The authority's first mark, which carries its category.
    pub first: bool,
}

/// The bytes of the document at `path`, at most `max` of them.
pub fn read(path: &Path, max: u64, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<Vec<u8>, Refusal> {
    read_attachment(path, max, cancelled).map_err(|why| match why {
        crate::pdf::Refusal::Missing => Refusal::Missing,
        crate::pdf::Refusal::TimedOut => Refusal::TimedOut,
        crate::pdf::Refusal::TooLarge => Refusal::TooLarge,
        _ => Refusal::NotLocal,
    })
}

/// The same bounded read, with the reasons used for attachment availability.
pub fn read_attachment(
    path: &Path,
    max: u64,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Vec<u8>, crate::pdf::Refusal> {
    use crate::pdf::Refusal;
    let read = with_local_file(path, cancelled, READ_BUDGET, move |file| {
        let mut bytes = Vec::new();
        file.take(max + 1).read_to_end(&mut bytes).map(|_| bytes)
    })?
    .ok_or(Refusal::Missing)?
    .map_err(|_| Refusal::NotLocal)?;
    if read.len() as u64 > max {
        return Err(Refusal::TooLarge);
    }
    Ok(read)
}

/// The document at `path` as text: UTF-8, a leading byte-order mark dropped.
pub fn read_text(path: &Path, max: u64, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<String, Refusal> {
    let bytes = read(path, max, cancelled)?;
    let mut text = String::from_utf8(bytes).map_err(|_| Refusal::NotText)?;
    text.drain(..text.len() - without_bom(&text).len());
    Ok(text)
}

/// The document as read, even when the original bytes are kept for undo.
pub fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// What the parent asks of the child.
mod links;
pub use links::DirectLinks;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Command {
    /// Read the citations of a manuscript of this kind.
    Scan {
        kind: TextKind,
    },
    ScanComments {
        source: Source,
    },
    /// Read an office document's citations.
    ScanOffice,
    ScanOfficeLinks,
    /// Write the office document again with each body citation, in order,
    /// replaced and the reference list placed.
    WriteOffice {
        citations: Vec<Vec<DisplayRun>>,
        entries: Vec<DocumentEntry>,
        hanging_indent: bool,
    },
    /// Say what each page change would write, or that it cannot be written safely.
    ReviewPages {
        changes: Vec<PageChange>,
    },
    /// Write the office document again with these page changes and nothing else.
    WritePages {
        changes: Vec<PageChange>,
    },
    /// Read an office document's body as plain text.
    OfficeText,
    /// Read a web page's or e-book's words.
    MarkupText {
        kind: Markup,
    },
    /// Write a Word brief again with table of authorities fields.
    MarkAuthorities {
        marks: Vec<AuthorityMark>,
        table: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Answer {
    Scanned(Manuscript),
    Office(OfficeScan),
    Text(OfficeText),
    /// One for each change asked for, in order.
    Pages(Vec<Option<ChangedPage>>),
    /// A web page's or e-book's words, in reading order.
    Sections(Vec<String>),
    /// The new document's length; its bytes follow the answer's line.
    Written(u64),
    Refused(Refusal),
}

/// The request on the child's standard input: the command's length as eight
/// little-endian bytes, the command as JSON, then the document's bytes.
fn frame(command: &Command, document: &[u8]) -> Result<Vec<u8>, Refusal> {
    let json = serde_json::to_vec(command).map_err(|_| Refusal::Damaged)?;
    let mut framed = Vec::with_capacity(8 + json.len() + document.len());
    framed.extend_from_slice(&(json.len() as u64).to_le_bytes());
    framed.extend_from_slice(&json);
    framed.extend_from_slice(document);
    Ok(framed)
}

/// An answer within every bound, with places that can be in `text`.
fn checked(manuscript: Manuscript, text: &str) -> Result<Manuscript, Refusal> {
    let lines = text.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let fits = |place: &ibis_core::contract::Place| {
        (1..=lines).contains(&place.line) && place.column >= 1 && place.column <= text.len() + 1
    };
    let references: usize = manuscript.citations.iter().map(|cited| cited.cites.len()).sum();
    if manuscript.citations.len() > MAX_CITATIONS
        || references > MAX_CITATIONS
        || manuscript.problems.len() > MAX_CITATIONS
        || manuscript.unread_files.len() > MAX_CITATIONS
        || manuscript.own_keys.len() > MAX_CITATIONS
    {
        return Err(Refusal::TooLarge);
    }
    let sound = manuscript.citations.iter().all(|cited| {
        fits(&cited.place)
            && cited.end.as_ref().is_none_or(|end| fits(end) && *end > cited.place)
            && !cited.cites.is_empty()
            && cited
                .quote
                .as_ref()
                .is_none_or(|quote| quote.chars().count() <= MAX_QUOTE_CHARS && quote.len() <= text.len())
            && cited
                .cites
                .iter()
                .all(|cite| !cite.key.is_empty() && cite.key.len() <= MAX_KEY_BYTES.min(text.len()))
    }) && manuscript.problems.iter().all(|problem| fits(&problem.place))
        && manuscript.unread_files.iter().all(|file| {
            !file.is_empty() && file.len() <= MAX_KEY_BYTES.min(text.len()) && !file.chars().any(char::is_control)
        });
    if !sound {
        return Err(Refusal::Damaged);
    }
    Ok(manuscript)
}

/// An office answer within every bound.
fn checked_office(scan: OfficeScan) -> Result<OfficeScan, Refusal> {
    let typed = || scan.citations.iter().chain(&scan.aside.citations);
    let references = typed().map(|cited| cited.cites.len()).sum::<usize>()
        + scan.live.iter().map(|cited| cited.works.len()).sum::<usize>();
    if !scan.links.bounded() {
        return Err(Refusal::TooLarge);
    }
    if typed().count() + scan.live.len() > MAX_CITATIONS
        || references > MAX_CITATIONS
        || scan.problems.len() + scan.aside.problems.len() + scan.left.len() > MAX_CITATIONS
    {
        return Err(Refusal::TooLarge);
    }
    let place = |place: &OfficePlace| place.paragraph >= 1 && place.column >= 1 && place.text.len() <= MAX_SHOWN_BYTES;
    let sound = scan.citations.iter().all(|cited| cited.place.part == Part::Body)
        && typed().all(|cited| {
            place(&cited.place)
                && !cited.cites.is_empty()
                && cited
                    .cites
                    .iter()
                    .all(|cite| !cite.key.is_empty() && cite.key.len() <= MAX_KEY_BYTES)
        })
        && scan.live.iter().all(|cited| {
            let short = |text: &str| !text.is_empty() && text.len() <= MAX_KEY_BYTES;
            place(&cited.place)
                && cited.place.part == Part::Body
                && !cited.works.is_empty()
                && cited
                    .works
                    .iter()
                    .all(|work| !work.uris.is_empty() && work.uris.iter().all(|uri| short(uri)) && short(&work.title))
        })
        && (scan.problems.iter().chain(&scan.aside.problems)).all(|problem| place(&problem.place))
        && scan.left.iter().all(place);
    if !sound {
        return Err(Refusal::Damaged);
    }
    Ok(scan)
}

/// Reads documents through `ibis __document`.
#[derive(Clone)]
pub struct DocumentReader {
    how: How,
}

#[derive(Clone)]
enum How {
    Child(PathBuf),
    /// Tests and the child itself: the readers in this process.
    #[cfg(feature = "documents")]
    InProcess,
}

impl std::fmt::Debug for DocumentReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DocumentReader { private }")
    }
}

impl DocumentReader {
    /// Start `program` (an `ibis` executable) as the child for each document.
    pub fn new(program: PathBuf) -> Self {
        Self {
            how: How::Child(program),
        }
    }

    /// Read in this process, for tests: never for a person's file in the app.
    #[cfg(feature = "documents")]
    pub fn in_process() -> Self {
        Self { how: How::InProcess }
    }

    /// The citations of `text`, a manuscript of `kind`.
    pub fn scan_text(&self, kind: TextKind, text: &str, cancelled: &dyn Fn() -> bool) -> Result<Manuscript, Refusal> {
        self.scan_with(Command::Scan { kind }, text, cancelled)
    }

    pub fn scan_comments(
        &self,
        source: Source,
        text: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Manuscript, Refusal> {
        self.scan_with(Command::ScanComments { source }, text, cancelled)
    }

    fn scan_with(&self, command: Command, text: &str, cancelled: &dyn Fn() -> bool) -> Result<Manuscript, Refusal> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        match self.ask(&command, text.as_bytes(), cancelled)? {
            (Answer::Scanned(manuscript), rest) if rest.is_empty() => checked(manuscript, text),
            _ => Err(Refusal::Damaged),
        }
    }

    /// The citations of an office document's bytes.
    pub fn scan_office(&self, document: &[u8], cancelled: &dyn Fn() -> bool) -> Result<OfficeScan, Refusal> {
        self.scan_office_with(Command::ScanOffice, document, cancelled)
    }

    pub fn scan_office_links(&self, document: &[u8], cancelled: &dyn Fn() -> bool) -> Result<OfficeScan, Refusal> {
        self.scan_office_with(Command::ScanOfficeLinks, document, cancelled)
    }

    fn scan_office_with(
        &self,
        command: Command,
        document: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<OfficeScan, Refusal> {
        match self.ask(&command, document, cancelled)? {
            (Answer::Office(scan), rest) if rest.is_empty() => checked_office(scan),
            _ => Err(Refusal::Damaged),
        }
    }

    /// The office document again, with each body citation, in order, replaced
    /// by `citations` and the reference list placed.
    pub fn write_office(
        &self,
        document: &[u8],
        citations: Vec<Vec<DisplayRun>>,
        entries: Vec<DocumentEntry>,
        hanging_indent: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, Refusal> {
        let command = Command::WriteOffice {
            citations,
            entries,
            hanging_indent,
        };
        match self.ask(&command, document, cancelled)? {
            (Answer::Written(length), rest) if rest.len() as u64 == length => Ok(rest),
            _ => Err(Refusal::Damaged),
        }
    }

    /// What each page change would write; `None` where it is not certain.
    pub fn review_pages(
        &self,
        document: &[u8],
        changes: Vec<PageChange>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<ChangedPage>>, Refusal> {
        let asked = changes.len();
        match self.ask(&Command::ReviewPages { changes }, document, cancelled)? {
            (Answer::Pages(pages), rest) if rest.is_empty() && pages.len() == asked => Ok(pages),
            _ => Err(Refusal::Damaged),
        }
    }

    /// The office document again with these page changes and nothing else.
    pub fn write_pages(
        &self,
        document: &[u8],
        changes: Vec<PageChange>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, Refusal> {
        match self.ask(&Command::WritePages { changes }, document, cancelled)? {
            (Answer::Written(length), rest) if rest.len() as u64 == length => Ok(rest),
            _ => Err(Refusal::Damaged),
        }
    }

    /// An office document's body paragraphs as plain text.
    pub fn office_text(&self, document: &[u8], cancelled: &dyn Fn() -> bool) -> Result<OfficeText, Refusal> {
        match self.ask(&Command::OfficeText, document, cancelled)? {
            (Answer::Text(text), rest) if rest.is_empty() => {
                let size: usize = text.paragraphs.iter().map(|paragraph| paragraph.text.len()).sum();
                let ordered = text.paragraphs.windows(2).all(|pair| pair[0].index < pair[1].index);
                if size > MAX_TEXT_BYTES || !ordered {
                    return Err(Refusal::Damaged);
                }
                Ok(text)
            }
            _ => Err(Refusal::Damaged),
        }
    }

    /// A web page's or e-book's words, in reading order.
    pub fn markup_text(
        &self,
        document: &[u8],
        kind: Markup,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, Refusal> {
        match self.ask(&Command::MarkupText { kind }, document, cancelled)? {
            (Answer::Sections(sections), rest) if rest.is_empty() => {
                let size: usize = sections.iter().map(String::len).sum();
                if size > MAX_TEXT_BYTES {
                    return Err(Refusal::Damaged);
                }
                Ok(sections)
            }
            _ => Err(Refusal::Damaged),
        }
    }

    /// The Word brief again with a table of authorities entry field at each
    /// mark and, where the brief asks for it, the table of `table`'s categories.
    pub fn mark_authorities(
        &self,
        document: &[u8],
        marks: Vec<AuthorityMark>,
        table: Vec<u8>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, Refusal> {
        match self.ask(&Command::MarkAuthorities { marks, table }, document, cancelled)? {
            (Answer::Written(length), rest) if rest.len() as u64 == length => Ok(rest),
            _ => Err(Refusal::Damaged),
        }
    }

    /// One request, in the child or (tests only) here, and its answer.
    fn ask(
        &self,
        command: &Command,
        document: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(Answer, Vec<u8>), Refusal> {
        if document.len() as u64 > MAX_OFFICE_BYTES {
            return Err(Refusal::TooLarge);
        }
        let answer = match &self.how {
            How::Child(program) => self.exchange(program, command, document, cancelled)?,
            #[cfg(feature = "documents")]
            How::InProcess => child::answer(command, document, cancelled),
        };
        match answer {
            // These refusals belong to the parent, never the child.
            (Answer::Refused(Refusal::Missing | Refusal::NotLocal | Refusal::Unavailable | Refusal::NotText), _) => {
                Err(Refusal::Damaged)
            }
            (Answer::Refused(refusal), _) => Err(refusal),
            answer => Ok(answer),
        }
    }

    fn exchange(
        &self,
        program: &Path,
        command: &Command,
        document: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(Answer, Vec<u8>), Refusal> {
        let framed = frame(command, document)?;
        let mut process = std::process::Command::new(program);
        process.arg(CHILD_ARGUMENT);
        let output = crate::child::run(
            process,
            &framed,
            crate::child::Limits {
                time: DEADLINE,
                stdout: MAX_ANSWER_BYTES,
                stderr: None,
                memory: Some(crate::child::MAX_MEMORY_BYTES),
            },
            cancelled,
        )
        .map_err(|failure| match failure {
            crate::child::ChildError::TimedOut => Refusal::TimedOut,
            crate::child::ChildError::TooLarge => Refusal::TooLarge,
            crate::child::ChildError::Unavailable => Refusal::Unavailable,
            crate::child::ChildError::Failed => Refusal::Damaged,
        })?;
        if !output.status.success() {
            return Err(Refusal::Damaged);
        }
        split(output.stdout)
    }
}

/// An answer line, then the bytes after it.
fn split(mut bytes: Vec<u8>) -> Result<(Answer, Vec<u8>), Refusal> {
    let line = bytes.iter().position(|byte| *byte == b'\n').ok_or(Refusal::Damaged)?;
    let answer = serde_json::from_slice(&bytes[..line]).map_err(|_| Refusal::Damaged)?;
    Ok((answer, bytes.split_off(line + 1)))
}

#[cfg(feature = "documents")]
mod office;

/// The child's side: only where the `documents` feature is on.
#[cfg(feature = "documents")]
pub mod child {
    use super::office;
    use super::*;
    use ibis_core::syntax::manuscript;
    use std::io::Write;

    /// Serve one framed request from `input`, answering on `output`.
    /// Returns the process's exit status.
    pub fn serve(mut input: impl Read, mut output: impl Write) -> u8 {
        let mut length = [0_u8; 8];
        if input.read_exact(&mut length).is_err() {
            return 2;
        }
        let length = u64::from_le_bytes(length);
        if length > MAX_COMMAND_BYTES {
            return 2;
        }
        let mut command = vec![0; length as usize];
        if input.read_exact(&mut command).is_err() {
            return 2;
        }
        let Ok(command) = serde_json::from_slice::<Command>(&command) else {
            return 2;
        };
        let mut document = Vec::new();
        if input.take(MAX_OFFICE_BYTES + 1).read_to_end(&mut document).is_err() {
            return 2;
        }
        let (answer, bytes) = answer(&command, &document, &|| false);
        let written = serde_json::to_writer(&mut output, &answer)
            .map_err(std::io::Error::from)
            .and_then(|()| output.write_all(b"\n"))
            .and_then(|()| output.write_all(&bytes))
            .and_then(|()| output.flush());
        match written {
            Ok(()) => 0,
            Err(_) => 70,
        }
    }

    fn scan(document: &[u8], read: impl FnOnce(&str) -> Manuscript) -> (Answer, Vec<u8>) {
        let answer = if document.len() > MAX_TEXT_BYTES {
            Answer::Refused(Refusal::TooLarge)
        } else if let Ok(text) = std::str::from_utf8(document) {
            Answer::Scanned(read(text))
        } else {
            Answer::Refused(Refusal::Damaged)
        };
        (answer, Vec::new())
    }

    /// The answer to one request, from the document's bytes.
    pub(super) fn answer(command: &Command, document: &[u8], stop: &dyn Fn() -> bool) -> (Answer, Vec<u8>) {
        let refused = |refusal| (Answer::Refused(refusal), Vec::new());
        if document.len() as u64 > MAX_OFFICE_BYTES {
            return refused(Refusal::TooLarge);
        }
        match command {
            Command::Scan { kind } => scan(document, |text| manuscript::scan(*kind, text, stop)),
            Command::ScanComments { source } => scan(document, |text| manuscript::comments::scan(*source, text, stop)),
            Command::ScanOffice | Command::ScanOfficeLinks => {
                let scan = if matches!(command, Command::ScanOfficeLinks) {
                    office::scan_links(document)
                } else {
                    office::scan(document)
                };
                match scan {
                    Ok(scan) => (Answer::Office(scan), Vec::new()),
                    Err(refusal) => refused(refusal),
                }
            }
            Command::WriteOffice {
                citations,
                entries,
                hanging_indent,
            } => match office::write(document, citations, entries, *hanging_indent) {
                Ok(bytes) => (Answer::Written(bytes.len() as u64), bytes),
                Err(refusal) => refused(refusal),
            },
            Command::ReviewPages { changes } => match office::review_pages(document, changes) {
                Ok(pages) => (Answer::Pages(pages), Vec::new()),
                Err(refusal) => refused(refusal),
            },
            Command::WritePages { changes } => match office::write_pages(document, changes) {
                Ok(bytes) => (Answer::Written(bytes.len() as u64), bytes),
                Err(refusal) => refused(refusal),
            },
            Command::OfficeText => match office::text(document) {
                Ok(text) => (Answer::Text(text), Vec::new()),
                Err(refusal) => refused(refusal),
            },
            Command::MarkupText { kind } => match office::markup(document, *kind) {
                Ok(sections) => (Answer::Sections(sections), Vec::new()),
                Err(refusal) => refused(refusal),
            },
            Command::MarkAuthorities { marks, table } => match office::mark_authorities(document, marks, table) {
                Ok(bytes) => (Answer::Written(bytes.len() as u64), bytes),
                Err(refusal) => refused(refusal),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never() -> Arc<dyn Fn() -> bool + Send + Sync> {
        Arc::new(|| false)
    }

    #[test]
    fn a_document_is_read_within_its_bound_and_as_text() {
        let folder = tempfile::tempdir().unwrap();
        // Resolve the test root, including macOS's /var -> /private/var alias.
        let root = crate::real_path(folder.path()).unwrap();
        let path = root.join("draft.md");
        std::fs::write(&path, "\u{feff}Lanterns [@vale2024].").unwrap();
        assert_eq!(read_text(&path, 64, never()).unwrap(), "Lanterns [@vale2024].");
        // Windows canonicalization produces a verbatim drive path.
        assert_eq!(
            read_text(&crate::real_path(&path).unwrap(), 64, never()).unwrap(),
            "Lanterns [@vale2024]."
        );
        assert_eq!(read(&path, 4, never()), Err(Refusal::TooLarge));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(read_text(&path, 64, never()), Err(Refusal::NotText));
        assert_eq!(read(&root.join("gone.md"), 64, never()), Err(Refusal::Missing));
    }

    #[cfg(unix)]
    #[test]
    fn a_document_with_a_symlinked_parent_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let root = crate::real_path(folder.path()).unwrap();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("draft.md"), "Lanterns [@vale2024].").unwrap();
        assert_eq!(
            read_text(&real.join("draft.md"), 64, never()).unwrap(),
            "Lanterns [@vale2024]."
        );
        let link = root.join("linked");
        std::os::unix::fs::symlink("real", &link).unwrap();
        assert_eq!(read_text(&link.join("draft.md"), 64, never()), Err(Refusal::NotLocal));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let root = crate::real_path(folder.path()).unwrap();
        let path = root.join("draft.md");
        std::fs::write(&path, "text").unwrap();
        let link = root.join("link.md");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(read(&link, 64, never()), Err(Refusal::NotLocal));
    }

    #[test]
    fn an_answer_that_cannot_come_from_the_text_is_refused() {
        use ibis_core::contract::{Cite, Cited, Place};
        let text = "As [@vale2024] says.";
        let cited = |key: &str, line| Cited {
            scan: false,
            place: Place {
                aside: false,
                line,
                column: 4,
            },
            end: None,
            live: None,
            narrative: false,
            cites: vec![Cite {
                key: key.into(),
                ..Cite::default()
            }],
            quote: None,
            quote_unclear: false,
        };
        let answer = |citations| Manuscript {
            citations,
            ..Manuscript::default()
        };
        assert!(checked(answer(vec![cited("vale2024", 1)]), text).is_ok());
        assert_eq!(
            checked(answer(vec![cited(&"k".repeat(64), 1)]), text),
            Err(Refusal::Damaged)
        );
        assert_eq!(checked(answer(vec![cited("vale2024", 9)]), text), Err(Refusal::Damaged));
        assert_eq!(checked(answer(vec![cited("", 1)]), text), Err(Refusal::Damaged));
        let backwards = Cited {
            end: Some(Place {
                aside: false,
                line: 1,
                column: 2,
            }),
            live: None,
            ..cited("vale2024", 1)
        };
        assert_eq!(checked(answer(vec![backwards]), text), Err(Refusal::Damaged));
    }

    #[test]
    fn a_missing_child_is_unavailable() {
        let folder = tempfile::tempdir().unwrap();
        let root = crate::real_path(folder.path()).unwrap();
        let reader = DocumentReader::new(root.join("no-such-ibis"));
        assert_eq!(
            reader.scan_text(TextKind::Markdown, "[@vale2024]", &|| false),
            Err(Refusal::Unavailable)
        );
    }

    #[cfg(feature = "documents")]
    #[test]
    fn the_child_answers_one_framed_request() {
        let request = frame(&Command::Scan { kind: TextKind::Latex }, b"\\cite{vale2024}").unwrap();
        let mut answer = Vec::new();
        assert_eq!(child::serve(&request[..], &mut answer), 0);
        let (Answer::Scanned(manuscript), _) = split(answer).unwrap() else {
            panic!()
        };
        assert_eq!(manuscript.citations[0].cites[0].key, "vale2024");
        assert_eq!(
            child::serve(&b"\x00\x00\x00\x00\x00\x10\x00\x00"[..], &mut Vec::new()),
            2
        );
    }
}

//! The document pipeline: scan → reference set → render →
//! sink. A manuscript is read once, its citations become the set of records
//! it cites, and that set is checked or written out.
//!
//! - **Check** names every citation that cannot be built: damaged markers,
//!   keys no library holds or holds twice, and, against a reference set,
//!   keys it lacks and records that changed since it was written.
//! - **Export** writes the cited records in a record format, through the same
//!   share-safe exports as `cite`. Its CSL-JSON is a reference set.
//!
//! Only the document child parses a file; this module reads its bytes under
//! the local-file rules and checks what the child answers. A text read only
//! in part says so, and never passes.

use super::error;
use super::reading::{QuoteDoubt, QuoteFound, QuoteSpan, QuotedIn};
use super::verification::ConfirmedWork;
use super::{Cancellation, Engine, State, health, select};
use crate::request::{ItemSelector, RecordsRequest};
use ibis_core::citable::CitableFields;
use ibis_core::contract::{
    CitationError, CitationForm, CitationItem, CitationRequest, CitationResult, EngineError, ErrorCode, ErrorReason,
    Fingerprint, ItemOutcome, ItemRef, LocatorTerm, OutputSpec,
};
use ibis_core::contract::{
    Cite, Cited, LibraryObject, MAX_TEXT_BYTES, Manuscript, Place, ScanFinding, ScanProblem, SnapshotObject, TextKind,
};
use ibis_core::syntax::manuscript::{bibliography_label, comments::Source};
use ibis_sources::document::Refusal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest reference set read, in bytes.
pub const MAX_SET_BYTES: u64 = 16 * 1024 * 1024;

fn csl_json_output() -> OutputSpec {
    OutputSpec::Key {
        syntax: "csl-json".into(),
        command: None,
    }
}

/// Check a manuscript's citations against the open libraries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckRequest {
    /// A manuscript, or a Python or Rust source file whose comments cite papers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<PathBuf>,
    /// Instead of `document`: the manuscript's whole text, as an editor holds
    /// it. Needs `kind`; quotations are not looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TextKind>,
    /// A reference set (a CSL-JSON file `export` wrote) the cited records
    /// must still match: a lock file for co-authors and builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<PathBuf>,
    /// With --set, show the saved revision for this exact key as written in the manuscript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<String>,
    /// Check each quotation just before a citation against the text of the
    /// cited reference's attachments, and on the cited page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quotes: bool,
    /// Also list every citation read, with where it starts and ends and its
    /// parts, so an editor can change one in place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cited: bool,
    /// With `cited`: also write each citation and the reference list as this
    /// CSL style prints them in this manuscript, for an editor to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_locale: Option<String>,
}

/// Export the records a manuscript cites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    /// Citation language for a formatted bibliography.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_locale: Option<String>,
    /// The manuscript: Markdown, Quarto, R Markdown, LaTeX, Typst, Word or OpenDocument.
    pub document: PathBuf,
    /// A record export from `outputs` or a CSL bibliography. `csl-json` writes a reference set.
    pub output: OutputSpec,
    /// The name to take for a new file. Omitted, the rendered records are returned in memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<PathBuf>,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum CheckResult {
    Checked(Box<Checked>),
    /// The manuscript or the set could not be read; nothing was checked.
    Refused {
        file: Which,
        reason: Refusal,
    },
}

/// What an export wrote.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum ExportResult {
    Exported {
        #[serde(flatten)]
        read: Read,
        /// The records, with a refusal for each the format cannot write.
        /// `None` when the manuscript cites nothing that could be found.
        records: Option<Box<CitationResult>>,
        /// A file was created at the requested destination.
        written: bool,
    },
    Refused {
        file: Which,
        reason: Refusal,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Which {
    Document,
    Set,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Checked {
    #[serde(flatten)]
    pub read: Read,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_offers: Vec<SetOffer>,
    /// Every citation read, in document order, when the request asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited: Vec<Cited>,
    /// Saved revisions by literal manuscript key, for a requested key or the citation list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub revisions: BTreeMap<String, CitedRevision>,
    /// `cited` and the reference list in the requested style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<Written>,
    /// The cited references without a PDF, when others have one. Not a
    /// problem of the document, and never told to an AI app.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_pdf: Vec<WithoutPdf>,
}

/// A cited reference that has no PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WithoutPdf {
    /// As the document names it.
    pub key: String,
    pub item: ItemRef,
}

/// What a manuscript is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ManuscriptKind {
    Markdown,
    /// Bracketed Pandoc citations in source comments.
    Comments,
    Latex,
    Typst,
    /// A Word file with Pandoc markers such as `[@key, p. 4]` in its body.
    /// Its places count the body's paragraphs as lines.
    Docx,
    /// An OpenDocument text, read as a Word file is.
    Odt,
}

impl From<TextKind> for ManuscriptKind {
    fn from(kind: TextKind) -> Self {
        match kind {
            TextKind::Markdown | TextKind::Quarto => Self::Markdown,
            TextKind::Latex => Self::Latex,
            TextKind::Typst => Self::Typst,
        }
    }
}

/// What reading a manuscript found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Read {
    pub kind: ManuscriptKind,
    /// Citations read.
    pub citations: usize,
    /// How many of them Word or Writer keeps up to date.
    pub live: usize,
    /// Different keys cited.
    pub keys: usize,
    /// Every problem, in document order, then those against the set.
    pub findings: Vec<Finding>,
    /// The whole manuscript was read. A text read only in part never passes.
    pub complete: bool,
    /// `\nocite{*}`: every entry of the bibliography counts as cited.
    pub cites_everything: bool,
    /// Included files that were not read, in document order.
    #[serde(default, skip_serializing_if = "<[String]>::is_empty")]
    pub unread_files: Box<[String]>,
    /// File names only. Checking through MCP never follows a bibliography.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bibliography: Vec<String>,
    /// Named bibliographies left out of this check. Missing keys may be in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_bibliography: Vec<String>,
}

impl Read {
    /// Nothing stops the manuscript building from these libraries.
    pub fn settled(&self) -> bool {
        self.complete
            && self
                .findings
                .iter()
                .all(|finding| matches!(finding.problem, Problem::QuotePageRange | Problem::TitleChanged))
            && self.unread_bibliography.is_empty()
    }
}

impl CheckResult {
    pub fn note_unread_bibliography(&mut self, files: &[BibliographyName]) {
        if let Self::Checked(checked) = self
            && !files.is_empty()
        {
            for file in files {
                let label = match file {
                    Ok(path) => bibliography_label(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy()),
                    Err(line) => line.clone(),
                };
                checked.read.unread_bibliography.push(label);
            }
            // A missing key may be in the part we could not read.
            checked.set_offers.clear();
            let none = checked.read.bibliography.is_empty();
            checked.read.findings.retain_mut(|finding| {
                finding.help = None;
                !(none && finding.problem == Problem::Missing)
            });
        }
    }

    pub fn settled(&self) -> bool {
        matches!(self, Self::Checked(checked) if checked.read.settled()
            && checked.revisions.values().all(|entry| entry.saved.is_some()))
    }
}

/// One problem, where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Finding {
    /// Where in the manuscript; none for a problem of the set as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// For a renamed key, the key the library uses now; for a changed title,
    /// the library's; for a mark, its words; for a case-only
    /// duplicate key in a bibliography, the second spelling; for a key several
    /// entries share, their lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// For a bibliography problem, the 1-based line in the bibliography file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    pub problem: Problem,
    /// Printed pages or ranges found for a quotation. For a beginning, only the page it starts on.
    /// For an unchecked quotation, unread PDF pages, counted from one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    /// The same pages by attached file, when files of one reference have the
    /// quotation on different pages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<QuotedFile>,
    /// For a key no library holds: the likely typo, and the references its
    /// words point to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<missing::MissingHelp>,
    /// The version, date and DOI saved in the reference set beside the
    /// library's own, when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<RevisionChange>,
}

impl Finding {
    /// Show the attachment alongside its pages only when the copies differ.
    fn quote_pages(&self, display: impl Fn(&str) -> String) -> String {
        let listed = |pages: &[String]| pages.iter().map(|page| display(page)).collect::<Vec<_>>().join(", ");
        if self.files.is_empty() {
            listed(&self.pages)
        } else {
            self.files
                .iter()
                .map(|file| {
                    if file.pages.is_empty() {
                        display(&file.title)
                    } else {
                        format!("{} ({})", listed(&file.pages), display(&file.title))
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        }
    }

    /// Describe the pages in a quotation finding. The caller supplies its
    /// own treatment of file names and the catalogue for its audience.
    pub fn quote_message(
        &self,
        display: impl Fn(&str) -> String,
        say: impl Fn(&str, &[(&str, &str)]) -> String,
    ) -> Option<String> {
        use Problem::*;
        let last = self.quote_end();
        let id = match self.problem {
            QuoteOnOtherPage => "cli-check-quote-on-other-page",
            QuotePageDiffers => "cli-check-quote-page-differs",
            QuotePageRange if last.is_some() => "check-quote-continues",
            QuotePageRange => "check-quote-page-range",
            QuotePageUnknown if !self.pages.is_empty() => "check-quote-one-label",
            QuotePageUnknown => "cli-check-quote-page-unknown",
            QuoteUnclear => "check-quote-unclear",
            QuoteBeginning if self.pages.is_empty() => "check-quote-beginning",
            QuoteBeginning => "check-quote-beginning-page",
            QuoteUnchecked if !self.pages.is_empty() => "check-quote-unread-pages",
            QuoteNotFound => "cli-check-quote-not-found",
            QuoteSimilar if self.pages.is_empty() => "check-quote-similar",
            QuoteSimilar => "check-quote-similar-pages",
            _ => return None,
        };
        let last = last.map(&display).unwrap_or_default();
        let pages = self.quote_pages(display);
        Some(say(id, &[("pages", &pages), ("last", &last)]))
    }

    /// The printed labels accepted from PDFs cannot contain an en dash.
    /// Give a specific end only when there is just one suggested range.
    fn quote_end(&self) -> Option<&str> {
        let [range] = self.pages.as_slice() else { return None };
        range.split_once('–').map(|(_, end)| end)
    }

    fn new(place: Option<Place>, key: Option<String>, problem: Problem) -> Self {
        Self {
            place,
            key,
            current: None,
            line: None,
            problem,
            pages: Vec::new(),
            files: Vec::new(),
            help: None,
            revision: None,
        }
    }
}

/// The printed pages a quotation is on in one attached file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuotedFile {
    /// The attachment's title.
    pub title: String,
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Problem {
    /// A citation opened and never closed; the rest of its paragraph is unread.
    Unclosed,
    /// A citation part with no key.
    WithoutKey,
    /// Two keys with no `;` between them.
    TwoKeys,
    /// A braced locator that is not one.
    Locator,
    /// A comment cites a page outside the reference's recorded range.
    PageOutOfRange,
    InvalidScan,
    /// A TeX conditional may change which citations are active.
    UncertainBranch,
    DamagedField,
    /// Reading stopped here: the text is too large or too tangled to read whole.
    TooLong,
    /// No open library has this key.
    Missing,
    /// Several references answer to it.
    Ambiguous,
    /// Several entries of its library share the key, so the text may mean another one.
    Duplicate,
    /// Its library entry could not be read.
    Damaged,
    /// A library was too large to read whole, so the key may be there.
    CutShort,
    /// Not a key Ibis can look up.
    Invalid,
    /// The reference set has no record for this key.
    NotInSet,
    /// The record changed since the reference set was written.
    Changed,
    /// The reference set holds this key twice, as a merge can leave it.
    TwiceInSet,
    /// The record could not be written out to compare it with the set.
    Uncompared,
    /// The key is an old name: the library now calls the reference `current`.
    Renamed,
    /// A live citation still holds an old title: the library's is `current`.
    TitleChanged,
    /// `[cite: …]` still waits for its citation; `current` is its words.
    LeftMark,
    /// A stored project key no longer identifies the item as it was pinned.
    ProjectKeyChanged,
    /// `\nocite{*}`: the export holds what is cited by key, not the whole bibliography.
    CitesEverything,
    /// The quotation's words are not in the cited reference's attachments.
    QuoteNotFound,
    /// Similar wording needs a comparison by the reader, even on the cited page.
    QuoteSimilar,
    /// The quotation is in the reference, but not on the cited page.
    QuoteOnOtherPage,
    /// Attached editions disagree about the cited page or the range to cite.
    QuotePageDiffers,
    /// The single page cited is one end of the quotation. Suggest the full range.
    QuotePageRange,
    /// The opening words were found near a page break, but the whole passage was not verified.
    QuoteBeginning,
    /// The quotation is in the reference, whose printed pages are not known,
    /// so the cited page could not be checked.
    QuotePageUnknown,
    /// No full match and at least one page or attachment could not be checked, or none was available.
    QuoteUnchecked,
    /// It is not certain which quotation the citation is for, so its page was not checked.
    QuoteUnclear,
    /// A quotation is cited without a page or other locator, which every
    /// common style asks for.
    QuoteWithoutLocator,
    /// A `.bib` library holds two keys that differ only in letter case.
    BibliographyCaseDuplicate,
    /// A `.bib` library has an entry that never closes.
    BibliographyNotClosed,
}

impl From<ScanProblem> for Problem {
    fn from(kind: ScanProblem) -> Self {
        match kind {
            ScanProblem::Unclosed => Self::Unclosed,
            ScanProblem::WithoutKey => Self::WithoutKey,
            ScanProblem::TwoKeys => Self::TwoKeys,
            ScanProblem::Locator => Self::Locator,
            ScanProblem::InvalidScan => Self::InvalidScan,
            ScanProblem::UncertainBranch => Self::UncertainBranch,
            ScanProblem::DamagedField => Self::DamagedField,
            ScanProblem::TooLong => Self::TooLong,
        }
    }
}

fn key_problem(failure: &EngineError) -> Problem {
    match (failure.code, failure.reason) {
        (_, Some(ErrorReason::AmbiguousKey)) => Problem::Ambiguous,
        (_, Some(ErrorReason::DuplicateKey)) => Problem::Duplicate,
        (_, Some(ErrorReason::DamagedEntry)) => Problem::Damaged,
        (_, Some(ErrorReason::LibraryCutShort)) => Problem::CutShort,
        (ErrorCode::NotFound, _) => Problem::Missing,
        _ => Problem::Invalid,
    }
}

fn select_cited<'a>(state: &'a State, cite: &Cite, scan: bool) -> Result<&'a SnapshotObject, EngineError> {
    let snapshot = state.index.snapshot();
    if !scan {
        // The first entry answers, but the text may mean another one.
        if state
            .libraries
            .values()
            .any(|info| info.duplicate_keys.contains_key(&cite.key))
        {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DuplicateKey));
        }
        return select(snapshot, &state.libraries, &ItemSelector::Key(cite.key.clone()));
    }
    let (origin, key) = ibis_core::syntax::scannable::scan_id(&cite.key).ok_or_else(|| error(ErrorCode::BadInput))?;
    zotero_item(state, origin, key)
}

/// The reference an open Zotero library holds under Zotero's own item key.
fn zotero_item<'a>(
    state: &'a State,
    origin: ibis_core::zotero::Library,
    key: &str,
) -> Result<&'a SnapshotObject, EngineError> {
    let snapshot = state.index.snapshot();
    let mut items = state.libraries.iter().filter_map(|(id, info)| {
        if info.kind != ibis_core::contract::LibraryKind::Zotero || info.zotero != Some(origin) {
            return None;
        }
        snapshot
            .get(&ItemRef {
                library: id.clone(),
                key: key.to_owned(),
            })
            .filter(|item| matches!(item.object, LibraryObject::Record(_)))
    });
    let selected = items.next().ok_or_else(|| error(ErrorCode::NotFound))?;
    if items.next().is_some() {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
    }
    Ok(selected)
}

pub(crate) struct ManuscriptCitations {
    pub fingerprint: Fingerprint,
    pub places: Vec<(String, usize)>,
}

/// A manuscript's kind, its citations as its markers write them, its links
/// when asked, and the citations Word or Writer keeps up to date.
type Manuscripts = (
    Fingerprint,
    ManuscriptKind,
    Manuscript,
    ibis_sources::document::DirectLinks,
    Vec<ibis_sources::document::LiveCitation>,
    Vec<BibliographyName>,
);

/// The record a citation names. `keyless`: it names it by other means than a key.
fn resolved(found: &SnapshotObject, keyless: bool) -> Result<ResolvedKey, Problem> {
    let LibraryObject::Record(record) = &found.object else {
        return Err(Problem::Invalid);
    };
    let current = match record.citation_key() {
        Ok(Some(current)) => current.to_owned(),
        _ if keyless => String::new(),
        _ => return Err(Problem::Invalid),
    };
    Ok(ResolvedKey {
        current,
        item: record.id.clone(),
        cite: found.fingerprints.cite.clone(),
    })
}

/// Add the citations Word or Writer keeps up to date, named by their
/// references' keys, or by their quoted titles, which no key looks like, when
/// no library has them. Returns what each name stands for.
/// Where a marker of a Word or OpenDocument file is.
pub(crate) fn place(place: &ibis_sources::document::OfficePlace) -> Place {
    use ibis_sources::document::Part;
    Place {
        aside: matches!(place.part, Part::Note | Part::TextBox),
        line: place.paragraph,
        column: place.column,
    }
}

fn add_live(
    state: &State,
    manuscript: &mut Manuscript,
    live: Vec<ibis_sources::document::LiveCitation>,
) -> (HashMap<String, Result<ResolvedKey, Problem>>, Vec<Finding>) {
    let mut works = HashMap::new();
    // By work, once each, where the document first cites it.
    let mut retitled = BTreeMap::new();
    let mut names: HashMap<(Vec<String>, Option<String>), String> = HashMap::new();
    for cited in live {
        let at = place(&cited.place);
        let cites = cited.works.into_iter().map(|work| {
            let held = ConfirmedWork::of(&work.fields.into());
            let found = state.cited_work(work.uris.iter().map(String::as_str));
            // Its key may be another work's by now: then this one is missing.
            let found = found.and_then(|(record, _)| held.still(record).then_some(record).ok_or(Problem::Missing));
            let missing = found.is_err().then(|| work.title.clone());
            let title = (found.as_ref().ok()).and_then(|record| new_title(&work.title, record));
            let name = names.entry((work.uris, missing)).or_insert_with_key(|(uris, _)| {
                let found = found.and_then(|record| {
                    let found = state.index.snapshot().get(&record.id).ok_or(Problem::Missing)?;
                    resolved(found, true)
                });
                let key = found.as_ref().ok().map(|found| found.current.clone());
                let mut name = key
                    .filter(|key| !key.is_empty())
                    .unwrap_or_else(|| format!("“{}”", work.title));
                // Two works never share a name here.
                let item = |found: &Result<ResolvedKey, Problem>| found.as_ref().ok().map(|found| found.item.clone());
                if (works.get(&name)).is_some_and(|other| item(other).is_none() || item(other) != item(&found)) {
                    name = format!("“{}” ({})", work.title, uris.join(", "));
                }
                works.insert(name.clone(), found);
                name
            });
            if let Some(title) = title {
                retitled.entry(name.clone()).or_insert_with(|| Finding {
                    current: Some(title),
                    ..Finding::new(Some(at), Some(name.clone()), Problem::TitleChanged)
                });
            }
            Cite {
                key: name.clone(),
                prefix: String::new(),
                locator: work.locator,
                suffix: String::new(),
                comma: false,
                suppress_author: false,
            }
        });
        manuscript.citations.push(Cited {
            cites: cites.collect(),
            place: place(&cited.place),
            end: None,
            scan: false,
            live: Some(cited.place.text),
            narrative: false,
            quote: cited.quote,
            quote_unclear: cited.quote_unclear,
        });
    }
    manuscript.citations.sort_by_key(|cited| cited.place);
    (works, retitled.into_values().collect())
}

/// The library's title, when a live citation still holds another. Markup and
/// spaces are written differently by each program, so they are no change.
fn new_title(held: &str, record: &ibis_core::contract::Record) -> Option<String> {
    let plain = |title: &str| {
        let title = ibis_core::model::strip_markup(title);
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let now = plain(record.csl.get("title")?.as_str()?);
    (!now.is_empty() && plain(held) != now).then_some(now)
}

/// Look up every key a manuscript cites, and name what is wrong.
fn resolve(
    state: Arc<State>,
    kind: ManuscriptKind,
    mut manuscript: Manuscript,
    live: &HashMap<String, Result<ResolvedKey, Problem>>,
    cancel: &Cancellation,
) -> Result<Result<Scanned, Refusal>, EngineError> {
    if kind == ManuscriptKind::Markdown {
        let mut absent = HashMap::<String, bool>::new();
        for cited in &mut manuscript.citations {
            if cited.scan || cited.live.is_some() {
                continue;
            }
            let mut kept = Vec::with_capacity(cited.cites.len());
            for cite in std::mem::take(&mut cited.cites) {
                if ibis_core::syntax::manuscript::cross_reference(&cite.key) {
                    let missing = match absent.get(&cite.key) {
                        Some(&missing) => missing,
                        None => {
                            cancel.check()?;
                            let missing = select_cited(&state, &cite, false)
                                .is_err_and(|failure| key_problem(&failure) == Problem::Missing);
                            absent.insert(cite.key.clone(), missing);
                            missing
                        }
                    };
                    if missing {
                        continue;
                    }
                }
                kept.push(cite);
            }
            cited.cites = kept;
        }
        manuscript.citations.retain(|cited| !cited.cites.is_empty());
    }
    let mut findings: Vec<Finding> = manuscript
        .problems
        .iter()
        .map(|problem| Finding::new(Some(problem.place), None, problem.kind.into()))
        .chain(manuscript.marks.iter().map(|mark| Finding {
            current: Some(mark.words.clone()),
            ..Finding::new(Some(mark.place), None, Problem::LeftMark)
        }))
        .collect();
    let own_keys = manuscript.own_keys.iter().collect::<BTreeSet<_>>();
    let mut keys = Vec::new();
    let mut known: BTreeMap<(&str, bool, bool), usize> = BTreeMap::new();
    for cited in &manuscript.citations {
        for cite in &cited.cites {
            let name = (cite.key.as_str(), cited.scan, cited.live.is_some());
            let index = match known.get(&name) {
                Some(index) => *index,
                None => {
                    cancel.check()?;
                    let found = match live.get(&cite.key).filter(|_| cited.live.is_some()) {
                        Some(found) => found.clone(),
                        None => select_cited(&state, cite, cited.scan)
                            .map_err(|failure| key_problem(&failure))
                            .and_then(|found| resolved(found, cited.scan)),
                    };
                    let index = keys.len();
                    known.insert(name, index);
                    keys.push((cite.key.clone(), found));
                    index
                }
            };
            // The key is cached, but each mention can cite a different page.
            if kind == ManuscriptKind::Comments
                && let Ok(found) = &keys[index].1
                && let Some(page) = &cite.locator
                && page.term == LocatorTerm::Page
                && let Some(record) = state
                    .index
                    .snapshot()
                    .get(&found.item)
                    .and_then(|r| r.object.as_record())
                && let Some(pages) = record.csl.get("page")
                // A lone page may be only the first page of an article.
                && pages.as_str().is_some_and(|s| s.contains(['-', '–', '—', ',']))
                && super::verification::outside(&page.value, pages)
            {
                findings.push(Finding::new(
                    Some(cited.place),
                    Some(cite.key.clone()),
                    Problem::PageOutOfRange,
                ));
            }
            let (problem, current) = match &keys[index].1 {
                Ok(found) if found.current == cite.key || cited.scan || cited.live.is_some() => continue,
                Ok(found) => (Problem::Renamed, Some(found.current.clone())),
                Err(Problem::Missing) if own_keys.contains(&cite.key) => continue,
                Err(Problem::Duplicate) => {
                    let lines = state.libraries.values().flat_map(|info| info.repeated_lines(&cite.key));
                    let lines: Vec<_> = lines.map(|line| line.to_string()).collect();
                    (Problem::Duplicate, (!lines.is_empty()).then(|| lines.join(", ")))
                }
                Err(problem) => (*problem, None),
            };
            findings.push(Finding {
                current,
                ..Finding::new(Some(cited.place), Some(cite.key.clone()), problem)
            });
        }
    }
    // A quotation needs to say where it is in the reference.
    for cited in &manuscript.citations {
        if cited.quote.is_some()
            && let Some(first) = cited.cites.first()
            && cited.cites.iter().all(|cite| cite.locator.is_none())
        {
            findings.push(Finding::new(
                Some(cited.place),
                Some(first.key.clone()),
                Problem::QuoteWithoutLocator,
            ));
        }
    }
    let mut case_duplicates = BTreeSet::new();
    let mut unclosed_lines = BTreeSet::new();
    for info in state.libraries.values() {
        for warning in &info.warnings {
            if kind == ManuscriptKind::Latex
                && warning.code == ibis_sources::WarningCode::KeyCase
                && let (Some(first), Some(second)) = (warning.entry.as_deref(), warning.key.as_deref())
                && (known.contains_key(&(first, false, false)) || known.contains_key(&(second, false, false)))
                && case_duplicates.insert((first.to_owned(), second.to_owned()))
            {
                findings.push(Finding {
                    place: None,
                    key: Some(first.to_owned()),
                    current: Some(second.to_owned()),
                    line: warning.line,
                    problem: Problem::BibliographyCaseDuplicate,
                    pages: Vec::new(),
                    files: Vec::new(),
                    help: None,
                    revision: None,
                });
            }
        }
        for warning in info.warnings.iter().chain(info.damaged_keys.values()) {
            if warning.code == ibis_sources::WarningCode::Syntax
                && warning.cause == Some(ibis_sources::WarningCause::NotClosed)
                && let Some(line) = warning.line
                && unclosed_lines.insert(line)
            {
                findings.push(Finding {
                    place: None,
                    key: None,
                    current: None,
                    line: Some(line),
                    problem: Problem::BibliographyNotClosed,
                    pages: Vec::new(),
                    files: Vec::new(),
                    help: None,
                    revision: None,
                });
            }
        }
    }
    findings.sort_by_key(|finding| (finding.place.is_none(), finding.place, finding.line));
    Ok(Ok(Scanned {
        fingerprint: None,
        state,
        kind,
        manuscript,
        keys,
        findings,
        links: Default::default(),
        named_bibliography: Vec::new(),
        keyless_library: false,
        own_bibliography: false,
    }))
}

/// A manuscript's citations, and which of its keys the libraries hold.
pub(super) struct Scanned {
    pub(super) fingerprint: Option<Fingerprint>,
    pub(super) state: Arc<State>,
    kind: ManuscriptKind,
    manuscript: Manuscript,
    /// Each different key, in first-citation order, with the key its record
    /// goes by now, or why the libraries cannot give it.
    keys: Vec<(String, Result<ResolvedKey, Problem>)>,
    findings: Vec<Finding>,
    links: ibis_sources::document::DirectLinks,
    named_bibliography: Vec<BibliographyName>,
    keyless_library: bool,
    /// Its libraries are the bibliography it names, and no others.
    own_bibliography: bool,
}

/// One citation the window lists, in document order.
pub(crate) struct DocumentCitation {
    pub(crate) quoted_page: bool,
    /// For an explicit local comparison. Never included in the window's citation rows.
    pub(crate) quote: Option<String>,
    pub(crate) place: Place,
    /// Word and OpenDocument places count paragraphs, not lines.
    pub(crate) paragraphs: bool,
    pub(crate) text: String,
    pub(crate) items: Vec<ItemRef>,
}

#[derive(Clone)]
pub(super) struct ResolvedKey {
    pub(super) current: String,
    pub(super) item: ItemRef,
    cite: Fingerprint,
}

impl Scanned {
    fn read(&self) -> Read {
        Read {
            kind: self.kind,
            citations: self.manuscript.citations.len(),
            live: self
                .manuscript
                .citations
                .iter()
                .filter(|cited| cited.live.is_some())
                .count(),
            keys: self.keys.len(),
            findings: self.findings.clone(),
            complete: self.manuscript.complete(),
            cites_everything: self.manuscript.cites_everything,
            unread_files: self.manuscript.unread_files.clone().into_boxed_slice(),
            bibliography: Vec::new(),
            unread_bibliography: Vec::new(),
        }
    }
    /// Each resolved record once, in the order the manuscript cited it.
    /// Each citation as the manuscript writes it, with the references it
    /// names that a library has.
    fn citations(&self) -> Vec<DocumentCitation> {
        let paragraphs = matches!(self.kind, ManuscriptKind::Docx | ManuscriptKind::Odt);
        self.manuscript
            .citations
            .iter()
            .map(|cited| {
                let mut items: Vec<ItemRef> = Vec::new();
                for cite in &cited.cites {
                    let found = self
                        .keys
                        .iter()
                        .find(|(key, _)| *key == cite.key)
                        .and_then(|(_, found)| found.as_ref().ok());
                    if let Some(found) = found
                        && !items.contains(&found.item)
                    {
                        items.push(found.item.clone());
                    }
                }
                let marker = cited
                    .cites
                    .iter()
                    .map(|cite| {
                        let mut part = [cite.prefix.as_str(), cite.key.as_str()]
                            .into_iter()
                            .filter(|piece| !piece.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if let Some(locator) = &cite.locator {
                            part.push_str(", ");
                            part.push_str(&locator.value);
                        }
                        if !cite.suffix.is_empty() {
                            part.push(' ');
                            part.push_str(&cite.suffix);
                        }
                        part
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                DocumentCitation {
                    quoted_page: cited.quote.is_some()
                        && cited.cites.iter().any(|cite| {
                            cite.locator
                                .as_ref()
                                .is_some_and(|locator| locator.term == LocatorTerm::Page)
                        }),
                    quote: match cited.cites.as_slice() {
                        [_] => cited.quote.clone(),
                        _ => None,
                    },
                    place: cited.place,
                    paragraphs,
                    text: cited.live.clone().filter(|text| !text.is_empty()).unwrap_or(marker),
                    items,
                }
            })
            .collect()
    }

    pub(super) fn found(&self) -> Vec<&ResolvedKey> {
        let mut seen = HashSet::new();
        self.keys
            .iter()
            .filter_map(|(_, found)| found.as_ref().ok())
            .filter(|found| seen.insert(&found.item))
            .collect()
    }

    fn current_keys(&self) -> BTreeMap<&str, &str> {
        self.keys
            .iter()
            .filter_map(|(key, found)| Some((key.as_str(), found.as_ref().ok()?.current.as_str())))
            .collect()
    }
}

fn stop(cancel: &Cancellation) -> Arc<dyn Fn() -> bool + Send + Sync> {
    let cancel = cancel.clone();
    Arc::new(move || cancel.is_cancelled())
}

fn write_export(
    settings: Option<&Path>,
    input: &Path,
    destination: &Path,
    bytes: &[u8],
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let exists = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists);
    let unwritable = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let input = std::path::absolute(input).map_err(|_| unwritable())?;
    let destination = std::path::absolute(destination).map_err(|_| unwritable())?;
    // The document writer's local-file check also validates the parent of a free path.
    let occupancy = ibis_sources::zotero_local::closed::same_local_file(
        &input,
        &destination,
        stop(cancel),
        ibis_sources::document::READ_BUDGET,
    );
    cancel.check()?;
    match occupancy {
        Ok(Some(_)) => return Err(exists()),
        Ok(None) => {}
        Err(_) => return Err(unwritable()),
    }
    let destination = super::destination_path(&destination)?;
    let staged = ibis_os::atomic_file::AtomicFile::export(&destination, bytes)
        .and_then(|file| file.stored())
        .map_err(|_| unwritable())?;
    cancel.check()?;
    super::place_copy(settings, "export-document", staged, &destination, None, || {
        !cancel.is_cancelled()
    })
}

pub(crate) struct OnlineDocument {
    pub fingerprint: Option<Fingerprint>,
    pub snapshot: Arc<ibis_core::contract::Snapshot>,
    /// The works it cites. `\nocite{*}` adds every work of the bibliography the
    /// document names itself, and never the rest of the open library.
    pub items: BTreeSet<ItemRef>,
    /// `\nocite{*}` cites works that aren't in `items`: it names no bibliography that is open.
    pub cites_more: bool,
    pub links: ibis_sources::document::DirectLinks,
    pub unresolved: usize,
}

pub(crate) struct DocumentCheck {
    pub result: CheckResult,
    pub online: Option<OnlineDocument>,
    pub citations: Vec<DocumentCitation>,
    pub additions_file: Option<PathBuf>,
    /// The `[cite: …]` marks, with what each may stand for.
    pub marks: Vec<OpenMark>,
}

impl Scanned {
    fn online(&self) -> OnlineDocument {
        let snapshot = self.state.index.snapshot().clone();
        let everything = self.manuscript.cites_everything;
        let mut items: BTreeSet<_> = self.found().into_iter().map(|found| found.item.clone()).collect();
        if everything && self.own_bibliography {
            let records = snapshot.objects().iter().filter_map(|row| row.object.as_record());
            items.extend(records.map(|record| record.id.clone()));
        }
        OnlineDocument {
            fingerprint: self.fingerprint.clone(),
            snapshot,
            items,
            cites_more: everything && !self.own_bibliography,
            links: self.links.clone(),
            unresolved: self.keys.iter().filter(|(_, record)| record.is_err()).count(),
        }
    }
}

/// The libraries a manuscript is read against.
struct ManuscriptState {
    state: Arc<State>,
    /// A named bibliography has no citation keys of its own.
    keyless: bool,
    /// They are the ones the manuscript names, and no others.
    own: bool,
}

/// A file's id already records its canonical path. Never probe a name supplied by an AI app.
fn names_library(file: &Path, path: &Path, id: &ibis_core::contract::LibraryId) -> bool {
    path.ends_with(file) || file.is_absolute() && &ibis_sources::library_id(file) == id
}

impl Engine {
    pub(crate) fn online_manuscript(&self, path: &Path, cancel: &Cancellation) -> Result<OnlineDocument, EngineError> {
        let unreadable = || EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations);
        self.may_send_from(path)?;
        let scanned = self
            .scan_manuscript_with_links(path, true, cancel)?
            .map_err(|_| unreadable())?;
        if !scanned.manuscript.complete() {
            return Err(unreadable());
        }
        Ok(scanned.online())
    }

    /// The window checks citations, links and DOI metadata against the `.bib`
    /// files the manuscript names (else the open library), and lists the
    /// citations it read in document order.
    pub(crate) fn check_with_links(&self, path: &Path, cancel: &Cancellation) -> Result<DocumentCheck, EngineError> {
        self.check_with_links_against(path, None, cancel, |_, _| Ok(()))
            .map(|(check, ())| check)
    }

    /// The same check, also against the reference set at `set`.
    pub(crate) fn check_with_links_against<T>(
        &self,
        path: &Path,
        set: Option<&Path>,
        cancel: &Cancellation,
        // Offers use the library that did the check. A headless read needs no discovery.
        after: impl FnOnce(&Engine, &DocumentCheck) -> Result<T, EngineError>,
    ) -> Result<(DocumentCheck, T), EngineError> {
        let found = self.bibliography_for_check(path, cancel)?;
        let help_from = self.library_beside(&found)?;
        let own_bibliography::Bibliography {
            engine: own,
            first: additions_file,
            failed,
        } = found;
        let checker = own.as_ref().unwrap_or(self);
        let mut scanned = checker.scan_for_check(path, true, cancel)?;
        // A source comment check stays within the chosen file and library.
        let manuscript = scanned
            .as_ref()
            .ok()
            .filter(|scan| scan.kind != ManuscriptKind::Comments);
        let online = manuscript.map(Scanned::online);
        let manuscript_marks = manuscript
            .filter(|scan| !scan.manuscript.marks.is_empty())
            .map(|scan| (scan.state.clone(), scan.manuscript.marks.clone()));
        let set = match set {
            Some(_) if manuscript.is_none() => return Err(error(ErrorCode::BadInput)),
            Some(set) => Some(self.read_set(set, &mut scanned, cancel)?),
            None => None,
        };
        let citations = scanned.as_ref().map(Scanned::citations).unwrap_or_default();
        let marks = match manuscript_marks {
            Some((own, marks)) => marks::Looked {
                own,
                library: help_from.clone(),
            }
            .marks(&marks, cancel)?,
            None => Vec::new(),
        };
        let request = CheckRequest {
            quotes: true,
            cited: set.is_some(),
            ..Default::default()
        };
        let mut result = checker
            .checked(scanned, set, &request, help_from.as_deref(), cancel)?
            .value;
        result.note_unread_bibliography(&failed);
        let check = DocumentCheck {
            result,
            online,
            citations,
            additions_file,
            marks,
        };
        let offers = after(checker, &check)?;
        Ok((check, offers))
    }

    /// Only an explicit local check reads source code. Never discover a
    /// bibliography, links, or inputs for a pack from a program.
    fn scan_for_check(
        &self,
        document: &Path,
        online_links: bool,
        cancel: &Cancellation,
    ) -> Result<Result<Scanned, Refusal>, EngineError> {
        let Some(source) = Source::of(document).filter(|_| !self.for_ai_app) else {
            return self.scan_manuscript_with_links(document, online_links, cancel);
        };
        let Some(reader) = &self.documents else {
            return Ok(Err(Refusal::Unavailable));
        };
        let (path, _) = self.asked(document)?;
        let scan = ibis_sources::document::read_text(&path, MAX_TEXT_BYTES as u64, stop(cancel))
            .and_then(|text| reader.scan_comments(source, &text, &*stop(cancel)));
        cancel.check()?;
        match scan {
            Ok(manuscript) => resolve(
                self.state()?,
                ManuscriptKind::Comments,
                manuscript,
                &HashMap::new(),
                cancel,
            ),
            Err(reason) => Ok(Err(reason)),
        }
    }

    /// Read `document` and look up every key it cites. Word and OpenDocument
    /// files are read by the same child that `ibis format` uses.
    fn scan_manuscript(&self, document: &Path, cancel: &Cancellation) -> Result<Result<Scanned, Refusal>, EngineError> {
        self.scan_manuscript_with_links(document, false, cancel)
    }

    /// Pandoc uses CSL-JSON ids, even when a library uses a different citation key.
    fn manuscript_state(
        &self,
        kind: ManuscriptKind,
        names: &mut Vec<BibliographyName>,
    ) -> Result<ManuscriptState, EngineError> {
        use ibis_core::contract::{CitationKey, CitationKeySource, Snapshot};
        use ibis_sources::SourceCapability::NativeCitationKeys;
        let mut state = self.state()?;
        let open = |state| ManuscriptState {
            state,
            keyless: false,
            own: false,
        };
        if names.is_empty() {
            return Ok(open(state));
        }
        let snapshot = state.index.snapshot();
        let mut matched = HashSet::new();
        let mut by_id = HashSet::new();
        let mut unsupported = Vec::new();
        for (id, info) in &state.libraries {
            let Some(path) = self.file_path(id)? else { continue };
            if !names.iter().flatten().any(|file| names_library(file, &path, id)) {
                continue;
            }
            if !info.capabilities.contains(&NativeCitationKeys) {
                unsupported.push(Ok(path));
                continue;
            }
            if kind == ManuscriptKind::Markdown
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("csljson"))
            {
                by_id.insert(id.clone());
            }
            matched.insert(id.clone());
        }
        let keyless = !unsupported.is_empty();
        if !self.for_ai_app {
            // The CLI and window report files they failed to open separately.
            *names = unsupported;
            if matched.is_empty() && names.is_empty() {
                return Ok(open(state));
            }
        }
        if by_id.is_empty() && matched.len() == state.libraries.len() {
            return Ok(ManuscriptState {
                own: true,
                ..open(state)
            });
        }
        let mut records = Vec::new();
        let mut reused = Vec::new();
        for (index, object) in snapshot.objects().iter().enumerate() {
            if !matched.contains(&object.object.id().library) {
                continue;
            }
            if let LibraryObject::Record(record) = &object.object
                && by_id.contains(&record.id.library)
                && let Some(id) = record.csl.get("id").and_then(Value::as_str)
            {
                let mut record = record.clone();
                record.citation_keys = vec![CitationKey {
                    value: id.to_owned(),
                    source: CitationKeySource::CslJsonCitationKey,
                }];
                records.push(LibraryObject::Record(record));
            } else {
                reused.push(index);
            }
        }
        let snapshot = Snapshot::new_reusing(records, snapshot, &reused).map_err(|_| error(ErrorCode::BadInput))?;
        let scoped = Arc::make_mut(&mut state);
        scoped.libraries.retain(|id, _| matched.contains(id));
        scoped.index = Arc::new(super::SnapshotIndex::updated(Arc::new(snapshot), &scoped.index));
        Ok(ManuscriptState {
            state,
            keyless,
            own: true,
        })
    }

    fn scan_manuscript_with_links(
        &self,
        document: &Path,
        online_links: bool,
        cancel: &Cancellation,
    ) -> Result<Result<Scanned, Refusal>, EngineError> {
        let (fingerprint, kind, mut manuscript, links, live, mut named_bibliography) =
            match self.read_manuscript(document, online_links, cancel)? {
                Ok(read) => read,
                Err(refusal) => return Ok(Err(refusal)),
            };
        let ManuscriptState { state, keyless, own } = self.manuscript_state(kind, &mut named_bibliography)?;
        let (works, mut retitled) = add_live(&state, &mut manuscript, live);
        resolve(state, kind, manuscript, &works, cancel).map(|result| {
            result.map(|mut scanned| {
                scanned.fingerprint = Some(fingerprint);
                scanned.findings.append(&mut retitled);
                scanned
                    .findings
                    .sort_by_key(|finding| (finding.place.is_none(), finding.place, finding.line));
                scanned.links = links;
                scanned.named_bibliography = named_bibliography;
                scanned.keyless_library = keyless;
                scanned.own_bibliography = own;
                scanned
            })
        })
    }

    /// Every key a manuscript cites, in first-citation order, as it writes
    /// them. Refused when its citations cannot all be read.
    pub(crate) fn manuscript_keys(&self, document: &Path, cancel: &Cancellation) -> Result<Vec<String>, EngineError> {
        let mut seen = BTreeSet::new();
        Ok(self
            .manuscript_citations(document, cancel)?
            .places
            .into_iter()
            .filter_map(|(key, _)| seen.insert(key.clone()).then_some(key))
            .collect())
    }

    /// All cited keys with the line where each citation starts.
    pub(crate) fn manuscript_citations(
        &self,
        document: &Path,
        cancel: &Cancellation,
    ) -> Result<ManuscriptCitations, EngineError> {
        let unresolved = || EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations);
        let (fingerprint, _, mut manuscript, _, live, _) = self
            .read_manuscript(document, false, cancel)?
            .map_err(|_| unresolved())?;
        // Word and Writer keep no key, so a library must know the reference.
        if !live.is_empty()
            && add_live(&*self.state()?, &mut manuscript, live)
                .0
                .values()
                .any(|found| !matches!(found, Ok(found) if !found.current.is_empty()))
        {
            return Err(unresolved());
        }
        if !manuscript.complete() || manuscript.cites_everything || !manuscript.problems.is_empty() {
            return Err(unresolved());
        }
        let places = manuscript
            .citations
            .into_iter()
            .flat_map(|cited| cited.cites.into_iter().map(move |cite| (cite.key, cited.place.line)))
            .collect();
        Ok(ManuscriptCitations { fingerprint, places })
    }

    /// A manuscript's citations as its markers write them, and its links when asked.
    fn read_manuscript(
        &self,
        document: &Path,
        online_links: bool,
        cancel: &Cancellation,
    ) -> Result<Result<Manuscripts, Refusal>, EngineError> {
        let Some(reader) = &self.documents else {
            return Ok(Err(Refusal::Unavailable));
        };
        let (document, _) = self.asked(document)?;
        let document = document.as_path();
        if let Some(kind) = TextKind::of(document) {
            let bytes = match ibis_sources::document::read(document, MAX_TEXT_BYTES as u64, stop(cancel)) {
                Ok(bytes) => bytes,
                Err(refusal) => {
                    cancel.check()?;
                    return Ok(Err(refusal));
                }
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
                return Ok(Err(Refusal::NotText));
            };
            let text = text.strip_prefix('\u{feff}').unwrap_or(text);
            let read = reader.scan_text(kind, text, &*stop(cancel));
            cancel.check()?;
            let manuscript = match read {
                Ok(manuscript) => manuscript,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let mut links = ibis_sources::document::DirectLinks::default();
            if online_links {
                // A comment is not in the finished paper, so nobody expects its links to be asked.
                let Some(text) = ibis_core::syntax::manuscript::uncommented(kind, text, &*stop(cancel)) else {
                    cancel.check()?;
                    return Ok(Err(Refusal::TooLarge));
                };
                if let Err(refusal) = links.text(&text) {
                    return Ok(Err(refusal));
                }
            }
            return Ok(Ok((
                Fingerprint::of_bytes(&bytes),
                kind.into(),
                manuscript,
                links,
                Vec::new(),
                own_bibliography::named(kind, text, document.parent().unwrap_or(Path::new(""))),
            )));
        }
        let Some(kind) = ibis_sources::document::Kind::of(document) else {
            return Ok(Err(Refusal::Unsupported));
        };
        let read = ibis_sources::document::read(document, ibis_sources::document::MAX_OFFICE_BYTES, stop(cancel))
            .and_then(|bytes| {
                let read = if online_links {
                    reader.scan_office_links(&bytes, &*stop(cancel))
                } else {
                    reader.scan_office(&bytes, &*stop(cancel))
                };
                read.map(|office| (Fingerprint::of_bytes(&bytes), office))
            });
        cancel.check()?;
        let (fingerprint, office) = match read {
            Ok(pair) if pair.1.kind == kind => pair,
            Ok(_) => return Ok(Err(Refusal::Unsupported)),
            Err(refusal) => return Ok(Err(refusal)),
        };
        let manuscript = Manuscript {
            citations: (office.citations.iter())
                .chain(&office.aside.citations)
                .map(|cited| Cited {
                    place: place(&cited.place),
                    end: None,
                    live: None,
                    scan: cited.scan,
                    narrative: cited.narrative,
                    cites: cited.cites.clone(),
                    quote: cited.quote.clone(),
                    quote_unclear: false,
                })
                .collect(),
            problems: (office.problems.iter())
                .chain(&office.aside.problems)
                .filter_map(|problem| match problem.issue {
                    ibis_sources::document::OfficeIssue::Marker { problem: kind } => Some(ScanFinding {
                        place: place(&problem.place),
                        kind,
                    }),
                    _ => None,
                })
                .collect(),
            cites_everything: false,
            marks: Vec::new(),
            own_keys: Vec::new(),
            unread_files: Vec::new(),
            unresolved_includes: false,
        };
        let kind = match kind {
            ibis_sources::document::Kind::Docx => ManuscriptKind::Docx,
            ibis_sources::document::Kind::Odt => ManuscriptKind::Odt,
        };
        Ok(Ok((
            fingerprint,
            kind,
            manuscript,
            office.links,
            office.live,
            Vec::new(),
        )))
    }

    /// Scan a manuscript's text in the document child and look up every key it cites.
    fn scan(&self, kind: TextKind, text: &str, cancel: &Cancellation) -> Result<Result<Scanned, Refusal>, EngineError> {
        let Some(reader) = &self.documents else {
            return Ok(Err(Refusal::Unavailable));
        };
        let text = ibis_sources::document::without_bom(text);
        let read = reader.scan_text(kind, text, &*stop(cancel));
        cancel.check()?;
        match read {
            Ok(manuscript) => {
                let mut names = own_bibliography::named(kind, text, Path::new(""));
                let ManuscriptState { state, keyless, own } = self.manuscript_state(kind.into(), &mut names)?;
                let mut result = resolve(state, kind.into(), manuscript, &HashMap::new(), cancel)?;
                if let Ok(scanned) = &mut result {
                    scanned.named_bibliography = names;
                    scanned.keyless_library = keyless;
                    scanned.own_bibliography = own;
                }
                Ok(result)
            }
            Err(refusal) => Ok(Err(refusal)),
        }
    }

    /// Check `request.document`'s citations, and against `request.set`.
    pub fn check_document(
        &self,
        request: &CheckRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CheckResult>, EngineError> {
        let mut scanned = match (&request.document, &request.text, request.kind) {
            (Some(document), None, None) => self.scan_for_check(document, false, cancel)?,
            (None, Some(text), Some(kind)) if !request.quotes => self.scan(kind, text, cancel)?,
            _ => return Err(error(ErrorCode::BadInput)),
        };
        if (request.style.is_some() && !request.cited)
            || (request.output_locale.is_some() && request.style.is_none())
            || (request.citation.is_some() && request.set.is_none())
        {
            return Err(error(ErrorCode::BadInput));
        }
        let set = match &request.set {
            None => None,
            Some(set) => Some(self.read_set(set, &mut scanned, cancel)?),
        };
        self.checked(scanned, set, request, None, cancel)
    }

    /// A reference export can include just the explicitly checked citations,
    /// even when a whole-document pack would be incomplete.
    pub(super) fn scan_for_share(
        &self,
        document: &Path,
        cancel: &Cancellation,
        exclusions: Option<&mut Vec<String>>,
        pack: bool,
    ) -> Result<Scanned, EngineError> {
        let unresolved = || EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations);
        let scanned = self.scan_manuscript(document, cancel)?.map_err(|_| unresolved())?;
        if pack && (!scanned.manuscript.complete() || scanned.manuscript.cites_everything) {
            return Err(unresolved());
        }
        // Only the interactive pack can ask for consent to omit unresolved keys.
        if let Some(exclusions) = exclusions {
            exclusions.extend(
                scanned
                    .keys
                    .iter()
                    .filter(|(_, key)| key.is_err())
                    .map(|(key, _)| key.clone()),
            );
        } else if scanned.findings.iter().any(|finding| {
            !matches!(
                finding.problem,
                Problem::QuoteWithoutLocator
                    | Problem::TitleChanged
                    | Problem::LeftMark
                    | Problem::BibliographyCaseDuplicate
                    | Problem::BibliographyNotClosed
            )
        }) {
            return Err(unresolved());
        }
        if scanned.found().is_empty() {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::NoDocumentCitations,
            ));
        }
        Ok(scanned)
    }

    /// Check the manuscript at `document` against a reference set's records,
    /// sent rather than read from a file. Quotations are not looked up.
    pub fn check_file(
        &self,
        document: &Path,
        set: Option<Vec<Value>>,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CheckResult>, EngineError> {
        let scanned = self.scan_manuscript(document, cancel)?;
        self.checked(scanned, set.map(Ok), &CheckRequest::default(), None, cancel)
    }

    /// Check a manuscript's text, sent rather than read from a file, and
    /// against a reference set's records. Quotations are not looked up.
    pub fn check_text(
        &self,
        kind: TextKind,
        text: &str,
        set: Option<Vec<Value>>,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CheckResult>, EngineError> {
        let scanned = self.scan(kind, text, cancel)?;
        self.checked(scanned, set.map(Ok), &CheckRequest::default(), None, cancel)
    }

    fn checked(
        &self,
        scanned: Result<Scanned, Refusal>,
        set: Option<Result<Vec<Value>, Refusal>>,
        request: &CheckRequest,
        help_from: Option<&State>,
        cancel: &Cancellation,
    ) -> Result<health::Checked<CheckResult>, EngineError> {
        let checked = |value| {
            Ok(health::Checked {
                source_health: health::SourceHealth::of(self.state()?.libraries.values()),
                value,
            })
        };
        let mut scanned = match scanned {
            Ok(scanned) => scanned,
            Err(reason) => {
                return checked(CheckResult::Refused {
                    file: Which::Document,
                    reason,
                });
            }
        };
        let open = self.state()?;
        let mut set_offers = Vec::new();
        let mut revisions = BTreeMap::new();
        if let Some(set) = set {
            let found = match set {
                Ok(records) => {
                    let keys: HashSet<_> = records.iter().filter_map(reference_set::key).collect();
                    let mut offered = HashSet::new();
                    for finding in &scanned.findings {
                        if let Some(key) = &finding.key
                            && matches!(finding.problem, Problem::Renamed | Problem::ProjectKeyChanged)
                            && keys.contains(key.as_str())
                            && offered.insert(key.clone())
                        {
                            set_offers.push(SetOffer::Forget { key: key.clone() });
                        }
                    }
                    if request.cited || request.citation.is_some() {
                        revisions = revision::cited(&scanned.manuscript, request.citation.as_deref(), &records);
                    }
                    self.against_set(records, &scanned, &mut revisions, cancel)?
                }
                Err(reason) => Err(reason),
            };
            match found {
                Ok(mut findings) => {
                    set_offers.extend(
                        scanned
                            .found()
                            .into_iter()
                            .filter(|found| found.current.is_empty())
                            .map(|found| SetOffer::MintItem {
                                item: found.item.clone(),
                            }),
                    );
                    // Mint looks up the key in the ordinary library.
                    let cited: HashMap<_, _> = scanned
                        .found()
                        .into_iter()
                        .map(|work| (work.current.as_str(), &work.item))
                        .collect();
                    set_offers.extend(findings.iter().filter_map(|found| {
                        let key = found.key.as_ref().filter(|_| found.problem == Problem::NotInSet)?;
                        let ordinary = open.index.snapshot().unique_key_owner(key)?;
                        (cited.get(key.as_str()) == Some(&ordinary)).then(|| SetOffer::Mint { key: key.clone() })
                    }));
                    scanned.findings.append(&mut findings);
                    // Only a same-work comparison (including a changed pin)
                    // can supply the current side. Never substitute a rename
                    // or show details for a conflicting saved id.
                    for finding in &mut scanned.findings {
                        if let (Some(key), Some(change)) = (&finding.key, &finding.revision)
                            && let Some(entry) = revisions.get_mut(key)
                        {
                            if entry.saved.as_ref() == Some(&change.saved) {
                                entry.current = Some(change.current.clone());
                            } else {
                                finding.revision = None;
                            }
                        }
                    }
                }
                Err(reason) => {
                    return checked(CheckResult::Refused {
                        file: Which::Set,
                        reason,
                    });
                }
            }
        }
        if request.quotes {
            let mut findings = self.quotes(&scanned, cancel)?;
            scanned.findings.append(&mut findings);
            scanned
                .findings
                .sort_by_key(|finding| (finding.place.is_none(), finding.place, finding.line));
        }
        let written = match &request.style {
            Some(style) => Some(self.written(&scanned, style, request.output_locale.as_deref(), cancel)?),
            None => None,
        };
        // An editor's text is checked at every pause, so only a file's check looks for PDFs.
        let without_pdf = if request.quotes || request.document.is_some() {
            let mut seen = BTreeSet::new();
            let cited = (scanned.keys.iter())
                .filter_map(|(key, found)| Some((key, &found.as_ref().ok()?.item)))
                .filter(|(_, item)| seen.insert(*item))
                .collect::<Vec<_>>();
            let items = cited.iter().map(|(_, item)| *item).collect::<Vec<_>>();
            let missing = self.without_pdf(&scanned.state, &items, cancel)?;
            (cited.into_iter())
                .filter(|(_, item)| missing.contains(*item))
                .map(|(key, item)| WithoutPdf {
                    key: key.clone(),
                    item: item.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut read = scanned.read();
        let mut unread = scanned.named_bibliography;
        for library in scanned.state.libraries.keys() {
            if let Some(path) = self.file_path(library)?
                && let Some(name) = path.file_name()
            {
                unread.retain(|declared| !declared.as_ref().is_ok_and(|file| names_library(file, &path, library)));
                read.bibliography.push(bibliography_label(&name.to_string_lossy()));
            }
        }
        if unread.is_empty() {
            let help_from =
                help_from.or_else(|| (open.libraries.len() > scanned.state.libraries.len()).then_some(&*open));
            missing::help(&scanned.state, help_from, &mut read.findings, cancel)?;
        } else if scanned.keyless_library {
            // An export without citation keys cannot tell us which references are missing.
            read.findings.retain(|finding| finding.problem != Problem::Missing);
        }
        let mut result = CheckResult::Checked(Box::new(Checked {
            read,
            set_offers,
            written,
            revisions,
            without_pdf,
            cited: if request.cited {
                scanned.manuscript.citations
            } else {
                Vec::new()
            },
        }));
        if self.for_ai_app {
            for line in unread.iter_mut().filter_map(|name| name.as_mut().err()) {
                *line = crate::catalogue::say(None, "bibliography-name-unreadable", &[]);
            }
        }
        result.note_unread_bibliography(&unread);
        checked(result)
    }

    /// Each quotation just before a citation, looked for in the cited
    /// references' attachments. A citation of several references passes when
    /// one of them holds the words on its cited page.
    fn quotes(&self, scanned: &Scanned, cancel: &Cancellation) -> Result<Vec<Finding>, EngineError> {
        let checked = self.quotes_by_citation(scanned, false, cancel)?;
        Ok(checked
            .into_iter()
            .filter_map(|quote| match quote {
                CheckedQuote::Problem(finding, _) => Some(*finding),
                CheckedQuote::Unlooked | CheckedQuote::Passed { .. } => None,
            })
            .collect())
    }

    /// The same answers for each citation, in manuscript order.
    fn quotes_by_citation(
        &self,
        scanned: &Scanned,
        for_correction: bool,
        cancel: &Cancellation,
    ) -> Result<Vec<CheckedQuote>, EngineError> {
        let snapshot = scanned.state.index.snapshot();
        let parents: BTreeMap<_, _> = scanned
            .keys
            .iter()
            .filter_map(|(key, found)| Some((key.as_str(), snapshot.get(&found.as_ref().ok()?.item)?)))
            .collect();
        // Work through the snapshot in order of first citation. Keep results
        // in manuscript order even when the same book turns up much later.
        let citations = &scanned.manuscript.citations;
        let mut order = Vec::new();
        let mut groups = BTreeMap::<&ItemRef, Vec<(usize, &Cite, &str)>>::new();
        for (index, cited) in citations.iter().enumerate() {
            cancel.check()?;
            let Some(quote) = cited.quote.as_deref() else { continue };
            for cite in &cited.cites {
                let Some(&parent) = parents.get(cite.key.as_str()) else {
                    continue;
                };
                let group = groups.entry(parent.object.id()).or_default();
                if group.is_empty() {
                    order.push(parent);
                }
                group.push((index, cite, quote));
            }
        }

        let rank = |problem: Problem, pages: &[String]| match problem {
            Problem::QuoteNotFound => -1,
            Problem::QuoteSimilar => 0,
            Problem::QuoteBeginning => 1,
            Problem::QuoteUnchecked if pages.is_empty() => 2,
            Problem::QuoteUnchecked => 3,
            Problem::QuotePageUnknown => 4,
            Problem::QuoteOnOtherPage => 5,
            Problem::QuotePageDiffers => 6,
            Problem::QuotePageRange => 7,
            _ => -1,
        };
        let mut passed = vec![false; citations.len()];
        let mut doubts = vec![None; citations.len()];
        let mut closest: Vec<Option<(Finding, Option<QuoteDoubt>)>> = vec![None; citations.len()];
        for parent in order {
            let mut group = groups.remove(parent.object.id()).ok_or(ErrorCode::Internal)?;
            group.retain(|(index, _, _)| !passed[*index]);
            if group.is_empty() {
                continue;
            }
            let queries: Vec<_> = group.iter().map(|&(_, _, quote)| quote).collect();
            let results = self.find_quotes(&scanned.state, parent, &queries, for_correction, cancel)?;
            for ((index, cite, _), found) in group.into_iter().zip(results) {
                if passed[index] {
                    continue;
                }
                let page = cite
                    .locator
                    .as_ref()
                    .filter(|locator| locator.term == LocatorTerm::Page);
                let mut files = Vec::new();
                let mut report_pages = |by_file: Vec<QuotedFile>| {
                    let pages = printed_pages(&by_file);
                    if by_file.iter().any(|file| file.pages != pages) {
                        files = by_file;
                    }
                    pages
                };
                let mut doubt = None;
                let (problem, pages) = match found {
                    QuoteFound::Unread(pages) => (Problem::QuoteUnchecked, pages),
                    QuoteFound::NotFound => (Problem::QuoteNotFound, Vec::new()),
                    QuoteFound::Beginning(pages) => (Problem::QuoteBeginning, pages),
                    QuoteFound::Similar(candidates) => (Problem::QuoteSimilar, report_pages(candidates)),
                    QuoteFound::Found(matches) => {
                        doubt = matches.iter().find_map(|found| found.doubt);
                        let Some((problem, by_file)) = page.and_then(|locator| quoted_page(&locator.value, matches))
                        else {
                            passed[index] = true;
                            doubts[index] = doubt;
                            closest[index] = None;
                            continue;
                        };
                        (problem, report_pages(by_file))
                    }
                };
                if closest[index]
                    .as_ref()
                    .is_none_or(|(best, _)| rank(problem, &pages) > rank(best.problem, &best.pages))
                {
                    let finding = Finding {
                        pages,
                        files,
                        ..Finding::new(Some(citations[index].place), Some(cite.key.clone()), problem)
                    };
                    closest[index] = Some((finding, doubt));
                }
            }
        }
        Ok(closest
            .into_iter()
            .zip(passed.into_iter().zip(doubts))
            .zip(citations)
            .map(|((closest, (passed, doubt)), cited)| match closest {
                Some((finding, doubt)) => CheckedQuote::Problem(Box::new(finding), doubt),
                None if passed => CheckedQuote::Passed { doubt },
                None => (cited.cites.iter())
                    .find(|cite| cited.quote_unclear && cite.locator.is_some())
                    .map_or(CheckedQuote::Unlooked, |cite| {
                        let finding = Finding::new(Some(cited.place), Some(cite.key.clone()), Problem::QuoteUnclear);
                        CheckedQuote::Problem(Box::new(finding), None)
                    }),
            })
            .collect())
    }

    /// Export the records `request.document` cites, in first-citation order.
    pub fn export_document(
        &self,
        request: &ExportRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ExportResult>, EngineError> {
        cancel.check()?;
        let output = crate::outputs::resolve(&request.output)?;
        if !matches!(output, OutputSpec::Csl { .. })
            && !ibis_core::syntax::capabilities(&output).is_ok_and(|capabilities| capabilities.exports_records)
        {
            return Err(EngineError::citation(CitationError::UnsupportedOutput));
        }
        let scanned = match self.scan_manuscript(&request.document, cancel)? {
            Ok(scanned) => scanned,
            Err(reason) => {
                return Ok(health::Checked {
                    source_health: health::SourceHealth::of(self.state()?.libraries.values()),
                    value: ExportResult::Refused {
                        file: Which::Document,
                        reason,
                    },
                });
            }
        };
        let mut read = scanned.read();
        if read.cites_everything {
            read.findings.push(Finding::new(None, None, Problem::CitesEverything));
        }
        let mut output = output;
        super::bibfile::name_dialect(&mut output, || {
            self.bib_dialect(
                None,
                Some(&request.document),
                None,
                scanned.found().into_iter().map(|found| &found.item.library),
            )
        });
        let records = self.render_references(&scanned, output, request.output_locale.clone(), cancel)?;
        let mut written = false;
        if let Some(destination) = &request.destination
            && let Some(records) = &records.value
            && records
                .outcomes
                .iter()
                .any(|item| matches!(item, ItemOutcome::Rendered { .. }))
        {
            write_export(
                self.settings_path(),
                &request.document,
                destination,
                records.text.as_bytes(),
                cancel,
            )?;
            written = true;
        }
        Ok(health::Checked {
            source_health: records.source_health,
            value: ExportResult::Exported {
                read,
                records: records.value.map(Box::new),
                written,
            },
        })
    }

    fn render_references(
        &self,
        scanned: &Scanned,
        output: OutputSpec,
        output_locale: Option<String>,
        cancel: &Cancellation,
    ) -> Result<health::Checked<Option<CitationResult>>, EngineError> {
        let found = scanned.found();
        let state = &scanned.state;
        if found.is_empty() {
            return Ok(health::Checked {
                source_health: health::SourceHealth::of(state.libraries.values()),
                value: None,
            });
        }
        ibis_core::citation::check_item_limit(found.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyKeys))?;
        let items = found
            .into_iter()
            .map(|found| {
                cancel.check()?;
                Ok(CitationItem {
                    expected_cite: Some(found.cite.clone()),
                    ..CitationItem::new(found.item.clone())
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        let records = self
            .prepare_in_state(
                state,
                &CitationRequest {
                    strict: false,
                    items,
                    form: if matches!(output, OutputSpec::Csl { .. }) {
                        CitationForm::BibliographyOnly
                    } else {
                        CitationForm::default()
                    },
                    output,
                    keep_order: true,
                    output_locale,
                    input_language: None,
                },
                true,
                CitableFields::new,
                cancel,
            )?
            .into_checked();
        Ok(health::Checked {
            source_health: records.source_health,
            value: Some(records.value),
        })
    }

    /// The cited keys a reference set lacks or holds twice, and the records
    /// that changed since it was written. Both sides go through the same share-safe
    /// CSL-JSON export, so only a change in what would be cited counts.
    fn against_set(
        &self,
        records: Vec<Value>,
        scanned: &Scanned,
        revisions: &mut BTreeMap<String, CitedRevision>,
        cancel: &Cancellation,
    ) -> Result<Result<Vec<Finding>, Refusal>, EngineError> {
        let mut keys = HashSet::new();
        let twice: HashSet<String> = records
            .iter()
            .filter_map(|record| record.get("citation-key")?.as_str())
            .filter(|key| !keys.insert(*key))
            .map(str::to_owned)
            .collect();
        let in_set = if records.is_empty() {
            BTreeMap::new()
        } else {
            match self.cite_records_within(
                &RecordsRequest {
                    strict: false,
                    records,
                    output: csl_json_output(),
                    form: CitationForm::default(),
                    output_locale: None,
                    items: None,
                },
                MAX_SET_BYTES as usize,
                cancel,
            ) {
                Ok(result) => by_key(&result.text),
                Err(failure) if failure.code == ErrorCode::Cancelled => return Err(failure),
                Err(failure)
                    if failure.code == ErrorCode::ResourceLimit
                        || failure.citation_error == Some(CitationError::TooManyRecords) =>
                {
                    return Ok(Err(Refusal::TooLarge));
                }
                Err(_) => return Ok(Err(Refusal::Damaged)),
            }
        };
        // Do not expose a value the share-safe writer dropped or changed.
        for (key, entry) in revisions.iter_mut() {
            if entry.saved != in_set.get(key).map(Revision::of) {
                entry.saved = None;
            }
        }
        let records = scanned
            .found()
            .into_iter()
            .filter_map(|found| {
                let LibraryObject::Record(record) = &scanned.state.index.snapshot().get(&found.item)?.object else {
                    return None;
                };
                (!found.current.is_empty()).then(|| reference_set::keyed(record, &found.current))
            })
            .collect();
        let current = by_key(&self.write_set_records(records, cancel)?);
        let mut findings = Vec::new();
        // A key no library holds is already named; the set cannot add to that.
        let now = scanned.current_keys();
        let mut named = HashSet::new();
        let mut keyless = HashSet::new();
        for cited in &scanned.manuscript.citations {
            for Cite { key, .. } in &cited.cites {
                // A renamed key is compared under the name the set was written with.
                let Some(&name) = now.get(key.as_str()) else { continue };
                if name.is_empty() {
                    if keyless.insert(key) {
                        findings.push(Finding::new(Some(cited.place), None, Problem::NotInSet));
                    }
                    continue;
                }
                let problem = match (in_set.get(name), current.get(name)) {
                    _ if twice.contains(name) => Problem::TwiceInSet,
                    (None, _) => Problem::NotInSet,
                    (Some(_), None) => Problem::Uncompared,
                    (Some(then), Some(now)) if then != now => Problem::Changed,
                    _ => continue,
                };
                // The set is fixed once per key, so each is named once, at its first citation.
                if named.insert(name) {
                    let revision = match (in_set.get(name), current.get(name)) {
                        (Some(then), Some(now)) if problem == Problem::Changed => RevisionChange::between(then, now),
                        _ => None,
                    };
                    findings.push(Finding {
                        revision,
                        ..Finding::new(Some(cited.place), Some(name.to_owned()), problem)
                    });
                }
            }
        }
        Ok(Ok(findings))
    }
}

/// What looking for one citation's quotation gave.
enum CheckedQuote {
    /// It has no quotation, or no reference to look in.
    Unlooked,
    /// Found on the cited page, possibly with incomplete or ambiguous evidence.
    Passed { doubt: Option<QuoteDoubt> },
    /// With why the pages it names are not certain enough to write.
    Problem(Box<Finding>, Option<QuoteDoubt>),
}

fn printed_pages(files: &[QuotedFile]) -> Vec<String> {
    let mut pages = Vec::new();
    for page in files.iter().flat_map(|file| &file.pages) {
        if !pages.contains(page) {
            pages.push(page.clone());
        }
    }
    pages
}

/// Check each edition independently. An occurrence must cover both ends in
/// one file, and every edition with known pagination must agree.
fn quoted_page(locator: &str, matches: Vec<QuotedIn>) -> Option<(Problem, Vec<QuotedFile>)> {
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    let mut passed = 0;
    let mut ranges = 0;
    for found in matches {
        let (issue, pages) = quote_locator(locator, &found.spans);
        let file = QuotedFile {
            title: found.file,
            pages,
        };
        match issue {
            Some(Problem::QuotePageUnknown) => {
                if !file.pages.is_empty() {
                    unknown.push(file);
                }
                continue;
            }
            Some(Problem::QuotePageRange) => ranges += 1,
            None => passed += 1,
            _ => {}
        }
        known.push(file);
    }
    if known.is_empty() {
        Some((Problem::QuotePageUnknown, unknown))
    } else if passed == known.len() {
        None
    } else if passed == 0 && ranges == 0 {
        Some((Problem::QuoteOnOtherPage, known))
    } else if ranges == known.len() && known.windows(2).all(|pair| pair[0].pages == pair[1].pages) {
        Some((Problem::QuotePageRange, known))
    } else {
        Some((Problem::QuotePageDiffers, known))
    }
}

/// Keep even a passing file's labels so a disagreement can name both editions.
fn quote_locator(locator: &str, spans: &[QuoteSpan]) -> (Option<Problem>, Vec<String>) {
    let mut matched = Vec::new();
    let mut partial = Vec::new();
    let mut other = Vec::new();
    let mut known = Vec::new();
    for span in spans {
        let (Some(first), Some(last)) = (&span.first, &span.last) else {
            if let Some(label) = span.first.as_ref().or(span.last.as_ref())
                && !known.contains(label)
            {
                known.push(label.clone());
            }
            continue;
        };
        let pages = if first == last {
            first.clone()
        } else {
            format!("{first}–{last}")
        };
        let list = if locator == pages || (on_page(locator, first) && on_page(locator, last)) {
            &mut matched
        } else if locator.trim() == first || locator.trim() == last {
            &mut partial
        } else {
            &mut other
        };
        if !list.contains(&pages) {
            list.push(pages);
        }
    }
    if !matched.is_empty() {
        (None, matched)
    } else if !partial.is_empty() {
        (Some(Problem::QuotePageRange), partial)
    } else if !other.is_empty() {
        (Some(Problem::QuoteOnOtherPage), other)
    } else {
        (Some(Problem::QuotePageUnknown), known)
    }
}

/// Whether printed page `page` is in a page locator such as `12`, `12-14`
/// or `xii, 15`.
fn on_page(locator: &str, page: &str) -> bool {
    let printed = page_number(page);
    locator.split([',', '&', ';']).map(str::trim).any(|part| {
        // A label such as `A-3` is a page, not a range.
        if part == page {
            return true;
        }
        if ibis_core::locator::prefixed_page(part) {
            return false;
        }
        if let Some((first, last)) = ibis_core::locator::prefixed_range(part) {
            return first == page || last == page;
        }
        // `12f` is this page and the next; `12ff` this page on.
        let (part, more) = if let Some(part) = part.strip_suffix("ff.").or_else(|| part.strip_suffix("ff")) {
            (part, u64::MAX)
        } else if let Some(part) = part.strip_suffix("f.").or_else(|| part.strip_suffix('f')) {
            (part, 1)
        } else {
            (part, 0)
        };
        let mut ends = part.splitn(2, ['-', '\u{2013}', '\u{2014}']).map(str::trim);
        let (first, last) = (ends.next().unwrap_or_default(), ends.next());
        let expanded;
        let last = if let Some(end) = last
            && !end.is_empty()
            && end.len() < first.len()
            && first.bytes().chain(end.bytes()).all(|b| b.is_ascii_digit())
        {
            expanded = format!("{}{end}", &first[..first.len() - end.len()]);
            Some(expanded.as_str())
        } else {
            last
        };
        if first == page || last == Some(page) {
            return true;
        }
        let (Some((roman, start, lower)), Some((printed_roman, page, letter))) = (page_number(first), printed) else {
            return false;
        };
        let (end_roman, end, upper) = match last.map(page_number) {
            Some(Some(last)) => last,
            Some(None) => return false,
            None => (roman, start.saturating_add(more), lower),
        };
        // Arabic and Roman pages are two sequences: `ii` is never page 2.
        roman == printed_roman
            && end_roman == roman
            && (start..=end.max(start)).contains(&page)
            && (page != start || letter.zip(lower).is_none_or(|(p, lo)| p >= lo))
            && (page != end || letter.zip(upper).is_none_or(|(p, hi)| p <= hi))
    })
}

/// A printed page as a number, and whether it is a Roman numeral: `12`,
/// `12a` (a lettered part of page 12) or `xiv`.
fn page_number(text: &str) -> Option<(bool, u64, Option<u8>)> {
    let text = text.trim();
    let digits = text.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if !digits.is_empty() && digits.len() + 1 >= text.len() && digits.bytes().all(|b| b.is_ascii_digit()) {
        let letter = text.as_bytes().get(digits.len()).copied();
        return digits.parse().ok().map(|page| (false, page, letter));
    }
    if text.bytes().any(|c| c.is_ascii_lowercase()) && text.bytes().any(|c| c.is_ascii_uppercase()) {
        return None;
    }
    ibis_core::locator::roman(text).map(|page| (true, page, None))
}

/// CSL-JSON records by citation key, without the file-local `id`.
fn by_key(text: &str) -> BTreeMap<String, Value> {
    let Ok(Value::Array(records)) = serde_json::from_str::<Value>(text) else {
        return BTreeMap::new();
    };
    records
        .into_iter()
        .filter_map(|mut record| {
            let fields = record.as_object_mut()?;
            fields.remove("id");
            let key = fields.get("citation-key")?.as_str()?.to_owned();
            Some((key, record))
        })
        .collect()
}

mod authorities;
mod copy;
mod fields;
mod placement;
pub(crate) use fields::{bibliography_heading, field_record, instruction, spot, stamp, with_heading, with_id};
pub use placement::{
    CitationPlace, MoveStep, PlacementRequest, PlacementResult, SpacedCitation, WordInsertion, WordParagraph,
    WordPlacement, WordSelection, WordStep, citation_spaces, plan_placement, plan_word_placement,
};
mod format;
mod marks;
mod missing;
mod pages;
pub(crate) use fields::Cited as CitedInField;
pub use fields::{
    CorrectedCite, Field, FieldCite, FieldEdit, FieldIndent, FieldSet, FieldsAnswer, FieldsApp, FieldsRefusal,
    FieldsRequest, FieldsResult, HeadingEdit, KeptField, KeptReason, ReviewRequest,
};
pub use format::{FormatIssue, FormatRefusal, FormatReport, FormatRequest, FormatResult, Issue as FormatIssueKind};
pub(crate) use marks::OpenMark;
pub use missing::{MissingHelp, missing_work};
pub use pages::{
    PageCorrection, PagesRefusal, PagesRequest, PagesResult, PagesReview, PagesWritten, UnresolvedPage,
    UnresolvedReason,
};
mod own_bibliography;
pub use own_bibliography::{BibliographyName, bibliography_files};
pub(crate) use own_bibliography::{named_from as bibliography_names, sibling_bibliography};
mod reference_set;
mod revision;
mod written;
pub use reference_set::{ReferenceSetEdit, ReferenceSetRequest, ReferenceSetResult, SetOffer};
pub use revision::{CitedRevision, Revision, RevisionChange, RevisionReview};
pub use written::Written;

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;

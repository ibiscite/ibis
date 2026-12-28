//! `ibis correct-pages`: new page numbers for a manuscript whose source was
//! replaced by one with pages inserted. The quotation beside each citation is
//! looked up in the attached file by its words. Only a citation whose words are
//! in one place, on a page with a printed number nothing else has, gets a
//! correction; every other page citation that could not be confirmed is listed
//! with the reason. A person picks corrections one by one, and only those are
//! made, in a new copy. The review is made again before that copy is written,
//! so a manuscript, library or attachment that changed since refuses it.

use super::super::reading::QuoteDoubt;
use super::super::{Cancellation, Engine, error, health};
use super::copy::{CopyError, CopyPaths};
use super::{CheckedQuote, Finding, ManuscriptKind, Problem, ResolvedKey, on_page, page_number, stop};
use ibis_core::contract::{
    Cite, Cited, EngineError, ErrorCode, Fingerprint, Locator, LocatorTerm, MAX_TEXT_BYTES, Manuscript, Place, TextKind,
};
use ibis_core::syntax::manuscript::{NewPages, Places, page_replacement};
use ibis_sources::document::Refusal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Review the cited pages of `document`, or write the corrections named in `apply`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PagesRequest {
    /// The manuscript. It is never changed.
    pub document: PathBuf,
    /// The `id` of each correction to make, from a review of the same files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apply: Vec<String>,
    /// With `apply`: a new file of the same kind; nothing already there is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum PagesResult {
    Review(PagesReview),
    Written(PagesWritten),
    Refused(PagesRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PagesReview {
    pub kind: ManuscriptKind,
    /// Pages found for certain, in document order. None is chosen for you.
    pub corrections: Vec<PageCorrection>,
    /// Cited pages that could not be confirmed or corrected, in document order.
    pub unresolved: Vec<UnresolvedPage>,
    /// Included files, which this review does not cover.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PagesWritten {
    pub applied: Vec<PageCorrection>,
    /// Corrections that were offered and not chosen.
    pub left: usize,
    pub unresolved: Vec<UnresolvedPage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PageCorrection {
    /// Names this correction of these exact files; anything that changes them changes it.
    pub id: String,
    pub place: Place,
    pub key: String,
    /// The words that were found.
    pub quote: String,
    /// The page as cited, and the printed page the words are on now.
    pub from: String,
    pub to: String,
    /// The whole citation before and after, on one line.
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnresolvedPage {
    pub place: Place,
    pub key: String,
    pub page: String,
    pub reason: UnresolvedReason,
    /// Printed pages that may help find the right one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
}

/// Why a cited page has no correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnresolvedReason {
    /// No quotation stands beside the citation.
    NoQuotation,
    /// The citation names several references.
    SeveralReferences,
    /// The key does not name one reference.
    Reference,
    /// The words are not in the reference's attachments.
    NotFound,
    /// Only similar words, or only the quotation's beginning, were found.
    Similar,
    /// A page or an attachment could not be read, so the words may be there too.
    Unread,
    /// The file has no printed page number for the words.
    PagesUnknown,
    /// The words or the page number occur more than once, or attached files disagree.
    SeveralPlaces,
    /// The quotation is edited or too short to identify a passage.
    Shortened,
    /// The page is written in a way that cannot be changed safely.
    Unwritable,
    /// Pages can be reviewed in this kind of document, but not written.
    DocumentKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reason", content = "detail", rename_all = "kebab-case")]
pub enum PagesRefusal {
    /// The document could not be read.
    Document(Refusal),
    /// A chosen correction no longer follows from the manuscript, library and attachments.
    Changed,
    /// Pages can be reviewed in this kind of document, but not written.
    DocumentKind,
    /// Something is already at the output path.
    OutputExists,
    /// The output path is the document itself.
    SameFile,
    /// The output's extension is not the document's kind.
    OutputKind,
    /// The output could not be written there.
    OutputUnwritable,
}

/// One correction's bytes in the manuscript, and what its citation then says.
struct Edit {
    range: Range<usize>,
    written: String,
    locator: Locator,
}

struct Reviewed {
    review: PagesReview,
    /// One for each correction of the review.
    edits: Vec<Edit>,
    fingerprint: Fingerprint,
    health: health::SourceHealth,
}

impl Engine {
    /// Review a manuscript's cited pages, or write a copy with the chosen corrections.
    pub fn correct_pages(
        &self,
        request: &PagesRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<PagesResult>, EngineError> {
        cancel.check()?;
        if request.apply.is_empty() != request.output.is_none() {
            return Err(error(ErrorCode::BadInput));
        }
        let (document, _) = self.asked(&request.document)?;
        if let Some(output) = &request.output {
            match TextKind::of(&document) {
                None => return self.pages_refused(PagesRefusal::DocumentKind),
                kind if kind != TextKind::of(output) => return self.pages_refused(PagesRefusal::OutputKind),
                Some(_) => {}
            }
        }
        let reviewed = match self.review_pages(&document, cancel)? {
            Ok(reviewed) => reviewed,
            Err(refusal) => return self.pages_refused(refusal),
        };
        let source_health = reviewed.health.clone();
        let value = match &request.output {
            None => PagesResult::Review(reviewed.review),
            Some(output) => match self.write_pages(&document, output, &request.apply, reviewed, cancel)? {
                Ok(written) => PagesResult::Written(written),
                Err(refusal) => PagesResult::Refused(refusal),
            },
        };
        Ok(health::Checked { source_health, value })
    }

    fn pages_refused(&self, refusal: PagesRefusal) -> Result<health::Checked<PagesResult>, EngineError> {
        Ok(health::Checked {
            source_health: health::SourceHealth::of(self.state()?.libraries.values()),
            value: PagesResult::Refused(refusal),
        })
    }

    fn review_pages(
        &self,
        document: &Path,
        cancel: &Cancellation,
    ) -> Result<Result<Reviewed, PagesRefusal>, EngineError> {
        let scanned = match self.scan_manuscript(document, cancel)? {
            Ok(scanned) => scanned,
            Err(refusal) => return Ok(Err(PagesRefusal::Document(refusal))),
        };
        if !scanned.manuscript.complete() {
            return Ok(Err(PagesRefusal::Document(Refusal::TooLarge)));
        }
        let fingerprint = scanned.fingerprint.clone().ok_or_else(|| error(ErrorCode::Internal))?;
        let quotes = self.quotes_by_citation(&scanned, cancel)?;
        let kind = TextKind::of(document);
        // The words were looked up for the text as it was scanned.
        let bytes = match kind {
            None => Vec::new(),
            Some(_) => match ibis_sources::document::read(document, MAX_TEXT_BYTES as u64, stop(cancel)) {
                Ok(bytes) if Fingerprint::of_bytes(&bytes) == fingerprint => bytes,
                Ok(_) => return Ok(Err(PagesRefusal::Changed)),
                Err(refusal) => {
                    cancel.check()?;
                    return Ok(Err(PagesRefusal::Document(refusal)));
                }
            },
        };
        let text = std::str::from_utf8(&bytes).map_err(|_| error(ErrorCode::Internal))?;
        let body = without_mark(text);
        let mark = text.len() - body.len();
        let mut places = Places::new(body);
        let keys: HashMap<&str, &Result<ResolvedKey, Problem>> =
            scanned.keys.iter().map(|(key, found)| (key.as_str(), found)).collect();
        let mut review = PagesReview {
            kind: scanned.kind,
            corrections: Vec::new(),
            unresolved: Vec::new(),
            unread_files: scanned.manuscript.unread_files.clone(),
        };
        let mut edits = Vec::new();
        for (cited, quote) in scanned.manuscript.citations.iter().zip(quotes) {
            cancel.check()?;
            let (reason, pages) = match &quote {
                // Another copy of the words may be the one that was cited.
                CheckedQuote::Passed { repeated: true } => (UnresolvedReason::SeveralPlaces, Vec::new()),
                CheckedQuote::Passed { repeated: false } => continue,
                CheckedQuote::Unlooked if cited.quote.is_none() => (UnresolvedReason::NoQuotation, Vec::new()),
                CheckedQuote::Unlooked => (UnresolvedReason::Reference, Vec::new()),
                // The page cited is still one end of the words.
                CheckedQuote::Problem(finding, doubt)
                    if finding.problem == Problem::QuotePageRange && *doubt != Some(QuoteDoubt::Repeated) =>
                {
                    continue;
                }
                CheckedQuote::Problem(finding, doubt) => {
                    let found = keys.get(finding.key.as_deref().unwrap_or_default());
                    let edit = corrected(cited, finding, *doubt)
                        .and_then(|pages| {
                            let kind = kind.ok_or(UnresolvedReason::DocumentKind)?;
                            edit(kind, body, &mut places, cited, &pages, &*stop(cancel))
                                .ok_or(UnresolvedReason::Unwritable)
                        })
                        .and_then(|edit| match found {
                            Some(Ok(found)) => Ok((edit, found)),
                            _ => Err(UnresolvedReason::Reference),
                        });
                    match edit {
                        Ok(((whole, edit), found)) => {
                            review.corrections.push(correction(
                                cited,
                                finding,
                                found,
                                &fingerprint,
                                &body[whole.clone()],
                                &whole,
                                &edit,
                            ));
                            edits.push(Edit {
                                range: edit.range.start + mark..edit.range.end + mark,
                                ..edit
                            });
                            continue;
                        }
                        Err(reason) => (reason, finding.pages.clone()),
                    }
                }
            };
            // A scan of unread PDF pages counts them; those are not printed numbers.
            let pages = if reason == UnresolvedReason::Unread {
                Vec::new()
            } else {
                pages
            };
            for (cite, page) in cited.cites.iter().filter_map(|cite| Some((cite, page(cite)?))) {
                let unknown = matches!(keys.get(cite.key.as_str()), Some(Err(_)));
                review.unresolved.push(UnresolvedPage {
                    place: cited.place,
                    key: one_line(&cite.key),
                    page: one_line(page),
                    reason: if unknown { UnresolvedReason::Reference } else { reason },
                    pages: pages.clone(),
                });
            }
        }
        cancel.check()?;
        Ok(Ok(Reviewed {
            review,
            edits,
            fingerprint,
            health: health::SourceHealth::of(scanned.state.libraries.values()),
        }))
    }

    fn write_pages(
        &self,
        document: &Path,
        output: &Path,
        apply: &[String],
        reviewed: Reviewed,
        cancel: &Cancellation,
    ) -> Result<Result<PagesWritten, PagesRefusal>, EngineError> {
        let chosen: HashSet<&str> = apply.iter().map(String::as_str).collect();
        let offered = reviewed.review.corrections.len();
        let (applied, edits): (Vec<_>, Vec<_>) = reviewed
            .review
            .corrections
            .into_iter()
            .zip(reviewed.edits)
            .filter(|(correction, _)| chosen.contains(correction.id.as_str()))
            .unzip();
        if applied.len() != chosen.len() {
            return Ok(Err(PagesRefusal::Changed));
        }
        let (Some(reader), Some(kind)) = (&self.documents, TextKind::of(document)) else {
            return Err(error(ErrorCode::Internal));
        };
        let paths = CopyPaths::new(document, output)?;
        let (bytes, output) = match paths.read(cancel) {
            Ok(copy) => copy,
            Err(reason) => return refused(reason, cancel),
        };
        if Fingerprint::of_bytes(&bytes) != reviewed.fingerprint {
            return Ok(Err(PagesRefusal::Changed));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| error(ErrorCode::Internal))?;
        let mut copy = String::with_capacity(text.len());
        let mut at = 0;
        for edit in &edits {
            let kept = text
                .get(at..edit.range.start)
                .ok_or_else(|| error(ErrorCode::Internal))?;
            copy.push_str(kept);
            copy.push_str(&edit.written);
            at = edit.range.end;
        }
        copy.push_str(text.get(at..).ok_or_else(|| error(ErrorCode::Internal))?);
        // Read both whole again: the chosen pages, and nothing else, may differ.
        let read = |text: &str| reader.scan_text(kind, without_mark(text), &*stop(cancel));
        let (before, after) = match (read(text), read(&copy)) {
            (Ok(before), Ok(after)) => (before, after),
            (Err(refusal), _) | (_, Err(refusal)) => {
                cancel.check()?;
                return Ok(Err(PagesRefusal::Document(refusal)));
            }
        };
        let changed = applied
            .iter()
            .zip(&edits)
            .map(|(correction, edit)| (correction.place, &edit.locator))
            .collect();
        if !only_changed(&before, &after, &changed) {
            return Ok(Err(PagesRefusal::Document(Refusal::Mismatch)));
        }
        match ibis_sources::document::read(document, MAX_TEXT_BYTES as u64, stop(cancel)) {
            Ok(now) if now == bytes => {}
            _ => {
                cancel.check()?;
                return Ok(Err(PagesRefusal::Changed));
            }
        }
        if let Err(reason) = output.create(copy.as_bytes(), cancel) {
            return refused(reason, cancel);
        }
        Ok(Ok(PagesWritten {
            left: offered - applied.len(),
            applied,
            unresolved: reviewed.review.unresolved,
        }))
    }
}

fn refused(reason: CopyError, cancel: &Cancellation) -> Result<Result<PagesWritten, PagesRefusal>, EngineError> {
    Ok(Err(match reason {
        CopyError::Document(reason) => {
            cancel.check()?;
            PagesRefusal::Document(reason)
        }
        CopyError::Engine(reason) => return Err(reason),
        CopyError::SameFile => PagesRefusal::SameFile,
        CopyError::OutputExists => PagesRefusal::OutputExists,
        CopyError::OutputUnwritable => PagesRefusal::OutputUnwritable,
    }))
}

fn without_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn page(cite: &Cite) -> Option<&str> {
    let locator = cite.locator.as_ref()?;
    (locator.term == LocatorTerm::Page).then_some(locator.value.as_str())
}

/// The printed page or range a moved quotation is certainly on.
fn corrected<'a>(
    cited: &Cited,
    finding: &'a Finding,
    doubt: Option<QuoteDoubt>,
) -> Result<NewPages<'a>, UnresolvedReason> {
    use UnresolvedReason::*;
    if cited.cites.len() != 1 {
        return Err(SeveralReferences);
    }
    match finding.problem {
        Problem::QuoteOnOtherPage => {}
        Problem::QuotePageDiffers | Problem::QuotePageRange => return Err(SeveralPlaces),
        Problem::QuotePageUnknown => return Err(PagesUnknown),
        Problem::QuoteNotFound => return Err(NotFound),
        Problem::QuoteSimilar | Problem::QuoteBeginning => return Err(Similar),
        _ => return Err(Unread),
    }
    match doubt {
        Some(QuoteDoubt::Unread) => return Err(Unread),
        Some(QuoteDoubt::Repeated) => return Err(SeveralPlaces),
        None => {}
    }
    let [found] = finding.pages.as_slice() else {
        return Err(SeveralPlaces);
    };
    if !finding.files.is_empty() {
        return Err(SeveralPlaces);
    }
    if !cited.quote.as_deref().is_some_and(identifies) {
        return Err(Shortened);
    }
    if cited.live.is_some() || cited.scan {
        return Err(DocumentKind);
    }
    let label = |page: &str| {
        page.contains(|c: char| c.is_ascii_alphanumeric())
            && page.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    // A printed label never holds an en dash; between two it makes a range.
    let pages = match found.split_once('–') {
        None => NewPages {
            first: found,
            last: None,
        },
        Some((first, last)) => {
            let ascending = matches!((page_number(first), page_number(last)),
                (Some((roman, from, _)), Some((other, to, _))) if roman == other && from < to);
            if !ascending {
                return Err(Unwritable);
            }
            NewPages {
                first,
                last: Some(last),
            }
        }
    };
    if !label(pages.first) || !pages.last.is_none_or(label) {
        return Err(Unwritable);
    }
    Ok(pages)
}

/// Whether a quotation has enough of the source's own words to name one passage.
fn identifies(quote: &str) -> bool {
    // Chinese and Japanese put no spaces between words.
    let unspaced = quote
        .chars()
        .filter(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'))
        .count();
    !quote.contains(['[', '…']) && !quote.contains("...") && (quote.split_whitespace().count() >= 4 || unspaced >= 8)
}

/// The citation's bytes in `text`, and the edit that gives it these pages.
fn edit(
    kind: TextKind,
    text: &str,
    places: &mut Places<'_>,
    cited: &Cited,
    pages: &NewPages<'_>,
    stop: &dyn Fn() -> bool,
) -> Option<(Range<usize>, Edit)> {
    let start = places.offset(cited.place)?;
    let end = places.offset(cited.end?)?;
    let (range, written, locator) = page_replacement(kind, text.get(start..end)?, cited, pages, stop)?;
    let settled = on_page(&locator.value, pages.first) && pages.last.is_none_or(|last| on_page(&locator.value, last));
    settled.then_some((
        start..end,
        Edit {
            range: start + range.start..start + range.end,
            written,
            locator,
        },
    ))
}

fn correction(
    cited: &Cited,
    finding: &Finding,
    found: &ResolvedKey,
    document: &Fingerprint,
    citation: &str,
    whole: &Range<usize>,
    edit: &Edit,
) -> PageCorrection {
    let from = cited.cites.first().and_then(page).unwrap_or_default();
    let after = format!(
        "{}{}{}",
        &citation[..edit.range.start - whole.start],
        edit.written,
        &citation[edit.range.end - whole.start..]
    );
    let id = Fingerprint::of_bytes(
        [
            document.as_str(),
            &format!("{}:{}", cited.place.line, cited.place.column),
            finding.key.as_deref().unwrap_or_default(),
            found.item.library.as_str(),
            &found.item.key,
            found.cite.as_str(),
            citation,
            &after,
        ]
        .join("\0")
        .as_bytes(),
    );
    PageCorrection {
        id: id.as_str()[..16].to_owned(),
        place: cited.place,
        key: one_line(finding.key.as_deref().unwrap_or_default()),
        quote: one_line(cited.quote.as_deref().unwrap_or_default()),
        from: one_line(from),
        to: finding.pages.concat(),
        before: one_line(citation),
        after: one_line(&after),
    }
}

/// Manuscript text for a report: one line, with nothing a terminal obeys.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether two readings differ in the locators of `changed` and nothing else.
fn only_changed(before: &Manuscript, after: &Manuscript, changed: &BTreeMap<Place, &Locator>) -> bool {
    let mut met = 0;
    let citations = before.citations.len() == after.citations.len()
        && before.citations.iter().zip(&after.citations).all(|(old, new)| {
            let mut cites = old.cites.clone();
            if let Some(locator) = changed.get(&old.place) {
                met += 1;
                let [cite] = cites.as_mut_slice() else { return false };
                cite.locator = Some((*locator).clone());
            }
            cites == new.cites && old.place.line == new.place.line && old.narrative == new.narrative
        });
    let problems = |read: &Manuscript| {
        read.problems
            .iter()
            .map(|problem| (problem.place.line, problem.kind))
            .collect::<Vec<_>>()
    };
    citations
        && met == changed.len()
        && problems(before) == problems(after)
        && before.cites_everything == after.cites_everything
        && before.unread_files == after.unread_files
        && before.unresolved_includes == after.unresolved_includes
}

impl UnresolvedPage {
    /// The citation, and why its page was left alone.
    pub(crate) fn message(&self, say: impl Fn(&str, &[(&str, &str)]) -> String) -> String {
        use UnresolvedReason::*;
        let why = say(
            match self.reason {
                NoQuotation => "home-pages-no-quotation",
                SeveralReferences => "home-pages-several-references",
                Reference => "home-pages-reference",
                NotFound => "home-pages-not-found",
                Similar => "home-pages-similar",
                Unread => "home-pages-unread",
                PagesUnknown => "home-pages-unknown",
                SeveralPlaces => "home-pages-several-places",
                Shortened => "home-pages-shortened",
                Unwritable => "home-pages-unwritable",
                DocumentKind => "home-pages-document-kind",
            },
            &[],
        );
        let args = [
            ("key", self.key.as_str()),
            ("page", self.page.as_str()),
            ("why", why.as_str()),
        ];
        if self.pages.is_empty() {
            return say("home-pages-unresolved", &args);
        }
        let pages = self.pages.join(", ");
        say(
            "home-pages-unresolved-found",
            &[&args[..], &[("pages", pages.as_str())]].concat(),
        )
    }
}

impl PagesRefusal {
    pub(crate) fn message(&self, words: crate::home::Words) -> String {
        match self {
            Self::Document(reason) => words.document_refusal(*reason),
            Self::Changed => words.get("home-pages-changed"),
            Self::DocumentKind => words.get("home-pages-limits"),
            Self::OutputExists | Self::SameFile | Self::OutputKind | Self::OutputUnwritable => {
                words.get("home-finish-destination")
            }
        }
    }
}

impl PagesResult {
    pub(crate) fn summary(&self, language: ibis_core::contract::Language) -> String {
        let words = crate::home::Words(language);
        let say = |id: &str, args: &[(&str, &str)]| words.with(id, args);
        let listed = |pages: &[UnresolvedPage]| {
            pages
                .iter()
                .map(|page| format!("{}:{}  {}", page.place.line, page.place.column, page.message(say)))
                .collect::<Vec<_>>()
        };
        match self {
            Self::Review(review) => {
                let mut lines = vec![review.count(language)];
                lines.extend(review.corrections.iter().map(|found| {
                    format!(
                        "{}  {}:{}  {} → {}",
                        found.id, found.place.line, found.place.column, found.before, found.after
                    )
                }));
                lines.extend(listed(&review.unresolved));
                if !review.corrections.is_empty() {
                    lines.push(say("home-pages-apply", &[]));
                }
                lines.push(say("home-pages-limits", &[]));
                lines.join("\n")
            }
            Self::Written(written) => {
                let mut lines = vec![written.count(language)];
                lines.extend(listed(&written.unresolved));
                lines.join("\n")
            }
            Self::Refused(refusal) => refusal.message(words),
        }
    }
}

impl PagesReview {
    pub(crate) fn count(&self, language: ibis_core::contract::Language) -> String {
        let counts = [
            ("corrections", self.corrections.len()),
            ("unresolved", self.unresolved.len()),
        ];
        crate::catalogue::counted_in(language, "home-pages-found", &[], &counts).unwrap_or_default()
    }
}

impl PagesWritten {
    pub(crate) fn count(&self, language: ibis_core::contract::Language) -> String {
        let counts = [
            ("changed", self.applied.len()),
            ("left", self.left),
            ("unresolved", self.unresolved.len()),
        ];
        crate::catalogue::counted_in(language, "home-pages-saved", &[], &counts).unwrap_or_default()
    }
}

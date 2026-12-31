use super::{Target, Words, Work};
use crate::abilities::bib;
use crate::chosen::{self, Chosen};
use crate::write::{WriteError, WriteProblem};
use crate::{DocumentProblem, Finding, PagesRequest, PagesResult, UnresolvedPage, outputs, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{CitationResult, ErrorCode, OutputSpec, Place};
use ibis_core::syntax::manuscript::comments::Source;
use ibis_sources::document::{Kind, Refusal};
use std::path::{Path, PathBuf};

pub(crate) const EXTENSIONS: &[&str] = &[
    "docx",
    "odt",
    "md",
    "tex",
    "qmd",
    "typ",
    "rmd",
    Source::Python.extension(),
    Source::Rust.extension(),
];

pub(super) fn checks_citations(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| EXTENSIONS.iter().any(|name| ext.eq_ignore_ascii_case(name)))
}

/// What only an additional check of the document window reads. Asking the
/// abilities instead would link the whole engine into the GNOME app.
const ALSO_CHECKED: &[&str] = &["txt", "markdown"];

/// File names accepted by the document window, including its additional checks.
pub fn names_a_document(path: &Path) -> bool {
    checks_citations(path)
        || path
            .extension()
            .is_some_and(|ext| ALSO_CHECKED.iter().any(|name| ext.eq_ignore_ascii_case(name)))
}

#[test]
fn a_document_is_what_the_window_checks() {
    assert_eq!(window_extensions(), [EXTENSIONS, ALSO_CHECKED].concat());
}

/// An extra file type offered in the document window never becomes a picker input.
pub(super) fn window_extensions() -> Vec<String> {
    let mut names: Vec<_> = EXTENSIONS.iter().map(|ext| (*ext).to_owned()).collect();
    for ext in crate::abilities::file_checks()
        .filter_map(|ability| ability.file_types())
        .flatten()
    {
        if !names.iter().any(|name| name == *ext) {
            names.push((*ext).to_owned());
        }
    }
    names
}

use HomeExportFormat::*;

pub(super) const RICH_TEXT: (&str, &str) = ("home-export-rich-text", "rtf");
pub(crate) struct Format {
    pub kind: HomeExportFormat,
    pub label: &'static str,
    pub extension: &'static str,
    pub preset: &'static str,
    pub copy: Option<&'static str>,
}

const fn format(
    kind: HomeExportFormat,
    label: &'static str,
    extension: &'static str,
    preset: &'static str,
    copy: Option<&'static str>,
) -> Format {
    Format {
        kind,
        label,
        extension,
        preset,
        copy,
    }
}

pub(crate) const FORMATS: &[Format] = &[
    format(
        Bibtex,
        "home-export-bibtex",
        "bib",
        "bibtex",
        Some("picker-row-copy-bibtex"),
    ),
    format(Ris, "home-export-ris", "ris", "ris", Some("picker-row-copy-ris")),
    format(
        CslJson,
        "home-export-csl-json",
        "json",
        "csl-json",
        Some("picker-row-copy-csl-json"),
    ),
    format(Csv, "home-export-csv", "csv", "csv", None),
    format(CitationCff, "home-export-cff", "cff", "citation-cff", None),
    format(ReadingListHtml, "home-export-html", "html", outputs::READING_LIST, None),
    format(
        ReadingListMarkdown,
        "home-export-markdown",
        "md",
        outputs::READING_LIST,
        None,
    ),
    format(
        ReadingListText,
        "home-export-text",
        "txt",
        outputs::READING_LIST,
        Some("word-pane-reading-list"),
    ),
];

pub(crate) fn exports(words: Words, document: Option<&Path>) -> Vec<HomeExport> {
    let references = words.get("home-references-filename");
    let stem = document
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .unwrap_or(&references);
    FORMATS
        .iter()
        .map(|entry| {
            let format = entry.kind;
            let extension = entry.extension;
            let basename = if matches!(format, CitationCff) {
                "CITATION".into()
            } else if document
                .and_then(Path::extension)
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
            {
                format!("{stem}-{references}")
            } else {
                stem.to_owned()
            };
            HomeExport {
                format,
                label: words.get(entry.label),
                file: HomeSave {
                    basename,
                    extension: extension.into(),
                },
            }
        })
        .collect()
}

/// The names of `files`, as seen from the folder of `document`.
fn beside(document: &Path, files: &[crate::BibliographyName]) -> String {
    let folder = document.parent().unwrap_or(document);
    let name = |file: &PathBuf| {
        let shown = file.strip_prefix(folder).unwrap_or(file).to_string_lossy();
        ibis_core::syntax::manuscript::bibliography_label(&shown)
    };
    files
        .iter()
        .map(|file| file.as_ref().map(name).unwrap_or_else(Clone::clone))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The only `.bib` beside a text that names none, when it has a key the check missed.
/// Ibis says so and never uses it by itself: LaTeX and Pandoc wouldn't find it either.
pub(crate) fn unnamed_bibliography(document: &Path, missing: &[&str]) -> Option<String> {
    ibis_core::contract::TextKind::of(document).filter(|_| !missing.is_empty())?;
    let folder = document.parent()?.to_owned();
    let list = ibis_sources::inspect_io(move || {
        let files = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
        let is_list = |file: &PathBuf| file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"));
        let mut lists = files.filter(is_list).take(2);
        lists.next().filter(|_| lists.next().is_none())
    })??;
    let text = crate::write::bib::read(&list).ok()?;
    let file = ibis_sources::bibtex_edit::BibFile::read(&text).ok()?;
    let name = list.file_name()?.to_string_lossy().into_owned();
    missing.iter().any(|key| file.defines(key)).then_some(name)
}

impl Work {
    /// The document the person chose, resolved here once for the whole job.
    pub(super) fn document(&self, path: String) -> Result<HomeDocument, String> {
        self.supported(Path::new(&path))?;
        let real = chosen::file(Path::new(&path)).map_err(|error| self.words.error(error))?;
        self.known(real)
    }

    /// The document a report was made of, while its place is still itself: a
    /// link put there since leads to a document the person never opened.
    pub(crate) fn standing(&self, path: &str) -> Result<HomeDocument, String> {
        let document = Chosen::saved(Path::new(path));
        if !document.stands() {
            return Err(self.words.error(WriteError::from(WriteProblem::LinkMoved).into()));
        }
        self.known(document)
    }

    /// The document of a report Ibis made: its real place, not looked up again.
    pub(crate) fn known(&self, document: Chosen) -> Result<HomeDocument, String> {
        self.supported(&document)?;
        let path = PathBuf::from(document)
            .into_os_string()
            .into_string()
            .map_err(|_| self.words.get("home-unsupported-document"))?;
        let document = Path::new(&path);
        let mut actions = Vec::new();
        if checks_citations(document) {
            actions.push(self.action(Target::CheckDocument { path: path.clone() }));
        }
        // Opening a script with the system's default app can run it.
        if Source::of(document).is_none() {
            actions.push(self.action(Target::OpenDocument { path: path.clone() }));
        }
        actions.push(self.action(Target::Reveal { path: path.clone() }));
        for ability in crate::abilities::file_checks().filter(|ability| ability.accepts_file(document)) {
            if let Some(extensions) = ability.file_types() {
                actions.push(self.action(Target::WithFile {
                    id: ability.id,
                    path: path.clone(),
                    extensions,
                }));
            }
        }
        Ok(HomeDocument {
            actions,
            name: document.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            path,
        })
    }

    /// Where a new file the person named goes.
    pub(crate) fn destination(&self, path: &str) -> Result<PathBuf, String> {
        let real = chosen::destination(absolute(path, self.words)?);
        real.map(PathBuf::from).map_err(|error| self.words.error(error))
    }

    fn supported(&self, document: &Path) -> Result<(), String> {
        if !document.is_absolute() || !names_a_document(document) {
            return Err(self.words.get("home-unsupported-document"));
        }
        Ok(())
    }

    pub(super) fn check(&self, document: HomeDocument, allow_online: bool) -> Result<HomeResult, String> {
        self.check_against(document, allow_online, None)
    }

    /// The same check, also against the reference set saved at `set`.
    pub(crate) fn check_against(
        &self,
        document: HomeDocument,
        allow_online: bool,
        comparison: Option<(&Path, &str)>,
    ) -> Result<HomeResult, String> {
        let set = comparison.map(|(path, _)| path);
        self.phase("home-checking")?;
        // Before anything is read, so no save in between is missed. A
        // comparison with a saved set stays as it was asked for.
        if set.is_none() {
            self.sources.set(Some(self.sources(&document)));
        }
        let path = Path::new(&document.path);
        let (check, reviews) = self
            .engine
            .check_with_links_against(path, set, &self.cancel, |engine, check| {
                crate::abilities::reviews(engine, path, set, check, &self.cancel)
            })
            .map_err(|error| self.words.error(error))?;
        if let Some(links) = &check.online
            && let Some(hash) = &links.fingerprint
        {
            let _ = self.fingerprint.set((hash.clone(), links.unresolved));
        }
        let report = crate::abilities::window::Manuscript {
            carry: self.offers_carry(&document.path),
            comparison,
            allow_online,
            check,
            reviews,
            document: document.clone(),
        }
        .report(self)?;
        self.checked_path.set(Some(document.path));
        Ok(report)
    }

    pub(crate) fn remember_cited(&self, record: &ibis_core::contract::Record) {
        self.shown.record(record);
        self.works.borrow_mut().push((
            record.id.clone(),
            crate::service::verification::ConfirmedWork::read(record),
        ));
    }

    /// The report after a change to the document, with its one undo.
    pub(crate) fn written(&self, document: HomeDocument) -> Result<HomeResult, String> {
        // A failed or cancelled recheck must not lose the receipt for a completed write.
        let mut result = self.check(document.clone(), false).unwrap_or_else(|message| {
            self.targets.take();
            report(message, Vec::new(), None)
        });
        if let HomeResult::Report { report } = &mut result {
            report.undo = self.undo_offer(Path::new(&document.path));
        }
        Ok(result)
    }

    /// The repaired or filled citation in this document that Undo can still take back,
    /// whichever window made it.
    pub(crate) fn undo_offer(&self, document: &Path) -> Option<Box<UndoOffer>> {
        use crate::write::undo;
        let store = self.engine.project_store().ok()?;
        let real = ibis_sources::real_path(document).ok()?;
        let offer = undo::offers(&store)
            .into_iter()
            .rev()
            .find(|offer| matches!(&offer.step, undo::Step::Named { document: Some(path), .. } if path == &real))?;
        let undo::Step::Named { title: label, .. } = offer.step else {
            return None;
        };
        let change = offer.change;
        Some(Box::new(UndoOffer { change, label }))
    }

    pub(super) fn undo_rename(&self, change: &ibis_core::contract::Fingerprint) -> Result<HomeResult, String> {
        use crate::write::{WriteProblem, undo};
        let collection = self.engine.undo_collection(change);
        if let Some(claim) = collection.map_err(|error| self.words.error(error.into()))? {
            return Ok(report(
                self.words.left(&[], &[claim]).unwrap_or_default(),
                Vec::new(),
                None,
            ));
        }
        let undo = |store: crate::write::Proposals| {
            let offer = undo::offer(&store, change).ok_or(WriteProblem::Changed)?;
            let left = undo::undo(&store, &offer.file, change, &self.cancel)?;
            let document = match offer.step {
                undo::Step::Named {
                    document: Some(document),
                    ..
                } => document,
                _ => offer.file,
            };
            Ok((document, left.claims))
        };
        let (path, claims) = self
            .engine
            .project_store()
            .and_then(undo)
            .map_err(|error| self.words.error(error.into()))?;
        let document = self.known(Chosen::saved(&ibis_sources::plain_path(&path)))?;
        // The undo is written, whatever stops the new check.
        let mut result = self
            .check(document, false)
            .unwrap_or_else(|message| report(message, Vec::new(), None));
        if let HomeResult::Report { report } = &mut result
            && let Some(left) = self.words.left(&[], &claims)
        {
            report.message = format!("{left} {}", report.message);
        }
        Ok(result)
    }

    /// The references of the `.bib` files the document names, or `None` where it names none.
    /// Without one of them, another paper with the same key could go out in its place.
    pub(crate) fn named_bibliography(&self, document: &Path) -> Result<Option<crate::Engine>, String> {
        let own = self
            .engine
            .own_bibliography_engine(document, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        if own.failed.is_empty() {
            return Ok(own.engine);
        }
        let files = beside(document, &own.failed);
        Err(self.words.with("home-bib-unopened", &[("files", &files)]))
    }

    pub(crate) fn pages(
        &self,
        document: &HomeDocument,
        apply: Vec<String>,
        output: Option<PathBuf>,
    ) -> Result<PagesResult, String> {
        self.phase("home-checking")?;
        let path = PathBuf::from(&document.path);
        let own = self.named_bibliography(&path)?;
        let request = PagesRequest {
            document: path,
            apply,
            output,
        };
        own.as_ref()
            .unwrap_or(&self.engine)
            .correct_pages(&request, &self.cancel)
            .map(|result| result.value)
            .map_err(|error| self.words.error(error))
    }

    pub(crate) fn unresolved_pages(&self, document: &HomeDocument, pages: &[UnresolvedPage]) -> Vec<HomeFinding> {
        pages
            .iter()
            .map(|page| {
                let text = page.message(|id, args| self.words.with(id, args));
                self.finding(document, text, Some(page.place), HomeFindingKind::Quote)
            })
            .collect()
    }

    /// A copy of the document with the ticked corrections, if each still holds.
    pub(super) fn save_pages(
        &self,
        path: String,
        chosen: Vec<String>,
        destination: String,
    ) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        match self.pages(&document, chosen, Some(self.destination(&destination)?))? {
            PagesResult::Written(written) => Ok(report(
                written.count(self.words.0),
                self.unresolved_pages(&document, &written.unresolved),
                Some(destination),
            )),
            PagesResult::Refused(refusal) => Err(refusal.message(self.words)),
            PagesResult::Review(_) => Err(self.words.error(ErrorCode::Internal.into())),
        }
    }

    pub(crate) fn finding(
        &self,
        document: &HomeDocument,
        text: String,
        place: Option<Place>,
        kind: HomeFindingKind,
    ) -> HomeFinding {
        let paragraphs = Kind::of(Path::new(&document.path)).is_some();
        HomeFinding {
            kind,
            text,
            location: place.as_ref().map(|place| self.place(paragraphs, place)),
            place,
            action: Some(self.action(if Source::of(Path::new(&document.path)).is_some() {
                Target::Reveal {
                    path: document.path.clone(),
                }
            } else {
                Target::OpenDocument {
                    path: document.path.clone(),
                }
            })),
        }
    }

    /// Keep watching literal bibliography names even when a file is missing.
    /// Restoring it changes the report without a save to the manuscript.
    fn sources(&self, document: &HomeDocument) -> super::live::Sources {
        let (mut files, failed) =
            crate::bibliography_files(Path::new(&document.path), &self.cancel).unwrap_or_default();
        if files.is_empty()
            && failed.is_empty()
            && let Ok(found) = self.engine.libraries()
        {
            files.extend(
                found
                    .libraries
                    .iter()
                    .filter_map(|library| self.engine.file_path(&library.id).ok().flatten()),
            );
        } else {
            files.extend(failed.into_iter().flatten());
        }
        super::live::Sources::new(std::iter::once(PathBuf::from(&document.path)).chain(files))
    }

    /// “Paragraph 5” in Word and OpenDocument, “Line 5” in text files.
    pub(crate) fn place(&self, paragraphs: bool, place: &Place) -> String {
        let id = if place.aside {
            "home-place-aside"
        } else if paragraphs {
            "home-place-paragraph"
        } else {
            "home-place-line"
        };
        self.words.with(id, &[("line", &place.line.to_string())])
    }

    /// Each finding in words, and a missing key the library clearly has
    /// with the fix that adds it to the manuscript's own `.bib`.
    pub(crate) fn findings(
        &self,
        document: &HomeDocument,
        findings: Vec<Finding>,
        additions: &bib::Missing,
        quotes: &std::collections::BTreeMap<Place, Option<(String, &str)>>,
        fixes: &std::collections::BTreeMap<usize, Target>,
    ) -> Vec<HomeFinding> {
        findings
            .into_iter()
            .enumerate()
            .map(|(index, finding)| {
                let mut text = finding
                    .quote_message(str::to_owned, |id, args| self.words.with(id, args))
                    .unwrap_or_else(|| {
                        self.words.finding(
                            finding.problem,
                            finding.key.as_deref().unwrap_or_default(),
                            finding.current.as_deref(),
                            finding.line,
                        )
                    });
                if let Some(help) = &finding.help {
                    text = self.words.missing_help(text, help);
                }
                if let Some(revision) = &finding.revision {
                    let hint = revision.message(str::to_owned, |id, args| self.words.with(id, args));
                    text = self
                        .words
                        .with("home-check-hint", &[("finding", &text), ("hint", &hint)]);
                }
                let fix = finding
                    .key
                    .as_ref()
                    .filter(|_| finding.problem == DocumentProblem::Missing)
                    .and_then(|key| additions.each.get(key))
                    .cloned();
                let fix = fix.or_else(|| fixes.get(&index).cloned());
                let fix = fix.or_else(|| {
                    if !matches!(finding_kind(finding.problem), HomeFindingKind::Quote)
                        || finding.problem == DocumentProblem::QuoteWithoutLocator
                    {
                        return None;
                    }
                    let (doi, quote) = quotes.get(&finding.place?)?.as_ref()?;
                    let mut request = crate::request::AbilityRequest::of(crate::abilities::for_quotation()?.id);
                    request.document = Some(document.path.clone().into());
                    request.quotation = Some(Box::new(crate::abilities::Quotation {
                        doi: doi.clone(),
                        words: (*quote).to_owned(),
                        confirm: None,
                    }));
                    Some(Target::Ability { request, shown: None })
                });
                let mut shown = self.finding(document, text, finding.place, finding_kind(finding.problem));
                if let Some(target) = fix {
                    shown.action = Some(self.action(target));
                }
                shown
            })
            .collect()
    }
}

/// The words around the `length` bytes at `at` in `line`, at most about 50
/// characters either side, with an ellipsis where it was cut.
pub(crate) fn excerpt(line: &str, at: usize, length: usize) -> String {
    const SIDE: usize = 50;
    let start = line[..at].char_indices().rev().nth(SIDE).map_or(0, |(index, _)| index);
    let end_from = at + length;
    let end = line[end_from..]
        .char_indices()
        .nth(SIDE)
        .map_or(line.len(), |(index, _)| end_from + index);
    let mut text = String::new();
    if start > 0 {
        text.push('…');
    }
    text.push_str(line[start..end].trim());
    if end < line.len() {
        text.push('…');
    }
    text
}

pub(crate) fn export_summary(words: Words, mut summary: String, records: &CitationResult) -> String {
    let count = records
        .losses
        .iter()
        .filter(|loss| loss.field == ibis_core::contract::LossField::PublicationDate)
        .count();
    if count > 0 {
        summary.push(' ');
        summary.push_str(&words.counted("home-export-short-dates", &[("count", count)]));
    }
    summary
}

pub(crate) fn report(message: String, findings: Vec<HomeFinding>, saved: Option<String>) -> HomeResult {
    let mut report = plain_report(message, findings);
    report.saved = saved;
    HomeResult::Report { report }
}

pub(crate) fn plain_report(message: String, findings: Vec<HomeFinding>) -> HomeReport {
    HomeReport {
        actions: Vec::new(),
        tools: None,
        message,
        form: None,
        card: None,
        findings,
        saved: None,
        files: Vec::new(),
        citations: Vec::new(),
        note: None,
        fixes: None,
        batch: None,
        link: None,
        undo: None,
    }
}

pub(super) fn absolute(path: &str, words: Words) -> Result<&Path, String> {
    let path = Path::new(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(words.error(ErrorCode::BadInput.into()))
    }
}

pub(crate) fn export_output(
    format: HomeExportFormat,
    selected: Option<String>,
    saved: &settings::Settings,
) -> OutputSpec {
    let Some(entry) = FORMATS.iter().find(|entry| entry.kind == format) else {
        unreachable!()
    };
    let syntax = entry.preset;
    if syntax == outputs::READING_LIST {
        return OutputSpec::Csl {
            style: selected.unwrap_or_else(|| style(saved)),
        };
    }
    OutputSpec::Key {
        syntax: syntax.into(),
        command: None,
    }
}

pub(crate) fn export_text(format: HomeExportFormat, result: &CitationResult) -> std::borrow::Cow<'_, str> {
    match format {
        HomeExportFormat::ReadingListHtml => result.html.as_ref().map_or_else(
            || result.text.as_str().into(),
            |html| format!("<!doctype html>\n<meta charset=\"utf-8\">\n{html}\n").into(),
        ),
        HomeExportFormat::ReadingListMarkdown => {
            let mut list = String::new();
            let mut entries: Vec<(usize, Vec<_>)> = Vec::new();
            for node in &result.display.nodes {
                let Some(item) = node.item else { continue };
                match entries.last_mut() {
                    Some((last, runs)) if *last == item => runs.extend(&node.content),
                    _ => entries.push((item, node.content.iter().collect())),
                }
            }
            for (_, runs) in entries {
                let text: String = runs.iter().map(|run| run.text.as_str()).collect();
                if !text.trim().is_empty() {
                    list.push_str("- ");
                    crate::service::markdown_runs(&mut list, &runs, text.trim());
                    list.push('\n');
                }
            }
            list.into()
        }
        _ => result.text.as_str().into(),
    }
}

pub(crate) fn finding_kind(problem: DocumentProblem) -> HomeFindingKind {
    use DocumentProblem::*;
    match problem {
        TooLong
        | UncertainBranch
        | Unclosed
        | WithoutKey
        | TwoKeys
        | Locator
        | CitesEverything
        | BibliographyCaseDuplicate
        | BibliographyNotClosed => HomeFindingKind::Document,
        QuoteNotFound | QuoteSimilar | QuoteOnOtherPage | QuotePageDiffers | QuotePageRange | QuoteBeginning
        | QuotePageUnknown | QuoteUnchecked | QuoteUnclear | QuoteWithoutLocator => HomeFindingKind::Quote,
        _ => HomeFindingKind::Citation,
    }
}

pub(super) use outputs::document_style as style;

impl Words {
    pub(crate) fn document_refusal(self, refusal: Refusal) -> String {
        match refusal {
            Refusal::Unsupported => self.get("home-unsupported-document"),
            Refusal::TooLarge => self.error(ErrorCode::ResourceLimit.into()),
            _ => self.get("home-unreadable-document"),
        }
    }

    pub(crate) fn finding(
        self,
        problem: DocumentProblem,
        key: &str,
        current: Option<&str>,
        line: Option<usize>,
    ) -> String {
        use DocumentProblem::*;
        let id = match problem {
            Unclosed | WithoutKey | TwoKeys | Locator | InvalidScan => "home-check-marker",
            PageOutOfRange => "home-check-page-range",
            DamagedField => "home-check-field",
            TooLong => "home-incomplete-check",
            UncertainBranch => "document-tex-branch",
            Missing => "home-check-missing",
            Ambiguous | Duplicate => "home-check-ambiguous",
            Damaged | CutShort => "home-check-damaged",
            Renamed => "home-check-renamed",
            Changed => "home-check-changed",
            TitleChanged => "home-check-title-changed",
            LeftMark if current.is_none_or(str::is_empty) => "home-check-mark-empty",
            LeftMark => "home-check-mark",
            ProjectKeyChanged => "home-check-key-changed",
            NotInSet if key.is_empty() => "home-check-keyless-not-in-set",
            NotInSet => "home-check-not-in-set",
            TwiceInSet => "home-check-twice-in-set",
            Uncompared => "home-check-uncompared",
            CitesEverything => "home-check-everything",
            QuoteWithoutLocator => "home-check-quote-page",
            QuoteUnclear => "check-quote-unclear",
            QuoteUnchecked => "home-check-quote-unchecked",
            BibliographyCaseDuplicate => "home-check-bib-case-duplicate",
            BibliographyNotClosed => "home-check-bib-not-closed",
            _ => "home-check-review",
        };
        let line = line.map(|line| line.to_string()).unwrap_or_default();
        self.with(
            id,
            &[("key", key), ("current", current.unwrap_or_default()), ("line", &line)],
        )
    }

    /// A missing key's finding, with the likely typo and the work its words name.
    pub(crate) fn missing_help(self, finding: String, help: &crate::MissingHelp) -> String {
        let mut hints = Vec::new();
        if !help.near_keys.is_empty() {
            hints.push(self.with("home-check-near", &[("keys", &help.near_keys.join(", "))]));
        }
        let either = (help.candidates.iter().map(crate::missing_work))
            .reduce(|first, second| self.with("home-check-or", &[("first", &first), ("second", &second)]));
        if let Some(work) = either {
            hints.push(self.with("home-check-candidate", &[("work", &work)]));
        }
        if hints.is_empty() {
            return finding;
        }
        self.with("home-check-hint", &[("finding", &finding), ("hint", &hints.join(" "))])
    }
}

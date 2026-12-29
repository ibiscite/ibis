use super::references::record_title;
use super::{Rename, Target, Words, Work};
use crate::chosen::{self, Chosen};
use crate::request::{CitedAs, ItemSelector};
use crate::service::verification::ConfirmedWork;
use crate::write::{WriteError, WriteProblem};
use crate::{
    CheckResult, DocumentProblem, ExportRequest, ExportResult, Finding, FormatIssueKind, FormatRefusal, FormatRequest,
    FormatResult, PagesRequest, PagesResult, UnresolvedPage, online, outputs, settings,
};
use ibis_core::contract::change::ChangePresentation;
use ibis_core::contract::home::*;
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{
    CitationResult, ErrorCode, Fingerprint, ItemOutcome, ItemRef, LibraryObject, OutputSpec, Place, Snapshot,
};
use ibis_core::identifier::{public_doi, record_doi};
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

// Extra formats for the document window only. The citation picker keeps its existing file types.
pub(crate) const REPLY_ONLY: &[&str] = &["txt", "markdown"];

pub(super) fn reply_only(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| REPLY_ONLY.iter().any(|name| ext.eq_ignore_ascii_case(name)))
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

pub(super) fn exports(words: Words, document: Option<&Path>) -> Vec<HomeExport> {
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

/// The fields of the form for new related works.
const LABEL: &str = "label";
const SINCE: &str = "since";

impl Work {
    /// The document the person chose, resolved here once for the whole job.
    pub(super) fn document(&self, path: String) -> Result<HomeDocument, String> {
        self.supported(Path::new(&path))?;
        let real = chosen::file(Path::new(&path)).map_err(|error| self.words.error(error))?;
        self.known(real)
    }

    /// The document a report was made of, while its place is still itself: a
    /// link put there since leads to a document the person never opened.
    pub(super) fn standing(&self, path: &str) -> Result<HomeDocument, String> {
        let document = Chosen::saved(Path::new(path));
        if !document.stands() {
            return Err(self.words.error(WriteError::from(WriteProblem::LinkMoved).into()));
        }
        self.known(document)
    }

    /// The document of a report Ibis made: its real place, not looked up again.
    fn known(&self, document: Chosen) -> Result<HomeDocument, String> {
        self.supported(&document)?;
        let path = PathBuf::from(document)
            .into_os_string()
            .into_string()
            .map_err(|_| self.words.get("home-unsupported-document"))?;
        let document = Path::new(&path);
        let mut actions = Vec::new();
        if !reply_only(document) {
            actions.push(self.action(Target::CheckDocument { path: path.clone() }));
        }
        // Opening a script with the system's default app can run it.
        if Source::of(document).is_none() {
            actions.push(self.action(Target::OpenDocument { path: path.clone() }));
        }
        actions.push(self.action(Target::Reveal { path: path.clone() }));
        if crate::reviewer_reply::supported(document) {
            actions.push(self.action(Target::CompareReply { path: path.clone() }));
        }
        Ok(HomeDocument {
            actions,
            name: document.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            path,
        })
    }

    /// Where a new file the person named goes.
    pub(super) fn destination(&self, path: &str) -> Result<PathBuf, String> {
        let real = chosen::destination(absolute(path, self.words)?);
        real.map(PathBuf::from).map_err(|error| self.words.error(error))
    }

    fn supported(&self, document: &Path) -> Result<(), String> {
        let extension = document
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        if !document.is_absolute()
            || extension
                .as_deref()
                .is_none_or(|ext| !EXTENSIONS.contains(&ext) && !REPLY_ONLY.contains(&ext))
        {
            return Err(self.words.get("home-unsupported-document"));
        }
        Ok(())
    }

    pub(super) fn check(&self, document: HomeDocument, allow_online: bool) -> Result<HomeResult, String> {
        self.check_against(document, allow_online, None)
    }

    /// The same check, also against the reference set saved at `set`.
    pub(super) fn check_against(
        &self,
        document: HomeDocument,
        allow_online: bool,
        set: Option<&Path>,
    ) -> Result<HomeResult, String> {
        self.phase("home-checking")?;
        // Before anything is read, so no save in between is missed. A
        // comparison with a saved set stays as it was asked for.
        if set.is_none() {
            self.sources.set(Some(self.sources(&document)));
        }
        let crate::service::DocumentCheck {
            result,
            online: links,
            citations: cited,
            additions_file,
            saved_sets,
            marks,
        } = self
            .engine
            .check_with_links_against(Path::new(&document.path), set, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let CheckResult::Checked(checked) = result else {
            let CheckResult::Refused { reason, file } = result else {
                unreachable!()
            };
            if file == crate::Which::Set {
                return Err(self.words.get("home-set-unreadable"));
            }
            return Err(self.words.document_refusal(reason));
        };
        if let Some(links) = &links
            && let Some(hash) = &links.fingerprint
        {
            let _ = self.fingerprint.set((hash.clone(), links.unresolved));
        }
        let read = checked.read;
        let comments = read.kind == crate::service::ManuscriptKind::Comments;
        // Only a complete Office scan whose markers resolve can be formatted.
        // Notes are left as they are, so nothing in them stands in the way.
        // Checking the source text, DOIs or links does not change whether the markers resolve.
        let path = Path::new(&document.path);
        let finish = match read.kind {
            crate::service::ManuscriptKind::Docx => Some("docx"),
            crate::service::ManuscriptKind::Odt => Some("odt"),
            _ => None,
        }
        .filter(|_| {
            // A set can resolve keys that formatting would not find.
            set.is_none()
                && read.live == 0
                && cited.iter().any(|citation| !citation.place.aside)
                && read.findings.iter().all(|finding| {
                    finding.place.is_some_and(|place| place.aside)
                        || (finding.problem != DocumentProblem::QuoteWithoutLocator
                            && matches!(finding_kind(finding.problem), HomeFindingKind::Quote))
                })
        })
        .map(|extension| HomeSave {
            basename: format!(
                "{}-{}",
                path.file_stem().unwrap_or_default().to_string_lossy(),
                self.words.get("home-finished-suffix")
            ),
            extension: extension.into(),
        });
        let mut seen = std::collections::HashSet::new();
        let items: Vec<_> = cited
            .iter()
            .flat_map(|citation| &citation.items)
            .filter(|item| seen.insert(*item))
            .cloned()
            .collect();
        // Every reference the document cites; the ones no library has are named below.
        let references = items.len().max(read.keys);
        let summary = if read.citations == 0 {
            self.words.get("home-document-no-citations")
        } else {
            self.words.counted("home-library-references", &[("count", references)])
        };
        // An older Zotero index can still put the words on their old page.
        // Offer a fresh PDF comparison even when the first check passed.
        let review_pages =
            !comments && read.complete && set.is_none() && cited.iter().any(|citation| citation.quoted_page);
        let additions = additions(additions_file.as_deref(), &read.findings);
        let snapshot = links
            .as_ref()
            .filter(|_| read.unread_bibliography.is_empty())
            .map(|links| links.snapshot.as_ref());
        // Bind each offer to the very record and quotation read for this report.
        // Never guess which DOI to send for a group of references.
        let mut quotes = std::collections::BTreeMap::new();
        if cited.iter().any(|citation| citation.quote.is_some())
            && online::unpaywall_ready(&self.engine, &self.cancel).is_ok()
        {
            for citation in &cited {
                // A place shared with even an ineligible citation is ambiguous.
                let candidate = match (citation.items.as_slice(), citation.quote.as_deref()) {
                    ([item], Some(quote)) if quote.chars().count() <= crate::online::MAX_FREE_QUOTE_CHARS => snapshot
                        .and_then(|snapshot| snapshot.get(item)?.object.as_record())
                        .and_then(ibis_core::identifier::record_doi)
                        .map(|doi| (doi, quote)),
                    _ => None,
                };
                quotes
                    .entry(citation.place)
                    .and_modify(|value| *value = None)
                    .or_insert(candidate);
            }
        }
        let marks = self.mark_fixes(&document, &marks);
        let mut findings = self.findings(&document, read.findings, additions.as_ref(), snapshot, &quotes, &marks);
        if let Some(links) = &links {
            for object in links.snapshot.objects() {
                self.cancel.check().map_err(|error| self.words.error(error))?;
                if let LibraryObject::Record(record) = &object.object
                    && links.items.contains(&record.id)
                    && record
                        .csl
                        .get("DOI")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|doi| !doi.is_empty() && public_doi(doi).is_none())
                {
                    let key = record.citation_key().ok().flatten().unwrap_or(&record.id.key);
                    let text = self.words.with("home-check-doi", &[("key", key)]);
                    findings.push(self.finding(&document, text, None, HomeFindingKind::Link));
                }
            }
        }
        // Trial registration numbers of the wrong length, as `ibis trials` finds them:
        // journals look each one up, so a missing digit is caught before submission.
        if !comments
            && let Ok(text) = self
                .engine
                .plain_lines(Path::new(&document.path), crate::trials::MAX_TEXT, &self.cancel)
        {
            for trial in crate::trials::read(text.lines.iter().map(String::as_str)) {
                let Some(digits) = trial.expected_digits else {
                    continue;
                };
                let text = self.words.with(
                    "home-check-trial",
                    &[("number", trial.text.as_str()), ("digits", &digits.to_string())],
                );
                let place = trial.places.first().map(|&line| Place {
                    aside: false,
                    line,
                    column: 1,
                });
                findings.push(self.finding(&document, text, place, HomeFindingKind::Identifier));
            }
        }
        let checked_snapshot = links.as_ref().map(|links| links.snapshot.clone());
        let new_works = match &links {
            Some(links) if read.complete && self.finds_new_works() => {
                let dois = online::document_dois(links, &self.cancel).map_err(|error| self.words.error(error))?;
                (!online::asked(&dois).is_empty()).then(|| Target::NewWorks {
                    path: document.path.clone(),
                    dois,
                    unresolved: links.unresolved,
                    shown: false,
                })
            }
            _ => None,
        };
        let cites_more = links.as_ref().is_some_and(|links| links.cites_more);
        let mut caveat = (!read.complete).then(|| self.words.get("home-incomplete-check"));
        if read.complete
            && let Some(links) = links
        {
            if allow_online && self.engine.online_actions_enabled() {
                self.phase("home-checking-online")?;
                // Where the document first cites a work.
                let place_of = |is: &dyn Fn(&ItemRef) -> bool| {
                    cited
                        .iter()
                        .find(|citation| citation.items.iter().any(is))
                        .map(|citation| citation.place)
                };
                let links_to = |item: &ItemRef, url: &str| {
                    links
                        .snapshot
                        .get(item)
                        .and_then(|found| found.object.as_record())
                        .and_then(|record| online::public_link(record.csl.get("URL")?.as_str()?))
                        .is_some_and(|link| link == url)
                };
                match online::check_document_links(&self.engine, &links, &self.cancel) {
                    Ok(online::DocumentChecks {
                        cases,
                        needs_court_token,
                        urls,
                        dois,
                        later,
                    }) => {
                        if needs_court_token {
                            caveat = Some(self.words.get("home-check-case-token"));
                        }
                        findings.extend(cases.into_iter().filter_map(|check| {
                            let (text, link) = self.words.case(&check)?;
                            let place = place_of(&|item| *item == check.item);
                            let mut finding = self.finding(&document, text, place, HomeFindingKind::Identifier);
                            finding.action = link.map(|url| self.action(Target::OpenLink { url }));
                            Some(finding)
                        }));
                        findings.extend(urls.into_iter().filter_map(|check| {
                            let text = self.words.link(&check)?;
                            let place = place_of(&|item| links_to(item, &check.url));
                            let mut finding = self.finding(&document, text, place, HomeFindingKind::Link);
                            if check.status == online::LinkStatus::Dead && crate::actions::home::web_link(&check.url) {
                                finding.action = Some(self.action(Target::Archive { url: check.url }));
                            }
                            Some(finding)
                        }));
                        findings.extend(dois.into_iter().filter_map(|check| {
                            let kind = if check.updates.is_empty() {
                                HomeFindingKind::Link
                            } else {
                                HomeFindingKind::Retraction
                            };
                            self.words
                                .doi(&check)
                                .map(|text| self.finding(&document, text, None, kind))
                        }));
                        findings.extend(later.into_iter().map(|later| {
                            let cites = |item: &ItemRef| {
                                links
                                    .snapshot
                                    .get(item)
                                    .and_then(|found| found.object.as_record())
                                    .and_then(record_doi)
                                    .is_some_and(|doi| doi.eq_ignore_ascii_case(&later.doi))
                            };
                            let place = place_of(&cites);
                            let text = later.message(|id, args| self.words.with(id, args));
                            self.finding(&document, text, place, HomeFindingKind::Retraction)
                        }));
                    }
                    Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
                    Err(error) => caveat = Some(self.words.error(error)),
                }
            } else {
                // What was found online before still stands, so the list keeps it.
                let dois = online::remembered_updates(&self.settings, &links, &self.cancel)
                    .map_err(|error| self.words.error(error))?;
                findings.extend(dois.into_iter().filter_map(|check| {
                    let text = self.words.doi(&check)?;
                    Some(self.finding(&document, text, None, HomeFindingKind::Retraction))
                }));
                caveat = Some(self.words.get(if self.engine.online_actions_enabled() {
                    "home-local-first"
                } else {
                    "home-local-check"
                }));
            }
        }
        let mut notes = Vec::new();
        if comments {
            notes.push(self.words.get("check-comment-markers"));
        }
        if !read.unread_bibliography.is_empty() {
            notes.push(self.words.with(
                "check-unread-bibliography",
                &[("files", &read.unread_bibliography.join(", "))],
            ));
        }
        if !read.bibliography.is_empty() {
            notes.push(
                self.words
                    .with("home-check-bibliography", &[("files", &read.bibliography.join(", "))]),
            );
        } else if read.unread_bibliography.is_empty() {
            notes.push(self.words.get("home-check-open-library"));
        }
        if !read.unread_files.is_empty() {
            let files = read.unread_files.join(", ");
            notes.push(
                crate::catalogue::count_with(
                    self.words.0,
                    "check-unread-files",
                    read.unread_files.len(),
                    &[("files", &files)],
                )
                .unwrap_or_else(|| "check-unread-files".to_owned()),
            );
        }
        if let Some(set) = set {
            let file = set.file_name().unwrap_or_default().to_string_lossy();
            notes.push(self.words.with("home-compared-set", &[("file", &file)]));
        }
        if cites_more {
            notes.push(self.words.get("check-nocite-left"));
        }
        if let Some(caveat) = caveat {
            notes.push(caveat);
        }
        // Later checks can contribute earlier evidence. Keep ties in scan
        // order, with findings that have no document location at the end.
        findings.sort_by_key(|row| {
            row.place
                .as_ref()
                .map_or((true, usize::MAX, 0), |p| (p.aside, p.line, p.column))
        });
        // A missing PDF is no fault of the document: it stands last and counts for nothing.
        let faults = findings.len();
        findings.extend(self.without_pdf(&document, &checked.without_pdf));
        let tools = HomeDocumentTools {
            pack: (!comments && !items.is_empty()).then(|| HomePackSource::CheckedDocument {
                path: document.path.clone(),
            }),
            review: self.words.review(
                &findings,
                faults,
                read.complete && !read.cites_everything && !items.is_empty(),
            ),
            path: document.path.clone(),
            summary,
            exports: if comments || items.is_empty() {
                Vec::new()
            } else {
                exports(self.words, Some(path))
            },
            items,
            finish,
        };
        let summary = self
            .words
            .counted("home-checked", &[("citations", read.citations), ("findings", faults)]);
        let snapshot = match checked_snapshot {
            Some(snapshot) => snapshot,
            None => self.engine.snapshot().map_err(|error| self.words.error(error))?,
        };
        for item in &tools.items {
            if let Some(record) = snapshot.get(item).and_then(|r| r.object.as_record()) {
                self.shown.record(record);
                self.works
                    .borrow_mut()
                    .push((record.id.clone(), ConfirmedWork::read(record)));
            }
        }
        let citations = cited
            .into_iter()
            .enumerate()
            .map(|(index, cited)| HomeCitation {
                revisions: checked
                    .cited
                    .get(index)
                    .filter(|group| !group.scan && group.live.is_none())
                    .into_iter()
                    .flat_map(|group| &group.cites)
                    .filter_map(|cite| {
                        let revision = checked.revisions.get(&cite.key)?;
                        let detail = revision.message(str::to_owned, |id, args| self.words.with(id, args));
                        Some(
                            self.words
                                .with("revision-entry", &[("key", &cite.key), ("detail", &detail)]),
                        )
                    })
                    .collect(),
                text: cited.text,
                place: self.place(cited.paragraphs, &cited.place),
                works: cited
                    .items
                    .iter()
                    .filter_map(|item| record_title(&snapshot, item))
                    .collect(),
                items: cited.items,
            })
            .collect();
        let HomeResult::Report { mut report } = report(summary, findings, None) else {
            unreachable!()
        };
        if !comments
            && read.complete
            && !read.cites_everything
            && read.citations > 0
            && read.unread_bibliography.is_empty()
        {
            use ibis_core::contract::diagnostics::ZoteroRead;
            let libraries = self.engine.libraries().map_err(|error| self.words.error(error))?;
            for info in libraries.libraries {
                let web = info.zotero_web.is_some();
                let target = info
                    .zotero
                    .filter(|_| info.zotero_read == Some(ZoteroRead::Live))
                    .or_else(|| {
                        info.zotero_web
                            .filter(|_| self.engine.online_actions_enabled())
                            .map(crate::write::zotero::library)
                    });
                if info.refresh_error.is_none()
                    && let Some(target) = target
                {
                    let name = crate::write::zotero::collection_library(target, web, self.words.0);
                    report.actions.push(self.action(Target::ZoteroCollection {
                        path: document.path.clone(),
                        library: info.id,
                        name,
                        confirm: None,
                    }));
                }
            }
        }
        if read.citations > 0 {
            report.actions.extend(saved_sets.into_iter().map(|set| {
                self.action(Target::CompareSet {
                    path: document.path.clone(),
                    set,
                })
            }));
        }
        if review_pages {
            report.actions.push(self.action(Target::PageReview {
                path: document.path.clone(),
            }));
        }
        report.actions.extend(new_works.map(|target| self.action(target)));
        report
            .actions
            .extend(self.offers_carry(&document.path).map(|target| self.action(target)));
        let grant = (read.complete && !comments).then(|| self.offers_grant(&document.path));
        report.actions.extend(grant.flatten().map(|target| self.action(target)));
        report.tools = Some(Box::new(tools));
        report.citations = citations;
        report.note = (!notes.is_empty()).then(|| notes.join(" "));
        if let Some((file, entries)) = additions
            && ChangePresentation::for_file(entries.len(), false) == ChangePresentation::Batch
        {
            report.batch = Some(Box::new(self.action(Target::Add {
                document: document.path.clone(),
                file,
                entries,
            })));
        }
        report.undo = self.undo_offer(Path::new(&document.path));
        self.checked_path.set(Some(document.path));
        Ok(HomeResult::Report { report })
    }

    pub(super) fn collection(
        &self,
        path: String,
        library: ibis_core::contract::LibraryId,
        confirm: Option<ibis_core::contract::Fingerprint>,
    ) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let result = self
            .engine
            .manuscript_collection(Path::new(&path), &library, confirm.as_ref(), &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let undo = result.undo().cloned();
        let name = result.name.clone();
        let HomeResult::Report { mut report } = report(result.summary(self.words.0), vec![], None) else {
            unreachable!()
        };
        if result.confirm.is_some() {
            report.actions.push(self.action(Target::ZoteroCollection {
                path: path.clone(),
                library,
                name: result.library,
                confirm: result.confirm,
            }));
        }
        report.undo = undo.map(|token| {
            Box::new(UndoOffer {
                change: token,
                label: self.words.with("collection-undo", &[("name", &name)]),
            })
        });
        report.actions.push(self.action(Target::CheckDocument { path }));
        Ok(HomeResult::Report { report })
    }

    /// A finding's rename fix, written with its undo, then the document checked again.
    pub(super) fn rename_key(&self, rename: Rename) -> Result<HomeResult, String> {
        let document = self.known(Chosen::saved(Path::new(&rename.path)))?;
        let check = self
            .engine
            .check_with_links(Path::new(&document.path), &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let changed = || self.words.get("home-report-changed");
        let (CheckResult::Checked(checked), Some(online)) = (check.result, check.online) else {
            return Err(changed());
        };
        if !checked.read.unread_bibliography.is_empty()
            || !checked.read.findings.iter().any(|finding| {
                finding.problem == rename.problem
                    && finding.place.is_some_and(|place| place.line == rename.line)
                    && finding.key.as_ref() == Some(&rename.from)
                    && Self::correction(finding, &online.snapshot) == Some((&rename.to, &rename.work))
            })
        {
            return Err(changed());
        }
        self.engine
            .project_store()
            .and_then(|store| {
                crate::write::manuscript::rename_key(
                    &store,
                    Path::new(&document.path),
                    rename.line,
                    &rename.from,
                    &rename.to,
                    &rename.original,
                    &self.cancel,
                )
            })
            .map_err(|error| self.words.error(error.into()))?;
        self.written(document)
    }

    /// The report after a change to the document, with its one undo.
    pub(super) fn written(&self, document: HomeDocument) -> Result<HomeResult, String> {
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
    fn undo_offer(&self, document: &Path) -> Option<Box<UndoOffer>> {
        use crate::write::change;
        let store = self.engine.project_store().ok()?;
        let real = std::fs::canonicalize(document).ok()?;
        let name = document.file_name().unwrap_or_default().to_string_lossy();
        let stands = |change: &str| {
            let record = store.logbook().record(change)?;
            let step = record.change.steps.first()?;
            let seen = step.document.carrier().look(step).ok()?;
            seen.now.contains(&crate::logbook::Now::After).then_some(())
        };
        let (change, label) = change::offers(&store).into_iter().rev().find_map(|offer| {
            if let Some(key) = offer.cited.as_deref().filter(|_| offer.file == real) {
                let args = [("document", &*name), ("key", key)];
                let label = self.words.with("home-fix-renamed", &args);
                return Some(stands(&offer.change).map(|()| (offer.change, label)));
            }
            match &offer.step {
                change::Step::Carry { document } if *document == real => {
                    let label = self.words.with("home-carry-done", &[("document", &name)]);
                    let can = change::can_undo(&store, &offer.file, &offer.change);
                    Some(can.then_some((offer.change, label)))
                }
                _ => None,
            }
        })??;
        Some(Box::new(UndoOffer { change, label }))
    }

    pub(super) fn undo_rename(&self, change: &ibis_core::contract::Fingerprint) -> Result<HomeResult, String> {
        use crate::write::{WriteProblem, change};
        let collection = self.engine.undo_collection(change);
        if collection.map_err(|error| self.words.error(error.into()))?.is_some() {
            return Ok(report(self.words.get("collection-undone"), Vec::new(), None));
        }
        let undo = |store: crate::write::Proposals| {
            let offer = change::offer(&store, change).ok_or(WriteProblem::Changed)?;
            let left = change::undo(&store, &offer.file, change, &self.cancel)?;
            let document = match offer.step {
                change::Step::Carry { document } => document,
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
    pub(super) fn named_bibliography(&self, document: &Path) -> Result<Option<crate::Engine>, String> {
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

    pub(super) fn export_document(
        &self,
        path: String,
        format: HomeExportFormat,
        destination: String,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        self.phase("home-exporting")?;
        let output = export_output(format, selected, saved);
        let list = matches!(output, OutputSpec::Csl { .. });
        let own = self.named_bibliography(Path::new(&document.path))?;
        let engine = own.as_ref().unwrap_or(&self.engine);
        let result = engine
            .export_document(
                &ExportRequest {
                    output_locale: saved.portable.citation_locale.clone(),
                    document: document.path.clone().into(),
                    output,
                    destination: (!list).then(|| self.destination(&destination)).transpose()?,
                },
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?;
        match result.value {
            ExportResult::Refused { reason, .. } => Err(self.words.document_refusal(reason)),
            ExportResult::Exported {
                read,
                records,
                mut written,
            } => {
                if list
                    && let Some(records) = &records
                    && records
                        .outcomes
                        .iter()
                        .any(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                {
                    self.write_new(&destination, export_text(format, records).as_bytes())?;
                    written = true;
                }
                let full = read.settled()
                    && records.as_ref().is_some_and(|records| {
                        records
                            .outcomes
                            .iter()
                            .all(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                    });
                let summary = self.words.get(if !written {
                    "home-export-empty"
                } else if full {
                    "home-exported"
                } else {
                    "home-export-partial"
                });
                let summary = match records.filter(|_| written) {
                    Some(records) => export_summary(self.words, summary, &records),
                    None => summary,
                };
                Ok(report(
                    summary,
                    self.findings(
                        &document,
                        read.findings,
                        None,
                        None,
                        &Default::default(),
                        &Default::default(),
                    ),
                    written.then_some(destination),
                ))
            }
        }
    }

    pub(super) fn finish(
        &self,
        path: String,
        destination: String,
        selected_style: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        self.phase("home-finishing")?;
        let result = self
            .engine
            .format_document(
                &FormatRequest {
                    document: document.path.clone().into(),
                    output: self.destination(&destination)?,
                    style: selected_style.unwrap_or_else(|| style(saved)),
                    output_locale: saved.portable.citation_locale.clone(),
                },
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?;
        match result {
            FormatResult::Written(written) => {
                let summary = written.summary(self.words.0);
                let findings = written
                    .left
                    .into_iter()
                    .map(|place| {
                        self.finding(
                            &document,
                            self.words.get("home-finish-left"),
                            Some(crate::service::document::place(&place)),
                            HomeFindingKind::Document,
                        )
                    })
                    .collect();
                Ok(report(summary, findings, Some(destination)))
            }
            FormatResult::Refused(FormatRefusal::Markers(issues)) => {
                let findings = issues
                    .into_iter()
                    .map(|issue| {
                        let (text, kind) = match issue.issue {
                            FormatIssueKind::Document(_) => {
                                (self.words.get("home-check-marker"), HomeFindingKind::Document)
                            }
                            FormatIssueKind::Key { key, problem } => {
                                (self.words.finding(problem, &key, None, None), finding_kind(problem))
                            }
                            FormatIssueKind::Citation { key, .. } | FormatIssueKind::LocatorNotPrinted { key } => (
                                self.words.with("home-check-review", &[("key", &key)]),
                                HomeFindingKind::Citation,
                            ),
                        };
                        self.finding(
                            &document,
                            text,
                            Some(crate::service::document::place(&issue.place)),
                            kind,
                        )
                    })
                    .collect();
                Ok(report(self.words.get("home-finish-markers"), findings, None))
            }
            FormatResult::Refused(refusal) => Err(match refusal {
                FormatRefusal::Document(reason) => self.words.document_refusal(reason),
                FormatRefusal::LiveCitations => self.words.get("home-finish-live"),
                FormatRefusal::NoMarkers => self.words.get("home-finish-no-markers"),
                FormatRefusal::NoteStyle | FormatRefusal::StyleCannotWrite => self.words.get("home-finish-style"),
                FormatRefusal::OutputExists | FormatRefusal::SameFile => {
                    self.words.error(ibis_core::contract::EngineError::because(
                        ErrorCode::BadInput,
                        ibis_core::contract::ErrorReason::DestinationExists,
                    ))
                }
                _ => self.words.get("home-finish-destination"),
            }),
        }
    }

    fn pages(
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

    fn unresolved_pages(&self, document: &HomeDocument, pages: &[UnresolvedPage]) -> Vec<HomeFinding> {
        pages
            .iter()
            .map(|page| {
                let text = page.message(|id, args| self.words.with(id, args));
                self.finding(document, text, Some(page.place), HomeFindingKind::Quote)
            })
            .collect()
    }

    /// The document's moved quotations, each with a page to tick, and the cited
    /// pages that could not be confirmed.
    pub(super) fn review_pages(&self, path: String) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        let review = match self.pages(&document, Vec::new(), None)? {
            PagesResult::Review(review) => review,
            PagesResult::Refused(refusal) => return Err(refusal.message(self.words)),
            PagesResult::Written(_) => return Err(self.words.error(ErrorCode::Internal.into())),
        };
        let findings = self.unresolved_pages(&document, &review.unresolved);
        let HomeResult::Report { mut report } = report(review.count(self.words.0), findings, None) else {
            unreachable!()
        };
        let paragraphs = matches!(review.kind, crate::ManuscriptKind::Docx | crate::ManuscriptKind::Odt);
        report.note = Some(self.words.get("home-pages-limits"));
        if !review.corrections.is_empty() {
            let name = Path::new(&document.path);
            let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
            report.corrections = Some(Box::new(HomeCorrections {
                offer: self.offer(Target::PageCorrections {
                    path: document.path.clone(),
                }),
                title: self.words.get("home-pages-title"),
                rows: review
                    .corrections
                    .into_iter()
                    .map(|found| HomeCorrection {
                        id: found.id,
                        text: found.quote,
                        location: self.place(paragraphs, &found.place),
                        line: HomeLineChange {
                            before: found.before,
                            after: found.after,
                        },
                    })
                    .collect(),
                save: self.words.get("home-pages-save"),
                help: self.words.get("home-pages-save-help"),
                file: HomeSave {
                    basename: format!("{}-{}", part(name.file_stem()), self.words.get("home-pages-suffix")),
                    extension: part(name.extension()),
                },
            }));
        }
        report
            .actions
            .push(self.action(Target::CheckDocument { path: document.path }));
        Ok(HomeResult::Report { report })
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

    pub(super) fn archive(&self, url: String) -> Result<HomeResult, String> {
        self.phase("home-finding-snapshot")?;
        let result = self
            .engine
            .call::<crate::method::methods::ArchiveLink>(online::ArchiveRequest { url, save: false }, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        result
            .data
            .snapshot_url
            .filter(|url| crate::actions::home::web_link(url))
            .map(|uri| HomeResult::Open { uri })
            .ok_or_else(|| self.words.get("home-no-snapshot"))
    }

    pub(super) fn free_quote(
        &self,
        path: String,
        doi: String,
        quote: String,
        confirm: Option<Fingerprint>,
    ) -> Result<HomeResult, String> {
        if confirm.is_some() {
            self.phase("home-checking-free-copies")?;
        }
        let check = self
            .engine
            .check_free_copy(
                &doi,
                &quote,
                confirm.as_ref().map(Fingerprint::as_str),
                Some(self.words.0),
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?;
        let HomeResult::Report { mut report } = report(check.message, Vec::new(), None) else {
            unreachable!()
        };
        report
            .actions
            .push(self.action(Target::BackToCheck { path: path.clone() }));
        if let Some(options) = check.other_copies {
            report.note = options.note;
            report.findings = self.copy_links(options.links);
        }
        if let online::FreeCopyOutcome::Preview { confirm } = check.outcome {
            report.form = Some(Box::new(HomeForm {
                offer: self.offer(Target::FreeQuote {
                    path,
                    doi,
                    quote,
                    confirm: Some(confirm),
                }),
                fields: Vec::new(),
                submit: self.words.get("home-free-copy-submit"),
                help: self.words.get("home-check-free-copy-help"),
            }));
        }
        Ok(HomeResult::Report { report })
    }

    fn finds_new_works(&self) -> bool {
        self.engine
            .check_online_service(OnlineService::Openalex, &self.cancel)
            .is_ok()
    }

    /// Every DOI that would leave, with a form for the label and the date. `answered`
    /// holds a label and a date that can't be used, to correct.
    pub(super) fn ask_new_works(
        &self,
        path: String,
        dois: Vec<String>,
        unresolved: usize,
        answered: Option<(String, String)>,
    ) -> Result<HomeResult, String> {
        let name = online::new_works_label(Path::new(&path), None);
        let sent = online::asked(&dois);
        let message = crate::catalogue::counted_in(
            self.words.0,
            "home-new-works-ask",
            &[("label", &name)],
            &[("count", sent.len())],
        )
        .unwrap_or_else(|| "home-new-works-ask".to_owned());
        let HomeResult::Report { mut report } = report(message, Vec::new(), None) else {
            unreachable!()
        };
        report.citations = sent
            .into_iter()
            .map(|doi| HomeCitation {
                text: doi.to_owned(),
                revisions: Vec::new(),
                place: String::new(),
                items: Vec::new(),
                works: Vec::new(),
            })
            .collect();
        let problem = answered.is_some().then(|| self.words.get("home-new-works-bad-date"));
        let (label, since) = answered.unwrap_or_else(|| (name, online::months_ago(3).unwrap_or_default()));
        let field = |id: &str, label, value, control, problem| RecordField {
            id: id.to_owned(),
            label: self.words.get(label),
            value,
            control,
            visible: true,
            problem,
        };
        report.form = Some(Box::new(HomeForm {
            fields: vec![
                field(LABEL, "home-new-works-label", label, RecordControl::Line, None),
                field(SINCE, "home-new-works-date", since, RecordControl::Date, problem),
            ],
            submit: self.words.get("home-new-works-search"),
            help: self.words.get("home-new-works-search-help"),
            offer: self.offer(Target::NewWorks {
                path: path.clone(),
                dois,
                unresolved,
                shown: true,
            }),
        }));
        report.actions.push(self.action(Target::CheckDocument { path }));
        Ok(HomeResult::Report { report })
    }

    /// Search for the DOIs the form showed, with the label and the date typed in it.
    pub(super) fn new_works(
        &self,
        path: String,
        dois: Vec<String>,
        unresolved: usize,
        values: &[RecordValue],
    ) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let value = |id: &str| {
            let mut values = values.iter();
            values
                .find(|value| value.id == id)
                .map_or("", |value| value.value.as_str())
        };
        let (label, since) = (value(LABEL), value(SINCE));
        if online::baseline(since).is_none() {
            let answered = (label.to_owned(), since.to_owned());
            return self.ask_new_works(path, dois, unresolved, Some(answered));
        }
        let label = online::new_works_label(Path::new(&path), Some(label));
        self.phase("home-new-works-searching")?;
        let found = online::search_new_works(&self.engine, label, &dois, unresolved, since, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let findings = found
            .works
            .iter()
            .map(|work| HomeFinding {
                kind: HomeFindingKind::NewWork,
                text: work.line(),
                place: None,
                location: None,
                action: Some(self.action(Target::OpenLink { url: work.link() })),
            })
            .collect();
        // With the message, so every window shows what was left out.
        let message: Vec<_> = std::iter::once(found.summary()).chain(found.notes()).collect();
        let HomeResult::Report { mut report } = report(message.join(" "), findings, None) else {
            unreachable!()
        };
        report.actions.push(self.action(Target::CheckDocument { path }));
        Ok(HomeResult::Report { report })
    }

    fn finding(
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

    /// The files this check reads: the document, and its own bibliography or
    /// else the library's file.
    fn sources(&self, document: &HomeDocument) -> super::live::Sources {
        let own = crate::bibliography_files(Path::new(&document.path), &self.cancel)
            .map(|(files, _)| files)
            .unwrap_or_default();
        let files = if own.is_empty() {
            (self.engine.libraries().map(|found| found.libraries).unwrap_or_default())
                .iter()
                .filter_map(|library| self.engine.file_path(&library.id).ok().flatten())
                .collect()
        } else {
            own
        };
        super::live::Sources::new(&document.path, files)
    }

    /// One line for the cited references without a PDF: found in Zotero in one
    /// press, or looked for online when they come from one `.bib`.
    fn without_pdf(&self, document: &HomeDocument, missing: &[crate::service::WithoutPdf]) -> Option<HomeFinding> {
        const NAMED: usize = 5;
        let library = &missing.first()?.item.library;
        let mut keys = (missing.iter().take(NAMED))
            .map(|work| work.key.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if missing.len() > NAMED {
            keys.push('…');
        }
        let text = crate::catalogue::count_with(
            self.words.0,
            "home-check-without-pdf",
            missing.len(),
            &[("keys", &keys)],
        )?;
        let target = if missing.iter().any(|work| work.item.library != *library) {
            None
        } else if let Ok(Some(path)) = self.engine.file_path(library) {
            (self.engine.online_actions_enabled()
                && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")))
            .then_some(Target::FreePdfs { path })
        } else {
            self.engine
                .zotero_links(missing.iter().map(|work| &work.item), &self.cancel)
                .map(|url| Target::OpenLink { url })
        };
        let mut finding = self.finding(document, text, None, HomeFindingKind::Document);
        finding.action = target.map(|target| {
            let zotero = matches!(target, Target::OpenLink { .. });
            let mut action = self.action(target);
            if zotero {
                action.label = self.words.get("palette-reveal-in-zotero");
            }
            action
        });
        Some(finding)
    }

    /// “Paragraph 5” in Word and OpenDocument, “Line 5” in text files.
    fn place(&self, paragraphs: bool, place: &Place) -> String {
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
    fn findings(
        &self,
        document: &HomeDocument,
        findings: Vec<Finding>,
        additions: Option<&(std::path::PathBuf, Vec<CitedAs>)>,
        snapshot: Option<&Snapshot>,
        quotes: &std::collections::BTreeMap<Place, Option<(String, &str)>>,
        marks: &std::collections::BTreeMap<Place, Target>,
    ) -> Vec<HomeFinding> {
        let mut previews = std::collections::HashMap::new();
        findings
            .into_iter()
            .map(|finding| {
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
                let fix = additions.and_then(|(file, entries)| {
                    let key = finding
                        .key
                        .as_deref()
                        .filter(|_| finding.problem == DocumentProblem::Missing)?;
                    let added = entries.iter().find(|added| added.key == key)?;
                    Some(Target::Add {
                        document: document.path.clone(),
                        file: file.clone(),
                        entries: vec![added.clone()],
                    })
                });
                let fix = fix.or_else(|| {
                    if !matches!(finding.problem, DocumentProblem::Missing | DocumentProblem::Renamed) {
                        return None;
                    }
                    let snapshot = snapshot?;
                    let at = (finding.place?.line, finding.key.clone()?);
                    previews
                        .entry(at)
                        .or_insert_with(|| self.rename_fix(document, &finding, snapshot))
                        .clone()
                        .map(Target::Rename)
                });
                let fix = fix.or_else(|| {
                    if !matches!(finding_kind(finding.problem), HomeFindingKind::Quote)
                        || finding.problem == DocumentProblem::QuoteWithoutLocator
                    {
                        return None;
                    }
                    let (doi, quote) = quotes.get(&finding.place?)?.as_ref()?;
                    Some(Target::FreeQuote {
                        path: document.path.clone(),
                        doi: doi.clone(),
                        quote: (*quote).to_owned(),
                        confirm: None,
                    })
                });
                let fix = fix.or_else(|| {
                    (finding.problem == DocumentProblem::LeftMark).then_some(())?;
                    marks.get(&finding.place?).cloned()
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

impl Work {
    fn correction<'a>(finding: &'a Finding, snapshot: &'a Snapshot) -> Option<(&'a str, &'a Fingerprint)> {
        let to = match finding.problem {
            DocumentProblem::Renamed => finding.current.as_deref()?,
            DocumentProblem::Missing => {
                let help = finding.help.as_ref()?;
                let [near] = help.near_keys.as_slice() else {
                    return None;
                };
                // `ioanidis2005` names Ioannidis 2005 by its words too.
                if help.candidates.iter().any(|work| work.key.as_ref() != Some(near)) {
                    return None;
                }
                near.as_str()
            }
            _ => return None,
        };
        let work = snapshot.get(snapshot.unique_key_owner(to)?)?;
        Some((to, &work.fingerprints.full))
    }

    /// A plain-text manuscript's one clear key change: the key the library
    /// renamed it to, or the one library key a missing key is a typo of,
    /// when its words name no other reference.
    fn rename_fix(&self, document: &HomeDocument, finding: &Finding, snapshot: &Snapshot) -> Option<Rename> {
        let from = finding.key.as_deref()?;
        let (to, work) = Self::correction(finding, snapshot)?;
        let line = finding.place.as_ref()?.line;
        if crate::write::manuscript::target(Path::new(&document.path)).is_err() {
            return None;
        }
        let (text, original, keys) = self
            .manuscript
            .get_or_init(|| {
                let text = std::fs::read_to_string(&document.path).ok()?;
                let original = Fingerprint::of_bytes(text.as_bytes());
                let keys = crate::write::manuscript::keys(Path::new(&document.path), &text, &self.cancel)?;
                Some((text, original, keys))
            })
            .as_ref()?;
        let change =
            crate::write::manuscript::renamed(text, keys, keys.line_of(line, from), |key| (key == from).then_some(to))?;
        Some(Rename {
            problem: finding.problem,
            work: work.clone(),
            path: document.path.clone(),
            line,
            from: from.to_owned(),
            shown: HomeLineChange {
                before: excerpt(&text[change.line], change.at, change.replaced),
                after: excerpt(&change.after, change.at, change.written),
            },
            to: to.to_owned(),
            original: original.clone(),
        })
    }
}

/// The words around the `length` bytes at `at` in `line`, at most about 50
/// characters either side, with an ellipsis where it was cut.
pub(super) fn excerpt(line: &str, at: usize, length: usize) -> String {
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

/// The manuscript's own `.bib` and, for each key it cites that neither an
/// open library nor that file holds, the one reference the key's words
/// clearly name. A likely typo is fixed in the manuscript instead.
fn additions(bibliography: Option<&Path>, findings: &[Finding]) -> Option<(std::path::PathBuf, Vec<CitedAs>)> {
    let wanted: Vec<(&str, &crate::MissingHelp)> = findings
        .iter()
        .filter(|finding| finding.problem == DocumentProblem::Missing)
        .filter_map(|finding| Some((finding.key.as_deref()?, finding.help.as_ref()?)))
        .filter(|(_, help)| help.decided && help.near_keys.is_empty())
        .collect();
    if wanted.is_empty() {
        return None;
    }
    // The person opened this document, so the file it names is theirs too,
    // wherever that is. The review shows its real place before any change.
    let file = PathBuf::from(Chosen::file(bibliography?).ok()?);
    let text = std::fs::read_to_string(&file).ok()?;
    let bib = ibis_sources::bibtex_edit::BibFile::read(&text).ok()?;
    let mut additions: Vec<CitedAs> = Vec::new();
    for (key, help) in wanted {
        if bib.key_taken(key) || additions.iter().any(|added| added.key.eq_ignore_ascii_case(key)) {
            continue;
        }
        if let Some(candidate) = help.candidates.first() {
            additions.push(CitedAs {
                key: key.to_owned(),
                item: ItemSelector::Id(candidate.item.clone()),
            });
        }
    }
    (!additions.is_empty()).then_some((file, additions))
}

pub(super) fn export_summary(words: Words, mut summary: String, records: &CitationResult) -> String {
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

pub(super) fn report(message: String, findings: Vec<HomeFinding>, saved: Option<String>) -> HomeResult {
    HomeResult::Report {
        report: HomeReport {
            actions: Vec::new(),
            tools: None,
            message,
            form: None,
            corrections: None,
            findings,
            saved,
            files: Vec::new(),
            citations: Vec::new(),
            note: None,
            fixes: None,
            batch: None,
            link: None,
            undo: None,
        },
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

pub(super) fn export_output(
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

pub(super) fn export_text(format: HomeExportFormat, result: &CitationResult) -> std::borrow::Cow<'_, str> {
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

fn finding_kind(problem: DocumentProblem) -> HomeFindingKind {
    use DocumentProblem::*;
    match problem {
        TooLong
        | Unclosed
        | WithoutKey
        | TwoKeys
        | Locator
        | CitesEverything
        | BibliographyCaseDuplicate
        | BibliographyNotClosed => HomeFindingKind::Document,
        QuoteNotFound | QuoteSimilar | QuoteOnOtherPage | QuotePageDiffers | QuotePageRange | QuoteBeginning
        | QuotePageUnknown | QuoteUnchecked | QuoteWithoutLocator => HomeFindingKind::Quote,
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
        for candidate in &help.candidates {
            hints.push(self.with("home-check-candidate", &[("work", &crate::missing_work(candidate))]));
        }
        if hints.is_empty() {
            return finding;
        }
        self.with("home-check-hint", &[("finding", &finding), ("hint", &hints.join(" "))])
    }

    fn link(self, check: &online::LinkCheck) -> Option<String> {
        use online::LinkStatus::*;
        let id = match check.status {
            Alive | Redirected => return None,
            Dead => "home-check-link-dead",
            CouldNotCheck => "home-check-link-unavailable",
            InvalidUrl => "home-check-link-refused",
        };
        Some(self.with(id, &[("url", &check.url)]))
    }

    /// What to look at in a cited case, and the page that shows it.
    fn case(self, check: &online::CaseCheck) -> Option<(String, Option<String>)> {
        use online::cases::{Holds::*, Parties};
        let citation = check.case.citation.as_str();
        let decided = |year: &i32| {
            self.with(
                "home-check-case-year",
                &[("citation", citation), ("year", &year.to_string())],
            )
        };
        Some(match &check.holds {
            Case { decided: None }
            | Several {
                parties: Parties::Cited,
                decided: None,
                ..
            } => return None,
            Case { decided: Some(year) }
            | Several {
                parties: Parties::Cited,
                decided: Some(year),
                ..
            } => (decided(year), None),
            Unclear { name, link, .. } => (
                self.with("home-check-case-unsure", &[("citation", citation), ("name", name)]),
                link.clone(),
            ),
            Another { name, link, .. } => (
                self.with("home-check-case-another", &[("citation", citation), ("name", name)]),
                link.clone(),
            ),
            Several { links, parties, .. } => (
                self.with(
                    if *parties == Parties::Unknown {
                        "home-check-case-unclear"
                    } else {
                        "home-check-case-several"
                    },
                    &[("citation", citation)],
                ),
                links.first().cloned(),
            ),
            Nothing => (self.with("home-check-case-missing", &[("citation", citation)]), None),
            Unanswered => (
                self.with("home-check-case-unavailable", &[("citation", citation)]),
                None,
            ),
        })
    }

    fn doi(self, check: &online::RetractionCheck) -> Option<String> {
        use online::RetractionStatus::*;
        let id = match check.status {
            NoUpdatesListed => return None,
            UpdatesListed => "home-check-doi-update",
            NoCrossrefRecord => "home-check-doi-not-found",
            CouldNotCheck | InvalidDoi => "home-check-doi-unavailable",
        };
        let updates = check
            .updates
            .iter()
            .map(|update| self.get(online::update_word(update.kind)))
            .collect::<Vec<_>>()
            .join(", ");
        Some(self.with(id, &[("doi", &check.doi), ("update", &updates)]))
    }
}

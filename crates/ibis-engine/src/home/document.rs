use super::references::record_title;
use super::{Target, Words, Work};
use crate::abilities::bib;
use crate::chosen::{self, Chosen};
use crate::service::verification::ConfirmedWork;
use crate::write::{WriteError, WriteProblem};
use crate::{
    CheckResult, DocumentProblem, ExportRequest, ExportResult, Finding, FormatIssueKind, FormatRefusal, FormatRequest,
    FormatResult, PagesRequest, PagesResult, UnresolvedPage, online, outputs, settings,
};
use ibis_core::contract::home::*;
use ibis_core::contract::{
    CitationResult, ErrorCode, ItemOutcome, ItemRef, LibraryObject, OutputSpec, Place,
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

pub(super) fn checks_citations(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| EXTENSIONS.iter().any(|name| ext.eq_ignore_ascii_case(name)))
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
    pub(super) fn destination(&self, path: &str) -> Result<PathBuf, String> {
        let real = chosen::destination(absolute(path, self.words)?);
        real.map(PathBuf::from).map_err(|error| self.words.error(error))
    }

    fn supported(&self, document: &Path) -> Result<(), String> {
        if !document.is_absolute()
            || (!checks_citations(document)
                && !crate::abilities::file_checks().any(|ability| ability.accepts_file(document)))
        {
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
        let crate::service::DocumentCheck {
            result,
            online: links,
            citations: cited,
            additions_file,
            marks,
        } = check;
        let CheckResult::Checked(checked) = result else {
            let CheckResult::Refused { reason, file } = result else {
                unreachable!()
            };
            if file == crate::Which::Set
                && let Some((_, unreadable)) = comparison
            {
                return Err(self.words.get(unreadable));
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
        let additions = bib::missing(additions_file.as_deref(), &document.path, &read.findings);
        let snapshot = links
            .as_ref()
            .filter(|_| read.unread_bibliography.is_empty())
            .map(|links| links.snapshot.as_ref());
        // Bind each offer to the very record and quotation read for this report.
        // Never guess which DOI to send for a group of references.
        let mut quotes = std::collections::BTreeMap::new();
        if let Some(ability) = crate::abilities::for_quotation()
            && cited.iter().any(|citation| citation.quote.is_some())
            && self.engine.online_for(ability.online, &self.cancel).is_ok()
        {
            for citation in &cited {
                // A place shared with even an ineligible citation is ambiguous.
                let candidate = match (citation.items.as_slice(), citation.quote.as_deref()) {
                    ([item], Some(quote)) if quote.chars().count() <= crate::abilities::MAX_QUOTATION_CHARS => snapshot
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
        let mut buttons = crate::abilities::window::Checked {
            work: self,
            document: &document,
            read: &read,
            snapshot,
            marks: &marks,
            actions: Vec::new(),
            fixes: Default::default(),
        };
        buttons.offer()?;
        let crate::abilities::window::Checked { actions, fixes, .. } = buttons;
        let mut findings = self.findings(&document, read.findings, &additions, &quotes, &fixes);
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
        let offered = if read.complete && !comments {
            self.for_document(&document.path, links.as_ref())?
        } else {
            Vec::new()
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
                            if check.status == online::LinkStatus::Dead
                                && crate::actions::home::web_link(&check.url)
                                && let Some(ability) = crate::abilities::for_link()
                            {
                                finding.action = Some(self.action(Target::Ability {
                                    request: crate::request::AbilityRequest::link(ability, check.url),
                                    shown: None,
                                }));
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
        report
            .actions
            .extend(actions.into_iter().map(|target| self.action(target)));
        report.actions.extend(
            reviews
                .into_iter()
                .map(|request| self.action(Target::Ability { request, shown: None })),
        );
        report
            .actions
            .extend(self.offers_carry(&document.path).map(|target| self.action(target)));
        report
            .actions
            .extend(offered.into_iter().map(|target| self.action(target)));
        report.tools = Some(Box::new(tools));
        report.citations = citations;
        report.note = (!notes.is_empty()).then(|| notes.join(" "));
        report.batch = additions.batch.map(|target| Box::new(self.action(target)));
        report.undo = self.undo_offer(Path::new(&document.path));
        self.checked_path.set(Some(document.path));
        Ok(HomeResult::Report { report })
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
    fn undo_offer(&self, document: &Path) -> Option<Box<UndoOffer>> {
        use crate::write::undo;
        let store = self.engine.project_store().ok()?;
        let real = std::fs::canonicalize(document).ok()?;
        let offer = undo::offers(&store)
            .into_iter()
            .rev()
            .find(|offer| matches!(&offer.step, undo::Step::Named { document: Some(path), .. } if path == &real))?;
        if !undo::still_undoes(&store, &offer.file, &offer.change) {
            return None;
        }
        let undo::Step::Named { title: label, .. } = offer.step else {
            return None;
        };
        let change = offer.change;
        Some(Box::new(UndoOffer { change, label }))
    }

    pub(super) fn undo_rename(&self, change: &ibis_core::contract::Fingerprint) -> Result<HomeResult, String> {
        use crate::write::{WriteProblem, undo};
        let collection = self.engine.undo_collection(change);
        if collection.map_err(|error| self.words.error(error.into()))?.is_some() {
            return Ok(report(self.words.get("collection-undone"), Vec::new(), None));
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
                        &Default::default(),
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
            .then(|| bib::offer(bib::Offer::MissingPdf, &path, vec![]))
            .flatten()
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
    fn findings(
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

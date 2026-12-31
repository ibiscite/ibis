use super::{
    Ability, Online, Reads, Run, Takes,
    window::{Manuscript, Prepared},
};
use crate::home::{
    Target, Words, Work,
    document::{exports, finding_kind, report},
    references::record_title,
};
use crate::{
    CheckResult, DocumentProblem,
    abilities::bib,
    online::{self, Outgoing},
};
use ibis_core::contract::{ErrorCode, ItemRef, LibraryObject, Place, home::*, settings::OnlineService};
use ibis_core::identifier::{public_doi, record_doi};
use std::{path::Path, sync::Arc};

pub(super) static ABILITY: Ability = Ability {
    id: "check-document",
    mode: Some("check"),
    docs: "Check a document",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Settings(&[
        OnlineService::Crossref,
        OnlineService::Websites,
        OnlineService::CourtListener,
    ]),
    for_apps: None,
    run: Run::Manuscript(Work::manuscript_report),
};

impl Work {
    fn manuscript_report(&self, input: Manuscript) -> Result<HomeResult, String> {
        let Manuscript {
            document,
            comparison,
            allow_online,
            check,
            reviews,
            carry,
        } = input;
        let path = Path::new(&document.path);
        let set = comparison.map(|(path, _)| path);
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
        let missing: Vec<_> = (read.findings.iter())
            .filter(|finding| finding.problem == DocumentProblem::Missing)
            .filter_map(|finding| finding.key.as_deref())
            .collect();
        let unnamed = (additions_file.is_none() && read.unread_bibliography.is_empty())
            .then(|| crate::home::document::unnamed_bibliography(path, &missing))
            .flatten();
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
        let mut waiting = Outgoing::default();
        let mut all = Outgoing::default();
        let mut asked = self.asked.take();
        if asked.path != document.path {
            asked = Default::default();
            asked.path.clone_from(&document.path);
        }
        asked.shown = Outgoing::default();
        if read.complete
            && let Some(links) = links
        {
            let online = self.engine.online_actions_enabled();
            if online {
                asked.shown =
                    Outgoing::of(&self.engine, &links, &self.cancel).map_err(|error| self.words.error(error))?;
            }
            // Only what a report has named and the person then sent.
            let send = if allow_online {
                asked.shown.both(&asked.approved)
            } else {
                Outgoing::default()
            };
            waiting = asked.shown.without(&send);
            // The next press sends what was approved before as well.
            all = asked.shown.clone();
            if !send.is_empty() {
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
                match online::check_document_links(&self.engine, &links, &send, &self.cancel) {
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
            }
            // What was found online before still stands, so the list keeps it.
            let dois = online::remembered_updates(&self.settings, &links, &self.cancel)
                .map_err(|error| self.words.error(error))?;
            findings.extend(dois.into_iter().filter_map(|check| {
                if send.dois.contains(&check.doi) {
                    return None;
                }
                let text = self.words.doi(&check)?;
                Some(self.finding(&document, text, None, HomeFindingKind::Retraction))
            }));
            if !online {
                caveat = Some(self.words.get("home-local-check"));
            } else if !waiting.is_empty() {
                let id = if send.is_empty() {
                    "home-online-first"
                } else {
                    "home-online-added"
                };
                let named = self.words.with(id, &[("what", &self.words.outgoing(&waiting))]);
                caveat = Some(caveat.map_or(named.clone(), |said| format!("{said} {named}")));
            }
        }
        self.asked.replace(asked);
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
        if let Some(file) = unnamed {
            notes.push(self.words.with("home-check-unnamed-bibliography", &[("file", &file)]));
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
        // A missing PDF is no fault of the document: a note below the summary says it.
        let find_pdfs = self.without_pdf(&checked.without_pdf).and_then(|(note, action)| {
            notes.push(note);
            action
        });
        let tools = HomeDocumentTools {
            basis: self.basis(),
            pack: (!comments && !items.is_empty()).then(|| HomePackSource::CheckedDocument {
                path: document.path.clone(),
            }),
            review: self
                .words
                .review(&findings, read.complete && !read.cites_everything && !items.is_empty()),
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
        let summary = self.words.counted(
            "home-checked",
            &[("citations", read.citations), ("findings", findings.len())],
        );
        let snapshot = match checked_snapshot {
            Some(snapshot) => snapshot,
            None => self.engine.snapshot().map_err(|error| self.words.error(error))?,
        };
        for item in &tools.items {
            if let Some(record) = snapshot.get(item).and_then(|r| r.object.as_record()) {
                self.remember_cited(record);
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
        if !waiting.is_empty() {
            let path = document.path.clone();
            report.actions.push(self.action(Target::Prepared(Prepared {
                label_id: "home-online-list",
                label: self.words.get("home-online-list"),
                help: self.words.get("home-online-list-help"),
                line: None,
                optional: Some(path.clone()),
                form: false,
                writes: false,
                cancellable: true,
                run: Arc::new(move |work, _| Ok(work.list_outgoing(&path, &all))),
            })));
        }
        report.actions.extend(find_pdfs);
        report.actions.extend(carry.map(|target| self.action(target)));
        report
            .actions
            .extend(offered.into_iter().map(|target| self.action(target)));
        report.tools = Some(Box::new(tools));
        report.citations = citations;
        report.note = (!notes.is_empty()).then(|| notes.join(" "));
        report.batch = additions.batch.map(|target| Box::new(self.action(target)));
        report.undo = self.undo_offer(Path::new(&document.path));
        Ok(HomeResult::Report { report })
    }

    /// Every value an online check of this document would send.
    fn list_outgoing(&self, path: &str, all: &Outgoing) -> HomeResult {
        let mut report = crate::home::document::plain_report(
            self.words
                .with("home-online-first", &[("what", &self.words.outgoing(all))]),
            Vec::new(),
        );
        let each = all.cases.iter().chain(&all.dois).chain(&all.urls);
        report.note = Some(each.map(String::as_str).collect::<Vec<_>>().join("\n"));
        let path = path.to_owned();
        report.actions.push(self.action(Target::BackToCheck { path }));
        HomeResult::Report { report }
    }

    /// One line for the cited references without a PDF: found in Zotero in one
    /// press, or looked for online when they come from one `.bib`.
    fn without_pdf(&self, missing: &[crate::service::WithoutPdf]) -> Option<(String, Option<HomeAction>)> {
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
        let action = target.map(|target| {
            let zotero = matches!(target, Target::OpenLink { .. });
            let mut action = self.action(target);
            if zotero {
                action.label = self.words.get("palette-reveal-in-zotero");
            }
            action
        });
        Some((text, action))
    }
}
impl Words {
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

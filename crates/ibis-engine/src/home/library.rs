//! Browse the active library and check its references.
//!
//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.
use super::{HomeResult, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::picker::{
    self, RowDetails,
    session::{palette::Links, peek},
};
use crate::settings::{LibrarySetting, Settings};
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeLibraryOverview, HomeTarget};
use ibis_core::contract::home::{HomeLibraryPage, HomeLibraryQuery, HomeLibraryRow};
use ibis_core::contract::picker::{PickerPeek, PickerRow};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use ibis_core::search::{SearchScope, SnapshotIndex, query::ParsedQuery};
use std::collections::BTreeMap;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// When Check Library last finished, per library, beside the settings.
const CHECKS: &str = "library-checks.json";
const DAY: u64 = 24 * 60 * 60;

fn check_key(source: Option<&LibrarySetting>) -> Option<String> {
    match source? {
        LibrarySetting::Bibtex(path) => Some(path.to_string_lossy().into_owned()),
        LibrarySetting::Zotero(_) => Some("zotero".to_owned()),
        LibrarySetting::ZoteroWeb(_) => Some("zotero.org".to_owned()),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl Work {
    fn checks(&self) -> BTreeMap<String, u64> {
        std::fs::read(self.settings.with_file_name(CHECKS))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Remember that Check Library just finished for this library.
    pub(super) fn checked_now(&self, source: Option<&LibrarySetting>) {
        let Some(key) = check_key(source) else {
            return;
        };
        let mut checks = self.checks();
        checks.insert(key, now());
        if let Ok(bytes) = serde_json::to_vec_pretty(&checks) {
            // Only a hint on the start page: a failed write leaves "Not checked yet".
            let _ = std::fs::write(self.settings.with_file_name(CHECKS), bytes);
        }
    }

    /// The start page's account of the library: read now, so its count and
    /// any problem are current. A library that cannot be read is reported,
    /// not an error, so the page still offers its ways out.
    pub(super) fn library_overview(
        &self,
        source: Option<&LibrarySetting>,
        saved: &Settings,
        query: HomeLibraryQuery,
    ) -> HomeLibraryOverview {
        let Some(source) = source else {
            return HomeLibraryOverview {
                page: None,
                name: self.words.get("library-none-chosen"),
                kind: String::new(),
                path: None,
                references: None,
                checked: self.words.get("home-library-checked-never"),
                problem: Some(self.words.get("picker-native-choose-sources")),
                actions: Vec::new(),
            };
        };
        let (name, kind, path, bib) = match source {
            LibrarySetting::Bibtex(path) => (
                crate::picker::library_display_name(ibis_core::contract::LibraryKind::File, &path.to_string_lossy()),
                self.words.get("home-library-kind-file"),
                Some(path.to_string_lossy().into_owned()),
                path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")),
            ),
            LibrarySetting::Zotero(_) => (
                "Zotero".to_owned(),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
            LibrarySetting::ZoteroWeb(_) => (
                "zotero.org".to_owned(),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
        };
        let read = crate::picker::open_library(
            &self.engine,
            source,
            false,
            saved.device.zotero_profile.as_deref(),
            &self.cancel,
        )
        .and_then(|()| self.engine.search_index())
        .and_then(|index| self.browse(&index, query, saved));
        let (references, page, problem) = match read {
            Ok((count, page)) => (
                Some(self.words.counted("home-library-references", &[("count", count)])),
                Some(page),
                None,
            ),
            Err(error) => (None, None, Some(self.words.error(error))),
        };
        let checked = match check_key(Some(source)).and_then(|key| self.checks().get(&key).copied()) {
            None => self.words.get("home-library-checked-never"),
            Some(when) => match now().saturating_sub(when) / DAY {
                0 => self.words.get("home-library-checked-today"),
                days => self
                    .words
                    .counted("home-library-checked-days", &[("count", days as usize)]),
            },
        };
        let mut actions = Vec::new();
        if problem.is_none() {
            let action = |target| self.words.action(self.revision, target);
            actions.push(action(HomeTarget::CheckLibrary {}));
            if let Some(path) = path.as_ref().filter(|path| bib && Path::new(path).is_absolute()) {
                actions.push(action(HomeTarget::TidyFile { path: path.clone() }));
                actions.push(action(HomeTarget::RenameFiles { path: path.clone() }));
                if self.engine.online_actions_enabled() {
                    actions.push(action(HomeTarget::FreePdfs { path: path.clone() }));
                }
            }
        }
        HomeLibraryOverview {
            page,
            name,
            kind,
            path,
            references,
            checked,
            problem,
            actions,
        }
    }

    fn browse(
        &self,
        index: &SnapshotIndex,
        mut query: HomeLibraryQuery,
        saved: &Settings,
    ) -> Result<(usize, HomeLibraryPage), EngineError> {
        const PAGE: usize = 20;
        let mut years = BTreeSet::new();
        let mut scope = HashSet::new();
        let mut count = 0;
        let year = query.year.as_deref().and_then(|s| s.parse::<i32>().ok());
        for object in index.snapshot().objects() {
            let Some(record) = object.object.as_record() else {
                continue;
            };
            count += 1;
            let issued = ibis_core::summary::issued_year(record.csl.get("issued"));
            years.extend(issued);
            if query.year.is_some() && issued.is_some() && issued == year {
                scope.insert(&record.id);
            }
        }
        // Keep a filter visible even if its last matching item disappeared.
        years.extend(year);
        let scope = SearchScope {
            libraries: None,
            items: query.year.as_ref().map(|_| &scope),
        };
        let text = query.text.trim();
        let parsed = ParsedQuery::parse(if text.is_empty() { "sort:title" } else { text }, &|| false)
            .ok_or(ErrorCode::BadInput)?;
        let (mut hits, _) = index
            .search_parsed(&parsed, count, scope, Default::default(), &|| false)
            .ok_or(ErrorCode::BadInput)?;
        hits.retain(|hit| !hit.partial);
        let total = hits.len();
        let selected = query.selected.as_ref().and_then(|id| {
            hits.iter()
                .position(|hit| hit.item.object.as_record().is_some_and(|record| &record.id == id))
        });
        if selected.is_none() {
            query.selected = None;
        }
        let offset = selected.unwrap_or(query.offset).min(total.saturating_sub(1)) / PAGE * PAGE;
        query.offset = offset;
        let mut actions = Vec::new();
        let mut peek = None;
        let rows = hits
            .into_iter()
            .skip(offset)
            .take(PAGE)
            .filter_map(|hit| {
                let row = picker::row(hit.item, self.words.0, RowDetails::default())?;
                if query.selected.as_ref() == Some(&row.id) {
                    peek = Some(self.library_peek(&row, saved));
                    actions.push(
                        self.words
                            .action(self.revision, HomeTarget::CopyCitation { item: row.id.clone() }),
                    );
                    if Links::for_reference(&self.engine, Some(&row.id), None, &self.cancel)
                        .open
                        .is_some()
                    {
                        actions.push(
                            self.words
                                .action(self.revision, HomeTarget::OpenReference { item: row.id.clone() }),
                        );
                    }
                }
                Some(HomeLibraryRow {
                    item: row.id,
                    title: row.title,
                    byline: row.full_byline,
                })
            })
            .collect();
        Ok((
            count,
            HomeLibraryPage {
                query,
                rows,
                peek,
                actions,
                years: years.into_iter().rev().map(|year| year.to_string()).collect(),
                matches: if total == 0 {
                    self.words.get("picker-filter-obstacle")
                } else {
                    self.words.counted("home-library-references", &[("count", total)])
                },
                previous: offset.checked_sub(PAGE),
                next: (offset + PAGE < total).then_some(offset + PAGE),
            },
        ))
    }

    /// Reuse the picker's citation and entry rendering without requesting a PDF.
    fn library_peek(&self, row: &PickerRow, saved: &Settings) -> String {
        let output = crate::outputs::or_default(Some(&super::document::style(saved)));
        let peek = peek::render(
            &self.engine,
            self.words.0,
            PickerPeek {
                pending: false,
                heading: row.kind_label.clone(),
                citation: None,
                entry: None,
                note: row.citation_key.clone(),
                file_uri: None,
                history: None,
            },
            row,
            Some(&output),
            saved.portable.citation_locale.as_deref(),
            &self.cancel,
        );
        [
            Some(peek.heading),
            peek.citation.map(|v| v.text),
            peek.entry.map(|v| v.text),
            peek.note,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
    }

    pub(super) fn check_library(&self, bib: Option<&Path>) -> Result<HomeResult, String> {
        let all = || CheckOnlineRequest {
            target: CheckScope::Library { library: None },
        };
        let mut findings = Vec::new();
        let mut notes = Vec::new();
        let mut suggested: Vec<SuggestedChange> = Vec::new();

        self.phase("home-checking-identifiers")?;
        let review = self
            .engine
            .call::<CheckIdentifiers>(all(), &self.cancel)
            .map_err(|error| self.words.error(error))?
            .data;
        findings.extend(review.issues.iter().map(|issue| {
            let id = match issue.problem {
                crate::online::IdentifierProblem::InvalidDoi => "review-invalid-doi",
                crate::online::IdentifierProblem::InvalidIsbn => "review-invalid-isbn",
                crate::online::IdentifierProblem::DoiNotFound => "review-doi-not-found",
            };
            self.library_finding(
                HomeFindingKind::Identifier,
                self.words.with(id, &[("key", &issue.record), ("value", &issue.value)]),
                None,
            )
        }));
        let offline = !review.online;
        if offline {
            notes.push(self.words.get("review-offline"));
        }
        suggested.extend(self.reviewed(review, HomeFindingKind::Identifier, bib, &mut findings));

        // The local review already explains the global switch. Keep service-specific failures.
        let mut service_error = |error: EngineError| {
            if offline && error.reason == Some(ErrorReason::OnlineActionsOff) {
                return;
            }
            let note = self.words.error(error);
            if !notes.contains(&note) {
                notes.push(note);
            }
        };
        self.phase("home-checking-names")?;
        match self.engine.call::<SuggestNames>(all(), &self.cancel) {
            Ok(names) => suggested.extend(self.reviewed(names.data, HomeFindingKind::Name, bib, &mut findings)),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
        }

        self.phase("home-checking-free-copies")?;
        match self.engine.call::<OpenAccess>(all(), &self.cancel) {
            Ok(free) => {
                let titles = self.titles_by_doi();
                for check in free.data.checks {
                    let Some(found) = check.open_access.filter(|found| found.is_oa) else {
                        continue;
                    };
                    if check.status != OpenAccessStatus::Found {
                        continue;
                    }
                    let Some(link) = found.pdf_url.or(found.url) else {
                        continue;
                    };
                    let title = titles.get(&check.doi.to_lowercase()).cloned().unwrap_or(check.doi);
                    findings.push(self.library_finding(
                        HomeFindingKind::FreeCopy,
                        self.words.with("home-free-copy", &[("title", &title)]),
                        Some(link),
                    ));
                }
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
        }

        let fixes = crate::online::fixes(&suggested);
        let message = self.words.counted(
            "home-library-checked",
            &[("changes", fixes.len()), ("findings", findings.len())],
        );
        let mut result = report(message, findings, None);
        if let HomeResult::Report { report } = &mut result {
            report.note = (!notes.is_empty()).then(|| notes.join(" "));
            if let Some(bib) = bib.filter(|_| !fixes.is_empty()) {
                report.fixes_file = Some(bib.display().to_string());
                report.fixes = fixes;
            }
        }
        Ok(result)
    }

    /// A review's suggestions: kept as fixes for a `.bib`, or reported as
    /// findings for a library Ibis does not write to.
    fn reviewed(
        &self,
        review: Suggestions,
        kind: HomeFindingKind,
        bib: Option<&Path>,
        findings: &mut Vec<HomeFinding>,
    ) -> Vec<SuggestedChange> {
        if bib.is_some() {
            return review.changes;
        }
        findings.extend(
            review
                .changes
                .into_iter()
                .map(|change| self.library_finding(kind, change.reason, None)),
        );
        Vec::new()
    }

    /// Each record's title by its DOI, lowercased, to name a free copy.
    fn titles_by_doi(&self) -> BTreeMap<String, String> {
        let Ok(snapshot) = self.engine.snapshot() else {
            return BTreeMap::new();
        };
        snapshot
            .objects()
            .iter()
            .filter_map(|object| match &object.object {
                LibraryObject::Record(record) => {
                    let csl = record.csl.to_map();
                    Some((
                        ibis_core::identifier::record_doi(record)?.to_lowercase(),
                        csl.get("title")?.as_str()?.to_owned(),
                    ))
                }
                _ => None,
            })
            .collect()
    }

    fn library_finding(&self, kind: HomeFindingKind, text: String, link: Option<String>) -> HomeFinding {
        HomeFinding {
            kind,
            text,
            place: None,
            location: None,
            action: link
                .filter(|url| crate::actions::home::web_link(url))
                .map(|url| self.words.action(self.revision, HomeTarget::OpenLink { url })),
        }
    }
}

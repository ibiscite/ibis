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
use ibis_core::contract::home::{HomeBrowsePage, HomeSourceQuery, HomeSourceRow};
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeLibraryOverview, HomeTarget};
use ibis_core::contract::picker::{PickerPeek, PickerRow};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use ibis_core::search::{SearchScope, SnapshotIndex, query::ParsedQuery};
use std::collections::BTreeMap;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// When Check Library last finished, per library, beside the settings.
const CHECKS: &str = "library-checks.json";
const DAY: u64 = 24 * 60 * 60;

fn check_key(source: Option<&LibrarySetting>) -> String {
    match source {
        None => "ibis".into(),
        Some(LibrarySetting::Bibtex(path)) => path.to_string_lossy().into_owned(),
        Some(LibrarySetting::Zotero(_)) => "zotero".into(),
        Some(LibrarySetting::ZoteroWeb(_)) => "zotero.org".into(),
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
        let key = check_key(source);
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
        query: HomeSourceQuery,
    ) -> HomeLibraryOverview {
        let (name, kind, path, bib) = match source {
            None => (self.words.get("local-library"), String::new(), None, false),
            Some(LibrarySetting::Bibtex(path)) => (
                crate::picker::library_display_name(ibis_core::contract::LibraryKind::File, &path.to_string_lossy()),
                self.words.get("home-library-kind-file"),
                Some(path.to_string_lossy().into_owned()),
                path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")),
            ),
            Some(LibrarySetting::Zotero(_)) => (
                self.words.get("picker-native-zotero"),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
            Some(LibrarySetting::ZoteroWeb(_)) => (
                self.words.get("picker-native-zotero-web"),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
        };
        let read = match source {
            Some(source) => crate::picker::open_library(
                &self.engine,
                source,
                false,
                saved.device.zotero_profile.as_deref(),
                &self.cancel,
            )
            .and_then(|()| self.engine.search_index())
            .and_then(|index| self.browse(&index, query, saved))
            .map(|(count, page)| (count, Some(page))),
            None => self.engine.open_committed(&self.settings).and_then(|id| {
                let snapshot = self.engine.snapshot()?;
                Ok((
                    crate::health::counts(&snapshot).get(&id).copied().unwrap_or_default(),
                    None,
                ))
            }),
        };
        let (references, page, problem) = match read {
            Ok((count, page)) => (
                Some(self.words.counted("home-library-references", &[("count", count)])),
                page,
                None,
            ),
            Err(error) => (None, None, Some(self.words.error(error))),
        };
        let checked = match self.checks().get(&check_key(source)).copied() {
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
        mut query: HomeSourceQuery,
        saved: &Settings,
    ) -> Result<(usize, HomeBrowsePage), EngineError> {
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
                Some(HomeSourceRow {
                    item: row.id,
                    title: row.title,
                    byline: row.full_byline,
                })
            })
            .collect();
        Ok((
            count,
            HomeBrowsePage {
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

use super::Words;
use crate::library::{
    identity::random_id,
    merge::{self, Decision},
    store::{LocalLibrary, pdf_path, read_objects, read_pdf, unavailable},
};
use ibis_core::{
    contract::{Collection, Csl, ItemRef, Record, Snapshot, SnapshotObject, home::*},
    search::SearchOptions,
    summary::{RecordSummary, capped},
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::sync::Arc;

const SAVED_SEARCH_VERSION: i64 = 1;
const PAGE_ROWS: usize = 300;

pub(crate) fn browse(request: HomeBrowseRequest, settings: &Path) -> Result<HomeLibraryView, EngineError> {
    let library = LocalLibrary::connect(&crate::settings::library_root(settings)?)?;
    let read = library.db.unchecked_transaction().map_err(unavailable)?;
    let objects = read_objects(&read, &library.id)?;
    let review = merge::review(&read, &library.id)?;
    let words = Words(request.language);
    let settings = request.query;
    let mut query = settings.clone();
    text(&query.query, 4096)?;
    if let Some(name) = &settings.saved_search {
        let text: String = read
            .query_row(
                "SELECT query FROM saved_searches WHERE id=? AND version=?",
                params![name, SAVED_SEARCH_VERSION],
                |row| row.get(0),
            )
            .optional()
            .map_err(unavailable)?
            .ok_or(ErrorCode::NotFound)?;
        query = serde_json::from_str(&text).map_err(unavailable)?;
        query.selected = settings.selected;
        query.saved_search = settings.saved_search.clone();
    }
    let mut collections = Vec::new();
    let mut membership: BTreeMap<ItemRef, Vec<String>> = BTreeMap::new();
    let mut pdfs = BTreeSet::new();
    for object in &objects {
        match object {
            LibraryObject::Collection(collection) if review.resolve(&collection.id) == Some(&collection.id) => {
                collections.push(HomeLibraryChoice {
                    id: collection.id.key.clone(),
                    title: collection.name.clone(),
                });
                for item in &collection.items {
                    membership
                        .entry(item.clone())
                        .or_default()
                        .push(collection.id.key.clone());
                }
            }
            LibraryObject::Attachment(attachment)
                if attachment.media_type == "application/pdf"
                    && review.resolve(&attachment.id) == Some(&attachment.id) =>
            {
                pdfs.extend(attachment.parent.iter().cloned());
            }
            _ => {}
        }
    }
    collections.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    let missing = query
        .collection
        .as_ref()
        .is_some_and(|id| !collections.iter().any(|choice| &choice.id == id));
    let matches = |record: &Record| {
        let live = if query.trash {
            review.trashed.contains(&record.id)
        } else {
            review.resolve(&record.id) == Some(&record.id)
        };
        live && query.collection.as_ref().is_none_or(|collection| {
            membership
                .get(&record.id)
                .is_some_and(|items| items.contains(collection))
        }) && query
            .pdf
            .is_none_or(|filter| pdfs.contains(&record.id) == (filter == HomeLibraryPdf::With))
    };
    let mut records: Vec<_> = objects
        .iter()
        .filter_map(LibraryObject::as_record)
        .filter(|record| matches(record))
        .collect();
    if !query.query.trim().is_empty() {
        let snapshot = Snapshot::new(objects.clone()).map_err(unavailable)?;
        let index = SnapshotIndex::new(Arc::new(snapshot));
        let ids = records.iter().map(|record| &record.id).collect();
        let parsed = ParsedQuery::parse(&query.query, &|| false).ok_or(ErrorCode::BadInput)?;
        let (hits, _) = index
            .search_parsed(
                &parsed,
                records.len(),
                SearchScope {
                    items: Some(&ids),
                    libraries: None,
                },
                SearchOptions::default(),
                &|| false,
            )
            .ok_or(ErrorCode::BadInput)?;
        let by_id: BTreeMap<_, _> = records.into_iter().map(|record| (&record.id, record)).collect();
        records = hits
            .into_iter()
            .filter_map(|hit| by_id.get(hit.item.object.id()).copied())
            .collect();
    }
    let mut rows: Vec<_> = records
        .iter()
        .map(|record| {
            let (title, author, year, _) = fields(record);
            let row = HomeLibraryRow {
                item: record.id.clone(),
                revision: review
                    .revision(&record.id)
                    .cloned()
                    .ok_or(ErrorCode::SourceUnavailable)?,
                title: if title.is_empty() {
                    words.get("picker-native-untitled")
                } else {
                    capped(&title, 300)
                },
                author: capped(&author, 240),
                year,
                notes: String::new(),
                has_pdf: pdfs.contains(&record.id),
                collections: membership.get(&record.id).cloned().unwrap_or_default(),
            };
            Ok((row, record))
        })
        .collect::<Result<_, EngineError>>()?;
    match query.sort.unwrap_or(if query.query.trim().is_empty() {
        HomeLibrarySort::DateAdded
    } else {
        HomeLibrarySort::Relevance
    }) {
        HomeLibrarySort::DateAdded => {
            rows.sort_by(|(_, a), (_, b)| b.added_at.cmp(&a.added_at).then_with(|| a.id.cmp(&b.id)))
        }
        HomeLibrarySort::Title => rows.sort_by_cached_key(|(row, _)| row.title.to_lowercase()),
        HomeLibrarySort::Author => rows.sort_by_cached_key(|(row, _)| row.author.to_lowercase()),
        HomeLibrarySort::Year => rows.sort_by(|(a, _), (b, _)| b.year.cmp(&a.year)),
        HomeLibrarySort::Relevance => {}
    }
    let count = rows.len();
    let selected = rows
        .iter()
        .find(|(row, _)| query.selected.as_ref() == Some(&row.item))
        .map(|(row, record)| {
            let (title, author, year, notes) = fields(record);
            HomeLibraryRow {
                title,
                author,
                year,
                notes,
                ..row.clone()
            }
        });
    let summary = if missing {
        words.get("home-local-unavailable-filter")
    } else if count == 0 {
        words.get(
            if !query.query.is_empty() || query.collection.is_some() || query.pdf.is_some() {
                "home-local-no-matches"
            } else if query.trash {
                "home-local-trash-empty"
            } else {
                "home-local-ready"
            },
        )
    } else if count > PAGE_ROWS {
        words.counted("home-local-limited", &[("shown", PAGE_ROWS), ("count", count)])
    } else {
        words.counted("home-library-references", &[("count", count)])
    };
    let mut statement = read
        .prepare("SELECT id,name FROM saved_searches WHERE version=? ORDER BY name COLLATE NOCASE,id")
        .map_err(unavailable)?;
    let saved_searches = statement
        .query_map([SAVED_SEARCH_VERSION], |row| {
            Ok(HomeLibraryChoice {
                id: row.get(0)?,
                title: row.get(1)?,
            })
        })
        .map_err(unavailable)?
        .collect::<Result<_, _>>()
        .map_err(unavailable)?;
    Ok(HomeLibraryView {
        query,
        rows: rows.into_iter().take(PAGE_ROWS).map(|(row, _)| row).collect(),
        selected,
        collections,
        saved_searches,
        summary,
        words: library_words(words),
    })
}

fn fields(record: &Record) -> (String, String, String, String) {
    let summary = RecordSummary::of(|key| record.csl.get(key));
    (
        summary.title.unwrap_or_default(),
        summary
            .authors
            .into_iter()
            .map(|author| author.name)
            .collect::<Vec<_>>()
            .join("; "),
        summary.year.unwrap_or_default(),
        record
            .csl
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    )
}

fn library_words(words: Words) -> HomeLibraryWords {
    let get = |id: &str| words.get(id);
    HomeLibraryWords {
        search: get("picker-search-label"),
        add: get("home-add-reference"),
        save: get("home-local-save"),
        edit: get("home-local-edit"),
        title: get("home-local-title"),
        author: get("home-local-author"),
        year: get("home-local-year"),
        notes: get("home-local-notes"),
        cite: get("home-local-cite"),
        trash: get("home-local-trash"),
        move_to_trash: get("home-local-move-to-trash"),
        restore: get("home-local-restore"),
        collections: get("home-local-collections"),
        new_collection: get("home-local-new-collection"),
        add_to_collection: get("home-local-add-to-collection"),
        saved_searches: get("home-local-saved-searches"),
        save_search: get("home-local-save-search"),
        name: get("home-local-name"),
        all: get("home-local-all"),
        sort: get("home-local-sort"),
        date_added: get("home-local-date-added"),
        relevance: get("home-local-relevance"),
        with_pdf: get("home-local-with-pdf"),
        without_pdf: get("home-local-without-pdf"),
        import_files: get("home-local-import"),
        back: get("home-local-back"),
        cancel: get("home-cancel"),
        documents: get("home-documents"),
        empty: get("home-local-ready"),
        pdf: get("home-local-pdf"),
        refresh: get("home-refresh"),
    }
}

fn text(value: &str, limit: usize) -> Result<&str, EngineError> {
    let value = value.trim();
    if value.len() > limit || value.contains('\0') {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(value)
}

fn edited_fields(
    prior: Option<&Record>,
    title: &str,
    author: &str,
    year: &str,
    notes: &str,
) -> Result<Csl, EngineError> {
    let (title, author, year) = (text(title, 4096)?, text(author, 4096)?, text(year, 128)?);
    text(notes, 64 * 1024)?;
    if title.is_empty() {
        return Err(ErrorCode::BadInput.into());
    }
    let mut csl = prior.map(|record| record.csl.clone()).unwrap_or_else(|| {
        let mut csl = Csl::new();
        csl.insert("type".into(), json!("article-journal"));
        csl
    });
    let previous = prior.map(fields).unwrap_or_default();
    for (key, unchanged, value) in [
        ("title", title == previous.0, Some(json!(title))),
        (
            "author",
            author == previous.1,
            (!author.is_empty()).then(|| {
                json!(
                    author
                        .split(';')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(|name| {
                            match name.split_once(',') {
                                Some((family, given)) => json!({"family":family.trim(), "given":given.trim()}),
                                None => json!({"literal":name}),
                            }
                        })
                        .collect::<Vec<_>>()
                )
            }),
        ),
        (
            "issued",
            year == previous.2,
            (!year.is_empty()).then(|| {
                year.parse::<i32>()
                    .map_or_else(|_| json!({"literal":year}), |year| json!({"date-parts":[[year]]}))
            }),
        ),
        (
            "note",
            notes == previous.3,
            (!notes.trim().is_empty()).then(|| json!(notes)),
        ),
    ] {
        if !unchanged {
            match value {
                Some(value) => {
                    csl.insert(key.into(), value);
                }
                None => {
                    csl.remove(key);
                }
            }
        }
    }
    Ok(csl)
}

fn stale_edit() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

impl Work {
    /// Only a live committed reference can open the copy owned by this profile.
    pub(super) fn library_pdf(&self, item: &ItemRef) -> Result<Option<String>, EngineError> {
        let local = LocalLibrary::connect(&crate::settings::library_root(&self.settings)?)?;
        if item.library != local.id {
            return Ok(None);
        }
        let snapshot = merge::committed(&local.db, &local.id)?;
        if snapshot.get(item).and_then(|row| row.object.as_record()).is_none() {
            return Ok(None);
        }
        for object in snapshot.objects() {
            self.cancel.check()?;
            if let LibraryObject::Attachment(file) = &object.object
                && file.parent.as_ref() == Some(item)
                && file.media_type == "application/pdf"
                && let Some(hash) = &file.content_hash
                && read_pdf(&local.root, hash).is_ok()
            {
                let path = pdf_path(&local.root, hash)?;
                return url::Url::from_file_path(path)
                    .map(|uri| Some(uri.into()))
                    .map_err(|()| ErrorCode::BadInput.into());
            }
        }
        Ok(None)
    }

    pub(super) fn change_library(&self, change: HomeLibraryChange) -> Result<Option<ItemRef>, EngineError> {
        use HomeLibraryChange::*;
        let mut local = LocalLibrary::connect(&crate::settings::library_root(&self.settings)?)?;
        let trashing = matches!(change, Trash { .. });
        let selected = match change {
            Add {
                title,
                author,
                year,
                notes,
            } => Some(
                local
                    .add(edited_fields(None, &title, &author, &year, &notes)?, None, None)?
                    .item,
            ),
            Edit {
                item,
                revision,
                title,
                author,
                year,
                notes,
            } => {
                let object = read_objects(&local.db, &local.id)?
                    .into_iter()
                    .find(|object| object.id() == &item)
                    .ok_or(ErrorCode::NotFound)?;
                let original = SnapshotObject::new(object).map_err(unavailable)?;
                let fields = edited_fields(original.object.as_record(), &title, &author, &year, &notes)?;
                Some(
                    local
                        .edit_reviewed(&item, &original.fingerprints.full, &revision, fields)?
                        .item,
                )
            }
            Trash { item, revision } | Restore { item, revision } => {
                let trash = trashing;
                let review = local.review()?;
                if review.revision(&item) != Some(&revision)
                    || if trash {
                        review.resolve(&item) != Some(&item)
                    } else {
                        !review.trashed.contains(&item)
                    }
                    || !read_objects(&local.db, &local.id)?
                        .iter()
                        .any(|object| object.id() == &item && object.as_record().is_some())
                {
                    return Err(stale_edit());
                }
                local.decide(&review, &item, Decision::Trash(trash))?;
                (!trash).then_some(item)
            }
            CreateCollection { name } => {
                let name = text(&name, 256)?;
                if name.is_empty() {
                    return Err(ErrorCode::BadInput.into());
                }
                let collection = LibraryObject::Collection(Collection {
                    id: ItemRef {
                        key: random_id()?,
                        library: local.id.clone(),
                    },
                    name: name.into(),
                    parent: None,
                    items: Vec::new(),
                });
                local
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(unavailable)
                    .and_then(|tx| {
                        merge::save(&tx, &collection)?;
                        tx.commit().map_err(unavailable)
                    })?;
                None
            }
            AddToCollection {
                item,
                revision,
                collection,
            } => {
                let tx = local
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(unavailable)?;
                let review = merge::review(&tx, &local.id)?;
                if review.revision(&item) != Some(&revision) || review.resolve(&item) != Some(&item) {
                    return Err(stale_edit());
                }
                let mut objects = read_objects(&tx, &local.id)?;
                if !objects
                    .iter()
                    .any(|object| object.id() == &item && object.as_record().is_some())
                {
                    return Err(ErrorCode::NotFound.into());
                }
                let object = objects
                    .iter_mut()
                    .find(|object| object.id().key == collection)
                    .ok_or(ErrorCode::NotFound)?;
                let LibraryObject::Collection(group) = object else {
                    return Err(ErrorCode::BadInput.into());
                };
                if review.resolve(&group.id) != Some(&group.id) {
                    return Err(stale_edit());
                }
                if !group.items.contains(&item) {
                    group.items.push(item.clone());
                    merge::save(&tx, object)?;
                }
                tx.commit().map_err(unavailable)?;
                Some(item)
            }
            SaveSearch { name, mut query } => {
                let name = text(&name, 256)?;
                if name.is_empty() || query.saved_search.is_some() {
                    return Err(ErrorCode::BadInput.into());
                }
                text(&query.query, 4096)?;
                query.selected = None;
                local
                    .db
                    .execute(
                        "INSERT INTO saved_searches(id,name,version,query) VALUES(?,?,?,?)",
                        params![
                            random_id()?,
                            name,
                            SAVED_SEARCH_VERSION,
                            serde_json::to_string(&query).map_err(unavailable)?
                        ],
                    )
                    .map_err(unavailable)?;
                None
            }
            ImportFiles { paths } => import_files(&mut local, paths, &self.cancel)?,
        };
        Ok(selected)
    }
}

fn import_files(
    local: &mut LocalLibrary,
    paths: Vec<String>,
    cancel: &crate::Cancellation,
) -> Result<Option<ItemRef>, EngineError> {
    use ibis_sources::{inspect_import, library_id, names_a_library, pdf::PdfReader};
    if paths.is_empty() || paths.len() > 32 {
        return Err(ErrorCode::BadInput.into());
    }
    let mut selected = None;
    for path in &paths {
        cancel.check()?;
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(ErrorCode::BadInput.into());
        }
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) {
            let title = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or(ErrorCode::BadInput)?;
            let stop = cancel.clone();
            let pdf = PdfReader::attachment_bytes(path, Arc::new(move || stop.is_cancelled())).map_err(unavailable)?;
            let fields = edited_fields(None, title, "", "", "")?;
            selected = Some(local.add(fields, None, Some(&pdf))?.item);
        } else if names_a_library(path) {
            let mut source = inspect_import(path, &|| cancel.is_cancelled()).map_err(unavailable)?;
            source.library = library_id(&path.canonicalize().map_err(unavailable)?);
            source.snapshot = Snapshot::new(
                source
                    .snapshot
                    .objects()
                    .iter()
                    .filter_map(|row| {
                        let mut record = row.object.as_record()?.clone();
                        record.id.library = source.library.clone();
                        Some(LibraryObject::Record(record))
                    })
                    .collect(),
            )
            .map_err(unavailable)?;
            if source.snapshot.objects().is_empty() {
                return Err(ErrorCode::BadInput.into());
            }
            local.import(&source, cancel)?;
        } else {
            return Err(ErrorCode::BadInput.into());
        }
    }
    Ok(selected)
}

mod browser;
pub(crate) use browser::Browser;

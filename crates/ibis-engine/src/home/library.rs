//! Browse the active library and check its references.
//!
//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.

use super::{HomeResult, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::settings::{LibrarySetting, Settings};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use ibis_core::search::{SearchScope, SnapshotIndex, query::ParsedQuery};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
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
    pub(super) fn library_overview(&self, source: Option<&LibrarySetting>, saved: &Settings) -> HomeLibraryOverview {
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
            .map(|index| {
                index
                    .snapshot()
                    .objects()
                    .iter()
                    .filter(|o| o.object.as_record().is_some())
                    .count()
            }),
            None => self.engine.open_committed(&self.settings).and_then(|id| {
                let snapshot = self.engine.snapshot()?;
                Ok(crate::health::counts(&snapshot).get(&id).copied().unwrap_or_default())
            }),
        };
        let (references, problem) = match read {
            Ok(count) => (
                Some(self.words.counted("home-library-references", &[("count", count)])),
                None,
            ),
            Err(error) => (None, Some(self.words.error(error))),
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
            name,
            kind,
            path,
            references,
            checked,
            problem,
            actions,
        }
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

const SAVED_SEARCH_VERSION: i64 = 3;
const SELECTION_LIMIT: usize = 1000;
const PAGE_ROWS: usize = 300;

// A connection holds at most one library snapshot and one ordering. A page
// or detail request only materializes the requested rows. No transaction
// stays open between calls. SQLite invalidates the cache on other writers.
#[derive(Default)]
pub(crate) struct Browse {
    pub(super) connected: BTreeMap<String, String>,
    pub(super) problem: Option<String>,
    local: Option<LocalLibrary>,
    cache: Option<Cache>,
}
struct Cache {
    version: i64,
    objects: Vec<LibraryObject>,
    review: merge::Review,
    index: Option<SnapshotIndex>,
    order: Option<(HomeLibraryQuery, Vec<usize>)>,
}
impl Browse {
    pub(crate) fn read(&mut self, request: HomeBrowseRequest, settings: &Path) -> Result<HomeLibraryView, EngineError> {
        if self.local.is_none() {
            self.local = Some(LocalLibrary::connect(&crate::settings::library_root(settings)?)?);
        }
        let library = self.local.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
        let read = library.db.unchecked_transaction().map_err(unavailable)?;
        let version = read
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .map_err(unavailable)?;
        if self.cache.as_ref().is_none_or(|c| c.version != version) {
            let objects = read_objects(&read, &library.id)?;
            let review = merge::review_objects(&read, &library.id, &objects)?;
            self.cache = Some(Cache {
                version,
                objects,
                review,
                index: None,
                order: None,
            });
        }
        let cache = self.cache.as_mut().ok_or(ErrorCode::SourceUnavailable)?;
        let objects = &cache.objects;
        let review = &cache.review;
        let words = Words(request.language);
        let mut query = request.query;
        text(&query.query, 4096)?;
        if let Some(name) = query.saved_search.take() {
            let text: String = read
                .query_row(
                    "SELECT query FROM saved_searches WHERE id=? AND version=?",
                    params![name, SAVED_SEARCH_VERSION],
                    |row| row.get(0),
                )
                .optional()
                .map_err(unavailable)?
                .ok_or(ErrorCode::NotFound)?;
            query = HomeLibraryQuery {
                offset: query.offset,
                selected: query.selected,
                saved_search: Some(name),
                ..serde_json::from_str(&text).map_err(unavailable)?
            };
        }
        let mut collections = Vec::new();
        let mut membership: BTreeMap<ItemRef, Vec<String>> = BTreeMap::new();
        let mut pdfs = BTreeSet::new();
        for object in objects {
            match object {
                LibraryObject::Collection(collection) if review.resolve(&collection.id) == Some(&collection.id) => {
                    collections.push(HomeLibraryChoice {
                        revision: review.revision(&collection.id).cloned(),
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
        let mut years = BTreeSet::new();
        years.extend(query.year.clone());
        let (links, sources) = sources(
            &read,
            settings,
            words,
            review,
            query.source.as_deref(),
            &self.connected,
            self.problem.as_deref(),
        )?;
        let revisions = Revisions::new(&read, review, objects)?;
        let problem = query
            .source
            .as_ref()
            .and_then(|id| sources.iter().find(|s| &s.id == id).and_then(|s| s.problem.clone()));
        let matches = |record: &Record| {
            let live = if query.trash {
                review.trashed.contains(&record.id)
            } else {
                review.resolve(&record.id) == Some(&record.id)
            };
            live && query
                .source
                .as_ref()
                .is_none_or(|source| links.get(&record.id.key).is_some_and(|ids| ids.contains(source)))
                && query.collection.as_ref().is_none_or(|collection| {
                    membership
                        .get(&record.id)
                        .is_some_and(|items| items.contains(collection))
                })
                && query
                    .pdf
                    .is_none_or(|filter| pdfs.contains(&record.id) == (filter == HomeLibraryPdf::With))
        };
        let mut key = query.clone();
        key.offset = 0;
        key.selected = None;
        let records: Vec<_> = objects.iter().filter_map(LibraryObject::as_record).collect();
        let record = |i: usize| records[i];
        for r in &records {
            if let Some(year) = ibis_core::summary::issued_year(r.csl.get("issued")) {
                years.insert(year.to_string());
            }
        }
        if cache.order.as_ref().is_none_or(|(last, _)| last != &key) {
            let mut order: Vec<usize> = records
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    (matches(r)
                        && query.year.as_ref().is_none_or(|year| {
                            ibis_core::summary::issued_year(r.csl.get("issued")).is_some_and(|y| y.to_string() == *year)
                        }))
                    .then_some(i)
                })
                .collect();
            let searching = !query.query.trim().is_empty();
            if searching {
                if cache.index.is_none() {
                    cache.index = Some(SnapshotIndex::new(Arc::new(
                        Snapshot::new(objects.clone()).map_err(unavailable)?,
                    )));
                }
                let index = cache.index.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
                let ids = order.iter().map(|&i| &record(i).id).collect();
                let parsed = ParsedQuery::parse(&query.query, &|| false).ok_or(ErrorCode::BadInput)?;
                let (hits, _) = index
                    .search_parsed(
                        &parsed,
                        order.len(),
                        SearchScope {
                            items: Some(&ids),
                            libraries: None,
                        },
                        SearchOptions::default(),
                        &|| false,
                    )
                    .ok_or(ErrorCode::BadInput)?;
                let by_id: BTreeMap<_, _> = order.into_iter().map(|i| (&record(i).id, i)).collect();
                order = hits
                    .into_iter()
                    .filter_map(|hit| by_id.get(hit.item.object.id()).copied())
                    .collect();
            } else {
                order.sort_unstable_by_key(|&i| &record(i).id);
            }
            match query.sort.unwrap_or(if searching {
                HomeLibrarySort::Relevance
            } else {
                HomeLibrarySort::DateAdded
            }) {
                // One import gives many references the same date.
                HomeLibrarySort::DateAdded => order.sort_by_cached_key(|&i| {
                    (
                        std::cmp::Reverse(&record(i).added_at),
                        field(record(i), "title").to_lowercase(),
                    )
                }),
                HomeLibrarySort::Title => order.sort_by_cached_key(|&i| field(record(i), "title").to_lowercase()),
                HomeLibrarySort::Author => order.sort_by_cached_key(|&i| fields(record(i)).1.to_lowercase()),
                HomeLibrarySort::Year => order.sort_by_cached_key(|&i| {
                    std::cmp::Reverse(ibis_core::summary::issued_year(record(i).csl.get("issued")))
                }),
                HomeLibrarySort::Relevance => {}
            }
            cache.order = Some((key, order));
        }
        let order = &cache.order.as_ref().ok_or(ErrorCode::SourceUnavailable)?.1;
        let count = order.len();
        let pair = |r: &Record| {
            Ok::<_, EngineError>(HomeLibraryItem {
                item: r.id.clone(),
                revision: revisions.get(&r.id)?,
            })
        };
        let selection = if request.select_all == Some(true) {
            if count > SELECTION_LIMIT {
                return Err(ErrorCode::BadInput.into());
            }
            order.iter().map(|&i| pair(record(i))).collect::<Result<_, _>>()?
        } else {
            vec![]
        };
        let row = |record: &Record, full: bool| {
            let (title, author, year, notes) = fields(record);
            Ok::<_, EngineError>(HomeLibraryRow {
                item: record.id.clone(),
                revision: pair(record)?.revision,
                title: if full {
                    title
                } else if title.is_empty() {
                    words.get("picker-native-untitled")
                } else {
                    capped(&title, 300)
                },
                author: if full { author } else { capped(&author, 240) },
                year,
                notes: if full { notes } else { String::new() },
                key: record.citation_key().ok().flatten().unwrap_or_default().to_owned(),
                venue: field(record, "container-title").to_owned(),
                sources: links.get(&record.id.key).cloned().unwrap_or_default(),
                has_pdf: pdfs.contains(&record.id),
                collections: membership.get(&record.id).cloned().unwrap_or_default(),
            })
        };
        let selected = query
            .selected
            .as_ref()
            .and_then(|id| order.iter().map(|&i| record(i)).find(|r| &r.id == id))
            .map(|r| row(r, true))
            .transpose()?;
        let rows = order
            .iter()
            .skip(query.offset)
            .take(PAGE_ROWS)
            .map(|&i| row(record(i), false))
            .collect::<Result<_, _>>()?;
        let matches = if let Some(problem) = problem {
            problem
        } else if missing {
            words.get("home-local-unavailable-filter")
        } else if count == 0 {
            words.get(
                if !query.query.is_empty()
                    || query.source.is_some()
                    || query.year.is_some()
                    || query.collection.is_some()
                    || query.pdf.is_some()
                {
                    "home-local-no-matches"
                } else if query.trash {
                    "home-local-trash-empty"
                } else {
                    "home-local-ready"
                },
            )
        } else {
            words.counted("home-library-references", &[("count", count)])
        };
        let mut statement = read
            .prepare("SELECT id,name FROM saved_searches WHERE version=? ORDER BY name COLLATE NOCASE,id")
            .map_err(unavailable)?;
        let saved_searches = statement
            .query_map([SAVED_SEARCH_VERSION], |row| {
                Ok(HomeLibraryChoice {
                    revision: None,
                    id: row.get(0)?,
                    title: row.get(1)?,
                })
            })
            .map_err(unavailable)?
            .collect::<Result<_, _>>()
            .map_err(unavailable)?;
        Ok(HomeLibraryView {
            query,
            rows,
            years: years.into_iter().rev().collect(),
            sources,
            selection,
            selection_limit: SELECTION_LIMIT,
            total: count,
            can_undo: undo(&read, &revisions)?.is_some(),
            selected,
            collections,
            saved_searches,
            matches,
            words: library_words(words),
        })
    }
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
        key: get("local-key"),
        venue: get("local-venue"),
        source: get("local-origin"),
        files: get("picker-row-files"),
        undo: get("picker-undo"),
        merge: get("local-merge"),
        keep: get("local-keep"),
        preview: get("local-preview"),
        open: get("home-open-reference"),
        export: get("home-export-references"),
        share: get("home-share-action"),
        clear_filters: get("home-local-clear-filters"),
        select_all: get("home-local-select-all"),
        remove_from_collection: get("home-local-remove-from-collection"),
        rename_collection: get("home-local-rename-collection"),
        delete_collection: get("home-local-delete-collection"),
        delete_permanently: get("home-local-delete-permanently"),
        confirm_delete: get("home-local-confirm-delete"),
        apply_venue: get("home-local-apply-venue"),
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
                let kept = prior.and_then(|record| record.csl.get("author")?.as_array());
                author
                    .split(';')
                    .filter_map(|name| {
                        // The form shows "Avery Vale". A name left as it was keeps its parts.
                        let same = kept.into_iter().flatten().find(|value| {
                            let one = json!([value]);
                            let shown = RecordSummary::of(|key| (key == "author").then_some(&one));
                            shown.authors.first().is_some_and(|author| author.name == name.trim())
                        });
                        same.cloned().or_else(|| crate::online::typed_person(name))
                    })
                    .collect()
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
}

mod changes;
use changes::*;
#[cfg(test)]
mod tests;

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

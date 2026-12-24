//! Browse the active library and check its references.
//!
//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.

use super::{HomeResult, LibraryView, Target, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::settings::{LibrarySetting, Settings};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use ibis_core::search::SnapshotIndex;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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
        explicit: bool,
    ) -> HomeLibraryOverview {
        let (name, kind, path) = match source {
            None => (self.words.get("local-library"), String::new(), None),
            Some(LibrarySetting::Bibtex(path)) => (
                crate::picker::library_display_name(ibis_core::contract::LibraryKind::File, &path.to_string_lossy()),
                self.words.get("home-library-kind-file"),
                Some(path.to_string_lossy().into_owned()),
            ),
            Some(LibrarySetting::Zotero(_)) => (
                self.words.get("picker-native-zotero"),
                self.words.get("home-library-kind-zotero"),
                None,
            ),
            Some(LibrarySetting::ZoteroWeb(_)) => (
                self.words.get("picker-native-zotero-web"),
                self.words.get("home-library-kind-zotero"),
                None,
            ),
        };
        let profile = saved.device.zotero_profile.as_deref();
        let read = self.engine.open_chosen(
            &self.settings,
            source,
            profile,
            LibraryView::app(explicit),
            &self.cancel,
        );
        let problem = read.unwrap_or_else(Some).map(|error| self.words.error(error));
        let bibliography = path.clone().filter(|path| {
            let path = Path::new(path);
            problem.is_none()
                && path.is_absolute()
                && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
        });
        let references = if problem.is_none() {
            self.engine.snapshot().ok().map(|snapshot| {
                let count = crate::health::counts(&snapshot).values().sum();
                self.words.counted("home-library-references", &[("count", count)])
            })
        } else {
            None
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
        HomeLibraryOverview {
            name,
            kind,
            path,
            bibliography,
            references,
            checked,
            problem,
            actions: Vec::new(),
            attention: Vec::new(),
        }
    }

    /// What can be done with the library the overview could read.
    pub(super) fn library_tools(&self, overview: &HomeLibraryOverview) -> Vec<Target> {
        if overview.problem.is_some() {
            return Vec::new();
        }
        let mut tools = vec![Target::CheckLibrary];
        if let Some(path) = overview.bibliography.as_ref().map(PathBuf::from) {
            tools.push(Target::TidyFile { path: path.clone() });
            tools.push(Target::RenameFiles { path: path.clone() });
            if self.engine.online_actions_enabled() {
                tools.push(Target::FreePdfs { path });
            }
        }
        tools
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
                report.fixes = Some(self.offer(Target::Correct {
                    path: bib.to_owned(),
                    set: fixes,
                }));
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
                .map(|url| self.action(Target::OpenLink { url })),
            leave: None,
        }
    }
}

use super::Words;
use crate::library::{
    identity::random_id,
    merge::{self, Decision},
    store::{LocalLibrary, read_objects, unavailable},
};
use ibis_core::{
    contract::{Attachment, Availability, Collection, Csl, ItemRef, Record, Snapshot, SnapshotObject, home::*},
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
    pub(super) zotero: Option<crate::Engine>,
    /// What the overview read, for a search to use as the picker does.
    pub(super) engine: Option<crate::Engine>,
    /// What the connected references file lists for each reference.
    pub(super) listed: BTreeMap<ItemRef, Vec<Attachment>>,
    local: Option<LocalLibrary>,
    watch: crate::service::sources::LibraryWatch,
    cache: Option<Cache>,
}
struct Cache {
    version: Option<u64>,
    objects: Vec<LibraryObject>,
    review: merge::Review,
    /// Every row, with the collections, tags and files `source` gives them.
    index: Option<SnapshotIndex>,
    source: Option<Arc<Snapshot>>,
    order: Option<(HomeLibraryQuery, Vec<usize>)>,
}

/// A PDF listed as a web address has nothing here to open.
fn is_local_pdf(file: &Attachment) -> bool {
    file.media_type == "application/pdf" && file.availability != Availability::Online
}

impl Browse {
    fn snapshot(&mut self, settings: &Path) -> Result<(rusqlite::Transaction<'_>, &mut Cache), EngineError> {
        if self.local.is_none() {
            self.local = Some(LocalLibrary::connect(&crate::settings::library_root(settings)?)?);
        }
        let library = self.local.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
        let version = self.watch.current(&crate::settings::library_root(settings)?)?;
        let read = library.db.unchecked_transaction().map_err(unavailable)?;
        if self.cache.as_ref().is_none_or(|c| c.version != version) {
            let mut objects = read_objects(&read, &library.id)?;
            let review = merge::review_objects(&read, &library.id, &objects)?;
            review.follow(&mut objects);
            self.cache = Some(Cache {
                version,
                objects,
                review,
                index: None,
                source: None,
                order: None,
            });
        }
        let cache = self.cache.as_mut().ok_or(ErrorCode::SourceUnavailable)?;
        Ok((read, cache))
    }

    /// Each key that several of the library's references claim, so that it
    /// cites none of them, with their titles.
    pub(super) fn shared_keys(&mut self, settings: &Path) -> Result<Vec<(String, Vec<String>)>, EngineError> {
        let (_read, cache) = self.snapshot(settings)?;
        let records = cache.objects.iter().filter_map(LibraryObject::as_record);
        let shared = cache.review.conflicts.iter().filter_map(|conflict| match conflict {
            merge::Conflict::Key { key, owners } => Some((key, owners)),
            _ => None,
        });
        Ok(shared
            .map(|(key, owners)| {
                let owners = records.clone().filter(|record| owners.contains(&record.id));
                (key.clone(), owners.map(|record| summary(record).0).collect())
            })
            .collect())
    }

    pub(crate) fn read(&mut self, request: HomeBrowseRequest, settings: &Path) -> Result<HomeLibraryView, EngineError> {
        let connected = self.connected.clone();
        let problem = self.problem.clone();
        let zotero = self.zotero.clone();
        let listed = self.listed.clone();
        let engine = self.engine.clone();
        let source = engine.as_ref().map(crate::Engine::snapshot).transpose()?;
        let (read, cache) = self.snapshot(settings)?;
        if cache.source.as_ref().map(Arc::as_ptr) != source.as_ref().map(Arc::as_ptr) {
            (cache.index, cache.order) = (None, None);
            cache.source = source;
        }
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
        let mut pdfs: BTreeSet<_> = listed
            .iter()
            .filter(|(_, files)| files.iter().any(is_local_pdf))
            .map(|(item, _)| item.clone())
            .collect();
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
                    if is_local_pdf(attachment) && review.resolve(&attachment.id) == Some(&attachment.id) =>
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
            &connected,
            problem.as_deref(),
        )?;
        let revisions = Revisions::new(&read, review, objects)?;
        let problem = query
            .source
            .as_ref()
            .and_then(|id| sources.iter().find(|s| &s.id == id).and_then(|s| s.problem.clone()));
        let live = |record: &Record| {
            if query.trash {
                review.trashed.contains(&record.id)
            } else {
                review.resolve(&record.id) == Some(&record.id)
            }
        };
        let matches = |record: &Record| {
            live(record)
                && query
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
        for r in records.iter().filter(|r| live(r)) {
            if let Some(year) = ibis_core::summary::issued_year(r.csl.get("issued")) {
                years.insert(year.to_string());
            }
        }
        let searching = !query.query.trim().is_empty();
        let sort = query.sort.unwrap_or(if searching {
            HomeLibrarySort::Relevance
        } else {
            HomeLibrarySort::DateAdded
        });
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
            if searching {
                if cache.index.is_none() {
                    let own: BTreeSet<_> = objects.iter().map(LibraryObject::id).collect();
                    let rows = cache.source.iter().flat_map(|source| source.objects());
                    let given = rows
                        .map(|row| &row.object)
                        .filter(|object| object.as_record().is_none() && !own.contains(object.id()));
                    cache.index = Some(SnapshotIndex::new(Arc::new(
                        Snapshot::new(objects.iter().chain(given).cloned().collect()).map_err(unavailable)?,
                    )));
                }
                let index = cache.index.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
                let rows = order.iter().map(|&i| &record(i).id).collect();
                let engine = engine.map_or_else(crate::Engine::new, Ok)?;
                let found = engine.find_rows(index, &query.query, &rows)?;
                let by_id: BTreeMap<_, _> = order.into_iter().map(|i| (&record(i).id, i)).collect();
                order = found.into_iter().filter_map(|id| by_id.get(id).copied()).collect();
            } else {
                order.sort_unstable_by_key(|&i| &record(i).id);
            }
            match sort {
                // One import gives many references the same date.
                HomeLibrarySort::DateAdded => order.sort_by_cached_key(|&i| {
                    (
                        std::cmp::Reverse(&record(i).added_at),
                        field(record(i), "title").to_lowercase(),
                    )
                }),
                HomeLibrarySort::Title => order.sort_by_cached_key(|&i| field(record(i), "title").to_lowercase()),
                HomeLibrarySort::Author => order.sort_by_cached_key(|&i| summary(record(i)).1.to_lowercase()),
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
        let within_limit = count <= SELECTION_LIMIT;
        let selection = if request.select_all == Some(true) {
            if !within_limit {
                return Err(ErrorCode::BadInput.into());
            }
            order.iter().map(|&i| pair(record(i))).collect::<Result<_, _>>()?
        } else {
            vec![]
        };
        let row = |record: &Record, full: bool| {
            let (title, author, year) = summary(record);
            let origins = links.get(&record.id.key).cloned().unwrap_or_default();
            let has_pdf = pdfs.contains(&record.id);
            Ok::<_, EngineError>(HomeLibraryRow {
                can_open: !query.trash
                    && (has_pdf || crate::picker::session::palette::Links::can_open(record, zotero.as_ref())),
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
                details: if full {
                    fields::details(
                        record,
                        words,
                        objects,
                        review,
                        &sources,
                        &origins,
                        listed.get(&record.id).map_or(&[], Vec::as_slice),
                    )
                } else {
                    vec![]
                },
                key: record.citation_key().ok().flatten().unwrap_or_default().to_owned(),
                venue: field(record, "container-title").to_owned(),
                sources: origins,
                has_pdf,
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
            can_add: !query.trash,
            can_select_all: count > 0 && within_limit,
            sort,
            query,
            rows,
            years: years.into_iter().rev().collect(),
            sources,
            selection,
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
fn summary(record: &Record) -> (String, String, String) {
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
    )
}

fn library_words(words: Words) -> HomeLibraryWords {
    let get = |id: &str| words.get(id);
    HomeLibraryWords {
        filter: get("home-local-filter"),
        add_menu: get("verify-add"),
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

mod fields;

fn stale_edit() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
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
    use ibis_sources::{inspect_import, library_file_extensions, library_id, pdf::PdfReader};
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
        // Every name Import Files offers, so a chosen text file is read. A dropped one was
        // sorted by `DropFiles`.
        let named = |name: &str| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(name));
        if named("pdf") {
            let title = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or(ErrorCode::BadInput)?;
            let stop = cancel.clone();
            let pdf = PdfReader::attachment_bytes(path, Arc::new(move || stop.is_cancelled())).map_err(unavailable)?;
            let mut fields = Csl::new();
            fields.insert("type".into(), json!(fields::DEFAULT_TYPE));
            fields.insert("title".into(), json!(text(title, 4096)?));
            selected = Some(local.add(fields, None, Some(&pdf))?.item);
        } else if library_file_extensions().any(named) {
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

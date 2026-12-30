//! Browse the active library.
use super::{Displayed, Target, Work};
use crate::abilities::{ALL, Run};
use crate::chosen::Chosen;
use crate::picker::links::Links;
use crate::settings::{LibrarySetting, Settings};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

impl Work {
    /// The start page's account of the library: read now, so its count and
    /// any problem are current. A library that cannot be read is reported,
    /// not an error, so the page still offers its ways out.
    pub(super) fn library_overview(
        &self,
        source: Option<&LibrarySetting>,
        problem: Option<EngineError>,
    ) -> HomeLibraryOverview {
        let (name, kind, path) = match source {
            None => (self.words.get("settings-welcome-library-none"), String::new(), None),
            Some(LibrarySetting::Bibtex(path)) => (
                crate::picker::library_display_name(
                    LibraryKind::File,
                    &path.file_name().unwrap_or(path.as_os_str()).to_string_lossy(),
                ),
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
            Some(LibrarySetting::SharedBib(bib)) => (bib.name(), self.words.get("settings-shared-bib"), None),
        };
        let problem = problem.map(|error| self.words.error(error));
        let references = if problem.is_none() {
            self.engine.snapshot().ok().map(|snapshot| {
                let count = crate::health::counts(&snapshot).values().sum();
                let references = self.words.counted("home-library-references", &[("count", count)]);
                match self.engine.unread_entries() {
                    0 => references,
                    unread => {
                        let unread = self.words.counted("home-library-unread", &[("count", unread)]);
                        format!("{references} · {unread}")
                    }
                }
            })
        } else {
            None
        };
        let checked = ALL
            .iter()
            .find_map(|ability| match ability.run {
                Run::LibraryReport { status, .. } => Some(status(self, source)),
                _ => None,
            })
            .unwrap_or_default();
        HomeLibraryOverview {
            destination: self.engine.add_library(),
            name,
            kind,
            path,
            references,
            checked,
            problem,
            actions: Vec::new(),
            read_again_ms: None,
            rows_changed: true,
        }
    }

    /// What can be done with the library the overview could read.
    pub(super) fn library_tools(
        &self,
        overview: &HomeLibraryOverview,
        source: Option<&LibrarySetting>,
        saved: Option<&Settings>,
    ) -> Vec<Target> {
        // With nothing chosen there is nothing to check.
        if overview.problem.is_some() || overview.kind.is_empty() {
            return Vec::new();
        }
        let mut tools = Vec::new();
        if let Some(displayed) = source.and_then(|source| Displayed::read(&self.engine, source, saved)) {
            for ability in ALL {
                if matches!(ability.run, Run::LibraryReport { .. }) {
                    tools.push(Target::LibraryReport {
                        id: ability.id,
                        displayed: Box::new(displayed.clone()),
                    });
                }
            }
        }
        // A change is written to the real file, so a link to it stays a link.
        if let Some(file) = overview.path.as_deref().map(Path::new)
            && file.is_absolute()
            && file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
            && let Ok(real) = Chosen::file(file)
        {
            let path = PathBuf::from(real);
            tools.extend(crate::abilities::window::library_buttons(self));
            tools.extend(crate::abilities::bib::menu(&path, self.engine.online_actions_enabled()));
        }
        tools
    }
}

use super::Words;
use ibis_core::{
    contract::system_actions::AiAdditionDecision,
    contract::{Attachment, Availability, Csl, ItemRef, LibraryId, LibraryKind, Record, Snapshot, home::*},
    summary::{RecordSummary, capped},
};
use serde_json::{Value, json};
use std::sync::Arc;

use ibis_core::syntax::MAX_CITATION_ITEMS as SELECTION_LIMIT;
const PAGE_ROWS: usize = 300;

/// A connection keeps one ordering of the library the overview opened. A page
/// or detail request only builds the rows it shows.
#[derive(Default)]
pub(crate) struct Browse {
    pub(crate) shown: super::Shown,
    pub(super) libraries: BTreeMap<LibraryId, Connected>,
    pub(super) problem: Option<String>,
    /// The library is still being read.
    pub(super) reading: bool,
    /// What the overview read, for a search to use as the picker does.
    pub(super) engine: Option<crate::Engine>,
    /// What Undo takes back.
    cache: Option<Cache>,
}

/// An open library, by the name people know it by.
pub(super) struct Connected {
    pub name: String,
    pub kind: LibraryKind,
    /// Where it was read from, for a library file.
    pub file: Option<PathBuf>,
}

type Order = (HomeLibraryQuery, Option<Vec<ItemRef>>, Arc<[usize]>);

struct Cache {
    revision: u64,
    snapshot: Arc<Snapshot>,
    /// References with a PDF on this computer, as far as the library says.
    pdfs: BTreeSet<ItemRef>,
    twins: BTreeSet<usize>,
    /// The rows for a question, and what its list held then.
    unread: Vec<crate::UnreadPdfs>,
    order: Option<Order>,
}

/// A PDF listed as a web address has nothing here to open.
fn is_local_pdf(file: &Attachment) -> bool {
    file.media_type == "application/pdf" && file.availability != Availability::Online
}

impl Browse {
    pub(crate) fn read(
        &mut self,
        request: HomeBrowseRequest,
        beside: Beside<'_>,
    ) -> Result<HomeLibraryView, EngineError> {
        let Self {
            shown,
            libraries,
            problem,
            reading,
            engine,
            cache,
        } = self;
        let words = Words(request.language);
        let settings = beside.settings;
        let mut query = request.query;
        text(&query.query, 4096)?;
        let (snapshot, health) = match engine {
            Some(engine) => engine.snapshot_with_health()?,
            None => (
                Arc::new(Snapshot::new(vec![]).map_err(|_| ErrorCode::Internal)?),
                crate::health::SourceHealth::of([]),
            ),
        };
        if cache
            .as_ref()
            .is_none_or(|cache| !Arc::ptr_eq(&cache.snapshot, &snapshot))
        {
            let files = snapshot.objects().iter().filter_map(|row| match &row.object {
                LibraryObject::Attachment(file) if is_local_pdf(file) => file.parent.clone(),
                _ => None,
            });
            *cache = Some(Cache {
                revision: super::offers::revision()?,
                pdfs: files.collect(),
                twins: BTreeSet::new(),
                snapshot,
                unread: vec![],
                order: None,
            });
        }
        let cache = cache.as_mut().ok_or(ErrorCode::Internal)?;
        // The same empty filter can describe entirely different libraries.
        // Bind the returned query and cached order to this reading.
        query.revision = Some(cache.revision);
        let lists::Lists {
            all: lists,
            to_review,
            verified,
            elsewhere,
        } = lists::read(beside, &cache.snapshot, words);
        let list = query
            .list
            .as_ref()
            .and_then(|id| lists.iter().find(|list| &list.row.id == id));
        // A document that left the history shows nothing rather than everything.
        let listed = query
            .list
            .as_ref()
            .map(|_| list.map_or_else(Vec::new, |list| list.items.clone()));
        let cited = list.is_some_and(|list| list.is_cited());
        let objects = cache.snapshot.objects();
        let records: Vec<&Record> = objects.iter().filter_map(|row| row.object.as_record()).collect();
        let record = |i: usize| records[i];
        let pdfs = &cache.pdfs;
        // Zotero tells which PDFs a reference has only when it is asked for one.
        let knows_pdfs = !libraries.is_empty() && libraries.values().all(|one| one.file.is_some());
        let year_of = |r: &Record| ibis_core::summary::issued_year(r.csl.get("issued"));
        let mut years: BTreeSet<String> = query.year.iter().cloned().collect();
        years.extend(records.iter().filter_map(|r| year_of(r)).map(|year| year.to_string()));
        let searching = !query.query.trim().is_empty();
        // An order that means nothing here, kept from an earlier search or list, gives way.
        let fits = |sort: &HomeLibrarySort| match sort {
            HomeLibrarySort::Relevance => searching,
            HomeLibrarySort::LastCited => cited,
            _ => true,
        };
        let sort = query.sort.filter(fits).unwrap_or(if searching {
            HomeLibrarySort::Relevance
        } else if cited {
            HomeLibrarySort::LastCited
        } else {
            HomeLibrarySort::DateAdded
        });
        let mut key = query.clone();
        key.offset = 0;
        key.selected = None;
        if cache
            .unread
            .iter()
            .any(|u| u.reason == crate::UnreadReason::StillReading)
            || cache
                .order
                .as_ref()
                .is_none_or(|(last, items, _)| last != &key || items != &listed)
        {
            let among: Option<BTreeMap<&ItemRef, usize>> = listed
                .as_ref()
                .map(|items| items.iter().enumerate().map(|(at, item)| (item, at)).collect());
            let matches = |r: &Record| {
                among.as_ref().is_none_or(|among| among.contains_key(&r.id))
                    && query.source.as_ref().is_none_or(|id| r.id.library.as_str() == id)
                    && query
                        .pdf
                        .is_none_or(|filter| pdfs.contains(&r.id) == (filter == HomeLibraryPdf::With))
                    && query
                        .year
                        .as_ref()
                        .is_none_or(|year| year_of(r).is_some_and(|found| found.to_string() == *year))
            };
            let mut order: Vec<usize> = (0..records.len()).filter(|&i| matches(record(i))).collect();
            cache.unread.clear();
            if searching && let Some(engine) = engine {
                let rows = order.iter().map(|&i| &record(i).id).collect();
                let (found, unread) = engine.find_rows(&query.query, &rows)?;
                cache.unread = unread;
                let by_id: BTreeMap<_, _> = order.into_iter().map(|i| (&record(i).id, i)).collect();
                order = found.iter().filter_map(|id| by_id.get(id).copied()).collect();
            } else {
                order.sort_unstable_by_key(|&i| &record(i).id);
            }
            // The picker's order: by family name, accents aside, and references without one last.
            let named = |text: &str| {
                let key = ibis_core::search::normalize(text);
                (key.is_empty(), key)
            };
            let title = |i: usize| named(&ibis_core::model::strip_markup(field(record(i), "title")));
            match sort {
                // One import gives many references the same date.
                HomeLibrarySort::DateAdded => {
                    order.sort_by_cached_key(|&i| (std::cmp::Reverse(&record(i).added_at), title(i)))
                }
                HomeLibrarySort::Title => order.sort_by_cached_key(|&i| title(i)),
                HomeLibrarySort::Author => order.sort_by_cached_key(|&i| {
                    let authors = RecordSummary::of(|key| record(i).csl.get(key)).authors;
                    named(
                        &authors
                            .first()
                            .map_or_else(String::new, |first| format!("{} {}", first.short, first.name)),
                    )
                }),
                HomeLibrarySort::Year => order.sort_by_cached_key(|&i| std::cmp::Reverse(year_of(record(i)))),
                HomeLibrarySort::Relevance => {}
                HomeLibrarySort::LastCited => {
                    if let Some(among) = &among {
                        order.sort_by_key(|&i| among.get(&record(i).id));
                    }
                }
            }
            drop(among);
            // Count across page boundaries, once for this filter and order.
            cache.twins.clear();
            let mut seen = std::collections::HashMap::new();
            for &i in &order {
                let r = record(i);
                let (title, author, year) = summary(r);
                // Only the beginning of either line is safe at the narrowest width.
                let venue = ibis_core::model::strip_markup(field(r, "container-title"));
                let identity = (
                    capped(&row_title(&title, words), 32),
                    capped(&format!("{author} {venue}"), 14),
                    year,
                );
                if let Some(other) = seen.insert(identity, i) {
                    cache.twins.extend([other, i]);
                }
            }
            cache.order = Some((key, listed, order.into()));
        }
        let order = &cache.order.as_ref().ok_or(ErrorCode::Internal)?.2;
        let count = order.len();
        let within_limit = count <= SELECTION_LIMIT;
        let all = request.select_all == Some(true);
        if all && !within_limit {
            return Err(ErrorCode::BadInput.into());
        }
        let zotero = engine
            .as_ref()
            .filter(|_| libraries.values().any(|one| one.kind == LibraryKind::Zotero));
        let row = |i: usize, full: bool| {
            let record = record(i);
            shown.record(record);
            let (title, author, year) = summary(record);
            let has_pdf = pdfs.contains(&record.id);
            let key = record.citation_key().ok().flatten().unwrap_or_default().to_owned();
            let home = libraries.get(&record.id.library);
            let show_key = cache.twins.contains(&i) && !key.is_empty();
            let mut parts = vec![year.clone()];
            if show_key {
                parts.push(format!("{}: {key}", words.get("local-key")));
            }
            parts.push(capped(&author, 40));
            parts.push(ibis_core::model::strip_markup(field(record, "container-title")));
            if libraries.len() > 1
                && query.source.is_none()
                && let Some(home) = home
            {
                parts.push(home.name.clone());
            }
            HomeLibraryRow {
                metadata: parts
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                can_open: has_pdf || Links::can_open(record, zotero),
                item: record.id.clone(),
                title: if full { title } else { row_title(&title, words) },
                author: if full { author } else { capped(&author, 240) },
                year,
                details: if full {
                    let mut details = fields::details(record, words, objects.iter().map(|row| &row.object));
                    details.extend(home.map(|home| RecordProperty {
                        label: words.get("local-origin"),
                        value: home.name.clone(),
                        link: None,
                    }));
                    details
                } else {
                    vec![]
                },
                key,
                show_key,
                has_pdf,
                to_review: to_review.get(&record.id).cloned(),
                can_attach: crate::abilities::window::attachment().is_some()
                    && engine
                        .as_ref()
                        .is_some_and(|engine| engine.proposal_path(&record.id.library).is_some()),
                edit: home.filter(|_| full).and_then(|home| edit(home, record, zotero, words)),
            }
        };
        let wanted: BTreeSet<_> = request
            .selection
            .unwrap_or_else(|| query.selected.take().into_iter().collect())
            .into_iter()
            .collect();
        let (positions, selection): (Vec<_>, Vec<_>) = order
            .iter()
            .enumerate()
            .take(if all || !wanted.is_empty() { count } else { 0 })
            .filter_map(|(at, &i)| {
                let id = &record(i).id;
                (all || wanted.contains(id)).then(|| (at, id.clone()))
            })
            .unzip();
        let selected = match positions.as_slice() {
            [at] => Some(row(order[*at], true)),
            _ => None,
        };
        query.selected = selected.as_ref().map(|row| row.item.clone());
        let (offset, page) = if all { (0, count) } else { (query.offset, PAGE_ROWS) };
        let rows = order.iter().skip(offset).take(page).map(|&i| row(i, false)).collect();
        // Not connected yet is no trouble to report.
        let problem = problem.clone().filter(|_| !*reading);
        let matches = if count > 0 {
            let references = words.counted("home-library-references", &[("count", count)]);
            if cache.unread.iter().any(|u| u.reason == crate::UnreadReason::PartlyRead)
                && let Some(line) = crate::unread_summary(&cache.unread, words.0)
            {
                format!("{references} · {line}")
            } else {
                references
            }
        } else if let Some(problem) = &problem {
            problem.clone()
        } else if *reading {
            // Nothing is known yet, which is not an empty library.
            let zotero = words.get("picker-native-zotero");
            let opening = words.with("picker-native-library-loading", &[("name", &zotero)]);
            format!("{opening} {}", words.get("picker-native-library-loading-hint"))
        } else if libraries.is_empty() {
            words.get("settings-welcome-library-none")
        } else if let Some(list) = list.filter(|list| list.items.is_empty()) {
            list.empty.clone()
        } else if searching
            || query.list.is_some()
            || query.source.is_some()
            || query.year.is_some()
            || query.pdf.is_some()
        {
            crate::no_matches_unread(&cache.unread, words.0).unwrap_or_else(|| words.get("home-local-no-matches"))
        } else {
            words.get("home-local-empty")
        };
        let warnings = health.entries_to_check();
        let mut selection_label = words.with(
            "home-library-selection",
            &[("selected", "%n"), ("total", &count.to_string())],
        );
        let matches = if warnings > 0 && problem.is_none() {
            let warning = crate::health::entries_to_check(request.language, warnings);
            selection_label.push_str(&format!(" · {warning}"));
            format!("{matches} · {warning}")
        } else {
            matches
        };
        let sorts: Vec<_> = [
            (searching, HomeLibrarySort::Relevance, "home-local-relevance"),
            (cited, HomeLibrarySort::LastCited, "home-local-last-cited"),
            (true, HomeLibrarySort::DateAdded, "home-local-date-added"),
            (true, HomeLibrarySort::Title, "home-local-title"),
            (true, HomeLibrarySort::Author, "home-local-author"),
            (true, HomeLibrarySort::Year, "home-local-year"),
        ]
        .into_iter()
        .filter(|(offered, ..)| *offered)
        .map(|(_, sort, title)| HomeLibrarySortRow {
            sort,
            title: words.get(title),
        })
        .collect();
        let scope = [
            list.map(|list| list.row.title.clone()),
            query.source.as_ref().and_then(|id| {
                libraries
                    .iter()
                    .find(|(key, _)| key.as_str() == id)
                    .map(|(_, home)| home.name.clone())
            }),
            query.year.clone(),
            query.pdf.map(|pdf| {
                words.get(if pdf == HomeLibraryPdf::With {
                    "home-local-with-pdf"
                } else {
                    "home-local-without-pdf"
                })
            }),
            sorts
                .iter()
                .find(|row| Some(row.sort) == query.sort)
                .map(|row| words.with("home-library-by", &[("field", &row.title)])),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        Ok(HomeLibraryView {
            scope,
            selection_label,
            can_add: problem.is_none() && engine.as_ref().is_some_and(|engine| engine.add_library().is_some()),
            knows_pdfs,
            can_select_all: count > 0 && within_limit,
            limit: (!within_limit).then(|| words.counted("home-share-limit", &[("count", SELECTION_LIMIT)])),
            sort,
            query,
            rows,
            years: years.into_iter().rev().collect(),
            sources: libraries
                .iter()
                .map(|(id, one)| HomeLibrarySource {
                    id: id.as_str().to_owned(),
                    name: one.name.clone(),
                    problem: problem.clone(),
                })
                .collect(),
            selection,
            positions,
            total: count,
            undo: adding::offered(settings, engine.as_ref(), words),
            keep_all: (list.is_some_and(lists::List::is_added_by_ai) && !verified.is_empty())
                .then_some(AiAdditionDecision::KeepAll { ids: verified }),
            note: list
                .filter(|list| list.is_added_by_ai() && elsewhere > 0)
                .map(|_| words.counted("home-ai-elsewhere", &[("count", elsewhere)])),
            sorts,
            lists: lists.into_iter().map(|list| list.row).collect(),
            selected,
            matches,
            words: library_words(words, settings, zotero.is_some()),
        })
    }
}

/// Ibis changes no reference itself: this shows it where it is kept.
fn edit(home: &Connected, record: &Record, zotero: Option<&crate::Engine>, words: Words) -> Option<HomeAction> {
    let (target, label) = match (&home.file, home.kind) {
        (Some(file), _) => (
            Target::Reveal {
                path: file.to_string_lossy().into_owned(),
            },
            "home-reveal-file",
        ),
        (None, LibraryKind::Zotero) => (
            Target::OpenLink {
                url: Links::reveal(zotero?, &record.id, &crate::Cancellation::default())?,
            },
            "palette-reveal-in-zotero",
        ),
        _ => return None,
    };
    let offer = HomeOffer { revision: 0, number: 0 };
    let help = words.with("home-edit-there", &[("library", &home.name)]);
    Some(HomeAction {
        label: words.get(label),
        help,
        ..words.action(offer, &target)
    })
}

fn field<'a>(record: &'a Record, name: &str) -> &'a str {
    record.csl.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// A title as a row of the list shows it.
pub(crate) fn row_title(title: &str, words: Words) -> String {
    if title.is_empty() {
        words.get("picker-native-untitled")
    } else {
        capped(title, 300)
    }
}

pub(crate) fn summary(record: &Record) -> (String, String, String) {
    let summary = record.summary();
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

fn library_words(words: Words, settings: &Path, zotero: bool) -> HomeLibraryWords {
    let get = |id: &str| words.get(id);
    HomeLibraryWords {
        filter: get("home-local-filter"),
        show: get("home-local-show"),
        add_menu: get("verify-add"),
        source: get("local-origin"),
        files: get("picker-row-files"),
        clear_filters: get("home-local-clear-filters"),
        select_all: get("home-local-select-all"),
        search: get("picker-search-label"),
        title: get("home-local-title"),
        year: get("home-local-year"),
        cite: get("home-local-cite"),
        all: get("home-local-all"),
        sort: get("home-local-sort"),
        with_pdf: get("home-local-with-pdf"),
        without_pdf: get("home-local-without-pdf"),
        import_files: get("home-local-import"),
        back: get("home-local-back"),
        pdf: get("home-local-pdf"),
        attach_pdf: crate::abilities::window::attachment()
            .map(|a| a.offer(words).title)
            .unwrap_or_default(),
        details: get("home-local-details"),
        check_results: get("home-check-results"),
        abilities: crate::abilities::ALL
            .iter()
            .filter(|ability| ability.takes.is_empty() && ability.reads.allows(zotero))
            .map(|ability| ability.offer(words))
            .collect(),
        on_references: crate::settings::load(settings)
            .cites()
            .map(|saved| super::ability::for_works(words, saved, zotero))
            .unwrap_or_default(),
    }
}

fn text(value: &str, limit: usize) -> Result<&str, EngineError> {
    let value = value.trim();
    if value.len() > limit || value.contains('\0') {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(value)
}

mod adding;
mod lists;
pub(crate) mod merge;
pub(crate) use lists::Beside;
pub(crate) mod fields;

pub use fields::record_form;

fn stale() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

#[cfg(test)]
mod tests;

pub(crate) mod intake;

pub(super) struct List {
    snapshot: Arc<Snapshot>,
    order: Arc<[usize]>,
}

impl Browse {
    pub(super) fn list(&self, work: &HomeWork) -> Option<List> {
        let (HomeWork::PrepareShare {
            source: HomePackSource::Shown { query },
            ..
        }
        | HomeWork::ReviewBibliography { view: Some(query), .. }
        | HomeWork::ExportReferences { view: Some(query), .. }) = work
        else {
            return None;
        };
        let cache = self.cache.as_ref()?;
        let (key, _, order) = cache.order.as_ref()?;
        let mut asked = query.clone();
        asked.offset = 0;
        asked.selected = None;
        (key == &asked).then(|| List {
            snapshot: cache.snapshot.clone(),
            order: order.clone(),
        })
    }
}

impl Work {
    pub(super) fn listed(&self) -> Result<Vec<ItemRef>, String> {
        let list = self
            .list
            .as_ref()
            .ok_or_else(|| self.words.get("home-report-changed"))?;
        if list.order.len() > SELECTION_LIMIT {
            return Err(self.words.counted("home-share-limit", &[("count", SELECTION_LIMIT)]));
        }
        let snapshot = self.engine.snapshot().map_err(|e| self.words.error(e))?;
        let records: Vec<_> = list
            .snapshot
            .objects()
            .iter()
            .filter_map(|r| r.object.as_record())
            .collect();
        list.order
            .iter()
            .map(|&i| {
                let record = records[i];
                self.locate(
                    &snapshot,
                    &record.id,
                    Some(&crate::service::verification::ConfirmedWork::read(record)),
                )
            })
            .collect()
    }
}

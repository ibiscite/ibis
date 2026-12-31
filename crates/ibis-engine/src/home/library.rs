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
            None => (self.words.get("library-none-chosen"), String::new(), None),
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
            basis: self.basis(),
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
    cache: Option<Cache>,
}

/// An open library, by the name people know it by.
pub(super) struct Connected {
    pub name: String,
    pub kind: LibraryKind,
    /// Where it was read from, for a library file.
    pub file: Option<PathBuf>,
}

type Order = (HomeLibraryQuery, Option<Arc<[ItemRef]>>, Arc<[usize]>);

#[derive(Default)]
struct Related {
    local_pdf: bool,
    children: Vec<usize>,
}

struct Cache {
    snapshot: Arc<Snapshot>,
    language: ibis_core::contract::Language,
    filters: Vec<lists::List>,
    years: Vec<String>,
    related: BTreeMap<ItemRef, Related>,
    twins: BTreeSet<usize>,
    /// Result position by snapshot index, or usize::MAX for rows outside the filter.
    positions: Vec<usize>,
    unread: Vec<crate::UnreadPdfs>,
    /// The rows for a question, and what its list held then.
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
        let year_of = |r: &Record| ibis_core::summary::issued_year(r.csl.get("issued"));
        if cache
            .as_ref()
            .is_none_or(|cache| cache.language != request.language || !Arc::ptr_eq(&cache.snapshot, &snapshot))
        {
            let mut related = BTreeMap::<ItemRef, Related>::new();
            let mut years = BTreeSet::new();
            for (i, row) in snapshot.objects().iter().enumerate() {
                let (parent, local_pdf) = match &row.object {
                    LibraryObject::Record(record) => {
                        years.extend(year_of(record));
                        continue;
                    }
                    LibraryObject::Attachment(file) => (&file.parent, is_local_pdf(file)),
                    LibraryObject::Note(note) => (&note.parent, false),
                    _ => continue,
                };
                if let Some(parent) = parent {
                    let entry = related.entry(parent.clone()).or_default();
                    entry.local_pdf |= local_pdf;
                    entry.children.push(i);
                }
            }
            *cache = Some(Cache {
                language: request.language,
                filters: lists::own(&snapshot, words),
                years: years.into_iter().rev().map(|year| year.to_string()).collect(),
                related,
                positions: vec![],
                twins: BTreeSet::new(),
                snapshot,
                unread: vec![],
                order: None,
            });
        }
        let cache = cache.as_mut().ok_or(ErrorCode::Internal)?;
        let saved = crate::settings::load(settings);
        let lists::Lists {
            all: mut lists,
            to_review,
            verified,
            elsewhere,
        } = lists::read(
            beside,
            &cache.snapshot,
            words,
            saved.cites().is_ok_and(|s| s.portable.recent_citations()),
        );
        lists.extend(lists::visible(&cache.filters, query.list.as_ref()).cloned());
        let list = query
            .list
            .as_ref()
            .and_then(|id| lists.iter().find(|list| &list.row.id == id));
        // A document that left the history shows nothing rather than everything.
        let listed = query
            .list
            .as_ref()
            .map(|_| list.map_or_else(Default::default, |list| list.items.clone()));
        let cited = list.is_some_and(|list| list.is_cited());
        let objects = cache.snapshot.objects();
        let has_pdf = |id: &ItemRef| cache.related.get(id).is_some_and(|entry| entry.local_pdf);
        // Zotero tells which PDFs a reference has only when it is asked for one.
        let knows_pdfs = !libraries.is_empty() && libraries.values().all(|one| one.file.is_some());
        let mut years = cache.years.clone();
        if let Some(year) = &query.year
            && !years.contains(year)
        {
            years.insert(0, year.clone());
        }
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
        key.revision = cache.order.as_ref().and_then(|(last, _, _)| last.revision);
        // Start a new search on a first-page read so PDF changes can be
        // picked up even when the library snapshot itself has not changed.
        if (searching && query.offset == 0)
            || cache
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
            let year = query
                .year
                .as_ref()
                .and_then(|value| value.parse::<i32>().ok().filter(|year| &year.to_string() == value));
            let matches = |r: &Record| {
                among.as_ref().is_none_or(|among| among.contains_key(&r.id))
                    && query.source.as_ref().is_none_or(|id| r.id.library.as_str() == id)
                    && query
                        .pdf
                        .is_none_or(|filter| has_pdf(&r.id) == (filter == HomeLibraryPdf::With))
                    && (query.year.is_none() || year.is_some_and(|year| year_of(r) == Some(year)))
            };
            // The snapshot is already sorted by ID. Keep its indices through every sort.
            let mut order: Vec<_> = objects
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    let record = row.object.as_record()?;
                    matches(record).then_some((i, record))
                })
                .collect();
            let unread = if searching && let Some(engine) = engine {
                let rows = order.iter().map(|(_, record)| &record.id).collect();
                let (found, unread) = engine.find_rows(&query.query, &rows)?;
                order = found
                    .iter()
                    .filter_map(|id| {
                        let i = cache.snapshot.position(id)?;
                        Some((i, objects[i].object.as_record()?))
                    })
                    .collect();
                unread
            } else {
                vec![]
            };
            // The picker's order: by family name, accents aside, and references without one last.
            let named = |text: &str| {
                let key = ibis_core::search::normalize(text);
                (key.is_empty(), key)
            };
            let title = |r: &Record| named(&ibis_core::model::strip_markup(field(r, "title")));
            match sort {
                // One import gives many references the same date.
                HomeLibrarySort::DateAdded => {
                    order.sort_by_cached_key(|&(_, r)| (std::cmp::Reverse(&r.added_at), title(r)))
                }
                HomeLibrarySort::Title => order.sort_by_cached_key(|&(_, r)| title(r)),
                HomeLibrarySort::Author => order.sort_by_cached_key(|&(_, r)| {
                    let authors = RecordSummary::of(|key| r.csl.get(key)).authors;
                    named(
                        &authors
                            .first()
                            .map_or_else(String::new, |first| format!("{} {}", first.short, first.name)),
                    )
                }),
                HomeLibrarySort::Year => order.sort_by_cached_key(|&(_, r)| std::cmp::Reverse(year_of(r))),
                HomeLibrarySort::Relevance => {}
                HomeLibrarySort::LastCited => {
                    if let Some(among) = &among {
                        order.sort_by_key(|&(_, r)| among.get(&r.id));
                    }
                }
            }
            drop(among);
            // PDF indexing and list edits can reorder rows within one snapshot.
            // Pages and whole-list actions must agree on the exact sequence.
            if cache
                .order
                .as_ref()
                .is_none_or(|(_, _, before)| before.iter().copied().ne(order.iter().map(|&(i, _)| i)))
            {
                key.revision = Some(super::offers::revision()?);
                // Count across page boundaries, once for each distinct order.
                cache.twins.clear();
                cache.positions = vec![usize::MAX; objects.len()];
                let mut seen = std::collections::HashMap::new();
                for (at, &(i, r)) in order.iter().enumerate() {
                    cache.positions[i] = at;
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
            }
            cache.unread = unread;
            cache.order = Some((key, listed, order.into_iter().map(|(i, _)| i).collect()));
        }
        let (key, _, order) = cache.order.as_ref().ok_or(ErrorCode::Internal)?;
        query.revision = key.revision;
        let count = order.len();
        let within_limit = count <= SELECTION_LIMIT;
        let all = request.select_all == Some(true);
        if all && !within_limit {
            return Err(ErrorCode::BadInput.into());
        }
        let zotero = engine
            .as_ref()
            .filter(|_| libraries.values().any(|one| one.kind == LibraryKind::Zotero));
        let row = |i: usize, full: bool| -> Result<_, ErrorCode> {
            let record = objects[i].object.as_record().ok_or(ErrorCode::Internal)?;
            shown.record(record);
            let (title, author, year) = summary(record);
            let has_pdf = has_pdf(&record.id);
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
            Ok(HomeLibraryRow {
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
                    let children = cache
                        .related
                        .get(&record.id)
                        .into_iter()
                        .flat_map(|entry| &entry.children)
                        .map(|&i| &objects[i].object);
                    let mut details = fields::details(record, words, children);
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
            })
        };
        let positions = if all {
            (0..count).collect()
        } else {
            let wanted = request
                .selection
                .unwrap_or_else(|| query.selected.take().into_iter().collect());
            let mut positions: Vec<_> = wanted
                .iter()
                .filter_map(|id| {
                    let at = cache.positions[cache.snapshot.position(id)?];
                    (at < count).then_some(at)
                })
                .collect();
            positions.sort_unstable();
            positions.dedup();
            positions
        };
        let selection = positions
            .iter()
            .map(|&at| objects[order[at]].object.id().clone())
            .collect();
        let selected = match positions.as_slice() {
            [at] => Some(row(order[*at], true)?),
            _ => None,
        };
        query.selected = selected.as_ref().map(|row| row.item.clone());
        let page = if all {
            query.offset = 0;
            count
        } else {
            PAGE_ROWS
        };
        let rows = order
            .iter()
            .skip(query.offset)
            .take(page)
            .map(|&i| row(i, false))
            .collect::<Result<_, _>>()?;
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
            words.get("home-library-choose")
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
            years,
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
            attach_pdf: crate::abilities::window::attachment()
                .map(|a| a.offer(words).title)
                .unwrap_or_default(),
            abilities: crate::abilities::ALL
                .iter()
                .filter(|ability| ability.takes.is_empty() && ability.reads.allows(zotero.is_some()))
                .map(|ability| ability.offer(words))
                .collect(),
            on_references: saved
                .cites()
                .map(|saved| super::ability::for_works(words, saved, zotero.is_some()))
                .unwrap_or_default(),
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
            // The library, not a file of the reference.
            "home-reveal-library-file",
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
        list.order
            .iter()
            .map(|&i| {
                let record = list.snapshot.objects()[i]
                    .object
                    .as_record()
                    .ok_or_else(|| self.words.get("home-report-changed"))?;
                self.locate(
                    &snapshot,
                    &record.id,
                    Some(&crate::service::verification::ConfirmedWork::read(record)),
                )
            })
            .collect()
    }
}

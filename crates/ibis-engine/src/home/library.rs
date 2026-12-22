//! Browse the active library and check its references.
//!
//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.
#[cfg(test)]
mod tests;

use super::{HomeResult, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::picker::{
    self, RowDetails,
    session::{palette::Links, peek},
};
use crate::settings::{LibrarySetting, Settings};
use ibis_core::contract::home::{HomeBrowsePage, HomeLibraryQuery, HomeLibraryRow};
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
        query: HomeLibraryQuery,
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
            None => store::load(&self.settings)
                .and_then(|library| library.snapshot())
                .map(|snapshot| (crate::health::counts(&snapshot).values().sum(), None)),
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
        mut query: HomeLibraryQuery,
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
                Some(HomeLibraryRow {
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
use crate::library::store::{self, Item, Library, unavailable};
use ibis_core::contract::home::{
    HomeLibraryPage, HomeLibraryRequest, LibraryButton, LibraryCommand, LibraryInput, LibraryRow,
};
use ibis_core::contract::{CitationKey, CitationKeySource, Csl, LibraryId, Record};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
#[serde(tag = "version")]
enum Saved {
    #[serde(rename = "1")]
    V1 { query: Filter },
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Filter {
    query: String,
    collection: String,
    trash: bool,
    sort: Sort,
    source: Option<LibraryId>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
enum Sort {
    #[default]
    Relevance,
    Title,
    Year,
}

#[derive(Default)]
pub(crate) struct Browser {
    page: Option<HomeLibraryPage>,
    filter: Filter,
    // Hold only the revisions actually shown, never trust rows from the client.
    shown: BTreeMap<String, u64>,
    selected: Vec<String>,
    source: Option<LibraryId>,
    preview: Vec<Item>,
    undo: Vec<Item>,
}

fn text(record: &Record, key: &str) -> String {
    record
        .csl
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn year(record: &Record) -> String {
    record
        .csl
        .get("issued")
        .and_then(|v| v.pointer("/date-parts/0/0"))
        .map(|y| y.as_str().map(str::to_owned).unwrap_or_else(|| y.to_string()))
        .unwrap_or_default()
}

fn byline(record: &Record) -> String {
    record
        .csl
        .get("author")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("literal").or_else(|| a.get("family")).and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(", ")
}

fn key(record: &Record) -> String {
    record.citation_key().ok().flatten().unwrap_or_default().to_owned()
}

fn row(item: &Item, selected: bool) -> LibraryRow {
    let r = &item.record;
    LibraryRow {
        id: r.id.key.clone(),
        title: ibis_core::model::strip_markup(&text(r, "title")),
        detail: [byline(r), year(r), key(r), item.collection.clone()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        selected,
    }
}

fn input(words: Words, id: &str, value: String, choices: Vec<String>) -> LibraryInput {
    LibraryInput {
        label: words.get(id),
        value,
        choices,
    }
}

fn choices(words: Words, id: &str, options: &[&str], index: usize) -> LibraryInput {
    let choices: Vec<_> = options.iter().map(|id| words.get(id)).collect();
    input(words, id, choices[index].clone(), choices)
}

fn button(words: Words, command: LibraryCommand, id: &str) -> LibraryButton {
    LibraryButton {
        label: words.get(id),
        command,
    }
}

fn assign_key(record: &mut Record, proposed: String, taken: &mut BTreeSet<String>) -> Result<(), EngineError> {
    let value = if proposed.is_empty() {
        crate::write::citation_key(&ibis_core::citable::CitableFields::new(record.csl.to_map()), |s| {
            taken.contains(&s.to_lowercase())
        })
        .ok_or(ErrorCode::BadInput)?
    } else {
        proposed
    };
    if !ibis_core::contract::usable_citation_key(&value) {
        return Err(ErrorCode::BadInput.into());
    }
    let old = key(record);
    if old != value && !old.is_empty() {
        record.aliases.push(old);
    }
    record.aliases.retain(|s| s != &value);
    taken.insert(value.to_lowercase());
    record.citation_keys = vec![CitationKey {
        value,
        source: CitationKeySource::CslJsonCitationKey,
    }];
    Ok(())
}

fn edit(
    library: &Library,
    old: Option<&Item>,
    values: &[String],
    taken: &mut BTreeSet<String>,
) -> Result<Item, EngineError> {
    let [title, author, date, cite, collection, venue] = values else {
        return Err(ErrorCode::BadInput.into());
    };
    if title.is_empty() {
        return Err(ErrorCode::BadInput.into());
    }
    let mut item = match old {
        Some(item) => item.clone(),
        None => {
            let mut csl = Csl::new();
            csl.insert("type".into(), json!("article-journal"));
            Item {
                record: Record {
                    id: library.new_id()?,
                    added_at: None,
                    csl,
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                },
                collection: String::new(),
                origin: None,
                trash: false,
                redirect: None,
                revision: 0,
            }
        }
    };
    let r = &mut item.record;
    item.collection.clone_from(collection);
    r.csl.insert("title".into(), json!(title));
    if *venue != text(r, "container-title") {
        set_text(r, "container-title", venue);
    }
    // Leave structured imported dates and names intact unless edited.
    if *author != byline(r) {
        r.csl.remove("author");
        if !author.is_empty() {
            r.csl.insert("author".into(), json!([{"literal":author}]));
        }
    }
    if *date != year(r) {
        r.csl.remove("issued");
        if !date.is_empty() {
            let number = date
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=9999).contains(n))
                .ok_or(ErrorCode::BadInput)?;
            r.csl.insert("issued".into(), json!({"date-parts":[[number]]}));
        }
    }
    assign_key(r, cite.clone(), taken)?;
    Ok(item)
}

fn set_text(record: &mut Record, name: &str, value: &str) {
    if value.is_empty() {
        record.csl.remove(name);
    } else {
        record.csl.insert(name.into(), json!(value));
    }
}

impl Browser {
    pub(crate) fn turn(
        &mut self,
        settings: &Path,
        request: HomeLibraryRequest,
    ) -> Result<HomeLibraryPage, EngineError> {
        use LibraryCommand::*;
        let words = Words(request.language);
        let mut values = request.values;
        let mut indices = Vec::new();
        let last = self.page.as_ref();
        let revision = last.map_or(0, |p| p.revision);
        if let Some(cmd) = request.command {
            let previous = last
                .filter(|p| {
                    request.revision == revision
                        && p.buttons.iter().any(|b| b.command == cmd)
                        && values.len() == p.fields.len()
                })
                .ok_or(ErrorCode::BadInput)?;
            for (value, field) in values.iter_mut().zip(&previous.fields) {
                if value.len() > 4096 {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                indices.push(if field.choices.is_empty() {
                    *value = value.trim().to_owned();
                    0
                } else {
                    field
                        .choices
                        .iter()
                        .position(|s| s == value)
                        .ok_or(ErrorCode::BadInput)?
                });
            }
            if previous.buttons.iter().any(|b| b.command == Search) {
                let ids: BTreeSet<_> = request.selected.iter().collect();
                self.selected = previous
                    .rows
                    .iter()
                    .filter(|r| ids.contains(&r.id))
                    .map(|r| r.id.clone())
                    .collect();
                if ids.len() != self.selected.len() {
                    return Err(ErrorCode::BadInput.into());
                }
            }
        } else {
            self.selected = request.selected;
            self.preview.clear();
        }
        let mut db = store::open(settings)?;
        let mut library = store::read(&db)?;
        let loaded = crate::settings::load(settings);
        let defaults = crate::settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let file = match &saved.portable.library {
            Some(LibrarySetting::Bibtex(file)) => Some(file.as_path()),
            _ => None,
        };
        let source = file.filter(|p| p.is_file()).map(ibis_sources::library_id);
        let mut page = HomeLibraryPage {
            revision: revision + 1,
            heading: words.get("local-library"),
            fields: vec![],
            buttons: vec![],
            rows: vec![],
            message: None,
            copy: None,
        };
        let retry = |id: &str, selected: &[String]| {
            let mut page = last.ok_or(ErrorCode::BadInput)?.clone();
            page.copy = None;
            page.message = Some(words.get(id));
            for (f, v) in page.fields.iter_mut().zip(&values) {
                f.value.clone_from(v);
            }
            page.revision += 1;
            for r in &mut page.rows {
                r.selected = selected.contains(&r.id);
            }
            Ok::<_, EngineError>(page)
        };
        let selected: Vec<_> = self
            .selected
            .iter()
            .filter_map(|id| {
                library
                    .items
                    .get(id)
                    .filter(|item| self.shown.get(id) == Some(&item.revision))
            })
            .collect();
        let mut changes = Vec::new();
        let taken = || {
            library
                .items
                .values()
                .flat_map(|i| i.record.citation_keys.iter().map(|k| &k.value).chain(&i.record.aliases))
                .map(|s| s.to_lowercase())
                .collect::<BTreeSet<_>>()
        };
        let mut browse = true;
        let mut reject = None;
        match request.command {
            None | Some(Cancel) => {}
            Some(Search | SaveSearch) => {
                self.filter = Filter {
                    query: values[0].clone(),
                    collection: values[1].clone(),
                    trash: indices[2] == 1,
                    sort: match indices[3] {
                        1 => Sort::Title,
                        2 => Sort::Year,
                        _ => Sort::Relevance,
                    },
                    source: if indices.get(4) == Some(&1) {
                        self.source.clone()
                    } else {
                        None
                    },
                };
                if request.command == Some(SaveSearch) {
                    browse = false;
                    page.fields.push(input(words, "local-name", String::new(), vec![]));
                    page.buttons.push(button(words, Save, "local-save-search"));
                }
            }
            Some(OpenSearch) => {
                let data: String = db
                    .query_row(
                        "SELECT data FROM searches WHERE name=?1",
                        [values.last().ok_or(ErrorCode::BadInput)?],
                        |r| r.get(0),
                    )
                    .map_err(unavailable)?;
                let Saved::V1 { query } =
                    serde_json::from_str(&data).map_err(|_| EngineError::from(ErrorCode::NewerFormat))?;
                self.filter = query;
            }
            Some(Save) if values.len() == 1 => {
                if values[0].is_empty() {
                    reject = Some("local-required");
                } else {
                    let data = serde_json::to_string(&Saved::V1 {
                        query: self.filter.clone(),
                    })
                    .map_err(unavailable)?;
                    if db
                        .execute("INSERT OR IGNORE INTO searches VALUES(?1,?2)", [&values[0], &data])
                        .map_err(unavailable)?
                        == 0
                    {
                        reject = Some("local-duplicate-search");
                    }
                }
            }
            Some(Undo) => changes = self.undo.clone(),
            Some(Apply) => changes = self.preview.clone(),
            Some(Import) => {
                if source.is_none() || source != self.source {
                    reject = Some("local-disconnected");
                } else {
                    let loaded = ibis_sources::load_file(file.ok_or(ErrorCode::BadInput)?).map_err(unavailable)?;
                    let mut taken = taken();
                    let known: BTreeSet<_> = library.items.values().filter_map(|i| i.origin.as_ref()).collect();
                    for object in loaded.snapshot.objects() {
                        let Some(original) = object.object.as_record() else {
                            continue;
                        };
                        if known.contains(&original.id) {
                            continue;
                        }
                        let mut record = original.clone();
                        record.id = library.new_id()?;
                        record.aliases.clear();
                        let mut proposed = key(&record);
                        if taken.contains(&proposed.to_lowercase()) {
                            proposed.clear();
                        }
                        assign_key(&mut record, proposed, &mut taken)?;
                        changes.push(Item {
                            record,
                            origin: Some(original.id.clone()),
                            collection: String::new(),
                            trash: false,
                            redirect: None,
                            revision: 0,
                        });
                    }
                    if changes.is_empty() {
                        reject = Some("local-no-change");
                    }
                }
            }
            Some(cmd) if cmd != New && selected.len() != self.selected.len() => reject = Some("local-stale"),
            Some(Edit) if selected.len() != 1 => reject = Some("local-one"),
            Some(New | Edit) => {
                browse = false;
                let old = if request.command == Some(New) {
                    self.selected.clear();
                    None
                } else {
                    selected.first().copied()
                };
                let mut fields = old
                    .map(|i| {
                        let r = &i.record;
                        [
                            text(r, "title"),
                            byline(r),
                            year(r),
                            key(r),
                            i.collection.clone(),
                            text(r, "container-title"),
                        ]
                    })
                    .unwrap_or_default();
                if old.is_none() {
                    fields[4].clone_from(&self.filter.collection);
                }
                page.fields = [
                    "local-title",
                    "local-author",
                    "local-year",
                    "local-key",
                    "local-collection",
                    "local-venue",
                ]
                .into_iter()
                .zip(fields)
                .map(|(id, value)| input(words, id, value, vec![]))
                .collect();
                page.buttons.push(button(words, Save, "local-save"));
            }
            Some(Save) => match edit(&library, selected.first().copied(), &values, &mut taken()) {
                Ok(item) => changes.push(item),
                Err(_) => reject = Some("local-invalid"),
            },
            Some(_) if selected.is_empty() => reject = Some("local-select"),
            Some(Trash | Restore) => {
                for item in &selected {
                    let mut item = (*item).clone();
                    item.trash = request.command == Some(Trash);
                    changes.push(item);
                }
            }
            Some(CopyCitation) => {
                let work = super::Work::local(
                    settings,
                    words,
                    crate::Engine::from_snapshot(library.snapshot()?.into()),
                );
                match work.copy(selected.iter().map(|i| i.record.id.clone()).collect(), None, saved) {
                    Ok(HomeResult::Copied { text, message, .. }) => {
                        page.copy = Some(text);
                        page.message = Some(message);
                    }
                    Err(message) => page.message = Some(message),
                    _ => return Err(ErrorCode::Internal.into()),
                }
            }
            Some(Merge) if selected.len() != 2 => reject = Some("local-pair"),
            Some(Merge) => {
                browse = false;
                let labels: Vec<_> = selected
                    .iter()
                    .map(|i| format!("{} · {}", key(&i.record), text(&i.record, "title")))
                    .collect();
                page.fields.push(input(words, "local-keep", labels[0].clone(), labels));
                page.message = Some(words.get("local-review-merge"));
                page.buttons.push(button(words, Preview, "local-preview"));
            }
            Some(Batch) => {
                browse = false;
                page.fields
                    .push(choices(words, "local-field", &["local-collection", "local-venue"], 0));
                page.fields.push(input(words, "local-value", String::new(), vec![]));
                page.buttons.push(button(words, Preview, "local-preview"));
            }
            Some(Preview) => {
                self.preview.clear();
                if values.len() == 1 {
                    let mut keep = selected[indices[0]].clone();
                    let mut retire = selected[1 - indices[0]].clone();
                    retire.redirect = Some(keep.record.id.key.clone());
                    keep.record.aliases.push(key(&retire.record));
                    keep.record.aliases.extend(retire.record.aliases.clone());
                    page.message = Some(words.with(
                        "local-before-after",
                        &[("before", &key(&retire.record)), ("after", &key(&keep.record))],
                    ));
                    self.preview = vec![keep, retire];
                } else {
                    for item in selected.iter().copied() {
                        let mut next = item.clone();
                        let before = if indices[0] == 0 {
                            std::mem::replace(&mut next.collection, values[1].clone())
                        } else {
                            let old = text(&next.record, "container-title");
                            set_text(&mut next.record, "container-title", &values[1]);
                            old
                        };
                        if before == values[1] {
                            continue;
                        }
                        let blank = words.get("local-blank");
                        let display = |s: &String| if s.is_empty() { blank.clone() } else { s.clone() };
                        let change = words.with(
                            "local-before-after",
                            &[("before", &display(&before)), ("after", &display(&values[1]))],
                        );
                        page.message.get_or_insert_default().push_str(&format!(
                            "{} · {}\n",
                            text(&item.record, "title"),
                            change
                        ));
                        self.preview.push(next);
                    }
                }
                if self.preview.is_empty() {
                    reject = Some("local-no-change");
                } else {
                    browse = false;
                    page.buttons.push(button(words, Apply, "picker-apply"));
                }
            }
        }
        if !changes.is_empty() {
            match store::commit(&mut db, &mut changes) {
                Ok(()) => {
                    if request.command == Some(Apply) && changes.iter().all(|i| i.redirect.is_none()) {
                        self.undo = changes
                            .iter()
                            .map(|i| {
                                let mut old = library.items[&i.record.id.key].clone();
                                old.revision = i.revision;
                                old
                            })
                            .collect();
                    } else if request.command == Some(Undo) {
                        self.undo.clear();
                    }
                    if request.command == Some(Save) {
                        self.selected = vec![changes[0].record.id.key.clone()];
                    }
                    library = store::read(&db)?;
                }
                Err(error) if error.reason == Some(ErrorReason::AmbiguousKey) => reject = Some("local-key-conflict"),
                Err(error) if error.code == ErrorCode::BadInput => reject = Some("local-stale"),
                Err(error) => return Err(error),
            }
        }
        if let Some(id) = reject {
            page = retry(id, &self.selected)?;
        } else if browse {
            self.preview.clear();
            self.browse(&mut page, &library, &db, source, words)?;
        } else {
            page.buttons.push(button(words, Cancel, "home-cancel"));
        }
        self.page = Some(page.clone());
        Ok(page)
    }

    fn browse(
        &mut self,
        page: &mut HomeLibraryPage,
        library: &Library,
        db: &rusqlite::Connection,
        source: Option<LibraryId>,
        words: Words,
    ) -> Result<(), EngineError> {
        use LibraryCommand::*;
        let f = &self.filter;
        let unavailable_source = f.source.is_some() && f.source != source;
        self.source = f.source.clone().or(source.clone());
        page.fields = vec![
            input(words, "local-query", f.query.clone(), vec![]),
            input(words, "local-collection", f.collection.clone(), vec![]),
            choices(
                words,
                "local-view",
                &["local-active", "local-trash"],
                usize::from(f.trash),
            ),
            choices(
                words,
                "local-sort",
                &["local-relevance", "local-title", "local-year"],
                f.sort as usize,
            ),
        ];
        if self.source.is_some() {
            page.fields.push(choices(
                words,
                "local-origin",
                &["local-any", "local-source-file"],
                usize::from(f.source.is_some()),
            ));
        }
        let mut buttons = vec![
            (Search, "local-search"),
            (New, "local-new"),
            (SaveSearch, "local-save-as"),
        ];
        let names = db
            .prepare("SELECT name FROM searches ORDER BY name")
            .map_err(unavailable)?
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(unavailable)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(unavailable)?;
        if let Some(first) = names.first() {
            page.fields.push(input(words, "local-saved", first.clone(), names));
            buttons.push((OpenSearch, "local-open-search"));
        }
        if source.is_some() && !unavailable_source {
            buttons.push((Import, "local-import"));
        }
        if !self.undo.is_empty() {
            buttons.push((Undo, "picker-undo"));
        }
        self.shown.clear();
        if unavailable_source {
            page.message = Some(words.get("local-disconnected"));
        } else {
            let mut hits: Vec<_> = library
                .items
                .values()
                .filter(|i| {
                    i.redirect.is_none()
                        && i.trash == f.trash
                        && (f.collection.is_empty() || i.collection == f.collection)
                        && f.source
                            .as_ref()
                            .is_none_or(|s| i.origin.as_ref().is_some_and(|o| &o.library == s))
                })
                .collect();
            if !f.query.is_empty() {
                let objects = hits.iter().map(|i| LibraryObject::Record(i.record.clone())).collect();
                let snapshot = ibis_core::contract::Snapshot::new(objects).map_err(unavailable)?;
                let index = ibis_core::search::SnapshotIndex::new(snapshot.into());
                hits = index
                    .search(&f.query, hits.len(), None, &|| false)
                    .ok_or(ErrorCode::BadInput)?
                    .into_iter()
                    .filter(|h| !h.partial)
                    .map(|h| &library.items[&h.item.object.id().key])
                    .collect();
            }
            match f.sort {
                Sort::Title => hits.sort_by_cached_key(|i| text(&i.record, "title").to_lowercase()),
                Sort::Year => hits.sort_by_cached_key(|i| std::cmp::Reverse(year(&i.record))),
                Sort::Relevance => {}
            }
            if hits.len() > 200 {
                page.message.get_or_insert_with(|| words.get("local-more"));
                hits.truncate(200);
            }
            for item in hits {
                let id = &item.record.id.key;
                self.shown.insert(id.clone(), item.revision);
                page.rows.push(row(item, self.selected.contains(id)));
            }
            if !page.rows.is_empty() {
                if f.trash {
                    buttons.push((Restore, "local-restore"));
                } else {
                    buttons.extend([
                        (Edit, "local-edit"),
                        (CopyCitation, "local-copy"),
                        (Batch, "local-batch"),
                        (Merge, "local-merge"),
                        (Trash, "local-move-trash"),
                    ]);
                }
            }
        }
        page.buttons = buttons.into_iter().map(|(cmd, id)| button(words, cmd, id)).collect();
        Ok(())
    }
}

//! Projections for the native picker. The shell measures and presents them.
use crate::catalogue::{self, Audience};
use crate::citations::{SessionError, SessionId};
use crate::{Cancellation, Engine, health, outputs, recents, settings};
use ibis_core::contract::picker::*;
use ibis_core::contract::settings as settings_contract;
use ibis_core::contract::*;
use ibis_core::destination::{AppId, Decision, PastePermission, System, Target, decide};
use ibis_core::model::strip_markup;
use ibis_core::summary::{Author, full_date_text, website_host};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod actions;
pub mod connection;
mod draft;
mod format_scope;
mod practice;
mod screen_text;
mod session;
mod words;
pub use draft::{Drafts, KEPT_FOR as DRAFT_KEPT_FOR, PickerDraft, PickerResume};
pub use format_scope::{change_format, read_format, scope_is_current};
pub use practice::PickerPractice;
pub use session::{NoticeMemory, PickerSession};
pub use words::shell_words;

fn native_destination(id: &str) -> AppId {
    AppId {
        system: crate::SYSTEM,
        id: id.to_owned(),
    }
}

/// Read policy before the shell takes focus. Only the app identifier
/// and a digest of the verified program location travel to the daemon.
pub fn capture_policy(request: &PickerCapturePolicyRequest, settings: &Path) -> Result<PasteChoice, EngineError> {
    if request.app.is_empty() || request.app.chars().any(char::is_control) {
        return Err(ErrorCode::BadInput.into());
    }
    let app = native_destination(&request.app);
    crate::grants::paste_choice(settings, &app, request.identity.as_deref())
        .ok_or_else(|| ErrorCode::SourceUnavailable.into())
}

/// The library an opening reads: the file it names, else the saved one.
pub fn open_library_setting(
    request: &PickerOpenRequest,
    path: &Path,
) -> Result<Option<settings::LibrarySetting>, EngineError> {
    let library = request
        .file
        .as_ref()
        .map(|file| settings::LibrarySetting::Bibtex(PathBuf::from(file)))
        .or_else(|| settings::load(path).cites().ok()?.portable.library.clone());
    if matches!(&library, Some(settings::LibrarySetting::Bibtex(file)) if !file.is_absolute()) {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(library)
}

/// The app an opening delivers to.
pub fn open_destination(request: &PickerOpenRequest) -> Option<AppId> {
    request
        .app
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(native_destination)
}

/// The website an opening delivers to, when its app is a browser.
pub fn open_site(request: &PickerOpenRequest) -> Option<AppId> {
    let shown = request.site.as_deref()?;
    open_destination(request)
        .as_ref()
        .filter(|app| ibis_core::destination::is_browser(app))?;
    ibis_core::destination::site(shown).filter(|site| site.id == shown)
}

/// Load the same source for a picker opening or a proposed settings choice.
pub fn open_library(
    engine: &Engine,
    source: &settings::LibrarySetting,
    reload: bool,
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    use settings::LibrarySetting;
    match source {
        LibrarySetting::Bibtex(path) => engine.open_file_id(path, cancel).map(|_| ()),
        LibrarySetting::Zotero(libraries) => engine
            .prepare_zotero_reload(reload, Some(libraries.libraries()), None, cancel)
            .and_then(|prepared| engine.accept_zotero_reload(prepared)),
    }
}

pub fn open_result(
    path: &Path,
    app: Option<&AppId>,
    site: Option<&AppId>,
    source: Option<&settings::LibrarySetting>,
    error: Option<EngineError>,
    language: Language,
    session: impl FnOnce(&PickerFormatScope, PickerOpening) -> PickerState,
) -> PickerOpenResult {
    use settings::LibrarySetting;
    let loaded = settings::load(path);
    let defaults = settings::Settings::default();
    let settings = loaded.cites().unwrap_or(&defaults);
    let library = source.map(|source| {
        let (name, kind, file) = match source {
            LibrarySetting::Bibtex(file) => (
                file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                LibraryKind::File,
                Some(file.to_string_lossy().into_owned()),
            ),
            LibrarySetting::Zotero(_) => (word(language, "picker-native-zotero", &[]), LibraryKind::Zotero, None),
        };
        let condition = match (source, &error) {
            (_, None) => PickerLibraryCondition::Ready,
            // The reader already knows the file is gone; never probe a mount that may stall.
            (LibrarySetting::Bibtex(_), Some(error)) if error.reason == Some(ErrorReason::MissingFile) => {
                PickerLibraryCondition::Missing
            }
            (_, Some(_)) => PickerLibraryCondition::Unreadable,
        };
        PickerLibrary {
            name,
            kind,
            condition,
            file,
        }
    });
    let problem = library.as_ref().and_then(|library| {
        let (cause, message, fix) = match library.condition {
            PickerLibraryCondition::Ready => return None,
            PickerLibraryCondition::Missing => (
                PickerProblemKind::LibraryMissing,
                "picker-native-library-missing",
                PickerFix::LocateLibrary,
            ),
            // Zotero runs without sharing: the fix is in Zotero itself.
            PickerLibraryCondition::Unreadable
                if error.is_some_and(|error| error.reason == Some(ErrorReason::ZoteroSharingOff)) =>
            {
                (
                    PickerProblemKind::LibraryUnreadable,
                    "picker-native-library-unreadable",
                    PickerFix::OpenZotero,
                )
            }
            PickerLibraryCondition::Unreadable => (
                PickerProblemKind::LibraryUnreadable,
                "picker-native-library-unreadable",
                PickerFix::ChooseLibrary,
            ),
        };
        Some(problem_status(
            language,
            cause,
            message,
            Some(("name", &library.name)),
            Some(fix),
            None,
        ))
    });
    let problem_detail = error.zip(source).and_then(|(error, source)| {
        if library.as_ref()?.condition != PickerLibraryCondition::Unreadable {
            return None;
        }
        // Zotero runs without sharing: name the one setting that lets Ibis read it.
        if matches!(source, LibrarySetting::Zotero(_)) && error.reason == Some(ErrorReason::ZoteroSharingOff) {
            return Some(word(language, "picker-native-zotero-sharing-off", &[]));
        }
        let load = match source {
            LibrarySetting::Bibtex(_) => crate::library::LoadError::File(error),
            LibrarySetting::Zotero(_) => crate::library::LoadError::Zotero(error),
        };
        let reason = word(language, load.message_id(), &[]);
        let mut chars = reason.chars();
        let first = chars.next()?;
        let sentence = format!("{}{}", first.to_uppercase(), chars.as_str());
        Some(word(
            language,
            "picker-native-library-unreadable-detail",
            &[("reason", sentence.trim_end_matches('.'))],
        ))
    });
    let format_scope = format_scope::for_destination(settings, app, site);
    let state = session(
        &format_scope,
        PickerOpening {
            library: library.clone(),
            problem: problem.clone(),
            problem_detail,
            target_app: app.map(|app| app.id.clone()),
        },
    );
    let status = problem.into_iter().collect();
    PickerOpenResult {
        libraries: library.into_iter().collect(),
        status,
        format_scope,
        state,
        formats: picker_formats(language),
        forms: CitationForm::ALL
            .into_iter()
            .map(|form| PickerForm {
                form,
                name: match form {
                    CitationForm::Narrative => word(language, "picker-native-form-narrative", &[]),
                    _ => word(language, &catalogue::id("form", form), &[]),
                },
            })
            .collect(),
        locators: LocatorTerm::ALL
            .into_iter()
            .map(|term| PickerLocator {
                term,
                name: word(language, &catalogue::id("locator", term), &[]),
                short_name: word(language, &catalogue::id("locator-short", term), &[]),
            })
            .collect(),
        paste_enabled: loaded.cites().is_ok_and(|saved| saved.portable.paste()),
        copy_confirmation: word(language, words::COPIED, &[]).replace(
            "⌘V",
            &word(language, "general-paste-key", &[("platform", std::env::consts::OS)]),
        ),
        library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
        appearance: settings.portable.appearance(),
        density: settings.portable.density(),
        text_size: settings.portable.text_size(),
    }
}

fn picker_formats(language: Language) -> Vec<PickerFormat> {
    let mut formats: Vec<_> = outputs::outputs().iter().filter(|entry| !entry.zotero_items).collect();
    let group = |entry: &outputs::OutputInfo| {
        if entry.exports_records {
            (2, "picker-share-formats")
        } else if matches!(entry.output, OutputSpec::Csl { .. }) {
            (1, "picker-formatted-styles")
        } else {
            (0, "picker-key-formats")
        }
    };
    formats.sort_by_key(|entry| group(entry).0);
    formats
        .into_iter()
        .map(|entry| PickerFormat {
            id: entry.id.clone(),
            name: output_name(entry, language),
            forms: entry.forms.clone(),
            group: word(language, group(entry).1, &[]),
            once_only: entry.exports_records,
        })
        .collect()
}

fn word(language: Language, id: &str, args: &[(&str, &str)]) -> String {
    if id.starts_with("error-") {
        debug_assert!(false, "native picker words must use a domain message: {id}");
        return word(language, "picker-native-request-failed", &[]);
    }
    catalogue::text_in(language, id, None, args).unwrap_or_else(|| id.to_owned())
}

fn output_name(output: &outputs::OutputInfo, language: Language) -> String {
    let id = output
        .id
        .strip_prefix("china-national-standard-gb-t-7714-2025-")
        .map_or_else(
            || format!("output-name-{}", output.id),
            |edition| format!("output-name-gb-{edition}"),
        );
    catalogue::text_in(language, &id, None, &[]).unwrap_or_else(|| output.name.clone())
}

// Contract diagnostics can carry an ErrorCode fallback for automation. Native
// display text is only taken from a domain message, with a picker-specific fallback.
fn native_message(language: Language, message: &Message) -> Option<String> {
    (!message.id.starts_with("error-")).then(|| catalogue::message_in(language, message, Audience::App))
}

#[derive(Clone)]
pub(crate) struct PickerSearchResult {
    pub sections: Vec<PickerSection>,
    /// The count of all matches. Absent for an empty search.
    pub count_label: Option<String>,
    pub status: Vec<PickerStatus>,
    pub segments: Vec<PickerSegment>,
    pub hint: Option<String>,
}

/// Facts captured when opening a library. The session keeps them for later replies.
#[derive(Default)]
pub struct PickerOpening {
    pub library: Option<PickerLibrary>,
    pub problem: Option<PickerStatus>,
    pub problem_detail: Option<String>,
    pub target_app: Option<String>,
}

/// What settings choose for the picker, read at each opening and after each
/// settings change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerChoices {
    /// Each command's keys; a command missing here has its default keys.
    pub keys: std::collections::BTreeMap<PickerActionId, Vec<String>>,
    pub text_size: settings_contract::TextSize,
    pub details: RowDetails,
}

/// Which details a result row shows beside its title. Rows keep every
/// fact for Peek, search and screen readers; only the shown lines change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowDetails {
    pub authors: bool,
    pub year: bool,
    pub venue: bool,
}

impl Default for RowDetails {
    fn default() -> Self {
        Self {
            authors: settings::DEFAULTS.row_authors,
            year: settings::DEFAULTS.row_year,
            venue: settings::DEFAULTS.row_venue,
        }
    }
}

impl PickerOpening {
    pub fn ready(&self) -> bool {
        self.library
            .as_ref()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Ready)
    }
}

fn problem_status(
    language: Language,
    cause: PickerProblemKind,
    message: &str,
    subject: Option<(&str, &str)>,
    fix: Option<PickerFix>,
    item: Option<ItemRef>,
) -> PickerStatus {
    let args = subject.as_slice();
    PickerStatus {
        kind: cause.kind(),
        cause,
        subject: subject.map(|(_, value)| value.to_owned()),
        text: word(language, message, args),
        fix,
        item,
    }
}

/// One reference as typed: the search, and the prefix and locator read around it.
#[derive(Clone)]
pub(crate) struct PickerSegment {
    pub complete: bool,
    pub locator: Option<Locator>,
    pub prefix: Option<String>,
    /// The unambiguous best match: every word matched as typed, with no typo,
    /// ranked strictly ahead of the next. A finished segment cites only this.
    pub row: Option<PickerRow>,
    /// A pasted list of keys cites every reference it names, in its order.
    pub list: Option<Vec<PickerRow>>,
    /// Something typed that names no reference: the citation waits for a choice.
    pub unresolved: bool,
}

fn kind(item_type: &str) -> PickerRowKind {
    use PickerRowKind::*;
    match item_type {
        "article" | "article-journal" | "article-magazine" | "article-newspaper" => Article,
        "book" => Book,
        "chapter" | "entry" | "entry-dictionary" | "entry-encyclopedia" => Chapter,
        "thesis" => Thesis,
        "webpage" => Web,
        "report" | "standard" => Report,
        _ => Other,
    }
}

/// How many shortened first-author names a row offers, and how long each may be.
const SHORT_NAME_CUTS: usize = 6;
const SHORT_NAME_BYTES: usize = 160;

fn bylines(
    authors: &[Author],
    date: Option<&str>,
    venue: Option<&str>,
    site: Option<&str>,
    language: Language,
) -> (String, Vec<String>) {
    let join = |authors: &str, date, venue| {
        [(!authors.is_empty()).then_some(authors), date, venue]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    };
    if let Some(site) = site {
        let full = join(site, date, venue);
        let best = join(site, None, venue);
        let choices = if best == site {
            vec![best]
        } else {
            vec![best, site.to_owned()]
        };
        return (full, choices);
    }
    let names = authors
        .iter()
        .map(|author| author.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let full = join(&names, date, venue);
    let first = authors.first();
    let and_others = first.map_or_else(String::new, |author| {
        word(language, "picker-native-author-others", &[("author", &author.short)])
    });
    let main = if authors.len() > 2 { &and_others } else { &names };
    let short = if authors.len() > 2 {
        and_others.clone()
    } else {
        authors
            .iter()
            .map(|author| author.short.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut choices = vec![
        join(main, None, venue),
        join(&short, None, venue),
        join(main, None, None),
        join(&short, None, None),
    ];
    if authors.len() > 1 {
        choices.push(join(&and_others, None, None));
    }
    if let Some(author) = first {
        choices.push(join(&author.short, None, None));
        // Cut a long name at its last few spaces that still fit a row, so a
        // name of many words never yields a line per word.
        let cuts: Vec<_> = author
            .short
            .char_indices()
            .take_while(|(end, _)| *end <= SHORT_NAME_BYTES)
            .filter(|(_, c)| c.is_whitespace())
            .map(|(end, _)| end)
            .collect();
        for end in cuts.into_iter().rev().take(SHORT_NAME_CUTS) {
            choices.push(join(&format!("{}…", author.short[..end].trim_end()), None, None));
        }
    }
    let mut seen = HashSet::new();
    choices.retain(|choice| !choice.is_empty() && seen.insert(choice.clone()));
    (full, choices)
}

fn csl_text(csl: &Csl, field: &str) -> Option<String> {
    csl.get(field)
        .and_then(serde_json::Value::as_str)
        .map(strip_markup)
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn journal_details(csl: &Csl, journal: Option<&str>) -> Option<String> {
    let number = |field| match csl.get(field) {
        Some(serde_json::Value::Number(value)) => Some(value.to_string()),
        _ => csl_text(csl, field),
    };
    let volume_issue = match (number("volume"), number("issue")) {
        (Some(volume), Some(issue)) => Some(format!("{volume}({issue})")),
        (None, Some(issue)) => Some(format!("({issue})")),
        (volume, None) => volume,
    };
    match (journal, volume_issue) {
        (Some(journal), Some(details)) => Some(format!("{journal} {details}")),
        (Some(journal), None) => Some(journal.to_owned()),
        (None, details) => details,
    }
}

fn row(item: &SnapshotObject, language: Language, details: RowDetails) -> Option<PickerRow> {
    let LibraryObject::Record(record) = &item.object else {
        return None;
    };
    let mut summary = record.full_summary();
    for author in summary.authors.iter_mut().filter(|author| author.others) {
        let label = word(language, "row-et-al", &[]);
        author.name = label.clone();
        author.short = label;
    }
    let item_type = summary.item_type.as_deref().unwrap_or_default();
    let csl = &record.csl;
    let journal = match item_type {
        "article-journal" | "webpage" => csl_text(csl, "container-title"),
        _ => summary.container,
    };
    let detail = match item_type {
        "article-journal" => journal_details(csl, journal.as_deref()),
        "webpage" => csl
            .get("URL")
            .and_then(serde_json::Value::as_str)
            .and_then(website_host),
        _ => None,
    };
    let (venue, site) = if item_type == "webpage" {
        let host = detail
            .as_deref()
            .filter(|host| !journal.as_deref().is_some_and(|site| site.eq_ignore_ascii_case(host)));
        (host, journal.as_deref())
    } else {
        (detail.as_deref().or(journal.as_deref()), None)
    };
    let date_text = if item_type == "webpage" {
        full_date_text(csl.get("issued")).or_else(|| {
            full_date_text(csl.get("accessed"))
                .map(|date| word(language, "picker-native-read-date", &[("date", &date)]))
        })
    } else {
        summary.year.clone()
    }
    .filter(|_| details.year);
    // A web page's site stands where a venue would, so the venue switch hides both.
    let (venue, site) = if details.venue { (venue, site) } else { (None, None) };
    let authors = if details.authors {
        summary.authors.as_slice()
    } else {
        &[]
    };
    let (full_byline, bylines) = bylines(authors, date_text.as_deref(), venue, site, language);
    let kind_label = if item_type == "article-journal" {
        word(language, "picker-native-journal-article", &[])
    } else {
        let short = word(language, "row-item-type", &[("type", item_type)]);
        if short.is_empty() {
            word(language, "picker-native-other-reference", &[])
        } else {
            short
        }
    };
    let citation_key = record
        .citation_key()
        .ok()
        .flatten()
        .map(str::to_owned)
        // A CSL-JSON record's own id, without the snapshot's prefix.
        .or_else(|| {
            Some(
                record
                    .id
                    .key
                    .strip_prefix("record:")
                    .unwrap_or(&record.id.key)
                    .to_owned(),
            )
        });
    let title = summary
        .title
        .filter(|title| !title.trim().is_empty())
        .or_else(|| citation_key.clone().filter(|key| !key.is_empty()))
        .unwrap_or_else(|| word(language, "picker-native-untitled", &[]));
    Some(PickerRow {
        id: record.id.clone(),
        cite: item.fingerprints.cite.clone(),
        title,
        first_author: summary.authors.first().map(|author| author.short.clone()),
        author_count: summary.authors.len(),
        authors: summary.authors.into_iter().map(|author| author.name).collect(),
        year: summary.year,
        date_text,
        journal,
        kind: kind(item_type),
        kind_label,
        item_type: summary.item_type,
        citation_key,
        full_byline,
        bylines,
        match_reasons: Vec::new(),
    })
}

fn search_row(hit: &crate::service::SearchHit, language: Language, details: RowDetails) -> Option<PickerRow> {
    use ibis_core::search::MatchField::*;

    let mut row = row(&hit.item, language, details)?;
    if hit.partial {
        row.match_reasons.push(word(language, "picker-closest-match", &[]));
    } else if hit.typo {
        row.match_reasons.push(word(language, "picker-spelling-match", &[]));
    }
    let visible = hit
        .matched
        .iter()
        .any(|field| matches!(field, Citekey | Title | Author | Year));
    if !visible {
        let field = match hit.matched.first() {
            Some(Doi) => Some("doi"),
            Some(Keyword) => Some("keyword"),
            Some(Container) => Some("container"),
            Some(Abstract) => Some("abstract"),
            Some(Identifier) => Some("identifier"),
            _ => None,
        };
        if let Some(field) = field {
            row.match_reasons
                .push(word(language, "picker-matched-in", &[("field", field)]));
        }
    }
    Some(row)
}

fn source_status(health: health::SourceHealth, language: Language) -> Vec<PickerStatus> {
    health
        .findings
        .into_iter()
        .filter_map(|finding| {
            let (cause, text, fix) = match finding {
                health::SourceFinding::RefreshFailed { .. } => (
                    PickerProblemKind::LibraryRefreshFailed,
                    word(language, "app-library-not-refreshed", &[]),
                    Some(PickerFix::ReloadLibrary),
                ),
                health::SourceFinding::SourceWarnings { count, .. } => (
                    PickerProblemKind::LibraryWarnings,
                    catalogue::count_in(language, "library-entries-to-check", count).unwrap_or_default(),
                    None,
                ),
                health::SourceFinding::Unknown => return None,
            };
            Some(PickerStatus {
                kind: PickerStatusKind::Library,
                cause,
                subject: None,
                text,
                fix,
                item: None,
            })
        })
        .collect()
}

/// One search as typed: `;` separates references, and each reads its own
/// signal and locator (`see vale 417; okafor`). Only the last is listed.
pub(crate) fn search(
    engine: &Engine,
    typed: &str,
    recent: &[ItemRef],
    language: Language,
    details: RowDetails,
    cancel: &Cancellation,
) -> Result<PickerSearchResult, EngineError> {
    if typed.len() > 64 * 1024 {
        return Err(ErrorCode::BadInput.into());
    }
    let whole = typed.trim();
    let mut pieces: Vec<&str> = if ibis_core::identifier::parse_query(whole).is_some() {
        vec![whole]
    } else {
        // Keep the final space, which ends a tag prefix.
        ibis_core::search::query::split(typed, |ch| ch == ';').collect()
    };
    if pieces.len() > crate::MAX_CITATION_ITEMS + 1 {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let query = pieces.pop().unwrap_or_default();
    let mut segments = Vec::new();
    let mut status = Vec::new();
    let labels: Vec<_> = if language == Language::English {
        Vec::new()
    } else {
        LocatorTerm::ALL
            .into_iter()
            .map(|term| (word(language, &catalogue::id("locator", term), &[]), term))
            .collect()
    };
    let search_one = |query: &str| {
        engine.search_with_total(
            &crate::request::SearchRequest {
                query: query.to_owned(),
                limit: 50,
                libraries: None,
                tag: None,
                collection: None,
                interpret_locator: true,
            },
            &labels,
            cancel,
        )
    };
    let segment = |complete, result: &crate::service::SearchResult| {
        let read = result.shorthand.as_ref();
        let best = result.hits.first().filter(|hit| {
            crate::service::decisive(
                hit.score,
                hit.partial,
                hit.typo,
                result.hits.get(1).map(|next| next.score),
            )
        });
        let list = result.list.as_ref().map(|_| {
            result
                .hits
                .iter()
                .filter_map(|hit| row(&hit.item, language, details))
                .collect::<Vec<_>>()
        });
        let row = best.and_then(|hit| row(&hit.item, language, details));
        let missing = result.list.as_ref().and_then(|list| list.missing.first().cloned());
        PickerSegment {
            complete,
            prefix: read.and_then(|read| read.prefix.clone()),
            locator: read
                .and_then(|read| read.locator.as_ref())
                .map(|found| found.locator.clone()),
            unresolved: missing.is_some() || (complete && list.is_none() && row.is_none()),
            row,
            list,
        }
    };
    // What a segment names that the library lacks: the first missing key, or the words.
    let unmatched = |typed: &str, result: &crate::service::SearchResult| {
        result
            .list
            .as_ref()
            .and_then(|list| list.missing.first().cloned())
            .unwrap_or_else(|| typed.to_owned())
    };
    let blocking = |query: &str, result: &crate::service::SearchResult| {
        let mut status = problem_status(
            language,
            PickerProblemKind::UnmatchedReference,
            "picker-native-unmatched-segment",
            Some(("query", query)),
            Some(PickerFix::ClearSearch),
            None,
        );
        if let Some(list) = &result.list {
            for link in &list.public_links {
                status.text.push('\n');
                status.text.push_str(link);
            }
        }
        status
    };
    for typed in pieces.into_iter().map(str::trim).filter(|part| !part.is_empty()) {
        let (found, _) = search_one(typed)?;
        let finished = segment(true, &found);
        if finished.unresolved && status.is_empty() {
            status.push(blocking(&unmatched(typed, &found), &found));
        }
        segments.push(finished);
    }
    let mut hint = None;
    let (sections, total, health) = if query.trim().is_empty() {
        let (snapshot, libraries) = engine.health()?;
        let (cited, added): (Vec<_>, Vec<_>) = recents::resolve_with_added(&snapshot, recent, 12)
            .into_iter()
            .partition(|(_, cited)| *cited);
        let sections = [
            (PickerSectionKind::CitedHere, cited),
            (PickerSectionKind::RecentlyAdded, added),
        ]
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(kind, items)| PickerSection {
            kind,
            rows: items
                .into_iter()
                .filter_map(|(item, _)| row(item, language, details))
                .collect(),
        })
        .collect();
        (sections, None, health::SourceHealth::of(&libraries))
    } else {
        let (result, total) = search_one(query)?;
        hint = result.hint.clone().or_else(|| {
            let issue = result.ignored.first()?;
            Some(format!(
                "{} “{}”",
                issue.message(),
                issue.token.chars().take(80).collect::<String>()
            ))
        });
        let current = segment(false, &result);
        if current.unresolved && status.is_empty() {
            status.push(blocking(&unmatched(query, &result), &result));
        }
        segments.push(current);
        let kind = if result.list.is_some() {
            PickerSectionKind::Pasted
        } else if result.hits.first().is_some_and(|hit| hit.partial) {
            PickerSectionKind::Closest
        } else {
            PickerSectionKind::Best
        };
        let rows = result
            .hits
            .iter()
            .filter_map(|hit| search_row(hit, language, details))
            .collect();
        (vec![PickerSection { kind, rows }], Some(total), result.source_health)
    };
    status.extend(source_status(health, language));
    Ok(PickerSearchResult {
        sections,
        hint,
        count_label: total.and_then(|count| catalogue::count_in(language, "picker-result-count", count)),
        status,
        segments,
    })
}

fn citation_draft<'a>(
    entries: impl IntoIterator<Item = (&'a PickerRow, &'a PickerDetails)>,
    format: &str,
    keep_order: bool,
) -> Draft {
    let share = outputs::find(format).is_some_and(|output| output.exports_records);
    let items = entries
        .into_iter()
        .map(|(row, details)| DraftItem {
            id: row.id.clone(),
            cite: row.cite.clone(),
            locator: (!share).then(|| details.locator.clone()).flatten(),
            locator_input: None,
            form: details.form.filter(|_| !share),
            prefix: (!share).then(|| details.prefix.clone()).flatten(),
            suffix: (!share).then(|| details.suffix.clone()).flatten(),
        })
        .collect();
    Draft {
        items,
        output: OutputSpec::Preset {
            name: format.to_owned(),
        },
        form: CitationForm::Normal,
        keep_order,
        input_language: None,
        output_locale: None,
        sample: false,
    }
}

/// Render the citation the person would deliver, as one ticket.
pub(crate) fn preview(
    engine: &Engine,
    entries: &[PickerEntry],
    format: &str,
    keep_order: bool,
    language: Language,
) -> PickerPreviewResult {
    let result = engine
        .citations()
        .preview(
            SessionId::PICKER,
            citation_draft(
                entries.iter().map(|entry| (&entry.row, &entry.details)),
                format,
                keep_order,
            ),
            Cancellation::default(),
        )
        .and_then(|work| work.run());
    let status = |problem: Problem| {
        use PickerProblemKind as P;
        let (cause, fix) = match problem.info.recovery() {
            Recovery::ChooseOutput | Recovery::ChooseStyle => (P::FormatUnavailable, Some(PickerFix::ChooseFormat)),
            Recovery::EditLocator => (P::InvalidLocator, Some(PickerFix::EditLocator)),
            Recovery::ChooseForm | Recovery::EditCitation => (P::InvalidCitation, Some(PickerFix::EditCitation)),
            _ => (P::InvalidCitation, None),
        };
        let item = problem.info.item.map(|item| *item);
        PickerStatus {
            kind: PickerStatusKind::Citation,
            cause,
            subject: item
                .as_ref()
                .and_then(|id| entries.iter().find(|entry| entry.row.id == *id))
                .map(|entry| entry.row.title.clone()),
            text: native_message(language, &problem.info.message)
                .unwrap_or_else(|| word(language, "picker-native-citation-unavailable", &[])),
            fix,
            item,
        }
    };
    match result {
        Ok(result) => PickerPreviewResult {
            ticket: result.ticket,
            content_hash: result.content_hash,
            text: result.text,
            display: result.display,
            warnings: result
                .warnings
                .into_iter()
                .filter_map(|warning| {
                    Some(PickerWarning {
                        item: warning.item,
                        text: native_message(language, &warning.message)?,
                    })
                })
                .collect(),
            problem: result.failure.map(status),
        },
        Err(error) => PickerPreviewResult {
            ticket: String::new(),
            content_hash: String::new(),
            text: String::new(),
            display: DisplayTree::default(),
            warnings: Vec::new(),
            problem: Some(status(error.problem())),
        },
    }
}

pub fn forms(engine: &Engine, request: PickerFormsRequest, cancel: Cancellation) -> Result<FormDetails, SessionError> {
    engine
        .citations()
        .forms(
            SessionId::PICKER,
            &request.ticket,
            &request.content_hash,
            request.item,
            cancel,
        )?
        .run()
}

/// The transport keeps this turn until the native writer finishes. The
/// publication lock orders library reloads, the checked content orders
/// previews, and the settings lease keeps the format and paste consent current.
/// A paste is granted only after the delivery's claim is on disk.
pub fn deliver<T>(
    engine: &Engine,
    settings_path: &Path,
    request: PickerDeliverRequest,
    paste_at_opening: bool,
    target: Option<(&AppId, Option<&str>)>,
    format_is_current: impl FnOnce(Option<&settings::Settings>) -> bool,
    write: impl FnOnce(PickerDeliverResult) -> T,
) -> Result<(T, Vec<ItemRef>), SessionError> {
    let checked = engine
        .citations()
        .commit(SessionId::PICKER, &request.ticket, &request.content_hash)?;
    let items = checked.citation().items();
    settings::with_delivery_settings(settings_path, |saved| {
        if !format_is_current(saved) {
            return Err(SessionError::SnapshotChanged);
        }
        let enabled = saved.is_some_and(|settings| settings.portable.paste());
        let give_back = saved.is_some_and(|settings| settings.portable.give_back_clipboard());
        let _publication = engine.lock_picker_delivery(&items)?;
        let guard = checked.check(engine)?;
        let content = guard.content();
        let lease = target
            .filter(|(app, _)| app.system != System::Web && request.paste && paste_at_opening && enabled)
            .and_then(|(app, identity)| {
                crate::grants::Grants::beside(settings_path)
                    .paste_lease(app, identity)
                    .ok()
                    .map(|lease| (app, lease))
            });
        // The Linux shell proves the destination through the desktop and requests
        // a held paste only after that capture. Its permission is desktop-wide.
        let linux_paste = cfg!(target_os = "linux") && target.is_none() && paste_at_opening && request.paste && enabled;
        let paste = (linux_paste
            || lease.as_ref().is_some_and(|(app, lease)| {
                decide(
                    &Target {
                        system: app.system,
                        app: Some((*app).clone()),
                        secure_field: false,
                        elevated: false,
                    },
                    PastePermission {
                        enabled: true,
                        granted: true,
                        app: lease.preference,
                    },
                ) == Decision::Paste
            }))
            && crate::delivered::Deliveries::beside(settings_path)
                .claim(&request.delivery)
                .unwrap_or(false);
        let word_fields = saved.is_none_or(|settings| settings.portable.word_fields());
        let word = target
            .filter(|(app, _)| paste && word_fields && ibis_core::destination::takes_word_fields(app))
            .and_then(|_| checked.citation().word_citation());
        let result = write(PickerDeliverResult {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
            paste,
            give_back: paste && give_back && !linux_paste,
            word,
        });
        drop(guard);
        engine.citations().invalidate(SessionId::PICKER);
        Ok((result, items))
    })
    .map_err(|_| SessionError::from(ErrorCode::SourceUnavailable))?
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn delivery_uses_the_destination_platform() {
    use ibis_core::destination::AppPaste;
    use serde_json::json;

    for (system, id, explicit_approval, expected_paste) in [
        (System::Macos, "com.apple.TextEdit", false, true),
        (System::Windows, "winword.exe", false, true),
        (System::Windows, "cmd.exe", false, false),
        (System::Linux, "org.example.InventedEditor", true, false),
        (System::Web, "docs.google.com", false, false),
    ] {
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(&settings_path, r#"{"paste":true}"#).unwrap();
        let app = AppId { system, id: id.into() };
        let identity = explicit_approval.then(|| "1".repeat(64));
        if let Some(identity) = &identity {
            crate::grants::Grants::beside(&settings_path)
                .set_choice(&app, AppPaste::Paste, Some(identity.clone()))
                .unwrap();
        }
        let mut session = tests::session(&engine, "apa");
        let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
            .preview
            .unwrap();
        let request = PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            paste: true,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        };
        let (grant, _) = deliver(
            &engine,
            &settings_path,
            request,
            true,
            Some((&app, identity.as_deref())),
            |_| true,
            |grant| grant,
        )
        .unwrap();
        assert_eq!(grant.text, "(Vale, 2024)");
        assert_eq!(grant.paste, expected_paste, "{system:?}: {id}");
    }
}

#[cfg(test)]
#[test]
fn only_a_granted_paste_with_the_setting_on_gives_the_clipboard_back() {
    use serde_json::json;

    for (setting, paste, expected) in [
        (None, true, false),
        (Some(true), true, true),
        (Some(true), false, false),
        (Some(false), true, false),
    ] {
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(
            &settings_path,
            json!({ "paste": true, "give_back_clipboard": setting }).to_string(),
        )
        .unwrap();
        let app = AppId {
            system: System::Macos,
            id: "com.apple.TextEdit".into(),
        };
        let mut session = tests::session(&engine, "apa");
        let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
            .preview
            .unwrap();
        let request = PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            paste,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        };
        let (grant, _) = deliver(
            &engine,
            &settings_path,
            request,
            true,
            Some((&app, None)),
            |_| true,
            |grant| grant,
        )
        .unwrap();
        assert_eq!(grant.paste, paste, "{setting:?}");
        assert_eq!(grant.give_back, expected, "{setting:?}, paste {paste}");
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_desktop_delivery_requires_opt_in_and_claims_the_delivery_once() {
    use serde_json::json;

    let (dir, engine) = tests::two_books();
    let settings_path = dir.path().join("settings.json");
    let deliver_linux = || {
        let mut session = tests::session(&engine, "apa");
        let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
            .preview
            .unwrap();
        deliver(
            &engine,
            &settings_path,
            PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                paste: true,
                delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
            },
            true,
            None,
            |_| true,
            |grant| grant,
        )
        .unwrap()
        .0
    };
    assert!(!deliver_linux().paste);
    std::fs::write(&settings_path, r#"{"paste":true,"give_back_clipboard":true}"#).unwrap();
    let grant = deliver_linux();
    assert!(grant.paste);
    assert!(!grant.give_back);
    assert!(!deliver_linux().paste);
}

#[cfg(test)]
#[test]
fn a_paste_into_word_carries_the_citation_for_a_live_field() {
    use serde_json::json;

    for (system, id, paste, fields, live) in [
        (System::Macos, "com.microsoft.Word", true, None, true),
        (System::Windows, "WINWORD.EXE", true, None, true),
        (System::Windows, "WINWORD.EXE", true, Some(false), false),
        (System::Macos, "com.microsoft.Word", false, None, false),
        (System::Macos, "com.apple.TextEdit", true, None, false),
    ] {
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(
            &settings_path,
            json!({ "paste": true, "word_fields": fields }).to_string(),
        )
        .unwrap();
        let app = AppId { system, id: id.into() };
        let mut session = tests::session(&engine, "apa");
        let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
            .preview
            .unwrap();
        let request = PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            paste,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        };
        let (grant, _) = deliver(
            &engine,
            &settings_path,
            request,
            true,
            Some((&app, None)),
            |_| true,
            |grant| grant,
        )
        .unwrap();
        let word = grant.word.filter(|_| grant.paste);
        assert_eq!(
            word.is_some(),
            live,
            "{system:?}: {id}, paste {paste}, fields {fields:?}"
        );
        if let Some(word) = word {
            assert_eq!(word.style, "apa");
            assert_eq!(word.references.len(), 1);
            assert!(!word.references[0].suppress_author);
        }
    }
}

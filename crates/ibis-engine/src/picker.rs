//! Projections for the native picker. The shell measures and presents them.
use crate::catalogue::{self, Audience, Language};
use crate::citations::{SessionError, SessionId};
use crate::{Cancellation, Engine, health, outputs, recents, settings};
use ibis_core::contract::*;
use ibis_core::destination::{AppId, Decision, PastePermission, System, Target, decide};
use ibis_core::model::strip_markup;
use ibis_core::summary::{Author, full_date_text, website_host};
use ibis_sources::LibraryKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod actions;
mod draft;
mod format_scope;
mod practice;
mod session;
mod words;
pub use actions::{
    PickerAction, PickerActionId, PickerEmpty, PickerEmptyKind, PickerNoticeSurface, PickerPresentation, PickerScreen,
};
pub use draft::{Drafts, KEPT_FOR as DRAFT_KEPT_FOR, PickerDraft, PickerResume};
pub use format_scope::{PickerChangeFormatRequest, PickerFormatScope};
pub use practice::{PickerPractice, PickerPracticeRequest, PickerPracticeResult};
pub use session::{
    NoticeFeedback, NoticeMemory, NoticePrompt, PickerDetails, PickerEntry, PickerIntent, PickerNotice,
    PickerNoticeAction, PickerNoticeCopyReason, PickerNoticeKind, PickerSession, PickerState,
};
pub use words::shell_words;

fn native_destination(id: &str) -> AppId {
    AppId {
        system: crate::SYSTEM,
        id: id.to_owned(),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerCapturePolicyRequest {
    pub app: String,
    pub identity: Option<String>,
}

impl PickerCapturePolicyRequest {
    /// Read policy before the shell takes focus. Only the app identifier
    /// and a digest of the verified program location travel to the daemon.
    pub fn answer(&self, settings: &Path) -> Result<crate::grants::PasteChoice, EngineError> {
        if self.app.is_empty() || self.app.chars().any(char::is_control) {
            return Err(ErrorCode::BadInput.into());
        }
        let app = native_destination(&self.app);
        crate::grants::paste_choice(settings, &app, self.identity.as_deref())
            .ok_or_else(|| ErrorCode::SourceUnavailable.into())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerOpenRequest {
    pub file: Option<String>,
    pub app: Option<String>,
    /// A digest of the program proved by the native capture.
    pub identity: Option<String>,
    pub site: Option<String>,
    pub language: Language,
    #[serde(default)]
    pub reload: bool,
    /// Continue an existing opening, including recovery on a new connection.
    /// A regular summon can resume a recently dismissed picker.
    #[serde(default)]
    pub resume: bool,
}

impl PickerOpenRequest {
    pub fn library(&self, path: &Path) -> Result<Option<settings::LibrarySetting>, EngineError> {
        let library = self
            .file
            .as_ref()
            .map(|file| settings::LibrarySetting::Bibtex(PathBuf::from(file)))
            .or_else(|| settings::load(path).cites().ok()?.portable.library.clone());
        if matches!(&library, Some(settings::LibrarySetting::Bibtex(file)) if !file.is_absolute()) {
            return Err(ErrorCode::BadInput.into());
        }
        Ok(library)
    }

    pub fn destination(&self) -> Option<AppId> {
        self.app.as_deref().filter(|id| !id.is_empty()).map(native_destination)
    }

    pub fn site(&self) -> Option<AppId> {
        let shown = self.site.as_deref()?;
        self.destination()
            .as_ref()
            .filter(|app| ibis_core::destination::is_browser(app))?;
        ibis_core::destination::site(shown).filter(|site| site.id == shown)
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerOpenResult {
    pub library: Option<PickerLibrary>,
    pub status: Vec<PickerStatus>,
    pub format_scope: PickerFormatScope,
    pub formats: Vec<PickerFormat>,
    pub forms: Vec<PickerForm>,
    pub locators: Vec<PickerLocator>,
    pub library_extensions: Vec<String>,
    pub paste_enabled: bool,
    pub copy_confirmation: String,
    pub appearance: settings::Appearance,
    pub density: settings::Density,
    pub larger_text: bool,
    pub search_glyph: settings::SearchGlyph,
    /// The session as it opens, drawn before the first key.
    pub state: PickerState,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerLibrary {
    pub name: String,
    pub kind: LibraryKind,
    pub condition: PickerLibraryCondition,
    pub file: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerLibraryCondition {
    Ready,
    Missing,
    Unreadable,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerFormat {
    pub id: String,
    pub name: String,
    pub forms: Vec<CitationForm>,
    /// The heading for this format in the menu.
    pub group: String,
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

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerForm {
    pub form: CitationForm,
    pub name: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerLocator {
    pub term: LocatorTerm,
    pub name: String,
    pub short_name: String,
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
            PickerLibraryCondition::Unreadable => (
                PickerProblemKind::LibraryUnreadable,
                "picker-native-library-unreadable",
                PickerFix::ChooseLibrary,
            ),
        };
        Some(PickerStatus::problem(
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
    let format_scope = PickerFormatScope::for_destination(settings, app, site);
    let state = session(
        &format_scope,
        PickerOpening {
            library: library.clone(),
            problem: problem.clone(),
            problem_detail,
            target_app: app.map(|app| app.id.clone()),
            text_percent: if settings.portable.larger_text() { 150 } else { 100 },
        },
    );
    let status = problem.into_iter().collect();
    PickerOpenResult {
        library,
        status,
        format_scope,
        state,
        formats: outputs::outputs()
            .iter()
            .filter(|entry| !entry.exports_records && !entry.zotero_items)
            .map(|entry| PickerFormat {
                id: entry.id.clone(),
                name: output_name(entry, language),
                forms: entry.forms.clone(),
                group: word(
                    language,
                    if matches!(entry.output, OutputSpec::Csl { .. }) {
                        "picker-formatted-styles"
                    } else {
                        "picker-key-formats"
                    },
                    &[],
                ),
            })
            .collect(),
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
        larger_text: settings.portable.larger_text(),
        search_glyph: settings.portable.search_glyph(),
    }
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerSectionKind {
    Best,
    Closest,
    CitedHere,
    RecentlyAdded,
    Pasted,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerSection {
    pub kind: PickerSectionKind,
    pub rows: Vec<PickerRow>,
}

/// Facts captured when opening a library. The session keeps them for later replies.
#[derive(Default)]
pub struct PickerOpening {
    pub library: Option<PickerLibrary>,
    pub problem: Option<PickerStatus>,
    pub problem_detail: Option<String>,
    pub target_app: Option<String>,
    pub text_percent: u16,
}

impl PickerOpening {
    pub fn ready(&self) -> bool {
        self.library
            .as_ref()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Ready)
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerStatus {
    pub kind: PickerStatusKind,
    pub cause: PickerProblemKind,
    pub subject: Option<String>,
    pub text: String,
    pub fix: Option<PickerFix>,
    pub item: Option<ItemRef>,
}

impl PickerStatus {
    fn problem(
        language: Language,
        cause: PickerProblemKind,
        message: &str,
        subject: Option<(&str, &str)>,
        fix: Option<PickerFix>,
        item: Option<ItemRef>,
    ) -> Self {
        let args = subject.as_slice();
        Self {
            kind: cause.kind(),
            cause,
            subject: subject.map(|(_, value)| value.to_owned()),
            text: word(language, message, args),
            fix,
            item,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerProblemKind {
    NoLibrary,
    LibraryMissing,
    LibraryUnreadable,
    LibraryRefreshFailed,
    LibraryWarnings,
    UnmatchedReference,
    ProjectBibliographyRequired,
    FormatUnavailable,
    InvalidLocator,
    InvalidCitation,
    NoSelection,
    OrderUnavailable,
    NothingToUndo,
    NoDraft,
    NoMissingFile,
    TextSizeLimit,
    NoSearch,
    NoNotice,
}

impl PickerProblemKind {
    fn kind(self) -> PickerStatusKind {
        match self {
            Self::NoLibrary
            | Self::LibraryMissing
            | Self::LibraryUnreadable
            | Self::LibraryRefreshFailed
            | Self::LibraryWarnings
            | Self::NoMissingFile => PickerStatusKind::Library,
            _ => PickerStatusKind::Citation,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerStatusKind {
    Library,
    Citation,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerFix {
    ChooseLibrary,
    LocateLibrary,
    ReloadLibrary,
    ClearSearch,
    ChooseFormat,
    EditLocator,
    EditCitation,
}

impl PickerFix {
    fn label_id(self) -> &'static str {
        match self {
            Self::ChooseLibrary => "picker-choose-library-menu",
            Self::LocateLibrary => "picker-native-locate-file",
            Self::ReloadLibrary => "picker-reload-library",
            Self::ClearSearch => "picker-clear-search",
            Self::ChooseFormat => "picker-change-format",
            Self::EditLocator => "locator-page",
            Self::EditCitation => "picker-citation-details",
        }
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

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRow {
    pub id: ItemRef,
    #[schemars(with = "String")]
    pub cite: Fingerprint,
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub first_author: Option<String>,
    pub author_count: usize,
    pub year: Option<String>,
    /// Text for the native date column, including the date precision and read label of a web page.
    pub date_text: Option<String>,
    pub journal: Option<String>,
    pub item_type: Option<String>,
    pub kind: PickerRowKind,
    pub kind_label: String,
    pub citation_key: Option<String>,
    pub full_byline: String,
    /// Author and venue alternatives, best first. The date has its own column.
    pub bylines: Vec<String>,
    /// Localized explanations of the current query match, most important first.
    pub match_reasons: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerRowKind {
    Article,
    Book,
    Chapter,
    Thesis,
    Web,
    Report,
    Other,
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

fn row(item: &SnapshotObject, language: Language) -> Option<PickerRow> {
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
    };
    let (full_byline, bylines) = bylines(&summary.authors, date_text.as_deref(), venue, site, language);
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
    Some(PickerRow {
        id: record.id.clone(),
        cite: item.fingerprints.cite.clone(),
        title: summary.title,
        first_author: summary.authors.first().map(|author| author.short.clone()),
        author_count: summary.authors.len(),
        authors: summary.authors.into_iter().map(|author| author.name).collect(),
        year: summary.year,
        date_text,
        journal,
        kind: kind(item_type),
        kind_label,
        item_type: summary.item_type,
        citation_key: record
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
            }),
        full_byline,
        bylines,
        match_reasons: Vec::new(),
    })
}

fn search_row(hit: &crate::service::SearchHit, language: Language) -> Option<PickerRow> {
    use ibis_core::search::MatchField::*;

    let mut row = row(&hit.item, language)?;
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
    cancel: &Cancellation,
) -> Result<PickerSearchResult, EngineError> {
    if typed.len() > 64 * 1024 {
        return Err(ErrorCode::BadInput.into());
    }
    let mut pieces: Vec<&str> = typed.split(';').collect();
    if pieces.len() > crate::MAX_CITATION_ITEMS + 1 {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let query = pieces.pop().unwrap_or_default().trim();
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
                interpret_locator: true,
            },
            &labels,
            cancel,
        )
    };
    let segment = |complete, result: &crate::service::SearchResult| {
        let read = result.shorthand.as_ref();
        let best = result
            .hits
            .first()
            .filter(|hit| !hit.partial && !hit.typo && result.hits.get(1).is_none_or(|next| hit.score > next.score));
        let list = result.list.as_ref().map(|_| {
            result
                .hits
                .iter()
                .filter_map(|hit| row(&hit.item, language))
                .collect::<Vec<_>>()
        });
        let row = best.and_then(|hit| row(&hit.item, language));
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
    let blocking = |query: &str| {
        PickerStatus::problem(
            language,
            PickerProblemKind::UnmatchedReference,
            "picker-native-unmatched-segment",
            Some(("query", query)),
            Some(PickerFix::ClearSearch),
            None,
        )
    };
    for typed in pieces.into_iter().map(str::trim).filter(|part| !part.is_empty()) {
        let (found, _) = search_one(typed)?;
        let finished = segment(true, &found);
        if finished.unresolved && status.is_empty() {
            status.push(blocking(&unmatched(typed, &found)));
        }
        segments.push(finished);
    }
    let (sections, total, health) = if query.is_empty() {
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
            rows: items.into_iter().filter_map(|(item, _)| row(item, language)).collect(),
        })
        .collect();
        (sections, None, health::SourceHealth::of(&libraries))
    } else {
        let (result, total) = search_one(query)?;
        let current = segment(false, &result);
        if current.unresolved && status.is_empty() {
            status.push(blocking(&unmatched(query, &result)));
        }
        segments.push(current);
        let kind = if result.list.is_some() {
            PickerSectionKind::Pasted
        } else if result.hits.first().is_some_and(|hit| hit.partial) {
            PickerSectionKind::Closest
        } else {
            PickerSectionKind::Best
        };
        let rows = result.hits.iter().filter_map(|hit| search_row(hit, language)).collect();
        (vec![PickerSection { kind, rows }], Some(total), result.source_health)
    };
    status.extend(source_status(health, language));
    Ok(PickerSearchResult {
        sections,
        count_label: total.and_then(|count| catalogue::count_in(language, "picker-result-count", count)),
        status,
        segments,
    })
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPreviewResult {
    pub ticket: String,
    pub content_hash: String,
    pub text: String,
    /// Ordered spans owned by request entries, including the rich text runs.
    pub display: DisplayTree,
    pub warnings: Vec<PickerWarning>,
    pub problem: Option<PickerStatus>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerWarning {
    pub item: Option<usize>,
    pub text: String,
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
            Draft {
                items: entries
                    .iter()
                    .map(|entry| DraftItem {
                        id: entry.row.id.clone(),
                        cite: entry.row.cite.clone(),
                        locator: entry.details.locator.clone(),
                        locator_input: None,
                        form: entry.details.form,
                        prefix: entry.details.prefix.clone(),
                        suffix: entry.details.suffix.clone(),
                    })
                    .collect(),
                output: OutputSpec::Preset {
                    name: format.to_owned(),
                },
                form: CitationForm::Normal,
                keep_order,
                input_language: None,
                output_locale: None,
                sample: false,
            },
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
                .and_then(|entry| entry.row.title.clone()),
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormsRequest {
    pub ticket: String,
    pub content_hash: String,
    pub item: usize,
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDeliverRequest {
    pub ticket: String,
    pub content_hash: String,
    pub paste: bool,
    /// New for each Return and kept when the shell asks again after a lost
    /// reply: only its first claim may paste ([`crate::delivered`]).
    pub delivery: crate::delivered::DeliveryId,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerDeliverResult {
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
    pub paste: bool,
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
        let paste = lease.as_ref().is_some_and(|(app, lease)| {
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
        }) && crate::delivered::Deliveries::beside(settings_path)
            .claim(&request.delivery)
            .unwrap_or(false);
        let result = write(PickerDeliverResult {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
            paste,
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

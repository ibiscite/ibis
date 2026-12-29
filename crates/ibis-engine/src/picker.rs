//! Projections for the native picker. The shell measures and presents them.
use crate::catalogue::{self, Audience};
use crate::citations::{SessionError, SessionId};
use crate::{Cancellation, Engine, health, outputs, recents, settings};
use ibis_core::contract::picker::*;
use ibis_core::contract::settings as settings_contract;
use ibis_core::contract::*;
use ibis_core::destination::{AppId, CopyReason};
use ibis_core::model::strip_markup;
use ibis_core::same_paper::Description;
use ibis_core::summary::{Author, full_date_text, website_host};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// A suggestion can arrive or be replaced without a new screen revision.
fn next_offer() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

mod actions;
mod add_page;
mod announcements;
pub mod assistant;
#[allow(dead_code, reason = "the picker moves to it now")]
mod citing;
pub(crate) mod commands;
pub mod connection;
pub(crate) mod correction;
pub(crate) mod delivery;
pub use delivery::{DocumentEnd, disconnected_receipt};
pub mod design;
mod draft;
pub mod editors;
mod filters;
mod format_scope;
pub mod layout;
mod near;
pub(crate) mod pdf_places;
mod practice;
mod reference_list;
mod screen_text;
pub(crate) mod session;
pub(crate) mod watches;
mod words;
mod written;
pub(crate) use actions::library_display_name;
pub use draft::{Drafts, KEPT_FOR as DRAFT_KEPT_FOR, KeptItem, PickerDraft, PickerResume};
pub use format_scope::{change_format, read_format, scope_is_current};
pub(crate) use format_scope::{is_picker_format, set_format_pin};
pub use pdf_places::PdfPlaces;
pub use practice::PickerPractice;
pub use session::{NoticeMemory, PickerSession};
pub use words::{
    PluginWord, WordPaneWords, google_docs_words, obsidian_words, shell_words, system_words, word_pane_words,
};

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

/// A one-shot file takes precedence over the optional refresh source.
fn open_library_setting(
    request: &PickerOpenRequest,
    saved: Option<&settings::Settings>,
) -> Result<Option<settings::LibrarySetting>, EngineError> {
    let library = request
        .file
        .as_ref()
        .map(|file| settings::LibrarySetting::Bibtex(PathBuf::from(file)))
        .or_else(|| saved?.chosen().cloned());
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
    profile: Option<&str>,
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    use settings::LibrarySetting;
    match source {
        LibrarySetting::Bibtex(path) => engine.open_file_id(path, cancel).map(|_| ()),
        LibrarySetting::Zotero(libraries) => engine
            .prepare_zotero_reload(reload, Some(libraries.libraries()), profile, cancel)
            .and_then(|prepared| engine.accept_zotero_reload(prepared)),
        LibrarySetting::ZoteroWeb(libraries) => engine.open_zotero_web(Some(libraries.libraries()), reload, cancel),
        LibrarySetting::SharedBib(bib) => engine.open_shared_bib(bib, reload, cancel),
    }
}

/// What an opening knows of its library's read.
enum LibraryRead {
    /// Read, or read before: the error when it could not be.
    Read(Option<EngineError>),
    /// Still being read beside the picker.
    Loading,
}

/// Where the citation goes for this opening.
#[derive(Clone, Copy)]
enum Destination<'a> {
    App {
        app: Option<&'a AppId>,
        site: Option<&'a AppId>,
    },
    Editor(&'a editors::Request),
}

fn open_result(
    path: &Path,
    destination: Destination<'_>,
    source: Option<&settings::LibrarySetting>,
    read: LibraryRead,
    language: Language,
    session: impl FnOnce(&PickerFormatScope, PickerOpening) -> PickerState,
) -> PickerOpenResult {
    let (error, loading) = match read {
        LibraryRead::Read(error) => (error, false),
        LibraryRead::Loading => (None, true),
    };
    use settings::LibrarySetting;
    let loaded = settings::load(path);
    let defaults = settings::Settings::default();
    let settings = loaded.cites().unwrap_or(&defaults);
    let library = source.map(|source| {
        let (name, kind, file) = match source {
            LibrarySetting::Bibtex(file) => (
                file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                ibis_sources::file_kind(file),
                Some(file.to_string_lossy().into_owned()),
            ),
            LibrarySetting::Zotero(_) => (
                crate::catalogue::say(language, "picker-native-zotero", &[]),
                LibraryKind::Zotero,
                None,
            ),
            LibrarySetting::ZoteroWeb(_) => (
                crate::catalogue::say(language, "picker-native-zotero-web", &[]),
                LibraryKind::ZoteroWeb,
                None,
            ),
            LibrarySetting::SharedBib(bib) => (bib.name(), LibraryKind::SharedBib, None),
        };
        let condition = match (source, &error) {
            _ if loading => PickerLibraryCondition::Loading,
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
    // A settings file that does not read leaves every saved choice unknown:
    // that comes before anything about the library.
    let settings_problem = loaded.cites().is_err().then(|| {
        problem_status(
            language,
            PickerProblemKind::SettingsUnreadable,
            "picker-settings-unreadable",
            None,
            None,
            None,
        )
    });
    let problem = settings_problem.or_else(|| {
        library.as_ref().and_then(|library| {
            let (cause, message, fix) = match library.condition {
                PickerLibraryCondition::Ready | PickerLibraryCondition::Loading => return None,
                PickerLibraryCondition::Missing => (
                    PickerProblemKind::LibraryMissing,
                    "picker-native-library-missing",
                    PickerFix::LocateLibrary,
                ),
                PickerLibraryCondition::Unreadable
                    if error.is_some_and(|error| error.reason == Some(ErrorReason::ZoteroUpdateNeeded)) =>
                {
                    (
                        PickerProblemKind::LibraryUnreadable,
                        "reason-zotero-update-needed",
                        PickerFix::OpenZotero,
                    )
                }
                // Zotero runs without sharing, or must run to be read: the fix is
                // in Zotero itself.
                PickerLibraryCondition::Unreadable
                    if error.is_some_and(|error| {
                        matches!(
                            error.reason,
                            Some(ErrorReason::ZoteroSharingOff | ErrorReason::ZoteroNeedsOpening)
                        )
                    }) =>
                {
                    (
                        PickerProblemKind::LibraryUnreadable,
                        "picker-native-library-unreadable",
                        PickerFix::OpenZotero,
                    )
                }
                // macOS keeps Ibis out of Documents, Desktop, iCloud Drive or a
                // removable disk until the person allows it in System Settings.
                PickerLibraryCondition::Unreadable
                    if crate::SYSTEM == ibis_core::destination::System::Macos
                        && error.is_some_and(|error| error.reason == Some(ErrorReason::FilePermission)) =>
                {
                    (
                        PickerProblemKind::LibraryUnreadable,
                        "picker-native-library-unreadable",
                        PickerFix::AllowFileAccess,
                    )
                }
                // The address is chosen already: fetching it is what is left to do.
                PickerLibraryCondition::Unreadable if library.kind == LibraryKind::SharedBib => (
                    PickerProblemKind::LibraryUnreadable,
                    "picker-native-library-unreadable",
                    PickerFix::ReloadLibrary,
                ),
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
                Some(("name", &actions::library_display_name(library.kind, &library.name))),
                Some(fix),
                None,
            ))
        })
    });
    let problem_detail = error.zip(source).and_then(|(error, source)| {
        if library.as_ref()?.condition != PickerLibraryCondition::Unreadable {
            return None;
        }
        if error.reason == Some(ErrorReason::ZoteroUpdateNeeded) {
            return None;
        }
        // Zotero runs without sharing: name the one setting that lets Ibis read it.
        if matches!(source, LibrarySetting::Zotero(_)) && error.reason == Some(ErrorReason::ZoteroSharingOff) {
            return Some(crate::catalogue::say(language, "picker-native-zotero-sharing-off", &[]));
        }
        let load = match source {
            LibrarySetting::Bibtex(_) => crate::library::LoadError::File(error),
            LibrarySetting::Zotero(_) => crate::library::LoadError::Zotero(error),
            LibrarySetting::ZoteroWeb(_) => crate::library::LoadError::ZoteroWeb(error),
            LibrarySetting::SharedBib(_) => crate::library::LoadError::SharedBib(error),
        };
        let reason = crate::catalogue::say(language, load.message_id(), &[]);
        let mut chars = reason.chars();
        let first = chars.next()?;
        let sentence = format!("{}{}", first.to_uppercase(), chars.as_str());
        Some(crate::catalogue::say(
            language,
            "picker-native-library-unreadable-detail",
            &[("reason", sentence.trim_end_matches('.'))],
        ))
    });
    let (format_scope, app, editor_form) = match destination {
        Destination::App { app, site } => (format_scope::for_destination(settings, app, site), app, None),
        Destination::Editor(request) => (format_scope::for_editor(request), None, Some(request.form)),
    };
    let state = session(
        &format_scope,
        PickerOpening {
            editor_form,
            document_format: None,
            explicit_library: false,
            library: library.clone(),
            problem: problem.clone(),
            problem_detail,
            target_app: app.cloned(),
            reference_list: None,
            history_document: None,
            cited: Vec::new(),
            cited_in: None,
            history_epoch: Default::default(),
            paste_refusal: None,
            writer_ready: false,
            writer_binding: WriterBinding::Ordinary,
            corrects: false,
            presentation: PickerPresentation::default(),
        },
    );
    PickerOpenResult {
        tray_library: settings::declaration::tray_library(
            language,
            library.as_ref().map(|source| source.name.as_str()),
            library.as_ref().and_then(|source| source.file.as_deref()),
            problem.as_ref().map(|status| status.text.as_str()),
            problem.as_ref().and_then(|status| status.fix),
        ),
        tray_paste: loaded
            .cites()
            .ok()
            .map(|saved| settings::declaration::tray_paste(language, saved.portable.paste())),
        revision: state.revision,
        first_run: source.is_none() && loaded.cites().is_ok_and(|saved| saved.first_run()),
        libraries: library.into_iter().collect(),
        status: problem.into_iter().collect(),
        format_scope,
        state,
        formats: picker_formats(language),
        details_tab_order: vec![
            PickerDetailControl::LocatorKind,
            PickerDetailControl::LocatorValue,
            PickerDetailControl::Prefix,
            PickerDetailControl::Suffix,
            PickerDetailControl::ShowAs,
        ],
        forms: CitationForm::ALL
            .into_iter()
            .map(|form| PickerForm {
                form,
                name: match form {
                    CitationForm::Narrative => crate::catalogue::say(language, "picker-native-form-narrative", &[]),
                    _ => crate::catalogue::say(language, &catalogue::id("form", form), &[]),
                },
            })
            .collect(),
        locators: LocatorTerm::ALL
            .into_iter()
            .map(|term| PickerLocator {
                term,
                name: crate::catalogue::say(language, &catalogue::id("locator", term), &[]),
                short_name: crate::catalogue::say(language, &catalogue::id("locator-short", term), &[]),
            })
            .collect(),
        paste_enabled: editor_form.is_none() && loaded.cites().is_ok_and(|saved| saved.portable.paste()),
        manuscript_extensions: TextKind::ALL
            .into_iter()
            .flat_map(TextKind::extensions)
            .map(|ext| (*ext).into())
            .collect(),
        document_extensions: crate::home::document::EXTENSIONS
            .iter()
            .map(|ext| (*ext).into())
            .collect(),
        library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
        appearance: settings.portable.appearance(),
        accent: settings.portable.accent(),
        density: settings.portable.density(),
        text_size: settings.portable.text_size(),
        preview_panel: settings.portable.preview_panel(),
        double_click_sends: settings.portable.double_click_sends(),
        show_item_type: settings.portable.show_item_type(),
        picker_size: settings.portable.picker_size(),
        search_icon: settings.portable.search_icon(),
        picker_placement: settings.portable.picker_placement(),
    }
}

fn picker_formats(language: Language) -> Vec<PickerFormat> {
    let mut formats: Vec<_> = outputs::offered().filter(|entry| is_picker_format(entry)).collect();
    let group = |entry: &outputs::OutputInfo| {
        if entry.exports_records {
            (2, "picker-share-formats")
        } else if matches!(entry.output, OutputSpec::Csl { .. }) {
            (0, "picker-formatted-styles")
        } else {
            (1, "picker-key-formats")
        }
    };
    formats.sort_by_key(|entry| group(entry).0);
    formats
        .into_iter()
        .map(|entry| PickerFormat {
            id: entry.id.clone(),
            name: output_name(&entry, language),
            forms: entry.forms.clone(),
            group: crate::catalogue::say(language, group(&entry).1, &[]),
            once_only: entry.exports_records,
        })
        .collect()
}

pub(crate) fn output_name(output: &outputs::OutputInfo, language: Language) -> String {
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

pub(crate) struct PickerSearchResult {
    sample: Option<near::Work>,
    /// No complete match. The person must choose before citing a suggestion.
    pub near: bool,
    pub(crate) generation: Option<u64>,
    pub sections: Vec<PickerSection>,
    passage_query: Option<crate::service::PassageRequest>,
    /// The count of all matches. Absent for an empty search.
    pub count_label: Option<String>,
    pub status: Vec<PickerStatus>,
    pub segments: Vec<PickerSegment>,
    pub empty_search: Option<String>,
    pub hint: Option<String>,
    /// What found these rows: the search without the prefix and locator read around it.
    pub words: String,
    evidence: Evidence,
    /// With no match for the search as typed: what its filters hide.
    pub hidden: Option<filters::Hidden>,
}

impl PickerSearchResult {
    fn same_screen(&self, next: &Self) -> bool {
        self.same_rows(&next.sections, &next.evidence)
            && self.count_label == next.count_label
            && self.segments == next.segments
            && self.status == next.status
            && self.empty_search == next.empty_search
            && self.hint == next.hint
            && self.hidden == next.hidden
            && self.near == next.near
    }

    fn same_rows(&self, sections: &[PickerSection], evidence: &Evidence) -> bool {
        self.sections == sections && self.evidence.pages == evidence.pages && self.evidence.quoted == evidence.quoted
    }
}

#[derive(Clone, Default)]
struct Evidence {
    /// The page a row's highlight gives, for rows found only by one.
    pages: HashMap<ItemRef, Locator>,
    /// The rows whose text has the searched words as a quotation.
    quoted: Vec<ItemRef>,
    /// Peek reads these sentences from the page it opens.
    pdf_sentences: HashSet<ItemRef>,
}

impl Evidence {
    fn remember(&mut self, hit: &crate::service::SearchHit, list: bool) {
        let id = hit.item.object.id();
        if !list && let Some(page) = highlight_page(hit) {
            self.pages.insert(id.clone(), page);
        }
        if let Some(said) = &hit.said {
            if said.field == ibis_core::search::MatchField::Attachment {
                self.pdf_sentences.insert(id.clone());
            }
            if is_quotation(said) {
                self.quoted.push(id.clone());
            }
        }
    }
}

/// A Writer menu launch may insert only through the add-on that can check
/// the original document. Even a lost handoff must not enable a plain paste.
#[derive(Clone, Default, PartialEq, Eq)]
enum WriterBinding {
    #[default]
    Ordinary,
    Unverified,
    Verified(String),
}

impl WriterBinding {
    fn token(&self) -> Option<&str> {
        match self {
            Self::Verified(token) => Some(token),
            _ => None,
        }
    }
}

/// Facts captured when opening a library. The session keeps them for later replies.
#[derive(Default)]
pub struct PickerOpening {
    pub library: Option<PickerLibrary>,
    pub problem: Option<PickerStatus>,
    pub problem_detail: Option<String>,
    pub target_app: Option<AppId>,
    pub(crate) reference_list: Option<reference_list::AppReferenceList>,
    pub(crate) history_document: Option<PickerHistoryDocument>,
    /// What was cited before in that document, newest first.
    pub(crate) cited: Vec<crate::recents::Cited>,
    /// Where `cited` was cited. None when the app or its document is unknown.
    pub(crate) cited_in: Option<crate::recents::DocumentScope>,
    pub(crate) history_epoch: std::sync::Arc<u64>,
    pub(crate) paste_refusal: Option<CopyReason>,
    /// Writer is in front and its Ibis add-on can insert without a paste.
    pub(crate) writer_ready: bool,
    writer_binding: WriterBinding,
    /// It opens on a citation of the document, which is never the ordinary draft.
    pub(crate) corrects: bool,
    pub(crate) presentation: PickerPresentation,
    editor_form: Option<CitationForm>,
    document_format: Option<String>,
    explicit_library: bool,
}

/// What settings choose for the picker, read at each opening and after each
/// settings change.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerChoices {
    /// Each command's keys; a command missing here has its default keys.
    pub keys: std::collections::BTreeMap<PickerActionId, Vec<crate::keys::Binding>>,
    /// The Reader's keys, which the keyboard guide lists.
    pub reader_keys: Vec<crate::preview::contract::PreviewShortcut>,
    pub text_size: settings_contract::TextSize,
    pub picker_size: settings_contract::PickerSize,
    pub details: RowDetails,
    pub commands_in_search: bool,
    /// Offer "add page" in every citation without a page, not only where one is likely wanted.
    pub always_add_page: bool,
    pub remember_search: bool,
    pub citation_locale: Option<String>,
    /// A copied reference leaves its italics behind.
    pub plain_references: bool,
    pub word_fields: bool,
    pub show_tips: bool,
}

impl Default for PickerChoices {
    fn default() -> Self {
        Self {
            keys: Default::default(),
            reader_keys: crate::keys::preview_shortcuts(&Default::default(), crate::SYSTEM),
            text_size: Default::default(),
            picker_size: Default::default(),
            details: RowDetails::default(),
            commands_in_search: settings::DEFAULTS.commands_in_search,
            always_add_page: settings::DEFAULTS.always_add_page,
            remember_search: settings::DEFAULTS.remember_search,
            citation_locale: None,
            plain_references: false,
            word_fields: settings::DEFAULTS.word_fields,
            show_tips: settings::DEFAULTS.show_tips,
        }
    }
}

/// Which details a result row shows beside its title. Rows keep every
/// fact for Peek, search and screen readers; only the shown lines change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowDetails {
    pub authors: bool,
    pub year: bool,
    pub venue: bool,
    pub citekey: bool,
    pub doi: bool,
    pub tags: bool,
    /// Small rows leave the venue out. Large ones say what the paper is about.
    pub size: settings_contract::Density,
}

impl Default for RowDetails {
    fn default() -> Self {
        Self {
            authors: settings::DEFAULTS.row_authors,
            year: settings::DEFAULTS.row_year,
            venue: settings::DEFAULTS.row_venue,
            citekey: settings::DEFAULTS.row_citekey,
            doi: settings::DEFAULTS.row_doi,
            tags: settings::DEFAULTS.row_tags,
            size: settings::DEFAULTS.density,
        }
    }
}

impl PickerOpening {
    fn searchable(&self) -> bool {
        self.ready() || self.loading()
    }

    fn loading(&self) -> bool {
        self.library
            .as_ref()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Loading)
    }

    pub fn ready(&self) -> bool {
        self.library
            .as_ref()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Ready)
    }
}

/// Keep the last read citable and offer the recovery for this source.
fn refresh_failed(language: Language, reason: Option<ErrorReason>) -> PickerStatus {
    let (cause, message, fix) = match reason {
        Some(ErrorReason::MissingFile) => (
            PickerProblemKind::LibraryMissing,
            "picker-library-gone",
            PickerFix::LocateLibrary,
        ),
        Some(ErrorReason::ZoteroUpdateNeeded) => (
            PickerProblemKind::LibraryRefreshFailed,
            "reason-zotero-update-needed",
            PickerFix::OpenZotero,
        ),
        Some(ErrorReason::ZoteroNeedsOpening) => (
            PickerProblemKind::LibraryRefreshFailed,
            "picker-zotero-closed",
            PickerFix::OpenZotero,
        ),
        _ => (
            PickerProblemKind::LibraryRefreshFailed,
            "app-library-not-refreshed",
            PickerFix::ReloadLibrary,
        ),
    };
    problem_status(language, cause, message, None, Some(fix), None)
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
        text: crate::catalogue::say(language, message, args),
        fix,
        item,
        occurrence: None,
    }
}

/// One reference as typed: the search, and the prefix and locator read around it.
#[derive(Clone, PartialEq)]
pub(crate) struct PickerSegment {
    pub complete: bool,
    /// The highlight on the chosen row of a finished segment, separate from typed details.
    pub proposed: Option<Locator>,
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

/// A highlight's page label as a locator, unless it is no page to cite.
fn page_locator(label: &str) -> Option<Locator> {
    let fits = !label.trim().is_empty()
        && label.len() <= ibis_core::locator::MAX_LOCATOR_LEN
        && !label.chars().any(char::is_control);
    fits.then(|| Locator {
        term: LocatorTerm::Page,
        value: label.to_owned(),
    })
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
) -> (String, Vec<String>, Option<String>) {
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
        return (full, choices, Some(site.to_owned()));
    }
    let names = authors
        .iter()
        .map(|author| author.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let full = join(&names, date, venue);
    let first = authors.first();
    let and_others = first.map_or_else(String::new, |author| {
        crate::catalogue::say(language, "picker-native-author-others", &[("author", &author.short)])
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
    (full, choices, (!main.is_empty()).then(|| main.clone()))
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

pub(crate) fn row(item: &SnapshotObject, language: Language, details: RowDetails) -> Option<PickerRow> {
    let LibraryObject::Record(record) = &item.object else {
        return None;
    };
    let mut summary = record.full_summary();
    for author in summary.authors.iter_mut().filter(|author| author.others) {
        let label = crate::catalogue::say(language, "row-et-al", &[]);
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
                .map(|date| crate::catalogue::say(language, "picker-native-read-date", &[("date", &date)]))
        })
    } else {
        summary.year.clone()
    }
    .filter(|_| details.year);
    // A web page's site stands where a venue would, so the venue switch hides both.
    let (venue, site) = if details.venue && details.size != settings_contract::Density::Small {
        (venue, site)
    } else {
        (None, None)
    };
    let authors = if details.authors {
        summary.authors.as_slice()
    } else {
        &[]
    };
    let (mut full_byline, mut bylines, people) = bylines(authors, date_text.as_deref(), venue, site, language);
    let kind_label = if item_type == "article-journal" {
        crate::catalogue::say(language, "picker-native-journal-article", &[])
    } else {
        let short = crate::catalogue::say(language, "row-item-type", &[("type", item_type)]);
        if short.is_empty() {
            crate::catalogue::say(language, "picker-native-other-reference", &[])
        } else {
            short
        }
    };
    let citation_key = record.citation_key().ok().flatten().map(str::to_owned);
    let metadata = [
        citation_key.clone().filter(|_| details.citekey),
        details.doi.then(|| csl_text(csl, "DOI")).flatten(),
        details.tags.then(|| csl_text(csl, "keyword")).flatten(),
    ]
    .into_iter()
    .flatten()
    .filter(|text| !text.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    if !metadata.is_empty() {
        let with_metadata = |byline: &str| {
            if byline.is_empty() {
                metadata.clone()
            } else {
                format!("{byline} · {metadata}")
            }
        };
        full_byline = with_metadata(&full_byline);
        let mut choices = bylines.iter().map(|line| with_metadata(line)).collect::<Vec<_>>();
        choices.push(metadata.clone());
        choices.extend(bylines);
        bylines = choices;
    }
    // Keep people and date ahead of expendable detail. A search hit can
    // replace that last part with evidence without parsing a display string.
    let tail = [
        venue,
        matches!(item_type, "dataset" | "software").then_some(kind_label.as_str()),
        (!metadata.is_empty()).then_some(metadata.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let line_parts = [(people, 1), (date_text.clone(), 2), (Some(tail), 0)]
        .into_iter()
        .filter_map(|(text, priority)| {
            Some(PickerLinePart {
                text: text.filter(|s| !s.is_empty())?,
                priority,
            })
        })
        .collect();
    let title = summary
        .title
        .filter(|title| !title.trim().is_empty())
        .or_else(|| citation_key.clone())
        .or_else(|| {
            let key = record.id.key.strip_prefix("record:").unwrap_or(&record.id.key);
            (!key.is_empty()).then(|| key.to_owned())
        })
        .unwrap_or_else(|| crate::catalogue::say(language, "picker-native-untitled", &[]));
    let about = (details.size == settings_contract::Density::Large)
        .then(|| crate::preview::opening(csl.get("abstract")?.as_str()?))
        .flatten();
    Some(PickerRow {
        marks: Vec::new(),
        about,
        line_parts,
        id: record.id.clone(),
        cite: item.fingerprints.cite.clone(),
        title,
        first_author: summary.authors.first().map(|author| author.short.clone()),
        author_count: summary.authors.len(),
        citation: None,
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
        sentence: None,
        command: None,
        flag: None,
    })
}

fn search_row(
    engine: &Engine,
    query: &ibis_core::search::query::QueryExplanation,
    hit: &crate::service::SearchHit,
    status: Option<&crate::online::status::Status>,
    zotero: Option<&ibis_sources::zotero_source::ZoteroReading>,
    language: Language,
    details: RowDetails,
) -> Option<PickerRow> {
    let mut row = row(&hit.item, language, details)?;
    let hidden = hit.matched.contains(&ibis_core::search::MatchField::Author) && hidden_author_match(&row, query);
    let collection = hit
        .matched
        .contains(&ibis_core::search::MatchField::Collection)
        .then(|| engine.collection_found(&row.id, query))
        .flatten();
    row.match_reasons = match_reasons(
        &hit.matched,
        hit.highlight.as_ref(),
        hit.typo,
        hit.partial.then_some(hit.clues.as_slice()),
        hidden,
        collection.as_deref(),
        language,
    );
    row.sentence = hit.said.as_ref().map(|said| sentence(said, language));
    // Keep the missing search clues visible even in a compact row.
    let missing = hit.partial && hit.clues.iter().any(|clue| !clue.matched);
    show_match(&mut row, missing);
    if let LibraryObject::Record(record) = &hit.item.object {
        let retracted = zotero.is_some_and(|zotero| zotero.retracted(&record.id));
        row.flag = flag(status, record, retracted, language).map(|(flag, _)| flag);
    }
    Some(row)
}

fn show_match(row: &mut PickerRow, missing: bool) {
    let tail = match &row.sentence {
        Some(sentence) => sentence.place.clone(),
        None => row.match_reasons[usize::from(missing)..].join(" · "),
    };
    if missing || !tail.is_empty() {
        row.line_parts.retain(|part| part.priority != 0);
    }
    if missing {
        row.line_parts.push(PickerLinePart {
            text: row.match_reasons[0].clone(),
            priority: 3,
        });
    }
    if !tail.is_empty() {
        row.line_parts.push(PickerLinePart {
            text: tail,
            priority: 0,
        });
    }
}

fn highlight_page(hit: &crate::service::SearchHit) -> Option<Locator> {
    page_locator(hit.highlight.as_ref()?.certain.as_deref()?)
}

/// Several words that stand together on a page as they were typed or selected: fewer are a subject.
fn is_quotation(said: &ibis_core::search::Said) -> bool {
    use ibis_core::search::{MatchField, PassageFit};
    const WORDS: usize = 4;
    let found = said.place.found.iter();
    let words = found.map(|at| {
        let words: String = said.text.chars().skip(at.start).take(at.len()).collect();
        words.split_whitespace().count()
    });
    matches!(said.field, MatchField::Highlight | MatchField::Attachment)
        && said.place.fit != PassageFit::Apart
        && words.sum::<usize>() >= WORDS
}

fn sentence(said: &ibis_core::search::Said, language: Language) -> PickerSentence {
    use ibis_core::search::MatchField;
    let field = match (said.field, &said.page) {
        (MatchField::Highlight, Some(_)) => "page",
        (MatchField::Highlight, None) => "highlight",
        (MatchField::Note, _) => "note",
        (MatchField::Abstract, _) => "abstract",
        _ => "attachment",
    };
    let args = [("field", field), ("page", said.page.as_deref().unwrap_or(""))];
    PickerSentence {
        words: crate::preview::said(said),
        place: crate::catalogue::say(language, "picker-sentence-place", &args),
    }
}

/// The flag the last recent online check puts on `record`, and the page its
/// action opens: a retraction or correction notice before a dead link.
/// `zotero_retracted` is Zotero's own retraction mark, shown when Crossref
/// has said nothing recent, so the flag works offline too.
pub(crate) fn flag(
    status: Option<&crate::online::status::Status>,
    record: &ibis_core::contract::Record,
    zotero_retracted: bool,
    language: Language,
) -> Option<(PickerRowFlag, Option<String>)> {
    use crate::online::UpdateKind::*;
    let open = |label: &str, url: String| {
        let command = PickerRowCommand {
            id: PickerRowAction::OpenFlagged,
            label: crate::catalogue::say(language, label, &[]),
        };
        (Some(command), Some(url))
    };
    let doi = ibis_core::identifier::record_doi(record);
    let updates = doi
        .as_deref()
        .zip(status)
        .and_then(|(doi, status)| crate::online::status::updates(status, doi))
        .unwrap_or_default();
    let reinstated = updates.iter().any(|u| !u.is_notice && u.kind == Reinstated);
    let update = updates
        .into_iter()
        .filter(|update| !update.is_notice && update.kind != Reinstated)
        .filter(|update| !reinstated || !matches!(update.kind, Retracted | Withdrawn | PartiallyRetracted))
        .min_by_key(|update| {
            [Retracted, Withdrawn, PartiallyRetracted, Concern, Corrected]
                .iter()
                .position(|kind| *kind == update.kind)
        });
    if let Some(update) = update {
        let (kind, title) = match update.kind {
            Retracted => (PickerRowFlagKind::Retraction, "picker-flag-retracted"),
            Withdrawn => (PickerRowFlagKind::Retraction, "picker-flag-withdrawn"),
            PartiallyRetracted => (PickerRowFlagKind::Retraction, "picker-flag-partial"),
            Concern => (PickerRowFlagKind::Retraction, "picker-flag-concern"),
            Corrected | Reinstated => (PickerRowFlagKind::Correction, "picker-flag-corrected"),
        };
        let (action, url) = match (&update.related_doi, &doi) {
            (Some(notice), _) => open("picker-flag-open-notice", format!("https://doi.org/{notice}")),
            (None, Some(doi)) => open("picker-flag-open-doi", format!("https://doi.org/{doi}")),
            (None, None) => (None, None),
        };
        let flag = PickerRowFlag {
            kind,
            title: crate::catalogue::say(language, title, &[]),
            line: crate::catalogue::say(language, "picker-flag-update-line", &[]),
            action,
        };
        return Some((flag, url));
    }
    if zotero_retracted {
        let (action, url) = match &doi {
            Some(doi) => open("picker-flag-open-doi", format!("https://doi.org/{doi}")),
            None => (None, None),
        };
        let flag = PickerRowFlag {
            kind: PickerRowFlagKind::Retraction,
            title: crate::catalogue::say(language, "picker-flag-retracted", &[]),
            line: crate::catalogue::say(language, "picker-flag-zotero-line", &[]),
            action,
        };
        return Some((flag, url));
    }
    if record
        .csl
        .get("title")
        .and_then(serde_json::Value::as_str)
        .is_some_and(crate::online::lookup_input::identifier_title)
    {
        return Some((
            PickerRowFlag {
                kind: PickerRowFlagKind::Unfinished,
                title: crate::catalogue::say(language, "picker-flag-unfinished", &[]),
                line: crate::catalogue::say(language, "picker-flag-needs-title", &[]),
                action: None,
            },
            None,
        ));
    }
    if !crate::resting::offered(crate::resting::Resting::LinkChecks) {
        return None;
    }
    let link = record
        .csl
        .get("URL")
        .and_then(serde_json::Value::as_str)
        .and_then(|url| crate::online::status::dead_link(status?, url))?;
    let (action, url) = link
        .snapshot_url
        .clone()
        .map_or((None, None), |snapshot| open("picker-flag-open-archive", snapshot));
    let line = if action.is_some() {
        "picker-flag-archived-line"
    } else {
        "picker-flag-dead-link-line"
    };
    let flag = PickerRowFlag {
        kind: PickerRowFlagKind::DeadLink,
        title: crate::catalogue::say(language, "picker-flag-dead-link", &[]),
        line: crate::catalogue::say(language, line, &[]),
        action,
    };
    Some((flag, url))
}

pub(crate) fn search_display(
    item: &SnapshotObject,
    hit: &ibis_core::search::RecordHit<'_>,
    language: Language,
) -> Option<crate::service::SearchDisplay> {
    let row = row(item, language, RowDetails::default())?;
    Some(crate::service::SearchDisplay {
        title: row.title,
        byline: row.full_byline,
        match_reasons: match_reasons(
            &hit.matched,
            hit.highlight.as_ref(),
            hit.typo,
            hit.partial.then_some(hit.clues.as_slice()),
            false,
            None,
            language,
        ),
    })
}

/// How many pages a row names before it stops.
const PAGES_NAMED: usize = 4;

fn hidden_author_match(row: &PickerRow, query: &ibis_core::search::query::QueryExplanation) -> bool {
    use ibis_core::search::normalize;
    let byline = normalize(row.bylines.first().map_or("", String::as_str));
    let authors = normalize(&row.authors.join(" "));
    query
        .terms
        .iter()
        .filter(|term| !term.negated && matches!(term.field.as_deref(), None | Some("author")))
        .any(|term| {
            normalize(&term.value)
                .split_whitespace()
                .any(|word| authors.contains(word) && !byline.contains(word))
        })
}

/// The words typed that a closest match has, or those it lacks, as one reason.
fn clue_reason(clues: &[ibis_core::search::Clue], matched: bool, language: Language) -> Option<String> {
    use crate::catalogue::say;
    let words = clues
        .iter()
        .filter(|clue| clue.matched == matched)
        .map(|clue| say(language, "picker-clue", &[("clue", &clue.text)]))
        .reduce(|before, clue| say(language, "picker-clue-list", &[("before", &before), ("clue", &clue)]))?;
    let id = if matched {
        "picker-clues-matched"
    } else {
        "picker-clues-missing"
    };
    Some(say(language, id, &[("clues", &words)]))
}

/// `closest` holds the words typed when the record matches only some of them.
fn match_reasons(
    matched: &[ibis_core::search::MatchField],
    highlight: Option<&ibis_core::search::HighlightPages>,
    typo: bool,
    closest: Option<&[ibis_core::search::Clue]>,
    hidden_author: bool,
    collection: Option<&str>,
    language: Language,
) -> Vec<String> {
    use ibis_core::search::MatchField::*;

    let mut reasons = Vec::new();
    if let Some(clues) = closest {
        if let Some(missing) = clue_reason(clues, false, language) {
            reasons.push(missing);
            reasons.extend(clue_reason(clues, true, language));
        } else {
            reasons.push(crate::catalogue::say(language, "picker-closest-match", &[]));
        }
    } else if typo {
        reasons.push(crate::catalogue::say(language, "picker-spelling-match", &[]));
    }
    if let Some(highlight) = highlight {
        let mut pages = highlight
            .known
            .iter()
            .take(PAGES_NAMED)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if highlight.known.len() > PAGES_NAMED {
            pages.push('…');
        }
        let found = match highlight.known.len() {
            0 => "no-page",
            1 => "one-page",
            _ => "pages",
        };
        let args = [("found", found), ("pages", &pages)];
        reasons.push(crate::catalogue::say(language, "picker-matched-highlight", &args));
        return reasons;
    }
    let visible = matched.iter().any(|field| matches!(field, Title | Author));
    let field = if matched.contains(&Attachment) {
        Some("attachment")
    } else if hidden_author {
        Some("author")
    } else if visible {
        None
    } else {
        // The type is a weak reason ("journal" also names a journal article):
        // any other field the term hit explains the row better.
        match matched.iter().find(|field| **field != ItemType).or(matched.first()) {
            Some(Citekey) => Some("citekey"),
            Some(Year) => Some("year"),
            Some(Doi) => Some("doi"),
            Some(Keyword) => Some("keyword"),
            Some(Container) => Some("container"),
            Some(Abstract) => Some("abstract"),
            Some(Identifier) => Some("identifier"),
            Some(Publisher) => Some("publisher"),
            Some(Collection) => Some("collection"),
            Some(ItemType) => Some("type"),
            Some(Note) => Some("note"),
            _ => None,
        }
    };
    if let (Some("collection"), Some(name)) = (field, collection) {
        reasons.push(crate::catalogue::say(
            language,
            "picker-matched-collection",
            &[("name", name)],
        ));
    } else if let Some(field) = field {
        reasons.push(crate::catalogue::say(
            language,
            "picker-matched-in",
            &[("field", field)],
        ));
    }
    reasons
}

fn source_status(health: health::SourceHealth, language: Language) -> Vec<PickerStatus> {
    // One Zotero installation serves the personal library and every group.
    let mut update_shown = false;
    let mut warnings = Some(health.entries_to_check());
    health
        .findings
        .into_iter()
        .filter_map(|finding| {
            let (cause, text, fix) = match finding {
                health::SourceFinding::RefreshFailed { reason, .. } => {
                    if reason == Some(ErrorReason::ZoteroUpdateNeeded) {
                        if update_shown {
                            return None;
                        }
                        update_shown = true;
                    }
                    let status = refresh_failed(language, reason);
                    (status.cause, status.text, status.fix)
                }
                health::SourceFinding::SourceWarnings { .. } => (
                    PickerProblemKind::LibraryWarnings,
                    health::entries_to_check(language, warnings.take().filter(|count| *count > 0)?),
                    None,
                ),
            };
            Some(PickerStatus {
                kind: PickerStatusKind::Library,
                cause,
                subject: None,
                text,
                fix,
                item: None,
                occurrence: None,
            })
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct SearchPresentation<'a> {
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    details: RowDetails,
    sort: PickerSort,
    context: recents::learning::Context<'a>,
    /// The search's references, with the rows the person moved to.
    typed: &'a [session::Typed],
}

impl From<RowDetails> for SearchPresentation<'_> {
    fn from(details: RowDetails) -> Self {
        Self {
            details,
            ..Default::default()
        }
    }
}

/// The references in a search, each with the spaces around it.
fn pieces(typed: &str) -> Vec<&str> {
    let whole = typed.trim();
    if ibis_core::identifier::parse_query(whole).is_some() {
        vec![whole]
    } else {
        // Keep the final space, which ends a tag prefix.
        ibis_core::search::query::split(typed, |ch| ch == ';').collect()
    }
}

/// A coverage note can last as long as a scanned page is in the library.
/// Keep the warning about this particular query in front of it.
fn search_hint(result: &mut crate::service::SearchResult, language: Language) -> Option<String> {
    let warning = held_twice(result, language).or_else(|| {
        let issue = result.ignored.first()?;
        if result.has_completions
            && result.ignored.len() == 1
            && matches!(issue.reason, ibis_core::search::query::QueryIssueKind::MissingValue)
        {
            return None;
        }
        Some(format!(
            "{} “{}”",
            issue.message(),
            issue.token.chars().take(80).collect::<String>()
        ))
    });
    match (warning, result.hint.take()) {
        (Some(warning), Some(line)) => Some(format!("{warning} · {line}")),
        (warning, line) => warning.or(line),
    }
}

/// That a library holds twice what a pasted DOI or key names. The same paper in
/// two libraries, such as Zotero and a project's file, is no fault.
fn held_twice(result: &crate::service::SearchResult, language: Language) -> Option<String> {
    let repeated = &result.list.as_ref()?.repeated;
    let records = || result.hits.iter().filter_map(|hit| hit.item.object.as_record());
    let twice = records().filter(|one| repeated.contains(&one.id)).find(|one| {
        let paper = Description::of(&one.csl);
        records()
            .take_while(|other| other.id != one.id)
            .any(|other| other.id.library == one.id.library && Description::of(&other.csl).likely(&paper))
    })?;
    let title = twice.summary().title.unwrap_or_default();
    Some(crate::catalogue::say(language, "home-twice", &[("title", &title)]))
}

fn locator_labels(language: Language) -> Vec<(String, LocatorTerm)> {
    if language == Language::English {
        Vec::new()
    } else {
        LocatorTerm::ALL
            .into_iter()
            .map(|term| {
                (
                    crate::catalogue::say(language, &catalogue::id("locator", term), &[]),
                    term,
                )
            })
            .collect()
    }
}

/// One search as typed: `;` separates references, and each reads its own
/// signal and locator (`see vale 417; okafor`). Only the last is listed.
pub(crate) fn search(
    engine: &Engine,
    typed: &str,
    recent: &[ItemRef],
    language: Language,
    presentation: SearchPresentation<'_>,
    cancel: &Cancellation,
) -> Result<PickerSearchResult, EngineError> {
    let SearchPresentation {
        wake,
        details,
        sort,
        context,
        typed: chosen,
    } = presentation;
    if typed.len() > 64 * 1024 {
        return Err(ErrorCode::BadInput.into());
    }
    let mut pieces = pieces(typed);
    if pieces.len() > crate::MAX_CITATION_ITEMS + 1 {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let query = pieces.pop().unwrap_or_default();
    let mut segments = Vec::new();
    let mut status = Vec::new();
    let labels = locator_labels(language);
    let search = |query: &str, sort, only| {
        engine.search_with_sort(
            &crate::request::SearchRequest {
                display: None,
                context: None,
                query: query.to_owned(),
                limit: 50,
                libraries: None,
                tag: None,
                collection: None,
                interpret_locator: true,
            },
            &labels,
            cancel,
            crate::service::SearchTurn {
                sort,
                context,
                only,
                sentences: true,
                ..Default::default()
            },
        )
    };
    let search_one = |query: &str, sort| search(query, sort, None);
    // One DOI or key gives one citation: of several references that have it, one is chosen.
    let choice = |result: &crate::service::SearchResult| {
        let list = result.list.as_ref();
        list.is_some_and(|list| list.alone) && result.hits.len() > 1
    };
    let repeated = |result: &crate::service::SearchResult, hit: &crate::service::SearchHit| {
        let list = result.list.as_ref();
        list.is_some_and(|list| list.repeated.contains(hit.item.object.id()))
    };
    let segment = |complete, result: &crate::service::SearchResult| {
        let read = result.shorthand.as_ref();
        let best = result.hits.first().filter(|hit| {
            !hit.matched.iter().any(|field| {
                matches!(
                    field,
                    ibis_core::search::MatchField::Note
                        | ibis_core::search::MatchField::Attachment
                        | ibis_core::search::MatchField::Highlight
                )
            }) && crate::service::decisive(
                hit.score,
                hit.partial,
                hit.typo,
                (result.hits[1..].iter().find(|next| !repeated(result, next))).map(|next| next.score),
            )
        });
        let list = result.list.as_ref().filter(|_| !choice(result)).map(|_| {
            result
                .hits
                .iter()
                .filter(|hit| !repeated(result, hit))
                .filter_map(|hit| row(&hit.item, language, details))
                .collect::<Vec<_>>()
        });
        let row = best.and_then(|hit| row(&hit.item, language, details));
        let missing = result.list.as_ref().and_then(|list| list.missing.first().cloned());
        PickerSegment {
            complete,
            // A decisive title can carry its page across a semicolon. A
            // highlight-only match still needs an explicit choice below.
            proposed: best
                .filter(|_| complete && result.list.is_none())
                .and_then(highlight_page),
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
    for (index, piece) in pieces.into_iter().map(str::trim).enumerate() {
        if piece.is_empty() {
            continue;
        }
        let (found, _) = search_one(piece, PickerSort::Relevance)?;
        let mut finished = segment(true, &found);
        // A row the person moved to is what they cite, not the best match for its words.
        // A pasted list cites every reference it names.
        if finished.list.is_none()
            && let Some(picked) = chosen.get(index).and_then(session::Typed::selected_item)
        {
            let among = |hits: &[crate::service::SearchHit]| {
                let hit = hits.iter().find(|hit| hit.item.object.id() == picked)?;
                Some((row(&hit.item, language, details)?, highlight_page(hit)))
            };
            // A list sorted another way can offer a row far down this one.
            let row = match among(&found.hits) {
                None if found.hits.len() == 50 => among(&search(piece, PickerSort::Relevance, Some(picked))?.0.hits),
                row => row,
            };
            // One that left the library is asked for again: no other match may take its place unseen.
            let gone = row.is_none() && engine.snapshot()?.get(picked).is_none();
            if row.is_some() || gone {
                finished.unresolved = row.is_none();
                let (selected, page) = row.unzip();
                finished.row = selected;
                finished.proposed = page.flatten();
            }
        }
        if let Some(typing) = chosen.get(index)
            && finished.row.as_ref().is_some_and(|row| !typing.accepts_row(row))
        {
            finished.row = None;
            finished.unresolved = true;
        }
        if finished.unresolved && status.is_empty() {
            status.push(blocking(&unmatched(piece, &found), &found));
        }
        segments.push(finished);
    }
    let mut generation = None;
    let mut empty_search = None;
    let mut hint = None;
    let mut passage_query = None;
    let mut words = query.to_owned();
    let mut evidence = Evidence::default();
    let mut hidden = None;
    let mut near = false;
    let mut sample = None;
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
            word: None,
            more: None,
            heading: false,
            kind,
            title: None,
            rows: items
                .into_iter()
                .filter_map(|(item, _)| row(item, language, details))
                .collect(),
        })
        .collect();
        (sections, None, health::SourceHealth::of(&libraries))
    } else {
        let (mut result, mut total) = search_one(query, sort)?;
        generation = Some(result.text_generation);
        if result.list.is_none() && result.hits.first().is_none_or(|hit| hit.partial) {
            let start = query.as_ptr() as usize - typed.as_ptr() as usize;
            hidden = filters::hidden(engine, language, typed, start, query, |words| {
                let (found, count) = search_one(words, PickerSort::Relevance)?;
                let whole = found.list.is_none() && found.hits.first().is_some_and(|hit| !hit.partial);
                Ok(if whole { count } else { 0 })
            })?;
            // A full match outside the filters is likelier meant than a part of one inside.
            if hidden.is_some() {
                result.hits.clear();
                total = 0;
            }
        }
        // What a filter hides is likelier meant than a passage that sounds alike.
        if segments.is_empty() && hidden.is_none() {
            passage_query = result.passage_query(query);
        }
        if let Some(read) = &result.shorthand {
            words.clone_from(&read.search);
        }
        if result.hits.is_empty() {
            empty_search = crate::no_matches_unread(&result.unread, language);
        }
        hint = search_hint(&mut result, language);
        // Sorting changes the list order, not the evidence used to decide
        // whether Return can cite a result the person has yet to choose.
        let current = if sort == PickerSort::Relevance || result.list.is_some() {
            segment(false, &result)
        } else {
            segment(false, &search_one(query, PickerSort::Relevance)?.0)
        };
        // With nothing found at all, the empty list says so and offers what to do.
        if current.unresolved && status.is_empty() && !result.hits.is_empty() {
            status.push(blocking(&unmatched(query, &result), &result));
        }
        segments.push(current);
        let kind = if result.list.is_some() && !choice(&result) {
            PickerSectionKind::Pasted
        } else if result.hits.first().is_some_and(|hit| hit.partial) {
            PickerSectionKind::Closest
        } else {
            PickerSectionKind::Best
        };
        for hit in &result.hits {
            evidence.remember(hit, result.list.is_some());
        }
        let flags = engine.online_status();
        let zotero = engine.zotero_reading_now();
        let draw = |result: &crate::service::SearchResult, hit: &crate::service::SearchHit| {
            search_row(
                engine,
                &result.parsed_query,
                hit,
                flags.as_deref(),
                zotero.as_ref(),
                language,
                details,
            )
        };
        // An unfinished filter still offers local completions. A single missing
        // identifier gets the lookup row, while a list keeps its own review.
        near = hidden.is_none()
            && !result
                .ignored
                .iter()
                .any(|issue| matches!(issue.reason, ibis_core::search::query::QueryIssueKind::MissingValue))
            && result
                .list
                .as_ref()
                .is_none_or(|list| list.alone && result.hits.is_empty())
            && result.hits.iter().all(|hit| hit.partial || hit.typo);
        // A paper with two of the words is likelier meant than one with either alone.
        let together = near && result.hits.first().is_some_and(near::together);
        let picked = chosen.last().and_then(|typed| typed.picked.as_ref());
        if near && !together && result.hits.first().is_none_or(|hit| hit.partial) {
            sample = near::request(&words, &result, picked);
        }
        {
            let mut rows: Vec<_> = result.hits.iter().filter_map(|hit| draw(&result, hit)).collect();
            if together {
                near::limit(&mut rows, near::ROWS, picked);
            }
            (
                vec![PickerSection {
                    word: None,
                    more: None,
                    heading: false,
                    kind,
                    // A sorted list says how it is sorted, rather than "Best matches".
                    title: (kind == PickerSectionKind::Best && sort != PickerSort::Relevance).then(|| {
                        let order = catalogue::say(
                            language,
                            match sort {
                                PickerSort::Relevance => "picker-sort-relevance",
                                PickerSort::Year => "picker-sort-year",
                                PickerSort::DateAdded => "picker-sort-date-added",
                            },
                            &[],
                        );
                        catalogue::say(language, "picker-sorted-by", &[("order", &order)])
                    }),
                    rows,
                }],
                (!together).then_some(total),
                result.source_health,
            )
        }
    };
    status.extend(source_status(health, language));
    let mut found = PickerSearchResult {
        sample: None,
        near,
        generation,
        sections,
        passage_query,
        empty_search,
        hint,
        count_label: total.and_then(|count| catalogue::count_in(language, "picker-result-count", count)),
        status,
        segments,
        words,
        evidence,
        hidden,
    };
    if let Some(request) = sample {
        if let Some(wake) = wake {
            found.sample = near::Work::start(engine.clone(), request, language, details, sort, wake);
        } else {
            request.read(engine, language, details, sort, cancel)?.apply(&mut found);
        }
    }
    Ok(found)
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
    }
}

struct RenderedPreview {
    shown: PickerPreviewResult,
    bibliography: Option<Bibliography>,
}

#[derive(Clone)]
struct Bibliography {
    content: PickerPeekText,
    html: Option<String>,
    rtf: Option<String>,
}

/// Reference entries this session already rendered. Moving the highlight back
/// to a row, or typing back to an earlier query, shows the same entry, and an
/// entry carries no delivery ticket, so it is drawn once. The key holds every
/// input the entry reads; a record's cite fingerprint changes with its fields.
#[derive(Default)]
pub(crate) struct Entries(std::collections::HashMap<EntryKey, Option<Bibliography>>);

type EntryKey = (
    Vec<(ItemRef, String)>,
    String,
    bool,
    Option<String>,
    Language,
    Option<usize>,
);

impl Entries {
    const KEPT: usize = 64;

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

/// Render the citation the person would deliver, as one ticket.
fn preview(
    engine: &Engine,
    rendered: &mut Entries,
    entries: &[PickerEntry],
    draft: Draft,
    format: &str,
    language: Language,
    lookup: Option<&Arc<Snapshot>>,
) -> Result<RenderedPreview, PickerStatus> {
    let keep_order = draft.keep_order;
    let output_locale = draft.output_locale.clone();
    let result = engine
        .citations()
        .preview_with_lookup(SessionId::PICKER, draft, lookup.cloned(), Cancellation::default())
        .and_then(|work| work.run());
    let status = |problem: Problem| {
        use PickerProblemKind as P;
        let (cause, fix) = match problem.info.recovery() {
            _ if problem.info.message.id == "problem-missing-key" => (P::NoCitationKey, Some(PickerFix::ChooseFormat)),
            Recovery::ChooseOutput | Recovery::ChooseStyle => (P::FormatUnavailable, Some(PickerFix::ChooseFormat)),
            Recovery::EditLocator => (P::InvalidLocator, Some(PickerFix::EditLocator)),
            Recovery::ChooseForm | Recovery::EditCitation => (P::InvalidCitation, Some(PickerFix::EditCitation)),
            _ => (P::InvalidCitation, None),
        };
        let occurrence = problem
            .info
            .citation_index
            .and_then(|index| entries.get(index))
            .and_then(|entry| entry.edit_target.occurrence);
        let item = problem.info.item.map(|item| *item);
        PickerStatus {
            kind: PickerStatusKind::Citation,
            cause,
            subject: item
                .as_ref()
                .and_then(|id| entries.iter().find(|entry| entry.row.id == *id))
                .map(|entry| entry.row.title.clone()),
            text: native_message(language, &problem.info.message)
                .unwrap_or_else(|| crate::catalogue::say(language, "picker-native-citation-unavailable", &[])),
            fix,
            item,
            occurrence,
        }
    };
    let result = result.map_err(|error| status(error.problem()))?;
    if let Some(failure) = result.failure {
        return Err(status(failure));
    }
    let prepared = engine
        .citations()
        .prepared(SessionId::PICKER, &result.ticket, &result.content_hash)
        .ok();
    let clipboard = prepared
        .as_ref()
        .and_then(|citation| citation.result().copy_content(entries.len()));
    // Numbered styles already rendered the entries as the primary output.
    // Keep them for delivery without drawing the same preview twice.
    let bibliography = if let Some(citation) = prepared.as_ref()
        && citation.result().notices.contains(&Notice::ReferenceEntry)
    {
        Bibliography::from_result(citation.result(), entries.len(), language)
    } else {
        bibliography(
            engine,
            rendered,
            entries.iter().map(|entry| &entry.row),
            format,
            keep_order,
            output_locale.as_deref(),
            language,
            lookup,
        )
    };
    let entry = bibliography.as_ref().filter(|entry| entry.content.text != result.text);
    Ok(RenderedPreview {
        shown: PickerPreviewResult {
            ticket: result.ticket,
            content_hash: result.content_hash,
            text: result.text,
            html: clipboard.and_then(|content| content.html).map(str::to_owned),
            rtf: clipboard.and_then(|content| content.rtf).map(str::to_owned),
            display: result.display,
            entry: entry.map(|entry| entry.content.clone()),
            warnings: result
                .warnings
                .into_iter()
                .map(|warning| PickerWarning {
                    item: warning.item,
                    text: catalogue::message_in(language, &warning.message, Audience::App),
                })
                .collect(),
        },
        bibliography,
    })
}

/// Render reference entries without replacing the session's delivery ticket.
#[allow(clippy::too_many_arguments)]
fn bibliography<'a>(
    engine: &Engine,
    entries: &mut Entries,
    rows: impl IntoIterator<Item = &'a PickerRow> + Clone,
    format: &str,
    keep_order: bool,
    output_locale: Option<&str>,
    language: Language,
    lookup: Option<&Arc<Snapshot>>,
) -> Option<Bibliography> {
    let key: EntryKey = (
        rows.clone()
            .into_iter()
            .map(|row| (row.id.clone(), row.cite.as_str().to_owned()))
            .collect(),
        format.to_owned(),
        keep_order,
        output_locale.map(str::to_owned),
        language,
        lookup.map(|snapshot| Arc::as_ptr(snapshot) as usize),
    );
    if let Some(entry) = entries.0.get(&key) {
        return entry.clone();
    }
    let entry = render_bibliography(engine, rows, format, keep_order, output_locale, language, lookup);
    if entries.0.len() >= Entries::KEPT {
        entries.0.clear();
    }
    entries.0.insert(key, entry.clone());
    entry
}

fn render_bibliography<'a>(
    engine: &Engine,
    rows: impl IntoIterator<Item = &'a PickerRow>,
    format: &str,
    keep_order: bool,
    output_locale: Option<&str>,
    language: Language,
    lookup: Option<&Arc<Snapshot>>,
) -> Option<Bibliography> {
    let output = outputs::find(format)?;
    if !matches!(output.output, OutputSpec::Csl { .. }) {
        return None;
    }
    let defaults = PickerDetails::default();
    let mut draft = citation_draft(rows.into_iter().map(|row| (row, &defaults)), format, keep_order);
    draft.form = CitationForm::BibliographyOnly;
    draft.output_locale = output_locale.map(str::to_owned);
    let count = draft.items.len();
    let request = crate::citations::draft_request(draft).ok()?;
    let prepared = engine
        .prepare_picker_citation(&request, lookup, &Cancellation::default())
        .ok()?;
    Bibliography::from_result(prepared.result(), count, language)
}

impl Bibliography {
    fn from_result(result: &CitationResult, count: usize, language: Language) -> Option<Self> {
        let content = result.copy_content(count)?;
        Some(Self {
            content: PickerPeekText {
                label: crate::catalogue::say(language, "picker-peek-entry", &[]),
                text: content.text.to_owned(),
                display: result.display.clone(),
                html: None,
                rtf: None,
            },
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
        })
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

#[cfg(test)]
pub(crate) mod tests;

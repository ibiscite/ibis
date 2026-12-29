//! What the native picker and the engine say to each other.
//! Shells decode these replies and send these requests; the engine answers
//! them. Each type reads back what it writes.
use super::citation::DisplayRun;
use super::preview::PreviewWords;
use super::settings::{Appearance, Density, OpeningPlacement, PickerSize, SearchIcon, TextSize, ZoteroPresence};
use super::{
    CitationForm, CitationItem, DisplayTree, DocumentEntry, Fingerprint, ItemRef, Language, LibraryKind, Locator,
    LocatorTerm,
};
use crate::destination::{AppPaste, CopyReason, FormatFrom, FormatKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerCapturePolicyRequest {
    pub app: String,
    pub identity: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerOpenRequest {
    /// An editor's request, received on the separate editor wait connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    pub file: Option<String>,
    /// A local document's display name and an opaque identity, if the shell knows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_document: Option<PickerHistoryDocument>,
    /// The one-use handoff from Writer's Add Citation command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writer_token: Option<String>,
    pub app: Option<String>,
    /// An opaque identifier for the lifetime of the picker app process.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_run: Option<String>,
    /// A digest of the program proved by the native capture.
    pub identity: Option<String>,
    pub site: Option<String>,
    pub language: Language,
    /// The native capture and its paste capability before the first reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation: Option<PickerPresentation>,
    #[serde(default)]
    pub reload: bool,
    /// Ask to recover a recent saved citation on a new connection, or
    /// continue the current citation on an existing connection.
    /// A summon can always resume a recently dismissed warm session.
    #[serde(default)]
    pub resume: bool,
    /// Whether this opens the window. By default a request to continue the
    /// draft refreshes the current window, and a request to start over opens it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summoned: Option<bool>,
    /// Answer typing and moving with the rows first, leaving the citation
    /// `preview_pending`. It follows as a `picker` change, so the shell must
    /// be subscribed. A client that wants every reply complete leaves it off.
    #[serde(default)]
    pub rows_first: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerHistoryDocument {
    pub name: String,
    pub identity: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerOpenResult {
    pub tray_library: TrayLibrary,
    /// Saved preference, independent of the active editor's delivery policy.
    pub tray_paste: Option<TrayPaste>,
    /// Stable from library/open to its ibis/libraryChanged completion. The
    /// picker state's own revision continues advancing as the person types.
    pub revision: u64,
    /// The same Welcome decision as settings/read, suppressed for explicit files.
    pub first_run: bool,
    /// The chosen library, if there is one.
    pub libraries: Vec<PickerLibrary>,
    pub status: Vec<PickerStatus>,
    pub format_scope: PickerFormatScope,
    pub formats: Vec<PickerFormat>,
    pub forms: Vec<PickerForm>,
    pub locators: Vec<PickerLocator>,
    /// Skip hidden controls. Leaving either end returns to search.
    pub details_tab_order: Vec<PickerDetailControl>,
    pub document_extensions: Vec<String>,
    pub manuscript_extensions: Vec<String>,
    pub library_extensions: Vec<String>,
    pub paste_enabled: bool,
    pub appearance: Appearance,
    pub accent: super::settings::Accent,
    pub density: Density,
    pub text_size: TextSize,
    pub preview_panel: bool,
    pub double_click_sends: bool,
    pub show_item_type: bool,
    pub picker_size: PickerSize,
    pub search_icon: SearchIcon,
    /// Where the picker opens on a display without a remembered move.
    pub picker_placement: OpeningPlacement,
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
    /// Still being read. A matching snapshot stays searchable until completion.
    Loading,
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
    /// Offer this choice only for the current citation, outside remembered formats.
    pub once_only: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormatPreviewRequest {
    pub id: String,
    /// The PickerState revision the shell is showing.
    pub revision: u64,
}

#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PickerFormatPreviewResult {
    /// Absent if this revision or citation is unavailable. No delivery ticket is issued.
    pub citation: Option<PickerPeekText>,
    pub entry: Option<PickerPeekText>,
    /// How a page in this format would show the citation and the entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<PickerFormatSample>,
}

/// An invented sentence around the citation, then the bibliography under its heading.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerFormatSample {
    /// The sentence before the citation, or before the note mark.
    pub before: String,
    /// The sentence's end after the citation.
    pub after: String,
    /// Notes styles: the citation is a footnote at the page's foot, marked by `mark`.
    pub note_mark: Option<String>,
    /// The bibliography's heading, such as "References", when there is an entry.
    pub heading: Option<String>,
    /// The entry's lines after the first are indented.
    pub hanging_indent: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormatMenuRequest {
    pub query: String,
    pub revision: u64,
    pub selection: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerFormatMenu {
    pub groups: Vec<PickerFormatGroup>,
    pub preferred_selection: Option<String>,
    pub remembered_format: Option<String>,
    pub remember_label: Option<String>,
    pub projects: Vec<String>,
    pub project_label: String,
    pub no_project_label: String,
    pub locales: Vec<super::settings::SettingsCatalogueOption>,
    pub locale_label: String,
    pub default_locale_label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerFormatGroup {
    pub label: String,
    pub formats: Vec<PickerFormatOption>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerFormatOption {
    pub id: String,
    pub name: String,
    pub pinned: bool,
    pub can_remember: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerWhyFormatRequest {
    pub revision: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerWhyFormat {
    pub title: String,
    pub reason: String,
    pub use_once_label: String,
    pub make_default_label: String,
    pub options: Vec<PickerWhyOption>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerWhyOption {
    pub name: String,
    pub label: String,
    pub text: Option<String>,
    pub use_once: Option<PickerUseOnce>,
    /// Replay this request to save the choice if its destination is still current.
    pub make_default: Option<PickerChangeFormatRequest>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerUseOnce {
    /// None returns to the chosen format for the destination.
    pub id: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDragRequest {
    pub revision: u64,
    /// A result row. Omit for the whole citation on the shelf.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerDragResult {
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPeekRequest {
    pub revision: u64,
    pub item: ItemRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_pdf: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerPeekSection {
    Key,
    Citation,
    Bibliography,
    Note,
    History,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPeek {
    /// A match in a note, abstract or highlight. PDF matches come from the opened page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence: Option<PickerSentence>,
    /// Menu order. Omit absent values, including history attached by the connection.
    pub menu: Vec<PickerPeekSection>,
    /// Abstract, publication details and identifiers when there is no paper to preview.
    pub publication: Vec<String>,
    /// The citation is rendering. The scoped Peek change carries the result.
    pub pending: bool,
    pub heading: String,
    pub citation: Option<PickerPeekText>,
    pub entry: Option<PickerPeekText>,
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<String>>,
}

/// The page last read in one previewed PDF, and how its printed pages run.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPdfPlace {
    /// Names this attachment across openings.
    pub key: Fingerprint,
    /// The PDF page last read, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The printed page minus the PDF page, learned from a number the person
    /// typed. Never sent when the PDF has page labels; a page whose printed
    /// number would fall below 1 has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<i32>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPdfPlaceRequest {
    /// The key of a PDF this connection previewed.
    pub key: Fingerprint,
    /// The PDF page being read, counted from 1.
    pub page: u32,
    /// The printed page the person typed last, if any since the previous request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printed: Option<PickerPrintedPage>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPrintedPage {
    /// The PDF page it was typed on, counted from 1.
    pub page: u32,
    /// As typed. Only whole numbers teach an offset.
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPeekText {
    pub label: String,
    pub text: String,
    pub display: DisplayTree,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtf: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerForm {
    pub form: CitationForm,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerDetailControl {
    LocatorKind,
    LocatorValue,
    Prefix,
    Suffix,
    ShowAs,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerLocator {
    pub term: LocatorTerm,
    pub name: String,
    pub short_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerSectionKind {
    Chosen,
    Best,
    Closest,
    CitedHere,
    RecentlyAdded,
    Pasted,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerSection {
    /// A heading that searches for one word, with its count at the other end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    pub kind: PickerSectionKind,
    /// A heading the engine words itself, such as a command group's name.
    /// Without one, shells name the section by its kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether a heading stands over the section: over every list of references,
    /// so typing never moves the first row, but not over Commands while the person types.
    #[serde(default)]
    pub heading: bool,
    pub rows: Vec<PickerRow>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerStatus {
    pub kind: PickerStatusKind,
    pub cause: PickerProblemKind,
    pub subject: Option<String>,
    pub text: String,
    pub fix: Option<PickerFix>,
    pub item: Option<ItemRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<u64>,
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
    FormatUnavailable,
    InvalidLocator,
    InvalidCitation,
    /// The format cites by key, and a chosen reference has none.
    NoCitationKey,
    NoSelection,
    OrderUnavailable,
    NothingToUndo,
    NothingToRedo,
    NoDraft,
    NoMissingFile,
    TextSizeLimit,
    NoSearch,
    NoScreenText,
    /// The app never took the editable citation.
    NotTaken,
    NoNotice,
    /// Pasting needs the person's permission, which only they can give.
    PasteNotAllowed,
    /// The settings file could not be read and has no backup: Ibis runs on defaults.
    SettingsUnreadable,
}

impl PickerProblemKind {
    pub const fn kind(self) -> PickerStatusKind {
        match self {
            Self::NoLibrary
            | Self::LibraryMissing
            | Self::LibraryUnreadable
            | Self::LibraryRefreshFailed
            | Self::LibraryWarnings
            | Self::NoMissingFile
            | Self::SettingsUnreadable => PickerStatusKind::Library,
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
    /// Zotero runs without sharing, or must be running to be read: open it.
    OpenZotero,
    /// Ask for the permission to paste: the system's own steps and a guide.
    AllowPaste,
    AllowScreenRecording,
    UseCopiedScreenshot,
    /// The system keeps Ibis from controlling Word: its Automation settings.
    AllowAutomation,
    /// The system keeps Ibis from reading the library file: its Files and Folders settings.
    AllowFileAccess,
    /// Deliver the citation once more, as Return does.
    DeliverAgain,
    /// Save the keys the notice names in Zotero.
    SaveCitationKeys,
}

impl PickerFix {
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::ChooseLibrary => "picker-choose-library-menu",
            Self::LocateLibrary => "picker-native-locate-file",
            Self::ReloadLibrary => "picker-reload-library",
            Self::ClearSearch => "picker-clear-search",
            Self::ChooseFormat => "picker-change-format",
            Self::EditLocator => "locator-page",
            Self::EditCitation => "picker-citation-details",
            Self::OpenZotero => "picker-open-zotero",
            Self::AllowPaste => "picker-allow-paste",
            Self::AllowScreenRecording => "picker-allow-screen-recording",
            Self::UseCopiedScreenshot => "picker-use-copied-screenshot",
            Self::AllowAutomation => "picker-allow-automation",
            Self::AllowFileAccess => "picker-allow-file-access",
            Self::DeliverAgain => "picker-try-again",
            Self::SaveCitationKeys => "picker-save-citation-keys",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerLinePart {
    pub text: String,
    /// Higher priorities keep their width first: 2 is the date. 3 warns that the row is only
    /// near what was typed, and stands in rows of every size.
    pub priority: u32,
}

/// Half-open character ranges in one printed line, in Unicode scalars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerMark {
    pub line: String,
    pub ranges: Vec<PickerRange>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRow {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<PickerMark>,
    pub line_parts: Vec<PickerLinePart>,
    pub id: ItemRef,
    #[schemars(with = "String")]
    pub cite: Fingerprint,
    /// The record's title, else its citation key, else the word for untitled.
    pub title: String,
    /// The row is a whole citation made here before, written out in `title`; pressing
    /// it cites that again. This is the same text with its italics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<DisplayTree>,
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
    /// Given when the reference was found by what it says: it leads the row, and its place stands
    /// where the match reasons would.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence: Option<PickerSentence>,
    /// The first sentence of the abstract, which large rows show below the byline when the row has
    /// no `sentence`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// An action in Commands or alongside search results.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<PickerActionId>,
    /// What the last recent online check found that needs a look before citing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag: Option<PickerRowFlag>,
}

impl PickerRow {
    /// A single work, excluding commands and whole citations offered to repeat.
    pub fn is_reference(&self) -> bool {
        self.command.is_none() && self.citation.is_none()
    }
}

/// The sentence that has the typed words.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerSentence {
    pub words: Vec<PreviewWords>,
    /// Where it stands, such as "Highlight, p. 12".
    pub place: String,
}

/// One reason to check a reference: the card shown while its row is selected.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRowFlag {
    pub kind: PickerRowFlagKind,
    pub title: String,
    pub line: String,
    /// [`PickerRowAction::OpenFlagged`] with its label, when there is a page to open.
    pub action: Option<PickerRowCommand>,
}

/// The most serious finding wins: a retraction, then a correction, then a dead link.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerRowFlagKind {
    /// Crossref lists a retraction, withdrawal or expression of concern.
    Retraction,
    Correction,
    DeadLink,
    Unfinished,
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

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPreviewResult {
    pub ticket: String,
    pub content_hash: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtf: Option<String>,
    /// Ordered spans owned by request entries, including the rich text runs.
    pub display: DisplayTree,
    pub entry: Option<PickerPeekText>,
    pub warnings: Vec<PickerWarning>,
}

/// Text to show in place of a citation still being formatted.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerShownPreview {
    pub text: String,
    pub display: DisplayTree,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerWarning {
    pub item: Option<usize>,
    pub text: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormsRequest {
    pub ticket: String,
    pub content_hash: String,
    pub item: usize,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDeliverRequest {
    pub ticket: String,
    pub content_hash: String,
    pub intent: DeliveryIntent,
    /// Why the shell itself cannot paste, found after the engine answered.
    #[serde(default)]
    pub refusal: Option<CopyReason>,
    /// New for each Return and kept when the shell asks again after a lost
    /// reply: only its first claim may paste ([`crate::delivered`]).
    pub delivery: DeliveryId,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerDeliverResult {
    /// Before Writer or LyX takes it, reply Held for the final grant or Stopped to cancel.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub authorize_send: bool,
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
    pub plan: DeliveryPlan,
    /// A paste puts back what the clipboard held before, once the paste lands.
    pub give_back: bool,
    /// The picker closes once the write lands. Bring it back afterwards, without
    /// the keyboard: it is pinned, and this did not answer an editor.
    #[serde(default)]
    pub reopen: bool,
    /// Writer or LyX may have received the citation before the clipboard write.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_send: Option<DestinationSend>,
    /// An editor delivery has a second reply to this turn after the shell's
    /// acknowledgement: true on completion, or a refusal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<PickerEditorDelivery>,
    /// For a paste into Word: the citation as Word's citation fields hold it,
    /// so the document gets a live citation instead of the text
    /// (`ibis word insert`). Absent when Ibis copies, outside Word, with
    /// editable Word citations off, and for keys or a form fields cannot
    /// hold; the text pastes then.
    #[serde(default)]
    pub word: Option<PickerWordCitation>,
    /// For a paste that replaces the citation the picker was opened on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<PickerOver>,
}

/// What a paste replaces, around the cursor as it was when the picker opened. The app
/// selects it, and pastes only if the selection then is this text. Otherwise it writes
/// nothing and answers Declined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerOver {
    /// UTF-16 units before the cursor.
    pub before: usize,
    /// UTF-16 units after the cursor.
    pub after: usize,
    pub text: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectUndoRequest {
    pub undo: Fingerprint,
    pub language: Language,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ProjectUndoResult {
    pub undone: bool,
    pub message: String,
}

/// Cited references that are not in their project's `.bib`, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectOpenReference {
    /// Names exactly these references and this reason. A decision on what has
    /// changed since does nothing.
    pub id: Fingerprint,
    /// Short enough for a menu.
    pub title: String,
    pub text: String,
    /// The one that solves it comes first, Dismiss last.
    pub actions: Vec<ProjectReferenceAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectReferenceAction {
    pub decision: ProjectReferenceDecision,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectReferenceDecision {
    TryAgain,
    Add,
    /// Show the cited reference in the picker, to give it another key.
    OpenReference,
    Dismiss,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectDecideRequest {
    pub id: Fingerprint,
    pub decision: ProjectReferenceDecision,
}

/// The outcome follows as `project-additions`.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ProjectDecideResult {
    /// Open the picker with this search.
    pub query: Option<String>,
}

/// A resolved citation to format in the destination document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerWordCitation {
    /// The CSL style the picker formatted it in, for a document with no style yet.
    pub style: String,
    pub references: Vec<PickerWordReference>,
    /// For the citation the picker was opened on: what it becomes, instead of a new
    /// one. Only `ibis word insert` reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerWordReference {
    /// Stable Zotero field URI, shared by all citations of this record.
    pub identity: String,
    /// Share-safe CSL-JSON captured from the preview’s immutable snapshot.
    pub item_data: String,
    #[serde(default)]
    pub locator: Option<Locator>,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    /// Shows only the year, as the Year form does.
    #[serde(default)]
    pub suppress_author: bool,
    /// Zotero never gives this identity to another work. A file's citation key can move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_zotero: bool,
}

/// What the Google Docs connection asks of the desktop picker. The document's
/// own script never searches: the person picks in Ibis's window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "ask", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerPickRequest {
    /// Open the picker in the document's style.
    Begin { style: String },
    /// Wait a moment for the citation. Without the next one the request lapses.
    Wait {},
    /// The document no longer wants one.
    Cancel {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum PickerPickResult {
    Waiting {},
    Picked {
        citation: PickerWordCitation,
    },
    /// The person closed the picker, or the request lapsed.
    Ended {},
    /// The picker already collects a citation for another request.
    Busy {},
    /// No Ibis window can open.
    Closed {},
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerEditorDelivery {
    /// Write to the clipboard for Copy or when the editor also requested a copy.
    pub copy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveryAction {
    Copy,
    Paste,
    SendToEditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum DeliveryIntent {
    /// Explicit Copy Citation, including Option+Return.
    Copy {},
    /// Copy the entry from the same checked preview ticket.
    CopyBibliography {},
    /// Return can downgrade the shown action if a proof fails, but cannot
    /// turn a shown Copy into Paste, even when Return had to wait.
    Return {
        shown: DeliveryAction,
        shown_reason: Option<CopyReason>,
    },
    /// Deliver the bibliography entry using the same destination checks as Return.
    ReturnBibliography {
        shown: DeliveryAction,
        shown_reason: Option<CopyReason>,
    },
}

impl DeliveryIntent {
    pub const fn bibliography(self) -> bool {
        matches!(self, Self::CopyBibliography {} | Self::ReturnBibliography { .. })
    }

    /// Whether the button the person pressed said Paste.
    pub const fn promised_paste(self) -> bool {
        matches!(
            self,
            Self::Return {
                shown: DeliveryAction::Paste,
                ..
            } | Self::ReturnBibliography {
                shown: DeliveryAction::Paste,
                ..
            }
        )
    }
}

/// What a key, button or row asks to deliver. The engine turns it into a [`DeliveryIntent`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveryVariant {
    /// What the main button says.
    #[default]
    Primary,
    Copy,
    Bibliography,
    /// Everything cited in this app since Ibis opened.
    ReferenceList,
}

/// One delivery the shell runs now, only while `press` is still its latest input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerDelivery {
    /// The press this answers, or 0 when it carried no number.
    pub press: u64,
    pub ticket: String,
    pub content_hash: String,
    pub intent: DeliveryIntent,
    /// The ticket belongs to this press on a plain-text placeholder, independent of the citation preview.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub placeholder: bool,
    /// The app takes this citation itself, which can last a few seconds. Say this
    /// beside a sign that the picker is working if it isn't done at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

/// The action before Return, and the action granted with the checked citation.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeliveryPlan {
    pub action: DeliveryAction,
    pub target_label: Option<String>,
    pub reason: Option<CopyReason>,
    pub recovery: Option<String>,
    pub title: String,
    pub short_title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PasteUncertainty {
    PartialInput,
    CtrlHeld,
    VHeld,
    CtrlAndVHeld,
    WordField,
    /// Ibis lost touch while an app may have been taking the citation.
    NoAnswer,
}

/// Ends the grant turn. Held releases the RPC connection while the
/// delivery fence stays with the shell through the matching receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveryAck {
    Written,
    Declined,
    // The picker changed before the shell could write.
    Stopped,
    Held,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DestinationSend {
    Confirmed,
    Unconfirmed,
}

/// Observed native effects. Sending the paste keys does not prove insertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
pub enum DeliveryEffect {
    Copied { reason: Option<CopyReason> },
    PasteSent {},
    WordInserted {},
    DestinationSent { send: DestinationSend, copied: bool },
    Unknown { uncertainty: PasteUncertainty },
    Stopped {},
    WriteFailed {},
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DeliveryReceipt {
    pub effect: DeliveryEffect,
    /// Nothing left Ibis. The picker keeps the search and the citation, or comes
    /// back with them if it closed for Word, and is not brought back for a pin.
    /// Otherwise the citation is out, or may be: the search empties and the
    /// picker stays closed, unless the grant said `reopen`.
    pub keep_draft: bool,
    pub text: String,
    /// Routine confirmations stay in the app or use an accessibility announcement.
    pub needs_attention: bool,
    /// Say `text` outside Ibis if the picker is closed when this arrives.
    /// The text never holds the citation or a title.
    pub say_outside: bool,
    /// Whether the shell should present the receipt.
    pub show: bool,
    /// The citation preview, when the receipt can include copied text.
    pub copied_text: Option<String>,
    pub fix: Option<PickerFix>,
    pub counts_for_login: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDeliveryReceiptRequest {
    pub delivery: DeliveryId,
    pub effect: DeliveryEffect,
    /// What `ibis word insert --with-app` answered, passed on unread, or the
    /// shell's own refusal before it asked.
    #[serde(default)]
    pub word: Option<WordInsertion>,
}

/// What became of a citation held for Word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WordInsertion {
    Written {
        /// Other citations left with the text the person gave them.
        edited: usize,
        /// Says which of them are out of date by now, and what they would be.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stale: Option<String>,
    },
    /// Nothing was written.
    Refused {
        reason: WordRefusal,
    },
    /// An unreadable citation stopped the insert before any write.
    Damaged {
        message: String,
    },
    WrittenWithWarning {
        message: String,
    },
    /// Word may or may not have written it.
    Unconfirmed {},
    /// Word didn't confirm the insert or that tracking was restored.
    TrackingOff {},
}

/// Why nothing was written into Word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WordRefusal {
    /// macOS has not let Ibis control Word.
    Automation,
    /// Word was not in front any more, or another document was.
    NotInFront,
    /// Word was in front but too busy to say which document it shows.
    NoAnswer,
    NoDocument,
    /// The document changed between reading and writing.
    Changed,
    /// The cursor is not in the main text.
    Selection,
    /// The document is read-only or protected against editing.
    Protected,
    /// The document's citations are Zotero's.
    Zotero,
    /// A citation or the preferences in the document could not be read.
    Unreadable,
    /// The libraries cannot give the reference.
    Reference,
    /// The document cites another work that had the reference's citation key.
    AnotherWork,
    /// The style cannot print this citation.
    Citation,
    /// The style prints the citation without its page or section.
    Locator,
    /// The citation to replace has text the person changed by hand.
    Edited,
    /// The citation to replace holds a change to accept or reject, a note or a picture.
    Held,
    /// The document's style is unknown or cannot write its citations.
    Style,
    /// The document cites more than Ibis can write at once.
    TooLarge,
    /// Word or Ibis stopped for a reason that has no name.
    Failed,
}

#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPresentation {
    /// A file URL from the focused window on a native shortcut. Consumed
    /// only at opening, for a choice remembered with citation history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground_document: Option<String>,
    pub target_name: Option<String>,
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(default)]
    pub has_previous_zotero: bool,
    pub copy: Option<CopyReason>,
    /// The shell has the native ability to attempt paste for this opening.
    #[serde(default)]
    pub paste_ready: bool,
    /// The Office pane: it writes the granted `word` citation into its own
    /// document, so a delivery neither pastes nor copies.
    #[serde(default)]
    pub word_pane: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerReferenceList {
    /// The row detail, present at the end of the empty search.
    pub detail: Option<String>,
    pub plan: DeliveryPlan,
}

/// A reminder beside the first heading or above the empty state. Report
/// FirstKeysTip as shown for this opening only when the reminder is visible.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerSearchHint {
    pub opening: u64,
    pub text: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerScreen {
    pub actions: Vec<PickerAction>,
    pub escape_steps: Vec<PickerEscapeStep>,
    pub stay_rules: Vec<PickerStayRule>,
    pub keep_open: bool,
    pub size: PickerSize,
    /// The work Peek tracks, even when Commands replaces its result row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peek_target: Option<PickerRow>,
    /// Where the citation shelf opens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shelf: Option<PickerShelf>,
    pub disclosure: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_list: Option<PickerReferenceList>,
    /// The body is an empty state or these ordered sections.
    pub empty: Option<PickerEmpty>,
    pub sections: Vec<PickerSection>,
    pub search_prompt: Option<String>,
    pub empty_search_hint: Option<PickerSearchHint>,
    pub chosen_label: Option<String>,
    /// Label for the Repeat action on an added citation occurrence, when offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat_reference: Option<String>,
    pub filters: Vec<PickerFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_suggestions: Option<Vec<PickerScopeSuggestion>>,
    pub sort: PickerSort,
    /// The citation that Return replaces, as it stands in the document, for the line
    /// above the preview: "(Vale, 2021) becomes".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// What the finished citation leaves out, beside the preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<String>,
    /// The full disclosure beside Look Online while its row is marked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookup_line: Option<String>,
    /// The words disclosed on the card, message or marked lookup row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookup_sends: Option<String>,
    pub preview: Option<PickerPreviewResult>,
    /// The highlighted citation is not formatted yet, so `preview` is empty.
    /// Return waits for it.
    #[serde(default)]
    pub preview_pending: bool,
    /// A citation to show that can't be delivered as it stands: the one from
    /// before while `preview_pending`, or one whose key exists once the
    /// reviewed addition is saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown_preview: Option<PickerShownPreview>,
    /// The previewed reference has no page yet: draw these parts in place of the preview's display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_page: Option<PickerAddPage>,
    pub addition: Option<PickerAddition>,
    pub tokens: Vec<PickerCitationToken>,
    pub row_menus: Vec<PickerRowMenu>,
    /// The work for the keyboard and Commands reference menu.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_menu_target: Option<ItemRef>,
    pub notice: Option<PickerNotice>,
    /// Return's action determines the picker's only accented button. Show the
    /// footer's Paste or Copy button only for `Deliver`. Accent `empty.primary`
    /// for `Recovery` and the review's own button for `ConfirmAddition`. `RunPalette`
    /// runs the highlighted row. Only the row with `lookup_line` has an
    /// accented button, using the lookup action's short label.
    pub enter_action: Option<PickerEnterAction>,
    /// The key that adds what was found and clears the search. It never
    /// removes. Queue Add after Type, never by row id: the reply decides what
    /// it adds. Absent in Commands and before a library opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_key: Option<PickerKeyChord>,
    /// Whether Add would add something to this screen's citation.
    #[serde(default)]
    pub can_add: bool,
    pub show_action_row: bool,
    pub keys: Vec<PickerKey>,
    pub format_context: Option<String>,
    pub format_owner: Option<String>,
    pub remembered_format_owner: Option<String>,
    pub format_name: String,
    pub format_accessibility_label: String,
    pub delivery_plan: DeliveryPlan,
}

impl PickerScreen {
    pub fn references(&self) -> impl Iterator<Item = &PickerRow> {
        self.sections
            .iter()
            .flat_map(|section| &section.rows)
            .filter(|row| row.is_reference())
    }
}

/// A place on screen in the shell's own units, from its top left corner down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Asked as the picker opens, before its window shows.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPlaceRequest {
    pub placement: OpeningPlacement,
    pub size: PickerSize,
    /// What windows may use of the display the person works on.
    pub area: PickerBox,
    /// The lines of the sentence being written, or the line of the cursor. Absent when the app or
    /// the system does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence: Option<PickerBox>,
    /// The window containing the line, for a steady horizontal position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<PickerBox>,
    /// The size chosen by dragging the window edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// A remembered search bar in display coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<PickerBox>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPlace {
    /// The picker's window. It keeps this size while it is open.
    pub frame: PickerBox,
    /// The free strip for the whole window, including a paper beside the list.
    pub room: PickerBox,
    /// Where it was put: a sentence nobody told Ibis about gives the centre.
    pub placement: OpeningPlacement,
}

/// The previewed citation with a word to press where its page will stand. The word is never
/// delivered: Return sends the preview as it is.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerAddPage {
    pub before: Vec<DisplayRun>,
    /// Pressing it opens the page field of `target`, as the Page command does.
    pub label: String,
    pub after: Vec<DisplayRun>,
    /// What a screen reader says for the word.
    pub description: String,
    pub target: PickerEditTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PickerShelf {
    References {},
    Edit { target: PickerEditTarget },
}

/// The surfaces to try in order after native controls pass Escape to Ibis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerEscapeStep {
    Popover,
    Details,
    Peek,
    Palette,
    /// The keyboard goes back to the search, when it is elsewhere in the picker.
    Search,
    Query,
    Dismiss,
}

/// Conditions that keep the picker visible when focus leaves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerStayRule {
    KeepOpen,
    ReviewingAddition,
    ReadingScreen,
    ChooserOpen,
    OwnWindowActive,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerAddition {
    pub citation: String,
    pub open_pdf: Option<String>,
    pub open_pdf_label: String,
    pub choose_bibtex_label: String,
    pub destinations: Vec<PickerAction>,
    pub review: Option<PickerAdditionReview>,
    pub existing: Option<ItemRef>,
    pub cite_existing_label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerAdditionReview {
    /// The change, as every write's review shows it.
    pub changes: super::change::ChangeSet,
    pub target: String,
    pub contents: String,
    pub attachment: Option<String>,
    pub attachment_label: String,
    pub confirm: super::Fingerprint,
    /// What Return does where the citation can follow at once: save, then cite.
    /// Its button is the accented one and sends the press Return sends. Absent,
    /// Return and the accented button only save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cite_label: Option<String>,
    /// Save and stay in the picker.
    pub save_label: String,
    pub cancel_label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerCitationToken {
    pub item: ItemRef,
    pub label: String,
    pub locator: Option<String>,
    pub added: bool,
}

/// One menu and every listed reference it belongs to: references with the
/// same commands share it, so a reply carries a few menus, not one per row.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerRowMenu {
    pub items: Vec<ItemRef>,
    /// Ordered references to the screen's live actions and key bindings.
    pub actions: Vec<PickerMenuAction>,
    pub groups: Vec<PickerRowGroup>,
}

#[derive(PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerMenuAction {
    pub id: PickerActionId,
    pub label: String,
}

#[derive(PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRowGroup {
    /// A named group opens one native submenu. Unnamed commands stay on the root.
    pub label: Option<String>,
    pub commands: Vec<PickerRowCommand>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRowCommand {
    pub id: PickerRowAction,
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerRowAction {
    /// Copy just this reference, in the current format, as dragging this row would.
    CopyCitation,
    CopyKey,
    CopyDoi,
    CopyBibtex,
    CopyRis,
    CopyCslJson,
    CopyEntry,
    CopyLink,
    /// Share a supported recording at the single time shown on this citation.
    CopyAtTimestamp,
    /// A question to paste into an AI app, with just this work's bibliographic details.
    CopyAiQuestion,
    /// Just the highlighted work, using the person's selection.txt template.
    CopySelection,
    /// The DOI or web page in the browser.
    OpenLink,
    /// The recording at the single timestamp on this citation.
    OpenAtTimestamp,
    /// List this reference's local files for an explicit choice.
    Attachments,
    /// The local PDF in the system's PDF app.
    OpenPdf,
    OpenPreview,
    Highlights,
    /// The PDF in Zotero's reader.
    OpenPdfInZotero,
    OpenAtPage,
    QuickLookPdf,
    /// The local PDF selected in Finder, File Explorer or the file manager.
    RevealPdf,
    /// The local PDF's full path, as text.
    CopyPdfPath,
    /// A copy of the local PDF, saved where the person chooses.
    SavePdfCopy,
    /// The item selected in Zotero (`zotero://select`).
    RevealInZotero,
    /// The entry selected in BibDesk (`x-bdsk://`), for a `.bib` library on macOS.
    ShowInBibdesk,
    AddLookupBibtex,
    AddLookupZotero,
    /// The notice, DOI or archived copy that the row's flag names.
    OpenFlagged,
}

/// What is true of some row actions, said once: a method here, and the same
/// one in the Mac and Windows bindings.
macro_rules! row_action_facts {
    ($($(#[$doc:meta])* $fact:ident: $($action:ident)|+;)+) => {
        impl PickerRowAction {
            pub const FACTS: &[(&str, &[Self])] = &[$((stringify!($fact), &[$(Self::$action),+])),+];

            $($(#[$doc])*
            pub fn $fact(self) -> bool {
                matches!(self, $(Self::$action)|+)
            })+
        }
    };
}

row_action_facts! {
    /// It ends on the clipboard, so a newer copy by the person always wins.
    copies: CopyCitation | CopyKey | CopyDoi | CopyBibtex | CopyRis | CopyCslJson | CopyEntry | CopyLink
        | CopyAtTimestamp | CopyAiQuestion | CopySelection | CopyPdfPath;
}

/// One resident file. Only the engine resolves its opaque identity to a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerAttachment {
    pub id: String,
    pub label: String,
    pub can_open: bool,
    /// Ibis can show this kind of file's words. PDFs open in the Reader instead.
    pub can_read: bool,
    /// Suggested name for the save dialog.
    pub name: String,
}

/// One part of a saved web page, e-book or document as plain text, never markup.
/// Sent once and never kept in the picker state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerReading {
    pub title: String,
    pub reference: String,
    pub item: ItemRef,
    pub attachment: String,
    /// The file's label from the chooser, when it is still there.
    pub file: Option<String>,
    /// Says that this is only the text, or why there is none.
    pub note: String,
    /// Paragraphs, with an empty line between them.
    pub text: String,
    /// "Part 2 of 9", for a text longer than one part.
    pub position: Option<String>,
    pub previous: Option<PickerReadingTurn>,
    pub next: Option<PickerReadingTurn>,
    /// The label of the button that sends [`PickerIntent::OpenAttachment`].
    pub open: Option<String>,
    /// Answers a turn inside an open view. Show nothing if the view has closed since.
    pub turned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerReadingTurn {
    pub label: String,
    /// Counted from 1.
    pub part: u32,
}

/// A read-only view of just the requested row, sent once and never kept in the picker state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerHighlights {
    pub title: String,
    pub reference: String,
    pub marks: Vec<PickerHighlight>,
    /// When there are no marks, distinguishes an empty list from an unavailable source.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerHighlight {
    pub page: Option<String>,
    pub quote: String,
    pub comment: Option<String>,
}

/// One act the shell performs once, after applying the reply that carries
/// it: the only effect vocabulary, whether a row's menu, the command palette
/// or Return asked for it. Each shell has one executor for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "effect", rename_all = "kebab-case")]
pub enum PickerEffect {
    /// Run this command as its key would, once the reply's query and
    /// highlight are still the ones on screen.
    Run {
        action: PickerActionId,
    },
    Copy {
        text: String,
    },
    CopyCitation {
        content: PickerDragResult,
    },
    Open {
        uri: String,
        /// For a local PDF, the page to open it at. The shell opens the file at
        /// this page the way the system's PDF app takes one; a link carries its
        /// own page and leaves this empty.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<std::num::NonZeroU32>,
    },
    Preview {
        item: ItemRef,
        printed: Option<String>,
        /// The search that shows this row, for the preview to open at its words.
        words: Option<String>,
    },
    Highlights {
        value: PickerHighlights,
    },
    QuickLook {
        uris: Vec<String>,
    },
    /// Show an attachment's words in Ibis, or the next part of them.
    Reading {
        value: PickerReading,
    },
    /// Present each file with its own Read, Open and Save As commands.
    Attachments {
        item: ItemRef,
        files: Vec<PickerAttachment>,
        read: String,
        open: String,
        save: String,
    },
    /// Show this `file:` URI selected in the file manager.
    Reveal {
        uri: String,
    },
    /// Ask where to save a copy of the row's PDF, suggesting `name`, then
    /// send [`PickerIntent::SavePdfCopy`] with the chosen path. The save
    /// dialog's own question about replacing a file is the confirmation: the
    /// shell looks for that file as soon as the dialog closes.
    SaveCopy {
        item: ItemRef,
        name: String,
    },
    /// Undo switched the library back: open it again with this citation and
    /// search. It happens whatever the person typed since.
    ReopenLibrary {},
}

/// One copy command. Only the engine retains and revalidates the rich content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentCopy {
    pub label: String,
    pub action: super::system_actions::RecentAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TrayPaste {
    pub enabled: bool,
    pub label: String,
    /// Show only when the desktop still needs consent.
    pub allow: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TrayLibrary {
    pub summary: String,
    pub file: Option<String>,
    pub actions: Vec<TrayLibraryAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TrayLibraryAction {
    pub command: TrayLibraryCommand,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TrayLibraryCommand {
    Open,
    Reload,
    Choose,
    Locate,
    AllowFileAccess,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerEnterAction {
    Deliver,
    Recovery,
    RunPalette,
    ConfirmAddition,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerKey {
    pub label: String,
    pub keys: Vec<PickerKeyChord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerFilter {
    /// The byte offset in the query this screen accompanies.
    pub start: usize,
    /// The filter in words, such as "since 2020".
    pub label: String,
    /// What pressing it does, for a hint and a screen reader.
    pub remove: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerSort {
    #[default]
    Relevance,
    Year,
    DateAdded,
}

macro_rules! action_ids {
    ($($id:ident $([$($key:tt)*])? => $body:tt)* @buttons $($button:ident => $extra:tt)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "kebab-case")]
        pub enum PickerActionId { $($id,)* $($button,)* }
    };
}
picker_commands!(action_ids);

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerAction {
    pub id: PickerActionId,
    pub symbol: String,
    pub checked: Option<bool>,
    pub may_repeat: bool,
    pub citation_menu: bool,
    /// The bound engine edit, when the command does not need native handling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<Box<PickerIntent>>,
    /// What the command delivers: the shell sends `enter` with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliver: Option<DeliveryVariant>,
    /// The same bound edit as the corresponding citation row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_target: Option<PickerEditTarget>,
    pub short_label: String,
    pub description: String,
    pub accessible_name: String,
    pub label: String,
    pub group: Option<String>,
    pub enabled: bool,
    pub refusal: Option<PickerStatus>,
    /// Every key for this command on the running system, the one to show first.
    pub keys: Vec<PickerKeyChord>,
}

/// A modifier held with a key. Chords list them in this order. `Alt` is the
/// Option key on a Mac and `Command` is the Mac's ⌘; Windows and Linux bind
/// no Super or Windows key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeyModifier {
    Control,
    Alt,
    Shift,
    Command,
}

/// One key and the modifiers held with it, read by the engine so shells
/// never split the written form: `Control++` is Control and the `+` key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
pub struct PickerKeyChord {
    /// In the order control, alt, shift, command, each at most once.
    pub modifiers: Vec<KeyModifier>,
    /// A lower-case letter or digit, one ASCII symbol such as `+`, `F1` to
    /// `F24`, or a named key: `Return`, `Tab`, `Escape`, `Backspace`,
    /// `Delete`, `Space`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`,
    /// `PageUp` or `PageDown`. A help line may name a run such as `1–9`.
    pub key: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerEmptyKind {
    NewLibrary,
    NoMatches,
    PracticeOffer,
    PracticeSearch,
    Loading,
    Missing,
    Unreadable,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerEmpty {
    pub kind: PickerEmptyKind,
    pub title: String,
    pub detail: Option<String>,
    pub primary: Option<PickerAction>,
    pub secondary: Option<PickerAction>,
}

/// What the person may change about one reference in the citation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDetails {
    pub locator: Option<Locator>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub form: Option<CitationForm>,
}

/// An editor can open only on this row of this picker reply.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerEditTarget {
    pub revision: u64,
    pub index: usize,
    pub item: ItemRef,
    /// None only for an unstaged search suggestion.
    pub occurrence: Option<u64>,
}

/// One reference of the citation Return delivers.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerEntry {
    pub row: PickerRow,
    pub details: PickerDetails,
    /// Added with Tab or by hand, rather than only typed or highlighted.
    pub added: bool,
    pub edit_target: PickerEditTarget,
    /// The locator as the row shows it, such as "p. 417".
    pub note: Option<String>,
    /// The kind its locator field starts at: the saved one, else what suits the reference.
    pub locator_kind: LocatorTerm,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "intent", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerIntent {
    /// The search field changed.
    Type {
        query: String,
    },
    OpenPalette {
        /// The focused citation row, when Commands opens from the shelf.
        target: Option<PickerEditTarget>,
    },
    ClosePalette,
    CompleteScope {
        shown: u64,
        index: usize,
    },
    RemoveFilter {
        query: String,
        start: usize,
    },
    Sort {
        sort: PickerSort,
    },
    /// What was selected in the app, read once as the picker opens. It becomes the search, and
    /// leaves with the picker when nobody touched it.
    Selected {
        text: String,
    },
    /// The citation at the cursor, as `ibis word insert --offer-citation` gave it. It
    /// opens in the picker unless a citation is already being made there.
    CitationHere {
        /// `revision` of the opening it was read for. One for an earlier opening is dropped.
        opening: u64,
        citation: String,
    },
    /// The line the cursor is in, on either side of it, from an app that can also select
    /// in it. A citation the cursor stands in opens in the picker, unless one is already
    /// being made there. Read for this alone: Ibis keeps no more than that citation.
    TextHere {
        /// `revision` of the opening it was read for. One for an earlier opening is dropped.
        opening: u64,
        before: String,
        after: String,
    },
    /// A single local clue, never an online lookup or a replacement search.
    Suggest {
        source: PickerSuggestionKind,
        text: String,
    },
    /// The linked work in the active Ibis reader. Only the label returned
    /// for this particular physical page is eligible for citation.
    SuggestReaderPage {
        reader: PickerReaderPage,
    },
    /// A manuscript chosen in the native file dialog.
    SuggestDocument {
        path: String,
    },
    /// Confirm only the bibliography actually shown on this screen.
    UseDocumentLibrary {
        shown: u64,
    },
    DismissSuggestion,
    /// Lines recognized on the device, in top-to-bottom reading order.
    ScreenText {
        lines: Vec<String>,
    },
    /// The titles of the rows selected in Zotero's items list, as the
    /// shell's accessibility reads them, for when Better BibTeX cannot name
    /// the selection. A title names a reference only when exactly one
    /// reference Ibis reads from Zotero has it.
    ZoteroRows {
        titles: Vec<String>,
    },
    Highlight {
        item: ItemRef,
    },
    Move {
        step: i32,
        /// The revision on screen when the arrow was pressed.
        #[serde(default)]
        shown: Option<u64>,
    },
    /// Read the screen again, with the highlighted citation formatted.
    Preview,
    /// Return, or a click or Peek page that delivers. The reply formats the
    /// citation and sets `deliver` when Return may deliver it now; otherwise
    /// the settled results stay up for the person to choose. Shells send it in
    /// order with their other intents, so it acts on the query it was pressed on.
    Enter {
        /// How many inputs the shell had seen when this was pressed. `deliver` returns it.
        #[serde(default)]
        press: Option<u64>,
        /// The revision on screen when Return was pressed. A match is
        /// delivered only when that screen highlighted it, and a Copy it
        /// showed never turns into Paste.
        #[serde(default)]
        shown: Option<u64>,
        #[serde(default)]
        variant: DeliveryVariant,
        /// The keys that make Return copy were down, for a key or a click alike.
        #[serde(default)]
        copy: bool,
        /// For a pane without revisions: the highlight on screen when Return
        /// was pressed, if the rows shown were for the current query.
        #[serde(default)]
        seen: Option<ItemRef>,
        /// A clicked row delivers, and a clicked command runs, only while it is there.
        #[serde(default)]
        clicked: Option<ItemRef>,
        /// A Peek page delivers only while its reference carries this locator.
        #[serde(default)]
        page: Option<PickerEnterPage>,
        /// True for Return, which follows `PickerScreen.enter_action`. Explicit
        /// delivery requests such as clicking a row leave this false.
        run_action: bool,
    },
    /// Stage all pending references and clear the search. Never removes one.
    Add {
        shown: Option<u64>,
        /// The reference whose details were open.
        details: Option<ItemRef>,
    },
    /// A fresh press in an empty search.
    Backspace {
        shown: u64,
    },
    /// Open a reference: its PDF, else its link. Without `item`, the one
    /// highlighted once earlier input is answered.
    OpenReference {
        #[serde(default)]
        item: Option<ItemRef>,
    },
    ReopenLast,
    RowAction {
        item: ItemRef,
        action: PickerRowAction,
    },
    /// Cite what the suggestion row offers, using the row's format.
    CiteSuggestion {
        offer: u64,
    },
    /// Add a listed reference, or remove it if it is already in the citation.
    Toggle {
        item: ItemRef,
        target: Option<PickerEditTarget>,
    },
    /// Add another occurrence of a staged reference with its own details.
    Repeat {
        occurrence: u64,
    },
    Remove {
        item: ItemRef,
        /// Omit for a work-level search action, which targets its first occurrence.
        occurrence: Option<u64>,
    },
    /// Move a reference within the citation; the style then keeps this order.
    Reorder {
        item: ItemRef,
        occurrence: Option<u64>,
        step: i32,
    },
    Details {
        target: PickerEditTarget,
        details: PickerDetails,
        #[serde(skip_serializing_if = "Option::is_none")]
        keep_search: Option<bool>,
    },
    KeepOrder {
        on: bool,
    },
    /// Use a format for this citation only; `None` returns to the remembered one.
    UseFormat {
        id: Option<String>,
    },
    Undo,
    Redo,
    /// Run an explicitly selected online action on the current query or reference.
    Online {
        command: PickerActionId,
        /// What a lookup sends, as the pressed screen had it. Other text sends nothing yet.
        #[serde(default)]
        sends: Option<String>,
    },
    /// Save the citation keys the shown message offers. The command carries this
    /// edit already bound: a press on an older offer saves nothing.
    SaveCitationKeys {
        offer: super::Fingerprint,
    },
    /// Read a dropped PDF locally, then look up its identifier with consent.
    LookupPdf {
        path: String,
    },
    /// Text from outside can only offer a lookup.
    LookupText {
        text: String,
    },
    /// A press on Add Reference in the picker.
    AddReference {
        text: String,
        #[serde(default)]
        sends: Option<String>,
    },
    LookupBibtex {
        path: String,
    },
    ConfirmLookup {
        confirm: super::Fingerprint,
    },
    CancelLookupPreview,
    DismissOnlineResult,
    /// Escape with text: the field clears, the citation stays.
    ClearSearch,
    SetKeepOpen {
        on: bool,
    },
    ToggleKeepOpen {},
    ToggleKeepOrder {},
    ToggleLargerPicker {},
    /// Project the currently eligible notice after its advertised lifetime.
    RefreshNotice {},
    /// Native hover, focus or press changed on the notice still on screen.
    NoticeInteraction {
        id: u64,
        paused: bool,
    },
    /// Notice offers and delivery history supplied by the shell.
    NoticeContext {
        offers: Vec<NoticePrompt>,
        /// Real deliveries observed by this shell. The engine decides when to offer.
        #[serde(default)]
        completed_deliveries: u64,
        /// When the newest crash report the shell found was written, in
        /// seconds since 1970. The engine offers it until that report is
        /// answered or dismissed, and the next crash's report after it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crash_report: Option<u64>,
    },
    /// A native control or a picker key was used. No action means the search field.
    InputUsed {
        action: Option<PickerActionId>,
        mouse: bool,
    },
    Presentation {
        presentation: PickerPresentation,
    },
    NoticeFeedback {
        opening: u64,
        prompt: NoticePrompt,
        feedback: NoticeFeedback,
    },
    /// Review a proposed insert, save a proposed export, or dismiss either.
    AssistantOutput {
        id: super::Fingerprint,
        decision: PickerOutputDecision,
        file: Option<String>,
    },
    /// The exact file selected from [`PickerEffect::Attachments`].
    OpenAttachment {
        item: ItemRef,
        attachment: String,
    },
    /// Show the words of a file whose `can_read` is true.
    ReadAttachment {
        item: ItemRef,
        attachment: String,
        /// Absent from the chooser. A part, counted from 1, when turning in the view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<u32>,
    },
    /// The reading view closed, so its words can be forgotten.
    CloseReading {},
    SaveAttachment {
        item: ItemRef,
        attachment: String,
        destination: String,
        replace: bool,
    },
    /// Save a copy of the row's PDF at `destination`, a path the person
    /// chose in a save dialog after [`PickerEffect::SaveCopy`].
    SavePdfCopy {
        item: ItemRef,
        destination: String,
        /// A file was there when the dialog closed, so it asked about replacing it.
        replace: bool,
    },
    /// The window hid without delivering. The warm session can resume it.
    Dismiss,
    /// Discard the whole citation and return to a fresh search. Undo brings the citation back.
    StartOver,
}

// The fields listed for each variant must agree before the newest queued
// intent can replace the previous one. Commands, deliveries, relative moves
// and highlights (which can be refused by the current rows) stay in order.
macro_rules! adjacent_picker_inputs {
    ($($variant:ident as $wire:literal [$($field:ident => $previous:ident),*]),+ $(,)?) => {
        impl PickerIntent {
            pub const ADJACENT_REPLACEMENTS: &[(&str, &[&str])] = &[
                $(($wire, &[$(stringify!($field)),*])),+
            ];

            pub fn replaces_adjacent(&self, earlier: &Self) -> bool {
                match (self, earlier) {
                    $((Self::$variant { $($field,)* .. }, Self::$variant { $($field: $previous,)* .. }) =>
                        adjacent_picker_inputs!(@same $($field, $previous);*),)+
                    _ => false,
                }
            }
        }
    };
    (@same) => { true };
    (@same $field:ident, $previous:ident $(; $other:ident, $prior:ident)*) => {
        $field == $previous $(&& $other == $prior)*
    };
}

adjacent_picker_inputs! {
    Type as "type" [],
    Details as "details" [target => prior_target, keep_search => prior_keep_search],
    NoticeContext as "notice-context" [],
    Presentation as "presentation" [],
}

// Native queues must also distinguish edits from background replies while
// a Return is in flight. Generate their match from the same Rust patterns.
macro_rules! passive_picker_inputs {
    ($($variant:ident $( { $field:ident : $kind:ident :: $value:ident } )?),+ $(,)?) => {
        impl PickerIntent {
            pub const PASSIVE_INPUTS: &[(&str, &[(&str, &str)])] = &[
                $((stringify!($variant), &[$((stringify!($field), stringify!($value)))?])),+
            ];

            pub fn is_passive(&self) -> bool {
                matches!(self, $(Self::$variant { $($field: $kind::$value,)? .. })|+)
            }
        }
    };
}

passive_picker_inputs! {
    Preview,
    NoticeContext,
    Presentation,
    InputUsed,
    NoticeInteraction,
    RefreshNotice,
    CloseReading,
    NoticeFeedback { feedback: NoticeFeedback::Shown },
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerEnterPage {
    pub item: ItemRef,
    pub locator: Locator,
}

/// A page issued by Preview. The picker can resolve the same attachment
/// in its own library without accepting a file path from the window.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerReaderPage {
    pub item: ItemRef,
    pub attachment: Fingerprint,
    pub page: u32,
    pub printed: Option<String>,
    pub snapshot: Fingerprint,
}

/// Where the picker's one suggestion row came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerSuggestionKind {
    /// A passage highlighted in Zotero's reader in the last ten minutes.
    ZoteroHighlight,
    /// The references selected in Zotero's window.
    ZoteroSelection,
    DocumentLibrary,
    Clipboard,
    Pdf,
    Browser,
}

/// The one suggestion row the picker offers above the results when the app
/// in front gives a clue. Typing hides it.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerSuggestion {
    /// Identifies this particular offer, even when its replacement names the same paper.
    pub offer: u64,
    pub kind: PickerSuggestionKind,
    /// Absent for a document library, which cites no reference.
    pub item: Option<ItemRef>,
    pub title: String,
    pub page: Option<String>,
    pub excerpt: String,
    pub citation: Option<String>,
    pub action_label: String,
}

/// Changes to speak in order. Immediate feedback flushes any waiting results
/// for the live query. A reply without an announcement leaves speech alone.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerAnnouncement {
    pub citation: Vec<String>,
    pub notice: Option<String>,
    pub hint: Option<String>,
    /// Absent keeps the pending results. An empty replacement cancels them.
    pub results: Option<PickerResultAnnouncement>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerResultAnnouncement {
    pub count: Option<String>,
    pub selection: Option<String>,
    /// A move during a search keeps its pending count and search delay.
    pub keep_count: bool,
    pub delay_ms: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announcement: Option<PickerAnnouncement>,
    /// Rises with every reply, so a shell can drop one that arrives late.
    pub revision: u64,
    pub query: String,
    /// This reply sets the search unless the person has typed since.
    pub query_set: bool,
    /// The next key replaces this search: it came back with the picker, or from the selection.
    pub query_selected: bool,
    /// After `Dismiss`: how long the unfinished work stays, only in this engine. No update
    /// restarts Ibis until then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_seconds: Option<u64>,
    pub screen: PickerScreen,
    pub palette: Option<PickerPalette>,
    /// What the shell does once, after applying this reply.
    pub effect: Option<PickerEffect>,
    pub resumed: Option<String>,
    pub count_label: Option<String>,
    /// How many references the citation holds, in words, once it holds more
    /// than one: worded by the engine, which knows each language's plurals.
    pub added_label: Option<String>,
    /// A visible result or command. A shelf-only selection leaves this empty.
    pub highlight: Option<ItemRef>,
    pub suggestion: Option<PickerSuggestion>,
    /// The opening started a suggestion read that can appear in a later state.
    pub suggestion_pending: bool,
    /// A search hint or the words for the command that just ran.
    pub reads_as: Option<String>,
    /// The citation Return delivers, in order.
    pub citation: Vec<PickerEntry>,
    /// Return may deliver this citation before the person has seen it: it
    /// cites no highlighted row the engine only guessed (a closest or typo
    /// match, or one tied with the next) that the person did not choose.
    pub citation_decided: bool,
    /// The answer to `enter`: deliver this now. A press made while the library
    /// was still opening is answered when it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliver: Option<PickerDelivery>,
    pub keep_order: bool,
    pub can_keep_order: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub format_scope: Option<PickerFormatScope>,
    /// The format the citation is rendered in, and whether it is used once.
    pub format: Option<String>,
    pub format_held: bool,
    /// The forms the chosen format offers.
    pub forms: Vec<CitationForm>,
    pub status: Vec<PickerStatus>,
}

/// The open command panel. Its commands are the screen's sections; the papers it
/// lies over stay here, so the list behind it need not change.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPalette {
    /// The selected enabled command, if any.
    pub action: Option<PickerActionId>,
    /// The title of the paper that the first commands act on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    pub behind: Vec<PickerSection>,
    /// The paper that stays marked in the list behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marked: Option<ItemRef>,
}

/// A browser handoff. Only a deliberate press opens the exact address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CopyLink {
    pub label: String,
    pub url: String,
}

/// Find Free Copy shows buttons and keeps the full addresses for Copy Result.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerCopies {
    pub links: Vec<CopyLink>,
    pub copy_text: String,
}

/// One piece of feedback, as it should appear in the picker's notice line.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerNotice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<PickerCopies>,
    pub id: u64,
    /// Time left on a running notice clock. Paused and standing notices omit it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<u32>,
    pub text: String,
    pub kind: PickerNoticeKind,
    pub action: Option<PickerNoticeAction>,
    /// The words on the notice's one button.
    pub action_label: Option<String>,
    /// What the button does. Every shell shows the button whenever this is set and runs it as the
    /// command's own key would (a fix, Undo, an online step, Start Over, Settings), even when
    /// the command is not offered elsewhere on this system. `RespondToNotice` answers the
    /// notice's prompt or AI output.
    pub command: Option<PickerActionId>,
    pub status: Option<PickerStatus>,
    pub dismissible: bool,
    pub prompt: Option<NoticePrompt>,
    pub opening: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant_output: Option<PickerAssistantOutput>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerAssistantOutput {
    pub id: super::Fingerprint,
    pub kind: PickerOutputKind,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerScopeSuggestion {
    pub label: String,
    pub query: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerOutputKind {
    Insert,
    Export,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerOutputDecision {
    Review,
    Reject,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeKind {
    OnlineResult,
    Problem,
    /// The newest change, with Undo: a removed reference or a library switch.
    Undo,
    Copy,
    ResumedDraft,
    Offer,
    Tip,
    Remark,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeAction {
    Fix,
    Undo,
    Respond,
}

/// Prompts that can be retired on this computer without retaining citation data.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoticePrompt {
    OpenAtLogin,
    RestartToUpdate,
    /// Ibis quit unexpectedly: the shell names the report in `NoticeContext`
    /// and copies it when this is answered.
    CrashReport,
    /// Cited references are not in their project's `.bib`: the engine answers.
    ProjectReference,
    FirstKeysTip,
    ShorthandTip,
    PageTip,
    AddTip,
    ActionsTip,
    CommandsTip,
    // The tip catalogue: at most one a day, for a feature not used yet.
    PeekTip,
    LookupTip,
    DragTip,
    DetailsTip,
    BibliographyTip,
    VerifyTip,
    FieldTip,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NoticeFeedback {
    Shown,
    Answered,
    Dismissed,
}

/// A shell's first turn on each new connection: the language its interface
/// speaks, so every reply on the connection, refusals and Settings included,
/// is in it. One engine serves shells and tools in different languages.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerHelloRequest {
    pub language: Language,
}

/// The language the engine speaks on this connection.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerHelloResult {
    pub language: Language,
}

/// Open the practice, apart from any library.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPracticeOpenRequest {
    pub language: Language,
    /// What the introduction asks the person to type, for the empty picker to
    /// say too. Without it, the picker names a paper of its own.
    pub words: Option<String>,
    /// An output id, so the citation looks as it will where the person writes. APA without it.
    pub output: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerPracticeRequest {
    Type { query: String },
    Move { step: i32 },
    Highlight { item: ItemRef },
    Command { item: ItemRef },
    Add,
    Complete,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPracticeResult {
    pub state: PickerState,
    pub preview: Option<PickerPracticePreview>,
    /// The introduction can go on to Return: what was typed finds a paper and
    /// is not just the beginning of the words it asked for.
    pub typed: bool,
    /// Text for the in-app practice line after Return.
    pub completed: Option<String>,
    /// What that line cites, to show it again in another style.
    pub cited: Vec<CitationItem>,
}

/// The practice sheet in one output, as a document would have it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPracticePaperRequest {
    /// An output id: a style, or an editor's keys.
    pub output: String,
    /// The sheet's citations in order.
    pub citations: Vec<Vec<CitationItem>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPracticePaper {
    pub citations: Vec<String>,
    /// Empty for keys: the editor builds the list itself.
    pub references: Vec<DocumentEntry>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerPracticePreview {
    pub text: String,
    pub display: DisplayTree,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormatScope {
    pub format: Option<String>,
    pub from: FormatFrom,
    pub kind: FormatKind,
    pub usual_format: Option<String>,
    pub usual_suggested: bool,
    pub remembers_for: Option<String>,
    pub remembered_for: Option<String>,
    pub project: Option<String>,
    /// The selected project has a bibliography to check before delivery.
    pub requires_bibliography: bool,
}

/// Read the session again, with the format scope its destination has now.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerFormatRequest {}

/// Remember or forget the format for the captured destination, if the scope
/// the shell saw is still current.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerChangeFormatRequest {
    Remember {
        expected: PickerFormatScope,
        format: String,
    },
    Forget {
        expected: PickerFormatScope,
    },
    MakeUsual {
        expected: PickerFormatScope,
        format: String,
    },
    Pin {
        format: String,
        pinned: bool,
    },
    SelectProject {
        expected: PickerFormatScope,
        project: Option<String>,
    },
    CitationLocale {
        locale: Option<String>,
    },
}

/// A shell method's refusal: its kind, why, and the words the shell shows, in
/// the picker's language. Every shell decodes this one type; none chooses words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShellError {
    pub code: super::ErrorCode,
    pub reason: Option<super::ErrorReason>,
    pub citation_error: Option<super::CitationError>,
    /// What went wrong and what to do, as the person reads it.
    pub text: String,
}

/// The current user policy for one app, before an operating-system capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PasteChoice {
    pub enabled: bool,
    pub preference: Option<AppPaste>,
}

/// A shell's name for one Return: 32 lowercase hexadecimal digits, random.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct DeliveryId(String);

impl TryFrom<String> for DeliveryId {
    type Error = &'static str;
    fn try_from(id: String) -> Result<Self, Self::Error> {
        if id.len() == 32 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(Self(id))
        } else {
            Err("a delivery id is 32 lowercase hexadecimal digits")
        }
    }
}

impl From<DeliveryId> for String {
    fn from(id: DeliveryId) -> Self {
        id.0
    }
}

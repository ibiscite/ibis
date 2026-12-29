//! Bibliographic actions a desktop shell can expose to its operating system.

use super::settings::SettingsCatalogueOption;
use super::{Fingerprint, Language, LibraryId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SystemActionRequest {
    pub language: Language,
    /// A library explicitly opened for this app session.
    pub file: Option<String>,
    pub action: SystemAction,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SystemAction {
    /// Review-only. Accept no library, destination or delivery arguments from a link.
    PickerLink {
        url: String,
    },
    /// What files dropped on Ibis are for. The app then does what the answer says.
    DropFiles {
        place: DropPlace,
        paths: Vec<String>,
    },
    Search {
        query: String,
    },
    References {
        ids: Vec<String>,
    },
    Cite {
        ids: Vec<String>,
        format: Option<String>,
        bibliography: bool,
    },
    DocumentBibliography {
        path: String,
        style: Option<String>,
    },
    Lookup {
        identifier: String,
    },
    DoiQuery {
        selection: String,
    },
    /// Inspect one clipboard selection against the open library, even when online actions are enabled.
    CheckCopiedCitation {
        text: String,
    },
    VerifyCitations {
        text: String,
    },
    /// The same check for the Mac's Shortcuts, with only the libraries granted to it.
    ShortcutVerifyCitations {
        text: String,
    },
    /// Apply a finding to the original clipboard snapshot without another lookup.
    FixCitation {
        text: String,
        review: Box<CitationReview>,
        index: usize,
    },
    Recent {
        copy: RecentAction,
    },
    AiStatus {},
    AiAdditions {
        #[serde(default)]
        offset: usize,
    },
    McpClients {},
    McpSetup {
        client: String,
    },
    /// Live OS search. Only granted libraries on this device are eligible.
    DesktopSearch {
        query: String,
    },
    DesktopReferences {
        ids: Vec<String>,
    },
    SpotlightLibraries {},
    SpotlightPage {
        offset: usize,
        revision: Option<Fingerprint>,
    },
    SpotlightOpen {
        id: String,
    },
}

/// Where in Ibis the files were dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DropPlace {
    /// The picker, or its icon in the menu bar.
    Picker,
    /// The window while it shows the Library.
    Library,
    /// Any other page of the window.
    Window,
}

/// The one thing dropped files are for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "use", rename_all = "kebab-case")]
pub enum DroppedFiles {
    /// Cite from this file or folder.
    OpenLibrary { path: String },
    /// Find the reference this PDF is, in the picker.
    LookUpPdf { path: String },
    /// Show this document in the window.
    OpenDocument { path: String },
    /// Add these files' references to the Library.
    Import { paths: Vec<String> },
    /// Nothing happens. Show these words where the files were dropped.
    Refused { text: String },
}

/// Bound by the engine when it offers a tray item. Only the fingerprint
/// and the choice of rendering travel back, never the label or rich content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecentAction {
    pub id: Fingerprint,
    pub bibliography: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SystemReferenceChange {
    AddVerifiedCitation {
        file: Option<String>,
        language: Language,
        review: Box<CitationReview>,
        index: usize,
    },
    ReviewAiAddition {
        decision: AiAdditionDecision,
    },
    AuthorizeZoteroAdds {},
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SystemReferenceChanged {
    pub completed: bool,
    pub review: Option<CitationReview>,
}

/// Desktop providers receive only display fields and an opaque selector.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DesktopRow {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<String>,
    pub full_byline: String,
    pub kind: super::picker::PickerRowKind,
    pub item_type: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum SystemActionResult {
    DesktopResults {
        rows: Vec<DesktopRow>,
    },
    References {
        references: Vec<SystemReference>,
    },
    Citation {
        citation: SystemCitation,
    },
    Text {
        text: String,
    },
    McpClients {
        clients: Vec<SettingsCatalogueOption>,
    },
    AiStatus {
        paused: bool,
        /// Whether the menu offers to pause or resume: an AI app is connected, or access is paused.
        can_pause: bool,
        /// Absent while access is paused.
        last_request_ms: Option<u64>,
        pdf_index: Option<String>,
        history_enabled: bool,
    },
    AiAdditions {
        state: AiAdditionState,
    },
    DroppedFiles {
        dropped: DroppedFiles,
    },
    CitationReview {
        review: CitationReview,
    },
    SpotlightLibraries {
        libraries: Vec<SpotlightLibrary>,
    },
    SpotlightPage {
        page: SpotlightPage,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "choice", rename_all = "kebab-case", deny_unknown_fields)]
pub enum AiAdditionDecision {
    ApplyEdit { id: String, confirm: Fingerprint },
    UndoEdit { id: String },
    Add { id: String },
    DontAdd { id: String },
    Keep { id: String },
    KeepAll { ids: Vec<String> },
    Remove { id: String },
    Acknowledge { id: String },
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct AiAdditionState {
    pub label: String,
    pub count: usize,
    pub previous: Option<usize>,
    pub next: Option<usize>,
    pub unreviewed: Vec<AiAddition>,
    pub keep_all: Option<AiAdditionDecision>,
    /// All requests the person may decide, oldest first. The journal caps pending requests.
    pub confirmations: Vec<AiAdditionConfirmation>,
    pub receipt: Option<AiAdditionReceipt>,
    pub authorize_zotero: bool,
    pub zotero_status: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct AiAddition {
    pub id: String,
    pub title: String,
    pub detail: String,
}

#[derive(PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AiReviewChoice {
    pub label: String,
    pub decision: AiAdditionDecision,
}

#[derive(PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AiAdditionConfirmation {
    pub id: String,
    pub title: String,
    pub explanation: String,
    pub choices: Vec<AiReviewChoice>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct AiAdditionReceipt {
    pub id: String,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct CitationCopy {
    pub text: String,
    pub label: String,
    pub count: usize,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct CitationReview {
    pub copy: CitationCopy,
    pub rows: Vec<CitationReviewRow>,
    pub message: Option<String>,
    pub report: String,
    pub library: Option<LibraryId>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct CitationReviewRow {
    pub citation: String,
    pub label: String,
    pub detail: String,
    pub status: CitationReviewStatus,
    /// Keep the original spans across fixes. Numbered references may share edits.
    pub fix: Vec<CitationCorrection>,
    pub fixed: bool,
    pub identifier: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CitationReviewStatus {
    InLibrary,
    Mismatch,
    FoundOnline,
    NotFound,
}

/// One replacement in the original clipboard text, measured in UTF-8 bytes.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CitationCorrection {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SystemReference {
    /// Stable across edits to a reference. Exposes neither a path nor a key.
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SystemCitation {
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpotlightLibrary {
    pub id: LibraryId,
    pub name: String,
    /// Whether the system may search its titles.
    pub enabled: bool,
    /// Whether the Mac's Shortcuts may use its references, a choice of its own.
    pub shortcuts: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpotlightPage {
    /// Absent when there is no authorized source to index.
    pub revision: Option<Fingerprint>,
    pub entries: Vec<SpotlightReference>,
    pub next: Option<usize>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpotlightReference {
    pub id: String,
    pub title: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpotlightChangeRequest {
    pub library: LibraryId,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpotlightChangeResult {
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShortcutsChangeRequest {
    pub library: LibraryId,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ShortcutsChangeResult {
    pub enabled: bool,
}

/// Uninstall takes out what Ibis added to other apps; repair puts it right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MaintenanceAction {
    Uninstall,
    Repair,
}

/// Without `apply`, the plan. With the plan's fingerprint, it is carried out,
/// unless what would change has changed since the plan was shown.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaintenanceRequest {
    pub action: MaintenanceAction,
    pub apply: Option<Fingerprint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MaintenanceKind {
    Installation,
    Word,
    #[serde(rename = "libreoffice")]
    LibreOffice,
    Obsidian,
    AiApp,
    Cache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MaintenanceOutcome {
    Planned,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct MaintenanceStep {
    pub kind: MaintenanceKind,
    /// What it acts on: an app's name, a vault's folder, or the cache folder.
    pub target: String,
    /// What happens, in a few words.
    pub action: String,
    pub outcome: MaintenanceOutcome,
    #[serde(default)]
    pub detail: String,
    /// The step in the shell's language, ready to list.
    #[serde(default)]
    pub line: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct MaintenanceResult {
    pub action: MaintenanceAction,
    pub steps: Vec<MaintenanceStep>,
    /// Pass back as `apply` to carry out exactly this plan.
    pub plan: Fingerprint,
    pub applied: bool,
    /// The dialog to show, in the shell's language: a title, a message that
    /// lists the steps, and the confirm button. No button means there is
    /// nothing to confirm, only to acknowledge.
    pub title: String,
    pub message: String,
    pub confirm: Option<String>,
    /// The other button: Cancel beside a confirm button, OK alone.
    pub dismiss: String,
}

/// One explicit turn. Setup may prompt for consent, so it must never be replayed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IntegrationRequest {
    pub language: Language,
    pub action: IntegrationAction,
    /// The native app can see its own server and Office containers even when
    /// the helper cannot.
    pub server_ready: Option<bool>,
    pub placement_blocked: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum IntegrationAction {
    WordStatus {},
    SetUpWord {},
    RemoveWord {},
    ObsidianStatus {},
    SetUpVault { path: String },
    RemoveVault { path: String },
    UpdateVault { path: String },
    LibreOfficeStatus {},
    AddToLibreOffice {},
    GoogleDocsStatus {},
    TurnOnGoogleDocs {},
    DisconnectGoogleDocs {},
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct IntegrationButton {
    pub label: String,
    pub action: IntegrationAction,
    pub progress: Option<String>,
    /// Run this locally before asking the engine for the new state.
    pub before: Option<WordEffect>,
    /// Open this page in the browser before asking the engine.
    pub open: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WordEffect {
    StopServer,
    RestartServer,
    RevealFiles,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WordServerChange {
    Start,
    Stop,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct WordCopies {
    pub manifest: String,
    pub add_in_files: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct IntegrationVault {
    pub name: String,
    pub path: String,
    pub status: String,
    pub installed: bool,
    pub toggle: IntegrationAction,
    pub update: Option<IntegrationButton>,
}

/// The new state even after a failed change. All visible text, including
/// recovery instructions, is in the requested language.
#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct IntegrationResult {
    pub status: String,
    pub problem: Option<String>,
    pub button: Option<IntegrationButton>,
    pub vaults: Vec<IntegrationVault>,
    pub copies: Option<WordCopies>,
    pub word_server: Option<WordServerChange>,
    /// Google Docs is turned on: start `ibis gdocs serve` unless it runs
    /// already. It ends by itself once that is turned off.
    #[serde(default)]
    pub docs_server: bool,
}

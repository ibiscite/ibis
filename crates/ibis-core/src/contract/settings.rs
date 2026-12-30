//! What the native Settings window and the engine say to each other.
//! Shells decode these replies and send these requests; the engine answers
//! them. Each type reads back what it writes.
use super::{Fingerprint, language::interface_languages};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Sidebar page identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsPageId {
    General,
    Libraries,
    Citing,
    Editors,
    Sync,
    Shortcuts,
    Ai,
    About,
}

// One choice a Settings row offers: its stored id and its catalogue label.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsOption")]
pub struct OptionLabel {
    pub id: &'static str,
    pub label: &'static str,
}

// The same variants define validation, storage ids and the labels in Settings.
macro_rules! declared_choice {
    ($name:ident, default $default:ident,
     $($variant:ident => ($id:literal, $label:expr)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum $name {
            $(#[serde(rename = $id)] $variant,)+
        }

        impl Default for $name {
            fn default() -> Self {
                Self::DEFAULT
            }
        }

        impl $name {
            pub const DEFAULT: Self = Self::$default;
            pub const OPTIONS: &'static [OptionLabel] = &[
                $(OptionLabel { id: $id, label: $label },)+
            ];

            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)+
                }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl PreferenceType for $name {
            fn read(value: &PreferenceValue) -> Option<Self> {
                match value {
                    PreferenceValue::Choice(id) => Self::from_id(id),
                    PreferenceValue::Switch(_) => None,
                }
            }

            fn value(self) -> PreferenceValue {
                PreferenceValue::Choice(self.id().to_owned())
            }
        }
    };
}

/// An online service Ibis can reach while Online actions is on. Each has its
/// own switch, off until the person turns it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnlineService {
    /// doi.org, Crossref and DataCite: DOI lookups, DOI checks and retraction checks.
    Crossref,
    /// NCBI PubMed and PubMed Central: PMID and PMCID lookups.
    Pubmed,
    /// arXiv: arXiv ID lookups.
    Arxiv,
    /// Open Library: ISBN lookups.
    OpenLibrary,
    /// OpenAlex: title and text lookups.
    Openalex,
    /// Wikidata: item lookups by QID.
    Wikidata,
    ClinicalTrials,
    FederalRegister,
    CourtListener,
    /// Explicit catalogue searches only. Each prefix needs its own grant.
    Dnb,
    Bnf,
    Swisscovery,
    Canada,
    Lab,
    /// The Internet Archive's Wayback Machine: snapshots of links.
    Wayback,
    /// The websites references link to: link checks.
    Websites,
    /// Unpaywall: open-access status by DOI, with the email you give.
    Unpaywall,
    /// ORCID's public registry: names of a work's claimed authors.
    Orcid,
}

impl OnlineService {
    pub const ALL: [Self; 18] = [
        Self::Crossref,
        Self::Pubmed,
        Self::Arxiv,
        Self::OpenLibrary,
        Self::Openalex,
        Self::Wikidata,
        Self::ClinicalTrials,
        Self::FederalRegister,
        Self::CourtListener,
        Self::Dnb,
        Self::Bnf,
        Self::Swisscovery,
        Self::Canada,
        Self::Lab,
        Self::Wayback,
        Self::Websites,
        Self::Unpaywall,
        Self::Orcid,
    ];

    /// The services that look up a reference to add: what the picker's
    /// "Turn on Online actions to add references?" turns on.
    pub const LOOKUP: [Self; 8] = [
        Self::Crossref,
        Self::Pubmed,
        Self::Arxiv,
        Self::OpenLibrary,
        Self::Openalex,
        Self::Wikidata,
        Self::ClinicalTrials,
        Self::FederalRegister,
    ];

    /// The id the settings file and the command line use.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Crossref => "crossref",
            Self::Pubmed => "pubmed",
            Self::Arxiv => "arxiv",
            Self::OpenLibrary => "open-library",
            Self::Openalex => "openalex",
            Self::Wikidata => "wikidata",
            Self::ClinicalTrials => "clinical-trials",
            Self::FederalRegister => "federal-register",
            Self::CourtListener => "court-listener",
            Self::Dnb => "dnb",
            Self::Bnf => "bnf",
            Self::Swisscovery => "swisscovery",
            Self::Canada => "canada",
            Self::Lab => "lab",
            Self::Wayback => "wayback",
            Self::Websites => "websites",
            Self::Unpaywall => "unpaywall",
            Self::Orcid => "orcid",
        }
    }
}

/// Rows stay in wire order, which is also their order in settings.json.
/// Each row gives the wire variant, saved field, type and switch default
/// or choice style, then the label, help line (optionally a longer tooltip),
/// search words, capability, optional systems, optional enabling switch and
/// `quiet` where the label says enough without the help line. Use `general`
/// for automatic placement in the startup group, in declaration order.
#[macro_export]
macro_rules! preference_table {
    ($then:ident $($first:tt)*) => {
        $then! {
            $($first)*
            Appearance appearance: Appearance(Menu) {
                "look-appearance", "look-appearance-description",
                ["settings-appearance-words"], PickerAppearance; quiet },
            Accent accent: Accent(Segmented) {
                "settings-accent", "settings-accent-line",
                [], Always; quiet },
            MonochromeMenuBar monochrome_menu_bar: bool(true) {
                "settings-monochrome-menu-bar", "settings-monochrome-menu-bar-line",
                ["settings-monochrome-menu-bar-words"], ColourMenuBar; quiet },
            InterfaceLanguage interface_language: InterfaceLanguage(Menu) {
                "settings-interface-language", "settings-interface-language-line",
                [], Always },
            BibliographyFormat bibliography_format: BibliographyFormat(Segmented) {
                "settings-bibliography-format", "settings-bibliography-format-line",
                [], Always },
            RecentCitations recent_citations: bool(true) {
                "settings-recent-citations", "settings-recent-citations-line",
                [], Always },
            LearnSearch learn_search: bool(true) {
                "settings-learn-search", "settings-learn-search-line",
                [], Always },
            // The Mac offers Spotlight per library instead.
            SearchLibrary search_library: bool(true) {
                "settings-library-include", "settings-library-include-line",
                [], Always on [Windows, Linux] },
            Density density: Density(Segmented) {
                "picker-native-density", "general-rows-description",
                ["settings-density-words"], Always },
            TextSize text_size: TextSize(Menu) {
                "look-text-size", "look-text-size-line" => "look-text-size-description",
                ["shortcuts-action-text-size", "settings-text-size-words"], PickerAppearance },
            RowAuthors row_authors: bool(true) {
                "settings-row-authors", "settings-row-authors-line",
                ["settings-row-details-words"], Always; quiet },
            RowYear row_year: bool(true) {
                "settings-row-year", "settings-row-year-line",
                ["settings-row-details-words"], Always; quiet },
            RowVenue row_venue: bool(true) {
                "settings-row-venue", "settings-row-venue-line",
                ["settings-row-details-words"], Always; quiet },
            RowCitekey row_citekey: bool(false) {
                "settings-row-citekey", "settings-row-citekey-line",
                [], Always; quiet },
            RowDoi row_doi: bool(false) {
                "settings-row-doi", "settings-row-doi-line",
                [], Always; quiet },
            RowTags row_tags: bool(false) {
                "settings-row-tags", "settings-row-tags-line",
                [], Always; quiet },
            DoubleClickSends double_click_sends: bool(true) {
                "settings-double-click", "settings-double-click-line",
                ["settings-double-click-words"], Always },
            CommandsInSearch commands_in_search: bool(true) {
                "settings-commands-in-search", "settings-commands-in-search-line",
                ["settings-commands-in-search-words"], Always },
            AlwaysAddPage always_add_page: bool(false) {
                "settings-always-add-page", "settings-always-add-page-line",
                ["settings-always-add-page-words"], Always },
            ShowItemType show_item_type: bool(true) {
                "settings-item-type", "settings-item-type-line",
                ["settings-item-type-words"], Always; quiet },
            PickerSize picker_size: PickerSize(Menu) {
                "settings-picker-size", "settings-picker-size-line",
                ["settings-picker-size-words"], Always; quiet },
            RememberSearch remember_search: bool(false) {
                "settings-remember-search", "settings-remember-search-line",
                ["settings-remember-search-words"], Always },
            SearchIcon search_icon: SearchIcon(Menu) {
                "settings-search-icon", "settings-search-icon-line",
                ["settings-search-icon-words"], Always },
            PickerPlacement picker_placement: OpeningPlacement(Menu) {
                "general-placement", "general-placement-description",
                ["general-placement-words"], PickerPlacement; general },
            PreviewPanel preview_panel: bool(false) {
                "settings-preview-panel", "settings-preview-panel-line",
                ["settings-preview-panel-words"], PreviewPanel },
            SmallSurprises small_surprises: bool(true) {
                "general-small-surprises-label", "general-small-surprises-description",
                ["settings-surprises-words"], Always },
            ShowTips show_tips: bool(true) {
                "general-show-tips-label", "general-show-tips-description",
                ["settings-tips-words"], Always },
            ShowCopyReceipt show_copy_receipt: bool(true) {
                "general-show-copy-receipt-label", "general-show-copy-receipt-description",
                ["settings-copied-text-words"], Always },
            ShowCopiedText show_copied_text: bool(true) {
                "general-show-copied-text-label", "general-show-copied-text-description",
                ["settings-copied-text-words"], Always if ShowCopyReceipt },
            Paste paste: bool(true) {
                "general-paste-label", "general-paste-description",
                ["settings-paste-words"], NativePaste },
            OnlineActions online_actions: bool(true) {
                "settings-online-actions", "settings-permission-online-line" => "settings-online-actions-help",
                ["settings-online-actions-words"], Always },
            GiveBackClipboard give_back_clipboard: bool(true) {
                "picker-native-settings-give-back", "picker-native-settings-give-back-line" => "picker-native-settings-give-back-description",
                ["picker-native-settings-give-back-words"], ClipboardRestore if Paste },
            WordFields word_fields: bool(true) {
                "settings-word-fields", "settings-word-fields-line",
                ["settings-word-fields-words"], WordPane },
        }
    };
}

/// Every row of Settings: a preference's row is named by the table above, a
/// key's by its command, and only the others are named here.
macro_rules! settings_rows {
    ($($id:ident $([$row:ident, $section:ident, $order:literal])? => $body:tt)* @buttons $($rest:tt)*) => {
        $crate::preference_table!(settings_row_ids {
            Shortcut,
            GeneralShortcut,
            AboutDiagnostics,
            ReloadLibrary,
            LibraryDetails,
            /// zotero.org libraries, read without the Zotero app.
            ZoteroWeb,
            /// A `.bib` at a web address, read-only.
            SharedBib,
            ImportPreflight,
            KeptBib,
            ZoteroProfile,
            DefaultFormat,
            DefaultKeyFormat,
            AppFormats,
            CitationLocale,
            ShortcutPortal,
            AiPermission,
            ResetPickerKeys,
            ImportSettings,
            ExportSettings,
            BackupFolder,
            CopyDiagnostics,
            AboutVersion,
            AboutLicence,
            OpenSourceLicences,
            AboutLinks,
            PasteAccess,
            LoginItem,
            Library,
            AiApps,
            Updates,
            AutomaticUpdates,
            UpdateChannel,
            PinnedStyles,
            CustomStyles,
            Projects,
            ClearHistory,
            ClearSearchHistory,
            ScreenAccess,
            PauseAi,
            InstallCli,
            ConnectionLibreOffice,
            ConnectionGoogleDocs,
            OnlineServices,
            UnpaywallEmail,
            SettingsFile,
            ResetSettings,
            RepairIbis,
            RemoveIbis,
            WordPane,
            ObsidianVaults,
            EditorEndpoint,
            KeyReaderFind,
            KeyReaderNextMatch,
            KeyReaderPreviousMatch,
            KeyReaderGoToPage,
            KeyReaderBack,
            KeyReaderForward,
            KeyReaderSidebar,
            KeyReaderZoomIn,
            KeyReaderZoomOut,
            KeyReaderZoomReset,
            KeyReaderPrint,
            KeyHomeFind,
            KeyHomeAdd,
            KeyHomeDetails,
            KeyHomeRefresh,
            $($($row,)?)*
        });
    };
}
macro_rules! settings_row_ids {
    ({ $($(#[$doc:meta])* $row:ident,)* } $($preference:ident $field:ident: $type:ident $control:tt $words:tt,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema, Deserialize, Hash)]
        #[serde(rename_all = "kebab-case")]
        #[schemars(rename = "SettingsRowId")]
        pub enum SettingsRowId {
            $($(#[$doc])* $row,)*
            $($preference,)*
        }
    };
}
picker_commands!(settings_rows);

/// A value as a Settings row sends it: a switch's state or a choice's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PreferenceValue {
    Switch(bool),
    Choice(String),
}

/// How one preference's type reads and writes a row's value.
pub trait PreferenceType: Sized {
    /// The value, if it is one this type holds.
    fn read(value: &PreferenceValue) -> Option<Self>;
    fn value(self) -> PreferenceValue;
}

impl PreferenceType for bool {
    fn read(value: &PreferenceValue) -> Option<Self> {
        match value {
            PreferenceValue::Switch(on) => Some(*on),
            PreferenceValue::Choice(_) => None,
        }
    }

    fn value(self) -> PreferenceValue {
        PreferenceValue::Switch(self)
    }
}

macro_rules! wire_preferences {
    ($($variant:ident $field:ident: $type:ident $control:tt $row:tt,)*) => {
        /// A preference, named as Settings rows bind it and `settings/change` sets it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "snake_case")]
        #[schemars(rename = "SettingsPreference")]
        pub enum Preference {
            $($variant,)*
        }

        impl Preference {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            pub const fn file_key(self) -> &'static str {
                match self { $(Self::$variant => stringify!($field),)* }
            }
        }

        /// Each preference's saved value, or its default when unset.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[schemars(rename = "SettingsPreferences")]
        pub struct Preferences {
            $(pub $field: $type,)*
        }

        impl Preferences {
            /// One preference's value, as its row shows it.
            pub fn value(&self, key: Preference) -> PreferenceValue {
                match key {
                    $(Preference::$variant => self.$field.value(),)*
                }
            }
        }
    };
}

preference_table!(wire_preferences);

declared_choice! {
    Appearance, default System,
    System => ("system", "look-system"),
    Light => ("light", "look-light"),
    Dark => ("dark", "look-dark"),
}

declared_choice! {
    Density, default Medium,
    Small => ("small", "general-density-small"),
    Medium => ("medium", "general-density-medium"),
    Large => ("large", "general-density-large"),
}

declared_choice! {
    TextSize, default Default,
    Smaller => ("smaller", "look-text-smaller"),
    Default => ("default", "look-default-text"),
    Larger => ("larger", "look-larger-text"),
}

declared_choice! {
    Accent, default System,
    System => ("system", "look-system"),
    Ibis => ("ibis", "settings-accent-ibis"),
}

macro_rules! interface_language_choice {
    ($($variant:ident => $tag:literal, $name:literal, $direction:ident, $review:ident;)+) => {
        declared_choice! {
            InterfaceLanguage, default System,
            System => ("system", "look-system"),
            $($variant => ($tag, concat!("language-name-", $tag)),)+
        }
    };
}
interface_languages!(interface_language_choice);

declared_choice! {
    BibliographyFormat, default RichText,
    RichText => ("rich-text", "settings-bibliography-rich-text"),
    PlainText => ("plain-text", "settings-bibliography-plain-text"),
}

declared_choice! {
    PickerSize, default Standard,
    Compact => ("compact", "settings-picker-compact"),
    Standard => ("standard", "settings-picker-standard"),
    Large => ("large", "settings-picker-large"),
}

declared_choice! {
    SearchIcon, default Bird,
    Bird => ("bird", "settings-search-icon-bird"),
    Magnifier => ("magnifier", "settings-search-icon-magnifier"),
    None => ("none", "settings-search-icon-none"),
}

declared_choice! {
    OpeningPlacement, default Sentence,
    Sentence => ("sentence", "general-placement-sentence"),
    Centre => ("centre", "general-placement-centre"),
    Side => ("side", "general-placement-side"),
    TopLeft => ("top-left", "general-placement-top-left"),
    TopRight => ("top-right", "general-placement-top-right"),
    BottomLeft => ("bottom-left", "general-placement-bottom-left"),
    BottomRight => ("bottom-right", "general-placement-bottom-right"),
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsReadRequest {
    Read {},
    Discover {},
    Act { input: SettingsAct },
}

/// Only a press requires the exact screen. An edit names its control and desired value.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "act", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsAct {
    Show {
        page: SettingsPageId,
        detail: Option<SettingsDetailTarget>,
    },
    Refresh {},
    Back {
        screen: u64,
    },
    Filter {
        query: String,
    },
    Press {
        screen: u64,
        id: String,
    },
    Choose {
        id: String,
        option: String,
    },
    Set {
        id: String,
        on: bool,
    },
    Enter {
        id: String,
        text: String,
    },
    Finished {
        screen: u64,
        success: bool,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsScreen {
    pub number: u64,
    pub title: String,
    pub pages: Vec<SettingsTab>,
    pub open: SettingsPageId,
    pub back: bool,
    pub search: Option<String>,
    pub body: Vec<SettingsSection>,
    pub working: bool,
    pub effect: Option<SettingsDetailAction>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsTab {
    pub id: SettingsPageId,
    pub title: String,
    pub symbol: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsSection {
    pub title: Option<String>,
    pub footer: Option<String>,
    pub collapsed: bool,
    pub rows: Vec<SettingsLine>,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct SettingsLine {
    pub origin: Option<SettingsRowId>,
    pub label: String,
    pub description: String,
    pub help: Option<String>,
    pub timestamp: Option<u64>,
    pub key: Option<String>,
    pub parts: Vec<SettingsPart>,
    pub disabled: bool,
    pub link: bool,
    pub trailing: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SettingsPart {
    Button {
        id: String,
        label: String,
        main: bool,
    },
    Switch {
        id: String,
        on: bool,
        enabled: bool,
    },
    Choice {
        id: String,
        selected: String,
        options: Vec<SettingsCatalogueOption>,
        segmented: bool,
    },
    Field {
        id: String,
        value: String,
        placeholder: String,
        typed: SettingsTextKind,
        submit: Option<String>,
    },
    Native {
        slot: SettingsSlot,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsSlot {
    Shortcut,
    Library,
    Login,
    Integration,
    System,
    Palette,
    Sample,
    Brand,
    Additions,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsAiRequest {}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsAiOperation {
    Connect,
    Remove,
}

/// Change the connection described by the row the person saw.
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsAiChangeRequest {
    pub app: String,
    pub operation: SettingsAiOperation,
    pub revision: Fingerprint,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiAction {
    pub label: String,
    pub request: SettingsAiChangeRequest,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiApp {
    pub connected: bool,
    pub config: Option<String>,
    pub adding_enabled: bool,
    pub search_enabled: bool,
    pub managed: bool,
    pub search_grant: Option<SettingsGrantAttribution>,
    pub outputs_grant: Option<SettingsGrantAttribution>,
    pub outputs_enabled: bool,
    pub edit_library: Option<super::LibraryId>,
    pub edit_grant: Option<SettingsGrantAttribution>,
    pub highlights_grant: Option<SettingsGrantAttribution>,
    pub highlights_enabled: bool,
    pub libraries: Vec<SettingsAiLibrary>,
    pub activity: Vec<SettingsAiActivity>,
    pub id: String,
    pub name: String,
    pub status: String,
    /// The reviewed local command or entry. Previous credentials stay private.
    pub preview: Option<String>,
    pub action: Option<SettingsAiAction>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiResult {
    pub apps: Vec<SettingsAiApp>,
    pub setup: Option<String>,
    pub reveal: String,
    pub search: String,
    pub online: String,
    pub attachments: String,
    pub allow_once: String,
    pub remember: String,
    pub off: String,
    pub connect_for_controls: String,
    pub recent: String,
    pub clear: String,
    pub manual_adding: bool,
    pub manual_highlights: bool,
    pub log_queries: bool,
    pub paused: bool,
    pub queries: String,
    pub libraries: Vec<SettingsAiLibrary>,
    pub outcome: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiActivity {
    pub succeeded: bool,
    pub time: u64,
    pub tool: String,
    pub library: Option<super::LibraryId>,
    pub query: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsAttachmentGrant {
    Off,
    Once,
    Remember,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsGrantActor {
    Settings,
    CommandLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct SettingsGrantAttribution {
    pub by: SettingsGrantActor,
    pub time: u64,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiLibrary {
    pub id: super::LibraryId,
    pub name: String,
    pub grant: SettingsAttachmentGrant,
    pub override_grant: Option<SettingsAttachmentGrant>,
    pub granted: Option<SettingsGrantAttribution>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsChangeRequest {
    SetProjectFormat {
        name: String,
        format: String,
    },
    RemoveProject {
        name: String,
    },
    /// Set one preference to a value its row offers.
    Set {
        key: Preference,
        value: PreferenceValue,
    },
    /// Save the opening shortcut here; none returns to the default.
    SetShortcut {
        binding: Option<String>,
    },
    SetEditorEndpoint {
        on: bool,
    },
    /// Save the key of one Shortcuts row here; none returns to the default,
    /// and Backspace or Delete alone takes the key away. The engine refuses a
    /// key the system or another Ibis key uses.
    SetKey {
        row: SettingsRowId,
        binding: Option<String>,
    },
    /// Change a remembered app's choice, or forget it when the choice is absent.
    SetAppDelivery {
        app: String,
        choice: Option<crate::destination::AppPaste>,
    },
    ChooseFile {
        file: String,
    },
    ChooseZotero {},
    /// Make an empty `.bib` at this absolute path and choose it. Never over
    /// something that is already there.
    StartFile {
        file: String,
    },
    /// Someone changed the kept `.bib`: keep a copy of it next to it and write
    /// Ibis's own version, exactly as compared.
    ReplaceKeptBib {
        confirm: Fingerprint,
    },
    RestoreNightly {},
    /// Put every setting back as it came, keeping the library, this
    /// computer's grants and writing data. Keys Ibis does not know go too.
    ResetAll {},
    ResetPage {
        page: SettingsPageId,
    },
    /// Put one row back as it came, as a page reset does for each of its rows.
    ResetRow {
        row: SettingsRowId,
    },
    ResetPickerKeys {},
    ClearHistory {},
    ClearSearchHistory {},
    PauseAi {
        paused: bool,
    },
    SetAiSearch {
        app: String,
        enabled: bool,
    },
    SetAiEdits {
        app: String,
        library: super::LibraryId,
        enabled: bool,
    },
    SetAiOutputs {
        app: String,
        enabled: bool,
    },
    /// Let an app read the person's own highlights and comments.
    SetAiHighlights {
        app: String,
        enabled: bool,
    },
    SetAiAdding {
        app: String,
        enabled: bool,
    },
    SetProjectAppend {
        name: String,
        enabled: bool,
    },
    SetAttachmentText {
        app: Option<String>,
        library: super::LibraryId,
        grant: Option<SettingsAttachmentGrant>,
    },
    /// Turn one online service on or off.
    SetOnlineService {
        service: OnlineService,
        on: bool,
    },
    /// The fingerprint of the displayed suggestion, "off", or None to ask again.
    SetUniversityLibrary {
        decision: Option<String>,
    },
    SetAiQueryLog {
        enabled: bool,
    },
    ClearAiActivity {
        app: String,
    },
    SetPinnedStyle {
        style: String,
        pinned: bool,
    },
    SetDefaultFormat {
        format: Option<String>,
    },
    SetDefaultKeyFormat {
        format: Option<String>,
    },
    /// Done records both choices together, only on the first introduction.
    FinishWelcome {
        place: WritingPlace,
        practiced: bool,
    },
    SetCitationLocale {
        locale: Option<String>,
    },
    SetAppFormat {
        app: crate::destination::AppId,
        format: Option<String>,
    },
    ForgetApp {
        app: crate::destination::AppId,
    },
    SetZoteroProfile {
        profile: Option<String>,
    },
    SetZoteroLibrary {
        group: Option<u64>,
        include: bool,
    },
    /// Read this zotero.org library, or stop; the first one replaces the
    /// library chosen before, with Undo.
    SetZoteroWebLibrary {
        /// `user/ID` or `group/ID`.
        #[schemars(regex(pattern = r"^(user|group)/[1-9][0-9]{0,18}$"))]
        library: String,
        include: bool,
    },
    /// Ask zotero.org for changes to the chosen libraries now, and answer
    /// once it has replied.
    SyncZoteroWeb {},
    /// Have Zotero ask the person whether Ibis may add to it, and answer at
    /// once: Zotero keeps its question open in its own window.
    AskZotero {},
    /// The text typed or the file chosen for one entry; none clears what the
    /// entry keeps. Apps send back the entry their control came with.
    Enter {
        entry: SettingsEntry,
        #[schemars(length(max = 4096))]
        text: Option<String>,
    },
    SetZoteroBetterBibtex {
        enabled: bool,
    },
    /// Let attachment files a library names outside its own folder and
    /// Zotero's folders be opened, read and packed, on this computer.
    SetOutsideFiles {
        enabled: bool,
    },
    UndoReset {
        token: u64,
    },
    /// Apply the settings another computer kept in the backup folder. The
    /// reply carries an Undo, as a restore does.
    ApplyFolderBackup {
        identity: Fingerprint,
    },
    /// Keep this computer's settings over the copy another computer kept;
    /// that copy is not offered again.
    KeepMySettings {
        identity: Fingerprint,
    },
}

/// An engine-declared destination within the Settings window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsDetailTarget {
    Library {},
    ZoteroProfile {},
    ZoteroGroups {},
    /// zotero.org libraries: the API key, the libraries it reads, and sync.
    ZoteroWeb {},
    /// A group's `.bib` at a web address: choose the address to read.
    SharedBib {},
    DefaultFormat {},
    DefaultKeyFormat {},
    CitationLocale {},
    PinnedStyles {},
    CustomStyles {},
    Projects {},
    Project {
        name: String,
    },
    ProjectFormat {
        name: String,
    },
    Remembered {},
    RememberedApp {
        app: crate::destination::AppId,
    },
    AppFormat {
        app: crate::destination::AppId,
    },
    Assistants {},
    AssistantGrants {},
    Assistant {
        id: String,
    },
    Import {},
    ImportPreflight {
        file: Option<String>,
    },
    /// The `.bib` Ibis keeps of the open libraries: its file and last write.
    KeptBib {},
    Export {},
    /// Keep a copy in a synced folder, and review copies other computers keep there.
    BackupFolder {},
    InstallCli {},
    ProjectLicence {},
    Licences {},
    ComponentLicence {
        id: String,
    },
    AboutLinks {},
    AboutVersion {},
    Diagnostics {},
    PauseAi {},
    OnlineServices {},
    ClearHistory {},
    ClearSearchHistory {},
    ResetPickerKeys {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsDetailRequest {
    pub target: SettingsDetailTarget,
    pub query: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SettingsDetailControl {
    Button {
        label: String,
        action: SettingsDetailAction,
        /// The page's one main action, which takes the accent colour; every
        /// other button stays plain.
        main: bool,
    },
    Toggle {
        on: bool,
        action: Option<SettingsDetailAction>,
    },
    Choice {
        selected: String,
        options: Vec<SettingsDetailChoice>,
    },
    /// One line the person types, sent with `label` as SettingsChangeRequest::Enter.
    Text {
        /// What the field starts as.
        value: String,
        placeholder: String,
        label: String,
        typed: SettingsTextKind,
        entry: SettingsEntry,
        return_to_parent: bool,
    },
}

/// What a typed text or a chosen file is for. Each entry is declared here and
/// saved in one place in the engine; apps only pass it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsEntry {
    /// A token: kept in this computer's password store, never in the settings file.
    Account {
        /// The name `ibis accounts` takes, or `zotero.org`, whose key is checked there before it is kept.
        account: String,
    },
    /// The web address of a shared `.bib`: fetched once, then saved in the
    /// settings file as the chosen library.
    SharedBib {},
    /// A project's name; without an existing one it makes a project.
    ProjectName {
        existing: Option<String>,
    },
    /// The `.bib` of a project.
    ProjectFile {
        name: String,
    },
    /// A domain alone. Clear it to use Zotero's again.
    UniversityDomain {},
    /// The email Unpaywall asks callers for; none turns Unpaywall off.
    UnpaywallEmail {},
    /// A `.bib` of the open libraries, current as they change. An existing
    /// file must be one Ibis wrote.
    KeptBib {},
    /// Where a copy of the settings is kept. The folder itself stays on this computer.
    BackupFolder {},
    ImportSettings {},
    ExportSettings {},
    /// A citation style to add.
    Style {},
    /// Where the command line tool goes; none is the system's usual place.
    CliFolder {},
}

impl SettingsEntry {
    pub fn typed(&self) -> SettingsTextKind {
        match self {
            // The address of a shared `.bib` can hold a token.
            Self::Account { .. } | Self::SharedBib {} => SettingsTextKind::Secret,
            Self::UnpaywallEmail {} => SettingsTextKind::Email,
            Self::UniversityDomain {} => SettingsTextKind::Address,
            _ => SettingsTextKind::Plain,
        }
    }
}

/// What a person types in a field, so each system can offer the right keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsTextKind {
    Plain,
    Email,
    Address,
    /// Covered as it is typed, always blank at first, and cleared before it is sent.
    Secret,
}

/// The system's own file chooser, with everything it needs to be opened.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsFilePicker {
    pub kind: SettingsFileKind,
    /// The chooser's title, where the system shows one.
    pub title: String,
    /// The chooser's button, where the system lets it be named.
    pub button: String,
    pub extensions: Vec<String>,
    /// The file name to start with.
    pub name: Option<String>,
    /// The chosen file is this entry's text. Without one the file is only looked
    /// at, in SettingsDetailTarget::ImportPreflight.
    pub entry: Option<SettingsEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsFileKind {
    Open,
    Save,
    Folder,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsDetailChoice {
    pub id: String,
    pub label: String,
    pub action: SettingsDetailAction,
}

/// The effect a control requests. Settings edits use the same turns as the
/// rest of the window. Shells implement the native effects such as copying
/// text, revealing a file or presenting a file chooser.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SettingsDetailAction {
    Command {
        row: SettingsRowId,
    },
    Navigate {
        target: SettingsDetailTarget,
    },
    Page {
        page: SettingsPageId,
    },
    Refresh {},
    Change {
        request: SettingsChangeRequest,
        return_to_parent: bool,
    },
    Agent {
        request: SettingsAiChangeRequest,
    },
    Copy {
        text: String,
    },
    CopyDiagnostics {},
    Reveal {
        path: String,
    },
    OpenLink {
        url: String,
    },
    PickFile {
        picker: SettingsFilePicker,
    },
    InstallUserPath {
        directory: String,
    },
}

/// The channel shared by the desktop updaters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    Stable,
    Nightly,
}

/// The desktop updater, asked by the app.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum UpdatesRequest {
    /// What the last check found, without going online.
    Read {},
    /// Look for a newer build. An automatic check is skipped while the last
    /// one is fresh or checks are off; `now` is the person pressing Check Now.
    Check { now: bool },
    /// Download the newer build and check it before relaunch.
    Install {},
    /// Turn automatic checks on or off.
    SetChecks { on: bool },
    /// Take updates from this channel.
    SetChannel { channel: UpdateChannel },
}

/// The states Settings declares for its Updates row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UpdatesState {
    Never,
    Checked,
    Available,
    Failed,
    /// Downloaded and checked, ready for relaunch.
    Ready,
}

impl UpdatesState {
    /// The state's id in the Settings declaration, as on the wire.
    pub fn id(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Checked => "checked",
            Self::Available => "available",
            Self::Failed => "failed",
            Self::Ready => "ready",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdatesResult {
    /// False where this app does not update itself here, such as a local build.
    pub available: bool,
    pub state: UpdatesState,
    /// The newer version, in Available and Ready.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The status line in the person's words. In Checked, `{IBIS_VALUE}`
    /// marks where the shell puts the time of `checked_at`.
    pub text: String,
    /// Seconds since 1970 of the last check, for the shell to show "Last checked".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<u64>,
    /// The release page, for "What's New".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Native schedulers use this interval for automatic checks.
    pub interval_seconds: u64,
    /// Run the engine's replacement child and quit once safe to restart.
    pub restart: bool,
    pub checks: bool,
    pub channel: UpdateChannel,
    /// The package manager that updates this copy, such as Nix. `available`
    /// is then false and `text` says to update Ibis with it: the shell shows
    /// the line without a button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_by: Option<String>,
    /// The tray or menu bar item while a newer version waits, such as
    /// "Update to Ibis 0.5.0…"; it opens Settings, where Install is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu_label: Option<String>,
}

/// A library file another reference manager has open.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct FoundLibrary {
    pub file: String,
    /// The file's name.
    pub name: String,
    /// Where Ibis found it, in words: "Open in JabRef".
    pub found_in: String,
}

/// Where the person's references are: the same rows in Welcome, the picker with
/// nothing chosen, and Settings. A title, a line under it, one button per way,
/// in this order, then Cancel. Welcome lists the found files after a `first` row.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsLibrarySources {
    pub title: String,
    /// Only what the rows do not say, else empty.
    pub hint: String,
    pub sources: Vec<SettingsLibrarySource>,
    pub manager: SettingsManagerLine,
    /// The name the save dialog starts with, for `new-file`.
    pub new_file: String,
    pub cancel: String,
}

/// One quiet line under the ways, for someone who wants to collect and
/// organize papers: Ibis leaves that to a reference manager.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsManagerLine {
    pub line: String,
    pub link: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsLibrarySource {
    pub id: SettingsLibrarySourceId,
    pub label: String,
    /// What choosing it means, for Welcome's rows.
    pub line: String,
    /// Found here while no other library is in use: Welcome lists it before the found files.
    pub first: bool,
}

/// What a Choose Library button does. `zotero` and `previous-zotero` send
/// `ChooseZotero` and `RestoreNightly`; `file` opens the system's file chooser
/// and `new-file` its save dialog, which sends `StartFile`; `zotero-web` opens
/// the zotero.org detail page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsLibrarySourceId {
    PreviousZotero,
    Zotero,
    File,
    NewFile,
    ZoteroWeb,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PreviousNightlyZotero {
    Available,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingPlaceId {
    GoogleDocs,
    Word,
    Latex,
    Markdown,
    Anywhere,
    LibreOffice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingMomentId {
    Cite,
    Page,
    Style,
    Library,
    Ready,
}

/// The picker reports these events independently. Citing never implies typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PracticeProgress {
    Opened,
    Typed,
    Submitted,
}

/// One native interaction. The window holds the state across close and reopen.
/// No settings, library or delivery operation runs through this method.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WelcomeRequest {
    pub action: WelcomeAction,
    pub state: Option<WelcomeState>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WelcomeAction {
    Start {
        first_run: bool,
        question: bool,
    },
    Question,
    Choose {
        place: OnboardingPlaceId,
    },
    Next,
    Skip,
    Back,
    Opened,
    Typed,
    CancelPractice,
    Land {
        items: Vec<super::CitationItem>,
        text: String,
    },
    Style {
        output: String,
    },
    /// Jump directly to a review picture.
    Show {
        moment: OnboardingMomentId,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct WelcomeResult {
    pub state: WelcomeState,
    pub effect: WelcomeEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WelcomeEffect {
    None,
    Practice,
    Finish,
    Close,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct WelcomeState {
    pub first_run: bool,
    pub opening: bool,
    pub question: bool,
    pub place: Option<OnboardingPlaceId>,
    pub moment: OnboardingMomentId,
    pub history: Vec<OnboardingMomentId>,
    pub instruction: Option<PracticeProgress>,
    pub landed: bool,
    pub practiced: bool,
    pub cited: Vec<WelcomeCitation>,
    pub output: String,
    pub style: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct WelcomeCitation {
    pub moment: OnboardingMomentId,
    pub items: Vec<super::CitationItem>,
    pub text: String,
    pub output: String,
}

/// Where someone writes, as Welcome asks it on every system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WritingPlace {
    Latex,
    Markdown,
    Word,
    LibreOffice,
    GoogleDocs,
    Anywhere,
}

/// The backup folder as Settings shows it. The folder's full path is in the
/// settings file; this carries only what the person reads.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsBackupFolder {
    /// The folder's own name, such as "Ibis" in iCloud Drive.
    pub name: String,
    /// Settings another computer kept there that this one has not reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<SettingsFolderOffer>,
    /// Why the copy there cannot be used now, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsFolderOffer {
    /// Identifies the copy alone, so notifications survive local edits.
    pub copy_fingerprint: Fingerprint,
    /// Identifies this copy and the changes reviewed against local settings.
    pub identity: Fingerprint,
    /// "Newer settings from your Mac", in words.
    pub text: String,
    /// When the other computer saved them, in seconds since 1970.
    pub saved_at: u64,
    /// What applying them changes here, before and after.
    pub changes: Vec<SettingsFolderChange>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsFolderChange {
    /// The setting's name in Settings, or its key in the settings file.
    pub setting: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsRowState {
    pub row: SettingsRowId,
    pub text: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<SettingsScreen>,
    /// Whether an explicit shortcut may name the local manuscript in front.
    pub can_suggest_manuscript: bool,
    /// A private announcement after a native copy without a delivery ticket.
    pub copy_confirmation: Option<String>,
    /// An invented reference rendered with the current picker fields.
    pub appearance_sample: super::picker::PickerRow,
    pub tray_library: super::picker::TrayLibrary,
    pub tray_paste: super::picker::TrayPaste,
    /// Citation and bibliography commands for confirmed deliveries, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_copies: Vec<super::picker::RecentCopy>,
    pub preferences: Preferences,
    pub changed_rows: Vec<SettingsRowId>,
    pub default_format: Option<String>,
    pub default_key_format: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<SettingsProject>,
    pub app_formats: Vec<SettingsAppFormat>,
    pub pinned_styles: Vec<SettingsCatalogueOption>,
    pub pause_ai: bool,
    pub citation_locale: Option<String>,
    pub zotero_profile: Option<String>,
    pub zotero_selection: Option<SettingsZoteroSelection>,
    /// The zotero.org libraries chosen, as `user/ID` or `group/ID`, when
    /// zotero.org is the library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zotero_web: Vec<String>,
    pub zotero_better_bibtex: bool,
    /// Attachment files outside library folders may be opened, read and packed.
    pub outside_files: bool,
    pub app_deliveries: Vec<AppDelivery>,
    pub shortcut: Option<String>,
    /// Each picker command's keys on this system, primary first: a custom
    /// key or the default, then fixed aliases. Empty means menu only.
    pub keys: Vec<SettingsKey>,
    /// The keys of the Ibis window, by what they do there.
    pub home_shortcuts: Vec<super::home::HomeShortcut>,
    /// Why the key just asked for was not saved; nothing changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_refusal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_undo: Option<SettingsUndo>,
    /// The folder this computer keeps a settings copy in, when one is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_folder: Option<SettingsBackupFolder>,
    /// The saved libraries: one today, or none before one is chosen.
    pub libraries: Vec<SettingsLibrary>,
    pub library_extensions: Vec<String>,
    pub editor_endpoint: SettingsEditorEndpoint,
    /// The online services switched on.
    pub online_services: Vec<OnlineService>,
    /// A short state word, such as On or Off, for rows that open a page of
    /// their own. A detail row without a button that has a word here is a
    /// link: it shows the word, dimmed, with a chevron, and opens its detail.
    /// For a text row it is the saved text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_states: Vec<SettingsRowState>,
    /// No library is chosen and Welcome has not been finished.
    pub first_run: bool,
    /// The `.bib` Ibis keeps of the open libraries, if one is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_bib: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_nightly_zotero: Option<PreviousNightlyZotero>,
    /// Library files other reference managers have open (JabRef), for setup
    /// to offer in one click. Only a discovery read fills it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found_libraries: Option<Vec<FoundLibrary>>,
    /// The ways to choose a library, in order and in words: one Choose
    /// Library sheet on every system. Only a discovery read fills it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_sources: Option<SettingsLibrarySources>,
    pub file: SettingsFile,
    pub version: String,
    pub about_links: Vec<AboutLink>,
    pub version_label: String,
    pub licence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_commit: Option<String>,
}

impl SettingsResult {
    /// The state word or saved text of one row.
    pub fn row_state(&self, row: SettingsRowId) -> Option<&str> {
        self.row_states
            .iter()
            .find(|state| state.row == row)
            .map(|state| state.text.as_str())
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsProject {
    pub name: String,
    pub format: Option<SettingsCatalogueOption>,
    /// The bibliography's file name for display.
    pub bibliography: Option<String>,
    pub append_to_bibliography: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsZoteroSelection {
    pub personal: bool,
    pub groups: Vec<u64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct AboutLink {
    pub label: String,
    pub url: String,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct SettingsEditorEndpoint {
    pub on: bool,
    /// Contains the private token. For display and copying in Settings only.
    pub address: Option<String>,
    pub note: Option<String>,
}

/// A remembered app on this system. The editor never gets its identity binding.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct AppDelivery {
    pub app: String,
    pub name: String,
    pub choice: crate::destination::AppPaste,
    pub can_paste: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsUndo {
    pub token: u64,
    pub text: String,
    pub label: String,
    pub seconds: u32,
}

/// The one file every setting lives in.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsFile {
    pub path: String,
    /// What Ibis cannot use in the file: a mistake it cannot read, or settings it does not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `settings/file`: write the settings file if it is not there yet and name
/// it for an editor. It answers even when the file cannot be read.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsFileRequest {}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsLibrary {
    /// Reopening after a settings change may refresh local data. Sources
    /// requiring an explicit online reload must use the kept copy instead.
    pub reload_after_settings: bool,
    pub name: String,
    pub file: Option<String>,
    /// A missing file is distinct from an unreadable source. This read does not open it.
    pub missing: bool,
    /// One short line on the library's state, such as "Ready · 1,204 references".
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<SettingsFix>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsKey {
    /// The Shortcuts row that changes this key. A key without one is fixed: it is
    /// listed so that the opening shortcut can't take it.
    pub row: Option<SettingsRowId>,
    pub keys: Vec<super::picker::PickerKeyChord>,
    /// The primary key is a custom one, or was taken away; Reset returns to the default.
    pub custom: bool,
}

/// The one action that repairs a library row, with the words for its button.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsFix {
    pub id: super::picker::PickerFix,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ZoteroPresence {
    Available,
    AccessOff,
    /// Not running, but its library is on this computer and can be read.
    Closed,
    Absent,
}

/// Choices taken from the bundled format, locale and local Zotero catalogues.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "catalogue", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsCatalogueRequest {
    Formats { query: Option<String> },
    AppFormats { query: Option<String> },
    Locales { query: Option<String> },
    Styles { query: Option<String> },
    ZoteroProfiles,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsCatalogueOption {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsAppFormat {
    pub name: String,
    pub app: crate::destination::AppId,
    pub format: SettingsCatalogueOption,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsCatalogueResult {
    pub options: Vec<SettingsCatalogueOption>,
}

/// The project licence, the third-party inventory, or a single component's text.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsLicencesRequest {
    Project {},
    List {},
    View { component: String },
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsLicence {
    pub id: String,
    pub name: String,
    pub version: String,
    pub expression: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsLicencesResult {
    pub components: Vec<SettingsLicence>,
    pub text: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WelcomeLookupRequest {
    pub doi: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct WelcomeLookupResult {
    pub citation: String,
}

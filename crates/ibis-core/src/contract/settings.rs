//! What the native Settings window and the engine say to each other.
//! Shells decode these replies and send these requests; the engine answers
//! them. Each type reads back what it writes.
use super::Fingerprint;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Sidebar pages in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsPageId {
    General,
    Picker,
    Citing,
    Libraries,
    Connections,
    Shortcuts,
    Permissions,
    Advanced,
    About,
    Word,
    LibreOffice,
    Editors,
    Ai,
    Online,
    Doi,
    Retractions,
    Links,
}

impl SettingsPageId {
    pub const ALL: [Self; 17] = [
        Self::General,
        Self::Picker,
        Self::Citing,
        Self::Libraries,
        Self::Connections,
        Self::Shortcuts,
        Self::Permissions,
        Self::Advanced,
        Self::About,
        Self::Word,
        Self::LibreOffice,
        Self::Editors,
        Self::Ai,
        Self::Online,
        Self::Doi,
        Self::Retractions,
        Self::Links,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema, Deserialize, Hash)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsRowId")]
pub enum SettingsRowId {
    Shortcut,
    GeneralShortcut,
    AboutUpdates,
    AboutDiagnostics,
    ReloadLibrary,
    ZoteroProfile,
    DefaultFormat,
    AppFormats,
    CitationLocale,
    DoubleClickSends,
    CommandsInSearch,
    ShowItemType,
    PickerSize,
    RememberSearch,
    SearchIcon,
    ShortcutPortal,
    AiPermission,
    OnlinePermission,
    EditorPermission,
    ResetPickerKeys,
    ImportSettings,
    ExportSettings,
    CopyDiagnostics,
    AboutVersion,
    AboutLicence,
    OpenSourceLicences,
    AboutLinks,
    Paste,
    AppDeliveries,
    OnlineActions,
    GiveBackClipboard,
    PasteAccess,
    WordFields,
    LoginItem,
    Library,
    AiApps,
    Updates,
    AutomaticUpdates,
    Appearance,
    Density,
    TextSize,
    RowAuthors,
    RowYear,
    RowVenue,
    RowCitekey,
    RowDoi,
    RowTags,
    SearchLibrary,
    UpdateChannel,
    Accent,
    InterfaceLanguage,
    BibliographyFormat,
    PinnedStyles,
    CustomStyles,
    RecentCitations,
    ClearHistory,
    ScreenAccess,
    PauseAi,
    InstallCli,
    ConnectionWord,
    ConnectionLibreOffice,
    ConnectionEditors,
    ConnectionAi,
    ConnectionOnline,
    ConnectionDoi,
    ConnectionRetractions,
    ConnectionLinks,
    PreviewPanel,
    SmallSurprises,
    SettingsFile,
    ResetSettings,
    OpenPicker,
    WordPane,
    TryPractice,
    EditorEndpoint,
    ShowShortcutCard,
    // One row per picker command whose key a person may change.
    KeyPage,
    KeyPeek,
    KeyFormat,
    KeyKeepOrder,
    KeyUndo,
    KeyStartOver,
    KeyClearSearch,
    KeyRespondToNotice,
    KeyDismissNotice,
    KeyLibrary,
    KeyOpenSource,
    KeyLocateLibrary,
    KeyChooseLibrary,
    KeyReload,
    KeyLargerText,
    KeySmallerText,
    KeyResetTextSize,
    KeySettings,
    KeyActions,
    KeyCopy,
    KeyPractice,
}

impl SettingsRowId {
    /// The row that changes `command`'s key, when people may change it.
    pub const fn key(command: super::picker::PickerActionId) -> Option<Self> {
        use super::picker::PickerActionId::*;
        Some(match command {
            Page => Self::KeyPage,
            Peek => Self::KeyPeek,
            Format => Self::KeyFormat,
            KeepOrder => Self::KeyKeepOrder,
            Undo => Self::KeyUndo,
            StartOver => Self::KeyStartOver,
            ClearSearch => Self::KeyClearSearch,
            RespondToNotice => Self::KeyRespondToNotice,
            DismissNotice => Self::KeyDismissNotice,
            Library => Self::KeyLibrary,
            OpenSource => Self::KeyOpenSource,
            LocateLibrary => Self::KeyLocateLibrary,
            ChooseLibrary => Self::KeyChooseLibrary,
            Reload => Self::KeyReload,
            LargerText => Self::KeyLargerText,
            SmallerText => Self::KeySmallerText,
            ResetTextSize => Self::KeyResetTextSize,
            Settings => Self::KeySettings,
            Actions => Self::KeyActions,
            Copy => Self::KeyCopy,
            Practice => Self::KeyPractice,
            // The notice button turns pasting on; it has no key of its own.
            FocusFooter | Toggle | Deliver | SearchFromScreen | Redo | WhyFormat | AllowPaste | OpenReference
            | OpenAtPage | RevealInZotero | LookupOnline | RetractionCheck | DeadLinkCheck | ArchiveLink
            | SaveArchiveLink | AddLookupBibtex | AddLookupZotero | UndoLookup | CopyOnlineResult
            | WordBibliography | WordRefresh | WordRestyle => {
                return None;
            }
        })
    }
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
     $($variant:ident => ($id:literal, $label:literal)),+ $(,)?) => {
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

/// Every preference a Settings row binds, in one place. Each row names the
/// key shells send, the field it fills in [`Preferences`] and the saved
/// settings, and its type. The engine expands the same table to read and
/// write the saved file, so a preference added here is complete everywhere
/// or does not compile.
#[macro_export]
macro_rules! preference_table {
    ($then:ident) => {
        $then! {
            Appearance appearance: Appearance,
            Accent accent: Accent,
            InterfaceLanguage interface_language: InterfaceLanguage,
            BibliographyFormat bibliography_format: BibliographyFormat,
            RecentCitations recent_citations: bool,
            SearchLibrary search_library: bool,
            Density density: Density,
            TextSize text_size: TextSize,
            RowAuthors row_authors: bool,
            RowYear row_year: bool,
            RowVenue row_venue: bool,
            RowCitekey row_citekey: bool,
            RowDoi row_doi: bool,
            RowTags row_tags: bool,
            DoubleClickSends double_click_sends: bool,
            CommandsInSearch commands_in_search: bool,
            ShowItemType show_item_type: bool,
            PickerSize picker_size: PickerSize,
            RememberSearch remember_search: bool,
            SearchIcon search_icon: SearchIcon,
            PreviewPanel preview_panel: bool,
            SmallSurprises small_surprises: bool,
            Paste paste: bool,
            OnlineActions online_actions: bool,
            GiveBackClipboard give_back_clipboard: bool,
            WordFields word_fields: bool,
        }
    };
}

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
    ($($variant:ident $field:ident: $type:ty,)*) => {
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
    Density, default Comfortable,
    Comfortable => ("comfortable", "general-density-comfortable"),
    Compact => ("compact", "general-density-compact"),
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

declared_choice! {
    InterfaceLanguage, default System,
    System => ("system", "look-system"),
    English => ("en-US", "settings-language-english"),
}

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

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsReadRequest {
    Read {},
    Discover {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsAiRequest {}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsAiOperation {
    Connect,
    Remove,
    AllowWrites,
    RefuseWrites,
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
    pub writes: Option<SettingsAiAction>,
    pub writes_enabled: bool,
    pub search_enabled: bool,
    pub managed: bool,
    pub activity: Vec<SettingsAiActivity>,
    pub id: String,
    pub name: String,
    pub status: String,
    /// The proposed new entry when updating a file-backed connection.
    pub preview: Option<String>,
    pub action: Option<SettingsAiAction>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiResult {
    pub apps: Vec<SettingsAiApp>,
    pub setup: Option<String>,
    pub reveal: String,
    pub search: String,
    pub write: String,
    pub online: String,
    pub attachments: String,
    pub allow_once: String,
    pub remember: String,
    pub off: String,
    pub connect_for_controls: String,
    pub recent: String,
    pub clear: String,
    pub log_queries: bool,
    pub queries: String,
    pub libraries: Vec<SettingsAiLibrary>,
    pub outcome: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiActivity {
    pub time: u64,
    pub tool: String,
    pub library: Option<super::LibraryId>,
    pub query: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsAttachmentGrant {
    Off,
    Once,
    Remember,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiLibrary {
    pub id: super::LibraryId,
    pub name: String,
    pub grant: SettingsAttachmentGrant,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsChangeRequest {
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
    /// Save one picker command's key here; none returns to the default.
    /// The engine refuses a key the system or another Ibis key uses.
    SetKey {
        command: super::picker::PickerActionId,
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
    CreateFile {
        file: String,
    },
    RestoreNightly {},
    /// Put every setting back as it came, keeping the library, this
    /// computer's grants and writing data. Keys Ibis does not know go too.
    ResetAll {},
    ResetPage {
        page: SettingsPageId,
    },
    ResetPickerKeys {},
    ClearHistory {},
    PauseAi {
        paused: bool,
    },
    SetAiSearch {
        app: String,
        enabled: bool,
    },
    SetAttachmentText {
        library: super::LibraryId,
        grant: SettingsAttachmentGrant,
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
    SetCitationLocale {
        locale: Option<String>,
    },
    SetAppFormat {
        app: crate::destination::AppId,
        format: Option<String>,
    },
    SetZoteroProfile {
        profile: Option<String>,
    },
    UndoReset {
        token: u64,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PreviousNightlyZotero {
    Available,
    Unreadable,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsResult {
    pub preferences: Preferences,
    pub changed_rows: Vec<SettingsRowId>,
    pub default_format: Option<String>,
    pub app_formats: Vec<SettingsAppFormat>,
    pub pinned_styles: Vec<SettingsCatalogueOption>,
    pub pause_ai: bool,
    pub citation_locale: Option<String>,
    pub zotero_profile: Option<String>,
    pub app_deliveries: Vec<AppDelivery>,
    pub shortcut: Option<String>,
    /// Each picker command's keys on this system, primary first: a custom
    /// key or the default, then fixed aliases. Empty means menu only.
    pub keys: Vec<SettingsKey>,
    /// Why the key just asked for was not saved; nothing changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_refusal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_undo: Option<SettingsUndo>,
    /// The saved libraries: one today, or none before one is chosen.
    pub libraries: Vec<SettingsLibrary>,
    pub library_extensions: Vec<String>,
    pub editor_endpoint: SettingsEditorEndpoint,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_nightly_zotero: Option<PreviousNightlyZotero>,
    pub file: SettingsFile,
    pub version: String,
    pub about_links: Vec<AboutLink>,
    pub version_label: String,
    pub build_channel: String,
    pub build_number: Option<String>,
    pub licence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_commit: Option<String>,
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
    pub command: super::picker::PickerActionId,
    pub keys: Vec<String>,
    /// The primary key is a custom one; Reset returns to the default.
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

impl Appearance {
    pub fn is_system(&self) -> bool {
        *self == Self::System
    }
}

/// Choices taken from the bundled format, locale and local Zotero catalogues.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "catalogue", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsCatalogueRequest {
    Formats,
    AppFormats,
    Locales,
    Styles,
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
pub struct SettingsBackupRequest {
    pub file: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsBackupResult {
    pub message: String,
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

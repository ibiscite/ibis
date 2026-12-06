//! What the native Settings window and the engine say to each other.
//! Shells decode these replies and send these requests; the engine answers
//! them. Each type reads back what it writes.
use super::Fingerprint;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
            Density density: Density,
            TextSize text_size: TextSize,
            RowAuthors row_authors: bool,
            RowYear row_year: bool,
            RowVenue row_venue: bool,
            RowItemType row_item_type: bool,
            RowCitationKey row_citation_key: bool,
            RowDoi row_doi: bool,
            RowTags row_tags: bool,
            DoubleClickSends double_click_sends: bool,
            TypedActions typed_actions: bool,
            PickerSize picker_size: PickerSize,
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
    pub outcome: Option<String>,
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
    RestoreNightly {},
    /// Put every setting back as it came, keeping the library, this
    /// computer's grants and writing data. Keys Ibis does not know go too.
    ResetAll {},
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

declared_choice!(
    PickerSize, default Standard,
    Compact => ("compact", "picker-size-compact"),
    Standard => ("standard", "picker-size-standard"),
    Large => ("large", "picker-size-large"),
);

declared_choice!(
    SearchIcon, default Bird,
    Bird => ("bird", "picker-search-icon-bird"),
    Magnifier => ("magnifier", "picker-search-icon-magnifier"),
    None => ("none", "picker-search-icon-none"),
);

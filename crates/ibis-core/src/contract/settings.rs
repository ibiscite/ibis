//! What the native Settings window and the engine say to each other.
//! Shells decode these replies and send these requests; the engine answers
//! them. Each type reads back what it writes.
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
    ($name:ident,$first:ident => ($first_id:literal, $first_label:literal),
     $($variant:ident => ($id:literal, $label:literal)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum $name {
            #[default]
            #[serde(rename = $first_id)]
            $first,
            $(#[serde(rename = $id)] $variant,)+
        }

        impl $name {
            pub const DEFAULT: Self = Self::$first;
            pub const OPTIONS: &'static [OptionLabel] = &[
                OptionLabel { id: $first_id, label: $first_label },
                $(OptionLabel { id: $id, label: $label },)+
            ];

            pub const fn id(self) -> &'static str {
                match self {
                    Self::$first => $first_id,
                    $(Self::$variant => $id,)+
                }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                match id {
                    $first_id => Some(Self::$first),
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
            LargerText larger_text: bool,
            Paste paste: bool,
            GiveBackClipboard give_back_clipboard: bool,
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
    Appearance,
    System => ("system", "look-system"),
    Light => ("light", "look-light"),
    Dark => ("dark", "look-dark"),
}

declared_choice! {
    Density,
    Comfortable => ("comfortable", "general-density-comfortable"),
    Compact => ("compact", "general-density-compact"),
}

/// The app in an AI connection row and in an `ibis agents --client` filter.
macro_rules! agent_app_ids {
    ($($variant:ident => $id:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum AgentAppId {
            $(#[serde(rename = $id)] $variant,)+
        }
        impl AgentAppId {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $id,)+ }
            }
        }
    };
}

agent_app_ids! {
    ClaudeCode => "claude-code",
    ClaudeDesktop => "claude-desktop",
    Codex => "codex",
    Cursor => "cursor",
    Vscode => "vscode",
    Gemini => "gemini",
    Windsurf => "windsurf",
    LmStudio => "lm-studio",
    Chatgpt => "chatgpt",
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AgentAppState {
    Connected,
    NotConnected,
    Stale,
    Different,
    Blocked,
    Plugin,
    ByHand,
    Command,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsAiRequest {}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsAiOperation {
    Connect,
    Remove,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsAiChangeRequest {
    pub operation: SettingsAiOperation,
    pub app: AgentAppId,
    pub revision: super::Fingerprint,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiApp {
    pub app: AgentAppId,
    pub state: AgentAppState,
    pub revision: super::Fingerprint,
    pub value: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SettingsAiResult {
    pub apps: Vec<SettingsAiApp>,
    /// Compact MCP configuration JSON. Empty when Ibis has no durable launch command.
    pub setup: String,
    pub outcome: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsReadRequest {
    Read {},
    Discover {},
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
    /// Save one picker command's key here; none returns to the default.
    /// The engine refuses a key the system or another Ibis key uses.
    SetKey {
        command: super::picker::PickerActionId,
        binding: Option<String>,
    },
    ChooseFile {
        file: String,
    },
    ChooseZotero {},
    RestoreNightly {},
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
    pub shortcut: Option<String>,
    /// Each picker command's keys on this system, primary first: a custom
    /// key or the default, then fixed aliases. Empty means menu only.
    pub keys: Vec<SettingsKey>,
    /// Why the key just asked for was not saved; nothing changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_refusal: Option<String>,
    /// The saved libraries: one today, or none before one is chosen.
    pub libraries: Vec<SettingsLibrary>,
    pub library_extensions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_nightly_zotero: Option<PreviousNightlyZotero>,
    pub version: String,
}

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

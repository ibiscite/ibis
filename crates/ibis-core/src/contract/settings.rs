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
    };
}

declared_choice! {
    SearchGlyph,
    Bird => ("bird", "picker-native-search-glyph-bird"),
    Magnifier => ("magnifier", "picker-native-search-glyph-magnifier"),
    None => ("none", "picker-native-search-glyph-none"),
}

declared_choice! {
    Appearance,
    System => ("system", "look-system"),
    Light => ("light", "look-light"),
    Dark => ("dark", "look-dark"),
}

declared_choice! {
    Density,
    Compact => ("compact", "general-density-compact"),
    Comfortable => ("comfortable", "general-density-comfortable"),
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
    Apply { patch: SettingsPatch },
    ChooseFile { file: String },
    ChooseZotero {},
    RestoreNightly {},
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    pub appearance: Option<Appearance>,
    pub density: Option<Density>,
    pub larger_text: Option<bool>,
    pub paste: Option<bool>,
    pub search_glyph: Option<SearchGlyph>,
    pub shortcut: Option<ShortcutSetting>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PreviousNightlyZotero {
    Available,
    Unreadable,
}

/// An omitted patch leaves the shortcut alone. An empty patch uses the default.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShortcutSetting {
    pub binding: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsResult {
    pub appearance: Appearance,
    pub density: Density,
    pub larger_text: bool,
    pub paste: bool,
    pub search_glyph: String,
    pub picker_search_glyph: SearchGlyph,
    pub shortcut: Option<String>,
    pub library: Option<SettingsLibrary>,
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

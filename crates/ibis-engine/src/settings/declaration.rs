//! The settings rows that shells render and index.
use super::DEFAULTS;
use crate::catalogue::{self, Language};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsPage")]
pub struct Page {
    pub id: PageId,
    pub title: &'static str,
    pub groups: &'static [Group],
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsGroup")]
pub struct Group {
    pub id: &'static str,
    pub title: Option<&'static str>,
    pub rows: &'static [Row],
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettingsRow")]
pub struct Row {
    pub id: RowId,
    pub label: &'static str,
    pub help: &'static str,
    pub search_words: &'static [&'static str],
    pub control: Control,
    pub binding: Binding,
    pub capability: Option<Capability>,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsControl")]
pub enum Control {
    Switch {
        default: bool,
    },
    ShortcutRecorder,
    LibraryList,
    PermissionStatus,
    Choice {
        options: &'static [OptionLabel],
        default: &'static str,
    },
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsOption")]
pub struct OptionLabel {
    pub id: &'static str,
    pub label: &'static str,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsBinding")]
pub enum Binding {
    Preference { key: Preference },
    Native { key: Native },
    Action { key: Action },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "SettingsPreference")]
pub enum Preference {
    SearchGlyph,
    Appearance,
    Density,
    LargerText,
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsPageId")]
pub enum PageId {
    General,
    Libraries,
    Appearance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsRowId")]
pub enum RowId {
    Shortcut,
    Paste,
    PasteAccess,
    LoginItem,
    Library,
    Appearance,
    SearchGlyph,
    Density,
    LargerText,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsCapability")]
pub enum Capability {
    NativePaste,
    LoginItem,
    PickerAppearance,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsNative")]
pub enum Native {
    OpeningShortcut,
    PasteAccess,
    LoginItem,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsAction")]
pub enum Action {
    ChooseLibrary,
}

// The same variants define validation, storage ids and the labels in Settings.
macro_rules! declared_choice {
    ($name:ident,$first:ident => ($first_id:literal, $first_label:literal),
     $($variant:ident => ($id:literal, $label:literal)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
        pub enum $name {
            #[default]
            #[serde(rename = $first_id)]
            $first,
            $(#[serde(rename = $id)] $variant,)+
        }

        impl $name {
            const DEFAULT: Self = Self::$first;
            const OPTIONS: &'static [OptionLabel] = &[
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

impl Preference {
    /// Every preference in the declaration has exactly one row definition.
    pub const fn row(self) -> Row {
        let (id, label, help, search_words, control, capability) = match self {
            Self::SearchGlyph => (
                RowId::SearchGlyph,
                "picker-native-search-glyph",
                "picker-native-search-glyph-help",
                &["picker-native-search-glyph-words"] as &[_],
                Control::Choice {
                    options: SearchGlyph::OPTIONS,
                    default: SearchGlyph::DEFAULT.id(),
                },
                None,
            ),
            Self::Appearance => (
                RowId::Appearance,
                "look-appearance",
                "look-appearance-description",
                &["settings-appearance-words"] as &[_],
                Control::Choice {
                    options: Appearance::OPTIONS,
                    default: Appearance::DEFAULT.id(),
                },
                Some(Capability::PickerAppearance),
            ),
            Self::Density => (
                RowId::Density,
                "picker-native-density",
                "general-rows-description",
                &[] as &[_],
                Control::Choice {
                    options: Density::OPTIONS,
                    default: Density::DEFAULT.id(),
                },
                Some(Capability::PickerAppearance),
            ),
            Self::LargerText => (
                RowId::LargerText,
                "backup-setting-larger-text",
                "look-text-size-description",
                &["look-text-size", "shortcuts-action-text-size"] as &[_],
                Control::Switch {
                    default: DEFAULTS.larger_text,
                },
                Some(Capability::PickerAppearance),
            ),
            Self::Paste => (
                RowId::Paste,
                "general-paste-label",
                "general-paste-description",
                &["settings-paste-words"] as &[_],
                Control::Switch {
                    default: DEFAULTS.paste,
                },
                Some(Capability::NativePaste),
            ),
        };
        Row {
            id,
            label,
            help,
            search_words,
            control,
            binding: Binding::Preference { key: self },
            capability,
        }
    }
}

pub static PAGES: &[Page] = &[
    Page {
        id: PageId::General,
        title: "settings-general",
        groups: &[
            Group {
                id: "opening",
                title: Some("settings-shortcuts"),
                rows: &[Row {
                    id: RowId::Shortcut,
                    label: "picker-native-open",
                    help: "shortcuts-description",
                    search_words: &["settings-shortcut-words", "shortcuts-use-default"],
                    control: Control::ShortcutRecorder,
                    binding: Binding::Native {
                        key: Native::OpeningShortcut,
                    },
                    capability: None,
                }],
            },
            Group {
                id: "delivery",
                title: Some("general-paste-title"),
                rows: &[
                    Preference::Paste.row(),
                    Row {
                        id: RowId::PasteAccess,
                        label: "picker-native-settings-paste-access",
                        help: "general-paste-guide-why",
                        search_words: &["settings-paste-words"],
                        control: Control::PermissionStatus,
                        binding: Binding::Native {
                            key: Native::PasteAccess,
                        },
                        capability: None,
                    },
                ],
            },
            Group {
                id: "startup",
                title: None,
                rows: &[Row {
                    id: RowId::LoginItem,
                    label: "general-login-label",
                    help: "general-login-description",
                    search_words: &["settings-startup-words"],
                    control: Control::Switch { default: false },
                    binding: Binding::Native { key: Native::LoginItem },
                    capability: Some(Capability::LoginItem),
                }],
            },
        ],
    },
    Page {
        id: PageId::Libraries,
        title: "picker-native-settings-libraries",
        groups: &[Group {
            id: "source",
            title: None,
            rows: &[Row {
                id: RowId::Library,
                label: "picker-library-region",
                help: "picker-native-settings-library-description",
                search_words: &[
                    "picker-native-settings-replace-library",
                    "picker-native-settings-session-source",
                    "palette-words-choose-source",
                ],
                control: Control::LibraryList,
                binding: Binding::Action {
                    key: Action::ChooseLibrary,
                },
                capability: None,
            }],
        }],
    },
    Page {
        id: PageId::Appearance,
        title: "settings-look",
        groups: &[Group {
            id: "picker",
            title: Some("picker-native-settings-picker"),
            rows: &[
                Preference::Appearance.row(),
                Preference::SearchGlyph.row(),
                Preference::Density.row(),
                Preference::LargerText.row(),
            ],
        }],
    },
];

pub fn schema() -> schemars::Schema {
    schemars::schema_for!(Page)
}

/// Compile the Fluent IDs used by the declaration for the native clients.
pub fn words(language: Language) -> Result<BTreeMap<&'static str, String>, &'static str> {
    let mut words = BTreeMap::new();
    let mut add = |id: &'static str| -> Result<(), &'static str> {
        let text = catalogue::text_in(language, id, None, &[("platform", "macos")]).ok_or(id)?;
        words.insert(id, text);
        Ok(())
    };
    for page in PAGES {
        add(page.title)?;
        for group in page.groups {
            if let Some(title) = group.title {
                add(title)?;
            }
            for row in group.rows {
                add(row.label)?;
                add(row.help)?;
                for &id in row.search_words {
                    add(id)?;
                }
                if let Control::Choice { options, .. } = row.control {
                    for option in options {
                        add(option.label)?;
                    }
                }
            }
        }
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_preference_has_exactly_one_row() {
        let schema = schemars::schema_for!(Preference);
        let mut expected: Vec<_> = schema.as_object().unwrap()["enum"].as_array().unwrap().clone();
        let mut declared: Vec<_> = PAGES
            .iter()
            .flat_map(|page| page.groups)
            .flat_map(|group| group.rows)
            .filter_map(|row| match &row.binding {
                Binding::Preference { key } => Some(serde_json::to_value(key).unwrap()),
                Binding::Native { .. } | Binding::Action { .. } => None,
            })
            .collect();
        expected.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        declared.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        assert_eq!(declared, expected);
    }
}

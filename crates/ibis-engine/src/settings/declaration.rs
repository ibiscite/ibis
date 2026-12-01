//! The settings rows that shells render and index.
use super::DEFAULTS;
use crate::catalogue::{self, Language};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod tauri;

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsPage")]
pub struct Page<C = Control> {
    pub id: PageId,
    pub title: &'static str,
    pub groups: Vec<Group<C>>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsGroup")]
pub struct Group<C = Control> {
    pub id: &'static str,
    pub title: Option<&'static str>,
    pub rows: Vec<Row<C>>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettingsRow")]
pub struct Row<C = Control> {
    pub id: RowId,
    pub label: &'static str,
    pub help: &'static str,
    pub search_words: &'static [&'static str],
    pub control: C,
    pub binding: Binding,
    pub capability: Capability,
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
        style: ChoiceStyle,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsChoiceStyle")]
pub enum ChoiceStyle {
    Menu,
    Segmented,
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

#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsCapability")]
pub enum Capability {
    Always,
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
    pub const fn label_id(self) -> &'static str {
        self.row().label
    }

    /// Every preference in the declaration has exactly one row definition.
    const fn row(self) -> Row {
        let (id, label, help, search_words, control, capability) = match self {
            Self::SearchGlyph => (
                RowId::SearchGlyph,
                "picker-native-search-glyph",
                "picker-native-search-glyph-help",
                &["picker-native-search-glyph-words"] as &[_],
                Control::Choice {
                    options: SearchGlyph::OPTIONS,
                    default: SearchGlyph::DEFAULT.id(),
                    style: ChoiceStyle::Menu,
                },
                Capability::Always,
            ),
            Self::Appearance => (
                RowId::Appearance,
                "look-appearance",
                "look-appearance-description",
                &["settings-appearance-words"] as &[_],
                Control::Choice {
                    options: Appearance::OPTIONS,
                    default: Appearance::DEFAULT.id(),
                    style: ChoiceStyle::Segmented,
                },
                Capability::PickerAppearance,
            ),
            Self::Density => (
                RowId::Density,
                "picker-native-density",
                "general-rows-description",
                &[] as &[_],
                Control::Choice {
                    options: Density::OPTIONS,
                    default: Density::DEFAULT.id(),
                    style: ChoiceStyle::Menu,
                },
                Capability::PickerAppearance,
            ),
            Self::LargerText => (
                RowId::LargerText,
                "backup-setting-larger-text",
                "look-text-size-description",
                &["look-text-size", "shortcuts-action-text-size"] as &[_],
                Control::Switch {
                    default: DEFAULTS.larger_text,
                },
                Capability::PickerAppearance,
            ),
            Self::Paste => (
                RowId::Paste,
                "general-paste-label",
                "general-paste-description",
                &["settings-paste-words"] as &[_],
                Control::Switch {
                    default: DEFAULTS.paste,
                },
                Capability::NativePaste,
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

fn pages() -> Vec<Page> {
    vec![
        Page {
            id: PageId::General,
            title: "settings-general",
            groups: vec![
                Group {
                    id: "opening",
                    title: Some("settings-shortcuts"),
                    rows: vec![Row {
                        id: RowId::Shortcut,
                        label: "picker-native-open",
                        help: "shortcuts-description",
                        search_words: &[
                            "settings-shortcut-words",
                            "shortcuts-use-default",
                            "shortcuts-refusal-unavailable",
                        ],
                        control: Control::ShortcutRecorder,
                        binding: Binding::Native {
                            key: Native::OpeningShortcut,
                        },
                        capability: Capability::Always,
                    }],
                },
                Group {
                    id: "delivery",
                    title: Some("general-paste-title"),
                    rows: vec![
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
                            capability: Capability::NativePaste,
                        },
                    ],
                },
                Group {
                    id: "startup",
                    title: None,
                    rows: vec![Row {
                        id: RowId::LoginItem,
                        label: "general-login-label",
                        help: "general-login-description",
                        search_words: &["settings-startup-words"],
                        control: Control::Switch { default: false },
                        binding: Binding::Native { key: Native::LoginItem },
                        capability: Capability::LoginItem,
                    }],
                },
            ],
        },
        Page {
            id: PageId::Libraries,
            title: "picker-native-settings-libraries",
            groups: vec![Group {
                id: "source",
                title: None,
                rows: vec![Row {
                    id: RowId::Library,
                    label: "picker-library-region",
                    help: "picker-native-settings-library-description",
                    search_words: &[
                        "picker-find-source-unnamed",
                        "picker-native-settings-replace-library",
                        "picker-native-settings-session-source",
                        "palette-words-choose-source",
                    ],
                    control: Control::LibraryList,
                    binding: Binding::Action {
                        key: Action::ChooseLibrary,
                    },
                    capability: Capability::Always,
                }],
            }],
        },
        Page {
            id: PageId::Appearance,
            title: "settings-look",
            groups: vec![Group {
                id: "picker",
                title: Some("picker-native-settings-picker"),
                rows: vec![
                    Preference::Appearance.row(),
                    Preference::SearchGlyph.row(),
                    Preference::Density.row(),
                    Preference::LargerText.row(),
                ],
            }],
        },
    ]
}

pub fn schema() -> schemars::Schema {
    schemars::schema_for!(Page)
}

#[derive(Clone, Copy)]
pub enum Platform {
    MacOS,
    Windows,
    Linux,
}

impl Platform {
    pub const ALL: [Self; 3] = [Self::MacOS, Self::Windows, Self::Linux];

    pub const fn id(self) -> &'static str {
        match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    fn supports(self, capability: Capability) -> bool {
        match capability {
            Capability::Always => true,
            Capability::NativePaste | Capability::LoginItem | Capability::PickerAppearance => {
                matches!(self, Self::MacOS)
            }
        }
    }

    fn text(self, language: Language, id: &'static str) -> Result<String, &'static str> {
        catalogue::text_in(language, id, None, &[("platform", self.id())]).ok_or(id)
    }
}

#[derive(Serialize)]
pub struct Declaration<C = Control> {
    pub pages: Vec<Page<C>>,
    pub words: BTreeMap<&'static str, String>,
}

/// The controls the GTK and WinUI Settings windows can render.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsControl")]
pub enum DesktopControl {
    ShortcutStatus,
    LibraryList,
    SearchGlyphChoice {
        options: &'static [OptionLabel],
        default: &'static str,
    },
}

impl Control {
    fn desktop(&self, binding: &Binding) -> Option<DesktopControl> {
        match self {
            Self::ShortcutRecorder => Some(DesktopControl::ShortcutStatus),
            Self::LibraryList => Some(DesktopControl::LibraryList),
            Self::Choice { options, default, .. } => match binding {
                Binding::Preference {
                    key: Preference::SearchGlyph,
                } => Some(DesktopControl::SearchGlyphChoice { options, default }),
                Binding::Preference {
                    key: Preference::Appearance | Preference::Density | Preference::LargerText | Preference::Paste,
                }
                | Binding::Native { .. }
                | Binding::Action { .. } => None,
            },
            Self::Switch { .. } | Self::PermissionStatus => None,
        }
    }
}

pub fn desktop_schema() -> schemars::Schema {
    schemars::schema_for!(Page<DesktopControl>)
}

/// Compile the declaration for GTK or WinUI using their renderable controls.
pub fn desktop(platform: DesktopPlatform, language: Language) -> Result<Declaration<DesktopControl>, &'static str> {
    let platform = Platform::from(platform);
    let pages = platform_pages(platform)
        .into_iter()
        .filter_map(|page| {
            let groups: Vec<_> = page
                .groups
                .into_iter()
                .filter_map(|group| {
                    let rows: Vec<_> = group
                        .rows
                        .into_iter()
                        .filter_map(|row| {
                            let control = row.control.desktop(&row.binding)?;
                            let help = match control {
                                DesktopControl::ShortcutStatus => "shortcuts-action-open",
                                DesktopControl::LibraryList | DesktopControl::SearchGlyphChoice { .. } => row.help,
                            };
                            Some(Row {
                                id: row.id,
                                label: row.label,
                                help,
                                search_words: row.search_words,
                                control,
                                binding: row.binding,
                                capability: row.capability,
                            })
                        })
                        .collect();
                    (!rows.is_empty()).then_some(Group {
                        id: group.id,
                        title: group.title,
                        rows,
                    })
                })
                .collect();
            (!groups.is_empty()).then_some(Page {
                id: page.id,
                title: page.title,
                groups,
            })
        })
        .collect();
    with_words(pages, platform, language, |control| match control {
        DesktopControl::SearchGlyphChoice { options, .. } => options,
        DesktopControl::ShortcutStatus | DesktopControl::LibraryList => &[],
    })
}

#[derive(Clone, Copy)]
pub enum DesktopPlatform {
    Linux,
    Windows,
}

impl From<DesktopPlatform> for Platform {
    fn from(platform: DesktopPlatform) -> Self {
        match platform {
            DesktopPlatform::Linux => Self::Linux,
            DesktopPlatform::Windows => Self::Windows,
        }
    }
}

pub fn macos(language: Language) -> Result<Declaration, &'static str> {
    for_platform(Platform::MacOS, language)
}

fn platform_pages(platform: Platform) -> Vec<Page> {
    let mut pages = pages();
    pages.retain_mut(|page| {
        page.groups.retain_mut(|group| {
            group.rows.retain(|row| platform.supports(row.capability));
            !group.rows.is_empty()
        });
        !page.groups.is_empty()
    });
    pages
}

fn for_platform(platform: Platform, language: Language) -> Result<Declaration, &'static str> {
    with_words(platform_pages(platform), platform, language, |control| match control {
        Control::Choice { options, .. } => options,
        Control::Switch { .. } | Control::ShortcutRecorder | Control::LibraryList | Control::PermissionStatus => &[],
    })
}

fn with_words<C>(
    pages: Vec<Page<C>>,
    platform: Platform,
    language: Language,
    options: impl Fn(&C) -> &'static [OptionLabel],
) -> Result<Declaration<C>, &'static str> {
    let mut words = BTreeMap::new();
    let mut add = |id| -> Result<(), &'static str> {
        words.insert(id, platform.text(language, id)?);
        Ok(())
    };
    for page in &pages {
        add(page.title)?;
        for group in &page.groups {
            if let Some(title) = group.title {
                add(title)?;
            }
            for row in &group.rows {
                add(row.label)?;
                add(row.help)?;
                for &id in row.search_words {
                    add(id)?;
                }
                for option in options(&row.control) {
                    add(option.label)?;
                }
            }
        }
    }
    Ok(Declaration { pages, words })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_paste_rows_are_only_declared_on_mac() {
        for platform in Platform::ALL {
            let declaration = for_platform(platform, Language::English).unwrap();
            let paste_rows: Vec<_> = declaration
                .pages
                .iter()
                .flat_map(|page| &page.groups)
                .flat_map(|group| &group.rows)
                .filter_map(|row| (row.capability == Capability::NativePaste).then_some(row.id))
                .collect();
            if matches!(platform, Platform::MacOS) {
                assert_eq!(paste_rows, [RowId::Paste, RowId::PasteAccess]);
                assert!(declaration.words["general-paste-description"].contains("⌘V"));
            } else {
                assert!(paste_rows.is_empty());
                assert!(!declaration.words.contains_key("general-paste-title"));
                assert!(!declaration.words.contains_key("picker-native-settings-paste-access"));
            }
        }
    }

    #[test]
    fn each_desktop_row_has_a_renderable_control() {
        for platform in [DesktopPlatform::Windows, DesktopPlatform::Linux] {
            let supported: Vec<_> = for_platform(platform.into(), Language::English)
                .unwrap()
                .pages
                .into_iter()
                .flat_map(|page| page.groups)
                .flat_map(|group| group.rows)
                .map(|row| row.id)
                .collect();
            let renderable: Vec<_> = desktop(platform, Language::English)
                .unwrap()
                .pages
                .into_iter()
                .flat_map(|page| page.groups)
                .flat_map(|group| group.rows)
                .map(|row| row.id)
                .collect();
            assert_eq!(supported, renderable);
        }
    }

    #[test]
    fn paste_and_text_size_words_follow_the_platform() {
        for platform in Platform::ALL {
            let is_mac = matches!(platform, Platform::MacOS);
            let paste = platform.text(Language::English, "general-paste-guide-why").unwrap();
            let text_size = platform.text(Language::English, "look-text-size-description").unwrap();
            assert_eq!(paste.contains("⌘V"), is_mac);
            assert_eq!(paste.contains("Ctrl+V"), !is_mac);
            assert_eq!(text_size.contains("Mac"), is_mac);
        }
    }

    #[test]
    fn catalogue_selectors_use_the_requested_platform() {
        // Login is currently a Mac-only row. Exercise the same word resolver for
        // the other platforms before they provide a native login control.
        for (platform, label) in [
            (Platform::MacOS, "Open at login"),
            (Platform::Windows, "Start when you sign in"),
            (Platform::Linux, "Start on login"),
        ] {
            assert_eq!(platform.text(Language::English, "general-login-label").unwrap(), label);
        }
    }

    #[test]
    fn each_preference_has_exactly_one_row() {
        let schema = schemars::schema_for!(Preference);
        let mut expected: Vec<_> = schema.as_object().unwrap()["enum"].as_array().unwrap().clone();
        let mut declared: Vec<_> = pages()
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows)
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

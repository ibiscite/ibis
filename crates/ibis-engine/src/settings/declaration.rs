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
                        search_words: &["settings-shortcut-words", "shortcuts-use-default"],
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

    fn text(self, language: Language, id: &'static str) -> Result<String, DeclarationError> {
        catalogue::text_in(language, id, None, &[("platform", self.id())]).ok_or(DeclarationError::MissingWord(id))
    }
}

/// Why a shell's Settings declaration could not be compiled.
#[derive(Debug, PartialEq, Eq)]
pub enum DeclarationError {
    MissingWord(&'static str),
    NoDesktopControl(RowId),
}

impl std::fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingWord(id) => write!(f, "missing settings word {id}"),
            Self::NoDesktopControl(row) => write!(f, "settings row {row:?} has no Windows or Linux control"),
        }
    }
}

#[derive(Serialize)]
pub struct Declaration<C = Control> {
    pub pages: Vec<Page<C>>,
    pub words: BTreeMap<&'static str, String>,
}

/// The words the Windows and Linux opening-shortcut status shows when the system refuses the shortcut.
const SHORTCUT_STATUS_WORDS: &[&str] = &["shortcuts-refusal-unavailable"];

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
    /// A row Windows or Linux supports but cannot draw is an error, never a row left out.
    fn desktop(&self, row: RowId, binding: &Binding) -> Result<DesktopControl, DeclarationError> {
        match self {
            Self::ShortcutRecorder => Ok(DesktopControl::ShortcutStatus),
            Self::LibraryList => Ok(DesktopControl::LibraryList),
            Self::Choice { options, default, .. } => match binding {
                Binding::Preference {
                    key: Preference::SearchGlyph,
                } => Ok(DesktopControl::SearchGlyphChoice { options, default }),
                Binding::Preference {
                    key: Preference::Appearance | Preference::Density | Preference::LargerText | Preference::Paste,
                }
                | Binding::Native { .. }
                | Binding::Action { .. } => Err(DeclarationError::NoDesktopControl(row)),
            },
            Self::Switch { .. } | Self::PermissionStatus => Err(DeclarationError::NoDesktopControl(row)),
        }
    }
}

pub fn desktop_schema() -> schemars::Schema {
    schemars::schema_for!(Page<DesktopControl>)
}

/// Compile the declaration for GTK or WinUI using their renderable controls.
pub fn desktop(
    platform: DesktopPlatform,
    language: Language,
) -> Result<Declaration<DesktopControl>, DeclarationError> {
    let platform = Platform::from(platform);
    let pages = platform_pages(platform)
        .into_iter()
        .map(|page| {
            let groups = page
                .groups
                .into_iter()
                .map(|group| {
                    let rows = group
                        .rows
                        .into_iter()
                        .map(|row| {
                            let control = row.control.desktop(row.id, &row.binding)?;
                            let help = match control {
                                DesktopControl::ShortcutStatus => "shortcuts-action-open",
                                DesktopControl::LibraryList | DesktopControl::SearchGlyphChoice { .. } => row.help,
                            };
                            Ok(Row {
                                id: row.id,
                                label: row.label,
                                help,
                                search_words: row.search_words,
                                control,
                                binding: row.binding,
                                capability: row.capability,
                            })
                        })
                        .collect::<Result<_, _>>()?;
                    Ok(Group {
                        id: group.id,
                        title: group.title,
                        rows,
                    })
                })
                .collect::<Result<_, _>>()?;
            Ok(Page {
                id: page.id,
                title: page.title,
                groups,
            })
        })
        .collect::<Result<_, _>>()?;
    with_words(pages, platform, language, |control| match control {
        DesktopControl::SearchGlyphChoice { options, .. } => option_words(options),
        DesktopControl::ShortcutStatus => SHORTCUT_STATUS_WORDS.to_vec(),
        DesktopControl::LibraryList => Vec::new(),
    })
}

fn option_words(options: &[OptionLabel]) -> Vec<&'static str> {
    options.iter().map(|option| option.label).collect()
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

pub fn macos(language: Language) -> Result<Declaration, DeclarationError> {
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

fn for_platform(platform: Platform, language: Language) -> Result<Declaration, DeclarationError> {
    with_words(platform_pages(platform), platform, language, |control| match control {
        Control::Choice { options, .. } => option_words(options),
        Control::Switch { .. } | Control::ShortcutRecorder | Control::LibraryList | Control::PermissionStatus => {
            Vec::new()
        }
    })
}

fn with_words<C>(
    pages: Vec<Page<C>>,
    platform: Platform,
    language: Language,
    control_words: impl Fn(&C) -> Vec<&'static str>,
) -> Result<Declaration<C>, DeclarationError> {
    let mut words = BTreeMap::new();
    let mut add = |id| -> Result<(), DeclarationError> {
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
                for id in control_words(&row.control) {
                    add(id)?;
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
    fn the_shortcut_refusal_is_a_desktop_status_word_not_a_shared_search_word() {
        let mac = macos(Language::English).unwrap();
        assert!(!mac.words.contains_key("shortcuts-refusal-unavailable"));
        let windows = desktop(DesktopPlatform::Windows, Language::English).unwrap();
        let linux = desktop(DesktopPlatform::Linux, Language::English).unwrap();
        for declaration in [&windows, &linux] {
            let shortcut = declaration
                .pages
                .iter()
                .flat_map(|page| &page.groups)
                .flat_map(|group| &group.rows)
                .find(|row| row.id == RowId::Shortcut)
                .unwrap();
            assert!(!shortcut.search_words.contains(&"shortcuts-refusal-unavailable"));
        }
        assert!(windows.words["shortcuts-refusal-unavailable"].contains("Start menu"));
        assert!(linux.words["shortcuts-refusal-unavailable"].contains("application launcher"));
    }

    #[test]
    fn a_supported_row_without_a_desktop_control_is_an_error() {
        let binding = Binding::Preference {
            key: Preference::LargerText,
        };
        let control = Control::Switch { default: false };
        assert_eq!(
            control.desktop(RowId::LargerText, &binding).err(),
            Some(DeclarationError::NoDesktopControl(RowId::LargerText))
        );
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

//! The settings rows that shells render and index.
use super::DEFAULTS;
use crate::catalogue;
use ibis_core::contract::Language;
use ibis_core::contract::settings::{Appearance, Density, OptionLabel, Preference, SearchGlyph};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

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
    // A switch, and while it is on the address to copy or why it is off.
    EditorEndpoint,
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
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsBinding")]
pub enum Binding {
    Preference { key: Preference },
    Native { key: Native },
    Action { key: Action },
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
    GiveBackClipboard,
    PasteAccess,
    LoginItem,
    Library,
    Appearance,
    SearchGlyph,
    Density,
    LargerText,
    EditorEndpoint,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsCapability")]
pub enum Capability {
    Always,
    NativePaste,
    LoginItem,
    PickerAppearance,
    // A shell that shows the picker for a waiting editor.
    EditorEndpoint,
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
    // `settings/change` with `set-editor-endpoint`.
    SetEditorEndpoint,
}

/// A preference's label in the catalogue.
pub const fn label_id(preference: Preference) -> &'static str {
    row(preference).label
}

/// Every preference in the declaration has exactly one row definition.
const fn row(preference: Preference) -> Row {
    let (id, label, help, search_words, control, capability) = match preference {
        Preference::SearchGlyph => (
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
        Preference::Appearance => (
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
        Preference::Density => (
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
        Preference::LargerText => (
            RowId::LargerText,
            "backup-setting-larger-text",
            "look-text-size-description",
            &["look-text-size", "shortcuts-action-text-size"] as &[_],
            Control::Switch {
                default: DEFAULTS.larger_text,
            },
            Capability::PickerAppearance,
        ),
        Preference::Paste => (
            RowId::Paste,
            "general-paste-label",
            "general-paste-description",
            &["settings-paste-words"] as &[_],
            Control::Switch {
                default: DEFAULTS.paste,
            },
            Capability::NativePaste,
        ),
        Preference::GiveBackClipboard => (
            RowId::GiveBackClipboard,
            "picker-native-settings-give-back",
            "picker-native-settings-give-back-description",
            &["picker-native-settings-give-back-words"] as &[_],
            Control::Switch {
                default: DEFAULTS.give_back_clipboard,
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
        binding: Binding::Preference { key: preference },
        capability,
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
                        row(Preference::Paste),
                        row(Preference::GiveBackClipboard),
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
                    id: "editors",
                    title: None,
                    rows: vec![Row {
                        id: RowId::EditorEndpoint,
                        label: "citations-editor",
                        help: "citations-editor-description",
                        search_words: &["citations-editor-words"],
                        control: Control::EditorEndpoint,
                        binding: Binding::Action {
                            key: Action::SetEditorEndpoint,
                        },
                        capability: Capability::EditorEndpoint,
                    }],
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
                    row(Preference::Appearance),
                    row(Preference::SearchGlyph),
                    row(Preference::Density),
                    row(Preference::LargerText),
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
            Capability::NativePaste
            | Capability::LoginItem
            | Capability::PickerAppearance
            | Capability::EditorEndpoint => {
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

/// The words the editor endpoint's row shows beside its switch.
const EDITOR_ENDPOINT_WORDS: &[&str] = &[
    "citations-editor-address",
    "citations-editor-address-description",
    "citations-editor-copy",
    "citations-editor-copied",
    "citations-editor-port-in-use",
    "citations-editor-bad-setting",
];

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
                    key:
                        Preference::Appearance
                        | Preference::Density
                        | Preference::LargerText
                        | Preference::Paste
                        | Preference::GiveBackClipboard,
                }
                | Binding::Native { .. }
                | Binding::Action { .. } => Err(DeclarationError::NoDesktopControl(row)),
            },
            Self::Switch { .. } | Self::PermissionStatus | Self::EditorEndpoint => {
                Err(DeclarationError::NoDesktopControl(row))
            }
        }
    }
}

pub fn desktop_schema() -> schemars::Schema {
    schemars::schema_for!(Page<DesktopControl>)
}

/// Compile the declaration for GTK or WinUI using their renderable controls.
pub fn desktop(platform: DesktopPlatform, language: Language) -> Result<Declaration<DesktopControl>, DeclarationError> {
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
        Control::EditorEndpoint => EDITOR_ENDPOINT_WORDS.to_vec(),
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
                assert_eq!(paste_rows, [RowId::Paste, RowId::GiveBackClipboard, RowId::PasteAccess]);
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

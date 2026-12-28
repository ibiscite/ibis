//! The Settings window every shell draws: panes, groups, rows, help lines and
//! search words. Each shell has one renderer per control kind, so a setting
//! declared here needs no shell code on any system.
use super::paste_default;
use crate::catalogue;
use crate::keys::KeyCommand;
use crate::resting::{Resting, offered};
use crate::system_actions::destinations;
use ibis_core::contract::Language;
use ibis_core::contract::diagnostics::FeedbackKind;
use ibis_core::contract::picker::{
    PickerActionId, PickerFix, TrayLibrary, TrayLibraryAction, TrayLibraryCommand, TrayPaste,
};
use ibis_core::contract::settings::{
    Accent, Appearance, BibliographyFormat, Density, InterfaceLanguage, OpeningPlacement, OptionLabel, PickerSize,
    Preference, SearchIcon, SettingsDetailTarget as Detail, SettingsLibrarySourceId, TextSize, WritingPlace,
};
pub use ibis_core::contract::settings::{OnboardingMomentId, OnboardingPlaceId, PracticeProgress};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap};

/// One pane in the sidebar.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsPage")]
pub struct Page {
    pub id: PageId,
    pub title: &'static str,
    pub reset: &'static str,
    pub changed_marker: &'static str,
    /// An SF Symbol on the Mac, a WinUI `Symbol` on Windows, an icon name on Linux.
    pub symbol: &'static str,
    pub groups: Vec<Group>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsGroup")]
pub struct Group {
    pub id: &'static str,
    pub title: Option<&'static str>,
    /// A line under the group.
    pub footer: Option<&'static str>,
    /// Shells draw the group closed under its title, as a disclosure the
    /// person opens: the rarer settings at a page's foot. A search for one
    /// of its rows opens it.
    pub collapsed: bool,
    pub rows: Vec<Row>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettingsRow")]
pub struct Row {
    pub id: RowId,
    pub label: &'static str,
    /// One short sentence shown under the control.
    pub help_line: &'static str,
    /// The whole explanation, shown as a tooltip. It may be the help line.
    pub help: &'static str,
    /// More words search finds this row by, beside its label, help and choices.
    pub search_words: &'static [&'static str],
    pub control: Control,
    pub binding: Binding,
    /// The row is dimmed while this does not hold.
    pub enabled_when: Option<Condition>,
    pub capability: Capability,
    pub settings_key: Option<Cow<'static, str>>,
    pub target: Option<PageId>,
}

/// Rows that sum up a page of their own. Where a shell draws one as a
/// detail row without a button, it shows the row's state word from the
/// settings result, dimmed, with a chevron. A press opens the row's target
/// page where the shell has it, and its detail otherwise.
pub const LINK_ROWS: [RowId; 4] = [
    RowId::AiPermission,
    RowId::BackupFolder,
    RowId::DefaultFormat,
    RowId::DefaultKeyFormat,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WritingApp {
    Word,
    Obsidian,
    LibreOffice,
    GoogleDocs,
}

/// What a row draws. Each shell has one renderer per kind.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsControl")]
pub enum Control {
    Toggle {
        default: bool,
    },
    Choice {
        options: &'static [OptionLabel],
        default: &'static str,
        style: ChoiceStyle,
    },
    /// The opening shortcut. Where the shell cannot record one it shows the
    /// shortcut, and `unavailable` when the system refuses it.
    Shortcut {
        recordable: bool,
        unavailable: Option<&'static str>,
    },
    /// The libraries Ibis searches, each with its status and fix.
    /// Its button opens the same choices as the picker's Choose Library.
    Library {
        choose: &'static str,
    },
    /// Render the engine's current detail here, or put it behind a button.
    Detail {
        button: Option<&'static str>,
        target: Detail,
    },
    /// Live state and actions from system/integration.
    Integration {
        app: WritingApp,
    },
    /// A system fact the shell reports, in words the engine chose for each state.
    Status {
        states: &'static [StatusState],
    },
    /// A line of text the person types.
    Text {
        placeholder: Option<&'static str>,
    },
    /// A button that runs the row's action.
    Action {
        button: &'static str,
    },
    /// The editor switch and its address, or the reason it is unavailable.
    EditorEndpoint,
}

/// One state of a status row. `{IBIS_VALUE}` in its text stands for a value
/// the shell fills in, such as a time.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsStatusState")]
pub struct StatusState {
    pub id: &'static str,
    pub text: &'static str,
    /// The button the row shows in this state, if any.
    pub action: Option<StatusAction>,
}

/// A button in a status row: what it does and its words.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsStatusAction")]
pub struct StatusAction {
    pub id: StatusEffect,
    pub label: &'static str,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsChoiceStyle")]
pub enum ChoiceStyle {
    Menu,
    Segmented,
}

/// Where a row's value lives: a saved preference, a fact the shell owns, or an action.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsBinding")]
pub enum Binding {
    Preference {
        key: Preference,
    },
    Native {
        key: Native,
    },
    Action {
        key: Action,
    },
    /// The control carries its own operation (detail, library, integration or field).
    Control,
    /// Open the declared detail with a summary of its current state.
    DetailLink,
    /// The key of the command this row names, saved on its own.
    Command,
}

/// When a row can be changed.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsCondition")]
pub enum Condition {
    /// A switch preference is on.
    On { key: Preference },
}

pub use ibis_core::contract::settings::{SettingsPageId as PageId, SettingsRowId as RowId};

/// What a system must offer for a row to be declared there.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsCapability")]
pub enum Capability {
    Always,
    // Ibis presses the paste key in the app it opened from.
    NativePaste,
    // The native picker can identify the destination app.
    // The system asks the person to allow that paste, as macOS does.
    PastePermission,
    // Ibis puts back what the clipboard held before a paste.
    ClipboardRestore,
    LoginItem,
    PickerAppearance,
    PreviewPanel,
    // The menu bar or tray icon is drawn in colour, so one colour is a choice.
    ColourMenuBar,
    ShortcutPortal,
    ScreenReading,
    Updates,
    // A shell that opens the settings file and offers Undo after resetting it.
    SettingsFile,
    // The Ibis pane in desktop Word, which the app sets up and serves.
    WordPane,
    // The picker opens in the centre or a chosen corner of the display.
    PickerPlacement,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsNative")]
pub enum Native {
    OpeningShortcut,
    PasteAccess,
    ShortcutPortal,
    ScreenReading,
    LoginItem,
    // The updater's phase; its action checks now, installs a found update or restarts into a staged one.
    Updates,
    // Whether the updater installs new versions by itself.
    AutomaticUpdates,
    // Which release channel the updater follows: stable or nightly.
    UpdateChannel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsAction")]
pub enum StatusEffect {
    ShowScreenAccess,
    OpenShortcuts,
    AllowPaste,
    CheckForUpdates,
    InstallUpdate,
    RestartToUpdate,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsButtonCommand")]
pub enum Action {
    ReloadLibrary,
    OpenLanguageSettings,
    CopyDiagnostics,
    OpenSettingsFile,
    ResetSettings,
    RepairIbis,
    RemoveIbis,
}

/// Access as reported by the shell. Only macOS can allow selected apps.
const PASTE_ALLOWED: StatusState = StatusState {
    id: "allowed",
    text: "picker-native-settings-paste-ready",
    action: None,
};
const PASTE_NEEDED: StatusState = status(
    "needed",
    "picker-native-settings-paste-access-needed",
    StatusEffect::AllowPaste,
    "general-paste-open",
);
const PASTE_COPYING: StatusState = StatusState {
    id: "copying",
    text: "picker-native-paste-copy-mode",
    // The paste switch is immediately above this status on Citing.
    action: None,
};
const PASTE_ACCESS: &[StatusState] = &[PASTE_ALLOWED, PASTE_NEEDED, PASTE_COPYING];
const MAC_PASTE_ACCESS: &[StatusState] = &[
    PASTE_ALLOWED,
    PASTE_NEEDED,
    PASTE_COPYING,
    status(
        "limited",
        "picker-native-settings-paste-limited",
        StatusEffect::AllowPaste,
        "general-paste-open",
    ),
];

const CHECK_NOW: StatusAction = StatusAction {
    id: StatusEffect::CheckForUpdates,
    label: "settings-updates-check-now",
};

const NEVER_CHECKED: StatusState = StatusState {
    id: "never",
    text: "settings-updates-never",
    action: Some(CHECK_NOW),
};

/// The updater as the shell finds it.
const UPDATES: &[StatusState] = &[
    NEVER_CHECKED,
    StatusState {
        id: "checked",
        text: "settings-updates-checked",
        action: Some(CHECK_NOW),
    },
    StatusState {
        id: "checking",
        text: "settings-updates-checking",
        action: None,
    },
    StatusState {
        id: "available",
        text: "settings-updates-available",
        action: Some(StatusAction {
            id: StatusEffect::InstallUpdate,
            label: "settings-updates-install",
        }),
    },
    StatusState {
        id: "downloading",
        text: "settings-updates-downloading",
        action: None,
    },
    StatusState {
        id: "failed",
        text: "settings-updates-failed",
        action: Some(CHECK_NOW),
    },
    StatusState {
        id: "ready",
        text: "settings-updates-ready",
        action: Some(StatusAction {
            id: StatusEffect::RestartToUpdate,
            label: "settings-updates-restart",
        }),
    },
];

/// The words and button of one state of the updater. A test keeps every
/// state declared; one that is not could only offer to check.
pub fn update_state(id: &str) -> &'static StatusState {
    UPDATES.iter().find(|state| state.id == id).unwrap_or(&NEVER_CHECKED)
}

/// A preference's label in the catalogue.
pub fn label_id(preference: Preference) -> &'static str {
    row(preference).label
}

/// A saved preference value in words, the default when unset, as its row shows it.
pub(super) fn value_words(
    platform: Platform,
    preference: Preference,
    value: Option<&serde_json::Value>,
) -> Option<String> {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let setting = if preference == Preference::Paste {
        paste_row(platform)
    } else {
        row(preference)
    };
    match setting.control {
        Control::Toggle { default } => {
            let on = value.and_then(serde_json::Value::as_bool).unwrap_or(default);
            Some(say(if on {
                "settings-backup-on"
            } else {
                "settings-backup-off"
            }))
        }
        Control::Choice { options, default, .. } => {
            let id = value.and_then(serde_json::Value::as_str).unwrap_or(default);
            options
                .iter()
                .find(|option| option.id == id)
                .map(|option| say(option.label))
        }
        _ => None,
    }
}

pub(super) fn help_line_id(preference: Preference) -> &'static str {
    row(preference).help_line
}

macro_rules! preference_control {
    (bool, $default:literal) => {
        Control::Toggle { default: $default }
    };
    ($type:ident, $style:ident) => {
        Control::Choice {
            options: $type::OPTIONS,
            default: $type::DEFAULT.id(),
            style: ChoiceStyle::$style,
        }
    };
}

macro_rules! rows {
    (help $line:literal) => { $line };
    (help $line:literal => $help:literal) => { $help };
    (when) => { None };
    (when $on:ident) => { Some(Condition::On { key: Preference::$on }) };
    ($($variant:ident $field:ident: $type:ident ($control:tt) {
        $label:literal, $line:literal $(=> $help:literal)?, $words:expr, $capability:ident $(on [$($system:ident),+])? $(if $on:ident)?
    },)*) => {
        fn available(row: &Row, platform: Platform) -> bool {
            match row.binding {
                $($(
                    Binding::Preference { key: Preference::$variant }
                        if !matches!(platform, $(Platform::$system)|+) => false,
                )?)*
                _ => platform.supports(row.capability),
            }
        }

        fn row(preference: Preference) -> Row {
            match preference {
                $(Preference::$variant => Row {
                    id: RowId::$variant,
                    label: $label,
                    help_line: $line,
                    help: rows!(help $line $(=> $help)?),
                    search_words: &$words,
                    control: preference_control!($type, $control),
                    binding: Binding::Preference { key: preference },
                    enabled_when: rows!(when $($on)?),
                    capability: Capability::$capability,
                    settings_key: Some(Cow::Borrowed(preference.file_key())),
                    target: None,
                },)*
            }
        }
    };
}
ibis_core::preference_table!(rows);

fn group(id: &'static str, title: Option<&'static str>, rows: Vec<Row>) -> Group {
    Group {
        id,
        title,
        footer: None,
        collapsed: matches!(id, "more" | "row-fields"),
        rows,
    }
}

/// The opening shortcut. Linux's desktop portal owns it; the Mac and Windows record it.
pub(super) fn shortcut_help_line_id() -> &'static str {
    shortcut_row(Platform::HERE).help_line
}

pub(super) fn library_help_line_id() -> &'static str {
    "picker-native-settings-library-description"
}

pub(super) fn key_help_lines() -> impl Iterator<Item = (KeyCommand, &'static str)> {
    shortcut_groups(Platform::HERE)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter_map(|row| match row.binding {
            Binding::Command => Some((KeyCommand::of_row(row.id)?, row.help_line)),
            _ => None,
        })
}

fn shortcut_row(platform: Platform) -> Row {
    let recordable = !matches!(platform, Platform::Linux);
    let (help_line, help) = match platform {
        Platform::MacOS => ("settings-shortcut-line", "shortcuts-description"),
        // Ctrl+Shift+Y also opens Edge's Collections, so Windows says so where it can be changed.
        Platform::Windows => ("settings-shortcut-edge-line", "settings-shortcut-edge"),
        Platform::Linux => ("settings-shortcut-line", "settings-shortcut-line"),
    };
    Row {
        help,
        search_words: &["settings-shortcut-words", "shortcuts-use-default"],
        ..command_row(
            RowId::Shortcut,
            "picker-native-open",
            help_line,
            Control::Shortcut {
                recordable,
                unavailable: (!recordable).then_some("shortcuts-refusal-unavailable"),
            },
            Binding::Native {
                key: Native::OpeningShortcut,
            },
        )
    }
}

/// Whether the system lets Ibis paste, with the way to allow it.
fn paste_access_row(platform: Platform) -> Row {
    Row {
        help: if matches!(platform, Platform::Linux) {
            "settings-paste-access-line"
        } else {
            "general-paste-guide-why"
        },
        search_words: &["settings-paste-words", "settings-permission-words"],
        capability: Capability::PastePermission,
        ..command_row(
            RowId::PasteAccess,
            "picker-native-settings-paste-access",
            "settings-paste-access-line",
            Control::Status {
                states: if matches!(platform, Platform::MacOS) {
                    MAC_PASTE_ACCESS
                } else {
                    PASTE_ACCESS
                },
            },
            Binding::Native {
                key: Native::PasteAccess,
            },
        )
    }
}

/// The sidebar in display order, with each system's icon beside the page title.
pub(super) fn platform_pages(platform: Platform) -> Vec<Page> {
    use Action as A;
    use RowId as R;

    let page = |id, title, [mac, windows, linux]: [&'static str; 3], mut groups: Vec<Group>| {
        for group in &mut groups {
            group.rows.retain(|row| available(row, platform));
            for row in &mut group.rows {
                row.settings_key = settings_key(row, platform);
            }
        }
        groups.retain(|group| !group.rows.is_empty());
        Page {
            id,
            title,
            reset: "settings-reset-page",
            changed_marker: "settings-changed",
            symbol: match platform {
                Platform::MacOS => mac,
                Platform::Windows => windows,
                Platform::Linux => linux,
            },
            groups,
        }
    };
    let section = |id, title, rows| group(id, Some(title), rows);
    let more = |rows| section("more", "settings-more", rows);
    vec![
        page(
            PageId::General,
            "settings-general",
            ["gearshape", "Setting", "preferences-system-symbolic"],
            vec![
                section(
                    "startup",
                    "settings-startup",
                    vec![
                        Row {
                            id: R::GeneralShortcut,
                            ..shortcut_row(platform)
                        },
                        Row {
                            target: Some(PageId::Shortcuts),
                            ..access_row(
                                R::ShortcutPortal,
                                "settings-permission-portal",
                                "settings-permission-portal-line",
                                Native::ShortcutPortal,
                                PORTAL_ACCESS,
                                Capability::ShortcutPortal,
                            )
                        },
                        login_row(),
                    ]
                    .into_iter()
                    .chain(language_row(platform))
                    .chain([row(Preference::PickerPlacement)])
                    .collect(),
                ),
                section(
                    "appearance",
                    "settings-picker-appearance",
                    vec![
                        row(Preference::Appearance),
                        row(Preference::Accent),
                        row(Preference::TextSize),
                        row(Preference::Density),
                        row(Preference::PickerSize),
                        row(Preference::MonochromeMenuBar),
                    ],
                ),
                section(
                    "updates",
                    "settings-updates",
                    vec![
                        updates_row(),
                        Row {
                            help: "settings-updates-automatic-description",
                            search_words: &["settings-updates-words"],
                            capability: Capability::Updates,
                            ..command_row(
                                R::AutomaticUpdates,
                                "settings-updates-automatic",
                                "settings-updates-automatic-line",
                                Control::Toggle { default: true },
                                Binding::Native {
                                    key: Native::AutomaticUpdates,
                                },
                            )
                        },
                        Row {
                            help: "settings-updates-channel-description",
                            search_words: &["settings-updates-words"],
                            capability: Capability::Updates,
                            ..command_row(
                                R::UpdateChannel,
                                "settings-updates-channel",
                                "settings-updates-channel-line",
                                Control::Choice {
                                    options: UPDATE_CHANNELS,
                                    default: "stable",
                                    style: ChoiceStyle::Segmented,
                                },
                                Binding::Native {
                                    key: Native::UpdateChannel,
                                },
                            )
                        },
                    ],
                ),
                section(
                    "privacy",
                    "settings-privacy",
                    vec![
                        Row {
                            target: Some(PageId::Shortcuts),
                            ..access_row(
                                R::ScreenAccess,
                                "settings-screen-access",
                                "settings-screen-access-line",
                                Native::ScreenReading,
                                SCREEN_ACCESS,
                                Capability::ScreenReading,
                            )
                        },
                        row(Preference::RecentCitations),
                        detail(
                            R::ClearHistory,
                            "settings-clear-history",
                            "settings-clear-history-line",
                            None,
                            Detail::ClearHistory {},
                        ),
                        row(Preference::LearnSearch),
                        detail(
                            R::ClearSearchHistory,
                            "settings-clear-search-history",
                            "settings-clear-search-history-line",
                            None,
                            Detail::ClearSearchHistory {},
                        ),
                    ],
                ),
                more(vec![
                    action(
                        R::SettingsFile,
                        "settings-file",
                        "settings-file-line",
                        "settings-file-open",
                        A::OpenSettingsFile,
                    ),
                    detail(
                        R::InstallCli,
                        "settings-install-cli",
                        "settings-install-cli-line",
                        Some("settings-install-cli-button"),
                        Detail::InstallCli {},
                    ),
                    diagnostics_row(),
                    action(
                        R::ResetSettings,
                        "settings-reset-all",
                        "settings-reset-all-line",
                        "settings-reset-all-button",
                        A::ResetSettings,
                    ),
                    Row {
                        search_words: &["settings-repair-ibis-words"],
                        ..action(
                            R::RepairIbis,
                            "settings-repair-ibis",
                            "settings-repair-ibis-line",
                            "settings-repair-ibis-button",
                            A::RepairIbis,
                        )
                    },
                    Row {
                        search_words: &["settings-remove-ibis-words"],
                        ..action(
                            R::RemoveIbis,
                            "settings-remove-ibis",
                            "settings-remove-ibis-line",
                            "settings-remove-ibis-button",
                            A::RemoveIbis,
                        )
                    },
                ]),
            ],
        ),
        page(
            PageId::Libraries,
            "settings-libraries",
            ["books.vertical", "Library", "folder-documents-symbolic"],
            vec![
                section(
                    "source",
                    "settings-library-source",
                    vec![
                        command_row(
                            R::Library,
                            "picker-library-region",
                            "settings-source-status",
                            Control::Library {
                                choose: "picker-choose-library-menu",
                            },
                            Binding::Control,
                        ),
                        detail(
                            R::LibraryDetails,
                            "settings-library-details",
                            "settings-library-details-description",
                            Some("settings-connection-open"),
                            Detail::Library {},
                        ),
                        // Found here, not under Library details: people without the Zotero app look for it first.
                        detail(
                            R::ZoteroWeb,
                            "settings-zotero-web",
                            "settings-zotero-web-row-line",
                            Some("settings-zotero-web-set-up"),
                            Detail::ZoteroWeb {},
                        ),
                        detail(
                            R::SharedBib,
                            "settings-shared-bib",
                            "settings-shared-bib-row-line",
                            Some("settings-zotero-web-set-up"),
                            Detail::SharedBib {},
                        ),
                        row(Preference::SearchLibrary),
                    ],
                ),
                section(
                    "online",
                    "settings-online",
                    vec![
                        row(Preference::OnlineActions),
                        online_services_row(),
                        unpaywall_email_row(),
                    ],
                ),
                more(vec![
                    detail(
                        R::KeptBib,
                        "settings-kept-bib",
                        "settings-kept-bib-line",
                        Some("settings-connection-open"),
                        Detail::KeptBib {},
                    ),
                    detail(
                        R::ImportPreflight,
                        "import-preflight-title",
                        "import-preflight-help",
                        Some("import-preflight-choose"),
                        Detail::ImportPreflight { file: None },
                    ),
                    action(
                        R::ReloadLibrary,
                        "settings-library-reload",
                        "settings-library-reload-line",
                        // The row names the action; its button needn't repeat it.
                        "settings-reload",
                        A::ReloadLibrary,
                    ),
                    detail(
                        R::ZoteroProfile,
                        "settings-zotero-profile",
                        "settings-zotero-profile-line",
                        Some("settings-choose"),
                        Detail::ZoteroProfile {},
                    ),
                ]),
            ],
        ),
        page(
            PageId::Citing,
            "settings-citing",
            ["quote.opening", "Comment", "accessories-text-editor-symbolic"],
            vec![
                section(
                    "delivery",
                    "general-paste-title",
                    vec![paste_row(platform), paste_access_row(platform)],
                ),
                section(
                    "formats",
                    "settings-citing-formats",
                    vec![
                        detail(
                            R::DefaultFormat,
                            "settings-default-format",
                            "settings-default-format-line",
                            None,
                            Detail::DefaultFormat {},
                        ),
                        detail(
                            R::DefaultKeyFormat,
                            "settings-default-key-format",
                            "settings-default-key-format-line",
                            None,
                            Detail::DefaultKeyFormat {},
                        ),
                        Row {
                            search_words: &[
                                "settings-paste-words",
                                "settings-app-formats-line",
                                "settings-app-delivery-line",
                            ],
                            ..detail(
                                R::AppFormats,
                                "settings-remembered",
                                "settings-remembered-line",
                                Some("settings-connection-open"),
                                Detail::Remembered {},
                            )
                        },
                        detail(
                            R::Projects,
                            "settings-projects",
                            "settings-projects-line",
                            Some("settings-choose"),
                            Detail::Projects {},
                        ),
                    ],
                ),
                section(
                    "row-fields",
                    "settings-picker-row-fields",
                    vec![
                        row(Preference::RowAuthors),
                        row(Preference::RowYear),
                        row(Preference::RowVenue),
                        row(Preference::ShowItemType),
                        row(Preference::RowCitekey),
                        row(Preference::RowDoi),
                        row(Preference::RowTags),
                    ],
                ),
                section(
                    "behaviour",
                    "settings-picker-behaviour",
                    vec![
                        row(Preference::DoubleClickSends),
                        row(Preference::CommandsInSearch),
                        row(Preference::AlwaysAddPage),
                        row(Preference::PreviewPanel),
                    ],
                ),
                more(vec![
                    row(Preference::GiveBackClipboard),
                    row(Preference::BibliographyFormat),
                    detail(
                        R::PinnedStyles,
                        "settings-pinned-styles",
                        "settings-pinned-styles-line",
                        Some("settings-choose"),
                        Detail::PinnedStyles {},
                    ),
                    detail(
                        R::CustomStyles,
                        "settings-custom-styles",
                        "settings-custom-styles-line",
                        Some("settings-choose"),
                        Detail::CustomStyles {},
                    ),
                    detail(
                        R::CitationLocale,
                        "settings-citation-locale",
                        "settings-citation-locale-line",
                        Some("settings-choose"),
                        Detail::CitationLocale {},
                    ),
                    row(Preference::SearchIcon),
                    row(Preference::RememberSearch),
                    row(Preference::SmallSurprises),
                    row(Preference::ShowTips),
                    row(Preference::ShowCopyReceipt),
                    row(Preference::ShowCopiedText),
                ]),
            ],
        ),
        page(
            PageId::Editors,
            "settings-editor-title",
            ["puzzlepiece.extension", "World", "application-x-addon-symbolic"],
            vec![
                group("writing", None, writing_rows()),
                group("editor", None, vec![editor_row()]),
            ],
        ),
        page(
            PageId::Sync,
            "settings-backup",
            ["arrow.triangle.2.circlepath", "Sync", "view-refresh-symbolic"],
            vec![group(
                "backup",
                None,
                vec![
                    Row {
                        help: "settings-backup-folder-line",
                        search_words: &["settings-backup-folder-words"],
                        ..detail(
                            R::BackupFolder,
                            "settings-backup-folder",
                            "settings-backup-folder-short",
                            None,
                            Detail::BackupFolder {},
                        )
                    },
                    detail(
                        R::ImportSettings,
                        "settings-import",
                        "settings-import-line",
                        Some("settings-import-button"),
                        Detail::Import {},
                    ),
                    detail(
                        R::ExportSettings,
                        "settings-export",
                        "settings-export-line",
                        Some("settings-export-button"),
                        Detail::Export {},
                    ),
                ],
            )],
        ),
        page(
            PageId::Shortcuts,
            "settings-shortcuts",
            ["keyboard", "Keyboard", "input-keyboard-symbolic"],
            shortcut_groups(platform),
        ),
        page(
            PageId::Ai,
            "settings-ai-apps",
            ["sparkles", "World", "application-x-addon-symbolic"],
            vec![group(
                "ai-apps",
                None,
                vec![
                    Row {
                        help: "settings-pause-ai-line",
                        ..detail(
                            R::PauseAi,
                            "settings-ai-access",
                            "settings-pause-ai-line",
                            None,
                            Detail::PauseAi {},
                        )
                    },
                    ai_row(),
                    Row {
                        search_words: &["settings-permission-words"],
                        ..detail(
                            R::AiPermission,
                            "settings-permissions-access",
                            "settings-permission-ai-line",
                            None,
                            Detail::AssistantGrants {},
                        )
                    },
                ],
            )],
        ),
        page(
            PageId::About,
            "settings-about-title",
            ["info.circle", "Help", "dialog-information-symbolic"],
            vec![
                group(
                    "application",
                    None,
                    vec![detail(
                        R::AboutVersion,
                        "settings-about-app-name",
                        "about-mission",
                        None,
                        Detail::AboutVersion {},
                    )],
                ),
                section(
                    "licences",
                    "about-licences",
                    vec![
                        detail(
                            R::AboutLicence,
                            "settings-about-licence",
                            "settings-about-licence-line",
                            Some("settings-view-licence"),
                            Detail::ProjectLicence {},
                        ),
                        detail(
                            R::OpenSourceLicences,
                            "settings-about-open-source",
                            "settings-about-open-source-line",
                            Some("settings-view-licences"),
                            Detail::Licences {},
                        ),
                    ],
                ),
                section(
                    "links",
                    "settings-about-links",
                    vec![
                        detail(
                            R::AboutLinks,
                            "settings-about-links",
                            "settings-about-links-line",
                            Some("settings-about-links-button"),
                            Detail::AboutLinks {},
                        ),
                        Row {
                            id: R::AboutDiagnostics,
                            ..diagnostics_row()
                        },
                    ],
                ),
            ],
        ),
    ]
}

fn writing_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for destination in destinations::rows() {
        let word = destination.id == RowId::WordPane;
        rows.push(destination);
        if word {
            rows.push(row(Preference::WordFields));
        }
    }
    rows
}

/// The Shortcuts page: each command a person may give a key on this system,
/// grouped by what it does. Commands with a key here come first; the ones
/// with none wait under More options, so the page stays short while every
/// command in Actions can still take a key.
fn shortcut_groups(platform: Platform) -> Vec<Group> {
    use crate::picker::commands::{Section, command};
    let system = platform.system();
    let sections = [
        (Section::Citing, "citing", "settings-keys-citing"),
        (Section::Navigation, "navigation", "settings-keys-navigation"),
        (Section::Library, "library", "settings-keys-library"),
        (Section::Online, "online", "settings-online-actions"),
        (Section::Word, "word", "settings-keys-word"),
        (Section::View, "view", "settings-keys-view"),
        (Section::Help, "help", "settings-keys-help"),
    ];
    let key_row = |id, label, line| Row {
        help: "settings-key-help",
        search_words: &["settings-key-words"],
        ..command_row(
            id,
            label,
            line,
            Control::Shortcut {
                recordable: true,
                unavailable: None,
            },
            Binding::Command,
        )
    };
    let picker_row = |(command, id)| key_row(id, crate::keys::label_id(command), "settings-key-line");
    let mut groups = Vec::new();
    let mut unkeyed = Vec::new();
    let mut shortcuts: Vec<_> = crate::keys::COMMANDS
        .into_iter()
        .filter(|&id| crate::keys::available(id, system))
        .filter_map(|id| Some((id, command(id).shortcut?)))
        .collect();
    shortcuts.sort_by_key(|(_, (group, rank, _))| (*group, *rank));
    for (section, id, title) in sections {
        let (keyed, rest): (Vec<_>, Vec<_>) = shortcuts
            .iter()
            .filter_map(|&(cmd, (group, _, row))| (group == section).then_some((cmd, row)))
            .partition(|&(cmd, _)| !crate::keys::defaults(cmd, system).is_empty());
        unkeyed.extend(rest.into_iter().map(picker_row));
        let rows: Vec<_> = keyed.into_iter().map(picker_row).collect();
        groups.push(group(id, Some(title), rows));
    }
    for (id, title, line, commands) in [
        (
            "reader",
            "preview-shortcuts",
            "settings-key-reader-line",
            crate::keys::READER
                .iter()
                .map(|key| KeyCommand::from(key.command))
                .collect::<Vec<_>>(),
        ),
        (
            "window",
            "settings-keys-window",
            "settings-key-window-line",
            crate::keys::HOME.iter().map(|key| key.command.into()).collect(),
        ),
    ] {
        let rows = commands
            .into_iter()
            .filter_map(|command| Some(key_row(command.row()?, command.label_id(), line)));
        groups.push(group(id, Some(title), rows.collect()));
    }
    unkeyed.push(detail(
        RowId::ResetPickerKeys,
        "settings-reset-picker-keys",
        "settings-reset-picker-keys-line",
        None,
        Detail::ResetPickerKeys {},
    ));
    groups.push(Group {
        footer: Some("settings-keys-more-footer"),
        ..group("more", Some("settings-more"), unkeyed)
    });
    groups
}

/// The Mac takes Ibis's language from System Settings, as it does every app's,
/// so its row opens that page; elsewhere the row chooses.
fn language_row(platform: Platform) -> Option<Row> {
    offered(Resting::DraftLanguages).then(|| match platform {
        Platform::MacOS => action(
            RowId::InterfaceLanguage,
            "settings-interface-language",
            "settings-interface-language-system-line",
            "settings-interface-language-open",
            Action::OpenLanguageSettings,
        ),
        Platform::Windows | Platform::Linux => row(Preference::InterfaceLanguage),
    })
}

pub(crate) fn action(id: RowId, label: &'static str, line: &'static str, button: &'static str, key: Action) -> Row {
    command_row(id, label, line, Control::Action { button }, Binding::Action { key })
}

fn detail(id: RowId, label: &'static str, line: &'static str, button: Option<&'static str>, target: Detail) -> Row {
    let binding = if LINK_ROWS.contains(&id) {
        Binding::DetailLink
    } else {
        Binding::Control
    };
    // The labels on the page it opens, so a search for one finds the way there.
    let search_words: &[&str] = match &target {
        Detail::Library {} => &[
            "settings-library-include",
            "settings-zotero-adding",
            "settings-zotero-groups",
            "settings-zotero-better-bibtex",
            "settings-zotero-auto-export",
            "attachment-text-outside-label",
        ],
        Detail::ZoteroWeb {} => &["settings-zotero-web-key", "settings-zotero-web-sync"],
        Detail::SharedBib {} => &["settings-shared-bib-address"],
        Detail::Projects {} => &[
            "settings-project-format",
            "settings-project-bibliography",
            "settings-project-append-bibliography",
        ],
        _ => &[],
    };
    Row {
        search_words,
        ..command_row(id, label, line, Control::Detail { button, target }, binding)
    }
}

fn command_row(id: RowId, label: &'static str, line: &'static str, control: Control, binding: Binding) -> Row {
    Row {
        id,
        label,
        help_line: line,
        help: line,
        search_words: &[],
        control,
        binding,
        enabled_when: None,
        capability: Capability::Always,
        settings_key: None,
        target: None,
    }
}

fn integrations(platform: Platform) -> Vec<Row> {
    destinations::rows()
        .filter(|row| platform.supports(row.capability))
        .collect()
}

/// The label of the row a saved key belongs to on this system, as Settings shows it.
pub(super) fn key_label(platform: Platform, key: &str) -> Option<&'static str> {
    platform_pages(platform)
        .into_iter()
        .flat_map(|page| page.groups)
        .flat_map(|group| group.rows)
        .find(|row| settings_key(row, platform).as_deref() == Some(key))
        .map(|row| row.label)
}

/// Keys reflect the settings file as written. Some rows are actions or facts
/// owned by the OS, and have no key in that file.
fn settings_key(row: &Row, platform: Platform) -> Option<Cow<'static, str>> {
    use RowId as R;
    let system = platform.id();
    let key = match row.binding {
        Binding::Preference { key } => key.file_key(),
        Binding::Native {
            key: Native::OpeningShortcut,
        } => return Some(format!("shortcut.{system}").into()),
        Binding::Command => {
            let command = serde_json::to_value(KeyCommand::of_row(row.id)?).ok()?;
            return Some(format!("keys.{}.{system}", command.as_str()?).into());
        }
        Binding::Native {
            key: Native::AutomaticUpdates | Native::Updates,
        } => "update_checks",
        _ => match row.id {
            R::DefaultFormat => "output",
            R::DefaultKeyFormat => "key_output",
            R::CitationLocale => "citation_locale",
            R::ZoteroProfile => "zotero_profile",
            R::AppFormats => "app_outputs",
            R::EditorEndpoint => "editor_endpoint",
            R::PinnedStyles => "pinned_styles",
            R::PauseAi => "pause_ai",
            R::UnpaywallEmail => "unpaywall_email",
            R::OnlineServices => "online_services",
            R::BackupFolder => "backup_folder",
            R::Library | R::ReloadLibrary | R::LibraryDetails => "library",
            _ => return None,
        },
    };
    Some(key.into())
}

fn diagnostics_row() -> Row {
    action(
        RowId::CopyDiagnostics,
        "settings-diagnostics",
        "settings-diagnostics-line",
        "picker-native-copy-diagnostics",
        Action::CopyDiagnostics,
    )
}

fn access_row(
    id: RowId,
    label: &'static str,
    line: &'static str,
    key: Native,
    states: &'static [StatusState],
    capability: Capability,
) -> Row {
    Row {
        search_words: &["settings-permission-words"],
        capability,
        ..command_row(id, label, line, Control::Status { states }, Binding::Native { key })
    }
}

const fn status(id: &'static str, text: &'static str, action: StatusEffect, label: &'static str) -> StatusState {
    StatusState {
        id,
        text,
        action: Some(StatusAction { id: action, label }),
    }
}

const SCREEN_ACCESS: &[StatusState] = &[
    status(
        "allowed",
        "settings-permission-on",
        StatusEffect::ShowScreenAccess,
        "settings-permission-review",
    ),
    status(
        "needed",
        "settings-permission-off",
        StatusEffect::ShowScreenAccess,
        "settings-permission-review",
    ),
];
const PORTAL_ACCESS: &[StatusState] = &[
    status(
        "allowed",
        "settings-permission-portal-ready",
        StatusEffect::OpenShortcuts,
        "settings-permission-shortcuts",
    ),
    status(
        "needed",
        "settings-permission-portal-needed",
        StatusEffect::OpenShortcuts,
        "settings-permission-shortcuts",
    ),
];
fn login_row() -> Row {
    Row {
        search_words: &["settings-startup-words"],
        capability: Capability::LoginItem,
        ..command_row(
            RowId::LoginItem,
            "general-login-label",
            "general-login-description",
            Control::Toggle { default: false },
            Binding::Native { key: Native::LoginItem },
        )
    }
}

/// The release channel shared by the native updaters.
const UPDATE_CHANNELS: &[OptionLabel] = &[
    OptionLabel {
        id: "stable",
        label: "settings-updates-channel-stable",
    },
    OptionLabel {
        id: "nightly",
        label: "settings-updates-channel-nightly",
    },
];

fn updates_row() -> Row {
    Row {
        search_words: &["settings-updates-words"],
        capability: Capability::Updates,
        ..command_row(
            RowId::Updates,
            "settings-updates-check",
            "settings-updates-check-description",
            Control::Status { states: UPDATES },
            Binding::Native { key: Native::Updates },
        )
    }
}

fn editor_row() -> Row {
    Row {
        help: "citations-editor-description",
        search_words: &["citations-editor-words"],
        ..command_row(
            RowId::EditorEndpoint,
            "citations-editor",
            "settings-permission-editor-line",
            Control::EditorEndpoint,
            Binding::Control,
        )
    }
}

/// Each online service's switch, drawn by the engine's detail page.
fn online_services_row() -> Row {
    Row {
        help: "settings-online-services-help",
        search_words: &[
            "settings-online-services-words",
            "university-title",
            "university-domain",
        ],
        ..detail(
            RowId::OnlineServices,
            "settings-online-services",
            "settings-online-services-line",
            None,
            Detail::OnlineServices {},
        )
    }
}

/// The email Unpaywall asks for; Unpaywall stays off until one is set.
fn unpaywall_email_row() -> Row {
    Row {
        search_words: &["settings-online-services-words"],
        enabled_when: Some(Condition::On {
            key: Preference::OnlineActions,
        }),
        ..command_row(
            RowId::UnpaywallEmail,
            "settings-unpaywall-email",
            "settings-unpaywall-email-line",
            Control::Text {
                placeholder: Some("settings-unpaywall-email-placeholder"),
            },
            Binding::Control,
        )
    }
}

fn ai_row() -> Row {
    Row {
        search_words: &["ai-apps-words"],
        ..detail(
            RowId::AiApps,
            "ai-apps-group",
            "ai-apps-description",
            None,
            Detail::Assistants {},
        )
    }
}

/// The same integration controls in Settings and Welcome's Writing page.
pub(crate) fn integration_row(
    app: WritingApp,
    id: RowId,
    label: &'static str,
    line: &'static str,
    help: &'static str,
    search: &'static [&'static str],
) -> Row {
    Row {
        help,
        search_words: search,
        capability: if app == WritingApp::Word {
            Capability::WordPane
        } else {
            Capability::Always
        },
        ..command_row(id, label, line, Control::Integration { app }, Binding::Control)
    }
}

fn paste_row(platform: Platform) -> Row {
    let mut paste = row(Preference::Paste);
    paste.control = Control::Toggle {
        default: paste_default(matches!(platform, Platform::Linux)),
    };
    paste
}

/// One item of Help. Every system shows the same items in the same order with
/// the same words, where it keeps help: the Mac's Help menu, the notification
/// area menu on Windows, and the tray menu on GNOME.
#[derive(Serialize, JsonSchema)]
pub struct HelpItem {
    pub command: HelpCommand,
    pub label: &'static str,
    /// A separator goes before this item.
    pub group_start: bool,
}

/// What a Help item does. Each shell handles every case, so a new one fails
/// to build until all three show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum HelpCommand {
    /// The Welcome window, to learn the basics again.
    Welcome,
    /// The Demo window (Mac).
    Demo,
    /// Every key: GNOME's shortcuts window (Ctrl+?), Settings > Shortcuts on
    /// the Mac and Windows, where each key can also be changed.
    KeyboardShortcuts,
    WhatsNew {
        url: &'static str,
    },
    /// Use the empty form only if the engine cannot fill it.
    Feedback {
        form: FeedbackKind,
        fallback: &'static str,
    },
    /// The offline diagnostics report, on the clipboard.
    CopyDiagnostics,
    /// About Ibis, where the system has no About item of its own.
    About,
}

/// Help on this system: learn, then tell the project, then About.
pub fn help(platform: Platform) -> Vec<HelpItem> {
    use HelpCommand::*;
    let system = platform.system();
    let item = |command, label, group_start| HelpItem {
        command,
        label,
        group_start,
    };
    let mut items = vec![item(Welcome, "onboarding-title", false)];
    if matches!(platform, Platform::MacOS) {
        items.push(item(Demo, crate::demo::demo(system).title, false));
    }
    items.extend([
        item(KeyboardShortcuts, "app-tray-shortcuts", false),
        item(
            WhatsNew {
                url: crate::about::RELEASES,
            },
            "app-tray-whats-new",
            false,
        ),
        item(
            Feedback {
                form: FeedbackKind::Problem,
                fallback: crate::about::PROBLEM_FORM,
            },
            "app-tray-problem",
            true,
        ),
        item(
            Feedback {
                form: FeedbackKind::Idea,
                fallback: crate::about::IDEA_FORM,
            },
            "app-tray-idea",
            false,
        ),
        item(CopyDiagnostics, "picker-native-copy-diagnostics", false),
    ]);
    // The Mac keeps About in the app menu.
    if !matches!(platform, Platform::MacOS) {
        items.push(item(About, "settings-about", true));
    }
    items
}

/// One place in the menu bar or tray menu. Every system lists them in this
/// order, with a separator before each group; a place with nothing to show at
/// the moment (no recent citations, no AI additions) is left out, and so is a
/// separator with nothing after it.
#[derive(Serialize, JsonSchema)]
pub struct StatusItem {
    pub command: StatusCommand,
    /// A separator goes before this item.
    pub group_start: bool,
}

/// What a place in the menu bar or tray menu holds. Each shell handles every
/// case, so a new one fails to build until all three draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum StatusCommand {
    /// Open the picker, with its key beside it.
    Open,
    /// Read words from the screen and search for them.
    SearchFromScreen,
    /// The Ibis window: the library or the open document.
    IbisWindow,
    /// Open a recently previewed document.
    OpenPreview,
    /// Look up and add a reference.
    AddReference,
    /// The last few citations, each copied again with one click.
    RecentCitations,
    /// The library's state and what fixes it: open, reload, choose, find.
    Library,
    /// AI additions waiting for review, when there are any.
    ReviewAiAdditions,
    /// Undo the last reference appended to a project's .bib.
    UndoProjectAppend,
    /// Cited references that are not in their project's .bib, each a submenu
    /// with the reason and what can be done.
    OpenProjectReferences,
    /// Pause or resume pasting, or allow it.
    PasteAccess,
    /// Pause or resume AI access, with its last request.
    AiAccess,
    /// Settings, with a note when newer settings wait in the backup folder.
    Settings,
    /// Restart to finish an update (Mac).
    Update,
    /// The Help submenu, as `help` declares it.
    Help,
    Quit,
}

/// Every desktop has the same places. A shell omits empty groups at display time.
pub fn status_menu(_platform: Platform) -> Vec<StatusItem> {
    use StatusCommand::*;
    let groups: [&[StatusCommand]; 8] = [
        &[Open, SearchFromScreen, IbisWindow, OpenPreview, AddReference],
        &[RecentCitations],
        &[Library],
        &[ReviewAiAdditions, UndoProjectAppend, OpenProjectReferences],
        &[PasteAccess, AiAccess],
        &[Settings, Update],
        &[Help],
        &[Quit],
    ];
    let mut items = Vec::new();
    for group in groups {
        for (index, &command) in group.iter().enumerate() {
            items.push(StatusItem {
                command,
                group_start: index == 0 && !items.is_empty(),
            });
        }
    }
    items
}

pub fn tray_paste(language: Language, enabled: bool) -> TrayPaste {
    let label = if enabled {
        "settings-pause-paste"
    } else {
        "settings-resume-paste"
    };
    TrayPaste {
        enabled,
        label: catalogue::say(language, label, &[]),
        allow: enabled.then(|| catalogue::say(language, "picker-native-allow-paste", &[])),
    }
}

/// Use the same recovery for a saved source and a picker opening. Never
/// offer to locate a file without a path or open an unavailable source.
pub fn tray_library(
    language: Language,
    name: Option<&str>,
    file: Option<&str>,
    problem: Option<&str>,
    fix: Option<PickerFix>,
) -> TrayLibrary {
    use TrayLibraryCommand::*;
    let file = file.filter(|path| !path.is_empty());
    let word = |id| catalogue::say(language, id, &[]);
    let named = |id, name| catalogue::say(language, id, &[("name", name)]);
    let item = |command, label| TrayLibraryAction { command, label };
    let choose = || item(Choose, word(PickerFix::ChooseLibrary.label_id()));
    let (summary, actions) = match (name, problem, fix) {
        (None, ..) => (word("library-none-chosen"), vec![choose()]),
        (Some(name), _, Some(PickerFix::LocateLibrary)) if file.is_some() => (
            problem.map_or_else(|| named("picker-native-library-missing", name), str::to_owned),
            vec![item(Locate, named("picker-native-find-library", name))],
        ),
        (Some(name), None, None) => (
            name.to_owned(),
            vec![
                item(Open, named("app-tray-open-file", name)),
                item(Reload, word(PickerFix::ReloadLibrary.label_id())),
                item(Choose, word("picker-switch-library")),
            ],
        ),
        (Some(name), _, _) => {
            let action = match fix {
                Some(PickerFix::ReloadLibrary) => item(Reload, word(PickerFix::ReloadLibrary.label_id())),
                Some(PickerFix::OpenZotero) => item(Open, word(PickerFix::OpenZotero.label_id())),
                Some(PickerFix::AllowFileAccess) => item(AllowFileAccess, word(PickerFix::AllowFileAccess.label_id())),
                _ => choose(),
            };
            (
                problem.map_or_else(|| named("picker-native-library-unreadable", name), str::to_owned),
                vec![action],
            )
        }
    };
    TrayLibrary {
        summary,
        file: file.map(str::to_owned),
        actions,
    }
}

/// Welcome fits at ordinary text sizes. Only the middle scrolls when space runs out.
#[derive(Serialize, JsonSchema)]
pub struct Onboarding {
    pub title: &'static str,
    pub opening: OnboardingOpening,
    /// Where the person can write, in the opening's order. The chosen one is where they practise.
    pub places: Vec<OnboardingPlace>,
    /// One thing at a time, on the page of the chosen place.
    pub moments: Vec<OnboardingMoment>,
    /// Over the reference list on that page.
    pub references: &'static str,
    pub back: &'static str,
    pub more_sources: &'static str,
    /// After the first found libraries, in the order supplied by discovery.
    pub secondary_sources: Vec<SettingsLibrarySourceId>,
    /// What the last moment offers, before the rows of the chosen place.
    pub ready: Vec<Row>,
    /// Over the library in use.
    pub library_title: &'static str,
    /// In its place while nothing is chosen, and that a citation can be tried
    /// first: nothing is ever chosen for the person.
    pub library_none: &'static str,
    pub library_later: &'static str,
    /// Over the found libraries and the ways to choose one, which the
    /// settings result carries in words.
    pub choices_title: &'static str,
    /// The most found libraries Welcome shows; Settings lists them all.
    pub found_limit: usize,
    /// Practice in order: open, search, cite. Each ticks once it is done.
    pub try_steps: Vec<OnboardingTryStep>,
    /// The sentence the practice citation lands in. The Writing step shows it again.
    pub try_sentence: &'static str,
    /// In place of the step's title and line once the citation lands.
    pub try_done_title: &'static str,
    pub try_done: &'static str,
    pub try_open: &'static str,
    /// After the citation lands: practise again.
    pub try_again: &'static str,
    pub moves_title: &'static str,
    /// Shown once the first citation has landed.
    pub moves: Vec<OnboardingTip>,
    pub preview_title: &'static str,
    /// Beside a chosen place whose setup is not the one shown: show it.
    pub writing_set_up: &'static str,
    /// Where do you write? Several may be chosen; the first that takes keys
    /// sets the key format.
    pub writing: Vec<OnboardingWriting>,
    pub recommended: Recommended,
    pub shortcut: Row,
    /// How to make the first real citation, with the live shortcut in it.
    pub cite: &'static str,
    /// The same, while no shortcut is set up.
    pub cite_unset: &'static str,
    /// The way on from the last step while nothing is chosen, back to the first.
    pub choose: &'static str,
    /// Where Ibis waits on this system.
    pub home: &'static str,
    /// The Demo window, opened from Welcome and the Help menu.
    pub demo: crate::demo::Demo,
}

/// The idea, before anything is asked: a shelf of papers, one key, and the same
/// paper cited in every place the person may write. One line at a time.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingOpening {
    /// The first example has keyboard focus until a person chooses a place.
    pub sample_place: OnboardingPlaceId,
    pub idea: &'static str,
    /// With the shortcut under it.
    pub kept: &'static str,
    pub found: &'static str,
    pub everywhere: &'static str,
    /// Stays, with the places to choose from.
    pub question: &'static str,
    pub skip: &'static str,
    /// From many fields, all real.
    pub shelf: Vec<OnboardingPaper>,
    pub heading: &'static str,
    pub mail: OnboardingMail,
}

#[derive(Serialize, JsonSchema)]
pub struct OnboardingPaper {
    pub title: &'static str,
    pub author: &'static str,
    pub year: &'static str,
    /// The one the key finds.
    pub chosen: bool,
}

/// The first lines of a message, for writing anywhere else.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingMail {
    pub to: &'static str,
    pub people: &'static str,
    pub subject: &'static str,
    pub topic: &'static str,
}

/// A page the person recognises, and how a citation looks on it.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingPlace {
    pub id: OnboardingPlaceId,
    /// Its mark, and what `settings/change` `choose-writing-places` takes.
    pub writing: WritingPlace,
    pub title: &'static str,
    /// The page's own name.
    pub document: &'static str,
    /// An output id for `picker/practice-open` and `picker/practice-paper`.
    pub output: &'static str,
    /// The opening's paper, cited there.
    pub citation: String,
    /// The page holds keys, which something else turns into a finished paper.
    pub finished: Option<&'static str>,
    /// What the `Style` moment offers; the first is the one it starts in.
    pub styles: Vec<OnboardingStyle>,
    /// Whether the citation can still change after it is in the document.
    pub line: &'static str,
    pub setup: Vec<Row>,
}

/// The whole page in one style, or as the file holds it.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingStyle {
    /// An output id for `picker/practice-paper`.
    pub output: &'static str,
    pub title: &'static str,
}

#[derive(Serialize, JsonSchema)]
pub struct OnboardingMoment {
    pub id: OnboardingMomentId,
    pub title: &'static str,
    pub line: Option<&'static str>,
    pub next: &'static str,
    /// Practice goes on to `Library`. In `Library`, in place of `next` while
    /// nothing is chosen.
    pub skip: Option<&'static str>,
    /// What the person writes here, with `$value` where the citation goes.
    pub sentence: Option<&'static str>,
    /// Open with the live shortcut (or the main button), type, then cite.
    pub instructions: Vec<OnboardingInstruction>,
    /// Replaces the instructions and the main button once the citation lands.
    pub landed: Option<OnboardingLanded>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnboardingLanded {
    pub line: Option<&'static str>,
    pub next: &'static str,
}

#[derive(Serialize, JsonSchema)]
pub struct OnboardingInstruction {
    pub event: PracticeProgress,
    /// `$value` is what to press or type.
    pub title: &'static str,
    /// Without one, the live shortcut.
    pub key: Option<String>,
    /// While no shortcut is set up.
    pub without_shortcut: Option<&'static str>,
}

/// One thing to do in practice; its words may name a key.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingTryStep {
    pub title: &'static str,
    pub key: Option<String>,
}

/// The settings that suit most people, as one switch over rows that each say
/// why. The switch is on while every row it can turn on is. Off, it names what
/// it would turn on; a row that the system refuses to turn on is named instead
/// as the exception. `settings/change` `use-recommended` does both ways, and the settings
/// result's `recommended_login` says what Open at Login, which the shell
/// holds, should then be.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsRecommended")]
pub struct Recommended {
    pub title: &'static str,
    pub all_on: &'static str,
    pub except: &'static str,
    pub turns_on: &'static str,
    pub rows: Vec<Row>,
}

/// The recommended switches the engine holds.
pub const RECOMMENDED: [Preference; 3] = [
    Preference::OnlineActions,
    Preference::RecentCitations,
    Preference::LearnSearch,
];

fn recommended(platform: Platform) -> Recommended {
    let mut rows: Vec<Row> = RECOMMENDED
        .into_iter()
        .map(|preference| Row {
            help_line: match preference {
                Preference::OnlineActions => "recommended-why-online",
                Preference::RecentCitations => "recommended-why-recent",
                _ => "recommended-why-learn",
            },
            ..row(preference)
        })
        .collect();
    rows.push(Row {
        help_line: "recommended-why-login",
        ..login_row()
    });
    rows.retain(|row| platform.supports(row.capability));
    Recommended {
        title: "recommended-title",
        all_on: "recommended-all-on",
        except: "recommended-except",
        turns_on: "recommended-turns-on",
        rows,
    }
}

/// One key on the tour. The command is platform-neutral: each shell draws it
/// with its own symbol; the keys are this system's default, written as its tips are.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingTip {
    pub command: PickerActionId,
    pub title: &'static str,
    pub line: &'static str,
    pub keys: Option<String>,
}

/// One place to write, and how it cites.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingWriting {
    pub id: WritingPlace,
    pub title: &'static str,
    /// Whether the citation can still change after it is in the document.
    pub line: &'static str,
    /// The practice paper cited as this place gets it.
    pub example: String,
    /// What this place needs set up. One place's rows show at a time, so the
    /// step never scrolls: the latest one chosen, or the one asked for.
    pub setup: Vec<Row>,
}

/// The person learns by citing, twice, then sees the whole page change style.
/// Return goes on from every moment.
pub(super) fn moments(platform: Platform) -> Vec<OnboardingMoment> {
    use OnboardingMomentId::*;
    let moment = |id, title, line, next| OnboardingMoment {
        id,
        title,
        line,
        next,
        skip: None,
        sentence: None,
        instructions: Vec::new(),
        landed: None,
    };
    let practice = |id, title, sentence, open: [&'static str; 2], typed: &str, landed| OnboardingMoment {
        skip: Some("welcome-skip"),
        sentence: Some(sentence),
        instructions: vec![
            OnboardingInstruction {
                event: PracticeProgress::Opened,
                title: open[0],
                key: None,
                without_shortcut: Some(open[1]),
            },
            OnboardingInstruction {
                event: PracticeProgress::Typed,
                title: "welcome-type",
                key: Some(typed.to_owned()),
                without_shortcut: None,
            },
            OnboardingInstruction {
                event: PracticeProgress::Submitted,
                title: "welcome-press",
                key: crate::keys::Binding::parse("Return").map(|key| key.label(platform.system())),
                without_shortcut: None,
            },
        ],
        landed: Some(landed),
        ..moment(id, title, None, "app-tray-open")
    };
    vec![
        practice(
            Cite,
            "welcome-idea",
            "welcome-cite-sentence",
            ["welcome-cite-open", "welcome-cite-open-without"],
            "Shannon",
            OnboardingLanded {
                line: None,
                next: "welcome-cite-next",
            },
        ),
        practice(
            Page,
            "welcome-page-title",
            "welcome-page-sentence",
            ["welcome-page-open", "welcome-page-open-without"],
            "Turing 433",
            OnboardingLanded {
                line: Some("welcome-page-landed-line"),
                next: "onboarding-next",
            },
        ),
        moment(Style, "welcome-style-title", None, "welcome-set-up"),
        OnboardingMoment {
            skip: Some("welcome-not-now"),
            ..moment(
                Library,
                "settings-welcome-choices-title",
                Some("welcome-library-line"),
                "onboarding-next",
            )
        },
        moment(
            Ready,
            "welcome-ready-title",
            Some(match platform {
                Platform::MacOS => "welcome-real-mac",
                Platform::Windows => "welcome-real-windows",
                Platform::Linux => "welcome-real-linux",
            }),
            "settings-welcome-finish",
        ),
    ]
}

fn opening() -> OnboardingOpening {
    let paper = |title, author, year| OnboardingPaper {
        title,
        author,
        year,
        chosen: year == "1948",
    };
    OnboardingOpening {
        sample_place: OnboardingPlaceId::Word,
        idea: "welcome-idea",
        kept: "welcome-kept",
        found: "welcome-found",
        everywhere: "welcome-everywhere",
        question: "settings-welcome-writing-title",
        skip: "welcome-skip",
        shelf: vec![
            paper("On the Origin of Species", "Charles Darwin", "1859"),
            paper("On the Electrodynamics of Moving Bodies", "Albert Einstein", "1905"),
            paper("The Strength of Weak Ties", "Mark S. Granovetter", "1973"),
            paper("Computing Machinery and Intelligence", "Alan M. Turing", "1950"),
            paper("The Structure of Scientific Revolutions", "Thomas S. Kuhn", "1962"),
            paper(
                "Prospect Theory: An Analysis of Decision under Risk",
                "Kahneman & Tversky",
                "1979",
            ),
            paper("Molecular Structure of Nucleic Acids", "Watson & Crick", "1953"),
            paper("Attention Is All You Need", "Vaswani et al.", "2017"),
            paper(
                "A Quantitative Description of Membrane Current",
                "Hodgkin & Huxley",
                "1952",
            ),
            paper("A Mathematical Theory of Communication", "Claude E. Shannon", "1948"),
        ],
        heading: "welcome-heading",
        mail: OnboardingMail {
            to: "welcome-mail-to",
            people: "welcome-mail-people",
            subject: "welcome-mail-subject",
            topic: "welcome-mail-topic",
        },
    }
}

pub(super) fn places(platform: Platform) -> Vec<OnboardingPlace> {
    use OnboardingPlaceId::*;
    let style = |output, title| OnboardingStyle { output, title };
    let mut writing = writing(platform);
    let mut place = |id, title, document| {
        let place = match id {
            GoogleDocs => WritingPlace::GoogleDocs,
            Word => WritingPlace::Word,
            LibreOffice => WritingPlace::LibreOffice,
            Latex => WritingPlace::Latex,
            Markdown => WritingPlace::Markdown,
            Anywhere => WritingPlace::Anywhere,
        };
        let index = writing.iter().position(|known| known.id == place)?;
        let known = writing.swap_remove(index);
        let keys = key_format(place);
        Some(OnboardingPlace {
            id,
            writing: place,
            title,
            document,
            output: keys.unwrap_or("apa"),
            citation: known.example,
            finished: match place {
                WritingPlace::Latex => Some("welcome-document-latex-finished"),
                WritingPlace::Markdown => Some("welcome-document-markdown-finished"),
                _ => None,
            },
            styles: match keys {
                Some(keys) => vec![
                    style(keys, "welcome-style-file"),
                    style("apa", "welcome-style-finished"),
                ],
                None => vec![
                    style("apa", "welcome-style-apa"),
                    style("ieee", "welcome-style-ieee"),
                    style("chicago-author-date", "welcome-style-chicago"),
                ],
            },
            line: known.line,
            setup: known.setup,
        })
    };
    [
        place(
            GoogleDocs,
            "settings-welcome-writing-google-docs",
            "welcome-document-docs",
        ),
        place(Word, "settings-welcome-writing-word", "welcome-document-word"),
        place(Latex, "welcome-place-latex", "welcome-document-latex"),
        place(Markdown, "welcome-place-markdown", "welcome-document-markdown"),
        place(Anywhere, "welcome-place-anywhere", "welcome-document-mail"),
        place(LibreOffice, "settings-libreoffice", "welcome-document-word"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn onboarding(platform: Platform) -> Onboarding {
    let key = |key| crate::keys::Binding::parse(key).map(|key| key.label(platform.system()));
    let try_step = |title, key| OnboardingTryStep { title, key };
    Onboarding {
        title: "onboarding-title",
        opening: opening(),
        places: places(platform),
        moments: moments(platform),
        references: "picker-references",
        back: "onboarding-back",
        more_sources: "welcome-more-sources",
        secondary_sources: vec![
            SettingsLibrarySourceId::PreviousZotero,
            SettingsLibrarySourceId::ZoteroWeb,
        ],
        ready: [
            Some(shortcut_row(platform)),
            Some(match platform {
                // Finishing setup requests the system permission only when paste is on.
                Platform::MacOS => Row {
                    help_line: "welcome-paste-permission",
                    ..paste_row(platform)
                },
                _ => paste_access_row(platform),
            }),
            Some(login_row()),
        ]
        .into_iter()
        .flatten()
        .filter(|row| platform.supports(row.capability))
        .collect(),
        library_title: "settings-welcome-library-title",
        library_none: "settings-welcome-library-none",
        library_later: "settings-welcome-library-later",
        choices_title: "settings-welcome-choices-title",
        found_limit: 2,
        try_steps: vec![
            try_step("settings-welcome-try-step-open", None),
            try_step("settings-welcome-try-step-type", None),
            try_step("settings-welcome-try-step-cite", key("Return")),
        ],
        try_sentence: "settings-welcome-paste-sentence",
        try_done_title: "settings-welcome-try-done-title",
        try_done: "settings-welcome-try-done",
        try_open: "settings-welcome-try-open",
        try_again: "settings-welcome-try-again",
        moves_title: "settings-welcome-moves-title",
        moves: moves(platform),
        preview_title: "settings-welcome-preview-title",
        writing_set_up: "settings-welcome-writing-set-up",
        writing: writing(platform),
        recommended: recommended(platform),
        shortcut: shortcut_row(platform),
        cite: "settings-welcome-cite",
        cite_unset: "settings-welcome-cite-unset",
        choose: "settings-welcome-choose",
        home: match platform {
            Platform::MacOS => "settings-welcome-home-mac",
            Platform::Windows => "settings-welcome-home-windows",
            Platform::Linux => "settings-welcome-home-linux",
        },
        demo: crate::demo::demo(platform.system()),
    }
}

/// The key format a place to write sets, if it takes keys: LaTeX `\cite`,
/// Markdown and Pandoc `[@key]`. Word, Google Docs and anywhere else keep
/// formatted citations in your style.
pub fn key_format(place: WritingPlace) -> Option<&'static str> {
    match place {
        WritingPlace::Latex => Some("cite"),
        WritingPlace::Markdown => Some("pandoc"),
        WritingPlace::Word | WritingPlace::LibreOffice | WritingPlace::GoogleDocs | WritingPlace::Anywhere => None,
    }
}

/// The practice paper in the default style and by its key, as the bundled samples have it.
const PRACTICE_CITATION: &str = "(Shannon, 1948)";
const PRACTICE_KEY: &str = "shannon1948";

fn writing(platform: Platform) -> Vec<OnboardingWriting> {
    let place = |id, title, line, setup: &[WritingApp]| OnboardingWriting {
        id,
        title,
        line,
        example: key_format(id)
            .and_then(crate::outputs::find)
            .and_then(|entry| Some(entry.example.as_ref()?.replace("key", PRACTICE_KEY)))
            .unwrap_or_else(|| PRACTICE_CITATION.to_owned()),
        setup: integrations(platform)
            .into_iter()
            .filter(|row| matches!(&row.control, Control::Integration { app } if setup.contains(app)))
            .collect(),
    };
    vec![
        place(
            WritingPlace::Latex,
            "settings-welcome-writing-latex",
            "settings-welcome-writing-latex-line",
            &[],
        ),
        place(
            WritingPlace::Markdown,
            "settings-welcome-writing-markdown",
            "settings-welcome-writing-markdown-line",
            &[WritingApp::Obsidian],
        ),
        place(
            WritingPlace::Word,
            "settings-welcome-writing-word",
            match platform {
                Platform::MacOS => "settings-welcome-writing-word-line",
                Platform::Windows => "settings-word-fields-line",
                Platform::Linux => "settings-welcome-writing-anywhere-line",
            },
            &[WritingApp::Word],
        ),
        place(
            WritingPlace::LibreOffice,
            "settings-welcome-writing-writer",
            "settings-welcome-writing-writer-line",
            &[WritingApp::LibreOffice],
        ),
        place(
            WritingPlace::GoogleDocs,
            "settings-welcome-writing-google-docs",
            if offered(Resting::LiveGoogleDocs) {
                "settings-welcome-writing-google-docs-line"
            } else {
                "settings-welcome-writing-anywhere-line"
            },
            &[WritingApp::GoogleDocs],
        ),
        place(
            WritingPlace::Anywhere,
            "settings-welcome-writing-anywhere",
            "settings-welcome-writing-anywhere-line",
            &[],
        ),
    ]
}

/// One key as this system writes it, with its default key here.
fn tip(platform: Platform, command: PickerActionId, title: &'static str, line: &'static str) -> OnboardingTip {
    let system = platform.system();
    OnboardingTip {
        command,
        title,
        line,
        keys: crate::keys::defaults(command, system)
            .first()
            .and_then(|key| crate::keys::Binding::parse(key))
            .map(|binding| binding.label(system)),
    }
}

/// What to try after the first citation, in the order a newcomer needs them.
fn moves(platform: Platform) -> Vec<OnboardingTip> {
    use PickerActionId::*;
    vec![
        tip(
            platform,
            Toggle,
            "settings-welcome-tip-several",
            "settings-welcome-tip-several-line",
        ),
        tip(
            platform,
            Peek,
            "settings-welcome-tip-peek",
            "settings-welcome-tip-peek-line",
        ),
        tip(
            platform,
            Format,
            "settings-welcome-tip-format",
            "settings-welcome-tip-format-line",
        ),
        tip(
            platform,
            Actions,
            "settings-welcome-tip-commands",
            "settings-welcome-tip-commands-line",
        ),
    ]
}

/// Settings and the Welcome window share row types, so one schema carries both.
pub fn schema() -> schemars::Schema {
    let mut generator = schemars::SchemaGenerator::default();
    generator.subschema_for::<Onboarding>();
    generator.subschema_for::<HelpItem>();
    generator.subschema_for::<StatusItem>();
    generator.into_root_schema_for::<Page>()
}

#[derive(Clone, Copy, Debug)]
pub enum Platform {
    MacOS,
    Windows,
    Linux,
}

impl Platform {
    pub const ALL: [Self; 3] = [Self::MacOS, Self::Windows, Self::Linux];

    /// The system this engine runs on.
    pub const HERE: Self = match crate::SYSTEM {
        ibis_core::destination::System::Macos => Self::MacOS,
        ibis_core::destination::System::Windows => Self::Windows,
        _ => Self::Linux,
    };

    /// The system whose apps and keys this platform's shell serves.
    pub const fn system(self) -> ibis_core::destination::System {
        match self {
            Self::MacOS => ibis_core::destination::System::Macos,
            Self::Windows => ibis_core::destination::System::Windows,
            Self::Linux => ibis_core::destination::System::Linux,
        }
    }

    pub const fn id(self) -> &'static str {
        crate::app_context::system_name(self.system())
    }

    fn supports(self, capability: Capability) -> bool {
        match capability {
            Capability::Always => true,
            Capability::NativePaste | Capability::LoginItem => true,
            Capability::PastePermission => matches!(self, Self::MacOS | Self::Linux),
            Capability::PickerAppearance => matches!(self, Self::MacOS | Self::Windows | Self::Linux),
            // GTK further restricts this to displays with safe selection ownership checks.
            Capability::ClipboardRestore => true,
            // Sparkle on the Mac and engine-managed per-user installs elsewhere.
            Capability::Updates => true,
            Capability::SettingsFile => true,
            Capability::ScreenReading => matches!(self, Self::MacOS),
            Capability::WordPane => matches!(self, Self::MacOS | Self::Windows),
            Capability::PreviewPanel => matches!(self, Self::MacOS | Self::Windows),
            Capability::ColourMenuBar => matches!(self, Self::MacOS),
            Capability::ShortcutPortal => matches!(self, Self::Linux),
            Capability::PickerPlacement => matches!(self, Self::MacOS),
        }
    }

    /// A word as this system shows it; `{IBIS_VALUE}` marks a value the shell fills in.
    fn text(self, language: Language, id: &'static str) -> Result<String, DeclarationError> {
        if let Some(choice) = id
            .strip_prefix(catalogue::parity::OWN_NAME)
            .and_then(Language::from_tag)
            && choice.review() == ibis_core::contract::Review::Machine
        {
            return Ok(catalogue::say(
                language,
                "language-preview-name",
                &[("name", choice.name())],
            ));
        }
        catalogue::said(
            language,
            id,
            &[
                ("platform", self.id()),
                ("value", VALUE),
                ("count", COUNT),
                ("review", review(language)),
            ],
        )
        .ok_or(DeclarationError::MissingWord(id))
    }
}

/// Whether the language is machine-drafted, so its Settings row can say so.
const fn review(language: Language) -> &'static str {
    match language.review() {
        ibis_core::contract::Review::Machine => "machine",
        ibis_core::contract::Review::Reviewed => "reviewed",
    }
}

const VALUE: &str = "{IBIS_VALUE}";
const COUNT: &str = "{IBIS_COUNT}";

/// Why a shell's Settings declaration could not be compiled.
#[derive(Debug, PartialEq, Eq)]
pub enum DeclarationError {
    MissingWord(&'static str),
}

impl std::fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingWord(id) => write!(f, "missing settings word {id}"),
        }
    }
}

#[derive(Serialize)]
pub struct Declaration {
    pub pages: Vec<Page>,
    pub onboarding: Onboarding,
    pub help: Vec<HelpItem>,
    pub status_menu: Vec<StatusItem>,
    pub words: BTreeMap<&'static str, String>,
}

impl Control {
    /// The words a control shows besides its row's label and help.
    fn words(&self) -> Vec<&'static str> {
        match self {
            Self::Choice { options, .. } => options.iter().map(|option| option.label).collect(),
            Self::Status { states } => states
                .iter()
                .flat_map(|state| std::iter::once(state.text).chain(state.action.as_ref().map(|action| action.label)))
                .collect(),
            Self::Detail { button, .. } => button.iter().copied().collect(),
            Self::Shortcut { unavailable, .. } => unavailable.iter().copied().collect(),
            Self::Text { placeholder } => placeholder.iter().copied().collect(),
            Self::Action { button } => vec![button],
            Self::EditorEndpoint => vec![
                "citations-editor-address",
                "citations-editor-address-description",
                "citations-editor-copy",
                "citations-editor-copied",
            ],
            Self::Library { choose } => vec![*choose, "settings-found-title", "settings-use-found"],
            Self::Toggle { .. } | Self::Integration { .. } => Vec::new(),
        }
    }
}

/// One row a Settings search found, with the pane that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettingsHit")]
pub struct Hit {
    pub page: PageId,
    pub row: RowId,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SettingsSearchRequest")]
pub struct SearchRequest {
    pub query: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "SettingsSearchResult")]
pub struct SearchResult {
    /// Matching rows, best first; empty for an empty query.
    pub hits: Vec<Hit>,
}

/// Search the Settings this system shows, in the engine's language.
pub fn search(request: &SearchRequest) -> SearchResult {
    let hits = compile(Platform::HERE, catalogue::language())
        .map(|declaration| declaration.search(&request.query))
        .unwrap_or_default();
    SearchResult { hits }
}

impl Declaration {
    /// Rows whose words hold every word of `query`, in any case and without
    /// accents: an exact label first, then a label that starts with the query,
    /// a label holding every word, then the pane, group, help, search and
    /// choice words. Picker keys follow every other row, so "copy" finds the
    /// paste setting before the Copy key. Every system ranks the same rows the same way.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let fold = ibis_core::search::normalize;
        let query = fold(query);
        let words: Vec<&str> = query.split(' ').filter(|word| !word.is_empty()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let text = |id: &str| self.words.get(id).map_or("", String::as_str);
        let mut hits: Vec<(usize, Hit)> = Vec::new();
        for page in &self.pages {
            for group in &page.groups {
                for row in &group.rows {
                    let label = fold(text(row.label));
                    let mut rest = vec![page.title, row.help_line, row.help];
                    rest.extend(group.title);
                    rest.extend(row.search_words);
                    rest.extend(row.control.words());
                    if let Some(key) = &row.settings_key {
                        rest.push(key);
                    }
                    let rank = if row.settings_key.as_ref().is_some_and(|key| fold(key) == query) || label == query {
                        0
                    } else if label.starts_with(&query) {
                        1
                    } else if words.iter().all(|word| label.contains(word)) {
                        2
                    } else {
                        let all = rest.iter().fold(label, |all, id| {
                            all + " " + &fold(self.words.get(*id).map_or(*id, String::as_str))
                        });
                        if !words.iter().all(|word| all.contains(word)) {
                            continue;
                        }
                        3
                    };
                    let rank = if matches!(row.binding, Binding::Command) {
                        rank + 4
                    } else {
                        rank
                    };
                    hits.push((
                        rank,
                        Hit {
                            page: page.id,
                            row: row.id,
                        },
                    ));
                }
            }
        }
        // A stable sort keeps declaration order within a rank.
        hits.sort_by_key(|(rank, _)| *rank);
        let mut seen = std::collections::HashSet::new();
        hits.into_iter()
            .filter_map(|(_, hit)| seen.insert(hit.row).then_some(hit))
            .collect()
    }
}

/// The Settings and Welcome windows for one system, with every word they show in `language`.
pub fn compile(platform: Platform, language: Language) -> Result<Declaration, DeclarationError> {
    let pages = platform_pages(platform);
    let onboarding = onboarding(platform);
    let mut words = BTreeMap::new();
    let mut add = |id| -> Result<(), DeclarationError> {
        words.insert(id, platform.text(language, id)?);
        Ok(())
    };
    let row_words = |row: &Row| {
        [row.label, row.help_line, row.help]
            .into_iter()
            .chain(row.search_words.iter().copied())
            .chain(row.control.words())
            .collect::<Vec<_>>()
    };
    for page in &pages {
        for id in [page.title, page.reset, page.changed_marker] {
            add(id)?;
        }
        for group in &page.groups {
            for id in group.title.into_iter().chain(group.footer) {
                add(id)?;
            }
            for row in &group.rows {
                row_words(row).into_iter().try_for_each(&mut add)?;
            }
        }
    }
    for id in [
        "shortcuts-configure",
        "settings-matching",
        "settings-clear-query",
        "onboarding-card-close",
        "settings-import-button",
        "settings-export-button",
        "settings-copy-key",
        "settings-pause-ai",
        "settings-resume-ai",
        "app-tray-help",
        "settings-reset-page-confirm",
        "settings-cancel",
        // The title of the question a Google Docs sidebar asks, while its row rests.
        "settings-google-docs",
        "picker-word-done",
        "picker-word-restore-style",
        "picker-order-style",
        "picker-order-kept",
        "picker-word-not-done",
        "settings-detail-refresh",
        "settings-tool-path-installed",
        "settings-custom-style-load",
        "settings-project-choose-bibliography",
        "import-preflight-choose",
        "settings-open-failed",
        "settings-page-reset-done",
        "settings-reset-row",
        "settings-found-title",
        "settings-use-found",
        "about-fact-thoth",
        "about-fact-scarlet",
        "about-fact-bill",
        "about-fact-flight",
        "about-fact-label",
        "onboarding-back",
    ] {
        add(id)?;
    }
    if matches!(platform, Platform::MacOS) {
        // Static review captures use invented replies and never contact the engine.
        for id in [
            "settings-obsidian-vault-off",
            "settings-obsidian-vault-on",
            "settings-obsidian-vault-disabled",
            "settings-obsidian-vault-outdated",
            "settings-obsidian-failed",
            "settings-obsidian-update",
            "settings-obsidian-reopen",
            "settings-word-needed",
            "settings-word-set-up",
            "settings-word-remove",
            "settings-libreoffice-needed",
            "settings-libreoffice-add",
        ] {
            add(id)?;
        }
    }
    for row in std::iter::once(&onboarding.shortcut)
        .chain(&onboarding.ready)
        .chain(&onboarding.recommended.rows)
        .chain(onboarding.places.iter().flat_map(|place| &place.setup))
        .chain(onboarding.writing.iter().flat_map(|place| &place.setup))
    {
        row_words(row).into_iter().try_for_each(&mut add)?;
    }
    for moment in &onboarding.moments {
        let instructions = moment.instructions.iter();
        let landed = moment.landed.iter();
        [moment.title, moment.next]
            .into_iter()
            .chain(moment.line)
            .chain(moment.skip)
            .chain(moment.sentence)
            .chain(instructions.flat_map(|step| std::iter::once(step.title).chain(step.without_shortcut)))
            .chain(landed.flat_map(|landed| std::iter::once(landed.next).chain(landed.line)))
            .try_for_each(&mut add)?;
    }
    for place in &onboarding.places {
        [place.title, place.document, place.line]
            .into_iter()
            .chain(place.finished)
            .chain(place.styles.iter().map(|style| style.title))
            .try_for_each(&mut add)?;
    }
    let opening = &onboarding.opening;
    for id in [
        opening.idea,
        opening.kept,
        opening.found,
        opening.everywhere,
        opening.question,
        opening.skip,
        opening.heading,
        opening.mail.to,
        opening.mail.people,
        opening.mail.subject,
        opening.mail.topic,
    ] {
        add(id)?;
    }
    for id in [
        onboarding.title,
        onboarding.back,
        onboarding.more_sources,
        onboarding.references,
        onboarding.library_title,
        onboarding.library_none,
        onboarding.library_later,
        onboarding.choices_title,
        onboarding.try_sentence,
        onboarding.try_done_title,
        onboarding.try_done,
        onboarding.try_open,
        onboarding.try_again,
        onboarding.moves_title,
        onboarding.preview_title,
        onboarding.writing_set_up,
        onboarding.recommended.title,
        onboarding.recommended.all_on,
        onboarding.recommended.except,
        onboarding.recommended.turns_on,
        onboarding.cite,
        onboarding.cite_unset,
        onboarding.choose,
        onboarding.home,
    ]
    .into_iter()
    .chain(onboarding.try_steps.iter().map(|step| step.title))
    .chain(onboarding.moves.iter().flat_map(|tip| [tip.title, tip.line]))
    .chain(onboarding.writing.iter().flat_map(|place| [place.title, place.line]))
    {
        add(id)?;
    }
    onboarding.demo.words().try_for_each(&mut add)?;
    let help = help(platform);
    help.iter().try_for_each(|item| add(item.label))?;
    Ok(Declaration {
        pages,
        onboarding,
        help,
        status_menu: status_menu(platform),
        words,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(declaration: &Declaration) -> impl Iterator<Item = &Row> {
        declaration
            .pages
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows)
    }

    // Compiling includes the full word catalogue. Reuse each platform's
    // declaration across the checks that a shell makes on the same pages.
    #[test]
    fn settings_and_welcome_on_each_platform() {
        crate::resting::wake();
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            paste_controls(platform, &declaration);
            shortcut_control(platform, &declaration);
            row_help(&declaration);
            action_destinations(platform, &declaration);
            search_ranking(platform, &declaration);
            settings_and_welcome(platform, &declaration);
            for item in &declaration.help {
                assert!(declaration.words.contains_key(item.label), "{}", item.label);
            }
        }
    }

    fn action_destinations(platform: Platform, declaration: &Declaration) {
        let welcome = &declaration.onboarding;
        for row in rows(declaration)
            .chain([&welcome.shortcut])
            .chain(&welcome.recommended.rows)
            .chain(welcome.writing.iter().flat_map(|place| &place.setup))
        {
            assert_eq!(
                matches!(row.binding, Binding::Action { .. }),
                matches!(row.control, Control::Action { .. }),
                "{platform:?} {:?}",
                row.id
            );
            if let Binding::Action { key } = row.binding {
                assert!(row.target.is_none());
                if matches!(key, Action::OpenLanguageSettings) {
                    assert!(matches!(platform, Platform::MacOS));
                }
            }
            if let Some(target) = row.target {
                assert!(
                    declaration.pages.iter().any(|page| page.id == target),
                    "{platform:?} {:?}",
                    row.id
                );
            }
        }
    }

    fn paste_controls(platform: Platform, declaration: &Declaration) {
        let paste = [
            Capability::NativePaste,
            Capability::PastePermission,
            Capability::ClipboardRestore,
        ];
        let paste_rows: Vec<_> = rows(declaration)
            .filter_map(|row| (row.target.is_none() && paste.contains(&row.capability)).then_some(row.id))
            .collect();
        if let Some(row) = rows(declaration).find(|row| row.id == RowId::PasteAccess) {
            let Control::Status { states } = row.control else {
                panic!("paste access has a status control")
            };
            let buttons: Vec<_> = states
                .iter()
                .filter(|state| state.action.is_some())
                .map(|state| state.id)
                .collect();
            if matches!(platform, Platform::MacOS) {
                assert_eq!(buttons, ["needed", "limited"]);
            } else {
                assert_eq!(buttons, ["needed"]);
            }
        }
        match platform {
            Platform::MacOS => {
                assert_eq!(paste_rows, [RowId::Paste, RowId::PasteAccess, RowId::GiveBackClipboard]);
                assert!(declaration.words["general-paste-description"].contains("⌘V"));
            }
            // Windows pastes without a permission to ask for.
            Platform::Windows => {
                assert_eq!(paste_rows, [RowId::Paste, RowId::GiveBackClipboard]);
                assert!(!declaration.words["picker-native-settings-give-back-description"].contains("macOS"));
                assert!(declaration.words["general-paste-description"].contains("Ctrl+V"));
                assert!(!declaration.words.contains_key("picker-native-settings-paste-access"));
            }
            Platform::Linux => {
                assert_eq!(paste_rows, [RowId::Paste, RowId::PasteAccess, RowId::GiveBackClipboard]);
                assert!(declaration.words["general-paste-description"].contains("Ctrl+V"));
            }
        }
    }

    fn row_help(declaration: &Declaration) {
        for row in rows(declaration) {
            let line = &declaration.words[row.help_line];
            let help = &declaration.words[row.help];
            assert!(
                !line.trim().is_empty() && *line != declaration.words[row.label],
                "{:?}",
                row.id
            );
            assert!(
                line.len() <= 90 && !line.trim_end_matches('.').contains(". "),
                "{:?}'s help line is one short sentence: {line}",
                row.id
            );
            assert!(help.len() >= line.len(), "{:?}", row.id);
        }
    }

    fn search_ranking(platform: Platform, declaration: &Declaration) {
        let first = |query: &str| declaration.search(query).first().map(|hit| hit.row);
        assert_eq!(first("Reload Library"), Some(RowId::ReloadLibrary), "{platform:?}");
        // Words beyond the label count, in any case and without accents.
        assert_eq!(first("COMPÁCT"), Some(RowId::Density), "{platform:?}");
        assert!(declaration.search("  ").is_empty());
        assert!(declaration.search("zzzz").is_empty());
        // A row on a page behind another row leads to that row.
        for (words, row) in [
            ("adding to zotero", RowId::LibraryDetails),
            ("better bibtex", RowId::LibraryDetails),
            ("api key", RowId::ZoteroWeb),
            ("shared bibliography", RowId::SharedBib),
        ] {
            let hits = declaration.search(words);
            assert!(hits.iter().any(|hit| hit.row == row), "{words}: {hits:?}");
        }
        let hits = declaration.search("library");
        assert_eq!(
            hits[0],
            Hit {
                page: PageId::Libraries,
                row: RowId::Library
            },
            "{platform:?}"
        );
        // A setting comes before a picker key with the same words.
        let rows: Vec<_> = declaration
            .search("larger text")
            .into_iter()
            .map(|hit| hit.row)
            .collect();
        let setting = rows.iter().position(|row| *row == RowId::TextSize);
        let key = rows.iter().position(|row| *row == RowId::KeyLargerText);
        assert!(
            key.is_some() && setting.is_none_or(|setting| Some(setting) < key),
            "{platform:?}: {rows:?}"
        );
    }

    fn settings_and_welcome(platform: Platform, declaration: &Declaration) {
        use std::collections::HashSet;
        let row_ids: Vec<_> = rows(declaration).map(|row| row.id).collect();
        assert_eq!(
            rows(declaration)
                .filter(|row| matches!(
                    row.binding,
                    Binding::Native {
                        key: Native::OpeningShortcut
                    }
                ))
                .count(),
            1
        );
        let picker_keys = rows(declaration)
            .filter(|row| matches!(row.binding, Binding::Command))
            .map(|row| row.id)
            .collect::<HashSet<_>>();
        let system = platform.system();
        let rebindable = KeyCommand::all()
            .filter(|command| command.rebindable(system))
            .filter_map(KeyCommand::row)
            .collect::<HashSet<_>>();
        assert_eq!(picker_keys, rebindable, "{platform:?}");
        assert_eq!(declaration.search("command palette")[0].page, PageId::Citing);
        let welcome = &declaration.onboarding;
        let apps: Vec<_> = welcome
            .writing
            .iter()
            .flat_map(|place| &place.setup)
            .map(|row| {
                let settings = rows(declaration).find(|r| r.id == row.id).unwrap();
                assert_eq!(
                    serde_json::to_value(settings).unwrap(),
                    serde_json::to_value(row).unwrap()
                );
                match row.control {
                    Control::Integration { app } => app,
                    _ => panic!("missing integration"),
                }
            })
            .collect();
        let all = [
            WritingApp::Obsidian,
            WritingApp::Word,
            WritingApp::LibreOffice,
            WritingApp::GoogleDocs,
        ];
        let expected: Vec<_> = all
            .into_iter()
            .filter(|app| *app != WritingApp::Word || !matches!(platform, Platform::Linux))
            .collect();
        assert_eq!(apps, expected);
        assert_eq!(welcome.shortcut.id, RowId::Shortcut);
        assert_eq!(
            row_ids.contains(&RowId::ShortcutPortal),
            matches!(platform, Platform::Linux)
        );
    }

    fn shortcut_control(platform: Platform, declaration: &Declaration) {
        let row = rows(declaration).find(|row| row.id == RowId::GeneralShortcut).unwrap();
        assert!(!row.search_words.contains(&"shortcuts-refusal-unavailable"));
        let Control::Shortcut {
            recordable,
            unavailable,
        } = row.control
        else {
            panic!("the shortcut row records the shortcut");
        };
        match platform {
            Platform::MacOS | Platform::Windows => assert!(recordable && unavailable.is_none()),
            Platform::Linux => {
                assert!(!recordable && declaration.words[unavailable.unwrap()].contains("application launcher"))
            }
        }
    }

    #[test]
    fn backup_paste_words_follow_the_platform() {
        for platform in Platform::ALL {
            let words = |value| value_words(platform, Preference::Paste, value);
            assert_eq!(
                words(None),
                words(Some(&serde_json::Value::Bool(paste_default(matches!(
                    platform,
                    Platform::Linux
                )))))
            );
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
    fn language_choices_mark_only_machine_previews() {
        for platform in Platform::ALL {
            for language in Language::ALL {
                let line = if matches!(platform, Platform::MacOS) {
                    "settings-interface-language-system-line"
                } else {
                    "settings-interface-language-line"
                };
                let help = platform.text(language, line).unwrap();
                let preview = catalogue::say(language, "language-preview", &[]);
                assert_eq!(
                    help.contains(&preview),
                    language.review() == ibis_core::contract::Review::Machine
                );
                for (option, choice) in InterfaceLanguage::OPTIONS[1..].iter().zip(Language::ALL) {
                    let label = platform.text(language, option.label).unwrap();
                    assert!(label.contains(choice.name()));
                    assert_eq!(
                        label == choice.name(),
                        choice.review() == ibis_core::contract::Review::Reviewed
                    );
                }
            }
        }
    }

    #[test]
    fn each_preference_has_exactly_one_row() {
        crate::resting::wake();
        use Preference::*;
        for platform in Platform::ALL {
            let omitted: &[Preference] = match platform {
                Platform::MacOS => &[InterfaceLanguage, SearchLibrary],
                Platform::Windows => &[MonochromeMenuBar, PickerPlacement],
                Platform::Linux => &[MonochromeMenuBar, PickerPlacement, PreviewPanel, WordFields],
            };
            let mut expected: Vec<_> = Preference::ALL
                .iter()
                .copied()
                .filter(|key| !omitted.contains(key))
                .map(Preference::file_key)
                .collect();
            expected.sort_unstable();
            let mut declared: Vec<_> = platform_pages(platform)
                .into_iter()
                .flat_map(|page| page.groups)
                .flat_map(|group| group.rows)
                .filter_map(|row| match row.binding {
                    Binding::Preference { key } => Some(key.file_key()),
                    Binding::Native { .. }
                    | Binding::Action { .. }
                    | Binding::Command
                    | Binding::Control
                    | Binding::DetailLink => None,
                })
                .collect();
            declared.sort_unstable();
            assert_eq!(declared, expected, "{platform:?}");
        }
    }

    #[test]
    fn welcome_pages_and_editors_are_directly_searchable() {
        crate::resting::wake();
        let defaults = crate::settings::DEFAULTS;
        assert!(defaults.online_actions && defaults.recent_citations && defaults.learn_search);
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let welcome = &declaration.onboarding;
            use OnboardingMomentId as Moment;
            assert_eq!(
                welcome.moments.iter().map(|moment| moment.id).collect::<Vec<_>>(),
                [
                    Moment::Cite,
                    Moment::Page,
                    Moment::Style,
                    Moment::Library,
                    Moment::Ready
                ]
            );
            for moment in &welcome.moments {
                let practises = matches!(moment.id, Moment::Cite | Moment::Page);
                assert_eq!(moment.landed.is_some(), practises);
                assert_eq!(moment.instructions.len(), if practises { 3 } else { 0 });
                assert!(moment.instructions.iter().skip(1).all(|step| step.key.is_some()));
            }
            assert_eq!(welcome.opening.shelf.iter().filter(|paper| paper.chosen).count(), 1);
            assert_eq!(welcome.places.len(), 6);
            assert_eq!(welcome.opening.sample_place, OnboardingPlaceId::Word);
            assert!(welcome.places.iter().any(|p| p.id == welcome.opening.sample_place));
            for place in &welcome.places {
                assert_eq!(place.styles[0].output, place.output, "{:?}", place.id);
                assert!(
                    place
                        .styles
                        .iter()
                        .all(|style| crate::outputs::find(style.output).is_some())
                );
                assert_eq!(
                    place.citation == PRACTICE_CITATION,
                    place.finished.is_none(),
                    "{:?}",
                    place.id
                );
            }
            let word = welcome.places.iter().find(|p| p.id == OnboardingPlaceId::Word).unwrap();
            // Only macOS needs permission to control Word. Windows can paste
            // editable fields directly, while Linux uses finished text.
            match platform {
                Platform::MacOS => assert_eq!(word.line, "settings-welcome-writing-word-line"),
                Platform::Windows => assert_eq!(word.line, "settings-word-fields-line"),
                Platform::Linux => assert_eq!(word.line, "settings-welcome-writing-anywhere-line"),
            }
            let writer = welcome
                .places
                .iter()
                .find(|p| p.id == OnboardingPlaceId::LibreOffice)
                .unwrap();
            assert_ne!(word.line, writer.line);
            assert_eq!(word.setup.is_empty(), matches!(platform, Platform::Linux));
            assert_eq!(writer.setup[0].id, RowId::ConnectionLibreOffice);
            let ready: Vec<_> = welcome.ready.iter().map(|row| row.id).collect();
            assert!(ready.contains(&RowId::LoginItem));
            assert_eq!(ready.contains(&RowId::PasteAccess), matches!(platform, Platform::Linux));
            assert_eq!(ready.contains(&RowId::Paste), matches!(platform, Platform::MacOS));
            if let Some(paste) = welcome.ready.iter().find(|row| row.id == RowId::Paste) {
                assert!(matches!(paste.control, Control::Toggle { default: true }));
                assert_eq!(paste.help_line, "welcome-paste-permission");
            }
            assert_eq!(
                declaration.search("Google Docs")[0],
                Hit {
                    page: PageId::Editors,
                    row: RowId::ConnectionGoogleDocs
                }
            );
            // Every step keeps to rows its window can hold: more than this scrolls.
            let practised = welcome.moves.len() + 1;
            let writing = welcome.writing.len() + welcome.writing.iter().map(|place| place.setup.len()).max().unwrap();
            let settings = welcome.recommended.rows.len() + 1;
            assert!(practised <= 6 && writing <= 7 && settings <= 5, "{platform:?}");
            assert!(welcome.moves.iter().all(|tip| tip.keys.is_some()), "{platform:?}");
            let add = welcome
                .moves
                .iter()
                .find(|tip| tip.command == PickerActionId::Toggle)
                .unwrap();
            let key = crate::keys::Binding::parse("Shift+Return")
                .unwrap()
                .label(platform.system());
            assert_eq!(
                add.keys.as_deref(),
                Some(key.as_str()),
                "{platform:?}: Welcome teaches the add key"
            );
        }
    }

    #[test]
    fn welcome_shows_the_practice_paper_as_each_place_cites_it() {
        let samples: Vec<serde_json::Value> = serde_json::from_str(crate::demo::SAMPLES).unwrap();
        assert!(samples.iter().any(|paper| paper["citation-key"] == PRACTICE_KEY));
        let examples: Vec<_> = writing(Platform::HERE).into_iter().map(|place| place.example).collect();
        assert_eq!(
            examples,
            [
                "\\cite{shannon1948}",
                "[@shannon1948]",
                PRACTICE_CITATION,
                PRACTICE_CITATION,
                PRACTICE_CITATION,
                PRACTICE_CITATION
            ]
        );
    }

    #[test]
    fn each_page_opens_on_everyday_settings_and_folds_the_rest() {
        for platform in Platform::ALL {
            for page in platform_pages(platform) {
                let Some(first) = page.groups.first() else { continue };
                assert!(!first.collapsed, "{platform:?} {:?} opens on a closed group", page.id);
                let mut closed = false;
                for group in &page.groups {
                    assert_eq!(
                        group.collapsed,
                        matches!(group.id, "more" | "row-fields"),
                        "{platform:?} {}",
                        group.id
                    );
                    // A closed group is a disclosure: its title is what the person opens.
                    assert!(!group.collapsed || group.title.is_some(), "{platform:?} {}", group.id);
                    if group.id == "more" {
                        assert!(!closed, "{platform:?} {:?} has two More options", page.id);
                        closed = true;
                    } else {
                        assert!(!closed, "{platform:?} {:?}: {} follows More options", page.id, group.id);
                    }
                }
            }
        }
    }

    #[test]
    fn tray_access_and_recovery_follow_the_confirmed_source() {
        use TrayLibraryCommand::*;
        let language = Language::English;
        let on = tray_paste(language, true);
        let off = tray_paste(language, false);
        assert!(on.enabled && on.allow.is_some());
        assert!(!off.enabled && off.allow.is_none());
        assert_ne!(on.label, off.label);
        let commands = |file, fix| {
            tray_library(language, Some("Atlas"), file, None, fix)
                .actions
                .into_iter()
                .map(|item| item.command)
                .collect::<Vec<_>>()
        };
        let path = Some("/invented/atlas.bib");
        assert_eq!(commands(path, None), [Open, Reload, Choose]);
        assert_eq!(commands(path, Some(PickerFix::LocateLibrary)), [Locate]);
        for file in [Some(""), None] {
            assert_eq!(commands(file, Some(PickerFix::LocateLibrary)), [Choose]);
        }
        assert_eq!(commands(path, Some(PickerFix::ChooseLibrary)), [Choose]);
        assert_eq!(commands(path, Some(PickerFix::AllowFileAccess)), [AllowFileAccess]);
        assert_eq!(commands(None, Some(PickerFix::OpenZotero)), [Open]);
        assert_eq!(commands(None, Some(PickerFix::ReloadLibrary)), [Reload]);
    }
}

//! The Settings window every shell draws: panes, groups, rows, help lines and
//! search words. Each shell has one renderer per control kind, so a setting
//! declared here needs no shell code on any system.
use super::{DEFAULTS, paste_default};
use crate::catalogue;
use ibis_core::contract::Language;
use ibis_core::contract::picker::PickerActionId;
use ibis_core::contract::settings::{Appearance, Density, OptionLabel, PickerSize, Preference, SearchIcon, TextSize};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One pane in the sidebar.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsPage")]
pub struct Page {
    pub id: PageId,
    pub title: &'static str,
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
    Library,
    /// Live app connections and a copyable setup snippet for other clients.
    AiApps,
    /// Remembered apps and each app's own paste choice.
    AppDeliveries {
        paste: &'static str,
        copy_only: &'static str,
        forget: &'static str,
        empty: &'static str,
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
    pub id: Action,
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
    AiApps,
    /// One picker command's key; `settings/change` `set-key` saves it.
    PickerKey {
        command: PickerActionId,
    },
    AppDeliveries {},
}

/// When a row can be changed.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(rename = "SettingsCondition")]
pub enum Condition {
    /// A switch preference is on.
    On { key: Preference },
}

/// Every pane Settings can show, in sidebar order. A pane without rows on a
/// system is left out there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsPageId")]
pub enum PageId {
    General,
    Libraries,
    Citations,
    Shortcuts,
    Permissions,
    Ai,
    Updates,
    Appearance,
    Advanced,
}

impl PageId {
    pub const ALL: [Self; 9] = [
        Self::General,
        Self::Libraries,
        Self::Citations,
        Self::Shortcuts,
        Self::Permissions,
        Self::Ai,
        Self::Updates,
        Self::Appearance,
        Self::Advanced,
    ];

    const fn title(self) -> &'static str {
        match self {
            Self::General => "settings-general",
            Self::Libraries => "picker-native-settings-libraries",
            Self::Citations => "settings-citations",
            Self::Shortcuts => "settings-shortcuts",
            Self::Permissions => "settings-permissions",
            Self::Ai => "settings-ai",
            Self::Updates => "settings-updates",
            Self::Appearance => "picker-native-settings-picker",
            Self::Advanced => "settings-advanced-title",
        }
    }

    const fn symbol(self, platform: Platform) -> &'static str {
        match platform {
            Platform::MacOS => match self {
                Self::General => "gearshape",
                Self::Libraries => "books.vertical",
                Self::Citations => "quote.opening",
                Self::Shortcuts => "keyboard",
                Self::Permissions => "hand.raised",
                Self::Ai => "sparkles",
                Self::Updates => "arrow.triangle.2.circlepath",
                Self::Appearance => "circle.lefthalf.filled",
                Self::Advanced => "slider.horizontal.3",
            },
            Platform::Windows => match self {
                Self::General => "Setting",
                Self::Libraries => "Library",
                Self::Citations => "Comment",
                Self::Shortcuts => "Keyboard",
                Self::Permissions => "Permissions",
                Self::Ai => "World",
                Self::Updates => "Sync",
                Self::Appearance => "Font",
                Self::Advanced => "Repair",
            },
            Platform::Linux => match self {
                Self::General => "preferences-system-symbolic",
                Self::Libraries => "folder-documents-symbolic",
                Self::Citations => "accessories-text-editor-symbolic",
                Self::Shortcuts => "input-keyboard-symbolic",
                Self::Permissions => "security-high-symbolic",
                Self::Ai => "network-workgroup-symbolic",
                Self::Updates => "software-update-available-symbolic",
                Self::Appearance => "preferences-desktop-theme-symbolic",
                Self::Advanced => "preferences-other-symbolic",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsRowId")]
pub enum RowId {
    Shortcut,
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
    RowItemType,
    RowCitationKey,
    RowDoi,
    RowTags,
    DoubleClickSends,
    TypedActions,
    PickerSize,
    SearchIcon,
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

impl RowId {
    /// The row that changes `command`'s key, when people may change it.
    pub const fn key(command: PickerActionId) -> Option<Self> {
        use PickerActionId::*;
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
            | WordBibliography | WordRefresh | WordRestyle | KeyboardHelp | LargerPicker => {
                return None;
            }
        })
    }
}

/// What a system must offer for a row to be declared there.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsCapability")]
pub enum Capability {
    Always,
    // Ibis presses the paste key in the app it opened from.
    NativePaste,
    // The native picker can identify the destination app.
    PerAppPaste,
    // The system asks the person to allow that paste, as macOS does.
    PastePermission,
    // Ibis puts back what the clipboard held before a paste.
    ClipboardRestore,
    LoginItem,
    PickerAppearance,
    PickerLayout,
    PreviewPanel,
    ShortcutCard,
    Updates,
    // A shell that opens the settings file and offers Undo after resetting it.
    SettingsFile,
    // The Ibis pane in desktop Word, which the app sets up and serves.
    WordPane,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsNative")]
pub enum Native {
    OpeningShortcut,
    PasteAccess,
    LoginItem,
    // The updater's phase; its action checks now, installs a found update or restarts into a staged one.
    Updates,
    // Whether the updater installs new versions by itself.
    AutomaticUpdates,
    // The Ibis pane in Word, as `ibis word status --json` reports it.
    WordPane,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsAction")]
pub enum Action {
    ShowShortcutCard,
    ChooseLibrary,
    AllowPaste,
    CheckForUpdates,
    InstallUpdate,
    RestartToUpdate,
    // Open the settings file in its editor, named by `settings/file`.
    OpenSettingsFile,
    // Call `reset-all` and show the returned Undo action.
    ResetSettings,
    // Opens the picker, as the shortcut does.
    OpenPicker,
    // Runs `ibis word setup --json`, then starts the pane's server.
    SetUpWord,
    // Runs `ibis word remove --json`.
    RemoveWord,
    TryPractice,
    SetEditorEndpoint,
}

/// The paste permission as the shell finds it: allowed, needed, or not asked because Ibis copies.
const PASTE_ACCESS: &[StatusState] = &[
    StatusState {
        id: "allowed",
        text: "picker-native-settings-paste-ready",
        action: None,
    },
    StatusState {
        id: "needed",
        text: "picker-native-settings-paste-access-needed",
        action: Some(StatusAction {
            id: Action::AllowPaste,
            label: "general-paste-open",
        }),
    },
    StatusState {
        id: "copying",
        text: "picker-native-paste-copy-mode",
        action: None,
    },
];

/// The Ibis pane in Word, from `ibis word status --json`: `ready` when setup
/// is complete, `no-word` without desktop Word, and `needed` otherwise.
const WORD_PANE: &[StatusState] = &[
    StatusState {
        id: "ready",
        text: "settings-word-ready",
        action: Some(StatusAction {
            id: Action::RemoveWord,
            label: "settings-word-remove",
        }),
    },
    StatusState {
        id: "needed",
        text: "settings-word-needed",
        action: Some(StatusAction {
            id: Action::SetUpWord,
            label: "settings-word-set-up",
        }),
    },
    StatusState {
        id: "working",
        text: "settings-word-working",
        action: None,
    },
    StatusState {
        id: "removing",
        text: "settings-word-removing",
        action: None,
    },
    StatusState {
        id: "no-word",
        text: "settings-word-missing",
        action: None,
    },
];

const CHECK_NOW: StatusAction = StatusAction {
    id: Action::CheckForUpdates,
    label: "settings-updates-check-now",
};

/// The updater as the shell finds it.
const UPDATES: &[StatusState] = &[
    StatusState {
        id: "never",
        text: "settings-updates-never",
        action: Some(CHECK_NOW),
    },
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
            id: Action::InstallUpdate,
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
            id: Action::RestartToUpdate,
            label: "settings-updates-restart",
        }),
    },
];

/// A preference's label in the catalogue.
pub const fn label_id(preference: Preference) -> &'static str {
    row(preference).label
}

pub(super) const fn help_line_id(preference: Preference) -> &'static str {
    row(preference).help_line
}

/// Every preference in the declaration has exactly one row definition.
const fn row(preference: Preference) -> Row {
    let (id, label, help_line, help, search_words, control, enabled_when, capability) = match preference {
        Preference::Appearance => (
            RowId::Appearance,
            "look-appearance",
            "look-appearance-description",
            "look-appearance-description",
            &["settings-appearance-words"] as &[_],
            Control::Choice {
                options: Appearance::OPTIONS,
                default: Appearance::DEFAULT.id(),
                style: ChoiceStyle::Segmented,
            },
            None,
            Capability::PickerAppearance,
        ),
        Preference::Density => (
            RowId::Density,
            "picker-native-density",
            "general-rows-description",
            "general-rows-description",
            &["settings-density-words"] as &[_],
            Control::Choice {
                options: Density::OPTIONS,
                default: Density::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::Always,
        ),
        Preference::TextSize => (
            RowId::TextSize,
            "look-text-size",
            "look-text-size-line",
            "look-text-size-description",
            &["shortcuts-action-text-size", "settings-text-size-words"] as &[_],
            Control::Choice {
                options: TextSize::OPTIONS,
                default: TextSize::DEFAULT.id(),
                style: ChoiceStyle::Segmented,
            },
            None,
            Capability::PickerAppearance,
        ),
        Preference::RowAuthors => (
            RowId::RowAuthors,
            "settings-row-authors",
            "settings-row-authors-line",
            "settings-row-authors-line",
            &["settings-row-details-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_authors,
            },
            None,
            Capability::Always,
        ),
        Preference::RowYear => (
            RowId::RowYear,
            "settings-row-year",
            "settings-row-year-line",
            "settings-row-year-line",
            &["settings-row-details-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_year,
            },
            None,
            Capability::Always,
        ),
        Preference::PreviewPanel => (
            RowId::PreviewPanel,
            "settings-preview-panel",
            "settings-preview-panel-line",
            "settings-preview-panel-line",
            &["settings-preview-panel-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.preview_panel,
            },
            None,
            Capability::PreviewPanel,
        ),
        Preference::RowVenue => (
            RowId::RowVenue,
            "settings-row-venue",
            "settings-row-venue-line",
            "settings-row-venue-line",
            &["settings-row-details-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_venue,
            },
            None,
            Capability::Always,
        ),
        Preference::RowItemType => (
            RowId::RowItemType,
            "settings-row-item-type",
            "settings-row-item-type-line",
            "settings-row-item-type-line",
            &["settings-item-type-words"] as &[_],
            Control::Toggle { default: false },
            None,
            Capability::Always,
        ),
        Preference::RowCitationKey => (
            RowId::RowCitationKey,
            "settings-row-citation-key",
            "settings-row-citation-key-line",
            "settings-row-citation-key-line",
            &["settings-citation-key-words"] as &[_],
            Control::Toggle { default: false },
            None,
            Capability::Always,
        ),
        Preference::RowDoi => (
            RowId::RowDoi,
            "settings-row-doi",
            "settings-row-doi-line",
            "settings-row-doi-line",
            &["settings-doi-words"] as &[_],
            Control::Toggle { default: false },
            None,
            Capability::Always,
        ),
        Preference::RowTags => (
            RowId::RowTags,
            "settings-row-tags",
            "settings-row-tags-line",
            "settings-row-tags-line",
            &["settings-tags-words"] as &[_],
            Control::Toggle { default: false },
            None,
            Capability::Always,
        ),
        Preference::DoubleClickSends => (
            RowId::DoubleClickSends,
            "settings-double-click-sends",
            "settings-double-click-sends-line",
            "settings-double-click-sends-line",
            &["settings-double-click-words"] as &[_],
            Control::Toggle { default: true },
            None,
            Capability::PickerLayout,
        ),
        Preference::TypedActions => (
            RowId::TypedActions,
            "settings-typed-actions",
            "settings-typed-actions-line",
            "settings-typed-actions-line",
            &["settings-typed-actions-words"] as &[_],
            Control::Toggle { default: true },
            None,
            Capability::Always,
        ),
        Preference::PickerSize => (
            RowId::PickerSize,
            "settings-picker-size",
            "settings-picker-size-line",
            "settings-picker-size-line",
            &["settings-picker-size-words"] as &[_],
            Control::Choice {
                options: PickerSize::OPTIONS,
                default: PickerSize::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::PickerLayout,
        ),
        Preference::SearchIcon => (
            RowId::SearchIcon,
            "settings-picker-search-icon",
            "settings-picker-search-icon-line",
            "settings-picker-search-icon-line",
            &["settings-search-icon-words"] as &[_],
            Control::Choice {
                options: SearchIcon::OPTIONS,
                default: SearchIcon::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::PickerLayout,
        ),
        Preference::OnlineActions => (
            RowId::OnlineActions,
            "settings-online-actions",
            "settings-online-actions-help",
            "settings-online-actions-help",
            &["settings-online-actions-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.online_actions,
            },
            None,
            Capability::Always,
        ),
        Preference::SmallSurprises => (
            RowId::SmallSurprises,
            "general-small-surprises-label",
            "general-small-surprises-description",
            "general-small-surprises-description",
            &["settings-surprises-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.small_surprises,
            },
            None,
            Capability::Always,
        ),
        Preference::Paste => (
            RowId::Paste,
            "general-paste-label",
            "general-paste-description",
            "general-paste-description",
            &["settings-paste-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.paste,
            },
            None,
            Capability::NativePaste,
        ),
        Preference::GiveBackClipboard => (
            RowId::GiveBackClipboard,
            "picker-native-settings-give-back",
            "picker-native-settings-give-back-line",
            "picker-native-settings-give-back-description",
            &["picker-native-settings-give-back-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.give_back_clipboard,
            },
            // Ibis puts the clipboard back only after it pastes.
            Some(Condition::On { key: Preference::Paste }),
            Capability::ClipboardRestore,
        ),
        Preference::WordFields => (
            RowId::WordFields,
            "settings-word-fields",
            "settings-word-fields-line",
            "settings-word-fields-line",
            &["settings-word-fields-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.word_fields,
            },
            None,
            Capability::WordPane,
        ),
    };
    Row {
        id,
        label,
        help_line,
        help,
        search_words,
        control,
        binding: Binding::Preference { key: preference },
        enabled_when,
        capability,
    }
}

/// A row bound to a fact the shell owns.
struct Fact {
    id: RowId,
    label: &'static str,
    help_line: &'static str,
    help: &'static str,
    search_words: &'static [&'static str],
    control: Control,
    key: Native,
    capability: Capability,
}

impl From<Fact> for Row {
    fn from(fact: Fact) -> Self {
        Self {
            id: fact.id,
            label: fact.label,
            help_line: fact.help_line,
            help: fact.help,
            search_words: fact.search_words,
            control: fact.control,
            binding: Binding::Native { key: fact.key },
            enabled_when: None,
            capability: fact.capability,
        }
    }
}

const fn group(id: &'static str, title: Option<&'static str>, rows: Vec<Row>) -> Group {
    Group {
        id,
        title,
        footer: None,
        rows,
    }
}

/// The libraries Ibis searches, each with its status and fix.
fn library_row() -> Row {
    Row {
        id: RowId::Library,
        label: "picker-library-region",
        help_line: "picker-native-settings-library-description",
        help: "picker-native-settings-library-description",
        search_words: &[
            "picker-find-source-unnamed",
            "picker-native-settings-replace-library",
            "palette-words-choose-source",
        ],
        control: Control::Library,
        binding: Binding::Action {
            key: Action::ChooseLibrary,
        },
        enabled_when: None,
        capability: Capability::Always,
    }
}

/// The opening shortcut. Linux's desktop portal owns it; the Mac and Windows record it.
pub(super) fn shortcut_help_line_id() -> &'static str {
    shortcut_row(Platform::HERE).help_line
}

pub(super) fn library_help_line_id() -> &'static str {
    library_row().help_line
}

pub(super) fn picker_key_help_lines() -> impl Iterator<Item = (PickerActionId, &'static str)> {
    groups(PageId::Shortcuts, Platform::HERE)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter_map(|row| match row.binding {
            Binding::PickerKey { command } => Some((command, row.help_line)),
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
    Fact {
        id: RowId::Shortcut,
        label: "picker-native-open",
        help_line,
        help,
        search_words: &["settings-shortcut-words", "shortcuts-use-default"],
        control: Control::Shortcut {
            recordable,
            unavailable: (!recordable).then_some("shortcuts-refusal-unavailable"),
        },
        key: Native::OpeningShortcut,
        capability: Capability::Always,
    }
    .into()
}

/// Whether the system lets Ibis paste, with the way to allow it.
fn paste_access_row(platform: Platform) -> Row {
    Fact {
        id: RowId::PasteAccess,
        label: "picker-native-settings-paste-access",
        help_line: "settings-paste-access-line",
        help: if matches!(platform, Platform::Linux) {
            "settings-paste-access-line"
        } else {
            "general-paste-guide-why"
        },
        search_words: &["settings-paste-words", "settings-permission-words"],
        control: Control::Status { states: PASTE_ACCESS },
        key: Native::PasteAccess,
        capability: Capability::PastePermission,
    }
    .into()
}

/// The rows of one pane on `platform`, before rows it cannot offer are left out.
fn groups(page: PageId, platform: Platform) -> Vec<Group> {
    match page {
        PageId::General => vec![
            group(
                "delivery",
                Some("general-paste-title"),
                [paste_row(platform), row(Preference::GiveBackClipboard)]
                    .into_iter()
                    .chain(matches!(platform, Platform::Linux).then(|| paste_access_row(platform)))
                    .chain(std::iter::once(Row {
                        id: RowId::AppDeliveries,
                        label: "settings-app-delivery",
                        help_line: "settings-app-delivery-line",
                        help: "settings-app-delivery-help",
                        search_words: &["settings-paste-words"],
                        control: Control::AppDeliveries {
                            paste: "picker-native-paste",
                            copy_only: "settings-app-delivery-copy-only",
                            forget: "settings-app-delivery-forget",
                            empty: "settings-app-delivery-empty",
                        },
                        binding: Binding::AppDeliveries {},
                        enabled_when: None,
                        capability: Capability::PerAppPaste,
                    }))
                    .collect(),
            ),
            group(
                "startup",
                Some("settings-startup"),
                vec![
                    Fact {
                        id: RowId::LoginItem,
                        label: "general-login-label",
                        help_line: "general-login-description",
                        help: "general-login-description",
                        search_words: &["settings-startup-words"],
                        control: Control::Toggle { default: false },
                        key: Native::LoginItem,
                        capability: Capability::LoginItem,
                    }
                    .into(),
                ],
            ),
            group(
                "editor",
                None,
                vec![Row {
                    id: RowId::EditorEndpoint,
                    label: "citations-editor",
                    help_line: "citations-editor-line",
                    help: "citations-editor-description",
                    search_words: &["citations-editor-words"],
                    control: Control::EditorEndpoint,
                    binding: Binding::Action {
                        key: Action::SetEditorEndpoint,
                    },
                    enabled_when: None,
                    capability: Capability::Always,
                }],
            ),
        ],
        PageId::Libraries => vec![group("source", None, vec![library_row()])],
        PageId::Shortcuts => {
            // Every system records a picker command's key: the picker owns those.
            let commands = crate::keys::COMMANDS.into_iter().filter_map(|command| {
                Some(Row {
                    id: RowId::key(command)?,
                    label: crate::keys::label_id(command),
                    help_line: "settings-key-line",
                    help: "settings-key-help",
                    search_words: &["settings-key-words"],
                    control: Control::Shortcut {
                        recordable: true,
                        unavailable: None,
                    },
                    binding: Binding::PickerKey { command },
                    enabled_when: None,
                    capability: Capability::Always,
                })
            });
            vec![
                group("opening", None, vec![shortcut_row(platform)]),
                group("picker-keys", Some("settings-picker-keys"), commands.collect()),
            ]
        }
        PageId::Permissions => vec![
            group(
                "paste",
                None,
                (!matches!(platform, Platform::Linux))
                    .then(|| paste_access_row(platform))
                    .into_iter()
                    .collect(),
            ),
            group("online", None, vec![row(Preference::OnlineActions)]),
        ],
        PageId::Updates => vec![group(
            "updates",
            None,
            vec![
                Fact {
                    id: RowId::Updates,
                    label: "settings-updates-check",
                    help_line: "settings-updates-check-description",
                    help: "settings-updates-check-description",
                    search_words: &["settings-updates-words"],
                    control: Control::Status { states: UPDATES },
                    key: Native::Updates,
                    capability: Capability::Updates,
                }
                .into(),
                Fact {
                    id: RowId::AutomaticUpdates,
                    label: "settings-updates-automatic",
                    help_line: "settings-updates-automatic-line",
                    help: "settings-updates-automatic-description",
                    search_words: &["settings-updates-words"],
                    control: Control::Toggle { default: true },
                    key: Native::AutomaticUpdates,
                    capability: Capability::Updates,
                }
                .into(),
            ],
        )],
        PageId::Appearance => vec![group(
            "picker",
            None,
            vec![
                row(Preference::Appearance),
                row(Preference::Density),
                row(Preference::TextSize),
                row(Preference::RowAuthors),
                row(Preference::RowYear),
                row(Preference::RowVenue),
                Row {
                    control: Control::Toggle {
                        default: matches!(platform, Platform::MacOS),
                    },
                    ..row(Preference::RowItemType)
                },
                row(Preference::RowCitationKey),
                row(Preference::RowDoi),
                row(Preference::RowTags),
                row(Preference::DoubleClickSends),
                row(Preference::TypedActions),
                row(Preference::PickerSize),
                row(Preference::SearchIcon),
                row(Preference::PreviewPanel),
                row(Preference::SmallSurprises),
            ],
        )],
        PageId::Advanced => vec![group(
            "file",
            None,
            vec![
                Row {
                    id: RowId::SettingsFile,
                    label: "settings-file",
                    help_line: "settings-file-line",
                    help: "settings-file-line",
                    search_words: &["settings-file-words"],
                    control: Control::Action {
                        button: "settings-file-open",
                    },
                    binding: Binding::Action {
                        key: Action::OpenSettingsFile,
                    },
                    enabled_when: None,
                    capability: Capability::SettingsFile,
                },
                Row {
                    id: RowId::ResetSettings,
                    label: "settings-reset-all",
                    help_line: "settings-reset-all-line",
                    help: "settings-reset-all-line",
                    search_words: &["settings-reset-all-words"],
                    control: Control::Action {
                        button: "settings-reset-all-button",
                    },
                    binding: Binding::Action {
                        key: Action::ResetSettings,
                    },
                    enabled_when: None,
                    capability: Capability::SettingsFile,
                },
            ],
        )],
        PageId::Ai => vec![
            group(
                "ai-apps",
                None,
                vec![Row {
                    id: RowId::AiApps,
                    label: "ai-apps-group",
                    help_line: "ai-apps-description",
                    help: "ai-apps-description",
                    search_words: &["ai-apps-words"],
                    control: Control::AiApps,
                    binding: Binding::AiApps,
                    enabled_when: None,
                    capability: Capability::Always,
                }],
            ),
            group(
                "word",
                Some("settings-word-title"),
                vec![row(Preference::WordFields), word_pane_row()],
            ),
        ],
        PageId::Citations => Vec::new(),
    }
}

/// The Ibis pane in Word, in Settings and on Welcome's last step.
fn word_pane_row() -> Row {
    Fact {
        id: RowId::WordPane,
        label: "settings-word",
        help_line: "settings-word-line",
        help: "settings-word-help",
        search_words: &["settings-word-words"],
        control: Control::Status { states: WORD_PANE },
        key: Native::WordPane,
        capability: Capability::WordPane,
    }
    .into()
}

fn paste_row(platform: Platform) -> Row {
    let mut paste = row(Preference::Paste);
    paste.control = Control::Toggle {
        default: paste_default(matches!(platform, Platform::Linux)),
    };
    paste
}

/// The Welcome window every shell shows on first run, when no library is saved
/// yet, and from its Help menu. Each step draws its rows with the same renderers
/// as Settings, so a row's status and fix come from the engine there too.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "Onboarding")]
pub struct Onboarding {
    pub title: &'static str,
    /// `{IBIS_VALUE}` is the step's number and `{IBIS_COUNT}` how many there are.
    pub progress: &'static str,
    pub back: &'static str,
    pub next: &'static str,
    pub done: &'static str,
    pub steps: Vec<Step>,
}

/// One step of the Welcome window: a title, one or two sentences, and the rows
/// that set it up. A step whose rows a system cannot offer keeps its words.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "OnboardingStep")]
pub struct Step {
    pub id: StepId,
    pub title: &'static str,
    pub line: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "OnboardingStepId")]
pub enum StepId {
    Library,
    Paste,
    Shortcut,
    Try,
}

/// The steps in order, before rows a system cannot offer are left out.
fn onboarding(platform: Platform) -> Onboarding {
    let step = |id, title, line, rows| Step { id, title, line, rows };
    Onboarding {
        title: "onboarding-title",
        progress: "onboarding-progress",
        back: "onboarding-back",
        next: "onboarding-next",
        done: "onboarding-done",
        steps: vec![
            step(
                StepId::Library,
                "setup-sources-title",
                "setup-sources-line",
                vec![library_row()],
            ),
            step(
                StepId::Paste,
                "onboarding-paste-title",
                "onboarding-paste-line",
                vec![paste_row(platform), paste_access_row(platform)],
            ),
            step(
                StepId::Shortcut,
                "onboarding-shortcut-title",
                "onboarding-shortcut-line",
                vec![shortcut_row(platform)],
            ),
            step(
                StepId::Try,
                "onboarding-try-title",
                "onboarding-try-line",
                vec![
                    Row {
                        id: RowId::ShowShortcutCard,
                        label: "onboarding-show-keys-label",
                        help_line: "onboarding-show-keys-line",
                        help: "onboarding-show-keys-line",
                        search_words: &[],
                        control: Control::Action {
                            button: "onboarding-show-keys",
                        },
                        binding: Binding::Action {
                            key: Action::ShowShortcutCard,
                        },
                        enabled_when: None,
                        capability: Capability::ShortcutCard,
                    },
                    Row {
                        id: RowId::OpenPicker,
                        label: "onboarding-try-label",
                        help_line: "onboarding-try-help",
                        help: "onboarding-try-help",
                        search_words: &[],
                        control: Control::Action {
                            button: "picker-native-open",
                        },
                        binding: Binding::Action {
                            key: Action::OpenPicker,
                        },
                        enabled_when: None,
                        capability: Capability::Always,
                    },
                ]
                .into_iter()
                .chain(matches!(platform, Platform::MacOS).then_some(Row {
                    id: RowId::TryPractice,
                    label: "onboarding-practice-label",
                    help_line: "onboarding-practice-help",
                    help: "onboarding-practice-help",
                    search_words: &[],
                    control: Control::Action {
                        button: "onboarding-practice-button",
                    },
                    binding: Binding::Action {
                        key: Action::TryPractice,
                    },
                    enabled_when: None,
                    capability: Capability::Always,
                }))
                .chain([word_pane_row()])
                .collect(),
            ),
        ],
    }
}

/// Settings and the Welcome window share row types, so one schema carries both.
pub fn schema() -> schemars::Schema {
    let mut generator = schemars::SchemaGenerator::default();
    generator.subschema_for::<Onboarding>();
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

    pub const fn id(self) -> &'static str {
        match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    fn supports(self, capability: Capability) -> bool {
        match capability {
            Capability::PickerLayout => matches!(self, Self::MacOS),
            Capability::Always => true,
            Capability::NativePaste | Capability::LoginItem => true,
            Capability::PerAppPaste => matches!(self, Self::MacOS | Self::Windows),
            Capability::PastePermission => matches!(self, Self::MacOS | Self::Linux),
            Capability::PickerAppearance => matches!(self, Self::MacOS | Self::Windows | Self::Linux),
            // GNOME lets only the focused app set the clipboard, so a hidden picker cannot put it back.
            Capability::ClipboardRestore | Capability::Updates => matches!(self, Self::MacOS),
            Capability::SettingsFile => true,
            Capability::WordPane => matches!(self, Self::MacOS | Self::Windows),
            Capability::PreviewPanel => matches!(self, Self::MacOS | Self::Windows),
            Capability::ShortcutCard => matches!(self, Self::MacOS),
        }
    }

    /// A word as this system shows it; `{IBIS_VALUE}` marks a value the shell fills in.
    fn text(self, language: Language, id: &'static str) -> Result<String, DeclarationError> {
        catalogue::text_in(
            language,
            id,
            None,
            &[("platform", self.id()), ("value", VALUE), ("count", COUNT)],
        )
        .ok_or(DeclarationError::MissingWord(id))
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
            Self::AiApps => vec![
                "ai-apps-checking",
                "ai-apps-empty",
                "ai-apps-refresh",
                "ai-apps-copy",
                "ai-apps-manual-setup",
                "ai-apps-setup-description",
                "ai-apps-setup-unavailable",
                "ai-apps-read-failed",
                "ai-apps-change-failed",
                "ai-apps-copied",
                "ai-apps-copy-failed",
            ],
            Self::Shortcut { unavailable, .. } => unavailable.iter().copied().collect(),
            Self::Text { placeholder } => placeholder.iter().copied().collect(),
            Self::Action { button } => vec![button],
            Self::EditorEndpoint => vec![
                "citations-editor-address",
                "citations-editor-address-description",
                "citations-editor-copy",
                "citations-editor-copied",
            ],
            Self::AppDeliveries {
                paste,
                copy_only,
                forget,
                empty,
            } => vec![paste, copy_only, forget, empty],
            Self::Toggle { .. } | Self::Library => Vec::new(),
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
                    let rank = if label == query {
                        0
                    } else if label.starts_with(&query) {
                        1
                    } else if words.iter().all(|word| label.contains(word)) {
                        2
                    } else {
                        let all = rest.iter().fold(label, |all, id| all + " " + &fold(text(id)));
                        if !words.iter().all(|word| all.contains(word)) {
                            continue;
                        }
                        3
                    };
                    let rank = if matches!(row.binding, Binding::PickerKey { .. }) {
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
        hits.into_iter().map(|(_, hit)| hit).collect()
    }
}

/// The panes a system shows: the rows it can offer, in groups and panes that are not empty.
fn platform_pages(platform: Platform) -> Vec<Page> {
    PageId::ALL
        .into_iter()
        .filter_map(|id| {
            let groups: Vec<_> = groups(id, platform)
                .into_iter()
                .filter_map(|mut group| {
                    group.rows.retain(|row| platform.supports(row.capability));
                    (!group.rows.is_empty()).then_some(group)
                })
                .collect();
            (!groups.is_empty()).then(|| Page {
                id,
                title: id.title(),
                symbol: id.symbol(platform),
                groups,
            })
        })
        .collect()
}

/// The Settings and Welcome windows for one system, with every word they show in `language`.
pub fn compile(platform: Platform, language: Language) -> Result<Declaration, DeclarationError> {
    let pages = platform_pages(platform);
    let mut onboarding = onboarding(platform);
    for step in &mut onboarding.steps {
        step.rows.retain(|row| platform.supports(row.capability));
    }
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
        add(page.title)?;
        for group in &page.groups {
            for id in group.title.into_iter().chain(group.footer) {
                add(id)?;
            }
            for row in &group.rows {
                row_words(row).into_iter().try_for_each(&mut add)?;
            }
        }
    }
    let Onboarding {
        title,
        progress,
        back,
        next,
        done,
        ref steps,
    } = onboarding;
    for id in [title, progress, back, next, done] {
        add(id)?;
    }
    add("onboarding-try-shortcut")?;
    add("settings-open-failed")?;
    for step in steps {
        add(step.title)?;
        add(step.line)?;
        for row in &step.rows {
            row_words(row).into_iter().try_for_each(&mut add)?;
        }
    }
    Ok(Declaration {
        pages,
        onboarding,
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

    #[test]
    fn paste_rows_follow_what_each_system_can_do() {
        let paste = [
            Capability::NativePaste,
            Capability::PastePermission,
            Capability::ClipboardRestore,
        ];
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let paste_rows: Vec<_> = rows(&declaration)
                .filter_map(|row| paste.contains(&row.capability).then_some(row.id))
                .collect();
            match platform {
                Platform::MacOS => {
                    assert_eq!(paste_rows, [RowId::Paste, RowId::GiveBackClipboard, RowId::PasteAccess]);
                    assert!(declaration.words["general-paste-description"].contains("⌘V"));
                }
                // Windows pastes without a permission to ask for, and does
                // not yet put the clipboard back.
                Platform::Windows => {
                    assert_eq!(paste_rows, [RowId::Paste]);
                    assert!(declaration.words["general-paste-description"].contains("Ctrl+V"));
                    assert!(!declaration.words.contains_key("picker-native-settings-paste-access"));
                }
                Platform::Linux => {
                    assert_eq!(paste_rows, [RowId::Paste, RowId::PasteAccess]);
                    assert!(declaration.words["general-paste-description"].contains("Ctrl+V"));
                }
            }
        }
    }

    /// The kinds the Windows and Linux Settings windows draw today. A row of
    /// another kind on those systems fails here until the shell draws the kind.
    #[test]
    fn windows_and_linux_draw_every_declared_kind() {
        for platform in [Platform::Windows, Platform::Linux] {
            for row in rows(&compile(platform, Language::English).unwrap()) {
                let preference = matches!(row.binding, Binding::Preference { .. });
                let drawn = match &row.control {
                    Control::Shortcut { .. } | Control::Library | Control::AiApps => true,
                    Control::AppDeliveries { .. } => matches!(platform, Platform::Windows),
                    Control::Toggle { .. } => {
                        preference || matches!(row.binding, Binding::Native { key: Native::LoginItem })
                    }
                    Control::Choice { .. } => preference,
                    Control::Action { .. } => matches!(
                        row.binding,
                        Binding::Action {
                            key: Action::OpenSettingsFile | Action::ResetSettings
                        }
                    ),
                    Control::Status { .. } => matches!(
                        row.binding,
                        Binding::Native {
                            key: Native::PasteAccess | Native::WordPane
                        }
                    ),
                    Control::Text { .. } => false,
                    Control::EditorEndpoint => matches!(
                        row.binding,
                        Binding::Action {
                            key: Action::SetEditorEndpoint
                        }
                    ),
                };
                assert!(drawn, "{platform:?} cannot draw {:?}", row.id);
                // Neither window dims a row by another switch yet.
                assert!(row.enabled_when.is_none(), "{platform:?} cannot dim {:?}", row.id);
            }
        }
    }

    #[test]
    fn only_systems_that_cannot_record_the_shortcut_say_why_it_is_refused() {
        let shortcut = |platform| {
            let declaration = compile(platform, Language::English).unwrap();
            let row = rows(&declaration).find(|row| row.id == RowId::Shortcut).unwrap();
            assert!(!row.search_words.contains(&"shortcuts-refusal-unavailable"));
            let Control::Shortcut {
                recordable,
                unavailable,
            } = row.control
            else {
                panic!("the shortcut row records the shortcut");
            };
            (recordable, unavailable.map(|id| declaration.words[id].clone()))
        };
        assert_eq!(shortcut(Platform::MacOS), (true, None));
        assert_eq!(shortcut(Platform::Windows), (true, None));
        let (recordable, linux) = shortcut(Platform::Linux);
        assert!(!recordable && linux.unwrap().contains("application launcher"));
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
        for (platform, label) in [
            (Platform::MacOS, "Open at login"),
            (Platform::Windows, "Start Ibis when you sign in"),
            (Platform::Linux, "Start on login"),
        ] {
            assert_eq!(platform.text(Language::English, "general-login-label").unwrap(), label);
        }
    }

    #[test]
    fn each_preference_has_exactly_one_row() {
        let schema = schemars::schema_for!(Preference);
        let mut expected: Vec<_> = schema.as_object().unwrap()["enum"].as_array().unwrap().clone();
        let mut declared: Vec<_> = PageId::ALL
            .into_iter()
            .flat_map(|page| groups(page, Platform::MacOS))
            .flat_map(|group| group.rows)
            .filter_map(|row| match row.binding {
                Binding::Preference { key } => Some(serde_json::to_value(key).unwrap()),
                Binding::Native { .. }
                | Binding::Action { .. }
                | Binding::PickerKey { .. }
                | Binding::AiApps
                | Binding::AppDeliveries {} => None,
            })
            .collect();
        expected.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        declared.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        assert_eq!(declared, expected);
    }

    #[test]
    fn every_pane_has_a_title_and_symbol_on_every_system() {
        for platform in Platform::ALL {
            for page in PageId::ALL {
                assert!(platform.text(Language::English, page.title()).is_ok(), "{page:?}");
                assert!(!page.symbol(platform).is_empty());
            }
        }
    }

    #[test]
    fn each_row_has_one_help_sentence_a_tooltip_and_search_words() {
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            for row in rows(&declaration) {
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
                assert!(!row.search_words.is_empty(), "{:?} needs search words", row.id);
            }
        }
    }

    #[test]
    fn every_system_finds_the_same_rows_for_a_search() {
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let first = |query: &str| declaration.search(query).first().map(|hit| hit.row);
            assert_eq!(first("Reload Library"), Some(RowId::KeyReload), "{platform:?}");
            // Words beyond the label count, in any case and without accents.
            assert_eq!(first("COMPÁCT"), Some(RowId::Density), "{platform:?}");
            assert!(declaration.search("  ").is_empty());
            assert!(declaration.search("zzzz").is_empty());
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
    }

    #[test]
    fn panes_without_rows_are_left_out_and_updates_are_a_mac_pane() {
        let panes = |platform| -> Vec<PageId> {
            compile(platform, Language::English)
                .unwrap()
                .pages
                .iter()
                .map(|page| page.id)
                .collect()
        };
        assert_eq!(
            panes(Platform::MacOS),
            [
                PageId::General,
                PageId::Libraries,
                PageId::Shortcuts,
                PageId::Permissions,
                PageId::Ai,
                PageId::Updates,
                PageId::Appearance,
                PageId::Advanced
            ]
        );
        assert_eq!(
            panes(Platform::Windows),
            [
                PageId::General,
                PageId::Libraries,
                PageId::Shortcuts,
                PageId::Permissions,
                PageId::Ai,
                PageId::Appearance,
                PageId::Advanced
            ]
        );
        assert_eq!(
            panes(Platform::Linux),
            [
                PageId::General,
                PageId::Libraries,
                PageId::Shortcuts,
                PageId::Permissions,
                PageId::Ai,
                PageId::Appearance,
                PageId::Advanced
            ]
        );
        let mac = compile(Platform::MacOS, Language::English).unwrap();
        assert_eq!(mac.words["settings-updates-checked"], "Last checked {IBIS_VALUE}");

        let windows = compile(Platform::Windows, Language::English).unwrap();
        let general: Vec<_> = windows.pages[0].groups.iter().flat_map(|group| &group.rows).collect();
        assert_eq!(
            general.iter().map(|row| row.id).collect::<Vec<_>>(),
            [
                RowId::Paste,
                RowId::AppDeliveries,
                RowId::LoginItem,
                RowId::EditorEndpoint
            ]
        );
        assert!(matches!(general[2].control, Control::Toggle { default: false }));
    }

    #[test]
    fn every_system_welcomes_with_the_same_four_steps() {
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let steps = &declaration.onboarding.steps;
            let ids: Vec<_> = steps.iter().map(|step| step.id).collect();
            assert_eq!(ids, [StepId::Library, StepId::Paste, StepId::Shortcut, StepId::Try]);
            let rows = |id| -> Vec<RowId> {
                let step = steps.iter().find(|step| step.id == id).unwrap();
                step.rows.iter().map(|row| row.id).collect()
            };
            assert_eq!(rows(StepId::Library), [RowId::Library]);
            assert_eq!(rows(StepId::Shortcut), [RowId::Shortcut]);
            let try_rows: &[_] = match platform {
                Platform::MacOS => &[
                    RowId::ShowShortcutCard,
                    RowId::OpenPicker,
                    RowId::TryPractice,
                    RowId::WordPane,
                ],
                Platform::Windows => &[RowId::OpenPicker, RowId::WordPane],
                // Linux has no desktop Word.
                Platform::Linux => &[RowId::OpenPicker],
            };
            assert_eq!(rows(StepId::Try), try_rows);
            let paste = &declaration.words["onboarding-paste-line"];
            match platform {
                Platform::MacOS => {
                    assert_eq!(rows(StepId::Paste), [RowId::Paste, RowId::PasteAccess]);
                    assert!(paste.contains("⌘V"));
                }
                // Windows names the key Enter; Alt+Enter copies.
                Platform::Windows => {
                    assert_eq!(rows(StepId::Paste), [RowId::Paste]);
                    assert!(paste.contains("Alt+Enter") && paste.contains("pastes"));
                }
                // Linux has no desktop Word.
                Platform::Linux => {
                    assert_eq!(rows(StepId::Paste), [RowId::Paste, RowId::PasteAccess]);
                    assert!(paste.contains("Ctrl+V") && paste.contains("copies"));
                }
            }
            assert_eq!(
                declaration.words["onboarding-progress"],
                "Step {IBIS_VALUE} of {IBIS_COUNT}"
            );
        }
    }
}

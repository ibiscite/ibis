//! The Settings window every shell draws: panes, groups, rows, help lines and
//! search words. Each shell has one renderer per control kind, so a setting
//! declared here needs no shell code on any system.
use super::{DEFAULTS, paste_default};
use crate::catalogue;
use ibis_core::contract::Language;
use ibis_core::contract::picker::PickerActionId;
use ibis_core::contract::settings::{
    Accent, Appearance, BibliographyFormat, Density, InterfaceLanguage, OpeningPlacement, OptionLabel, PickerSize,
    Preference, SearchIcon, SettingsDetailTarget as Detail, TextSize, WritingPlace,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap};

/// One pane in the sidebar.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsPage")]
pub struct Page {
    pub id: PageId,
    pub title: &'static str,
    pub parent: Option<PageId>,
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
    RowId::OnlinePermission,
    RowId::EditorPermission,
    RowId::BackupFolder,
];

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
    /// Render the engine's current detail here, or put it behind a button.
    Detail {
        button: Option<&'static str>,
        target: Detail,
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
    /// A colour swatch per option, as system accent pickers show: the system's
    /// own accent, then Ibis's scarlet.
    Swatches,
    /// A small picture per option of what it gives: the window light, dark, or
    /// half of each for following the system; or result rows at each density.
    Thumbnails,
    /// "Aa" per option, at the size of text it gives.
    Samples,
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
    OpenLink {
        url: &'static str,
    },
    AiApps,
    /// One picker command's key; `settings/change` `set-key` saves it.
    PickerKey {
        command: PickerActionId,
    },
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
    // Obsidian's vaults, each with the Ibis plugin in or out. The Mac draws its own under Citing.
    ObsidianVaults,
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
    AiPermission,
    OnlinePermission,
    EditorPermission,
    LoginItem,
    // The updater's phase; its action checks now, installs a found update or restarts into a staged one.
    Updates,
    // Whether the updater installs new versions by itself.
    AutomaticUpdates,
    // Which release channel the updater follows: stable or nightly.
    UpdateChannel,
    // The Ibis pane in Word, as `ibis word status --json` reports it.
    WordPane,
    // The Ibis plugin in each Obsidian vault, as `ibis obsidian status --json` lists them.
    ObsidianVaults,
    // The Ibis add-on in LibreOffice, as `ibis --json libreoffice status` reports its `state`.
    LibreOffice,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "SettingsAction")]
pub enum Action {
    ChooseLibrary,
    ReloadLibrary,
    ChooseZoteroProfile,
    ChooseDefaultFormat,
    ChooseDefaultKeyFormat,
    EditAppFormats,
    ChooseCitationLocale,
    OpenIntegrations,
    OpenPage,
    ShowScreenAccess,
    // Opens Language & Region in System Settings, where the Mac sets Ibis's language.
    OpenLanguageSettings,
    PauseAi,
    ClearHistory,
    ClearSearchHistory,
    InstallCli,
    ManagePinnedStyles,
    ManageCustomStyles,
    ManageProjects,
    OpenOnline,
    OpenCiting,
    OpenShortcuts,
    ResetPickerKeys,
    ImportSettings,
    ExportSettings,
    CopyDiagnostics,
    CopyVersion,
    ViewLicence,
    OpenSourceLicences,
    OpenAboutLinks,
    AllowPaste,
    CheckForUpdates,
    InstallUpdate,
    RestartToUpdate,
    // Open the settings file in its editor, named by `settings/file`.
    OpenSettingsFile,
    // Call `reset-all` and show the returned Undo action.
    ResetSettings,
    // Call `system/maintenance` for repair: show the plan, confirm, carry it out.
    RepairIbis,
    // The same for uninstall, then turn off Open at Login and hand over to the
    // system's own way to remove the app.
    RemoveIbis,
    // Opens the picker, as the shortcut does.
    OpenPicker,
    // Runs `ibis word setup --json`, then starts the pane's server.
    SetUpWord,
    // Runs `ibis word remove --json`.
    RemoveWord,
    // Runs `ibis libreoffice setup`, which hands the add-on to LibreOffice;
    // LibreOffice asks the person before installing it.
    AddToLibreOffice,
    // Mac: shows the new add-in file and Word's older copy that macOS kept
    // Ibis from replacing.
    RevealWordAddIn,
    SetEditorEndpoint,
    // Saves the text the person typed as the Unpaywall email.
    SetUnpaywallEmail,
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
        action: Some(StatusAction {
            id: Action::OpenCiting,
            label: "settings-permission-citing",
        }),
    },
];

/// The Ibis add-on in LibreOffice, as `ibis --json libreoffice status` names its state.
const LIBREOFFICE: &[StatusState] = &[
    StatusState {
        id: "ready",
        text: "settings-libreoffice-ready",
        action: None,
    },
    StatusState {
        id: "needed",
        text: "settings-libreoffice-needed",
        action: Some(StatusAction {
            id: Action::AddToLibreOffice,
            label: "settings-libreoffice-add",
        }),
    },
    StatusState {
        id: "outdated",
        text: "settings-libreoffice-outdated",
        action: Some(StatusAction {
            id: Action::AddToLibreOffice,
            label: "settings-libreoffice-update",
        }),
    },
    StatusState {
        id: "no-libreoffice",
        text: "settings-libreoffice-missing",
        action: None,
    },
];

/// One vault's plugin, as `ibis obsidian status` reports it.
const OBSIDIAN_VAULT: &[StatusState] = &[
    StatusState {
        id: "off",
        text: "settings-obsidian-vault-off",
        action: None,
    },
    StatusState {
        id: "on",
        text: "settings-obsidian-vault-on",
        action: None,
    },
    StatusState {
        id: "outdated",
        text: "settings-obsidian-vault-outdated",
        action: None,
    },
    StatusState {
        id: "disabled",
        text: "settings-obsidian-vault-disabled",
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
    // Setup repeats what already works and restarts the app's pane server.
    StatusState {
        id: "stopped",
        text: "settings-word-stopped",
        action: Some(StatusAction {
            id: Action::SetUpWord,
            label: "settings-word-restart",
        }),
    },
    StatusState {
        id: "port-busy",
        text: "settings-word-port-busy",
        action: Some(StatusAction {
            id: Action::SetUpWord,
            label: "settings-word-try-again",
        }),
    },
    StatusState {
        id: "expired",
        text: "settings-word-expired",
        action: Some(StatusAction {
            id: Action::SetUpWord,
            label: "settings-word-renew",
        }),
    },
    StatusState {
        id: "outdated",
        text: "settings-word-outdated",
        action: Some(StatusAction {
            id: Action::SetUpWord,
            label: "settings-word-update",
        }),
    },
    // The Mac app found an older copy in Word's folder and macOS kept it from
    // replacing it: the person copies the new file over the old one.
    StatusState {
        id: "refresh-blocked",
        text: "settings-word-refresh-blocked",
        action: Some(StatusAction {
            id: Action::RevealWordAddIn,
            label: "settings-word-show-files",
        }),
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
pub fn label_id(preference: Preference) -> &'static str {
    row(preference).label
}

/// A saved preference value in words, the default when unset, as its row shows it.
pub(super) fn value_words(preference: Preference, value: Option<&serde_json::Value>) -> Option<String> {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    match row(preference).control {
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

/// Every preference in the declaration has exactly one row definition.
fn row(preference: Preference) -> Row {
    let (id, label, help_line, help, search_words, control, enabled_when, capability) = match preference {
        Preference::Accent => (
            RowId::Accent,
            "settings-accent",
            "settings-accent-line",
            "settings-accent-line",
            &[] as &[_],
            Control::Choice {
                options: Accent::OPTIONS,
                default: Accent::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::Always,
        ),
        Preference::InterfaceLanguage => (
            RowId::InterfaceLanguage,
            "settings-interface-language",
            "settings-interface-language-line",
            "settings-interface-language-line",
            &[] as &[_],
            Control::Choice {
                options: InterfaceLanguage::OPTIONS,
                default: InterfaceLanguage::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::Always,
        ),
        Preference::BibliographyFormat => (
            RowId::BibliographyFormat,
            "settings-bibliography-format",
            "settings-bibliography-format-line",
            "settings-bibliography-format-line",
            &[] as &[_],
            Control::Choice {
                options: BibliographyFormat::OPTIONS,
                default: BibliographyFormat::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::Always,
        ),
        Preference::RecentCitations => (
            RowId::RecentCitations,
            "settings-recent-citations",
            "settings-recent-citations-line",
            "settings-recent-citations-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.recent_citations,
            },
            None,
            Capability::Always,
        ),
        Preference::LearnSearch => (
            RowId::LearnSearch,
            "settings-learn-search",
            "settings-learn-search-line",
            "settings-learn-search-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.learn_search,
            },
            None,
            Capability::Always,
        ),
        Preference::RowCitekey => (
            RowId::RowCitekey,
            "settings-row-citekey",
            "settings-row-citekey-line",
            "settings-row-citekey-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_citekey,
            },
            None,
            Capability::Always,
        ),
        Preference::RowDoi => (
            RowId::RowDoi,
            "settings-row-doi",
            "settings-row-doi-line",
            "settings-row-doi-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_doi,
            },
            None,
            Capability::Always,
        ),
        Preference::RowTags => (
            RowId::RowTags,
            "settings-row-tags",
            "settings-row-tags-line",
            "settings-row-tags-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.row_tags,
            },
            None,
            Capability::Always,
        ),
        Preference::SearchLibrary => (
            RowId::SearchLibrary,
            "settings-library-include",
            "settings-library-include-line",
            "settings-library-include-line",
            &[] as &[_],
            Control::Toggle {
                default: DEFAULTS.search_library,
            },
            None,
            Capability::Always,
        ),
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

        Preference::DoubleClickSends => (
            RowId::DoubleClickSends,
            "settings-double-click",
            "settings-double-click-line",
            "settings-double-click-line",
            &["settings-double-click-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.double_click_sends,
            },
            None,
            Capability::Always,
        ),
        Preference::CommandsInSearch => (
            RowId::CommandsInSearch,
            "settings-commands-in-search",
            "settings-commands-in-search-line",
            "settings-commands-in-search-line",
            &["settings-commands-in-search-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.commands_in_search,
            },
            None,
            Capability::Always,
        ),
        Preference::ShowItemType => (
            RowId::ShowItemType,
            "settings-item-type",
            "settings-item-type-line",
            "settings-item-type-line",
            &["settings-item-type-words"] as &[_],
            Control::Toggle {
                default: super::SHOW_ITEM_TYPE_DEFAULT,
            },
            None,
            Capability::Always,
        ),
        Preference::RememberSearch => (
            RowId::RememberSearch,
            "settings-remember-search",
            "settings-remember-search-line",
            "settings-remember-search-line",
            &["settings-remember-search-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.remember_search,
            },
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
            Capability::Always,
        ),
        Preference::SearchIcon => (
            RowId::SearchIcon,
            "settings-search-icon",
            "settings-search-icon-line",
            "settings-search-icon-line",
            &["settings-search-icon-words"] as &[_],
            Control::Choice {
                options: SearchIcon::OPTIONS,
                default: SearchIcon::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::Always,
        ),
        Preference::PickerPlacement => (
            RowId::PickerPlacement,
            "general-placement",
            "general-placement-description",
            "general-placement-description",
            &["general-placement-words"] as &[_],
            Control::Choice {
                options: OpeningPlacement::OPTIONS,
                default: OpeningPlacement::DEFAULT.id(),
                style: ChoiceStyle::Menu,
            },
            None,
            Capability::PickerPlacement,
        ),
        Preference::OnlineActions => (
            RowId::OnlineActions,
            "settings-online-actions",
            "settings-permission-online-line",
            "settings-online-actions-help",
            &["settings-online-actions-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.online_actions,
            },
            None,
            Capability::Always,
        ),
        Preference::MonochromeMenuBar => (
            RowId::MonochromeMenuBar,
            "settings-monochrome-menu-bar",
            "settings-monochrome-menu-bar-line",
            "settings-monochrome-menu-bar-line",
            &["settings-monochrome-menu-bar-words"] as &[_],
            Control::Toggle {
                default: super::MACOS_MONOCHROME_MENU_BAR_DEFAULT,
            },
            None,
            Capability::ColourMenuBar,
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
        Preference::ShowTips => (
            RowId::ShowTips,
            "general-show-tips-label",
            "general-show-tips-description",
            "general-show-tips-description",
            &["settings-tips-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.show_tips,
            },
            None,
            Capability::Always,
        ),
        Preference::ShowCopyReceipt => (
            RowId::ShowCopyReceipt,
            "general-show-copy-receipt-label",
            "general-show-copy-receipt-description",
            "general-show-copy-receipt-description",
            &["settings-copied-text-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.show_copy_receipt,
            },
            None,
            Capability::Always,
        ),
        Preference::ShowCopiedText => (
            RowId::ShowCopiedText,
            "general-show-copied-text-label",
            "general-show-copied-text-description",
            "general-show-copied-text-description",
            &["settings-copied-text-words"] as &[_],
            Control::Toggle {
                default: DEFAULTS.show_copied_text,
            },
            Some(Condition::On {
                key: Preference::ShowCopyReceipt,
            }),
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
        settings_key: Some(Cow::Borrowed(preference.file_key())),
        target: None,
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

            settings_key: None,
            target: None,
        }
    }
}

const fn group(id: &'static str, title: Option<&'static str>, rows: Vec<Row>) -> Group {
    Group {
        id,
        title,
        footer: None,
        collapsed: false,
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

        settings_key: None,
        target: None,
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
    shortcut_groups(Platform::HERE)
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

/// The rows of one pane before rows it cannot offer are left out.
fn groups(page: PageId, platform: Platform) -> Vec<Group> {
    let section = |id, title, rows| group(id, Some(title), rows);
    let more = |rows| section("more", "settings-more", rows);
    use Action as A;
    use RowId as R;
    match page {
        PageId::General => vec![
            section(
                "startup",
                "settings-startup",
                vec![
                    Row {
                        id: R::GeneralShortcut,
                        ..shortcut_row(platform)
                    },
                    login_row(),
                    language_row(platform),
                    row(Preference::PickerPlacement),
                ],
            ),
            section("updates", "settings-updates", vec![updates_row()]),
            more(vec![
                Fact {
                    id: R::AutomaticUpdates,
                    label: "settings-updates-automatic",
                    help_line: "settings-updates-automatic-line",
                    help: "settings-updates-automatic-description",
                    search_words: &["settings-updates-words"],
                    control: Control::Toggle { default: true },
                    key: Native::AutomaticUpdates,
                    capability: Capability::Updates,
                }
                .into(),
                Fact {
                    id: R::UpdateChannel,
                    label: "settings-updates-channel",
                    help_line: "settings-updates-channel-line",
                    help: "settings-updates-channel-description",
                    search_words: &["settings-updates-words"],
                    control: Control::Choice {
                        options: UPDATE_CHANNELS,
                        default: "stable",
                        style: ChoiceStyle::Segmented,
                    },
                    key: Native::UpdateChannel,
                    capability: Capability::Updates,
                }
                .into(),
            ]),
        ],
        PageId::Libraries => vec![
            section(
                "source",
                "settings-library-source",
                vec![
                    library_row(),
                    action(
                        R::LibraryDetails,
                        "settings-library-details",
                        "settings-library-details-description",
                        "settings-connection-open",
                        A::OpenPage,
                    ),
                    // Found here, not under Library details: people without the Zotero app look for it first.
                    action(
                        R::ZoteroWeb,
                        "settings-zotero-web",
                        "settings-zotero-web-row-line",
                        "settings-zotero-web-set-up",
                        A::OpenPage,
                    ),
                    row(Preference::SearchLibrary),
                ],
            ),
            more(vec![
                action(
                    R::KeptBib,
                    "settings-kept-bib",
                    "settings-kept-bib-line",
                    "settings-connection-open",
                    A::OpenPage,
                ),
                action(
                    R::ImportPreflight,
                    "import-preflight-title",
                    "import-preflight-help",
                    "import-preflight-choose",
                    A::OpenPage,
                ),
                action(
                    R::ReloadLibrary,
                    "settings-library-reload",
                    "settings-library-reload-line",
                    // The row names the action; its button needn't repeat it.
                    "settings-reload",
                    A::ReloadLibrary,
                ),
                action(
                    R::ZoteroProfile,
                    "settings-zotero-profile",
                    "settings-zotero-profile-line",
                    "settings-choose",
                    A::ChooseZoteroProfile,
                ),
            ]),
        ],
        PageId::Citing => vec![
            section(
                "delivery",
                "general-paste-title",
                vec![paste_row(platform), paste_access_row(platform)],
            ),
            section(
                "formats",
                "settings-citing-formats",
                vec![
                    action(
                        R::DefaultFormat,
                        "settings-default-format",
                        "settings-default-format-line",
                        "settings-choose",
                        A::ChooseDefaultFormat,
                    ),
                    action(
                        R::DefaultKeyFormat,
                        "settings-default-key-format",
                        "settings-default-key-format-line",
                        "settings-choose",
                        A::ChooseDefaultKeyFormat,
                    ),
                    Row {
                        search_words: &[
                            "settings-paste-words",
                            "settings-app-formats-line",
                            "settings-app-delivery-line",
                        ],
                        ..action(
                            R::AppFormats,
                            "settings-remembered",
                            "settings-remembered-line",
                            "settings-connection-open",
                            A::EditAppFormats,
                        )
                    },
                    action(
                        R::Projects,
                        "settings-projects",
                        "settings-projects-line",
                        "settings-choose",
                        A::ManageProjects,
                    ),
                ],
            ),
            more(vec![
                row(Preference::GiveBackClipboard),
                row(Preference::BibliographyFormat),
                action(
                    R::PinnedStyles,
                    "settings-pinned-styles",
                    "settings-pinned-styles-line",
                    "settings-choose",
                    A::ManagePinnedStyles,
                ),
                action(
                    R::CustomStyles,
                    "settings-custom-styles",
                    "settings-custom-styles-line",
                    "settings-choose",
                    A::ManageCustomStyles,
                ),
                action(
                    R::CitationLocale,
                    "settings-citation-locale",
                    "settings-citation-locale-line",
                    "settings-choose",
                    A::ChooseCitationLocale,
                ),
            ]),
        ],
        PageId::Picker => {
            let mut item_type = row(Preference::ShowItemType);
            item_type.control = Control::Toggle {
                default: super::SHOW_ITEM_TYPE_DEFAULT,
            };
            vec![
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
                    "row-fields",
                    "settings-picker-row-fields",
                    vec![
                        row(Preference::RowAuthors),
                        row(Preference::RowYear),
                        row(Preference::RowVenue),
                        item_type,
                        row(Preference::RowCitekey),
                        row(Preference::RowDoi),
                        row(Preference::RowTags),
                    ],
                ),
                section(
                    "behaviour",
                    "settings-picker-behaviour",
                    vec![row(Preference::DoubleClickSends), row(Preference::CommandsInSearch)],
                ),
                more(vec![
                    row(Preference::PreviewPanel),
                    row(Preference::SearchIcon),
                    row(Preference::RememberSearch),
                    row(Preference::SmallSurprises),
                    row(Preference::ShowTips),
                    row(Preference::ShowCopyReceipt),
                    row(Preference::ShowCopiedText),
                ]),
            ]
        }
        PageId::Connections => vec![
            section(
                "writing",
                "settings-connection-writing",
                vec![
                    Row {
                        capability: Capability::WordPane,
                        ..link(R::ConnectionWord, PageId::Word, "settings-word-line")
                    },
                    obsidian_row(),
                    libreoffice_row(),
                    Row {
                        binding: Binding::OpenLink {
                            url: "https://github.com/ibiscite/ibis/tree/main/plugins/google-docs#install",
                        },
                        ..action(
                            R::ConnectionGoogleDocs,
                            "settings-google-docs",
                            "settings-google-docs-line",
                            "settings-google-docs-add",
                            A::OpenPage,
                        )
                    },
                    link(R::ConnectionEditors, PageId::Editors, "citations-editor-line"),
                ],
            ),
            section(
                "services",
                "settings-connection-services",
                vec![
                    link(R::ConnectionAi, PageId::Ai, "settings-permission-ai-line"),
                    link(R::ConnectionOnline, PageId::Online, "settings-online-actions-help"),
                ],
            ),
        ],
        PageId::Word => {
            let mut rows = vec![word_pane_row()];
            if matches!(platform, Platform::MacOS | Platform::Windows) {
                rows.push(row(Preference::WordFields));
            }
            vec![group("word", None, rows)]
        }
        PageId::Editors => vec![group("editor", None, vec![editor_row()])],
        PageId::Ai => vec![group("ai-apps", None, vec![ai_row()])],
        PageId::Online => vec![group(
            "online",
            None,
            vec![
                row(Preference::OnlineActions),
                online_services_row(),
                unpaywall_email_row(),
                link(R::ConnectionDoi, PageId::Doi, "settings-doi-line"),
                link(
                    R::ConnectionRetractions,
                    PageId::Retractions,
                    "settings-retractions-line",
                ),
                link(R::ConnectionLinks, PageId::Links, "settings-links-line"),
            ],
        )],
        PageId::Doi | PageId::Retractions | PageId::Links => {
            let (id, line) = match page {
                PageId::Doi => (R::ConnectionDoi, "settings-doi-line"),
                PageId::Retractions => (R::ConnectionRetractions, "settings-retractions-line"),
                _ => (R::ConnectionLinks, "settings-links-line"),
            };
            vec![group("service", None, vec![link(id, PageId::Online, line)])]
        }
        PageId::Shortcuts => shortcut_groups(platform),
        PageId::Permissions => vec![
            section(
                "access",
                "settings-permissions-access",
                vec![
                    Row {
                        target: Some(PageId::Citing),
                        ..paste_access_row(platform)
                    },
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
                    access_row(
                        R::AiPermission,
                        "settings-permissions-access",
                        "settings-permission-ai-line",
                        Native::AiPermission,
                        AI_ACCESS,
                        Capability::Always,
                    ),
                    Row {
                        target: Some(PageId::Online),
                        ..access_row(
                            R::OnlinePermission,
                            "settings-online-actions",
                            "settings-permission-online-line",
                            Native::OnlinePermission,
                            ONLINE_ACCESS,
                            Capability::Always,
                        )
                    },
                    Row {
                        target: Some(PageId::Editors),
                        ..access_row(
                            R::EditorPermission,
                            "settings-editor-title",
                            "settings-permission-editor-line",
                            Native::EditorPermission,
                            EDITOR_ACCESS,
                            Capability::Always,
                        )
                    },
                    action(
                        R::PauseAi,
                        "settings-pause-ai",
                        "settings-pause-ai-line",
                        "settings-pause-ai",
                        A::PauseAi,
                    ),
                ],
            ),
            section(
                "history",
                "settings-permissions-history",
                vec![
                    row(Preference::RecentCitations),
                    action(
                        R::ClearHistory,
                        "settings-clear-history",
                        "settings-clear-history-line",
                        "settings-clear-button",
                        A::ClearHistory,
                    ),
                    row(Preference::LearnSearch),
                    action(
                        R::ClearSearchHistory,
                        "settings-clear-search-history",
                        "settings-clear-search-history-line",
                        "settings-clear-button",
                        A::ClearSearchHistory,
                    ),
                ],
            ),
        ],
        PageId::Advanced => vec![
            section(
                "file",
                "settings-settings-files",
                vec![
                    action(
                        R::SettingsFile,
                        "settings-file",
                        "settings-file-line",
                        "settings-file-open",
                        A::OpenSettingsFile,
                    ),
                    action(
                        R::InstallCli,
                        "settings-install-cli",
                        "settings-install-cli-line",
                        "settings-install-cli-button",
                        A::InstallCli,
                    ),
                ],
            ),
            section(
                "backup",
                "settings-backup",
                vec![
                    Row {
                        help: "settings-backup-folder-line",
                        search_words: &["settings-backup-folder-words"],
                        ..action(
                            R::BackupFolder,
                            "settings-backup-folder",
                            "settings-backup-folder-short",
                            "settings-backup-folder-button",
                            A::OpenPage,
                        )
                    },
                    action(
                        R::ImportSettings,
                        "settings-import",
                        "settings-import-line",
                        "settings-import-button",
                        A::ImportSettings,
                    ),
                    action(
                        R::ExportSettings,
                        "settings-export",
                        "settings-export-line",
                        "settings-export-button",
                        A::ExportSettings,
                    ),
                ],
            ),
            section(
                "troubleshooting",
                "settings-troubleshooting",
                vec![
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
                ],
            ),
        ],
        PageId::About => vec![
            group(
                "application",
                None,
                vec![
                    action(
                        R::AboutVersion,
                        "settings-about-app-name",
                        "about-mission",
                        "settings-about-copy-version",
                        A::CopyVersion,
                    ),
                    Row {
                        id: R::AboutUpdates,
                        ..updates_row()
                    },
                ],
            ),
            section(
                "licences",
                "about-licences",
                vec![
                    action(
                        R::AboutLicence,
                        "settings-about-licence",
                        "settings-about-licence-line",
                        "settings-view-licence",
                        A::ViewLicence,
                    ),
                    action(
                        R::OpenSourceLicences,
                        "settings-about-open-source",
                        "settings-about-open-source-line",
                        "settings-view-licences",
                        A::OpenSourceLicences,
                    ),
                ],
            ),
            section(
                "links",
                "settings-about-links",
                vec![
                    action(
                        R::AboutLinks,
                        "settings-about-links",
                        "settings-about-links-line",
                        "settings-about-links-button",
                        A::OpenAboutLinks,
                    ),
                    Row {
                        id: R::AboutDiagnostics,
                        ..diagnostics_row()
                    },
                ],
            ),
        ],
    }
}

/// The Shortcuts page: each command a person may give a key on this system,
/// grouped by what it does. Commands with a key here come first; the ones
/// with none wait under More options, so the page stays short while every
/// command in Actions can still take a key.
fn shortcut_groups(platform: Platform) -> Vec<Group> {
    use PickerActionId::*;
    let system = platform.system();
    let commands: &[(&str, &str, &[PickerActionId])] = &[
        (
            "citing",
            "settings-keys-citing",
            &[
                Page,
                Format,
                WhyFormat,
                KeepOrder,
                Copy,
                DeliverBibliography,
                ReferenceList,
                CitationDetails,
                Undo,
                Redo,
                StartOver,
                ReopenLast,
            ],
        ),
        (
            "navigation",
            "settings-keys-navigation",
            &[ClearSearch, SearchFromScreen, RespondToNotice, DismissNotice],
        ),
        (
            "library",
            "settings-keys-library",
            &[
                OpenSource,
                LocateLibrary,
                ChooseLibrary,
                Reload,
                AddReference,
                QuickLookPdf,
                SortRelevance,
                SortYear,
                SortDateAdded,
                CitedSinceOpening,
            ],
        ),
        (
            "online",
            "settings-online-actions",
            &[
                LookupOnline,
                RetractionCheck,
                FindFreeCopy,
                DeadLinkCheck,
                ArchiveLink,
                SaveArchiveLink,
                CopyOnlineResult,
            ],
        ),
        (
            "word",
            "settings-keys-word",
            &[WordBibliography, WordRefresh, WordRestyle],
        ),
        (
            "view",
            "settings-keys-view",
            &[
                Peek,
                LargerText,
                SmallerText,
                ResetTextSize,
                LargerPicker,
                KeepOpen,
                ResetPosition,
            ],
        ),
        (
            "help",
            "settings-keys-help",
            &[
                Actions,
                Settings,
                KeyboardHelp,
                OpenIbisWindow,
                ShareReferences,
                VerifyCitations,
                Practice,
            ],
        ),
    ];
    let key_row = |command| {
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
            settings_key: None,
            target: None,
        })
    };
    let mut groups = vec![group(
        "opening",
        Some("settings-keys-opening"),
        vec![shortcut_row(platform)],
    )];
    let mut unkeyed = Vec::new();
    for &(id, title, commands) in commands {
        let (keyed, rest): (Vec<_>, Vec<_>) = commands
            .iter()
            .copied()
            .filter(|&command| crate::keys::rebindable(command, system))
            .partition(|&command| !crate::keys::defaults(command, system).is_empty());
        unkeyed.extend(rest.into_iter().filter_map(key_row));
        let rows: Vec<_> = keyed.into_iter().filter_map(key_row).collect();
        if !rows.is_empty() {
            groups.push(group(id, Some(title), rows));
        }
    }
    unkeyed.push(action(
        RowId::ResetPickerKeys,
        "settings-reset-picker-keys",
        "settings-reset-picker-keys-line",
        "settings-reset-keys-button",
        Action::ResetPickerKeys,
    ));
    groups.push(Group {
        footer: Some("settings-keys-more-footer"),
        ..group("more", Some("settings-more"), unkeyed)
    });
    groups
}

/// The Mac takes Ibis's language from System Settings, as it does every app's
/// (decision 0080), so its row opens that page; elsewhere the row chooses.
fn language_row(platform: Platform) -> Row {
    match platform {
        Platform::MacOS => action(
            RowId::InterfaceLanguage,
            "settings-interface-language",
            "settings-interface-language-system-line",
            "settings-interface-language-open",
            Action::OpenLanguageSettings,
        ),
        Platform::Windows | Platform::Linux => row(Preference::InterfaceLanguage),
    }
}

fn action(id: RowId, label: &'static str, line: &'static str, button: &'static str, key: Action) -> Row {
    Row {
        id,
        label,
        help_line: line,
        help: line,
        search_words: &[],
        control: Control::Action { button },
        binding: Binding::Action { key },
        enabled_when: None,
        capability: Capability::Always,
        settings_key: None,
        target: None,
    }
}

fn link(id: RowId, target: PageId, line: &'static str) -> Row {
    Row {
        target: Some(target),
        ..action(
            id,
            page_title(target),
            line,
            "settings-connection-open",
            Action::OpenPage,
        )
    }
}

/// The label of the row a saved key belongs to on this system, as Settings shows it.
pub(super) fn key_label(key: &str) -> Option<&'static str> {
    platform_pages(Platform::HERE)
        .into_iter()
        .flat_map(|page| page.groups)
        .flat_map(|group| group.rows)
        .find(|row| settings_key(row, Platform::HERE).as_deref() == Some(key))
        .map(|row| row.label)
}

/// Keys reflect the settings file as written. Some rows are actions or facts
/// owned by the OS, and have no key in that file.
fn settings_key(row: &Row, platform: Platform) -> Option<Cow<'static, str>> {
    use Action as A;
    let system = platform.id();
    let key = match row.binding {
        Binding::Preference { key } => key.file_key(),
        Binding::Native {
            key: Native::OpeningShortcut,
        } => return Some(format!("shortcut.{system}").into()),
        Binding::PickerKey { command } => {
            return Some(format!("keys.{}.{system}", serde_json::to_value(command).ok()?.as_str()?).into());
        }
        Binding::Native {
            key: Native::AutomaticUpdates | Native::Updates,
        } => "update_checks",
        Binding::Action {
            key: A::ChooseDefaultFormat,
        } => "output",
        Binding::Action {
            key: A::ChooseDefaultKeyFormat,
        } => "key_output",
        Binding::Action {
            key: A::ChooseCitationLocale,
        } => "citation_locale",
        Binding::Action {
            key: A::ChooseZoteroProfile,
        } => "zotero_profile",
        Binding::Action { key: A::EditAppFormats } => "app_outputs",
        Binding::Action {
            key: A::SetEditorEndpoint,
        }
        | Binding::Native {
            key: Native::EditorPermission,
        } => "editor_endpoint",
        Binding::Action {
            key: A::ManagePinnedStyles,
        } => "pinned_styles",
        Binding::Action { key: A::PauseAi } => "pause_ai",
        Binding::Native {
            key: Native::OnlinePermission,
        } => "online_actions",
        Binding::Action {
            key: A::SetUnpaywallEmail,
        } => "unpaywall_email",
        _ if row.id == RowId::OnlineServices => "online_services",
        _ if row.id == RowId::BackupFolder => "backup_folder",
        _ if matches!(row.id, RowId::Library | RowId::ReloadLibrary | RowId::LibraryDetails) => "library",
        _ => return None,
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
    Fact {
        id,
        label,
        help_line: line,
        help: line,
        search_words: &["settings-permission-words"],
        control: Control::Status { states },
        key,
        capability,
    }
    .into()
}

const fn status(id: &'static str, text: &'static str, action: Action, label: &'static str) -> StatusState {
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
        Action::ShowScreenAccess,
        "settings-permission-review",
    ),
    status(
        "needed",
        "settings-permission-off",
        Action::ShowScreenAccess,
        "settings-permission-review",
    ),
];
const PORTAL_ACCESS: &[StatusState] = &[
    status(
        "allowed",
        "settings-permission-portal-ready",
        Action::OpenShortcuts,
        "settings-permission-shortcuts",
    ),
    status(
        "needed",
        "settings-permission-portal-needed",
        Action::OpenShortcuts,
        "settings-permission-shortcuts",
    ),
];
const AI_ACCESS: &[StatusState] = &[
    status(
        "unknown",
        "ai-apps-checking",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
    status(
        "allowed",
        "settings-permission-ai-ready",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
    status(
        "needed",
        "settings-permission-ai-needed",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
    status(
        "unavailable",
        "ai-apps-read-failed",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
];
const ONLINE_ACCESS: &[StatusState] = &[
    status(
        "allowed",
        "settings-permission-on",
        Action::OpenOnline,
        "settings-permission-online",
    ),
    status(
        "needed",
        "settings-permission-off",
        Action::OpenOnline,
        "settings-permission-online",
    ),
];
const EDITOR_ACCESS: &[StatusState] = &[
    status(
        "allowed",
        "settings-permission-editor-ready",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
    status(
        "needed",
        "settings-permission-off",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
    status(
        "unavailable",
        "citations-editor-unavailable",
        Action::OpenIntegrations,
        "settings-permission-connections",
    ),
];

fn login_row() -> Row {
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
    .into()
}

/// The updater's own setting, so the engine stores no channel.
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
    .into()
}

fn editor_row() -> Row {
    Row {
        id: RowId::EditorEndpoint,
        label: "citations-editor",
        help_line: "settings-permission-editor-line",
        help: "citations-editor-description",
        search_words: &["citations-editor-words"],
        control: Control::EditorEndpoint,
        binding: Binding::Action {
            key: Action::SetEditorEndpoint,
        },
        enabled_when: None,
        capability: Capability::Always,

        settings_key: None,
        target: None,
    }
}

/// Each online service's switch, drawn by the engine's detail page.
fn online_services_row() -> Row {
    Row {
        id: RowId::OnlineServices,
        label: "settings-online-services",
        help_line: "settings-online-services-line",
        help: "settings-online-services-help",
        search_words: &["settings-online-services-words"],
        control: Control::Detail {
            button: None,
            target: Detail::OnlineServices {},
        },
        binding: Binding::Action {
            key: Action::OpenOnline,
        },
        enabled_when: Some(Condition::On {
            key: Preference::OnlineActions,
        }),
        capability: Capability::Always,

        settings_key: None,
        target: None,
    }
}

/// The email Unpaywall asks for; Unpaywall stays off until one is set.
fn unpaywall_email_row() -> Row {
    Row {
        id: RowId::UnpaywallEmail,
        label: "settings-unpaywall-email",
        help_line: "settings-unpaywall-email-line",
        help: "settings-unpaywall-email-line",
        search_words: &["settings-online-services-words"],
        control: Control::Text {
            placeholder: Some("settings-unpaywall-email-placeholder"),
        },
        binding: Binding::Action {
            key: Action::SetUnpaywallEmail,
        },
        enabled_when: Some(Condition::On {
            key: Preference::OnlineActions,
        }),
        capability: Capability::Always,

        settings_key: None,
        target: None,
    }
}

fn ai_row() -> Row {
    Row {
        id: RowId::AiApps,
        label: "ai-apps-group",
        help_line: "ai-apps-description",
        help: "ai-apps-description",
        search_words: &["ai-apps-words"],
        control: Control::Detail {
            button: None,
            target: Detail::Assistants {},
        },
        binding: Binding::AiApps,
        enabled_when: None,
        capability: Capability::Always,

        settings_key: None,
        target: None,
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

/// The Ibis plugin in Obsidian's vaults: one line per vault, its state in
/// these words, a switch that puts the plugin in or takes it out, and Update
/// for an old copy. The shell runs `ibis obsidian`, so nobody needs a terminal.
fn obsidian_row() -> Row {
    Fact {
        id: RowId::ObsidianVaults,
        label: "settings-obsidian",
        help_line: "settings-obsidian-footer",
        help: "settings-obsidian-help",
        search_words: &["settings-obsidian-words"],
        control: Control::Status { states: OBSIDIAN_VAULT },
        key: Native::ObsidianVaults,
        capability: Capability::ObsidianVaults,
    }
    .into()
}

/// The Ibis add-on in LibreOffice: its state in these words, and the one
/// action due. The shell runs `ibis libreoffice`, so nobody needs a terminal.
fn libreoffice_row() -> Row {
    Fact {
        id: RowId::ConnectionLibreOffice,
        label: "settings-libreoffice",
        help_line: "settings-libreoffice-line",
        help: "settings-libreoffice-help",
        search_words: &["settings-libreoffice-words"],
        control: Control::Status { states: LIBREOFFICE },
        key: Native::LibreOffice,
        capability: Capability::Always,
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

/// One item of Help. Every system shows the same items in the same order with
/// the same words, where it keeps help: the Mac's Help menu, the notification
/// area menu on Windows, and the tray menu on GNOME.
#[derive(Serialize, JsonSchema)]
pub struct HelpItem {
    pub command: HelpCommand,
    pub label: &'static str,
    /// A separator goes before this item.
    pub group_start: bool,
    /// The page a link item opens in the browser. For a problem or an idea
    /// it is the empty form, opened when `app/feedback` cannot fill it.
    pub link: Option<&'static str>,
}

/// What a Help item does. Each shell handles every case, so a new one fails
/// to build until all three show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HelpCommand {
    /// The Welcome window, to learn the basics again.
    Welcome,
    /// The Demo window (Mac).
    Demo,
    /// Every key: GNOME's shortcuts window (Ctrl+?), Settings > Shortcuts on
    /// the Mac and Windows, where each key can also be changed.
    KeyboardShortcuts,
    /// The release notes page.
    WhatsNew,
    /// The prefilled new-issue page from `app/feedback`.
    ReportProblem,
    /// The prefilled idea page from `app/feedback`.
    SuggestIdea,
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
        link: match command {
            WhatsNew => Some(crate::about::RELEASES),
            ReportProblem => Some(crate::about::PROBLEM_FORM),
            SuggestIdea => Some(crate::about::IDEA_FORM),
            _ => None,
        },
    };
    let mut items = vec![item(Welcome, "onboarding-title", false)];
    if matches!(platform, Platform::MacOS) {
        items.push(item(Demo, crate::demo::demo(system).title, false));
    }
    items.extend([
        item(KeyboardShortcuts, "app-tray-shortcuts", false),
        item(WhatsNew, "app-tray-whats-new", false),
        item(ReportProblem, "app-tray-problem", true),
        item(SuggestIdea, "app-tray-idea", false),
        item(CopyDiagnostics, "picker-native-copy-diagnostics", false),
    ]);
    // The Mac keeps About in the app menu.
    if !matches!(platform, Platform::MacOS) {
        items.push(item(About, "settings-about", true));
    }
    items
}

/// The settings most people want, offered as one choice: `rows` are on in
/// the bundle and `extras` are off, each with its reason as the help line.
/// `settings/change` `use-recommended` applies the bundle or clears it, and
/// the settings result's `recommended` names its state. A row bound to a
/// native setting (Open at Login) is the shell's to change with it.
#[derive(Serialize, JsonSchema)]
#[schemars(rename = "SettingsRecommended")]
pub struct Recommended {
    pub title: &'static str,
    pub line: &'static str,
    pub rows: Vec<Row>,
    /// Under "Not needed for most people".
    pub extras_title: &'static str,
    pub extras: Vec<Row>,
}

/// The bundle's engine-held switches: on in the bundle, off when it is cleared.
pub const RECOMMENDED_ON: [Preference; 3] = [
    Preference::OnlineActions,
    Preference::RecentCitations,
    Preference::LearnSearch,
];

/// The extras' switches, off in the bundle.
pub const RECOMMENDED_OFF: [Preference; 4] = [
    Preference::RowDoi,
    Preference::RowTags,
    Preference::RememberSearch,
    Preference::PreviewPanel,
];

fn recommended(platform: Platform) -> Recommended {
    let why = |preference, help_line| Row {
        help_line,
        ..row(preference)
    };
    let mut rows = vec![
        why(Preference::OnlineActions, "recommended-why-online"),
        why(Preference::RecentCitations, "recommended-why-recent"),
        why(Preference::LearnSearch, "recommended-why-learn"),
    ];
    if platform.supports(Capability::LoginItem) {
        rows.push(Row {
            help_line: "recommended-why-login",
            ..login_row()
        });
    }
    Recommended {
        title: "recommended-title",
        line: "recommended-line",
        rows,
        extras_title: "recommended-extras",
        extras: vec![
            Row {
                help_line: "recommended-why-services",
                ..online_services_row()
            },
            why(Preference::RowDoi, "recommended-why-rows"),
            why(Preference::RowTags, "recommended-why-rows"),
            why(Preference::RememberSearch, "recommended-why-remember"),
            why(Preference::PreviewPanel, "recommended-why-preview"),
        ],
    }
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
    /// Look up and add a reference (Mac).
    AddReference,
    /// The last few citations, each copied again with one click.
    RecentCitations,
    /// The library's state and what fixes it: open, reload, choose, find.
    Library,
    /// AI additions waiting for review, when there are any.
    ReviewAiAdditions,
    /// Undo the last reference appended to a project's .bib (Mac).
    UndoProjectAppend,
    /// Pause or resume pasting, or allow it (Mac).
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

/// The menu bar or tray menu on this system: cite, then what was cited, the
/// library, what waits for review, access, Settings, Help and Quit. Places a
/// system cannot offer yet are left out here, so the gap is written down in
/// one list rather than hidden in a shell.
pub fn status_menu(platform: Platform) -> Vec<StatusItem> {
    use StatusCommand::*;
    let linux = matches!(platform, Platform::Linux);
    let groups: [&[(StatusCommand, bool)]; 8] = [
        &[
            (Open, true),
            (SearchFromScreen, true),
            (IbisWindow, true),
            (AddReference, true),
        ],
        &[(RecentCitations, true)],
        &[(Library, true)],
        &[(ReviewAiAdditions, true), (UndoProjectAppend, !linux)],
        &[(PasteAccess, !linux), (AiAccess, true)],
        &[(Settings, true), (Update, true)],
        &[(Help, true)],
        &[(Quit, true)],
    ];
    let mut items = Vec::new();
    for group in groups {
        let mut first = !items.is_empty();
        for &(command, shown) in group {
            if shown {
                items.push(StatusItem {
                    command,
                    group_start: first,
                });
                first = false;
            }
        }
    }
    items
}

/// The first-run window and the optional actions it offers on this system.
#[derive(Serialize, JsonSchema)]
pub struct Onboarding {
    pub title: &'static str,
    pub library: Row,
    pub shortcut: Row,
    pub zotero: &'static str,
    /// zotero.org without the Zotero app: opens Settings at its page.
    pub zotero_web: &'static str,
    pub zotero_web_line: &'static str,
    pub file: &'static str,
    pub sample: &'static str,
    pub create: &'static str,
    /// The line under Use Zotero when Ibis found it: "on this Mac" or "on this computer".
    pub zotero_found: &'static str,
    /// Use Zotero's line while Ibis opens the library, which can take a few seconds.
    pub zotero_opening: &'static str,
    pub change: &'static str,
    pub open: &'static str,
    pub done: &'static str,
    /// Where you write: the button that sets up Word, PowerPoint and Excel.
    pub office_button: &'static str,
    /// The recommended settings, offered on the Settings page as one switch.
    pub recommended: Recommended,
    /// Welcome's pages in order, the same on every system, in three parts:
    /// set up (hello, library), practice (first citation, more moves) and
    /// make it yours (where you write, settings, ready).
    pub steps: Vec<OnboardingStep>,
    /// The parts' names, in order, for the header that says where the person is.
    pub parts: Vec<OnboardingPartWords>,
    /// Hello's three facts: what Ibis is and is not.
    pub facts: Vec<OnboardingFact>,
    /// The first citation's steps, numbered; each ticks as it happens.
    /// The first takes the opening shortcut as `{ $value }`.
    pub try_steps: Vec<&'static str>,
    /// The first step when no shortcut is set.
    pub try_step_button: &'static str,
    /// Skips both practice pages, to Where you write.
    pub skip_practice: &'static str,
    /// Ready's keys to keep, after the opening shortcut.
    pub keep: Vec<OnboardingTip>,
    /// Under Ready's keys: Welcome stays in Help.
    pub ready_help: &'static str,
    /// Under the bird on the first page when Zotero is found on this computer.
    pub hello_found: &'static str,
    /// Ibis is not a reference manager: it cites from the one already used.
    pub hello_note: &'static str,
    /// The Try it page: a practice line in Welcome, filled by the real picker over sample references.
    pub try_sentence: &'static str,
    pub try_open: &'static str,
    /// After the citation lands: practise again.
    pub try_done_button: &'static str,
    /// Where do you write? Several may be chosen; the first that takes keys
    /// sets the key format, and Word adds the Office row.
    pub writing_footer: &'static str,
    pub writing: Vec<OnboardingWriting>,
    /// More moves: what to try in the practice picker after the first citation,
    /// each with its key here.
    pub moves: Vec<OnboardingTip>,
    /// Where Ibis waits on this system, under the tour.
    pub home: &'static str,
    pub finish: &'static str,
    /// The Demo window, opened from Welcome and the Help menu.
    pub demo: crate::demo::Demo,
}

/// One Welcome page: its id, which each shell draws, its part and its words.
/// Every page fits its window without scrolling: `rows` is the most rows of
/// controls its right column holds; anything past it waits in Settings.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingStep {
    pub id: OnboardingStepId,
    pub part: OnboardingPart,
    pub title: &'static str,
    pub line: &'static str,
    /// Practice pages can be skipped; the rest have defaults, so Continue always works.
    pub skippable: bool,
    pub rows: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingStepId {
    Hello,
    Library,
    Practice,
    Moves,
    Writing,
    Settings,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingPart {
    SetUp,
    Practice,
    Yours,
}

#[derive(Serialize, JsonSchema)]
pub struct OnboardingPartWords {
    pub id: OnboardingPart,
    pub title: &'static str,
}

/// One of Hello's facts. Each shell draws the id with its own symbol.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingFact {
    pub id: OnboardingFactId,
    pub title: &'static str,
    pub line: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardingFactId {
    /// Cites from the library the person already keeps.
    Library,
    /// One key, in any app.
    Anywhere,
    /// The library stays on this computer.
    Local,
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

/// One place to write: its words, how it cites, and whether it brings the Office step.
#[derive(Serialize, JsonSchema)]
pub struct OnboardingWriting {
    pub id: WritingPlace,
    pub title: &'static str,
    /// What it means when there is no citation to show.
    pub line: Option<&'static str>,
    /// A citation as this place gets it, from the outputs catalogue.
    pub example: Option<String>,
    pub office: bool,
}

fn onboarding(platform: Platform) -> Onboarding {
    Onboarding {
        title: "onboarding-title",
        library: library_row(),
        shortcut: shortcut_row(platform),
        zotero: "picker-use-zotero",
        zotero_web: "settings-zotero-web-welcome",
        zotero_web_line: "settings-zotero-web-welcome-line",
        file: "settings-welcome-file",
        sample: "setup-samples",
        create: "settings-welcome-create",
        zotero_found: match platform {
            Platform::MacOS => "settings-welcome-zotero-found",
            _ => "settings-welcome-zotero-found-here",
        },
        zotero_opening: "settings-welcome-zotero-opening",
        change: "settings-welcome-change",
        open: "picker-native-open",
        done: "settings-welcome-done",
        office_button: "settings-welcome-office-button",
        recommended: recommended(platform),
        steps: steps(),
        hello_found: "settings-welcome-hello-found",
        hello_note: "settings-welcome-intro-note",
        try_sentence: "settings-welcome-paste-sentence",
        try_open: "settings-welcome-try-open",
        try_done_button: "settings-welcome-try-again",
        writing_footer: "settings-welcome-writing-footer",
        writing: writing(),
        parts: vec![
            OnboardingPartWords {
                id: OnboardingPart::SetUp,
                title: "onboarding-part-set-up",
            },
            OnboardingPartWords {
                id: OnboardingPart::Practice,
                title: "onboarding-part-practice",
            },
            OnboardingPartWords {
                id: OnboardingPart::Yours,
                title: "onboarding-part-yours",
            },
        ],
        facts: vec![
            OnboardingFact {
                id: OnboardingFactId::Library,
                title: "settings-welcome-fact-library",
                line: "settings-welcome-fact-library-line",
            },
            OnboardingFact {
                id: OnboardingFactId::Anywhere,
                title: "settings-welcome-fact-anywhere",
                line: "settings-welcome-fact-anywhere-line",
            },
            OnboardingFact {
                id: OnboardingFactId::Local,
                title: "settings-welcome-fact-local",
                line: "settings-welcome-fact-local-line",
            },
        ],
        try_steps: vec![
            "settings-welcome-try-step-open",
            "settings-welcome-try-step-type",
            "settings-welcome-try-step-return",
        ],
        try_step_button: "settings-welcome-try-step-button",
        skip_practice: "settings-welcome-skip-practice",
        moves: moves(platform),
        keep: keep(platform),
        ready_help: "settings-welcome-ready-help",
        home: match platform {
            Platform::MacOS => "settings-welcome-home-mac",
            Platform::Windows => "settings-welcome-home-windows",
            Platform::Linux => "settings-welcome-home-linux",
        },
        finish: "settings-welcome-finish",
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
        WritingPlace::Word | WritingPlace::GoogleDocs | WritingPlace::Anywhere => None,
    }
}

fn writing() -> Vec<OnboardingWriting> {
    let example = |id: &str| crate::outputs::find(id).and_then(|entry| entry.example.clone());
    let place = |id, title, line| OnboardingWriting {
        id,
        title,
        line,
        example: match id {
            WritingPlace::GoogleDocs => example(crate::outputs::DEFAULT_STYLE),
            _ => key_format(id).and_then(example),
        },
        office: id == WritingPlace::Word,
    };
    vec![
        place(WritingPlace::Latex, "settings-welcome-writing-latex", None),
        place(WritingPlace::Markdown, "settings-welcome-writing-markdown", None),
        place(
            WritingPlace::Word,
            "settings-welcome-writing-word",
            Some("settings-welcome-writing-word-line"),
        ),
        place(WritingPlace::GoogleDocs, "settings-welcome-writing-google-docs", None),
        place(
            WritingPlace::Anywhere,
            "settings-welcome-writing-anywhere",
            Some("settings-welcome-writing-anywhere-line"),
        ),
    ]
}

/// The seven pages, each with its part, title, one line and row budget.
fn steps() -> Vec<OnboardingStep> {
    use OnboardingPart::{SetUp, Yours};
    use OnboardingStepId::*;
    let practice = OnboardingPart::Practice;
    let step = |id, part, title, line, skippable, rows| OnboardingStep {
        id,
        part,
        title,
        line,
        skippable,
        rows,
    };
    vec![
        step(Hello, SetUp, "onboarding-title", "about-mission", false, 3),
        step(
            Library,
            SetUp,
            "settings-welcome-setup",
            "settings-welcome-library-line",
            false,
            5,
        ),
        step(
            Practice,
            practice,
            "settings-welcome-try-title",
            "settings-welcome-try-line",
            true,
            3,
        ),
        step(
            Moves,
            practice,
            "settings-welcome-moves-title",
            "settings-welcome-moves-line",
            true,
            4,
        ),
        step(
            Writing,
            Yours,
            "settings-welcome-writing-title",
            "settings-welcome-writing-line",
            false,
            5,
        ),
        step(
            Settings,
            Yours,
            "settings-welcome-settings-title",
            "settings-welcome-settings-line",
            false,
            6,
        ),
        step(
            Ready,
            Yours,
            "settings-welcome-ready-title",
            "settings-welcome-ready-line",
            false,
            3,
        ),
    ]
}

/// The everyday switches, each at the value that suits most people; Settings has the rest.
/// One key as this system writes it, with its default key here.
fn tip(platform: Platform, command: PickerActionId, title: &'static str, line: &'static str) -> OnboardingTip {
    let system = platform.system();
    // Adding to a citation is Tab in a typed search on every system, whatever key Toggle has.
    let keys: &[&str] = if command == PickerActionId::Toggle {
        &[crate::keys::TYPED_ADD]
    } else {
        crate::keys::defaults(command, system)
    };
    OnboardingTip {
        command,
        title,
        line,
        keys: keys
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

/// The keys worth keeping after Welcome closes, beside the opening shortcut.
fn keep(platform: Platform) -> Vec<OnboardingTip> {
    use PickerActionId::*;
    vec![
        tip(
            platform,
            Actions,
            "settings-welcome-tip-commands",
            "settings-welcome-tip-commands-line",
        ),
        tip(
            platform,
            ReopenLast,
            "settings-welcome-tip-again",
            "settings-welcome-tip-again-line",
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
        match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    fn supports(self, capability: Capability) -> bool {
        match capability {
            Capability::Always => true,
            Capability::NativePaste | Capability::LoginItem => true,
            Capability::PastePermission => matches!(self, Self::MacOS | Self::Linux),
            Capability::PickerAppearance => matches!(self, Self::MacOS | Self::Windows | Self::Linux),
            // GNOME lets only the focused app set the clipboard, so a hidden picker cannot put it back.
            Capability::ClipboardRestore => matches!(self, Self::MacOS),
            // Sparkle on the Mac; the engine's updater elsewhere (in place on Windows, the system installer on GNOME).
            Capability::Updates => true,
            Capability::SettingsFile => true,
            Capability::ScreenReading => matches!(self, Self::MacOS),
            Capability::WordPane => matches!(self, Self::MacOS | Self::Windows),
            Capability::ObsidianVaults => matches!(self, Self::Windows | Self::Linux),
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
        catalogue::text_in(
            language,
            id,
            None,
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
            Self::Library => vec!["settings-found-title", "settings-use-found"],
            Self::Toggle { .. } => Vec::new(),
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
        let mut seen = std::collections::HashSet::new();
        hits.into_iter()
            .filter_map(|(_, hit)| seen.insert(hit.row).then_some(hit))
            .collect()
    }
}

fn page_title(page: PageId) -> &'static str {
    match page {
        PageId::General => "settings-general",
        PageId::Libraries => "settings-libraries",
        PageId::Citing => "settings-citing",
        PageId::Picker => "picker-native-settings-picker",
        PageId::Connections => "settings-connections",
        PageId::Word => "settings-word-title",
        PageId::Editors => "settings-editor-title",
        PageId::Ai => "settings-ai-apps",
        PageId::Online => "settings-online",
        PageId::Doi => "settings-doi",
        PageId::Retractions => "settings-retractions",
        PageId::Links => "settings-links",
        PageId::Shortcuts => "settings-shortcuts",
        PageId::Permissions => "settings-permissions",
        PageId::Advanced => "settings-advanced-title",
        PageId::About => "settings-about-title",
    }
}

fn parent(page: PageId) -> Option<PageId> {
    match page {
        PageId::Word | PageId::Editors | PageId::Ai | PageId::Online => Some(PageId::Connections),
        PageId::Doi | PageId::Retractions | PageId::Links => Some(PageId::Online),
        _ => None,
    }
}

fn symbol(page: PageId, platform: Platform) -> &'static str {
    let index = match page {
        PageId::General => 0,
        PageId::Picker => 1,
        PageId::Citing => 2,
        PageId::Libraries => 3,
        PageId::Shortcuts => 5,
        PageId::Permissions => 6,
        PageId::Advanced => 7,
        PageId::About => 8,
        _ => 4,
    };
    match platform {
        Platform::MacOS if page == PageId::Ai => "sparkles",
        Platform::MacOS => [
            "gearshape",
            "rectangle.and.text.magnifyingglass",
            "quote.opening",
            "books.vertical",
            "puzzlepiece.extension",
            "keyboard",
            "hand.raised",
            "slider.horizontal.3",
            "info.circle",
        ][index],
        Platform::Windows => [
            "Setting",
            "Find",
            "Comment",
            "Library",
            "World",
            "Keyboard",
            "Permissions",
            "Repair",
            "Help",
        ][index],
        Platform::Linux => [
            "preferences-system-symbolic",
            "system-search-symbolic",
            "accessories-text-editor-symbolic",
            "folder-documents-symbolic",
            "application-x-addon-symbolic",
            "input-keyboard-symbolic",
            "security-high-symbolic",
            "preferences-other-symbolic",
            "dialog-information-symbolic",
        ][index],
    }
}

/// The panes a system shows: the rows it can offer, in groups and panes that are not empty.
pub(super) fn platform_pages(platform: Platform) -> Vec<Page> {
    let mut order = PageId::ALL;
    // One sidebar order on every system; About is pinned below the rest.
    {
        let rank = |id: PageId| {
            [
                PageId::General,
                PageId::Libraries,
                PageId::Citing,
                PageId::Shortcuts,
                PageId::Ai,
            ]
            .iter()
            .position(|page| *page == id)
            .unwrap_or(usize::MAX)
        };
        order.sort_by_key(|id| rank(*id));
    }
    order
        .into_iter()
        .filter_map(|id| {
            let groups: Vec<_> = folded_groups(id, platform)
                .into_iter()
                .filter_map(|mut group| {
                    group.rows.retain(|row| platform.supports(row.capability));
                    // Everyday settings stay open; the rest wait under More options.
                    group.collapsed = matches!(group.id, "more" | "row-fields");
                    for row in &mut group.rows {
                        row.settings_key = settings_key(row, platform);
                        // One control per kind of choice: a look is shown, two or three words sit
                        // side by side, more wait in a menu.
                        if let Control::Choice { options, style, .. } = &mut row.control {
                            *style = match row.id {
                                RowId::Accent => ChoiceStyle::Swatches,
                                RowId::Appearance | RowId::Density => ChoiceStyle::Thumbnails,
                                RowId::TextSize => ChoiceStyle::Samples,
                                _ if options.len() <= 3 => ChoiceStyle::Segmented,
                                _ => ChoiceStyle::Menu,
                            };
                        }
                        let target = match row.id {
                            RowId::LibraryDetails => Detail::Library {},
                            RowId::ZoteroWeb => Detail::ZoteroWeb {},
                            RowId::ImportPreflight => Detail::ImportPreflight { file: None },
                            RowId::KeptBib => Detail::KeptBib {},
                            RowId::ZoteroProfile => Detail::ZoteroProfile {},
                            RowId::DefaultFormat => Detail::DefaultFormat {},
                            RowId::DefaultKeyFormat => Detail::DefaultKeyFormat {},
                            RowId::CitationLocale => Detail::CitationLocale {},
                            RowId::PinnedStyles => Detail::PinnedStyles {},
                            RowId::CustomStyles => Detail::CustomStyles {},
                            RowId::Projects => Detail::Projects {},
                            RowId::AppFormats => Detail::Remembered {},
                            RowId::AiPermission => Detail::AssistantGrants {},
                            RowId::ImportSettings => Detail::Import {},
                            RowId::ExportSettings => Detail::Export {},
                            RowId::BackupFolder => Detail::BackupFolder {},
                            RowId::InstallCli => Detail::InstallCli {},
                            RowId::AboutLicence => Detail::ProjectLicence {},
                            RowId::OpenSourceLicences => Detail::Licences {},
                            RowId::AboutLinks => Detail::AboutLinks {},
                            RowId::AboutVersion => Detail::AboutVersion {},
                            RowId::PauseAi => Detail::PauseAi {},
                            RowId::ClearHistory => Detail::ClearHistory {},
                            RowId::ClearSearchHistory => Detail::ClearSearchHistory {},
                            RowId::ResetPickerKeys => Detail::ResetPickerKeys {},
                            RowId::OnlinePermission => Detail::OnlineGrant {},
                            RowId::EditorPermission if matches!(id, PageId::Permissions | PageId::Editors) => {
                                Detail::EditorGrant {}
                            }
                            _ => continue,
                        };
                        let button = match (row.id, &row.control) {
                            (
                                RowId::AboutVersion
                                | RowId::PauseAi
                                | RowId::BackupFolder
                                | RowId::ClearHistory
                                | RowId::ClearSearchHistory
                                | RowId::ResetPickerKeys,
                                _,
                            ) => None,
                            (_, Control::Action { button }) => Some(*button),
                            _ => None,
                        };
                        row.control = Control::Detail { button, target };
                    }
                    (!group.rows.is_empty()).then_some(group)
                })
                .collect();
            (!groups.is_empty()).then(|| Page {
                id,
                title: page_title(id),
                parent: match (platform, id) {
                    (_, PageId::Shortcuts | PageId::Ai) => None,
                    (_, PageId::Word | PageId::Editors) => Some(PageId::Citing),
                    _ => parent(id),
                },
                reset: "settings-reset-page",
                changed_marker: "settings-changed",
                symbol: symbol(id, platform),
                groups,
            })
        })
        .collect()
}

/// Six panes on every system, like the Mac's System Settings: General,
/// Libraries, Citing, Shortcuts, AI Apps and About. Picker, Connections,
/// Permissions and Advanced fold into them; Word and Editors open from Citing.
fn folded_groups(page: PageId, platform: Platform) -> Vec<Group> {
    use PageId::*;
    use RowId as R;
    let mac = matches!(platform, Platform::MacOS);
    let mut visible = groups(page, platform);
    let picker = |id: &str| groups(Picker, platform).into_iter().find(|group| group.id == id);
    // A grant lives beside what it grants: AI apps, online lookups, editors.
    let permission = |id: RowId| {
        groups(Permissions, platform)
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.id == id)
    };
    match page {
        General => {
            let automatic = visible
                .iter_mut()
                .find(|group| group.id == "more")
                .map(|group| std::mem::take(&mut group.rows))
                .unwrap_or_default();
            if let Some(updates) = visible.iter_mut().find(|group| group.id == "updates") {
                updates.rows.extend(automatic);
            }
            visible.retain(|group| !group.rows.is_empty());
            visible.splice(1..1, picker("appearance"));
            // GNOME's shortcut portal sits under the shortcut it lets work.
            if let (Some(startup), Some(portal)) = (
                visible.iter_mut().find(|group| group.id == "startup"),
                permission(R::ShortcutPortal),
            ) {
                startup.rows.insert(1, portal);
            }
            let privacy = groups(Permissions, platform)
                .into_iter()
                .flat_map(|group| group.rows)
                .filter(|row| {
                    matches!(
                        row.id,
                        R::RecentCitations | R::ClearHistory | R::LearnSearch | R::ClearSearchHistory | R::ScreenAccess
                    )
                })
                .collect();
            visible.push(group("privacy", Some("settings-privacy"), privacy));
            // Backup and sync stays open; the settings file, the command line and
            // troubleshooting are rare, so they wait under More options.
            let (backup, rare): (Vec<_>, Vec<_>) = groups(Advanced, platform)
                .into_iter()
                .filter(|group| matches!(group.id, "backup" | "file" | "troubleshooting"))
                .partition(|group| group.id == "backup");
            visible.extend(backup);
            let rare = rare.into_iter().flat_map(|group| group.rows).collect();
            visible.push(group("more", Some("settings-more"), rare));
        }
        // General's own shortcut row opens Ibis; Shortcuts keeps the picker's keys.
        Shortcuts => visible.retain(|group| group.id != "opening"),
        Libraries => {
            // The Mac offers Spotlight per library elsewhere; Windows and GNOME keep system search here.
            if mac {
                for group in &mut visible {
                    group.rows.retain(|row| row.id != R::SearchLibrary);
                }
            }
            if let Some(source) = visible.first_mut() {
                source.rows.push(row(Preference::OnlineActions));
            }
            visible.insert(
                1,
                group(
                    "online",
                    Some("settings-online-services"),
                    vec![online_services_row(), unpaywall_email_row()],
                ),
            );
        }
        Citing => {
            let mut behaviour = picker("behaviour");
            let more = picker("more").map(|group| group.rows).unwrap_or_default();
            let (peek, more): (Vec<_>, Vec<_>) = more.into_iter().partition(|row| row.id == R::PreviewPanel);
            if let Some(behaviour) = &mut behaviour {
                behaviour.rows.extend(peek);
            }
            let writing = groups(Connections, platform)
                .into_iter()
                .filter(|group| group.id == "writing");
            let at = visible
                .iter()
                .position(|group| group.id == "more")
                .unwrap_or(visible.len());
            visible.splice(at..at, picker("row-fields").into_iter().chain(behaviour).chain(writing));
            if let Some(group) = visible.iter_mut().find(|group| group.id == "more") {
                group.rows.extend(more);
            }
        }
        Ai => {
            if let Some(apps) = visible.first_mut() {
                apps.rows.insert(
                    0,
                    Row {
                        help: "settings-pause-ai-line",
                        ..action(
                            R::PauseAi,
                            "settings-pause-ai",
                            "settings-permission-ai-line",
                            "settings-pause-ai",
                            Action::PauseAi,
                        )
                    },
                );
                apps.rows.extend(permission(R::AiPermission));
            }
        }
        About => {
            for group in &mut visible {
                group.rows.retain(|row| row.id != R::AboutUpdates);
            }
        }
        Picker | Connections | Advanced | Permissions | Online | Doi | Retractions | Links => {
            return Vec::new();
        }
        _ => {}
    }
    visible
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
        onboarding.title,
        onboarding.zotero,
        onboarding.zotero_web,
        onboarding.zotero_web_line,
        onboarding.file,
        onboarding.sample,
        onboarding.create,
        onboarding.zotero_found,
        onboarding.zotero_opening,
        onboarding.change,
        onboarding.open,
        onboarding.done,
        onboarding.create,
        onboarding.office_button,
        "settings-welcome-practice-prompt",
        "settings-welcome-filename",
        "settings-doi-field",
        "settings-doi-lookup",
        "settings-doi-enable",
        "settings-import-button",
        "settings-export-button",
        "settings-licence-no-text",
        "settings-copy-key",
        "settings-resume-ai",
        "app-tray-help",
        "settings-pause-paste",
        "app-tray-help",
        "settings-resume-paste",
        "settings-tool-installed",
        "settings-app-remembered-format",
        "settings-install-cli-failed",
        "settings-reset-page-confirm",
        "settings-cancel",
        "picker-word-done",
        "picker-word-not-done",
        "settings-permission-screen-open",
        "settings-library-path",
        "settings-library-details",
        "settings-detail-refresh",
        "settings-tool-path-installed",
        "settings-custom-style-load",
        "settings-project-add",
        "settings-project-name",
        "settings-project-format",
        "settings-project-bibliography",
        "settings-project-append-bibliography",
        "settings-project-choose-bibliography",
        "settings-project-clear-bibliography",
        "settings-project-append",
        "import-preflight-choose",
        "settings-project-remove",
        "settings-project-save",
        "onboarding-try-shortcut",
        "settings-open-failed",
        "settings-reset-page-line",
        "settings-page-reset-done",
        "settings-reset-row",
        "settings-copy-key",
        "settings-about-creator",
        "settings-licences-search",
        "settings-licences-empty",
        "settings-citation-style-default",
        "settings-format-default",
        "settings-app-formats-empty",
        "settings-zotero-profile-default",
        "settings-import-confirm",
        "settings-import-confirm-line",
        "settings-permission-editor-unavailable",
        "settings-welcome-setup",
        "settings-welcome-start",
        "settings-welcome-recommended",
        "settings-welcome-get-started",
        "settings-welcome-zotero-found",
        "settings-found-title",
        "settings-use-found",
        "settings-welcome-file-line",
        "settings-welcome-create-line",
        "settings-welcome-sample-line",
        "settings-welcome-shortcut-change",
        "settings-welcome-library-line",
        "settings-welcome-library-footer",
        "settings-welcome-office-footer",
        "settings-obsidian",
        "settings-obsidian-footer",
        "settings-obsidian-vault-off",
        "settings-obsidian-vault-on",
        "settings-obsidian-vault-outdated",
        "settings-obsidian-vault-disabled",
        "settings-obsidian-reopen",
        "settings-obsidian-failed",
        "settings-obsidian-update",
        "settings-obsidian-none",
        "settings-welcome-obsidian-more",
        "setup-open-without-shortcut",
        "about-fact-thoth",
        "about-fact-scarlet",
        "about-fact-bill",
        "about-fact-flight",
        "about-fact-label",
        "picker-search-placeholder",
        "onboarding-progress",
        "onboarding-back",
        "onboarding-next",
        "settings-welcome-shortcut-card-done",
        "settings-practice-done",
    ] {
        add(id)?;
    }
    for row in [&onboarding.library, &onboarding.shortcut] {
        row_words(row).into_iter().try_for_each(&mut add)?;
    }
    let recommended = &onboarding.recommended;
    for id in [recommended.title, recommended.line, recommended.extras_title] {
        add(id)?;
    }
    for row in recommended.rows.iter().chain(&recommended.extras) {
        row_words(row).into_iter().try_for_each(&mut add)?;
    }
    for step in &onboarding.steps {
        add(step.title)?;
        add(step.line)?;
    }
    for id in [
        onboarding.hello_found,
        onboarding.hello_note,
        onboarding.try_sentence,
        onboarding.try_open,
        onboarding.try_done_button,
        onboarding.writing_footer,
        onboarding.home,
        onboarding.finish,
    ] {
        add(id)?;
    }
    for tip in onboarding.moves.iter().chain(&onboarding.keep) {
        add(tip.title)?;
        add(tip.line)?;
    }
    for part in &onboarding.parts {
        add(part.title)?;
    }
    for fact in &onboarding.facts {
        add(fact.title)?;
        add(fact.line)?;
    }
    for id in onboarding.try_steps.iter().copied().chain([
        onboarding.try_step_button,
        onboarding.skip_practice,
        onboarding.ready_help,
    ]) {
        add(id)?;
    }
    for place in &onboarding.writing {
        add(place.title)?;
        place.line.into_iter().try_for_each(&mut add)?;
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

    #[test]
    fn google_docs_has_one_install_link_in_writing_on_every_system() {
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let mut found = rows(&declaration).filter(|row| row.id == RowId::ConnectionGoogleDocs);
            let row = found.next().unwrap();
            assert!(found.next().is_none());
            assert_eq!(declaration.words[row.label], "Google Docs");
            assert!(
                matches!(row.control, Control::Action { button } if declaration.words[button] == "Add to Google Docs")
            );
            assert!(matches!(row.binding, Binding::OpenLink { url } if url.starts_with("https://")));
        }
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
                .filter_map(|row| (row.target.is_none() && paste.contains(&row.capability)).then_some(row.id))
                .collect();
            match platform {
                Platform::MacOS => {
                    assert_eq!(paste_rows, [RowId::Paste, RowId::PasteAccess, RowId::GiveBackClipboard]);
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

    #[test]
    fn only_systems_that_cannot_record_the_shortcut_say_why_it_is_refused() {
        let shortcut = |platform| {
            let declaration = compile(platform, Language::English).unwrap();
            let row = rows(&declaration).find(|row| row.id == RowId::GeneralShortcut).unwrap();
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
        let schema = schemars::schema_for!(Preference);
        let mut expected: Vec<_> = schema.as_object().unwrap()["enum"].as_array().unwrap().clone();
        expected.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        let word_fields = serde_json::to_value(Preference::WordFields).unwrap();
        // The Mac takes the interface language from System Settings instead.
        let language = serde_json::to_value(Preference::InterfaceLanguage).unwrap();
        for platform in Platform::ALL {
            let expected: Vec<_> = expected
                .iter()
                .filter(|key| !matches!(platform, Platform::Linux) || *key != &word_fields)
                .filter(|key| !matches!(platform, Platform::MacOS) || *key != &language)
                .cloned()
                .collect();
            let mut declared: Vec<_> = PageId::ALL
                .into_iter()
                .flat_map(|page| groups(page, platform))
                .flat_map(|group| group.rows)
                .filter_map(|row| match row.binding {
                    Binding::Preference { key } => Some(serde_json::to_value(key).unwrap()),
                    Binding::Native { .. }
                    | Binding::OpenLink { .. }
                    | Binding::Action { .. }
                    | Binding::PickerKey { .. }
                    | Binding::AiApps => None,
                })
                .collect();
            declared.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            assert_eq!(declared, expected, "{platform:?}");
        }
    }

    #[test]
    fn every_pane_has_a_title_and_symbol_on_every_system() {
        for platform in Platform::ALL {
            for page in PageId::ALL {
                assert!(platform.text(Language::English, page_title(page)).is_ok(), "{page:?}");
                assert!(!symbol(page, platform).is_empty());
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
            }
        }
    }

    #[test]
    fn every_system_finds_the_same_rows_for_a_search() {
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            let first = |query: &str| declaration.search(query).first().map(|hit| hit.row);
            assert_eq!(first("Reload Library"), Some(RowId::ReloadLibrary), "{platform:?}");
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
    fn settings_and_welcome_keep_choices_on_every_system() {
        use std::collections::HashSet;
        for platform in Platform::ALL {
            let declaration = compile(platform, Language::English).unwrap();
            assert_eq!(
                declaration
                    .pages
                    .iter()
                    .filter(|page| page.parent.is_none())
                    .map(|page| page.id)
                    .collect::<Vec<_>>(),
                [
                    PageId::General,
                    PageId::Libraries,
                    PageId::Citing,
                    PageId::Shortcuts,
                    PageId::Ai,
                    PageId::About,
                ]
            );
            let row_ids: Vec<_> = rows(&declaration).map(|row| row.id).collect();
            {
                // Word (where the system has it) and Editors open from Citing.
                assert!(
                    declaration
                        .pages
                        .iter()
                        .filter(|page| matches!(page.id, PageId::Word | PageId::Editors))
                        .all(|page| page.parent == Some(PageId::Citing))
                );
                assert_eq!(
                    rows(&declaration)
                        .filter(|row| matches!(
                            row.binding,
                            Binding::Native {
                                key: Native::OpeningShortcut
                            }
                        ))
                        .count(),
                    1
                );
                assert!(declaration.pages.iter().all(|page| !matches!(
                    page.id,
                    PageId::Advanced
                        | PageId::Permissions
                        | PageId::Online
                        | PageId::Doi
                        | PageId::Retractions
                        | PageId::Links
                )));
            }
            let picker_keys = rows(&declaration)
                .filter_map(|row| match row.binding {
                    Binding::PickerKey { command } => Some(command),
                    _ => None,
                })
                .collect::<HashSet<_>>();
            let system = platform.system();
            let rebindable = crate::keys::COMMANDS
                .into_iter()
                .filter(|&command| crate::keys::rebindable(command, system))
                .collect::<HashSet<_>>();
            assert_eq!(picker_keys, rebindable, "{platform:?}");
            assert_eq!(declaration.search("greater-than")[0].page, PageId::Citing);
            let welcome = &declaration.onboarding;
            assert_eq!(welcome.library.id, RowId::Library);
            assert_eq!(welcome.shortcut.id, RowId::Shortcut);
            assert_eq!(
                row_ids.contains(&RowId::ShortcutPortal),
                matches!(platform, Platform::Linux)
            );
        }
    }

    #[test]
    fn settings_put_grants_and_diagnostics_with_their_pages() {
        for platform in Platform::ALL {
            let pages = platform_pages(platform);
            let page = |id| pages.iter().find(|page| page.id == id).unwrap();
            for (id, group_id) in [(PageId::General, "more"), (PageId::About, "links")] {
                let diagnostics = page(id)
                    .groups
                    .iter()
                    .flat_map(|group| group.rows.iter().map(move |row| (group, row)))
                    .filter(|(_, row)| {
                        matches!(
                            row.binding,
                            Binding::Action {
                                key: Action::CopyDiagnostics
                            }
                        )
                    })
                    .collect::<Vec<_>>();
                assert_eq!(diagnostics.len(), 1, "{platform:?} {id:?}");
                let (group, row) = diagnostics[0];
                assert_eq!(group.id, group_id);
                assert_eq!(group.collapsed, id == PageId::General);
                assert!(matches!(row.control, Control::Action { .. }));
            }

            let online = page(PageId::Libraries).groups[0].rows.last().unwrap();
            assert!(matches!(online.control, Control::Toggle { .. }));
            assert_eq!(online.help_line, "settings-permission-online-line");
            let editors = &page(PageId::Editors).groups[0].rows[0];
            assert!(matches!(editors.control, Control::EditorEndpoint));
            assert_eq!(editors.help_line, "settings-permission-editor-line");
            let ai = &page(PageId::Ai).groups[0].rows[0];
            assert!(matches!(
                ai.control,
                Control::Detail {
                    target: Detail::PauseAi {},
                    ..
                }
            ));
            assert_eq!(ai.help_line, "settings-permission-ai-line");
        }
    }

    #[test]
    fn welcome_is_seven_pages_in_three_parts_and_each_fits_its_budget() {
        for platform in Platform::ALL {
            let welcome = onboarding(platform);
            let parts = welcome.steps.iter().map(|step| step.part).collect::<Vec<_>>();
            let mut runs = parts.clone();
            runs.dedup();
            let named = welcome.parts.iter().map(|part| part.id).collect::<Vec<_>>();
            assert_eq!(
                runs, named,
                "{platform:?}: each part's pages sit together, in the header's order"
            );
            for step in &welcome.steps {
                // Only practice can be skipped; every other page has a default, so Continue works.
                assert_eq!(step.skippable, step.part == OnboardingPart::Practice, "{platform:?}");
                let rows = match step.id {
                    OnboardingStepId::Hello => welcome.facts.len(),
                    OnboardingStepId::Practice => welcome.try_steps.len(),
                    OnboardingStepId::Moves => welcome.moves.len(),
                    OnboardingStepId::Writing => welcome.writing.len(),
                    // The one switch, its rows, then the extras behind a row.
                    OnboardingStepId::Settings => welcome.recommended.rows.len() + 2,
                    OnboardingStepId::Ready => welcome.keep.len() + 1,
                    OnboardingStepId::Library => continue,
                };
                assert!(
                    rows <= usize::from(step.rows),
                    "{platform:?} {:?} overflows its page",
                    step.id
                );
            }
            let add = welcome
                .moves
                .iter()
                .find(|tip| tip.command == PickerActionId::Toggle)
                .unwrap();
            let tab = crate::keys::Binding::parse(crate::keys::TYPED_ADD)
                .unwrap()
                .label(platform.system());
            assert_eq!(
                add.keys.as_deref(),
                Some(tab.as_str()),
                "{platform:?}: Welcome teaches the add key"
            );
            assert!(
                welcome
                    .recommended
                    .rows
                    .iter()
                    .all(|row| platform.supports(row.capability))
            );
        }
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
    fn help_is_one_list_in_one_order_on_every_system() {
        let order = |platform| help(platform).into_iter().map(|item| item.command).collect::<Vec<_>>();
        let everywhere = [
            HelpCommand::Welcome,
            HelpCommand::KeyboardShortcuts,
            HelpCommand::WhatsNew,
            HelpCommand::ReportProblem,
            HelpCommand::SuggestIdea,
            HelpCommand::CopyDiagnostics,
        ];
        for platform in Platform::ALL {
            let commands = order(platform);
            let shared: Vec<_> = commands
                .iter()
                .copied()
                .filter(|command| everywhere.contains(command))
                .collect();
            assert_eq!(shared, everywhere, "{platform:?}");
            let declaration = compile(platform, Language::default()).unwrap();
            for item in &declaration.help {
                assert!(declaration.words.contains_key(item.label), "{}", item.label);
            }
        }
        assert!(order(Platform::MacOS).contains(&HelpCommand::Demo));
        assert!(!order(Platform::MacOS).contains(&HelpCommand::About));
        assert!(order(Platform::Windows).contains(&HelpCommand::About));
    }
    #[test]
    fn the_status_menu_is_one_order_on_every_system() {
        use StatusCommand::*;
        // Every place, in the one order. A system may leave a place out
        // (fixtures/parity-gaps.txt lists each) but never moves one.
        let full = [
            Open,
            SearchFromScreen,
            IbisWindow,
            AddReference,
            RecentCitations,
            Library,
            ReviewAiAdditions,
            UndoProjectAppend,
            PasteAccess,
            AiAccess,
            Settings,
            Update,
            Help,
            Quit,
        ];
        let everywhere = [
            Open,
            SearchFromScreen,
            IbisWindow,
            RecentCitations,
            Library,
            ReviewAiAdditions,
            AiAccess,
            Settings,
            Help,
            Quit,
        ];
        for platform in Platform::ALL {
            let items = status_menu(platform);
            let commands: Vec<_> = items.iter().map(|item| item.command).collect();
            let declared: Vec<_> = full
                .iter()
                .copied()
                .filter(|command| commands.contains(command))
                .collect();
            assert_eq!(declared, commands, "{platform:?}");
            assert!(
                everywhere.iter().all(|command| commands.contains(command)),
                "{platform:?}"
            );
            assert!(!items[0].group_start);
            assert!(
                items
                    .iter()
                    .filter(|item| item.command == Help || item.command == Quit)
                    .all(|item| item.group_start)
            );
        }
    }
}

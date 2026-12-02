//! The retiring desktop's layout and the Settings rows only it exposes.
use super::{DEFAULTS, Preference};
use crate::outputs;
use crate::settings::{Accent, InterfaceLanguage, PickerPlacement};
use ibis_core::contract::settings::{Appearance, Density, OptionLabel};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Layout {
    pages: &'static [&'static str],
    rows: Vec<Row>,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum Control {
    Switch,
    Documents,
    Keys,
    Appearance,
    Menu,
    Choice,
    ShortcutRecorder,
}

use Control::{Appearance as AppearancePictures, Choice, Documents, Keys, Menu, ShortcutRecorder, Switch};

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Capability {
    Always,
    MenuBar,
    NativePaste,
}

use Capability::{Always, MenuBar, NativePaste};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: &'static str,
    page: &'static str,
    label: &'static str,
    description: &'static str,
    capability: Capability,
    #[serde(skip_serializing_if = "Option::is_none")]
    control: Option<Control>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preference: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    native: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keywords: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    section: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    options: Vec<OptionValue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionValue {
    value: Value,
    label: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    current_only: bool,
}

fn option(value: impl Serialize, label: &'static str) -> OptionValue {
    OptionValue {
        value: serde_json::json!(value),
        label,
        current_only: false,
    }
}

fn current_only(value: &'static str, label: &'static str) -> OptionValue {
    OptionValue {
        current_only: true,
        ..option(value, label)
    }
}

fn row(
    id: &'static str,
    page: &'static str,
    label: &'static str,
    description: &'static str,
    capability: Capability,
) -> Row {
    Row {
        id,
        page,
        label,
        description,
        capability,
        control: None,
        preference: None,
        native: None,
        default: None,
        group: None,
        keywords: None,
        section: None,
        note: None,
        options: Vec::new(),
    }
}

fn shared(id: &'static str, page: &'static str, preference: Preference, capability: Capability) -> Row {
    let shared = super::row(preference);
    Row {
        keywords: shared.search_words.first().copied(),
        ..row(id, page, shared.label, shared.help, capability)
    }
}

impl Row {
    fn preference(mut self, key: &'static str, control: Control, default: impl Serialize) -> Self {
        self.preference = Some(key);
        self.control = Some(control);
        self.default = Some(serde_json::json!(default));
        self
    }

    fn native(mut self, control: Control, default: impl Serialize) -> Self {
        self.native = Some(self.id);
        self.control = Some(control);
        self.default = Some(serde_json::json!(default));
        self
    }

    fn group(mut self, title: &'static str) -> Self {
        self.group = Some(title);
        self
    }

    fn section(mut self, id: &'static str) -> Self {
        self.section = Some(id);
        self
    }

    fn keywords(mut self, id: &'static str) -> Self {
        self.keywords = Some(id);
        self
    }

    fn note(mut self, id: &'static str) -> Self {
        self.note = Some(id);
        self
    }

    fn options(mut self, options: Vec<OptionValue>) -> Self {
        self.options = options;
        self
    }

    fn choices(self, options: &[OptionLabel]) -> Self {
        self.options(options.iter().map(|choice| option(choice.id, choice.label)).collect())
    }
}

const PAGES: &[&str] = &["general", "look", "citations", "ai-apps", "shortcuts", "about"];

pub fn layout() -> Layout {
    let rows = vec![
        row(
            "open-shortcut",
            "general",
            "shortcuts-open",
            "shortcuts-description",
            Always,
        )
        .native(ShortcutRecorder, "CmdOrCtrl+Shift+Y")
        .group("general-behavior-title")
        .keywords("settings-shortcut-words"),
        row(
            "login",
            "general",
            "general-login-label",
            "general-login-description",
            Always,
        )
        .native(Switch, false)
        .group("general-behavior-title")
        .keywords("settings-startup-words"),
        row(
            "menu-bar",
            "general",
            "general-menu-bar-label",
            "general-menu-bar-description",
            MenuBar,
        )
        .preference("menu_bar", Switch, DEFAULTS.menu_bar)
        .group("general-behavior-title"),
        row(
            "picker-placement",
            "general",
            "general-placement",
            "general-placement-description",
            Always,
        )
        .preference("picker_placement", Menu, PickerPlacement::default())
        .group("general-behavior-title")
        .keywords("general-placement-words")
        .options(vec![
            option("centre", "general-placement-centre"),
            option("top-left", "general-placement-top-left"),
            option("top-right", "general-placement-top-right"),
            option("bottom-left", "general-placement-bottom-left"),
            option("bottom-right", "general-placement-bottom-right"),
        ]),
        row(
            "small-surprises",
            "general",
            "general-small-surprises-label",
            "general-small-surprises-description",
            Always,
        )
        .preference("small_surprises", Switch, DEFAULTS.small_surprises)
        .group("general-behavior-title")
        .keywords("settings-surprises-words"),
        shared("paste-label", "general", Preference::Paste, NativePaste)
            .preference("paste", Switch, DEFAULTS.paste)
            .group("general-paste-title")
            .section("paste"),
        row(
            "interface-language",
            "general",
            "general-language",
            "general-language-description",
            Always,
        )
        .preference("interface_language", Menu, InterfaceLanguage::default())
        .group("general-behavior-title")
        .keywords("general-language-words")
        .options(vec![
            option("system", "general-language-system"),
            option("en-US", "language-english"),
            option("de", "language-german"),
            option("ar", "language-arabic"),
        ]),
        row(
            "backup-settings",
            "general",
            "backup-label",
            "backup-description",
            Always,
        )
        .keywords("backup-words"),
        row(
            "restore-settings",
            "general",
            "restore-label",
            "restore-description",
            Always,
        )
        .keywords("backup-words"),
        row(
            "open-settings-file",
            "general",
            "settings-open-file",
            "settings-file-description",
            Always,
        )
        .group("settings-advanced-title"),
        shared("appearance", "look", Preference::Appearance, Always)
            .preference("appearance", AppearancePictures, Appearance::DEFAULT.id())
            .choices(Appearance::OPTIONS),
        row("accent", "look", "look-accent", "look-accent-description", Always)
            .preference("accent", Choice, Accent::default())
            .keywords("look-accent-words")
            .options(vec![
                option("system", "look-accent-system"),
                option("ibis", "look-accent-ibis"),
            ]),
        row("rows", "look", "general-rows", "general-rows-description", Always)
            .preference("density", Choice, Density::DEFAULT.id())
            .choices(Density::OPTIONS),
        row(
            "window-size",
            "look",
            "look-window-size",
            "look-window-size-description",
            Always,
        )
        .native(Choice, "medium")
        .note("look-window-custom-note")
        .keywords("look-window-large")
        .options(vec![
            option("small", "look-window-small"),
            option("medium", "look-window-medium"),
            option("large", "look-window-large"),
            current_only("custom", "look-window-custom"),
        ]),
        row(
            "text-size",
            "look",
            "look-text-size",
            "look-text-size-description",
            Always,
        )
        .preference("larger_text", Choice, DEFAULTS.larger_text)
        .options(vec![
            option(false, "look-default-text"),
            option(true, "look-larger-text"),
        ]),
        row(
            "default-key-format",
            "citations",
            "citations-keys",
            "citations-keys-description",
            Always,
        )
        .preference("key_output", Keys, outputs::DEFAULT),
        row(
            "default-format",
            "citations",
            "citations-documents",
            "citations-default-description",
            Always,
        )
        .preference("output", Documents, outputs::DEFAULT_STYLE),
        row(
            "recent-citations",
            "citations",
            "citations-recent",
            "citations-recent-description",
            Always,
        )
        .preference("recent_citations", Switch, DEFAULTS.recent_citations)
        .keywords("citations-recent-words"),
        row(
            "editor-endpoint",
            "citations",
            "citations-editor",
            "citations-editor-description",
            Always,
        )
        .native(Switch, false)
        .keywords("citations-editor-words"),
        row(
            "cli-command",
            "ai-apps",
            "command-install",
            "command-install-description",
            Always,
        )
        .group("ai-apps-command-line")
        .keywords("command-words"),
        row("agent-apps", "ai-apps", "ai-apps-group", "ai-apps-description", Always).keywords("ai-apps-words"),
        row(
            "attachment-text",
            "ai-apps",
            "attachment-text-label",
            "attachment-text-description",
            Always,
        )
        .keywords("attachment-text-words"),
        row(
            "proposed-changes",
            "ai-apps",
            "proposals-title",
            "proposals-description",
            Always,
        )
        .keywords("proposals-words"),
        row(
            "automatic",
            "about",
            "about-automatic",
            "about-automatic-description",
            Always,
        )
        .native(Switch, false)
        .group("about-updates"),
        row(
            "about-ibis",
            "about",
            "settings-about",
            "settings-about-description",
            Always,
        )
        .keywords("delight-about-words"),
        row(
            "check-updates",
            "about",
            "about-check-label",
            "about-check-description",
            Always,
        )
        .keywords("about-check"),
    ];
    Layout { pages: PAGES, rows }
}

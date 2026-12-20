//! Keyboard bindings. One grammar serves the opening shortcut and every
//! picker command: modifiers in the order `Control`, `Alt`, `Shift`,
//! `Command`, then one key, joined by `+`, such as `Control+Shift+y`.
//! Letters are lower case; `Alt` is the Option key on a Mac and `Command` is
//! the Mac's ⌘ (Windows and Linux bind no Super or Windows key).
//!
//! Each command has default keys on each system: the first is the one a
//! person may change, the rest are fixed aliases such as F5 for Reload. The
//! engine refuses a custom key that another Ibis key or the system already
//! uses, so every shell can register the effective keys as they arrive.
//! Shells receive each key as a [`PickerKeyChord`], never as text to split.

use ibis_core::contract::picker::{
    KeyModifier as Modifier, PickerActionId, PickerIntent, PickerKeyChord, PickerRowAction, PickerSort,
};
use ibis_core::contract::settings::SettingsRowId;
use ibis_core::destination::System;
use std::collections::BTreeMap;
use std::fmt;

/// Modifiers in the order a binding is written.
const MODIFIERS: [Modifier; 4] = [Modifier::Control, Modifier::Alt, Modifier::Shift, Modifier::Command];

const fn modifier_name(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Control => "Control",
        Modifier::Alt => "Alt",
        Modifier::Shift => "Shift",
        Modifier::Command => "Command",
    }
}

fn modifier(name: &str) -> Option<Modifier> {
    Some(match name.to_ascii_lowercase().as_str() {
        "control" | "ctrl" => Modifier::Control,
        "alt" | "option" => Modifier::Alt,
        "shift" => Modifier::Shift,
        "command" | "cmd" => Modifier::Command,
        _ => return None,
    })
}

/// Keys named by a word rather than the character they type.
const NAMED: &[&str] = &[
    "Return",
    "Tab",
    "Escape",
    "Backspace",
    "Delete",
    "Space",
    "Up",
    "Down",
    "Left",
    "Right",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];

/// One key with its modifiers, as written in settings and sent to shells.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Binding {
    modifiers: Vec<Modifier>,
    key: String,
}

impl Binding {
    /// Read a binding in any case and modifier order; `None` when it is not one key.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        // `Control++` is Control and the plus key.
        if text.ends_with("++") {
            parts.truncate(parts.len() - 2);
            parts.push("+");
        }
        let key = parts.pop().filter(|key| !key.is_empty())?;
        let mut modifiers = parts.into_iter().map(modifier).collect::<Option<Vec<_>>>()?;
        modifiers.sort();
        let count = modifiers.len();
        modifiers.dedup();
        if modifiers.len() != count {
            return None;
        }
        let key = key_name(key)?;
        // A symbol already says whether Shift made it: Shift and = type +, read as Control++.
        if key.len() == 1 && key.chars().all(|character| character.is_ascii_punctuation()) {
            modifiers.retain(|modifier| *modifier != Modifier::Shift);
        }
        Some(Self { modifiers, key })
    }

    fn has(&self, modifier: Modifier) -> bool {
        self.modifiers.contains(&modifier)
    }

    /// The key as the contract carries it to shells.
    pub fn chord(&self) -> PickerKeyChord {
        PickerKeyChord {
            modifiers: MODIFIERS.into_iter().filter(|modifier| self.has(*modifier)).collect(),
            key: self.key.clone(),
        }
    }

    fn is_function_key(&self) -> bool {
        self.key
            .strip_prefix('F')
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=24).contains(&number))
    }

    /// The key as written in a tip on this desktop.
    pub(crate) fn label(&self, system: System) -> String {
        let mut label = String::new();
        for modifier in &self.modifiers {
            label.push_str(match (system, modifier) {
                (System::Macos, Modifier::Control) => "⌃",
                (System::Macos, Modifier::Alt) => "⌥",
                (System::Macos, Modifier::Shift) => "⇧",
                (System::Macos, Modifier::Command) => "⌘",
                (_, Modifier::Control) => "Ctrl+",
                (_, Modifier::Alt) => "Alt+",
                (_, Modifier::Shift) => "Shift+",
                (System::Windows, Modifier::Command) => "Win+",
                (_, Modifier::Command) => "Super+",
            });
        }
        let key = match (system, self.key.as_str()) {
            (System::Macos, "Return") => "↩",
            (System::Macos, "Tab") => "⇥",
            (_, "Return") => "Enter",
            (_, "Escape") => "Esc",
            _ => return label + &self.key.to_uppercase(),
        };
        label.push_str(key);
        label
    }
}

impl From<&PickerKeyChord> for Binding {
    fn from(chord: &PickerKeyChord) -> Self {
        let mut modifiers = chord.modifiers.clone();
        modifiers.sort();
        modifiers.dedup();
        Self {
            modifiers,
            key: chord.key.clone(),
        }
    }
}

impl fmt::Display for Binding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for modifier in MODIFIERS.into_iter().filter(|modifier| self.has(*modifier)) {
            write!(formatter, "{}+", modifier_name(modifier))?;
        }
        formatter.write_str(&self.key)
    }
}

fn key_name(key: &str) -> Option<String> {
    let aliases = [
        ("enter", "Return"),
        ("esc", "Escape"),
        ("del", "Delete"),
        ("plus", "+"),
        ("minus", "-"),
    ];
    let lower = key.to_ascii_lowercase();
    if let Some((_, name)) = aliases.iter().find(|(alias, _)| *alias == lower) {
        return Some((*name).to_owned());
    }
    if let Some(name) = NAMED.iter().find(|name| name.eq_ignore_ascii_case(key)) {
        return Some((*name).to_owned());
    }
    if let Some(number) = lower.strip_prefix('f').and_then(|number| number.parse::<u8>().ok())
        && (1..=24).contains(&number)
    {
        return Some(format!("F{number}"));
    }
    let mut chars = key.chars();
    let character = chars.next()?;
    (chars.next().is_none() && (character.is_ascii_alphanumeric() || character.is_ascii_punctuation()))
        .then(|| character.to_ascii_lowercase().to_string())
}

/// What a shortcut row changes: the opening shortcut or one picker command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Open,
    Command(PickerActionId),
}

/// Tab adds the pending references and clears the search on every system
/// and in the Word pane. With nothing typed, Tab moves on.
pub const TYPED_ADD: &str = "Tab";

/// Preview keys are scoped to the PDF window or its Peek. The same chord
/// can keep its existing meaning in the picker's search field.
pub(crate) fn preview_shortcuts() -> Vec<crate::preview::contract::PreviewShortcut> {
    preview_shortcuts_for(crate::SYSTEM)
}

pub(crate) fn preview_shortcuts_for(system: System) -> Vec<crate::preview::contract::PreviewShortcut> {
    let main = if system == System::Macos { "Command" } else { "Control" };
    let rows = [
        ("open-preview", "preview-open", format!("{main}+Return")),
        ("find", "preview-find", format!("{main}+f")),
        ("next-match", "preview-next-match", "F3".to_owned()),
        ("previous-match", "preview-previous-match", "Shift+F3".to_owned()),
        (
            "go-to-page",
            "preview-go-to-page",
            if system == System::Macos {
                "Alt+Command+g".to_owned()
            } else {
                "Control+g".to_owned()
            },
        ),
        ("zoom-in", "preview-zoom-in", format!("{main}++")),
        ("zoom-out", "preview-zoom-out", format!("{main}+-")),
        ("zoom-reset", "preview-zoom-reset", format!("{main}+0")),
        ("cite-page", "preview-cite-page", format!("{main}+Return")),
        (
            "cite-through-page",
            "preview-cite-through-page",
            format!("{main}+Shift+Return"),
        ),
        (
            "sidebar",
            "preview-sidebar",
            if system == System::Macos {
                "Alt+Command+2".to_owned()
            } else {
                "Control+2".to_owned()
            },
        ),
        ("back", "preview-back", "Alt+Left".to_owned()),
        ("forward", "preview-forward", "Alt+Right".to_owned()),
    ];
    rows.into_iter()
        .filter_map(|(id, title, binding)| {
            let binding = Binding::parse(&binding)?;
            Some(crate::preview::contract::PreviewShortcut {
                id: id.to_owned(),
                title: crate::catalogue::text(title, None, &[]).unwrap_or_default(),
                key: binding.chord(),
                label: binding.label(system),
            })
        })
        .collect()
}

/// Each command's default keys on one system, primary first. A command
/// with no keys there is reached from the Actions menu or a button.
pub fn defaults(command: PickerActionId, system: System) -> &'static [&'static str] {
    use PickerActionId::*;
    let mac = system == System::Macos;
    let linux = system == System::Linux;
    match command {
        FocusFooter => &["Shift+Tab"],
        Toggle => &["Shift+Return"],
        Deliver => &["Return"],
        Copy if mac => &["Alt+Return"],
        Copy if system == System::Windows || linux => &["Control+Shift+c", "Alt+Return"],
        Copy => &["Control+Shift+c"],
        Page if mac => &["Command+l"],
        Page => &["Control+l"],
        CitationDetails if mac => &["Command+i"],
        AddReference if mac => &["Command+n"],
        Peek if mac => &["Command+y"],
        Peek if linux => &["Alt+p", "Control+i", "F9"],
        Peek => &["Alt+p", "Control+i"],
        QuickLookPdf if mac => &["Alt+Command+y"],
        DeliverBibliography if mac => &["Command+Return"],
        ReopenLast if mac => &["Command+e"],
        ReopenLast => &["Control+e"],
        RowMenu => &["Shift+F10"],
        Format if mac => &["Shift+Command+f"],
        Format => &["Control+Shift+f"],
        Undo if mac => &["Command+z"],
        Undo => &["Control+z"],
        Redo if mac => &["Shift+Command+z"],
        Redo if linux => &["Control+Shift+z"],
        Redo => &["Control+y"],
        ClearSearch if mac => &["Control+Backspace"],
        ClearSearch => &["Escape"],
        SearchFromScreen if mac => &["Shift+Command+s"],
        SearchFromScreen => &["Control+Shift+s"],
        RespondToNotice if mac => &["Alt+Command+Return"],
        DismissNotice if mac => &["Alt+Command+Backspace"],
        LocateLibrary if mac => &["Alt+Command+o"],
        OpenSource if mac => &["Command+o"],
        OpenSource => &["Control+o"],
        ChooseLibrary if mac => &["Shift+Command+o"],
        ChooseLibrary => &["Control+Shift+o"],
        Reload if mac => &["Command+r"],
        Reload => &["Control+r", "F5"],
        LargerText if mac => &["Command+="],
        LargerText => &["Control+=", "Control++"],
        SmallerText if mac => &["Command+-"],
        SmallerText => &["Control+-"],
        ResetTextSize if mac => &["Command+0"],
        ResetTextSize => &["Control+0"],
        Settings if mac => &["Command+,"],
        Settings => &["Control+,"],
        Actions if mac => &["Command+k"],
        Actions => &["Control+k"],
        KeyboardHelp if mac => &["Command+/"],
        // GNOME's own shortcut for an app's Keyboard Shortcuts window.
        KeyboardHelp if linux => &["Control+?"],
        KeyboardHelp => &["Control+/"],
        // The Ibis window's key, which GNOME also binds for the whole app.
        OpenIbisWindow if !mac => &["Control+Shift+l"],
        WhyFormat | RespondToNotice | DismissNotice | AllowPaste | AllowFileAccess | LocateLibrary | KeepOrder
        | StartOver | Library | Practice | OpenReference | OpenAtPage | RevealInZotero | LookupOnline
        | EnableOnlineLookup | RetractionCheck | FindFreeCopy | DeadLinkCheck | ArchiveLink | SaveArchiveLink
        | AddLookupBibtex | AddLookupZotero | UndoLookup | CopyOnlineResult | WordBibliography | WordRefresh
        | WordRestyle | OpenIbisWindow | ShareReferences | LargerPicker | QuickLookPdf | DeliverBibliography
        | CitationDetails | SortRelevance | SortYear | SortDateAdded | AddReference | CitedSinceOpening | KeepOpen
        | ResetPosition | VerifyCitations | ReferenceList => &[],
    }
}

/// The opening shortcut on each system. Linux's desktop portal owns it, so
/// this is only the suggestion Ibis makes there.
pub const fn open_default(system: System) -> &'static str {
    match system {
        System::Macos => "Shift+Command+y",
        _ => "Control+Shift+y",
    }
}

/// Bind the request once, for buttons, shortcuts and palette rows alike.
/// Native operations and commands needing the owning connection stay with their executor.
pub fn intent(
    id: PickerActionId,
    selected: Option<&ibis_core::contract::ItemRef>,
    keep_order: bool,
) -> Option<PickerIntent> {
    use PickerActionId::*;
    use PickerIntent as Intent;
    Some(match id {
        Toggle => Intent::Toggle {
            item: selected?.clone(),
        },
        QuickLookPdf => Intent::RowAction {
            item: selected?.clone(),
            action: PickerRowAction::QuickLookPdf,
        },
        Undo => Intent::Undo,
        Redo => Intent::Redo,
        KeepOrder => Intent::KeepOrder { on: !keep_order },
        StartOver => Intent::StartOver,
        ClearSearch => Intent::ClearSearch,
        LargerPicker => Intent::ToggleLargerPicker {},
        SortRelevance => Intent::Sort {
            sort: PickerSort::Relevance,
        },
        SortYear => Intent::Sort { sort: PickerSort::Year },
        SortDateAdded => Intent::Sort {
            sort: PickerSort::DateAdded,
        },
        command if PickerActionId::ONLINE.contains(&command) && command != CopyOnlineResult => {
            Intent::Online { command }
        }
        _ => return None,
    })
}

/// Catalogue keys for the command and its presentations.
pub(crate) struct ActionWords {
    pub label: &'static str,
    pub short_label: &'static str,
    pub description: &'static str,
    pub accessible_name: &'static str,
}

pub(crate) const fn words(command: PickerActionId) -> ActionWords {
    use PickerActionId::*;
    use ibis_core::contract::picker::PickerFix;
    let label = match command {
        FocusFooter => "picker-native-focus-footer",
        Toggle => "key-add-to-citation",
        Page => "picker-native-edit-page",
        CitationDetails => "picker-citation-details",
        AddReference => "picker-add-reference",
        CitedSinceOpening => "picker-cited-since-opening",
        KeepOpen => "picker-keep-open",
        ResetPosition => "picker-native-reset-position",
        SortRelevance => "picker-sort-by-relevance",
        SortYear => "picker-sort-by-year",
        SortDateAdded => "picker-sort-by-date-added",
        Peek => "palette-peek",
        QuickLookPdf => "picker-row-quick-look-pdf",
        Format => PickerFix::ChooseFormat.label_id(),
        WhyFormat => "picker-why-format",
        KeepOrder => "picker-keep-my-order",
        Undo => "picker-undo",
        Redo => "picker-native-redo",
        StartOver => "picker-native-start-over",
        ReopenLast => "picker-reopen-last",
        RowMenu => "picker-row-menu",
        ClearSearch => PickerFix::ClearSearch.label_id(),
        SearchFromScreen => "picker-native-search-from-screen",
        RespondToNotice => "settings-key-notice-action",
        DismissNotice => "picker-native-notice-dismiss",
        AllowPaste => PickerFix::AllowPaste.label_id(),
        AllowFileAccess => PickerFix::AllowFileAccess.label_id(),
        Library => "picker-library-region",
        OpenIbisWindow => "home-open",
        ShareReferences => "home-share-references",
        VerifyCitations => "verify-command",
        OpenSource => "picker-native-open-source",
        OpenReference => "palette-open-reference",
        OpenAtPage => "palette-open-at-page",
        RevealInZotero => "palette-reveal-in-zotero",
        LocateLibrary => PickerFix::LocateLibrary.label_id(),
        ChooseLibrary => PickerFix::ChooseLibrary.label_id(),
        Reload => PickerFix::ReloadLibrary.label_id(),
        LargerText => "picker-native-text-larger",
        SmallerText => "picker-native-text-smaller",
        ResetTextSize => "picker-native-text-reset",
        Settings => "app-tray-settings",
        Actions => "palette-actions-title",
        KeyboardHelp => "picker-keyboard-help",
        LargerPicker => "picker-larger-picker",
        Copy => "picker-native-copy-citation",
        DeliverBibliography => "picker-deliver-entry",
        Deliver => "settings-key-deliver",
        ReferenceList => "picker-native-paste-reference-list",
        Practice => "setup-samples",
        LookupOnline => "picker-online-lookup",
        EnableOnlineLookup => "picker-online-enable-lookup",
        RetractionCheck => "picker-online-retraction",
        FindFreeCopy => "picker-online-free-copy",
        DeadLinkCheck => "picker-online-dead-link",
        ArchiveLink => "picker-online-archive",
        SaveArchiveLink => "picker-online-save",
        AddLookupBibtex => "picker-online-bibtex",
        AddLookupZotero => "picker-online-zotero",
        UndoLookup => "picker-online-undo",
        CopyOnlineResult => "picker-online-copy",
        WordBibliography => "picker-word-bibliography",
        WordRefresh => "picker-word-refresh",
        WordRestyle => "picker-word-restyle",
    };
    ActionWords {
        label,
        short_label: match command {
            PickerActionId::Copy => "key-copy",
            _ => label,
        },
        description: label,
        accessible_name: label,
    }
}

pub const fn label_id(command: PickerActionId) -> &'static str {
    words(command).label
}

/// Whether the picker on `system` offers the command and can run it from a
/// key, so a key given to it does something there.
pub const fn available(command: PickerActionId, system: System) -> bool {
    use PickerActionId::*;
    let mac = matches!(system, System::Macos);
    let windows = matches!(system, System::Windows);
    match command {
        WordBibliography | WordRefresh | WordRestyle => windows || mac,
        // The highlighted row's own commands and a notice's buttons act on
        // what is in front of the person, so they keep their buttons only.
        Library | AllowPaste | AllowFileAccess | EnableOnlineLookup | AddLookupBibtex | AddLookupZotero
        | UndoLookup | OpenReference | OpenAtPage | RevealInZotero => false,
        _ => true,
    }
}

/// Whether Settings offers a shortcut editor for the command on `system`.
/// Return, Tab, Shift+Tab and the row menu key use their default bindings.
pub const fn rebindable(command: PickerActionId, system: System) -> bool {
    SettingsRowId::key(command).is_some() && available(command, system)
}

/// Why the engine refuses a custom key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not a key this grammar can name.
    Unreadable,
    /// Typing it would type text instead.
    NeedsModifier,
    /// The system, or text editing, already uses it.
    System,
    /// Another Ibis key already uses it.
    Taken(Target),
}

/// Combinations the system or text editing keeps on each system.
fn reserved(binding: &Binding, system: System) -> bool {
    let text = binding.to_string();
    match system {
        System::Macos => [
            "Command+q",
            "Command+w",
            "Command+h",
            "Command+m",
            "Command+Tab",
            "Command+Space",
            "Control+Space",
            "Command+c",
            "Command+v",
            "Command+x",
            "Command+a",
            "Command+Backspace",
            "Alt+Backspace",
            "Command+Left",
            "Command+Right",
            "Command+`",
            "Shift+Command+q",
            "Control+Command+q",
            "Control+Command+f",
            "Control+Command+Space",
            "Alt+Command+d",
            "Alt+Command+Escape",
            "Shift+Command+3",
            "Shift+Command+4",
            "Shift+Command+5",
            "Control+Up",
            "Control+Down",
            "Control+Left",
            "Control+Right",
        ]
        .contains(&text.as_str()),
        _ => {
            binding.has(Modifier::Command)
                || (binding.has(Modifier::Control) && binding.has(Modifier::Alt))
                || (system != System::Windows && text == "Control+y")
                || [
                    "Alt+Space",
                    "Alt+Tab",
                    "Alt+F4",
                    "Control+c",
                    "Control+v",
                    "Control+x",
                    "Control+a",
                    "Control+Backspace",
                    "Control+Delete",
                    "Control+Left",
                    "Control+Right",
                    "Control+Escape",
                    "Alt+Escape",
                    "Control+Shift+Escape",
                ]
                .contains(&text.as_str())
                // GNOME's run dialog, overview and window keys.
                || (system == System::Linux && ["Alt+F1", "Alt+F2", "Alt+F7", "Alt+F8", "Alt+F10", "Alt+`"].contains(&text.as_str()))
        }
    }
}

/// Every effective key on one system: the custom primary or the default,
/// then the fixed aliases.
pub fn effective(
    system: System,
    open: Option<&str>,
    custom: &BTreeMap<PickerActionId, String>,
) -> BTreeMap<Target, Vec<Binding>> {
    let mut keys = BTreeMap::new();
    let open = open
        .and_then(Binding::parse)
        .or_else(|| Binding::parse(open_default(system)));
    keys.insert(Target::Open, open.into_iter().collect());
    for command in COMMANDS {
        let defaults = defaults(command, system);
        let primary = custom
            .get(&command)
            .filter(|_| rebindable(command, system))
            .and_then(|key| Binding::parse(key))
            .or_else(|| defaults.first().and_then(|key| Binding::parse(key)));
        let aliases = defaults.iter().skip(1).filter_map(|key| Binding::parse(key));
        keys.insert(Target::Command(command), primary.into_iter().chain(aliases).collect());
    }
    keys
}

/// Check a custom key for `target` against the system and every other
/// effective key; the accepted key comes back in its written form.
pub fn check(
    target: Target,
    key: &str,
    system: System,
    open: Option<&str>,
    custom: &BTreeMap<PickerActionId, String>,
) -> Result<String, Refusal> {
    let binding = Binding::parse(key).ok_or(Refusal::Unreadable)?;
    let typed = !binding.has(Modifier::Control) && !binding.has(Modifier::Alt) && !binding.has(Modifier::Command);
    if typed && !binding.is_function_key() {
        return Err(Refusal::NeedsModifier);
    }
    if reserved(&binding, system) {
        return Err(Refusal::System);
    }
    if let Some((other, _)) = effective(system, open, custom)
        .into_iter()
        .filter(|(other, _)| *other != target)
        .find(|(_, keys)| keys.contains(&binding))
    {
        return Err(Refusal::Taken(other));
    }
    Ok(binding.to_string())
}

/// Picker commands with default keys or a key a person may give them.
pub const COMMANDS: [PickerActionId; 54] = {
    use PickerActionId::*;
    [
        FocusFooter,
        Toggle,
        Page,
        CitationDetails,
        AddReference,
        Peek,
        QuickLookPdf,
        Format,
        WhyFormat,
        KeepOrder,
        Undo,
        Redo,
        StartOver,
        ReopenLast,
        DeliverBibliography,
        ReferenceList,
        RowMenu,
        ClearSearch,
        SearchFromScreen,
        RespondToNotice,
        DismissNotice,
        OpenSource,
        OpenIbisWindow,
        ShareReferences,
        VerifyCitations,
        LocateLibrary,
        ChooseLibrary,
        Reload,
        SortRelevance,
        SortYear,
        SortDateAdded,
        CitedSinceOpening,
        LargerText,
        SmallerText,
        ResetTextSize,
        LargerPicker,
        KeepOpen,
        ResetPosition,
        Settings,
        Actions,
        KeyboardHelp,
        Copy,
        Deliver,
        Practice,
        LookupOnline,
        RetractionCheck,
        FindFreeCopy,
        DeadLinkCheck,
        ArchiveLink,
        SaveArchiveLink,
        CopyOnlineResult,
        WordBibliography,
        WordRefresh,
        WordRestyle,
    ]
};

/// A key the navigation help names, with its modifiers.
type Navigation = (&'static [Modifier], &'static str);

/// Fixed navigation handled by the toolkit and the picker, alongside the
/// command bindings above. The context determines which keys do useful work.
/// The run `1–9` is no single key, so these are written as chords.
pub(crate) fn navigation_keys(palette: bool, mac: bool) -> &'static [(&'static str, &'static [Navigation])] {
    const UP_DOWN: &[Navigation] = &[(&[], "Up"), (&[], "Down")];
    const ESCAPE: &[Navigation] = &[(&[], "Escape")];
    if palette {
        &[
            ("picker-key-move", UP_DOWN),
            ("picker-key-run-action", &[(&[], "Return")]),
            ("picker-key-close", ESCAPE),
        ]
    } else if mac {
        &[
            ("picker-key-move", UP_DOWN),
            ("picker-key-next-control", &[(&[], "Tab")]),
            ("picker-key-close", ESCAPE),
            ("picker-key-remove-last", &[(&[], "Backspace")]),
            ("picker-key-move-token", &[(&[], "Left"), (&[], "Right")]),
            ("picker-key-deliver-by-number", &[(&[Modifier::Command], "1–9")]),
        ]
    } else {
        &[
            ("picker-key-move", UP_DOWN),
            ("picker-key-next-control", &[(&[], "Tab")]),
            ("picker-key-previous-control", &[(&[Modifier::Shift], "Tab")]),
            ("picker-key-close", ESCAPE),
            ("picker-key-deliver-by-number", &[(&[Modifier::Alt], "1–9")]),
        ]
    }
}

/// A navigation key as the contract carries it.
pub(crate) fn navigation_chord((modifiers, key): &Navigation) -> PickerKeyChord {
    PickerKeyChord {
        modifiers: modifiers.to_vec(),
        key: (*key).to_owned(),
    }
}

/// A command's default keys on one system, as the contract carries them.
pub fn default_chords(command: PickerActionId, system: System) -> Vec<PickerKeyChord> {
    defaults(command, system)
        .iter()
        .filter_map(|key| Binding::parse(key))
        .map(|binding| binding.chord())
        .collect()
}

/// Chords in the engine's written form, for tests that compare keys as text.
#[cfg(test)]
pub(crate) fn written(chords: &[PickerKeyChord]) -> Vec<String> {
    chords.iter().map(|chord| Binding::from(chord).to_string()).collect()
}

/// Each picker command's effective keys on one system.
pub fn picker_keys(
    system: System,
    open: Option<&str>,
    custom: &BTreeMap<PickerActionId, String>,
) -> BTreeMap<PickerActionId, Vec<Binding>> {
    effective(system, open, custom)
        .into_iter()
        .filter_map(|(target, keys)| match target {
            Target::Command(command) => Some((command, keys)),
            Target::Open => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEMS: [System; 3] = [System::Macos, System::Windows, System::Linux];

    #[test]
    fn a_binding_reads_in_any_case_and_order_and_writes_one_way() {
        for (written, canonical) in [
            ("command+shift+F", "Shift+Command+f"),
            ("Shift+Command+f", "Shift+Command+f"),
            ("ctrl+Shift+Y", "Control+Shift+y"),
            ("Option+Command+Return", "Alt+Command+Return"),
            ("Control+Enter", "Control+Return"),
            ("Control++", "Control++"),
            ("Control+Shift++", "Control++"),
            ("Shift+Command+?", "Command+?"),
            ("f5", "F5"),
        ] {
            let binding = Binding::parse(written).unwrap_or_else(|| panic!("{written}"));
            assert_eq!(binding.to_string(), canonical);
            assert_eq!(Binding::parse(canonical), Some(binding));
        }
        for unreadable in ["", "Control+", "Hyper+y", "Control+Control+y", "Control+yy"] {
            assert_eq!(Binding::parse(unreadable), None, "{unreadable}");
        }
    }

    #[test]
    fn every_key_reaches_shells_as_a_chord_that_writes_back_the_same() {
        use Modifier::{Alt, Command, Control, Shift};
        let chord = |modifiers: &[Modifier], key: &str| PickerKeyChord {
            modifiers: modifiers.to_vec(),
            key: key.to_owned(),
        };
        for (written, expected) in [
            ("Control++", chord(&[Control], "+")),
            ("Control+Shift++", chord(&[Control], "+")),
            ("command+shift+F", chord(&[Shift, Command], "f")),
            ("Option+Command+Return", chord(&[Alt, Command], "Return")),
            ("Shift+F10", chord(&[Shift], "F10")),
            ("Control+,", chord(&[Control], ",")),
        ] {
            let binding = Binding::parse(written).unwrap_or_else(|| panic!("{written}"));
            assert_eq!(binding.chord(), expected, "{written}");
            assert_eq!(Binding::from(&expected), binding, "{written}");
        }
        for system in SYSTEMS {
            for command in COMMANDS {
                let chords = default_chords(command, system);
                assert_eq!(chords.len(), defaults(command, system).len(), "{system:?} {command:?}");
                assert_eq!(written(&chords), defaults(command, system), "{system:?} {command:?}");
                for chord in &chords {
                    assert!(chord.modifiers.is_sorted(), "{system:?} {chord:?}");
                    assert!(chord.key == "+" || !chord.key.contains('+'), "{system:?} {chord:?}");
                }
            }
        }
    }

    /// Command names read as titles in menus, Commands and Settings >
    /// Shortcuts on every system: each word capitalised except short joining
    /// words, as Apple and Microsoft style them.
    #[test]
    fn every_command_name_is_a_title() {
        // Articles, joining words and prepositions of four letters or fewer (Apple's rule).
        const JOINING: [&str; 19] = [
            "a", "an", "the", "and", "but", "or", "nor", "for", "as", "at", "by", "from", "in", "into", "of", "on",
            "to", "via", "with",
        ];
        for command in COMMANDS {
            let name = crate::catalogue::say(None, label_id(command), &[]);
            let words: Vec<&str> = name
                .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’'))
                .filter(|word| !word.is_empty())
                .collect();
            for (index, word) in words.iter().enumerate() {
                let edge = index == 0 || index + 1 == words.len();
                let lower = word.chars().next().is_some_and(char::is_lowercase);
                assert!(
                    !lower || (!edge && JOINING.contains(word)),
                    "{command:?}: write “{name}” as a title"
                );
            }
        }
    }

    #[test]
    fn every_default_is_canonical_and_no_two_targets_share_a_key() {
        for system in SYSTEMS {
            assert_eq!(
                Binding::parse(open_default(system)).unwrap().to_string(),
                open_default(system)
            );
            let mut seen = BTreeMap::new();
            for (target, keys) in effective(system, None, &BTreeMap::new()) {
                for key in keys {
                    if let Some(other) = seen.insert(key.clone(), target) {
                        panic!("{system:?}: {key} is both {other:?} and {target:?}");
                    }
                }
            }
            for command in COMMANDS {
                for key in defaults(command, system) {
                    assert_eq!(Binding::parse(key).unwrap().to_string(), *key, "{system:?} {key}");
                    assert!(
                        !reserved(&Binding::parse(key).unwrap(), system),
                        "{system:?}: {key} is reserved"
                    );
                }
            }
        }
    }

    #[test]
    fn windows_and_linux_keep_ctrl_alt_super_and_the_window_menu() {
        for system in [System::Windows, System::Linux] {
            for key in ["Control+Alt+p", "Command+p", "Alt+Space", "Control+c"] {
                assert_eq!(
                    check(
                        Target::Command(PickerActionId::Peek),
                        key,
                        system,
                        None,
                        &BTreeMap::new()
                    ),
                    Err(Refusal::System),
                    "{system:?} {key}"
                );
            }
        }
        assert_eq!(
            check(
                Target::Command(PickerActionId::Peek),
                "Command+q",
                System::Macos,
                None,
                &BTreeMap::new()
            ),
            Err(Refusal::System)
        );
    }

    #[test]
    fn a_custom_key_must_be_free_and_need_a_modifier() {
        let none = BTreeMap::new();
        let peek = Target::Command(PickerActionId::Peek);
        assert_eq!(
            check(peek, "p", System::Windows, None, &none),
            Err(Refusal::NeedsModifier)
        );
        assert_eq!(
            check(peek, "Shift+p", System::Windows, None, &none),
            Err(Refusal::NeedsModifier)
        );
        assert_eq!(
            check(peek, "Control+r", System::Windows, None, &none),
            Err(Refusal::Taken(Target::Command(PickerActionId::Reload)))
        );
        // A fixed alias stays taken when its command's primary key changes.
        let moved = BTreeMap::from([(PickerActionId::Reload, "Control+Shift+r".to_owned())]);
        assert_eq!(
            check(peek, "Control+r", System::Windows, None, &moved),
            Ok("Control+r".into())
        );
        assert_eq!(
            check(peek, "F5", System::Windows, None, &moved),
            Err(Refusal::Taken(Target::Command(PickerActionId::Reload)))
        );
        assert_eq!(
            check(peek, "Control+Shift+y", System::Windows, None, &none),
            Err(Refusal::Taken(Target::Open))
        );
        assert_eq!(
            check(peek, "ctrl+shift+P", System::Windows, None, &none),
            Ok("Control+Shift+p".into())
        );
        assert_eq!(check(peek, "F8", System::Windows, None, &none), Ok("F8".into()));
        // A key is free for the target that already holds it.
        assert_eq!(check(peek, "Alt+p", System::Windows, None, &none), Ok("Alt+p".into()));
    }

    #[test]
    fn keys_that_move_or_deliver_keep_their_defaults() {
        let custom = BTreeMap::from([(PickerActionId::Deliver, "Control+d".to_owned())]);
        let keys = effective(System::Windows, None, &custom);
        assert_eq!(
            keys[&Target::Command(PickerActionId::Deliver)],
            [Binding::parse("Return").unwrap()]
        );
        assert!(keys[&Target::Command(PickerActionId::StartOver)].is_empty());
    }

    #[test]
    fn a_command_without_a_default_takes_a_key_where_its_system_runs_it() {
        use PickerActionId::*;
        for system in SYSTEMS {
            assert!(defaults(WhyFormat, system).is_empty());
            let custom = BTreeMap::from([(WhyFormat, "Control+Shift+w".to_owned())]);
            assert_eq!(
                check(
                    Target::Command(WhyFormat),
                    "Control+Shift+w",
                    system,
                    None,
                    &BTreeMap::new()
                ),
                Ok("Control+Shift+w".into()),
                "{system:?}"
            );
            assert_eq!(
                picker_keys(system, None, &custom)[&WhyFormat],
                [Binding::parse("Control+Shift+w").unwrap()],
                "{system:?}"
            );
            // A key given to one command is taken for every other.
            assert_eq!(
                check(Target::Command(Practice), "Control+Shift+w", system, None, &custom),
                Err(Refusal::Taken(Target::Command(WhyFormat)))
            );
            // Return, Tab and the row's own commands keep their keys or buttons.
            for fixed in [Deliver, Toggle, FocusFooter, RowMenu, OpenReference, AllowPaste] {
                assert!(!rebindable(fixed, system), "{system:?} {fixed:?}");
            }
        }
        // A key is offered only where the picker can run the command.
        assert!(rebindable(ResetPosition, System::Macos) && rebindable(ResetPosition, System::Linux));
        assert!(rebindable(WordRefresh, System::Windows) && rebindable(WordRefresh, System::Macos));
        assert!(!rebindable(WordRefresh, System::Linux));
        let reset = BTreeMap::from([(ResetPosition, "Control+Shift+w".to_owned())]);
        assert_eq!(picker_keys(System::Linux, None, &reset)[&ResetPosition].len(), 1);
        for command in [CitedSinceOpening, VerifyCitations] {
            let custom = BTreeMap::from([(command, "Control+Shift+w".to_owned())]);
            assert_eq!(picker_keys(System::Linux, None, &custom)[&command].len(), 1);
        }
    }

    #[test]
    fn each_system_keeps_the_keys_its_desktop_owns() {
        let none = BTreeMap::new();
        let peek = Target::Command(PickerActionId::Peek);
        for (system, keys) in [
            (
                System::Macos,
                &["Shift+Command+4", "Command+`", "Control+Left", "Control+Command+q"][..],
            ),
            (System::Windows, &["Control+Shift+Escape", "Alt+Escape", "Alt+Tab"][..]),
            (
                System::Linux,
                &["Alt+F2", "Alt+F1", "Alt+`", "Control+Shift+Escape"][..],
            ),
        ] {
            for key in keys {
                assert_eq!(
                    check(peek, key, system, None, &none),
                    Err(Refusal::System),
                    "{system:?} {key}"
                );
            }
        }
        // GNOME's run dialog key is free on Windows.
        assert_eq!(check(peek, "Alt+F2", System::Windows, None, &none), Ok("Alt+F2".into()));
    }
}

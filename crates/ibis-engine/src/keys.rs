//! Keyboard bindings. One grammar serves the opening shortcut and every
//! command of the picker, the Reader and the Ibis window: modifiers in the order `Control`, `Alt`, `Shift`,
//! `Command`, then one key, joined by `+`, such as `Control+Shift+y`.
//! Letters are lower case; `Alt` is the Option key on a Mac and `Command` is
//! the Mac's ⌘ (Windows and Linux bind no Super or Windows key).
//!
//! Each command has default keys on each system: the first is the one a
//! person may change, the rest are fixed aliases such as F5 for Reload. The
//! engine refuses a custom key that another Ibis key or the system already
//! uses, so every shell can register the effective keys as they arrive.
//! Shells receive each key as a [`PickerKeyChord`], never as text to split.

pub use crate::picker::commands::COMMANDS;
use crate::picker::commands::{Section, command};
use ibis_core::contract::home::{HomeCommand, HomeShortcut};
use ibis_core::contract::picker::{KeyModifier as Modifier, PickerActionId, PickerKeyChord};
use ibis_core::contract::preview::ReaderCommand;
use ibis_core::contract::settings::SettingsRowId;
use ibis_core::destination::System;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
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

/// A command with keys: in the picker, the Reader or the Ibis window. Settings write its
/// name, such as `peek` or `sidebar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum KeyCommand {
    Picker(PickerActionId),
    Reader(ReaderCommand),
    Home(HomeCommand),
}

impl From<PickerActionId> for KeyCommand {
    fn from(id: PickerActionId) -> Self {
        Self::Picker(id)
    }
}

impl From<ReaderCommand> for KeyCommand {
    fn from(id: ReaderCommand) -> Self {
        Self::Reader(id)
    }
}

impl From<HomeCommand> for KeyCommand {
    fn from(id: HomeCommand) -> Self {
        Self::Home(id)
    }
}

impl KeyCommand {
    pub fn all() -> impl Iterator<Item = Self> {
        COMMANDS
            .into_iter()
            .map(Self::Picker)
            .chain(READER.iter().map(|row| Self::Reader(row.command)))
            .chain(HOME.iter().map(|row| Self::Home(row.command)))
    }

    /// The Settings row that changes this key. A command without one keeps
    /// its default keys.
    pub fn row(self) -> Option<SettingsRowId> {
        match self {
            Self::Picker(id) => command(id).shortcut.map(|(.., row)| row),
            Self::Reader(id) => reader(id).row,
            Self::Home(id) => home(id).row,
        }
    }

    pub fn of_row(row: SettingsRowId) -> Option<Self> {
        Self::all().find(|command| command.row() == Some(row))
    }

    pub fn label_id(self) -> &'static str {
        match self {
            Self::Picker(id) => label_id(id),
            Self::Reader(id) => reader(id).label,
            Self::Home(id) => home(id).label,
        }
    }

    pub fn defaults(self, system: System) -> &'static [&'static str] {
        match self {
            Self::Picker(id) => defaults(id, system),
            Self::Reader(id) => reader(id).defaults(system),
            Self::Home(id) => home(id).defaults(system),
        }
    }

    pub fn rebindable(self, system: System) -> bool {
        match self {
            Self::Picker(id) => rebindable(id, system),
            Self::Reader(_) | Self::Home(_) => self.row().is_some(),
        }
    }

    /// Both work in the same window, so one key cannot do both.
    fn shares_a_place(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// What a shortcut row changes: the opening shortcut or one command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Open,
    Command(KeyCommand),
}

/// Settings write this for a command whose key the person took away.
const NO_KEY: &str = "";

/// One command of the Reader or the Ibis window: its wire name, label and
/// default keys on the Mac, Windows and Linux. A command with a Settings row
/// can take another key. The rest cite, or edit text as every app does.
pub struct WindowKey<C: 'static> {
    pub command: C,
    id: &'static str,
    label: &'static str,
    keys: [&'static [&'static str]; 3],
    pub row: Option<SettingsRowId>,
}

impl<C> WindowKey<C> {
    fn defaults(&self, system: System) -> &'static [&'static str] {
        match system {
            System::Macos => self.keys[0],
            System::Linux => self.keys[2],
            _ => self.keys[1],
        }
    }
}

const fn window_key<C>(
    command: C,
    id: &'static str,
    label: &'static str,
    keys: [&'static [&'static str]; 3],
    row: Option<SettingsRowId>,
) -> WindowKey<C> {
    WindowKey {
        command,
        id,
        label,
        keys,
        row,
    }
}

/// Return cites while the page has the keyboard, and only once however long
/// it is held. The key that opened the window does nothing in it: pressing it
/// twice never cites.
#[rustfmt::skip]
pub static READER: [WindowKey<ReaderCommand>; 15] = {
    use ReaderCommand as R;
    use SettingsRowId as Row;
    [
        window_key(R::OpenPreview, "open-preview", "preview-open", [&["Command+Return"], &["Control+Return"], &["Control+Return"]], None),
        window_key(R::CitePage, "cite-page", "preview-cite", [&["Return"], &["Return"], &["Return"]], None),
        window_key(R::AddPage, "add-page", "key-add-to-citation", [&["Shift+Return"], &["Shift+Return"], &["Shift+Return"]], None),
        window_key(R::CiteThroughPage, "cite-through-page", "preview-cite-through-page", [&["Alt+Return"], &["Alt+Return"], &["Alt+Return"]], None),
        window_key(R::Find, "find", "preview-find", [&["Command+f"], &["Control+f"], &["Control+f"]], Some(Row::KeyReaderFind)),
        // A Mac keeps F3 for Mission Control.
        window_key(R::NextMatch, "next-match", "preview-next-match", [&["Command+g"], &["F3"], &["Control+g"]], Some(Row::KeyReaderNextMatch)),
        window_key(R::PreviousMatch, "previous-match", "preview-previous-match", [&["Shift+Command+g"], &["Shift+F3"], &["Control+Shift+g"]], Some(Row::KeyReaderPreviousMatch)),
        window_key(R::GoToPage, "go-to-page", "preview-go-to-page", [&["Alt+Command+g"], &["Control+g"], &["Control+l"]], Some(Row::KeyReaderGoToPage)),
        window_key(R::Back, "back", "preview-back", [&["Command+[", "Alt+Left"], &["Alt+Left"], &["Alt+Left"]], Some(Row::KeyReaderBack)),
        window_key(R::Forward, "forward", "preview-forward", [&["Command+]", "Alt+Right"], &["Alt+Right"], &["Alt+Right"]], Some(Row::KeyReaderForward)),
        window_key(R::Sidebar, "sidebar", "preview-sidebar", [&["Alt+Command+2"], &["F9"], &["F9"]], Some(Row::KeyReaderSidebar)),
        window_key(R::ZoomIn, "zoom-in", "preview-zoom-in", [&["Command++"], &["Control++"], &["Control++"]], Some(Row::KeyReaderZoomIn)),
        window_key(R::ZoomOut, "zoom-out", "preview-zoom-out", [&["Command+-"], &["Control+-"], &["Control+-"]], Some(Row::KeyReaderZoomOut)),
        window_key(R::ZoomReset, "zoom-reset", "preview-zoom-reset", [&["Command+0"], &["Control+0"], &["Control+0"]], Some(Row::KeyReaderZoomReset)),
        window_key(R::Print, "print", "preview-print", [&["Command+p"], &["Control+p"], &["Control+p"]], Some(Row::KeyReaderPrint)),
    ]
};

/// The Ibis window. Its pages answer to the number of their row in the sidebar.
#[rustfmt::skip]
pub static HOME: [WindowKey<HomeCommand>; 8] = {
    use HomeCommand as H;
    use SettingsRowId as Row;
    [
        window_key(H::FindReferences, "find-references", "preview-find", [&["Command+f"], &["Control+f"], &["Control+f"]], Some(Row::KeyHomeFind)),
        window_key(H::NewReference, "new-reference", "picker-add-reference", [&["Command+n"], &["Control+n"], &["Control+n"]], Some(Row::KeyHomeAdd)),
        window_key(H::ShowDetails, "show-details", "home-local-details", [&["Command+i"], &["Control+i"], &["Control+i"]], Some(Row::KeyHomeDetails)),
        window_key(H::RefreshLibrary, "refresh-library", "home-refresh", [&["Command+r"], &["Control+r", "F5"], &["Control+r", "F5"]], Some(Row::KeyHomeRefresh)),
        window_key(H::SelectAll, "select-all", "home-local-select-all", [&["Command+a"], &["Control+a"], &["Control+a"]], None),
        window_key(H::UndoChange, "undo-change", "picker-undo", [&["Command+z"], &["Control+z"], &["Control+z"]], None),
        window_key(H::PasteReferences, "paste-references", "home-paste-to-add", [&["Command+v"], &["Control+v"], &["Control+v"]], None),
        window_key(H::ShowPage, "show-page", "home-key-pages", [&["Command+1", "Command+2"], &["Control+1", "Control+2"], &["Control+1", "Control+2"]], None),
    ]
};

fn reader(id: ReaderCommand) -> &'static WindowKey<ReaderCommand> {
    // The table lists every command, which a test proves.
    READER.iter().find(|row| row.command == id).unwrap_or(&READER[0])
}

fn home(id: HomeCommand) -> &'static WindowKey<HomeCommand> {
    HOME.iter().find(|row| row.command == id).unwrap_or(&HOME[0])
}

/// The keys of the Ibis window, for the window itself.
pub fn home_shortcuts(custom: &BTreeMap<KeyCommand, String>, system: System) -> Vec<HomeShortcut> {
    let keys = effective(system, None, custom);
    HOME.iter()
        .map(|row| HomeShortcut {
            command: row.command,
            title: crate::catalogue::text(row.label, None, &[]).unwrap_or_default(),
            keys: keys
                .get(&Target::Command(row.command.into()))
                .into_iter()
                .flatten()
                .map(Binding::chord)
                .collect(),
        })
        .collect()
}

/// The Reader's keys, for its window and Peek, the main one of a command first. A command the person took the
/// key from is not among them.
pub(crate) fn preview_shortcuts(
    custom: &BTreeMap<KeyCommand, String>,
    system: System,
) -> Vec<crate::preview::contract::PreviewShortcut> {
    let keys = effective(system, None, custom);
    READER
        .iter()
        .flat_map(|row| {
            let bindings = keys.get(&Target::Command(row.command.into())).into_iter().flatten();
            bindings.map(|binding| crate::preview::contract::PreviewShortcut {
                id: row.id.to_owned(),
                title: crate::catalogue::text(row.label, None, &[]).unwrap_or_default(),
                key: binding.chord(),
                label: binding.label(system),
            })
        })
        .collect()
}

/// Each command's default keys on one system, primary first. A command
/// with no keys there is reached from the Actions menu or a button.
pub fn defaults(id: PickerActionId, system: System) -> &'static [&'static str] {
    let (mac, windows, linux) = command(id).keys;
    match system {
        System::Macos => mac,
        System::Linux => linux,
        System::Web => command(id).web.unwrap_or(windows),
        _ => windows,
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

pub const fn label_id(id: PickerActionId) -> &'static str {
    command(id).label
}

pub fn available(id: PickerActionId, system: System) -> bool {
    COMMANDS.contains(&id)
        && !(matches!(
            id,
            PickerActionId::DeadLinkCheck | PickerActionId::ArchiveLink | PickerActionId::SaveArchiveLink
        ) && !crate::resting::offered(crate::resting::Resting::LinkChecks))
        && (!matches!(command(id).shortcut, Some((Section::Word, ..)))
            || matches!(system, System::Windows | System::Macos))
}

pub fn rebindable(id: PickerActionId, system: System) -> bool {
    command(id).shortcut.is_some() && available(id, system)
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
    custom: &BTreeMap<KeyCommand, String>,
) -> BTreeMap<Target, Vec<Binding>> {
    let mut keys = BTreeMap::new();
    let open = open
        .and_then(Binding::parse)
        .or_else(|| Binding::parse(open_default(system)));
    keys.insert(Target::Open, open.into_iter().collect());
    for command in KeyCommand::all() {
        let defaults = command.defaults(system);
        let custom = custom.get(&command).filter(|_| command.rebindable(system));
        if custom.is_some_and(|key| key == NO_KEY) {
            keys.insert(Target::Command(command), Vec::new());
            continue;
        }
        let primary = custom
            .and_then(|key| Binding::parse(key))
            .or_else(|| defaults.first().and_then(|key| Binding::parse(key)));
        let aliases = defaults.iter().skip(1).filter_map(|key| Binding::parse(key));
        keys.insert(Target::Command(command), primary.into_iter().chain(aliases).collect());
    }
    keys
}

/// Check a custom key for a command against the system and every other key
/// that works in the same place; the accepted key comes back in its written
/// form. Backspace or Delete alone means no key, as in macOS and GNOME.
pub fn check(
    target: KeyCommand,
    key: &str,
    system: System,
    open: Option<&str>,
    custom: &BTreeMap<KeyCommand, String>,
) -> Result<String, Refusal> {
    let binding = Binding::parse(key).ok_or(Refusal::Unreadable)?;
    if binding.modifiers.is_empty() && matches!(binding.key.as_str(), "Backspace" | "Delete") {
        return Ok(NO_KEY.to_owned());
    }
    let typed = !binding.has(Modifier::Control) && !binding.has(Modifier::Alt) && !binding.has(Modifier::Command);
    if typed && !binding.is_function_key() {
        return Err(Refusal::NeedsModifier);
    }
    if reserved(&binding, system) {
        return Err(Refusal::System);
    }
    if let Some((other, _)) = effective(system, open, custom)
        .into_iter()
        .filter(|(other, _)| match *other {
            Target::Open => true,
            Target::Command(other) => other != target && other.shares_a_place(target),
        })
        .find(|(_, keys)| keys.contains(&binding))
    {
        return Err(Refusal::Taken(other));
    }
    Ok(binding.to_string())
}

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
    custom: &BTreeMap<KeyCommand, String>,
) -> BTreeMap<PickerActionId, Vec<Binding>> {
    effective(system, open, custom)
        .into_iter()
        .filter_map(|(target, keys)| match target {
            Target::Command(KeyCommand::Picker(command)) => Some((command, keys)),
            _ => None,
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
    }

    /// Command names read as titles in menus, Commands and Settings >
    /// Shortcuts on every system: each word capitalised except short joining
    /// words, as Apple and Microsoft style them.
    fn assert_title(command: PickerActionId) {
        // Articles, joining words and prepositions of four letters or fewer (Apple's rule).
        const JOINING: [&str; 19] = [
            "a", "an", "the", "and", "but", "or", "nor", "for", "as", "at", "by", "from", "in", "into", "of", "on",
            "to", "via", "with",
        ];
        {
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
    fn command_declarations_project_consistent_keys_words_and_intents() {
        use crate::picker::commands::{ALL, Run, Target as Subject};
        let mut ranks = std::collections::HashSet::new();
        let mut settings = std::collections::HashSet::new();
        let mut slots = std::collections::HashSet::new();
        for &id in ALL {
            let row = command(id);
            assert_eq!(row.id, id);
            assert!(ranks.insert(row.rank) && !row.symbol.is_empty(), "{id:?}");
            assert!(!crate::catalogue::say(None, row.label, &[]).is_empty(), "{id:?}");
            if let Some((section, rank, key)) = row.shortcut {
                assert!(settings.insert(key) && slots.insert((section, rank)), "{id:?}");
            }
            if COMMANDS.contains(&id) {
                assert_title(id);
                assert!(row.shortcut.is_some() || SYSTEMS.iter().all(|&s| !defaults(id, s).is_empty()));
            }
            assert_eq!(
                crate::test_support::engine_runs(id),
                row.intent(None, None).is_some() || matches!(row.run, Run::Item(_) | Run::Placeholder)
            );
            if matches!(row.run, Run::Item(_)) {
                assert!(row.target == Subject::Reference);
            }
            for system in SYSTEMS {
                let chords = default_chords(id, system);
                assert_eq!(written(&chords), defaults(id, system), "{system:?} {id:?}");
                assert!(available(id, system) || chords.is_empty() && !rebindable(id, system));
                for chord in &chords {
                    assert!(chord.modifiers.is_sorted() && (chord.key == "+" || !chord.key.contains('+')));
                    // Copy is what the system's own key for copying means here.
                    let copies = id == PickerActionId::Copy;
                    assert_eq!(copies, reserved(&Binding::from(chord), system), "{system:?} {chord:?}");
                }
            }
        }
        for system in SYSTEMS {
            assert_eq!(
                Binding::parse(open_default(system)).unwrap().to_string(),
                open_default(system)
            );
            let keys: Vec<_> = effective(system, None, &BTreeMap::new()).into_iter().collect();
            for (at, (target, mine)) in keys.iter().enumerate() {
                for (other, theirs) in &keys[at + 1..] {
                    let together = match (*target, *other) {
                        (Target::Command(one), Target::Command(two)) => one.shares_a_place(two),
                        _ => true,
                    };
                    let both = mine.iter().find(|key| theirs.contains(key));
                    assert!(
                        !together || both.is_none(),
                        "{system:?}: {both:?} is both {target:?} and {other:?}"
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
                    check(PickerActionId::Peek.into(), key, system, None, &BTreeMap::new()),
                    Err(Refusal::System),
                    "{system:?} {key}"
                );
            }
        }
        assert_eq!(
            check(
                PickerActionId::Peek.into(),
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
        let peek = KeyCommand::from(PickerActionId::Peek);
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
            Err(Refusal::Taken(Target::Command(PickerActionId::Reload.into())))
        );
        // A fixed alias stays taken when its command's primary key changes.
        let moved = BTreeMap::from([(PickerActionId::Reload.into(), "Control+Shift+r".to_owned())]);
        assert_eq!(
            check(peek, "Control+r", System::Windows, None, &moved),
            Ok("Control+r".into())
        );
        assert_eq!(
            check(peek, "F5", System::Windows, None, &moved),
            Err(Refusal::Taken(Target::Command(PickerActionId::Reload.into())))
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
    fn return_cites_in_the_reader_and_every_reader_key_has_one_meaning() {
        for system in SYSTEMS {
            let rows = preview_shortcuts(&BTreeMap::new(), system);
            let key = |id: &str| Binding::from(&rows.iter().find(|row| row.id == id).unwrap().key).to_string();
            assert_eq!(key("cite-page"), "Return");
            assert_eq!(key("add-page"), "Shift+Return");
            assert_eq!(key("cite-through-page"), "Alt+Return");
            for (at, row) in rows.iter().enumerate() {
                assert!(
                    rows[..at].iter().all(|other| other.key != row.key),
                    "{system:?}: {} shares its key",
                    row.id
                );
            }
        }
    }

    #[test]
    fn keys_that_move_or_deliver_keep_their_defaults() {
        let custom = BTreeMap::from([(PickerActionId::Deliver.into(), "Control+d".to_owned())]);
        let keys = effective(System::Windows, None, &custom);
        assert_eq!(
            keys[&Target::Command(PickerActionId::Deliver.into())],
            [Binding::parse("Return").unwrap()]
        );
        assert!(keys[&Target::Command(PickerActionId::StartOver.into())].is_empty());
    }

    #[test]
    fn a_command_without_a_default_takes_a_key_where_its_system_runs_it() {
        use PickerActionId::*;
        for system in SYSTEMS {
            assert!(defaults(WhyFormat, system).is_empty());
            let custom = BTreeMap::from([(WhyFormat.into(), "Control+Shift+w".to_owned())]);
            assert_eq!(
                check(WhyFormat.into(), "Control+Shift+w", system, None, &BTreeMap::new()),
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
                check(Practice.into(), "Control+Shift+w", system, None, &custom),
                Err(Refusal::Taken(Target::Command(WhyFormat.into())))
            );
        }
    }

    #[test]
    fn each_system_keeps_the_keys_its_desktop_owns() {
        let none = BTreeMap::new();
        let peek = KeyCommand::from(PickerActionId::Peek);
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

    #[test]
    fn the_reader_has_a_row_for_every_command_and_its_own_place_for_keys() {
        for row in &READER {
            assert_eq!(reader(row.command).id, row.id);
            // Settings, the wire and the shells use one name.
            assert_eq!(serde_json::to_value(row.command).unwrap(), row.id);
            assert_eq!(serde_json::to_value(KeyCommand::from(row.command)).unwrap(), row.id);
            for system in SYSTEMS {
                let written: Vec<_> = KeyCommand::from(row.command)
                    .defaults(system)
                    .iter()
                    .map(|key| Binding::parse(key).unwrap().to_string())
                    .collect();
                assert_eq!(written, KeyCommand::from(row.command).defaults(system));
            }
        }
        for row in &HOME {
            assert_eq!(home(row.command).id, row.id);
            assert_eq!(serde_json::to_value(KeyCommand::from(row.command)).unwrap(), row.id);
        }
        for command in KeyCommand::all() {
            assert_eq!(
                command.row().and_then(KeyCommand::of_row),
                command.row().map(|_| command)
            );
            let name = serde_json::to_string(&command).unwrap();
            assert_eq!(
                serde_json::from_str::<KeyCommand>(&name).unwrap(),
                command,
                "two commands are {name}"
            );
        }

        let none = BTreeMap::new();
        let sidebar = KeyCommand::from(ReaderCommand::Sidebar);
        for system in SYSTEMS {
            // The picker's own key for its formats is free in the Reader.
            let page = defaults(PickerActionId::Format, system)[0];
            assert_eq!(check(sidebar, page, system, None, &none), Ok(page.into()));
            let find = KeyCommand::from(ReaderCommand::Find);
            assert_eq!(
                check(sidebar, find.defaults(system)[0], system, None, &none),
                Err(Refusal::Taken(Target::Command(find)))
            );
            assert_eq!(
                check(sidebar, open_default(system), system, None, &none),
                Err(Refusal::Taken(Target::Open))
            );
            let custom = BTreeMap::from([(sidebar, "F8".to_owned())]);
            let shown = preview_shortcuts(&custom, system);
            assert_eq!(shown.iter().find(|key| key.id == "sidebar").unwrap().label, "F8");
        }
    }

    #[test]
    fn a_key_can_be_taken_away_and_is_then_free() {
        let peek = KeyCommand::from(PickerActionId::Peek);
        let page = KeyCommand::from(PickerActionId::Page);
        for system in SYSTEMS {
            for press in ["Backspace", "Delete"] {
                assert_eq!(check(peek, press, system, None, &BTreeMap::new()), Ok(NO_KEY.into()));
            }
            let custom = BTreeMap::from([(peek, NO_KEY.to_owned())]);
            // The fixed second keys go with it.
            assert!(effective(system, None, &custom)[&Target::Command(peek)].is_empty());
            for key in peek.defaults(system) {
                assert_eq!(check(page, key, system, None, &custom), Ok((*key).into()), "{system:?}");
            }
            let custom = BTreeMap::from([(ReaderCommand::Back.into(), NO_KEY.to_owned())]);
            assert!(preview_shortcuts(&custom, system).iter().all(|key| key.id != "back"));
        }
    }
}

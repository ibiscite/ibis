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

pub use crate::picker::commands::COMMANDS;
use crate::picker::commands::{Section, command};
use ibis_core::contract::picker::{KeyModifier as Modifier, PickerActionId, PickerKeyChord};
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

/// Preview keys are scoped to the PDF window or its Peek. The same chord
/// can keep its existing meaning in the picker's search field. Return cites
/// while the page has the keyboard, and only once however long it is held. The
/// key that opened the window does nothing in it: pressing it twice never cites.
pub(crate) fn preview_shortcuts() -> Vec<crate::preview::contract::PreviewShortcut> {
    preview_shortcuts_for(crate::SYSTEM)
}

pub(crate) fn preview_shortcuts_for(system: System) -> Vec<crate::preview::contract::PreviewShortcut> {
    let main = if system == System::Macos { "Command" } else { "Control" };
    // A Mac keeps F3 for Mission Control.
    let next = if system == System::Macos { "Command+g" } else { "F3" };
    let rows = [
        ("open-preview", "preview-open", format!("{main}+Return")),
        ("find", "preview-find", format!("{main}+f")),
        ("next-match", "preview-next-match", next.to_owned()),
        ("previous-match", "preview-previous-match", format!("Shift+{next}")),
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
        ("cite-page", "preview-cite", "Return".to_owned()),
        ("add-page", "key-add-to-citation", "Shift+Return".to_owned()),
        (
            "cite-through-page",
            "preview-cite-through-page",
            "Alt+Return".to_owned(),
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
        ("print", "preview-print", format!("{main}+p")),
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
    }

    /// Command names    /// Command names read as titles in menus, Commands and Settings >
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
            let mut seen = BTreeMap::new();
            for (target, keys) in effective(system, None, &BTreeMap::new()) {
                for key in keys {
                    if let Some(other) = seen.insert(key.clone(), target) {
                        panic!("{system:?}: {key} is both {other:?} and {target:?}");
                    }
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
    fn return_cites_in_the_reader_and_every_reader_key_has_one_meaning() {
        for system in SYSTEMS {
            let rows = preview_shortcuts_for(system);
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

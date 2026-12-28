//! Picker keys as GTK reads, writes and shows them. A pressed key goes to
//! the engine in its grammar (`Control+Shift+c`); keys come back as chords.
use adw::prelude::AdwWindowExt;
use gtk::{
    gdk, glib,
    prelude::{DisplayExtManual, EventControllerExt, GtkWindowExt, WidgetExt},
};
use ibis_core::contract::home::{HomeCommand, HomeShortcut};
use ibis_core::contract::picker::{KeyModifier, PickerActionId, PickerKeyChord};
use ibis_core::destination::System;
use ibis_engine::keys::Binding;
use std::cell::RefCell;

thread_local! {
    /// The Ibis window's saved keys, by what they do.
    static HOME: RefCell<Vec<HomeShortcut>> =
        RefCell::new(ibis_engine::keys::home_shortcuts(&Default::default(), System::Linux));
}

pub fn set_home(shortcuts: &[HomeShortcut]) {
    HOME.replace(shortcuts.to_vec());
}

pub fn home_keys(command: HomeCommand) -> Vec<PickerKeyChord> {
    HOME.with_borrow(|shortcuts| {
        let shortcut = shortcuts.iter().find(|shortcut| shortcut.command == command);
        shortcut.map(|shortcut| shortcut.keys.clone()).unwrap_or_default()
    })
}

/// What a pressed key does in the Ibis window, and which of the command's keys it is.
pub fn home_command(key: gdk::Key, code: u32, modifiers: gdk::ModifierType) -> Option<(HomeCommand, usize)> {
    let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
    let pressed = Binding::parse(&binding(latin(key, code, modifiers), modifiers))?;
    HOME.with_borrow(|shortcuts| {
        shortcuts.iter().find_map(|shortcut| {
            let at = shortcut.keys.iter().position(|key| Binding::from(key) == pressed)?;
            Some((shortcut.command, at))
        })
    })
}

/// Engine commands this picker runs from a key, and the action each runs: the picker window's (`win`) or the application's (`app`).
pub const ACTIONS: [(PickerActionId, &str); 8] = [
    (PickerActionId::Actions, "win.actions"),
    (PickerActionId::Peek, "win.peek"),
    (PickerActionId::LargerText, "win.larger-text"),
    (PickerActionId::SmallerText, "win.smaller-text"),
    (PickerActionId::ResetTextSize, "win.reset-text-size"),
    (PickerActionId::Settings, "app.settings"),
    (PickerActionId::ChooseLibrary, "win.choose-library"),
    (PickerActionId::KeyboardHelp, "app.shortcuts"),
];

/// Escape closes this window, as it closes a dialog. Call it before adding other
/// keys: the last added sees Escape first.
pub fn close_on_escape(window: &adw::Window) {
    let keys = gtk::ShortcutController::new();
    // A search field would keep Escape for itself.
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape"),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            window,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                if window.visible_dialog().is_some() {
                    return glib::Propagation::Proceed;
                }
                window.close();
                glib::Propagation::Stop
            }
        ))),
    ));
    window.add_controller(keys);
}

/// Keys that only modify another wait for the key they modify.
pub fn is_modifier(key: gdk::Key) -> bool {
    key.name().is_some_and(|name| {
        name.ends_with("_L") || name.ends_with("_R") || name.ends_with("_Shift") || name.ends_with("_Lock")
    })
}

/// The key a shortcut is read from. A Russian, Greek or Arabic layout types no
/// Latin letter, so with Control, Alt or Super held the same physical key is
/// read in the first other layout that has one, as GTK reads its own shortcuts.
pub fn latin(key: gdk::Key, code: u32, modifiers: gdk::ModifierType) -> gdk::Key {
    if !types_no_latin(key, modifiers) {
        return key;
    }
    let mut layouts = gdk::Display::default()
        .and_then(|display| display.map_keycode(code))
        .unwrap_or_default();
    layouts.sort_by_key(|(place, _)| place.group());
    let level = i32::from(modifiers.contains(gdk::ModifierType::SHIFT_MASK));
    first_latin(
        layouts
            .into_iter()
            .filter(|(place, _)| place.level() == level)
            .map(|(_, key)| key),
    )
    .unwrap_or(key)
}

fn types_no_latin(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    let command = gdk::ModifierType::CONTROL_MASK
        | gdk::ModifierType::ALT_MASK
        | gdk::ModifierType::SUPER_MASK
        | gdk::ModifierType::META_MASK;
    modifiers.intersects(command) && key.to_unicode().is_some_and(|typed| !typed.is_ascii())
}

fn first_latin(mut layouts: impl Iterator<Item = gdk::Key>) -> Option<gdk::Key> {
    layouts.find(|key| key.to_unicode().is_some_and(|typed| typed.is_ascii_graphic()))
}

/// A pressed key in the engine's grammar; the engine reads it and refuses what it cannot use.
pub fn binding(key: gdk::Key, modifiers: gdk::ModifierType) -> String {
    let mut parts = Vec::new();
    for (mask, name) in [
        (gdk::ModifierType::CONTROL_MASK, "Control"),
        (gdk::ModifierType::ALT_MASK, "Alt"),
        (gdk::ModifierType::SHIFT_MASK, "Shift"),
        (gdk::ModifierType::SUPER_MASK | gdk::ModifierType::META_MASK, "Command"),
    ] {
        if modifiers.intersects(mask) {
            parts.push(name.to_owned());
        }
    }
    let typed = key.to_unicode().filter(char::is_ascii_graphic).map(String::from);
    parts.push(typed.unwrap_or_else(|| {
        let name = key.name().map(|name| name.to_string()).unwrap_or_default();
        match name.as_str() {
            "BackSpace" => "Backspace".to_owned(),
            "Page_Up" => "PageUp".to_owned(),
            "Page_Down" => "PageDown".to_owned(),
            "space" => "Space".to_owned(),
            "KP_Enter" => "Return".to_owned(),
            "ISO_Left_Tab" => "Tab".to_owned(),
            _ => name,
        }
    }));
    parts.join("+")
}

pub fn matches(keys: &[Binding], key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    Binding::parse(&binding(key, modifiers)).is_some_and(|pressed| keys.contains(&pressed))
}

/// GNOME's dedicated Menu key invokes the same enabled command as Shift+F10.
pub fn matches_command(id: PickerActionId, keys: &[Binding], key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    (id == PickerActionId::RowMenu && key == gdk::Key::Menu && modifiers.is_empty()) || matches(keys, key, modifiers)
}

/// The same label GTK uses for its accelerators.
pub fn shown(chord: &PickerKeyChord) -> String {
    accelerator(chord)
        .and_then(|key| gtk::accelerator_parse(&key))
        .map_or_else(
            || Binding::from(chord).to_string(),
            |(key, modifiers)| gtk::accelerator_get_label(key, modifiers).into(),
        )
}

/// An engine key as a GTK accelerator, such as `<Control><Shift>c`.
pub fn accelerator(chord: &PickerKeyChord) -> Option<String> {
    let mut accelerator = String::new();
    for modifier in &chord.modifiers {
        accelerator.push_str(match modifier {
            KeyModifier::Control => "<Control>",
            KeyModifier::Alt => "<Alt>",
            KeyModifier::Shift => "<Shift>",
            KeyModifier::Command => "<Super>",
        });
    }
    let name = match chord.key.as_str() {
        "Backspace" => "BackSpace".to_owned(),
        "Space" => "space".to_owned(),
        "PageUp" => "Page_Up".to_owned(),
        "PageDown" => "Page_Down".to_owned(),
        key if key.chars().all(|character| character.is_ascii_alphanumeric()) => key.to_owned(),
        key => SYMBOLS.iter().find(|(symbol, _)| *symbol == key)?.1.to_owned(),
    };
    accelerator.push_str(&name);
    Some(accelerator)
}

/// X keysym names of the ASCII symbols, as GTK accelerators spell them.
const SYMBOLS: [(&str, &str); 32] = [
    ("!", "exclam"),
    ("\"", "quotedbl"),
    ("#", "numbersign"),
    ("$", "dollar"),
    ("%", "percent"),
    ("&", "ampersand"),
    ("'", "apostrophe"),
    ("(", "parenleft"),
    (")", "parenright"),
    ("*", "asterisk"),
    ("+", "plus"),
    (",", "comma"),
    ("-", "minus"),
    (".", "period"),
    ("/", "slash"),
    (":", "colon"),
    (";", "semicolon"),
    ("<", "less"),
    ("=", "equal"),
    (">", "greater"),
    ("?", "question"),
    ("@", "at"),
    ("[", "bracketleft"),
    ("\\", "backslash"),
    ("]", "bracketright"),
    ("^", "asciicircum"),
    ("_", "underscore"),
    ("`", "grave"),
    ("{", "braceleft"),
    ("|", "bar"),
    ("}", "braceright"),
    ("~", "asciitilde"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_key_is_written_in_the_engine_grammar() {
        let control_shift = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK;
        assert_eq!(binding(gdk::Key::C, control_shift), "Control+Shift+C");
        assert_eq!(binding(gdk::Key::F8, gdk::ModifierType::empty()), "F8");
        assert_eq!(
            binding(gdk::Key::BackSpace, gdk::ModifierType::ALT_MASK),
            "Alt+Backspace"
        );
        let saved = ibis_engine::keys::Binding::parse(&binding(gdk::Key::C, control_shift)).unwrap();
        assert_eq!(saved.to_string(), "Control+Shift+c");
        assert!(is_modifier(gdk::Key::Control_L) && !is_modifier(gdk::Key::a));
    }

    #[test]
    fn a_letter_key_works_on_a_layout_without_latin_letters() {
        use gdk::{Key, ModifierType as Mod};
        let commands = [Binding::parse("Control+k").unwrap()];
        for typed in [Key::Cyrillic_el, Key::Greek_kappa, Key::Arabic_noon, Key::hebrew_lamed] {
            assert!(
                !matches(&commands, typed, Mod::CONTROL_MASK),
                "{typed:?} is no Latin letter"
            );
            assert!(types_no_latin(typed, Mod::CONTROL_MASK));
            // Typing in the search field stays typing.
            assert!(!types_no_latin(typed, Mod::empty()) && !types_no_latin(typed, Mod::SHIFT_MASK));
            let read = first_latin([typed, Key::k].into_iter()).unwrap();
            assert!(matches(&commands, read, Mod::CONTROL_MASK));
        }
        // A Latin layout keeps its own letter, and a key that types nothing its name.
        for key in [Key::k, Key::comma, Key::Return, Key::F10, Key::Down] {
            assert!(!types_no_latin(key, Mod::CONTROL_MASK), "{key:?}");
        }
        assert_eq!(first_latin([Key::Cyrillic_el].into_iter()), None);
    }

    #[test]
    fn an_engine_key_becomes_a_gtk_accelerator() {
        for (binding, accelerator) in [
            ("Control+Shift+c", "<Control><Shift>c"),
            ("Control+,", "<Control>comma"),
            ("Control++", "<Control>plus"),
            ("Control+=", "<Control>equal"),
            ("Alt+p", "<Alt>p"),
            ("F9", "F9"),
            ("Control+Backspace", "<Control>BackSpace"),
            ("Shift+Command+F10", "<Shift><Super>F10"),
        ] {
            let chord = Binding::parse(binding).unwrap().chord();
            assert_eq!(super::accelerator(&chord).as_deref(), Some(accelerator), "{binding}");
        }
        let plus = PickerKeyChord {
            modifiers: vec![KeyModifier::Control],
            key: "+".to_owned(),
        };
        assert_eq!(super::accelerator(&plus).as_deref(), Some("<Control>plus"));
        let run = PickerKeyChord {
            modifiers: vec![KeyModifier::Alt],
            key: "1–9".to_owned(),
        };
        assert_eq!(super::accelerator(&run), None);
        assert_eq!(super::shown(&run), "Alt+1–9");
        for (symbol, name) in SYMBOLS {
            let key = gdk::Key::from_name(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(key.to_unicode().map(String::from).as_deref(), Some(symbol), "{name}");
        }
    }

    #[test]
    fn footer_and_row_menu_keys_do_not_add_a_reference() {
        use PickerActionId::{FocusFooter, RowMenu};
        use ibis_core::destination::System;
        let defaults = |id| {
            ibis_engine::keys::defaults(id, System::Linux)
                .iter()
                .map(|key| Binding::parse(key).unwrap())
                .collect::<Vec<_>>()
        };
        let plain = gdk::ModifierType::empty();
        let shift = gdk::ModifierType::SHIFT_MASK;
        let add = [Binding::parse("Shift+Return").unwrap()];
        assert!(!matches_command(
            FocusFooter,
            &defaults(FocusFooter),
            gdk::Key::Tab,
            plain
        ));
        for key in [gdk::Key::Tab, gdk::Key::ISO_Left_Tab] {
            assert!(matches_command(FocusFooter, &defaults(FocusFooter), key, shift));
            assert!(!matches(&add, key, plain) && !matches(&add, key, shift));
        }
        let menu = defaults(RowMenu);
        assert!(matches_command(RowMenu, &menu, gdk::Key::F10, shift));
        assert!(matches_command(RowMenu, &menu, gdk::Key::Menu, plain));
        assert!(!matches_command(RowMenu, &menu, gdk::Key::Menu, shift));
        assert!(!matches_command(RowMenu, &menu, gdk::Key::F10, plain));
    }

    #[test]
    fn submission_uses_the_engine_binding_and_accepts_keypad_return() {
        let keys = [Binding::parse("Return").unwrap()];
        let unmodified = gdk::ModifierType::empty();
        assert!(matches(&keys, gdk::Key::Return, unmodified));
        assert!(matches(&keys, gdk::Key::KP_Enter, unmodified));
        assert!(!matches(&keys, gdk::Key::Return, gdk::ModifierType::SHIFT_MASK));
        let keys = [Binding::parse("Control+r").unwrap()];
        assert!(!matches(&keys, gdk::Key::Return, unmodified));
        assert!(matches(&keys, gdk::Key::r, gdk::ModifierType::CONTROL_MASK));
    }
}

//! Picker commands, in shortcut order. Rank preserves browsing order, independently
//! of where a shortcut appears in Settings. Buttons have no bindable shortcut.
use PickerActionId::*;

use ibis_core::contract::picker::*;
use ibis_core::contract::settings::SettingsRowId;

use ibis_core::destination::System;

type KeyList = &'static [&'static str];
type Keys = (KeyList, KeyList, KeyList);
const NONE: Keys = (&[], &[], &[]);
const fn all(keys: KeyList) -> Keys {
    (keys, keys, keys)
}
const fn desktop(mac: KeyList, other: KeyList) -> Keys {
    (mac, other, other)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Section {
    Citing,
    Navigation,
    Library,
    Online,
    Word,
    View,
    Help,
}

#[derive(Clone, Copy)]
pub(crate) struct Command {
    pub id: PickerActionId,
    pub label: &'static str,
    pub short: Option<&'static str>,
    pub symbol: &'static str,
    pub group: &'static str,
    pub rank: u8,
    pub shortcut: Option<(Section, u8, SettingsRowId)>,
    pub keys: Keys,
    pub repeat: bool,
    pub web: Option<KeyList>,
}
const fn symbol(mac: &'static str, windows: &'static str, linux: &'static str) -> &'static str {
    match crate::SYSTEM {
        System::Macos => mac,
        System::Windows => windows,
        _ => linux,
    }
}

macro_rules! commands {
    ($($key:ident $([$row:ident, $section:ident, $order:literal])? => { $($spec:tt)* })* @buttons $($button:ident => { $($extra:tt)* })*) => {
        pub const COMMANDS: [PickerActionId; [$(stringify!($key)),*].len()] = [$($key),*];
        pub(crate) const ALL: &[PickerActionId] = &[$($key,)* $($button),*];
        pub(crate) const fn command(id: PickerActionId) -> &'static Command {
            match id {
                $($key => {
                    const ROW: Command = Command {
                        $(shortcut: Some((Section::$section, $order, SettingsRowId::$row)),)?
                        ..spec!($key, $($spec)*)
                    };
                    &ROW
                },)*
                $($button => {
                    const ROW: Command = spec!($button, $($extra)*);
                    &ROW
                },)*
            }
        }
    };
}

macro_rules! spec {
    ($id:ident, $label:expr, $icon:expr, $group:expr, $rank:expr $(, $field:ident: $value:expr)*) => {
        Command { $($field: $value,)* ..row($id, $label, $icon, $group, $rank) }
    }
}

const fn row(
    id: PickerActionId,
    label: &'static str,
    symbol: &'static str,
    group: &'static str,
    rank: u8,
) -> Command {
    Command {
        id,
        label,
        symbol,
        group,
        rank,

        short: None,
        shortcut: None,
        keys: NONE,
        repeat: false,
        web:None,
    }
}
ibis_core::picker_commands!(commands);

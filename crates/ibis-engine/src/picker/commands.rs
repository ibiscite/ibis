//! Picker commands, in shortcut order. Rank preserves browsing order, independently
//! of where a shortcut appears in Settings. Buttons have no bindable shortcut.
use super::actions::{Refusal, ScreenInput};
use crate::method::{Row, methods};
use crate::outputs;
use PickerActionId::*;
use PickerIntent as I;
use Refusal::*;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::{PickerSize, SettingsRowId, TextSize};
use ibis_core::contract::{ItemRef, LibraryKind};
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    None,
    Search,
    Reference,
    Occurrence,
}

#[derive(Clone, Copy)]
pub(crate) enum Link {
    Page,
    Zotero,
}

#[derive(Clone, Copy)]
pub(crate) enum Keywords {
    Literal(&'static str),
    Words(&'static str),
    Lookup,
}

#[derive(Clone, Copy)]
pub(crate) enum Run {
    Link(Link),
    Native,
    Placeholder,
    Deliver(DeliveryVariant),
    Session(fn() -> PickerIntent),
    Connection(fn() -> PickerIntent),
    Item(fn(ItemRef, Option<PickerEditTarget>) -> PickerIntent),
    Online,
    Sort(PickerSort, &'static str),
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

pub(super) struct Context<'a> {
    pub input: &'a ScreenInput<'a>,
    pub ready: bool,
    pub editor: bool,
    pub edit: Option<&'a PickerEditTarget>,
    pub can_format: bool,
    pub can_practice: bool,
    pub opens_zotero: bool,
    pub allows_files: bool,
    pub can_restyle: bool,
    pub in_word: bool,
    pub size: PickerSize,
}

pub(super) struct OnlineFacts {
    pub lookup: bool,
    pub consent: bool,
    pub doi: bool,
    pub url: bool,
    pub unsaved: bool,
    pub bibtex: bool,
    pub undo: bool,
    pub copy: bool,
    /// Chosen Zotero references without a key, and keys to save for them.
    pub keyless: bool,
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
    pub target: Target,
    pub run: Run,
    pub menu: bool,
    pub palette: bool,
    pub primary: bool,
    pub help: Option<&'static str>,
    pub palette_help: bool,
    pub keywords: Keywords,
    pub citation_menu: bool,
    pub via_palette: bool,
    pub web: Option<KeyList>,
    pub destination: Option<PickerRowAction>,
    pub remove: Option<&'static str>,
    pub(super) enabled: fn(&Context) -> bool,
    pub(super) shown: fn(&Context) -> bool,
    pub(super) checked: Option<fn(&Context) -> bool>,
    pub(super) online: Option<fn(&OnlineFacts) -> bool>,
    pub(super) refusal: Refusal,
}

impl Command {
    pub fn intent(&self, selected: Option<&ItemRef>, edit: Option<&PickerEditTarget>) -> Option<PickerIntent> {
        Some(match self.run {
            Run::Native | Run::Placeholder | Run::Link(_) | Run::Deliver(_) => return None,
            Run::Connection(bind) | Run::Session(bind) => bind(),
            Run::Item(bind) => bind(selected?.clone(), edit.filter(|t| Some(&t.item) == selected).cloned()),
            Run::Online => I::Online {
                command: self.id,
                sends: None,
            },
            Run::Sort(sort, _) => I::Sort { sort },
        })
    }
}

// Keep the three native icon names together with their command.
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
    ($id:ident, $label:expr, $icon:expr, $group:expr, $rank:expr, $when:expr, $why:expr $(, $field:ident: $value:expr)*) => {
        Command { $($field: $value,)* ..row($id, $label, $icon, $group, $rank, $when, $why) }
    }
}

const fn row(
    id: PickerActionId,
    label: &'static str,
    symbol: &'static str,
    group: &'static str,
    rank: u8,
    enabled: fn(&Context) -> bool,
    refusal: Refusal,
) -> Command {
    Command {
        id,
        label,
        symbol,
        group,
        rank,
        enabled,
        refusal,
        short: None,
        shortcut: None,
        keys: NONE,
        repeat: false,
        target: Target::None,
        run: Run::Native,
        menu: false,
        palette: true,
        primary: false,
        help: None,
        palette_help: false,
        keywords: Keywords::Literal(""),
        citation_menu: false,
        via_palette: false,
        web: None,
        destination: None,
        remove: None,
        shown: |_| true,
        checked: None,
        online: None,
    }
}

ibis_core::picker_commands!(commands);

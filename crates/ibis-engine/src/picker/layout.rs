//! Logical units at the default text size. Native shells scale these with text.

use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shells {
    All,
    Mac,
    MacAndLinux,
    Windows,
    WindowsAndLinux,
}

macro_rules! layout {
    ($($name:ident = $value:literal => $shells:ident),+ $(,)?) => {
        $(pub const $name: u32 = $value;)+
        pub const TOKENS: &[(&str, u32, Shells)] = &[$((stringify!($name), $name, Shells::$shells)),+];
    };
}

layout! {
    PICKER_MAC_WIDTH = 640 => Mac,
    PICKER_DESKTOP_WIDTH = 680 => WindowsAndLinux,
    PICKER_EMPTY_HEIGHT = 232 => WindowsAndLinux,
    PICKER_RESULTS_HEIGHT = 432 => All,
    PICKER_COMPACT_MAC_WIDTH = 560 => Mac,
    PICKER_COMPACT_DESKTOP_WIDTH = 600 => WindowsAndLinux,
    PICKER_LARGE_WIDTH = 760 => All,
    PICKER_LARGE_HEIGHT = 600 => All,
    PICKER_HEADER = 56 => WindowsAndLinux,
    PICKER_ROW = 52 => WindowsAndLinux,
    PICKER_COMPACT_ROW = 44 => WindowsAndLinux,
    PICKER_ROW_TARGET = 36 => WindowsAndLinux,
    PICKER_PREVIEW_ONE_LINE = 36 => WindowsAndLinux,
    PICKER_PREVIEW_TWO_LINES = 52 => WindowsAndLinux,
    PICKER_PREVIEW_LINES = 2 => WindowsAndLinux,
    PICKER_ACTION_ROW = 48 => WindowsAndLinux,
    PICKER_PALETTE_ROW = 38 => WindowsAndLinux,
    PICKER_INSET = 16 => All,
    PICKER_FORMAT_POPOVER = 320 => All,
    PICKER_FORMAT_POPOVER_GAP = 8 => WindowsAndLinux,
    PICKER_FORMAT_ROW = 34 => WindowsAndLinux,
    SETTINGS_WIDTH = 760 => MacAndLinux,
    SETTINGS_WINDOWS_WIDTH = 840 => Windows,
    SETTINGS_HEIGHT = 540 => All,
    SETTINGS_MIN_WIDTH = 560 => All,
    SETTINGS_MIN_HEIGHT = 400 => All,
    SETTINGS_SIDEBAR = 200 => WindowsAndLinux,
    SETTINGS_MAC_SIDEBAR = 240 => Mac,
    SETTINGS_SIDEBAR_BREAKPOINT = 680 => All,
    // Welcome fits a 1280 by 720 screen at any scale (Windows at 150% on
    // 1080p too): the page and its navigation, under the system title bar.
    WELCOME_WIDTH = 760 => All,
    WELCOME_HEIGHT = 520 => All,
    // Welcome's left column, which teaches; the right column takes the rest.
    WELCOME_COLUMN = 300 => All,
    SHEET_HEIGHT = 440 => Mac,
}

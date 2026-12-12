//! Logical units at the default text size. Native shells scale these with text.

macro_rules! layout {
    ($($name:ident = $value:literal),+ $(,)?) => {
        $(pub const $name: u32 = $value;)+
        pub const TOKENS: &[(&str, u32)] = &[$((stringify!($name), $name)),+];
    };
}

layout! {
    PICKER_MAC_WIDTH = 640,
    PICKER_DESKTOP_WIDTH = 680,
    PICKER_EMPTY_HEIGHT = 232,
    PICKER_RESULTS_HEIGHT = 432,
    PICKER_COMPACT_MAC_WIDTH = 560,
    PICKER_COMPACT_DESKTOP_WIDTH = 600,
    PICKER_LARGE_WIDTH = 760,
    PICKER_LARGE_HEIGHT = 600,
    PICKER_HEADER = 56,
    PICKER_ROW = 52,
    PICKER_COMPACT_ROW = 44,
    PICKER_ROW_TARGET = 36,
    PICKER_PREVIEW_ONE_LINE = 36,
    PICKER_PREVIEW_TWO_LINES = 52,
    PICKER_PREVIEW_LINES = 2,
    PICKER_ACTION_ROW = 48,
    PICKER_PALETTE_ROW = 38,
    PICKER_INSET = 16,
    PICKER_FORMAT_POPOVER = 320,
    PICKER_FORMAT_POPOVER_GAP = 8,
    PICKER_FORMAT_ROW = 34,
    SETTINGS_WIDTH = 760,
    SETTINGS_WINDOWS_WIDTH = 840,
    SETTINGS_HEIGHT = 540,
    SETTINGS_MIN_WIDTH = 560,
    SETTINGS_MIN_HEIGHT = 400,
    SETTINGS_SIDEBAR = 200,
    SETTINGS_MAC_SIDEBAR = 240,
    SETTINGS_SIDEBAR_BREAKPOINT = 680,
    // Welcome fits a 1280 by 720 screen at any scale (Windows at 150% on
    // 1080p too): the page and its navigation, under the system title bar.
    WELCOME_WIDTH = 760,
    WELCOME_HEIGHT = 520,
    // Welcome's left column, which teaches; the right column takes the rest.
    WELCOME_COLUMN = 300,
    SHEET_HEIGHT = 440,
}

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
    PICKER_RESULTS_HEIGHT = 400,
    PICKER_COMPACT_MAC_WIDTH = 560,
    PICKER_COMPACT_DESKTOP_WIDTH = 600,
    PICKER_LARGE_WIDTH = 760,
    PICKER_LARGE_HEIGHT = 600,
    PICKER_HEADER = 56,
    PICKER_ROW = 52,
    PICKER_COMPACT_ROW = 44,
    PICKER_ROW_TARGET = 36,
    PICKER_PREVIEW = 48,
    PICKER_PREVIEW_LINES = 2,
    PICKER_ACTION_ROW = 52,
    PICKER_INSET = 16,
    PICKER_FORMAT_POPOVER = 320,
    SETTINGS_WIDTH = 760,
    SETTINGS_HEIGHT = 540,
    SETTINGS_MIN_WIDTH = 560,
    SETTINGS_MIN_HEIGHT = 400,
    SETTINGS_SIDEBAR = 200,
    WELCOME_WIDTH = 520,
    WELCOME_HEIGHT = 400,
}

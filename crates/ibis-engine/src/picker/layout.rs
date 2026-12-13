//! Logical units at the default text size. Native shells scale these with text.

use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shells {
    All,
    Linux,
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
    PICKER_MIN_VISIBLE_ROWS = 3 => Linux,
    PICKER_LIST_HEADING = 28 => Linux,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picker::design::Scale;
    use crate::settings::declaration::Platform;

    #[test]
    fn picker_layout_budgets_leave_room_for_three_rows() {
        const { assert!(PICKER_MIN_VISIBLE_ROWS >= 3) };
        // The tallest fixed bands around a result list at default text size.
        // A notice can take up to one action row's height.
        let result_bands = PICKER_HEADER + PICKER_ACTION_ROW + PICKER_PREVIEW_TWO_LINES + PICKER_ACTION_ROW;
        for height in [PICKER_RESULTS_HEIGHT, PICKER_LARGE_HEIGHT] {
            for row in [PICKER_COMPACT_ROW, PICKER_ROW] {
                let needed = result_bands + PICKER_LIST_HEADING + PICKER_MIN_VISIBLE_ROWS * row;
                assert!(
                    height >= needed,
                    "results at height {height} with {row}-unit rows need {needed}"
                );
            }
            // Commands replace the citation shelf and footer. Formats keep
            // the footer and use its own list of shorter rows.
            let palette = PICKER_HEADER + PICKER_LIST_HEADING + PICKER_MIN_VISIBLE_ROWS * PICKER_PALETTE_ROW;
            let formats =
                PICKER_HEADER + PICKER_LIST_HEADING + PICKER_ACTION_ROW + PICKER_MIN_VISIBLE_ROWS * PICKER_FORMAT_ROW;
            assert!(height >= palette, "Commands at height {height} needs {palette}");
            assert!(
                height >= formats,
                "the format chooser at height {height} needs {formats}"
            );
        }
    }

    #[test]
    fn picker_header_and_footer_fit_each_systems_controls() {
        for platform in Platform::ALL {
            let scale = Scale::of(platform);
            assert!(
                PICKER_HEADER >= scale.search_height.max(scale.target),
                "{platform:?} header"
            );
            assert!(
                PICKER_ACTION_ROW >= scale.control.max(scale.target),
                "{platform:?} footer"
            );
        }
    }
}

//! Opening bounds and control minima in native units. Text wraps inside the frame.

use crate::settings::declaration::Platform;
use ibis_core::contract::settings::PickerSize;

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
    PICKER_MIN_WIDTH = 320 => Linux,
    PICKER_MIN_HEIGHT = 232 => Linux,
    PICKER_COMPACT_MAC_WIDTH = 560 => Mac,
    PICKER_COMPACT_DESKTOP_WIDTH = 600 => WindowsAndLinux,
    PICKER_HEADER = 56 => WindowsAndLinux,
    PICKER_ROW = 52 => WindowsAndLinux,
    PICKER_COMPACT_ROW = 44 => WindowsAndLinux,
    PICKER_PREVIEW_ONE_LINE = 36 => Linux,
    PICKER_ACTION_ROW = 48 => WindowsAndLinux,
    PICKER_PALETTE_ROW = 38 => WindowsAndLinux,
    PICKER_INSET = 16 => All,
    PICKER_FORMAT_POPOVER = 320 => Mac,
    PICKER_FORMAT_ROW = 34 => Windows,
    SETTINGS_WIDTH = 760 => MacAndLinux,
    SETTINGS_WINDOWS_WIDTH = 840 => Windows,
    SETTINGS_HEIGHT = 540 => All,
    SETTINGS_MIN_WIDTH = 320 => All,
    SETTINGS_MIN_HEIGHT = 240 => All,
    SETTINGS_SIDEBAR = 200 => Linux,
    SETTINGS_MAC_SIDEBAR = 240 => Mac,
    SETTINGS_SIDEBAR_BREAKPOINT = 680 => MacAndLinux,
    // The introduction's stage: a page the person recognises, with the desk around it.
    WELCOME_STAGE_WIDTH = 900 => Mac,
    WELCOME_STAGE_HEIGHT = 620 => Mac,
    WELCOME_WIDTH = 760 => WindowsAndLinux,
    WELCOME_HEIGHT = 540 => WindowsAndLinux,
    WELCOME_SIDE_PERCENT = 38 => WindowsAndLinux,
    WELCOME_MARK = 44 => WindowsAndLinux,
    SHEET_HEIGHT = 440 => Mac,
    // A PDF's page fits the width it has, less this on each side, up to the largest width.
    // It fits again whenever its window or sidebar changes, until the person zooms.
    READER_PAGE_MARGIN = 16 => All,
    READER_PAGE_MAX = 850 => All,
}

/// What stays below the results, top to bottom. Each app pins Search above and gives
/// the results the space left over. The one message comes first: when it leaves, the
/// results take its room and the citation and buttons stay where they are.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum PickerFooterBand {
    Notice,
    Citation,
    Actions,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct PickerFrame {
    pub width: u32,
    pub height: u32,
}

pub const PICKER_FOOTER: [PickerFooterBand; 3] = [
    PickerFooterBand::Notice,
    PickerFooterBand::Citation,
    PickerFooterBand::Actions,
];

/// The engine's size choice is the only input apart from platform. The shell
/// constrains this opening frame to the work area and text can scroll within it.
pub const fn picker_frame(platform: Platform, size: PickerSize) -> PickerFrame {
    const STANDARD_HEIGHT: u32 = 432;
    let (width, height) = match (platform, size) {
        (_, PickerSize::Large) => (760, 600),
        (Platform::MacOS, PickerSize::Compact) => (PICKER_COMPACT_MAC_WIDTH, STANDARD_HEIGHT),
        (Platform::MacOS, PickerSize::Standard) => (PICKER_MAC_WIDTH, STANDARD_HEIGHT),
        (_, PickerSize::Compact) => (PICKER_COMPACT_DESKTOP_WIDTH, STANDARD_HEIGHT),
        (_, PickerSize::Standard) => (680, STANDARD_HEIGHT),
    };
    PickerFrame { width, height }
}

/// First to yield through last to yield. Only the shell knows actual text
/// measurements, system chrome and the available work area.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum CollapseRole {
    Tools,
    Sample,
    Sidebar,
    Content,
}

pub const COLLAPSE_ORDER: [CollapseRole; 4] = [
    CollapseRole::Tools,
    CollapseRole::Sample,
    CollapseRole::Sidebar,
    CollapseRole::Content,
];

//! Opening bounds and control minima in native units. Text wraps inside the frame.

use crate::settings::declaration::Platform;
use ibis_core::contract::{
    picker::{PickerBox, PickerPlace, PickerPlaceRequest},
    settings::{OpeningPlacement, PickerSize},
};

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
    // The least a row takes: its title, then a byline, then a sentence.
    PICKER_ROW_SMALL = 36 => All,
    PICKER_ROW_MEDIUM = 56 => All,
    PICKER_ROW_LARGE = 80 => All,
    PICKER_PREVIEW_ONE_LINE = 36 => Linux,
    PICKER_ACTION_ROW = 48 => WindowsAndLinux,
    PICKER_PALETTE_ROW = 38 => WindowsAndLinux,
    PICKER_INSET = 16 => All,
    PICKER_SIDE_WIDTH = 340 => All,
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
    WELCOME_WIDTH = 760 => All,
    WELCOME_HEIGHT = 540 => All,
    WELCOME_SIDE_PERCENT = 38 => All,
    WELCOME_MARK = 44 => All,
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

/// Between the sentence and the picker.
const SENTENCE_GAP: i32 = 12;
/// Below this the picker shows no result, so it goes beside the sentence.
const LEAST_HEIGHT: i32 = PICKER_MIN_HEIGHT as i32;

pub(crate) fn place(request: &PickerPlaceRequest) -> PickerPlace {
    let PickerFrame { width, height } = picker_frame(Platform::HERE, request.size);
    place_sized(request, width as i32, height as i32)
}

/// Under the sentence the picker is never on it: it goes below, else above, shorter where there is
/// little room, else beside it.
fn place_sized(request: &PickerPlaceRequest, width: i32, height: i32) -> PickerPlace {
    use OpeningPlacement::*;
    let area = inset(request.area);
    let (right, bottom) = (area.x + area.width, area.y + area.height);
    let (width, height) = (width.min(area.width), height.min(area.height));
    let at = |x: i32, y: i32, width, height| PickerBox {
        x: x.clamp(area.x, right - width),
        y: y.clamp(area.y, bottom - height),
        width,
        height,
    };
    let centre = || {
        // A quarter down, as Spotlight sits.
        at(
            area.x + (area.width - width) / 2,
            area.y + area.height / 4 - PICKER_HEADER as i32 / 2,
            width,
            height,
        )
    };
    // One from another display, or a whole page taken for a sentence, places nothing.
    let sentence = request.sentence.filter(|line| {
        line.width >= 0
            && line.height > 0
            && line.x < right
            && line.x + line.width >= area.x
            && line.y < bottom
            && line.y + line.height > area.y
    });
    let under = |line: PickerBox| {
        let below = bottom - (line.y + line.height + SENTENCE_GAP);
        let above = line.y - SENTENCE_GAP - area.y;
        if below >= height || below >= LEAST_HEIGHT && below >= above {
            return Some(at(
                line.x,
                line.y + line.height + SENTENCE_GAP,
                width,
                height.min(below),
            ));
        }
        if above >= LEAST_HEIGHT {
            let height = height.min(above);
            return Some(at(line.x, line.y - SENTENCE_GAP - height, width, height));
        }
        let after = right - (line.x + line.width + SENTENCE_GAP);
        let before = line.x - SENTENCE_GAP - area.x;
        let room = after.max(before);
        (room >= PICKER_MIN_WIDTH as i32).then(|| {
            let width = width.min(room);
            let x = if after >= before {
                right - after
            } else {
                line.x - SENTENCE_GAP - width
            };
            at(x, line.y, width, height)
        })
    };
    let side = |right_side: bool| {
        let width = (PICKER_SIDE_WIDTH as i32).min(area.width);
        at(
            if right_side { right - width } else { area.x },
            area.y,
            width,
            area.height,
        )
    };
    let (frame, placement) = match request.placement {
        Sentence => match sentence.and_then(under) {
            Some(frame) => (frame, Sentence),
            None => (centre(), Centre),
        },
        // The other side when the sentence is under this one.
        Side => {
            let covers = |line: PickerBox| line.x + line.width > right - PICKER_SIDE_WIDTH as i32;
            let free = |line: PickerBox| line.x >= area.x + PICKER_SIDE_WIDTH as i32;
            (side(!sentence.is_some_and(|line| covers(line) && free(line))), Side)
        }
        Centre => (centre(), Centre),
        TopLeft => (at(area.x, area.y, width, height), TopLeft),
        TopRight => (at(right, area.y, width, height), TopRight),
        BottomLeft => (at(area.x, bottom, width, height), BottomLeft),
        BottomRight => (at(right, bottom, width, height), BottomRight),
    };
    PickerPlace { frame, placement }
}

fn inset(area: PickerBox) -> PickerBox {
    let margin = |length: i32| (PICKER_INSET as i32).min(length / 4).max(0);
    let (x, y) = (margin(area.width), margin(area.height));
    PickerBox {
        x: area.x + x,
        y: area.y + y,
        width: (area.width - 2 * x).max(1),
        height: (area.height - 2 * y).max(1),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: PickerBox = PickerBox {
        x: 100,
        y: 30,
        width: 1400,
        height: 900,
    };

    fn placed(placement: OpeningPlacement, area: PickerBox, sentence: Option<PickerBox>) -> PickerPlace {
        let request = PickerPlaceRequest {
            placement,
            size: PickerSize::Standard,
            area,
            sentence,
        };
        place_sized(&request, 640, 432)
    }

    fn line(x: i32, y: i32, width: i32, height: i32) -> PickerBox {
        PickerBox { x, y, width, height }
    }

    fn apart(a: PickerBox, b: PickerBox) -> bool {
        a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y
    }

    #[test]
    fn the_picker_never_covers_the_sentence_and_stays_on_the_display() {
        use OpeningPlacement::*;
        let mut looked = 0;
        for area in [AREA, line(-1280, 0, 1280, 720), line(0, 0, 1024, 600)] {
            for height in [18, 60, 200] {
                for down in (0..area.height - height).step_by(23) {
                    for across in (0..area.width - 300).step_by(97) {
                        let sentence = line(area.x + across, area.y + down, 300, height);
                        let found = placed(Sentence, area, Some(sentence));
                        let frame = found.frame;
                        assert_eq!(found.placement, Sentence, "{sentence:?}");
                        assert!(apart(frame, sentence), "{sentence:?} {frame:?}");
                        assert!(frame.x >= area.x && frame.x + frame.width <= area.x + area.width);
                        assert!(frame.y >= area.y && frame.y + frame.height <= area.y + area.height);
                        assert!(frame.height >= LEAST_HEIGHT && frame.width >= PICKER_MIN_WIDTH as i32);
                        looked += 1;
                    }
                }
            }
        }
        assert!(looked > 1000);
    }

    #[test]
    fn it_opens_below_then_above_and_in_the_middle_when_nobody_says_where() {
        use OpeningPlacement::*;
        let below = placed(Sentence, AREA, Some(line(300, 200, 500, 40)));
        assert_eq!(below.frame, line(300, 252, 640, 432));
        let above = placed(Sentence, AREA, Some(line(300, 700, 500, 40)));
        assert_eq!(above.frame, line(300, 256, 640, 432));
        let middle = placed(Centre, AREA, None);
        assert_eq!(middle.frame, line(480, 235, 640, 432));
        for sentence in [None, Some(line(3000, 200, 500, 40)), Some(line(300, 200, 0, 0))] {
            let found = placed(Sentence, AREA, sentence);
            assert_eq!((found.frame, found.placement), (middle.frame, Centre));
        }
        // Text that fills the display leaves no room beside it.
        assert_eq!(placed(Sentence, AREA, Some(line(110, 40, 1380, 880))).placement, Centre);
    }

    #[test]
    fn the_side_is_the_right_one_unless_the_sentence_is_there() {
        use OpeningPlacement::*;
        let right = line(1144, 46, 340, 868);
        assert_eq!(placed(Side, AREA, None).frame, right);
        assert_eq!(placed(Side, AREA, Some(line(300, 200, 500, 40))).frame, right);
        assert_eq!(placed(Side, AREA, Some(line(900, 200, 500, 40))).frame.x, 116);
        // Text across the whole display: either side covers some of it.
        assert_eq!(placed(Side, AREA, Some(line(110, 200, 1380, 40))).frame, right);
        assert_eq!(placed(BottomRight, AREA, None).frame, line(844, 482, 640, 432));
    }
}

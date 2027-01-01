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
    PICKER_COMPACT_DESKTOP_WIDTH = 600 => Linux,
    PICKER_HEADER = 56 => WindowsAndLinux,
    // The least a row takes: its title, then a byline, then a sentence.
    PICKER_ROW_SMALL = 36 => Linux,
    PICKER_ROW_MEDIUM = 56 => WindowsAndLinux,
    PICKER_ROW_LARGE = 80 => Linux,
    PICKER_PREVIEW_ONE_LINE = 36 => Linux,
    PICKER_ACTION_ROW = 48 => WindowsAndLinux,
    PICKER_PALETTE_ROW = 38 => WindowsAndLinux,
    PICKER_INSET = 16 => All,
    PICKER_SIDE_WIDTH = 340 => MacAndLinux,
    PICKER_FORMAT_POPOVER = 320 => Mac,
    SETTINGS_WIDTH = 840 => All,
    SETTINGS_HEIGHT = 620 => All,
    SETTINGS_MIN_WIDTH = 320 => All,
    SETTINGS_MIN_HEIGHT = 240 => All,
    SETTINGS_SIDEBAR = 200 => Linux,
    SETTINGS_MAC_SIDEBAR = 218 => Mac,
    SETTINGS_SIDEBAR_BREAKPOINT = 680 => MacAndLinux,
    // The introduction's stage: a page the person recognises, with the desk around it.
    WELCOME_STAGE_WIDTH = 900 => Mac,
    WELCOME_STAGE_HEIGHT = 620 => Mac,
    WELCOME_WIDTH = 760 => WindowsAndLinux,
    WELCOME_HEIGHT = 540 => Linux,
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
        // At the usual Windows density, each step gives two more results.
        // These are preferred bounds; placement still respects the writing area.
        (Platform::Windows, PickerSize::Compact) => (640, 428),
        (Platform::Windows, PickerSize::Standard) => (720, 556),
        (Platform::Windows, PickerSize::Large) => (840, 684),
        (_, PickerSize::Large) => (760, 600),
        (Platform::MacOS, PickerSize::Compact) => (PICKER_COMPACT_MAC_WIDTH, STANDARD_HEIGHT),
        (Platform::MacOS, PickerSize::Standard) => (PICKER_MAC_WIDTH, STANDARD_HEIGHT),
        (_, PickerSize::Compact) => (PICKER_COMPACT_DESKTOP_WIDTH, STANDARD_HEIGHT),
        (_, PickerSize::Standard) => (680, STANDARD_HEIGHT),
    };
    PickerFrame { width, height }
}

/// Between the sentence and the picker.
const SENTENCE_GAP: i32 = 8;
/// Below this the picker shows no result, so it goes beside the sentence.
const LEAST_HEIGHT: i32 = PICKER_MIN_HEIGHT as i32;

pub(crate) fn place(request: &PickerPlaceRequest) -> PickerPlace {
    let PickerFrame { width, height } = picker_frame(Platform::HERE, request.size);
    let dimension = |chosen: Option<u32>, usual: u32| i32::try_from(chosen.unwrap_or(usual)).unwrap_or(i32::MAX).max(1);
    place_sized(
        request,
        dimension(request.width, width),
        dimension(request.height, height),
    )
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
    let sentence = request.sentence.filter(|line| {
        line.width >= 0
            && line.height > 0
            && line.x < request.area.x + request.area.width
            && line.x + line.width.max(1) > request.area.x
            && line.y < request.area.y + request.area.height
            && line.y + line.height > request.area.y
    });
    let under = |line: PickerBox| {
        let below = bottom - (line.y + line.height + SENTENCE_GAP);
        let above = line.y - SENTENCE_GAP - area.y;
        let after = right - (line.x + line.width + SENTENCE_GAP);
        let before = line.x - SENTENCE_GAP - area.x;
        let beside = after.max(before);
        if below.max(above) < height.min(LEAST_HEIGHT)
            && (beside >= PICKER_MIN_WIDTH as i32 || below.max(above) <= 0 && beside > 0)
        {
            let width = width.min(beside);
            let x = if after >= before {
                right - after
            } else {
                line.x - SENTENCE_GAP - width
            };
            return Some(at(x, line.y, width, height));
        }
        // Keep the list steady across the page and the caret within its width.
        let document = request.document.unwrap_or(line);
        let centre = document.x + (document.width - width) / 2;
        let x = centre
            .max(line.x + line.width + PICKER_INSET as i32 - width)
            .min(line.x - PICKER_INSET as i32);
        if below >= height || below >= above && below > 0 {
            Some(at(x, bottom - below, width, height.min(below)))
        } else if above > 0 {
            let height = height.min(above);
            Some(at(x, line.y - SENTENCE_GAP - height, width, height))
        } else {
            None
        }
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
    let mut room = area;
    let (frame, placement) = match request.placement {
        Sentence => match sentence.and_then(under) {
            Some(frame) => {
                // When only the side fits, the paper may grow away from the line only.
                if let Some(line) = sentence
                    && frame.y < line.y + line.height
                    && frame.y + frame.height > line.y
                {
                    if frame.x >= line.x + line.width {
                        room.x = frame.x;
                        room.width = right - frame.x;
                    } else {
                        room.width = frame.x + frame.width - area.x;
                    }
                }
                (frame, Sentence)
            }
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
    let frame = match request.saved {
        Some(bar) if placement != Sentence => {
            if bar.x >= area.x && bar.x <= right - width && bar.y >= area.y && bar.y <= bottom - bar.height {
                at(bar.x, bar.y, width, height.min(bottom - bar.y))
            } else {
                centre()
            }
        }
        _ => frame,
    };
    room.y = frame.y;
    room.height = frame.height;
    PickerPlace { frame, placement, room }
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

    #[test]
    fn windows_sizes_grow_in_both_dimensions_and_fit_short_work_areas() {
        let [compact, standard, large] = [PickerSize::Compact, PickerSize::Standard, PickerSize::Large]
            .map(|size| picker_frame(Platform::Windows, size));
        assert!(compact.width < standard.width && standard.width < large.width);
        assert!(compact.height < standard.height && standard.height < large.height);
        let area = line(0, 0, 640, 360);
        let request = PickerPlaceRequest {
            placement: OpeningPlacement::Centre,
            size: PickerSize::Large,
            area,
            sentence: None,
            document: None,
            width: Some(large.width),
            height: Some(large.height),
            saved: None,
        };
        let frame = place(&request).frame;
        assert!(frame.width >= PICKER_MIN_WIDTH as i32 && frame.height >= LEAST_HEIGHT);
        assert!(
            frame.x >= 0
                && frame.y >= 0
                && frame.x + frame.width <= area.width
                && frame.y + frame.height <= area.height
        );
    }

    fn placed(placement: OpeningPlacement, area: PickerBox, sentence: Option<PickerBox>) -> PickerPlace {
        let request = PickerPlaceRequest {
            placement,
            size: PickerSize::Standard,
            area,
            sentence,
            document: None,
            width: None,
            height: None,
            saved: None,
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
                        assert!(apart(found.room, sentence), "{sentence:?} {frame:?}");
                        assert!(found.room.x >= area.x && found.room.x + found.room.width <= area.x + area.width);
                        assert!(frame.x >= found.room.x && frame.x + frame.width <= found.room.x + found.room.width);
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
    fn a_caret_in_the_margin_still_anchors_the_picker() {
        use OpeningPlacement::*;
        for caret in [line(0, 200, 1, 18), line(1279, 200, 1, 18), line(300, 0, 0, 14)] {
            let found = placed(Sentence, line(0, 0, 1280, 720), Some(caret));
            assert_eq!(found.placement, Sentence);
            assert!(apart(found.frame, caret));
        }
    }

    #[test]
    fn it_opens_below_then_above_and_in_the_middle_when_nobody_says_where() {
        use OpeningPlacement::*;
        let below = placed(Sentence, AREA, Some(line(300, 200, 500, 40)));
        assert_eq!(below.frame, line(230, 248, 640, 432));
        let above = placed(Sentence, AREA, Some(line(300, 700, 500, 40)));
        assert_eq!(above.frame, line(230, 260, 640, 432));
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
    fn the_document_stays_centred_and_the_whole_window_clears_the_line() {
        use OpeningPlacement::Sentence;
        let mut request = PickerPlaceRequest {
            placement: Sentence,
            size: PickerSize::Standard,
            area: AREA,
            sentence: Some(line(600, 200, 1, 20)),
            document: Some(line(300, 100, 900, 700)),
            width: Some(640),
            height: Some(432),
            saved: Some(line(120, 200, 640, 56)),
        };
        assert_eq!(place(&request).frame, line(430, 228, 640, 432));
        request.sentence = Some(line(900, 200, 1, 20));
        assert_eq!(place(&request).frame.x, 430);
        request.sentence = Some(line(310, 200, 1, 20));
        assert_eq!(place(&request).frame.x, 294);
        for sentence in [line(200, 400, 300, 20), line(200, 700, 1, 20), line(650, 210, 300, 540)] {
            request.sentence = Some(sentence);
            let PickerPlace { frame, room, .. } = place(&request);
            assert!(apart(room, sentence));
            assert!(room.x <= frame.x && frame.x + frame.width <= room.x + room.width);
        }
        request.sentence = None;
        assert_eq!(place(&request).frame, line(120, 200, 640, 432));
        request.saved = Some(line(120, 700, 640, 56));
        assert_eq!(place(&request).frame, line(120, 700, 640, 214));
        request.saved = Some(line(1300, 700, 640, 56));
        assert_eq!(
            place(&request).frame,
            placed(OpeningPlacement::Centre, AREA, None).frame
        );
    }

    #[test]
    fn a_short_display_still_keeps_the_line_clear() {
        let area = line(0, 0, 640, 400);
        let sentence = line(50, 190, 550, 20);
        let frame = placed(OpeningPlacement::Sentence, area, Some(sentence)).frame;
        assert_eq!(frame, line(16, 218, 608, 166));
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

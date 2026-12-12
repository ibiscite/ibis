//! Each system's design scale, as roles: the gaps, corners, control and text
//! sizes that docs/patterns.md "The scale" takes from the HIG on macOS, Fluent 2
//! and the WinUI theme resources on Windows, and libadwaita on GNOME. Shells
//! read these generated roles instead of typing numbers, and
//! `tests/design_scale.rs` keeps every gap, padding and corner a shell does
//! type on its own system's scale.

use crate::settings::declaration::Platform;

/// One system's roles, in that system's own unit: points on the Mac,
/// effective pixels on Windows, pixels on GNOME.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    /// Between an icon and its label, or a value and its unit.
    pub gap_tight: u32,
    /// Between related items in one group.
    pub gap_related: u32,
    /// Between groups, and a card's inset.
    pub gap_group: u32,
    /// Between sections, and a window's side inset.
    pub gap_section: u32,
    /// Around a page.
    pub gap_page: u32,
    /// Menu items, keycaps and other small shapes.
    pub radius_small: u32,
    /// Buttons, entries, list items and chips.
    pub radius_control: u32,
    /// Cards, boxed lists, popovers.
    pub radius_card: u32,
    /// Windows and the picker panel.
    pub radius_window: u32,
    /// A standard button or entry's height.
    pub control: u32,
    /// The smallest pointer target.
    pub target: u32,
    /// The picker's search field: its height and text size.
    pub search_height: u32,
    pub search_text: u32,
    /// A result row's title and byline text sizes.
    pub row_title_text: u32,
    pub byline_text: u32,
    /// An icon inside a control, and in a list's lead column.
    pub icon_control: u32,
    pub icon_lead: u32,
}

impl Scale {
    pub const fn of(platform: Platform) -> Self {
        match platform {
            Platform::MacOS => Self {
                gap_tight: 4,
                gap_related: 8,
                gap_group: 12,
                gap_section: 16,
                gap_page: 24,
                radius_small: 6,
                radius_control: 8,
                radius_card: 12,
                radius_window: 16,
                control: 28,
                target: 24,
                search_height: 28,
                search_text: 18,
                row_title_text: 13,
                byline_text: 11,
                icon_control: 16,
                icon_lead: 20,
            },
            Platform::Windows => Self {
                gap_tight: 4,
                gap_related: 8,
                gap_group: 12,
                gap_section: 16,
                gap_page: 24,
                radius_small: 4,
                radius_control: 4,
                radius_card: 8,
                radius_window: 8,
                control: 32,
                target: 32,
                search_height: 40,
                search_text: 18,
                row_title_text: 14,
                byline_text: 13,
                icon_control: 16,
                icon_lead: 20,
            },
            Platform::Linux => Self {
                gap_tight: 6,
                gap_related: 6,
                gap_group: 12,
                gap_section: 18,
                gap_page: 24,
                radius_small: 6,
                radius_control: 9,
                radius_card: 12,
                radius_window: 15,
                control: 34,
                target: 34,
                search_height: 40,
                search_text: 18,
                row_title_text: 14,
                byline_text: 13,
                icon_control: 16,
                icon_lead: 16,
            },
        }
    }

    /// The roles by name, for the generated per-system files.
    pub fn roles(self) -> [(&'static str, u32); 17] {
        [
            ("GAP_TIGHT", self.gap_tight),
            ("GAP_RELATED", self.gap_related),
            ("GAP_GROUP", self.gap_group),
            ("GAP_SECTION", self.gap_section),
            ("GAP_PAGE", self.gap_page),
            ("RADIUS_SMALL", self.radius_small),
            ("RADIUS_CONTROL", self.radius_control),
            ("RADIUS_CARD", self.radius_card),
            ("RADIUS_WINDOW", self.radius_window),
            ("CONTROL", self.control),
            ("TARGET", self.target),
            ("SEARCH_HEIGHT", self.search_height),
            ("SEARCH_TEXT", self.search_text),
            ("ROW_TITLE_TEXT", self.row_title_text),
            ("BYLINE_TEXT", self.byline_text),
            ("ICON_CONTROL", self.icon_control),
            ("ICON_LEAD", self.icon_lead),
        ]
    }

    /// The gaps a shell may type for spacing, margins and padding: the
    /// system's steps, plus none and a hairline.
    pub fn gaps(self) -> Vec<u32> {
        let mut steps = vec![
            0,
            1,
            self.gap_tight,
            self.gap_related,
            self.gap_group,
            self.gap_section,
            self.gap_page,
        ];
        // Windows' 4 epx grid goes on to 32 and 40 for page margins.
        if self.gap_tight == 4 {
            steps.extend([32, 40, 48]);
        } else {
            steps.extend([30, 36, 48]);
        }
        steps.sort_unstable();
        steps.dedup();
        steps
    }

    /// The corners a shell may type: none and its four radii. A capsule is
    /// written as the system's own capsule (999 px in GTK CSS), not a number.
    pub fn corners(self) -> Vec<u32> {
        let mut corners = vec![
            0,
            self.radius_small,
            self.radius_control,
            self.radius_card,
            self.radius_window,
        ];
        corners.sort_unstable();
        corners.dedup();
        corners
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_system_has_rising_gaps_and_nested_corners() {
        for platform in Platform::ALL {
            let scale = Scale::of(platform);
            let gaps = [
                scale.gap_tight,
                scale.gap_related,
                scale.gap_group,
                scale.gap_section,
                scale.gap_page,
            ];
            assert!(gaps.windows(2).all(|pair| pair[0] <= pair[1]), "{platform:?}");
            // A control sits inside a card inside a window: corners nest.
            assert!(scale.radius_small <= scale.radius_control);
            assert!(scale.radius_control <= scale.radius_card && scale.radius_card <= scale.radius_window);
            assert!(scale.target <= scale.control && scale.search_text > scale.row_title_text);
        }
    }
}

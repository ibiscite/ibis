//! Each system's design scale, as roles: the gaps, corners, control and text
//! sizes that docs/patterns.md "The scale" takes from the HIG on macOS, Fluent 2
//! and the WinUI theme resources on Windows, and libadwaita on GNOME. Shells
//! read these generated roles instead of typing numbers, and
//! `tests/design_scale["RS"]` checks that shells name a role for custom spacing and corners.

use crate::settings::declaration::Platform;

/// Mac points, Windows effective pixels and GNOME pixels, in that order.
const ROLES: [(&str, [u32; 3]); 17] = [
    // Between an icon and its label, or a value and its unit.
    ("GAP_TIGHT", [4, 4, 6]),
    // Between related items in one group.
    ("GAP_RELATED", [8, 8, 6]),
    // Between groups, and a card's inset.
    ("GAP_GROUP", [12, 12, 12]),
    // Between sections, and a window's side inset.
    ("GAP_SECTION", [16, 16, 18]),
    // Around a page.
    ("GAP_PAGE", [24, 24, 24]),
    // Menu items, keycaps and other small shapes.
    ("RADIUS_SMALL", [6, 4, 6]),
    // Buttons, entries, list items and chips.
    ("RADIUS_CONTROL", [8, 4, 9]),
    // Cards, boxed lists, popovers.
    ("RADIUS_CARD", [12, 8, 12]),
    // Windows and the picker panel.
    ("RADIUS_WINDOW", [16, 8, 15]),
    // A standard button or entry's height.
    ("CONTROL", [28, 32, 34]),
    // The smallest pointer target.
    ("TARGET", [24, 32, 34]),
    // The picker's search field: its height and text size.
    ("SEARCH_HEIGHT", [28, 40, 40]),
    ("SEARCH_TEXT", [18, 18, 18]),
    // A result row's title and byline text sizes.
    ("ROW_TITLE_TEXT", [13, 14, 14]),
    ("BYLINE_TEXT", [11, 13, 13]),
    // An icon inside a control, and in a list's lead column.
    ("ICON_CONTROL", [16, 16, 16]),
    ("ICON_LEAD", [20, 20, 16]),
];

pub fn roles(platform: Platform) -> [(&'static str, u32); 17] {
    let column = match platform {
        Platform::MacOS => 0,
        Platform::Windows => 1,
        Platform::Linux => 2,
    };
    ROLES.map(|(role, sizes)| (role, sizes[column]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_system_has_rising_gaps_and_nested_corners() {
        for platform in Platform::ALL {
            let scale: std::collections::BTreeMap<_, _> = roles(platform).into_iter().collect();
            let gaps = [
                scale["GAP_TIGHT"],
                scale["GAP_RELATED"],
                scale["GAP_GROUP"],
                scale["GAP_SECTION"],
                scale["GAP_PAGE"],
            ];
            assert!(gaps.windows(2).all(|pair| pair[0] <= pair[1]), "{platform:?}");
            // A control sits inside a card inside a window: corners nest.
            assert!(scale["RADIUS_SMALL"] <= scale["RADIUS_CONTROL"]);
            assert!(scale["RADIUS_CONTROL"] <= scale["RADIUS_CARD"] && scale["RADIUS_CARD"] <= scale["RADIUS_WINDOW"]);
            assert!(scale["TARGET"] <= scale["CONTROL"] && scale["SEARCH_TEXT"] > scale["ROW_TITLE_TEXT"]);
        }
    }
}

import SwiftUI

/// The picker's own search line and two of its rows, one selected and one
/// plain, so the preview shows exactly what the settings above it change.
struct AppearancePreview: View {
    let preferences: SettingsPreferences

    var body: some View {
        let scale = PickerScale(preferences.textSize)
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: scale.iconGap) {
                let font = scale.searchFont
                SearchFieldGlyph(icon: preferences.searchIcon, font: font)
                Text(verbatim: "shoreline").font(Font(font))
                Spacer()
            }
            .padding(.horizontal, scale.inset)
            .padding(.vertical, scale.spacing)
            ForEach(Array(Self.rows.enumerated()), id: \.offset) { index, row in
                ResultRow(row: row, highlighted: index == 0, emphasized: index == 0, added: false,
                          note: index == 1 ? "p. 417" : nil, number: nil, density: preferences.density,
                          showItemType: preferences.showItemType)
            }
        }
        .padding(.bottom, scale.rowInset)
        .floatingSurface()
        .environment(\.colorScheme, scheme ?? systemScheme)
        .environment(\.pickerScale, scale)
        .tint(preferences.accent.pickerColor(contrast))
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.colorScheme) private var systemScheme

    private var scheme: ColorScheme? {
        switch preferences.appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    // Invented sample records; nothing here comes from a library.
    private static let rows: [PickerRow] = [
        sample("shore", "Shorelines in Motion", "Okafor & Lin · Coastal Studies", "2019", .article),
        sample("tide", "Reading the Tide Line", "Vale · Harbour Press", "2021", .book),
    ]

    private static func sample(_ key: String, _ title: String, _ byline: String, _ year: String?,
                               _ kind: PickerRowKind) -> PickerRow {
        PickerRow(authorCount: 1, authors: [], bylines: [byline], citationKey: key, cite: key, command: nil, dateText: year,
                  firstAuthor: nil, flag: nil,
                  fullByline: byline, id: ItemRef(key: key, library: "sample"), itemType: nil, journal: nil,
                  kind: kind, kindLabel: "", matchReasons: [], title: title, year: year)
    }
}

import SwiftUI

/// The picker's own search line and two of its rows, one selected and one
/// plain, so the preview shows exactly what the settings above it change.
struct AppearancePreview: View {
    let appearance: Appearance
    let density: Density
    let searchGlyph: SearchGlyph

    var body: some View {
        let grid = PickerGrid(s: 0.9)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                if searchGlyph != .none {
                    SearchFieldGlyph(kind: searchGlyph, grid: grid).padding(.trailing, grid.title - grid.edge - grid.icon)
                }
                Text(verbatim: "shoreline").font(.system(size: grid.query))
                Spacer(minLength: 0)
            }
            .padding(.leading, grid.edge)
            .frame(height: grid.header * 0.8)
            ForEach(Array(Self.rows.enumerated()), id: \.offset) { index, row in
                ResultRow(row: row, highlighted: index == 0, emphasized: index == 0, added: false,
                          note: nil, number: nil, density: density, grid: grid)
            }
        }
        .padding(.vertical, 8 * grid.s)
        .systemGlass(corner: 20)
        .environment(\.colorScheme, scheme ?? systemScheme)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    @Environment(\.colorScheme) private var systemScheme

    private var scheme: ColorScheme? {
        switch appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    // Invented records from the review library, with the byline choices the
    // engine writes for them (`bylines` in the engine's picker), longest first.
    private static let rows: [PickerRow] = [
        sample("okafor2019", "Shorelines in motion: sediment, memory and the invented coast",
               authors: ["Adaeze Okafor", "Wei Lin"], journal: "Journal of Imaginary Coasts", year: "2019",
               bylines: ["Adaeze Okafor, Wei Lin · Journal of Imaginary Coasts", "Okafor, Lin · Journal of Imaginary Coasts",
                         "Adaeze Okafor, Wei Lin", "Okafor, Lin", "Okafor et al.", "Okafor"], kind: .article),
        sample("vale2021", "Reading the tide line", authors: ["Mira Vale"], journal: "Harbour Press", year: "2021",
               bylines: ["Mira Vale · Harbour Press", "Vale · Harbour Press", "Mira Vale", "Vale"], kind: .book),
    ]

    private static func sample(_ key: String, _ title: String, authors: [String], journal: String, year: String,
                               bylines: [String], kind: PickerRowKind) -> PickerRow {
        PickerRow(authorCount: UInt64(authors.count), authors: authors, bylines: bylines, citationKey: key, cite: key,
                  dateText: year, firstAuthor: authors.first, fullByline: "\(authors.joined(separator: ", ")) · \(year) · \(journal)",
                  id: ItemRef(key: key, library: "sample"), itemType: nil, journal: journal,
                  kind: kind, kindLabel: "", matchReasons: [], title: title, year: year)
    }
}

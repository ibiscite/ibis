import SwiftUI

/// ⌘/ shows the shortcuts inside the picker, in place of the results: the
/// groups flow down two balanced columns, as the format chooser takes the same
/// place. Esc, ⌘/ or the close button returns to the search.
struct PickerKeyboardHelp: View {
    @Environment(\.pickerLayout) private var scale
    let keys: [PickerKey]
    let title: String
    /// The height left for the grid; it scrolls past that.
    let room: CGFloat
    let close: () -> Void
    @State private var height: CGFloat = 0

    /// A group's heading or one of its shortcuts: one line of a column.
    private enum Line: Hashable {
        case heading(String)
        case key(PickerKey)
    }

    /// The groups as lines in two columns, cut only between whole groups, where
    /// the columns come closest to the same number of lines. Every area shows
    /// once, with all its shortcuts under it.
    private var columns: [[Line]] {
        let groups: [[Line]] = keys.reduce(into: [(name: String?, keys: [PickerKey])]()) { groups, key in
            if let index = groups.firstIndex(where: { $0.name == key.group }) { groups[index].keys.append(key) }
            else { groups.append((key.group, [key])) }
        }
        .map { group in (group.name.map { [Line.heading($0)] } ?? []) + group.keys.map(Line.key) }
        // The lines before each place a cut can go; on a tie the first column takes more.
        let before = groups.reduce(into: [0]) { $0.append($0[$0.count - 1] + $1.count) }
        let total = before[before.count - 1]
        let split = before.indices.reversed().min { abs(2 * before[$0] - total) < abs(2 * before[$1] - total) } ?? 0
        return [Array(groups[..<split].joined()), Array(groups[split...].joined())]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            // The guide's heading on the picker's columns, as a card's: symbol, title, close.
            PickerIconLine {
                PickerSymbol(name: "keyboard").macTextStyle(.headline).foregroundStyle(.secondary)
                    .measured("card.icon help")
            } content: {
                Text(title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                    .measured("help.title")
            } trailing: {
                RowButton(symbol: "xmark", label: .shortcutCardClose, ink: .secondary, animatesSymbol: false, perform: close)
            }
            ScrollView {
                // Two even halves. In each, a key group trails in its key column a short gap
                // from its label, and every line is one height, so the halves keep one rhythm.
                HStack(alignment: .top, spacing: scale.columnGap) {
                    ForEach(Array(columns.enumerated()), id: \.offset) { _, column in
                        Grid(alignment: .leading, horizontalSpacing: scale.spacing, verticalSpacing: 0) {
                            ForEach(column, id: \.self) { line in GridRow { cells(line) } }
                        }
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                    }
                }
                .onGeometryChange(for: CGFloat.self) { ceil($0.size.height) } action: { height = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(height: max(1, min(height, room - 3 * scale.spacing - scale.iconWidth)))
            .padding(.leading, scale.titleInset - scale.inset)
        }
        .padding(.horizontal, scale.inset)
        .padding(.bottom, scale.inset)
    }

    /// A key cap's height and the gap below it.
    private var lineHeight: CGFloat { scale.iconWidth - scale.tightSpacing / 2 }

    /// A line's two grid cells: the key group and its label, or a heading across both.
    @ViewBuilder private func cells(_ line: Line) -> some View {
        switch line {
        case let .heading(name):
            SectionHeading(title: name)
                .gridCellColumns(2)
        case let .key(key):
            HStack(spacing: scale.tightSpacing) {
                ForEach(key.keys, id: \.self) { chord in
                    PickerKeycap(glyph: PickerActionKey(chord)?.glyph ?? chord.key)
                }
            }
            .frame(height: lineHeight)
            .gridColumnAlignment(.trailing)
            .accessibilityHidden(true)
            Text(key.label).macTextStyle(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .help(key.label)
                .accessibilityValue(key.keys.map(\.words).joined(separator: ", "))
        }
    }
}

import AppKit
import SwiftUI

/// A system button for a notice, an empty state, or a footer menu.
struct PickerTextAction: View {
    enum Style { case bordered, prominent, menu }

    let title: String
    let grid: PickerGrid
    let style: Style
    let perform: () -> Void

    /// Keys are never drawn beside a button: they live in its help tag and in menus.
    init(_ title: String, grid: PickerGrid, style: Style = .bordered, perform: @escaping () -> Void) {
        self.title = title
        self.grid = grid
        self.style = style
        self.perform = perform
    }

    var body: some View {
        switch style {
        case .bordered:
            button.buttonStyle(.bordered).controlSize(.small)
        case .prominent:
            button.buttonStyle(.borderedProminent).tint(PickerGrid.selectionFill)
        case .menu:
            button.buttonStyle(.bordered)
        }
    }

    private var button: some View {
        Button(action: perform) {
            if style == .menu {
                HStack(spacing: 3 * grid.s) {
                    Text(title).lineLimit(1)
                    Image(systemName: "chevron.up.chevron.down")
                        .pickerSymbol(.chevron, grid)
                        .accessibilityHidden(true)
                }
            } else {
                Text(title).font(grid.textFont(.action)).lineLimit(1)
            }
        }
    }
}

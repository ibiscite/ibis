import AppKit
import SwiftUI

/// A text button on picker glass: a small bordered button for an action in a notice or an
/// empty state, the default button, or a borderless footer command.
struct PickerTextAction: View {
    enum Style { case bordered, prominent, command, menu }

    @Environment(\.isEnabled) private var isEnabled

    let title: String
    let grid: PickerGrid
    let style: Style
    let key: String?
    let icon: NSImage?
    let perform: () -> Void

    init(_ title: String, grid: PickerGrid, style: Style = .bordered, key: String? = nil,
         icon: NSImage? = nil, perform: @escaping () -> Void) {
        self.title = title
        self.grid = grid
        self.style = style
        self.key = key
        self.icon = icon
        self.perform = perform
    }

    var body: some View {
        switch style {
        case .bordered:
            button.buttonStyle(.bordered).controlSize(.small)
        case .prominent:
            button.buttonStyle(.borderedProminent).tint(PickerGrid.selectionFill)
        case .command, .menu:
            button.buttonStyle(.borderless)
        }
    }

    private var button: some View {
        Button(action: perform) {
            HStack(spacing: (style == .menu ? 3 : 5) * grid.s) {
                if let icon {
                    Image(nsImage: icon).resizable().frame(width: 16 * grid.s, height: 16 * grid.s)
                        .accessibilityHidden(true)
                }
                label
                if style == .menu {
                    Image(systemName: "chevron.up.chevron.down")
                        .pickerSymbol(.chevron, grid)
                        .accessibilityHidden(true)
                }
                if let key { KeyCap(key, grid: grid, selected: isEnabled && style == .prominent, enabled: isEnabled) }
            }
        }
    }
    @ViewBuilder private var label: some View {
        let text = Text(title).font(grid.textFont(.action)).lineLimit(1)
        if style == .prominent || style == .bordered { text }
        else { text.foregroundStyle(grid.textColor(isEnabled ? .action : .quiet)) }
    }

}

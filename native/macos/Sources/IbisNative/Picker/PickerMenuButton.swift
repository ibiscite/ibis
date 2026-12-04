import AppKit
import SwiftUI

/// A bordered button that opens a menu: the format and the references count.
struct PickerMenuButton: View {
    let title: String
    let grid: PickerGrid
    let perform: () -> Void

    init(_ title: String, grid: PickerGrid, perform: @escaping () -> Void) {
        self.title = title
        self.grid = grid
        self.perform = perform
    }

    var body: some View {
        Button(action: perform) {
            HStack(spacing: 3 * grid.s) {
                Text(title).lineLimit(1)
                Image(systemName: "chevron.up.chevron.down")
                    .pickerSymbol(.chevron, grid)
                    .accessibilityHidden(true)
            }
        }
        .buttonStyle(.bordered)
    }
}

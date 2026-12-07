import SwiftUI

struct ReferenceListRow: View {
    @ObservedObject var store: PickerStore
    let detail: String
    let grid: PickerGrid

    var body: some View {
        Button {
            store.run(.referenceList)
        } label: {
            HStack(spacing: 10 * grid.s) {
                Image(systemName: "list.bullet.rectangle")
                    .frame(width: grid.icon)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2 * grid.s) {
                    Text(store.title(.referenceList)).pickerText(.body, grid)
                    Text(detail).pickerText(.quiet, grid)
                }
                .lineLimit(1)
            }
            .padding(.leading, grid.edge)
            .padding(.trailing, grid.trailing)
            .frame(maxWidth: .infinity, alignment: .leading)
            .frame(height: grid.row(.compact))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!store.canRun(.referenceList))
        .accessibilityLabel(store.title(.referenceList))
        .accessibilityHint(detail)
    }
}

import SwiftUI

struct ReferenceListRow: View {
    let store: PickerStore
    let detail: String

    var body: some View {
        Button {
            store.run(.referenceList)
        } label: {
            PickerIconLine(alignment: .center) {
                Image(systemName: "list.bullet.rectangle")
                    .macTextStyle(.body)
                    .accessibilityHidden(true)
            } content: {
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    Text(store.title(.referenceList)).macTextStyle(.headline)
                    Text(detail).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                }
                .lineLimit(1)
            } trailing: {
                EmptyView()
            }
            .pickerRow(compact: true)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!store.canRun(.referenceList))
        .accessibilityLabel(store.title(.referenceList))
        .accessibilityHint(detail)
    }
}

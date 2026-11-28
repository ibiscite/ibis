import SwiftUI

struct ResumedDraftLine: View {
    let text: String
    let grid: PickerGrid
    let startOver: () -> Void

    var body: some View {
        HStack(spacing: 5 * grid.s) {
            Text(text).foregroundStyle(.secondary).lineLimit(1)
            Text("·").foregroundStyle(.secondary).accessibilityHidden(true)
            Button(action: startOver) {
                HStack(spacing: 4 * grid.s) {
                    Text(PickerWords.text(.startOver))
                    Text("⌘⌫").foregroundStyle(.secondary).accessibilityHidden(true)
                }
                .fixedSize()
            }
            .buttonStyle(.link)
        }
        .font(grid.font(12))
        .padding(.leading, grid.title)
        .padding(.trailing, grid.trailing)
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: grid.hint, alignment: .top)
    }
}

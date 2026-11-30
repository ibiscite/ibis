import SwiftUI

extension PickerIntent {
    var practiceRequest: PickerPracticeRequest? {
        switch self {
        case let .type(query): .type(query: query)
        case let .move(step): .move(step: step)
        case let .highlight(item): .highlight(item: item)
        default: nil
        }
    }
}

/// Practice has a preview and an in-app result, with no copy or paste control.
struct PickerPracticeLine: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid

    var body: some View {
        HStack(spacing: 12 * grid.s) {
            let result = store.practiceResult
            Text(PickerWords.text(result?.completed == nil ? .sampleReferences : .practiceResult))
                .pickerText(.quiet, grid)
            if let citation = result?.completed ?? result?.preview?.text {
                Text(citation)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            if result?.preview != nil, result?.completed == nil {
                Button { store.deliver() } label: {
                    HStack(spacing: 5 * grid.s) {
                        Text(PickerWords.text(.practiceConfirm))
                        KeyCap("↩", grid: grid, selected: true)
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(PickerGrid.selectionFill)
                .disabled(result?.state.query != store.query)
                .accessibilityHint(PickerWords.text(.returnKey))
            }
            Button(PickerWords.text(.ownLibrary)) { store.choosePickerLibrary() }
                .buttonStyle(.link)
        }
        .pickerText(.body, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.footer)
    }
}

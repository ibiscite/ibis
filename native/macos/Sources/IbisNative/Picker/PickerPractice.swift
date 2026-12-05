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
                PickerTextAction(PickerWords.text(.practiceConfirm), grid: grid, style: .prominent) {
                    store.deliver()
                }
                .help(PickerWords.text(.practiceConfirm) + "  ↩")
                .disabled(result?.state.query != store.query)
                .accessibilityHint(PickerWords.text(.returnKey))
            }
            PickerTextAction(PickerWords.text(.ownLibrary), grid: grid) { store.choosePickerLibrary() }
        }
        .pickerText(.body, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.footer)
    }
}

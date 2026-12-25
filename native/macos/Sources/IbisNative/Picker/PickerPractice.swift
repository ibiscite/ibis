import SwiftUI

extension PickerIntent {
    var practiceRequest: PickerPracticeRequest? {
        switch self {
        case let .type(query): .type(query: query)
        case .add: .add
        case let .move(_, step): .move(step: step)
        case let .highlight(item): .highlight(item: item)
        default: nil
        }
    }
}

/// Practice has a preview and an in-app result, with no copy or paste control.
/// The footer names the sample library once, as the menu that leaves it.
struct PickerPracticeLine: View {
    @Environment(\.pickerLayout) private var scale
    @ObservedObject var store: PickerStore

    var body: some View {
        HStack(spacing: scale.spacing) {
            let result = store.practiceResult
            Menu(PickerWords.text(.sampleReferences)) {
                Button(PickerWords.text(.useOwnLibrary)) { store.choosePickerLibrary() }
            }
            .menuStyle(.button)
            .fixedSize()
            .anchor(.recoveryAction("Sample References"), if: ReviewState.requested != nil)
            if let citation = result?.completed ?? result?.preview?.text {
                Text(citation)
                    .measured("practice.citation")
                    .lineLimit(1)
                    .foregroundStyle(result?.completed == nil ? .primary : .secondary)
                    .help(PickerWords.text(.practiceResult))
            }
            Spacer(minLength: 0)
            if store.screen?.enterAction == .deliver, result?.preview != nil, result?.completed == nil {
                Button(PickerWords.text(.practiceConfirm)) {
                    store.deliver()
                }
                .buttonStyle(.borderedProminent)
                .anchor(.systemButton, if: ReviewState.requested != nil)
                .help(PickerWords.text(.practiceConfirm) + "  ↩")
                .disabled(result?.state.query != store.query)
                .accessibilityHint(PickerWords.text(.returnKey))
            }
        }
        .buttonStyle(.bordered)
        .controlSize(scale.footerControlSize)
    }
}

import SwiftUI

enum FormatExplanation {
    case loading
    case ready(PickerWhyFormat)
    case unavailable(String)
}

struct WhyFormatPopover: View {
    let explanation: FormatExplanation
    let title: String
    let grid: PickerGrid
    let useOnce: (String?) -> Void
    let makeDefault: (PickerChangeFormatRequest) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: grid.rowInset) {
            switch explanation {
            case .loading:
                ProgressView(title).controlSize(.small)
            case let .unavailable(message):
                Text(title).pickerText(.panelTitle, grid)
                Text(message)
            case let .ready(comparison):
                Text(comparison.title).pickerText(.panelTitle, grid).accessibilityAddTraits(.isHeader)
                Text(comparison.reason)
                ForEach(comparison.options, id: \.label) { option in
                    Divider()
                    VStack(alignment: .leading, spacing: 6 * grid.s) {
                        Text(option.name).fontWeight(.semibold)
                        Text(option.label).pickerText(.quiet, grid)
                        Text(option.text ?? PickerWords.text(.formatPreviewUnavailable))
                            .textSelection(.enabled)
                        ViewThatFits(in: .horizontal) {
                            HStack { actions(option, comparison) }
                            VStack(alignment: .leading) { actions(option, comparison) }
                        }
                        .controlSize(.regular)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .pickerText(.body, grid)
        .fixedSize(horizontal: false, vertical: true)
        .padding(grid.edge)
        .frame(width: 360 + 60 * (grid.s - 1), alignment: .leading)
    }

    @ViewBuilder private func actions(_ option: PickerWhyOption, _ comparison: PickerWhyFormat) -> some View {
        if let once = option.useOnce {
            Button(comparison.useOnceLabel) { useOnce(once.id) }
                .accessibilityLabel("\(comparison.useOnceLabel) · \(option.name)")
        }
        if let save = option.makeDefault {
            Button(comparison.makeDefaultLabel) { makeDefault(save) }
                .accessibilityLabel("\(comparison.makeDefaultLabel) · \(option.name)")
        }
    }
}

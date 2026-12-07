import SwiftUI

enum FormatExplanation {
    case loading
    case ready(PickerWhyFormat)
    case unavailable(String)
}

struct FormatExplanationView: View {
    let explanation: FormatExplanation
    let title: String
    let useOnce: (String?) -> Void
    let makeDefault: (PickerChangeFormatRequest) -> Void
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            switch explanation {
            case .loading:
                ProgressView(title).controlSize(scale.chipControlSize)
            case let .unavailable(message):
                Text(title).macTextStyle(.headline)
                Text(message)
            case let .ready(comparison):
                Text(comparison.title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                Text(comparison.reason)
                ForEach(comparison.options, id: \.label) { option in
                    Divider()
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        Text(option.name).fontWeight(.semibold)
                        Text(option.label).macTextStyle(.subheadline).foregroundStyle(.secondary)
                        Text(option.text ?? PickerWords.text(.formatPreviewUnavailable))
                            .textSelection(.enabled)
                        ViewThatFits(in: .horizontal) {
                            HStack { actions(option, comparison) }
                            VStack(alignment: .leading) { actions(option, comparison) }
                        }
                        .controlSize(scale.cardControlSize)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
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

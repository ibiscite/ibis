import SwiftUI

/// Give the controls their native width. When that leaves only a sliver for
/// the label, move the controls below it without replacing a focused field.
struct SettingsFormRow: LabeledContentStyle {
    @Environment(\.dynamicTypeSize) private var size

    func makeBody(configuration: Configuration) -> some View {
        SettingsRowLayout(readingWidth: size > .large ? 200 : 176) {
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                configuration.label
            }
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: DesignTokens.gapRelated) {
                configuration.content
            }
        }
        .frame(minHeight: MacLayout.settingsRowHeight - DesignTokens.gapRelated)
    }
}

private struct SettingsRowLayout: Layout {
    let readingWidth: CGFloat

    private struct Row {
        let label: CGSize
        let controls: CGSize
        let stacked: Bool

        var height: CGFloat {
            stacked ? label.height + DesignTokens.gapRelated + controls.height : max(label.height, controls.height)
        }
    }

    private func measure(_ views: Subviews, width: CGFloat) -> Row {
        let control = views[1].sizeThatFits(.unspecified)
        let available = width - control.width - DesignTokens.gapSection
        let stacked = control.width > 0 && available < min(readingWidth, views[0].sizeThatFits(.unspecified).width)
        let label = views[0].sizeThatFits(.init(width: stacked || control.width == 0 ? width : available, height: nil))
        let controls = stacked ? views[1].sizeThatFits(.init(width: width, height: nil)) : control
        return Row(label: label, controls: controls, stacked: stacked)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil }
            ?? (subviews[0].sizeThatFits(.unspecified).width + DesignTokens.gapSection + subviews[1].sizeThatFits(.unspecified).width)
        return CGSize(width: width, height: measure(subviews, width: width).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let row = measure(subviews, width: bounds.width)
        let labelY = row.stacked ? bounds.minY : bounds.midY - row.label.height / 2
        let controlY = row.stacked ? bounds.maxY - row.controls.height : bounds.midY - row.controls.height / 2
        subviews[0].place(at: CGPoint(x: bounds.minX, y: labelY), proposal: ProposedViewSize(row.label))
        subviews[1].place(at: CGPoint(x: bounds.maxX - row.controls.width, y: controlY), proposal: ProposedViewSize(row.controls))
    }
}

extension SettingsRow {
    /// Keep instructions and consequences in sight. Self-explanatory choices
    /// still have their full help and the key in the contextual menu.
    var inlineHelp: String? {
        if case .pickerKey = binding { return nil }
        switch id {
        case .appearance, .accent, .pickerSize, .monochromeMenuBar,
             .rowAuthors, .rowYear, .rowVenue, .showItemType, .rowCitekey, .rowDoi, .rowTags:
            return nil
        default:
            return helpLine
        }
    }
}

extension SettingsGroup {
    var headingSymbol: String? {
        switch id {
        case "startup": "power"
        case "appearance": "circle.lefthalf.filled"
        case "updates": "arrow.down.circle"
        case "privacy": "hand.raised"
        case "source", "library": "books.vertical"
        case "online": "network"
        case "delivery": "doc.on.clipboard"
        case "formats": "textformat"
        case "behaviour": "cursorarrow.click"
        case "citing": "quote.opening"
        case "navigation": "arrow.up.arrow.down"
        case "view": "macwindow"
        case "help": "questionmark.circle"
        case "licences": "doc.text"
        case "links": "link"
        default: nil
        }
    }
}

extension View {
    /// A long translation can outgrow even a full row of segments.
    @ViewBuilder func settingsChoiceStyle(_ style: SettingsChoiceStyle) -> some View {
        switch style {
        case .segmented:
            ViewThatFits(in: .horizontal) {
                pickerStyle(.segmented).fixedSize()
                pickerStyle(.menu)
            }
        case .menu:
            pickerStyle(.menu)
        }
    }
}

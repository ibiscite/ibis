import AppKit
import SwiftUI

extension TextSize {
    var dynamicTypeSize: DynamicTypeSize {
        switch self {
        case .smaller: .small
        case .default: .large
        case .larger: .xLarge
        }
    }
}

/// One reading size sets the picker's type, icon rails and insets. Native
/// controls still supply their own chrome and the panel still fits its display.
struct PickerScale {
    /// The picker reads at 15 points by default, a step above the Mac's body text.
    private static let defaultPoints: CGFloat = 15
    /// The Mac's body size, which `MacLayout`'s fixed metrics are drawn for; the
    /// picker scales them by its own reading size over this one.
    private static let standardPoints: CGFloat = 13
    let bodyPoints: CGFloat
    /// The footer's delivery controls, the picker's primary actions.
    let footerControlSize: ControlSize
    /// Actions inside the content, a step quieter than the footer's: cards, notices and their fixes.
    let cardControlSize: ControlSize
    /// Chrome beside the content, a step quieter again: search chips and progress.
    let chipControlSize: ControlSize

    init(_ size: TextSize = .default, magnification: CGFloat = 1) {
        let (step, controls, cards, chips): (CGFloat, ControlSize, ControlSize, ControlSize) = switch size {
        case .smaller: (-2, .regular, .small, .mini)
        case .default: (0, .large, .regular, .small)
        case .larger: (2, .extraLarge, .large, .regular)
        }
        bodyPoints = (Self.defaultPoints + step) * magnification
        footerControlSize = controls
        cardControlSize = cards
        chipControlSize = chips
    }

    var searchFont: NSFont { .systemFont(ofSize: (bodyPoints * 1.4).rounded()) }
    var tightSpacing: CGFloat { points(MacLayout.tightSpacing) }
    var spacing: CGFloat { points(MacLayout.spacing) }
    var columnGap: CGFloat { points(MacLayout.columnGap) }
    /// From the icon column to the text beside it: rows, cards and the search field.
    var iconGap: CGFloat { points(MacLayout.spacing + MacLayout.tightSpacing / 2) }
    /// The icon column's leading edge, and the action column's trailing edge.
    var inset: CGFloat { points(MacLayout.inset) }
    /// The leading icon column and the trailing action column are this wide.
    var iconWidth: CGFloat { points(MacLayout.iconWidth) }
    /// A row's or card's fill sits this far inside the panel, concentric with its corner.
    var rowInset: CGFloat { spacing }
    var rowCorner: CGFloat { MacLayout.corner - rowInset }
    /// The one card and row shape: rows' fills, cards, the citation shelf, Peek and the sample page.
    var cardShape: RoundedRectangle { RoundedRectangle(cornerRadius: rowCorner, style: .continuous) }
    /// A surface inside a card's content inset, concentric with the card.
    var innerCardShape: RoundedRectangle {
        RoundedRectangle(cornerRadius: rowCorner - (inset - rowInset), style: .continuous)
    }
    /// The text column: the search text, row titles, card words and the citation start here.
    var titleInset: CGFloat { inset + iconWidth + iconGap }
    var popoverWidth: CGFloat { points(MacLayout.popoverWidth) }
    /// The format chooser's list and preview: about three quarters as tall as the popover is wide.
    var formatChooserHeight: CGFloat { popoverWidth * 0.76 }
    /// A result's title takes a second line at the larger reading sizes, where one line holds little.
    var titleLines: Int { bodyPoints > Self.standardPoints ? 2 : 1 }
    /// A key cap's corner, the small step inside a row's.
    var keyCorner: CGFloat { tightSpacing }
    /// A key cap's glyph sits this far inside its cap.
    var keyInset: EdgeInsets {
        let vertical = points(MacLayout.hairline)
        return EdgeInsets(top: vertical, leading: tightSpacing, bottom: vertical, trailing: tightSpacing)
    }
    /// The smallest a key cap is, so single keys read as one size.
    var keyMinWidth: CGFloat { iconWidth - spacing }
    /// A pill's words sit this far inside its capsule.
    var pillInset: EdgeInsets {
        let inset = MacLayout.pillInset
        let (width, height) = (points(inset.width), points(inset.height))
        return EdgeInsets(top: height, leading: width, bottom: height, trailing: width)
    }

    private func points(_ standard: CGFloat) -> CGFloat { (standard * bodyPoints / Self.standardPoints).rounded() }

    func font(_ style: Font.TextStyle) -> Font {
        switch style {
        case .headline: .system(size: bodyPoints, weight: .semibold)
        case .body, .callout, .subheadline, .footnote, .caption, .caption2, .title3: .system(size: pointSize(style))
        case .title2: Font(searchFont)
        // Headings keep the system ratio to body: title 22 and large title 26 at body 13.
        case .title, .largeTitle: .system(size: pointSize(style))
        default: .system(style)
        }
    }

    /// The size a text style draws at in the picker, for AppKit text beside SwiftUI's.
    func pointSize(_ style: Font.TextStyle) -> CGFloat {
        switch style {
        case .callout: bodyPoints - 1
        case .subheadline, .footnote: bodyPoints - 2
        case .caption, .caption2: bodyPoints - 3
        case .title3: bodyPoints + 2
        case .title2: searchFont.pointSize
        case .title: (bodyPoints * 22 / Self.standardPoints).rounded()
        case .largeTitle: bodyPoints * 2
        default: bodyPoints
        }
    }
}

extension EnvironmentValues {
    @Entry var pickerScale: PickerScale? = nil
    var pickerLayout: PickerScale { pickerScale ?? PickerScale() }
}

/// macOS exposes the Dynamic Type environment without resizing system fonts.
/// Select the adjacent system style for reading text and leave control chrome alone.
enum MacTextStyle {
    static func font(_ style: Font.TextStyle, at size: DynamicTypeSize) -> Font {
        guard size != .large else { return .system(style) }
        let ramp: [Font.TextStyle] = [.caption2, .caption, .footnote, .subheadline, .callout,
                                      .body, .title3, .title2, .title, .largeTitle]
        let role = style == .headline ? .body : style
        guard let index = ramp.firstIndex(of: role) else { return .system(style) }
        let adjusted = ramp[min(max(index + (size < .large ? -1 : 1), 0), ramp.count - 1)]
        return .system(adjusted, weight: style == .headline ? .semibold : nil)
    }
}

private struct MacTextStyleModifier: ViewModifier {
    let style: Font.TextStyle
    let monospaced: Bool
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.pickerScale) private var picker

    func body(content: Content) -> some View {
        let font = picker?.font(style) ?? MacTextStyle.font(style, at: size)
        content.font(monospaced ? font.monospaced() : font)
    }
}

extension View {
    /// The one way text takes a size: the picker's scale inside the picker, the
    /// adjacent system style elsewhere. Monospaced only for keys and code.
    func macTextStyle(_ style: Font.TextStyle, monospaced: Bool = false) -> some View {
        modifier(MacTextStyleModifier(style: style, monospaced: monospaced))
    }
}

import AppKit
import SwiftUI

extension PickerGrid {
    enum TextStyle: CaseIterable {
        case query, title, panelTitle, body, quiet, heading, key, action, citation, citationScript

        fileprivate var size: CGFloat {
            switch self {
            case .query: 22
            case .panelTitle: 15
            case .title: 14
            case .body, .action, .citation: 13
            case .quiet, .heading, .key, .citationScript: 12
            }
        }

        fileprivate var weight: Font.Weight {
            switch self {
            case .panelTitle, .heading: .semibold
            case .title, .key, .action: .medium
            default: .regular
            }
        }

        fileprivate var isQuiet: Bool { self == .quiet || self == .heading }
    }

    func textFont(_ style: TextStyle, bold: Bool = false) -> Font {
        .system(size: pointSize(style), weight: bold ? .semibold : style.weight)
    }

    /// The AppKit fields use the same roles as their SwiftUI neighbours.
    func fieldFont(_ style: TextStyle) -> NSFont { .systemFont(ofSize: pointSize(style)) }

    private func pointSize(_ style: TextStyle) -> CGFloat { max(12, style.size * s) }

    static var selectionFill: Color { Color(nsColor: .selectedContentBackgroundColor) }

    func textColor(_ style: TextStyle, selected: Bool = false) -> Color {
        Color(nsColor: selected ? Self.selectedInk : fieldColor(style))
    }

    func fieldColor(_ style: TextStyle) -> NSColor { style.isQuiet ? Self.quietInk : Self.labelInk }

    // Resolve the system label at full opacity before drawing over glass.
    // SecondaryLabelColor can let the wallpaper dominate small glyphs.
    private static let labelInk = NSColor(name: nil) { appearance in
        var color = NSColor.labelColor
        appearance.performAsCurrentDrawingAppearance {
            color = NSColor.labelColor.usingColorSpace(.sRGB)?.withAlphaComponent(1) ?? .labelColor
        }
        return color
    }

    private static let quietInk = NSColor(name: nil) { appearance in
        var color = labelInk
        appearance.performAsCurrentDrawingAppearance {
            let label = labelInk.usingColorSpace(.sRGB) ?? labelInk
            let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            color = label.blended(withFraction: dark ? 0.13 : 0.2, of: .windowBackgroundColor) ?? label
        }
        return color
    }

    // The person's system accent determines which ink reads on the selection.
    // 0.179 is the relative luminance where black and white have equal contrast.
    private static let selectedInk = NSColor(name: nil) { appearance in
        var color = NSColor.alternateSelectedControlTextColor
        appearance.performAsCurrentDrawingAppearance {
            guard let fill = NSColor.selectedContentBackgroundColor.usingColorSpace(.sRGB) else { return }
            func linear(_ value: CGFloat) -> CGFloat {
                value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4)
            }
            let luminance = 0.2126 * linear(fill.redComponent) + 0.7152 * linear(fill.greenComponent)
                + 0.0722 * linear(fill.blueComponent)
            color = luminance > 0.179 ? .black : .white
        }
        return color
    }
}

extension View {
    func pickerText(_ style: PickerGrid.TextStyle, _ grid: PickerGrid, selected: Bool = false) -> some View {
        font(grid.textFont(style)).foregroundStyle(grid.textColor(style, selected: selected))
    }
}

extension PickerGrid {
    enum Symbol {
        case added, kind, rowAction, chevron

        fileprivate var size: CGFloat {
            switch self {
            case .added: 16
            case .kind: 15
            case .rowAction: 11
            case .chevron: 8
            }
        }

        fileprivate var weight: Font.Weight {
            switch self {
            case .added, .kind: .regular
            case .rowAction, .chevron: .semibold
            }
        }
    }
}

extension Image {
    func pickerSymbol(_ symbol: PickerGrid.Symbol, _ grid: PickerGrid) -> some View {
        font(.system(size: symbol.size * grid.s, weight: symbol.weight))
    }
}

import AppKit
import SwiftUI

enum NativeInk {
    static let label = NSColor.labelColor

    // Resolve an opaque secondary ink for Settings cards and Welcome.
    static let quiet = NSColor(name: nil) { appearance in
        var color = label
        appearance.performAsCurrentDrawingAppearance {
            guard let label = label.usingColorSpace(.sRGB)?.withAlphaComponent(1) else { return }
            let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            color = label.blended(withFraction: dark ? 0.37 : 0.31, of: .windowBackgroundColor) ?? label
        }
        return color
    }

    // Resolve the system label at full opacity before drawing over glass.
    // SecondaryLabelColor can let the wallpaper dominate small glyphs.
    static let glassLabel = NSColor(name: nil) { appearance in
        var color = NSColor.labelColor
        appearance.performAsCurrentDrawingAppearance {
            color = NSColor.labelColor.usingColorSpace(.sRGB)?.withAlphaComponent(1) ?? .labelColor
        }
        return color
    }

    static let glassQuiet = NSColor(name: nil) { appearance in
        var color = glassLabel
        appearance.performAsCurrentDrawingAppearance {
            let label = glassLabel.usingColorSpace(.sRGB) ?? glassLabel
            let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            color = label.blended(withFraction: dark ? 0.13 : 0.2, of: .windowBackgroundColor) ?? label
        }
        return color
    }

    static var labelText: Color { Color(nsColor: label) }
    static var quietText: Color { Color(nsColor: quiet) }
}

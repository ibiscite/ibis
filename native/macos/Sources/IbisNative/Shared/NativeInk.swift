import AppKit
import SwiftUI

enum NativeInk {
    // Resolve the system label at full opacity before drawing over glass.
    // SecondaryLabelColor can let the wallpaper dominate small glyphs.
    static let label = NSColor(name: nil) { appearance in
        var color = NSColor.labelColor
        appearance.performAsCurrentDrawingAppearance {
            color = NSColor.labelColor.usingColorSpace(.sRGB)?.withAlphaComponent(1) ?? .labelColor
        }
        return color
    }

    static let quiet = NSColor(name: nil) { appearance in
        var color = label
        appearance.performAsCurrentDrawingAppearance {
            let label = Self.label.usingColorSpace(.sRGB) ?? Self.label
            let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            color = label.blended(withFraction: dark ? 0.13 : 0.2, of: .windowBackgroundColor) ?? label
        }
        return color
    }

    static var labelText: Color { Color(nsColor: label) }
    static var quietText: Color { Color(nsColor: quiet) }
}

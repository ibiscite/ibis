import AppKit
import SwiftUI

/// Use the system popover material for windows that host reading and editing.
/// Keeping it active gives a nonactivating Peek the same material as the picker.
@MainActor
final class FloatingSurface: NSVisualEffectView {
    private let content: NSView
    private let layoutHeight: CGFloat?

    init(content: NSView, layoutHeight: CGFloat? = nil) {
        self.content = content
        self.layoutHeight = layoutHeight
        super.init(frame: .zero)
        material = .popover
        blendingMode = .behindWindow
        state = .active
        // The window server draws the material and the window's shadow from
        // the mask; a layer's corner radius clips only what the app draws, and
        // leaves square corners of blur and shadow around a borderless panel.
        maskImage = Self.mask
        wantsLayer = true
        layer?.cornerRadius = DesignTokens.radiusWindow
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        content.autoresizingMask = [.width, .minYMargin]
        addSubview(content)
        refresh()
    }

    required init?(coder: NSCoder) { nil }

    /// The surface's continuous rounded rectangle, stretched between its corners.
    private static let mask: NSImage = {
        let radius = DesignTokens.radiusWindow
        // A continuous corner's curve reaches about 1.53 radii along each edge.
        let cap = (radius * 1.53).rounded(.up)
        let side = 2 * cap + 1
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            guard let context = NSGraphicsContext.current?.cgContext else { return false }
            context.addPath(RoundedRectangle(cornerRadius: radius, style: .continuous).path(in: rect).cgPath)
            context.setFillColor(NSColor.black.cgColor)
            context.fillPath()
            return true
        }
        image.capInsets = NSEdgeInsets(top: cap, left: cap, bottom: cap, right: cap)
        image.resizingMode = .stretch
        return image
    }()

    func refresh() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.borderWidth = NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast ? 1 : 0
            layer?.borderColor = NSColor.separatorColor.cgColor
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refresh()
    }

    override func layout() {
        super.layout()
        positionContent()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        // AppKit can display a resized window before its deferred layout pass.
        positionContent()
        // The shadow follows the mask at the new size, not the last one.
        window?.invalidateShadow()
    }

    private func positionContent() {
        // A fixed layout height lets a launcher reveal content without asking
        // SwiftUI to lay out the AppKit field editor at each animation frame.
        let height = layoutHeight ?? bounds.height
        let frame = CGRect(x: bounds.minX, y: isFlipped ? bounds.minY : bounds.maxY - height,
                           width: bounds.width, height: height)
        if content.frame != frame { content.frame = frame }
    }
}

extension View {
    /// The in-window preview of the same floating surface.
    func floatingSurface() -> some View {
        background(.regularMaterial, in: RoundedRectangle(cornerRadius: DesignTokens.radiusWindow, style: .continuous))
    }
}

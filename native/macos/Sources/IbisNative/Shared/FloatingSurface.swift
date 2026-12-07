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
        wantsLayer = true
        layer?.cornerRadius = MacLayout.corner
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        content.autoresizingMask = [.width, .minYMargin]
        addSubview(content)
        refresh()
    }

    required init?(coder: NSCoder) { nil }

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
        background(.regularMaterial, in: RoundedRectangle(cornerRadius: MacLayout.corner, style: .continuous))
    }
}

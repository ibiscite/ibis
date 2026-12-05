import AppKit
import CoreGraphics
import ScreenCaptureKit

/// Owns the selection panels until a region is chosen or the person cancels.
@MainActor
final class ScreenSnip {
    private struct Region {
        let displayID: CGDirectDisplayID
        /// Display-local points, with the origin at the top left.
        let rect: CGRect
    }

    private var panels: [SnipPanel] = []
    private var selection: CheckedContinuation<Region?, Never>?
    private static var requestedAccess = false

    static var canCapture: Bool { CGPreflightScreenCaptureAccess() }

    static func requestAccessOnce() {
        guard !requestedAccess else { return }
        requestedAccess = true
        _ = CGRequestScreenCaptureAccess()
    }

    static func openSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }

    func capture() async throws -> CGImage? {
        guard let region = await choose() else { return nil }
        try Task.checkCancellation()

        let content = try await SCShareableContent.current
        guard let display = content.displays.first(where: { $0.displayID == region.displayID }) else {
            throw CaptureError.displayUnavailable
        }
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let excluded = content.applications.filter { $0.processID == ownPID }
        let filter = SCContentFilter(display: display, excludingApplications: excluded, exceptingWindows: [])
        let configuration = SCStreamConfiguration()
        configuration.sourceRect = region.rect
        let scale = CGFloat(filter.pointPixelScale)
        configuration.width = Int((region.rect.width * scale).rounded(.up))
        configuration.height = Int((region.rect.height * scale).rounded(.up))
        configuration.showsCursor = false
        try Task.checkCancellation()
        return try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration)
    }

    func cancel() { finish(nil) }

    private func choose() async -> Region? {
        await withCheckedContinuation { continuation in
            selection = continuation
            for screen in NSScreen.screens {
                let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber
                guard let displayID = number?.uint32Value else { continue }
                let panel = SnipPanel(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel],
                                     backing: .buffered, defer: false)
                panel.setFrame(screen.frame, display: false)
                panel.isFloatingPanel = true
                panel.level = .screenSaver
                panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
                panel.isOpaque = false
                panel.backgroundColor = .clear
                panel.hasShadow = false
                panel.hidesOnDeactivate = false
                panel.isExcludedFromWindowsMenu = true
                panel.onCancel = { [weak self] in self?.cancel() }
                panel.contentView = SnipView(frame: CGRect(origin: .zero, size: screen.frame.size)) { [weak self] rect in
                    self?.finish(Region(displayID: displayID, rect: rect))
                }
                panels.append(panel)
            }
            guard let first = panels.first else { finish(nil); return }
            for panel in panels { panel.orderFrontRegardless() }
            let underPointer = panels.first { $0.frame.contains(NSEvent.mouseLocation) }
            (underPointer ?? first).makeKey()
        }
    }

    private func finish(_ region: Region?) {
        let continuation = selection
        selection = nil
        for panel in panels { panel.orderOut(nil) }
        panels.removeAll()
        continuation?.resume(returning: region)
    }

    private enum CaptureError: Error { case displayUnavailable }
}

private final class SnipPanel: NSPanel {
    var onCancel: (() -> Void)?

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.charactersIgnoringModifiers == "\u{1b}" {
            onCancel?()
            return
        }
        super.sendEvent(event)
    }
}

private final class SnipView: NSView {
    private let onSelection: (CGRect) -> Void
    private var start: CGPoint?
    private var selection = CGRect.zero

    init(frame: CGRect, onSelection: @escaping (CGRect) -> Void) {
        self.onSelection = onSelection
        super.init(frame: frame)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override var isFlipped: Bool { true }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func resetCursorRects() { addCursorRect(bounds, cursor: .crosshair) }

    override func mouseDown(with event: NSEvent) {
        start = convert(event.locationInWindow, from: nil)
        selection = .zero
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) { resizeSelection(to: event) }

    override func mouseUp(with event: NSEvent) {
        resizeSelection(to: event)
        start = nil
        let rect = selection.integral.intersection(bounds)
        if rect.width >= 2, rect.height >= 2 { onSelection(rect) }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSGraphicsContext.current?.cgContext.clear(dirtyRect)
        let shade = NSBezierPath(rect: bounds)
        if !selection.isEmpty { shade.appendRect(selection) }
        shade.windingRule = .evenOdd
        NSColor.black.withAlphaComponent(0.45).setFill()
        shade.fill()
        if !selection.isEmpty {
            NSColor.white.setStroke()
            NSBezierPath(rect: selection).stroke()
        }
    }

    private func resizeSelection(to event: NSEvent) {
        guard let start else { return }
        let end = convert(event.locationInWindow, from: nil)
        selection = CGRect(x: min(start.x, end.x), y: min(start.y, end.y),
                           width: abs(end.x - start.x), height: abs(end.y - start.y)).intersection(bounds)
        needsDisplay = true
    }
}

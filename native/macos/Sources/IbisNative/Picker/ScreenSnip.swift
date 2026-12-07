import AppKit
import CoreGraphics
import ScreenCaptureKit

/// Owns the selection panels until a region is chosen or the person cancels.
@MainActor
final class ScreenSnip {
    private var panels: [SnipPanel] = []
    private var selection: CheckedContinuation<CGRect?, Never>?
    private var hiddenWindows: [NSWindow] = []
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

    /// Quits, then opens this Ibis again once it has gone, so a new grant applies.
    static func relaunch() {
        let reopen = Process()
        reopen.executableURL = URL(fileURLWithPath: "/bin/sh")
        reopen.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; /usr/bin/open \"$2\"",
                            "relaunch", String(ProcessInfo.processInfo.processIdentifier), Bundle.main.bundlePath]
        guard (try? reopen.run()) != nil else { return }
        NSApp.terminate(nil)
    }

    func capture() async throws -> CGImage? {
        try Task.checkCancellation()
        // Include panels, popovers and other non-document windows in the snapshot.
        hiddenWindows = NSApp.windows.filter(\.isVisible).sorted { $0.orderedIndex < $1.orderedIndex }
        for window in hiddenWindows { window.orderOut(nil) }
        defer { restoreWindows() }
        guard let rect = await choose() else { return nil }
        try Task.checkCancellation()
        // Read the composited desktop. Filtering a window that appeared during
        // selection would expose pixels the person could not see in the box.
        return try await SCScreenshotManager.captureImage(in: rect)
    }

    func cancel(dismissing picker: NSWindow?) {
        finish(nil)
        restoreWindows(except: picker)
    }

    private func restoreWindows(except picker: NSWindow? = nil) {
        let windows = hiddenWindows
        hiddenWindows.removeAll()
        for window in windows.reversed() where window !== picker {
            window.orderFrontRegardless()
        }
    }

    private func choose() async -> CGRect? {
        let screens = NSScreen.screens
        guard let primary = screens.first else { return nil }
        let primaryTop = primary.frame.maxY
        return await withCheckedContinuation { continuation in
            selection = continuation
            for screen in screens {
                let frame = screen.frame
                let panel = SnipPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel],
                                     backing: .buffered, defer: false)
                panel.setFrame(frame, display: false)
                panel.isFloatingPanel = true
                panel.level = .screenSaver
                panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
                panel.isOpaque = false
                panel.backgroundColor = .clear
                panel.hasShadow = false
                panel.hidesOnDeactivate = false
                panel.isExcludedFromWindowsMenu = true
                panel.onCancel = { [weak self] in self?.finish(nil) }
                panel.contentView = SnipView(frame: CGRect(origin: .zero, size: frame.size)) { [weak self] rect in
                    // The overlay is flipped and local to this display. The capture
                    // rectangle is in points relative to the primary display's top left.
                    self?.finish(rect.offsetBy(dx: frame.minX, dy: primaryTop - frame.maxY))
                }
                panels.append(panel)
            }
            guard let first = panels.first else { finish(nil); return }
            for panel in panels { panel.orderFrontRegardless() }
            let underPointer = panels.first { $0.frame.contains(NSEvent.mouseLocation) }
            (underPointer ?? first).makeKey()
        }
    }

    private func finish(_ rect: CGRect?) {
        let continuation = selection
        selection = nil
        for panel in panels { panel.orderOut(nil) }
        panels.removeAll()
        continuation?.resume(returning: rect)
    }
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

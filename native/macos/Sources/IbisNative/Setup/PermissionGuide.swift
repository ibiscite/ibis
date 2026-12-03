import AppKit
import SwiftUI

/// A small window beside System Settings while the Accessibility list is open:
/// an arrow toward the list, the app's icon to drag into it, and one line.
/// It closes when access is granted, when System Settings closes, or with its
/// own close button.
@MainActor
final class PermissionGuide: NSObject, NSWindowDelegate {
    /// Where System Settings sits, seen from the guide: the arrow points that way.
    enum Side { case leading, trailing, above }

    private var panel: NSPanel?
    private var side: Side?
    private var active = false
    private var early = false
    private var sawSettings = false

    /// Starts following System Settings. After Ibis's own alert opens the list
    /// the guide shows at once; after the system prompt it waits for the list.
    func start(now: Bool) {
        close()
        active = true
        early = now
        tick()
    }

    /// Places the guide beside System Settings, or near the screen's right
    /// edge until its window appears, and closes it once System Settings has.
    func tick() {
        guard active else { return }
        let settings = Self.settingsFrame()
        if settings != nil { sawSettings = true }
        guard settings != nil || (early && !sawSettings) else {
            if sawSettings { close() }
            return
        }
        let screen = settings.flatMap { frame in NSScreen.screens.first { $0.frame.intersects(frame) } } ?? NSScreen.main
        guard let area = screen?.visibleFrame else { return }
        let side = settings.map { Self.side(of: $0, in: area, guide: Self.size) } ?? .leading
        let panel = self.panel ?? Self.makePanel()
        panel.delegate = self
        if self.side != side {
            self.side = side
            panel.contentView = NSHostingView(rootView: PermissionGuideView(side: side, appURL: Bundle.main.bundleURL))
            panel.setContentSize(panel.contentView?.fittingSize ?? Self.size)
        }
        self.panel = panel
        panel.setFrameOrigin(Self.origin(size: panel.frame.size, beside: settings, side: side, in: area))
        if !panel.isVisible { panel.orderFrontRegardless() }
    }

    func close() {
        active = false
        early = false
        sawSettings = false
        side = nil
        panel?.delegate = nil
        panel?.close()
        panel = nil
    }

    /// The close button ends the guide until the next time access is asked for.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        close()
        return false
    }

    /// The guide at rest for a review capture, as it sits right of System Settings.
    func showForReview() -> NSWindow {
        let panel = Self.makePanel()
        panel.contentView = NSHostingView(rootView: PermissionGuideView(side: .leading, appURL: Bundle.main.bundleURL))
        panel.center()
        panel.orderFrontRegardless()
        self.panel = panel
        return panel
    }

    private static var size: NSSize {
        NSHostingView(rootView: PermissionGuideView(side: .leading, appURL: Bundle.main.bundleURL)).fittingSize
    }

    private static func makePanel() -> NSPanel {
        let panel = NSPanel(contentRect: NSRect(origin: .zero, size: size),
                            styleMask: [.titled, .closable, .fullSizeContentView, .nonactivatingPanel, .utilityWindow],
                            backing: .buffered, defer: true)
        panel.titlebarAppearsTransparent = true
        panel.titleVisibility = .hidden
        panel.standardWindowButton(.miniaturizeButton)?.isHidden = true
        panel.standardWindowButton(.zoomButton)?.isHidden = true
        panel.level = .floating
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.isMovableByWindowBackground = true
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        return panel
    }

    /// System Settings' main window in screen coordinates, if it is on screen.
    static func settingsFrame() -> NSRect? {
        guard let pid = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.systempreferences")
            .first?.processIdentifier,
              let primary = NSScreen.screens.first?.frame else { return nil }
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]] ?? []
        let frames = list.compactMap { entry -> CGRect? in
            guard entry[kCGWindowOwnerPID as String] as? Int32 == pid,
                  entry[kCGWindowLayer as String] as? Int == 0,
                  let bounds = entry[kCGWindowBounds as String] as? NSDictionary else { return nil }
            return CGRect(dictionaryRepresentation: bounds)
        }
        guard let largest = frames.max(by: { $0.width * $0.height < $1.width * $1.height }) else { return nil }
        // The window server counts from the top left of the primary display.
        return NSRect(x: largest.minX, y: primary.maxY - largest.maxY, width: largest.width, height: largest.height)
    }

    static func side(of settings: NSRect, in area: NSRect, guide: NSSize) -> Side {
        if area.maxX - settings.maxX >= guide.width { return .leading }
        if settings.minX - area.minX >= guide.width { return .trailing }
        return .above
    }

    /// Level with the top of the list, which sits in the upper part of the window.
    static func origin(size: NSSize, beside settings: NSRect?, side: Side, in area: NSRect) -> NSPoint {
        guard let settings else { return NSPoint(x: area.maxX - size.width - 24, y: area.midY - size.height / 2) }
        let listTop = settings.maxY - settings.height / 4
        let point: NSPoint = switch side {
        case .leading: NSPoint(x: settings.maxX, y: listTop - size.height / 2)
        case .trailing: NSPoint(x: settings.minX - size.width, y: listTop - size.height / 2)
        case .above: NSPoint(x: settings.midX - size.width / 2, y: settings.minY + 24)
        }
        return NSPoint(x: min(max(point.x, area.minX), area.maxX - size.width),
                       y: min(max(point.y, area.minY), area.maxY - size.height))
    }
}

private struct PermissionGuideView: View {
    let side: PermissionGuide.Side
    let appURL: URL
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        let arrow = Image(systemName: symbol)
            .font(.title)
            .foregroundStyle(.tint)
            .symbolEffect(wiggle, options: reduceMotion ? .nonRepeating : .repeat(.periodic(delay: 1.2)),
                          isActive: !reduceMotion)
            .accessibilityHidden(true)
        // The arrow points at a place on screen, so the row never mirrors; the words still do.
        let content = HStack(spacing: 12) {
            if side == .leading { arrow }
            IconDrag(appURL: appURL)
                .frame(width: 64, height: 64)
            VStack(alignment: .leading, spacing: 4) {
                Text(PickerWords.text(.accessTurnOn, AppIconDrag.appName)).font(.headline)
                Text(PickerWords.text(.accessDrag)).font(.subheadline).foregroundStyle(NativeInk.quietText)
            }
            .fixedSize()
            .environment(\.layoutDirection, direction)
            if side == .trailing { arrow }
        }
        VStack(spacing: 8) {
            if side == .above { arrow }
            content
        }
        .environment(\.layoutDirection, .leftToRight)
        .padding(20)
    }

    private var wiggle: WiggleSymbolEffect {
        switch side {
        case .leading: .wiggle.left
        case .trailing: .wiggle.right
        case .above: .wiggle.up
        }
    }

    private var symbol: String {
        switch side {
        case .leading: "arrow.left"
        case .trailing: "arrow.right"
        case .above: "arrow.up"
        }
    }
}

private struct IconDrag: NSViewRepresentable {
    let appURL: URL
    func makeNSView(context: Context) -> AppIconDrag { AppIconDrag(appURL: appURL) }
    func updateNSView(_ view: AppIconDrag, context: Context) {}
}

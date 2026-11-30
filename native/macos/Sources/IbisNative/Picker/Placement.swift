import AppKit
import ApplicationServices

/// The picker remembers the top-left corner relative to a display, so moving
/// that display in System Settings does not change the saved position on it.
@MainActor
struct PickerPlacement {
    struct Display: Equatable {
        let id: String
        let bounds: CGRect
        let visible: CGRect

        init(id: String, bounds: CGRect, visible: CGRect) {
            self.id = id
            self.bounds = bounds
            self.visible = visible
        }

        init(_ screen: NSScreen, visible: CGRect) {
            let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber
            let id = number?.uint32Value ?? CGMainDisplayID()
            let uuid = CGDisplayCreateUUIDFromDisplayID(id)?.takeRetainedValue()
            self.init(id: uuid.map { CFUUIDCreateString(nil, $0) as String } ?? String(id),
                      bounds: screen.frame, visible: visible)
        }
    }

    private static let defaultsKey = "PickerPositionsByDisplay"
    private let defaults: UserDefaults?
    private var saved: [String: [Double]]
    private var dragAnchor: CGPoint?
    private(set) var display: Display?

    init(defaults: UserDefaults? = nil) {
        self.defaults = defaults
        saved = defaults?.dictionary(forKey: Self.defaultsKey) as? [String: [Double]] ?? [:]
    }

    mutating func open(on display: Display, size: CGSize, header: CGFloat, restore: Bool = true) -> CGRect {
        self.display = display
        dragAnchor = nil
        let area = display.visible
        let size = Self.fitted(size, in: area)
        if restore, let offset = saved[display.id], offset.count == 2, offset.allSatisfy(\.isFinite) {
            let anchor = CGPoint(x: display.bounds.minX + offset[0], y: display.bounds.maxY - offset[1])
            let searchHeight = min(header, size.height)
            let searchBand = CGRect(x: anchor.x, y: anchor.y - searchHeight, width: size.width, height: searchHeight)
            guard area.contains(searchBand) else { return Self.center(size, in: area) }
            dragAnchor = anchor
            return Self.clampedFrame(size, at: anchor, in: area)
        }
        // Spotlight sits a quarter down the display and grows downward.
        let top = min(area.maxY - 8, area.maxY - area.height / 4 + header)
        return Self.clampedFrame(size, at: CGPoint(x: area.midX - size.width / 2, y: top), in: area)
    }

    /// Resizing keeps the top edge still as far as the available space allows.
    func fit(_ frame: CGRect, size: CGSize) -> CGRect? {
        guard let area = display?.visible else { return nil }
        let size = Self.fitted(size, in: area)
        let anchor = dragAnchor ?? CGPoint(x: area.midX - size.width / 2, y: frame.maxY)
        return Self.clampedFrame(size, at: anchor, in: area)
    }

    private static func clampedFrame(_ size: CGSize, at anchor: CGPoint, in area: CGRect) -> CGRect {
        CGRect(x: min(max(anchor.x, area.minX), area.maxX - size.width),
               y: min(max(anchor.y - size.height, area.minY), area.maxY - size.height),
               width: size.width, height: size.height)
    }

    mutating func remember(_ frame: CGRect, on display: Display, size: CGSize) -> CGRect {
        self.display = display
        let size = Self.fitted(size, in: display.visible)
        let frame = Self.clampedFrame(size, at: CGPoint(x: frame.minX, y: frame.maxY), in: display.visible)
        dragAnchor = CGPoint(x: frame.minX, y: frame.maxY)
        saved[display.id] = [frame.minX - display.bounds.minX, display.bounds.maxY - frame.maxY]
        defaults?.set(saved, forKey: Self.defaultsKey)
        return frame
    }

    mutating func reset(on display: Display) {
        saved.removeValue(forKey: display.id)
        defaults?.set(saved, forKey: Self.defaultsKey)
    }

    mutating func screensChanged(_ displays: [Display], size: CGSize, header: CGFloat) -> CGRect? {
        guard let previous = display else { return nil }
        if let current = displays.first(where: { $0.id == previous.id }) {
            guard current != previous else { return nil }
            return open(on: current, size: size, header: header)
        }
        guard let remaining = displays.first else { return nil }
        display = remaining
        dragAnchor = nil
        return Self.center(Self.fitted(size, in: remaining.visible), in: remaining.visible)
    }

    private static func fitted(_ size: CGSize, in area: CGRect) -> CGSize {
        CGSize(width: min(size.width, area.width * 0.9), height: min(size.height, area.height * 0.8))
    }

    private static func center(_ size: CGSize, in area: CGRect) -> CGRect {
        CGRect(x: area.midX - size.width / 2, y: area.midY - size.height / 2,
               width: size.width, height: size.height)
    }

    static func targetScreen(for app: NSRunningApplication?) -> NSScreen? {
        let screens = NSScreen.screens
        if let app, let primary = screens.first, let window = focusedWindow(of: app) ?? visibleWindow(of: app) {
            let rect = CGRect(x: window.minX, y: primary.frame.maxY - window.maxY,
                              width: window.width, height: window.height)
            if let index = PanelPlacement.displayIndex(for: rect, in: screens.map(\.frame)) { return screens[index] }
        }
        return screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
    }

    private static func focusedWindow(of app: NSRunningApplication) -> CGRect? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        let window = value as! AXUIElement
        var position: CFTypeRef?
        var size: CFTypeRef?
        var point = CGPoint.zero
        var extent = CGSize.zero
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success,
              let position, let size, CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &point),
              AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return nil }
        return CGRect(origin: point, size: extent)
    }

    private static func visibleWindow(of app: NSRunningApplication) -> CGRect? {
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]]
        guard let window = windows?.first(where: {
            $0[kCGWindowOwnerPID as String] as? pid_t == app.processIdentifier
                && $0[kCGWindowLayer as String] as? Int == 0
        }), let bounds = window[kCGWindowBounds as String] as? [String: CGFloat],
            let x = bounds["X"], let y = bounds["Y"], let width = bounds["Width"], let height = bounds["Height"] else {
            return nil
        }
        return CGRect(x: x, y: y, width: width, height: height)
    }
}

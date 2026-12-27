import AppKit

extension PickerBox {
    /// AppKit measures up from the bottom. The engine measures down.
    init(_ frame: CGRect) {
        let rect = frame.integral
        self.init(height: Int64(rect.height), width: Int64(rect.width), x: Int64(rect.minX), y: Int64(-rect.maxY))
    }

    var rect: CGRect {
        CGRect(x: CGFloat(x), y: -CGFloat(y + height), width: CGFloat(width), height: CGFloat(height))
    }
}

/// The picker remembers the top-left corner relative to a display, so moving
/// that display in System Settings does not change the saved position on it.
/// It opens beside the line being written where the app says where that is.
/// Otherwise a remembered move wins, then where Settings › General says.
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

    /// The window of the text being written, for what opens beside it.
    struct Text {
        let window: CGRect
        let line: CGRect?
    }

    /// Both in screen coordinates, from the bottom left.
    struct Writing: Equatable {
        let line: CGRect
        let window: CGRect?
    }

    private static let defaultsKey = "PickerPositionsByDisplay"
    private let defaults: PreferenceStore?
    private var saved: [String: [Double]]
    private static let sizesKey = "PickerSizesByDisplay"
    private var sizes: [String: [Double]]
    private var anchor: CGPoint?
    private var moved = false
    private var opening = OpeningPlacement.centre
    /// The line being written when the picker opened, and the window it is in.
    private(set) var writing: Writing?
    private(set) var display: Display?

    init(defaults: PreferenceStore? = nil) {
        self.defaults = defaults
        sizes = defaults?.dictionary(forKey: Self.sizesKey) as? [String: [Double]] ?? [:]
        saved = defaults?.dictionary(forKey: Self.defaultsKey) as? [String: [Double]] ?? [:]
    }

    mutating func open(on display: Display, placement: OpeningPlacement, restore: Bool = true, writing: Writing? = nil) {
        self.display = display
        self.writing = placement == .sentence ? writing : nil
        opening = placement
        moved = false
        anchor = nil
        if restore, let offset = saved[display.id], offset.count == 2,
           offset.allSatisfy({ abs($0) <= Double(Int32.max) }) {
            anchor = CGPoint(x: display.bounds.minX + offset[0], y: display.bounds.maxY - offset[1])
        }
    }

    func request(size: PickerSize) -> PickerPlaceRequest? {
        guard let display else { return nil }
        let custom = self.size(on: display)
        let writing = moved ? nil : self.writing
        let bar = anchor.map { point in
            let height = MacLayout.initialHeight
            return PickerBox(CGRect(x: point.x, y: point.y - height, width: 0, height: height))
        }
        return PickerPlaceRequest(area: PickerBox(display.visible), document: writing?.window.map(PickerBox.init),
                                  height: custom.map { UInt64($0.height.rounded()) }, placement: opening, saved: bar,
                                  sentence: writing.map { PickerBox($0.line) }, size: size,
                                  width: custom.map { UInt64($0.width.rounded()) })
    }

    mutating func remember(_ frame: CGRect, on display: Display) {
        self.display = display
        moved = true
        anchor = CGPoint(x: frame.minX, y: frame.maxY)
        // Beside a line a move holds only until the picker closes.
        guard writing == nil else { return }
        saved[display.id] = [frame.minX - display.bounds.minX, display.bounds.maxY - frame.maxY]
        defaults?.set(saved, forKey: Self.defaultsKey)
    }

    func size(on display: Display) -> CGSize? {
        guard let pair = sizes[display.id], pair.count == 2,
              pair.allSatisfy({ $0 > 0 && $0 <= Double(Int32.max) }) else { return nil }
        return CGSize(width: pair[0], height: pair[1])
    }

    mutating func saveSize(_ size: CGSize?, on display: Display) {
        sizes[display.id] = size.map { [$0.width, $0.height] }
        defaults?.set(sizes, forKey: Self.sizesKey)
    }

    mutating func reset(on display: Display) {
        saveSize(nil, on: display)
        forgetPosition(on: display)
    }

    mutating func forgetPosition(on display: Display) {
        saved.removeValue(forKey: display.id)
        defaults?.set(saved, forKey: Self.defaultsKey)
    }

    mutating func screensChanged(_ displays: [Display]) {
        guard let previous = display else { return }
        if let current = displays.first(where: { $0.id == previous.id }) {
            if current != previous { open(on: current, placement: opening) }
        } else if let remaining = displays.first {
            open(on: remaining, placement: .centre, restore: false)
        }
    }

    /// The line being written in `app`, where the app says where that is.
    static func writing(in app: NSRunningApplication?) -> Writing? {
        guard let app, let line = AccessibilityWindow.writingLine(of: app) else { return nil }
        return Writing(line: flipped(line.bounds), window: line.window.map(flipped))
    }

    /// Accessibility measures from the top left of the first display.
    static func flipped(_ rect: CGRect) -> CGRect {
        CGRect(x: rect.minX, y: (NSScreen.screens.first?.frame.maxY ?? 0) - rect.maxY, width: rect.width, height: rect.height)
    }

    static func targetScreen(for app: NSRunningApplication?) -> NSScreen? {
        let screens = NSScreen.screens
        if let app, let primary = screens.first, let window = AccessibilityWindow.bounds(of: app) ?? visibleWindow(of: app) {
            let rect = CGRect(x: window.minX, y: primary.frame.maxY - window.maxY,
                              width: window.width, height: window.height)
            if let index = PanelPlacement.displayIndex(for: rect, in: screens.map(\.frame)) { return screens[index] }
        }
        return screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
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

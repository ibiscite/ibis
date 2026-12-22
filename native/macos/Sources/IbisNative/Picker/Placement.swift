import AppKit

/// The picker remembers the top-left corner relative to a display, so moving
/// that display in System Settings does not change the saved position on it.
/// Without a remembered move it opens where Settings › General says.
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
    private let defaults: PreferenceStore?
    private var saved: [String: [Double]]
    private var dragAnchor: CGPoint?
    private var defaultTop: CGFloat?
    private var opening = OpeningPlacement.centre
    private var tallest: CGFloat = 0
    private(set) var display: Display?

    init(defaults: PreferenceStore? = nil) {
        self.defaults = defaults
        saved = defaults?.dictionary(forKey: Self.defaultsKey) as? [String: [Double]] ?? [:]
    }

    /// A corner's top edge allows for `tallest`, the height the picker grows
    /// to, so a bottom corner keeps the search field still as results arrive.
    mutating func open(on display: Display, size: CGSize, header: CGFloat, restore: Bool = true, inset: CGFloat = 0,
                       placement: OpeningPlacement = .centre, tallest: CGFloat = 0) -> CGRect {
        self.display = display
        dragAnchor = nil
        opening = placement
        self.tallest = tallest
        let area = Self.inset(display.visible, by: inset)
        let size = Self.fitted(size, in: area.size)
        defaultTop = switch placement {
        case .centre: min(area.maxY, display.visible.maxY - display.visible.height / 4 + header / 2)
        default: Self.frame(placement, size: CGSize(width: size.width, height: max(size.height, tallest)),
                            in: display.visible, margin: inset).maxY
        }
        if restore, let offset = saved[display.id], offset.count == 2, offset.allSatisfy(\.isFinite) {
            let anchor = CGPoint(x: display.bounds.minX + offset[0], y: display.bounds.maxY - offset[1])
            let searchHeight = min(header, size.height)
            let searchBand = CGRect(x: anchor.x, y: anchor.y - searchHeight, width: size.width, height: searchHeight)
            guard area.contains(searchBand) else {
                // A move that no longer fits centres the picker until the next opening.
                let frame = Self.center(size, in: area)
                opening = .centre
                defaultTop = frame.maxY
                return frame
            }
            dragAnchor = anchor
            return Self.anchoredFrame(size, at: anchor, in: area)
        }
        // Spotlight sits a quarter down the display and grows downward; a corner grows the same way.
        return Self.anchoredFrame(size, at: defaultAnchor(width: size.width, top: defaultTop ?? area.maxY,
                                                          on: display, in: area, margin: inset), in: area)
    }

    /// A corner's top edge follows the tallest the picker may now grow to (Larger
    /// Picker, the shortcut guide), so a bottom corner still ends at its margin.
    mutating func allow(tallest height: CGFloat, width: CGFloat, inset: CGFloat = 0) {
        guard let display, dragAnchor == nil, opening != .centre, height != tallest else { return }
        tallest = height
        defaultTop = Self.frame(opening, size: CGSize(width: width, height: height), in: display.visible,
                                margin: inset).maxY
    }

    /// Resizing keeps the top edge still as far as the available space allows.
    func fit(_ frame: CGRect, size: CGSize, inset: CGFloat = 0) -> CGRect? {
        guard let display else { return nil }
        let area = Self.inset(display.visible, by: inset)
        let size = Self.fitted(size, in: area.size)
        let anchor = dragAnchor ?? defaultAnchor(width: size.width, top: defaultTop ?? frame.maxY,
                                                 on: display, in: area, margin: inset)
        return Self.anchoredFrame(size, at: anchor, in: area)
    }

    /// The undragged top-left corner: centred across the display, or beside the chosen corner's side.
    private func defaultAnchor(width: CGFloat, top: CGFloat, on display: Display, in area: CGRect,
                               margin: CGFloat) -> CGPoint {
        guard opening != .centre else { return CGPoint(x: area.midX - width / 2, y: top) }
        let x = Self.frame(opening, size: CGSize(width: width, height: 0), in: display.visible, margin: margin).minX
        return CGPoint(x: x, y: top)
    }

    /// Where a picker of `size` sits on a display's usable frame: `margin`
    /// from the corner's two edges, less where the frame would not fit, and
    /// never past the far edges. Centre is the middle of the frame.
    static func frame(_ placement: OpeningPlacement, size: CGSize, in visible: CGRect,
                      margin: CGFloat = CGFloat(LayoutTokens.pickerInset)) -> CGRect {
        let size = fitted(size, in: visible.size)
        let spare = CGSize(width: visible.width - size.width, height: visible.height - size.height)
        let inset = CGSize(width: min(margin, spare.width / 2), height: min(margin, spare.height / 2))
        let (x, y): (CGFloat, CGFloat) = switch placement {
        case .centre: (spare.width / 2, spare.height / 2)
        case .topLeft: (inset.width, spare.height - inset.height)
        case .topRight: (spare.width - inset.width, spare.height - inset.height)
        case .bottomLeft: (inset.width, inset.height)
        case .bottomRight: (spare.width - inset.width, inset.height)
        }
        return CGRect(origin: CGPoint(x: visible.minX + x, y: visible.minY + y), size: size)
    }

    private static func anchoredFrame(_ size: CGSize, at anchor: CGPoint, in area: CGRect) -> CGRect {
        let top = min(area.maxY, max(anchor.y, area.minY + min(size.height, MacLayout.initialHeight)))
        let height = min(size.height, top - area.minY)
        return clampedFrame(CGSize(width: size.width, height: height), at: CGPoint(x: anchor.x, y: top), in: area)
    }

    private static func clampedFrame(_ size: CGSize, at anchor: CGPoint, in area: CGRect) -> CGRect {
        CGRect(x: min(max(anchor.x, area.minX), area.maxX - size.width),
               y: min(max(anchor.y - size.height, area.minY), area.maxY - size.height),
               width: size.width, height: size.height)
    }

    mutating func remember(_ frame: CGRect, on display: Display, size: CGSize, inset: CGFloat = 0) -> CGRect {
        self.display = display
        let area = Self.inset(display.visible, by: inset)
        let size = Self.fitted(size, in: area.size)
        let frame = Self.clampedFrame(size, at: CGPoint(x: frame.minX, y: frame.maxY), in: area)
        dragAnchor = CGPoint(x: frame.minX, y: frame.maxY)
        saved[display.id] = [frame.minX - display.bounds.minX, display.bounds.maxY - frame.maxY]
        defaults?.set(saved, forKey: Self.defaultsKey)
        return frame
    }

    mutating func reset(on display: Display) {
        saved.removeValue(forKey: display.id)
        defaults?.set(saved, forKey: Self.defaultsKey)
    }

    mutating func screensChanged(_ displays: [Display], size: CGSize, header: CGFloat, inset: CGFloat = 0) -> CGRect? {
        guard let previous = display else { return nil }
        if let current = displays.first(where: { $0.id == previous.id }) {
            guard current != previous else { return nil }
            return open(on: current, size: size, header: header, inset: inset, placement: opening, tallest: tallest)
        }
        guard let remaining = displays.first else { return nil }
        display = remaining
        dragAnchor = nil
        let area = Self.inset(remaining.visible, by: inset)
        let frame = Self.center(Self.fitted(size, in: area.size), in: area)
        opening = .centre
        defaultTop = frame.maxY
        return frame
    }

    static func openingLimit(in area: CGRect, inset: CGFloat) -> CGSize {
        Self.inset(area, by: inset).size
    }

    private static func inset(_ area: CGRect, by margin: CGFloat) -> CGRect {
        area.insetBy(dx: min(margin, area.width / 4), dy: min(margin, area.height / 4))
    }

    private static func fitted(_ size: CGSize, in area: CGSize) -> CGSize {
        CGSize(width: min(size.width, area.width), height: min(size.height, area.height))
    }

    private static func center(_ size: CGSize, in area: CGRect) -> CGRect {
        CGRect(x: area.midX - size.width / 2, y: area.midY - size.height / 2,
               width: size.width, height: size.height)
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

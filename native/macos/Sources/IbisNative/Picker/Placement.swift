import AppKit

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
    private var dragAnchor: CGPoint?
    private var defaultTop: CGFloat?
    private var opening = OpeningPlacement.centre
    /// The line being written when the picker opened, and the window it is in.
    private(set) var writing: Writing?
    private(set) var display: Display?

    init(defaults: PreferenceStore? = nil) {
        self.defaults = defaults
        sizes = defaults?.dictionary(forKey: Self.sizesKey) as? [String: [Double]] ?? [:]
        saved = defaults?.dictionary(forKey: Self.defaultsKey) as? [String: [Double]] ?? [:]
    }

    mutating func open(on display: Display, size: CGSize, header: CGFloat, restore: Bool = true, inset: CGFloat = 0,
                       placement: OpeningPlacement = .centre, writing: Writing? = nil) -> CGRect {
        self.display = display
        dragAnchor = nil
        // Where the app doesn't say which line is being written, the middle.
        let placement = placement == .sentence ? OpeningPlacement.centre : placement
        opening = placement
        self.writing = writing
        if let writing, let frame = Self.frame(beside: writing, size: size, in: display.visible, margin: inset) {
            opening = .centre
            defaultTop = frame.maxY
            return frame
        }
        let area = Self.inset(display.visible, by: inset)
        let size = Self.fitted(size, in: area.size)
        defaultTop = switch placement {
        case .centre: min(area.maxY, display.visible.maxY - display.visible.height / 4 + header / 2)
        default: Self.frame(placement, size: size, in: display.visible, margin: inset).maxY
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
        // Spotlight sits a quarter down the display; a corner keeps its two margins.
        return Self.anchoredFrame(size, at: defaultAnchor(width: size.width, top: defaultTop ?? area.maxY,
                                                          on: display, in: area, margin: inset), in: area)
    }

    /// A new size keeps the top edge, or the margins of the corner it opened in.
    func fit(_ frame: CGRect, size: CGSize, inset: CGFloat = 0) -> CGRect? {
        guard let display else { return nil }
        if dragAnchor == nil, let writing,
           let frame = Self.frame(beside: writing, size: size, in: display.visible, margin: inset) { return frame }
        let area = Self.inset(display.visible, by: inset)
        let size = Self.fitted(size, in: area.size)
        let top = opening == .centre ? defaultTop ?? frame.maxY
            : Self.frame(opening, size: size, in: display.visible, margin: inset).maxY
        let anchor = dragAnchor ?? defaultAnchor(width: size.width, top: top,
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

    /// Under the line being written, above it where only that side holds the whole picker, and never
    /// over it. Where neither side does, the roomier one takes a shorter picker.
    static func frame(beside writing: Writing, size: CGSize, in visible: CGRect,
                      margin: CGFloat = CGFloat(LayoutTokens.pickerInset)) -> CGRect? {
        let line = writing.line, area = inset(visible, by: margin)
        guard area.width > 0, visible.contains(CGPoint(x: line.midX, y: line.midY)) else { return nil }
        let size = fitted(size, in: area.size)
        let below = line.minY - DesignTokens.gapRelated - area.minY
        // Above, the sentence's line before stays in sight too.
        let above = area.maxY - line.maxY - line.height - DesignTokens.gapRelated
        guard max(below, above) >= least else { return nil }
        let under = below >= size.height || below >= above
        let height = min(size.height, under ? below : above)
        // Centred on the document, so it opens in one place across a page, yet always near the caret.
        let centre = (writing.window?.midX ?? line.midX) - size.width / 2
        let near = min(max(centre, line.maxX + margin - size.width), line.minX - margin)
        let x = min(max(near, area.minX), area.maxX - size.width)
        let y = under ? area.minY + below - height : area.maxY - above
        return CGRect(x: x, y: y, width: size.width, height: height)
    }

    /// The shortest picker worth opening beside a line.
    private static let least: CGFloat = 240

    /// Where a picker of `size` sits on a display's usable frame: `margin`
    /// from the corner's two edges, less where the frame would not fit, and
    /// never past the far edges. Centre is the middle of the frame.
    static func frame(_ placement: OpeningPlacement, size: CGSize, in visible: CGRect,
                      margin: CGFloat = CGFloat(LayoutTokens.pickerInset)) -> CGRect {
        let size = fitted(size, in: visible.size)
        let spare = CGSize(width: visible.width - size.width, height: visible.height - size.height)
        let inset = CGSize(width: min(margin, spare.width / 2), height: min(margin, spare.height / 2))
        let (x, y): (CGFloat, CGFloat) = switch placement {
        case .centre, .sentence: (spare.width / 2, spare.height / 2)
        case .side: (spare.width - inset.width, spare.height / 2)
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
        // Beside a line, a move holds until the picker closes: the next line is somewhere else.
        guard writing == nil else { return frame }
        saved[display.id] = [frame.minX - display.bounds.minX, display.bounds.maxY - frame.maxY]
        defaults?.set(saved, forKey: Self.defaultsKey)
        return frame
    }

    func size(on display: Display) -> CGSize? {
        guard let pair = sizes[display.id], pair.count == 2, pair.allSatisfy({ $0.isFinite && $0 > 0 }) else { return nil }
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

    mutating func screensChanged(_ displays: [Display], size: CGSize, header: CGFloat, inset: CGFloat = 0) -> CGRect? {
        guard let previous = display else { return nil }
        if let current = displays.first(where: { $0.id == previous.id }) {
            guard current != previous else { return nil }
            return open(on: current, size: size, header: header, inset: inset, placement: opening)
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

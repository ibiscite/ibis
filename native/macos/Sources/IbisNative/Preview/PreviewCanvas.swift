import AppKit
import SwiftUI

struct PreviewCanvasPage {
    let number: Int
    let size: CGSize
    let accessibilityLabel: String
}

struct PreviewCanvasLine: Equatable {
    let text: String
    let rect: CGRect
}

struct PreviewCanvasPoint: Equatable {
    let page: Int
    let point: CGPoint
}

struct PreviewCanvasJump: Equatable {
    let place: PreviewCanvasPoint
    let revision: Int
}

enum PreviewCanvasZoom: Equatable {
    case fitWidth
    case actualSize
    case scale(CGFloat)

    static func fit(viewport: CGFloat, page: CGFloat, margin: CGFloat) -> CGFloat {
        min(viewport - 2 * margin, CGFloat(LayoutTokens.readerPageMax)) / page
    }

    func stepped(by factor: CGFloat, fit: CGFloat) -> Self {
        let current: CGFloat
        switch self {
        case .fitWidth: current = fit
        case .actualSize: current = 1
        case .scale(let value): current = value
        }
        let next = max(0.5, min(4, current * factor))
        if factor < 1 && next > current { return self }
        return .scale(next)
    }
}

struct PreviewCanvasDrag {
    enum Mode { case text, word, line, region }
    let from: PreviewCanvasPoint
    let to: PreviewCanvasPoint
    let mode: Mode
}

struct PreviewCanvasTileRequest: Hashable {
    /// The most pixels one tile has on a side.
    static let side = 512
    let page: Int
    let scale: Int
    let x: Int
    let y: Int
    let width: Int
    let height: Int
    let prefetch: Bool

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.page == rhs.page && lhs.scale == rhs.scale && lhs.x == rhs.x && lhs.y == rhs.y
            && lhs.width == rhs.width && lhs.height == rhs.height
    }

    func hash(into hasher: inout Hasher) {
        hasher.combine(page)
        hasher.combine(scale)
        hasher.combine(x)
        hasher.combine(y)
        hasher.combine(width)
        hasher.combine(height)
    }
}

/// Marked places on a page, in the color they were given or the usual yellow.
struct PreviewCanvasMark: Equatable {
    var color: String?
    let rect: CGRect

    /// The declared `#rrggbb` as a color, or nil for anything else.
    static func color(_ value: String?) -> NSColor? {
        guard let value, value.count == 7, value.first == "#", let rgb = UInt32(value.dropFirst(), radix: 16) else { return nil }
        return NSColor(srgbRed: CGFloat(rgb >> 16 & 255) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
                       blue: CGFloat(rgb & 255) / 255, alpha: 1)
    }
}

struct PreviewCanvas: NSViewRepresentable {
    let pageCount: Int
    let initialPage: PreviewCanvasPage?
    var jump: PreviewCanvasJump? = nil
    var zoom: PreviewCanvasZoom = .fitWidth
    var highlights: [Int: [PreviewCanvasMark]] = [:]
    var selection: [Int: [CGRect]] = [:]
    var pageLabels: [Int: String] = [:]
    let title: String
    var drawFailure: String = ""
    var noText: String = ""
    var selectLabel: String = ""
    let loadPage: @MainActor (Int) async throws -> PreviewCanvasPage
    let loadTile: @MainActor (PreviewCanvasTileRequest) async throws -> CGImage
    let loadText: @MainActor (Int) async throws -> [PreviewCanvasLine]
    let onPlace: (PreviewCanvasPoint) -> Void
    let onSelectionStart: (UUID) -> Void
    let onSelection: (PreviewCanvasDrag?, UUID?) -> Void
    var onFit: (CGFloat) -> Void = { _ in }
    var onZoom: (PreviewCanvasZoom) -> Void = { _ in }
    var register: (PreviewDocumentView) -> Void = { _ in }
    var menu: () -> NSMenu? = { nil }

    func makeNSView(context: Context) -> NSScrollView { makeScrollView() }

    func makeScrollView() -> NSScrollView {
        let scroll = PreviewScrollView()
        scroll.update(self)
        register(scroll.canvas)
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        (scroll as? PreviewScrollView)?.update(self)
    }

    static func dismantleNSView(_ scroll: NSScrollView, coordinator: ()) {
        (scroll as? PreviewScrollView)?.canvas.stop()
    }
}

private final class PreviewScrollView: NSScrollView {
    let canvas = PreviewDocumentView()
    private var layingOut = false

    init() {
        super.init(frame: .zero)
        hasVerticalScroller = true
        hasHorizontalScroller = true
        autohidesScrollers = true
        drawsBackground = true
        backgroundColor = .windowBackgroundColor
        documentView = canvas
        allowsMagnification = true
        // Keep the content view extensible when fitting unusually wide pages.
        minMagnification = 0.001
        maxMagnification = 4
    }

    required init?(coder: NSCoder) { nil }

    func update(_ model: PreviewCanvas) {
        layingOut = true
        canvas.update(model)
        layingOut = false
    }

    override func layout() {
        super.layout()
        if !layingOut {
            layingOut = true
            canvas.resize()
            layingOut = false
        }
    }

    override func reflectScrolledClipView(_ clipView: NSClipView) {
        super.reflectScrolledClipView(clipView)
        if !layingOut { canvas.updatePlace() }
        canvas.scheduleRefresh()
    }

    override func magnify(with event: NSEvent) {
        super.magnify(with: event)
        canvas.pinch(magnification)
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        canvas.scheduleRefresh()
    }
}

private final class PreviewPaperView: NSView {
    private var tiles: [PreviewCanvasTileRequest: CALayer] = [:]
    private let marks = CALayer()
    private var marksByColor: [String?: CAShapeLayer] = [:]
    private let selected = CAShapeLayer()
    private let failure = NSTextField(wrappingLabelWithString: "")
    private var accessibleLines: [PreviewCanvasLine] = []
    private var lineElements: [NSAccessibilityElement] = []
    private var pageLabel = ""
    private var selectLabel = ""
    private var selectLine: ((CGRect) -> Void)?

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = NSColor.white.cgColor
        updateBorder()
        layer?.addSublayer(marks)
        layer?.addSublayer(selected)
        failure.alignment = .center
        failure.textColor = .darkGray
        failure.isHidden = true
        addSubview(failure)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
    }

    required init?(coder: NSCoder) { nil }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateBorder()
    }

    private func updateBorder() {
        let contrast = NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast
        layer?.borderWidth = contrast ? 1 : 0.5
        layer?.borderColor = (contrast ? NSColor.gray : NSColor.separatorColor).cgColor
    }

    override func layout() {
        super.layout()
        failure.frame = NSRect(x: 12, y: max(0, bounds.midY - 20), width: max(0, bounds.width - 24), height: 40)
    }

    func showFailure(_ message: String) {
        failure.stringValue = message
        failure.isHidden = message.isEmpty
    }

    func placeTile(_ request: PreviewCanvasTileRequest, image: CGImage, fullSize: CGSize) {
        let tile = CALayer()
        tile.contents = image
        let x = bounds.width / fullSize.width
        let y = bounds.height / fullSize.height
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        tile.frame = CGRect(x: CGFloat(request.x) * x, y: CGFloat(request.y) * y,
                            width: CGFloat(request.width) * x, height: CGFloat(request.height) * y)
        layer?.insertSublayer(tile, below: marks)
        CATransaction.commit()
        tiles[request] = tile
    }

    func retainTiles(_ requests: Set<PreviewCanvasTileRequest>) {
        for key in Array(tiles.keys) where !requests.contains(key) {
            tiles.removeValue(forKey: key)?.removeFromSuperlayer()
        }
    }

    func decorate(highlights: [PreviewCanvasMark], selection: [CGRect]) {
        func path(_ rectangles: [CGRect]) -> CGPath {
            let path = CGMutablePath()
            for rectangle in rectangles {
                let clipped = rectangle.intersection(bounds)
                if !clipped.isEmpty { path.addRect(clipped) }
            }
            return path
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        marks.frame = bounds
        let colors = Dictionary(grouping: highlights, by: \.color)
        for color in Array(marksByColor.keys) where colors[color] == nil {
            marksByColor.removeValue(forKey: color)?.removeFromSuperlayer()
        }
        for (color, places) in colors {
            let shape = marksByColor[color] ?? {
                let shape = CAShapeLayer()
                marks.addSublayer(shape)
                marksByColor[color] = shape
                return shape
            }()
            shape.frame = marks.bounds
            shape.path = path(places.map(\.rect))
            shape.fillColor = (PreviewCanvasMark.color(color) ?? .systemYellow).withAlphaComponent(0.34).cgColor
        }
        selected.frame = bounds
        selected.path = path(selection)
        selected.fillColor = NSColor.controlAccentColor.withAlphaComponent(0.30).cgColor
        CATransaction.commit()
    }

    func describe(label: String, lines: [PreviewCanvasLine], action: String, select: @escaping (CGRect) -> Void) {
        if pageLabel != label {
            setAccessibilityLabel(label)
            pageLabel = label
        }
        selectLine = select
        guard lines != accessibleLines || action != selectLabel else { return }
        accessibleLines = lines
        selectLabel = action
        lineElements = lines.map { line in
            let element = NSAccessibilityElement()
            element.setAccessibilityRole(.staticText)
            element.setAccessibilityLabel(line.text)
            element.setAccessibilityParent(self)
            if !action.isEmpty {
                element.setAccessibilityCustomActions([NSAccessibilityCustomAction(name: action) { [weak self] in
                    guard let select = self?.selectLine else { return false }
                    select(line.rect)
                    return true
                }])
            }
            return element
        }
        NSAccessibility.post(element: self, notification: .layoutChanged)
    }

    override func accessibilityChildren() -> [Any]? {
        if !failure.isHidden { return [failure] }
        guard let window else { return [] }
        for (line, element) in zip(accessibleLines, lineElements) {
            element.setAccessibilityFrame(window.convertToScreen(convert(line.rect, to: nil)))
        }
        return lineElements
    }
}

final class PreviewDocumentView: NSView {
    private let margin = CGFloat(LayoutTokens.readerPageMargin)
    private let tileSide = PreviewCanvasTileRequest.side
    private var model: PreviewCanvas?
    private var pages: [Int: PreviewCanvasPage] = [:]
    private var frames: [CGRect] = []
    private var paper: [Int: PreviewPaperView] = [:]
    private var text: [Int: [PreviewCanvasLine]] = [:]
    private var failedPages: Set<Int> = []
    private var failedText: Set<Int> = []
    private var failedTiles: Set<PreviewCanvasTileRequest> = []
    private var loadedTiles: Set<PreviewCanvasTileRequest> = []
    private var activeTiles: Set<PreviewCanvasTileRequest> = []
    private var pageTask: Task<Void, Never>?
    private var pageLoading: Int?
    private var textTask: Task<Void, Never>?
    private var textLoading: Int?
    private var tileTask: Task<Void, Never>?
    private var tileLoading: PreviewCanvasTileRequest?
    private var refreshTask: Task<Void, Never>?
    private var placeTask: Task<Void, Never>?
    private var lastPlace: PreviewCanvasPoint?
    private var announcedPage: Int?
    private var lastJump: PreviewCanvasJump?
    private var pendingJump: PreviewCanvasPoint?
    private var appliedZoom: PreviewCanvasZoom?
    private var viewportWidth: CGFloat = 0
    private var estimate = CGSize(width: 612, height: 792)
    private var widestPage: CGFloat = 612
    private struct Tracking {
        let id = UUID()
        let start: PreviewCanvasPoint
        let mode: PreviewCanvasDrag.Mode
        var end: PreviewCanvasPoint?
    }
    private var tracking: Tracking?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    init() {
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
    }

    required init?(coder: NSCoder) { nil }

    func update(_ model: PreviewCanvas) {
        let firstUpdate = self.model == nil
        self.model = model
        setAccessibilityLabel(model.title)
        if firstUpdate {
            if let initial = model.initialPage {
                pages[initial.number] = initial
                estimate = initial.size
                widestPage = initial.size.width
            }
            rebuild()
        }
        resize()
        scheduleRefresh()
    }

    func stop() {
        cancelSelection()
        pageTask?.cancel()
        textTask?.cancel()
        tileTask?.cancel()
        refreshTask?.cancel()
        placeTask?.cancel()
        model = nil
    }

    func resize() {
        guard let model, let scroll = enclosingScrollView else { return }
        let newWidth = scroll.contentView.frame.width
        guard newWidth > 0 else { return }
        if newWidth != viewportWidth || appliedZoom != model.zoom {
            let anchor = currentPlace
            viewportWidth = newWidth
            appliedZoom = model.zoom
            switch model.zoom {
            case .fitWidth:
                let fit = PreviewCanvasZoom.fit(viewport: newWidth, page: widestPage, margin: margin)
                scroll.magnification = max(scroll.minMagnification, min(4, fit))
                model.onFit(scroll.magnification)
            case .actualSize:
                scroll.magnification = 1
            case .scale(let value):
                scroll.magnification = max(0.5, min(4, value))
            }
            rebuild()
            if let anchor { go(to: anchor, inset: 0) }
        }
        if let jump = model.jump, jump != lastJump {
            lastJump = jump
            pendingJump = pages[jump.place.page] == nil ? jump.place : nil
            go(to: jump.place)
        }
        scheduleRefresh()
    }

    func pinch(_ scale: CGFloat) {
        let zoom = PreviewCanvasZoom.scale(max(0.5, min(4, scale)))
        appliedZoom = zoom
        if case .scale(let limited) = zoom, limited != scale {
            enclosingScrollView?.magnification = limited
        }
        rebuild()
        model?.onZoom(zoom)
        scheduleRefresh()
    }

    private func rebuild() {
        guard let model else { return }
        let scale = enclosingScrollView?.magnification ?? 1
        let width = max(widestPage + 2 * margin / scale, viewportWidth / scale)
        var y = margin / scale
        frames = (0..<max(0, model.pageCount)).map { index in
            let size = pages[index + 1]?.size ?? estimate
            let frame = CGRect(x: (width - size.width) / 2, y: y, width: size.width, height: size.height)
            y = frame.maxY + margin / scale
            return frame
        }
        setFrameSize(NSSize(width: width, height: y))
        for (page, view) in paper { view.frame = frames[page - 1] }
    }

    private func page(at y: CGFloat) -> Int? {
        guard !frames.isEmpty else { return nil }
        var first = 0
        var last = frames.count - 1
        while first < last {
            let mid = (first + last) / 2
            if y > frames[mid].maxY + margin / (2 * (enclosingScrollView?.magnification ?? 1)) { first = mid + 1 }
            else { last = mid }
        }
        return first + 1
    }

    private var currentPlace: PreviewCanvasPoint? {
        let visible = visibleRect
        guard let number = page(at: visible.minY + min(24, visible.height / 3)) else { return nil }
        let frame = frames[number - 1]
        return PreviewCanvasPoint(page: number, point: CGPoint(x: 0, y: max(0, visible.minY - frame.minY)))
    }

    private func go(to place: PreviewCanvasPoint, inset: CGFloat? = nil) {
        guard frames.indices.contains(place.page - 1), let scroll = enclosingScrollView else { return }
        let frame = frames[place.page - 1]
        var origin = scroll.contentView.bounds.origin
        origin.y = frame.minY + min(frame.height, max(0, place.point.y)) - (inset ?? margin / scroll.magnification)
        self.scroll(to: origin, in: scroll)
    }

    private func scroll(to origin: CGPoint, in scroll: NSScrollView) {
        let clip = scroll.contentView
        let bounds = clip.constrainBoundsRect(CGRect(origin: origin, size: clip.bounds.size))
        clip.scroll(to: bounds.origin)
        scroll.reflectScrolledClipView(clip)
    }

    func scheduleRefresh() {
        guard model != nil, refreshTask == nil else { return }
        refreshTask = Task { [weak self] in
            guard !Task.isCancelled, let self else { return }
            self.refreshTask = nil
            self.refresh()
        }
    }

    private func refresh() {
        guard let model, let scroll = enclosingScrollView, !visibleRect.isEmpty,
              let first = page(at: visibleRect.minY), let last = page(at: visibleRect.maxY) else { return }
        let visible = Array(first...last)
        let nearby = [first - 1, last + 1].filter { frames.indices.contains($0 - 1) }
        let interested = visible + nearby
        let retained = Set(interested)
        for page in Array(paper.keys) where !retained.contains(page) {
            paper.removeValue(forKey: page)?.removeFromSuperview()
        }
        text = text.filter { retained.contains($0.key) }
        for page in interested {
            let view = paper[page] ?? PreviewPaperView()
            if view.superview == nil {
                view.frame = frames[page - 1]
                addSubview(view)
                paper[page] = view
            }
            let label = model.pageLabels[page] ?? pages[page]?.accessibilityLabel ?? ""
            let lines = text[page] ?? []
            let missingText = text[page]?.isEmpty == true && !model.noText.isEmpty
            view.describe(label: missingText ? [label, model.noText].joined(separator: ". ") : label,
                          lines: lines, action: model.selectLabel) { [weak self] rect in
                let from = PreviewCanvasPoint(page: page, point: CGPoint(x: rect.minX, y: rect.midY))
                let to = PreviewCanvasPoint(page: page, point: CGPoint(x: rect.maxX, y: rect.midY))
                self?.select(PreviewCanvasDrag(from: from, to: to, mode: .text), gesture: nil)
            }
            view.showFailure(failedPages.contains(page) ? model.drawFailure : "")
            let transient = regionRects(page: page)
            view.decorate(highlights: model.highlights[page] ?? [],
                          selection: (model.selection[page] ?? []) + transient)
        }
        let magnification = min(4, scroll.magnification)
        let backing = window?.backingScaleFactor ?? 1
        // Round the scale so tiny changes while pinching do not request a new tile.
        let scale = max(1, min(16000, Int((magnification * backing * 40).rounded()) * 25))
        let requests = interested.flatMap { number in
            tileRequests(for: number, scale: scale, prefetch: !visible.contains(number))
        }
        let needed = Set(requests)
        activeTiles = needed
        let next = requests.first(where: { !loadedTiles.contains($0) && !failedTiles.contains($0) })
        if let loading = tileLoading,
           !needed.contains(loading) || (loading.prefetch && next?.prefetch == false && next != loading) {
            tileTask?.cancel()
            tileTask = nil
            tileLoading = nil
        }
        if let loading = pageLoading, !retained.contains(loading) {
            pageTask?.cancel()
            pageTask = nil
            pageLoading = nil
        }
        if let loading = textLoading, !retained.contains(loading) {
            textTask?.cancel()
            textTask = nil
            textLoading = nil
        }
        for (page, view) in paper {
            view.retainTiles(Set(requests.filter { $0.page == page }))
        }
        loadedTiles.formIntersection(needed)
        failedTiles.formIntersection(needed)
        for request in failedTiles {
            paper[request.page]?.showFailure(model.drawFailure)
        }
        let pageOrder = (pendingJump.map { [$0.page] } ?? []) + interested
        if let page = pageOrder.first(where: {
            frames.indices.contains($0 - 1) && pages[$0] == nil && !failedPages.contains($0)
        }) {
            requestPage(page, using: model)
        }
        if let next {
            requestTile(next, using: model)
        }
        if let page = visible.first(where: { text[$0] == nil && !failedText.contains($0) && pages[$0] != nil }) {
            requestText(page, using: model)
        }
        updatePlace()
    }

    private func pixelSize(for number: Int, scale: Int) -> CGSize {
        let size = frames[number - 1].size
        let ratio = CGFloat(scale) / 1000
        return CGSize(width: max(1, (size.width * ratio).rounded()),
                      height: max(1, (size.height * ratio).rounded()))
    }

    private func tileRequests(for number: Int, scale: Int, prefetch: Bool) -> [PreviewCanvasTileRequest] {
        guard pages[number] != nil else { return [] }
        let frame = frames[number - 1]
        var viewport = visibleRect
        if prefetch {
            // Prepare the edge that will enter view first, even for poster-size pages.
            viewport.origin.y = frame.minY < viewport.minY ? frame.maxY - viewport.height : frame.minY
        }
        let region = frame.intersection(viewport).offsetBy(dx: -frame.minX, dy: -frame.minY)
        guard !region.isEmpty else { return [] }
        let full = pixelSize(for: number, scale: scale)
        let left = Int(floor(region.minX * full.width / frame.width))
        let top = Int(floor(region.minY * full.height / frame.height))
        let right = min(Int(full.width), Int(ceil(region.maxX * full.width / frame.width)))
        let bottom = min(Int(full.height), Int(ceil(region.maxY * full.height / frame.height)))
        return stride(from: top / tileSide * tileSide, to: bottom, by: tileSide).flatMap { y in
            stride(from: left / tileSide * tileSide, to: right, by: tileSide).map { x in
                PreviewCanvasTileRequest(page: number, scale: scale, x: x, y: y,
                                         width: min(tileSide, Int(full.width) - x),
                                         height: min(tileSide, Int(full.height) - y), prefetch: prefetch)
            }
        }
    }

    private func requestPage(_ number: Int, using model: PreviewCanvas) {
        guard pageTask == nil else { return }
        pageLoading = number
        pageTask = Task { [weak self] in
            let result = try? await model.loadPage(number)
            guard !Task.isCancelled, let self else { return }
            self.pageTask = nil
            self.pageLoading = nil
            if let result, result.number == number, result.size.width > 0, result.size.height > 0,
               result.size.width.isFinite, result.size.height.isFinite {
                let anchor = self.currentPlace
                self.pages[number] = result
                if result.size.width > self.widestPage {
                    self.widestPage = result.size.width
                    self.appliedZoom = nil
                    self.resize()
                } else {
                    self.rebuild()
                }
                if let anchor { self.go(to: anchor, inset: 0) }
            } else {
                self.failedPages.insert(number)
            }
            if let target = self.pendingJump, target.page == number {
                self.pendingJump = nil
                self.go(to: target)
            }
            self.scheduleRefresh()
        }
    }

    private func requestTile(_ request: PreviewCanvasTileRequest, using model: PreviewCanvas) {
        guard tileTask == nil else { return }
        tileLoading = request
        tileTask = Task { [weak self] in
            let result = try? await model.loadTile(request)
            guard !Task.isCancelled, let self else { return }
            self.tileTask = nil
            self.tileLoading = nil
            guard self.activeTiles.contains(request) else { return }
            if let result, let view = self.paper[request.page] {
                view.placeTile(request, image: result, fullSize: self.pixelSize(for: request.page, scale: request.scale))
                self.loadedTiles.insert(request)
            } else {
                self.failedTiles.insert(request)
            }
            self.scheduleRefresh()
        }
    }

    private func requestText(_ number: Int, using model: PreviewCanvas) {
        guard textTask == nil else { return }
        textLoading = number
        textTask = Task { [weak self] in
            let result = try? await model.loadText(number)
            guard !Task.isCancelled, let self else { return }
            self.textTask = nil
            self.textLoading = nil
            if let result { self.text[number] = result }
            else { self.failedText.insert(number) }
            self.scheduleRefresh()
        }
    }

    func updatePlace(immediately: Bool = false) {
        guard let model, !visibleRect.isEmpty, let place = currentPlace, immediately || place != lastPlace else { return }
        lastPlace = place
        model.onPlace(place)
        placeTask?.cancel()
        if immediately { return }
        placeTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled, let self else { return }
            if self.window?.firstResponder === self, self.announcedPage != place.page,
               let label = self.model?.pageLabels[place.page] ?? self.pages[place.page]?.accessibilityLabel {
                self.announcedPage = place.page
                NSAccessibility.post(element: self, notification: .announcementRequested,
                                     userInfo: [.announcement: label, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
            }
        }
    }

    override func accessibilityChildren() -> [Any]? {
        paper.keys.sorted().compactMap { paper[$0] }
    }

    private func location(_ event: NSEvent, withinPaper: Bool, on fixedPage: Int? = nil) -> PreviewCanvasPoint? {
        let location = convert(event.locationInWindow, from: nil)
        guard let page = fixedPage ?? page(at: location.y), frames.indices.contains(page - 1) else { return nil }
        let frame = frames[page - 1]
        guard !withinPaper || frame.contains(location) else { return nil }
        return PreviewCanvasPoint(page: page, point: CGPoint(
            x: min(frame.width, max(0, location.x - frame.minX)),
            y: min(frame.height, max(0, location.y - frame.minY))
        ))
    }

    func stopTracking() {
        guard tracking != nil else { return }
        tracking = nil
        NotificationCenter.default.removeObserver(self, name: NSWindow.didResignKeyNotification, object: window)
        scheduleRefresh()
    }

    @objc private func cancelSelection(_ notification: Notification? = nil) {
        guard let tracking else { return }
        stopTracking()
        model?.onSelection(nil, tracking.id)
    }

    override func cancelOperation(_ sender: Any?) { cancelSelection() }

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow !== window { cancelSelection() }
        super.viewWillMove(toWindow: newWindow)
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        stopTracking()
        guard let start = location(event, withinPaper: true) else {
            model?.onSelection(nil, nil)
            return
        }
        let mode: PreviewCanvasDrag.Mode = event.modifierFlags.contains(.option) ? .region
            : event.clickCount == 2 ? .word : event.clickCount > 2 ? .line : .text
        let drag = Tracking(start: start, mode: mode)
        tracking = drag
        NotificationCenter.default.addObserver(self, selector: #selector(cancelSelection(_:)),
            name: NSWindow.didResignKeyNotification, object: window)
        model?.onSelectionStart(drag.id)
    }

    private func endpoint(_ event: NSEvent, for drag: Tracking) -> PreviewCanvasPoint? {
        location(event, withinPaper: false, on: drag.mode == .region ? drag.start.page : nil)
    }

    private func select(_ drag: PreviewCanvasDrag, gesture: UUID?) {
        stopTracking()
        // A delayed scroll from before mouse-up must not count as leaving the passage.
        if enclosingScrollView != nil { updatePlace(immediately: true) }
        model?.onSelection(drag, gesture)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let drag = tracking else { return }
        autoscroll(with: event)
        tracking?.end = endpoint(event, for: drag)
        if drag.mode == .region { scheduleRefresh() }
    }

    override func mouseUp(with event: NSEvent) {
        guard let drag = tracking else { return }
        let clicked = drag.mode == .word || drag.mode == .line
        guard let end = endpoint(event, for: drag), clicked || (drag.end != nil && drag.start != end) else {
            cancelSelection()
            return
        }
        select(PreviewCanvasDrag(from: drag.start, to: end, mode: drag.mode), gesture: drag.id)
    }

    override func menu(for event: NSEvent) -> NSMenu? { model?.menu() }

    private func regionRects(page: Int) -> [CGRect] {
        guard let tracking, tracking.mode == .region, page == tracking.start.page,
              let end = tracking.end?.point else { return [] }
        let start = tracking.start.point
        return [CGRect(x: start.x, y: start.y, width: end.x - start.x, height: end.y - start.y).standardized]
    }

    override func keyDown(with event: NSEvent) {
        guard let scroll = enclosingScrollView else { return super.keyDown(with: event) }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if flags.contains(.command), let model {
            switch event.charactersIgnoringModifiers {
            case "0": model.onZoom(.fitWidth)
            case "+", "=": model.onZoom(model.zoom.stepped(by: 1.2, fit: scroll.magnification))
            case "-": model.onZoom(model.zoom.stepped(by: 1 / 1.2, fit: scroll.magnification))
            default: super.keyDown(with: event)
            }
            return
        }
        let page = currentPlace?.page ?? 1
        var origin = scroll.contentView.bounds.origin
        let step = scroll.contentView.bounds.height * 0.9
        switch event.keyCode {
        case 125 where flags.contains(.option): go(to: top(of: min(frames.count, page + 1))); return
        case 126 where flags.contains(.option): go(to: top(of: max(1, page - 1))); return
        case 125: origin.y += 36 / scroll.magnification
        case 126: origin.y -= 36 / scroll.magnification
        case 123: origin.x -= 36 / scroll.magnification
        case 124: origin.x += 36 / scroll.magnification
        case 121: origin.y += step
        case 116: origin.y -= step
        case 49: origin.y += flags.contains(.shift) ? -step : step
        case 115: go(to: top(of: 1)); return
        case 119: go(to: top(of: frames.count)); return
        default: super.keyDown(with: event); return
        }
        self.scroll(to: origin, in: scroll)
    }

    private func top(of page: Int) -> PreviewCanvasPoint {
        PreviewCanvasPoint(page: page, point: .zero)
    }
}

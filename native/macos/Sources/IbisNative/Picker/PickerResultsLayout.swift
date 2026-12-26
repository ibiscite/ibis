import CoreGraphics

/// Scroll and number the rows the window actually laid out. The rectangles
/// use the scroll content's coordinates and retain the engine's row order.
struct PickerResultsLayout {
    let viewport: CGRect
    let maximumOffset: CGFloat
    let offset: CGFloat
    let visibleRows: [ItemRef]
    let numberedRows: [ItemRef]
    private let rows: [ItemRef: CGRect]
    private let first: ItemRef?

    init(order: [ItemRef], commands: Set<ItemRef> = [], rows: [ItemRef: CGRect], contentHeight: CGFloat, viewport: CGRect, offset: CGFloat) {
        self.rows = rows
        first = order.first
        self.viewport = viewport
        let height = viewport.height
        maximumOffset = max(0, contentHeight - height)
        self.offset = min(max(0, offset), maximumOffset)
        let clipTop = self.offset
        let clipBottom = clipTop + height
        visibleRows = order.filter { item in
            guard let row = rows[item] else { return false }
            return row.minY >= clipTop - Self.rounding && row.maxY <= clipBottom + Self.rounding
        }
        numberedRows = Array(visibleRows.filter { !commands.contains($0) }.prefix(9))
    }

    private static let rounding: CGFloat = 0.5

    func number(for item: ItemRef) -> Int? {
        numberedRows.firstIndex(of: item).map { $0 + 1 }
    }

    /// The shortest scroll that shows the entire selected row.
    func revealOffset(for item: ItemRef) -> CGFloat? {
        guard viewport.height > 0, let band = rows[item] else { return nil }
        // When the first row and its heading fit, reveal both even if only the heading is clipped.
        if item == first, band.maxY <= viewport.height + Self.rounding, offset > Self.rounding { return 0 }
        guard !visibleRows.contains(item) else { return nil }
        let target = band.minY < offset ? band.minY : band.maxY - viewport.height
        return min(max(0, target), maximumOffset)
    }
}

struct PickerMeasurements: Equatable {
    var chromeHeight: CGFloat = 0
    var bodyHeight: CGFloat = 0
    var list: CGRect = .zero
    var rows: [ItemRef: CGRect] = [:]
}

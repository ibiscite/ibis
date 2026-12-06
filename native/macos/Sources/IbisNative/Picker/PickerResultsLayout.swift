import CoreGraphics

/// The fixed bands that the picker draws, in top-down window coordinates.
/// Rows and the scroll offset use coordinates within the results content.
struct PickerResultsLayout {
    let viewport: CGRect
    let maximumOffset: CGFloat
    let offset: CGFloat
    let visibleRows: [ItemRef]
    let numberedRows: [ItemRef]
    private let rows: [(id: ItemRef, band: Range<CGFloat>)]

    init(sections: [PickerSection], grid: PickerGrid, density: Density, window: CGSize,
         top: CGFloat, bottom: CGFloat, offset: CGFloat) {
        let (rows, contentHeight) = Self.bands(sections, grid: grid, density: density)
        self.rows = rows
        let height = max(0, window.height - top - bottom)
        viewport = CGRect(x: 0, y: top, width: window.width, height: height)
        maximumOffset = max(0, contentHeight - height)
        self.offset = min(max(0, offset), maximumOffset)
        let clipTop = self.offset
        let clipBottom = clipTop + height
        visibleRows = rows.filter { $0.band.lowerBound >= clipTop - Self.rounding
            && $0.band.upperBound <= clipBottom + Self.rounding }.map(\.id)
        numberedRows = Array(visibleRows.prefix(9))
    }

    private static let rounding: CGFloat = 0.000_001

    /// At most eight whole rows at first. Include a heading only when its row fits.
    static func openingHeight(sections: [PickerSection], grid: PickerGrid, density: Density,
                              available: CGFloat) -> CGFloat {
        let (rows, _) = bands(sections, grid: grid, density: density)
        let last = rows.prefix(8).last { $0.band.upperBound + grid.resultsInset <= available + rounding }
        return last.map { $0.band.upperBound + grid.resultsInset } ?? available
    }

    private static func bands(_ sections: [PickerSection], grid: PickerGrid, density: Density)
        -> ([(id: ItemRef, band: Range<CGFloat>)], CGFloat) {
        let rowHeight = grid.row(density)
        var y = grid.resultsInset
        var rows: [(id: ItemRef, band: Range<CGFloat>)] = []
        for section in sections {
            y += grid.heading
            for row in section.rows {
                rows.append((row.id, y..<(y + rowHeight)))
                y += rowHeight
            }
        }
        return (rows, y + grid.resultsInset)
    }

    func number(for item: ItemRef) -> Int? {
        numberedRows.firstIndex(of: item).map { $0 + 1 }
    }

    /// The shortest scroll that shows the entire selected row.
    func revealOffset(for item: ItemRef) -> CGFloat? {
        guard viewport.height > 0, !visibleRows.contains(item),
              let band = rows.first(where: { $0.id == item })?.band else { return nil }
        let target = band.lowerBound < offset ? band.lowerBound : band.upperBound - viewport.height
        return min(max(0, target), maximumOffset)
    }
}

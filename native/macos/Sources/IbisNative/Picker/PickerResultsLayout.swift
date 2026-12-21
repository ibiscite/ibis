import CoreGraphics

/// Only fully visible, realized list rows have a Command-number shortcut.
struct PickerResultsLayout {
    let viewport: CGRect
    let maximumOffset: CGFloat
    let offset: CGFloat
    let visibleRows: [ItemRef]
    var numberedRows: ArraySlice<ItemRef> { visibleRows.prefix(9) }

    init(order: [ItemRef], rows: [ItemRef: CGRect], viewport: CGRect, geometry: CGRect) {
        self.viewport = viewport
        maximumOffset = max(0, geometry.height - viewport.height)
        offset = min(max(0, geometry.minY), maximumOffset)
        visibleRows = order.filter { item in
            guard let row = rows[item], row.height > 0 else { return false }
            return row.minY >= -0.5 && row.maxY <= viewport.height + 0.5
        }
    }

    func number(for item: ItemRef) -> Int? {
        numberedRows.firstIndex(of: item).map { $0 + 1 }
    }
}

struct PickerMeasurements: Equatable {
    var chromeHeight: CGFloat = 0
    var bodyHeight: CGFloat = 0
    var list: CGRect = .zero
    var rows: [ItemRef: CGRect] = [:]
}

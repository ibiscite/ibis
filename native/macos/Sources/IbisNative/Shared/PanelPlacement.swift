import AppKit

enum PanelPlacement {
    static func beside(size: CGSize, anchor: CGRect, within area: CGRect, gap: CGFloat = 10,
                       direction: NSUserInterfaceLayoutDirection = .leftToRight) -> CGRect {
        let width = min(size.width, area.width)
        let height = min(size.height, area.height)
        let besideY = min(max(anchor.maxY - height, area.minY), area.maxY - height)
        let centeredX = min(max(anchor.midX - width / 2, area.minX), area.maxX - width)
        let right = CGRect(x: anchor.maxX + gap, y: besideY, width: width, height: height)
        let left = CGRect(x: anchor.minX - gap - width, y: besideY, width: width, height: height)
        let prefersLeft = direction == .rightToLeft
        let sides = prefersLeft ? [left, right] : [right, left]
        let candidates = sides + [
            CGRect(x: centeredX, y: anchor.minY - gap - height, width: width, height: height),
            CGRect(x: centeredX, y: anchor.maxY + gap, width: width, height: height),
        ]
        if let frame = candidates.first(where: { area.contains($0) }) { return frame }

        // If there is room nowhere around the anchor, use the edge with more room beside it.
        let roomOnRight = area.maxX - anchor.maxX
        let roomOnLeft = anchor.minX - area.minX
        let useLeftEdge = roomOnLeft > roomOnRight || (roomOnLeft == roomOnRight && prefersLeft)
        let edge = useLeftEdge ? area.minX : area.maxX - width
        return CGRect(x: edge, y: besideY, width: width, height: height)
    }

    /// Where a paper opens to be read beside a text: in the room its window leaves. Where that is too
    /// narrow, over the side the line being written is not on. As high as the text's window.
    static func reading(beside text: CGRect, line: CGRect?, within area: CGRect, least: CGSize,
                        widest: CGFloat = 850, gap: CGFloat = 10) -> CGRect {
        let left = text.minX - area.minX - gap, right = area.maxX - text.maxX - gap
        let height = min(max(text.height, least.height), area.height)
        let y = min(max(text.maxY - height, area.minY), area.maxY - height)
        if max(left, right) >= least.width {
            let width = min(max(left, right), widest)
            return CGRect(x: right >= left ? text.maxX + gap : text.minX - gap - width, y: y, width: width, height: height)
        }
        let width = min(max(least.width, area.width * 0.45), widest, area.width)
        let covers = line.map { $0.maxX > area.maxX - width } ?? false
        return CGRect(x: covers ? area.minX : area.maxX - width, y: y, width: width, height: height)
    }

    static func displayIndex(for anchor: CGRect, in displays: [CGRect]) -> Int? {
        displays.enumerated().compactMap { index, display -> (index: Int, area: CGFloat)? in
            let overlap = display.intersection(anchor)
            return overlap.isEmpty || overlap.isNull ? nil : (index, overlap.width * overlap.height)
        }.max { $0.area < $1.area }?.index
    }
}

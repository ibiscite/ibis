import CoreGraphics

func readingOrder(_ boxes: [CGRect]) -> [Int] {
    let rows = boxes.indices.sorted { a, b in
        let rowA = Int((boxes[a].midY * 180).rounded())
        let rowB = Int((boxes[b].midY * 180).rounded())
        if rowA != rowB { return rowA > rowB }
        return boxes[a].minX < boxes[b].minX
    }

    // Split only at a clear gutter with several lines on both sides.
    func columns(_ lines: ArraySlice<Int>) -> [Int] {
        guard lines.count >= 4 else { return Array(lines) }
        let across = lines.sorted { boxes[$0].minX < boxes[$1].minX }
        var edge: CGFloat = 0
        for (offset, index) in across.enumerated() {
            let box = boxes[index]
            if offset >= 2, across.count - offset >= 2, box.minX - edge > box.height {
                let left = lines.filter { boxes[$0].minX < box.minX }
                let right = lines.filter { boxes[$0].minX >= box.minX }
                if let first = left.first, let last = left.last, let start = right.first, let end = right.last,
                   boxes[first].midY > boxes[end].midY, boxes[start].midY > boxes[last].midY {
                    return Array(left) + Array(right)
                }
            }
            edge = max(edge, box.maxX)
        }
        return Array(lines)
    }

    // A line spanning the page starts a new region.
    var ordered: [Int] = []
    var start = 0
    for (position, index) in rows.enumerated() where boxes[index].width > 0.5 {
        ordered += columns(rows[start..<position])
        ordered.append(index)
        start = position + 1
    }
    return ordered + columns(rows[start...])
}

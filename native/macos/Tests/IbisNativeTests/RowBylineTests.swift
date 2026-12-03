import CoreText
import SwiftUI
import XCTest
@testable import IbisNative

final class RowBylineTests: XCTestCase {
    /// Laid out right to left, the separator sits on the right of the note, next to the byline
    /// before it, and between the match reasons; left to right, the mirror image.
    func testSeparatorsStayBetweenPartsInEitherDirection() throws {
        for direction in [LayoutDirection.leftToRight, .rightToLeft] {
            let note = RowByline.line(["p. 417"], after: " · ", direction)
            XCTAssertEqual(try visual(note).trimmingCharacters(in: .whitespaces),
                           direction == .leftToRight ? "· p. 417" : "p. 417 ·", "\(direction)")
            let reasons = RowByline.line(["title", "venue"], after: "  ", direction)
            XCTAssertEqual(try visual(reasons).trimmingCharacters(in: .whitespaces),
                           direction == .leftToRight ? "title · venue" : "venue · title", "\(direction)")
        }
    }

    /// The characters of `text` from left to right as Core Text lays them out, without the
    /// invisible direction marks and isolates.
    private func visual(_ text: String) throws -> String {
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text))
        let utf16 = Array(text.utf16)
        var placed: [(x: CGFloat, unit: UInt16)] = []
        for run in CTLineGetGlyphRuns(line) as? [CTRun] ?? [] {
            let count = CTRunGetGlyphCount(run)
            var positions = [CGPoint](repeating: .zero, count: count)
            var indices = [CFIndex](repeating: 0, count: count)
            CTRunGetPositions(run, CFRange(location: 0, length: count), &positions)
            CTRunGetStringIndices(run, CFRange(location: 0, length: count), &indices)
            for (position, index) in zip(positions, indices) { placed.append((position.x, utf16[index])) }
        }
        let invisible: Set<UInt16> = [0x200E, 0x200F, 0x2068, 0x2069]
        let units = placed.sorted { $0.x < $1.x }.map(\.unit).filter { !invisible.contains($0) }
        return try XCTUnwrap(String(utf16CodeUnits: units, count: units.count))
    }
}

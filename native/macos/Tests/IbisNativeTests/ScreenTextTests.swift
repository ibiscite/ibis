import AppKit
import XCTest
@testable import IbisNative

final class ScreenTextTests: XCTestCase {
    @MainActor
    func testRecognizesAnInventedTitle() throws {
        let title = "Lantern Gardens of the Northern Marsh"
        let image = NSImage(size: NSSize(width: 1200, height: 160), flipped: false) { bounds in
            NSColor.white.setFill()
            NSBezierPath(rect: bounds).fill()
            (title as NSString).draw(at: NSPoint(x: 36, y: 48), withAttributes: [
                .font: NSFont.systemFont(ofSize: 48),
                .foregroundColor: NSColor.black,
            ])
            return true
        }
        let pixels = try XCTUnwrap(image.cgImage(forProposedRect: nil, context: nil, hints: nil))
        let lines: [String]
        do {
            lines = try ScreenText.recognize(pixels)
        } catch where "\(error)".contains("unknownError") {
            // Hosted Mac runners are virtual machines without the hardware Vision
            // recognition needs; a real Mac must still read the title.
            throw XCTSkip("Vision text recognition is unavailable on this machine")
        }
        XCTAssertEqual(lines, [title])
    }
}

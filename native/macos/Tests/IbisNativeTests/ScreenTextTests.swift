import AppKit
import XCTest
@testable import IbisNative

final class ScreenTextTests: XCTestCase {
    @MainActor
    private func recognizedScreenshot(_ title: String) throws -> CGImage {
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
        return pixels
    }

    @MainActor
    func testPrintedPageSelectionStaysSeparateFromTheTranscription() {
        XCTAssertEqual(PagePhoto.words("12\nThe lanterns were blue."), "12")
        XCTAssertEqual(PagePhoto.words("12\nThe lanterns were blue.\n13"), "")
        XCTAssertEqual(PagePhoto.words("blue", page: ""), "")
        XCTAssertEqual(PagePhoto.words("", page: "13"), "")
        let prefix = PickerWords.text(.photoPrefix)
        XCTAssertEqual(PagePhoto.words("blüe", page: "13"), "“blüe” (\(prefix) 13)")
    }

    @MainActor
    func testMenuScreenSearchReplacesCommandsWithReferences() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let title = "Invented lanterns of North Quay"
        let image = try recognizedScreenshot(title)
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.pressButton("cmd-Actions")
        try await eventually { store.scene?.panel != nil }
        let words = try await ScreenText.read(image)
        XCTAssertTrue(words.joined(separator: " ").contains(title))
        store.pressButton("escape")
        try await eventually { store.scene?.panel == nil }
        store.type(words.joined(separator: " "))
        try await eventually { store.settled && store.references.first?.title == title }
    }
}

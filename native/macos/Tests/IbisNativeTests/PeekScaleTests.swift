import AppKit
import XCTest
@testable import IbisNative

final class PeekScaleTests: XCTestCase {
    /// Search keeps the keyboard while the paper shows. One key opens it, and Tab reaches its buttons.
    @MainActor
    func testThePaperAnswersTheKeyboardAndLeavesTheButtonsFreeAtEverySize() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("north")
        try await eventually { store.settled && store.scene?.main != nil }
        let item = try XCTUnwrap(store.citation.first?.item)
        for (command, size) in [("cmd-SmallerText", TextSize.smaller), ("cmd-ResetTextSize", .default), ("cmd-LargerText", .larger)] {
            store.pressButton(command)
            try await eventually { store.scene?.textSize == size }
            XCTAssertEqual(store.textSize, size)
            store.pressButton("cmd-Peek")
            try await eventually { store.scene?.peek != nil }
            let peek = try XCTUnwrap(store.scene?.peek)
            XCTAssertNil(store.scene?.panel)
            XCTAssertEqual(peek.item, item)
            XCTAssertFalse(peek.paper.heading.isEmpty)
            XCTAssertTrue(store.scene?.buttons.contains { $0.id == peek.close && $0.off == nil } == true)
            try send("\u{1b}", key: 53, to: panel)
            try await eventually { store.scene?.peek == nil && store.scene?.main != nil }
            XCTAssertEqual(panel.field.stringValue, "north")
            XCTAssertEqual(store.citation.first?.item, item)
        }
    }
}

import AppKit
import XCTest
@testable import IbisNative

@MainActor
final class SystemChoicesTests: XCTestCase {
    func testASavePanelKeepsAFileTypeOnlyWhenTheSystemKnowsIt() {
        let panel = NSSavePanel()
        // An ending no Mac declares would be added a second time.
        panel.offer("CITATION.ibisundeclared", ext: "ibisundeclared")
        XCTAssertEqual(panel.nameFieldStringValue, "CITATION.ibisundeclared")
        XCTAssertEqual(panel.allowedContentTypes, [])
        panel.offer("main.json", ext: "json")
        XCTAssertEqual(panel.allowedContentTypes, [.json])
    }

    func testAppearanceNamesTheSystemsOwn() {
        XCTAssertNil(Appearance.system.native)
        XCTAssertEqual(Appearance.dark.native?.name, .darkAqua)
        XCTAssertEqual(Appearance.light.native?.name, .aqua)
    }
}

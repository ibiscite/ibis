import Carbon
import XCTest
@testable import IbisNative

final class OpeningShortcutTests: XCTestCase {
    @MainActor
    func testDefaultRegistersTheOriginalChordAndKeepsOptionDistinct() throws {
        let original = try OpeningShortcut.parse("Command+Shift+Y")
        let custom = try OpeningShortcut.parse("Command+Option+Shift+Y")
        XCTAssertEqual(OpeningShortcut.repoDefault, original)
        XCTAssertEqual(OpeningShortcut.repoDefault.carbonModifiers, UInt32(cmdKey | shiftKey))
        XCTAssertNotEqual(custom, .repoDefault)
        XCTAssertEqual(custom.savedValue, "Alt+Shift+Command+Y")
    }
}

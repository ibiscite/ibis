import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class StatusItemMenuTests: XCTestCase {

    @MainActor
    func testLateStartupSettingsPreserveConfirmedSourceAndPaste() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.paste, .boolean(false))
        let startup = try await engine.readSettings()
        XCTAssertTrue(startup.libraries.isEmpty)
        XCTAssertFalse(startup.preferences.paste)

        _ = try await engine.setPreference(.paste, .boolean(true))
        let chosen = try await engine.chooseLibrary(fixture.library)
        let opened = try await engine.open(fixture.opening)

        var fromChoice = StatusItemMenu.State()
        fromChoice.choseLibrary(chosen)
        fromChoice.seed(from: startup)
        XCTAssertEqual(fromChoice.library(selection: nil).summary, try XCTUnwrap(chosen.libraries.first).name)
        XCTAssertTrue(fromChoice.pasteEnabled)

        var fromPicker = StatusItemMenu.State()
        fromPicker.opened(opened)
        fromPicker.seed(from: startup)
        XCTAssertEqual(fromPicker.library(selection: nil).summary, try XCTUnwrap(opened.libraries.first).name)
        XCTAssertTrue(fromPicker.pasteEnabled)

        var fromSettings = StatusItemMenu.State()
        fromSettings.appliedSettings(chosen)
        fromSettings.seed(from: startup)
        XCTAssertEqual(fromSettings.library(selection: nil).summary, PickerWords.text(.noLibrarySelected))
        XCTAssertTrue(fromSettings.pasteEnabled)
    }
}

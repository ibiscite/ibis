import AppKit
import XCTest
@testable import IbisNative

final class PermissionAlertTests: XCTestCase {
    @MainActor
    func testTheAlertSaysWhyAndOpensSettingsByDefault() {
        let alert = PermissionHelper.alert()

        XCTAssertEqual(alert.buttons.map(\.title), [PickerWords.text(.openSystemSettings), PickerWords.text(.cancel)])
        XCTAssertEqual(alert.buttons.first?.keyEquivalent, "\r")
        let recovery = PickerWords.text(.accessReadd, PermissionHelper.appName)
        XCTAssertTrue(recovery.contains("−"))
        XCTAssertEqual(alert.informativeText, PickerWords.text(.accessWhy, PermissionHelper.appName) + " " + recovery)
    }

    /// macOS's own prompt comes once, across launches, and never after the
    /// person answered an earlier ask: later pastes only copy.
    @MainActor
    func testAPasteAsksMacOSOnceAndNeverAfterManualRecovery() {
        var requests = 0
        func launch(_ defaults: MemoryPreferences) -> PermissionHelper {
            PermissionHelper(defaults: defaults, granted: { false }, requestAccess: { requests += 1 })
        }

        let pasted = MemoryPreferences()
        launch(pasted).showAtPaste()
        XCTAssertEqual(requests, 1, "the first paste without access asks")
        let helper = launch(pasted)
        helper.showAtPaste()
        XCTAssertEqual(requests, 1, "the next launch's paste copies without asking again")
        XCTAssertTrue(helper.asked)

        // Settings or the menu bar asked already, access allowed or not.
        let welcomed = MemoryPreferences()
        launch(welcomed).recordAsked()
        launch(welcomed).showAtPaste()
        XCTAssertEqual(requests, 1, "a paste after Settings copies without asking")

        // Settings before any paste: the list has no Ibis until macOS asked.
        let fresh = MemoryPreferences()
        launch(fresh).show()
        XCTAssertEqual(requests, 2)
        XCTAssertTrue(launch(fresh).asked)

        let granted = PermissionHelper(defaults: MemoryPreferences(), granted: { true }, requestAccess: { requests += 1 })
        granted.showAtPaste()
        XCTAssertEqual(requests, 2, "nothing to ask once access is allowed")
        XCTAssertFalse(granted.asked)
    }
}

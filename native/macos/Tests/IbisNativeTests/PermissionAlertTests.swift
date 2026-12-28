import AppKit
import XCTest
@testable import IbisNative

final class PermissionAlertTests: XCTestCase {
    @MainActor
    func testGuideUsesTheRightInstructionsForEachSystem() {
        let app = PermissionHelper.appName
        let recovery = PickerWords.text(.accessReadd, app)
        XCTAssertTrue(recovery.contains("−"))
        XCTAssertEqual(PermissionHelper.instructions(protectionOverride: false),
                       PickerWords.text(.accessWhy, app) + "\n\n" + recovery)
        let current = PermissionHelper.instructions(protectionOverride: true)
        XCTAssertEqual(current, PickerWords.text(.accessOverride, app))
        XCTAssertFalse(current.contains("−"))
    }

    @MainActor
    func testGuideStaysBesideSettingsUntilFullAccessWithoutTakingFocus() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        var full = false, limited = false, opened = 0
        let helper = PermissionHelper(defaults: MemoryPreferences(), granted: { full },
                                      requestAccess: { XCTFail("Already asked") },
                                      anyAccess: { limited }, openSettings: { opened += 1 })
        helper.recordAsked()
        helper.show(ifEnabled: false)
        XCTAssertFalse(helper.isShowing)
        let previousKey = NSApp.keyWindow
        helper.show()
        let panel = try XCTUnwrap(helper.guide)
        defer { panel.close() }
        XCTAssertTrue(panel.isVisible)
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        XCTAssertFalse(panel.hidesOnDeactivate)
        XCTAssertTrue(NSApp.keyWindow === previousKey)
        XCTAssertEqual(panel.access.stringValue, PickerWords.text(.pickerNativeSettingsPasteAccessNeeded))
        XCTAssertEqual(opened, 0)
        XCTAssertEqual(panel.open.title, PickerWords.text(.openSystemSettings))
        XCTAssertTrue(panel.defaultButtonCell === panel.open.cell)
        XCTAssertTrue(panel.frame.width > 0 && panel.frame.height > 0)
        panel.open.performClick(nil)
        XCTAssertEqual(opened, 1)
        helper.show()
        XCTAssertTrue(helper.guide === panel)
        limited = true
        try await eventually { panel.access.stringValue == PickerWords.text(.pickerNativeSettingsPasteLimited) }
        XCTAssertTrue(panel.isVisible && helper.isShowing)
        XCTAssertTrue(NSApp.keyWindow === previousKey)
        full = true
        try await eventually { !helper.isShowing }
        XCTAssertFalse(panel.isVisible)
        helper.show()
        XCTAssertFalse(helper.isShowing)
    }

    @MainActor
    func testGuideStopsPollingButStillChecksOnReturnAndCanBeDismissed() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        var full = false, checks = 0
        func granted() -> Bool {
            checks += 1
            return full
        }
        let helper = PermissionHelper(defaults: MemoryPreferences(), granted: granted,
                                      requestAccess: { XCTFail("Already asked") }, anyAccess: { false },
                                      openSettings: { XCTFail("Never clicked") }, pollCount: 1)
        helper.recordAsked()
        helper.show()
        let panel = try XCTUnwrap(helper.guide)
        defer { panel.close() }
        try await eventually { helper.watch == nil }
        XCTAssertTrue(panel.isVisible && helper.isShowing)
        full = true
        let center = NSWorkspace.shared.notificationCenter
        center.post(name: NSWorkspace.didActivateApplicationNotification, object: nil)
        XCTAssertFalse(helper.isShowing)
        full = false
        helper.show()
        let reopened = try XCTUnwrap(helper.guide)
        let watch = try XCTUnwrap(helper.watch)
        reopened.done.performClick(nil)
        XCTAssertFalse(helper.isShowing)
        XCTAssertTrue(watch.isCancelled)
        let before = checks
        center.post(name: NSWorkspace.didActivateApplicationNotification, object: nil)
        await watch.value
        helper.requestOnce()
        XCTAssertEqual(checks, before)
    }

    @MainActor
    func testReviewUsesThePanelWithoutReadingOrRequestingAccess() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        func unexpectedCheck() -> Bool {
            XCTFail("Review must use invented state")
            return false
        }
        let helper = PermissionHelper(defaults: MemoryPreferences(), granted: unexpectedCheck,
                                      requestAccess: { XCTFail("Review cannot ask") }, anyAccess: unexpectedCheck,
                                      openSettings: { XCTFail("Review cannot open Settings") })
        let window = helper.showForReview()
        defer { window.close() }
        let panel = try XCTUnwrap(window as? PermissionGuide)
        XCTAssertTrue(panel.isVisible)
        XCTAssertGreaterThan(panel.windowNumber, 0)
        XCTAssertNil(helper.watch)
        XCTAssertFalse(helper.asked)
        panel.performClose(nil)
        XCTAssertFalse(helper.isShowing)
    }

    @MainActor
    func testWelcomeHonoursCopyOnlyAndRemembersTheSystemRequest() {
        let defaults = MemoryPreferences()
        var requests = 0
        func launch() -> PermissionHelper {
            PermissionHelper(defaults: defaults, granted: { false }, requestAccess: { requests += 1 })
        }
        launch().requestOnce(ifEnabled: false)
        XCTAssertEqual(requests, 0)
        XCTAssertFalse(launch().asked)
        launch().requestOnce(ifEnabled: true)
        XCTAssertEqual(requests, 1)
        launch().requestOnce()
        XCTAssertEqual(requests, 1)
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
        launch(pasted).requestOnce()
        XCTAssertEqual(requests, 1, "the first paste without access asks")
        let helper = launch(pasted)
        helper.requestOnce()
        XCTAssertEqual(requests, 1, "the next launch's paste copies without asking again")
        XCTAssertTrue(helper.asked)

        // Settings or the menu bar asked already, access allowed or not.
        let welcomed = MemoryPreferences()
        launch(welcomed).recordAsked()
        launch(welcomed).requestOnce()
        XCTAssertEqual(requests, 1, "a paste after Settings copies without asking")

        // Settings before any paste: the list has no Ibis until macOS asked.
        let fresh = MemoryPreferences()
        launch(fresh).show()
        XCTAssertEqual(requests, 2)
        XCTAssertTrue(launch(fresh).asked)

        let granted = PermissionHelper(defaults: MemoryPreferences(), granted: { true }, requestAccess: { requests += 1 })
        granted.requestOnce()
        XCTAssertEqual(requests, 2, "nothing to ask once access is allowed")
        XCTAssertFalse(granted.asked)
    }
}

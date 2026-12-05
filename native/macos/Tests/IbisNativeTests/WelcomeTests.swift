import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class WelcomeTests: XCTestCase {
    @MainActor
    func testStepsFollowTheEngineAndKeepTheirOrder() {
        let progress = WelcomeProgress(capabilities: SettingsCapabilities(updates: false))
        XCTAssertEqual(progress.steps.map(\.id), [.library, .paste, .shortcut, .try])
        XCTAssertEqual(progress.steps.map { $0.rows.map(\.id) }, [[.library], [.paste, .pasteAccess], [.shortcut], [.openPicker]])
        XCTAssertEqual(progress.step.id, .library)
        progress.move(-1)
        XCTAssertEqual(progress.index, 0, "Back stops at the first step")
        progress.move(9)
        XCTAssertTrue(progress.isLast, "Continue stops at the last step")
        XCTAssertEqual(SettingsDeclaration.text(SettingsDeclaration.onboarding.title), "Welcome to Ibis")
    }

    /// First run is the engine's fact that no library is saved, so a chosen library ends it.
    @MainActor
    func testTheWelcomeLoadsTheEngineSettingsAndEndsWithALibrary() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let fresh = try await engine.readSettings()
        XCTAssertTrue(WelcomeWindow.isFirstRun(fresh))

        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var applied = 0
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    chooseLibrary: { _, _ in }, reloadLibrary: {}, openPicker: {}) { _ in applied += 1 }
        welcome.progress.index = 2
        welcome.showWindow(nil)
        defer { welcome.close() }
        XCTAssertEqual(welcome.progress.index, 0, "The welcome opens at its first step")
        try await eventually { welcome.loadForReview() }
        XCTAssertGreaterThanOrEqual(applied, 1, "The welcome applies what the engine read")

        let saved = try await engine.chooseLibrary(fixture.library)
        welcome.didSave(saved)
        XCTAssertFalse(WelcomeWindow.isFirstRun(saved))

        let window = try XCTUnwrap(welcome.window)
        welcome.cancelOperation(nil)
        XCTAssertFalse(window.isVisible, "Escape closes the welcome")
    }
}

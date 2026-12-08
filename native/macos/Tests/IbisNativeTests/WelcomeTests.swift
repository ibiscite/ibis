import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class WelcomeTests: XCTestCase {
    func testOptionalSetupKeepsEveryAction() {
        let actions = SettingsDeclaration.onboarding.optional.map(\.action)
        XCTAssertEqual(actions, [.allowPaste, .setUpLogin, .setUpWord, .openIntegrations, .tryPractice, .showShortcutCard])
    }

    @MainActor
    func testWelcomePracticeCompletesInsideIbis() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Welcome practice cannot write to the clipboard")
            return 0
        })
        defer { store.dismiss() }
        store.presentPractice()
        try await eventually { store.settled && store.practicing }
        store.type("shannon")
        try await eventually { store.settled && store.practiceResult?.preview != nil }
        store.deliver()
        try await eventually { store.practiceResult?.completed?.contains("[Sample]") == true }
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
                                    chooseLibrary: { _, _ in }, openPicker: {}, tryPractice: {}, tour: {}) { _ in applied += 1 }
        welcome.showWindow(nil)
        defer { welcome.close() }
        try await eventually { welcome.loadForReview() }
        XCTAssertGreaterThanOrEqual(applied, 1, "The welcome applies what the engine read")

        let saved = try await engine.chooseLibrary(fixture.library)
        welcome.didSave(saved)
        XCTAssertFalse(WelcomeWindow.isFirstRun(saved))

        let window = try XCTUnwrap(welcome.window)
        welcome.cancelOperation(nil)
        XCTAssertFalse(window.isVisible, "Escape closes the welcome")
    }

    /// Continuing past the paste step answers it, allowed or not: a later paste
    /// copies without asking macOS again. Going back answers nothing.
    @MainActor
    func testContinuingPastThePasteStepKeepsLaterPastesFromAsking() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        var requests = 0
        let permissions = PermissionHelper(defaults: TestDefaults(), granted: { false }, listed: { false }, requestAccess: { requests += 1 })
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    chooseLibrary: { _, _ in }, openPicker: {}, tryPractice: {}, tour: {},
                                    permissions: permissions) { _ in }
        defer { welcome.close() }

        welcome.showStepForReview(.paste)
        welcome.showStepForReview(.shortcut)
        XCTAssertFalse(permissions.asked, "going back is not an answer")
        welcome.showStepForReview(.paste)
        welcome.showStepForReview(.office)
        XCTAssertTrue(permissions.asked)
        permissions.showAtPaste()
        XCTAssertEqual(requests, 0, "a paste after Welcome copies and says so")
    }

    /// The shortcut step records in the Welcome window as Settings does.
    @MainActor
    func testTheShortcutStepRecordsEveryKey() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    chooseLibrary: { _, _ in }, openPicker: {}, tryPractice: {}, tour: {}) { _ in }
        let window = try XCTUnwrap(welcome.window)

        shortcuts.beginRecording()
        let quit = try keyEvent("q", key: UInt16(kVK_ANSI_Q), flags: NSEvent.ModifierFlags.command, to: window)
        XCTAssertTrue(window.performKeyEquivalent(with: quit), "⌘Q goes to the recorder, not the app")
        XCTAssertEqual(shortcuts.issue, .shortcutReserved)

        shortcuts.beginRecording()
        let f19 = try XCTUnwrap(UnicodeScalar(NSF19FunctionKey))
        try send(String(f19), key: UInt16(kVK_F19), flags: [.control, .option, .shift, .command], to: window)
        try await eventually { !shortcuts.saving }
        let saved = try await engine.readSettings()
        XCTAssertEqual(saved.shortcut, "Control+Alt+Shift+Command+F19")
    }
}

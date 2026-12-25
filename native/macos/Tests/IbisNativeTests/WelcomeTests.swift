import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class WelcomeTests: XCTestCase {
    @MainActor
    func testWelcomePracticeCompletesInsideIbis() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Welcome practice cannot write to the clipboard")
            return 0
        })
        defer { store.dismiss() }
        let setup = WelcomeSetup()
        store.practiceProgress = { setup.record($0) }
        var landed: String?
        store.practiceCompleted = { landed = $0 }
        store.presentPractice()
        try await eventually { store.settled && store.practicing }
        XCTAssertEqual(setup.progress, [.opened])
        store.type("")
        XCTAssertFalse(setup.progress.contains(.typed))
        store.type("shannon")
        XCTAssertEqual(setup.progress, [.opened, .typed])
        try await eventually { store.settled && store.practiceResult?.preview != nil }
        store.deliver()
        try await eventually { store.practiceResult?.completed?.contains("Shannon") == true }
        XCTAssertEqual(landed, store.practiceResult?.completed)
        XCTAssertEqual(setup.progress, [.opened, .typed, .submitted])
    }

    @MainActor
    func testWelcomeRetryAndFinishClearOnlyPractice() {
        let welcome = SettingsDeclaration.onboarding
        XCTAssertEqual(welcome.pages.map(\.id), [.library, .practice])
        XCTAssertEqual(welcome.editorsPage, .editors)
        XCTAssertEqual(welcome.instructions.map(\.event), [.opened, .typed, .submitted])
        let setup = WelcomeSetup()
        setup.step = .practice
        setup.record(.opened)
        setup.record(.submitted)
        setup.landed = "(Shannon, 1948)"
        XCTAssertFalse(setup.progress.contains(.typed))
        setup.record(.opened)
        XCTAssertNil(setup.landed)
        XCTAssertEqual(setup.progress, [.opened])
        XCTAssertEqual(setup.step, .practice)
        setup.reset()
        XCTAssertEqual(setup.step, .library)
        XCTAssertTrue(setup.progress.isEmpty)
    }

    @MainActor
    func testWelcomeLoadsEngineSettingsAndClosesWithEscape() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let fresh = try await engine.readSettings()
        XCTAssertTrue(fresh.firstRun)
        XCTAssertTrue(fresh.preferences.recentCitations)
        XCTAssertTrue(fresh.preferences.learnSearch)

        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var applied = 0
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    useSource: { _, _ in }, tryPractice: {}) { _ in applied += 1 }
        welcome.showWindow(nil)
        defer { welcome.close() }
        try await eventually { welcome.loadForReview() }
        XCTAssertGreaterThanOrEqual(applied, 1, "The welcome applies what the engine read")

        let saved = try await engine.chooseLibrary(fixture.library)
        welcome.didSave(saved)
        XCTAssertFalse(saved.firstRun)

        let window = try XCTUnwrap(welcome.window)
        welcome.showStepForReview(.practice)
        XCTAssertTrue(welcome.practiceLanded("(Shannon, 1948)"))
        welcome.cancelOperation(nil)
        XCTAssertFalse(window.isVisible, "Escape closes the welcome")
        welcome.showWindow(nil)
        XCTAssertEqual(welcome.setup.step, .practice)
        XCTAssertEqual(welcome.setup.landed, "(Shannon, 1948)")
    }

    /// The practice page records the shortcut in the Welcome window as Settings does.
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
                                    useSource: { _, _ in }, tryPractice: {}) { _ in }
        let window = try XCTUnwrap(welcome.window)

        welcome.showStepForReview(.practice)
        welcome.recordShortcut()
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

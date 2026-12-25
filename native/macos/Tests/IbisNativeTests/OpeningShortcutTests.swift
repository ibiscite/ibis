import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class OpeningShortcutTests: XCTestCase {
    func testOpenerFollowsActivePickerBindings() throws {
        let keys = [PickerKeyChord(key: "c", modifiers: [.shift, .command]),
                    PickerKeyChord(key: "y", modifiers: [.alt, .command])]
        for input in ["Shift+Command+C", "Alt+Command+Y", "Shift+Command+P"] {
            let shortcut = try OpeningShortcut.parse(input)
            let code = shortcut.resolvedCode()
            XCTAssertEqual(shortcut.conflictsWithPicker(at: code, keys: keys), input != "Shift+Command+P")
            XCTAssertFalse(shortcut.conflictsWithPicker(at: code, keys: []))
        }
    }

    @MainActor
    func testDefaultRegistersTheOriginalChordAndKeepsOptionDistinct() throws {
        let original = try OpeningShortcut.parse("Command+Shift+Y")
        let custom = try OpeningShortcut.parse("Command+Option+Shift+Y")
        XCTAssertEqual(OpeningShortcut.repoDefault, original)
        XCTAssertEqual(OpeningShortcut.repoDefault.carbonModifiers, UInt32(cmdKey | shiftKey))
        XCTAssertNotEqual(custom, .repoDefault)
        XCTAssertEqual(custom.savedValue, "Alt+Shift+Command+Y")
    }

    @MainActor
    func testOccupiedDefaultKeepsTheConflictAndMenuActions() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let owner = HotKey {}
        // An already occupied default also provides the conflict this test needs.
        _ = owner.register(.repoDefault)
        defer { withExtendedLifetime(owner) {} }
        let fixture = try Fixture()
        let shortcuts = OpeningShortcuts(engine: fixture.client(), action: {}, updateMenu: { _ in })
        var selected: [StatusItemMenu.Action] = []
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: shortcuts.active, shortcutIssue: shortcuts.registrationIssue, secureInput: false,
                  library: nil, paste: nil, pasteGranted: false)
        }, perform: { selected.append($0) })
        let menu = presenter.menu

        var bindings: [String?] = [nil, "Command+Shift+Y"]
        // Physical Y shares the default chord only on layouts that resolve Y to that position.
        if OpeningShortcut.repoDefault.resolvedCode() == kVK_ANSI_Y {
            bindings.append("Command+Shift+KeyY")
        }
        for binding in bindings {
            shortcuts.restore(binding)
            presenter.menuWillOpen(menu)
            presenter.menuDidClose(menu)
            XCTAssertNil(shortcuts.active)
            XCTAssertEqual(shortcuts.issue, .shortcutInUse)
            XCTAssertEqual(shortcuts.registrationIssue, .shortcutInUse, binding ?? "unset")
            XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.shortcutInUse)))
            let open = try XCTUnwrap(menu.items.first { ($0.representedObject as? StatusItemMenu.Action) == .open })
            XCTAssertTrue(open.isEnabled)
            XCTAssertTrue(open.keyEquivalent.isEmpty)
            let repair = try XCTUnwrap(menu.items.first { ($0.representedObject as? StatusItemMenu.Action) == .shortcuts })
            menu.performActionForItem(at: menu.index(of: open))
            menu.performActionForItem(at: menu.index(of: repair))
            XCTAssertEqual(selected, [.open, .shortcuts])
            selected.removeAll()
        }
    }

    @MainActor
    func testStartupRestoresTheSavedCustomChordAndUseDefaultClearsIt() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        guard HotKey(action: {}).register(.repoDefault) else { throw XCTSkip("The default shortcut is already in use.") }
        let fixture = try Fixture()
        // Another app on this Mac may hold any one chord.
        let chords = try ["F17", "F13", "KeyJ", "KeyU"].map { try OpeningShortcut.parse("Control+Alt+Shift+Command+\($0)") }
        guard let custom = chords.first(where: { HotKey(action: {}).register($0) }) else {
            throw XCTSkip("Every candidate shortcut is already in use.")
        }
        let original = try fixture.identifyDaemon()
        let saved = try await fixture.client().setShortcut(custom.savedValue)
        XCTAssertEqual(saved.shortcut, custom.savedValue)
        fixture.stop(signal: SIGKILL)

        let shortcuts = OpeningShortcuts(engine: fixture.client(), action: {}, updateMenu: { _ in })
        var startup: SettingsResult?
        shortcuts.start { startup = $0 }
        try await eventually { startup != nil }
        let restarted = try fixture.identifyDaemon()
        XCTAssertNotEqual(restarted, original)
        XCTAssertEqual(startup?.shortcut, custom.savedValue)
        XCTAssertNil(shortcuts.active, "A new profile keeps the chord free until Welcome explains it.")
        shortcuts.enableRegistration()
        XCTAssertEqual(shortcuts.active, custom)
        XCTAssertTrue(shortcuts.hasCustomShortcut)

        shortcuts.useDefault()
        try await eventually { !shortcuts.saving }
        XCTAssertEqual(shortcuts.active, .repoDefault)
        XCTAssertFalse(shortcuts.hasCustomShortcut)
        XCTAssertNil(shortcuts.issue)
        let reset = try await fixture.client().readSettings()
        XCTAssertNil(reset.shortcut)
    }
}

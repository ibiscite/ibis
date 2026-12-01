import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class StatusItemMenuTests: XCTestCase {
    @MainActor
    func testRejectedShortcutRecordingLeavesTheStatusMenuHealthy() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let working = try OpeningShortcut.parse("Control+Alt+Shift+Command+F17")
        let saved = try await engine.applySettings(.patch(shortcut: ShortcutSetting(binding: working.savedValue)))
        shortcuts.restore(saved.shortcut)
        guard shortcuts.active == working else { throw XCTSkip("The fixture shortcut is already in use.") }

        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _, _ in }
        let window = try XCTUnwrap(settings.window)
        shortcuts.beginRecording()
        let reserved = try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: 0, context: nil,
            characters: "q", charactersIgnoringModifiers: "q", isARepeat: false, keyCode: UInt16(kVK_ANSI_Q)
        ))
        XCTAssertTrue(window.performKeyEquivalent(with: reserved))
        XCTAssertEqual(shortcuts.issue, .shortcutReserved)
        window.close()

        var selected: [StatusItemMenu.Action] = []
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: shortcuts.active, shortcutIssue: shortcuts.registrationIssue, secureInput: false,
                  library: .none, pasteEnabled: false, pasteGranted: false)
        }, perform: { selected.append($0) })
        let menu = presenter.menu
        func openMenu() {
            presenter.menuWillOpen(menu)
            presenter.menuDidClose(menu)
        }
        func offersShortcutRepair() -> Bool {
            menu.items.contains { ($0.representedObject as? StatusItemMenu.Action) == .shortcuts }
        }

        openMenu()
        XCTAssertFalse(offersShortcutRepair(), "Rejecting a proposal must not mark the registered shortcut as broken.")
        let key = working.menuKey
        let open = try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: working.modifiers, timestamp: 0, windowNumber: 0, context: nil,
            characters: key, charactersIgnoringModifiers: key, isARepeat: false, keyCode: UInt16(kVK_F17)
        ))
        XCTAssertTrue(menu.performKeyEquivalent(with: open))
        XCTAssertEqual(selected, [.open])

        let other = HotKey {}
        let conflicting = try OpeningShortcut.parse("Control+Alt+Shift+Command+F18")
        guard other.register(conflicting) else { throw XCTSkip("The fixture conflict shortcut is already in use.") }
        let blocked = try await engine.applySettings(.patch(shortcut: ShortcutSetting(binding: conflicting.savedValue)))
        shortcuts.restore(blocked.shortcut)
        openMenu()
        XCTAssertEqual(shortcuts.active, working)
        XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.shortcutInUse)))
        XCTAssertTrue(offersShortcutRepair())

        shortcuts.restore("Unreadable legacy shortcut")
        openMenu()
        XCTAssertEqual(shortcuts.active, working)
        XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.shortcutInvalid)))
        XCTAssertTrue(offersShortcutRepair())

        shortcuts.beginRecording()
        XCTAssertTrue(shortcuts.recordKey(open))
        try await eventually { !shortcuts.saving }
        openMenu()
        XCTAssertEqual(shortcuts.active, working)
        XCTAssertFalse(offersShortcutRepair())
    }

    @MainActor
    func testLateStartupSettingsPreserveConfirmedSourceAndPaste() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.applySettings(.patch(paste: false))
        let startup = try await engine.readSettings()
        XCTAssertNil(startup.library)
        XCTAssertFalse(startup.paste)

        _ = try await engine.applySettings(.patch(paste: true))
        let chosen = try await engine.chooseLibrary(fixture.library)
        let opened = try await engine.open(fixture.opening)

        var fromChoice = StatusItemMenu.State()
        fromChoice.choseLibrary(chosen)
        fromChoice.seed(from: startup)
        XCTAssertEqual(fromChoice.library(selection: nil).summary, try XCTUnwrap(chosen.library).name)
        XCTAssertTrue(fromChoice.pasteEnabled)

        var fromPicker = StatusItemMenu.State()
        fromPicker.opened(opened)
        fromPicker.seed(from: startup)
        XCTAssertEqual(fromPicker.library(selection: nil).summary, try XCTUnwrap(opened.library).name)
        XCTAssertTrue(fromPicker.pasteEnabled)

        var fromSettings = StatusItemMenu.State()
        fromSettings.appliedSettings(chosen)
        fromSettings.seed(from: startup)
        XCTAssertEqual(fromSettings.library(selection: nil).summary, PickerWords.text(.noLibrarySelected))
        XCTAssertTrue(fromSettings.pasteEnabled)
    }

    @MainActor
    func testAppKitMenuShowsConfirmedSourceAndRecoveryWithoutOpeningIt() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let empty = try await engine.readSettings()
        XCTAssertNil(empty.library)

        var state = StatusItemMenu.State()
        state.seed(from: empty)
        var activeSelection: LibrarySelection?
        var pasteGranted = false
        var readings = 0
        var actions: [StatusItemMenu.Action] = []
        let shortcut = OpeningShortcut.repoDefault
        var activeShortcut: OpeningShortcut? = shortcut
        let presenter = StatusItemMenu(snapshot: {
            readings += 1
            return .init(shortcut: activeShortcut, shortcutIssue: nil, secureInput: false,
                         library: state.library(selection: activeSelection), pasteEnabled: state.pasteEnabled,
                         pasteGranted: pasteGranted)
        }, perform: { actions.append($0) })
        let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        statusItem.isVisible = false
        defer { NSStatusBar.system.removeStatusItem(statusItem) }
        presenter.attach(to: statusItem)
        let menu = try XCTUnwrap(statusItem.menu)
        XCTAssertTrue(menu === presenter.menu)

        func openMenu() {
            let before = readings
            let previousActions = actions
            menu.delegate?.menuWillOpen?(menu)
            menu.delegate?.menuDidClose?(menu)
            XCTAssertEqual(readings, before + 1)
            XCTAssertEqual(actions, previousActions)
        }

        func command(_ action: StatusItemMenu.Action) -> NSMenuItem? {
            menu.items.first { ($0.representedObject as? StatusItemMenu.Action) == action }
        }

        openMenu()
        XCTAssertEqual(menu.items.first?.title, PickerWords.text(.open))
        XCTAssertEqual(menu.items.first?.keyEquivalent, shortcut.menuKey)
        XCTAssertEqual(menu.items.first?.keyEquivalentModifierMask, shortcut.modifiers)
        XCTAssertEqual(menu.items.last?.title, PickerWords.text(.quit))
        XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.noLibrarySelected)))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.noLibrarySelected))")
        XCTAssertNotNil(command(.recover(.choose)))
        XCTAssertNotNil(command(.allowPaste))
        let reset = try XCTUnwrap(command(.resetPosition))
        XCTAssertEqual(reset.title, PickerWords.text(.resetPosition))
        XCTAssertTrue(reset.isEnabled)
        menu.performActionForItem(at: menu.index(of: reset))
        XCTAssertEqual(actions.popLast(), .resetPosition)

        state.choseLibrary(try await engine.chooseLibrary(fixture.library))
        let store = PickerStore(engine: engine, file: fixture.library)
        defer { store.dismiss() }
        store.present(app: nil)
        try await eventually { store.settled && store.librarySelection != nil }
        let opened = try XCTUnwrap(store.catalog)
        let selection = try XCTUnwrap(store.librarySelection)
        state.opened(opened)
        activeSelection = selection
        pasteGranted = true
        openMenu()
        let sourceName = try XCTUnwrap(opened.library?.name)
        XCTAssertNotNil(menu.item(withTitle: sourceName))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(), "\(PickerWords.text(.app)), \(sourceName)")
        XCTAssertNil(command(.allowPaste))
        let open = try XCTUnwrap(command(.openLibrary(selection)))
        menu.performActionForItem(at: menu.index(of: open))
        XCTAssertEqual(actions, [.openLibrary(selection)])

        var zoteroReply = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(opened)) as? [String: Any])
        zoteroReply["library"] = ["condition": "ready", "kind": "zotero", "name": "Zotero"]
        let zotero = try JSONDecoder().decode(PickerOpenResult.self, from: JSONSerialization.data(withJSONObject: zoteroReply))
        state.opened(zotero)
        menu.performActionForItem(at: menu.index(of: open))
        XCTAssertEqual(actions, [.openLibrary(selection)], "A previously available Open Library must also be rechecked.")
        openMenu()
        XCTAssertNotNil(menu.item(withTitle: "Zotero"))
        XCTAssertNil(menu.item(withTitle: PickerWords.text(.openLibrary)))
        state.opened(opened)

        let nonexistent = fixture.root.appendingPathComponent("Declined.csljson")
        do {
            _ = try await engine.chooseLibrary(nonexistent)
            XCTFail("The engine accepted a missing replacement.")
        } catch {
            let retained = try await engine.readSettings()
            XCTAssertEqual(retained.library?.file, fixture.library.path)
            openMenu()
            XCTAssertNotNil(command(.openLibrary(selection)))
            XCTAssertNotNil(menu.item(withTitle: sourceName))
        }

        let moved = fixture.root.appendingPathComponent("Moved.csljson")
        try FileManager.default.moveItem(at: fixture.library, to: moved)
        let missing = try await engine.readSettings()
        XCTAssertTrue(try XCTUnwrap(missing.library).missing)
        state = StatusItemMenu.State()
        state.seed(from: missing)
        openMenu()
        XCTAssertNil(command(.openLibrary(selection)))
        XCTAssertNil(command(.recover(.choose)))
        let recovery = StatusItemMenu.Recovery.locate(name: fixture.library.lastPathComponent, file: fixture.library)
        let find = try XCTUnwrap(command(.recover(recovery)))
        menu.performActionForItem(at: menu.index(of: find))
        XCTAssertEqual(actions.last, .recover(recovery))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.libraryMissing, fixture.library.lastPathComponent))")

        let replacement = try await engine.chooseLibrary(moved)
        state.choseLibrary(replacement)
        let actionsBeforeStaleFind = actions
        menu.performActionForItem(at: menu.index(of: find))
        XCTAssertEqual(actions, actionsBeforeStaleFind, "Locate cannot act on the library that was replaced.")
        openMenu()
        XCTAssertNotNil(menu.item(withTitle: moved.lastPathComponent))
        XCTAssertNil(command(.recover(recovery)))

        let invalid = fixture.root.appendingPathComponent("Invalid.csljson")
        try Data("not CSL JSON".utf8).write(to: invalid)
        let refused = try await fixture.client().open(PickerOpenRequest(
            app: nil, file: invalid.path, identity: nil, language: PickerWords.language,
            reload: nil, resume: nil, site: nil
        ))
        XCTAssertEqual(refused.library?.condition, .unreadable)
        state.opened(refused)
        openMenu()
        let problem = try XCTUnwrap(refused.status.first { $0.kind == .library })
        XCTAssertNotNil(menu.item(withTitle: problem.text))
        let recoveries = menu.items.compactMap { item -> StatusItemMenu.Recovery? in
            guard case let .recover(recovery)? = item.representedObject as? StatusItemMenu.Action else { return nil }
            return recovery
        }
        XCTAssertEqual(recoveries.count, 1)
        XCTAssertNil(command(.openLibrary(selection)))

        activeShortcut = nil
        state.appliedSettings(try await engine.applySettings(.patch(paste: false)))
        pasteGranted = false
        openMenu()
        XCTAssertEqual(menu.items.first?.keyEquivalent, "")
        XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.missingShortcut)))
        XCTAssertNotNil(command(.shortcuts))
        XCTAssertNil(command(.allowPaste))

        let settingsKey = try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: 0, context: nil,
            characters: ",", charactersIgnoringModifiers: ",", isARepeat: false, keyCode: 43
        ))
        XCTAssertTrue(menu.performKeyEquivalent(with: settingsKey))
        XCTAssertEqual(actions.last, .settings)
    }
}

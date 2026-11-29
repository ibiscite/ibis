import AppKit
import XCTest
@testable import IbisNative

final class StatusItemMenuTests: XCTestCase {
    @MainActor
    func testAppKitMenuShowsConfirmedSourceAndRecoveryWithoutOpeningIt() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let empty = try await engine.settings(.readOnly)
        XCTAssertNil(empty.library)

        var library = StatusItemMenu.Library(saved: empty.library)
        var pasteGranted = false
        var pasteEnabled = true
        var readings = 0
        var actions: [StatusItemMenu.Action] = []
        let shortcut = OpeningShortcut.repoDefault
        var activeShortcut: OpeningShortcut? = shortcut
        let presenter = StatusItemMenu(snapshot: {
            readings += 1
            return .init(shortcut: activeShortcut, shortcutIssue: nil, secureInput: false, library: library,
                         pasteEnabled: pasteEnabled, pasteGranted: pasteGranted)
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
        XCTAssertEqual(statusItem.button?.accessibilityLabel(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.noLibrarySelected))")
        XCTAssertNotNil(command(.recover(.choose)))
        XCTAssertNotNil(command(.allowPaste))

        _ = try await engine.chooseLibrary(fixture.library)
        let store = PickerStore(engine: engine, file: fixture.library)
        defer { store.dismiss() }
        store.present(app: nil)
        try await eventually { store.settled && store.librarySelection != nil }
        let opened = try XCTUnwrap(store.catalog)
        let selection = try XCTUnwrap(store.librarySelection)
        library = .init(opened: opened, selection: selection)
        pasteGranted = true
        openMenu()
        let sourceName = try XCTUnwrap(opened.library?.name)
        XCTAssertNotNil(menu.item(withTitle: sourceName))
        XCTAssertEqual(statusItem.button?.accessibilityLabel(), "\(PickerWords.text(.app)), \(sourceName)")
        XCTAssertNil(command(.allowPaste))
        let open = try XCTUnwrap(command(.openLibrary(selection)))
        menu.performActionForItem(at: menu.index(of: open))
        XCTAssertEqual(actions, [.openLibrary(selection)])

        let nonexistent = fixture.root.appendingPathComponent("Declined.csljson")
        do {
            _ = try await engine.chooseLibrary(nonexistent)
            XCTFail("The engine accepted a missing replacement.")
        } catch {
            let retained = try await engine.settings(.readOnly)
            XCTAssertEqual(retained.library?.file, fixture.library.path)
            openMenu()
            XCTAssertNotNil(command(.openLibrary(selection)))
            XCTAssertNotNil(menu.item(withTitle: sourceName))
        }

        try FileManager.default.moveItem(at: fixture.library, to: fixture.root.appendingPathComponent("Moved.csljson"))
        let missing = try await engine.settings(.readOnly)
        XCTAssertTrue(try XCTUnwrap(missing.library).missing)
        library = .init(saved: missing.library)
        openMenu()
        XCTAssertNil(command(.openLibrary(selection)))
        XCTAssertNil(command(.recover(.choose)))
        let recovery = StatusItemMenu.Recovery.locate(name: fixture.library.lastPathComponent, file: fixture.library)
        let find = try XCTUnwrap(command(.recover(recovery)))
        menu.performActionForItem(at: menu.index(of: find))
        XCTAssertEqual(actions.last, .recover(recovery))
        XCTAssertEqual(statusItem.button?.accessibilityLabel(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.libraryMissing, fixture.library.lastPathComponent))")

        let invalid = fixture.root.appendingPathComponent("Invalid.csljson")
        try Data("not CSL JSON".utf8).write(to: invalid)
        let refused = try await fixture.client().open(PickerOpenRequest(
            app: nil, file: invalid.path, identity: nil, language: PickerWords.language,
            reload: nil, resume: nil, site: nil
        ))
        XCTAssertEqual(refused.library?.condition, .unreadable)
        library = .init(opened: refused, selection: selection)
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
        pasteEnabled = false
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

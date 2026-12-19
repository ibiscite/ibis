import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class StatusItemMenuTests: XCTestCase {
    @MainActor
    func testLocalizedTrayMenuKeepsNonemptyGroups() throws {
        _ = NSApplication.shared
        let cases: [(Language, String, String, String)] = [
            (.enUS, "Cite…", "Help", "Report a Problem…"),
            (.ar, "استشهد…", "مساعدة", "أبلغ عن مشكلة…"),
            (.zhHans, "引用…", "帮助", "报告问题…"),
            (.es, "Citar…", "Ayuda", "Informar de un problema…"),
            (.ja, "引用…", "ヘルプ", "問題を報告…"),
        ]
        let shortcut = try OpeningShortcut.parse("Control+Alt+Shift+Command+F17")
        let id = String(repeating: "a", count: 64)
        let recent = PickerRecentCitation(bibliography: "Vale, Ada. Invented work.", id: id,
                                         label: "Invented citation", text: "(Vale, 2026)")
        for (language, cite, help, report) in cases {
            for populated in [false, true] {
                let presenter = StatusItemMenu(language: language, snapshot: {
                    .init(shortcut: shortcut, shortcutIssue: nil, secureInput: false,
                          library: populated ? .source(name: "Invented Library", selection: nil) : .unconfirmed,
                          pasteEnabled: true, pasteGranted: true, aiConnected: populated,
                          recent: populated ? [recent] : [])
                }, perform: { _ in })
                if populated {
                    presenter.projectAppend = .init(project: "Invented project", title: "Undo invented addition", token: id)
                }
                let menu = presenter.menu
                presenter.menuWillOpen(menu)
                let context = "\(language.rawValue), populated=\(populated)"
                typealias Action = StatusItemMenu.Action
                let groups = menu.items.split(omittingEmptySubsequences: false, whereSeparator: \.isSeparatorItem)
                    .map { group in group.map { $0.representedObject as? Action } }
                var expected: [[Action?]] = [[.open, .searchFromScreen, .openHome, .addReference]]
                if populated {
                    expected += [
                        [nil, .copyRecent(id, bibliography: false), .copyRecent(id, bibliography: true)],
                        [nil],
                        [.undoProjectAppend(try XCTUnwrap(presenter.projectAppend))],
                    ]
                }
                expected += [populated ? [.pausePaste(true), .pauseAi(true)] : [.pausePaste(true)],
                             [.settings], [nil], [.quit]]
                XCTAssertEqual(groups, expected, context)
                XCTAssertEqual(menu.items.first?.title, cite, context)
                if populated {
                    XCTAssertNotNil(menu.item(withTitle: "Invented citation"), context)
                }

                let helpItem = try XCTUnwrap(menu.item(withTitle: help), context)
                let submenu = try XCTUnwrap(helpItem.submenu, context)
                let reportIndex = try XCTUnwrap(submenu.items.firstIndex {
                    guard case let .help(item)? = $0.representedObject as? Action else { return false }
                    return item.command == .reportProblem
                }, context)
                XCTAssertEqual(submenu.items[reportIndex].title, report, context)
                XCTAssertTrue(reportIndex > 0 && submenu.items[reportIndex - 1].isSeparatorItem, context)
            }
        }
    }

    @MainActor
    func testUndoFromAnOpenMenuCannotUndoANewerAppend() throws {
        _ = NSApplication.shared
        var selected: [StatusItemMenu.Action] = []
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: .none,
                  pasteEnabled: true, pasteGranted: true)
        }, perform: { selected.append($0) })
        let first = ProjectAppendUndo(project: "Atlas", title: "Undo Atlas", token: String(repeating: "a", count: 64))
        presenter.projectAppend = first
        let menu = presenter.menu
        presenter.menuWillOpen(menu)
        let undo = try XCTUnwrap(menu.item(withTitle: first.title))
        presenter.projectAppend = .init(project: first.project, title: first.title, token: String(repeating: "b", count: 64))
        menu.performActionForItem(at: menu.index(of: undo))
        XCTAssertTrue(selected.isEmpty)
    }

    @MainActor
    func testRecentCitationOffersAnOptionBibliographyAndPauseStatus() throws {
        _ = NSApplication.shared
        let id = String(repeating: "a", count: 64)
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: .none,
                  pasteEnabled: false, pasteGranted: false, aiConnected: true, lastAiRequest: Date(),
                  recent: [.init(bibliography: "Vale, Ada. Invented work.", id: id,
                                 label: "Invented citation", text: "(Vale, 2026)")])
        }, perform: { _ in })
        let menu = presenter.menu
        presenter.menuWillOpen(menu)
        let primary = try XCTUnwrap(menu.item(withTitle: "Invented citation"))
        XCTAssertEqual(primary.representedObject as? StatusItemMenu.Action, .copyRecent(id, bibliography: false))
        let alternate = try XCTUnwrap(menu.items.first { $0.isAlternate })
        XCTAssertEqual(alternate.representedObject as? StatusItemMenu.Action, .copyRecent(id, bibliography: true))
        XCTAssertEqual(alternate.keyEquivalentModifierMask, .option)
        XCTAssertTrue(menu.items.contains { ($0.representedObject as? StatusItemMenu.Action) == .pauseAi(true) })
        XCTAssertTrue(menu.items.contains { !$0.isEnabled && $0.title.hasPrefix("Last AI request") })
    }

    @MainActor
    func testTheMenuFollowsTheEngineOrder() throws {
        _ = NSApplication.shared
        var selected: StatusItemMenu.Action?
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: .none,
                  pasteEnabled: true, pasteGranted: true)
        }, perform: { selected = $0 })
        presenter.menuWillOpen(presenter.menu)
        let items = presenter.menu.items
        let actions = items.compactMap { $0.representedObject as? StatusItemMenu.Action }
        // The places Windows and GNOME show too, in the order the engine declares for all three.
        let order: [StatusItemMenu.Action] = [.open, .searchFromScreen, .openHome, .addReference, .pausePaste(true), .settings, .quit]
        XCTAssertEqual(actions.filter(order.contains), order)
        XCTAssertFalse(items.first?.isSeparatorItem ?? true)
        XCTAssertFalse(zip(items, items.dropFirst()).contains { $0.isSeparatorItem && $1.isSeparatorItem })
        let search = try XCTUnwrap(presenter.menu.item(withTitle: PickerWords.text(.searchFromScreen)))
        presenter.menu.performActionForItem(at: presenter.menu.index(of: search))
        XCTAssertEqual(selected, .searchFromScreen)
    }

    @MainActor
    func testEveryTitleEndsWithAtMostOneEllipsis() {
        _ = NSApplication.shared
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: .none,
                  pasteEnabled: true, pasteGranted: true)
        }, perform: { _ in })
        presenter.menuWillOpen(presenter.menu)
        let settings = presenter.menu.items.first { ($0.representedObject as? StatusItemMenu.Action) == .settings }
        XCTAssertEqual(settings?.title, "Settings…")
        for item in presenter.menu.items {
            XCTAssertFalse(item.title.contains("……") || item.title.contains("…..."), item.title)
        }
    }

    @MainActor
    func testPastingPausesAndResumesFromTheMenu() {
        _ = NSApplication.shared
        func actions(pasteEnabled: Bool) -> [StatusItemMenu.Action] {
            let presenter = StatusItemMenu(snapshot: {
                .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: .none,
                      pasteEnabled: pasteEnabled, pasteGranted: true)
            }, perform: { _ in })
            presenter.menuWillOpen(presenter.menu)
            return presenter.menu.items.compactMap { $0.representedObject as? StatusItemMenu.Action }
        }
        XCTAssertTrue(actions(pasteEnabled: true).contains(.pausePaste(true)))
        XCTAssertTrue(actions(pasteEnabled: false).contains(.pausePaste(false)))
        XCTAssertFalse(actions(pasteEnabled: true).contains(.allowPaste))
    }

    @MainActor
    func testRejectedShortcutRecordingLeavesTheStatusMenuHealthy() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let working = try OpeningShortcut.parse("Control+Alt+Shift+Command+F17")
        let saved = try await engine.setShortcut(working.savedValue)
        shortcuts.restore(saved.shortcut)
        guard shortcuts.active == working else { throw XCTSkip("The fixture shortcut is already in use.") }

        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(), defaults: TestDefaults()) { _ in }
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
        let blocked = try await engine.setShortcut(conflicting.savedValue)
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
        _ = try await engine.setPreference(.paste, .boolean(false))
        let startup = try await engine.readSettings()
        XCTAssertTrue(startup.libraries.isEmpty)
        XCTAssertFalse(startup.preferences.paste)

        _ = try await engine.setPreference(.paste, .boolean(true))
        var fromChoice = StatusItemMenu.State()
        let chosen = try await fromChoice.libraries.replace(with: .file(fixture.library), using: engine)
        let opened = try await engine.openWhenRead(fixture.opening)

        fromChoice.appliedSettings(chosen)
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

    @MainActor
    func testAppKitMenuShowsConfirmedSourceAndRecoveryWithoutOpeningIt() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let empty = try await engine.readSettings()
        XCTAssertTrue(empty.libraries.isEmpty)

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

        // The library's actions sit in its status line's submenu.
        func command(_ action: StatusItemMenu.Action) -> NSMenuItem? {
            (menu.items + menu.items.flatMap { $0.submenu?.items ?? [] })
                .first { ($0.representedObject as? StatusItemMenu.Action) == action }
        }

        func perform(_ item: NSMenuItem) {
            let owner = item.menu ?? menu
            owner.performActionForItem(at: owner.index(of: item))
        }

        openMenu()
        XCTAssertEqual(menu.items.first?.title, PickerWords.text(.cite))
        XCTAssertEqual(menu.items.first?.keyEquivalent, shortcut.menuKey)
        XCTAssertEqual(menu.items.first?.keyEquivalentModifierMask, shortcut.modifiers)
        XCTAssertEqual(menu.items.last?.title, PickerWords.text(.quit))
        XCTAssertNotNil(menu.item(withTitle: PickerWords.text(.noLibrarySelected)))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.noLibrarySelected))")
        XCTAssertNotNil(command(.recover(.choose)))
        XCTAssertNotNil(command(.allowPaste))
        XCTAssertNil(command(.resetPosition))
        let addReference = try XCTUnwrap(command(.addReference))
        XCTAssertEqual(addReference.keyEquivalent, "n")
        XCTAssertEqual(addReference.keyEquivalentModifierMask, .command)
        perform(addReference)
        XCTAssertEqual(actions.popLast(), .addReference)

        let chosen = try await state.libraries.replace(with: .file(fixture.library), using: engine)
        state.appliedSettings(chosen)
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
        let sourceName = try XCTUnwrap(opened.libraries.first?.name)
        XCTAssertNotNil(menu.item(withTitle: sourceName))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(), "\(PickerWords.text(.app)), \(sourceName)")
        XCTAssertNil(command(.allowPaste))
        let reload = try XCTUnwrap(command(.reloadLibrary))
        XCTAssertEqual(reload.keyEquivalent, "r")
        XCTAssertEqual(reload.keyEquivalentModifierMask, .command)
        let open = try XCTUnwrap(command(.openLibrary(selection)))
        XCTAssertEqual(open.title, "Open \u{2068}\(fixture.library.lastPathComponent)\u{2069}")
        XCTAssertEqual(command(.recover(.choose))?.title, "Switch Library…")
        perform(open)
        XCTAssertEqual(actions, [.openLibrary(selection)])

        var zoteroReply = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(opened)) as? [String: Any])
        zoteroReply["libraries"] = [["condition": "ready", "kind": "zotero", "name": "Zotero"]]
        let zotero = try JSONDecoder().decode(PickerOpenResult.self, from: JSONSerialization.data(withJSONObject: zoteroReply))
        state.opened(zotero)
        perform(open)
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
            XCTAssertEqual(retained.libraries.first?.file, fixture.library.path)
            openMenu()
            XCTAssertNotNil(command(.openLibrary(selection)))
            XCTAssertNotNil(menu.item(withTitle: sourceName))
        }

        let moved = fixture.root.appendingPathComponent("Moved.csljson")
        try FileManager.default.moveItem(at: fixture.library, to: moved)
        let missing = try await engine.readSettings()
        XCTAssertTrue(try XCTUnwrap(missing.libraries.first).missing)
        state = StatusItemMenu.State()
        state.seed(from: missing)
        openMenu()
        XCTAssertNil(command(.openLibrary(selection)))
        XCTAssertNil(command(.recover(.choose)))
        let recovery = StatusItemMenu.Recovery.locate(name: fixture.library.lastPathComponent, file: fixture.library)
        let find = try XCTUnwrap(command(.recover(recovery)))
        perform(find)
        XCTAssertEqual(actions.last, .recover(recovery))
        XCTAssertEqual(statusItem.button?.accessibilityTitle(),
                       "\(PickerWords.text(.app)), \(PickerWords.text(.libraryMissing, fixture.library.lastPathComponent))")

        let replacement = try await state.libraries.replace(with: .file(moved), using: engine)
        state.appliedSettings(replacement)
        let actionsBeforeStaleFind = actions
        perform(find)
        XCTAssertEqual(actions, actionsBeforeStaleFind, "Locate cannot act on the library that was replaced.")
        openMenu()
        XCTAssertNotNil(menu.item(withTitle: moved.lastPathComponent))
        XCTAssertNil(command(.recover(recovery)))

        let invalid = fixture.root.appendingPathComponent("Invalid.csljson")
        try Data("not CSL JSON".utf8).write(to: invalid)
        let refused = try await fixture.client().openWhenRead(PickerOpenRequest(
            app: nil, appRun: nil, editor: nil, file: invalid.path, historyDocument: nil, identity: nil, language: PickerWords.language,
            presentation: nil, reload: nil, resume: nil, rowsFirst: nil, site: nil, summoned: nil
        ))
        XCTAssertEqual(refused.libraries.first?.condition, .unreadable)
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
        state.appliedSettings(try await engine.setPreference(.paste, .boolean(false)))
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

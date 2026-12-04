import AppKit
import CoreGraphics
import ServiceManagement
import XCTest
@testable import IbisNative

final class SettingsSearchTests: XCTestCase {
    func testDeclaredChoiceLabelsAreSearchable() {
        let rows = SettingsDeclaration.density
        var search = SettingsSearch()
        for option in rows.control.options {
            search.update(SettingsDeclaration.text(option.label))
            XCTAssertTrue(search.matches.contains { $0.id == .density })
        }
        XCTAssertNil(rows.control.selection("future-rows"))
        guard case .choice(let defaultId, _, _) = rows.control else { return XCTFail("Expected a choice.") }
        XCTAssertEqual(rows.control.selection(defaultId), defaultId)
    }

    func testMatchesPaneControlsByLabelAndTaskWords() throws {
        var search = SettingsSearch()
        search.update(SettingsDeclaration.text(SettingsDeclaration.shortcut.label).uppercased())
        XCTAssertEqual(search.highlighted?.id, .shortcut)

        search.update(PickerWords.text(.comfortable))
        XCTAssertEqual(search.highlighted?.id, .density)
        XCTAssertEqual(search.highlighted?.pane, .appearance)

        search.update(SettingsDeclaration.text(SettingsDeclaration.library.label))
        XCTAssertEqual(search.highlighted?.id, .library)
        XCTAssertEqual(search.highlighted?.pane, .libraries)

        search.update(PickerWords.text(.settingsReplaceLibrary))
        XCTAssertEqual(search.highlighted?.id, .library)

        search.update(SettingsPane.general.title)
        XCTAssertTrue(search.matches.contains { $0.id == .loginItem })
        XCTAssertTrue(search.matches.contains { $0.id == .paste })

        let shortcutWords = try XCTUnwrap(SettingsDeclaration.shortcut.searchWords.first)
        let hotkey = try XCTUnwrap(SettingsDeclaration.text(shortcutWords).split(whereSeparator: \.isWhitespace).last)
        search.update(String(hotkey))
        XCTAssertEqual(search.highlighted?.id, .shortcut)
        search.update(SettingsDeclaration.text(SettingsDeclaration.loginItem.label))
        XCTAssertEqual(search.highlighted?.id, .loginItem)
        XCTAssertEqual(search.highlighted?.pane, .general)
        if PickerWords.language == .enUS {
            search.update("Find")
            XCTAssertEqual(search.highlighted?.id, .library)
            XCTAssertEqual(search.highlighted?.pane, .libraries)
            search.update("copy")
            XCTAssertEqual(search.highlighted?.id, .paste)
            search.update("clipboard")
            XCTAssertEqual(search.highlighted?.id, .giveBackClipboard)
            search.update("dark theme")
            XCTAssertEqual(search.highlighted?.id, .appearance)
            search.update("launch")
            XCTAssertEqual(search.highlighted?.id, .loginItem)
        }

        search.update("ivoryquartzmissing")
        XCTAssertTrue(search.isSearching)
        search.move(1)
        XCTAssertNil(search.highlighted)
        search.update(" \n ")
        XCTAssertFalse(search.isSearching)
    }

    @MainActor
    func testReturnRevealsTheSettingPaneAndEscapeKeepsIt() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _, _ in }
        let window = try XCTUnwrap(settings.window)
        let field = settings.searchField
        let editor = NSTextView()
        let originalFrame = window.frame
        XCTAssertEqual(window.title, SettingsPane.general.title)

        field.stringValue = PickerWords.text(.compact)
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        XCTAssertEqual(window.title, SettingsPane.appearance.title)
        XCTAssertEqual(field.stringValue, "")
        XCTAssertEqual(window.frame, originalFrame)

        field.stringValue = "ivoryquartzmissing"
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        XCTAssertEqual(field.stringValue, "ivoryquartzmissing")
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:))))
        XCTAssertEqual(field.stringValue, "")
        XCTAssertEqual(window.title, SettingsPane.appearance.title)

        field.stringValue = SettingsDeclaration.text(SettingsDeclaration.library.label)
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        XCTAssertEqual(window.title, SettingsPane.libraries.title)
        XCTAssertEqual(window.frame, originalFrame)
        settings.windowWillClose(Notification(name: NSWindow.willCloseNotification, object: window))
        XCTAssertEqual(window.title, SettingsPane.general.title)
    }

    @MainActor
    func testSearchReturnAndSpaceActivateAllSettingsSwitches() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.largerText, .boolean(false))
        let initial = try await engine.setPreference(.paste, .boolean(false))
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var systemStatus: SMAppService.Status = .notRegistered
        let login = LoginItem(readStatus: { systemStatus }, register: { systemStatus = .enabled },
                              unregister: { systemStatus = .notRegistered })
        var saved: SettingsResult?
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: login,
                                            pasteAccess: { true }) { reply, _ in
            saved = reply
        }
        let window = try XCTUnwrap(settings.window)
        settings.showWindow(nil)
        defer { window.orderOut(nil) }
        try await eventually { saved == initial }

        func searchAndFocus(_ row: SettingsRow) async throws {
            let field = settings.searchField
            XCTAssertTrue(window.makeFirstResponder(field))
            let editor = try XCTUnwrap(field.currentEditor() as? NSTextView)
            field.stringValue = SettingsDeclaration.text(row.label)
            settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
            XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
            try await settings.waitForFocus("search focuses \(SettingsDeclaration.text(row.label))") {
                settings.focusedRow == row.id
            }
        }

        func searchAndActivate(_ row: SettingsRow) async throws {
            try await searchAndFocus(row)
            try pressSpace(in: window)
        }

        try await searchAndFocus(SettingsDeclaration.pasteAccess)
        try await searchAndActivate(SettingsDeclaration.paste)
        try await eventually { saved?.preferences.paste == true }
        try await searchAndFocus(SettingsDeclaration.pasteAccess)
        try await searchAndActivate(SettingsDeclaration.largerText)
        try await eventually { saved?.preferences.largerText == true }
        try await searchAndActivate(SettingsDeclaration.loginItem)
        try await eventually { systemStatus == .enabled }
    }

    func testEveryDeclaredPaneIconIsASystemSymbol() {
        for page in SettingsDeclaration.pages {
            XCTAssertNotNil(NSImage(systemSymbolName: page.symbol, accessibilityDescription: nil), page.symbol)
        }
    }

    func testOnlyMenusAndSegmentedChoicesNeedKeyboardNavigationForFocus() {
        for row in SettingsDeclaration.shown.flatMap({ $0.groups.flatMap(\.rows) }) {
            let expected: SettingsFocus = switch row.control {
            case .library: .libraryAction
            case .choice: .unchanged
            case .toggle, .status, .shortcut, .text, .action: .control(row.id)
            }
            XCTAssertEqual(row.focus(keyboardNavigation: false), expected, row.id.rawValue)
            XCTAssertEqual(row.focus(keyboardNavigation: true), row.control == .library ? .libraryAction : .control(row.id),
                           row.id.rawValue)
        }
    }

    @MainActor
    func testEveryDeclaredRowOpensItsPaneAndTakesFocus() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        // With paste on, Paste access is its status when access is granted and a button when it is not.
        _ = try await engine.setPreference(.paste, .boolean(true))
        for granted in [true, false] {
            let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
            let login = LoginItem(readStatus: { .notRegistered }, register: {}, unregister: {})
            var saved: SettingsResult?
            let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: login,
                                                pasteAccess: { granted }, keyboardNavigation: { false }) { reply, _ in
                saved = reply
            }
            let window = try XCTUnwrap(settings.window)
            defer { window.orderOut(nil) }
            settings.showWindow(nil)
            try await eventually { saved != nil }

            for page in SettingsDeclaration.shown {
                for row in page.groups.flatMap(\.rows) {
                    let label = "\(SettingsDeclaration.text(row.label)), access granted \(granted)"
                    settings.show(row: row.id)
                    XCTAssertEqual(window.title, SettingsDeclaration.text(page.title), label)
                    switch row.focus(keyboardNavigation: false) {
                    case .control(let id):
                        try await settings.waitForFocus("\(label) takes focus") { settings.focusedRow == id }
                    case .libraryAction:
                        try await settings.waitForFocus("\(label) focuses its action") {
                            (window.firstResponder as? NSView)?.accessibilityIdentifier() == "ibis.settings.\(row.id.rawValue)"
                        }
                    case .unchanged:
                        XCTAssertNil(settings.pendingFocus, label)
                        XCTAssertNil(settings.focusedRow, label)
                    }
                    if case .shortcut = row.control {
                        try pressSpace(in: window)
                        if case .pickerKey(let command) = row.binding {
                            try await settings.waitForFocus("Space on \(label) starts recording") { settings.recordingKey == command }
                            settings.cancelKeyRecording()
                        } else {
                            try await settings.waitForFocus("Space on \(label) starts recording") { shortcuts.recording }
                            shortcuts.cancelRecording()
                        }
                    }
                }
            }
        }
    }

    @MainActor
    func testSearchKeepsFocusForAChoiceWithoutKeyboardNavigation() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let initial = try await engine.setPreference(.largerText, .boolean(false))
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var saved: SettingsResult?
        var spoken: [String] = []
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                            keyboardNavigation: { false }, announce: { spoken.append($0) }) { reply, _ in
            saved = reply
        }
        let window = try XCTUnwrap(settings.window)
        settings.showWindow(nil)
        defer { window.orderOut(nil) }
        try await eventually { saved == initial }

        let field = settings.searchField
        XCTAssertTrue(window.makeFirstResponder(field))
        let editor = try XCTUnwrap(field.currentEditor() as? NSTextView)
        field.stringValue = SettingsDeclaration.text(SettingsDeclaration.density.label)
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        XCTAssertEqual(window.title, SettingsPane.appearance.title)
        XCTAssertNil(settings.pendingFocus)
        XCTAssertEqual(spoken, ["\(SettingsDeclaration.text(SettingsDeclaration.density.label)), \(SettingsPane.appearance.title)"])

        // Space must not reach a switch further down the page.
        try pressSpace(in: window)
        try await settings.waitForFocus("search keeps the keyboard after Space") {
            window.firstResponder === field.currentEditor() && field.stringValue == " "
        }
        XCTAssertNil(settings.focusedRow)
        let readback = try await engine.readSettings()
        XCTAssertEqual(readback.preferences.largerText, false)
        XCTAssertEqual(saved, initial)
    }

    @MainActor
    func testLibrarySearchAndSheetDismissalFocusTheNativeAction() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let saved = try await engine.chooseLibrary(fixture.library)
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let sheet = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 160, height: 80),
                             styleMask: [.titled], backing: .buffered, defer: false)
        var requested = 0
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(), chooseLibrary: { window, missing in
            XCTAssertNil(missing)
            requested += 1
            if requested == 2 { window.beginSheet(sheet) }
        }) { _, _ in }
        let window = try XCTUnwrap(settings.window)
        settings.didSelectLibrary(saved)
        settings.show(.general)
        defer {
            if window.attachedSheet === sheet { window.endSheet(sheet, returnCode: .cancel) }
            window.orderOut(nil)
        }

        let field = settings.searchField
        await Task.yield()
        XCTAssertTrue(window.makeFirstResponder(field))
        let editor = try XCTUnwrap(field.currentEditor() as? NSTextView)
        field.stringValue = SettingsDeclaration.text(SettingsDeclaration.library.label)
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        func libraryActionHasFocus() -> Bool {
            guard let action = window.firstResponder as? NSButton else { return false }
            return action.accessibilityIdentifier() == "ibis.settings.library"
                && action.title == PickerWords.text(.settingsReplaceLibrary)
        }
        try await eventually(details: "Settings search should focus the native Library button.") {
            libraryActionHasFocus()
        }

        try pressSpace(in: window)
        XCTAssertEqual(requested, 1)
        try pressSpace(in: window)
        XCTAssertEqual(requested, 2)
        XCTAssertTrue(window.attachedSheet === sheet)
        XCTAssertTrue(window.makeFirstResponder(nil))
        XCTAssertFalse(libraryActionHasFocus())
        window.endSheet(sheet, returnCode: .cancel)

        try await eventually(details: "The sheet should restore the native Library button.") {
            window.attachedSheet == nil && libraryActionHasFocus()
        }
        try pressSpace(in: window)
        XCTAssertEqual(requested, 3)
        let readback = try await engine.readSettings()
        XCTAssertEqual(readback.libraries, saved.libraries)
    }

    @MainActor
    private func pressSpace(in window: NSWindow) throws {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            let event = try XCTUnwrap(NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [],
                                                       timestamp: ProcessInfo.processInfo.systemUptime,
                                                       windowNumber: window.windowNumber, context: nil, characters: " ",
                                                       charactersIgnoringModifiers: " ", isARepeat: false, keyCode: 49))
            window.sendEvent(event)
        }
    }
}

@MainActor
private extension NativeSettingsWindow {
    /// Everything that decides where the next key goes. The test process need not be the active app:
    /// Settings focus must land whether or not the window is key.
    var keyboardSnapshot: String {
        let responder = window?.focusSnapshot ?? "no window"
        let search = searchField.currentEditor().map { window?.firstResponder === $0 } ?? false
        return responder + ", focusedRow=\(focusedRow?.rawValue ?? "nil"), pendingFocus=\(pendingFocus?.rawValue ?? "nil"), "
            + "searchFocus=\(search), title=\(window?.title ?? "nil")"
    }

    /// Waits for one named focus transition; an expired wait reports app activation, the key window,
    /// the first responder and the pending request.
    func waitForFocus(_ transition: String, file: StaticString = #filePath, line: UInt = #line,
                      _ condition: () -> Bool) async throws {
        try await eventually(details: "Settings focus: \(transition)", observed: keyboardSnapshot, condition,
                             file: file, line: line)
    }
}

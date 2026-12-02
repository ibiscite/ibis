import AppKit
import CoreGraphics
import ServiceManagement
import XCTest
@testable import IbisNative

final class SettingsSearchTests: XCTestCase {
    func testDeclaredChoiceLabelsAreSearchable() {
        let symbol = SettingsDeclaration.searchGlyph
        var search = SettingsSearch()
        for option in symbol.control.options {
            search.update(SettingsDeclaration.text(option.label))
            XCTAssertTrue(search.matches.contains { $0.id == .searchGlyph })
        }
        XCTAssertNil(symbol.control.selection("future-symbol"))
        guard case .choice(let defaultId, _, _) = symbol.control else { return XCTFail("Expected a choice.") }
        XCTAssertEqual(symbol.control.selection(defaultId), defaultId)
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
        XCTAssertTrue(search.matches.contains { $0.id == .shortcut })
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
            search.update("clipboard")
            XCTAssertEqual(search.highlighted?.id, .paste)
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
        let initial = try await engine.applySettings(.patch(largerText: false, paste: false))
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var systemStatus: SMAppService.Status = .notRegistered
        let login = LoginItem(readStatus: { systemStatus }, register: { systemStatus = .enabled },
                              unregister: { systemStatus = .notRegistered })
        var saved: SettingsResult?
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: login) { reply, _ in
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
            try await eventually(details: "Search should move keyboard focus to \(SettingsDeclaration.text(row.label)).",
                                 observed: window.focusSnapshot) { settings.focusedRow == row.id }
        }

        func searchAndActivate(_ row: SettingsRow) async throws {
            try await searchAndFocus(row)
            try pressSpace(in: window)
        }

        try await searchAndFocus(SettingsDeclaration.pasteAccess)
        try await searchAndActivate(SettingsDeclaration.paste)
        try await eventually { saved?.paste == true }
        try await searchAndFocus(SettingsDeclaration.pasteAccess)
        try await searchAndActivate(SettingsDeclaration.largerText)
        try await eventually { saved?.largerText == true }
        try await searchAndActivate(SettingsDeclaration.loginItem)
        try await eventually { systemStatus == .enabled }
    }

    @MainActor
    func testEveryDeclaredRowOpensItsPane() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let login = LoginItem(readStatus: { .notRegistered }, register: {}, unregister: {})
        var saved: SettingsResult?
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: login) { reply, _ in
            saved = reply
        }
        let window = try XCTUnwrap(settings.window)
        defer { window.orderOut(nil) }
        settings.showWindow(nil)
        try await eventually { saved != nil }

        for page in SettingsDeclaration.pages {
            for row in page.groups.flatMap(\.rows) {
                let label = SettingsDeclaration.text(row.label)
                settings.show(row: row.id)
                XCTAssertEqual(window.title, SettingsDeclaration.text(page.title), label)
                switch row.control {
                case .switch, .permissionStatus:
                    try await eventually(details: "Opening \(label) should focus it.", observed: window.focusSnapshot) {
                        settings.focusedRow == row.id
                    }
                case .libraryList:
                    try await eventually(details: "Opening \(label) should focus its action.", observed: window.focusSnapshot) {
                        (window.firstResponder as? NSView)?.accessibilityIdentifier() == "ibis.settings.\(row.id.rawValue)"
                    }
                case .choice, .shortcutRecorder:
                    // Without Full Keyboard Access these controls cannot hold focus yet (#2419).
                    break
                }
            }
        }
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
        XCTAssertEqual(readback.library, saved.library)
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


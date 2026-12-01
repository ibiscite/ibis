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
            XCTAssertTrue(search.matches.contains(.searchGlyph))
        }
        XCTAssertNil(symbol.control.selection("future-symbol"))
        XCTAssertEqual(symbol.control.selection(symbol.control.defaultId), symbol.control.defaultId)
    }

    func testMatchesPaneControlsByLabelAndTaskWords() throws {
        var search = SettingsSearch()
        search.update(SettingsSearchRow.shortcut.title.uppercased())
        XCTAssertEqual(search.highlighted, .shortcut)

        search.update(PickerWords.text(.comfortable))
        XCTAssertEqual(search.highlighted, .density)
        XCTAssertEqual(search.highlighted?.pane, .appearance)

        search.update(SettingsSearchRow.library.title)
        XCTAssertEqual(search.highlighted, .library)
        XCTAssertEqual(search.highlighted?.pane, .library)

        search.update(PickerWords.text(.settingsReplaceLibrary))
        XCTAssertEqual(search.highlighted, .library)

        search.update(SettingsPane.general.title)
        XCTAssertTrue(search.matches.contains(.shortcut))
        XCTAssertTrue(search.matches.contains(.paste))

        let hotkey = try XCTUnwrap(PickerWords.text(.settingsShortcutWords).split(whereSeparator: \.isWhitespace).last)
        search.update(String(hotkey))
        XCTAssertEqual(search.highlighted, .shortcut)
        search.update(SettingsSearchRow.loginItem.title)
        XCTAssertEqual(search.highlighted, .loginItem)
        XCTAssertEqual(search.highlighted?.pane, .general)
        if PickerWords.language == .enUS {
            search.update("clipboard")
            XCTAssertEqual(search.highlighted, .paste)
            search.update("dark theme")
            XCTAssertEqual(search.highlighted, .appearance)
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

        field.stringValue = SettingsSearchRow.library.title
        settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        XCTAssertEqual(window.title, SettingsPane.library.title)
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
        let initial = try await engine.settings(.patch(largerText: false, paste: false))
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

        func searchAndActivate(_ row: SettingsSearchRow) async throws {
            let field = settings.searchField
            XCTAssertTrue(window.makeFirstResponder(field))
            let editor = try XCTUnwrap(field.currentEditor() as? NSTextView)
            field.stringValue = row.title
            settings.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
            XCTAssertTrue(settings.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
            try await eventually(details: "Search should move keyboard focus to \(row.title).") {
                guard let responder = window.firstResponder else { return false }
                return responder !== window && responder !== editor && responder !== field
            }
            try pressSpace(in: window)
        }

        try await searchAndActivate(.paste)
        try await eventually { saved?.paste == true }
        try await searchAndActivate(.largerText)
        try await eventually { saved?.largerText == true }
        try await searchAndActivate(.loginItem)
        try await eventually { systemStatus == .enabled }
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
        field.stringValue = SettingsSearchRow.library.title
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
        let readback = try await engine.settings(.readOnly)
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

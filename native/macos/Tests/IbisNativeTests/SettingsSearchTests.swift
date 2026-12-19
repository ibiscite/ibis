import AppKit
import Carbon
@testable import IbisNative
import XCTest

@MainActor
final class SettingsSearchTests: XCTestCase {
    func testLatestEngineSearchLeadsToItsSetting() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client(), defaults: TestDefaults()) { _ in }
        model.query = "paste"
        model.query = try XCTUnwrap(SettingsDeclaration.density.settingsKey)
        try await eventually { !model.searching }
        XCTAssertEqual(model.matches.first?.id, SettingsDeclaration.density.id)
        model.revealHighlighted()
        // The Mac keeps the picker's look on the page the declaration gives it.
        let page = SettingsDeclaration.pages.first { $0.groups.contains { $0.rows.contains { $0.id == SettingsDeclaration.density.id } } }
        XCTAssertEqual(model.pane, page?.id)
        XCTAssertEqual(model.revealed?.row, SettingsDeclaration.density.id)
        XCTAssertEqual(model.query, SettingsDeclaration.density.settingsKey)
    }

    func testSearchRevealsPickerPlacementMenuBarAndCopyControls() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let model = SettingsModel(engine: engine, defaults: TestDefaults()) { _ in }
        let rows = [
            SettingsDeclaration.pickerPlacement, SettingsDeclaration.monochromeMenuBar, SettingsDeclaration.showTips,
            SettingsDeclaration.showCopyReceipt, SettingsDeclaration.showCopiedText,
        ]
        for row in rows {
            XCTAssertTrue(model.capabilities.supports(row))
            model.query = try XCTUnwrap(row.settingsKey)
            try await eventually { !model.searching }
            let hit = try XCTUnwrap(model.matches.first { $0.id == row.id })
            model.reveal(hit)
            XCTAssertEqual(model.pane, hit.pane)
            XCTAssertEqual(model.revealed?.row, row.id)
        }

        let copiedText = SettingsDeclaration.showCopiedText
        for on in [false, true] {
            model.apply(.set(key: .showCopyReceipt, value: .boolean(on)))
            try await eventually { !model.busy && model.saved?.preferences.showCopyReceipt == on }
            XCTAssertEqual(model.dependencyMet(for: copiedText), on)
            XCTAssertEqual(model.saved?.preferences.showCopiedText, true)
            XCTAssertTrue(model.dependencyMet(for: SettingsDeclaration.showTips))
        }
    }

    func testArrowsChooseWhichRankedResultReturnOpens() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client(), defaults: TestDefaults()) { _ in }
        model.query = "paste"
        try await eventually { !model.searching }
        let matches = model.matches
        guard matches.count > 1 else { return XCTFail("The query should find several settings") }
        XCTAssertEqual(model.highlighted, matches.first?.id)
        XCTAssertTrue(model.moveHighlight(1))
        model.revealHighlighted()
        XCTAssertEqual(model.revealed?.row, matches[1].id)
        XCTAssertEqual(model.pane, matches[1].pane)
        XCTAssertEqual(model.highlighted, matches[1].id)
        XCTAssertEqual(model.query, "paste")
        XCTAssertTrue(model.moveHighlight(-1))
        XCTAssertEqual(model.highlighted, matches[0].id)
    }

    func testReturnInSidebarSearchRevealsTheSelectedSetting() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        func revealedBelowTheFold(_ view: NSView) -> Bool {
            if let scroll = view as? NSScrollView {
                return scroll.contentView.bounds.minY > MacLayout.settingsRowHeight
            }
            return view.subviews.contains(where: revealedBelowTheFold)
        }

        let sizes = [NSSize(width: CGFloat(LayoutTokens.settingsWidth), height: CGFloat(LayoutTokens.settingsHeight)),
                     NSSize(width: CGFloat(LayoutTokens.settingsMinWidth), height: CGFloat(LayoutTokens.settingsMinHeight))]
        for size in sizes {
            _ = try await engine.setPreference(.giveBackClipboard, .boolean(false))
            let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                                pasteAccess: { true }, defaults: TestDefaults()) { _ in }
            let window = try XCTUnwrap(settings.window)
            window.setContentSize(size)
            settings.showWindow(nil)
            defer { settings.close() }
            try await eventually(observed: window.focusSnapshot) {
                settings.reviewTextSize != nil && window.title == SettingsPane.general.title
            }

            let find = try keyEvent("f", key: UInt16(kVK_ANSI_F), flags: [.command], to: window)
            XCTAssertTrue(window.performKeyEquivalent(with: find))
            try await eventually(details: "⌘F focuses search at \(size).", observed: window.focusSnapshot) {
                (window.firstResponder as? NSTextView)?.delegate is NSSearchField
            }
            let editor = try XCTUnwrap(window.firstResponder as? NSTextView)
            let field = try XCTUnwrap(editor.delegate as? NSSearchField)
            editor.insertText("paste", replacementRange: editor.selectedRange())
            try await eventually { !settings.reviewMatches.isEmpty }
            let index = try XCTUnwrap(settings.reviewMatches.firstIndex { $0.id == .giveBackClipboard })
            XCTAssertGreaterThan(index, 0, "The first result must differ from the target.")
            for _ in 0..<index { try send("\u{f701}", key: UInt16(kVK_DownArrow), to: window) }
            XCTAssertTrue(field.hasFocus)
            XCTAssertEqual(settings.pane, .general)

            let accept = try keyEvent("\r", key: UInt16(kVK_Return), flags: [], to: window)
            shortcuts.beginRecording()
            XCTAssertTrue(window.performKeyEquivalent(with: accept))
            XCTAssertEqual(shortcuts.issue, .shortcutNeedsModifier)
            XCTAssertFalse(shortcuts.recording)
            XCTAssertTrue(field.hasFocus)
            XCTAssertEqual(settings.pane, .general)

            XCTAssertTrue(window.performKeyEquivalent(with: accept))
            try await eventually(details: "Return scrolls Citing to the selected switch at \(size).",
                                 observed: window.focusSnapshot) {
                window.title == SettingsPane.citing.title && !field.hasFocus
                    && window.contentView.map(revealedBelowTheFold) == true
            }
        }
    }

    func testRemembersThePaneInItsStore() {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let defaults = TestDefaults()
        SettingsModel(engine: engine, defaults: defaults) { _ in }.choose(.libraries)
        XCTAssertEqual(SettingsModel(engine: engine, defaults: defaults) { _ in }.pane, .libraries)
    }

    func testImportUsesTheExistingUndoBarAndPreservesTheLatestSettings() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let file = fixture.root.appendingPathComponent("Invented settings.json")
        _ = try await client.setPreference(.density, .string("compact"))
        _ = try await client.backupSettings(file, importing: false)
        _ = try await client.setPreference(.density, .string("comfortable"))
        let model = SettingsModel(engine: client, defaults: TestDefaults()) { _ in }

        model.backup(file, importing: true)
        try await eventually { !model.busy && model.resetUndo != nil }
        XCTAssertEqual(model.saved?.preferences.density, .compact)
        model.undoReset()
        try await eventually { !model.busy && model.saved?.preferences.density == .comfortable }
        XCTAssertNil(model.resetUndo)

        model.backup(file, importing: true)
        try await eventually { !model.busy && model.resetUndo != nil }
        let undo = try XCTUnwrap(model.resetUndo)
        _ = try await client.setPreference(.textSize, .string("larger"))
        do {
            _ = try await client.undoSettingsReset(undo.token)
            XCTFail("Undo must not overwrite a portable change made after import.")
        } catch {
            let latest = try await client.readSettings()
            XCTAssertEqual(latest.preferences.textSize, .larger)
            XCTAssertEqual(latest.preferences.density, .compact)
        }
    }
}

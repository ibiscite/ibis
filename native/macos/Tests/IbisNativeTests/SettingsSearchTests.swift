import AppKit
import Carbon
@testable import IbisNative
import XCTest

@MainActor
final class SettingsSearchTests: XCTestCase {
    func testBackupRetryAndPageChangeClearFeedback() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        // Settings nobody has changed have no backup to write.
        _ = try await client.setPreference(.density, .string("small"))
        let model = SettingsModel(engine: client) { _ in }
        let file = fixture.root.appendingPathComponent("Invented settings.json")
        model.enter(.importSettings, file.path)
        try await eventually { !model.busy && model.problem != nil }
        model.enter(.exportSettings, file.path)
        try await eventually(observed: model.problem) { !model.busy && model.notice != nil }
        XCTAssertNil(model.problem)
        model.choose(.shortcuts)
        XCTAssertNil(model.notice)
        withExtendedLifetime(fixture) {}
    }

    func testEmailSubmittedDuringReadSavesTheLatestEdit() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client()) { _ in }
        model.read()
        model.enter(.unpaywallEmail, "earlier@example.org")
        model.enter(.unpaywallEmail, "latest@example.org")
        try await eventually { !model.busy && model.saved?.rowStates?.first { $0.row == .unpaywallEmail }?.text == "latest@example.org" }
    }

    func testRejectedEmailKeepsSettingsAndShowsTheReason() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let model = SettingsModel(engine: engine) { _ in }
        model.read()
        try await eventually { !model.busy && model.saved != nil }
        let before = model.saved
        let invalid = "invented address"
        do {
            _ = try await engine.changeSettings(.enter(entry: .unpaywallEmail, text: invalid))
            XCTFail("Invalid address accepted")
        } catch let error as EngineClient.Rejected {
            model.enter(.unpaywallEmail, invalid)
            try await eventually { !model.busy }
            XCTAssertEqual(model.saved, before)
            XCTAssertEqual(model.problem, error.data.text)
        }
    }

    func testLatestEngineSearchLeadsToItsSetting() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client()) { _ in }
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

    func testTheCopyReceiptReplyControlsCopiedTextAvailability() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let model = SettingsModel(engine: engine) { _ in }
        for on in [false, true] {
            model.apply(.set(key: .showCopyReceipt, value: .boolean(on)))
            try await eventually { !model.busy && model.saved?.preferences.showCopyReceipt == on }
            XCTAssertEqual(model.dependencyMet(for: SettingsDeclaration.showCopiedText), on)
        }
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

        let opening = NSSize(width: CGFloat(LayoutTokens.settingsWidth), height: CGFloat(LayoutTokens.settingsHeight))
        let minimum = NSSize(width: CGFloat(LayoutTokens.settingsMinWidth), height: CGFloat(LayoutTokens.settingsMinHeight))
        for (size, larger) in [(opening, false), (minimum, false), (opening, true)] {
            _ = try await engine.setPreference(.giveBackClipboard, .boolean(false))
            let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                                pasteAccess: { true }) { _ in }
            let window = try XCTUnwrap(settings.window)
            window.setContentSize(size)
            settings.showWindow(nil)
            defer { settings.close() }
            try await eventually(observed: window.focusSnapshot) {
                settings.reviewTextSize != nil && window.title == SettingsPane.general.title
            }

            if larger {
                settings.useLargerTextForReview()
                try await eventually { settings.reviewTextSize == true }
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
            if size == opening {
                // Return only dismisses the sidebar when the window is compact.
                try await eventually(details: "Sidebar search stays visible after Return (larger text: \(larger)).") {
                    field.window == window && !field.isHiddenOrHasHiddenAncestor && !field.visibleRect.isEmpty
                }
            }
        }
    }

    func testImportUsesTheExistingUndoBarAndPreservesTheLatestSettings() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let file = fixture.root.appendingPathComponent("Invented settings.json")
        _ = try await client.setPreference(.density, .string("small"))
        _ = try await client.changeSettings(.enter(entry: .exportSettings, text: file.path))
        _ = try await client.setPreference(.density, .string("medium"))
        let model = SettingsModel(engine: client) { _ in }

        model.enter(.importSettings, file.path)
        try await eventually { !model.busy && model.resetUndo != nil }
        XCTAssertEqual(model.saved?.preferences.density, .small)
        model.undoReset()
        try await eventually { !model.busy && model.saved?.preferences.density == .medium }
        XCTAssertNil(model.resetUndo)

        model.enter(.importSettings, file.path)
        try await eventually { !model.busy && model.resetUndo != nil }
        let undo = try XCTUnwrap(model.resetUndo)
        _ = try await client.setPreference(.textSize, .string("larger"))
        do {
            _ = try await client.undoSettingsReset(undo.token)
            XCTFail("Undo must not overwrite a portable change made after import.")
        } catch {
            let latest = try await client.readSettings()
            XCTAssertEqual(latest.preferences.textSize, .larger)
            XCTAssertEqual(latest.preferences.density, .small)
        }
    }
}

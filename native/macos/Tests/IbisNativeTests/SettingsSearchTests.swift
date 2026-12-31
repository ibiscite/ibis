import AppKit
import Carbon
import SwiftUI
@testable import IbisNative
import XCTest

@MainActor
final class SettingsSearchTests: XCTestCase {
    func testOutsideRefreshKeepsTheActiveEditorAndItsDraft() {
        var edit = SettingsFieldEdit(text: "before")
        edit.refresh("outside", focused: true)
        XCTAssertEqual(edit.text, "before")
        edit.refresh("outside", focused: false)
        XCTAssertEqual(edit.text, "outside")
        edit = SettingsFieldEdit(text: "unsent", dirty: true)
        edit.refresh("another change", focused: true)
        edit.refresh("another change", focused: false)
        XCTAssertEqual(edit.text, "unsent")
    }

    func testBackupRetryAndPageChangeClearFeedback() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        // Settings nobody has changed have no backup to write.
        _ = try await client.setPreference(.density, .string("small"))
        let model = SettingsModel(engine: client) { _ in }
        let file = fixture.root.appendingPathComponent("Invented settings.json")
        model.apply(.enter(entry: .importSettings, text: file.path))
        try await eventually { !model.busy && model.problem != nil }
        model.apply(.enter(entry: .exportSettings(replace: false), text: file.path))
        try await eventually(observed: model.problem) { !model.busy && model.notice != nil }
        XCTAssertNil(model.problem)
        model.choose(.shortcuts)
        XCTAssertNil(model.notice)
        withExtendedLifetime(fixture) {}
    }

    func testExportRequiresConfirmationToReplaceAnExistingFile() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.density, .string("small"))
        let file = fixture.root.appendingPathComponent("Invented.json")
        let earlier = Data("An earlier file".utf8)
        try earlier.write(to: file)
        do {
            _ = try await engine.changeSettings(.enter(entry: .exportSettings(replace: false), text: file.path))
            XCTFail("Replaced a file without confirmation")
        } catch {}
        XCTAssertEqual(try Data(contentsOf: file), earlier)
        _ = try await engine.changeSettings(.enter(entry: .exportSettings(replace: true), text: file.path))
        XCTAssertNotEqual(try Data(contentsOf: file), earlier)
    }

    func testAClosedSecretFieldFinishesWithoutSubmitting() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var writes = 0
        let model = SettingsModel(engine: fixture.client()) { _ in writes += 1 }
        model.choose(.libraries, detail: .sharedBib)
        try await eventually { !model.busy }
        let parts = try XCTUnwrap(model.screen?.body.flatMap(\.rows).flatMap(\.parts))
        guard case let .field(id, _, _, .secret, value) = parts.first else { return XCTFail("Missing secure field") }
        XCTAssertTrue(value.isEmpty)
        var requests = 0
        model.turn(.enter(id: id, text: ""), secret: { requests += 1; return nil })
        try await eventually { !model.busy }
        XCTAssertEqual(requests, 1)
        XCTAssertEqual(writes, 0)
        XCTAssertEqual(model.screen?.working, false)
        model.turn(.back(screen: try XCTUnwrap(model.screen?.number)))
        try await eventually { !model.busy && model.screen?.back == false }
    }

    func testFieldEditsStayOrderedAndRejectionFinishesTheEffect() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.onlineActions, .boolean(true))
        let model = SettingsModel(engine: engine) { _ in }
        model.choose(.libraries)
        try await eventually { !model.busy && model.screen?.open == .libraries }
        let row = try XCTUnwrap(model.screen?.body.flatMap(\.rows).first { $0.origin == .unpaywallEmail })
        guard case let .field(id, _, nil, _, original) = row.parts.first else { return XCTFail("Missing email field") }
        model.editField(id, text: "invented address", saved: original)
        model.choose(.general)
        try await eventually { !model.busy && model.pane == .general }
        model.choose(.libraries)
        try await eventually { !model.busy && model.pane == .libraries }
        XCTAssertEqual(model.drafts[id], "invented address")
        XCTAssertNotNil(model.draftErrors[id])
        model.submitDraft(id)
        try await eventually { !model.busy && model.problem != nil }
        XCTAssertEqual(model.screen?.working, false)
        XCTAssertEqual(model.drafts[id], "invented address")
        model.editField(id, text: "earlier@example.org", saved: original)
        model.submitDraft(id)
        model.editField(id, text: "middle@example.org", saved: original)
        try await eventually { !model.busy }
        XCTAssertEqual(model.drafts[id], "middle@example.org")
        model.submitDraft(id)
        model.editField(id, text: "latest@example.org", saved: "earlier@example.org")
        model.submitDraft(id)
        try await eventually { !model.busy }
        XCTAssertNil(model.drafts[id])
        XCTAssertNil(model.draftErrors[id])
        XCTAssertEqual(model.saved?.rowStates?.first { $0.row == .unpaywallEmail }?.text, "latest@example.org")
    }

    func testLatestEngineSearchLeadsToItsSetting() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client()) { _ in }
        model.query = "paste"
        XCTAssertTrue(model.revealHighlighted())
        model.query = "density"
        XCTAssertFalse(model.acceptWhenReady)
        XCTAssertTrue(model.revealHighlighted())
        try await eventually { !model.searching }
        XCTAssertEqual(model.matches.first?.id, .density)
        try await eventually { !model.busy && model.screen != nil }
        XCTAssertEqual(model.pane, model.matches.first?.pane)
        XCTAssertEqual(model.pane, .picker)
        XCTAssertEqual(model.screen?.body.first?.rows.first?.parts.first, .native(slot: .sample))
        XCTAssertEqual(model.revealed?.row, .density)
        XCTAssertEqual(model.query, "density")

        let rows = try XCTUnwrap(model.screen?.body.flatMap(\.rows))
        let key = try XCTUnwrap(rows.first { $0.origin == .rowCitekey })
        guard case let .switch(_, id, on) = key.parts.first else { return XCTFail("Missing key switch") }
        model.turn(.set(id: id, on: !on))
        try await eventually { !model.busy && model.saved?.preferences.rowCitekey == !on }
        XCTAssertEqual(model.saved?.appearanceSample.fullByline.contains("okafor2019"), !on)
    }

    func testTheCopyReceiptReplyControlsCopiedTextAvailability() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let model = SettingsModel(engine: engine) { _ in }
        model.choose(.citing)
        try await eventually { !model.busy }
        for on in [false, true] {
            let rows = try XCTUnwrap(model.screen?.body.flatMap(\.rows))
            let toggle = try XCTUnwrap(rows.first { $0.origin == .showCopyReceipt })
            guard case let .switch(_, id, _) = toggle.parts.first else { return XCTFail("Missing switch") }
            model.turn(.set(id: id, on: on))
            try await eventually { !model.busy && model.saved?.preferences.showCopyReceipt == on }
            XCTAssertEqual(model.screen?.body.flatMap(\.rows).first { $0.origin == .showCopiedText }?.disabled, !on)
        }
    }

    func testResetAndStalePressUseTheScreenThatOfferedThem() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.density, .string("small"))
        var changes = 0
        let model = SettingsModel(engine: engine) { _ in changes += 1 }
        model.choose(.picker)
        try await eventually { !model.busy }
        let screen = try XCTUnwrap(model.screen)
        let line = try XCTUnwrap(screen.body.flatMap(\.rows).first { $0.origin == .density })
        guard case let .button(id, _, _) = line.reset else { return XCTFail("Missing reset") }
        model.turn(.press(id: id, screen: screen.number))
        model.turn(.press(id: id, screen: screen.number))
        try await eventually { !model.busy }
        XCTAssertEqual(changes, 1)
        XCTAssertNil(model.screen?.body.flatMap(\.rows).first { $0.origin == .density }?.reset)
        model.choose(.about, detail: .aboutLinks)
        try await eventually { !model.busy && model.screen?.back == true }
        model.turn(.back(screen: try XCTUnwrap(model.screen?.number)))
        try await eventually { !model.busy && model.screen?.back == false }
        XCTAssertEqual(model.pane, .about)
    }

    func testOutsideChangeKeepsTheFieldEditorAndSelection() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.onlineActions, .boolean(true))
        let libraries = LibrarySources()
        let model = SettingsModel(engine: engine.separateConnection(), libraries: libraries, pasteAccess: { true }) { _ in }
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let host = NSHostingController(rootView: SettingsRoot(model: model, shortcuts: shortcuts,
            loginItem: LoginItem(), libraries: libraries, aiAdditions: nil))
        let window = NSWindow(contentViewController: host)
        window.isReleasedWhenClosed = false
        model.hostWindow = window
        window.setContentSize(NSSize(width: CGFloat(LayoutTokens.settingsWidth), height: CGFloat(LayoutTokens.settingsHeight)))
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        model.choose(.libraries, reveal: .unpaywallEmail)
        try await eventually { !model.busy && (window.firstResponder as? NSTextView)?.isFieldEditor == true }
        let editor = try XCTUnwrap(window.firstResponder as? NSTextView)
        let draft = "draft@example.org"
        editor.insertText(draft, replacementRange: NSRange(location: 0, length: editor.string.utf16.count))
        let range = NSRange(location: 1, length: 3)
        editor.setSelectedRange(range)
        let changed = try await engine.changeSettings(.enter(entry: .unpaywallEmail, text: "outside@example.org"))
        model.settingsChanged(changed)
        try await eventually { !model.busy && model.saved?.rowStates?.first { $0.row == .unpaywallEmail }?.text == "outside@example.org" }
        await Task.yield()
        XCTAssertTrue(window.firstResponder === editor)
        XCTAssertEqual(editor.string, draft)
        XCTAssertEqual(editor.selectedRange(), range)
        withExtendedLifetime(fixture) {}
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
                settings.reviewTextSize != nil && window.title == settings.pageTitle && settings.pane == .general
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
                window.title == settings.pageTitle && settings.pane == .citing && !field.hasFocus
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
        _ = try await client.changeSettings(.enter(entry: .exportSettings(replace: false), text: file.path))
        _ = try await client.setPreference(.density, .string("medium"))
        let model = SettingsModel(engine: client) { _ in }

        model.apply(.enter(entry: .importSettings, text: file.path))
        try await eventually { !model.busy && model.resetUndo != nil }
        XCTAssertEqual(model.saved?.preferences.density, .small)
        model.undoReset()
        try await eventually { !model.busy && model.saved?.preferences.density == .medium }
        XCTAssertNil(model.resetUndo)

        model.apply(.enter(entry: .importSettings, text: file.path))
        try await eventually { !model.busy && model.resetUndo != nil }
        let undo = try XCTUnwrap(model.resetUndo)
        _ = try await client.setPreference(.textSize, .string("larger"))
        do {
            _ = try await client.changeSettings(.undoReset(token: undo.token))
            XCTFail("Undo must not overwrite a portable change made after import.")
        } catch {
            let latest = try await client.readSettings()
            XCTAssertEqual(latest.preferences.textSize, .larger)
            XCTAssertEqual(latest.preferences.density, .small)
        }
    }
}

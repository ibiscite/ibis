import AppKit
import Carbon
import CIbisNative
import CoreGraphics
import XCTest
@testable import IbisNative

final class PickerTests: XCTestCase {
    @MainActor
    func testResultRowSpeaksAvailableDatesAfterTheByline() {
        for date in [nil, "read 2025-03-04"] as [String?] {
            let row = PickerRow(authorCount: 2, authors: ["Jon Aster", "Lena Brook"],
                                bylines: ["Jon Aster, Lena Brook · Estuary Institute", "Aster, Brook"],
                                citationKey: "aster-report", cite: "fixture", dateText: date, firstAuthor: "Aster",
                                fullByline: "Jon Aster, Lena Brook · Estuary Institute",
                                id: ItemRef(key: "aster-report", library: "fixture"), itemType: "report",
                                journal: "Estuary Institute", kind: .report, kindLabel: "Report",
                                matchReasons: ["Matches the title"], title: "Invented estuary report", year: nil)
            let view = ResultRow(row: row, highlighted: true, emphasized: true, added: true,
                                 note: nil, number: 1, density: .compact, grid: PickerGrid(s: 1.5))
            let byline = ["Invented estuary report", "Jon Aster", "Lena Brook", "Estuary Institute", "Matches the title"]
            let tail = [PickerWords.text(.cited), "Report", "aster-report"]
            XCTAssertEqual(view.spokenLabel, (byline + [date].compactMap { $0 } + tail).joined(separator: ", "))
        }
    }

    @MainActor
    func testOpeningShortcutPreservesIntentAndRejectsPickerCommands() throws {
        let logical = try OpeningShortcut.parse("Cmd+Option+Shift+Y")
        let physical = try OpeningShortcut.parse("Cmd+Option+Shift+KeyY")
        XCTAssertEqual(logical.savedValue, "Alt+Shift+Command+Y")
        XCTAssertEqual(physical.savedValue, "Alt+Shift+Command+KeyY")
        XCTAssertNotEqual(logical, physical)
        for (input, expected) in [("Shift+Y", ShortcutRefusal.needsModifier),
                                  ("Command+Q", .reserved), ("Option+Enter", .reserved),
                                  ("Control+Unknown", .invalid)] {
            XCTAssertThrowsError(try OpeningShortcut.parse(input)) { XCTAssertEqual($0 as? ShortcutRefusal, expected) }
        }
    }

    @MainActor
    func testHotKeyKeptUntilReplacementIsCommitted() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let hotKey = HotKey {}
        let first = try OpeningShortcut.parse("Control+Alt+Shift+Command+F18")
        let next = try OpeningShortcut.parse("Control+Alt+Shift+Command+F19")
        guard hotKey.register(first) else { throw XCTSkip("The fixture shortcut is already in use.") }
        XCTAssertTrue(hotKey.reserve(next))
        XCTAssertEqual(hotKey.registered, first)
        hotKey.discardReservation()
        XCTAssertEqual(hotKey.registered, first)
        XCTAssertTrue(hotKey.reserve(next))
        hotKey.commitReservation()
        XCTAssertEqual(hotKey.registered, next)
    }

    @MainActor
    func testSettingsRecorderCancelsAndSavesItsAcceptedShortcut() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(), defaults: TestDefaults()) { _ in }
        let window = try XCTUnwrap(settings.window)
        let flags: NSEvent.ModifierFlags = [.control, .option, .shift, .command]
        let old = try OpeningShortcut.parse("Control+Alt+Shift+Command+F18")
        let writ = try await engine.setShortcut(old.savedValue)
        shortcuts.restore(writ.shortcut)
        guard shortcuts.active == old else { throw XCTSkip("The fixture shortcut is already in use.") }

        shortcuts.beginRecording()
        try send("\u{1b}", key: UInt16(kVK_Escape), to: window)
        XCTAssertFalse(shortcuts.recording)
        XCTAssertEqual(shortcuts.active, old)

        shortcuts.beginRecording()
        let quit = try keyEvent("q", key: UInt16(kVK_ANSI_Q), flags: [.command], to: window)
        XCTAssertTrue(window.performKeyEquivalent(with: quit))
        XCTAssertEqual(shortcuts.issue, .shortcutReserved)
        XCTAssertEqual(shortcuts.active, old)

        shortcuts.beginRecording()
        let f19 = try XCTUnwrap(UnicodeScalar(NSF19FunctionKey))
        try send(String(f19), key: UInt16(kVK_F19), flags: flags, to: window)
        try await eventually { !shortcuts.saving }
        let saved = try await fixture.client().readSettings()
        XCTAssertEqual(saved.shortcut, "Control+Alt+Shift+Command+F19")
        XCTAssertEqual(shortcuts.active?.savedValue, saved.shortcut)
    }

    @MainActor
    func testPickerShowsWhatReturnWillDoForTheCapturedTarget() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let partial = fixture.root.appendingPathComponent("PartlyReadable.csv")
        try Data("""
        type,title,author,issued
        book,A good invented row,"Doe, Jane",2026
        book,One cell too many,"Doe, Jane",2026,extra
        """.utf8).write(to: partial)
        for (decision, reason) in [
            (IbisCopyOnly, PickerWord.pasteCopyOnly),
            (IbisSecureField, .pasteSecureField),
            (IbisAccessibilityRequired, .pasteAccessibilityRequired),
        ] {
            let library = decision == IbisCopyOnly ? partial : fixture.library
            let store = PickerStore(engine: fixture.client(), file: library) { pid, _, _ in
                XCTAssertEqual(pid, 42)
                return decision
            }
            store.present(app: "com.apple.Preview", name: "Preview", pid: 42)
            try await eventually { store.libraryReady && store.settled }
            store.useFormatOnce("apa")
            store.type("invented")
            try await eventually { store.canRun(.deliver) && store.settled }
            XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
            if decision == IbisCopyOnly {
                XCTAssertTrue(store.state?.status.contains { $0.kind == .library } == true)
            }
            XCTAssertEqual(store.engineNotice?.text, PickerWords.text(reason))
            store.dismiss()
        }

        let store = PickerStore(engine: fixture.client(), file: fixture.library) { _, _, _ in IbisPasted }
        store.present(app: fixture.opening.app, name: "TextEdit", pid: 42)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("north")
        store.add()
        store.type("bridges")
        store.add()
        try await eventually { store.settled && store.added.count == 2 && store.canRun(.deliver) }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "TextEdit"))
        let settledCitation = store.state?.preview?.text
        store.pasteTargetActivated(43)
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
        try await eventually { store.settled }
        XCTAssertEqual(store.engineNotice?.text, PickerWords.text(.pasteTargetChanged))
        XCTAssertEqual(store.state?.preview?.text, settledCitation)
        XCTAssertTrue(PickerPasteFeedback.copied(IbisTargetChanged).contains(PickerWords.text(.pasteTargetChanged)))
        XCTAssertEqual(PickerPasteFeedback.decisionAtReturn(shown: IbisSecureInput, current: IbisPasted), IbisSecureInput)
        XCTAssertEqual(PickerPasteFeedback.decisionAtReturn(shown: IbisPasted, current: IbisTargetChanged), IbisTargetChanged)
        XCTAssertEqual(PickerPasteFeedback.decisionAtReturn(shown: IbisPasted, current: IbisPasted), IbisPasted)
    }

    @MainActor
    func testPickerResumesAfterLosingFocusAndStartsOverFromTheMenu() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("see north 12")
        store.add()
        store.type("invented")
        store.move(1)
        // Losing focus can race the engine's replies. Reopen before they finish.
        panel.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification, object: panel))
        XCTAssertFalse(panel.pickerIsOpen)
        panel.summon()
        try await eventually { store.settled && store.resumed != nil }
        XCTAssertEqual(store.query, "invented")
        XCTAssertEqual(store.added.first?.note, "p. 12")
        XCTAssertEqual(store.added.first?.details.prefix, "see")
        XCTAssertEqual(store.highlight, store.rows.last?.id)
        // Start Over has no key: ⌘⌫ stays the text field's own.
        XCTAssertNil(store.matchingAction("\u{7f}", modifiers: [.command]))
        XCTAssertTrue(store.run(.startOver))
        try await eventually { store.settled && store.resumed == nil }
        XCTAssertTrue(store.query.isEmpty)
        XCTAssertTrue(store.added.isEmpty)
        panel.dismiss()
        panel.summon()
        try await eventually { store.settled }
        XCTAssertNil(store.resumed)
    }

    @MainActor
    func testTypedPagesAndDetailsStayWithTheirReference() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.canRun(.deliver) && store.settled }
        store.useFormatOnce("apa")
        let first = try XCTUnwrap(store.highlight)
        store.move(1)
        try await eventually { store.settled && store.highlight != first }
        let second = try XCTUnwrap(store.highlight)

        // What is typed around a search becomes the highlighted reference's page and prefix.
        store.type("see north 12")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(store.citation.first?.details.prefix, "see")
        XCTAssertEqual(store.citation.first?.note, "p. 12")
        XCTAssertNotNil(store.state?.readsAs)
        XCTAssertTrue(store.state?.preview?.text.contains("12") == true)

        // Tab adds it and clears the field; the citation stays while browsing.
        store.add()
        XCTAssertEqual(store.query, "")
        try await eventually { store.settled && store.added.count == 1 }
        let ticket = store.state?.preview?.ticket
        store.type("invented nonexistent result")
        try await eventually { store.settled && store.rows.isEmpty }
        XCTAssertEqual(store.added.count, 1)
        XCTAssertEqual(store.state?.preview?.ticket, ticket)
        XCTAssertTrue(store.escape())
        try await eventually { store.settled && store.query.isEmpty }

        // Details edit one reference; a second added one keeps its own.
        let added = try XCTUnwrap(store.added.first)
        store.changeDetails(added.row.id, to: added.details.with(suffix: " under glass"))
        try await eventually { store.settled && store.state?.preview?.text.contains("under glass") == true }
        store.toggle(added.row.id == second ? first : second)
        try await eventually { store.settled && store.added.count == 2 }
        XCTAssertEqual(store.entry(added.row.id)?.details.suffix, " under glass")
        XCTAssertTrue(store.deleteInEmptyField())
        try await eventually { store.settled && store.added.count == 1 }
        store.undo()
        try await eventually { store.settled && store.added.count == 2 }
    }

    @MainActor
    func testOpeningWithoutLibraryAndSwitchingSourcesPreservesSearch() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let store = PickerStore(engine: engine)
        var choseLibrary = false
        let panel = PickerPanel(store: store, chooseLibrary: { _ in choseLibrary = true }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.catalog != nil }
        XCTAssertFalse(store.libraryReady)
        XCTAssertEqual(store.catalog?.libraries.isEmpty ?? true, true)
        // With no footer, Shift-Tab leaves the keyboard in search.
        let search = try XCTUnwrap(panel.searchField)
        try await panel.waitForFocus("search has the keyboard without a library") { search.hasFocus }
        try send("\u{19}", key: UInt16(kVK_Tab), flags: [.shift], to: panel)
        XCTAssertTrue(search.hasFocus)
        XCTAssertNil(panel.keyboardFocus?.wrappedValue)
        // Return can now lead with practice. The library command works with
        // or without a detected Zotero source.
        try send("O", key: UInt16(kVK_ANSI_O), flags: [.command, .shift], to: panel)
        XCTAssertTrue(choseLibrary)
        _ = try await engine.chooseLibrary(fixture.library)
        store.useSavedLibrary()
        try await eventually { store.canRun(.deliver) && store.rows.count == 2 }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 }
        // Tab moves the keyboard to the next control and adds nothing.
        try await panel.waitForFocus("search has the keyboard with results") { search.hasFocus }
        try send("\t", key: UInt16(kVK_Tab), flags: [], to: panel)
        try await eventually { panel.keyboardFocus?.wrappedValue == .format }
        XCTAssertTrue(store.added.isEmpty)
        XCTAssertEqual(store.query, "invented")
        panel.keyboardFocus?.wrappedValue = nil
        store.add()
        try await eventually { store.settled && store.added.count == 1 }

        let replacement = fixture.root.appendingPathComponent("Replacement.csljson")
        try Data("""
        [{"id":"replacement","citation-key":"invented-replacement","type":"book",
          "title":"Invented replacement","author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}}]
        """.utf8).write(to: replacement)
        store.type("invented")
        try await eventually { store.settled }
        _ = try await engine.chooseLibrary(replacement)
        store.useSavedLibrary()
        try await eventually { store.settled && store.rows.count == 1 }
        XCTAssertEqual(store.query, "invented", "A new library keeps the search")
        XCTAssertTrue(store.added.isEmpty, "and starts a new citation.")
        XCTAssertTrue(store.canRun(.deliver), store.state?.preview?.problem?.text ?? "The new citation should be ready.")
    }

    @MainActor
    func testEarlyReturnRunsOnceAndOnlyForTheQueryItWasPressedOn() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        // Return while the library opens, then new input before it settles: the press is dropped.
        store.deliver()
        XCTAssertTrue(store.returnPending)
        store.type("zzqxv")
        XCTAssertFalse(store.returnPending)
        try await eventually { store.settled && store.catalog != nil }
        // A refused query does not resubmit, and a later search is not delivered by the earlier press.
        store.deliver()
        XCTAssertFalse(store.returnPending)
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertFalse(store.isDelivering)
        XCTAssertFalse(store.returnPending)
    }

    @MainActor
    func testEarlyReturnDeliversOnlyTheBestOrAShownRow() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var writes = 0
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            writes += 1
            return 1
        }, nativePasteDecision: { _, _, _ in IbisCopied })
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        // The engine's unambiguous best match is delivered as soon as it settles.
        store.type("lanterns")
        store.deliver()
        XCTAssertTrue(store.returnPending)
        try await eventually { writes == 1 && !store.isDelivering }
        // A typo match, a closest match or two equal matches: the settled results stay up
        // and nothing is delivered.
        for query in ["lanterms", "lanterns zzqxv", "invented"] {
            store.type(query)
            store.deliver()
            XCTAssertTrue(store.returnPending, query)
            try await eventually { store.settled && !store.returnPending }
            XCTAssertEqual(store.state?.citationDecided, false, query)
            XCTAssertFalse(store.rows.isEmpty, query)
            XCTAssertFalse(store.isDelivering, query)
            XCTAssertEqual(writes, 1, query)
        }
        // Return pressed on those results, now shown, delivers the highlighted row even while
        // another reply is pending.
        store.send(.keepOrder(on: true))
        store.deliver()
        XCTAssertTrue(store.returnPending)
        try await eventually { writes == 2 && !store.isDelivering }
    }

    @MainActor
    func testAPageCorrectedBeforeItsReplyKeepsTheCorrection() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && !store.rows.isEmpty }
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let item = try XCTUnwrap(store.added.first?.row.id)
        store.changeLocator(item, value: "1")
        try await eventually { store.settled && store.entry(item)?.details.locator?.value == "1" }
        // "2" is typed, then deleted, before its reply: the field and the citation stay on "1".
        store.changeLocator(item, value: "12")
        store.changeLocator(item, value: "1")
        XCTAssertEqual(store.details(for: item).locator?.value, "1")
        try await eventually { store.settled }
        XCTAssertEqual(store.entry(item)?.details.locator?.value, "1")
        XCTAssertEqual(store.details(for: item).locator?.value, "1")
    }

    @MainActor
    func testALocatorKindChosenOnABlankValueWaitsForTheValue() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && !store.rows.isEmpty }
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let item = try XCTUnwrap(store.added.first?.row.id)
        store.chooseLocatorKind(item, .chapter)
        XCTAssertTrue(store.settled, "A kind with no value sends nothing.")
        XCTAssertEqual(store.locatorKind(for: item), .chapter)
        store.changeLocator(item, value: "3")
        try await eventually { store.settled && store.entry(item)?.details.locator?.term == .chapter }
        XCTAssertEqual(store.entry(item)?.details.locator?.value, "3")
    }

    @MainActor
    func testOneTimeFormatStaysWithTheDraftUntilStartOver() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.canRun(.deliver) && store.settled }
        let initial = store.state?.format
        store.type("north 417")
        try await eventually { store.settled }
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        store.useFormatOnce("pandoc")
        try await eventually { store.settled && store.state?.format == "pandoc" }
        XCTAssertEqual(store.state?.formatHeld, true)
        XCTAssertEqual(store.added.first?.note, "p. 417")
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit") { (nil, "unrelated invented text") }
        try await eventually { store.settled && store.resumed != nil }
        XCTAssertTrue(store.query.isEmpty, "the app selection cannot replace the resumed search")
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
        XCTAssertEqual(store.state?.format, "pandoc")
        XCTAssertEqual(store.state?.formatHeld, true)
        XCTAssertEqual(store.added.first?.note, "p. 417")
        store.startOver()
        try await eventually { store.settled && store.resumed == nil }
        XCTAssertEqual(store.state?.format, initial)
        XCTAssertEqual(store.state?.formatHeld, false)
        XCTAssertTrue(store.added.isEmpty)
    }

    @MainActor
    func testSelectionSeedIsReplaceableAndAnEarlyQueryPreservesUnshownText() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library) { _, _, preserving in
            preserving ? IbisSelectionNotShown : IbisPasted
        }
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        let seed = "North Quay"
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed) }
        let search = try XCTUnwrap(panel.searchField)
        try await eventually {
            store.settled && store.query == seed && search.currentEditor()?.selectedRange.length == seed.utf16.count
        }
        try send("b", key: 11, to: panel)
        try await eventually { store.settled && store.query == "b" && !store.selectionSeed }
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        try await eventually { store.settled && store.query == "b" }
        store.startOver()
        try await eventually { store.settled && store.query.isEmpty }

        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed) }
        try await eventually { store.settled && store.query == seed }
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        try await eventually { store.settled && store.query.isEmpty }

        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed) }
        store.type("bridges")
        try await eventually { store.settled && store.query == "bridges" && store.canRun(.deliver) }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
    }

    @MainActor
    func testAnAddRightAfterAMoveAddsTheRowMovedTo() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        defer { store.dismiss() }
        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.rows.count > 1 }
        let second = store.rows[1].id
        // ↓ then ⇧↩ before the engine answers the move.
        store.move(1)
        store.add()
        try await eventually { store.settled && !store.added.isEmpty }
        XCTAssertEqual(store.added.map(\.row.id), [second])
    }
}

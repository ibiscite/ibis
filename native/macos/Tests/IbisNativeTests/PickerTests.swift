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
                                matchReasons: ["Matches the title"], searchRow: nil, title: "Invented estuary report", year: nil)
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
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _, _ in }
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
    func testPickerResumesAfterLosingFocusAndStartsOverFromActions() async throws {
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
        // Start Over has no key; Actions runs it.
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

        // Adding clears the field; the citation stays while browsing.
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
        try send("o", key: UInt16(kVK_ANSI_O), flags: [.command], to: panel)
        XCTAssertTrue(choseLibrary)
        _ = try await engine.chooseLibrary(fixture.library)
        store.useSavedLibrary()
        try await eventually { store.canRun(.deliver) && store.rows.count == 2 }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 }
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
    func testLibraryChoicePreviewsCancelsAndCompletesTheOriginalReturn() async throws {
        guard CGMainDisplayID() != 0, CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to host an AppKit panel.")
        }
        _ = NSApplication.shared
        let fixture = try Self.groupedLibrary()
        try fixture.identifyDaemon()
        var writes: [String] = []
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: {
            writes.append($0.text)
            return 1
        }, nativePasteDecision: { _, _, _ in IbisCopyOnly })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "Invented Editor", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.useFormatOnce("apa")
        store.type("marsh lanterns")
        try await eventually { store.settled && store.rows.count == 1 && store.canRun(.deliver) }

        // The source mark can reveal the alternatives even in a formatted-text preset.
        let row = try XCTUnwrap(store.rows.first)
        let original = try XCTUnwrap(store.state?.preview?.text)
        XCTAssertEqual(row.searchRow?.candidates.count, 2)
        store.chooseCitationLibrary(for: row)
        try await eventually { store.settled && store.libraryChooser != nil }
        XCTAssertNil(store.libraryChooser?.selected)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await eventually { store.settled && store.libraryChooser == nil && store.state?.preview?.text == original }
        XCTAssertEqual(store.query, "marsh lanterns")

        store.chooseCitationLibrary(for: row)
        try await eventually { store.settled && store.libraryChooser != nil }
        let formatted = try XCTUnwrap(store.libraryChooser?.choice.candidates)
        let otherIndex = try XCTUnwrap(formatted.firstIndex(where: { $0.text != original }))
        let otherOutput = try XCTUnwrap(formatted[otherIndex].text)
        for _ in 0...otherIndex { try send("\u{f701}", key: UInt16(kVK_DownArrow), to: panel) }
        try send("\r", key: UInt16(kVK_Return), to: panel)
        try await eventually { store.settled && store.libraryChooser == nil && store.state?.preview?.text == otherOutput }
        XCTAssertTrue(writes.isEmpty)

        store.useFormatOnce("pandoc")
        try await eventually { store.settled && store.needsLibraryChoice }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.chooseLibrary))
        try send("\r", key: UInt16(kVK_Return), to: panel)
        let choice = try XCTUnwrap(store.libraryChooser?.choice)
        XCTAssertEqual(Set(choice.candidates.compactMap(\.text)), ["[@vale2021]", "[@ValeMarsh21]"])
        XCTAssertNil(store.libraryChooser?.selected)
        try send("\r", key: UInt16(kVK_Return), to: panel)
        XCTAssertNil(store.libraryChooser?.selected)
        XCTAssertTrue(writes.isEmpty)
        try send("\u{f700}", key: UInt16(kVK_UpArrow), to: panel)
        XCTAssertEqual(store.libraryChooser?.selected, choice.candidates.last?.candidate.recordId)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await eventually { store.settled && store.libraryChooser == nil }
        XCTAssertEqual(store.rows.first?.id, row.id)

        try send("\r", key: UInt16(kVK_Return), to: panel)
        XCTAssertNil(store.libraryChooser?.selected)
        try send("\u{f701}", key: UInt16(kVK_DownArrow), to: panel)
        XCTAssertEqual(store.libraryChooser?.selected, choice.candidates.first?.candidate.recordId)
        try send("\r", key: UInt16(kVK_Return), to: panel)
        try await eventually { !store.isDelivering && writes.count == 1 }
        XCTAssertEqual(writes.first, choice.candidates.first?.text)
    }

    @MainActor
    func testChangedProjectBibliographyRedrawsAndAsksAgain() async throws {
        let fixture = try Self.groupedLibrary()
        let project = fixture.root.appendingPathComponent("Invented Article.bib")
        func record(_ key: String) -> String {
            "@book{\(key), title={Invented marsh lanterns}, year={2021}, doi={10.1234/vale}}"
        }
        try Data(record("vale2021").utf8).write(to: project)
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                               withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: [
            "schema_version": 2,
            "writings": [["name": "Invented Article", "format": "pandoc", "bibliography": project.path]],
            "writing_apps": ["macos:com.apple.textedit": "Invented Article"]
        ]).write(to: fixture.settings)
        try fixture.identifyDaemon()
        var writes: [String] = []
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: {
            writes.append($0.text)
            return 1
        }, nativePasteDecision: { _, _, _ in IbisCopyOnly })
        store.present(app: fixture.opening.app, name: "Invented Editor")
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        XCTAssertEqual(store.formatScope?.project, "Invented Article")
        store.type("marsh lanterns")
        try await eventually { store.settled && store.state?.preview?.text == "[@vale2021]" }
        try Data([record("vale2021"), record("ValeMarsh21")].joined(separator: "\n").utf8).write(to: project)
        store.deliver()
        try await eventually { !store.isDelivering && store.libraryChooser != nil }
        let choice = try XCTUnwrap(store.libraryChooser?.choice)
        XCTAssertNil(store.clientProblem)
        XCTAssertNil(store.libraryChooser?.selected)
        XCTAssertTrue(writes.isEmpty)

        try Data(record("ValeMarsh21").utf8).write(to: project)
        store.moveLibraryChoice(1)
        store.confirmLibraryChoice()
        try await eventually { store.settled && store.libraryChooser?.choice.revision != choice.revision }
        XCTAssertNotNil(store.libraryChooser)
        XCTAssertNil(store.libraryChooser?.selected)
        XCTAssertNil(store.clientProblem)
        XCTAssertTrue(writes.isEmpty)
        store.cancelLibraryChooser()
        try await eventually { store.settled && store.state?.preview?.text == "[@ValeMarsh21]" }
        XCTAssertTrue(writes.isEmpty)

        // A passive redraw can resolve the choice before its queued confirmation reaches the engine.
        try Data([record("vale2021"), record("ValeMarsh21")].joined(separator: "\n").utf8).write(to: project)
        store.type("invented marsh lanterns")
        try await eventually { store.settled && store.needsLibraryChoice }
        store.deliver()
        XCTAssertNotNil(store.libraryChooser)
        store.moveLibraryChoice(1)
        try Data(record("vale2021").utf8).write(to: project)
        store.changeSize(10)
        store.confirmLibraryChoice()
        try await eventually {
            store.settled && store.libraryChooser == nil && store.state?.preview?.text == "[@vale2021]"
        }
        XCTAssertNil(store.clientProblem)
        XCTAssertTrue(writes.isEmpty)
    }

    private static func groupedLibrary() throws -> Fixture {
        let fixture = try Fixture()
        try Data("""
        [
          {"id":"first","type":"book","title":"Invented marsh lanterns","author":[{"family":"Vale"}],
           "citation-key":"vale2021","DOI":"10.1234/vale","issued":{"date-parts":[[2021]]}},
          {"id":"second","type":"book","title":"Invented marsh lanterns","author":[{"family":"Marsh"}],
           "citation-key":"ValeMarsh21","DOI":"10.1234/vale","issued":{"date-parts":[[2021]]}}
        ]
        """.utf8).write(to: fixture.library)
        return fixture
    }

    @MainActor
    func testNonactivatingPanelTakesSearchAndArrowKeys() async throws {
        guard CGMainDisplayID() != 0, CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to host an AppKit panel.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        var records = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: fixture.library)) as? [[String: Any]])
        for index in 0..<14 {
            records.append(["id": "invented-window-\(index)", "type": "book", "title": "Invented window \(index)"])
        }
        try JSONSerialization.data(withJSONObject: records).write(to: fixture.library)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        let owner = NSWorkspace.shared.menuBarOwningApplication?.processIdentifier
        panel.summon()
        defer { panel.dismiss() }
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        XCTAssertFalse(panel.styleMask.contains(.resizable))
        XCTAssertTrue(panel.canBecomeKey)
        XCTAssertFalse(panel.canBecomeMain)
        XCTAssertEqual(NSWorkspace.shared.menuBarOwningApplication?.processIdentifier, owner)
        try await panel.waitForFocus("search takes the keyboard when the panel opens") {
            panel.isVisible && panel.searchField?.hasFocus == true
        }
        store.type("invented")
        try await eventually { store.settled && store.canRun(.deliver) && store.rows.count == 16 }
        let search = try XCTUnwrap(panel.searchField)
        XCTAssertTrue(search.hasFocus)
        XCTAssertEqual(search.accessibilityLabel(), "Search references")
        func expectedHeight() -> CGFloat {
            let content = store.height(PickerGrid(s: store.scale))
            let limit = panel.screen.map { $0.visibleFrame.height * 0.8 } ?? content
            return min(content, limit)
        }
        func checkHeight() async throws {
            try await eventually(details: "Frame \(panel.frame.height) pt, expected \(expectedHeight()) pt, "
                                 + "visible screen \(panel.screen?.visibleFrame.height ?? 0) pt.") {
                abs(panel.frame.height - expectedHeight()) < 1
            }
        }
        try await checkHeight()

        // Down moves the highlight; Shift-Return adds it and search keeps the keyboard.
        let first = store.highlight
        try send("\u{f701}", key: 125, to: panel) // Down
        try await eventually { store.settled && store.highlight != first }
        let added = try XCTUnwrap(store.highlight)
        try send("\r", key: 36, flags: [.shift], to: panel)
        try await eventually { store.settled && store.added.map(\.row.id) == [added] }
        XCTAssertTrue(search.hasFocus)

        // ⌘I opens the page popover for the citation; Escape closes it.
        try send("i", key: 34, flags: [.command], to: panel)
        XCTAssertEqual(store.editing, added)
        try send("\u{1b}", key: 53, to: panel)
        XCTAssertNil(store.editing)

        // Delete in an empty field takes back the last added reference.
        try send("\u{1b}", key: 53, to: panel)
        try await eventually { store.settled && store.query.isEmpty }
        try send("\u{7f}", key: 51, to: panel)
        try await eventually { store.settled && store.added.isEmpty }
        XCTAssertEqual(store.engineNotice?.kind, .removal, "The notice says what left and how to undo it.")

        for _ in 0..<10 {
            try send("=", key: 24, flags: [.command], to: panel)
        }
        XCTAssertEqual(store.scale, 2)
        try await eventually { panel.frame.width > 700 }
        let screen = try XCTUnwrap(panel.screen)
        XCTAssertTrue(screen.visibleFrame.insetBy(dx: -1, dy: -1).contains(panel.frame))

        store.type("invented")
        try await eventually { store.settled && store.rows.count == 16 }
        try await checkHeight()
        store.showNumbers(true)
        let layout = store.resultsLayout
        let target = try XCTUnwrap(layout.visibleRows.first)
        XCTAssertEqual(layout.number(for: target), 1)
        XCTAssertTrue(store.selectNumber(1))
        try await eventually { store.settled && store.highlight == target }

        try send("\u{1b}", key: 53, to: panel) // Clears the field.
        try send("\u{1b}", key: 53, to: panel) // Closes the picker.
        try await eventually { !panel.isVisible }
    }

    @MainActor
    func testDensePickerFitsShortDisplayAndRevealsArrowSelection() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to lay out an AppKit panel.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let records: [[String: Any]] = (0..<24).map { index in
            [
                "id": "invented-\(index)", "citation-key": "invented\(index)", "type": "article-journal",
                "title": "Invented reference \(index)", "container-title": "Invented Journal",
                "author": [["family": "Vale", "given": "Mira"], ["family": "Lin", "given": "Jo"]],
                "issued": ["date-parts": [[2024]]],
            ]
        }
        try JSONSerialization.data(withJSONObject: records).write(to: fixture.library)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.density, .choice(Density.compact))
        _ = try await engine.setPreference(.largerText, .boolean(true))
        let store = PickerStore(engine: engine, file: fixture.library)
        store.pinnedDestination = ("Invented Writer", nil, IbisCopyOnly)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        defer { store.dismiss() }
        store.present(app: "com.example.invented-writer")
        store.setOptionHeld(true)
        try await eventually { store.settled && store.scale == 1.5 }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == records.count }

        let grid = PickerGrid(s: store.scale)
        let availableHeight: CGFloat = 900 * 0.8
        XCTAssertGreaterThan(store.height(grid), availableHeight)
        panel.setContentSize(NSSize(width: grid.width, height: availableHeight))
        panel.contentView?.layoutSubtreeIfNeeded()
        panel.contentView?.displayIfNeeded()
        try await eventually { panel.searchField != nil }
        let searchField = try XCTUnwrap(panel.searchField)
        searchField.focus()
        XCTAssertTrue(searchField.hasFocus)
        XCTAssertTrue(store.optionHeld)
        XCTAssertFalse(store.hasNotice)

        // At 920 points, the eighth row just fits until the status appears.
        let numberedHeight: CGFloat = 920 * 0.8
        panel.setContentSize(NSSize(width: grid.width, height: numberedHeight))
        store.showNumbers(true)
        let eighth = store.rows[7].id
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(store.sections.first).rows.count, 8)
        let eighthBottom = grid.resultsInset + grid.heading + 8 * grid.row(store.density)
        let numbered = store.resultsLayout
        XCTAssertGreaterThan(numbered.viewport.height, eighthBottom)
        XCTAssertEqual(numbered.number(for: eighth), 8)

        store.setOptionHeld(false)
        try await eventually { store.settled }
        XCTAssertTrue(store.hasNotice)
        let clipped = store.resultsLayout
        XCTAssertEqual(numbered.viewport.height - clipped.viewport.height, grid.status, accuracy: 0.5)
        XCTAssertLessThan(clipped.viewport.height, eighthBottom - 0.5)
        XCTAssertNil(clipped.number(for: eighth))
        XCTAssertFalse(store.selectNumber(8), "A clipped row has no Command-8 action.")

        store.setOptionHeld(true)
        try await eventually { store.settled }
        XCTAssertFalse(store.hasNotice)
        XCTAssertEqual(store.resultsLayout.viewport, numbered.viewport)
        XCTAssertEqual(store.resultsLayout.number(for: eighth), 8)
        store.showNumbers(false)

        panel.setContentSize(NSSize(width: grid.width, height: availableHeight))
        let before = store.resultsLayout.viewport
        store.setOptionHeld(false)
        try await eventually { store.settled }
        let after = store.resultsLayout.viewport
        XCTAssertEqual(before.height - after.height, grid.status, accuracy: 0.5)
        XCTAssertEqual(after.minY, grid.header + 1)
        XCTAssertEqual(after.maxY + grid.status + 1 + grid.footer, availableHeight, accuracy: 0.5)

        let last = try XCTUnwrap(store.rows.last?.id)
        for _ in store.rows.dropFirst() {
            try send("\u{f701}", key: 125, to: panel)
        }
        try await eventually { store.settled && store.highlight == last }
        let bottom = store.navigationLayout
        XCTAssertTrue(bottom.visibleRows.contains(last))
        XCTAssertEqual(bottom.offset, bottom.maximumOffset - grid.resultsInset, accuracy: 0.5)

        let penultimate = try XCTUnwrap(store.rows.dropLast().last?.id)
        XCTAssertTrue(bottom.visibleRows.contains(penultimate))
        try send("\u{f700}", key: 126, to: panel)
        try await eventually { store.settled && store.highlight == penultimate }
        XCTAssertEqual(store.navigationLayout.visibleRows, bottom.visibleRows)
        XCTAssertEqual(store.navigationLayout.offset, bottom.offset, "Moving within the viewport keeps its scroll position.")

        let first = try XCTUnwrap(store.rows.first?.id)
        for _ in store.rows.dropLast(2) {
            try send("\u{f700}", key: 126, to: panel)
        }
        try await eventually { store.settled && store.highlight == first }
        let top = store.navigationLayout
        XCTAssertTrue(top.visibleRows.contains(first))
        XCTAssertEqual(top.offset, grid.resultsInset + grid.heading, accuracy: 0.5)
        XCTAssertTrue(searchField.hasFocus)

        store.type("zzqxv")
        try await eventually { store.settled && !store.showsList }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == records.count }
        XCTAssertEqual(store.navigationLayout.offset, 0, "Results start at the top after a search with no matches.")
    }

    @MainActor
    func testShiftTabMovesFromSearchToTheFooterAndEscapeReturns() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", nil, IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) && store.anchors[.actions] != nil }
        try await panel.waitForFocus("search keeps the keyboard while typing") { search.hasFocus }

        // ⌘K lists the command with the key the engine gives it.
        let footer = try XCTUnwrap(store.actionsMenu { _ in }.item(withTitle: store.title(.focusFooter)))
        XCTAssertEqual(footer.keyEquivalent, "\t")
        XCTAssertEqual(footer.keyEquivalentModifierMask, [.shift])

        func shiftTab() throws { try send("\u{19}", key: UInt16(kVK_Tab), flags: [.shift], to: panel) }
        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves from search to Actions") {
            panel.keyboardFocus?.wrappedValue == .actions && !search.hasFocus
        }
        XCTAssertEqual(store.query, "north")
        XCTAssertTrue(store.added.isEmpty)
        XCTAssertFalse(store.canRun(.focusFooter), "Only search moves to the footer.")
        let tab = try keyEvent("\t", key: UInt16(kVK_Tab), flags: [], to: panel)
        let backTab = try keyEvent("\u{19}", key: UInt16(kVK_Tab), flags: [.shift], to: panel)
        let enter = try keyEvent("\r", key: UInt16(kVK_Return), flags: [], to: panel)
        XCTAssertFalse(panel.routeKey(tab), "The focused control gets Tab for navigation.")
        XCTAssertFalse(panel.routeKey(backTab), "The focused control gets Shift-Tab for navigation.")
        XCTAssertFalse(panel.routeKey(enter), "The focused control gets Return.")

        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves back from Actions to the delivery") {
            panel.keyboardFocus?.wrappedValue == .delivery && !search.hasFocus
        }
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab moves on from the delivery to Actions") {
            panel.keyboardFocus?.wrappedValue == .actions && !search.hasFocus
        }

        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertTrue(search.hasFocus, "Escape from a footer control returns to search.")
        XCTAssertTrue(panel.pickerIsOpen)
        XCTAssertEqual(store.query, "north")
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await eventually { store.settled && store.query.isEmpty }

        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) }
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab in search moves to the first footer control") {
            panel.keyboardFocus?.wrappedValue == .format && !search.hasFocus
        }
        XCTAssertTrue(store.added.isEmpty, "Tab never adds a reference.")
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertTrue(search.hasFocus)

        try send("\r", key: UInt16(kVK_Return), flags: [.shift], to: panel)
        try await eventually { store.settled && store.added.count == 1 }
        XCTAssertTrue(search.hasFocus, "Shift-Return in search adds the highlighted reference.")

        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves to Actions after an addition") {
            panel.keyboardFocus?.wrappedValue == .actions && !search.hasFocus
        }
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertTrue(search.hasFocus)
        XCTAssertTrue(panel.pickerIsOpen)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await eventually { store.settled && store.query.isEmpty }
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertFalse(panel.pickerIsOpen)
    }

    @MainActor
    func testReloadKeepsTheFooterAndItsFocusedControl() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", nil, IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) && store.anchors[.delivery] != nil }

        let reload: [(PickerControl, () throws -> Void)] = [
            (.format, { try self.send("r", key: UInt16(kVK_ANSI_R), flags: [.command], to: panel) }),
            (.actions, {
                let menu = store.actionsMenu { store.run($0) }
                let item = try XCTUnwrap(menu.item(withTitle: PickerWords.text(.reload)))
                menu.performActionForItem(at: menu.index(of: item))
            }),
            (.delivery, {
                let problem = PickerStatus(cause: .libraryRefreshFailed, fix: .reloadLibrary, item: nil,
                                           kind: .library, subject: nil, text: "The library could not be refreshed.")
                store.actOnNotice(PickerNotice(action: .fix, actionLabel: PickerWords.text(.reload),
                                               command: .reload, dismissible: false, kind: .problem,
                                               opening: 0, prompt: nil, status: problem, text: problem.text))
            }),
        ]
        for (control, start) in reload {
            try await panel.focus(control)
            let height = panel.frame.height
            let delivery = store.deliveryTitle
            try start()
            XCTAssertTrue(store.isOpening)
            XCTAssertTrue(store.showsFooter)
            XCTAssertEqual(store.deliveryTitle, delivery)
            XCTAssertFalse(store.canRun(.reload))
            XCTAssertFalse(store.canRun(.format))
            XCTAssertFalse(store.canRun(.deliver))
            try await eventually { store.settled && store.canRun(.deliver) }
            XCTAssertEqual(panel.frame.height, height)
            XCTAssertEqual(panel.keyboardFocus?.wrappedValue, control)
            XCTAssertEqual(panel.searchField?.hasFocus, false)
            XCTAssertNotNil(store.anchors[.delivery])
        }
    }

    @MainActor
    func testSearchTakesTypingBackWhenTheFocusedFooterControlLeaves() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", nil, IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }

        // A late reply can remove or disable the focused control: no match leaves no citation to deliver.
        func typed(_ query: String) async throws {
            store.type(query)
            try await eventually { store.settled && search.stringValue == query }
        }
        for control in [PickerControl.citation, .delivery] {
            try await typed("north")
            XCTAssertTrue(store.canHoldFocus(control, focused: nil))
            try await panel.focus(control)
            try await typed("zzqx")
            XCTAssertFalse(store.canHoldFocus(control, focused: control))
            try await panel.waitForFocus("search returns when \(control) leaves") { search.hasFocus }
            try send("v", key: UInt16(kVK_ANSI_V), to: panel)
            try await eventually { store.settled && store.query == "zzqxv" }

            // The control returns without taking focus back from search.
            try await typed("north")
            try await panel.waitForFocus("search holds the keyboard after \(control) returns") {
                search.hasFocus && panel.keyboardFocus?.wrappedValue == nil
            }
            try send("e", key: UInt16(kVK_ANSI_E), to: panel)
            try await panel.waitForFocus("the key typed after \(control) returns reaches search") {
                store.settled && store.query == "northe"
            }
            try await typed("")
        }
    }

    @MainActor
    func testFocusMovedOnFromALeavingControlReturnsToSearch() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", nil, IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }

        // A move from a control that is still there is the person's Tab: focus stays.
        store.type("north")
        try await eventually { store.settled && store.canHoldFocus(.citation, focused: nil) }
        try await panel.focus(.actions)
        store.keyboardFocusMoved(from: .citation, to: .actions)
        XCTAssertEqual(panel.keyboardFocus?.wrappedValue, .actions)
        XCTAssertFalse(search.hasFocus)

        // When the focused citation leaves, SwiftUI can move focus on to Actions by itself.
        // Search takes the keyboard back.
        store.type("zzqx")
        try await eventually { store.settled && !store.canHoldFocus(.citation, focused: .citation) }
        XCTAssertEqual(panel.keyboardFocus?.wrappedValue, .actions)
        store.keyboardFocusMoved(from: .citation, to: .actions)
        try await panel.waitForFocus("search returns when focus moved on from the citation that left") {
            search.hasFocus && panel.keyboardFocus?.wrappedValue == nil
        }
        try send("v", key: UInt16(kVK_ANSI_V), to: panel)
        try await eventually { store.settled && store.query == "zzqxv" }
    }

    @MainActor
    func testNoticeActionsRestoreTypingAndReturnWithKeyboardOrMouse() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let cases: [(PickerCommand, Bool)] = [(.dismissNotice, false), (.respondToNotice, false), (.dismissNotice, true)]
        for (command, useMouse) in cases {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            var deliveries = 0
            let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
                deliveries += 1
                return 1
            })
            store.pinnedDestination = ("Invented Writer", nil, IbisPasted)
            store.performNoticeOffer = { _ in }
            store.offerNotices([.openAtLogin], completedDeliveries: 3)
            let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
            panel.pinned = ("com.example.invented-writer", "Invented Writer", NSScreen.main)
            panel.summon()
            defer { panel.dismiss() }
            try await eventually {
                store.libraryReady && store.settled && store.engineNotice?.prompt == .openAtLogin && store.anchors[.status] != nil
            }
            let search = try XCTUnwrap(panel.searchField)
            let control: PickerControl = useMouse ? .actions : .notice(command)
            try await panel.focus(control)

            if useMouse {
                let line = try XCTUnwrap(store.anchors[.status])
                let grid = PickerGrid(s: store.scale)
                let height = try XCTUnwrap(panel.contentView?.bounds.height)
                let location = NSPoint(x: line.maxX - grid.trailing - 24 * grid.s, y: height - line.midY)
                try click(at: location, in: panel)
            } else {
                try send(" ", key: UInt16(kVK_Space), to: panel)
            }
            try await panel.waitForFocus("search returns after notice action \(command), mouse click \(useMouse)") {
                store.settled && store.engineNotice?.prompt != .openAtLogin && search.hasFocus
            }

            try send("n", key: UInt16(kVK_ANSI_N), to: panel)
            try await eventually { store.query == "n" && store.settled && store.canRun(.deliver) }
            try send("\r", key: UInt16(kVK_Return), to: panel)
            try await eventually { deliveries == 1 }
        }
    }

    @MainActor
    private func send(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags = [], to window: NSWindow) throws {
        if let panel = window as? PickerPanel { FocusTrail.note("sent \(character.debugDescription)", for: panel) }
        window.sendEvent(try keyEvent(character, key: key, flags: flags, to: window))
    }

    @MainActor
    private func keyEvent(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags, to window: NSWindow) throws -> NSEvent {
        try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: character, charactersIgnoringModifiers: character,
            isARepeat: false, keyCode: key
        ))
    }
}

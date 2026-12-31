import AppKit
import Carbon
import CIbisNative
import CoreGraphics
import XCTest
@testable import IbisNative

final class PickerTests: XCTestCase {
    @MainActor
    func testAQueuedActivationCannotTurnANewWordOpeningIntoCopyOnly() {
        var focus = CitationWindow.TargetFocus()
        let before = focus.openedAt.advanced(by: .milliseconds(-1))
        let now = focus.openedAt
        let word: pid_t = 11, ibis: pid_t = 12, other: pid_t = 13
        XCTAssertFalse(focus.activated(other, at: before, target: word, ibis: ibis))
        XCTAssertFalse(focus.activated(ibis, at: before, target: word, ibis: ibis))
        XCTAssertFalse(focus.changed)
        XCTAssertFalse(focus.suspended)

        XCTAssertTrue(focus.activated(ibis, at: now, target: word, ibis: ibis))
        XCTAssertTrue(focus.suspended)
        XCTAssertTrue(focus.activated(word, at: now, target: word, ibis: ibis))
        XCTAssertFalse(focus.suspended)
        XCTAssertTrue(focus.activated(other, at: now, target: word, ibis: ibis))
        XCTAssertFalse(focus.activated(word, at: now, target: word, ibis: ibis))
        XCTAssertTrue(focus.changed)
    }

    @MainActor
    func testWordShortcutClosesUntilFocusLossThenRetakesTheBaseline() {
        var focus = CitationWindow.WordFocus()
        focus.becameKey { XCTFail("The initial offer already took the baseline") }
        XCTAssertFalse(focus.summon(key: true))
        XCTAssertTrue(focus.summon(key: false))
        focus.interrupted = true
        XCTAssertTrue(focus.summon(key: true))
        var requests = 0
        focus.becameKey { requests += 1 }
        XCTAssertEqual(requests, 1)
    }

    @MainActor
    func testPressingAgainWhileThePickerOpensDoesNotStartOver() {
        XCTAssertTrue(CitationWindow.stillOpening(true, for: .seconds(1), sameApp: true))
        XCTAssertFalse(CitationWindow.stillOpening(false, for: .seconds(1), sameApp: true))
        XCTAssertFalse(CitationWindow.stillOpening(true, for: .seconds(1), sameApp: false))
        XCTAssertFalse(CitationWindow.stillOpening(true, for: .seconds(15), sameApp: true))
    }

    @MainActor
    func testPickerSafetyRequiresTheSameDocumentAndCommittedInput() {
        typealias Document = SceneDriver.DocumentIdentity
        let first = Document(file: URL(filePath: "/Invented/one.txt"), title: nil)
        XCTAssertNotEqual(first, Document(file: URL(filePath: "/Invented/two.txt"), title: nil))
        XCTAssertNotEqual(Document(file: nil, title: "One"), Document(file: nil, title: "Two"))
        for name in ["insertNewline:", "cancelOperation:", "insertLineBreak:"] {
            XCTAssertFalse(CitationWindow.pickerCommand(NSSelectorFromString(name), marked: true))
            XCTAssertTrue(CitationWindow.pickerCommand(NSSelectorFromString(name), marked: false))
        }
        XCTAssertFalse(CitationWindow.pickerCommand(NSSelectorFromString("insertText:"), marked: false))
    }

    @MainActor
    func testPickerSafetyWaitsForPasteAndReportsAnInterveningCopyAsUnknown() async {
        for lost in [false, true] {
            var count = 12
            var waited = false
            let receipt = await SceneDriver.waitForPaste(current: { count == 12 }, wait: {
                waited = true
                if lost { count += 1 }
            })
            XCTAssertTrue(waited)
            XCTAssertEqual(receipt, lost ? .unknown(uncertainty: .noAnswer) : .pasteSent)
        }
    }

    @MainActor
    func testResultRowSpeaksAvailableDatesAfterTheByline() {
        for date in [nil, "read 2025-03-04"] as [String?] {
            let row = PickerRow(about: nil, authorCount: 2, authors: ["Jon Aster", "Lena Brook"],
                                bylines: ["Jon Aster, Lena Brook · Estuary Institute", "Aster, Brook"],
                                citation: nil, citationKey: "aster-report", cite: "fixture", command: nil,
                                dateText: date, firstAuthor: "Aster", flag: nil,
                                fullByline: "Jon Aster, Lena Brook · Estuary Institute",
                                id: ItemRef(key: "aster-report", library: "fixture"), itemType: "report",
                                journal: "Estuary Institute", kind: .report, kindLabel: "Report",
                                lineParts: [], marks: nil, matchReasons: ["Matches the title"], sentence: nil, title: "Invented estuary report", year: nil)
            let view = ResultRow(row: row, highlighted: true, emphasized: true, added: true,
                                 note: nil, size: .small)
            let byline = ["Invented estuary report", "Jon Aster", "Lena Brook", "Estuary Institute", "Matches the title"]
            let tail = [PickerWords.text(.cited), "Report", "aster-report"]
            XCTAssertEqual(view.spokenLabel, (byline + [date].compactMap { $0 } + tail).joined(separator: ", "))
        }
    }

    @MainActor
    func testAClosestMatchKeepsItsMissingWordInEveryRowSize() {
        let missing = PickerLinePart(priority: 3, text: "Missing “2019”")
        let row = PickerRow(about: nil, authorCount: 1, authors: ["Ada Moss"], bylines: ["Ada Moss"], citation: nil,
                            citationKey: nil, cite: "fixture", command: nil, dateText: "2018", firstAuthor: "Moss",
                            flag: nil, fullByline: "Ada Moss", id: ItemRef(key: "moss", library: "fixture"),
                            itemType: "book", journal: nil, kind: .book, kindLabel: "Book",
                            lineParts: [PickerLinePart(priority: 1, text: "Moss"), missing], marks: nil,
                            matchReasons: [missing.text, "Matches “tides”"], sentence: nil, title: "Invented tides",
                            year: "2018")
        for size in [Density.small, .medium, .large] {
            let view = ResultRow(row: row, highlighted: false, emphasized: false, added: false,
                                 note: nil, size: size)
            XCTAssertTrue(view.bylineParts.contains(missing))
            XCTAssertTrue(view.spokenLabel.contains("Missing “2019”, Matches “tides”"))
        }
    }

    func testAPlusKeyChordKeepsThePlusKeyAndItsModifier() throws {
        let plus = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "+", modifiers: [.control])))
        XCTAssertEqual(plus.key, "+")
        XCTAssertEqual(plus.modifiers, .control)
        XCTAssertEqual(plus.glyph, "⌃+")
        XCTAssertTrue(plus.matches("+", modifiers: .control))
        XCTAssertFalse(plus.matches("+", modifiers: []))
        // Shift types the plus, so the pressed keys carry it and still match.
        XCTAssertTrue(plus.matches("+", modifiers: [.control, .shift]))
        XCTAssertFalse(plus.matches("+", modifiers: [.control, .option]))
        let letter = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "y", modifiers: [.command])))
        XCTAssertFalse(letter.matches("y", modifiers: [.command, .shift]))
        XCTAssertEqual(PickerKeyChord(key: "+", modifiers: [.control]).words, "Control++")
        let function = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "F5", modifiers: [.alt, .shift, .command])))
        XCTAssertEqual(function.modifiers, [.option, .shift, .command])
        XCTAssertEqual(function.glyph, "⌥⇧⌘F5")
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
        let first = try OpeningShortcut.parse("Control+Alt+Shift+Command+F20")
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
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _ in }
        let window = try XCTUnwrap(settings.window)
        let flags: NSEvent.ModifierFlags = [.control, .option, .shift, .command]
        let old = try OpeningShortcut.parse("Control+Alt+Shift+Command+F20")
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

    /// The keyboard here is American, so each key keeps its place and only the typed letter is foreign.
    @MainActor
    func testALetterKeyWorksOnALayoutWithoutLatinLetters() throws {
        let window = NSWindow()
        for typed in ["л", "κ", "ن", "ל"] {
            let command = try keyEvent(typed, key: 40, flags: .command, to: window)
            XCTAssertEqual(command.shortcutCharacter, "k", typed)
            XCTAssertEqual(PickerActionKey.binding(for: command), "Command+k", typed)
            // Typing in the search field stays typing.
            XCTAssertEqual(try keyEvent(typed, key: 40, flags: [], to: window).shortcutCharacter, typed)
        }
        // A Latin layout keeps its own letter, wherever its key is.
        XCTAssertEqual(try keyEvent("j", key: 40, flags: .command, to: window).shortcutCharacter, "j")
    }


    @MainActor
    func testLostPickerLinkReopensOnceWithTheNewSearch() async throws {
        let (fixture, panel) = try await pickerWindow(needsKeyboard: false)
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        let generation = store.openingGeneration
        fixture.stop(signal: SIGKILL)
        try fixture.identifyDaemon()
        store.type("north, p. 23")
        try await eventually {
            store.openingGeneration > generation && store.settled &&
                store.citation.first?.details.locator?.value == "23"
        }
        XCTAssertEqual(store.openingGeneration, generation + 1)
        XCTAssertEqual(panel.field.stringValue, "north, p. 23")
    }

    @MainActor
    func testNonactivatingPanelTakesSearchAndArrowKeysAndReturnsToSearchAfterCommands() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        store.type("invented")
        try await eventually { store.settled && store.references.count == 2 && store.scene?.marked == 0 }
        try send("\u{f701}", key: 125, to: panel)
        try await eventually { store.scene?.marked == 1 }
        store.pressButton("cmd-Actions")
        try await eventually { store.scene?.panel != nil }
        try send("\u{1b}", key: 53, to: panel)
        try await eventually { store.scene?.panel == nil && panel.firstResponder === panel.field.currentEditor() }
        XCTAssertEqual(panel.field.stringValue, "invented")
    }

    @MainActor
    func testTypingFromAPickerButtonReturnsToSearchWithTheFirstLetter() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        try await eventually { panel.field.currentEditor() != nil }
        final class FooterButton: NSButton {
            override var acceptsFirstResponder: Bool { true }
            var receivedReturn = false
            override func keyDown(with event: NSEvent) {
                if event.keyCode == 36 { receivedReturn = true }
                else { super.keyDown(with: event) }
            }
        }
        let button = FooterButton(title: "Actions", target: nil, action: nil)
        panel.contentView?.addSubview(button)
        XCTAssertTrue(panel.makeFirstResponder(button))
        XCTAssertTrue(panel.firstResponder === button)
        try send("\r", key: 36, to: panel)
        XCTAssertTrue(button.receivedReturn)
        try send("s", key: 1, to: panel)
        try await eventually {
            panel.field.currentEditor() != nil && panel.firstResponder === panel.field.currentEditor()
                && panel.field.stringValue == "s" && panel.store.scene?.field.typed == 1 && panel.store.settled
        }
    }

    @MainActor
    func testCheckLibraryAndReloadReturnToTheSameCitation() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("north, p. 12")
        try await eventually { store.settled && store.scene?.main != nil }
        store.pressButton("add")
        try await eventually { store.citation.first?.added == true }
        let item = try XCTUnwrap(store.citation.first)
        panel.stepAsideForLibraryCheck()
        XCTAssertTrue(panel.returnFromLibraryCheck())
        store.reload()
        try await eventually { store.settled && store.citation.first?.item == item.item }
        XCTAssertEqual(store.citation.first?.details.locator?.value, "12")
    }
}

@MainActor
func pickerWindow(recent: Bool = true, needsKeyboard: Bool = true, records: String? = nil) async throws -> (Fixture, CitationWindow) {
    guard !needsKeyboard || CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
    _ = NSApplication.shared
    let fixture = try Fixture()
    if let records { try Data(records.utf8).write(to: fixture.library) }
    if !recent {
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"recent_citations":false}"#.utf8).write(to: fixture.settings)
    }
    try fixture.identifyDaemon()
    let store = SceneDriver(engine: fixture.client(), file: fixture.library)
    let panel = CitationWindow(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
    panel.pinned = ("com.example.invented", "Invented", NSScreen.main)
    panel.summon()
    try await eventually { panel.isVisible && store.settled && store.catalog != nil }
    return (fixture, panel)
}

@MainActor
extension SceneDriver {
    func pressButton(_ id: String, on spot: PickerSpot? = nil) {
        guard let scene, scene.buttons.contains(where: { $0.id == id && $0.off == nil }) else {
            return XCTFail("No enabled button for \(id)")
        }
        press(.button(id: id, on: spot), on: scene)
    }
}

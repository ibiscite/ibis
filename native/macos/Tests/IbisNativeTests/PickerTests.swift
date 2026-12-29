import AppKit
import Carbon
import CIbisNative
import CoreGraphics
import XCTest
@testable import IbisNative

final class PickerTests: XCTestCase {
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
                                 note: nil, number: 1, size: .small)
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
                                 note: nil, number: nil, size: size)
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
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _ in }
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
    func testKeysWhileOpeningCannotDeliverAnUnseenMatchAndShiftReturnAddsOnlyOnce() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let empty = try await engine.draw(in: opened.revision)
        try await engine.pickerInput(PickerTypedMethod.self, .init(number: 1, opening: opened.revision, text: "north"))
        try await engine.press("cite", in: empty)
        let ready = try await engine.draw(in: opened.revision) { $0.main != nil && $0.field.typed == 1 }
        XCTAssertNil(ready.field.set)
        try await engine.press("add", in: ready)
        let shelf = try await engine.draw(in: opened.revision) { $0.field.set?.after == 1 && !$0.searching }
        XCTAssertEqual(shelf.citation?.references.count, 1)
        XCTAssertTrue(shelf.citation?.references.first?.added == true)
    }

    @MainActor
    func testCompositionDropsAQueuedPressAndKeepsTheEditedPage() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opening = try await engine.openWhenRead(fixture.opening).revision
        let first = try await engine.find("north, p. 2", in: opening)
        try await engine.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opening, scene: first.number, what: .composing))
        let second = try await engine.find("north, p. 23", in: opening, number: 2)
        XCTAssertEqual(second.citation?.references.first?.details.locator?.value, "23")
        try await engine.confirmCopy(in: second)
    }

    @MainActor
    func testDeliveryNeedsAReceiptAndTypingDuringTheGrantSurvivesIt() async throws {
        for effect in [DeliveryEffect.stopped, .copied(reason: nil), .writeFailed] {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            let engine = fixture.client()
            let opening = try await engine.openWhenRead(fixture.opening).revision
            let north = try await engine.find("north", in: opening)
            try await engine.press("copy", in: north)
            let task = try await engine.nextTask(in: opening)
            guard case let .deliver(grant) = task.task else { return XCTFail("Expected a grant") }
            XCTAssertEqual(grant.text, north.citation?.text)
            XCTAssertEqual(task.clipboardGuard, 7)
            let bridges = try await engine.find("bridges", in: opening, number: 2)
            try await engine.pickerInput(PickerDoneMethod.self, .init(id: task.id, outcome: .delivered(effect: effect, word: nil)))
            let after = try await engine.draw(in: opening, after: bridges.number) { !$0.searching && $0.citation?.writing != true }
            XCTAssertEqual(after.citation?.references.first?.item, bridges.citation?.references.first?.item)
            XCTAssertNotEqual(after.field.set?.after, 2)
        }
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
        }
        let button = FooterButton(title: "Actions", target: nil, action: nil)
        panel.contentView?.addSubview(button)
        XCTAssertTrue(panel.makeFirstResponder(button))
        XCTAssertTrue(panel.firstResponder === button)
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
func pickerWindow(recent: Bool = true) async throws -> (Fixture, CitationWindow) {
    guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
    _ = NSApplication.shared
    let fixture = try Fixture()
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
